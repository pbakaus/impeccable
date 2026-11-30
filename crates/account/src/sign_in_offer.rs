//! Whether the CLI may offer sign-in at all. Before launch nothing published may
//! invite anyone to sign in, so the account service says when it's open: the
//! boolean `impeccable_sign_in_offered` in its OAuth metadata. Missing, offline or
//! any error reads as closed.

use crate::config::Account;
use crate::http::Client;
use impeccable_common::Io;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Kill switch: true never offers sign-in, whatever the service says.
pub const NEVER_OFFER_SIGN_IN: bool = false;

const FIELD: &str = "impeccable_sign_in_offered";
/// A read is kept a day; a failed one an hour, so a brief outage doesn't hide the offer all day.
const KEEP: u64 = 86_400;
const KEEP_FAILED: u64 = 3_600;
/// Short: context and install wait on it at most once a day.
const DEADLINE: Duration = Duration::from_secs(2);

/// Whether sign-in may be offered here: login lines, nudges and the install offer ask this first.
pub fn sign_in_offered(io: &Io) -> bool {
    offered_for(&io.env)
}

/// The same, for the account an env names (Loop connects to a chosen one).
pub fn offered_for(env: &std::collections::HashMap<String, String>) -> bool {
    // Either switch only ever closes: nothing here can open sign-in before the service does.
    if NEVER_OFFER_SIGN_IN || env.get("IMPECCABLE_NO_SIGN_IN_OFFER").is_some_and(|v| !v.is_empty() && v != "0") {
        return false;
    }
    let Ok(account) = Account::from_env(env) else { return false };
    let path = account.dir().join("sign-in-offered");
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if let Some((offered, until)) = std::fs::read_to_string(&path).ok().and_then(|s| {
        let (offered, until) = s.trim().split_once(' ')?;
        Some((offered == "1", until.parse::<u64>().ok()?))
    }) {
        if now < until {
            return offered;
        }
    }
    let url = format!("{}/.well-known/oauth-authorization-server", account.issuer);
    let read = Client::with_deadline(&account, DEADLINE).get_json(&url, None).ok();
    let offered = read.as_ref().is_some_and(|doc| {
        doc.get("issuer").and_then(|v| v.as_str()) == Some(account.issuer.as_str())
            && doc.get(FIELD) == Some(&serde_json::Value::Bool(true))
    });
    let until = now + if read.is_some() { KEEP } else { KEEP_FAILED };
    if crate::store::private_dir(&account.dir()).is_ok() {
        let _ = std::fs::write(&path, format!("{} {until}\n", if offered { 1 } else { 0 }));
    }
    offered
}
