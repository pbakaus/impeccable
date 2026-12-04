//! An update an agent runs for someone (no terminal, no `-y`, not CI) with no saved
//! usage answer ends like install's: exit 2 and a question for the person, whether it
//! updated anything or found the skills up to date, since someone who installed
//! before install asked may never have answered. A failed update asks nothing.

use std::collections::HashMap;
use std::path::PathBuf;

use impeccable_common::Io;

const SKILL: &str = "---\nname: impeccable\nversion: 9.9.9\n---\n";

struct Fixture {
    project: String,
    home: String,
    bundle: String,
    env: HashMap<String, String>,
}

fn write(path: &str, content: &str) {
    let p = std::path::Path::new(path);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

/// A project with a `.git` dir and a Claude bundle, nothing installed yet.
fn fixture(name: &str) -> Fixture {
    let root = std::env::temp_dir().join(format!("impeccable-update-ask-{name}-{}", std::process::id())).to_string_lossy().into_owned();
    let _ = std::fs::remove_dir_all(&root);
    let (project, home, bundle) = (format!("{root}/project"), format!("{root}/home"), format!("{root}/bundle"));
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    write(&format!("{bundle}/.claude/skills/impeccable/SKILL.md"), SKILL);
    let mut env = HashMap::new();
    env.insert("HOME".to_string(), home.clone());
    env.insert("USERPROFILE".to_string(), home.clone());
    env.insert("TMPDIR".to_string(), root.clone());
    env.insert("TEMP".to_string(), root.clone());
    env.insert("IMPECCABLE_BUNDLE_PATH".to_string(), bundle.clone());
    Fixture { project, home, bundle, env }
}

/// Runs a verb with no terminal and nothing piped in, as an agent's shell does.
fn run(fx: &Fixture, args: &[&str]) -> (i32, String, String) {
    let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let (mut io, captured) = Io::captured("", PathBuf::from(&fx.project), fx.env.clone());
    let code = impeccable_skills::run(&argv, &mut io);
    drop(io);
    let stdout = String::from_utf8_lossy(&captured.stdout.borrow()).into_owned();
    let stderr = String::from_utf8_lossy(&captured.stderr.borrow()).into_owned();
    (code, stdout, stderr)
}

/// Installs Claude into the project with `-y`, which asks nothing.
fn install(fx: &Fixture) {
    let (code, stdout, stderr) = run(fx, &["install", "-y", "--providers=claude", "--scope=project", "--no-hooks"]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
}

fn update(fx: &Fixture, extra: &[&str]) -> (i32, String, String) {
    let mut args = vec!["update", "--no-hooks"];
    args.extend_from_slice(extra);
    run(fx, &args)
}

fn assert_asks(code: i32, stdout: &str, stderr: &str) {
    assert_eq!(code, 2, "{stdout}\n{stderr}");
    assert!(stderr.contains("Almost done: Impeccable needs the person's answer"), "{stderr}");
    assert!(stderr.contains("Help improve Impeccable?"), "{stderr}");
    assert!(stderr.contains("Show me what you'd share first"), "{stderr}");
    assert!(stderr.contains("npx impeccable telemetry on (yes) or npx impeccable telemetry off (no)"), "{stderr}");
    assert!(stderr.contains("skip its install and usage question: Impeccable is installed and the question is answered"), "{stderr}");
    assert!(stderr.contains("curl -fsSL https://impeccable.style/prompts/agent-setup.md"), "{stderr}");
}

#[test]
fn an_agents_update_with_no_answer_updates_then_hands_over_the_questions() {
    let fx = fixture("updated");
    install(&fx);
    write(&format!("{}/.claude/skills/impeccable/SKILL.md", fx.bundle), "---\nname: impeccable\nversion: 9.9.10\n---\n");
    let (code, stdout, stderr) = update(&fx, &[]);
    assert!(stdout.contains("Updated 1 skill(s)"), "{stdout}");
    assert!(std::fs::read_to_string(format!("{}/.claude/skills/impeccable/SKILL.md", fx.project)).unwrap().contains("9.9.10"));
    assert_asks(code, &stdout, &stderr);
}

#[test]
fn an_agents_update_that_finds_the_skills_up_to_date_asks_too() {
    let fx = fixture("current");
    install(&fx);
    let (code, stdout, stderr) = update(&fx, &[]);
    assert!(stdout.contains("Skills are up to date"), "{stdout}");
    assert_asks(code, &stdout, &stderr);
}

#[test]
fn a_saved_answer_yes_ci_and_an_env_opt_out_keep_the_normal_ending() {
    let fx = fixture("answered");
    install(&fx);
    write(&format!("{}/.impeccable/config.json", fx.home), "{\"telemetry\": false}\n");
    let (code, stdout, stderr) = update(&fx, &[]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(!stderr.contains("Almost done"), "{stderr}");

    let fx = fixture("yes");
    install(&fx);
    let (code, _, stderr) = update(&fx, &["-y"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(!stderr.contains("Almost done"), "{stderr}");

    for (name, key) in [("ci", "CI"), ("dnt", "DO_NOT_TRACK"), ("nt", "IMPECCABLE_NO_TELEMETRY")] {
        let mut fx = fixture(name);
        install(&fx);
        fx.env.insert(key.to_string(), "1".to_string());
        let (code, _, stderr) = update(&fx, &[]);
        assert_eq!(code, 0, "{key}: {stderr}");
        assert!(!stderr.contains("Almost done"), "{key}: {stderr}");
    }
}

#[test]
fn a_failed_update_asks_nothing() {
    // Nothing installed to update.
    let fx = fixture("missing");
    let (code, stdout, stderr) = update(&fx, &[]);
    assert_eq!(code, 1, "{stdout}\n{stderr}");
    assert!(stdout.contains("No impeccable skill folders found"), "{stdout}");
    assert!(!stderr.contains("Almost done"), "{stderr}");

    // The bundle cannot be read.
    let mut fx = fixture("no-bundle");
    install(&fx);
    fx.env.insert("IMPECCABLE_BUNDLE_PATH".to_string(), format!("{}/gone", fx.bundle));
    let (code, _, stderr) = update(&fx, &[]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("Download failed"), "{stderr}");
    assert!(!stderr.contains("Almost done"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn an_agents_update_over_only_linked_skills_asks_too() {
    let fx = fixture("linked");
    let checkout = format!("{}/vendor/impeccable", fx.project);
    write(&format!("{checkout}/.claude/skills/impeccable/SKILL.md"), SKILL);
    let source = format!("--source={checkout}");
    let (code, _, stderr) = run(&fx, &["link", "-y", "--providers=claude", &source]);
    assert_eq!(code, 0, "{stderr}");
    let (code, stdout, stderr) = update(&fx, &[]);
    assert!(stdout.contains("Linked skills found in: .claude"), "{stdout}");
    assert_asks(code, &stdout, &stderr);
}
