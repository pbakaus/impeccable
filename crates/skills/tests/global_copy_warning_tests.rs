//! A project install names an all-projects copy only when it belongs to a
//! harness being installed (#1784). Claude Code never reads `~/.cursor/skills`,
//! so a Claude install beside an old Cursor copy must stay quiet, and the
//! command it does print updates only that harness.

use std::collections::HashMap;
use std::path::PathBuf;

use impeccable_common::Io;
use impeccable_skills::engine_binary::platform_tag;

const WARNING: &str = "installed for all projects";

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

fn write_skill(skills_dir: &str, version: &str) {
    let dir = format!("{skills_dir}/impeccable");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(format!("{dir}/SKILL.md"), format!("---\nname: impeccable\nversion: {version}\n---\n# impeccable\n")).unwrap();
}

/// A project, a home and a local bundle at 9.9.9 for `providers`. `None` off
/// the supported platforms, where the staged engine binary has no name.
fn fixture(name: &str, providers: &[&str]) -> Option<Fixture> {
    let (os, arch) = platform_tag()?;
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let root = std::env::temp_dir().join(format!("impeccable-{name}-{}-{nanos}", std::process::id())).to_string_lossy().into_owned();
    let (project, home, tmp, bundle) = (format!("{root}/project"), format!("{root}/home"), format!("{root}/tmp"), format!("{root}/bundle"));
    for d in [&project, &home, &tmp] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(format!("{project}/.git")).unwrap();
    for provider in providers {
        let skills = format!("{bundle}/{provider}/skills");
        write_skill(&skills, "9.9.9");
        // A staged engine binary keeps install_engine_binaries off the network.
        let bin = format!("{skills}/impeccable/scripts/bin/{os}-{arch}");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(format!("{bin}/impeccable"), "#!/bin/sh\nexit 0\n").unwrap();
    }
    let env = [("HOME", &home), ("USERPROFILE", &home), ("TMPDIR", &tmp), ("TEMP", &tmp), ("IMPECCABLE_BUNDLE_PATH", &bundle)]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect();
    Some(Fixture { root, project, home, env })
}

fn run(fx: &Fixture, args: &[&str]) -> (i32, String, String) {
    let (mut io, captured) = Io::captured("", PathBuf::from(&fx.project), fx.env.clone());
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let code = impeccable_skills::run(&args, &mut io);
    let stdout = String::from_utf8_lossy(&captured.stdout.borrow()).into_owned();
    let stderr = String::from_utf8_lossy(&captured.stderr.borrow()).into_owned();
    (code, stdout, stderr)
}

/// Installs Claude into the project twice: the fresh install, then the
/// already-installed path, which names the global copy on its own.
fn install_claude_twice(fx: &Fixture) -> [String; 2] {
    let args = ["install", "-y", "--providers=claude", "--scope=project", "--no-hooks"];
    [(); 2].map(|_| {
        let (code, stdout, stderr) = run(fx, &args);
        assert_eq!(code, 0, "install failed.\nstdout:\n{stdout}\nstderr:\n{stderr}");
        stdout
    })
}

#[test]
fn another_harness_global_copy_does_not_warn_a_claude_install() {
    let Some(fx) = fixture("global-copy-other", &[".claude"]) else { return };
    // The reporter's machine: an old Cursor copy and an older Codex one, nothing for Claude Code.
    write_skill(&format!("{}/.cursor/skills", fx.home), "4.7.1");
    write_skill(&format!("{}/.agents/skills", fx.home), "4.3.1");
    for stdout in install_claude_twice(&fx) {
        assert!(!stdout.contains(WARNING), "warned about another harness's copy:\n{stdout}");
    }
}

#[test]
fn claude_global_copy_warns_and_names_claude_code() {
    let Some(fx) = fixture("global-copy-claude", &[".claude"]) else { return };
    write_skill(&format!("{}/.cursor/skills", fx.home), "4.3.1");
    write_skill(&format!("{}/.claude/skills", fx.home), "4.7.1");
    for stdout in install_claude_twice(&fx) {
        let line = stdout.lines().find(|l| l.contains(WARNING)).unwrap_or_else(|| panic!("no warning:\n{stdout}"));
        assert!(line.contains("Claude Code") && line.contains("4.7.1") && line.contains("9.9.9"), "{line}");
        assert!(line.contains("npx impeccable update --user --providers=claude"), "{line}");
        assert!(!line.contains("4.3.1"), "named the Cursor copy: {line}");
    }
}

#[test]
fn update_user_with_providers_leaves_other_harnesses_alone() {
    let Some(fx) = fixture("update-user-providers", &[".claude", ".cursor"]) else { return };
    let (claude, cursor) = (format!("{}/.claude/skills", fx.home), format!("{}/.cursor/skills", fx.home));
    write_skill(&claude, "4.7.1");
    write_skill(&cursor, "4.7.1");
    // Codex's install and a stray `.codex/skills` copy: a Claude-only run has nothing to say about them.
    write_skill(&format!("{}/.agents/skills", fx.home), "4.3.1");
    write_skill(&format!("{}/.codex/skills", fx.home), "4.3.1");
    let version = |skills: &str| std::fs::read_to_string(format!("{skills}/impeccable/SKILL.md")).unwrap();

    let (code, stdout, stderr) = run(&fx, &["update", "--user", "--providers=claude", "-y", "--no-hooks"]);
    assert_eq!(code, 0, "update failed.\nstdout:\n{stdout}\nstderr:\n{stderr}");
    assert!(stdout.contains("Updating the user level install: ~ (.claude)"), "{stdout}");
    assert!(version(&claude).contains("version: 9.9.9"), "Claude copy was not updated");
    assert!(version(&cursor).contains("version: 4.7.1"), "Cursor copy was updated");
    assert!(!stdout.contains(".codex/skills"), "named Codex's copy in a Claude-only run:\n{stdout}");

    let (code, _, stderr) = run(&fx, &["update", "--user", "--providers=claude,nope", "-y"]);
    assert_eq!(code, 1);
    assert!(stderr.contains("Unknown provider(s): nope"), "{stderr}");
}

// Update's prefix migration (`i-impeccable` to `impeccable`) deletes the
// unprefixed copy before renaming, so it must stay inside the selected providers.
#[test]
fn scoped_update_leaves_an_excluded_prefixed_install_alone() {
    let Some(fx) = fixture("update-scoped-prefixed", &[".claude", ".cursor"]) else { return };
    let (claude, cursor) = (format!("{}/.claude/skills", fx.home), format!("{}/.cursor/skills", fx.home));
    write_skill(&claude, "4.7.1");
    write_skill(&cursor, "4.7.1");
    std::fs::create_dir_all(format!("{cursor}/i-impeccable")).unwrap();
    std::fs::write(format!("{cursor}/i-impeccable/SKILL.md"), "---\nname: i-impeccable\nversion: 4.0.0\n---\n").unwrap();

    let (code, stdout, stderr) = run(&fx, &["update", "--user", "--providers=claude", "-y", "--no-hooks"]);
    assert_eq!(code, 0, "update failed.\nstdout:\n{stdout}\nstderr:\n{stderr}");
    let read = |path: &str| std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}\n{stdout}"));
    assert!(read(&format!("{cursor}/i-impeccable/SKILL.md")).contains("version: 4.0.0"), "Cursor's prefixed copy moved");
    assert!(read(&format!("{cursor}/impeccable/SKILL.md")).contains("version: 4.7.1"), "Cursor's copy was replaced");
    assert!(read(&format!("{claude}/impeccable/SKILL.md")).contains("version: 9.9.9"), "Claude copy was not updated");
}

// Catches the version line reading the first copy in any folder: Claude sits
// first in that order, so an update of Cursor alone reported Claude's version.
#[test]
fn scoped_update_reports_the_updated_providers_version() {
    let Some(fx) = fixture("update-scoped-version", &[".claude", ".cursor"]) else { return };
    write_skill(&format!("{}/.claude/skills", fx.home), "4.7.1");
    write_skill(&format!("{}/.cursor/skills", fx.home), "4.6.0");
    let args = ["update", "--user", "--providers=cursor", "-y", "--no-hooks"];

    let (code, stdout, stderr) = run(&fx, &args);
    assert_eq!(code, 0, "update failed.\nstdout:\n{stdout}\nstderr:\n{stderr}");
    assert!(stdout.contains("Updated 1 skill(s) to v9.9.9."), "{stdout}");
    assert!(!stdout.contains("4.7.1"), "reported Claude's version:\n{stdout}");

    let (code, stdout, stderr) = run(&fx, &args);
    assert_eq!(code, 0, "repeat update failed.\nstdout:\n{stdout}\nstderr:\n{stderr}");
    assert!(stdout.contains("Skills are up to date (v9.9.9)."), "{stdout}");
}
