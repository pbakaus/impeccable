//! Pro refresh and the offline dispatch decision, against the fake service.
mod support;
use impeccable_account::config::Account;
use impeccable_account::{login, logout};
use impeccable_account::pro::verify::{parse_keyring, Keyring};
use impeccable_account::pro::{
    decide, forget, not_ready_message, refresh, report_after_sign_in, Decision, Refreshed,
    WHY_EXPIRED, WHY_NOT_ENTITLED, WHY_NOT_READY, WHY_UNVERIFIED,
};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use support::fake::*;

const DAY: u64 = 86400;

struct Setup {
    fake: Fake,
    env: HashMap<String, String>,
    account: Account,
    keys: Keyring,
    release: ring::signature::Ed25519KeyPair,
    lease_key: ring::signature::Ed25519KeyPair,
}

/// Signed in, with a release and lease key the test generated.
fn setup(name: &str) -> Setup {
    let fake = Fake::start();
    let env = fake.env(name);
    login(&env, &mut |url| browser(url), Duration::from_secs(10)).unwrap();
    let release = keypair();
    let keys = parse_keyring(&release_keys_json("r1", &release)).unwrap();
    let lease_key = keypair();
    fake.lease_keys(&[("l1", &lease_key)]);
    Setup {
        account: Account::from_env(&env).unwrap(),
        env,
        fake,
        keys,
        release,
        lease_key,
    }
}

fn ready(s: &Setup, artifact: &[u8], lease_exp: u64) -> String {
    let sha = s.fake.publish("r1", &s.release, artifact, 1);
    s.fake.lease("l1", &s.lease_key, &sha, lease_exp);
    assert!(matches!(
        refresh(&s.account, &s.keys),
        Refreshed::Ready { .. }
    ));
    sha
}

#[test]
fn a_cached_artifact_is_not_downloaded_again() {
    // Catches: re-downloading the Pro build on every renewal (cache keyed by anything but its digest).
    let s = setup("cache-hit");
    ready(&s, b"pro build", unix_now() + DAY);
    assert!(matches!(
        refresh(&s.account, &s.keys),
        Refreshed::Ready {
            downloaded: false,
            ..
        }
    ));
    let sha = sha256_hex(b"pro build");
    assert_eq!(s.fake.hits(&format!("/cli/v1/artifact/{sha}")), 1);
    assert!(matches!(
        decide(&s.account, &s.keys, unix_now()),
        Decision::Pro { .. }
    ));
}

#[test]
fn a_manifest_with_a_bad_signature_installs_nothing() {
    // Catches: trusting a manifest (and downloading its artifact) that the pinned release key didn't sign.
    let s = setup("bad-signature");
    let sha = s.fake.publish("r1", &keypair(), b"pro build", 1);
    assert!(matches!(refresh(&s.account, &s.keys), Refreshed::Failed(_)));
    assert_eq!(s.fake.hits(&format!("/cli/v1/artifact/{sha}")), 0);
    assert!(matches!(
        decide(&s.account, &s.keys, unix_now()),
        Decision::NotReady { .. }
    ));
}

#[test]
fn not_entitled_deletes_the_lease_at_once() {
    // Catches: an explicit "not entitled" leaving the offline grace running.
    let s = setup("not-entitled");
    ready(&s, b"pro build", unix_now() + 6 * DAY);
    s.fake.route(
        "GET",
        "/cli/v1/manifest",
        403,
        vec![],
        r#"{"error":"not_entitled"}"#,
    );
    assert_eq!(refresh(&s.account, &s.keys), Refreshed::NotEntitled);
    assert!(!s.account.dir().join(format!("pro/{}-{}/current.json", impeccable_account::pro::ENGINE, impeccable_account::pro::target())).exists());
    assert!(matches!(
        decide(&s.account, &s.keys, unix_now()),
        Decision::Open {
            why: Some(WHY_NOT_ENTITLED),
            ..
        }
    ));
}

#[test]
fn an_expired_lease_runs_the_open_rules() {
    // Catches: offline grace outliving the lease's own expiry.
    let s = setup("expired");
    let exp = unix_now() + DAY;
    ready(&s, b"pro build", exp);
    assert!(matches!(
        decide(&s.account, &s.keys, exp - 10),
        Decision::Pro { .. }
    ));
    assert!(matches!(
        decide(&s.account, &s.keys, exp + 1),
        Decision::Open {
            why: Some(WHY_EXPIRED),
            ..
        }
    ));
}

#[test]
fn a_48_hour_lease_renews_in_its_last_day_not_on_every_scan() {
    // Catches (decider, 10 Nov 2026: 48-hour leases): renewing whenever less than two
    // days are left, so a 48-hour lease asks the service again every ten minutes.
    let s = setup("renew-window");
    let exp = unix_now() + 2 * DAY;
    ready(&s, b"pro build", exp);
    let renew = |at: u64| match decide(&s.account, &s.keys, at) {
        Decision::Pro { renew, .. } => renew,
        other => panic!("expected Pro, got {other:?}"),
    };
    assert!(!renew(exp - 2 * DAY + 3600), "47 hours left: no renewal yet");
    assert!(!renew(exp - DAY - 60), "just over a day left: still none");
    assert!(renew(exp - DAY + 60), "under a day left: renew");
    assert!(renew(exp - 3600), "last hour: renew");
}

#[test]
fn an_unknown_lease_key_is_refetched_once() {
    // Catches: a lease-key rotation breaking renewals, or a lease from an unpublished key being accepted.
    let s = setup("unknown-kid");
    let sha = ready(&s, b"pro build", unix_now() + DAY);
    assert_eq!(s.fake.hits("/.well-known/impeccable-cli-keys.json"), 1);

    let rotated = keypair();
    s.fake.lease("l2", &rotated, &sha, unix_now() + DAY);
    s.fake.lease_keys(&[("l2", &rotated), ("l1", &s.lease_key)]);
    assert!(matches!(
        refresh(&s.account, &s.keys),
        Refreshed::Ready { .. }
    ));
    assert_eq!(s.fake.hits("/.well-known/impeccable-cli-keys.json"), 2);

    let unpublished = keypair();
    s.fake.lease("l3", &unpublished, &sha, unix_now() + DAY);
    assert!(matches!(refresh(&s.account, &s.keys), Refreshed::Failed(_)));
    assert_eq!(s.fake.hits("/.well-known/impeccable-cli-keys.json"), 3);
}

fn artifact_path(s: &Setup, sha: &str) -> std::path::PathBuf {
    s.account
        .home
        .join("pro/artifacts")
        .join(format!("{sha}{}", std::env::consts::EXE_SUFFIX))
}

#[test]
fn a_revocation_seen_during_a_refresh_is_not_undone_by_it() {
    // Catches: a refresh that read "entitled" before a revocation installing its lease after it.
    let s = setup("revoke-mid-refresh");
    let sha = s.fake.publish("r1", &s.release, b"pro build", 1);
    s.fake.lease("l1", &s.lease_key, &sha, unix_now() + 6 * DAY);
    let gate = s.fake.hold("/cli/v1/lease");
    let (account, keys) = (s.account.clone(), s.keys.clone());
    let running = std::thread::spawn(move || refresh(&account, &keys));
    s.fake.wait_for_hits("/cli/v1/lease", 1);
    // What `whoami` does on `pro: false`.
    forget(&s.account, true);
    gate.open();
    assert_eq!(running.join().unwrap(), Refreshed::NotEntitled);
    assert!(!s.account.dir().join(format!("pro/{}-{}/current.json", impeccable_account::pro::ENGINE, impeccable_account::pro::target())).exists());
    assert!(matches!(
        decide(&s.account, &s.keys, unix_now()),
        Decision::Open {
            why: Some(WHY_NOT_ENTITLED),
            ..
        }
    ));
}

#[test]
fn a_stalled_download_does_not_hold_up_logout() {
    // Catches: a refresh holding the sign-in lock through a slow or attacker-paced download.
    let s = setup("stalled-download");
    let sha = s.fake.publish("r1", &s.release, b"pro build", 1);
    s.fake.lease("l1", &s.lease_key, &sha, unix_now() + 6 * DAY);
    let gate = s.fake.hold(&format!("/cli/v1/artifact/{sha}"));
    let (account, keys) = (s.account.clone(), s.keys.clone());
    let running = std::thread::spawn(move || refresh(&account, &keys));
    s.fake.wait_for_hits(&format!("/cli/v1/artifact/{sha}"), 1);
    let t = Instant::now();
    assert!(logout(&s.env).unwrap().is_some());
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    gate.open();
    assert_eq!(running.join().unwrap(), Refreshed::NotSignedIn);
    assert!(!s.account.dir().join(format!("pro/{}-{}/current.json", impeccable_account::pro::ENGINE, impeccable_account::pro::target())).exists());
}

#[test]
fn a_lease_from_an_earlier_sign_in_is_not_used() {
    // Catches: account A's offline lease running Pro for account B after A logs out and B signs in.
    let s = setup("earlier-sign-in");
    ready(&s, b"pro build", unix_now() + 6 * DAY);
    logout(&s.env).unwrap();
    login(&s.env, &mut |url| browser(url), Duration::from_secs(10)).unwrap();
    // The new sign-in's own refresh fails for now; the old lease must not stand in.
    s.fake
        .route("GET", "/cli/v1/manifest", 503, vec![], r#"{"error":"busy"}"#);
    assert!(matches!(
        refresh(&s.account, &s.keys),
        Refreshed::Failed(_) | Refreshed::Unavailable(_)
    ));
    assert!(matches!(
        decide(&s.account, &s.keys, unix_now()),
        Decision::NotReady { .. }
    ));
}

#[test]
fn a_revocation_does_not_lower_the_revision_floor() {
    // Catches: forgetting the lease also forgetting which revision was installed, opening a downgrade.
    let s = setup("floor");
    let new = s.fake.publish("r1", &s.release, b"pro build 2", 2);
    s.fake.lease("l1", &s.lease_key, &new, unix_now() + 6 * DAY);
    assert!(matches!(
        refresh(&s.account, &s.keys),
        Refreshed::Ready { revision: 2, .. }
    ));
    forget(&s.account, true);
    let old = s.fake.publish("r1", &s.release, b"pro build 1", 1);
    s.fake.lease("l1", &s.lease_key, &old, unix_now() + 6 * DAY);
    assert!(matches!(refresh(&s.account, &s.keys), Refreshed::Failed(_)));
    assert_eq!(s.fake.hits(&format!("/cli/v1/artifact/{old}")), 0);
}

#[cfg(unix)]
#[test]
fn a_fifo_in_place_of_the_artifact_falls_back_instead_of_hanging() {
    // Catches: a scan blocking on a FIFO (or an endless file) where the cached Pro build should be.
    let s = setup("fifo");
    let exp = unix_now() + DAY;
    let sha = ready(&s, b"pro build", exp);
    let exe = artifact_path(&s, &sha);
    std::fs::remove_file(&exe).unwrap();
    assert!(std::process::Command::new("mkfifo")
        .arg(&exe)
        .status()
        .unwrap()
        .success());
    let (account, keys) = (s.account.clone(), s.keys.clone());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send((
            decide(&account, &keys, unix_now()),
            decide(&account, &keys, exp + 1),
        ));
    });
    let (now, later) = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("decide hung on the FIFO");
    assert!(matches!(
        now,
        Decision::Open {
            why: Some(WHY_UNVERIFIED),
            ..
        }
    ));
    // An expired lease is decided before the artifact is touched.
    assert!(matches!(
        later,
        Decision::Open {
            why: Some(WHY_EXPIRED),
            ..
        }
    ));
}

fn whoami(env: &HashMap<String, String>) -> i32 {
    let (mut io, _out) = impeccable_common::Io::captured("", std::env::temp_dir(), env.clone());
    impeccable_account::run_whoami(&[], &mut io)
}

#[test]
fn whoami_seeing_pro_clears_a_stale_not_entitled_answer() {
    // Catches (review, Cursor): after a plan upgrade, whoami says Pro is included while scans keep the open rules on an old "not entitled".
    let s = setup("whoami-upgrade");
    s.fake.knobs.lock().unwrap().entitled = false;
    assert_eq!(whoami(&s.env), 0);
    assert!(matches!(decide(&s.account, &s.keys, unix_now()), Decision::Open { why: Some(WHY_NOT_ENTITLED), .. }));
    s.fake.knobs.lock().unwrap().entitled = true;
    assert_eq!(whoami(&s.env), 0);
    assert!(matches!(
        decide(&s.account, &s.keys, unix_now()),
        Decision::NotReady { renew: true }
    ));
}

#[test]
fn an_answer_about_an_earlier_sign_in_leaves_the_current_one_alone() {
    // Catches (review, Greptile): whoami's "not entitled" for sign-in A, arriving after sign-in B installed Pro, wiping B.
    let s = setup("stale-answer");
    let earlier = impeccable_account::store::Store::new(&s.account).state().unwrap().login;
    login(&s.env, &mut |url| browser(url), Duration::from_secs(10)).unwrap();
    ready(&s, b"pro build", unix_now() + 6 * DAY);
    impeccable_account::pro::settle(&s.account, earlier, false);
    assert!(matches!(decide(&s.account, &s.keys, unix_now()), Decision::Pro { .. }));
    let current = impeccable_account::store::Store::new(&s.account).state().unwrap().login;
    impeccable_account::pro::settle(&s.account, current, false);
    assert!(matches!(decide(&s.account, &s.keys, unix_now()), Decision::Open { why: Some(WHY_NOT_ENTITLED), .. }));
}

#[test]
fn whoami_keeps_the_retry_clock_when_there_was_no_denial() {
    // Catches (review, Greptile): every whoami deleting the retry clocks, so a failing Pro install retries on every scan.
    let s = setup("whoami-keeps-clock");
    let install = s.account.dir().join(format!("pro/{}-{}", impeccable_account::pro::ENGINE, impeccable_account::pro::target()));
    std::fs::create_dir_all(&install).unwrap();
    std::fs::write(install.join("attempt"), unix_now().to_string()).unwrap();
    assert_eq!(whoami(&s.env), 0);
    assert!(install.join("attempt").exists(), "no earlier denial, so the clock stays");
}

#[test]
fn a_stale_answer_never_forgets_when_the_sign_in_lock_is_busy() {
    // Catches (review, Cursor): settle falling back to forgetting, unchecked, when the lock wait runs out.
    let s = setup("stale-answer-busy-lock");
    let earlier = impeccable_account::store::Store::new(&s.account).state().unwrap().login;
    login(&s.env, &mut |url| browser(url), Duration::from_secs(10)).unwrap();
    ready(&s, b"pro build", unix_now() + 6 * DAY);
    let store = impeccable_account::store::Store::new(&s.account);
    let held = store.lock().unwrap();
    let started = Instant::now();
    impeccable_account::pro::settle(&s.account, earlier, false);
    assert!(started.elapsed() < Duration::from_secs(30), "settle gave up waiting in {:?}", started.elapsed());
    drop(held);
    assert!(matches!(decide(&s.account, &s.keys, unix_now()), Decision::Pro { .. }));
}

#[test]
fn a_denial_for_the_current_sign_in_applies_even_while_the_lock_is_busy() {
    // Catches (review, Greptile): a token refresh holding the lock making settle drop a real "not entitled", leaving the lease usable.
    let s = setup("denial-busy-lock");
    ready(&s, b"pro build", unix_now() + 6 * DAY);
    let current = impeccable_account::store::Store::new(&s.account).state().unwrap().login;
    let store = impeccable_account::store::Store::new(&s.account);
    let held = store.lock().unwrap();
    impeccable_account::pro::settle(&s.account, current, false);
    assert!(matches!(decide(&s.account, &s.keys, unix_now()), Decision::Open { why: Some(WHY_NOT_ENTITLED), .. }));
    drop(held);
}

#[test]
fn an_old_denial_neither_replaces_a_current_one_nor_blocks_a_current_install() {
    // Catches (review, Greptile and Cursor): one shared marker, so an old sign-in's denial overwrote the current one's, or aborted its install.
    let s = setup("denials-per-sign-in");
    let earlier = impeccable_account::store::Store::new(&s.account).state().unwrap().login;
    login(&s.env, &mut |url| browser(url), Duration::from_secs(10)).unwrap();
    let current = impeccable_account::store::Store::new(&s.account).state().unwrap().login;
    let store = impeccable_account::store::Store::new(&s.account);
    // An old answer recorded while the lock is busy doesn't stop this sign-in's install.
    let held = store.lock().unwrap();
    impeccable_account::pro::settle(&s.account, earlier, false);
    drop(held);
    ready(&s, b"pro build", unix_now() + 6 * DAY);
    assert!(matches!(decide(&s.account, &s.keys, unix_now()), Decision::Pro { .. }));
    // A current denial, then an old one landing last: the current one stands.
    let held = store.lock().unwrap();
    impeccable_account::pro::settle(&s.account, current, false);
    impeccable_account::pro::settle(&s.account, earlier, false);
    drop(held);
    assert!(matches!(decide(&s.account, &s.keys, unix_now()), Decision::Open { why: Some(WHY_NOT_ENTITLED), .. }));
}

#[test]
fn a_denial_recorded_while_an_install_waits_is_not_erased_by_it() {
    // Catches (review, Greptile P1 on #1299): an install holding the sign-in lock while it waits on the
    // revision floor, settle timing out and recording a denial without the lock, then the install
    // deleting that newer denial, so scans kept the Pro lease.
    let s = setup("denial-during-install");
    let sha = s.fake.publish("r1", &s.release, b"pro build", 1);
    s.fake.lease("l1", &s.lease_key, &sha, unix_now() + 6 * DAY);
    let current = impeccable_account::store::Store::new(&s.account).state().unwrap().login;
    // Another account's refresh holds the shared revision floor.
    let floor_lock = s.account.home.join("pro").join(format!(
        "floor-{}-{}.lock",
        impeccable_account::pro::ENGINE,
        impeccable_account::pro::target()
    ));
    std::fs::create_dir_all(floor_lock.parent().unwrap()).unwrap();
    let held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&floor_lock)
        .unwrap();
    held.lock().unwrap();
    let (account, keys) = (s.account.clone(), s.keys.clone());
    let running = std::thread::spawn(move || refresh(&account, &keys));
    // The install now holds the sign-in lock, so this denial is recorded without it.
    let deadline = Instant::now() + Duration::from_secs(20);
    while impeccable_account::store::Store::new(&s.account).lock_for(Duration::ZERO).is_ok() {
        assert!(Instant::now() < deadline, "the install never took the sign-in lock");
        std::thread::sleep(Duration::from_millis(20));
    }
    impeccable_account::pro::settle(&s.account, current, false);
    drop(held);
    let _ = running.join().unwrap();
    assert!(matches!(
        decide(&s.account, &s.keys, unix_now()),
        Decision::Open { why: Some(WHY_NOT_ENTITLED), .. }
    ));
}

#[test]
fn a_sign_in_that_fails_to_save_leaves_the_current_pro_state_alone() {
    // Catches (review, Cursor on #1299): login clearing the Pro install before saving the new
    // sign-in, so a failed save left `whoami` signed in but scans on the open rules.
    let s = setup("failed-relogin-keeps-pro");
    ready(&s, b"pro build", unix_now() + 6 * DAY);
    assert!(matches!(decide(&s.account, &s.keys, unix_now()), Decision::Pro { .. }));
    // The new secret can't be written: a directory where the file goes.
    let secret = s.account.dir().join("credentials.json");
    std::fs::remove_file(&secret).unwrap();
    std::fs::create_dir(&secret).unwrap();
    assert!(login(&s.env, &mut |url| browser(url), Duration::from_secs(10)).is_err());
    assert!(matches!(decide(&s.account, &s.keys, unix_now()), Decision::Pro { .. }));
}

fn engine_parts() -> (u64, u64, u64) {
    let mut parts = impeccable_account::pro::ENGINE.split('.');
    let major = parts.next().unwrap().parse().unwrap();
    let minor = parts.next().unwrap().parse().unwrap();
    let patch = parts.next().unwrap().parse().unwrap();
    (major, minor, patch)
}

fn prev_engine(delta: u64) -> String {
    let (major, minor, patch) = engine_parts();
    assert!(patch >= delta, "ENGINE patch {patch} < {delta}");
    format!("{major}.{minor}.{}", patch - delta)
}

fn write_private_file(path: &std::path::Path, bytes: &[u8]) {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(path, bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
}

fn write_jwks(s: &Setup, kid: &str, key: &ring::signature::Ed25519KeyPair) {
    use ring::signature::KeyPair;
    let jwks = serde_json::json!({
        "keys": [{
            "kty": "OKP",
            "crv": "Ed25519",
            "x": b64(key.public_key().as_ref()),
            "kid": kid,
            "use": "sig",
            "alg": "EdDSA",
        }]
    });
    let dir = s.account.dir().join("pro");
    write_private_file(&dir.join("lease-keys.json"), jwks.to_string().as_bytes());
}

#[allow(clippy::too_many_arguments)]
fn install_engine_build(
    s: &Setup,
    dir_engine: &str,
    manifest_engine: &str,
    target_str: &str,
    artifact: &[u8],
    revision: u64,
    lease_exp: u64,
    login_id: u64,
    installed_at: u64,
    release_key: &ring::signature::Ed25519KeyPair,
    lease_key: &ring::signature::Ed25519KeyPair,
) -> (String, std::path::PathBuf) {
    let sha = sha256_hex(artifact);
    let artifacts_dir = s.account.home.join("pro/artifacts");
    std::fs::create_dir_all(&artifacts_dir).unwrap();
    let exe = artifacts_dir.join(format!("{sha}{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&exe, artifact).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let manifest = serde_json::json!({
        "schema": 1,
        "key_id": "r1",
        "engine": manifest_engine,
        "target": target_str,
        "artifact_revision": revision,
        "artifact_sha256": sha,
        "size": artifact.len(),
        "pack_version": "test",
    })
    .to_string();
    let signature = b64(release_key.sign(manifest.as_bytes()).as_ref());
    let h = b64(
        serde_json::json!({ "alg": "EdDSA", "typ": "JWT", "kid": "l1" })
            .to_string()
            .as_bytes(),
    );
    let iat = lease_exp.saturating_sub(DAY).min(unix_now());
    let p = b64(
        serde_json::json!({
            "sub": "user",
            "gid": "grant",
            "artifact_sha256": sha,
            "iat": iat,
            "exp": lease_exp,
        })
        .to_string()
        .as_bytes(),
    );
    let sig = b64(lease_key.sign(format!("{h}.{p}").as_bytes()).as_ref());
    let lease = format!("{h}.{p}.{sig}");
    let install_dir = s
        .account
        .dir()
        .join("pro")
        .join(format!("{dir_engine}-{target_str}"));
    std::fs::create_dir_all(&install_dir).unwrap();
    let current = serde_json::json!({
        "manifest": manifest,
        "signature": signature,
        "lease": lease,
        "login": login_id,
        "installed_at": installed_at,
    });
    write_private_file(&install_dir.join("current.json"), current.to_string().as_bytes());
    (sha, exe)
}

#[test]
fn pro_user_with_404_manifest_gets_not_ready_and_never_falls_back_to_open() {
    let s = setup("pro-404-not-ready");
    let login_id = impeccable_account::store::Store::new(&s.account)
        .state()
        .unwrap()
        .login;
    s.fake.route(
        "GET",
        "/cli/v1/manifest",
        404,
        vec![],
        r#"{"error":"not_found"}"#,
    );
    let outcome = refresh(&s.account, &s.keys);
    assert!(matches!(outcome, Refreshed::Unavailable(_)), "{outcome:?}");
    let not_ready_marker = s.account.dir().join(format!(
        "pro/{}-{}/not-ready-{login_id}",
        impeccable_account::pro::ENGINE,
        impeccable_account::pro::target()
    ));
    assert!(not_ready_marker.is_file(), "404 must record per-engine not-ready marker");

    // Even if the plan hint is absent, the per-engine not-ready marker keeps Pro users out of open fallback.
    let _ = std::fs::remove_file(s.account.dir().join("plan"));
    assert!(matches!(
        decide(&s.account, &s.keys, unix_now()),
        Decision::NotReady { .. }
    ));

    // report_after_sign_in must not promise silent open-rule downgrade.
    let (mut io, cap) = impeccable_common::Io::captured("", std::env::temp_dir(), s.env.clone());
    report_after_sign_in(&mut io, &outcome);
    let err = String::from_utf8_lossy(&cap.stderr.borrow()).into_owned();
    assert!(err.contains(impeccable_account::pro::ENGINE), "{err}");
    assert!(err.contains("IMPECCABLE_PRO=off"), "{err}");
    assert!(!err.contains("scans use the open rules"), "{err}");

    // Plain not_ready_message carries engine version and explicit opt-out.
    let msg = not_ready_message();
    assert_eq!(
        msg,
        format!(
            "Pro rules for version {} aren't ready yet. Try again in a few minutes, or run with IMPECCABLE_PRO=off to use the open rules.",
            impeccable_account::pro::ENGINE
        )
    );

    // Once the Pro build is published, refresh installs it and clears the not-ready marker.
    ready(&s, b"new pro build", unix_now() + 2 * DAY);
    assert!(!not_ready_marker.exists());
    assert!(matches!(
        decide(&s.account, &s.keys, unix_now()),
        Decision::Pro { .. }
    ));
}

#[test]
fn pro_user_runs_newest_verified_compatible_previous_pro_build_and_triggers_refresh() {
    let s = setup("prev-pro-fallback");
    let login_id = impeccable_account::store::Store::new(&s.account)
        .state()
        .unwrap()
        .login;
    write_jwks(&s, "l1", &s.lease_key);
    let tgt = impeccable_account::pro::target();
    let older = prev_engine(2);
    let newer = prev_engine(1);
    let now = unix_now();
    let (_, older_exe) = install_engine_build(
        &s,
        &older,
        &older,
        &tgt,
        b"older pro build",
        1,
        now + 2 * DAY,
        login_id,
        now - 200,
        &s.release,
        &s.lease_key,
    );
    let (_, newer_exe) = install_engine_build(
        &s,
        &newer,
        &newer,
        &tgt,
        b"newer pro build",
        1,
        now + 2 * DAY,
        login_id,
        now - 100,
        &s.release,
        &s.lease_key,
    );

    // Runs the newest verified compatible previous Pro build and requests background refresh for ENGINE.
    assert_eq!(
        decide(&s.account, &s.keys, now),
        Decision::Pro {
            exe: newer_exe.clone(),
            renew: true,
        }
    );

    // An older not-entitled marker from before the previous install does not misclassify an upgraded Pro user as Free.
    write_private_file(
        &s.account.dir().join(format!("pro/not-entitled-{login_id}")),
        (now - 300).to_string().as_bytes(),
    );
    assert_eq!(
        decide(&s.account, &s.keys, now),
        Decision::Pro {
            exe: newer_exe.clone(),
            renew: true,
        }
    );
    let _ = std::fs::remove_file(s.account.dir().join(format!("pro/not-entitled-{login_id}")));

    // If the newer previous build's artifact is tampered, dispatch refuses it and falls back to the older verified build.
    std::fs::write(&newer_exe, b"tampered bytes!").unwrap();
    assert_eq!(
        decide(&s.account, &s.keys, now),
        Decision::Pro {
            exe: older_exe,
            renew: true,
        }
    );

    // Once ENGINE's own floor is > 0 (ENGINE was previously installed), never downgrade to an older engine build.
    let floor_path = s.account.home.join(format!(
        "pro/floor-{}-{}",
        impeccable_account::pro::ENGINE,
        tgt
    ));
    write_private_file(&floor_path, b"1");
    assert!(matches!(
        decide(&s.account, &s.keys, now),
        Decision::NotReady { renew: true }
    ));
}

#[test]
fn unverified_or_incompatible_previous_pro_builds_are_refused() {
    let tgt = impeccable_account::pro::target();
    let (major, minor, patch) = engine_parts();
    let prev = prev_engine(1);
    let now = unix_now();

    // 1. Bad manifest signature (untrusted release key)
    {
        let s = setup("prev-bad-sig");
        let login_id = impeccable_account::store::Store::new(&s.account).state().unwrap().login;
        write_jwks(&s, "l1", &s.lease_key);
        install_engine_build(&s, &prev, &prev, &tgt, b"prev", 1, now + DAY, login_id, now, &keypair(), &s.lease_key);
        assert!(matches!(decide(&s.account, &s.keys, now), Decision::NotReady { .. }));
    }

    // 2. Expired lease
    {
        let s = setup("prev-expired");
        let login_id = impeccable_account::store::Store::new(&s.account).state().unwrap().login;
        write_jwks(&s, "l1", &s.lease_key);
        install_engine_build(&s, &prev, &prev, &tgt, b"prev", 1, now - 10, login_id, now - 100, &s.release, &s.lease_key);
        assert!(matches!(decide(&s.account, &s.keys, now), Decision::NotReady { .. }));
    }

    // 3. Wrong login
    {
        let s = setup("prev-wrong-login");
        let login_id = impeccable_account::store::Store::new(&s.account).state().unwrap().login;
        write_jwks(&s, "l1", &s.lease_key);
        install_engine_build(&s, &prev, &prev, &tgt, b"prev", 1, now + DAY, login_id + 99, now, &s.release, &s.lease_key);
        assert!(matches!(decide(&s.account, &s.keys, now), Decision::NotReady { .. }));
    }

    // 4. Below that previous engine's revision floor
    {
        let s = setup("prev-below-floor");
        let login_id = impeccable_account::store::Store::new(&s.account).state().unwrap().login;
        write_jwks(&s, "l1", &s.lease_key);
        install_engine_build(&s, &prev, &prev, &tgt, b"prev", 1, now + DAY, login_id, now, &s.release, &s.lease_key);
        write_private_file(
            &s.account.home.join(format!("pro/floor-{prev}-{tgt}")),
            b"2",
        );
        assert!(matches!(decide(&s.account, &s.keys, now), Decision::NotReady { .. }));
    }

    // 5. Incompatible versions: different minor, newer patch, wrong target
    {
        let s = setup("prev-incompatible");
        let login_id = impeccable_account::store::Store::new(&s.account).state().unwrap().login;
        write_jwks(&s, "l1", &s.lease_key);
        let diff_minor = format!("{major}.{}.99", minor.saturating_sub(1));
        if diff_minor != format!("{major}.{minor}.99") {
            install_engine_build(&s, &diff_minor, &diff_minor, &tgt, b"prev-minor", 1, now + DAY, login_id, now, &s.release, &s.lease_key);
        }
        let newer_patch = format!("{major}.{minor}.{}", patch + 1);
        install_engine_build(&s, &newer_patch, &newer_patch, &tgt, b"newer-patch", 1, now + DAY, login_id, now, &s.release, &s.lease_key);
        install_engine_build(&s, &prev, &prev, "other-arch", b"other-arch", 1, now + DAY, login_id, now, &s.release, &s.lease_key);
        assert!(matches!(decide(&s.account, &s.keys, now), Decision::NotReady { .. }));
    }

    // 6. Manifest for another engine placed inside ENGINE's current.json triggers NotReady (not Open)
    {
        let s = setup("cur-wrong-engine");
        let login_id = impeccable_account::store::Store::new(&s.account).state().unwrap().login;
        write_jwks(&s, "l1", &s.lease_key);
        install_engine_build(
            &s,
            impeccable_account::pro::ENGINE,
            &prev,
            &tgt,
            b"wrong-engine",
            1,
            now + DAY,
            login_id,
            now,
            &s.release,
            &s.lease_key,
        );
        assert!(matches!(decide(&s.account, &s.keys, now), Decision::NotReady { .. }));
    }

    // 7. Symlinked previous-engine install directory under pro/ is refused.
    #[cfg(unix)]
    {
        let s = setup("prev-symlink-dir");
        let login_id = impeccable_account::store::Store::new(&s.account).state().unwrap().login;
        write_jwks(&s, "l1", &s.lease_key);
        install_engine_build(&s, &prev, &prev, &tgt, b"prev", 1, now + DAY, login_id, now, &s.release, &s.lease_key);
        let real_dir = s.account.dir().join("pro").join(format!("{prev}-{tgt}"));
        let outside = s.account.home.join("linked-prev");
        std::fs::rename(&real_dir, &outside).unwrap();
        std::os::unix::fs::symlink(&outside, &real_dir).unwrap();
        assert!(matches!(decide(&s.account, &s.keys, now), Decision::NotReady { .. }));
    }
}

#[test]
fn free_and_signed_out_users_still_run_open_rules_unchanged() {
    // Signed-out user: silent open rules, no renewal.
    let fake = Fake::start();
    let env = fake.env("signed-out-open");
    let account = Account::from_env(&env).unwrap();
    let keys = Keyring::new();
    assert_eq!(
        decide(&account, &keys, unix_now()),
        Decision::Open {
            why: None,
            renew: false,
        }
    );

    // Free user settled via whoami/login: standing_refusal -> open rules.
    let s = setup("free-settled-open");
    s.fake.knobs.lock().unwrap().entitled = false;
    assert_eq!(whoami(&s.env), 0);
    assert!(matches!(
        decide(&s.account, &s.keys, unix_now()),
        Decision::Open {
            why: Some(WHY_NOT_ENTITLED),
            ..
        }
    ));

    // Free user who signed in without running settle (e.g. --auth-only): plan is "free", no Pro markers -> open rules.
    let fake_free = Fake::start();
    fake_free.knobs.lock().unwrap().entitled = false;
    let env_free = fake_free.env("free-auth-only-open");
    login(&env_free, &mut |url| browser(url), Duration::from_secs(10)).unwrap();
    let acc_free = Account::from_env(&env_free).unwrap();
    assert!(matches!(
        decide(&acc_free, &keys, unix_now()),
        Decision::Open {
            why: Some(WHY_NOT_READY),
            renew: true,
        }
    ));
}

#[test]
fn background_plan_refresh_settles_downgrade_and_clears_not_ready() {
    let s = setup("plan-refresh-downgrade");
    let login_id = impeccable_account::store::Store::new(&s.account)
        .state()
        .unwrap()
        .login;
    s.fake.route(
        "GET",
        "/cli/v1/manifest",
        404,
        vec![],
        r#"{"error":"not_found"}"#,
    );
    assert!(matches!(
        refresh(&s.account, &s.keys),
        Refreshed::Unavailable(_)
    ));
    let not_ready_marker = s.account.dir().join(format!(
        "pro/{}-{}/not-ready-{login_id}",
        impeccable_account::pro::ENGINE,
        impeccable_account::pro::target()
    ));
    assert!(not_ready_marker.is_file());
    assert!(matches!(
        decide(&s.account, &s.keys, unix_now()),
        Decision::NotReady { .. }
    ));

    // A failed background entitlement read must not downgrade a Pro user to open rules.
    s.fake.route(
        "GET",
        "/cli/v1/entitlement",
        503,
        vec![],
        r#"{"error":"busy"}"#,
    );
    let (mut io, _) = impeccable_common::Io::captured("", std::env::temp_dir(), s.env.clone());
    assert_eq!(impeccable_account::plan_hint::run_refresh(&[], &mut io), 1);
    assert!(not_ready_marker.is_file());
    assert!(matches!(
        decide(&s.account, &s.keys, unix_now()),
        Decision::NotReady { .. }
    ));

    // A confirmed downgrade via plan-refresh settles Pro immediately, clearing not-ready
    // and returning the Free user to the open rules without needing a manifest call.
    s.fake.knobs.lock().unwrap().entitled = false;
    s.fake.route(
        "GET",
        "/cli/v1/entitlement",
        200,
        vec![("content-type", "application/json".into())],
        r#"{"pro":false,"reason":"not_entitled","plan":"free"}"#,
    );
    let (mut io, _) = impeccable_common::Io::captured("", std::env::temp_dir(), s.env.clone());
    assert_eq!(impeccable_account::plan_hint::run_refresh(&[], &mut io), 0);
    assert!(!not_ready_marker.exists());
    assert!(matches!(
        decide(&s.account, &s.keys, unix_now()),
        Decision::Open {
            why: Some(WHY_NOT_ENTITLED),
            ..
        }
    ));
}
