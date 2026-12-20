//! The open binary hands scans to a verified Pro build, and only scans, and
//! never from inside a Pro child.
#![cfg(unix)]
#[path = "../../account/tests/support/fake.rs"]
mod fake;
use fake::*;
use impeccable_account::{config::Account, login, pro};
use std::process::{Command, Stdio};

/// A stand-in Pro build: says who ran it.
const PRO: &[u8] = b"#!/bin/sh\necho \"pro-child:$IMPECCABLE_PRO_CHILD $*\"\n";

fn run_with_stdin(
    env: &std::collections::HashMap<String, String>,
    extra: &[(&str, &str)],
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
) -> (i32, String, String) {
    use std::io::Write;
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_impeccable"));
    cmd.args(args)
        .env_clear()
        .envs(env)
        .envs(extra.iter().copied())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    if let Ok(path) = std::env::var("PATH") {
        cmd.env("PATH", path);
    }
    let mut child = cmd.spawn().unwrap();
    if let Some(bytes) = stdin_bytes {
        child.stdin.take().unwrap().write_all(bytes).unwrap();
    }
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn run(
    env: &std::collections::HashMap<String, String>,
    extra: &[(&str, &str)],
    args: &[&str],
) -> (String, String) {
    let (_, out, err) = run_with_stdin(env, extra, args, None);
    (out, err)
}

#[test]
fn scans_dispatch_to_the_pro_build_except_where_guarded() {
    // Catches: a Pro child re-dispatching (a loop), $IMPECCABLE_BIN losing precedence, non-scan verbs dispatching.
    let fake = Fake::start();
    let mut env = fake.env("dispatch");
    login(
        &env,
        &mut |url| browser(url),
        std::time::Duration::from_secs(10),
    )
    .unwrap();
    let release = keypair();
    let lease_key = keypair();
    env.insert(
        "IMPECCABLE_PRO_RELEASE_KEYS".into(),
        release_keys_json("r1", &release),
    );
    fake.lease_keys(&[("l1", &lease_key)]);
    let sha = fake.publish("r1", &release, PRO, 1);
    fake.lease("l1", &lease_key, &sha, unix_now() + 6 * 86400);
    let account = Account::from_env(&env).unwrap();
    let keys = pro::verify::pinned_keys(&env);
    assert!(matches!(
        pro::refresh(&account, &keys),
        pro::Refreshed::Ready { .. }
    ));

    let target = account.home.join("page.html");
    std::fs::write(&target, "<p>hi</p>").unwrap();
    let target = target.to_string_lossy().into_owned();
    // A hook run and --json output never say "Pro rules are on." and don't use it up.
    let (_, err) = run(&env, &[], &["detect", "--json", &target]);
    assert!(!err.contains("Pro rules are on."), "{err}");
    let (out, err) = run(&env, &[], &["detect", &target]);
    assert_eq!(out.trim(), format!("pro-child:1 detect {target}"));
    // The first scan a person runs says it, once per sign-in.
    assert_eq!(err.matches("Pro rules are on.").count(), 1, "{err}");
    let (_, err) = run(&env, &[], &["detect", &target]);
    assert!(!err.contains("Pro rules are on."), "{err}");
    for (guard, value) in [
        ("IMPECCABLE_PRO_CHILD", "1"),
        ("IMPECCABLE_BIN", "/elsewhere/impeccable"),
        ("IMPECCABLE_PRO", "off"),
    ] {
        let (out, _) = run(&env, &[(guard, value)], &["detect", &target]);
        assert!(!out.contains("pro-child"), "{guard}: {out}");
    }
    let (out, _) = run(&env, &[], &["whoami"]);
    assert!(
        !out.contains("pro-child") && out.contains("Signed in"),
        "{out}"
    );
}

#[test]
fn without_a_sign_in_scans_run_the_open_engine_silently() {
    // Catches: open-source users (never signed in) seeing any change in a scan's output.
    let fake = Fake::start();
    let env = fake.env("no-sign-in");
    let target = std::path::Path::new(&env["IMPECCABLE_HOME"]).join("page.html");
    std::fs::write(&target, "<p>hi</p>").unwrap();
    let (out, err) = run(&env, &[], &["detect", "--json", &target.to_string_lossy()]);
    assert!(
        !out.contains("pro-child") && !err.contains("Pro rules"),
        "{out}{err}"
    );
}

#[test]
fn pro_not_ready_runs_open_rules_with_a_note_for_people_exits_for_programs_and_skips_hooks() {
    let fake = Fake::start();
    let mut env = fake.env("pro-not-ready-cli");
    login(
        &env,
        &mut |url| browser(url),
        std::time::Duration::from_secs(10),
    )
    .unwrap();
    let release = keypair();
    env.insert(
        "IMPECCABLE_PRO_RELEASE_KEYS".into(),
        release_keys_json("r1", &release),
    );
    fake.route(
        "GET",
        "/cli/v1/manifest",
        404,
        vec![],
        r#"{"error":"not_found"}"#,
    );

    let account = Account::from_env(&env).unwrap();
    let target = account.home.join("page.html");
    std::fs::write(
        &target,
        "<!doctype html><html><body style=\"font-family: Inter, sans-serif\"><div style=\"border-left: 4px solid #6366f1\">Hi</div></body></html>",
    )
    .unwrap();
    let target_str = target.to_string_lossy().into_owned();
    let want_msg = pro::not_ready_message();

    // Output for a program (--json, --github, --sarif, --gitlab, --quiet) can't show a note, so a build
    // never passes on weaker rules unseen: the plain message on stderr, no open-rule output, exit 1.
    for args in [
        vec!["detect", "--json", target_str.as_str()],
        vec!["detect", "--github", target_str.as_str()],
        vec!["detect", "--sarif", target_str.as_str()],
        vec!["detect", "--gitlab", target_str.as_str()],
        vec!["detect", "--quiet", target_str.as_str()],
    ] {
        let (code, out, err) = run_with_stdin(&env, &[], &args, None);
        assert_eq!(code, 1, "args={args:?} out={out} err={err}");
        assert!(out.is_empty(), "must not emit open-rule scan output: args={args:?} out={out}");
        assert!(err.contains(&want_msg), "args={args:?} err={err}");
    }
    // A person's own scan (plain, or the path shorthand) runs the open rules and says so in one line:
    // a Pro person's first critique still finds things.
    for args in [vec!["detect", target_str.as_str()], vec![target_str.as_str()]] {
        let (code, out, err) = run_with_stdin(&env, &[], &args, None);
        assert_ne!(code, 1, "args={args:?} out={out} err={err}");
        assert!(format!("{out}{err}").contains("[overused-font]"), "the open rules ran: args={args:?} out={out} err={err}");
        assert!(err.contains(pro::WHY_NOT_READY), "args={args:?} err={err}");
        assert!(!err.contains(&want_msg), "args={args:?} err={err}");
    }

    // Background pro-refresh was triggered to fetch the new engine's Pro build.
    fake.wait_for_hits("/cli/v1/manifest", 1);

    // Edit hooks skip without running open rules and exit 0 so edits are never blocked.
    let hook_payload = serde_json::json!({
        "hook_event_name": "PostToolUse",
        "session_id": "pro-not-ready-hook",
        "tool_use_id": "t1",
        "cwd": account.home.to_string_lossy(),
        "tool_name": "Edit",
        "tool_input": { "file_path": target_str },
    })
    .to_string();
    let (code, out, err) = run_with_stdin(&env, &[], &["hook"], Some(hook_payload.as_bytes()));
    assert_eq!(code, 0, "hook must not block edits: out={out} err={err}");
    assert!(out.is_empty(), "hook must not run open rules: out={out}");
    assert!(err.is_empty(), "hook must stay quiet on stderr: err={err}");

    let (code, out, err) = run_with_stdin(
        &env,
        &[],
        &["hook-before-edit"],
        Some(hook_payload.as_bytes()),
    );
    assert_eq!(code, 0, "hook-before-edit must not block edits: out={out} err={err}");
    assert!(out.is_empty(), "hook-before-edit must not run open rules: out={out}");
    assert!(err.is_empty(), "hook-before-edit must stay quiet on stderr: err={err}");

    // Antigravity edit and nameless Stop requests (recognized by conversationId without
    // IMPECCABLE_HOOK_HARNESS) still return `{}` and exit 0 without running open rules.
    let ag_edit = serde_json::json!({
        "conversationId": "ag-conv-1",
        "tool_info": { "file_path": target_str },
    })
    .to_string();
    let (code, out, err) = run_with_stdin(&env, &[], &["hook"], Some(ag_edit.as_bytes()));
    assert_eq!(code, 0, "antigravity edit: out={out} err={err}");
    assert_eq!(out, "{}", "antigravity edit must reply with empty JSON object");
    assert!(err.is_empty(), "antigravity edit stderr: {err}");

    let ag_stop = serde_json::json!({
        "conversationId": "ag-conv-1",
        "cwd": account.home.to_string_lossy(),
    })
    .to_string();
    let (code, out, err) = run_with_stdin(&env, &[], &["hook"], Some(ag_stop.as_bytes()));
    assert_eq!(code, 0, "antigravity stop: out={out} err={err}");
    assert_eq!(out, "{}", "antigravity nameless stop must reply with empty JSON object");
    assert!(err.is_empty(), "antigravity stop stderr: {err}");

    // Gemini BeforeTool runs no rules and must pass through so build-phase commands keep
    // their IMPECCABLE_SESSION_ID owner.
    let gemini_before = serde_json::json!({
        "hook_event_name": "BeforeTool",
        "session_id": "gem-session-1",
        "tool_name": "run_shell_command",
        "tool_input": { "command": "impeccable build-phase init" },
    })
    .to_string();
    let (code, out, err) = run_with_stdin(&env, &[], &["hook"], Some(gemini_before.as_bytes()));
    assert_eq!(code, 0, "gemini BeforeTool: out={out} err={err}");
    assert!(
        out.contains("IMPECCABLE_SESSION_ID="),
        "gemini BeforeTool must pass through to inject session id: out={out}"
    );
    assert!(err.is_empty(), "gemini BeforeTool stderr: {err}");

    // Explicit IMPECCABLE_PRO=off opts into the open rules cleanly (exit 2 = findings on the slop page).
    let (code, out, err) = run_with_stdin(
        &env,
        &[("IMPECCABLE_PRO", "off")],
        &["detect", "--json", &target_str],
        None,
    );
    assert_eq!(code, 2, "IMPECCABLE_PRO=off should run open rules and report findings: out={out} err={err}");
    assert!(out.contains("overused-font"), "expected open-rule JSON finding: out={out}");
    assert!(!err.contains(&want_msg), "{err}");
}

#[test]
fn pro_not_ready_runs_verified_previous_compatible_pro_build_and_spawns_refresh() {
    use ring::signature::KeyPair;
    let fake = Fake::start();
    let mut env = fake.env("pro-prev-cli");
    login(
        &env,
        &mut |url| browser(url),
        std::time::Duration::from_secs(10),
    )
    .unwrap();
    let release = keypair();
    let lease_key = keypair();
    env.insert(
        "IMPECCABLE_PRO_RELEASE_KEYS".into(),
        release_keys_json("r1", &release),
    );
    fake.route(
        "GET",
        "/cli/v1/manifest",
        404,
        vec![],
        r#"{"error":"not_found"}"#,
    );

    let account = Account::from_env(&env).unwrap();
    let login_id = impeccable_account::store::Store::new(&account)
        .state()
        .unwrap()
        .login;
    let tgt = pro::target();
    let mut parts = pro::ENGINE.split('.');
    let major: u64 = parts.next().unwrap().parse().unwrap();
    let minor: u64 = parts.next().unwrap().parse().unwrap();
    let patch: u64 = parts.next().unwrap().parse().unwrap();
    let prev = format!("{major}.{minor}.{}", patch - 1);

    let prev_script = b"#!/bin/sh\necho \"prev-pro-child:$IMPECCABLE_PRO_CHILD $*\"\n";
    let sha = sha256_hex(prev_script);
    let artifacts_dir = account.home.join("pro/artifacts");
    std::fs::create_dir_all(&artifacts_dir).unwrap();
    let exe = artifacts_dir.join(format!("{sha}{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&exe, prev_script).unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    let jwks = serde_json::json!({
        "keys": [{
            "kty": "OKP",
            "crv": "Ed25519",
            "x": b64(lease_key.public_key().as_ref()),
            "kid": "l1",
            "use": "sig",
            "alg": "EdDSA",
        }]
    });
    let pro_dir = account.dir().join("pro");
    std::fs::create_dir_all(&pro_dir).unwrap();
    let jwks_path = pro_dir.join("lease-keys.json");
    std::fs::write(&jwks_path, jwks.to_string()).unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&jwks_path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }

    let manifest = serde_json::json!({
        "schema": 1,
        "key_id": "r1",
        "engine": prev,
        "target": tgt,
        "artifact_revision": 1,
        "artifact_sha256": sha,
        "size": prev_script.len(),
        "pack_version": "test",
    })
    .to_string();
    let signature = b64(release.sign(manifest.as_bytes()).as_ref());
    let now = unix_now();
    let h = b64(
        serde_json::json!({ "alg": "EdDSA", "typ": "JWT", "kid": "l1" })
            .to_string()
            .as_bytes(),
    );
    let p = b64(
        serde_json::json!({
            "sub": "user",
            "gid": "grant",
            "artifact_sha256": sha,
            "iat": now,
            "exp": now + 2 * 86400,
        })
        .to_string()
        .as_bytes(),
    );
    let sig = b64(lease_key.sign(format!("{h}.{p}").as_bytes()).as_ref());
    let lease = format!("{h}.{p}.{sig}");
    let prev_dir = pro_dir.join(format!("{prev}-{tgt}"));
    std::fs::create_dir_all(&prev_dir).unwrap();
    let cur_path = prev_dir.join("current.json");
    std::fs::write(
        &cur_path,
        serde_json::json!({
            "manifest": manifest,
            "signature": signature,
            "lease": lease,
            "login": login_id,
            "installed_at": now,
        })
        .to_string(),
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&cur_path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }

    let target = account.home.join("page.html");
    std::fs::write(&target, "<p>hi</p>").unwrap();
    let target_str = target.to_string_lossy().into_owned();

    let (code, out, err) = run_with_stdin(&env, &[], &["detect", "--json", &target_str], None);
    assert_eq!(code, 0, "out={out} err={err}");
    assert_eq!(out.trim(), format!("prev-pro-child:1 detect --json {target_str}"));
    // Still spawns background pro-refresh for ENGINE so the new Pro build installs once live.
    fake.wait_for_hits("/cli/v1/manifest", 1);
}

#[test]
fn confirmed_free_user_runs_open_rules_unchanged() {
    let fake = Fake::start();
    fake.knobs.lock().unwrap().entitled = false;
    let env = fake.env("free-cli");
    let done = login(
        &env,
        &mut |url| browser(url),
        std::time::Duration::from_secs(10),
    )
    .unwrap();
    pro::settle(&done.account, done.login, false);

    let target = done.account.home.join("page.html");
    std::fs::write(&target, "<p>hi</p>").unwrap();
    let (code, out, err) = run_with_stdin(
        &env,
        &[],
        &["detect", "--json", &target.to_string_lossy()],
        None,
    );
    assert_eq!(code, 0, "out={out} err={err}");
    assert!(!out.is_empty(), "Free user must get open-rule JSON output");
    assert!(!err.contains("Pro rules"), "Free user must stay quiet: {err}");
}
