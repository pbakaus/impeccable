//! Bounded concurrency gate for headless Chrome launches (REN-2190).
//!
//! `cargo test` runs tests across all CPU threads inside each test binary
//! (`crates/browser/tests/*`, `crates/cli/tests/capture_snapshot.rs`, etc.),
//! and parallel `impeccable` subprocesses (`first_viewport`, `motion`, `shot`,
//! parallel CI `detect` jobs, or concurrent agent runs) can launch Chrome at
//! the same time. On macOS, a burst of concurrent Chrome launches can exhaust
//! WindowServer and leave multi-GB code-sign clones behind.
//!
//! This gate bounds live launched [`crate::cdp::Browser`] instances to
//! `max(2, min(4, cores / 2))` by default (overridable via
//! `IMPECCABLE_MAX_CONCURRENT_BROWSERS`; `0` disables the cap) using two layers:
//!
//! 1. An in-process counting semaphore (`Mutex` + `Condvar`) so threads in the
//!    same process queue cleanly without spinning.
//! 2. A cross-process pool of OS kernel-locked slot files (`slot-0.lock` ..
//!    `slot-{cap-1}.lock`) under `~/.impeccable/browser-slots` (or
//!    `IMPECCABLE_BROWSER_SLOT_DIR`), using `File::try_lock()` (`flock` on
//!    Unix, `LockFileEx` on Windows). Because Rust opens files with
//!    `O_CLOEXEC` / `bInheritHandle = FALSE`, spawned Chrome children do not
//!    inherit the lock descriptor, and the OS kernel releases the lock
//!    automatically on exit or `SIGKILL` with no stale PID files. Lock files
//!    are intentionally left in place so concurrent processes always lock the
//!    same inodes. Any filesystem/permission failure on the slot directory
//!    fails open (falling back to the in-process semaphore).
//!
//! Waiting is always bounded: an explicit caller deadline is honored, and calls
//! without a deadline wait at most [`DEFAULT_SLOT_WAIT_TIMEOUT`] before failing
//! with an error naming `IMPECCABLE_MAX_CONCURRENT_BROWSERS`.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::cdp::{CdpError, CdpResult};

/// Default concurrency cap for a host with `cores` logical CPUs:
/// `max(2, min(4, cores / 2))`.
pub fn default_max_concurrent_for_cores(cores: usize) -> usize {
    (cores / 2).clamp(2, 4)
}

/// Default concurrency cap for the current host (`max(2, min(4, cores / 2))`).
pub fn default_max_concurrent() -> usize {
    let cores = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(4);
    default_max_concurrent_for_cores(cores)
}

/// Maximum time a caller without an explicit deadline waits for a launch slot.
pub const DEFAULT_SLOT_WAIT_TIMEOUT: Duration = Duration::from_secs(120);
const SLOT_POLL_INTERVAL: Duration = Duration::from_millis(50);

fn timeout_error(cap: usize) -> CdpError {
    CdpError::new(format!(
        "Timed out waiting for a browser launch slot (cap: {cap}; set IMPECCABLE_MAX_CONCURRENT_BROWSERS to raise it or 0 to disable)"
    ))
}

struct LocalGate {
    state: Mutex<usize>,
    cv: Condvar,
}

impl LocalGate {
    fn new() -> Self {
        Self {
            state: Mutex::new(0),
            cv: Condvar::new(),
        }
    }

    fn acquire(&'static self, cap: usize, deadline: Instant) -> CdpResult<LocalPermit> {
        let mut active = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while *active >= cap {
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                return Err(timeout_error(cap));
            }
            let (guard, wait_res) = self
                .cv
                .wait_timeout(active, rem)
                .unwrap_or_else(|e| e.into_inner());
            active = guard;
            if wait_res.timed_out() && *active >= cap {
                return Err(timeout_error(cap));
            }
        }
        *active += 1;
        Ok(LocalPermit { gate: self })
    }
}

struct LocalPermit {
    gate: &'static LocalGate,
}

impl Drop for LocalPermit {
    fn drop(&mut self) {
        let mut active = self.gate.state.lock().unwrap_or_else(|e| e.into_inner());
        *active = active.saturating_sub(1);
        drop(active);
        self.gate.cv.notify_one();
    }
}

/// Held by [`crate::cdp::Browser`] for the lifetime of a launched Chrome
/// process. Dropped AFTER `Browser::drop` kills and reaps the child process.
/// Field order matters: `_slot_file` drops first (releasing the OS kernel lock),
/// then `_local` drops (waking waiting threads in this process).
pub(crate) struct LaunchPermit {
    _slot_file: Option<File>,
    _local: Option<LocalPermit>,
}

fn global_local_gate() -> &'static LocalGate {
    static GATE: OnceLock<LocalGate> = OnceLock::new();
    GATE.get_or_init(LocalGate::new)
}

/// Parses `IMPECCABLE_MAX_CONCURRENT_BROWSERS`: `Some(0)` disables the cap
/// (`None`), positive integers set that cap, and unset/invalid values fall back
/// to `default_cap`.
fn parse_cap(raw: Option<&str>, default_cap: usize) -> Option<usize> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Some(default_cap);
    };
    match trimmed.parse::<usize>() {
        Ok(0) => None,
        Ok(n) => Some(n),
        Err(_) => Some(default_cap),
    }
}

fn configured_cap() -> Option<usize> {
    let raw = std::env::var("IMPECCABLE_MAX_CONCURRENT_BROWSERS").ok();
    parse_cap(raw.as_deref(), default_max_concurrent())
}

fn default_slot_dir() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var("IMPECCABLE_BROWSER_SLOT_DIR") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    let home = if cfg!(windows) {
        std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).ok()
    } else {
        std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).ok()
    };
    if let Some(h) = home.filter(|s| !s.trim().is_empty()) {
        return Some(Path::new(h.trim()).join(".impeccable").join("browser-slots"));
    }
    #[cfg(unix)]
    {
        let uid = unsafe { libc::geteuid() };
        Some(std::env::temp_dir().join(format!("impeccable-browser-slots-{uid}")))
    }
    #[cfg(not(unix))]
    {
        Some(std::env::temp_dir().join("impeccable-browser-slots"))
    }
}

fn is_safe_dir(meta: &std::fs::Metadata) -> bool {
    if !meta.is_dir() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let uid = unsafe { libc::geteuid() };
        if meta.uid() != uid || (meta.mode() & 0o022) != 0 {
            return false;
        }
    }
    true
}

fn ensure_safe_slot_dir(dir: &Path) -> bool {
    if let Some(parent) = dir.parent() {
        if !parent.as_os_str().is_empty() {
            match std::fs::symlink_metadata(parent) {
                Ok(meta) if meta.file_type().is_symlink() => return false,
                Ok(_) => {}
                Err(_) => {
                    if std::fs::create_dir_all(parent).is_err() {
                        return false;
                    }
                }
            }
        }
    }
    match std::fs::symlink_metadata(dir) {
        Ok(meta) => is_safe_dir(&meta),
        Err(_) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                let mut b = std::fs::DirBuilder::new();
                b.mode(0o700);
                if b.create(dir).is_err() {
                    if std::fs::symlink_metadata(dir).is_err() {
                        return false;
                    }
                }
            }
            #[cfg(not(unix))]
            {
                if std::fs::create_dir_all(dir).is_err() {
                    return false;
                }
            }
            std::fs::symlink_metadata(dir).is_ok_and(|m| is_safe_dir(&m))
        }
    }
}

fn open_slot_file(path: &Path) -> Option<File> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    opts.open(path).ok()
}

fn acquire_os_slot(slot_dir: &Path, cap: usize, deadline: Instant) -> CdpResult<Option<File>> {
    if !ensure_safe_slot_dir(slot_dir) {
        return Ok(None);
    }
    loop {
        let mut saw_would_block = false;
        for slot in 0..cap {
            let path = slot_dir.join(format!("slot-{slot}.lock"));
            let Some(file) = open_slot_file(&path) else {
                continue;
            };
            match file.try_lock() {
                Ok(()) => return Ok(Some(file)),
                Err(TryLockError::WouldBlock) => {
                    saw_would_block = true;
                }
                Err(TryLockError::Error(_)) => {
                    // Filesystem does not support kernel locks: fail open.
                    return Ok(None);
                }
            }
        }
        if !saw_would_block {
            // Could not open any lockfile (permissions/readonly fs): fail open.
            return Ok(None);
        }
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err(timeout_error(cap));
        }
        std::thread::sleep(rem.min(SLOT_POLL_INTERVAL));
    }
}

/// Acquires a launch permit (in-process + cross-process kernel slot) with a
/// bounded wait. Returns immediately without locking when
/// `IMPECCABLE_MAX_CONCURRENT_BROWSERS=0`.
pub(crate) fn acquire(deadline: Option<Instant>) -> CdpResult<LaunchPermit> {
    let Some(cap) = configured_cap() else {
        return Ok(LaunchPermit {
            _slot_file: None,
            _local: None,
        });
    };
    let effective_deadline = deadline.unwrap_or_else(|| Instant::now() + DEFAULT_SLOT_WAIT_TIMEOUT);
    let local = global_local_gate().acquire(cap, effective_deadline)?;
    let slot_file = match default_slot_dir() {
        Some(dir) => acquire_os_slot(&dir, cap, effective_deadline)?,
        None => None,
    };
    Ok(LaunchPermit {
        _slot_file: slot_file,
        _local: Some(local),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    struct TmpDir(PathBuf);
    impl TmpDir {
        fn new(tag: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "impeccable-launch-gate-{tag}-{}-{}",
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

    #[test]
    fn default_cap_scales_with_cores_between_two_and_four() {
        assert_eq!(default_max_concurrent_for_cores(1), 2);
        assert_eq!(default_max_concurrent_for_cores(2), 2);
        assert_eq!(default_max_concurrent_for_cores(4), 2);
        assert_eq!(default_max_concurrent_for_cores(5), 2);
        assert_eq!(default_max_concurrent_for_cores(6), 3);
        assert_eq!(default_max_concurrent_for_cores(7), 3);
        assert_eq!(default_max_concurrent_for_cores(8), 4);
        assert_eq!(default_max_concurrent_for_cores(10), 4);
        assert_eq!(default_max_concurrent_for_cores(18), 4);
    }

    #[test]
    fn parse_cap_supports_zero_to_disable_and_large_values() {
        assert_eq!(parse_cap(None, 4), Some(4));
        assert_eq!(parse_cap(Some(""), 4), Some(4));
        assert_eq!(parse_cap(Some("bogus"), 4), Some(4));
        assert_eq!(parse_cap(Some("0"), 4), None);
        assert_eq!(parse_cap(Some(" 0 "), 4), None);
        assert_eq!(parse_cap(Some("1"), 4), Some(1));
        assert_eq!(parse_cap(Some("8"), 4), Some(8));
        assert_eq!(parse_cap(Some("256"), 4), Some(256));
    }

    #[test]
    fn in_process_gate_caps_concurrency_at_two_and_releases_on_drop() {
        static TEST_GATE: OnceLock<LocalGate> = OnceLock::new();
        let gate = TEST_GATE.get_or_init(LocalGate::new);
        let active = Arc::new(AtomicUsize::new(0));
        let max_seen = Arc::new(AtomicUsize::new(0));
        let completed = Arc::new(AtomicUsize::new(0));

        std::thread::scope(|s| {
            for _ in 0..6 {
                let active = Arc::clone(&active);
                let max_seen = Arc::clone(&max_seen);
                let completed = Arc::clone(&completed);
                s.spawn(move || {
                    let _permit = gate
                        .acquire(2, Instant::now() + Duration::from_secs(5))
                        .expect("acquire");
                    let cur = active.fetch_add(1, Ordering::SeqCst) + 1;
                    max_seen.fetch_max(cur, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(30));
                    active.fetch_sub(1, Ordering::SeqCst);
                    completed.fetch_add(1, Ordering::SeqCst);
                });
            }
        });

        assert_eq!(completed.load(Ordering::SeqCst), 6);
        assert!(
            max_seen.load(Ordering::SeqCst) <= 2,
            "max concurrent exceeded cap: {}",
            max_seen.load(Ordering::SeqCst)
        );
        assert_eq!(active.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn cross_process_slot_lock_caps_slots_and_names_env_var_on_timeout() {
        let tmp = TmpDir::new("slots");
        let slot_dir = tmp.0.join("slots");
        let far = Instant::now() + Duration::from_secs(5);
        let s0 = acquire_os_slot(&slot_dir, 2, far).unwrap().expect("slot 0");
        let s1 = acquire_os_slot(&slot_dir, 2, far).unwrap().expect("slot 1");

        // Both slots held: a third acquire with a short deadline must time out
        // and name IMPECCABLE_MAX_CONCURRENT_BROWSERS.
        let err = acquire_os_slot(&slot_dir, 2, Instant::now() + Duration::from_millis(120))
            .unwrap_err();
        assert!(
            err.message.contains("IMPECCABLE_MAX_CONCURRENT_BROWSERS"),
            "timeout error must name env var: {}",
            err.message
        );

        // Releasing one slot allows the next acquire to succeed immediately.
        drop(s0);
        let s2 = acquire_os_slot(&slot_dir, 2, Instant::now() + Duration::from_secs(2))
            .unwrap()
            .expect("slot freed");
        drop(s2);
        drop(s1);
    }

    #[test]
    fn panicking_holder_releases_permit_without_poisoning() {
        static PANIC_GATE: OnceLock<LocalGate> = OnceLock::new();
        let gate = PANIC_GATE.get_or_init(LocalGate::new);
        let _ = std::thread::spawn(move || {
            let _permit = gate
                .acquire(1, Instant::now() + Duration::from_secs(5))
                .unwrap();
            panic!("simulated test failure while holding browser permit");
        })
        .join();
        let _next = gate
            .acquire(1, Instant::now() + Duration::from_secs(1))
            .expect("permit released cleanly after panic");
    }

    /// Child-process helper invoked by `sigkill_of_slot_holder_releases_kernel_lock`.
    /// When run normally under `cargo test` without the env var, returns immediately.
    #[test]
    fn sigkill_holder_helper() {
        let Ok(slot_dir) = std::env::var("IMPECCABLE_TEST_SIGKILL_SLOT_DIR") else {
            return;
        };
        let _held = acquire_os_slot(
            Path::new(&slot_dir),
            1,
            Instant::now() + Duration::from_secs(5),
        )
        .expect("child acquire")
        .expect("child kernel lock");
        let mut out = std::io::stdout().lock();
        writeln!(out, "IMPECCABLE_SLOT_LOCKED").unwrap();
        out.flush().unwrap();
        std::thread::sleep(Duration::from_secs(60));
    }

    #[test]
    fn sigkill_of_slot_holder_releases_kernel_lock() {
        let tmp = TmpDir::new("sigkill");
        let slot_dir = tmp.0.join("slots");
        let exe = std::env::current_exe().expect("current_exe");
        let mut child = Command::new(exe)
            .args([
                "--exact",
                "launch_gate::tests::sigkill_holder_helper",
                "--nocapture",
            ])
            .env("IMPECCABLE_TEST_SIGKILL_SLOT_DIR", &slot_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn child holder");

        let stdout = child.stdout.take().expect("child stdout");
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        let mut ready = false;
        while reader.read_line(&mut line).unwrap_or(0) > 0 {
            if line.contains("IMPECCABLE_SLOT_LOCKED") {
                ready = true;
                break;
            }
            line.clear();
        }
        assert!(ready, "child helper never acquired the kernel slot lock");

        // While the child holds the kernel lock, slot 0 is unavailable.
        let busy = acquire_os_slot(&slot_dir, 1, Instant::now() + Duration::from_millis(120));
        assert!(busy.is_err(), "slot should be busy while child holds lock");

        // SIGKILL (Unix) / TerminateProcess (Windows): kernel must release lock
        // with no cleanup code running in the child.
        child.kill().expect("kill child");
        let _ = child.wait();

        let acquired = acquire_os_slot(&slot_dir, 1, Instant::now() + Duration::from_secs(2))
            .expect("slot freed immediately after SIGKILL")
            .expect("kernel lock acquired");
        drop(acquired);
    }

    /// Subprocess helper for `separate_processes_share_two_slots_and_grandchild_does_not_inherit_lock`.
    #[test]
    fn multi_process_slot_helper() {
        let Ok(mode) = std::env::var("IMPECCABLE_TEST_SLOT_HELPER_MODE") else {
            return;
        };
        if mode == "grandchild-sleep" {
            let mut out = std::io::stdout().lock();
            writeln!(out, "GRANDCHILD_READY").unwrap();
            out.flush().unwrap();
            std::thread::sleep(Duration::from_secs(5));
            return;
        }
        let slot_dir = std::env::var("IMPECCABLE_TEST_SLOT_DIR").expect("slot dir");
        let cap: usize = std::env::var("IMPECCABLE_TEST_SLOT_CAP")
            .expect("cap")
            .parse()
            .expect("cap usize");
        let timeout_ms: u64 = std::env::var("IMPECCABLE_TEST_SLOT_TIMEOUT_MS")
            .expect("timeout")
            .parse()
            .expect("timeout u64");
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        match acquire_os_slot(Path::new(&slot_dir), cap, deadline) {
            Ok(Some(_held)) => {
                if mode == "hold-with-grandchild" {
                    let exe = std::env::current_exe().expect("current_exe");
                    let mut sleeper = Command::new(exe)
                        .args([
                            "--exact",
                            "launch_gate::tests::multi_process_slot_helper",
                            "--nocapture",
                        ])
                        .env("IMPECCABLE_TEST_SLOT_HELPER_MODE", "grandchild-sleep")
                        .stdin(Stdio::null())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::null())
                        .spawn()
                        .expect("spawn sleeper grandchild");
                    let gc_out = sleeper.stdout.take().expect("gc stdout");
                    let mut gc_reader = BufReader::new(gc_out);
                    let mut gc_line = String::new();
                    while gc_reader.read_line(&mut gc_line).unwrap_or(0) > 0 {
                        if gc_line.contains("GRANDCHILD_READY") {
                            break;
                        }
                        gc_line.clear();
                    }
                    drop(gc_reader);
                    let mut out = std::io::stdout().lock();
                    writeln!(out, "HOLDING_PID={}", sleeper.id()).unwrap();
                    out.flush().unwrap();
                    // Wait until parent closes our stdin, then exit while sleeper stays alive.
                    let mut buf = String::new();
                    let _ = std::io::stdin().read_line(&mut buf);
                } else if mode == "hold" {
                    let mut out = std::io::stdout().lock();
                    writeln!(out, "HOLDING").unwrap();
                    out.flush().unwrap();
                    let mut buf = String::new();
                    let _ = std::io::stdin().read_line(&mut buf);
                } else if mode == "try-once" {
                    let mut out = std::io::stdout().lock();
                    writeln!(out, "ACQUIRED").unwrap();
                    out.flush().unwrap();
                }
            }
            Ok(None) => {
                let mut out = std::io::stdout().lock();
                writeln!(out, "FAIL_OPEN").unwrap();
                out.flush().unwrap();
            }
            Err(e) => {
                let mut out = std::io::stdout().lock();
                writeln!(out, "TIMEOUT={}", e.message).unwrap();
                out.flush().unwrap();
                std::process::exit(2);
            }
        }
    }

    #[test]
    fn separate_processes_share_two_slots_and_grandchild_does_not_inherit_lock() {
        if std::env::var("IMPECCABLE_TEST_SLOT_HELPER_MODE").as_deref() == Ok("grandchild-sleep") {
            return;
        }
        let tmp = TmpDir::new("multiproc");
        let slot_dir = tmp.0.join("slots");
        let exe = std::env::current_exe().expect("current_exe");

        let spawn_helper = |mode: &str, timeout_ms: u64| {
            Command::new(&exe)
                .args([
                    "--exact",
                    "launch_gate::tests::multi_process_slot_helper",
                    "--nocapture",
                ])
                .env("IMPECCABLE_TEST_SLOT_HELPER_MODE", mode)
                .env("IMPECCABLE_TEST_SLOT_DIR", &slot_dir)
                .env("IMPECCABLE_TEST_SLOT_CAP", "2")
                .env("IMPECCABLE_TEST_SLOT_TIMEOUT_MS", timeout_ms.to_string())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn helper")
        };

        // Process A holds slot 0 and spawns a grandchild that outlives Process A.
        let mut proc_a = spawn_helper("hold-with-grandchild", 5000);
        let mut reader_a = BufReader::new(proc_a.stdout.take().unwrap());
        let mut line = String::new();
        let mut grandchild_pid: Option<u32> = None;
        while reader_a.read_line(&mut line).unwrap_or(0) > 0 {
            if let Some((_, rest)) = line.trim().split_once("HOLDING_PID=") {
                grandchild_pid = rest.parse().ok();
                break;
            }
            line.clear();
        }
        let grandchild_pid = grandchild_pid.expect("proc A reported grandchild pid");
        let _ = grandchild_pid;

        // Process B holds slot 1.
        let mut proc_b = spawn_helper("hold", 5000);
        let mut reader_b = BufReader::new(proc_b.stdout.take().unwrap());
        line.clear();
        let mut b_ready = false;
        while reader_b.read_line(&mut line).unwrap_or(0) > 0 {
            if line.contains("HOLDING") {
                b_ready = true;
                break;
            }
            line.clear();
        }
        assert!(b_ready, "proc B acquired slot 1");

        // Process C (a third separate process) must block and time out while A & B hold both slots.
        let proc_c = Command::new(&exe)
            .args([
                "--exact",
                "launch_gate::tests::multi_process_slot_helper",
                "--nocapture",
            ])
            .env("IMPECCABLE_TEST_SLOT_HELPER_MODE", "try-once")
            .env("IMPECCABLE_TEST_SLOT_DIR", &slot_dir)
            .env("IMPECCABLE_TEST_SLOT_CAP", "2")
            .env("IMPECCABLE_TEST_SLOT_TIMEOUT_MS", "200")
            .output()
            .expect("run proc C");
        assert!(!proc_c.status.success(), "proc C must not acquire a 3rd slot");
        let c_out = String::from_utf8_lossy(&proc_c.stdout);
        assert!(
            c_out.contains("IMPECCABLE_MAX_CONCURRENT_BROWSERS"),
            "proc C timeout should name env var: {c_out}"
        );

        // Exit Process A while its grandchild is still alive: slot 0 must free immediately
        // because the grandchild did not inherit the lock fd (O_CLOEXEC / non-inheritable handle).
        drop(proc_a.stdin.take());
        let _ = proc_a.wait();

        #[cfg(unix)]
        {
            // Verify grandchild is indeed still alive while Process D acquires slot 0.
            let alive = unsafe { libc::kill(grandchild_pid as libc::pid_t, 0) } == 0;
            assert!(alive, "grandchild pid {grandchild_pid} should still be alive");
        }

        let proc_d = Command::new(&exe)
            .args([
                "--exact",
                "launch_gate::tests::multi_process_slot_helper",
                "--nocapture",
            ])
            .env("IMPECCABLE_TEST_SLOT_HELPER_MODE", "try-once")
            .env("IMPECCABLE_TEST_SLOT_DIR", &slot_dir)
            .env("IMPECCABLE_TEST_SLOT_CAP", "2")
            .env("IMPECCABLE_TEST_SLOT_TIMEOUT_MS", "2000")
            .output()
            .expect("run proc D");
        let d_out = String::from_utf8_lossy(&proc_d.stdout);
        assert!(
            proc_d.status.success() && d_out.contains("ACQUIRED"),
            "proc D should acquire slot freed by proc A even while grandchild lives: {d_out}"
        );

        // Clean up Process B and the sleeping grandchild.
        drop(proc_b.stdin.take());
        let _ = proc_b.wait();
        #[cfg(unix)]
        unsafe {
            libc::kill(grandchild_pid as libc::pid_t, libc::SIGKILL);
        }
    }
}
