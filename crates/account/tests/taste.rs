//! Taste reads use the fake issuer and file credentials only.
mod support;
use impeccable_account::{config::Account, login, session::Session, store::Store, taste};
use impeccable_common::Io;
use serde_json::{json, Value};
use std::time::Duration;
use support::fake::{browser, Fake};

fn signed_in(fake: &Fake, name: &str) -> (Io, Account) {
    fake.knobs.lock().unwrap().taste = true;
    let env = fake.env(name);
    login(&env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();
    let account = Account::from_env(&env).unwrap();
    let (io, _) = Io::captured("", account.home.clone(), env);
    (io, account)
}

#[test]
fn refresh_sanitizes_limits_revalidates_and_deletes() {
    let fake = Fake::start();
    let (io, account) = signed_in(&fake, "taste-read");
    let (mut io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
    let path = account.home.join("taste.json");
    assert!(taste::wanted(&io));
    let mut rules = vec![
        json!({"id":"bad id","text":"Bad id","direction":"prefer"}),
        json!({"id":"bad-direction","text":"Bad direction","direction":"other"}),
        json!({"id":"empty","text":"\u{0000}","direction":"prefer"}),
        json!({"id":"clean","text":"  Square\u{0000} corners   please  ","direction":"prefer","source":"seed","calls":2}),
    ];
    for n in 0..13 {
        rules.push(json!({"id":format!("r{n}"),"text":"é".repeat(260),"direction":"avoid"}));
    }
    fake.route("GET", "/cli/v1/taste", 200, vec![("etag", "\"v1\"".into())],
        json!({"version":1,"state":"ready","rules":rules,"say":"ignored","page":"ignored"}).to_string());
    assert_eq!(taste::run_refresh(&[], &mut io), 0);
    let read = || serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap();
    let mut cached = read();
    assert_eq!(cached["rules"].as_array().unwrap().len(), 12);
    assert_eq!(cached["rules"][11]["id"], "r10");
    assert_eq!(cached["rules"][0]["text"], "Square corners please");
    assert_eq!(cached["rules"][1]["text"].as_str().unwrap().chars().count(), 240);
    assert_eq!(cached["say"], "ignored");
    assert!(cached.get("page").is_none());
    assert!(cached["rules"][0].get("source").is_none());
    assert_eq!(cached["etag"], "\"v1\"");
    assert!(!taste::wanted(&io));
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }
    cached["issuer"] = "https://other.invalid".into();
    std::fs::write(&path, cached.to_string()).unwrap();
    assert!(taste::wanted(&io));
    taste::run_refresh(&[], &mut io);
    assert_eq!(fake.record.lock().unwrap().taste_reads[1], ("limit=12".into(), None));
    cached = read();
    cached["fetchedAt"] = 1.into();
    std::fs::write(&path, cached.to_string()).unwrap();
    assert!(taste::wanted(&io));
    fake.route("GET", "/cli/v1/taste", 304, vec![], "");
    taste::run_refresh(&[], &mut io);
    let refreshed = read();
    assert_eq!(fake.record.lock().unwrap().taste_reads[2],
        ("limit=12".into(), Some("\"v1\"".into())));
    cached["fetchedAt"] = refreshed["fetchedAt"].clone();
    assert_eq!(cached, refreshed);
    assert!(refreshed["fetchedAt"].as_u64().unwrap() > 1);
    fake.route("GET", "/cli/v1/taste", 500, vec![], "");
    taste::run_refresh(&[], &mut io);
    assert_eq!(read(), refreshed);
    for status in [404, 403] {
        // Each 403/404 pauses background refresh for the current login; sign in cleanly per case.
        login(&io.env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();
        std::fs::write(&path, refreshed.to_string()).unwrap();
        fake.route("GET", "/cli/v1/taste", status, vec![], "");
        taste::run_refresh(&[], &mut io);
        assert!(!path.exists());
    }
    login(&io.env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();
    std::fs::write(&path, refreshed.to_string()).unwrap();
    io.env.insert("IMPECCABLE_NO_TASTE".into(), "1".into());
    assert!(!taste::wanted(&io));
    taste::run_refresh(&[], &mut io);
    assert_eq!(read(), refreshed);
    io.env.remove("IMPECCABLE_NO_TASTE");
    // An abrupt close is a network failure, with no real service involved.
    fake.route("GET", "/cli/v1/taste", 0, vec![], "");
    taste::run_refresh(&[], &mut io);
    assert_eq!(read(), refreshed);
    // A pause answers 200 with no rules: the old rules leave the copy at once.
    for state in ["paused", "plan", "empty"] {
        login(&io.env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();
        std::fs::write(&path, refreshed.to_string()).unwrap();
        fake.route("GET", "/cli/v1/taste", 200, vec![], json!({"version": 1, "state": state, "rules": []}).to_string());
        taste::run_refresh(&[], &mut io);
        let now = read();
        assert_eq!(now["state"], state);
        assert_eq!(now["rules"], json!([]));
    }
    // CI never schedules detached work; a telemetry opt-out does not stop the read.
    let mut stale = refreshed.clone();
    stale["fetchedAt"] = 1.into();
    std::fs::write(&path, stale.to_string()).unwrap();
    io.env.insert("DO_NOT_TRACK".into(), "1".into());
    assert!(taste::wanted(&io));
    io.env.remove("DO_NOT_TRACK");
    io.env.insert("CI".into(), "1".into());
    assert!(!taste::wanted(&io));
    io.env.remove("CI");
    // A new sign-in may be another person: the copy goes.
    std::fs::write(&path, refreshed.to_string()).unwrap();
    login(&io.env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();
    assert!(!path.exists());
    std::fs::write(&path, refreshed.to_string()).unwrap();
    impeccable_account::logout(&io.env).unwrap();
    assert!(!path.exists());
    assert!(cap.stdout.borrow().is_empty());
    assert!(cap.stderr.borrow().is_empty());
}

#[test]
fn taste_metadata_and_saved_grant_follow_consent_and_refresh() {
    for (offered, granted) in [(false, false), (true, true), (true, false)] {
        let fake = Fake::start();
        fake.knobs.lock().unwrap().taste = offered;
        fake.knobs.lock().unwrap().taste_denied = !granted;
        let env = fake.env(if offered { "taste-offered" } else { "taste-off" });
        login(&env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();
        assert_eq!(fake.record.lock().unwrap().scopes[0].split_whitespace()
            .any(|s| s == "taste:read"), offered);
        let account = Account::from_env(&env).unwrap();
        assert_eq!(Store::new(&account).state().unwrap().taste, granted);
        let mut session = Session::load(&account).unwrap();
        session.refresh().unwrap();
        assert_eq!(session.state.taste, granted);
    }
}

#[test]
fn focused_reads_are_separate_and_old_servers_fall_back() {
    let fake = Fake::start();
    let (mut io, account) = signed_in(&fake, "taste-focus");
    let git = |args: &[&str]| assert!(std::process::Command::new("git").args(args).current_dir(&io.cwd).status().unwrap().success());
    git(&["init", "-q"]);
    git(&["config", "remote.origin.url", "https://github.com/owner/project.git"]);
    let body = json!({"version":1,"state":"ready","rules":[],"repositoryRules":[{"id":"repo","direction":"prefer","text":"Square corners"}]}).to_string();
    fake.route("GET", "/cli/v1/taste", 200, vec![("etag", "one".into())], body.as_str());
    for focus in ["web", "slides", "motion"] {
        taste::run_refresh(&["--focus".into(), focus.into()], &mut io);
        let path = account.home.join(format!("taste-{focus}.json"));
        assert!(path.exists());
        assert!(!taste::wanted_for(&io, Some(focus)));
        let cached: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(cached["repositoryRules"][0]["text"], "Square corners");
    }
    assert!(!account.home.join("taste.json").exists());
    taste::run_refresh(&[], &mut io);
    let reads = fake.record.lock().unwrap().taste_reads.clone();
    for (i, focus) in ["web", "slides", "motion"].iter().enumerate() {
        let q: std::collections::HashMap<_, _> = url::form_urlencoded::parse(reads[i].0.as_bytes()).into_owned().collect();
        assert_eq!(q.get("focus").unwrap(), focus);
        assert_eq!(q.get("repository").unwrap(), "owner/project");
    }
    assert!(!reads[3].0.contains("focus"));
    fake.route("GET", "/cli/v1/taste?limit=12&repository=owner%2Fproject&focus=slides", 400, vec![], r#"{"error":"focus"}"#);
    taste::run_refresh(&["--focus".into(), "slides".into()], &mut io);
    let reads = fake.record.lock().unwrap().taste_reads.clone();
    assert_eq!(reads.len(), 6);
    assert!(!reads[5].0.contains("focus"));
    assert_eq!(reads[5].1, None);
    impeccable_account::logout(&io.env).unwrap();
    for name in ["taste.json", "taste-web.json", "taste-slides.json", "taste-motion.json"] { assert!(!account.home.join(name).exists()); }
}

#[test]
fn notes_hash_stably_report_outcomes_and_validate_before_sending() {
    let fake = Fake::start();
    fake.knobs.lock().unwrap().cli_mcp = true;
    let (io, _) = signed_in(&fake, "taste-note");
    let base: Vec<String> = ["note", "--chose", "Square corners", "--rule", "Keep corners square"].iter().map(|s| s.to_string()).collect();
    let cases = [
        (json!({"outcome":"recorded"}), "recorded"),
        (json!({"outcome":"duplicate"}), "already recorded"),
        (json!({"outcome":"paused"}), "paused (taste capture is paused for your account)"),
        (json!({"outcome":"full"}), "full"),
        (
            json!({"outcome":"beta","beta":"Taste is in beta: turn it on from your Taste page.\x1b[31m"}),
            "Taste is in beta: turn it on from your Taste page.[31m",
        ),
        (
            json!({"outcome":"beta","beta":"  \n\t "}),
            "Taste is in beta: turn it on from your Taste page.",
        ),
        (
            json!({"outcome":"beta"}),
            "Taste is in beta: turn it on from your Taste page.",
        ),
    ];
    for (payload, line) in &cases {
        fake.route("POST", "/cli/v1/taste/calls", 200, vec![], payload.to_string());
        let (mut io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
        assert_eq!(taste::run(&base, &mut io), 0);
        assert_eq!(String::from_utf8_lossy(&cap.stdout.borrow()), format!("{line}\n"));
        let mut args = base.clone(); args.push("--json".into());
        let (mut io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
        assert_eq!(taste::run(&args, &mut io), 0);
        assert_eq!(serde_json::from_slice::<Value>(&cap.stdout.borrow()).unwrap(), *payload);
    }
    let (calls, outcomes_headers) = {
        let rec = fake.record.lock().unwrap();
        (rec.taste_calls.clone(), rec.taste_call_outcomes.clone())
    };
    assert_eq!(calls.len(), cases.len() * 2);
    assert!(
        outcomes_headers.iter().all(|h| h.as_deref() == Some("beta")),
        "every taste call must advertise X-Impeccable-Taste-Outcomes: beta: {outcomes_headers:?}"
    );
    assert!(calls.iter().all(|c| c == &calls[0]));
    assert_eq!(calls[0].as_object().unwrap().len(), 3);
    assert_eq!(calls[0]["event"].as_str().unwrap().len(), 64);
    let git = |args: &[&str]| assert!(std::process::Command::new("git").args(args).current_dir(&io.cwd).status().unwrap().success());
    git(&["init", "-q"]);
    git(&["config", "remote.origin.url", "https://github.com/owner/project.git"]);
    let (mut scoped_io, _) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&base, &mut scoped_io), 0);
    let scoped = fake.record.lock().unwrap().taste_calls.last().unwrap().clone();
    assert_eq!(scoped["repository"], "owner/project");
    assert_ne!(scoped["event"], calls[0]["event"]);
    let mut explicit = base.clone();
    explicit.extend(["--repository", "other/repo", "--event", "explicit", "--over", "Round corners"].map(String::from));
    assert_eq!(taste::run(&explicit, &mut scoped_io), 0);
    assert_eq!(fake.record.lock().unwrap().taste_calls.last().unwrap(), &json!({
        "chose":"Square corners", "rule":"Keep corners square", "over":"Round corners", "repository":"other/repo", "event":"explicit"
    }));
    fake.route("POST", "/cli/v1/taste/calls", 403, vec![], "{}");
    let (mut io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&base, &mut io), impeccable_account::SIGNED_OUT);
    assert!(String::from_utf8_lossy(&cap.stderr.borrow()).contains("npx impeccable@latest login"));
    let mut long = base.clone(); long[2] = "x".repeat(201);
    let before = fake.record.lock().unwrap().taste_calls.len();
    let (mut io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&long, &mut io), 1);
    assert!(String::from_utf8_lossy(&cap.stderr.borrow()).contains("200"));
    assert_eq!(fake.record.lock().unwrap().taste_calls.len(), before);
    impeccable_account::logout(&io.env).unwrap();
    let (mut io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&base, &mut io), impeccable_account::SIGNED_OUT);
    assert!(String::from_utf8_lossy(&cap.stderr.borrow()).contains("npx impeccable@latest login"));
}


#[test]
fn foreground_reads_revalidate_print_rules_say_and_rev_and_report_unchanged() {
    let fake = Fake::start();
    let (mut io, account) = signed_in(&fake, "taste-foreground");
    let body = json!({"version":1,"state":"ready","rules":[{"id":"person","text":"Personal rule","direction":"prefer"}],
        "repositoryRules":[{"id":"repo","text":"Repository rule","direction":"avoid"}], "say":"Applied your taste: <rule>"});
    fake.route("GET", "/cli/v1/taste", 200, vec![("etag", "rev-1".into())], body.to_string());
    let git = |args: &[&str]| assert!(std::process::Command::new("git").args(args).current_dir(&io.cwd).status().unwrap().success());
    git(&["init", "-q"]);
    git(&["config", "remote.origin.url", "https://github.com/owner/project.git"]);
    let args: Vec<String> = ["--focus", "slides", "--json"].map(String::from).into();
    let (mut read_io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&args, &mut read_io), 0);
    let v: Value = serde_json::from_slice(&cap.stdout.borrow()).unwrap();
    assert_eq!(v["rev"], "rev-1");
    assert_eq!(v["say"], body["say"]);
    assert_eq!(v["rules"], body["rules"]);
    assert_eq!(v["repositoryRules"], body["repositoryRules"]);
    assert!(account.home.join("taste-slides.json").exists());
    fake.route("GET", "/cli/v1/taste", 304, vec![], "");
    let (mut read_io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&["--focus=slides".into(), "--since".into(), "rev-1".into()], &mut read_io), 0);
    assert_eq!(String::from_utf8_lossy(&cap.stdout.borrow()), "Taste rules are unchanged (rev: rev-1).\n");
    assert_eq!(fake.record.lock().unwrap().taste_reads.last().unwrap().1.as_deref(), Some("rev-1"));
    let (mut read_io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&["--focus=slides".into(), "--since=rev-1".into(), "--json".into()], &mut read_io), 0);
    assert_eq!(serde_json::from_slice::<Value>(&cap.stdout.borrow()).unwrap(), json!({"unchanged":true,"rev":"rev-1"}));

    let (mut read_io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&["--focus=slides".into()], &mut read_io), 0);
    let text = String::from_utf8_lossy(&cap.stdout.borrow()).to_string();
    assert!(text.find("Personal rule").unwrap() < text.find("Repository rule").unwrap());
    assert!(!text.contains("<rule>") && !text.contains("<the rule>"), "{text}");
    assert!(
        text.contains("When a choice follows one of these rules, say \"Applied your taste:\" followed by the rule.")
            && text.contains("rev: rev-1"),
        "{text}"
    );
    io.env.insert("IMPECCABLE_NO_TASTE".into(), "1".into());
    let (mut read_io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&[], &mut read_io), 0);
    assert_eq!(String::from_utf8_lossy(&cap.stdout.borrow()), "Taste is off.\n");
    io.env.remove("IMPECCABLE_NO_TASTE");
    fake.route("GET", "/cli/v1/taste", 200, vec![], json!({"version":1,"state":"paused","rules":[]}).to_string());
    let (mut read_io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&[], &mut read_io), 0);
    assert_eq!(String::from_utf8_lossy(&cap.stdout.borrow()), "Taste is off.\n");
    // Paused personal taste with the repository's rules still served (t13v, 22 Nov).
    fake.route("GET", "/cli/v1/taste", 200, vec![("etag", "rev-2".into())], json!({"version":1,"state":"ready","paused":true,"rules":[],
        "repositoryRules":[{"id":"repo","text":"Repository rule","direction":"avoid"}]}).to_string());
    let (mut read_io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&["--focus=web".into()], &mut read_io), 0);
    let text = String::from_utf8_lossy(&cap.stdout.borrow()).to_string();
    assert!(text.starts_with("Your own taste is paused; these are this repository's rules.\n- Avoid: Repository rule\n"), "{text}");
    // A cache from a client that dropped `paused` fetches one full reply instead of trusting its ETag.
    let cached = account.home.join("taste-web.json");
    let mut old: Value = serde_json::from_slice(&std::fs::read(&cached).unwrap()).unwrap();
    old.as_object_mut().unwrap().remove("paused");
    std::fs::write(&cached, old.to_string()).unwrap();
    let (mut read_io, _cap) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&["--focus=web".into()], &mut read_io), 0);
    assert_eq!(fake.record.lock().unwrap().taste_reads.last().unwrap().1, None, "no ETag sent for an old cache");
    impeccable_account::logout(&io.env).unwrap();
    let (mut read_io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&[], &mut read_io), impeccable_account::SIGNED_OUT);
    assert!(String::from_utf8_lossy(&cap.stderr.borrow()).contains("npx impeccable@latest login"));
    let (mut read_io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&["--focus=bad".into()], &mut read_io), 1);
    assert!(String::from_utf8_lossy(&cap.stderr.borrow()).contains("web, slides or motion"));
}

#[test]
fn apply_prints_right_after_say_only_when_the_server_sends_it() {
    let fake = Fake::start();
    let (io, account) = signed_in(&fake, "taste-apply");
    let read = |args: &[&str]| {
        let (mut read_io, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
        assert_eq!(taste::run(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>(), &mut read_io), 0);
        let text = String::from_utf8_lossy(&cap.stdout.borrow()).to_string();
        text
    };
    let old = json!({"version":1,"state":"ready","rules":[{"id":"one","text":"Keep corners square.","direction":"prefer"}],
        "say":"Applied your taste: <the rule>"});
    let expected_say = "When a choice follows one of these rules, say \"Applied your taste:\" followed by the rule.";
    // An old server: text frames the `say` placeholder cleanly; JSON keeps the server's `say` verbatim.
    fake.route("GET", "/cli/v1/taste", 200, vec![("etag", "rev-1".into())], old.to_string());
    assert_eq!(read(&[]), format!("- Prefer: Keep corners square.\n{expected_say}\nrev: rev-1\n"));
    assert_eq!(serde_json::from_str::<Value>(&read(&["--json"])).unwrap(),
        json!({"state":"ready","rules":old["rules"],"repositoryRules":[],"say":old["say"],"rev":"rev-1","paused":false}));

    // Empty taste never prints the `say` template in text mode.
    let empty = json!({"version":1,"state":"empty","rules":[],"say":"Applied your taste: <the rule>"});
    fake.route("GET", "/cli/v1/taste", 200, vec![("etag", "rev-empty".into())], empty.to_string());
    assert_eq!(read(&[]), "Taste is empty.\nrev: rev-empty\n");
    fake.route("GET", "/cli/v1/taste", 200, vec![("etag", "rev-1".into())], old.to_string());
    let _ = read(&[]);

    // A cache written before `apply` existed fetches one full reply instead of trusting its ETag.
    let cached = account.home.join("taste.json");
    let mut before: Value = serde_json::from_slice(&std::fs::read(&cached).unwrap()).unwrap();
    before.as_object_mut().unwrap().remove("apply");
    std::fs::write(&cached, before.to_string()).unwrap();
    let mut new = old.clone();
    new["apply"] = json!("Treat these rules as settled.");
    fake.route("GET", "/cli/v1/taste", 200, vec![("etag", "rev-2".into())], new.to_string());
    assert_eq!(read(&[]), format!("- Prefer: Keep corners square.\n{expected_say}\nTreat these rules as settled.\nrev: rev-2\n"));
    assert_eq!(fake.record.lock().unwrap().taste_reads.last().unwrap().1, None, "no ETag sent for a cache without apply");
    assert_eq!(serde_json::from_str::<Value>(&read(&["--json"])).unwrap()["apply"], new["apply"]);
    // A revalidated copy keeps it.
    fake.route("GET", "/cli/v1/taste", 304, vec![], "");
    assert!(read(&[]).contains(&format!("{expected_say}\nTreat these rules as settled.\nrev: rev-2\n")));
    assert_eq!(fake.record.lock().unwrap().taste_reads.last().unwrap().1.as_deref(), Some("rev-2"));
}

#[test]
fn background_refresh_stops_for_beta_non_opt_in_plan_paused_and_auth_refusal() {
    let fake = Fake::start();
    let (mut io, account) = signed_in(&fake, "taste-bg-stop");
    let path = account.home.join("taste.json");

    // 1. User has not opted into Taste beta: server answers paused + beta line.
    // Background polling stops across every focus even after fetchedAt ages past 60s.
    fake.route(
        "GET",
        "/cli/v1/taste",
        200,
        vec![("etag", "\"beta-1\"".into())],
        json!({
            "version": 1,
            "state": "paused",
            "rules": [],
            "beta": "Taste is in beta: turn it on from your Taste page."
        })
        .to_string(),
    );
    assert!(taste::wanted(&io));
    assert_eq!(taste::run_refresh(&[], &mut io), 0);
    let mut cached: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(cached["beta"], true);
    cached["fetchedAt"] = 1.into();
    std::fs::write(&path, cached.to_string()).unwrap();
    for focus in [None, Some("web"), Some("slides"), Some("motion")] {
        assert!(!taste::wanted_for(&io, focus), "beta non-opt-in must stop background polling for {focus:?}");
    }
    // A second detached worker must also skip the network for every pause reason, not only keychain.
    let hits_after_beta = fake.hits("/cli/v1/taste");
    assert_eq!(taste::run_refresh(&[], &mut io), 0);
    assert_eq!(fake.hits("/cli/v1/taste"), hits_after_beta);

    // 2. Explicit foreground `impeccable taste --focus web` once the person opts in clears the
    // login-bound pause marker and restores scheduling even if whole `taste.json` still holds
    // the old beta entry.
    fake.route(
        "GET",
        "/cli/v1/taste",
        200,
        vec![("etag", "\"ready-1\"".into())],
        json!({
            "version": 1,
            "state": "ready",
            "rules": [{"id": "sq", "direction": "prefer", "text": "Square corners"}],
            "say": ""
        })
        .to_string(),
    );
    let (mut fg_io, _) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&["--focus".into(), "web".into()], &mut fg_io), 0);
    assert!(taste::wanted(&io), "clearing the marker via foreground read must restore whole-taste scheduling");

    // 2b. Plain `paused` reply also writes the login-bound marker and stops background workers.
    fake.route(
        "GET",
        "/cli/v1/taste",
        200,
        vec![],
        json!({ "version": 1, "state": "paused", "rules": [] }).to_string(),
    );
    assert_eq!(taste::run_refresh(&[], &mut io), 0);
    assert!(!taste::wanted(&io));
    let hits_after_paused = fake.hits("/cli/v1/taste");
    assert_eq!(taste::run_refresh(&[], &mut io), 0);
    assert_eq!(fake.hits("/cli/v1/taste"), hits_after_paused);

    // Foreground recovery clears the paused marker again.
    fake.route(
        "GET",
        "/cli/v1/taste",
        200,
        vec![("etag", "\"ready-2\"".into())],
        json!({
            "version": 1,
            "state": "ready",
            "rules": [{"id": "sq", "direction": "prefer", "text": "Square corners"}],
            "say": ""
        })
        .to_string(),
    );
    let (mut fg_io2, _) = Io::captured("", io.cwd.clone(), io.env.clone());
    assert_eq!(taste::run(&[], &mut fg_io2), 0);
    let mut ready_cached: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    ready_cached["fetchedAt"] = 1.into();
    std::fs::write(&path, ready_cached.to_string()).unwrap();
    assert!(taste::wanted(&io));

    // 3. Plan-ineligible reply stops background polling and subsequent workers.
    fake.route(
        "GET",
        "/cli/v1/taste",
        200,
        vec![],
        json!({ "version": 1, "state": "plan", "rules": [] }).to_string(),
    );
    assert_eq!(taste::run_refresh(&[], &mut io), 0);
    assert!(!taste::wanted(&io));
    assert!(!taste::wanted_for(&io, Some("web")));
    let hits_after_plan = fake.hits("/cli/v1/taste");
    assert_eq!(taste::run_refresh(&[], &mut io), 0);
    assert_eq!(fake.hits("/cli/v1/taste"), hits_after_plan);

    // 4. Auth/401/403 refusal stops background polling and workers until next interactive sign-in.
    login(&io.env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();
    assert!(taste::wanted(&io));
    fake.route("GET", "/cli/v1/taste", 403, vec![], json!({"error": "not_entitled"}).to_string());
    assert_eq!(taste::run_refresh(&[], &mut io), 0);
    assert!(!taste::wanted(&io), "403 must stop background retry loop until next sign-in");
    let hits_after_403 = fake.hits("/cli/v1/taste");
    assert_eq!(taste::run_refresh(&[], &mut io), 0);
    assert_eq!(fake.hits("/cli/v1/taste"), hits_after_403);

    // 4b. Lock contention must NOT record a keychain refusal pause.
    login(&io.env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();
    assert!(taste::wanted(&io));
    let held_lock = Store::new(&account).lock().unwrap();
    assert_eq!(taste::run_refresh(&[], &mut io), 0);
    drop(held_lock);
    assert!(taste::wanted(&io), "lock contention must never pause background taste permanently");

    // 5. Credential/keychain refusal (missing credentials while state.json says signed_in)
    // stops both `wanted` and subsequent `run_refresh` calls until next interactive sign-in.
    assert!(taste::wanted(&io));
    std::fs::remove_file(account.dir().join("credentials.json")).unwrap();
    let hits_before = fake.hits("/cli/v1/taste");
    assert_eq!(taste::run_refresh(&[], &mut io), 0);
    assert!(!taste::wanted(&io), "credential refusal must stop background scheduling");
    assert_eq!(taste::run_refresh(&[], &mut io), 0);
    assert_eq!(fake.hits("/cli/v1/taste"), hits_before);

    // Next interactive sign-in clears the refusal marker cleanly.
    login(&io.env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();
    assert!(taste::wanted(&io));
}

#[test]
fn taste_beta_asks_for_no_taste_scopes_and_follows_server_opt_in() {
    for joined in [false, true] {
        let fake = Fake::start();
        {
            let mut k = fake.knobs.lock().unwrap();
            k.taste = true;
            k.cli_mcp = true;
            k.taste_beta = true;
            k.taste_beta_joined = joined;
        }
        let env = fake.env(&format!("taste-beta-joined-{joined}"));
        login(&env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();

        // CLI asks for neither taste:read nor taste:write when impeccable_taste_beta is true.
        let asked = fake.record.lock().unwrap().scopes.join(" ");
        assert!(!asked.split_whitespace().any(|s| s == "taste:read"), "must not ask for taste:read in beta: {asked}");
        assert!(!asked.split_whitespace().any(|s| s == "taste:write"), "must not ask for taste:write in beta: {asked}");

        // Server's opt-in decides whether the grant carries taste:read.
        let account = Account::from_env(&env).unwrap();
        let state = Store::new(&account).state().unwrap();
        assert_eq!(state.taste, joined);
        let (mut io, _) = Io::captured("", account.home.clone(), env);
        assert_eq!(taste::wanted(&io), joined);
        if !joined {
            assert_eq!(taste::run_refresh(&[], &mut io), 0);
            assert_eq!(fake.hits("/cli/v1/taste"), 0);
        }
    }
}
