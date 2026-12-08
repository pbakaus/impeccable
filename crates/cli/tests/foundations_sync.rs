//! The Foundations upload end to end: a full scan of a git repo's top (`detect`, `foundations`) sending its
//! foundations states under the `foundations` upload kind and the grant's consent, never changing what it printed.
#[path = "../../account/tests/support/fake.rs"]
mod fake;
use fake::{browser, Fake};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn impeccable(env: &HashMap<String, String>, cwd: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_impeccable"));
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null());
    for key in ["PATH", "SystemRoot", "TEMP", "TMP"] {
        if let Ok(v) = std::env::var(key) {
            cmd.env(key, v);
        }
    }
    cmd
}

fn login(env: &HashMap<String, String>) {
    login_with(env, &[]);
}

/// Every upload kind switched on, as `impeccable uploads on all` at the person's terminal saves it.
fn consent(env: &HashMap<String, String>) {
    let account = impeccable_account::config::Account::from_env(env).unwrap();
    impeccable_account::uploads::seed(&account, &impeccable_account::uploads::Kind::ALL);
}

/// `extra`: `--force` for a second sign-in to an account already signed in.
fn login_with(env: &HashMap<String, String>, extra: &[&str]) {
    // The person's yes to every upload kind (REN-2530), saved before the sign-in so its scan may go too.
    consent(env);
    let args: Vec<&str> = ["login", "--no-browser"].iter().chain(extra).copied().collect();
    let mut child = impeccable(env, Path::new(&env["IMPECCABLE_HOME"]), &args)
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
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

/// A git repo with two plain findings and one advisory one at the top, and
/// one more file in `sub/`.
fn repo(env: &HashMap<String, String>, remote: Option<&str>) -> PathBuf {
    let root = Path::new(&env["IMPECCABLE_HOME"]).join("work").join("my-site");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/antipatterns");
    for f in ["border-accent-blank-lines.css", "em-dash-prose-list.html", "cream-palette.html"] {
        std::fs::copy(fixtures.join(f), root.join(f)).unwrap();
    }
    std::fs::copy(fixtures.join("cream-palette.html"), root.join("sub/cream.html")).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    if let Some(r) = remote {
        git(&root, &["remote", "add", "origin", r]);
    }
    root.canonicalize().unwrap()
}

/// The key the service files a repository with this remote under.
fn key_of(remote: &str) -> String {
    format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(remote.as_bytes()))
}

fn run(env: &HashMap<String, String>, cwd: &Path, args: &[&str]) -> Output {
    impeccable(env, cwd, args).output().unwrap()
}

#[test]
fn foundations_next_to_fix_is_carried_in_detect_json_without_a_second_receipt() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.health = true;
        k.foundations = true;
    }
    let env = fake.env("foundations-next");
    login(&env);
    let root = repo(&env, Some("https://github.com/acme/site"));
    fake.route("POST", "/cli/v1/foundations", 200, vec![], serde_json::json!({
        "outcome": "recorded", "next": [{"id": "contrast", "name": "Contrast", "ask": "Fix contrast."}]
    }).to_string());
    for flag in ["--json", "-json"] {
        let out = run(&env, &root, &["detect", flag, "."]);
        let printed: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert!(printed.get("healthNext").is_none());
        assert!(printed["findings"].is_array());
        assert_eq!(printed["nextToFix"]["id"], "contrast");
        assert!(!String::from_utf8_lossy(&out.stderr).contains("Next to fix"));
    }
    let out = run(&env, &root, &["detect", "."]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(stderr.matches("Next to fix").count(), 1, "{stderr}");
    assert!(stderr.contains("Next to fix: Contrast. For your agent: Fix contrast."));
    assert_eq!(fake.hits("/cli/v1/health/scans"), 0);
}

#[test]
fn foundations_use_scan_evidence_and_their_switch() {
    let fake = Fake::start();
    let env = fake.env("foundations-sync");
    login(&env);
    fake.knobs.lock().unwrap().foundations = true;
    let root = repo(&env, Some("https://github.com/acme/my-site"));
    run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(
        fake.hits("/cli/v1/foundations"),
        0,
        "an existing grant has no foundations consent"
    );
    login(&env);
    assert_eq!(
        fake.record.lock().unwrap().scopes,
        vec!["account:read rules:read", "account:read rules:read foundations:write"]
    );
    std::fs::write(root.join("contrast.html"), "<!doctype html><html><body><p style='color:#eee;background:#fff;font-size:16px'>Readable text</p></body></html>").unwrap();
    // A tracked key: the item fails, and neither the key nor where it sits is sent.
    let key = format!("sk_{}_{}", "live", "4eC39HqLyjWDarjtT1zdp7dcAbCdEf12");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/billing-keys.json"), format!("{{\"k\": \"{key}\"}}\n")).unwrap();
    git(&root, &["add", "src/billing-keys.json"]);
    let out = run(&env, &root, &["detect", "--json", "."]);
    let r = fake.record.lock().unwrap();
    let body = r.foundations.last().expect("foundations uploaded");
    assert_eq!(body["repoKey"], key_of("https://github.com/acme/my-site"));
    assert_eq!(body["items"]["no-generic-ai-patterns"], "failing");
    assert_eq!(body["items"]["readable-contrast"], "failing");
    assert_eq!(body["items"]["secrets-out-of-repo"], "failing");
    assert_eq!(body["items"]["ci-runs-tests"], "failing");
    // Items that need the network are never claimed.
    assert!(body["items"].get("real-packages").is_none());
    let sent = body.to_string();
    assert!(!sent.contains(&key[8..]) && !sent.contains("billing-keys"), "{sent}");
    // The repo's name, so the page needn't show a hash (pristine#4721 accepts it).
    assert_eq!(body["label"], "my-site");
    drop(r);
    for args in [
        vec!["detect", "--json", "sub"],
        vec!["detect", "--scope", "layout", "."],
        vec!["hook-before-edit"],
    ] {
        run(&env, &root, &args);
        assert_eq!(fake.hits("/cli/v1/foundations"), 1);
    }
    for key in ["CI", "DO_NOT_TRACK", "IMPECCABLE_NO_TELEMETRY"] {
        let mut off = env.clone();
        off.insert(key.into(), "1".into());
        run(&off, &root, &["detect", "."]);
    }
    run(&env, &root, &["uploads", "off", "foundations"]);
    run(&env, &root, &["detect", "."]);
    run(&env, &root, &["foundations"]);
    assert_eq!(fake.hits("/cli/v1/foundations"), 1);
    consent(&env);
    fake.knobs.lock().unwrap().foundations = false;
    let switched_off = run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(out.stdout, switched_off.stdout);
    assert_eq!(out.status.code(), switched_off.status.code());
    assert_eq!(out.stderr, switched_off.stderr);
    // A route that stalls is bounded and never changes detect's result.
    fake.knobs.lock().unwrap().foundations = true;
    let gate = fake.hold("/cli/v1/foundations");
    let started = std::time::Instant::now();
    let stalled = run(&env, &root, &["detect", "--json", "."]);
    gate.open();
    assert!(started.elapsed() < std::time::Duration::from_secs(8));
    assert_eq!(out.stdout, stalled.stdout);
    assert_eq!(out.stderr, stalled.stderr);
    assert_eq!(out.status.code(), stalled.status.code());
    fake.knobs.lock().unwrap().foundations_denied = true;
    login_with(&env, &["--force"]);
    let before = fake.hits("/cli/v1/foundations");
    run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(fake.hits("/cli/v1/foundations"), before, "declined scope");
    fake.knobs.lock().unwrap().foundations_denied = false;
    login_with(&env, &["--force"]);
    // Only a clean page left: the detector's classes pass as "none found".
    for file in [
        "contrast.html",
        "border-accent-blank-lines.css",
        "em-dash-prose-list.html",
        "cream-palette.html",
        "sub/cream.html",
    ] {
        std::fs::remove_file(root.join(file)).unwrap();
    }
    std::fs::write(
        root.join("clean.html"),
        "<!doctype html><html><body><p>Hello</p></body></html>",
    )
    .unwrap();
    run(&env, &root, &["detect", "--json", "."]);
    // A scan that read a page and found nothing claims "none found".
    let items = fake.record.lock().unwrap().foundations.last().unwrap()["items"].clone();
    assert_eq!(items["readable-contrast"], "checked", "{items}");
    assert_eq!(items["no-generic-ai-patterns"], "checked", "{items}");
    // The verb prints and uploads the same states, and the key's value stays
    // out of its JSON too.
    let verb = run(&env, &root, &["foundations", "--json"]);
    let printed: serde_json::Value = serde_json::from_slice(&verb.stdout).unwrap();
    assert_eq!(printed["items"], items);
    assert_eq!(printed["next"], "secrets-out-of-repo");
    assert_eq!(fake.record.lock().unwrap().foundations.last().unwrap()["items"], items);
    let stdout = String::from_utf8_lossy(&verb.stdout);
    assert!(!stdout.contains(&key[8..]) && !stdout.contains("billing-keys"));
}

