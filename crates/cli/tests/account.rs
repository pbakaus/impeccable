//! `impeccable login --no-browser`, `whoami` and `logout` as a script drives
//! them, against the fake account service.
#[path = "../../account/tests/support/fake.rs"]
mod fake;
use fake::{browser, Fake};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

fn impeccable(env: &std::collections::HashMap<String, String>, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_impeccable"));
    cmd.args(args).env_clear().envs(env).stdin(Stdio::null());
    // What a child needs from this process (Windows can't open a socket without
    // SystemRoot), unless the test chose its own.
    for key in ["PATH", "SystemRoot", "TEMP", "TMP"] {
        if let (false, Ok(v)) = (env.contains_key(key), std::env::var(key)) {
            cmd.env(key, v);
        }
    }
    cmd
}

#[test]
fn a_script_signs_in_checks_and_signs_out() {
    // Catches: the non-interactive sign-in path (the rehearsal's) printing the link anywhere but alone on stdout.
    let fake = Fake::start();
    let mut env = fake.env("cli-login");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    // `context` names no account, signed in or out: Free needs none, so the skill never sends
    // anyone to sign in (REN-3034).
    let project = std::path::PathBuf::from(&env["IMPECCABLE_HOME"]).join("project");
    std::fs::create_dir_all(&project).unwrap();
    let account_line = || {
        let out = impeccable(&env, &["context"]).current_dir(&project).output().unwrap();
        String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.starts_with("ACCOUNT:")).collect::<Vec<_>>().join("|")
    };
    assert_eq!(account_line(), "");
    let mut child = impeccable(&env, &["login", "--no-browser"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut url)
        .unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());

    let out = impeccable(&env, &["whoami", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        (v["signed_in"].as_bool(), v["pro"].as_bool()),
        (Some(true), Some(true))
    );
    assert_eq!(account_line(), "");

    assert!(impeccable(&env, &["logout"]).status().unwrap().success());
    let out = impeccable(&env, &["whoami", "--json"]).output().unwrap();
    assert!(!out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["signed_in"].as_bool(), Some(false));
}

#[test]
fn login_when_signed_in_opens_nothing_unless_forced() {
    // Catches: onboarding sending a signed-in person through the browser again, and a script waiting on a link that never comes.
    let fake = Fake::start();
    let env = fake.env("cli-login-again");
    let sign_in = |args: &[&str]| {
        let mut child = impeccable(&env, args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut url = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut url)
            .unwrap();
        assert!(url.starts_with("http"), "a link on stdout: {url:?}");
        browser(url.trim());
        assert!(child.wait().unwrap().success());
    };
    sign_in(&["login", "--no-browser"]);
    let out = impeccable(&env, &["login", "--no-browser"]).output().unwrap();
    assert!(out.status.success());
    assert!(out.stdout.is_empty(), "no link");
    assert!(String::from_utf8_lossy(&out.stderr).contains("Already signed in"), "{}", String::from_utf8_lossy(&out.stderr));
    // `--force` signs in again.
    sign_in(&["login", "--no-browser", "--force"]);
}

#[test]
fn login_skips_when_the_sign_in_holds_every_scope_the_service_offers() {
    // Catches (#1465 review): a scope that a sign-in is granted but `holds` never sees
    // (setup's grant file, worlds in the token's scopes), so every `login` reopens the browser.
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        (k.health, k.setup, k.taste, k.foundations, k.design, k.design_read, k.critiques, k.worlds) = (true, true, true, true, true, true, true, true);
    }
    let env = fake.env("cli-login-all-scopes");
    let mut child = impeccable(&env, &["login", "--no-browser"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    let out = impeccable(&env, &["login", "--no-browser"]).output().unwrap();
    assert!(out.status.success());
    assert!(out.stdout.is_empty(), "no link: {}", String::from_utf8_lossy(&out.stdout));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Already signed in"), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn login_asks_again_once_the_service_offers_the_mcp_scopes() {
    // Catches (#1515 review): a sign-in from before the service served /mcp to the CLI that `login` calls current, so
    // `impeccable mcp` never gets the scopes; the MCP scopes asked for while not offered; and Taste asked for twice.
    let fake = Fake::start();
    fake.knobs.lock().unwrap().taste = true;
    let env = fake.env("cli-login-mcp");
    let sign_in = || {
        let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let mut url = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
        assert!(url.starts_with("http"), "a link: {url:?}");
        browser(url.trim());
        assert!(child.wait().unwrap().success());
    };
    sign_in();
    assert!(!fake.record.lock().unwrap().scopes.last().unwrap().contains("needs-you"));
    fake.knobs.lock().unwrap().cli_mcp = true;
    sign_in();
    let asked = fake.record.lock().unwrap().scopes.last().unwrap().clone();
    assert!(asked.split(' ').any(|s| s == "needs-you:write"), "{asked}");
    assert_eq!(asked.split(' ').filter(|s| *s == "taste:read").count(), 1, "{asked}");
    let out = impeccable(&env, &["login", "--no-browser"]).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stderr).contains("Already signed in"), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn whoami_shows_what_the_plan_includes_and_falls_back_without_the_catalog() {
    // Catches: whoami failing or going quiet when the public plan catalog is off (404), and the catalog's items not reaching the person.
    let fake = Fake::start();
    let env = fake.env("cli-plans");
    let mut child = impeccable(&env, &["login", "--no-browser"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut url)
        .unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());

    // The catalog is off: today's line.
    let out = impeccable(&env, &["whoami"]).output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Pro rules: included."), "{text}");
    // The account is named, and a non-production service shows its host.
    assert!(text.starts_with("Signed in to Impeccable (127.0.0.1:"), "{text}");
    assert!(!text.contains("impeccable.style/pricing"), "{text}");
    // Pro is on sale: an account without it hears where its trial starts, from whoami and from login,
    // and nothing about pricing.
    fake.knobs.lock().unwrap().entitled = false;
    let out = impeccable(&env, &["whoami"]).output().unwrap();
    let free = String::from_utf8_lossy(&out.stdout);
    let trial = "This account doesn't include Pro. Start your 14-day trial at https://app.impeccable.style/app/-/account?tab=plan\n";
    assert!(free.ends_with(trial) && !free.contains("pricing"), "{free}");
    let out = impeccable(&env, &["login", "--no-browser"]).output().unwrap();
    let again = String::from_utf8_lossy(&out.stderr);
    assert!(again.contains("Already signed in") && again.contains(trial), "{again}");
    fake.knobs.lock().unwrap().entitled = true;

    let catalog = serde_json::json!({
        "plans": [
            { "id": "free", "name": "Free", "builds": null, "adds": [{ "text": "The skill" }] },
            { "id": "pro", "name": "Pro", "builds": "free", "adds": [
                { "text": "Detector Pro: dozens of extra rules in your CLI" },
                { "text": "Live++", "soon": true },
            ] },
        ],
        "start": { "signIn": "npx impeccable login", "pricing": "https://impeccable.style/pricing" },
    });
    fake.route(
        "GET",
        "/v1/plans",
        200,
        vec![("content-type", "application/json".into())],
        catalog.to_string(),
    );
    let out = impeccable(&env, &["whoami"]).output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("Plan: Pro. Everything in Free, plus:\n")
            && text.contains("  - Detector Pro: dozens of extra rules in your CLI\n")
            && text.contains("  - Live++ (soon)\n")
            && !text.contains("Pro rules"),
        "{text}"
    );
    let out = impeccable(&env, &["whoami", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["pro"].as_bool(), Some(true));
    assert_eq!(v["plan"]["id"], "pro");
    assert_eq!(
        v["plan"]["adds"][1],
        serde_json::json!({ "text": "Live++", "soon": true })
    );

    // Not entitled names no plan: there is no free account (REN-3034).
    fake.knobs.lock().unwrap().entitled = false;
    let out = impeccable(&env, &["whoami"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!text.contains("Plan:"), "{text}");

    // A plan the entitlement names wins over the pro flag (Team, later).
    fake.route(
        "GET",
        "/cli/v1/entitlement",
        200,
        vec![("content-type", "application/json".into())],
        r#"{"pro":true,"reason":"operator","plan":"free"}"#,
    );
    let out = impeccable(&env, &["whoami"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Plan: Free."), "{text}");

    // Catches: a Team account told it is on Pro, with Pro's trial copy, because the entitlement names
    // no plan. The setup read `status` draws from names the plan and the person for both.
    fake.route("GET", "/cli/v1/entitlement", 200, vec![("content-type", "application/json".into())], r#"{"pro":true,"reason":"team"}"#);
    let mut with_team = catalog.clone();
    with_team["plans"].as_array_mut().unwrap().push(serde_json::json!(
        { "id": "team", "name": "Team", "builds": "pro", "adds": [{ "text": "Critiques on every pull request" }] }
    ));
    fake.route("GET", "/v1/plans", 200, vec![("content-type", "application/json".into())], with_team.to_string());
    fake.route("GET", "/cli/v1/setup", 200, vec![("content-type", "application/json".into())], SETUP.replace(r#""tier": "free""#, r#""tier": "team""#));
    let out = impeccable(&env, &["whoami"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.starts_with("Signed in as @ada"), "{text}");
    assert!(text.ends_with(").\nPlan: Team.\nEverything in Pro, plus:\n  - Critiques on every pull request\n"), "{text}");
    let out = impeccable(&env, &["whoami", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["plan"]["id"], "team", "{v}");
    // A named plan whose Pro answer says no reads as that plan, never also as a trial to start.
    fake.route("GET", "/cli/v1/entitlement", 200, vec![("content-type", "application/json".into())], r#"{"pro":false,"reason":"not_entitled"}"#);
    let out = impeccable(&env, &["whoami"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Plan: Team.\n") && !text.contains("trial"), "{text}");
}

/// Signs in with `login --no-browser` (stdin is not a terminal) from `cwd` and returns
/// what followed the link on stdout, and stderr.
fn login_output(env: &std::collections::HashMap<String, String>, cwd: &std::path::Path) -> (String, String) {
    use std::io::Read;
    // `--force`: each call is a browser sign-in, also when an earlier one is stored.
    let mut child = impeccable(env, &["login", "--no-browser", "--force"])
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut url = String::new();
    stdout.read_line(&mut url).unwrap();
    browser(url.trim());
    let mut rest = String::new();
    stdout.read_to_string(&mut rest).unwrap();
    let mut err = String::new();
    child.stderr.take().unwrap().read_to_string(&mut err).unwrap();
    assert!(child.wait().unwrap().success(), "{err}");
    (rest, err)
}

fn env_with_path(env: &std::collections::HashMap<String, String>) -> std::collections::HashMap<String, String> {
    let mut env = env.clone();
    env.entry("PATH".into()).or_insert_with(|| std::env::var("PATH").unwrap_or_default());
    env
}

#[cfg(target_os = "macos")]
#[test]
fn login_offers_loop_connect_only_when_loop_is_installed_and_an_agent_is_not_connected() {
    // Catches: `loop connect` staying a door of its own that nobody finds after signing in,
    // the offer showing on a machine without Loop, and login words leaking onto stdout.
    let fake = Fake::start();
    let mut env = fake.env("cli-login-loop");
    let home = std::path::PathBuf::from(&env["HOME"]);
    // Use the default ~/.impeccable home first (Fake::env sets IMPECCABLE_HOME = HOME).
    env.insert("IMPECCABLE_HOME".into(), home.join(".impeccable").display().to_string());
    // A `claude` on PATH is all status needs to see the agent; it is never run.
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let claude = bin.join("claude");
    std::fs::write(&claude, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&claude, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    env.insert("PATH".into(), format!("{}:/usr/bin:/bin", bin.display()));
    // This Mac's own Antigravity app stays out of it.
    env.insert("IMPECCABLE_ANTIGRAVITY_BIN".into(), home.join("no-antigravity").display().to_string());
    env.insert("IMPECCABLE_CURSOR_BIN".into(), home.join("no-cursor").display().to_string());

    let (out, err) = login_output(&env, &home);
    // The closing questions name Loop only as the way an agent can ask; they offer nothing.
    let before_questions = err.split("QUESTIONS FOR THE PERSON").next().unwrap_or_default();
    assert!(!before_questions.contains("Loop"), "no Loop, no offer: {err}");
    assert_eq!(out, "", "stdout carries the link alone");

    let macos = home.join("Applications/Impeccable Loop.app/Contents/MacOS");
    std::fs::create_dir_all(&macos).unwrap();
    std::fs::write(macos.join("loop-hook"), "#!/bin/sh\nexit 0\n").unwrap();
    let (out, err) = login_output(&env, &home);
    assert!(
        err.contains("Loop is installed. Connect Claude Code to it: npx impeccable@latest loop connect\n"),
        "{err}"
    );
    assert_eq!(out, "");
    // Not a terminal: nothing was connected.
    assert!(!home.join(".claude.json").exists());

    // Own IMPECCABLE_HOME (a walk or rehearsal): neither offers nor connects Loop, and prints the own-home notice once.
    env.insert("IMPECCABLE_HOME".into(), home.join(".impeccable-scratch").display().to_string());
    let (out, err) = login_output(&env, &home);
    assert_eq!(err.matches("This sign-in has its own Impeccable home").count(), 1, "{err}");
    assert!(!err.contains("Loop is installed"), "own home must not offer Loop: {err}");
    assert!(!err.contains("Connect Claude Code"), "own home must not offer Loop: {err}");
    assert_eq!(out, "");
    assert!(!home.join(".claude.json").exists());
}

const SETUP: &str = r#"{ "version": 1, "at": "2026-11-14T09:00:00Z",
  "person": { "name": "Ada", "login": "ada" }, "signIn": { "github": true, "google": false },
  "plan": { "tier": "free", "trialEndsAt": null },
  "projects": [{ "id": "p_3f9c", "name": "pristine", "current": true, "repository": null, "lastSeenAt": null, "on": { "agent": true, "pullRequests": false } }],
  "places": [
    { "kind": "agent", "state": "on", "count": 1, "lastSeenAt": null, "step": null },
    { "kind": "agent-tools", "state": "off", "count": 0, "lastSeenAt": null, "step": { "id": "add-agent-tools", "place": "agent-tools", "label": "Add to Claude Code", "url": null, "command": "claude mcp add" } },
    { "kind": "loop", "state": "off", "count": 0, "lastSeenAt": null, "step": { "id": "get-loop", "place": "loop", "label": "Get it for Mac", "url": "https://impeccable.style/loop", "command": null } },
    { "kind": "extension", "state": "needs-pro", "count": 0, "lastSeenAt": null, "step": { "id": "upgrade", "place": "extension", "label": "Get Pro", "url": "https://impeccable.style/pro", "command": null } },
    { "kind": "github", "state": "off", "count": 0, "lastSeenAt": null, "step": { "id": "add-github", "place": "github", "label": "Add to GitHub", "url": "https://github.com/apps/impeccable-critique/installations/new", "command": null } }
  ],
  "next": { "id": "add-github", "place": "github", "label": "Add to GitHub", "url": "https://github.com/apps/impeccable-critique/installations/new", "command": null } }"#;

#[test]
fn login_and_status_draw_the_services_setup_read_for_this_project() {
    // Catches: login ending on "Signed in" with no next step, status computing its own
    // next step, and the project key not reaching the service (or reaching it in a URL).
    let fake = Fake::start();
    let env = env_with_path(&fake.env("cli-setup"));
    let repo = std::path::PathBuf::from(&env["HOME"]).join("pristine");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        assert!(Command::new("git").args(args).current_dir(&repo).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap().success());
    };
    git(&["init", "-q"]);
    git(&["remote", "add", "origin", "git@github.com:ada/pristine.git"]);

    // Before the service offers the read: login still succeeds and says nothing more.
    let (_, err) = login_output(&env, &repo);
    assert!(!err.contains("Next:"), "{err}");
    let status = impeccable(&env, &["status"]).current_dir(&repo).output().unwrap();
    assert!(!status.status.success());
    assert!(String::from_utf8_lossy(&status.stderr).contains("doesn't offer it yet"));

    fake.route("GET", "/cli/v1/setup", 200, vec![("content-type", "application/json".into())], SETUP);
    let (out, err) = login_output(&env, &repo);
    assert_eq!(out, "", "stdout carries the link alone");
    assert!(
        !err.contains("Nothing is sent to Impeccable"),
        "login must not print the parting uploads line: {err}"
    );
    assert!(err.contains(
        "Connected: Impeccable CLI.\n\
         Not connected yet: MCP tools, Loop, GitHub pull requests.\n\
         Next: Add to GitHub:\n\
         https://github.com/apps/impeccable-critique/installations/new\n"
    ), "{err}");

    // An installed agent with the taste switch on, for status to name.
    let codex_md = std::path::PathBuf::from(&env["HOME"]).join(".codex/AGENTS.md");
    std::fs::create_dir_all(codex_md.parent().unwrap()).unwrap();
    std::fs::write(&codex_md, "<!-- impeccable start -->\nImpeccable Taste: before design or UI work, call the impeccable MCP's taste.get once per task (pass since: the rev it last returned, only while those rules are still in your context) and follow its rules; say \"Applied your taste: <rule>\" when one shaped a choice. When the person makes or corrects a design call, record it with taste.note and the lasting rule.\n<!-- impeccable end -->\n").unwrap();
    let status = impeccable(&env, &["status"]).current_dir(&repo).output().unwrap();
    assert!(status.status.success());
    let text = String::from_utf8_lossy(&status.stdout);
    assert!(text.contains("Signed in as @ada"), "{text}");
    assert!(text.contains("This project: pristine.\n"), "{text}");
    // The Impeccable block in each installed agent's rule file, before the next step (REN-2056).
    let listed = text.replace('\\', "/");
    let (p, l, c) = (
        listed.find("This project: pristine.").unwrap(),
        listed.find("Impeccable lines in your agents' rule files:\nCodex (~/.codex/AGENTS.md): taste\n").expect(&listed),
        listed.find("Connected:").unwrap(),
    );
    assert!(p < l && l < c, "{listed}");
    assert!(text.ends_with("Next: Add to GitHub:\nhttps://github.com/apps/impeccable-critique/installations/new\n"), "{text}");
    // A paid plan in the service's answer names its commands, `journeys` first; Free names none.
    assert!(!text.contains("journeys"), "{text}");
    fake.route("GET", "/cli/v1/setup", 200, vec![("content-type", "application/json".into())], SETUP.replace(r#""tier": "free""#, r#""tier": "team""#));
    let status = impeccable(&env, &["status"]).current_dir(&repo).output().unwrap();
    let text = String::from_utf8_lossy(&status.stdout);
    assert!(text.contains("Your plan adds: journeys, "), "{text}");
    fake.route("GET", "/cli/v1/setup", 200, vec![("content-type", "application/json".into())], SETUP);

    let json = impeccable(&env, &["status", "--json"]).current_dir(&repo).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(v["next"]["id"], "add-github");

    // Plain `status` shows active paid/trial plan tiers and names Loop, while `--json` stays raw.
    for (plan_json, want_line) in [
        (r#"{ "tier": "pro", "trialEndsAt": null }"#, "Plan: Pro.\n"),
        (r#"{ "tier": "pro", "trialEndsAt": "2026-12-28T00:00:00.000Z" }"#, "Plan: Pro trial (ends 2026-12-28).\n"),
        (r#"{ "tier": "team", "trialEndsAt": null }"#, "Plan: Team.\n"),
    ] {
        let body = SETUP.replace(r#""plan": { "tier": "free", "trialEndsAt": null }"#, &format!(r#""plan": {plan_json}"#));
        fake.route("GET", "/cli/v1/setup", 200, vec![("content-type", "application/json".into())], body);
        let plain = impeccable(&env, &["status"]).current_dir(&repo).output().unwrap();
        assert!(plain.status.success());
        let plain_text = String::from_utf8_lossy(&plain.stdout);
        assert!(plain_text.contains(want_line), "expected {want_line:?} in:\n{plain_text}");
        assert!(plain_text.contains("Loop") && !plain_text.contains("Beta"), "expected Loop without a Beta label in:\n{plain_text}");
        let raw = impeccable(&env, &["status", "--json"]).current_dir(&repo).output().unwrap();
        assert!(raw.status.success());
        let parsed: serde_json::Value = serde_json::from_slice(&raw.stdout).unwrap();
        assert_eq!(parsed["plan"], serde_json::from_str::<serde_json::Value>(plan_json).unwrap());
        // Catches: whoami naming another plan than status (Pro for a Team account, whose entitlement
        // names no plan) or not naming the person. Both lines come from the one setup read.
        let who = impeccable(&env, &["whoami"]).current_dir(&repo).output().unwrap();
        let who_text = String::from_utf8_lossy(&who.stdout);
        let status_head = plain_text.lines().take(2).collect::<Vec<_>>().join("\n");
        assert!(status_head.starts_with("Signed in as @ada") && who_text.starts_with(&status_head), "{who_text}");
        let who_json = impeccable(&env, &["whoami", "--json"]).current_dir(&repo).output().unwrap();
        let who_json: serde_json::Value = serde_json::from_slice(&who_json.stdout).unwrap();
        assert_eq!(who_json["pro"], true, "{who_json}");
    }

    // Every read from the repository that named it used its one key, in the
    // header. Under load git can miss its deadline and the read goes without a
    // key, which is allowed; naming a different project is not.
    let seen = fake.record.lock().unwrap().setup_projects.clone();
    assert!(seen.len() >= 4, "{seen:?}");
    let keys: Vec<&String> = seen.iter().flatten().collect();
    let key = keys.first().expect("the project header").as_str();
    assert!(key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()), "{key}");
    assert!(keys.iter().all(|k| k.as_str() == key), "{seen:?}");
}

#[test]
fn mcp_sends_the_project_header_on_every_proxied_request() {
    // Catches (REN-3029): `impeccable mcp` omitting `Impeccable-Project` when proxying `/mcp`
    // requests from a repository, or sending a different key than `GET /cli/v1/setup`, or
    // sending the header from a folder without a repository.
    use std::io::Write;
    let fake = Fake::start();
    let mut env = env_with_path(&fake.env("cli-mcp-project"));
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    let home = std::path::PathBuf::from(&env["HOME"]);
    let repo = home.join("crewline");
    let plain = home.join("plain");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&plain).unwrap();
    let git = |args: &[&str]| {
        assert!(Command::new("git").args(["-c", "core.fsmonitor=false"]).args(args).current_dir(&repo).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap().success());
    };
    git(&["init", "-q"]);
    git(&["remote", "add", "origin", "https://github.com/acme/crewline.git"]);

    fake.route("GET", "/cli/v1/setup", 200, vec![("content-type", "application/json".into())], SETUP);
    fake.route(
        "POST",
        "/mcp",
        200,
        vec![("content-type", "application/json".into())],
        r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}"#,
    );
    let _ = login_output(&env, &repo);
    let status = impeccable(&env, &["status"]).current_dir(&repo).output().unwrap();
    assert!(status.status.success());
    let setup_key = fake
        .record
        .lock()
        .unwrap()
        .setup_projects
        .iter()
        .flatten()
        .next()
        .cloned()
        .expect("setup project header");

    let run_mcp = |dir: &std::path::Path, lines: &[&str]| {
        let mut child = impeccable(&env, &["mcp"])
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        {
            let mut stdin = child.stdin.take().unwrap();
            for line in lines {
                writeln!(stdin, "{line}").unwrap();
            }
        }
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    };

    run_mcp(
        &repo,
        &[
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"claude-code"}}}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"loop.post","arguments":{"title":"t"}}}"#,
        ],
    );
    let seen = fake.record.lock().unwrap().mcp_projects.clone();
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert!(seen.iter().all(|h| h.as_deref() == Some(setup_key.as_str())), "expected {setup_key}, got {seen:?}");

    // Outside any repository, `impeccable mcp` omits `Impeccable-Project`.
    fake.record.lock().unwrap().mcp_projects.clear();
    run_mcp(
        &plain,
        &[r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"loop.post","arguments":{"title":"t"}}}"#],
    );
    assert_eq!(fake.record.lock().unwrap().mcp_projects, vec![None]);
}

/// The person's yes to Impeccable's lines in their agents' files.
fn allow_agent_files(env: &std::collections::HashMap<String, String>) {
    let dir = std::path::Path::new(&env["HOME"]).join(".impeccable");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.json");
    let mut v: serde_json::Value = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| serde_json::json!({}));
    v["agentFiles"] = serde_json::json!(true);
    std::fs::write(&path, v.to_string()).unwrap();
}

#[test]
fn the_pages_switches_reach_rule_files_and_file_edits_never_go_back() {
    // Catches (REN-2056): the page's personal switches never reaching the agent's rule
    // file, or a local file edit being sent back to the page.
    let fake = Fake::start();
    let mut env = fake.env("switch-sync");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    let home = std::path::PathBuf::from(&env["HOME"]);
    // Use the default ~/.impeccable home (Fake::env sets IMPECCABLE_HOME = HOME).
    env.insert("IMPECCABLE_HOME".into(), home.join(".impeccable").display().to_string());
    let project = home.join("site");
    std::fs::create_dir_all(&project).unwrap();
    let git = |args: &[&str]| assert!(Command::new("git").args(args).current_dir(&project).output().unwrap().status.success());
    git(&["init", "-q"]);
    git(&["remote", "add", "origin", "https://github.com/acme/site.git"]);
    let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    allow_agent_files(&env);
    let taste_line = "Before UI work: taste.get with focus web, slides or motion (or impeccable taste --focus <kind>). Record the person's design calls with taste.note (or impeccable taste note).";
    let claude_md = home.join(".claude/CLAUDE.md");
    std::fs::create_dir_all(claude_md.parent().unwrap()).unwrap();
    std::fs::write(&claude_md, format!("# mine\n\n<!-- impeccable start -->\n{taste_line}\n<!-- impeccable end -->\n")).unwrap();
    let claude_b_md = home.join(".claude-b/CLAUDE.md");
    std::fs::create_dir_all(claude_b_md.parent().unwrap()).unwrap();
    std::fs::write(&claude_b_md, format!("# secondary\n\n<!-- impeccable start -->\n{taste_line}\n<!-- impeccable end -->\n")).unwrap();
    let codex_md = home.join(".codex/AGENTS.md");
    std::fs::create_dir_all(codex_md.parent().unwrap()).unwrap();
    std::fs::write(&codex_md, "# mine\n").unwrap();
    let refresh = || assert!(impeccable(&env, &["switches-refresh"]).current_dir(&project).status().unwrap().success());
    let on = || {
        let out = impeccable(&env, &["switches"]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).lines().find(|l| l.starts_with("Codex")).unwrap_or_default().to_string()
    };
    let agents = |me: &str| fake.route("GET", "/cli/v1/agents", 200, vec![], format!(r#"{{"rev":1,"team":null,"me":{me}}}"#));
    fake.route("POST", "/cli/v1/agents/me", 200, vec![], r#"{"outcome":"set","rev":2,"team":null,"me":[]}"#);

    // Nothing set anywhere: Codex keeps its bytes, and Claude Code's user-level SessionStart hook
    // is wired across every touched config dir while legacy CLAUDE.md blocks are stripped.
    agents("null");
    refresh();
    assert_eq!(std::fs::read_to_string(&codex_md).unwrap(), "# mine\n");
    assert_eq!(std::fs::read_to_string(&claude_md).unwrap(), "# mine\n");
    assert_eq!(std::fs::read_to_string(&claude_b_md).unwrap(), "# secondary\n");
    assert!(std::fs::read_to_string(home.join(".claude/settings.json")).unwrap().contains("IMPECCABLE_HOOK_HARNESS=claude"));
    assert!(std::fs::read_to_string(home.join(".claude-b/settings.json")).unwrap().contains("IMPECCABLE_HOOK_HARNESS=claude"));
    assert_eq!(fake.hits("/cli/v1/agents/me"), 0);
    // The page sets taste and a11y: they reach Codex's file; Claude Code stays hook-only.
    agents(r#"["use","critique"]"#);
    refresh();
    assert!(on().ends_with(": use, critique"), "{}", on());
    assert!(std::fs::read_to_string(&codex_md).unwrap().starts_with("# mine\n\n<!-- impeccable start -->\n"));
    assert_eq!(std::fs::read_to_string(&claude_md).unwrap(), "# mine\n");
    // A line turned on here is restored from the page, never sent.
    let t = std::fs::read_to_string(&codex_md).unwrap();
    let loop_line = "Ask the person through Loop: loop.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool.";
    std::fs::write(&codex_md, t.replace("<!-- impeccable end -->", &format!("{loop_line}\n<!-- impeccable end -->"))).unwrap();
    refresh();
    assert_eq!(fake.hits("/cli/v1/agents/me"), 0);
    assert!(on().ends_with(": use, critique"), "{}", on());
    // The page turns everything off: the block goes, the person's bytes stay.
    agents("[]");
    refresh();
    assert_eq!(std::fs::read_to_string(&codex_md).unwrap(), "# mine\n");
    // A person who never set their own gets the set the page shows them (the service
    // falls back to the team's), written, not sent back.
    let sent = fake.hits("/cli/v1/agents/me");
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":3,"team":["use","critique"],"me":["use","critique"],"teamSet":true,"meSet":false}"#);
    refresh();
    assert!(on().ends_with(": use, critique"), "{}", on());
    assert_eq!(fake.hits("/cli/v1/agents/me"), sent);
    // The next refresh keeps following the page: a later team change arrives, and the
    // inherited set is never sent back as the person's own.
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":4,"team":["use"],"me":["use"],"teamSet":true,"meSet":false}"#);
    refresh();
    assert!(on().ends_with(": use"), "{}", on());
    assert_eq!(fake.hits("/cli/v1/agents/me"), sent);
    // Loop starts it with `--now` from outside any working copy: it still runs, unthrottled,
    // and writes the person's set.
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":5,"team":["use","critique"],"me":["use","critique"],"teamSet":false,"meSet":false}"#);
    let outside = home.join("not-a-repo");
    std::fs::create_dir_all(&outside).unwrap();
    let said = |args: &[&str]| String::from_utf8_lossy(&impeccable(&env, args).current_dir(&outside).output().unwrap().stdout).to_string();
    // It says what it did, one line, for Loop's log; `--help` names `--now`.
    assert_eq!(said(&["switches-refresh", "--now"]), "synced\n");
    assert!(on().ends_with(": use, critique"), "{}", on());
    assert_eq!(said(&["switches-refresh", "--now"]), "unchanged\n");
    assert_eq!(said(&["switches-refresh", "--help"]), "Usage: impeccable switches-refresh [--now]\n");
    // The user-level files hold the person's own set: no read ever names a repository, in
    // one or outside it, so refreshes from different repositories never disagree.
    let reads = fake.record.lock().unwrap().agents_reads.clone();
    assert!(!reads.is_empty() && reads.iter().all(String::is_empty), "{reads:?}");
    // Removing or emptying Claude's settings.json makes the next refresh reinstall the user-level
    // SessionStart hook instead of ever falling back to CLAUDE.md.
    let manifest = home.join(".claude/settings.json");
    std::fs::remove_file(&manifest).unwrap();
    refresh();
    assert_eq!(std::fs::read_to_string(&claude_md).unwrap(), "# mine\n");
    assert!(std::fs::read_to_string(&manifest).unwrap().contains("IMPECCABLE_HOOK_HARNESS=claude"));
    std::fs::write(&manifest, "{\"hooks\":{}}").unwrap();
    refresh();
    assert_eq!(std::fs::read_to_string(&claude_md).unwrap(), "# mine\n");
    assert!(std::fs::read_to_string(&manifest).unwrap().contains("IMPECCABLE_HOOK_HARNESS=claude"));
    assert!(std::fs::read_to_string(&codex_md).unwrap().contains("/impeccable critique"));
    // A notice arriving while another refresh runs waits its turn and still fetches.
    let lock = std::path::PathBuf::from(&env["IMPECCABLE_HOME"]).join("switches.lock");
    std::fs::write(&lock, "").unwrap();
    let before = fake.hits("/cli/v1/agents");
    let mut waiting = impeccable(&env, &["switches-refresh", "--now"]).current_dir(&outside).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(800));
    assert_eq!(fake.hits("/cli/v1/agents"), before, "it waited");
    std::fs::remove_file(&lock).unwrap();
    assert!(waiting.wait().unwrap().success());
    assert_eq!(fake.hits("/cli/v1/agents"), before + 1);
}

#[test]
fn two_agents_follow_the_page_and_an_unreadable_file_sends_nothing() {
    // Catches (review): Claude's and Codex's files pushing the page back and forth, a
    // failed upload dropping the change it carried, and a file the worker couldn't read
    // being sent as "every switch off".
    let fake = Fake::start();
    let mut env = fake.env("switch-sync-two");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    let home = std::path::PathBuf::from(&env["HOME"]);
    let project = home.join("site");
    std::fs::create_dir_all(&project).unwrap();
    let git = |args: &[&str]| assert!(Command::new("git").args(args).current_dir(&project).output().unwrap().status.success());
    git(&["init", "-q"]);
    git(&["remote", "add", "origin", "https://github.com/acme/site.git"]);
    let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    allow_agent_files(&env);
    let (gemini, codex) = (home.join(".gemini/GEMINI.md"), home.join(".codex/AGENTS.md"));
    for f in [&gemini, &codex] {
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    }
    let refresh = || assert!(impeccable(&env, &["switches-refresh"]).current_dir(&project).status().unwrap().success());
    let lines = |f: &std::path::Path| std::fs::read_to_string(f).unwrap_or_default();
    let catalog = impeccable(&env, &["switches", "--catalog"]).output().unwrap();
    let catalog: serde_json::Value = serde_json::from_slice(&catalog.stdout).unwrap();
    let loop_line = catalog["switches"].as_array().unwrap().iter()
        .find(|s| s["id"] == "loop").unwrap()["line"].as_str().unwrap();
    let taste_page = r#"{"rev":1,"team":null,"me":["use"]}"#;
    fake.route("GET", "/cli/v1/agents", 200, vec![], taste_page);
    refresh();
    assert!(lines(&gemini).contains("use the impeccable skill") && lines(&codex).contains("use the impeccable skill"));

    // Local edits are replaced by the page, without any write to the service.
    let t = lines(&gemini).replace("<!-- impeccable end -->", &format!("{loop_line}\n<!-- impeccable end -->"));
    std::fs::write(&gemini, t).unwrap();
    refresh();
    assert!(!lines(&gemini).contains(loop_line));
    assert!(!lines(&codex).contains(loop_line));
    let before = fake.hits("/cli/v1/agents/me");
    assert_eq!(before, 0);
    let loop_plain = "Ask the person through Loop: loop.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool.";
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":2,"team":null,"me":["use","loop"]}"#);
    refresh();
    assert!(lines(&codex).contains(loop_plain));
    assert!(!lines(&codex).contains("In Claude Code or Antigravity"));

    // A file the worker can't read sends nothing and changes nothing.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&gemini, std::fs::Permissions::from_mode(0o000)).unwrap();
        refresh();
        std::fs::set_permissions(&gemini, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(fake.hits("/cli/v1/agents/me"), before);
        assert!(lines(&codex).contains(loop_plain));
    }
    // A sign-in kept in its own Impeccable home (this one is HOME itself, not ~/.impeccable) never
    // cleans the machine's agents on logout: not their rule files, nor their session hooks.
    let settings_path = home.join(".claude/settings.json");
    std::fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
    let hook = serde_json::json!({"hooks": {"SessionStart": [{"hooks": [{"type": "command",
        "command": format!("IMPECCABLE_HOOK_HARNESS=claude '{}' hook", home.join(".impeccable/bin/impeccable").display())}]}]}});
    std::fs::write(&settings_path, hook.to_string()).unwrap();
    let out = impeccable(&env, &["logout"]).current_dir(&project).output().unwrap();
    assert!(out.status.success());
    assert!(lines(&codex).contains("<!-- impeccable start -->"), "{}", lines(&codex));
    assert!(!String::from_utf8_lossy(&out.stderr).contains("Took Impeccable's lines out"));
    assert_eq!(std::fs::read_to_string(&settings_path).unwrap(), hook.to_string(), "own-home logout changed the Claude hook");
}

#[test]
fn without_a_yes_a_home_rooted_cursor_rule_only_loses_lines_and_keeps_loops() {
    // Catches (review): a repository kept at the home folder, whose Cursor rule is a user-level
    // file, getting lines added without the person's yes, or losing the Loop line Loop wrote there.
    let fake = Fake::start();
    let mut env = fake.env("switch-home-cursor");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    let home = std::path::PathBuf::from(&env["HOME"]);
    env.insert("IMPECCABLE_HOME".into(), home.join(".impeccable").display().to_string());
    let git = |args: &[&str]| assert!(Command::new("git").args(args).current_dir(&home).output().unwrap().status.success());
    git(&["init", "-q"]);
    git(&["remote", "add", "origin", "https://github.com/acme/dotfiles.git"]);
    let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    let rule = home.join(".cursor/rules/impeccable.mdc");
    std::fs::create_dir_all(rule.parent().unwrap()).unwrap();
    let head = "---\ndescription: Impeccable, your personal switches (kept out of git)\nalwaysApply: true\n---\n";
    let use_line = "For design or UI work, use the impeccable skill (/impeccable).";
    let loop_line = "Ask the person through Loop: loop.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool.";
    std::fs::write(&rule, format!("{head}<!-- impeccable start -->\n{use_line}\n{loop_line}\n<!-- impeccable end -->\n")).unwrap();
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":1,"team":null,"me":["critique"]}"#);
    assert!(impeccable(&env, &["switches-refresh"]).current_dir(&home).status().unwrap().success());
    // `use` is off on the page, so it goes; Loop's line stays word for word; `critique` isn't added.
    assert_eq!(
        std::fs::read_to_string(&rule).unwrap(),
        format!("{head}<!-- impeccable start -->\n{loop_line}\n<!-- impeccable end -->\n")
    );
}

#[test]
fn without_a_yes_claude_md_loses_only_its_switch_lines_where_the_hook_carries_them() {
    // Catches (review): the refresh rewriting CLAUDE.md wholesale without the person's yes once
    // Claude Code's user hook is wired, which also moved or dropped their own lines.
    let fake = Fake::start();
    let mut env = fake.env("switch-no-yes-claude");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    let home = std::path::PathBuf::from(&env["HOME"]);
    env.insert("IMPECCABLE_HOME".into(), home.join(".impeccable").display().to_string());
    let project = home.join("site");
    std::fs::create_dir_all(&project).unwrap();
    let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    wire_user_claude_hook(&home);
    let settings = std::fs::read_to_string(home.join(".claude/settings.json")).unwrap();
    let claude_md = home.join(".claude/CLAUDE.md");
    let use_line = "For design or UI work, use the impeccable skill (/impeccable).";
    let a11y = "Keep UI at WCAG 2.2 AA: contrast, visible focus, keyboard use, labelled controls.";
    std::fs::write(&claude_md, format!("# mine\n\n<!-- impeccable start -->\n{use_line}\n\nmy own note\n{a11y}\n<!-- impeccable end -->\nafter\n")).unwrap();
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":1,"team":null,"me":["use","a11y"]}"#);
    assert!(impeccable(&env, &["switches-refresh"]).current_dir(&project).status().unwrap().success());
    assert_eq!(
        std::fs::read_to_string(&claude_md).unwrap(),
        "# mine\n\n<!-- impeccable start -->\n\nmy own note\n<!-- impeccable end -->\nafter\n"
    );
    assert_eq!(std::fs::read_to_string(home.join(".claude/settings.json")).unwrap(), settings, "no yes, so no hook change");
}

#[test]
fn unchanged_switches_refresh_old_wording_without_posting() {
    let fake = Fake::start();
    let env = fake.env("switch-sync-wording");
    let home = std::path::PathBuf::from(&env["HOME"]);
    let mut child = impeccable(&env, &["login", "--no-browser"])
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    allow_agent_files(&env);
    let file = home.join(".codex/AGENTS.md");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "# mine\n").unwrap();
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":1,"team":null,"me":["loop","use"]}"#);
    let refresh = || impeccable(&env, &["switches-refresh"]).current_dir(&home).output().unwrap();
    assert!(refresh().status.success());
    let canonical = std::fs::read_to_string(&file).unwrap();
    let old = canonical.lines().map(|line| {
        if line.starts_with("Before UI work: taste.get") {
            "Impeccable Taste: before design or UI work, call the impeccable MCP's taste.get once per task (pass since: the rev it last returned, only while those rules are still in your context) and follow its rules; say \"Applied your taste: <rule>\" when one shaped a choice. When the person makes or corrects a design call, record it with taste.note and the lasting rule."
        } else if line.starts_with("Ask the person through Loop") {
            "Ask the person through Loop: needs_you.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool."
        } else { line }
    }).collect::<Vec<_>>().join("\n") + "\n";
    assert_ne!(old, canonical);
    std::fs::write(&file, old).unwrap();
    let posted = fake.hits("/cli/v1/agents/me");
    assert!(refresh().status.success());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), canonical);
    assert_eq!(fake.hits("/cli/v1/agents/me"), posted);
    // Already canonical files stay untouched on the following refresh.
    assert_eq!(String::from_utf8_lossy(&refresh().stdout), "unchanged\n");
    assert_eq!(fake.hits("/cli/v1/agents/me"), posted);
}

#[test]
fn personal_switches_reach_gemini_copilot_and_an_existing_opencode_file_and_create_no_other() {
    // Catches (REN-2056): switches reaching only Codex, and ensures opencode gets its own
    // ~/.config/opencode/AGENTS.md instead of piggybacking on ~/.claude/CLAUDE.md.
    let fake = Fake::start();
    let mut env = fake.env("switch-harnesses");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    let home = std::path::PathBuf::from(&env["HOME"]);
    // The default ~/.impeccable home: logout cleans agents' files only for the machine's own sign-in.
    env.insert("IMPECCABLE_HOME".into(), home.join(".impeccable").display().to_string());
    let project = home.join("site");
    std::fs::create_dir_all(&project).unwrap();
    let git = |args: &[&str]| assert!(Command::new("git").args(args).current_dir(&project).output().unwrap().status.success());
    git(&["init", "-q"]);
    git(&["remote", "add", "origin", "https://github.com/acme/site.git"]);
    let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    allow_agent_files(&env);
    // The fake's global skill made ~/.claude; this person has no Claude Code.
    std::fs::remove_dir_all(home.join(".claude")).unwrap();
    for d in [".gemini", ".copilot", ".config/opencode"] {
        std::fs::create_dir_all(home.join(d)).unwrap();
    }
    let (gemini, copilot, opencode) = (
        home.join(".gemini/GEMINI.md"),
        home.join(".copilot/copilot-instructions.md"),
        home.join(".config/opencode/AGENTS.md"),
    );
    let refresh = || assert!(impeccable(&env, &["switches-refresh"]).current_dir(&project).status().unwrap().success());
    let read = |f: &std::path::Path| std::fs::read_to_string(f).unwrap_or_default();
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":1,"team":null,"me":["use"]}"#);
    refresh();
    for f in [&gemini, &copilot, &opencode] {
        assert!(read(f).contains("<!-- impeccable start -->\nFor design or UI work, use the impeccable skill"), "{}: {}", f.display(), read(f));
    }
    assert!(!home.join(".claude/CLAUDE.md").exists() && !home.join(".codex").exists());
    // When the person has their own notes in opencode's AGENTS.md, they are preserved above the block.
    std::fs::write(&opencode, "Mine.\n").unwrap();
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":2,"team":null,"me":["use","critique"]}"#);
    refresh();
    assert!(read(&opencode).starts_with("Mine.\n\n<!-- impeccable start -->\n"), "{}", read(&opencode));
    // The person deletes their opencode file and a sync runs; opencode gets its own file again,
    // and nothing is sent back to the page.
    let sent = fake.hits("/cli/v1/agents/me");
    std::fs::remove_file(&opencode).unwrap();
    refresh();
    assert!(read(&opencode).contains("For design or UI work, use the impeccable skill"), "{}", read(&opencode));
    std::fs::write(&opencode, "Fresh.\n").unwrap();
    refresh();
    assert_eq!(fake.hits("/cli/v1/agents/me"), sent, "nothing sent");
    assert!(read(&opencode).starts_with("Fresh.\n\n<!-- impeccable start -->\n"), "{}", read(&opencode));
    let out = impeccable(&env, &["switches"]).output().unwrap();
    let listed = String::from_utf8_lossy(&out.stdout).replace('\\', "/");
    for name in ["Gemini CLI (~/.gemini/GEMINI.md): use, critique", "GitHub Copilot (~/.copilot/copilot-instructions.md): use, critique", "opencode (~/.config/opencode/AGENTS.md): use, critique"] {
        assert!(listed.contains(name), "{listed}");
    }
    // Logout takes Impeccable's lines out of every rule file and leaves the person's own.
    let out = impeccable(&env, &["logout"]).current_dir(&project).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).replace('\\', "/");
    assert!(out.status.success(), "{said}");
    for (f, shown) in [(&gemini, "~/.gemini/GEMINI.md"), (&copilot, "~/.copilot/copilot-instructions.md"), (&opencode, "~/.config/opencode/AGENTS.md")] {
        assert!(!read(f).contains("<!-- impeccable start -->"), "{}: {}", f.display(), read(f));
        assert!(said.contains(&format!("Took Impeccable's lines out of {shown}.")), "{said}");
    }
    assert_eq!(read(&opencode), "Fresh.\n");
    // Logging out again, signed out, still cleans: it is how a cleanup that failed gets finished.
    std::fs::write(&opencode, "Fresh.\n\n<!-- impeccable start -->\nFor design or UI work, use the impeccable skill (/impeccable).\n<!-- impeccable end -->\n").unwrap();
    let out = impeccable(&env, &["logout"]).current_dir(&project).output().unwrap();
    assert!(out.status.success());
    assert_eq!(read(&opencode), "Fresh.\n", "a second logout left Impeccable's lines");
    // A Claude Code settings.json with our session hook that no longer parses can't be cleaned: the
    // logout says which file and fails, so the person knows a hook is left. One with no hook of ours
    // that doesn't parse is the person's, and the logout says nothing about it.
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    let settings = home.join(".claude/settings.json");
    std::fs::write(&settings, "{\"hooks\": {\"SessionStart\": [{\"hooks\": [{\"command\": \"IMPECCABLE_HOOK_HARNESS=claude x hook\"}]}]},").unwrap();
    let out = impeccable(&env, &["logout"]).current_dir(&project).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).replace('\\', "/");
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(said.contains("Couldn't take Impeccable's lines out of ~/.claude/settings.json: Claude Code's settings.json isn't valid JSON"), "{said}");
    std::fs::write(&settings, "{\"model\": ").unwrap();
    let out = impeccable(&env, &["logout"]).current_dir(&project).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    std::fs::remove_dir_all(home.join(".claude")).unwrap();
    // A settings.json holding only our hook is deleted; when the folder won't allow that, the hook is
    // still installed, so the logout names the file and fails.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let claude = home.join(".claude");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::write(&settings, "{\"hooks\": {\"SessionStart\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"IMPECCABLE_HOOK_HARNESS=claude x hook\"}]}]}}").unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o555)).unwrap();
        let out = impeccable(&env, &["logout"]).current_dir(&project).output().unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        let said = String::from_utf8_lossy(&out.stderr).replace('\\', "/");
        assert_eq!(out.status.code(), Some(1), "{said}");
        assert!(said.contains("Couldn't take Impeccable's lines out of ~/.claude/settings.json"), "{said}");
        assert!(read(&settings).contains("IMPECCABLE_HOOK_HARNESS=claude"));
        std::fs::remove_dir_all(&claude).unwrap();
    }
    // With no Codex CLI on this machine, Codex's hook still leaves hooks.json, and the person's own
    // hook beside it stays.
    let hooks = home.join(".codex/hooks.json");
    std::fs::create_dir_all(home.join(".codex")).unwrap();
    std::fs::write(&hooks, serde_json::json!({"hooks": {"SessionStart": [
        {"hooks": [{"type": "command", "command": "IMPECCABLE_HOOK_HARNESS=codex x hook"}]},
        {"hooks": [{"type": "command", "command": "my-own-hook"}]},
    ]}}).to_string()).unwrap();
    let out = impeccable(&env, &["logout"]).current_dir(&project).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let left = read(&hooks);
    assert!(!left.contains("IMPECCABLE_HOOK_HARNESS=codex") && left.contains("my-own-hook"), "{left}");
    std::fs::remove_dir_all(home.join(".codex")).unwrap();
    // A sign-out that fails still cleans the agents' files, and exits 1 for the failed sign-out.
    std::fs::write(&opencode, "Fresh.\n\n<!-- impeccable start -->\nFor design or UI work, use the impeccable skill (/impeccable).\n<!-- impeccable end -->\n").unwrap();
    let mut broken = env.clone();
    broken.insert("IMPECCABLE_ACCOUNT_URL".into(), "not-a-url".into());
    let out = impeccable(&broken, &["logout"]).current_dir(&project).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).replace('\\', "/");
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(said.contains("Sign-out failed"), "{said}");
    assert_eq!(read(&opencode), "Fresh.\n", "a failed sign-out left Impeccable's lines: {said}");
    // While another service's sign-in stands in this home (production, as staging signs out), the
    // lines are the same for both, so a logout leaves them.
    let other = impeccable_account::config::Account { issuer: "https://api.impeccable-staging.style".into(), home: home.join(".impeccable") };
    impeccable_account::store::private_dir(&other.dir()).unwrap();
    impeccable_account::store::write_private(&other.dir().join("state.json"), serde_json::json!({"schema": 1, "issuer": other.issuer, "signed_in": true}).to_string().as_bytes()).unwrap();
    let kept = "Fresh.\n\n<!-- impeccable start -->\nFor design or UI work, use the impeccable skill (/impeccable).\n<!-- impeccable end -->\n";
    std::fs::write(&opencode, kept).unwrap();
    let out = impeccable(&env, &["logout"]).current_dir(&project).output().unwrap();
    assert!(out.status.success());
    assert_eq!(read(&opencode), kept, "a logout stripped the lines another sign-in still uses");
}

#[test]
fn an_agent_installed_after_the_first_sync_gets_the_saved_set_and_sends_nothing() {
    // Catches (review): a newly installed agent's rule file, with no block yet, read as
    // "every switch off" and sent to the page, wiping the person's switches everywhere.
    let fake = Fake::start();
    let mut env = fake.env("switch-new-agent");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    let home = std::path::PathBuf::from(&env["HOME"]);
    let project = home.join("site");
    std::fs::create_dir_all(&project).unwrap();
    let git = |args: &[&str]| assert!(Command::new("git").args(args).current_dir(&project).output().unwrap().status.success());
    git(&["init", "-q"]);
    git(&["remote", "add", "origin", "https://github.com/acme/site.git"]);
    let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    allow_agent_files(&env);
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::create_dir_all(home.join(".codex")).unwrap();
    let refresh = || assert!(impeccable(&env, &["switches-refresh"]).current_dir(&project).status().unwrap().success());
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":1,"team":null,"me":["use"]}"#);
    fake.route("POST", "/cli/v1/agents/me", 200, vec![], r#"{"outcome":"set","rev":2,"team":null,"me":[]}"#);
    refresh();
    // Gemini arrives later, with a GEMINI.md of the person's own and no block.
    std::fs::create_dir_all(home.join(".gemini")).unwrap();
    std::fs::write(home.join(".gemini/GEMINI.md"), "Mine.\n").unwrap();
    refresh();
    assert_eq!(fake.hits("/cli/v1/agents/me"), 0, "nothing sent");
    assert!(!home.join(".claude/CLAUDE.md").exists(), "Claude Code stays hook-only");
    let codex = std::fs::read_to_string(home.join(".codex/AGENTS.md")).unwrap();
    let gemini = std::fs::read_to_string(home.join(".gemini/GEMINI.md")).unwrap();
    assert!(codex.contains("use the impeccable skill"), "{codex}");
    assert!(gemini.starts_with("Mine.\n\n<!-- impeccable start -->\nFor design or UI work, use the impeccable skill"), "{gemini}");
    // Removing a synced block is restored from the page without a POST.
    for f in [home.join(".codex/AGENTS.md"), home.join(".gemini/GEMINI.md")] {
        let t = std::fs::read_to_string(&f).unwrap();
        let a = t.find("<!-- impeccable start -->").unwrap();
        let e = t.find("<!-- impeccable end -->").unwrap() + "<!-- impeccable end -->".len();
        std::fs::write(&f, format!("{}{}", t[..a].trim_end_matches('\n'), &t[e..])).unwrap();
    }
    refresh();
    assert_eq!(fake.hits("/cli/v1/agents/me"), 0, "file edits never go back");
    assert!(std::fs::read_to_string(home.join(".codex/AGENTS.md")).unwrap().contains("use the impeccable skill"));
    // Gemini removed, a sync without it, then installed again fresh: it gets the saved
    // set and nothing is sent.
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":3,"team":null,"me":["use"]}"#);
    refresh();
    std::fs::remove_dir_all(home.join(".gemini")).unwrap();
    refresh();
    std::fs::create_dir_all(home.join(".gemini")).unwrap();
    refresh();
    assert_eq!(fake.hits("/cli/v1/agents/me"), 0, "nothing sent");
    assert!(std::fs::read_to_string(home.join(".gemini/GEMINI.md")).unwrap().contains("use the impeccable skill"));
    // Refreshes under another Claude profile wire its hook without creating CLAUDE.md or posting.
    let mut other = env.clone();
    let profile_b = home.join("claude-b");
    std::fs::create_dir_all(&profile_b).unwrap();
    other.insert("CLAUDE_CONFIG_DIR".into(), profile_b.to_string_lossy().into_owned());
    assert!(impeccable(&other, &["switches-refresh"]).current_dir(&project).status().unwrap().success());
    assert!(std::fs::read_to_string(profile_b.join("settings.json")).unwrap().contains("IMPECCABLE_HOOK_HARNESS=claude"));
    assert!(!profile_b.join("CLAUDE.md").exists());
    assert_eq!(fake.hits("/cli/v1/agents/me"), 0, "profile refresh never posts");
}

#[test]
fn cursor_gets_personal_switches_in_an_untracked_rule_git_ignores_and_never_in_a_tracked_one() {
    // Catches (REN-2056): Cursor, which has no user-level rules file, never getting the
    // person's switches; or the fallback showing up in `git status`, or overwriting a
    // rule the team committed.
    let fake = Fake::start();
    let mut env = fake.env("switch-cursor");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    let home = std::path::PathBuf::from(&env["HOME"]);
    let project = home.join("site");
    std::fs::create_dir_all(&project).unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git").args(args).current_dir(&project).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    git(&["init", "-q"]);
    git(&["remote", "add", "origin", "https://github.com/acme/site.git"]);
    let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    allow_agent_files(&env);
    // A pattern git reads as bytes, not UTF-8: it must survive the sync's own line.
    let exclude = project.join(".git/info/exclude");
    std::fs::create_dir_all(exclude.parent().unwrap()).unwrap();
    std::fs::write(&exclude, b"caf\xe9\n").unwrap();
    std::fs::create_dir_all(home.join(".cursor")).unwrap();
    let rule = project.join(".cursor/rules/impeccable.mdc");
    let refresh = || assert!(impeccable(&env, &["switches-refresh"]).current_dir(&project).status().unwrap().success());
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":1,"team":null,"me":["use"]}"#);
    refresh();
    let t = std::fs::read_to_string(&rule).unwrap();
    assert!(t.starts_with("---\ndescription: Impeccable, your personal switches (kept out of git)\nalwaysApply: true\n---\n"), "{t}");
    assert!(t.contains("<!-- impeccable start -->\nFor design or UI work, use the impeccable skill"), "{t}");
    assert_eq!(git(&["status", "--porcelain"]), "", "git leaves it alone");
    let kept = std::fs::read(&exclude).unwrap();
    assert!(kept.starts_with(b"caf\xe9\n") && kept.ends_with(b"/.cursor/rules/impeccable.mdc\n"), "{kept:?}");
    let out = impeccable(&env, &["switches"]).current_dir(&project).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).replace('\\', "/").contains("Grok Build (this repository's .cursor/rules/impeccable.mdc): use"), "{}", String::from_utf8_lossy(&out.stdout));
    // An edit in the repository's copy is never sent: the page's set wins there.
    let sent = fake.hits("/cli/v1/agents/me");
    std::fs::write(&rule, t.replace("<!-- impeccable end -->", "Before a pull request that changes UI, run /impeccable critique on those pages and fix what it raises.\n<!-- impeccable end -->")).unwrap();
    refresh();
    assert_eq!(fake.hits("/cli/v1/agents/me"), sent);
    assert!(!std::fs::read_to_string(&rule).unwrap().contains("run /impeccable critique"));
    // All off: the rule goes.
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":2,"team":null,"me":[]}"#);
    refresh();
    assert!(!rule.exists());
    // A rule of that name that isn't ours, or a repository whose .gitignore would let it
    // be committed, is left alone.
    std::fs::create_dir_all(rule.parent().unwrap()).unwrap();
    std::fs::write(&rule, "---\nalwaysApply: false\n---\nMine.\n").unwrap();
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":4,"team":null,"me":["use"]}"#);
    refresh();
    assert_eq!(std::fs::read_to_string(&rule).unwrap(), "---\nalwaysApply: false\n---\nMine.\n");
    // ...and that refusal holds nothing else back: Codex's AGENTS.md still follows the page.
    std::fs::create_dir_all(home.join(".codex")).unwrap();
    refresh();
    let codex = home.join(".codex/AGENTS.md");
    let c = std::fs::read_to_string(&codex).unwrap();
    std::fs::write(&codex, c.replace("<!-- impeccable end -->", "Before a pull request that changes UI, run /impeccable critique on those pages and fix what it raises.\n<!-- impeccable end -->")).unwrap();
    let before = fake.hits("/cli/v1/agents/me");
    refresh();
    assert_eq!(fake.hits("/cli/v1/agents/me"), before, "file edits never go back");
    assert_eq!(std::fs::read_to_string(&codex).unwrap(), c);
    std::fs::remove_dir_all(home.join(".codex")).unwrap();
    std::fs::remove_file(&rule).unwrap();
    std::fs::write(project.join(".gitignore"), "!*.mdc\n").unwrap();
    refresh();
    assert!(!rule.exists(), "not written where git wouldn't ignore it");
    std::fs::remove_file(project.join(".gitignore")).unwrap();
    // A rule the team committed is theirs: never written.
    std::fs::create_dir_all(rule.parent().unwrap()).unwrap();
    std::fs::write(&rule, "Team rule.\n").unwrap();
    git(&["add", "-f", ".cursor/rules/impeccable.mdc"]);
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":3,"team":null,"me":["use"]}"#);
    refresh();
    assert_eq!(std::fs::read_to_string(&rule).unwrap(), "Team rule.\n");
    // A symlinked rules folder may lead into the team's: never written through.
    #[cfg(unix)]
    {
        git(&["rm", "-q", "--cached", ".cursor/rules/impeccable.mdc"]);
        std::fs::remove_dir_all(project.join(".cursor/rules")).unwrap();
        let shared = home.join("shared-rules");
        std::fs::create_dir_all(&shared).unwrap();
        std::os::unix::fs::symlink(&shared, project.join(".cursor/rules")).unwrap();
        refresh();
        assert!(!shared.join("impeccable.mdc").exists());
    }
}

#[test]
fn a_build_from_source_reads_a_keychain_sign_in_as_signed_out() {
    // Catches (REN-2638): a source build under a real home read the keychain
    // sign-in (directly, or in a refresh a scan started) and macOS prompted.
    let fake = Fake::start();
    let mut env = fake.env("keychain-unread");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    let home = std::path::PathBuf::from(&env["IMPECCABLE_HOME"]);
    let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    // The count below sees a used sign-in: whoami reads the plan with it.
    let signed_before = fake.signed_requests();
    assert!(impeccable(&env, &["whoami"]).status().unwrap().success());
    assert!(fake.signed_requests() > signed_before);
    // The same sign-in, as the release CLI keeps it: in the keychain.
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    let state_path = account.dir().join("state.json");
    let mut state: serde_json::Value = serde_json::from_slice(&std::fs::read(&state_path).unwrap()).unwrap();
    state["backend"] = "keychain".into();
    std::fs::write(&state_path, serde_json::to_vec(&state).unwrap()).unwrap();
    env.remove("IMPECCABLE_CREDENTIAL_STORE");
    // Whatever the sign-in started in the background finishes with the old state first.
    let mut signed_before = fake.signed_requests();
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let now = fake.signed_requests();
        if now == signed_before {
            break;
        }
        signed_before = now;
    }

    // A verb that isn't about the account, and context; both start background workers.
    let project = home.join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("index.html"), "<!doctype html><title>t</title><p>hi</p>").unwrap();
    // Then every worker they can start, run here to the end rather than detached:
    // the Pro refresh a scan starts, taste, switches, the setup report and the sign-in offer.
    for args in [
        &["detect", "index.html", "--json"][..],
        &["context"][..],
        &["pro-refresh"][..],
        &["taste-refresh"][..],
        &["switches-refresh"][..],
        &["setup-report"][..],
        &["sign-in-offer-refresh"][..],
        &["plan-refresh"][..],
    ] {
        let out = impeccable(&env, args).current_dir(&project).output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!err.to_lowercase().contains("keychain"), "{args:?}: {err}");
        if args[0] == "detect" || args[0] == "context" {
            assert!(out.status.success(), "{args:?}: {err}");
        }
    }

    let out = impeccable(&env, &["whoami"]).output().unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.starts_with("Not signed in. This impeccable was built from source"), "{err}");
    let out = impeccable(&env, &["whoami", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["signed_in"].as_bool(), Some(false));
    // Nothing used the sign-in: no request carried its tokens.
    assert_eq!(fake.signed_requests(), signed_before);
}

#[test]
fn context_names_no_account_and_never_asks_the_service() {
    // Catches (REN-3034): the skill sending a Free person to sign in because context named the
    // account, or a skill run reaching the account service at all.
    let fake = Fake::start();
    let mut env = fake.env("cli-context-no-account");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    let project = std::path::PathBuf::from(&env["IMPECCABLE_HOME"]).join("project");
    std::fs::create_dir_all(&project).unwrap();
    for _ in 0..2 {
        let out = impeccable(&env, &["context"]).current_dir(&project).output().unwrap();
        assert!(out.status.success());
        assert!(!String::from_utf8_lossy(&out.stdout).contains("ACCOUNT:"));
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(fake.hits("/.well-known/oauth-authorization-server"), 0);
}

#[test]
fn context_names_a_paid_plan_from_files_alone_and_only_while_sign_in_is_offered() {
    // Catches (REN-3035): skill text keyed on `PLAN:` reaching a Free or signed-out person, anyone
    // before launch, or a boot that waits on the account service to print it.
    let fake = Fake::start();
    let mut env = fake.env("cli-context-plan");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    let project = std::path::PathBuf::from(&env["IMPECCABLE_HOME"]).join("project");
    std::fs::create_dir_all(&project).unwrap();
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    let dir = account.dir();
    impeccable_account::store::private_dir(&dir).unwrap();
    let offer = |line: &str| std::fs::write(dir.join("sign-in-open"), line).unwrap();
    let plan_lines = || {
        let out = impeccable(&env, &["context"]).current_dir(&project).output().unwrap();
        assert!(out.status.success());
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(!text.contains("ACCOUNT:"), "{text}");
        text.lines().filter(|l| l.contains("PLAN:")).collect::<Vec<_>>().join("|")
    };
    let says = |body: serde_json::Value| {
        fake.route("GET", "/cli/v1/entitlement", 200, vec![("content-type", "application/json".to_string())], body.to_string());
        assert!(impeccable(&env, &["whoami"]).status().unwrap().success());
    };
    // Catches: a terminal agent never finding `journeys` on a machine whose plan has it, or help and a
    // near miss naming it to anyone else. Both follow `PLAN:` from the same files.
    let shows_journeys = || {
        let help = impeccable(&env, &["--help"]).output().unwrap();
        let listed = String::from_utf8_lossy(&help.stdout).contains("\n  journeys ");
        let miss = impeccable(&env, &["journey"]).current_dir(&project).output().unwrap();
        let suggested = String::from_utf8_lossy(&miss.stderr).contains("`impeccable journeys`");
        assert_eq!(miss.status.code(), Some(if suggested { 2 } else { 1 }));
        assert_eq!(listed, suggested);
        listed
    };

    // Signed out: no line, even with a Pro copy on file and sign-in open.
    offer("1 99999999999\n");
    std::fs::write(dir.join("plan"), "pro 99999999999\n").unwrap();
    assert_eq!(plan_lines(), "");
    assert!(!shows_journeys());

    // Signed in on Pro: the sign-in's own reads keep the plan and that sign-in is open, so help names the
    // plan's commands at once on a machine that had heard neither, and context prints the plan.
    std::fs::remove_file(dir.join("sign-in-open")).unwrap();
    let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    assert!(shows_journeys());
    assert_eq!(plan_lines(), "PLAN: pro");

    // From files alone: two more boots, help and near misses ask the service for neither the plan nor the offer.
    let asked = |path: &str| fake.hits(path);
    let (plan_reads, offer_reads) = (asked("/cli/v1/entitlement"), asked("/.well-known/oauth-authorization-server"));
    for _ in 0..2 {
        assert_eq!(plan_lines(), "PLAN: pro");
        assert!(shows_journeys());
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(asked("/cli/v1/entitlement"), plan_reads);
    assert_eq!(asked("/.well-known/oauth-authorization-server"), offer_reads);

    // Team, as the service names it; Enterprise reads as Team.
    says(serde_json::json!({ "pro": true, "reason": "plan", "plan": "team" }));
    assert_eq!(plan_lines(), "PLAN: team");
    says(serde_json::json!({ "pro": true, "reason": "plan", "plan": "enterprise" }));
    assert_eq!(plan_lines(), "PLAN: team");

    // A downgrade to Free: the next read overwrites the copy and the line stops.
    says(serde_json::json!({ "pro": false, "reason": "not_entitled", "plan": "free" }));
    assert!(std::fs::read_to_string(dir.join("plan")).unwrap().starts_with("free "));
    assert_eq!(plan_lines(), "");
    assert!(!shows_journeys());

    // Sign-in closed (before launch): nothing, even with a Pro copy. Closed on file, then
    // closed at the service with a lapsed answer here, twice so the background read has landed.
    says(serde_json::json!({ "pro": true, "reason": "plan", "plan": "pro" }));
    assert_eq!(plan_lines(), "PLAN: pro");
    offer("0 99999999999\n");
    assert_eq!(plan_lines(), "");
    assert!(!shows_journeys());
    fake.knobs.lock().unwrap().sign_in_closed = true;
    offer("1 0\n");
    assert_eq!(plan_lines(), "");
    fake.wait_for_hits("/.well-known/oauth-authorization-server", offer_reads + 1);
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(plan_lines(), "");
    let mut never = env.clone();
    never.insert("IMPECCABLE_NO_SIGN_IN_OFFER".into(), "1".into());
    offer("1 99999999999\n");
    let out = impeccable(&never, &["context"]).current_dir(&project).output().unwrap();
    assert!(!String::from_utf8_lossy(&out.stdout).contains("PLAN:"));
    // A value from outside the binary is not a plan.
    let mut planted = never.clone();
    planted.insert("IMPECCABLE_CONTEXT_PLAN".into(), "pro".into());
    let out = impeccable(&planted, &["context"]).current_dir(&project).output().unwrap();
    assert!(!String::from_utf8_lossy(&out.stdout).contains("PLAN:"));
    fake.knobs.lock().unwrap().sign_in_closed = false;

    // A lapsed copy prints nothing on that boot, which reads it again in the background.
    std::fs::write(dir.join("plan"), "team 1\n").unwrap();
    assert_eq!(plan_lines(), "");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !std::fs::read_to_string(dir.join("plan")).is_ok_and(|s| s.starts_with("pro ")) {
        assert!(std::time::Instant::now() < until, "the background read never kept the plan");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(plan_lines(), "PLAN: pro");

    let help_lists = || String::from_utf8_lossy(&impeccable(&env, &["--help"]).output().unwrap().stdout).contains("\n  journeys ");
    // The read the lapsed copy above started claimed this minute; let help claim its own.
    for e in std::fs::read_dir(&dir).unwrap().flatten() {
        if e.file_name().to_string_lossy().starts_with("plan.started-") {
            std::fs::remove_file(e.path()).unwrap();
        }
    }
    // A lapsed Free copy shows nothing and starts no read.
    std::fs::write(dir.join("plan"), "free 1\n").unwrap();
    offer("1 1\n");
    let reads = fake.hits("/cli/v1/entitlement");
    assert!(!help_lists());
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(fake.hits("/cli/v1/entitlement"), reads);
    // A machine signed in days ago: help shows the commands from the last copy without asking the
    // service (which now says Free), and starts the read that drops them from the next run on.
    fake.route("GET", "/cli/v1/entitlement", 200, vec![("content-type", "application/json".to_string())], serde_json::json!({ "pro": false, "reason": "not_entitled", "plan": "free" }).to_string());
    std::fs::write(dir.join("plan"), "team 1\n").unwrap();
    assert!(help_lists());
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !std::fs::read_to_string(dir.join("plan")).is_ok_and(|s| s.starts_with("free ")) {
        assert!(std::time::Instant::now() < until, "help never started the background read");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(!help_lists());

    // Signed out again: the copy is gone, and so is the line.
    assert!(impeccable(&env, &["logout"]).status().unwrap().success());
    assert!(!dir.join("plan").exists());
    assert_eq!(plan_lines(), "");
}

#[test]
fn status_exits_4_signed_out_and_json_is_always_one_object() {
    // Catches: a script reading signed-out `status` as success, or `status --json` leaving stdout empty when there is
    // no answer to print (signed out, a bad option, a service that can't be reached, has no such read, or answers in
    // another shape).
    let fake = Fake::start();
    let env = fake.env("status-codes");
    let run = |args: &[&str]| {
        let out = impeccable(&env, args).output().unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stdout).to_string(), String::from_utf8_lossy(&out.stderr).to_string())
    };
    let json = |args: &[&str]| {
        let (code, out, _) = run(args);
        let v: serde_json::Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("stdout is not one JSON object: {out:?}"));
        (code, v)
    };
    let (code, out, err) = run(&["status"]);
    assert_eq!((code, out.as_str(), err.lines().count()), (Some(4), "", 1));
    assert_eq!(json(&["status", "--json"]), (Some(4), serde_json::json!({ "signedIn": false })));
    assert_eq!(json(&["status", "--json", "--nope"]), (Some(1), serde_json::json!({ "error": "bad-usage" })));

    // Signed in: no such read yet (404), then an answer in another shape, then no answer at all.
    login_output(&env, std::path::Path::new(&env["HOME"]));
    let failed = || {
        let (code, v) = json(&["status", "--json"]);
        assert_eq!(code, Some(1), "{v}");
        // The same line text mode prints.
        assert_eq!(v["error"].as_str().map(|e| format!("{e}\n")), Some(run(&["status"]).2), "{v}");
    };
    failed();
    fake.route("GET", "/cli/v1/setup", 200, vec![("content-type", "application/json".into())], r#"{"version":2}"#);
    failed();
    fake.route("GET", "/cli/v1/setup", 500, vec![], "");
    failed();
    // A sign-in the service still refuses after a refresh is signed out.
    fake.route("GET", "/cli/v1/setup", 401, vec![], "");
    assert_eq!(json(&["status", "--json"]), (Some(4), serde_json::json!({ "signedIn": false })));
}

#[test]
fn a_signed_out_boot_with_usage_data_off_never_asks_the_service() {
    // Catches: a daily request to the account service from a machine that turned telemetry off.
    let fake = Fake::start();
    let mut env = fake.env("cli-sign-in-dnt");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    env.insert("DO_NOT_TRACK".into(), "1".into());
    let project = std::path::PathBuf::from(&env["IMPECCABLE_HOME"]).join("project");
    std::fs::create_dir_all(&project).unwrap();
    for _ in 0..2 {
        let out = impeccable(&env, &["context"]).current_dir(&project).output().unwrap();
        assert!(!String::from_utf8_lossy(&out.stdout).contains("ACCOUNT:"));
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(fake.hits("/.well-known/oauth-authorization-server"), 0);
}

#[test]
fn agent_lines_tell_a_repositorys_how_we_build_and_fall_back_to_the_persons_own() {
    // Catches (REN-2877, 4.14) a team repository's How we build never reaching its agents: the set
    // chosen for the repository wins when the service says it's set, the person's own otherwise,
    // and the repository is named only by its key.
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.taste = true;
        k.taste_beta = false;
    }
    let mut env = fake.env("agent-lines");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    env.insert("IMPECCABLE_TEST_GIT_DEADLINE_MS".into(), "20000".into());
    let home = std::path::PathBuf::from(&env["HOME"]);
    let project = home.join("site");
    std::fs::create_dir_all(&project).unwrap();
    let git = |args: &[&str]| assert!(Command::new("git").args(args).current_dir(&project).output().unwrap().status.success());
    git(&["init", "-q"]);
    git(&["remote", "add", "origin", "https://github.com/acme/site.git"]);
    let lines = || {
        let out = impeccable(&env, &["agent-lines"]).current_dir(&project).output().unwrap();
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    // The session hook prints only where it is Claude Code's one source: the user-level hook in place.
    wire_user_claude_hook(&home);
    let hook = |disabled: bool| {
        use std::io::Write;
        let mut cmd = impeccable(&env, &["hook"]);
        cmd.current_dir(&home).env("IMPECCABLE_HOOK_HARNESS", "claude");
        if disabled { cmd.env("IMPECCABLE_HOOK_DISABLED", "1"); }
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let event = serde_json::json!({"hook_event_name":"SessionStart", "cwd":project, "session_id":"guidance"});
        child.stdin.take().unwrap().write_all(event.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        // The hook's own notes (such as Pro rules not ready) may go to stderr; the lines go to stdout only.
        assert!(!String::from_utf8_lossy(&out.stderr).contains("/impeccable critique"), "{:?}", out.stderr);
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(hook(false), "");
    // Signed out: nothing to tell, and no error.
    assert_eq!(lines(), "");
    let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());

    let body = |team_set: bool| format!(r#"{{"rev":7,"team":["use","critique"],"me":["critique"],"teamSet":{team_set},"meSet":true}}"#);
    fake.route("GET", "/cli/v1/agents", 200, vec![], body(true));
    assert_eq!(
        lines(),
        "For design or UI work, use the impeccable skill (/impeccable).\nBefore a pull request that changes UI, run /impeccable critique on those pages and fix what it raises.\n"
    );
    assert!(hook(false).contains("run /impeccable critique"));
    assert_eq!(hook(true), "");
    let reads = fake.record.lock().unwrap().agents_reads.clone();
    let key = reads.last().unwrap().strip_prefix("repo=").unwrap_or_default().to_string();
    assert!(key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()), "{reads:?}");

    fake.route("GET", "/cli/v1/agents", 200, vec![], body(false));
    assert!(lines().starts_with("Before a pull request that changes UI"));
    assert!(hook(false).starts_with("Before a pull request that changes UI"));
    let out = impeccable(&env, &["agent-lines", "--json"]).current_dir(&project).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!((v["from"].as_str(), v["ids"].clone()), (Some("me"), serde_json::json!(["critique"])));
    // Offline with a fresh cache uses the last successful read for this repository.
    fake.route("GET", "/cli/v1/agents", 503, vec![], "{}");
    assert!(hook(false).starts_with("Before a pull request that changes UI"));
    let cache_files: Vec<_> = std::fs::read_dir(impeccable_account::config::Account::from_env(&env).unwrap().dir()).unwrap()
        .map(|e| e.unwrap().path()).filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("agent-lines-")).collect();
    assert!(!cache_files.is_empty());
    for path in &cache_files {
        #[cfg(unix)] {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        v["fetchedAt"] = serde_json::json!(1);
        std::fs::write(path, v.to_string()).unwrap();
    }
    assert_eq!(hook(false), "", "expired cache is silent");
    for path in &cache_files { std::fs::remove_file(path).unwrap(); }
    assert_eq!(hook(false), "", "offline without cache is silent");
    // A stalled GET cannot delay session startup indefinitely.
    let gate = fake.hold("/cli/v1/agents");
    let started = std::time::Instant::now();
    assert_eq!(hook(false), "");
    assert!(started.elapsed() < std::time::Duration::from_millis(2200));
    gate.open();

}

/// Claude Code's user-level Impeccable hook, as `hooks on` at user scope writes it: guarded on the
/// user skill's launcher, which is there. With it, the hook is Claude Code's one source of How we
/// build lines and CLAUDE.md holds no block.
#[test]
fn context_fills_how_we_build_in_the_background_for_a_signed_in_boot_only() {
    // Catches (REN-3182 review): HOW_WE_BUILD lines reaching only harnesses whose session hook
    // fills the cache, or a signed-out boot asking the service or keeping anything.
    let fake = Fake::start();
    let mut env = fake.env("hwb-boot");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    let home = std::path::PathBuf::from(&env["HOME"]);
    // No git repository: the person's own copy.
    let project = home.join("notes");
    std::fs::create_dir_all(&project).unwrap();
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":1,"team":[],"me":["skiplayouts","a11y"],"teamSet":false,"meSet":true}"#);
    let context = || {
        let out = impeccable(&env, &["context"]).current_dir(&project).output().unwrap();
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let account_dir = || std::fs::read_dir(std::path::Path::new(&env["IMPECCABLE_HOME"]).join("account")).ok()
        .and_then(|mut d| d.next()).map(|e| e.unwrap().path());
    // Signed out: no line, no read, nothing kept.
    assert!(!context().contains("HOW_WE_BUILD"));
    std::thread::sleep(std::time::Duration::from_millis(800));
    assert!(fake.record.lock().unwrap().agents_reads.is_empty());
    assert!(account_dir().is_none_or(|d| !d.join("agent-lines-personal.json").exists()));

    let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    let cache = account_dir().unwrap().join("agent-lines-personal.json");
    assert!(!cache.exists());
    // Signed in with no copy: this boot starts the read. Its worker may land before this same boot
    // reads the cache, so either outcome is fine here; a later boot must print the line.
    let _ = context();
    // A worker that lost the sign-in to the boot's other workers on a loaded machine is started
    // again by the next boot, as a person's next session would; give each boot a few seconds.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(40);
    let mut next_boot = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while !cache.exists() {
        assert!(std::time::Instant::now() < until, "the background read never kept the choices");
        if std::time::Instant::now() > next_boot {
            let _ = context();
            next_boot = std::time::Instant::now() + std::time::Duration::from_secs(8);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let reads = fake.record.lock().unwrap().agents_reads.clone();
    assert!(reads.iter().all(|r| !r.starts_with("repo=")), "{reads:?}");
    let text = context();
    assert_eq!(text.lines().filter(|l| l.starts_with("HOW_WE_BUILD:")).collect::<Vec<_>>(), vec!["HOW_WE_BUILD: skip-layouts"], "{text}");
    // A switch that only matters while Impeccable runs reaches the agent here, not through its files.
    assert!(text.contains(&format!(
        "{}\n- Keep UI at WCAG 2.2 AA: contrast, visible focus, keyboard use, labelled controls.",
        impeccable_context::context_cli::HOW_WE_BUILD_RULES
    )), "{text}");
}

fn wire_user_claude_hook(home: &std::path::Path) {
    let launcher = home.join(".claude/skills/impeccable/scripts/impeccable");
    std::fs::create_dir_all(launcher.parent().unwrap()).unwrap();
    std::fs::write(&launcher, "").unwrap();
    let q = format!("'{}'", launcher.display());
    let manifest = impeccable_context::hook_wiring::claude_manifest_for_command(&format!("[ ! -f {q} ] || {q} hook"));
    std::fs::write(home.join(".claude/settings.json"), manifest.to_string()).unwrap();
}

#[test]
fn session_start_reads_cached_team_lines_from_the_events_working_copy() {
    use std::io::Write;
    let root = fake::temp_home("hook-cached-guidance");
    let project = root.join("project");
    std::fs::create_dir_all(&project).unwrap();
    for args in [vec!["init", "-q"], vec!["remote", "add", "origin", "https://github.com/acme/site.git"]] {
        assert!(Command::new("git").args(args).current_dir(&project).status().unwrap().success());
    }
    let env = std::collections::HashMap::from([
        ("HOME".into(), root.to_string_lossy().into_owned()),
        // Where Windows finds the user-level hook.
        ("USERPROFILE".into(), root.to_string_lossy().into_owned()),
        ("IMPECCABLE_HOME".into(), root.join("data").to_string_lossy().into_owned()),
        ("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into()),
        ("IMPECCABLE_HOOK_HARNESS".into(), "claude".into()),
        // A loaded runner can take seconds to answer git, which names the repository (REN-2117).
        ("IMPECCABLE_TEST_GIT_DEADLINE_MS".into(), "20000".into()),
    ]);
    wire_user_claude_hook(&root);
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    impeccable_account::store::private_dir(&account.dir()).unwrap();
    let key = impeccable_account::repo::repo_key(&project.to_string_lossy(), &env).unwrap().0;
    let entry = serde_json::json!({
        "issuer":account.issuer,"fetchedAt":impeccable_account::session::now(),
        "remote":{"rev":7,"team":["critique","a11y","untrusted service text"],"me":["taste"],"teamSet":true}
    });
    impeccable_account::store::write_private(&account.dir().join(format!("agent-lines-{key}.json")), entry.to_string().as_bytes()).unwrap();
    let mut child = impeccable(&env, &["hook"]).current_dir(&root)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(serde_json::json!({
        "hook_event_name":"SessionStart","session_id":"cached","cwd":project
    }).to_string().as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
    // The session carries the session-wide switch; a11y is `context`'s to print.
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "Before a pull request that changes UI, run /impeccable critique on those pages and fix what it raises.\n");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn login_installs_the_skill_first_when_it_is_missing_then_only_signs_in() {
    // Catches: login asking a new person to run install first, or reinstalling on every sign-in.
    let fake = Fake::start();
    let mut env = fake.env("login-installs");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    let home = std::path::PathBuf::from(&env["HOME"]);
    std::fs::remove_dir_all(home.join(".claude")).unwrap();
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    let project = home.join("project");
    std::fs::create_dir_all(project.join(".git")).unwrap();
    // Agent CLIs that only note being called: login gives agents Impeccable's tools only for
    // the real service (never a rehearsal one like this fake), and none while sign-in is closed.
    let calls = home.join("agent-calls");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let tools = home.join("tools");
        std::fs::create_dir_all(&tools).unwrap();
        for name in ["claude", "codex"] {
            std::fs::write(tools.join(name), format!("#!/bin/sh\necho \"$0 $*\" >> '{}'\nexit 0\n", calls.display())).unwrap();
            std::fs::set_permissions(tools.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        env.insert("PATH".into(), format!("{}:/usr/bin:/bin", tools.display()));
    }
    // A local bundle with a staged engine binary keeps the install off the network.
    // Include Codex skill + hook manifest too so we verify `login` installs globally into `~/`,
    // never writes project `.codex/hooks.json`, and waits for a yes before user-level ones.
    std::fs::create_dir_all(home.join(".codex")).unwrap();
    let bundle = home.join("bundle/.claude/skills/impeccable");
    let bin = bundle.join(format!("scripts/bin/{}-{}", std::env::consts::OS, match std::env::consts::ARCH { "aarch64" => "arm64", "x86_64" => "x64", a => a }));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bundle.join("SKILL.md"), "---\nname: impeccable\nversion: 9.9.9\n---\n").unwrap();
    std::fs::write(bin.join("impeccable"), "#!/bin/sh\nexit 0\n").unwrap();
    let codex_bundle = home.join("bundle/.agents/skills/impeccable");
    let codex_bin = codex_bundle.join(format!("scripts/bin/{}-{}", std::env::consts::OS, match std::env::consts::ARCH { "aarch64" => "arm64", "x86_64" => "x64", a => a }));
    std::fs::create_dir_all(&codex_bin).unwrap();
    std::fs::write(codex_bundle.join("SKILL.md"), "---\nname: impeccable\nversion: 9.9.9\n---\n").unwrap();
    std::fs::write(codex_bin.join("impeccable"), "#!/bin/sh\nexit 0\n").unwrap();
    let codex_hook_src = home.join("bundle/.codex/hooks.json");
    std::fs::create_dir_all(codex_hook_src.parent().unwrap()).unwrap();
    std::fs::write(
        &codex_hook_src,
        r#"{"hooks":{"PostToolUse":[{"matcher":"Write|Edit","hooks":[{"type":"command","command":".agents/skills/impeccable/scripts/impeccable hook"}]}]}}"#,
    )
    .unwrap();
    env.insert("IMPECCABLE_BUNDLE_PATH".into(), home.join("bundle").to_string_lossy().into_owned());

    let (out, err) = login_output(&env, &project);
    let installed = home.join(".claude/skills/impeccable/SKILL.md");
    assert!(installed.exists(), "{out}\n{err}");
    assert!(!project.join(".claude/skills").exists(), "login must install user-level, not into the repo");
    // Login's own install answers for the skill alone: with no terminal, nothing goes into the
    // agents' user settings, neither the design hook nor the session hook.
    assert!(!home.join(".codex/hooks.json").exists(), "{out}\n{err}");
    assert!(format!("{out}{err}").contains("Skipped the design hook"), "{out}\n{err}");
    assert!(!project.join(".codex/hooks.json").exists(), "login must not write untrusted project .codex/hooks.json");
    let (out, err) = login_output(&env, &project);
    assert!(!format!("{out}{err}").contains("Installed impeccable"), "{out}\n{err}");

    // A mistyped option is refused before anything is installed.
    let typo = home.join("typo");
    std::fs::create_dir_all(typo.join(".git")).unwrap();
    std::fs::create_dir_all(typo.join(".claude")).unwrap();
    let out = impeccable(&env, &["login", "--no-browsr"]).current_dir(&typo).output().unwrap();
    assert!(!out.status.success());
    assert!(!typo.join(".claude/skills").exists());

    // Before launch (sign-in closed) a missing skill is installed and nothing names an account.
    fake.knobs.lock().unwrap().sign_in_closed = true;
    let closed = home.join("closed");
    std::fs::create_dir_all(closed.join(".git")).unwrap();
    std::fs::create_dir_all(closed.join(".claude")).unwrap();
    let mut env = env.clone();
    let closed_home = home.join("closed-home");
    std::fs::create_dir_all(&closed_home).unwrap();
    env.insert("HOME".into(), closed_home.to_string_lossy().into_owned());
    env.insert("USERPROFILE".into(), closed_home.to_string_lossy().into_owned());
    env.insert("IMPECCABLE_HOME".into(), closed_home.join(".impeccable").to_string_lossy().into_owned());
    // The real staging service, whose tools login would add, answering closed from the day's
    // cache so nothing reads the network.
    let staging = "https://api.impeccable-staging.style";
    env.insert("IMPECCABLE_ACCOUNT_URL".into(), staging.into());
    let offer = impeccable_account::config::Account { issuer: staging.into(), home: closed_home.join(".impeccable") }.dir();
    std::fs::create_dir_all(&offer).unwrap();
    std::fs::write(offer.join("sign-in-open"), "0 99999999999\n").unwrap();
    let out = impeccable(&env, &["login", "--no-browser"]).current_dir(&closed).output().unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{text}");
    assert!(closed_home.join(".claude/skills/impeccable/SKILL.md").exists(), "{text}");
    assert!(!closed.join(".claude/skills").exists(), "{text}");
    // Install names its folder, whose temp path (impeccable-account-…) is not a word to the person.
    let text = text.replace(&closed_home.display().to_string(), "~").replace(&home.display().to_string(), "~");
    for word in ["sign in", "Sign in", "sign-in", "account", "login", "http"] {
        assert!(!text.contains(word), "{word}: {text}");
    }
    assert!(!calls.exists(), "{}", std::fs::read_to_string(&calls).unwrap_or_default());
}

#[test]
fn help_lists_only_free_commands_and_pro_explains_itself_when_asked() {
    // Catches (REN-3177, Paul: never feel freemium): Pro commands listed in the free tool's help, or
    // `impeccable pro` before launch. Open, help gains one `pro` row and `pro` lists Pro's commands.
    let root = fake::temp_home("help-pro-rows");
    let env = std::collections::HashMap::from([
        ("HOME".to_string(), root.to_string_lossy().into_owned()),
        ("USERPROFILE".to_string(), root.to_string_lossy().into_owned()),
        ("IMPECCABLE_HOME".to_string(), root.join("data").to_string_lossy().into_owned()),
        ("IMPECCABLE_ACCOUNT_URL".to_string(), "http://127.0.0.1:9".to_string()),
        ("IMPECCABLE_NO_UPDATE_CHECK".to_string(), "1".to_string()),
    ]);
    let run = |args: &[&str]| String::from_utf8(impeccable(&env, args).output().unwrap().stdout).unwrap();
    let pro = ["  login ", "  taste ", "  walkthrough ", "  loop ", "  world ", "  journeys "];
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    impeccable_account::store::private_dir(&account.dir()).unwrap();
    // The cache 4.13.4 and earlier trust is not this CLI's: theirs saying open never opens it (Greptile on #1923).
    std::fs::write(account.dir().join("sign-in-offered"), "1 99999999999\n").unwrap();
    for open in [false, true] {
        std::fs::write(account.dir().join("sign-in-open"), format!("{} 99999999999\n", u8::from(open))).unwrap();
        let help = run(&["--help"]);
        assert!(help.contains("  detect ") && !help.contains("  foundations "), "{help}");
        assert!(pro.iter().all(|row| !help.contains(row)), "{help}");
        assert_eq!(help.contains("  pro "), open, "{help}");
        assert_eq!(help.contains("Pro"), open, "{help}");
        let explained = run(&["pro"]);
        assert_eq!(pro.iter().all(|row| explained.contains(row)), open, "{explained}");
        assert_eq!(std::fs::read_to_string(account.dir().join("sign-in-offered")).unwrap(), "1 99999999999\n", "never written");
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn gemini_md_gets_the_loop_line_once_antigravity_is_connected() {
    // Catches (REN-3045, REN-3139): a Loop line in ~/.gemini/GEMINI.md, which Gemini CLI and Antigravity both read,
    // before Antigravity is connected (even with the page's Loop switch on), and none once it is: a refresh keeps the
    // line there exactly while Antigravity is connected (`switch_sync::keeps_loop_line`, REN-2509).
    let fake = Fake::start();
    let mut env = fake.env("switch-antigravity");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    let home = std::path::PathBuf::from(&env["HOME"]);
    // Use the default ~/.impeccable home (Fake::env sets IMPECCABLE_HOME = HOME).
    env.insert("IMPECCABLE_HOME".into(), home.join(".impeccable").display().to_string());
    let project = home.join("site");
    std::fs::create_dir_all(&project).unwrap();
    let git = |args: &[&str]| assert!(Command::new("git").args(args).current_dir(&project).output().unwrap().status.success());
    git(&["init", "-q"]);
    git(&["remote", "add", "origin", "https://github.com/acme/site.git"]);
    let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    allow_agent_files(&env);
    std::fs::create_dir_all(home.join(".gemini")).unwrap();
    let gemini = home.join(".gemini/GEMINI.md");
    let read = || std::fs::read_to_string(&gemini).unwrap_or_default();
    let loop_line = "Ask the person through Loop: loop.post (Impeccable)";
    let refresh = || assert!(impeccable(&env, &["switches-refresh", "--now"]).current_dir(&project).status().unwrap().success());
    // The page holds the Loop switch: still no line before Antigravity is connected, since Gemini CLI has no Loop.
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":1,"team":null,"me":["use","loop"]}"#);
    refresh();
    assert!(read().contains("For design or UI work, use the impeccable skill") && !read().contains(loop_line), "Gemini CLI alone has no Loop: {}", read());

    // Loop 0.2.6 (the first that wakes Antigravity) and an agy, then connect Antigravity.
    let app = home.join("Applications/Impeccable Loop.app/Contents");
    std::fs::create_dir_all(app.join("MacOS")).unwrap();
    let executable = |p: &std::path::Path, body: &str| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(p, body).unwrap();
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    executable(&app.join("MacOS/loop-hook"), "#!/bin/sh\nexit 0\n");
    std::fs::write(app.join("Info.plist"), "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>CFBundleShortVersionString</key><string>0.2.6</string></dict></plist>\n").unwrap();
    let agy = home.join("agy");
    executable(&agy, "#!/bin/sh\nexit 99\n");
    let mut with_agy = env.clone();
    with_agy.insert("IMPECCABLE_ANTIGRAVITY_BIN".into(), agy.display().to_string());
    // Connect names the production service (the fake isn't one it writes into an agent's config).
    let mut connecting = with_agy.clone();
    connecting.remove("IMPECCABLE_ACCOUNT_URL");
    let out = impeccable(&connecting, &["loop", "connect", "--agent", "antigravity", "--no-taste"]).output().unwrap();
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(read().contains(loop_line) && read().contains("npx impeccable designer --wait"), "connect wrote Antigravity's line: {}", read());

    // The page still says only taste; the refresh keeps Antigravity's Loop line beside it.
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":2,"team":null,"me":["use"]}"#);
    let out = impeccable(&with_agy, &["switches-refresh", "--now"]).current_dir(&project).output().unwrap();
    assert!(out.status.success());
    assert!(read().contains(loop_line) && read().contains("npx impeccable designer --wait") && read().contains("For design or UI work, use the impeccable skill"), "{}", read());
}

#[cfg(target_os = "macos")]
#[test]
fn every_catalog_harness_walks_loop_full_or_nothing() {
    // REN-3045's walk: every harness `harnesses --catalog` declares, in one throwaway HOME, through connect, status,
    // a signed-in refresh whose page holds the Loop switch, and the MCP tool list its client is given. Loop (its
    // hooks, its line, its tools) reaches Claude Code and Codex, and no other harness; each harness Loop knows but
    // doesn't support is told so. Run with --nocapture for the table posted on REN-3045.
    use std::os::unix::fs::PermissionsExt;
    let fake = Fake::start();
    let mut env = fake.env("walk-full-or-nothing");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    let home = std::path::PathBuf::from(&env["HOME"]);
    // Use the default ~/.impeccable home (Fake::env sets IMPECCABLE_HOME = HOME).
    env.insert("IMPECCABLE_HOME".into(), home.join(".impeccable").display().to_string());
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let executable = |p: &std::path::Path, body: &str| {
        std::fs::write(p, body).unwrap();
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    // Agent CLIs in the image of the real ones (Claude and Codex keep their MCP servers in their own files); the
    // others are never run by connect.
    executable(&bin.join("claude"), "#!/bin/sh\nf=\"${CLAUDE_CONFIG_DIR:-$HOME}/.claude.json\"\n[ -f \"$f\" ] || echo '{}' > \"$f\"\ncase \"$2\" in\nadd-json) jq --arg n \"$5\" --argjson c \"$6\" '.mcpServers[$n]=$c' \"$f\" > \"$f.t\" && mv \"$f.t\" \"$f\";;\nremove) jq --arg n \"$5\" 'del(.mcpServers[$n])' \"$f\" > \"$f.t\" && mv \"$f.t\" \"$f\";;\nesac\nexit 0\n");
    executable(&bin.join("codex"), r#"#!/bin/sh
f="${CODEX_HOME:-$HOME/.codex}/config.toml"
case "$2" in
add)
  n="$3"; shift 3
  if [ "$1" = --url ]; then printf '\n[mcp_servers.%s]\nurl = "%s"\n' "$n" "$2" >> "$f"; exit 0; fi
  env=""
  while [ "$1" = --env ]; do env="$env$2
"; shift 2; done
  [ "$1" = -- ] && shift
  cmd="$1"; shift
  args=""; for a in "$@"; do args="$args${args:+, }\"$a\""; done
  printf '\n[mcp_servers.%s]\ncommand = "%s"\nargs = [%s]\n' "$n" "$cmd" "$args" >> "$f"
  if [ -n "$env" ]; then
    printf '\n[mcp_servers.%s.env]\n' "$n" >> "$f"
    printf '%s' "$env" | while IFS== read -r k v; do [ -n "$k" ] && printf '%s = "%s"\n' "$k" "$v" >> "$f"; done
  fi;;
remove) awk -v n="$3" '/^\[/{skip = ($0 == "[mcp_servers." n "]" || index($0, "[mcp_servers." n ".") == 1)} !skip' "$f" > "$f.t" && mv "$f.t" "$f";;
esac
exit 0
"#);
    // Cursor is offered (REN-2916): its CLI approves the server connect adds (`cursor-agent mcp enable impeccable`).
    executable(&bin.join("cursor-agent"), "#!/bin/sh\n[ \"$1 $2\" = \"mcp enable\" ] && exit 0\nexit 99\n");
    for name in ["copilot", "opencode", "agy"] {
        executable(&bin.join(name), "#!/bin/sh\nexit 99\n");
    }
    env.insert("PATH".into(), format!("{}:/usr/bin:/bin", bin.display()));
    let app = home.join("Applications/Impeccable Loop.app/Contents");
    std::fs::create_dir_all(app.join("MacOS")).unwrap();
    executable(&app.join("MacOS/loop-hook"), "#!/bin/sh\nexit 0\n");
    std::fs::write(app.join("Info.plist"), "<plist version=\"1.0\"><dict><key>CFBundleShortVersionString</key><string>0.2.6</string></dict></plist>\n").unwrap();

    // Signed in, with a page that has the Loop switch on.
    let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    fake.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":1,"team":null,"me":["taste","loop"]}"#);

    let catalog: serde_json::Value = serde_json::from_slice(&impeccable(&env, &["harnesses", "--catalog"]).output().unwrap().stdout).unwrap();
    let harnesses = catalog["harnesses"].as_array().unwrap().clone();
    assert!(harnesses.len() >= 20, "{}", harnesses.len());
    // Every harness installed: its skill folder, and the config folder Loop's connect reads.
    let loop_roots = [("claude", ".claude"), ("codex", ".codex"), ("cursor", ".cursor"), ("copilot", ".copilot"), ("opencode", ".config/opencode"), ("antigravity", ".gemini")];
    for h in &harnesses {
        if let Some(dir) = h["skill"]["dir"].as_str() {
            std::fs::create_dir_all(home.join(dir)).unwrap();
        }
    }
    for (_, dir) in loop_roots {
        std::fs::create_dir_all(home.join(dir)).unwrap();
    }

    // Connect and status name the production service, as a person's do (connect writes no fake into an agent's config).
    let mut production = env.clone();
    production.remove("IMPECCABLE_ACCOUNT_URL");
    let connect = impeccable(&production, &["loop", "connect", "--no-taste"]).output().unwrap();
    let connect_said = String::from_utf8_lossy(&connect.stdout).to_string() + &String::from_utf8_lossy(&connect.stderr);
    let status_said = String::from_utf8_lossy(&impeccable(&production, &["loop", "status"]).output().unwrap().stdout).to_string();
    println!("connect:\n{connect_said}\nstatus:\n{status_said}");
    let refresh = impeccable(&env, &["switches-refresh", "--now"]).output().unwrap();
    assert!(refresh.status.success());

    // The tool list each client is given, from a service that lists Loop's, Taste's and the inbox's tools.
    fake.route("POST", "/mcp", 200, vec![("content-type", "application/json".into())],
        r#"{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"loop.post","inputSchema":{"type":"object"}},{"name":"inbox.read","inputSchema":{"type":"object"}},{"name":"taste.get","inputSchema":{"type":"object"}}]}}"#);
    let client_of = |id: &str| match id {
        "claude" => "claude-code".to_string(),
        "codex" => "codex-mcp-client".to_string(),
        "cursor" => "cursor-vscode".to_string(),
        "copilot" => "github-copilot-developer".to_string(),
        "antigravity" => "antigravity-client".to_string(),
        "gemini" => "gemini-cli-mcp-client".to_string(),
        other => other.to_string(),
    };
    let tools_for = |client: &str| -> Vec<String> {
        let input = format!(
            "{}\n{}\n",
            serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "clientInfo": { "name": client } } }),
            serde_json::json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        );
        let mut child = impeccable(&env, &["mcp"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), input.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .find(|r| r["id"] == 2)
            .and_then(|r| r["result"]["tools"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|t| t["name"].as_str().map(str::to_string))
            .collect()
    };

    // Everything under a folder holding Loop's hooks or its line.
    fn loop_traces(dir: &std::path::Path, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() { loop_traces(&p, out); continue; }
            let text = std::fs::read_to_string(&p).unwrap_or_default();
            if text.contains("loop-hook") || text.contains("Ask the person through Loop") || p.file_name().is_some_and(|n| n.to_string_lossy().contains("impeccable-loop")) {
                out.push(p.display().to_string());
            }
        }
    }
    let mut table = vec!["harness | Loop offered | connect | status | Loop hooks or line written | Loop tools listed".to_string()];
    let mut wrong = Vec::new();
    for h in &harnesses {
        let id = h["id"].as_str().unwrap();
        // Loop's own names for the harnesses it knows (the catalog's label is the skill's: "Codex CLI").
        let label = match id {
            "claude" => "Claude Code", "codex" => "Codex", "cursor" => "Grok Build", "copilot" => "GitHub Copilot CLI",
            "opencode" => "opencode", "antigravity" => "Antigravity",
            _ => h["label"].as_str().unwrap(),
        };
        let offered = h["loop"]["offered"] == true;
        let root = loop_roots.iter().find(|(r, _)| *r == id).map(|(_, d)| home.join(d));
        let mut traces = Vec::new();
        for dir in root.iter().cloned().chain(h["skill"]["dir"].as_str().map(|d| home.join(d))) {
            loop_traces(&dir, &mut traces);
        }
        traces.sort();
        traces.dedup();
        // Gemini CLI reads Antigravity's ~/.gemini: Antigravity's Loop there is its own, not Gemini CLI's (REN-3139).
        if !offered {
            let offered_roots: Vec<_> = harnesses.iter().filter(|o| o["loop"]["offered"] == true)
                .filter_map(|o| loop_roots.iter().find(|(r, _)| *r == o["id"]).map(|(_, d)| home.join(d))).collect();
            traces.retain(|t| !offered_roots.iter().any(|r| std::path::Path::new(t).starts_with(r)));
        }
        let tools = tools_for(&client_of(id));
        let loop_tools = tools.iter().any(|t| t.starts_with("loop") || t.starts_with("inbox"));
        let connect_line = connect_said.lines().find(|l| l.starts_with(&format!("{label}: "))).unwrap_or("-").to_string();
        let status_line = status_said.lines().find(|l| l.starts_with(&format!("{label}: "))).unwrap_or("-").to_string();
        table.push(format!("{id} | {offered} | {connect_line} | {status_line} | {} | {loop_tools}", if traces.is_empty() { "none".into() } else { traces.len().to_string() }));
        if offered {
            if !connect_line.ends_with("connected.") || traces.is_empty() || !loop_tools { wrong.push(format!("{id}: should have Loop")); }
        } else {
            if !traces.is_empty() { wrong.push(format!("{id}: Loop written: {traces:?}")); }
            if loop_tools { wrong.push(format!("{id}: Loop tools leaked to blocking-only harness: {tools:?}")); }
            if !tools.iter().any(|t| t.starts_with("taste")) { wrong.push(format!("{id}: lost Impeccable's other tools: {tools:?}")); }
            if !h["loop"].is_null() {
                let says = format!("{label}: Loop doesn't support {label} yet.");
                if connect_line != says || status_line != says { wrong.push(format!("{id}: not told ({connect_line} / {status_line})")); }
            }
        }
    }
    // Claude Code stays hook-only and never writes Loop's line into ~/.claude/CLAUDE.md.
    let claude_md = std::fs::read_to_string(home.join(".claude/CLAUDE.md")).unwrap_or_default();
    if claude_md.contains("Ask the person through Loop") { wrong.push("CLAUDE.md has the Loop line".into()); }
    // Claude Code, connected, still hears Loop's line: once, from its session hook.
    let mut child = impeccable(&env, &["hook"]).current_dir(&home)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), serde_json::json!({
        "hook_event_name": "SessionStart", "session_id": "walk", "cwd": home, "source": "startup"
    }).to_string().as_bytes()).unwrap();
    let session = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    if session.matches("Ask the person through Loop").count() != 1 { wrong.push(format!("Claude Code's session hook: {session:?}")); }
    table.push(format!("claude session hook | {}", session.trim()));
    // The proxy's client allowlist matches the harnesses the catalog offers non-blocking Loop wake for.
    let mut offered_clients: Vec<String> = harnesses.iter().filter(|h| h["loop"]["offered"] == true)
        .flat_map(|h| match h["id"].as_str().unwrap() {
            "cursor" => vec!["cursor-vscode".to_string(), "Cursor".to_string()],
            id => vec![client_of(id)],
        })
        .collect();
    offered_clients.sort();
    let mut allowed: Vec<String> = impeccable_mcp::LOOP_CLIENTS.iter().map(|c| c.to_string()).collect();
    allowed.sort();
    if offered_clients != allowed { wrong.push(format!("proxy allows {allowed:?}, catalog offers {offered_clients:?}")); }
    println!("{}", table.join("\n"));
    assert!(wrong.is_empty(), "{wrong:#?}\n{}", table.join("\n"));
}

#[test]
fn codex_session_start_prints_how_we_build_once_and_never_beside_its_block() {
    // Catches (REN-3028): the hook verb not answering Codex's SessionStart, or printing while the
    // AGENTS.md block also carries the lines.
    use std::io::Write;
    let root = fake::temp_home("codex-session-start");
    let (project, codex) = (root.join("project"), root.join(".codex"));
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&codex).unwrap();
    for args in [vec!["init", "-q"], vec!["remote", "add", "origin", "https://github.com/acme/site.git"]] {
        assert!(Command::new("git").args(args).current_dir(&project).status().unwrap().success());
    }
    let env = std::collections::HashMap::from([
        ("HOME".into(), root.to_string_lossy().into_owned()),
        ("USERPROFILE".into(), root.to_string_lossy().into_owned()),
        ("CODEX_HOME".into(), codex.to_string_lossy().into_owned()),
        ("IMPECCABLE_HOME".into(), root.join("data").to_string_lossy().into_owned()),
        ("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into()),
        ("IMPECCABLE_HOOK_HARNESS".into(), "codex".into()),
        ("IMPECCABLE_TEST_GIT_DEADLINE_MS".into(), "20000".into()),
    ]);
    // Login's hook, as it writes it: guarded on nothing, naming the launcher, which is there.
    let launcher = root.join("data/bin/mcp");
    std::fs::create_dir_all(launcher.parent().unwrap()).unwrap();
    std::fs::write(&launcher, "").unwrap();
    let hooks = serde_json::json!({"hooks": {"SessionStart": [{"hooks": [{"type": "command",
        "command": format!("IMPECCABLE_HOOK_HARNESS=codex '{}' hook", launcher.display()), "timeout": 5}]}]}});
    std::fs::write(codex.join("hooks.json"), hooks.to_string()).unwrap();
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    impeccable_account::store::private_dir(&account.dir()).unwrap();
    let key = impeccable_account::repo::repo_key(&project.to_string_lossy(), &env).unwrap().0;
    let entry = serde_json::json!({"issuer": account.issuer, "fetchedAt": impeccable_account::session::now(),
        "remote": {"rev": 7, "team": ["critique"], "me": [], "teamSet": true}});
    impeccable_account::store::write_private(&account.dir().join(format!("agent-lines-{key}.json")), entry.to_string().as_bytes()).unwrap();
    let session = || {
        let mut child = impeccable(&env, &["hook"]).current_dir(&root)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(serde_json::json!({
            "hook_event_name": "SessionStart", "session_id": "codex", "cwd": project, "source": "startup",
            "model": "gpt-6", "permission_mode": "default"
        }).to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(session(), "Before a pull request that changes UI, run /impeccable critique on those pages and fix what it raises.\n");
    // A project that turned Impeccable's design hook off still gets its lines: they've left the
    // rule file for the hook, so skipping them here would leave it with neither (#1875 review).
    std::fs::create_dir_all(project.join(".impeccable")).unwrap();
    std::fs::write(project.join(".impeccable/config.json"), r#"{"hook":{"enabled":false}}"#).unwrap();
    assert_eq!(session(), "Before a pull request that changes UI, run /impeccable critique on those pages and fix what it raises.\n");
    std::fs::write(codex.join("AGENTS.md"), "<!-- impeccable start -->\nBefore a pull request that changes UI, run /impeccable critique on those pages and fix what it raises.\n<!-- impeccable end -->\n").unwrap();
    assert_eq!(session(), "", "the block carries it");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn account_served_design_file_feeds_context_and_lookup_until_local_or_logout() {
    let fake = Fake::start();
    fake.knobs.lock().unwrap().design_read = true;
    let body = serde_json::json!({
        "version": 1,
        "state": "ready",
        "repo": "acme/web",
        "commit": "deadbeef",
        "bytes": 180,
        "markdown": "---\nname: Acme Remote\n---\n\n# Acme Remote\n\nTokens live in `src/tokens.css`.\n\n## Components\n\n- **AlertDialog** | `src/ui/alert.tsx:1` | Destructive confirm modal\n"
    });
    fake.route(
        "GET",
        "/cli/v1/design/file",
        200,
        vec![("etag", "\"design-etag-1\"".into())],
        body.to_string(),
    );

    let mut env = fake.env("cli-design-file");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    env.insert("IMPECCABLE_NO_SWITCH_SYNC".into(), "1".into());

    let project = std::path::PathBuf::from(&env["IMPECCABLE_HOME"]).join("repo");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("PRODUCT.md"), "# Acme\n\n## Platform\nweb\n").unwrap();
    std::fs::write(project.join("src/tokens.css"), ":root { --brand: #c8552b; }\n").unwrap();
    for args in [
        vec!["init", "-q"],
        vec!["remote", "add", "origin", "https://github.com/acme/web.git"],
    ] {
        assert!(Command::new("git").args(args).current_dir(&project).status().unwrap().success());
    }

    // 1. Signed-out free user: zero requests to /cli/v1/design/file, and router scrubs spoofed env.
    let spoof = std::path::PathBuf::from(&env["IMPECCABLE_HOME"]).join("spoof.md");
    std::fs::write(&spoof, "# Spoofed\n").unwrap();
    let mut spoof_env = env.clone();
    spoof_env.insert("IMPECCABLE_ACCOUNT_DESIGN_FILE".into(), spoof.to_string_lossy().into_owned());
    let out = impeccable(&spoof_env, &["context"]).current_dir(&project).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("Spoofed"), "router must scrub external env: {stdout}");
    assert_eq!(fake.hits("/cli/v1/design/file"), 0);

    // 2. Sign in with `design:read`.
    let mut child = impeccable(&env, &["login", "--no-browser"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());

    // 3. First `context` spawns background `design-file-refresh`; wait for the server hit and cache write.
    let out = impeccable(&env, &["context"]).current_dir(&project).output().unwrap();
    assert!(out.status.success());
    fake.wait_for_hits("/cli/v1/design/file", 1);
    let key = impeccable_account::repo::repo_key(&project.to_string_lossy(), &env).unwrap().0;
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    let login = impeccable_account::store::Store::new(&account).state().unwrap().login;
    let meta = account.dir().join(format!("design-file-{login}-{key}.json"));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !meta.exists() {
        assert!(std::time::Instant::now() < until, "design-file cache metadata never appeared");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    // 4. Next `context` serves the cached account DESIGN.md and suppresses WORLD_DISCOVERY_REQUIRED.
    let out = impeccable(&env, &["context"]).current_dir(&project).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("# DESIGN.md (from Impeccable account)"), "{stdout}");
    assert!(stdout.contains("Acme Remote"), "{stdout}");
    assert!(stdout.contains("\"designSource\":\"account\""), "{stdout}");
    assert!(!stdout.contains("WORLD_DISCOVERY_REQUIRED"), "{stdout}");

    // 5. `design-lookup` reads the cached account DESIGN.md and resolves local repo CSS tokens.
    let out = impeccable(&env, &["design-lookup", "alert-dialog"]).current_dir(&project).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("AlertDialog (component)"), "{stdout}");

    let out = impeccable(&env, &["design-lookup", "--brand"]).current_dir(&project).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("--brand: #c8552b"), "{stdout}");

    // 5b. Cross-repository `--target` derives the key from the target repo, never leaking repo A's cached design into repo B.
    let other_repo = std::path::PathBuf::from(&env["IMPECCABLE_HOME"]).join("other-repo");
    std::fs::create_dir_all(other_repo.join("src")).unwrap();
    std::fs::write(other_repo.join("src/App.tsx"), "export default () => <div/>;\n").unwrap();
    for args in [
        vec!["init", "-q"],
        vec!["remote", "add", "origin", "https://github.com/other/repo.git"],
    ] {
        assert!(Command::new("git").args(args).current_dir(&other_repo).status().unwrap().success());
    }
    let other_target = other_repo.join("src/App.tsx");
    let out = impeccable(&env, &["context", "--target", other_target.to_str().unwrap()])
        .current_dir(&project)
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("Acme Remote"), "must not bleed cwd repo design into --target repo: {stdout}");

    // 6. Adding a local DESIGN.md immediately overrides the cached account file.
    std::fs::write(project.join("DESIGN.md"), "# Local Override\n").unwrap();
    let out = impeccable(&env, &["context"]).current_dir(&project).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Local Override"), "{stdout}");
    assert!(!stdout.contains("Acme Remote"), "{stdout}");
    assert!(!stdout.contains("\"designSource\":\"account\""), "{stdout}");
    std::fs::remove_file(project.join("DESIGN.md")).unwrap();

    // 7. Logout clears cached files so neither context nor design-lookup sees them.
    assert!(impeccable(&env, &["logout"]).status().unwrap().success());
    assert!(!meta.exists());
    let out = impeccable(&env, &["context"]).current_dir(&project).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("Acme Remote"), "{stdout}");
    let out = impeccable(&env, &["design-lookup", "alert-dialog"]).current_dir(&project).output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("No DESIGN.md here"));
}

#[test]
fn login_auth_only_streams_single_url_and_skips_install_pro_mcp_and_followups() {
    let fake = Fake::start();
    fake.route("GET", "/cli/v1/setup", 200, vec![("content-type", "application/json".into())], SETUP);
    let mut env = fake.env("cli-login-auth-only");
    let home = std::path::PathBuf::from(&env["HOME"]);
    // Remove the pre-seeded skill so `impeccable_skills::commands::installed` is false
    // and a normal `login` would run `install -y` before signing in.
    std::fs::remove_dir_all(home.join(".claude/skills")).unwrap();
    std::fs::create_dir_all(home.join(".cursor")).unwrap();
    // Seed a Loop app bundle and a fake `claude` on PATH so a normal login would also
    // run `loop_install::after_login` and print the Loop connect offer.
    let macos = home.join("Applications/Impeccable Loop.app/Contents/MacOS");
    std::fs::create_dir_all(&macos).unwrap();
    std::fs::write(macos.join("loop-hook"), "#!/bin/sh\nexit 0\n").unwrap();
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let claude = bin.join("claude");
    std::fs::write(&claude, "#!/bin/sh\nexit 0\n").unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&claude, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let mut path_entries = vec![bin];
    if let Some(existing) = std::env::var_os("PATH") {
        path_entries.extend(std::env::split_paths(&existing));
    }
    env.insert(
        "PATH".into(),
        std::env::join_paths(path_entries)
            .unwrap()
            .to_string_lossy()
            .into_owned(),
    );
    env.insert("IMPECCABLE_ANTIGRAVITY_BIN".into(), home.join("no-antigravity").display().to_string());
    env.insert("IMPECCABLE_CURSOR_BIN".into(), home.join("no-cursor").display().to_string());
    env.insert(
        "IMPECCABLE_HOME".into(),
        home.join(".impeccable").to_string_lossy().into_owned(),
    );
    env.insert("CI".into(), "1".into());
    env.insert("IMPECCABLE_NO_KEYCHAIN_PROMPT".into(), "1".into());
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());

    // 1. `--help` documents `--auth-only` and writes nothing.
    let help = impeccable(&env, &["login", "--auth-only", "--help"])
        .current_dir(&home)
        .output()
        .unwrap();
    assert!(help.status.success());
    let help_out = String::from_utf8_lossy(&help.stdout);
    assert!(help_out.contains("--auth-only"), "{help_out}");
    assert!(!home.join(".claude/skills").exists());

    // 2. Unknown flag fails cleanly and installs nothing.
    let bad = impeccable(&env, &["login", "--auth-only", "--bogus"])
        .current_dir(&home)
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(!home.join(".claude/skills").exists());

    // Helper: run `login --auth-only --no-browser ...` over a pipe and assert
    // the single authorize URL line flushes before `pending.wait()` blocks.
    let run_auth_only = |run_env: &std::collections::HashMap<String, String>, args: &[&str]| {
        let mut child = impeccable(run_env, args)
            .current_dir(&home)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut url = String::new();
        let n = reader.read_line(&mut url).unwrap();
        assert!(n > 0, "expected flushed authorization URL on stdout before exit");
        assert!(
            url.starts_with("http://") || url.starts_with("https://"),
            "stdout must carry only the authorize URL: {url:?}"
        );
        browser(url.trim());
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut reader, &mut rest).unwrap();
        let status = child.wait().unwrap();
        let mut err = String::new();
        std::io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut err).unwrap();
        assert!(status.success(), "login failed ({status:?}): {err}");
        assert!(rest.is_empty(), "stdout must contain only the single URL line: {rest:?}");
        err
    };

    // 3. Piped subprocess sign-in with CI=1 + IMPECCABLE_NO_KEYCHAIN_PROMPT=1:
    //    must succeed, flush immediately, and skip skill install, Pro refresh, and router follow-ups.
    let err = run_auth_only(&env, &["login", "--auth-only", "--no-browser"]);
    assert!(err.contains("Signed in to"), "{err}");
    assert!(!err.contains("Pro rules:"), "Pro engine refresh must be skipped: {err}");
    assert!(!err.contains("Connected: Impeccable CLI."), "setup summary must be skipped: {err}");
    assert!(!err.contains("Loop is installed"), "Loop follow-up must be skipped: {err}");

    // Before whoami, which reads the setup answer itself.
    assert_eq!(fake.hits("/cli/v1/setup"), 0, "setup status read must be skipped");
    let who = impeccable(&env, &["whoami", "--json"])
        .current_dir(&home)
        .output()
        .unwrap();
    assert!(who.status.success());
    let who_json: serde_json::Value = serde_json::from_slice(&who.stdout).unwrap();
    assert_eq!(who_json["signed_in"].as_bool(), Some(true), "{who_json}");
    assert!(!home.join(".claude/skills").exists(), "skill install must be skipped");
    assert!(!home.join(".impeccable/browser").exists(), "browser host setup must be skipped");
    assert_eq!(fake.hits("/cli/v1/manifest"), 0, "Pro manifest/download refresh must be skipped");
    let setup_reads = fake.hits("/cli/v1/setup");

    // 4. Non-CI `--force` with default home (where `loop_install::after_login`, `after_login_here`,
    //    and `pro::refresh` would all fire on a normal login) still skips every follow-up.
    let mut non_ci_env = env.clone();
    non_ci_env.remove("CI");
    let err2 = run_auth_only(&non_ci_env, &["login", "--auth-only", "--no-browser", "--force"]);
    assert!(err2.contains("Signed in to"), "{err2}");
    assert!(!err2.contains("Pro rules:"), "Pro refresh must be skipped without CI too: {err2}");
    assert!(!err2.contains("Connected: Impeccable CLI."), "after_login_here must be skipped: {err2}");
    assert!(!err2.contains("Loop is installed"), "Loop follow-up must be skipped: {err2}");
    assert!(!home.join(".claude/skills").exists());
    assert_eq!(fake.hits("/cli/v1/manifest"), 0);
    assert_eq!(fake.hits("/cli/v1/setup"), setup_reads);
    assert_eq!(fake.hits("/cli/v1/sharing"), 0);
    assert_eq!(fake.hits("/cli/v1/setup/report"), 0);

    // 5. Non-CI `--force` with an isolated `IMPECCABLE_HOME` (where `add_mcp` unconditionally
    //    prints its own-home notice before checking `known_account`): proves `add_mcp` itself
    //    is never invoked under `--auth-only`.
    let mut own_home_env = non_ci_env;
    own_home_env.insert(
        "IMPECCABLE_HOME".into(),
        home.join(".impeccable-scratch").to_string_lossy().into_owned(),
    );
    let err3 = run_auth_only(&own_home_env, &["login", "--auth-only", "--no-browser", "--force"]);
    assert!(err3.contains("Signed in to"), "{err3}");
    assert!(
        !err3.contains("This sign-in has its own Impeccable home"),
        "add_mcp must never be invoked under --auth-only: {err3}"
    );
    assert!(!err3.contains("Pro rules:"), "{err3}");
    assert_eq!(fake.hits("/cli/v1/manifest"), 0);
    assert_eq!(fake.hits("/cli/v1/setup"), setup_reads);
}

#[test]
fn concept_seed_uses_authenticated_pro_roll_and_never_sends_bearer_to_custom_api_url() {
    // Catches: signed-in Pro users rolling only public worlds because
    // concept-seed called https://impeccable.style/api/roll without Bearer auth,
    // and verifies IMPECCABLE_API_URL overrides stay anonymous with zero Bearer header.
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.entitled = true;
        k.worlds = true;
    }
    let mut env = fake.env("concept-seed-pro-roll");
    env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());
    env.insert("IMPECCABLE_NO_STALENESS_CHECK".into(), "1".into());
    env.insert("DO_NOT_TRACK".into(), "1".into());
    let home = std::path::PathBuf::from(&env["HOME"]);
    let project = home.join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("PRODUCT.md"), "# Product\n\n## Users\n\nEngineers.\n").unwrap();
    env.insert(
        "IMPECCABLE_CATALOG_DIR".into(),
        project.join("no-local-catalog").to_string_lossy().into_owned(),
    );

    // Sign in as entitled Pro user with worlds:read scope.
    let mut child = impeccable(&env, &["login", "--auth-only", "--no-browser"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());

    // 1. No IMPECCABLE_API_URL override -> calls GET <issuer>/v1/worlds/roll with Bearer token
    //    and outputs the Pro world with its -sm.webp card URLs.
    let out = impeccable(&env, &["concept-seed", "--scope", "direction", "--from", "pro-roll-key"])
        .current_dir(&project)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("airbrushed-night-garden-stage-poster"), "{stdout}");
    assert!(stdout.contains("airbrushed-night-garden-stage-poster-sm.webp"), "{stdout}");
    let rolls = fake.record.lock().unwrap().world_rolls.clone();
    assert_eq!(rolls.len(), 1);
    assert!(rolls[0].3, "must send Authorization: Bearer to account issuer");
    assert_eq!(rolls[0].2.as_deref(), Some("off"), "DO_NOT_TRACK=1 must send X-Impeccable-Telemetry: off");

    // 2. Explicit IMPECCABLE_API_URL override -> hits custom host anonymously with NO Authorization header
    //    and 0 additional hits to the account issuer.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let saw_auth = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let saw_auth_srv = saw_auth.clone();
    let srv = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" || line.is_empty() {
                break;
            }
            if line.to_ascii_lowercase().starts_with("authorization:") {
                saw_auth_srv.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
        let body = serde_json::json!({
            "poolRevision": "abcdef012345",
            "approvedCount": 306,
            "catalogCount": 564,
            "challengers": [{
                "id": "custom-anon-world",
                "form": "Custom Anon World",
                "spark": "Custom spark",
                "system": ["Rule"],
                "webLeverage": "Web",
            }],
            "compositions": [],
        })
        .to_string();
        use std::io::Write;
        write!(
            &stream,
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    let mut custom_env = env.clone();
    custom_env.insert("IMPECCABLE_API_URL".into(), format!("http://127.0.0.1:{port}/api"));
    let out2 = impeccable(&custom_env, &["concept-seed", "--scope", "direction", "--from", "custom-roll-key"])
        .current_dir(&project)
        .output()
        .unwrap();
    srv.join().unwrap();
    let stdout2 = String::from_utf8_lossy(&out2.stdout);
    assert!(out2.status.success(), "{stdout2}");
    assert!(stdout2.contains("custom-anon-world"), "{stdout2}");
    assert!(!saw_auth.load(std::sync::atomic::Ordering::SeqCst), "Bearer token must NEVER be sent to IMPECCABLE_API_URL");
    assert_eq!(fake.hits("/v1/worlds/roll"), 1, "account issuer must not be called when IMPECCABLE_API_URL is overridden");

    // 3. Expired access token refreshes via detached design-refresh within budget and serves Pro worlds.
    let expire_token = || {
        let account = impeccable_account::config::Account::from_env(&env).unwrap();
        let store = impeccable_account::store::Store::new(&account);
        let lock = store.lock().unwrap();
        let state = store.state().unwrap();
        let mut secret = store.secret(&state).unwrap();
        secret.access_expires_at = 0;
        store.save(&lock, &state, &secret).unwrap();
        state.generation
    };
    let gen_before_fast = expire_token();
    let token_hits_before = fake.hits("/oauth/token");
    let out3 = impeccable(&env, &["concept-seed", "--scope", "direction", "--from", "refresh-roll-key"])
        .current_dir(&project)
        .output()
        .unwrap();
    let stdout3 = String::from_utf8_lossy(&out3.stdout);
    assert!(out3.status.success(), "{stdout3}");
    assert!(stdout3.contains("airbrushed-night-garden-stage-poster-sm.webp"), "{stdout3}");
    assert_eq!(fake.hits("/oauth/token"), token_hits_before + 1);
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    assert!(impeccable_account::store::Store::new(&account).state().unwrap().generation > gen_before_fast);

    // 4. Slow refresh stays bounded by the caller's auth window while the detached worker completes rotation.
    let gen_before_slow = expire_token();
    let gate = fake.hold("/oauth/token");
    let mut slow_env = env.clone();
    slow_env.insert("IMPECCABLE_API_TIMEOUT".into(), "800".into());
    // Fail anonymous fallback locally so the test never touches external hosts.
    slow_env.insert("HTTPS_PROXY".into(), "http://127.0.0.1:9".into());
    slow_env.insert("NO_PROXY".into(), "127.0.0.1,localhost".into());
    let started = std::time::Instant::now();
    let out4 = impeccable(&slow_env, &["concept-seed", "--scope", "direction", "--from", "slow-roll-key"])
        .current_dir(&project)
        .output()
        .unwrap();
    let elapsed = started.elapsed();
    assert!(out4.status.success(), "{}", String::from_utf8_lossy(&out4.stderr));
    assert!(
        elapsed < std::time::Duration::from_secs(4),
        "slow refresh must stay within roll budget, took {elapsed:?}"
    );
    // Release the held refresh and confirm the detached child finishes saving the rotated token.
    gate.open();
    let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut rotated = false;
    while std::time::Instant::now() < wait_until {
        if let Some(st) = impeccable_account::store::Store::new(&account).state() {
            if st.generation > gen_before_slow {
                rotated = true;
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    assert!(rotated, "detached refresh must complete rotation and persist new generation");
}

#[test]
fn login_records_the_answers_a_person_gave_their_agent_and_signs_in_to_nothing() {
    // Catches: the commands an agent runs to record a person's answers starting a sign-in, recording
    // something the person didn't say, or recording the setup report without a sign-in.
    let fake = Fake::start();
    let mut env = fake.env("login-record-answers");
    let home = std::path::PathBuf::from(&env["HOME"]);
    env.insert("IMPECCABLE_HOME".into(), home.join(".impeccable").display().to_string());
    let record = |args: &[&str]| {
        let mut all = vec!["login"];
        all.extend_from_slice(args);
        let out = impeccable(&env, &all).stdin(Stdio::null()).output().unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let config = || std::fs::read_to_string(home.join(".impeccable/config.json")).unwrap_or_default();
    let account = impeccable_account::config::Account::from_env(&env).unwrap();

    // Signed out: the setup report needs a sign-in, and nothing opens a sign-in.
    let (code, out, err) = record(&["--setup-report", "yes"]);
    assert_eq!((code, out.as_str()), (Some(1), ""), "{err}");
    assert!(err.contains("needs a sign-in"), "{err}");
    // Given together, a refused setup answer records the other one neither.
    let (code, _, err) = record(&["--agent-files", "yes", "--setup-report", "yes"]);
    assert_eq!(code, Some(1), "{err}");
    assert!(!config().contains("agentFiles"), "the agent-files answer was saved beside a refused one: {}", config());
    // Only the person's yes or no, and nothing beside the answers.
    for bad in [&["--agent-files", "sure"][..], &["--agent-files"][..], &["--agent-files", "no", "--no-browser"][..]] {
        let (code, out, _) = record(bad);
        assert_eq!((code, out.as_str()), (Some(2), ""), "{bad:?}");
    }
    assert!(!config().contains("agentFiles"), "a refused answer was recorded: {}", config());
    // A no is recorded and writes nothing outside the project.
    let (code, out, err) = record(&["--agent-files", "no"]);
    assert_eq!((code, out.as_str()), (Some(0), ""), "{err}");
    assert!(err.contains("Saved: nothing is written outside this project."), "{err}");
    let saved: serde_json::Value = serde_json::from_str(&config()).unwrap();
    assert_eq!(saved["agentFiles"], serde_json::json!(false), "{}", config());
    assert!(!home.join(".claude/settings.json").exists());
    assert_eq!(fake.hits("/oauth/token"), 0, "recording an answer signed in");
    assert!(!impeccable_account::sign_in_recorded(&impeccable_common::Io::captured("", home.clone(), env.clone()).0));

    // Signed in: both answers at once, and the setup report is on.
    let mut child = impeccable(&env, &["login", "--no-browser"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    browser(url.trim());
    assert!(child.wait().unwrap().success());
    let (code, out, err) = record(&["--agent-files", "no", "--setup-report", "yes"]);
    assert_eq!((code, out.as_str()), (Some(0), ""), "{err}");
    assert!(err.contains("Saved: this machine's setup is reported once a day."), "{err}");
    assert!(impeccable_account::uploads::on(&account).contains(&impeccable_account::uploads::Kind::Setup));
    let (code, _, err) = record(&["--setup-report", "no"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(impeccable_account::uploads::is_declined(&account, impeccable_account::uploads::Kind::Setup));
}

#[test]
fn login_and_pro_say_what_a_paid_plan_adds() {
    // Catches: a paid sign-in ending without the plan's news, the pro verb not leading with it, or a
    // Free read saying anything new.
    let fake = Fake::start();
    let env = env_with_path(&fake.env("cli-news"));
    let home = std::path::PathBuf::from(&env["HOME"]);
    let paid = SETUP.replace(r#""tier": "free""#, r#""tier": "pro""#).replacen(
        r#""next": "#,
        r#""news": [{ "id": "worlds", "name": "Worlds", "say": "Give this app a look" }, { "id": "foundations", "name": "Foundations", "say": "What is this app missing?" }], "next": "#,
        1,
    );
    fake.route("GET", "/cli/v1/setup", 200, vec![("content-type", "application/json".into())], paid);
    let (_, err) = login_output(&env, &home);
    assert!(
        err.contains("New in your Impeccable. Say any of these to your agent:\n  Worlds       \"Give this app a look\"\n  Foundations  \"What is this app missing?\"\n"),
        "{err}"
    );
    let pro = String::from_utf8(impeccable(&env, &["pro"]).current_dir(&home).output().unwrap().stdout).unwrap();
    assert!(pro.starts_with("New in your Impeccable."), "{pro}");
    assert!(pro.contains("  login "), "{pro}");
    // A slow service never holds up the help: past the news read's short deadline it prints without the block.
    let gate = fake.hold("/cli/v1/setup");
    let started = std::time::Instant::now();
    let out = impeccable(&env, &["pro"]).current_dir(&home).output().unwrap();
    let waited = started.elapsed();
    gate.open();
    let pro = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success(), "{pro}");
    assert!(waited < std::time::Duration::from_secs(5), "pro waited {waited:?} on a stalled read");
    assert!(!pro.contains("New in your Impeccable"), "{pro}");
    assert!(pro.contains("  login "), "{pro}");

    fake.route("GET", "/cli/v1/setup", 200, vec![("content-type", "application/json".into())], SETUP);
    let (_, err) = login_output(&env, &home);
    assert!(!err.contains("New in your Impeccable"), "{err}");
}
