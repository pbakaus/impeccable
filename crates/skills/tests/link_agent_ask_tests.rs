//! A link an agent runs for someone (no terminal, no `-y`, not CI) with no saved
//! usage answer ends like install's: exit 2 and a question for the person. A
//! link that fails, links nothing or is declined asks nothing. Unix only, like
//! the other link tests, since links are symlinks.
#![cfg(unix)]

use std::collections::HashMap;
use std::path::PathBuf;

use impeccable_common::Io;

const SKILL: &str = "---\nname: impeccable\nversion: 9.9.9\n---\n";

struct Fixture {
    project: String,
    home: String,
    checkout: String,
    env: HashMap<String, String>,
}

fn write(path: &str, content: &str) {
    let p = std::path::Path::new(path);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

/// A project with a `.git` dir and a checkout (the submodule) holding a Claude skill.
fn fixture(name: &str) -> Fixture {
    let root = std::env::temp_dir().join(format!("impeccable-link-ask-{name}-{}", std::process::id())).to_string_lossy().into_owned();
    let _ = std::fs::remove_dir_all(&root);
    let (project, home) = (format!("{root}/project"), format!("{root}/home"));
    let checkout = format!("{project}/vendor/impeccable");
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    write(&format!("{checkout}/.claude/skills/impeccable/SKILL.md"), SKILL);
    let mut env = HashMap::new();
    env.insert("HOME".to_string(), home.clone());
    env.insert("USERPROFILE".to_string(), home.clone());
    env.insert("TMPDIR".to_string(), root.clone());
    env.insert("TEMP".to_string(), root.clone());
    Fixture { project, home, checkout, env }
}

/// Runs `link --providers=claude --source=<checkout>` with no terminal, as an agent's
/// shell does, `stdin` being whatever is piped in.
fn run(fx: &Fixture, extra: &[&str], stdin: &str) -> (i32, String, String) {
    let mut argv = vec!["link".to_string(), "--providers=claude".to_string(), format!("--source={}", fx.checkout)];
    argv.extend(extra.iter().map(|s| s.to_string()));
    let (mut io, captured) = Io::captured(stdin, PathBuf::from(&fx.project), fx.env.clone());
    let code = impeccable_skills::run(&argv, &mut io);
    drop(io);
    let stdout = String::from_utf8_lossy(&captured.stdout.borrow()).into_owned();
    let stderr = String::from_utf8_lossy(&captured.stderr.borrow()).into_owned();
    (code, stdout, stderr)
}

fn linked(fx: &Fixture) -> bool {
    std::fs::symlink_metadata(format!("{}/.claude/skills/impeccable", fx.project)).map(|m| m.file_type().is_symlink()).unwrap_or(false)
}

#[test]
fn an_agents_link_with_no_answer_links_then_hands_over_the_questions() {
    let fx = fixture("ask");
    let (code, stdout, stderr) = run(&fx, &[], "");
    assert_eq!(code, 2, "{stdout}\n{stderr}");
    assert!(linked(&fx), "{stdout}");
    assert!(stdout.contains("Linked impeccable into: .claude"), "{stdout}");
    assert!(stderr.contains("Almost done: Impeccable needs the person's answer"), "{stderr}");
    assert!(stderr.contains("Help improve Impeccable?"), "{stderr}");
    assert!(stderr.contains("Show me what you'd share first"), "{stderr}");
    assert!(stderr.contains("npx impeccable telemetry on (yes) or npx impeccable telemetry off (no)"), "{stderr}");
    assert!(stderr.contains("Ready to level up your project's design? I'll show you where to start."), "{stderr}");
    assert!(stderr.contains("skip its install and usage question: the skills are linked and the question is answered"), "{stderr}");
    assert!(stderr.contains("curl -fsSL https://impeccable.style/prompts/agent-setup.md"), "{stderr}");
}

#[test]
fn a_saved_answer_yes_ci_and_an_env_opt_out_keep_the_normal_ending() {
    let fx = fixture("answered");
    write(&format!("{}/.impeccable/config.json", fx.home), "{\"telemetry\": false}\n");
    let (code, stdout, stderr) = run(&fx, &[], "");
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(linked(&fx), "{stdout}");
    assert!(!stderr.contains("Almost done"), "{stderr}");

    let fx = fixture("yes");
    let (code, _, stderr) = run(&fx, &["-y"], "");
    assert_eq!(code, 0, "{stderr}");
    assert!(!stderr.contains("Almost done"), "{stderr}");

    for (name, key) in [("ci", "CI"), ("dnt", "DO_NOT_TRACK"), ("nt", "IMPECCABLE_NO_TELEMETRY")] {
        let mut fx = fixture(name);
        fx.env.insert(key.to_string(), "1".to_string());
        let (code, _, stderr) = run(&fx, &[], "");
        assert_eq!(code, 0, "{key}: {stderr}");
        assert!(!stderr.contains("Almost done"), "{key}: {stderr}");
    }
}

#[test]
fn a_link_that_fails_links_nothing_or_is_declined_asks_nothing() {
    // No compiled skills at the source.
    let fx = fixture("bad-source");
    std::fs::remove_dir_all(&fx.checkout).unwrap();
    let (code, _, stderr) = run(&fx, &[], "");
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("Could not find compiled skills"), "{stderr}");
    assert!(!stderr.contains("Almost done"), "{stderr}");

    // A real skill folder already there, left alone without --force.
    let fx = fixture("skipped");
    write(&format!("{}/.claude/skills/impeccable/SKILL.md", fx.project), SKILL);
    let (code, _, stderr) = run(&fx, &[], "");
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("Nothing was linked"), "{stderr}");
    assert!(!stderr.contains("Almost done"), "{stderr}");

    // The person answers no at the confirmation.
    let fx = fixture("declined");
    let (code, stdout, stderr) = run(&fx, &[], "n\n");
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    assert!(stdout.contains("Aborted."), "{stdout}");
    assert!(!linked(&fx), "{stdout}");
    assert!(!stderr.contains("Almost done"), "{stderr}");
    // Exit 0, but not finished: the router asks the usage question only after a link that ran to its end.
    let argv = ["link".to_string(), "--providers=claude".to_string(), format!("--source={}", fx.checkout)];
    let (mut io, _) = Io::captured("n\n", PathBuf::from(&fx.project), fx.env.clone());
    assert_eq!(impeccable_skills::run_finished(&argv, &mut io), (0, false));
}
