//! Loop pins are part of the verified engine, never read from the filesystem.
use impeccable_common::Io;
use semver::Version;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::Url;

const PINS: &str = include_str!("../loop-checksums.txt");
const BASE: &str = "https://github.com/pbakaus/impeccable/releases/download";
const APP: &str = "Impeccable Loop.app";
const USAGE: &str = "Usage: impeccable loop install [--version X.Y.Z] [--no-open] [--connect|--no-connect] [--taste|--no-taste]\n       impeccable loop update [--no-open]\n       impeccable loop connect [--agent claude|codex|antigravity] [--taste|--no-taste] [--json]\n       impeccable loop connect --upgrade|--check [--agent claude|codex|antigravity|cursor] [--json]\n       impeccable loop connect --mcp-only [--agent claude|codex|cursor|copilot|opencode|antigravity] [--json]\n       impeccable loop status [--json]\n       impeccable loop disconnect [--agent claude|codex|cursor|copilot|opencode|antigravity] [--remove-mcp] [--json]\n";

type Result<T> = std::result::Result<T, String>;

/// Off macOS, while sign-in is offered: what the agents keep without the app (REN-2886). The Loop page's address is
/// built from the account's own app (production and staging have one); else it is named.
/// macOS only; elsewhere, while sign-in is offered, the way on without the app (REN-2886): install, update, connect
/// and status all say it. The day's cached answer decides, never a wait on the network.
/// The way on is always named (captain-4, REN-2886): the public CLI keeps sign-in closed until launch, and a
/// person off macOS still needs the command. Closed, the line names only the command, with no account or Loop page.
fn platform(io: &Io, os: &str) -> Result<()> {
    let available = check_platform(os).and_then(|()| {
        if os != "macos" && !crate::loop_connect::helper_path(io, os).is_file()
            && !all_pins(PINS)?.keys().any(|name| artifact_version(name)
                .is_some_and(|v| *name == artifact(&v, os, platform_arch(os))))
        {
            Err(format!("Impeccable Loop for {} isn't released yet.", if os == "linux" { "Linux" } else { "Windows" }))
        } else { Ok(()) }
    });
    available.map_err(|e| {
        if impeccable_account::sign_in_offered_at_boot(io) {
            format!("{e}\n{}", mcp_only(io))
        } else {
            format!("{e}\n{}", mcp_only_closed(io))
        }
    })
}

/// Off macOS while sign-in is closed: the agents' tools without the app, and nothing about an account.
fn mcp_only_closed(io: &Io) -> String {
    let cmd = impeccable_account::cli_command(&io.env, "loop connect --mcp-only");
    format!("Your agents can still use Impeccable's tools here: `{cmd}`.")
}

fn mcp_only(io: &Io) -> String {
    let page = impeccable_account::config::Account::from_env(&io.env)
        .ok()
        .and_then(|a| impeccable_account::receipt::page(&a, "loop", None))
        .map_or("the Loop page in Impeccable's web app".to_string(), |url| format!("your Loop page ({url})"));
    let cmd = impeccable_account::cli_command(&io.env, "loop connect --mcp-only");
    format!("Your agents can still ask you questions here, and you answer them on {page}: `{cmd}`.")
}

pub(crate) fn current_os() -> String {
    TEST_OS
        .with(|s| s.borrow().clone())
        .unwrap_or_else(|| std::env::consts::OS.into())
}
thread_local! { static TEST_OS: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) }; }

fn platform_arch(os: &str) -> &str {
    if cfg!(test) && os == "windows" {
        "x86_64"
    } else {
        std::env::consts::ARCH
    }
}
fn check_platform(os: &str) -> Result<()> {
    if matches!(
        (os, platform_arch(os)),
        ("macos" | "linux", "x86_64" | "aarch64") | ("windows", "x86_64")
    ) {
        Ok(())
    } else {
        Err("Impeccable Loop is unavailable on this platform. Use npx impeccable loop connect --mcp-only.".into())
    }
}

pub(crate) fn data_home(io: &Io, os: &str) -> PathBuf {
    if os == "windows" {
        io.env("LOCALAPPDATA")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| io.home().unwrap_or_default().join("AppData/Local"))
    } else {
        io.env("XDG_DATA_HOME")
            .filter(|s| Path::new(s).is_absolute())
            .map(PathBuf::from)
            .unwrap_or_else(|| io.home().unwrap_or_default().join(".local/share"))
    }
}

pub(crate) fn app_path(io: &Io, os: &str) -> PathBuf {
    match os {
        "linux" => data_home(io, os).join("impeccable-loop"),
        "windows" => data_home(io, os).join("Programs/Impeccable Loop"),
        _ => io.home().unwrap_or_default().join("Applications").join(APP),
    }
}

fn artifact(version: &Version, os: &str, arch: &str) -> String {
    match os {
        "linux" => format!("impeccable-loop-{version}-linux-{arch}.tar.gz"),
        "windows" => format!("impeccable-loop-{version}-windows-x86_64.zip"),
        _ => format!("impeccable-loop-{version}.zip"),
    }
}

fn artifact_version(name: &str) -> Option<Version> {
    let raw = name.strip_prefix("impeccable-loop-")?;
    let raw = [
        "-linux-x86_64.tar.gz",
        "-linux-aarch64.tar.gz",
        "-windows-x86_64.zip",
        ".zip",
    ]
    .iter()
    .find_map(|suffix| raw.strip_suffix(suffix))?;
    Version::parse(raw).ok().filter(|v| v.to_string() == raw)
}

fn all_pins(text: &str) -> Result<BTreeMap<String, String>> {
    let mut pins = BTreeMap::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let f: Vec<_> = line.split_whitespace().collect();
        if f.len() != 2
            || f[0].len() != 64
            || !f[0].bytes().all(|b| b.is_ascii_hexdigit())
            || artifact_version(f[1]).is_none()
            || pins
                .insert(f[1].into(), f[0].to_ascii_lowercase())
                .is_some()
        {
            return Err("Invalid Loop checksum manifest.".into());
        }
    }
    Ok(pins)
}

fn parse_pins(text: &str) -> Result<BTreeMap<Version, String>> {
    Ok(all_pins(text)?
        .into_iter()
        .filter_map(|(name, digest)| {
            let version = artifact_version(&name)?;
            (name == artifact(&version, "macos", "")).then_some((version, digest))
        })
        .collect())
}

/// The configured base never carries a query; a redirect may (GitHub's release assets 302 to a signed
/// `?sp=…&sig=…` URL), and HTTPS is required either way.
fn secure_url(raw: &str, allow_query: bool) -> Result<Url> {
    let url = Url::parse(raw).map_err(|e| e.to_string())?;
    if !url.username().is_empty()
        || url.password().is_some()
        || (url.query().is_some() && !allow_query)
        || url.fragment().is_some()
    {
        return Err(
            "Loop download URL must not contain credentials, a query, or a fragment.".into(),
        );
    }
    if url.scheme() != "https"
        && !(url.scheme() == "http" && matches!(url.host_str(), Some("127.0.0.1" | "localhost")))
    {
        return Err(
            "Loop downloads require HTTPS (HTTP is allowed only on localhost or 127.0.0.1).".into(),
        );
    }
    Ok(url)
}

fn download(raw: &str, path: &Path, expected: &str) -> Result<()> {
    // Validate every redirect too: an HTTPS asset must never downgrade to HTTP.
    let mut url = secure_url(raw, false)?;
    let local_http = url.scheme() == "http";
    for _ in 0..10 {
        // The engine's shared builder: its trust store and the proxy variables
        // (#823), NO_PROXY matched per hop since a redirect can change host.
        let agent = impeccable_context::http::agent_builder(url.as_str())
            .redirects(0)
            .timeout(Duration::from_secs(300))
            .build();
        let response = agent
            .get(url.as_str())
            .call()
            .map_err(|e| format!("Loop download failed: {e}"))?;
        if (300..400).contains(&response.status()) {
            let location = response
                .header("Location")
                .ok_or("Loop download redirect has no Location.")?;
            let next = url.join(location).map_err(|e| e.to_string())?;
            secure_url(next.as_str(), true)?;
            if next.scheme() == "http" && !local_http {
                return Err("Loop download refused an insecure redirect.".into());
            }
            url = next;
            continue;
        }
        if response.status() != 200 {
            return Err(format!(
                "Loop download returned HTTP {}.",
                response.status()
            ));
        }
        let mut file = fs::File::create(path).map_err(|e| e.to_string())?;
        let mut reader = response.into_reader().take(1024 * 1024 * 1024 + 1);
        let mut hasher = Sha256::new();
        let mut total = 0u64;
        let mut buf = [0u8; 65536];
        loop {
            let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > 1024 * 1024 * 1024 {
                return Err("Loop download exceeds 1 GiB.".into());
            }
            hasher.update(&buf[..n]);
            file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        }
        if format!("{:x}", hasher.finalize()) != expected {
            return Err("Loop SHA-256 checksum mismatch; refusing to unzip.".into());
        }
        return Ok(());
    }
    Err("Too many Loop download redirects.".into())
}

struct Stage(PathBuf);
impl Stage {
    fn new(parent: &Path) -> Result<Self> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        // A counter as well as the clock: two stages made in the same tick must not share a name.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = parent.join(format!(
            ".impeccable-loop-{}-{stamp}-{n}",
            std::process::id()
        ));
        fs::create_dir(&path).map_err(|e| e.to_string())?;
        Ok(Self(path))
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn plist(app: &Path, key: &str) -> Result<String> {
    let out = Command::new("/usr/bin/plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("Cannot read Loop bundle's {key}."));
    }
    String::from_utf8(out.stdout)
        .map(|s| s.trim().to_string())
        .map_err(|e| e.to_string())
}

fn executable(app: &Path) -> Result<PathBuf> {
    let name = plist(app, "CFBundleExecutable")?;
    if name.is_empty() || Path::new(&name).components().count() != 1 || name == "." || name == ".."
    {
        return Err("Invalid Loop bundle executable.".into());
    }
    fs::canonicalize(app.join("Contents/MacOS").join(name)).map_err(|e| e.to_string())
}

const RUNNING: &str =
    "Impeccable Loop didn't quit. Quit it yourself, then run npx impeccable loop update again.";
/// How long `loop update` waits for a running Loop to quit.
const QUIT_WAIT: Duration = Duration::from_secs(10);

/// The pids whose executable is exactly this bundle's, never another app's: matched by
/// canonical path, not by name or bundle id (a development build shares the id).
fn running_pids(app: &Path) -> Result<Vec<i32>> {
    let exe = executable(app)?;
    let out = Command::new("/bin/ps")
        .args(["-axo", "pid=,comm="])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("Cannot check whether Loop is running; quit Loop and retry.".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let (pid, comm) = line.trim_start().split_once(char::is_whitespace)?;
            let path = fs::canonicalize(comm.trim()).ok()?;
            (path == exe).then(|| pid.parse().ok()).flatten()
        })
        .collect())
}

/// Ask a running Loop to quit (SIGTERM to this bundle's processes only) and wait up to
/// `wait` for them to exit. One that is still running keeps today's refusal.
fn quit_running(app: &Path, wait: Duration) -> Result<()> {
    #[cfg(unix)]
    let signal = libc::SIGTERM;
    #[cfg(not(unix))]
    let signal = 0;
    quit_running_with(app, wait, signal)
}

/// [`quit_running`] with the signal as a parameter, so a test can stand in for a Loop
/// that ignores it (signal 0 delivers nothing).
fn quit_running_with(app: &Path, wait: Duration, signal: i32) -> Result<()> {
    let pids = running_pids(app)?;
    if pids.is_empty() {
        return Ok(());
    }
    for &pid in &pids {
        #[cfg(unix)]
        // SAFETY: a plain signal to a pid this bundle's executable owns.
        unsafe {
            libc::kill(pid, signal);
        }
    }
    let deadline = std::time::Instant::now() + wait;
    loop {
        if running_pids(app)?.is_empty() {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            return Err(RUNNING.into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Only the installed executable is stopped; helpers and other builds stay running.
fn quit_portable(app: &Path, os: &str, wait: Duration) -> Result<()> {
    let name = if os == "windows" {
        "impeccable-loop.exe"
    } else {
        "impeccable-loop"
    };
    #[cfg(target_os = "linux")]
    {
        let exe = fs::canonicalize(app.join(name)).map_err(|e| e.to_string())?;
        let pids = portable_pids(&exe)?;
        for &pid in &pids {
            // Recheck the executable immediately before signalling: a PID may have exited.
            if fs::canonicalize(format!("/proc/{pid}/exe")).ok().as_ref() == Some(&exe) {
                // SAFETY: SIGTERM to a process whose executable we just matched by full path.
                if unsafe { libc::kill(pid, libc::SIGTERM) } != 0
                    && std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
                {
                    return Err(RUNNING.into());
                }
            }
        }
        let deadline = std::time::Instant::now() + wait;
        loop {
            // exit_mm releases /proc/<pid>/exe before exit_notify makes the process
            // waitable. Keep following the PIDs we signalled through that interval,
            // rather than mistaking a disappearing image link for a completed exit.
            let mut exiting = false;
            for &pid in &pids {
                exiting |= portable_process_running(pid)?;
            }
            if !exiting && portable_pids(&exe)?.is_empty() {
                break;
            }
            if std::time::Instant::now() >= deadline {
                return Err(RUNNING.into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    #[cfg(target_os = "windows")]
    {
        // Request a normal window close and wait; a tray app that declines keeps its
        // install intact and asks the person to quit it. Never force-kill an app's work.
        let script = r#"
$ErrorActionPreference = 'Stop'
$target = $env:IMPECCABLE_LOOP_EXE
Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq $target } | ForEach-Object {
    $process = Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue
    if ($null -ne $process -and $process.MainModule.FileName -eq $target) {
        if (-not $process.CloseMainWindow()) { exit 1 }
        if (-not $process.WaitForExit([int]$env:IMPECCABLE_LOOP_QUIT_MS)) { exit 1 }
    }
}
"#;
        let exe = fs::canonicalize(app.join(name)).map_err(|e| e.to_string())?;
        let path = exe.display().to_string();
        let path = if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{rest}")
        } else {
            path.strip_prefix(r"\\?\").unwrap_or(&path).to_string()
        };
        let status = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("IMPECCABLE_LOOP_EXE", path)
            .env(
                "IMPECCABLE_LOOP_QUIT_MS",
                wait.as_millis().min(i32::MAX as u128).to_string(),
            )
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|e| format!("Cannot ask Loop to quit: {e}"))?;
        if !status.success() {
            return Err(RUNNING.into());
        }
    }
    // Other hosts only reach portable installs through the foreign-platform fixture seam.
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    let _ = (app, name, wait);
    Ok(())
}

#[cfg(target_os = "linux")]
fn portable_pids(exe: &Path) -> Result<Vec<i32>> {
    let entries =
        fs::read_dir("/proc").map_err(|e| format!("Cannot check whether Loop is running: {e}"))?;
    Ok(entries
        .flatten()
        .filter_map(|entry| {
            let pid = entry.file_name().to_str()?.parse::<i32>().ok()?;
            (fs::canonicalize(entry.path().join("exe")).ok().as_deref() == Some(exe)).then_some(pid)
        })
        .collect())
}

#[cfg(target_os = "linux")]
fn portable_process_running(pid: i32) -> Result<bool> {
    let stat = match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => stat,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("Cannot check whether Loop has quit: {e}")),
    };
    // comm is parenthesized and may itself contain spaces or parentheses.
    let state = stat
        .rsplit_once(") ")
        .and_then(|(_, fields)| fields.split_whitespace().next())
        .ok_or("Cannot read Loop's process state; quit Loop and retry.")?;
    // Zombies have completed execution but can remain until their parent reaps them.
    Ok(!matches!(state, "Z" | "X"))
}

fn swap(staged: &Path, app: &Path, backup: &Path, update: bool) -> Result<()> {
    if update {
        fs::rename(app, backup).map_err(|e| format!("Cannot move old Loop aside: {e}"))?;
    }
    if let Err(e) = fs::rename(staged, app) {
        if update {
            fs::rename(backup, app).map_err(|restore| {
                format!(
                    "Loop swap failed ({e}); restore failed ({restore}). Old app is at {}.",
                    backup.display()
                )
            })?;
        }
        return Err(format!("Loop swap failed; old app restored: {e}"));
    }
    if update {
        fs::remove_dir_all(backup).map_err(|e| {
            format!(
                "Loop installed, but cannot remove backup {}: {e}",
                backup.display()
            )
        })?;
    }
    Ok(())
}

pub(crate) fn run(args: &[String], io: &mut Io) -> i32 {
    run_on(args, io, std::env::consts::OS)
}

/// `run` on a given OS, so the commands people type are testable off macOS.
fn run_on(args: &[String], io: &mut Io, os: &str) -> i32 {
    let previous = TEST_OS.with(|s| s.replace(Some(os.into())));
    let result = run_on_inner(args, io, os, PINS);
    TEST_OS.with(|s| s.replace(previous));
    result
}
fn run_on_inner(args: &[String], io: &mut Io, os: &str, manifest: &str) -> i32 {
    use crate::loop_connect::Taste;
    if args.first().map(String::as_str) == Some("listen") {
        return crate::loop_listen::run(&args[1..], io);
    }
    if args.iter().any(|a| a == "--upgrade" || a == "--check") {
        return run_upgrade(args, io, os);
    }
    if args.iter().any(|a| a == "--mcp-only") {
        return run_mcp_only(args, io);
    }
    // `--taste` / `--no-taste` answer connect's taste question ahead of time.
    let (taste_yes, taste_no) = (
        args.iter().any(|a| a == "--taste"),
        args.iter().any(|a| a == "--no-taste"),
    );
    let verb = args.first().map(String::as_str);
    if (taste_yes || taste_no)
        && ((taste_yes && taste_no) || !matches!(verb, Some("connect" | "install")))
    {
        io.err(&format!("--taste and --no-taste go with loop connect or loop install, one at a time.\n{USAGE}"));
        return 1;
    }
    let taste = if taste_yes {
        Taste::Yes
    } else if taste_no {
        Taste::No
    } else {
        Taste::Ask
    };
    let args: Vec<String> = args
        .iter()
        .filter(|a| *a != "--taste" && *a != "--no-taste")
        .cloned()
        .collect();
    let args = args.as_slice();
    if args.first().map(String::as_str) == Some("disconnect") {
        return run_disconnect(args, io, os);
    }
    // The JSON forms answer one object on stdout whatever happened, for Loop's own UI.
    if args.iter().any(|a| a == "--json") {
        if let Some(code) = run_json(args, io, os, taste) {
            return code;
        }
    }
    // `--connect` / `--no-connect` belong to this wrapper: install itself never changes.
    let wants = |flag: &str| args.iter().any(|a| a == flag);
    let (connect, no_connect) = (wants("--connect"), wants("--no-connect"));
    let install = args.first().is_some_and(|a| a == "install");
    if (connect || no_connect) && (!install || (connect && no_connect)) {
        io.err(&format!("--connect and --no-connect go with loop install, one at a time.\n{USAGE}"));
        return 1;
    }
    let inner: Vec<String> = args
        .iter()
        .filter(|a| *a != "--connect" && *a != "--no-connect")
        .cloned()
        .collect();
    let connect_args = match inner.as_slice() {
        [c] if c == "connect" => Some(None),
        [c, a, h] if c == "connect" && a == "--agent" => Some(Some(h.as_str())),
        _ => None,
    };
    if let Some(only) = connect_args {
        let (result, connected) = match platform(io, os) {
            Ok(()) => crate::loop_connect::connect_text(io, only),
            Err(e) => (Err(e), Vec::new()),
        };
        return connect_then_taste(io, result, &connected, taste, "");
    }
    let update = args.first().is_some_and(|a| a == "update");
    match run_inner(&inner, io, manifest, os) {
        Ok(message) => {
            io.out(&message);
            if install && !no_connect {
                return after_install(io, connect, taste);
            }
            if update {
                let (upgraded, err) = crate::loop_connect::upgrade_after_update(io);
                if !upgraded.is_empty() {
                    io.out(&upgraded);
                }
                if let Some(e) = err {
                    io.err(&format!("{}\n", e.trim_end()));
                    return 1;
                }
            }
            0
        }
        Err(e) => {
            io.err(&format!("{e}\n"));
            1
        }
    }
}

/// `loop connect --upgrade|--check [--agent claude|codex|antigravity|cursor] [--json]`:
/// upgrade-only pass (or read-only check when `--check` is present) over every config
/// folder that already carries Loop hooks, reporting per folder what hooks it had, what
/// hooks it added (or would add), and whether it was skipped, plus this CLI's version.
fn run_upgrade(args: &[String], io: &mut Io, os: &str) -> i32 {
    let json = args.iter().any(|a| a == "--json");
    let check_only = args.iter().any(|a| a == "--check");
    let version = crate::loop_connect::cli_version(io);
    let rest: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--upgrade" && *a != "--check" && *a != "--json")
        .collect();
    let only = match rest.as_slice() {
        ["connect"] => None,
        ["connect", "--agent", h] => Some(*h),
        _ => {
            let e = format!(
                "--upgrade and --check go with loop connect [--agent claude|codex|antigravity|cursor] [--json], and nothing else.\n{USAGE}"
            );
            if json {
                io.out(&format!(
                    "{}\n",
                    serde_json::json!({
                        "ok": false,
                        "cliVersion": version,
                        "error": e.trim_end(),
                    })
                ));
            } else {
                io.err(&e);
            }
            return 1;
        }
    };
    if let Err(e) = platform(io, os) {
        if json {
            io.out(&format!(
                "{}\n",
                serde_json::json!({
                    "ok": false,
                    "cliVersion": version,
                    "error": e,
                })
            ));
        } else {
            io.err(&format!("{e}\n"));
        }
        return 1;
    }
    if json {
        let (value, ok) = crate::loop_connect::upgrade_json(io, only, check_only);
        io.out(&format!("{value}\n"));
        return if ok { 0 } else { 1 };
    }
    match crate::loop_connect::upgrade_text(io, only, check_only) {
        Ok(message) => {
            io.out(&message);
            0
        }
        Err(e) => {
            io.err(&format!("{e}\n"));
            1
        }
    }
}

/// `loop connect --mcp-only [--agent claude|codex|cursor|copilot|opencode|antigravity] [--json]`: the MCP server alone, on any
/// OS and without the Loop app, so no platform check, no hooks and no taste offer.
fn run_mcp_only(args: &[String], io: &mut Io) -> i32 {
    let json = args.iter().any(|a| a == "--json");
    let rest: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--mcp-only" && *a != "--json")
        .collect();
    let only = match rest.as_slice() {
        ["connect"] => None,
        ["connect", "--agent", h] => Some(*h),
        _ => {
            let e = format!("--mcp-only goes with loop connect [--agent claude|codex|cursor|copilot|opencode|antigravity] [--json], and nothing else.\n{USAGE}");
            if json {
                io.out(&format!("{}\n", serde_json::json!({ "ok": false, "error": e.trim_end() })));
            } else {
                io.err(&e);
            }
            return 1;
        }
    };
    let (result, value, ok) = crate::loop_connect::connect_mcp(io, only);
    if json {
        io.out(&format!("{value}\n"));
        return if ok { 0 } else { 1 };
    }
    match result {
        Ok(message) => {
            io.out(&message);
            0
        }
        Err(e) => {
            io.err(&format!("{e}\n"));
            1
        }
    }
}

/// `loop disconnect [--agent claude|codex|cursor|copilot|opencode|antigravity] [--remove-mcp] [--json]`:
/// disconnect one harness or all harnesses, optionally removing CLI-registered
/// Impeccable MCP servers too, with structured JSON output for Loop's UI.
fn run_disconnect(args: &[String], io: &mut Io, os: &str) -> i32 {
    let json = args.iter().any(|a| a == "--json");
    let mut only: Option<&str> = None;
    let mut remove_mcp = false;
    let mut idx = 1usize;
    let usage_err = |io: &mut Io, msg: &str| -> i32 {
        let e = format!("{msg}\n{USAGE}");
        if json {
            io.out(&format!(
                "{}\n",
                serde_json::json!({ "ok": false, "error": e.trim_end(), "agents": [] })
            ));
        } else {
            io.err(&e);
        }
        1
    };
    while idx < args.len() {
        match args[idx].as_str() {
            "--json" => idx += 1,
            "--remove-mcp" => {
                remove_mcp = true;
                idx += 1;
            }
            "--agent" => {
                if only.is_some() {
                    return usage_err(io, "--agent may only be passed once to loop disconnect.");
                }
                let Some(h) = args.get(idx + 1) else {
                    return usage_err(io, "--agent needs a harness name.");
                };
                only = Some(h.as_str());
                idx += 2;
            }
            other => {
                return usage_err(io, &format!("Unknown argument for loop disconnect: {other}"));
            }
        }
    }
    if let Err(e) = check_platform(os) {
        if json {
            io.out(&format!(
                "{}\n",
                serde_json::json!({ "ok": false, "error": e, "agents": [] })
            ));
        } else {
            io.err(&format!("{e}\n"));
        }
        return 1;
    }
    if json {
        let (value, ok) = crate::loop_connect::disconnect_json(io, only, remove_mcp);
        io.out(&format!("{value}\n"));
        return if ok { 0 } else { 1 };
    }
    match crate::loop_connect::disconnect_text(io, only, remove_mcp) {
        Ok(message) => {
            io.out(&message);
            0
        }
        Err(e) => {
            io.err(&format!("{e}\n"));
            1
        }
    }
}

/// The step after a fresh install: connect the agents. `--connect` does it outright; a
/// person at a terminal is asked once (Enter means yes); anything else (an agent, a
/// script, a pipe) gets the one command to run next and nothing is changed.
fn after_install(io: &mut Io, connect: bool, taste: crate::loop_connect::Taste) -> i32 {
    use std::io::IsTerminal;
    let ask = !connect && io.stdin_is_tty && std::io::stdout().is_terminal();
    let yes = connect || (ask && {
        io.out("Connect Claude Code and Codex to Loop now? [Y/n] ");
        let _ = std::io::Write::flush(&mut io.stdout);
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)
            .is_ok_and(|n| connect_answer(n, &line))
    });
    let connect_cmd = impeccable_account::cli_command(&io.env, "loop connect");
    if !yes {
        io.out(&format!("Next: {connect_cmd}, so your agents bring their questions to Loop.\n"));
        return 0;
    }
    let (result, connected) = crate::loop_connect::connect_text(io, None);
    // Loop itself is installed; say how to finish rather than failing the install.
    let finish = format!("Loop is installed. Run {connect_cmd} again once that is sorted.\n");
    connect_then_taste(io, result, &connected, taste, &finish)
}

/// Print a text connect's report, then make the taste offer to the agents it
/// connected, which still happens when another agent failed. `on_error` follows the
/// error. The exit code is the connect's.
fn connect_then_taste(
    io: &mut Io,
    result: Result<String>,
    connected: &[String],
    taste: crate::loop_connect::Taste,
    on_error: &str,
) -> i32 {
    let code = match result {
        Ok(message) => {
            io.out(&message);
            0
        }
        Err(e) => {
            io.err(&format!("{e}\n{on_error}"));
            1
        }
    };
    if !connected.is_empty() {
        let (lines, _) = crate::loop_connect::offer_taste(io, connected, taste);
        io.out(&lines);
    }
    code
}

/// What the Loop step ended with, for the closing summary of the sign-in it followed.
static LAST_LOOP: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
fn set_last_loop(said: String) {
    if let Ok(mut s) = LAST_LOOP.lock() {
        *s = Some(said);
    }
}
pub(crate) fn last_loop() -> Option<String> {
    LAST_LOOP.lock().ok().and_then(|s| s.clone())
}

/// After a successful `impeccable login`: when Loop is on this Mac and an agent here is
/// not connected to it yet, offer that step, so Loop never needs a door of its own. A
/// person at a terminal is asked once (Enter means yes); anything else gets one sentence
/// and nothing is changed. The sign-in already succeeded, so nothing here fails it.
pub(crate) fn after_login(io: &mut Io) {
    use std::io::IsTerminal;
    // A sign-in kept in its own Impeccable home never offers to point this machine's agents at
    // that home's binary; `add_mcp` already told the person why.
    if crate::install_sign_in::own_home(&io.env) {
        return;
    }
    if check_platform(std::env::consts::OS).is_err() {
        return;
    }
    let Ok(status) = crate::loop_connect::status(io) else {
        return;
    };
    if status["loop"]["installed"] != true {
        return;
    }
    let waiting: Vec<&str> = status["agents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["detected"] == true && a["supported"] != false && !crate::loop_connect::agent_connected(a))
        .filter_map(|a| a["label"].as_str())
        .collect();
    if waiting.is_empty() {
        return;
    }
    let names = waiting.join(" and ");
    // A sign-in other than production's names its account, so a staging test never connects real agents unawares.
    let to = impeccable_account::config::Account::from_env(&io.env)
        .ok()
        .filter(|a| a.issuer != impeccable_account::config::DEFAULT_ACCOUNT_URL)
        .map(|a| format!(" to {}", a.display_name()))
        .unwrap_or_default();
    let connect_cmd = impeccable_account::cli_command(&io.env, "loop connect");
    if let Some(mut steps) = impeccable_common::steps::Steps::new(io) {
        // Install's own choice: Enter takes the first option, as the plain question's Enter did.
        // The account after a separator: a sign-in other than production's says which, never as part of the sentence.
        let connect_hint = match to.strip_prefix(" to ") {
            Some(account) => format!("their questions reach you in Loop · {account}"),
            None => "their questions reach you in Loop".to_string(),
        };
        let later_hint = format!("later: {connect_cmd}");
        let options = [("Connect them", Some(connect_hint.as_str())), ("Not now", Some(later_hint.as_str()))];
        let pick = steps.choose(io, &format!("Connect {names} to Loop?"), &options, 0).unwrap_or(1);
        if pick != 0 {
            set_last_loop(format!("not connected yet: {connect_cmd}"));
            return;
        }
        // No spinner here: connecting may start an agent's own browser sign-in, which writes to the terminal itself.
        let (result, connected) = crate::loop_connect::connect_text(io, None);
        match result {
            Ok(message) => {
                steps.done(io, &format!("Connected {names} to Loop"), &[]);
                steps.details(io, &message.lines().map(str::to_string).collect::<Vec<_>>());
                set_last_loop(format!("{names} connected"));
            }
            Err(e) => {
                // The report is a line per agent: each its own line under the heading, never one run-on sentence.
                let mut lines: Vec<String> = e.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
                if !connected.is_empty() {
                    let ok_names = connected
                        .iter()
                        .map(|h| crate::loop_connect::label(h))
                        .collect::<Vec<_>>()
                        .join(" and ");
                    steps.done(io, &format!("Connected {ok_names} to Loop (some agents skipped)"), &[]);
                    steps.details(io, &lines);
                    set_last_loop(format!("{ok_names} connected; finish the rest with {connect_cmd}"));
                } else {
                    lines.push(format!("You're signed in. Run {connect_cmd} again once that is sorted."));
                    steps.failed(io, "Couldn't connect to Loop", &lines.iter().map(String::as_str).collect::<Vec<_>>());
                    set_last_loop(format!("not connected yet: {connect_cmd}"));
                }
            }
        }
        if !connected.is_empty() {
            let err = std::mem::replace(&mut io.stderr, Box::new(std::io::sink()));
            let out = std::mem::replace(&mut io.stdout, err);
            let (lines, _) = crate::loop_connect::offer_taste(io, &connected, crate::loop_connect::Taste::Ask);
            io.stderr = std::mem::replace(&mut io.stdout, out);
            if !lines.is_empty() {
                steps.details(io, &lines.lines().map(str::to_string).collect::<Vec<_>>());
            }
        }
        return;
    }
    if !(io.stdin_is_tty && std::io::stdout().is_terminal()) {
        // Said once: login's closing setup lines leave out a Next naming the same command.
        impeccable_account::setup_status::note_named_loop_connect();
        io.err(&format!(
            "Loop is installed. Connect {names} to it: {connect_cmd}\n"
        ));
        return;
    }
    // Set apart, and plain about what Enter does.
    io.err(&format!("\nLoop is installed. Connect {names} to it, so their questions reach you in Loop?\nEnter connects them{to}; n skips. [Y/n] "));
    let _ = std::io::Write::flush(&mut io.stderr);
    let mut line = String::new();
    let yes = std::io::stdin()
        .read_line(&mut line)
        .is_ok_and(|n| connect_answer(n, &line));
    if !yes {
        io.err(&format!("Later: {connect_cmd}\n"));
        return;
    }
    // As `loop connect` does: the agents this run connected are offered the taste block.
    let (result, connected) = crate::loop_connect::connect_text(io, None);
    match result {
        Ok(message) => io.err(&message),
        Err(e) => io.err(&format!(
            "{e}\nYou're signed in. Run {connect_cmd} again once that is sorted.\n"
        )),
    }
    if !connected.is_empty() {
        // offer_taste asks on stdout; login keeps stdout for the sign-in link, so its
        // question goes to stderr with the rest of login's words.
        let err = std::mem::replace(&mut io.stderr, Box::new(std::io::sink()));
        let out = std::mem::replace(&mut io.stdout, err);
        let (lines, _) = crate::loop_connect::offer_taste(io, &connected, crate::loop_connect::Taste::Ask);
        io.stderr = std::mem::replace(&mut io.stdout, out);
        io.err(&lines);
    }
}

fn connect_answer(bytes_read: usize, line: &str) -> bool {
    bytes_read > 0
        && matches!(line.trim().to_ascii_lowercase().as_str(), "" | "y" | "yes")
}

/// `loop status --json` and `loop connect [--agent claude|codex|antigravity] --json`. `None` when
/// the arguments are not one of those, so usage errors read as usual.
fn run_json(
    args: &[String],
    io: &mut Io,
    os: &str,
    taste: crate::loop_connect::Taste,
) -> Option<i32> {
    let rest: Vec<&str> = args[1..]
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--json")
        .collect();
    // Off macOS, the same error as the text form: while sign-in is offered it names connect --mcp-only (REN-2886).
    let off_mac = platform(io, os).err();
    let (value, ok) = match (args.first().map(String::as_str), rest.as_slice()) {
        _ if off_mac.is_some() => (serde_json::json!({ "ok": false, "error": off_mac }), false),
        (Some("status"), []) => match crate::loop_connect::status(io) {
            Ok(v) => (v, true),
            Err(e) => (serde_json::json!({ "ok": false, "error": e }), false),
        },
        (Some("connect"), []) => with_taste(io, None, taste),
        (Some("connect"), ["--agent", agent]) => with_taste(io, Some(agent), taste),
        _ => return None,
    };
    io.out(&format!("{value}\n"));
    Some(if ok { 0 } else { 1 })
}

/// `connect --json`: never asks, so the taste block is added or removed only with
/// `--taste` or `--no-taste`. `taste`, present only when a rule file was touched or
/// asked about, lists what happened to each.
fn with_taste(
    io: &mut Io,
    only: Option<&str>,
    taste: crate::loop_connect::Taste,
) -> (serde_json::Value, bool) {
    use crate::loop_connect::Taste;
    let taste = if taste == Taste::Ask { Taste::Skip } else { taste };
    let (mut value, ok) = crate::loop_connect::connect_json(io, only);
    // Only the agents this run connected.
    let connected: Vec<String> = value["agents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["result"] == "connected" && a["mode"] != "mcp_only")
        .filter_map(|a| a["agent"].as_str().map(str::to_owned))
        .collect();
    let rows = if connected.is_empty() {
        Vec::new()
    } else {
        crate::loop_connect::offer_taste(io, &connected, taste).1
    };
    if !rows.is_empty() {
        value["taste"] = serde_json::Value::Array(rows);
    }
    (value, ok)
}

/// Loop's app in ~/Applications, when it is installed.
pub(crate) fn installed_app(io: &Io) -> Option<std::path::PathBuf> {
    Some(app_path(io, &current_os())).filter(|app| app.exists())
}

/// `loop install` with Loop already there: nothing to do, so it succeeds, and opens the
/// app as an install would (unless `--no-open`).
/// Opens the installed app (unless `--no-open`). Called only under the install lock, so
/// it never restarts a Loop an update is quitting or replacing. A launch that fails
/// still leaves the install fine, so it is reported, not returned as an error.
fn already_installed(app: &Path, no_open: bool, env: &std::collections::HashMap<String, String>) -> Result<String> {
    let update_cmd = impeccable_account::cli_command(env, "loop update");
    let mut out = format!("Loop is already installed. To get the newest: {update_cmd}.\n");
    if !no_open {
        let opened = Command::new("/usr/bin/open").arg(app).status();
        if !opened.as_ref().is_ok_and(|s| s.success()) {
            let why = match opened {
                Ok(s) => format!("open exited with {s}"),
                Err(e) => e.to_string(),
            };
            out.push_str(&format!(
                "Couldn't open Loop ({why}). Open it from {}.\n",
                app.display()
            ));
        }
    }
    Ok(out)
}

/// One Loop install or update at a time, on ~/Applications itself. flock is released
/// automatically on process exit, including a crash.
fn install_lock(apps: &Path) -> Result<fs::File> {
    let lock = fs::File::open(apps).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        // A short wait: a lock released a moment ago can still be held by a process
        // that is starting up and hasn't yet dropped the descriptors it inherited.
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        // SAFETY: flock on a descriptor this function owns; released when the file drops.
        while unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            if std::time::Instant::now() >= deadline {
                return Err("Another Loop install or update is in progress.".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    Ok(lock)
}

fn run_inner(args: &[String], io: &Io, manifest: &str, os: &str) -> Result<String> {
    // Arguments first, so usage and its errors read the same on every OS (the oracle records them).
    if args.first().is_some_and(|s| s == "--help" || s == "-h") {
        return Ok(USAGE.into());
    }
    match args.first().map(String::as_str) {
        Some("connect") if args.len() == 1 => {
            platform(io, os)?;
            return crate::loop_connect::connect(io);
        }
        Some("status") if args.len() == 1 => {
            platform(io, os)?;
            return crate::loop_connect::status(io)
                .map(|v| crate::loop_connect::status_text(&v, &io.env));
        }
        Some("connect") if args.len() == 3 && args[1] == "--agent" => {
            platform(io, os)?;
            return crate::loop_connect::connect_only(io, Some(&args[2]));
        }
        Some("disconnect") if args.len() == 1 => {
            check_platform(os)?;
            return crate::loop_connect::disconnect(io);
        }
        _ => {}
    }
    let update = match args.first().map(String::as_str) {
        Some("install") => false,
        Some("update") => true,
        _ => return Err(USAGE.trim_end().into()),
    };
    let mut requested = None;
    let mut no_open = false;
    let mut rest = args[1..].iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--no-open" => no_open = true,
            "--version" if !update && requested.is_none() => {
                requested = Some(
                    Version::parse(rest.next().ok_or("--version needs X.Y.Z.")?)
                        .map_err(|_| "Invalid Loop version.")?,
                )
            }
            _ => return Err(format!("Unknown Loop argument: {arg}\n{USAGE}")),
        }
    }
    if os == "macos" { platform(io, os)?; } else { check_platform(os)?; }
    if os != "macos" {
        return install_portable(io, manifest, os, requested.as_ref(), update, no_open);
    }
    if !update {
        if let Some(app) = installed_app(io) {
            let _lock = install_lock(app.parent().unwrap_or(&app))?;
            return already_installed(&app, no_open, &io.env);
        }
    }
    let pins = parse_pins(manifest)?;
    let version = requested
        .as_ref()
        .or_else(|| pins.last_key_value().map(|(v, _)| v))
        .ok_or(
            "No Loop release is pinned in this engine. Update the Impeccable CLI and try again.",
        )?;
    let digest = pins.get(version).ok_or_else(|| {
        format!("No checksum pinned for Loop {version}; refusing the unverified download.")
    })?;
    let apps = io.home().ok_or("HOME is not set.")?.join("Applications");
    fs::create_dir_all(&apps).map_err(|e| e.to_string())?;
    let _lock = install_lock(&apps)?;
    // Under the lock no other run is staging, so any stage folder left here is from a run that crashed.
    for entry in fs::read_dir(&apps).map_err(|e| e.to_string())?.flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(".impeccable-loop-")
            && entry.file_name() != ".impeccable-loop-previous.app"
            && entry.path().is_dir()
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    let app = apps.join(APP);
    let backup = apps.join(".impeccable-loop-previous.app");
    if backup.exists() {
        if !app.exists() {
            fs::rename(&backup, &app).map_err(|e| format!("Cannot recover previous Loop: {e}"))?;
        } else {
            fs::remove_dir_all(&backup).map_err(|e| e.to_string())?;
        }
    }
    if app.exists() && !update {
        return already_installed(&app, no_open, &io.env);
    }
    if !app.exists() && update {
        let install_cmd = impeccable_account::cli_command(&io.env, "loop install");
        return Err(format!("Loop is not installed. Use {install_cmd}."));
    }
    // macOS refuses a quarantined Loop; a fresh copy of the same release carries no flag.
    let helper = |app: &Path| app.join("Contents/MacOS/loop-hook");
    let was_blocked = update && crate::loop_connect::blocked(&helper(&app));
    if update {
        let installed = plist(&app, "CFBundleShortVersionString")?;
        if installed == version.to_string() && !was_blocked {
            return Ok(format!("Loop {version} is already current.\n"));
        }
        // Never replace a newer build (a local or later one) with an older pinned release.
        if Version::parse(&installed).is_ok_and(|v| v > *version) {
            return Ok(format!(
                "Loop {installed} is newer than the newest pinned release ({version}); nothing to update.\n"
            ));
        }
        // A running Loop is asked to quit only once the new build is downloaded and
        // verified, just before the swap, so a failed download leaves it running.
    }
    let base = io
        .env("IMPECCABLE_DOWNLOAD_BASE")
        .filter(|s| !s.is_empty())
        .unwrap_or(BASE);
    secure_url(base, false)?;
    let stage = Stage::new(&apps)?;
    let zip = stage.0.join("loop.zip");
    download(
        &format!(
            "{}/loop-v{version}/impeccable-loop-{version}.zip",
            base.trim_end_matches('/')
        ),
        &zip,
        digest,
    )?;
    let unpacked = stage.0.join("unpacked");
    let status = Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(&zip)
        .arg(&unpacked)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("Cannot unzip Loop release.".into());
    }
    let staged = unpacked.join(APP);
    executable(&staged)?;
    if plist(&staged, "CFBundleShortVersionString")? != version.to_string() {
        return Err("Loop bundle version does not match its release.".into());
    }
    if update {
        quit_running(&app, QUIT_WAIT).map_err(|e| {
            if e == RUNNING {
                let update_cmd = impeccable_account::cli_command(&io.env, "loop update");
                format!("Impeccable Loop didn't quit. Quit it yourself, then run {update_cmd} again.")
            } else {
                e
            }
        })?;
    }
    swap(&staged, &app, &backup, update)?;
    if crate::loop_connect::blocked(&helper(&app)) {
        return Err(format!(
            "Loop {version} is installed, but macOS is still blocking it, so your agents won't wake."
        ));
    }
    if !no_open {
        let status = Command::new("/usr/bin/open")
            .arg(&app)
            .status()
            .map_err(|e| format!("Loop installed, but could not open: {e}"))?;
        if !status.success() {
            return Err("Loop installed, but could not open. Open it from ~/Applications.".into());
        }
    }
    Ok(format!(
        "{} Loop {version} in {}.\n",
        if was_blocked {
            "Reinstalled"
        } else if update {
            "Updated"
        } else {
            "Installed"
        },
        app.display()
    ))
}

fn install_portable(
    io: &Io,
    manifest: &str,
    os: &str,
    requested: Option<&Version>,
    update: bool,
    no_open: bool,
) -> Result<String> {
    let pins = all_pins(manifest)?;
    let candidates: BTreeMap<_, _> = pins
        .iter()
        .filter_map(|(name, digest)| {
            let v = artifact_version(name)?;
            (*name == artifact(&v, os, platform_arch(os))).then_some((v, (name, digest)))
        })
        .collect();
    if candidates.is_empty() {
        let why = format!(
            "Impeccable Loop for {} isn't released yet.",
            if os == "linux" { "Linux" } else { "Windows" }
        );
        return Err(format!(
            "{why}\n{}",
            if impeccable_account::sign_in_offered_at_boot(io) {
                mcp_only(io)
            } else {
                mcp_only_closed(io)
            }
        ));
    }
    let version = requested
        .or_else(|| candidates.last_key_value().map(|(v, _)| v))
        .unwrap();
    let (name, digest) = candidates.get(version).ok_or_else(|| {
        format!("No checksum pinned for Loop {version}; refusing the unverified download.")
    })?;
    let app = app_path(io, os);
    let parent = app.parent().ok_or("Invalid Loop install path.")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(parent.join(".impeccable-loop.lock"))
        .map_err(|e| e.to_string())?;
    lock.try_lock()
        .map_err(|_| "Another Loop install or update is in progress.")?;
    let backup = parent.join(".impeccable-loop-previous");
    if backup.exists() {
        if app.exists() {
            fs::remove_dir_all(&backup)
        } else {
            fs::rename(&backup, &app)
        }
        .map_err(|e| e.to_string())?;
    }
    let launch = || -> Result<()> {
        if !no_open {
            Command::new(app.join(if os == "windows" {
                "impeccable-loop.exe"
            } else {
                "impeccable-loop"
            }))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("Loop installed, but could not open: {e}"))?;
        }
        Ok(())
    };
    if app.exists() && !update {
        launch()?;
        return Ok(format!(
            "Loop is already installed. To get the newest: {}.\n",
            impeccable_account::cli_command(&io.env, "loop update")
        ));
    }
    if update && !app.exists() {
        return Err(format!(
            "Loop is not installed. Use {}.",
            impeccable_account::cli_command(&io.env, "loop install")
        ));
    }
    if let Ok(installed) = fs::read_to_string(app.join(".version")) {
        if Version::parse(installed.trim()).is_ok_and(|v| v >= *version) {
            return Ok(format!(
                "Loop {} is already current or newer than the newest pinned release ({version}).\n",
                installed.trim()
            ));
        }
    }
    let stage = Stage::new(parent)?;
    let archive = stage.0.join(if os == "windows" {
        "loop.zip"
    } else {
        "loop.tar.gz"
    });
    let base = io
        .env("IMPECCABLE_DOWNLOAD_BASE")
        .filter(|s| !s.is_empty())
        .unwrap_or(BASE);
    download(
        &format!("{}/loop-v{version}/{name}", base.trim_end_matches('/')),
        &archive,
        digest,
    )?;
    let unpacked = stage.0.join("unpacked");
    fs::create_dir(&unpacked).map_err(|e| e.to_string())?;
    // Windows ships bsdtar, which reads zip as well as tar. Unix zip fixtures use unzip.
    let status = if os == "windows" && !cfg!(target_os = "windows") {
        Command::new("unzip")
            .arg("-q")
            .arg(&archive)
            .arg("-d")
            .arg(&unpacked)
            .status()
    } else {
        Command::new("tar")
            .arg("-xf")
            .arg(&archive)
            .arg("-C")
            .arg(&unpacked)
            .status()
    }
    .map_err(|e| format!("Cannot extract Loop release: {e}"))?;
    if !status.success() {
        return Err("Cannot extract Loop release.".into());
    }
    for binary in if os == "windows" {
        ["impeccable-loop.exe", "loop-hook.exe"]
    } else {
        ["impeccable-loop", "loop-hook"]
    } {
        let path = unpacked.join(binary);
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && !m.file_type().is_symlink()) {
            return Err(format!("Loop release is missing a plain {binary} binary."));
        }
        #[cfg(unix)]
        if os == "linux" {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
        }
    }
    fs::write(unpacked.join(".version"), version.to_string()).map_err(|e| e.to_string())?;
    if update {
        quit_portable(&app, os, QUIT_WAIT).map_err(|e| if e == RUNNING {
            format!("Impeccable Loop didn't quit. Quit it yourself, then run {} again.", impeccable_account::cli_command(&io.env, "loop update"))
        } else { e })?;
    }
    swap(&unpacked, &app, &backup, update)?;
    if os == "linux" {
        let applications = io
            .home()
            .ok_or("HOME is not set.")?
            .join(".local/share/applications");
        fs::create_dir_all(&applications).map_err(|e| e.to_string())?;
        let exec = app
            .join("impeccable-loop")
            .display()
            .to_string()
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('`', "\\`")
            .replace('$', "\\$")
            .replace('%', "%%");
        fs::write(applications.join("impeccable-loop.desktop"), format!("[Desktop Entry]\nType=Application\nName=Impeccable Loop\nExec=\"{exec}\"\nTerminal=false\n")).map_err(|e| e.to_string())?;
    }
    launch()?;
    Ok(format!(
        "{} Loop {version} in {}.\n",
        if update { "Updated" } else { "Installed" },
        app.display()
    ))
}

#[cfg(test)]
#[path = "../tests/support/loop_install.rs"]
mod tests;
