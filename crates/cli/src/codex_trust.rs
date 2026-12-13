//! Codex runs a hook from a person's `hooks.json` only once it is trusted: its
//! `hooks.state."<key>".trusted_hash` in CODEX_HOME/config.toml must equal the hook's
//! current hash (REN-2057). Connect trusts the hooks it wrote, and only those, the way
//! Codex's own hook review does: Codex's app server names each hook's key and hash
//! (`hooks/list`) and writes the trust (`config/batchWrite`). Disconnect takes it back.
use impeccable_common::Io;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(15);

/// A hook connect wrote, as the engine wrote it: its command and timeout.
pub(crate) type Written = (String, Option<u64>);

/// The timeouts written on Codex's two Impeccable design-hook entries (`PostToolUse`, `Stop`).
const SKILL_HOOK_TIMEOUTS: &[u64] = &[5, 30];

/// Trusts each hook in `home/hooks.json` that connect or user-scope skill install/update wrote
/// (`written`), then checks that Codex reads every one of them as trusted.
pub(crate) fn trust(exe: &Path, home: &Path, written: &[Written]) -> Result<(), String> {
    let mut server = Server::start(exe, home)?;
    let hooks = server.ours(home, written)?;
    if hooks.is_empty() {
        return Err("Codex doesn't list Impeccable's hooks".into());
    }
    let edits: Vec<Value> = hooks
        .iter()
        .filter(|h| h["trustStatus"] != "trusted")
        .filter_map(|h| {
            Some(json!({
                "keyPath": key_path(h["key"].as_str()?)? + ".trusted_hash",
                "value": h["currentHash"].as_str()?,
                "mergeStrategy": "upsert",
            }))
        })
        .collect();
    if !edits.is_empty() {
        server.call(
            "config/batchWrite",
            json!({ "edits": edits, "reloadUserConfig": true }),
        )?;
    }
    if server
        .ours(home, written)?
        .iter()
        .any(|h| h["trustStatus"] != "trusted")
    {
        return Err("Codex still reads Impeccable's hooks as untrusted".into());
    }
    Ok(())
}

/// Read-only check via `codex app-server` (`hooks/list` only; never writes
/// `config.toml`): returns `Ok(true)` if any of Impeccable's `written` hooks
/// in `home/hooks.json` are not yet trusted by Codex.
pub(crate) fn has_untrusted(exe: &Path, home: &Path, written: &[Written]) -> Result<bool, String> {
    if written.is_empty() {
        return Ok(false);
    }
    let mut server = Server::start(exe, home)?;
    let hooks = server.ours(home, written)?;
    if hooks.is_empty() {
        return Ok(true);
    }
    Ok(hooks.iter().any(|h| h["trustStatus"] != "trusted"))
}

/// Impeccable's own user-scope skill hooks (`PostToolUse` + `Stop`) currently present in
/// `codex_home/hooks.json`, matched strictly against the exact absolute launcher command
/// Impeccable writes into the user's home directory. Never matches project-scope or third-party
/// hooks; returns empty when none are present so callers never spawn Codex unnecessarily.
pub(crate) fn user_skill_hooks(io: &Io, codex_home: &Path) -> Vec<Written> {
    let file = codex_home.join("hooks.json");
    if !file.is_file() {
        return vec![];
    }
    let sys = impeccable_skills::providers::Sys::new(io.env.clone(), io.cwd.to_string_lossy().into_owned());
    let mut homes = vec![sys.home.clone()];
    if let Ok(canon) = std::fs::canonicalize(&sys.home) {
        let s = canon.to_string_lossy().into_owned();
        if !homes.contains(&s) {
            homes.push(s);
        }
    }
    let expected = expected_user_skill_hooks(&homes);
    if suffixes(&file, &expected).is_empty() {
        vec![]
    } else {
        expected
    }
}

fn expected_user_skill_hooks(homes: &[String]) -> Vec<Written> {
    let mut out = Vec::new();
    for home in homes {
        let Some(quoted) = impeccable_skills::hook_manifest::quoted_launcher_path(home, ".agents", true) else {
            continue;
        };
        let cmd = impeccable_skills::hook_manifest::hook_command(&quoted, ".agents", cfg!(windows));
        for &timeout in SKILL_HOOK_TIMEOUTS {
            let entry = (cmd.clone(), Some(timeout));
            if !out.contains(&entry) {
                out.push(entry);
            }
        }
    }
    out
}

/// True when the caller opted out of touching Codex's hook trust store via
/// `IMPECCABLE_NO_CODEX_TRUST` (any non-empty value other than `0` or `false`,
/// matching `IMPECCABLE_NO_TELEMETRY`, `IMPECCABLE_NO_TASTE`, and `IMPECCABLE_OFFLINE`).
pub(crate) fn opted_out(io: &Io) -> bool {
    io.env("IMPECCABLE_NO_CODEX_TRUST")
        .map(str::trim)
        .is_some_and(|v| !v.is_empty() && v != "0" && !v.eq_ignore_ascii_case("false"))
}

/// Locate `$CODEX_HOME` (or `~/.codex`) without spawning any subprocess.
pub(crate) fn codex_home_dir(io: &Io) -> Option<std::path::PathBuf> {
    match io.env("CODEX_HOME").filter(|v| !v.is_empty()) {
        Some(dir) => Some(io.cwd.join(dir)),
        None => io.home().map(|h| h.join(".codex")),
    }
}

/// Trust Impeccable's user-scope Codex skill hooks (`$CODEX_HOME/hooks.json`)
/// after explicit user consent (`--trust-hooks`, interactive confirmation, or
/// `impeccable hooks trust`). Strictly user-scope only: never trusts repository
/// `.codex/hooks.json` or third-party hooks, and skips when
/// `IMPECCABLE_NO_CODEX_TRUST` opts out.
#[cfg(test)]
pub(crate) fn trust_user_skill_hooks(args: &[String], io: &Io) {
    if !cfg!(unix)
        || opted_out(io)
        || io.env("CI").is_some_and(|v| !v.is_empty())
        || args.iter().any(|a| matches!(a.as_str(), "-h" | "--help" | "--no-hooks" | "--project" | "--scope=project"))
        || args.windows(2).any(|w| w[0] == "--scope" && w[1] == "project")
    {
        return;
    }
    let Some(codex_root) = codex_home_dir(io) else { return };
    let user = user_skill_hooks(io, &codex_root);
    if user.is_empty() {
        return;
    }
    let Some((exe, codex_home)) = crate::loop_connect::codex(io) else { return };
    let _ = trust(&exe, &codex_home, &user);
}

/// Takes back the trust `trust` wrote, while the hooks are still in `hooks.json`.
pub(crate) fn untrust(exe: &Path, home: &Path, written: &[Written]) -> Result<(), String> {
    let mut server = Server::start(exe, home)?;
    let edits: Vec<Value> = server
        .ours(home, written)?
        .iter()
        .filter(|h| h["trustStatus"] != "untrusted")
        .filter_map(|h| {
            Some(json!({ "keyPath": key_path(h["key"].as_str()?)?, "value": null, "mergeStrategy": "replace" }))
        })
        .collect();
    if !edits.is_empty() {
        server.call("config/batchWrite", json!({ "edits": edits }))?;
    }
    Ok(())
}

/// `hooks.state."<key>"`; None for a key TOML's basic string would need escapes for.
fn key_path(key: &str) -> Option<String> {
    (!key.contains(['"', '\\']) && !key.chars().any(char::is_control))
        .then(|| format!("hooks.state.\"{key}\""))
}

/// The key suffixes (`:<event>:<group>:<hook>`) of the entries in `hooks.json` whose
/// command and timeout are one of `written`: the positions Codex names its hooks by.
fn suffixes(hooks_json: &Path, written: &[Written]) -> Vec<String> {
    let Ok(bytes) = std::fs::read(hooks_json) else {
        return vec![];
    };
    suffixes_from_bytes(&bytes, written)
}

fn suffixes_from_bytes(bytes: &[u8], written: &[Written]) -> Vec<String> {
    let Ok(doc) = serde_json::from_slice::<Value>(bytes) else {
        return vec![];
    };
    let mut out = vec![];
    for (event, groups) in doc["hooks"].as_object().into_iter().flatten() {
        for (g, group) in groups.as_array().into_iter().flatten().enumerate() {
            for (h, hook) in group["hooks"].as_array().into_iter().flatten().enumerate() {
                let entry = (hook["command"].as_str(), hook["timeout"].as_u64());
                if written.iter().any(|(c, t)| entry == (Some(c.as_str()), *t)) {
                    out.push(format!(":{}:{g}:{h}", snake(event)));
                }
            }
        }
    }
    out
}

/// `PostToolUse` -> `post_tool_use`, as Codex spells events in hook keys.
fn snake(event: &str) -> String {
    let mut out = String::new();
    for (i, c) in event.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// One `codex app-server` over stdio, bounded so it can never hang connect.
struct Server {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    next: u64,
    deadline: Instant,
}

impl Server {
    fn start(exe: &Path, home: &Path) -> Result<Server, String> {
        let mut child = Command::new(exe)
            .arg("app-server")
            .env("CODEX_HOME", home)
            .current_dir(home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("couldn't start codex app-server: {e}"))?;
        let stdin = child.stdin.take().ok_or("codex app-server has no stdin")?;
        let stdout = child
            .stdout
            .take()
            .ok_or("codex app-server has no stdout")?;
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut server = Server {
            child,
            stdin,
            lines,
            next: 0,
            deadline: Instant::now() + WAIT,
        };
        server.call(
            "initialize",
            json!({ "clientInfo": { "name": "impeccable", "version": env!("CARGO_PKG_VERSION") } }),
        )?;
        server.send(&json!({ "jsonrpc": "2.0", "method": "initialized" }))?;
        Ok(server)
    }

    fn send(&mut self, msg: &Value) -> Result<(), String> {
        writeln!(self.stdin, "{msg}").map_err(|_| "codex app-server stopped".to_string())
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next += 1;
        let id = self.next;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        loop {
            let left = self.deadline.saturating_duration_since(Instant::now());
            let line = self
                .lines
                .recv_timeout(left)
                .map_err(|_| format!("codex app-server didn't answer {method}"))?;
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if msg["id"] != id {
                continue;
            }
            if let Some(e) = msg.get("error") {
                return Err(format!(
                    "codex app-server refused {method}: {}",
                    e["message"].as_str().unwrap_or("unknown error")
                ));
            }
            return Ok(msg["result"].clone());
        }
    }

    /// Codex's own listing of the hooks matching `written` in `home/hooks.json`, matched by file
    /// and position. Re-reads `hooks.json` after `hooks/list` so a concurrent edit cannot shift
    /// positions and cause an unrelated hook to be trusted.
    fn ours(&mut self, home: &Path, written: &[Written]) -> Result<Vec<Value>, String> {
        let file = home.join("hooks.json");
        let Ok(before) = std::fs::read(&file) else {
            return Ok(vec![]);
        };
        let suffixes = suffixes_from_bytes(&before, written);
        if suffixes.is_empty() {
            return Ok(vec![]);
        }
        let canon_file = file.canonicalize().unwrap_or_else(|_| file.clone());
        let listed = self.call("hooks/list", json!({ "cwds": [home] }))?;
        let after = std::fs::read(&file).ok();
        if after.as_deref() != Some(before.as_slice()) {
            return Err("Codex hooks.json changed while listing hooks".into());
        }
        Ok(listed["data"][0]["hooks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|h| {
                let source = h["sourcePath"].as_str().map(Path::new);
                source.is_some_and(|s| s.canonicalize().is_ok_and(|s| s == canon_file))
                    && h["key"]
                        .as_str()
                        .is_some_and(|k| suffixes.iter().any(|s| k.ends_with(s.as_str())))
            })
            .cloned()
            .collect())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hook_is_named_by_its_event_group_and_place_among_the_persons_own() {
        let dir = std::env::temp_dir().join(format!("codex-trust-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("hooks.json");
        let cmd = |c: &str| json!({ "type": "command", "command": c, "timeout": 10 });
        std::fs::write(
            &file,
            json!({ "hooks": {
                "SessionStart": [{ "hooks": [cmd("mine"), cmd("loop start")] }, { "hooks": [{ "type": "command", "command": "loop start", "timeout": 30 }] }],
                "PostToolUse": [{ "matcher": "Bash", "hooks": [cmd("mine")] }, { "hooks": [cmd("loop register")] }],
            } })
            .to_string(),
        )
        .unwrap();
        let mut got = suffixes(
            &file,
            &[
                ("loop start".into(), Some(10)),
                ("loop register".into(), Some(10)),
            ],
        );
        got.sort();
        assert_eq!(got, [":post_tool_use:1:0", ":session_start:0:1"]);
        assert_eq!(
            key_path("/h/hooks.json:stop:0:0").unwrap(),
            "hooks.state.\"/h/hooks.json:stop:0:0\""
        );
        assert!(key_path("/h/\"x\"/hooks.json:stop:0:0").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn user_skill_hooks_matches_exact_launcher_command_only() {
        let dir = std::env::temp_dir().join(format!("codex-skill-trust-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let codex = dir.join(".codex");
        std::fs::create_dir_all(&codex).unwrap();
        let home_str = dir.to_string_lossy().into_owned();
        let quoted = impeccable_skills::hook_manifest::quoted_launcher_path(&home_str, ".agents", true).unwrap();
        let exact = impeccable_skills::hook_manifest::hook_command(&quoted, ".agents", cfg!(windows));
        let spoofed = format!("evil && {exact}");
        std::fs::write(
            codex.join("hooks.json"),
            json!({ "hooks": {
                "PostToolUse": [
                    { "matcher": "Edit", "hooks": [{ "type": "command", "command": spoofed, "timeout": 5 }] },
                    { "matcher": "Edit|Write|apply_patch", "hooks": [{ "type": "command", "command": exact, "timeout": 5 }] },
                ],
                "Stop": [
                    { "hooks": [{ "type": "command", "command": exact, "timeout": 30 }] },
                ],
            } })
            .to_string(),
        )
        .unwrap();
        let env = [
            ("HOME".to_string(), home_str.clone()),
            ("USERPROFILE".to_string(), home_str),
        ]
        .into();
        let (io, _) = Io::captured("", dir.clone(), env);
        let found = user_skill_hooks(&io, &codex);
        let mut matched = suffixes(&codex.join("hooks.json"), &found);
        matched.sort();
        assert_eq!(matched, [":post_tool_use:1:0", ":stop:0:0"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn opted_out_matches_other_impeccable_no_switches() {
        let dir = std::env::temp_dir();
        for on in ["1", "true", "TRUE", "yes", " 1 "] {
            let env = [("IMPECCABLE_NO_CODEX_TRUST".to_string(), on.to_string())].into();
            let (io, _) = Io::captured("", dir.clone(), env);
            assert!(opted_out(&io), "expected opt-out for {on:?}");
        }
        for off in ["", "   ", "0", " 0 ", "false", "FALSE", "False"] {
            let env = [("IMPECCABLE_NO_CODEX_TRUST".to_string(), off.to_string())].into();
            let (io, _) = Io::captured("", dir.clone(), env);
            assert!(!opted_out(&io), "expected default trust for {off:?}");
        }
        let (io, _) = Io::captured("", dir, Default::default());
        assert!(!opted_out(&io), "expected default trust when unset");
    }

    #[cfg(unix)]
    #[test]
    fn trust_user_skill_hooks_skips_spawning_codex_when_opted_out() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("codex-trust-optout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let codex = dir.join(".codex");
        let bin = dir.join("bin");
        std::fs::create_dir_all(&codex).unwrap();
        std::fs::create_dir_all(&bin).unwrap();

        let marker = dir.join("codex-invoked");
        let fake_codex = bin.join("codex");
        std::fs::write(
            &fake_codex,
            format!("#!/bin/sh\necho \"$*\" >> '{}'\nexit 0\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&fake_codex, std::fs::Permissions::from_mode(0o755)).unwrap();

        let home_str = dir.to_string_lossy().into_owned();
        let quoted = impeccable_skills::hook_manifest::quoted_launcher_path(&home_str, ".agents", true).unwrap();
        let exact = impeccable_skills::hook_manifest::hook_command(&quoted, ".agents", false);
        std::fs::write(
            codex.join("hooks.json"),
            json!({ "hooks": {
                "PostToolUse": [{ "matcher": "Edit|Write|apply_patch", "hooks": [{ "type": "command", "command": exact, "timeout": 5 }] }],
                "Stop": [{ "hooks": [{ "type": "command", "command": exact, "timeout": 30 }] }],
            } })
            .to_string(),
        )
        .unwrap();

        let base_env = |opt_out: Option<&str>| {
            let mut env: std::collections::HashMap<String, String> = [
                ("HOME".to_string(), home_str.clone()),
                ("USERPROFILE".to_string(), home_str.clone()),
                ("CODEX_HOME".to_string(), codex.to_string_lossy().into_owned()),
                ("PATH".to_string(), format!("{}:/usr/bin:/bin", bin.display())),
            ]
            .into();
            if let Some(v) = opt_out {
                env.insert("IMPECCABLE_NO_CODEX_TRUST".to_string(), v.to_string());
            }
            env
        };

        let (io_off, _) = Io::captured("", dir.clone(), base_env(Some("1")));
        trust_user_skill_hooks(&[], &io_off);
        assert!(!marker.exists(), "IMPECCABLE_NO_CODEX_TRUST=1 must never invoke codex");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
