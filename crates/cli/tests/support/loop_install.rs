use super::*;

thread_local! {
    /// Run by `run_inner` just before its swap, on the test's own thread: stands in for whatever else acts right then.
    pub(super) static BEFORE_SWAP: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
    /// Run by `run_inner` once the new build is downloaded and verified, before it checks again and quits Loop.
    pub(super) static AFTER_DOWNLOAD: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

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
        "Impeccable Loop is only available on macOS.\nYour agents can still use Impeccable's tools here: `npx impeccable@latest loop connect --mcp-only`."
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
        "Impeccable Loop is only available on macOS.\nYour agents can still ask you questions here, and you answer them on your Loop page (https://app.impeccable.style/app/-/loop): `npx impeccable@latest loop connect --mcp-only`."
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
        "Impeccable Loop is only available on macOS.\nYour agents can still use Impeccable's tools here: `npx impeccable@latest loop connect --mcp-only`."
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
    assert!(swap_two_step(&home.0.join("missing"), &app, &backup, true).is_err());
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
    fn only_a_pid_still_running_this_bundle_is_signalled() {
        // The pid listing is a moment old when the signal goes: a pid is re-checked against the bundle's executable.
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        fixture("1.0.0", &source.0);
        let apps = home.0.join("Applications");
        fs::create_dir(&apps).unwrap();
        fs::rename(source.0.join(APP), apps.join(APP)).unwrap();
        let mut process = run_bundle(&apps);
        let mut other = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let exe = executable(&apps.join(APP)).unwrap();
        assert!(runs(process.id() as i32, &exe));
        assert!(!runs(other.id() as i32, &exe), "another program under a listed pid is never signalled");
        assert!(!runs(i32::MAX, &exe));
        for child in [&mut process, &mut other] {
            child.kill().unwrap();
            child.wait().unwrap();
        }
    }

    #[test]
    fn an_updater_loop_started_as_it_quit_and_this_run_never_overlap() {
        // A running Loop may spawn its own updater just as it is asked to quit. Both take Loop's helper.lock with
        // mkdir once Loop has gone, so they never overlap: either the updater holds it first and the run stops,
        // leaving the bundle to it, or the run holds it through its swap and then takes the update folder away, so a
        // later updater's mkdir fails too and it never moves its staged build over the app just installed.
        for _ in 0..3 {
            let source = Stage::new(&std::env::temp_dir()).unwrap();
            let home = Stage::new(&std::env::temp_dir()).unwrap();
            let old = fixture("1.0.0", &source.0);
            let apps = home.0.join("Applications");
            fs::create_dir(&apps).unwrap();
            fs::rename(source.0.join(APP), apps.join(APP)).unwrap();
            let folder = apps.join(".Impeccable Loop.update");
            fs::create_dir(&folder).unwrap();
            let mut process = run_bundle(&apps);
            let lock = folder.join("helper.lock");
            let updater = {
                let (lock, app) = (lock.clone(), apps.join(APP));
                // The updater takes its lock the moment Loop exits (this thread reaps it, so it knows at once).
                thread::spawn(move || {
                    while process.try_wait().unwrap().is_none() {
                        thread::yield_now();
                    }
                    fs::create_dir(&lock)
                        .is_ok()
                        .then(|| plist(&app, "CFBundleShortVersionString").unwrap())
                })
            };
            let bytes = fixture("1.1.0", &source.0);
            let pins = format!("{}{}", pin("1.0.0", &old), pin("1.1.0", &bytes));
            let (base, server) = serve(bytes, "1.1.0");
            let result = run_inner(&args("update"), &io(&home.0, &base), &pins, "macos");
            server.join().unwrap();
            let updater_saw = updater.join().unwrap();
            let version = plist(&apps.join(APP), "CFBundleShortVersionString").unwrap();
            match result {
                Err(e) => {
                    assert_eq!(e, SELF_UPDATING);
                    assert_eq!(version, "1.0.0");
                    assert_eq!(updater_saw.as_deref(), Some("1.0.0"), "the updater held the lock, before any swap");
                }
                Ok(_) => {
                    assert_eq!(version, "1.1.0");
                    assert_eq!(updater_saw, None, "the updater backed off, during the swap or after it");
                    assert!(!folder.exists());
                }
            }
        }
    }

    #[test]
    fn a_helper_arriving_after_the_last_check_finds_the_lock_taken() {
        // Loop's helper starts with `mkdir helper.lock || exit 1`. One that gets there between this run's last check
        // and its swap must find the lock already taken, so it leaves the bundle to this run.
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let old = fixture("1.0.0", &source.0);
        let apps = home.0.join("Applications");
        fs::create_dir(&apps).unwrap();
        fs::rename(source.0.join(APP), apps.join(APP)).unwrap();
        let folder = apps.join(".Impeccable Loop.update");
        fs::create_dir(&folder).unwrap();
        let lock = folder.join("helper.lock");
        let helper_got_in = std::rc::Rc::new(std::cell::Cell::new(None));
        {
            let (lock, got_in) = (lock.clone(), helper_got_in.clone());
            BEFORE_SWAP.with(|hook| hook.set(Some(Box::new(move || got_in.set(Some(fs::create_dir(&lock).is_ok()))))));
        }
        let bytes = fixture("1.1.0", &source.0);
        let pins = format!("{}{}", pin("1.0.0", &old), pin("1.1.0", &bytes));
        let (base, server) = serve(bytes, "1.1.0");
        let result = run_inner(&args("update"), &io(&home.0, &base), &pins, "macos");
        server.join().unwrap();
        result.unwrap();
        assert_eq!(helper_got_in.get(), Some(false), "the helper's mkdir failed while the run held the lock");
        assert_eq!(plist(&apps.join(APP), "CFBundleShortVersionString").unwrap(), "1.1.0");
        assert!(!folder.exists(), "the run takes the update folder away once it has swapped");
        assert!(fs::create_dir(&lock).is_err(), "so a helper arriving later still backs off");
        assert!(fs::read_dir(&apps).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().contains("retired")));
        // One a crash left under its retired name is swept by the next run.
        let leftover = apps.join(".impeccable-loop-retired-update-1");
        fs::create_dir_all(leftover.join("staged")).unwrap();
        run_inner(&args("update"), &io(&home.0, NO_SERVER), &pin("1.1.0", b"x"), "macos").unwrap();
        assert!(!leftover.exists());
    }

    #[test]
    fn the_update_folder_is_retired_even_when_the_old_copy_cant_be_removed() {
        // The exchange put the new app in place, then deleting the old bundle failed: the run reports that, and still
        // takes the update folder away, so a late helper can't put its staged build over the new app.
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let old = fixture("1.0.0", &source.0);
        let apps = home.0.join("Applications");
        fs::create_dir(&apps).unwrap();
        fs::rename(source.0.join(APP), apps.join(APP)).unwrap();
        let folder = apps.join(".Impeccable Loop.update");
        fs::create_dir_all(folder.join("staged")).unwrap();
        let contents = apps.join(APP).join("Contents");
        {
            let contents = contents.clone();
            BEFORE_SWAP.with(|hook| {
                hook.set(Some(Box::new(move || {
                    let mut perms = fs::metadata(&contents).unwrap().permissions();
                    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o555);
                    fs::set_permissions(&contents, perms).unwrap();
                })))
            });
        }
        let bytes = fixture("1.1.0", &source.0);
        let pins = format!("{}{}", pin("1.0.0", &old), pin("1.1.0", &bytes));
        let (base, server) = serve(bytes, "1.1.0");
        let result = run_inner(&args("update"), &io(&home.0, &base), &pins, "macos");
        server.join().unwrap();
        let incoming = apps.join(format!(".impeccable-loop-incoming-{}.app", std::process::id()));
        let mut perms = fs::metadata(incoming.join("Contents")).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
        fs::set_permissions(incoming.join("Contents"), perms).unwrap();
        let err = result.unwrap_err();
        assert!(err.contains("couldn't be removed"), "{err}");
        assert_eq!(plist(&apps.join(APP), "CFBundleShortVersionString").unwrap(), "1.1.0");
        assert!(!folder.exists(), "the update folder is retired");
    }

    #[test]
    fn a_loop_that_updated_itself_during_the_download_is_kept() {
        // Loop may update itself, and finish, while a slow download runs; its markers last only 180 s. The version is
        // read again before Loop is quit, so a now-newer Loop is never replaced by the older pinned release.
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let old = fixture("1.0.0", &source.0);
        let apps = home.0.join("Applications");
        fs::create_dir(&apps).unwrap();
        fs::rename(source.0.join(APP), apps.join(APP)).unwrap();
        {
            let apps = apps.clone();
            AFTER_DOWNLOAD.with(|hook| {
                hook.set(Some(Box::new(move || {
                    let newer = Stage::new(&std::env::temp_dir()).unwrap();
                    fixture("2.0.0", &newer.0);
                    fs::remove_dir_all(apps.join(APP)).unwrap();
                    fs::rename(newer.0.join(APP), apps.join(APP)).unwrap();
                })))
            });
        }
        let bytes = fixture("1.1.0", &source.0);
        let pins = format!("{}{}", pin("1.0.0", &old), pin("1.1.0", &bytes));
        let (base, server) = serve(bytes, "1.1.0");
        let out = run_inner(&args("update"), &io(&home.0, &base), &pins, "macos").unwrap();
        server.join().unwrap();
        assert!(out.contains("Loop 2.0.0 is newer than the newest pinned release"), "{out}");
        assert_eq!(plist(&apps.join(APP), "CFBundleShortVersionString").unwrap(), "2.0.0");
    }

    #[test]
    fn an_old_copy_that_cant_be_removed_stops_the_run() {
        // A leftover old bundle that can't be deleted would stay as a hidden second copy; the run names it instead of
        // reporting success around it.
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let apps = home.0.join("Applications");
        let app = bare_app(&apps, Some("1.0.0"));
        let leftover = apps.join(".impeccable-loop-incoming-1.app");
        let stuck = leftover.join("Contents");
        fs::create_dir_all(&stuck).unwrap();
        fs::write(stuck.join("file"), "x").unwrap();
        let mut perms = fs::metadata(&stuck).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o555);
        fs::set_permissions(&stuck, perms.clone()).unwrap();
        let err = run_inner(&args("install"), &io(&home.0, NO_SERVER), &unmatched_pin("1.0.0"), "macos").unwrap_err();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
        fs::set_permissions(&stuck, perms).unwrap();
        assert!(err.contains("An old copy of Loop is left at") && err.contains(".impeccable-loop-incoming-1.app"), "{err}");
        assert!(err.contains("Delete it in Finder"), "{err}");
        assert!(app.exists());
    }

    #[test]
    fn this_run_takes_loops_updater_lock_as_loops_helper_would() {
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let apps = home.0.join("Applications");
        fs::create_dir(&apps).unwrap();
        // No update folder: no helper can run, nothing is created.
        assert!(claim_self_update(&apps).unwrap().is_none());
        assert!(!apps.join(".Impeccable Loop.update").exists());
        let folder = apps.join(".Impeccable Loop.update");
        fs::create_dir(&folder).unwrap();
        let lock = folder.join("helper.lock");
        // Free: taken, a helper's mkdir now fails, and dropping it lets go.
        let held = claim_self_update(&apps).unwrap().unwrap();
        assert!(fs::create_dir(&lock).is_err(), "a helper starting now backs off");
        drop(held);
        assert!(!lock.exists());
        // Held by a live helper: this run stops and leaves it.
        fs::create_dir(&lock).unwrap();
        assert_eq!(claim_self_update(&apps).err().as_deref(), Some(SELF_UPDATING));
        assert!(lock.exists());
        // Left by a helper that died over 180 s ago: taken over, as Loop itself does.
        assert!(Command::new("/usr/bin/touch").args(["-t", "202001010000"]).arg(&lock).status().unwrap().success());
        let held = claim_self_update(&apps).unwrap().unwrap();
        assert!(lock.exists());
        drop(held);
        assert!(!lock.exists());
        // A folder Loop would ignore (group or other may write it, as with another account's): skipped, untouched.
        let mut perms = fs::metadata(&folder).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o777);
        fs::set_permissions(&folder, perms).unwrap();
        assert!(claim_self_update(&apps).unwrap().is_none());
        assert!(!lock.exists());
        // So is a symlink in the folder's place.
        fs::remove_dir(&folder).unwrap();
        let elsewhere = home.0.join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &folder).unwrap();
        assert!(claim_self_update(&apps).unwrap().is_none());
        assert!(!elsewhere.join("helper.lock").exists());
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

    // `loop install` over a Loop macOS blocks. Each test below pins one of the promises a reinstall makes.

    /// A pin for `version` whose digest no download can match: a run that reaches the network fails loudly.
    fn unmatched_pin(version: &str) -> String {
        format!("{}  impeccable-loop-{version}.zip\n", "0".repeat(64))
    }
    /// Nothing listens here, so a run that tries to download says "Loop download failed".
    const NO_SERVER: &str = "http://127.0.0.1:1";

    /// An installed bundle written in place (no download): a helper and an Info.plist with `version`, or none.
    fn bare_app(apps: &Path, version: Option<&str>) -> PathBuf {
        let app = apps.join(APP);
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::write(app.join("Contents/MacOS/loop-hook"), "#!/bin/sh\nexit 0\n").unwrap();
        if let Some(v) = version {
            fs::write(app.join("Contents/Info.plist"), format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>Impeccable Loop</string><key>CFBundleShortVersionString</key><string>{v}</string></dict></plist>"#)).unwrap();
        }
        app
    }
    fn hook(app: &Path) -> PathBuf {
        app.join("Contents/MacOS/loop-hook")
    }
    /// Every path under `root` with its bytes (empty for a folder), sorted, for before/after comparisons.
    fn snapshot(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        let mut todo = vec![root.to_path_buf()];
        while let Some(dir) = todo.pop() {
            for entry in fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    out.push((path.clone(), Vec::new()));
                    todo.push(path);
                } else {
                    out.push((path.clone(), fs::read(&path).unwrap()));
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn compare_installed_replaces_only_an_older_or_same_release() {
        let pinned = Version::new(1, 2, 0);
        assert_eq!(compare_installed(Some("1.1.9"), None, &pinned), Installed::Older);
        assert_eq!(compare_installed(Some(" 1.2.0\n"), None, &pinned), Installed::Same);
        assert_eq!(compare_installed(Some("1.2.1"), None, &pinned), Installed::Keep(Keep::Newer(Version::new(1, 2, 1))));
        for build in ["1.2.0-staging.3", "1.3.0-beta", "1.1.0+local", "1.2", "dev", "v1.2.0"] {
            assert_eq!(compare_installed(Some(build), None, &pinned), Installed::Keep(Keep::Build(build.into())), "{build}");
        }
        assert_eq!(compare_installed(None, None, &pinned), Installed::Keep(Keep::Unreadable));
        assert_eq!(compare_installed(Some("  "), None, &pinned), Installed::Keep(Keep::Unreadable));
        // A build packaged for another server is kept whatever its version: staging's are dates, rehearsal's any X.Y.Z.
        assert_eq!(compare_installed(Some("1.1.0"), Some("https://api.impeccable.style"), &pinned), Installed::Older);
        assert_eq!(compare_installed(Some("1.1.0"), Some("https://api.impeccable.style/"), &pinned), Installed::Older);
        for server in ["https://api.impeccable-staging.style", "http://127.0.0.1:8787", ""] {
            assert_eq!(compare_installed(Some("1.1.0"), Some(server), &pinned), Installed::Keep(Keep::Channel(server.into())), "{server}");
        }
        assert_eq!(
            compare_installed(Some("26.1216.1959"), Some("https://api.impeccable-staging.style"), &pinned),
            Installed::Keep(Keep::Channel("https://api.impeccable-staging.style".into()))
        );
    }

    #[test]
    fn a_staging_or_rehearsal_loop_is_never_replaced_by_a_release() {
        // (2) Staging and rehearsal builds carry plain X.Y.Z versions (possibly older than the pin), so the
        // bundle's ImpeccableServer decides. Blocked: both verbs refuse before any download; not blocked: update says so.
        for (server, blocked) in [("https://api.impeccable-staging.style", true), ("http://127.0.0.1:8787", true), ("https://api.impeccable-staging.style", false)] {
            for verb in ["install", "update"] {
                if verb == "install" && !blocked {
                    continue;
                }
                let home = Stage::new(&std::env::temp_dir()).unwrap();
                let apps = home.0.join("Applications");
                let app = bare_app(&apps, Some("0.9.0"));
                fs::write(app.join("Contents/Info.plist"), format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>Impeccable Loop</string><key>CFBundleShortVersionString</key><string>0.9.0</string><key>ImpeccableServer</key><string>{server}</string></dict></plist>"#)).unwrap();
                if blocked {
                    quarantine(&hook(&app));
                }
                let before = snapshot(&apps);
                let result = run_inner(&args(verb), &io(&home.0, NO_SERVER), &unmatched_pin("1.0.0"), "macos");
                let said = match &result {
                    Ok(s) | Err(s) => s.clone(),
                };
                assert_eq!(result.is_err(), blocked, "{verb} {server}: {said}");
                assert!(said.contains("staging or test build") && said.contains(server) && said.contains("left as it is"), "{verb} {server}: {said}");
                assert!(!said.contains("download failed"), "{said}");
                assert_eq!(snapshot(&apps), before);
            }
        }
    }

    #[test]
    fn loop_finishing_its_own_update_is_left_alone() {
        // Loop's in-app updater swaps the bundle without the install lock; while its helper is at work (helper.lock or
        // awaiting touched in the last 180 s, the app's own `settling`), install and update stop before downloading.
        for (marker, recent, verb) in [("helper.lock", true, "install"), ("awaiting", true, "update"), ("awaiting", false, "update")] {
            let home = Stage::new(&std::env::temp_dir()).unwrap();
            let apps = home.0.join("Applications");
            let app = bare_app(&apps, Some("0.9.0"));
            quarantine(&hook(&app));
            let folder = apps.join(".Impeccable Loop.update");
            fs::create_dir_all(&folder).unwrap();
            if marker == "helper.lock" {
                fs::create_dir(folder.join(marker)).unwrap();
            } else {
                fs::write(folder.join(marker), "").unwrap();
            }
            if !recent {
                assert!(Command::new("/usr/bin/touch").args(["-t", "202001010000"]).arg(folder.join(marker)).status().unwrap().success());
            }
            let before = snapshot(&apps);
            let err = run_inner(&args(verb), &io(&home.0, NO_SERVER), &unmatched_pin("1.0.0"), "macos").unwrap_err();
            if recent {
                assert!(err.contains("finishing an update of its own"), "{marker} {verb}: {err}");
                assert_eq!(snapshot(&apps), before);
            } else {
                // A stale marker is an updater that died long ago: the run goes on (and here reaches the network).
                assert!(err.contains("Loop download failed"), "{err}");
            }
            assert!(folder.join(marker).exists(), "the updater's folder is never touched");
        }
    }

    #[test]
    fn install_acts_only_on_a_loop_macos_blocks() {
        // (1) A healthy Loop, and one the person already allowed (the quarantine flag's user-approved bit set), are
        // left alone: no download is even tried.
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let apps = home.0.join("Applications");
        let app = bare_app(&apps, Some("1.0.0"));
        let io = io(&home.0, NO_SERVER);
        let pins = unmatched_pin("1.0.0");
        let before = snapshot(&apps);
        let said = run_inner(&args("install"), &io, &pins, "macos").unwrap();
        assert!(said.contains("already installed"), "{said}");
        assert!(Command::new("/usr/bin/xattr")
            .args(["-w", "com.apple.quarantine", "00c1;00000000;Safari;"])
            .arg(hook(&app))
            .status()
            .unwrap()
            .success());
        assert!(!crate::loop_connect::blocked(&hook(&app)));
        let said = run_inner(&args("install"), &io, &pins, "macos").unwrap();
        assert!(said.contains("already installed"), "{said}");
        assert_eq!(snapshot(&apps), before);
        // A quarantine on some other file in the bundle is not what blocks Loop's helper.
        quarantine(&app.join("Contents/Info.plist"));
        let said = run_inner(&args("install"), &io, &pins, "macos").unwrap();
        assert!(said.contains("already installed"), "{said}");
        // Once the helper is blocked, install does act (here it reaches the network and fails on it), and only under
        // the install lock: while another run holds it, nothing is read, downloaded or changed.
        quarantine(&hook(&app));
        {
            let _held = install_lock(&apps).unwrap();
            let before = snapshot(&apps);
            let err = run_inner(&args("install"), &io, &pins, "macos").unwrap_err();
            assert_eq!(err, "Another Loop install or update is in progress.");
            assert_eq!(snapshot(&apps), before);
        }
        let err = run_inner(&args("install"), &io, &pins, "macos").unwrap_err();
        assert!(err.contains("Loop download failed"), "{err}");
        assert!(crate::loop_connect::blocked(&hook(&app)), "a failed reinstall leaves the old app as it was");
        assert!(plist(&app, "CFBundleShortVersionString").unwrap() == "1.0.0");
        clean(&apps);
    }

    #[test]
    fn a_blocked_loop_is_never_downgraded() {
        // (2) A blocked Loop newer than the pinned release, a development or staging build, or one whose version
        // can't be read: install and update both say so and stop, before any download.
        let pins = unmatched_pin("1.0.0");
        for (version, says) in [
            (Some("1.1.0"), "newer than the release this version of Impeccable installs (1.0.0)"),
            (Some("1.0.1-staging.2"), "development or staging build (1.0.1-staging.2)"),
            (Some("0.9.0+local"), "development or staging build (0.9.0+local)"),
            (None, "can't be read"),
        ] {
            for verb in ["install", "update"] {
                let home = Stage::new(&std::env::temp_dir()).unwrap();
                let apps = home.0.join("Applications");
                let app = bare_app(&apps, version);
                quarantine(&hook(&app));
                let before = snapshot(&apps);
                let err = run_inner(&args(verb), &io(&home.0, NO_SERVER), &pins, "macos").unwrap_err();
                assert!(err.contains(says) && err.contains("left as it is") && err.contains("blocking"), "{verb} {version:?}: {err}");
                assert!(!err.contains("download failed"), "{verb} {version:?}: {err}");
                assert_eq!(snapshot(&apps), before, "{verb} {version:?}");
                assert!(crate::loop_connect::blocked(&hook(&app)));
            }
        }
        // `--version` asking for an older release than a blocked install is refused the same way.
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let app = bare_app(&home.0.join("Applications"), Some("1.1.0"));
        quarantine(&hook(&app));
        let pins = format!("{}{}", unmatched_pin("1.0.0"), unmatched_pin("1.1.0"));
        let err = run_inner(
            &["install".into(), "--version".into(), "1.0.0".into(), "--no-open".into()],
            &io(&home.0, NO_SERVER),
            &pins,
            "macos",
        )
        .unwrap_err();
        assert!(err.contains("newer than"), "{err}");
        assert_eq!(plist(&app, "CFBundleShortVersionString").unwrap(), "1.1.0");
        // An unblocked development build is left alone by update too, and that is not an error.
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        bare_app(&home.0.join("Applications"), Some("1.0.1-staging.2"));
        let said = run_inner(&args("update"), &io(&home.0, NO_SERVER), &unmatched_pin("1.0.0"), "macos").unwrap();
        assert!(said.contains("left as it is; nothing to update"), "{said}");
    }

    #[test]
    fn a_reinstall_changes_only_the_app_bundle() {
        // (3) Loop's settings, its Application Support folder, its Keychain and everything else in the home folder
        // are untouched by a reinstall; only the .app bundle is replaced.
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let bytes = fixture("1.0.0", &source.0);
        let pins = pin("1.0.0", &bytes);
        let (base, server) = serve(bytes.clone(), "1.0.0");
        let mut io = io(&home.0, &base);
        run_inner(&args("install"), &io, &pins, "macos").unwrap();
        server.join().unwrap();
        let library = home.0.join("Library");
        for (path, body) in [
            ("Application Support/Impeccable Loop/state.json", "{\"signedIn\":true}"),
            ("Preferences/style.impeccable.loop.plist", "prefs"),
            ("Keychains/login.keychain-db", "keychain"),
            ("Caches/style.impeccable.loop/cache", "cache"),
        ] {
            fs::create_dir_all(library.join(path).parent().unwrap()).unwrap();
            fs::write(library.join(path), body).unwrap();
        }
        let apps = home.0.join("Applications");
        fs::create_dir_all(apps.join("Other.app/Contents")).unwrap();
        fs::write(apps.join("Other.app/Contents/Info.plist"), "other").unwrap();
        let library_before = snapshot(&library);
        let other_before = snapshot(&apps.join("Other.app"));
        quarantine(&hook(&apps.join(APP)));
        let (base, server) = serve(bytes, "1.0.0");
        io.env.insert("IMPECCABLE_DOWNLOAD_BASE".into(), base);
        let said = run_inner(&args("install"), &io, &pins, "macos").unwrap();
        server.join().unwrap();
        assert!(said.contains("Reinstalled Loop 1.0.0"), "{said}");
        assert!(!crate::loop_connect::blocked(&hook(&apps.join(APP))));
        assert_eq!(snapshot(&library), library_before);
        assert_eq!(snapshot(&apps.join("Other.app")), other_before);
        let mut names: Vec<_> = fs::read_dir(&apps).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, vec![APP.to_string(), "Other.app".to_string()]);
    }

    #[test]
    fn the_swap_is_one_atomic_exchange() {
        // (4) Replacing exchanges old and new in one step: no moment without an app, no backup folder used.
        let dir = Stage::new(&std::env::temp_dir()).unwrap();
        let app = dir.0.join(APP);
        fs::create_dir_all(app.join("Contents")).unwrap();
        fs::write(app.join("Contents/which"), "old").unwrap();
        let staged = dir.0.join("stage/unpacked").join(APP);
        fs::create_dir_all(staged.join("Contents")).unwrap();
        fs::write(staged.join("Contents/which"), "new").unwrap();
        // A backup path no rename can reach: the two-step fallback would fail on it, the exchange never uses it.
        let backup = dir.0.join("no-such-folder/.impeccable-loop-previous.app");
        // The volume tests run on (APFS) exchanges natively, so this is the atomic path, not the two-step fallback.
        let probe = Stage::new(&dir.0).unwrap();
        fs::write(probe.0.join("a"), "a").unwrap();
        fs::write(probe.0.join("b"), "b").unwrap();
        exchange(&probe.0.join("a"), &probe.0.join("b")).unwrap();
        assert_eq!(fs::read_to_string(probe.0.join("a")).unwrap(), "b");
        drop(probe);
        swap(&staged, &app, &backup, true).unwrap();
        assert_eq!(fs::read_to_string(app.join("Contents/which")).unwrap(), "new");
        assert!(!backup.exists() && !staged.exists());
        let leftovers: Vec<_> = fs::read_dir(&dir.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with(".impeccable-loop-"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        // A swap that can't start leaves the old app exactly as it was.
        let err = swap(&dir.0.join("missing"), &app, &backup, true).unwrap_err();
        assert!(err.contains("untouched"), "{err}");
        assert_eq!(fs::read_to_string(app.join("Contents/which")).unwrap(), "new");
    }

    #[test]
    fn the_two_step_fallback_restores_the_old_app_or_puts_the_new_one_in() {
        // (4) For a volume that can't exchange: the swap from the incoming bundle beside the app, as `swap` calls it.
        let dir = Stage::new(&std::env::temp_dir()).unwrap();
        let app = dir.0.join(APP);
        let backup = dir.0.join(".impeccable-loop-previous.app");
        let incoming = dir.0.join(".impeccable-loop-incoming-1.app");
        let bundle = |path: &Path, which: &str| {
            fs::create_dir_all(path.join("Contents")).unwrap();
            fs::write(path.join("Contents/which"), which).unwrap();
        };
        bundle(&app, "old");
        bundle(&incoming, "new");
        swap_two_step(&incoming, &app, &backup, true).unwrap();
        assert_eq!(fs::read_to_string(app.join("Contents/which")).unwrap(), "new");
        assert!(!backup.exists() && !incoming.exists());
        // The second rename fails (nothing incoming): the old app is moved back, and no backup is left.
        let err = swap_two_step(&incoming, &app, &backup, true).unwrap_err();
        assert!(err.contains("old app restored"), "{err}");
        assert_eq!(fs::read_to_string(app.join("Contents/which")).unwrap(), "new");
        assert!(!backup.exists());
    }

    #[test]
    fn a_run_interrupted_around_the_swap_keeps_a_working_app() {
        // (4) Killed after the new bundle was moved in place beside the old one, or after the exchange but before
        // the old one was deleted: the app is whole, and the next run sweeps the leftover.
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let bytes = fixture("1.0.0", &source.0);
        let apps = home.0.join("Applications");
        fs::create_dir(&apps).unwrap();
        fs::rename(source.0.join(APP), apps.join(APP)).unwrap();
        let leftover = apps.join(".impeccable-loop-incoming-4242.app");
        fs::create_dir_all(leftover.join("Contents/MacOS")).unwrap();
        fs::write(leftover.join("Contents/MacOS/loop-hook"), "old").unwrap();
        assert!(executable(&apps.join(APP)).is_ok());
        let said = run_inner(&args("update"), &io(&home.0, NO_SERVER), &pin("1.0.0", &bytes), "macos").unwrap();
        assert!(said.contains("already current"), "{said}");
        assert_eq!(plist(&apps.join(APP), "CFBundleShortVersionString").unwrap(), "1.0.0");
        clean(&apps);
        // The same leftover beside a healthy app is swept by a plain install too, which changes nothing else.
        fs::create_dir_all(leftover.join("Contents/MacOS")).unwrap();
        let said = run_inner(&args("install"), &io(&home.0, NO_SERVER), &pin("1.0.0", &bytes), "macos").unwrap();
        assert!(said.contains("already installed"), "{said}");
        clean(&apps);
    }

    #[test]
    fn a_blocked_loop_in_a_folder_this_account_cant_change_says_what_to_do() {
        // (5) /Applications without write access: clear steps, nothing downloaded, quit or changed, no sudo.
        use std::os::unix::fs::PermissionsExt;
        let root = Stage::new(&std::env::temp_dir()).unwrap();
        let home = root.0.join("home");
        let sys_apps = root.0.join("system-applications");
        fs::create_dir_all(&home).unwrap();
        let app = bare_app(&sys_apps, Some("0.9.0"));
        quarantine(&hook(&app));
        let before = snapshot(&sys_apps);
        fs::set_permissions(&sys_apps, fs::Permissions::from_mode(0o555)).unwrap();
        let mut io = io(&home, NO_SERVER);
        io.env.insert("IMPECCABLE_TEST_SYSTEM_APPS".into(), sys_apps.to_string_lossy().into_owned());
        let err = run_inner(&args("install"), &io, &unmatched_pin("1.0.0"), "macos").unwrap_err();
        fs::set_permissions(&sys_apps, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(err.contains("permission denied") && err.contains("Delete") && err.contains("Finder") && err.contains("npx impeccable@latest loop install"), "{err}");
        assert!(!err.contains("download failed") && !err.to_lowercase().contains("sudo"), "{err}");
        assert_eq!(snapshot(&sys_apps), before);
        assert!(crate::loop_connect::blocked(&hook(&app)));
        assert!(!home.join("Applications").join(APP).exists(), "never a second copy in ~/Applications");
    }

    #[test]
    fn a_loop_that_wont_quit_is_left_running_with_its_app() {
        // (6) The blocked Loop is running and ignores the request to quit: it keeps running, its app is unchanged,
        // and the message names the command to run once it is quit.
        let source = Stage::new(&std::env::temp_dir()).unwrap();
        let home = Stage::new(&std::env::temp_dir()).unwrap();
        let bytes = fixture("1.0.0", &source.0);
        let pins = pin("1.0.0", &bytes);
        let (base, server) = serve(bytes.clone(), "1.0.0");
        let mut io = io(&home.0, &base);
        run_inner(&args("install"), &io, &pins, "macos").unwrap();
        server.join().unwrap();
        let apps = home.0.join("Applications");
        quarantine(&hook(&apps.join(APP)));
        let before = snapshot(&apps);
        // A Loop that won't quit: started with SIGTERM ignored, which exec keeps.
        let mut process = {
            use std::os::unix::process::CommandExt;
            let mut command = Command::new(apps.join(APP).join("Contents/MacOS/Impeccable Loop"));
            command.arg("60");
            // SAFETY: only async-signal-safe signal(2) between fork and exec.
            unsafe {
                command.pre_exec(|| {
                    libc::signal(libc::SIGTERM, libc::SIG_IGN);
                    Ok(())
                });
            }
            command.spawn().unwrap()
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while running_pids(&apps.join(APP)).unwrap().is_empty() && std::time::Instant::now() < deadline {
            thread::yield_now();
        }
        assert!(!running_pids(&apps.join(APP)).unwrap().is_empty());
        let (base, server) = serve(bytes, "1.0.0");
        io.env.insert("IMPECCABLE_DOWNLOAD_BASE".into(), base);
        let result = run_inner(&args("install"), &io, &pins, "macos");
        server.join().unwrap();
        let still_running = process.try_wait().unwrap().is_none();
        process.kill().unwrap();
        process.wait().unwrap();
        let err = result.unwrap_err();
        assert!(still_running, "the Loop that didn't quit is left running");
        assert_eq!(err, "Impeccable Loop didn't quit. Quit it yourself, then run npx impeccable@latest loop install again.");
        assert_eq!(snapshot(&apps), before);
        assert!(crate::loop_connect::blocked(&hook(&apps.join(APP))));
    }

    #[test]
    fn a_blocked_loop_is_never_reinstalled_beside_a_second_copy() {
        // Two copies (one per Applications folder) share a bundle id and fight over one Keychain item, which breaks
        // sign-in. A blocked copy with another beside it is reported, and neither is changed.
        let root = Stage::new(&std::env::temp_dir()).unwrap();
        let home = root.0.join("home");
        let sys_apps = root.0.join("system-applications");
        for (blocked_in_home, home_version, sys_version) in [(true, "1.0.0", "0.9.0"), (false, "0.9.0", "1.0.0"), (true, "1.0.0", "1.0.0")] {
            let _ = fs::remove_dir_all(&home);
            let _ = fs::remove_dir_all(&sys_apps);
            let user_app = bare_app(&home.join("Applications"), Some(home_version));
            let sys_app = bare_app(&sys_apps, Some(sys_version));
            quarantine(&hook(if blocked_in_home { &user_app } else { &sys_app }));
            let mut io = io(&home, NO_SERVER);
            io.env.insert("IMPECCABLE_TEST_SYSTEM_APPS".into(), sys_apps.to_string_lossy().into_owned());
            let (user_before, sys_before) = (snapshot(&home.join("Applications")), snapshot(&sys_apps));
            let err = run_inner(&args("install"), &io, &unmatched_pin("1.0.0"), "macos").unwrap_err();
            assert!(err.contains("two copies") && err.contains("Delete the copy you don't use"), "{err}");
            assert!(err.contains(&user_app.display().to_string()) && err.contains(&sys_app.display().to_string()), "{err}");
            assert_eq!(snapshot(&home.join("Applications")), user_before);
            assert_eq!(snapshot(&sys_apps), sys_before);
        }
        // Update never replaces one of two copies either, blocked or not.
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&sys_apps);
        let user_app = bare_app(&home.join("Applications"), Some("0.9.0"));
        let sys_app = bare_app(&sys_apps, Some("0.9.0"));
        let mut update_io = io(&home, NO_SERVER);
        update_io.env.insert("IMPECCABLE_TEST_SYSTEM_APPS".into(), sys_apps.to_string_lossy().into_owned());
        let err = run_inner(&args("update"), &update_io, &unmatched_pin("1.0.0"), "macos").unwrap_err();
        assert!(err.contains("two copies") && err.contains("npx impeccable@latest loop update") && !err.contains("blocking"), "{err}");
        assert!(err.contains(&user_app.display().to_string()) && err.contains(&sys_app.display().to_string()), "{err}");
        // A healthy copy in /Applications: install says it is installed and never puts a second one in ~/Applications.
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&sys_apps);
        fs::create_dir_all(&home).unwrap();
        bare_app(&sys_apps, Some("1.0.0"));
        let mut io = io(&home, NO_SERVER);
        io.env.insert("IMPECCABLE_TEST_SYSTEM_APPS".into(), sys_apps.to_string_lossy().into_owned());
        let said = run_inner(&args("install"), &io, &unmatched_pin("1.1.0"), "macos").unwrap();
        assert!(said.contains("already installed"), "{said}");
        assert!(!home.join("Applications").join(APP).exists());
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
        "Next: npx impeccable@latest loop connect, so your agents bring their questions to Loop.\n"
    );
    assert!(!home.join(".claude").exists() && !home.join(".codex").exists());
    // --connect tries at once, and a failure names how to finish (no Loop app in this home).
    assert_eq!(after_install(&mut io, true, crate::loop_connect::Taste::Ask), 1);
    let err = String::from_utf8_lossy(&cap.stderr.borrow()).into_owned();
    assert!(err.ends_with("Loop is installed. Run npx impeccable@latest loop connect again once that is sorted.\n"), "{err}");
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
