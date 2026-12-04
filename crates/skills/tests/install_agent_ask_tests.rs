//! An install an agent runs for someone (no terminal, no `-y`, not CI) with no saved
//! usage answer ends with exit 2 and a question for the person; everyone else gets
//! the normal ending.

use std::collections::HashMap;
use std::path::PathBuf;

use impeccable_common::Io;

const SKILL: &str = "---\nname: impeccable\nversion: 9.9.9\n---\n";

struct Fixture {
    project: String,
    home: String,
    env: HashMap<String, String>,
}

fn write(path: &str, content: &str) {
    let p = std::path::Path::new(path);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

/// A project with a `.git` dir, a home where Claude Code is set up, and a Claude bundle.
fn fixture(name: &str) -> Fixture {
    let root = std::env::temp_dir().join(format!("impeccable-agent-ask-{name}-{}", std::process::id())).to_string_lossy().into_owned();
    let _ = std::fs::remove_dir_all(&root);
    let (project, home, bundle) = (format!("{root}/project"), format!("{root}/home"), format!("{root}/bundle"));
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    std::fs::create_dir_all(format!("{home}/.claude")).unwrap();
    write(&format!("{bundle}/.claude/skills/impeccable/SKILL.md"), SKILL);
    let mut env = HashMap::new();
    env.insert("HOME".to_string(), home.clone());
    env.insert("USERPROFILE".to_string(), home.clone());
    env.insert("TMPDIR".to_string(), root.clone());
    env.insert("TEMP".to_string(), root.clone());
    env.insert("IMPECCABLE_BUNDLE_PATH".to_string(), bundle);
    Fixture { project, home, env }
}

/// Runs `install --no-hooks` with no terminal and nothing piped in, as an agent's shell does.
fn run(fx: &Fixture, extra: &[&str]) -> (i32, String, String) {
    let mut argv = vec!["install".to_string(), "--no-hooks".to_string()];
    argv.extend(extra.iter().map(|s| s.to_string()));
    let (mut io, captured) = Io::captured("", PathBuf::from(&fx.project), fx.env.clone());
    let code = impeccable_skills::run(&argv, &mut io);
    drop(io);
    let stdout = String::from_utf8_lossy(&captured.stdout.borrow()).into_owned();
    let stderr = String::from_utf8_lossy(&captured.stderr.borrow()).into_owned();
    (code, stdout, stderr)
}

fn installed(fx: &Fixture) -> bool {
    std::path::Path::new(&format!("{}/.claude/skills/impeccable/SKILL.md", fx.project)).exists()
}

#[test]
fn an_agents_install_with_no_answer_installs_then_hands_over_the_questions() {
    let fx = fixture("ask");
    let (code, stdout, stderr) = run(&fx, &[]);
    assert_eq!(code, 2, "{stdout}\n{stderr}");
    assert!(installed(&fx), "{stdout}");
    assert!(stderr.contains("Almost done: Impeccable needs the person's answer"), "{stderr}");
    assert!(stderr.contains("Help improve Impeccable?"), "{stderr}");
    assert!(stderr.contains("Show me what you'd share first"), "{stderr}");
    assert!(stderr.contains("npx impeccable telemetry on (yes) or npx impeccable telemetry off (no)"), "{stderr}");
    assert!(stderr.contains("Ready to level up your project's design? I'll show you where to start."), "{stderr}");
    assert!(stderr.contains("curl -fsSL https://impeccable.style/prompts/agent-setup.md"), "{stderr}");
    assert!(!stdout.contains("Now type /impeccable init"), "{stdout}");
}

#[test]
fn a_saved_answer_ends_the_install_normally() {
    let fx = fixture("answered");
    write(&format!("{}/.impeccable/config.json", fx.home), "{\"telemetry\": false}\n");
    let (code, stdout, stderr) = run(&fx, &[]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(stdout.contains("Now type /impeccable init"), "{stdout}");
    assert!(!stderr.contains("Almost done"), "{stderr}");
}

#[test]
fn yes_and_ci_and_an_env_opt_out_keep_the_normal_ending() {
    let fx = fixture("yes");
    let (code, stdout, stderr) = run(&fx, &["-y"]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(!stderr.contains("Almost done"), "{stderr}");

    let mut fx = fixture("ci");
    fx.env.insert("CI".to_string(), "true".to_string());
    let (code, _, stderr) = run(&fx, &[]);
    assert_eq!(code, 0, "{stderr}");
    assert!(!stderr.contains("Almost done"), "{stderr}");

    let mut fx = fixture("dnt");
    fx.env.insert("DO_NOT_TRACK".to_string(), "1".to_string());
    let (code, _, stderr) = run(&fx, &[]);
    assert_eq!(code, 0, "{stderr}");
    assert!(!stderr.contains("Almost done"), "{stderr}");
}

// Catches a finished install, fresh or over an existing one, counting as unfinished:
// the router asks the usage question only after an install that ran to its end, so a
// declined one (Ctrl-D at its questions also exits 0) asks nothing.
#[test]
fn a_fresh_or_repeat_install_has_finished() {
    let fx = fixture("finished");
    write(&format!("{}/.impeccable/config.json", fx.home), "{\"telemetry\": true}\n");
    for _ in 0..2 {
        let (mut io, captured) = Io::captured("", PathBuf::from(&fx.project), fx.env.clone());
        let finished = impeccable_skills::run_finished(&["install".to_string(), "--no-hooks".to_string()], &mut io);
        drop(io);
        assert_eq!(finished, (0, true), "{}", String::from_utf8_lossy(&captured.stdout.borrow()));
        assert!(installed(&fx));
    }
}
