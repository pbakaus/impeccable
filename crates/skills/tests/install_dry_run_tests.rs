//! `install --dry-run`: print a plan, write nothing, fetch no bundle.

use std::collections::HashMap;
use std::path::PathBuf;

use impeccable_common::Io;

const SKILL: &str = "---\nname: impeccable\nversion: 9.9.9-local\n---\n\nDry-run fixture.\n";

struct Fixture {
    root: String,
    project: String,
    home: String,
    env: HashMap<String, String>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

fn temp_root(name: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("impeccable-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp root");
    let real = dir.canonicalize().unwrap().to_string_lossy().into_owned();
    real.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(real)
}

fn write(path: &str, content: &str) {
    let p = std::path::Path::new(path);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

fn fixture(name: &str) -> Fixture {
    let root = temp_root(name);
    let (project, home) = (format!("{root}/project"), format!("{root}/home"));
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let mut env = HashMap::new();
    env.insert("HOME".to_string(), home.clone());
    env.insert("USERPROFILE".to_string(), home.clone());
    env.insert("TMPDIR".to_string(), root.clone());
    env.insert("TEMP".to_string(), root.clone());
    Fixture { root, project, home, env }
}

fn seed_install(base: &str, provider: &str) {
    write(&format!("{base}/{provider}/skills/impeccable/SKILL.md"), SKILL);
}

fn run(fx: &Fixture, argv: &[&str]) -> (i32, String, String) {
    let args: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
    let (mut io, captured) = Io::captured("", PathBuf::from(&fx.project), fx.env.clone());
    let code = impeccable_skills::run(&args, &mut io);
    drop(io);
    let stdout = String::from_utf8_lossy(&captured.stdout.borrow()).into_owned();
    let stderr = String::from_utf8_lossy(&captured.stderr.borrow()).into_owned();
    (code, stdout, stderr)
}

fn exists(path: &str) -> bool {
    std::path::Path::new(path).exists()
}

fn dry_run_args(extra: &[&str]) -> Vec<String> {
    let mut args = vec![
        "install".to_string(),
        "--dry-run".to_string(),
        "-y".to_string(),
        "--providers=claude".to_string(),
        "--scope=project".to_string(),
    ];
    args.extend(extra.iter().map(|s| s.to_string()));
    args
}

fn run_dry(fx: &Fixture, extra: &[&str]) -> (i32, String, String) {
    let args = dry_run_args(extra);
    let argv: Vec<&str> = args.iter().map(String::as_str).collect();
    run(fx, &argv)
}

#[test]
fn dry_run_prints_plan_and_writes_nothing() {
    let fx = fixture("dry-run-plan");
    let (code, stdout, stderr) = run_dry(&fx, &[]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
    assert!(stdout.starts_with("Dry run: nothing will be written."), "{stdout}");
    assert!(stdout.contains("Scope:  project"), "{stdout}");
    assert!(stdout.contains("Root:   "), "{stdout}");
    assert!(stdout.contains("copy   .claude/skills/impeccable"), "{stdout}");
    assert!(stdout.contains("write  .claude/settings.local.json"), "{stdout}");
    assert!(stdout.contains("Would download the skill bundle."), "{stdout}");
    assert!(stdout.contains("Re-run without --dry-run to install."), "{stdout}");
    assert!(!exists(&format!("{}/.claude", fx.project)), "{stdout}");
    assert!(!exists(&format!("{}/.impeccable", fx.home)), "{stdout}");
}

#[test]
fn dry_run_without_bundle_path_still_exits_zero() {
    let fx = fixture("dry-run-no-bundle");
    assert!(!fx.env.contains_key("IMPECCABLE_BUNDLE_PATH"));
    let (code, stdout, stderr) = run_dry(&fx, &["--no-hooks"]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(stdout.contains("Would download the skill bundle."), "{stdout}");
    assert!(!exists(&format!("{}/.claude", fx.project)));
}

#[test]
fn dry_run_json_shape() {
    let fx = fixture("dry-run-json");
    let (code, stdout, stderr) = run_dry(&fx, &["--json"]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
    let value: serde_json::Value = serde_json::from_str(stdout.trim()).expect(&stdout);
    assert_eq!(value["dryRun"], true);
    assert_eq!(value["scope"], "project");
    assert_eq!(value["installRoot"], fx.project);
    assert_eq!(value["providers"], serde_json::json!(["claude"]));
    assert_eq!(value["hooksEnabled"], true);
    assert_eq!(value["wouldDownload"], true);
    let skills = value["skills"].as_array().expect("skills");
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0]["provider"], "claude");
    assert_eq!(skills[0]["path"], ".claude/skills/impeccable");
    assert_eq!(skills[0]["action"], "copy");
    let hooks = value["hooks"].as_array().expect("hooks");
    assert_eq!(hooks.len(), 1);
    assert_eq!(hooks[0]["provider"], "claude");
    assert_eq!(hooks[0]["path"], ".claude/settings.local.json");
    assert_eq!(hooks[0]["action"], "write");
    assert!(!exists(&format!("{}/.claude", fx.project)));
}

#[test]
fn dry_run_no_hooks_omits_hook_rows() {
    let fx = fixture("dry-run-no-hooks");
    let (code, stdout, stderr) = run_dry(&fx, &["--no-hooks"]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(stdout.contains("copy   .claude/skills/impeccable"), "{stdout}");
    assert!(!stdout.contains("Hooks:"), "{stdout}");
    assert!(!stdout.contains("settings.local.json"), "{stdout}");
    let (code, stdout, _) = run_dry(&fx, &["--no-hooks", "--json"]);
    assert_eq!(code, 0, "{stdout}");
    let value: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(value["hooksEnabled"], false);
    assert_eq!(value["hooks"], serde_json::json!([]));
    assert_eq!(value["wouldDownload"], true);
}

#[test]
fn dry_run_already_installed_skips_without_force() {
    let fx = fixture("dry-run-skip");
    seed_install(&fx.project, ".claude");
    write(
        &format!("{}/.claude/settings.local.json", fx.project),
        r#"{
  "hooks": {
    "PostToolUse": [
      { "hooks": [{ "type": "command", "command": "[ ! -f \"${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/impeccable\" ] || \"${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/impeccable\" hook" }] }
    ]
  }
}
"#,
    );
    let (code, stdout, stderr) = run_dry(&fx, &[]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(stdout.contains("Skills already present:"), "{stdout}");
    assert!(stdout.contains("skip   .claude/skills/impeccable"), "{stdout}");
    assert!(stdout.contains("skip   .claude/settings.local.json  (already wired)"), "{stdout}");
    assert!(stdout.contains("Would not download the skill bundle."), "{stdout}");
    assert!(stdout.contains("Re-run with --force to reinstall, or omit --dry-run to apply."), "{stdout}");
    assert!(!stdout.contains("Would download the skill bundle."), "{stdout}");
    let json_out = run_dry(&fx, &["--json"]).1;
    let value: serde_json::Value = serde_json::from_str(json_out.trim()).unwrap();
    assert_eq!(value["skills"][0]["action"], "skip");
    assert_eq!(value["hooks"][0]["action"], "skip");
    assert_eq!(value["wouldDownload"], false);
}

#[test]
fn dry_run_force_classifies_existing_as_replace() {
    let fx = fixture("dry-run-force");
    seed_install(&fx.project, ".claude");
    write(
        &format!("{}/.claude/settings.local.json", fx.project),
        r#"{
  "hooks": {
    "PostToolUse": [
      { "hooks": [{ "type": "command", "command": "[ ! -f \"${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/impeccable\" ] || \"${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/impeccable\" hook" }] }
    ]
  }
}
"#,
    );
    let (code, stdout, stderr) = run_dry(&fx, &["--force"]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(stdout.contains("replace .claude/skills/impeccable") || stdout.contains("replace  .claude/skills/impeccable"), "{stdout}");
    assert!(stdout.contains("replace .claude/settings.local.json") || stdout.contains("replace  .claude/settings.local.json"), "{stdout}");
    assert!(stdout.contains("Would download the skill bundle."), "{stdout}");
    assert!(!exists(&format!("{}/.claude/skills/impeccable/NEW.md", fx.project)));
    let json_out = run_dry(&fx, &["--force", "--json"]).1;
    let value: serde_json::Value = serde_json::from_str(json_out.trim()).unwrap();
    assert_eq!(value["skills"][0]["action"], "replace");
    assert_eq!(value["hooks"][0]["action"], "replace");
    assert_eq!(value["wouldDownload"], true);
}

#[test]
fn dry_run_channel_beta_does_not_rewrite_user_config() {
    let fx = fixture("dry-run-channel");
    let config = format!("{}/.impeccable/config.json", fx.home);
    write(&config, "{\"telemetry\": false}\n");
    let before = std::fs::read(&config).unwrap();
    let (code, stdout, stderr) = run_dry(&fx, &["--channel=beta", "--no-hooks"]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(!stdout.contains("Following the beta channel"), "{stdout}");
    assert_eq!(std::fs::read(&config).unwrap(), before, "user config was rewritten");
}

#[test]
fn dry_run_unknown_providers_scope_and_channel_still_exit_one() {
    let fx = fixture("dry-run-bad-flags");
    let (code, _, stderr) = run(
        &fx,
        &["install", "--dry-run", "-y", "--providers=not-a-harness", "--scope=project"],
    );
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("Unknown provider(s): not-a-harness"), "{stderr}");
    assert!(!exists(&format!("{}/.claude", fx.project)));

    let (code, _, stderr) = run(
        &fx,
        &["install", "--dry-run", "-y", "--providers=claude", "--scope=galaxy"],
    );
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("Unknown install scope: galaxy"), "{stderr}");

    let (code, _, stderr) = run(
        &fx,
        &["install", "--dry-run", "-y", "--providers=claude", "--scope=project", "--channel=nightly"],
    );
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("Unknown channel: nightly"), "{stderr}");
    assert!(!exists(&format!("{}/.impeccable/config.json", fx.home)));
}

#[test]
fn dry_run_without_yes_still_stops_when_stdin_is_exhausted() {
    let fx = fixture("dry-run-eof");
    let argv = vec!["install".to_string(), "--dry-run".to_string(), "--no-hooks".to_string()];
    let (mut io, captured) = Io::captured("", PathBuf::from(&fx.project), fx.env.clone());
    let code = impeccable_skills::run(&argv, &mut io);
    drop(io);
    let err = String::from_utf8_lossy(&captured.stderr.borrow()).into_owned();
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("npx impeccable install -y") && err.contains("--providers="), "{err}");
    assert!(!exists(&format!("{}/.claude", fx.project)));
}

#[test]
fn dry_run_two_providers_lists_both() {
    let fx = fixture("dry-run-two");
    let (code, stdout, stderr) = run(
        &fx,
        &["install", "--dry-run", "-y", "--providers=claude,cursor", "--scope=project", "--no-hooks"],
    );
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(stdout.contains("copy   .claude/skills/impeccable"), "{stdout}");
    assert!(stdout.contains("copy   .cursor/skills/impeccable"), "{stdout}");
    assert!(!stdout.contains("Hooks:"), "{stdout}");
    assert!(!exists(&format!("{}/.claude", fx.project)));
    assert!(!exists(&format!("{}/.cursor", fx.project)));
}

fn assert_project_relative_plan_path(path: &str, root: &str) {
    assert!(!path.contains('\\'), "plan path must use / on every platform, got {path}");
    let root_posix = root.replace('\\', "/");
    assert!(
        !path.replace('\\', "/").contains(&root_posix),
        "plan path must be relative to the project, not {root}: {path}"
    );
}

#[test]
fn dry_run_project_plan_paths_are_relative_with_forward_slashes() {
    let fx = fixture("dry-run-relpaths");
    let (code, stdout, stderr) = run_dry(&fx, &["--json"]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    let value: serde_json::Value = serde_json::from_str(stdout.trim()).expect(&stdout);
    let skill = value["skills"][0]["path"].as_str().expect("skill path");
    let hook = value["hooks"][0]["path"].as_str().expect("hook path");
    assert_eq!(skill, ".claude/skills/impeccable");
    assert_eq!(hook, ".claude/settings.local.json");
    assert_project_relative_plan_path(skill, &fx.project);
    assert_project_relative_plan_path(hook, &fx.project);
    assert!(!exists(&format!("{}/.claude", fx.project)));
}

#[test]
fn dry_run_global_scope_lists_home_relative_paths_and_writes_nothing() {
    let fx = fixture("dry-run-global");
    let (code, stdout, stderr) = run(
        &fx,
        &["install", "--dry-run", "-y", "--providers=claude", "--scope=global", "--no-hooks"],
    );
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(stdout.contains("Scope:  global"), "{stdout}");
    assert!(stdout.contains("copy   .claude/skills/impeccable"), "{stdout}");
    assert!(!stdout.contains(&format!("{}/.claude", fx.project)), "{stdout}");
    assert!(!exists(&format!("{}/.claude", fx.project)));
    assert!(!exists(&format!("{}/.claude", fx.home)));
    let json_out = run(
        &fx,
        &["install", "--dry-run", "-y", "--providers=claude", "--scope=global", "--no-hooks", "--json"],
    )
    .1;
    let value: serde_json::Value = serde_json::from_str(json_out.trim()).unwrap();
    assert_eq!(value["scope"], "global");
    assert_eq!(value["installRoot"], fx.home);
    assert_eq!(value["skills"][0]["path"], ".claude/skills/impeccable");
    assert_project_relative_plan_path(value["skills"][0]["path"].as_str().unwrap(), &fx.home);
    assert!(!exists(&format!("{}/.claude", fx.home)));
}
