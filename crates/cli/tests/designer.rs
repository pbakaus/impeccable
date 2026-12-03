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
