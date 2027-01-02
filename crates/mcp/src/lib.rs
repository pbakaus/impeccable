//! `impeccable mcp`: the one Impeccable MCP server an agent runs, over stdio (REN-2053).
//!
//! Each agent starts its own process. It answers MCP's JSON-RPC, one message per line, and proxies every request to
//! the account service's `/mcp` under the CLI's own sign-in (`impeccable_account::session::Session`, which refreshes
//! a stale access token under the machine-wide lifecycle lock). So an agent never signs in itself, and a new scope
//! is asked for once, for the CLI.
//!
//! When a sign-in this machine had is gone (revoked, expired past refresh, or missing a scope the call needs), the call
//! is held: the agent gets "Waiting for you to approve in the browser" as progress, the CLI's own loopback sign-in
//! opens the browser, and the call is retried once. Without a browser (SSH, or no display) the answer is one line
//! naming `impeccable login`. Only one sign-in runs on the machine at a time: a second agent's call waits for it.
//!
//! A machine that is not signed in (never was, or signed out) opens nothing for a call: the answer is at once, one
//! line saying so and naming `impeccable_sign_in`, or without a browser the one line naming `impeccable login`. Only
//! that tool opens the browser for it, when the person asks. A refused refresh signs the machine out, so only the call
//! that meets it is held; later calls answer as signed out.
//!
//! stdout carries MCP frames only; diagnostics go to stderr. No token, authorization code, `state` or authorization
//! URL is ever written to either.
pub mod asset;
pub mod attach;
pub mod browser;
pub mod claims;
pub(crate) mod confined;
pub mod host_setup;
pub mod lease;
pub mod page_agent;
pub mod presence;
pub mod round;

use impeccable_account::{config::Account, http::ApiError, session::{Session, SessionError}};
use impeccable_common::Io;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// What the agent reads while the person approves in the browser.
pub const WAITING: &str = "Waiting for you to approve in the browser";
/// The answer when nobody approved in time.
pub const NOT_APPROVED: &str = "Waiting for you to approve in the browser. Approve it there, then ask again.";
/// The answer where no browser can open (SSH, no display).
pub const NO_BROWSER: &str = "Sign in again: run `npx impeccable login`";
/// The answer to any call but the sign-in tool on a machine that is not signed in and can open a browser: at once, and
/// nothing opens. Where no browser can open it is [`NO_BROWSER`].
pub const NOT_SIGNED_IN: &str = "Not signed in to Impeccable. Ask the person whether to sign in, and if they say yes, call impeccable_sign_in.";
/// The sign-in tool a signed-out list always carries: the way to Impeccable's own tools. Calling it signs in (the held
/// path, and the only call that opens the browser for a machine that is not signed in), and the agent is then told its
/// tools changed.
pub const SIGN_IN_TOOL: &str = "impeccable_sign_in";
fn sign_in_tool() -> Value {
    json!({ "name": SIGN_IN_TOOL, "description": "Sign in to Impeccable to use its tools (Loop, taste, journeys, personas). Opens the person's browser once.",
        "inputSchema": { "type": "object", "properties": {} } })
}
/// How long a held call waits for the person's approval.
pub const SIGN_IN_WAIT: Duration = Duration::from_secs(5 * 60);
const PROTOCOL: &str = "2025-06-18";

/// Why a call to the account service did not answer.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// The sign-in is gone or expired: signing in again may fix it.
    Auth,
    /// The service answered 403 `insufficient_scope` for a scope that signing in again may grant,
    /// carrying the sign-in `login` captured when the refused request ran.
    InsufficientScope(Option<u64>),
    /// A tool cannot run on this sign-in and re-authenticating will not change that; returned to
    /// the agent as a plain non-blocking tool message without opening a browser.
    Unavailable(String),
    /// Anything else, in words safe to show (never a token).
    Other(String),
}

/// The account service's `/mcp`, and the CLI's own sign-in to it. Shared by every call in flight, each on its own
/// thread, so one waiting on the service (or on the person) never holds up another (REN-1633).
pub trait Upstream: Send + Sync {
    fn call(&self, request: &Value) -> Result<Value, Failure>;
    /// Like [`call`], also returning the sign-in login id whose token actually sent the request.
    fn call_recording_login(&self, request: &Value) -> Result<(Value, Option<u64>), Failure> {
        let login = self.signed_in_as();
        self.call(request).map(|reply| (reply, login))
    }
    /// Like [`call`], refusing with [`Failure::Auth`] inside the call path whenever the loaded session's login differs
    /// from `expected_login`, so a concurrent account switch never sends a deferred or Studio call under another login.
    fn call_pinned(&self, request: &Value, expected_login: Option<u64>) -> Result<Value, Failure> {
        if self.signed_in_as() != expected_login {
            return Err(Failure::Auth);
        }
        self.call(request)
    }
    /// Sign in again (or wait for another agent's sign-in). `Err` carries the line the agent reads.
    fn sign_in(&self) -> Result<(), String>;
    /// Whether a browser can open here; without one nobody is told to wait, and the answer is the one line.
    fn browser(&self) -> bool {
        true
    }
    /// PUT an artifact asset's bytes to the signed address the service reserved (`asset`); Err is the line the agent
    /// reads.
    fn upload(&self, _url: &str, _content_type: &str, _bytes: &[u8]) -> Result<(), String> {
        Err("Uploads aren't available here.".into())
    }
    /// Which sign-in is current (None signed out): a kept result is served only to the sign-in that fetched it.
    fn signed_in_as(&self) -> Option<u64> {
        None
    }
    /// Allowed Studio web origins for interactive artifact links returned by `artifact.create`.
    fn studio_origins(&self) -> Vec<String> {
        vec!["https://app.impeccable.style".into(), "https://impeccable.style".into()]
    }
    /// Record that `request` still returned `insufficient_scope` under `failed_login` after a
    /// fresh sign-in (which started from `prior_login`), so repeated Taste calls on the same
    /// sign-in return a plain fallback message instead of looping the browser.
    fn note_ungranted(&self, _prior_login: Option<u64>, _failed_login: Option<u64>, _request: &Value) {}
    /// The last result the service gave the current sign-in for `kind` (`initialize` or `tools/list`), for a start
    /// it doesn't answer in time.
    fn kept(&self, _kind: &str) -> Option<Value> {
        None
    }
    /// Generic service schemas from any earlier login, used only for signed-out lists.
    fn kept_tools_any_login(&self) -> Option<Value> {
        None
    }
    /// Attach the session record without extending its lifetime beyond the session.
    fn presence(&self, _record: std::sync::Weak<Mutex<presence::Presence>>) {}
    /// Keep a result the service gave for `kind` to the sign-in `by`; dropped when that sign-in is no longer current.
    fn keep(&self, _kind: &str, _result: &Value, _by: Option<u64>) {}
    /// This session's claim on its Loop inbox (REN-2503), started at `initialize` from where the agent runs. Every
    /// call to the service carries its instance while the claim is held.
    fn claims(&self, _here: Option<(&HashMap<String, String>, &std::path::Path)>) -> Option<Arc<claims::Claims>> {
        None
    }
}

/// How long the session waits. `start`: on the service for `initialize` and `tools/list`, before answering from what
/// it kept (Claude Code gives up on a server whose start takes 30 s). `call`: for any other call's answer; a call held
/// for the person's sign-in gets `SIGN_IN_WAIT` more.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub start: Duration,
    pub call: Duration,
    /// An `artifact.asset` call's: up to 50 MB, at the upload client's ten minutes.
    pub upload: Duration,
    /// Added once a call is held for the person's sign-in.
    pub hold: Duration,
    /// A browser call's, from when it is queued: the relay's own wait (a site approval), and a little more.
    pub browser: Duration,
    /// How long the late-picture watcher waits for each shot to land after a post-first design round.
    pub late_shot: Duration,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            start: Duration::from_secs(5),
            call: Duration::from_secs(90),
            upload: Duration::from_secs(660),
            hold: SIGN_IN_WAIT,
            browser: Duration::from_secs(6 * 60 + 30),
            late_shot: Duration::from_secs(1200),
        }
    }
}

/// What a call past its deadline answers.
pub const TIMED_OUT: &str = "Impeccable didn't answer in time. Try again in a minute.";

/// `impeccable mcp`: serve stdin until it closes.
pub fn run(args: &[String], io: &mut Io) -> i32 {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        let _ = writeln!(io.stdout, "impeccable mcp: the Impeccable MCP server, over stdio, for a coding agent.\nAgents start it themselves; `impeccable install` adds it.");
        return 0;
    }
    let browser = can_open_browser(&io.env);
    let upstream: Arc<dyn Upstream> = Arc::new(service_in(io.env.clone(), Some(io.cwd.clone()), browser, Box::new(open_browser)));
    let socket = browser::socket_path(&io.env);
    let here = (io.env.clone(), io.cwd.clone());
    let input = std::io::BufReader::new(std::io::stdin());
    serve_session(input, &mut io.stdout, &mut io.stderr, upstream, socket.as_deref(), Some((&here.0, &here.1)));
    0
}

/// Chrome starts the binary as the extension's native-messaging host with the extension's origin first: relay
/// until the extension closes. Any other origin is refused (Chrome's own manifest also admits only ours).
pub fn native_host(args: &[String], io: &mut Io) -> i32 {
    if !args.first().is_some_and(|a| browser::is_extension_origin(a)) {
        let _ = writeln!(io.stderr, "impeccable: not the Impeccable extension");
        return 2;
    }
    let Some(socket) = browser::socket_path(&io.env) else {
        let _ = writeln!(io.stderr, "impeccable: no home folder for the browser relay, or its path is too long");
        return 1;
    };
    match browser::host(&socket, std::io::stdin(), std::io::stdout()) {
        Ok(()) => 0,
        Err(e) => {
            let _ = writeln!(io.stderr, "impeccable: browser relay: {e}");
            1
        }
    }
}

/// Answer each JSON-RPC line from `input` on `out`.
pub fn serve(input: impl BufRead + Send, out: &mut dyn Write, err: &mut dyn Write, upstream: Arc<dyn Upstream>) {
    serve_with(input, out, err, upstream, None);
}

/// `serve`, with the browser relay's socket: its tools are listed while the relay is up and free, and called over it.
pub fn serve_with(input: impl BufRead + Send, out: &mut dyn Write, err: &mut dyn Write, upstream: Arc<dyn Upstream>, socket: Option<&std::path::Path>) {
    serve_session(input, out, err, upstream, socket, None);
}

/// `serve_with`, and with `here` (the environment and working folder) this session's presence record (REN-2124):
/// written at `initialize`, named by the first Loop call that names itself, removed when the session ends.
pub fn serve_session(
    input: impl BufRead + Send,
    out: &mut dyn Write,
    err: &mut dyn Write,
    upstream: Arc<dyn Upstream>,
    socket: Option<&std::path::Path>,
    here: Option<(&std::collections::HashMap<String, String>, &std::path::Path)>,
) {
    serve_limited(input, out, err, upstream, socket, here, Limits::default());
}

/// What reaches the session's one writer: lines read, and what calls on their own threads have to say.
enum Msg {
    Line(String),
    Eof,
    /// A call's reply, by its id's text, and the Studio artifact it carries: consumed once the reply is written to
    /// the agent, given back when it never is.
    Done(String, Value, Option<round::Claim>),
    /// A frame for the agent (progress, tools changed).
    Frame(Value),
    /// A line for stderr.
    Note(String),
    /// The call with this id is waiting for the person to sign in: it gets the sign-in's time.
    Holding(String),
}

/// A call in flight: what it asked, and when it stops waiting.
struct InFlight {
    request: Value,
    until: Instant,
    /// The call's own time, which a sign-in hold adds to.
    allowance: Duration,
}

/// `serve_session` with its waits. One thread reads; each call to the service runs on its own; this thread alone
/// writes, keeps the session's state and answers a call that runs past its deadline.
pub fn serve_limited(
    input: impl BufRead + Send,
    out: &mut dyn Write,
    err: &mut dyn Write,
    upstream: Arc<dyn Upstream>,
    socket: Option<&std::path::Path>,
    here: Option<(&std::collections::HashMap<String, String>, &std::path::Path)>,
    limits: Limits,
) {
    let mut agent: Option<String> = None;
    let mut named_from: Option<String> = None;
    let mut attach_from: Option<String> = None;
    // Loop requires a harness with non-blocking wake (or explicit IMPECCABLE_LOOP_WAKE=1 alongside `impeccable loop listen`).
    // Any other client keeps Impeccable's other tools and is listed none of Loop's.
    let mut loop_client: Option<String> = None;
    let wake_override = here.is_some_and(|(env, _)| {
        env.get("IMPECCABLE_LOOP_WAKE")
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
    });
    // Antigravity drops a dotted tool's schema, so it gets every tool under its underscore name (REN-2509), and
    // `renamed` maps each name it was given back to the service's.
    let mut underscores = false;
    let mut renamed: HashMap<String, String> = HashMap::new();
    let mut presence: Option<Arc<Mutex<presence::Presence>>> = None;
    let mut listed_login: Option<Option<u64>> = None;
    let mut check_login_at = Instant::now() + Duration::from_secs(3);
    // Whether this agent holds the browser (its relay connection is open): its browser calls run in order on their own
    // thread, which owns the connection, so a site approval's wait holds up nothing else.
    let driving = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut browser_calls: Option<std::sync::mpsc::Sender<(String, Value, String, Instant)>> = None;
    // Browser calls in flight, by id, and lists that came while one was: a list answers after the browser call before
    // it, as it did when calls ran in turn, so it shows whether this agent now drives.
    let mut browsing: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut deferred: Vec<Value> = Vec::new();
    // Which relay socket was there at the last tools/list (its device, inode and change time, so a relay
    // replacing a crashed one's leftover file counts as new): when that changes (Chrome opened, closed or restarted after the agent
    // listed), the agent is told its tools changed, once. One stat per request, no probe.
    let mut listed_with: Option<Option<(u64, u64, i64, i64)>> = None;
    let relay_there = || socket.and_then(browser::socket_identity);
    let (tx, rx) = std::sync::mpsc::channel::<Msg>();
    let mut flying: HashMap<String, InFlight> = HashMap::new();
    let cwd = here.map(|(_, cwd)| cwd.to_path_buf()).or_else(|| std::env::current_dir().ok());
    // Pin the working-directory handle once for this MCP session so a swapped ancestor
    // directory can never redirect subsequent `artifact.asset` or design-round reads.
    let cwd_dir = cwd
        .as_deref()
        .and_then(|dir| confined::ConfinedDir::open_root(dir).ok())
        .map(Arc::new);
    let mut inbox: Option<Arc<claims::Claims>> = None;
    let mut inbox_asked = false;
    let browser_env = here.and_then(|(env, _)| BrowserEnv::from_env(env));
    // Set from upstream `tools/list`; fail closed until the service advertises each capability.
    let mut round_caps = RoundCaps::default();
    let watching = Arc::new(round::Watching::default());
    std::thread::scope(|scope| {
        let reader = tx.clone();
        scope.spawn(move || {
            for line in input.lines() {
                let Ok(line) = line else { break };
                if reader.send(Msg::Line(line)).is_err() {
                    return;
                }
            }
            let _ = reader.send(Msg::Eof);
        });
        let mut ended = false;
        loop {
            if ended && flying.is_empty() && deferred.is_empty() {
                break;
            }
            let now = Instant::now();
            if now >= check_login_at {
                let login = upstream.signed_in_as();
                if listed_login.is_some_and(|by| by != login) {
                    listed_login = Some(login);
                    let upstream = upstream.clone();
                    let changed = tx.clone();
                    std::thread::spawn(move || {
                        let request = json!({ "jsonrpc": "2.0", "id": "login-refresh", "method": "tools/list" });
                        // Refresh schemas and authentication without holding up stdin or opening a browser.
                        let _ = call_and_keep(upstream.as_ref(), &request, "tools/list");
                        let _ = changed.send(Msg::Frame(json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" })));
                    });
                }
                check_login_at = now + Duration::from_secs(3);
            }
            let wait = flying.values().map(|f| f.until.saturating_duration_since(now)).min().unwrap_or(Duration::from_secs(3))
                .min(check_login_at.saturating_duration_since(now));
            match rx.recv_timeout(wait) {
                Ok(Msg::Eof) => ended = true,
                Ok(Msg::Frame(v)) => frame(out, &v),
                Ok(Msg::Note(line)) => {
                    let _ = writeln!(err, "{line}");
                }
                Ok(Msg::Holding(key)) => {
                    if let Some(f) = flying.get_mut(&key) {
                        f.until = Instant::now() + f.allowance + limits.hold;
                    }
                }
                Ok(Msg::Done(key, mut reply, claim)) => {
                    let mut delivered = false;
                    if let Some(f) = flying.remove(&key) {
                        let handed = inbox.as_deref().map(|c| told(c, &f.request, &mut reply)).unwrap_or_default();
                        // Received means handed over: the receipt follows the written reply, never precedes it.
                        if sent(out, &reply) {
                            delivered = true;
                            if let Some(c) = &inbox {
                                c.received(handed);
                            }
                        }
                    }
                    // A reply that timed out (the agent was told to try again) or couldn't be written never carried
                    // its Studio artifact: the next answer gets it.
                    if let Some(claim) = claim {
                        if delivered { claim.delivered() } else { claim.undelivered() }
                    }
                    if browsing.remove(&key) && browsing.is_empty() {
                        for request in std::mem::take(&mut deferred) {
                            listed_with = Some(relay_there());
                            listed_login = Some(upstream.signed_in_as());
                            let reply = tools_listed(&request, &upstream, limits.start, &tx, err);
                            round_caps.update(&reply);
                            sent_list(out, &named_for(without_loop(listed(reply, &request, socket, browser_env.as_ref(), driving.load(std::sync::atomic::Ordering::SeqCst)), loop_client.as_deref(), wake_override), underscores, &mut renamed), presence.as_ref());
                        }
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    let now = Instant::now();
                    let late: Vec<String> = flying.iter().filter(|(_, f)| f.until <= now).map(|(k, _)| k.clone()).collect();
                    for key in late {
                        if let Some(f) = flying.remove(&key) {
                            let _ = writeln!(err, "impeccable mcp: no answer in time; the agent was told to try again");
                            frame(out, &said(&f.request["id"], &f.request, TIMED_OUT));
                        }
                        if browsing.remove(&key) && browsing.is_empty() {
                            for request in std::mem::take(&mut deferred) {
                                listed_with = Some(relay_there());
                                listed_login = Some(upstream.signed_in_as());
                                let reply = tools_listed(&request, &upstream, limits.start, &tx, err);
                                round_caps.update(&reply);
                                sent_list(out, &named_for(without_loop(listed(reply, &request, socket, browser_env.as_ref(), driving.load(std::sync::atomic::Ordering::SeqCst)), loop_client.as_deref(), wake_override), underscores, &mut renamed), presence.as_ref());
                            }
                        }
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Ok(Msg::Line(line)) => {
                    if line.trim().is_empty() {
                        continue;
                    }
                    let Ok(mut request) = serde_json::from_str::<Value>(&line) else {
                        frame(out, &json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Invalid JSON" } }));
                        continue;
                    };
                    let method = request.get("method").and_then(Value::as_str).unwrap_or("").to_string();
                    // A call reaches the service, and everything below, under the service's own (dotted) name.
                    if method == "tools/call" {
                        dotted(&mut request, &renamed);
                    }
                    if method == "initialize" {
                        let raw_client = request.pointer("/params/clientInfo/name").and_then(Value::as_str);
                        loop_client = Some(raw_client.unwrap_or("").to_string());
                        agent = raw_client.map(agent_label);
                        underscores = raw_client.is_some_and(wants_underscores);
                        if let (Some((env, cwd)), None) = (here, &presence) {
                            presence = presence::Presence::start(env, agent.as_deref().unwrap_or("agent"), cwd)
                                .map(|p| Arc::new(Mutex::new(p)));
                            if let Some(p) = &presence {
                                upstream.presence(Arc::downgrade(p));
                            }
                        }
                        if !std::mem::replace(&mut inbox_asked, true) {
                            inbox = upstream.claims(here);
                        }
                    }
                    if method == "tools/call"
                        && request.pointer("/params/name").and_then(Value::as_str).is_some_and(is_loop_only_tool)
                        && !wake_override
                    {
                        if let (Some(client), Some(id)) = (loop_client.as_deref().filter(|c| !loop_supported(c)), request.get("id")) {
                            let label = client_label(client);
                            frame(
                                out,
                                &said(
                                    id,
                                    &request,
                                    &format!(
                                        "Loop doesn't support non-blocking wake in {label} yet. Use Claude Code, Codex, Antigravity, Grok Build, or opencode, or run `impeccable loop listen` with IMPECCABLE_LOOP_WAKE=1."
                                    ),
                                ),
                            );
                            continue;
                        }
                    }
                    // Local-only `loop.attach`: intercepted BEFORE `named_by` / `presence.named` / `inbox.named`
                    // so passing `from` never initiates an inbox claim or sends any name or path to the server.
                    let attach_tool = method == "tools/call"
                        && request.pointer("/params/name").and_then(Value::as_str).is_some_and(attach::is_attach_tool);
                    if attach_tool {
                        if let Some(explicit) = request
                            .pointer("/params/arguments/from")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            attach_from = Some(explicit.to_string());
                        }
                        if request.get("id").is_some() {
                            let loop_root = here
                                .and_then(|(env, _)| claims::loop_root(env))
                                .or_else(|| {
                                    let home = std::env::var("HOME").ok().filter(|h| h.starts_with('/'))?;
                                    Some(std::path::Path::new(&home).join("Library/Application Support/Impeccable Reviews/Loop"))
                                });
                            let session = here.and_then(|(env, _)| claims::current_session(env));
                            let default_from = attach_from
                                .as_deref()
                                .or(named_from.as_deref())
                                .or(agent.as_deref());
                            let reply = attach::handle(
                                &request,
                                loop_root.as_deref(),
                                session.as_ref().map(|(h, s)| (*h, s.as_str())),
                                default_from,
                                cwd.as_deref(),
                            );
                            frame(out, &reply);
                        }
                        continue;
                    }
                    // The name the session gives itself, before a missing one is filled with the harness's.
                    if let Some(from) = named_by(&request) {
                        named_from = Some(from.clone());
                        if let Some(p) = presence.as_mut() {
                            p.lock().unwrap_or_else(|e| e.into_inner()).named(&from);
                        }
                        if let Some(c) = &inbox {
                            c.named(&from);
                        }
                    }
                    let ticket = inbox.as_ref().filter(|_| is_loop_call(&request)).map(|c| c.called());
                    // A post joins the inbox only if its instance holds the claim as it lands, and an answer's
                    // deliveries are receipted only under it: both wait (on their own thread) for a claim in flight.
                    let waits = matches!(request.pointer("/params/name").and_then(Value::as_str), Some(n) if matches!(loop_name(n).as_str(), "loop.post" | "loop.answer"));
                    let settle = inbox.clone().zip(ticket).filter(|_| waits);
                    asked_as(&mut request, agent.as_deref());
                    if listed_with.is_some_and(|was| was != relay_there()) {
                        frame(out, &json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" }));
                        listed_with = None;
                    }
                    let browser_tool = request.get("method").and_then(Value::as_str) == Some("tools/call")
                        && request.pointer("/params/name").and_then(Value::as_str).is_some_and(browser::is_browser_tool);
                    if let (true, Some(id)) = (browser_tool, request.get("id").cloned()) {
                        let Some(socket) = socket else {
                            let reason = browser_unreachable(None, browser_env.as_ref());
                            frame(out, &said(&id, &request, &reason));
                            continue;
                        };
                        let key = id.to_string();
                        browsing.insert(key.clone());
                        let until = Instant::now() + limits.browser;
                        flying.insert(key.clone(), InFlight { request: request.clone(), until, allowance: limits.browser });
                        let calls = browser_calls.get_or_insert_with(|| {
                            let (calls, queue) = std::sync::mpsc::channel::<(String, Value, String, Instant)>();
                            let (tx, socket, driving, env, upstream) = (tx.clone(), socket.to_path_buf(), driving.clone(), browser_env.clone(), upstream.clone());
                            std::thread::spawn(move || {
                                let mut link: Option<browser::Link> = None;
                                for (key, request, agent, until) in queue {
                                    // Past its deadline the agent was already told it timed out: it never reaches
                                    // the browser, so a retry can't click or type twice.
                                    if Instant::now() >= until {
                                        let _ = tx.send(Msg::Done(key, said(&request["id"], &request, TIMED_OUT), None));
                                        continue;
                                    }
                                    let reply = browsed(&request, &socket, env.as_ref(), &agent, &upstream, &mut link).unwrap_or(Value::Null);
                                    driving.store(link.is_some(), std::sync::atomic::Ordering::SeqCst);
                                    let _ = tx.send(Msg::Done(key, reply, None));
                                }
                            });
                            calls
                        });
                        let _ = calls.send((key, request, agent.clone().unwrap_or_else(|| "Your agent".into()), until));
                        continue;
                    }
                    // A notification is never answered, nor passed on.
                    let Some(id) = request.get("id").cloned() else { continue };
                    match method.as_str() {
                        "ping" => frame(out, &json!({ "jsonrpc": "2.0", "id": id, "result": {} })),
                        "initialize" => frame(out, &started(&request, &upstream, limits.start)),
                        "tools/list" if !browsing.is_empty() => deferred.push(request),
                        "tools/list" => {
                            listed_with = Some(relay_there());
                            listed_login = Some(upstream.signed_in_as());
                            let reply = tools_listed(&request, &upstream, limits.start, &tx, err);
                            round_caps.update(&reply);
                            sent_list(out, &named_for(without_loop(listed(reply, &request, socket, browser_env.as_ref(), driving.load(std::sync::atomic::Ordering::SeqCst)), loop_client.as_deref(), wake_override), underscores, &mut renamed), presence.as_ref());
                        }
                        _ => {
                            let key = id.to_string();
                            let upload = method == "tools/call" && request.pointer("/params/name") == Some(&json!(asset::NAME));
                            let a_round = is_round(&request);
                            let a_loop_answer = is_loop_answer(&request);
                            if is_loop_withdraw(&request) {
                                let card_id = request.pointer("/params/arguments/id").and_then(Value::as_str);
                                watching.clear(card_id, None);
                            }
                            let allowance = if upload || a_round { limits.upload } else { limits.call };
                            flying.insert(key.clone(), InFlight { request: request.clone(), until: Instant::now() + allowance, allowance });
                            let (upstream, tx, cwd, cwd_dir, watching) = (upstream.clone(), tx.clone(), cwd.clone(), cwd_dir.clone(), watching.clone());
                            let late_budget = limits.late_shot;
                            // Detached: a call stuck on the service is answered at its deadline, and never holds the
                            // session open past it.
                            std::thread::spawn(move || {
                                if let Some((c, ticket)) = settle {
                                    c.settle(ticket, Duration::from_secs(5));
                                }
                                let (reply, claim) = if upload {
                                    (uploaded(&request, &key, &tx, upstream.as_ref(), cwd.as_deref(), cwd_dir.as_deref()), None)
                                } else if a_round {
                                    (rounded(&request, &key, &tx, &upstream, cwd_dir.as_deref(), round_caps, late_budget, &watching), None)
                                } else if a_loop_answer {
                                    answered(&request, &key, &tx, upstream.as_ref(), &watching)
                                } else {
                                    (answer(&request, &key, &tx, upstream.as_ref()), None)
                                };
                                // A session already gone drops the message, and with it the claim, which gives the
                                // artifact back.
                                let _ = tx.send(Msg::Done(key, reply, claim));
                            });
                        }
                    }
                }
            }
        }
        // The browser thread ends once its queue closes; the reader once input does.
        drop(browser_calls.take());
        drop(rx);
    });
    // The session ended: stop any late-picture watchers and release the inbox.
    watching.stop();
    if let Some(c) = inbox {
        c.stop();
    }
}

/// A call to a Loop tool, by either name (`loop.*`, or `needs_you.*` until REN-2759).
fn is_loop_call(request: &Value) -> bool {
    request.get("method").and_then(Value::as_str) == Some("tools/call")
        && request.pointer("/params/name").and_then(Value::as_str).is_some_and(is_loop_tool)
}

/// A Needs-you reply as the agent reads it: with the claim's one line, if it has one to say. Returns the deliveries a
/// `needs_you.answer` hands the agent.
fn told(inbox: &claims::Claims, request: &Value, reply: &mut Value) -> Vec<String> {
    if !is_loop_call(request) {
        return Vec::new();
    }
    if let Some(content) = reply.pointer_mut("/result/content").and_then(Value::as_array_mut) {
        if let Some(note) = inbox.take_note() {
            content.push(json!({ "type": "text", "text": note }));
        }
    }
    handed(request, reply)
}

/// The deliveries a reply hands the agent: a `loop.answer`'s, and those of a round posted with `wait_seconds`, whose
/// reply carries its card's answer and is receipted like any answer.
fn handed(request: &Value, reply: &Value) -> Vec<String> {
    match reply.get("result") {
        Some(result) if is_round(request) || request.pointer("/params/name").and_then(Value::as_str).is_some_and(|n| loop_name(n) == "loop.answer") => claims::deliveries(result),
        _ => Vec::new(),
    }
}

/// The reply to `initialize`. Who we are is ours; what the service tells the model (its instructions) is passed on
/// when it answers within `wait`, else what it said last time. Starting an agent never opens a browser.
fn started(request: &Value, upstream: &Arc<dyn Upstream>, wait: Duration) -> Value {
    let asked = request.pointer("/params/protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL);
    let mut result = match within(upstream, request, wait, "initialize", None) {
        Some(Ok(reply)) => reply.get("result").cloned().unwrap_or_else(|| json!({})),
        // What was kept may be another client's start: this client gets its own version.
        _ => match upstream.kept("initialize") {
            Some(mut kept) => {
                kept["protocolVersion"] = json!(asked);
                kept
            }
            None => json!({ "protocolVersion": asked }),
        },
    };
    // Where Loop's tools are, this proxy lists `loop.attach` too (`listed`): say when to use it, once.
    if cfg!(unix) {
        if let Some(text) = result["instructions"].as_str().filter(|t| t.contains("loop.post") && !t.contains(attach::NAME)) {
            result["instructions"] = json!(format!("{text}\n\n{}", attach::INSTRUCTION));
        }
    }
    result["serverInfo"] = json!({ "name": "Impeccable", "version": env!("CARGO_PKG_VERSION") });
    result["capabilities"] = json!({ "tools": { "listChanged": true } });
    if result.get("protocolVersion").is_none() {
        result["protocolVersion"] = json!(asked);
    }
    json!({ "jsonrpc": "2.0", "id": request["id"], "result": result })
}

/// The reply to `tools/list`. Part of every agent's start, so it never opens a browser and never waits past `wait`:
/// signed out, the sign-in tool accompanies any kept service schemas; slow, the list kept from last time, and the agent hears its tools changed
/// once the service answers.
fn tools_listed(request: &Value, upstream: &Arc<dyn Upstream>, wait: Duration, tx: &std::sync::mpsc::Sender<Msg>, err: &mut dyn Write) -> Value {
    let id = &request["id"];
    let ok = |result: Value| json!({ "jsonrpc": "2.0", "id": id, "result": result });
    match within(upstream, request, wait, "tools/list", Some(tx.clone())) {
        Some(Ok(reply)) => reply,
        Some(Err(Failure::Auth | Failure::InsufficientScope(_))) => {
            let _ = writeln!(err, "impeccable mcp: not signed in; Impeccable's tools appear once you sign in");
            ok(signed_out_tools(upstream.as_ref()))
        }
        Some(Err(f)) => upstream.kept("tools/list").map(ok).unwrap_or_else(|| failed(id, f)),
        None => {
            let _ = writeln!(err, "impeccable mcp: Impeccable is slow to answer; listing the tools it gave last time");
            ok(upstream.kept("tools/list").unwrap_or_else(|| {
                if upstream.signed_in_as().is_none() {
                    signed_out_tools(upstream.as_ref())
                } else {
                    json!({ "tools": [] })
                }
            }))
        }
    }
}

/// Always retain the way to sign in, even when schemas came from an older login (REN-3956, REN-2878).
fn signed_out_tools(upstream: &dyn Upstream) -> Value {
    let mut tools = vec![sign_in_tool()];
    if let Some(kept) = upstream.kept_tools_any_login() {
        if let Some(old) = kept["tools"].as_array() {
            tools.extend(old.iter().filter(|t| t["name"] != SIGN_IN_TOOL).cloned());
        }
    }
    json!({ "tools": tools })
}

/// `request` to the service, answered within `wait` or None. The call runs on; when it answers it keeps the result as
/// `kind`, and, given `changed`, tells the agent its tools changed if it answered late.
fn within(upstream: &Arc<dyn Upstream>, request: &Value, wait: Duration, kind: &'static str, changed: Option<std::sync::mpsc::Sender<Msg>>) -> Option<Result<Value, Failure>> {
    let (done, answered) = std::sync::mpsc::channel();
    let late = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (upstream, request, flag) = (upstream.clone(), request.clone(), late.clone());
    std::thread::spawn(move || {
        let got = call_and_keep(upstream.as_ref(), &request, kind);
        if (got.as_ref().ok().is_some_and(|reply| reply.get("result").is_some())
            || (matches!(got, Err(Failure::Auth | Failure::InsufficientScope(_))) && kind == "tools/list"))
            && flag.load(std::sync::atomic::Ordering::SeqCst)
        {
            if let Some(tx) = changed {
                let _ = tx.send(Msg::Frame(json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" })));
            }
        }
        let _ = done.send(got);
    });
    match answered.recv_timeout(wait) {
        Ok(got) => Some(got),
        Err(_) => {
            late.store(true, std::sync::atomic::Ordering::SeqCst);
            None
        }
    }
}

/// One non-interactive call and its kept startup schemas, shared by bounded startup and login refreshes.
fn call_and_keep(upstream: &dyn Upstream, request: &Value, kind: &str) -> Result<Value, Failure> {
    let by = upstream.signed_in_as();
    let got = upstream.call(request);
    let kept = match &got {
        Ok(reply) => reply.get("result").cloned(),
        Err(Failure::Auth | Failure::InsufficientScope(_)) if kind == "tools/list" => Some(signed_out_tools(upstream)),
        Err(_) => None,
    };
    if let Some(result) = kept {
        // REN-2878: late Auth must retain the sign-in tool as well as any older service schemas.
        upstream.keep(kind, &result, by);
    }
    got
}

/// Whether the service's `tools/list` reply advertises `_meta.latePictures: true` on `loop.post` (None when the reply
/// carries no tool list at all, e.g. an error frame).
fn has_late_pictures(reply: &Value) -> Option<bool> {
    let list = reply.pointer("/result/tools").and_then(Value::as_array)?;
    Some(
        list.iter()
            .filter(|t| t["name"].as_str().is_some_and(|n| loop_name(n) == "loop.post"))
            .any(|t| t.pointer("/_meta/latePictures") == Some(&Value::Bool(true))),
    )
}

/// Upstream capabilities learned from `tools/list` that govern round posting and Studio publication.
#[derive(Clone, Copy, Default)]
struct RoundCaps {
    late_pictures: bool,
    artifact_create: bool,
    artifact_asset: bool,
    loop_reply: bool,
}

impl RoundCaps {
    fn update(&mut self, reply: &Value) {
        if let Some(flag) = has_late_pictures(reply) {
            self.late_pictures = flag;
        }
        if let Some(flag) = has_tool(reply, "artifact.create") {
            self.artifact_create = flag;
        }
        if let Some(flag) = has_tool(reply, asset::NAME) {
            self.artifact_asset = flag;
        }
        if let Some(flag) = has_loop_tool(reply, "loop.reply") {
            self.loop_reply = flag;
        }
    }
}

/// Whether the service's `tools/list` reply advertises `name` (None when the reply carries no tool list).
fn has_tool(reply: &Value, name: &str) -> Option<bool> {
    let list = reply.pointer("/result/tools").and_then(Value::as_array)?;
    Some(list.iter().any(|t| t["name"].as_str() == Some(name)))
}

/// Whether the service's `tools/list` reply advertises a Loop tool matching `canonical` (including legacy aliases).
fn has_loop_tool(reply: &Value, canonical: &str) -> Option<bool> {
    let list = reply.pointer("/result/tools").and_then(Value::as_array)?;
    Some(list.iter().any(|t| t["name"].as_str().is_some_and(|n| loop_name(n) == canonical)))
}

/// A tool list as the agent sees it. The service's own `artifact.asset` takes a digest; the agent gets this one, which
/// takes a file. Browser tools are listed while this agent drives, while the relay is up (free or busy), or on a
/// desktop with a supported Chromium browser installed so an unreachable bridge returns its one-line cause and fix.
/// Local tools don't wait on the account service: when its list fails, they're the list.
fn listed(mut reply: Value, request: &Value, socket: Option<&std::path::Path>, browser_env: Option<&BrowserEnv>, driving: bool) -> Value {
    if let Some(list) = reply.pointer_mut("/result/tools").and_then(Value::as_array_mut) {
        if let Some(at) = list.iter().position(|t| t["name"] == asset::NAME) {
            list[at] = asset::tool();
        }
        // A design round posts through the `loop.post` the service listed, and only there: a list without it
        // (signed out, no Loop) gains nothing.
        let mut has_loop_post = false;
        let has_loop_attach = list.iter().any(|t| t["name"].as_str().is_some_and(attach::is_attach_tool));
        for tool in list.iter_mut().filter(|t| t["name"].as_str().is_some_and(|n| loop_name(n) == "loop.post")) {
            has_loop_post = true;
            let late = tool.pointer("/_meta/latePictures") == Some(&Value::Bool(true));
            if let Some(properties) = tool.pointer_mut("/inputSchema/properties").and_then(Value::as_object_mut) {
                properties.insert(round::FIELD.into(), round::property(late));
            }
        }
        if has_loop_post && !has_loop_attach {
            list.push(attach::tool());
        }
    }
    let show_browser = driving
        || socket.is_some_and(|s| browser::probe(s).is_up())
        || browser_env.is_some_and(BrowserEnv::should_list);
    if show_browser {
        match reply.pointer_mut("/result/tools").and_then(Value::as_array_mut) {
            Some(list) => list.extend(browser::tools()),
            None => reply = json!({ "jsonrpc": "2.0", "id": request["id"], "result": { "tools": browser::tools() } }),
        }
    }
    reply
}

/// Paths used to decide whether local browser tools belong on `tools/list` and why an unreachable
/// bridge isn't answering (missing Chrome host registration vs Chrome/extension disconnected).
#[derive(Clone)]
struct BrowserEnv {
    user_home: PathBuf,
    impeccable_home: PathBuf,
    config_home: Option<PathBuf>,
    can_open_browser: bool,
}

impl BrowserEnv {
    fn from_env(env: &HashMap<String, String>) -> Option<Self> {
        let impeccable_home = impeccable_account::config::impeccable_home(env)?;
        let user_home = env
            .get("HOME")
            .filter(|h| !h.is_empty())
            .map(PathBuf::from)
            .or_else(|| impeccable_home.parent().map(std::path::Path::to_path_buf))?;
        let config_home = env
            .get("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        Some(Self {
            user_home,
            impeccable_home,
            config_home,
            can_open_browser: can_open_browser(env),
        })
    }

    fn should_list(&self) -> bool {
        cfg!(unix)
            && self.can_open_browser
            && (host_setup::registered(&self.user_home, &self.impeccable_home, self.config_home.as_deref())
                || host_setup::has_browser(&self.user_home, self.config_home.as_deref())
                || host_setup::has_sandboxed_browser(&self.user_home))
    }
}

/// One plain line naming why the local browser bridge isn't reachable, with the one fix.
fn browser_unreachable(socket: Option<&std::path::Path>, browser_env: Option<&BrowserEnv>) -> String {
    if !cfg!(unix) {
        return browser::UNSUPPORTED_OS.to_string();
    }
    let Some(socket) = socket else {
        return browser::PATH_TOO_LONG.to_string();
    };
    if let Some(env) = browser_env {
        if host_setup::registered(&env.user_home, &env.impeccable_home, env.config_home.as_deref()) {
            return browser::NOT_CONNECTED.to_string();
        }
        if let Some(conflict) = host_setup::conflicting_manifest(&env.user_home, &env.impeccable_home, env.config_home.as_deref()) {
            return format!(
                "Chrome's Impeccable browser host at {} points at another Impeccable home. Remove it, run `npx impeccable install`, then restart Chrome.",
                conflict.display()
            );
        }
        if host_setup::has_browser(&env.user_home, env.config_home.as_deref()) {
            return browser::NOT_REGISTERED.to_string();
        }
        if host_setup::has_sandboxed_browser(&env.user_home) {
            return browser::SANDBOXED_CHROME.to_string();
        }
        return browser::NO_CHROME.to_string();
    }
    if socket.parent().is_some_and(|dir| dir.join("host").is_file()) {
        browser::NOT_CONNECTED.to_string()
    } else {
        browser::NOT_REGISTERED.to_string()
    }
}

/// An agent's name in a form the service always accepts as a session label: plain ASCII letters, digits and
/// `-_.@/+ `, at most 40 characters; empty when nothing is left (then no `from` is added).
fn agent_label(name: &str) -> String {
    let kept: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || " -_.@/+".contains(*c)).take(40).collect();
    kept.trim().to_string()
}

/// Every agent on this machine shares the CLI's one sign-in, so a Loop call that doesn't name its session is
/// named for the agent that made it (its `clientInfo.name`): Claude Code and Codex keep their own questions.
/// A Loop tool, by its name: `loop.*`, or `needs_you.*`, its old name, callable until REN-2759; either with an
/// underscore for the dot (`loop_post`), as clients that drop dotted tools call them.
fn is_loop_tool(name: &str) -> bool {
    ["loop.", "loop_", "needs_you.", "needs_you_"].iter().any(|p| name.starts_with(p))
}

/// A Loop tool's name in the one form this proxy matches on: `loop.post` for `loop_post`, `needs_you.post` and
/// `needs_you_post` alike. Any other name comes back as it is.
fn loop_name(name: &str) -> String {
    for prefix in ["loop.", "loop_", "needs_you.", "needs_you_"] {
        if let Some(verb) = name.strip_prefix(prefix) {
            return format!("loop.{verb}");
        }
    }
    name.to_string()
}

/// Exact `clientInfo.name` values for harnesses with proven non-blocking Loop wake (matching the CLI's
/// `FULL_LIFECYCLE`). Exact names keep unrelated clients that share a word (e.g. `claude-ai`) out unless the host
/// explicitly enables a wake driver via `IMPECCABLE_LOOP_WAKE=1`. Antigravity variants (`agy`, `Google Antigravity`)
/// match via `wants_underscores`, and Grok Build TUI (`grok-*`) matches via `is_grok_client`.
pub const LOOP_CLIENTS: &[&str] = &[
    "claude-code",
    "codex-mcp-client",
    "antigravity-client",
    "cursor-vscode",
    "Cursor",
    "opencode",
];

fn is_grok_client(client: &str) -> bool {
    let c = client.trim().to_ascii_lowercase();
    c == "grok" || c.starts_with("grok-") || c.starts_with("grok ")
}

/// Whether Loop has a proven non-blocking wake path in this client.
fn loop_supported(client: &str) -> bool {
    LOOP_CLIENTS.contains(&client.trim()) || wants_underscores(client) || is_grok_client(client)
}

/// A tool only Loop uses: Loop's own (`loop.*`, `needs_you.*`, either spelling) and the inbox its answers wake
/// through (`inbox.*`).
fn is_loop_only_tool(name: &str) -> bool {
    is_loop_tool(name) || name.starts_with("inbox.") || name.starts_with("inbox_")
}

fn client_label(client: &str) -> String {
    let c = client.to_ascii_lowercase();
    for (key, label) in [
        ("antigravity", "Antigravity"),
        ("cursor", "Grok Build"),
        ("copilot", "GitHub Copilot"),
        ("opencode", "opencode"),
        ("gemini", "Gemini CLI"),
    ] {
        if c.contains(key) {
            return label.to_string();
        }
    }
    if client.trim().is_empty() {
        "this agent".to_string()
    } else {
        agent_label(client)
    }
}

/// Strips Loop's tools from a `tools/list` reply for a blocking-only client unless `wake_override` is set.
fn without_loop(mut reply: Value, client: Option<&str>, wake_override: bool) -> Value {
    if !wake_override && client.is_some_and(|c| !loop_supported(c)) {
        if let Some(list) = reply.pointer_mut("/result/tools").and_then(Value::as_array_mut) {
            list.retain(|t| !t["name"].as_str().is_some_and(is_loop_only_tool));
        }
    }
    reply
}

/// Whether a client drops the schema of a tool whose name holds a dot: Antigravity (`antigravity-client`, and `agy`).
/// Claude Code and Codex read dotted names, and their Loop line says `loop.post`, so they keep them.
fn wants_underscores(client: &str) -> bool {
    let client = client.trim().to_ascii_lowercase();
    client.contains("antigravity") || client == "agy" || client.starts_with("agy-") || client.starts_with("agy ")
}

/// A tool list as a client that drops dotted tools needs it: every `a.b` as `a_b`, unless that name is taken, with
/// each rename kept so the call comes back under the service's name. Other clients get the list unchanged.
fn named_for(mut reply: Value, underscores: bool, renamed: &mut HashMap<String, String>) -> Value {
    if !underscores {
        return reply;
    }
    if let Some(list) = reply.pointer_mut("/result/tools").and_then(Value::as_array_mut) {
        let taken: std::collections::HashSet<String> = list.iter().filter_map(|t| t["name"].as_str().map(str::to_string)).collect();
        for tool in list.iter_mut() {
            let Some(name) = tool["name"].as_str().filter(|n| n.contains('.')).map(str::to_string) else { continue };
            let flat = name.replace('.', "_");
            if !taken.contains(&flat) {
                tool["name"] = json!(flat);
                renamed.insert(flat, name);
            }
        }
    }
    reply
}

/// A call under the name the service knows: a name this session listed with underscores goes back to its own, and a
/// Loop tool called as `loop_post` (or `needs_you_post`) becomes `loop.post`, from any client.
fn dotted(request: &mut Value, renamed: &HashMap<String, String>) {
    let Some(name) = request.pointer("/params/name").and_then(Value::as_str) else { return };
    let service = match renamed.get(name) {
        Some(original) => original.clone(),
        None if name.starts_with("loop_") => format!("loop.{}", &name["loop_".len()..]),
        None if name.starts_with("needs_you_") => format!("needs_you.{}", &name["needs_you_".len()..]),
        None => return,
    };
    request["params"]["name"] = json!(service);
}

/// The `from` a Loop call names itself with, if any.
fn named_by(request: &Value) -> Option<String> {
    if request.get("method").and_then(Value::as_str) != Some("tools/call")
        || !request.pointer("/params/name").and_then(Value::as_str).is_some_and(is_loop_tool)
    {
        return None;
    }
    request.pointer("/params/arguments/from").and_then(Value::as_str).filter(|f| !f.trim().is_empty()).map(str::to_string)
}

fn asked_as(request: &mut Value, agent: Option<&str>) {
    let Some(agent) = agent.filter(|a| !a.trim().is_empty()) else { return };
    if request.get("method").and_then(Value::as_str) != Some("tools/call") {
        return;
    }
    let loop_tool = request.pointer("/params/name").and_then(Value::as_str).is_some_and(is_loop_tool);
    let Some(args) = request.pointer_mut("/params/arguments").and_then(Value::as_object_mut) else { return };
    if loop_tool && !args.contains_key("from") {
        args.insert("from".into(), json!(agent));
    }
}

/// `artifact.asset` with a file: read and hashed here, reserved with the service, and its bytes uploaded only when the
/// workspace doesn't have them yet. None for anything else.
fn uploaded(
    request: &Value,
    key: &str,
    tx: &std::sync::mpsc::Sender<Msg>,
    upstream: &dyn Upstream,
    cwd: Option<&std::path::Path>,
    cwd_dir: Option<&confined::ConfinedDir>,
) -> Value {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let args = request.pointer("/params/arguments").cloned().unwrap_or_else(|| json!({}));
    let Some(path) = args["path"].as_str() else {
        return said(&id, request, "Pass path: the file to upload.");
    };
    let Some(root) = cwd_dir else {
        return said(&id, request, &format!("There's no file at {path}."));
    };
    let here = cwd.unwrap_or_else(|| root.root_path());
    let local = match asset::read_in(root, here, path) {
        Ok(l) => l,
        Err(line) => return said(&id, request, &line),
    };
    let mut reserve = json!({ "sha256": local.sha256, "bytes": local.bytes.len(), "contentType": local.content_type });
    if let Some(w) = args.get("workspace") {
        reserve["workspace"] = w.clone();
    }
    let mut ask = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": asset::NAME, "arguments": reserve } });
    // The caller's progress token, so a sign-in on the way still tells it to wait.
    if let Some(meta) = request.pointer("/params/_meta") {
        ask["params"]["_meta"] = meta.clone();
    }
    let reply = held(&ask, key, tx, upstream);
    let Some(result) = reply.get("result") else { return reply };
    match asset::reservation(result) {
        Err(line) => said(&id, request, &line),
        Ok((key, None)) => json!({ "jsonrpc": "2.0", "id": id, "result": asset::done(&key) }),
        Ok((key, Some(url))) => match upstream.upload(&url, local.content_type, &local.bytes) {
            Ok(()) => json!({ "jsonrpc": "2.0", "id": id, "result": asset::done(&key) }),
            Err(line) => said(&id, request, &line),
        },
    }
}

/// A `loop.post` that names a design round's payload file.
fn is_round(request: &Value) -> bool {
    request.get("method").and_then(Value::as_str) == Some("tools/call")
        && request.pointer("/params/name").and_then(Value::as_str).is_some_and(|n| loop_name(n) == "loop.post")
        && request.pointer("/params/arguments").is_some_and(|a| a.get(round::FIELD).is_some())
}

/// A `loop.answer` call (by any of its aliases).
fn is_loop_answer(request: &Value) -> bool {
    request.get("method").and_then(Value::as_str) == Some("tools/call")
        && request.pointer("/params/name").and_then(Value::as_str).is_some_and(|n| loop_name(n) == "loop.answer")
}

/// A `loop.withdraw` call (by any of its aliases).
fn is_loop_withdraw(request: &Value) -> bool {
    request.get("method").and_then(Value::as_str) == Some("tools/call")
        && request.pointer("/params/name").and_then(Value::as_str).is_some_and(|n| loop_name(n) == "loop.withdraw")
}

/// `loop.answer` with late-picture awareness: when the targeted design round still has looks drawing, failed, or timed
/// out, forces `wait_seconds` to `0` and appends a line naming each unlanded look's path and the fix so a refused PUT
/// or missing shot reaches the agent instead of hanging. When every look landed and a deferred Studio artifact
/// published for the round, attaches `artifact: { id, url }` to the answer reply.
fn answered(
    request: &Value,
    key: &str,
    tx: &std::sync::mpsc::Sender<Msg>,
    upstream: &dyn Upstream,
    watching: &Arc<round::Watching>,
) -> (Value, Option<round::Claim>) {
    let args = request.pointer("/params/arguments");
    let card_id = args.and_then(|a| a.get("id")).and_then(Value::as_str);
    let question_key = args.and_then(|a| a.get("question_key")).and_then(Value::as_str);
    let workspace = args.and_then(|a| a.get("workspace"));
    let Some(note) = watching.outstanding(card_id, question_key, Duration::from_secs(15)) else {
        let (mut reply, answer_login) = answer_with_login(request, key, tx, upstream);
        let mut carried = None;
        if reply.get("result").is_some() && reply.pointer("/result/isError") != Some(&Value::Bool(true)) {
            // Claimed, not consumed: the session consumes it once this reply reaches the agent.
            if let Some((claim, aid, aurl)) = watching.claim(card_id, question_key, workspace, answer_login, Duration::from_secs(2)) {
                if round::attach_artifact_to_reply(&mut reply, &aid, &aurl) {
                    carried = Some(claim);
                } else {
                    claim.undelivered();
                }
            }
        }
        return (reply, carried);
    };
    let mut ask = request.clone();
    if let Some(params) = ask.get_mut("params").and_then(Value::as_object_mut) {
        let map = params.entry("arguments").or_insert_with(|| json!({})).as_object_mut();
        if let Some(arguments) = map {
            arguments.insert("wait_seconds".into(), json!(0));
        }
    }
    let mut reply = answer(&ask, key, tx, upstream);
    if let Some(content) = reply.pointer_mut("/result/content").and_then(Value::as_array_mut) {
        content.push(json!({ "type": "text", "text": note }));
    }
    (reply, None)
}

/// `loop.post` with `round`: the round's looks read here, posted as one card under the agent's own call
/// (so its claim, `from` and receipt are the session's), and each picture sent from here. Everything on disk is read
/// before the post, so a refused picture posts nothing. When the service advertises `_meta.latePictures: true`, a look
/// whose shot hasn't landed yet is declared at the cap and sent by a watcher here the moment it lands; without that
/// flag, a round with unshot looks is refused before posting. Once every look is ready (either before posting or after
/// the final late shot lands), a multi-variant Studio artifact is published when `artifact.create` is available.
/// With `wait_seconds`, the card's answer is read once every picture is up; a round still drawing returns at once, so
/// the agent can shoot or generate comps.
fn rounded(
    request: &Value,
    key: &str,
    tx: &std::sync::mpsc::Sender<Msg>,
    shared: &Arc<dyn Upstream>,
    cwd_dir: Option<&confined::ConfinedDir>,
    caps: RoundCaps,
    late_budget: Duration,
    watching: &Arc<round::Watching>,
) -> Value {
    let upstream = shared.as_ref();
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let args = request.pointer("/params/arguments").and_then(Value::as_object).cloned().unwrap_or_default();
    let Some(path) = args.get(round::FIELD).and_then(Value::as_str).map(str::to_string) else {
        return said(&id, request, "Pass round: the path of the round's payload file.");
    };
    let Some(root) = cwd_dir else {
        return said(&id, request, &format!("There's no file at {path}."));
    };
    let (looks, folder_dir) = match round::read_pinned_in(root, &path, caps.late_pictures, caps.artifact_create, None) {
        Ok(r) => r,
        Err(line) => return said(&id, request, &line),
    };
    if !caps.late_pictures && looks.drawing() {
        let missing = looks.later_names();
        return said(&id, request, &format!("These pictures aren't on disk yet ({}): shoot each sketch first, then post.", missing.join(", ")));
    }
    let wait = args.get("wait_seconds").cloned();
    let (from, workspace) = (args.get("from").cloned(), args.get("workspace").cloned());
    let question_key = args.get("question_key").and_then(Value::as_str).map(str::to_string);
    let post_plain = match round::arguments(args, &looks) {
        Ok(a) => a,
        Err(line) => return said(&id, request, &line),
    };
    // When the session can publish Studio artifacts and every drawn look is already ready on disk (HTML sketches or
    // generated comps), reuse an in-flight/completed artifact for this exact round and content or publish once and link
    // it from the Loop card's notes. Fails open: any Studio error still posts the Loop looks card untouched.
    let eager_login = upstream.signed_in_as();
    let (eager_token, eager_artifact) = if caps.artifact_create && !looks.drawing() && looks.can_publish_studio(caps.artifact_asset) {
        match watching.begin_or_reuse_eager(
            question_key.as_deref(),
            &path,
            looks.folder_pin.as_ref(),
            &looks.look_ids(),
            &looks.content_fingerprint,
            eager_login,
            workspace.as_ref(),
            Duration::from_secs(5),
        ) {
            round::EagerStudio::Reuse(tok, aid, aurl) => (Some(tok), Some((aid, aurl))),
            round::EagerStudio::Skip => (None, None),
            round::EagerStudio::Publish(tok) => {
                struct EagerGuard<'a> {
                    watching: &'a round::Watching,
                    token: u64,
                    result: Option<(String, String)>,
                }
                impl Drop for EagerGuard<'_> {
                    fn drop(&mut self) {
                        self.watching.finish_studio(self.token, self.result.take(), None);
                    }
                }
                let mut guard = EagerGuard { watching: watching.as_ref(), token: tok, result: None };
                let created = publish_studio_artifact_as(
                    request,
                    upstream,
                    eager_login,
                    &looks,
                    workspace.as_ref(),
                    from.as_ref(),
                    caps.artifact_asset,
                );
                guard.result = created.clone();
                (created.as_ref().map(|_| tok), created)
            }
        }
    } else {
        (None, None)
    };
    // When the post carries an eager Studio link, pin the post to `eager_login` inside the call path so an account
    // switch between publish and post never puts the prior account's link on another account's card. On mismatch or
    // re-auth, drop the Studio link and fall back to posting the plain card normally.
    let (keep_token, studio_artifact, reply, post_login) = if let Some((aid, aurl)) = eager_artifact {
        let mut post_with_link = post_plain.clone();
        round::with_studio_link(&mut post_with_link, &aurl);
        let mut ask_with_link = request.clone();
        ask_with_link["params"]["arguments"] = Value::Object(post_with_link);
        match upstream.call_pinned(&ask_with_link, eager_login) {
            Ok(reply) => (eager_token, Some((aid, aurl)), reply, eager_login),
            Err(Failure::Unavailable(line)) => return said(&id, request, &line),
            Err(Failure::Other(why)) => return failed(&id, Failure::Other(why)),
            Err(Failure::Auth | Failure::InsufficientScope(_)) => {
                let mut ask_plain = request.clone();
                ask_plain["params"]["arguments"] = Value::Object(post_plain);
                // Signed in when the round began: a refusal here is that sign-in lapsing, so it is renewed.
                let (reply, login) = held_from(&ask_plain, key, tx, upstream, eager_login.is_some());
                (None, None, reply, login)
            }
        }
    } else {
        let mut ask_plain = request.clone();
        ask_plain["params"]["arguments"] = Value::Object(post_plain);
        let (reply, login) = held_with_login(&ask_plain, key, tx, upstream);
        (None, None, reply, login)
    };
    let Some(result) = reply.get("result") else { return reply };
    if result.get("isError") == Some(&Value::Bool(true)) {
        let artifact_ref = studio_artifact.as_ref().map(|(aid, aurl)| (aid.as_str(), aurl.as_str()));
        return round::refused_with_artifact(reply, &looks, &path, artifact_ref);
    }
    // Walked: after three failed tries an agent sent the looks as a list of words. The page is the better second place.
    let again = &format!("The card is posted but not every picture arrived, so it isn't shown yet. Post again with the same question_key. If that fails too: {}.", looks.page(&path));
    let Some(sent) = result.pointer("/content/0/text").and_then(Value::as_str).and_then(|t| serde_json::from_str::<Value>(t).ok()) else {
        return said(&id, request, again);
    };
    let places = match round::addresses(&sent, &looks) {
        Ok(p) => p,
        Err(line) => return said(&id, request, &line),
    };
    let mut later = Vec::new();
    for (at, url) in places {
        match &looks.looks[at].picture {
            round::Shot::Ready(picture) => {
                if upstream.upload(&url, picture.content_type, &picture.bytes).is_err() {
                    return said(&id, request, again);
                }
            }
            round::Shot::Later { file, named, root, since } => later.push((file.clone(), named.clone(), root.clone(), *since, url)),
        }
    }
    let drawing = later.len();
    let card = sent["id"].clone();
    let card_id = card.as_str().map(str::to_string);
    // Nobody answers a card Loop isn't open to show: no watcher runs, and the reply directs the agent to Studio
    // (or the local decision page when Studio isn't available).
    let open = !round::closed(&sent);
    if drawing > 0 && open {
        let tracked: Vec<(PathBuf, String, SystemTime)> = later
            .iter()
            .filter_map(|(file, named, root_path, since, _)| {
                let rel = file.strip_prefix(root_path).ok().and_then(confined::clean_relative)?;
                Some((rel, named.clone(), *since))
            })
            .collect();
        // Deferred Studio publish requires a captured canonical folder pin (fails closed when unavailable / non-Unix).
        let late_studio = if caps.artifact_create {
            looks.folder_pin.clone().map(|folder_pin| round::LateStudioSpec {
                cwd: root.root_path().to_path_buf(),
                payload: path.clone(),
                folder_pin,
                expected_look_ids: looks.look_ids(),
                workspace: workspace.clone(),
                from: from.clone(),
                card_id: card_id.clone(),
                started_as: post_login,
                artifact_asset: caps.artifact_asset,
                has_loop_reply: caps.loop_reply,
            })
        } else {
            None
        };
        let token = watching.register_with_studio(card_id, question_key, path.clone(), Arc::clone(&folder_dir), tracked, late_studio);
        // One watcher thread per late look so a slow or stalled upload on one look never blocks the others.
        for (at, (file, named, root, since, url)) in later.into_iter().enumerate() {
            let upstream = Arc::clone(shared);
            let watching = Arc::clone(watching);
            let dir = Arc::clone(&folder_dir);
            std::thread::spawn(move || land_one(dir, file, named, root, since, url, upstream.as_ref(), late_budget, &watching, token, at));
        }
    } else {
        watching.bind_card(keep_token, card_id.as_deref(), question_key.as_deref());
    }
    let artifact_can_why = if !open && studio_artifact.is_none() && !caps.artifact_create {
        probe_artifact_can(request, upstream, post_login)
    } else {
        None
    };
    let wait = wait.filter(|_| drawing == 0);
    let artifact_ref = studio_artifact.as_ref().map(|(aid, aurl)| (aid.as_str(), aurl.as_str()));
    let mut done = round::done_with_fallback(
        sent,
        &looks,
        &path,
        round::ClosedFallback {
            artifact: artifact_ref,
            can_create_artifact: caps.artifact_create,
            artifact_can_why: artifact_can_why.as_deref(),
        },
    );
    if drawing > 0 && open {
        if let Some(content) = done["content"].as_array_mut() {
            content.push(json!({ "type": "text", "text": round::drawing(&looks.later_names()) }));
        }
    }
    if let (Some(wait), true) = (wait, card.is_string() && open) {
        let mut read = json!({ "id": card, "wait_seconds": wait });
        for (name, value) in [("from", from), ("workspace", workspace)] {
            if let Some(v) = value {
                read[name] = v;
            }
        }
        let answer = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": "loop.answer", "arguments": read } });
        // The card is up either way: a wait that fails leaves the post's own answer.
        if let Ok(waited) = upstream.call(&answer) {
            if let (Some(more), Some(content)) = (waited.pointer("/result/content").and_then(Value::as_array), done["content"].as_array_mut()) {
                if waited.pointer("/result/isError") != Some(&Value::Bool(true)) {
                    content.extend(more.iter().cloned());
                    // The answer's items ride along in either form, so their deliveries are receipted (`handed`).
                    if let Some(items) = waited.pointer("/result/structuredContent/items") {
                        done["structuredContent"] = json!({ "items": items });
                    }
                }
            }
        }
    }
    json!({ "jsonrpc": "2.0", "id": id, "result": done })
}

/// One cheap non-interactive `artifact.can` check, pinned to `started_as` inside the call path, used only when Loop is
/// closed and the session does not advertise `artifact.create` so the fallback message can explain why Studio isn't available.
fn probe_artifact_can(request: &Value, upstream: &dyn Upstream, started_as: Option<u64>) -> Option<String> {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let ask = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": { "name": "artifact.can", "arguments": {} }
    });
    let reply = upstream.call_pinned(&ask, started_as).ok()?;
    round::artifact_can_why(&reply)
}

/// Reserve and upload one asset bytes slice through upstream `artifact.asset`; returns its content key on success.
/// Uses `upstream.call_pinned` directly (never `held`) so an auth failure or concurrent account switch aborts Studio
/// publication instead of triggering an interactive re-sign-in or uploading under another account.
fn upload_artifact_bytes(
    request: &Value,
    upstream: &dyn Upstream,
    started_as: Option<u64>,
    sha256: &str,
    content_type: &str,
    bytes: &[u8],
    workspace: Option<&Value>,
) -> Option<String> {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let mut reserve = json!({ "sha256": sha256, "bytes": bytes.len(), "contentType": content_type });
    if let Some(w) = workspace {
        reserve["workspace"] = w.clone();
    }
    let mut ask = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": { "name": asset::NAME, "arguments": reserve }
    });
    if let Some(meta) = request.pointer("/params/_meta") {
        ask["params"]["_meta"] = meta.clone();
    }
    let reply = upstream.call_pinned(&ask, started_as).ok()?;
    let result = reply.get("result")?;
    match asset::reservation(result) {
        Ok((asset_key, None)) => Some(asset_key),
        Ok((asset_key, Some(url))) => {
            if upstream.signed_in_as() != started_as {
                return None;
            }
            upstream.upload(&url, content_type, bytes).ok().map(|()| asset_key)
        }
        Err(_) => None,
    }
}

/// Best-effort Studio artifact publication for a ready HTML-sketch or comp-led round. Validates total HTML size and
/// capability before uploading, pins `started_as` inside every reservation/create call (using direct non-re-authenticating
/// `call_pinned` so auth failures or concurrent account switches never cross accounts), uploads deduplicated local
/// assets (and variant preview/comp images when `artifact.asset` is available), calls `artifact.create`, and validates
/// the returned URL against the configured Studio origins over HTTPS with no credentials. Returns `None` on any failure
/// so the Loop card still posts untouched.
fn publish_studio_artifact_as(
    request: &Value,
    upstream: &dyn Upstream,
    started_as: Option<u64>,
    looks: &round::Round,
    workspace: Option<&Value>,
    from: Option<&Value>,
    artifact_asset: bool,
) -> Option<(String, String)> {
    // Validate HTML/comp eligibility and asset capability BEFORE uploading a single byte.
    if !looks.can_publish_studio(artifact_asset) {
        return None;
    }
    let mut uploaded_keys: std::collections::HashSet<String> = std::collections::HashSet::new();
    for a in &looks.sketch_assets {
        if uploaded_keys.contains(&a.sha256) {
            continue;
        }
        let got = upload_artifact_bytes(request, upstream, started_as, &a.sha256, a.content_type, &a.bytes, workspace)?;
        if got != a.sha256 {
            return None;
        }
        uploaded_keys.insert(got);
    }
    let mut previews: Vec<Option<String>> = Vec::with_capacity(looks.looks.len());
    for look in &looks.looks {
        let preview = if artifact_asset {
            match &look.picture {
                round::Shot::Ready(pic) => {
                    let sha = asset::hash_bytes(&pic.bytes);
                    if uploaded_keys.contains(&sha) {
                        Some(sha)
                    } else if let Some(got) = upload_artifact_bytes(request, upstream, started_as, &sha, pic.content_type, &pic.bytes, workspace) {
                        if got == sha {
                            uploaded_keys.insert(got.clone());
                            Some(got)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                }
                round::Shot::Later { .. } => None,
            }
        } else {
            None
        };
        previews.push(preview);
    }
    let create_args = looks.artifact_request(&previews, workspace, from)?;
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let mut ask = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": { "name": "artifact.create", "arguments": create_args }
    });
    if let Some(meta) = request.pointer("/params/_meta") {
        ask["params"]["_meta"] = meta.clone();
    }
    let reply = upstream.call_pinned(&ask, started_as).ok()?;
    round::artifact_result(&reply, &upstream.studio_origins())
}

/// Deferred Studio publication run once by the last `land_one` thread after every late look finishes uploading.
/// Pins both the canonical round folder (against post-post directory swaps) and the posting identity inside every
/// upstream call, and always calls `watching.finish_studio` on drop so `loop.answer` can never stall.
fn finish_late_studio(
    spec: round::LateStudioSpec,
    upstream: &dyn Upstream,
    watching: &round::Watching,
    token: u64,
) {
    struct FinishGuard<'a> {
        watching: &'a round::Watching,
        token: u64,
        result: Option<(String, String)>,
        fingerprint: Option<String>,
    }
    impl Drop for FinishGuard<'_> {
        fn drop(&mut self) {
            self.watching.finish_studio(self.token, self.result.take(), self.fingerprint.take());
        }
    }
    let mut guard = FinishGuard { watching, token, result: None, fingerprint: None };
    if !watching.is_active(token) || upstream.signed_in_as() != spec.started_as {
        return;
    }
    let Ok(looks) = round::read_with_sketches_pinned(&spec.cwd, &spec.payload, false, true, Some(&spec.folder_pin)) else {
        return;
    };
    if looks.drawing()
        || looks.look_ids() != spec.expected_look_ids
        || !looks.can_publish_studio(spec.artifact_asset)
    {
        return;
    }
    if !watching.is_active(token) || upstream.signed_in_as() != spec.started_as {
        return;
    }
    let synthetic = json!({ "id": format!("late-studio-{token}") });
    let Some((aid, aurl)) = publish_studio_artifact_as(
        &synthetic,
        upstream,
        spec.started_as,
        &looks,
        spec.workspace.as_ref(),
        spec.from.as_ref(),
        spec.artifact_asset,
    ) else {
        return;
    };
    if spec.has_loop_reply && watching.is_active(token) {
        if let Some(card_id) = spec.card_id.as_deref().filter(|s| !s.is_empty()) {
            let short_id: String = card_id.chars().take(100).collect();
            let mut reply_args = serde_json::Map::new();
            reply_args.insert("id".into(), json!(card_id));
            reply_args.insert("text".into(), json!(format!("[Open interactive preview in Studio]({aurl})")));
            reply_args.insert("request_id".into(), json!(format!("studio-{short_id}")));
            if let Some(from) = &spec.from {
                reply_args.insert("from".into(), from.clone());
            }
            let reply_req = json!({
                "jsonrpc": "2.0",
                "id": format!("studio-reply-{token}"),
                "method": "tools/call",
                "params": { "name": "loop.reply", "arguments": Value::Object(reply_args) }
            });
            let _ = upstream.call_pinned(&reply_req, spec.started_as);
        }
    }
    guard.fingerprint = Some(looks.content_fingerprint);
    guard.result = Some((aid, aurl));
}

/// Sends one later look's picture the moment its shot lands, on its own thread so a slow or stalled upload on one look
/// never blocks the others: a shot counts as landed once its file is the same size and modification time on two reads
/// 0.4 s apart, is no older than the payload, and reads as a whole picture (`shot` writes in place). A failed send is
/// tried three times in all; any look that fails or never lands within `budget` is recorded in `watching` so
/// `loop.answer` reaches the agent with the fix.
fn land_one(
    folder_dir: Arc<confined::ConfinedDir>,
    file: std::path::PathBuf,
    named: String,
    root: std::path::PathBuf,
    since: std::time::SystemTime,
    url: String,
    upstream: &dyn Upstream,
    budget: std::time::Duration,
    watching: &round::Watching,
    token: u64,
    at: usize,
) {
    let Some(rel) = file.strip_prefix(&root).ok().and_then(confined::clean_relative) else {
        watching.mark(token, at, round::WatchState::Failed("couldn't read picture"));
        return;
    };
    let until = std::time::Instant::now() + budget;
    let poll = std::time::Duration::from_millis(400);
    let mut last: Option<(u64, std::time::SystemTime)> = None;
    let mut read_tries: u32 = 0;
    let mut upload_tries: u32 = 0;
    while watching.is_active(token) {
        let now = std::time::Instant::now();
        if now >= until {
            if upload_tries > 0 {
                watching.mark(token, at, round::WatchState::Failed("upload failed"));
            } else {
                watching.timeout_look(token, at);
            }
            return;
        }
        std::thread::sleep(poll.min(until.saturating_duration_since(now)));
        if !watching.is_active(token) {
            return;
        }
        let opened = match folder_dir.open_file(&rel) {
            Ok(f) => f,
            // Retry missing files and transient OS I/O errors (such as brief Windows writer locks)
            // within the watcher's budget, while failing immediately on symlinks or non-regular files.
            Err(confined::OpenError::NotFound | confined::OpenError::NotDirectory | confined::OpenError::Io(_)) => continue,
            Err(confined::OpenError::Symlink | confined::OpenError::NotRegularFile) => {
                watching.mark(token, at, round::WatchState::Failed("couldn't read picture"));
                return;
            }
        };
        let Some(modified) = opened.modified() else { continue };
        if modified < since {
            continue;
        }
        let size = opened.len();
        if size == 0 {
            last = None;
            read_tries = 0;
            continue;
        }
        let seen = Some((size, modified));
        if seen != last {
            last = seen;
            read_tries = 0;
            continue;
        }
        let picture = match round::landed_opened(opened, &named, since) {
            Ok(p) => p,
            Err(_) if read_tries >= 2 => {
                watching.mark(token, at, round::WatchState::Failed("couldn't read picture"));
                return;
            }
            Err(_) => {
                read_tries += 1;
                continue;
            }
        };
        match upstream.upload(&url, picture.content_type, &picture.bytes) {
            Ok(()) => {
                if let Some(spec) = watching.mark_sent(token, at) {
                    finish_late_studio(spec, upstream, watching, token);
                }
                return;
            }
            Err(_) if upload_tries >= 2 => {
                watching.mark(token, at, round::WatchState::Failed("upload failed"));
                return;
            }
            Err(_) => {
                read_tries = 0;
                upload_tries += 1;
            }
        }
    }
}

/// Best-effort Loop nudge card while Chrome waits for the person to allow a site: posted at most once
/// on `ask-site` (repeated events are ignored so no card is orphaned) and withdrawn automatically on
/// `ask-site-done` or drop (bounded drain so an MCP exit doesn't leave a blocking card behind).
/// Strictly advisory: no Loop answer can ever grant Chrome site access.
#[derive(Default)]
struct NudgeState {
    started: bool,
    done: bool,
    card_id: Option<String>,
}

struct SiteNudge {
    upstream: Arc<dyn Upstream>,
    from: String,
    state: Arc<Mutex<NudgeState>>,
    withdraw_done: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
}

impl SiteNudge {
    fn new(upstream: &Arc<dyn Upstream>, agent: &str) -> Self {
        let from = agent_label(agent);
        let from = if from.is_empty() { "Your agent".into() } else { from };
        Self {
            upstream: Arc::clone(upstream),
            from,
            state: Arc::new(Mutex::new(NudgeState::default())),
            withdraw_done: Mutex::new(None),
        }
    }

    fn post(&self, raw_host: &str, raw_agent: Option<&str>) {
        let host: String = raw_host
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
            .take(120)
            .collect();
        if host.is_empty() {
            return;
        }
        {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if guard.started || guard.done {
                return;
            }
            guard.started = true;
        }
        let who = raw_agent.map(agent_label).filter(|s| !s.is_empty()).unwrap_or_else(|| self.from.clone());
        let nonce = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let qk = format!("browser-site-{host}-{nonce}");
        let req = json!({
            "jsonrpc": "2.0",
            "id": format!("nudge-{nonce}"),
            "method": "tools/call",
            "params": {
                "name": "loop.post",
                "arguments": {
                    "title": format!("Allow {who} on {host} in Chrome"),
                    "priority": "high",
                    "blocking": true,
                    "from": self.from,
                    "question_key": qk,
                    "request_id": qk,
                    "target": { "type": "none" },
                    "person_because": "approval",
                    "notes": format!("{who} is waiting to open {host} in Chrome. Click Allow once, Always allow, or Not now in Chrome's Impeccable window."),
                    "interaction": {
                        "kind": "task",
                        "steps": [{
                            "id": "allow",
                            "text": format!("Approve or decline {host} in Chrome's Impeccable window.")
                        }]
                    }
                }
            }
        });
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        *self.withdraw_done.lock().unwrap_or_else(|e| e.into_inner()) = Some(done_rx);
        let (upstream, state, from) = (Arc::clone(&self.upstream), Arc::clone(&self.state), self.from.clone());
        std::thread::spawn(move || {
            let Ok(reply) = upstream.call(&req) else {
                let _ = done_tx.send(());
                return;
            };
            let card_id = reply
                .pointer("/result/content/0/text")
                .and_then(Value::as_str)
                .and_then(|t| serde_json::from_str::<Value>(t).ok())
                .and_then(|v| v["id"].as_str().map(str::to_string));
            let Some(card_id) = card_id else {
                let _ = done_tx.send(());
                return;
            };
            let withdraw_now = {
                let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
                if guard.done {
                    true
                } else {
                    guard.card_id = Some(card_id.clone());
                    false
                }
            };
            if withdraw_now {
                withdraw_nudge(upstream, card_id, from);
            }
            let _ = done_tx.send(());
        });
    }

    fn close(&self) {
        let card_id = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.done = true;
            guard.card_id.take()
        };
        if let Some(card_id) = card_id {
            let (done_tx, done_rx) = std::sync::mpsc::channel();
            *self.withdraw_done.lock().unwrap_or_else(|e| e.into_inner()) = Some(done_rx);
            let (upstream, from) = (Arc::clone(&self.upstream), self.from.clone());
            std::thread::spawn(move || {
                withdraw_nudge(upstream, card_id, from);
                let _ = done_tx.send(());
            });
        }
    }
}

impl Drop for SiteNudge {
    fn drop(&mut self) {
        self.close();
        // Bound the drain so a closing MCP process still withdraws an open blocking card without hanging.
        if let Some(rx) = self.withdraw_done.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
    }
}

fn withdraw_nudge(upstream: Arc<dyn Upstream>, card_id: String, from: String) {
    let req = json!({
        "jsonrpc": "2.0",
        "id": format!("nudge-withdraw-{card_id}"),
        "method": "tools/call",
        "params": {
            "name": "loop.withdraw",
            "arguments": { "id": card_id, "from": from }
        }
    });
    let _ = upstream.call(&req);
}

/// A browser tool's call, answered over the relay; None for anything else.
fn browsed(
    request: &Value,
    socket: &std::path::Path,
    browser_env: Option<&BrowserEnv>,
    agent: &str,
    upstream: &Arc<dyn Upstream>,
    link: &mut Option<browser::Link>,
) -> Option<Value> {
    if request.get("method").and_then(Value::as_str) != Some("tools/call") {
        return None;
    }
    let name = request.pointer("/params/name").and_then(Value::as_str).filter(|n| browser::is_browser_tool(n))?;
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let args = request.pointer("/params/arguments").cloned().unwrap_or_else(|| json!({}));
    if link.is_none() {
        *link = browser::Link::connect(socket, agent);
    }
    let nudge = SiteNudge::new(upstream, agent);
    let answer = match link.as_mut() {
        None => Err(browser_unreachable(Some(socket), browser_env)),
        Some(l) => l.call_with_events(name, &args, |event| match event["event"].as_str() {
            Some("ask-site") => {
                if let Some(host) = event["host"].as_str() {
                    nudge.post(host, event["agent"].as_str());
                }
            }
            Some("ask-site-done") => nudge.close(),
            _ => {}
        }),
    };
    nudge.close();
    Some(match answer {
        Ok(result) => {
            // The relay hands the browser back when this connection closes, and this process outlives the
            // session: an ended session closes it, so the next agent can take over (REN-2466).
            if name == "browser_end" {
                *link = None;
            }
            json!({ "jsonrpc": "2.0", "id": id, "result": result })
        }
        Err(line) => {
            // Busy or gone, this agent doesn't hold the browser: its next call connects afresh.
            *link = None;
            said(&id, request, &line)
        }
    })
}

fn frame(out: &mut dyn Write, v: &Value) {
    sent(out, v);
}

/// Count only service schemas the agent actually received, excluding the engine's local browser tools.
fn sent_list(out: &mut dyn Write, reply: &Value, presence: Option<&Arc<Mutex<presence::Presence>>>) {
    if sent(out, reply) {
        if let (Some(p), Some(list)) = (presence, reply.pointer("/result/tools").and_then(Value::as_array)) {
            let service_tools = list.iter().any(|t| t["name"].as_str().is_some_and(|n| n != SIGN_IN_TOOL && !browser::is_browser_tool(n)));
            p.lock().unwrap_or_else(|e| e.into_inner()).served_tools(service_tools);
        }
    }
}

/// Write one frame; whether it reached the agent's pipe.
fn sent(out: &mut dyn Write, v: &Value) -> bool {
    writeln!(out, "{v}").is_ok() && out.flush().is_ok()
}

/// The reply to one request on its own thread (`initialize`, `tools/list`, `ping` and notifications are the
/// session's own).
fn answer(request: &Value, key: &str, tx: &std::sync::mpsc::Sender<Msg>, upstream: &dyn Upstream) -> Value {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let ok = |result: Value| json!({ "jsonrpc": "2.0", "id": id, "result": result });
    match request.get("method").and_then(Value::as_str).unwrap_or("") {
        // Signing in is the held path's own: a list to check it worked, which a sign-in makes possible.
        "tools/call" if request.pointer("/params/name").and_then(Value::as_str) == Some(SIGN_IN_TOOL) => {
            // With the caller's `_meta`: its progress token hears the wait for the person.
            let meta = request.pointer("/params/_meta").cloned().unwrap_or_else(|| json!({}));
            let probe = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/list", "params": { "_meta": meta } });
            let reply = held_from(&probe, key, tx, upstream, true).0;
            if let Some(result) = reply.get("result") {
                upstream.keep("tools/list", result, upstream.signed_in_as());
                let _ = tx.send(Msg::Frame(json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" })));
                ok(json!({ "content": [{ "type": "text", "text": "Signed in. Impeccable's tools are listed now." }] }))
            } else {
                said(&id, request, reply.pointer("/error/message").and_then(Value::as_str).unwrap_or(NOT_APPROVED))
            }
        }
        "tools/call" => held(request, key, tx, upstream),
        _ => match upstream.call(request) {
            Ok(reply) => reply,
            Err(f) => failed(&id, f),
        },
    }
}

/// The Taste OAuth scope required by a Taste MCP tool call, if `request` invokes one.
fn required_taste_scope(request: &Value) -> Option<&'static str> {
    if request.get("method").and_then(Value::as_str) != Some("tools/call") {
        return None;
    }
    match request.pointer("/params/name").and_then(Value::as_str)? {
        "taste.get" | "taste_get" => Some(impeccable_account::oauth::TASTE_READ_SCOPE),
        "taste.note" | "taste_note" | "taste.retract" | "taste_retract" => Some("taste:write"),
        name if name.starts_with("taste.") || name.starts_with("taste_") => {
            Some(impeccable_account::oauth::TASTE_READ_SCOPE)
        }
        _ => None,
    }
}

fn unavailable_scope_message(request: &Value) -> String {
    match required_taste_scope(request) {
        Some("taste:write") => {
            "Taste is not enabled on this sign-in yet; nothing was saved. Continue normally.".into()
        }
        Some(_) => "Taste is not enabled on this sign-in yet. Continue without Taste.".into(),
        None => "This sign-in does not have access to that tool. Check your plan or workspace access.".into(),
    }
}

/// Like [`answer`], also returning the sign-in login id whose token actually executed the call.
fn answer_with_login(request: &Value, key: &str, tx: &std::sync::mpsc::Sender<Msg>, upstream: &dyn Upstream) -> (Value, Option<u64>) {
    match request.get("method").and_then(Value::as_str).unwrap_or("") {
        "tools/call" if request.pointer("/params/name").and_then(Value::as_str) != Some(SIGN_IN_TOOL) => {
            held_with_login(request, key, tx, upstream)
        }
        _ => (answer(request, key, tx, upstream), upstream.signed_in_as()),
    }
}

/// A call that may need the person: tried, and on a sign-in failure signed in again and tried once more.
fn held(request: &Value, key: &str, tx: &std::sync::mpsc::Sender<Msg>, upstream: &dyn Upstream) -> Value {
    held_with_login(request, key, tx, upstream).0
}

/// Like [`held`], also returning the exact login id whose token sent the winning call.
fn held_with_login(request: &Value, key: &str, tx: &std::sync::mpsc::Sender<Msg>, upstream: &dyn Upstream) -> (Value, Option<u64>) {
    // Read before the call: a refresh the service refuses signs the machine out on the way, and that sign-in is
    // still one to renew.
    let signed_in = upstream.signed_in_as().is_some();
    held_from(request, key, tx, upstream, signed_in)
}

/// [`held_with_login`], where `may_sign_in` says a sign-in may open the browser: there was one to renew, or the person
/// asked to sign in. Otherwise a call the sign-in refused answers [`NOT_SIGNED_IN`] at once.
fn held_from(request: &Value, key: &str, tx: &std::sync::mpsc::Sender<Msg>, upstream: &dyn Upstream, may_sign_in: bool) -> (Value, Option<u64>) {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let prior_login = match upstream.call_recording_login(request) {
        Ok(pair) => return pair,
        Err(Failure::Unavailable(line)) => return (said(&id, request, &line), None),
        Err(Failure::Other(why)) => return (failed(&id, Failure::Other(why)), None),
        // Where no browser can open, the sign-in tool can't sign in either, so the answer names the login command.
        Err(Failure::Auth | Failure::InsufficientScope(_)) if !upstream.browser() => {
            return (said(&id, request, NO_BROWSER), None);
        }
        Err(Failure::Auth) if !may_sign_in => return (said(&id, request, NOT_SIGNED_IN), None),
        Err(Failure::Auth) => None,
        Err(Failure::InsufficientScope(login)) => login,
    };
    let _ = tx.send(Msg::Holding(key.to_string()));
    if let Some(token) = request.pointer("/params/_meta/progressToken") {
        let _ = tx.send(Msg::Frame(json!({ "jsonrpc": "2.0", "method": "notifications/progress", "params": { "progressToken": token, "progress": 0, "message": WAITING } })));
    }
    let _ = tx.send(Msg::Note(format!("impeccable mcp: {WAITING}")));
    match upstream.sign_in().and_then(|()| upstream.call_recording_login(request).map_err(|f| match f {
        Failure::Auth => NOT_APPROVED.to_string(),
        Failure::InsufficientScope(failed_login) => {
            upstream.note_ungranted(prior_login, failed_login, request);
            unavailable_scope_message(request)
        }
        Failure::Unavailable(why) | Failure::Other(why) => why,
    })) {
        Ok(pair) => pair,
        Err(line) => (said(&id, request, &line), None),
    }
}

/// The line the agent reads, as a tool's own error result where it asked for a tool, else as an error.
fn said(id: &Value, request: &Value, line: &str) -> Value {
    if request.get("method").and_then(Value::as_str) == Some("tools/call") {
        json!({ "jsonrpc": "2.0", "id": id, "result": { "content": [{ "type": "text", "text": line }], "isError": true } })
    } else {
        json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32001, "message": line } })
    }
}

fn failed(id: &Value, f: Failure) -> Value {
    let message = match f {
        Failure::Auth | Failure::InsufficientScope(_) => NOT_APPROVED.to_string(),
        Failure::Unavailable(why) | Failure::Other(why) => why,
    };
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32603, "message": message } })
}

/// The real account service, under the CLI's stored sign-in. `browser`: whether one can open here; `open` opens one
/// on the authorization URL and says whether it did (tests hand in the fake service's).
pub fn service(env: HashMap<String, String>, browser: bool, open: Box<dyn FnMut(&str) -> bool + Send>) -> impl Upstream {
    service_in(env, None, browser, open)
}

/// [`service`], anchored to `cwd` so every proxied `/mcp` request sends `Impeccable-Project` when the folder resolves
/// to a repository key, and omits it otherwise (REN-3029).
pub fn service_in(
    env: HashMap<String, String>,
    cwd: Option<PathBuf>,
    browser: bool,
    open: Box<dyn FnMut(&str) -> bool + Send>,
) -> impl Upstream {
    Service {
        env,
        cwd,
        browser,
        open: Mutex::new(open),
        unopened: Mutex::new(None),
        inbox: std::sync::OnceLock::new(),
        project: std::sync::OnceLock::new(),
        presence: Mutex::new(std::sync::Weak::new()),
        ungranted_scopes: Mutex::new(HashMap::new()),
    }
}

/// Shared by every call in flight. Its locks are held only to read or swap a field, never across a wait, so a sign-in
/// waiting on the person holds up no other call.
struct Service {
    presence: Mutex<std::sync::Weak<Mutex<presence::Presence>>>,
    env: HashMap<String, String>,
    cwd: Option<PathBuf>,
    browser: bool,
    open: Mutex<Box<dyn FnMut(&str) -> bool + Send>>,
    /// A sign-in whose browser did not open, still waiting out its own deadline on its worker (which holds the
    /// machine's sign-in lock): until it ends, every call answers without starting another.
    unopened: Mutex<Option<std::sync::mpsc::Receiver<bool>>>,
    /// This session's claim on its inbox, once started: its instance goes with every call while held.
    inbox: std::sync::OnceLock<Arc<claims::Claims>>,
    /// This folder's `Impeccable-Project` key (`repo::repo_key`), cached once resolved.
    project: std::sync::OnceLock<String>,
    /// `(login, taste_scope) -> expires_at` entries known to be ungranted on this sign-in
    /// (explicitly unoffered by OAuth metadata or still refused after re-auth) so repeated Taste
    /// calls never loop the browser. Entries expire after `UNGRANTED_TTL`.
    ungranted_scopes: Mutex<HashMap<(u64, &'static str), Instant>>,
}

/// How long an explicitly unoffered or post-reauth-refused Taste scope stays suppressed on the
/// same sign-in before re-checking (a manual `impeccable login` mints a new login id immediately).
const UNGRANTED_TTL: Duration = Duration::from_secs(300);

impl Service {
    fn is_ungranted(&self, login: u64, scope: &'static str) -> bool {
        let now = Instant::now();
        let mut guard = self.ungranted_scopes.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, exp| *exp > now);
        guard.contains_key(&(login, scope))
    }

    fn remember_ungranted(&self, login: u64, scope: &'static str, prior_login: Option<u64>) {
        let now = Instant::now();
        let mut guard = self.ungranted_scopes.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, exp| *exp > now);
        // When an automatic re-auth minted `login` from `prior_login` and still received
        // `insufficient_scope`, carry forward `prior_login`'s still-valid Taste refusals so
        // alternating denied reads (`taste.get`) and writes (`taste.note`) cannot reset each
        // other and reopen the browser forever.
        if let Some(prev) = prior_login.filter(|p| *p != login) {
            let carried: Vec<(&'static str, Instant)> = guard
                .iter()
                .filter_map(|((l, sc), exp)| (*l == prev).then_some((*sc, *exp)))
                .collect();
            for (sc, exp) in carried {
                guard.entry((login, sc)).or_insert(exp);
            }
        }
        if guard.len() >= 64 {
            if let Some(oldest) = guard.iter().min_by_key(|(_, exp)| **exp).map(|(k, _)| *k) {
                guard.remove(&oldest);
            }
        }
        guard.insert((login, scope), now + UNGRANTED_TTL);
    }

    fn call_inner(&self, request: &Value, pinned_login: Option<Option<u64>>) -> (Result<Value, Failure>, Option<u64>) {
        let account = match Account::from_env(&self.env) {
            Ok(a) => a,
            Err(e) => return (Err(Failure::Other(e)), None),
        };
        let url = format!("{}/mcp", account.issuer);
        // Never a Keychain dialog from a process an agent started: a secret that needs one reads as signed out.
        let login_before = self.signed_in_as();
        let mut session = match Session::load_quietly(&account) {
            Ok(s) => s,
            Err(SessionError::NotSignedIn | SessionError::Expired) => {
                // Carry the login observed before the failed quiet load so an unreadable or
                // expired secret for the current sign-in updates presence to `signed_out`
                // instead of leaving a stale `signed_in`, without overwriting a newer login.
                return (Err(Failure::Auth), login_before);
            }
            Err(e) => return (Err(Failure::Other(e.to_string())), None),
        };
        if let Some(expected) = pinned_login {
            if Some(session.state.login) != expected {
                return (Err(Failure::Auth), Some(session.state.login));
            }
        }
        let instance = self.inbox.get().and_then(|c| c.instance());
        let project = self.project_key();
        let mut headers: Vec<(&str, &str)> = Vec::with_capacity(2);
        if let Some(i) = instance.as_deref() {
            headers.push(("Impeccable-Instance", i));
        }
        if let Some(p) = project {
            headers.push((impeccable_account::setup_status::PROJECT_HEADER, p));
        }
        let send = |session: &mut Session| -> Result<Value, SessionError> {
            let token = session.access_token()?;
            if let Some(expected) = pinned_login {
                if Some(session.state.login) != expected {
                    return Err(SessionError::NotSignedIn);
                }
            }
            match session.client.post_json_with(&url, &token, request.clone(), &headers) {
                Err(ApiError::Status { status: 401, .. }) => {
                    session.refresh()?;
                    if let Some(expected) = pinned_login {
                        if Some(session.state.login) != expected {
                            return Err(SessionError::NotSignedIn);
                        }
                    }
                    let refreshed = session.access_token()?;
                    if let Some(expected) = pinned_login {
                        if Some(session.state.login) != expected {
                            return Err(SessionError::NotSignedIn);
                        }
                    }
                    session.client.post_json_with(&url, &refreshed, request.clone(), &headers).map_err(SessionError::Api)
                }
                other => other.map_err(SessionError::Api),
            }
        };
        let result = match send(&mut session) {
            Ok(reply) => Ok(reply),
            Err(SessionError::NotSignedIn | SessionError::Expired) => Err(Failure::Auth),
            // 401: the sign-in is gone. 403 `insufficient_scope`: only trigger re-auth when signing
            // in again could actually grant the missing scope and we have not already seen it stay
            // ungranted on this login (e.g. Taste while `impeccable_taste_beta` is on).
            Err(SessionError::Api(ApiError::Status { status: 401, .. })) => Err(Failure::Auth),
            Err(SessionError::Api(ApiError::Status { status: 403, code, .. })) if code.as_deref() == Some("insufficient_scope") => {
                let login = session.state.login;
                if let Some(taste_scope) = required_taste_scope(request) {
                    if self.is_ungranted(login, taste_scope) {
                        return (Err(Failure::Unavailable(unavailable_scope_message(request))), Some(login));
                    }
                    match impeccable_account::scope_offered(
                        &account,
                        taste_scope,
                        Duration::from_secs(2),
                    ) {
                        Some(false) => {
                            self.remember_ungranted(login, taste_scope, None);
                            return (Err(Failure::Unavailable(unavailable_scope_message(request))), Some(login));
                        }
                        // Unreadable metadata (transient outage/timeout): don't open the browser
                        // blindly, and don't cache so recovery can re-auth on the next call.
                        None => {
                            return (Err(Failure::Unavailable(unavailable_scope_message(request))), Some(login));
                        }
                        Some(true) => {}
                    }
                }
                Err(Failure::InsufficientScope(Some(login)))
            }
            Err(SessionError::Api(ApiError::Status { status: 403, code, .. })) => Err(Failure::Other(match code {
                Some(code) => format!("Impeccable refused that ({code}). Check your plan and workspace access."),
                None => "Impeccable refused that. Check your plan and workspace access.".into(),
            })),
            // The service answered, with more than one answer may carry (a journey's stills, say): ask for less.
            Err(SessionError::Api(ApiError::Network(m))) if m == impeccable_account::http::TOO_LARGE => Err(Failure::Other(
                "Impeccable's answer was too large to read here (over 1 MB). Ask for less at once, such as fewer stills.".into(),
            )),
            Err(SessionError::Api(ApiError::Network(_))) => Err(Failure::Other("Impeccable can’t be reached right now. Try again in a minute.".into())),
            Err(e) => Err(Failure::Other(e.to_string())),
        };
        // Capture `session.state.login` AFTER `session.call` because a 401 refresh may adopt a
        // replacement sign-in and retry with its token.
        (result, Some(session.state.login))
    }
    /// Where the service's last `kind` result is kept: per account, beside its sign-in.
    fn kept_path(&self, kind: &str) -> Option<PathBuf> {
        let dir = Account::from_env(&self.env).ok()?.dir();
        Some(dir.join(format!("mcp-{}.json", kind.replace('/', "-"))))
    }

    /// The `Impeccable-Project` key for this session's folder, cached once resolved.
    fn project_key(&self) -> Option<&str> {
        if let Some(key) = self.project.get() {
            return Some(key.as_str());
        }
        let cwd = self.cwd.as_deref()?;
        let (key, _) = impeccable_account::repo::repo_key(&cwd.display().to_string(), &self.env)?;
        let _ = self.project.set(key);
        self.project.get().map(String::as_str)
    }
}

/// Decide whether a completed upstream call's auth result (`status = true` for OK, `false` for
/// Auth failure) still belongs to the active sign-in and may update the presence record.
///
/// - An OK answer requires that the exact `used_login` that made the request is still signed in:
///   if a call started while signed out, picked up a transient login, and logged out before
///   returning, `used_login = Some(id)` != `current = None` refuses to mark `signed_in`.
/// - An Auth failure updates presence when the machine is currently signed out or still on the
///   same failing login, never overwriting a newer sign-in.
fn should_record_presence_tools(
    authenticated: bool,
    used_login: Option<u64>,
    current_login: Option<u64>,
) -> bool {
    if authenticated {
        used_login.is_some() && current_login == used_login
    } else {
        current_login.is_none() || current_login == used_login
    }
}

impl Upstream for Service {
    fn upload(&self, url: &str, content_type: &str, bytes: &[u8]) -> Result<(), String> {
        let account = Account::from_env(&self.env).map_err(|e| e.to_string())?;
        // Up to 50 MB: more time than a tool call's minute.
        let client = impeccable_account::http::Client::with_deadline(&account, std::time::Duration::from_secs(600));
        match client.put_bytes(url, content_type, bytes) {
            Ok(_) => Ok(()),
            Err(ApiError::Status { status: 403, .. }) => Err("That upload is no longer allowed. Call artifact.asset again.".into()),
            Err(ApiError::Network(_)) => Err("Impeccable can’t be reached right now. Try again in a minute.".into()),
            Err(e) => Err(format!("The upload failed ({e}). Call artifact.asset again.")),
        }
    }

    fn call(&self, request: &Value) -> Result<Value, Failure> {
        self.call_recording_login(request).map(|(reply, _)| reply)
    }

    fn call_recording_login(&self, request: &Value) -> Result<(Value, Option<u64>), Failure> {
        let (result, used_login) = self.call_inner(request, None);
        let status = match &result {
            Ok(_) => Some(true),
            Err(Failure::Auth) => Some(false),
            _ => None,
        };
        if let Some(status) = status {
            if let Some(p) = self
                .presence
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .upgrade()
            {
                let mut p = p.lock().unwrap_or_else(|e| e.into_inner());
                let current = self.signed_in_as();
                // Tie presence updates to the exact login the request actually used so a
                // sign-in followed by a logout during an in-flight call can never record
                // `signed_in` after logout, and a stale 401 cannot overwrite a newer login.
                if should_record_presence_tools(status, used_login, current) {
                    p.tools(status);
                }
            }
        }
        result.map(|reply| (reply, used_login))
    }

    fn call_pinned(&self, request: &Value, expected_login: Option<u64>) -> Result<Value, Failure> {
        self.call_inner(request, Some(expected_login)).0
    }

    fn presence(&self, record: std::sync::Weak<Mutex<presence::Presence>>) {
        *self.presence.lock().unwrap_or_else(|e| e.into_inner()) = record;
    }

    fn kept_tools_any_login(&self) -> Option<Value> {
        let kept: Value =
            serde_json::from_slice(&std::fs::read(self.kept_path("tools/list")?).ok()?).ok()?;
        Some(kept.get("result")?.clone())
    }

    fn note_ungranted(&self, prior_login: Option<u64>, failed_login: Option<u64>, request: &Value) {
        if let (Some(login), Some(taste_scope)) = (failed_login, required_taste_scope(request)) {
            self.remember_ungranted(login, taste_scope, prior_login);
        }
    }

    fn browser(&self) -> bool {
        self.browser
    }

    fn claims(&self, here: Option<(&HashMap<String, String>, &std::path::Path)>) -> Option<Arc<claims::Claims>> {
        let (env, cwd) = here.map(|(e, c)| (e.clone(), c.to_path_buf()))?;
        let door = Arc::new(ClaimsDoor { env: self.env.clone() });
        let started = Arc::new(claims::Claims::start(door, move || claims::find(&env, &cwd))?);
        self.inbox.set(started.clone()).ok()?;
        Some(started)
    }

    fn signed_in_as(&self) -> Option<u64> {
        let account = Account::from_env(&self.env).ok()?;
        impeccable_account::store::Store::new(&account).state().filter(|s| s.signed_in).map(|s| s.login)
    }

    fn studio_origins(&self) -> Vec<String> {
        let Ok(account) = Account::from_env(&self.env) else { return Vec::new() };
        match account.issuer.as_str() {
            impeccable_account::config::DEFAULT_ACCOUNT_URL => {
                vec!["https://app.impeccable.style".into(), "https://impeccable.style".into()]
            }
            "https://api.impeccable-staging.style" => {
                vec!["https://app.impeccable-staging.style".into(), "https://impeccable-staging.style".into()]
            }
            other => vec![other.to_string()],
        }
    }

    fn kept(&self, kind: &str) -> Option<Value> {
        let by = self.signed_in_as()?;
        let kept: Value = serde_json::from_slice(&std::fs::read(self.kept_path(kind)?).ok()?).ok()?;
        (kept["login"].as_u64() == Some(by)).then(|| kept["result"].clone())
    }

    fn keep(&self, kind: &str, result: &Value, by: Option<u64>) {
        // Only for the sign-in that fetched it, and only while it is still the current one.
        let (Some(by), Some(path)) = (by, self.kept_path(kind)) else { return };
        if self.signed_in_as() != Some(by) {
            return;
        }
        // Whole or not at all: another session reads it at any moment.
        let tmp = path.with_extension(format!("{}.{:?}.tmp", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
        if std::fs::write(&tmp, json!({ "login": by, "result": result }).to_string()).is_ok() && std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    fn sign_in(&self) -> Result<(), String> {
        if !self.browser {
            return Err(NO_BROWSER.into());
        }
        {
            let mut unopened = self.unopened.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(pending) = unopened.as_ref() {
                if matches!(pending.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)) {
                    return Err(NO_BROWSER.into());
                }
                *unopened = None;
            }
        }
        let dir = Account::from_env(&self.env).map_err(|_| NO_BROWSER.to_string())?.dir();
        let Some(held) = SignInLock::take(&dir)? else {
            // Another agent's sign-in is open: wait for it, then try with what it stored.
            return Ok(());
        };
        // The sign-in waits on its own thread for the browser's callback; a browser that did not open answers at
        // once (its listener ends with its own deadline), never after the five minutes.
        let (done_tx, done_rx) = std::sync::mpsc::channel::<bool>();
        let env = self.env.clone();
        let (url_tx, url_rx) = std::sync::mpsc::channel::<String>();
        // The worker holds the machine's sign-in lock until its login ends, so no other sign-in overlaps it.
        std::thread::spawn(move || {
            let _held = held;
            let signed = impeccable_account::login(&env, &mut |url: &str| { let _ = url_tx.send(url.to_string()); }, SIGN_IN_WAIT);
            let _ = done_tx.send(signed.is_ok());
        });
        // The URL is opened here, on this thread, where `open` lives; nothing else ever sees it.
        let Ok(url) = url_rx.recv_timeout(Duration::from_secs(30)) else {
            return Err(NOT_APPROVED.into());
        };
        let opened = (self.open.lock().unwrap_or_else(|e| e.into_inner()))(&url);
        if !opened {
            *self.unopened.lock().unwrap_or_else(|e| e.into_inner()) = Some(done_rx);
            return Err(NO_BROWSER.into());
        }
        match done_rx.recv_timeout(SIGN_IN_WAIT + Duration::from_secs(5)) {
            Ok(true) => Ok(()),
            _ => Err(NOT_APPROVED.into()),
        }
    }
}

/// The claims door on the account service, under the CLI's stored sign-in. It never opens a browser or a Keychain
/// dialog: without a sign-in the claim simply isn't taken.
struct ClaimsDoor {
    env: HashMap<String, String>,
}

impl claims::Door for ClaimsDoor {
    fn post(&self, body: &Value, deadline: Duration) -> Result<Value, lease::Answer> {
        let account = Account::from_env(&self.env).map_err(|_| lease::Answer::Failed)?;
        let url = format!("{}/cli/v1/needs-you/claims", account.issuer);
        let mut session = Session::load_quietly(&account).map_err(|_| lease::Answer::Failed)?;
        session.client = impeccable_account::http::Client::with_deadline(&account, deadline);
        match session.call(|client, token| client.post_json(&url, token, body.clone())) {
            Ok(v) => Ok(v),
            Err(SessionError::Api(ApiError::Status { status: 404, .. })) => Err(lease::Answer::Missing),
            // No workspace to claim in, or a field the server won't take: the same body won't do better.
            Err(SessionError::Api(ApiError::Status { status: 400, .. })) => Err(lease::Answer::Rejected),
            Err(SessionError::Api(ApiError::Status { status: 409, code, .. })) if code.as_deref() == Some("conflict") => Err(lease::Answer::Conflict),
            Err(SessionError::Api(ApiError::Status { status: 409, .. })) => Err(lease::Answer::Lapsed),
            Err(_) => Err(lease::Answer::Failed),
        }
    }

    fn issuer(&self) -> Option<String> {
        Account::from_env(&self.env).ok().map(|a| a.issuer)
    }

    /// `impeccable_needs_you_claims: true` in the signed-in issuer's OAuth metadata. Without a sign-in, or without an
    /// answer, it is read again later (None); another issuer, or the field missing or false, is off.
    fn switch(&self) -> Option<bool> {
        let account = Account::from_env(&self.env).ok()?;
        if !impeccable_account::store::Store::new(&account).state().is_some_and(|s| s.signed_in) {
            return None;
        }
        let url = format!("{}/.well-known/oauth-authorization-server", account.issuer);
        let doc = impeccable_account::http::Client::with_deadline(&account, Duration::from_secs(5)).get_json(&url, None).ok()?;
        Some(doc["issuer"].as_str() == Some(account.issuer.as_str()) && doc["impeccable_needs_you_claims"] == json!(true))
    }
}

/// Whether a browser can open here: not over SSH, not where `IMPECCABLE_NO_BROWSER` says so (as `login` reads it), and
/// on Linux only with a display.
pub fn can_open_browser(env: &HashMap<String, String>) -> bool {
    let set = |k: &str| env.get(k).is_some_and(|v| !v.is_empty());
    // Read as `impeccable login` reads it (`Io::env_truthy`): 1, true, yes or on, in any case.
    let no_browser = env.get("IMPECCABLE_NO_BROWSER").is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"));
    if set("SSH_CONNECTION") || set("SSH_TTY") || no_browser {
        return false;
    }
    !cfg!(target_os = "linux") || set("DISPLAY") || set("WAYLAND_DISPLAY")
}

fn open_browser(url: &str) -> bool {
    let mut cmd = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    } else {
        std::process::Command::new("xdg-open")
    };
    cmd.arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// One sign-in at a time on this machine. `take` returns the lock to hold while signing in, or None after waiting
/// out another agent's sign-in (it ended, or `SIGN_IN_WAIT` passed).
struct SignInLock(PathBuf);

impl SignInLock {
    fn take(dir: &std::path::Path) -> Result<Option<SignInLock>, String> {
        let _ = std::fs::create_dir_all(dir);
        let path = dir.join("mcp-sign-in.lock");
        let started = Instant::now();
        let mut waited = false;
        loop {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => return Ok(if waited { drop(SignInLock(path)); None } else { Some(SignInLock(path)) }),
                // Only another sign-in holding it is waited for; anything else (no permission, no disk) ends now.
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(format!("Could not start the sign-in: {e}")),
                Err(_) => {
                    let stale = std::fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| SystemTime::now().duration_since(t).ok())
                        .is_some_and(|age| age > SIGN_IN_WAIT + Duration::from_secs(30));
                    if stale {
                        // A stale lock that can't be removed (another user's, say) ends the wait; it is never retried.
                        std::fs::remove_file(&path).map_err(|e| format!("Could not start the sign-in: {e}"))?;
                        continue;
                    }
                    if started.elapsed() > SIGN_IN_WAIT {
                        return Err(NOT_APPROVED.into());
                    }
                    waited = true;
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
        }
    }
}

impl Drop for SignInLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod presence_guard_tests {
    use super::should_record_presence_tools;

    #[test]
    fn presence_tools_update_requires_matching_request_login() {
        // OK answer is accepted ONLY when the exact login that made the request is still active.
        assert!(should_record_presence_tools(true, Some(7), Some(7)));
        // Login-then-logout race: request used login 7, logout completed before response -> MUST NOT mark signed_in.
        assert!(!should_record_presence_tools(true, Some(7), None));
        // Signed-out None == None must NEVER mark signed_in.
        assert!(!should_record_presence_tools(true, None, None));
        // Account switch while OK was in flight -> MUST NOT apply login 7's result to login 8.
        assert!(!should_record_presence_tools(true, Some(7), Some(8)));

        // Auth failure is accepted when signed out or still on the same failing login,
        // never overwriting a newer sign-in.
        assert!(should_record_presence_tools(false, None, None));
        assert!(should_record_presence_tools(false, Some(7), Some(7)));
        assert!(should_record_presence_tools(false, Some(7), None));
        assert!(!should_record_presence_tools(false, None, Some(8)));
        assert!(!should_record_presence_tools(false, Some(7), Some(8)));
    }
}

#[cfg(test)]
mod tests;
