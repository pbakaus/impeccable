//! The hidden rehearsal targets (`--local`, `--staging`) and `try`, run as the real binary in a throwaway home
//! against a fake local service. Every run checks that the person's own Impeccable home and coding-agent settings
//! are byte for byte what they were.
#![cfg(unix)]
#[path = "../../account/tests/support/fake.rs"]
#[allow(dead_code)]
mod fake;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

const BIN: &str = env!("CARGO_BIN_EXE_impeccable");

struct Home {
    root: PathBuf,
}

impl Home {
    fn new(name: &str) -> Home {
        let root = std::env::temp_dir().join(format!("impeccable-try-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("tmp")).unwrap();
        let home = Home { root };
        // The person's own setup, which nothing here may change.
        for (path, body) in [
            (".impeccable/account/abc/state.json", "{\"signed_in\":true}"),
            (".impeccable/config.json", "{\"telemetry\":false}"),
            (".claude.json", "{\"mcpServers\":{}}"),
            (".claude/settings.json", "{}"),
            (".claude-b/settings.json", "{}"),
            (".codex/config.toml", "model = \"x\"\n"),
            // A rule file a signed-in boot's background refresh writes the account's choices into.
            (".gemini/GEMINI.md", "# Mine\n"),
            (".agents/skills/keep.md", "keep"),
            ("Library/Preferences/style.impeccable.loop.plist", "plist"),
        ] {
            home.write(path, body);
        }
        home
    }

    fn write(&self, rel: &str, body: &str) {
        let p = self.root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    }

    fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }

    /// Everything outside the rehearsal homes and the temporary folder.
    fn own(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut out = BTreeMap::new();
        fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                let rel = p.strip_prefix(root).unwrap().to_path_buf();
                let top = rel.components().next().unwrap().as_os_str().to_string_lossy().into_owned();
                if top == "tmp" || top.starts_with(".impeccable-local") || top.starts_with(".impeccable-staging") {
                    continue;
                }
                let m = std::fs::symlink_metadata(&p).unwrap();
                if m.is_dir() {
                    out.insert(rel.clone(), b"<dir>".to_vec());
                    walk(&p, root, out);
                } else {
                    out.insert(rel, std::fs::read(&p).unwrap_or_default());
                }
            }
        }
        walk(&self.root, &self.root, &mut out);
        out
    }

    fn run(&self, args: &[&str], extra: &[(&str, &str)]) -> Output {
        let mut cmd = Command::new(BIN);
        cmd.args(args)
            .env_clear()
            .env("HOME", &self.root)
            .env("PATH", "/usr/bin:/bin")
            .env("TMPDIR", self.tmp())
            .env("IMPECCABLE_NO_BROWSER", "1")
            .env("IMPECCABLE_TELEMETRY_CHANNEL", "test")
            .env("CI", "1")
            // The binary's own guard: no agent configuration under the test runner's real home.
            .env("IMPECCABLE_TEST_REAL_HOME", std::env::var("HOME").unwrap_or_default())
            .current_dir(&self.root);
        for (k, v) in extra {
            cmd.env(k, v);
        }
        cmd.output().unwrap()
    }

    fn scratch_projects(&self) -> Vec<PathBuf> {
        std::fs::read_dir(self.tmp()).unwrap().flatten().map(|e| e.path())
            .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("impeccable-try-")).collect()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[derive(Clone, Debug)]
struct Seen {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
}

/// A local service: its authorization server document names `issuer` (`http://api.localhost:<port>` unless
/// given), and `POST /_dev/start-over` answers `start_over` (status, body).
struct Service {
    port: u16,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Service {
    fn start(issuer: Option<String>, start_over: (u16, String)) -> Service {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let issuer = issuer.unwrap_or_else(|| format!("http://api.localhost:{port}"));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let mut parts = line.split_whitespace();
                let method = parts.next().unwrap_or_default().to_string();
                let path = parts.next().unwrap_or_default().to_string();
                let mut headers = Vec::new();
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                        break;
                    }
                    if let Some((k, v)) = h.split_once(':') {
                        headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
                    }
                }
                log.lock().unwrap().push(Seen { method: method.clone(), path: path.clone(), headers });
                let (status, body) = match (method.as_str(), path.as_str()) {
                    ("GET", "/.well-known/oauth-authorization-server") => (200, format!("{{\"issuer\":\"{issuer}\"}}")),
                    ("POST", "/_dev/start-over") => start_over.clone(),
                    _ => (404, "{}".to_string()),
                };
                let mut s = stream;
                let _ = write!(
                    s,
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Service { port, seen }
    }

    fn record(&self, home: &Home) {
        let p = self.port;
        home.write(
            ".impeccable-local-stack.json",
            &format!("{{\"accountUrl\":\"http://api.localhost:{p}\",\"startOverUrl\":\"http://app.localhost:{p}/_dev/start-over\",\"pid\":1}}"),
        );
    }

    fn start_overs(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().iter().filter(|s| s.method == "POST").cloned().collect()
    }
}

fn ok_start_over(port_hint: &str) -> (u16, String) {
    (200, format!("{{\"url\":\"http://app.localhost:{port_hint}/app/login\",\"login\":\"tester-7\"}}"))
}

/// A stand-in for Claude Code that writes down where and how it was started.
fn agent_stub(home: &Home) -> PathBuf {
    let stub = home.root.join("bin/claude-stub");
    std::fs::create_dir_all(stub.parent().unwrap()).unwrap();
    let log = home.root.join("tmp/agent.log");
    std::fs::write(&stub, format!("#!/bin/sh\n{{ pwd; echo \"$@\"; env; }} > '{}'\n", log.display())).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    stub
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn try_local_starts_over_wipes_only_its_own_home_and_opens_the_agent_on_the_target() {
    let home = Home::new("local-ok");
    let service = Service::start(None, ok_start_over("1"));
    service.record(&home);
    home.write(".impeccable-local/account/old/state.json", "{\"signed_in\":true}");
    let stub = agent_stub(&home);
    let before = home.own();
    let out = home.run(&["try", "--local"], &[("IMPECCABLE_CLAUDE_BIN", stub.to_str().unwrap())]);
    assert_eq!(out.status.code(), Some(0), "{}{}", text(&out.stdout), text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.contains("Started over as tester-7."), "{stdout}");
    assert!(stdout.contains("Open http://app.localhost:1/app/login"), "{stdout}");

    // Catches: a reset sent as a browser would send it, or with a body.
    let posts = service.start_overs();
    assert_eq!(posts.len(), 1, "{posts:?}");
    let has = |k: &str| posts[0].headers.iter().find(|(h, _)| h == k).map(|(_, v)| v.clone());
    assert_eq!(has("accept").as_deref(), Some("application/json"));
    assert_eq!(has("origin"), None);
    assert!(has("content-length").is_none_or(|v| v == "0"), "{posts:?}");

    // Catches: the old rehearsal sign-in surviving a start over.
    assert!(!home.root.join(".impeccable-local").exists());
    // Catches: the person's own home or agent settings touched.
    assert_eq!(home.own(), before);

    let projects = home.scratch_projects();
    assert_eq!(projects.len(), 1);
    let mcp: serde_json::Value = serde_json::from_slice(&std::fs::read(projects[0].join(".mcp.json")).unwrap()).unwrap();
    let entry = &mcp["mcpServers"]["impeccable"];
    assert_eq!(entry["args"], serde_json::json!(["--local", "mcp"]));
    assert_eq!(entry["command"].as_str().map(PathBuf::from), Some(PathBuf::from(BIN).canonicalize().unwrap()));
    // Catches: the scratch project's server following the record to another stack that starts over later.
    assert_eq!(entry["env"], serde_json::json!({"IMPECCABLE_LOCAL_ACCOUNT_URL": format!("http://api.localhost:{}", service.port)}));

    // The project's own impeccable (what `npx impeccable` there runs) is on the target, pinned to this stack.
    let shim = projects[0].join("node_modules/.bin/impeccable");
    let package: serde_json::Value = serde_json::from_slice(&std::fs::read(projects[0].join("package.json")).unwrap()).unwrap();
    let installed: serde_json::Value =
        serde_json::from_slice(&std::fs::read(projects[0].join("node_modules/impeccable/package.json")).unwrap()).unwrap();
    // Catches: npx passing over the project's copy, which it uses only when the project depends on that version.
    assert_eq!(package["dependencies"]["impeccable"], installed["version"]);
    std::fs::remove_file(home.root.join(".impeccable-local-stack.json")).unwrap();
    let shim_run = |args: &[&str]| {
        Command::new(&shim).args(args).env_clear().env("HOME", &home.root).env("PATH", "/usr/bin:/bin").env("CI", "1")
            .current_dir(&projects[0]).output().unwrap()
    };
    // Catches: the copy running on production (install would run) or losing the stack once the record moves.
    let out = shim_run(&["install"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("doesn't run with --local"), "{}", text(&out.stderr));
    let out = shim_run(&["whoami"]);
    assert!(text(&out.stderr).contains("Not signed in"), "{}", text(&out.stderr));
    assert_eq!(home.own(), before);

    // Catches: the agent started elsewhere, without the project's MCP server alone, or carrying the target's
    // variables into the person's own agent (whose hooks would then write with a rehearsal home).
    let log = std::fs::read_to_string(home.tmp().join("agent.log")).unwrap();
    let mut lines = log.lines();
    assert_eq!(Path::new(lines.next().unwrap()).canonicalize().unwrap(), projects[0].canonicalize().unwrap());
    assert_eq!(lines.next().unwrap(), "--mcp-config .mcp.json --strict-mcp-config");
    for var in ["IMPECCABLE_HOME=", "IMPECCABLE_ACCOUNT_URL=", "CLAUDE_CONFIG_DIR=", "CODEX_HOME=", "IMPECCABLE_TARGET="] {
        assert!(!log.contains(&format!("\n{var}")), "{var} in {log}");
    }
}

#[test]
fn a_refused_start_over_changes_nothing() {
    let home = Home::new("local-refused");
    let service = Service::start(None, (409, "{\"error\":\"Someone else is starting over.\"}".into()));
    service.record(&home);
    home.write(".impeccable-local/keep", "k");
    let before = home.own();
    let out = home.run(&["try", "--local"], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("Someone else is starting over."), "{}", text(&out.stderr));
    // Catches: the home wiped or a project made before the service agreed.
    assert!(home.root.join(".impeccable-local/keep").exists());
    assert!(home.scratch_projects().is_empty());
    assert_eq!(home.own(), before);
}

#[test]
fn a_local_target_needs_a_service_that_names_itself() {
    // No record.
    let home = Home::new("local-none");
    let out = home.run(&["try", "--local"], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("No local Impeccable service is answering"), "{}", text(&out.stderr));
    let out = home.run(&["--local", "whoami"], &[]);
    assert_eq!(out.status.code(), Some(2));

    // Catches: trusting a record whose service answers as another issuer (a stale record, another stack).
    let home = Home::new("local-other-issuer");
    let service = Service::start(Some("http://api.localhost:1".into()), ok_start_over("1"));
    service.record(&home);
    let out = home.run(&["try", "--local"], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(service.start_overs().is_empty());

    // Catches: a start-over page on another port (another stack's) trusted with this one's record.
    let home = Home::new("local-other-port");
    let service = Service::start(None, ok_start_over("1"));
    home.write(
        ".impeccable-local-stack.json",
        &format!("{{\"accountUrl\":\"http://api.localhost:{}\",\"startOverUrl\":\"http://app.localhost:1/_dev/start-over\",\"pid\":1}}", service.port),
    );
    let out = home.run(&["try", "--local"], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("didn't record where to start over"), "{}", text(&out.stderr));

    // Catches: a record pointing anywhere but this machine.
    let home = Home::new("local-remote");
    home.write(
        ".impeccable-local-stack.json",
        "{\"accountUrl\":\"https://api.impeccable.style\",\"startOverUrl\":\"https://example.com/x\",\"pid\":1}",
    );
    let out = home.run(&["try", "--local"], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("No local Impeccable service is answering"));

    // Catches: an override naming a non-local address.
    let out = home.run(&["--local", "whoami"], &[("IMPECCABLE_LOCAL_ACCOUNT_URL", "https://api.impeccable.style")]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("must be a local address"), "{}", text(&out.stderr));
}

#[test]
fn an_override_without_its_stacks_record_cant_start_over() {
    let home = Home::new("local-override");
    let service = Service::start(None, ok_start_over("1"));
    let url = format!("http://api.localhost:{}", service.port);
    let out = home.run(&["try", "--local"], &[("IMPECCABLE_LOCAL_ACCOUNT_URL", &url)]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("didn't record where to start over"), "{}", text(&out.stderr));
    assert!(service.start_overs().is_empty());
    // The flag alone works with it.
    let out = home.run(&["--local", "whoami"], &[("IMPECCABLE_LOCAL_ACCOUNT_URL", &url)]);
    assert_eq!(out.status.code(), Some(4), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("Not signed in"), "{}", text(&out.stderr));
}

#[test]
fn try_staging_only_opens_the_start_over_page() {
    let home = Home::new("staging");
    home.write(".impeccable-staging/account/old/state.json", "{}");
    let before = home.own();
    let out = home.run(&["try", "--staging"], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.contains("Open https://app.impeccable-staging.style/app/login/start-over"), "{stdout}");
    // Not a terminal and no agent named: the command to start it, not a start.
    assert!(stdout.contains("Start your agent there: cd "), "{stdout}");
    assert!(!home.root.join(".impeccable-staging").exists());
    assert_eq!(home.own(), before);
    let projects = home.scratch_projects();
    let mcp = std::fs::read_to_string(projects[0].join(".mcp.json")).unwrap();
    assert!(mcp.contains("\"--staging\""), "{mcp}");
    let out = Command::new(projects[0].join("node_modules/.bin/impeccable")).arg("install").env_clear()
        .env("HOME", &home.root).env("PATH", "/usr/bin:/bin").output().unwrap();
    assert!(text(&out.stderr).contains("doesn't run with --staging"), "{}", text(&out.stderr));
}

#[test]
fn the_wipe_never_follows_a_link() {
    let home = Home::new("staging-link");
    home.write("elsewhere/precious", "p");
    std::os::unix::fs::symlink(home.root.join("elsewhere"), home.root.join(".impeccable-staging")).unwrap();
    let out = home.run(&["try", "--staging"], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(home.root.join("elsewhere/precious").exists());
}

#[test]
fn a_target_home_that_is_a_link_is_refused() {
    let home = Home::new("flag-link");
    std::os::unix::fs::symlink(home.root.join(".impeccable"), home.root.join(".impeccable-staging")).unwrap();
    let before = home.own();
    // Catches: a flagged run writing its account folder, lock and state through the link into the person's home.
    for args in [&["--staging", "logout"][..], &["--staging", "whoami"], &["--staging", "mcp"]] {
        let out = home.run(args, &[]);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(text(&out.stderr).contains("holds a link"), "{}", text(&out.stderr));
    }
    assert_eq!(home.own(), before);

    // The browser relay's socket (or any other special file) in a rehearsal home is not a link: the next flagged run goes ahead.
    let home = Home::new("flag-socket");
    let relay = home.root.join(".impeccable-staging/browser");
    std::fs::create_dir_all(&relay).unwrap();
    // A named pipe stands in for the socket: a socket's path can't be this long.
    assert!(Command::new("/usr/bin/mkfifo").arg(relay.join("host.sock")).status().unwrap().success());
    let out = home.run(&["--staging", "whoami"], &[]);
    assert_eq!(out.status.code(), Some(4), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("Not signed in"), "{}", text(&out.stderr));

    // Catches: a hard link in the rehearsal home giving a flagged run one of the person's own files to read.
    let home = Home::new("flag-hard-link");
    let account = home.root.join(".impeccable-staging/account/x");
    std::fs::create_dir_all(&account).unwrap();
    std::fs::hard_link(home.root.join(".impeccable/account/abc/state.json"), account.join("state.json")).unwrap();
    let out = home.run(&["--staging", "whoami"], &[]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("holds a link"), "{}", text(&out.stderr));

    // Catches: a link inside a plain rehearsal home (its home folder, an agent's settings folder) leading out.
    for inner in ["home", "agents/claude", "home/.gemini"] {
        let home = Home::new("flag-inner-link");
        let link = home.root.join(".impeccable-staging").join(inner);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&home.root, &link).unwrap();
        let before = home.own();
        let out = home.run(&["--staging", "whoami"], &[]);
        assert_eq!(out.status.code(), Some(2), "{inner}");
        assert!(text(&out.stderr).contains("holds a link"), "{inner}: {}", text(&out.stderr));
        assert_eq!(home.own(), before);
    }
}

#[test]
fn a_target_run_keeps_to_its_own_home() {
    let home = Home::new("flag");
    let before = home.own();
    // Catches: a target run installing skills or the Loop app into the person's machine.
    for verb in ["install", "update", "link", "loop", "setup", "skills"] {
        let out = home.run(&["--staging", verb], &[]);
        assert_eq!(out.status.code(), Some(2), "{verb}");
        assert!(text(&out.stderr).contains("doesn't run with --staging"), "{verb}: {}", text(&out.stderr));
    }
    // The person's own variables never steer a target run.
    let out = home.run(
        &["--staging", "logout"],
        &[("IMPECCABLE_HOME", home.root.join(".impeccable").to_str().unwrap()), ("CLAUDE_CONFIG_DIR", home.root.join(".claude-b").to_str().unwrap())],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(home.own(), before);
    // Catches: try nested under a flag, where the agent would inherit the target's settings folders.
    let out = home.run(&["--staging", "try", "--staging"], &[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(home.scratch_projects().is_empty());
}

#[test]
fn a_flagged_login_signs_in_to_the_target_only() {
    let home = Home::new("flag-login");
    let service = Service::start(None, ok_start_over("1"));
    service.record(&home);
    let before = home.own();
    let out = home.run(&["--local", "login", "--no-browser"], &[("IMPECCABLE_HOME", home.root.join(".impeccable").to_str().unwrap())]);
    let said = format!("{}{}", text(&out.stdout), text(&out.stderr));
    // Catches: the flag stripped but the run still aimed at production (or at the person's own home).
    // The flag's own check of the service is one read of its document; login's discovery is the second.
    let reads = service.seen.lock().unwrap().iter().filter(|s| s.path == "/.well-known/oauth-authorization-server").count();
    assert!(reads >= 2, "{reads} reads: {said}");
    assert!(said.contains("Sign-in failed"), "{said}");
    // Catches: login's setup (skills, agent MCP entries, Loop) running for a rehearsal.
    assert_eq!(home.own(), before, "{said}");
}

#[test]
fn a_flagged_mcp_server_keeps_to_the_targets_home() {
    let home = Home::new("flag-mcp");
    let before = home.own();
    let mut child = Command::new(BIN)
        .args(["--staging", "mcp"])
        .env_clear()
        .env("HOME", &home.root)
        .env("PATH", "/usr/bin:/bin")
        .env("CI", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-06-18","capabilities":{{}},"clientInfo":{{"name":"t","version":"1"}}}}}}"#).unwrap();
    let mut first = String::new();
    BufReader::new(child.stdout.as_mut().unwrap()).read_line(&mut first).unwrap();
    assert!(first.contains("\"serverInfo\""), "{first}");
    // Catches: the server's session record (or anything else) written to the person's own home.
    let running = home.root.join(".impeccable-staging/running");
    assert!(std::fs::read_dir(&running).map(|d| d.count()).unwrap_or(0) > 0, "no record under {}", running.display());
    assert_eq!(home.own(), before);
    drop(stdin);
    child.wait().unwrap();
    assert_eq!(home.own(), before);
}

#[test]
fn a_full_local_sign_in_with_background_work_on_lands_only_in_the_targets_home() {
    let home = Home::new("flag-signin");
    let service = fake::Fake::start();
    // Someone whose own Claude Code and Codex settings live in moved folders, as many do.
    let own_vars = [
        ("IMPECCABLE_HOME", home.root.join(".impeccable")),
        ("CLAUDE_CONFIG_DIR", home.root.join(".claude-b")),
        ("CODEX_HOME", home.root.join(".codex")),
    ];
    let before = home.own();
    let run = |args: &[&str]| {
        let mut cmd = Command::new(BIN);
        cmd.args(args)
            .env_clear()
            .env("HOME", &home.root)
            .env("PATH", "/usr/bin:/bin")
            .env("TMPDIR", home.tmp())
            .env("IMPECCABLE_LOCAL_ACCOUNT_URL", &service.url)
            .env("IMPECCABLE_TELEMETRY_CHANNEL", "test")
            // What only a release build does at a run's start (tidying engines in the home), switched on here.
            .env("IMPECCABLE_FORCE_ENGINE_CONSOLIDATION", "1")
            .env("IMPECCABLE_TEST_REAL_HOME", std::env::var("HOME").unwrap_or_default())
            .current_dir(&home.root)
            .stdin(std::process::Stdio::null());
        for (k, v) in &own_vars {
            cmd.env(k, v);
        }
        cmd
    };
    // No CI: the detached workers a real run starts are on.
    let mut child = run(&["--local", "login", "--no-browser"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
    fake::browser(url.trim());
    let done = child.wait_with_output().unwrap();
    assert!(done.status.success(), "{}", text(&done.stderr));

    // Catches: the sign-in kept anywhere but the target's home, or in the keychain.
    let accounts = home.root.join(".impeccable-local/account");
    let dir = std::fs::read_dir(&accounts).unwrap().flatten().next().unwrap().path();
    let state: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("state.json")).unwrap()).unwrap();
    assert_eq!(state["backend"], "file", "{state}");
    assert_eq!(state["signed_in"], true, "{state}");

    let out = run(&["--local", "whoami", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["signed_in"], true, "{v}");
    let out = run(&["--local", "context"]).output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    // Catches: the rehearsal account's How we build choices written into the person's own Gemini rule file
    // (built from HOME).
    service.route("GET", "/cli/v1/agents", 200, vec![], r#"{"rev":1,"team":null,"me":["taste"]}"#);
    let out = run(&["--local", "switches-refresh"]).output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(home.own(), before, "{}", text(&out.stderr));
    let rehearsal_gemini = home.root.join(".impeccable-local/home/.gemini/GEMINI.md");
    assert!(!rehearsal_gemini.exists() || std::fs::read_to_string(&rehearsal_gemini).unwrap().contains("taste"));

    // Workers the runs started finish in the background; give them time, then nothing of the person's own changed.
    std::thread::sleep(std::time::Duration::from_secs(4));
    assert_eq!(home.own(), before);
    // A fresh start: the target's home gone reads as signed out, not an error.
    std::fs::remove_dir_all(home.root.join(".impeccable-local")).unwrap();
    let out = run(&["--local", "whoami", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["signed_in"], false, "{v}");
    std::thread::sleep(std::time::Duration::from_secs(2));
    assert_eq!(home.own(), before);
}

#[test]
fn help_never_names_the_rehearsal_targets() {
    let home = Home::new("help");
    for args in [&["--help"][..], &["help"], &[]] {
        let out = home.run(args, &[]);
        let said = format!("{}{}", text(&out.stdout), text(&out.stderr));
        for word in ["--local", "--staging", " try "] {
            assert!(!said.contains(word), "{args:?} names {word}: {said}");
        }
    }
}
