//! Which agents are connected right now (REN-2124). Each agent session runs one `impeccable mcp`, which lives exactly
//! as long as the session: at `initialize` it writes a record under `<IMPECCABLE_HOME>/running/`, and it removes it
//! when it ends. A record whose process is gone, or whose pid now belongs to a process started at another time, is a
//! session that crashed; the reader drops it. Nothing expires on a timer and nothing leaves the machine: Loop reads
//! `impeccable agents running --json` and forwards its own summary.
//!
//! Agents without the MCP entry are found by a process scan and listed as seen, not connected.
use impeccable_common::Io;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The harness executables the scan recognizes, by the base name of the program or of the script node runs.
const HARNESSES: &[(&str, &str)] = &[
    ("claude", "claude-code"),
    ("codex", "codex"),
    ("copilot", "copilot"),
    ("pi", "pi"),
    ("cursor-agent", "cursor"),
    ("antigravity", "antigravity"),
    // The Antigravity CLI runs as `agy`; the app's own process is `Antigravity` (pristine-live, REN-2916).
    ("agy", "antigravity"),
    ("gemini", "gemini-cli"),
    ("opencode", "opencode"),
];
/// The harnesses presence can see running, as (executable, harness): for `impeccable harnesses --catalog` (REN-3043).
pub fn harnesses_seen() -> &'static [(&'static str, &'static str)] {
    HARNESSES
}
/// Programs between a harness and its MCP server (`npx impeccable mcp`, a shell): skipped to find the harness.
const LAUNCHERS: &[&str] = &["node", "npm", "npx", "sh", "bash", "zsh", "dash", "impeccable", "env", "bun", "bunx"];

/// One running process: its parent, its start time (as `ps` gives it, so a reused pid differs) and its arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub start: String,
    pub args: Vec<String>,
}

/// Every process on the machine, from one `ps`. Empty where there is none (Windows: no presence there yet).
pub fn snapshot() -> HashMap<u32, Proc> {
    let out = std::process::Command::new("ps")
        .args(["-A", "-o", "pid=,ppid=,lstart=,args="])
        .env("LC_ALL", "C")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    match out {
        Ok(o) if o.status.success() => parse_ps(&String::from_utf8_lossy(&o.stdout)),
        _ => HashMap::new(),
    }
}

/// `ps -o pid=,ppid=,lstart=,args=` lines: two numbers, a five-word start time (`Mon Nov 16 21:50:00 2026`), then
/// the arguments.
pub fn parse_ps(text: &str) -> HashMap<u32, Proc> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let (Some(pid), Some(ppid)) = (words.next().and_then(|w| w.parse().ok()), words.next().and_then(|w| w.parse().ok())) else {
            continue;
        };
        let start: Vec<&str> = words.by_ref().take(5).collect();
        if start.len() != 5 {
            continue;
        }
        out.insert(pid, Proc { pid, ppid, start: start.join(" "), args: words.map(str::to_string).collect() });
    }
    out
}

fn base(arg: &str) -> &str {
    arg.rsplit(['/', '\\']).next().unwrap_or(arg)
}

/// The harness a process is (presence's names), for the inbox claim.
pub fn harness_name(p: &Proc) -> Option<&'static str> {
    harness_of(p)
}

/// Cursor.app's two long-lived owning processes (each serving many chats):
/// (a) Agents window: `.../Cursor.app/Contents/Resources/app/resources/helpers/node` running
///     `.../cursor-agent-host/dist/agent-host-daemon/dist/bin/daemon.cjs`
/// (b) Editor windows: `.../Cursor.app/Contents/Frameworks/Cursor Helper (Plugin).app/Contents/MacOS/Cursor Helper (Plugin)`
const CURSOR_AGENT_HOST_NODE_SUFFIX: &str = "/Cursor.app/Contents/Resources/app/resources/helpers/node";
const CURSOR_AGENT_DAEMON_SUFFIX: &str = "cursor-agent-host/dist/agent-host-daemon/dist/bin/daemon.cjs";
const CURSOR_PLUGIN_HELPER_SUFFIX: &str =
    "/Cursor.app/Contents/Frameworks/Cursor Helper (Plugin).app/Contents/MacOS/Cursor Helper (Plugin)";
/// Upper bound when reading Loop's `cursor-<session>.json` hook records.
const LOOP_RECORD_MAX: u64 = 64 * 1024;

/// True when `args` (from `ps`, whitespace-split) is one of Cursor.app's two chat-owning
/// processes: its agent-host daemon node or its Plugin extension host.
/// Matched by path suffix so any install location works; never matches plain `node`, other
/// `helpers/node` scripts, Renderer/GPU helpers, or commands merely passing a Cursor path.
pub(crate) fn is_cursor_app_process(args: &[String]) -> bool {
    if args.is_empty() {
        return false;
    }
    let cmd = args.join(" ");
    let valid_path_prefix = |prefix: &str| {
        prefix.is_empty() || (prefix.starts_with('/') && !prefix.contains(" /") && !prefix.contains(" -"))
    };
    let at_boundary = |rest: &str| rest.is_empty() || rest.starts_with(' ');

    if let Some(pos) = cmd.find(CURSOR_AGENT_HOST_NODE_SUFFIX) {
        let prefix = &cmd[..pos];
        let rest = &cmd[pos + CURSOR_AGENT_HOST_NODE_SUFFIX.len()..];
        if valid_path_prefix(prefix) && rest.starts_with(' ') {
            if let Some(dpos) = rest.find(CURSOR_AGENT_DAEMON_SUFFIX) {
                let before = &rest[..dpos];
                let after = &rest[dpos + CURSOR_AGENT_DAEMON_SUFFIX.len()..];
                if (before.ends_with('/') || before.ends_with(' ')) && at_boundary(after) {
                    return true;
                }
            }
        }
    }
    if let Some(pos) = cmd.find(CURSOR_PLUGIN_HELPER_SUFFIX) {
        let prefix = &cmd[..pos];
        let rest = &cmd[pos + CURSOR_PLUGIN_HELPER_SUFFIX.len()..];
        if valid_path_prefix(prefix) && at_boundary(rest) {
            return true;
        }
    }
    false
}

/// The harness a process is, from its program or (for `node <script>`) its script.
/// Single-session CLI harnesses only: Cursor.app's shared host processes serve many chats and
/// are joined through Loop's open `cursor-<session>.json` records instead of listed bare.
fn harness_of(p: &Proc) -> Option<&'static str> {
    let program = base(p.args.first()?);
    let named = |n: &str| HARNESSES.iter().find(|(exe, _)| *exe == n).map(|(_, h)| *h);
    named(program).or_else(|| if program == "node" { named(base(p.args.get(1)?)) } else { None })
}

/// The first ancestor of `pid` that isn't a launcher: the harness that started this MCP server or designer.
pub fn harness_process(procs: &HashMap<u32, Proc>, pid: u32) -> Option<&Proc> {
    let mut at = procs.get(&procs.get(&pid)?.ppid)?;
    for _ in 0..8 {
        if harness_of(at).is_some() || is_cursor_app_process(&at.args) || !LAUNCHERS.contains(&base(at.args.first()?)) {
            return Some(at);
        }
        at = procs.get(&at.ppid)?;
    }
    None
}

/// The session's name as the harness was started with it (Claude Code's `--name` / `-n`).
/// `ps` gives the arguments split at spaces, so a quoted name reads as the words up to the next option.
pub fn session_name(p: &Proc) -> Option<String> {
    let at = p.args.iter().position(|a| a == "--name" || a == "-n")?;
    let words: Vec<&str> = p.args[at + 1..].iter().map(String::as_str).take_while(|w| !w.starts_with('-')).collect();
    clean(&words.join(" "))
}

/// A name as it may be saved and shown: no control characters (a newline or an escape would reach Loop and the
/// terminal), at most 40 characters, never blank.
fn clean(name: &str) -> Option<String> {
    let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
    (!name.trim().is_empty()).then_some(name)
}

pub fn dir(env: &HashMap<String, String>) -> Option<PathBuf> {
    // Not `agents/`: that holds the agents engine's install journals.
    Some(impeccable_account::config::impeccable_home(env)?.join("running"))
}

/// This session's record, written at `initialize` and again when the session first names itself. It is removed when
/// the returned guard drops (the process ending); a crash leaves it for the reader to drop.
pub struct Presence {
    file: PathBuf,
    record: Value,
}

impl Presence {
    pub fn start(env: &HashMap<String, String>, harness: &str, cwd: &Path) -> Option<Presence> {
        let procs = snapshot();
        let me = procs.get(&std::process::id())?;
        let parent = harness_process(&procs, me.pid);
        let repo = impeccable_account::repo::repo_key(&cwd.display().to_string(), env);
        let record = json!({
            "v": 1,
            "pid": me.pid,
            "start": me.start,
            "parent": parent.map(|p| json!({ "pid": p.pid, "start": p.start })),
            "harness": harness,
            "session": parent.and_then(session_name),
            "from": null,
            "cwd": cwd.display().to_string(),
            "repo": repo.map(|(key, label)| json!({ "key": key, "label": label })),
            "since": now(),
        });
        let dir = dir(env)?;
        let presence = Presence { file: dir.join(format!("{}.json", me.pid)), record };
        presence.save(&dir).then_some(presence)
    }

    /// The session's own name: the first a Needs-you call gives, which outranks every other and is kept.
    pub fn named(&mut self, from: &str) {
        let Some(from) = clean(from) else { return };
        if !self.record["from"].is_null() {
            return;
        }
        self.record["from"] = json!(from);
        if let Some(dir) = self.file.parent().map(Path::to_path_buf) {
            self.save(&dir);
        }
    }

    fn save(&self, dir: &Path) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
            if std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).is_err() {
                return false;
            }
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
        let staged = self.file.with_extension("json.new");
        let written = std::fs::write(&staged, self.record.to_string()).is_ok();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o600));
        }
        written && std::fs::rename(&staged, &self.file).is_ok()
    }
}

impl Drop for Presence {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The name Loop shows: the session's own (`from`), else the harness's session name, else the repository and harness.
fn display_name(r: &Value) -> String {
    let text = |k: &str| r[k].as_str().and_then(clean);
    let harness = r["harness"].as_str().unwrap_or("agent");
    text("from").or_else(|| text("session")).unwrap_or_else(|| match r["repo"]["label"].as_str() {
        Some(label) => format!("{label} · {harness}"),
        None => harness.to_string(),
    })
}

/// Format a Unix epoch second as `LC_ALL=C ps -o lstart=` in local time with spaces collapsed
/// (`"Mon Nov 16 09:00:00 2026"`), matching [`parse_ps`] and Loop's `RunningAgents.joined`.
#[cfg(unix)]
fn format_lstart_local(epoch_secs: i64) -> Option<String> {
    const WDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let t = libc::time_t::try_from(epoch_secs).ok()?;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let res = unsafe { libc::localtime_r(&t, &mut tm) };
    if res.is_null() {
        return None;
    }
    let wday = WDAYS.get(usize::try_from(tm.tm_wday).ok()?)?;
    let mon = MONS.get(usize::try_from(tm.tm_mon).ok()?)?;
    let year = i64::from(tm.tm_year) + 1900;
    Some(format!("{wday} {mon} {} {:02}:{:02}:{:02} {year}", tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec))
}

#[cfg(not(unix))]
fn format_lstart_local(_epoch_secs: i64) -> Option<String> {
    None
}

/// Read open Cursor.app chat records written by Loop (`cursor-<session>.json`, `host: "cursor-app"`).
/// Read-only: Loop owns these files, so dead or closed records are ignored rather than removed.
fn read_cursor_app_records(loop_dir: Option<&Path>) -> Vec<Value> {
    let mut entries: Vec<PathBuf> = loop_dir
        .and_then(|d| std::fs::read_dir(d).ok())
        .map(|it| {
            it.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("cursor-") && n.ends_with(".json"))
                })
                .collect()
        })
        .unwrap_or_default();
    entries.sort();
    entries
        .into_iter()
        .filter_map(|path| {
            let meta = std::fs::symlink_metadata(&path).ok()?;
            if !meta.file_type().is_file() || meta.len() > LOOP_RECORD_MAX {
                return None;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if meta.uid() != unsafe { libc::getuid() } {
                    return None;
                }
            }
            let r: Value = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
            (r["host"].as_str() == Some("cursor-app")
                && r["harness"].as_str() == Some("cursor")
                && r["phase"].as_str() == Some("open"))
            .then_some(r)
        })
        .collect()
}

/// Every agent: each live record as connected, then each harness process with none as seen, not connected. Dead
/// records are removed. The records are read before `procs` takes its snapshot, so a session that starts in between
/// is in the snapshot and its record is never taken for a dead one.
pub fn agents(dir: Option<&Path>, procs: impl FnOnce() -> HashMap<u32, Proc>) -> Vec<Value> {
    agents_with_loop(dir, None, &HashMap::new(), procs)
}

/// Like [`agents`], and also joins Cursor.app chats recorded by Loop (`cursor-<session>.json` with
/// `host: "cursor-app"`, `phase: "open"`) against live Cursor.app host processes and Cursor.app's shared
/// `cursor-vscode` MCP process.
pub(crate) fn agents_with_loop(
    dir: Option<&Path>,
    loop_dir: Option<&Path>,
    env: &HashMap<String, String>,
    procs: impl FnOnce() -> HashMap<u32, Proc>,
) -> Vec<Value> {
    let mut out = Vec::new();
    let mut entries: Vec<PathBuf> = dir
        .and_then(|d| std::fs::read_dir(d).ok())
        .map(|it| it.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect())
        .unwrap_or_default();
    entries.sort();
    let records: Vec<(PathBuf, Value)> = entries
        .into_iter()
        .filter_map(|path| std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).map(|r| (path, r)))
        .collect();
    let cursor_app_records = read_cursor_app_records(loop_dir);
    let procs = procs();
    // No process list (ps failed): nothing can be told dead, so nothing is removed or listed.
    if procs.is_empty() {
        return out;
    }
    let mut parents = Vec::new();
    let mut cursor_app_mcp_alive = false;
    for (path, r) in records {
        let pid = r["pid"].as_u64().unwrap_or(0) as u32;
        let alive = procs.get(&pid).is_some_and(|p| Some(p.start.as_str()) == r["start"].as_str());
        if !alive {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        if r["harness"].as_str() == Some("cursor-vscode") {
            cursor_app_mcp_alive = true;
        }
        if let Some(p) = r["parent"]["pid"].as_u64() {
            parents.push(p as u32);
        }
        out.push(json!({
            "key": format!("{pid}@{}", r["start"].as_str().unwrap_or("")),
            "name": display_name(&r),
            "harness": r["harness"],
            "repo": r["repo"],
            "cwd": r["cwd"],
            "pid": pid,
            "parent": r["parent"],
            "since": r["since"],
            "connected": true,
        }));
    }
    let mut cursor_app_emitted = false;
    let mut seen_cursor_sessions = std::collections::HashSet::new();
    let mut repos_by_cwd: HashMap<String, Option<(String, Option<String>)>> = HashMap::new();
    for r in cursor_app_records {
        let Some(session) = r["session"].as_str().filter(|s| !s.is_empty() && !s.chars().any(char::is_control)) else {
            continue;
        };
        let Some(pid) = r["pid"].as_u64().and_then(|p| u32::try_from(p).ok()).filter(|&p| p > 0) else {
            continue;
        };
        let Some(start_sec) = r["startSec"].as_i64() else {
            continue;
        };
        let Some(proc) = procs.get(&pid) else {
            continue;
        };
        if !is_cursor_app_process(&proc.args) {
            continue;
        }
        if format_lstart_local(start_sec).as_deref() != Some(proc.start.as_str()) {
            continue;
        }
        if !seen_cursor_sessions.insert(session.to_string()) {
            continue;
        }
        let cwd = r["cwd"].as_str().filter(|s| !s.is_empty());
        let repo = cwd.and_then(|c| {
            repos_by_cwd
                .entry(c.to_string())
                .or_insert_with(|| impeccable_account::repo::repo_key(c, env))
                .clone()
        });
        let name = repo
            .as_ref()
            .and_then(|(_, label)| label.as_deref())
            .and_then(|label| clean(&format!("{label} · cursor")))
            .unwrap_or_else(|| "cursor".to_string());
        out.push(json!({
            "key": format!("cursor:{session}"),
            "name": name,
            "harness": "cursor",
            "repo": repo.map(|(key, label)| json!({ "key": key, "label": label })),
            "cwd": cwd,
            "pid": proc.pid,
            "parent": { "pid": proc.pid, "start": proc.start },
            "since": null,
            "connected": cursor_app_mcp_alive,
        }));
        cursor_app_emitted = true;
    }
    // Cursor.app runs one shared `impeccable mcp` (`cursor-vscode`) for every chat. Once open
    // `cursor-app` chat records are joined onto it, drop the raw shared MCP row so Loop and
    // `--url` don't see a duplicate Cursor entry.
    if cursor_app_emitted {
        out.retain(|a| a["harness"].as_str() != Some("cursor-vscode"));
    }
    let mut seen: Vec<&Proc> = procs.values().filter(|p| harness_of(p).is_some() && !parents.contains(&p.pid)).collect();
    // A harness's own helpers (a child of the same harness) are one agent, not two.
    seen.retain(|p| procs.get(&p.ppid).map_or(true, |parent| harness_of(parent).is_none()));
    seen.sort_by_key(|p| p.pid);
    for p in seen {
        let harness = harness_of(p).unwrap_or("agent");
        out.push(json!({
            "key": format!("{}@{}", p.pid, p.start),
            "name": session_name(p).unwrap_or_else(|| harness.to_string()),
            "harness": harness,
            "repo": null,
            "cwd": null,
            "pid": p.pid,
            "parent": { "pid": p.pid, "start": p.start },
            "since": null,
            "connected": false,
        }));
    }
    out
}

/// The key `agents running` lists for the session whose harness process is `harness`: its connected MCP's
/// `pid@start` when one is, else the harness's own (or `cursor:<session>` for a Cursor.app chat). `None` when
/// that harness isn't running or serves multiple sessions. A designer registers with it so Loop ties the designer
/// to the session it matched for a page (REN-2916).
pub fn key_for_harness(env: &HashMap<String, String>, harness: u32) -> Option<String> {
    key_in(
        &agents_with_loop(dir(env).as_deref(), crate::claims::loop_root(env).as_deref(), env, snapshot),
        harness,
    )
}

/// One session's key, never a guess: when several sessions share the harness process (the Codex app's app-server
/// runs every thread), it isn't known which one started the designer, so none is named and Loop falls back to its
/// worktree rule (pristine-live, REN-2916).
fn key_in(listed: &[Value], harness: u32) -> Option<String> {
    let mut hits = listed.iter().filter(|a| a["parent"]["pid"].as_u64() == Some(u64::from(harness)));
    let first = hits.next()?;
    if hits.next().is_some() {
        return None;
    }
    first["key"].as_str().map(str::to_string)
}

/// `impeccable agents running [--json] [--url <local page>]`. With `--url`, the sessions working on that page and the
/// one it belongs to ([`crate::page_agent`]).
pub fn run(args: &[String], io: &mut Io) -> i32 {
    let usage = |io: &mut Io| {
        let _ = writeln!(io.stderr, "Usage: impeccable agents running [--json] [--url <local page>]");
        2
    };
    if let Some(at) = args.iter().position(|a| a == "--url") {
        let (Some(url), true) = (args.get(at + 1), args.iter().enumerate().all(|(i, a)| a == "--json" || i == at || i == at + 1)) else {
            return usage(io);
        };
        let Some(found) = crate::page_agent::resolve(url, &io.env) else {
            let _ = writeln!(io.stderr, "Not a page on this machine: {url}");
            return 2;
        };
        let _ = writeln!(io.stdout, "{found}");
        return 0;
    }
    if args.iter().any(|a| a != "--json") {
        return usage(io);
    }
    let list = agents_with_loop(
        dir(&io.env).as_deref(),
        crate::claims::loop_root(&io.env).as_deref(),
        &io.env,
        snapshot,
    );
    if args.iter().any(|a| a == "--json") {
        let _ = writeln!(io.stdout, "{}", Value::Array(list));
        return 0;
    }
    if list.is_empty() {
        let _ = writeln!(io.stdout, "No agents running.");
    }
    for a in &list {
        let state = if a["connected"] == true { "connected" } else { "seen, not connected" };
        let _ = writeln!(io.stdout, "{}  ({}, {state})", a["name"].as_str().unwrap_or(""), a["harness"].as_str().unwrap_or(""));
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    const PS: &str = "  100     1 Mon Nov 16 09:00:00 2026     /Applications/Claude.app/claude --name t1jp review --resume
  200   100 Mon Nov 16 09:00:05 2026     node /usr/lib/node_modules/npm/bin/npx-cli.js impeccable mcp
  201   200 Mon Nov 16 09:00:06 2026     /home/u/.npm/_npx/x/impeccable mcp
  300     1 Mon Nov 16 10:00:00 2026     /usr/local/bin/codex
  301   300 Mon Nov 16 10:00:01 2026     /usr/local/bin/codex app-server
  400     1 Mon Nov 16 11:00:00 2026     /bin/zsh
";

    #[test]
    fn finds_the_harness_through_its_launchers_and_reads_its_session_name() {
        let procs = parse_ps(PS);
        assert_eq!(procs[&100].start, "Mon Nov 16 09:00:00 2026");
        let harness = harness_process(&procs, 201).unwrap();
        // A quoted name with a space comes back whole, up to the next option.
        assert_eq!((harness.pid, session_name(harness).as_deref()), (100, Some("t1jp review")));
    }

    // Catches a crashed session listed as connected, a pid reused by another process read as the old session, and an
    // agent without the MCP entry missing from the list (or listed twice through its own helper process).
    #[test]
    fn lists_live_sessions_drops_dead_ones_and_scans_the_rest() {
        let dir = std::env::temp_dir().join(format!("impeccable-agents-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let procs = parse_ps(PS);
        let record = |pid: u32, start: &str, from: Value| json!({ "v": 1, "pid": pid, "start": start,
            "parent": { "pid": 100, "start": "Mon Nov 16 09:00:00 2026" }, "harness": "claude-code", "session": "t1jp",
            "from": from, "cwd": "/w", "repo": { "key": "k", "label": "web" }, "since": 1 });
        // A failed ps can tell nothing dead: no record goes.
        std::fs::write(dir.join("999.json"), record(999, "x", Value::Null).to_string()).unwrap();
        assert!(agents(Some(&dir), HashMap::new).is_empty());
        assert!(dir.join("999.json").exists());
        std::fs::write(dir.join("201.json"), record(201, "Mon Nov 16 09:00:06 2026", Value::Null).to_string()).unwrap();
        std::fs::write(dir.join("999.json"), record(999, "Mon Nov 16 08:00:00 2026", Value::Null).to_string()).unwrap();
        std::fs::write(dir.join("400.json"), record(400, "Sun Nov 15 08:00:00 2026", Value::Null).to_string()).unwrap();

        let list = agents(Some(&dir), || procs.clone());
        // A designer under harness 100 registers as its connected session's key; one under the unconnected
        // codex as that harness's own; an unknown harness as none (REN-2916).
        assert_eq!(key_in(&list, 100).as_deref(), Some("201@Mon Nov 16 09:00:06 2026"));
        assert_eq!(key_in(&list, 300).as_deref(), Some("300@Mon Nov 16 10:00:00 2026"));
        assert_eq!(key_in(&list, 77), None);
        // Two sessions under one harness process (the Codex app's threads): neither is named.
        let shared = [json!({ "key": "a@1", "parent": { "pid": 9 } }), json!({ "key": "b@2", "parent": { "pid": 9 } })];
        assert_eq!(key_in(&shared, 9), None);
        let shown: Vec<(String, bool)> = list.iter().map(|a| (a["name"].as_str().unwrap().to_string(), a["connected"] == true)).collect();
        assert_eq!(shown, [("t1jp".to_string(), true), ("codex".to_string(), false)]);
        assert!(!dir.join("999.json").exists() && !dir.join("400.json").exists() && dir.join("201.json").exists());

        // Its own name outranks the harness's; with neither, the repository and harness.
        let mut named = record(201, "x", json!("review bot"));
        assert_eq!(display_name(&named), "review bot");
        named["from"] = Value::Null;
        named["session"] = Value::Null;
        assert_eq!(display_name(&named), "web · claude-code");
        // A newline or an escape never reaches Loop or the terminal.
        named["from"] = json!("review\nbot\u{1b}[2J");
        assert_eq!(display_name(&named), "reviewbot[2J");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recognises_cursor_app_agent_host_node_and_plugin_helper_without_matching_plain_node() {
        let ps = "\
  500     1 Tue Dec  8 10:00:00 2026     /Applications/Cursor.app/Contents/MacOS/Cursor
  501   500 Tue Dec  8 10:00:01 2026     /Applications/Cursor.app/Contents/Resources/app/resources/helpers/node /Applications/Cursor.app/Contents/Resources/app/extensions/cursor-agent-host/dist/agent-host-daemon/dist/bin/daemon.cjs --stdio
  502   501 Tue Dec  8 10:00:02 2026     /bin/zsh -c impeccable designer
  503   502 Tue Dec  8 10:00:02 2026     /Users/u/.impeccable/bin/impeccable designer
  510   500 Tue Dec  8 10:00:03 2026     /Applications/Cursor.app/Contents/Frameworks/Cursor Helper (Plugin).app/Contents/MacOS/Cursor Helper (Plugin) --type=utility
  511   500 Tue Dec  8 10:00:04 2026     /Applications/Cursor.app/Contents/Frameworks/Cursor Helper (Renderer).app/Contents/MacOS/Cursor Helper (Renderer) --type=renderer
  512   500 Tue Dec  8 10:00:05 2026     /Applications/Cursor.app/Contents/Frameworks/Cursor Helper (GPU).app/Contents/MacOS/Cursor Helper (GPU) --type=gpu-process
  520     1 Tue Dec  8 10:00:06 2026     /Users/Jane Doe/Applications/Cursor.app/Contents/Resources/app/resources/helpers/node --no-deprecation /Users/Jane Doe/Applications/Cursor.app/Contents/Resources/app/extensions/cursor-agent-host/dist/agent-host-daemon/dist/bin/daemon.cjs
  521     1 Tue Dec  8 10:00:06 2026     /Users/Jane Doe/Applications/Cursor.app/Contents/Frameworks/Cursor Helper (Plugin).app/Contents/MacOS/Cursor Helper (Plugin)
  529   500 Tue Dec  8 10:00:07 2026     /Applications/Cursor.app/Contents/Resources/app/resources/helpers/node /Applications/Cursor.app/Contents/Resources/app/out/other-helper.js
  530     1 Tue Dec  8 10:00:07 2026     /usr/local/bin/node /Users/u/app/server.js
  531     1 Tue Dec  8 10:00:08 2026     /bin/cat /Applications/Cursor.app/Contents/Resources/app/resources/helpers/node /Applications/Cursor.app/Contents/Resources/app/extensions/cursor-agent-host/dist/agent-host-daemon/dist/bin/daemon.cjs
  532     1 Tue Dec  8 10:00:09 2026     /usr/bin/grep /Applications/Cursor.app/Contents/Frameworks/Cursor Helper (Plugin).app/Contents/MacOS/Cursor Helper (Plugin) /tmp/log.txt
  533     1 Tue Dec  8 10:00:10 2026     /Applications/Cursor.app/Contents/MacOS/Cursor --title Cursor Helper (Plugin)
";
        let procs = parse_ps(ps);

        // Matched: agent-host daemon node and Plugin extension host (with or without spaces in install path).
        for pid in [501, 510, 520, 521] {
            assert!(is_cursor_app_process(&procs[&pid].args), "pid {pid} should match Cursor.app host: {:?}", procs[&pid].args);
        }
        // A designer spawned under Cursor.app's agent-host node resolves back to pid 501 instead of skipping over `node`.
        assert_eq!(harness_process(&procs, 503).map(|p| p.pid), Some(501));

        // Not matched: main GUI binary, Renderer/GPU helpers, helpers/node running another script, plain node, or
        // commands merely mentioning Cursor paths as arguments.
        for pid in [500, 511, 512, 529, 530, 531, 532, 533] {
            assert!(!is_cursor_app_process(&procs[&pid].args), "pid {pid} should not match Cursor.app host: {:?}", procs[&pid].args);
        }

        // Bare Cursor.app processes serve many chats (and every editor window has a Plugin helper), so without open
        // Loop `cursor-<session>.json` records, `agents_with_loop` lists none of them.
        assert!(agents_with_loop(None, None, &HashMap::new(), || procs.clone()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn joins_open_cursor_app_loop_records_to_live_hosts_and_shared_mcp() {
        let root = std::env::temp_dir().join(format!("impeccable-cursor-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let running_dir = root.join("running");
        let loop_dir = root.join("loop");
        let repo_a = root.join("repo-a");
        let repo_b = root.join("repo-b");
        std::fs::create_dir_all(&running_dir).unwrap();
        std::fs::create_dir_all(&loop_dir).unwrap();
        std::fs::create_dir_all(&repo_a).unwrap();
        std::fs::create_dir_all(&repo_b).unwrap();

        let agent_host_sec: i64 = 1_796_724_001;
        let plugin_sec: i64 = 1_796_724_003;
        let mcp_sec: i64 = 1_796_724_005;
        let agent_host_lstart = format_lstart_local(agent_host_sec).unwrap();
        let plugin_lstart = format_lstart_local(plugin_sec).unwrap();
        let mcp_lstart = format_lstart_local(mcp_sec).unwrap();
        let reused_lstart = format_lstart_local(1_796_724_999).unwrap();

        let ps = format!(
            "  500     1 {agent_host_lstart}     /Applications/Cursor.app/Contents/MacOS/Cursor\n\
               501   500 {agent_host_lstart}     /Applications/Cursor.app/Contents/Resources/app/resources/helpers/node /Applications/Cursor.app/Contents/Resources/app/extensions/cursor-agent-host/dist/agent-host-daemon/dist/bin/daemon.cjs\n\
               510   500 {plugin_lstart}         /Applications/Cursor.app/Contents/Frameworks/Cursor Helper (Plugin).app/Contents/MacOS/Cursor Helper (Plugin) --type=utility\n\
               599   500 {mcp_lstart}            /Applications/Cursor.app/Contents/Frameworks/Cursor Helper.app/Contents/MacOS/Cursor Helper --type=utility\n\
               600   599 {mcp_lstart}            /Users/u/.impeccable/bin/impeccable mcp\n\
               610     1 {reused_lstart}         /bin/zsh\n"
        );
        let procs = parse_ps(&ps);

        let write_loop = |name: &str, v: Value| {
            std::fs::write(loop_dir.join(name), v.to_string()).unwrap();
        };
        // Open Agents-window chat on pid 501.
        write_loop(
            "cursor-sess-agents.json",
            json!({
                "harness": "cursor", "session": "sess-agents", "host": "cursor-app",
                "phase": "open", "pid": 501, "startSec": agent_host_sec, "cwd": repo_a.display().to_string(),
            }),
        );
        // Open Editor-window chat on pid 510.
        write_loop(
            "cursor-sess-editor.json",
            json!({
                "harness": "cursor", "session": "sess-editor", "host": "cursor-app",
                "phase": "open", "pid": 510, "startSec": plugin_sec, "cwd": repo_b.display().to_string(),
            }),
        );
        // Closed chat: must not be listed.
        write_loop(
            "cursor-sess-closed.json",
            json!({
                "harness": "cursor", "session": "sess-closed", "host": "cursor-app",
                "phase": "closed", "pid": 501, "startSec": agent_host_sec, "cwd": repo_a.display().to_string(),
            }),
        );
        // Open chat with stale startSec (reused pid): must not be listed.
        write_loop(
            "cursor-sess-stale.json",
            json!({
                "harness": "cursor", "session": "sess-stale", "host": "cursor-app",
                "phase": "open", "pid": 501, "startSec": agent_host_sec - 5, "cwd": repo_a.display().to_string(),
            }),
        );
        // Open chat whose pid now belongs to /bin/zsh: must not be listed.
        write_loop(
            "cursor-sess-reused-non-cursor.json",
            json!({
                "harness": "cursor", "session": "sess-reused-non-cursor", "host": "cursor-app",
                "phase": "open", "pid": 610, "startSec": 1_796_724_999, "cwd": repo_a.display().to_string(),
            }),
        );
        // CLI chat (no `host: "cursor-app"`) and install record: ignored here.
        write_loop(
            "cursor-sess-cli.json",
            json!({ "harness": "cursor", "session": "sess-cli", "phase": "open", "pid": 501, "startSec": agent_host_sec }),
        );
        write_loop("cursor-install.json", json!({ "enabled": true, "harness": "cursor" }));

        let env = HashMap::new();
        // Without Cursor.app's shared MCP running, both chats list as connected: false.
        let offline = agents_with_loop(Some(&running_dir), Some(&loop_dir), &env, || procs.clone());
        assert_eq!(offline.len(), 2, "{offline:?}");
        assert_eq!(offline[0]["key"], "cursor:sess-agents");
        assert_eq!(offline[0]["harness"], "cursor");
        assert_eq!(offline[0]["connected"], false);
        assert_eq!(offline[0]["parent"], json!({ "pid": 501, "start": agent_host_lstart }));
        assert_eq!(offline[0]["cwd"], repo_a.display().to_string());
        assert_eq!(offline[1]["key"], "cursor:sess-editor");
        assert_eq!(offline[1]["connected"], false);
        assert_eq!(offline[1]["parent"], json!({ "pid": 510, "start": plugin_lstart }));
        // Loop's own files are never deleted by presence.
        assert!(loop_dir.join("cursor-sess-stale.json").exists());
        assert!(loop_dir.join("cursor-sess-closed.json").exists());

        // With Cursor.app's shared `cursor-vscode` MCP alive (under pid 599, a different parent),
        // both chats flip to connected: true and the raw `cursor-vscode` row is suppressed.
        std::fs::write(
            running_dir.join("600.json"),
            json!({
                "v": 1, "pid": 600, "start": mcp_lstart,
                "parent": { "pid": 599, "start": mcp_lstart },
                "harness": "cursor-vscode", "session": null, "from": null,
                "cwd": "/", "repo": null, "since": mcp_sec
            })
            .to_string(),
        )
        .unwrap();
        let online = agents_with_loop(Some(&running_dir), Some(&loop_dir), &env, || procs.clone());
        assert_eq!(online.len(), 2, "{online:?}");
        assert!(online.iter().all(|a| a["connected"] == true && a["harness"] == "cursor"), "{online:?}");
        // key_in resolves each single-chat host to its session key (matching `--url`).
        assert_eq!(key_in(&online, 501).as_deref(), Some("cursor:sess-agents"));
        assert_eq!(key_in(&online, 510).as_deref(), Some("cursor:sess-editor"));

        // Second open chat on the same host (pid 501): both list with distinct keys; key_in returns None (never guesses).
        write_loop(
            "cursor-sess-agents-2.json",
            json!({
                "harness": "cursor", "session": "sess-agents-2", "host": "cursor-app",
                "phase": "open", "pid": 501, "startSec": agent_host_sec, "cwd": repo_b.display().to_string(),
            }),
        );
        let shared = agents_with_loop(Some(&running_dir), Some(&loop_dir), &env, || procs.clone());
        assert_eq!(shared.len(), 3, "{shared:?}");
        assert_eq!(key_in(&shared, 501), None);

        // When no open `cursor-app` Loop records exist, Cursor.app's `cursor-vscode` MCP record stays listed.
        let empty_loop = root.join("loop-empty");
        std::fs::create_dir_all(&empty_loop).unwrap();
        let fallback = agents_with_loop(Some(&running_dir), Some(&empty_loop), &env, || procs.clone());
        assert_eq!(fallback.len(), 1, "{fallback:?}");
        assert_eq!(fallback[0]["harness"], "cursor-vscode");
        assert_eq!(fallback[0]["connected"], true);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn format_lstart_local_matches_real_ps_for_this_process() {
        let pid = std::process::id();
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let got = unsafe {
            libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTBSDINFO, 0, (&mut info as *mut libc::proc_bsdinfo).cast(), size)
        };
        assert_eq!(got, size);
        let formatted = format_lstart_local(info.pbi_start_tvsec as i64).expect("formatted local lstart");
        assert_eq!(formatted.split_whitespace().count(), 5, "{formatted}");
        let procs = snapshot();
        if let Some(self_proc) = procs.get(&pid) {
            assert_eq!(formatted, self_proc.start);
        }
    }
}
