//! The How we build page's switches, read for session guidance and the CLI's
//! detached sync worker. Ids and on/off only: the lines the switches stand for are
//! compiled into the engine, so nothing here can put words into a rule file.
use crate::config::Account;
use crate::session::Session;
use impeccable_common::Io;
use serde_json::{json, Value};

/// What the service holds for this person and repository. `me` is the set the page shows
/// them (their own switches, falling back to the team's one by one); `None` only from a
/// service that predates that. `me_set` records whether they have chosen their own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub rev: u64,
    pub team: Option<Vec<String>>,
    pub me: Option<Vec<String>>,
    pub me_set: bool,
    /// Whether `team` is a set someone chose for this repository (its override, else its space's
    /// How we build). False for a repository no space holds, where `team` is all on.
    pub team_set: bool,
}

fn ids(v: &Value) -> Option<Option<Vec<String>>> {
    if v.is_null() {
        return Some(None);
    }
    let list = v.as_array()?;
    let out: Option<Vec<String>> = list.iter().map(|x| x.as_str().map(str::to_string)).collect();
    out.map(Some)
}

pub(crate) fn parse(body: &Value) -> Option<Remote> {
    let me = ids(body.get("me")?)?;
    // An older service sends `me: null` for "never set" and no `meSet`.
    let me_set = body.get("meSet").and_then(Value::as_bool).unwrap_or(me.is_some());
    let team_set = body.get("teamSet").and_then(Value::as_bool).unwrap_or(false);
    Some(Remote { rev: body["rev"].as_u64()?, team: ids(body.get("team")?)?, me, me_set, team_set })
}

/// The ids in force for this repository: a set someone chose for the repository (`team`, when
/// `teamSet`) wins, otherwise the person's own (`me`, falling back to `team`). `"team"` or `"me"`
/// names where they came from. The one precedence every reader of the How we build sets uses.
pub fn in_force(remote: Remote) -> (&'static str, Vec<String>) {
    let (from, ids) = if remote.team_set { ("team", remote.team) } else { ("me", remote.me.or(remote.team)) };
    (from, ids.unwrap_or_default())
}

/// How we build choices that change how the skill works rather than add a rule-file line. Never in
/// `agent_block::CATALOG`, so they never reach AGENTS.md or CLAUDE.md; `context` prints a fixed
/// token for each one that is on.
pub const BOOT_CHOICES: [&str; 2] = ["skiplayouts", "skipdirections"];

/// The repository key `context`'s boot reads How we build under: `Some(None)` for the person's own
/// cache, `Some(Some(key))` for a repository's. From `origin`, the read the boot already made for
/// Taste ([`crate::repo::Origin::boot_repo_key`]): no git process and no write of its own. `None`
/// when there is no account folder for this service, or the key can't be known that way.
pub fn boot_key(io: &Io, origin: &crate::repo::Origin) -> Option<Option<String>> {
    let account = Account::from_env(&io.env).ok()?;
    if !account.dir().is_dir() {
        return None;
    }
    origin.boot_repo_key(&io.cwd.to_string_lossy(), &io.env)
}

/// The [`BOOT_CHOICES`] and context switches on under `key` ([`boot_key`]), comma-joined, for `context`. Files only: the
/// cached `GET /cli/v1/agents` reply [`cached_read`] keeps, with its issuer, sign-in and one-day
/// checks, and never the network. `None` when nothing is on or nothing usable is cached.
pub fn boot_choices(io: &Io, key: Option<&str>) -> Option<String> {
    // A spent budget: the cache alone.
    let remote = cached_read(io, key, std::time::Instant::now())?;
    let (_, ids) = in_force(remote);
    // The choices plus the switches that only matter while Impeccable runs: `context` prints those
    // lines itself, so they never go into another tool's files.
    let context_switches = impeccable_context::context_cli::CONTEXT_SWITCHES.iter().map(|(id, _)| *id);
    let on: Vec<&str> = BOOT_CHOICES.into_iter().chain(context_switches).filter(|c| ids.iter().any(|i| i == c)).collect();
    (!on.is_empty()).then(|| on.join(","))
}

/// How old the cached reply may be before a boot reads it again in the background, as for Taste.
const REFRESH_AFTER_SECS: u64 = 60;

/// File-only gate for `context`'s detached `agent-lines-refresh`: a recorded sign-in, not CI, the
/// switch sync not switched off, and the cache under `key` missing, foreign, another sign-in's or
/// older than a minute. Never the network, never git.
pub fn refresh_wanted(io: &Io, key: Option<&str>) -> bool {
    let off = |k: &str| io.env.get(k).is_some_and(|v| !v.is_empty());
    if off("CI") || off("IMPECCABLE_NO_SWITCH_SYNC") {
        return false;
    }
    let Ok(account) = Account::from_env(&io.env) else { return false };
    let Some(state) = crate::store::Store::new(&account).state().filter(|s| s.signed_in) else { return false };
    let Some(path) = cache_path(&account, key) else { return false };
    let fresh = crate::store::read_private(&path).ok().flatten()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|v| {
            let now = crate::session::now();
            v["issuer"] == account.issuer
                && v["login"].as_u64() == Some(state.login)
                && v["fetchedAt"].as_u64().is_some_and(|at| at <= now && now - at < REFRESH_AFTER_SECS)
        });
    !fresh
}

/// The hidden detached worker `context` starts: `agent-lines-refresh --key <key>` or `--personal`.
/// One read with the stored sign-in, kept by [`cached_read`] only while that sign-in is current;
/// a signed-out machine reads and writes nothing. Silent, exit 0.
pub fn run_refresh(args: &[String], io: &mut Io) -> i32 {
    let key = match args {
        [flag] if flag == "--personal" => None,
        [flag, key] if flag == "--key" => Some(key.as_str()),
        _ => {
            io.err("Usage: impeccable agent-lines-refresh (--key <repository key> | --personal)\n");
            return 2;
        }
    };
    if !crate::sign_in_recorded(io) {
        return 0;
    }
    let Ok(account) = Account::from_env(&io.env) else { return 0 };
    let Some(path) = cache_path(&account, key) else { return 0 };
    // Waits its turn for the sign-in, which the boot's other workers may hold for a moment.
    let Some(mut link) = Link::open(io) else { return 0 };
    let url = match key {
        Some(k) => format!("{}/cli/v1/agents?repo={k}", account.issuer),
        None => format!("{}/cli/v1/agents", account.issuer),
    };
    let Ok(body) = link.session.call(|c, token| c.get_json(&url, Some(token))) else { return 0 };
    if parse(&body).is_some() && link.still_current() {
        keep(&account, &path, link.login, &body);
    }
    0
}

/// The reply as [`cached_read`] reads it back: whose, from where and when.
fn keep(account: &Account, path: &std::path::Path, login: u64, body: &Value) {
    let entry = json!({"issuer": account.issuer, "login": login, "fetchedAt": crate::session::now(), "remote": body});
    if crate::store::private_dir(&account.dir()).is_ok() {
        let _ = crate::store::write_private(path, entry.to_string().as_bytes());
    }
}

/// `agent-lines-<key>.json` under the account folder. Keys are hashes made by repo_key, never
/// paths supplied by a service or an argument: anything else is `None`.
fn cache_path(account: &Account, key: Option<&str>) -> Option<std::path::PathBuf> {
    if key.is_some_and(|k| k.len() != 64 || !k.bytes().all(|b| b.is_ascii_hexdigit())) {
        return None;
    }
    Some(account.dir().join(format!("agent-lines-{}.json", key.unwrap_or("personal"))))
}

/// Best-effort session guidance. Bound credential lookup, DNS and the whole GET together.
/// Expired tokens are left to the normal account workers; this path never refreshes.
/// Cache entries live for one day, allowing offline work without keeping old guidance indefinitely.
/// `deadline` is the caller's whole budget, started before its own work (the repository lookup).
pub fn cached_read(io: &Io, key: Option<&str>, deadline: std::time::Instant) -> Option<Remote> {
    use std::time::Duration;
    let account = Account::from_env(&io.env).ok()?;
    let path = cache_path(&account, key)?;
    let cached = || {
        let v: Value = serde_json::from_slice(&crate::store::read_private(&path).ok()??).ok()?;
        let at = v["fetchedAt"].as_u64()?;
        let now = crate::session::now();
        if v["issuer"] != account.issuer || at > now || now - at >= 86400 { return None; }
        // Never another sign-in's choices: an account switched to on the same service doesn't get
        // the last one's. Signed out, the day-old copy still serves (offline sessions).
        if let Some(current) = crate::store::Store::new(&account).state().filter(|s| s.signed_in) {
            if v["login"].as_u64() != Some(current.login) { return None; }
        }
        parse(&v["remote"])
    };
    let left = deadline.saturating_duration_since(std::time::Instant::now());
    if left < Duration::from_millis(150) {
        return cached();
    }
    let worker_account = account.clone();
    let key = key.map(str::to_owned);
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let result = (|| {
            let session = Session::load_for_upload(&worker_account, Duration::from_millis(100))?;
            let token = session.existing_access_token()?;
            let client = crate::http::Client::with_deadline(&worker_account, left.saturating_sub(Duration::from_millis(100)));
            let url = match key {
                Some(k) => format!("{}/cli/v1/agents?repo={k}", worker_account.issuer),
                None => format!("{}/cli/v1/agents", worker_account.issuer),
            };
            let body = client.get_json(&url, Some(token)).ok()?;
            parse(&body)?;
            session.store.state().filter(|s| s.signed_in && s.login == session.state.login)?;
            Some((body, session.state.login))
        })();
        let _ = tx.send(result);
    });
    match rx.recv_timeout(left).ok().flatten() {
        Some((body, login)) => {
            keep(&account, &path, login, &body);
            parse(&body)
        }
        None => cached(),
    }
}

/// One sign-in, carried through a whole refresh: the read and the check
/// before each write, so a sign-in to another account or a sign-out in between stops
/// the refresh instead of crossing accounts.
pub struct Link {
    account: Account,
    session: Session,
    login: u64,
}

impl Link {
    pub fn open(io: &Io) -> Option<Link> {
        let account = Account::from_env(&io.env).ok()?;
        let session = Session::load_for_upload_waiting(&account, std::time::Duration::from_secs(4))?;
        let login = session.state.login;
        Some(Link { account, session, login })
    }

    /// Whether this machine is still signed in with the sign-in the refresh began with.
    pub fn still_current(&self) -> bool {
        crate::store::Store::new(&self.account)
            .state()
            .is_some_and(|s| s.signed_in && s.login == self.login)
    }

    /// `GET /cli/v1/agents?repo=<key>`, the repository key uploads use; `None` on
    /// any failure.
    /// `GET /cli/v1/agents` with no repository: the person's own set, over an all-on team
    /// (a team's set reaches agents through SessionStart).
    pub fn fetch(&mut self) -> Option<Remote> {
        let url = format!("{}/cli/v1/agents", self.account.issuer);
        let body = self.session.call(|c, token| c.get_json(&url, Some(token))).ok()?;
        parse(&body)
    }

    /// `POST /cli/v1/agents/me` with one switch: writes the person's own space's How we build (their
    /// own installation's, else Personal), never a repository's. The new rev, or `None` on any failure.
    pub fn set_one(&mut self, id: &str, on: bool) -> Option<u64> {
        if !self.still_current() {
            return None;
        }
        let body = json!({ "switches": { id: on } });
        let url = format!("{}/cli/v1/agents/me", self.account.issuer);
        let answer = self.session.call(|c, token| c.post_json(&url, token, body.clone())).ok()?;
        answer["rev"].as_u64()
    }

    /// `GET /cli/v1/agents?repo=<key>`: the sets for one repository, by the key uploads
    /// send (never a name). A key out of the sign-in's reach reads as no repository.
    pub fn fetch_repo(&mut self, key: &str) -> Option<Remote> {
        let url = format!("{}/cli/v1/agents?repo={key}", self.account.issuer);
        let body = self.session.call(|c, token| c.get_json(&url, Some(token))).ok()?;
        parse(&body)
    }


}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the router does at boot: the key, then the choices under it.
    fn choices(io: &Io, origin: &crate::repo::Origin) -> Option<String> {
        boot_key(io, origin).and_then(|key| boot_choices(io, key.as_deref()))
    }

    #[test]
    fn cached_guidance_is_private_scoped_and_expires_even_when_signed_out() {
        let home = std::env::temp_dir().join(format!("guidance-cache-{}", std::process::id()));
        let env = std::collections::HashMap::from([("IMPECCABLE_HOME".into(), home.to_string_lossy().into_owned())]);
        let (mut io, _) = Io::captured_reader(Box::new(std::io::empty()), home.clone(), env);
        let account = Account::from_env(&io.env).unwrap();
        std::fs::create_dir_all(account.dir()).unwrap();
        let key = "a".repeat(64);
        let path = account.dir().join(format!("agent-lines-{key}.json"));
        let body = json!({"rev":7,"team":["a11y"],"me":["taste"],"teamSet":true});
        let mut entry = json!({"issuer":account.issuer,"fetchedAt":crate::session::now(),"remote":body});
        crate::store::write_private(&path, entry.to_string().as_bytes()).unwrap();
        // No budget left: the cache alone, no network.
        let spent = || std::time::Instant::now();
        assert!(cached_read(&io, Some(&key), spent()).unwrap().team_set);
        assert!(cached_read(&io, Some(&"b".repeat(64)), spent()).is_none());
        assert!(cached_read(&io, None, spent()).is_none());
        io.env.insert("IMPECCABLE_ACCOUNT_URL".into(), "https://other.example".into());
        assert!(cached_read(&io, Some(&key), spent()).is_none());
        io.env.remove("IMPECCABLE_ACCOUNT_URL");
        // Catches (#1862 review): another sign-in on the same service getting this one's choices.
        let state = crate::store::State {
            schema: 1, taste: false, scopes: vec![], issuer: account.issuer.clone(),
            generation: 1, signed_in: true, backend: crate::store::Backend::File,
            token_endpoint: "http://127.0.0.1:1/oauth/token".into(), revocation_endpoint: None, login: 2, subject: None, signed_out_at: 0, file_until_signed: false, pending_file_cleanup: false, keychain_migration_attempted: false,
        };
        crate::store::Store::new(&account).write_state(&state).unwrap();
        entry["login"] = json!(1);
        crate::store::write_private(&path, entry.to_string().as_bytes()).unwrap();
        assert!(cached_read(&io, Some(&key), spent()).is_none());
        entry["login"] = json!(2);
        crate::store::write_private(&path, entry.to_string().as_bytes()).unwrap();
        assert!(cached_read(&io, Some(&key), spent()).unwrap().team_set);
        entry["fetchedAt"] = json!(crate::session::now() - 86400);
        crate::store::write_private(&path, entry.to_string().as_bytes()).unwrap();
        assert!(cached_read(&io, Some(&key), spent()).is_none());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn boot_choices_come_from_a_fresh_same_service_cache_only() {
        // Catches (REN-3182): `context` naming a How we build choice that is off, from another
        // service's or a stale reply, or overriding a repository's own set with the person's.
        let root = std::env::temp_dir().join(format!("boot-choices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // Not a git repository: the person's own cache, `agent-lines-personal.json`.
        let project = root.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let env = std::collections::HashMap::from([
            ("IMPECCABLE_HOME".into(), root.join("home").to_string_lossy().into_owned()),
            ("IMPECCABLE_CREDENTIAL_STORE".into(), "file".into()),
        ]);
        let (mut io, _) = Io::captured_reader(Box::new(std::io::empty()), project.clone(), env);
        let account = Account::from_env(&io.env).unwrap();
        let none = crate::repo::Origin::from_raw(Ok(None));
        // No account folder for this service: nothing, and no git asked.
        assert_eq!(choices(&io, &none), None);
        crate::store::private_dir(&account.dir()).unwrap();
        let path = account.dir().join("agent-lines-personal.json");
        let plant = |remote: Value, issuer: &str, at: u64| {
            let entry = json!({"issuer": issuer, "fetchedAt": at, "remote": remote});
            crate::store::write_private(&path, entry.to_string().as_bytes()).unwrap();
        };
        let now = crate::session::now();
        // Absent: no cache at all.
        assert_eq!(choices(&io, &none), None);
        // Off: the ids aren't in the set (an older service never sends them). The switches that only
        // matter while Impeccable runs come along, for `context` to print.
        plant(json!({"rev":1,"team":["a11y"],"me":["a11y","wide","use"],"teamSet":false,"meSet":true}), &account.issuer, now);
        assert_eq!(choices(&io, &none).as_deref(), Some("wide,a11y"));
        // On, in a fixed order whatever the service's, with unknown ids left out.
        plant(json!({"rev":2,"team":[],"me":["skipdirections","a11y","skiplayouts","skipeverything"],"teamSet":false,"meSet":true}), &account.issuer, now);
        assert_eq!(choices(&io, &none).as_deref(), Some("skiplayouts,skipdirections,a11y"));
        plant(json!({"rev":3,"team":[],"me":["skipdirections"],"teamSet":false,"meSet":true}), &account.issuer, now);
        assert_eq!(choices(&io, &none).as_deref(), Some("skipdirections"));
        // A repository's own set wins over the person's, both ways.
        plant(json!({"rev":4,"team":["a11y"],"me":["skiplayouts"],"teamSet":true,"meSet":true}), &account.issuer, now);
        assert_eq!(choices(&io, &none).as_deref(), Some("a11y"));
        plant(json!({"rev":5,"team":["skiplayouts"],"me":[],"teamSet":true,"meSet":true}), &account.issuer, now);
        assert_eq!(choices(&io, &none).as_deref(), Some("skiplayouts"));
        // Stale: a day old.
        plant(json!({"rev":6,"team":[],"me":["skiplayouts"],"teamSet":false,"meSet":true}), &account.issuer, now - 86400 - 60);
        assert_eq!(choices(&io, &none), None);
        // Wrong issuer: another service's reply under this one's folder.
        plant(json!({"rev":7,"team":[],"me":["skiplayouts"],"teamSet":false,"meSet":true}), "https://other.example", now);
        assert_eq!(choices(&io, &none), None);
        // And another service read from this folder's copy never: its own folder is empty.
        plant(json!({"rev":8,"team":[],"me":["skiplayouts"],"teamSet":false,"meSet":true}), &account.issuer, now);
        assert_eq!(choices(&io, &none).as_deref(), Some("skiplayouts"));
        io.env.insert("IMPECCABLE_ACCOUNT_URL".into(), "https://api.staging.impeccable.style".into());
        assert_eq!(choices(&io, &none), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn boot_choices_take_the_key_from_the_boots_origin_read_and_start_no_git() {
        // Catches (REN-3182 review): the boot path asking git again, or writing a repository id,
        // for a key the Taste origin read already answers.
        use crate::repo::{Origin, GIT_RUNS};
        let root = std::env::temp_dir().join(format!("boot-choices-origin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        // A repository whose own git can't answer: anything asking it would find no origin.
        let project = root.join("project");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join(".git"), "gitdir: /nonexistent\n").unwrap();
        let env = std::collections::HashMap::from([
            ("IMPECCABLE_HOME".into(), home.to_string_lossy().into_owned()),
            ("HOME".into(), root.to_string_lossy().into_owned()),
            ("IMPECCABLE_CREDENTIAL_STORE".into(), "file".into()),
        ]);
        let (io, _) = Io::captured_reader(Box::new(std::io::empty()), project.clone(), env.clone());
        let account = Account::from_env(&io.env).unwrap();
        crate::store::private_dir(&account.dir()).unwrap();
        let plant = |key: &str| {
            let entry = json!({"issuer": account.issuer, "fetchedAt": crate::session::now(),
                "remote": {"rev":1,"team":[],"me":["skiplayouts"],"teamSet":false,"meSet":true}});
            crate::store::write_private(&account.dir().join(format!("agent-lines-{key}.json")), entry.to_string().as_bytes()).unwrap();
        };
        let key_of = |s: &str| {
            use sha2::{Digest, Sha256};
            Sha256::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>()
        };
        let git_runs = |f: &dyn Fn() -> Option<String>| {
            GIT_RUNS.with(|n| n.set(0));
            let out = f();
            (out, GIT_RUNS.with(|n| n.get()))
        };
        // A remote: its key, and no git process.
        let origin = Origin::from_raw(Ok(Some("git@github.com:owner/repo.git")));
        assert_eq!(origin.github_repository().as_deref(), Some("owner/repo"));
        plant(&key_of("https://github.com/owner/repo"));
        assert_eq!(git_runs(&|| choices(&io, &origin)), (Some("skiplayouts".into()), 0));
        // No remote and no kept id: nothing, no git, and no id written.
        let none = Origin::from_raw(Ok(None));
        assert_eq!(git_runs(&|| choices(&io, &none)), (None, 0));
        assert!(!home.join("health").exists());
        // A read that didn't answer: nothing, never the local id.
        assert_eq!(git_runs(&|| choices(&io, &Origin::from_raw(Err(())))), (None, 0));
        // No remote, with an id kept by an earlier upload: that id's key.
        let canonical = project.canonicalize().unwrap();
        let id_file = home.join("health").join("repos").join(key_of(&canonical.to_string_lossy()));
        std::fs::create_dir_all(id_file.parent().unwrap()).unwrap();
        let id = "0123456789abcdef0123456789abcdef";
        std::fs::write(&id_file, id).unwrap();
        plant(&key_of(id));
        assert_eq!(git_runs(&|| choices(&io, &none)), (Some("skiplayouts".into()), 0));
        // Outside any repository: the person's own cache.
        let outside = root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        let (io, _) = Io::captured_reader(Box::new(std::io::empty()), outside, env);
        plant("personal");
        assert_eq!(git_runs(&|| choices(&io, &none)), (Some("skiplayouts".into()), 0));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_repository_rooted_at_home_never_reads_the_persons_own_choices() {
        // Catches (REN-3182 review): a repository at HOME with no remote read as "outside any
        // repository", so its boot got the person's own choices instead of nothing.
        let root = std::env::temp_dir().join(format!("boot-choices-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let env = std::collections::HashMap::from([
            ("IMPECCABLE_HOME".into(), root.join(".impeccable").to_string_lossy().into_owned()),
            ("HOME".into(), root.to_string_lossy().into_owned()),
            ("USERPROFILE".into(), root.to_string_lossy().into_owned()),
            ("IMPECCABLE_CREDENTIAL_STORE".into(), "file".into()),
        ]);
        let (io, _) = Io::captured_reader(Box::new(std::io::empty()), root.clone(), env);
        let account = Account::from_env(&io.env).unwrap();
        crate::store::private_dir(&account.dir()).unwrap();
        let entry = json!({"issuer": account.issuer, "fetchedAt": crate::session::now(),
            "remote": {"rev":1,"team":[],"me":["skiplayouts"],"teamSet":false,"meSet":true}});
        crate::store::write_private(&account.dir().join("agent-lines-personal.json"), entry.to_string().as_bytes()).unwrap();
        let none = crate::repo::Origin::from_raw(Ok(None));
        assert_eq!(boot_key(&io, &none), None);
        assert_eq!(choices(&io, &none), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_signed_in_boot_with_no_fresh_cache_wants_a_refresh_and_a_signed_out_one_never() {
        // Catches (REN-3182 review): How we build choices reaching only harnesses whose session hook
        // fills the cache, or a refresh started for (and writing for) a signed-out machine.
        let root = std::env::temp_dir().join(format!("boot-choices-refresh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let env = std::collections::HashMap::from([
            ("IMPECCABLE_HOME".into(), root.join(".impeccable").to_string_lossy().into_owned()),
            ("HOME".into(), root.to_string_lossy().into_owned()),
            ("IMPECCABLE_CREDENTIAL_STORE".into(), "file".into()),
            ("IMPECCABLE_ACCOUNT_URL".into(), "http://127.0.0.1:9".into()),
        ]);
        let (mut io, _) = Io::captured_reader(Box::new(std::io::empty()), root.clone(), env);
        let account = Account::from_env(&io.env).unwrap();
        crate::store::private_dir(&account.dir()).unwrap();
        let path = account.dir().join("agent-lines-personal.json");
        // Signed out: never, cache or not, and the worker writes nothing.
        assert!(!refresh_wanted(&io, None));
        assert_eq!(run_refresh(&["--personal".into()], &mut io), 0);
        assert!(!path.exists());
        let state = crate::store::State {
            schema: 1, taste: false, scopes: vec![], issuer: account.issuer.clone(),
            generation: 1, signed_in: true, backend: crate::store::Backend::File,
            token_endpoint: "http://127.0.0.1:9/oauth/token".into(), revocation_endpoint: None, login: 2, subject: None, signed_out_at: 0, file_until_signed: false, pending_file_cleanup: false, keychain_migration_attempted: false,
        };
        crate::store::Store::new(&account).write_state(&state).unwrap();
        // Signed in, no cache: wanted, for the personal key and a repository's alike.
        assert!(refresh_wanted(&io, None));
        assert!(refresh_wanted(&io, Some(&"c".repeat(64))));
        assert!(!refresh_wanted(&io, Some("../escape")));
        let plant = |login: u64, at: u64, issuer: &str| {
            let entry = json!({"issuer": issuer, "login": login, "fetchedAt": at, "remote": {"rev":1,"team":[],"me":[]}});
            crate::store::write_private(&path, entry.to_string().as_bytes()).unwrap();
        };
        let now = crate::session::now();
        plant(2, now, &account.issuer);
        assert!(!refresh_wanted(&io, None), "fresh");
        plant(2, now - 61, &account.issuer);
        assert!(refresh_wanted(&io, None), "a minute old");
        plant(1, now, &account.issuer);
        assert!(refresh_wanted(&io, None), "another sign-in's");
        plant(2, now, "https://other.example");
        assert!(refresh_wanted(&io, None), "another service's");
        std::fs::remove_file(&path).unwrap();
        for off in ["CI", "IMPECCABLE_NO_SWITCH_SYNC"] {
            io.env.insert(off.into(), "1".into());
            assert!(!refresh_wanted(&io, None), "{off}");
            io.env.remove(off);
        }
        // The worker with a service that doesn't answer keeps nothing.
        assert_eq!(run_refresh(&["--personal".into()], &mut io), 0);
        assert!(!path.exists());
        assert_eq!(run_refresh(&["--key".into()], &mut io), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_set_nobody_wrote_reads_as_none_and_junk_reads_as_nothing() {
        let r = parse(&json!({ "rev": 3, "team": null, "me": ["taste", "loop"] })).unwrap();
        assert_eq!(r, Remote { rev: 3, team: None, me: Some(vec!["taste".into(), "loop".into()]), me_set: true, team_set: false });
        // The current shape: both sets always arrays, and whether the person set their own.
        let r = parse(&json!({ "rev": 4, "team": ["wide"], "me": ["wide"], "teamSet": false, "meSet": false })).unwrap();
        assert_eq!((r.me.as_deref(), r.me_set), (Some(&["wide".to_string()][..]), false));
        // An older service's `me: null` is "never set".
        assert!(!parse(&json!({ "rev": 1, "team": null, "me": null })).unwrap().me_set);
        assert!(parse(&json!({ "rev": "3", "team": null, "me": [] })).is_none());
        assert!(parse(&json!({ "rev": 3, "team": null, "me": [1] })).is_none());
        assert!(parse(&json!({ "rev": 3, "team": null })).is_none());
    }
}
