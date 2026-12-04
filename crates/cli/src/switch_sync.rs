//! Personal switches flow from the How we build page to agents, never back.
use crate::agent_block;
use impeccable_account::config::Account;
use impeccable_common::Io;
use serde_json::{json, Value};
use std::path::PathBuf;

const VERB: &str = "switches-refresh";
const EVERY_SECS: u64 = 60;

fn cache_path(account: &Account) -> PathBuf {
    account.home.join("switches.json")
}

fn read_cache(account: &Account) -> Option<Value> {
    let v: Value = serde_json::from_slice(&std::fs::read(cache_path(account)).ok()?).ok()?;
    (v["issuer"] == account.issuer).then_some(v)
}

/// File-only gate for `context`: signed in, not CI, not switched off, not fetched in
/// the last minute.
pub fn schedule(io: &Io) {
    let off = |k: &str| io.env.get(k).is_some_and(|v| !v.is_empty());
    if off("CI") || off("IMPECCABLE_NO_SWITCH_SYNC") || !impeccable_account::sign_in_recorded(io) {
        return;
    }
    let Ok(account) = Account::from_env(&io.env) else { return };
    let now = impeccable_account::session::now();
    let fresh = read_cache(&account)
        .and_then(|v| v["fetchedAt"].as_u64())
        .is_some_and(|t| t <= now && now - t < EVERY_SECS);
    if !fresh {
        crate::setup_report::spawn_refresh(io, VERB);
    }
}

/// One worker at a time: a lock file in the Impeccable home, stale after two minutes.
/// `None` when another worker holds it.
fn worker_lock(account: &Account) -> Option<impl Drop> {
    struct Held(PathBuf);
    impl Drop for Held {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let path = account.home.join("switches.lock");
    let _ = std::fs::create_dir_all(&account.home);
    for _ in 0..2 {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Some(Held(path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let stale = std::fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t.elapsed().unwrap_or_default() > std::time::Duration::from_secs(120));
                if !stale {
                    return None;
                }
                let _ = std::fs::remove_file(&path);
            }
            Err(_) => return None,
        }
    }
    None
}

/// Hidden detached worker: silent and best effort. Anything it can't read or check
/// leaves the files, the page and the base as they were.
/// The sync itself. `context` throttles it to once a minute (`schedule`); started
/// directly it always runs. `--now` is how Loop starts it on a change notice (REN-2056):
/// accepted, and the same as no flag.
pub fn run_refresh(args: &[String], io: &mut Io) -> i32 {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        io.out("Usage: impeccable switches-refresh [--now]\n");
        return 0;
    }
    if args.iter().any(|a| a != "--now") {
        io.err("Usage: impeccable switches-refresh [--now]\n");
        return 2;
    }
    // One line says what happened, for Loop's log: `synced`, `unchanged`, or `skipped: <why>`.
    let said = refresh(args, io);
    io.out(&format!("{said}\n"));
    0
}

fn refresh(args: &[String], io: &mut Io) -> &'static str {
    let Ok(account) = Account::from_env(&io.env) else { return "skipped: no account" };
    // A change notice (`--now`) must not be lost to a refresh already under way, which may
    // have fetched before the change: it waits its turn (up to 15 s), then fetches again.
    let now = args.iter().any(|a| a == "--now");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let _worker = loop {
        match worker_lock(&account) {
            Some(held) => break held,
            None if now && std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(200)),
            None => return "skipped: another refresh is running",
        }
    };
    // User-level files hold only the person's own set: read with no repository, the team
    // set is all on, so `me` is their own choices. SessionStart supplies repository
    // guidance where supported; other agents keep this personal fallback.
    let Some(mut link) = impeccable_account::switches::Link::open(io) else { return "skipped: not signed in" };
    let Some(remote) = link.fetch() else { return "skipped: Impeccable didn't answer" };
    let page = remote.me.unwrap_or_default();
    let catalog: Vec<&str> = agent_block::CATALOG.iter().map(|(id, _, _)| *id).collect();
    let refs: Vec<&str> = page.iter().map(String::as_str).filter(|id| catalog.contains(id)).collect();
    let mut changed = false;
    // An agent connected to Loop on this machine keeps the Loop line whatever the page holds, so a
    // `loop connect` is never undone in silence by the next refresh (impeccable-lead, REN-2877).
    // Held through the writes below, so a `loop connect` finishing meanwhile can't be undone by
    // a connection list read before it.
    let Ok(_connect) = crate::loop_connect::connect_guard(io) else { return "skipped: loop connect is running" };
    let loop_agents = loop_connected_agents(io);
    for (agent, file) in agent_block::user_rule_files(io) {
        if !link.still_current() { return "skipped: not signed in"; }
        let harness = match agent {
            "Claude Code" => "claude",
            "Codex" => "codex",
            "GitHub Copilot" => "copilot",
            "opencode" => "opencode",
            "Gemini CLI" => "gemini",
            _ => "",
        };
        let hook = agent == "Claude Code" && claude_session_hook_wired(io);
        let on = file_set(&refs, hook, loop_agents.iter().any(|a| a == harness));
        match agent_block::write_switches(&file, &on) {
            Ok(wrote) => changed |= wrote,
            Err(_) => return "skipped: a rule file couldn't be written",
        }
    }
    if let Some(cursor) = agent_block::cursor_personal_file(io) {
        if link.still_current() {
            let _ = agent_block::write_cursor(&cursor, &refs);
        }
    }
    let next = json!({ "issuer": account.issuer, "fetchedAt": impeccable_account::session::now() });
    let _ = impeccable_account::store::write_private(&cache_path(&account), next.to_string().as_bytes());
    if changed { "synced" } else { "unchanged" }
}

/// Use the same complete manifest check as hooks status. Codex's manifest has no
/// SessionStart, so its personal fallback must stay in place.
/// Whether the user-level ~/.claude/CLAUDE.md block may go: only while Claude Code's
/// SessionStart hook is wired at user level, so every repository's sessions get the lines (a
/// hook in one project is not enough), and while opencode isn't reading that file as its
/// fallback (it does when its own global AGENTS.md is missing).
fn claude_session_hook_wired(io: &Io) -> bool {
    use impeccable_context::hook_wiring::{HOOK_MANIFEST_TARGETS, manifest_is_wired};
    let cwd = io.cwd.to_string_lossy();
    if impeccable_hook::hook_lib::truthy(io.env.get("IMPECCABLE_HOOK_DISABLED").map(String::as_str)) { return false; }
    if let Some(home) = io.home() {
        let opencode = home.join(".config/opencode");
        if opencode.is_dir() && !opencode.join("AGENTS.md").exists() { return false; }
    }
    let target = HOOK_MANIFEST_TARGETS.iter().find(|t| t.provider == ".claude").unwrap();
    let expected = (target.manifest)();
    impeccable_context::context_cli::user_hook_manifest("claude-code", &cwd, &io.env)
        .is_some_and(|path| manifest_is_wired(&path, &expected))
}

#[cfg(test)]
mod tests {
    // Catches (#1862 review): a hook in one project clearing the user-level block every other
    // repository's Claude sessions read, or clearing it while opencode falls back to that file.
    #[test]
    fn only_a_user_level_hook_lets_the_shared_claude_block_go() {
        use impeccable_context::hook_wiring::HOOK_MANIFEST_TARGETS;
        let root = std::env::temp_dir().join(format!("impeccable-shared-block-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, project) = (root.join("home"), root.join("project"));
        let target = HOOK_MANIFEST_TARGETS.iter().find(|t| t.provider == ".claude").unwrap();
        let manifest = serde_json::to_string(&(target.manifest)()).unwrap();
        let write = |path: std::path::PathBuf| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, &manifest).unwrap();
        };
        // USERPROFILE: where Windows finds the user-level hook.
        let env: std::collections::HashMap<String, String> = [("HOME", &home), ("USERPROFILE", &home)].into_iter().map(|(k, v)| (k.to_string(), v.display().to_string())).collect();
        let (io, _) = impeccable_common::Io::captured("", project.clone(), env);
        write(project.join(target.dest_rel));
        assert!(!super::claude_session_hook_wired(&io), "a project hook alone keeps the block");
        write(home.join(".claude/settings.json"));
        assert!(super::claude_session_hook_wired(&io));
        std::fs::create_dir_all(home.join(".config/opencode")).unwrap();
        assert!(!super::claude_session_hook_wired(&io), "opencode reads ~/.claude/CLAUDE.md");
        std::fs::write(home.join(".config/opencode/AGENTS.md"), "Mine.\n").unwrap();
        assert!(super::claude_session_hook_wired(&io));
        let _ = std::fs::remove_dir_all(&root);
    }

    // Catches (REN-2877, impeccable-lead) a `loop connect` undone in silence by the next refresh because the
    // page's set lacks Loop, also where the SessionStart hook tells the rest.
    #[test]
    fn a_loop_connected_agent_keeps_the_loop_line_whatever_the_page_holds() {
        assert_eq!(super::file_set(&["use"], false, true), vec!["use", "loop"]);
        assert_eq!(super::file_set(&["use"], true, true), vec!["loop"]);
        assert_eq!(super::file_set(&["use", "loop"], false, true), vec!["use", "loop"]);
        assert_eq!(super::file_set(&["use"], false, false), vec!["use"]);
        assert!(super::file_set(&["use"], true, false).is_empty());
    }

    use super::*;

    #[test]
    fn only_a_complete_enabled_session_manifest_replaces_the_fallback() {
        let root = std::env::temp_dir().join(format!("session-wiring-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".claude")).unwrap();
        let env = std::collections::HashMap::from([("HOME".into(), root.to_string_lossy().into_owned()), ("USERPROFILE".into(), root.to_string_lossy().into_owned())]);
        let (mut io, _) = Io::captured_reader(Box::new(std::io::empty()), root.clone(), env);
        assert!(!claude_session_hook_wired(&io));
        let target = impeccable_context::hook_wiring::HOOK_MANIFEST_TARGETS.iter().find(|t| t.provider == ".claude").unwrap();
        let path = root.join(".claude/settings.json");
        std::fs::write(&path, (target.manifest)().to_string()).unwrap();
        assert!(claude_session_hook_wired(&io));
        io.env.insert("IMPECCABLE_HOOK_DISABLED".into(), "1".into());
        assert!(!claude_session_hook_wired(&io));
        io.env.remove("IMPECCABLE_HOOK_DISABLED");
        let mut manifest = (target.manifest)();
        manifest["hooks"].as_object_mut().unwrap().remove("SessionStart");
        std::fs::write(&path, manifest.to_string()).unwrap();
        assert!(!claude_session_hook_wired(&io));
        std::fs::remove_file(&path).unwrap();
        assert!(!claude_session_hook_wired(&io));
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// What an agent's user-level block holds: the page's set, or nothing where its SessionStart hook tells it
/// instead; plus the Loop line whenever that agent is connected to Loop on this machine.
fn file_set<'a>(page: &[&'a str], hook: bool, loop_connected: bool) -> Vec<&'a str> {
    let mut on: Vec<&str> = if hook { Vec::new() } else { page.to_vec() };
    if loop_connected && !on.contains(&"loop") {
        on.push("loop");
    }
    on
}

/// The agents (by harness id) whose Loop connection on this machine is complete (`loop status`'s own test).
fn loop_connected_agents(io: &Io) -> Vec<String> {
    let Ok(v) = crate::loop_connect::status(io) else { return Vec::new() };
    v["agents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["connected"] == true && a["mcp"] == "registered")
        .filter_map(|a| a["agent"].as_str().map(str::to_string))
        .collect()
}
