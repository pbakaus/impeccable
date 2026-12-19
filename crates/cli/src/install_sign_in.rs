//! Post-update Keychain migration and post-login MCP setup (`add_mcp`).
//! Install and update ask nothing about usage data (that question lives only
//! in World Builder's `concept-seed` roll).
use impeccable_common::Io;

/// Whether an interactive `impeccable update` run may trigger the one-shot
/// unsigned-macOS Keychain -> File migration.
fn should_migrate_after_update(args: &[String], terminal: bool, ci: bool) -> bool {
    if !terminal || ci {
        return false;
    }
    !args.iter().any(|a| {
        matches!(
            a.as_str(),
            "-h" | "--help" | "-y" | "--yes" | "-q" | "--quiet" | "--json"
        )
    })
}

/// At the end of an interactive `impeccable update`, trigger the one-shot
/// Keychain -> File migration on unsigned macOS releases so upgrading from
/// <= 4.13.8 moves credentials out of Keychain immediately and keeps MCP
/// (`mcp-engine`) working. Never fails `update`'s exit code if declined.
pub(crate) fn migrate_keychain_after_update(args: &[String], io: &mut Io) {
    if impeccable_account::store::no_keychain_prompt_in(&io.env) {
        return;
    }
    let terminal = io.stdin_is_tty && std::io::IsTerminal::is_terminal(&std::io::stderr());
    if !should_migrate_after_update(args, terminal, io.env_truthy("CI")) {
        return;
    }
    let Ok(account) = impeccable_account::config::Account::from_env(&io.env) else {
        return;
    };
    if let Err(msg) = impeccable_account::session::Session::migrate_keychain_if_needed(&account) {
        io.err(&format!("{msg}\n"));
    }
}

/// Whether the MCP step found no coding agent at all, rather than failing on one.
/// After a sign-in (install's or `login`'s): Impeccable's MCP server for each coding agent
/// found here. An entry already there is kept, so a second run adds nothing, and the
/// agent's other servers are never touched. A sign-in to a service other than production
/// or staging (a local rehearsal) adds none and says nothing: agents never point at it.
/// Whether it gave at least one agent the server, so the closing lines don't send the person to add it by hand.
pub(crate) fn add_mcp(io: &mut Io) -> bool {
    // A sign-in kept in its own Impeccable home (a walk or a rehearsal) never points this machine's agents at
    // that home's binary (REN-3139, Paul's walk): they keep the tools they have.
    if own_home(&io.env) {
        io.err(&format!(
            "This sign-in has its own Impeccable home, so your agents keep the tools they have. To point one here: {}\n",
            impeccable_account::cli_command(&io.env, "loop connect --mcp-only")
        ));
        return false;
    }
    // The tools serve the account just signed in to, never the one Loop happens to use.
    let Some(service) = signed_in_service(&io.env) else { return false };
    let before = io.env.insert(ACCOUNT_VAR.into(), service);
    let mut added = false;
    if crate::loop_connect::known_account(io) {
        added = connect_mcp_and_say(io);
        // How we build reaches Claude Code and Codex at each session start (never CLAUDE.md),
        // through hooks in their user settings: outside the project, so only after the person's
        // yes (`agent-files on`), and recorded first.
        if crate::agent_files::allowed(&io.env) {
            let claude: Vec<std::path::PathBuf> = crate::claude_session::config_dirs(io).into_iter().filter(|r| r.is_dir()).collect();
            let recorded = claude.iter().all(|r| crate::agent_files::record(&io.env, &r.join("settings.json"), "Claude Code", "hook").is_ok());
            let codex = crate::loop_connect::codex(io).map(|(_, root)| root.join("hooks.json"));
            let recorded = recorded && codex.as_ref().is_none_or(|p| crate::agent_files::record(&io.env, p, "Codex", "hook").is_ok());
            if recorded {
                crate::claude_session::install_all(io);
                crate::codex_session::install(io);
            }
        }
    }
    match before {
        Some(v) => io.env.insert(ACCOUNT_VAR.into(), v),
        None => io.env.remove(ACCOUNT_VAR),
    };
    added
}

const ACCOUNT_VAR: &str = "IMPECCABLE_ACCOUNT_URL";

/// Whether `IMPECCABLE_HOME` names a home other than `~/.impeccable`.
pub(crate) fn own_home(env: &std::collections::HashMap<String, String>) -> bool {
    let Some(home) = env.get("IMPECCABLE_HOME").filter(|v| !v.is_empty()) else { return false };
    let default = env.get("HOME").or_else(|| env.get("USERPROFILE")).map(|h| std::path::Path::new(h).join(".impeccable"));
    default.is_none_or(|d| std::path::Path::new(home.trim_end_matches(['/', '\\'])) != d)
}

/// The service a sign-in from this environment goes to: `IMPECCABLE_ACCOUNT_URL`, else production.
fn signed_in_service(env: &std::collections::HashMap<String, String>) -> Option<String> {
    impeccable_account::config::Account::from_env(env).ok().map(|a| a.issuer)
}

fn connect_mcp_and_say(io: &mut Io) -> bool {
    let (connected, report, _) = crate::loop_connect::connect_mcp(io, None);
    // Added for real: a row that still needs a hand edit (`manualMcp`, opencode's .jsonc) isn't, so the closing
    // lines keep the service's step for it (Greptile on #1944).
    let added = report["agents"].as_array().is_some_and(|rows| rows.iter().any(|r| r["result"] == "connected" && r["manualMcp"].is_null()));
    let mcp_cmd = impeccable_account::cli_command(&io.env, "loop connect --mcp-only");
    match connected {
        Ok(text) => io.err(&text),
        // No agent on this machine: nothing to rerun, the message says so.
        Err(e) if no_agent_found(&report) => io.err(&format!("{e}\n")),
        // Partial success: other agents connected, so don't make the whole setup read as failed.
        Err(e) if added => {
            if e.contains("loop connect") {
                io.err(&format!("{e}\n"))
            } else {
                io.err(&format!(
                    "{e}\nYour other coding agents are connected. Run {mcp_cmd} once that is sorted.\n"
                ))
            }
        }
        Err(e) => io.err(&format!(
            "{e}\nRun {mcp_cmd} once that is sorted.\n"
        )),
    }
    added
}

fn no_agent_found(report: &serde_json::Value) -> bool {
    report["agents"]
        .as_array()
        .is_some_and(|rows| !rows.is_empty() && rows.iter().all(|r| r["result"] == "not_found"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_keychain_migration_runs_only_on_interactive_non_ci_non_quiet_tty() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        for (flags, terminal, ci, want) in [
            (&[][..], true, false, true),
            (&["--beta"][..], true, false, true),
            (&["-y"][..], true, false, false),
            (&["--yes"][..], true, false, false),
            (&["-q"][..], true, false, false),
            (&["--quiet"][..], true, false, false),
            (&["--json"][..], true, false, false),
            (&["--help"][..], true, false, false),
            (&["-h"][..], true, false, false),
            (&[][..], false, false, false),
            (&[][..], true, true, false),
        ] {
            assert_eq!(
                should_migrate_after_update(&args(flags), terminal, ci),
                want,
                "{flags:?} {terminal} {ci}"
            );
        }
    }

    // Catches (#1859 review): login signing in to production while the tools it adds
    // follow the staging service Loop uses.
    #[test]
    fn the_tools_serve_the_service_signed_in_to() {
        let env = |url: Option<&str>| {
            let mut e: std::collections::HashMap<String, String> = [("HOME".to_string(), "/tmp/h".to_string())].into();
            if let Some(u) = url { e.insert(ACCOUNT_VAR.into(), u.into()); }
            e
        };
        assert_eq!(signed_in_service(&env(None)).as_deref(), Some(impeccable_account::config::DEFAULT_ACCOUNT_URL));
        assert_eq!(signed_in_service(&env(Some("https://api.impeccable-staging.style"))).as_deref(), Some("https://api.impeccable-staging.style"));
    }

    // Catches (REN-3139, Paul's walk): a sign-in in a scratch Impeccable home rewiring the real agents' MCP
    // to that home's binary, or the default home treated as a scratch one.
    #[test]
    fn only_the_default_impeccable_home_rewires_the_agents() {
        let env = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<std::collections::HashMap<_, _>>();
        assert!(!own_home(&env(&[("HOME", "/u/p")])));
        assert!(!own_home(&env(&[("HOME", "/u/p"), ("IMPECCABLE_HOME", "/u/p/.impeccable")])));
        assert!(!own_home(&env(&[("HOME", "/u/p"), ("IMPECCABLE_HOME", "/u/p/.impeccable/")])));
        assert!(own_home(&env(&[("HOME", "/u/p"), ("IMPECCABLE_HOME", "/u/p/.impeccable-agy-walk")])));
    }

    // Catches the MCP step's rerun hint shown when there is no agent to connect.
    #[test]
    fn tells_apart_no_agent_from_a_failed_connect() {
        let rows = |r: &[&str]| serde_json::json!({ "agents": r.iter().map(|x| serde_json::json!({ "result": x })).collect::<Vec<_>>() });
        assert!(no_agent_found(&rows(&["not_found", "not_found"])));
        assert!(!no_agent_found(&rows(&["not_found", "failed"])));
        assert!(!no_agent_found(&rows(&[])));
    }
}
