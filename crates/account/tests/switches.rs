//! How we build's one-switch write, as `loop connect` and `loop disconnect` send it (REN-2877).
mod support;
use impeccable_account::{config::Account, login, switches::Link};
use impeccable_common::Io;
use std::time::Duration;
use support::fake::{browser, Fake};

// Catches a `loop connect` that never reaches the page that is now the only writer of the switches: the write
// names only the Loop step, never a `first` seed, and on or off as asked.
#[test]
fn the_loop_step_is_written_alone_to_the_persons_own_space() {
    let fake = Fake::start();
    let env = fake.env("switch-write");
    login(&env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();
    let account = Account::from_env(&env).unwrap();
    let (io, _) = Io::captured("", account.home.clone(), env);
    fake.route("POST", "/cli/v1/agents/me", 200, vec![], r#"{"outcome":"set","rev":5,"team":["use"],"me":["loop"],"teamSet":false,"meSet":true}"#);
    let mut link = Link::open(&io).expect("signed in");
    assert_eq!(link.set_one("loop", true), Some(5));
    assert_eq!(link.set_one("loop", false), Some(5));
    let sent: Vec<serde_json::Value> =
        fake.record.lock().unwrap().bodies.iter().filter(|(p, _)| p == "/cli/v1/agents/me").map(|(_, v)| v.clone()).collect();
    assert_eq!(sent, vec![serde_json::json!({"switches":{"loop":true}}), serde_json::json!({"switches":{"loop":false}})]);
}
