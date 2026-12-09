//! How we build and Loop lines reaching Claude Code at the start of each session via its
//! user-level `SessionStart` hook in `<config-dir>/settings.json`, instead of writing a block
//! into `CLAUDE.md`.
//!
//! - `login`, `loop connect`, and `switches-refresh` install one `SessionStart` hook entry in
//!   every Claude Code config folder we touch (`$CLAUDE_CONFIG_DIR`, `~/.claude`, and sibling
//!   `~/.claude*` folders that hold `settings.json` or an Impeccable block in `CLAUDE.md`).
//! - Once the user-level hook is wired, `switches-refresh` and `loop connect` strip any legacy
//!   Impeccable block out of `CLAUDE.md` without touching the person's own notes.
//! - On `logout`, the hook stays wherever Loop is still connected (so Loop never falls back to
//!   writing `CLAUDE.md`) and is removed everywhere else.
use impeccable_common::Io;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Marks our standalone session-lines hook entry and tells `impeccable hook` which harness ran it.
const MARK: &str = "IMPECCABLE_HOOK_HARNESS=claude";
pub(crate) const TIMEOUT: u64 = 5;

pub(crate) fn command(launcher: &Path) -> String {
    let q = launcher.display().to_string().replace('\'', r"'\''");
    format!("{MARK} '{q}' hook")
}

/// `settings.json` as Claude Code reads it: missing is empty; unreadable or invalid JSON is an
/// error so a person's file with a typo is never overwritten without their other hooks.
fn read(path: &Path) -> Result<Value, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| "Claude Code's settings.json isn't valid JSON".to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(e.to_string()),
    }
}

fn ours(hook: &Value) -> bool {
    hook["command"].as_str().is_some_and(|c| c.starts_with(MARK))
}

fn our_hooks(v: &Value) -> Vec<Value> {
    v["hooks"]["SessionStart"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|e| e["hooks"].as_array().cloned().unwrap_or_default())
        .filter(ours)
        .collect()
}

/// Write or remove our standalone `SessionStart` entry in `<root>/settings.json`; every other
/// hook and setting stays untouched.
pub(crate) fn set(root: &Path, command: Option<&str>) -> Result<bool, String> {
    let path = root.join("settings.json");
    let mut v = read(&path)?;
    if !v.is_object() || !(v["hooks"].is_null() || v["hooks"].is_object()) {
        return Err("Claude Code's settings.json isn't shaped as Claude Code reads it".into());
    }
    let before = v.clone();
    let list = v["hooks"]["SessionStart"].as_array().cloned().unwrap_or_default();
    let mut next: Vec<Value> = list
        .into_iter()
        .filter_map(|mut e| {
            let Some(hooks) = e["hooks"].as_array().cloned() else { return Some(e) };
            if !hooks.iter().any(ours) {
                return Some(e);
            }
            let kept: Vec<Value> = hooks.into_iter().filter(|h| !ours(h)).collect();
            (!kept.is_empty()).then(|| {
                e["hooks"] = Value::Array(kept);
                e
            })
        })
        .collect();
    if let Some(command) = command {
        next.push(json!({ "hooks": [{ "type": "command", "command": command, "timeout": TIMEOUT }] }));
    }
    if next.is_empty() {
        let drop_hooks = v
            .get_mut("hooks")
            .and_then(Value::as_object_mut)
            .is_some_and(|hooks| {
                hooks.remove("SessionStart");
                hooks.is_empty()
            });
        if drop_hooks {
            if let Some(obj) = v.as_object_mut() {
                obj.remove("hooks");
            }
        }
    } else {
        if v.get("hooks").is_none_or(Value::is_null) {
            v["hooks"] = json!({});
        }
        v["hooks"]["SessionStart"] = Value::Array(next);
    }
    if v == before {
        return Ok(false);
    }
    if command.is_none() && v.as_object().is_some_and(|m| m.is_empty()) {
        let _ = std::fs::remove_file(&path);
        return Ok(true);
    }
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let tmp = root.join(format!(".settings.json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, serde_json::to_string_pretty(&v).unwrap() + "\n").map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Our standalone session hook is in `<root>/settings.json` and the launcher it names exists.
pub(crate) fn wired(root: &Path) -> bool {
    read(&root.join("settings.json")).is_ok_and(|v| {
        our_hooks(&v)
            .iter()
            .filter_map(|h| h["command"].as_str())
            .any(|c| crate::switch_sync::first_quoted(c).is_some_and(|p| Path::new(&p).is_file()))
    })
}

/// Every Claude Code config folder on this machine that we should keep wired and free of a
/// `CLAUDE.md` block: `$CLAUDE_CONFIG_DIR`, `~/.claude`, and sibling `~/.claude*` folders that
/// already hold `settings.json` or an Impeccable block in `CLAUDE.md`.
pub(crate) fn config_dirs(io: &Io) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(root) = crate::switch_sync::claude_root(io) {
        candidates.push(root);
    }
    if let Some(home) = io.home() {
        candidates.push(home.join(".claude"));
        if let Ok(entries) = std::fs::read_dir(&home) {
            let mut siblings: Vec<PathBuf> = entries
                .flatten()
                .filter_map(|e| {
                    let path = e.path();
                    let name = e.file_name();
                    let name = name.to_str()?;
                    if name == ".claude" || !name.starts_with(".claude") || !path.is_dir() {
                        return None;
                    }
                    let has_settings = path.join("settings.json").is_file();
                    let has_block = crate::agent_block::switches_in(&path.join("CLAUDE.md"))
                        .is_ok_and(|s| !s.is_empty());
                    (has_settings || has_block).then_some(path)
                })
                .collect();
            siblings.sort();
            candidates.extend(siblings);
        }
    }
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for dir in candidates {
        if !dir.is_dir() {
            continue;
        }
        let canon = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if !seen.contains(&canon) {
            seen.push(canon);
            out.push(dir);
        }
    }
    out
}

/// Install our standalone `SessionStart` hook into `<root>/settings.json`. Returns true when
/// wired afterward (already present or freshly installed).
pub(crate) fn install_for(io: &Io, root: &Path) -> bool {
    if !cfg!(unix) {
        return false;
    }
    if crate::loop_connect::write_launcher(io).is_err() {
        return wired(root);
    }
    let Some(launcher) = crate::loop_connect::launcher_path(io) else {
        return wired(root);
    };
    let _ = set(root, Some(&command(&launcher)));
    wired(root)
}

/// Install our standalone `SessionStart` hook into every Claude Code config folder we touch.
pub(crate) fn install_all(io: &Io) {
    for root in config_dirs(io) {
        install_for(io, &root);
    }
}

/// Remove our standalone `SessionStart` hook from every Claude Code config folder that does not
/// still have Loop connected (so Loop never falls back to writing `CLAUDE.md`).
pub(crate) fn remove_unused(io: &Io) {
    for root in config_dirs(io) {
        if !crate::loop_connect::loop_enabled_for(io, "claude", &root) {
            let _ = set(&root, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_session_hook_is_one_entry_among_the_persons_own() {
        let root = std::env::temp_dir().join(format!("claude-session-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let settings = root.join("settings.json");
        std::fs::write(
            &settings,
            serde_json::json!({
                "model": "opus",
                "hooks": {
                    "SessionStart": [{"hooks": [{"type": "command", "command": "echo mine"}]}],
                    "Stop": [{"hooks": [{"type": "command", "command": "echo stop"}]}]
                }
            })
            .to_string(),
        )
        .unwrap();
        let launcher = root.join("mcp");
        std::fs::write(&launcher, "#!/bin/sh\n").unwrap();
        let cmd = command(&launcher);

        assert!(set(&root, Some(&cmd)).unwrap());
        assert!(!set(&root, Some(&cmd)).unwrap(), "repeat install is a no-op");
        assert!(wired(&root));
        let v = read(&settings).unwrap();
        assert_eq!(v["model"], "opus");
        assert_eq!(v["hooks"]["SessionStart"].as_array().unwrap().len(), 2);
        assert_eq!(v["hooks"]["Stop"].as_array().unwrap().len(), 1);

        // Removing takes only our entry and leaves the person's hooks and settings untouched.
        assert!(set(&root, None).unwrap());
        assert!(!wired(&root));
        let v = read(&settings).unwrap();
        assert_eq!(v["model"], "opus");
        assert_eq!(v["hooks"]["SessionStart"].as_array().unwrap().len(), 1);
        assert_eq!(v["hooks"]["SessionStart"][0]["hooks"][0]["command"], "echo mine");
        assert_eq!(v["hooks"]["Stop"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn removing_when_no_hooks_exist_leaves_settings_untouched() {
        let root = std::env::temp_dir().join(format!("claude-session-nohooks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let settings = root.join("settings.json");
        let original = "{\"theme\": \"dark\"}\n";
        std::fs::write(&settings, original).unwrap();
        assert!(!set(&root, None).unwrap());
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), original);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn config_dirs_finds_default_env_and_sibling_claude_dirs() {
        let home = std::env::temp_dir().join(format!("claude-session-dirs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let default_dir = home.join(".claude");
        let custom_dir = home.join("custom-claude");
        let sibling_settings = home.join(".claude-b");
        let sibling_block = home.join(".claude-c");
        let sibling_empty = home.join(".claude-empty");
        for d in [&default_dir, &custom_dir, &sibling_settings, &sibling_block, &sibling_empty] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(sibling_settings.join("settings.json"), "{}").unwrap();
        std::fs::write(
            sibling_block.join("CLAUDE.md"),
            format!(
                "{}\n{}\n{}\n",
                crate::agent_block::START,
                crate::agent_block::TASTE,
                crate::agent_block::END
            ),
        )
        .unwrap();
        let env = [
            ("HOME".to_string(), home.display().to_string()),
            ("CLAUDE_CONFIG_DIR".to_string(), custom_dir.display().to_string()),
        ]
        .into();
        let (io, _) = Io::captured("", home.clone(), env);
        let found = config_dirs(&io);
        assert!(found.contains(&default_dir), "{found:?}");
        assert!(found.contains(&custom_dir), "{found:?}");
        assert!(found.contains(&sibling_settings), "{found:?}");
        assert!(found.contains(&sibling_block), "{found:?}");
        assert!(!found.contains(&sibling_empty), "{found:?}");
        let _ = std::fs::remove_dir_all(&home);
    }
}
