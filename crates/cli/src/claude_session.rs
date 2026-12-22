//! How we build and Loop lines reaching Claude Code at the start of each session via its
//! user-level `SessionStart` hook in `<config-dir>/settings.json`, instead of writing a block
//! into `CLAUDE.md`.
//!
//! - `login`, `loop connect`, and `switches-refresh` install one `SessionStart` hook entry in
//!   every Claude Code config folder we touch (`$CLAUDE_CONFIG_DIR`, `~/.claude`, and sibling
//!   `~/.claude*` folders that hold `settings.json` or an Impeccable block in `CLAUDE.md`).
//! - Once the user-level hook is wired, `login`, `switches-refresh`, and `loop connect` strip any
//!   legacy Impeccable block out of `CLAUDE.md` without touching the person's own notes.
//! - On `logout`, the hook stays wherever Loop is still connected (so Loop never falls back to
//!   writing `CLAUDE.md`) and is removed everywhere else.
use impeccable_common::Io;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Marks our standalone session-lines hook entry and tells `impeccable hook` which harness ran it.
const MARK: &str = "IMPECCABLE_HOOK_HARNESS=claude";
pub(crate) const TIMEOUT: u64 = 5;

pub(crate) fn command(launcher: &Path) -> String {
    command_for(&launcher.display().to_string(), cfg!(windows))
}

fn command_for(launcher: &str, windows: bool) -> String {
    // Claude Code runs hooks through Git Bash on Windows (#1462), where forward slashes and
    // POSIX single quotes keep spaces, apostrophes, and `$` literal across both platforms.
    let path = if windows { launcher.replace('\\', "/") } else { launcher.to_string() };
    let q = path.replace('\'', r"'\''");
    format!("{MARK} '{q}' hook")
}

/// `settings.json` as Claude Code reads it: missing is empty; unreadable or invalid JSON is an
/// error so a person's file with a typo is never overwritten without their other hooks.
fn read(path: &Path) -> Result<Value, String> {
    match std::fs::read(path) {
        Ok(bytes) if impeccable_common::jsonc::is_blank_bytes(&bytes) => Ok(json!({})),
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
    // A removal with no hook of ours there changes nothing: the person's file stays as written.
    if command.is_none() && our_hooks(&v).is_empty() {
        return Ok(false);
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
    let is_symlink = std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink());
    if command.is_none() && !is_symlink && v.as_object().is_some_and(|m| m.is_empty()) {
        // A hook left in a file we couldn't delete is still installed, so the caller must hear it.
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(true),
        };
    }
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let bytes = serde_json::to_string_pretty(&v).unwrap() + "\n";
    impeccable_common::fsx::write_atomic(&path, bytes.as_bytes()).map_err(|e| e.to_string())?;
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
    let isolated = crate::install_sign_in::own_home(&io.env);
    let mut candidates = Vec::new();
    if isolated {
        if let Some(dir) = io.env.get("CLAUDE_CONFIG_DIR").filter(|v| !v.is_empty()) {
            candidates.push(io.cwd.join(dir));
        }
    } else {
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
    if crate::loop_connect::write_launcher(io).is_err() {
        return wired(root);
    }
    let Some(launcher) = crate::loop_connect::launcher_path(io) else {
        return wired(root);
    };
    let _ = set(root, Some(&command(&launcher)));
    wired(root)
}

/// Install our standalone `SessionStart` hook into every Claude Code config folder we touch,
/// then strip any legacy Impeccable block from its `CLAUDE.md` once the hook is wired.
/// Holds connect's shared locks in the same order as `loop connect` so login never races a
/// concurrent connect or disconnect on `settings.json`.
pub(crate) fn install_all(io: &Io) {
    let Ok(_connect) = crate::loop_connect::connect_guard(io) else { return };
    let Ok(_mcp) = crate::loop_connect::mcp_guard(io) else { return };
    for root in config_dirs(io) {
        install_for(io, &root);
        if crate::switch_sync::claude_user_hook_wired(io, &root) {
            if crate::loop_connect::migrate_claude_taste_to_hook(io, &root).is_ok() {
                let _ = crate::agent_block::write_switches(&root.join("CLAUDE.md"), &[]);
            }
        }
    }
}

/// Remove our standalone `SessionStart` hook from every Claude Code config folder that does not
/// still have Loop connected (so Loop never falls back to writing `CLAUDE.md`).
/// Returns each file it could not clean, with why, so a sign-out can say so and fail.
pub(crate) fn remove_unused(io: &Io) -> Vec<(PathBuf, String)> {
    let busy = || vec![(PathBuf::new(), "loop connect is running; log out again in a moment".to_string())];
    let Ok(_connect) = crate::loop_connect::connect_guard(io) else { return busy() };
    let Ok(_mcp) = crate::loop_connect::mcp_guard(io) else { return busy() };
    let mut failed = Vec::new();
    for root in config_dirs(io) {
        if !crate::loop_connect::loop_enabled_for(io, "claude", &root) {
            let path = root.join("settings.json");
            // A file Claude Code can't read is only ours to report when our hook is written in it.
            if let Err(e) = set(&root, None) {
                if std::fs::read(&path).is_ok_and(|b| String::from_utf8_lossy(&b).contains(MARK)) {
                    failed.push((path, e));
                }
            }
        }
    }
    failed
}

#[cfg(test)]
mod tests {
    use super::*;

    // Catches (review): a sign-out deleting or rewriting a person's settings.json that holds no
    // Impeccable hook (an empty `hooks`, their own formatting).
    #[test]
    fn removing_with_no_hook_of_ours_leaves_the_file_as_written() {
        let root = std::env::temp_dir().join(format!("claude-session-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let settings = root.join("settings.json");
        for text in ["{\"hooks\":{}}", "{\n  \"model\": \"opus\"\n}\n"] {
            std::fs::write(&settings, text).unwrap();
            assert!(!set(&root, None).unwrap());
            assert_eq!(std::fs::read_to_string(&settings).unwrap(), text);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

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
            ("USERPROFILE".to_string(), home.display().to_string()),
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

        // Under an isolated IMPECCABLE_HOME, ignore ~/.claude and sibling ~/.claude* profiles.
        let own_home = home.join(".impeccable-isolated");
        let (iso_no_env, _) = Io::captured(
            "",
            home.clone(),
            [
                ("HOME".to_string(), home.display().to_string()),
                ("USERPROFILE".to_string(), home.display().to_string()),
                ("IMPECCABLE_HOME".to_string(), own_home.display().to_string()),
            ]
            .into(),
        );
        assert!(config_dirs(&iso_no_env).is_empty());
        let (iso_with_env, _) = Io::captured(
            "",
            home.clone(),
            [
                ("HOME".to_string(), home.display().to_string()),
                ("USERPROFILE".to_string(), home.display().to_string()),
                ("IMPECCABLE_HOME".to_string(), own_home.display().to_string()),
                ("CLAUDE_CONFIG_DIR".to_string(), custom_dir.display().to_string()),
            ]
            .into(),
        );
        assert_eq!(config_dirs(&iso_with_env), vec![custom_dir]);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn command_formats_unix_and_windows_paths_for_first_quoted() {
        let unix = command_for("/Users/O'Brien/.impeccable/bin/mcp", false);
        assert_eq!(unix, "IMPECCABLE_HOOK_HARNESS=claude '/Users/O'\\''Brien/.impeccable/bin/mcp' hook");
        assert_eq!(crate::switch_sync::first_quoted(&unix).as_deref(), Some("/Users/O'Brien/.impeccable/bin/mcp"));

        let win = command_for(r"C:\Users\O'Brien\.impeccable\bin\0.1.35\impeccable.exe", true);
        assert_eq!(win, "IMPECCABLE_HOOK_HARNESS=claude 'C:/Users/O'\\''Brien/.impeccable/bin/0.1.35/impeccable.exe' hook");
        assert_eq!(
            crate::switch_sync::first_quoted(&win).as_deref(),
            Some("C:/Users/O'Brien/.impeccable/bin/0.1.35/impeccable.exe")
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_settings_stays_linked_and_keeps_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("claude-session-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dotfiles = root.join("dotfiles");
        let claude = root.join(".claude");
        std::fs::create_dir_all(&dotfiles).unwrap();
        std::fs::create_dir_all(&claude).unwrap();
        let target = dotfiles.join("settings.json");
        let link = claude.join("settings.json");
        std::fs::write(&target, "{}\n").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let launcher = root.join("mcp");
        std::fs::write(&launcher, "#!/bin/sh\n").unwrap();
        let cmd = command(&launcher);
        assert!(set(&claude, Some(&cmd)).unwrap());
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(std::fs::read_to_string(&target).unwrap().contains(MARK));

        // Removing the only entry keeps the dotfiles symlink intact instead of unlinking it.
        assert!(set(&claude, None).unwrap());
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(read(&target).unwrap(), serde_json::json!({}));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn install_all_wires_hook_and_strips_legacy_claude_md_block() {
        let home = std::env::temp_dir().join(format!("claude-session-install-all-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let claude = home.join(".claude");
        let broken = home.join(".claude-broken");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::create_dir_all(&broken).unwrap();
        let legacy = format!(
            "# mine\n\n{}\n{}\n{}\n",
            crate::agent_block::START,
            crate::agent_block::TASTE,
            crate::agent_block::END
        );
        std::fs::write(claude.join("CLAUDE.md"), &legacy).unwrap();
        std::fs::write(broken.join("CLAUDE.md"), &legacy).unwrap();
        std::fs::write(broken.join("settings.json"), "{ invalid json").unwrap();

        let env = [
            ("HOME".to_string(), home.display().to_string()),
            ("USERPROFILE".to_string(), home.display().to_string()),
            ("IMPECCABLE_HOME".to_string(), home.join(".impeccable").display().to_string()),
        ]
        .into();
        let (io, _) = Io::captured("", home.clone(), env);
        install_all(&io);

        assert!(wired(&claude), "standalone hook wired");
        assert_eq!(std::fs::read_to_string(claude.join("CLAUDE.md")).unwrap(), "# mine\n");
        // An unparseable settings.json cannot be wired, so its CLAUDE.md block stays untouched.
        assert!(!wired(&broken));
        assert_eq!(std::fs::read_to_string(broken.join("CLAUDE.md")).unwrap(), legacy);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn install_all_preserves_saved_loop_taste_before_stripping_claude_md() {
        let home = std::env::temp_dir().join(format!("claude-session-migrate-taste-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let claude = home.join(".claude");
        let web_only = home.join(".claude-web");
        let support = home.join("Library/Application Support/Impeccable Reviews/Loop");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::create_dir_all(&web_only).unwrap();
        std::fs::create_dir_all(&support).unwrap();
        let legacy = format!(
            "# mine\n\n{}\n{}\n{}\n",
            crate::agent_block::START,
            crate::agent_block::TASTE,
            crate::agent_block::END
        );
        std::fs::write(claude.join("CLAUDE.md"), &legacy).unwrap();
        std::fs::write(web_only.join("CLAUDE.md"), &legacy).unwrap();
        std::fs::write(
            support.join("connect.json"),
            serde_json::json!({
                "taste": {
                    claude.join("CLAUDE.md").display().to_string(): "on"
                }
            })
            .to_string(),
        )
        .unwrap();

        let env = [
            ("HOME".to_string(), home.display().to_string()),
            ("USERPROFILE".to_string(), home.display().to_string()),
            ("IMPECCABLE_HOME".to_string(), home.join(".impeccable").display().to_string()),
        ]
        .into();
        let (io, _) = Io::captured("", home.clone(), env);
        install_all(&io);

        assert!(wired(&claude));
        assert_eq!(std::fs::read_to_string(claude.join("CLAUDE.md")).unwrap(), "# mine\n");
        assert!(crate::loop_connect::taste_enabled_for(&io, "claude", &claude));
        // A profile with no prior loop connect taste record stays controlled by How we build.
        assert!(!crate::loop_connect::taste_enabled_for(&io, "claude", &web_only));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn install_all_waits_for_connect_lock_and_preserves_loop_hooks() {
        use std::os::fd::AsRawFd;
        let home = std::env::temp_dir().join(format!("claude-session-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let claude = home.join(".claude");
        let support = home.join("Library/Application Support/Impeccable Reviews/Loop");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::create_dir_all(&support).unwrap();
        let lock_path = support.join(".connect.lock");
        let lock_file = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(&lock_path).unwrap();
        // SAFETY: exclusive flock on a descriptor this test owns.
        assert_eq!(unsafe { libc::flock(lock_file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0);

        let settings = claude.join("settings.json");
        let writer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            std::fs::write(
                &settings,
                serde_json::json!({
                    "hooks": {
                        "Stop": [{"hooks": [{"type": "command", "command": "loop-hook claude lifecycle"}]}]
                    }
                })
                .to_string(),
            )
            .unwrap();
            drop(lock_file);
        });

        let env = [
            ("HOME".to_string(), home.display().to_string()),
            ("USERPROFILE".to_string(), home.display().to_string()),
            ("IMPECCABLE_HOME".to_string(), home.join(".impeccable").display().to_string()),
        ]
        .into();
        let (io, _) = Io::captured("", home.clone(), env);
        install_all(&io);
        writer.join().unwrap();

        let v = read(&claude.join("settings.json")).unwrap();
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], "loop-hook claude lifecycle");
        assert!(wired(&claude));
        let _ = std::fs::remove_dir_all(&home);
    }
}
