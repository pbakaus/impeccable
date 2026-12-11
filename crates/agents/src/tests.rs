use super::*;
use crate::cli::list;
use crate::render::{render_codex_config, render_rule};
use std::sync::Mutex;

static MCP_ENV_LOCK: Mutex<()> = Mutex::new(());
#[cfg(unix)]
fn fake_claude(root: &Path) -> (PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let script = root.join("fake-claude");
    let state = root.join("mcp-state.json");
    fs::write(
        &script,
        "#!/bin/sh\ncase \"$2\" in\nget) [ -f \"$MCP_STATE\" ] || exit 1; cat \"$MCP_STATE\";;\nadd-json) printf '%s' \"$6\" > \"$MCP_STATE\";;\nremove) rm -f \"$MCP_STATE\";;\nesac\nexit 0\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    (script, state)
}
#[cfg(unix)]
fn set_fake_claude(script: &Path, state: &Path) {
    std::env::set_var("IMPECCABLE_CLAUDE_BIN", script);
    std::env::set_var("MCP_STATE", state);
}
#[cfg(unix)]
fn clear_fake_claude() {
    std::env::remove_var("IMPECCABLE_CLAUDE_BIN");
    std::env::remove_var("MCP_STATE");
}
fn spec(harness: &str, root: PathBuf) -> Spec {
    Spec {
        version: 1,
        owner: "impeccable-loop".into(),
        harness: harness.into(),
        root,
        hooks: vec![],
        wake_plugin: None,
        mcp_servers: vec![],
        mcp_entries: Default::default(),
        mcp_approvals: vec![],
        instruction: Some("managed text".into()),
    }
}
fn temp() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let p = std::env::temp_dir().join(format!(
        "impeccable-agents-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&p).unwrap();
    p
}
#[test]
fn rule_render_preserves_crlf_and_outside_bytes() {
    let s = spec("claude", temp());
    let before = b"Keep\r\n\r\n";
    let out = render_rule(&s, Some(before)).unwrap();
    assert!(String::from_utf8(out)
        .unwrap()
        .starts_with("Keep\r\n\r\n<!-- impeccable:impeccable-loop start -->"));
}
#[test]
fn marker_body_and_ambiguous_markers_refused() {
    let mut s = spec("claude", temp());
    s.instruction = Some("bad <!-- impeccable:x -->".into());
    assert!(validate(&s).is_err());
    s.instruction = Some("valid".into());
    assert_eq!(
        render_rule(&s, Some(b"<!-- impeccable:impeccable-loop start -->\nx\n"))
            .unwrap_err()
            .0,
        "ambiguous_markers"
    );
    assert_eq!(render_rule(&s,Some(b"<!-- impeccable:impeccable-loop start -->\na\n<!-- impeccable:impeccable-loop end -->\n<!-- impeccable:impeccable-loop start -->\nb\n<!-- impeccable:impeccable-loop end -->\n")).unwrap_err().0,"ambiguous_markers");
}
#[test]
fn rule_block_removal_preserves_outside_crlf_and_blank_lines() {
    let s = spec("claude", temp());
    let original = b"Before\r\n\r\n";
    let mut current = render_rule(&s, Some(original)).unwrap();
    current.extend_from_slice(b"After\r\n\r\n");
    let removed = render::remove_owned(&s, &s.root.join("CLAUDE.md"), &current, Some(original))
        .unwrap()
        .unwrap();
    assert_eq!(removed, b"Before\r\nAfter\r\n\r\n");
}
#[test]
fn settings_invalid_json_refused() {
    let s = spec("claude", temp());
    let p = s.root.join("settings.json");
    assert_eq!(
        render(&s, &p, Some(b"{/* comment */}")).unwrap_err().0,
        "invalid_settings"
    );
    assert_eq!(
        render(&s, &p, Some(b"[]")).unwrap_err().0,
        "invalid_settings"
    );
}
#[test]
fn duplicate_json_keys_are_refused_unchanged() {
    let s = spec("claude", temp());
    let bytes = b"{\"hooks\":{},\"hooks\":{}}";
    let p = s.root.join("settings.json");
    assert_eq!(
        render(&s, &p, Some(bytes)).unwrap_err().0,
        "invalid_settings"
    );
    assert_eq!(bytes, b"{\"hooks\":{},\"hooks\":{}}");
}
#[test]
fn journal_records_each_hook_resource_and_claim() {
    let root = temp();
    let home = temp();
    let mut s = spec("claude", root.clone());
    s.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: Some("Edit".into()),
        command: "loop-hook".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let j = apply(&s, None, &home, &home.join("journal"), None).unwrap();
    let hook = j.resources.iter().find(|r| r.kind == "hook").unwrap();
    assert_eq!(hook.state, ResourceState::Created);
    assert_eq!(hook.claims[0].account_root, root);
    assert!(hook.original_value.is_none());
    assert_eq!(hook.last_written_value["hooks"][0]["command"], "loop-hook");
}
#[test]
fn codex_features_setting_uses_toml_edit_and_preserves_comments() {
    let mut s = spec("codex", temp());
    s.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: None,
        command: "loop-hook".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    assert_eq!(
        render_codex_config(
            &s,
            Some(b"model = 'x'\n\n[features]\nhooks = false # user note\n\n[other]\nx = 1\n"),
        )
        .unwrap_err()
        .0,
        "hooks_disabled"
    );
    let result = render_codex_config(
        &s,
        Some(b"model = 'x'\n\n[features]\nother = 1 # user note\n\n[other]\nx = 1\n"),
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(result).unwrap(),
        "model = 'x'\n\n[features]\nother = 1 # user note\nhooks = true\n\n[other]\nx = 1\n"
    );
    let commented = render_codex_config(&s, Some(b"# keep this comment\nmodel = 'x'\n")).unwrap();
    assert!(String::from_utf8(commented)
        .unwrap()
        .starts_with("# keep this comment\n"));
    assert_eq!(
        render_codex_config(&s, Some(b"[features]\nhooks = false\n[features]\n"))
            .unwrap_err()
            .0,
        "invalid_settings"
    );
    let with_mcp = render_codex_config(
        &s,
        Some(b"[mcp_servers.tools]\ncommand = 'tool'\n\n[features]\nhooks = true\n"),
    )
    .unwrap();
    assert!(String::from_utf8(with_mcp)
        .unwrap()
        .contains("[mcp_servers.tools]"));
}
#[test]
fn codex_toml_edit_accepts_inline_tables_and_quoted_dotted_server_names() {
    let mut s = spec("codex", temp());
    s.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: None,
        command: "loop-hook".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let input = "[mcp_servers.\"local.tools\"]\ncommand = 'tool'\nenv = { MODE = 'test', ENABLED = true }\n";
    let output = render_codex_config(&s, Some(input.as_bytes())).unwrap();
    let output = String::from_utf8(output).unwrap();
    assert!(output.contains("[mcp_servers.\"local.tools\"]"));
    assert!(output.contains("env = { MODE = 'test', ENABLED = true }"));
    assert!(output.contains("[features]\nhooks = true"));
}
#[test]
fn codex_toml_edit_preserves_crlf_and_existing_feature_keys() {
    let mut s = spec("codex", temp());
    s.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: None,
        command: "loop-hook".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let input = b"model = 'x'\r\n\r\n[features]\r\nother = true\r\n\r\n[mcp_servers.\"a.b\"]\r\ncommand = 'tool'\r\n";
    let output = render_codex_config(&s, Some(input)).unwrap();
    let output = String::from_utf8(output).unwrap();
    assert!(
        output.contains("[features]\r\nother = true\r\nhooks = true\r\n"),
        "{output:?}"
    );
    assert!(output.contains("[mcp_servers.\"a.b\"]\r\ncommand = 'tool'\r\n"));
    assert!(!output.replace("\r\n", "").contains('\n'));
}
#[cfg(unix)]
#[test]
fn strict_writer_preserves_symlink_and_refuses_dangling_link() {
    use std::os::unix::fs::symlink;
    let root = temp();
    let real = root.join("real.json");
    let link = root.join("linked.json");
    fs::write(&real, b"old").unwrap();
    symlink(&real, &link).unwrap();
    safe_write(&link, Some(b"old"), b"new").unwrap();
    assert!(fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(fs::read(&real).unwrap(), b"new");
    let dangling = root.join("dangling");
    symlink(root.join("missing"), &dangling).unwrap();
    assert_eq!(validate_file(&dangling).unwrap_err().0, "unsafe_target");
    let cycle_a = root.join("cycle-a");
    let cycle_b = root.join("cycle-b");
    symlink(&cycle_b, &cycle_a).unwrap();
    symlink(&cycle_a, &cycle_b).unwrap();
    assert_eq!(validate_file(&cycle_a).unwrap_err().0, "unsafe_target");
}
#[test]
fn recover_rolls_back_each_interrupted_write_boundary() {
    for point in [
        "journal_intent",
        "temp_synced",
        "before_rename",
        "after_rename",
        "directory_synced",
        "post_verify",
        "mcp_synced",
        "journal_commit",
        "state_temp_synced",
        "state_before_rename",
        "state_after_rename",
        "state_directory_synced",
        "state_verified",
    ] {
        let root = temp();
        let home = temp();
        let s = spec("claude", root.clone());
        let journal = home.join("install.json");
        TEST_FAILPOINT.with(|v| v.set(Some(point)));
        let applied = apply(&s, None, &home, &journal, None);
        if point == "journal_commit" {
            let value = applied.unwrap();
            write_journal(&journal, &value).unwrap();
            assert_eq!(failpoint(point).unwrap_err().0, "injected_failure");
        } else {
            assert_eq!(applied.unwrap_err().0, "injected_failure");
        }
        TEST_FAILPOINT.with(|v| v.set(None));
        let result = recover(&home, &installation_id(&s)).unwrap();
        let expected = if point == "state_temp_synced" || point == "state_before_rename" {
            "clean"
        } else {
            "rolled-back"
        };
        assert_eq!(result["state"], expected, "failpoint {point}");
        assert!(!root.join("CLAUDE.md").exists());
        assert!(!journal.exists());
    }
    for point in [
        "state_temp_synced",
        "state_before_rename",
        "state_after_rename",
        "state_directory_synced",
        "state_verified",
    ] {
        let root = temp();
        let home = temp();
        let s = spec("claude", root.clone());
        let journal = home.join("install.json");
        let value = apply(&s, None, &home, &journal, None).unwrap();
        TEST_FAILPOINT.with(|v| v.set(Some(point)));
        assert_eq!(
            write_journal(&journal, &value).unwrap_err().0,
            "injected_failure"
        );
        TEST_FAILPOINT.with(|v| v.set(None));
        let result = recover(&home, &installation_id(&s)).unwrap();
        assert_eq!(result["state"], "rolled-back", "commit failpoint {point}");
        assert!(!journal.exists());
        assert!(!root.join("CLAUDE.md").exists());
    }
}
#[test]
fn recover_restores_created_file_after_interrupted_delete() {
    for point in ["after_delete", "delete_directory_synced"] {
        let root = temp();
        let home = temp();
        let journal = home.join(format!(
            "{}.json",
            installation_id(&spec("claude", root.clone()))
        ));
        let initial = spec("claude", root.clone());
        let installed = apply(&initial, None, &home, &journal, None).unwrap();
        write_journal(&journal, &installed).unwrap();
        let path = root.join("CLAUDE.md");
        let installed_bytes = fs::read(&path).unwrap();
        let mut desired = initial.clone();
        desired.instruction = None;
        TEST_FAILPOINT.with(|v| v.set(Some(point)));
        let result = apply(
            &desired,
            Some(&installed),
            &home,
            &journal,
            fs::read(&journal).ok(),
        );
        TEST_FAILPOINT.with(|v| v.set(None));
        assert_eq!(result.unwrap_err().0, "injected_failure");
        assert!(!path.exists());
        let recovered = recover(&home, &installation_id(&initial)).unwrap();
        assert_eq!(recovered["state"], "rolled-back", "failpoint {point}");
        assert_eq!(fs::read(path).unwrap(), installed_bytes);
    }
}
#[test]
fn two_owners_can_undo_in_either_order_and_keep_the_other_hook() {
    for reverse in [false, true] {
        let root = temp();
        let home = temp();
        fs::write(root.join("settings.json"), b"{}\n").unwrap();
        let mut a = spec("claude", root.clone());
        a.owner = "impeccable-design".into();
        a.hooks.push(Hook {
            event: "PreToolUse".into(),
            matcher: None,
            command: "design".into(),
            timeout: None,
            run_async: None,
            async_rewake: None,
        });
        let mut b = spec("claude", root.clone());
        b.owner = "impeccable-loop".into();
        b.hooks.push(Hook {
            event: "PreToolUse".into(),
            matcher: None,
            command: "loop".into(),
            timeout: None,
            run_async: None,
            async_rewake: None,
        });
        let ja = apply(&a, None, &home, &home.join("a"), None).unwrap();
        let pa = home.join(format!("{}.json", installation_id(&a)));
        write_journal(&pa, &ja).unwrap();
        let jb = apply(&b, None, &home, &home.join("b"), None).unwrap();
        let pb = home.join(format!("{}.json", installation_id(&b)));
        write_journal(&pb, &jb).unwrap();
        if reverse {
            undo(&b, Some(&jb), &home).unwrap();
            let _ = fs::remove_file(&pb);
            assert!(
                String::from_utf8(fs::read(root.join("settings.json")).unwrap())
                    .unwrap()
                    .contains("design")
            );
            undo(&a, Some(&ja), &home).unwrap();
            let _ = fs::remove_file(&pa);
        } else {
            undo(&a, Some(&ja), &home).unwrap();
            let _ = fs::remove_file(&pa);
            assert!(
                String::from_utf8(fs::read(root.join("settings.json")).unwrap())
                    .unwrap()
                    .contains("loop")
            );
            undo(&b, Some(&jb), &home).unwrap();
            let _ = fs::remove_file(&pb);
        }
        let result: Value =
            serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
        assert_eq!(result, json!({}), "reverse={reverse}");
    }
}
#[test]
fn preexisting_identical_hook_is_never_removed() {
    let root = temp();
    let home = temp();
    let mut s = spec("claude", root.clone());
    s.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: None,
        command: "already-here".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let path = root.join("settings.json");
    let expected = serde_json::to_vec_pretty(
        &json!({"hooks":{"PreToolUse":[{"hooks":[{"type":"command","command":"already-here"}]}]}}),
    )
    .unwrap();
    fs::write(&path, &expected).unwrap();
    let j = apply(&s, None, &home, &home.join("journal"), None).unwrap();
    undo(&s, Some(&j), &home).unwrap();
    assert_eq!(fs::read(path).unwrap(), expected);
}
#[test]
fn newer_journal_is_refused() {
    let path = temp().join("future.json");
    fs::write(&path, b"{\"version\":99}").unwrap();
    assert_eq!(read_journal(&path).unwrap_err().0, "newer_journal");
}
#[test]
fn undo_surgically_removes_managed_hook_after_user_edit() {
    let root = temp();
    let home = temp();
    let mut s = spec("claude", root.clone());
    s.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: None,
        command: "managed".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let journal = home.join("journal");
    let j = apply(&s, None, &home, &journal, None).unwrap();
    let path = root.join("settings.json");
    let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    value["user"] = json!(true);
    let mut current = serde_json::to_vec_pretty(&value).unwrap();
    current.push(b'\n');
    fs::write(&path, &current).unwrap();
    undo(&s, Some(&j), &home).unwrap();
    let result: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(result["user"], true);
    assert!(result.get("hooks").is_none());
}
#[test]
fn apply_converges_when_a_hook_is_removed_from_the_spec() {
    let root = temp();
    let home = temp();
    let mut s = spec("claude", root.clone());
    s.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: None,
        command: "remove-me".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let p = home.join("journal");
    let first = apply(&s, None, &home, &p, None).unwrap();
    let mut desired = s.clone();
    desired.hooks.clear();
    desired.instruction = None;
    let second = apply(&desired, Some(&first), &home, &p, None).unwrap();
    assert!(second.snapshots.is_empty());
    assert_eq!(fs::read(root.join("settings.json")).unwrap(), b"{}\n");
    assert!(!root.join("CLAUDE.md").exists());
}
#[cfg(unix)]
#[test]
fn shared_codex_features_claim_is_restored_after_last_installation() {
    use std::os::unix::fs::symlink;
    let home = temp();
    let root_a = temp();
    let root_b = temp();
    let config = home.join("config.toml");
    fs::write(&config, b"model = 'x'\n").unwrap();
    symlink(&config, root_a.join("config.toml")).unwrap();
    symlink(&config, root_b.join("config.toml")).unwrap();
    let mut a = spec("codex", root_a.clone());
    a.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: None,
        command: "a".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let mut b = spec("codex", root_b.clone());
    b.owner = "impeccable-design".into();
    b.hooks = a.hooks.clone();
    let ja = apply(&a, None, &home, &home.join("a"), None).unwrap();
    let pa = home.join(format!("{}.json", installation_id(&a)));
    write_journal(&pa, &ja).unwrap();
    let jb = apply(&b, None, &home, &home.join("b"), None).unwrap();
    let pb = home.join(format!("{}.json", installation_id(&b)));
    write_journal(&pb, &jb).unwrap();
    undo(&a, Some(&ja), &home).unwrap();
    let _ = fs::remove_file(pa);
    assert!(String::from_utf8(fs::read(&config).unwrap())
        .unwrap()
        .contains("hooks = true"));
    undo(&b, Some(&jb), &home).unwrap();
    assert_eq!(fs::read(config).unwrap(), b"model = 'x'\n");
}
#[test]
fn non_regular_target_is_refused() {
    let root = temp();
    let dir = root.join("settings.json");
    fs::create_dir(&dir).unwrap();
    let err = validate_file(&dir).unwrap_err();
    assert_eq!(err.0, "unsafe_target");
}
#[cfg(unix)]
#[test]
fn private_state_directory_and_lock_have_restricted_modes() {
    use std::os::unix::fs::PermissionsExt;
    let root = temp();
    let home = root.join(".impeccable").join("agents");
    ensure_private_home(&home).unwrap();
    assert_eq!(
        fs::metadata(&home).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let lock_path = home.join("agents.lock");
    let _guard = acquire_lock(&lock_path, Duration::from_secs(1)).unwrap();
    assert_eq!(
        fs::metadata(lock_path).unwrap().permissions().mode() & 0o777,
        0o600
    );
}
#[test]
fn codex_override_status_is_not_effective() {
    let root = temp();
    fs::write(root.join("AGENTS.override.md"), b"Override\n").unwrap();
    let s = spec("codex", root);
    let status = status(&s, None).unwrap();
    assert_eq!(status["effective"], false);
}
#[cfg(unix)]
#[test]
fn two_accounts_sharing_symlinked_settings_hold_separate_claims() {
    use std::os::unix::fs::symlink;
    let home = temp();
    let physical = home.join("shared-settings.json");
    fs::write(&physical, b"{}\n").unwrap();
    let account_a = temp();
    let account_b = temp();
    symlink(&physical, account_a.join("settings.json")).unwrap();
    symlink(&physical, account_b.join("settings.json")).unwrap();
    let mut a = spec("claude", account_a.clone());
    a.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: None,
        command: "same-hook".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let mut b = a.clone();
    b.root = account_b.clone();
    let ja = apply(&a, None, &home, &home.join("a.json"), None).unwrap();
    write_journal(&home.join(format!("{}.json", installation_id(&a))), &ja).unwrap();
    let after_a = fs::read(&physical).unwrap();
    #[cfg(unix)]
    let inode_a = {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(&physical).unwrap().ino()
    };
    let jb = apply(&b, None, &home, &home.join("b.json"), None).unwrap();
    write_journal(&home.join(format!("{}.json", installation_id(&b))), &jb).unwrap();
    assert_eq!(fs::read(&physical).unwrap(), after_a);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(
            fs::metadata(&physical).unwrap().ino(),
            inode_a,
            "second account must not rewrite the shared file"
        );
    }
    undo(&a, Some(&ja), &home).unwrap();
    let _ = fs::remove_file(home.join(format!("{}.json", installation_id(&a))));
    assert_eq!(fs::read(&physical).unwrap(), after_a);
    undo(&b, Some(&jb), &home).unwrap();
    assert_eq!(fs::read(&physical).unwrap(), b"{}\n");
    assert!(fs::symlink_metadata(account_a.join("settings.json"))
        .unwrap()
        .file_type()
        .is_symlink());
}
#[cfg(unix)]
#[test]
fn conflicting_values_for_a_shared_account_resource_are_refused() {
    use std::os::unix::fs::symlink;
    let home = temp();
    let physical = home.join("settings.json");
    fs::write(&physical, b"{}\n").unwrap();
    let aroot = temp();
    let broot = temp();
    symlink(&physical, aroot.join("settings.json")).unwrap();
    symlink(&physical, broot.join("settings.json")).unwrap();
    let mut a = spec("claude", aroot);
    a.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: None,
        command: "one".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let ja = apply(&a, None, &home, &home.join("a"), None).unwrap();
    write_journal(&home.join(format!("{}.json", installation_id(&a))), &ja).unwrap();
    let mut b = spec("claude", broot);
    b.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: None,
        command: "two".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    assert_eq!(
        apply(&b, None, &home, &home.join("b"), None).unwrap_err().0,
        "shared_resource_conflict"
    );
}
#[test]
fn identical_hook_is_not_duplicated() {
    let mut s = spec("claude", temp());
    s.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: None,
        command: "echo".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let p = s.root.join("settings.json");
    let first = render(&s, &p, None).unwrap();
    let second = render(&s, &p, Some(&first)).unwrap();
    assert_eq!(first, second);
}
#[test]
fn preexisting_identical_hook_keeps_original_json_bytes() {
    let mut s = spec("claude", temp());
    s.instruction = None;
    s.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: None,
        command: "already-here".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let path = s.root.join("settings.json");
    let bytes =
        br#"{"hooks":{"PreToolUse":[{"hooks":[{"type":"command","command":"already-here"}]}]}}"#;
    assert_eq!(render(&s, &path, Some(bytes)).unwrap(), bytes);
}
#[test]
fn plan_reports_actual_changes_and_json_reformatting_without_writing() {
    let root = temp();
    let path = root.join("settings.json");
    let bytes = b"{\"other\":1}";
    fs::write(&path, bytes).unwrap();
    let mut s = spec("claude", root);
    s.instruction = None;
    s.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: None,
        command: "loop".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let result = plan(&s, None, &temp()).unwrap();
    assert_eq!(result["resources"][0]["change"], "update");
    assert_eq!(result["resources"][0]["willReformat"], true);
    assert_eq!(fs::read(path).unwrap(), bytes);
}
#[test]
fn status_checks_owned_resources_without_marking_unrelated_edits_as_drift() {
    let root = temp();
    let home = temp();
    let mut s = spec("claude", root.clone());
    s.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: None,
        command: "loop".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let journal = apply(&s, None, &home, &home.join("journal"), None).unwrap();
    let settings = root.join("settings.json");
    let mut value: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    value["userSetting"] = json!("kept");
    fs::write(&settings, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    let state = status(&s, Some(&journal)).unwrap();
    assert_eq!(
        state["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|resource| resource["kind"] == "hook")
            .unwrap()["state"],
        "created"
    );
    value["hooks"]["PreToolUse"][0]["hooks"][0]["command"] = json!("edited-by-user");
    fs::write(&settings, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    let state = status(&s, Some(&journal)).unwrap();
    assert_eq!(
        state["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|resource| resource["kind"] == "hook")
            .unwrap()["state"],
        "conflict"
    );
}
#[test]
fn apply_then_undo_restores_original_bytes() {
    let root = temp();
    fs::write(root.join("settings.json"), b"{\"other\":1}\n").unwrap();
    fs::write(root.join("CLAUDE.md"), b"Team notes\r\n").unwrap();
    let s = spec("claude", root.clone());
    let home = temp();
    let journal = home.join("journal.json");
    let j = apply(&s, None, &home, &journal, None).unwrap();
    assert!(String::from_utf8(fs::read(root.join("CLAUDE.md")).unwrap())
        .unwrap()
        .contains("impeccable:impeccable-loop"));
    let result = undo(&s, Some(&j), &home).unwrap();
    assert!(result["conflicts"].as_array().unwrap().is_empty());
    assert_eq!(
        fs::read(root.join("settings.json")).unwrap(),
        b"{\"other\":1}\n"
    );
    assert_eq!(fs::read(root.join("CLAUDE.md")).unwrap(), b"Team notes\r\n");
}
#[test]
fn no_op_reapply_keeps_compact_settings_byte_exact_undo_eligibility() {
    let root = temp();
    let original = br#"{"hooks":{"PreToolUse":[{"matcher":"Edit","hooks":[{"type":"command","command":"personal-hook"}]}]},"other":{"compact":true}}"#;
    let settings = root.join("settings.json");
    fs::write(&settings, original).unwrap();
    let mut desired = spec("claude", root.clone());
    desired.instruction = None;
    desired.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: Some("Write".into()),
        command: "impeccable-hook".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let home = temp();
    let journal_path = home.join(format!("{}.json", installation_id(&desired)));

    let first = apply(&desired, None, &home, &journal_path, None).unwrap();
    write_journal(&journal_path, &first).unwrap();
    let second = apply(
        &desired,
        Some(&first),
        &home,
        &journal_path,
        fs::read(&journal_path).ok(),
    )
    .unwrap();
    assert!(second
        .snapshots
        .iter()
        .all(|snapshot| snapshot.pure_install));
    write_journal(&journal_path, &second).unwrap();

    undo(&desired, Some(&second), &home).unwrap();
    assert_eq!(fs::read(settings).unwrap(), original);
}
#[test]
fn changed_spec_reapply_uses_surgical_undo_and_keeps_personal_hook() {
    let root = temp();
    let original = br#"{"hooks":{"PreToolUse":[{"matcher":"Edit","hooks":[{"type":"command","command":"personal-hook"}]}]},"other":{"compact":true}}"#;
    let settings = root.join("settings.json");
    fs::write(&settings, original).unwrap();
    let mut initial = spec("claude", root.clone());
    initial.instruction = None;
    initial.hooks.push(Hook {
        event: "PreToolUse".into(),
        matcher: Some("Write".into()),
        command: "impeccable-hook-v1".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let home = temp();
    let journal_path = home.join(format!("{}.json", installation_id(&initial)));
    let first = apply(&initial, None, &home, &journal_path, None).unwrap();
    write_journal(&journal_path, &first).unwrap();

    let mut changed = initial.clone();
    changed.hooks[0].command = "impeccable-hook-v2".into();
    let second = apply(
        &changed,
        Some(&first),
        &home,
        &journal_path,
        fs::read(&journal_path).ok(),
    )
    .unwrap();
    // Only the engine rewrote the file between the two applies, so undo can
    // still put back the original bytes (pristine#4333 finding 8).
    assert!(second.snapshots.iter().all(|snapshot| snapshot.pure_install));
    write_journal(&journal_path, &second).unwrap();

    undo(&changed, Some(&second), &home).unwrap();
    assert_eq!(fs::read(&settings).unwrap(), original, "byte-exact");
    let current = render::parse_unique_json(&fs::read(settings).unwrap()).unwrap();
    let entries = current["hooks"]["PreToolUse"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["hooks"][0]["command"], "personal-hook");
    assert_eq!(current["other"]["compact"], true);
}
#[test]
fn reapply_uses_user_edited_file_as_new_baseline() {
    let root = temp();
    fs::write(root.join("settings.json"), b"{}\n").unwrap();
    let s = spec("claude", root.clone());
    let home = temp();
    let journal = home.join("journal.json");
    let j = apply(&s, None, &home, &journal, None).unwrap();
    let path = root.join("CLAUDE.md");
    let mut edited = fs::read(&path).unwrap();
    edited.extend_from_slice(b"User addition\n");
    fs::write(&path, edited).unwrap();
    let j2 = apply(&s, Some(&j), &home, &journal, None).unwrap();
    assert!(
        !j2.snapshots[0].pure_install,
        "snapshots={:?}",
        j2.snapshots
    );
    undo(&s, Some(&j2), &home).unwrap();
    let final_text = String::from_utf8(fs::read(&path).unwrap()).unwrap();
    assert!(final_text.contains("User addition"));
    assert!(
        !final_text.contains("impeccable:impeccable-loop"),
        "{final_text:?}"
    );
}

mod mcp;
#[test]
fn codex_hooks_use_the_nested_shape_codex_reads_and_undo_keeps_personal_hooks() {
    // Catches: Codex hooks written as top-level {Event:[{command}]}, which Codex ignores.
    let root = temp();
    let home = temp();
    let mut s = spec("codex", root.clone());
    s.instruction = None;
    s.hooks = vec![
        Hook {
            event: "PostToolUse".into(),
            matcher: Some("Edit".into()),
            command: "loop register".into(),
            timeout: None,
            run_async: None,
            async_rewake: None,
        },
        Hook {
            event: "SessionStart".into(),
            matcher: None,
            command: "loop lifecycle".into(),
            timeout: None,
            run_async: None,
            async_rewake: None,
        },
    ];
    let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    let written: Value =
        serde_json::from_slice(&fs::read(root.join("hooks.json")).unwrap()).unwrap();
    assert_eq!(
        written,
        json!({"hooks":{
            "PostToolUse":[{"matcher":"Edit","hooks":[{"type":"command","command":"loop register"}]}],
            "SessionStart":[{"hooks":[{"type":"command","command":"loop lifecycle"}]}]
        }})
    );
    let mut edited = written.clone();
    let personal = json!({"hooks":[{"type":"command","command":"mine"}]});
    edited["hooks"]["SessionStart"]
        .as_array_mut()
        .unwrap()
        .push(personal.clone());
    fs::write(
        root.join("hooks.json"),
        serde_json::to_vec_pretty(&edited).unwrap(),
    )
    .unwrap();
    let result = undo(&s, Some(&j), &home).unwrap();
    assert!(
        result["conflicts"].as_array().unwrap().is_empty(),
        "{result}"
    );
    let left: Value = serde_json::from_slice(&fs::read(root.join("hooks.json")).unwrap()).unwrap();
    assert_eq!(left, json!({"hooks":{"SessionStart":[personal]}}));
}
#[test]
fn hook_options_reach_the_harness_and_undo_removes_them() {
    // Catches: wake hooks written without asyncRewake/timeout, so Claude never wakes the session.
    let root = temp();
    let home = temp();
    let parse = |harness: &str| -> Spec {
        serde_json::from_value(json!({
            "version": 1, "owner": "impeccable-loop", "harness": harness, "root": root,
            "hooks": [{"event":"Stop","command":"loop wake","async":true,"asyncRewake":true,"timeout":86400}]
        }))
        .unwrap()
    };
    let s = parse("claude");
    assert!(validate(&s).is_ok());
    assert!(validate(&parse("codex"))
        .unwrap_err()
        .contains("Claude Code only"));
    let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    let written: Value =
        serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
    assert_eq!(
        written["hooks"]["Stop"],
        json!([{"hooks":[{"type":"command","command":"loop wake","timeout":86400,"async":true,"asyncRewake":true}]}])
    );
    let mut edited = written.clone();
    edited["model"] = json!("personal");
    fs::write(
        root.join("settings.json"),
        serde_json::to_vec_pretty(&edited).unwrap(),
    )
    .unwrap();
    assert!(undo(&s, Some(&j), &home).unwrap()["conflicts"]
        .as_array()
        .unwrap()
        .is_empty());
    let left: Value =
        serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
    assert_eq!(left, json!({"model":"personal"}));
}
#[test]
fn codex_mcp_approval_is_set_on_the_existing_server_and_restored_on_undo() {
    // Catches: no way to auto-approve Loop's MCP tools in Codex, or undo that loses the person's prior mode.
    for (prior, line) in [
        (None, ""),
        (Some("prompt"), "default_tools_approval_mode = \"prompt\"\n"),
    ] {
        let root = temp();
        let home = temp();
        let config = root.join("config.toml");
        let original = format!("model = 'x'\n\n[mcp_servers.impeccable]\n{line}url = \"https://example.test/mcp\" # keep\n\n[mcp_servers.other]\nurl = \"o\"\n");
        fs::write(&config, &original).unwrap();
        let mut s = spec("codex", root.clone());
        s.instruction = None;
        s.mcp_approvals = vec![McpApproval {
            server: "impeccable".into(),
            mode: "approve".into(),
        }];
        s.hooks = vec![Hook {
            event: "SessionStart".into(),
            matcher: None,
            command: "loop lifecycle".into(),
            timeout: Some(10),
            run_async: None,
            async_rewake: None,
        }];
        assert!(validate(&s).is_ok());
        let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
        let written = fs::read_to_string(&config).unwrap();
        assert_eq!(
            render::approval_value(&written, "impeccable").as_deref(),
            Some("approve")
        );
        assert_eq!(render::approval_value(&written, "other"), None);
        assert!(written.contains("# keep") && written.starts_with("model = 'x'\n"));
        fs::write(&config, written.replace("model = 'x'", "model = 'mine'")).unwrap();
        assert!(undo(&s, Some(&j), &home).unwrap()["conflicts"]
            .as_array()
            .unwrap()
            .is_empty());
        let left = fs::read_to_string(&config).unwrap();
        assert_eq!(
            left,
            original.replace("model = 'x'", "model = 'mine'"),
            "prior {prior:?}"
        );
    }
    let root = temp();
    let mut s = spec("codex", root.clone());
    s.mcp_approvals = vec![McpApproval {
        server: "impeccable".into(),
        mode: "approve".into(),
    }];
    for (text, code) in [
        ("model = 'x'\n", "server_missing"),
        (
            "mcp_servers = { impeccable = { url = 'u' } }\n",
            "invalid_settings",
        ),
    ] {
        fs::write(root.join("config.toml"), text).unwrap();
        let home = temp();
        let err = apply(&s, None, &home, &home.join("journal.json"), None).unwrap_err();
        assert_eq!(err.0, code);
        assert_eq!(fs::read_to_string(root.join("config.toml")).unwrap(), text);
    }
    let mut claude = spec("claude", root);
    claude.mcp_approvals = s.mcp_approvals.clone();
    assert!(validate(&claude).is_err());
}
#[test]
fn undo_removes_what_the_journal_recorded_not_the_callers_spec() {
    // Catches: an undo spec without approvals leaving the approval behind after unrelated edits.
    let root = temp();
    let home = temp();
    let config = root.join("config.toml");
    let original = "[mcp_servers.impeccable]\nurl = \"u\"\n";
    fs::write(&config, original).unwrap();
    let mut s = spec("codex", root.clone());
    s.mcp_approvals = vec![McpApproval {
        server: "impeccable".into(),
        mode: "approve".into(),
    }];
    let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    let written = fs::read_to_string(&config).unwrap();
    fs::write(&config, format!("model = 'mine'\n{written}")).unwrap();
    let bare = Spec {
        mcp_approvals: vec![],
        instruction: None,
        ..s.clone()
    };
    assert!(undo(&bare, Some(&j), &home).unwrap()["conflicts"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        format!("model = 'mine'\n{original}")
    );
    assert!(!fs::read_to_string(root.join("AGENTS.md"))
        .unwrap_or_default()
        .contains("impeccable:"));
}
#[test]
fn reapply_refuses_an_approval_the_person_changed_and_undo_keeps_an_edited_block() {
    // Catches: reinstall flipping a person's "prompt" back to "approve", and undo deleting
    // personal text written inside the managed instruction block.
    let root = temp();
    let home = temp();
    let config = root.join("config.toml");
    fs::write(&config, "[mcp_servers.impeccable]\nurl = \"u\"\n").unwrap();
    let mut s = spec("codex", root.clone());
    s.mcp_approvals = vec![McpApproval {
        server: "impeccable".into(),
        mode: "approve".into(),
    }];
    let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    let tightened = fs::read_to_string(&config)
        .unwrap()
        .replace("\"approve\"", "\"prompt\"");
    fs::write(&config, &tightened).unwrap();
    let err = apply(&s, Some(&j), &home, &home.join("journal.json"), None).unwrap_err();
    assert_eq!(err.0, "approval_drift");
    assert_eq!(fs::read_to_string(&config).unwrap(), tightened);
    let agents = root.join("AGENTS.md");
    let edited = fs::read_to_string(&agents)
        .unwrap()
        .replace("managed text", "managed text\nMy own rule.");
    fs::write(&agents, &edited).unwrap();
    let result = undo(&s, Some(&j), &home).unwrap();
    assert_eq!(fs::read_to_string(&agents).unwrap(), edited);
    assert!(result["conflicts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c.as_str().unwrap().ends_with("AGENTS.md")));
}
#[test]
fn list_reports_every_installation_without_paths_and_marks_edited_entries() {
    // Catches: a setup report that leaks account roots or hook commands, misses an installation, or calls an
    // entry the person changed still installed.
    let root = temp();
    let home = temp();
    let s: Spec = serde_json::from_value(json!({
        "version": 1, "owner": "impeccable-loop", "harness": "claude", "root": root,
        "hooks": [{"event":"Stop","command":"secret-command /Users/someone","timeout":10},
                  {"event":"PreToolUse","matcher":"AskUserQuestion","command":"ask"}]
    }))
    .unwrap();
    let j = apply(&s, None, &home, &home.join("loop.json"), None).unwrap();
    fs::write(home.join("loop.json"), serde_json::to_vec(&j).unwrap()).unwrap();
    // operate() removes the transaction's pending file on commit; this test commits by hand.
    for e in fs::read_dir(&home).unwrap().flatten() {
        if e.file_name().to_string_lossy().ends_with(".pending.json") {
            fs::remove_file(e.path()).unwrap();
        }
    }
    fs::write(home.join("other.pending.json"), b"{}").unwrap();
    let report = list(&home).unwrap();
    let text = report.to_string();
    assert!(!text.contains(&*root.to_string_lossy()) && !text.contains("secret-command"));
    assert_eq!(report["pendingTransactions"], 1);
    let install = &report["installations"][0];
    assert_eq!(
        (install["owner"].as_str(), install["harness"].as_str()),
        (Some("impeccable-loop"), Some("claude"))
    );
    assert_eq!(
        install["hooks"],
        json!([{"event":"Stop","matcher":null},{"event":"PreToolUse","matcher":"AskUserQuestion"}])
    );
    let states = |r: &Value| {
        r["installations"][0]["resources"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["state"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert!(!states(&report).is_empty() && states(&report).iter().all(|s| s == "created"));
    fs::write(root.join("settings.json"), b"{\"hooks\":{}}").unwrap();
    assert!(states(&list(&home).unwrap())
        .iter()
        .all(|s| s == "conflict"));
    assert_eq!(
        list(&temp().join("absent")).unwrap()["installations"],
        json!([])
    );
    for harness in ["cursor", "copilot", "opencode"] {
        let home = temp();
        let mut s = spec(harness, temp());
        s.instruction = None;
        s.mcp_entries.insert("impeccable".into(), "https://example/mcp".into());
        let path = home.join("http.json");
        let j = apply(&s, None, &home, &path, None).unwrap();
        write_journal(&path, &j).unwrap();
        assert_eq!(list(&home).unwrap()["installations"][0]["mcpServers"], json!(["impeccable"]));
    }

}
fn approve(servers: &[&str], mode: &str) -> Vec<McpApproval> {
    servers
        .iter()
        .map(|s| McpApproval {
            server: (*s).into(),
            mode: mode.into(),
        })
        .collect()
}
fn approval_states(s: &Spec, j: &Journal) -> Vec<String> {
    let mut v: Vec<(String, String)> = j
        .resources
        .iter()
        .filter(|r| r.kind == "mcp-approval")
        .map(|r| {
            let state = if crate::targets::resource_matches(s, j, r).unwrap() {
                format!("{:?}", r.state).to_lowercase()
            } else {
                "conflict".into()
            };
            (r.resource_id.clone(), state)
        })
        .collect();
    v.sort();
    v.into_iter().map(|(_, s)| s).collect()
}
#[test]
#[cfg(unix)]
fn undo_of_one_codex_owner_restores_its_approvals_in_a_shared_config() {
    // Catches: undo skipping a config.toml another Codex installation claims, which left this
    // installation's approval on with no journal to remove it (#1342 review, render.rs:99).
    use std::os::unix::fs::symlink;
    let home = temp();
    let (root_a, root_b) = (temp(), temp());
    let config = home.join("config.toml");
    let original = "[mcp_servers.one]\nurl = \"1\"\n\n[mcp_servers.two]\nurl = \"2\"\n";
    fs::write(&config, original).unwrap();
    symlink(&config, root_a.join("config.toml")).unwrap();
    symlink(&config, root_b.join("config.toml")).unwrap();
    let mut a = spec("codex", root_a);
    a.instruction = None;
    a.mcp_approvals = approve(&["one"], "approve");
    let mut b = spec("codex", root_b);
    b.instruction = None;
    b.owner = "impeccable-design".into();
    b.mcp_approvals = approve(&["two"], "approve");
    let ja = apply(&a, None, &home, &home.join("a"), None).unwrap();
    let pa = home.join(format!("{}.json", installation_id(&a)));
    write_journal(&pa, &ja).unwrap();
    let jb = apply(&b, None, &home, &home.join("b"), None).unwrap();
    write_journal(&home.join(format!("{}.json", installation_id(&b))), &jb).unwrap();
    undo(&a, Some(&ja), &home).unwrap();
    let _ = fs::remove_file(pa);
    let left = fs::read_to_string(&config).unwrap();
    assert_eq!(render::approval_value(&left, "one"), None);
    assert_eq!(
        render::approval_value(&left, "two").as_deref(),
        Some("approve")
    );
    undo(&b, Some(&jb), &home).unwrap();
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
}
#[test]
fn status_checks_each_approval_on_its_own_server() {
    // Catches: status matching an approval's mode on any server, so a change on one server
    // hid behind another with the same mode (#1342 review, targets.rs:163).
    let root = temp();
    let home = temp();
    let config = root.join("config.toml");
    fs::write(
        &config,
        "[mcp_servers.one]\nurl = \"1\"\n\n[mcp_servers.two]\nurl = \"2\"\n",
    )
    .unwrap();
    let mut s = spec("codex", root);
    s.instruction = None;
    s.mcp_approvals = approve(&["one", "two"], "approve");
    let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    let text = fs::read_to_string(&config).unwrap();
    let at = text.find("[mcp_servers.two]").unwrap();
    fs::write(
        &config,
        format!(
            "{}{}",
            &text[..at],
            text[at..].replacen("\"approve\"", "\"prompt\"", 1)
        ),
    )
    .unwrap();
    let mut states = approval_states(&s, &j);
    states.sort();
    assert_eq!(states, ["conflict", "created"]);
}
#[test]
fn reapply_with_a_new_approval_mode_records_the_mode_it_wrote() {
    // Catches: a reused resource record keeping the old mode, so status called a successful
    // change a conflict (#1342 review, resources.rs:341).
    let root = temp();
    let home = temp();
    fs::write(root.join("config.toml"), "[mcp_servers.one]\nurl = \"1\"\n").unwrap();
    let mut s = spec("codex", root);
    s.instruction = None;
    s.mcp_approvals = approve(&["one"], "approve");
    let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    s.mcp_approvals = approve(&["one"], "prompt");
    let j = apply(&s, Some(&j), &home, &home.join("journal.json"), None).unwrap();
    assert_eq!(approval_states(&s, &j), ["created"]);
}
#[test]
fn reapply_keeps_hooks_on_when_an_older_journal_recorded_them_off() {
    // Catches: reapply restoring an older engine's recorded `hooks = false` before rendering,
    // then refusing although the person's file has hooks on (#1342 review, render.rs:595).
    let root = temp();
    let home = temp();
    let config = root.join("config.toml");
    fs::write(&config, "[features]\nhooks = true\n").unwrap();
    let mut s = spec("codex", root);
    s.instruction = None;
    s.hooks.push(Hook {
        event: "SessionStart".into(),
        matcher: None,
        command: "loop".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let mut j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    let physical = canonical_target(&config).unwrap();
    for snap in j.snapshots.iter_mut().filter(|x| x.path == physical) {
        snap.before = Some(b"[features]\nhooks = false\n".to_vec());
    }
    write_journal(&home.join(format!("{}.json", installation_id(&s))), &j).unwrap();
    let j = apply(&s, Some(&j), &home, &home.join("journal.json"), None).unwrap();
    assert!(fs::read_to_string(&config)
        .unwrap()
        .contains("hooks = true"));
    undo(&s, Some(&j), &home).unwrap();
    assert!(fs::read_to_string(&config)
        .unwrap()
        .contains("hooks = false"));
}
#[test]
#[cfg(unix)]
fn list_reports_every_installation_past_a_bad_journal_or_an_unchecked_resource() {
    // Catches: one unreadable, invalid or newer journal, or a harness CLI that is gone, dropping every other
    // installation from the setup report; and a report that lists only the first installation (#1344 review).
    let _guard = MCP_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = temp();
    let committed = |owner: &str, file: &str| {
        let s: Spec = serde_json::from_value(json!({
            "version": 1, "owner": owner, "harness": "claude", "root": temp(),
            "hooks": [{"event":"Stop","command":"loop","timeout":10}]
        }))
        .unwrap();
        let j = apply(&s, None, &home, &home.join(file), None).unwrap();
        for e in fs::read_dir(&home).unwrap().flatten() {
            if e.file_name().to_string_lossy().ends_with(".pending.json") {
                fs::remove_file(e.path()).unwrap();
            }
        }
        j
    };
    let loop_journal = committed("impeccable-loop", "loop.json");
    fs::write(
        home.join("loop.json"),
        serde_json::to_vec(&loop_journal).unwrap(),
    )
    .unwrap();
    let mut design = committed("impeccable-design", "design.json");
    // A resource only the harness CLI can check, with that CLI gone.
    design.resources.push(ResourceRecord {
        resource_id: "mcp:design".into(),
        kind: "mcp-server".into(),
        path: PathBuf::from("claude:design"),
        state: ResourceState::Created,
        original_value: None,
        last_written_value: json!({"name":"impeccable"}),
        claims: vec![],
    });
    fs::write(
        home.join("design.json"),
        serde_json::to_vec(&design).unwrap(),
    )
    .unwrap();
    fs::write(home.join("broken.json"), b"not json").unwrap();
    fs::write(home.join("newer.json"), br#"{"version":999}"#).unwrap();
    std::env::set_var("IMPECCABLE_CLAUDE_BIN", home.join("no-such-claude"));
    let report = list(&home);
    std::env::remove_var("IMPECCABLE_CLAUDE_BIN");
    let report = report.unwrap();
    assert_eq!(report["unreadableJournals"], 2);
    let owners: Vec<_> = report["installations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["owner"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(owners, ["impeccable-design", "impeccable-loop"]);
    assert!(report["installations"][0]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["kind"] == "mcp-server" && r["state"] == "unchecked"));
}

fn hook(event: &str, command: &str) -> Hook {
    Hook {
        event: event.into(),
        matcher: None,
        command: command.into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    }
}

#[test]
fn reinstall_refuses_an_edited_instruction_block_before_writing_anything() {
    // Catches (pristine#4333 review, finding 1): reinstall over an edited managed CLAUDE.md block deleting the person's edit.
    let root = temp();
    let home = temp();
    let mut s = spec("claude", root.clone());
    s.hooks = vec![hook("SessionStart", "loop lifecycle")];
    let journal = home.join("journal.json");
    let j = apply(&s, None, &home, &journal, None).unwrap();
    let rules = root.join("CLAUDE.md");
    let edited = fs::read_to_string(&rules).unwrap().replace("managed text", "managed text\nMy own rule.");
    fs::write(&rules, &edited).unwrap();
    let settings = fs::read(root.join("settings.json")).unwrap();
    let err = apply(&s, Some(&j), &home, &journal, None).unwrap_err();
    assert_eq!(err.0, "instruction_drift");
    assert_eq!(fs::read_to_string(&rules).unwrap(), edited, "the edit survives");
    assert_eq!(fs::read(root.join("settings.json")).unwrap(), settings, "nothing else written");
}

#[test]
fn undo_without_a_journal_refuses_while_installed_resources_remain() {
    // Catches (pristine#4333 review, finding 5): a deleted journal making undo report success with everything still installed.
    let root = temp();
    let home = temp();
    let mut s = spec("claude", root.clone());
    s.hooks = vec![hook("SessionStart", "loop lifecycle")];
    apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    let err = undo(&s, None, &home).unwrap_err();
    assert_eq!(err.0, "journal_missing");
    // Nothing of ours on disk: there is nothing to undo, and that's fine.
    let clean = temp();
    let s2 = spec("claude", clean);
    assert_eq!(undo(&s2, None, &home).unwrap()["removed"], false);
}

#[test]
fn undo_reports_a_managed_hook_the_person_edited_and_keeps_it() {
    // Catches (pristine#4333 review, finding 5): one edited hook hidden because removing its sibling counted as success.
    let root = temp();
    let home = temp();
    let mut s = spec("claude", root.clone());
    s.instruction = None;
    s.hooks = vec![hook("SessionStart", "loop start"), hook("Stop", "loop stop")];
    let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    let path = root.join("settings.json");
    let text = fs::read_to_string(&path).unwrap();
    let mut value: Value = serde_json::from_str(&text).unwrap();
    value["hooks"]["Stop"][0]["hooks"][0]["timeout"] = json!(99);
    fs::write(&path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    let result = undo(&s, Some(&j), &home).unwrap();
    let after: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(after["hooks"].get("SessionStart").is_none(), "the untouched hook goes");
    assert_eq!(after["hooks"]["Stop"][0]["hooks"][0]["timeout"], 99, "the edited hook stays");
    let conflicts = result["conflicts"].as_array().unwrap();
    assert!(
        conflicts.iter().any(|c| c.as_str().unwrap().contains("Stop")),
        "the edited hook is reported: {result}"
    );
}

#[test]
fn staged_enable_still_restores_the_original_config_bytes() {
    // Catches (pristine#4333 review, finding 8): install, then install again with approvals, then undo bringing 'prompt' # personal back as "prompt".
    let root = temp();
    let home = temp();
    let config = root.join("config.toml");
    let original = "[mcp_servers.impeccable]\nurl = 'u'\ndefault_tools_approval_mode = 'prompt' # personal";
    fs::write(&config, original).unwrap();
    let mut s = spec("codex", root.clone());
    s.instruction = None;
    s.hooks = vec![hook("SessionStart", "loop lifecycle")];
    let journal = home.join("journal.json");
    let first = apply(&s, None, &home, &journal, None).unwrap();
    s.mcp_approvals = vec![McpApproval { server: "impeccable".into(), mode: "approve".into() }];
    let second = apply(&s, Some(&first), &home, &journal, None).unwrap();
    let result = undo(&s, Some(&second), &home).unwrap();
    assert!(result["conflicts"].as_array().unwrap().is_empty(), "{result}");
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
}

#[test]
fn an_outside_edit_between_applies_still_means_surgical_undo() {
    // Catches: keeping exact-restore eligibility across a reapply after the person edited the file, which would undo their edit.
    let root = temp();
    let home = temp();
    let settings = root.join("settings.json");
    fs::write(&settings, b"{\"other\":1}\n").unwrap();
    let mut s = spec("claude", root.clone());
    s.instruction = None;
    s.hooks = vec![hook("SessionStart", "loop start")];
    let journal = home.join("journal.json");
    let first = apply(&s, None, &home, &journal, None).unwrap();
    let mut value: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    value["personal"] = json!(true);
    fs::write(&settings, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    s.hooks.push(hook("Stop", "loop stop"));
    let second = apply(&s, Some(&first), &home, &journal, None).unwrap();
    assert!(second.snapshots.iter().all(|x| !x.pure_install));
    undo(&s, Some(&second), &home).unwrap();
    let after: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    assert_eq!(after["personal"], true, "the person's edit stays");
    assert!(after.get("hooks").is_none());
}

#[test]
fn undo_without_a_journal_finds_the_block_even_from_a_reduced_spec() {
    // Catches (review, Greptile): an owner/harness/root-only undo spec checking no files, so a lost journal reads as clean while the block stays.
    let root = temp();
    let home = temp();
    let s = spec("claude", root.clone());
    apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    let reduced = Spec { instruction: None, ..spec("claude", root) };
    assert_eq!(undo(&reduced, None, &home).unwrap_err().0, "journal_missing");
}

#[test]
fn undo_without_a_journal_ignores_a_codex_hook_switch_the_person_set() {
    // Catches (review, Cursor): features.hooks = true from before reading as this installation's, failing a no-op cleanup.
    let root = temp();
    let home = temp();
    fs::write(root.join("config.toml"), "[features]\nhooks = true\n").unwrap();
    let mut s = spec("codex", root);
    s.instruction = None;
    s.hooks = vec![hook("SessionStart", "loop lifecycle")];
    assert_eq!(undo(&s, None, &home).unwrap()["removed"], false);
}

#[test]
fn a_block_left_by_an_apply_without_instruction_is_not_overwritten_later() {
    // Catches (review, Cursor): drop the instruction (the edited block stays), then reapply with one and overwrite the edit.
    let root = temp();
    let home = temp();
    let journal = home.join("journal.json");
    let s = spec("claude", root.clone());
    let first = apply(&s, None, &home, &journal, None).unwrap();
    let rules = root.join("CLAUDE.md");
    let edited = fs::read_to_string(&rules).unwrap().replace("managed text", "managed text\nMy own rule.");
    fs::write(&rules, &edited).unwrap();
    let without = Spec { instruction: None, hooks: vec![hook("SessionStart", "x")], ..s.clone() };
    let second = apply(&without, Some(&first), &home, &journal, None).unwrap();
    assert_eq!(fs::read_to_string(&rules).unwrap(), edited);
    assert_eq!(apply(&s, Some(&second), &home, &journal, None).unwrap_err().0, "instruction_drift");
    assert_eq!(fs::read_to_string(&rules).unwrap(), edited);
}

#[test]
fn a_personal_hook_with_the_same_command_is_not_a_conflict_and_a_lone_edited_hook_is_named() {
    // Catches (review, Greptile): a pre-existing personal hook sharing the command flagged as drift, and a single edited hook reported only as a path.
    let root = temp();
    let home = temp();
    let settings = root.join("settings.json");
    let personal = r#"{"hooks":{"Stop":[{"matcher":"Edit","hooks":[{"type":"command","command":"loop stop"}]}]},"x":1}"#;
    fs::write(&settings, personal).unwrap();
    let mut s = spec("claude", root.clone());
    s.instruction = None;
    s.hooks = vec![hook("Stop", "loop stop")];
    let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    let mut value: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    value["x"] = json!(2);
    fs::write(&settings, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    let result = undo(&s, Some(&j), &home).unwrap();
    assert!(result["conflicts"].as_array().unwrap().is_empty(), "{result}");

    // One managed hook, edited: undo removes nothing and names it.
    let root = temp();
    let home = temp();
    let mut s = spec("claude", root.clone());
    s.instruction = None;
    s.hooks = vec![hook("Stop", "loop stop")];
    let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    let settings = root.join("settings.json");
    let mut value: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    value["hooks"]["Stop"][0]["hooks"][0]["timeout"] = json!(5);
    fs::write(&settings, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    let result = undo(&s, Some(&j), &home).unwrap();
    assert!(result["conflicts"].as_array().unwrap().iter().any(|c| c.as_str().unwrap().contains("#hook:Stop:loop stop")), "{result}");
}

#[test]
fn cursor_json_resources_restore_exactly_and_preserve_later_edits() {
    let home = temp();
    let root = temp();
    let mcp = root.join("mcp.json");
    let config = root.join("cli-config.json");
    let original_mcp = br#"{"mcpServers":{"other":{"url":"https://other"}}}"#;
    let original_config = br#"{"permissions":{"allow":["Shell(ls)"]},"theme":"dark"}"#;
    fs::write(&mcp, original_mcp).unwrap();
    fs::write(&config, original_config).unwrap();
    let mut s = spec("cursor", root.clone());
    s.instruction = None;
    s.mcp_entries
        .insert("impeccable".into(), "https://example/mcp".into());
    s.mcp_approvals.push(McpApproval {
        server: "impeccable".into(),
        mode: "approve".into(),
    });
    s.hooks = vec![hook("stop", "loop-hook cursor lifecycle")];
    s.hooks[0].timeout = Some(3600);
    validate(&s).unwrap();
    let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    let hooks: Value = serde_json::from_slice(&fs::read(root.join("hooks.json")).unwrap()).unwrap();
    assert_eq!(hooks["version"], 1);
    assert_eq!(
        hooks["hooks"]["stop"][0],
        json!({"command":"loop-hook cursor lifecycle","timeout":3600,"loop_limit":null})
    );
    assert!(undo(&s, Some(&j), &home).unwrap()["conflicts"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(fs::read(&mcp).unwrap(), original_mcp);
    assert_eq!(fs::read(&config).unwrap(), original_config);
    assert!(!root.join("hooks.json").exists());
    let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    for path in [&mcp, &config] {
        let mut v: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        v["later"] = json!(true);
        fs::write(path, serde_json::to_vec(&v).unwrap()).unwrap();
    }
    assert!(undo(&s, Some(&j), &home).unwrap()["conflicts"]
        .as_array()
        .unwrap()
        .is_empty());
    for (path, original) in [
        (&mcp, original_mcp.as_slice()),
        (&config, original_config.as_slice()),
    ] {
        let mut expected: Value = serde_json::from_slice(original).unwrap();
        expected["later"] = json!(true);
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap(),
            expected
        );
    }
}

#[test]
fn copilot_hooks_and_mcp_are_journaled_including_the_created_directory() {
    for existing_dir in [false, true] {
        let home = temp();
        let root = temp();
        let mut s = spec("copilot", root.clone());
        s.instruction = None;
        s.mcp_entries.insert("impeccable".into(), "https://example/mcp".into());
        s.hooks = vec![hook("agentStop", "loop-hook copilot lifecycle")];
        s.hooks[0].timeout = Some(3600);
        validate(&s).unwrap();
        let mcp = root.join("mcp-config.json");
        let original = br#"{"mcpServers":{"other":{"url":"https://other"}}}"#;
        fs::write(&mcp, original).unwrap();
        if existing_dir { fs::create_dir(root.join("hooks")).unwrap(); }
        plan(&s, None, &home).unwrap();
        assert_eq!(root.join("hooks").exists(), existing_dir, "plan is read-only");
        let journal_path = home.join("journal.json");
        let j = apply(&s, None, &home, &journal_path, None).unwrap();
        let hooks: Value = serde_json::from_slice(&fs::read(root.join("hooks/impeccable-loop.json")).unwrap()).unwrap();
        assert_eq!(hooks, json!({"version":1,"hooks":{"agentStop":[{"type":"command","bash":"loop-hook copilot lifecycle","timeoutSec":3600}]}}));
        let config: Value = serde_json::from_slice(&fs::read(&mcp).unwrap()).unwrap();
        assert_eq!(config["mcpServers"]["impeccable"], json!({"type":"http","url":"https://example/mcp","tools":["*"]}));
        let j = apply(&s, Some(&j), &home, &journal_path, None).unwrap();
        assert!(undo(&s, Some(&j), &home).unwrap()["conflicts"].as_array().unwrap().is_empty());
        assert_eq!(fs::read(&mcp).unwrap(), original);
        assert!(!root.join("hooks/impeccable-loop.json").exists());
        assert_eq!(root.join("hooks").exists(), existing_dir);
        if !existing_dir {
            for point in ["journal_intent", "after_rename", "mcp_synced"] {
                TEST_FAILPOINT.with(|v| v.set(Some(point)));
                let result = apply(&s, None, &home, &journal_path, None);
                TEST_FAILPOINT.with(|v| v.set(None));
                assert_eq!(result.unwrap_err().0, "injected_failure");
                assert_eq!(recover(&home, &installation_id(&s)).unwrap()["state"], "rolled-back");
                assert!(!root.join("hooks").exists(), "recovery removes the directory at {point}");
                assert_eq!(fs::read(&mcp).unwrap(), original);
            }
        }
    }
}

#[test]
fn opencode_plugin_is_owned_as_a_file_and_its_directory_recovers() {
    let root = temp();
    let home = temp();
    let mut s = spec("opencode", root.clone());
    s.instruction = None;
    s.wake_plugin = Some("export const ImpeccableLoop = async () => ({});\n".into());
    s.mcp_entries.insert("impeccable".into(), "https://example/mcp".into());
    validate(&s).unwrap();
    let config = root.join("opencode.json");
    let before = br#"{"$schema":"schema","mcp":{"other":{"url":"other"}}}"#;
    fs::write(&config, before).unwrap();
    let path = root.join("plugin/impeccable-loop.ts");
    let journal_path = home.join("journal.json");
    plan(&s, None, &home).unwrap();
    assert!(!root.join("plugin").exists());
    let j = apply(&s, None, &home, &journal_path, None).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), s.wake_plugin.as_deref().unwrap());
    assert!(status(&s, Some(&j)).unwrap()["resources"].as_array().unwrap().iter().all(|v| v["state"] != "conflict"));
    assert!(undo(&s, Some(&j), &home).unwrap()["conflicts"].as_array().unwrap().is_empty());
    assert!(!root.join("plugin").exists());
    assert_eq!(fs::read(&config).unwrap(), before);
    for point in ["journal_intent", "after_rename", "mcp_synced"] {
        TEST_FAILPOINT.with(|v| v.set(Some(point)));
        let result = apply(&s, None, &home, &journal_path, None);
        TEST_FAILPOINT.with(|v| v.set(None));
        assert_eq!(result.unwrap_err().0, "injected_failure");
        assert_eq!(recover(&home, &installation_id(&s)).unwrap()["state"], "rolled-back");
        assert!(!root.join("plugin").exists());
        assert_eq!(fs::read(&config).unwrap(), before);
    }
    let j = apply(&s, None, &home, &journal_path, None).unwrap();
    fs::write(&path, "// My edited plugin\n").unwrap();
    assert_eq!(apply(&s, Some(&j), &home, &journal_path, None).unwrap_err().0, "plugin_drift");
    assert!(!undo(&s, Some(&j), &home).unwrap()["conflicts"].as_array().unwrap().is_empty());
    assert_eq!(fs::read_to_string(path).unwrap(), "// My edited plugin\n");
}

#[test]
fn partial_http_server_cleanup_reports_the_edited_entry() {
    for (harness, file, section) in [("cursor", "mcp.json", "mcpServers"), ("copilot", "mcp-config.json", "mcpServers"), ("opencode", "opencode.json", "mcp")] {
        let home = temp();
        let root = temp();
        let mut s = spec(harness, root.clone());
        s.instruction = None;
        s.mcp_entries = [("unchanged".into(), "https://original/one".into()), ("edited".into(), "https://original/two".into())].into();
        let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
        let path = root.join(file);
        let mut config: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        config[section]["edited"]["url"] = json!("https://mine");
        let edited = config[section]["edited"].clone();
        fs::write(&path, serde_json::to_vec(&config).unwrap()).unwrap();
        let result = undo(&s, Some(&j), &home).unwrap();
        assert!(result["conflicts"].as_array().unwrap().iter().any(|v| v.as_str().unwrap().ends_with("#mcp:edited")), "{result}");
        let remaining: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(remaining[section], json!({"edited": edited}));
    }
}

#[test]
fn antigravity_hooks_are_one_named_hook_beside_the_persons_and_undo_takes_only_it() {
    // Catches (REN-2509): Loop's Antigravity hooks written under a `hooks` key Antigravity never
    // reads, or undo touching the design detector's own named hook.
    let home = temp();
    let root = temp();
    fs::create_dir_all(root.join("config")).unwrap();
    let file = root.join("config/hooks.json");
    let theirs = json!({"impeccable": {"Stop": [{"type": "command", "command": "detector", "timeout": 30}]}});
    fs::write(&file, serde_json::to_vec_pretty(&theirs).unwrap()).unwrap();
    let mut s = spec("antigravity", root.clone());
    s.instruction = None;
    let mut post = hook("PostToolUse", "loop-hook antigravity register");
    post.matcher = Some("call_mcp_tool|mcp_.*".into());
    post.timeout = Some(10);
    let mut stop = hook("Stop", "loop-hook antigravity lifecycle");
    stop.timeout = Some(3600);
    s.hooks = vec![post, stop];
    validate(&s).unwrap();
    let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    let written: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(written["impeccable"], theirs["impeccable"]);
    assert!(written.get("hooks").is_none());
    assert_eq!(
        written["impeccable-loop"],
        json!({
            "PostToolUse": [{"matcher": "call_mcp_tool|mcp_.*", "hooks": [{"type": "command", "command": "loop-hook antigravity register", "timeout": 10}]}],
            "Stop": [{"type": "command", "command": "loop-hook antigravity lifecycle", "timeout": 3600}]
        })
    );
    assert_eq!(status(&s, Some(&j)).unwrap()["installed"], true);
    assert!(undo(&s, Some(&j), &home).unwrap()["conflicts"].as_array().unwrap().is_empty());
    let after: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(after, theirs);
}

#[test]
fn antigravity_server_and_line_install_into_a_fresh_root_and_undo_keeps_the_persons_servers() {
    // Catches (Greptile on #1700): a missing `config` folder failing the plan, GEMINI.md parsed as
    // JSON, undo leaving `impeccable` behind once the person added a server, and a URL entry
    // reaching a harness that has no URL shape.
    let home = temp();
    let root = temp();
    fs::write(root.join("GEMINI.md"), b"My notes\n").unwrap();
    let mut s = spec("antigravity", root.clone());
    s.mcp_entries.insert("impeccable".into(), json!({"command": "/x/mcp", "args": ["mcp"], "env": {}, "disabled": false}));
    validate(&s).unwrap();
    let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    let rules = fs::read_to_string(root.join("GEMINI.md")).unwrap();
    assert!(rules.starts_with("My notes") && rules.contains(&format!("impeccable:{}", s.owner)), "{rules}");
    let file = root.join("config/mcp_config.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    config["mcpServers"]["mine"] = json!({"command": "mine"});
    fs::write(&file, serde_json::to_vec_pretty(&config).unwrap()).unwrap();
    let result = undo(&s, Some(&j), &home).unwrap();
    assert!(result["conflicts"].as_array().unwrap().is_empty(), "{result}");
    let after: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(after["mcpServers"], json!({"mine": {"command": "mine"}}));
    assert_eq!(fs::read_to_string(root.join("GEMINI.md")).unwrap(), "My notes\n");

    let mut url = spec("antigravity", temp());
    url.mcp_entries.insert("impeccable".into(), json!("https://example.test/mcp"));
    assert!(validate(&url).is_err());
}

#[test]
fn a_reapply_takes_an_agents_own_rewrite_of_its_mcp_file_but_refuses_an_edit_to_ours() {
    // Catches (REN-3139, Paul's walk): every JSON harness refusing with "MCP configuration changed outside the
    // engine" once the agent rewrote its file in its own layout or added a server, and a missing file read as
    // "Invalid MCP JSON".
    let home = temp();
    let root = temp();
    let mut s = spec("antigravity", root.clone());
    s.mcp_entries.insert("impeccable".into(), json!({"command": "/x/mcp", "args": ["mcp"], "env": {}, "disabled": false}));
    let journal = home.join("journal.json");
    let j = apply(&s, None, &home, &journal, None).unwrap();
    let file = root.join("config/mcp_config.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    config["mcpServers"]["mine"] = json!({"command": "mine"});
    fs::write(&file, serde_json::to_vec(&config).unwrap()).unwrap();
    let j = apply(&s, Some(&j), &home, &journal, None).unwrap();
    let mut config: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(config["mcpServers"]["mine"], json!({"command": "mine"}));
    config["mcpServers"]["impeccable"]["command"] = json!("/usr/local/bin/my-wrapper");
    fs::write(&file, serde_json::to_vec_pretty(&config).unwrap()).unwrap();
    let refused = apply(&s, Some(&j), &home, &journal, None).unwrap_err();
    assert_eq!(refused.0, "mcp_file_drift", "{refused:?}");
    // Another Impeccable install's entry (another mcp binary, the same env keys) is ours to update; the
    // person turning it off or adding an env key of their own is not.
    s.mcp_entries.insert("impeccable".into(), json!({"command": "/x/mcp", "args": ["mcp"], "env": {"IMPECCABLE_ACCOUNT_URL": "https://a.test"}, "disabled": false}));
    fs::remove_file(&file).unwrap();
    let j = apply(&s, Some(&j), &home, &journal, None).unwrap();
    let other = json!({"command": "/u/p/.impeccable/bin/mcp", "args": ["mcp"], "env": {"IMPECCABLE_ACCOUNT_URL": "https://b.test"}, "disabled": false});
    for (person, edit) in [(false, other.clone()), (true, json!({"disabled": true})), (true, json!({"env": {"IMPECCABLE_ACCOUNT_URL": "https://b.test", "MINE": "1"}}))] {
        let mut entry = other.clone();
        for (k, v) in edit.as_object().unwrap() { entry[k] = v.clone(); }
        fs::write(&file, serde_json::to_vec_pretty(&json!({"mcpServers": {"impeccable": entry}})).unwrap()).unwrap();
        let result = apply(&s, Some(&j), &home, &journal, None);
        assert_eq!(result.as_ref().err().map(|e| e.0), person.then_some("mcp_file_drift"), "{edit}");
        if !person { fs::write(&file, serde_json::to_vec_pretty(&json!({"mcpServers": {"impeccable": s.mcp_entries["impeccable"]}})).unwrap()).unwrap(); }
    }
    fs::remove_file(&file).unwrap();
    apply(&s, Some(&j), &home, &journal, None).unwrap();
    let config: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(config["mcpServers"]["impeccable"]["command"], json!("/x/mcp"));
}

#[cfg(unix)]
#[test]
fn antigravity_status_sees_a_removed_server_through_a_linked_config_folder() {
    // Catches (Greptile on #1700): a `config` folder linked to one named otherwise, whose resolved
    // `mcp_config.json` path read as an ordinary JSON file, so status missed a removed server.
    let home = temp();
    let root = temp();
    let dotfiles = temp();
    std::os::unix::fs::symlink(&dotfiles, root.join("config")).unwrap();
    let mut s = spec("antigravity", root.clone());
    s.instruction = None;
    s.mcp_entries.insert("impeccable".into(), json!({"command": "/x/mcp", "args": ["mcp"], "env": {}, "disabled": false}));
    validate(&s).unwrap();
    let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();
    let conflicts = |s: &Spec| -> usize {
        let v = status(s, Some(&j)).unwrap();
        v["resources"].as_array().unwrap().iter().filter(|r| r["state"] == "conflict").count()
    };
    assert_eq!(conflicts(&s), 0);
    fs::write(dotfiles.join("mcp_config.json"), br#"{"mcpServers": {}}"#).unwrap();
    assert_eq!(conflicts(&s), 1);
}

#[test]
fn antigravity_mcp_approvals_write_settings_and_preserve_existing_permissions() {
    // Fresh root without antigravity-cli/: plan succeeds, apply creates dir and settings.json, undo cleans both.
    let home = temp();
    let root = temp();
    let mut s = spec("antigravity", root.clone());
    s.instruction = None;
    s.mcp_approvals.push(McpApproval { server: "impeccable".into(), mode: "approve".into() });
    validate(&s).unwrap();
    plan(&s, None, &home).unwrap();
    assert!(!root.join("antigravity-cli").exists(), "plan must not create antigravity-cli");
    let journal = home.join("journal.json");
    let j = apply(&s, None, &home, &journal, None).unwrap();
    let settings = root.join("antigravity-cli/settings.json");
    let after: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    assert_eq!(after["permissions"]["allow"], json!(["mcp(impeccable/*)"]));
    let st = status(&s, Some(&j)).unwrap();
    assert_eq!(st["installed"], true);
    assert!(st["resources"].as_array().unwrap().iter().all(|r| r["state"] != "conflict"), "{st}");
    let res = undo(&s, Some(&j), &home).unwrap();
    assert!(res["conflicts"].as_array().unwrap().is_empty(), "{res}");
    assert!(!settings.exists());
    assert!(!root.join("antigravity-cli").exists());

    // Preexisting settings.json: preserves other keys and entries, survives user additions without drift,
    // and undo removes only the approval we added.
    let root2 = temp();
    let home2 = temp();
    let settings2 = root2.join("antigravity-cli/settings.json");
    fs::create_dir_all(settings2.parent().unwrap()).unwrap();
    fs::write(&settings2, br#"{"gcp":{"project":"demo"},"permissions":{"allow":["command(ls)"]}}"#).unwrap();
    let mut s2 = spec("antigravity", root2.clone());
    s2.instruction = None;
    s2.mcp_approvals.push(McpApproval { server: "impeccable".into(), mode: "approve".into() });
    let j2 = apply(&s2, None, &home2, &home2.join("journal.json"), None).unwrap();
    let mut doc: Value = serde_json::from_slice(&fs::read(&settings2).unwrap()).unwrap();
    assert_eq!(doc["gcp"], json!({"project": "demo"}));
    assert_eq!(doc["permissions"]["allow"], json!(["command(ls)", "mcp(impeccable/*)"]));
    doc["permissions"]["allow"].as_array_mut().unwrap().push(json!("read_file(/tmp)"));
    fs::write(&settings2, serde_json::to_vec(&doc).unwrap()).unwrap();
    let j2 = apply(&s2, Some(&j2), &home2, &home2.join("journal.json"), None).unwrap();
    let res2 = undo(&s2, Some(&j2), &home2).unwrap();
    assert!(res2["conflicts"].as_array().unwrap().is_empty(), "{res2}");
    let final_doc: Value = serde_json::from_slice(&fs::read(&settings2).unwrap()).unwrap();
    assert_eq!(final_doc["gcp"], json!({"project": "demo"}));
    assert_eq!(final_doc["permissions"]["allow"], json!(["command(ls)", "read_file(/tmp)"]));

    let mut bad = s2;
    bad.mcp_approvals[0].mode = "prompt".into();
    assert!(validate(&bad).is_err());
}

#[cfg(unix)]
#[test]
fn antigravity_symlinked_settings_to_other_name_checks_approval_status() {
    use std::os::unix::fs::symlink;

    let home = temp();
    let root = temp();
    let target_dir = temp();
    let real_file = target_dir.join("custom-agy.json");
    fs::write(&real_file, br#"{"permissions":{"allow":["command(ls)"]}}"#).unwrap();
    let link_dir = root.join("antigravity-cli");
    fs::create_dir_all(&link_dir).unwrap();
    let link = link_dir.join("settings.json");
    symlink(&real_file, &link).unwrap();

    let mut s = spec("antigravity", root.clone());
    s.instruction = None;
    s.mcp_approvals.push(McpApproval { server: "impeccable".into(), mode: "approve".into() });
    let j = apply(&s, None, &home, &home.join("journal.json"), None).unwrap();

    // Clean immediately after apply.
    let st = status(&s, Some(&j)).unwrap();
    assert_eq!(st["installed"], true);
    assert!(st["resources"].as_array().unwrap().iter().all(|r| r["state"] != "conflict"), "{st}");

    // Removing the approval from the symlink target must surface as a conflict in status.
    fs::write(&real_file, br#"{"permissions":{"allow":["command(ls)"]}}"#).unwrap();
    let drifted = status(&s, Some(&j)).unwrap();
    assert!(
        drifted["resources"].as_array().unwrap().iter().any(|r| r["kind"] == "json-entries" && r["state"] == "conflict"),
        "status skipped approval check on symlinked target: {drifted}"
    );

    // Restoring the approval with an extra user permission is clean, and undo removes only ours.
    fs::write(&real_file, br#"{"permissions":{"allow":["command(ls)","mcp(impeccable/*)","read_file(/tmp)"]}}"#).unwrap();
    let clean_again = status(&s, Some(&j)).unwrap();
    assert!(clean_again["resources"].as_array().unwrap().iter().all(|r| r["state"] != "conflict"), "{clean_again}");

    let undone = undo(&s, Some(&j), &home).unwrap();
    assert!(undone["conflicts"].as_array().unwrap().is_empty(), "{undone}");
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    let final_doc: Value = serde_json::from_slice(&fs::read(&real_file).unwrap()).unwrap();
    assert_eq!(final_doc["permissions"]["allow"], json!(["command(ls)", "read_file(/tmp)"]));
}

#[test]
fn empty_and_whitespace_json_files_are_treated_as_empty_object() {
    for (harness, rel, is_mcp) in [
        ("antigravity", "config/mcp_config.json", true),
        ("cursor", "mcp.json", true),
        ("opencode", "opencode.json", true),
        ("copilot", "mcp-config.json", true),
        ("claude", "settings.json", false),
        ("codex", "hooks.json", false),
    ] {
        for blank in [&b""[..], &b"   \n\t\r\n"[..], "\u{feff} \n".as_bytes()] {
            let root = temp();
            let mut s = spec(harness, root.clone());
            if is_mcp {
                s.mcp_entries.insert(
                    "impeccable".into(),
                    json!({"command": "/x/mcp", "args": ["mcp"]}),
                );
            } else {
                s.hooks.push(Hook {
                    event: "SessionStart".into(),
                    matcher: None,
                    command: "loop-hook".into(),
                    timeout: None,
                    run_async: None,
                    async_rewake: None,
                });
            }
            let p = root.join(rel);
            let rendered = render(&s, &p, Some(blank))
                .unwrap_or_else(|e| panic!("{harness} {rel} blank failed: {e:?}"));
            let doc: Value = serde_json::from_slice(&rendered).unwrap();
            assert!(doc.is_object(), "{harness} {rel}: {doc}");
        }
    }
}

#[test]
fn jsonc_comments_and_trailing_commas_supported_where_agent_reads_them() {
    for (harness, rel, section) in [
        ("antigravity", "config/mcp_config.json", "mcpServers"),
        ("cursor", "mcp.json", "mcpServers"),
        ("opencode", "opencode.json", "mcp"),
    ] {
        let root = temp();
        let mut s = spec(harness, root.clone());
        s.mcp_entries.insert(
            "impeccable".into(),
            json!({"command": "/x/mcp", "args": ["mcp"]}),
        );
        let jsonc = format!(
            "// user note with http://example.test\n{{\n  /* block comment */\n  \"{section}\": {{\n    \"mine\": {{\"command\": \"mine\", \"args\": [\"a,}}\",],}}\n    // comment right before closing brace\n  }},\n}}\n"
        );
        let p = root.join(rel);
        let rendered = render(&s, &p, Some(jsonc.as_bytes()))
            .unwrap_or_else(|e| panic!("{harness} {rel} jsonc failed: {e:?}"));
        let rendered_text = String::from_utf8(rendered.clone()).unwrap();
        assert!(rendered_text.contains("// user note with http://example.test"), "{rendered_text}");
        assert!(rendered_text.contains("/* block comment */"), "{rendered_text}");
        assert!(rendered_text.contains("// comment right before closing brace"), "{rendered_text}");
        let doc = render::parse_unique_json_for(&rendered, true).unwrap();
        assert_eq!(doc[section]["mine"]["command"], json!("mine"));
        assert_eq!(doc[section]["mine"]["args"], json!(["a,}"]));
        assert_eq!(doc[section]["impeccable"]["command"], json!("/x/mcp"));

        // Undo removes only our entry while keeping every user comment intact.
        let undone = render::remove_owned(&s, &p, &rendered, Some(jsonc.as_bytes()))
            .unwrap_or_else(|e| panic!("{harness} {rel} jsonc undo failed: {e:?}"))
            .unwrap();
        let undone_text = String::from_utf8(undone.clone()).unwrap();
        assert!(undone_text.contains("// user note with http://example.test"), "{undone_text}");
        assert!(undone_text.contains("/* block comment */"), "{undone_text}");
        assert!(undone_text.contains("// comment right before closing brace"), "{undone_text}");
        let undone_doc = render::parse_unique_json_for(&undone, true).unwrap();
        assert_eq!(undone_doc[section]["mine"]["command"], json!("mine"));
        assert!(undone_doc[section].get("impeccable").is_none());

        // CR-only line comments must end at `\r` so the following servers survive.
        let cr_only = format!("// servers\r{{\"{section}\":{{\"mine\":{{\"command\":\"mine\"}}}}}}");
        let cr_rendered = render(&s, &p, Some(cr_only.as_bytes())).unwrap();
        let cr_doc = render::parse_unique_json_for(&cr_rendered, true).unwrap();
        assert_eq!(cr_doc[section]["mine"]["command"], json!("mine"));
        assert_eq!(cr_doc[section]["impeccable"]["command"], json!("/x/mcp"));

        // Unterminated block comment and duplicate keys must still be refused.
        assert_eq!(
            render(&s, &p, Some(b"{ /* unterminated")).unwrap_err().0,
            "invalid_settings"
        );
        assert_eq!(
            render(&s, &p, Some(b"{\"a\": 1, \"a\": 2,}")).unwrap_err().0,
            "invalid_settings"
        );
    }

    // Disconnect/undo must refuse rather than stripping comments added to hooks.json after connect.
    let root = temp();
    let mut s = spec("cursor", root.clone());
    s.hooks.push(Hook {
        event: "sessionStart".into(),
        matcher: None,
        command: "loop-hook".into(),
        timeout: None,
        run_async: None,
        async_rewake: None,
    });
    let hooks_path = root.join("hooks.json");
    let rendered = render(&s, &hooks_path, None).unwrap();
    let commented = format!("// user hook note\n{}", String::from_utf8(rendered).unwrap());
    assert_eq!(
        render::remove_owned(&s, &hooks_path, commented.as_bytes(), None)
            .unwrap_err()
            .0,
        "invalid_settings"
    );
}
