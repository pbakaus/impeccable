//! This session's claim on its Loop inbox (REN-2503): the driver around [`crate::lease::Lease`]. The server is the only
//! authority over who holds an inbox; this process claims it under the CLI's own sign-in, renews it without model
//! turns, records receipt of the deliveries it hands the agent, and releases it when the session ends.
//!
//! - **Which session:** the harness that started this process and the harness's own session id, from Loop's hook
//!   record naming that process by pid and start time. No record, no claim.
//! - **Handles:** a random instance handle that lives only in this process's memory, and the installation handle kept
//!   once in `<IMPECCABLE_HOME>/installation`. Neither reaches a tool's arguments or results, so a model can't pass or
//!   forge one. Calls to `/mcp` carry the instance as `Impeccable-Instance` while the claim is held.
//! - **Rebind:** `<IMPECCABLE_HOME>/claims/<hash>.json` keeps the inbox's name and the claim that wrote it, so an MCP restarted in the same
//!   harness session claims the same inbox before the agent names itself.
//! - **Switch:** read once from the service's metadata when the session starts. Off, nothing is sent or written.
//! - **Wake proof:** Loop's `claims/<hash>.json` names the claim Loop may wake, checked against Loop's own sign-in.
//!
//! One thread runs the machine and carries out its actions in order; everyone else sends it events. Requests to the
//! door run on short threads of their own and come back as events, so nothing waits on the network while it decides.
use crate::lease::{Action, Answer, Event, Grant, Lease, Ms, Req, LEASE_FALLBACK};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// The server takes at most this many delivery ids in one receipt.
const RECEIPT_MAX: usize = 100;
/// Loop's own records and proofs are small; anything larger isn't one.
#[cfg(unix)]
const RECORD_MAX: u64 = 4096;
/// How often the machine is woken with nothing else to do.
const TICK: Duration = Duration::from_secs(1);
/// How long a session start waits before reading an unreachable switch again.
const SWITCH_RETRY: Duration = Duration::from_secs(30);
/// The longest a request to the door waits, and the shortest: within that, a sixth of the lease, so a hung request
/// leaves time to try again before the lease runs out.
const DOOR_MAX: Duration = Duration::from_secs(10);
const DOOR_MIN: Duration = Duration::from_secs(1);

/// `POST /cli/v1/needs-you/claims` under the CLI's own sign-in.
pub trait Door: Send + Sync {
    /// The door's JSON on success; otherwise what the refusal means (`Missing`, `Conflict`, `Lapsed`, `Rejected` or
    /// `Failed`). Gives up after `deadline`.
    fn post(&self, body: &Value, deadline: Duration) -> Result<Value, Answer>;
    /// The account service's issuer origin, as Loop's sign-in names it.
    fn issuer(&self) -> Option<String>;
    /// Whether the service has claims on: Some(on), or None when its metadata couldn't be read.
    fn switch(&self) -> Option<bool>;
}

/// Who this session is and where its files go, found once when it starts.
#[derive(Clone, Debug)]
pub struct Place {
    /// Loop's name for the harness: claude, codex, cursor, copilot, opencode or antigravity.
    pub harness: &'static str,
    /// The harness's own session id.
    pub session: String,
    /// This folder's project key (64 hex), or empty.
    pub project: String,
    pub branch: Option<String>,
    pub folder: Option<String>,
    /// The installation handle, or None to make (or read) it in `home` once the switch is on: while claims are off,
    /// nothing is written.
    pub installation: Option<String>,
    /// `<IMPECCABLE_HOME>`.
    pub home: PathBuf,
    /// Loop's wake proof, and this session's rebind file.
    pub proof: PathBuf,
    pub rebind: PathBuf,
    /// The inbox's name when it's already known: the harness's, or the rebind file's.
    pub name: Option<String>,
}

enum In {
    Event(Event),
    /// Deliveries handed to the agent.
    Received(Vec<String>),
}

struct Shared {
    /// The session is still being found, or its switch read for the first time.
    finding: bool,
    /// How many messages the driver has taken in.
    seen: u64,
    lease: Option<Lease>,
    /// The line the agent is told with its next Needs-you reply.
    note: Option<String>,
}

/// One session's claim. Dropping it, or [`Claims::stop`], ends it.
pub struct Claims {
    tx: Mutex<mpsc::Sender<In>>,
    /// How many messages were sent to the driver.
    sent: std::sync::atomic::AtomicU64,
    shared: Arc<Mutex<Shared>>,
    instance: String,
    done: Mutex<Option<mpsc::Receiver<()>>>,
}

fn lock(shared: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(|p| p.into_inner())
}

fn now() -> Ms {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as Ms)
}

impl Claims {
    /// Starts finding this session with `find` on the driver thread: a process list, Loop's record, git, the
    /// installation handle and the service's switch never hold up the agent. Named calls made meanwhile wait in turn.
    pub fn start(door: Arc<dyn Door>, find: impl FnOnce() -> Option<Place> + Send + 'static) -> Option<Claims> {
        let instance = random_handle()?;
        let (tx, rx) = mpsc::channel();
        let (finished, done) = mpsc::channel();
        let shared = Arc::new(Mutex::new(Shared { finding: true, seen: 0, lease: None, note: None }));
        let driver = Driver { door, shared: shared.clone(), instance: instance.clone(), tx: tx.clone(), rx };
        std::thread::spawn(move || {
            driver.run(find);
            let _ = finished.send(());
        });
        Some(Claims { tx: Mutex::new(tx), sent: 0.into(), shared, instance, done: Mutex::new(Some(done)) })
    }

    /// Sends `msg`; the number it was sent as.
    fn send(&self, msg: In) -> u64 {
        let tx = self.tx.lock().unwrap_or_else(|p| p.into_inner());
        let _ = tx.send(msg);
        self.sent.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
    }

    /// A Needs-you call named the session: the inbox takes that name if it has none yet.
    pub fn named(&self, from: &str) {
        let name: String = from.trim().to_string();
        if !name.is_empty() && name.chars().count() <= 40 && !name.chars().any(char::is_control) {
            self.send(In::Event(Event::Named(name)));
        }
    }

    /// Any Needs-you call: a claim that isn't held is tried now rather than at the next tick, and a session that lost
    /// its inbox tries again once a lease has passed. Returns the ticket to [`Claims::settle`] on.
    pub fn called(&self) -> u64 {
        self.send(In::Event(Event::Call))
    }

    /// Waits, at most `wait`, until the driver has taken in `ticket` and no claim is out: the call that names the
    /// session goes to the service holding its inbox, with its instance, rather than racing the claim.
    pub fn settle(&self, ticket: u64, wait: Duration) {
        let until = std::time::Instant::now() + wait;
        while std::time::Instant::now() < until {
            {
                let s = lock(&self.shared);
                if !s.finding && s.lease.as_ref().is_none_or(|l| s.seen >= ticket && !l.claiming()) {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The agent was handed these deliveries (its reply is written and flushed).
    pub fn received(&self, deliveries: Vec<String>) {
        if !deliveries.is_empty() {
            self.send(In::Received(deliveries));
        }
    }

    /// The instance handle to send as `Impeccable-Instance`, while the claim is held and inside its lease.
    pub fn instance(&self) -> Option<String> {
        let s = lock(&self.shared);
        s.lease.as_ref().and_then(|l| l.held(now())).map(|_| self.instance.clone())
    }

    /// The line to add to the next Needs-you reply, once.
    pub fn take_note(&self) -> Option<String> {
        lock(&self.shared).note.take()
    }

    /// The session ended: release the claim, waiting for the server to confirm as long as a claim in flight and its
    /// release can take.
    pub fn stop(&self) {
        let lease = lock(&self.shared).lease.as_ref().map_or(LEASE_FALLBACK, Lease::lease);
        let wait = door_deadline(lease) * 2 + Duration::from_secs(1);
        self.send(In::Event(Event::Stop));
        if let Some(done) = self.done.lock().unwrap_or_else(|p| p.into_inner()).take() {
            let _ = done.recv_timeout(wait);
        }
    }
}

impl Drop for Claims {
    fn drop(&mut self) {
        self.send(In::Event(Event::Stop));
    }
}

struct Driver {
    door: Arc<dyn Door>,
    shared: Arc<Mutex<Shared>>,
    instance: String,
    tx: mpsc::Sender<In>,
    rx: mpsc::Receiver<In>,
}

impl Driver {
    fn run(self, find: impl FnOnce() -> Option<Place>) {
        let found = find();
        let mut place = match found {
            Some(p) => p,
            None => {
                lock(&self.shared).finding = false;
                return;
            }
        };
        // Events that came while the session was being found, kept in order.
        let mut early = Vec::new();
        loop {
            let on = self.door.switch();
            // On, the session is still being found until its lease exists; otherwise calls stop waiting for it.
            if on != Some(true) {
                lock(&self.shared).finding = false;
            }
            match on {
                Some(true) => break,
                Some(false) => return,
                // Unreachable: read again shortly, and a session that ends meanwhile just ends.
                None => {
                    let until = std::time::Instant::now() + SWITCH_RETRY;
                    while let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
                        match self.rx.recv_timeout(left) {
                            Ok(In::Event(Event::Stop)) | Err(RecvTimeoutError::Disconnected) => return,
                            Ok(msg) => early.push(msg),
                            Err(RecvTimeoutError::Timeout) => break,
                        }
                    }
                }
            }
        }
        if place.installation.is_none() {
            place.installation = installation(&place.home);
        }
        if place.installation.is_none() {
            lock(&self.shared).finding = false;
            return;
        }
        let seed = u64::from_str_radix(&self.instance[..16], 16).unwrap_or(1);
        {
            let mut s = lock(&self.shared);
            s.lease = Some(Lease::new(place.name.clone(), seed));
            s.finding = false;
        }
        // Claimed at once when the inbox already has a name.
        // Only what callers sent counts toward `seen`, which their tickets are measured against: the door's answers and
        // receipt refusals the driver posts to itself never do.
        let counts = |m: &In| u64::from(!matches!(m, In::Event(Event::Answer { .. } | Event::Receipt { .. })));
        let mut queued = std::iter::once((In::Event(Event::Tick), 0)).chain(early.into_iter().map(|m| {
            let n = counts(&m);
            (m, n)
        }));
        loop {
            let (msg, counted) = match queued.next() {
                Some(m) => m,
                None => match self.rx.recv_timeout(TICK) {
                    Ok(m) => {
                        let n = counts(&m);
                        (m, n)
                    }
                    Err(RecvTimeoutError::Timeout) => (In::Event(Event::Tick), 0),
                    Err(RecvTimeoutError::Disconnected) => (In::Event(Event::Stop), 0),
                },
            };
            let event = match msg {
                In::Event(e) => e,
                In::Received(ids) => {
                    lock(&self.shared).seen += counted;
                    self.receipt(ids);
                    continue;
                }
            };
            let actions = {
                let mut s = lock(&self.shared);
                s.seen += counted;
                let Some(lease) = s.lease.as_mut() else { return };
                lease.on(now(), event)
            };
            for action in actions {
                self.act(&place, action);
            }
            if lock(&self.shared).lease.as_ref().is_some_and(Lease::stopped) {
                return;
            }
        }
    }

    fn act(&self, place: &Place, action: Action) {
        match action {
            Action::Send { seq, req } => {
                let body = self.body(place, &req);
                let deadline = self.deadline();
                let (door, tx) = (self.door.clone(), self.tx.clone());
                std::thread::spawn(move || {
                    let answer = match within(door, body, deadline) {
                        Ok(v) if matches!(req, Req::Claim { .. }) => granted(&v),
                        Ok(v) => Answer::Done { lease: lease_ms(&v) },
                        Err(a) => a,
                    };
                    let _ = tx.send(In::Event(Event::Answer { seq, answer }));
                });
            }
            Action::WriteProof(grant) => {
                let (Some(user), Some(issuer)) = (grant.user.clone(), self.door.issuer()) else { return };
                let proof = json!({ "harness": place.harness, "session": place.session, "claimId": grant.claim,
                    "generation": grant.generation, "userId": user, "issuer": issuer });
                write_private(&place.proof, proof.to_string().as_bytes());
            }
            // Only this claim's proof: another session's newer claim stays Loop's to wake.
            Action::RemoveProof { claim } => {
                if read_private(&place.proof).is_some_and(|p| p["claimId"].as_str() == Some(claim.as_str())) {
                    let _ = std::fs::remove_file(&place.proof);
                }
            }
            Action::WriteRebind { name, claim } => {
                write_private(&place.rebind, json!({ "name": name, "claim": claim }).to_string().as_bytes());
            }
            // Only this claim's: a session that took the inbox over since keeps its own.
            Action::RemoveRebind { claim } => {
                if read_private(&place.rebind).is_some_and(|r| r["claim"].as_str() == Some(claim.as_str())) {
                    let _ = std::fs::remove_file(&place.rebind);
                }
            }
            Action::Tell(line) => lock(&self.shared).note = Some(line),
        }
    }

    fn deadline(&self) -> Duration {
        door_deadline(lock(&self.shared).lease.as_ref().map_or(LEASE_FALLBACK, Lease::lease))
    }

    fn body(&self, place: &Place, req: &Req) -> Value {
        match req {
            Req::Claim { name } => {
                let mut context = json!({ "harness": place.harness });
                if let Some(b) = &place.branch {
                    context["branch"] = json!(b);
                }
                if let Some(f) = &place.folder {
                    context["folder"] = json!(f);
                }
                json!({ "action": "claim", "instance": self.instance, "installation": place.installation.as_deref().unwrap_or_default(), "name": name,
                    "project": place.project, "session": place.session, "context": context })
            }
            Req::Renew { claim, generation } => {
                json!({ "action": "renew", "claim": claim, "generation": generation, "instance": self.instance })
            }
            Req::Release { claim, generation } => {
                json!({ "action": "release", "claim": claim, "generation": generation, "instance": self.instance })
            }
        }
    }

    /// Receipts for the claim held now; a refusal comes back to the machine as an event.
    fn receipt(&self, ids: Vec<String>) {
        let Some(grant) = lock(&self.shared).lease.as_ref().and_then(|l| l.held(now()).cloned()) else { return };
        let deadline = self.deadline();
        let (door, tx, instance) = (self.door.clone(), self.tx.clone(), self.instance.clone());
        std::thread::spawn(move || {
            for chunk in ids.chunks(RECEIPT_MAX) {
                let body = json!({ "action": "receipt", "claim": grant.claim, "generation": grant.generation,
                    "instance": instance, "deliveries": chunk });
                if let Err(answer @ (Answer::Lapsed | Answer::Conflict | Answer::Missing)) = within(door.clone(), body, deadline) {
                    let _ = tx.send(In::Event(Event::Receipt { claim: grant.claim.clone(), answer }));
                    return;
                }
            }
        });
    }
}

/// The door's answer within `deadline`, all of it: a sign-in refresh waiting on the machine's lock counts too. Past it
/// the request is a passing failure, and its late answer is never heard.
fn within(door: Arc<dyn Door>, body: Value, deadline: Duration) -> Result<Value, Answer> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(door.post(&body, deadline));
    });
    rx.recv_timeout(deadline + Duration::from_millis(250)).unwrap_or(Err(Answer::Failed))
}

fn door_deadline(lease: Ms) -> Duration {
    (Duration::from_millis(lease) / 6).clamp(DOOR_MIN, DOOR_MAX)
}

/// A claim's answer as a grant; one the machine can't use is a passing failure.
fn granted(v: &Value) -> Answer {
    let generation = match &v["generation"] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return Answer::Failed,
    };
    let Some(claim) = v["claim"].as_str() else { return Answer::Failed };
    Answer::Granted(Grant {
        claim: claim.to_string(),
        generation,
        user: v["userId"].as_str().map(str::to_string),
        lease: lease_ms(v).unwrap_or(LEASE_FALLBACK),
    })
}

/// The lease the server names, at least 3 s.
fn lease_ms(v: &Value) -> Option<Ms> {
    v["leaseSeconds"].as_u64().filter(|s| *s >= 3).map(|s| s * 1000)
}

/// The harness process this session runs in.
#[derive(Clone, Debug, PartialEq)]
pub struct Harness {
    pub name: &'static str,
    pub pid: u32,
    /// Its start as seconds and microseconds since the epoch, where the system gives them (macOS).
    pub started: Option<(u64, u64)>,
    /// Its start as `ps -o lstart` prints it here (local time).
    pub lstart: String,
    /// The session's name the harness was started with (`claude --name …`).
    pub session_name: Option<String>,
}

/// Loop's harness name for presence's.
pub fn loop_harness(presence_name: &str) -> Option<&'static str> {
    match presence_name {
        "claude-code" => Some("claude"),
        "codex" => Some("codex"),
        "cursor" => Some("cursor"),
        "copilot" => Some("copilot"),
        "opencode" => Some("opencode"),
        "antigravity" => Some("antigravity"),
        _ => None,
    }
}

/// Loop's state folder: `~/Library/Application Support/Impeccable Reviews/Loop`.
pub fn loop_root(env: &HashMap<String, String>) -> Option<PathBuf> {
    let home = env.get("HOME").filter(|h| h.starts_with('/'))?;
    Some(Path::new(home).join("Library/Application Support/Impeccable Reviews/Loop"))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The lowercase SHA-256 of `harness + session`, no separator: the proof's and the rebind file's name.
pub fn session_hash(harness: &str, session: &str) -> String {
    hex(&Sha256::digest(format!("{harness}{session}").as_bytes()))
}

fn canonical_uuid(s: &str) -> bool {
    s.len() == 36
        && s.char_indices().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == '-' } else { c.is_ascii_digit() || ('a'..='f').contains(&c) })
}

/// A regular file of ours (owned by this user, nobody else's to read or write), at most 4 KiB, as JSON.
#[cfg(unix)]
fn read_private(path: &Path) -> Option<Value> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path).ok()?;
    let mine = meta.uid() == unsafe { libc::getuid() };
    if !meta.file_type().is_file() || !mine || meta.mode() & 0o077 != 0 || meta.len() > RECORD_MAX {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}
#[cfg(not(unix))]
fn read_private(_path: &Path) -> Option<Value> {
    None
}

fn words(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether Loop's hook record names `harness`'s process: its pid, and its start to the microsecond where the record
/// has one, else its `ps` start text exactly (spacing aside).
pub fn record_matches(record: &Value, harness: &Harness) -> bool {
    if record["pid"].as_u64() != Some(u64::from(harness.pid)) {
        return false;
    }
    if record.get("startSec").is_some() || record.get("startUsec").is_some() {
        return match (record["startSec"].as_u64(), record["startUsec"].as_u64(), harness.started) {
            (Some(sec), Some(usec), Some(started)) => (sec, usec) == started,
            _ => false,
        };
    }
    record["start"].as_str().is_some_and(|s| !s.trim().is_empty() && words(s) == words(&harness.lstart))
}

/// The harness's own session id: the one Loop hook record under `root` that names its process.
pub fn harness_session(root: &Path, harness: &Harness) -> Option<String> {
    let prefix = format!("{}-", harness.name);
    let mut found = None;
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let file = entry.file_name();
        let Some(session) = file.to_str().and_then(|f| f.strip_prefix(&prefix)).and_then(|f| f.strip_suffix(".json")) else { continue };
        if !canonical_uuid(session) {
            continue;
        }
        let Some(record) = read_private(&entry.path()) else { continue };
        if record_matches(&record, harness) {
            // Two records naming one process can't be told apart: neither is used.
            if found.is_some() {
                return None;
            }
            found = Some(session.to_string());
        }
    }
    found
}

/// A random handle of 32 hex characters, from the system's random source.
fn random_handle() -> Option<String> {
    use std::io::Read;
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom").ok()?.read_exact(&mut bytes).ok()?;
    Some(hex(&bytes))
}

fn handle_ok(h: &str) -> bool {
    (16..=64).contains(&h.len()) && h.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Write `bytes` to `path` as a private file: staged beside it (never through a link) and renamed into place.
#[cfg(unix)]
fn write_private(path: &Path, bytes: &[u8]) -> bool {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let Some(dir) = path.parent() else { return false };
    if std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).is_err()
        || !std::fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_dir())
    {
        return false;
    }
    let Some(staged) = random_handle().map(|r| dir.join(format!(".{r}.new"))) else { return false };
    let wrote = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&staged)
        .and_then(|mut f| f.write_all(bytes));
    if wrote.is_err() || std::fs::rename(&staged, path).is_err() {
        let _ = std::fs::remove_file(&staged);
        return false;
    }
    true
}
#[cfg(not(unix))]
fn write_private(_path: &Path, _bytes: &[u8]) -> bool {
    false
}

/// A new 0600 file at `path`, written only when nothing is there yet.
#[cfg(unix)]
fn create_private(path: &Path, bytes: &[u8]) -> bool {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let Some(dir) = path.parent() else { return false };
    if std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).is_err() {
        return false;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .and_then(|mut f| f.write_all(bytes))
        .is_ok()
}
#[cfg(not(unix))]
fn create_private(_path: &Path, _bytes: &[u8]) -> bool {
    false
}

/// The installation's handle: made once and kept in `<IMPECCABLE_HOME>/installation`.
pub fn installation(home: &Path) -> Option<String> {
    let path = home.join("installation");
    if let Ok(text) = std::fs::read_to_string(&path) {
        let text = text.trim();
        if handle_ok(text) {
            return Some(text.to_string());
        }
    }
    // Made with create_new on the file itself, so two processes starting together agree: the loser reads the
    // winner's handle.
    let made = random_handle()?;
    for _ in 0..20 {
        if create_private(&path, made.as_bytes()) {
            return Some(made);
        }
        if let Some(text) = std::fs::read_to_string(&path).ok().map(|t| t.trim().to_string()).filter(|t| handle_ok(t)) {
            return Some(text);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // Still no handle there: a write that was cut off (or a file someone emptied) left it, not a process writing now.
    // Replaced whole, so it can't keep every later start from claiming.
    write_private(&path, made.as_bytes()).then_some(made)
}

/// The delivery ids a `needs_you.answer` result hands the agent: each item's `delivery`, in the structured result or
/// its JSON text.
pub fn deliveries(result: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut take = |v: &Value| {
        for item in v["items"].as_array().into_iter().flatten() {
            if let Some(d) = item["delivery"].as_str().filter(|d| canonical_uuid(d)) {
                if !out.iter().any(|o| o == d) {
                    out.push(d.to_string());
                }
            }
        }
    };
    take(&result["structuredContent"]);
    for part in result["content"].as_array().into_iter().flatten() {
        if let Some(v) = part["text"].as_str().and_then(|t| serde_json::from_str::<Value>(t).ok()) {
            take(&v);
        }
    }
    out
}

/// This session's place: its harness from one process list and the Loop record naming it. The repository is read
/// (git, under the critiques' deadline) only once that record is found.
#[cfg(unix)]
pub fn find(env: &HashMap<String, String>, cwd: &Path) -> Option<Place> {
    let harness = this_harness(&crate::presence::snapshot())?;
    let root = loop_root(env)?;
    let session = harness_session(&root, &harness)?;
    let home = impeccable_account::config::impeccable_home(env)?;
    let hash = session_hash(harness.name, &session);
    let rebind = home.join("claims").join(format!("{hash}.json"));
    let earlier = read_private(&rebind).and_then(|r| r["name"].as_str().map(str::to_string));
    let (project, branch) = impeccable_account::repo::repo_key_and_branch(&cwd.display().to_string(), env).unwrap_or_default();
    Some(Place {
        harness: harness.name,
        session,
        project: if project.len() == 64 && project.bytes().all(|b| b.is_ascii_hexdigit()) { project } else { String::new() },
        branch,
        folder: cwd.file_name().and_then(|f| f.to_str()).map(str::to_string),
        installation: None,
        home,
        proof: root.join("claims").join(format!("{hash}.json")),
        rebind,
        name: harness.session_name.clone().or(earlier),
    })
}
#[cfg(not(unix))]
pub fn find(_env: &HashMap<String, String>, _cwd: &Path) -> Option<Place> {
    None
}

/// The current harness and its active Loop session UUID, when Loop's hook record matches this process.
#[cfg(unix)]
pub fn current_session(env: &HashMap<String, String>) -> Option<(&'static str, String)> {
    let harness = this_harness(&crate::presence::snapshot())?;
    let root = loop_root(env)?;
    let session = harness_session(&root, &harness)?;
    Some((harness.name, session))
}
#[cfg(not(unix))]
pub fn current_session(_env: &HashMap<String, String>) -> Option<(&'static str, String)> {
    None
}

/// The harness this process runs under, from one process list.
#[cfg(unix)]
fn this_harness(procs: &HashMap<u32, crate::presence::Proc>) -> Option<Harness> {
    let parent = crate::presence::harness_process(procs, std::process::id())?;
    let name = crate::presence::harness_name(parent).and_then(loop_harness)?;
    Some(Harness { name, pid: parent.pid, started: started(parent.pid), lstart: parent.start.clone(), session_name: crate::presence::session_name(parent) })
}

/// A process's start to the microsecond (macOS's `proc_pidinfo`, as Loop's hook reads it).
#[cfg(target_os = "macos")]
fn started(pid: u32) -> Option<(u64, u64)> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let got = unsafe { libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTBSDINFO, 0, (&mut info as *mut libc::proc_bsdinfo).cast(), size) };
    (got == size).then_some((info.pbi_start_tvsec, info.pbi_start_tvusec))
}
#[cfg(all(unix, not(target_os = "macos")))]
fn started(_pid: u32) -> Option<(u64, u64)> {
    None
}

#[cfg(all(test, unix))]
mod tests;
