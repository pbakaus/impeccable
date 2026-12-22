//! HTTP to the account service. Nothing here logs a request: bodies carry
//! codes, verifiers and tokens, and errors keep only a status and the
//! service's machine-readable `error` code.

use crate::config::{self, Account};
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    /// The service answered with a status; `code` is its `error` field,
    /// `field` its optional `field` identifier and `why` its optional `why`
    /// (which of the code's cases it was), when each is a plain token.
    /// `apps` is the app keys a journeys `no-app` refusal lists, each a
    /// plain token; empty for every other answer.
    Status {
        status: u16,
        code: Option<String>,
        field: Option<String>,
        why: Option<String>,
        apps: Vec<String>,
    },
    /// No answer (DNS, connect, TLS, timeout), or an answer we could not read.
    Network(String),
}

impl ApiError {
    pub fn code(&self) -> Option<&str> {
        match self {
            ApiError::Status { code, .. } => code.as_deref(),
            ApiError::Network(_) => None,
        }
    }
    pub fn field(&self) -> Option<&str> {
        match self {
            ApiError::Status { field, .. } => field.as_deref(),
            ApiError::Network(_) => None,
        }
    }
    pub fn why(&self) -> Option<&str> {
        match self {
            ApiError::Status { why, .. } => why.as_deref(),
            ApiError::Network(_) => None,
        }
    }
    /// A signed-in person with no plan (a lapsed trial, an abandoned Checkout): every CLI
    /// route answers `403 {"error":"not_entitled"}` (REN-3034). Background uploads skip it quietly.
    pub fn not_entitled(&self) -> bool {
        matches!(self, ApiError::Status { status: 403, code: Some(c), .. } if c == "not_entitled")
    }
    pub fn status(&self) -> Option<u16> {
        match self {
            ApiError::Status { status, .. } => Some(*status),
            ApiError::Network(_) => None,
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Status {
                status,
                code: Some(code),
                field: Some(field),
                ..
            } => write!(f, "{code}: {field} (HTTP {status})"),
            ApiError::Status {
                status,
                code: Some(code),
                field: None,
                ..
            } => write!(f, "{code} (HTTP {status})"),
            ApiError::Status {
                status,
                code: None,
                field: Some(field),
                ..
            } => write!(f, "field {field} (HTTP {status})"),
            ApiError::Status {
                status,
                code: None,
                field: None,
                ..
            } => write!(f, "HTTP {status}"),
            ApiError::Network(e) => f.write_str(e),
        }
    }
}

/// Every request goes to the account service's own origin: a URL read back
/// from `state.json` or from metadata is checked here, at the boundary,
/// before any code, token or verifier is attached to it.
pub struct Client {
    /// The agent and when it last started a request. Its pool keeps connections between requests.
    agent: std::sync::Mutex<(ureq::Agent, std::time::Instant)>,
    build: Box<dyn Fn() -> ureq::Agent + Send + Sync>,
    /// How long a pooled connection may sit unused before the next request opens a new one instead.
    idle: Duration,
    origin: String,
}

/// A connection the pool has held longer than this is never reused. A server closes an idle connection after a few
/// seconds to a few minutes, and the system (or a router, VPN or proxy on the way) can then reset it: macOS does
/// about a minute after the close. ureq's check of a pooled connection fails the whole request on a reset instead of
/// opening a new one, so a request after a long pause (a person reading the consent page before the code exchange,
/// an MCP server idle between tool calls) could fail without ever reaching the service. Within this window a
/// server's close is seen as a clean close, which ureq handles.
const POOL_IDLE: Duration = Duration::from_secs(20);

/// Largest JSON answer read from the service.
const MAX_JSON: u64 = 1024 * 1024;
/// The whole of one request, connect to last byte: a service that trickles
/// bytes cannot hold a caller (and the sign-in lock it may hold) for longer.
pub const REQUEST_DEADLINE: Duration = Duration::from_secs(60);

impl Client {
    pub fn new(account: &Account) -> Client {
        Client::with_deadline(account, REQUEST_DEADLINE)
    }

    pub fn with_deadline(account: &Account, deadline: Duration) -> Client {
        Client::with_pool_idle(account, deadline, POOL_IDLE)
    }

    fn with_pool_idle(account: &Account, deadline: Duration, idle: Duration) -> Client {
        let (loopback, issuer) = (account.is_loopback(), account.issuer.clone());
        let build = move || Client::agent_for(loopback, &issuer, deadline);
        Client {
            agent: std::sync::Mutex::new((build(), std::time::Instant::now())),
            build: Box::new(build),
            idle,
            origin: account.issuer.clone(),
        }
    }

    /// The agent for this request: a new one, with an empty pool, when the last request started longer ago than
    /// [`POOL_IDLE`].
    fn agent(&self) -> ureq::Agent {
        let mut held = self.agent.lock().unwrap_or_else(|e| e.into_inner());
        let now = std::time::Instant::now();
        if now.duration_since(held.1) > self.idle {
            held.0 = (self.build)();
        }
        held.1 = now;
        held.0.clone()
    }

    fn agent_for(loopback: bool, issuer: &str, deadline: Duration) -> ureq::Agent {
        // A loopback rehearsal must not be sent to a corporate proxy, and
        // its names never reach a resolver: plain HTTP is allowed for them
        // only because they cannot leave the machine.
        let builder = if loopback {
            ureq::AgentBuilder::new().resolver(resolve_loopback)
        } else {
            // Every request stays on the issuer's origin (`checked`), so its
            // host decides the NO_PROXY match for the whole client.
            impeccable_context::http::agent_builder(issuer)
        };
        // ureq 2 gives timeout_connect precedence over its overall timeout.
        // DNS remains synchronous and unbounded in ureq; this cap bounds the
        // connect operation, not resolution. Never move a report upload to a detached
        // worker: it could transmit after the caller's timeout or opt-out.
        builder
            .timeout_connect(deadline.min(Duration::from_secs(10)))
            .timeout_read(deadline.min(Duration::from_secs(30)))
            .timeout(deadline)
            .user_agent(concat!("impeccable/", env!("CARGO_PKG_VERSION")))
            .redirects(0)
            .build()
    }

    fn checked(&self, url: &str) -> Result<(), ApiError> {
        if config::on_origin(url, &self.origin) {
            Ok(())
        } else {
            Err(ApiError::Network(
                "refused a request outside the account service".into(),
            ))
        }
    }

    pub fn get_json(&self, url: &str, bearer: Option<&str>) -> Result<serde_json::Value, ApiError> {
        self.get_json_with(url, bearer, &[])
    }

    /// [`Client::get_json`] with extra request headers.
    pub fn get_json_with(
        &self,
        url: &str,
        bearer: Option<&str>,
        headers: &[(&str, &str)],
    ) -> Result<serde_json::Value, ApiError> {
        self.checked(url)?;
        let mut req = self.agent().get(url).set("accept", "application/json");
        for (name, value) in headers {
            req = req.set(name, value);
        }
        if let Some(token) = bearer {
            req = req.set("authorization", &bearer_header(token)?);
        }
        json_body(req.call())
    }

    /// Conditional taste read. A 304 has no JSON body.
    pub fn get_taste(
        &self, url: &str, bearer: &str, etag: Option<&str>,
    ) -> Result<(u16, Option<String>, serde_json::Value), ApiError> {
        self.get_conditional(url, bearer, etag, &[])
    }

    /// Conditional authenticated GET with optional `If-None-Match` and extra
    /// headers. A 304 has no JSON body.
    pub fn get_conditional(
        &self,
        url: &str,
        bearer: &str,
        etag: Option<&str>,
        headers: &[(&str, &str)],
    ) -> Result<(u16, Option<String>, serde_json::Value), ApiError> {
        self.get_conditional_bounded(url, bearer, etag, headers, MAX_JSON)
    }

    /// [`Client::get_conditional`] with an explicit response-body byte cap:
    /// streams at most `max_bytes + 1` bytes and refuses larger answers before
    /// JSON parsing.
    pub fn get_conditional_bounded(
        &self,
        url: &str,
        bearer: &str,
        etag: Option<&str>,
        headers: &[(&str, &str)],
        max_bytes: u64,
    ) -> Result<(u16, Option<String>, serde_json::Value), ApiError> {
        self.checked(url)?;
        let mut req = self.agent().get(url)
            .set("accept", "application/json")
            .set("authorization", &bearer_header(bearer)?);
        if let Some(etag) = etag { req = req.set("if-none-match", etag); }
        for (name, value) in headers {
            req = req.set(name, value);
        }
        let resp = req.call().map_err(classify)?;
        let status = resp.status();
        let etag = resp.header("etag").map(str::to_string);
        let body = if status == 304 {
            serde_json::Value::Null
        } else {
            let mut buf = Vec::new();
            resp.into_reader()
                .take(max_bytes + 1)
                .read_to_end(&mut buf)
                .map_err(read_error)?;
            if buf.len() as u64 > max_bytes {
                return Err(ApiError::Network(TOO_LARGE.into()));
            }
            serde_json::from_slice(&buf).map_err(|_| ApiError::Network(NOT_JSON.into()))?
        };
        Ok((status, etag, body))
    }

    pub fn post_form(
        &self,
        url: &str,
        form: &[(&str, &str)],
    ) -> Result<serde_json::Value, ApiError> {
        self.checked(url)?;
        let req = self.agent().post(url).set("accept", "application/json");
        json_body(req.send_form(form))
    }

    /// A form POST whose answer has no body worth reading (revocation).
    pub fn post_form_empty(&self, url: &str, form: &[(&str, &str)]) -> Result<(), ApiError> {
        self.checked(url)?;
        self.agent()
            .post(url)
            .send_form(form)
            .map(|_| ())
            .map_err(classify)
    }

    pub fn post_json(
        &self,
        url: &str,
        bearer: &str,
        body: serde_json::Value,
    ) -> Result<serde_json::Value, ApiError> {
        self.post_json_with(url, bearer, body, &[])
    }

    /// [`Client::post_json`] with extra request headers.
    pub fn post_json_with(
        &self,
        url: &str,
        bearer: &str,
        body: serde_json::Value,
        headers: &[(&str, &str)],
    ) -> Result<serde_json::Value, ApiError> {
        self.checked(url)?;
        let mut req = self
            .agent()
            .post(url)
            .set("accept", "application/json")
            .set("authorization", &bearer_header(bearer)?);
        for (name, value) in headers {
            req = req.set(name, value);
        }
        json_body(req.send_json(body))
    }

    /// PUT `body` to a signed address on the account service (its token is in the URL, so no bearer is sent), with
    /// its exact length and type; the JSON answer. An artifact asset's upload (REN-2123).
    pub fn put_bytes(&self, url: &str, content_type: &str, body: &[u8]) -> Result<serde_json::Value, ApiError> {
        self.checked(url)?;
        let req = self.agent().put(url).set("accept", "application/json").set("content-type", content_type);
        json_body(req.send_bytes(body))
    }

    /// The account service's origin every request stays on.
    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// Critique frame upload: authenticated, same-origin, exact byte length.
    pub fn post_capture(&self, url: &str, bearer: &str, body: &[u8]) -> Result<serde_json::Value, ApiError> {
        self.checked(url)?;
        json_body(self.agent().post(url)
            .set("authorization", &bearer_header(bearer)?)
            .set("content-type", "image/webp")
            .set("content-length", &body.len().to_string())
            .send_bytes(body))
    }

    /// GET returning the raw body (at most `max` bytes) and one named header.
    pub fn get_bytes(
        &self,
        url: &str,
        bearer: &str,
        header: Option<&str>,
        max: u64,
    ) -> Result<(Vec<u8>, Option<String>), ApiError> {
        self.checked(url)?;
        let resp = self
            .agent()
            .get(url)
            .set("authorization", &bearer_header(bearer)?)
            .call()
            .map_err(classify)?;
        let value = header.and_then(|h| resp.header(h)).map(str::to_string);
        let mut buf = Vec::new();
        resp.into_reader()
            .take(max + 1)
            .read_to_end(&mut buf)
            .map_err(read_error)?;
        if buf.len() as u64 > max {
            return Err(ApiError::Network(TOO_LARGE.into()));
        }
        Ok((buf, value))
    }
}

/// What a 2xx answer that is not JSON reads as: the service did answer.
pub const NOT_JSON: &str = "the service sent an answer that is not JSON";
/// What an answer past the size this client reads reads as: the service did answer.
pub const TOO_LARGE: &str = "answer too large";

fn json_body(result: Result<ureq::Response, ureq::Error>) -> Result<serde_json::Value, ApiError> {
    let resp = result.map_err(classify)?;
    let mut buf = Vec::new();
    resp.into_reader()
        .take(MAX_JSON + 1)
        .read_to_end(&mut buf)
        .map_err(read_error)?;
    if buf.len() as u64 > MAX_JSON {
        return Err(ApiError::Network(TOO_LARGE.into()));
    }
    serde_json::from_slice(&buf)
        .map_err(|_| ApiError::Network(NOT_JSON.into()))
}

fn classify(e: ureq::Error) -> ApiError {
    match e {
        ureq::Error::Status(status, resp) => {
            let mut buf = Vec::new();
            let _ = resp.into_reader().take(16 * 1024).read_to_end(&mut buf);
            let parsed = serde_json::from_slice::<serde_json::Value>(&buf).ok();
            let plain = |key: &str| {
                parsed
                    .as_ref()
                    .and_then(|v| v.get(key).and_then(|c| c.as_str()).map(str::to_string))
                    .filter(|c| {
                        c.len() <= 64
                            && c.bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                    })
            };
            let (code, why) = (plain("error"), plain("why"));
            let field = parsed
                .as_ref()
                .and_then(|v| v.get("field").and_then(|c| c.as_str()).map(str::to_string))
                .filter(|c| {
                    !c.is_empty()
                        && c.len() <= 64
                        && c.bytes().all(|b| {
                            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
                        })
                });
            let apps = parsed
                .as_ref()
                .and_then(|v| v.get("apps").and_then(|a| a.as_array()))
                .into_iter()
                .flatten()
                .take(50)
                .filter_map(|a| a.get("key").and_then(|k| k.as_str()))
                .filter(|k| {
                    (1..=80).contains(&k.len())
                        && k.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                })
                .map(str::to_string)
                .collect();
            ApiError::Status {
                status,
                code,
                field,
                why,
                apps,
            }
        }
        // Never the transport's own text: ureq quotes a rejected header
        // line whole, and that line can be `authorization: Bearer <token>`.
        ureq::Error::Transport(t) => ApiError::Network(transport_reason(t.kind()).into()),
    }
}

fn transport_reason(kind: ureq::ErrorKind) -> &'static str {
    use ureq::ErrorKind::*;
    match kind {
        Dns => "could not resolve the account service",
        ConnectionFailed => "could not connect to the account service",
        ProxyConnect | ProxyUnauthorized | InvalidProxyUrl => "the proxy refused the connection",
        Io => "the connection to the account service failed or timed out",
        _ => "the request to the account service failed",
    }
}

fn read_error(e: std::io::Error) -> ApiError {
    ApiError::Network(match e.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => {
            "the account service took too long to answer".into()
        }
        _ => "the connection to the account service failed".into(),
    })
}

/// `Bearer <token>` for an RFC 6750 b64token, and nothing else: a token with
/// a control character or space would make the HTTP layer reject (and quote)
/// the header.
fn bearer_header(token: &str) -> Result<String, ApiError> {
    if valid_token(token) {
        Ok(format!("Bearer {token}"))
    } else {
        Err(ApiError::Network(
            "the account service issued a malformed token".into(),
        ))
    }
}

/// The longest token the client accepts. Both tokens and their metadata
/// must fit one Windows Credential Manager blob ([`crate::store::MAX_SECRET`]),
/// so a sign-in the browser step completed can always be saved. The service's
/// tokens are far shorter (a signed access token is about 450 bytes).
pub const MAX_TOKEN: usize = 1024;

pub fn valid_token(token: &str) -> bool {
    let body = token.trim_end_matches('=');
    !body.is_empty()
        && token.len() <= MAX_TOKEN
        && body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~+/".contains(&b))
}

/// An agent for a loopback service other than the account service (a local
/// dev server's own pages): loopback names only, no proxy, no redirects.
pub fn loopback_agent(deadline: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .resolver(resolve_loopback)
        .timeout_connect(deadline)
        .timeout(deadline)
        .user_agent(concat!("impeccable/", env!("CARGO_PKG_VERSION")))
        .redirects(0)
        .build()
}

/// Loopback rehearsal names resolve to loopback, without a resolver
/// (RFC 6761 section 6.3); any other name is refused rather than looked up.
fn resolve_loopback(netloc: &str) -> std::io::Result<Vec<SocketAddr>> {
    let refuse = || std::io::Error::new(std::io::ErrorKind::Other, "not a loopback host");
    let (host, port) = netloc.rsplit_once(':').ok_or_else(refuse)?;
    let port: u16 = port.parse().map_err(|_| refuse())?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let ips: Vec<IpAddr> = if host == "localhost" || host.ends_with(".localhost") {
        vec![Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()]
    } else {
        match host.parse::<IpAddr>() {
            Ok(ip) if ip.is_loopback() => vec![ip],
            _ => return Err(refuse()),
        }
    };
    Ok(ips
        .into_iter()
        .map(|ip| SocketAddr::new(ip, port))
        .collect())
}

/// Whether `raw` is a plain HTTP URL pointing strictly at a loopback host
/// with an explicit non-zero port and no userinfo.
pub fn is_loopback_http_redirect(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw) else {
        return false;
    };
    if parsed.scheme() != "http" {
        return false;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    if !parsed.port().is_some_and(|p| p != 0) {
        return false;
    }
    match parsed.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
        None => false,
    }
}

/// Plain HTTP GET to a strictly loopback URL, never following redirects and
/// never consulting system DNS or proxy settings. Never quotes the URL in
/// errors (it may carry a one-use authorization code).
pub fn get_loopback_no_redirect(raw: &str, timeout: Duration) -> Result<(), &'static str> {
    if !is_loopback_http_redirect(raw) {
        return Err("invalid_redirect");
    }
    let agent = ureq::AgentBuilder::new()
        .resolver(resolve_loopback)
        .redirects(0)
        .timeout_connect(timeout.min(Duration::from_secs(5)))
        .timeout_read(timeout)
        .timeout(timeout)
        .user_agent(concat!("impeccable/", env!("CARGO_PKG_VERSION")))
        .build();
    match agent.get(raw).call() {
        Ok(resp) => {
            let mut sink = [0u8; 4096];
            let _ = resp.into_reader().take(4096).read(&mut sink);
            Ok(())
        }
        Err(ureq::Error::Status(_, resp)) => {
            let mut sink = [0u8; 4096];
            let _ = resp.into_reader().take(4096).read(&mut sink);
            Ok(())
        }
        Err(ureq::Error::Transport(_)) => Err("callback_failed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A service that answers its first connection and leaves it to the pool, then resets that connection (as a
    /// system, router or proxy does to one left idle), and answers every later connection once. The requests it
    /// was asked, in order.
    #[cfg(unix)]
    fn resetting_service() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>, std::thread::JoinHandle<()>) {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::io::AsRawFd;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        // Two connections at most: the pooled one and the one a fresh pool opens. The caller wakes it with an empty
        // connection when fewer come, and joins it.
        let server = std::thread::spawn(move || {
            for (n, stream) in listener.incoming().flatten().take(2).enumerate() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                let _ = reader.read_line(&mut line);
                let mut len = 0;
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                        break;
                    }
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; len];
                let _ = reader.read_exact(&mut body);
                log.lock().unwrap().push(line.trim().to_string());
                let mut s = stream;
                let close = if n == 0 { "" } else { "connection: close\r\n" };
                let _ = write!(s, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 2\r\n{close}\r\n{{}}");
                let _ = s.flush();
                if n == 0 {
                    std::thread::sleep(Duration::from_millis(100));
                    // A linger of zero makes the close a reset.
                    let linger = libc::linger { l_onoff: 1, l_linger: 0 };
                    unsafe {
                        libc::setsockopt(
                            s.as_raw_fd(),
                            libc::SOL_SOCKET,
                            libc::SO_LINGER,
                            &linger as *const _ as *const libc::c_void,
                            std::mem::size_of::<libc::linger>() as libc::socklen_t,
                        );
                    }
                    drop(reader);
                    drop(s);
                }
            }
        });
        (origin, seen, server)
    }

    #[cfg(unix)]
    #[test]
    fn a_request_after_a_pause_never_rides_a_connection_reset_while_idle() {
        // Catches: `login` failing when the person spends a minute in the browser before Connect. The metadata read
        // left a connection in the pool; the system reset it about a minute after the server closed it; ureq's check
        // of that pooled connection then failed the code exchange, which never reached the service.
        let exchange = |idle: Duration| {
            let (origin, seen, server) = resetting_service();
            let account = Account { issuer: origin.clone(), home: std::path::PathBuf::from("/unused") };
            let client = Client::with_pool_idle(&account, REQUEST_DEADLINE, idle);
            let meta = client.get_json(&format!("{origin}/meta"), None);
            std::thread::sleep(Duration::from_millis(400));
            let answer = client.post_form(&format!("{origin}/token"), &[("grant_type", "authorization_code")]);
            // Ends the server: an empty connection when the second never came (refused once it has).
            let _ = std::net::TcpStream::connect(origin.trim_start_matches("http://"));
            server.join().unwrap();
            assert!(meta.is_ok(), "{meta:?}");
            let reached = seen.lock().unwrap().iter().any(|l| l == "POST /token HTTP/1.1");
            (answer, reached)
        };
        // The fix: past the idle window, a new connection.
        let (answer, reached) = exchange(Duration::from_millis(200));
        assert!(answer.is_ok() && reached, "{answer:?}");
        // The test reproduces the failure: reusing the reset connection fails before the request is sent.
        let (answer, reached) = exchange(Duration::from_secs(3600));
        assert!(answer.is_err() && !reached, "{answer:?}");
    }

    #[test]
    fn loopback_names_never_reach_a_resolver() {
        let v4: SocketAddr = "127.0.0.1:8787".parse().unwrap();
        assert!(resolve_loopback("api.localhost:8787")
            .unwrap()
            .contains(&v4));
        assert!(resolve_loopback("localhost:8787").unwrap().contains(&v4));
        assert_eq!(resolve_loopback("127.0.0.1:8787").unwrap(), vec![v4]);
        assert!(resolve_loopback("[::1]:8787").unwrap()[0]
            .ip()
            .is_loopback());
        assert!(resolve_loopback("10.0.0.1:8787").is_err());
        assert!(resolve_loopback("api.impeccable.style:443").is_err());
    }

    // Catches an artifact asset's upload sent with a bearer (its token is in the URL), without its exact length or
    // type, or to another origin; and its answer not read.
    #[test]
    fn put_bytes_sends_exactly_the_bytes_and_no_credential() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = Vec::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                head.push(line.trim_end().to_ascii_lowercase());
            }
            let len: usize = head.iter().find_map(|h| h.strip_prefix("content-length: ")).unwrap().parse().unwrap();
            let mut body = vec![0u8; len];
            std::io::Read::read_exact(&mut reader, &mut body).unwrap();
            let reply = "{\"key\":\"k\"}";
            write!(&stream, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{reply}", reply.len()).unwrap();
            (head, body)
        });
        let account = Account { issuer: format!("http://127.0.0.1:{port}"), home: std::env::temp_dir() };
        let client = Client::new(&account);
        let url = format!("http://127.0.0.1:{port}/api/artifacts/asset?token=t");
        assert_eq!(client.put_bytes(&url, "image/png", b"12345").unwrap()["key"], "k");
        let (head, body) = server.join().unwrap();
        assert!(head[0].starts_with("put /api/artifacts/asset?token=t "), "{head:?}");
        assert!(head.contains(&"content-type: image/png".to_string()) && head.contains(&"content-length: 5".to_string()), "{head:?}");
        assert!(!head.iter().any(|h| h.starts_with("authorization")), "{head:?}");
        assert_eq!(body, b"12345");
        // Off the account's origin it never leaves.
        assert!(client.put_bytes("https://elsewhere.example/u", "image/png", b"x").is_err());
    }

    #[test]
    fn a_token_with_a_control_character_is_refused_without_quoting_it() {
        let err = bearer_header("abc.def\n").unwrap_err();
        assert!(!err.to_string().contains("abc.def"), "{err}");
        assert!(bearer_header("eyJhbGc.eyJzdWI.sig-_~+/==").is_ok());
        assert!(!valid_token(""));
        assert!(!valid_token("has space"));
    }

    #[test]
    fn requests_off_the_account_origin_are_refused() {
        let account = Account {
            issuer: "http://127.0.0.1:1".into(),
            home: std::env::temp_dir(),
        };
        let client = Client::new(&account);
        let err = client
            .post_form_empty("https://attacker.example/revoke", &[("token", "t")])
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "refused a request outside the account service"
        );
    }

    #[test]
    fn loopback_http_redirect_accepts_only_loopback_http_with_port() {
        assert!(is_loopback_http_redirect("http://127.0.0.1:54321/callback?code=abc"));
        assert!(is_loopback_http_redirect("http://[::1]:54321/callback?code=abc"));
        assert!(is_loopback_http_redirect("http://localhost:54321/callback?code=abc"));
        assert!(!is_loopback_http_redirect("https://127.0.0.1:54321/callback?code=abc"));
        assert!(!is_loopback_http_redirect("http://127.0.0.1/callback?code=abc"));
        assert!(!is_loopback_http_redirect("http://user:pass@127.0.0.1:54321/callback"));
        assert!(!is_loopback_http_redirect("http://example.com:8080/callback"));
        assert!(!is_loopback_http_redirect("http://0.0.0.0:54321/callback"));
        assert!(!is_loopback_http_redirect("http://sub.localhost:54321/callback"));
        assert_eq!(
            get_loopback_no_redirect("https://evil.example/cb?code=SECRET", Duration::from_secs(1)),
            Err("invalid_redirect")
        );
    }
}
