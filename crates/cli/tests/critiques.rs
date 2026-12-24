#[path = "../../account/tests/support/fake.rs"]
mod fake;
use fake::{browser, Fake};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// `env` without the loaded-runner knob, for a command that measures the real
/// two-second upload budget: the knob lifts that budget (and git's deadline) so
/// ordinary uploads land on a slow runner, which these commands must not see (REN-2190).
fn real_budget(env: &HashMap<String, String>) -> HashMap<String, String> {
    let mut env = env.clone();
    env.remove("IMPECCABLE_TEST_GIT_DEADLINE_MS");
    env
}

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
    let args: Vec<&str> = ["login", "--no-browser"].iter().chain(extra).copied().collect();
    let mut child = impeccable(
        env,
        Path::new(&env["IMPECCABLE_HOME"]),
        &args,
    )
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
    // The person's yes to every upload kind for this sign-in, saved after sign-in completes.
    consent(env);
}

const META: &str = r#"{"target":"Pricing","total_score":24,"max_score":32,"na_heuristics":"7,10","p0_count":1,"p1_count":2,"p2_count":3,"p3_count":4,"title":"Pricing plans","heuristics":[{"n":1,"score":4},{"n":2,"score":3},{"n":3,"score":3},{"n":4,"score":3},{"n":5,"score":3},{"n":6,"score":3},{"n":8,"score":2},{"n":9,"score":3}]}"#;
fn write(env: &HashMap<String, String>, root: &Path) -> Output {
    impeccable(
        env,
        root,
        &["critique-storage", "write", "pricing", "report.md"],
    )
    .env("IMPECCABLE_CRITIQUE_META", META)
    .output()
    .unwrap()
}
/// The line a save printed after the report's path, if any.
fn said(out: &Output) -> String {
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut lines = text.lines();
    assert!(Path::new(lines.next().unwrap_or("").trim()).is_file(), "{text}");
    lines.collect::<Vec<_>>().join("\n")
}
fn setup(name: &str) -> (Fake, HashMap<String, String>) {
    let fake = Fake::start();
    fake.knobs.lock().unwrap().critiques = true;
    let env = fake.env(name);
    login(&env);
    std::fs::write(
        Path::new(&env["IMPECCABLE_HOME"]).join("report.md"),
        "# Report
Crowded header.",
    )
    .unwrap();
    (fake, env)
}
#[test]
fn only_new_reports_upload_and_explicit_off_wins() {
    let (fake, env) = setup("critique-flow");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    impeccable(&env, root, &["critiques", "off"])
        .output()
        .unwrap();
    let first = write(&env, root);
    assert!(first.status.success());
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);
    assert!(impeccable(&env, root, &["critiques", "on"])
        .output()
        .unwrap()
        .status
        .success());
    let next = write(&env, root);
    assert!(next.status.success());
    assert_eq!(next.stderr, first.stderr);
    let bodies = fake.record.lock().unwrap().critiques.clone();
    assert_eq!(bodies.len(), 1);
    let b = &bodies[0];
    assert_eq!(b["target"], "Pricing");
    assert_eq!(b["score"], serde_json::json!({"total":24,"max":32}));
    assert_eq!(b["na"], serde_json::json!([7, 10]));
    assert_eq!(b["title"], "Pricing plans");
    assert_eq!(b["heuristics"], serde_json::json!([
        {"n":1,"score":4}, {"n":2,"score":3}, {"n":3,"score":3}, {"n":4,"score":3}, {"n":5,"score":3},
        {"n":6,"score":3}, {"n":7,"score":null}, {"n":8,"score":2}, {"n":9,"score":3}, {"n":10,"score":null}
    ]));
    assert_eq!(
        b["counts"],
        serde_json::json!({"p0":1,"p1":2,"p2":3,"p3":4})
    );
    assert_eq!(
        b["body"],
        "# Report
Crowded header.
"
    );
    assert!(b.get("label").is_none());
    assert_eq!(b.as_object().unwrap().len(), 10);
    impeccable(&env, root, &["critique-storage", "latest", "pricing"])
        .output()
        .unwrap();
    impeccable(&env, root, &["hook-before-edit"])
        .output()
        .unwrap();
    assert_eq!(fake.hits("/cli/v1/critiques"), 1);
    impeccable(&env, root, &["critiques", "forget"])
        .output()
        .unwrap();
    assert_eq!(fake.hits("/cli/v1/critiques/forget"), 1);
    write(&env, root);
    assert_eq!(fake.hits("/cli/v1/critiques"), 1);
}
#[test]
fn gates_and_service_failures_preserve_the_saved_report() {
    let (fake, env) = setup("critique-gates");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    assert!(impeccable(&env, root, &["critiques", "on"])
        .output()
        .unwrap()
        .status
        .success());
    let mut ci = env.clone();
    ci.insert("CI".into(), "1".into());
    assert_eq!(said(&write(&ci, root)), "");
    std::fs::create_dir_all(root.join(".impeccable")).unwrap();
    std::fs::write(
        root.join(".impeccable/config.json"),
        r#"{"reports":{"enabled":false}}"#,
    )
    .unwrap();
    write(&env, root);
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);
    std::fs::write(
        root.join(".impeccable/config.json"),
        r#"{"reports":{"enabled":true}}"#,
    )
    .unwrap();
    // Every refusal keeps the report and says why in one line, with the fix.
    for (status, reason) in [
        (401, &*format!("your sign-in expired; sign in again with {}", impeccable_account::login_command(&env))),
        (403, &*format!("this sign-in can't save critiques; sign in again with {}", impeccable_account::login_command(&env))),
        (409, "it was made before you deleted your critique history"),
        (429, "you've reached the upload limit (10 a minute, 200 a day); run it again later to save it"),
        (404, "Impeccable had a problem; the report is saved locally. Run it again to save it."),
        (500, "Impeccable had a problem; the report is saved locally. Run it again to save it."),
    ] {
        fake.route("POST", "/cli/v1/critiques", status, vec![], "{}");
        let out = write(&env, root);
        assert!(out.status.success());
        assert!(out.stderr.is_empty());
        assert_eq!(said(&out), format!("Not saved to Impeccable: {reason}"), "HTTP {status}");
    }
    let gate = fake.hold("/cli/v1/critiques");
    let start = std::time::Instant::now();
    let out = write(&real_budget(&env), root);
    gate.open();
    assert!(out.status.success());
    assert!(start.elapsed() < std::time::Duration::from_secs(14));
    assert!(said(&out).starts_with("Not saved to Impeccable: "), "{}", said(&out));
}
#[test]
fn sign_in_requests_only_advertised_scopes_and_a_declined_scope_sends_nothing() {
    let fake = Fake::start();
    login(&fake.env("critique-scope-off"));
    fake.knobs.lock().unwrap().critiques = true;
    fake.knobs.lock().unwrap().critiques_denied = true;
    let env = fake.env("critique-scope-denied");
    login(&env);
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    std::fs::write(root.join("report.md"), "Report").unwrap();
    assert!(impeccable(&env, root, &["critiques", "on"])
        .output()
        .unwrap()
        .status
        .success());
    write(&env, root);
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);
    assert_eq!(
        fake.record.lock().unwrap().scopes,
        vec![
            "account:read rules:read",
            "account:read rules:read critiques:write"
        ]
    );
}

#[test]
fn native_reports_use_the_same_repo_key_from_subdirectories() {
    let (fake, env) = setup("critique-native");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    assert!(impeccable(&env, root, &["critiques", "on"])
        .output()
        .unwrap()
        .status
        .success());
    for args in [
        vec!["init", "-q"],
        vec!["remote", "add", "origin", "git@GitHub.com:acme/native.git"],
    ] {
        assert!(Command::new("git")
            .args(args)
            .current_dir(root)
            .status()
            .unwrap()
            .success());
    }
    std::fs::write(
        root.join("PRODUCT.md"),
        "# Product

## Platform

ios
",
    )
    .unwrap();
    std::fs::create_dir(root.join("sub")).unwrap();
    std::fs::copy(root.join("report.md"), root.join("sub/report.md")).unwrap();
    assert!(write(&env, &root.join("sub")).status.success());
    let r = fake.record.lock().unwrap();
    assert_eq!(r.critiques.len(), 1);
    use sha2::Digest;
    assert_eq!(
        r.critiques[0]["repoKey"],
        format!(
            "{:x}",
            sha2::Sha256::digest(b"https://github.com/acme/native")
        )
    );
}

#[test]
fn a_single_na_index_survives_the_saved_frontmatter_parser() {
    let (fake, env) = setup("critique-single-na");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    assert!(impeccable(&env, root, &["critiques", "on"])
        .output()
        .unwrap()
        .status
        .success());
    let out = impeccable(&env, root, &["critique-storage", "write", "pricing", "report.md"])
        .env("IMPECCABLE_CRITIQUE_META", r#"{"target":"Pricing","total_score":24,"max_score":36,"na_heuristics":"7","p0_count":0,"p1_count":0}"#).output().unwrap();
    assert!(out.status.success());
    let r = fake.record.lock().unwrap();
    assert_eq!(r.critiques.len(), 1);
    assert_eq!(r.critiques[0]["na"], serde_json::json!([7]));
}

#[test]
fn review_numeric_target_keeps_its_original_spelling() {
    let (fake, env) = setup("critique-numeric-target");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    assert!(impeccable(&env, root, &["critiques", "on"])
        .output()
        .unwrap()
        .status
        .success());
    let meta = META.replace("Pricing", "00404");
    let out = impeccable(
        &env,
        root,
        &["critique-storage", "write", "pricing", "report.md"],
    )
    .env("IMPECCABLE_CRITIQUE_META", meta)
    .output()
    .unwrap();
    assert!(out.status.success());
    let r = fake.record.lock().unwrap();
    assert_eq!(r.critiques.len(), 1);
    assert_eq!(r.critiques[0]["target"], "00404");
}

#[test]
fn optional_metadata_is_cleaned_without_losing_the_upload() {
    let (fake, env) = setup("critique-optional-metadata");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    let title = format!("  Plans\t \n\u{200e}{}\0  ", "界".repeat(200));
    for (title, expected) in [
        (title, Some(format!("Plans {}", "界".repeat(114)))),
        (" \0\u{200d} \n".into(), None),
    ] {
        let mut meta: serde_json::Value = serde_json::from_str(META).unwrap();
        meta["title"] = title.into();
        meta["heuristics"] = serde_json::json!([
            {"n":1,"score":4}, {"n":0,"score":2}, {"n":2,"score":5},
            {"n":3,"score":"2"}, {"n":4.5,"score":2}, null,
            {"n":1,"score":2}, {"n":9,"score":0}
        ]);
        meta["p2_count"] = (-1).into();
        meta["p3_count"] = 101.into();
        let out = impeccable(&env, root, &["critique-storage", "write", "pricing", "report.md"])
            .env("IMPECCABLE_CRITIQUE_META", meta.to_string()).output().unwrap();
        assert!(out.status.success());
        let records = fake.record.lock().unwrap();
        let b = records.critiques.last().expect("upload landed");
        assert_eq!(b.get("title").and_then(|v| v.as_str()), expected.as_deref());
        // A partial list keeps the upload and leaves the panel out.
        assert!(b["heuristics"].is_null());
        assert!(b["counts"]["p2"].is_null());
        assert!(b["counts"]["p3"].is_null());
        let path = String::from_utf8_lossy(&out.stdout).lines().next().unwrap().to_string();
        let saved = std::fs::read_to_string(path).unwrap();
        let front = impeccable_context::critique_storage::parse_frontmatter(&saved);
        assert_eq!(front.get("title").and_then(|v| v.as_str()), expected.as_deref());
        assert_eq!(front["heuristics"], serde_json::json!([{"n":1,"score":4},{"n":9,"score":0}]));
        assert!(!front.contains_key("p2_count"));
        assert!(!front.contains_key("p3_count"));
    }
    assert_eq!(fake.hits("/cli/v1/critiques"), 2);
}

#[test]
fn unsafe_or_oversized_inputs_are_not_saved_or_uploaded() {
    let (fake, env) = setup("critique-input-boundary");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    impeccable(&env, root, &["critiques", "on"])
        .output()
        .unwrap();
    std::fs::write(root.join("report.md"), vec![b'x'; 65537]).unwrap();
    assert!(!write(&env, root).status.success());
    #[cfg(unix)]
    {
        std::fs::remove_file(root.join("report.md")).unwrap();
        let outside =
            std::env::temp_dir().join(format!("critique-outside-{}.md", std::process::id()));
        std::fs::write(&outside, "External temporary report").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("report.md")).unwrap();
        assert!(!write(&env, root).status.success());
        std::fs::remove_file(root.join("report.md")).unwrap();
        let out = impeccable(
            &env,
            root,
            &[
                "critique-storage",
                "write",
                "pricing",
                outside.to_str().unwrap(),
            ],
        )
        .env("IMPECCABLE_CRITIQUE_META", META)
        .output()
        .unwrap();
        std::fs::remove_file(outside).unwrap();
        assert!(out.status.success());
        assert_eq!(fake.hits("/cli/v1/critiques"), 1);
    }
}

#[test]
fn multiline_metadata_never_becomes_report_body() {
    let (fake, env) = setup("critique-multiline");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    impeccable(&env, root, &["critiques", "on"])
        .output()
        .unwrap();
    let mut meta: serde_json::Value = serde_json::from_str(META).unwrap();
    meta["notes"] = "Internal notes\n---\nprivate context".into();
    meta["list_notes"] = serde_json::json!(["one\n---\nprivate", "two"]);
    let out = impeccable(
        &env,
        root,
        &["critique-storage", "write", "pricing", "report.md"],
    )
    .env("IMPECCABLE_CRITIQUE_META", meta.to_string())
    .output()
    .unwrap();
    assert!(out.status.success());
    let saved = std::fs::read_to_string(
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .next()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        impeccable_context::critique_storage::parse_frontmatter(&saved)["notes"],
        meta["notes"]
    );
    assert_eq!(
        impeccable_context::critique_storage::parse_frontmatter(&saved)["list_notes"],
        "one\n---\nprivate,two"
    );
    assert!(saved.contains(r#"notes: "Internal notes\n---\nprivate context""#));
    assert_eq!(
        fake.record.lock().unwrap().critiques[0]["body"],
        "# Report\nCrowded header.\n"
    );
}

#[test]
fn encoded_requests_over_the_server_limit_are_skipped() {
    let (fake, env) = setup("critique-json-size");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    impeccable(&env, root, &["critiques", "on"])
        .output()
        .unwrap();
    std::fs::write(root.join("report.md"), "\\".repeat(50000)).unwrap();
    assert!(write(&env, root).status.success());
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);
}

#[test]
fn forget_404_leaves_sync_off_and_reports_unconfirmed_deletion() {
    let (fake, env) = setup("critique-forget-unconfirmed");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    impeccable(&env, root, &["critiques", "on"])
        .output()
        .unwrap();
    fake.knobs.lock().unwrap().critiques = false;
    let out = impeccable(&env, root, &["critiques", "forget"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr)
        .contains("deleting your history couldn't be confirmed"));
    fake.knobs.lock().unwrap().critiques = true;
    write(&env, root);
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);
}

#[test]
fn off_and_forget_wait_for_an_admitted_upload_to_finish() {
    for choice in ["off", "forget"] {
        let (fake, env) = setup(&format!("critique-{choice}-lock"));
        let root = Path::new(&env["IMPECCABLE_HOME"]);
        impeccable(&env, root, &["critiques", "on"])
            .output()
            .unwrap();
        let gate = fake.hold("/cli/v1/critiques");
        let mut upload = impeccable(
            &env,
            root,
            &["critique-storage", "write", "pricing", "report.md"],
        )
        .env("IMPECCABLE_CRITIQUE_META", META)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
        fake.wait_for_hits("/cli/v1/critiques", 1);
        let mut off = impeccable(&env, root, &["critiques", choice])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(150));
        let waited = off.try_wait().unwrap().is_none();
        gate.open();
        assert!(upload.wait().unwrap().success());
        assert!(off.wait().unwrap().success());
        assert!(
            waited,
            "{choice} returned while the uploader still held admission"
        );
        write(&env, root);
        assert_eq!(fake.hits("/cli/v1/critiques"), 1);
    }
}

#[test]
fn expired_tokens_are_renewed_without_abandoning_rotation() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.critiques = true;
        k.access_ttl = 0;
    }
    let env = fake.env("critique-renewal");
    login(&env);
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    std::fs::write(root.join("report.md"), "Report").unwrap();
    impeccable(&env, root, &["critiques", "on"])
        .output()
        .unwrap();
    fake.knobs.lock().unwrap().access_ttl = 900;
    let before = fake.hits("/oauth/token");
    let gate = fake.hold("/oauth/token");
    let start = std::time::Instant::now();
    assert!(write(&real_budget(&env), root).status.success());
    assert!(start.elapsed() < std::time::Duration::from_secs(4));
    let refreshed = fake.hits("/oauth/token") > before;
    gate.open();
    assert!(refreshed, "the expired token was never renewed");
    // whoami waits for refresh persistence under the ordinary lifecycle lock.
    assert!(impeccable(&env, root, &["whoami", "--json"])
        .output()
        .unwrap()
        .status
        .success());
    assert!(write(&env, root).status.success());
    assert_eq!(fake.hits("/cli/v1/critiques"), 1);
}

#[test]
fn quick_renewal_uploads_the_same_report_and_a_busy_lifecycle_lock_skips_it() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.critiques = true;
        k.access_ttl = 0;
    }
    let env = fake.env("critique-quick-renewal");
    login(&env);
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    std::fs::write(root.join("report.md"), "Report").unwrap();
    impeccable(&env, root, &["critiques", "on"])
        .output()
        .unwrap();
    fake.knobs.lock().unwrap().access_ttl = 900;
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    let store = impeccable_account::store::Store::new(&account);
    let held = store.lock_for(std::time::Duration::ZERO).unwrap();
    let before = fake.hits("/oauth/token");
    let start = std::time::Instant::now();
    assert!(write(&real_budget(&env), root).status.success());
    assert!(start.elapsed() < std::time::Duration::from_secs(4));
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);
    assert_eq!(fake.hits("/oauth/token"), before);
    drop(held);
    assert!(write(&env, root).status.success());
    assert_eq!(fake.hits("/cli/v1/critiques"), 1);
}

#[test]
fn a_busy_admission_lock_is_bounded_and_never_claims_an_optout() {
    let (fake, env) = setup("critique-busy-admission");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    impeccable(&env, root, &["critiques", "on"])
        .output()
        .unwrap();
    let held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("critiques.lock"))
        .unwrap();
    held.try_lock().unwrap();
    assert!(write(&env, root).status.success());
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);
    let start = std::time::Instant::now();
    let out = impeccable(&env, root, &["critiques", "off"])
        .output()
        .unwrap();
    assert!(start.elapsed() < std::time::Duration::from_secs(9));
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("couldn't save the setting"));
    drop(held);
    assert!(write(&env, root).status.success());
    assert_eq!(fake.hits("/cli/v1/critiques"), 1);
}

#[test]
fn invalid_service_settings_never_prevent_local_optout() {
    let (_fake, env) = setup("critique-invalid-service-optout");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    let mut invalid = env.clone();
    invalid.insert("IMPECCABLE_ACCOUNT_URL".into(), "not an origin".into());
    for choice in ["off", "forget"] {
        impeccable(&env, root, &["critiques", "on"])
            .output()
            .unwrap();
        let out = impeccable(&invalid, root, &["critiques", choice])
            .output()
            .unwrap();
        if choice == "off" {
            assert!(out.status.success());
        } else {
            assert!(!out.status.success());
            assert!(String::from_utf8_lossy(&out.stderr)
                .contains("deleting your history couldn't be confirmed"));
        }
        let status = impeccable(&env, root, &["critiques", "status"])
            .output()
            .unwrap();
        assert_eq!(status.stdout, b"Critique sync: off.\n");
    }
}

#[test]
fn repo_labels_use_the_remote_or_folder_name_and_are_omitted_when_invalid() {
    for (name, remote, expected) in [
        (
            "named",
            Some("git@GitHub.com:acme/remote-repo.git"),
            Some("remote-repo"),
        ),
        // No remote: the folder's name (Paul, REN-2028).
        ("local", None, Some("<folder>")),
        ("invalid", Some("git@github.com:acme/bad\\name.git"), None),
    ] {
        let (fake, env) = setup(&format!("critique-label-{name}"));
        let root = Path::new(&env["IMPECCABLE_HOME"]);
        assert!(Command::new("git")
            .args(["init", "-q"])
            .current_dir(root)
            .status()
            .unwrap()
            .success());
        if let Some(remote) = remote {
            assert!(Command::new("git")
                .args(["remote", "add", "origin", remote])
                .current_dir(root)
                .status()
                .unwrap()
                .success());
        }
        impeccable(&env, root, &["critiques", "on"])
            .output()
            .unwrap();
        assert!(write(&env, root).status.success());
        let record = fake.record.lock().unwrap();
        assert_eq!(record.critiques.len(), 1);
        let body = &record.critiques[0];
        assert!(body["repoKey"].as_str().is_some());
        let expected = if expected == Some("<folder>") { root.file_name().and_then(|n| n.to_str()) } else { expected };
        assert_eq!(
            body.get("label").and_then(serde_json::Value::as_str),
            expected
        );
        if expected.is_none() {
            assert!(body.get("label").is_none());
        }
        // Never the folder a repository sits in (REN-2530).
        assert!(body.get("place").is_none(), "{body}");
    }
}

#[test]
fn the_service_accepts_optional_labels_only_with_repo_keys() {
    use impeccable_account::{
        config::Account,
        http::ApiError,
        session::{Session, SessionError},
    };
    let (fake, env) = setup("critique-label-contract");
    let mut session = Session::load(&Account::from_env(&env).unwrap()).unwrap();
    let url = format!("{}/cli/v1/critiques", fake.url);
    let mut body = serde_json::json!({
        "version": 1, "critiqueId": "00000000-0000-4000-8000-000000000001",
        "createdAt": impeccable_context::util::iso_now(), "target": "Pricing",
        "score": {"total": 24, "max": 40}, "na": [], "counts": {"p0": 0, "p1": 0}, "body": "Report"
    });
    for label in [
        serde_json::Value::Null,
        serde_json::json!("repo"),
        serde_json::json!("  repo  "),
        serde_json::json!("repo\\secret"),
        serde_json::json!("\tname"),
        serde_json::json!("\u{FEFF}name"),
        serde_json::json!("a\u{E0001}b"),
        serde_json::json!("x".repeat(101)),
        serde_json::json!("   "),
        serde_json::json!(7),
    ] {
        for key in [serde_json::Value::Null, serde_json::json!("a".repeat(64))] {
            body["label"] = label.clone();
            body["repoKey"] = key.clone();
            let allowed = label.is_null()
                || (!key.is_null() && ["repo", "  repo  "].contains(&label.as_str().unwrap_or("")));
            let result = session.call(|client, token| client.post_json(&url, token, body.clone()));
            if allowed {
                assert!(result.is_ok(), "{label:?}: {result:?}");
            } else {
                assert!(matches!(
                    result,
                    Err(SessionError::Api(ApiError::Status { status: 400, .. }))
                ));
            }
        }
    }
}

#[test]
fn every_save_links_its_critique_without_leaking_to_machine_output() {
    let (fake, env) = setup("critique-notice");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    let hook = impeccable(&env, root, &["hook-before-edit"])
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&hook.stdout).contains("Impeccable:"));
    assert!(!String::from_utf8_lossy(&hook.stderr).contains("Impeccable:"));
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);
    for flag in ["--json", "--quiet", "--github"] {
        let out = impeccable(
            &env,
            root,
            &["critique-storage", "write", "pricing", "report.md", flag],
        )
        .env("IMPECCABLE_CRITIQUE_META", META)
        .output()
        .unwrap();
        assert!(out.status.success());
        assert!(!String::from_utf8_lossy(&out.stdout).contains("Impeccable:"));
        assert!(out.stderr.is_empty());
    }
    let before = fake.hits("/cli/v1/critiques");
    assert_eq!(before, 3);
    let page = |n: usize| {
        format!(
            "Saved to Impeccable: {}/app/-/critiques?report=fake{n}",
            fake.url
        )
    };
    let first = write(&env, root);
    assert!(first.status.success());
    assert_eq!(said(&first), page(4));
    assert!(first.stderr.is_empty());
    assert_eq!(said(&write(&env, root)), page(5));
    assert_eq!(fake.hits("/cli/v1/critiques"), before + 2);
    login_with(&env, &["--force"]);
    assert_eq!(said(&write(&env, root)), page(6));
    // A service that answers without a link (its critiques page off) still says it saved.
    fake.route(
        "POST",
        "/cli/v1/critiques",
        200,
        vec![],
        r#"{"outcome":"recorded"}"#,
    );
    assert_eq!(said(&write(&env, root)), "Saved to Impeccable.");
}

// Catches (REN-3177): a free, signed-out critique save followed by a Pro or sign-in pitch, even with sign-in open.
#[test]
fn signed_out_saves_say_nothing_about_pro_or_signing_in() {
    let fake = Fake::start();
    let env = fake.env("critique-signed-out");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    std::fs::create_dir_all(root).unwrap();
    std::fs::write(root.join("report.md"), "# Report\nCrowded header.").unwrap();
    let out = write(&env, root);
    assert!(out.status.success());
    assert_eq!(said(&out), "");
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);
}

const STALE_NOTICE: &str = "Saving to your Impeccable account needs a fresh sign-in. Run ";

#[test]
fn stale_sign_in_notice_is_shared_and_status_checks_current_offerings() {
    let fake = Fake::start();
    let env = fake.env("stale-shared");
    login(&env);
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    std::fs::write(root.join("report.md"), "Report").unwrap();
    let metadata = "/.well-known/oauth-authorization-server";
    let before = fake.hits(metadata);
    // A service that does not offer the scope keeps the existing status.
    assert!(!String::from_utf8_lossy(&write(&env, root).stderr).contains(STALE_NOTICE));
    let status = impeccable(&env, root, &["critiques", "status"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&status.stdout),
        "Critique sync: on.\n"
    );
    assert!(fake.hits(metadata) > before);
    {
        let mut k = fake.knobs.lock().unwrap();
        k.critiques = true;
        k.setup = true;
    }
    for flag in ["--quiet", "--json"] {
        let out = impeccable(
            &env,
            root,
            &["critique-storage", "write", "pricing", "report.md", flag],
        )
        .env("IMPECCABLE_CRITIQUE_META", META)
        .output()
        .unwrap();
        assert!(!String::from_utf8_lossy(&out.stderr).contains(STALE_NOTICE));
    }
    // A quiet save said nothing, so the shared notice is still owed.
    let owed = |root: &Path| {
        std::fs::read_dir(root.join("account"))
            .into_iter()
            .flatten()
            .flatten()
            .flat_map(|d| std::fs::read_dir(d.path()).into_iter().flatten().flatten())
            .all(|f| !f.file_name().to_string_lossy().starts_with("stale-grant-notice-"))
    };
    assert!(owed(root));
    let hook = impeccable(&env, root, &["hook-before-edit"])
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&hook.stderr).contains(STALE_NOTICE));
    // Once the service offers the scope, each save says why it wasn't saved.
    let cant = format!("Not saved to Impeccable: this sign-in can't save critiques; sign in again with {}", impeccable_account::login_command(&env));
    let out = write(&env, root);
    assert!(out.stderr.is_empty());
    assert_eq!(said(&out), cant);
    let before = fake.hits(metadata);
    let out = write(&env, root);
    assert!(out.stderr.is_empty());
    assert_eq!(said(&out), cant);
    assert_eq!(fake.hits(metadata), before);
    for (args, expected) in [
        (
            vec!["critiques", "status"],
            &*format!("Critique sync: on, but this sign-in can't save yet. Run {}.\n", impeccable_account::login_command(&env)),
        ),
        (
            vec!["setup", "status"],
            "Setup status: on, but this sign-in can't save yet. Run npx impeccable@latest login.\n",
        ),
    ] {
        let out = impeccable(&env, root, &args).output().unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
    }
    login(&env);
    let before = fake.hits(metadata);
    for args in [
        vec!["critiques", "status"],
        vec!["setup", "status"],
    ] {
        let out = impeccable(&env, root, &args).output().unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains(": on."));
    }
    assert!(!String::from_utf8_lossy(&write(&env, root).stderr).contains(STALE_NOTICE));
    assert_eq!(fake.hits(metadata), before);
}

#[test]
fn unavailable_metadata_keeps_plain_status_and_leaves_notice_owed() {
    let fake = Fake::start();
    let env = fake.env("stale-metadata-failure");
    login(&env);
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    std::fs::write(root.join("report.md"), "Report").unwrap();
    fake.knobs.lock().unwrap().critiques = true;
    fake.route(
        "GET",
        "/.well-known/oauth-authorization-server",
        500,
        vec![],
        "{}",
    );
    assert!(!String::from_utf8_lossy(&write(&env, root).stderr).contains(STALE_NOTICE));
    let out = impeccable(&env, root, &["critiques", "status"])
        .output()
        .unwrap();
    assert_eq!(out.stdout, b"Critique sync: on.\n");
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    let state = impeccable_account::store::Store::new(&account)
        .state()
        .unwrap();
    assert!(!account
        .dir()
        .join(format!("stale-grant-notice-{}", state.login))
        .exists());
}

// Catches an audit saved but never uploaded, uploaded unmarked (it would read as a critique out of 40), one whose
// score cannot be an audit's reaching the account, or a linked file uploaded as an audit.
#[test]
fn a_saved_audit_uploads_marked_as_an_audit() {
    let (fake, env) = setup("audit-upload");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    assert!(impeccable(&env, root, &["critiques", "on"]).output().unwrap().status.success());
    let audit = |meta: &str| {
        impeccable(&env, root, &["audit-storage", "write", ".", "report.md"])
            .env("IMPECCABLE_REPORT_META", meta)
            .output()
            .unwrap()
    };
    let out = audit(r#"{"target":".","total_score":14,"max_score":20,"p0_count":0,"p1_count":2,"p2_count":3,"p3_count":1}"#);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("audit"));
    assert!(audit(r#"{"target":".","total_score":30,"max_score":40,"p0_count":0,"p1_count":0}"#).status.success());
    // An audit uploads now, so a link in place of its report is refused as a critique's is.
    #[cfg(unix)]
    {
        let outside = std::env::temp_dir().join(format!("audit-outside-{}.md", std::process::id()));
        std::fs::write(&outside, "Not a report").unwrap();
        std::fs::remove_file(root.join("report.md")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("report.md")).unwrap();
        assert!(!audit(r#"{"target":".","total_score":14,"max_score":20,"p0_count":0,"p1_count":0}"#).status.success());
        std::fs::remove_file(outside).unwrap();
    }
    let r = fake.record.lock().unwrap();
    assert_eq!(r.critiques.len(), 1);
    let c = &r.critiques[0];
    assert_eq!((c["kind"].as_str(), c["score"]["max"].as_u64(), c["counts"]["p2"].as_u64()), (Some("audit"), Some(20), Some(3)));
    assert!(r.critiques.iter().all(|c| c["na"] == serde_json::json!([])));
}

#[test]
fn an_accepted_variant_records_the_prototype_once_and_never_when_opted_out() {
    let (fake, env) = setup("prototype-accept");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    let id = "ab12cd34";
    std::fs::write(
        root.join("index.html"),
        format!(
            "<!-- impeccable-variants-start {id} -->\n<div data-impeccable-variants=\"{id}\" data-impeccable-variant-count=\"3\" style=\"display: contents\">\n<div data-impeccable-variant=\"original\"><h1>Old</h1></div>\n<div data-impeccable-variant=\"1\"><h1>New</h1></div>\n</div>\n<!-- impeccable-variants-end {id} -->\n"
        ),
    )
    .unwrap();
    let sessions = root.join(".impeccable/live/sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    std::fs::write(
        sessions.join(format!("{id}.jsonl")),
        format!("{}\n", serde_json::json!({"seq": 1, "id": id, "type": "generate", "ts": "2026-11-16T10:00:00.000Z",
            "event": {"id": id, "type": "generate", "pageUrl": "http://localhost:5173/pricing?plan=pro#top", "count": 3}})),
    )
    .unwrap();
    let accept = || impeccable(&env, root, &["live-accept", "--id", id, "--variant", "1"]).output().unwrap();
    // Prototypes go under their own switch, with the critiques upload switch off.
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    impeccable_account::uploads::set_choice(&account, impeccable_account::uploads::Kind::Critiques, false).unwrap();
    // The accept's stdout stays one JSON result and nothing is said on stderr.
    let first = accept();
    assert!(first.status.success());
    let result: serde_json::Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(result["handled"], true);
    assert!(first.stderr.is_empty(), "{}", String::from_utf8_lossy(&first.stderr));
    // A replayed accept sends the same id, so the service counts it once.
    assert!(accept().status.success());
    let sent = fake.record.lock().unwrap().prototypes.clone();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["prototypeId"], sent[1]["prototypeId"]);
    assert_eq!((sent[0]["target"].as_str(), sent[0]["variants"].as_u64()), (Some("/pricing"), Some(3)));
    // Exactly these keys: no repoKey outside a repository, nothing of the variants.
    let mut keys: Vec<_> = sent[0].as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["createdAt", "prototypeId", "target", "variants"]);
    // The replay keeps the first accept's time.
    assert_eq!(sent[0]["createdAt"], sent[1]["createdAt"]);
    impeccable(&env, root, &["critiques", "off"]).output().unwrap();
    assert!(accept().status.success());
    assert_eq!(fake.hits("/cli/v1/prototypes"), 2);
    // An accept older than the service's one-day window sends nothing.
    impeccable(&env, root, &["critiques", "on"]).output().unwrap();
    let receipt = root.join(format!(".impeccable/live/accept-receipts/{id}.json"));
    let mut r: serde_json::Value = serde_json::from_slice(&std::fs::read(&receipt).unwrap()).unwrap();
    r["completedAt"] = "2026-01-01T00:00:00.000Z".into();
    std::fs::write(&receipt, r.to_string()).unwrap();
    assert!(accept().status.success());
    assert_eq!(fake.hits("/cli/v1/prototypes"), 2);
}

// The service's fake validates actual bytes, lengths, hashes and issued keys.
fn frame_page(mode: &'static str) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>, std::sync::Arc<std::sync::atomic::AtomicBool>, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    use std::sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/page", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let (seen, done) = (hits.clone(), stop.clone());
    let handle = std::thread::spawn(move || {
        while !done.load(Ordering::SeqCst) {
            match listener.accept() {
                // One thread per connection: Chrome opens spare connections that
                // send nothing, and the real request must not wait behind them.
                Ok((mut stream, _)) => { let seen = seen.clone(); std::thread::spawn(move || {
                    // An accepted socket inherits the listener's non-blocking mode on macOS.
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
                    let mut buf = [0; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let request = String::from_utf8_lossy(&buf[..n]);
                    if n == 0 {
                        return;
                    }
                    if request.starts_with("GET /page ") {
                        seen.fetch_add(1, Ordering::SeqCst);
                    }
                    if mode == "redirect" && request.starts_with("GET /page ") {
                        let _ = write!(stream, "HTTP/1.1 302 Found\r\nLocation: /signin\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    } else if mode == "error" && request.starts_with("GET /page ") {
                        let body = "<h1>Server error</h1>";
                        let _ = write!(stream, "HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                    } else {
                        let body = "<!doctype html><meta name=viewport content='width=device-width,initial-scale=1'><style>body{background:#fcfaf7;color:#222;font:24px sans-serif}</style><h1>Pricing</h1><p>Plans for everyone.</p>";
                        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                    }
                }); }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(std::time::Duration::from_millis(20)),
                Err(_) => break,
            }
        }
    });
    (url, hits, stop, handle)
}

fn check_frames(mode: &'static str) {
    let dropped = mode != "ok";
    use std::sync::atomic::Ordering;
    let (fake, mut env) = setup(&format!("frames-{mode}"));
    // Browser discovery uses the same environment in the detached worker.
    // Chrome on Windows also needs its profile folders to start.
    for key in ["IMPECCABLE_BROWSER", "PUPPETEER_EXECUTABLE_PATH", "CHROME_PATH", "PUPPETEER_DANGEROUS_NO_SANDBOX",
        "LOCALAPPDATA", "APPDATA", "USERPROFILE", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(v) = std::env::var(key) { env.insert(key.into(), v); }
    }
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    let (url, hits, stop, server) = frame_page(mode);
    let mut meta: serde_json::Value = serde_json::from_str(META).unwrap();
    meta["url"] = url.into();
    let out = impeccable(&env, root, &["critique-storage", "write", "pricing", "report.md"])
        .env("IMPECCABLE_CRITIQUE_META", meta.to_string()).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(said(&out).contains("Saved to Impeccable:"));
    assert!(fake.record.lock().unwrap().critiques[0].get("url").is_none());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(25);
    while std::time::Instant::now() < deadline {
        if !dropped && fake.record.lock().unwrap().captures.len() == 2 { break; }
        if dropped && hits.load(Ordering::SeqCst) >= 2 {
            // Both pages were seen; give a wrongly kept frame time to upload.
            std::thread::sleep(std::time::Duration::from_secs(3));
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    stop.store(true, Ordering::SeqCst);
    server.join().unwrap();
    let seen = hits.load(Ordering::SeqCst);
    assert!(seen >= 2, "worker navigated both viewports ({seen} page loads)");
    let record = fake.record.lock().unwrap();
    if dropped {
        assert!(record.captures.is_empty());
        assert_eq!(record.hits.get("/cli/v1/critiques/captures").copied().unwrap_or(0), 0);
    } else {
        assert_eq!(record.captures.len(), 2);
        for (c, viewport, width, height) in [
            (&record.captures[0], "desktop", 1440, 900),
            (&record.captures[1], "phone", 390, 844),
        ] {
            assert_eq!(c["viewport"], viewport);
            assert_eq!(c["width"], width);
            assert_eq!(c["height"], height);
            assert_eq!(c["label"], "Pricing plans");
        }
    }
}

/// One browser at a time: the page itself attaches both frames, and a
/// redirect elsewhere or an error page attaches none.
#[test]
fn a_critique_attaches_frames_only_of_the_page_itself() {
    if impeccable_browser::discovery::find_browser(&std::env::vars().collect()).is_err() {
        eprintln!("skip: no installed browser found");
        return;
    }
    for mode in ["ok", "redirect", "error"] {
        check_frames(mode);
    }
}

/// A critique of a checked-out pull request names its branch, commit and, when
/// the agent gave one, the pull request, so it files under it (REN-2377).
#[test]
fn a_critique_names_the_branch_commit_and_pull_request_it_ran_on() {
    let (fake, env) = setup("critique-pull");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    let git = |args: &[&str]| {
        let out = Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).current_dir(root).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    git(&["init", "-q"]);
    git(&["checkout", "-q", "-b", "ada/fix-nav"]);
    git(&["commit", "-q", "--allow-empty", "-m", "nav"]);
    let sha = git(&["rev-parse", "HEAD"]);
    impeccable(&env, root, &["critiques", "on"]).output().unwrap();
    let mut meta: serde_json::Value = serde_json::from_str(META).unwrap();
    meta["pr"] = "#134".into();
    let out = impeccable(&env, root, &["critique-storage", "write", "pricing", "report.md"])
        .env("IMPECCABLE_CRITIQUE_META", meta.to_string()).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    // Detached, with no pull request named: the commit alone.
    git(&["checkout", "-q", "--detach"]);
    std::fs::write(root.join("report.md"), "# Report\nCrowded header, again.").unwrap();
    assert!(write(&env, root).status.success());
    let record = fake.record.lock().unwrap();
    assert!(record.refused.is_empty(), "{:?}", record.refused);
    let [first, second] = &record.critiques[..] else { panic!("{:?}", record.critiques) };
    assert_eq!((first["headSha"].as_str(), first["branch"].as_str(), first["pr"].as_u64()), (Some(sha.as_str()), Some("ada/fix-nav"), Some(134)));
    assert_eq!(second["headSha"].as_str(), Some(sha.as_str()));
    assert!(second.get("branch").is_none() && second.get("pr").is_none(), "{second}");
}

#[test]
fn critique_write_never_hangs_on_stdin_and_critiques_on_enables_upload_consent() {
    let fake = Fake::start();
    fake.knobs.lock().unwrap().critiques = true;
    let env = fake.env("critique-explicit-on");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    std::fs::write(root.join("report.md"), "# Report\nCrowded header.\n").unwrap();
    // Sign in with only `setup` enabled (leaving `critiques` and `screenshots` off).
    let mut child = impeccable(&env, root, &["login", "--no-browser"])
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
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    impeccable_account::uploads::seed(&account, &[impeccable_account::uploads::Kind::Setup]);

    // Keeping stdin piped and open (never sending EOF or a line) must never hang critique-storage write.
    let mut write_child = Command::new(env!("CARGO_BIN_EXE_impeccable"))
        .args(["critique-storage", "write", "pricing", "report.md"])
        .current_dir(root)
        .env_clear()
        .envs(&env)
        .env("IMPECCABLE_CRITIQUE_META", META)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _open_stdin = write_child.stdin.take();
    let out = write_child.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let line = said(&out);
    assert!(
        line.contains("Not saved to Impeccable: critique uploads are off; the report is saved locally."),
        "expected honest stdout line when off, got: {line}"
    );
    assert!(line.contains("critiques on"), "{line}");
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);

    // `impeccable critiques on` is explicit consent: enables Kind::Critiques, leaves Screenshots off,
    // does not contradict itself with "Nothing is sent until...", and fails open if /cli/v1/sharing 404s.
    fake.route("POST", "/cli/v1/sharing", 404, vec![], "{}");
    let on_out = impeccable(&env, root, &["critiques", "on"]).output().unwrap();
    assert!(on_out.status.success(), "{}", String::from_utf8_lossy(&on_out.stderr));
    let on_stdout = String::from_utf8_lossy(&on_out.stdout);
    assert!(on_stdout.contains("Critique sync: on."), "{on_stdout}");
    assert!(
        !on_stdout.contains("Nothing is sent until"),
        "critiques on must not contradict itself: {on_stdout}"
    );
    let enabled = impeccable_account::uploads::on(&account);
    assert!(enabled.contains(&impeccable_account::uploads::Kind::Critiques), "{enabled:?}");
    assert!(enabled.contains(&impeccable_account::uploads::Kind::Setup), "{enabled:?}");
    assert!(!enabled.contains(&impeccable_account::uploads::Kind::Screenshots), "{enabled:?}");

    // Next save uploads immediately and prints the receipt on stdout.
    let uploaded = write(&env, root);
    assert!(uploaded.status.success());
    assert!(said(&uploaded).starts_with("Saved to Impeccable"), "{}", said(&uploaded));
    assert_eq!(fake.hits("/cli/v1/critiques"), 1);
}

#[test]
fn critique_400_and_413_surface_server_detail_without_blaming_update() {
    let (fake, env) = setup("critique-400-detail");
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    assert!(impeccable(&env, root, &["critiques", "on"])
        .output()
        .unwrap()
        .status
        .success());

    fake.route(
        "POST",
        "/cli/v1/critiques",
        400,
        vec![("content-type", "application/json".into())],
        r#"{"error":"invalid_request","field":"counts"}"#,
    );
    let out400 = write(&env, root);
    assert!(out400.status.success());
    let line400 = said(&out400);
    assert!(line400.contains("invalid_request: counts"), "{line400}");
    assert!(line400.contains("saved locally"), "{line400}");
    assert!(!line400.contains("npx impeccable update"), "{line400}");
    assert_eq!(fake.hits("/cli/v1/critiques"), 1, "400 must not retry");

    fake.route(
        "POST",
        "/cli/v1/critiques",
        413,
        vec![("content-type", "application/json".into())],
        r#"{"error":"too_large"}"#,
    );
    let out413 = write(&env, root);
    assert!(out413.status.success());
    let line413 = said(&out413);
    assert!(line413.contains("too large"), "{line413}");
    assert!(line413.contains("saved locally"), "{line413}");
    assert!(!line413.contains("npx impeccable update"), "{line413}");
    assert_eq!(fake.hits("/cli/v1/critiques"), 2, "413 must not retry");
}

#[test]
fn critique_uploads_flag_gates_writes_and_frames_silently_while_forget_still_works() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.critiques = true;
        k.critique_uploads_off = true;
    }
    let env = fake.env("critique-uploads-flag");
    login(&env);
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    std::fs::write(root.join("report.md"), "Report").unwrap();
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    impeccable_account::uploads::seed(
        &account,
        &[
            impeccable_account::uploads::Kind::Critiques,
            impeccable_account::uploads::Kind::Screenshots,
        ],
    );
    let clear_flag_cache = || {
        let _ = std::fs::remove_file(account.dir().join("critique-uploads-offered"));
    };

    // 1. Flag explicitly false: local report saved, zero prompts, zero POST /cli/v1/critiques,
    //    zero GET /cli/v1/sharing, critique-frames is a silent no-op. A quiet save says nothing
    //    and spends nothing; the first plain save says once that reports stay on this computer
    //    and every save after it on this sign-in is silent.
    let sharing_before = fake.hits("/cli/v1/sharing");
    let quiet = impeccable(&env, root, &["critique-storage", "write", "pricing", "report.md", "--quiet"])
        .env("IMPECCABLE_CRITIQUE_META", META)
        .output()
        .unwrap();
    assert!(quiet.status.success());
    assert!(!String::from_utf8_lossy(&quiet.stdout).contains("Not saved"), "{}", String::from_utf8_lossy(&quiet.stdout));
    let kept = "Not saved to Impeccable: Impeccable doesn't keep critiques in your account yet; this one is saved on this computer.";
    let out = write(&env, root);
    assert!(out.status.success());
    assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(said(&out), kept, "{}", String::from_utf8_lossy(&out.stdout));
    let again = write(&env, root);
    assert!(again.status.success());
    assert_eq!(said(&again), "", "{}", String::from_utf8_lossy(&again.stdout));
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);
    assert_eq!(fake.hits("/cli/v1/sharing"), sharing_before);

    // Even under DO_NOT_TRACK=1, do not advertise uploads while the flag is off (and make 0 requests).
    let meta_before = fake.hits("/.well-known/oauth-authorization-server");
    let mut dnt_env = env.clone();
    dnt_env.insert("DO_NOT_TRACK".into(), "1".into());
    let dnt_out = write(&dnt_env, root);
    assert!(dnt_out.status.success());
    assert!(dnt_out.stderr.is_empty());
    assert_eq!(said(&dnt_out), "", "{}", String::from_utf8_lossy(&dnt_out.stdout));
    assert_eq!(fake.hits("/.well-known/oauth-authorization-server"), meta_before);

    let state = impeccable_account::store::Store::new(&account).state().unwrap();
    let frames = impeccable(
        &env,
        root,
        &[
            "critique-frames",
            "11111111-2222-4333-8444-555555555555",
            &state.login.to_string(),
            "http://127.0.0.1:9/page",
            "Home",
        ],
    )
    .output()
    .unwrap();
    assert!(frames.status.success());
    assert!(frames.stdout.is_empty());
    assert!(frames.stderr.is_empty());
    assert_eq!(fake.hits("/cli/v1/sharing"), sharing_before);

    // `critiques forget` MUST still work while uploads are flagged off.
    let forget = impeccable(&env, root, &["critiques", "forget"]).output().unwrap();
    assert!(forget.status.success(), "{}", String::from_utf8_lossy(&forget.stderr));
    assert!(String::from_utf8_lossy(&forget.stdout).contains("Critique history deleted"));
    assert_eq!(fake.hits("/cli/v1/critiques/forget"), 1);

    // Re-enable local sync and consent for subsequent flag cases. Turning sync on while the
    // service keeps no critiques doesn't promise an upload.
    let on = impeccable(&env, root, &["critiques", "on"]).output().unwrap();
    assert!(on.status.success());
    let on_text = String::from_utf8_lossy(&on.stdout);
    assert!(on_text.starts_with("Critique sync: on. Impeccable doesn't keep critiques in your account yet, so reports stay on this computer until it does."), "{on_text}");
    assert!(!on_text.contains("uploads to your Impeccable account"), "{on_text}");
    impeccable_account::uploads::seed(&account, &[impeccable_account::uploads::Kind::Critiques]);

    // 2. Missing field (older server) fails closed silently.
    {
        let mut k = fake.knobs.lock().unwrap();
        k.critique_uploads_off = false;
        k.critique_uploads_omitted = true;
    }
    clear_flag_cache();
    let out = write(&env, root);
    assert!(out.status.success());
    assert!(out.stderr.is_empty());
    assert_eq!(said(&out), "");
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);

    // 3. Metadata error (HTTP 500) fails closed silently.
    fake.knobs.lock().unwrap().critique_uploads_omitted = false;
    fake.route("GET", "/.well-known/oauth-authorization-server", 500, vec![], "{}");
    clear_flag_cache();
    let out = write(&env, root);
    assert!(out.status.success());
    assert!(out.stderr.is_empty());
    assert_eq!(said(&out), "");
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);

    // 4. Flag true: uploads proceed normally with full receipt.
    fake.knobs
        .lock()
        .unwrap()
        .routes
        .remove(&("GET".into(), "/.well-known/oauth-authorization-server".into()));
    clear_flag_cache();
    let out = write(&env, root);
    assert!(out.status.success());
    assert!(out.stderr.is_empty());
    assert!(said(&out).starts_with("Saved to Impeccable:"), "{}", said(&out));
    assert_eq!(fake.hits("/cli/v1/critiques"), 1);
}

#[test]
fn kept_local_line_needs_an_explicit_false() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.critiques = true;
        k.critique_uploads_omitted = true;
    }
    let env = fake.env("critique-kept-local");
    login(&env);
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    std::fs::write(root.join("report.md"), "Report").unwrap();
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    let clear_flag_cache = || {
        let _ = std::fs::remove_file(account.dir().join("critique-uploads-offered"));
    };
    impeccable_account::uploads::seed(&account, &[impeccable_account::uploads::Kind::Critiques]);

    // A server that never says (an older one) is no confirmation: silent, and the line stays owed.
    clear_flag_cache();
    assert_eq!(said(&write(&env, root)), "");
    // Nor is a server that can't be read.
    fake.knobs.lock().unwrap().critique_uploads_omitted = false;
    fake.knobs.lock().unwrap().critique_uploads_off = true;
    fake.route("GET", "/.well-known/oauth-authorization-server", 500, vec![], "{}");
    clear_flag_cache();
    assert_eq!(said(&write(&env, root)), "");
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);
    // The silent saves spent nothing: the first explicit false still says it, once.
    fake.route(
        "GET",
        "/.well-known/oauth-authorization-server",
        200,
        vec![],
        format!(
            r#"{{"issuer":"{}","code_challenge_methods_supported":["S256"],"authorization_response_iss_parameter_supported":true,"impeccable_critique_uploads":false}}"#,
            account.issuer
        ),
    );
    clear_flag_cache();
    assert_eq!(
        said(&write(&env, root)),
        "Not saved to Impeccable: Impeccable doesn't keep critiques in your account yet; this one is saved on this computer."
    );
    clear_flag_cache();
    assert_eq!(said(&write(&env, root)), "");
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);
}

#[test]
fn kept_local_line_needs_no_upload_consent_but_respects_a_decline() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.critiques = true;
        k.critique_uploads_off = true;
    }
    let env = fake.env("critique-kept-local-no-consent");
    login(&env);
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    std::fs::write(root.join("report.md"), "Report").unwrap();
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    let kept = "Not saved to Impeccable: Impeccable doesn't keep critiques in your account yet; this one is saved on this computer.";

    // Signed in, never asked about uploads (as after a fresh sign-in): nothing is uploaded, so the
    // person still hears where the report went.
    std::fs::remove_file(account.dir().join("uploads.json")).unwrap();
    assert!(impeccable_account::uploads::on(&account).is_empty());
    let status = impeccable(&env, root, &["critiques", "status"]).output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&status.stdout),
        "Critique sync: on. Impeccable doesn't keep critiques in your account yet, so reports stay on this computer.\n"
    );
    assert_eq!(said(&write(&env, root)), kept);
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);

    // A new sign-in hears it again, unless that person declined critique uploads.
    login_with(&env, &["--force"]);
    impeccable_account::uploads::set_choice(&account, impeccable_account::uploads::Kind::Critiques, false).unwrap();
    assert!(impeccable_account::uploads::is_declined(&account, impeccable_account::uploads::Kind::Critiques));
    assert_eq!(said(&write(&env, root)), "");
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);
}

#[test]
fn a_saved_audit_says_audits_stay_on_this_computer() {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.critiques = true;
        k.critique_uploads_off = true;
    }
    let env = fake.env("audit-kept-local");
    login(&env);
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    std::fs::write(root.join("report.md"), "Report").unwrap();
    let audit = || {
        impeccable(&env, root, &["audit-storage", "write", ".", "report.md"])
            .env("IMPECCABLE_REPORT_META", r#"{"target":".","total_score":14,"max_score":20,"p0_count":0,"p1_count":2,"p2_count":3,"p3_count":1}"#)
            .output()
            .unwrap()
    };
    assert_eq!(
        said(&audit()),
        "Not saved to Impeccable: Impeccable doesn't keep audits in your account yet; this one is saved on this computer."
    );
    // Once per sign-in, whichever kind of report spent it.
    assert_eq!(said(&audit()), "");
    assert_eq!(said(&write(&env, root)), "");
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);
}

#[test]
fn status_reads_metadata_once_and_a_new_sign_in_hears_the_kept_local_line_again() {
    let fake = Fake::start();
    let env = fake.env("kept-local-status-once");
    // Signed in before the service offered the critiques scope, so status also checks the grant.
    login(&env);
    let root = Path::new(&env["IMPECCABLE_HOME"]);
    std::fs::write(root.join("report.md"), "Report").unwrap();
    fake.knobs.lock().unwrap().critiques = true;
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    let cold = || {
        let _ = std::fs::remove_file(account.dir().join("critique-uploads-offered"));
    };
    let metadata = "/.well-known/oauth-authorization-server";
    let first_line = |out: Output| String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or("").to_string();
    // Uploads on, scope missing, cold cache: the grant check and the uploads check share one read.
    cold();
    let before = fake.hits(metadata);
    let status = impeccable(&env, root, &["critiques", "status"]).output().unwrap();
    assert_eq!(first_line(status), format!("Critique sync: on, but this sign-in can't save yet. Run {}.", impeccable_account::login_command(&env)));
    assert_eq!(fake.hits(metadata), before + 1, "one metadata read for both checks");
    // The service keeps none: that wins over signing in again, still one read.
    fake.knobs.lock().unwrap().critique_uploads_off = true;
    cold();
    let before = fake.hits(metadata);
    let status = impeccable(&env, root, &["critiques", "status"]).output().unwrap();
    assert_eq!(
        first_line(status),
        "Critique sync: on. Impeccable doesn't keep critiques in your account yet, so reports stay on this computer."
    );
    assert_eq!(fake.hits(metadata), before + 1, "one metadata read for both checks");

    // Once per sign-in: the first save hears it, the next doesn't, and a new sign-in hears it again.
    let kept = "Not saved to Impeccable: Impeccable doesn't keep critiques in your account yet; this one is saved on this computer.";
    assert_eq!(said(&write(&env, root)), kept);
    assert_eq!(said(&write(&env, root)), "");
    assert!(impeccable(&env, root, &["logout"]).output().unwrap().status.success());
    login(&env);
    assert_eq!(said(&write(&env, root)), kept);
}
