//! `impeccable agent-lines`: what agents are told in this repository, from its How we build
//! (REN-2877, 4.14). The service resolves both sets for the repository's key; a set someone
//! chose for the repository (`team`, when `teamSet`) wins, otherwise the person's own (`me`).
//! The lines themselves are compiled in ([`crate::agent_block::CATALOG`]); the service only
//! says which are on.
use impeccable_common::Io;
use serde_json::json;

const USAGE: &str = "Usage: impeccable agent-lines [--json]\n\
  Prints the lines your agents follow in this repository, as set on its How we build page.\n";

pub fn run(args: &[String], io: &mut Io) -> i32 {
    let json = args.iter().any(|a| a == "--json");
    if let Some(a) = args.iter().find(|a| *a != "--json") {
        io.err(&format!("Unknown option: {a}\n{USAGE}"));
        return 1;
    }
    // Someone at a terminal gets told why nothing printed; an agent reading stdout doesn't.
    print(io, json, !json && impeccable_common::prompt::stdout_is_tty(), false, false, None);
    0
}

/// The session hook's call. Claude Code is hook-only: its standalone user-level session hook
/// prints once (silencing any skill SessionStart hook), else its user-scope skill hook prints
/// once (silencing any project skill hook), else a project skill hook prints once. The Loop line
/// rides along while the harness is connected to Loop, and the Taste line rides along when
/// enabled via `loop connect --taste`, whatever the page holds.
pub fn for_session(io: &mut Io, harness: &str) {
    match harness {
        "claude" => {
            let Some(root) = crate::switch_sync::claude_root(io) else { return };
            let from_skill = io.env.get("IMPECCABLE_SKILL_DIR").is_some_and(|v| !v.is_empty());
            let should_print = if crate::claude_session::wired(&root) {
                !from_skill
            } else if crate::switch_sync::claude_user_skill_hook_wired(&root) {
                !run_from_the_project(io)
            } else {
                true
            };
            if should_print {
                let with_loop = crate::loop_connect::loop_enabled_for(io, "claude", &root);
                let with_taste = !impeccable_account::sign_in_lacks_taste_read(io)
                    && crate::loop_connect::taste_enabled_for(io, "claude", &root);
                print(io, false, false, with_loop, with_taste, Some("claude"));
            }
        }
        // Codex: the hook ran, so say so for the refresh; then print only while no block in Codex's
        // rule file carries the lines, so a session never gets both (REN-3028).
        "codex" => {
            let Some(root) = crate::codex_session::root(io) else { return };
            crate::codex_session::stamp(io, &root);
            if !crate::codex_session::wired(&root) || crate::codex_session::block_present(&root) {
                return;
            }
            let with_loop = crate::loop_connect::loop_enabled_for(io, "codex", &root);
            let with_taste = !impeccable_account::sign_in_lacks_taste_read(io)
                && crate::loop_connect::taste_enabled_for(io, "codex", &root);
            print(io, false, false, with_loop, with_taste, Some("codex"));
        }
        _ => {}
    }
}

/// A repository can commit its own Claude hook beside the person's user-level one, and Claude
/// Code runs both. `Hook` means the user-level one runs, so that run prints and the project's
/// stays silent. They differ only in which skill's launcher they start, and the launcher
/// exports its own folder as `IMPECCABLE_SKILL_DIR`. No shared state, so no race.
fn run_from_the_project(io: &Io) -> bool {
    let project = match io.env.get("CLAUDE_PROJECT_DIR").filter(|p| !p.is_empty()) {
        Some(p) => std::path::PathBuf::from(p),
        None => io.cwd.clone(),
    };
    let canon = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    io.env.get("IMPECCABLE_SKILL_DIR").filter(|p| !p.is_empty())
        .is_some_and(|dir| canon(std::path::Path::new(dir)) == canon(&project.join(".claude/skills/impeccable")))
}

fn print(io: &mut Io, json: bool, explain: bool, with_loop: bool, with_taste: bool, harness: Option<&str>) {
    // Skip repo lookup and account lock/read when no account folder exists on disk: neither a
    // sign-in nor a cached switch set can be present, and SessionStart must stay write-free.
    let has_account_dir = impeccable_account::config::Account::from_env(&io.env)
        .ok()
        .is_some_and(|a| a.dir().is_dir());
    let (key, remote) = if has_account_dir {
        // One budget for the whole read, the repository lookup included (an agent's session waits on it).
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1500);
        let cwd = io.cwd.to_string_lossy().into_owned();
        let key = impeccable_account::repo::repo_key(&cwd, &io.env).map(|(k, _)| k);
        let remote = impeccable_account::switches::cached_read(io, key.as_deref(), deadline);
        (key, remote)
    } else {
        (None, None)
    };
    let Some(remote) = remote else {
        if json {
            io.out(&format!("{}\n", json!({ "lines": [], "from": null })));
        }
        if explain {
            io.err(&why_nothing(io, key.is_some(), false));
        }
        if !json {
            if with_taste {
                io.out(&format!("{}\n", crate::agent_block::TASTE));
            }
            if with_loop {
                let loop_line = crate::agent_block::line_for("loop", harness).unwrap_or(crate::agent_block::LOOP);
                io.out(&format!("{loop_line}\n"));
            }
        }
        return;
    };
    let rev = remote.rev;
    let (from, mut ids) = impeccable_account::switches::in_force(remote);
    // A session carries only the session-wide switches; `context` prints the rest whenever
    // Impeccable runs. Taste still rides along where `loop connect --taste` asked for it.
    ids.retain(|i| crate::agent_block::session_switch(i));
    if !json && impeccable_account::sign_in_lacks_taste_read(io) {
        ids.retain(|i| i != "taste");
    } else if with_taste && !ids.iter().any(|i| i == "taste") {
        ids.push("taste".into());
    }
    if with_loop && !ids.iter().any(|i| i == "loop") {
        ids.push("loop".into());
    }
    let on: Vec<(&str, &str)> = crate::agent_block::CATALOG
        .iter()
        .filter(|(id, _, _)| ids.iter().any(|i| i == id))
        .map(|(id, _, default)| (*id, crate::agent_block::line_for(id, harness).unwrap_or(default)))
        .collect();
    if json {
        let v = json!({
            "from": from,
            "rev": rev,
            "ids": on.iter().map(|(id, _)| id).collect::<Vec<_>>(),
            "lines": on.iter().map(|(_, l)| l).collect::<Vec<_>>(),
        });
        io.out(&format!("{v}\n"));
    } else {
        for (_, line) in &on {
            io.out(&format!("{line}\n"));
        }
        if on.is_empty() && explain {
            io.err(&why_nothing(io, key.is_some(), true));
        }
    }
}

/// One line on why there are no lines: the sign-in first, since nothing else can be read without it.
fn why_nothing(io: &Io, has_origin: bool, answered: bool) -> String {
    let service = impeccable_account::config::Account::from_env(&io.env)
        .map(|a| a.display_name())
        .unwrap_or_else(|_| "Impeccable".into());
    if !impeccable_account::sign_in_recorded(io) {
        // Before launch (sign-in not offered), no account words at all: the empty result stands.
        if !impeccable_account::sign_in_offered(io) {
            return String::new();
        }
        format!(
            "Not signed in to {service}: run {}\n",
            impeccable_account::login_command(&io.env)
        )
    } else if !answered && impeccable_account::codex::blocks(&io.env) {
        format!("{}\n", impeccable_account::codex::BLOCKED)
    } else if !answered {
        format!("Couldn't reach {service} just now. Try again in a moment.\n")
    } else if !has_origin {
        "This folder has no GitHub origin, and none of your own How we build lines are on.\n".into()
    } else {
        "No How we build lines are on for this repository.\n".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn io_at(dir: &std::path::Path) -> (Io, impeccable_common::Captured) {
        let env = std::collections::HashMap::from([
            ("HOME".to_string(), dir.display().to_string()),
            ("USERPROFILE".to_string(), dir.display().to_string()),
            ("IMPECCABLE_HOME".to_string(), dir.join(".impeccable").display().to_string()),
            ("IMPECCABLE_CREDENTIAL_STORE".to_string(), "file".to_string()),
            ("IMPECCABLE_ACCOUNT_URL".to_string(), "https://api.staging.impeccable.style".to_string()),
        ]);
        Io::captured("", dir.to_path_buf(), env)
    }

    #[test]
    fn a_person_is_told_why_nothing_printed_and_the_session_hook_stays_silent() {
        let dir = std::env::temp_dir().join(format!("agent-lines-why-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = |b: &std::rc::Rc<std::cell::RefCell<Vec<u8>>>| String::from_utf8(b.borrow().clone()).unwrap();
        // The launch flag, as cached: sign-in offered, then not.
        let offer = |open: bool| {
            let (io, _) = io_at(&dir);
            let account = impeccable_account::config::Account::from_env(&io.env).unwrap();
            impeccable_account::store::private_dir(&account.dir()).unwrap();
            std::fs::write(account.dir().join("sign-in-open"), format!("{} 99999999999\n", u8::from(open))).unwrap();
        };
        offer(true);
        let (mut io, out) = io_at(&dir);
        print(&mut io, false, true, false, false, None);
        drop(io);
        assert_eq!(text(&out.stdout), "");
        assert_eq!(text(&out.stderr), "Not signed in to Impeccable (api.staging.impeccable.style): run npx impeccable@latest login\n");
        // Before launch: no word about signing in.
        offer(false);
        let (mut io, out) = io_at(&dir);
        print(&mut io, false, true, false, false, None);
        drop(io);
        assert_eq!((text(&out.stdout), text(&out.stderr)), (String::new(), String::new()));

        let (mut io, out) = io_at(&dir);
        for_session(&mut io, "claude");
        drop(io);
        assert_eq!((text(&out.stdout), text(&out.stderr)), (String::new(), String::new()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Catches (REN-3182): a How we build choice that changes how the skill works (`skiplayouts`,
    // `skipdirections`, printed by `context`) turning into an agent line or an `agent-lines` id.
    #[test]
    fn skill_choices_never_become_agent_lines() {
        let dir = std::env::temp_dir().join(format!("agent-lines-skips-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (io, _) = io_at(&dir);
        let account = impeccable_account::config::Account::from_env(&io.env).unwrap();
        impeccable_account::store::private_dir(&account.dir()).unwrap();
        let entry = serde_json::json!({"issuer": account.issuer, "fetchedAt": impeccable_account::session::now(),
            "remote": {"rev": 2, "me": ["skiplayouts", "critique", "skipdirections"], "team": [], "teamSet": false}});
        impeccable_account::store::write_private(&account.dir().join("agent-lines-personal.json"), entry.to_string().as_bytes()).unwrap();
        let critique = crate::agent_block::CATALOG.iter().find(|(id, _, _)| *id == "critique").unwrap().2;
        let (mut io, out) = io_at(&dir);
        print(&mut io, false, false, false, false, None);
        drop(io);
        assert_eq!(String::from_utf8(out.stdout.borrow().clone()).unwrap(), format!("{critique}\n"));
        let (mut io, out) = io_at(&dir);
        print(&mut io, true, false, false, false, None);
        drop(io);
        let v: serde_json::Value = serde_json::from_slice(&out.stdout.borrow()).unwrap();
        assert_eq!(v["ids"], serde_json::json!(["critique"]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Catches (Paul's #1862 try, "only do one", and hook-only Claude Code): Claude Code is strictly
    // hook-only (never writes a block to CLAUDE.md) and prints its lines exactly once across
    // standalone claude_session, user skill, and project skill hooks.
    #[test]
    fn claude_code_gets_its_lines_from_exactly_one_source() {
        use crate::switch_sync::{Source, file_set, source};
        use impeccable_context::hook_wiring::{HOOK_MANIFEST_TARGETS, claude_manifest_for_command};
        let line = crate::agent_block::CATALOG.iter().find(|(id, _, _)| *id == "critique").unwrap().2;
        let loop_line = crate::agent_block::LOOP_DESIGNER;
        #[derive(Default)]
        struct State { standalone: bool, user_skill: bool, project: bool, loop_on: bool }
        let states: Vec<(&str, State)> = vec![
            ("standalone hook only", State { standalone: true, ..Default::default() }),
            ("standalone + user + project hooks", State { standalone: true, user_skill: true, project: true, ..Default::default() }),
            ("user skill hook only", State { user_skill: true, ..Default::default() }),
            ("user skill + project hooks", State { user_skill: true, project: true, ..Default::default() }),
            ("project hook only", State { project: true, ..Default::default() }),
            ("Loop connected, standalone + project hooks", State { standalone: true, project: true, loop_on: true, ..Default::default() }),
            ("Loop connected, user skill + project hooks", State { user_skill: true, project: true, loop_on: true, ..Default::default() }),
        ];
        for (n, (name, st)) in states.into_iter().enumerate() {
            let root = std::env::temp_dir().join(format!("one-source-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let (home, project) = (root.join("home"), root.join("project"));
            let claude = home.join(".claude");
            let user_skill = claude.join("skills/impeccable");
            let project_skill = project.join(".claude/skills/impeccable");
            std::fs::create_dir_all(&claude).unwrap();
            std::fs::create_dir_all(project_skill.join("scripts")).unwrap();
            std::fs::write(project_skill.join("scripts/impeccable"), "").unwrap();
            let skill_launcher = user_skill.join("scripts/impeccable");
            std::fs::create_dir_all(skill_launcher.parent().unwrap()).unwrap();
            std::fs::write(&skill_launcher, "").unwrap();
            if st.user_skill {
                let q = format!("'{}'", skill_launcher.display());
                let manifest = claude_manifest_for_command(&format!("[ ! -f {q} ] || {q} hook"));
                std::fs::write(claude.join("settings.json"), manifest.to_string()).unwrap();
            }
            if st.standalone {
                let bin = home.join(".impeccable/bin/mcp");
                std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
                std::fs::write(&bin, "#!/bin/sh\n").unwrap();
                crate::claude_session::set(&claude, Some(&crate::claude_session::command(&bin))).unwrap();
            }
            if st.project {
                let target = HOOK_MANIFEST_TARGETS.iter().find(|t| t.provider == ".claude").unwrap();
                std::fs::write(project.join(".claude/settings.json"), (target.manifest)().to_string()).unwrap();
            }
            if st.loop_on {
                let support = home.join("Library/Application Support/Impeccable Reviews/Loop");
                std::fs::create_dir_all(&support).unwrap();
                let record = serde_json::json!({"enabled": true, "configDir": claude.display().to_string(), "accounts": [claude.display().to_string()]});
                std::fs::write(support.join("claude-install.json"), record.to_string()).unwrap();
            }
            let (mut io, _) = io_at(&home);
            io.cwd = project.clone();
            io.env.insert("CLAUDE_PROJECT_DIR".into(), project.display().to_string());
            let account = impeccable_account::config::Account::from_env(&io.env).unwrap();
            impeccable_account::store::private_dir(&account.dir()).unwrap();
            let entry = serde_json::json!({"issuer": account.issuer, "fetchedAt": impeccable_account::session::now(),
                "remote": {"rev": 1, "me": ["critique"], "team": [], "teamSet": false}});
            impeccable_account::store::write_private(&account.dir().join("agent-lines-personal.json"), entry.to_string().as_bytes()).unwrap();

            assert_eq!(source(&io, "claude", &claude), Source::Hook, "{name}: Claude Code is always hook-only");
            let block = file_set(&["critique"], true, st.loop_on);
            assert!(block.is_empty(), "{name}: no block ever written to CLAUDE.md");

            let mut printed = String::new();
            if st.standalone {
                let (mut run, out) = io_at(&home);
                run.cwd = project.clone();
                run.env = io.env.clone();
                run.env.insert("IMPECCABLE_HOOK_HARNESS".into(), "claude".into());
                for_session(&mut run, "claude");
                drop(run);
                printed.push_str(&String::from_utf8(out.stdout.borrow().clone()).unwrap());
            }
            let mut skill_runs = Vec::new();
            if st.user_skill { skill_runs.push(user_skill.clone()); }
            if st.project { skill_runs.push(project_skill.clone()); }
            for skill in skill_runs {
                let (mut run, out) = io_at(&home);
                run.cwd = project.clone();
                run.env = io.env.clone();
                run.env.insert("IMPECCABLE_SKILL_DIR".into(), skill.display().to_string());
                for_session(&mut run, "claude");
                drop(run);
                printed.push_str(&String::from_utf8(out.stdout.borrow().clone()).unwrap());
            }
            let hook_lines: Vec<&str> = printed.lines().collect();
            let want_lines = if st.loop_on { vec![line, loop_line] } else { vec![line] };
            assert_eq!(hook_lines, want_lines, "{name}: printed exactly once");
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    // Catches (REN-3028, "only do one"): Codex getting How we build from both its AGENTS.md block
    // and its session hook, or from neither, or the block going before Codex has run the hook.
    #[test]
    fn codex_gets_its_lines_from_exactly_one_source() {
        use crate::switch_sync::{Source, file_set, source};
        let line = crate::agent_block::CATALOG.iter().find(|(id, _, _)| *id == "critique").unwrap().2;
        let root = std::env::temp_dir().join(format!("codex-one-source-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, project) = (root.join("home"), root.join("project"));
        let codex = home.join(".codex");
        std::fs::create_dir_all(&codex).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        let (io, _) = io_at(&home);
        let mut io = io;
        io.cwd = project.clone();
        io.env.insert("CODEX_HOME".into(), codex.display().to_string());
        let account = impeccable_account::config::Account::from_env(&io.env).unwrap();
        impeccable_account::store::private_dir(&account.dir()).unwrap();
        let entry = serde_json::json!({"issuer": account.issuer, "fetchedAt": impeccable_account::session::now(),
            "remote": {"rev": 1, "me": ["critique"], "team": [], "teamSet": false}});
        impeccable_account::store::write_private(&account.dir().join("agent-lines-personal.json"), entry.to_string().as_bytes()).unwrap();
        let agents_md = codex.join("AGENTS.md");
        // The refresh: writes the block exactly as the decision says.
        let refresh = |io: &Io| {
            let on = file_set(&["critique"], source(io, "codex", &codex) == Source::Hook, false);
            crate::agent_block::write_switches_for(&agents_md, &on, Some("codex")).unwrap();
        };
        // A Codex session starting: what its session hook prints, if it is wired to run.
        let session = |io: &Io| -> Vec<String> {
            if !crate::codex_session::wired(&codex) { return Vec::new(); }
            let (mut run, out) = io_at(&home);
            run.cwd = project.clone();
            run.env = io.env.clone();
            for_session(&mut run, "codex");
            drop(run);
            let text = String::from_utf8(out.stdout.borrow().clone()).unwrap();
            text.lines().map(str::to_string).collect()
        };
        let block = || crate::agent_block::switches_in(&agents_md).unwrap_or_default();
        let exactly_one = |name: &str, printed: &[String]| {
            let from_block = block().contains(&"critique");
            let from_hook = printed.iter().filter(|l| l.as_str() == line).count();
            assert_eq!(u8::from(from_block) + u8::try_from(from_hook).unwrap(), 1, "{name}: block {from_block}, hook printed {printed:?}");
        };
        let settle = || std::thread::sleep(std::time::Duration::from_millis(30));

        // No hook: the block.
        refresh(&io);
        exactly_one("no hook", &session(&io));
        // Login wires the hook; Codex hasn't run it yet, so the block stays.
        let launcher = home.join(".impeccable/bin/mcp");
        std::fs::create_dir_all(launcher.parent().unwrap()).unwrap();
        std::fs::write(&launcher, "").unwrap();
        crate::codex_session::set(&codex, Some(&crate::codex_session::command(&launcher))).unwrap();
        std::fs::write(codex.join("config.toml"), "[hooks]\n").unwrap();
        refresh(&io);
        assert_eq!(source(&io, "codex", &codex), Source::Block, "not run yet");
        settle();
        // The first session: the hook runs and stamps, but the block is there, so it stays silent.
        exactly_one("first session", &session(&io));
        assert_eq!(source(&io, "codex", &codex), Source::Hook, "it ran");
        // The refresh drops the block; the next session gets the lines from the hook, once.
        refresh(&io);
        exactly_one("hook session", &session(&io));
        // Codex's config changes (trust taken back, hooks off): the block returns, the hook stays silent.
        settle();
        std::fs::write(codex.join("config.toml"), "[features]\nhooks = false\n").unwrap();
        refresh(&io);
        assert_eq!(source(&io, "codex", &codex), Source::Block);
        assert!(block().contains(&"critique"));
        // Hooks switched off for Impeccable: the block, never the hook.
        io.env.insert("IMPECCABLE_HOOK_DISABLED".into(), "1".into());
        settle();
        let _ = session(&io);
        refresh(&io);
        assert_eq!(source(&io, "codex", &codex), Source::Block);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn codex_session_hook_loop_line_omits_designer_wait() {
        let root = std::env::temp_dir().join(format!("codex-loop-line-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, project) = (root.join("home"), root.join("project"));
        let codex = home.join(".codex");
        std::fs::create_dir_all(&codex).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        let launcher = home.join(".impeccable/bin/mcp");
        std::fs::create_dir_all(launcher.parent().unwrap()).unwrap();
        std::fs::write(&launcher, "").unwrap();
        crate::codex_session::set(&codex, Some(&crate::codex_session::command(&launcher))).unwrap();
        std::fs::write(codex.join("config.toml"), "[hooks]\n").unwrap();
        let support = home.join("Library/Application Support/Impeccable Reviews/Loop");
        std::fs::create_dir_all(&support).unwrap();
        let record = serde_json::json!({"enabled": true, "configDir": codex.display().to_string()});
        std::fs::write(support.join("codex-install.json"), record.to_string()).unwrap();

        // Offline / uncached branch
        let (mut io, out) = io_at(&home);
        io.cwd = project.clone();
        io.env.insert("CODEX_HOME".into(), codex.display().to_string());
        for_session(&mut io, "codex");
        drop(io);
        let printed = String::from_utf8(out.stdout.borrow().clone()).unwrap();
        assert_eq!(printed.trim(), crate::agent_block::LOOP);
        assert!(!printed.contains("designer --wait"));

        // Cached remote branch
        let (io, _) = io_at(&home);
        let account = impeccable_account::config::Account::from_env(&io.env).unwrap();
        impeccable_account::store::private_dir(&account.dir()).unwrap();
        let entry = serde_json::json!({"issuer": account.issuer, "fetchedAt": impeccable_account::session::now(),
            "remote": {"rev": 1, "me": ["critique"], "team": [], "teamSet": false}});
        impeccable_account::store::write_private(&account.dir().join("agent-lines-personal.json"), entry.to_string().as_bytes()).unwrap();
        let (mut io, out) = io_at(&home);
        io.cwd = project.clone();
        io.env.insert("CODEX_HOME".into(), codex.display().to_string());
        for_session(&mut io, "codex");
        drop(io);
        let printed = String::from_utf8(out.stdout.borrow().clone()).unwrap();
        let critique = crate::agent_block::CATALOG.iter().find(|(id, _, _)| *id == "critique").unwrap().2;
        assert_eq!(printed.lines().collect::<Vec<_>>(), vec![critique, crate::agent_block::LOOP]);
        assert!(!printed.contains("designer --wait"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn non_ui_repo_cli_hook_session_start_has_no_unexpected_writes() {
        let root = std::env::temp_dir().join(format!(
            "impeccable-cli-non-ui-hook-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let home = root.join("home");
        let project = root.join("docs-repo");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(project.join(".git/info")).unwrap();
        std::fs::write(project.join(".git/info/exclude"), "# exclude\n").unwrap();
        let readme = project.join("README.md");
        std::fs::write(&readme, "# Docs\n").unwrap();

        let run_cli_hook = |stdin: &str, extra_env: &[(&str, &str)]| -> String {
            let mut env_map = std::collections::HashMap::from([
                ("HOME".to_string(), home.display().to_string()),
                ("USERPROFILE".to_string(), home.display().to_string()),
            ]);
            for (k, v) in extra_env {
                env_map.insert((*k).to_string(), (*v).to_string());
            }
            let (mut io, cap) = Io::captured(stdin, project.clone(), env_map);
            let args = vec!["hook".to_string()];
            assert_eq!(crate::run(&args, &mut io, crate::InstalledPack::NONE), 0);
            drop(io);
            let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
            out
        };

        // Claude Code: SessionStart + PostToolUse (README.md) + Stop via the real CLI router
        // (including agent_lines::for_session) emit nothing and leave both repo and HOME untouched.
        let cwd_str = project.display().to_string();
        assert_eq!(
            run_cli_hook(
                &serde_json::json!({"hook_event_name": "SessionStart", "session_id": "cli-non-ui", "cwd": cwd_str}).to_string(),
                &[],
            ),
            ""
        );
        assert_eq!(
            run_cli_hook(
                &serde_json::json!({
                    "hook_event_name": "PostToolUse",
                    "session_id": "cli-non-ui",
                    "tool_use_id": "toolu_doc",
                    "cwd": cwd_str,
                    "tool_name": "Edit",
                    "tool_input": { "file_path": readme.display().to_string() }
                })
                .to_string(),
                &[],
            ),
            ""
        );
        assert_eq!(
            run_cli_hook(
                &serde_json::json!({"hook_event_name": "Stop", "session_id": "cli-non-ui", "cwd": cwd_str}).to_string(),
                &[],
            ),
            ""
        );
        assert!(!project.join(".impeccable").exists());
        assert_eq!(std::fs::read_to_string(project.join(".git/info/exclude")).unwrap(), "# exclude\n");
        let home_entries: Vec<_> = std::fs::read_dir(&home).unwrap().collect();
        assert!(home_entries.is_empty(), "Claude SessionStart/PostToolUse/Stop wrote to HOME: {home_entries:?}");

        // Codex SessionStart intentionally stamps only its own codex-session-<hash>.stamp marker
        // under ~/.impeccable (used to drop the AGENTS.md block once the hook runs), never account
        // locks, design-hook claims/sessions, or repo .impeccable/ state.
        assert_eq!(
            run_cli_hook(
                &serde_json::json!({"hook_event_name": "SessionStart", "session_id": "cx-non-ui", "cwd": cwd_str}).to_string(),
                &[("IMPECCABLE_HOOK_HARNESS", "codex")],
            ),
            ""
        );
        assert!(!project.join(".impeccable").exists());
        let codex_entries: Vec<String> = std::fs::read_dir(home.join(".impeccable"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(codex_entries.len(), 1, "unexpected files under ~/.impeccable: {codex_entries:?}");
        assert!(
            codex_entries[0].starts_with("codex-session-") && codex_entries[0].ends_with(".stamp"),
            "expected only codex-session-*.stamp, got: {codex_entries:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn session_start_skips_taste_line_when_sign_in_lacks_taste_read() {
        let root = std::env::temp_dir().join(format!("agent-lines-taste-gate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, project) = (root.join("home"), root.join("project"));
        let claude = home.join(".claude");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        let bin = home.join(".impeccable/bin/mcp");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(&bin, "#!/bin/sh\n").unwrap();
        crate::claude_session::set(&claude, Some(&crate::claude_session::command(&bin))).unwrap();

        let support = home.join("Library/Application Support/Impeccable Reviews/Loop");
        std::fs::create_dir_all(&support).unwrap();
        let canon = std::fs::canonicalize(&claude).unwrap_or_else(|_| claude.clone());
        let note = serde_json::json!({
            "tasteHooks": { format!("claude:{}", canon.display()): "on" }
        });
        std::fs::write(support.join("connect.json"), note.to_string()).unwrap();

        let (mut io, _) = io_at(&home);
        io.cwd = project.clone();
        let account = impeccable_account::config::Account::from_env(&io.env).unwrap();
        impeccable_account::store::private_dir(&account.dir()).unwrap();
        let entry = serde_json::json!({"issuer": account.issuer, "login": 1, "fetchedAt": impeccable_account::session::now(),
            "remote": {"rev": 1, "me": ["taste", "critique"], "team": [], "teamSet": false}});
        impeccable_account::store::write_private(
            &account.dir().join("agent-lines-personal.json"),
            entry.to_string().as_bytes(),
        )
        .unwrap();

        // Active sign-in WITHOUT taste:read -> taste.get line is suppressed on SessionStart.
        let write_state = |taste: bool, scopes: Vec<&str>| {
            let st = serde_json::json!({
                "taste": taste,
                "schema": 1,
                "scopes": scopes,
                "issuer": account.issuer,
                "generation": 1,
                "signed_in": true,
                "backend": "file",
                "token_endpoint": format!("{}/oauth/token", account.issuer),
                "login": 1,
                "signed_out_at": 0
            });
            impeccable_account::store::write_private(
                &account.dir().join("state.json"),
                st.to_string().as_bytes(),
            )
            .unwrap();
        };
        write_state(false, vec!["account:read", "rules:read"]);
        let (mut run, out) = io_at(&home);
        run.cwd = project.clone();
        run.env.insert("IMPECCABLE_HOOK_HARNESS".into(), "claude".into());
        for_session(&mut run, "claude");
        drop(run);
        let without_scope = String::from_utf8(out.stdout.borrow().clone()).unwrap();
        assert!(!without_scope.contains(crate::agent_block::TASTE), "{without_scope}");
        assert!(without_scope.contains("run /impeccable critique"), "{without_scope}");

        // Active sign-in WITH taste:read -> taste.get line is emitted.
        write_state(true, vec!["account:read", "taste:read"]);
        let (mut run, out) = io_at(&home);
        run.cwd = project.clone();
        run.env.insert("IMPECCABLE_HOOK_HARNESS".into(), "claude".into());
        for_session(&mut run, "claude");
        drop(run);
        let with_scope = String::from_utf8(out.stdout.borrow().clone()).unwrap();
        assert!(with_scope.contains(crate::agent_block::TASTE), "{with_scope}");

        let _ = std::fs::remove_dir_all(&root);
    }

}
