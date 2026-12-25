//! OAuth 2.1 for a native app (RFC 8252): authorization code with PKCE S256,
//! a loopback redirect on `127.0.0.1`, `state`, the RFC 9207 `iss` check,
//! and RFC 8707 resource indicators.

use crate::config::{browser_safe, on_origin, Account, CLIENT_ID, SCOPES};
use crate::http::{ApiError, Client};
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine;
use ring::rand::{SecureRandom, SystemRandom};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

/// How long one connection to the callback listener may take to send its
/// request head, and how many may be read at once. A slow or idle local
/// connection cannot hold up the browser's.
const REQUEST_HEAD_DEADLINE: Duration = Duration::from_secs(5);
const MAX_PENDING_CONNECTIONS: usize = 16;

pub struct Metadata {
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub revocation_endpoint: Option<String>,
    pub setup: bool,
    pub taste: bool,
    /// Server is running Taste as an opt-in beta (`impeccable_taste_beta`):
    /// the CLI asks for no Taste scopes on sign-in and lets the server's own
    /// per-user opt-in decide whether to grant them.
    pub taste_beta: bool,
    pub design: bool,
    pub design_read: bool,
    pub critiques: bool,
    /// `worlds:read`, for `impeccable world` (`crate::world`).
    pub worlds: bool,
    /// `journeys:start`, for `impeccable journeys` (`crate::journeys`).
    pub journeys: bool,
    /// `journeys:share`, for `impeccable journeys share` to make a link. The
    /// consent page leaves it unticked, so the person chooses it.
    pub journeys_share: bool,
    /// The MCP scopes this sign-in also asks for, so `impeccable mcp` serves an
    /// agent's MCP tools under it: empty unless the service says its CLI sign-in
    /// serves `/mcp` (`impeccable_cli_mcp`), and then only those it lists.
    pub mcp: Vec<&'static str>,
}

/// What `impeccable mcp` proxies: Needs you, personas, Taste, journeys and artifacts (REN-2123).
/// Never answering or signing keys, which stay with Impeccable Loop.
pub const MCP_SCOPES: [&str; 8] = [
    "needs-you:read",
    "needs-you:write",
    "personas:read",
    "personas:write",
    "taste:read",
    "taste:write",
    "journeys:start",
    "artifacts:write",
];

/// The issuer's RFC 8414 metadata, held to this account: the document must
/// name the same issuer, offer S256 and the `iss` response parameter, and
/// keep its token endpoints on the issuer's own origin.
pub fn metadata(client: &Client, account: &Account) -> Result<Metadata, String> {
    match metadata_inner(client, account) {
        Ok((meta, critique_uploads)) => {
            crate::critiques::keep_uploads_offered(account, critique_uploads, true);
            Ok(meta)
        }
        Err(e) => {
            // Any failed, mismatched, or incomplete metadata read must fail closed and
            // overwrite any previously cached `true` rather than leaving it active.
            if account.dir().is_dir() {
                crate::critiques::keep_uploads_offered(account, false, false);
            }
            Err(e)
        }
    }
}

fn metadata_inner(client: &Client, account: &Account) -> Result<(Metadata, bool), String> {
    let url = format!("{}/.well-known/oauth-authorization-server", account.issuer);
    let doc = client
        .get_json(&url, None)
        .map_err(|e| format!("could not read the account service's sign-in settings: {e}"))?;
    let s = |k: &str| doc.get(k).and_then(|v| v.as_str()).map(str::to_string);
    if s("issuer").as_deref() != Some(account.issuer.as_str()) {
        return Err("the account service named a different issuer".into());
    }
    // The same document says whether sign-in is open: kept, so help right after a sign-in knows.
    crate::sign_in_offer::heard(account, &doc);
    let s256 = doc
        .get("code_challenge_methods_supported")
        .and_then(|v| v.as_array())
        .is_some_and(|a| a.iter().any(|m| m == "S256"));
    if !s256
        || doc.get("authorization_response_iss_parameter_supported")
            != Some(&serde_json::Value::Bool(true))
    {
        return Err(
            "the account service does not offer PKCE S256 with issuer identification".into(),
        );
    }
    let authorization_endpoint = s("authorization_endpoint").filter(|e| browser_safe(e, account));
    let token_endpoint = s("token_endpoint").filter(|e| on_origin(e, &account.issuer));
    let revocation_endpoint = s("revocation_endpoint").filter(|e| on_origin(e, &account.issuer));
    // Taste is an opt-in beta unless the server explicitly advertises
    // `impeccable_taste_beta: false` (GA). Missing or malformed metadata fails
    // closed so older or unknown servers never receive unsolicited Taste scope requests.
    let taste_beta = doc.get("impeccable_taste_beta") != Some(&serde_json::Value::Bool(false));
    let critique_uploads =
        doc.get(crate::critiques::CRITIQUE_UPLOADS_FIELD) == Some(&serde_json::Value::Bool(true));
    match (authorization_endpoint, token_endpoint) {
        (Some(authorization_endpoint), Some(token_endpoint)) => Ok((
            Metadata {
                authorization_endpoint,
                token_endpoint,
                revocation_endpoint,
                setup: doc
                    .get("scopes_supported")
                    .and_then(|v| v.as_array())
                    .is_some_and(|a| a.iter().any(|s| s == "setup:write")),
                taste: !taste_beta
                    && doc
                        .get("scopes_supported")
                        .and_then(|v| v.as_array())
                        .is_some_and(|a| a.iter().any(|s| s == TASTE_READ_SCOPE)),
                taste_beta,
                design: doc
                    .get("scopes_supported")
                    .and_then(|v| v.as_array())
                    .is_some_and(|a| a.iter().any(|s| s == DESIGN_SCOPE)),
                design_read: doc
                    .get("scopes_supported")
                    .and_then(|v| v.as_array())
                    .is_some_and(|a| a.iter().any(|s| s == DESIGN_READ_SCOPE)),
                critiques: doc
                    .get("scopes_supported")
                    .and_then(|v| v.as_array())
                    .is_some_and(|a| a.iter().any(|s| s == CRITIQUES_SCOPE)),
                worlds: doc
                    .get("scopes_supported")
                    .and_then(|v| v.as_array())
                    .is_some_and(|a| a.iter().any(|s| s == WORLDS_SCOPE)),
                journeys: doc
                    .get("scopes_supported")
                    .and_then(|v| v.as_array())
                    .is_some_and(|a| a.iter().any(|s| s == JOURNEYS_SCOPE)),
                journeys_share: doc
                    .get("scopes_supported")
                    .and_then(|v| v.as_array())
                    .is_some_and(|a| a.iter().any(|s| s == JOURNEYS_SHARE_SCOPE)),
                mcp: if doc.get("impeccable_cli_mcp") == Some(&serde_json::Value::Bool(true)) {
                    let listed = doc.get("scopes_supported").and_then(|v| v.as_array());
                    MCP_SCOPES
                        .into_iter()
                        .filter(|m| {
                            !(taste_beta && matches!(*m, TASTE_READ_SCOPE | "taste:write"))
                                && listed.is_some_and(|a| a.iter().any(|s| s == m))
                        })
                        .collect()
                } else {
                    Vec::new()
                },
            },
            critique_uploads,
        )),
        _ => Err("the account service's sign-in settings are incomplete".into()),
    }
}

/// Uploading saved critique reports (`crate::critiques`).
pub const CRITIQUES_SCOPE: &str = "critiques:write";

pub const DESIGN_SCOPE: &str = "design:write";

/// Reading account-served DESIGN.md files (`crate::design_file`).
pub const DESIGN_READ_SCOPE: &str = "design:read";

/// Reading standing design preferences.
pub const TASTE_READ_SCOPE: &str = "taste:read";

/// Reading a catalog world's seed (`crate::world`).
pub const WORLDS_SCOPE: &str = "worlds:read";

/// Starting and following journeys (`crate::journeys`).
pub const JOURNEYS_SCOPE: &str = "journeys:start";

/// Making a journey's public share link (`journeys share`).
pub const JOURNEYS_SHARE_SCOPE: &str = "journeys:share";

/// Request feature scopes only where the service advertises them.
pub(crate) fn scopes(meta: &Metadata) -> String {
    let mut scopes = SCOPES.to_string();
    for (offered, scope) in [
        (meta.setup, "setup:write"),
        (meta.design, DESIGN_SCOPE),
        (meta.design_read, DESIGN_READ_SCOPE),
        (meta.critiques, CRITIQUES_SCOPE),
        (meta.taste, TASTE_READ_SCOPE),
        (meta.worlds, WORLDS_SCOPE),
        (meta.journeys, JOURNEYS_SCOPE),
        (meta.journeys_share, JOURNEYS_SHARE_SCOPE),
    ] {
        if offered {
            scopes.push(' ');
            scopes.push_str(scope);
        }
    }
    for scope in &meta.mcp {
        if !scopes.split(' ').any(|s| s == *scope) {
            scopes.push(' ');
            scopes.push_str(scope);
        }
    }
    scopes
}

pub fn random_b64(len: usize) -> String {
    let mut bytes = vec![0u8; len];
    SystemRandom::new()
        .fill(&mut bytes)
        .expect("the OS random source");
    B64.encode(bytes)
}

/// `(verifier, challenge)`: 32 random bytes (43 characters) and its S256.
pub fn pkce() -> (String, String) {
    let verifier = random_b64(32);
    let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

pub struct Pending {
    listener: TcpListener,
    pub redirect_uri: String,
    pub url: String,
    state: String,
    verifier: String,
    requested_scopes: Vec<String>,
    /// Your setup on the app's own origin (the authorization endpoint's), where a
    /// finished sign-in sends the browser.
    setup_url: Option<String>,
    /// The plan / trial page on the authorization endpoint's origin, where a
    /// `plan_required` callback sends the browser.
    plan_url: Option<String>,
    /// The page a sign-in that didn't finish shows, naming the command to try again.
    fail_page: String,
}

/// The browser's callback, held open until the sign-in is saved so the page it
/// lands on can say how it went. Dropped unanswered, it says the sign-in didn't
/// finish.
pub struct Callback {
    stream: Option<TcpStream>,
    setup_url: Option<String>,
    fail_page: String,
}

impl Callback {
    /// The sign-in is saved: send the browser to Your setup, or say so where
    /// the app's address is unknown.
    pub fn signed_in(mut self) {
        let Some(mut stream) = self.stream.take() else { return };
        match &self.setup_url {
            Some(url) => {
                let _ = write!(
                    stream,
                    "HTTP/1.1 303 See Other\r\nlocation: {url}\r\ncache-control: no-store\r\nreferrer-policy: no-referrer\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                );
            }
            None => page(&mut stream, PAGE_OK),
        }
    }
}

impl Drop for Callback {
    fn drop(&mut self) {
        if let Some(mut stream) = self.stream.take() {
            page(&mut stream, &self.fail_page);
        }
    }
}

fn page(stream: &mut TcpStream, page: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncache-control: no-store\r\nreferrer-policy: no-referrer\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{page}",
        page.len()
    );
}

/// `<origin of the authorization endpoint>/app/-/setup?signed-in=cli`.
fn setup_url(authorization_endpoint: &str) -> Option<String> {
    let url = url::Url::parse(authorization_endpoint).ok()?;
    let origin = url.origin();
    origin
        .is_tuple()
        .then(|| format!("{}/app/-/setup?signed-in=cli", origin.ascii_serialization()))
}

/// `<origin of the authorization endpoint>/app/-/plan`.
fn plan_url(authorization_endpoint: &str) -> Option<String> {
    let url = url::Url::parse(authorization_endpoint).ok()?;
    let origin = url.origin();
    origin
        .is_tuple()
        .then(|| format!("{}/app/-/plan", origin.ascii_serialization()))
}

/// Bind the loopback listener and build the authorization URL.
/// `retry`: the command a sign-in that didn't finish names on its page.
pub fn start(account: &Account, meta: &Metadata, retry: &str) -> Result<Pending, String> {
    start_with_loop(account, meta, retry, false)
}

/// [`start`], optionally adding `loop=1` so the browser consent page asks
/// whether connecting also signs in Loop on this Mac.
pub fn start_with_loop(
    account: &Account,
    meta: &Metadata,
    retry: &str,
    loop_opt_in: bool,
) -> Result<Pending, String> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|e| format!("could not open a local port for sign-in: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let (verifier, challenge) = pkce();
    let state = random_b64(24);
    let mut url = url::Url::parse(&meta.authorization_endpoint).map_err(|e| e.to_string())?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("response_type", "code")
            .append_pair("client_id", CLIENT_ID)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("resource", &account.resource())
            .append_pair("scope", &scopes(meta))
            .append_pair("state", &state)
            .append_pair("plan_redirect", "1");
        if loop_opt_in {
            qp.append_pair("loop", "1");
        }
    }
    Ok(Pending {
        listener,
        redirect_uri,
        url: url.into(),
        state,
        verifier,
        requested_scopes: scopes(meta)
            .split_whitespace()
            .map(str::to_string)
            .collect(),
        setup_url: setup_url(&meta.authorization_endpoint),
        plan_url: plan_url(&meta.authorization_endpoint),
        fail_page: fail_page(retry),
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum CallbackError {
    StateMismatch,
    WrongIssuer,
    PlanRequired(Option<String>),
    Denied(String),
    Malformed,
    TimedOut,
}

impl std::fmt::Display for CallbackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallbackError::StateMismatch => {
                f.write_str("the sign-in answer did not match this request")
            }
            CallbackError::WrongIssuer => {
                f.write_str("the sign-in answer came from a different account service")
            }
            CallbackError::PlanRequired(Some(url)) => {
                write!(f, "Impeccable requires a Pro or Team plan. Start your 14-day trial at {url}")
            }
            CallbackError::PlanRequired(None) => {
                f.write_str("Impeccable requires a Pro or Team plan.")
            }
            CallbackError::Denied(code) if code == "access_denied" => {
                f.write_str("sign-in was declined")
            }
            CallbackError::Denied(code) => {
                write!(f, "the account service refused sign-in ({code})")
            }
            CallbackError::Malformed => f.write_str("the sign-in answer was malformed"),
            CallbackError::TimedOut => f.write_str("sign-in timed out"),
        }
    }
}

const PAGE_OK: &str = "<!doctype html><meta charset=utf-8><title>Impeccable</title><p>Signed in. You can close this tab.";
/// The page for a sign-in that didn't finish: what to run to try again, since
/// the browser tab is where the person is looking.
pub fn fail_page(retry: &str) -> String {
    let code: String = retry.chars().map(|c| match c {
        '&' => "&amp;".to_string(),
        '<' => "&lt;".to_string(),
        '>' => "&gt;".to_string(),
        '"' => "&quot;".to_string(),
        c => c.to_string(),
    }).collect();
    format!("<!doctype html><meta charset=utf-8><title>Impeccable</title><p>Sign-in didn't finish. To try again, run this in your terminal: <code>{code}</code>")
}

impl Pending {
    /// Wait for the browser to come back with a code, until `timeout` has
    /// passed in all. Each connection is read on its own thread under its own
    /// short deadline. Requests for other paths, and callbacks that don't
    /// carry this attempt's `state`, are answered and ignored: only an answer
    /// bound to this attempt can end it. Nothing about a request is logged:
    /// its query carries the code.
    pub fn wait(&self, issuer: &str, timeout: Duration) -> Result<(String, Callback), CallbackError> {
        self.listener
            .set_nonblocking(true)
            .map_err(|_| CallbackError::Malformed)?;
        let deadline = Instant::now() + timeout;
        let (tx, rx) = mpsc::channel::<(TcpStream, Option<String>)>();
        let reading = Arc::new(AtomicUsize::new(0));
        loop {
            if Instant::now() >= deadline {
                return Err(CallbackError::TimedOut);
            }
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    if reading.load(Ordering::SeqCst) < MAX_PENDING_CONNECTIONS {
                        reading.fetch_add(1, Ordering::SeqCst);
                        let (tx, reading) = (tx.clone(), reading.clone());
                        let until = deadline.min(Instant::now() + REQUEST_HEAD_DEADLINE);
                        std::thread::spawn(move || {
                            let target = read_request_target(&mut stream, until);
                            let _ = tx.send((stream, target));
                            reading.fetch_sub(1, Ordering::SeqCst);
                        });
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => return Err(CallbackError::Malformed),
            }
            while let Ok((stream, target)) = rx.try_recv() {
                if let Some(result) = self.handle(stream, target, issuer) {
                    return result;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn handle(
        &self,
        mut stream: TcpStream,
        target: Option<String>,
        issuer: &str,
    ) -> Option<Result<(String, Callback), CallbackError>> {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_write_timeout(Some(REQUEST_HEAD_DEADLINE));
        let query = target.as_deref().and_then(|t| {
            t.strip_prefix("/callback?")
                .or_else(|| (t == "/callback").then_some(""))
        });
        let Some(query) = query else {
            let _ = stream.write_all(
                b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            );
            return None;
        };
        match self.judge(query, issuer) {
            Some(Ok(code)) => Some(Ok((
                code,
                Callback { stream: Some(stream), setup_url: self.setup_url.clone(), fail_page: self.fail_page.clone() },
            ))),
            Some(Err(CallbackError::PlanRequired(ref url))) => {
                match url {
                    Some(plan_url) => {
                        let _ = write!(
                            stream,
                            "HTTP/1.1 303 See Other\r\nlocation: {plan_url}\r\ncache-control: no-store\r\nreferrer-policy: no-referrer\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                        );
                    }
                    None => page(&mut stream, &self.fail_page),
                }
                Some(Err(CallbackError::PlanRequired(url.clone())))
            }
            Some(Err(e)) => {
                page(&mut stream, &self.fail_page);
                Some(Err(e))
            }
            None => {
                page(&mut stream, &self.fail_page);
                None
            }
        }
    }

    /// `None` for a callback that is not bound to this attempt (no `state`,
    /// a different one, or repeated keys): it is answered and ignored, so a
    /// local process that finds the port cannot end the sign-in. A bound
    /// answer is then held to `iss`, then read for its outcome.
    fn judge(&self, query: &str, issuer: &str) -> Option<Result<String, CallbackError>> {
        let mut seen: std::collections::HashMap<String, String> = Default::default();
        for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
            if seen.insert(k.into_owned(), v.into_owned()).is_some() {
                return None;
            }
        }
        let state = seen.get("state")?;
        if !constant_time_eq(state.as_bytes(), self.state.as_bytes()) {
            return None;
        }
        if seen.get("iss").map(String::as_str) != Some(issuer) {
            return Some(Err(CallbackError::WrongIssuer));
        }
        if let Some(error) = seen.get("error") {
            if error == "plan_required" {
                return Some(Err(CallbackError::PlanRequired(self.plan_url.clone())));
            }
            let code = if error.len() <= 64
                && error
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                error.clone()
            } else {
                "error".into()
            };
            return Some(Err(CallbackError::Denied(code)));
        }
        Some(
            seen.get("code")
                .filter(|c| !c.is_empty())
                .cloned()
                .ok_or(CallbackError::Malformed),
        )
    }

    pub fn verifier(&self) -> &str {
        &self.verifier
    }
}

/// `GET <target> HTTP/1.1`'s target, from at most 8 KiB of request head
/// that must all arrive before `until`.
fn read_request_target(stream: &mut TcpStream, until: Instant) -> Option<String> {
    let _ = stream.set_nonblocking(false);
    let mut head = Vec::new();
    let mut buf = [0u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let left = until.checked_duration_since(Instant::now())?;
        if left.is_zero() {
            return None;
        }
        stream.set_read_timeout(Some(left)).ok()?;
        let n = stream.read(&mut buf).ok()?;
        if n == 0 || head.len() + n > 8192 {
            return None;
        }
        head.extend_from_slice(&buf[..n]);
    }
    let line = std::str::from_utf8(&head).ok()?.lines().next()?;
    let mut parts = line.split(' ');
    (parts.next()? == "GET").then_some(())?;
    parts.next().map(str::to_string)
}

/// Equal length and bytes, without an early exit on the first difference.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub struct Tokens {
    pub setup: bool,
    pub taste: bool,
    pub scopes: Option<Vec<String>>,
    pub subject: Option<String>,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: u64,
}

fn tokens(v: serde_json::Value, fallback: &[String]) -> Result<Tokens, ApiError> {
    // Both tokens are held to RFC 6750 token syntax here, so a token the
    // HTTP layer would reject (and quote in its error) is never stored.
    let s = |k: &str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .filter(|x| crate::http::valid_token(x))
            .map(str::to_string)
    };
    let bearer = v
        .get("token_type")
        .and_then(|t| t.as_str())
        .is_some_and(|t| t.eq_ignore_ascii_case("bearer"));
    match (
        s("access_token"),
        s("refresh_token"),
        v.get("expires_in").and_then(|e| e.as_u64()),
    ) {
        (Some(access_token), Some(refresh_token), Some(expires_in)) if bearer => {
            // RFC 6749 §5.1: an omitted `scope` means the requested (on exchange) or
            // previously held (on refresh) scope. During Taste beta (`impeccable_taste_beta`
            // absent, malformed, or `true`), `pending.requested_scopes` omits `taste:read`
            // and `taste:write`, so an omitted token `scope` never grants Taste by fallback.
            let scopes: Vec<String> = match v.get("scope") {
                None => fallback.to_vec(),
                Some(serde_json::Value::String(s)) => {
                    s.split_whitespace().map(str::to_string).collect()
                }
                Some(_) => {
                    return Err(ApiError::Network(
                        "the account service sent a malformed scope".into(),
                    ))
                }
            };
            let subject = match v.get("sub") {
                None | Some(serde_json::Value::Null) => None,
                Some(serde_json::Value::String(raw)) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty()
                        || trimmed.len() > 128
                        || trimmed != raw
                        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
                    {
                        return Err(ApiError::Network(
                            "the account service sent a malformed subject".into(),
                        ));
                    }
                    Some(trimmed.to_string())
                }
                Some(_) => {
                    return Err(ApiError::Network(
                        "the account service sent a malformed subject".into(),
                    ))
                }
            };
            Ok(Tokens {
                setup: scopes.iter().any(|s| s == "setup:write"),
                taste: scopes.iter().any(|s| s == TASTE_READ_SCOPE),
                scopes: Some(scopes),
                subject,
                access_token,
                refresh_token,
                expires_in,
            })
        }
        _ => Err(ApiError::Network(
            "the account service sent an incomplete token answer".into(),
        )),
    }
}

pub fn exchange(
    client: &Client,
    account: &Account,
    token_endpoint: &str,
    pending: &Pending,
    code: &str,
) -> Result<Tokens, ApiError> {
    let resource = account.resource();
    let form = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", pending.redirect_uri.as_str()),
        ("code_verifier", pending.verifier()),
        ("client_id", CLIENT_ID),
        ("resource", resource.as_str()),
    ];
    client
        .post_form(token_endpoint, &form)
        .and_then(|v| tokens(v, &pending.requested_scopes))
}

pub fn refresh(
    client: &Client,
    account: &Account,
    token_endpoint: &str,
    refresh_token: &str,
    held_scopes: &[String],
) -> Result<Tokens, ApiError> {
    let resource = account.resource();
    let form = [
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", CLIENT_ID),
        ("resource", resource.as_str()),
    ];
    client
        .post_form(token_endpoint, &form)
        .and_then(|v| tokens(v, held_scopes))
}

/// RFC 7009: revoking the refresh token ends the grant. Best effort; the
/// local sign-in is already gone when this runs. `successor`: the refresh
/// token of the sign-in that replaces it, so the service moves the old
/// grant's open questions to the new one instead of stranding their answers.
/// Without one it is a sign-out, and the service never moves them.
pub fn revoke(
    client: &Client,
    endpoint: &str,
    refresh_token: &str,
    successor: Option<&str>,
) -> Result<(), ApiError> {
    let mut form = vec![
        ("token", refresh_token),
        ("token_type_hint", "refresh_token"),
        ("client_id", CLIENT_ID),
    ];
    match successor {
        Some(successor) => form.push(("successor_token", successor)),
        None => form.push(("reason", "logout")),
    }
    client.post_form_empty(endpoint, &form)
}

#[cfg(test)]
mod scope_tests {
    use super::*;

    // Catches (review): the landing page built from the issuer instead of the browser's
    // origin. Production's issuer (api.impeccable.style) serves no app pages, so that
    // mistake would send every sign-in to a 404.
    // Catches (review): a callback dropped unanswered closing the browser's connection
    // with nothing, or the success page, instead of saying the sign-in didn't finish.
    #[test]
    fn the_browser_hears_how_the_sign_in_went() {
        use std::io::Read;
        let answer = |signed_in: bool| {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            let (server, _) = listener.accept().unwrap();
            let callback = Callback {
                stream: Some(server),
                setup_url: Some("https://impeccable.style/app/-/setup?signed-in=cli".into()),
                fail_page: fail_page("npx impeccable login"),
            };
            if signed_in { callback.signed_in() } else { drop(callback) }
            let mut got = String::new();
            client.read_to_string(&mut got).unwrap();
            got
        };
        let failed = answer(false);
        assert!(failed.starts_with("HTTP/1.1 200 OK") && failed.ends_with(&fail_page("npx impeccable login")), "{failed}");
        let done = answer(true);
        assert!(done.starts_with("HTTP/1.1 303 See Other\r\nlocation: https://impeccable.style/app/-/setup?signed-in=cli\r\n"), "{done}");
    }

    #[test]
    fn the_setup_page_is_on_the_authorization_endpoints_origin_not_the_issuers() {
        assert_eq!(
            setup_url("https://impeccable.style/app/oauth/authorize").as_deref(),
            Some("https://impeccable.style/app/-/setup?signed-in=cli")
        );
        assert_eq!(
            setup_url("http://127.0.0.1:8788/app/oauth/authorize?x=1").as_deref(),
            Some("http://127.0.0.1:8788/app/-/setup?signed-in=cli")
        );
        assert_eq!(setup_url("not a url"), None);
    }

    // Catches the MCP scopes asked for when the service did not offer them, or
    // one asked for twice beside the CLI's own (Taste is both).
    #[test]
    fn mcp_scopes_join_once_and_only_when_offered() {
        let meta = |taste: bool, mcp: Vec<&'static str>| Metadata {
            authorization_endpoint: String::new(),
            token_endpoint: String::new(),
            revocation_endpoint: None,
            setup: false,
            design: false,
            design_read: false,
            critiques: false,
            taste,
            taste_beta: false,
            worlds: false,
            journeys: false,
            journeys_share: false,
            mcp,
        };
        let asked = |m: &Metadata| scopes(m).split(' ').map(str::to_string).collect::<Vec<_>>();
        let none = asked(&meta(true, Vec::new()));
        let served = asked(&meta(true, vec!["needs-you:write", "taste:read"]));
        assert!(!none.iter().any(|s| s.starts_with("needs-you")));
        assert_eq!(served.iter().filter(|s| *s == "taste:read").count(), 1);
        assert!(served.contains(&"needs-you:write".to_string()));
    }

    #[test]
    fn feature_scopes_compose_only_when_advertised() {
        // Design health and Foundations uploads left the CLI (REN-3177): their scopes are never asked for.
        for mask in 0..512 {
            let meta = Metadata {
                authorization_endpoint: String::new(),
                token_endpoint: String::new(),
                revocation_endpoint: None,
                setup: mask & 2 != 0,
                design: mask & 8 != 0,
                design_read: mask & 1 != 0,
                critiques: mask & 16 != 0,
                taste: mask & 32 != 0,
                taste_beta: false,
                worlds: mask & 64 != 0,
                journeys: mask & 128 != 0,
                journeys_share: mask & 256 != 0,
                mcp: Vec::new(),
            };
            let requested = scopes(&meta);
            let requested: Vec<_> = requested.split_whitespace().collect();
            assert_eq!(&requested[..2], &["account:read", "rules:read"]);
            assert!(!requested.contains(&"health:write") && !requested.contains(&"foundations:write"));
            for (bit, scope) in [
                (1, DESIGN_READ_SCOPE),
                (2, "setup:write"),
                (8, DESIGN_SCOPE),
                (16, CRITIQUES_SCOPE),
                (32, TASTE_READ_SCOPE),
                (64, WORLDS_SCOPE),
                (128, JOURNEYS_SCOPE),
                (256, JOURNEYS_SHARE_SCOPE),
            ] {
                assert_eq!(requested.contains(&scope), mask & bit != 0);
            }
            let granted = tokens(
                serde_json::json!({
                    "access_token": "test-access", "refresh_token": "test-refresh",
                    "expires_in": 900, "token_type": "Bearer", "scope": requested.join(" "),
                }),
                &[],
            )
            .unwrap();
            assert_eq!(granted.setup, meta.setup);
            assert_eq!(granted.taste, meta.taste);
            assert_eq!(
                granted
                    .scopes
                    .as_ref()
                    .unwrap()
                    .iter()
                    .any(|s| s == DESIGN_SCOPE),
                meta.design
            );
        }
    }
}

#[cfg(test)]
mod omitted_scope_regressions {
    use super::*;
    #[test]
    fn omitted_scope_preserves_requested_or_held_features() {
        for scope in [
            "setup:write",
            DESIGN_SCOPE,
            CRITIQUES_SCOPE,
            TASTE_READ_SCOPE,
        ] {
            let fallback = vec![scope.to_string()];
            let grant = tokens(serde_json::json!({"access_token":"test-access", "refresh_token":"test-refresh", "expires_in":900, "token_type":"Bearer"}), &fallback).unwrap();
            assert_eq!(grant.scopes.as_ref(), Some(&fallback), "{scope}");
            assert_eq!(grant.setup, scope == "setup:write");
            assert_eq!(grant.taste, scope == TASTE_READ_SCOPE);
            let narrowed = tokens(serde_json::json!({"access_token":"test-access", "refresh_token":"test-refresh", "expires_in":900, "token_type":"Bearer", "scope":""}), &fallback).unwrap();
            assert_eq!(narrowed.scopes, Some(vec![]));
            assert!(!narrowed.setup && !narrowed.taste);
        }
    }

    #[test]
    fn start_with_loop_adds_loop_param_only_when_requested() {
        let account = Account {
            issuer: "https://api.impeccable.style".into(),
            home: std::env::temp_dir(),
        };
        let meta = Metadata {
            authorization_endpoint: "https://impeccable.style/app/oauth/authorize".into(),
            token_endpoint: "https://api.impeccable.style/oauth/token".into(),
            revocation_endpoint: None,
            setup: false,
            taste: false,
            taste_beta: false,
            critiques: false,
            design: false,
            design_read: false,
            worlds: false,
            journeys: false,
            journeys_share: false,
            mcp: vec![],
        };
        let plain = start(&account, &meta, "impeccable login").unwrap();
        let plain_url = url::Url::parse(&plain.url).unwrap();
        assert!(!plain_url.query_pairs().any(|(k, _)| k == "loop"), "{}", plain.url);

        let with_loop = start_with_loop(&account, &meta, "impeccable login", true).unwrap();
        let loop_url = url::Url::parse(&with_loop.url).unwrap();
        assert!(loop_url.query_pairs().any(|(k, v)| k == "loop" && v == "1"), "{}", with_loop.url);
        assert!(plain_url.query_pairs().any(|(k, v)| k == "plan_redirect" && v == "1"), "{}", plain.url);
    }

    #[test]
    fn plan_required_callback_explains_why_and_redirects_to_plan_page() {
        let account = Account {
            issuer: "https://api.impeccable.style".into(),
            home: std::env::temp_dir(),
        };
        let meta = Metadata {
            authorization_endpoint: "https://impeccable.style/app/oauth/authorize".into(),
            token_endpoint: "https://api.impeccable.style/oauth/token".into(),
            revocation_endpoint: None,
            setup: false,
            taste: false,
            taste_beta: false,
            critiques: false,
            design: false,
            design_read: false,
            worlds: false,
            journeys: false,
            journeys_share: false,
            mcp: vec![],
        };
        let pending = start(&account, &meta, "impeccable login").unwrap();
        let redirect = url::Url::parse(&pending.redirect_uri).unwrap();
        let port = redirect.port().unwrap();
        let state = pending.state.clone();
        let client_handle = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let req = format!(
                "GET /callback?error=plan_required&state={state}&iss=https%3A%2F%2Fapi.impeccable.style HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(req.as_bytes()).unwrap();
            let mut resp = String::new();
            let _ = stream.read_to_string(&mut resp);
            resp
        });
        let err = match pending.wait(&account.issuer, Duration::from_secs(5)) {
            Err(e) => e,
            Ok(_) => panic!("expected PlanRequired callback error"),
        };
        let resp = client_handle.join().unwrap();
        assert_eq!(
            err,
            CallbackError::PlanRequired(Some("https://impeccable.style/app/-/plan".into()))
        );
        assert_eq!(
            err.to_string(),
            "Impeccable requires a Pro or Team plan. Start your 14-day trial at https://impeccable.style/app/-/plan"
        );
        assert!(
            resp.starts_with("HTTP/1.1 303 See Other\r\nlocation: https://impeccable.style/app/-/plan\r\n"),
            "{resp}"
        );
    }

    #[test]
    fn missing_or_malformed_taste_beta_metadata_suppresses_taste_scopes() {
        let cases: &[(&str, Option<serde_json::Value>, bool)] = &[
            ("missing", None, true),
            ("true", Some(serde_json::json!(true)), true),
            ("string-false", Some(serde_json::json!("false")), true),
            ("zero", Some(serde_json::json!(0)), true),
            ("null", Some(serde_json::json!(null)), true),
            ("explicit-false", Some(serde_json::json!(false)), false),
        ];
        for (label, flag, expect_beta) in cases {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let issuer = format!("http://{}", listener.local_addr().unwrap());
            let mut doc = serde_json::json!({
                "issuer": issuer,
                "authorization_endpoint": format!("{issuer}/authorize"),
                "token_endpoint": format!("{issuer}/token"),
                "code_challenge_methods_supported": ["S256"],
                "authorization_response_iss_parameter_supported": true,
                "impeccable_cli_mcp": true,
                "scopes_supported": ["entitlement:read", "taste:read", "taste:write", "needs-you:read"]
            });
            if let Some(v) = flag {
                doc["impeccable_taste_beta"] = v.clone();
            }
            let body = doc.to_string();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
            });
            let account = Account {
                issuer,
                home: std::env::temp_dir(),
            };
            let meta = metadata(&Client::new(&account), &account).unwrap();
            server.join().unwrap();
            assert_eq!(meta.taste_beta, *expect_beta, "{label}");
            assert_eq!(meta.taste, !*expect_beta, "{label}");
            let requested = scopes(&meta);
            assert_eq!(
                requested.split_whitespace().any(|s| s == TASTE_READ_SCOPE),
                !*expect_beta,
                "{label}: {requested}"
            );
            assert_eq!(
                requested.split_whitespace().any(|s| s == "taste:write"),
                !*expect_beta,
                "{label}: {requested}"
            );
            assert!(
                requested.split_whitespace().any(|s| s == "needs-you:read"),
                "{label}: {requested}"
            );
        }
    }

    #[test]
    fn failed_or_mismatched_metadata_clears_cached_critique_uploads_flag() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let cases: &[(&str, &str, &str)] = &[
            ("http 500", "HTTP/1.1 500 Internal Server Error", "{}"),
            (
                "mismatched issuer",
                "HTTP/1.1 200 OK",
                r#"{"issuer":"https://evil.example","impeccable_critique_uploads":true}"#,
            ),
            (
                "incomplete endpoints",
                "HTTP/1.1 200 OK",
                r#"{"issuer":"__ISSUER__","code_challenge_methods_supported":["S256"],"authorization_response_iss_parameter_supported":true,"impeccable_critique_uploads":true}"#,
            ),
        ];

        for (label, status, body_tpl) in cases {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let issuer = format!("http://{addr}");
            let body = body_tpl.replace("__ISSUER__", &issuer);
            let status = (*status).to_string();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let _ = write!(
                    stream,
                    "{status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len(),
                );
            });
            let home = std::env::temp_dir().join(format!(
                "oauth-meta-fail-clear-{}",
                random_b64(12)
            ));
            let account = Account {
                issuer,
                home: home.clone(),
            };
            crate::critiques::keep_uploads_offered(&account, true, true);
            assert!(crate::critiques::uploads_offered_for(&account), "{label}: seeded true");
            assert!(metadata(&Client::new(&account), &account).is_err(), "{label}: must error");
            server.join().unwrap();
            assert!(
                !crate::critiques::uploads_offered_for(&account),
                "{label}: failed/invalid metadata must overwrite cached true with false"
            );
            let _ = std::fs::remove_dir_all(&home);
        }
    }
}
