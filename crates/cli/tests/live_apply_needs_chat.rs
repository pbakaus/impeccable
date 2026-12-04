//! REN-2728 (#1703): with no chat session polling, Apply tells the page why
//! and what to do next, before it touches the staged edits.

#![cfg(unix)]

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};

fn http(port: u16, method: &str, target: &str, body: Option<&str>) -> (u16, Value) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    s.set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    let body = body.unwrap_or("");
    let req = format!(
        "{method} {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let text = String::from_utf8_lossy(&out).into_owned();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let raw = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b)
        .unwrap_or_default();
    let json_start = raw.find('{').unwrap_or(0);
    let json_end = raw.rfind('}').map(|i| i + 1).unwrap_or(raw.len());
    (
        status,
        serde_json::from_str(&raw[json_start..json_end]).unwrap_or(Value::Null),
    )
}

fn wait_for(p: &Path, secs: u64) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    while !p.exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    p.exists()
}

/// Stops the server even when an assert fails. The reaper holds a pipe to
/// this process, so a killed test run stops the server too (#717).
struct Server {
    child: std::process::Child,
    reaper: std::process::Child,
    dir: PathBuf,
    port: u16,
    token: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.reaper.kill();
        let _ = self.reaper.wait();
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn start(name: &str, mode: Option<&str>) -> Server {
    let dir = std::env::temp_dir().join(format!("impeccable-apply-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_impeccable"));
    cmd.arg("live-server")
        .current_dir(&dir)
        .env_remove("IMPECCABLE_LIVE_COPY_AGENT")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Some(mode) = mode {
        cmd.env("IMPECCABLE_LIVE_COPY_AGENT", mode);
    }
    let child = cmd.spawn().expect("spawn live-server");
    let reaper = std::process::Command::new("sh")
        .args(["-c", &format!("cat >/dev/null; kill {}", child.id())])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn reaper");
    let pid_file = dir.join(".impeccable/live/server.json");
    let mut server = Server {
        child,
        reaper,
        dir,
        port: 0,
        token: String::new(),
    };
    assert!(wait_for(&pid_file, 10), "server pid file never appeared");
    let info: Value = serde_json::from_str(&std::fs::read_to_string(&pid_file).unwrap()).unwrap();
    server.port = info["port"].as_u64().expect("port") as u16;
    server.token = info["token"].as_str().expect("token").to_string();
    server
}

fn apply(server: &Server) -> (u16, Value) {
    let (port, token) = (server.port, server.token.as_str());
    let edit = json!({ "token": token, "id": "a1b2c3d4", "pageUrl": "/", "element": {},
        "ops": [{ "ref": "main>h1", "tag": "h1", "originalText": "Hello", "newText": "Hi there" }] });
    let (st, out) = http(
        port,
        "POST",
        &format!("/manual-edit-stash?token={token}"),
        Some(&edit.to_string()),
    );
    assert_eq!(st, 200, "{out}");
    let res = http(
        port,
        "POST",
        &format!("/manual-edit-commit?token={token}&pageUrl=%2F&async=1"),
        None,
    );
    let (_, status) = http(
        port,
        "GET",
        &format!("/manual-edit-stash?token={token}"),
        None,
    );
    assert_eq!(
        status["totalCount"], 1,
        "the staged edit stays for a later Apply: {status}"
    );
    res
}

#[test]
fn apply_without_a_chat_session_names_the_next_step() {
    let server = start("no-chat", None);
    let (st, body) = apply(&server);
    assert_eq!(st, 409, "{body}");
    assert_eq!(
        body["message"],
        "Apply needs your chat agent: start live mode in your chat, then press Apply again.",
        "{body}"
    );
}

#[test]
fn apply_with_a_removed_agent_says_it_was_removed() {
    let server = start("codex", Some("codex"));
    let (st, body) = apply(&server);
    assert_eq!(st, 409, "{body}");
    let message = body["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("codex was removed") && !message.contains('\n'),
        "{body}"
    );
}
