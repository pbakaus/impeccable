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
    check_platform(os).map_err(|e| {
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

fn check_platform(os: &str) -> Result<()> {
    if os == "macos" {
        Ok(())
    } else {
        Err("Impeccable Loop is only available on macOS.".into())
    }
}

fn parse_pins(text: &str) -> Result<BTreeMap<Version, String>> {
    let mut pins = BTreeMap::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let fields: Vec<_> = line.split_whitespace().collect();
        let invalid = || "Invalid Loop checksum manifest.".to_string();
        if fields.len() != 2
            || fields[0].len() != 64
            || !fields[0].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(invalid());
        }
        let raw = fields[1]
            .strip_prefix("impeccable-loop-")
            .and_then(|s| s.strip_suffix(".zip"))
            .ok_or_else(invalid)?;
        let version = Version::parse(raw).map_err(|_| invalid())?;
        if version.to_string() != raw
            || pins
                .insert(version, fields[0].to_ascii_lowercase())
                .is_some()
        {
            return Err(invalid());
        }
    }
    Ok(pins)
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
        fs::create_dir(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                format!(
                    "Couldn't write to {} (permission denied). Move Impeccable Loop.app to ~/Applications or update it from an administrator account.",
                    parent.display()
                )
            } else {
                e.to_string()
            }
        })?;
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
/// How long a replacing install or update waits for a running Loop to quit (shorter under unit tests).
const QUIT_WAIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });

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
/// `wait` for them to exit. One that is still running keeps today's refusal. `true` when a Loop was running.
fn quit_running(app: &Path, wait: Duration) -> Result<bool> {
    #[cfg(unix)]
    let signal = libc::SIGTERM;
    #[cfg(not(unix))]
    let signal = 0;
    quit_running_with(app, wait, signal)
}

/// [`quit_running`] with the signal as a parameter, so a test can stand in for a Loop
/// that ignores it (signal 0 delivers nothing).
fn quit_running_with(app: &Path, wait: Duration, signal: i32) -> Result<bool> {
    let pids = running_pids(app)?;
    if pids.is_empty() {
        return Ok(false);
    }
    let exe = executable(app)?;
    for &pid in &pids {
        // The listing is a moment old: a pid whose process ended since may already name another program, so it is
        // signalled only while it still runs exactly this bundle's executable.
        if !runs(pid, &exe) {
            continue;
        }
        #[cfg(unix)]
        // SAFETY: a plain signal to a pid this bundle's executable owns.
        unsafe {
            libc::kill(pid, signal);
        }
    }
    let deadline = std::time::Instant::now() + wait;
    loop {
        if running_pids(app)?.is_empty() {
            return Ok(true);
        }
        if std::time::Instant::now() >= deadline {
            return Err(RUNNING.into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Whether `pid` runs `exe` right now (its kernel-recorded executable path, canonicalized like `exe`).
#[cfg(target_os = "macos")]
fn runs(pid: i32, exe: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: buf is as long as the size passed, and the kernel writes at most that many bytes.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    n > 0
        && fs::canonicalize(std::ffi::OsStr::from_bytes(&buf[..n as usize]))
            .is_ok_and(|path| path == exe)
}

#[cfg(not(target_os = "macos"))]
fn runs(_: i32, _: &Path) -> bool {
    true
}

/// Put `staged` in place of `app`. Replacing, the new bundle is first moved next to the old one (same folder, so
/// the exchange never moves a bundle to another parent), then the two are exchanged in one atomic step: at every
/// moment `app` is either the whole old bundle or the whole new one. The old bundle, left under the incoming
/// name, is removed; one a crash leaves there is swept with the stage folders on the next run. A volume that
/// can't exchange falls back to [`swap_two_step`].
fn swap(staged: &Path, app: &Path, backup: &Path, replacing: bool) -> Result<()> {
    if !replacing {
        return swap_two_step(staged, app, backup, false);
    }
    let incoming = app.with_file_name(format!(".impeccable-loop-incoming-{}.app", std::process::id()));
    fs::rename(staged, &incoming)
        .map_err(|e| swap_error(&e, app))?;
    match exchange(&incoming, app) {
        // The old bundle now sits at `incoming`. Left there it would be a second copy of Loop (one bundle id, one
        // Keychain item), so a failure to delete it is said, and the next run sweeps it before anything else.
        Ok(()) => fs::remove_dir_all(&incoming).map_err(|e| {
            format!(
                "Loop installed, but the old copy at {} couldn't be removed: {e}. Delete it in Finder.",
                incoming.display()
            )
        }),
        Err(e) if exchange_unsupported(&e) => {
            let result = swap_two_step(&incoming, app, backup, true);
            if result.is_err() {
                let _ = fs::remove_dir_all(&incoming);
            }
            result
        }
        Err(e) => {
            let _ = fs::remove_dir_all(&incoming);
            Err(swap_error(&e, app))
        }
    }
}

/// A failed swap leaves the old Loop as it was; say so, and name the fix when macOS refused the change.
fn swap_error(e: &std::io::Error, app: &Path) -> String {
    let mut said = format!("Loop swap failed; the old app at {} is untouched: {e}", app.display());
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        said.push_str(
            "\nmacOS didn't let this terminal change the app. Allow it under System Settings > Privacy & Security > App Management, or move the app yourself in Finder, then run this again. If Loop was open, open it again from there in the meantime.",
        );
    }
    said
}

/// Atomically exchange two paths on the same volume (`renamex_np` with `RENAME_SWAP`).
#[cfg(target_os = "macos")]
fn exchange(a: &Path, b: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| {
        std::ffi::CString::new(p.as_os_str().as_bytes())
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))
    };
    let (a, b) = (c(a)?, c(b)?);
    // SAFETY: both are NUL-terminated paths that outlive the call.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(target_os = "macos"))]
fn exchange(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

fn exchange_unsupported(e: &std::io::Error) -> bool {
    #[cfg(unix)]
    if matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) {
        return true;
    }
    e.kind() == std::io::ErrorKind::Unsupported
}

/// The move-aside swap, for a volume without an atomic exchange: the old app goes to `backup`, the new one takes
/// its place, and a failure puts the old one back. A crash between the two renames leaves `backup`, which the
/// next run restores under the lock before anything else.
fn swap_two_step(staged: &Path, app: &Path, backup: &Path, update: bool) -> Result<()> {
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
    match run_inner(&inner, io, PINS, os) {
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
        .filter(|a| a["result"] == "connected")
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

/// System-wide macOS Applications folder. Disabled under unit tests and fake-HOME integration tests
/// (where `IMPECCABLE_TEST_REAL_HOME` is set) unless overridden for a test via `IMPECCABLE_TEST_SYSTEM_APPS`.
pub(crate) fn system_apps_dir(io: &Io) -> Option<PathBuf> {
    if cfg!(test) || io.env("IMPECCABLE_TEST_REAL_HOME").is_some() {
        return io
            .env("IMPECCABLE_TEST_SYSTEM_APPS")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
    }
    Some(PathBuf::from("/Applications"))
}

fn same_dir(a: &Path, b: &Path) -> bool {
    a == b
        || match (fs::canonicalize(a), fs::canonicalize(b)) {
            (Ok(ca), Ok(cb)) => ca == cb,
            _ => false,
        }
}

/// Candidate Applications folders where Loop may live: `~/Applications` first, then `/Applications`.
fn candidate_apps_dirs(io: &Io) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = io.home() {
        dirs.push(home.join("Applications"));
    }
    if let Some(sys) = system_apps_dir(io) {
        if !dirs.iter().any(|d| same_dir(d, &sys)) {
            dirs.push(sys);
        }
    }
    dirs
}

/// Loop's app in `~/Applications` or `/Applications`, when it is installed.
/// When both folders hold a copy, prefers one with `Contents/MacOS/loop-hook` and then the newer
/// bundle version (tie-breaking to `~/Applications`).
pub(crate) fn installed_app(io: &Io) -> Option<std::path::PathBuf> {
    let existing: Vec<PathBuf> = candidate_apps_dirs(io)
        .into_iter()
        .map(|dir| dir.join(APP))
        .filter(|app| app.exists())
        .collect();
    if existing.len() <= 1 {
        return existing.into_iter().next();
    }
    existing
        .into_iter()
        .enumerate()
        .max_by(|(ia, a), (ib, b)| {
            let ha = a.join("Contents/MacOS/loop-hook").is_file();
            let hb = b.join("Contents/MacOS/loop-hook").is_file();
            let va = plist(a, "CFBundleShortVersionString")
                .ok()
                .and_then(|s| crate::loop_connect::loop_version(&s));
            let vb = plist(b, "CFBundleShortVersionString")
                .ok()
                .and_then(|s| crate::loop_connect::loop_version(&s));
            (ha, va, std::cmp::Reverse(*ia)).cmp(&(hb, vb, std::cmp::Reverse(*ib)))
        })
        .map(|(_, app)| app)
}

/// The installed Loop against the release about to replace it.
#[derive(Debug, PartialEq)]
enum Installed {
    Older,
    Same,
    Keep(Keep),
}

/// An installed Loop that is never replaced by a pinned release.
#[derive(Debug, PartialEq)]
enum Keep {
    /// A later release than the one this engine pins.
    Newer(Version),
    /// A development or staging build: a version with a pre-release or build suffix, or not X.Y.Z at all.
    Build(String),
    /// No version could be read from the bundle.
    Unreadable,
    /// A build packaged for another server (staging or a local rehearsal), whatever its version says.
    Channel(String),
}

impl Keep {
    fn describe(&self, apps: &Path, pinned: &Version) -> String {
        match self {
            Keep::Newer(v) => format!(
                "Loop {v} in {} is newer than the release this version of Impeccable installs ({pinned})",
                apps.display()
            ),
            Keep::Build(v) => format!(
                "The Loop in {} is a development or staging build ({v}), not a release",
                apps.display()
            ),
            Keep::Unreadable => format!(
                "The version of the Loop in {} can't be read",
                apps.display()
            ),
            Keep::Channel(server) => format!(
                "The Loop in {} is a staging or test build (for {server}), not a release",
                apps.display()
            ),
        }
    }
}

/// The server a production Loop is packaged for (its `ImpeccableServer`). Staging builds carry the staging API and
/// rehearsal builds a local one, with plain X.Y.Z versions (staging's are dates, 26.1216.1959), so the version alone
/// can't tell them apart.
const PRODUCTION_SERVER: &str = "https://api.impeccable.style";

/// Only a production release (X.Y.Z, and packaged for the production server when the bundle says) no newer than
/// `pinned` may be replaced; anything else is kept.
fn compare_installed(text: Option<&str>, server: Option<&str>, pinned: &Version) -> Installed {
    if let Some(server) = server.map(str::trim) {
        if server.trim_end_matches('/') != PRODUCTION_SERVER {
            return Installed::Keep(Keep::Channel(server.to_string()));
        }
    }
    let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else {
        return Installed::Keep(Keep::Unreadable);
    };
    match crate::loop_connect::loop_version(text) {
        Some(v) if v > *pinned => Installed::Keep(Keep::Newer(v)),
        Some(v) if v == *pinned => Installed::Same,
        Some(_) => Installed::Older,
        None => Installed::Keep(Keep::Build(text.to_string())),
    }
}

const SELF_UPDATING: &str = "Loop is finishing an update of its own right now, so it was left as it is. Wait a minute, then run this again.";

/// Loop updates itself without this lock: its helper stages under `.Impeccable Loop.update` beside the app, holds
/// `helper.lock` while it swaps, and writes `awaiting` while it watches the new build. Either one touched in the last
/// 180 s means it is mid-update (the app's own `settling` test); quitting or swapping then would race its moves.
fn self_update_settling(apps: &Path) -> bool {
    let folder = apps.join(".Impeccable Loop.update");
    ["awaiting", "helper.lock"].iter().any(|name| {
        fs::symlink_metadata(folder.join(name))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|made| SystemTime::now().duration_since(made).ok().or(Some(Duration::ZERO)))
            .is_some_and(|age| age < Duration::from_secs(180))
    })
}

/// Loop's own updater lock, held by this run from after Loop has quit until the swap is done.
struct SelfUpdateLock(PathBuf);

impl SelfUpdateLock {
    /// After a swap, take the whole update folder away rather than only the lock: a helper Loop spawned before it
    /// quit, whose `mkdir` comes later still, then fails because the folder is gone, instead of moving its staged
    /// build over the app just installed. Loop makes the folder again for its next update (at worst downloading
    /// again). A crash between the two steps leaves the renamed folder, swept by the next run.
    fn retire(self) {
        if let Some(folder) = self.0.parent() {
            let aside = folder.with_file_name(format!(".impeccable-loop-retired-update-{}", std::process::id()));
            if fs::rename(folder, &aside).is_ok() {
                let _ = fs::remove_dir_all(&aside);
            }
        }
        // Drop then lets go of the lock where the rename failed, and finds nothing where it worked.
    }
}

impl Drop for SelfUpdateLock {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

/// Takes `helper.lock` the way Loop's update helper does (`mkdir`, which fails when it exists), so the two exclude
/// each other: a helper that comes after exits without touching anything, and one already holding it stops this run.
/// No update folder means no helper can run (its `mkdir` needs the folder). A folder that isn't this account's alone
/// (a real directory, its owner, no group or other write) is one Loop ignores too, so it is skipped. A lock older
/// than 180 s belongs to a helper that died, and is taken over, as Loop itself does.
fn claim_self_update(apps: &Path) -> Result<Option<SelfUpdateLock>> {
    let folder = apps.join(".Impeccable Loop.update");
    let Ok(meta) = fs::symlink_metadata(&folder) else {
        return Ok(None);
    };
    if !meta.is_dir() {
        return Ok(None);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: getuid has no preconditions.
        if meta.uid() != unsafe { libc::getuid() } || meta.mode() & 0o022 != 0 {
            return Ok(None);
        }
    }
    let lock = folder.join("helper.lock");
    for attempt in 0..2 {
        match fs::create_dir(&lock) {
            Ok(()) => return Ok(Some(SelfUpdateLock(lock))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempt == 0 && !self_update_settling(apps) => {
                let _ = fs::remove_dir(&lock);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(SELF_UPDATING.into()),
            Err(e) => return Err(format!("Couldn't check for Loop's own update in {}: {e}", folder.display())),
        }
    }
    Err(SELF_UPDATING.into())
}

/// The file identity (device and inode) of `path` itself; a rename keeps it, so it tells which bundle sits at a path.
fn same_bundle_id(path: &Path) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        fs::symlink_metadata(path).ok().map(|m| (m.dev(), m.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// Whether this account may create and rename entries in `dir`.
fn writable(dir: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: a NUL-terminated path that outlives the call.
        unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        true
    }
}

/// What to do when the folder holding Loop can't be changed from this account. Never a command that asks for an
/// administrator's password: Finder asks for it itself, and an administrator account needs none.
fn no_write(
    apps: &Path,
    app: &Path,
    update: bool,
    replacing: bool,
    env: &std::collections::HashMap<String, String>,
) -> String {
    let cmd = impeccable_account::cli_command(env, if update { "loop update" } else { "loop install" });
    let install_cmd = impeccable_account::cli_command(env, "loop install");
    if replacing && app.exists() {
        format!(
            "Couldn't write to {} (permission denied), so Loop was left as it is. Delete {} in Finder (it asks for an administrator's password), then run {install_cmd} to put a fresh copy in ~/Applications. Or run {cmd} from an administrator account.",
            apps.display(),
            app.display()
        )
    } else {
        format!(
            "Couldn't write to {} (permission denied). Make sure ~/Applications belongs to you, then run {cmd} again.",
            apps.display()
        )
    }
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

/// One Loop install or update at a time, on ~/Applications (and /Applications) itself. flock is
/// released automatically on process exit, including a crash.
#[cfg(unix)]
fn install_lock(apps: &Path) -> Result<fs::File> {
    let lock = fs::File::open(apps).map_err(|e| e.to_string())?;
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
    Ok(lock)
}

#[cfg(not(unix))]
fn install_lock(_apps: &Path) -> Result<()> {
    Ok(())
}

/// Whether the Loop at `app` must be left as it is rather than replaced by `version`: `Some` is the run's outcome
/// then, `None` lets it go on. Read before downloading and again just before quitting Loop, since Loop may have
/// updated itself during a slow download (its own markers say so for only 180 s).
fn keep_installed(app: &Path, apps: &Path, version: &Version, update: bool, was_blocked: bool, io: &Io) -> Option<Result<String>> {
    let installed = plist(app, "CFBundleShortVersionString").ok();
    let server = plist(app, "ImpeccableServer").ok();
    match compare_installed(installed.as_deref(), server.as_deref(), version) {
        Installed::Same if update && !was_blocked => Some(Ok(format!("Loop {version} is already current.\n"))),
        Installed::Same | Installed::Older => None,
        // Never replace a newer, a development or an unreadable build with a pinned release.
        Installed::Keep(Keep::Newer(v)) if !was_blocked => Some(Ok(format!(
            "Loop {v} is newer than the newest pinned release ({version}); nothing to update.\n"
        ))),
        Installed::Keep(keep) => {
            let what = keep.describe(apps, version);
            if !was_blocked {
                return Some(Ok(format!("{what}, so it is left as it is; nothing to update.\n")));
            }
            let install_cmd = impeccable_account::cli_command(&io.env, "loop install");
            Some(Err(format!(
                "{what}, so it is left as it is. macOS is blocking it, so your agents won't wake. Update Impeccable to get a newer Loop release, or delete {} (in Finder) and run {install_cmd} for Loop {version}.",
                app.display()
            )))
        }
    }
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
    platform(io, os)?;
    let home_apps = io.home().ok_or("HOME is not set.")?.join("Applications");
    fs::create_dir_all(&home_apps).map_err(|e| e.to_string())?;
    // Lock ~/Applications (per-user) and /Applications (shared across macOS accounts, when present
    // and distinct after resolving symlinks) in fixed order before recovering backups, cleaning
    // stage folders, or swapping bundles.
    let _lock = install_lock(&home_apps)?;
    let _sys_lock = system_apps_dir(io)
        .filter(|d| d.is_dir() && !same_dir(d, &home_apps))
        .map(|d| install_lock(&d))
        .transpose()?;
    // Under the lock, recover any interrupted swap in either Applications folder before discovery, and remove an old
    // bundle an exchange left beside the new one (a second copy of Loop otherwise).
    for dir in candidate_apps_dirs(io) {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if (name.starts_with(".impeccable-loop-incoming-") && name.ends_with(".app"))
                || name.starts_with(".impeccable-loop-retired-update-")
            {
                // An old copy of Loop left here would be a hidden second copy, so one that can't go stops the run.
                if let Err(e) = fs::remove_dir_all(entry.path()) {
                    let cmd = impeccable_account::cli_command(&io.env, if update { "loop update" } else { "loop install" });
                    return Err(format!(
                        "An old copy of Loop is left at {} and couldn't be removed: {e}. Delete it in Finder (it may ask for an administrator's password), then run {cmd} again.",
                        entry.path().display()
                    ));
                }
            }
        }
        let candidate = dir.join(APP);
        let backup = dir.join(".impeccable-loop-previous.app");
        if backup.exists() {
            if !candidate.exists() {
                let _ = fs::rename(&backup, &candidate);
            } else {
                let _ = fs::remove_dir_all(&backup);
            }
        }
    }
    let helper = |app: &Path| app.join("Contents/MacOS/loop-hook");
    // Read once, under the lock: which Loop is installed, and whether macOS refuses to open it. `install` replaces
    // only a Loop macOS blocks (its helper still quarantined); a healthy one is left alone.
    let found = installed_app(io);
    let blocked_install = !update
        && found
            .as_ref()
            .is_some_and(|app| crate::loop_connect::blocked(&helper(app)));
    if !update && !blocked_install {
        if let Some(app) = &found {
            return already_installed(app, no_open, &io.env);
        }
    }
    // Two copies of Loop (one in each Applications folder) share a bundle id and fight over one Keychain item, which
    // breaks sign-in. Never replace one while the other is there (install over a blocked copy, or update); say which
    // to remove.
    if update || blocked_install {
        let copies: Vec<PathBuf> = candidate_apps_dirs(io)
            .into_iter()
            .map(|dir| dir.join(APP))
            .filter(|app| app.exists())
            .collect();
        if copies.len() > 1 {
            let cmd = impeccable_account::cli_command(&io.env, if update { "loop update" } else { "loop install" });
            let list = copies
                .iter()
                .map(|c| format!("  {}", c.display()))
                .collect::<Vec<_>>()
                .join("\n");
            let blocking = found
                .as_deref()
                .filter(|app| crate::loop_connect::blocked(&helper(app)))
                .and_then(Path::parent)
                .map(|dir| format!("macOS is blocking the one in {}. ", dir.display()))
                .unwrap_or_default();
            return Err(format!(
                "There are two copies of Impeccable Loop on this Mac:\n{list}\n{blocking}Two copies break signing in to Loop, so neither was changed. Delete the copy you don't use (in Finder), then run {cmd} again."
            ));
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
    let replacing = update || blocked_install;
    let apps = if replacing {
        found
            .as_deref()
            .and_then(|app| app.parent().map(Path::to_path_buf))
            .or_else(|| {
                candidate_apps_dirs(io)
                    .into_iter()
                    .find(|dir| dir.join(".impeccable-loop-previous.app").exists())
            })
            .unwrap_or_else(|| home_apps.clone())
    } else {
        home_apps.clone()
    };
    if apps != home_apps && !apps.exists() {
        fs::create_dir_all(&apps).map_err(|e| e.to_string())?;
    }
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
    if app.exists() && !replacing {
        return already_installed(&app, no_open, &io.env);
    }
    if !app.exists() && update {
        let install_cmd = impeccable_account::cli_command(&io.env, "loop install");
        return Err(format!("Loop is not installed. Use {install_cmd}."));
    }
    // macOS refuses a quarantined Loop; a fresh copy of the same release carries no flag.
    let was_blocked = replacing && crate::loop_connect::blocked(&helper(&app));
    if blocked_install && !was_blocked {
        return already_installed(&app, no_open, &io.env);
    }
    if replacing {
        if self_update_settling(&apps) {
            return Err(SELF_UPDATING.into());
        }
        if let Some(done) = keep_installed(&app, &apps, version, update, was_blocked, io) {
            return done;
        }
        // A running Loop is asked to quit only once the new build is downloaded and
        // verified, just before the swap, so a failed download leaves it running.
    }
    // Checked before anything is downloaded or quit, so a folder this account can't change is reported with
    // what to do, never half-done, and nothing asks for an administrator's password.
    if !writable(&apps) {
        return Err(no_write(&apps, &app, update, replacing, &io.env));
    }
    let base = io
        .env("IMPECCABLE_DOWNLOAD_BASE")
        .filter(|s| !s.is_empty())
        .unwrap_or(BASE);
    secure_url(base, false)?;
    let stage = Stage::new(&apps).map_err(|e| {
        if e.contains("permission denied") {
            no_write(&apps, &app, update, replacing, &io.env)
        } else {
            e
        }
    })?;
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
    let mut updater_lock = None;
    if replacing {
        #[cfg(test)]
        tests::AFTER_DOWNLOAD.with(|hook| hook.take().map(|f| f()));
        // Again just before quitting: the download took a while, and Loop's updater may have started, or even
        // finished, meanwhile. Finished longer ago than its markers last, the version read says so instead.
        if self_update_settling(&apps) {
            return Err(SELF_UPDATING.into());
        }
        if let Some(done) = keep_installed(&app, &apps, version, update, was_blocked, io) {
            return done;
        }
        quit_running(&app, QUIT_WAIT).map_err(|e| {
            if e == RUNNING {
                let cmd = impeccable_account::cli_command(
                    &io.env,
                    if update { "loop update" } else { "loop install" },
                );
                format!("Impeccable Loop didn't quit. Quit it yourself, then run {cmd} again.")
            } else {
                e
            }
        })?;
        // A helper Loop spawned just before it quit may not have taken its lock yet. Taking that lock here settles who
        // goes: whichever `mkdir` comes second backs off, so the swap below never races Loop's own.
        if self_update_settling(&apps) {
            return Err(SELF_UPDATING.into());
        }
        updater_lock = claim_self_update(&apps)?;
    }
    #[cfg(test)]
    tests::BEFORE_SWAP.with(|hook| hook.take().map(|f| f()));
    let new_bundle = same_bundle_id(&staged);
    let swapped = swap(&staged, &app, &backup, replacing);
    // Retire whenever the new bundle is in place, even if removing the old one then failed: otherwise a helper
    // Loop spawned before it quit could still take the lock and put its staged build over the new app.
    let in_place = swapped.is_ok() || new_bundle.is_some() && same_bundle_id(&app) == new_bundle;
    if let Some(lock) = updater_lock {
        if in_place {
            lock.retire();
        }
    }
    swapped?;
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
            return Err(format!(
                "Loop installed, but could not open. Open it from {}.",
                apps.display()
            ));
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

#[cfg(test)]
#[path = "../tests/support/loop_install.rs"]
mod tests;
