#![cfg(unix)]
use impeccable_mcp::{attach, serve_session, Failure, Upstream};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Cursor;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

struct RecordingUpstream {
    tools: Value,
    instructions: Option<&'static str>,
    calls: Mutex<Vec<Value>>,
}

impl RecordingUpstream {
    fn with_tools(tools: Value) -> Arc<Self> {
        Arc::new(Self { tools, instructions: None, calls: Mutex::new(Vec::new()) })
    }
    fn with_instructions(instructions: &'static str) -> Arc<Self> {
        Arc::new(Self { tools: json!([]), instructions: Some(instructions), calls: Mutex::new(Vec::new()) })
    }
}

impl Upstream for RecordingUpstream {
    fn sign_in(&self) -> Result<(), String> {
        Ok(())
    }

    fn call(&self, request: &Value) -> Result<Value, Failure> {
        let method = request["method"].as_str().unwrap_or("");
        if method == "tools/call" {
            self.calls.lock().unwrap().push(request.clone());
        }
        let result = match method {
            "initialize" => {
                let mut r = json!({
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "serverInfo": { "name": "impeccable", "version": "test" }
                });
                if let Some(text) = self.instructions {
                    r["instructions"] = json!(text);
                }
                r
            }
            "tools/list" => json!({ "tools": self.tools }),
            _ => json!({ "content": [{ "type": "text", "text": "ok" }] }),
        };
        Ok(json!({ "jsonrpc": "2.0", "id": request["id"], "result": result }))
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "impeccable-mcp-attach-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_session(
    upstream: Arc<RecordingUpstream>,
    home: &Path,
    cwd: &Path,
    frames: &[Value],
) -> Vec<Value> {
    let mut env = HashMap::new();
    env.insert("HOME".into(), home.display().to_string());
    let input: String = frames.iter().map(|f| format!("{f}\n")).collect();
    let mut out = Vec::new();
    let mut err = Vec::new();
    serve_session(
        Cursor::new(input),
        &mut out,
        &mut err,
        upstream,
        None,
        Some((&env, cwd)),
    );
    String::from_utf8(out)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn listed_names(reply: &Value) -> Vec<String> {
    reply["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_string))
        .collect()
}

#[test]
fn tools_list_includes_loop_attach_only_when_loop_post_is_listed_and_renames_for_antigravity() {
    let home = temp_dir("list");
    let cwd = home.join("work");
    std::fs::create_dir_all(&cwd).unwrap();

    // 1. Claude Code with loop.post -> lists loop.attach
    let up = RecordingUpstream::with_tools(json!([
        { "name": "loop.post", "inputSchema": { "type": "object", "properties": {} } },
        { "name": "taste.get", "inputSchema": { "type": "object", "properties": {} } }
    ]));
    let replies = run_session(
        up,
        &home,
        &cwd,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "claude-code" } } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        ],
    );
    let names = listed_names(&replies[1]);
    assert!(names.iter().any(|n| n == "loop.attach"), "expected loop.attach in {names:?}");

    // 2. Antigravity -> renames loop.attach to loop_attach
    let up = RecordingUpstream::with_tools(json!([
        { "name": "loop.post", "inputSchema": { "type": "object", "properties": {} } }
    ]));
    let replies = run_session(
        up,
        &home,
        &cwd,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "antigravity-client" } } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        ],
    );
    let names = listed_names(&replies[1]);
    assert!(names.iter().any(|n| n == "loop_attach"), "expected loop_attach in {names:?}");

    // 3. Blocking-only client -> strips loop.attach along with other Loop tools
    let up = RecordingUpstream::with_tools(json!([
        { "name": "loop.post", "inputSchema": { "type": "object", "properties": {} } },
        { "name": "taste.get", "inputSchema": { "type": "object", "properties": {} } }
    ]));
    let replies = run_session(
        up,
        &home,
        &cwd,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "claude-ai" } } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        ],
    );
    let names = listed_names(&replies[1]);
    assert!(!names.iter().any(|n| n.starts_with("loop")), "blocking client leaked Loop tools: {names:?}");

    // 4. Signed out / no loop.post -> omits loop.attach
    let up = RecordingUpstream::with_tools(json!([
        { "name": "taste.get", "inputSchema": { "type": "object", "properties": {} } }
    ]));
    let replies = run_session(
        up,
        &home,
        &cwd,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "claude-code" } } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        ],
    );
    let names = listed_names(&replies[1]);
    assert!(!names.iter().any(|n| n == "loop.attach"), "unexpected loop.attach without loop.post: {names:?}");

    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn loop_attach_writes_locally_merges_replaces_clears_and_never_contacts_upstream() {
    let home = temp_dir("lifecycle");
    let cwd = home.join("project");
    std::fs::create_dir_all(&cwd).unwrap();

    let up = RecordingUpstream::with_tools(json!([
        { "name": "loop.post", "inputSchema": { "type": "object", "properties": {} } }
    ]));
    let replies = run_session(
        up.clone(),
        &home,
        &cwd,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "claude-code" } } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
                "name": "loop.attach",
                "arguments": {
                    "from": "ui-polish",
                    "files": ["Decks/Q1 Launch.key"],
                    "urls": ["http://localhost:5173"],
                    "hosts": ["staging.example.com"],
                    "apps": ["Keynote"]
                }
            } }),
            // Second call uses underscore spelling and omits `from`: inherits session's `ui-polish` and merges!
            json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {
                "name": "loop_attach",
                "arguments": {
                    "hosts": ["app.staging.example.com"]
                }
            } }),
        ],
    );

    // Zero tools/call frames ever left the machine!
    assert!(up.calls.lock().unwrap().is_empty(), "loop.attach must never call upstream");
    assert_eq!(replies[1]["result"]["isError"], json!(false));
    assert_eq!(replies[2]["result"]["isError"], json!(false));
    assert_eq!(replies[2]["result"]["structuredContent"]["counts"]["hosts"], json!(2));

    let dir = home.join("Library/Application Support/Impeccable Reviews/Loop/attachments");
    let dir_meta = std::fs::symlink_metadata(&dir).unwrap();
    assert_eq!(dir_meta.mode() & 0o777, 0o700);

    let file_name = attach::Key::Label("ui-polish".into()).file_name().unwrap();
    let file_path = dir.join(&file_name);
    let file_meta = std::fs::symlink_metadata(&file_path).unwrap();
    assert_eq!(file_meta.mode() & 0o777, 0o600);

    let saved: Value = serde_json::from_slice(&std::fs::read(&file_path).unwrap()).unwrap();
    assert_eq!(saved["version"], json!(1));
    assert!(saved["updatedAt"].as_i64().unwrap() > 0);
    assert_eq!(saved["from"], json!("ui-polish"));
    assert_eq!(saved["cwd"], json!(cwd.display().to_string()));
    assert_eq!(saved["files"], json!([cwd.join("Decks/Q1 Launch.key").display().to_string()]));
    assert_eq!(saved["urls"], json!(["http://localhost:5173"]));
    assert_eq!(saved["hosts"], json!(["staging.example.com", "app.staging.example.com"]));
    assert_eq!(saved["apps"], json!(["Keynote"]));

    // Replace overwrites previous fields, and clear removes the file cleanly.
    let replies2 = run_session(
        up.clone(),
        &home,
        &cwd,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "claude-code" } } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
                "name": "loop.attach",
                "arguments": { "from": "ui-polish", "urls": ["http://localhost:8787"], "replace": true }
            } }),
        ],
    );
    assert_eq!(replies2[1]["result"]["isError"], json!(false));
    let replaced: Value = serde_json::from_slice(&std::fs::read(&file_path).unwrap()).unwrap();
    assert_eq!(replaced["files"], json!([]));
    assert_eq!(replaced["hosts"], json!([]));
    assert_eq!(replaced["urls"], json!(["http://localhost:8787"]));

    let replies3 = run_session(
        up.clone(),
        &home,
        &cwd,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "claude-code" } } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
                "name": "loop.attach",
                "arguments": { "from": "ui-polish", "clear": true }
            } }),
        ],
    );
    assert_eq!(replies3[1]["result"]["isError"], json!(false));
    assert_eq!(replies3[1]["result"]["structuredContent"]["cleared"], json!(true));
    assert!(!file_path.exists());
    assert!(up.calls.lock().unwrap().is_empty());

    // Calling loop.post as "A", then loop.attach as "B", then loop.attach clear without `from` clears "B" (not "A").
    let replies4 = run_session(
        up.clone(),
        &home,
        &cwd,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "claude-code" } } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "loop.post", "arguments": { "from": "agent-a", "title": "t" } } }),
            json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "loop.attach", "arguments": { "from": "agent-b", "hosts": ["staging.example.com"] } } }),
            json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "loop.attach", "arguments": { "clear": true } } }),
        ],
    );
    let r3 = replies4.iter().find(|r| r["id"] == 3).unwrap();
    let r4 = replies4.iter().find(|r| r["id"] == 4).unwrap();
    assert_eq!(r3["result"]["isError"], json!(false));
    assert_eq!(r4["result"]["isError"], json!(false));
    let b_file = dir.join(attach::Key::Label("agent-b".into()).file_name().unwrap());
    assert!(!b_file.exists(), "clear without `from` should clear the latest explicit attach label");

    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn loop_attach_rejects_traversal_empty_payloads_and_symlinks() {
    let home = temp_dir("safety");
    let loop_root = home.join("Library/Application Support/Impeccable Reviews/Loop");
    let dir = loop_root.join("attachments");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();

    // 1. Traversal-only file list is rejected cleanly without writing a file.
    let bad = attach::handle(
        &json!({ "id": 1, "params": { "name": "loop.attach", "arguments": { "from": "ui-polish", "files": ["../etc/passwd"] } } }),
        Some(&loop_root),
        None,
        None,
        Some(&home),
    );
    assert_eq!(bad["result"]["isError"], json!(true));

    // 2. Pre-placed symlink at target attachment file is refused (O_NOFOLLOW / symlink_metadata).
    let decoy = home.join("decoy.json");
    std::fs::write(&decoy, b"untouched").unwrap();
    let file_name = attach::Key::Label("ui-polish".into()).file_name().unwrap();
    let target = dir.join(&file_name);
    symlink(&decoy, &target).unwrap();

    let sym_write = attach::handle(
        &json!({ "id": 2, "params": { "name": "loop.attach", "arguments": { "from": "ui-polish", "hosts": ["staging.example.com"] } } }),
        Some(&loop_root),
        None,
        None,
        Some(&home),
    );
    assert_eq!(sym_write["result"]["isError"], json!(true));
    assert_eq!(std::fs::read(&decoy).unwrap(), b"untouched");

    let sym_clear = attach::handle(
        &json!({ "id": 3, "params": { "name": "loop.attach", "arguments": { "from": "ui-polish", "clear": true } } }),
        Some(&loop_root),
        None,
        None,
        Some(&home),
    );
    assert_eq!(sym_clear["result"]["isError"], json!(true));

    // 3. Session-scoped key writes `<harness>-<session>.json`.
    let sid = "11111111-1111-4111-8111-111111111111";
    let sess_reply = attach::handle(
        &json!({ "id": 4, "params": { "name": "loop.attach", "arguments": { "hosts": ["staging.example.com"] } } }),
        Some(&loop_root),
        Some(("claude", sid)),
        Some("ui-polish"),
        Some(&home),
    );
    assert_eq!(sess_reply["result"]["isError"], json!(false));
    assert_eq!(sess_reply["result"]["structuredContent"]["scope"], json!("session"));
    let sess_file = dir.join(format!("claude-{sid}.json"));
    let saved: Value = serde_json::from_slice(&std::fs::read(&sess_file).unwrap()).unwrap();
    assert_eq!(saved["harness"], json!("claude"));
    assert_eq!(saved["session"], json!(sid));
    assert_eq!(saved["from"], json!("ui-polish"));
    assert_eq!(saved["hosts"], json!(["staging.example.com"]));

    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn loop_attach_reports_full_field_overflow_and_times_out_on_held_lock() {
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::AsRawFd;

    let home = temp_dir("limits");
    let loop_root = home.join("Library/Application Support/Impeccable Reviews/Loop");

    // 1. Merging a 33rd unique entry into a full 32-entry field returns an explicit error instead of silently dropping it.
    let initial: Vec<String> = (0..attach::MAX_ENTRIES_PER_FIELD)
        .map(|i| format!("h{i}.example.com"))
        .collect();
    let ok = attach::handle(
        &json!({ "id": 1, "params": { "name": "loop.attach", "arguments": { "from": "limit-agent", "hosts": initial } } }),
        Some(&loop_root),
        None,
        None,
        Some(&home),
    );
    assert_eq!(ok["result"]["isError"], json!(false));

    let overflow = attach::handle(
        &json!({ "id": 2, "params": { "name": "loop.attach", "arguments": { "from": "limit-agent", "hosts": ["overflow.example.com"] } } }),
        Some(&loop_root),
        None,
        None,
        Some(&home),
    );
    assert_eq!(overflow["result"]["isError"], json!(true));
    assert!(
        overflow["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .contains("Too many entries"),
        "expected limit error, got {overflow}"
    );

    // 2. A held peer lock fails cleanly after the bounded timeout rather than deadlocking the MCP reply loop.
    let file_name = attach::Key::Label("limit-agent".into()).file_name().unwrap();
    let lock_path = loop_root.join("attachments").join(format!(".{file_name}.lock"));
    let held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .open(&lock_path)
        .unwrap();
    assert_eq!(unsafe { libc::flock(held.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0);
    let timed_out = attach::handle(
        &json!({ "id": 3, "params": { "name": "loop.attach", "arguments": { "from": "limit-agent", "urls": ["http://localhost:5173"] } } }),
        Some(&loop_root),
        None,
        None,
        Some(&home),
    );
    assert_eq!(timed_out["result"]["isError"], json!(true));
    assert!(
        timed_out["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .contains("Timed out"),
        "expected lock timeout error, got {timed_out}"
    );
    drop(held);

    let _ = std::fs::remove_dir_all(&home);
}

// Catches agents never declaring their work: the start instructions must say when to call loop.attach, once, and only
// beside Loop's own instructions (REN-4287).
#[cfg(unix)]
#[test]
fn initialize_tells_the_agent_when_to_attach_only_where_loop_is() {
    let home = temp_dir("instructions");
    let cwd = home.join("work");
    std::fs::create_dir_all(&cwd).unwrap();
    let start = || json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "claude-code" } } });

    let replies = run_session(RecordingUpstream::with_instructions("Use loop.post instead of any built-in question tool."), &home, &cwd, &[start()]);
    let text = replies[0]["result"]["instructions"].as_str().unwrap();
    assert!(text.starts_with("Use loop.post"), "{text}");
    assert_eq!(text.matches(attach::INSTRUCTION).count(), 1, "{text}");

    let replies = run_session(RecordingUpstream::with_instructions("Taste rules only."), &home, &cwd, &[start()]);
    assert_eq!(replies[0]["result"]["instructions"], "Taste rules only.");
    let _ = std::fs::remove_dir_all(&home);
}
