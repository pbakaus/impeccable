//! DESIGN.md sync end to end: a full `detect` of a git repo's top uploading its DESIGN.md when it changed, under the
//! `design` upload kind alone, never changing what detect prints or its exit code; and design health gone: no scan
//! counts leave the machine and `impeccable health` is unknown.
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

fn signed_in(name: &str) -> (Fake, HashMap<String, String>) {
    let fake = Fake::start();
    let env = fake.env(name);
    login(&env);
    (fake, env)
}

fn designs(fake: &Fake) -> Vec<serde_json::Value> {
    fake.record.lock().unwrap().designs.clone()
}

/// The key the service files a repository with this remote under.
fn key_of(remote: &str) -> String {
    format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(remote.as_bytes()))
}

fn run(env: &HashMap<String, String>, cwd: &Path, args: &[&str]) -> Output {
    impeccable(env, cwd, args).output().unwrap()
}

/// `login` run from `cwd`; returns what it printed to stderr.
fn login_in(env: &HashMap<String, String>, cwd: &Path) -> String {
    consent(env);
    let mut child = impeccable(env, cwd, &["login", "--no-browser"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut url)
        .unwrap();
    browser(url.trim());
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn health_is_an_unknown_command() {
    let (_fake, env) = signed_in("health-gone");
    let root = repo(&env, None);
    for args in [&["health"][..], &["health", "on"], &["health", "forget"], &["health-design-refresh"]] {
        let out = run(&env, &root, args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.starts_with(&format!("Unknown command: \"{}\"", args[0])), "{err}");
    }
}

#[test]
fn a_signed_in_full_scan_saves_no_scan_counts_and_detect_is_unchanged() {
    // Catches: design health's counts or Foundations results still leaving the machine (at sign-in or on a full scan)
    // once removed, or an upload changing what detect prints or its exit code.
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.design = true;
        k.foundations = true;
    }
    let env = fake.env("no-health-scans");
    let root = repo(&env, Some("https://github.com/acme/my-site"));
    std::fs::write(root.join("DESIGN.md"), "# Site\n").unwrap();
    let signed_out = run(&env, &root, &["detect", "--json", "."]);
    // Signed in from inside the repository, with every upload kind on.
    let said = login_in(&env, &root);
    assert!(!said.contains("Scanning") && !said.contains("Added this repository"), "{said}");
    let out = run(&env, &root, &["detect", "--json", "."]);
    run(&env, &root, &["detect", "."]);
    assert_eq!(fake.hits("/cli/v1/design"), 1, "the control: a full scan's DESIGN.md went");
    assert_eq!(fake.hits("/cli/v1/health/scans"), 0);
    assert_eq!(fake.hits("/cli/v1/foundations"), 0);
    assert_eq!(out.stdout, signed_out.stdout);
    assert_eq!(out.status.code(), signed_out.status.code());
}

#[test]
fn a_repository_that_gains_an_origin_names_its_local_key_until_an_upload_lands() {
    // Catches (REN-2047, #1662): a local repository pushed for the first time starting a second stream, with nothing
    // telling the service which one it was, or the saved local id dropped by an upload the service never took.
    let fake = Fake::start();
    fake.knobs.lock().unwrap().design = true;
    let env = fake.env("design-was");
    login(&env);
    let root = repo(&env, None);
    std::fs::write(root.join("DESIGN.md"), "# One\n").unwrap();
    run(&env, &root, &["detect", "--json", "."]);
    let local = designs(&fake)[0]["repoKey"].clone();
    assert!(designs(&fake)[0].get("was").is_none(), "no origin yet, so nothing to hand over");

    git(&root, &["remote", "add", "origin", "https://github.com/acme/my-site"]);
    fake.route("POST", "/cli/v1/design", 500, vec![], "{}");
    std::fs::write(root.join("DESIGN.md"), "# Two\n").unwrap();
    run(&env, &root, &["detect", "--json", "."]);
    fake.knobs.lock().unwrap().routes.clear();
    run(&env, &root, &["detect", "--json", "."]);
    let pushed = designs(&fake).pop().unwrap();
    assert_eq!(pushed["repoKey"], key_of("https://github.com/acme/my-site"));
    assert_eq!(pushed["was"], local, "{pushed}");

    // The service answered, so the next upload names no earlier key.
    std::fs::write(root.join("DESIGN.md"), "# Three\n").unwrap();
    run(&env, &root, &["detect", "--json", "."]);
    let next = designs(&fake).pop().unwrap();
    assert_eq!(next["repoKey"], pushed["repoKey"]);
    assert!(next.get("was").is_none(), "{next}");
}

#[test]
fn a_critique_saved_first_hands_the_local_key_over() {
    // Catches (#1662 review, Greptile): only one kind of upload shown to carry `was` and end it.
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.design = true;
        k.critiques = true;
    }
    let env = fake.env("design-was-critique");
    login(&env);
    let root = repo(&env, None);
    std::fs::write(root.join("DESIGN.md"), "# One\n").unwrap();
    run(&env, &root, &["detect", "--json", "."]);
    let local = designs(&fake)[0]["repoKey"].clone();
    git(&root, &["remote", "add", "origin", "https://github.com/acme/my-site"]);
    std::fs::write(root.join("report.md"), "# Critique\n").unwrap();
    let meta = r#"{"target":"Home","total_score":24,"max_score":40,"p0_count":0,"p1_count":0}"#;
    let out = impeccable(&env, &root, &["critique-storage", "write", "home", "report.md"])
        .env("IMPECCABLE_CRITIQUE_META", meta)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let critique = fake.record.lock().unwrap().critiques.last().cloned().unwrap();
    assert_eq!(critique["was"], local, "{critique}");
    std::fs::write(root.join("DESIGN.md"), "# Two\n").unwrap();
    run(&env, &root, &["detect", "--json", "."]);
    let next = designs(&fake).pop().unwrap();
    assert!(next.get("was").is_none(), "{next}");
}

#[test]
fn design_sync_sends_changes_only_and_retries_failures() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.design = true;
    }
    let env = fake.env("design-sync");
    login(&env);
    assert_eq!(
        fake.record.lock().unwrap().scopes[0],
        "account:read rules:read design:write"
    );
    let root = repo(&env, Some("git@GitHub.com:acme/my-site.git"));
    std::fs::write(root.join("DESIGN.md"), "# Site\n").unwrap();
    let baseline = run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(fake.hits("/cli/v1/design"), 1);
    let uploaded = run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(baseline.stdout, uploaded.stdout);
    assert_eq!(baseline.status.code(), uploaded.status.code());
    assert_eq!(baseline.stderr, uploaded.stderr);
    run(&env, &root, &["detect", "--quiet", "."]);
    assert_eq!(fake.hits("/cli/v1/design"), 1);
    let doc = fake.record.lock().unwrap().designs[0].clone();
    assert_eq!(doc["text"], "# Site\n");
    assert_eq!(doc["repoKey"], key_of("https://github.com/acme/my-site"));
    std::fs::write(root.join("DESIGN.md"), "# Changed\n").unwrap();
    fake.knobs.lock().unwrap().design = false;
    run(&env, &root, &["detect", "--json", "."]);
    fake.knobs.lock().unwrap().design = true;
    run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(fake.record.lock().unwrap().designs.len(), 2);
    // Its switch is its only off.
    assert!(run(&env, &root, &["uploads", "off", "design"]).status.success());
    std::fs::write(root.join("DESIGN.md"), "# Off\n").unwrap();
    run(&env, &root, &["detect", "."]);
    assert_eq!(fake.record.lock().unwrap().designs.len(), 2);
}

#[test]
fn design_sync_filters_metadata_bounds_files_and_respects_its_gates() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.design = true;
    }
    let env = fake.env("design-bounds");
    login(&env);
    let root = repo(&env, None);
    std::fs::create_dir_all(root.join(".impeccable")).unwrap();
    std::fs::write(root.join(".impeccable/design.json"), r##"{"extensions":{"colorMeta":{"primary":{"role":"primary","tonalRamp":["#fff"]}},"components":[{"html":"PRIVATE MARKUP"}],"narrative":"PRIVATE NARRATIVE"}}"##).unwrap();
    for text in [
        String::new(),
        " \n".into(),
        "# Bad\0".into(),
        "é".repeat(32769),
        "\u{1}".repeat(30000),
    ] {
        std::fs::write(root.join("DESIGN.md"), text).unwrap();
        run(&env, &root, &["detect", "--json", "."]);
    }
    assert_eq!(fake.hits("/cli/v1/design"), 0);
    std::fs::write(root.join("DESIGN.md"), "# Site\n").unwrap();
    for (key, value) in [
        ("CI", "1"),
        ("DO_NOT_TRACK", "1"),
        ("IMPECCABLE_NO_TELEMETRY", "1"),
    ] {
        let mut opted_out = env.clone();
        opted_out.insert(key.into(), value.into());
        run(&opted_out, &root, &["detect", "--json", "."]);
    }
    run(&env, &root, &["detect", "--json", "sub"]);
    run(&env, &root, &["uploads", "off", "design"]);
    run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(fake.hits("/cli/v1/design"), 0);
    consent(&env);
    run(&env, &root, &["detect", "--json", "."]);
    let docs = fake.record.lock().unwrap().designs.clone();
    assert_eq!(docs.len(), 1);
    assert_eq!(
        docs[0]["sidecar"],
        serde_json::json!({"colorMeta":{"primary":{"role":"primary", "tonalRamp":["#fff"]}}})
    );
    assert!(!docs[0].to_string().contains("PRIVATE"));
    // An extension-only change is part of the uploaded content hash.
    std::fs::write(
        root.join(".impeccable/design.json"),
        r#"{"extensions":{"typographyMeta":{"body":{"purpose":"Reading"}}}}"#,
    )
    .unwrap();
    run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(fake.record.lock().unwrap().designs.len(), 2);
    let state = Path::new(&env["IMPECCABLE_HOME"]).join("health/repos");
    for entry in std::fs::read_dir(state).unwrap().flatten() {
        if entry.path().extension().is_some_and(|e| e == "design") {
            let saved = std::fs::read_to_string(entry.path()).unwrap();
            assert_eq!(saved.len(), 64);
            assert!(saved.bytes().all(|b| b.is_ascii_hexdigit()));
        }
    }
}

#[test]
fn design_sync_requires_the_granted_scope() {
    let (fake, env) = signed_in("design-scope-gate");
    let root = repo(&env, Some("https://github.com/acme/site"));
    std::fs::write(root.join("DESIGN.md"), "# Site\n").unwrap();
    fake.knobs.lock().unwrap().design = true;
    run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(fake.hits("/cli/v1/design"), 0);
    fake.knobs.lock().unwrap().design_denied = true;
    login(&env);
    run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(fake.hits("/cli/v1/design"), 0, "declined scope");
    fake.knobs.lock().unwrap().design_denied = false;
    login(&env);
    run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(fake.record.lock().unwrap().designs.len(), 1);
}

#[test]
fn design_scopes_stay_with_the_grant_when_another_person_signs_in() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.access_ttl = 0;
    }
    let old = fake.env("design-old-grant");
    login(&old);
    let root = repo(&old, None);
    std::fs::write(root.join("DESIGN.md"), "# Site\n").unwrap();
    fake.knobs.lock().unwrap().design = true;
    let newer = fake.env("design-new-grant");
    login(&newer);
    // The first scan renews the sign-in; the second must still lack consent.
    run(&old, &root, &["detect", "--json", "."]);
    run(&old, &root, &["detect", "--json", "."]);
    assert_eq!(fake.hits("/cli/v1/design"), 0);
}

#[test]
fn design_off_waits_for_an_admitted_upload() {
    let fake = Fake::start();
    fake.knobs.lock().unwrap().design = true;
    let env = fake.env("design-off-admission");
    login(&env);
    let root = repo(&env, None);
    std::fs::write(root.join("DESIGN.md"), "# Site\n").unwrap();
    let gate = fake.hold("/cli/v1/design");
    let mut scan = impeccable(&env, &root, &["detect", "--json", "."])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    fake.wait_for_hits("/cli/v1/design", 1);
    let mut off = impeccable(&env, &root, &["uploads", "off", "design"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let early = off.try_wait().unwrap();
    gate.open();
    scan.wait().unwrap();
    let done = off.wait().unwrap();
    assert!(early.is_none(), "off returned while the earlier upload was admitted");
    assert!(done.success());
    let count = fake.hits("/cli/v1/design");
    std::fs::write(root.join("DESIGN.md"), "# Changed\n").unwrap();
    run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(fake.hits("/cli/v1/design"), count);
}

#[test]
fn design_refuses_a_state_secret_generation_mismatch() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.design = true;
    }
    let env = fake.env("design-inconsistent-snapshot");
    login(&env);
    let root = repo(&env, None);
    std::fs::write(root.join("DESIGN.md"), "# Site\n").unwrap();
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    let store = impeccable_account::store::Store::new(&account);
    let lock = store.lock().unwrap();
    let state = store.state().unwrap();
    let mut secret = store.secret(&state).unwrap();
    secret.generation += 1; // The secret-first crash window, without exposing any token.
    store.save(&lock, &state, &secret).unwrap();
    drop(lock);
    run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(fake.hits("/cli/v1/design"), 0);
    assert!(
        impeccable_account::session::Session::load(&account).is_ok(),
        "ordinary recovery is unchanged"
    );
}

#[test]
fn design_skips_a_busy_lifecycle_even_with_a_fresh_token() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.design = true;
    }
    let env = fake.env("design-fresh-busy-snapshot");
    login(&env);
    let root = repo(&env, None);
    std::fs::write(root.join("DESIGN.md"), "# Site\n").unwrap();
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    let store = impeccable_account::store::Store::new(&account);
    let lock = store.lock().unwrap();
    run(&env, &root, &["detect", "--json", "."]);
    drop(lock);
    assert_eq!(fake.hits("/cli/v1/design"), 0);
}

#[test]
fn design_has_one_two_second_response_budget() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.design = true;
    }
    let mut env = fake.env("design-response-budget");
    // This test measures the real budget, so git keeps its real deadline.
    env.remove("IMPECCABLE_TEST_GIT_DEADLINE_MS");
    login(&env);
    let root = repo(&env, None);
    std::fs::write(root.join("DESIGN.md"), "# Site\n").unwrap();
    let baseline = std::time::Instant::now();
    run(&env, &root, &["detect", "--json", "."]);
    let baseline = baseline.elapsed();
    let gate = fake.hold("/cli/v1/design");
    let start = std::time::Instant::now();
    run(&env, &root, &["detect", "--json", "."]);
    let elapsed = start.elapsed();
    gate.open();
    assert!(
        elapsed < baseline + std::time::Duration::from_secs(3),
        "added latency: {elapsed:?}"
    );
}

#[test]
fn design_refresh_can_finish_safely_after_detect_stops_waiting() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.design = true;
        k.access_ttl = 0;
    }
    let mut env = fake.env("design-renew-budget");
    // This test measures the real budget, so git keeps its real deadline.
    env.remove("IMPECCABLE_TEST_GIT_DEADLINE_MS");
    login(&env);
    fake.knobs.lock().unwrap().access_ttl = 900;
    // What detect costs on this machine, measured in a separate signed-out home
    // so this account's state is untouched: a loaded Windows runner has spent
    // the whole fixed allowance on process start and the scan alone (REN-2190).
    let probe_env = fake.env("design-renew-baseline");
    let probe = repo(&probe_env, None);
    let baseline = std::time::Instant::now();
    run(&probe_env, &probe, &["detect", "--json", "."]);
    let baseline = baseline.elapsed();
    let root = repo(&env, None);
    std::fs::write(root.join("DESIGN.md"), "# Site\n").unwrap();
    // Below the client's 30 s read timeout, so a stalled rotation cannot end by
    // itself inside the window and pass this test for the wrong reason.
    let allowance = (baseline + std::time::Duration::from_secs(3)).min(std::time::Duration::from_secs(25));
    let gate = fake.hold("/oauth/token");
    let mut scan = impeccable(&env, &root, &["detect", "--json", "."])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    fake.wait_for_hits("/oauth/token", 2);
    let until = std::time::Instant::now() + allowance;
    let early = loop {
        if let Some(status) = scan.try_wait().unwrap() {
            break Some(status);
        }
        if std::time::Instant::now() >= until {
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    gate.open();
    scan.wait().unwrap();
    assert!(
        early.is_some(),
        "detect waited for a stalled token rotation (allowed {allowance:?}, baseline {baseline:?})"
    );
    assert!(
        run(&env, &root, &["whoami", "--json"]).status.success(),
        "renewal kept the sign-in"
    );
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    let store = impeccable_account::store::Store::new(&account);
    let lock = store.lock().unwrap();
    let state = store.state().unwrap();
    assert_eq!(state.generation, store.secret(&state).unwrap().generation);
    drop(lock);
    assert_eq!(
        fake.hits("/cli/v1/design"),
        0,
        "renewal never receives an upload body"
    );
    run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(fake.hits("/cli/v1/design"), 1);
}

#[test]
fn design_sync_names_the_repository_and_omits_missing_names() {
    assert_eq!(fake::parse_label(None), Ok(None));
    assert_eq!(fake::parse_label(Some(&serde_json::Value::Null)), Ok(None));
    assert_eq!(
        fake::parse_label(Some(&serde_json::json!("  acme web "))),
        Ok(Some("acme web".into()))
    );
    for value in [
        serde_json::json!("git@github.com:acme/web"),
        serde_json::json!("acme/web"),
        serde_json::json!("repo\\secret"),
        serde_json::json!("a\u{7}b"),
        serde_json::json!("\tacme"),
        serde_json::json!("\u{FEFF}acme"),
        serde_json::json!("x".repeat(101)),
        serde_json::json!("   "),
        serde_json::json!(7),
    ] {
        assert_eq!(fake::parse_label(Some(&value)), Err("label"));
    }
    for (i, (remote, expected)) in [
        (Some("git@GitHub.com:acme/my-site.git"), Some("my-site")),
        (Some("git@gitlab.com:group/sub/tool.git"), Some("tool")),
        // No remote: the folder's name (Paul, REN-2028).
        (None, Some("<folder>")),
        (Some("git@github.com:acme/repo\\secret.git"), None),
    ]
    .into_iter()
    .enumerate()
    {
        let fake = Fake::start();
        {
            let mut k = fake.knobs.lock().unwrap();
            k.design = true;
        }
        let env = fake.env(&format!("design-repo-label-{i}"));
        login(&env);
        let root = repo(&env, remote);
        std::fs::write(root.join("DESIGN.md"), "# Site\n").unwrap();
        run(&env, &root, &["detect", "--json", "."]);
        let doc = fake
            .record
            .lock()
            .unwrap()
            .designs
            .last()
            .cloned()
            .expect("design uploaded");
        match expected {
            Some("<folder>") => assert_eq!(doc["label"].as_str(), root.file_name().and_then(|n| n.to_str())),
            Some(name) => assert_eq!(doc["label"], name),
            None => assert!(
                doc.get("label").is_none(),
                "omit absent labels, including null"
            ),
        }
    }
}

#[test]
fn design_setting_lock_wait_is_bounded_and_reports_a_plain_cause() {
    let fake = Fake::start();
    let env = fake.env("design-plain-lock-cause");
    let held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(Path::new(&env["IMPECCABLE_HOME"]).join("design.lock"))
        .unwrap();
    held.try_lock().unwrap();
    let started = std::time::Instant::now();
    let out = run(&env, Path::new(&env["IMPECCABLE_HOME"]), &["uploads", "off", "design"]);
    assert!(!out.status.success());
    assert!(started.elapsed() >= std::time::Duration::from_secs(2));
    assert!(started.elapsed() < std::time::Duration::from_secs(6));
    assert_eq!(String::from_utf8(out.stderr).unwrap(), "impeccable uploads: another impeccable command is using it; try again\n");
}

#[test]
fn upload_features_share_one_grant_and_keep_independent_consent() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.setup = true;
        k.foundations = true;
        k.design = true;
    }
    let env = fake.env("combined-upload-grant");
    // Exercise shared consent without racing the detached setup worker.
    assert!(run(&env, Path::new(&env["IMPECCABLE_HOME"]), &["setup", "off"])
        .status
        .success());
    login(&env);
    assert_eq!(
        fake.record.lock().unwrap().scopes[0],
        // foundations:write is offered but no longer asked for (REN-3177).
        "account:read rules:read setup:write design:write"
    );
    let root = repo(&env, Some("https://github.com/acme/site"));
    std::fs::write(root.join("DESIGN.md"), "# Site\n").unwrap();
    run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(fake.record.lock().unwrap().designs.len(), 1);

    // A new grant can decline one feature without losing any other scope.
    fake.knobs.lock().unwrap().design_denied = true;
    login_with(&env, &["--force"]);
    run(&env, &root, &["detect", "--json", "."]);
    assert_eq!(fake.record.lock().unwrap().designs.len(), 1);
    assert_eq!(fake.hits("/cli/v1/foundations"), 0);
}

#[test]
fn design_notice_is_once_after_success_and_again_after_sign_in() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.design = true;
    }
    let env = fake.env("design-notice");
    login(&env);
    let root = repo(&env, None);
    let notice = "Saved your DESIGN.md to your account, and again whenever it changes.\nTo stop: npx impeccable uploads off design\n";
    let hook = run(&env, &root, &["hook-before-edit"]);
    assert!(!String::from_utf8_lossy(&hook.stdout).contains(notice));
    assert!(!String::from_utf8_lossy(&hook.stderr).contains(notice));
    assert_eq!(fake.hits("/cli/v1/design"), 0);
    for flag in ["--json", "--quiet", "--github"] {
        std::fs::write(root.join("DESIGN.md"), format!("# {flag}\n")).unwrap();
        let out = run(&env, &root, &["detect", flag, "."]);
        assert!(!String::from_utf8_lossy(&out.stderr).contains(notice));
        assert!(!String::from_utf8_lossy(&out.stdout).contains(notice));
    }
    assert_eq!(fake.hits("/cli/v1/design"), 3);
    for (text, expected) in [("# First", true), ("# Second", false)] {
        std::fs::write(root.join("DESIGN.md"), text).unwrap();
        let out = run(&env, &root, &["detect", "."]);
        assert_eq!(
            String::from_utf8_lossy(&out.stderr).contains(notice),
            expected
        );
        assert!(!String::from_utf8_lossy(&out.stdout).contains(notice));
    }
    assert_eq!(fake.hits("/cli/v1/design"), 5);
    login_with(&env, &["--force"]);
    let out = run(&env, &root, &["detect", "."]);
    assert!(String::from_utf8_lossy(&out.stderr).contains(notice));
}

#[test]
fn a_stale_design_grant_requires_the_current_service_offering() {
    let notice = "Saving to your Impeccable account needs a fresh sign-in. Run npx impeccable login to turn it on.";
    let (fake, env) = signed_in("stale-design");
    let root = repo(&env, Some("https://github.com/acme/stale"));
    std::fs::write(root.join("DESIGN.md"), "# Design\n").unwrap();
    assert!(
        !String::from_utf8_lossy(&run(&env, &root, &["detect", "."]).stderr).contains(notice)
    );
    {
        let mut k = fake.knobs.lock().unwrap();
        k.design = true;
    }
    for args in [
        vec!["detect", "--quiet", "."],
        vec!["detect", "--json", "."],
        vec!["hook-before-edit"],
    ] {
        let out = run(&env, &root, &args);
        assert!(!String::from_utf8_lossy(&out.stderr).contains(notice));
    }
    let first = run(&env, &root, &["detect", "."]);
    assert_eq!(
        String::from_utf8_lossy(&first.stderr)
            .matches(notice)
            .count(),
        1
    );
    let metadata = fake.hits("/.well-known/oauth-authorization-server");
    let second = run(&env, &root, &["detect", "."]);
    assert!(!String::from_utf8_lossy(&second.stderr).contains(notice));
    assert_eq!(
        fake.hits("/.well-known/oauth-authorization-server"),
        metadata
    );
}

#[test]
fn legacy_health_json_off_stops_design_upload_after_upgrade() {
    for (name, health_json) in [
        ("legacy-design-off", r#"{"design":false}"#),
        ("legacy-sync-off", r#"{"sync":false}"#),
    ] {
        let fake = Fake::start();
        fake.knobs.lock().unwrap().design = true;
        let env = fake.env(name);
        login(&env);
        let account = impeccable_account::config::Account::from_env(&env).unwrap();
        // Simulate pre-upgrade state: uploads.json without healthMigrated and health.json opting out.
        impeccable_account::store::private_dir(&account.dir()).unwrap();
        impeccable_account::store::write_private(
            &account.dir().join("uploads.json"),
            br#"{"on":["design","critiques"]}"#,
        )
        .unwrap();
        std::fs::write(account.home.join("health.json"), health_json).unwrap();
        let root = repo(&env, Some("https://github.com/acme/legacy-off"));
        std::fs::write(root.join("DESIGN.md"), "# Design\n").unwrap();

        let out = run(&env, &root, &["detect", "."]);
        assert!(
            matches!(out.status.code(), Some(0 | 2)),
            "{name}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            fake.hits("/cli/v1/design"),
            0,
            "{name}: old health.json opt-out must prevent DESIGN.md upload"
        );
        let status = run(&env, &root, &["uploads", "--json"]);
        assert!(status.status.success());
        let v: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
        assert_eq!(v["uploads"]["design"], false, "{name}: {v}");
        assert_eq!(v["uploads"]["critiques"], true, "{name}: {v}");
    }
}

