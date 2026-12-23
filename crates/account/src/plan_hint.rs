//! The signed-in plan as the service last named it, kept for `context`'s `PLAN:` line.
//!
//! A hint for skill text only: nothing paid unlocks from it, and the server stays the
//! authority on every Pro call. It holds the plan word and when it lapses, nothing else:
//! no token, no account id, no email.

use crate::config::Account;
use crate::session::{now, Entitlement};
use crate::store::Store;
use impeccable_common::Io;

/// How `context` is handed the line: the router sets or clears it, as it does the taste repository.
pub const ENV: &str = impeccable_context::context_cli::PLAN_ENV;

const FILE: &str = "plan";
/// A day, as the sign-in offer is kept: every boot of a signed-in machine with a lapsed
/// copy reads it again in the background, so a change of plan shows within a session or
/// two, and a machine that stays offline stops naming a plan after a day.
const KEEP: u64 = 86_400;

/// A failed background read is kept an hour, as the sign-in offer's is, so an offline
/// machine does not start a read on every boot.
const KEEP_FAILED: u64 = 3_600;

/// What the line may name. The service's Pro answer decides first: without it nothing is
/// named, whatever plan it lists. With it, a Team or Enterprise plan reads as `team`
/// (Enterprise includes everything Team does, and the skill only tells Pro from Team), and
/// anything else as `pro`, so an account given Pro on a free plan (an operator's) reads as
/// Pro, as `login` says it.
fn word(e: &Entitlement) -> &'static str {
    match e.plan.as_deref() {
        _ if !e.pro => "free",
        Some("team" | "enterprise") => "team",
        _ => "pro",
    }
}

/// Every successful entitlement read ends here, so a downgrade overwrites the old word.
/// Only for the sign-in the answer was about: a read that lands after a sign-out, or
/// after someone else signed in, writes nothing.
pub(crate) fn keep(account: &Account, login: u64, e: &Entitlement) {
    write_if(account, login, word(e), now() + KEEP, |_| true);
}

/// How long a write waits for the sign-in lock. It is a hint: a write that cannot get the
/// lock is skipped, and the next read keeps the plan.
const LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Writes under the sign-in lock, which a sign-in and a sign-out hold while they change
/// who is signed in and clear this file: the check that `login` is still the current
/// sign-in and the write are one step, so an answer about the last person never lands
/// after the next person signed in. `still` sees the copy on file under the same lock.
fn write_if(account: &Account, login: u64, word: &str, until: u64, still: impl Fn(Option<(&'static str, bool)>) -> bool) {
    let store = Store::new(account);
    let Ok(_lock) = store.lock_for(LOCK_WAIT) else { return };
    if store.state().is_some_and(|s| s.signed_in && s.login == login) && still(cached(account)) {
        write(account, word, until);
    }
}

/// Atomic: a reader sees the old word or the whole new line.
fn write(account: &Account, word: &str, until: u64) {
    let dir = account.dir();
    if crate::store::private_dir(&dir).is_ok() {
        let _ = crate::store::write_private(&dir.join(FILE), format!("{word} {until}\n").as_bytes());
    }
}

/// A sign-out, and a new sign-in (perhaps someone else's), keep no plan.
pub(crate) fn clear(account: &Account) {
    let _ = std::fs::remove_file(account.dir().join(FILE));
}

/// The kept word and whether it is still current. Missing, unreadable or malformed is `None`.
fn cached(account: &Account) -> Option<(&'static str, bool)> {
    let s = std::fs::read_to_string(account.dir().join(FILE)).ok()?;
    let (word, until) = s.trim().split_once(' ')?;
    let word = ["free", "pro", "team"].into_iter().find(|w| *w == word)?;
    Some((word, now() < until.parse::<u64>().ok()?))
}

/// Whether the cached plan for the current sign-in names a paid Pro/Team plan.
/// Uses `read_private` so symlinks are never followed. Cleared under the sign-in
/// lock on sign-in and sign-out and overwritten with `free` on downgrade.
pub(crate) fn is_pro(account: &Account) -> bool {
    let Some(bytes) = crate::store::read_private(&account.dir().join(FILE)).ok().flatten() else {
        return false;
    };
    let Ok(s) = std::str::from_utf8(&bytes) else {
        return false;
    };
    let Some((word, _until)) = s.trim().split_once(' ') else {
        return false;
    };
    matches!(word, "pro" | "team")
}

/// `pro` or `team` for `context`'s `PLAN:` line, from files alone: a current copy that
/// names a paid plan, a recorded sign-in, and sign-in offered. Free, signed out, a lapsed
/// or unreadable copy, or sign-in closed is `None`. The offer is asked last, so a boot
/// with no paid plan on file never starts its background read.
pub fn at_boot(io: &Io) -> Option<&'static str> {
    paid_on_file(io, true, crate::sign_in_offered_at_boot)
}

/// For `--help`, `help` and the CLI's near-miss answer: the last plan this sign-in was told,
/// even past its day, while sign-in was last known open, so a machine signed in days ago still
/// finds its commands. Files only, never waiting on the service. A lapsed offer copy starts its
/// background read here and the caller starts `plan-refresh` ([`claim_refresh`]), so a lapsed
/// plan drops out from the next run on; the service still answers every paid command itself.
pub fn last_known(io: &Io) -> Option<&'static str> {
    paid_on_file(io, false, crate::sign_in_offer::offered_last_known)
}

fn paid_on_file(io: &Io, current: bool, offered: fn(&Io) -> bool) -> Option<&'static str> {
    let account = Account::from_env(&io.env).ok()?;
    let word = match cached(&account)? {
        (word @ ("pro" | "team"), fresh) if fresh || !current => word,
        _ => return None,
    };
    let signed_in = Store::new(&account).state().is_some_and(|s| s.signed_in);
    (signed_in && offered(io)).then_some(word)
}

/// Credential-free gate for the detached `plan-refresh`: a recorded sign-in whose copy is
/// missing (signed in before this was kept) or lapsed. Never in CI.
pub fn refresh_wanted(io: &Io) -> bool {
    if io.env.get("CI").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    Account::from_env(&io.env).is_ok_and(|account| {
        Store::new(&account).state().is_some_and(|s| s.signed_in)
            && !cached(&account).is_some_and(|(_, fresh)| fresh)
    })
}

/// `refresh_wanted`, and this minute's claim on the read: boots at once start one worker.
pub fn claim_refresh(io: &Io) -> bool {
    refresh_wanted(io)
        && Account::from_env(&io.env)
            .is_ok_and(|account| crate::sign_in_offer::claim(&account.dir(), FILE, now() / crate::sign_in_offer::REFRESH_SPACING_SECS))
}

/// Hidden verb `plan-refresh`: one silent entitlement read, which keeps its answer.
/// Never prompts for the Keychain, and waits its turn beside the workers a boot starts with it.
/// A failed read names no plan for an hour, while that sign-in is still the current one,
/// so the next boots start no other.
pub fn run_refresh(_args: &[String], io: &mut Io) -> i32 {
    let wait = std::time::Duration::from_secs(3);
    let Ok(account) = Account::from_env(&io.env) else { return 1 };
    let login = Store::new(&account).state().filter(|s| s.signed_in).map(|s| s.login);
    let read = crate::session::Session::load_for_upload_waiting(&account, wait).is_some_and(
        |mut session| {
            let session_login = session.state.login;
            match crate::session::entitlement(&mut session) {
                Ok(entitlement) => {
                    crate::pro::settle(&account, session_login, entitlement.pro);
                    true
                }
                Err(_) => false,
            }
        },
    );
    if let (false, Some(login)) = (read, login) {
        // Only over a missing or lapsed copy: an answer another read kept while this one
        // waited stands.
        write_if(&account, login, "free", now() + KEEP_FAILED, |kept| !kept.is_some_and(|(_, fresh)| fresh));
    }
    i32::from(!read)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fake::{browser, Fake};
    use std::time::Duration;

    fn entitled(plan: Option<&str>, pro: bool) -> Entitlement {
        Entitlement { pro, reason: "test".into(), plan: plan.map(str::to_string) }
    }

    fn io(env: &std::collections::HashMap<String, String>) -> Io {
        Io::captured("", std::env::temp_dir(), env.clone()).0
    }

    /// Sign-in open on file, so the offer costs no read.
    fn offer(account: &Account, open: bool) {
        std::fs::write(account.dir().join("sign-in-open"), format!("{} 99999999999\n", u8::from(open))).unwrap();
    }

    #[test]
    fn the_plan_word_follows_the_named_plan_then_the_pro_answer() {
        for (plan, pro, want) in [
            (Some("team"), true, "team"),
            (Some("enterprise"), true, "team"),
            (Some("pro"), true, "pro"),
            (Some("free"), false, "free"),
            (Some("team"), false, "free"),
            (Some("pro"), false, "free"),
            (Some("free"), true, "pro"),
            (None, true, "pro"),
            (None, false, "free"),
        ] {
            assert_eq!(word(&entitled(plan, pro)), want, "{plan:?} {pro}");
        }
    }

    #[test]
    fn a_kept_plan_is_read_until_it_lapses_and_a_downgrade_or_sign_out_ends_it() {
        // Catches: `PLAN: pro` outliving a downgrade, a sign-out or its day, or shown while sign-in is closed.
        let fake = Fake::start();
        let env = fake.env("plan-hint-life");
        crate::login(&env, &mut |url| browser(url), Duration::from_secs(10)).unwrap();
        let account = Account::from_env(&env).unwrap();
        offer(&account, true);
        let path = account.dir().join(FILE);

        // The sign-in's own entitlement read wrote it: the fake's account has Pro and names no plan.
        let line = std::fs::read_to_string(&path).unwrap();
        let (kept, until) = line.trim().split_once(' ').unwrap();
        assert_eq!(kept, "pro");
        let until: u64 = until.parse().unwrap();
        assert!(until > now() + KEEP - 60 && until <= now() + KEEP, "{until}");
        assert_eq!(at_boot(&io(&env)), Some("pro"));
        assert!(!refresh_wanted(&io(&env)));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }

        // Sign-in closed: no line, whatever the copy says.
        offer(&account, false);
        assert_eq!(at_boot(&io(&env)), None);
        let mut closed = env.clone();
        closed.insert("IMPECCABLE_NO_SIGN_IN_OFFER".into(), "1".into());
        offer(&account, true);
        assert_eq!(at_boot(&io(&closed)), None);

        // Team, and the plan the service names winning over its Pro answer.
        let login = Store::new(&account).state().unwrap().login;
        keep(&account, login, &entitled(Some("team"), true));
        assert_eq!(at_boot(&io(&env)), Some("team"));

        // A downgrade: the next read overwrites the word, and the line stops.
        fake.knobs.lock().unwrap().entitled = false;
        let mut session = crate::session::Session::load(&account).unwrap();
        assert!(!crate::session::entitlement(&mut session).unwrap().pro);
        assert!(std::fs::read_to_string(&path).unwrap().starts_with("free "));
        assert_eq!(at_boot(&io(&env)), None);
        assert!(!refresh_wanted(&io(&env)));

        // Lapsed: no line, and a refresh is due. The hidden verb reads it again.
        fake.knobs.lock().unwrap().entitled = true;
        write(&account, "pro", now() - 1);
        assert_eq!(at_boot(&io(&env)), None);
        assert!(refresh_wanted(&io(&env)));
        let mut ci = env.clone();
        ci.insert("CI".into(), "1".into());
        assert!(!refresh_wanted(&io(&ci)));
        assert_eq!(run_refresh(&[], &mut io(&env)), 0);
        assert_eq!(at_boot(&io(&env)), Some("pro"));

        // Missing (a sign-in older than this copy): no line, refresh due.
        std::fs::remove_file(&path).unwrap();
        assert_eq!(at_boot(&io(&env)), None);
        assert!(refresh_wanted(&io(&env)));

        // Unreadable or malformed: no line.
        for junk in ["", "pro", "pro soon", "gold 99999999999", "pro 99999999999 extra", "\u{0}\u{1}"] {
            std::fs::write(&path, junk).unwrap();
            assert_eq!(at_boot(&io(&env)), None, "{junk:?}");
        }
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert_eq!(at_boot(&io(&env)), None);
        std::fs::remove_dir(&path).unwrap();

        // An answer about a sign-in that is no longer the current one is not kept.
        keep(&account, login + 1, &entitled(Some("pro"), true));
        assert!(!path.exists());

        // Sign-out removes the copy; one planted afterwards still prints nothing, and no refresh is due.
        keep(&account, login, &entitled(Some("pro"), true));
        assert_eq!(at_boot(&io(&env)), Some("pro"));
        crate::logout(&env).unwrap();
        assert!(!path.exists());
        write(&account, "team", now() + KEEP);
        assert_eq!(at_boot(&io(&env)), None);
        assert!(!refresh_wanted(&io(&env)));
        // A read that lands after the sign-out writes nothing.
        keep(&account, login, &entitled(Some("pro"), true));
        assert!(std::fs::read_to_string(&path).unwrap().starts_with("team "));
        std::fs::remove_dir_all(account.home).unwrap();
    }

    #[test]
    fn a_new_sign_in_starts_with_no_plan_from_the_last_one() {
        // Catches: the next person on this machine reading the last person's plan when their own read fails.
        let fake = Fake::start();
        let env = fake.env("plan-hint-next-sign-in");
        crate::login(&env, &mut |url| browser(url), Duration::from_secs(10)).unwrap();
        let account = Account::from_env(&env).unwrap();
        offer(&account, true);
        assert_eq!(at_boot(&io(&env)), Some("pro"));
        fake.route("GET", "/cli/v1/entitlement", 500, vec![], "");
        let again = crate::login(&env, &mut |url| browser(url), Duration::from_secs(10)).unwrap();
        assert!(again.entitlement.is_err());
        assert!(!account.dir().join(FILE).exists());
        assert_eq!(at_boot(&io(&env)), None);

        // Catches: an offline machine starting a read on every boot. The first boot claims the
        // read; a failed read names no plan for an hour, so the next boots start no other.
        assert!(claim_refresh(&io(&env)));
        assert!(!claim_refresh(&io(&env)), "this minute's read is already claimed");
        assert_eq!(run_refresh(&[], &mut io(&env)), 1);
        let line = std::fs::read_to_string(account.dir().join(FILE)).unwrap();
        let (kept, until) = line.trim().split_once(' ').unwrap();
        assert_eq!(kept, "free");
        let until: u64 = until.parse().unwrap();
        assert!(until > now() + KEEP_FAILED - 60 && until <= now() + KEEP_FAILED, "{until}");
        assert!(!refresh_wanted(&io(&env)));
        assert_eq!(at_boot(&io(&env)), None);

        // Catches: a failed background read erasing the plan another read kept meanwhile.
        let login = Store::new(&account).state().unwrap().login;
        keep(&account, login, &entitled(Some("team"), true));
        assert_eq!(run_refresh(&[], &mut io(&env)), 1);
        assert_eq!(at_boot(&io(&env)), Some("team"));

        // Catches: a write that cannot take the sign-in lock (a sign-in is changing who is
        // signed in) landing anyway. It is skipped.
        let held = Store::new(&account).lock().unwrap();
        let started = std::time::Instant::now();
        keep(&account, login, &entitled(Some("pro"), true));
        assert!(started.elapsed() >= LOCK_WAIT);
        drop(held);
        assert_eq!(at_boot(&io(&env)), Some("team"));
        std::fs::remove_dir_all(account.home).unwrap();
    }
}
