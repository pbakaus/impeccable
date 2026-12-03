//! Bounded concurrency gate for headless Chrome launches (REN-2190).
//!
//! `cargo test` runs tests across all CPU threads inside each test binary
//! (`crates/browser/tests/*`, `crates/cli/tests/capture_snapshot.rs`, etc.),
//! and parallel `impeccable` subprocesses (`first_viewport`, `motion`, `shot`,
//! or concurrent agent runs) can launch Chrome at the same time. On macOS,
//! a burst of concurrent Chrome launches can exhaust WindowServer and leave
//! multi-GB code-sign clones behind.
//!
//! This gate bounds live launched [`crate::cdp::Browser`] instances to at most
//! [`DEFAULT_MAX_CONCURRENT`] (2, overridable via
//! `IMPECCABLE_MAX_CONCURRENT_BROWSERS`) using two layers:
//!
//! 1. An in-process counting semaphore (`Mutex` + `Condvar`) so threads in the
//!    same process queue cleanly without spinning.
//! 2. A cross-process pool of OS-locked slot files (`slot-0.lock` ..
//!    `slot-{cap-1}.lock`) under `~/.impeccable/browser-slots` (or
//!    `IMPECCABLE_BROWSER_SLOT_DIR`), using `File::try_lock()`. Because Rust
//!    opens files with `O_CLOEXEC` / `bInheritHandle = FALSE`, spawned Chrome
//!    children do not inherit the lock descriptor, and the OS kernel releases
//!    the lock automatically even if a process is killed with `SIGKILL`.
//!    Lock files are intentionally left in place so concurrent processes always
//!    lock the same inodes. Any filesystem/permission failure on the slot
//!    directory fails open (falling back to the in-process semaphore).

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::cdp::{CdpError, CdpResult};

/// Default maximum number of concurrently running launched browsers.
pub const DEFAULT_MAX_CONCURRENT: usize = 2;
const MAX_CONFIGURED_CONCURRENT: usize = 64;
const SLOT_POLL_INTERVAL: Duration = Duration::from_millis(50);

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

    fn acquire(&'static self, cap: usize, deadline: Option<Instant>) -> CdpResult<LocalPermit> {
        let mut active = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while *active >= cap {
            match deadline {
                Some(d) => {
                    let rem = d.saturating_duration_since(Instant::now());
                    if rem.is_zero() {
                        return Err(CdpError::new(
                            "Timed out waiting for a browser launch slot",
                        ));
                    }
                    let (guard, wait_res) = self
                        .cv
                        .wait_timeout(active, rem)
                        .unwrap_or_else(|e| e.into_inner());
                    active = guard;
                    if wait_res.timed_out() && *active >= cap {
                        return Err(CdpError::new(
                            "Timed out waiting for a browser launch slot",
                        ));
                    }
                }
                None => {
                    active = self.cv.wait(active).unwrap_or_else(|e| e.into_inner());
                }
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
/// Field order matters: `_slot_file` drops first (releasing the OS lock),
/// then `_local` drops (waking waiting threads in this process).
pub(crate) struct LaunchPermit {
    _slot_file: Option<File>,
    _local: LocalPermit,
}

fn global_local_gate() -> &'static LocalGate {
    static GATE: OnceLock<LocalGate> = OnceLock::new();
    GATE.get_or_init(LocalGate::new)
}

fn configured_cap() -> usize {
    std::env::var("IMPECCABLE_MAX_CONCURRENT_BROWSERS")
        .ok()
        .and_then(|raw| raw.trim().parse::<usize>().ok())
        .map(|n| n.clamp(1, MAX_CONFIGURED_CONCURRENT))
        .unwrap_or(DEFAULT_MAX_CONCURRENT)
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

fn acquire_os_slot(slot_dir: &Path, cap: usize, deadline: Option<Instant>) -> CdpResult<Option<File>> {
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
                    // Filesystem does not support locking: fail open.
                    return Ok(None);
                }
            }
        }
        if !saw_would_block {
            // Could not open any lockfile (permissions/readonly fs): fail open.
            return Ok(None);
        }
        let sleep_for = match deadline {
            Some(d) => {
                let rem = d.saturating_duration_since(Instant::now());
                if rem.is_zero() {
                    return Err(CdpError::new(
                        "Timed out waiting for a browser launch slot",
                    ));
                }
                rem.min(SLOT_POLL_INTERVAL)
            }
            None => SLOT_POLL_INTERVAL,
        };
        std::thread::sleep(sleep_for);
    }
}

/// Acquires a launch permit (in-process + cross-process slot) respecting `deadline`.
pub(crate) fn acquire(deadline: Option<Instant>) -> CdpResult<LaunchPermit> {
    let cap = configured_cap();
    let local = global_local_gate().acquire(cap, deadline)?;
    let slot_file = match default_slot_dir() {
        Some(dir) => acquire_os_slot(&dir, cap, deadline)?,
        None => None,
    };
    Ok(LaunchPermit {
        _slot_file: slot_file,
        _local: local,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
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
                    let _permit = gate.acquire(2, None).expect("acquire");
                    let cur = active.fetch_add(1, Ordering::SeqCst) + 1;
                    max_seen.fetch_max(cur, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(30));
                    active.fetch_sub(1, Ordering::SeqCst);
                    completed.fetch_add(1, Ordering::SeqCst);
                });
            }
        });

        assert_eq!(completed.load(Ordering::SeqCst), 6);
        assert!(max_seen.load(Ordering::SeqCst) <= 2, "max concurrent exceeded cap: {}", max_seen.load(Ordering::SeqCst));
        assert_eq!(active.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn cross_process_slot_lock_caps_slots_and_honors_deadline() {
        let tmp = TmpDir::new("slots");
        let slot_dir = tmp.0.join("slots");
        let s0 = acquire_os_slot(&slot_dir, 2, None).unwrap().expect("slot 0");
        let s1 = acquire_os_slot(&slot_dir, 2, None).unwrap().expect("slot 1");

        // Both slots held: a third acquire with a short deadline must time out.
        let err = acquire_os_slot(&slot_dir, 2, Some(Instant::now() + Duration::from_millis(120)))
            .unwrap_err();
        assert!(err.message.contains("launch slot"), "{}", err.message);

        // Releasing one slot allows the next acquire to succeed immediately.
        drop(s0);
        let s2 = acquire_os_slot(&slot_dir, 2, Some(Instant::now() + Duration::from_secs(2)))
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
            let _permit = gate.acquire(1, None).unwrap();
            panic!("simulated test failure while holding browser permit");
        })
        .join();
        let _next = gate
            .acquire(1, Some(Instant::now() + Duration::from_secs(1)))
            .expect("permit released cleanly after panic");
    }
}
