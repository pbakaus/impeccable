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

/// Cursor.app's (Grok Build desktop app) two long-lived owning processes (each serving many chats):
/// (a) Agents window: `.../Cursor.app/Contents/Resources/app/resources/helpers/node` running
///     `.../cursor-agent-host/dist/agent-host-daemon/dist/bin/daemon.cjs`
/// (b) Editor windows: `.../Cursor.app/Contents/Frameworks/Cursor Helper (Plugin).app/Contents/MacOS/Cursor Helper (Plugin)`
const CURSOR_AGENT_HOST_NODE_SUFFIX: &str = "/Cursor.app/Contents/Resources/app/resources/helpers/node";
const CURSOR_AGENT_DAEMON_SUFFIX: &str = "cursor-agent-host/dist/agent-host-daemon/dist/bin/daemon.cjs";
const CURSOR_PLUGIN_HELPER_SUFFIX: &str =
    "/Cursor.app/Contents/Frameworks/Cursor Helper (Plugin).app/Contents/MacOS/Cursor Helper (Plugin)";
const CURSOR_APP_BUNDLE_MARKER: &str = "/Cursor.app/Contents/";
/// Antigravity.app's long-lived language server (serving every desktop app conversation).
const ANTIGRAVITY_APP_SERVER_SUFFIX: &str = "/Antigravity.app/Contents/Resources/bin/language_server";
const ANTIGRAVITY_APP_BUNDLE_MARKER: &str = "/Antigravity.app/Contents/";
/// Upper bound when reading Loop's `<harness>-<session>.json` hook records.
const LOOP_RECORD_MAX: u64 = 64 * 1024;

fn valid_app_path_prefix(prefix: &str) -> bool {
    prefix.is_empty() || (prefix.starts_with('/') && !prefix.contains(" /") && !prefix.contains(" -"))
}

fn at_arg_boundary(rest: &str) -> bool {
    rest.is_empty() || rest.starts_with(' ')
}

/// True when `args` (from `ps`, whitespace-split) is one of Cursor.app's (Grok Build's) two
/// chat-owning processes: its agent-host daemon node or its Plugin extension host.
/// Matched by path suffix so any install location works; never matches plain `node`, other
/// `helpers/node` scripts, Renderer/GPU helpers, or commands merely passing a Cursor path.
pub(crate) fn is_cursor_app_process(args: &[String]) -> bool {
    if args.is_empty() {
        return false;
    }
    let cmd = args.join(" ");

    if let Some(pos) = cmd.find(CURSOR_AGENT_HOST_NODE_SUFFIX) {
        let prefix = &cmd[..pos];
        let rest = &cmd[pos + CURSOR_AGENT_HOST_NODE_SUFFIX.len()..];
        if valid_app_path_prefix(prefix) && rest.starts_with(' ') {
            if let Some(dpos) = rest.find(CURSOR_AGENT_DAEMON_SUFFIX) {
                let before = &rest[..dpos];
                let after = &rest[dpos + CURSOR_AGENT_DAEMON_SUFFIX.len()..];
                if (before.ends_with('/') || before.ends_with(' ')) && at_arg_boundary(after) {
                    return true;
                }
            }
        }
    }
    if let Some(pos) = cmd.find(CURSOR_PLUGIN_HELPER_SUFFIX) {
        let prefix = &cmd[..pos];
        let rest = &cmd[pos + CURSOR_PLUGIN_HELPER_SUFFIX.len()..];
        if valid_app_path_prefix(prefix) && at_arg_boundary(rest) {
            return true;
        }
    }
    false
}

/// True when `args` (from `ps`, whitespace-split) is Antigravity.app's shared `language_server`
/// process. Matched by path suffix so any install location works; never matches plain
/// `language_server`, the main GUI binary, or commands merely passing an Antigravity path.
pub(crate) fn is_antigravity_app_process(args: &[String]) -> bool {
    if args.is_empty() {
        return false;
    }
    let cmd = args.join(" ");
    if let Some(pos) = cmd.find(ANTIGRAVITY_APP_SERVER_SUFFIX) {
        let prefix = &cmd[..pos];
        let rest = &cmd[pos + ANTIGRAVITY_APP_SERVER_SUFFIX.len()..];
        return valid_app_path_prefix(prefix) && at_arg_boundary(rest);
    }
    false
}

/// True when `args` is a desktop app's shared multi-chat host process (Cursor.app / Grok Build or Antigravity.app).
pub(crate) fn is_shared_app_process(args: &[String]) -> bool {
    is_cursor_app_process(args) || is_antigravity_app_process(args)
}

fn is_bundle_process(args: &[String], bundle_marker: &str) -> bool {
    if args.is_empty() {
        return false;
    }
    let cmd = args.join(" ");
    let Some(pos) = cmd.find(bundle_marker) else {
        return false;
    };
    valid_app_path_prefix(&cmd[..pos])
}

/// Highest contiguous ancestor of `pid` (including `pid` itself) running inside the desktop app
/// bundle (`bundle_marker`). Stops immediately when leaving the app bundle (for example at an
/// integrated terminal shell) so a second instance launched from inside the first never climbs
/// through the shell into the outer instance.
fn owning_app_root(procs: &HashMap<u32, Proc>, pid: u32, bundle_marker: &str) -> Option<u32> {
    let mut cur = procs.get(&pid)?;
    let mut root = is_bundle_process(&cur.args, bundle_marker).then_some(cur.pid);
    for _ in 0..16 {
        if cur.ppid <= 1 || cur.ppid == cur.pid {
            break;
        }
        let Some(parent) = procs.get(&cur.ppid) else {
            break;
        };
        if is_bundle_process(&parent.args, bundle_marker) {
            root = Some(parent.pid);
        } else if root.is_some() {
            break;
        }
        cur = parent;
    }
    root
}

/// Pick one MCP record to copy `issuer`/`tools`/`tools_at` from only when every MCP record owned
/// by this app instance agrees on `(issuer, tools)`. Ambiguous/conflicting records return `None`
/// so desktop chats report unknown rather than another process's sign-in status.
fn unambiguous_tools(records: &[Value]) -> Option<&Value> {
    let first = records.first()?;
    let same = records
        .iter()
        .all(|r| r.get("issuer") == first.get("issuer") && r.get("tools") == first.get("tools"));
    same.then_some(first)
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
        if harness_of(at).is_some() || is_shared_app_process(&at.args) || !LAUNCHERS.contains(&base(at.args.first()?)) {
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
    clean_name(&words.join(" "))
}

fn is_path_like(s: &str) -> bool {
    let t = s.trim();
    if t == "~"
        || t.starts_with("~/")
        || t.starts_with('/')
        || t.starts_with("./")
        || t.starts_with("../")
        || t.starts_with(".\\")
        || t.starts_with("..\\")
        || t.starts_with("\\\\")
    {
        return true;
    }
    let bytes = t.as_bytes();
    bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/')
}

fn is_machine_title(s: &str) -> bool {
    let lower = s.trim().to_ascii_lowercase().replace('\u{2019}', "'");
    ["'s macbook", "'s imac", "'s mac studio", "'s mac mini", "'s mac pro"]
        .iter()
        .any(|needle| lower.contains(needle))
}

fn is_window_host_suffix(s: &str) -> bool {
    let t = s.trim();
    if is_machine_title(t) || t.ends_with(" (") {
        return true;
    }
    t.split([' ', '('])
        .next()
        .is_some_and(|host| host.to_ascii_lowercase().ends_with(".local"))
}

/// True when a candidate session name is actually a raw filesystem path or a terminal/machine window title
/// (such as `~/code/impeccable @ Paul's MacBook Pro (`) rather than a human session name.
fn is_raw_path_or_window_title(name: &str) -> bool {
    let t = name.trim();
    if is_path_like(t) || is_machine_title(t) {
        return true;
    }
    if let Some((left, right)) = t.split_once(" @ ") {
        if is_path_like(left) || left.contains('/') || left.contains('\\') || is_window_host_suffix(right) {
            return true;
        }
    }
    false
}

/// A name as it may be saved and shown: no control characters (a newline or an escape would reach Loop and the
/// terminal), trimmed, at most 40 characters, never blank, and never a raw path or machine window title.
fn clean_name(name: &str) -> Option<String> {
    let stripped: String = name.chars().filter(|c| !c.is_control()).collect();
    let trimmed = stripped.trim();
    if trimmed.is_empty() || is_raw_path_or_window_title(trimmed) {
        return None;
    }
    let shortened: String = trimmed.chars().take(40).collect();
    let final_name = shortened.trim_end();
    (!final_name.is_empty()).then(|| final_name.to_string())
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
    served_tools: bool,
    authenticated: Option<bool>,
}

impl Presence {
    pub fn start(env: &HashMap<String, String>, harness: &str, cwd: &Path) -> Option<Presence> {
        let issuer = impeccable_account::config::Account::from_env(env).ok()?.issuer;
        let procs = snapshot();
        let me = procs.get(&std::process::id())?;
        let parent = harness_process(&procs, me.pid);
        let repo = impeccable_account::repo::repo_key(&cwd.display().to_string(), env);
        let record = json!({
            "v": 1,
            "issuer": issuer,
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
        let presence = Presence { file: dir.join(format!("{}.json", me.pid)), record, served_tools: false, authenticated: None };
        presence.save(&dir).then_some(presence)
    }

    /// The session's own name: the first clean name a Needs-you call gives, which outranks every other and is kept.
    pub fn named(&mut self, from: &str) {
        let Some(from) = clean_name(from) else { return };
        if !self.record["from"].is_null() {
            return;
        }
        self.record["from"] = json!(from);
        if let Some(dir) = self.file.parent().map(Path::to_path_buf) {
            self.save(&dir);
        }
    }

    /// Remember an OK/Auth answer; list delivery alone is not an authentication check.
    pub fn tools(&mut self, authenticated: bool) {
        self.authenticated = Some(authenticated);
        self.save_tools();
    }

    /// Only lists actually answered to this agent count; a background refresh is not a served list.
    pub fn served_tools(&mut self, service_tools: bool) {
        self.served_tools = service_tools;
        self.save_tools();
    }

    fn save_tools(&mut self) {
        let status = match self.authenticated {
            None => return,
            Some(false) => "signed_out",
            Some(true) if self.served_tools => "signed_in",
            Some(true) => "not_listed",
        };
        self.record["tools"] = json!(status);
        self.record["tools_at"] = json!(now());
        if let Some(dir) = self.file.parent() {
            self.save(dir);
        }
    }

    fn save(&self, dir: &Path) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
            static NEXT_STAGE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            if std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).is_err() {
                return false;
            }
            if std::fs::symlink_metadata(dir).map_or(true, |m| m.file_type().is_symlink() || !m.is_dir()) {
                return false;
            }
            if std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).is_err() {
                return false;
            }
            let seq = NEXT_STAGE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let staged = self.file.with_extension(format!("json.new.{}.{seq}", std::process::id()));
            let _ = std::fs::remove_file(&staged);
            let mut f = match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&staged)
            {
                Ok(f) => f,
                Err(_) => return false,
            };
            if f.write_all(self.record.to_string().as_bytes()).is_err()
                || f.set_permissions(std::fs::Permissions::from_mode(0o600)).is_err()
            {
                let _ = std::fs::remove_file(&staged);
                return false;
            }
            drop(f);
            if std::fs::rename(&staged, &self.file).is_err() {
                let _ = std::fs::remove_file(&staged);
                return false;
            }
            true
        }
        #[cfg(not(unix))]
        {
            if std::fs::create_dir_all(dir).is_err() {
                return false;
            }
            let staged = self.file.with_extension("json.new");
            let written = std::fs::write(&staged, self.record.to_string()).is_ok();
            written && std::fs::rename(&staged, &self.file).is_ok()
        }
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

/// The name Loop shows: the session's own (`from`), else the harness's session name, else the harness id
/// (never a synthesized `{repo} · {harness}`, so Loop recognizes unnamed sessions cleanly).
fn display_name(r: &Value) -> String {
    let text = |k: &str| r[k].as_str().and_then(clean_name);
    let harness = r["harness"].as_str().unwrap_or("agent");
    text("from").or_else(|| text("session")).unwrap_or_else(|| harness.to_string())
}

/// Customer-facing harness label for human CLI text (`impeccable agents running`). JSON output keeps raw wire ids.
fn harness_display_label(harness: &str) -> &str {
    match harness {
        "cursor" | "cursor-vscode" | "cursor-agent" | "Cursor" => "Grok Build",
        "claude-code" | "claude" => "Claude Code",
        "codex" | "codex-mcp-client" => "Codex",
        "antigravity" | "antigravity-client" => "Antigravity",
        "copilot" => "GitHub Copilot",
        "gemini-cli" | "gemini-cli-mcp-client" => "Gemini CLI",
        "opencode" => "OpenCode",
        "pi" => "Pi",
        _ => harness,
    }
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

/// Read open desktop-app chat records written by Loop (`<prefix><session>.json`, matching `host` and `harness`).
/// Read-only: Loop owns these files, so dead or closed records are ignored rather than removed.
fn read_app_records(loop_dir: Option<&Path>, prefix: &str, host: &str, harness: &str) -> Vec<Value> {
    let mut entries: Vec<PathBuf> = loop_dir
        .and_then(|d| std::fs::read_dir(d).ok())
        .map(|it| {
            it.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".json"))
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
            (r["host"].as_str() == Some(host)
                && r["harness"].as_str() == Some(harness)
                && r["phase"].as_str() == Some("open"))
            .then_some(r)
        })
        .collect()
}

/// Every agent: each live record as connected, then each harness process with none as seen, not connected. Dead or
/// orphaned records (missing/dead parent, or reparented to pid 1) are removed. The records are read before `procs`
/// takes its snapshot, so a session that starts in between is in the snapshot and its record is never taken for dead.
pub fn agents(dir: Option<&Path>, procs: impl FnOnce() -> HashMap<u32, Proc>) -> Vec<Value> {
    agents_with_loop(dir, None, &HashMap::new(), procs)
}

/// Like [`agents`], and also joins Cursor.app (Grok Build) and Antigravity.app chats recorded by Loop
/// (`cursor-<session>.json` with `host: "cursor-app"` and `antigravity-<session>.json` with `host: "antigravity-app"`,
/// `phase: "open"`) against their live desktop-app host processes and shared MCP processes.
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
    let cursor_app_records = read_app_records(loop_dir, "cursor-", "cursor-app", "cursor");
    let antigravity_app_records = read_app_records(loop_dir, "antigravity-", "antigravity-app", "antigravity");
    let procs = procs();
    // No process list (ps failed): nothing can be told dead, so nothing is removed or listed.
    if procs.is_empty() {
        return out;
    }
    let mut parents = Vec::new();
    let mut cursor_mcp_by_root: HashMap<u32, Vec<Value>> = HashMap::new();
    let mut cursor_mcp_keys_by_root: HashMap<u32, Vec<String>> = HashMap::new();
    let mut antigravity_mcp_by_root: HashMap<u32, Vec<Value>> = HashMap::new();
    let mut antigravity_unnamed_keys_by_root: HashMap<u32, Vec<String>> = HashMap::new();
    for (path, r) in records {
        let pid = r["pid"].as_u64().unwrap_or(0) as u32;
        let self_proc = procs.get(&pid).filter(|p| Some(p.start.as_str()) == r["start"].as_str());
        let parent_proc = r["parent"]["pid"]
            .as_u64()
            .and_then(|p| u32::try_from(p).ok())
            .filter(|&p| p > 0)
            .and_then(|pp| procs.get(&pp))
            .filter(|p| {
                r["parent"]["start"].as_str().is_some_and(|s| !s.is_empty() && s == p.start)
            });
        let Some(self_proc) = self_proc else {
            let _ = std::fs::remove_file(&path);
            continue;
        };
        // Drop orphaned MCP servers whose owning harness exited (or whose process was reparented to init/launchd).
        let Some(parent_proc) = parent_proc.filter(|_| self_proc.ppid > 1) else {
            let _ = std::fs::remove_file(&path);
            continue;
        };
        let key = format!("{pid}@{}", r["start"].as_str().unwrap_or(""));
        if r["harness"].as_str() == Some("cursor-vscode") {
            if let Some(root_pid) = owning_app_root(&procs, parent_proc.pid, CURSOR_APP_BUNDLE_MARKER) {
                cursor_mcp_by_root.entry(root_pid).or_default().push(r.clone());
                cursor_mcp_keys_by_root.entry(root_pid).or_default().push(key.clone());
            }
        }
        if is_antigravity_app_process(&parent_proc.args) {
            if let Some(root_pid) = owning_app_root(&procs, parent_proc.pid, ANTIGRAVITY_APP_BUNDLE_MARKER) {
                if r["from"].as_str().and_then(clean_name).is_none() {
                    antigravity_mcp_by_root.entry(root_pid).or_default().push(r.clone());
                    antigravity_unnamed_keys_by_root.entry(root_pid).or_default().push(key.clone());
                } else {
                    // A named MCP server still proves this Antigravity instance has a live MCP connection,
                    // without lending its sign-in metadata to unnamed chats.
                    antigravity_mcp_by_root.entry(root_pid).or_default();
                }
            }
        }
        parents.push(parent_proc.pid);
        let mut row = json!({
            "key": key,
            "name": display_name(&r),
            "harness": r["harness"],
            "repo": r["repo"],
            "cwd": r["cwd"],
            "pid": pid,
            "parent": r["parent"],
            "since": r["since"],
            "connected": true,
        });
        for field in ["issuer", "tools", "tools_at"] {
            if let Some(value) = r.get(field) {
                row[field] = value.clone();
            }
        }
        out.push(row);
    }
    let mut repos_by_cwd: HashMap<String, Option<(String, Option<String>)>> = HashMap::new();
    let mut emit_app_records = |app_records: Vec<Value>,
                                harness: &str,
                                is_host: fn(&[String]) -> bool,
                                bundle_marker: &str,
                                mcp_by_root: &HashMap<u32, Vec<Value>>|
     -> std::collections::HashSet<u32> {
        let mut joined_roots = std::collections::HashSet::new();
        let mut seen_sessions = std::collections::HashSet::new();
        for r in app_records {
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
            if !is_host(&proc.args) {
                continue;
            }
            if format_lstart_local(start_sec).as_deref() != Some(proc.start.as_str()) {
                continue;
            }
            if !seen_sessions.insert(session.to_string()) {
                continue;
            }
            let cwd = r["cwd"].as_str().filter(|s| !s.is_empty());
            let repo = cwd.and_then(|c| {
                repos_by_cwd
                    .entry(c.to_string())
                    .or_insert_with(|| impeccable_account::repo::repo_key(c, env))
                    .clone()
            });
            let owner_root = owning_app_root(&procs, proc.pid, bundle_marker);
            let owner_mcps = owner_root.and_then(|root| mcp_by_root.get(&root));
            let connected = owner_mcps.is_some();
            if let Some(root) = owner_root.filter(|_| connected) {
                joined_roots.insert(root);
            }
            let mut row = json!({
                "key": format!("{harness}:{session}"),
                "name": harness,
                "harness": harness,
                "repo": repo.map(|(key, label)| json!({ "key": key, "label": label })),
                "cwd": cwd,
                "pid": proc.pid,
                "parent": { "pid": proc.pid, "start": proc.start },
                "since": null,
                "connected": connected,
            });
            if let Some(tools) = owner_mcps.and_then(|recs| unambiguous_tools(recs)) {
                for field in ["issuer", "tools", "tools_at"] {
                    if let Some(value) = tools.get(field) {
                        row[field] = value.clone();
                    }
                }
            }
            out.push(row);
        }
        joined_roots
    };
    let joined_cursor_roots = emit_app_records(
        cursor_app_records,
        "cursor",
        is_cursor_app_process,
        CURSOR_APP_BUNDLE_MARKER,
        &cursor_mcp_by_root,
    );
    let joined_antigravity_roots = emit_app_records(
        antigravity_app_records,
        "antigravity",
        is_antigravity_app_process,
        ANTIGRAVITY_APP_BUNDLE_MARKER,
        &antigravity_mcp_by_root,
    );
    // Cursor.app runs one shared `impeccable mcp` (`cursor-vscode`) per app instance. Once open
    // `cursor-app` chat records are joined onto that instance, drop only that instance's raw shared
    // MCP row so Loop and `--url` don't see a duplicate entry (leaving unjoined instances visible).
    if !joined_cursor_roots.is_empty() {
        let suppress: std::collections::HashSet<&str> = joined_cursor_roots
            .iter()
            .filter_map(|root| cursor_mcp_keys_by_root.get(root))
            .flatten()
            .map(String::as_str)
            .collect();
        out.retain(|a| !a["key"].as_str().is_some_and(|k| suppress.contains(k)));
    }
    // Antigravity.app shares `language_server` across chats; once open `antigravity-app` records
    // are joined onto an instance, suppress only that instance's unnamed MCP rows (never `agy`
    // CLI sessions or rows with a clean `from` name of their own).
    if !joined_antigravity_roots.is_empty() {
        let suppress: std::collections::HashSet<&str> = joined_antigravity_roots
            .iter()
            .filter_map(|root| antigravity_unnamed_keys_by_root.get(root))
            .flatten()
            .map(String::as_str)
            .collect();
        out.retain(|a| !a["key"].as_str().is_some_and(|k| suppress.contains(k)));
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
        let harness = a["harness"].as_str().unwrap_or("");
        let harness_shown = harness_display_label(harness);
        let raw_name = a["name"].as_str().unwrap_or("");
        let name_shown = if raw_name == harness { harness_shown } else { raw_name };
        let _ = writeln!(io.stdout, "{name_shown}  ({harness_shown}, {state})");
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

        // Its own name outranks the harness's; with neither, the harness id (never `{repo} · {harness}`).
        let mut named = record(201, "x", json!("review bot"));
        assert_eq!(display_name(&named), "review bot");
        named["from"] = Value::Null;
        named["session"] = Value::Null;
        assert_eq!(display_name(&named), "claude-code");
        // A newline or an escape never reaches Loop or the terminal.
        named["from"] = json!("review\nbot\u{1b}[2J");
        assert_eq!(display_name(&named), "reviewbot[2J");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drops_orphaned_mcp_records_with_dead_parent_or_reparented_to_init() {
        let dir = std::env::temp_dir().join(format!("impeccable-orphans-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ps = "\
  100     1 Mon Nov 16 09:00:00 2026     /Applications/Antigravity.app/Contents/Resources/bin/language_server
  201   100 Mon Nov 16 09:00:06 2026     /Users/u/.impeccable/bin/impeccable mcp
  202     1 Mon Nov 16 09:00:07 2026     /Users/u/.impeccable/bin/impeccable mcp
  203   300 Mon Nov 16 09:00:08 2026     /Users/u/.impeccable/bin/impeccable mcp
  204   300 Mon Nov 16 09:00:09 2026     /Users/u/.impeccable/bin/impeccable mcp
  205   300 Mon Nov 16 09:00:10 2026     /Users/u/.impeccable/bin/impeccable mcp
  300     1 Mon Nov 16 10:00:00 2026     /bin/zsh
";
        let procs = parse_ps(ps);
        let write = |pid: u32, start: &str, parent: Value| {
            std::fs::write(
                dir.join(format!("{pid}.json")),
                json!({
                    "v": 1, "pid": pid, "start": start, "parent": parent,
                    "harness": "antigravity-client", "session": null, "from": null,
                    "cwd": "/w", "repo": { "key": "k", "label": "pristine" }, "since": 1
                })
                .to_string(),
            )
            .unwrap();
        };
        // Live MCP with live parent (pid 100) and ppid > 1: kept.
        write(201, "Mon Nov 16 09:00:06 2026", json!({ "pid": 100, "start": "Mon Nov 16 09:00:00 2026" }));
        // Live MCP reparented to init/launchd (ppid == 1), even though parent 100 is still alive: dropped.
        write(202, "Mon Nov 16 09:00:07 2026", json!({ "pid": 100, "start": "Mon Nov 16 09:00:00 2026" }));
        // Live MCP whose parent pid (999) is dead: dropped.
        write(203, "Mon Nov 16 09:00:08 2026", json!({ "pid": 999, "start": "Mon Nov 16 08:00:00 2026" }));
        // Live MCP whose parent pid (300) was reused at a different start time: dropped.
        write(204, "Mon Nov 16 09:00:09 2026", json!({ "pid": 300, "start": "Sun Nov 15 08:00:00 2026" }));
        // Live MCP with missing/null parent: dropped.
        write(205, "Mon Nov 16 09:00:10 2026", Value::Null);

        let list = agents(Some(&dir), || procs.clone());
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!(list[0]["pid"], 201);
        assert_eq!(list[0]["name"], "antigravity-client");
        assert!(dir.join("201.json").exists());
        for dead in [202, 203, 204, 205] {
            assert!(!dir.join(format!("{dead}.json")).exists(), "orphan {dead}.json should be removed");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn filters_raw_paths_and_machine_window_titles_from_names() {
        for bogus in [
            "~/code/impeccable @ Paul's MacBook Pro (",
            "~/code/impeccable",
            "~",
            "/Users/paul/code/pristine",
            "./src/app",
            "../impeccable",
            "C:\\Users\\paul\\code",
            "D:/work/repo",
            "\\\\server\\share",
            "impeccable @ Paul's MacBook Pro",
            "very-long-workspace-folder-name-past-forty-characters @ Paul's MacBook Pro",
            "Paul's MacBook Pro",
            "Paul\u{2019}s iMac",
        ] {
            assert_eq!(clean_name(bogus), None, "should filter bogus name {bogus:?}");
            let r = json!({ "harness": "claude-code", "from": bogus, "session": null, "repo": { "key": "k", "label": "impeccable" } });
            assert_eq!(display_name(&r), "claude-code", "bogus from {bogus:?} should fall back to harness");
        }
        for valid in ["t1jp", "t1jp review", "review bot", "ia-simplify", "impeccable-lead", "tab 2"] {
            assert_eq!(clean_name(valid).as_deref(), Some(valid), "should keep valid name {valid:?}");
        }
        let procs = parse_ps("  100     1 Mon Nov 16 09:00:00 2026     /Applications/Claude.app/claude --name ~/code/impeccable @ Paul's MacBook Pro (\n");
        assert_eq!(session_name(&procs[&100]), None);
        assert_eq!(harness_display_label("cursor"), "Grok Build");
        assert_eq!(harness_display_label("cursor-vscode"), "Grok Build");
        assert_eq!(harness_display_label("cursor-agent"), "Grok Build");
        assert_eq!(harness_display_label("antigravity-client"), "Antigravity");
    }

    #[test]
    fn recognises_antigravity_app_language_server_only() {
        let ps = "\
  700     1 Tue Dec  8 10:00:00 2026     /Applications/Antigravity.app/Contents/MacOS/Antigravity
  701   700 Tue Dec  8 10:00:01 2026     /Applications/Antigravity.app/Contents/Resources/bin/language_server --stdio
  702   701 Tue Dec  8 10:00:02 2026     /bin/zsh -c impeccable mcp
  703   702 Tue Dec  8 10:00:02 2026     /Users/u/.impeccable/bin/impeccable mcp
  710     1 Tue Dec  8 10:00:03 2026     /Users/Jane Doe/Applications/Antigravity.app/Contents/Resources/bin/language_server
  720     1 Tue Dec  8 10:00:04 2026     /usr/local/bin/language_server
  721     1 Tue Dec  8 10:00:05 2026     /Applications/Antigravity.app/Contents/Resources/bin/language_server_other
  722     1 Tue Dec  8 10:00:06 2026     /bin/cat /Applications/Antigravity.app/Contents/Resources/bin/language_server
  723     1 Tue Dec  8 10:00:07 2026     /usr/bin/grep -f /Applications/Antigravity.app/Contents/Resources/bin/language_server
";
        let procs = parse_ps(ps);
        for pid in [701, 710] {
            assert!(is_antigravity_app_process(&procs[&pid].args), "pid {pid} should match Antigravity.app language_server");
        }
        assert_eq!(harness_process(&procs, 703).map(|p| p.pid), Some(701));
        for pid in [700, 720, 721, 722, 723] {
            assert!(!is_antigravity_app_process(&procs[&pid].args), "pid {pid} should not match Antigravity.app language_server");
        }
        assert!(agents_with_loop(None, None, &HashMap::new(), || procs.clone()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn joins_open_antigravity_app_loop_records_and_keeps_named_and_agy_cli() {
        let root = std::env::temp_dir().join(format!("impeccable-antigravity-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let running_dir = root.join("running");
        let loop_dir = root.join("loop");
        let repo_a = root.join("repo-a");
        let repo_b = root.join("repo-b");
        std::fs::create_dir_all(&running_dir).unwrap();
        std::fs::create_dir_all(&loop_dir).unwrap();
        std::fs::create_dir_all(&repo_a).unwrap();
        std::fs::create_dir_all(&repo_b).unwrap();

        let server_sec: i64 = 1_796_725_001;
        let mcp_sec: i64 = 1_796_725_005;
        let agy_sec: i64 = 1_796_725_010;
        let server_lstart = format_lstart_local(server_sec).unwrap();
        let mcp_lstart = format_lstart_local(mcp_sec).unwrap();
        let agy_lstart = format_lstart_local(agy_sec).unwrap();

        let ps = format!(
            "  700     1 {server_lstart}     /Applications/Antigravity.app/Contents/MacOS/Antigravity\n\
               701   700 {server_lstart}     /Applications/Antigravity.app/Contents/Resources/bin/language_server --stdio\n\
               702   701 {mcp_lstart}        /Users/u/.impeccable/bin/impeccable mcp\n\
               703   701 {mcp_lstart}        /Users/u/.impeccable/bin/impeccable mcp\n\
               800     1 {agy_lstart}        /usr/local/bin/agy\n\
               801   800 {agy_lstart}        /Users/u/.impeccable/bin/impeccable mcp\n"
        );
        let procs = parse_ps(&ps);

        let write_loop = |name: &str, v: Value| {
            std::fs::write(loop_dir.join(name), v.to_string()).unwrap();
        };
        write_loop(
            "antigravity-sess-1.json",
            json!({
                "harness": "antigravity", "session": "sess-1", "host": "antigravity-app",
                "phase": "open", "pid": 701, "startSec": server_sec, "cwd": repo_a.display().to_string(),
            }),
        );
        // Closed and stale records must not be listed (and must not be deleted).
        write_loop(
            "antigravity-sess-closed.json",
            json!({
                "harness": "antigravity", "session": "sess-closed", "host": "antigravity-app",
                "phase": "closed", "pid": 701, "startSec": server_sec, "cwd": repo_a.display().to_string(),
            }),
        );
        write_loop(
            "antigravity-sess-stale.json",
            json!({
                "harness": "antigravity", "session": "sess-stale", "host": "antigravity-app",
                "phase": "open", "pid": 701, "startSec": server_sec - 5, "cwd": repo_a.display().to_string(),
            }),
        );
        // CLI hook record (no host: "antigravity-app"): ignored here.
        write_loop(
            "antigravity-sess-cli.json",
            json!({ "harness": "antigravity", "session": "sess-cli", "phase": "open", "pid": 800, "startSec": agy_sec }),
        );

        let env = HashMap::new();
        // With only agy CLI's MCP running (pid 801 under agy pid 800), Antigravity.app's chat is connected: false
        // and the agy CLI MCP row is kept.
        std::fs::write(
            running_dir.join("801.json"),
            json!({
                "v": 1, "pid": 801, "start": agy_lstart,
                "parent": { "pid": 800, "start": agy_lstart },
                "harness": "antigravity-client", "session": null, "from": null,
                "cwd": repo_b.display().to_string(), "repo": null, "since": agy_sec
            })
            .to_string(),
        )
        .unwrap();
        let agy_only = agents_with_loop(Some(&running_dir), Some(&loop_dir), &env, || procs.clone());
        assert_eq!(agy_only.len(), 2, "{agy_only:?}");
        let agy_row = agy_only.iter().find(|a| a["pid"] == 801).expect("agy CLI row kept");
        assert_eq!(agy_row["name"], "antigravity-client");
        assert_eq!(agy_row["connected"], true);
        let app_row = agy_only.iter().find(|a| a["key"] == "antigravity:sess-1").expect("app chat emitted");
        assert_eq!(app_row["name"], "antigravity");
        assert_eq!(app_row["harness"], "antigravity");
        assert_eq!(app_row["connected"], false);

        // Add an unnamed Antigravity.app MCP (pid 702) and a named Antigravity.app MCP (pid 703, `from: "ia-simplify"`).
        // The unnamed shared app MCP (702) is suppressed; the named app MCP (703), agy CLI (801), and joined chat stay.
        std::fs::write(
            running_dir.join("702.json"),
            json!({
                "v": 1, "pid": 702, "start": mcp_lstart,
                "parent": { "pid": 701, "start": server_lstart },
                "harness": "antigravity-client", "session": null, "from": null,
                "cwd": "/", "repo": null, "since": mcp_sec,
                "tools": "signed_in", "tools_at": 42, "issuer": "https://api.impeccable-staging.style"
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            running_dir.join("703.json"),
            json!({
                "v": 1, "pid": 703, "start": mcp_lstart,
                "parent": { "pid": 701, "start": server_lstart },
                "harness": "antigravity-client", "session": null, "from": "ia-simplify",
                "cwd": repo_a.display().to_string(), "repo": null, "since": mcp_sec,
                "tools": "not_listed", "tools_at": 43, "issuer": "https://api.impeccable.style"
            })
            .to_string(),
        )
        .unwrap();
        let online = agents_with_loop(Some(&running_dir), Some(&loop_dir), &env, || procs.clone());
        assert_eq!(online.len(), 3, "{online:?}");
        assert!(online.iter().all(|a| a["pid"] != 702), "unnamed app MCP 702 should be suppressed: {online:?}");
        assert!(online.iter().any(|a| a["pid"] == 703 && a["name"] == "ia-simplify"), "named app MCP 703 kept: {online:?}");
        assert!(online.iter().any(|a| a["pid"] == 801), "agy CLI MCP 801 kept: {online:?}");
        assert!(
            online.iter().any(|a| a["key"] == "antigravity:sess-1" && a["name"] == "antigravity" && a["connected"] == true),
            "joined antigravity-app chat connected: {online:?}"
        );
        assert!(loop_dir.join("antigravity-sess-closed.json").exists());
        assert!(loop_dir.join("antigravity-sess-stale.json").exists());

        let joined = online.iter().find(|a| a["key"] == "antigravity:sess-1").unwrap();
        assert_eq!(joined["tools"], "signed_in", "chat uses the unnamed shared MCP");
        assert_eq!(joined["tools_at"], 42);
        assert_eq!(joined["issuer"], "https://api.impeccable-staging.style");
        let named = online.iter().find(|a| a["pid"] == 703).unwrap();
        assert_eq!(named["tools"], "not_listed", "named session keeps its own tools state");
        assert_eq!(named["tools_at"], 43);
        assert_eq!(named["issuer"], "https://api.impeccable.style");

        // Without open `antigravity-app` Loop records, the unnamed app MCP (702) stays listed as fallback.
        let empty_loop = root.join("loop-empty");
        std::fs::create_dir_all(&empty_loop).unwrap();
        let fallback = agents_with_loop(Some(&running_dir), Some(&empty_loop), &env, || procs.clone());
        assert!(fallback.iter().any(|a| a["pid"] == 702 && a["connected"] == true), "{fallback:?}");

        let _ = std::fs::remove_dir_all(&root);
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
        assert_eq!(offline[0]["name"], "cursor");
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
                "cwd": "/", "repo": null, "since": mcp_sec,
                "issuer": "https://api.impeccable-staging.style"
            })
            .to_string(),
        )
        .unwrap();
        let online = agents_with_loop(Some(&running_dir), Some(&loop_dir), &env, || procs.clone());
        assert_eq!(online.len(), 2, "{online:?}");
        assert!(online.iter().all(|a| a["issuer"] == "https://api.impeccable-staging.style"));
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
        assert_eq!(fallback[0]["issuer"], "https://api.impeccable-staging.style");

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

    #[test]
    fn clean_name_keeps_human_at_names_and_trims_leading_spaces_before_truncating() {
        // Human names containing ` @ ` or `.local` in task text are kept; path/machine window titles are dropped.
        assert_eq!(clean_name("review @ checkout").as_deref(), Some("review @ checkout"));
        assert_eq!(clean_name("fix .local discovery").as_deref(), Some("fix .local discovery"));
        assert_eq!(clean_name("~/code/impeccable @ Paul's MacBook Pro ("), None);
        assert_eq!(clean_name("code/impeccable @ devbox"), None);
        assert_eq!(clean_name("project @ devbox.local"), None);
        assert_eq!(clean_name("project @ Paul\u{2019}s MacBook Air"), None);

        // Leading whitespace is trimmed before the 40-char cap so blank prefixes never truncate to spaces.
        let padded = format!("{}review-session", " ".repeat(45));
        assert_eq!(clean_name(&padded).as_deref(), Some("review-session"));
        assert_eq!(clean_name(&" ".repeat(45)), None);
    }

    #[cfg(unix)]
    #[test]
    fn desktop_chats_match_owning_app_instance_and_report_unknown_when_ambiguous() {
        let root = std::env::temp_dir().join(format!("impeccable-presence-owners-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let running_dir = root.join("running");
        let loop_dir = root.join("loop");
        let repo_a = root.join("repo-a");
        let repo_b = root.join("repo-b");
        let repo_c = root.join("repo-c");
        std::fs::create_dir_all(&running_dir).unwrap();
        std::fs::create_dir_all(&loop_dir).unwrap();
        std::fs::create_dir_all(&repo_a).unwrap();
        std::fs::create_dir_all(&repo_b).unwrap();
        std::fs::create_dir_all(&repo_c).unwrap();

        let sec: i64 = 1_796_726_001;
        let lstart = format_lstart_local(sec).unwrap();
        // Two separate Cursor instances: the second (pid 800) is launched from a shell (pid 550)
        // inside the first Cursor instance's integrated terminal (pid 500), plus one Antigravity
        // instance with two conflicting MCP servers under the same language_server.
        let ps = format!(
            "  100     1 {lstart}     /bin/zsh\n\
               500   100 {lstart}     /Applications/Cursor.app/Contents/MacOS/Cursor\n\
               501   500 {lstart}     /Applications/Cursor.app/Contents/Resources/app/resources/helpers/node /Applications/Cursor.app/Contents/Resources/app/extensions/cursor-agent-host/dist/agent-host-daemon/dist/bin/daemon.cjs\n\
               550   500 {lstart}     /bin/zsh\n\
               599   500 {lstart}     /Applications/Cursor.app/Contents/Frameworks/Cursor Helper.app/Contents/MacOS/Cursor Helper --type=utility\n\
               600   599 {lstart}     /Users/u/.impeccable/bin/impeccable mcp\n\
               800   550 {lstart}     /Applications/Cursor.app/Contents/MacOS/Cursor\n\
               801   800 {lstart}     /Applications/Cursor.app/Contents/Resources/app/resources/helpers/node /Applications/Cursor.app/Contents/Resources/app/extensions/cursor-agent-host/dist/agent-host-daemon/dist/bin/daemon.cjs\n\
               899   800 {lstart}     /Applications/Cursor.app/Contents/Frameworks/Cursor Helper.app/Contents/MacOS/Cursor Helper --type=utility\n\
               900   899 {lstart}     /Users/u/.impeccable/bin/impeccable mcp\n\
               700   100 {lstart}     /Applications/Antigravity.app/Contents/MacOS/Antigravity\n\
               701   700 {lstart}     /Applications/Antigravity.app/Contents/Resources/bin/language_server --stdio\n\
               702   701 {lstart}     /Users/u/.impeccable/bin/impeccable mcp\n\
               703   701 {lstart}     /Users/u/.impeccable/bin/impeccable mcp\n"
        );
        let procs = parse_ps(&ps);

        std::fs::write(
            loop_dir.join("cursor-a.json"),
            json!({
                "harness": "cursor", "session": "a", "host": "cursor-app",
                "phase": "open", "pid": 501, "startSec": sec, "cwd": repo_a.display().to_string(),
            }).to_string(),
        ).unwrap();
        std::fs::write(
            loop_dir.join("cursor-b.json"),
            json!({
                "harness": "cursor", "session": "b", "host": "cursor-app",
                "phase": "open", "pid": 801, "startSec": sec, "cwd": repo_b.display().to_string(),
            }).to_string(),
        ).unwrap();
        std::fs::write(
            loop_dir.join("antigravity-c.json"),
            json!({
                "harness": "antigravity", "session": "c", "host": "antigravity-app",
                "phase": "open", "pid": 701, "startSec": sec, "cwd": repo_c.display().to_string(),
            }).to_string(),
        ).unwrap();

        // Cursor instance 500 is signed_in on prod; instance 800 is signed_out on staging.
        std::fs::write(
            running_dir.join("600.json"),
            json!({
                "v": 1, "pid": 600, "start": lstart,
                "parent": { "pid": 599, "start": lstart },
                "harness": "cursor-vscode", "session": null, "from": null,
                "cwd": "/", "repo": null, "since": sec,
                "issuer": "https://api.impeccable.style", "tools": "signed_in", "tools_at": sec
            }).to_string(),
        ).unwrap();
        std::fs::write(
            running_dir.join("900.json"),
            json!({
                "v": 1, "pid": 900, "start": lstart,
                "parent": { "pid": 899, "start": lstart },
                "harness": "cursor-vscode", "session": null, "from": null,
                "cwd": "/", "repo": null, "since": sec,
                "issuer": "https://api.impeccable-staging.style", "tools": "signed_out", "tools_at": sec
            }).to_string(),
        ).unwrap();
        // Antigravity instance 700 has two unnamed MCP servers with conflicting status.
        std::fs::write(
            running_dir.join("702.json"),
            json!({
                "v": 1, "pid": 702, "start": lstart,
                "parent": { "pid": 701, "start": lstart },
                "harness": "antigravity-client", "session": null, "from": null,
                "cwd": "/", "repo": null, "since": sec,
                "issuer": "https://api.impeccable.style", "tools": "signed_in", "tools_at": sec
            }).to_string(),
        ).unwrap();
        std::fs::write(
            running_dir.join("703.json"),
            json!({
                "v": 1, "pid": 703, "start": lstart,
                "parent": { "pid": 701, "start": lstart },
                "harness": "antigravity-client", "session": null, "from": null,
                "cwd": "/", "repo": null, "since": sec,
                "issuer": "https://api.impeccable-staging.style", "tools": "signed_out", "tools_at": sec
            }).to_string(),
        ).unwrap();

        let rows = agents_with_loop(Some(&running_dir), Some(&loop_dir), &HashMap::new(), || procs.clone());
        let chat_a = rows.iter().find(|r| r["key"] == "cursor:a").expect("cursor:a");
        let chat_b = rows.iter().find(|r| r["key"] == "cursor:b").expect("cursor:b");
        let chat_c = rows.iter().find(|r| r["key"] == "antigravity:c").expect("antigravity:c");

        assert_eq!(chat_a["issuer"], "https://api.impeccable.style");
        assert_eq!(chat_a["tools"], "signed_in");
        assert_eq!(chat_b["issuer"], "https://api.impeccable-staging.style");
        assert_eq!(chat_b["tools"], "signed_out");
        assert_eq!(chat_c["connected"], true);
        assert!(chat_c.get("issuer").is_none(), "conflicting MCP records must report unknown issuer: {chat_c}");
        assert!(chat_c.get("tools").is_none(), "conflicting MCP records must report unknown tools: {chat_c}");

        // Presence::save refuses a symlinked running directory without writing through it.
        let target = root.join("outside-target");
        std::fs::create_dir_all(&target).unwrap();
        let link_dir = root.join("running-link");
        std::os::unix::fs::symlink(&target, &link_dir).unwrap();
        let p = Presence {
            file: link_dir.join("999.json"),
            record: json!({"v": 1}),
            served_tools: false,
            authenticated: None,
        };
        assert!(!p.save(&link_dir), "save must refuse symlinked running directory");
        assert!(std::fs::read_dir(&target).unwrap().next().is_none());

        let _ = std::fs::remove_dir_all(&root);
    }
}
