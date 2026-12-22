//! `impeccable mcp` against the fake account service: a call goes through the CLI's own sign-in, and a sign-in that
//! was ended comes back with one approval and the held call answered.
#[path = "../../account/tests/support/mod.rs"]
mod support;
use impeccable_account::login;
use impeccable_mcp::{serve, service, service_in, Upstream, NO_BROWSER, NOT_SIGNED_IN, SIGN_IN_TOOL};
use serde_json::{json, Value};
use std::time::Duration;
use support::fake::{browser, Fake};

fn talk(env: &std::collections::HashMap<String, String>, browser_here: bool, line: &Value) -> Value {
    let up = std::sync::Arc::new(service(env.clone(), browser_here, Box::new(|url: &str| { browser(url); true })));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    serve(line.to_string().as_bytes(), &mut out, &mut err, up);
    let out = String::from_utf8(out).unwrap();
    serde_json::from_str(out.lines().last().unwrap()).unwrap()
}

// Catches the proxy not using the CLI's sign-in, a revoked sign-in not coming back with one approval, the held call
// not answered after it, and SSH getting anything but the one line.
#[test]
fn proxies_under_the_cli_sign_in_and_signs_in_again_once() {
    let fake = Fake::start();
    let env = fake.env("mcp-proxy");
    fake.route("POST", "/mcp", 200, vec![("content-type", "application/json".into())], json!({ "jsonrpc": "2.0", "id": 7, "result": { "content": [{ "type": "text", "text": "rules" }] } }).to_string());
    // Access tokens die at once, so every call refreshes: ending the grant is then what the proxy meets.
    fake.knobs.lock().unwrap().access_ttl = 0;
    login(&env, &mut |u: &str| browser(u), Duration::from_secs(10)).unwrap();
    let call = json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": "taste.get", "arguments": {} } });
    assert_eq!(talk(&env, true, &call)["result"]["content"][0]["text"], "rules");

    // The service ends the grant: refresh fails, so the proxy signs in again (one approval) and answers.
    let ended = fake.record.lock().unwrap().live_refresh_tokens();
    for t in ended { fake.record.lock().unwrap().end_grant_of(&t); }
    let logins = fake.hits("/oauth/token");
    assert_eq!(talk(&env, true, &call)["result"]["content"][0]["text"], "rules");
    assert!(fake.hits("/oauth/token") > logins);

    // Over SSH (no browser): the one line, and no sign-in started.
    let ended = fake.record.lock().unwrap().live_refresh_tokens();
    for t in ended { fake.record.lock().unwrap().end_grant_of(&t); }
    let said = talk(&env, false, &call);
    assert_eq!((said["result"]["content"][0]["text"].as_str(), said["result"]["isError"].as_bool()), (Some(NO_BROWSER), Some(true)));
}

// Catches a plan or workspace refusal (403 without `insufficient_scope`) sending the person to a browser sign-in on
// every call, and a missing scope (403 `insufficient_scope`) not doing so.
#[test]
fn opens_the_browser_only_for_a_missing_scope() {
    for (code, signs_in) in [("not-pro", false), ("insufficient_scope", true)] {
        let fake = Fake::start();
        let env = fake.env(&format!("mcp-403-{code}"));
        login(&env, &mut |u: &str| browser(u), Duration::from_secs(10)).unwrap();
        fake.route("POST", "/mcp", 403, vec![("content-type", "application/json".into())], json!({ "error": code }).to_string());
        let before = fake.hits("/oauth/token");
        let call = json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": { "name": "personas_list", "arguments": {} } });
        talk(&env, true, &call);
        assert_eq!(fake.hits("/oauth/token") > before, signs_in, "{code}");
    }
}

// Catches a machine that is not signed in opening the browser for a call nobody asked to sign in for, a tool the
// signed-out list hides included: the answer is at once, and no sign-in starts.
#[test]
fn a_signed_out_machine_opens_nothing_for_a_call() {
    let fake = Fake::start();
    let env = fake.env("mcp-signed-out-call");
    let opened = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = opened.clone();
    let up = std::sync::Arc::new(service(env.clone(), true, Box::new(move |_: &str| { seen.store(true, std::sync::atomic::Ordering::SeqCst); true })));
    for tool in ["setup.status", "journey.start"] {
        let call = json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": tool, "arguments": {} } });
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let started = std::time::Instant::now();
        serve(call.to_string().as_bytes(), &mut out, &mut err, up.clone());
        let said: Value = serde_json::from_str(String::from_utf8(out).unwrap().lines().last().unwrap()).unwrap();
        assert_eq!((said["result"]["content"][0]["text"].as_str(), said["result"]["isError"].as_bool()), (Some(NOT_SIGNED_IN), Some(true)), "{tool}");
        assert!(started.elapsed() < Duration::from_secs(5), "{tool}: {:?}", started.elapsed());
    }
    assert!(!opened.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(fake.hits("/oauth/token"), 0);
    let dir = impeccable_account::config::Account::from_env(&env).unwrap().dir();
    assert!(!dir.join("mcp-sign-in.lock").exists());
}

// Pins a grant that ended before the session began: the start's own list meets the refused refresh, which signs the
// machine out, so the session's calls answer as signed out rather than opening the browser.
#[test]
fn a_grant_ended_before_the_start_answers_as_signed_out() {
    let fake = Fake::start();
    let env = fake.env("mcp-ended-before-start");
    fake.route("POST", "/mcp", 200, vec![("content-type", "application/json".into())], json!({ "jsonrpc": "2.0", "id": 3, "result": { "tools": [] } }).to_string());
    fake.knobs.lock().unwrap().access_ttl = 0;
    login(&env, &mut |u: &str| browser(u), Duration::from_secs(10)).unwrap();
    let ended = fake.record.lock().unwrap().live_refresh_tokens();
    for t in ended { fake.record.lock().unwrap().end_grant_of(&t); }
    let opened = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = opened.clone();
    let up = std::sync::Arc::new(service(env.clone(), true, Box::new(move |_: &str| { seen.store(true, std::sync::atomic::Ordering::SeqCst); true })));
    let lines = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "setup.status", "arguments": {} } }),
    ];
    let input: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    serve(input.as_bytes(), &mut out, &mut err, up);
    let frames: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let call = frames.iter().find(|f| f["id"] == 3).expect("the call is answered");
    assert_eq!(call["result"]["content"][0]["text"], NOT_SIGNED_IN, "{frames:?}");
    assert!(!opened.load(std::sync::atomic::Ordering::SeqCst));
}

// Catches a browser that fails to open (DISPLAY set, no working opener) holding the agent's sign-in for five minutes.
#[test]
fn answers_at_once_when_the_browser_does_not_open() {
    let fake = Fake::start();
    let env = fake.env("mcp-no-opener");
    let up = std::sync::Arc::new(service(env.clone(), true, Box::new(|_: &str| false)));
    let call = json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": SIGN_IN_TOOL, "arguments": {} } });
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let started = std::time::Instant::now();
    serve(call.to_string().as_bytes(), &mut out, &mut err, up.clone());
    let said: Value = serde_json::from_str(String::from_utf8(out).unwrap().lines().last().unwrap()).unwrap();
    assert_eq!(said["result"]["content"][0]["text"], NO_BROWSER);
    // A second call while that sign-in is still waiting answers at once too, and starts no second sign-in.
    let (mut out, mut err) = (Vec::new(), Vec::new());
    serve(call.to_string().as_bytes(), &mut out, &mut err, up.clone());
    let again: Value = serde_json::from_str(String::from_utf8(out).unwrap().lines().last().unwrap()).unwrap();
    assert_eq!(again["result"]["content"][0]["text"], NO_BROWSER);
    assert!(started.elapsed() < Duration::from_secs(20));
}

/// Records what reaches the service.
#[derive(Default)]
struct Seen(std::sync::Mutex<Vec<Value>>);
impl impeccable_mcp::Upstream for Seen {
    fn call(&self, request: &Value) -> Result<Value, impeccable_mcp::Failure> {
        self.0.lock().unwrap().push(request.clone());
        Ok(json!({ "jsonrpc": "2.0", "id": request["id"], "result": {} }))
    }
    fn sign_in(&self) -> Result<(), String> { Ok(()) }
}
impl Seen {
    /// What reached the service for the request with this id (calls run side by side, so not by order).
    fn by_id(&self, id: u64) -> Value {
        self.0.lock().unwrap().iter().find(|r| r["id"] == id).cloned().unwrap_or(Value::Null)
    }
}

// Catches Claude Code and Codex, sharing the CLI's one sign-in, reading and replacing each other's Needs-you
// questions: a call that names no session is named for the agent that made it, and a named one is left alone.
#[test]
fn names_needs_you_calls_for_the_agent_that_made_them() {
    let lines = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "codex-mcp-client" } } }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "needs_you.post", "arguments": { "title": "t" } } }),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "needs_you.answer", "arguments": { "from": "tab 2" } } }),
        json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "taste.get", "arguments": {} } }),
        // REN-2504: Loop's tools are loop.*; needs_you.* stays callable until REN-2759.
        json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "loop.post", "arguments": { "title": "t" } } }),
        json!({ "jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": { "name": "loop.answer", "arguments": { "from": "tab 3" } } }),
    ];
    let input: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let seen = std::sync::Arc::new(Seen::default());
    serve(input.as_bytes(), &mut Vec::new(), &mut Vec::new(), seen.clone());
    let args = |i: u64| seen.by_id(i + 1)["params"]["arguments"].clone();
    assert_eq!(args(1)["from"], "codex-mcp-client");
    assert_eq!(args(2)["from"], "tab 2");
    assert!(args(3).get("from").is_none());
    assert_eq!(args(4)["from"], "codex-mcp-client");
    assert_eq!(args(5)["from"], "tab 3");

    // Unlisted clients are refused before reaching upstream unless IMPECCABLE_LOOP_WAKE=1 is set;
    // with the opt-in override, clientInfo.name is sanitized to a plain ASCII <=40-char `from` label.
    let long_expected = format!("{}bc", "a".repeat(38));
    let wake_env = std::collections::HashMap::from([("IMPECCABLE_LOOP_WAKE".to_string(), "1".to_string())]);
    let cwd = std::env::temp_dir();
    for (name, from) in [
        ("Claude\u{200B} Code\n✨", Some("Claude Code")),
        ("\u{2800}\u{200B}", None),
        (&format!("{}é{}", "a".repeat(38), "bcd"), Some(long_expected.as_str())),
    ] {
        let lines = [
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": name } } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "needs_you.list", "arguments": {} } }),
        ];
        let input: String = lines.iter().map(|l| format!("{l}\n")).collect();
        let blocked = std::sync::Arc::new(Seen::default());
        serve(input.as_bytes(), &mut Vec::new(), &mut Vec::new(), blocked.clone());
        assert!(blocked.by_id(2).is_null(), "unlisted client {name:?} should be refused without IMPECCABLE_LOOP_WAKE=1");

        let allowed = std::sync::Arc::new(Seen::default());
        impeccable_mcp::serve_limited(
            input.as_bytes(),
            &mut Vec::new(),
            &mut Vec::new(),
            allowed.clone(),
            None,
            Some((&wake_env, cwd.as_path())),
            impeccable_mcp::Limits::default(),
        );
        assert_eq!(allowed.by_id(2)["params"]["arguments"]["from"].as_str(), from);
    }
}

// Catches (review, Greptile) a slow start serving the previous person's tools and instructions: what a session keeps
// belongs to the sign-in that fetched it, gone once that sign-in ends and never shown to the next one.
#[test]
fn kept_answers_belong_to_the_sign_in_that_fetched_them() {
    let fake = Fake::start();
    let env = fake.env("mcp-kept");
    fake.route("POST", "/mcp", 200, vec![("content-type", "application/json".into())], json!({ "jsonrpc": "2.0", "id": 2, "result": { "tools": [{ "name": "loop.post" }] } }).to_string());
    login(&env, &mut |u: &str| browser(u), Duration::from_secs(10)).unwrap();
    let up = std::sync::Arc::new(service(env.clone(), false, Box::new(|_: &str| false)));
    let list = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" });
    serve(format!("{list}\n").as_bytes(), &mut Vec::new(), &mut Vec::new(), up.clone());
    assert_eq!(up.kept("tools/list").unwrap()["tools"][0]["name"], "loop.post");

    impeccable_account::logout(&env).unwrap();
    assert!(up.kept("tools/list").is_none(), "signed out");
    login(&env, &mut |u: &str| browser(u), Duration::from_secs(10)).unwrap();
    assert!(up.kept("tools/list").is_none(), "a later sign-in");
}

/// Records what reaches the service, and lists Loop, Taste and an already-underscored tool.
#[derive(Default)]
struct Listing(std::sync::Mutex<Vec<Value>>);
impl impeccable_mcp::Upstream for Listing {
    fn call(&self, request: &Value) -> Result<Value, impeccable_mcp::Failure> {
        self.0.lock().unwrap().push(request.clone());
        let result = if request["method"] == "tools/list" {
            json!({ "tools": [
                { "name": "loop.post", "inputSchema": { "type": "object" } },
                { "name": "taste.get", "inputSchema": { "type": "object" } },
                { "name": "apps_list", "inputSchema": { "type": "object" } },
                { "name": "inbox.read", "inputSchema": { "type": "object" } },
            ] })
        } else {
            json!({})
        };
        Ok(json!({ "jsonrpc": "2.0", "id": request["id"], "result": result }))
    }
    fn sign_in(&self) -> Result<(), String> { Ok(()) }
}
impl Listing {
    fn by_id(&self, id: u64) -> Value {
        self.0.lock().unwrap().iter().find(|r| r["id"] == id).cloned().unwrap_or(Value::Null)
    }
}

/// The names a client was listed, and what reached the service for each call, from one session.
fn session_as(client: &str, calls: &[&str]) -> (Vec<String>, Vec<Value>) {
    let mut lines = vec![
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": client } } }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    ];
    for (i, name) in calls.iter().enumerate() {
        lines.push(json!({ "jsonrpc": "2.0", "id": 10 + i, "method": "tools/call", "params": { "name": name, "arguments": { "title": "t" } } }));
    }
    let input: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let up = std::sync::Arc::new(Listing::default());
    let mut out = Vec::new();
    serve(input.as_bytes(), &mut out, &mut Vec::new(), up.clone());
    let listed: Value = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str::<Value>(l).unwrap()).find(|r| r["id"] == 2).unwrap();
    let names = listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    let seen = (0..calls.len()).map(|i| up.by_id(10 + i as u64)["params"].clone()).collect();
    (names, seen)
}

// Catches (REN-2509) Antigravity seeing Impeccable's tools with no parameters, since it drops the schema of any tool
// whose name holds a dot, so it could never post a card; and an underscore call losing the claim, receipt and session
// name the proxy gives `loop.post`. Loop is offered there again (REN-3139), under every name agy gives itself.
#[test]
fn antigravity_lists_underscore_names_and_either_form_reaches_the_service_dotted() {
    for client in ["antigravity-client", "Google Antigravity", "agy"] {
        let (names, seen) = session_as(client, &["loop_post", "taste_get", "loop.post", "apps_list"]);
        assert_eq!(names, ["loop_post", "taste_get", "apps_list", "inbox_read", "loop_attach"], "{client}");
        assert_eq!(seen[0]["name"], "loop.post");
        assert_eq!(seen[0]["arguments"]["from"], client, "an underscore Loop call is still named for its agent");
        assert_eq!(seen[1]["name"], "taste.get");
        assert_eq!(seen[2]["name"], "loop.post");
        assert_eq!(seen[3]["name"], "apps_list");
    }
}

// Catches blocking-only or unknown clients being listed Loop's tools (`loop.*`, `inbox.*`) while every harness
// with proven non-blocking wake (Claude Code, Codex, Antigravity, Grok Build / Cursor, opencode) gets them, and
// any custom host setting `IMPECCABLE_LOOP_WAKE=1` alongside `impeccable loop listen` opts in cleanly.
#[test]
fn only_nonblocking_clients_or_wake_override_get_loops_tools() {
    for client in [
        "claude-code",
        "codex-mcp-client",
        "antigravity-client",
        "cursor-vscode",
        "Cursor",
        "grok-shell-impeccable",
        "opencode",
    ] {
        let (names, seen) = session_as(client, &["loop.post"]);
        let has = |n: &str| names.iter().any(|x| x == n || x == &n.replace('.', "_"));
        assert!(has("loop.post"), "{client} missing loop.post: {names:?}");
        assert!(has("inbox.read"), "{client} missing inbox.read: {names:?}");
        assert!(has("taste.get") && has("apps_list"), "{client} keeps Impeccable's other tools: {names:?}");
        assert_eq!(seen.len(), 1, "{client} loop.post call should reach upstream");
        assert_eq!(seen[0]["name"], "loop.post", "{client}");
    }

    for client in [
        "claude-ai",
        "Codex Desktop",
        "",
        "github-copilot-developer",
        "gemini-cli-mcp-client",
        "t3-cloud-agent",
    ] {
        let (names, seen) = session_as(client, &["loop.post", "taste.get"]);
        assert!(!names.iter().any(|x| x.starts_with("loop") || x.starts_with("inbox")), "{client} leaked Loop tools: {names:?}");
        assert!(names.iter().any(|x| x == "taste.get") && names.iter().any(|x| x == "apps_list"), "{client} lost other tools: {names:?}");
        assert!(seen[0].is_null(), "{client} loop.post should be refused locally before upstream");
        assert_eq!(seen[1]["name"], "taste.get", "{client} other tools stay callable");
    }

    // Explicit opt-in for hosts running `impeccable loop listen`: IMPECCABLE_LOOP_WAKE=1 exposes Loop tools.
    let lines = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "t3-cloud-agent" } } }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        json!({ "jsonrpc": "2.0", "id": 10, "method": "tools/call", "params": { "name": "loop.post", "arguments": { "title": "t" } } }),
    ];
    let input: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let up = std::sync::Arc::new(Listing::default());
    let mut out = Vec::new();
    let env = std::collections::HashMap::from([("IMPECCABLE_LOOP_WAKE".to_string(), "1".to_string())]);
    let cwd = std::env::temp_dir();
    impeccable_mcp::serve_limited(
        input.as_bytes(),
        &mut out,
        &mut Vec::new(),
        up.clone(),
        None,
        Some((&env, cwd.as_path())),
        impeccable_mcp::Limits::default(),
    );
    let listed: Value = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str::<Value>(l).unwrap()).find(|r| r["id"] == 2).unwrap();
    let names: Vec<String> = listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    assert!(names.iter().any(|x| x == "loop.post"), "wake override should list loop.post: {names:?}");
    assert_eq!(up.by_id(10)["params"]["name"], "loop.post");
}

// Catches Claude Code and Codex losing the dotted names their Loop line says (`loop.post`), while a call in the
// underscore form still works for them.
#[test]
fn claude_and_codex_keep_dotted_names_and_take_either_form() {
    for client in ["claude-code", "codex-mcp-client"] {
        let (names, seen) = session_as(client, &["loop.post", "loop_post", "needs_you_post"]);
        assert_eq!(names, ["loop.post", "taste.get", "apps_list", "inbox.read", "loop.attach"], "{client}");
        for (i, call) in seen.iter().enumerate() {
            assert_eq!(call["arguments"]["from"], client, "{client} call {i}");
        }
        assert_eq!(seen[0]["name"], "loop.post");
        assert_eq!(seen[1]["name"], "loop.post");
        assert_eq!(seen[2]["name"], "needs_you.post");
    }
}

// Catches (REN-3029): `impeccable mcp` omitting `Impeccable-Project` on proxied `/mcp` requests,
// causing `loop.post` in a Team repo to error with "Name the workspace", or sending a different
// key for `.git` vs non-`.git` remotes, or sending a header outside a repository.
#[test]
fn sends_project_header_from_working_folder_and_omits_without_repo() {
    let fake = Fake::start();
    let env = fake.env("mcp-project-header");
    let home = std::path::PathBuf::from(&env["HOME"]);
    let repo = home.join("crewline");
    let plain = home.join("plain");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&plain).unwrap();
    let git = |args: &[&str]| {
        assert!(
            std::process::Command::new("git")
                .args(["-c", "core.fsmonitor=false", "-C"])
                .arg(&repo)
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        );
    };
    git(&["init", "-q"]);
    git(&["remote", "add", "origin", "https://github.com/acme/crewline.git"]);

    fake.route(
        "POST",
        "/mcp",
        200,
        vec![("content-type", "application/json".into())],
        json!({ "jsonrpc": "2.0", "id": 1, "result": { "tools": [] } }).to_string(),
    );
    login(&env, &mut |u: &str| browser(u), Duration::from_secs(10)).unwrap();

    // Warm git and read the canonical repo key for comparison.
    let expected = (0..5)
        .find_map(|_| impeccable_account::repo::repo_key(&repo.display().to_string(), &env))
        .map(|(k, _)| k)
        .expect("repo_key");
    assert_eq!(expected.len(), 64);

    let session_input = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "clientInfo": { "name": "claude-code" } } }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "loop.post", "arguments": { "title": "t" } } }),
    ]
    .iter()
    .map(|l| format!("{l}\n"))
    .collect::<String>();

    let up = std::sync::Arc::new(service_in(env.clone(), Some(repo.clone()), false, Box::new(|_: &str| false)));
    serve(session_input.as_bytes(), &mut Vec::new(), &mut Vec::new(), up);
    let seen = fake.record.lock().unwrap().mcp_projects.clone();
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert!(seen.iter().all(|h| h.as_deref() == Some(expected.as_str())), "{seen:?}");

    // Switching the remote to omit `.git` yields the exact same `Impeccable-Project` key.
    git(&["config", "remote.origin.url", "https://github.com/acme/crewline"]);
    fake.record.lock().unwrap().mcp_projects.clear();
    let one_call = format!(
        "{}\n",
        json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "loop.post", "arguments": { "title": "t" } } })
    );
    let up = std::sync::Arc::new(service_in(env.clone(), Some(repo.clone()), false, Box::new(|_: &str| false)));
    serve(one_call.as_bytes(), &mut Vec::new(), &mut Vec::new(), up);
    assert_eq!(fake.record.lock().unwrap().mcp_projects, vec![Some(expected)]);

    // Outside any git repository, the header is omitted.
    fake.record.lock().unwrap().mcp_projects.clear();
    let up = std::sync::Arc::new(service_in(env.clone(), Some(plain), false, Box::new(|_: &str| false)));
    serve(one_call.as_bytes(), &mut Vec::new(), &mut Vec::new(), up);
    assert_eq!(fake.record.lock().unwrap().mcp_projects, vec![None]);
}

// Proves the MCP proxy never fills omitted optional array arguments (such as `assets: []` on
// `artifact.update`) — for both dotted clients and underscore-renamed clients — and leaves the
// upstream tool's `inputSchema` untouched.
#[test]
fn artifact_update_omitted_optional_arrays_are_not_synthesized() {
    let schema = json!({
        "type": "object",
        "required": ["id"],
        "properties": {
            "id": { "type": "string" },
            "edits": { "type": "array", "items": { "type": "object" } },
            "assets": { "type": "array", "items": { "type": "string" } }
        }
    });
    for (client, called_name) in [
        ("claude-code", "artifact.update"),
        ("antigravity-client", "artifact_update"),
    ] {
        let fake = Fake::start();
        let env = fake.env(&format!("mcp-omitted-assets-{client}"));
        // Fake::route returns this for every POST /mcp; `tools/list` inspects `result.tools`
        // while `tools/call` forwards the reply verbatim, and `fake.record.bodies` captures the
        // exact JSON body sent upstream over HTTP.
        fake.route(
            "POST",
            "/mcp",
            200,
            vec![("content-type", "application/json".into())],
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "result": {
                    "tools": [{
                        "name": "artifact.update",
                        "description": "Update an artifact.",
                        "inputSchema": schema
                    }]
                }
            })
            .to_string(),
        );
        login(&env, &mut |u: &str| browser(u), Duration::from_secs(10)).unwrap();

        let edits = json!([{ "old": "before", "new": "after" }]);
        let session = [
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "clientInfo": { "name": client } } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
            json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": called_name, "arguments": { "id": "art-1", "edits": edits } } }),
        ]
        .iter()
        .map(|l| format!("{l}\n"))
        .collect::<String>();

        let up = std::sync::Arc::new(service(env.clone(), false, Box::new(|_: &str| false)));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        serve(session.as_bytes(), &mut out, &mut err, up);

        // `tools/list` kept `artifact.update`'s inputSchema untouched (only renamed `name` for underscore clients).
        let replies: Vec<Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let listed = replies.iter().find(|r| r["id"] == 2).expect("tools/list reply");
        assert_eq!(listed["result"]["tools"][0]["name"], called_name, "{client}");
        assert_eq!(listed["result"]["tools"][0]["inputSchema"], schema, "{client}");

        // The exact JSON forwarded upstream to POST /mcp for tools/call must not contain `assets`.
        let bodies = fake.record.lock().unwrap().bodies.clone();
        let forwarded = bodies
            .iter()
            .filter(|(path, _)| path == "/mcp")
            .map(|(_, body)| body)
            .find(|b| b["method"] == "tools/call")
            .expect("forwarded tools/call body");
        assert_eq!(forwarded["params"]["name"], "artifact.update", "{client}: {forwarded}");
        let args = forwarded["params"]["arguments"].as_object().expect("arguments object");
        assert!(!args.contains_key("assets"), "{client}: proxy synthesized assets key: {forwarded}");
        assert_eq!(
            forwarded["params"]["arguments"],
            json!({ "id": "art-1", "edits": edits }),
            "{client}: {forwarded}"
        );
    }
}

#[test]
fn taste_403_insufficient_scope_under_taste_beta_never_opens_browser() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.cli_mcp = true;
        k.taste = true;
        k.taste_beta = true;
        k.taste_beta_joined = false;
    }
    let env = fake.env("mcp-taste-beta-no-loop");
    login(&env, &mut |u: &str| browser(u), Duration::from_secs(10)).unwrap();
    fake.route(
        "POST",
        "/mcp",
        403,
        vec![("content-type", "application/json".into())],
        json!({ "error": "insufficient_scope" }).to_string(),
    );

    let opens = Arc::new(AtomicUsize::new(0));
    let opens_seen = opens.clone();
    let up = Arc::new(service(
        env.clone(),
        true,
        Box::new(move |url: &str| {
            opens_seen.fetch_add(1, Ordering::SeqCst);
            browser(url);
            true
        }),
    ));
    let tokens_before = fake.hits("/oauth/token");
    let session = format!(
        "{}\n{}\n{}\n",
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "taste.get", "arguments": {} } }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "taste.get", "arguments": {} } }),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "taste.note", "arguments": { "rule": "quiet borders" } } }),
    );
    let (mut out, mut err) = (Vec::new(), Vec::new());
    serve(session.as_bytes(), &mut out, &mut err, up);
    let replies: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(replies.len(), 3, "{replies:?}");
    for r in &replies {
        let text = r["result"]["content"][0]["text"].as_str().unwrap_or("");
        assert!(
            text.contains("Taste is not enabled on this sign-in yet"),
            "expected plain fallback message, got: {r}"
        );
    }
    assert_eq!(opens.load(Ordering::SeqCst), 0, "must never pop browser under taste beta");
    assert_eq!(fake.hits("/oauth/token"), tokens_before, "must not re-run oauth token exchange");
}

#[test]
fn taste_403_insufficient_scope_after_reauth_still_ungranted_never_loops() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.cli_mcp = true;
        k.taste = true;
        k.taste_beta = false;
        k.taste_denied = true;
    }
    let env = fake.env("mcp-taste-ga-no-loop");
    login(&env, &mut |u: &str| browser(u), Duration::from_secs(10)).unwrap();
    fake.route(
        "POST",
        "/mcp",
        403,
        vec![("content-type", "application/json".into())],
        json!({ "error": "insufficient_scope" }).to_string(),
    );

    let opens = Arc::new(AtomicUsize::new(0));
    let opens_seen = opens.clone();
    let up = Arc::new(service(
        env.clone(),
        true,
        Box::new(move |url: &str| {
            opens_seen.fetch_add(1, Ordering::SeqCst);
            browser(url);
            true
        }),
    ));
    let call1 = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "taste.get", "arguments": {} } });
    let (mut out1, mut err1) = (Vec::new(), Vec::new());
    serve(format!("{call1}\n").as_bytes(), &mut out1, &mut err1, up.clone());
    let r1: Value = serde_json::from_str(String::from_utf8(out1).unwrap().lines().last().unwrap()).unwrap();
    assert!(
        r1["result"]["content"][0]["text"]
            .as_str()
            .is_some_and(|t| t.contains("Taste is not enabled on this sign-in yet")),
        "{r1}"
    );
    assert_eq!(opens.load(Ordering::SeqCst), 1, "should try re-auth once when GA offers taste:read");

    // Second call on the same sign-in must NOT open the browser again.
    let call2 = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "taste.get", "arguments": {} } });
    let (mut out2, mut err2) = (Vec::new(), Vec::new());
    serve(format!("{call2}\n").as_bytes(), &mut out2, &mut err2, up);
    let r2: Value = serde_json::from_str(String::from_utf8(out2).unwrap().lines().last().unwrap()).unwrap();
    assert!(
        r2["result"]["content"][0]["text"]
            .as_str()
            .is_some_and(|t| t.contains("Taste is not enabled on this sign-in yet")),
        "{r2}"
    );
    assert_eq!(opens.load(Ordering::SeqCst), 1, "must not open browser a second time after ungranted re-auth");
}

#[test]
fn taste_alternating_read_and_write_refusals_never_reopen_browser_forever() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.cli_mcp = true;
        k.taste = true;
        k.taste_beta = false;
        k.taste_denied = true;
    }
    let env = fake.env("mcp-taste-alt-no-loop");
    login(&env, &mut |u: &str| browser(u), Duration::from_secs(10)).unwrap();
    fake.route(
        "POST",
        "/mcp",
        403,
        vec![("content-type", "application/json".into())],
        json!({ "error": "insufficient_scope" }).to_string(),
    );

    let opens = Arc::new(AtomicUsize::new(0));
    let opens_seen = opens.clone();
    let up = Arc::new(service(
        env.clone(),
        true,
        Box::new(move |url: &str| {
            opens_seen.fetch_add(1, Ordering::SeqCst);
            browser(url);
            true
        }),
    ));
    let invoke = |id: u64, name: &str| {
        let req = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": {} } });
        let (mut out, mut err) = (Vec::new(), Vec::new());
        serve(format!("{req}\n").as_bytes(), &mut out, &mut err, up.clone());
        let reply: Value = serde_json::from_str(String::from_utf8(out).unwrap().lines().last().unwrap()).unwrap();
        assert!(
            reply["result"]["content"][0]["text"]
                .as_str()
                .is_some_and(|t| t.contains("Taste is not enabled on this sign-in yet")),
            "{name} -> {reply}"
        );
    };

    // First denied read + first denied write each try re-auth once; after that, alternating
    // reads and writes must never reset each other or reopen the browser.
    invoke(1, "taste.get");
    invoke(2, "taste.note");
    let after_both = opens.load(Ordering::SeqCst);
    assert_eq!(after_both, 2, "at most one re-auth per distinct Taste scope");
    invoke(3, "taste.get");
    invoke(4, "taste.note");
    invoke(5, "taste.get");
    assert_eq!(
        opens.load(Ordering::SeqCst),
        after_both,
        "alternating taste.get and taste.note must not keep reopening the browser"
    );
}

#[test]
fn taste_transient_metadata_failure_does_not_cache_unoffered() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.cli_mcp = true;
        k.taste = true;
        k.taste_beta = false;
        k.taste_denied = true;
    }
    let env = fake.env("mcp-taste-meta-recover");
    login(&env, &mut |u: &str| browser(u), Duration::from_secs(10)).unwrap();

    // First call: metadata returns 500 while /mcp returns 403 insufficient_scope.
    // Must not open browser blindly AND must not cache the failure.
    fake.route("GET", "/.well-known/oauth-authorization-server", 500, vec![], "{}");
    fake.route(
        "POST",
        "/mcp",
        403,
        vec![("content-type", "application/json".into())],
        json!({ "error": "insufficient_scope" }).to_string(),
    );

    let opens = Arc::new(AtomicUsize::new(0));
    let opens_seen = opens.clone();
    let up = Arc::new(service(
        env.clone(),
        true,
        Box::new(move |url: &str| {
            opens_seen.fetch_add(1, Ordering::SeqCst);
            browser(url);
            true
        }),
    ));
    let req1 = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "taste.get", "arguments": {} } });
    let (mut out1, mut err1) = (Vec::new(), Vec::new());
    serve(format!("{req1}\n").as_bytes(), &mut out1, &mut err1, up.clone());
    assert_eq!(opens.load(Ordering::SeqCst), 0, "failed metadata read must not pop browser");

    // Metadata recovers (advertises taste:read with impeccable_taste_beta: false).
    let recovered_meta = json!({
        "issuer": fake.url,
        "authorization_endpoint": format!("{}/app/oauth/authorize", fake.url),
        "token_endpoint": format!("{}/oauth/token", fake.url),
        "code_challenge_methods_supported": ["S256"],
        "authorization_response_iss_parameter_supported": true,
        "impeccable_cli_mcp": true,
        "impeccable_taste_beta": false,
        "scopes_supported": ["account:read", "rules:read", "taste:read", "taste:write"]
    });
    fake.route(
        "GET",
        "/.well-known/oauth-authorization-server",
        200,
        vec![("content-type", "application/json".into())],
        recovered_meta.to_string(),
    );
    fake.knobs.lock().unwrap().taste_denied = false;
    let req2 = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "taste.get", "arguments": {} } });
    let (mut out2, mut err2) = (Vec::new(), Vec::new());
    serve(format!("{req2}\n").as_bytes(), &mut out2, &mut err2, up);
    assert_eq!(
        opens.load(Ordering::SeqCst),
        1,
        "after metadata recovers, the next taste.get must re-auth rather than stay permanently suppressed"
    );
}

// Catches an answer past the 1 MB this client reads (a journey's stills, five large ones) said as "can't be reached",
// which sends the agent to wait and retry the same call.
#[test]
fn an_answer_too_large_to_read_says_so() {
    let fake = Fake::start();
    let env = fake.env("mcp-too-large");
    login(&env, &mut |u: &str| browser(u), Duration::from_secs(10)).unwrap();
    let big = json!({ "jsonrpc": "2.0", "id": 5, "result": { "content": [{ "type": "image", "data": "A".repeat(1_100_000) }] } });
    fake.route("POST", "/mcp", 200, vec![("content-type", "application/json".into())], big.to_string());
    let call = json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "journey.status", "arguments": { "id": "j", "stills": [1, 2, 3, 4, 5] } } });
    assert_eq!(
        talk(&env, true, &call)["error"],
        json!({ "code": -32603, "message": "Impeccable's answer was too large to read here (over 1 MB). Ask for less at once, such as fewer stills." })
    );
}
