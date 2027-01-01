//! `impeccable loop listen`: dial-out real-time delivery listener for remote agent hosts.
//!
//! Connects out to `GET /cli/v1/needs-you/events` over a zero-content WebSocket and drains
//! `GET /cli/v1/needs-you/deliveries` on connect and on each `{"refresh":"deliveries"}` ping,
//! forwarding each metadata-only notice to `--wake <url>`, `--exec <cmd>`, or stdout NDJSON.
//! Never marks answers fetched (the woken agent reads the actual answer through `loop.answer`)
//! and never lets our servers dial customer URLs (zero SSRF).

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use impeccable_account::config::Account;
use impeccable_account::codex;
use impeccable_account::http::ApiError;
use impeccable_account::session::{Session, SessionError};
use impeccable_common::Io;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use ureq::rustls;
use url::Url;

const USAGE: &str = "\
Usage: impeccable loop listen [--wake <url>] [--exec <cmd>] [--wake-codex] [--codex-thread <id>] [--workspace <slug>] [--item <id>] [--session <name>] [--wait-one] [--timeout <sec>] [--replay] [--once]

Listens for newly answered Loop cards and wakes your local or remote agent harness.
Starts from now by default (never replays older deliveries unless --replay is passed;
passing --item <id> also delivers an already-pending notice for that specific card).
Without --wake, --exec, or --wake-codex, writes one JSON notice per line to stdout.

Options:
  --wake <url>          POST each zero-content delivery notice as JSON to <url> (http or https)
  --exec <cmd>          Run <cmd> for each delivery (JSON on stdin, IMPECCABLE_* env vars)
  --wake-codex          Wake a Codex CLI session via `codex queue` (uses --codex-thread or CODEX_THREAD_ID)
  --codex-thread <id>   Codex thread UUID or session name to wake (implies --wake-codex)
  --workspace <slug>    Watch only one workspace ('-' for personal, or an org slug)
  --item <id>           Watch only one Loop card id (also catches fast answers before connect)
  --session <name>      Watch only deliveries for one session name (`from`)
  --wait-one            Exit 0 after dispatching the first matching delivery (for background tasks)
  --timeout <sec>       Stop waiting and exit 124 after <sec> seconds (1..=86400)
  --replay              Also deliver pending notices that existed before listen started
  --once                Drain pending deliveries once and exit
";

const CODEX_WAKE_MESSAGE: &str = "An answer or reply is ready. Call loop.answer.";
const CODEX_WAKE_TIMEOUT: Duration = Duration::from_secs(15);

const PING_INTERVAL: Duration = Duration::from_secs(10);
const PONG_TIMEOUT: Duration = Duration::from_secs(30);
const RETRY_INTERVAL: Duration = Duration::from_secs(5);
const MAX_TIMEOUT_SECS: u64 = 86_400;
const EXIT_TIMEOUT: i32 = 124;
const MAX_FRAME_BYTES: usize = 65_536;
const MAX_DRAIN_PAGES: usize = 1_000;
const SEEN_CAP: usize = 4_096;
/// The first pause before reconnecting; each failed connect doubles it up to [`BACKOFF_CAP`].
const BACKOFF_START: Duration = Duration::from_secs(1);
/// The longest pause between connects. The service refills a person's connects one every 30 s
/// (10 at most), so a listener that retried every 30 s forever would keep that bucket empty.
const BACKOFF_CAP: Duration = Duration::from_secs(300);
/// The longest `Retry-After` honoured; a longer one is read as this.
const RETRY_AFTER_CAP: Duration = Duration::from_secs(3_600);
const WORKER_COUNT: usize = 4;
const DISPATCH_QUEUE_CAP: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
struct CodexWake {
    bin: String,
    thread: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Options {
    wake: Option<Url>,
    exec: Option<String>,
    wake_codex: bool,
    codex_thread: Option<String>,
    codex_wake: Option<CodexWake>,
    workspace: Option<String>,
    item: Option<String>,
    session: Option<String>,
    wait_one: bool,
    timeout: Option<Duration>,
    replay: bool,
    once: bool,
    help: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListenOutcome {
    Done,
    TimedOut,
}

#[derive(Debug)]
enum DrainError {
    TimedOut,
    Failed(String),
}

fn deadline_expired(deadline: Option<Instant>) -> bool {
    deadline.is_some_and(|d| Instant::now() >= d)
}

fn remaining_budget(deadline: Option<Instant>, cap: Duration) -> Result<Duration, ()> {
    match deadline {
        Some(d) => match d.checked_duration_since(Instant::now()) {
            Some(rem) if !rem.is_zero() => Ok(rem.min(cap)),
            _ => Err(()),
        },
        None => Ok(cap),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Notice {
    id: String,
    item_id: String,
    workspace: String,
    state: String,
    question_key: Option<String>,
    session: Option<String>,
}

impl Notice {
    fn from_json(v: &Value) -> Option<Self> {
        Some(Self {
            id: v.get("id")?.as_str()?.to_string(),
            item_id: v.get("itemId")?.as_str()?.to_string(),
            workspace: v.get("workspace")?.as_str()?.to_string(),
            state: v.get("state")?.as_str()?.to_string(),
            question_key: v.get("questionKey").and_then(Value::as_str).map(str::to_string),
            session: v.get("session").and_then(Value::as_str).map(str::to_string),
        })
    }

    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "itemId": self.item_id,
            "workspace": self.workspace,
            "state": self.state,
            "questionKey": self.question_key,
            "session": self.session,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct TargetMask {
    wake: bool,
    exec: bool,
    codex: bool,
}

impl TargetMask {
    fn from_opts(opts: &Options) -> Self {
        Self {
            wake: opts.wake.is_some(),
            exec: opts.exec.is_some(),
            codex: opts.codex_wake.is_some(),
        }
    }

    fn is_empty(self) -> bool {
        !self.wake && !self.exec && !self.codex
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlotState {
    InFlight,
    Failed(TargetMask),
    Done,
}

/// Tracks delivery cursor and deduplication without ever skipping a failed or in-flight notice.
///
/// `cursor` only advances across a contiguous prefix of confirmed-delivered notices (or pages
/// with no pending/failed slots), so a failed wake is retried on the next drain while later
/// already-succeeded notices are skipped via `seen` / `slots[id] == Done`. When both `--wake`
/// and `--exec` are configured, `SlotState::Failed(remaining)` remembers only the failed
/// destination(s) so retries never repeat an already-succeeded destination.
#[derive(Default)]
struct DeliveryTracker {
    cursor: Option<String>,
    seen: HashSet<String>,
    slots: BTreeMap<String, SlotState>,
    pending_retry: bool,
}

impl DeliveryTracker {
    fn is_seen(&self, id: &str) -> bool {
        self.seen.contains(id) || matches!(self.slots.get(id), Some(SlotState::Done))
    }

    fn is_in_flight(&self, id: &str) -> bool {
        matches!(self.slots.get(id), Some(SlotState::InFlight))
    }

    fn has_in_flight(&self) -> bool {
        self.slots.values().any(|s| *s == SlotState::InFlight)
    }

    fn needs_retry(&self) -> bool {
        self.pending_retry
    }

    fn targets_for(&self, id: &str, default: TargetMask) -> TargetMask {
        match self.slots.get(id) {
            Some(SlotState::Failed(remaining)) => *remaining,
            _ => default,
        }
    }

    fn mark_in_flight(&mut self, id: &str) {
        self.slots.insert(id.to_string(), SlotState::InFlight);
    }

    fn record_done(&mut self, id: &str) {
        self.trim_seen_if_needed();
        self.seen.insert(id.to_string());
        self.slots.insert(id.to_string(), SlotState::Done);
        self.advance_contiguous_cursor();
    }

    fn record_failed(&mut self, id: &str, remaining: TargetMask) {
        self.slots.insert(id.to_string(), SlotState::Failed(remaining));
        self.pending_retry = true;
    }

    fn record_outcome(&mut self, id: &str, remaining: TargetMask) {
        if remaining.is_empty() {
            self.record_done(id);
        } else {
            self.record_failed(id, remaining);
        }
    }

    fn advance_cursor_if_unblocked(&mut self, id: &str) {
        if self.slots.is_empty() && self.cursor.as_deref().is_none_or(|c| id > c) {
            self.cursor = Some(id.to_string());
        }
    }

    fn advance_contiguous_cursor(&mut self) {
        while matches!(self.slots.first_key_value(), Some((_, SlotState::Done))) {
            if let Some((id, _)) = self.slots.pop_first() {
                if self.cursor.as_deref().is_none_or(|c| id.as_str() > c) {
                    self.cursor = Some(id);
                }
            }
        }
        self.pending_retry = self
            .slots
            .values()
            .any(|s| matches!(s, SlotState::Failed(_)));
        if self.slots.is_empty() && self.seen.len() >= SEEN_CAP {
            self.seen.clear();
        }
    }

    fn trim_seen_if_needed(&mut self) {
        if self.seen.len() < SEEN_CAP {
            return;
        }
        if let Some(ref cur) = self.cursor {
            self.seen.retain(|id| id.as_str() > cur.as_str());
        }
        if self.seen.len() >= SEEN_CAP {
            // Retain only IDs not already tracked by `slots` (all `Done` slots above a blocked
            // cursor remain guarded by `self.slots` in `is_seen`).
            self.seen.clear();
        }
    }
}

struct DispatchPool {
    tx: Option<mpsc::SyncSender<(Notice, TargetMask)>>,
    rx: mpsc::Receiver<(String, TargetMask, Option<String>)>,
    workers: Vec<std::thread::JoinHandle<()>>,
}

impl DispatchPool {
    fn new(
        wake: Option<Url>,
        exec: Option<String>,
        codex_wake: Option<CodexWake>,
        deadline: Option<Instant>,
    ) -> Self {
        let (job_tx, job_rx) = mpsc::sync_channel::<(Notice, TargetMask)>(DISPATCH_QUEUE_CAP);
        let shared_rx = Arc::new(Mutex::new(job_rx));
        let (res_tx, res_rx) = mpsc::channel::<(String, TargetMask, Option<String>)>();
        let mut workers = Vec::with_capacity(WORKER_COUNT);
        for _ in 0..WORKER_COUNT {
            let rx = Arc::clone(&shared_rx);
            let tx = res_tx.clone();
            let wake_opt = wake.clone();
            let exec_opt = exec.clone();
            let codex_opt = codex_wake.clone();
            workers.push(std::thread::spawn(move || loop {
                let (notice, targets) = {
                    let guard = rx.lock().unwrap_or_else(|e| e.into_inner());
                    match guard.recv() {
                        Ok(item) => item,
                        Err(_) => break,
                    }
                };
                let (remaining, err) = dispatch_background(
                    &notice,
                    targets,
                    wake_opt.as_ref(),
                    exec_opt.as_deref(),
                    codex_opt.as_ref(),
                    deadline,
                );
                let _ = tx.send((notice.id, remaining, err));
            }));
        }
        Self {
            tx: Some(job_tx),
            rx: res_rx,
            workers,
        }
    }

    fn try_submit(&self, notice: Notice, targets: TargetMask) -> Result<(), String> {
        let Some(ref tx) = self.tx else {
            return Err("dispatch pool shut down".into());
        };
        tx.try_send((notice, targets))
            .map_err(|e| format!("dispatch queue full or closed: {e}"))
    }

    fn poll_results(&self, tracker: &mut DeliveryTracker, io: &mut Io) {
        while let Ok((id, remaining, err)) = self.rx.try_recv() {
            if let Some(e) = err {
                io.err(&format!("loop listen: {e}\n"));
            }
            tracker.record_outcome(&id, remaining);
        }
    }

    fn drain_in_flight(&self, tracker: &mut DeliveryTracker, io: &mut Io, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        while tracker.has_in_flight() {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            match self.rx.recv_timeout(remaining.min(Duration::from_millis(50))) {
                Ok((id, rem, err)) => {
                    if let Some(e) = err {
                        io.err(&format!("loop listen: {e}\n"));
                    }
                    tracker.record_outcome(&id, rem);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    }
}

impl Drop for DispatchPool {
    fn drop(&mut self) {
        self.tx.take();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut opts = Options::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                opts.help = true;
                return Ok(opts);
            }
            "--replay" => opts.replay = true,
            "--once" => opts.once = true,
            "--wait-one" => opts.wait_one = true,
            "--wake-codex" => opts.wake_codex = true,
            "--codex-thread" => {
                if opts.codex_thread.is_some() {
                    return Err("--codex-thread may be given only once.".into());
                }
                let raw = iter
                    .next()
                    .ok_or("--codex-thread requires a thread id or name.")?
                    .trim();
                if !valid_codex_thread(raw) {
                    return Err(format!("Invalid --codex-thread value: {raw}"));
                }
                opts.codex_thread = Some(raw.to_string());
                opts.wake_codex = true;
            }
            "--wake" => {
                if opts.wake.is_some() {
                    return Err("--wake may be given only once.".into());
                }
                let raw = iter.next().ok_or("--wake requires a URL.")?;
                let parsed = Url::parse(raw).map_err(|_| format!("Invalid --wake URL: {raw}"))?;
                if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
                    return Err("--wake URL must use http:// or https:// with a host.".into());
                }
                opts.wake = Some(parsed);
            }
            "--exec" => {
                if opts.exec.is_some() {
                    return Err("--exec may be given only once.".into());
                }
                let cmd = iter.next().ok_or("--exec requires a command.")?;
                if cmd.trim().is_empty() {
                    return Err("--exec command must not be blank.".into());
                }
                opts.exec = Some(cmd.clone());
            }
            "--workspace" => {
                if opts.workspace.is_some() {
                    return Err("--workspace may be given only once.".into());
                }
                let ws = iter.next().ok_or("--workspace requires a slug.")?.trim();
                if !valid_workspace(ws) {
                    return Err(format!("Invalid --workspace slug: {ws}"));
                }
                opts.workspace = Some(ws.to_ascii_lowercase());
            }
            "--item" => {
                if opts.item.is_some() {
                    return Err("--item may be given only once.".into());
                }
                let id = iter.next().ok_or("--item requires a card id.")?.trim();
                if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_graphic()) {
                    return Err(format!("Invalid --item id: {id}"));
                }
                opts.item = Some(id.to_string());
            }
            "--session" => {
                if opts.session.is_some() {
                    return Err("--session may be given only once.".into());
                }
                let name = iter.next().ok_or("--session requires a session name.")?.trim();
                if name.is_empty() || name.chars().count() > 80 {
                    return Err("Invalid --session name.".into());
                }
                opts.session = Some(name.to_string());
            }
            "--timeout" => {
                if opts.timeout.is_some() {
                    return Err("--timeout may be given only once.".into());
                }
                let raw = iter.next().ok_or("--timeout requires seconds.")?.trim();
                let secs: u64 = raw
                    .parse()
                    .map_err(|_| format!("Invalid --timeout seconds: {raw}"))?;
                if secs == 0 || secs > MAX_TIMEOUT_SECS {
                    return Err(format!("--timeout must be between 1 and {MAX_TIMEOUT_SECS} seconds."));
                }
                opts.timeout = Some(Duration::from_secs(secs));
            }
            other => return Err(format!("Unknown loop listen argument: {other}\n{USAGE}")),
        }
    }
    if opts.once && opts.wait_one {
        return Err("--once and --wait-one cannot be used together.".into());
    }
    Ok(opts)
}

fn matches_filter(notice: &Notice, opts: &Options) -> bool {
    if let Some(ref item_id) = opts.item {
        if notice.item_id != *item_id {
            return false;
        }
    }
    if let Some(ref session) = opts.session {
        if notice.session.as_deref() != Some(session.as_str()) {
            return false;
        }
    }
    true
}

fn valid_workspace(s: &str) -> bool {
    if s == "-" {
        return true;
    }
    let bytes = s.as_bytes();
    if bytes.is_empty() || bytes.len() > 40 {
        return false;
    }
    bytes[0].is_ascii_alphanumeric()
        && bytes[bytes.len() - 1].is_ascii_alphanumeric()
        && bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'-')
}

fn valid_codex_thread(s: &str) -> bool {
    !s.is_empty()
        && s.chars().count() <= 80
        && !s.starts_with('-')
        && !s.chars().any(char::is_control)
}

fn resolve_codex_bin(env: &HashMap<String, String>) -> String {
    if let Some(bin) = env.get("IMPECCABLE_CODEX_BIN").map(|v| v.trim()).filter(|v| !v.is_empty()) {
        return bin.to_string();
    }
    #[cfg(windows)]
    if let Some(path) = env.get("PATH") {
        for dir in std::env::split_paths(path).filter(|d| d.is_absolute()) {
            for ext in [".exe", ".cmd", ".bat"] {
                let candidate = dir.join(format!("codex{ext}"));
                if candidate.is_file() {
                    return candidate.to_string_lossy().into_owned();
                }
            }
        }
    }
    "codex".to_string()
}

fn resolve_codex_wake(
    opts: &Options,
    env: &HashMap<String, String>,
) -> Result<Option<CodexWake>, String> {
    if !opts.wake_codex {
        return Ok(None);
    }
    let thread = match &opts.codex_thread {
        Some(id) => id.clone(),
        None => {
            let raw = env
                .get("CODEX_THREAD_ID")
                .map(String::as_str)
                .unwrap_or("")
                .trim();
            if raw.is_empty() {
                return Err(
                    "--wake-codex requires --codex-thread <id> or a CODEX_THREAD_ID environment variable."
                        .into(),
                );
            }
            if !valid_codex_thread(raw) {
                return Err(format!("Invalid CODEX_THREAD_ID: {raw}"));
            }
            raw.to_string()
        }
    };
    Ok(Some(CodexWake {
        bin: resolve_codex_bin(env),
        thread,
    }))
}

pub(crate) fn run(args: &[String], io: &mut Io) -> i32 {
    let mut opts = match parse_args(args) {
        Ok(o) => o,
        Err(e) => {
            io.err(&format!("{e}\n"));
            return 1;
        }
    };
    if opts.help {
        io.out(USAGE);
        return 0;
    }
    opts.codex_wake = match resolve_codex_wake(&opts, &io.env) {
        Ok(w) => w,
        Err(e) => {
            io.err(&format!("{e}\n"));
            return 1;
        }
    };
    let account = match Account::from_env(&io.env) {
        Ok(a) => a,
        Err(e) => {
            io.err(&format!("{e}\n"));
            return 1;
        }
    };
    if opts.once {
        let mut tracker = DeliveryTracker::default();
        let deadline = opts.timeout.map(|d| Instant::now() + d);
        return match drain_deliveries(
            &account,
            &opts,
            &mut tracker,
            None,
            MAX_DRAIN_PAGES,
            deadline,
            io,
        ) {
            Ok(_) => 0,
            Err(DrainError::TimedOut) => {
                io.err("Timed out waiting for a Loop delivery.\n");
                EXIT_TIMEOUT
            }
            Err(DrainError::Failed(e)) => {
                io.err(&format!("{e}\n"));
                exit_for(&e)
            }
        };
    }
    let _listener = match claim_listener(&account) {
        Ok(f) => f,
        Err(e) => {
            io.err(&format!("{}\n", if codex::folder_denied(&io.env) { codex::BLOCKED } else { &e }));
            return 1;
        }
    };
    match listen_loop(&account, &opts, io, None, RETRY_INTERVAL) {
        Ok(ListenOutcome::Done) => 0,
        Ok(ListenOutcome::TimedOut) => {
            io.err("Timed out waiting for a Loop delivery.\n");
            EXIT_TIMEOUT
        }
        Err(e) => {
            io.err(&format!("{e}\n"));
            exit_for(&e)
        }
    }
}

/// [`impeccable_account::SIGNED_OUT`] when the error's line says to sign in
/// (it ends as [`format_session_error`]'s sign-in lines do), else 1.
fn exit_for(message: &str) -> i32 {
    let run_login = format!("Run `{}` and try again.", impeccable_account::login_command_here());
    if message.ends_with(&run_login) { impeccable_account::SIGNED_OUT } else { 1 }
}

fn format_session_error(err: SessionError) -> (String, bool) {
    let login = impeccable_account::login_command_here();
    match err {
        SessionError::NotSignedIn => (
            format!("You are not signed in to Impeccable. Run `{login}` and try again."),
            true,
        ),
        SessionError::Expired => (
            format!("Your Impeccable sign-in expired or was revoked. Run `{login}` and try again."),
            true,
        ),
        SessionError::Api(ApiError::Status { status: 401, .. }) => (
            format!("Your Impeccable sign-in needs attention. Run `{login}` and try again."),
            true,
        ),
        SessionError::Api(ApiError::Status { status: 403, code, .. }) => (
            if code.as_deref() == Some("not_entitled") {
                "Impeccable requires an active Pro or Team plan for Loop deliveries.".into()
            } else {
                "This account does not have access to Loop deliveries.".into()
            },
            true,
        ),
        SessionError::Api(ApiError::Status { status: 404, .. }) => (
            "Loop delivery listener is not enabled on this server.".into(),
            true,
        ),
        other if codex::blocked(&impeccable_common::process_env(), &other) => (codex::BLOCKED.into(), false),
        other => (format!("Loop listener error: {other:?}"), false),
    }
}

fn deliveries_url(issuer: &str, workspace: Option<&str>, after: Option<&str>) -> String {
    let mut url = format!("{}/cli/v1/needs-you/deliveries", issuer.trim_end_matches('/'));
    let mut sep = '?';
    if let Some(ws) = workspace {
        url.push(sep);
        url.push_str("workspace=");
        url.push_str(ws);
        sep = '&';
    }
    if let Some(a) = after {
        url.push(sep);
        url.push_str("after=");
        url.push_str(a);
    }
    url
}

fn events_url(issuer: &str, listener: &str, workspace: Option<&str>) -> String {
    let base = issuer.trim_end_matches('/');
    let ws_base = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        base.to_string()
    };
    let mut url = format!("{ws_base}/cli/v1/needs-you/events?listener={listener}");
    if let Some(ws) = workspace {
        url.push_str("&workspace=");
        url.push_str(ws);
    }
    url
}

/// Advances `tracker` past historical deliveries that already existed when `loop listen` booted,
/// without dispatching them, so fresh container/VM boots never replay old cards.
/// When `--item <id>` is given, a pending notice for that specific card is NOT skipped (and is
/// returned in `matched_pending`), preventing the race where a person answers in the milliseconds
/// between `loop.post` and `loop listen --wait-one --item <id>`.
fn seed_cursor(
    account: &Account,
    opts: &Options,
    tracker: &mut DeliveryTracker,
    max_pages: usize,
    deadline: Option<Instant>,
) -> Result<(usize, Option<Notice>), DrainError> {
    let mut session = Session::load_quietly(account)
        .map_err(|e| DrainError::Failed(format_session_error(e).0))?;
    let mut skipped = 0usize;
    let mut matched_pending: Option<Notice> = None;
    let mut page_after = tracker.cursor.clone();
    let mut pages = 0usize;

    let rollback = |tracker: &mut DeliveryTracker, pending: &Option<Notice>| {
        if let Some(n) = pending {
            tracker.slots.remove(&n.id);
        }
    };

    loop {
        let Ok(budget) = remaining_budget(deadline, Duration::from_secs(15)) else {
            rollback(tracker, &matched_pending);
            return Err(DrainError::TimedOut);
        };
        session.client = impeccable_account::http::Client::with_deadline(account, budget);
        pages += 1;
        let url = deliveries_url(&account.issuer, opts.workspace.as_deref(), page_after.as_deref());
        let body = match session.call(|client, token| client.get_json(&url, Some(token))) {
            Ok(b) => b,
            Err(e) => {
                rollback(tracker, &matched_pending);
                if deadline_expired(deadline) {
                    return Err(DrainError::TimedOut);
                }
                return Err(DrainError::Failed(format_session_error(e).0));
            }
        };
        let items = body
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for raw in &items {
            let Some(notice) = Notice::from_json(raw) else {
                continue;
            };
            if opts.item.is_some() && matches_filter(&notice, opts) && matched_pending.is_none() {
                // Reserve a blocking slot so later unrelated notices on this or subsequent pages
                // cannot advance `tracker.cursor` past this notice before it is delivered.
                tracker.mark_in_flight(&notice.id);
                matched_pending = Some(notice);
                continue;
            }
            if !tracker.is_seen(&notice.id) {
                tracker.record_done(&notice.id);
                skipped += 1;
            } else {
                tracker.advance_cursor_if_unblocked(&notice.id);
            }
        }
        match body.get("next").and_then(Value::as_str) {
            Some(next) if !next.is_empty() && page_after.as_deref() != Some(next) => {
                if matched_pending.is_none() {
                    tracker.advance_cursor_if_unblocked(next);
                }
                page_after = Some(next.to_string());
                if pages >= max_pages {
                    rollback(tracker, &matched_pending);
                    return Err(DrainError::Failed(format!(
                        "Initial delivery backlog exceeded {max_pages} pages while seeding cursor."
                    )));
                }
            }
            _ => break,
        }
    }
    if deadline_expired(deadline) {
        rollback(tracker, &matched_pending);
        return Err(DrainError::TimedOut);
    }
    Ok((skipped, matched_pending))
}

fn drain_deliveries(
    account: &Account,
    opts: &Options,
    tracker: &mut DeliveryTracker,
    pool: Option<&DispatchPool>,
    max_pages: usize,
    deadline: Option<Instant>,
    io: &mut Io,
) -> Result<usize, DrainError> {
    let mut session = Session::load_quietly(account)
        .map_err(|e| DrainError::Failed(format_session_error(e).0))?;
    let mut dispatched = 0usize;
    let mut sync_failures = 0usize;
    let mut page_after = tracker.cursor.clone();
    let mut pages = 0usize;
    let mut truncated = false;

    loop {
        let Ok(budget) = remaining_budget(deadline, Duration::from_secs(15)) else {
            return Err(DrainError::TimedOut);
        };
        session.client = impeccable_account::http::Client::with_deadline(account, budget);
        pages += 1;
        let url = deliveries_url(&account.issuer, opts.workspace.as_deref(), page_after.as_deref());
        let body = match session.call(|client, token| client.get_json(&url, Some(token))) {
            Ok(b) => b,
            Err(e) => {
                if deadline_expired(deadline) {
                    return Err(DrainError::TimedOut);
                }
                return Err(DrainError::Failed(format_session_error(e).0));
            }
        };
        let items = body
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for raw in &items {
            let Some(notice) = Notice::from_json(raw) else {
                continue;
            };
            if tracker.is_seen(&notice.id) {
                tracker.advance_cursor_if_unblocked(&notice.id);
                continue;
            }
            if tracker.is_in_flight(&notice.id) {
                continue;
            }
            if !matches_filter(&notice, opts) {
                tracker.record_done(&notice.id);
                continue;
            }
            if deadline_expired(deadline) {
                return Err(DrainError::TimedOut);
            }
            let targets = tracker.targets_for(&notice.id, TargetMask::from_opts(opts));
            if let Some(p) = pool {
                match p.try_submit(notice.clone(), targets) {
                    Ok(()) => {
                        tracker.mark_in_flight(&notice.id);
                        dispatched += 1;
                    }
                    Err(e) => {
                        io.err(&format!("loop listen: {e}\n"));
                        tracker.record_failed(&notice.id, targets);
                    }
                }
            } else {
                let (remaining, err) = dispatch_notice_sync(&notice, targets, opts, deadline, io);
                if deadline_expired(deadline) {
                    if !remaining.is_empty() {
                        tracker.record_failed(&notice.id, remaining);
                    }
                    return Err(DrainError::TimedOut);
                }
                if let Some(e) = err {
                    io.err(&format!("loop listen: {e}\n"));
                    sync_failures += 1;
                }
                if remaining.is_empty() {
                    dispatched += 1;
                }
                tracker.record_outcome(&notice.id, remaining);
            }
            if opts.wait_one && dispatched > 0 {
                if deadline_expired(deadline) {
                    return Err(DrainError::TimedOut);
                }
                return Ok(dispatched);
            }
        }
        match body.get("next").and_then(Value::as_str) {
            Some(next) if !next.is_empty() && page_after.as_deref() != Some(next) => {
                tracker.advance_cursor_if_unblocked(next);
                page_after = Some(next.to_string());
                if pages >= max_pages {
                    truncated = true;
                    break;
                }
            }
            _ => break,
        }
    }

    if deadline_expired(deadline) {
        return Err(DrainError::TimedOut);
    }
    if truncated {
        tracker.pending_retry = true;
        return Err(DrainError::Failed(format!(
            "Delivery backlog exceeded {max_pages} pages; run again to continue."
        )));
    }
    if sync_failures > 0 {
        return Err(DrainError::Failed(format!(
            "{sync_failures} delivery wake(s) failed."
        )));
    }
    Ok(dispatched)
}

fn dispatch_notice_sync(
    notice: &Notice,
    targets: TargetMask,
    opts: &Options,
    deadline: Option<Instant>,
    io: &mut Io,
) -> (TargetMask, Option<String>) {
    if deadline_expired(deadline) {
        return (targets, Some("timed out".into()));
    }
    let payload = notice.to_json();
    let line = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".into());
    if opts.wake.is_none() && opts.exec.is_none() && opts.codex_wake.is_none() {
        io.out(&format!("{line}\n"));
        return (TargetMask::default(), None);
    }
    dispatch_background(
        notice,
        targets,
        opts.wake.as_ref(),
        opts.exec.as_deref(),
        opts.codex_wake.as_ref(),
        deadline,
    )
}

fn dispatch_background(
    notice: &Notice,
    targets: TargetMask,
    wake: Option<&Url>,
    exec: Option<&str>,
    codex_wake: Option<&CodexWake>,
    deadline: Option<Instant>,
) -> (TargetMask, Option<String>) {
    let payload = notice.to_json();
    let line = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".into());
    let mut remaining = TargetMask::default();
    let mut errs = Vec::new();
    if targets.wake {
        if let Some(url) = wake {
            if let Err(e) = post_wake(url, &line, deadline) {
                remaining.wake = true;
                errs.push(format!("wake POST to {url} failed: {e}"));
            }
        }
    }
    if targets.exec {
        if let Some(cmd) = exec {
            if let Err(e) = run_exec(cmd, notice, &line, deadline) {
                remaining.exec = true;
                errs.push(format!("--exec failed: {e}"));
            }
        }
    }
    if targets.codex {
        if let Some(codex) = codex_wake {
            if let Err(e) = run_codex_wake(codex, notice, deadline) {
                remaining.codex = true;
                errs.push(format!("--wake-codex failed: {e}"));
            }
        }
    }
    let err = if errs.is_empty() {
        None
    } else {
        Some(errs.join("; "))
    };
    (remaining, err)
}

fn post_wake(url: &Url, body: &str, deadline: Option<Instant>) -> Result<(), String> {
    let backoffs = [Duration::from_millis(250), Duration::from_secs(1)];
    for attempt in 0..=backoffs.len() {
        let Ok(budget) = remaining_budget(deadline, Duration::from_secs(10)) else {
            return Err("timed out".into());
        };
        let agent = impeccable_context::http::agent_builder(url.as_str())
            .timeout(budget)
            .build();
        let res = agent
            .post(url.as_str())
            .set("Content-Type", "application/json")
            .send_string(body);
        match res {
            Ok(_) => return Ok(()),
            Err(ureq::Error::Status(code, _)) if code < 500 && code != 429 => {
                return Err(format!("HTTP {code}"));
            }
            Err(e) if attempt < backoffs.len() => {
                let _ = e;
                let Ok(sleep_for) = remaining_budget(deadline, backoffs[attempt]) else {
                    return Err("timed out".into());
                };
                std::thread::sleep(sleep_for);
            }
            Err(e) => {
                if deadline_expired(deadline) {
                    return Err("timed out".into());
                }
                return Err(e.to_string());
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
mod exec_reaper {
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::sync::Once;

    const MAX_PGIDS: usize = 16;
    const SIGNALS: [libc::c_int; 4] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGQUIT];

    static ARM: Once = Once::new();
    static ACTIVE_PGIDS: [AtomicI32; MAX_PGIDS] = [const { AtomicI32::new(0) }; MAX_PGIDS];

    pub(super) struct Guard {
        slot: Option<usize>,
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            if let Some(idx) = self.slot {
                ACTIVE_PGIDS[idx].store(0, Ordering::SeqCst);
            }
        }
    }

    fn is_default(sig: libc::c_int) -> bool {
        // SAFETY: query-only sigaction call with a zeroed out-parameter.
        unsafe {
            let mut old: libc::sigaction = std::mem::zeroed();
            libc::sigaction(sig, std::ptr::null(), &mut old) == 0 && old.sa_sigaction == libc::SIG_DFL
        }
    }

    fn kill_group(pgid: i32) {
        if pgid > 0 {
            // SAFETY: kill(2) is async-signal-safe; negative pgid signals the whole group.
            unsafe {
                libc::kill(-pgid, libc::SIGKILL);
            }
        }
    }

    extern "C" fn on_signal(sig: libc::c_int) {
        // SAFETY: only async-signal-safe calls (atomic loads, kill(2), signal(2), raise(2)).
        for slot in &ACTIVE_PGIDS {
            kill_group(slot.load(Ordering::SeqCst));
        }
        unsafe {
            libc::signal(sig, libc::SIG_DFL);
            libc::raise(sig);
        }
    }

    pub(super) fn arm() {
        ARM.call_once(|| {
            // Only claim signals still at SIG_DFL so inherited SIG_IGN (e.g. background job
            // SIGINT or nohup SIGHUP) and caller-installed handlers stay untouched.
            for sig in SIGNALS {
                if is_default(sig) {
                    unsafe {
                        libc::signal(sig, on_signal as *const () as libc::sighandler_t);
                    }
                }
            }
        });
    }

    pub(super) fn register(pid: u32) -> Guard {
        arm();
        let pgid = pid as i32;
        if pgid <= 0 {
            return Guard { slot: None };
        }
        for (idx, slot) in ACTIVE_PGIDS.iter().enumerate() {
            if slot
                .compare_exchange(0, pgid, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                return Guard { slot: Some(idx) };
            }
        }
        Guard { slot: None }
    }
}

fn kill_exec_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    unsafe {
        // The shell leads its own process group (`process_group(0)`), so killing `-pid`
        // stops pipelines and grandchild processes along with the shell and closes any
        // inherited stdout/stderr handles.
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    #[cfg(windows)]
    {
        let exe = std::env::var_os("SystemRoot")
            .map(|r| std::path::PathBuf::from(r).join("System32/taskkill.exe"))
            .unwrap_or_else(|| std::path::PathBuf::from("taskkill.exe"));
        let mut cmd = Command::new(exe);
        cmd.args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        impeccable_common::proc::hide_window(&mut cmd);
        if let Ok(mut killer) = cmd.spawn() {
            let end = Instant::now() + Duration::from_secs(2);
            while matches!(killer.try_wait(), Ok(None)) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = killer.kill();
            let _ = killer.wait();
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn run_exec(
    cmd: &str,
    notice: &Notice,
    json_line: &str,
    deadline: Option<Instant>,
) -> Result<(), String> {
    if deadline_expired(deadline) {
        return Err("timed out".into());
    }
    #[cfg(windows)]
    let mut command = {
        let mut c = Command::new("cmd");
        c.args(["/C", cmd]);
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", cmd]);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut c, 0);
        c
    };
    let mut child = command
        .stdin(Stdio::piped())
        .env("IMPECCABLE_DELIVERY_ID", &notice.id)
        .env("IMPECCABLE_CARD_ID", &notice.item_id)
        .env("IMPECCABLE_WORKSPACE", &notice.workspace)
        .env("IMPECCABLE_STATE", &notice.state)
        .env("IMPECCABLE_QUESTION_KEY", notice.question_key.as_deref().unwrap_or(""))
        .env("IMPECCABLE_SESSION", notice.session.as_deref().unwrap_or(""))
        .spawn()
        .map_err(|e| e.to_string())?;
    #[cfg(unix)]
    let _reap_guard = exec_reaper::register(child.id());
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(json_line.as_bytes());
        let _ = stdin.write_all(b"\n");
    }
    let status = if let Some(d) = deadline {
        loop {
            match child.try_wait().map_err(|e| e.to_string())? {
                Some(s) => break s,
                None => {
                    let Some(rem) = d.checked_duration_since(Instant::now()) else {
                        kill_exec_tree(&mut child);
                        return Err("timed out".into());
                    };
                    std::thread::sleep(rem.min(Duration::from_millis(25)));
                }
            }
        }
    } else {
        child.wait().map_err(|e| e.to_string())?
    };
    if status.success() {
        Ok(())
    } else {
        Err(format!("exit status {status}"))
    }
}

fn run_codex_wake(
    codex: &CodexWake,
    notice: &Notice,
    deadline: Option<Instant>,
) -> Result<(), String> {
    if deadline_expired(deadline) {
        return Err("timed out".into());
    }
    let cap_deadline = Instant::now() + CODEX_WAKE_TIMEOUT;
    let child_deadline = deadline.map_or(cap_deadline, |d| d.min(cap_deadline));
    let mut command = Command::new(&codex.bin);
    command
        .args([
            "queue",
            "--thread",
            &codex.thread,
            "--message",
            CODEX_WAKE_MESSAGE,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .env("IMPECCABLE_DELIVERY_ID", &notice.id)
        .env("IMPECCABLE_CARD_ID", &notice.item_id)
        .env("IMPECCABLE_WORKSPACE", &notice.workspace)
        .env("IMPECCABLE_STATE", &notice.state)
        .env(
            "IMPECCABLE_QUESTION_KEY",
            notice.question_key.as_deref().unwrap_or(""),
        )
        .env("IMPECCABLE_SESSION", notice.session.as_deref().unwrap_or(""));
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    impeccable_common::proc::hide_window(&mut command);

    let mut child = command.spawn().map_err(|e| e.to_string())?;
    #[cfg(unix)]
    let _reap_guard = exec_reaper::register(child.id());
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(s) => break s,
            None => {
                let Some(rem) = child_deadline.checked_duration_since(Instant::now()) else {
                    kill_exec_tree(&mut child);
                    if deadline_expired(deadline) {
                        return Err("timed out".into());
                    }
                    return Err("codex queue timed out".into());
                };
                std::thread::sleep(rem.min(Duration::from_millis(25)));
            }
        }
    };
    if status.success() {
        Ok(())
    } else {
        Err(format!("exit status {status}"))
    }
}

fn fresh_bearer(account: &Account, deadline: Option<Instant>) -> Result<Option<String>, (String, bool)> {
    let Ok(budget) = remaining_budget(deadline, Duration::from_secs(15)) else {
        return Ok(None);
    };
    let mut session = Session::load_quietly(account).map_err(format_session_error)?;
    session.client = impeccable_account::http::Client::with_deadline(account, budget);
    let mut captured = String::new();
    match session.call(|_client, token| {
        captured = token.to_string();
        Ok(())
    }) {
        Ok(()) => Ok(Some(captured)),
        Err(e) => {
            if deadline_expired(deadline) {
                return Ok(None);
            }
            Err(format_session_error(e))
        }
    }
}

fn random_uuid_v4() -> String {
    let mut b = random_bytes::<16>();
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    // impeccable_account::oauth::random_b64 uses OS randomness; decode enough bytes for N.
    let raw = impeccable_account::oauth::random_b64(N + 4);
    let mut h = sha2::Sha256::new();
    use sha2::Digest;
    h.update(raw.as_bytes());
    let digest = h.finalize();
    out.copy_from_slice(&digest[..N]);
    out
}

/// Pauses between connects: exponential from [`BACKOFF_START`] to [`BACKOFF_CAP`], each one
/// drawn from the upper half of its step so listeners refused together do not retry together,
/// and never shorter than a refusal's `Retry-After`.
#[derive(Debug)]
struct Backoff {
    step: Duration,
}

impl Backoff {
    fn new() -> Self {
        Self { step: BACKOFF_START }
    }

    fn reset(&mut self) {
        self.step = BACKOFF_START;
    }

    /// The next pause, with `roll` the jitter (any u64; tests pass fixed ones).
    fn pause(&mut self, retry_after: Option<Duration>, roll: u64) -> Duration {
        let step = self.step;
        self.step = (self.step * 2).min(BACKOFF_CAP);
        let frac = (roll % 1_000_000) as f64 / 1_000_000.0;
        let jittered = step / 2 + (step / 2).mul_f64(frac);
        match retry_after {
            Some(asked) => {
                let asked = asked.min(RETRY_AFTER_CAP);
                // Up to a fifth past what was asked, so refused listeners spread out.
                (asked + asked.mul_f64(0.2 * frac)).max(jittered)
            }
            None => jittered,
        }
    }
}

fn jitter_roll() -> u64 {
    u64::from_le_bytes(random_bytes::<8>())
}

/// Seconds from a `Retry-After` header (the delay form; a date is ignored).
fn parse_retry_after(header_text: &str) -> Option<Duration> {
    header_text.split("\r\n").skip(1).find_map(|line| {
        let (k, v) = line.split_once(':')?;
        if !k.trim().eq_ignore_ascii_case("retry-after") {
            return None;
        }
        v.trim().parse::<u64>().ok().map(Duration::from_secs)
    })
}

/// Holds this machine's one listener for a sign-in: `listen.lock` in the account's folder,
/// locked for as long as the process runs. A second `loop listen` for the same sign-in finds it
/// held and stops before it asks the service for anything, since every connect spends from a
/// budget the person's Loop app shares.
/// `None` when the folder is missing: nobody is signed in, and the listener says so itself.
fn claim_listener(account: &Account) -> Result<Option<std::fs::File>, String> {
    let dir = account.dir();
    if !dir.is_dir() {
        return Ok(None);
    }
    let path = dir.join("listen.lock");
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&path).map_err(|e| format!("loop listen: cannot open {}: {e}", path.display()))?;
    // The process id goes beside the lock: Windows keeps a locked file's bytes from other handles.
    let pid_path = dir.join("listen.pid");
    match file.try_lock() {
        Ok(()) => {
            let _ = std::fs::write(&pid_path, std::process::id().to_string());
            Ok(Some(file))
        }
        Err(std::fs::TryLockError::WouldBlock) => {
            let pid = std::fs::read_to_string(&pid_path).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()));
            let who = pid.map(|p| format!(" (process {p})")).unwrap_or_default();
            Err(format!(
                "Another `impeccable loop listen`{who} is already listening for this sign-in on this machine. One listener wakes every session; stop it before starting another."
            ))
        }
        Err(std::fs::TryLockError::Error(e)) => Err(format!("loop listen: cannot lock {}: {e}", path.display())),
    }
}

fn listen_loop(
    account: &Account,
    opts: &Options,
    io: &mut Io,
    max_sessions: Option<usize>,
    retry_interval: Duration,
) -> Result<ListenOutcome, String> {
    let listener = random_uuid_v4();
    let ws_url = events_url(&account.issuer, &listener, opts.workspace.as_deref());
    let mut tracker = DeliveryTracker::default();
    let deadline = opts.timeout.map(|d| Instant::now() + d);
    // `--wait-one` dispatches synchronously so it exits immediately once the single matching wake succeeds.
    let pool = if !opts.wait_one
        && (opts.wake.is_some() || opts.exec.is_some() || opts.codex_wake.is_some())
    {
        Some(DispatchPool::new(
            opts.wake.clone(),
            opts.exec.clone(),
            opts.codex_wake.clone(),
            deadline,
        ))
    } else {
        None
    };
    let mut backoff = Backoff::new();
    let mut sessions = 0usize;
    let mut seeded = opts.replay;

    loop {
        if let Some(ref p) = pool {
            p.poll_results(&mut tracker, io);
        }
        if deadline_expired(deadline) {
            return Ok(ListenOutcome::TimedOut);
        }
        if let Some(limit) = max_sessions {
            if sessions >= limit {
                if let Some(ref p) = pool {
                    if let Ok(budget) = remaining_budget(deadline, Duration::from_secs(15)) {
                        p.drain_in_flight(&mut tracker, io, budget);
                    }
                }
                if deadline_expired(deadline) {
                    return Ok(ListenOutcome::TimedOut);
                }
                return Ok(ListenOutcome::Done);
            }
        }
        sessions += 1;

        let token = match fresh_bearer(account, deadline) {
            Ok(Some(t)) => t,
            Ok(None) => return Ok(ListenOutcome::TimedOut),
            Err((msg, fatal)) => {
                if fatal {
                    return Err(msg);
                }
                io.err(&format!("{msg}\n"));
                let Ok(wait) = remaining_budget(deadline, backoff.pause(None, jitter_roll())) else {
                    return Ok(ListenOutcome::TimedOut);
                };
                std::thread::sleep(wait);
                continue;
            }
        };

        let started = Instant::now();
        let mut retry_after = None;
        match WsClient::connect(&ws_url, &token, deadline) {
            Ok(mut ws) => {
                if !seeded {
                    match seed_cursor(account, opts, &mut tracker, MAX_DRAIN_PAGES, deadline) {
                        Ok((_, matched_pending)) => {
                            seeded = true;
                            if let Some(notice) = matched_pending {
                                if deadline_expired(deadline) {
                                    tracker.slots.remove(&notice.id);
                                    return Ok(ListenOutcome::TimedOut);
                                }
                                let targets = tracker.targets_for(&notice.id, TargetMask::from_opts(opts));
                                if let Some(ref p) = pool {
                                    match p.try_submit(notice.clone(), targets) {
                                        Ok(()) => tracker.mark_in_flight(&notice.id),
                                        Err(e) => {
                                            io.err(&format!("loop listen: {e}\n"));
                                            tracker.record_failed(&notice.id, targets);
                                        }
                                    }
                                } else {
                                    let (remaining, err) =
                                        dispatch_notice_sync(&notice, targets, opts, deadline, io);
                                    if deadline_expired(deadline) {
                                        if !remaining.is_empty() {
                                            tracker.record_failed(&notice.id, remaining);
                                        }
                                        return Ok(ListenOutcome::TimedOut);
                                    }
                                    if let Some(e) = err {
                                        io.err(&format!("loop listen: {e}\n"));
                                    }
                                    let done = remaining.is_empty();
                                    tracker.record_outcome(&notice.id, remaining);
                                    if opts.wait_one && done {
                                        return Ok(ListenOutcome::Done);
                                    }
                                }
                            }
                        }
                        Err(DrainError::TimedOut) => return Ok(ListenOutcome::TimedOut),
                        Err(DrainError::Failed(e)) => {
                            io.err(&format!("loop listen: {e}\n"));
                            // Retry seeding on reconnect instead of falling through and replaying history.
                            if let Some(limit) = max_sessions {
                                if sessions >= limit {
                                    return Err(e);
                                }
                            }
                            let Ok(wait) = remaining_budget(deadline, backoff.pause(None, jitter_roll())) else {
                                return Ok(ListenOutcome::TimedOut);
                            };
                            std::thread::sleep(wait);
                            continue;
                        }
                    }
                } else {
                    match drain_deliveries(
                        account,
                        opts,
                        &mut tracker,
                        pool.as_ref(),
                        MAX_DRAIN_PAGES,
                        deadline,
                        io,
                    ) {
                        Ok(n) if opts.wait_one && n > 0 => return Ok(ListenOutcome::Done),
                        Ok(_) => {}
                        Err(DrainError::TimedOut) => return Ok(ListenOutcome::TimedOut),
                        Err(DrainError::Failed(e)) => io.err(&format!("loop listen: {e}\n")),
                    }
                }
                let mut last_ping = Instant::now();
                let mut last_pong = Instant::now();
                let mut last_retry = Instant::now();
                let _ = ws.send_text("ping");
                loop {
                    if let Some(ref p) = pool {
                        p.poll_results(&mut tracker, io);
                    }
                    let poll_cap = if tracker.has_in_flight() || tracker.needs_retry() {
                        Duration::from_millis(50)
                    } else {
                        Duration::from_millis(500)
                    };
                    let Ok(poll_wait) = remaining_budget(deadline, poll_cap) else {
                        return Ok(ListenOutcome::TimedOut);
                    };
                    match ws.read_frame(poll_wait) {
                        Ok(Some(WsFrame::Text(text))) => {
                            if text == "pong" {
                                last_pong = Instant::now();
                            } else if let Ok(v) = serde_json::from_str::<Value>(&text) {
                                if v.get("refresh").and_then(Value::as_str) == Some("deliveries") {
                                    if let Some(ref p) = pool {
                                        p.poll_results(&mut tracker, io);
                                    }
                                    match drain_deliveries(
                                        account,
                                        opts,
                                        &mut tracker,
                                        pool.as_ref(),
                                        MAX_DRAIN_PAGES,
                                        deadline,
                                        io,
                                    ) {
                                        Ok(n) if opts.wait_one && n > 0 => {
                                            return Ok(ListenOutcome::Done);
                                        }
                                        Ok(_) => {}
                                        Err(DrainError::TimedOut) => {
                                            return Ok(ListenOutcome::TimedOut);
                                        }
                                        Err(DrainError::Failed(e)) => {
                                            io.err(&format!("loop listen: {e}\n"));
                                        }
                                    }
                                    last_retry = Instant::now();
                                }
                            }
                        }
                        Ok(Some(WsFrame::Ping(payload))) => {
                            let _ = ws.send_pong(&payload);
                        }
                        Ok(Some(WsFrame::Pong)) => {
                            last_pong = Instant::now();
                        }
                        Ok(Some(WsFrame::Close(code))) => {
                            if code == Some(1000) && max_sessions.is_some() {
                                if let Some(ref p) = pool {
                                    if let Ok(budget) =
                                        remaining_budget(deadline, Duration::from_secs(15))
                                    {
                                        p.drain_in_flight(&mut tracker, io, budget);
                                    }
                                }
                                if deadline_expired(deadline) {
                                    return Ok(ListenOutcome::TimedOut);
                                }
                                return Ok(ListenOutcome::Done);
                            }
                            break;
                        }
                        Ok(None) => {}
                        Err(_) => break,
                    }
                    if let Some(ref p) = pool {
                        p.poll_results(&mut tracker, io);
                    }
                    if deadline_expired(deadline) {
                        return Ok(ListenOutcome::TimedOut);
                    }
                    if tracker.needs_retry() && last_retry.elapsed() >= retry_interval {
                        match drain_deliveries(
                            account,
                            opts,
                            &mut tracker,
                            pool.as_ref(),
                            MAX_DRAIN_PAGES,
                            deadline,
                            io,
                        ) {
                            Ok(n) if opts.wait_one && n > 0 => return Ok(ListenOutcome::Done),
                            Ok(_) => {}
                            Err(DrainError::TimedOut) => return Ok(ListenOutcome::TimedOut),
                            Err(DrainError::Failed(e)) => io.err(&format!("loop listen: {e}\n")),
                        }
                        last_retry = Instant::now();
                    }
                    if last_pong.elapsed() >= PONG_TIMEOUT {
                        break;
                    }
                    if last_ping.elapsed() >= PING_INTERVAL {
                        if ws.send_text("ping").is_err() {
                            break;
                        }
                        last_ping = Instant::now();
                    }
                }
                if started.elapsed() >= Duration::from_secs(15) {
                    backoff.reset();
                }
            }
            Err(WsConnectError::TimedOut) => {
                return Ok(ListenOutcome::TimedOut);
            }
            Err(WsConnectError::HttpStatus(401)) => {
                // Force a fresh token refresh on the next iteration via a lightweight authenticated call.
                let Ok(budget) = remaining_budget(deadline, Duration::from_secs(15)) else {
                    return Ok(ListenOutcome::TimedOut);
                };
                let mut session = Session::load_quietly(account).map_err(|e| format_session_error(e).0)?;
                session.client = impeccable_account::http::Client::with_deadline(account, budget);
                let url = deliveries_url(&account.issuer, opts.workspace.as_deref(), tracker.cursor.as_deref());
                if let Err(e) = session.call(|client, tok| client.get_json(&url, Some(tok))) {
                    if deadline_expired(deadline) {
                        return Ok(ListenOutcome::TimedOut);
                    }
                    let (msg, fatal) = format_session_error(e);
                    if fatal {
                        return Err(msg);
                    }
                }
            }
            Err(WsConnectError::RateLimited(asked)) => {
                if deadline_expired(deadline) {
                    return Ok(ListenOutcome::TimedOut);
                }
                // Refused before anything was read: the person's connect budget is spent.
                retry_after = Some(asked.unwrap_or(Duration::from_secs(30)));
            }
            Err(WsConnectError::HttpStatus(403)) => {
                return Err("This account does not have access to Loop deliveries.".into());
            }
            Err(WsConnectError::HttpStatus(404)) => {
                return Err("Loop delivery listener is not enabled on this server.".into());
            }
            Err(e) => {
                if deadline_expired(deadline) {
                    return Ok(ListenOutcome::TimedOut);
                }
                io.err(&format!("loop listen: reconnecting after {e}\n"));
            }
        }
        if let Some(limit) = max_sessions {
            if sessions >= limit {
                if let Some(ref p) = pool {
                    if let Ok(budget) = remaining_budget(deadline, Duration::from_secs(15)) {
                        p.drain_in_flight(&mut tracker, io, budget);
                    }
                }
                if deadline_expired(deadline) {
                    return Ok(ListenOutcome::TimedOut);
                }
                return Ok(ListenOutcome::Done);
            }
        }
        let pause = backoff.pause(retry_after, jitter_roll());
        if retry_after.is_some() {
            io.err(&format!(
                "loop listen: the service asked this sign-in to slow down; connecting again in {}s\n",
                pause.as_secs().max(1)
            ));
        }
        let Ok(wait) = remaining_budget(deadline, pause) else {
            return Ok(ListenOutcome::TimedOut);
        };
        std::thread::sleep(wait);
    }
}

// --- Minimal RFC 6455 WebSocket client over TcpStream / shared rustls + proxy ---

#[derive(Debug)]
enum WsConnectError {
    InvalidUrl(String),
    Io(String),
    Tls(String),
    HttpStatus(u16),
    /// A 429, with its `Retry-After` when it gave one in seconds.
    RateLimited(Option<Duration>),
    BadHandshake(String),
    TimedOut,
}

impl std::fmt::Display for WsConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidUrl(e) => write!(f, "invalid URL: {e}"),
            Self::Io(e) => write!(f, "network error: {e}"),
            Self::Tls(e) => write!(f, "TLS error: {e}"),
            Self::HttpStatus(code) => write!(f, "HTTP {code}"),
            Self::RateLimited(_) => write!(f, "HTTP 429"),
            Self::BadHandshake(e) => write!(f, "WebSocket handshake failed: {e}"),
            Self::TimedOut => write!(f, "timed out"),
        }
    }
}

enum WsStream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl WsStream {
    fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        match self {
            WsStream::Plain(s) => s.set_read_timeout(dur),
            WsStream::Tls(s) => s.sock.set_read_timeout(dur),
        }
    }

    fn set_write_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        match self {
            WsStream::Plain(s) => s.set_write_timeout(dur),
            WsStream::Tls(s) => s.sock.set_write_timeout(dur),
        }
    }
}

impl Read for WsStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            WsStream::Plain(s) => s.read(buf),
            WsStream::Tls(s) => s.read(buf),
        }
    }
}

impl Write for WsStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            WsStream::Plain(s) => s.write(buf),
            WsStream::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            WsStream::Plain(s) => s.flush(),
            WsStream::Tls(s) => s.flush(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum WsFrame {
    Text(String),
    Ping(Vec<u8>),
    Pong,
    Close(Option<u16>),
}

struct WsClient {
    stream: WsStream,
    buf: Vec<u8>,
    frag_text: Option<Vec<u8>>,
    frag_ignore: bool,
}

fn unbracket(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host)
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn connect_tcp_with_deadline(
    host: &str,
    port: u16,
    deadline: Option<Instant>,
    err_prefix: &str,
) -> Result<TcpStream, WsConnectError> {
    let addrs: Vec<_> = (unbracket(host), port)
        .to_socket_addrs()
        .map_err(|e| WsConnectError::Io(format!("{err_prefix}{e}")))?
        .collect();
    if addrs.is_empty() {
        return Err(WsConnectError::Io(format!("{err_prefix}no addresses resolved")));
    }
    let mut last_err: Option<io::Error> = None;
    for addr in addrs {
        let Ok(budget) = remaining_budget(deadline, Duration::from_secs(15)) else {
            return Err(WsConnectError::TimedOut);
        };
        match TcpStream::connect_timeout(&addr, budget) {
            Ok(tcp) => {
                let io_budget = remaining_budget(deadline, Duration::from_secs(15))
                    .map_err(|()| WsConnectError::TimedOut)?;
                let _ = tcp.set_read_timeout(Some(io_budget));
                let _ = tcp.set_write_timeout(Some(io_budget));
                return Ok(tcp);
            }
            Err(e) => {
                if deadline_expired(deadline) {
                    return Err(WsConnectError::TimedOut);
                }
                last_err = Some(e);
            }
        }
    }
    Err(WsConnectError::Io(format!(
        "{err_prefix}{}",
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "connect failed".into())
    )))
}

fn connect_tcp(
    host: &str,
    port: u16,
    raw_url: &str,
    deadline: Option<Instant>,
) -> Result<TcpStream, WsConnectError> {
    let Some(proxy_raw) = impeccable_context::http::proxy_url_for(raw_url) else {
        return connect_tcp_with_deadline(host, port, deadline, "");
    };
    let normalized = if proxy_raw.contains("://") {
        proxy_raw
    } else {
        format!("http://{proxy_raw}")
    };
    let proxy = Url::parse(&normalized)
        .map_err(|e| WsConnectError::BadHandshake(format!("invalid proxy URL: {e}")))?;
    let proxy_host = proxy
        .host_str()
        .ok_or_else(|| WsConnectError::BadHandshake("proxy URL missing host".into()))?;
    let scheme = proxy.scheme();
    let default_port = match scheme {
        "http" => 8080,
        "socks5" | "socks5h" => 1080,
        other => {
            return Err(WsConnectError::BadHandshake(format!(
                "unsupported proxy scheme: {other}"
            )));
        }
    };
    let proxy_port = proxy.port().unwrap_or(default_port);
    let mut tcp = connect_tcp_with_deadline(proxy_host, proxy_port, deadline, "proxy connect failed: ")?;

    match scheme {
        "http" => {
            let target = format!("{host}:{port}");
            let mut req = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n");
            if !proxy.username().is_empty() || proxy.password().is_some() {
                let user = percent_decode(proxy.username());
                let pass = proxy.password().map(percent_decode).unwrap_or_default();
                let auth = B64.encode(format!("{user}:{pass}"));
                req.push_str(&format!("Proxy-Authorization: Basic {auth}\r\n"));
            }
            req.push_str("\r\n");
            tcp.write_all(req.as_bytes())
                .and_then(|()| tcp.flush())
                .map_err(|e| WsConnectError::Io(e.to_string()))?;

            let mut resp = Vec::with_capacity(256);
            let mut byte = [0u8; 1];
            loop {
                if resp.len() > 8_192 {
                    return Err(WsConnectError::BadHandshake(
                        "proxy CONNECT response too large".into(),
                    ));
                }
                let n = tcp.read(&mut byte).map_err(|e| WsConnectError::Io(e.to_string()))?;
                if n == 0 {
                    return Err(WsConnectError::BadHandshake("proxy closed during CONNECT".into()));
                }
                resp.push(byte[0]);
                if resp.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&resp);
            let status_line = text.lines().next().unwrap_or("");
            let code = status_line
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0);
            if !(200..300).contains(&code) {
                return Err(WsConnectError::BadHandshake(format!(
                    "proxy CONNECT rejected: {status_line}"
                )));
            }
            Ok(tcp)
        }
        "socks5" | "socks5h" => {
            let has_auth = !proxy.username().is_empty() || proxy.password().is_some();
            if has_auth {
                tcp.write_all(&[0x05, 0x02, 0x00, 0x02])
            } else {
                tcp.write_all(&[0x05, 0x01, 0x00])
            }
            .map_err(|e| WsConnectError::Io(e.to_string()))?;
            let mut method = [0u8; 2];
            tcp.read_exact(&mut method)
                .map_err(|e| WsConnectError::Io(e.to_string()))?;
            if method[0] != 0x05 {
                return Err(WsConnectError::BadHandshake("invalid SOCKS5 greeting".into()));
            }
            match method[1] {
                0x00 => {}
                0x02 if has_auth => {
                    let user = percent_decode(proxy.username());
                    let pass = proxy.password().map(percent_decode).unwrap_or_default();
                    let ub = user.as_bytes();
                    let pb = pass.as_bytes();
                    if ub.len() > 255 || pb.len() > 255 {
                        return Err(WsConnectError::BadHandshake(
                            "SOCKS5 credentials too long".into(),
                        ));
                    }
                    let mut auth = Vec::with_capacity(3 + ub.len() + pb.len());
                    auth.push(0x01);
                    auth.push(ub.len() as u8);
                    auth.extend_from_slice(ub);
                    auth.push(pb.len() as u8);
                    auth.extend_from_slice(pb);
                    tcp.write_all(&auth)
                        .map_err(|e| WsConnectError::Io(e.to_string()))?;
                    let mut auth_resp = [0u8; 2];
                    tcp.read_exact(&mut auth_resp)
                        .map_err(|e| WsConnectError::Io(e.to_string()))?;
                    if auth_resp[1] != 0x00 {
                        return Err(WsConnectError::BadHandshake("SOCKS5 auth failed".into()));
                    }
                }
                _ => {
                    return Err(WsConnectError::BadHandshake(
                        "SOCKS5 proxy rejected auth method".into(),
                    ));
                }
            }
            let target_host = unbracket(host);
            let mut req = Vec::with_capacity(7 + target_host.len());
            req.extend_from_slice(&[0x05, 0x01, 0x00]);
            if let Ok(ip) = target_host.parse::<std::net::IpAddr>() {
                match ip {
                    std::net::IpAddr::V4(v4) => {
                        req.push(0x01);
                        req.extend_from_slice(&v4.octets());
                    }
                    std::net::IpAddr::V6(v6) => {
                        req.push(0x04);
                        req.extend_from_slice(&v6.octets());
                    }
                }
            } else {
                let hb = target_host.as_bytes();
                if hb.len() > 255 {
                    return Err(WsConnectError::InvalidUrl("target host too long".into()));
                }
                req.push(0x03);
                req.push(hb.len() as u8);
                req.extend_from_slice(hb);
            }
            req.extend_from_slice(&port.to_be_bytes());
            tcp.write_all(&req)
                .map_err(|e| WsConnectError::Io(e.to_string()))?;
            let mut reply = [0u8; 4];
            tcp.read_exact(&mut reply)
                .map_err(|e| WsConnectError::Io(e.to_string()))?;
            if reply[0] != 0x05 || reply[1] != 0x00 {
                return Err(WsConnectError::BadHandshake(format!(
                    "SOCKS5 connect failed (code {})",
                    reply[1]
                )));
            }
            let tail_len = match reply[3] {
                0x01 => 6,
                0x04 => 18,
                0x03 => {
                    let mut len = [0u8; 1];
                    tcp.read_exact(&mut len)
                        .map_err(|e| WsConnectError::Io(e.to_string()))?;
                    len[0] as usize + 2
                }
                _ => return Err(WsConnectError::BadHandshake("invalid SOCKS5 address type".into())),
            };
            let mut discard = vec![0u8; tail_len];
            tcp.read_exact(&mut discard)
                .map_err(|e| WsConnectError::Io(e.to_string()))?;
            Ok(tcp)
        }
        _ => unreachable!(),
    }
}

impl WsClient {
    fn connect(
        raw_url: &str,
        bearer: &str,
        deadline: Option<Instant>,
    ) -> Result<Self, WsConnectError> {
        let parsed = Url::parse(raw_url).map_err(|e| WsConnectError::InvalidUrl(e.to_string()))?;
        let tls = match parsed.scheme() {
            "wss" => true,
            "ws" => false,
            other => return Err(WsConnectError::InvalidUrl(format!("unsupported scheme {other}"))),
        };
        let host = parsed
            .host_str()
            .ok_or_else(|| WsConnectError::InvalidUrl("missing host".into()))?;
        let port = parsed.port_or_known_default().unwrap_or(if tls { 443 } else { 80 });
        let tcp = connect_tcp(host, port, raw_url, deadline)?;

        let mut stream = if tls {
            let server_name = rustls::pki_types::ServerName::try_from(unbracket(host).to_string())
                .map_err(|e| WsConnectError::Tls(e.to_string()))?;
            let conn = rustls::ClientConnection::new(impeccable_context::http::tls_config(), server_name)
                .map_err(|e| WsConnectError::Tls(e.to_string()))?;
            WsStream::Tls(Box::new(rustls::StreamOwned::new(conn, tcp)))
        } else {
            WsStream::Plain(tcp)
        };

        let key_bytes = random_bytes::<16>();
        let key = B64.encode(key_bytes);
        let mut path = parsed.path().to_string();
        if path.is_empty() {
            path.push('/');
        }
        if let Some(q) = parsed.query() {
            path.push('?');
            path.push_str(q);
        }
        let host_header = match parsed.port() {
            Some(p) => format!("{host}:{p}"),
            None => host.to_string(),
        };
        let req = format!(
            "GET {path} HTTP/1.1\r\n\
             Host: {host_header}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {key}\r\n\
             Sec-WebSocket-Version: 13\r\n\
             Authorization: Bearer {bearer}\r\n\r\n"
        );
        let write_budget =
            remaining_budget(deadline, Duration::from_secs(15)).map_err(|()| WsConnectError::TimedOut)?;
        let _ = stream.set_write_timeout(Some(write_budget));
        let _ = stream.set_read_timeout(Some(write_budget));
        stream
            .write_all(req.as_bytes())
            .and_then(|()| stream.flush())
            .map_err(|e| {
                if deadline_expired(deadline) {
                    WsConnectError::TimedOut
                } else {
                    WsConnectError::Io(e.to_string())
                }
            })?;

        let mut head = Vec::with_capacity(512);
        let mut tmp = [0u8; 512];
        let split = loop {
            if head.len() > 8_192 {
                return Err(WsConnectError::BadHandshake("response headers too large".into()));
            }
            let read_budget = remaining_budget(deadline, Duration::from_secs(15))
                .map_err(|()| WsConnectError::TimedOut)?;
            let _ = stream.set_read_timeout(Some(read_budget));
            let n = stream.read(&mut tmp).map_err(|e| {
                if deadline_expired(deadline) {
                    WsConnectError::TimedOut
                } else {
                    WsConnectError::Io(e.to_string())
                }
            })?;
            if n == 0 {
                return Err(WsConnectError::BadHandshake("eof during handshake".into()));
            }
            head.extend_from_slice(&tmp[..n]);
            if let Some(pos) = head.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos;
            }
        };
        let leftover = head.split_off(split + 4);
        let header_text = String::from_utf8_lossy(&head);
        let mut lines = header_text.split("\r\n");
        let status_line = lines.next().unwrap_or("");
        let status_code = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| WsConnectError::BadHandshake(format!("bad status line: {status_line}")))?;
        if status_code == 429 {
            return Err(WsConnectError::RateLimited(parse_retry_after(&header_text)));
        }
        if status_code != 101 {
            return Err(WsConnectError::HttpStatus(status_code));
        }
        let expected_accept = ws_accept(&key);
        let mut accept_ok = false;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("sec-websocket-accept")
                    && v.trim() == expected_accept
                {
                    accept_ok = true;
                }
            }
        }
        if !accept_ok {
            return Err(WsConnectError::BadHandshake("invalid Sec-WebSocket-Accept".into()));
        }
        Ok(Self {
            stream,
            buf: leftover,
            frag_text: None,
            frag_ignore: false,
        })
    }

    fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> io::Result<()> {
        let mut out = Vec::with_capacity(14 + payload.len());
        out.push(0x80 | (opcode & 0x0f));
        let len = payload.len();
        if len < 126 {
            out.push(0x80 | (len as u8));
        } else if len <= 65_535 {
            out.push(0x80 | 126);
            out.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "frame too large"));
        }
        let mask = random_bytes::<4>();
        out.extend_from_slice(&mask);
        for (i, b) in payload.iter().enumerate() {
            out.push(b ^ mask[i & 3]);
        }
        self.stream.write_all(&out)?;
        self.stream.flush()
    }

    fn send_text(&mut self, text: &str) -> io::Result<()> {
        self.send_frame(0x1, text.as_bytes())
    }

    fn send_pong(&mut self, payload: &[u8]) -> io::Result<()> {
        self.send_frame(0xA, payload)
    }

    fn read_exact_buffered(&mut self, n: usize, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        let _ = self.stream.set_read_timeout(Some(timeout));
        let mut tmp = [0u8; 1024];
        while self.buf.len() < n {
            match self.stream.read(&mut tmp) {
                Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "closed")),
                Ok(k) => self.buf.extend_from_slice(&tmp[..k]),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    if self.buf.is_empty() {
                        return Ok(None);
                    }
                    return Err(e);
                }
                Err(e) => return Err(e),
            }
        }
        let tail = self.buf.split_off(n);
        let head = std::mem::replace(&mut self.buf, tail);
        Ok(Some(head))
    }

    fn read_frame(&mut self, timeout: Duration) -> io::Result<Option<WsFrame>> {
        let mut wait = timeout;
        loop {
            let Some(hdr) = self.read_exact_buffered(2, wait)? else {
                return Ok(None);
            };
            let fin = (hdr[0] & 0x80) != 0;
            let opcode = hdr[0] & 0x0f;
            let masked = (hdr[1] & 0x80) != 0;
            let mut len = (hdr[1] & 0x7f) as usize;
            if len == 126 {
                let ext = self
                    .read_exact_buffered(2, Duration::from_secs(5))?
                    .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "partial header"))?;
                len = u16::from_be_bytes([ext[0], ext[1]]) as usize;
            } else if len == 127 {
                let ext = self
                    .read_exact_buffered(8, Duration::from_secs(5))?
                    .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "partial header"))?;
                let raw_len = u64::from_be_bytes(ext.try_into().unwrap());
                if raw_len > MAX_FRAME_BYTES as u64 {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "frame exceeds limit"));
                }
                len = raw_len as usize;
            }
            if len > MAX_FRAME_BYTES {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "frame exceeds limit"));
            }
            let mask = if masked {
                let m = self
                    .read_exact_buffered(4, Duration::from_secs(5))?
                    .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "partial mask"))?;
                Some([m[0], m[1], m[2], m[3]])
            } else {
                None
            };
            let mut payload = if len == 0 {
                Vec::new()
            } else {
                self.read_exact_buffered(len, Duration::from_secs(5))?
                    .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "partial payload"))?
            };
            if let Some(m) = mask {
                for (i, b) in payload.iter_mut().enumerate() {
                    *b ^= m[i & 3];
                }
            }
            match opcode {
                // Control frames may be interleaved between fragments (RFC 6455 §5.4).
                0x8 => {
                    let code = if payload.len() >= 2 {
                        Some(u16::from_be_bytes([payload[0], payload[1]]))
                    } else {
                        None
                    };
                    return Ok(Some(WsFrame::Close(code)));
                }
                0x9 => return Ok(Some(WsFrame::Ping(payload))),
                0xA => return Ok(Some(WsFrame::Pong)),
                0x1 => {
                    if self.frag_text.is_some() || self.frag_ignore {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "unexpected text frame during fragmented message",
                        ));
                    }
                    if fin {
                        return Ok(Some(WsFrame::Text(
                            String::from_utf8(payload)
                                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?,
                        )));
                    }
                    self.frag_text = Some(payload);
                    wait = Duration::from_secs(5);
                }
                0x2 => {
                    if self.frag_text.is_some() || self.frag_ignore {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "unexpected binary frame during fragmented message",
                        ));
                    }
                    if !fin {
                        self.frag_ignore = true;
                        wait = Duration::from_secs(5);
                    }
                }
                0x0 => {
                    if let Some(ref mut acc) = self.frag_text {
                        if acc.len().saturating_add(payload.len()) > MAX_FRAME_BYTES {
                            self.frag_text = None;
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "fragmented message exceeds limit",
                            ));
                        }
                        acc.extend_from_slice(&payload);
                        if fin {
                            let full = self.frag_text.take().unwrap();
                            return Ok(Some(WsFrame::Text(
                                String::from_utf8(full)
                                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?,
                            )));
                        }
                        wait = Duration::from_secs(5);
                    } else if self.frag_ignore {
                        if fin {
                            self.frag_ignore = false;
                        } else {
                            wait = Duration::from_secs(5);
                        }
                    } else {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "unexpected continuation frame",
                        ));
                    }
                }
                _ => return Ok(None),
            }
        }
    }
}

fn ws_accept(key: &str) -> String {
    let mut input = Vec::with_capacity(key.len() + 36);
    input.extend_from_slice(key.as_bytes());
    input.extend_from_slice(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    B64.encode(sha1(&input))
}

/// Pure RFC 3174 SHA-1 used strictly for RFC 6455 Sec-WebSocket-Accept handshake verification.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    static PROXY_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn rfc6455_websocket_accept_matches_spec_vector() {
        assert_eq!(
            ws_accept("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn parses_arguments_and_rejects_bad_flags() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let ok = parse_args(&s(&[
            "--wake",
            "http://127.0.0.1:3773/wake",
            "--workspace",
            "My-Org",
            "--once",
        ]))
        .unwrap();
        assert_eq!(ok.wake.unwrap().as_str(), "http://127.0.0.1:3773/wake");
        assert_eq!(ok.workspace.as_deref(), Some("my-org"));
        assert!(ok.once);
        assert!(!ok.replay);
        assert!(parse_args(&s(&["--replay"])).unwrap().replay);
        assert!(parse_args(&s(&["--wake", "file:///etc/passwd"])).is_err());
        assert!(parse_args(&s(&["--workspace", "../bad"])).is_err());
        assert!(parse_args(&s(&["--bogus"])).is_err());
        assert!(parse_args(&s(&["--help"])).unwrap().help);
    }

    fn write_server_frame_raw(stream: &mut TcpStream, fin: bool, opcode: u8, payload: &[u8]) {
        let mut frame = Vec::with_capacity(4 + payload.len());
        frame.push((if fin { 0x80 } else { 0x00 }) | (opcode & 0x0f));
        frame.push(payload.len() as u8);
        frame.extend_from_slice(payload);
        stream.write_all(&frame).unwrap();
        stream.flush().unwrap();
    }

    fn write_server_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) {
        write_server_frame_raw(stream, true, opcode, payload);
    }

    fn read_client_frame(stream: &mut TcpStream) -> Option<(u8, Vec<u8>)> {
        let mut hdr = [0u8; 2];
        stream.read_exact(&mut hdr).ok()?;
        let opcode = hdr[0] & 0x0f;
        let masked = (hdr[1] & 0x80) != 0;
        let len = (hdr[1] & 0x7f) as usize;
        let mut mask = [0u8; 4];
        if masked {
            stream.read_exact(&mut mask).ok()?;
        }
        let mut payload = vec![0u8; len];
        stream.read_exact(&mut payload).ok()?;
        if masked {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= mask[i & 3];
            }
        }
        Some((opcode, payload))
    }

    fn respond_ws_upgrade(s: &mut TcpStream, req: &str) {
        let key = req
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim().eq_ignore_ascii_case("sec-websocket-key").then(|| v.trim())
            })
            .unwrap();
        let accept = ws_accept(key);
        let resp = format!(
            "HTTP/1.1 101 Switching Protocols\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        s.write_all(resp.as_bytes()).unwrap();
        s.flush().unwrap();
    }

    fn seed_signed_in_account(home: &std::path::Path, issuer: &str) -> Account {
        let account = Account {
            issuer: issuer.into(),
            home: home.join(".impeccable"),
        };
        let store = impeccable_account::store::Store::new(&account);
        let lock = store.lock_for(Duration::from_secs(5)).unwrap();
        let state = impeccable_account::store::State {
            taste: false,
            schema: 1,
            scopes: vec!["needs-you:read".into()],
            issuer: issuer.into(),
            generation: 1,
            signed_in: true,
            backend: impeccable_account::store::Backend::File,
            token_endpoint: format!("{issuer}/oauth/token"),
            revocation_endpoint: None,
            login: 1,
            subject: None,
            signed_out_at: 0,
            file_until_signed: false,
            keychain_migration_attempted: false,
            pending_file_cleanup: false,
        };
        let secret = impeccable_account::store::Secret {
            generation: 1,
            access_token: "cli-test-token".into(),
            refresh_token: "cli-refresh-token".into(),
            access_expires_at: impeccable_account::session::now() + 3600,
        };
        store.save(&lock, &state, &secret).unwrap();
        account
    }

    fn read_http_body(stream: &mut TcpStream) -> String {
        let mut raw = Vec::new();
        let mut buf = [0u8; 4096];
        let header_end = loop {
            let n = stream.read(&mut buf).unwrap_or(0);
            if n == 0 {
                return String::new();
            }
            raw.extend_from_slice(&buf[..n]);
            if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos + 4;
            }
        };
        let header_text = String::from_utf8_lossy(&raw[..header_end]);
        let content_len = header_text
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim()
                    .eq_ignore_ascii_case("content-length")
                    .then(|| v.trim().parse::<usize>().ok())
                    .flatten()
            })
            .unwrap_or(0);
        while raw.len() < header_end + content_len {
            let n = stream.read(&mut buf).unwrap_or(0);
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
        }
        String::from_utf8_lossy(&raw[header_end..raw.len().min(header_end + content_len)]).into_owned()
    }

    #[test]
    fn dial_out_listener_drains_and_posts_each_delivery_once() {
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();
        let wake_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let wake_addr = wake_listener.local_addr().unwrap();

        let wake_bodies: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let wake_bodies_srv = wake_bodies.clone();
        let wake_thread = std::thread::spawn(move || {
            let (mut s, _) = wake_listener.accept().unwrap();
            let body = read_http_body(&mut s);
            if let Ok(v) = serde_json::from_str::<Value>(&body) {
                wake_bodies_srv.lock().unwrap().push(v);
            }
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\nok");
            let _ = s.flush();
        });

        let (seeded_tx, seeded_rx) = mpsc::channel::<()>();
        let api_thread = std::thread::spawn(move || {
            let mut delivery_calls = 0usize;
            let mut ws_handle = None;
            for _ in 0..3 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                if first_line.starts_with("GET /cli/v1/needs-you/events") {
                    assert!(req.contains("Authorization: Bearer cli-test-token"));
                    respond_ws_upgrade(&mut s, &req);
                    let rx = seeded_rx;
                    ws_handle = Some(std::thread::spawn(move || {
                        // Wait until initial cursor seed finishes, then push a live delivery refresh.
                        rx.recv_timeout(Duration::from_secs(5)).unwrap();
                        std::thread::sleep(Duration::from_millis(80));
                        write_server_frame(&mut s, 0x1, br#"{"refresh":"deliveries"}"#);
                        std::thread::sleep(Duration::from_millis(120));
                        write_server_frame(&mut s, 0x8, &1000u16.to_be_bytes());
                    }));
                    break;
                }
            }
            for _ in 0..2 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                if first_line.starts_with("GET /cli/v1/needs-you/deliveries") {
                    delivery_calls += 1;
                    let body = if delivery_calls == 1 {
                        // Pre-existing historical delivery: must seed cursor WITHOUT waking.
                        json!({
                            "items": [{
                                "id": "01a26600-0000-7000-8000-000000000001",
                                "itemId": "01a26600-0000-7000-8000-0000000000aa",
                                "workspace": "-",
                                "state": "answered",
                                "questionKey": "t3-thread-1",
                                "session": "t3-agent"
                            }],
                            "next": null
                        })
                    } else {
                        assert!(first_line.contains("after=01a26600-0000-7000-8000-000000000001"));
                        json!({
                            "items": [{
                                "id": "01a26600-0000-7000-8000-000000000002",
                                "itemId": "01a26600-0000-7000-8000-0000000000bb",
                                "workspace": "my-org",
                                "state": "answered",
                                "questionKey": "t3-thread-2",
                                "session": "t3-agent"
                            }],
                            "next": null
                        })
                    }
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    s.write_all(resp.as_bytes()).unwrap();
                    if delivery_calls == 1 {
                        let _ = seeded_tx.send(());
                    }
                }
            }
            if let Some(h) = ws_handle {
                h.join().unwrap();
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-test-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let issuer = format!("http://{api_addr}");
        let account = seed_signed_in_account(&tmp, &issuer);
        let opts = Options {
            wake: Some(Url::parse(&format!("http://{wake_addr}/wake")).unwrap()),
            ..Options::default()
        };
        let (mut io, _captured) = Io::captured("", tmp.clone(), std::collections::HashMap::new());
        listen_loop(&account, &opts, &mut io, Some(1), RETRY_INTERVAL).unwrap();
        api_thread.join().unwrap();
        wake_thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        let received = wake_bodies.lock().unwrap();
        assert_eq!(received.len(), 1, "must skip pre-existing backlog and wake only for new delivery");
        assert_eq!(received[0]["itemId"], "01a26600-0000-7000-8000-0000000000bb");
        assert_eq!(received[0]["workspace"], "my-org");
    }

    #[test]
    fn failed_wake_stays_pending_returns_exit_1_in_once_and_retries_without_duplicating_succeeded() {
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();
        let wake_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let wake_addr = wake_listener.local_addr().unwrap();

        let wake_calls = Arc::new(AtomicUsize::new(0));
        let delivered_ids: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let wake_calls_srv = wake_calls.clone();
        let delivered_srv = delivered_ids.clone();
        let wake_thread = std::thread::spawn(move || {
            // 1st notice fails with 400 (no retry inside post_wake), 2nd succeeds, then retry of 1st succeeds.
            for _ in 0..3 {
                let (mut s, _) = wake_listener.accept().unwrap();
                let body = read_http_body(&mut s);
                let id = serde_json::from_str::<Value>(&body)
                    .ok()
                    .and_then(|v| v.get("id").and_then(Value::as_str).map(str::to_string))
                    .unwrap_or_default();
                let call_idx = wake_calls_srv.fetch_add(1, Ordering::SeqCst);
                if call_idx == 0 {
                    let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 4\r\n\r\nfail");
                } else {
                    delivered_srv.lock().unwrap().push(id);
                    let _ = s.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\nok");
                }
            }
        });

        let api_thread = std::thread::spawn(move || {
            for call in 1..=2 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                // Cursor must NOT advance past notice 1 after its failure.
                assert!(!first_line.contains("after="), "call {call} unexpectedly advanced cursor: {first_line}");
                let body = json!({
                    "items": [
                        {
                            "id": "01a26600-0000-7000-8000-000000000010",
                            "itemId": "01a26600-0000-7000-8000-0000000000a1",
                            "workspace": "-",
                            "state": "answered",
                            "questionKey": "k-1",
                            "session": null
                        },
                        {
                            "id": "01a26600-0000-7000-8000-000000000020",
                            "itemId": "01a26600-0000-7000-8000-0000000000a2",
                            "workspace": "-",
                            "state": "answered",
                            "questionKey": "k-2",
                            "session": null
                        }
                    ],
                    "next": null
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                s.write_all(resp.as_bytes()).unwrap();
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-retry-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let issuer = format!("http://{api_addr}");
        let account = seed_signed_in_account(&tmp, &issuer);
        let opts = Options {
            wake: Some(Url::parse(&format!("http://{wake_addr}/wake")).unwrap()),
            once: true,
            ..Options::default()
        };
        let mut tracker = DeliveryTracker::default();
        let (mut io, _captured) = Io::captured("", tmp.clone(), std::collections::HashMap::new());

        // First drain fails on notice 1, succeeds on notice 2, returns Err (exit 1 in --once).
        let first = drain_deliveries(&account, &opts, &mut tracker, None, MAX_DRAIN_PAGES, None, &mut io);
        assert!(first.is_err());
        assert_eq!(tracker.cursor, None);
        assert!(tracker.needs_retry());

        // Second drain retries ONLY notice 1 (notice 2 is in seen), then advances cursor past both.
        let second = drain_deliveries(&account, &opts, &mut tracker, None, MAX_DRAIN_PAGES, None, &mut io);
        assert_eq!(second.unwrap(), 1);
        assert_eq!(
            tracker.cursor.as_deref(),
            Some("01a26600-0000-7000-8000-000000000020")
        );
        assert!(!tracker.needs_retry());

        api_thread.join().unwrap();
        wake_thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        let delivered = delivered_ids.lock().unwrap();
        assert_eq!(
            delivered.as_slice(),
            &[
                "01a26600-0000-7000-8000-000000000020".to_string(),
                "01a26600-0000-7000-8000-000000000010".to_string(),
            ]
        );
    }

    #[test]
    fn once_mode_drains_more_than_ten_pages_and_errors_when_cap_exceeded() {
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();
        let total_pages = 12usize;
        let srv = std::thread::spawn(move || {
            for page in 1..=total_pages {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf).unwrap();
                let id = format!("01a26600-0000-7000-8000-{page:012}");
                let next = if page < total_pages {
                    Value::String(id.clone())
                } else {
                    Value::Null
                };
                let body = json!({
                    "items": [{
                        "id": id,
                        "itemId": format!("card-{page}"),
                        "workspace": "-",
                        "state": "answered",
                        "questionKey": null,
                        "session": null
                    }],
                    "next": next
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                s.write_all(resp.as_bytes()).unwrap();
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-pages-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let issuer = format!("http://{api_addr}");
        let account = seed_signed_in_account(&tmp, &issuer);
        let opts = Options {
            once: true,
            ..Options::default()
        };
        let mut tracker = DeliveryTracker::default();
        let (mut io, captured) = Io::captured("", tmp.clone(), std::collections::HashMap::new());
        let count = drain_deliveries(&account, &opts, &mut tracker, None, MAX_DRAIN_PAGES, None, &mut io).unwrap();
        srv.join().unwrap();
        assert_eq!(count, 12);
        let out = String::from_utf8(captured.stdout.borrow().clone()).unwrap();
        assert_eq!(out.lines().count(), 12);

        // Verify hitting the safety page cap returns Err instead of silently exiting 0.
        let cap_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let cap_addr = cap_listener.local_addr().unwrap();
        let cap_srv = std::thread::spawn(move || {
            for page in 1..=2 {
                let (mut s, _) = cap_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf).unwrap();
                let body = json!({
                    "items": [],
                    "next": format!("01a26600-0000-7000-8000-00000000000{page}")
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                s.write_all(resp.as_bytes()).unwrap();
            }
        });
        let cap_account = seed_signed_in_account(&tmp, &format!("http://{cap_addr}"));
        let mut cap_tracker = DeliveryTracker::default();
        let (mut cap_io, _) = Io::captured("", tmp.clone(), std::collections::HashMap::new());
        let err = match drain_deliveries(&cap_account, &opts, &mut cap_tracker, None, 2, None, &mut cap_io)
            .unwrap_err()
        {
            DrainError::Failed(msg) => msg,
            DrainError::TimedOut => panic!("expected page-cap failure, got timeout"),
        };
        cap_srv.join().unwrap();
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(err.contains("exceeded 2 pages"));
    }

    #[test]
    fn signed_out_exits_as_the_journeys_help_says() {
        let tmp = std::env::temp_dir().join(format!("loop-listen-signed-out-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut env = std::collections::HashMap::new();
        env.insert("HOME".into(), tmp.to_string_lossy().into_owned());
        env.insert("IMPECCABLE_ACCOUNT_URL".into(), "http://127.0.0.1:9".into());
        env.insert("IMPECCABLE_CREDENTIAL_STORE".into(), "file".into());
        for args in [vec!["--once".to_string()], vec![]] {
            let (mut io, captured) = Io::captured("", tmp.clone(), env.clone());
            assert_eq!(run(&args, &mut io), impeccable_account::SIGNED_OUT, "{args:?}");
            let err = String::from_utf8(captured.stderr.borrow().clone()).unwrap();
            assert!(err.contains("not signed in"), "{err}");
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn fragmented_text_frame_with_interleaved_ping_reassembles_cleanly() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            respond_ws_upgrade(&mut s, &req);
            // Send {"refresh":"deliveries"} split into 3 fragments with an interleaved Ping.
            write_server_frame_raw(&mut s, false, 0x1, br#"{"ref"#);
            write_server_frame_raw(&mut s, true, 0x9, b"hb");
            write_server_frame_raw(&mut s, false, 0x0, br#"resh":"#);
            write_server_frame_raw(&mut s, true, 0x0, br#""deliveries"}"#);
        });

        let mut ws = WsClient::connect(&format!("ws://{addr}/events"), "tok", None).unwrap();
        assert_eq!(
            ws.read_frame(Duration::from_secs(2)).unwrap(),
            Some(WsFrame::Ping(b"hb".to_vec()))
        );
        assert_eq!(
            ws.read_frame(Duration::from_secs(2)).unwrap(),
            Some(WsFrame::Text(r#"{"refresh":"deliveries"}"#.into()))
        );
        srv.join().unwrap();
    }

    #[test]
    fn slow_exec_does_not_block_websocket_pong_in_persistent_mode() {
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();
        let pong_latency_ms = Arc::new(Mutex::new(None::<u128>));
        let pong_latency_srv = pong_latency_ms.clone();

        let api_thread = std::thread::spawn(move || {
            let mut ws_handle = None;
            for _ in 0..2 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                if first_line.starts_with("GET /cli/v1/needs-you/events") {
                    respond_ws_upgrade(&mut s, &req);
                    let pong_out = pong_latency_srv.clone();
                    ws_handle = Some(std::thread::spawn(move || {
                        let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
                        // Drain initial text "ping" sent by client right after initial drain.
                        let _ = read_client_frame(&mut s);
                        let t0 = Instant::now();
                        write_server_frame(&mut s, 0x9, b"alive");
                        if let Some((opcode, payload)) = read_client_frame(&mut s) {
                            assert_eq!(opcode, 0xA);
                            assert_eq!(payload, b"alive");
                            *pong_out.lock().unwrap() = Some(t0.elapsed().as_millis());
                        }
                        write_server_frame(&mut s, 0x8, &1000u16.to_be_bytes());
                    }));
                } else if first_line.starts_with("GET /cli/v1/needs-you/deliveries") {
                    let body = json!({
                        "items": [{
                            "id": "01a26600-0000-7000-8000-000000000099",
                            "itemId": "card-slow",
                            "workspace": "-",
                            "state": "answered",
                            "questionKey": null,
                            "session": null
                        }],
                        "next": null
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    s.write_all(resp.as_bytes()).unwrap();
                }
            }
            if let Some(h) = ws_handle {
                h.join().unwrap();
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-exec-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let issuer = format!("http://{api_addr}");
        let account = seed_signed_in_account(&tmp, &issuer);
        let opts = Options {
            // 600ms command; WS Pong must return well before the command exits.
            exec: Some("sleep 0.6".into()),
            replay: true,
            ..Options::default()
        };
        let (mut io, _captured) = Io::captured("", tmp.clone(), std::collections::HashMap::new());
        listen_loop(&account, &opts, &mut io, Some(1), RETRY_INTERVAL).unwrap();
        api_thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        let latency = pong_latency_ms.lock().unwrap().expect("expected WS Pong");
        assert!(
            latency < 400,
            "expected WS Pong while slow --exec runs (<400ms), got {latency}ms"
        );
    }

    #[test]
    fn websocket_connects_through_http_connect_proxy() {
        let _lock = PROXY_TEST_LOCK.lock().unwrap();
        let proxy_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy_addr = proxy_listener.local_addr().unwrap();
        let connect_line = Arc::new(Mutex::new(String::new()));
        let connect_line_srv = connect_line.clone();

        let proxy_thread = std::thread::spawn(move || {
            let (mut s, _) = proxy_listener.accept().unwrap();
            let mut req = Vec::new();
            let mut b = [0u8; 1];
            while !req.ends_with(b"\r\n\r\n") {
                if s.read(&mut b).unwrap() == 0 {
                    break;
                }
                req.push(b[0]);
            }
            let text = String::from_utf8_lossy(&req).to_string();
            *connect_line_srv.lock().unwrap() = text.lines().next().unwrap_or("").to_string();
            s.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .unwrap();
            s.flush().unwrap();

            // After CONNECT tunnel opens, serve the WebSocket upgrade right on the tunneled stream.
            let mut ws_req = Vec::new();
            while !ws_req.ends_with(b"\r\n\r\n") {
                if s.read(&mut b).unwrap() == 0 {
                    break;
                }
                ws_req.push(b[0]);
            }
            let ws_text = String::from_utf8_lossy(&ws_req).to_string();
            respond_ws_upgrade(&mut s, &ws_text);
            write_server_frame(&mut s, 0x1, b"pong");
        });

        let proxy_url = format!("http://127.0.0.1:{}", proxy_addr.port());
        let saved: Vec<(&str, Option<String>)> = ["HTTP_PROXY", "http_proxy", "NO_PROXY", "no_proxy"]
            .into_iter()
            .map(|k| (k, std::env::var(k).ok()))
            .collect();
        // SAFETY: serialized by PROXY_TEST_LOCK in unit tests.
        // Clear lowercase names before setting uppercase so case-insensitive
        // Windows environments do not drop HTTP_PROXY right after setting it.
        unsafe {
            std::env::remove_var("http_proxy");
            std::env::remove_var("HTTP_PROXY");
            std::env::remove_var("NO_PROXY");
            std::env::remove_var("no_proxy");
            std::env::set_var("HTTP_PROXY", &proxy_url);
        }
        let ws_res = WsClient::connect("ws://proxy-target.invalid/cli/v1/needs-you/events", "tok", None);
        for (k, v) in saved {
            // SAFETY: serialized by PROXY_TEST_LOCK in unit tests.
            unsafe {
                match v {
                    Some(val) => std::env::set_var(k, val),
                    None => std::env::remove_var(k),
                }
            }
        }

        let mut ws = ws_res.expect("WS connect via HTTP CONNECT proxy");
        assert_eq!(
            ws.read_frame(Duration::from_secs(2)).unwrap(),
            Some(WsFrame::Text("pong".into()))
        );
        proxy_thread.join().unwrap();
        assert_eq!(
            connect_line.lock().unwrap().as_str(),
            "CONNECT proxy-target.invalid:80 HTTP/1.1"
        );
    }

    #[test]
    fn once_mode_emits_ndjson_and_handles_empty_page_with_advancing_cursor() {
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();
        let srv = std::thread::spawn(move || {
            for call in 1..=2 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                let body = if call == 1 {
                    // Simulate 100 unreadable rows followed by a cursor.
                    json!({ "items": [], "next": "01a26600-0000-7000-8000-000000000100" }).to_string()
                } else {
                    assert!(first_line.contains("after=01a26600-0000-7000-8000-000000000100"));
                    json!({
                        "items": [{
                            "id": "01a26600-0000-7000-8000-000000000101",
                            "itemId": "01a26600-0000-7000-8000-0000000001cc",
                            "workspace": "-",
                            "state": "answered",
                            "questionKey": "k-101",
                            "session": null
                        }],
                        "next": null
                    })
                    .to_string()
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                s.write_all(resp.as_bytes()).unwrap();
            }
        });
        let tmp = std::env::temp_dir().join(format!("loop-listen-once-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let issuer = format!("http://{api_addr}");
        let _account = seed_signed_in_account(&tmp, &issuer);
        let mut env = std::collections::HashMap::new();
        env.insert("HOME".into(), tmp.to_string_lossy().into_owned());
        env.insert("IMPECCABLE_ACCOUNT_URL".into(), issuer);
        let (mut io, captured) = Io::captured("", tmp.clone(), env);
        let code = run(&["--once".into()], &mut io);
        srv.join().unwrap();
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(code, 0);
        let out = String::from_utf8(captured.stdout.borrow().clone()).unwrap();
        let line: Value = serde_json::from_str(out.trim()).unwrap();
        assert_eq!(line["itemId"], "01a26600-0000-7000-8000-0000000001cc");
        assert_eq!(line["questionKey"], "k-101");
    }

    #[test]
    fn done_slots_above_blocked_cursor_stay_seen_past_seen_cap() {
        let mut tracker = DeliveryTracker::default();
        tracker.record_failed("01a26600-0000-7000-8000-000000000000", TargetMask { wake: true, exec: false, codex: false });
        for i in 1..=(SEEN_CAP + 10) {
            tracker.record_done(&format!("01a26600-0000-7000-8000-{i:012}"));
        }
        assert_eq!(tracker.cursor, None);
        assert!(!tracker.is_seen("01a26600-0000-7000-8000-000000000000"));
        assert!(tracker.is_seen("01a26600-0000-7000-8000-000000000001"));
        assert!(tracker.is_seen(&format!("01a26600-0000-7000-8000-{:012}", SEEN_CAP + 10)));
    }

    #[test]
    fn partial_failure_retries_only_the_failed_destination() {
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();
        let wake_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let wake_addr = wake_listener.local_addr().unwrap();

        let wake_attempts = Arc::new(AtomicUsize::new(0));
        let wake_attempts_srv = wake_attempts.clone();
        let wake_thread = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut s, _) = wake_listener.accept().unwrap();
                let _ = read_http_body(&mut s);
                let n = wake_attempts_srv.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 4\r\n\r\nfail");
                } else {
                    let _ = s.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\nok");
                }
            }
        });

        let api_thread = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf).unwrap();
                let body = json!({
                    "items": [{
                        "id": "01a26600-0000-7000-8000-000000000501",
                        "itemId": "card-partial",
                        "workspace": "-",
                        "state": "answered",
                        "questionKey": null,
                        "session": null
                    }],
                    "next": null
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                s.write_all(resp.as_bytes()).unwrap();
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-partial-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let exec_log = tmp.join("exec.log");
        let issuer = format!("http://{api_addr}");
        let account = seed_signed_in_account(&tmp, &issuer);
        let opts = Options {
            wake: Some(Url::parse(&format!("http://{wake_addr}/wake")).unwrap()),
            exec: Some(format!("echo ran >> {}", exec_log.display())),
            once: true,
            ..Options::default()
        };
        let mut tracker = DeliveryTracker::default();
        let (mut io, _) = Io::captured("", tmp.clone(), std::collections::HashMap::new());

        // Drain 1: --wake fails (400), --exec succeeds. Only --wake stays pending.
        assert!(drain_deliveries(&account, &opts, &mut tracker, None, MAX_DRAIN_PAGES, None, &mut io).is_err());
        assert_eq!(
            tracker.targets_for("01a26600-0000-7000-8000-000000000501", TargetMask::from_opts(&opts)),
            TargetMask { wake: true, exec: false, codex: false }
        );

        // Drain 2: retries ONLY --wake; --exec must NOT run a second time.
        assert_eq!(
            drain_deliveries(&account, &opts, &mut tracker, None, MAX_DRAIN_PAGES, None, &mut io).unwrap(),
            1
        );
        api_thread.join().unwrap();
        wake_thread.join().unwrap();

        let runs = std::fs::read_to_string(&exec_log).unwrap();
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(runs.lines().count(), 1, "expected --exec to run exactly once, got: {runs:?}");
        assert_eq!(wake_attempts.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn reconnect_after_initial_seed_drains_missed_deliveries() {
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();
        let wake_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let wake_addr = wake_listener.local_addr().unwrap();

        let wake_bodies: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let wake_bodies_srv = wake_bodies.clone();
        let wake_thread = std::thread::spawn(move || {
            let (mut s, _) = wake_listener.accept().unwrap();
            let body = read_http_body(&mut s);
            if let Ok(v) = serde_json::from_str::<Value>(&body) {
                wake_bodies_srv.lock().unwrap().push(v);
            }
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\nok");
            let _ = s.flush();
        });

        let api_thread = std::thread::spawn(move || {
            let mut ws_sessions = 0usize;
            let mut delivery_calls = 0usize;
            let mut handles = Vec::new();
            while ws_sessions < 2 || delivery_calls < 2 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                if first_line.starts_with("GET /cli/v1/needs-you/events") {
                    ws_sessions += 1;
                    respond_ws_upgrade(&mut s, &req);
                    let sess = ws_sessions;
                    handles.push(std::thread::spawn(move || {
                        let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
                        // Wait for client's initial text "ping" (sent after seed / reconnect drain).
                        let _ = read_client_frame(&mut s);
                        if sess == 1 {
                            // Drop abruptly (1006/1011) so listen_loop reconnects for session 2.
                            write_server_frame(&mut s, 0x8, &1011u16.to_be_bytes());
                        } else {
                            std::thread::sleep(Duration::from_millis(120));
                            write_server_frame(&mut s, 0x8, &1000u16.to_be_bytes());
                        }
                    }));
                } else if first_line.starts_with("GET /cli/v1/needs-you/deliveries") {
                    delivery_calls += 1;
                    let body = if delivery_calls == 1 {
                        // Pre-boot historical delivery: skipped during seed_cursor.
                        json!({
                            "items": [{
                                "id": "01a26600-0000-7000-8000-000000000601",
                                "itemId": "card-old",
                                "workspace": "-",
                                "state": "answered",
                                "questionKey": null,
                                "session": null
                            }],
                            "next": null
                        })
                    } else {
                        // Reconnect drain after seed: MUST ask with after=0601 and wake for 0602.
                        assert!(first_line.contains("after=01a26600-0000-7000-8000-000000000601"));
                        json!({
                            "items": [{
                                "id": "01a26600-0000-7000-8000-000000000602",
                                "itemId": "card-missed-while-disconnected",
                                "workspace": "-",
                                "state": "answered",
                                "questionKey": null,
                                "session": null
                            }],
                            "next": null
                        })
                    }
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    s.write_all(resp.as_bytes()).unwrap();
                }
            }
            for h in handles {
                h.join().unwrap();
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-reconn-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let issuer = format!("http://{api_addr}");
        let account = seed_signed_in_account(&tmp, &issuer);
        let opts = Options {
            wake: Some(Url::parse(&format!("http://{wake_addr}/wake")).unwrap()),
            ..Options::default()
        };
        let (mut io, _captured) = Io::captured("", tmp.clone(), std::collections::HashMap::new());
        listen_loop(&account, &opts, &mut io, Some(2), RETRY_INTERVAL).unwrap();
        api_thread.join().unwrap();
        wake_thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        let received = wake_bodies.lock().unwrap();
        assert_eq!(received.len(), 1);
        assert_eq!(received[0]["itemId"], "card-missed-while-disconnected");
    }

    #[test]
    fn parse_args_supports_wait_one_item_session_and_timeout() {
        let args: Vec<String> = [
            "--wait-one",
            "--item",
            "01a26600-0000-7000-8000-000000000001",
            "--session",
            "build-agent",
            "--timeout",
            "120",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let opts = parse_args(&args).unwrap();
        assert!(opts.wait_one);
        assert_eq!(
            opts.item.as_deref(),
            Some("01a26600-0000-7000-8000-000000000001")
        );
        assert_eq!(opts.session.as_deref(), Some("build-agent"));
        assert_eq!(opts.timeout, Some(Duration::from_secs(120)));

        let bad_combo: Vec<String> = ["--once", "--wait-one"].iter().map(|s| s.to_string()).collect();
        assert!(parse_args(&bad_combo).is_err());

        let zero_timeout: Vec<String> = ["--timeout", "0"].iter().map(|s| s.to_string()).collect();
        assert!(parse_args(&zero_timeout).is_err());

        let huge_timeout: Vec<String> = ["--timeout", "86401"].iter().map(|s| s.to_string()).collect();
        assert!(parse_args(&huge_timeout).is_err());
    }

    #[test]
    fn wait_one_filters_by_item_and_exits_on_first_match() {
        let api_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();

        let api_thread = std::thread::spawn(move || {
            let mut delivery_calls = 0usize;
            let mut ws_handle = None;
            while delivery_calls < 2 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                if first_line.starts_with("GET /cli/v1/needs-you/events") {
                    respond_ws_upgrade(&mut s, &req);
                    ws_handle = Some(std::thread::spawn(move || {
                        let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
                        let _ = read_client_frame(&mut s);
                        write_server_frame(&mut s, 0x1, br#"{"refresh":"deliveries"}"#);
                        std::thread::sleep(Duration::from_millis(200));
                    }));
                } else if first_line.starts_with("GET /cli/v1/needs-you/deliveries") {
                    delivery_calls += 1;
                    let body = if delivery_calls == 1 {
                        // Seed: unrelated historical card only.
                        json!({
                            "items": [{
                                "id": "01a26600-0000-7000-8000-000000000701",
                                "itemId": "card-other",
                                "workspace": "-",
                                "state": "answered",
                                "questionKey": null,
                                "session": "other"
                            }],
                            "next": null
                        })
                    } else {
                        // Live drain: one unrelated card + the watched target card.
                        json!({
                            "items": [
                                {
                                    "id": "01a26600-0000-7000-8000-000000000702",
                                    "itemId": "card-ignore",
                                    "workspace": "-",
                                    "state": "answered",
                                    "questionKey": null,
                                    "session": "agent-a"
                                },
                                {
                                    "id": "01a26600-0000-7000-8000-000000000703",
                                    "itemId": "card-target",
                                    "workspace": "-",
                                    "state": "answered",
                                    "questionKey": "k-target",
                                    "session": "agent-a"
                                }
                            ],
                            "next": null
                        })
                    }
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    s.write_all(resp.as_bytes()).unwrap();
                }
            }
            if let Some(h) = ws_handle {
                h.join().unwrap();
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-wait-one-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let account = seed_signed_in_account(&tmp, &format!("http://{api_addr}"));
        let opts = Options {
            item: Some("card-target".into()),
            session: Some("agent-a".into()),
            wait_one: true,
            timeout: Some(Duration::from_secs(5)),
            ..Options::default()
        };
        let (mut io, captured) = Io::captured("", tmp.clone(), std::collections::HashMap::new());
        let outcome = listen_loop(&account, &opts, &mut io, None, RETRY_INTERVAL).unwrap();
        api_thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        assert_eq!(outcome, ListenOutcome::Done);
        let out = String::from_utf8(captured.stdout.borrow().clone()).unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 1);
        let v: Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(v["itemId"], "card-target");
    }

    #[test]
    fn wait_one_with_item_catches_already_answered_card_without_replaying_old_ones() {
        let api_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();

        let api_thread = std::thread::spawn(move || {
            let mut delivery_calls = 0usize;
            while delivery_calls < 1 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                if first_line.starts_with("GET /cli/v1/needs-you/events") {
                    respond_ws_upgrade(&mut s, &req);
                } else if first_line.starts_with("GET /cli/v1/needs-you/deliveries") {
                    delivery_calls += 1;
                    let body = json!({
                        "items": [
                            {
                                "id": "01a26600-0000-7000-8000-000000000801",
                                "itemId": "card-stale",
                                "workspace": "-",
                                "state": "answered",
                                "questionKey": null,
                                "session": null
                            },
                            {
                                "id": "01a26600-0000-7000-8000-000000000802",
                                "itemId": "card-fast",
                                "workspace": "-",
                                "state": "answered",
                                "questionKey": null,
                                "session": null
                            }
                        ],
                        "next": null
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    s.write_all(resp.as_bytes()).unwrap();
                }
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-fast-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let account = seed_signed_in_account(&tmp, &format!("http://{api_addr}"));
        let opts = Options {
            item: Some("card-fast".into()),
            wait_one: true,
            timeout: Some(Duration::from_secs(5)),
            ..Options::default()
        };
        let (mut io, captured) = Io::captured("", tmp.clone(), std::collections::HashMap::new());
        let outcome = listen_loop(&account, &opts, &mut io, None, RETRY_INTERVAL).unwrap();
        api_thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        assert_eq!(outcome, ListenOutcome::Done);
        let out = String::from_utf8(captured.stdout.borrow().clone()).unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 1);
        let v: Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(v["itemId"], "card-fast");
    }

    /// The service's per-person connect budget (`connects`: 10 at most, one back every 30 s),
    /// with its `Retry-After` of the seconds until the next one.
    struct ConnectBudget {
        tokens: f64,
        at: f64,
    }

    impl ConnectBudget {
        fn spend(&mut self, now: f64) -> Result<(), Duration> {
            self.tokens = (self.tokens + (now - self.at) / 30.0).min(10.0);
            self.at = now;
            if self.tokens < 1.0 {
                return Err(Duration::from_secs(((1.0 - self.tokens) * 30.0).ceil() as u64));
            }
            self.tokens -= 1.0;
            Ok(())
        }
    }

    #[test]
    fn backoff_against_the_services_connect_budget_never_keeps_it_empty() {
        // Worst case: every connect that gets in is dropped at once, so the backoff never resets.
        let mut budget = ConnectBudget { tokens: 10.0, at: 0.0 };
        let mut backoff = Backoff::new();
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let (mut now, mut attempts, mut refused_late) = (0.0f64, 0usize, 0usize);
        let mut last_refused = false;
        while now < 3_600.0 {
            attempts += 1;
            let asked = budget.spend(now).err();
            if asked.is_some() {
                assert!(!last_refused, "refused twice running at {now}s: the wait was shorter than Retry-After");
                if now > 1_800.0 {
                    refused_late += 1;
                }
            }
            last_refused = asked.is_some();
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let pause = backoff.pause(asked, seed >> 11);
            if let Some(a) = asked {
                assert!(pause >= a, "paused {pause:?}, asked {a:?}");
            }
            assert!(pause <= BACKOFF_CAP.max(RETRY_AFTER_CAP));
            now += pause.as_secs_f64();
        }
        assert!(attempts <= 40, "{attempts} connects in an hour");
        assert_eq!(refused_late, 0, "the budget stayed empty past the first half hour");
        assert!(budget.spend(now).is_ok(), "the budget had not refilled after an hour");
    }

    #[test]
    fn backoff_jitters_within_the_upper_half_and_resets() {
        let mut b = Backoff::new();
        assert_eq!(b.pause(None, 0), Duration::from_millis(500));
        assert!(b.pause(None, 999_999) < Duration::from_secs(2));
        for _ in 0..20 {
            b.pause(None, 0);
        }
        assert_eq!(b.pause(None, 0), BACKOFF_CAP / 2);
        assert_eq!(b.pause(Some(Duration::from_secs(7_200)), 0), RETRY_AFTER_CAP);
        b.reset();
        assert_eq!(b.pause(Some(Duration::from_secs(10)), 500_000), Duration::from_secs(11));
    }

    #[test]
    fn retry_after_is_read_in_seconds_and_a_date_is_ignored() {
        assert_eq!(
            parse_retry_after("HTTP/1.1 429 Too Many Requests\r\nRetry-After: 17\r\nContent-Length: 0"),
            Some(Duration::from_secs(17))
        );
        assert_eq!(parse_retry_after("HTTP/1.1 429 x\r\nretry-after: Wed, 21 Oct 2026 07:28:00 GMT"), None);
        assert_eq!(parse_retry_after("HTTP/1.1 429 x\r\nContent-Length: 0"), None);
    }

    #[test]
    fn a_second_listener_for_the_same_sign_in_stops_before_any_request() {
        let tmp = std::env::temp_dir().join(format!("loop-listen-one-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        // Nothing listens on this port: a request would fail, not hang, and the test checks none is made.
        let account = seed_signed_in_account(&tmp, "http://127.0.0.1:9");
        let first = claim_listener(&account).expect("first listener");
        let err = claim_listener(&account).expect_err("second listener");
        assert!(err.contains("already listening for this sign-in"), "{err}");
        assert!(err.contains(&format!("process {}", std::process::id())), "{err}");
        drop(first);
        // Another test in this process may fork a child at this moment; until that child execs, it
        // holds a copy of the lock, so give the release a moment before calling it held.
        let start = std::time::Instant::now();
        let mut reclaimed = claim_listener(&account);
        while reclaimed.is_err() && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(20));
            reclaimed = claim_listener(&account);
        }
        assert!(reclaimed.is_ok(), "the lock outlived its listener");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn a_refused_connect_waits_out_retry_after() {
        let api_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();
        api_listener.set_nonblocking(true).unwrap();
        let connects = Arc::new(Mutex::new(Vec::<Instant>::new()));
        let connects_srv = connects.clone();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_srv = stop.clone();
        let api_thread = std::thread::spawn(move || {
            while !stop_srv.load(std::sync::atomic::Ordering::SeqCst) {
                let Ok((mut s, _)) = api_listener.accept() else {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                };
                let _ = s.set_nonblocking(false);
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                if req.starts_with("GET /cli/v1/needs-you/events") {
                    connects_srv.lock().unwrap().push(Instant::now());
                    let _ = s.write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 2\r\nContent-Length: 0\r\n\r\n");
                }
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-429-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let account = seed_signed_in_account(&tmp, &format!("http://{api_addr}"));
        let opts = Options { timeout: Some(Duration::from_millis(4_500)), ..Options::default() };
        let (mut io, captured) = Io::captured("", tmp.clone(), std::collections::HashMap::new());
        let outcome = listen_loop(&account, &opts, &mut io, None, RETRY_INTERVAL).unwrap();
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        api_thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        assert_eq!(outcome, ListenOutcome::TimedOut);
        let at = connects.lock().unwrap().clone();
        // At most 0 s, about 2 s and about 4 s: never sooner than the 2 s each refusal asked for.
        assert!((1..=3).contains(&at.len()), "{} connects", at.len());
        for w in at.windows(2) {
            assert!(w[1] - w[0] >= Duration::from_secs(2), "reconnected after {:?}", w[1] - w[0]);
        }
        assert!(String::from_utf8_lossy(&captured.stderr.borrow()).contains("asked this sign-in to slow down"));
    }

    #[test]
    fn wait_one_times_out_cleanly_when_no_matching_delivery_arrives() {
        let api_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();

        let api_thread = std::thread::spawn(move || {
            let mut delivery_calls = 0usize;
            let mut ws_handle = None;
            while delivery_calls < 1 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                if first_line.starts_with("GET /cli/v1/needs-you/events") {
                    respond_ws_upgrade(&mut s, &req);
                    ws_handle = Some(std::thread::spawn(move || {
                        let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                        let _ = read_client_frame(&mut s);
                        std::thread::sleep(Duration::from_millis(1200));
                    }));
                } else if first_line.starts_with("GET /cli/v1/needs-you/deliveries") {
                    delivery_calls += 1;
                    let body = json!({ "items": [], "next": null }).to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    s.write_all(resp.as_bytes()).unwrap();
                }
            }
            if let Some(h) = ws_handle {
                h.join().unwrap();
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-timeout-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let account = seed_signed_in_account(&tmp, &format!("http://{api_addr}"));
        let opts = Options {
            item: Some("card-never".into()),
            wait_one: true,
            timeout: Some(Duration::from_secs(1)),
            ..Options::default()
        };
        let (mut io, captured) = Io::captured("", tmp.clone(), std::collections::HashMap::new());
        let outcome = listen_loop(&account, &opts, &mut io, None, RETRY_INTERVAL).unwrap();
        api_thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        assert_eq!(outcome, ListenOutcome::TimedOut);
        assert!(captured.stdout.borrow().is_empty());
    }

    #[test]
    fn seed_cursor_failed_matched_item_is_retried_even_when_followed_by_unrelated_notice() {
        let api_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();

        let api_thread = std::thread::spawn(move || {
            let mut delivery_calls = 0usize;
            let mut ws_handle = None;
            while delivery_calls < 2 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                if first_line.starts_with("GET /cli/v1/needs-you/events") {
                    respond_ws_upgrade(&mut s, &req);
                    ws_handle = Some(std::thread::spawn(move || {
                        let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
                        let _ = read_client_frame(&mut s);
                        write_server_frame(&mut s, 0x1, b"pong");
                        std::thread::sleep(Duration::from_millis(600));
                    }));
                } else if first_line.starts_with("GET /cli/v1/needs-you/deliveries") {
                    delivery_calls += 1;
                    // On retry (call 2), cursor must NOT have advanced past the matched notice!
                    assert!(
                        !first_line.contains("after=01a26600-0000-7000-8000-000000000902"),
                        "cursor advanced past failed matched notice: {first_line}"
                    );
                    let body = json!({
                        "items": [
                            {
                                "id": "01a26600-0000-7000-8000-000000000901",
                                "itemId": "card-retry-seed",
                                "workspace": "-",
                                "state": "answered",
                                "questionKey": null,
                                "session": null
                            },
                            {
                                "id": "01a26600-0000-7000-8000-000000000902",
                                "itemId": "card-unrelated",
                                "workspace": "-",
                                "state": "answered",
                                "questionKey": null,
                                "session": null
                            }
                        ],
                        "next": null
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    s.write_all(resp.as_bytes()).unwrap();
                }
            }
            if let Some(h) = ws_handle {
                h.join().unwrap();
            }
        });

        let wake_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let wake_addr = wake_listener.local_addr().unwrap();
        let delivered_body: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let delivered_srv = delivered_body.clone();
        let wake_thread = std::thread::spawn(move || {
            for attempt in 0..2 {
                let (mut s, _) = wake_listener.accept().unwrap();
                let body = read_http_body(&mut s);
                if attempt == 0 {
                    // 400 fails immediately without internal retry, forcing a cursor-based redelivery.
                    let _ = s.write_all(
                        b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 4\r\n\r\nfail",
                    );
                } else {
                    *delivered_srv.lock().unwrap() = Some(body);
                    let _ = s.write_all(
                        b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\nok",
                    );
                }
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-seed-retry-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let account = seed_signed_in_account(&tmp, &format!("http://{api_addr}"));
        let opts = Options {
            item: Some("card-retry-seed".into()),
            wake: Some(Url::parse(&format!("http://{wake_addr}/wake")).unwrap()),
            wait_one: true,
            timeout: Some(Duration::from_secs(5)),
            ..Options::default()
        };
        let (mut io, _) = Io::captured("", tmp.clone(), std::collections::HashMap::new());
        let outcome =
            listen_loop(&account, &opts, &mut io, None, Duration::from_millis(50)).unwrap();
        api_thread.join().unwrap();
        wake_thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        assert_eq!(outcome, ListenOutcome::Done);
        let delivered = delivered_body
            .lock()
            .unwrap()
            .clone()
            .expect("retry wake did not deliver");
        let v: Value = serde_json::from_str(delivered.trim()).unwrap();
        assert_eq!(v["itemId"], "card-retry-seed");
    }

    #[test]
    fn wait_one_timeout_bounds_slow_deliveries_and_never_dispatches_late() {
        let api_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();

        let api_thread = std::thread::spawn(move || {
            let mut delivery_calls = 0usize;
            while delivery_calls < 1 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                if first_line.starts_with("GET /cli/v1/needs-you/events") {
                    respond_ws_upgrade(&mut s, &req);
                } else if first_line.starts_with("GET /cli/v1/needs-you/deliveries") {
                    delivery_calls += 1;
                    // Stall past the 1s --timeout before answering with a matching notice.
                    std::thread::sleep(Duration::from_millis(1600));
                    let body = json!({
                        "items": [{
                            "id": "01a26600-0000-7000-8000-000000000951",
                            "itemId": "card-late",
                            "workspace": "-",
                            "state": "answered",
                            "questionKey": null,
                            "session": null
                        }],
                        "next": null
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = s.write_all(resp.as_bytes());
                }
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-slow-http-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let account = seed_signed_in_account(&tmp, &format!("http://{api_addr}"));
        let opts = Options {
            item: Some("card-late".into()),
            wait_one: true,
            timeout: Some(Duration::from_secs(1)),
            ..Options::default()
        };
        let (mut io, captured) = Io::captured("", tmp.clone(), std::collections::HashMap::new());
        let start = Instant::now();
        let outcome = listen_loop(&account, &opts, &mut io, None, RETRY_INTERVAL).unwrap();
        let elapsed = start.elapsed();
        api_thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        assert_eq!(outcome, ListenOutcome::TimedOut);
        assert!(
            elapsed < Duration::from_millis(1500),
            "timed out too late: {elapsed:?}"
        );
        assert!(
            captured.stdout.borrow().is_empty(),
            "must not dispatch a notice after deadline"
        );
    }

    #[test]
    fn wait_one_timeout_kills_slow_exec_and_returns_timed_out() {
        let api_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();

        let api_thread = std::thread::spawn(move || {
            let mut delivery_calls = 0usize;
            while delivery_calls < 1 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                if first_line.starts_with("GET /cli/v1/needs-you/events") {
                    respond_ws_upgrade(&mut s, &req);
                } else if first_line.starts_with("GET /cli/v1/needs-you/deliveries") {
                    delivery_calls += 1;
                    let body = json!({
                        "items": [{
                            "id": "01a26600-0000-7000-8000-000000000961",
                            "itemId": "card-slow-exec",
                            "workspace": "-",
                            "state": "answered",
                            "questionKey": null,
                            "session": null
                        }],
                        "next": null
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = s.write_all(resp.as_bytes());
                }
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-slow-exec-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let pid_file = tmp.join("grandchild.pid");
        let account = seed_signed_in_account(&tmp, &format!("http://{api_addr}"));
        #[cfg(not(windows))]
        let slow_cmd = format!("sleep 10 & echo $! > '{}'; wait", pid_file.display());
        #[cfg(windows)]
        let slow_cmd = "ping -n 11 127.0.0.1 >nul".to_string();
        let opts = Options {
            item: Some("card-slow-exec".into()),
            exec: Some(slow_cmd),
            wait_one: true,
            timeout: Some(Duration::from_secs(1)),
            ..Options::default()
        };
        let (mut io, _) = Io::captured("", tmp.clone(), std::collections::HashMap::new());
        let start = Instant::now();
        let outcome = listen_loop(&account, &opts, &mut io, None, RETRY_INTERVAL).unwrap();
        let elapsed = start.elapsed();
        api_thread.join().unwrap();

        #[cfg(unix)]
        {
            fn is_process_running(pid: i32) -> bool {
                if unsafe { libc::kill(pid, 0) } != 0 {
                    return false;
                }
                #[cfg(target_os = "linux")]
                if let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) {
                    if let Some((_, tail)) = stat.rsplit_once(')') {
                        if matches!(tail.split_whitespace().next(), Some("Z" | "X")) {
                            return false;
                        }
                    }
                }
                #[cfg(not(target_os = "linux"))]
                if let Ok(out) = Command::new("ps")
                    .args(["-o", "state=", "-p", &pid.to_string()])
                    .output()
                {
                    let state = String::from_utf8_lossy(&out.stdout);
                    let trimmed = state.trim();
                    if trimmed.is_empty() || trimmed.starts_with('Z') {
                        return false;
                    }
                }
                true
            }

            let pid_str = std::fs::read_to_string(&pid_file).unwrap();
            let grandchild_pid: i32 = pid_str.trim().parse().unwrap();
            // Poll briefly until the SIGKILLed grandchild is no longer running (tolerates
            // unreaped zombies in containers whose PID 1 does not reap orphans).
            let mut running = true;
            for _ in 0..20 {
                if !is_process_running(grandchild_pid) {
                    running = false;
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(
                !running,
                "grandchild process {grandchild_pid} survived --timeout"
            );
        }
        let _ = std::fs::remove_dir_all(&tmp);

        assert_eq!(outcome, ListenOutcome::TimedOut);
        assert!(
            elapsed < Duration::from_millis(1600),
            "slow --exec outlasted --timeout: {elapsed:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn exec_reaper_kills_registered_process_group_on_interrupt() {
        use std::os::unix::process::ExitStatusExt;

        if let Ok(pid_file) = std::env::var("IMPECCABLE_TEST_REAPER_PID_FILE") {
            // Ensure SIGINT starts at SIG_DFL even if a CI harness inherited SIG_IGN.
            unsafe {
                libc::signal(libc::SIGINT, libc::SIG_DFL);
            }
            let notice = Notice {
                id: "01a26600-0000-7000-8000-000000000999".into(),
                item_id: "card-reaper".into(),
                workspace: "-".into(),
                state: "answered".into(),
                question_key: None,
                session: None,
            };
            let cmd = format!("sleep 10 & echo $! > '{pid_file}'; wait");
            let _ = run_exec(&cmd, &notice, "{}", None);
            return;
        }

        let tmp = std::env::temp_dir().join(format!("loop-listen-reaper-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let pid_file = tmp.join("grandchild.pid");
        let exe = std::env::current_exe().unwrap();
        let mut child = Command::new(exe)
            .args([
                "--exact",
                "loop_listen::tests::exec_reaper_kills_registered_process_group_on_interrupt",
            ])
            .env("IMPECCABLE_TEST_REAPER_PID_FILE", &pid_file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();

        // Wait until the grandchild inside run_exec(..., None) writes its PID.
        let mut grandchild_pid = None;
        for _ in 0..100 {
            if let Ok(s) = std::fs::read_to_string(&pid_file) {
                if let Ok(pid) = s.trim().parse::<i32>() {
                    grandchild_pid = Some(pid);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let grandchild_pid = grandchild_pid.expect("grandchild pid not written");

        // Send a real SIGINT to the child process and verify on_signal kills the exec group
        // and terminates the child with SIGINT.
        unsafe {
            libc::kill(child.id() as libc::pid_t, libc::SIGINT);
        }
        let status = child.wait().unwrap();
        assert_eq!(
            status.signal(),
            Some(libc::SIGINT),
            "expected child to exit via re-raised SIGINT, got {status:?}"
        );

        let mut running = true;
        for _ in 0..20 {
            let alive = if unsafe { libc::kill(grandchild_pid, 0) } != 0 {
                false
            } else {
                #[cfg(target_os = "linux")]
                {
                    std::fs::read_to_string(format!("/proc/{grandchild_pid}/stat"))
                        .ok()
                        .and_then(|s| s.rsplit_once(')').map(|(_, t)| t.to_string()))
                        .and_then(|t| t.split_whitespace().next().map(str::to_string))
                        .is_none_or(|st| !matches!(st.as_str(), "Z" | "X"))
                }
                #[cfg(not(target_os = "linux"))]
                {
                    Command::new("ps")
                        .args(["-o", "state=", "-p", &grandchild_pid.to_string()])
                        .output()
                        .ok()
                        .map(|o| {
                            let s = String::from_utf8_lossy(&o.stdout);
                            let t = s.trim();
                            !t.is_empty() && !t.starts_with('Z')
                        })
                        .unwrap_or(false)
                }
            };
            if !alive {
                running = false;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(
            !running,
            "grandchild process {grandchild_pid} survived SIGINT"
        );
    }

    fn write_fake_codex(dir: &std::path::Path, name: &str, unix_body: &str, win_body: &str) -> String {
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = win_body;
            let p = dir.join(format!("{name}.sh"));
            std::fs::write(&p, format!("#!/bin/sh\n{unix_body}\n")).unwrap();
            let mut perms = std::fs::metadata(&p).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&p, perms).unwrap();
            p.to_string_lossy().into_owned()
        }
        #[cfg(windows)]
        {
            let _ = unix_body;
            let p = dir.join(format!("{name}.cmd"));
            std::fs::write(&p, format!("@echo off\r\n{win_body}\r\n")).unwrap();
            p.to_string_lossy().into_owned()
        }
    }

    #[test]
    fn parse_and_resolve_wake_codex_options() {
        let opts = parse_args(&["--wake-codex".into()]).unwrap();
        assert!(opts.wake_codex);
        assert_eq!(opts.codex_thread, None);

        // Without --codex-thread or CODEX_THREAD_ID, resolve fails cleanly.
        let empty_env = HashMap::new();
        assert!(resolve_codex_wake(&opts, &empty_env).is_err());

        // run() surfaces the missing-thread error with exit 1 and no network.
        let (mut io, cap) = Io::captured("", std::env::temp_dir(), HashMap::new());
        assert_eq!(run(&["--wake-codex".into()], &mut io), 1);
        assert!(String::from_utf8_lossy(&cap.stderr.borrow()).contains("CODEX_THREAD_ID"));

        // Env fallback reads CODEX_THREAD_ID and IMPECCABLE_CODEX_BIN.
        let mut env = HashMap::new();
        env.insert("CODEX_THREAD_ID".into(), "019d8f4a-1234-7000-8000-000000000001".into());
        env.insert("IMPECCABLE_CODEX_BIN".into(), "/custom/codex".into());
        let resolved = resolve_codex_wake(&opts, &env).unwrap().unwrap();
        assert_eq!(resolved.thread, "019d8f4a-1234-7000-8000-000000000001");
        assert_eq!(resolved.bin, "/custom/codex");

        // --codex-thread implies --wake-codex and overrides CODEX_THREAD_ID.
        let opts2 = parse_args(&["--codex-thread".into(), "explicit-thread".into()]).unwrap();
        assert!(opts2.wake_codex);
        let resolved2 = resolve_codex_wake(&opts2, &env).unwrap().unwrap();
        assert_eq!(resolved2.thread, "explicit-thread");

        // Rejects bad values and duplicates.
        assert!(parse_args(&["--codex-thread".into(), "--remote".into()]).is_err());
        assert!(parse_args(&["--codex-thread".into(), "".into()]).is_err());
        assert!(parse_args(&["--codex-thread".into(), "bad\nthread".into()]).is_err());
        assert!(parse_args(&["--codex-thread".into(), "a".repeat(81)]).is_err());
        assert!(parse_args(&[
            "--codex-thread".into(),
            "one".into(),
            "--codex-thread".into(),
            "two".into(),
        ])
        .is_err());

        let mut bad_env = HashMap::new();
        bad_env.insert("CODEX_THREAD_ID".into(), "--bad".into());
        assert!(resolve_codex_wake(&opts, &bad_env).is_err());
    }

    #[test]
    fn wait_one_wake_codex_invokes_codex_queue_with_env_thread_id() {
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();

        let api_thread = std::thread::spawn(move || {
            let mut delivery_calls = 0usize;
            while delivery_calls < 1 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                if first_line.starts_with("GET /cli/v1/needs-you/events") {
                    respond_ws_upgrade(&mut s, &req);
                } else if first_line.starts_with("GET /cli/v1/needs-you/deliveries") {
                    delivery_calls += 1;
                    let body = json!({
                        "items": [{
                            "id": "01a26600-0000-7000-8000-000000000971",
                            "itemId": "card-codex-1",
                            "workspace": "-",
                            "state": "answered",
                            "questionKey": null,
                            "session": null
                        }],
                        "next": null
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = s.write_all(resp.as_bytes());
                }
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-codex-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let log_file = tmp.join("codex-args.log");
        let fake_codex = write_fake_codex(
            &tmp,
            "fake-codex",
            &format!(
                "printf '%s|%s|%s|%s|%s|%s\\n' \"$1\" \"$2\" \"$3\" \"$4\" \"$5\" \"$IMPECCABLE_CARD_ID\" >> '{}'",
                log_file.display()
            ),
            &format!(
                "echo %~1^|%~2^|%~3^|%~4^|%~5^|%IMPECCABLE_CARD_ID%>>\"{}\"",
                log_file.display()
            ),
        );
        let account = seed_signed_in_account(&tmp, &format!("http://{api_addr}"));
        let mut env = HashMap::new();
        env.insert("CODEX_THREAD_ID".into(), "019d8f4a-1234-7000-8000-000000000042".into());
        env.insert("IMPECCABLE_CODEX_BIN".into(), fake_codex);

        let mut opts = parse_args(&[
            "--wait-one".into(),
            "--item".into(),
            "card-codex-1".into(),
            "--wake-codex".into(),
        ])
        .unwrap();
        opts.codex_wake = resolve_codex_wake(&opts, &env).unwrap();

        let (mut io, captured) = Io::captured("", tmp.clone(), env);
        let outcome = listen_loop(&account, &opts, &mut io, None, RETRY_INTERVAL).unwrap();
        api_thread.join().unwrap();

        let logged = std::fs::read_to_string(&log_file).unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        assert_eq!(outcome, ListenOutcome::Done);
        assert!(
            captured.stdout.borrow().is_empty(),
            "stdout must stay empty when --wake-codex is configured"
        );
        assert_eq!(
            logged.trim(),
            format!("queue|--thread|019d8f4a-1234-7000-8000-000000000042|--message|{CODEX_WAKE_MESSAGE}|card-codex-1")
        );
    }

    #[test]
    fn wake_codex_partial_failure_retries_only_codex() {
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();
        let wake_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let wake_addr = wake_listener.local_addr().unwrap();

        let wake_calls = Arc::new(AtomicUsize::new(0));
        let wake_calls_srv = wake_calls.clone();
        let wake_thread = std::thread::spawn(move || {
            let (mut s, _) = wake_listener.accept().unwrap();
            let _ = read_http_body(&mut s);
            wake_calls_srv.fetch_add(1, Ordering::SeqCst);
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\nok");
        });

        let api_thread = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf).unwrap();
                let body = json!({
                    "items": [{
                        "id": "01a26600-0000-7000-8000-000000000972",
                        "itemId": "card-codex-partial",
                        "workspace": "-",
                        "state": "answered",
                        "questionKey": null,
                        "session": null
                    }],
                    "next": null
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                s.write_all(resp.as_bytes()).unwrap();
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-codex-partial-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let marker = tmp.join("failed-once");
        let log_file = tmp.join("codex-retry.log");
        let fake_codex = write_fake_codex(
            &tmp,
            "fake-codex-flaky",
            &format!(
                "if [ -f '{}' ]; then echo \"$3\" >> '{}'; exit 0; fi\ntouch '{}'\nexit 1",
                marker.display(),
                log_file.display(),
                marker.display()
            ),
            &format!(
                "if exist \"{}\" (\r\n  echo %~3>>\"{}\"\r\n  exit /b 0\r\n)\r\necho 1>\"{}\"\r\nexit /b 1",
                marker.display(),
                log_file.display(),
                marker.display()
            ),
        );

        let account = seed_signed_in_account(&tmp, &format!("http://{api_addr}"));
        let opts = Options {
            wake: Some(Url::parse(&format!("http://{wake_addr}/wake")).unwrap()),
            wake_codex: true,
            codex_thread: Some("thread-retry".into()),
            codex_wake: Some(CodexWake {
                bin: fake_codex,
                thread: "thread-retry".into(),
            }),
            once: true,
            ..Options::default()
        };
        let mut tracker = DeliveryTracker::default();
        let (mut io, _) = Io::captured("", tmp.clone(), HashMap::new());

        // Drain 1: --wake succeeds, --wake-codex fails. Only codex remains pending.
        assert!(drain_deliveries(&account, &opts, &mut tracker, None, MAX_DRAIN_PAGES, None, &mut io).is_err());
        assert_eq!(
            tracker.targets_for("01a26600-0000-7000-8000-000000000972", TargetMask::from_opts(&opts)),
            TargetMask { wake: false, exec: false, codex: true }
        );

        // Drain 2: retries ONLY --wake-codex; --wake is NOT called again.
        assert_eq!(
            drain_deliveries(&account, &opts, &mut tracker, None, MAX_DRAIN_PAGES, None, &mut io).unwrap(),
            1
        );
        api_thread.join().unwrap();
        wake_thread.join().unwrap();

        let logged = std::fs::read_to_string(&log_file).unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        assert_eq!(wake_calls.load(Ordering::SeqCst), 1);
        assert_eq!(logged.trim(), "thread-retry");
        assert_eq!(tracker.cursor.as_deref(), Some("01a26600-0000-7000-8000-000000000972"));
    }

    #[test]
    fn wait_one_timeout_kills_slow_codex_wake_and_returns_timed_out() {
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();

        let api_thread = std::thread::spawn(move || {
            let mut delivery_calls = 0usize;
            while delivery_calls < 1 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                if first_line.starts_with("GET /cli/v1/needs-you/events") {
                    respond_ws_upgrade(&mut s, &req);
                } else if first_line.starts_with("GET /cli/v1/needs-you/deliveries") {
                    delivery_calls += 1;
                    let body = json!({
                        "items": [{
                            "id": "01a26600-0000-7000-8000-000000000973",
                            "itemId": "card-codex-slow",
                            "workspace": "-",
                            "state": "answered",
                            "questionKey": null,
                            "session": null
                        }],
                        "next": null
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = s.write_all(resp.as_bytes());
                }
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-codex-slow-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let fake_codex = write_fake_codex(
            &tmp,
            "fake-codex-slow",
            "sleep 10",
            "ping -n 11 127.0.0.1 >nul",
        );
        let account = seed_signed_in_account(&tmp, &format!("http://{api_addr}"));
        let opts = Options {
            item: Some("card-codex-slow".into()),
            wake_codex: true,
            codex_thread: Some("thread-slow".into()),
            codex_wake: Some(CodexWake {
                bin: fake_codex,
                thread: "thread-slow".into(),
            }),
            wait_one: true,
            timeout: Some(Duration::from_secs(1)),
            ..Options::default()
        };
        let (mut io, _) = Io::captured("", tmp.clone(), HashMap::new());
        let start = Instant::now();
        let outcome = listen_loop(&account, &opts, &mut io, None, RETRY_INTERVAL).unwrap();
        let elapsed = start.elapsed();
        api_thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        assert_eq!(outcome, ListenOutcome::TimedOut);
        assert!(
            elapsed < Duration::from_millis(1600),
            "slow --wake-codex outlasted --timeout: {elapsed:?}"
        );
    }
}
