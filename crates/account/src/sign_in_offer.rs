//! Whether the CLI may offer sign-in at all. Before launch nothing published may
//! invite anyone to sign in, so the account service says when it's open: the
//! boolean `impeccable_sign_in_offered` in its OAuth metadata. Missing, offline or
//! any error reads as closed.

use crate::config::Account;
use crate::http::Client;
use impeccable_common::Io;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Kill switch: true never offers sign-in, whatever the service says.
pub const NEVER_OFFER_SIGN_IN: bool = false;

const FIELD: &str = "impeccable_sign_in_offered";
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
        _ if may_read(env, cwd, &account) => refresh(&account),
        _ => false,
    }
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
    let s = std::fs::read_to_string(account.dir().join("sign-in-offered")).ok()?;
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
    let until = now() + if read.is_some() { KEEP } else { KEEP_FAILED };
    if crate::store::private_dir(&account.dir()).is_ok() {
        let _ = std::fs::write(account.dir().join("sign-in-offered"), format!("{} {until}\n", u8::from(offered)));
    }
    offered
}

fn spawn_refresh(account: &Account) {
    let Ok(me) = std::env::current_exe() else { return };
    if crate::store::private_dir(&account.dir()).is_err() {
        return;
    }
    // Many boots at once start one refresh: the newest start is the claim.
    let started = account.dir().join("sign-in-offered.started");
    let recent = std::fs::metadata(&started)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age.as_secs() < REFRESH_SPACING);
    if recent || std::fs::write(&started, now().to_string()).is_err() {
        return;
    }
    let mut cmd = std::process::Command::new(me);
    cmd.arg("sign-in-offer-refresh")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    impeccable_common::proc::detach(&mut cmd);
    let _ = cmd.spawn();
}
