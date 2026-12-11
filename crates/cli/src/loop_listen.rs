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
use impeccable_account::http::ApiError;
use impeccable_account::session::{Session, SessionError};
use impeccable_common::Io;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use url::Url;

const USAGE: &str = "\
Usage: impeccable loop listen [--wake <url>] [--exec <cmd>] [--workspace <slug>] [--once]

Listens for answered Loop cards and wakes your local or remote agent harness.
Without --wake or --exec, writes one JSON notice per line to stdout.

Options:
  --wake <url>       POST each zero-content delivery notice as JSON to <url> (http or https)
  --exec <cmd>       Run <cmd> for each delivery (JSON on stdin, IMPECCABLE_* env vars)
  --workspace <slug> Watch only one workspace ('-' for personal, or an org slug)
  --once             Drain pending deliveries once and exit
";

const PING_INTERVAL: Duration = Duration::from_secs(10);
const PONG_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_FRAME_BYTES: usize = 65_536;
const MAX_DRAIN_PAGES: usize = 10;
const SEEN_CAP: usize = 4_096;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Options {
    wake: Option<Url>,
    exec: Option<String>,
    workspace: Option<String>,
    once: bool,
    help: bool,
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

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut opts = Options {
        wake: None,
        exec: None,
        workspace: None,
        once: false,
        help: false,
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                opts.help = true;
                return Ok(opts);
            }
            "--once" => opts.once = true,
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
            other => return Err(format!("Unknown loop listen argument: {other}\n{USAGE}")),
        }
    }
    Ok(opts)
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

pub(crate) fn run(args: &[String], io: &mut Io) -> i32 {
    let opts = match parse_args(args) {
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
    let account = match Account::from_env(&io.env) {
        Ok(a) => a,
        Err(e) => {
            io.err(&format!("{e}\n"));
            return 1;
        }
    };
    if opts.once {
        let mut cursor = None;
        let mut seen = HashSet::new();
        return match drain_deliveries(&account, &opts, &mut cursor, &mut seen, io) {
            Ok(_) => 0,
            Err(e) => {
                io.err(&format!("{e}\n"));
                1
            }
        };
    }
    match listen_loop(&account, &opts, io, None) {
        Ok(()) => 0,
        Err(e) => {
            io.err(&format!("{e}\n"));
            1
        }
    }
}

fn format_session_error(err: SessionError) -> (String, bool) {
    match err {
        SessionError::NotSignedIn => (
            "You are not signed in to Impeccable. Run `impeccable login` and try again.".into(),
            true,
        ),
        SessionError::Expired => (
            "Your Impeccable sign-in expired or was revoked. Run `impeccable login` and try again."
                .into(),
            true,
        ),
        SessionError::Api(ApiError::Status { status: 401, .. }) => (
            "Your Impeccable sign-in needs attention. Run `impeccable login` and try again.".into(),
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

fn drain_deliveries(
    account: &Account,
    opts: &Options,
    cursor: &mut Option<String>,
    seen: &mut HashSet<String>,
    io: &mut Io,
) -> Result<usize, String> {
    let mut session = Session::load_quietly(account).map_err(|e| format_session_error(e).0)?;
    session.client = impeccable_account::http::Client::with_deadline(account, Duration::from_secs(15));
    let mut dispatched = 0usize;
    let mut page_after = cursor.clone();
    for _ in 0..MAX_DRAIN_PAGES {
        let url = deliveries_url(&account.issuer, opts.workspace.as_deref(), page_after.as_deref());
        let body = session
            .call(|client, token| client.get_json(&url, Some(token)))
            .map_err(|e| format_session_error(e).0)?;
        let items = body
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for raw in &items {
            let Some(notice) = Notice::from_json(raw) else {
                continue;
            };
            if cursor.as_deref().is_none_or(|c| notice.id.as_str() > c) {
                *cursor = Some(notice.id.clone());
            }
            if seen.len() >= SEEN_CAP {
                seen.clear();
            }
            if seen.insert(notice.id.clone()) {
                dispatch_notice(&notice, opts, io);
                dispatched += 1;
            }
        }
        match body.get("next").and_then(Value::as_str) {
            Some(next) if !next.is_empty() && page_after.as_deref() != Some(next) => {
                if cursor.as_deref().is_none_or(|c| next > c) {
                    *cursor = Some(next.to_string());
                }
                page_after = Some(next.to_string());
            }
            _ => break,
        }
    }
    Ok(dispatched)
}

fn dispatch_notice(notice: &Notice, opts: &Options, io: &mut Io) {
    let payload = notice.to_json();
    let line = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".into());
    if opts.wake.is_none() && opts.exec.is_none() {
        io.out(&format!("{line}\n"));
        return;
    }
    if let Some(ref url) = opts.wake {
        if let Err(e) = post_wake(url, &line) {
            io.err(&format!("loop listen: wake POST to {} failed: {e}\n", url));
        }
    }
    if let Some(ref cmd) = opts.exec {
        if let Err(e) = run_exec(cmd, notice, &line) {
            io.err(&format!("loop listen: --exec failed: {e}\n"));
        }
    }
}

fn post_wake(url: &Url, body: &str) -> Result<(), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    let backoffs = [Duration::from_millis(250), Duration::from_secs(1)];
    for attempt in 0..=backoffs.len() {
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
                std::thread::sleep(backoffs[attempt]);
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

fn run_exec(cmd: &str, notice: &Notice, json_line: &str) -> Result<(), String> {
    #[cfg(windows)]
    let mut child = Command::new("cmd")
        .args(["/C", cmd])
        .stdin(Stdio::piped())
        .env("IMPECCABLE_DELIVERY_ID", &notice.id)
        .env("IMPECCABLE_CARD_ID", &notice.item_id)
        .env("IMPECCABLE_WORKSPACE", &notice.workspace)
        .env("IMPECCABLE_STATE", &notice.state)
        .env("IMPECCABLE_QUESTION_KEY", notice.question_key.as_deref().unwrap_or(""))
        .env("IMPECCABLE_SESSION", notice.session.as_deref().unwrap_or(""))
        .spawn()
        .map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    let mut child = Command::new("/bin/sh")
        .args(["-c", cmd])
        .stdin(Stdio::piped())
        .env("IMPECCABLE_DELIVERY_ID", &notice.id)
        .env("IMPECCABLE_CARD_ID", &notice.item_id)
        .env("IMPECCABLE_WORKSPACE", &notice.workspace)
        .env("IMPECCABLE_STATE", &notice.state)
        .env("IMPECCABLE_QUESTION_KEY", notice.question_key.as_deref().unwrap_or(""))
        .env("IMPECCABLE_SESSION", notice.session.as_deref().unwrap_or(""))
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(json_line.as_bytes());
        let _ = stdin.write_all(b"\n");
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("exit status {status}"))
    }
}

fn fresh_bearer(account: &Account) -> Result<String, (String, bool)> {
    let mut session = Session::load_quietly(account).map_err(format_session_error)?;
    let mut captured = String::new();
    session
        .call(|_client, token| {
            captured = token.to_string();
            Ok(())
        })
        .map_err(format_session_error)?;
    Ok(captured)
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

fn listen_loop(
    account: &Account,
    opts: &Options,
    io: &mut Io,
    max_sessions: Option<usize>,
) -> Result<(), String> {
    let listener = random_uuid_v4();
    let ws_url = events_url(&account.issuer, &listener, opts.workspace.as_deref());
    let mut cursor: Option<String> = None;
    let mut seen: HashSet<String> = HashSet::new();
    let mut backoff = Duration::from_secs(1);
    let mut sessions = 0usize;

    loop {
        if let Some(limit) = max_sessions {
            if sessions >= limit {
                return Ok(());
            }
        }
        sessions += 1;

        let token = match fresh_bearer(account) {
            Ok(t) => t,
            Err((msg, fatal)) => {
                if fatal {
                    return Err(msg);
                }
                io.err(&format!("{msg}\n"));
                std::thread::sleep(backoff);
                backoff = (backoff * 2).min(Duration::from_secs(30));
                continue;
            }
        };

        let started = Instant::now();
        match WsClient::connect(&ws_url, &token) {
            Ok(mut ws) => {
                if let Err(e) = drain_deliveries(account, opts, &mut cursor, &mut seen, io) {
                    io.err(&format!("loop listen: {e}\n"));
                }
                let mut last_ping = Instant::now();
                let mut last_pong = Instant::now();
                let _ = ws.send_text("ping");
                loop {
                    match ws.read_frame(Duration::from_secs(2)) {
                        Ok(Some(WsFrame::Text(text))) => {
                            if text == "pong" {
                                last_pong = Instant::now();
                            } else if let Ok(v) = serde_json::from_str::<Value>(&text) {
                                if v.get("refresh").and_then(Value::as_str) == Some("deliveries") {
                                    if let Err(e) = drain_deliveries(account, opts, &mut cursor, &mut seen, io) {
                                        io.err(&format!("loop listen: {e}\n"));
                                    }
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
                                return Ok(());
                            }
                            break;
                        }
                        Ok(None) => {}
                        Err(_) => break,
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
                    backoff = Duration::from_secs(1);
                }
            }
            Err(WsConnectError::HttpStatus(401)) => {
                // Force a fresh token refresh on the next iteration via a lightweight authenticated call.
                let mut session = Session::load_quietly(account).map_err(|e| format_session_error(e).0)?;
                let url = deliveries_url(&account.issuer, opts.workspace.as_deref(), cursor.as_deref());
                if let Err(e) = session.call(|client, tok| client.get_json(&url, Some(tok))) {
                    let (msg, fatal) = format_session_error(e);
                    if fatal {
                        return Err(msg);
                    }
                }
            }
            Err(WsConnectError::HttpStatus(403)) => {
                return Err("This account does not have access to Loop deliveries.".into());
            }
            Err(WsConnectError::HttpStatus(404)) => {
                return Err("Loop delivery listener is not enabled on this server.".into());
            }
            Err(e) => {
                io.err(&format!("loop listen: reconnecting after {e}\n"));
            }
        }
        if let Some(limit) = max_sessions {
            if sessions >= limit {
                return Ok(());
            }
        }
        std::thread::sleep(backoff);
        backoff = (backoff * 2).min(Duration::from_secs(30));
    }
}

// --- Minimal RFC 6455 WebSocket client over TcpStream / rustls (zero new crate deps) ---

#[derive(Debug)]
enum WsConnectError {
    InvalidUrl(String),
    Io(String),
    Tls(String),
    HttpStatus(u16),
    BadHandshake(String),
}

impl std::fmt::Display for WsConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidUrl(e) => write!(f, "invalid URL: {e}"),
            Self::Io(e) => write!(f, "network error: {e}"),
            Self::Tls(e) => write!(f, "TLS error: {e}"),
            Self::HttpStatus(code) => write!(f, "HTTP {code}"),
            Self::BadHandshake(e) => write!(f, "WebSocket handshake failed: {e}"),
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
}

impl WsClient {
    fn connect(raw_url: &str, bearer: &str) -> Result<Self, WsConnectError> {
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
        let tcp = TcpStream::connect((host, port)).map_err(|e| WsConnectError::Io(e.to_string()))?;
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(15)));
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(15)));

        let mut stream = if tls {
            let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            let config = rustls::ClientConfig::builder_with_provider(
                rustls::crypto::ring::default_provider().into(),
            )
            .with_protocol_versions(&[&rustls::version::TLS12, &rustls::version::TLS13])
            .map_err(|e| WsConnectError::Tls(e.to_string()))?
            .with_root_certificates(roots)
            .with_no_client_auth();
            let server_name = rustls::pki_types::ServerName::try_from(host.to_string())
                .map_err(|e| WsConnectError::Tls(e.to_string()))?;
            let conn = rustls::ClientConnection::new(Arc::new(config), server_name)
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
        stream
            .write_all(req.as_bytes())
            .and_then(|()| stream.flush())
            .map_err(|e| WsConnectError::Io(e.to_string()))?;

        let mut head = Vec::with_capacity(512);
        let mut tmp = [0u8; 512];
        let split = loop {
            if head.len() > 8_192 {
                return Err(WsConnectError::BadHandshake("response headers too large".into()));
            }
            let n = stream.read(&mut tmp).map_err(|e| WsConnectError::Io(e.to_string()))?;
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
        let Some(hdr) = self.read_exact_buffered(2, timeout)? else {
            return Ok(None);
        };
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
            len = u64::from_be_bytes(ext.try_into().unwrap()) as usize;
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
            0x1 => Ok(Some(WsFrame::Text(
                String::from_utf8(payload)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?,
            ))),
            0x8 => {
                let code = if payload.len() >= 2 {
                    Some(u16::from_be_bytes([payload[0], payload[1]]))
                } else {
                    None
                };
                Ok(Some(WsFrame::Close(code)))
            }
            0x9 => Ok(Some(WsFrame::Ping(payload))),
            0xA => Ok(Some(WsFrame::Pong)),
            _ => Ok(None),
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
    use std::sync::{Arc, Mutex};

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
        assert!(parse_args(&s(&["--wake", "file:///etc/passwd"])).is_err());
        assert!(parse_args(&s(&["--workspace", "../bad"])).is_err());
        assert!(parse_args(&s(&["--bogus"])).is_err());
        assert!(parse_args(&s(&["--help"])).unwrap().help);
    }

    fn write_server_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) {
        let mut frame = Vec::with_capacity(4 + payload.len());
        frame.push(0x80 | opcode);
        frame.push(payload.len() as u8);
        frame.extend_from_slice(payload);
        stream.write_all(&frame).unwrap();
        stream.flush().unwrap();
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
            signed_out_at: 0,
            file_until_signed: false,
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

    #[test]
    fn dial_out_listener_drains_and_posts_each_delivery_once() {
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_addr = api_listener.local_addr().unwrap();
        let wake_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let wake_addr = wake_listener.local_addr().unwrap();

        let wake_bodies: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let wake_bodies_srv = wake_bodies.clone();
        let wake_thread = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut s, _) = wake_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let body = req.split("\r\n\r\n").nth(1).unwrap_or("");
                if let Ok(v) = serde_json::from_str::<Value>(body) {
                    wake_bodies_srv.lock().unwrap().push(v);
                }
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
            }
        });

        let api_thread = std::thread::spawn(move || {
            let mut delivery_calls = 0usize;
            for _ in 0..3 {
                let (mut s, _) = api_listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = req.lines().next().unwrap_or("");
                if first_line.starts_with("GET /cli/v1/needs-you/events") {
                    assert!(req.contains("Authorization: Bearer cli-test-token"));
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
                    // Let initial drain finish, then push a deliveries refresh and close cleanly.
                    std::thread::sleep(Duration::from_millis(80));
                    write_server_frame(&mut s, 0x1, br#"{"refresh":"deliveries"}"#);
                    std::thread::sleep(Duration::from_millis(80));
                    write_server_frame(&mut s, 0x8, &1000u16.to_be_bytes());
                } else if first_line.starts_with("GET /cli/v1/needs-you/deliveries") {
                    delivery_calls += 1;
                    let body = if delivery_calls == 1 {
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
                                "state": "open",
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
                }
            }
        });

        let tmp = std::env::temp_dir().join(format!("loop-listen-test-{}", random_uuid_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let issuer = format!("http://{api_addr}");
        let account = seed_signed_in_account(&tmp, &issuer);
        let opts = Options {
            wake: Some(Url::parse(&format!("http://{wake_addr}/wake")).unwrap()),
            exec: None,
            workspace: None,
            once: false,
            help: false,
        };
        let (mut io, _captured) = Io::captured("", tmp.clone(), std::collections::HashMap::new());
        listen_loop(&account, &opts, &mut io, Some(1)).unwrap();
        api_thread.join().unwrap();
        wake_thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        let received = wake_bodies.lock().unwrap();
        assert_eq!(received.len(), 2);
        assert_eq!(received[0]["itemId"], "01a26600-0000-7000-8000-0000000000aa");
        assert_eq!(received[0]["questionKey"], "t3-thread-1");
        assert_eq!(received[1]["itemId"], "01a26600-0000-7000-8000-0000000000bb");
        assert_eq!(received[1]["workspace"], "my-org");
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
}
