//! One fresh-sign-in notice shared by all uploads on this issuer and login.
use crate::{
    config::Account,
    http::Client,
    oauth,
    store::{self, State, Store},
};
use impeccable_common::Io;
use std::time::Duration;

pub(crate) fn notice(env: &std::collections::HashMap<String, String>) -> String {
    format!(
        "Saving to your Impeccable account needs a fresh sign-in. Run {} to turn it on.\n",
        crate::next_step::login_command(env)
    )
}
const DEADLINE: Duration = Duration::from_secs(2);

/// `within` is what is left of the caller's own wait: the check never extends it.
/// Returns `Some(true)` when the service explicitly advertises `scope`, `Some(false)` when
/// metadata was read and omits `scope`, or `None` when metadata could not be read in time.
pub(crate) fn offers_checked(account: &Account, scope: &str, within: Duration) -> Option<bool> {
    if within.is_zero() {
        return None;
    }
    let account = account.clone();
    let scope = scope.to_string();
    // Metadata is a credential-free read. Bound DNS as well as HTTP without
    // leaving an upload running after the caller stops waiting.
    crate::session::read_within(within, move || {
        oauth::metadata(&Client::with_deadline(&account, within), &account)
            .ok()
            .map(|m| offered(&m, &scope))
    })
    .flatten()
}

/// `within` is what is left of the caller's own wait: the check never extends it.
pub(crate) fn offers(account: &Account, scope: &str, within: Duration) -> bool {
    offers_checked(account, scope, within).unwrap_or(false)
}

/// The scopes a sign-in asks for beyond the base ones, each only while the service
/// lists it (`oauth::scopes`).
const OPTIONAL: [&str; 6] = [
    "setup:write",
    oauth::DESIGN_SCOPE,
    oauth::DESIGN_READ_SCOPE,
    oauth::CRITIQUES_SCOPE,
    oauth::TASTE_READ_SCOPE,
    oauth::WORLDS_SCOPE,
];

fn offered(m: &oauth::Metadata, scope: &str) -> bool {
    match scope {
        oauth::TASTE_READ_SCOPE => m.taste,
        oauth::DESIGN_SCOPE => m.design,
        oauth::DESIGN_READ_SCOPE => m.design_read,
        oauth::CRITIQUES_SCOPE => m.critiques,
        oauth::WORLDS_SCOPE => m.worlds,
        oauth::JOURNEYS_SCOPE => m.journeys,
        "setup:write" => m.setup,
        other => m.mcp.contains(&other),
    }
}


fn holds(account: &Account, state: &State, scope: &str) -> bool {
    match scope {
        oauth::TASTE_READ_SCOPE => state.taste,
        "setup:write" => store::read_private(&account.dir().join("setup-grant.json"))
            .ok()
            .flatten()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .is_some_and(|g| g["login"] == state.login && g["allowed"] == true),
        _ => state.scopes.iter().any(|s| s == scope),
    }
}

/// Whether a fresh sign-in would add a scope this one lacks and the service now offers:
/// then `login` signs in again rather than saying it already is.
/// Every scope `oauth::scopes` can ask for is checked, against one metadata read.
pub(crate) fn fresh_sign_in_adds(account: &Account, state: &State) -> bool {
    // The MCP scopes (`impeccable mcp`, REN-2053) too, where the service offers them.
    let missing: Vec<&str> = OPTIONAL
        .into_iter()
        .chain(oauth::MCP_SCOPES)
        .filter(|scope| !holds(account, state, scope))
        .collect();
    if missing.is_empty() {
        return false;
    }
    let account = account.clone();
    crate::session::read_within(DEADLINE, move || {
        oauth::metadata(&Client::with_deadline(&account, DEADLINE), &account)
            .is_ok_and(|m| missing.iter().any(|scope| offered(&m, scope)))
    })
    .unwrap_or(false)
}

pub(crate) fn status(io: &Io, scope: &str) -> bool {
    status_checked(io, scope).unwrap_or(false)
}

/// [`status`], with `None` when the metadata read it needed did not answer in time.
pub(crate) fn status_checked(io: &Io, scope: &str) -> Option<bool> {
    let Ok(account) = Account::from_env(&io.env) else {
        return Some(false);
    };
    match Store::new(&account).state() {
        Some(s) if s.signed_in && !holds(&account, &s, scope) => offers_checked(&account, scope, DEADLINE),
        _ => Some(false),
    }
}

fn notice_path(account: &Account, login: u64) -> std::path::PathBuf {
    account.dir().join(format!("stale-grant-notice-{login}"))
}

/// A feature told the person to sign in again in its own words, so the shared
/// notice is not owed on this login any more.
pub(crate) fn mark_shown(account: &Account, login: u64) {
    let _ = store::write_private(&notice_path(account, login), b"shown");
}

/// `scope` is absent when the caller already has the service's refusal as evidence.
/// `within` is what is left of the upload's wait; with none left the notice stays owed.
pub(crate) fn emit(
    io: &mut Io,
    account: &Account,
    login: u64,
    scope: Option<&str>,
    within: Duration,
    quiet: bool,
) {
    if quiet {
        return;
    }
    let store = Store::new(account);
    let path = notice_path(account, login);
    let shown = || store::read_private(&path).ok().flatten().is_some();
    if shown() {
        return;
    }
    // The metadata read happens before the sign-in lock, so a slow service
    // never holds up a concurrent sign-in or token refresh.
    if scope.is_some_and(|s| !offers(account, s, within)) {
        return;
    }
    // Serialize across features and processes, and reject a replaced sign-in.
    let Ok(_lock) = store.lock_for(Duration::ZERO) else {
        return;
    };
    if shown()
        || !store.state().is_some_and(|s| {
            s.signed_in && s.login == login && scope.is_none_or(|scope| !holds(account, &s, scope))
        })
    {
        return;
    }
    // Do not print if persistence fails: this notice must be at most once.
    if store::write_private(&path, b"shown").is_ok() {
        io.err(&notice(&io.env));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(account: &Account, login: u64) -> State {
        State {
            schema: 1,
            taste: false,
            scopes: vec![],
            issuer: account.issuer.clone(),
            generation: login,
            signed_in: true,
            backend: store::Backend::File,
            token_endpoint: format!("{}/oauth/token", account.issuer),
            revocation_endpoint: None,
            login,
            subject: None,
            signed_out_at: 0,
            file_until_signed: false,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
        }
    }

    #[test]
    fn taste_is_offered_and_noticed_once_for_an_older_sign_in() {
        use crate::http::Client;
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let issuer = format!("http://{}", listener.local_addr().unwrap());
        let home = std::env::temp_dir().join(format!("taste-stale-{}", oauth::random_b64(12)));
        let account = Account { home: home.clone(), issuer: issuer.clone() };
        let server = std::thread::spawn(move || {
            // One explicit offers check, then the first notice's metadata check.
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0; 8192];
                let _ = stream.read(&mut buf);
                let body = serde_json::json!({
                    "issuer":issuer, "authorization_endpoint":format!("{issuer}/authorize"),
                    "token_endpoint":format!("{issuer}/token"),
                    "code_challenge_methods_supported":["S256"],
                    "authorization_response_iss_parameter_supported":true,
                    "impeccable_taste_beta":false,
                    "scopes_supported":["taste:read"]
                }).to_string();
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
            }
        });
        let store = Store::new(&account);
        store.write_state(&state(&account, 1)).unwrap();
        assert!(oauth::metadata(&Client::new(&account), &account).unwrap().taste);
        let (mut io, cap) = Io::captured("", home.clone(), Default::default());
        emit(&mut io, &account, 1, Some(oauth::TASTE_READ_SCOPE), DEADLINE, false);
        emit(&mut io, &account, 1, Some(oauth::TASTE_READ_SCOPE), DEADLINE, false);
        assert_eq!(&*cap.stderr.borrow(), notice(&Default::default()).as_bytes());
        let mut granted = state(&account, 1);
        granted.taste = true;
        assert!(holds(&account, &granted, oauth::TASTE_READ_SCOPE));
        server.join().unwrap();
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn quiet_leaves_notice_owed_and_features_share_one_marker_per_sign_in() {
        let home = std::env::temp_dir().join(format!("stale-notice-{}", oauth::random_b64(12)));
        let account = Account {
            home: home.clone(),
            issuer: "http://127.0.0.1:1".into(),
        };
        let store = Store::new(&account);
        let lock = store.lock().unwrap();
        store.write_state(&state(&account, 1)).unwrap();
        drop(lock);
        let (mut io, cap) = Io::captured("", home.clone(), Default::default());
        emit(&mut io, &account, 1, None, DEADLINE, true);
        assert!(cap.stderr.borrow().is_empty());
        emit(&mut io, &account, 1, None, DEADLINE, false);
        assert_eq!(&*cap.stderr.borrow(), notice(&Default::default()).as_bytes());
        // A scope-gated feature shares the one marker, without metadata I/O.
        emit(&mut io, &account, 1, Some(oauth::CRITIQUES_SCOPE), DEADLINE, false);
        emit(&mut io, &account, 1, None, DEADLINE, false);
        assert_eq!(&*cap.stderr.borrow(), notice(&Default::default()).as_bytes());
        store.write_state(&state(&account, 2)).unwrap();
        emit(&mut io, &account, 1, None, DEADLINE, false);
        assert_eq!(&*cap.stderr.borrow(), notice(&Default::default()).as_bytes());
        emit(&mut io, &account, 2, None, DEADLINE, false);
        assert_eq!(&*cap.stderr.borrow(), notice(&Default::default()).repeat(2).as_bytes());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn no_time_left_skips_the_metadata_read_and_leaves_the_notice_owed() {
        // Catches (review, Greptile on 44c6aa146): the check starting a fresh
        // two-second wait after the upload had already spent its own.
        let home = std::env::temp_dir().join(format!("stale-budget-{}", oauth::random_b64(12)));
        // A non-routable address: any metadata read here would hang, not fail fast.
        let account = Account {
            home: home.clone(),
            issuer: "http://10.255.255.1".into(),
        };
        let store = Store::new(&account);
        let lock = store.lock().unwrap();
        store.write_state(&state(&account, 1)).unwrap();
        drop(lock);
        let started = std::time::Instant::now();
        assert!(!offers(&account, oauth::CRITIQUES_SCOPE, Duration::ZERO));
        let (mut io, cap) = Io::captured("", home.clone(), Default::default());
        emit(&mut io, &account, 1, Some(oauth::CRITIQUES_SCOPE), Duration::ZERO, false);
        assert!(started.elapsed() < Duration::from_millis(500));
        assert!(cap.stderr.borrow().is_empty());
        assert!(!account.dir().join("stale-grant-notice-1").exists());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn concurrent_features_print_at_most_once() {
        let home = std::env::temp_dir().join(format!("stale-race-{}", oauth::random_b64(12)));
        let account = Account {
            home: home.clone(),
            issuer: "http://127.0.0.1:1".into(),
        };
        let store = Store::new(&account);
        let lock = store.lock().unwrap();
        store.write_state(&state(&account, 1)).unwrap();
        drop(lock);
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let workers: Vec<_> = (0..8)
            .map(|_| {
                let account = account.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    let (mut io, cap) = Io::captured("", account.home.clone(), Default::default());
                    barrier.wait();
                    emit(&mut io, &account, 1, None, DEADLINE, false);
                    let output = cap.stderr.borrow().clone();
                    output
                })
            })
            .collect();
        let output: Vec<_> = workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect();
        assert_eq!(output, notice(&Default::default()).as_bytes());
        std::fs::remove_dir_all(home).unwrap();
    }
}
