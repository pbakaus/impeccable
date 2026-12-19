//! Files outside the project: other tools' user-level rule files and hooks.
//!
//! Impeccable writes there only after the person says yes (`"agentFiles": true` in the
//! user config, set by `impeccable agent-files on`), records every file it wrote in
//! `~/.impeccable/agent-files.json`, and takes its lines out again on `logout` or
//! `impeccable agent-files off`. Until they answer, `context` asks through the agent
//! (`AGENT_FILES_CHOICE`) and nothing is written.
use impeccable_common::Io;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// The user-config key holding the answer.
pub(crate) const KEY: &str = "agentFiles";

const USAGE: &str = "Usage: impeccable agent-files [on|off|ask|list] [--json]\n";

/// The recorded answer: `Some(true)` allowed, `Some(false)` declined, `None` not asked yet.
pub(crate) fn answer(env: &impeccable_context::util::Env) -> Option<bool> {
    let path = impeccable_context::telemetry::user_config_path(env);
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<Value>(&text).ok()?.get(KEY)?.as_bool()
}

/// Whether writes outside the project are allowed.
pub(crate) fn allowed(env: &impeccable_context::util::Env) -> bool {
    answer(env) == Some(true)
}

fn ledger_path(env: &impeccable_context::util::Env) -> PathBuf {
    PathBuf::from(impeccable_context::util::homedir(env)).join(".impeccable").join("agent-files.json")
}

/// Every recorded file: `(path, agent, kind)`, kind `rule-block` or `hook`. A missing
/// ledger is empty; one that can't be read or parsed is an error, never read as empty.
pub(crate) fn load(env: &impeccable_context::util::Env) -> Result<Vec<(PathBuf, String, String)>, String> {
    let path = ledger_path(env);
    let text = match std::fs::read_to_string(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{} couldn't be read ({e})", path.display())),
        Ok(t) => t,
    };
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{} isn't valid JSON ({e})", path.display()))?;
    let files = v.get("files").and_then(Value::as_array).ok_or_else(|| format!("{} has no list of files", path.display()))?;
    Ok(files
        .iter()
        .filter_map(|f| {
            Some((PathBuf::from(f["path"].as_str()?), f["agent"].as_str().unwrap_or("").to_string(), f["kind"].as_str().unwrap_or("").to_string()))
        })
        .collect())
}

/// [`load`], or nothing when the ledger can't be read (for listings only).
pub(crate) fn recorded(env: &impeccable_context::util::Env) -> Vec<(PathBuf, String, String)> {
    load(env).unwrap_or_default()
}

fn write_ledger(env: &impeccable_context::util::Env, files: &[(PathBuf, String, String)]) -> Result<(), String> {
    let path = ledger_path(env);
    if files.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{} couldn't be removed ({e})", path.display())),
            _ => Ok(()),
        };
    }
    let list: Vec<Value> = files
        .iter()
        .map(|(p, agent, kind)| json!({ "path": p.to_string_lossy(), "agent": agent, "kind": kind }))
        .collect();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{} couldn't be created ({e})", dir.display()))?;
    }
    impeccable_account::store::write_private(&path, format!("{}\n", serde_json::to_string_pretty(&json!({ "files": list })).unwrap_or_default()).as_bytes())
}

/// Notes, before writing it, that Impeccable is about to write `path` (outside the project)
/// for `agent`. An error means the write must not happen: nothing outside the project goes
/// unrecorded. Callers hold the switch-sync lock.
pub(crate) fn record(env: &impeccable_context::util::Env, path: &Path, agent: &str, kind: &str) -> Result<(), String> {
    let mut files = load(env)?;
    if files.iter().any(|(p, _, k)| p == path && k == kind) {
        return Ok(());
    }
    files.push((path.to_path_buf(), agent.to_string(), kind.to_string()));
    write_ledger(env, &files)
}

/// The files switch sync would write on this machine, for the question: each installed
/// agent's user-level rule file, Cursor's personal rule, and Claude Code's user settings.
pub(crate) fn candidates(io: &Io) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = crate::agent_block::user_rule_files(io).into_iter().map(|(a, p)| (a.to_string(), p)).collect();
    if let Some(cursor) = crate::agent_block::cursor_personal_file(io) {
        out.push(("Cursor".to_string(), cursor));
    }
    for root in crate::claude_session::config_dirs(io) {
        if root.is_dir() {
            out.push(("Claude Code".to_string(), root.join("settings.json")));
        }
    }
    if let Some((_, root)) = crate::loop_connect::codex(io) {
        out.push(("Codex".to_string(), root.join("hooks.json")));
    }
    out
}

/// A path for people: `~/…` under the home folder.
pub(crate) fn shown(env: &impeccable_context::util::Env, path: &Path) -> String {
    let home = impeccable_context::util::homedir(env);
    let s = path.to_string_lossy().into_owned();
    // Forward slashes everywhere, so the question reads the same on every system.
    let shown = match s.strip_prefix(home.as_str()) {
        Some(rest) if !home.is_empty() && (rest.starts_with('/') || rest.starts_with('\\')) => format!("~{rest}"),
        _ => s,
    };
    shown.replace('\\', "/")
}

/// The files the question names, each as `` `~/path` (Agent) ``, joined with `; `. A path
/// holding a backtick or a control character is left out rather than printed ambiguously.
pub(crate) fn described(io: &Io) -> String {
    candidates(io)
        .iter()
        .map(|(agent, p)| (agent, shown(&io.env, p)))
        .filter(|(_, p)| !p.contains('`') && !p.chars().any(char::is_control))
        .map(|(agent, p)| format!("`{p}` ({agent})"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// What `context` hands the router for `AGENT_FILES_CHOICE`: the files it would change,
/// when signed in and not answered yet. `None` otherwise.
pub(crate) fn pending_choice(io: &Io) -> Option<String> {
    let off = |k: &str| io.env.get(k).is_some_and(|v| !v.is_empty());
    if off("CI") || off("IMPECCABLE_NO_SWITCH_SYNC") || answer(&io.env).is_some() || !impeccable_account::sign_in_recorded(io) {
        return None;
    }
    let files = described(io);
    (!files.is_empty()).then_some(files)
}

fn save(io: &Io, on: bool) -> Result<(), String> {
    impeccable_context::telemetry::update_user_config(&io.env, |m: &mut Map<String, Value>| {
        m.insert(KEY.to_string(), Value::Bool(on));
        true
    })
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Claude Code's and Codex's session hooks, which carry How we build into each session from
/// their user settings: written only after the person's yes, recorded first, and under the
/// switch-sync lock so the ledger never loses a concurrent refresh's entry. Sign-in calls it,
/// and so does `agent-files on` for a sign-in that came before the answer.
pub(crate) fn install_session_hooks(io: &mut Io) {
    // The lock first, then the answer and the sign-in, read under it: an `off` or a logout
    // that finished while this waited is never undone.
    let _lock = crate::switch_sync::hold_lock(io);
    if !allowed(&io.env) || !impeccable_account::sign_in_recorded(io) {
        return;
    }
    let claude: Vec<PathBuf> = crate::claude_session::config_dirs(io).into_iter().filter(|r| r.is_dir()).collect();
    let mut recorded = claude.iter().all(|r| record(&io.env, &r.join("settings.json"), "Claude Code", "hook").is_ok());
    if let Some((_, root)) = crate::loop_connect::codex(io) {
        recorded = recorded && record(&io.env, &root.join("hooks.json"), "Codex", "hook").is_ok();
    }
    if recorded {
        crate::claude_session::install_all(io);
        crate::codex_session::install(io);
    }
}

/// Claude Code's session hook in one config folder (`loop disconnect` puts it back for How
/// we build). Its caller holds the Loop connection lock, so this never waits for the
/// switch-sync lock (taken first everywhere else): when it is busy, the next refresh, which
/// checks the answer itself, puts the hook back instead. Under the lock: the answer and
/// the sign-in, then the record, then the write.
pub(crate) fn install_claude_hook(io: &Io, root: &Path) {
    let Some(_lock) = crate::switch_sync::try_lock(io) else {
        // A local restore that waits for the locks and needs no network: the session hooks
        // go back once they free up, with the answer and sign-in read again then.
        if allowed(&io.env) {
            impeccable_common::proc::spawn_refresh_args(io, &io.cwd, "agent-files", &["restore-hooks"]);
        }
        return;
    };
    if !allowed(&io.env) || !impeccable_account::sign_in_recorded(io) {
        return;
    }
    if record(&io.env, &root.join("settings.json"), "Claude Code", "hook").is_ok() {
        crate::claude_session::install_for(io, root);
    }
}

/// What a removal did: the files it changed, and the ones it couldn't with the reason.
pub(crate) struct Removal {
    pub changed: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
}

/// Takes Impeccable's lines out of every file it may have written outside the project:
/// the rule files and Cursor rule discovery finds now, any other rule file the ledger
/// names, and the Claude Code and Codex session hooks. The Loop line stays only where that
/// agent is still connected to Loop (connecting asked on its own). Runs under the
/// switch-sync lock so a refresh can't write behind it; the ledger keeps every entry whose
/// removal failed, and the hooks still wired for Loop.
pub(crate) fn remove_lines(io: &mut Io) -> Removal {
    let lock = crate::switch_sync::hold_lock(io);
    let mut changed = Vec::new();
    let mut failed = Vec::new();
    // A refresh still running after the wait could write behind this cleanup: clean anyway,
    // but say so, so the person runs it again rather than taking it as done.
    if lock.is_none() && impeccable_account::config::Account::from_env(&io.env).is_ok() {
        failed.push((ledger_path(&io.env), "a refresh was still running, so run `impeccable agent-files off` again".to_string()));
    }
    let mut visited: Vec<PathBuf> = Vec::new();
    for (file, result) in crate::switch_sync::strip_personal_blocks(io) {
        match result {
            Ok(true) => changed.push(file.clone()),
            Ok(false) => {}
            Err(e) => failed.push((file.clone(), e)),
        }
        visited.push(file);
    }
    let (ledger, ledger_ok) = match load(&io.env) {
        Ok(l) => (l, true),
        Err(e) => {
            failed.push((ledger_path(&io.env), e));
            (Vec::new(), false)
        }
    };
    for (path, _, kind) in &ledger {
        if kind != "rule-block" || visited.contains(path) || !path.exists() {
            continue;
        }
        if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
            failed.push((path.clone(), "it is now a link to another file, so it was left alone".into()));
            continue;
        }
        let result = if path.extension().is_some_and(|e| e == "mdc") {
            crate::agent_block::write_cursor(path, &[])
        } else {
            crate::agent_block::write_switches(path, &[])
        };
        match result {
            Ok(true) => changed.push(path.clone()),
            Ok(false) => {}
            Err(e) => failed.push((path.clone(), e.to_string())),
        }
    }
    // The hook files, as they were, so a hook taken out is named like a rule file.
    let mut hook_files: Vec<PathBuf> = crate::claude_session::config_dirs(io).into_iter().map(|r| r.join("settings.json")).collect();
    if let Some((_, root)) = crate::loop_connect::codex(io) {
        hook_files.push(root.join("hooks.json"));
    }
    let before: Vec<Option<Vec<u8>>> = hook_files.iter().map(|p| std::fs::read(p).ok()).collect();
    crate::claude_session::remove_unused(io);
    crate::codex_session::remove(io);
    // Claude's removal gives up quietly when Loop's lock stays busy: check the hook really
    // went wherever Loop doesn't need it.
    for root in crate::claude_session::config_dirs(io) {
        if crate::claude_session::session_hook_present(&root) && !crate::loop_connect::loop_enabled_for(io, "claude", &root) {
            failed.push((root.join("settings.json"), "Claude Code's session hook is still there".to_string()));
        }
    }
    // Codex's removal keeps its own errors to itself: check the hook really went.
    if let Some((_, root)) = crate::loop_connect::codex(io) {
        if root.join("hooks.json").exists() && crate::codex_session::still_installed(&root) {
            failed.push((root.join("hooks.json"), "the Codex session hook is still there".to_string()));
        }
    }
    for (path, was) in hook_files.iter().zip(before) {
        if was.is_some() && std::fs::read(path).ok() != was && !changed.contains(path) {
            changed.push(path.clone());
        }
    }
    let kept: Vec<(PathBuf, String, String)> = ledger
        .into_iter()
        .filter(|(p, _, k)| {
            failed.iter().any(|(f, _)| f == p)
                || (k == "hook" && p.parent().is_some_and(|root| crate::switch_sync::claude_user_hook_wired(io, root)))
        })
        .collect();
    // An unreadable ledger is the person's record to recover: never rewritten from nothing.
    if ledger_ok {
        if let Err(e) = write_ledger(&io.env, &kept) {
            failed.push((ledger_path(&io.env), e));
        }
    }
    Removal { changed, failed }
}

/// `impeccable agent-files [on|off|ask|list] [--json]`.
pub(crate) fn run(args: &[String], io: &mut Io) -> i32 {
    let json_out = args.iter().any(|a| a == "--json");
    let verbs: Vec<&str> = args.iter().map(String::as_str).filter(|a| *a != "--json").collect();
    match verbs.as_slice() {
        ["--help"] | ["-h"] => {
            io.out(USAGE);
            0
        }
        [] | ["list"] => {
            let state = match answer(&io.env) { Some(true) => "on", Some(false) => "off", None => "not asked yet" };
            let files = recorded(&io.env);
            if json_out {
                let list: Vec<Value> = files.iter().map(|(p, a, k)| json!({ "path": p.to_string_lossy(), "agent": a, "kind": k })).collect();
                io.out(&format!("{}\n", json!({ "agentFiles": state, "files": list })));
                return 0;
            }
            io.out(&format!("Writing outside your projects: {state}.\n"));
            if files.is_empty() {
                io.out("Impeccable has not written to any file outside your projects.\n");
            } else {
                io.out("Impeccable has written to:\n");
                for (p, agent, kind) in &files {
                    let what = if kind == "hook" { "a session hook" } else { "its lines" };
                    io.out(&format!("  {} ({agent}): {what}\n", shown(&io.env, p)));
                }
            }
            io.out("Turn it off with `impeccable agent-files off`, which also removes them.\n");
            0
        }
        // Hidden: the restore `loop disconnect` queues when the switch-sync lock was busy.
        ["restore-hooks"] => {
            // Its disconnect may still hold Loop's connection lock: wait (up to 30 s) until it
            // frees up, since the hook install below takes it without waiting.
            for _ in 0..30 {
                match crate::loop_connect::connect_guard(io) {
                    Ok(_free) => break,
                    Err(_) => std::thread::sleep(std::time::Duration::from_secs(1)),
                }
            }
            install_session_hooks(io);
            0
        }
        ["ask"] => {
            io.out(&format!("{}\n", impeccable_context::context_cli::agent_files_choice(&described(io))));
            0
        }
        ["on"] => match save(io, true) {
            Ok(()) => {
                io.out("Impeccable may now add its lines to your agents' own rule files. `impeccable agent-files off` takes them out again.\n");
                // A sign-in before the answer skipped the session hooks: they go in now.
                install_session_hooks(io);
                crate::setup_report::spawn_refresh(io, "switches-refresh");
                0
            }
            Err(e) => {
                io.err(&format!("Couldn't save the answer: {e}\n"));
                1
            }
        },
        ["off"] => {
            if let Err(e) = save(io, false) {
                io.err(&format!("Couldn't save the answer: {e}\n"));
                return 1;
            }
            let removal = remove_lines(io);
            if removal.changed.is_empty() {
                io.out("Impeccable won't write to files outside your projects.\n");
            } else {
                io.out("Impeccable won't write to files outside your projects, and took its lines out of:\n");
                for p in &removal.changed {
                    io.out(&format!("  {}\n", shown(&io.env, p)));
                }
            }
            report_failures(io, &removal)
        }
        _ => {
            io.err(USAGE);
            2
        }
    }
}

/// Names each file a removal couldn't change; 1 when there was one, so a partial cleanup
/// never reads as done.
pub(crate) fn report_failures(io: &mut Io, removal: &Removal) -> i32 {
    for (p, why) in &removal.failed {
        io.err(&format!("Couldn't take Impeccable's lines out of {}: {why}. It stays listed in `impeccable agent-files`.\n", shown(&io.env, p)));
    }
    i32::from(!removal.failed.is_empty())
}
