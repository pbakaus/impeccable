use super::*;

#[test]
fn connect_answer_requires_input_but_defaults_enter_to_yes() {
    assert!(!connect_answer(0, ""), "EOF is not an answer");
    assert!(connect_answer(1, "\n"), "Enter accepts the default");
    assert!(connect_answer(2, "y\n"));
    assert!(!connect_answer(2, "n\n"));
}

#[test]
fn platform_refuses_non_macos() {
    assert_eq!(
        check_platform("linux").unwrap_err(),
        "Impeccable Loop is only available on macOS."
    );
    assert!(check_platform("macos").is_ok());
    // Arguments are read before the platform check: usage is the same everywhere, and only real work is macOS-only.
    // A scratch home whose cached sign-in offer says closed (as production before launch): no network, no real home.
    let (io, home) = offer_io("closed", false);
    assert!(run_inner(&["bogus".into()], &io, "", "linux")
        .unwrap_err()
        .starts_with("Usage: impeccable loop"));
    assert!(run_inner(&["--help".into()], &io, "", "linux")
        .unwrap()
        .starts_with("Usage: impeccable loop"));
    // Catches (captain-4, REN-2886) a person off macOS before launch told only "macOS only": the command is always
    // named, and nothing about an account or the Loop page while sign-in is closed.
    let closed = run_inner(&["install".into()], &io, "", "linux").unwrap_err();
    assert_eq!(
        closed,
        "Impeccable Loop is only available on macOS.\nYour agents can still use Impeccable's tools here: `npx impeccable loop connect --mcp-only`."
    );
    for word in ["Loop page", "sign", "account", "app.impeccable"] {
        assert!(!closed.to_lowercase().contains(&word.to_lowercase()), "{word}: {closed}");
    }
    let _ = fs::remove_dir_all(home);
}

/// An Io on a scratch IMPECCABLE_HOME whose cached sign-in offer is `offered`, current for the day.
fn offer_io(tag: &str, offered: bool) -> (Io, PathBuf) {
    let home = std::env::temp_dir().join(format!("impeccable-loop-offer-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    let env: std::collections::HashMap<String, String> = [("IMPECCABLE_HOME".to_string(), home.display().to_string())].into();
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    fs::create_dir_all(account.dir()).unwrap();
    fs::write(account.dir().join("sign-in-open"), format!("{} 9999999999\n", u8::from(offered))).unwrap();
    let (io, _captured) = Io::captured("", home.clone(), env);
    (io, home)
}

// Catches (REN-2886) a person off macOS told only "macOS only", with no word that their agents can still use
// Impeccable, and that line shown before sign-in opens.
#[test]
fn off_macos_points_at_the_mcp_server_only_while_sign_in_is_offered() {
    let (io, home) = offer_io("open", true);
    // Production's account: the Loop page's address comes from its app.
    assert_eq!(
        run_inner(&["install".into()], &io, "", "windows").unwrap_err(),
        "Impeccable Loop is only available on macOS.\nYour agents can still ask you questions here, and you answer them on your Loop page (https://app.impeccable.style/app/-/loop): `npx impeccable loop connect --mcp-only`."
    );
    // Catches (REN-2886, #1832 review) `loop connect` and `loop status` off macOS stopping at "only available on
    // macOS" with no way on, through the same entry point people run (`run` handles connect before `run_inner`).
    for verb in [vec!["connect"], vec!["connect", "--agent", "codex"], vec!["status"]] {
        let args: Vec<String> = verb.iter().map(|s| s.to_string()).collect();
        let (mut io, captured) = Io::captured("", home.clone(), io.env.clone());
        assert_eq!(run_on(&args, &mut io, "linux"), 1, "{verb:?}");
        drop(io);
        let err = String::from_utf8_lossy(&captured.stderr.borrow()).into_owned();
        assert!(err.contains("loop connect --mcp-only"), "{verb:?}: {err}");
    }
    // Catches (#1850 review) the --json forms keeping the bare "only available on macOS" while the text forms
    // name the way on: the same error, in `error`.
    let json_error = |io: &Io, cwd: &PathBuf, verb: &[&str]| {
        let args: Vec<String> = verb.iter().map(|s| s.to_string()).collect();
        let (mut io, captured) = Io::captured("", cwd.clone(), io.env.clone());
        assert_eq!(run_on(&args, &mut io, "linux"), 1, "{verb:?}");
        drop(io);
        let out: serde_json::Value = serde_json::from_slice(&captured.stdout.borrow()).unwrap();
        assert_eq!(out["ok"], false, "{verb:?}");
        out["error"].as_str().unwrap().to_string()
    };
    for verb in [vec!["connect", "--json"], vec!["connect", "--agent", "codex", "--json"], vec!["connect", "--upgrade", "--json"], vec!["connect", "--check", "--json"], vec!["status", "--json"]] {
        assert!(json_error(&io, &home, &verb).contains("loop connect --mcp-only"), "{verb:?}");
    }
    // `loop connect --upgrade|--check --json` carries the plain CLI release `cliVersion` when
    // set by the npm shim (never the engine crate version) and `null` on a bare binary.
    for flag in ["--upgrade", "--check"] {
        let mut env = io.env.clone();
        env.insert("IMPECCABLE_CLI_VERSION".into(), "4.13.7".into());
        let (mut up_io, up_cap) = Io::captured("", home.clone(), env);
        assert_eq!(run_on(&["connect".into(), flag.into(), "--json".into()], &mut up_io, "linux"), 1);
        drop(up_io);
        let up_out: serde_json::Value = serde_json::from_slice(&up_cap.stdout.borrow()).unwrap();
        assert_eq!(up_out["ok"], false);
        assert_eq!(up_out["cliVersion"], "4.13.7");

        let (mut bare_io, bare_cap) = Io::captured("", home.clone(), io.env.clone());
        assert_eq!(run_on(&["connect".into(), flag.into(), "--json".into()], &mut bare_io, "linux"), 1);
        drop(bare_io);
        let bare_out: serde_json::Value = serde_json::from_slice(&bare_cap.stdout.borrow()).unwrap();
        assert_eq!(bare_out["ok"], false);
        assert!(bare_out["cliVersion"].is_null(), "{bare_out}");
    }
    let _ = fs::remove_dir_all(&home);
    // Before sign-in opens, the --json form names the command too, and nothing about the account.
    let (closed, closed_home) = offer_io("closed-json", false);
    assert_eq!(
        json_error(&closed, &closed_home, &["connect", "--json"]),
        "Impeccable Loop is only available on macOS.\nYour agents can still use Impeccable's tools here: `npx impeccable loop connect --mcp-only`."
    );
    let _ = fs::remove_dir_all(&closed_home);
}

#[test]
fn pins_are_strict_and_sort_semantically() {
    let pins = parse_pins(&format!(
        "{}  impeccable-loop-1.9.0.zip\n{}  impeccable-loop-1.10.0.zip\n",
        "a".repeat(64),
        "b".repeat(64)
    ))
    .unwrap();
    assert_eq!(pins.last_key_value().unwrap().0.to_string(), "1.10.0");
    assert!(parse_pins("broken").is_err());
    assert!(parse_pins(include_str!("../../loop-checksums.txt")).is_ok());
}

#[test]
fn urls_and_missing_pins_fail_closed() {
    for url in [
        "http://example.com",
        "http://localhost.evil.test",
        "file:///tmp/loop.zip",
        "https://user@example.com",
        "http://127.0.0.2",
    ] {
        assert!(secure_url(url, true).is_err(), "{url}");
    }
    for url in [
        "https://github.com/pbakaus/impeccable/releases/download",
        "http://127.0.0.1:1234",
        "http://localhost:1234",
    ] {
        assert!(secure_url(url, false).is_ok(), "{url}");
    }
    // A configured base never carries a query; a redirect target may (GitHub's signed asset URLs), still HTTPS-only.
    let signed = "https://objects.githubusercontent.com/x/loop.zip?sp=r&sig=abc";
    assert!(secure_url(signed, false).is_err());
    assert!(secure_url(signed, true).is_ok());
    assert!(secure_url("http://example.com/loop.zip?sig=abc", true).is_err());
    let home = Stage::new(&std::env::temp_dir()).unwrap();
    let mut io = Io::stdio();
    let home_str = home.0.to_string_lossy().into_owned();
    io.env.insert("HOME".into(), home_str.clone());
    io.env.insert("USERPROFILE".into(), home_str);
    assert!(run_inner(&["install".into()], &io, "# no pins", "macos")
        .unwrap_err()
        .contains("No Loop release is pinned"));
    assert!(run_inner(
        &["install".into(), "--version".into(), "8.0.0".into()],
        &io,
        "",
        "macos"
    )
    .unwrap_err()
    .contains("No checksum pinned"));
}

#[test]
fn failed_swap_restores_old_app() {
    let home = Stage::new(&std::env::temp_dir()).unwrap();
    let app = home.0.join(APP);
    fs::create_dir(&app).unwrap();
    fs::write(app.join("old"), "old").unwrap();
    let backup = home.0.join("backup");
    assert!(swap(&home.0.join("missing"), &app, &backup, true).is_err());
    assert_eq!(fs::read_to_string(app.join("old")).unwrap(), "old");
    assert!(!backup.exists());
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    fn fixture(version: &str, root: &Path) -> Vec<u8> {
        let app = root.join(APP);
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::copy("/bin/sleep", app.join("Contents/MacOS/Impeccable Loop")).unwrap();
        fs::copy("/bin/echo", app.join("Contents/MacOS/loop-hook")).unwrap();
        fs::write(app.join("Contents/Info.plist"), format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>Impeccable Loop</string><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"#)).unwrap();
        // The Info.plist invalidates the copied binary's Apple signature, so macOS kills the
        // launched bundle and shows a "damaged" dialog. Re-sign it ad hoc.
        assert!(Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-"])
            .arg(&app)
            .status()
            .unwrap()
            .success());
        assert!(Command::new("/usr/bin/codesign")
            .arg("--verify")
            .arg(&app)
            .status()
            .unwrap()
            .success());
        let zip = root.join("fixture.zip");
        assert!(Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(&app)
            .arg(&zip)
            .status()
            .unwrap()
            .success());
        fs::read(zip).unwrap()
    }

    fn serve(bytes: Vec<u8>, version: &str) -> (String, thread::JoinHandle<()>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let expected = format!("GET /loop-v{version}/impeccable-loop-{version}.zip HTTP/1.1");
        let task = thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut request = Vec::new();
            let mut byte = [0];
            while !request.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            assert!(String::from_utf8_lossy(&request).starts_with(&expected));
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len()
            )
            .unwrap();
            stream.write_all(&bytes).unwrap();
        });
        (base, task)
    }

    /// Answers the release path with a 302 to a signed, query-carrying URL (as GitHub does), then serves the zip there.
    fn serve_signed(bytes: Vec<u8>, version: &str) -> (String, thread::JoinHandle<()>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let expected = format!("GET /loop-v{version}/impeccable-loop-{version}.zip HTTP/1.1");
        let task = thread::spawn(move || {
            for step in 0..2 {
                let (mut stream, _) = server.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                let mut request = Vec::new();
                let mut byte = [0];
                while !request.ends_with(b"\r\n\r\n") {
                    stream.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                let request = String::from_utf8_lossy(&request).into_owned();
                if step == 0 {
                    assert!(request.starts_with(&expected));
                    write!(stream, "HTTP/1.1 302 Found\r\nLocation: /signed/loop.zip?sp=r&sig=abc\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                } else {
                    assert!(request.starts_with("GET /signed/loop.zip?sp=r&sig=abc HTTP/1.1"));
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        bytes.len()
                    )
                    .unwrap();
                    stream.write_all(&bytes).unwrap();
                }
            }
        });
        (base, task)
    }

    #[test]
    fn follows_a_signed_redirect_and_sweeps_stale_stages() {
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let apps = home.0.join("Applications");
        // A crashed run's stage is swept under the lock.
        fs::create_dir_all(apps.join(".impeccable-loop-1-2-3/unpacked")).unwrap();
        let bytes = fixture("1.0.0", &source.0);
        let pins = pin("1.0.0", &bytes);
        let (base, server) = serve_signed(bytes, "1.0.0");
        assert!(
            run_inner(&args("install"), &io(&home.0, &base), &pins, "macos")
                .unwrap()
                .contains("Installed Loop 1.0.0")
        );
        server.join().unwrap();
        clean(&apps);
    }

    fn io(home: &Path, base: &str) -> Io {
        let mut io = Io::stdio();
        io.env
            .insert("HOME".into(), home.to_string_lossy().into_owned());
        io.env
            .insert("IMPECCABLE_DOWNLOAD_BASE".into(), base.into());
        io
    }
    fn pin(version: &str, bytes: &[u8]) -> String {
        format!(
            "{:x}  impeccable-loop-{version}.zip\n",
            Sha256::digest(bytes)
        )
    }
    fn args(verb: &str) -> Vec<String> {
        vec![verb.into(), "--no-open".into()]
    }
    fn clean(apps: &Path) {
        let mut names: Vec<_> = fs::read_dir(apps)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, vec![APP]);
    }

    #[test]
    fn install_update_and_current_with_no_open() {
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let bytes = fixture("1.0.0", &source.0);
        let pins = pin("1.0.0", &bytes);
        let (base, server) = serve(bytes, "1.0.0");
        let mut io = io(&home.0, &base);
        assert!(run_inner(&args("install"), &io, &pins, "macos")
            .unwrap()
            .contains("Installed Loop 1.0.0"));
        server.join().unwrap();
        let apps = home.0.join("Applications");
        assert_eq!(
            plist(&apps.join(APP), "CFBundleShortVersionString").unwrap(),
            "1.0.0"
        );
        assert!(run_inner(&args("install"), &io, &pins, "macos")
            .unwrap()
            .contains("already installed"));
        // Catches (#1466 review): install opening Loop while an update holds the lock,
        // restarting the app the update is quitting or replacing.
        {
            let _held = install_lock(&apps).unwrap();
            assert_eq!(
                run_inner(&args("install"), &io, &pins, "macos").unwrap_err(),
                "Another Loop install or update is in progress."
            );
        }
        assert!(run_inner(&args("update"), &io, &pins, "macos")
            .unwrap()
            .contains("already current"));
        fs::write(apps.join(APP).join("obsolete"), "old").unwrap();
        let bytes = fixture("1.1.0", &source.0);
        let pins = format!("{pins}{}", pin("1.1.0", &bytes));
        let (base, server) = serve(bytes, "1.1.0");
        io.env.insert("IMPECCABLE_DOWNLOAD_BASE".into(), base);
        assert!(run_inner(&args("update"), &io, &pins, "macos")
            .unwrap()
            .contains("Updated Loop 1.1.0"));
        server.join().unwrap();
        assert!(!apps.join(APP).join("obsolete").exists());
        // An engine that pins only an older release never downgrades the installed Loop.
        let older = pins.lines().next().unwrap().to_string();
        assert!(run_inner(&args("update"), &io, &older, "macos")
            .unwrap()
            .contains("newer than the newest pinned release"));
        assert_eq!(
            plist(&apps.join(APP), "CFBundleShortVersionString").unwrap(),
            "1.1.0"
        );
        clean(&apps);
    }

    fn quarantine(path: &Path) {
        assert!(Command::new("/usr/bin/xattr")
            .args(["-w", "com.apple.quarantine", "0081;00000000;;"])
            .arg(path)
            .status()
            .unwrap()
            .success());
    }

    #[test]
    fn a_blocked_loop_is_reinstalled_and_one_still_blocked_says_so() {
        // Catches (REN-1865): update calling a quarantined Loop "already current", which
        // left macOS's "damaged" dialog in every agent session, and an update that put back
        // a still-quarantined copy saying "Updated".
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let bytes = fixture("1.0.0", &source.0);
        let pins = pin("1.0.0", &bytes);
        let (base, server) = serve(bytes.clone(), "1.0.0");
        let mut io = io(&home.0, &base);
        run_inner(&args("install"), &io, &pins, "macos").unwrap();
        server.join().unwrap();
        let helper = home
            .0
            .join("Applications")
            .join(APP)
            .join("Contents/MacOS/loop-hook");
        quarantine(&helper);
        let (base, server) = serve(bytes, "1.0.0");
        io.env.insert("IMPECCABLE_DOWNLOAD_BASE".into(), base);
        let result = run_inner(&args("update"), &io, &pins, "macos");
        // Checked before the join: an update that never downloads would leave it waiting.
        assert!(
            result
                .as_deref()
                .is_ok_and(|r| !r.contains("already current")),
            "{result:?}"
        );
        server.join().unwrap();
        assert!(!crate::loop_connect::blocked(&helper));
        // The release itself carries the flag: the update says Loop is still blocked.
        quarantine(&helper);
        quarantine(&source.0.join(APP).join("Contents/MacOS/loop-hook"));
        let zip = source.0.join("quarantined.zip");
        assert!(Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(source.0.join(APP))
            .arg(&zip)
            .status()
            .unwrap()
            .success());
        let bytes = fs::read(&zip).unwrap();
        let pins = pin("1.0.0", &bytes);
        let (base, server) = serve(bytes, "1.0.0");
        io.env.insert("IMPECCABLE_DOWNLOAD_BASE".into(), base);
        let result = run_inner(&args("update"), &io, &pins, "macos");
        server.join().unwrap();
        assert!(result.is_err(), "{result:?}");
        assert!(crate::loop_connect::blocked(&helper));
        clean(&home.0.join("Applications"));
    }

    #[test]
    fn install_reinstalls_a_blocked_loop_and_keeps_an_unblocked_one() {
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let bytes = fixture("1.0.0", &source.0);
        let pins = pin("1.0.0", &bytes);
        let (base, server) = serve(bytes.clone(), "1.0.0");
        let mut io = io(&home.0, &base);
        run_inner(&args("install"), &io, &pins, "macos").unwrap();
        server.join().unwrap();

        // An unblocked bundle is left alone and reported as already installed (no download).
        let unblocked = run_inner(&args("install"), &io, &pins, "macos").unwrap();
        assert!(unblocked.contains("already installed"), "{unblocked}");

        // A quarantined bundle in ~/Applications (e.g. browser download) is replaced cleanly by `install`.
        let helper = home
            .0
            .join("Applications")
            .join(APP)
            .join("Contents/MacOS/loop-hook");
        quarantine(&helper);
        let (base, server) = serve(bytes.clone(), "1.0.0");
        io.env.insert("IMPECCABLE_DOWNLOAD_BASE".into(), base);
        let reinstalled = run_inner(&args("install"), &io, &pins, "macos");
        assert!(
            reinstalled
                .as_deref()
                .is_ok_and(|r| r.contains("Reinstalled Loop 1.0.0")),
            "{reinstalled:?}"
        );
        server.join().unwrap();
        assert!(!crate::loop_connect::blocked(&helper));
        clean(&home.0.join("Applications"));

        // A quarantined bundle in /Applications is replaced in place rather than duplicated into ~/Applications.
        let sys_apps = home.0.join("system-applications");
        fs::create_dir(&sys_apps).unwrap();
        fs::rename(home.0.join("Applications").join(APP), sys_apps.join(APP)).unwrap();
        let sys_helper = sys_apps.join(APP).join("Contents/MacOS/loop-hook");
        quarantine(&sys_helper);
        let (base, server) = serve(bytes, "1.0.0");
        io.env.insert("IMPECCABLE_DOWNLOAD_BASE".into(), base);
        io.env.insert(
            "IMPECCABLE_TEST_SYSTEM_APPS".into(),
            sys_apps.to_string_lossy().into_owned(),
        );
        let sys_reinstalled = run_inner(&args("install"), &io, &pins, "macos");
        assert!(
            sys_reinstalled
                .as_deref()
                .is_ok_and(|r| r.contains("Reinstalled Loop 1.0.0")),
            "{sys_reinstalled:?}"
        );
        server.join().unwrap();
        assert!(!crate::loop_connect::blocked(&sys_helper));
        assert!(
            !home.0.join("Applications").join(APP).exists(),
            "must replace in /Applications rather than duplicating into ~/Applications"
        );
        clean(&sys_apps);
    }

    #[test]
    fn wrong_digest_leaves_no_app_or_staging() {
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let (base, server) = serve(b"not even a zip".to_vec(), "1.0.0");
        let pins = format!("{}  impeccable-loop-1.0.0.zip", "0".repeat(64));
        assert!(
            run_inner(&args("install"), &io(&home.0, &base), &pins, "macos")
                .unwrap_err()
                .contains("checksum mismatch")
        );
        server.join().unwrap();
        let names: Vec<_> = fs::read_dir(home.0.join("Applications"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert!(names.is_empty());
    }

    /// Start the installed bundle's executable (the fixture's is /bin/sleep) and wait until the
    /// process listing the installer reads shows it.
    fn run_bundle(apps: &Path) -> std::process::Child {
        let process = Command::new(apps.join(APP).join("Contents/MacOS/Impeccable Loop"))
            .arg("60")
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while running_pids(&apps.join(APP)).unwrap().is_empty() && std::time::Instant::now() < deadline {
            thread::yield_now();
        }
        process
    }

    #[test]
    fn update_quits_a_running_loop_then_swaps() {
        // Catches (Loop journey, 10 Nov): Loop's menu line copies 'impeccable loop update', which always
        // failed the first time because the person ran it while Loop was open.
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let old = fixture("1.0.0", &source.0);
        let apps = home.0.join("Applications");
        fs::create_dir(&apps).unwrap();
        fs::rename(source.0.join(APP), apps.join(APP)).unwrap();
        let mut process = run_bundle(&apps);
        let bytes = fixture("1.1.0", &source.0);
        let pins = format!("{}{}", pin("1.0.0", &old), pin("1.1.0", &bytes));
        let (base, server) = serve(bytes, "1.1.0");
        let result = run_inner(&args("update"), &io(&home.0, &base), &pins, "macos");
        server.join().unwrap();
        let status = process.wait().unwrap();
        assert!(result.as_deref().unwrap_or_default().contains("Updated Loop 1.1.0"), "{result:?}");
        assert!(!status.success(), "the running Loop was asked to quit");
        assert_eq!(plist(&apps.join(APP), "CFBundleShortVersionString").unwrap(), "1.1.0");
        clean(&apps);
    }

    #[test]
    fn a_loop_that_does_not_quit_keeps_the_refusal_and_the_old_app() {
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        fixture("1.0.0", &source.0);
        let apps = home.0.join("Applications");
        fs::create_dir(&apps).unwrap();
        fs::rename(source.0.join(APP), apps.join(APP)).unwrap();
        let mut process = run_bundle(&apps);
        // Signal 0 delivers nothing: a stand-in for a Loop that doesn't quit when asked.
        let error = quit_running_with(&apps.join(APP), Duration::from_millis(300), 0).unwrap_err();
        assert!(process.try_wait().unwrap().is_none(), "the Loop that didn't quit is left running");
        process.kill().unwrap();
        process.wait().unwrap();
        assert_eq!(error, "Impeccable Loop didn't quit. Quit it yourself, then run npx impeccable loop update again.");
        assert_eq!(plist(&apps.join(APP), "CFBundleShortVersionString").unwrap(), "1.0.0");
    }

    #[test]
    fn quitting_touches_only_this_bundle() {
        // Another process (not this bundle's executable) is never signalled.
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        fixture("1.0.0", &source.0);
        let apps = home.0.join("Applications");
        fs::create_dir(&apps).unwrap();
        fs::rename(source.0.join(APP), apps.join(APP)).unwrap();
        let mut other = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        assert!(quit_running(&apps.join(APP), Duration::from_millis(300)).is_ok());
        assert!(other.try_wait().unwrap().is_none(), "an unrelated sleep kept running");
        other.kill().unwrap();
        other.wait().unwrap();
    }

    #[test]
    fn crash_backup_recovers() {
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let bytes = fixture("1.0.0", &source.0);
        let apps = home.0.join("Applications");
        fs::create_dir(&apps).unwrap();
        fs::rename(source.0.join(APP), apps.join(".impeccable-loop-previous.app")).unwrap();
        let result = run_inner(
            &args("update"),
            &io(&home.0, "http://127.0.0.1:1"),
            &pin("1.0.0", &bytes),
            "macos",
        )
        .unwrap();
        assert!(result.contains("already current"));
        clean(&apps);
    }
}

#[test]
fn after_install_never_connects_unasked_when_no_person_is_there() {
    // Catches: an agent or script running `loop install` having its agents' config
    // rewritten without being asked. Only --connect or a person's yes connects.
    let home = std::env::temp_dir().join(format!("impeccable-loop-after-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    fs::create_dir_all(&home).unwrap();
    let env = std::collections::HashMap::from([(
        "HOME".to_string(),
        home.to_string_lossy().into_owned(),
    )]);
    let (mut io, cap) = Io::captured("", home.clone(), env);
    assert_eq!(after_install(&mut io, false, crate::loop_connect::Taste::Ask), 0);
    assert_eq!(
        String::from_utf8_lossy(&cap.stdout.borrow()),
        "Next: npx impeccable loop connect, so your agents bring their questions to Loop.\n"
    );
    assert!(!home.join(".claude").exists() && !home.join(".codex").exists());
    // --connect tries at once, and a failure names how to finish (no Loop app in this home).
    assert_eq!(after_install(&mut io, true, crate::loop_connect::Taste::Ask), 1);
    let err = String::from_utf8_lossy(&cap.stderr.borrow()).into_owned();
    assert!(err.ends_with("Loop is installed. Run npx impeccable loop connect again once that is sorted.\n"), "{err}");
}

#[cfg(target_os = "macos")]
#[test]
fn after_login_skips_loop_offer_in_own_impeccable_home() {
    // Catches: a sign-in in a scratch IMPECCABLE_HOME offering to connect this machine's
    // real agents to Loop using the scratch home's binary.
    let home = std::env::temp_dir().join(format!("impeccable-loop-own-home-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    let macos = home.join("Applications/Impeccable Loop.app/Contents/MacOS");
    let bin = home.join("bin");
    fs::create_dir_all(&macos).unwrap();
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::write(macos.join("loop-hook"), "#!/bin/sh\nexit 0\n").unwrap();
    let claude = bin.join("claude");
    fs::write(&claude, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&claude, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();

    let env = std::collections::HashMap::from([
        ("HOME".to_string(), home.to_string_lossy().into_owned()),
        ("IMPECCABLE_HOME".to_string(), home.join(".impeccable-scratch").to_string_lossy().into_owned()),
        ("PATH".to_string(), format!("{}:/usr/bin:/bin", bin.display())),
        ("IMPECCABLE_ANTIGRAVITY_BIN".to_string(), home.join("no-antigravity").display().to_string()),
    ]);

    // Isolated IMPECCABLE_HOME: returns before inspecting or offering Loop connect.
    let (mut io, cap) = Io::captured("", home.clone(), env);
    after_login(&mut io);
    assert_eq!(String::from_utf8_lossy(&cap.stderr.borrow()), "");
    assert!(!home.join(".claude.json").exists());
    let _ = fs::remove_dir_all(&home);
}

#[cfg(target_os = "macos")]
#[test]
fn installed_app_accepts_system_applications_and_prefers_newer_bundle() {
    let root = std::env::temp_dir().join(format!("impeccable-loop-sysapps-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let home = root.join("home");
    let sys_apps = root.join("system-applications");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&sys_apps).unwrap();

    let make_app = |apps: &Path, version: &str, with_hook: bool| {
        let app = apps.join(APP);
        let macos = app.join("Contents/MacOS");
        fs::create_dir_all(&macos).unwrap();
        if with_hook {
            fs::write(macos.join("loop-hook"), "#!/bin/sh\nexit 0\n").unwrap();
        }
        fs::write(
            app.join("Contents/Info.plist"),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>\n"
            ),
        )
        .unwrap();
        app
    };

    let env = std::collections::HashMap::from([
        ("HOME".to_string(), home.display().to_string()),
        ("IMPECCABLE_TEST_SYSTEM_APPS".to_string(), sys_apps.display().to_string()),
    ]);
    let (io, _) = Io::captured("", home.clone(), env.clone());
    assert_eq!(installed_app(&io), None);

    // Loop installed only in /Applications: detected by installed_app and respected by `loop install`.
    let sys_app = make_app(&sys_apps, "0.3.0", true);
    assert_eq!(installed_app(&io), Some(sys_app.clone()));
    let said = run_inner(&["install".into(), "--no-open".into()], &io, "", "macos").unwrap();
    assert!(said.contains("Loop is already installed"), "{said}");
    assert!(!home.join("Applications").join(APP).exists(), "must not duplicate into ~/Applications");

    // When both ~/Applications and /Applications hold Loop, prefer the newer version.
    let user_app = make_app(&home.join("Applications"), "0.2.9", true);
    assert_eq!(installed_app(&io), Some(sys_app.clone()));

    // Equal versions tie-break to ~/Applications.
    make_app(&home.join("Applications"), "0.3.0", true);
    assert_eq!(installed_app(&io), Some(user_app.clone()));

    // A newer copy in ~/Applications wins over /Applications.
    make_app(&home.join("Applications"), "0.3.1", true);
    assert_eq!(installed_app(&io), Some(user_app));

    // Crashed swap in /Applications (only .impeccable-loop-previous.app present):
    // while another macOS account holds the shared /Applications lock, a second account must fail
    // with "in progress" without touching the backup or duplicating into its own ~/Applications.
    fs::remove_dir_all(home.join("Applications").join(APP)).unwrap();
    fs::rename(&sys_app, sys_apps.join(".impeccable-loop-previous.app")).unwrap();
    {
        let _other_user_lock = install_lock(&sys_apps).unwrap();
        let other_home = root.join("other-home");
        fs::create_dir_all(&other_home).unwrap();
        let other_env = std::collections::HashMap::from([
            ("HOME".to_string(), other_home.display().to_string()),
            ("IMPECCABLE_TEST_SYSTEM_APPS".to_string(), sys_apps.display().to_string()),
        ]);
        let (other_io, _) = Io::captured("", other_home.clone(), other_env);
        let err = run_inner(&["install".into(), "--no-open".into()], &other_io, "", "macos").unwrap_err();
        assert!(err.contains("in progress"), "{err}");
        assert!(sys_apps.join(".impeccable-loop-previous.app").exists(), "must not touch backup while shared lock is held");
        assert!(!other_home.join("Applications").join(APP).exists(), "must not duplicate while shared lock is held");
    }
    // Once the shared lock is released, `loop install` recovers the backup instead of duplicating.
    let recovered = run_inner(&["install".into(), "--no-open".into()], &io, "", "macos").unwrap();
    assert!(recovered.contains("Loop is already installed"), "{recovered}");
    assert!(sys_app.exists(), "should recover /Applications backup");
    assert!(!home.join("Applications").join(APP).exists(), "must not duplicate into ~/Applications after backup recovery");

    // Symlinked ~/Applications -> /Applications must not double-lock the same directory.
    let linked_home = root.join("linked-home");
    fs::create_dir_all(&linked_home).unwrap();
    std::os::unix::fs::symlink(&sys_apps, linked_home.join("Applications")).unwrap();
    let linked_env = std::collections::HashMap::from([
        ("HOME".to_string(), linked_home.display().to_string()),
        ("IMPECCABLE_TEST_SYSTEM_APPS".to_string(), sys_apps.display().to_string()),
    ]);
    let (linked_io, _) = Io::captured("", linked_home, linked_env);
    let linked_said = run_inner(&["install".into(), "--no-open".into()], &linked_io, "", "macos").unwrap();
    assert!(linked_said.contains("Loop is already installed"), "{linked_said}");

    let _ = fs::remove_dir_all(&root);
}

#[cfg(target_os = "macos")]
#[test]
fn loop_update_reports_permission_denied_when_system_applications_is_read_only() {
    use std::os::unix::fs::PermissionsExt;
    let root = std::env::temp_dir().join(format!("impeccable-loop-ro-sysapps-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let home = root.join("home");
    let sys_apps = root.join("system-applications");
    let macos = sys_apps.join(APP).join("Contents/MacOS");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&macos).unwrap();
    fs::write(macos.join("loop-hook"), "#!/bin/sh\nexit 0\n").unwrap();
    fs::write(
        sys_apps.join(APP).join("Contents/Info.plist"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>CFBundleShortVersionString</key><string>0.2.9</string></dict></plist>\n",
    )
    .unwrap();
    fs::set_permissions(&sys_apps, fs::Permissions::from_mode(0o555)).unwrap();

    let env = std::collections::HashMap::from([
        ("HOME".to_string(), home.display().to_string()),
        ("IMPECCABLE_TEST_SYSTEM_APPS".to_string(), sys_apps.display().to_string()),
    ]);
    let (io, _) = Io::captured("", home.clone(), env);
    let manifest = "f18220d7dd399930b7b75fbdac170a0eac84f8c35a5a2488d3bc2bd0167d3cb0  impeccable-loop-0.3.0.zip\n";
    let err = run_inner(&["update".into(), "--no-open".into()], &io, manifest, "macos").unwrap_err();
    let _ = fs::set_permissions(&sys_apps, fs::Permissions::from_mode(0o755));
    assert!(
        err.contains("permission denied") && err.contains("~/Applications"),
        "{err}"
    );
    let _ = fs::remove_dir_all(&root);
}
