//! `impeccable journeys` as a person or an agent drives it, against the fake
//! account service: what it sends, the one JSON object it prints, and its
//! exit codes.
#[path = "../../account/tests/support/fake.rs"]
mod fake;
use fake::{browser, Fake};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Command, Output, Stdio};

const START: &str = "/cli/v1/journeys";
const ONE: &str = "/cli/v1/journeys/j1";

fn impeccable(env: &HashMap<String, String>, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_impeccable"));
    cmd.args(args).env_clear().envs(env).stdin(Stdio::null());
    for key in ["PATH", "SystemRoot", "TEMP", "TMP"] {
        if let Ok(v) = std::env::var(key) {
            cmd.env(key, v);
        }
    }
    // A test never opens the developer's browser.
    cmd.env("IMPECCABLE_NO_BROWSER", "1");
    cmd.current_dir(&env["HOME"]);
    cmd
}

/// A service with journeys on, and a machine signed in to it.
fn signed_in(name: &str) -> (Fake, HashMap<String, String>) {
    let fake = Fake::start();
    fake.knobs.lock().unwrap().journeys = true;
    let env = fake.env(name);
    let mut child = impeccable(&env, &["login", "--no-browser"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut url)
        .unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    (fake, env)
}

fn answer(fake: &Fake, method: &str, path: &str, status: u16, body: Value) {
    fake.route(method, path, status, vec![], body.to_string());
}

fn started(fake: &Fake) {
    let page = format!("{}/app/acme/journeys/j1", fake.url);
    answer(fake, "POST", START, 200, json!({ "id": "j1", "state": "queued", "device": "mobile", "page": page }));
}

fn status(state: &str, outcome: Value) -> Value {
    json!({
        "id": "j1", "state": state, "device": "mobile", "error": null, "outcome": outcome,
        "steps": [{ "n": 1, "did": "Opened /todos", "said": "", "issue": "The Add button does nothing" }],
    })
}

/// A plan id shaped as the service signs one: `<base64url body>.<base64url signature>`, the body carrying the steps.
fn signed_plan_id(steps: &Value) -> String {
    use base64::Engine;
    let b64 = |bytes: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    let body = json!({ "u": "user-1", "s": steps, "d": "ab".repeat(32), "e": 1_766_000_000_000u64 });
    format!("{}.{}", b64(body.to_string().as_bytes()), b64(&[0xfb; 32]))
}

fn stdout_json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("stdout is not one JSON object: {}", String::from_utf8_lossy(&out.stdout)))
}

#[test]
fn a_journey_is_started_followed_to_its_end_and_reported() {
    // Catches: the start request losing what was asked (who, where, which browser), the sign-in asking for no journeys scope, or the result not reaching stdout as one object.
    let (fake, env) = signed_in("journeys-run");
    assert!(fake.record.lock().unwrap().scopes[0].contains("journeys:start"));
    started(&fake);
    let outcome = json!({
        "finished": true, "steps": 1, "ms": 48000, "replayUrl": null,
        "doneWhen": [{ "text": "A todo is listed", "met": true }],
        "issues": [{ "step": 1, "page": "/todos", "what": "The Add button does nothing" }],
    });
    answer(&fake, "GET", ONE, 200, status("done", outcome));
    let out = impeccable(&env, &["journeys", "add a todo", "--url", "http://localhost:5173/todos", "--repo", "acme/storefront", "--as", "dana", "--new", "--device", "phone", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    let sent = fake.record.lock().unwrap().bodies.clone();
    assert_eq!(
        sent,
        [(START.to_string(), json!({
            "repo": "acme/storefront", "app": "main", "goal": "add a todo", "doneWhen": [],
            "url": "http://localhost:5173/todos", "persona": "dana", "browser": "chrome",
            "visitMode": "new", "device": "mobile",
        }))]
    );
    let v = stdout_json(&out);
    assert_eq!((&v["id"], &v["state"], &v["finished"], &v["device"]), (&json!("j1"), &json!("done"), &json!(true), &json!("mobile")));
    assert_eq!(v["issues"][0]["step"], 1);
}

#[test]
fn an_agent_starts_one_detached_reads_where_it_stands_and_calls_it_off() {
    // Catches: --detach waiting for the end, a journey still going read as ended (exit 0 or 1), or stop not reaching the service.
    let (fake, env) = signed_in("journeys-detach");
    started(&fake);
    let out = impeccable(&env, &["journeys", "add-a-todo", "--pr", "12", "--repo", "acme/storefront", "--cloud", "--detach", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let v = stdout_json(&out);
    assert_eq!((v["id"].as_str(), v["page"].as_str()), (Some("j1"), Some(format!("{}/app/acme/journeys/j1", fake.url).as_str())));
    assert_eq!(fake.hits(ONE), 0);
    let sent = fake.record.lock().unwrap().bodies[0].1.clone();
    assert_eq!((&sent["errand"], &sent["pr"], &sent["browser"]), (&json!("add-a-todo"), &json!(12), &json!("cloud")));

    answer(&fake, "GET", ONE, 200, status("walking", Value::Null));
    let out = impeccable(&env, &["journeys", "status", "j1", "--json"]).output().unwrap();
    assert_eq!(out.status.code(), Some(3));
    let v = stdout_json(&out);
    assert_eq!((&v["state"], &v["steps"], v["issues"].as_array().map(Vec::len)), (&json!("walking"), &json!(1), Some(1)));

    answer(&fake, "POST", "/cli/v1/journeys/j1/cancel", 200, json!({ "id": "j1", "state": "cancelled" }));
    let out = impeccable(&env, &["journeys", "stop", "j1", "--json"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stdout_json(&out), json!({ "id": "j1", "state": "cancelled" }));
}

#[test]
fn each_way_a_journey_cannot_start_has_its_code_and_exit() {
    // Catches: a refusal read as "unreachable" (an agent would retry it forever), a missing journeys scope not sending the person to sign in, an account without Pro not told that journeys come with Pro and where its trial starts, another refusal naming Pro or pricing, a page on another site being accepted, Impeccable's own missing piece blamed on the person's extension, a password in the address printed back, and a refusal losing the persona, address or command it names.
    let (fake, env) = signed_in("journeys-refused");
    let run = || {
        impeccable(&env, &["journeys", "add a todo", "--url", "http://ana:hunter2@localhost:5173", "--repo", "acme/storefront", "--as", "mira", "--json"])
            .output()
            .unwrap()
    };
    let mut unknown = String::new();
    for (status, body, error, exit, carries) in [
        (418, json!({ "error": "a-new-code" }), "a-new-code", 2, ""),
        (404, Value::Null, "not-enabled", 2, ""),
        (409, json!({ "error": "no-cast" }), "no-cast", 2, ""),
        (409, json!({ "error": "no-browser" }), "no-browser", 2, ""),
        (403, json!({ "error": "not-pro" }), "not-pro", 2, "/app/-/account?tab=plan"),
        (403, json!({ "error": "insufficient_scope" }), "not-signed-in", 4, "login"),
        (500, json!({}), "unreachable", 2, ""),
        (418, json!({}), "unknown", 2, ""),
        (418, json!({ "error": "" }), "unknown", 2, ""),
        (200, json!({ "id": "j1", "state": "queued", "page": "https://elsewhere.example/j1" }), "outdated", 2, ""),
        // The codes a newer service sends in place of bad-url, no-terms, bad-request and no-access.
        (400, json!({ "error": "private-url" }), "private-url", 2, "localhost:5173"),
        (403, json!({ "error": "no-own-terms" }), "no-own-terms", 2, ""),
        (409, json!({ "error": "ambiguous-persona", "message": "Two of your personas are called mira." }), "ambiguous-persona", 2, "mira"),
        (403, json!({ "error": "no-github" }), "no-github", 2, "login"),
        (409, json!({ "error": "screen-reader" }), "screen-reader", 2, "mira"),
        (409, json!({ "error": "no-persona" }), "no-persona", 2, "journeys personas --repo acme/storefront"),
    ] {
        let sent = if body.is_null() { String::new() } else { body.to_string() };
        fake.route("POST", START, status, vec![], sent);
        let out = run();
        assert_eq!(stdout_json(&out)["error"], error, "{status}");
        assert_eq!(out.status.code(), Some(exit), "{status}");
        assert!(!out.stderr.is_empty(), "{status}: no line saying what to do");
        let line = String::from_utf8_lossy(&out.stderr).to_string();
        if error == "a-new-code" {
            unknown = line.clone();
        } else if body["error"].as_str().is_some_and(|c| c.contains('-')) {
            assert_ne!(line, unknown, "{error}: read as a code this version doesn't know");
        }
        assert!(line.contains(carries), "{error}: {line}");
        // Only an account without Pro hears of Pro: the line names it with its trial.
        assert_eq!(line.contains("Pro") && line.contains("trial"), error == "not-pro", "{status}: {line}");
        assert!(!line.contains("pricing"), "{status}: {line}");
        // A refused start is never the person's extension: that is checked once the journey waits for Chrome.
        assert!(!line.contains("chromewebstore.google.com"), "{status}: {line}");
        assert!(!line.contains("--cloud") && !line.contains("hunter2"), "{status}: {line}");
    }
    // An address that doesn't parse is never printed back either.
    fake.route("POST", START, 400, vec![], json!({ "error": "private-url" }).to_string());
    let out = impeccable(&env, &["journeys", "add a todo", "--url", "http://ana:hunter2@localhost:bad", "--repo", "acme/storefront", "--json"])
        .output()
        .unwrap();
    assert_eq!(stdout_json(&out)["error"], "private-url");
    assert!(!String::from_utf8_lossy(&out.stderr).contains("hunter2"));
    assert_eq!(fake.hits(ONE), 0);
}

#[test]
fn a_refused_list_says_what_cant_be_seen_and_a_refused_start_what_cant_start() {
    // Catches: `journeys personas` or `saved` refused `no-access` telling the person they can't start journeys, when
    // nothing was being started (and the repository may only have moved), and the read line leaking into a start.
    let (fake, env) = signed_in("journeys-read-refused");
    let refused = json!({ "error": "no-access" });
    answer(&fake, "GET", "/cli/v1/personas", 403, refused.clone());
    answer(&fake, "GET", "/cli/v1/workflows", 403, refused.clone());
    fake.route("POST", START, 403, vec![], refused.to_string());
    for (args, says) in [
        (&["journeys", "personas"][..], "You can't see acme/storefront's personas with this sign-in."),
        (&["journeys", "saved"][..], "You can't see acme/storefront's saved journeys with this sign-in."),
        (&["journeys", "add a todo", "--url", "https://shop.example"][..], "You can't start journeys in acme/storefront."),
    ] {
        let out = impeccable(&env, &[args, &["--repo", "acme/storefront", "--json"]].concat()).output().unwrap();
        let line = String::from_utf8_lossy(&out.stderr).to_string();
        assert_eq!(stdout_json(&out)["error"], "no-access", "{args:?}");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(line.contains(says), "{args:?}: {line}");
        assert_eq!(line.contains("--repo owner/name"), args[1] != "add a todo", "{args:?}: {line}");
    }
}

#[test]
fn a_refusal_that_says_why_names_that_case_for_a_list_and_a_start_alike() {
    // Catches: the service's `why` on `no-access` ignored, so a repository that moved, or whose owner is none of the
    // person's workspaces, reads as access to ask for or leaves `--json` without the `why`; and a `why` of the
    // repository's own access losing each command's own line.
    let (fake, env) = signed_in("journeys-no-access-why");
    let commands: [&[&str]; 3] = [&["journeys", "personas"], &["journeys", "saved"], &["journeys", "add a todo", "--url", "https://shop.example"]];
    for (why, own_line, says) in [
        ("no-workspace", true, ["None of your Impeccable workspaces is acme, so journeys can't reach acme/storefront."; 3]),
        ("moved", true, ["acme/storefront has moved or been renamed on GitHub. Name it as it is now with --repo owner/name."; 3]),
        ("no-read", false, ["You can't see acme/storefront's personas", "You can't see acme/storefront's saved journeys", "You can't start journeys in acme/storefront."]),
        ("no-push", false, ["You can't see acme/storefront's personas", "You can't see acme/storefront's saved journeys", "You can't start journeys in acme/storefront."]),
    ] {
        let refused = json!({ "error": "no-access", "why": why });
        answer(&fake, "GET", "/cli/v1/personas", 403, refused.clone());
        answer(&fake, "GET", "/cli/v1/workflows", 403, refused.clone());
        answer(&fake, "POST", START, 403, refused);
        for (args, says) in commands.iter().zip(says) {
            let out = impeccable(&env, &[*args, &["--repo", "acme/storefront", "--json"]].concat()).output().unwrap();
            let line = String::from_utf8_lossy(&out.stderr).to_string();
            let printed = if own_line { json!({ "error": "no-access", "why": why }) } else { json!({ "error": "no-access" }) };
            assert_eq!((stdout_json(&out), out.status.code()), (printed, Some(2)), "{why} {args:?}");
            assert!(line.contains(says), "{why} {args:?}: {line}");
        }
    }
}

#[test]
fn a_refused_pull_request_start_names_the_pull_request_and_each_code_has_its_own_line() {
    // Catches: `--pr` refused as bad-url printing a blank where the address goes, and a code the service sends today
    // (an untrusted preview, credits, seats, plan) read as one this version doesn't know and told to update.
    let (fake, env) = signed_in("journeys-pr-refused");
    let refused = |body: Value| {
        answer(&fake, "POST", START, 409, body);
        let out = impeccable(&env, &["journeys", "add a todo", "--pr", "12732", "--repo", "acme/storefront", "--no-wait-preview", "--json"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
        (stdout_json(&out)["error"].clone(), String::from_utf8_lossy(&out.stderr).trim().to_string())
    };
    let (_, unknown) = refused(json!({ "error": "a-new-code" }));
    for (code, names_pr) in [
        ("bad-url", true),
        ("needs-plan", true),
        ("no-preview", true),
        ("not-team", false),
        ("errands-full", false),
        ("screen-reader", false),
        ("spent", false),
        ("no-credits", false),
        ("wallet-frozen", false),
        ("seat-held", false),
        ("seats-full", false),
    ] {
        let (error, line) = refused(json!({ "error": code }));
        assert_eq!(error, code);
        assert_ne!(line, unknown, "{code}");
        assert!(!line.is_empty() && !line.contains("  "), "{code}: {line}");
        assert_eq!(line.contains("#12732"), names_pr, "{code}: {line}");
        assert!(!line.contains("Pro") && !line.contains("pricing"), "{code}: {line}");
    }
}

#[test]
fn a_refused_plan_says_which_case_it_was() {
    // Catches: a refused --plan listing every reason it might have been when the service said which one, and a service
    // from before `why` (or a `why` this version doesn't know) losing the code's own line.
    let (fake, env) = signed_in("journeys-why");
    let refused = |body: Value| {
        answer(&fake, "POST", START, 409, body);
        let args = ["journeys", "buy the grey jacket", "--url", "https://shop.example/", "--repo", "acme/storefront", "--json", "--plan", "plan-1"];
        let out = impeccable(&env, &args).output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        (stdout_json(&out), String::from_utf8_lossy(&out.stderr).trim().to_string())
    };
    let (json, plain) = refused(json!({ "error": "bad-plan" }));
    assert_eq!(json, json!({ "error": "bad-plan" }));
    assert!(plain.contains("without --plan"), "{plain}");
    for (why, says) in [("expired", "more than 30 minutes old"), ("other-journey", "made for another goal"), ("used", "started a journey already")] {
        let (json, line) = refused(json!({ "error": "bad-plan", "why": why }));
        assert_eq!(json, json!({ "error": "bad-plan", "why": why }));
        assert!(line.contains(says) && line.contains("without --plan"), "{why}: {line}");
        assert_ne!(line, plain, "{why}");
    }
    assert_eq!(refused(json!({ "error": "bad-plan", "why": "a-new-why" })), (json!({ "error": "bad-plan" }), plain));
}

#[test]
fn nothing_is_asked_of_the_service_signed_out_or_on_bad_usage() {
    // Catches: a signed-out run (an agent's) opening a sign-in or exiting like a refusal, and a malformed command reaching the service.
    let fake = Fake::start();
    let env = fake.env("journeys-signed-out");
    let out = impeccable(&env, &["journeys", "status", "j1", "--json"]).output().unwrap();
    assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(4), &json!("not-signed-in")));
    for args in [
        &["journeys", "add a todo", "--json"][..],
        &["journeys", "add a todo", "--url", "localhost:5173", "--json"],
        &["journeys", "add a todo", "--url", "http://localhost:5173", "--pr", "3", "--json"],
        &["journeys", "status", "../j1", "--json"],
        &["journeys", "add a todo", "--url", "http://localhost:5173", "--no-such-option", "--json"],
    ] {
        let out = impeccable(&env, args).output().unwrap();
        assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!("bad-usage")), "{args:?}");
    }
    assert_eq!(fake.record.lock().unwrap().hits.keys().filter(|p| p.starts_with("/cli/")).count(), 0);
}

#[test]
fn a_journey_names_the_persona_who_took_it_and_ends_in_the_webs_words() {
    // Catches: a start without --as saying "one of the app's personas" when the service named who it picked, a
    // result that never says who walked, and an ending in words other than the web's (Got through, With friction, Got partway).
    let (fake, env) = signed_in("journeys-persona");
    let mira = json!({ "slug": "mira", "name": "Mira", "role": "Returning shopper" });
    let page = format!("{}/app/acme/journeys/j1", fake.url);
    answer(&fake, "POST", START, 200, json!({ "id": "j1", "state": "queued", "device": "mobile", "page": page, "persona": mira }));
    let outcome = json!({
        "finished": true, "steps": 1, "ms": 48000, "replayUrl": null, "doneWhen": [],
        "issues": [{ "step": 1, "page": "/todos", "what": "The Add button does nothing" }],
    });
    let mut done = status("done", outcome);
    done["persona"] = mira;
    answer(&fake, "GET", ONE, 200, done);
    let out = impeccable(&env, &["journeys", "add a todo", "--url", "http://localhost:5173/todos", "--repo", "acme/storefront", "--cloud"])
        .output()
        .unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stderr), String::from_utf8_lossy(&out.stdout));
    assert_eq!(out.status.code(), Some(0), "{said}");
    assert!(said.contains("Mira (Returning shopper) is taking"), "{said}");
    assert!(said.contains("Mira got through with friction"), "{said}");
}

#[test]
fn personas_and_saved_journeys_are_listed_in_journey_words() {
    // Catches: no way to see who can take a journey, a list without each persona's role, and the old walk, cast and
    // workflow words reaching the person.
    let (fake, env) = signed_in("journeys-lists");
    answer(&fake, "GET", "/cli/v1/personas", 200, json!({ "personas": [
        { "slug": "mira", "name": "Mira", "role": "Returning shopper" },
        { "slug": "dana", "name": "Dana", "role": "First-time buyer", "device": "mobile" },
        { "slug": "sam", "name": "Sam", "role": null },
    ] }));
    let out = impeccable(&env, &["journeys", "personas", "--repo", "acme/storefront"]).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).to_string();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(said.contains("Mira, Returning shopper") && said.contains("Dana, First-time buyer"), "{said}");
    // A persona whose card has no role is still listed, by name.
    assert!(said.contains("Sam") && !said.contains("Sam,"), "{said}");
    // A cast that couldn't be read is never shown as no personas.
    answer(&fake, "GET", "/cli/v1/personas", 503, json!({ "error": "not-started" }));
    let out = impeccable(&env, &["journeys", "personas", "--repo", "acme/storefront"]).output().unwrap();
    let said_503 = format!("{}{}", String::from_utf8_lossy(&out.stderr), String::from_utf8_lossy(&out.stdout));
    assert!(said_503.contains("still reading main's personas. Try again in a minute."), "{said_503}");
    assert_eq!(out.status.code(), Some(2));
    answer(&fake, "GET", "/cli/v1/workflows", 200, json!({ "errands": [] }));
    let out = impeccable(&env, &["journeys", "saved", "--repo", "acme/storefront"]).output().unwrap();
    let listed = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(listed.contains("No saved journeys"), "{listed}");
    let help = impeccable(&env, &["journeys", "--help"]).output().unwrap();
    let words = format!("{said}{listed}{}", String::from_utf8_lossy(&help.stdout)).to_lowercase();
    for old in ["workflow", "cast", "walk"] {
        assert!(!words.contains(old), "{old} in: {words}");
    }
}

#[test]
fn outside_a_repository_personas_and_journeys_are_the_persons_own() {
    // Catches: a folder with no repository refused outright though the service runs it in the person's own space, a
    // repository or app sent (empty or "main") where leaving both out is what picks that space, a start the own space
    // can't take sent anyway, and a Team-only person told journeys are off with no word of --repo.
    let (fake, env) = signed_in("journeys-own-space");
    answer(&fake, "GET", "/cli/v1/personas", 200, json!({ "personas": [{ "slug": "ruth", "name": "Ruth", "role": "Night-shift nurse" }] }));
    let out = impeccable(&env, &["journeys", "personas"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Ruth, Night-shift nurse"));
    assert_eq!(fake.record.lock().unwrap().routed.last(), Some(&("/cli/v1/personas".to_string(), String::new())));

    started(&fake);
    answer(&fake, "GET", ONE, 200, status("done", json!({ "finished": true, "steps": 1, "ms": 1000, "replayUrl": null, "doneWhen": [], "issues": [] })));
    let out = impeccable(&env, &["journeys", "add a todo", "--url", "http://localhost:5173/todos", "--json"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    let sent = fake.record.lock().unwrap().bodies.last().unwrap().1.clone();
    assert_eq!((sent.get("repo"), sent.get("app"), &sent["url"]), (None, None, &json!("http://localhost:5173/todos")));

    // What only a repository holds: refused here, nothing asked of the service.
    let asked = fake.record.lock().unwrap().routed.len();
    for args in [
        &["journeys", "saved", "--json"][..],
        &["journeys", "personas", "--app", "web", "--json"],
        &["journeys", "add-a-todo", "--url", "http://localhost:5173", "--json"],
        &["journeys", "add a todo", "--pr", "3", "--json"],
        &["journeys", "add a todo", "--url", "http://localhost:5173", "--cloud", "--json"],
        &["journeys", "add a todo", "--url", "http://localhost:5173", "--save", "todo", "--json"],
    ] {
        let out = impeccable(&env, args).output().unwrap();
        assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!("bad-usage")), "{args:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("--repo owner/name"), "{args:?}");
    }
    assert_eq!(fake.record.lock().unwrap().routed.len(), asked);

    let run = || impeccable(&env, &["journeys", "add a todo", "--url", "http://localhost:5173"]).output().unwrap();
    answer(&fake, "POST", START, 403, json!({ "error": "not-pro", "message": "Your Team plan covers acme." }));
    let out = run();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(said.contains("your own space") && said.contains("--repo owner/name"), "{said}");
    // A service that can't reach the person's own space: say where journeys run, never that the CLI is out of date.
    answer(&fake, "POST", START, 400, json!({ "error": "bad-request" }));
    let out = run();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(2));
    assert!(said.contains("checkout of your GitHub repository") && !said.contains("out of date"), "{said}");
}

#[test]
fn an_app_left_out_is_the_repositorys_only_one_and_several_are_named() {
    // Catches: "has no app called main" for a repository whose one app has another key, and several apps refused
    // with no way to learn their keys short of MCP.
    let (fake, env) = signed_in("journeys-apps");
    let no_app = |apps: Value| json!({ "error": "no-app", "apps": apps });
    fake.route("GET", "/cli/v1/personas?repo=acme%2Fstorefront&app=main", 404, vec![], no_app(json!([{ "key": "web", "name": "Web" }])).to_string());
    fake.route("GET", "/cli/v1/personas?repo=acme%2Fstorefront&app=web", 200, vec![], json!({ "personas": [{ "slug": "dana", "name": "Dana", "role": null }] }).to_string());
    let out = impeccable(&env, &["journeys", "personas", "--repo", "acme/storefront"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Dana"));
    // Named with --app, the key is the person's: never swapped for another.
    let out = impeccable(&env, &["journeys", "personas", "--repo", "acme/storefront", "--app", "main", "--json"]).output().unwrap();
    assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!("no-app")));

    let apps = json!([{ "key": "web", "name": "Web" }, { "key": "docs", "name": "Docs" }]);
    answer(&fake, "POST", START, 404, no_app(apps));
    let starts = fake.hits(START);
    let out = impeccable(&env, &["journeys", "add a todo", "--url", "http://localhost:5173", "--repo", "acme/storefront", "--device", "phone,tablet"]).output().unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(2));
    assert!(said.contains("Its apps are web, docs") && said.contains("--app <key>"), "{said}");
    assert_eq!(fake.hits(START), starts + 1);
}

#[test]
fn a_cancelled_or_failed_journey_still_names_who_took_it() {
    // Catches (#1815 review): a failed or cancelled journey reporting "The journey" though the service named Mira, and a
    // cancelled one with no replay leaving no way to see how far it got.
    for (state, said) in [("cancelled", "Mira's journey on a phone was cancelled after 1 step."), ("failed", "Mira's journey on a phone stopped partway")] {
        let (fake, env) = signed_in(&format!("journeys-{state}"));
        started(&fake);
        let mut end = status(state, json!({ "finished": false, "steps": 1, "ms": 9000, "replayUrl": null, "doneWhen": [], "issues": [] }));
        end["persona"] = json!({ "slug": "mira", "name": "Mira", "role": null });
        if state == "failed" {
            end["error"] = json!("session-failed");
        }
        answer(&fake, "GET", ONE, 200, end);
        let out = impeccable(&env, &["journeys", "add a todo", "--url", "http://localhost:5173/todos", "--repo", "acme/storefront", "--cloud"])
            .output()
            .unwrap();
        let text = format!("{}{}", String::from_utf8_lossy(&out.stderr), String::from_utf8_lossy(&out.stdout));
        assert!(text.contains(said), "{state}: {text}");
        // Called off with no replay: the result still says where to see how far it got.
        let page = format!("{}/app/acme/journeys/j1", fake.url);
        let result = &text[text.find(said).unwrap()..];
        assert_eq!(result.contains(&page), state == "cancelled", "{state}: {result}");
    }
}

#[test]
fn the_personas_answer_is_printed_cleaned_and_bounded_when_there_is_one() {
    // Catches: a goal that asked a question ending without the persona's reply in plain output (only --json had it),
    // an escape sequence or line break in the reply reaching the terminal, and a huge reply flooding it.
    let (fake, env) = signed_in("journeys-answer");
    started(&fake);
    let long = "quote ".repeat(1000);
    let said = |reply: Option<&str>| {
        let mut outcome = json!({ "finished": true, "steps": 1, "ms": 16000, "replayUrl": null, "doneWhen": [], "issues": [] });
        if let Some(a) = reply {
            outcome["answer"] = json!(a);
        }
        let mut end = status("done", outcome);
        end["persona"] = json!({ "slug": "maya", "name": "Maya", "role": null });
        answer(&fake, "GET", ONE, 200, end);
        let watched = impeccable(&env, &["journeys", "who wrote the first quote?", "--url", "http://localhost:5173", "--repo", "acme/storefront"])
            .output()
            .unwrap();
        let status = impeccable(&env, &["journeys", "status", "j1"]).output().unwrap();
        [watched, status].map(|out| {
            assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8_lossy(&out.stdout).to_string()
        })
    };
    let without = said(None);
    for (answer, shown) in [
        (Some("It was written by Albert Einstein."), Some("It was written by Albert Einstein.")),
        (Some("Albert\x1b[2J\n\n Einstein\x07"), Some("Albert[2J Einstein")),
        (Some(long.as_str()), Some("quote quote")),
        (Some(""), None),
        (Some(" \n\t"), None),
    ] {
        for (out, plain) in said(answer).iter().zip(&without) {
            assert!(!out.contains('\x1b') && !out.contains('\x07'), "{answer:?}: {out}");
            match shown {
                // One line more than without an answer, carrying the answer within its 600-character bound,
                // with an ellipsis only when it was cut.
                Some(text) => {
                    let extra: Vec<&str> = out.lines().filter(|l| !plain.lines().any(|p| p == *l)).collect();
                    assert_eq!(extra.len(), 1, "{answer:?}: {out}");
                    let at = extra[0].find(text).unwrap_or_else(|| panic!("{answer:?}: {}", extra[0]));
                    let printed = &extra[0][at..];
                    assert!(printed.chars().count() <= 600, "{answer:?}: {printed}");
                    assert_eq!(printed.ends_with('…'), answer.unwrap().chars().count() > 600, "{answer:?}: {printed}");
                }
                None => assert_eq!(out, plain, "{answer:?}"),
            }
        }
    }
    // --json passes the service's answer on as it came.
    let out = impeccable(&env, &["journeys", "status", "j1", "--json"]).output().unwrap();
    assert_eq!(stdout_json(&out)["answer"], json!(" \n\t"));
}

/// An ended journey as the service answers it once the review is in: two steps with what Mira said, the review's
/// findings (the worse one second), the task, her recap, and a field this version has never heard of.
fn reviewed(fake: &Fake) -> Value {
    let page = format!("{}/app/acme/outings/j1", fake.url);
    json!({
        "id": "j1", "state": "done", "device": "desktop", "error": null, "page": page,
        "persona": { "slug": "mira", "name": "Mira", "role": "an office manager" },
        "steps": [
            { "n": 1, "did": "Opened /cart", "said": "Here is the cart." },
            { "n": 2, "did": "Clicked Pay", "said": "The total jumped to fifteen." },
        ],
        "outcome": {
            "finished": true, "steps": 2, "ms": 2000, "replayUrl": null, "doneWhen": [],
            "issues": [{ "step": 2, "page": "/cart", "what": "The total jumped" }],
        },
        "task": "Buy the blue mug",
        "findings": [
            { "severity": "P2", "title": "The Pay button is low on the page", "by": "Mira", "step": 2, "still": null },
            { "severity": "P1", "title": "Pay changes the total without saying why", "by": "Critique", "step": 2, "fix": "Show the shipping cost before Pay.", "still": null },
        ],
        "debrief": { "recap": "Bought it, but the total jumped.", "liked": ["Quick checkout"], "friction": [], "judged": null },
        "scores": { "success": { "value": 100, "parts": {} } },
    })
}

#[test]
fn a_journey_read_after_the_fact_leads_with_what_to_fix_and_the_rest_is_a_flag_away() {
    // Catches: `status` on an ended journey replaying every step before the result, the review's findings (worst first,
    // with their fix) not reaching the terminal, --steps not printing what the persona said, and --json dropping the
    // steps, the persona, the page or any field the service sends that this version doesn't know.
    let (fake, env) = signed_in("journeys-levels");
    answer(&fake, "GET", ONE, 200, reviewed(&fake));
    let run = |extra: &[&str]| {
        let out = impeccable(&env, &[&["journeys", "status", "j1"], extra].concat()).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
        out
    };
    let default = String::from_utf8_lossy(&run(&[]).stdout).to_string();
    let worst = default.find("Pay changes the total").unwrap_or_else(|| panic!("{default}"));
    let lesser = default.find("The Pay button is low").unwrap_or_else(|| panic!("{default}"));
    assert!(worst < lesser, "{default}");
    for shown in ["Buy the blue mug", "Show the shipping cost before Pay.", "P1", "j1"] {
        assert!(default.contains(shown), "{shown}: {default}");
    }
    for hidden in ["Opened /cart", "The total jumped to fifteen.", "Bought it, but"] {
        assert!(!default.contains(hidden), "{hidden}: {default}");
    }
    let steps = String::from_utf8_lossy(&run(&["--steps"]).stdout).to_string();
    for shown in ["Opened /cart", "The total jumped to fifteen.", "Bought it, but the total jumped.", "Quick checkout", "Pay changes the total"] {
        assert!(steps.contains(shown), "{shown}: {steps}");
    }
    // How it ended is the service's call (its verdict, else the outcome's issues), never the review's findings.
    let first = |findings: Value| {
        let mut v = reviewed(&fake);
        v["outcome"]["issues"] = json!([]);
        v["findings"] = findings;
        answer(&fake, "GET", ONE, 200, v);
        String::from_utf8_lossy(&run(&[]).stdout).lines().next().unwrap_or_default().to_string()
    };
    assert_eq!(first(reviewed(&fake)["findings"].clone()), first(json!([])));
    // Its replay is watched from the page it gave at the start, the one link it keeps, never the replay's own address.
    let mut replayed = reviewed(&fake);
    replayed["outcome"]["replayUrl"] = json!(format!("{}/app/acme/runs/p42-1072c26b/personas/mira", fake.url));
    // --json says nothing twice: `page` opens the replay, and an issue a finding says is left to the finding.
    replayed["findings"][0]["title"] = json!("The total jumped after Pay");
    let unsaid = json!({ "step": 1, "page": "/cart", "what": "The cart has no picture" });
    replayed["outcome"]["issues"].as_array_mut().unwrap().push(unsaid.clone());
    answer(&fake, "GET", ONE, 200, replayed.clone());
    let watched = String::from_utf8_lossy(&run(&[]).stdout).to_string();
    assert!(watched.contains(&format!("Watch it again: {}/app/acme/outings/j1", fake.url)) && !watched.contains("/runs/"), "{watched}");
    let v = stdout_json(&run(&["--json"]));
    assert_eq!((v.get("replayUrl"), v["findings"].as_array().map(Vec::len)), (None, Some(2)));
    assert_eq!(v["issues"], json!([unsaid]));
    replayed["outcome"]["issues"].as_array_mut().unwrap().pop();
    answer(&fake, "GET", ONE, 200, replayed);
    assert_eq!(stdout_json(&run(&["--json"])).get("issues"), None);
    answer(&fake, "GET", ONE, 200, reviewed(&fake));
    let v = stdout_json(&run(&["--json"]));
    assert_eq!((&v["steps"], &v["transcript"][1]["said"]), (&json!(2), &json!("The total jumped to fifteen.")));
    assert_eq!((&v["persona"]["name"], &v["page"]), (&json!("Mira"), &json!(format!("{}/app/acme/outings/j1", fake.url))));
    assert_eq!((&v["findings"][1]["fix"], &v["task"], &v["scores"]["success"]["value"]), (&json!("Show the shipping cost before Pay."), &json!("Buy the blue mug"), &json!(100)));
}

#[test]
fn the_whole_replay_reads_from_the_terminal_with_steps_or_json() {
    // Catches: --steps or --json not asking for everything the replay shows, its pictures or map not printed, a
    // picture on another host printed as a link to open, and a score the replay doesn't have printed as a number.
    let (fake, env) = signed_in("journeys-whole");
    answer(&fake, "GET", ONE, 200, reviewed(&fake));
    let mut whole = reviewed(&fake);
    let still = |n: u32| format!("{}/app/acme/outings/j1/stills/{n}.webp", fake.url);
    whole["steps"][0]["still"] = json!(still(1));
    whole["steps"][1]["still"] = json!(still(2));
    whole["steps"][1]["afterStill"] = json!(still(3));
    whole["findings"][1]["detail"] = json!("Shipping is added only after Pay is pressed.");
    whole["findings"][1]["still"] = json!("https://elsewhere.example/still.webp");
    whole["scores"]["delight"] = json!({ "value": null, "parts": {} });
    whole["map"] = json!({
        "screens": [{ "n": 1, "name": "Cart", "page": "/cart", "steps": [1, 2], "visits": 1 }, { "n": 2, "name": "Receipt", "page": "/done", "steps": [], "visits": 0 }],
        "moves": [{ "from": 1, "to": 2, "steps": [2], "back": false, "label": "Pay" }],
        "findings": [],
    });
    answer(&fake, "GET", "/cli/v1/journeys/j1?detail=1", 200, whole);
    let run = |extra: &[&str]| {
        let out = impeccable(&env, &[&["journeys", "status", "j1"], extra].concat()).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
        out
    };
    let steps = String::from_utf8_lossy(&run(&["--steps"]).stdout).to_string();
    for shown in [still(1), still(3), "Shipping is added only after Pay is pressed.".into(), "Receipt".into(), "success 100".into()] {
        assert!(steps.contains(&shown), "{shown}: {steps}");
    }
    for hidden in ["elsewhere.example", "delight"] {
        assert!(!steps.contains(hidden), "{hidden}: {steps}");
    }
    // The default read stays short: no pictures, so no read of everything.
    assert!(!String::from_utf8_lossy(&run(&[]).stdout).contains("stills/"));
    let v = stdout_json(&run(&["--json"]));
    assert_eq!((&v["transcript"][1]["afterStill"], &v["map"]["moves"][0]["label"]), (&json!(still(3)), &json!("Pay")));
}

#[test]
fn steps_print_what_json_has_and_a_score_without_a_total_keeps_its_parts() {
    // Catches: --steps leaving out what --json and chat's journey.status carry (each step's thought and mood, the
    // researcher's read, the one change asked for, what stood out, the questions checked), and a score whose total is
    // null dropped though its parts are there.
    let (fake, env) = signed_in("journeys-parity");
    let mut whole = reviewed(&fake);
    whole["steps"][1]["thought"] = json!("Why did it go up?");
    whole["steps"][1]["mood"] = json!("confused");
    whole["steps"][0]["lookedFor"] = json!("Basket");
    whole["steps"][0]["matched"] = Value::Null;
    whole["steps"][1]["title"] = json!("Pay | Shop");
    whole["steps"][1]["lookedFor"] = json!("Pay");
    whole["steps"][1]["matched"] = json!("Pay later");
    whole["steps"][1]["heard"] = json!({ "lines": ["heading 1, Pay", "button, unlabelled"] });
    whole["comments"] = json!([{ "n": 1, "by": "Sam", "guest": true, "text": "Why is Pay grey?", "step": 2, "replies": [{ "by": "Ada", "guest": false, "text": "Fixed today" }] }]);
    whole["more"]["comments"] = json!(4);
    whole["notesMore"] = json!(3);
    whole["notes"] = json!([{ "kind": "comment", "by": "Ada", "guest": false, "text": "Check the cart", "step": null, "resolved": true }, { "kind": "sticky", "by": "Lin", "guest": false, "text": "No receipt here", "step": 2, "reached": true }]);
    whole["debrief"]["judged"] = json!("Researcher’s read: Bought it, with a surprise at Pay.");
    whole["moments"] = json!({ "items": [{ "step": 2, "title": "The total changed at Pay" }], "wouldMove": "Show shipping in the cart.", "worked": ["Quick checkout"] });
    whole["outcome"]["questions"] = json!([{ "text": "Can I see the full price before paying?", "answered": false }]);
    whole["scores"]["success"] = json!({ "value": null, "parts": { "achievable": 50, "direct": null } });
    answer(&fake, "GET", ONE, 200, whole.clone());
    answer(&fake, "GET", "/cli/v1/journeys/j1?detail=1", 200, whole);
    let run = |extra: &[&str]| {
        let out = impeccable(&env, &[&["journeys", "status", "j1"], extra].concat()).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    let steps = run(&["--steps"]);
    for shown in ["Thought: Why did it go up?", "Mood: confused", "Researcher’s read: Bought it", "One change Mira asked for: Show shipping in the cart.", "step 2  The total changed at Pay", "✗ Can I see the full price before paying?", "success (achievable 50)", "Looked for: “Basket”, found nothing", "Page title: Pay | Shop", "Looked for: “Pay”, found “Pay later”", "Screen reader: heading 1, Pay · button, unlabelled", "Sam (guest) at step 2: “Why is Pay grey?”", "Ada: “Fixed today”", "Ada, resolved: “Check the cart”", "Lin on the page reached by step 2: “No receipt here”", "and 7 more"] {
        assert!(steps.contains(shown), "{shown}: {steps}");
    }
    assert_eq!(steps.matches("Quick checkout").count(), 1, "{steps}");
    let default = run(&[]);
    assert!(default.contains("Scores: success (achievable 50)") && !default.contains("direct") && !default.contains("Thought:"), "{default}");
}

#[test]
fn a_risky_plan_starts_only_once_it_is_said_yes_to() {
    // Catches: a script left hanging on a plan, a risky plan started with nobody's yes, the service's signed plan id
    // read as an answer this version can't understand, the plan's id not reaching the rerun that starts it, a plan the service sends back read as a start, and a yes given with --plan asked again of
    // the person's Loop.
    let (fake, env) = signed_in("journeys-plan");
    let run = |extra: &[&str]| {
        impeccable(&env, &[&["journeys", "buy a mug", "--url", "https://shop.example", "--repo", "acme/storefront"][..], extra].concat())
            .output()
            .unwrap()
    };
    let steps = json!([{ "text": "Open the shop", "risky": false }, { "text": "Pay for the mug", "risky": true, "kind": "pay" }]);
    let plan = signed_plan_id(&steps);
    assert!(plan.len() > 128 && plan.contains('.') && plan.contains('-') && plan.contains('_'), "{plan}");
    let held = json!({ "state": "needs_confirm", "plan": { "id": plan, "steps": steps, "risky": true } });
    answer(&fake, "POST", START, 200, held.clone());
    let posts = fake.hits(START);
    let out = run(&["--json"]);
    assert_eq!(out.status.code(), Some(3));
    let v = stdout_json(&out);
    assert_eq!((&v["state"], &v["plan"]["id"]), (&json!("needs_confirm"), &json!(plan)));
    let said = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(said.contains("Pay for the mug") && said.contains(&format!("--plan {plan}")), "{said}");
    // Asked once, nothing started, nothing read or called off.
    assert_eq!((fake.hits(START), fake.hits(ONE)), (posts + 1, 0));
    // The time the id still works, from the service's `plan.until`, when it sends one; 30 minutes when it sends none.
    assert!(said.contains("within 30 minutes."), "{said}");
    let mut until = held.clone();
    until["plan"]["until"] = json!(impeccable_context::util::iso_from_ms(impeccable_context::util::now_ms() + 12.0 * 60_000.0));
    answer(&fake, "POST", START, 200, until);
    let said = String::from_utf8_lossy(&run(&["--json"]).stderr).to_string();
    assert!(said.contains("within about 12 minutes."), "{said}");
    answer(&fake, "POST", START, 200, held.clone());
    // A plan sent back to a run that gave one is one the service wouldn't take.
    let out = run(&["--plan", &plan, "--json"]);
    assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!("bad-plan")));
    // An id no plan was printed with is refused here, before the service hears of it.
    let out = run(&["--plan", "plan 7; ls", "--json"]);
    assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!("bad-usage")));
    assert_eq!(fake.hits(START), posts + 3);
    // A plan starts one journey: several devices would hand the next one a plan already used.
    let out = run(&["--plan", &plan, "--device", "phone,tablet", "--json"]);
    assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!("bad-usage")));
    answer(&fake, "POST", START, 409, json!({ "error": "bad-plan" }));
    let out = run(&["--plan", &plan, "--json"]);
    assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!("bad-plan")));

    // The rerun with its id starts it; held on the person's Loop meanwhile, the yes it carries is sent for it.
    let page = format!("{}/app/acme/journeys/j1", fake.url);
    const ANSWER: &str = "/cli/v1/journeys/j1/answer";
    answer(&fake, "POST", ANSWER, 200, json!({ "id": "j1", "state": "queued", "answered": { "kind": "plan", "value": "yes" } }));
    for (loop_open, yes) in [(false, 0), (true, 1)] {
        let mut v = json!({ "id": "j1", "state": "queued", "device": "desktop", "page": page, "plan": { "steps": steps } });
        if loop_open {
            v["needs"] = json!({ "kind": "plan", "plan": steps, "since": "2026-12-15T10:00:00.000Z" });
        }
        answer(&fake, "POST", START, 200, v);
        let answers = fake.hits(ANSWER);
        let out = run(&["--plan", &plan, "--detach", "--json"]);
        assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
        let sent = fake.record.lock().unwrap().bodies.iter().rev().find(|(p, _)| p == START).cloned().unwrap().1;
        assert_eq!(sent["plan"], json!(plan));
        assert_eq!(fake.hits(ANSWER), answers + yes, "loop open: {loop_open}");
    }
    // A safe plan is shown and started at once.
    answer(&fake, "POST", START, 200, json!({ "id": "j1", "state": "queued", "device": "desktop", "page": page, "plan": { "steps": [{ "text": "Open the shop", "risky": false }] } }));
    let out = run(&["--detach"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Open the shop"));
}

/// At a terminal (macOS `script` gives it one), a risky plan with the service's signed id is shown and asked about;
/// a no starts nothing.
#[cfg(target_os = "macos")]
#[test]
fn at_a_terminal_a_risky_plan_is_asked_about() {
    use std::io::{Read, Write};
    let (fake, env) = signed_in("journeys-plan-terminal");
    let steps = json!([{ "text": "Open the shop", "risky": false }, { "text": "Pay for the mug", "risky": true, "kind": "pay" }]);
    let held = json!({ "state": "needs_confirm", "plan": { "id": signed_plan_id(&steps), "steps": steps, "risky": true } });
    answer(&fake, "POST", START, 200, held);
    let posts = fake.hits(START);
    let bin = env!("CARGO_BIN_EXE_impeccable");
    let args = ["-q", "/dev/null", bin, "journeys", "buy a mug", "--url", "https://shop.example", "--repo", "acme/storefront"];
    // The same environment a run here gets, under `script`.
    let run = impeccable(&env, &[]);
    let mut child = Command::new("/usr/bin/script")
        .args(args)
        .env_clear()
        .envs(run.get_envs().filter_map(|(k, v)| Some((k, v?))))
        .current_dir(&env["HOME"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A lost answer must fail the test, not hang it: end this exact child after 30 s.
    let pid = child.id().to_string();
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = done.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(30));
        if !flag.load(std::sync::atomic::Ordering::SeqCst) {
            let _ = Command::new("/bin/kill").args(["-9", &pid]).status();
        }
    });
    // Typed once the question is on screen: a reply typed earlier is dropped.
    let (mut stdout, mut stdin) = (child.stdout.take().unwrap(), child.stdin.take());
    let (mut seen, mut buf) = (Vec::new(), [0u8; 4096]);
    loop {
        let n = stdout.read(&mut buf).unwrap_or(0);
        if n == 0 {
            break;
        }
        seen.extend_from_slice(&buf[..n]);
        if String::from_utf8_lossy(&seen).contains("Start it? [y/n]") {
            if let Some(mut s) = stdin.take() {
                s.write_all(b"n\n").unwrap();
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
    }
    drop(stdin);
    child.wait().unwrap();
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    let said = String::from_utf8_lossy(&seen);
    assert!(said.contains("Pay for the mug") && said.contains("Start it? [y/n]") && said.contains("OK, nothing ran."), "{said}");
    assert!(!said.contains("out of date"), "{said}");
    assert_eq!(fake.hits(START), posts + 1);
}

#[test]
fn an_answer_from_todays_service_still_reads_whole() {
    // Catches: a check the verdict never judged (`met: null`) refusing the whole status as outdated, the reason a
    // journey stopped counted as one of its issues, and a journey stopped by the page or the tab blamed on Impeccable.
    let (fake, env) = signed_in("journeys-old-shape");
    let outcome = json!({
        "finished": false, "steps": 3, "ms": 9000, "replayUrl": null,
        "doneWhen": [{ "text": "A mug is in the cart", "met": null }],
        "issues": [
            { "step": 3, "page": "/signup", "what": "Left: It wanted an account first." },
            { "step": 2, "page": "/cart", "what": "The total jumped" },
        ],
    });
    answer(&fake, "GET", ONE, 200, status("done", outcome.clone()));
    let out = impeccable(&env, &["journeys", "status", "j1"]).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).to_string();
    assert_eq!(out.status.code(), Some(1), "{said}{}", String::from_utf8_lossy(&out.stderr));
    for shown in ["A mug is in the cart", "It wanted an account first.", "The total jumped", "1 issue"] {
        assert!(said.contains(shown), "{shown}: {said}");
    }
    let line = |error: &str| {
        let mut failed = status("failed", outcome.clone());
        failed["error"] = json!(error);
        answer(&fake, "GET", ONE, 200, failed);
        let out = impeccable(&env, &["journeys", "status", "j1"]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).lines().nth(1).unwrap_or_default().to_string()
    };
    let unknown = line("a-new-failure");
    for error in ["left-site", "tab-closed", "browser-gone"] {
        assert_ne!(line(error), unknown, "{error}");
    }
    // Chrome dropped it: it reads as an error, never "No issues." over pages nobody finished looking at.
    let mut dropped = status("failed", json!({ "finished": false, "steps": 3, "ms": 9000, "replayUrl": null, "doneWhen": [], "issues": [] }));
    dropped["error"] = json!("walk-paused");
    answer(&fake, "GET", ONE, 200, dropped);
    let out = impeccable(&env, &["journeys", "status", "j1"]).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(said.starts_with('✗') && !said.contains("No issues."), "{said}");
}

#[test]
fn a_journey_that_never_began_says_it_didnt_start_and_a_dead_site_reads_the_same_everywhere() {
    // Catches: a journey Chrome never took, or whose first page didn't load, reported as "stopped partway: 0 steps",
    // and `journeys list` calling a site that didn't load "Stopped partway".
    let (fake, env) = signed_in("journeys-never-began");
    let run = |args: &[&str]| impeccable(&env, args).output().unwrap();
    for (error, started_at) in [("no-browser", Value::Null), ("unreachable", json!("2026-12-14T10:02:11.000Z"))] {
        let mut v = status("failed", Value::Null);
        (v["error"], v["startedAt"], v["steps"]) = (json!(error), started_at, json!([]));
        answer(&fake, "GET", ONE, 200, v);
        let said = String::from_utf8_lossy(&run(&["journeys", "status", "j1"]).stdout).to_string();
        assert!(said.contains("didn't start") && !said.contains("stopped partway"), "{error}: {said}");
    }
    let row = |id: &str, error: &str, started_at: Value| {
        json!({ "id": id, "persona": "Mira", "task": "Buy the blue mug", "state": "failed", "verdict": null, "error": error, "startedAt": started_at })
    };
    let started_at = json!("2026-12-14T10:02:11.000Z");
    let rows = [row("j1", "unreachable", started_at.clone()), row("j2", "no-browser", Value::Null), row("j3", "session-failed", started_at)];
    answer(&fake, "GET", START, 200, json!({ "journeys": rows, "more": 0 }));
    let listed = String::from_utf8_lossy(&run(&["journeys", "list"]).stdout).to_string();
    let word = |id: &str| listed.lines().find(|l| l.contains(id)).unwrap_or_default().rsplit(" · ").next().unwrap_or_default().to_string();
    assert_eq!([word("j1"), word("j2"), word("j3")], ["Site didn't load", "Didn't start", "Stopped partway"], "{listed}");
}

#[test]
fn a_past_journey_is_found_by_the_list_or_by_any_of_its_links() {
    // Catches: no way back to a journey whose id was never printed, a page link refused though it carries the id, a
    // replay or share link not asked about, and a service without these routes read as journeys being off or as an
    // old CLI.
    let (fake, env) = signed_in("journeys-find");
    let run = |args: &[&str]| impeccable(&env, args).output().unwrap();
    // Today's service: no list, and `lookup` read as a journey's id.
    fake.route("GET", START, 404, vec![], "");
    answer(&fake, "GET", "/cli/v1/journeys/lookup", 404, json!({ "error": "no-outing" }));
    for args in [&["journeys", "list", "--json"][..], &["journeys", "status", "https://app.example/app/acme/runs/r1/personas/mira", "--json"]] {
        let out = run(args);
        assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!("not-built")), "{args:?}");
        assert!(!String::from_utf8_lossy(&out.stderr).contains("Update"), "{args:?}");
    }
    let listed = json!({ "journeys": [{ "id": "j1", "persona": "Mira", "task": "Buy the blue mug", "state": "done",
        "verdict": { "outcome": "partway", "words": "Got partway" }, "ending": { "outcome": "said-no", "words": "You said No" },
        "issueCount": 3, "reviewIncomplete": true, "startedAt": "2026-12-14T10:02:11.000Z" }], "more": 0 });
    answer(&fake, "GET", START, 200, listed.clone());
    let out = run(&["journeys", "list"]);
    let said = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(said.contains("j1") && said.contains("Buy the blue mug") && said.contains("Mira"), "{said}");
    // How it ended is the service's `ending` when it sends one, over its verdict.
    assert!(said.contains("You said No") && !said.contains("Got partway"), "{said}");
    // Its issues by the service's one count, the same the status and the extension's History say, and that its review
    // didn't finish where the service says so.
    assert!(said.contains("3 issues · review didn't finish"), "{said}");
    assert_eq!(stdout_json(&run(&["journeys", "list", "--json"])), listed);
    // With the list there, the same answer is a journey that isn't the person's.
    let out = run(&["journeys", "status", "https://app.example/app/acme/runs/r1/personas/mira", "--json"]);
    assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!("no-outing")));

    answer(&fake, "GET", ONE, 200, reviewed(&fake));
    let out = run(&["journeys", "status", &format!("{}/app/acme/outings/j1", fake.url), "--json"]);
    assert_eq!((out.status.code(), &stdout_json(&out)["id"]), (Some(0), &json!("j1")));
    assert_eq!(fake.hits("/cli/v1/journeys/lookup"), 2);
    answer(&fake, "GET", "/cli/v1/journeys/lookup", 200, json!({ "id": "j1" }));
    let out = run(&["journeys", "status", "https://app.example/app/acme/runs/r1/personas/mira", "--json"]);
    assert_eq!((out.status.code(), &stdout_json(&out)["id"]), (Some(0), &json!("j1")));
    let shared = json!({ "persona": "Mira", "task": "Buy the blue mug", "findings": [], "steps": [], "replay": "https://app.example/s/abc" });
    answer(&fake, "GET", "/cli/v1/journeys/lookup", 200, json!({ "shared": shared }));
    let out = run(&["journeys", "status", "https://app.example/s/abc", "--json"]);
    assert_eq!((out.status.code(), stdout_json(&out)), (Some(0), json!({ "shared": shared })));

    // Catches: a shared journey printed by a second, smaller formatter that dropped its scores and answer and listed
    // its issues differently from the person's own journey.
    let own = reviewed(&fake);
    let shared = json!({ "persona": "Mira", "ended": "Mira got through, with friction.", "task": own["task"], "answer": "The blue one",
        "scores": own["scores"], "findings": own["findings"], "steps": own["steps"], "replay": "https://app.example/s/abc" });
    answer(&fake, "GET", "/cli/v1/journeys/lookup", 200, json!({ "shared": shared }));
    let said = String::from_utf8_lossy(&run(&["journeys", "status", "https://app.example/s/abc"]).stdout).to_string();
    for shown in ["Buy the blue mug", "success 100", "The blue one"] {
        assert!(said.contains(shown), "{shown}: {said}");
    }
    answer(&fake, "GET", ONE, 200, own);
    let mine = String::from_utf8_lossy(&run(&["journeys", "status", "j1"]).stdout).to_string();
    let issues = |text: &str| -> Vec<String> {
        // The block's count line, then its rows: led by the worst finding's title.
        let from = text.lines().position(|l| l.contains("Pay changes the total")).unwrap_or_else(|| panic!("{text}"));
        text.lines().skip(from - 1).take(4).map(str::to_string).collect()
    };
    assert_eq!(issues(&said), issues(&mine));
}

#[test]
fn a_single_read_that_goes_unanswered_is_tried_once_more() {
    // Catches: `journeys status <id>` with no --wait giving up on one slow or failed read, which told a script the
    // journey couldn't be read (exit 2) about one time in twenty.
    let (fake, env) = signed_in("journeys-retry");
    answer(&fake, "GET", ONE, 500, json!({}));
    let gate = fake.hold(ONE);
    let child = impeccable(&env, &["journeys", "status", "j1", "--json"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    fake.wait_for_hits(ONE, 1);
    answer(&fake, "GET", ONE, 200, reviewed(&fake));
    gate.open();
    let out = child.wait_with_output().unwrap();
    assert_eq!((out.status.code(), &stdout_json(&out)["state"]), (Some(0), &json!("done")), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(fake.hits(ONE), 2);
}

#[cfg(unix)]
#[test]
fn nothing_is_opened_when_nobody_is_at_the_terminal() {
    // Catches: a journey run from a script, an agent or CI (stdout a pipe) opening a browser on that machine and then
    // waiting in silence, with no link to the journey's page to open by hand.
    use std::os::unix::fs::PermissionsExt;
    let (fake, env) = signed_in("journeys-no-open");
    started(&fake);
    answer(&fake, "GET", ONE, 200, reviewed(&fake));
    // An opener that always starts, so a run that tried to open the page would say it did.
    let bin = std::path::Path::new(&env["HOME"]).join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for name in ["open", "xdg-open"] {
        let script = bin.join(name);
        std::fs::write(&script, "#!/bin/sh
exit 0
").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let run = |switched_off: bool| {
        let mut cmd = impeccable(&env, &["journeys", "add a todo", "--url", "http://localhost:5173/todos", "--repo", "acme/storefront"]);
        cmd.env("PATH", &path);
        if !switched_off {
            cmd.env_remove("IMPECCABLE_NO_BROWSER");
        }
        let out = cmd.output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    let piped = run(false);
    assert_eq!(piped, run(true));
    assert!(piped.contains(&format!("{}/app/acme/journeys/j1", fake.url)), "{piped}");
}

#[test]
fn a_journey_waiting_on_the_person_says_the_time_left_from_the_service() {
    // Catches: the time left missing from what the terminal prints, and a line made up when the service sends no
    // deadline (an older one).
    let (fake, env) = signed_in("journeys-time-left");
    let in_four_minutes = impeccable_context::util::iso_from_ms(impeccable_context::util::now_ms() + 240_000.0);
    for until in [Some(in_four_minutes), None] {
        let mut needs = json!({ "kind": "answer", "step": 2, "ask": "send", "question": "Send", "q": "q1", "since": "2026-12-14T11:31:00.000Z" });
        if let Some(until) = &until {
            needs["until"] = json!(until);
        }
        answer(&fake, "GET", ONE, 200, waiting(needs));
        let out = impeccable(&env, &["journeys", "status", "j1"]).output().unwrap();
        let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert_eq!(out.status.code(), Some(3), "{said}");
        assert_eq!(said.contains("About 4 minutes left to answer."), until.is_some(), "{said}");
        assert_eq!(said.contains("left to"), until.is_some(), "{said}");
    }
}

#[test]
fn a_journey_waiting_for_chrome_says_how_long_chrome_has_left_to_begin_it() {
    // Catches: no time left while the journey waits for Chrome, a deadline dropped from --json, and a line made up when
    // the service sends none (an older one).
    let (fake, env) = signed_in("journeys-chrome-left");
    let in_four_minutes = impeccable_context::util::iso_from_ms(impeccable_context::util::now_ms() + 240_000.0);
    for until in [Some(in_four_minutes), None] {
        let mut status = json!({ "id": "j1", "state": "waiting_for_browser", "device": "desktop", "error": null, "outcome": null, "steps": [],
            "chrome": { "connected": true, "seenAt": "2026-12-14T11:31:32.000Z", "grants": true } });
        if let Some(until) = &until {
            status["chromeUntil"] = json!(until);
        }
        answer(&fake, "GET", ONE, 200, status);
        let out = impeccable(&env, &["journeys", "status", "j1"]).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).to_string();
        assert_eq!(out.status.code(), Some(3), "{said}");
        assert_eq!(said.contains("About 4 minutes left for Chrome to begin it."), until.is_some(), "{said}");
        let json = stdout_json(&impeccable(&env, &["journeys", "status", "j1", "--json"]).output().unwrap());
        assert_eq!(json["chromeUntil"].as_str(), until.as_deref());
    }
}

/// A journey in Chrome that hasn't started, waiting on the person for `needs`, with Chrome's state.
fn waiting(needs: Value) -> Value {
    json!({
        "id": "j1", "state": "waiting_for_browser", "device": "desktop", "error": null, "outcome": null, "steps": [],
        "needs": needs, "chrome": { "connected": true, "seenAt": "2026-12-14T11:31:32.000Z", "grants": true },
    })
}

#[test]
fn what_a_journey_waits_on_is_answered_from_the_terminal() {
    // Catches: an answer sending the wrong body, a refusal read as a CLI to update, a service without the answer
    // route read as journeys being off, a start still sending a site's allow, and the person sent to press Start
    // in Chrome by a service whose Chrome starts the journey by itself.
    let (fake, env) = signed_in("journeys-waits");
    let run = |args: &[&str]| impeccable(&env, args).output().unwrap();
    const ANSWER: &str = "/cli/v1/journeys/j1/answer";
    answer(&fake, "POST", ANSWER, 200, json!({ "id": "j1", "state": "walking", "answered": { "kind": "answer", "value": "yes" } }));
    for word in ["yes", "no", "continue"] {
        let out = run(&["journeys", "answer", "j1", word, "--json"]);
        assert_eq!(out.status.code(), Some(0), "{word}");
        assert_eq!(fake.record.lock().unwrap().bodies.last().cloned(), Some((ANSWER.to_string(), json!({ "answer": word }))), "{word}");
    }
    for (status, code) in [(409, "nothing-needed"), (404, "no-outing"), (400, "bad-request"), (409, "answer-in-chrome"), (503, "not-started")] {
        answer(&fake, "POST", ANSWER, status, json!({ "error": code }));
        let out = run(&["journeys", "answer", "j1", "yes", "--json"]);
        assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!(code)));
        // An answer that couldn't be kept is about the answer, never the app's personas.
        let said = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(!said.contains("Update") && !said.contains("personas"), "{code}: {said}");
    }
    // An answer after the journey ended says it ended and why, as `ended`, never that it was answered already.
    answer(&fake, "GET", ONE, 200, json!({ "id": "j1", "state": "failed", "error": "held-too-long", "device": "mobile", "outcome": null, "steps": [] }));
    answer(&fake, "POST", ANSWER, 409, json!({ "error": "nothing-needed" }));
    let out = run(&["journeys", "answer", "j1", "yes", "--json"]);
    let said = String::from_utf8_lossy(&out.stderr).to_string();
    assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!("ended")), "{said}");
    assert!(said.contains("ten minutes") && !said.contains("Already answered"), "{said}");
    // A yes or no names the question it answers by the `q` the read carried; a continue, or a need from an older
    // service with no `q`, is sent as before.
    let question = |q: Option<&str>| {
        let mut n = json!({ "kind": "answer", "step": 2, "ask": "send", "question": "Send", "since": "2026-12-14T11:31:00.000Z" });
        if let Some(q) = q {
            n["q"] = json!(q);
        }
        n
    };
    answer(&fake, "POST", ANSWER, 200, json!({ "id": "j1", "state": "walking", "answered": { "kind": "answer", "value": "yes" } }));
    for (needs, word, sent) in [
        (question(Some("q1")), "no", json!({ "answer": "no", "q": "q1" })),
        (json!({ "kind": "sign-in", "origin": "https://shop.example", "since": "2026-12-14T11:31:00.000Z", "remote": true, "q": "q1" }), "continue", json!({ "answer": "continue" })),
    ] {
        answer(&fake, "GET", ONE, 200, waiting(needs.clone()));
        let out = run(&["journeys", "answer", "j1", word, "--json"]);
        assert_eq!(out.status.code(), Some(0), "{needs}");
        assert_eq!(fake.record.lock().unwrap().bodies.last().cloned(), Some((ANSWER.to_string(), sent)), "{needs}");
    }
    // A Yes or No with no `q` is answered only in Chrome: nothing is sent, exit 2.
    answer(&fake, "GET", ONE, 200, waiting(question(None)));
    let posted = fake.hits(ANSWER);
    let out = run(&["journeys", "answer", "j1", "yes", "--json"]);
    assert_eq!((out.status.code(), &stdout_json(&out)["error"], fake.hits(ANSWER)), (Some(2), &json!("answer-in-chrome"), posted));
    // The question changed before the answer got there: the one open now, exit 3, as a journey waiting on the person.
    answer(&fake, "GET", ONE, 200, waiting(question(Some("q2"))));
    answer(&fake, "POST", ANSWER, 409, json!({ "error": "question-changed", "needs": question(Some("q2")) }));
    let out = run(&["journeys", "answer", "j1", "yes", "--json"]);
    let v = stdout_json(&out);
    assert_eq!((out.status.code(), &v["error"], &v["needs"]["q"]), (Some(3), &json!("question-changed"), &json!("q2")));
    // An extension that takes answers only in Chrome: the answer is kept, but the line can't say the journey goes on.
    let said = |grants: bool| {
        let chrome = json!({ "connected": true, "seenAt": null, "grants": grants });
        answer(&fake, "POST", ANSWER, 200, json!({ "id": "j1", "state": "walking", "answered": { "kind": "answer", "value": "yes" }, "chrome": chrome }));
        let out = run(&["journeys", "answer", "j1", "yes", "--json"]);
        assert_eq!(out.status.code(), Some(0), "grants={grants}");
        String::from_utf8_lossy(&out.stderr).to_string()
    };
    assert_ne!(said(true), said(false));
    // A service without the route: the journey reads, so it is "not yet", never "journeys aren't on".
    fake.route("POST", ANSWER, 404, vec![], "");
    answer(&fake, "GET", ONE, 200, waiting(question(Some("q1"))));
    let out = run(&["journeys", "answer", "j1", "yes", "--json"]);
    assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!("not-built")));

    let before = fake.record.lock().unwrap().bodies.len();
    for args in [&["answer", "j1", "maybe"][..], &["answer", "j1"], &["answer", "j1", "yes", "--plan", "p1"]] {
        let out = run(&[&["journeys"][..], args, &["--repo", "acme/storefront", "--json"]].concat());
        assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!("bad-usage")), "{args:?}");
    }
    assert_eq!(fake.record.lock().unwrap().bodies.len(), before);
    started(&fake);
    let out = run(&["journeys", "add a todo", "--url", "https://shop.example", "--repo", "acme/storefront", "--as", "default:dana", "--detach", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let sent = fake.record.lock().unwrap().bodies.last().cloned().unwrap().1;
    assert_eq!((sent.get("allow"), &sent["persona"]), (None, &json!("default:dana")));
    // Press Start only where Chrome can't start it by itself: an extension that takes it only in Chrome, or a service
    // that says nothing of Chrome (today's). Said once, never twice.
    let page = format!("{}/app/acme/journeys/j1", fake.url);
    let start_said = |chrome: Option<Value>, allowed: bool| {
        let mut v = json!({ "id": "j1", "state": "queued", "device": "mobile", "page": page });
        if let Some(chrome) = chrome {
            v["chrome"] = chrome;
        }
        if allowed {
            v["allowed"] = json!(true);
        }
        answer(&fake, "POST", START, 200, v);
        let out = run(&["journeys", "add a todo", "--url", "https://shop.example", "--repo", "acme/storefront", "--detach", "--json"]);
        assert_eq!(out.status.code(), Some(0));
        let said = String::from_utf8_lossy(&out.stderr).to_string();
        said.matches("Start").count() + said.matches("open this page there").count()
    };
    let acts = json!({ "connected": true, "seenAt": null, "grants": true });
    assert_eq!(start_said(Some(acts.clone()), true), 0);
    assert_eq!(start_said(Some(acts), false), 0);
    assert_eq!(start_said(Some(json!({ "connected": true, "seenAt": null, "grants": false })), false), 1);
    assert_eq!(start_said(None, false), 1);
}

#[test]
fn a_script_is_never_asked_and_stops_only_once_the_journey_is_held_on_it() {
    // Catches: a script hanging on a question it can't answer, a journey called off because nobody answered, a need
    // that waits in Chrome (an older service's site question) read as one to answer here, and no command named.
    let (fake, env) = signed_in("journeys-needs");
    let start = |fake: &Fake| {
        started(fake);
        impeccable(&env, &["journeys", "add a todo", "--url", "https://shop.example", "--repo", "acme/storefront", "--json"])
            // The command's own wait for Chrome runs out at once: a need that waits on the person never ends it.
            .env("IMPECCABLE_TEST_BROWSER_WAIT_MS", "0")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let long_ago = "2020-01-01T00:00:00.000Z";
    let question = json!({ "kind": "answer", "step": 4, "ask": "send", "question": "Submit \"Continue\"", "since": long_ago, "q": "q-continue-1" });
    let no_q = json!({ "kind": "answer", "step": 4, "ask": "send", "question": "Submit \"Continue\"", "since": long_ago });
    let sign_in = json!({ "kind": "sign-in", "origin": "https://shop.example", "since": long_ago, "remote": true });
    let plan = json!({ "kind": "plan", "plan": [{ "text": "Open pricing", "risky": false }, { "text": "Submit order", "risky": true, "kind": "send" }], "since": long_ago });
    // An extension that takes answers only in Chrome (grants false) is answered there: no command it would ignore.
    // So is a Yes or No the service gave no `q`.
    for (needs, grants, what, named) in [
        (&question, true, "journeys answer j1 yes", true),
        (&sign_in, true, "journeys answer j1 continue", true),
        (&plan, true, "journeys answer j1 yes", true),
        (&question, false, "journeys answer j1", false),
        (&no_q, true, "journeys answer j1", false),
    ] {
        let mut v = waiting(needs.clone());
        v["chrome"]["grants"] = json!(grants);
        answer(&fake, "GET", ONE, 200, v);
        let out = start(&fake).wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(3), "{needs}");
        let v = stdout_json(&out);
        assert_eq!((&v["needs"], &v["chrome"]["connected"]), (needs, &json!(true)));
        let said = String::from_utf8_lossy(&out.stderr).to_string();
        assert_eq!(said.contains(what), named, "{needs} grants={grants}: {said}");
        // Never a site to allow.
        assert!(!said.contains("journeys allow"), "{said}");
    }
    assert_eq!(fake.hits("/cli/v1/journeys/j1/cancel"), 0);
    // One this version doesn't know (an older service's site question): it waits in Chrome, followed on to its end,
    // never called off as Chrome not turning up.
    answer(&fake, "GET", ONE, 200, waiting(json!({ "kind": "site", "origin": "https://shop.example", "since": long_ago, "asked": true })));
    let read = fake.hits(ONE);
    let child = start(&fake);
    fake.wait_for_hits(ONE, read + 2);
    answer(&fake, "GET", ONE, 200, status("done", json!({ "finished": true, "steps": 1, "ms": 1000, "replayUrl": null, "doneWhen": [], "issues": [] })));
    assert_eq!(child.wait_with_output().unwrap().status.code(), Some(0));
    assert_eq!(fake.hits("/cli/v1/journeys/j1/cancel"), 0);
}

#[test]
fn chrome_says_whether_it_is_there_and_why_it_never_took_a_journey() {
    // Catches: `chrome` not reaching a script, a journey Chrome never took read like Chrome dropping it partway, and a
    // start no extension can take waited on for minutes, or said to have ended when it couldn't be called off.
    let (fake, env) = signed_in("journeys-chrome");
    let run = |args: &[&str]| impeccable(&env, args).output().unwrap();
    let mut v = waiting(Value::Null);
    v.as_object_mut().unwrap().remove("needs");
    answer(&fake, "GET", ONE, 200, v);
    let out = run(&["journeys", "status", "j1", "--json"]);
    assert_eq!((out.status.code(), &stdout_json(&out)["chrome"]["connected"]), (Some(3), &json!(true)));
    let failed = |why: Option<&str>| {
        let mut v = status("failed", Value::Null);
        v["error"] = json!("no-browser");
        if let Some(why) = why {
            v["why"] = json!(why);
        }
        answer(&fake, "GET", ONE, 200, v);
        String::from_utf8_lossy(&run(&["journeys", "status", "j1"]).stdout).to_string()
    };
    let lost = failed(None);
    const STORE: &str = "chromewebstore.google.com/detail/impeccable/";
    // A missing or too-old extension gives the store link; Chrome closed or busy, or a site question nobody answered, doesn't.
    let whys = [("no-extension", true), ("extension-offline", false), ("extension-outdated", true), ("site-unanswered", false), ("not-picked-up", false)]
        .map(|(w, store)| (failed(Some(w)), store));
    // An older service's one code for both reads as the terminal always read it: the extension is too old.
    assert_eq!(failed(Some("site-not-allowed")), whys[2].0);
    for (i, (said, store)) in whys.iter().enumerate() {
        assert_ne!(said, &lost, "{i}");
        assert!(whys.iter().filter(|(w, _)| w == said).count() == 1, "{i}");
        assert_eq!(said.contains(STORE), *store, "{i}: {said}");
    }

    // The command's own wait for Chrome runs out: called off, and why is what the last read said of Chrome, never
    // "no Chrome is connected" for one that is.
    let gave_up = |chrome: Value, needs: Value| {
        started(&fake);
        let mut v = waiting(needs);
        v.as_object_mut().unwrap().retain(|k, n| k != "needs" || !n.is_null());
        v["chrome"] = chrome;
        // A service that never sends `chrome`.
        v.as_object_mut().unwrap().retain(|k, c| k != "chrome" || !c.is_null());
        answer(&fake, "GET", ONE, 200, v);
        let cancels = fake.hits("/cli/v1/journeys/j1/cancel");
        let out = impeccable(&env, &["journeys", "add a todo", "--url", "https://shop.example", "--repo", "acme/storefront", "--json"])
            .env("IMPECCABLE_TEST_BROWSER_WAIT_MS", "0")
            .output()
            .unwrap();
        assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!("no-browser")));
        assert_eq!(fake.hits("/cli/v1/journeys/j1/cancel"), cancels + 1);
        String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or_default().to_string()
    };
    answer(&fake, "POST", "/cli/v1/journeys/j1/cancel", 200, json!({ "id": "j1", "state": "cancelled" }));
    let acts = json!({ "connected": true, "seenAt": null, "grants": true });
    let away = gave_up(json!({ "connected": false, "seenAt": null, "grants": true }), Value::Null);
    // A service that never sends `chrome` can't say which it is: a line true of a Chrome there or not.
    let unsaid = gave_up(Value::Null, Value::Null);
    let chrome_only = gave_up(json!({ "connected": true, "seenAt": null, "grants": false }), Value::Null);
    // Chrome there and acting on grants, nothing needed, but the service doesn't say the journey is allowed: it may be
    // one Chrome never starts, so the command's own wait still ends it.
    let had_it = gave_up(acts.clone(), Value::Null);
    // Not connected, and never seen: no extension set up.
    let lines = [(&away, true), (&unsaid, false), (&chrome_only, true), (&had_it, false)];
    for (i, (line, store)) in lines.iter().enumerate() {
        assert!(lines.iter().filter(|(l, _)| l == line).count() == 1, "{i}: {lines:?}");
        assert_eq!(line.contains(STORE), *store, "{i}: {line}");
    }
    // A journey the command couldn't call off isn't said to have ended: it may still wait, at its page.
    answer(&fake, "POST", "/cli/v1/journeys/j1/cancel", 500, json!({}));
    let kept = gave_up(acts.clone(), Value::Null);
    assert!(kept != had_it && kept.contains("/app/acme/journeys/j1"), "{kept}");
    answer(&fake, "POST", "/cli/v1/journeys/j1/cancel", 200, json!({ "id": "j1", "state": "cancelled" }));

    // No extension has ever checked in for the account: called off at once with the install steps, never waited on.
    let page = format!("{}/app/acme/journeys/j1", fake.url);
    answer(&fake, "POST", START, 200, json!({ "id": "j1", "state": "queued", "device": "mobile", "page": page, "chrome": { "connected": false, "seenAt": null, "grants": null } }));
    let (cancels, read) = (fake.hits("/cli/v1/journeys/j1/cancel"), fake.hits(ONE));
    let out = run(&["journeys", "add a todo", "--url", "https://shop.example", "--repo", "acme/storefront", "--json"]);
    assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!("no-browser")));
    assert_eq!((fake.hits("/cli/v1/journeys/j1/cancel"), fake.hits(ONE)), (cancels + 1, read));
    assert!(String::from_utf8_lossy(&out.stderr).contains(STORE));

    // Allowed, by the service's word, to a Chrome that acts on it: it waits there while Chrome walks another journey,
    // so the command keeps following it, past its own wait and never calling it off, until the service's own wait ends
    // it. A long wait is said once, in text only: stdout stays one JSON object with --json.
    let follow = |json: bool, note_ms: Option<&str>| {
        started(&fake);
        let mut v = waiting(Value::Null);
        v.as_object_mut().unwrap().remove("needs");
        (v["chrome"], v["allowed"]) = (acts.clone(), json!(true));
        answer(&fake, "GET", ONE, 200, v);
        let (cancels, read) = (fake.hits("/cli/v1/journeys/j1/cancel"), fake.hits(ONE));
        let json = if json { &["--json"][..] } else { &[] };
        let mut cmd = impeccable(&env, &[&["journeys", "add a todo", "--url", "https://shop.example", "--repo", "acme/storefront"][..], json].concat());
        cmd.env("IMPECCABLE_TEST_BROWSER_WAIT_MS", "0");
        if let Some(ms) = note_ms {
            cmd.env("IMPECCABLE_TEST_BUSY_NOTE_MS", ms);
        }
        let child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        fake.wait_for_hits(ONE, read + 2);
        let mut v = status("failed", Value::Null);
        (v["error"], v["why"], v["steps"]) = (json!("no-browser"), json!("not-picked-up"), json!([]));
        answer(&fake, "GET", ONE, 200, v);
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(fake.hits("/cli/v1/journeys/j1/cancel"), cancels);
        out
    };
    let out = follow(true, Some("0"));
    assert_eq!(stdout_json(&out)["state"], json!("failed"));
    let text = |note_ms| String::from_utf8_lossy(&follow(false, note_ms).stdout).lines().count();
    assert_eq!(text(Some("0")), text(None) + 1);
}

#[test]
fn a_list_reads_on_past_a_short_page_and_a_pr_waits_for_its_preview() {
    // Catches: a short or empty page that says there are older journeys ending the list, --limit not sent, a pull
    // request's journeys not asked for or a run id refused, and a start on a pull request whose preview is a minute
    // away failing at once.
    let (fake, env) = signed_in("journeys-paging");
    let run = |args: &[&str]| impeccable(&env, args).output().unwrap();
    let row = |id: &str| json!({ "id": id, "persona": "Mira", "task": "Buy the blue mug", "state": "done", "createdAt": "2026-12-14T10:02:11.000Z" });
    let older = "2026-12-14T08:00:00.000Z";
    answer(&fake, "GET", "/cli/v1/journeys?limit=2", 200, json!({ "journeys": [], "older": older }));
    answer(&fake, "GET", &format!("/cli/v1/journeys?limit=2&before={}", older.replace(':', "%3A")), 200, json!({ "journeys": [row("j7"), row("j8")] }));
    let v = stdout_json(&run(&["journeys", "list", "--limit", "2", "--json"]));
    assert_eq!(v["journeys"].as_array().map(|l| l.iter().map(|j| j["id"].clone()).collect::<Vec<_>>()), Some(vec![json!("j7"), json!("j8")]));
    assert_eq!(v.get("older"), None);

    // A pull request's journeys, from every push, and one read by the run id the check links.
    let pr_rows = json!({ "journeys": [{ "id": "j1", "persona": "Talia", "task": "Try /leave", "state": "done", "head": "1d33504abc", "findings": null }] });
    answer(&fake, "GET", "/cli/v1/journeys?repo=acme%2Fstorefront&pr=12", 200, pr_rows.clone());
    assert_eq!(stdout_json(&run(&["journeys", "list", "--repo", "acme/storefront", "--pr", "12", "--json"])), pr_rows);
    // As text: the commit each walked and where to open it, since status reads only your own; and someone who can't
    // read the repository told so, not told they can't start journeys.
    let text = String::from_utf8_lossy(&run(&["journeys", "list", "--repo", "acme/storefront", "--pr", "12"]).stdout).to_string();
    assert!(text.contains("commit 1d33504") && text.contains("Open one at its link"), "{text}");
    answer(&fake, "GET", "/cli/v1/journeys?repo=acme%2Fstorefront&pr=13", 403, json!({ "error": "no-access" }));
    let out = run(&["journeys", "list", "--repo", "acme/storefront", "--pr", "13"]);
    let said = String::from_utf8_lossy(&out.stderr).to_string() + &String::from_utf8_lossy(&out.stdout);
    assert!(said.contains("journeys on acme/storefront#13") && !said.contains("start journeys"), "{said}");
    answer(&fake, "GET", "/cli/v1/journeys/i181003016-1072c26b", 200, status("done", json!({ "finished": true, "steps": 1, "ms": 1000, "replayUrl": null, "doneWhen": [], "issues": [] })));
    let out = run(&["journeys", "status", "i181003016-1072c26b", "--json"]);
    assert_eq!((out.status.code(), &stdout_json(&out)["id"]), (Some(0), &json!("j1")));
    // A journey in the person's own space has a run id of its own shape, read the same way.
    answer(&fake, "GET", "/cli/v1/journeys/p42-1072c26b", 200, status("done", json!({ "finished": true, "steps": 1, "ms": 1000, "replayUrl": null, "doneWhen": [], "issues": [] })));
    let out = run(&["journeys", "status", "p42-1072c26b", "--json"]);
    assert_eq!((out.status.code(), &stdout_json(&out)["id"]), (Some(0), &json!("j1")));

    // The list's reads share the start's path.
    let base = fake.hits(START);
    answer(&fake, "POST", START, 422, json!({ "error": "no-preview" }));
    let out = run(&["journeys", "add-a-todo", "--pr", "12", "--repo", "acme/storefront", "--no-wait-preview", "--json"]);
    assert_eq!((out.status.code(), &stdout_json(&out)["error"]), (Some(2), &json!("no-preview")));
    assert_eq!(fake.hits(START), base + 1);
    let child = impeccable(&env, &["journeys", "add-a-todo", "--pr", "12", "--repo", "acme/storefront", "--detach", "--json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Asked twice with no preview, it is still waiting: then the preview is there.
    fake.wait_for_hits(START, base + 3);
    started(&fake);
    let out = child.wait_with_output().unwrap();
    assert_eq!((out.status.code(), &stdout_json(&out)["id"]), (Some(0), &json!("j1")));
}

#[test]
fn why_a_journey_stopped_partway_is_said_but_never_counted_as_an_issue() {
    // Catches: the terminal counting the reason a journey ended partway as one of its issues, or dropping that reason
    // once the service sends it apart from them.
    let fix = json!([
        { "step": 1, "page": "/todos", "what": "The Add button does nothing" },
        { "step": 2, "page": "/todos", "what": "No way to save" },
    ]);
    for (issues, count) in [(fix, "2 issues"), (json!([]), "No issues.")] {
        let (fake, env) = signed_in(&format!("journeys-stop-{}", issues.as_array().unwrap().len()));
        started(&fake);
        let outcome = json!({
            "finished": false, "steps": 3, "ms": 9000, "replayUrl": null, "doneWhen": [], "issues": issues,
            "stop": { "step": 3, "page": "/signup", "what": "Left: It wanted an account." },
        });
        answer(&fake, "GET", ONE, 200, status("done", outcome));
        let out = impeccable(&env, &["journeys", "add a todo", "--url", "http://localhost:5173/todos", "--repo", "acme/storefront"])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout).to_string();
        assert!(said.contains(count) && said.contains("step 3 on /signup") && said.contains("It wanted an account."), "{said}");
        assert!(!said.contains("3 issues") && !said.contains("1 issue\n"), "{said}");
    }
}

#[test]
fn a_journey_nothing_worked_in_reads_as_stuck_with_its_way_on() {
    // Catches: a journey whose every try missed reading like one that got somewhere, with no mark on the tries, no word
    // on what to do, or "No issues." as if the page had been looked over.
    let (fake, env) = signed_in("journeys-stuck");
    for fix in [Some("It is inside a Claude artifact. Publish it."), None] {
        let mut end = status("done", json!({
            "finished": false, "steps": 2, "ms": 9000, "replayUrl": null, "doneWhen": [], "issues": [],
            "stuck": { "why": "Nothing worked.", "fix": fix },
            "stop": { "step": 2, "page": "/", "what": "Left: The link was dead." },
        }));
        end["ending"] = json!({ "outcome": "stuck", "words": "Stuck" });
        end["issueCount"] = json!(0);
        end["reviewing"] = json!(true);
        end["steps"] = json!([
            { "n": 1, "did": "tried to click “Pricing” → Nothing by that name.", "said": "", "issue": "Not found", "missed": true },
            { "n": 2, "did": "done", "said": "" },
        ]);
        answer(&fake, "GET", ONE, 200, end);
        let out = impeccable(&env, &["journeys", "status", "j1", "--steps"]).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).to_string();
        assert!(said.contains("✗ tried to click “Pricing”") && said.contains("Got stuck") && said.contains("Nothing worked."), "{said}");
        assert!(!said.contains("No issues.") && !said.contains("Not found") && said.contains("review is still running"), "{said}");
        // What to do stands in for why the persona left; with nothing to do, that is the reason there is.
        assert_eq!((said.contains("Publish it."), said.contains("The link was dead.")), (fix.is_some(), fix.is_none()), "{said}");
    }
}

#[test]
fn a_journey_nobody_reviewed_says_nothing_of_issues_and_a_counted_zero_still_does() {
    // Catches: a journey that stopped before anyone looked for issues (`issueCount: null`) reading "No issues.", like a
    // clean result, in its status and beside another device's; a real 0 losing that line; --json turning null into 0.
    let (fake, env) = signed_in("journeys-no-count");
    let nothing = json!({ "finished": false, "steps": 0, "ms": 0, "replayUrl": null, "doneWhen": [], "issues": [] });
    for (state, outcome, count, says) in [
        ("cancelled", Value::Null, Value::Null, false),
        ("failed", Value::Null, Value::Null, false),
        ("done", nothing, json!(0), true),
    ] {
        let mut end = status(state, outcome);
        (end["steps"], end["issueCount"]) = (json!([]), count.clone());
        answer(&fake, "GET", ONE, 200, end);
        let run = |args: &[&str]| impeccable(&env, args).output().unwrap();
        let said = String::from_utf8_lossy(&run(&["journeys", "status", "j1"]).stdout).to_string();
        assert_eq!((said.contains("Journey id: j1"), said.contains("No issues.")), (true, says), "{state}: {said}");
        let read = stdout_json(&run(&["journeys", "status", "j1", "--json"]));
        assert_eq!((read.get("issueCount"), &read["issues"]), (Some(&count), &json!([])), "{state}: {read}");
        let row = json!({ "journeys": [{ "id": "j1", "persona": "Mira", "task": "Buy the blue mug", "state": state, "issueCount": count }] });
        answer(&fake, "GET", START, 200, row.clone());
        assert!(!String::from_utf8_lossy(&run(&["journeys", "list"]).stdout).contains("issue"), "{state}");
        assert_eq!(stdout_json(&run(&["journeys", "list", "--json"])), row);
        started(&fake);
        let two = run(&["journeys", "add a todo", "--url", "http://localhost:5173", "--repo", "acme/storefront", "--device", "phone,tablet"]);
        let two = String::from_utf8_lossy(&two.stdout).to_string();
        assert_eq!((two.contains("\n  phone "), two.contains(", no issues")), (true, says), "{state}: {two}");
    }
}

#[test]
fn a_list_takes_the_agents_filters_says_when_none_match_and_names_each_repository() {
    // Catches: --state, --after and --app refused or not sent, a filter that matches nothing read as an account with no
    // journeys, the hint to older ones dropping the filters, and a row that doesn't say which repository it ran in.
    let (fake, env) = signed_in("journeys-filters");
    let run = |args: &[&str]| impeccable(&env, args).output().unwrap();
    let said = |args: &[&str]| String::from_utf8_lossy(&run(args).stdout).to_string();
    let filtered = "/cli/v1/journeys?repo=acme%2Fstorefront&app=main&state=done&after=2026-12-01";
    answer(&fake, "GET", filtered, 200, json!({ "journeys": [] }));
    let args = ["journeys", "list", "--repo", "acme/storefront", "--app", "main", "--state", "done", "--after", "2026-12-01"];
    assert_eq!(said(&args), "No journeys match --repo acme/storefront --app main --state done --after 2026-12-01.\n");
    answer(&fake, "GET", START, 200, json!({ "journeys": [] }));
    assert!(said(&["journeys", "list"]).starts_with("No journeys yet."));

    let older = "2026-12-14T08:00:00.000Z";
    let row = |id: &str, repo: Value| json!({ "id": id, "persona": "Mira", "task": "Buy the blue mug", "state": "done", "repo": repo, "createdAt": "2026-12-14T10:02:11.000Z" });
    answer(&fake, "GET", "/cli/v1/journeys?state=done&limit=2", 200, json!({ "journeys": [row("j1", json!("acme/storefront")), row("j2", Value::Null)], "older": older }));
    let lines: Vec<String> = said(&["journeys", "list", "--state", "done", "--limit", "2"]).lines().map(str::to_string).collect();
    assert_eq!(
        (lines[0].ends_with("Mira · Ended  acme/storefront"), lines[2].ends_with("Mira · Ended"), lines[4].contains(&format!("journeys list --state done --before {older}"))),
        (true, true, true),
        "{lines:?}"
    );

    let out = run(&["journeys", "list", "--state", "running"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stdout).contains("--state needs one of queued,"));
}

#[test]
fn a_steps_picture_is_saved_with_the_login_and_a_missing_one_is_named() {
    // Catches: the picture fetched without the login (the fake answers a /cli/ route only to a signed request), the
    // file not written where it says, a journey with no such step read as journeys being off, and a service without
    // the route read as a missing picture.
    let (fake, env) = signed_in("journeys-still");
    fake.route("GET", "/cli/v1/journeys/j1/stills/2", 200, vec![("content-type", "image/webp".into())], b"RIFF-webp".to_vec());
    let out = impeccable(&env, &["journeys", "still", "j1", "2", "--json"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let v = stdout_json(&out);
    let file = v["file"].as_str().unwrap();
    assert_eq!((&v["id"], &v["step"], file.ends_with("impeccable-journey-j1-step-2.webp")), (&json!("j1"), &json!(2), true));
    assert_eq!(std::fs::read(file).unwrap(), b"RIFF-webp");
    let _ = std::fs::remove_file(file);

    // A step past the journey's last names the steps that have one; a service without the route says so, never "no picture".
    answer(&fake, "GET", ONE, 200, json!({ "id": "j1", "state": "done", "steps": [{ "n": 1, "did": "Opened /" }, { "n": 2, "did": "Clicked Buy" }] }));
    answer(&fake, "GET", "/cli/v1/journeys/j1/stills/9", 404, json!({ "error": "no-outing" }));
    fake.route("GET", "/cli/v1/journeys/j1/stills/1", 404, vec![("content-type", "text/plain".into())], "404 Not Found");
    for (step, code, said) in [("9", "no-still", "no picture for step 9 of that journey. Steps 1 to 2 have one."), ("1", "not-built", "doesn't send a journey's pictures to the terminal yet")] {
        let out = impeccable(&env, &["journeys", "still", "j1", step, "--json"]).output().unwrap();
        assert_eq!((out.status.code(), stdout_json(&out)), (Some(2), json!({ "error": code, "id": "j1" })));
        let line = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(line.contains(said) && (code == "no-still" || !line.contains("no picture")), "{line}");
    }

    // Catches the step's own picture saved as the one after it: a service that doesn't know `after` sends it, and says no
    // `afterStill`, so none is asked for. One that keeps them back says why.
    let after = |step: &str| {
        let out = impeccable(&env, &["journeys", "still", "j1", step, "after", "--json"]).output().unwrap();
        (out.status.code(), stdout_json(&out), String::from_utf8_lossy(&out.stderr).to_string())
    };
    let whole = |more: Value| {
        let mut answer = json!({ "id": "j1", "state": "done", "steps": [{ "n": 1, "did": "Opened /" }, { "n": 2, "did": "Clicked Buy", "afterStill": format!("{}/app/acme/outings/j1/stills/2?after=1", fake.url) }] });
        answer.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        answer
    };
    answer(&fake, "GET", "/cli/v1/journeys/j1?detail=1", 200, whole(json!({})));
    fake.route("GET", "/cli/v1/journeys/j1/stills/2?after=1", 200, vec![("content-type", "image/png".into())], b"PNG-after".to_vec());
    let (code, v, _) = after("2");
    let file = v["file"].as_str().unwrap();
    assert_eq!((code, &v["after"], file.ends_with("impeccable-journey-j1-step-2-after.png")), (Some(0), &json!(true), true));
    assert_eq!(std::fs::read(file).unwrap(), b"PNG-after");
    let _ = std::fs::remove_file(file);
    let none = json!({ "error": "no-still", "id": "j1" });
    let (code, v, line) = after("1");
    assert_eq!((code, &v, line.contains("no picture after step 1")), (Some(2), &none, true), "{line}");
    answer(&fake, "GET", "/cli/v1/journeys/j1?detail=1", 200, whole(json!({ "steps": [{ "n": 1, "did": "Opened /" }], "aftersNote": "Only the video shows them." })));
    let (code, v, line) = after("1");
    assert_eq!((code, &v, line.contains("Only the video shows them.")), (Some(2), &none, true), "{line}");

    let out = impeccable(&env, &["journeys", "still", "j1"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(fake.hits("/cli/v1/journeys/j1/stills/9"), 1);
}

#[test]
fn personas_of_your_own_are_made_and_removed_outside_any_repository() {
    // Catches: no way to make or remove a persona from the terminal, a create that sends anything but the person's
    // words and choices, a name already taken changed with no word, and `journeys create` read as a goal called create.
    let (fake, env) = signed_in("journeys-own-personas");
    answer(&fake, "POST", "/cli/v1/personas", 200, json!({ "slug": "ruth", "persona": { "name": "Ruth", "role": "Retired teacher" }, "taken": "Gloria" }));
    let out = impeccable(&env, &["journeys", "personas", "create", "Gloria again, a retired teacher", "--device", "phone", "--disability", "low-vision"]).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).to_string();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(said.contains("already have a persona called Gloria, so this one is called Ruth") && said.contains("--as ruth"), "{said}");
    let (path, sent) = fake.record.lock().unwrap().bodies.last().cloned().unwrap();
    assert_eq!(path, "/cli/v1/personas");
    assert_eq!([&sent["description"], &sent["device"], &sent["disability"]], [&json!("Gloria again, a retired teacher"), &json!("mobile"), &json!("low-vision")]);
    assert!(sent["requestId"].as_str().is_some_and(|id| id.len() >= 8), "{sent}");

    answer(&fake, "POST", "/cli/v1/personas/gloria/remove", 200, json!({ "removed": "gloria" }));
    let out = impeccable(&env, &["journeys", "personas", "remove", "gloria", "--json"]).output().unwrap();
    assert_eq!((out.status.code(), String::from_utf8_lossy(&out.stdout).trim().to_string()), (Some(0), json!({ "removed": "gloria" }).to_string()));
    answer(&fake, "POST", "/cli/v1/personas/maya/remove", 404, json!({ "error": "not-found", "yours": ["ruth"] }));
    let out = impeccable(&env, &["journeys", "personas", "remove", "maya"]).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.status.code() == Some(2) && said.contains("None of your own personas") && !said.contains("Update"), "{said}");

    // A service without the door answers a bare 404, which is not journeys being off; an account without Pro hears of Pro and its trial.
    fake.route("POST", "/cli/v1/personas", 404, vec![("content-type", "text/plain".into())], "404 Not Found");
    answer(&fake, "POST", "/cli/v1/personas/gloria/remove", 403, json!({ "error": "not-pro", "message": "Personas of your own come with Impeccable Pro." }));
    for (args, code, line) in [
        (&["journeys", "personas", "create", "Gloria, a retired teacher", "--json"][..], "not-built", "can't make personas from the terminal yet"),
        (&["journeys", "personas", "remove", "gloria", "--json"], "not-pro", "come with Impeccable Pro. Start your 14-day trial at https://app.impeccable.style/app/-/account?tab=plan"),
    ] {
        let out = impeccable(&env, args).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).to_string();
        assert_eq!((out.status.code(), stdout_json(&out)["error"].clone()), (Some(2), json!(code)), "{said}");
        assert!(said.contains(line) && !said.contains("aren't on"), "{said}");
    }

    // Usage refusals send nothing: too short, two devices, an unknown disability, and `journeys create`.
    let before = fake.hits("/cli/v1/personas");
    for args in [&["journeys", "personas", "create", "Gloria"][..], &["journeys", "personas", "create", "Gloria, a teacher", "--device", "phone,tablet"], &["journeys", "personas", "create", "Gloria, a teacher", "--disability", "tired"], &["journeys", "create", "--url", "http://localhost:5173/"]] {
        let out = impeccable(&env, args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
    let out = impeccable(&env, &["journeys", "create", "--url", "http://localhost:5173/"]).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("journeys personas create"), "{}", String::from_utf8_lossy(&out.stdout));
    assert_eq!((fake.hits("/cli/v1/personas"), fake.hits(START)), (before, 0));
}

#[test]
fn a_list_covers_every_repository_as_its_help_says() {
    // Catches: the help promising that `journeys list` in a checkout lists only that repository, or the list narrowing
    // itself to the checkout without a filter that asks about one. MCP's `journey.list` covers every repository too.
    let (fake, env) = signed_in("journeys-list-everywhere");
    let checkout = std::path::PathBuf::from(&env["HOME"]).join("storefront");
    std::fs::create_dir_all(&checkout).unwrap();
    for args in [&["init", "-q"][..], &["remote", "add", "origin", "https://github.com/acme/storefront.git"]] {
        assert!(Command::new("git").args(args).current_dir(&checkout).status().unwrap().success());
    }
    let row = |id: &str, repo: Value| json!({ "journeys": [{ "id": id, "persona": "Mira", "task": "Buy the blue mug", "state": "done", "repo": repo }] });
    answer(&fake, "GET", START, 200, row("j-elsewhere", json!("acme/docs")));
    answer(&fake, "GET", "/cli/v1/journeys?repo=acme%2Fstorefront&app=web", 200, row("j-here", json!("acme/storefront")));
    let run = |args: &[&str]| {
        let out = impeccable(&env, args).current_dir(&checkout).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    assert!(run(&["journeys", "list"]).contains("j-elsewhere"));
    assert!(run(&["journeys", "list", "--app", "web"]).contains("j-here"));
    let help = run(&["journeys", "--help"]).split_whitespace().collect::<Vec<_>>().join(" ");
    let repo_option = help.split("--repo <owner/name> the repository").nth(1).and_then(|h| h.split("--app <key> the app").next()).unwrap();
    assert!(repo_option.contains("journeys list covers every repository"), "{repo_option}");
}

#[test]
fn a_status_counts_issues_by_the_services_one_count() {
    // Catches: the terminal counting the findings it was sent (cut at 20, and without issues no finding says) where the
    // service sends the one count every door shows, so the status and the extension's History disagreed.
    let (fake, env) = signed_in("journeys-one-count");
    let mut read = reviewed(&fake);
    read["issueCount"] = json!(3);
    read["reviewIncomplete"] = json!(true);
    answer(&fake, "GET", ONE, 200, read);
    let said = String::from_utf8_lossy(&impeccable(&env, &["journeys", "status", "j1"]).output().unwrap().stdout).to_string();
    // A review that didn't finish: the walk's own count, said so as every door says it.
    assert!(said.contains("3 issues") && !said.contains("2 issues") && said.contains("review didn't finish"), "{said}");
}
