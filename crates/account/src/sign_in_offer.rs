//! Whether the CLI may name sign-in and Pro at all. Before launch nothing published may
//! invite anyone to sign in, so the account service says when it's open: the
//! boolean `impeccable_sign_in_open` in its OAuth metadata. Missing, offline or
//! any error reads as closed. (`impeccable_sign_in_offered`, which 4.13.4 and before
//! read to pitch Pro at install, stays false for good: REN-3177.)

use crate::config::Account;
use crate::http::Client;
use impeccable_common::Io;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Kill switch: true never offers sign-in, whatever the service says.
pub const NEVER_OFFER_SIGN_IN: bool = false;

const FIELD: &str = "impeccable_sign_in_open";
/// A read is kept a day; a failed one an hour, so a brief outage doesn't hide the offer all day.
const KEEP: u64 = 86_400;
const KEEP_FAILED: u64 = 3_600;
/// Short: install, a critique save and loop connect wait on it at most once a day.
const DEADLINE: Duration = Duration::from_secs(2);
/// Boots that find the answer stale within this long of a started refresh start no other.
const REFRESH_SPACING: u64 = 60;

/// Whether sign-in may be offered here: install, a critique save and loop connect ask this first.
pub fn sign_in_offered(io: &Io) -> bool {
    offered_for(&io.env, &io.cwd)
}

/// The same, for the account an env names (Loop connects to a chosen one).
pub fn offered_for(env: &HashMap<String, String>, cwd: &Path) -> bool {
    let Some(account) = open(env) else { return false };
    match cached(&account) {
        Some((offered, true)) => offered,
        _ if may_read(env, cwd, &account) => refresh_within(account, DEADLINE),
        _ => false,
    }
}

/// An inline read waits at most `limit` on the clock, name lookup included; a later
/// answer is still kept for the next run.
fn refresh_within(account: Account, limit: Duration) -> bool {
    let dir = account.dir();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(refresh(&account));
    });
    rx.recv_timeout(limit).unwrap_or_else(|_| {
        // No answer in time counts as a failed read: closed, and not asked again for an hour.
        keep(&dir, false, now() + KEEP_FAILED);
        false
    })
}

/// The day's answer from the file alone, for `--help`: no network and no refresh started.
/// Missing, stale or unreadable reads as closed.
pub fn sign_in_offered_cached(io: &Io) -> bool {
    !NEVER_OFFER_SIGN_IN && open(&io.env).and_then(|account| cached(&account)).is_some_and(|(offered, fresh)| offered && fresh)
}

/// For `context`, which boots every skill run and so spends no network time: the
/// day's answer only. A stale or missing one reads as closed for this boot and is
/// refreshed in the background, as `pro-refresh` is.
pub fn sign_in_offered_at_boot(io: &Io) -> bool {
    let Some(account) = open(&io.env) else { return false };
    match cached(&account) {
        Some((offered, true)) => offered,
        _ => {
            if may_read(&io.env, &io.cwd, &account) {
                spawn_refresh(&account);
            }
            false
        }
    }
}

/// The last answer on file even past its day, for the CLI's own help (`plan_hint::last_known`):
/// a lapsed one starts the background read `context` starts. Missing reads as closed and
/// starts nothing, so a machine that never heard the answer stays as it was.
pub(crate) fn offered_last_known(io: &Io) -> bool {
    let Some(account) = open(&io.env) else { return false };
    let Some((offered, fresh)) = cached(&account) else { return false };
    if !fresh && may_read(&io.env, &io.cwd, &account) {
        spawn_refresh(&account);
    }
    offered
}

/// Hidden verb `sign-in-offer-refresh`: one read of the service's answer, kept for the day.
pub fn run_refresh(_args: &[String], io: &mut Io) -> i32 {
    match open(&io.env) {
        Some(account) => i32::from(!refresh(&account)),
        None => 1,
    }
}

/// The account to ask, unless a switch has sign-in closed. Either switch only ever
/// closes: nothing here can open sign-in before the service does.
fn open(env: &HashMap<String, String>) -> Option<Account> {
    let off = env.get("IMPECCABLE_NO_SIGN_IN_OFFER").is_some_and(|v| !v.is_empty() && v != "0");
    if NEVER_OFFER_SIGN_IN || off {
        return None;
    }
    Account::from_env(env).ok()
}

/// With usage data off, a signed-out machine sends the account service nothing it
/// didn't ask for; a signed-in one already talks to it.
fn may_read(env: &HashMap<String, String>, cwd: &Path, account: &Account) -> bool {
    !impeccable_context::telemetry::telemetry_disabled(env, &cwd.to_string_lossy())
        || crate::store::Store::new(account).try_state().ok().flatten().is_some_and(|s| s.signed_in)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The kept answer and whether it is still current.
fn cached(account: &Account) -> Option<(bool, bool)> {
    let s = std::fs::read_to_string(account.dir().join("sign-in-open")).ok()?;
    let (offered, until) = s.trim().split_once(' ')?;
    Some((offered == "1", now() < until.parse::<u64>().ok()?))
}

fn refresh(account: &Account) -> bool {
    let url = format!("{}/.well-known/oauth-authorization-server", account.issuer);
    let read = Client::with_deadline(account, DEADLINE).get_json(&url, None).ok();
    let offered = read.as_ref().is_some_and(|doc| {
        doc.get("issuer").and_then(|v| v.as_str()) == Some(account.issuer.as_str())
            && doc.get(FIELD) == Some(&serde_json::Value::Bool(true))
    });
    keep(&account.dir(), offered, now() + if read.is_some() { KEEP } else { KEEP_FAILED });
    offered
}

/// Keeps the answer in a metadata document that was read for something else, such as signing in.
pub(crate) fn heard(account: &Account, doc: &serde_json::Value) {
    keep(&account.dir(), doc.get(FIELD) == Some(&serde_json::Value::Bool(true)), now() + KEEP);
}

/// Atomic: a reader sees the old answer or the whole new one.
fn keep(dir: &Path, offered: bool, until: u64) {
    if crate::store::private_dir(dir).is_ok() {
        let line = format!("{} {until}\n", u8::from(offered));
        let _ = crate::store::write_private(&dir.join("sign-in-open"), line.as_bytes());
    }
}

fn spawn_refresh(account: &Account) {
    let Ok(me) = std::env::current_exe() else { return };
    if crate::store::private_dir(&account.dir()).is_err() {
        return;
    }
    if !claim(&account.dir(), "sign-in-open", now() / REFRESH_SPACING) {
        return;
    }
    let mut cmd = std::process::Command::new(me);
    cmd.arg("sign-in-offer-refresh")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    impeccable_common::proc::detach(&mut cmd);
    // The protected spawn: on Windows a plain spawn inherits the caller's output pipes, so a
    // script capturing `--help` would wait for this read.
    let _ = impeccable_common::proc::spawn_worker(&mut cmd);
}

/// Boots that find a kept answer stale within this long of a started refresh start no other.
pub(crate) const REFRESH_SPACING_SECS: u64 = REFRESH_SPACING;

/// Creating this minute's marker is the claim, so boots at once start one refresh of the
/// file `name`. Earlier minutes' markers go; a later minute's stays.
pub(crate) fn claim(dir: &Path, name: &str, minute: u64) -> bool {
    let prefix = format!("{name}.started-");
    let current = dir.join(format!("{prefix}{minute}"));
    if std::fs::OpenOptions::new().write(true).create_new(true).open(&current).is_err() {
        return false;
    }
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let started = name.to_str().and_then(|n| n.strip_prefix(prefix.as_str()));
        // Only earlier minutes: a boot that read the clock just before a minute turned
        // must not delete the next minute's claim.
        if started.and_then(|m| m.parse::<u64>().ok()).is_some_and(|m| m < minute) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::claim;

    #[test]
    fn a_boot_late_in_one_minute_leaves_the_next_minutes_claim_alone() {
        let dir = std::env::temp_dir().join(format!("sign-in-offer-claim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let claim = |minute| claim(&dir, "sign-in-open", minute);
        assert!(claim(10));
        // A boot that read the clock in minute 9 claims after minute 10's boot did.
        assert!(claim(9));
        assert!(!claim(10), "minute 10 already has its refresh");
        assert!(claim(11));
        // Another file's refresh is claimed apart, and leaves this one's marker alone.
        assert!(super::claim(&dir, "plan", 11));
        let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        left.sort();
        assert_eq!(left, ["plan.started-11", "sign-in-open.started-11"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
