//! REN-2728 (#1703): live Apply goes only to the chat agent running live mode.
//! It never starts an agent CLI, not even to check whether one is signed in.
//! Fake `codex` and `claude` on PATH leave a marker if anything runs them.
#![cfg(unix)]

use impeccable_live::copy_edit_agent::run_copy_edit_batch_agent;
use impeccable_live::util::Env;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn fake_cli(bin: &Path, name: &str, marker: &Path) {
    let path = bin.join(name);
    std::fs::write(
        &path,
        format!("#!/bin/sh\necho {name} >> '{}'\n", marker.display()),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn env_with(mode: Option<&str>) -> Env {
    let mut env = Env::new();
    env.insert("PATH".into(), std::env::var("PATH").unwrap_or_default());
    if let Some(mode) = mode {
        env.insert("IMPECCABLE_LIVE_COPY_AGENT".into(), mode.into());
    }
    env
}

#[test]
fn apply_reaches_only_the_chat_agent() {
    let dir =
        std::env::temp_dir().join(format!("impeccable-apply-chat-only-{}", std::process::id()));
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let marker = dir.join("spawned");
    fake_cli(&bin, "codex", &marker);
    fake_cli(&bin, "claude", &marker);
    // The only test in this binary, so changing PATH races nothing.
    std::env::set_var(
        "PATH",
        format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        ),
    );
    let cwd = dir.to_string_lossy().into_owned();
    let batch = json!({ "entries": [{ "id": "e1", "ops": [] }] });
    let no_chat = || false;

    // The default and `chat` with no chat session: one clear next step.
    for mode in [None, Some("auto"), Some("chat")] {
        let err = run_copy_edit_batch_agent(
            &batch,
            &cwd,
            &env_with(mode),
            None,
            None,
            None,
            Some(&no_chat),
        )
        .expect_err("Apply without a chat session must fail");
        assert!(
            err.contains("start live mode in your chat"),
            "{mode:?}: {err}"
        );
    }

    // A removed value, from the environment or named directly, says it was removed.
    for name in ["codex", "claude"] {
        for (env, provider) in [(env_with(Some(name)), None), (env_with(None), Some(name))] {
            let err =
                run_copy_edit_batch_agent(&batch, &cwd, &env, provider, None, None, Some(&no_chat))
                    .expect_err("a removed agent must not run");
            assert!(!err.contains('\n'), "one line: {err}");
            assert!(err.contains(name) && err.contains("removed"), "{err}");
        }
    }

    // The test provider still works.
    let done = run_copy_edit_batch_agent(
        &batch,
        &cwd,
        &env_with(Some("mock")),
        None,
        None,
        None,
        Some(&no_chat),
    )
    .unwrap();
    assert_eq!(done["status"], "done");

    assert!(
        !marker.exists(),
        "an agent CLI ran: {}",
        std::fs::read_to_string(&marker).unwrap_or_default()
    );
    let _ = std::fs::remove_dir_all(&dir);
}
