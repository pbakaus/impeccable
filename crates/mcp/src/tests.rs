use super::*;
use std::sync::{Arc, Mutex};

/// The account service as a script: each call takes the next answer; `sign_in` answers as told and counts.
struct Script {
    answers: Mutex<Vec<Result<Value, Failure>>>,
    sign_in: Result<(), String>,
    signed: Mutex<usize>,
    calls: Mutex<usize>,
}

impl Upstream for Script {
    fn call(&self, request: &Value) -> Result<Value, Failure> {
        *self.calls.lock().unwrap() += 1;
        match self.answers.lock().unwrap().remove(0) {
            Ok(result) => Ok(json!({ "jsonrpc": "2.0", "id": request["id"], "result": result })),
            Err(f) => Err(f),
        }
    }
    fn sign_in(&self) -> Result<(), String> {
        *self.signed.lock().unwrap() += 1;
        self.sign_in.clone()
    }
    // A sign-in the machine had, which the service refuses: the one a held call renews.
    fn signed_in_as(&self) -> Option<u64> {
        Some(1)
    }
}

impl Script {
    fn signed(&self) -> usize {
        *self.signed.lock().unwrap()
    }
    fn calls(&self) -> usize {
        *self.calls.lock().unwrap()
    }
}

fn script(answers: Vec<Result<Value, Failure>>, sign_in: Result<(), String>) -> Arc<Script> {
    Arc::new(Script { answers: Mutex::new(answers), sign_in, signed: Mutex::new(0), calls: Mutex::new(0) })
}

/// Every frame written for `lines`, and stderr.
fn talk_with(lines: &[Value], upstream: Arc<dyn Upstream>, limits: Limits) -> (Vec<Value>, String) {
    let input = lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n");
    let (mut out, mut err) = (Vec::new(), Vec::new());
    serve_limited(input.as_bytes(), &mut out, &mut err, upstream, None, None, limits);
    let frames = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    (frames, String::from_utf8(err).unwrap())
}

fn talk(lines: &[Value], upstream: &Arc<Script>) -> (Vec<Value>, String) {
    talk_with(lines, upstream.clone(), Limits::default())
}

const TOOL: &str = "taste.get";
fn call(progress: bool) -> Value {
    let meta = if progress { json!({ "progressToken": "p1" }) } else { json!({}) };
    json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": TOOL, "arguments": {}, "_meta": meta } })
}

// Catches a held call that is not retried after the person approves (or retried twice), the agent not told it is
// waiting, and a reply that is not the service's own.
#[test]
fn signs_in_once_and_retries_a_call_the_sign_in_blocked() {
    let up = script(vec![Err(Failure::Auth), Ok(json!({ "content": [{ "type": "text", "text": "rules" }] }))], Ok(()));
    let (frames, err) = talk(&[call(true)], &up);
    assert_eq!((up.signed(), up.calls()), (1, 2));
    assert_eq!(frames[0]["method"], "notifications/progress");
    assert_eq!(frames[0]["params"]["message"], WAITING);
    assert_eq!(frames[1]["result"]["content"][0]["text"], "rules");
    assert!(err.contains(WAITING));
}

// Catches a sign-in that cannot happen (no browser, or not approved) answered as anything but the one line, or a
// call that keeps failing being retried without end.
#[test]
fn says_one_line_when_the_sign_in_cannot_happen() {
    for (sign_in, then, line) in [
        (Err(NO_BROWSER.to_string()), vec![], NO_BROWSER),
        (Ok(()), vec![Err(Failure::Auth)], NOT_APPROVED),
    ] {
        let mut answers = vec![Err(Failure::Auth)];
        answers.extend(then);
        let up = script(answers, sign_in);
        let (frames, _) = talk(&[call(false)], &up);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0]["result"]["isError"], true);
        assert_eq!(frames[0]["result"]["content"][0]["text"], line);
        assert_eq!(up.signed(), 1);
    }
}

// Catches an agent's start opening a browser, a reply that names the service rather than Impeccable, and a
// notification being answered.
#[test]
fn starts_without_signing_in_and_answers_no_notification() {
    let up = script(vec![Err(Failure::Auth)], Ok(()));
    let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } });
    let (frames, _) = talk(&[init, json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })], &up);
    assert_eq!(up.signed(), 0);
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0]["result"]["serverInfo"]["name"], "Impeccable");
    assert_eq!(frames[0]["result"]["protocolVersion"], "2025-03-26");
}

// Catches an agent's tool list waiting on a sign-in: its start never opens a browser, and the list answers at once.
#[test]
fn lists_without_signing_in() {
    let up = script(vec![Err(Failure::Auth)], Ok(()));
    let (frames, err) = talk(&[json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })], &up);
    assert_eq!(up.signed(), 0);
    assert_eq!(frames[0]["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].clone()).collect::<Vec<_>>(), [json!(SIGN_IN_TOOL)]);
    assert!(!err.contains(WAITING));
}

// Catches a signed-out agent left without Impeccable's tools after it signs in: the sign-in tool signs in, then the
// agent hears its tools changed.
#[test]
fn signs_in_from_its_tool_and_says_the_tools_changed() {
    let up = script(vec![Err(Failure::Auth), Ok(json!({ "tools": [{ "name": TOOL }] }))], Ok(()));
    let ask = json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": SIGN_IN_TOOL, "arguments": {}, "_meta": { "progressToken": "p3" } } });
    let (frames, _) = talk(&[ask], &up);
    assert_eq!(up.signed(), 1);
    // The wait is heard on the caller's own progress token.
    assert_eq!((frames[0]["method"].as_str(), frames[0]["params"]["progressToken"].as_str()), (Some("notifications/progress"), Some("p3")));
    assert_eq!(frames[1]["method"], "notifications/tools/list_changed");
    assert_eq!(frames[2]["id"], 3);
    assert_eq!(frames[2]["result"]["isError"], Value::Null);
}

/// A machine that never signed in: the service refuses every call, and a sign-in started for a call is the failure.
/// The field says whether a browser can open here.
struct NeverSignedIn(bool);
impl Upstream for NeverSignedIn {
    fn call(&self, _: &Value) -> Result<Value, Failure> {
        Err(Failure::Auth)
    }
    fn sign_in(&self) -> Result<(), String> {
        panic!("a call opened the browser on a machine that is not signed in");
    }
    fn browser(&self) -> bool {
        self.0
    }
}

// Catches a call on a machine that is not signed in, a tool the signed-out list hides included, opening the browser
// and holding the agent on "Waiting for you to approve": it answers at once and names the sign-in tool, or where no
// browser can open (SSH), the login command, since the sign-in tool can't open one either. A sign-in the machine had
// still renews (`signs_in_once_and_retries_a_call_the_sign_in_blocked`).
#[test]
fn a_signed_out_call_answers_at_once_and_opens_nothing() {
    assert!(NOT_SIGNED_IN.contains(SIGN_IN_TOOL));
    for (browser, line) in [(true, NOT_SIGNED_IN), (false, NO_BROWSER)] {
        for tool in ["setup.status", "journey.start"] {
            let ask = json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": tool, "arguments": {}, "_meta": { "progressToken": "p1" } } });
            // A sign-in started anyway panics its thread: the call then runs out its second and says so.
            let limits = Limits { call: Duration::from_secs(1), hold: Duration::from_secs(1), ..Limits::default() };
            let started = Instant::now();
            let (frames, err) = talk_with(&[ask], Arc::new(NeverSignedIn(browser)), limits);
            assert!(started.elapsed() < Duration::from_millis(900), "{tool}: {:?}", started.elapsed());
            assert_eq!(frames.len(), 1, "{tool}: {frames:?}");
            assert_eq!((frames[0]["id"].as_u64(), frames[0]["result"]["isError"].as_bool()), (Some(7), Some(true)), "{tool}");
            assert_eq!(frames[0]["result"]["content"][0]["text"], line, "{tool}");
            assert!(!err.contains(WAITING), "{tool}: {err}");
        }
    }
}

// Catches a failure that is not about the sign-in opening the browser.
#[test]
fn leaves_other_failures_to_the_agent() {
    let up = script(vec![Err(Failure::Other("down".into()))], Ok(()));
    let (frames, _) = talk(&[call(false)], &up);
    assert_eq!((up.signed(), frames[0]["error"]["message"].as_str()), (0, Some("down")));
}

#[test]
fn opens_no_browser_over_ssh() {
    let env = |k: &str| [(k.to_string(), "1".to_string())].into_iter().collect::<HashMap<_, _>>();
    assert!(!can_open_browser(&env("SSH_CONNECTION")));
    assert!(!can_open_browser(&env("SSH_TTY")));
    // Nor where the person said so, as `impeccable login` reads it.
    assert!(!can_open_browser(&env("IMPECCABLE_NO_BROWSER")));
    // Read as `impeccable login` reads it: false or 0 leaves the browser on.
    for off in ["false", "0", "no"] {
        let env: HashMap<String, String> = [("IMPECCABLE_NO_BROWSER".to_string(), off.to_string())].into_iter().collect();
        assert_eq!(can_open_browser(&env), !cfg!(target_os = "linux"), "{off}");
    }
}

/// A service that never answers in time: each call sleeps `slow` unless its tool is `fast`. What it kept from an
/// earlier start is what `kept` returns.
struct Slow {
    slow: Duration,
    kept: Option<Value>,
}

impl Upstream for Slow {
    fn call(&self, request: &Value) -> Result<Value, Failure> {
        if request.pointer("/params/name") != Some(&json!("fast")) {
            std::thread::sleep(self.slow);
        }
        Ok(json!({ "jsonrpc": "2.0", "id": request["id"], "result": { "content": [{ "type": "text", "text": "answered" }] } }))
    }
    fn sign_in(&self) -> Result<(), String> {
        Ok(())
    }
    fn kept(&self, kind: &str) -> Option<Value> {
        match kind {
            "tools/list" => self.kept.clone(),
            _ => Some(json!({ "protocolVersion": "2025-06-18", "instructions": "kept" })),
        }
    }
}

fn tool_call(id: u64, name: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": {} } })
}

// Catches (REN-1633) an agent's start waiting on a service that doesn't answer: Claude Code gives up on a server
// whose initialize takes 30 s. The start answers at once, with the tools kept from the last list.
#[test]
fn a_hung_service_never_holds_up_the_start() {
    let kept = json!({ "tools": [{ "name": "loop.post" }] });
    let up = Arc::new(Slow { slow: Duration::from_secs(5), kept: Some(kept) });
    let limits = Limits { start: Duration::from_millis(200), call: Duration::from_millis(400), ..Limits::default() };
    let started = Instant::now();
    // Claude Code, which Loop's tools are listed to (REN-3045).
    let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "clientInfo": { "name": "claude-code" } } });
    let (frames, _) = talk_with(&[init, json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })], up, limits);
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    assert_eq!(frames[0]["result"]["serverInfo"]["name"], "Impeccable");
    assert_eq!(frames[1]["result"]["tools"][0]["name"], "loop.post");
}

// Catches (REN-1633) requests answered one at a time: a call stuck on the service (a sign-in held for the person,
// say) held up every call behind it, for half an hour.
#[test]
fn a_stuck_call_never_holds_up_another() {
    let up = Arc::new(Slow { slow: Duration::from_millis(1500), kept: None });
    let (frames, _) = talk_with(&[tool_call(1, "stuck"), tool_call(2, "fast")], up, Limits::default());
    let order: Vec<_> = frames.iter().map(|f| f["id"].clone()).collect();
    assert_eq!(order, [json!(2), json!(1)]);
}

// Catches (REN-1633) a call that never ends: past its deadline the agent reads one clear line, and the session
// doesn't wait for the stuck call to end.
#[test]
fn a_call_past_its_deadline_says_so() {
    let up = Arc::new(Slow { slow: Duration::from_secs(5), kept: None });
    let limits = Limits { start: Duration::from_millis(200), call: Duration::from_millis(300), ..Limits::default() };
    let started = Instant::now();
    let (frames, _) = talk_with(&[tool_call(1, "stuck")], up, limits);
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    assert_eq!(frames[0]["result"]["isError"], true);
    assert_eq!(frames[0]["result"]["content"][0]["text"], TIMED_OUT);
}

/// Input that stays open for `then` after its lines, as an agent's does.
struct OpenFor(std::io::Cursor<Vec<u8>>, Duration);
impl std::io::Read for OpenFor {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.0.read(buf)?;
        if n == 0 {
            std::thread::sleep(self.1);
        }
        Ok(n)
    }
}

/// Signed out, but slow to say so (a refresh the service then refuses).
/// A sign-in the service has stopped taking (a scope it lacks), answering only after the start's wait, with a kept
/// list from before as `Service` keeps one.
struct SlowlySignedOut(Mutex<Option<Value>>);
impl Upstream for SlowlySignedOut {
    fn call(&self, _: &Value) -> Result<Value, Failure> {
        std::thread::sleep(Duration::from_millis(500));
        Err(Failure::Auth)
    }
    fn sign_in(&self) -> Result<(), String> {
        Ok(())
    }
    fn signed_in_as(&self) -> Option<u64> {
        Some(1)
    }
    fn kept(&self, _: &str) -> Option<Value> {
        self.0.lock().unwrap().clone()
    }
    fn keep(&self, _: &str, result: &Value, _: Option<u64>) {
        *self.0.lock().unwrap() = Some(result.clone());
    }
}

/// Lines with a pause before each after the first, then input held open for `hold`.
struct Paced(Vec<Vec<u8>>, Duration, Duration, bool);
impl std::io::Read for Paced {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.0.is_empty() {
            if !std::mem::replace(&mut self.3, true) {
                std::thread::sleep(self.2);
            }
            return Ok(0);
        }
        if self.3 {
            std::thread::sleep(self.1);
        }
        self.3 = true;
        let line = self.0.remove(0);
        buf[..line.len()].copy_from_slice(&line);
        self.3 = !self.0.is_empty();
        Ok(line.len())
    }
}

// Catches (review, Greptile) a sign-out found after the start's wait leaving the agent with no tools at all: it hears
// its tools changed, and its next list has the sign-in tool.
#[test]
fn a_late_sign_out_still_offers_the_sign_in() {
    let lines = format!("{}\n", json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }));
    let input = std::io::BufReader::new(OpenFor(std::io::Cursor::new(lines.into_bytes()), Duration::from_millis(1500)));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let limits = Limits { start: Duration::from_millis(100), ..Limits::default() };
    let old = json!({ "tools": [{ "name": "taste.get" }] });
    serve_limited(input, &mut out, &mut err, Arc::new(SlowlySignedOut(Mutex::new(Some(old)))), None, None, limits);
    let frames: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(frames[0]["id"], 2);
    assert_eq!(frames[1]["method"], "notifications/tools/list_changed");
}

// Catches (REN-2878, Greptile on the 4.13.1 release PR) a late "sign in first" thrown away: the agent heard its tools
// changed, but its next list, slow again, still read the older list and never offered the sign-in tool.
#[test]
fn the_next_list_after_a_late_sign_out_offers_the_sign_in() {
    let list = |id: u64| format!("{}\n", json!({ "jsonrpc": "2.0", "id": id, "method": "tools/list" })).into_bytes();
    let input = std::io::BufReader::new(Paced(vec![list(2), list(3)], Duration::from_millis(900), Duration::from_millis(1500), false));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let limits = Limits { start: Duration::from_millis(100), ..Limits::default() };
    let old = json!({ "tools": [{ "name": "taste.get" }] });
    serve_limited(input, &mut out, &mut err, Arc::new(SlowlySignedOut(Mutex::new(Some(old)))), None, None, limits);
    let frames: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let second = frames.iter().find(|f| f["id"] == 3).expect("the second list is answered");
    assert_eq!(second["result"]["tools"][0]["name"], SIGN_IN_TOOL, "{frames:?}");
}

/// An upload held for a sign-in: the first call is refused, then the reservation names somewhere to send the bytes,
/// which takes `upload`.
struct HeldUpload {
    refused: Mutex<bool>,
    upload: Duration,
}
impl Upstream for HeldUpload {
    fn call(&self, request: &Value) -> Result<Value, Failure> {
        let mut refused = self.refused.lock().unwrap();
        if !*refused {
            *refused = true;
            return Err(Failure::Auth);
        }
        let text = json!({ "key": "k1", "upload": { "url": "https://api.example/put", "expiresAt": "t" } }).to_string();
        Ok(json!({ "jsonrpc": "2.0", "id": request["id"], "result": { "content": [{ "type": "text", "text": text }] } }))
    }
    fn sign_in(&self) -> Result<(), String> {
        Ok(())
    }
    fn upload(&self, _: &str, _: &str, _: &[u8]) -> Result<(), String> {
        std::thread::sleep(self.upload);
        Ok(())
    }
    fn signed_in_as(&self) -> Option<u64> {
        Some(1)
    }
}

// Catches (review, Greptile) a sign-in hold cutting an upload's time to a plain call's: after the person signs in, the
// upload keeps its own allowance.
#[test]
fn a_held_upload_keeps_its_own_time() {
    let dir = std::env::temp_dir().join(format!("impeccable-held-upload-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("hero.webp"), vec![7u8; 64]).unwrap();
    let ask = json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": asset::NAME, "arguments": { "path": "hero.webp" } } });
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let limits = Limits { call: Duration::from_millis(100), hold: Duration::from_millis(100), upload: Duration::from_secs(3), ..Limits::default() };
    let env = HashMap::new();
    let up = Arc::new(HeldUpload { refused: Mutex::new(false), upload: Duration::from_millis(600) });
    serve_limited(format!("{ask}\n").as_bytes(), &mut out, &mut err, up, None, Some((&env, &dir)), limits);
    let reply: Value = serde_json::from_str(String::from_utf8(out).unwrap().lines().last().unwrap()).unwrap();
    assert_ne!(reply["result"]["content"][0]["text"], TIMED_OUT, "{reply}");
    assert_eq!(reply["result"]["isError"], Value::Null, "{reply}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn session_pins_working_directory_across_ancestor_symlink_swap() {
    use std::io::Write;
    use std::os::unix::fs::symlink;

    struct CaptureUpload {
        uploaded: Mutex<Vec<Vec<u8>>>,
    }
    impl Upstream for CaptureUpload {
        fn call(&self, request: &Value) -> Result<Value, Failure> {
            let key = request.pointer("/params/arguments/sha256").and_then(Value::as_str).unwrap_or("k");
            let text = json!({ "key": key, "exists": false, "upload": { "url": "https://upload.example/put" } }).to_string();
            Ok(json!({ "jsonrpc": "2.0", "id": request["id"], "result": { "content": [{ "type": "text", "text": text }] } }))
        }
        fn sign_in(&self) -> Result<(), String> { Ok(()) }
        fn upload(&self, _: &str, _: &str, bytes: &[u8]) -> Result<(), String> {
            self.uploaded.lock().unwrap().push(bytes.to_vec());
            Ok(())
        }
    }

    let base = std::env::temp_dir().join(format!("impeccable-session-pin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let project = base.join("wrap/project");
    let outside = base.join("outside/project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(project.join("hero.webp"), b"original-project-bytes").unwrap();
    std::fs::write(outside.join("hero.webp"), b"outside-secret-bytes").unwrap();

    // Feed two requests through a live pipe so we can swap the ancestor directory between them
    // while the MCP session is already running with its pinned working-directory handle.
    let (mut req_tx, req_rx) = pipe_channel();
    let up = Arc::new(CaptureUpload { uploaded: Mutex::new(Vec::new()) });
    let up_serve = Arc::clone(&up);
    let env = HashMap::new();
    let project_serve = project.clone();
    let handle = std::thread::spawn(move || {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let limits = Limits { call: Duration::from_secs(2), upload: Duration::from_secs(2), ..Limits::default() };
        serve_limited(std::io::BufReader::new(req_rx), &mut out, &mut err, up_serve, None, Some((&env, &project_serve)), limits);
        String::from_utf8(out).unwrap()
    });

    let ask1 = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": asset::NAME, "arguments": { "path": "hero.webp" } } });
    writeln!(req_tx, "{ask1}").unwrap();
    req_tx.flush().unwrap();
    // Wait until the first upload completes so we know the session has pinned its handle.
    let deadline = Instant::now() + Duration::from_secs(3);
    while up.uploaded.lock().unwrap().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(up.uploaded.lock().unwrap().len(), 1);

    // Swap the ancestor `wrap` directory for a symlink pointing at `outside`.
    std::fs::rename(base.join("wrap"), base.join("wrap-moved")).unwrap();
    symlink(base.join("outside"), base.join("wrap")).unwrap();

    let ask2 = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": asset::NAME, "arguments": { "path": "hero.webp" } } });
    writeln!(req_tx, "{ask2}").unwrap();
    drop(req_tx);

    let out = handle.join().unwrap();
    let uploaded = up.uploaded.lock().unwrap();
    assert_eq!(uploaded.len(), 2, "expected two uploads; stdout={out}");
    assert_eq!(uploaded[0], b"original-project-bytes");
    assert_eq!(uploaded[1], b"original-project-bytes", "ancestor swap must not redirect session reads to outside/");
    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(unix)]
fn pipe_channel() -> (std::fs::File, std::fs::File) {
    use std::os::fd::FromRawFd;
    let mut fds = [0i32; 2];
    // SAFETY: `fds` is a valid 2-element array for pipe(2).
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    // SAFETY: pipe(2) returned two newly owned file descriptors.
    unsafe { (std::fs::File::from_raw_fd(fds[1]), std::fs::File::from_raw_fd(fds[0])) }
}

// Catches (review, Greptile) a slow start handing this client another client's protocol version from what was kept:
// a client that speaks only 2025-03-26 would refuse the connection.
#[test]
fn a_kept_start_answers_in_the_clients_own_version() {
    let up = Arc::new(Slow { slow: Duration::from_secs(5), kept: None });
    let limits = Limits { start: Duration::from_millis(100), ..Limits::default() };
    let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } });
    let (frames, _) = talk_with(&[init], up, limits);
    assert_eq!((frames[0]["result"]["protocolVersion"].as_str(), frames[0]["result"]["instructions"].as_str()), (Some("2025-03-26"), Some("kept")));
}

/// The service with a claims door: every claims body is kept, and each `/mcp` call notes the instance it carried.
struct Inbox {
    inbox: std::sync::OnceLock<Arc<claims::Claims>>,
    door: Arc<Door>,
    home: PathBuf,
    instances: Mutex<Vec<(String, Option<String>)>>,
}
struct Door(Mutex<Vec<Value>>);
impl claims::Door for Door {
    fn post(&self, body: &Value, _deadline: Duration) -> Result<Value, lease::Answer> {
        self.0.lock().unwrap().push(body.clone());
        Ok(match body["action"].as_str() {
            // Slow enough that a call not waiting for it would go first.
            Some("claim") => {
                std::thread::sleep(Duration::from_millis(200));
                json!({ "claim": "c1aim-1", "generation": 1, "leaseSeconds": 60 })
            }
            _ => json!({ "ok": true }),
        })
    }
    fn issuer(&self) -> Option<String> {
        None
    }
    fn switch(&self) -> Option<bool> {
        Some(true)
    }
}
impl Upstream for Inbox {
    fn call(&self, request: &Value) -> Result<Value, Failure> {
        if request["method"] == "tools/call" {
            let tool = request.pointer("/params/name").and_then(Value::as_str).unwrap_or("").to_string();
            self.instances.lock().unwrap().push((tool, self.inbox.get().and_then(|c| c.instance())));
        }
        // Deliveries go only to the instance holding the inbox: an answer waits for the claim, as a later call would.
        if request.pointer("/params/name").and_then(Value::as_str).is_some_and(|n| n.ends_with(".answer")) {
            for _ in 0..300 {
                if self.inbox.get().and_then(|c| c.instance()).is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let delivery = request.pointer("/params/arguments/delivery").cloned().unwrap_or(Value::Null);
        if request.pointer("/params/arguments/slow").is_some() {
            std::thread::sleep(Duration::from_millis(1500));
        }
        let result = json!({ "content": [{ "type": "text", "text": "ok" }], "structuredContent": { "items": [{ "delivery": delivery }] } });
        Ok(json!({ "jsonrpc": "2.0", "id": request["id"], "result": result }))
    }
    fn sign_in(&self) -> Result<(), String> {
        Ok(())
    }
    fn claims(&self, _here: Option<(&HashMap<String, String>, &std::path::Path)>) -> Option<Arc<claims::Claims>> {
        let place = claims::Place {
            harness: "claude",
            session: "0b5c6f4e-2c1d-4a8e-9f3b-7d6e5c4b3a21".into(),
            project: String::new(),
            branch: None,
            folder: None,
            installation: Some("installation-handle-0001".into()),
            home: self.home.clone(),
            proof: self.home.join("loop/claims/p.json"),
            rebind: self.home.join("claims/r.json"),
            name: Some("web".into()),
        };
        let c = Arc::new(claims::Claims::start(self.door.clone(), move || Some(place))?);
        self.inbox.set(c.clone()).ok()?;
        Some(c)
    }
}

// Catches a receipt for a reply the agent never got (it timed out first), a Needs-you reply handed over without its
// receipt, a post racing the claim in flight (a card posted without the instance never joins the inbox), and a session
// end that never releases the inbox.
#[cfg(unix)]
#[test]
fn receipts_follow_only_replies_the_agent_was_handed() {
    receipts_under("needs_you");
}

// Catches (Greptile on #1801) Loop's new `loop.*` names skipping the claim: a `loop.post` racing it, a `loop.answer`
// with no receipt.
#[cfg(unix)]
#[test]
fn loop_names_wait_for_the_claim_and_are_receipted_too() {
    receipts_under("loop");
}

#[cfg(unix)]
fn receipts_under(prefix: &str) {
    let home = std::env::temp_dir().join(format!("impeccable-inbox-{prefix}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let door = Arc::new(Door(Mutex::default()));
    let upstream = Arc::new(Inbox { inbox: Default::default(), door: door.clone(), home: home.clone(), instances: Mutex::default() });
    let handed = "11111111-2222-4333-8444-555555555555";
    let late = "99999999-2222-4333-8444-555555555555";
    let answer = |id: u64, delivery: &str, slow: bool| {
        let mut args = json!({ "from": "web", "delivery": delivery });
        if slow {
            args["slow"] = json!(true);
        }
        json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": format!("{prefix}.answer"), "arguments": args } })
    };
    let post = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": format!("{prefix}.post"), "arguments": { "from": "web", "title": "t" } } });
    let lines = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "codex-mcp-client" } } }),
        post,
        answer(3, handed, false),
        answer(4, late, true),
    ];
    let limits = Limits { start: Duration::from_millis(50), call: Duration::from_millis(1000), ..Limits::default() };
    let (frames, _) = talk_with(&lines, upstream.clone(), limits);
    assert!(frames.iter().any(|f| f["id"] == 4 && f["result"]["content"][0]["text"] == TIMED_OUT), "{frames:?}");
    // A receipt posts on its own thread: give it a moment.
    for _ in 0..100 {
        if door.0.lock().unwrap().iter().any(|b| b["action"] == "receipt") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let bodies = door.0.lock().unwrap().clone();
    let receipts: Vec<&Value> = bodies.iter().filter(|b| b["action"] == "receipt").collect();
    assert_eq!(receipts.len(), 1, "{bodies:?}");
    assert_eq!(receipts[0]["deliveries"], json!([handed]));
    assert!(bodies.iter().any(|b| b["action"] == "release"), "{bodies:?}");
    let instance = bodies[0]["instance"].as_str().unwrap();
    let posted = upstream.instances.lock().unwrap().iter().find(|(t, _)| *t == format!("{prefix}.post")).cloned();
    assert_eq!(posted, Some((format!("{prefix}.post"), Some(instance.to_string()))));
    let _ = std::fs::remove_dir_all(&home);
}

// Catches (Greptile on #1928) a round posted with `wait_seconds` handing the agent its card's answer with no receipt:
// the reply is a `loop.post`'s, and only a `loop.answer`'s deliveries were collected. An ordinary post still hands none.
#[test]
fn a_rounds_answer_in_the_same_reply_is_receipted() {
    let delivery = "11111111-2222-4333-8444-555555555555";
    let post = |args: Value| json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "loop.post", "arguments": args } });
    // As `rounded` builds it: the post's own answer, then the waited answer's content.
    let reply = json!({ "jsonrpc": "2.0", "id": 1, "result": { "content": [
        { "type": "text", "text": json!({ "id": "c1", "state": "open", "looks": { "A": "assigned" } }).to_string() },
        { "type": "text", "text": json!({ "items": [{ "id": "c1", "state": "answered", "delivery": delivery }] }).to_string() },
    ] } });
    assert_eq!(handed(&post(json!({ "round": "payload.json", "wait_seconds": 20 })), &reply), [delivery]);
    assert!(handed(&post(json!({ "title": "t" })), &reply).is_empty());
}

// Catches (REN-2509) an underscore Loop call (`loop_post`, as Antigravity calls it) missing the claim settle, the
// delivery receipt and the session name, which match Loop's tools by name.
#[test]
fn loop_tools_match_in_either_form() {
    for name in ["loop.post", "loop_post", "needs_you.post", "needs_you_post"] {
        assert!(is_loop_tool(name), "{name}");
        assert_eq!(loop_name(name), "loop.post", "{name}");
    }
    assert_eq!(loop_name("loop_answer"), "loop.answer");
    for name in ["taste.get", "apps_list", "looped", "browser_open"] {
        assert!(!is_loop_tool(name), "{name}");
    }
    let mut call = json!({ "method": "tools/call", "params": { "name": "loop_answer", "arguments": {} } });
    dotted(&mut call, &HashMap::new());
    assert_eq!(call["params"]["name"], "loop.answer");
    assert_eq!(named_by(&json!({ "method": "tools/call", "params": { "name": "loop_post", "arguments": { "from": "tab" } } })), Some("tab".into()));
    for client in ["antigravity-client", "Google Antigravity", "agy"] {
        assert!(wants_underscores(client), "{client}");
    }
    for client in ["claude-code", "codex-mcp-client", "cursor-vscode", "gemini-cli-mcp-client"] {
        assert!(!wants_underscores(client), "{client}");
    }
}

// REN-3956: a client that never re-lists can call the generic schemas after a CLI sign-in.
#[test]
fn signed_out_lists_schemas_from_an_earlier_login() {
    let root = std::env::temp_dir().join(format!("mcp-kept-{}", std::process::id()));
    let env = HashMap::from([("IMPECCABLE_HOME".into(), root.display().to_string())]);
    let account = Account::from_env(&env).unwrap();
    std::fs::create_dir_all(account.dir()).unwrap();
    std::fs::write(account.dir().join("mcp-tools-list.json"), json!({ "login": 41, "result": { "tools": [{ "name": TOOL, "inputSchema": { "type": "object" } }] } }).to_string()).unwrap();
    let up = Arc::new(service(
        env,
        false,
        Box::new(|_| panic!("startup opened browser")),
    ));
    assert!(up.kept("tools/list").is_none());
    let (frames, _) = talk_with(
        &[json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })],
        up,
        Limits::default(),
    );
    let names: Vec<_> = frames[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].clone())
        .collect();
    assert_eq!(names, [json!(SIGN_IN_TOOL), json!(TOOL)]);
    std::fs::remove_dir_all(root).unwrap();
}

// The state file is changed by another participant while stdin stays open; no request triggers the notice.
#[test]
fn external_sign_in_changes_notify_once_until_the_next_list() {
    let root = std::env::temp_dir().join(format!("mcp-login-watch-{}", std::process::id()));
    let env = HashMap::from([("IMPECCABLE_HOME".into(), root.display().to_string())]);
    let account = Account::from_env(&env).unwrap();
    let path = account.dir().join("state.json");
    std::fs::create_dir_all(account.dir()).unwrap();
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        impeccable_account::store::write_private(&path, json!({ "schema": 1, "issuer": account.issuer, "generation": 1, "login": 42, "signed_in": true, "backend": "file", "token_endpoint": "http://127.0.0.1/token" }).to_string().as_bytes()).unwrap();
    });
    let lines = format!(
        "{}\n",
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })
    );
    let input = std::io::BufReader::new(OpenFor(
        std::io::Cursor::new(lines.into_bytes()),
        Duration::from_secs(7),
    ));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    serve(
        input,
        &mut out,
        &mut err,
        Arc::new(service(env, false, Box::new(|_| panic!("opened browser")))),
    );
    writer.join().unwrap();
    let frames: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(
        frames
            .iter()
            .filter(|f| f["method"] == "notifications/tools/list_changed")
            .count(),
        1,
        "{frames:?}"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn presence_records_ok_and_auth_answers_at_stdio() {
    if presence::snapshot().is_empty() {
        eprintln!("presence stdio test requires ps (denied in this sandbox)");
        return;
    }
    use impeccable_account::store::{Secret, State, Store};
    use std::io::Read;
    use std::sync::mpsc;

    struct Input(mpsc::Receiver<Vec<u8>>);
    impl Read for Input {
        fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
            match self.0.recv() {
                Ok(line) => { bytes[..line.len()].copy_from_slice(&line); Ok(line.len()) }
                Err(_) => Ok(0),
            }
        }
    }
    struct Output(Vec<u8>, mpsc::Sender<Value>);
    impl Write for Output {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.1.send(serde_json::from_slice(&self.0).unwrap()).unwrap();
            self.0.clear();
            Ok(())
        }
    }
    for kept in [false, true] {
        let root = std::env::temp_dir().join(format!("mcp-presence-{}-{kept}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let issuer = format!("http://{}", listener.local_addr().unwrap());
        let env = HashMap::from([
            ("IMPECCABLE_HOME".into(), root.display().to_string()),
            ("IMPECCABLE_ACCOUNT_URL".into(), issuer.clone()),
        ]);
        let account = Account::from_env(&env).unwrap();
        std::fs::create_dir_all(account.dir()).unwrap();
        let sign_in = |login| {
            let state: State = serde_json::from_value(json!({ "schema": 1, "issuer": issuer, "generation": 1, "login": login, "signed_in": true, "backend": "file", "token_endpoint": format!("{issuer}/token") })).unwrap();
            let store = Store::new(&account);
            let lock = store.lock().unwrap();
            store.save(&lock, &state, &Secret { generation: 1, refresh_token: "fixture-refresh".into(), access_token: "fixture-access".into(), access_expires_at: u64::MAX }).unwrap();
        };
        // Start with credentials, but no authenticated service answer: initialize and the first list fail with 503.
        sign_in(41);
        let schemas = json!({ "tools": [{ "name": TOOL, "inputSchema": { "type": "object" } }] });
        if kept {
            std::fs::write(account.dir().join("mcp-tools-list.json"), json!({ "login": 41, "result": schemas }).to_string()).unwrap();
        }
        let (late_started, started) = mpsc::channel();
        let (release_late, released) = mpsc::channel();
        let server = std::thread::spawn(move || {
            // Two offline answers, refresh, 401 + renewal + 401, recovery, then the held old-login call.
            // The client initially given no schemas also makes an OK call and re-lists.
            for _ in 0..if kept { 8 } else { 10 } {
                let (mut socket, _) = listener.accept().unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut bytes = Vec::new();
                let request: Value = loop {
                    let mut buf = [0; 4096];
                    let n = socket.read(&mut buf).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&buf[..n]);
                    if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        let header = String::from_utf8_lossy(&bytes[..end]);
                        let len: usize = header.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|s| s.trim().parse().unwrap())).unwrap();
                        if bytes.len() >= end + 4 + len {
                            break if header.starts_with("POST /token ") {
                                json!({ "method": "token" })
                            } else {
                                serde_json::from_slice(&bytes[end + 4..end + 4 + len]).unwrap()
                            };
                        }
                    }
                };
                if request["id"] == 6 {
                    late_started.send(()).unwrap();
                    released.recv_timeout(Duration::from_secs(10)).unwrap();
                }
                let (code, body) = if request["method"] == "token" {
                    (200, json!({ "access_token": "renewed-fixture", "refresh_token": "fixture-refresh", "token_type": "Bearer", "expires_in": 3600 }))
                } else if request["id"] == 1 || request["id"] == 0 {
                    (503, json!({ "error": "temporarily_unavailable" }))
                } else if request["id"] == 7 {
                    (401, json!({ "error": "not_signed_in" }))
                } else {
                    let result = if request["method"] == "tools/list" { schemas.clone() } else { json!({ "content": [] }) };
                    (200, json!({ "jsonrpc": "2.0", "id": request["id"], "result": result }))
                };
                let body = body.to_string();
                write!(socket, "HTTP/1.1 {code} Fixture\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
            }
        });
        let (requests, input) = mpsc::channel();
        let (output, replies) = mpsc::channel();
        let record = root.join(format!("running/{}.json", std::process::id()));
        std::thread::scope(|scope| {
            // Close stdin on assertion failure too, so the scoped server cannot wait forever.
            let requests = requests;
            let env_ref = &env;
            let root_ref = &root;
            scope.spawn(move || {
                serve_session(std::io::BufReader::new(Input(input)), &mut Output(Vec::new(), output), &mut Vec::new(),
                    Arc::new(service(env_ref.clone(), false, Box::new(|_| panic!("opened browser")))), None, Some((env_ref, root_ref)));
            });
            let send = |request: Value| requests.send(format!("{request}\n").into_bytes()).unwrap();
            let receive = || replies.recv_timeout(Duration::from_secs(10)).expect("stdio reply");
            let status = |expected: &str| {
                let until = Instant::now() + Duration::from_secs(2);
                loop {
                    let r: Value = serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
                    if r["tools"] == expected {
                        assert!(r["tools_at"].as_u64().unwrap() > 0);
                        assert_eq!(r["issuer"], account.issuer);
                        assert!(r.get("login").is_none());
                        break;
                    }
                    assert!(Instant::now() < until, "expected {expected}, got {r}");
                    std::thread::sleep(Duration::from_millis(10));
                }
            };
            let unchecked = || {
                let r: Value = serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
                assert_eq!(r["issuer"], account.issuer);
                assert!(r.get("tools").is_none(), "no authenticated answer: {r}");
                assert!(r.get("tools_at").is_none(), "no authenticated answer: {r}");
            };
            send(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }));
            assert_eq!(receive()["id"], 1);
            unchecked();
            send(json!({ "jsonrpc": "2.0", "id": 0, "method": "tools/list" }));
            let offline = receive();
            assert_eq!(offline["id"], 0);
            if kept { assert_eq!(offline["result"]["tools"][0]["name"], TOOL); }
            // A ping is a writer barrier: the list's served_tools update has finished before checking absence.
            send(json!({ "jsonrpc": "2.0", "id": 9, "method": "ping" }));
            assert_eq!(receive()["id"], 9);
            unchecked();
            std::fs::remove_file(account.dir().join("state.json")).unwrap();
            assert_eq!(receive()["method"], "notifications/tools/list_changed");
            status("signed_out");
            send(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }));
            let list = receive();
            assert_eq!(list["result"]["tools"].as_array().unwrap().len(), if kept { 2 } else { 1 });
            status("signed_out");

            // The CLI's sign-in changes on disk without any request from the agent.
            sign_in(42);
            assert_eq!(receive()["method"], "notifications/tools/list_changed");
            status(if kept { "signed_in" } else { "not_listed" });
            let cached: Value = serde_json::from_slice(&std::fs::read(account.dir().join("mcp-tools-list.json")).unwrap()).unwrap();
            assert_eq!(cached["login"], 42);
            assert_eq!(cached["result"]["tools"][0]["name"], TOOL);
            assert!(replies.recv_timeout(Duration::from_millis(3200)).is_err(), "only one change notice");
            if !kept {
                // Even an OK call from another path cannot fix a sign-in-only served list.
                send(tool_call(3, TOOL));
                assert_eq!(receive()["id"], 3);
                status("not_listed");
                send(json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list" }));
                assert_eq!(receive()["result"]["tools"][0]["name"], TOOL);
                status("signed_in");
            }
            // A real 401 is retried after token renewal, then recorded as Auth without changing the login.
            send(tool_call(7, TOOL));
            let rejected = receive();
            assert_eq!(rejected["id"], 7);
            assert_eq!(rejected["result"]["isError"], true);
            status("signed_out");
            send(tool_call(8, TOOL));
            assert_eq!(receive()["id"], 8);
            status("signed_in");

            // A successful old-login call is held until the watcher has recorded logout's Auth.
            send(tool_call(6, TOOL));
            started.recv_timeout(Duration::from_secs(10)).unwrap();
            std::fs::remove_file(account.dir().join("state.json")).unwrap();
            send(tool_call(5, TOOL));
            let (mut auth_reply, mut logout_notice) = (false, false);
            while !auth_reply || !logout_notice {
                let reply = receive();
                if reply["method"] == "notifications/tools/list_changed" {
                    logout_notice = true;
                } else {
                    assert_eq!(reply["id"], 5);
                    auth_reply = true;
                }
            }
            status("signed_out");
            release_late.send(()).unwrap();
            assert_eq!(receive()["id"], 6);
            status("signed_out");
            drop(requests);
        });
        server.join().unwrap();
        assert!(!record.exists(), "presence ends with the session");
        std::fs::remove_dir_all(root).unwrap();
    }
}

// Catches `loop.attach` with `from` reaching `Claims::named` and sending a `Req::Claim` to the server.
#[cfg(unix)]
#[test]
fn loop_attach_with_active_claims_never_claims_or_sends_name_upstream() {
    struct ClaimingUpstream {
        home: PathBuf,
        door: Arc<Door>,
        upstream_calls: Mutex<Vec<Value>>,
    }
    impl Upstream for ClaimingUpstream {
        fn call(&self, request: &Value) -> Result<Value, Failure> {
            let method = request["method"].as_str().unwrap_or("");
            if method == "tools/call" {
                self.upstream_calls.lock().unwrap().push(request.clone());
            }
            let result = match method {
                "initialize" => json!({ "protocolVersion": PROTOCOL, "capabilities": {}, "serverInfo": { "name": "impeccable", "version": "1" } }),
                "tools/list" => json!({ "tools": [{ "name": "loop.post", "inputSchema": { "type": "object" } }] }),
                _ => json!({ "content": [{ "type": "text", "text": "ok" }] }),
            };
            Ok(json!({ "jsonrpc": "2.0", "id": request["id"], "result": result }))
        }
        fn sign_in(&self) -> Result<(), String> {
            Ok(())
        }
        fn claims(&self, _here: Option<(&HashMap<String, String>, &std::path::Path)>) -> Option<Arc<claims::Claims>> {
            let place = claims::Place {
                harness: "claude",
                session: "0b5c6f4e-2c1d-4a8e-9f3b-7d6e5c4b3a22".into(),
                project: String::new(),
                branch: None,
                folder: None,
                installation: Some("installation-handle-0002".into()),
                home: self.home.clone(),
                proof: self.home.join("loop/claims/p.json"),
                rebind: self.home.join("claims/r.json"),
                name: None,
            };
            Some(Arc::new(claims::Claims::start(self.door.clone(), move || Some(place))?))
        }
    }

    let root = std::env::temp_dir().join(format!("impeccable-attach-claims-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let door = Arc::new(Door(Mutex::new(Vec::new())));
    let up = Arc::new(ClaimingUpstream {
        home: root.clone(),
        door: door.clone(),
        upstream_calls: Mutex::new(Vec::new()),
    });
    let mut env = HashMap::new();
    env.insert("HOME".into(), root.display().to_string());
    let input = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "claude-code" } } }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
            "name": "loop.attach",
            "arguments": { "from": "local-only-agent", "hosts": ["staging.example.com"] }
        } }),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {
            "name": "loop.attach",
            "arguments": { "urls": ["http://localhost:5173"] }
        } }),
    ]
    .iter()
    .map(|v| format!("{v}\n"))
    .collect::<String>();
    let mut out = Vec::new();
    let mut err = Vec::new();
    serve_session(std::io::Cursor::new(input), &mut out, &mut err, up.clone(), None, Some((&env, root.as_path())));
    let replies: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(replies[1]["result"]["isError"], json!(false));
    assert_eq!(replies[2]["result"]["isError"], json!(false));
    assert_eq!(replies[2]["result"]["structuredContent"]["counts"]["hosts"], json!(1));
    assert_eq!(replies[2]["result"]["structuredContent"]["counts"]["urls"], json!(1));
    assert!(
        door.0.lock().unwrap().is_empty(),
        "loop.attach must never initiate inbox claims: {:?}",
        *door.0.lock().unwrap()
    );
    assert!(
        up.upstream_calls.lock().unwrap().is_empty(),
        "loop.attach must never call upstream: {:?}",
        *up.upstream_calls.lock().unwrap()
    );
    let _ = std::fs::remove_dir_all(&root);
}
