#![cfg(target_os = "macos")]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

struct TmpDir(PathBuf);

impl TmpDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "impeccable-seatbelt-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TmpDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sandbox_exec_available() -> bool {
    Path::new("/usr/bin/sandbox-exec").is_file()
}

fn clean_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.env_clear();
    for key in ["PATH", "HOME", "TMPDIR", "USER", "LANG"] {
        if let Ok(v) = std::env::var(key) {
            cmd.env(key, v);
        }
    }
    cmd.stdin(Stdio::null());
    cmd
}

#[test]
fn seatbelt_passes_no_sandbox_only_for_local_targets_never_remote_or_unsandboxed() {
    if !sandbox_exec_available() || impeccable_browser::discovery::in_macos_seatbelt() {
        return;
    }
    let tmp = TmpDir::new("argv-boundary");
    let page = tmp.0.join("index.html");
    std::fs::write(&page, "<!doctype html><html><body><h1>Hi</h1></body></html>\n").unwrap();

    // Fake browser executable that records its exact argv and exits immediately.
    let fake_browser = tmp.0.join("fake-chrome.sh");
    let args_log = tmp.0.join("argv.txt");
    std::fs::write(
        &fake_browser,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\nexit 1\n",
            args_log.display()
        ),
    )
    .unwrap();
    let mut perms = std::fs::metadata(&fake_browser).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&fake_browser, perms).unwrap();

    let bin = env!("CARGO_BIN_EXE_impeccable");
    let run_shot = |sandboxed: bool, target: &str| -> String {
        let _ = std::fs::remove_file(&args_log);
        let mut cmd = if sandboxed {
            let mut c = clean_command("/usr/bin/sandbox-exec");
            c.args(["-p", "(version 1)(allow default)", bin, "shot", target]);
            c
        } else {
            let mut c = clean_command(bin);
            c.args(["shot", target]);
            c
        };
        cmd.current_dir(&tmp.0)
            .env("IMPECCABLE_BROWSER", &fake_browser)
            .env("IMPECCABLE_HOME", tmp.0.join(".impeccable"));
        let _ = cmd.output().unwrap();
        std::fs::read_to_string(&args_log).unwrap_or_default()
    };

    // 1. Outside Seatbelt: local file MUST NOT pass --no-sandbox.
    let unsandboxed_local = run_shot(false, "index.html");
    assert!(
        !unsandboxed_local.lines().any(|l| l == "--no-sandbox"),
        "unsandboxed host must not pass --no-sandbox:\n{unsandboxed_local}"
    );

    // 2. Inside Seatbelt + local file: MUST pass --no-sandbox.
    let sandboxed_file = run_shot(true, "index.html");
    assert!(
        sandboxed_file.lines().any(|l| l == "--no-sandbox"),
        "Seatbelt + file:// must pass --no-sandbox:\n{sandboxed_file}"
    );

    // 3. Inside Seatbelt + loopback HTTP: MUST pass --no-sandbox.
    let sandboxed_loopback = run_shot(true, "http://127.0.0.1:19999/");
    assert!(
        sandboxed_loopback.lines().any(|l| l == "--no-sandbox"),
        "Seatbelt + loopback must pass --no-sandbox:\n{sandboxed_loopback}"
    );

    // 4. Inside Seatbelt + remote URL: MUST NOT pass --no-sandbox.
    let sandboxed_remote = run_shot(true, "https://example.com/");
    assert!(
        !sandboxed_remote.lines().any(|l| l == "--no-sandbox"),
        "Seatbelt + remote URL must never pass --no-sandbox:\n{sandboxed_remote}"
    );
}

#[test]
fn shot_measure_and_local_detect_succeed_inside_macos_seatbelt_without_env_overrides() {
    if !sandbox_exec_available() {
        return;
    }
    let real_home = std::env::var("HOME").unwrap_or_default();
    let pw_cache = std::env::var("PLAYWRIGHT_BROWSERS_PATH")
        .ok()
        .filter(|v| !v.is_empty() && v != "0")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(&real_home).join("Library/Caches/ms-playwright"));
    let has_pw_shell = std::fs::read_dir(&pw_cache).ok().is_some_and(|entries| {
        entries.flatten().any(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with("chromium_headless_shell-")
                && (e
                    .path()
                    .join("chrome-headless-shell-mac-arm64/chrome-headless-shell")
                    .is_file()
                    || e
                        .path()
                        .join("chrome-headless-shell-mac-x64/chrome-headless-shell")
                        .is_file())
        })
    });
    if !has_pw_shell {
        return;
    }

    let tmp = TmpDir::new("e2e");
    let ws = tmp.0.join("ws");
    let fake_home = tmp.0.join("home");
    let run_tmp = tmp.0.join("tmp");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::create_dir_all(&fake_home).unwrap();
    std::fs::create_dir_all(&run_tmp).unwrap();
    let html = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Seatbelt Test</title>
<style>body{margin:0;padding:32px;font:16px/1.5 sans-serif;background:#fff;color:#111}h1{margin:0 0 12px}</style>
</head><body><main><h1>Seatbelt Capture</h1><p>Rendered inside sandbox-exec.</p></main></body></html>
"#;
    std::fs::write(ws.join("index.html"), html).unwrap();

    // Realistic restrictive Seatbelt profile (similar to coding-agent sandboxes).
    let profile = tmp.0.join("seatbelt.sb");
    std::fs::write(
        &profile,
        format!(
            "(version 1)\n(allow default)\n(deny file-write* (subpath \"/Users\"))\n(allow file-write* (subpath \"{}\") (subpath \"{}\") (subpath \"{}\"))\n",
            tmp.0.canonicalize().unwrap().display(),
            std::env::temp_dir().canonicalize().unwrap().display(),
            "/private/var/folders"
        ),
    )
    .unwrap();

    let bin = env!("CARGO_BIN_EXE_impeccable");
    let run_in_seatbelt = |args: &[&str]| {
        let mut cmd = clean_command("/usr/bin/sandbox-exec");
        cmd.arg("-f")
            .arg(&profile)
            .arg(bin)
            .args(args)
            .current_dir(&ws)
            .env("HOME", &fake_home)
            .env("TMPDIR", &run_tmp)
            .env("IMPECCABLE_HOME", fake_home.join(".impeccable"))
            .env("PLAYWRIGHT_BROWSERS_PATH", &pw_cache);
        cmd.output().unwrap()
    };

    // 1. `impeccable shot` works inside Seatbelt with zero IMPECCABLE_BROWSER / NO_SANDBOX env vars.
    let shot = run_in_seatbelt(&["shot", "index.html", "--viewport", "1440x900"]);
    assert!(
        shot.status.success(),
        "shot failed in Seatbelt:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&shot.stdout),
        String::from_utf8_lossy(&shot.stderr)
    );
    let shot_png = ws.join(".impeccable/shots/1440x900.png");
    assert!(
        shot_png.is_file() && std::fs::metadata(&shot_png).unwrap().len() > 100,
        "expected non-empty screenshot at {}",
        shot_png.display()
    );

    // 2. `impeccable measure align --json` works inside Seatbelt.
    let align = run_in_seatbelt(&["measure", "align", "--json", "index.html"]);
    assert!(
        align.status.success(),
        "measure align failed in Seatbelt:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&align.stdout),
        String::from_utf8_lossy(&align.stderr)
    );
    let parsed: serde_json::Value =
        serde_json::from_slice(&align.stdout).expect("measure align JSON");
    assert_eq!(parsed["instrument"], "align");

    // 3. `impeccable detect` against a local loopback server works inside Seatbelt.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let body = html.to_string();
    let server = std::thread::spawn(move || {
        for _ in 0..16 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });
    let detect = run_in_seatbelt(&["detect", "--json", &format!("http://{addr}/")]);
    assert!(
        matches!(detect.status.code(), Some(0 | 2)),
        "detect loopback failed in Seatbelt:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&detect.stdout),
        String::from_utf8_lossy(&detect.stderr)
    );
    let det_json: serde_json::Value =
        serde_json::from_slice(&detect.stdout).expect("detect --json output");
    assert!(det_json.is_array(), "{det_json}");

    // 4. Multi-URL `impeccable detect` against two local loopback URLs uses the shared browser
    //    handle and succeeds inside Seatbelt instead of failing eagerly in `ensure_launched`.
    let detect_multi = run_in_seatbelt(&[
        "detect",
        "--json",
        &format!("http://{addr}/a"),
        &format!("http://{addr}/b"),
    ]);
    assert!(
        matches!(detect_multi.status.code(), Some(0 | 2)),
        "multi-URL detect loopback failed in Seatbelt:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&detect_multi.stdout),
        String::from_utf8_lossy(&detect_multi.stderr)
    );
    let multi_json: serde_json::Value =
        serde_json::from_slice(&detect_multi.stdout).expect("multi-URL detect --json output");
    assert!(multi_json.is_array(), "{multi_json}");
    drop(server);
}
