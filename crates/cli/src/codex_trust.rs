//! Codex runs a hook from a person's `hooks.json` only once it is trusted: its
//! `hooks.state."<key>".trusted_hash` in CODEX_HOME/config.toml must equal the hook's
//! current hash (REN-2057). Connect trusts the hooks it wrote, and only those, the way
//! Codex's own hook review does: Codex's app server names each hook's key and hash
//! (`hooks/list`) and writes the trust (`config/batchWrite`). Disconnect takes it back.
use impeccable_common::Io;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(15);

/// A hook connect wrote, as the engine wrote it: its command and timeout.
pub(crate) type Written = (String, Option<u64>);

/// The timeouts written on Codex's two Impeccable design-hook entries (`PostToolUse`, `Stop`).
const SKILL_HOOK_TIMEOUTS: &[u64] = &[5, 30];

/// Trusts each hook in `home/hooks.json` that connect wrote (`written`), then checks
/// that Codex reads every one of them as trusted.
pub(crate) fn trust(exe: &Path, home: &Path, written: &[Written]) -> Result<(), String> {
    trust_in(exe, home, &home.join("hooks.json"), home, written)
}

/// Trusts each hook in `file` (discovered by Codex for `cwd`) that matches `written`,
/// then checks that Codex reads every one of them as trusted.
pub(crate) fn trust_in(
    exe: &Path,
    home: &Path,
    file: &Path,
    cwd: &Path,
    written: &[Written],
) -> Result<(), String> {
    let mut server = Server::start(exe, home, cwd)?;
    let hooks = server.ours_in(file, cwd, written)?;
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
        .ours_in(file, cwd, written)?
        .iter()
        .any(|h| h["trustStatus"] != "trusted")
    {
        return Err("Codex still reads Impeccable's hooks as untrusted".into());
    }
    Ok(())
}

/// Impeccable's own user-scope skill hooks (`PostToolUse` + `Stop`) currently present in
/// `codex_home/hooks.json`, matched strictly against the exact launcher command Impeccable writes.
/// Returns empty when none are present so callers never trust unrelated hooks or spawn Codex.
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
    let expected = expected_skill_hooks(&homes, true);
    if suffixes(&file, &expected).is_empty() {
        vec![]
    } else {
        expected
    }
}

/// Impeccable's own project-scope skill hooks currently present in `<project>/.codex/hooks.json`,
/// matched strictly against the exact relative launcher command Impeccable writes.
fn project_skill_hooks(project_root: &Path) -> Option<(PathBuf, Vec<Written>)> {
    let file = project_root.join(".codex/hooks.json");
    if !file.is_file() {
        return None;
    }
    let root_str = project_root.to_string_lossy().into_owned();
    let expected = expected_skill_hooks(&[root_str], false);
    (!suffixes(&file, &expected).is_empty()).then_some((file, expected))
}

fn expected_skill_hooks(roots: &[String], absolute: bool) -> Vec<Written> {
    let mut out = Vec::new();
    for root in roots {
        let Some(quoted) = impeccable_skills::hook_manifest::quoted_launcher_path(root, ".agents", absolute) else {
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

/// Best-effort trust for Impeccable's Codex skill hooks after `install`, `update`, `hooks on`,
/// or `doctor --fix` so Codex doesn't greet the person with a "Hooks need review" dialog.
/// Never touches third-party hooks, and skips when no Impeccable skill hooks are present.
pub(crate) fn trust_skill_hooks(args: &[String], io: &Io) {
    if !cfg!(unix)
        || io.env("CI").is_some_and(|v| !v.is_empty())
        || args.iter().any(|a| matches!(a.as_str(), "-h" | "--help" | "--no-hooks"))
    {
        return;
    }
    let codex_root = match io.env("CODEX_HOME").filter(|v| !v.is_empty()) {
        Some(dir) => io.cwd.join(dir),
        None => match io.home() {
            Some(h) => h.join(".codex"),
            None => return,
        },
    };
    let user_only = args.iter().any(|a| {
        matches!(a.as_str(), "--user" | "--global" | "--scope=user" | "--scope=global")
    }) || args.windows(2).any(|w| {
        w[0] == "--scope" && matches!(w[1].as_str(), "user" | "global")
    });
    let project_only = args.iter().any(|a| matches!(a.as_str(), "--project" | "--scope=project"))
        || args.windows(2).any(|w| w[0] == "--scope" && w[1] == "project");
    let user = if project_only {
        vec![]
    } else {
        user_skill_hooks(io, &codex_root)
    };
    let sys = impeccable_skills::providers::Sys::new(io.env.clone(), io.cwd.to_string_lossy().into_owned());
    let project_root = PathBuf::from(sys.find_project_root());
    let has_codex_home = codex_root.is_dir()
        || io.env("IMPECCABLE_CODEX_BIN").is_some_and(|v| !v.is_empty());
    let project = if !user_only
        && has_codex_home
        && project_root != codex_root
        && !sys.is_home_dir(&project_root.to_string_lossy())
    {
        project_skill_hooks(&project_root)
    } else {
        None
    };
    if user.is_empty() && project.is_none() {
        return;
    }
    let Some((exe, codex_home)) = crate::loop_connect::codex(io) else { return };
    if !user.is_empty() {
        let _ = trust(&exe, &codex_home, &user);
    }
    if let Some((file, written)) = project {
        let _ = trust_in(&exe, &codex_home, &file, &project_root, &written);
    }
}

/// Takes back the trust `trust` wrote, while the hooks are still in `hooks.json`.
pub(crate) fn untrust(exe: &Path, home: &Path, written: &[Written]) -> Result<(), String> {
    let mut server = Server::start(exe, home, home)?;
    let edits: Vec<Value> = server
        .ours_in(&home.join("hooks.json"), home, written)?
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
    let Some(doc) = std::fs::read(hooks_json)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
    else {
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
    fn start(exe: &Path, home: &Path, cwd: &Path) -> Result<Server, String> {
        let mut child = Command::new(exe)
            .arg("app-server")
            .env("CODEX_HOME", home)
            .current_dir(cwd)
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

    /// Codex's own listing of the hooks matching `written` in `file`, matched by file and position.
    fn ours_in(&mut self, file: &Path, cwd: &Path, written: &[Written]) -> Result<Vec<Value>, String> {
        let suffixes = suffixes(file, written);
        if suffixes.is_empty() {
            return Ok(vec![]);
        }
        let file = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
        let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        let listed = self.call("hooks/list", json!({ "cwds": [cwd] }))?;
        Ok(listed["data"][0]["hooks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|h| {
                let source = h["sourcePath"].as_str().map(Path::new);
                source.is_some_and(|s| s.canonicalize().is_ok_and(|s| s == file))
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
        let env = [("HOME".to_string(), home_str)].into();
        let (io, _) = Io::captured("", dir.clone(), env);
        let found = user_skill_hooks(&io, &codex);
        let mut matched = suffixes(&codex.join("hooks.json"), &found);
        matched.sort();
        assert_eq!(matched, [":post_tool_use:1:0", ":stop:0:0"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
