//! How we build reaching Codex at the start of each session (REN-3028), instead of the block in
//! its `AGENTS.md`. Exactly one of the two delivers it (Paul, #1862: "only do one").
//!
//! - `login` writes one `SessionStart` hook into Codex's user-level `hooks.json` and has Codex
//!   trust it, as `loop connect` does for its own hooks. `logout` takes it out again.
//! - When the hook runs, it stamps that it ran, then prints the lines only while Codex's rule
//!   file holds no block. A session never gets both.
//! - The refresh drops the block (`switch_sync::source` is `Hook`) only while the hook is wired,
//!   its launcher exists, and its stamp is newer than Codex's `hooks.json` and `config.toml`. So
//!   a hook Codex hasn't trusted yet, or one switched off or edited since, falls back to the block.
//!
//! Codex takes a session hook's plain stdout as context, and fires it on startup, resume,
//! clear and compact (learn.chatgpt.com/docs/hooks, 4 Dec 2026).
use impeccable_common::Io;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// What marks our entry, and tells the hook which harness ran it (Codex's payload doesn't).
const MARK: &str = "IMPECCABLE_HOOK_HARNESS=codex";
const TIMEOUT: u64 = 5;

/// Codex's config folder, as its user-level rule file is found (`agent_block::user_rule_files`).
pub(crate) fn root(io: &Io) -> Option<PathBuf> {
    match io.env.get("CODEX_HOME").filter(|v| !v.is_empty()) {
        Some(dir) => Some(PathBuf::from(dir)),
        None => io.home().map(|h| h.join(".codex")),
    }
}

pub(crate) fn command(launcher: &Path) -> String {
    let q = launcher.display().to_string().replace('\'', r"'\''");
    format!("{MARK} '{q}' hook")
}

/// `hooks.json` as Codex reads it: missing is empty; unreadable or not JSON is an error, so a
/// person's file with a typo is never rewritten without their other hooks.
fn read(path: &Path) -> Result<Value, String> {
    match std::fs::read(path) {
        Ok(bytes) if impeccable_common::jsonc::is_blank_bytes(&bytes) => Ok(json!({})),
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| "Codex's hooks.json isn't valid JSON".to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(e.to_string()),
    }
}

fn ours(hook: &Value) -> bool {
    hook["command"].as_str().is_some_and(|c| c.starts_with(MARK))
}

/// Our commands in `SessionStart`, each with its timeout, and nothing else from their groups.
fn our_hooks(v: &Value) -> Vec<Value> {
    v["hooks"]["SessionStart"].as_array().into_iter().flatten()
        .flat_map(|e| e["hooks"].as_array().cloned().unwrap_or_default())
        .filter(ours)
        .collect()
}

/// Our `SessionStart` entry in `hooks.json`, written or taken out; every other entry stays.
pub(crate) fn set(root: &Path, command: Option<&str>) -> Result<bool, String> {
    let path = root.join("hooks.json");
    let mut v = read(&path)?;
    if !v.is_object() || !(v["hooks"].is_null() || v["hooks"].is_object()) {
        return Err("Codex's hooks.json isn't shaped as Codex reads it".into());
    }
    let before = v.clone();
    let list = v["hooks"]["SessionStart"].as_array().cloned().unwrap_or_default();
    // Only our commands go; a person's command beside ours in the same group stays.
    let mut next: Vec<Value> = list.into_iter().filter_map(|mut e| {
        let Some(hooks) = e["hooks"].as_array().cloned() else { return Some(e) };
        if !hooks.iter().any(ours) { return Some(e); }
        let kept: Vec<Value> = hooks.into_iter().filter(|h| !ours(h)).collect();
        (!kept.is_empty()).then(|| { e["hooks"] = Value::Array(kept); e })
    }).collect();
    if let Some(command) = command {
        next.push(json!({ "hooks": [{ "type": "command", "command": command, "timeout": TIMEOUT, "statusMessage": "Reading How we build" }] }));
    }
    if next.is_empty() {
        if let Some(hooks) = v["hooks"].as_object_mut() {
            hooks.remove("SessionStart");
        }
    } else {
        v["hooks"]["SessionStart"] = Value::Array(next);
    }
    if v == before {
        return Ok(false);
    }
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let tmp = root.join(format!(".hooks.json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, serde_json::to_string_pretty(&v).unwrap() + "\n").map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(true)
}

/// After a sign-in: the session hook in Codex's user-level hooks, trusted. Nothing without Codex
/// or the launcher (Windows has none yet). One line only when Codex still needs the person.
pub(crate) fn install(io: &mut Io) {
    if !cfg!(unix) {
        return;
    }
    let Some((exe, root)) = crate::loop_connect::codex(io) else { return };
    if crate::loop_connect::write_launcher(io).is_err() {
        return;
    }
    let Some(launcher) = crate::loop_connect::launcher_path(io) else { return };
    let command = command(&launcher);
    if set(&root, Some(&command)).is_err() {
        return;
    }
    if crate::codex_trust::opted_out(io)
        || crate::codex_trust::trust(&exe, &root, &[(command, Some(TIMEOUT))]).is_err()
    {
        io.err("Codex: approve Impeccable's session hook in /hooks, and How we build reaches each new session.\n");
    }
}

/// After a sign-out: the session hook out of Codex's hooks, its trust taken back first. Without
/// Codex on this machine the hook still goes (there is no trust to take back). Returns the file
/// it could not clean, with why, so a sign-out can say so and fail.
pub(crate) fn remove(io: &mut Io) -> Vec<(PathBuf, String)> {
    let codex = crate::loop_connect::codex(io);
    let Some(root) = codex.as_ref().map(|(_, root)| root.clone()).or_else(|| root(io)) else { return Vec::new() };
    let path = root.join("hooks.json");
    let v = match read(&path) {
        Ok(v) => v,
        // A file Codex can't read is only ours to report when our hook is written in it.
        Err(e) => {
            let ours = std::fs::read(&path).is_ok_and(|b| String::from_utf8_lossy(&b).contains(MARK));
            return if ours { vec![(path, e)] } else { Vec::new() };
        }
    };
    let written: Vec<crate::codex_trust::Written> = our_hooks(&v).iter()
        .filter_map(|h| Some((h["command"].as_str()?.to_string(), h["timeout"].as_u64())))
        .collect();
    if written.is_empty() {
        return Vec::new();
    }
    // Loop stays connected after a sign-out, and with the hook gone only the rule file can say
    // so: put its line back first (the refresh can't while signed out).
    if crate::loop_connect::loop_enabled_for(io, "codex", &root) {
        let _ = crate::agent_block::set(&rule_file(&root), "loop", true);
    }
    // A trust entry left for a hook that is gone runs nothing, so only the hook's removal counts.
    if let Some((exe, _)) = codex.as_ref().filter(|_| !crate::codex_trust::opted_out(io)) {
        let _ = crate::codex_trust::untrust(exe, &root, &written);
    }
    match set(&root, None) {
        Ok(_) => Vec::new(),
        Err(e) => vec![(path, e)],
    }
}

/// Our hook is in `hooks.json` and the launcher it names is there to run.
pub(crate) fn wired(root: &Path) -> bool {
    read(&root.join("hooks.json")).is_ok_and(|v| our_hooks(&v).iter()
        .filter_map(|h| h["command"].as_str())
        .any(|c| crate::switch_sync::first_quoted(c).is_some_and(|p| Path::new(&p).is_file())))
}

fn stamp_path(io: &Io, root: &Path) -> Option<PathBuf> {
    use sha2::{Digest, Sha256};
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let key = Sha256::digest(root.display().to_string().as_bytes());
    let hex: String = key.iter().take(8).map(|b| format!("{b:02x}")).collect();
    impeccable_account::config::impeccable_home(&io.env).map(|h| h.join(format!("codex-session-{hex}.stamp")))
}

/// The hook ran: proof that Codex runs it (trusted, hooks on).
pub(crate) fn stamp(io: &Io, root: &Path) {
    if let Some(path) = stamp_path(io, root) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&path, b"");
    }
}

/// The hook ran since Codex's hooks and config last changed, so it still runs.
pub(crate) fn stamp_fresh(io: &Io, root: &Path) -> bool {
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let Some(stamped) = stamp_path(io, root).as_deref().and_then(modified) else { return false };
    ["hooks.json", "config.toml"].iter().all(|f| modified(&root.join(f)).is_none_or(|t| stamped > t))
}

/// Codex's rule file holds an Impeccable block: then it, not the hook, carries the lines.
pub(crate) fn block_present(root: &Path) -> bool {
    crate::agent_block::switches_in(&rule_file(root)).is_ok_and(|s| !s.is_empty())
}

/// The file Codex reads its user-level rules from: the override when there is one.
fn rule_file(root: &Path) -> PathBuf {
    let over = root.join("AGENTS.override.md");
    if over.exists() { over } else { root.join("AGENTS.md") }
}

#[cfg(test)]
mod tests {
    // Catches: login's session hook dropping a person's other Codex hooks, adding itself twice,
    // or staying behind after a sign-out.
    #[test]
    fn the_session_hook_is_one_entry_among_the_persons_own() {
        let root = std::env::temp_dir().join(format!("codex-session-hooks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let theirs = serde_json::json!({"hooks": {
            "SessionStart": [{"hooks": [{"type": "command", "command": "echo mine"}]}],
            "Stop": [{"hooks": [{"type": "command", "command": "echo stop"}]}]}});
        std::fs::write(root.join("hooks.json"), theirs.to_string()).unwrap();
        let cmd = super::command(std::path::Path::new("/Users/O'Brien/.impeccable/bin/mcp"));
        assert_eq!(cmd, "IMPECCABLE_HOOK_HARNESS=codex '/Users/O'\\''Brien/.impeccable/bin/mcp' hook");
        assert!(super::set(&root, Some(&cmd)).unwrap());
        assert!(!super::set(&root, Some(&cmd)).unwrap(), "a second login adds nothing");
        let v = super::read(&root.join("hooks.json")).unwrap();
        assert_eq!(v["hooks"]["SessionStart"].as_array().unwrap().len(), 2);
        assert_eq!(v["hooks"]["Stop"], theirs["hooks"]["Stop"]);
        assert!(super::set(&root, None).unwrap());
        assert_eq!(super::read(&root.join("hooks.json")).unwrap(), theirs);
        // A person's command put beside ours in the same group stays when ours goes.
        assert!(super::set(&root, Some(&cmd)).unwrap());
        let mut v = super::read(&root.join("hooks.json")).unwrap();
        v["hooks"]["SessionStart"][1]["hooks"].as_array_mut().unwrap().push(serde_json::json!({"type": "command", "command": "echo beside"}));
        std::fs::write(root.join("hooks.json"), v.to_string()).unwrap();
        assert!(super::set(&root, None).unwrap());
        let v = super::read(&root.join("hooks.json")).unwrap();
        assert_eq!(v["hooks"]["SessionStart"][1]["hooks"], serde_json::json!([{"type": "command", "command": "echo beside"}]));
        // A file Codex can't read either is left exactly as it is.
        std::fs::write(root.join("hooks.json"), "{ \"hooks\": ").unwrap();
        assert!(super::set(&root, Some(&cmd)).is_err());
        assert_eq!(std::fs::read_to_string(root.join("hooks.json")).unwrap(), "{ \"hooks\": ");
        let _ = std::fs::remove_dir_all(&root);
    }
}
