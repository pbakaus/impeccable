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
    print(io, json, !json && impeccable_common::prompt::stdout_is_tty(), false);
    0
}

/// The session hook's call. It prints only where the hook is Claude Code's one source of these
/// lines (`switch_sync::source`); otherwise the block in CLAUDE.md carries them and this stays
/// silent, except for the Loop line where opencode's fallback keeps it out of the block. It never
/// explains an empty result. The Loop line rides along while Claude Code is connected to Loop,
/// whatever the page holds, since the block no longer carries it.
pub fn for_session(io: &mut Io, harness: &str) {
    use crate::switch_sync::{Source, claude_root, source};
    match harness {
        "claude" => {
            let Some(root) = claude_root(io) else { return };
            if source(io, "claude", &root) == Source::Hook {
                if !run_from_the_project(io) {
                    let with_loop = crate::loop_connect::loop_enabled_for(io, "claude", &root);
                    print(io, false, false, with_loop);
                }
                return;
            }
            // The block carries the lines, but not the Loop line where opencode reads CLAUDE.md as its
            // fallback (Loop isn't offered there, REN-3045). Claude Code gets that one line from its hook:
            // once, from the user-level run when there is one, so opencode never sees Loop.
            let once = !run_from_the_project(io) || !crate::switch_sync::claude_user_hook_wired(io, &root);
            if once
                && crate::switch_sync::rule_read_by_unoffered(io, "claude", &root)
                && crate::loop_connect::loop_enabled_for(io, "claude", &root)
            {
                io.out(&format!("{}\n", crate::agent_block::LOOP));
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
            print(io, false, false, with_loop);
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

fn print(io: &mut Io, json: bool, explain: bool, with_loop: bool) {
    // One budget for the whole read, the repository lookup included (an agent's session waits on it).
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1500);
    let cwd = io.cwd.to_string_lossy().into_owned();
    let key = impeccable_account::health::repo_key(&cwd, &io.env).map(|(k, _)| k);
    let remote = impeccable_account::switches::cached_read(io, key.as_deref(), deadline);
    let Some(remote) = remote else {
        if json {
            io.out(&format!("{}\n", json!({ "lines": [], "from": null })));
        }
        if explain {
            io.err(&why_nothing(io, key.is_some(), false));
        }
        if with_loop && !json {
            io.out(&format!("{}\n", crate::agent_block::LOOP));
        }
        return;
    };
    let rev = remote.rev;
    let (from, mut ids) = impeccable_account::switches::in_force(remote);
    if with_loop && !ids.iter().any(|i| i == "loop") {
        ids.push("loop".into());
    }
    let on: Vec<(&str, &str)> = crate::agent_block::CATALOG
        .iter()
        .filter(|(id, _, _)| ids.iter().any(|i| i == id))
        .map(|(id, _, line)| (*id, *line))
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
        format!("Not signed in to {service}: run impeccable login\n")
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
        print(&mut io, false, true, false);
        drop(io);
        assert_eq!(text(&out.stdout), "");
        assert_eq!(text(&out.stderr), "Not signed in to Impeccable (api.staging.impeccable.style): run impeccable login\n");
        // Before launch: no word about signing in.
        offer(false);
        let (mut io, out) = io_at(&dir);
        print(&mut io, false, true, false);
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
            "remote": {"rev": 2, "me": ["skiplayouts", "a11y", "skipdirections"], "team": [], "teamSet": false}});
        impeccable_account::store::write_private(&account.dir().join("agent-lines-personal.json"), entry.to_string().as_bytes()).unwrap();
        let a11y = crate::agent_block::CATALOG.iter().find(|(id, _, _)| *id == "a11y").unwrap().2;
        let (mut io, out) = io_at(&dir);
        print(&mut io, false, false, false);
        drop(io);
        assert_eq!(String::from_utf8(out.stdout.borrow().clone()).unwrap(), format!("{a11y}\n"));
        let (mut io, out) = io_at(&dir);
        print(&mut io, true, false, false);
        drop(io);
        let v: serde_json::Value = serde_json::from_slice(&out.stdout.borrow()).unwrap();
        assert_eq!(v["ids"], serde_json::json!(["a11y"]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Catches (Paul's #1862 try, "only do one"): Claude Code getting its How we build lines from
    // both the CLAUDE.md block and the session hook, or twice from a user-level and a project's
    // committed hook. Exactly one source in every state, through the real writers.
    #[test]
    fn claude_code_gets_its_lines_from_exactly_one_source() {
        use crate::switch_sync::{Source, file_set, source};
        use impeccable_context::hook_wiring::{HOOK_MANIFEST_TARGETS, claude_manifest_for_command};
        let line = crate::agent_block::CATALOG.iter().find(|(id, _, _)| *id == "a11y").unwrap().2;
        let loop_line = crate::agent_block::LOOP;
        #[derive(Default)]
        struct State { user: bool, user_launcher: bool, project: bool, disabled: bool, opencode_fallback: bool, loop_on: bool }
        let states: Vec<(&str, State, Source)> = vec![
            ("no hook", State { user_launcher: true, ..Default::default() }, Source::Block),
            ("project hook only", State { project: true, user_launcher: true, ..Default::default() }, Source::Block),
            ("user hook", State { user: true, user_launcher: true, ..Default::default() }, Source::Hook),
            ("user and project hooks", State { user: true, user_launcher: true, project: true, ..Default::default() }, Source::Hook),
            ("user hook, launcher gone", State { user: true, project: true, ..Default::default() }, Source::Block),
            ("hooks switched off", State { user: true, user_launcher: true, project: true, disabled: true, ..Default::default() }, Source::Block),
            ("opencode reads CLAUDE.md", State { user: true, user_launcher: true, project: true, opencode_fallback: true, ..Default::default() }, Source::Block),
            ("Loop connected, hook", State { user: true, user_launcher: true, project: true, loop_on: true, ..Default::default() }, Source::Hook),
            ("Loop connected, block", State { project: true, user_launcher: true, loop_on: true, ..Default::default() }, Source::Block),
            // Catches (REN-3045, impeccable-lead's #1875 walk): opencode reading CLAUDE.md keeps Loop's line out of the
            // block, and Claude Code then had it from nowhere. Its hook prints that one line, once.
            ("Loop connected, opencode reads CLAUDE.md", State { user: true, user_launcher: true, project: true, opencode_fallback: true, loop_on: true, ..Default::default() }, Source::Block),
            ("Loop connected, opencode reads CLAUDE.md, project hook only", State { project: true, user_launcher: true, opencode_fallback: true, loop_on: true, ..Default::default() }, Source::Block),
        ];
        for (n, (name, st, want)) in states.into_iter().enumerate() {
            let root = std::env::temp_dir().join(format!("one-source-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let (home, project) = (root.join("home"), root.join("project"));
            let claude = home.join(".claude");
            let user_skill = claude.join("skills/impeccable");
            let project_skill = project.join(".claude/skills/impeccable");
            std::fs::create_dir_all(&claude).unwrap();
            std::fs::create_dir_all(project_skill.join("scripts")).unwrap();
            std::fs::write(project_skill.join("scripts/impeccable"), "").unwrap();
            let launcher = user_skill.join("scripts/impeccable");
            if st.user_launcher {
                std::fs::create_dir_all(launcher.parent().unwrap()).unwrap();
                std::fs::write(&launcher, "").unwrap();
            }
            if st.user {
                let q = format!("'{}'", launcher.display());
                let manifest = claude_manifest_for_command(&format!("[ ! -f {q} ] || {q} hook"));
                std::fs::write(claude.join("settings.json"), manifest.to_string()).unwrap();
            }
            if st.project {
                let target = HOOK_MANIFEST_TARGETS.iter().find(|t| t.provider == ".claude").unwrap();
                std::fs::write(project.join(".claude/settings.json"), (target.manifest)().to_string()).unwrap();
            }
            if st.opencode_fallback {
                std::fs::create_dir_all(home.join(".config/opencode")).unwrap();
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
            if st.disabled {
                io.env.insert("IMPECCABLE_HOOK_DISABLED".into(), "1".into());
            }
            // Lines the page has on, as the hook would read them (signed out, a fresh cached copy).
            let account = impeccable_account::config::Account::from_env(&io.env).unwrap();
            impeccable_account::store::private_dir(&account.dir()).unwrap();
            let entry = serde_json::json!({"issuer": account.issuer, "fetchedAt": impeccable_account::session::now(),
                "remote": {"rev": 1, "me": ["a11y"], "team": [], "teamSet": false}});
            impeccable_account::store::write_private(&account.dir().join("agent-lines-personal.json"), entry.to_string().as_bytes()).unwrap();

            let got = source(&io, "claude", &claude);
            assert_eq!(got, want, "{name}");
            // As switches-refresh writes it: no Loop line where a harness Loop isn't offered for reads the file.
            let mut block = file_set(&["a11y"], got == Source::Hook, st.loop_on);
            if crate::switch_sync::rule_read_by_unoffered(&io, "claude", &claude) {
                block.retain(|id| *id != "loop");
            }
            // Every SessionStart run Claude Code would start here: each wired hook whose launcher is there.
            let mut runs = Vec::new();
            if st.user && st.user_launcher { runs.push(user_skill.clone()); }
            if st.project { runs.push(project_skill.clone()); }
            let mut printed = String::new();
            for skill in runs {
                let (mut run, out) = io_at(&home);
                run.cwd = project.clone();
                run.env = io.env.clone();
                run.env.insert("IMPECCABLE_SKILL_DIR".into(), skill.display().to_string());
                for_session(&mut run, "claude");
                drop(run);
                printed.push_str(&String::from_utf8(out.stdout.borrow().clone()).unwrap());
            }
            let hook_lines: Vec<&str> = printed.lines().collect();
            match got {
                Source::Hook => {
                    assert!(block.is_empty(), "{name}: no block beside the hook");
                    // In catalog order, where Loop comes before a11y.
                    let want_lines = if st.loop_on { vec![loop_line, line] } else { vec![line] };
                    assert_eq!(hook_lines, want_lines, "{name}: the hook prints each line once");
                }
                Source::Block => {
                    assert!(block.contains(&"a11y"), "{name}");
                    // Loop's line has exactly one source too: the block, or the hook where opencode reads the block.
                    let from_hook = st.loop_on && st.opencode_fallback;
                    assert_eq!(block.contains(&"loop"), st.loop_on && !from_hook, "{name}");
                    let want_lines = if from_hook { vec![loop_line] } else { vec![] };
                    assert_eq!(hook_lines, want_lines, "{name}: {printed}");
                }
            }
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    // Catches (REN-3028, "only do one"): Codex getting How we build from both its AGENTS.md block
    // and its session hook, or from neither, or the block going before Codex has run the hook.
    #[test]
    fn codex_gets_its_lines_from_exactly_one_source() {
        use crate::switch_sync::{Source, file_set, source};
        let line = crate::agent_block::CATALOG.iter().find(|(id, _, _)| *id == "a11y").unwrap().2;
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
            "remote": {"rev": 1, "me": ["a11y"], "team": [], "teamSet": false}});
        impeccable_account::store::write_private(&account.dir().join("agent-lines-personal.json"), entry.to_string().as_bytes()).unwrap();
        let agents_md = codex.join("AGENTS.md");
        // The refresh: writes the block exactly as the decision says.
        let refresh = |io: &Io| {
            let on = file_set(&["a11y"], source(io, "codex", &codex) == Source::Hook, false);
            crate::agent_block::write_switches(&agents_md, &on).unwrap();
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
            let from_block = block().contains(&"a11y");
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
        assert!(block().contains(&"a11y"));
        // Hooks switched off for Impeccable: the block, never the hook.
        io.env.insert("IMPECCABLE_HOOK_DISABLED".into(), "1".into());
        settle();
        let _ = session(&io);
        refresh(&io);
        assert_eq!(source(&io, "codex", &codex), Source::Block);
        let _ = std::fs::remove_dir_all(&root);
    }

}
