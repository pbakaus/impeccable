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
    print(io, json, !json && impeccable_common::prompt::stdout_is_tty());
    0
}

/// The session hook's call: the same lines, and silence when there are none.
pub fn for_session(io: &mut Io) {
    if project_hook_will_print(io) {
        return;
    }
    print(io, false, false);
}

/// A repository can commit its own Claude hook beside a person's user-level one, and Claude Code
/// runs both. They differ only in which skill's launcher they start, and the launcher exports
/// its own folder as `IMPECCABLE_SKILL_DIR`. So a run from outside the project stays silent
/// when the project's hook is wired and its launcher is there to run: the lines print once,
/// from the project's run, with no shared state between the two.
fn project_hook_will_print(io: &Io) -> bool {
    use impeccable_context::hook_wiring::{HOOK_MANIFEST_TARGETS, manifest_is_wired};
    let project = match io.env.get("CLAUDE_PROJECT_DIR").filter(|p| !p.is_empty()) {
        Some(p) => std::path::PathBuf::from(p),
        None => io.cwd.clone(),
    };
    let canon = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let Some(skill_dir) = io.env.get("IMPECCABLE_SKILL_DIR").filter(|p| !p.is_empty()) else { return false };
    if canon(std::path::Path::new(skill_dir)).starts_with(canon(&project)) {
        return false;
    }
    if !project.join(".claude/skills/impeccable/scripts/impeccable").is_file() {
        return false;
    }
    let target = HOOK_MANIFEST_TARGETS.iter().find(|t| t.provider == ".claude").unwrap();
    let expected = (target.manifest)();
    ["settings.json", "settings.local.json"]
        .iter()
        .any(|f| manifest_is_wired(&project.join(".claude").join(f).to_string_lossy(), &expected))
}

fn print(io: &mut Io, json: bool, explain: bool) {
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
        return;
    };
    let (from, ids) = if remote.team_set { ("team", remote.team) } else { ("me", remote.me.or(remote.team)) };
    let ids = ids.unwrap_or_default();
    let on: Vec<(&str, &str)> = crate::agent_block::CATALOG
        .iter()
        .filter(|(id, _, _)| ids.iter().any(|i| i == id))
        .map(|(id, _, line)| (*id, *line))
        .collect();
    if json {
        let v = json!({
            "from": from,
            "rev": remote.rev,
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
        let (mut io, out) = io_at(&dir);
        print(&mut io, false, true);
        drop(io);
        assert_eq!(text(&out.stdout), "");
        assert_eq!(text(&out.stderr), "Not signed in to Impeccable (api.staging.impeccable.style): run impeccable login\n");

        let (mut io, out) = io_at(&dir);
        for_session(&mut io);
        drop(io);
        assert_eq!((text(&out.stdout), text(&out.stderr)), (String::new(), String::new()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Catches (Paul's #1862 try): a repository that commits its own Claude hook, plus the
    // person's user-level one, printed every line twice at the start of each session.
    #[test]
    fn only_the_projects_own_hook_prints_when_both_are_wired() {
        use impeccable_context::hook_wiring::HOOK_MANIFEST_TARGETS;
        let root = std::env::temp_dir().join(format!("agent-lines-once-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, project) = (root.join("home"), root.join("project"));
        let user_skill = home.join(".claude/skills/impeccable");
        let project_skill = project.join(".claude/skills/impeccable");
        for dir in [&user_skill, &project_skill] {
            std::fs::create_dir_all(dir.join("scripts")).unwrap();
            std::fs::write(dir.join("scripts/impeccable"), "").unwrap();
        }
        let (io, _) = io_at(&home);
        let mut io = io;
        io.cwd = project.clone();
        io.env.insert("CLAUDE_PROJECT_DIR".into(), project.display().to_string());
        let run_from = |io: &mut Io, skill: &std::path::Path| {
            io.env.insert("IMPECCABLE_SKILL_DIR".into(), skill.display().to_string());
            project_hook_will_print(io)
        };
        // No committed project hook: the user-level run is the only one, so it prints.
        assert!(!run_from(&mut io, &user_skill));
        let target = HOOK_MANIFEST_TARGETS.iter().find(|t| t.provider == ".claude").unwrap();
        std::fs::write(project.join(".claude/settings.json"), serde_json::to_string(&(target.manifest)()).unwrap()).unwrap();
        // Both wired: the user-level run steps aside and the project's own run prints.
        assert!(run_from(&mut io, &user_skill));
        assert!(!run_from(&mut io, &project_skill));
        // The project hook is guarded on its launcher: without it, that run does nothing, so the user-level one prints.
        std::fs::remove_file(project_skill.join("scripts/impeccable")).unwrap();
        assert!(!run_from(&mut io, &user_skill));
        let _ = std::fs::remove_dir_all(&root);
    }
}
