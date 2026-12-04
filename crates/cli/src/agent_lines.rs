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
    // One budget for the whole read, the repository lookup included (an agent's session waits on it).
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1500);
    let cwd = io.cwd.to_string_lossy().into_owned();
    let key = impeccable_account::health::repo_key(&cwd, &io.env).map(|(k, _)| k);
    let remote = impeccable_account::switches::cached_read(io, key.as_deref(), deadline);
    let Some(remote) = remote else {
        if json {
            io.out(&format!("{}\n", json!({ "lines": [], "from": null })));
        }
        return 0;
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
    }
    0
}
