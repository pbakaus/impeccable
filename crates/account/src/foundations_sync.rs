//! Foundations results upload: after a full scan of a git work tree's top (`impeccable detect`, `impeccable
//! foundations`), a signed-in CLI whose grant carries foundations consent and whose `foundations` upload kind is on
//! sends that scan's foundations states to `POST /cli/v1/foundations`: the repository's key and name and one state per
//! check, never code or file names. `CI` and a telemetry opt-out beat the switch. It never changes what the scan
//! printed or its exit code: it runs after the output, with one two-second deadline.
use crate::config::Account;
use crate::http::Client;
use crate::repo::{uuid, Repo, Was};
use crate::session::Session;
use impeccable_common::Io;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Whether a full scan could upload its foundations at all, from the environment, the switch and the saved sign-in
/// alone (no keychain, git or network), so a scan that can't upload doesn't work them out.
pub fn wanted(io: &Io) -> bool {
    io.env.get("CI").is_none_or(|v| v.is_empty())
        && crate::uploads::signed_in(io)
        && Account::from_env(&io.env).is_ok_and(|a| crate::uploads::on(&a).contains(&crate::uploads::Kind::Foundations))
}

/// Whether the saved grant carries foundations consent, from the saved sign-in state alone.
pub fn consented(io: &Io) -> bool {
    let Ok(account) = Account::from_env(&io.env) else {
        return false;
    };
    crate::store::Store::new(&account)
        .state()
        .is_some_and(|s| s.signed_in && s.foundations)
}

/// Upload the foundations states `items` that a scan of `root` started at `started` found. The caller has checked
/// [`wanted`]; `quiet` keeps every line off stderr.
pub fn after_scan(io: &mut Io, root: &Path, items: &BTreeMap<String, String>, started: SystemTime, quiet: bool) {
    // A telemetry opt-out here or in the scanned root's own config wins over the switch, and says so once a day.
    let opted_out = |dir: &Path| impeccable_context::telemetry::opt_out_reason(&io.env, &dir.to_string_lossy()).is_some();
    if opted_out(root) || opted_out(&io.cwd) {
        if !quiet {
            if let Some(line) = crate::critiques::opt_out_nudge(io, root) { io.err(&line); }
        }
        return;
    }
    if !crate::uploads::allowed(io, crate::uploads::Kind::Foundations, Some(root)) {
        return;
    }
    let Ok(account) = Account::from_env(&io.env) else {
        return;
    };
    let Ok(mut session) = Session::load(&account) else {
        if !quiet { io.err("Not saved to Impeccable: your sign-in could not be read. Run npx impeccable login.\n"); }
        return;
    };
    if !session.state.foundations {
        // An older sign-in without the consent: one notice, once the service offers it.
        crate::stale_grant::emit(io, &account, session.state.login, Some(crate::oauth::FOUNDATIONS_SCOPE), Duration::from_secs(2), quiet);
        return;
    }
    let Some(repo) = Repo::of(&root.to_string_lossy(), &io.env) else {
        return;
    };
    // A busy sign-in (another command mid-refresh) skips this upload rather than holding the scan on the lock.
    let Ok(token) = session.access_token_within(Duration::ZERO) else {
        if !quiet { io.err("Not saved to Impeccable: your sign-in could not be renewed. Run npx impeccable login.\n"); }
        return;
    };
    // `uploads off foundations` may have run while the scan did.
    if !crate::uploads::allowed(io, crate::uploads::Kind::Foundations, Some(root)) {
        return;
    }
    let scanned = started.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0);
    let mut body = json!({
        "version": 1,
        "scanId": uuid(),
        "repoKey": repo.key,
        "scannedAt": impeccable_context::util::iso_from_ms(scanned),
        "productType": null,
        "items": items,
    });
    crate::repo::name_body(&mut body, repo.label.as_deref());
    Was::put(repo.was.as_ref(), &mut body);
    // One request, one deadline, no retry: a switched-off route (404) or any other failure is reported.
    match Client::with_deadline(&account, Duration::from_secs(2)).post_json(&format!("{}/cli/v1/foundations", account.issuer), &token, body) {
        Ok(answer) => {
            Was::settled(repo.was.as_ref());
            crate::receipt::saved_first(
                io,
                crate::receipt::landed(&answer, crate::receipt::page(&account, "foundations", repo.label.as_deref())),
                quiet,
            );
            crate::receipt::next(io, &answer, quiet);
        }
        Err(error) => crate::receipt::failed_upload(io, "Foundations", &error, quiet),
    }
}
