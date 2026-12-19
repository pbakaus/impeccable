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

/// Every recorded file: `(path, agent, kind)`, kind `rule-block` or `hook`.
pub(crate) fn recorded(env: &impeccable_context::util::Env) -> Vec<(PathBuf, String, String)> {
    let Some(v) = std::fs::read_to_string(ledger_path(env)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
        return Vec::new();
    };
    v["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            Some((PathBuf::from(f["path"].as_str()?), f["agent"].as_str().unwrap_or("").to_string(), f["kind"].as_str().unwrap_or("").to_string()))
        })
        .collect()
}

fn write_ledger(env: &impeccable_context::util::Env, files: &[(PathBuf, String, String)]) {
    let path = ledger_path(env);
    if files.is_empty() {
        let _ = std::fs::remove_file(&path);
        return;
    }
    let list: Vec<Value> = files
        .iter()
        .map(|(p, agent, kind)| json!({ "path": p.to_string_lossy(), "agent": agent, "kind": kind }))
        .collect();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = impeccable_account::store::write_private(&path, format!("{}\n", serde_json::to_string_pretty(&json!({ "files": list })).unwrap_or_default()).as_bytes());
}

/// Notes that Impeccable wrote `path` (outside the project) for `agent`.
pub(crate) fn record(env: &impeccable_context::util::Env, path: &Path, agent: &str, kind: &str) {
    let mut files = recorded(env);
    if files.iter().any(|(p, _, k)| p == path && k == kind) {
        return;
    }
    files.push((path.to_path_buf(), agent.to_string(), kind.to_string()));
    write_ledger(env, &files);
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
    out
}

/// A path for people: `~/…` under the home folder.
pub(crate) fn shown(env: &impeccable_context::util::Env, path: &Path) -> String {
    let home = impeccable_context::util::homedir(env);
    let s = path.to_string_lossy().into_owned();
    match s.strip_prefix(home.as_str()) {
        Some(rest) if !home.is_empty() && (rest.starts_with('/') || rest.starts_with('\\')) => format!("~{rest}"),
        _ => s,
    }
}

/// What `context` hands the router for `AGENT_FILES_CHOICE`: the files it would change,
/// joined for one line, when signed in and not answered yet. `None` otherwise.
pub(crate) fn pending_choice(io: &Io) -> Option<String> {
    let off = |k: &str| io.env.get(k).is_some_and(|v| !v.is_empty());
    if off("CI") || off("IMPECCABLE_NO_SWITCH_SYNC") || answer(&io.env).is_some() || !impeccable_account::sign_in_recorded(io) {
        return None;
    }
    let files: Vec<String> = candidates(io).iter().map(|(agent, p)| format!("{} ({agent})", shown(&io.env, p))).collect();
    (!files.is_empty()).then(|| files.join(", "))
}

fn save(io: &Io, on: bool) -> Result<(), String> {
    impeccable_context::telemetry::update_user_config(&io.env, |m: &mut Map<String, Value>| {
        m.insert(KEY.to_string(), Value::Bool(on));
        true
    })
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Takes Impeccable's personal lines out of every file it may have written, keeping the
/// Loop line only where that agent is still connected to Loop (connecting asked on its
/// own). Returns the files it changed.
pub(crate) fn remove_lines(io: &mut Io) -> Vec<PathBuf> {
    let changed = crate::switch_sync::strip_personal_blocks(io);
    crate::claude_session::remove_unused(io);
    let kept: Vec<(PathBuf, String, String)> = recorded(&io.env)
        .into_iter()
        .filter(|(p, _, k)| k == "hook" && p.parent().is_some_and(|root| crate::switch_sync::claude_user_hook_wired(io, root)))
        .collect();
    write_ledger(&io.env, &kept);
    changed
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
        ["ask"] => {
            let files: Vec<String> = candidates(io).iter().map(|(a, p)| format!("{} ({a})", shown(&io.env, p))).collect();
            io.out(&format!("{}\n", impeccable_context::context_cli::agent_files_choice(&files.join(", "))));
            0
        }
        ["on"] => match save(io, true) {
            Ok(()) => {
                io.out("Impeccable may now add its lines to your agents' own rule files. `impeccable agent-files off` takes them out again.\n");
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
            let changed = remove_lines(io);
            if changed.is_empty() {
                io.out("Impeccable won't write to files outside your projects.\n");
            } else {
                io.out("Impeccable won't write to files outside your projects, and took its lines out of:\n");
                for p in &changed {
                    io.out(&format!("  {}\n", shown(&io.env, p)));
                }
            }
            0
        }
        _ => {
            io.err(USAGE);
            2
        }
    }
}
