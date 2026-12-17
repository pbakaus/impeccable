//! Hidden rehearsal targets. `--local` or `--staging` before any verb points that run at a local account
//! service or at staging, in a home of its own (`~/.impeccable-local`, `~/.impeccable-staging`) with the file
//! credential store, so the person's own sign-in, `~/.impeccable`, keychain, Loop and coding-agent settings are
//! never read or changed. `try --local|--staging` starts a fresh person on that target: it starts over on the
//! service, wipes the target's home, makes a scratch project whose MCP server runs on the same target, opens the
//! browser at sign-in and starts Claude Code in the project. Neither appears in help.
use impeccable_common::Io;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

const STAGING_ACCOUNT: &str = "https://api.impeccable-staging.style";
const STAGING_START_OVER: &str = "https://app.impeccable-staging.style/app/login/start-over";
/// The record a running local stack leaves in the home folder: `accountUrl`, `startOverUrl`, `pid`.
const LOCAL_RECORD: &str = ".impeccable-local-stack.json";
const LOCAL_OVERRIDE: &str = "IMPECCABLE_LOCAL_ACCOUNT_URL";
/// Set by a target flag, so a later step knows the run is a rehearsal.
const MARKER: &str = "IMPECCABLE_TARGET";
const NO_LOCAL: &str = "No local Impeccable service is answering. Start one, or set IMPECCABLE_LOCAL_ACCOUNT_URL.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Local,
    Staging,
}

impl Target {
    fn from_flag(flag: &str) -> Option<Target> {
        match flag {
            "--local" => Some(Target::Local),
            "--staging" => Some(Target::Staging),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Target::Local => "local",
            Target::Staging => "staging",
        }
    }
}

/// A target with its account service and home.
#[derive(Debug)]
pub(crate) struct Resolved {
    target: Target,
    home: PathBuf,
    account: String,
    /// Local only: where starting over is asked for, from the stack's record.
    start_over: Option<String>,
}

fn user_home(env: &HashMap<String, String>) -> Option<PathBuf> {
    let (first, second) = if cfg!(windows) { ("USERPROFILE", "HOME") } else { ("HOME", "USERPROFILE") };
    env.get(first)
        .or_else(|| env.get(second))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// The target's home, always `<home>/.impeccable-<target>`: never a folder named by a variable.
fn target_home(target: Target, env: &HashMap<String, String>) -> Result<PathBuf, String> {
    user_home(env)
        .map(|h| h.join(format!(".impeccable-{}", target.name())))
        .ok_or_else(|| "Could not find your home folder.".to_string())
}

/// An http(s) URL on a loopback host with an explicit port and nothing else in its authority.
fn loopback_url(raw: &str) -> Option<url::Url> {
    let u = url::Url::parse(raw).ok()?;
    let ok = matches!(u.scheme(), "http" | "https")
        && impeccable_account::config::loopback_url(&u)
        && u.port().is_some()
        && u.username().is_empty()
        && u.password().is_none();
    ok.then_some(u)
}

/// A loopback account origin, as the service names its issuer.
fn loopback_origin(raw: &str) -> Option<String> {
    let origin = impeccable_account::config::normalize_origin(raw.trim())?;
    loopback_url(&origin).map(|_| origin)
}

pub(crate) fn resolve(target: Target, env: &HashMap<String, String>) -> Result<Resolved, String> {
    let home = target_home(target, env)?;
    if target == Target::Staging {
        return Ok(Resolved { target, home, account: STAGING_ACCOUNT.into(), start_over: None });
    }
    let record = user_home(env)
        .and_then(|h| std::fs::read(h.join(LOCAL_RECORD)).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let recorded = record.as_ref().and_then(|r| loopback_origin(r["accountUrl"].as_str()?));
    let account = match env.get(LOCAL_OVERRIDE).map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(raw) => loopback_origin(raw)
            .ok_or_else(|| format!("{LOCAL_OVERRIDE} must be a local address, such as http://api.localhost:8787."))?,
        None => recorded.clone().ok_or_else(|| NO_LOCAL.to_string())?,
    };
    if !issuer_answers(&account) {
        return Err(NO_LOCAL.into());
    }
    // Same stack, same port: the record's start-over page on any other port is another stack's.
    let port = url::Url::parse(&account).ok().and_then(|u| u.port());
    let start_over = (recorded.as_deref() == Some(account.as_str()))
        .then(|| record.as_ref()?["startOverUrl"].as_str().and_then(loopback_url).filter(|u| u.port() == port).map(String::from))
        .flatten();
    Ok(Resolved { target, home, account, start_over })
}

/// Whether `account` serves its authorization server document naming itself as the issuer.
fn issuer_answers(account: &str) -> bool {
    let agent = impeccable_account::http::loopback_agent(Duration::from_secs(3));
    let url = format!("{account}/.well-known/oauth-authorization-server");
    let Ok(resp) = agent.get(&url).set("accept", "application/json").call() else { return false };
    let Ok(body) = resp.into_string() else { return false };
    serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|v| v["issuer"].as_str().and_then(impeccable_account::config::normalize_origin))
        .as_deref()
        == Some(account)
}

/// What a target run sets: its account and home, the file credential store, and a home folder inside the
/// rehearsal's own (with every coding agent's settings folder there too), so nothing that reads or writes under the
/// person's home (agent settings, rule files, Loop's preferences, skills) reaches theirs.
fn target_env(r: &Resolved) -> Vec<(&'static str, String)> {
    let home = r.home.display().to_string();
    let agents = r.home.join("agents");
    let under = |name: &str| agents.join(name).display().to_string();
    vec![
        ("HOME", r.home.join("home").display().to_string()),
        ("IMPECCABLE_ACCOUNT_URL", r.account.clone()),
        ("IMPECCABLE_HOME", home),
        ("IMPECCABLE_CREDENTIAL_STORE", "file".into()),
        ("IMPECCABLE_NO_KEYCHAIN_PROMPT", "1".into()),
        (MARKER, r.target.name().into()),
        ("IMPECCABLE_AGENTS_HOME", under("journals")),
        ("CLAUDE_CONFIG_DIR", under("claude")),
        ("CODEX_HOME", under("codex")),
        ("COPILOT_HOME", under("copilot")),
        ("XDG_CONFIG_HOME", under("config")),
        // Loop's sockets are found under HOME; an explicit one from the person's environment would be their Loop's.
        ("IMPECCABLE_LOOP_DESIGNER_SOCK", String::new()),
    ]
}

/// Verbs that change this machine's own setup (skills in the agents' folders, the Loop app), which a target run
/// refuses rather than point at the rehearsal.
const MACHINE_VERBS: &[&str] = &["install", "update", "link", "skills", "loop", "setup"];

/// Applies a leading `--local` or `--staging`: strips it and sets the target's variables in `env` and, when
/// `process`, in this process's own environment, which credential reads and child processes use. Run before
/// anything else reads the environment. `Ok(false)` when there is no flag.
pub fn take_flag(args: &mut Vec<String>, env: &mut HashMap<String, String>, process: bool) -> Result<bool, String> {
    let Some(target) = args.first().and_then(|a| Target::from_flag(a)) else { return Ok(false) };
    args.remove(0);
    // Windows reads the profile folder, which the file credential store must sit inside, so a home of the
    // rehearsal's own can't be made there.
    if cfg!(windows) {
        return Err(format!("--{} works on macOS and Linux only.", target.name()));
    }
    if let Some(verb) = args.first().filter(|v| MACHINE_VERBS.contains(&v.as_str())) {
        return Err(format!("`{verb}` changes this machine's own setup, so it doesn't run with --{}.", target.name()));
    }
    if args.first().is_some_and(|v| v == "try") {
        return Err(format!("Run `impeccable try --{}` on its own.", target.name()));
    }
    let r = resolve(target, env)?;
    // A link in the rehearsal's home could lead anywhere, the person's own home included.
    if let Some(link) = first_link(&r.home) {
        return Err(format!(
            "{} holds a link ({}), which could lead outside it. Remove the folder, then run this again.",
            r.home.display(),
            link.display()
        ));
    }
    // A target sign-in is only a sign-in: login's setup steps would install skills and connect agents.
    if args.first().is_some_and(|v| v == "login") && !args.iter().any(|a| a == "--auth-only") {
        args.push("--auth-only".into());
    }
    for (k, v) in target_env(&r) {
        if process {
            std::env::set_var(k, &v);
        }
        env.insert(k.into(), v);
    }
    Ok(true)
}

/// The first link in `root` (itself included), symbolic or hard, read without following anything. Sockets the engine keeps there
/// (the browser relay's) are not links. A home too large to read in full counts as one, so it is refused rather than
/// half checked.
fn first_link(root: &Path) -> Option<PathBuf> {
    const MOST: usize = 50_000;
    let mut seen = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(path) = stack.pop() {
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if meta.is_dir() {
            let Ok(entries) = std::fs::read_dir(&path) else { return Some(path) };
            for e in entries.flatten() {
                seen += 1;
                if seen > MOST {
                    return Some(path);
                }
                stack.push(e.path());
            }
        } else if meta.file_type().is_symlink() || shared(&meta) {
            return Some(path);
        }
    }
    None
}

/// A file with more than one name (a hard link), which could be one of the person's own files under another name.
#[cfg(unix)]
fn shared(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    meta.is_file() && meta.nlink() > 1
}

#[cfg(not(unix))]
fn shared(_: &std::fs::Metadata) -> bool {
    false
}

/// `try --local|--staging`.
pub(crate) fn run(args: &[String], io: &mut Io) -> i32 {
    let target = match args {
        [flag] => Target::from_flag(flag),
        _ => None,
    };
    let Some(target) = target else {
        io.err("Usage: impeccable try (--local | --staging)\n");
        return 2;
    };
    if cfg!(windows) {
        io.err("impeccable try works on macOS and Linux only.\n");
        return 2;
    }
    if io.env.contains_key(MARKER) {
        io.err(&format!("Run `impeccable try --{}` on its own.\n", target.name()));
        return 2;
    }
    match start(target, io) {
        Ok(code) => code,
        Err(e) => {
            io.err(&format!("{e}\n"));
            1
        }
    }
}

fn start(target: Target, io: &mut Io) -> Result<i32, String> {
    let r = resolve(target, &io.env)?;
    // 1. Start over on the service: locally, ask the stack (it also wipes the local home); on staging, the page
    // that does it is opened in the browser. Nothing is touched here when the stack refuses.
    let (sign_in, login) = match target {
        Target::Local => {
            let url = r.start_over.as_deref().ok_or(
                "The running local service didn't record where to start over. Restart it, or unset IMPECCABLE_LOCAL_ACCOUNT_URL.",
            )?;
            start_over_local(url)?
        }
        Target::Staging => (STAGING_START_OVER.to_string(), None),
    };
    // 2. A fresh home for the target.
    wipe(&r, &io.env)?;
    // 3. The scratch project, its MCP server on the same target.
    let exe = std::env::current_exe().map_err(|e| format!("Couldn't find this impeccable: {e}"))?;
    let project = scratch_project(&r, &exe)?;
    match &login {
        Some(login) => io.out(&format!("Started over as {login}.\n")),
        None => io.out("Your Impeccable home for staging is fresh.\n"),
    }
    io.out(&format!("Scratch project: {}\n", project.display()));
    // 4. The browser at sign-in (or the staging start-over page).
    let opened = !io.env_truthy("IMPECCABLE_NO_BROWSER") && impeccable_account::open_browser(&sign_in);
    io.out(&format!("{} {sign_in}\n", if opened { "Opened" } else { "Open" }));
    // 5. Claude Code in the project.
    let explicit = io.env.get("IMPECCABLE_CLAUDE_BIN").filter(|s| !s.is_empty()).cloned();
    let agent_args = ["--mcp-config", ".mcp.json", "--strict-mcp-config"];
    if !io.stdin_is_tty && explicit.is_none() {
        io.out(&format!("Start your agent there: cd {} && claude {}\n", project.display(), agent_args.join(" ")));
        return Ok(0);
    }
    let mut cmd = std::process::Command::new(explicit.as_deref().unwrap_or("claude"));
    // The agent runs as the person's own, with their settings: only the project's MCP server is on the target,
    // and it applies the target itself. Giving the agent the target's variables would let hooks in the person's
    // real settings write there with a rehearsal's home.
    cmd.args(agent_args).current_dir(&project);
    match cmd.status() {
        Ok(status) => Ok(status.code().unwrap_or(1)),
        Err(_) => {
            io.out(&format!("Start your agent there: cd {} && claude {}\n", project.display(), agent_args.join(" ")));
            Ok(0)
        }
    }
}

/// `POST <startOverUrl>`: `200 {"url", "login"}` or an error in plain words.
fn start_over_local(url: &str) -> Result<(String, Option<String>), String> {
    let agent = impeccable_account::http::loopback_agent(Duration::from_secs(30));
    let resp = match agent.post(url).set("accept", "application/json").call() {
        Ok(resp) => resp,
        Err(ureq::Error::Status(_, resp)) => {
            let said = resp.into_string().ok()
                .and_then(|b| serde_json::from_str::<Value>(&b).ok())
                .and_then(|v| v["error"].as_str().map(String::from));
            return Err(format!("The local service didn't start over: {}", said.as_deref().unwrap_or("it gave no reason.")));
        }
        Err(_) => return Err(NO_LOCAL.into()),
    };
    let body: Value = resp.into_string().ok()
        .and_then(|b| serde_json::from_str(&b).ok())
        .ok_or("The local service's answer to starting over wasn't readable.")?;
    let sign_in = body["url"].as_str().and_then(loopback_url).ok_or("The local service's sign-in link isn't a local address.")?;
    Ok((sign_in.to_string(), body["login"].as_str().map(String::from)))
}

/// Removes the target's home. Only the fixed `~/.impeccable-<target>` folder, never a link, never `~/.impeccable`.
fn wipe(r: &Resolved, env: &HashMap<String, String>) -> Result<(), String> {
    let expected = target_home(r.target, env)?;
    let own = user_home(env).map(|h| h.join(".impeccable"));
    if r.home != expected || own.as_deref() == Some(r.home.as_path()) {
        return Err("Refused to wipe a folder that isn't the rehearsal's own home.".into());
    }
    // Moved aside under a name of this run's own first (a rename never follows a link), then checked, then removed:
    // what is removed is what was checked, whatever happens at the home's own name meanwhile.
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let aside = r.home.with_file_name(format!(".impeccable-{}.wiping-{}-{stamp}", r.target.name(), std::process::id()));
    match std::fs::rename(&r.home, &aside) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("Couldn't wipe {}: {e}", r.home.display())),
        Ok(()) => {}
    }
    let is_dir = std::fs::symlink_metadata(&aside).map(|m| m.is_dir()).unwrap_or(false);
    if !is_dir {
        let _ = std::fs::rename(&aside, &r.home);
        return Err(format!("{} isn't a folder, so it was left alone.", r.home.display()));
    }
    std::fs::remove_dir_all(&aside).map_err(|e| format!("Couldn't wipe {}: {e}", r.home.display()))
}

/// A new empty folder under the temporary folder, holding the MCP server entry for the target.
/// Locally, the server is pinned to the stack started over on: the record moves when another stack starts over.
fn scratch_project(r: &Resolved, exe: &Path) -> Result<PathBuf, String> {
    let target = r.target;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("impeccable-try-{}-{stamp}-{}", target.name(), std::process::id()));
    std::fs::create_dir(&dir).map_err(|e| format!("Couldn't make the scratch project: {e}"))?;
    let mut server = json!({
        "type": "stdio",
        "command": exe.display().to_string(),
        "args": [format!("--{}", target.name()), "mcp"],
    });
    if target == Target::Local {
        server["env"] = json!({ LOCAL_OVERRIDE: r.account });
    }
    let entry = json!({"mcpServers": {"impeccable": server}});
    std::fs::write(dir.join(".mcp.json"), format!("{}\n", serde_json::to_string_pretty(&entry).unwrap()))
        .map_err(|e| format!("Couldn't write the scratch project's MCP settings: {e}"))?;
    local_package(&dir, r, exe).map_err(|e| format!("Couldn't write the scratch project's impeccable: {e}"))?;
    Ok(dir)
}

/// The project's own `impeccable` package: `npx impeccable …` in the project runs it before any other, and it runs
/// this engine on the target. Nothing outside the project changes, so the agent and its hooks keep the person's own.
fn local_package(dir: &Path, r: &Resolved, exe: &Path) -> std::io::Result<()> {
    let version = format!("{}-{}", crate::VERSION, r.target.name());
    let package = dir.join("node_modules/impeccable");
    std::fs::create_dir_all(package.join("bin"))?;
    std::fs::create_dir_all(dir.join("node_modules/.bin"))?;
    let manifest = json!({"name": "impeccable", "version": version, "private": true, "bin": {"impeccable": "bin/impeccable"}});
    std::fs::write(package.join("package.json"), format!("{}\n", serde_json::to_string_pretty(&manifest).unwrap()))?;
    let project = json!({"name": format!("impeccable-try-{}", r.target.name()), "private": true, "dependencies": {"impeccable": version}});
    std::fs::write(dir.join("package.json"), format!("{}\n", serde_json::to_string_pretty(&project).unwrap()))?;
    let pin = (r.target == Target::Local).then_some(r.account.as_str());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let quote = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
        let mut script = String::from("#!/bin/sh\n# This project's impeccable: the rehearsal's engine, on its target.\n");
        if let Some(url) = pin {
            script.push_str(&format!("{LOCAL_OVERRIDE}={}\nexport {LOCAL_OVERRIDE}\n", quote(url)));
        }
        script.push_str(&format!("exec {} --{} \"$@\"\n", quote(&exe.display().to_string()), r.target.name()));
        let bin = package.join("bin/impeccable");
        std::fs::write(&bin, script)?;
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755))?;
        std::os::unix::fs::symlink("../impeccable/bin/impeccable", dir.join("node_modules/.bin/impeccable"))?;
    }
    #[cfg(windows)]
    {
        let mut script = String::from("@echo off\r\n");
        if let Some(url) = pin {
            script.push_str(&format!("set \"{LOCAL_OVERRIDE}={url}\"\r\n"));
        }
        script.push_str(&format!("\"{}\" --{} %*\r\n", exe.display(), r.target.name()));
        std::fs::write(dir.join("node_modules/.bin/impeccable.cmd"), &script)?;
        std::fs::write(package.join("bin/impeccable.cmd"), script)?;
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn flagged(args: &[&str], env: &[(&str, &str)]) -> (Result<bool, String>, Vec<String>, HashMap<String, String>) {
        let mut args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let mut env: HashMap<String, String> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let r = take_flag(&mut args, &mut env, false);
        (r, args, env)
    }

    #[test]
    fn a_target_flag_pins_its_home_the_file_store_and_the_agents_folders() {
        let (r, args, env) = flagged(
            &["--staging", "login"],
            &[("HOME", "/u/p"), ("IMPECCABLE_HOME", "/u/p/.impeccable"), ("IMPECCABLE_CREDENTIAL_STORE", "keychain"), ("CLAUDE_CONFIG_DIR", "/u/p/.claude-b")],
        );
        assert_eq!(r, Ok(true));
        // Catches: login's setup steps (skills, agent MCP entries, Loop) running for a rehearsal.
        assert_eq!(args, ["login", "--auth-only"]);
        assert_eq!(env["IMPECCABLE_HOME"], "/u/p/.impeccable-staging");
        assert_eq!(env["IMPECCABLE_ACCOUNT_URL"], STAGING_ACCOUNT);
        // Catches: a rehearsal sign-in landing in the keychain, whatever the person's own setting.
        assert_eq!(impeccable_account::store::chosen_backend(&env), Ok(impeccable_account::store::Backend::File));
        assert_eq!(env["IMPECCABLE_NO_KEYCHAIN_PROMPT"], "1");
        for k in ["HOME", "CLAUDE_CONFIG_DIR", "CODEX_HOME", "COPILOT_HOME", "XDG_CONFIG_HOME", "IMPECCABLE_AGENTS_HOME"] {
            assert!(env[k].starts_with("/u/p/.impeccable-staging/"), "{k}={}", env[k]);
        }
        // An isolated home, as the agent steps judge it.
        assert!(crate::install_sign_in::own_home(&env));
        // Catches: a flagged MCP server attaching to the person's own Loop (its state folder is found from HOME).
        assert!(impeccable_mcp::claims::loop_root(&env).unwrap().starts_with("/u/p/.impeccable-staging/"));
        assert_eq!(env["IMPECCABLE_LOOP_DESIGNER_SOCK"], "");
    }

    #[test]
    fn only_a_leading_flag_counts() {
        let (r, args, env) = flagged(&["detect", "--local"], &[("HOME", "/u/p")]);
        assert_eq!(r, Ok(false));
        assert_eq!(args, ["detect", "--local"]);
        assert!(!env.contains_key("IMPECCABLE_HOME"));
        let (r, _, _) = flagged(&["--staging", "login", "--auth-only"], &[("HOME", "/u/p")]);
        assert_eq!(r, Ok(true));
        let (r, _, _) = flagged(&["--staging"], &[]);
        assert!(r.is_err());
    }
}
