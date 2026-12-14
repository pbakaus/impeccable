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
        check_platform("freebsd").unwrap_err(),
        "Impeccable Loop is unavailable on this platform. Use npx impeccable loop connect --mcp-only."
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
        "Impeccable Loop for Linux isn't released yet.\nYour agents can still use Impeccable's tools here: `npx impeccable loop connect --mcp-only`."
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
        "Impeccable Loop for Windows isn't released yet.\nYour agents can still ask you questions here, and you answer them on your Loop page (https://app.impeccable.style/app/-/loop): `npx impeccable loop connect --mcp-only`."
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
        "Impeccable Loop for Linux isn't released yet.\nYour agents can still use Impeccable's tools here: `npx impeccable loop connect --mcp-only`."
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
    io.env
        .insert("HOME".into(), home.0.to_string_lossy().into_owned());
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

#[cfg(unix)]
#[test]
fn portable_fixture_install_update_and_digest_refusal() {
    // Keep process-global proxy/environment tests from changing fixture downloads mid-run.
    if std::env::var("IMPECCABLE_LOOP_ARCHIVE_CHILD").as_deref() != Ok("1") {
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "loop_install::tests::portable_fixture_install_update_and_digest_refusal", "--nocapture"])
            .env_clear().env("PATH", "/usr/bin:/bin")
            .env("IMPECCABLE_LOOP_ARCHIVE_CHILD", "1")
            .output().unwrap();
        assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return;
    }
    use std::net::TcpListener;
    use std::thread;
    for os in ["linux", "windows"] {
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        let bins = if os == "windows" {
            ["impeccable-loop.exe", "loop-hook.exe"]
        } else {
            ["impeccable-loop", "loop-hook"]
        };
        for bin in bins {
            fs::write(source.0.join(bin), "fixture").unwrap();
        }
        let zip = source.0.join("fixture.zip");
        let tar = source.0.join("fixture.tar.gz");
        let bytes = if os == "windows" {
            assert!(Command::new("zip")
                .current_dir(&source.0)
                .arg(&zip)
                .args(bins)
                .status()
                .unwrap()
                .success());
            fs::read(zip).unwrap()
        } else {
            assert!(Command::new("tar")
                .arg("-czf")
                .arg(&tar)
                .arg("-C")
                .arg(&source.0)
                .args(bins)
                .status()
                .unwrap()
                .success());
            fs::read(tar).unwrap()
        };
        let env = std::collections::HashMap::from([
            ("HOME".into(), home.0.display().to_string()),
            ("USERPROFILE".into(), home.0.display().to_string()),
            (
                "LOCALAPPDATA".into(),
                home.0.join("Local App Data").display().to_string(),
            ),
            (
                "XDG_DATA_HOME".into(),
                home.0.join("xdg data").display().to_string(),
            ),
        ]);
        let (mut io, cap) = Io::captured("", home.0.clone(), env);
        for (verb, version, bad) in [
            ("install", "1.0.0", false),
            ("update", "1.1.0", true),
            ("update", "1.1.0", false),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            io.env.insert(
                "IMPECCABLE_DOWNLOAD_BASE".into(),
                format!("http://{}", listener.local_addr().unwrap()),
            );
            let payload = bytes.clone();
            let name = artifact(&Version::parse(version).unwrap(), os, platform_arch(os));
            let requested_name = name.clone();
            let server = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0; 4096];
                let n = stream.read(&mut buf).unwrap();
                assert!(String::from_utf8_lossy(&buf[..n])
                    .starts_with(&format!("GET /loop-v{version}/{requested_name} ")));
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                )
                .unwrap();
                stream.write_all(&payload).unwrap();
            });
            let digest = if bad {
                "0".repeat(64)
            } else {
                format!("{:x}", Sha256::digest(&bytes))
            };
            let pins = format!("{digest}  {name}\n");
            TEST_OS.with(|s| s.replace(Some(os.into())));
            let code = if verb == "install" {
                run_on_inner(
                    &[verb.into(), "--no-open".into(), "--no-connect".into()],
                    &mut io,
                    os,
                    &pins,
                )
            } else {
                match run_inner(&[verb.into(), "--no-open".into()], &io, &pins, os) {
                    Ok(_) => 0,
                    Err(e) => {
                        io.err(&e);
                        1
                    }
                }
            };
            TEST_OS.with(|s| s.replace(None));
            assert_eq!(
                code,
                i32::from(bad),
                "{}",
                String::from_utf8_lossy(&cap.stderr.borrow())
            );
            server.join().unwrap();
            for bin in bins {
                assert_eq!(fs::read(app_path(&io, os).join(bin)).unwrap(), b"fixture");
            }
            assert_eq!(
                fs::read_to_string(app_path(&io, os).join(".version")).unwrap(),
                if bad { "1.0.0" } else { version }
            );
        }
        assert!(
            String::from_utf8_lossy(&cap.stderr.borrow()).contains("checksum mismatch; refusing")
        );
        if os == "linux" {
            assert!(home
                .0
                .join(".local/share/applications/impeccable-loop.desktop")
                .is_file());
        }
    }
}

#[cfg(unix)]
#[test]
fn portable_connect_writes_hooks_and_disconnect_removes_them() {
    use std::os::unix::fs::PermissionsExt;
    if std::env::var("IMPECCABLE_LOOP_CHILD").as_deref() != Ok("1") {
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "loop_install::tests::portable_connect_writes_hooks_and_disconnect_removes_them",
                "--nocapture",
            ])
            .env("HOME", &home.0)
            .env("IMPECCABLE_LOOP_CHILD", "1")
            .env("IMPECCABLE_TEST_REAL_HOME", std::env::var("HOME").unwrap())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    for os in ["linux", "windows"] {
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        let bin = home.join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(home.join(".claude")).unwrap();
        fs::write(
            bin.join("claude"),
            r#"#!/bin/sh
f="$HOME/.claude.json"
[ -f "$f" ] || echo '{}' > "$f"
if [ "$2" = add-json ]; then
jq --arg n "$5" --argjson c "$6" '.mcpServers[$n]=$c' "$f" > "$f.t" && mv "$f.t" "$f"
fi
exit 0
"#,
        )
        .unwrap();
        fs::set_permissions(bin.join("claude"), fs::Permissions::from_mode(0o755)).unwrap();
        let env = std::collections::HashMap::from([
            (
                "IMPECCABLE_TEST_REAL_HOME".into(),
                std::env::var("IMPECCABLE_TEST_REAL_HOME").unwrap(),
            ),
            ("HOME".into(), home.display().to_string()),
            (
                "LOCALAPPDATA".into(),
                home.join("Local App Data").display().to_string(),
            ),
            (
                "PATH".into(),
                format!("{}:/usr/bin:/bin:/opt/homebrew/bin", bin.display()),
            ),
            (
                "IMPECCABLE_ANTIGRAVITY_BIN".into(),
                home.join("missing").display().to_string(),
            ),
            (
                "IMPECCABLE_CURSOR_BIN".into(),
                home.join("missing").display().to_string(),
            ),
        ]);
        // No account service is needed to exercise local hook/MCP configuration.
        let account = impeccable_account::config::Account::from_env(&env).unwrap();
        fs::create_dir_all(account.dir()).unwrap();
        fs::write(account.dir().join("sign-in-open"), "0 9999999999\n").unwrap();
        let (mut io, cap) = Io::captured("", home.clone(), env);
        let helper = crate::loop_connect::helper_path(&io, os);
        fs::create_dir_all(helper.parent().unwrap()).unwrap();
        fs::write(&helper, "fixture").unwrap();
        fs::write(helper.parent().unwrap().join(".version"), "1.0.0").unwrap();
        let code = run_on(
            &[
                "connect".into(),
                "--agent".into(),
                "claude".into(),
                "--no-taste".into(),
                "--json".into(),
            ],
            &mut io,
            os,
        );
        assert_eq!(
            code,
            0,
            "{} {}",
            String::from_utf8_lossy(&cap.stdout.borrow()),
            String::from_utf8_lossy(&cap.stderr.borrow())
        );
        let settings = home.join(".claude/settings.json");
        let connected = fs::read_to_string(&settings).unwrap();
        assert!(
            connected.contains(&helper.display().to_string()),
            "{connected}"
        );
        assert!(!connected.contains("xattr"), "{connected}");
        let record = data_home(&io, os).join("Impeccable/Loop/claude-install.json");
        assert!(record.is_file(), "{}", record.display());
        assert_eq!(
            run_on(
                &["disconnect".into(), "--agent".into(), "claude".into()],
                &mut io,
                os
            ),
            0
        );
        assert!(!fs::read_to_string(settings)
            .unwrap_or_default()
            .contains("loop-hook"));
        if os == "windows" {
            fs::write(bin.join("opencode"), "#!/bin/sh\nexit 0\n").unwrap();
            fs::set_permissions(bin.join("opencode"), fs::Permissions::from_mode(0o755)).unwrap();
            let config = home.join(".config/opencode/opencode.jsonc");
            fs::create_dir_all(config.parent().unwrap()).unwrap();
            fs::write(&config, "{}\n").unwrap();
            cap.stdout.borrow_mut().clear();
            assert_eq!(run_on(&["connect".into(), "--agent".into(), "opencode".into(), "--json".into()], &mut io, os), 0);
            let report: serde_json::Value = serde_json::from_slice(&cap.stdout.borrow()).unwrap();
            let row = &report["agents"][0];
            assert_eq!(row["mode"], "mcp_only");
            assert!(row["manualMcp"].as_str().unwrap().contains("opencode.jsonc"), "{report}");
            assert!(!config.with_extension("json").exists());
        }

    }
}

#[test]
fn unreleased_platform_install_and_update_name_mcp_only() {
    for os in ["linux", "windows"] {
        let (source, home) = offer_io(&format!("unreleased-{os}"), false);
        for verb in ["install", "update"] {
            let (mut io, cap) = Io::captured("", home.clone(), source.env.clone());
            assert_eq!(run_on_inner(&[verb.into()], &mut io, os, ""), 1);
            let err = String::from_utf8_lossy(&cap.stderr.borrow()).into_owned();
            assert!(err.starts_with(&format!("Impeccable Loop for {} isn't released yet.\n", if os == "linux" { "Linux" } else { "Windows" })), "{err}");
            assert!(err.contains("npx impeccable loop connect --mcp-only"), "{err}");
        }
        fs::remove_dir_all(home).unwrap();
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[test]
fn portable_quit_fixture_child() {
    if std::env::var("IMPECCABLE_LOOP_QUIT_CHILD").as_deref() == Ok("1") {
        let ready = std::env::var_os("IMPECCABLE_LOOP_QUIT_READY").unwrap();
        fs::write(ready, std::process::id().to_string()).unwrap();
        std::thread::sleep(Duration::from_secs(60));
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[test]
fn portable_update_quits_only_its_installed_executable_or_refuses_safely() {
    let home = Stage::new(&std::env::temp_dir()).unwrap();
    let app = home.0.join("installed");
    let other = home.0.join("other-build");
    let name = if cfg!(windows) {
        "impeccable-loop.exe"
    } else {
        "impeccable-loop"
    };
    for dir in [&app, &other] {
        fs::create_dir(dir).unwrap();
        fs::copy(std::env::current_exe().unwrap(), dir.join(name)).unwrap();
    }
    let launch = |dir: &Path| {
        Command::new(dir.join(name))
            .args([
                "--exact",
                "loop_install::tests::portable_quit_fixture_child",
            ])
            .env("IMPECCABLE_LOOP_QUIT_CHILD", "1")
            .env("IMPECCABLE_LOOP_QUIT_READY", dir.join("ready"))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut installed = launch(&app);
    let mut sibling = launch(&other);
    let await_ready = |child: &mut std::process::Child, dir: &Path| {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while fs::read_to_string(dir.join("ready")).ok().as_deref()
            != Some(child.id().to_string().as_str())
        {
            assert!(
                child.try_wait().unwrap().is_none(),
                "fixture exited before reporting readiness"
            );
            assert!(
                std::time::Instant::now() < deadline,
                "fixture never reported readiness"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    await_ready(&mut installed, &app);
    await_ready(&mut sibling, &other);
    #[cfg(target_os = "linux")]
    {
        let matched = portable_pids(&fs::canonicalize(app.join(name)).unwrap()).unwrap();
        assert!(
            matched.contains(&(installed.id() as i32)),
            "installed executable wasn't matched: {matched:?}"
        );
        assert!(
            !matched.contains(&(sibling.id() as i32)),
            "matched the sibling build"
        );
    }
    let result = quit_portable(&app, std::env::consts::OS, Duration::from_millis(500));
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    // Observing a dead /proc image is not the same operation as reaping this child.
    // Wait for the child status instead of taking one timing-dependent sample.
    let still_running = loop {
        if installed.try_wait().unwrap().is_some() {
            break false;
        }
        if !cfg!(target_os = "linux") || std::time::Instant::now() >= deadline {
            break true;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let sibling_running = sibling.try_wait().unwrap().is_none();
    if still_running {
        installed.kill().unwrap();
    }
    let status = installed.wait().unwrap();
    if sibling_running {
        sibling.kill().unwrap();
    }
    sibling.wait().unwrap();
    assert!(sibling_running, "another installed build must stay running");
    if cfg!(target_os = "linux") {
        assert!(result.is_ok(), "{result:?}");
        assert!(!still_running && !status.success());
    } else {
        // A console fixture cannot receive a graceful window-close request: don't
        // force-kill it or allow an updater to swap files while it is still running.
        assert_eq!(result.unwrap_err(), RUNNING);
        assert!(still_running);
    }
}
