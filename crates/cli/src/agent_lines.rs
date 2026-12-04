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
    print(io, false, false);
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
}
