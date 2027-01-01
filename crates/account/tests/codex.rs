//! Commands that need the account, inside and outside Codex's command sandbox.
#![cfg(unix)]
mod support;
use impeccable_account::{codex::BLOCKED, config::Account, journeys, login, run_whoami, setup_status, taste, world};
use impeccable_common::Io;
use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;
use support::fake::{browser, Fake};

type Env = HashMap<String, String>;

fn signed_in(name: &str) -> (Fake, Env) {
    let fake = Fake::start();
    {
        let mut knobs = fake.knobs.lock().unwrap();
        (knobs.taste, knobs.cli_mcp) = (true, true);
    }
    let env = fake.env(name);
    login(&env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();
    (fake, env)
}

/// The same sign-in, at an account service nothing answers for.
fn unplug(env: &mut Env) {
    let from = Account::from_env(env).unwrap();
    env.insert("IMPECCABLE_ACCOUNT_URL".into(), "http://127.0.0.1:1".into());
    let to = Account::from_env(env).unwrap();
    std::fs::rename(from.dir(), to.dir()).unwrap();
    let state = to.dir().join("state.json");
    let text = std::fs::read_to_string(&state).unwrap().replace(&from.issuer, &to.issuer);
    std::fs::write(state, text).unwrap();
}

/// The access token runs out, and the lock a renewal takes can't be opened for writing, as the sandbox refuses it.
fn deny_renewal(env: &Env) {
    let dir = Account::from_env(env).unwrap().dir();
    let file = dir.join("credentials.json");
    let mut secret: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    secret["access_expires_at"] = 0.into();
    std::fs::write(&file, secret.to_string()).unwrap();
    std::fs::set_permissions(dir.join("lock"), std::fs::Permissions::from_mode(0o400)).unwrap();
}

/// What the command says on both streams, and its exit code.
fn run(command: fn(&mut Io) -> i32, env: &Env, codex: &[&str]) -> (String, i32) {
    let mut env = env.clone();
    env.extend(codex.iter().map(|k| (k.to_string(), "1".to_string())));
    let (mut io, out) = Io::captured("", env["HOME"].clone().into(), env);
    let code = command(&mut io);
    let text = |b: &std::rc::Rc<std::cell::RefCell<Vec<u8>>>| String::from_utf8(b.borrow().clone()).unwrap();
    (text(&out.stdout) + &text(&out.stderr), code)
}

const COMMANDS: [(&str, fn(&mut Io) -> i32); 6] = [
    ("world", |io| world::run(&["some-world".into()], io)),
    ("whoami", |io| run_whoami(&[], io)),
    ("whoami --json", |io| run_whoami(&["--json".into()], io)),
    ("status", |io| setup_status::run(&[], io)),
    ("taste note", |io| taste::run(&["note", "--chose", "a", "--rule", "b"].map(String::from), io)),
    ("journeys", |io| journeys::run(&["list".into()], io)),
];

#[test]
fn only_a_failure_codexs_sandbox_causes_is_called_codexs() {
    // Catches: a blocked command reading as an outage or a lost sign-in, and an outage, a denied folder or a missing
    // sign-in that isn't Codex's reading as Codex's.
    // SAFETY: geteuid has no preconditions. Root opens any file, so nothing here would be denied.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    const SANDBOX: &str = "CODEX_SANDBOX";
    const NO_NETWORK: &str = "CODEX_SANDBOX_NETWORK_DISABLED";
    let (_gone, mut unreachable) = signed_in("codex-unreachable");
    unplug(&mut unreachable);
    let (_fake, denied) = signed_in("codex-denied");
    deny_renewal(&denied);
    let signed_out_fake = Fake::start();
    let signed_out = signed_out_fake.env("codex-signed-out");
    for (case, env, codex, says_codex) in [
        ("network off", &unreachable, &[SANDBOX, NO_NETWORK][..], true),
        ("folder denied", &denied, &[SANDBOX], true),
        ("an outage with network on", &unreachable, &[SANDBOX], false),
        ("an outage outside Codex", &unreachable, &[NO_NETWORK], false),
        ("a denied folder outside Codex", &denied, &[NO_NETWORK], false),
        ("signed out", &signed_out, &[SANDBOX, NO_NETWORK], false),
    ] {
        for (name, command) in COMMANDS {
            let (plain, plain_code) = run(command, env, &[]);
            let (said, code) = run(command, env, codex);
            // As `--json` carries it, on one line.
            let in_json = serde_json::to_string(BLOCKED).unwrap();
            assert_eq!(said.contains(BLOCKED) || said.contains(&in_json), says_codex, "{name}, {case}: {said}");
            assert_eq!(code, plain_code, "{name}, {case}: the exit code moved");
            if !says_codex {
                assert_eq!(said, plain, "{name}, {case}: the words moved");
            }
        }
    }
}

#[test]
fn taste_in_codexs_sandbox_never_asks_a_signed_in_person_to_sign_in() {
    // SAFETY: as above.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let (_fake, env) = signed_in("codex-taste");
    deny_renewal(&env);
    let read: fn(&mut Io) -> i32 = |io| taste::run(&["--focus".into(), "web".into()], io);
    let (_, plain_code) = run(read, &env, &[]);
    assert_eq!(run(read, &env, &["CODEX_SANDBOX"]), (format!("{BLOCKED}\n"), plain_code));

    // A sign-in without taste access still has to be made again.
    let state = Account::from_env(&env).unwrap().dir().join("state.json");
    let mut stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&state).unwrap()).unwrap();
    stored["taste"] = false.into();
    std::fs::write(&state, stored.to_string()).unwrap();
    assert_eq!(run(read, &env, &["CODEX_SANDBOX"]), run(read, &env, &[]));
}

#[test]
fn taste_says_codex_when_only_the_sign_ins_folder_is_allowed() {
    // SAFETY: as above.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let (_fake, env) = signed_in("codex-taste-copy");
    let lock = Account::from_env(&env).unwrap().home.join("taste.lock");
    std::fs::write(&lock, "").unwrap();
    std::fs::set_permissions(&lock, std::fs::Permissions::from_mode(0o400)).unwrap();
    let read: fn(&mut Io) -> i32 = |io| taste::run(&["--focus".into(), "web".into()], io);
    let (plain, plain_code) = run(read, &env, &[]);
    assert!(!plain.contains(BLOCKED), "{plain}");
    assert_eq!(run(read, &env, &["CODEX_SANDBOX"]), (format!("{BLOCKED}\n"), plain_code));
}
