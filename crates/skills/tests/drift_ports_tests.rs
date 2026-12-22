//! Ports of the upstream Aug 17-31 `tests/skills-cli.test.js` scenarios that
//! rode along with the drift fixes:
//!
//! * 5d932f9f (#479): safe mkdtemp staging + downloadFile error handling
//! * af2e8b3a: bundle downloads stream to disk (no in-memory buffering)
//! * 7b945856: Claude agent installation (.claude/agents)
//! * 16a218e6: home-scoped agent freshness in `check`
//! * d2a9efb9: inferred home-rooted updates keep agentScope 'user'
//! * #1190: global hooks written to home for Claude, Codex, and Cursor
//! * 665c51b9 (#604): Windows hook migration dedupe (separator normalization)
//!
//! Where the JS asserted on `node ".../hook.mjs"` command forms, the
//! launcher-era engine writes `"<skill>/scripts/impeccable" hook`; those
//! assertions are adapted to the launcher form the bundle ships today.

use std::collections::HashMap;
use std::path::PathBuf;

use impeccable_common::{jsp, Io};
use impeccable_skills::bundle::{self, download_file_with, FetchResponse};
use impeccable_skills::hook_manifest::merge_hook_manifests;
use impeccable_skills::providers::{Scope, Sys};
use serde_json::{json, Value};

fn temp_root(name: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("impeccable-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp root");
    // Like Node's `realpathSync`: no `\\?\` verbatim prefix on Windows, so the
    // `/`-joined paths these tests build under this root still resolve (the
    // kernel takes a verbatim path literally and rejects a forward slash).
    let real = dir.canonicalize().unwrap().to_string_lossy().into_owned();
    real.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(real)
}

fn write(path: &str, content: &str) {
    let p = std::path::Path::new(path);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// JS: createFakeUniversalBundle(root, providers).
fn create_fake_universal_bundle(root: &str, providers: &[&str]) -> String {
    let bundle_root = format!("{root}/universal-bundle");
    for provider in providers {
        let skill_dir = format!("{bundle_root}/{provider}/skills/impeccable");
        write(
            &format!("{skill_dir}/SKILL.md"),
            &format!("---\nname: impeccable\nversion: 9.9.9-local\n---\n\nLocal deterministic bundle for {provider}.\n"),
        );
        write(&format!("{skill_dir}/scripts/context.mjs"), "console.log(\"local bundle context\");\n");
        // Real bundles ship the launcher; a user-scope Claude hook counts as
        // current only when the launcher it names exists.
        write(&format!("{skill_dir}/scripts/impeccable"), "#!/bin/sh\n");
    }
    if providers.contains(&".claude") {
        write(
            &format!("{bundle_root}/.claude/settings.json"),
            &json!({
                "description": "fresh claude hook",
                // Real bundles carry SessionStart (buildClaudeSettingsManifest,
                // #811); a user hook without it is not current (#1307).
                "hooks": { "SessionStart": [{ "hooks": [{ "type": "command", "command": "node \".claude/skills/impeccable/scripts/hook.mjs\"" }] }], "PostToolUse": [{ "matcher": "Edit|Write", "hooks": [{ "type": "command", "command": "node \".claude/skills/impeccable/scripts/hook.mjs\"" }] }], "Stop": [{ "hooks": [{ "type": "command", "command": "node \".claude/skills/impeccable/scripts/hook.mjs\"" }] }] },
            })
            .to_string(),
        );
        write(
            &format!("{bundle_root}/.claude/agents/impeccable-finish-reviewer.md"),
            "---\nname: impeccable-finish-reviewer\ndescription: Reviews a finished build.\n---\nClaude reviewer body.\n",
        );
    }
    if providers.contains(&".cursor") {
        write(
            &format!("{bundle_root}/.cursor/hooks.json"),
            &json!({
                "version": 1,
                "hooks": { "preToolUse": [{ "command": "node \".cursor/skills/impeccable/scripts/hook-before-edit.mjs\"" }] },
            })
            .to_string(),
        );
        write(
            &format!("{bundle_root}/.cursor/agents/impeccable-finish-reviewer.md"),
            "---\nname: impeccable-finish-reviewer\ndescription: Reviews a finished build.\nmodel: inherit\nreadonly: true\nis_background: false\n---\nCursor reviewer body.\n",
        );
    }
    if providers.contains(&".agents") {
        write(
            &format!("{bundle_root}/.codex/hooks.json"),
            &json!({
                "hooks": { "PostToolUse": [{ "matcher": "apply_patch", "hooks": [{ "type": "command", "command": "node \".codex/skills/impeccable/scripts/hook.mjs\"" }] }] },
            })
            .to_string(),
        );
        write(
            &format!("{bundle_root}/.codex/agents/impeccable_finish_reviewer.toml"),
            "name = \"impeccable_finish_reviewer\"\ndescription = \"Reviews a finished build.\"\ndeveloper_instructions = '''\nCodex reviewer body.\n'''\n",
        );
        write(
            &format!("{bundle_root}/.codex/agents/impeccable_asset_producer.toml"),
            "name = \"impeccable_asset_producer\"\ndescription = \"Produces assets.\"\ndeveloper_instructions = '''\nSee [component-review.md](../../.agents/skills/impeccable/reference/component-review.md) and run `.agents/skills/impeccable/scripts/impeccable comp-spec --crop hero`.\n'''\n",
        );
    }
    if providers.contains(&".github") {
        write(
            &format!("{bundle_root}/.github/hooks/impeccable.json"),
            &json!({
                "version": 1,
                "hooks": { "postToolUse": [{
                    "type": "command",
                    "matcher": "edit|create|apply_patch",
                    "bash": "[ ! -f \"$(git rev-parse --show-toplevel)/.github/skills/impeccable/scripts/impeccable\" ] || \"$(git rev-parse --show-toplevel)/.github/skills/impeccable/scripts/impeccable\" hook",
                    "timeoutSec": 5
                }] },
            })
            .to_string(),
        );
        write(
            &format!("{bundle_root}/.github/agents/impeccable-finish-reviewer.agent.md"),
            "---\nname: impeccable-finish-reviewer\ndescription: Reviews a finished build.\n---\nCopilot reviewer body.\n",
        );
        write(
            &format!("{bundle_root}/.github/agents/impeccable-asset-producer.agent.md"),
            "---\nname: impeccable-asset-producer\ndescription: Produces assets.\n---\nCopilot producer body.\n",
        );
    }
    bundle_root
}

struct Run {
    stdout: String,
    stderr: String,
    code: i32,
}

fn run_cli(args: &[&str], cwd: &str, env: &HashMap<String, String>) -> Run {
    let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let (mut io, captured) = Io::captured("", PathBuf::from(cwd), env.clone());
    let code = impeccable_skills::run(&argv, &mut io);
    drop(io);
    let stdout = String::from_utf8_lossy(&captured.stdout.borrow()).into_owned();
    let stderr = String::from_utf8_lossy(&captured.stderr.borrow()).into_owned();
    Run { stdout, stderr, code }
}

fn base_env(home: &str, tmp: &str, bundle: &str) -> HashMap<String, String> {
    let mut env = HashMap::new();
    // `os.homedir()` reads USERPROFILE on Windows and HOME on posix, so a
    // fixture home has to name both or the verb writes into the real profile.
    env.insert("HOME".to_string(), home.to_string());
    env.insert("USERPROFILE".to_string(), home.to_string());
    env.insert("TMPDIR".to_string(), tmp.to_string());
    env.insert("TEMP".to_string(), tmp.to_string());
    env.insert("IMPECCABLE_BUNDLE_PATH".to_string(), bundle.to_string());
    env
}

fn sys_for(cwd: &str, env: &HashMap<String, String>) -> Sys {
    Sys::new(env.clone(), cwd.to_string())
}

// ─── downloadFile (#479) ─────────────────────────────────────────────────────

fn response(status: u16, location: Option<&str>, body: &str) -> FetchResponse {
    FetchResponse {
        status,
        location: location.map(str::to_string),
        body: Box::new(std::io::Cursor::new(body.as_bytes().to_vec())),
    }
}

#[test]
fn download_file_200_writes_body_to_dest_with_wx_flag() {
    let root = temp_root("dl-wx");
    let dest = format!("{root}/out.bin");
    let mut fetch = |_url: &str| Ok(response(200, None, "hello"));
    download_file_with("https://example.com/file", &dest, &mut fetch).unwrap();
    assert_eq!(read(&dest), "hello");
    // A second download onto the same dest fails (wx) and leaves the file.
    let err = download_file_with("https://example.com/file", &dest, &mut fetch).unwrap_err();
    assert!(err.contains("EEXIST"), "{err}");
    assert_eq!(read(&dest), "hello");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn download_file_404_throws_and_dest_does_not_exist() {
    let root = temp_root("dl-404");
    let dest = format!("{root}/out.bin");
    let mut fetch = |_url: &str| Ok(response(404, None, "not found"));
    let err = download_file_with("https://example.com/missing", &dest, &mut fetch).unwrap_err();
    assert_eq!(err, "HTTP 404");
    assert!(!std::path::Path::new(&dest).exists());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn download_file_redirect_302_to_200_follows_location() {
    let root = temp_root("dl-302");
    let dest = format!("{root}/out.bin");
    let mut calls = 0;
    let mut fetch = |url: &str| {
        calls += 1;
        if url == "https://example.com/start" {
            Ok(response(302, Some("https://example.com/final"), ""))
        } else {
            assert_eq!(url, "https://example.com/final");
            Ok(response(200, None, "final body"))
        }
    };
    download_file_with("https://example.com/start", &dest, &mut fetch).unwrap();
    assert_eq!(calls, 2);
    assert_eq!(read(&dest), "final body");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn download_file_redirect_to_404_throws_and_dest_does_not_exist() {
    let root = temp_root("dl-302-404");
    let dest = format!("{root}/out.bin");
    let mut fetch = |url: &str| {
        if url.contains("/start") {
            Ok(response(302, Some("https://example.com/bad"), ""))
        } else {
            Ok(response(404, None, "error"))
        }
    };
    let err = download_file_with("https://example.com/start", &dest, &mut fetch).unwrap_err();
    assert_eq!(err, "HTTP 404");
    assert!(!std::path::Path::new(&dest).exists());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn download_file_redirect_to_http_throws_non_https() {
    let root = temp_root("dl-http-redirect");
    let dest = format!("{root}/out.bin");
    let mut fetch = |_url: &str| Ok(response(302, Some("http://example.com/insecure"), ""));
    let err = download_file_with("https://example.com/start", &dest, &mut fetch).unwrap_err();
    assert_eq!(err, "Refusing non-HTTPS URL");
    assert!(!std::path::Path::new(&dest).exists());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn download_file_relative_redirect_resolved_against_current_url() {
    let root = temp_root("dl-relative");
    let dest = format!("{root}/out.bin");
    let mut fetch = |url: &str| {
        if url == "https://example.com/api/start" {
            Ok(response(302, Some("/final"), ""))
        } else {
            assert_eq!(url, "https://example.com/final");
            Ok(response(200, None, "ok"))
        }
    };
    download_file_with("https://example.com/api/start", &dest, &mut fetch).unwrap();
    assert_eq!(read(&dest), "ok");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn download_file_too_many_redirects() {
    let root = temp_root("dl-loop");
    let dest = format!("{root}/out.bin");
    let mut fetch = |_url: &str| Ok(response(302, Some("https://example.com/loop"), ""));
    let err = download_file_with("https://example.com/loop", &dest, &mut fetch).unwrap_err();
    assert_eq!(err, "Too many redirects");
    assert!(!std::path::Path::new(&dest).exists());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn download_file_transport_error_leaves_dest_absent() {
    let root = temp_root("dl-err");
    let dest = format!("{root}/out.bin");
    let mut fetch = |_url: &str| Err("network down".to_string());
    let err = download_file_with("https://example.com/file", &dest, &mut fetch).unwrap_err();
    assert_eq!(err, "network down");
    assert!(!std::path::Path::new(&dest).exists());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn download_file_http_initial_url_throws_without_calling_fetch() {
    let root = temp_root("dl-http");
    let dest = format!("{root}/out.bin");
    let mut called = false;
    let mut fetch = |_url: &str| {
        called = true;
        Ok(response(200, None, "x"))
    };
    let err = download_file_with("http://example.com/file", &dest, &mut fetch).unwrap_err();
    assert_eq!(err, "Refusing non-HTTPS URL");
    assert!(!called);
    assert!(!std::path::Path::new(&dest).exists());
    std::fs::remove_dir_all(&root).ok();
}

// ─── downloadAndExtractBundle: safe staging dir (#479) ───────────────────────

#[test]
fn local_bundle_uses_mkdtemp_staging_under_tmpdir() {
    let root = temp_root("staging");
    // The staging dir the bundle builds is joined with the host's path
    // semantics, so the tmpdir it is compared against is joined the same way.
    let tmp = jsp::join(&[&root, "tmp"]);
    std::fs::create_dir_all(&tmp).unwrap();
    let bundle_root = create_fake_universal_bundle(&root, &[".claude"]);
    let env = base_env(&root, &tmp, &bundle_root);
    let sys = sys_for(&root, &env);

    let staging = bundle::download_and_extract_bundle(&sys).unwrap();
    assert!(staging.starts_with(&tmp), "{staging} not under {tmp}");
    let basename = staging.rsplit(['/', '\\']).next().unwrap();
    assert!(basename.starts_with("impeccable-local-bundle-"), "{basename}");
    // Random mkdtemp suffix, not the old `-<pid>-<millis>` form.
    let suffix = &basename["impeccable-local-bundle-".len()..];
    assert!(
        !suffix.split('-').all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit())),
        "staging dir still uses the pid-timestamp form: {basename}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&staging).unwrap().permissions().mode() & 0o777, 0o700);
    }
    assert!(std::path::Path::new(&format!("{staging}/.claude/skills/impeccable/SKILL.md")).exists());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn local_bundle_failure_removes_the_staging_dir() {
    let root = temp_root("staging-fail");
    let tmp = format!("{root}/tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    // A "zip" that is not a zip: extraction fails after staging is created.
    let bad_zip = format!("{root}/bundle.zip");
    write(&bad_zip, "this is not a zip archive");
    let env = base_env(&root, &tmp, &bad_zip);
    let sys = sys_for(&root, &env);

    assert!(bundle::download_and_extract_bundle(&sys).is_err());
    let leftovers: Vec<String> = std::fs::read_dir(&tmp)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(leftovers.is_empty(), "staging not cleaned up: {leftovers:?}");
    std::fs::remove_dir_all(&root).ok();
}

// ─── copyProviderAgents: Claude subagents (7b945856) ─────────────────────────

#[test]
fn claude_project_and_user_scopes_use_claude_agents_dir() {
    let root = temp_root("agents-claude");
    let tmp = format!("{root}/project");
    let home = format!("{root}/home");
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let bundle_dir = create_fake_universal_bundle(&root, &[".claude"]);
    write(&format!("{home}/.claude/agents/impeccable-finish-reviewer.md"), "stale copy\n");

    let env: HashMap<String, String> = HashMap::from([
        ("HOME".to_string(), home.clone()),
        ("USERPROFILE".to_string(), home.clone()),
    ]);
    let sys = sys_for(&tmp, &env);
    let project_results =
        bundle::copy_provider_agents(&sys, &bundle_dir, &tmp, &[".claude"], Some(Scope::Project)).unwrap();
    let user_results =
        bundle::copy_provider_agents(&sys, &bundle_dir, &home, &[".claude"], Some(Scope::User)).unwrap();

    assert_eq!(project_results.len(), 1);
    assert!(project_results[0].shadowed.is_empty());
    assert_eq!(user_results.len(), 1);
    assert!(read(&format!("{tmp}/.claude/agents/impeccable-finish-reviewer.md")).contains("Claude reviewer body."));
    assert!(read(&format!("{home}/.claude/agents/impeccable-finish-reviewer.md")).contains("Claude reviewer body."));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn claude_install_and_update_backfill_bundled_agents() {
    let root = temp_root("agents-claude-install");
    let tmp = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for d in [&tmp, &home, &tmpdir] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{tmp}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&tmp, &[".claude"]);
    let env = base_env(&home, &tmpdir, &bundle_root);
    let agent_path = format!("{tmp}/.claude/agents/impeccable-finish-reviewer.md");

    let r = run_cli(&["install", "-y", "--no-hooks", "--providers=claude"], &tmp, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Installed Claude Code agents into:"), "{}", r.stdout);
    assert!(std::path::Path::new(&agent_path).exists());

    std::fs::remove_file(&agent_path).unwrap();
    let r = run_cli(&["update", "-y", "--no-hooks"], &tmp, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Updated"), "{}", r.stdout);
    assert!(r.stdout.contains("Installed Claude Code agents into:"), "{}", r.stdout);
    assert!(std::path::Path::new(&agent_path).exists());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn codex_project_install_and_update_backfill_bundled_agents() {
    let root = temp_root("agents-codex-project");
    let tmp = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for d in [&tmp, &home, &tmpdir] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{tmp}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&tmp, &[".agents"]);
    let env = base_env(&home, &tmpdir, &bundle_root);
    let agent_path = format!("{tmp}/.codex/agents/impeccable_finish_reviewer.toml");
    let producer_path = format!("{tmp}/.codex/agents/impeccable_asset_producer.toml");

    let r = run_cli(&["install", "-y", "--no-hooks", "--providers=codex", "--scope=project"], &tmp, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Installed Codex CLI agents into:"), "{}", r.stdout);
    assert!(read(&agent_path).contains("Codex reviewer body."));
    let project_producer = read(&producer_path);
    assert!(project_producer.contains("../../.agents/skills/impeccable/reference/component-review.md"));
    assert!(project_producer.contains("`.agents/skills/impeccable/scripts/impeccable comp-spec --crop hero`"));

    let r = run_cli(&["check"], &tmp, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Skills are up to date"), "{}", r.stdout);

    std::fs::remove_file(&agent_path).unwrap();
    let r = run_cli(&["update", "-y", "--no-hooks"], &tmp, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Updated"), "{}", r.stdout);
    assert!(r.stdout.contains("Installed Codex CLI agents into:"), "{}", r.stdout);
    assert!(read(&agent_path).contains("Codex reviewer body."));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn codex_global_install_honors_codex_home_and_check_parity() {
    let root = temp_root("agents-codex-global");
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    let codex_home = format!("{root}/custom-codex");
    for d in [&project, &home, &tmpdir, &codex_home] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&root, &[".agents"]);
    let mut env = base_env(&home, &tmpdir, &bundle_root);
    env.insert("CODEX_HOME".into(), codex_home.clone());

    let r = run_cli(&["install", "-y", "--no-hooks", "--providers=codex", "--scope=global"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    let custom_agent = format!("{codex_home}/agents/impeccable_finish_reviewer.toml");
    let custom_producer = format!("{codex_home}/agents/impeccable_asset_producer.toml");
    assert!(read(&custom_agent).contains("Codex reviewer body."));
    let producer_text = read(&custom_producer);
    assert!(producer_text.contains("[component-review.md](~/.agents/skills/impeccable/reference/component-review.md)"), "{producer_text}");
    assert!(producer_text.contains("`~/.agents/skills/impeccable/scripts/impeccable comp-spec --crop hero`"), "{producer_text}");
    assert!(!producer_text.contains("../../.agents/skills/impeccable/"), "{producer_text}");
    assert!(!producer_text.contains("`.agents/skills/impeccable/"), "{producer_text}");
    assert!(!std::path::Path::new(&format!("{project}/.codex")).exists());
    assert!(!std::path::Path::new(&format!("{home}/.codex/agents")).exists());

    let r = run_cli(&["check"], &home, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Skills are up to date"), "{}", r.stdout);

    let r = run_cli(&["update", "--global", "-y", "--no-hooks"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Skills are up to date"), "{}", r.stdout);

    // An unrebased copy (project-relative paths in a user install) is detected
    // as stale by `check` and repaired by `update --global`.
    let raw_bundled_producer = read(&format!("{bundle_root}/.codex/agents/impeccable_asset_producer.toml"));
    write(&custom_producer, &raw_bundled_producer);
    let r = run_cli(&["check"], &home, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Updates available"), "{}", r.stdout);
    let r = run_cli(&["update", "--global", "-y", "--no-hooks"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Updated"), "{}", r.stdout);
    assert!(read(&custom_producer).contains("~/.agents/skills/impeccable/reference/component-review.md"));

    // Deleting the custom CODEX_HOME role makes `check` report updates available
    // and `update` restore it into CODEX_HOME/agents.
    std::fs::remove_file(&custom_agent).unwrap();
    let r = run_cli(&["check"], &home, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Updates available"), "{}", r.stdout);
    let r = run_cli(&["update", "--global", "-y", "--no-hooks"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Updated"), "{}", r.stdout);
    assert!(read(&custom_agent).contains("Codex reviewer body."));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn dsh_install_and_update_use_relocated_home_without_touching_project_skills() {
    let root = temp_root("dsh-install-update");
    let project = jsp::join(&[&root, "project"]);
    let home = jsp::join(&[&root, "home"]);
    let tmpdir = jsp::join(&[&root, "tmp"]);
    let dsh_home = jsp::join(&[&home, "custom dsh"]);
    for dir in [&project, &home, &tmpdir, &dsh_home] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::create_dir_all(jsp::join(&[&project, ".git"])).unwrap();
    let bundle = create_fake_universal_bundle(&root, &[".dsh"]);
    let mut env = base_env(&home, &tmpdir, &bundle);
    env.insert("DSH_HOME".into(), dsh_home.clone());
    let project_skill = jsp::join(&[&project, ".dsh", "skills", "impeccable", "SKILL.md"]);
    write(&project_skill, "project skill must stay untouched");
    let installed = jsp::join(&[&dsh_home, "skills", "impeccable", "SKILL.md"]);
    let source = jsp::join(&[&bundle, ".dsh", "skills", "impeccable", "SKILL.md"]);

    let r = run_cli(&["install", "-y", "--providers=deepseek-harness", "--scope=global"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert_eq!(read(&installed), read(&source));
    assert!(!std::path::Path::new(&jsp::join(&[&home, ".dsh"])).exists());

    write(&source, "---\nname: impeccable\nversion: 9.9.10-local\n---\n\nUpdated DSH fixture.\n");
    let r = run_cli(&["update", "-y", "--providers=dsh", "--scope=global"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert_eq!(read(&installed), read(&source));
    assert_eq!(read(&project_skill), "project skill must stay untouched");
    assert!(!std::path::Path::new(&jsp::join(&[&dsh_home, "agents"])).exists());
    assert!(!std::path::Path::new(&jsp::join(&[&dsh_home, "hooks"])).exists());
    std::fs::remove_dir_all(&root).ok();
}

// ─── home-scoped agent freshness (16a218e6) ──────────────────────────────────

#[test]
fn check_accepts_current_copilot_user_agents_in_home_rooted_checkout() {
    let root = temp_root("agents-check-home");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for d in [&home, &tmpdir] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{home}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&home, &[".github"]);
    let env = base_env(&home, &tmpdir, &bundle_root);

    let r = run_cli(
        &["install", "-y", "--scope=global", "--no-hooks", "--providers=github"],
        &home,
        &env,
    );
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(std::path::Path::new(&format!("{home}/.copilot/agents/impeccable-finish-reviewer.agent.md")).exists());
    assert!(!std::path::Path::new(&format!("{home}/.github/agents")).exists());

    let r = run_cli(&["check"], &home, &env);
    assert!(r.stdout.contains("Skills are up to date"), "{}\n{}", r.stdout, r.stderr);
    assert!(!r.stdout.contains("Updates available"), "{}", r.stdout);
    std::fs::remove_dir_all(&root).ok();
}

// ─── check vs update scope parity (#824) ─────────────────────────────────────

#[test]
fn check_ignores_unrelated_harness_skill_in_home_rooted_tree() {
    let root = temp_root("check-824-extra-harness");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for d in [&home, &tmpdir] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{home}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&home, &[".claude", ".cursor"]);
    let env = base_env(&home, &tmpdir, &bundle_root);

    let r = run_cli(
        &["install", "-y", "--scope=global", "--no-hooks", "--providers=claude"],
        &home,
        &env,
    );
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    write(
        &format!("{home}/.cursor/skills/other/SKILL.md"),
        "---\nname: other\n---\nUnrelated skill.\n",
    );

    let r = run_cli(&["check"], &home, &env);
    assert!(r.stdout.contains("Skills are up to date"), "{}\n{}", r.stdout, r.stderr);
    assert!(!r.stdout.contains("Updates available"), "{}", r.stdout);

    let r = run_cli(&["update", "--global", "-y", "--no-hooks"], &home, &env);
    assert!(r.stdout.contains("Skills are up to date"), "{}\n{}", r.stdout, r.stderr);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn check_ignores_leftover_pi_project_layout_in_home_rooted_tree() {
    let root = temp_root("check-824-pi-leftover");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for d in [&home, &tmpdir] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{home}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&home, &[".pi"]);
    let env = base_env(&home, &tmpdir, &bundle_root);

    let r = run_cli(
        &["install", "-y", "--scope=global", "--no-hooks", "--providers=pi"],
        &home,
        &env,
    );
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(std::path::Path::new(&format!("{home}/.pi/agent/skills/impeccable/SKILL.md")).exists());
    write(
        &format!("{home}/.pi/skills/other/SKILL.md"),
        "---\nname: other\n---\nLeftover project-layout skill.\n",
    );

    let r = run_cli(&["check"], &home, &env);
    assert!(r.stdout.contains("Skills are up to date"), "{}\n{}", r.stdout, r.stderr);
    assert!(!r.stdout.contains("Updates available"), "{}", r.stdout);

    let r = run_cli(&["update", "--global", "-y", "--no-hooks"], &home, &env);
    assert!(r.stdout.contains("Skills are up to date"), "{}\n{}", r.stdout, r.stderr);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn check_sees_home_rooted_project_scope_pi_install() {
    let root = temp_root("check-824-pi-project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for d in [&home, &tmpdir] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{home}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&home, &[".pi"]);
    let env = base_env(&home, &tmpdir, &bundle_root);

    let r = run_cli(
        &["install", "-y", "--scope=project", "--no-hooks", "--providers=pi"],
        &home,
        &env,
    );
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(std::path::Path::new(&format!("{home}/.pi/skills/impeccable/SKILL.md")).exists());
    assert!(!std::path::Path::new(&format!("{home}/.pi/agent/skills/impeccable/SKILL.md")).exists());
    write(
        &format!("{home}/.pi/agent/skills/other/SKILL.md"),
        "---\nname: other\n---\nLeftover user-layout skill.\n",
    );

    let r = run_cli(&["check"], &home, &env);
    assert!(!r.stdout.contains("not installed"), "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Skills are up to date"), "{}\n{}", r.stdout, r.stderr);
    assert!(!r.stdout.contains("Updates available"), "{}", r.stdout);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn check_reports_stale_impeccable_in_home_rooted_tree() {
    let root = temp_root("check-824-stale");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for d in [&home, &tmpdir] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{home}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&home, &[".claude"]);
    let env = base_env(&home, &tmpdir, &bundle_root);

    let r = run_cli(
        &["install", "-y", "--scope=global", "--no-hooks", "--providers=claude"],
        &home,
        &env,
    );
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    write(
        &format!("{home}/.claude/skills/impeccable/SKILL.md"),
        "---\nname: impeccable\nversion: 0.0.0-stale\n---\n\nStale copy.\n",
    );

    let r = run_cli(&["check"], &home, &env);
    assert!(r.stdout.contains("Updates available"), "{}\n{}", r.stdout, r.stderr);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn check_ignores_engine_binary_installed_beside_the_skill() {
    let root = temp_root("check-1247-engine-bin");
    let home = format!("{root}/home");
    let project = format!("{root}/project");
    let tmpdir = format!("{root}/tmp");
    for d in [&home, &project, &tmpdir] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&root, &[".claude"]);
    let env = base_env(&home, &tmpdir, &bundle_root);

    let r = run_cli(
        &["install", "-y", "--scope=project", "--no-hooks", "--providers=claude"],
        &project,
        &env,
    );
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    // A real install fetches the engine here; the bundle never ships it.
    write(&format!("{project}/.claude/skills/impeccable/scripts/bin/windows-x64/impeccable.exe"), "MZ");

    let r = run_cli(&["check"], &project, &env);
    assert!(r.stdout.contains("Skills are up to date"), "{}\n{}", r.stdout, r.stderr);
    assert!(!r.stdout.contains("Updates available"), "{}", r.stdout);
    std::fs::remove_dir_all(&root).ok();
}

// ─── inferred agent update scope (d2a9efb9) ──────────────────────────────────

#[test]
fn inferred_home_rooted_updates_refresh_stale_or_missing_copilot_user_agents() {
    let root = temp_root("agents-update-home");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for d in [&home, &tmpdir] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{home}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&home, &[".github"]);
    let env = base_env(&home, &tmpdir, &bundle_root);
    let user_agent = format!("{home}/.copilot/agents/impeccable-finish-reviewer.agent.md");
    let project_agent = format!("{home}/.github/agents/impeccable-finish-reviewer.agent.md");

    let r = run_cli(
        &["install", "-y", "--scope=global", "--no-hooks", "--providers=github"],
        &home,
        &env,
    );
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    write(&user_agent, "stale copy\n");

    let r = run_cli(&["update", "-y", "--no-hooks"], &home, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(read(&user_agent).contains("Copilot reviewer body."));
    assert!(!std::path::Path::new(&project_agent).exists());

    std::fs::remove_file(&user_agent).unwrap();
    let r = run_cli(&["update", "-y", "--no-hooks"], &home, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(read(&user_agent).contains("Copilot reviewer body."));
    assert!(!std::path::Path::new(&project_agent).exists());
    std::fs::remove_dir_all(&root).ok();
}

// ─── Global hook placement and retired .grok cleanup ─────────────────────────

/// True when a hook manifest names this provider's launcher. The file is read
/// as JSON so the check does not depend on how many escaping layers the host's
/// path form needs: a Windows command carries the JSON-quoted path (its
/// backslashes doubled), the sh form carries the path verbatim.
fn manifest_names_launcher(manifest: &str, home: &str, provider: &str) -> bool {
    fn any_string(v: &Value, pred: &dyn Fn(&str) -> bool) -> bool {
        match v {
            Value::String(s) => pred(s),
            Value::Array(a) => a.iter().any(|c| any_string(c, pred)),
            Value::Object(o) => o.values().any(|c| any_string(c, pred)),
            _ => false,
        }
    }
    let p = jsp::join(&[home, provider, "skills", "impeccable", "scripts", "impeccable"]);
    let escaped = p.replace('\\', "\\\\");
    // Claude's Windows form uses `/` separators (#1462).
    let forward = p.replace('\\', "/");
    let value: Value = serde_json::from_str(&read(manifest)).unwrap();
    any_string(&value, &|s: &str| s.contains(&p) || s.contains(&escaped) || s.contains(&forward))
}

#[test]
fn global_install_writes_claude_codex_and_cursor_hooks_under_home() {
    let root = temp_root("home-hooks-install");
    let tmp = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for d in [&tmp, &home, &tmpdir] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{tmp}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&tmp, &[".claude", ".agents", ".cursor"]);
    let env = base_env(&home, &tmpdir, &bundle_root);

    let r = run_cli(
        &["install", "-y", "--providers=claude,codex,cursor", "--scope=global"],
        &tmp,
        &env,
    );
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(
        r.stdout.contains("Installed impeccable into: .claude, .agents, .cursor (global)"),
        "{}",
        r.stdout
    );
    for provider in [".claude", ".agents", ".cursor"] {
        assert!(std::path::Path::new(&format!("{home}/{provider}/skills/impeccable/SKILL.md")).exists());
        assert!(!std::path::Path::new(&format!("{tmp}/{provider}/skills/impeccable/SKILL.md")).exists());
    }
    assert!(manifest_names_launcher(&format!("{home}/.claude/settings.json"), &home, ".claude"));
    assert!(!std::path::Path::new(&format!("{home}/.claude/settings.local.json")).exists());
    // #1190: Codex and Cursor load a global hook from home, so that is
    // where a global install puts it, and the project gets none of them.
    assert!(manifest_names_launcher(&format!("{home}/.codex/hooks.json"), &home, ".agents"));
    assert!(manifest_names_launcher(&format!("{home}/.cursor/hooks.json"), &home, ".cursor"));
    for rel in [".codex", ".cursor"] {
        assert!(!std::path::Path::new(&format!("{tmp}/{rel}")).exists(), "{rel} written into the project");
    }
    let shown = |p: &str| if cfg!(windows) { p.to_string() } else { p.replacen(&home, "~", 1) };
    assert!(
        r.stdout.contains(&format!(
            "Installed hooks into: {}, {}, {}",
            shown(&jsp::join(&[&home, ".claude", "settings.json"])),
            shown(&jsp::join(&[&home, ".codex", "hooks.json"])),
            shown(&jsp::join(&[&home, ".cursor", "hooks.json"])),
        )),
        "{}",
        r.stdout
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn update_removes_retired_grok_install() {
    let root = temp_root("retired-grok-update");
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for d in [&project, &home, &tmpdir] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&project, &[".claude"]);
    let env = base_env(&home, &tmpdir, &bundle_root);

    // Seed a retired project `.grok` install alongside a user file and user hook.
    write(&format!("{project}/.grok/skills/impeccable/SKILL.md"), "---\nname: impeccable\n---\n");
    write(&format!("{project}/.grok/agents/impeccable-documenter.md"), "# documenter\n");
    write(&format!("{project}/.grok/user-note.txt"), "keep me\n");
    write(
        &format!("{project}/.grok/hooks/impeccable.json"),
        &json!({
            "hooks": {
                "PostToolUse": [
                    { "matcher": "Edit|Write|MultiEdit", "hooks": [{ "type": "command", "command": "\".grok/skills/impeccable/scripts/impeccable\" hook" }] },
                    { "matcher": "Bash", "hooks": [{ "type": "command", "command": "echo user" }] }
                ]
            }
        })
        .to_string(),
    );

    // Case 1: `.grok` is the only install -> `update` cleans it up and exits 0.
    let r = run_cli(&["update", "-y"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Removed retired .grok install"), "{}", r.stdout);
    assert!(!std::path::Path::new(&format!("{project}/.grok/skills/impeccable")).exists());
    assert!(!std::path::Path::new(&format!("{project}/.grok/agents/impeccable-documenter.md")).exists());
    assert_eq!(read(&format!("{project}/.grok/user-note.txt")), "keep me\n");
    let hooks_after = read(&format!("{project}/.grok/hooks/impeccable.json"));
    assert!(!hooks_after.contains("impeccable"), "{hooks_after}");
    assert!(hooks_after.contains("echo user"), "{hooks_after}");
    std::fs::remove_dir_all(&root).ok();
}

/// #1190 end to end: a global install moves the Codex and Cursor hooks
/// that an older global install left in the project to home, keeping the
/// user's own project entries, and leaves Copilot's in the project. A repeat
/// install from another project with such leftovers, home hooks already
/// current, drops only those leftovers.
#[test]
fn global_install_moves_project_hooks_home_without_duplicates() {
    let root = temp_root("home-hooks-e2e");
    let project = format!("{root}/project");
    let other = format!("{root}/other");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for d in [&project, &other, &home, &tmpdir] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    std::fs::create_dir_all(format!("{other}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&project, &[".agents", ".cursor", ".github"]);
    // The shipped manifests, so the home hooks count as wired.
    for target in impeccable_context::hook_wiring::HOOK_MANIFEST_TARGETS {
        let rel = match target.provider { ".agents" => ".codex/hooks.json", ".cursor" => ".cursor/hooks.json", _ => continue };
        write(&format!("{bundle_root}/{rel}"), &(target.manifest)().to_string());
    }
    let env = base_env(&home, &tmpdir, &bundle_root);
    let launcher = |p: &str| jsp::join(&[&home, p, "skills", "impeccable", "scripts", "impeccable"]);
    let leftovers = |dir: &str| {
        let cursor = launcher(".cursor");
        write(&format!("{dir}/.cursor/hooks.json"), &json!({ "version": 1, "hooks": { "postToolUse": [
            { "command": format!("[ ! -f '{cursor}' ] || '{cursor}' hook"), "matcher": "^Write$", "timeout": 5 },
            { "command": "./format.sh" },
        ] } }).to_string());
        let codex = launcher(".agents");
        write(&format!("{dir}/.codex/hooks.json"), &json!({ "hooks": { "PostToolUse": [{ "matcher": "Edit|Write|apply_patch", "hooks": [{ "type": "command", "command": format!("[ ! -f '{codex}' ] || '{codex}' hook") }] }] } }).to_string());
    };
    leftovers(&project);
    let args = ["install", "-y", "--providers=codex,cursor,github", "--scope=global"];

    let r = run_cli(&args, &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    for (manifest, provider) in [("{home}/.codex/hooks.json", ".agents"), ("{home}/.cursor/hooks.json", ".cursor")] {
        let manifest = manifest.replace("{home}", &home);
        assert!(manifest_names_launcher(&manifest, &home, provider), "{manifest}");
    }
    let cursor_after: Value = serde_json::from_str(&read(&format!("{project}/.cursor/hooks.json"))).unwrap();
    assert_eq!(cursor_after, json!({ "version": 1, "hooks": { "postToolUse": [{ "command": "./format.sh" }] } }));
    assert!(!std::path::Path::new(&format!("{project}/.codex/hooks.json")).exists());
    // Copilot's hook stays in the repo, naming the .github skill (each OS
    // spells the launcher path its own way, so compare with one separator).
    let copilot = read(&format!("{project}/.github/hooks/impeccable.json")).replace("\\\\", "/").replace('\\', "/");
    assert!(copilot.contains(".github/skills/impeccable/scripts/impeccable"), "{copilot}");

    // Same project again: everything is in place, nothing is rewritten.
    let home_codex = read(&format!("{home}/.codex/hooks.json"));
    let r = run_cli(&args, &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Skills are up to date"), "{}", r.stdout);
    assert!(!r.stdout.contains("Installed hooks into"), "{}", r.stdout);
    assert_eq!(read(&format!("{home}/.codex/hooks.json")), home_codex);

    // Another project with leftovers: only those go, home stays as it was.
    leftovers(&other);
    let r = run_cli(&args, &other, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    let other_cursor: Value = serde_json::from_str(&read(&format!("{other}/.cursor/hooks.json"))).unwrap();
    assert_eq!(other_cursor, json!({ "version": 1, "hooks": { "postToolUse": [{ "command": "./format.sh" }] } }));
    assert!(!std::path::Path::new(&format!("{other}/.codex/hooks.json")).exists());
    assert_eq!(read(&format!("{home}/.codex/hooks.json")), home_codex);
    std::fs::remove_dir_all(&root).ok();
}

/// A repeat Global install over a home Codex/Cursor manifest that still
/// holds a dead `node .../hook.mjs` entry (PR #1378 review): the marker alone
/// is not an installed hook, so the home manifest is rewritten to the current
/// launcher command, and the user's own entries in it stay.
#[test]
fn repeat_global_install_rewrites_a_legacy_home_hook() {
    let root = temp_root("home-hooks-legacy-repeat");
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for d in [&project, &home, &tmpdir] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&project, &[".agents", ".cursor"]);
    for target in impeccable_context::hook_wiring::HOOK_MANIFEST_TARGETS {
        let rel = match target.provider { ".agents" => ".codex/hooks.json", ".cursor" => ".cursor/hooks.json", _ => continue };
        write(&format!("{bundle_root}/{rel}"), &(target.manifest)().to_string());
    }
    let env = base_env(&home, &tmpdir, &bundle_root);
    let args = ["install", "-y", "--providers=codex,cursor", "--scope=global"];
    let r = run_cli(&args, &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);

    // An older install's home manifests: legacy `.mjs` commands only.
    let legacy = |p: &str, script: &str| format!("node '{}'", jsp::join(&[&home, p, "skills", "impeccable", "scripts", script]));
    write(&format!("{home}/.codex/hooks.json"), &json!({ "hooks": {
        "PostToolUse": [{ "matcher": "apply_patch", "hooks": [{ "type": "command", "command": legacy(".agents", "hook.mjs") }] }],
        "SessionStart": [{ "hooks": [{ "type": "command", "command": "./hello.sh" }] }],
    } }).to_string());
    write(&format!("{home}/.cursor/hooks.json"), &json!({ "version": 1, "hooks": { "preToolUse": [{ "command": legacy(".cursor", "hook-before-edit.mjs") }] } }).to_string());

    let r = run_cli(&args, &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Installed hooks into:"), "{}", r.stdout);
    for (rel, provider) in [(".codex/hooks.json", ".agents"), (".cursor/hooks.json", ".cursor")] {
        let manifest = format!("{home}/{rel}");
        let text = read(&manifest);
        assert!(!text.contains(".mjs"), "legacy home hook survived: {text}");
        assert!(manifest_names_launcher(&manifest, &home, provider), "{text}");
        assert!(impeccable_skills::hook_manifest::home_hook_is_current(&sys_for(&project, &env), &home, provider), "{text}");
    }
    let codex: Value = serde_json::from_str(&read(&format!("{home}/.codex/hooks.json"))).unwrap();
    assert_eq!(codex["hooks"]["SessionStart"], json!([{ "hooks": [{ "type": "command", "command": "./hello.sh" }] }]));
    std::fs::remove_dir_all(&root).ok();
}

/// A repeat Global install whose home hooks are already current, run in a
/// project that still holds a legacy `.mjs` Codex manifest naming a project
/// skill (PR #1378 review): the stale-manifest repair retargets it at the
/// home skill, so it must run before the duplicate cleanup, as `update` does,
/// or the project file is left as a second home hook.
#[test]
fn repeat_global_install_prunes_a_legacy_project_hook_it_repairs() {
    let root = temp_root("home-hooks-repair-then-prune");
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for d in [&project, &home, &tmpdir] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&project, &[".agents"]);
    for target in impeccable_context::hook_wiring::HOOK_MANIFEST_TARGETS {
        if target.provider == ".agents" {
            write(&format!("{bundle_root}/.codex/hooks.json"), &(target.manifest)().to_string());
        }
    }
    let env = base_env(&home, &tmpdir, &bundle_root);
    let args = ["install", "-y", "--providers=codex", "--scope=global"];
    let r = run_cli(&args, &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(manifest_names_launcher(&format!("{home}/.codex/hooks.json"), &home, ".agents"));

    // A v3-era project manifest: a dead `node .../hook.mjs` naming the
    // project's own skill copy.
    let legacy = format!("node '{}'", jsp::join(&[&project, ".agents", "skills", "impeccable", "scripts", "hook.mjs"]));
    write(&format!("{project}/.codex/hooks.json"), &json!({ "hooks": {
        "PostToolUse": [{ "matcher": "Edit|Write|apply_patch", "hooks": [{ "type": "command", "command": legacy }] }],
    } }).to_string());

    let r = run_cli(&args, &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    let project_codex = format!("{project}/.codex/hooks.json");
    if std::path::Path::new(&project_codex).exists() {
        let text = read(&project_codex);
        assert!(!text.contains("impeccable"), "a second home hook was left in the project: {text}");
    }
    assert!(manifest_names_launcher(&format!("{home}/.codex/hooks.json"), &home, ".agents"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn global_install_rewrites_github_project_hook_to_the_global_skill_path() {
    let root = temp_root("github-global");
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for dir in [&project, &home, &tmpdir] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&project, &[".github"]);
    let env = base_env(&home, &tmpdir, &bundle_root);

    let r = run_cli(
        &["install", "-y", "--providers=github", "--scope=global"],
        &project,
        &env,
    );
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    let manifest = read(&format!("{project}/.github/hooks/impeccable.json"));
    let expected = if cfg!(windows) {
        format!("{}/.github/skills/impeccable/scripts/impeccable", home.replace('\\', "/"))
    } else {
        "$HOME/.github/skills/impeccable/scripts/impeccable".to_string()
    };
    assert!(
        manifest.contains(&expected),
        "global GitHub hook did not name the user-scoped launcher: {manifest}"
    );
    assert!(
        !manifest.contains("git rev-parse --show-toplevel"),
        "global GitHub hook still names the project-scoped launcher: {manifest}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[cfg(windows)]
#[test]
fn windows_global_github_hook_uses_userprofile_when_shell_home_differs() {
    let root = temp_root("github-global-windows-home");
    let project = format!("{root}/project");
    let home = format!("{root}/profile-home");
    let shell_home = format!("{root}/git-bash-home");
    let tmpdir = format!("{root}/tmp");
    for dir in [&project, &home, &shell_home, &tmpdir] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    let bundle_root = create_fake_universal_bundle(&project, &[".github"]);
    let mut env = base_env(&home, &tmpdir, &bundle_root);
    env.insert("HOME".to_string(), shell_home.clone());

    let r = run_cli(
        &["install", "-y", "--providers=github", "--scope=global"],
        &project,
        &env,
    );
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    let manifest = read(&format!("{project}/.github/hooks/impeccable.json"));
    let expected = format!(
        "{}/.github/skills/impeccable/scripts/impeccable",
        home.replace('\\', "/")
    );
    assert!(manifest.contains(&expected), "global GitHub hook did not name USERPROFILE: {manifest}");
    assert!(!manifest.contains("$HOME"), "global GitHub hook still depends on Git Bash HOME: {manifest}");
    assert!(!manifest.contains(&shell_home.replace('\\', "/")), "global GitHub hook names the wrong HOME: {manifest}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn user_scope_update_writes_claude_user_settings() {
    let root = temp_root("claude-user-settings");
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for dir in [&project, &home, &tmpdir] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    write(
        &format!("{home}/.claude/skills/impeccable/SKILL.md"),
        "---\nname: impeccable\nversion: 1.0.0\n---\n",
    );
    write(&format!("{home}/.claude/settings.json"), r#"{"model":"claude-sonnet-5"}"#);
    write(
        &format!("{home}/.claude/settings.local.json"),
        r#"{"hooks":{"PostToolUse":[{"matcher":"Edit","hooks":[{"type":"command","command":"node \"~/.claude/skills/impeccable/scripts/hook.mjs\""}]}]}}"#,
    );
    write(
        &format!("{project}/.claude/settings.local.json"),
        r#"{"hooks":{"PostToolUse":[{"matcher":"Edit","hooks":[{"type":"command","command":"node \"${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/hook.mjs\""}]}]}}"#,
    );
    let bundle = create_fake_universal_bundle(&project, &[".claude"]);
    let env = base_env(&home, &tmpdir, &bundle);

    let r = run_cli(&["update", "-y", "--user"], &project, &env);

    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    let settings = format!("{home}/.claude/settings.json");
    assert!(
        manifest_names_launcher(&settings, &home, ".claude"),
        "user settings do not name the user-scope launcher: {}",
        std::fs::read_to_string(&settings).unwrap_or_default()
    );
    let settings_json: Value = serde_json::from_str(&read(&settings)).unwrap();
    assert_eq!(settings_json["model"], "claude-sonnet-5");
    assert!(
        !std::path::Path::new(&format!("{home}/.claude/settings.local.json")).exists(),
        "Claude Code does not load settings.local.json from user scope"
    );
    assert!(!std::path::Path::new(&format!("{project}/.claude/settings.local.json")).exists());
    std::fs::remove_dir_all(&root).ok();
}

/// A path or command with every run of `/` and `\` collapsed to one `/`, so a
/// Windows command (JSON-quoted, its backslashes doubled) compares with a
/// test path that mixes separators.
fn slash_norm(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let ch = if ch == '\\' { '/' } else { ch };
        if ch == '/' && out.ends_with('/') {
            continue;
        }
        out.push(ch);
    }
    out
}

/// The Impeccable entries of a Cursor manifest, by event, separators
/// normalized.
fn cursor_impeccable_events(manifest: &str) -> Vec<(String, String)> {
    let value: Value = serde_json::from_str(&read(manifest)).unwrap();
    let mut out = Vec::new();
    for (event, entries) in value["hooks"].as_object().unwrap() {
        for entry in entries.as_array().unwrap() {
            let command = slash_norm(entry["command"].as_str().unwrap_or_default());
            if command.contains("skills/impeccable/scripts/") {
                out.push((event.clone(), command));
            }
        }
    }
    out
}

/// An older user-scope Cursor install put its hook in the project's
/// `.cursor/hooks.json` (#1069 review). `update --user` migrates that project
/// manifest off the retired `preToolUse` gate without hook consent; with it,
/// the hook moves to `~/.cursor/hooks.json` (#1190) and the project keeps only
/// the user's own entries. The home manifest is global, so it is migrated in
/// place, never pruned, and its foreign entries and other keys stay.
#[test]
fn user_scope_update_migrates_the_project_cursor_gate() {
    for (no_hooks, home_foreign) in [(true, true), (false, true), (true, false), (false, false)] {
        let root = temp_root(&format!("cursor-user-gate-{no_hooks}-{home_foreign}"));
        let project = format!("{root}/project");
        let home = format!("{root}/home");
        let tmpdir = format!("{root}/tmp");
        for dir in [&project, &home, &tmpdir] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::create_dir_all(format!("{project}/.git")).unwrap();
        write(
            &format!("{home}/.cursor/skills/impeccable/SKILL.md"),
            "---\nname: impeccable\nversion: 1.0.0\n---\n",
        );
        let launcher = jsp::join(&[&home, ".cursor", "skills", "impeccable", "scripts", "impeccable"]);
        let gate = format!("[ ! -f '{launcher}' ] || '{launcher}' hook-before-edit");
        let project_manifest = format!("{project}/.cursor/hooks.json");
        write(
            &project_manifest,
            &json!({ "version": 1, "hooks": { "preToolUse": [
                { "command": "./audit.sh", "matcher": "Shell" },
                { "command": gate, "timeout": 5 },
            ] } })
            .to_string(),
        );
        let home_manifest = format!("{home}/.cursor/hooks.json");
        let home_value = if home_foreign {
            json!({ "version": 1, "theme": "mine", "hooks": {
                "preToolUse": [{ "command": gate, "timeout": 5 }, { "command": "./guard.sh", "matcher": "Shell" }],
                "stop": [{ "command": "./notify.sh" }],
            } })
        } else {
            json!({ "version": 1, "hooks": { "preToolUse": [{ "command": gate, "timeout": 5 }] } })
        };
        write(&home_manifest, &home_value.to_string());
        let bundle = create_fake_universal_bundle(&project, &[".cursor"]);
        let env = base_env(&home, &tmpdir, &bundle);

        let mut args = vec!["update", "-y", "--user"];
        if no_hooks {
            args.push("--no-hooks");
        }
        let r = run_cli(&args, &project, &env);
        assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);

        let ours = cursor_impeccable_events(&project_manifest);
        let project_value: Value = serde_json::from_str(&read(&project_manifest)).unwrap();
        assert_eq!(project_value["hooks"]["preToolUse"], json!([{ "command": "./audit.sh", "matcher": "Shell" }]));
        if no_hooks {
            assert!(!ours.is_empty(), "{}", read(&project_manifest));
            for (event, command) in &ours {
                assert_eq!(event, "postToolUse", "{}", read(&project_manifest));
                assert!(command.contains(&slash_norm(&launcher)) && command.ends_with(" hook"), "{command}");
            }
            assert_eq!(project_value["hooks"]["postToolUse"][0]["matcher"], "^Write$");
        } else {
            assert!(ours.is_empty(), "{}", read(&project_manifest));
        }

        let home_ours = cursor_impeccable_events(&home_manifest);
        assert!(!home_ours.is_empty() && home_ours.iter().all(|(event, _)| event == "postToolUse"), "{}", read(&home_manifest));
        if home_foreign {
            let after: Value = serde_json::from_str(&read(&home_manifest)).unwrap();
            assert_eq!(after["theme"], "mine");
            assert_eq!(after["hooks"]["preToolUse"], json!([{ "command": "./guard.sh", "matcher": "Shell" }]));
            assert_eq!(after["hooks"]["stop"], json!([{ "command": "./notify.sh" }]));
        }
        std::fs::remove_dir_all(&root).ok();
    }
}

/// `update --user` reads hook consent from the project it runs in: a project
/// that declined hooks gets none, even with `-y` and no choice recorded at
/// home (#1069 review), and that includes the home manifests (#1190).
#[test]
fn user_scope_update_honors_the_projects_declined_hook_consent() {
    let root = temp_root("cursor-user-declined");
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for dir in [&project, &home, &tmpdir] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    write(
        &format!("{home}/.cursor/skills/impeccable/SKILL.md"),
        "---\nname: impeccable\nversion: 1.0.0\n---\n",
    );
    impeccable_skills::hook_manifest::set_hook_consent(&project, "declined").unwrap();
    let bundle = create_fake_universal_bundle(&project, &[".cursor"]);
    let env = base_env(&home, &tmpdir, &bundle);

    let r = run_cli(&["update", "-y", "--user"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);

    assert!(!std::path::Path::new(&format!("{project}/.cursor/hooks.json")).exists(), "{}", read(&format!("{project}/.cursor/hooks.json")));
    assert!(!std::path::Path::new(&format!("{home}/.cursor/hooks.json")).exists());
    std::fs::remove_dir_all(&root).ok();
}

/// A fresh hook from `update --user` lands where `install --user` puts it:
/// `~/.cursor/hooks.json`, naming the home launcher, never the project (#1190).
#[test]
fn user_scope_update_writes_the_cursor_hook_under_home() {
    let root = temp_root("cursor-user-update-hook");
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for dir in [&project, &home, &tmpdir] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    write(
        &format!("{home}/.cursor/skills/impeccable/SKILL.md"),
        "---\nname: impeccable\nversion: 1.0.0\n---\n",
    );
    let bundle = create_fake_universal_bundle(&project, &[".cursor"]);
    let env = base_env(&home, &tmpdir, &bundle);

    let r = run_cli(&["update", "-y", "--user"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);

    let home_manifest = format!("{home}/.cursor/hooks.json");
    let launcher = slash_norm(&jsp::join(&[&home, ".cursor", "skills", "impeccable", "scripts", "impeccable"]));
    let ours = cursor_impeccable_events(&home_manifest);
    assert!(!ours.is_empty(), "{}", read(&home_manifest));
    for (event, command) in &ours {
        assert_eq!(event, "postToolUse", "{}", read(&home_manifest));
        assert!(command.contains(&launcher), "{command}");
    }
    assert!(!std::path::Path::new(&format!("{project}/.cursor")).exists());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn existing_user_install_ignores_project_hook_when_user_hook_is_missing() {
    let root = temp_root("claude-user-hook-backfill");
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for dir in [&project, &home, &tmpdir] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    let bundle = create_fake_universal_bundle(&project, &[".claude"]);
    let env = base_env(&home, &tmpdir, &bundle);
    let args = ["install", "-y", "--user", "--providers=claude"];

    let first = run_cli(&args, &project, &env);
    assert_eq!(first.code, 0, "{}\n{}", first.stdout, first.stderr);
    std::fs::remove_file(format!("{home}/.claude/settings.json")).unwrap();
    write(
        &format!("{home}/.claude/settings.local.json"),
        r#"{"hooks":{"PostToolUse":[{"hooks":[{"type":"command","command":"\"~/.claude/skills/impeccable/scripts/impeccable\" hook"}]}]}}"#,
    );
    write(
        &format!("{project}/.claude/settings.local.json"),
        r#"{"hooks":{"PostToolUse":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/impeccable\" hook"}]}]}}"#,
    );

    let second = run_cli(&args, &project, &env);
    assert_eq!(second.code, 0, "{}\n{}", second.stdout, second.stderr);
    assert!(manifest_names_launcher(&format!("{home}/.claude/settings.json"), &home, ".claude"));
    assert!(!std::path::Path::new(&format!("{home}/.claude/settings.local.json")).exists());
    assert!(!std::path::Path::new(&format!("{project}/.claude/settings.local.json")).exists());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn repeat_user_install_prunes_duplicate_project_hook_when_user_hook_exists() {
    let root = temp_root("claude-user-hook-repeat");
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for dir in [&project, &home, &tmpdir] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    let bundle = create_fake_universal_bundle(&project, &[".claude"]);
    let env = base_env(&home, &tmpdir, &bundle);
    let args = ["install", "-y", "--user", "--providers=claude"];

    let first = run_cli(&args, &project, &env);
    assert_eq!(first.code, 0, "{}\n{}", first.stdout, first.stderr);
    assert!(manifest_names_launcher(&format!("{home}/.claude/settings.json"), &home, ".claude"));
    let project_local = format!("{project}/.claude/settings.local.json");
    write(
        &project_local,
        r#"{"permissions":{"allow":["Bash(ls)"]},"hooks":{"PostToolUse":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/impeccable\" hook"}]}]}}"#,
    );

    let second = run_cli(&args, &project, &env);
    assert_eq!(second.code, 0, "{}\n{}", second.stdout, second.stderr);
    assert!(manifest_names_launcher(&format!("{home}/.claude/settings.json"), &home, ".claude"));
    let local = read(&project_local);
    assert!(!local.contains("impeccable"), "duplicate project hook survived a repeat install: {local}");
    let local_json: Value = serde_json::from_str(&local).unwrap();
    assert_eq!(local_json["permissions"]["allow"][0], "Bash(ls)");
    std::fs::remove_dir_all(&root).ok();
}

/// Regression (PR #986 review): a user hook that is only marked, not current
/// (a legacy `hook.mjs` entry), must be rewritten on a repeat install, and the
/// project hook may be pruned only once the user hook is current.
#[test]
fn repeat_user_install_replaces_legacy_user_hook_before_pruning_project_hook() {
    let root = temp_root("claude-user-hook-legacy");
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for dir in [&project, &home, &tmpdir] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    let bundle = create_fake_universal_bundle(&project, &[".claude"]);
    let env = base_env(&home, &tmpdir, &bundle);
    let args = ["install", "-y", "--user", "--providers=claude"];

    let first = run_cli(&args, &project, &env);
    assert_eq!(first.code, 0, "{}\n{}", first.stdout, first.stderr);
    let user_settings = format!("{home}/.claude/settings.json");
    write(
        &user_settings,
        r#"{"model":"claude-sonnet-5","hooks":{"PostToolUse":[{"matcher":"Edit","hooks":[{"type":"command","command":"node \"~/.claude/skills/impeccable/scripts/hook.mjs\""}]}]}}"#,
    );
    let project_local = format!("{project}/.claude/settings.local.json");
    write(
        &project_local,
        r#"{"permissions":{"allow":["Bash(ls)"]},"hooks":{"PostToolUse":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/impeccable\" hook"}]}]}}"#,
    );

    let second = run_cli(&args, &project, &env);
    assert_eq!(second.code, 0, "{}\n{}", second.stdout, second.stderr);
    let user = read(&user_settings);
    assert!(manifest_names_launcher(&user_settings, &home, ".claude"), "user hook was not made current: {user}");
    assert!(!user.contains("hook.mjs"), "legacy user hook survived: {user}");
    let user_json: Value = serde_json::from_str(&user).unwrap();
    assert_eq!(user_json["model"], "claude-sonnet-5");
    let local = read(&project_local);
    assert!(!local.contains("impeccable"), "duplicate project hook survived: {local}");
    std::fs::remove_dir_all(&root).ok();
}

/// A user hook naming a launcher that no longer exists is not current either:
/// the project hook stays until a current user hook is written.
#[test]
fn user_hook_with_missing_launcher_is_not_current() {
    let root = temp_root("claude-user-hook-dangling");
    let home = format!("{root}/home");
    let settings = format!("{home}/.claude/settings.json");
    let command = impeccable_skills::hook_manifest::user_claude_hook_command(&home, false).unwrap();
    write(
        &settings,
        &impeccable_context::hook_wiring::claude_manifest_for_command(&command).to_string(),
    );
    assert!(!impeccable_skills::hook_manifest::user_claude_hook_is_current_for(&home, false));
    write(&format!("{home}/.claude/skills/impeccable/scripts/impeccable"), "#!/bin/sh\n");
    assert!(impeccable_skills::hook_manifest::user_claude_hook_is_current_for(&home, false));
    // A legacy entry beside the current one still needs a rewrite.
    write(
        &settings,
        &serde_json::json!({"hooks":{"PostToolUse":[
            {"hooks":[{"type":"command","command":command}]},
            {"hooks":[{"type":"command","command":"node \"~/.claude/skills/impeccable/scripts/hook.mjs\""}]}
        ]}})
        .to_string(),
    );
    assert!(!impeccable_skills::hook_manifest::user_claude_hook_is_current_for(&home, false));
    std::fs::remove_dir_all(&root).ok();
}

// ─── Windows hook migration dedupe (665c51b9, #604)──────────────────────────

#[test]
fn merge_hook_manifests_replaces_legacy_windows_path_claude_hooks() {
    let legacy_path = r"C:\Users\alice\.claude\skills\impeccable\scripts\hook.mjs";
    let legacy_command = format!("[ ! -f \"{legacy_path}\" ] || node \"{legacy_path}\"");
    let fresh_command = format!("node -e \"guard\" \"{legacy_path}\"");
    let merged = merge_hook_manifests(
        &json!({
            "hooks": {
                "PostToolUse": [{ "matcher": "Edit|Write|MultiEdit", "hooks": [
                    { "type": "command", "command": legacy_command },
                ] }],
                "Stop": [{ "hooks": [{ "type": "command", "command": legacy_command }] }],
            },
        }),
        &json!({
            "hooks": {
                "PostToolUse": [{ "matcher": "Edit|Write|MultiEdit", "hooks": [
                    { "type": "command", "command": fresh_command },
                ] }],
                "Stop": [{ "hooks": [{ "type": "command", "command": fresh_command }] }],
            },
        }),
    );

    let post = merged["hooks"]["PostToolUse"].as_array().unwrap();
    let stop = merged["hooks"]["Stop"].as_array().unwrap();
    assert_eq!(post.len(), 1, "legacy Windows guard duplicated: {post:?}");
    assert_eq!(stop.len(), 1, "legacy Windows guard duplicated: {stop:?}");
    assert_eq!(post[0]["hooks"][0]["command"], Value::String(fresh_command.clone()));
    assert_eq!(stop[0]["hooks"][0]["command"], Value::String(fresh_command));
}

/// `update` ends with the doctor report on both of its success paths, and it
/// only reports: the project file the findings name stays as it was. The
/// fixes are the agent's to offer, so a run that installed a new version
/// ends by sending the user to the `doctor` command there.
#[test]
fn update_ends_with_the_doctor_report() {
    let root = temp_root("update-doctor-report");
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for dir in [&project, &home, &tmpdir] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    write(&format!("{project}/.claude/skills/impeccable/SKILL.md"), "---\nname: impeccable\nversion: 1.0.0\n---\n");
    let product = "# Product\n\n## Register\n\nbrand\n";
    write(&format!("{project}/PRODUCT.md"), product);
    let bundle = create_fake_universal_bundle(&root, &[".claude"]);
    let env = base_env(&home, &tmpdir, &bundle);

    let next_step = "\nNext step: run /impeccable doctor in your coding agent. It checks this project's setup against the version you just installed and offers the fixes.\n";
    for (last_line, installed) in [("Done!", true), ("Nothing else to do.", false)] {
        let r = run_cli(&["update", "-y"], &project, &env);
        assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
        let (_, report) = r.stdout.split_once(&format!("{last_line}\n\nImpeccable doctor:")).unwrap_or_else(|| panic!("{}", r.stdout));
        assert!(report.contains("product-deprecated-register"), "{}", r.stdout);
        assert_eq!(r.stdout.ends_with(next_step), installed, "{}", r.stdout);
    }
    assert_eq!(read(&format!("{project}/PRODUCT.md")), product);
    std::fs::remove_dir_all(&root).ok();
}

/// The npm shim runs `update` outside any skill folder, so the report takes
/// its harness from the skill it refreshed (the hook checks need one) and its
/// project from the working directory, even when that skill lives under home.
#[test]
fn update_doctor_report_checks_the_updated_harness_in_the_project() {
    let root = temp_root("update-doctor-harness");
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for dir in [&project, &home, &tmpdir] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    write(&format!("{home}/.claude/skills/impeccable/SKILL.md"), "---\nname: impeccable\nversion: 1.0.0\n---\n");
    write(&format!("{project}/PRODUCT.md"), "# Product\n\n## Register\n\nbrand\n");
    let bundle = create_fake_universal_bundle(&root, &[".claude"]);
    let env = base_env(&home, &tmpdir, &bundle);

    let r = run_cli(&["update", "-y", "--user", "--no-hooks"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    let (_, report) = r.stdout.split_once("Impeccable doctor:").unwrap_or_else(|| panic!("{}", r.stdout));
    assert!(report.contains("hook-not-installed"), "{}", r.stdout);
    assert!(report.contains("product-deprecated-register"), "{}", r.stdout);
    std::fs::remove_dir_all(&root).ok();
}

/// Two harnesses in one project share every finding but the hook ones, so the
/// report lists each harness's missing hook and the shared findings once.
#[test]
fn update_doctor_report_merges_the_updated_harnesses() {
    let root = temp_root("update-doctor-merge");
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for dir in [&project, &home, &tmpdir] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    for provider in [".claude", ".cursor"] {
        write(&format!("{project}/{provider}/skills/impeccable/SKILL.md"), "---\nname: impeccable\nversion: 1.0.0\n---\n");
    }
    write(&format!("{project}/PRODUCT.md"), "# Product\n\n## Register\n\nbrand\n");
    let bundle = create_fake_universal_bundle(&root, &[".claude", ".cursor"]);
    let mut env = base_env(&home, &tmpdir, &bundle);
    // A provider id exported in the shell must not make every pass check the
    // same harness: each refreshed folder names its own.
    env.insert("IMPECCABLE_PROVIDER_ID".to_string(), "claude-code".to_string());

    let r = run_cli(&["update", "-y", "--no-hooks"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    let (_, report) = r.stdout.split_once("Impeccable doctor:").unwrap_or_else(|| panic!("{}", r.stdout));
    assert!(report.contains("hook-not-installed  [.claude/settings.local.json]"), "{}", r.stdout);
    assert!(report.contains("hook-not-installed  [.cursor/hooks.json]"), "{}", r.stdout);
    assert_eq!(report.matches("product-deprecated-register").count(), 1, "{}", r.stdout);
    std::fs::remove_dir_all(&root).ok();
}

// `.codex/skills` is not an install target (Codex reads repository skills
// from `.agents/skills`), so a copy there is reported, never refreshed (#1391).
fn codex_dir_project(name: &str, with_agents: bool, copy_under_home: bool) -> (String, String, HashMap<String, String>) {
    let root = temp_root(name);
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let tmpdir = format!("{root}/tmp");
    for dir in [&project, &home, &tmpdir] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    let copy_root = if copy_under_home { &home } else { &project };
    write(&format!("{copy_root}/.codex/skills/impeccable/SKILL.md"), "---\nname: impeccable\nversion: 3.9.1\n---\n");
    if with_agents {
        write(&format!("{project}/.agents/skills/impeccable/SKILL.md"), "---\nname: impeccable\nversion: 1.0.0\n---\n");
    }
    let bundle = create_fake_universal_bundle(&root, &[".agents", ".claude"]);
    let env = base_env(&home, &tmpdir, &bundle);
    (root, project, env)
}

#[test]
fn update_names_a_codex_skills_copy_it_cannot_find() {
    let (root, project, env) = codex_dir_project("update-codex-dir-only", false, false);
    let r = run_cli(&["update", "-y"], &project, &env);
    assert_eq!(r.code, 1, "{}\n{}", r.stdout, r.stderr);
    let expected = "No impeccable skill folders found in this project or at the user level.\n\
        Found an Impeccable skill at .codex/skills/impeccable, which update does not manage: Codex reads repository skills from .agents/skills, so that copy is never loaded. Run `npx impeccable install --providers=codex` to install it there, then delete .codex/skills/impeccable.\n\
        Run `npx impeccable install` to install first.\n";
    assert_eq!(r.stdout, expected);
    assert!(read(&format!("{project}/.codex/skills/impeccable/SKILL.md")).contains("version: 3.9.1"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn update_names_a_codex_skills_copy_beside_the_agents_install() {
    let (root, project, env) = codex_dir_project("update-codex-dir-beside", true, false);
    let r = run_cli(&["update", "-y", "--no-hooks"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    let note = "Found an Impeccable skill at .codex/skills/impeccable, which update does not manage: Codex reads repository skills from .agents/skills, so that copy is never loaded. Delete .codex/skills/impeccable.\nDone!\n";
    assert!(r.stdout.contains(note), "{}", r.stdout);
    assert!(r.stdout.contains("Updated 1 skill(s)"), "{}", r.stdout);
    assert!(read(&format!("{project}/.codex/skills/impeccable/SKILL.md")).contains("version: 3.9.1"));
    assert!(read(&format!("{project}/.agents/skills/impeccable/SKILL.md")).contains("9.9.9-local"));
    // The up-to-date path says it too, before its closing line.
    let r = run_cli(&["update", "-y", "--no-hooks"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Delete .codex/skills/impeccable.\nNothing else to do.\n"), "{}", r.stdout);
    std::fs::remove_dir_all(&root).ok();
}

#[cfg(unix)]
#[test]
fn update_is_silent_about_a_codex_skills_link_onto_the_agents_install() {
    let (root, project, env) = codex_dir_project("update-codex-dir-link", true, false);
    std::fs::remove_dir_all(format!("{project}/.codex/skills")).unwrap();
    std::os::unix::fs::symlink("../.agents/skills", format!("{project}/.codex/skills")).unwrap();
    // A second skill in the linked folder is that install's too, not a copy.
    write(&format!("{project}/.agents/skills/teach-impeccable/SKILL.md"), "---\nname: teach-impeccable\nversion: 1.0.0\n---\n");
    let r = run_cli(&["update", "-y", "--no-hooks"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(!r.stdout.contains("which update does not manage"), "{}", r.stdout);
    // A linked entry does not hide a real copy beside it.
    std::fs::remove_file(format!("{project}/.codex/skills")).unwrap();
    std::fs::create_dir_all(format!("{project}/.codex/skills")).unwrap();
    std::os::unix::fs::symlink("../../.agents/skills/impeccable", format!("{project}/.codex/skills/impeccable")).unwrap();
    write(&format!("{project}/.codex/skills/teach-impeccable/SKILL.md"), "---\nname: teach-impeccable\nversion: 3.9.1\n---\n");
    let r = run_cli(&["update", "-y", "--no-hooks"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Found an Impeccable skill at .codex/skills/teach-impeccable, which update does not manage"), "{}", r.stdout);
    // `.agents` and `.codex` both linked onto one checkout (`impeccable link`)
    // while a copied `.claude` install keeps the update going: the `.codex`
    // link is the same install as the `.agents` one, not a copy.
    let checkout = format!("{root}/checkout/impeccable");
    write(&format!("{checkout}/SKILL.md"), "---\nname: impeccable\nversion: 1.0.0\n---\n");
    std::fs::remove_dir_all(format!("{project}/.agents/skills/impeccable")).unwrap();
    std::os::unix::fs::symlink(&checkout, format!("{project}/.agents/skills/impeccable")).unwrap();
    std::fs::remove_dir_all(format!("{project}/.codex/skills")).unwrap();
    std::fs::create_dir_all(format!("{project}/.codex/skills")).unwrap();
    std::os::unix::fs::symlink(&checkout, format!("{project}/.codex/skills/impeccable")).unwrap();
    write(&format!("{project}/.claude/skills/impeccable/SKILL.md"), "---\nname: impeccable\nversion: 1.0.0\n---\n");
    let r = run_cli(&["update", "-y", "--no-hooks"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Continuing with copied installs in: .claude"), "{}", r.stdout);
    assert!(!r.stdout.contains("which update does not manage"), "{}", r.stdout);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn update_falling_back_to_the_user_install_names_the_project_codex_copy() {
    let (root, project, env) = codex_dir_project("update-codex-dir-fallback", false, false);
    let home = format!("{root}/home");
    write(&format!("{home}/.agents/skills/impeccable/SKILL.md"), "---\nname: impeccable\nversion: 1.0.0\n---\n");
    let r = run_cli(&["update", "-y", "--no-hooks"], &project, &env);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.contains("Updating the user level install"), "{}", r.stdout);
    let note = "Found an Impeccable skill at .codex/skills/impeccable, which update does not manage: Codex reads repository skills from .agents/skills, so that copy is never loaded. Run `npx impeccable install --providers=codex` to install it there, then delete .codex/skills/impeccable.\nDone!\n";
    assert!(r.stdout.contains(note), "{}", r.stdout);
    assert!(read(&format!("{project}/.codex/skills/impeccable/SKILL.md")).contains("version: 3.9.1"));
    assert!(read(&format!("{home}/.agents/skills/impeccable/SKILL.md")).contains("9.9.9-local"));
    // A project entry linked onto the user install just updated is that install.
    #[cfg(unix)]
    {
        std::fs::remove_dir_all(format!("{project}/.codex/skills/impeccable")).unwrap();
        std::os::unix::fs::symlink(format!("{home}/.agents/skills/impeccable"), format!("{project}/.codex/skills/impeccable")).unwrap();
        let r = run_cli(&["update", "-y", "--no-hooks"], &project, &env);
        assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
        assert!(!r.stdout.contains("which update does not manage"), "{}", r.stdout);
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn update_user_names_a_codex_skills_copy_under_home() {
    let (root, project, env) = codex_dir_project("update-codex-dir-home", false, true);
    let r = run_cli(&["update", "-y", "--user"], &project, &env);
    assert_eq!(r.code, 1, "{}\n{}", r.stdout, r.stderr);
    assert!(
        r.stdout.contains("Found an Impeccable skill at ~/.codex/skills/impeccable, which update does not manage: the user-level install Impeccable maintains is ~/.agents/skills/impeccable. Run `npx impeccable install --providers=codex --scope=global` to install it there, then delete ~/.codex/skills/impeccable so Codex loads one copy.\n"),
        "{}",
        r.stdout
    );
    std::fs::remove_dir_all(&root).ok();
}
