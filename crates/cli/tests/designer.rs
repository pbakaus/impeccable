//! `impeccable designer`'s port-ownership rule (REN-2916, captain-4): a page counts as this repository's only
//! when every process listening on its port runs inside the repository.
#![cfg(unix)]

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn bin() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_impeccable"));
    c.env("IMPECCABLE_NO_UPDATE_CHECK", "1").env("IMPECCABLE_TELEMETRY", "off");
    c
}

/// A child that is killed when dropped, so a failed assertion leaves no server holding its port.
struct Killed(Child);
impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The engine's own live-server as a stand-in dev server, started in `dir` on `port`.
fn serve(dir: &Path, port: u16) -> Killed {
    let child = bin()
        .args(["live-server", &format!("--port={port}")])
        .current_dir(dir)
        .env("HOME", dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let child = Killed(child);
    let until = Instant::now() + Duration::from_secs(15);
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < until, "live-server never listened on {port}");
        std::thread::sleep(Duration::from_millis(100));
    }
    child
}

fn check(dir: &Path, origin: &str) -> (i32, String) {
    let out = bin().args(["designer", "check-origin", origin]).current_dir(dir).output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned())
}

// Catches (REN-2916, captain-4's rule) a designer that would take a draw for a page served from outside its repository.
#[test]
fn a_page_served_from_outside_the_repository_is_refused_and_its_own_is_accepted() {
    if Command::new("lsof").arg("-v").output().is_err() {
        eprintln!("no lsof here; skipping");
        return;
    }
    let root = std::env::temp_dir().join(format!("impeccable-designer-{}", std::process::id()));
    let (repo, outside) = (root.join("repo"), root.join("outside"));
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    assert!(Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    let (mine, theirs) = (18771, 18772);
    let a = serve(&repo, mine);
    let b = serve(&outside, theirs);

    let (code, out) = check(&repo, &format!("http://localhost:{mine}"));
    assert_eq!((code, out.as_str()), (0, "ok\n"));
    let (code, out) = check(&repo, &format!("http://127.0.0.1:{theirs}"));
    assert_eq!(code, 1, "{out}");
    assert!(out.starts_with("refused: not-your-server: port 18772 is served from ") && out.contains("outside"), "{out}");

    drop((a, b));
    std::fs::remove_dir_all(&root).ok();
}

// Catches (REN-2916 floor read, finding 1) a designer folder someone else could read: a session folder that isn't
// private to this user is refused before any token is read or written. Loop, and so the designer, is macOS only.
#[cfg(target_os = "macos")]
#[test]
fn a_designer_folder_others_can_enter_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let root = std::env::temp_dir().join(format!("impeccable-designer-perm-{}", std::process::id()));
    let (repo, home) = (root.join("repo"), root.join("home"));
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(home.join("designer")).unwrap();
    std::fs::set_permissions(home.join("designer"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    let out = bin().args(["designer", "next"]).current_dir(&repo).env("IMPECCABLE_HOME", &home).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("isn't a private folder of yours"), "{err}");
    std::fs::remove_dir_all(&root).ok();
}

// Catches (REN-2916 floor read, round 3, finding 1) an lsof failure read as "nothing listens": a listing that
// fails or complains refuses rather than passing with listeners missing.
#[test]
fn a_failing_listener_listing_refuses() {
    use std::os::unix::fs::PermissionsExt;
    let root = std::env::temp_dir().join(format!("impeccable-designer-lsof-{}", std::process::id()));
    let (repo, bin_dir) = (root.join("repo"), root.join("bin"));
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&bin_dir).unwrap();
    let fake = bin_dir.join("lsof");
    std::fs::write(&fake, "#!/bin/sh\necho 'lsof: WARNING: partial list' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    let path = format!("{}:/usr/bin:/bin:/usr/sbin", bin_dir.display());
    let out = bin().args(["designer", "check-origin", "http://127.0.0.1:1"]).current_dir(&repo).env("PATH", path).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{stdout}");
    assert!(stdout.contains("lsof couldn't list who serves the page"), "{stdout}");
    std::fs::remove_dir_all(&root).ok();
}

// Catches (REN-2916, 4.13.3-beta) a brief that names a command the person can't run: beta invitees start
// the designer with `npx impeccable@beta designer`, so every command it prints uses the launcher's spelling.
#[cfg(target_os = "macos")]
#[test]
fn the_brief_spells_commands_the_way_the_designer_was_launched() {
    // Short on purpose: a Unix socket path must fit in 104 bytes, and TMPDIR alone takes about half.
    let root = std::path::PathBuf::from(format!("/private/tmp/idb-{}", std::process::id()));
    let (repo, home) = (root.join("repo"), root.join("h"));
    std::fs::create_dir_all(&repo).unwrap();
    assert!(Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    let run = |verb: &[&str]| {
        bin()
            .arg("designer")
            .args(verb)
            .current_dir(&repo)
            .env("IMPECCABLE_HOME", &home)
            .env("IMPECCABLE_SELF", "npx impeccable@beta")
            .env("IMPECCABLE_LOOP_DESIGNER_SOCK", root.join("no-loop.sock"))
            .output()
            .unwrap()
    };
    let out = run(&[]);
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let _ = run(&["stop"]);
    assert_eq!(out.status.code(), Some(0), "{text}{}", String::from_utf8_lossy(&out.stderr));
    assert!(text.contains("run npx impeccable@beta designer next.") && text.contains("run npx impeccable@beta designer applied <txId>"), "{text}");
    assert!(!text.contains("run impeccable designer"), "{text}");
    std::fs::remove_dir_all(&root).ok();
}

// Catches (REN-2916, pristine-live's film) a version whose css Loop's preview would silently drop reaching Loop:
// `designer answer` refuses it, naming the version and the selector, before it talks to any designer.
#[test]
fn answer_refuses_a_version_with_css_not_rooted_at_v_root() {
    let dir = std::env::temp_dir().join(format!("impeccable-designer-root-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ok = r#"{"html":"<div class=\"card\">A</div>","css":".v-root { padding: 1rem }"}"#;
    let bad = r#"{"html":"<div class=\"card\">B</div>","css":"@media (min-width: 40em) { .v-root { gap: 1rem } .card h2 { margin: 0 } }"}"#;
    std::fs::write(dir.join("v.json"), format!("[{ok},{bad},{ok}]")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_impeccable"))
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &dir)
        .env("IMPECCABLE_HOME", dir.join(".impeccable"))
        .env("IMPECCABLE_CREDENTIAL_STORE", "file")
        .env("IMPECCABLE_NO_UPDATE_CHECK", "1")
        .env("IMPECCABLE_TELEMETRY", "off")
        .args(["designer", "answer", "d1", "v.json"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(err.contains("Version 2") && err.contains("`.card h2`") && err.contains(".v-root"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

// Catches (pristine-live, REN-2916): inside Codex's or agy's sandbox `ps` is denied, and the designer said only
// "Couldn't find the agent process", which gives the agent nothing to do. It now says to run again outside the
// sandbox, whether `CODEX_SANDBOX` names it or a denied `ps` shows it.
// The designer runs on macOS only; elsewhere it says so before any of this.
#[cfg(target_os = "macos")]
#[test]
fn in_a_sandbox_the_designer_says_to_run_outside_it() {
    let root = std::env::temp_dir().join(format!("impeccable-designer-sandbox-{}", std::process::id()));
    let (repo, fake_bin, home) = (root.join("repo"), root.join("bin"), root.join("home"));
    for d in [&repo, &fake_bin, &home] {
        std::fs::create_dir_all(d).unwrap();
    }
    assert!(Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    // A `ps` that is refused, as a sandbox refuses it.
    let ps = fake_bin.join("ps");
    std::fs::write(&ps, "#!/bin/sh\necho 'ps: Operation not permitted' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&ps, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    for codex in [false, true] {
        let mut c = bin();
        c.arg("designer").current_dir(&repo).env_clear()
            .env("HOME", &home).env("IMPECCABLE_HOME", home.join(".impeccable"))
            .env("IMPECCABLE_CREDENTIAL_STORE", "file").env("IMPECCABLE_NO_UPDATE_CHECK", "1")
            .env("PATH", format!("{}:/usr/bin:/bin", fake_bin.display()));
        if codex {
            c.env("CODEX_SANDBOX", "seatbelt");
        }
        let out = c.output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{err}");
        assert!(err.contains("Run this command again with permission to run outside the sandbox."), "{err}");
    }
    let _ = std::fs::remove_dir_all(root);
}
