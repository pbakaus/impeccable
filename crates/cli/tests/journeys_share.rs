//! `impeccable journeys share <id>` against the fake account service: the
//! request it sends, the link it prints, `--revoke`, and the line and code
//! for each refusal.
#[path = "../../account/tests/support/fake.rs"]
mod fake;
use fake::{browser, Fake};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Command, Output, Stdio};

const SHARE: &str = "/cli/v1/journeys/j1/share";

fn impeccable(env: &HashMap<String, String>, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_impeccable"));
    cmd.args(args).env_clear().envs(env).stdin(Stdio::null());
    for key in ["PATH", "SystemRoot", "TEMP", "TMP"] {
        if let Ok(v) = std::env::var(key) {
            cmd.env(key, v);
        }
    }
    cmd.env("IMPECCABLE_NO_BROWSER", "1");
    cmd.current_dir(&env["HOME"]);
    cmd
}

/// Runs a sign-in that opens the consent page, and allows it there.
fn sign_in(env: &HashMap<String, String>, args: &[&str]) {
    let mut child = impeccable(env, args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
}

fn signed_in(name: &str) -> (Fake, HashMap<String, String>) {
    let fake = Fake::start();
    fake.knobs.lock().unwrap().journeys = true;
    let env = fake.env(name);
    sign_in(&env, &["login", "--no-browser"]);
    // The sign-in asks for the share permission the service lists.
    assert!(fake.record.lock().unwrap().scopes[0].split(' ').any(|s| s == "journeys:share"));
    (fake, env)
}

fn answer(fake: &Fake, status: u16, body: Value) {
    fake.route("POST", SHARE, status, vec![], body.to_string());
}

fn text(out: &Output) -> (String, String) {
    (String::from_utf8_lossy(&out.stdout).into(), String::from_utf8_lossy(&out.stderr).into())
}

#[test]
fn a_share_link_is_made_printed_and_turned_off() {
    // Catches: the link not reaching stdout (or reaching it under --json beside other words), --revoke not sent or
    // not said, a refusal with no line of its own (a sign-in without the share permission included), and --revoke
    // taken by another journeys command.
    let (fake, env) = signed_in("journeys-share");
    let link = format!("{}/app/-/shared?t=abc", fake.url);
    answer(&fake, 200, json!({ "id": "j1", "link": link, "expiresAt": "2027-01-20T00:00:00.000Z" }));
    let out = impeccable(&env, &["journeys", "share", "j1"]).output().unwrap();
    let (stdout, _) = text(&out);
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    assert!(stdout.lines().any(|l| l == link), "{stdout}");
    assert!(stdout.contains("without signing in") && stdout.contains("journeys share j1 --revoke"), "{stdout}");
    let out = impeccable(&env, &["journeys", "share", "j1", "--json"]).output().unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap()["link"], json!(link));

    answer(&fake, 200, json!({ "id": "j1", "link": null, "expiresAt": null }));
    let out = impeccable(&env, &["journeys", "share", "j1", "--revoke"]).output().unwrap();
    assert_eq!((out.status.code(), text(&out).0.contains("The link is off")), (Some(0), true));
    let sent: Vec<Value> = fake.record.lock().unwrap().bodies.iter().filter(|(p, _)| p == SHARE).map(|(_, b)| b.clone()).collect();
    assert_eq!(sent, [json!({}), json!({}), json!({ "revoke": true })]);

    for (status, code, said) in [
        (404, "no-outing", "No journey of yours has that id"),
        (403, "no-access", "GitHub doesn't let you write"),
        (409, "not-ended", "hasn't ended yet"),
        (409, "not-shareable", "Use Share on its page"),
        (403, "insufficient_scope", "tick Share journeys publicly"),
    ] {
        answer(&fake, status, json!({ "error": code }));
        let out = impeccable(&env, &["journeys", "share", "j1", "--json"]).output().unwrap();
        let (stdout, stderr) = text(&out);
        assert_eq!((out.status.code(), serde_json::from_str::<Value>(&stdout).unwrap()["error"].clone()), (Some(2), json!(code)), "{code}");
        assert!(stderr.contains(said), "{code}: {stderr}");
    }

    let hits = fake.hits(SHARE);
    let out = impeccable(&env, &["journeys", "stop", "j1", "--revoke"]).output().unwrap();
    assert_eq!((out.status.code(), fake.hits(SHARE)), (Some(2), hits));
    assert!(text(&out).1.contains("--revoke goes with `journeys share <id>`") || text(&out).0.contains("--revoke goes with"), "{:?}", text(&out));
}

#[test]
fn a_declined_share_permission_is_asked_for_again_only_by_login_force() {
    // Catches: every `login` reopening the consent page for someone who left sharing unticked, and `login --force`, which
    // the refusal names, not asking for it.
    let fake = Fake::start();
    {
        let mut knobs = fake.knobs.lock().unwrap();
        (knobs.journeys, knobs.share_denied) = (true, true);
    }
    let env = fake.env("journeys-share-declined");
    sign_in(&env, &["login", "--no-browser"]);
    // It would wait at a consent page it opened, so its first line is read before its end.
    let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    if line.contains("/oauth/authorize") {
        child.kill().unwrap();
        panic!("a plain login opened the consent page again");
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success() && text(&out).1.contains("Already signed in"), "{}", text(&out).1);
    assert_eq!(fake.record.lock().unwrap().scopes.len(), 1);
    sign_in(&env, &["login", "--force", "--no-browser"]);
    let record = fake.record.lock().unwrap();
    assert_eq!(record.scopes.len(), 2);
    assert!(record.scopes[1].split(' ').any(|s| s == "journeys:share"));
}
