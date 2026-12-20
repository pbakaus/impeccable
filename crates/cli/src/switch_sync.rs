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
    // Loop out of every harness it isn't offered for, before anything that needs a sign-in, so a signed-out
    // install comes clean too (REN-3045).
    if let Ok(Some(_connect)) = crate::loop_connect::connect_guard(io) {
        crate::loop_connect::drop_unoffered(io);
    }
    let Some(mut link) = impeccable_account::switches::Link::open(io) else { return "skipped: not signed in" };
    let Some(remote) = link.fetch() else { return "skipped: Impeccable didn't answer" };
    let page = remote.me.unwrap_or_default();
    let catalog: Vec<&str> = agent_block::CATALOG.iter().map(|(id, _, _)| *id).collect();
    // Only the session-wide switches go to agents; `context` prints the rest.
    let refs: Vec<&str> = page.iter().map(String::as_str).filter(|id| catalog.contains(id) && agent_block::session_switch(id)).collect();
    // Without the person's yes, files outside the project only lose lines: whatever an older
    // version wrote that no longer belongs comes out, and nothing is added.
    let allowed = crate::agent_consent::allowed(&io.env);
    let mut changed = false;
    // An agent connected to Loop on this machine keeps the Loop line whatever the page holds, so a
    // `loop connect` is never undone in silence by the next refresh (impeccable-lead, REN-2877).
    // Held through the writes below, so a `loop connect` finishing meanwhile can't be undone by
    // a connection list read before it.
    let Ok(_connect) = crate::loop_connect::connect_guard(io) else { return "skipped: loop connect is running" };
    let loop_agents = loop_connected_agents(io);
    for (agent, file) in agent_block::user_rule_files(io) {
        if !link.still_current() { return "skipped: not signed in"; }
        let harness = rule_file_harness(agent);
        let root = file.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        let hook = source(io, harness, &root) == Source::Hook;
        let keeps = keeps_loop_line(agent, &loop_agents);
        let mut on = file_set(&refs, hook, keeps);
        // No Loop line where Loop isn't offered, whatever the page holds (REN-3045).
        if !loop_line_allowed(agent, keeps) {
            on.retain(|id| *id != "loop");
        }
        let there = agent_block::switches_in(&file).unwrap_or_default();
        // A taste line `loop connect --taste` added at the person's yes is Loop's to take out.
        if there.contains(&"taste") && !on.contains(&"taste") && crate::loop_connect::taste_line_answered(io, &file) {
            on.push("taste");
        }
        // Without a yes, only lines come out: what stays keeps its bytes.
        let written = if allowed {
            agent_block::write_switches_for(&file, &on, Some(block_harness(agent, keeps)))
        } else {
            let gone: Vec<&str> = there.iter().copied().filter(|id| !on.contains(id)).collect();
            agent_block::drop_switches(&file, &gone)
        };
        match written {
            Ok(wrote) => changed |= wrote,
            Err(_) => return "skipped: a rule file couldn't be written",
        }
    }
    // Claude Code is hook-only: ensure the user-level SessionStart hook is installed in every
    // Claude config folder we touch, then strip any legacy Impeccable block from its CLAUDE.md.
    for root in crate::claude_session::config_dirs(io) {
        if !link.still_current() { return "skipped: not signed in"; }
        if allowed {
            crate::claude_session::install_for(io, &root);
        } else {
            // No hook without a yes: a block an older version left in CLAUDE.md keeps only its
            // session lines.
            let file = root.join("CLAUDE.md");
            let taste = crate::loop_connect::taste_line_answered(io, &file);
            let gone: Vec<&str> = agent_block::switches_in(&file).unwrap_or_default().into_iter()
                .filter(|id| !agent_block::session_switch(id) && !(taste && *id == "taste"))
                .collect();
            match agent_block::drop_switches(&file, &gone) {
                Ok(wrote) => changed |= wrote,
                Err(_) => return "skipped: a rule file couldn't be written",
            }
        }
        if claude_user_hook_wired(io, &root) {
            if crate::loop_connect::migrate_claude_taste_to_hook(io, &root).is_err() {
                return "skipped: a rule file couldn't be written";
            }
            // The hook carries the lines, so CLAUDE.md's block goes; without a yes, by deleting its
            // switch lines alone, so nothing else in the file moves.
            let file = root.join("CLAUDE.md");
            let every: Vec<&str> = agent_block::CATALOG.iter().map(|(id, _, _)| *id).collect();
            let cleared = if allowed { agent_block::write_switches(&file, &[]) } else { agent_block::drop_switches(&file, &every) };
            match cleared {
                Ok(wrote) => changed |= wrote,
                Err(_) => return "skipped: a rule file couldn't be written",
            }
        }
    }
    // A repository kept at the home folder makes its Cursor rule a user-level file: without a yes,
    // it only loses lines.
    let mut cursor = agent_block::cursor_personal_file(io);
    if let Some(file) = cursor.as_ref().filter(|f| !allowed && rooted_at_home(io, f)) {
        if link.still_current() {
            // Loop's own lines (its Loop line, a taste line it asked for) are Loop's to take out.
            let gone: Vec<&str> = agent_block::switches_in(file).unwrap_or_default().into_iter()
                .filter(|id| !refs.contains(id) && *id != "loop" && *id != "taste")
                .collect();
            let _ = agent_block::drop_switches(file, &gone);
        }
        cursor = None;
    }
    if let Some(cursor) = cursor {
        if link.still_current() {
            // Cursor isn't offered Loop (REN-3045): its rule holds the page's set without the Loop line.
            let without_loop: Vec<&str> = refs.iter().copied().filter(|id| crate::loop_connect::offered("cursor") || *id != "loop").collect();
            let _ = agent_block::write_cursor(&cursor, &without_loop);
        }
    }
    let next = json!({ "issuer": account.issuer, "fetchedAt": impeccable_account::session::now() });
    let _ = impeccable_account::store::write_private(&cache_path(&account), next.to_string().as_bytes());
    if changed { "synced" } else { "unchanged" }
}

/// After a sign-out: Impeccable's lines out of every agent's user-level rule file (both of Codex's
/// when an override sits beside `AGENTS.md`), out of `CLAUDE.md` and out of this repository's
/// Cursor rule. A Loop line stays, word for word: it is Loop's, and `loop disconnect` takes it
/// out. Returns each file it changed and each it couldn't, for logout to name.
pub(crate) fn strip_on_logout(io: &Io) -> (Vec<PathBuf>, Vec<(PathBuf, String)>) {
    let (mut changed, mut failed) = (Vec::new(), Vec::new());
    let Ok(_connect) = crate::loop_connect::connect_guard(io) else {
        return (changed, vec![(PathBuf::new(), "loop connect is running; log out again in a moment".into())]);
    };
    let mut files: Vec<PathBuf> = agent_block::user_rule_files(io).into_iter().map(|(_, f)| f).collect();
    let codex = io.env.get("CODEX_HOME").filter(|v| !v.is_empty()).map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(impeccable_context::util::homedir(&io.env)).join(".codex"));
    files.push(codex.join("AGENTS.md"));
    for root in crate::claude_session::config_dirs(io) {
        files.push(root.join("CLAUDE.md"));
    }
    files.dedup();
    let not_loop: Vec<&str> = agent_block::CATALOG.iter().map(|(id, _, _)| *id).filter(|id| *id != "loop").collect();
    for file in files {
        match agent_block::drop_switches(&file, &not_loop) {
            Ok(true) => changed.push(file),
            Ok(false) => {}
            Err(e) => failed.push((file, e)),
        }
    }
    // This repository's Cursor rule: its Loop line stays where Loop wrote one; a rule left with only
    // its header goes.
    if let Some(cursor) = agent_block::cursor_personal_file(io).filter(|f| f.exists()) {
        match agent_block::drop_cursor(&cursor, &not_loop) {
            Ok(true) => changed.push(cursor),
            Ok(false) => {}
            Err(e) => failed.push((cursor, e)),
        }
    }
    (changed, failed)
}

/// Whether `file` sits in a repository whose root is the home folder.
fn rooted_at_home(io: &Io, file: &std::path::Path) -> bool {
    let home = PathBuf::from(impeccable_context::util::homedir(&io.env));
    let canon = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    // `<root>/.cursor/rules/impeccable.mdc`
    file.ancestors().nth(3).is_some_and(|root| canon(root) == canon(&home))
}

/// How a harness receives its How we build lines: exactly one of these, never both
/// (Paul, #1862: "only do one").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// Our SessionStart hook prints them at the start of each session; its rule file holds no block.
    Hook,
    /// The block in its user-level rule file; the hook prints nothing.
    Block,
}

/// The one decision both writers read: the refresh and `loop connect` (the block), and the
/// session hook (`agent_lines::for_session`). `root` is the harness's config folder
/// (`~/.claude` or `$CLAUDE_CONFIG_DIR` for Claude Code).
///
/// Claude Code is strictly hook-only (never writes a block to `CLAUDE.md`). Codex uses its
/// SessionStart hook once wired and trusted, else its `AGENTS.md` block; every other harness
/// uses its own rule file (`opencode` gets its own `~/.config/opencode/AGENTS.md`).
pub(crate) fn source(io: &Io, harness: &str, root: &std::path::Path) -> Source {
    let hook = match harness {
        "claude" => true,
        "codex" => codex_hook_runs(io, root),
        _ => false,
    };
    if hook { Source::Hook } else { Source::Block }
}

/// Codex's user-level session hook is ours, its launcher is there, and it ran since Codex's hooks
/// and config last changed, so Codex trusts and runs it (REN-3028, the stamp impeccable-lead approved).
fn codex_hook_runs(io: &Io, root: &std::path::Path) -> bool {
    !impeccable_hook::hook_lib::truthy(io.env.get("IMPECCABLE_HOOK_DISABLED").map(String::as_str))
        && crate::codex_session::wired(root)
        && crate::codex_session::stamp_fresh(io, root)
}

/// Claude Code's config folder for this process: `$CLAUDE_CONFIG_DIR`, else `~/.claude`.
pub(crate) fn claude_root(io: &Io) -> Option<PathBuf> {
    match io.env.get("CLAUDE_CONFIG_DIR").filter(|v| !v.is_empty()) {
        Some(dir) => Some(io.cwd.join(dir)),
        None => io.home().map(|h| h.join(".claude")),
    }
}

/// Claude Code's user-level skill SessionStart hook is in `<root>/settings.json` and its launcher exists.
pub(crate) fn claude_user_skill_hook_wired(root: &std::path::Path) -> bool {
    use impeccable_context::hook_wiring::{HOOK_MANIFEST_TARGETS, manifest_is_wired};
    let settings = root.join("settings.json");
    let target = HOOK_MANIFEST_TARGETS.iter().find(|t| t.provider == ".claude").unwrap();
    manifest_is_wired(&settings.to_string_lossy(), &(target.manifest)()) && user_launcher_exists(&settings)
}

/// Claude Code's user-level SessionStart hook (either our standalone `claude_session` hook or a
/// user-scope skill hook) is wired with an existing launcher, and hooks aren't switched off.
pub(crate) fn claude_user_hook_wired(io: &Io, root: &std::path::Path) -> bool {
    if impeccable_hook::hook_lib::truthy(io.env.get("IMPECCABLE_HOOK_DISABLED").map(String::as_str)) {
        return false;
    }
    crate::claude_session::wired(root) || claude_user_skill_hook_wired(root)
}

/// A command's first quoted word, unquoted: `'…'` with the shell's `'\''` for an apostrophe
/// inside (how `hooks on` quotes a path like /Users/O'Brien), or `"…"` (Windows' Git Bash form).
pub(crate) fn first_quoted(command: &str) -> Option<String> {
    let start = command.find(['\'', '"'])?;
    let quote = command[start..].chars().next()?;
    let mut rest = &command[start + 1..];
    let mut out = String::new();
    loop {
        let end = rest.find(quote)?;
        out.push_str(&rest[..end]);
        rest = &rest[end + 1..];
        match rest.strip_prefix("\\''") {
            Some(more) if quote == '\'' => { out.push('\''); rest = more; }
            _ => return Some(out),
        }
    }
}

/// The user-level hook is guarded on its launcher (`[ ! -f <launcher> ] || <launcher> hook`), so
/// it runs only while that file is there. A project-relative command (`${CLAUDE_PROJECT_DIR}`)
/// runs only in projects that have the skill, which is not every session.
fn user_launcher_exists(settings: &std::path::Path) -> bool {
    let Some(v) = std::fs::read_to_string(settings).ok().and_then(|s| impeccable_context::hook_markers::parse_manifest_jsonc(&s)).map(|(v, _)| v) else { return false };
    let commands = v["hooks"]["SessionStart"].as_array().into_iter().flatten()
        .flat_map(|e| e["hooks"].as_array().into_iter().flatten())
        .filter_map(|h| h["command"].as_str());
    for command in commands {
        if command.contains("CLAUDE_PROJECT_DIR") || command.starts_with("IMPECCABLE_HOOK_HARNESS=claude") { continue; }
        if first_quoted(command).is_some_and(|p| std::path::Path::new(&p).is_file()) { return true; }
    }
    false
}

#[cfg(test)]
mod tests {
    // Catches (#1862 review): a home with an apostrophe (/Users/O'Brien) read as /Users/O, so a
    // working user-level hook counted as missing.
    #[test]
    fn the_launcher_path_survives_an_apostrophe() {
        assert_eq!(super::first_quoted("[ ! -f '/Users/O'\\''Brien/l' ] || '/Users/O'\\''Brien/l' hook").as_deref(), Some("/Users/O'Brien/l"));
        assert_eq!(super::first_quoted("[ ! -f \"C:/Users/a/l\" ] || \"C:/Users/a/l\" hook").as_deref(), Some("C:/Users/a/l"));
    }

    // Catches (REN-2509, Greptile) Antigravity's Loop line dropped from ~/.gemini/GEMINI.md by the next refresh,
    // which read that file as Gemini CLI's alone; and (REN-3045) the line kept there for Gemini CLI, which has no Loop.
    #[test]
    fn gemini_md_keeps_the_loop_line_while_antigravity_is_connected() {
        let connected = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert!(super::keeps_loop_line("Gemini CLI", &connected(&["antigravity"])));
        assert!(!super::keeps_loop_line("Gemini CLI", &connected(&["gemini"])));
        assert!(!super::keeps_loop_line("Gemini CLI", &connected(&["claude", "codex"])));
        assert!(super::keeps_loop_line("Claude Code", &connected(&["claude"])));
        assert!(!super::keeps_loop_line("Claude Code", &connected(&["antigravity"])));
        assert_eq!(super::block_harness("Gemini CLI", true), "antigravity");
        assert_eq!(super::block_harness("Gemini CLI", false), "gemini");
        assert_eq!(super::block_harness("Codex", true), "codex");
    }

    // Catches (REN-2877, impeccable-lead) a `loop connect` undone in silence by the next refresh because the
    // page's set lacks Loop.
    #[test]
    fn a_loop_connected_agent_keeps_the_loop_line_whatever_the_page_holds() {
        assert_eq!(super::file_set(&["use"], false, true), vec!["use", "loop"]);
        // Where the hook is the one source, it carries the Loop line instead (Paul, #1862: only do one).
        assert!(super::file_set(&["use"], true, true).is_empty());
        assert_eq!(super::file_set(&["use", "loop"], false, true), vec!["use", "loop"]);
        assert_eq!(super::file_set(&["use"], false, false), vec!["use"]);
        assert!(super::file_set(&["use"], true, false).is_empty());
    }
}

/// Whether the rule file listed as `agent` may hold the Loop line, the page's switch included. GEMINI.md's only Loop
/// reader is Antigravity, so it may exactly while Antigravity is connected (`keeps`): Gemini CLI reads it too and has
/// no Loop. Any other file may where its harness is offered Loop; Copilot's and opencode's aren't.
fn loop_line_allowed(agent: &str, keeps: bool) -> bool {
    match agent {
        "Gemini CLI" => keeps,
        _ => crate::loop_connect::offered(rule_file_harness(agent)),
    }
}

/// The harness whose per-harness lines apply to `agent`'s rule file: `GEMINI.md` carries
/// Antigravity's Loop line while Antigravity is connected.
fn block_harness(agent: &str, keeps: bool) -> &'static str {
    if agent == "Gemini CLI" && keeps { "antigravity" } else { rule_file_harness(agent) }
}

/// The harness whose rule file `agent_block::user_rule_files` names `agent`.
fn rule_file_harness(agent: &str) -> &'static str {
    match agent {
        "Claude Code" => "claude",
        "Codex" => "codex",
        "GitHub Copilot" => "copilot",
        "opencode" => "opencode",
        "Gemini CLI" => "gemini",
        _ => "",
    }
}

/// Whether the rule file listed as `agent` keeps the Loop line because a harness reading it is connected to Loop.
/// `~/.gemini/GEMINI.md` is Gemini CLI's and Antigravity's both, and only Antigravity connects to Loop: Gemini CLI
/// gets neither Loop's tools nor its line (REN-3045), so that file keeps the line exactly while Antigravity is
/// connected (REN-2509).
fn keeps_loop_line(agent: &str, connected: &[String]) -> bool {
    let readers: &[&str] = match agent {
        "Gemini CLI" => &["antigravity"],
        _ => &[rule_file_harness(agent)],
    };
    connected.iter().any(|c| readers.contains(&c.as_str()))
}

/// What an agent's user-level block holds: nothing where its SessionStart hook tells it instead
/// (the hook then carries the Loop line too); otherwise the page's set, plus the Loop line whenever
/// that agent is connected to Loop on this machine.
pub(crate) fn file_set<'a>(page: &[&'a str], hook: bool, loop_connected: bool) -> Vec<&'a str> {
    if hook {
        return Vec::new();
    }
    let mut on: Vec<&str> = page.to_vec();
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
