//! What a signed-in CLI sends to the account service, one switch per kind (REN-2530). Every switch starts off until
//! the person turns it on in their own terminal, after reading what that kind sends. For signed-in accounts, turning
//! `critiques` on discloses and enables `screenshots` alongside it (and one pre-launch migration on load enables
//! `screenshots` once for pre-existing signed-in accounts that already had `critiques` on and no `screenshotsMigrated`
//! or explicit `"off"` entry). `impeccable uploads off <kind>` records the kind in `"off"` so explicit opt-outs stay
//! off until turned back on. Nothing uploads before a switch is on: each upload checks its switch where it builds its
//! request, detached jobs included. A telemetry opt-out (`DO_NOT_TRACK`, `IMPECCABLE_NO_TELEMETRY`, `telemetry: false`)
//! beats an on switch.
//!
//! The switches live per account service (`<account dir>/uploads.json`, 0600), so a yes on staging is no yes on
//! production. Signing out clears them: the next sign-in, perhaps someone else's, chooses again. `--quiet`, `--json`
//! and an agent's tool output never turn a switch on.
use crate::config::Account;
use impeccable_common::Io;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// One kind of upload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Design,
    Critiques,
    Screenshots,
    Prototypes,
    Setup,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Design, Kind::Critiques, Kind::Screenshots, Kind::Prototypes, Kind::Setup];

    pub fn id(self) -> &'static str {
        match self {
            Kind::Design => "design",
            Kind::Critiques => "critiques",
            Kind::Screenshots => "screenshots",
            Kind::Prototypes => "prototypes",
            Kind::Setup => "setup",
        }
    }

    pub fn from_id(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == id)
    }

    /// What goes and when, as the requests build it (design_sync.rs, critiques.rs, critique_frames.rs,
    /// prototypes.rs, setup.rs). A change to a request's fields changes this text in the same commit.
    pub fn sends(self) -> &'static str {
        match self {
            Kind::Design => "Your DESIGN.md and its sidecar, in full, with the repository's name and key, each time it changes.",
            Kind::Critiques => "Each critique or audit you save, in full: its title, target, scores, findings and report text, with the repository's name and key, the branch, the commit and the pull request number.",
            Kind::Screenshots => "After a saved critique of a web page: a desktop and a phone screenshot of that page, localhost included, taken by a browser on this machine.",
            Kind::Prototypes => "Each prototype you accept: its target path, how many variants it had, when, and the repository's key.",
            Kind::Setup => "Once a day: this device's id, its OS, the CLI, engine and skill versions, and which agents have Impeccable's hooks, MCP servers and instructions.",
        }
    }
}

fn path(account: &Account) -> PathBuf {
    account.dir().join("uploads.json")
}

struct Stored {
    on: Vec<Kind>,
    off: Vec<Kind>,
    health_migrated: bool,
    screenshots_migrated: bool,
}

fn read_raw(account: &Account) -> Option<Stored> {
    let bytes = crate::store::read_private(&path(account)).ok()??;
    let v = serde_json::from_slice::<Value>(&bytes).ok()?;
    let read_kinds = |key: &str| {
        v[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().and_then(Kind::from_id))
            .collect()
    };
    let on = read_kinds("on");
    let off = read_kinds("off");
    let health_migrated = v.get("healthMigrated").and_then(Value::as_bool) == Some(true);
    let screenshots_migrated = v.get("screenshotsMigrated").and_then(Value::as_bool) == Some(true);
    Some(Stored { on, off, health_migrated, screenshots_migrated })
}

fn is_signed_in(account: &Account) -> bool {
    crate::store::Store::new(account).state().is_some_and(|s| s.signed_in)
}

fn canonical(kinds: &[Kind]) -> Vec<Kind> {
    Kind::ALL.into_iter().filter(|k| kinds.contains(k)).collect()
}

/// Whether a legacy `health.json` (`impeccable health off` or `impeccable health design off`)
/// turned DESIGN.md uploads off before design health was removed. Missing file: false.
/// Unreadable or corrupt file: true (fail closed, matching the old reader). Never turns anything on.
fn legacy_health_design_off(home: &Path) -> bool {
    let path = home.join("health.json");
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return false,
        Err(_) => return true,
    };
    let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
        return true;
    };
    let Some(obj) = v.as_object() else {
        return true;
    };
    obj.get("sync").and_then(Value::as_bool) == Some(false)
        || obj.get("design").and_then(Value::as_bool) == Some(false)
}

/// The kinds switched on for this account service. Missing or unreadable: none.
/// Runs two once-only migrations on pre-upgrade `uploads.json` files:
/// - If a legacy `health.json` recorded `sync: false` or `design: false` (or is unreadable)
///   and `healthMigrated` is not yet set, `design` is switched off once so the prior opt-out holds.
/// - For signed-in accounts only: if `critiques` is on and neither `screenshotsMigrated` nor an
///   explicit `"off"` entry for `screenshots` is present, `screenshots` is switched on once so
///   saved critiques carry their frames; an explicit `impeccable uploads off screenshots` records
///   both `"off": ["screenshots"]` and `screenshotsMigrated: true` and stays off.
pub fn on(account: &Account) -> Vec<Kind> {
    let Some(mut stored) = read_raw(account) else {
        return Vec::new();
    };
    let signed_in = is_signed_in(account);
    let need_health_off = !stored.health_migrated
        && stored.on.contains(&Kind::Design)
        && legacy_health_design_off(&account.home);
    let need_screenshots_on = !stored.screenshots_migrated
        && !stored.off.contains(&Kind::Screenshots)
        && signed_in
        && stored.on.contains(&Kind::Critiques)
        && !stored.on.contains(&Kind::Screenshots);
    if !need_health_off && !need_screenshots_on {
        return stored.on;
    }
    if need_health_off {
        stored.on.retain(|k| *k != Kind::Design);
    }
    if need_screenshots_on {
        stored.on.push(Kind::Screenshots);
    }
    let migrated_kinds = canonical(&stored.on);
    // Write once under a non-blocking uploads lock (avoids deadlocking callers that hold a
    // per-kind upload lock). Re-read under the lock so concurrent edits or sign-outs win.
    if let Ok(_lock) = crate::store::Store::uploads_lock_for(&account.home, std::time::Duration::ZERO) {
        let Some(mut current) = read_raw(account) else {
            return Vec::new();
        };
        let cur_signed_in = is_signed_in(account);
        let cur_health_off = !current.health_migrated
            && current.on.contains(&Kind::Design)
            && legacy_health_design_off(&account.home);
        let cur_screenshots_on = !current.screenshots_migrated
            && !current.off.contains(&Kind::Screenshots)
            && cur_signed_in
            && current.on.contains(&Kind::Critiques)
            && !current.on.contains(&Kind::Screenshots);
        if cur_health_off || cur_screenshots_on {
            if cur_health_off {
                current.on.retain(|k| *k != Kind::Design);
            }
            if cur_screenshots_on {
                current.on.push(Kind::Screenshots);
            }
            let next = canonical(&current.on);
            let mark_screenshots = current.screenshots_migrated || cur_screenshots_on;
            let _ = save_with(account, &next, &current.off, mark_screenshots);
            return next;
        }
        return current.on;
    }
    migrated_kinds
}

fn save_with(account: &Account, kinds: &[Kind], off: &[Kind], screenshots_migrated: bool) -> Result<(), String> {
    crate::store::private_dir(&account.dir())?;
    let ids: Vec<&str> = Kind::ALL.into_iter().filter(|k| kinds.contains(k)).map(Kind::id).collect();
    let off_ids: Vec<&str> = Kind::ALL
        .into_iter()
        .filter(|k| off.contains(k) && !kinds.contains(k))
        .map(Kind::id)
        .collect();
    let mut doc = json!({ "on": ids, "healthMigrated": true });
    if !off_ids.is_empty() {
        doc["off"] = json!(off_ids);
    }
    if screenshots_migrated {
        doc["screenshotsMigrated"] = json!(true);
    }
    crate::store::write_private(&path(account), doc.to_string().as_bytes())
}

fn save(account: &Account, kinds: &[Kind]) -> Result<(), String> {
    save_with(account, kinds, &[], true)
}

/// What an older per-feature `on` or `status` adds while `kind`'s own switch is still off: nothing goes until then.
/// Whether this machine holds a sign-in (the stored state only: no Keychain prompt, no network).
pub fn signed_in(io: &Io) -> bool {
    Account::from_env(&io.env).is_ok_and(|a| is_signed_in(&a))
}

pub fn still_off(io: &Io, kind: Kind) -> Option<String> {
    let account = Account::from_env(&io.env).ok()?;
    // Someone signed out sends nothing and reads nothing new.
    (signed_in(io) && !on(&account).contains(&kind)).then(|| format!("Nothing is sent until you turn it on in your own terminal: impeccable uploads on {}\n", kind.id()))
}

/// Switch `kinds` on with no question asked: only for tests, which stand in for a person who said yes. No command
/// reaches it.
#[doc(hidden)]
pub fn seed(account: &Account, kinds: &[Kind]) {
    let mut now = on(account);
    now.extend(kinds.iter().filter(|k| !now.contains(k)).copied().collect::<Vec<_>>());
    save(account, &now).expect("uploads.json");
}

/// Every switch off: a sign-out's, so the next sign-in chooses again. Under the uploads lock, so a change already
/// reading the switches can't write them back after this. A lock that never frees still clears.
pub fn clear(account: &Account) {
    let _lock = crate::store::Store::uploads_lock_for(&account.home, std::time::Duration::from_secs(3));
    let _ = std::fs::remove_file(path(account));
}

/// Whether `kind` may upload from `io.cwd` (and `root`, when the upload is about another folder): its switch is on
/// for this account service and no telemetry opt-out applies there.
pub fn allowed(io: &Io, kind: Kind, root: Option<&Path>) -> bool {
    allowed_in(&io.env, &io.cwd, kind, root)
}

/// [`allowed`], from the environment and folder alone (for checks made on another thread, under an upload's lock).
pub fn allowed_in(env: &std::collections::HashMap<String, String>, cwd: &Path, kind: Kind, root: Option<&Path>) -> bool {
    let Ok(account) = Account::from_env(env) else { return false };
    if !on(&account).contains(&kind) {
        return false;
    }
    let opted_out = |dir: &Path| impeccable_context::telemetry::opt_out_reason(env, &dir.to_string_lossy()).is_some();
    !opted_out(cwd) && !root.is_some_and(opted_out)
}

/// Change the switches under the uploads lock. Turning a kind off also waits for that kind's own upload lock (as
/// `critiques off` does), so an upload already past its last check finishes first and none starts after `off`
/// returns.
fn change(account: &Account, edit: impl FnOnce(Vec<Kind>) -> Vec<Kind>, turning_off: &[Kind]) -> Result<(), String> {
    let wait = std::time::Duration::from_secs(3);
    let _design = if turning_off.contains(&Kind::Design) { Some(crate::store::Store::design_lock_for(&account.home, wait)?) } else { None };
    let _critique = if turning_off.iter().any(|k| matches!(k, Kind::Critiques | Kind::Screenshots)) {
        Some(crate::store::Store::critique_lock_for(&account.home, wait)?)
    } else {
        None
    };
    let _lock = crate::store::Store::uploads_lock_for(&account.home, wait)?;
    let signed_in = is_signed_in(account);
    let (now, mut off, prev_screenshots_migrated) = match read_raw(account) {
        Some(mut stored) => {
            if !stored.health_migrated && stored.on.contains(&Kind::Design) && legacy_health_design_off(&account.home) {
                stored.on.retain(|k| *k != Kind::Design);
            }
            // Apply the once-only screenshots migration unless this change is turning critiques or screenshots off
            // or screenshots was already explicitly recorded in `off`.
            if !stored.screenshots_migrated
                && !stored.off.contains(&Kind::Screenshots)
                && signed_in
                && stored.on.contains(&Kind::Critiques)
                && !stored.on.contains(&Kind::Screenshots)
                && !turning_off.contains(&Kind::Critiques)
                && !turning_off.contains(&Kind::Screenshots)
            {
                stored.on.push(Kind::Screenshots);
            }
            (stored.on, stored.off, stored.screenshots_migrated)
        }
        None => (Vec::new(), Vec::new(), false),
    };
    let next = edit(now);
    off.extend(turning_off.iter().copied());
    off.retain(|k| !next.contains(k));
    let mark_screenshots = prev_screenshots_migrated
        || signed_in
        || turning_off.contains(&Kind::Screenshots)
        || next.contains(&Kind::Screenshots);
    save_with(account, &next, &off, mark_screenshots)
}

/// The line a signed-in person reads, at most once a day per kind, when `kind` didn't go because its switch is off.
/// Nothing for someone signed out, and nothing under `--quiet` or `--json` (`quiet`).
pub fn skipped(io: &mut Io, kind: Kind, quiet: bool) {
    if quiet || io.env.get("CI").is_some_and(|v| !v.is_empty()) {
        return;
    }
    let Ok(account) = Account::from_env(&io.env) else { return };
    if on(&account).contains(&kind) || !is_signed_in(&account) {
        return;
    }
    let today = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 86_400).unwrap_or(0);
    let marker = |day: u64| account.dir().join(format!("uploads-{}-off-{day}", kind.id()));
    let _ = crate::store::private_dir(&account.dir());
    // Creating today's marker is the claim, so parallel commands print the line once.
    if let Err(e) = std::fs::OpenOptions::new().write(true).create_new(true).open(marker(today)) {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            return;
        }
    }
    let _ = std::fs::remove_file(marker(today.saturating_sub(1)));
    io.err(&format!("Not sent to Impeccable: {} is off. To choose what's sent: impeccable uploads\n", kind.id()));
}

/// The line `login` ends with while every kind is off.
pub const AFTER_LOGIN: &str = "Nothing is sent to Impeccable from this machine until you choose what: impeccable uploads\n";

/// The line `login` ends with: what's on for this account service, or that nothing is (a repeat sign-in keeps the
/// choices it made).
pub fn after_login(io: &Io) -> String {
    let now = Account::from_env(&io.env).map(|a| on(&a)).unwrap_or_default();
    if now.is_empty() {
        AFTER_LOGIN.to_string()
    } else {
        format!("Sent to Impeccable from this machine: {}. To change: impeccable uploads\n", names(&now))
    }
}

/// Whether this is a person at their own terminal: stdin and stderr are terminals, and not CI.
pub fn at_terminal(io: &Io) -> bool {
    io.stdin_is_tty && std::io::IsTerminal::is_terminal(&std::io::stderr()) && !io.env.get("CI").is_some_and(|v| !v.is_empty())
}

/// A yes/no question on stderr; only y or yes is yes.
fn ask(io: &mut Io, question: &str) -> bool {
    use std::io::Write;
    io.err(&format!("{question} [y/N] "));
    let _ = io.stderr.flush();
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).is_ok_and(|n| n > 0 && matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes"))
}

/// `impeccable uploads [on|off <kind>|all] [--json]`.
pub fn run(args: &[String], io: &mut Io) -> i32 {
    let terminal = at_terminal(io);
    run_with(args, io, terminal, &mut ask)
}

/// [`run`] with the terminal check and the question handed in (tests).
pub fn run_with(args: &[String], io: &mut Io, terminal: bool, ask: &mut dyn FnMut(&mut Io, &str) -> bool) -> i32 {
    let json_out = args.iter().any(|a| a == "--json");
    let words: Vec<&str> = args.iter().map(String::as_str).filter(|a| *a != "--json").collect();
    if words.iter().any(|a| *a == "--help" || *a == "-h") {
        io.out("impeccable uploads: what this machine sends to Impeccable while you're signed in. Every kind is off until you turn it on.\n  impeccable uploads              list each kind, what it sends, and whether it's on\n  impeccable uploads on <kind>    turn one on (or all), after reading what it sends; in your own terminal\n  impeccable uploads off <kind>   turn one off (or all)\n");
        return 0;
    }
    let account = match Account::from_env(&io.env) {
        Ok(a) => a,
        Err(e) => {
            io.err(&format!("impeccable uploads: {e}\n"));
            return 2;
        }
    };
    let pick = |word: Option<&&str>| -> Option<Vec<Kind>> {
        match word.copied() {
            Some("all") => Some(Kind::ALL.to_vec()),
            Some(id) => Kind::from_id(id).map(|k| vec![k]),
            None => None,
        }
    };
    match words.as_slice() {
        [] => {
            let now = on(&account);
            if json_out {
                let state: serde_json::Map<String, Value> = Kind::ALL.into_iter().map(|k| (k.id().to_string(), json!(now.contains(&k)))).collect();
                io.out(&format!("{}\n", json!({ "uploads": state })));
            } else {
                for k in Kind::ALL {
                    io.out(&format!("{:<12} {}\n             {}\n", k.id(), if now.contains(&k) { "on" } else { "off" }, k.sends()));
                }
                io.out("Turn one on: impeccable uploads on <kind>\n");
            }
            0
        }
        ["off", rest @ ..] if rest.len() == 1 => {
            let Some(kinds) = pick(rest.first()) else { return unknown(io, rest[0]) };
            if let Err(e) = change(&account, |now| now.into_iter().filter(|k| !kinds.contains(k)).collect(), &kinds) {
                io.err(&format!("impeccable uploads: {e}\n"));
                return 1;
            }
            if !json_out {
                io.out(&format!("Off: {}. Nothing of it is sent from this machine.\n", names(&kinds)));
            }
            0
        }
        ["on", rest @ ..] if rest.len() == 1 => {
            let Some(mut kinds) = pick(rest.first()) else { return unknown(io, rest[0]) };
            // Only a person reading this in their own terminal turns a switch on: never an agent, a script or CI.
            if !terminal || json_out {
                io.err("Turning uploads on needs you: run impeccable uploads on <kind> in your own terminal.\n");
                return 2;
            }
            // For signed-in accounts, turning critiques on turns screenshots on too so saved critiques
            // carry their page frames; screenshots can still be turned off on their own afterward.
            if kinds == [Kind::Critiques] && is_signed_in(&account) {
                kinds.push(Kind::Screenshots);
            }
            for k in &kinds {
                io.err(&format!("{}: {}\n", k.id(), k.sends()));
            }
            if !ask(io, &format!("Send {} to Impeccable from this machine?", names(&kinds))) {
                io.err("Nothing changed.\n");
                return 1;
            }
            let adding = kinds.clone();
            if let Err(e) = change(&account, move |mut now| {
                now.extend(adding.iter().filter(|k| !now.contains(k)).copied().collect::<Vec<_>>());
                now
            }, &[]) {
                io.err(&format!("impeccable uploads: {e}\n"));
                return 1;
            }
            io.err(&format!("On: {}. To stop: impeccable uploads off <kind>\n", names(&kinds)));
            0
        }
        _ => {
            io.err("Usage: impeccable uploads [on|off <kind>|all] [--json]\n");
            2
        }
    }
}

fn names(kinds: &[Kind]) -> String {
    kinds.iter().map(|k| k.id()).collect::<Vec<_>>().join(", ")
}

fn unknown(io: &mut Io, word: &str) -> i32 {
    let ids: Vec<&str> = Kind::ALL.into_iter().map(Kind::id).collect();
    io.err(&format!("No upload kind {word:?}. Kinds: {}, or all.\n", ids.join(", ")));
    2
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn home() -> (PathBuf, HashMap<String, String>) {
        let dir = std::env::temp_dir().join(format!("impeccable-uploads-{}-{}", std::process::id(), rand_suffix()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut env = HashMap::new();
        env.insert("HOME".to_string(), dir.display().to_string());
        env.insert("IMPECCABLE_HOME".to_string(), dir.join(".impeccable").display().to_string());
        env.insert("IMPECCABLE_ACCOUNT_URL".to_string(), "https://api.impeccable-staging.style".to_string());
        (dir, env)
    }

    fn rand_suffix() -> u128 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    }

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    // Catches two `off`s at once each rewriting the whole list, so the second turns back on what the first turned
    // off (Greptile on #1682), and login saying nothing goes when a repeat sign-in kept kinds on.
    #[test]
    fn offs_at_once_both_stick_and_login_says_what_is_on() {
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        seed(&account, &Kind::ALL);
        let (io, _) = Io::captured("", dir.clone(), env.clone());
        assert!(after_login(&io).starts_with("Sent to Impeccable from this machine: design, "));
        let jobs: Vec<_> = Kind::ALL.into_iter().map(|k| {
            let (env, dir) = (env.clone(), dir.clone());
            std::thread::spawn(move || {
                let (mut io, _) = Io::captured("", dir, env);
                run_with(&args(&["off", k.id()]), &mut io, false, &mut |_, _| false)
            })
        }).collect();
        assert!(jobs.into_iter().all(|j| j.join().unwrap() == 0));
        assert!(on(&account).is_empty(), "{:?}", on(&account));
        assert_eq!(after_login(&io), AFTER_LOGIN);
    }

    // Catches a switch that starts on, an agent (no terminal) turning one on, and a no that still saves.
    #[test]
    fn every_kind_starts_off_and_only_a_yes_at_a_terminal_turns_one_on() {
        let (dir, env) = home();
        let (mut io, _) = Io::captured("", dir.clone(), env.clone());
        let account = Account::from_env(&env).unwrap();
        assert!(on(&account).is_empty());
        assert!(Kind::ALL.iter().all(|k| !allowed(&io, *k, None)));
        assert_eq!(run_with(&args(&["on", "critiques"]), &mut io, false, &mut |_, _| true), 2);
        assert_eq!(run_with(&args(&["on", "critiques", "--json"]), &mut io, true, &mut |_, _| true), 2);
        assert_eq!(run_with(&args(&["on", "critiques"]), &mut io, true, &mut |_, _| false), 1);
        assert!(on(&account).is_empty());
        let mut asked = String::new();
        assert_eq!(run_with(&args(&["on", "critiques"]), &mut io, true, &mut |_, q| { asked = q.to_string(); true }), 0);
        assert!(asked.contains("critiques"));
        assert_eq!(on(&account), vec![Kind::Critiques]);
        assert!(allowed(&io, Kind::Critiques, None) && !allowed(&io, Kind::Screenshots, None));
        // Off works anywhere, an agent included.
        assert_eq!(run_with(&args(&["off", "all"]), &mut io, false, &mut |_, _| unreachable!()), 0);
        assert!(on(&account).is_empty());
    }

    // Catches an on switch sending past DO_NOT_TRACK, here or at the folder the upload is about.
    #[test]
    fn a_telemetry_opt_out_beats_an_on_switch() {
        let (dir, mut env) = home();
        let account = Account::from_env(&env).unwrap();
        save(&account, &Kind::ALL).unwrap();
        let (io, _) = Io::captured("", dir.clone(), env.clone());
        assert!(allowed(&io, Kind::Design, None));
        env.insert("DO_NOT_TRACK".to_string(), "1".to_string());
        let (io, _) = Io::captured("", dir.clone(), env.clone());
        assert!(Kind::ALL.iter().all(|k| !allowed(&io, *k, None)));
    }

    // Catches a yes on staging counting on production, and a sign-out keeping the last person's yes.
    #[test]
    fn switches_belong_to_one_account_service_and_a_sign_out_clears_them() {
        let (dir, env) = home();
        let staging = Account::from_env(&env).unwrap();
        save(&staging, &[Kind::Design]).unwrap();
        let mut prod_env = env.clone();
        prod_env.remove("IMPECCABLE_ACCOUNT_URL");
        let production = Account::from_env(&prod_env).unwrap();
        assert!(on(&production).is_empty());
        let (io, _) = Io::captured("", dir.clone(), prod_env);
        assert!(!allowed(&io, Kind::Design, None));
        clear(&staging);
        assert!(on(&staging).is_empty());
    }

    // Catches a listing or JSON state that disagrees with the store.
    #[test]
    fn the_listing_names_every_kind_and_what_it_sends() {
        let (dir, env) = home();
        save(&Account::from_env(&env).unwrap(), &[Kind::Design]).unwrap();
        let (mut io, cap) = Io::captured("", dir.clone(), env.clone());
        assert_eq!(run_with(&[], &mut io, false, &mut |_, _| false), 0);
        let said = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
        for k in Kind::ALL {
            assert!(said.contains(k.sends()), "{said}");
        }
        assert!(said.contains("design       on"), "{said}");
        let (mut io, cap) = Io::captured("", dir, env);
        assert_eq!(run_with(&args(&["--json"]), &mut io, false, &mut |_, _| false), 0);
        let v: Value = serde_json::from_slice(&cap.stdout.borrow()).unwrap();
        assert_eq!(v["uploads"]["design"], true);
        assert_eq!(v["uploads"]["critiques"], false);
    }

    #[test]
    fn legacy_health_json_off_migrates_once_and_never_turns_anything_on() {
        // 1. Legacy health.json with design: false turns off design in an unmigrated uploads.json,
        //    preserves other kinds, writes healthMigrated once, and allows a later explicit opt-in.
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        crate::store::private_dir(&account.dir()).unwrap();
        crate::store::write_private(&path(&account), br#"{"on":["design","critiques"]}"#).unwrap();
        std::fs::write(account.home.join("health.json"), br#"{"design":false}"#).unwrap();
        assert_eq!(on(&account), vec![Kind::Critiques]);
        let stored: Value = serde_json::from_slice(&std::fs::read(path(&account)).unwrap()).unwrap();
        assert_eq!(stored["on"], json!(["critiques"]));
        assert_eq!(stored["healthMigrated"], json!(true));
        let (mut io, _) = Io::captured("", dir.clone(), env.clone());
        assert_eq!(run_with(&args(&["on", "design"]), &mut io, true, &mut |_, _| true), 0);
        assert_eq!(on(&account), vec![Kind::Design, Kind::Critiques]);

        // 2. Legacy health.json with sync: false also migrates design off, keeping other kinds.
        let (_dir2, env2) = home();
        let account2 = Account::from_env(&env2).unwrap();
        crate::store::private_dir(&account2.dir()).unwrap();
        crate::store::write_private(&path(&account2), br#"{"on":["design","setup"]}"#).unwrap();
        std::fs::write(account2.home.join("health.json"), br#"{"sync":false}"#).unwrap();
        assert_eq!(on(&account2), vec![Kind::Setup]);

        // 3. Unreadable / corrupt legacy health.json fails closed for design.
        let (_dir3, env3) = home();
        let account3 = Account::from_env(&env3).unwrap();
        crate::store::private_dir(&account3.dir()).unwrap();
        crate::store::write_private(&path(&account3), br#"{"on":["design"]}"#).unwrap();
        std::fs::write(account3.home.join("health.json"), b"{not json").unwrap();
        assert!(on(&account3).is_empty());

        // 4. Turning on another kind before on() runs still migrates design off instead of keeping it.
        let (dir4, env4) = home();
        let account4 = Account::from_env(&env4).unwrap();
        crate::store::private_dir(&account4.dir()).unwrap();
        crate::store::write_private(&path(&account4), br#"{"on":["design"]}"#).unwrap();
        std::fs::write(account4.home.join("health.json"), br#"{"design":false}"#).unwrap();
        let (mut io4, _) = Io::captured("", dir4, env4);
        assert_eq!(run_with(&args(&["on", "critiques"]), &mut io4, true, &mut |_, _| true), 0);
        assert_eq!(on(&account4), vec![Kind::Critiques]);

        // 5. Legacy health.json with sync/design true never turns uploads on.
        let (_dir5, env5) = home();
        let account5 = Account::from_env(&env5).unwrap();
        std::fs::create_dir_all(&account5.home).unwrap();
        std::fs::write(account5.home.join("health.json"), br#"{"sync":true,"design":true}"#).unwrap();
        assert!(on(&account5).is_empty());
    }

    fn sign_in(account: &Account) {
        let state = crate::store::State {
            schema: 1,
            taste: false,
            scopes: vec![],
            issuer: account.issuer.clone(),
            generation: 1,
            signed_in: true,
            backend: crate::store::Backend::File,
            token_endpoint: format!("{}/oauth/token", account.issuer),
            revocation_endpoint: None,
            login: 1,
            signed_out_at: 0,
            file_until_signed: false,
        };
        crate::store::Store::new(account).write_state(&state).unwrap();
    }

    #[test]
    fn critiques_on_turns_screenshots_on_for_signed_in_accounts_and_explicit_off_sticks() {
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        sign_in(&account);

        // (1) Turning critiques on also discloses and turns screenshots on when signed in.
        let (mut io, cap) = Io::captured("", dir.clone(), env.clone());
        let mut asked = String::new();
        assert_eq!(run_with(&args(&["on", "critiques"]), &mut io, true, &mut |_, q| { asked = q.to_string(); false }), 1);
        assert!(asked.contains("critiques") && asked.contains("screenshots"), "{asked}");
        assert!(on(&account).is_empty(), "declining keeps both off");

        assert_eq!(run_with(&args(&["on", "critiques"]), &mut io, true, &mut |_, q| { asked = q.to_string(); true }), 0);
        let stderr = String::from_utf8(cap.stderr.borrow().clone()).unwrap();
        assert!(stderr.contains(Kind::Critiques.sends()), "{stderr}");
        assert!(stderr.contains(Kind::Screenshots.sends()), "{stderr}");
        assert_eq!(on(&account), vec![Kind::Critiques, Kind::Screenshots]);
        assert!(allowed(&io, Kind::Critiques, None) && allowed(&io, Kind::Screenshots, None));
        let stored: Value = serde_json::from_slice(&std::fs::read(path(&account)).unwrap()).unwrap();
        assert_eq!(stored["screenshotsMigrated"], json!(true));

        // (2) Turning screenshots off on its own leaves critiques on, records explicit `"off"`,
        //     and stays off across reloads and other changes.
        assert_eq!(run_with(&args(&["off", "screenshots"]), &mut io, false, &mut |_, _| unreachable!()), 0);
        assert_eq!(on(&account), vec![Kind::Critiques]);
        assert!(allowed(&io, Kind::Critiques, None) && !allowed(&io, Kind::Screenshots, None));
        let stored_off: Value = serde_json::from_slice(&std::fs::read(path(&account)).unwrap()).unwrap();
        assert_eq!(stored_off["off"], json!(["screenshots"]));
        assert_eq!(stored_off["screenshotsMigrated"], json!(true));

        assert_eq!(run_with(&args(&["on", "design"]), &mut io, true, &mut |_, _| true), 0);
        assert_eq!(on(&account), vec![Kind::Design, Kind::Critiques]);
        assert!(!allowed(&io, Kind::Screenshots, None));
        let stored_after_design: Value = serde_json::from_slice(&std::fs::read(path(&account)).unwrap()).unwrap();
        assert_eq!(stored_after_design["off"], json!(["screenshots"]));

        // Explicitly turning screenshots back on removes it from `"off"`.
        assert_eq!(run_with(&args(&["on", "screenshots"]), &mut io, true, &mut |_, _| true), 0);
        assert_eq!(on(&account), vec![Kind::Design, Kind::Critiques, Kind::Screenshots]);
        let stored_back_on: Value = serde_json::from_slice(&std::fs::read(path(&account)).unwrap()).unwrap();
        assert!(stored_back_on.get("off").is_none(), "turning back on must clear explicit off: {stored_back_on}");
    }

    #[test]
    fn existing_signed_in_critiques_migrates_screenshots_once_and_respects_explicit_off_and_signed_out() {
        // (3a) Existing signed-in account with critiques on and screenshots never set migrates screenshots on once.
        let (_dir1, env1) = home();
        let account1 = Account::from_env(&env1).unwrap();
        sign_in(&account1);
        crate::store::private_dir(&account1.dir()).unwrap();
        crate::store::write_private(&path(&account1), br#"{"on":["critiques"],"healthMigrated":true}"#).unwrap();
        assert_eq!(on(&account1), vec![Kind::Critiques, Kind::Screenshots]);
        let stored1: Value = serde_json::from_slice(&std::fs::read(path(&account1)).unwrap()).unwrap();
        assert_eq!(stored1["on"], json!(["critiques", "screenshots"]));
        assert_eq!(stored1["screenshotsMigrated"], json!(true));

        // (3b) Account that already explicitly turned screenshots off keeps them off (via screenshotsMigrated or off).
        let (_dir2, env2) = home();
        let account2 = Account::from_env(&env2).unwrap();
        sign_in(&account2);
        crate::store::private_dir(&account2.dir()).unwrap();
        crate::store::write_private(&path(&account2), br#"{"on":["critiques"],"healthMigrated":true,"screenshotsMigrated":true}"#).unwrap();
        assert_eq!(on(&account2), vec![Kind::Critiques]);
        crate::store::write_private(&path(&account2), br#"{"on":["critiques"],"off":["screenshots"],"healthMigrated":true}"#).unwrap();
        assert_eq!(on(&account2), vec![Kind::Critiques]);

        // (3c) Pre-upgrade critiques on + legacy health.json design off: both migrations apply together.
        let (_dir3, env3) = home();
        let account3 = Account::from_env(&env3).unwrap();
        sign_in(&account3);
        crate::store::private_dir(&account3.dir()).unwrap();
        crate::store::write_private(&path(&account3), br#"{"on":["design","critiques"]}"#).unwrap();
        std::fs::write(account3.home.join("health.json"), br#"{"design":false}"#).unwrap();
        assert_eq!(on(&account3), vec![Kind::Critiques, Kind::Screenshots]);
        let stored3: Value = serde_json::from_slice(&std::fs::read(path(&account3)).unwrap()).unwrap();
        assert_eq!(stored3["healthMigrated"], json!(true));
        assert_eq!(stored3["screenshotsMigrated"], json!(true));

        // (3d) Pre-upgrade critiques on + immediate `uploads off critiques` never leaves screenshots on.
        let (dir4, env4) = home();
        let account4 = Account::from_env(&env4).unwrap();
        sign_in(&account4);
        crate::store::private_dir(&account4.dir()).unwrap();
        crate::store::write_private(&path(&account4), br#"{"on":["critiques"]}"#).unwrap();
        let (mut io4, _) = Io::captured("", dir4, env4);
        assert_eq!(run_with(&args(&["off", "critiques"]), &mut io4, false, &mut |_, _| unreachable!()), 0);
        assert!(on(&account4).is_empty());

        // (3e) Pre-upgrade critiques off (`design` only) never turns screenshots on.
        let (_dir5, env5) = home();
        let account5 = Account::from_env(&env5).unwrap();
        sign_in(&account5);
        crate::store::private_dir(&account5.dir()).unwrap();
        crate::store::write_private(&path(&account5), br#"{"on":["design"]}"#).unwrap();
        assert_eq!(on(&account5), vec![Kind::Design]);

        // (4) Signed-out account with critiques on is NOT migrated and uploads.json is left unmigrated;
        //     signing in later triggers the once-only migration cleanly.
        let (dir6, env6) = home();
        let account6 = Account::from_env(&env6).unwrap();
        crate::store::private_dir(&account6.dir()).unwrap();
        crate::store::write_private(&path(&account6), br#"{"on":["critiques"]}"#).unwrap();
        assert_eq!(on(&account6), vec![Kind::Critiques]);
        let raw6: Value = serde_json::from_slice(&std::fs::read(path(&account6)).unwrap()).unwrap();
        assert!(raw6.get("screenshotsMigrated").is_none(), "signed-out read must not mark screenshotsMigrated: {raw6}");
        let (mut io6, _) = Io::captured("", dir6, env6);
        assert_eq!(run_with(&args(&["on", "critiques"]), &mut io6, true, &mut |_, _| true), 0);
        assert_eq!(on(&account6), vec![Kind::Critiques]);
        sign_in(&account6);
        assert_eq!(on(&account6), vec![Kind::Critiques, Kind::Screenshots]);
    }
}
