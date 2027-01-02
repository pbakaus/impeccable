//! Single sign-in handoff from `impeccable loop connect` to a running Loop app.
//!
//! When the CLI is already signed in and Loop is running on this Mac, connect
//! asks Loop over its per-channel local socket (`signin.sock`, mode 0600, same
//! uid) to start its normal OAuth flow without opening a browser, exchanges the
//! authorization URL's query via `POST /cli/v1/loop/sign-in` using the CLI's
//! own bearer token, completes Loop's loopback callback with a plain GET that
//! never follows redirects off loopback, and reads the socket to EOF for
//! `{"signedIn":true}`.
//!
//! Never prints or logs the redirect URL (it carries a one-use code), and never
//! fails `loop connect`: on any refusal or when Loop is not running, Loop falls
//! back to its browser sign-in.

use impeccable_common::Io;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// CLI has no stored session for the target account: nothing attempted.
    NotSignedIn,
    /// Loop replied `{"refused":"signed-in"}`: already signed in.
    AlreadySignedIn,
    /// Loop confirmed `{"signedIn":true}` on the socket before EOF.
    SignedIn(Option<String>),
    /// Loop wasn't running, refused (`busy`), server refused (4xx), or
    /// handoff didn't complete: Loop falls back to browser sign-in.
    Fallback,
}

/// The one user-facing line `loop connect` appends for `outcome`, if any.
pub(crate) fn message(outcome: &Outcome) -> Option<String> {
    match outcome {
        Outcome::SignedIn(Some(login)) => Some(format!("Loop is signed in as {login}.\n")),
        Outcome::SignedIn(None) => Some("Loop is signed in.\n".to_string()),
        Outcome::Fallback => Some("Loop will ask you to sign in once in the browser.\n".to_string()),
        Outcome::AlreadySignedIn | Outcome::NotSignedIn => None,
    }
}

/// The per-channel folder name under `~/Library/Application Support/Impeccable Loop/`.
#[cfg(target_os = "macos")]
pub(crate) fn channel_for(issuer: &str) -> &'static str {
    if issuer == impeccable_account::config::DEFAULT_ACCOUNT_URL {
        "prod"
    } else if issuer == "https://api.impeccable-staging.style" {
        "staging"
    } else {
        "dev"
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn socket_ready(_home: &Path, _issuer: &str) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn handoff(_io: &Io, _home: &Path, _account_url: &str) -> Outcome {
    Outcome::NotSignedIn
}

/// Whether Loop's per-channel `signin.sock` exists with verified ownership and
/// 0700/0600 permissions, without opening a connection yet.
#[cfg(target_os = "macos")]
pub(crate) fn socket_ready(home: &Path, issuer: &str) -> bool {
    let sock = home
        .join("Library/Application Support/Impeccable Loop")
        .join(channel_for(issuer))
        .join("signin.sock");
    verify_socket_paths(&sock)
}

#[cfg(target_os = "macos")]
pub(crate) fn handoff(io: &Io, home: &Path, account_url: &str) -> Outcome {
    let mut env = io.env.clone();
    env.insert("IMPECCABLE_ACCOUNT_URL".into(), account_url.to_string());
    let Ok(account) = impeccable_account::config::Account::from_env(&env) else {
        return Outcome::NotSignedIn;
    };
    handoff_for_account(&account, home)
}

#[cfg(target_os = "macos")]
fn handoff_for_account(account: &impeccable_account::config::Account, home: &Path) -> Outcome {
    let sock = home
        .join("Library/Application Support/Impeccable Loop")
        .join(channel_for(&account.issuer))
        .join("signin.sock");
    handoff_at(account, &sock)
}

#[cfg(target_os = "macos")]
fn handoff_at(account: &impeccable_account::config::Account, sock: &Path) -> Outcome {
    use impeccable_account::http::ApiError;
    use impeccable_account::session::{Session, SessionError};
    use serde_json::Value;
    use std::io::{BufReader, Write};
    use std::time::{Duration, Instant};

    let Ok(mut session) = Session::load_quietly(account) else {
        return Outcome::NotSignedIn;
    };

    let Some(mut stream) = connect_verified_socket(sock) else {
        return Outcome::Fallback;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    if stream.write_all(b"{\"type\":\"sign-in-start\"}\n").is_err() || stream.flush().is_err() {
        return Outcome::Fallback;
    }

    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return Outcome::Fallback,
    });
    let Some(first_line) = read_bounded_line(&mut reader, 8192, Instant::now() + Duration::from_secs(5)) else {
        return Outcome::Fallback;
    };
    let Ok(reply) = serde_json::from_str::<Value>(&first_line) else {
        return Outcome::Fallback;
    };
    if let Some(refused) = reply.get("refused").and_then(Value::as_str) {
        return if refused == "signed-in" {
            Outcome::AlreadySignedIn
        } else {
            Outcome::Fallback
        };
    }
    let Some(authorize) = reply.get("authorize").and_then(Value::as_str) else {
        return Outcome::Fallback;
    };
    let Some((query, expected_redirect)) =
        extract_authorize_query_and_redirect(authorize, account.is_loopback())
    else {
        send_refused(&mut stream, "invalid_authorize");
        return Outcome::Fallback;
    };
    let mac_id = reply
        .get("mac_id")
        .and_then(Value::as_str)
        .filter(|s| valid_mac_id(s));

    // Keep `stream` open through POST and the loopback GET: closing early tells
    // Loop we gave up and opens the browser. Never put `mac_id` in any URL or log.
    let endpoint = format!("{}/cli/v1/loop/sign-in", account.issuer);
    let body = sign_in_body(&query, mac_id);
    let post = session.call(|client, token| {
        client.post_json(&endpoint, token, body.clone())
    });
    let resp = match post {
        Ok(v) => v,
        Err(SessionError::Api(ApiError::Status { status, code, .. })) => {
            let fallback = format!("http_{status}");
            send_refused(&mut stream, code.as_deref().unwrap_or(&fallback));
            return Outcome::Fallback;
        }
        Err(SessionError::Expired) => {
            send_refused(&mut stream, "session_expired");
            return Outcome::Fallback;
        }
        Err(_) => {
            send_refused(&mut stream, "server_error");
            return Outcome::Fallback;
        }
    };

    let Some(redirect) = resp.get("redirect").and_then(Value::as_str) else {
        send_refused(&mut stream, "invalid_redirect");
        return Outcome::Fallback;
    };
    if !redirect_matches_expected(redirect, &expected_redirect) {
        send_refused(&mut stream, "invalid_redirect");
        return Outcome::Fallback;
    }

    let login = resp
        .get("login")
        .and_then(Value::as_str)
        .and_then(clean_login);

    if let Err(reason) =
        impeccable_account::http::get_loopback_no_redirect(redirect, Duration::from_secs(30))
    {
        send_refused(&mut stream, reason);
        return Outcome::Fallback;
    }

    // Don't trust the loopback HTTP status: read the socket to EOF for
    // `{"signedIn":true}` within a single overall deadline.
    let (signed_in, mut login) =
        read_completion(&mut reader, Instant::now() + Duration::from_secs(15), login);
    if !signed_in {
        return Outcome::Fallback;
    }
    if login.is_none() {
        login = lookup_login(&session, account, Duration::from_secs(3));
    }
    Outcome::SignedIn(login)
}

#[cfg(target_os = "macos")]
fn read_completion(
    reader: &mut std::io::BufReader<std::os::unix::net::UnixStream>,
    deadline: std::time::Instant,
    mut login: Option<String>,
) -> (bool, Option<String>) {
    let mut signed_in = false;
    let mut total_read: usize = 0;
    while total_read < 16384 {
        let Some(line) = read_bounded_line(reader, 8192, deadline) else {
            break;
        };
        total_read += line.len() + 1;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
            if v.get("signedIn") == Some(&serde_json::Value::Bool(true)) {
                signed_in = true;
            }
            if login.is_none() {
                login = v
                    .get("login")
                    .and_then(serde_json::Value::as_str)
                    .and_then(clean_login);
            }
        }
    }
    (signed_in, login)
}

#[cfg(target_os = "macos")]
fn lookup_login(
    session: &impeccable_account::session::Session,
    account: &impeccable_account::config::Account,
    limit: std::time::Duration,
) -> Option<String> {
    let token = session.existing_access_token()?.to_string();
    let account = account.clone();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let url = format!("{}/cli/v1/setup", account.issuer);
        let login = impeccable_account::http::Client::with_deadline(&account, limit)
            .get_json(&url, Some(&token))
            .ok()
            .and_then(|v| {
                v.get("person")
                    .and_then(|p| p.get("login"))
                    .and_then(serde_json::Value::as_str)
                    .and_then(clean_login)
            });
        let _ = tx.send(login);
    });
    rx.recv_timeout(limit).ok().flatten()
}

#[cfg(target_os = "macos")]
fn my_uid() -> u32 {
    unsafe { libc::getuid() as u32 }
}

#[cfg(target_os = "macos")]
fn dir_entry_trusted(is_symlink: bool, is_dir: bool, uid: u32, mode: u32, me: u32) -> bool {
    !is_symlink && is_dir && uid == me && (mode & 0o077) == 0
}

#[cfg(target_os = "macos")]
fn sock_entry_trusted(is_symlink: bool, is_socket: bool, uid: u32, mode: u32, me: u32) -> bool {
    !is_symlink && is_socket && uid == me && (mode & 0o077) == 0
}

#[cfg(target_os = "macos")]
fn verify_socket_paths(sock: &Path) -> bool {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};

    let me = my_uid();
    let Some(dir) = sock.parent() else {
        return false;
    };
    let Ok(dir_meta) = std::fs::symlink_metadata(dir) else {
        return false;
    };
    if !dir_entry_trusted(
        dir_meta.file_type().is_symlink(),
        dir_meta.is_dir(),
        dir_meta.uid(),
        dir_meta.mode(),
        me,
    ) {
        return false;
    }
    let Ok(sock_meta) = std::fs::symlink_metadata(sock) else {
        return false;
    };
    sock_entry_trusted(
        sock_meta.file_type().is_symlink(),
        sock_meta.file_type().is_socket(),
        sock_meta.uid(),
        sock_meta.mode(),
        me,
    )
}

/// Connect to `sock` only if its parent channel folder is a non-symlink 0700
/// dir owned by us, `sock` itself is a non-symlink 0600 socket owned by us,
/// and the connected peer runs as our uid.
#[cfg(target_os = "macos")]
fn connect_verified_socket(sock: &Path) -> Option<std::os::unix::net::UnixStream> {
    use std::os::unix::io::AsRawFd;
    use std::os::unix::net::UnixStream;

    if !verify_socket_paths(sock) {
        return None;
    }
    let me = my_uid();
    let stream = UnixStream::connect(sock).ok()?;
    let (mut uid, mut gid) = (0 as libc::uid_t, 0 as libc::gid_t);
    let ok = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } == 0;
    if !ok || uid as u32 != me {
        return None;
    }
    Some(stream)
}

#[cfg(target_os = "macos")]
fn send_refused(stream: &mut std::os::unix::net::UnixStream, reason: &str) {
    use std::io::Write;
    let safe_reason: String = reason
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(64)
        .collect();
    let reason = if safe_reason.is_empty() {
        "refused"
    } else {
        safe_reason.as_str()
    };
    let line = format!("{}\n", serde_json::json!({ "type": "sign-in-refused", "reason": reason }));
    let _ = stream.write_all(line.as_bytes());
    let _ = stream.flush();
}

#[cfg(target_os = "macos")]
fn read_bounded_line(
    reader: &mut std::io::BufReader<std::os::unix::net::UnixStream>,
    max: usize,
    deadline: std::time::Instant,
) -> Option<String> {
    use std::io::BufRead;
    let mut buf = Vec::new();
    loop {
        let remaining = deadline.checked_duration_since(std::time::Instant::now())?;
        if remaining.is_zero() {
            return None;
        }
        let _ = reader.get_ref().set_read_timeout(Some(remaining));
        let avail = reader.fill_buf().ok()?;
        if avail.is_empty() {
            return (!buf.is_empty()).then(|| String::from_utf8_lossy(&buf).into_owned());
        }
        if let Some(pos) = avail.iter().position(|&b| b == b'\n') {
            if buf.len() + pos > max {
                return None;
            }
            buf.extend_from_slice(&avail[..pos]);
            reader.consume(pos + 1);
            return Some(String::from_utf8_lossy(&buf).into_owned());
        }
        let n = avail.len();
        if buf.len() + n > max {
            return None;
        }
        buf.extend_from_slice(avail);
        reader.consume(n);
    }
}

#[cfg(target_os = "macos")]
fn extract_authorize_query_and_redirect(
    raw: &str,
    allow_http_loopback: bool,
) -> Option<(String, url::Url)> {
    let parsed = url::Url::parse(raw).ok()?;
    let is_loopback_host = match parsed.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
        None => false,
    };
    let scheme_ok = parsed.scheme() == "https"
        || (allow_http_loopback && parsed.scheme() == "http" && is_loopback_host);
    if !scheme_ok {
        return None;
    }
    let query = parsed.query()?;
    if query.is_empty() {
        return None;
    }
    // Require a single loopback `redirect_uri` in Loop's authorize URL so the
    // server's `{ redirect }` can be pinned to that exact origin and path.
    let mut redirects = parsed
        .query_pairs()
        .filter(|(k, _)| k == "redirect_uri")
        .map(|(_, v)| v.into_owned());
    let redirect_uri = redirects.next()?;
    if redirects.next().is_some() || !impeccable_account::http::is_loopback_http_redirect(&redirect_uri) {
        return None;
    }
    let expected = url::Url::parse(&redirect_uri).ok()?;
    Some((query.to_string(), expected))
}

#[cfg(target_os = "macos")]
fn redirect_matches_expected(redirect: &str, expected: &url::Url) -> bool {
    if !impeccable_account::http::is_loopback_http_redirect(redirect) {
        return false;
    }
    let Ok(actual) = url::Url::parse(redirect) else {
        return false;
    };
    actual.origin() == expected.origin() && actual.path() == expected.path()
}

#[cfg(target_os = "macos")]
fn valid_mac_id(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(target_os = "macos")]
fn sign_in_body(query: &str, mac_id: Option<&str>) -> serde_json::Value {
    match mac_id {
        Some(id) if valid_mac_id(id) => serde_json::json!({ "query": query, "mac_id": id }),
        _ => serde_json::json!({ "query": query }),
    }
}

#[cfg(target_os = "macos")]
fn clean_login(raw: &str) -> Option<String> {
    let s: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect();
    (!s.is_empty()).then_some(s)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use impeccable_account::config::Account;
    use impeccable_account::store::{Backend, Secret, State, Store};
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    fn make_signed_in_account(name: &str, issuer: &str) -> (std::path::PathBuf, Account) {
        let root = std::path::PathBuf::from(format!("/tmp/imp-si-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let env = HashMap::from([
            ("HOME".into(), root.display().to_string()),
            ("IMPECCABLE_HOME".into(), root.join(".impeccable").display().to_string()),
            ("IMPECCABLE_ACCOUNT_URL".into(), issuer.to_string()),
            ("IMPECCABLE_CREDENTIAL_STORE".into(), "file".into()),
        ]);
        let account = Account::from_env(&env).unwrap();
        let store = Store::new(&account);
        let lock = store.lock().unwrap();
        let state = State {
            taste: false,
            schema: 1,
            scopes: vec!["needs-you:write".into()],
            issuer: issuer.to_string(),
            generation: 1,
            signed_in: true,
            backend: Backend::File,
            token_endpoint: format!("{issuer}/oauth/token"),
            revocation_endpoint: None,
            login: 1,
            subject: None,
            signed_out_at: 0,
            file_until_signed: false,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
        };
        let secret = Secret {
            generation: 1,
            refresh_token: "rt_test".into(),
            access_token: "at_test_bearer_token".into(),
            access_expires_at: impeccable_account::session::now() + 3600,
        };
        store.save(&lock, &state, &secret).unwrap();
        (root, account)
    }

    fn bind_signin_sock(root: &Path, channel: &str) -> (std::path::PathBuf, UnixListener) {
        let dir = root
            .join("Library/Application Support/Impeccable Loop")
            .join(channel);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let sock = dir.join("signin.sock");
        let _ = std::fs::remove_file(&sock);
        let listener = UnixListener::bind(&sock).unwrap();
        std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o600)).unwrap();
        (sock, listener)
    }

    fn read_http_request(stream: &mut std::net::TcpStream) -> (String, String, String) {
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        let mut header_end = None;
        let mut content_len = 0usize;
        loop {
            let n = stream.read(&mut tmp).unwrap();
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
            if header_end.is_none() {
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = Some(pos + 4);
                    let head = String::from_utf8_lossy(&buf[..pos]);
                    for line in head.lines() {
                        if let Some((k, v)) = line.split_once(':') {
                            if k.eq_ignore_ascii_case("content-length") {
                                content_len = v.trim().parse().unwrap_or(0);
                            }
                        }
                    }
                }
            }
            if let Some(end) = header_end {
                if buf.len() >= end + content_len {
                    break;
                }
            }
        }
        let end = header_end.unwrap_or(buf.len());
        let head = String::from_utf8_lossy(&buf[..end]).into_owned();
        let first = head.lines().next().unwrap_or("").to_string();
        let body = String::from_utf8_lossy(&buf[end..]).into_owned();
        (first, head, body)
    }

    #[test]
    fn channel_mapping_matches_loop_contract() {
        assert_eq!(channel_for("https://api.impeccable.style"), "prod");
        assert_eq!(channel_for("https://api.impeccable-staging.style"), "staging");
        assert_eq!(channel_for("http://127.0.0.1:8787"), "dev");
    }

    #[test]
    fn authorize_query_validation_rejects_http_for_non_loopback() {
        let ok_url = "https://impeccable.style/app/oauth/authorize?client_id=impeccable-mac&redirect_uri=http%3A%2F%2F127.0.0.1%3A54321%2Fcallback&state=abc";
        let (q, expected) = extract_authorize_query_and_redirect(ok_url, false).unwrap();
        assert_eq!(q, "client_id=impeccable-mac&redirect_uri=http%3A%2F%2F127.0.0.1%3A54321%2Fcallback&state=abc");
        assert!(redirect_matches_expected("http://127.0.0.1:54321/callback?code=c&state=abc", &expected));
        assert!(!redirect_matches_expected("http://127.0.0.1:9999/callback?code=c", &expected));
        assert!(!redirect_matches_expected("http://127.0.0.1:54321/other?code=c", &expected));
        assert!(!redirect_matches_expected("http://localhost:54321/callback?code=c", &expected));

        assert!(extract_authorize_query_and_redirect("http://impeccable.style/app/oauth/authorize?redirect_uri=http%3A%2F%2F127.0.0.1%3A54321%2Fcallback", false).is_none());
        assert!(extract_authorize_query_and_redirect("http://localhost:8788/app/oauth/authorize?redirect_uri=http%3A%2F%2F127.0.0.1%3A54321%2Fcallback", false).is_none());
        assert!(extract_authorize_query_and_redirect("javascript://localhost/x?redirect_uri=http%3A%2F%2F127.0.0.1%3A54321%2Fcallback", true).is_none());
        assert!(extract_authorize_query_and_redirect("http://127.0.0.1:8788/app/oauth/authorize?redirect_uri=http%3A%2F%2F127.0.0.1%3A54321%2Fcallback", true).is_some());
        assert!(extract_authorize_query_and_redirect("https://impeccable.style/app/oauth/authorize?client_id=impeccable-mac", false).is_none());
        assert!(extract_authorize_query_and_redirect("https://impeccable.style/app/oauth/authorize?redirect_uri=https%3A%2F%2Fevil.example%2Fcb", false).is_none());
    }

    #[test]
    fn handoff_succeeds_keeps_socket_open_does_not_follow_302_and_resolves_login() {
        // Fake loopback callback listener (Loop's OAuth listener): returns 302 to an off-loopback URL
        // that must NOT be followed, and signals the socket thread to emit {"signedIn":true}.
        let cb_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let cb_port = cb_listener.local_addr().unwrap().port();
        let cb_seen_path = Arc::new(Mutex::new(String::new()));
        let (tx_done, rx_done) = std::sync::mpsc::channel::<()>();
        let cb_seen_clone = cb_seen_path.clone();
        let cb_thread = thread::spawn(move || {
            let (mut s, _) = cb_listener.accept().unwrap();
            let (first, _, _) = read_http_request(&mut s);
            *cb_seen_clone.lock().unwrap() = first;
            let resp = "HTTP/1.1 302 Found\r\nLocation: https://invalid.example/app/-/setup?signed-in=loop\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            s.write_all(resp.as_bytes()).unwrap();
            let _ = tx_done.send(());
        });

        // Fake account API server: handles POST /cli/v1/loop/sign-in and GET /cli/v1/setup.
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_port = api_listener.local_addr().unwrap().port();
        let api_url = format!("http://127.0.0.1:{api_port}");
        let posted = Arc::new(Mutex::new((String::new(), String::new())));
        let posted_clone = posted.clone();
        let api_thread = thread::spawn(move || {
            for _ in 0..2 {
                let (mut s, _) = api_listener.accept().unwrap();
                let (first, head, body) = read_http_request(&mut s);
                if first.starts_with("POST /cli/v1/loop/sign-in ") {
                    *posted_clone.lock().unwrap() = (head, body);
                    let payload = serde_json::json!({
                        "redirect": format!("http://127.0.0.1:{cb_port}/callback?code=SECRET_ONE_USE_CODE&state=st1")
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        payload.len(),
                        payload
                    );
                    s.write_all(resp.as_bytes()).unwrap();
                } else if first.starts_with("GET /cli/v1/setup ") {
                    let payload = r#"{"person":{"name":"Ada","login":"ada"}}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        payload.len(),
                        payload
                    );
                    s.write_all(resp.as_bytes()).unwrap();
                }
            }
        });

        let (root, account) = make_signed_in_account("ok", &api_url);
        let (_sock, sock_listener) = bind_signin_sock(&root, "dev");
        let expected_query = format!(
            "client_id=impeccable-mac&redirect_uri=http%3A%2F%2F127.0.0.1%3A{cb_port}%2Fcallback&state=st1&code_challenge=ch1"
        );
        let auth_url = format!("http://127.0.0.1:{api_port}/app/oauth/authorize?{expected_query}");
        let sock_thread = thread::spawn(move || {
            let (mut s, _) = sock_listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            let req: serde_json::Value = serde_json::from_str(&line).unwrap();
            assert_eq!(req["type"], "sign-in-start");
            let reply = format!("{}\n", serde_json::json!({ "authorize": auth_url }));
            s.write_all(reply.as_bytes()).unwrap();
            s.flush().unwrap();
            // Wait until the loopback callback completes while the socket stays open.
            rx_done.recv().unwrap();
            s.write_all(b"{\"signedIn\":true}\n").unwrap();
            s.flush().unwrap();
        });

        let outcome = handoff_for_account(&account, &root);
        sock_thread.join().unwrap();
        cb_thread.join().unwrap();
        api_thread.join().unwrap();

        assert_eq!(outcome, Outcome::SignedIn(Some("ada".into())));
        let msg = message(&outcome).unwrap();
        assert_eq!(msg, "Loop is signed in as ada.\n");
        assert!(!msg.contains("SECRET_ONE_USE_CODE"));

        let (head, body) = posted.lock().unwrap().clone();
        assert!(head.to_ascii_lowercase().contains("authorization: bearer at_test_bearer_token"), "{head}");
        let body_json: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body_json["query"], expected_query);
        assert!(body_json.get("mac_id").is_none(), "mac_id must be omitted when absent: {body_json}");
        assert!(cb_seen_path.lock().unwrap().starts_with("GET /callback?code=SECRET_ONE_USE_CODE&state=st1 "), "{:?}", cb_seen_path.lock().unwrap());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn handoff_sends_sign_in_refused_on_server_4xx_and_falls_back() {
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_port = api_listener.local_addr().unwrap().port();
        let api_url = format!("http://127.0.0.1:{api_port}");
        let api_thread = thread::spawn(move || {
            let (mut s, _) = api_listener.accept().unwrap();
            let _ = read_http_request(&mut s);
            let payload = r#"{"error":"handoff_window"}"#;
            let resp = format!(
                "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            s.write_all(resp.as_bytes()).unwrap();
        });

        let (root, account) = make_signed_in_account("refused", &api_url);
        let (_sock, sock_listener) = bind_signin_sock(&root, "dev");
        let auth_url = format!("http://127.0.0.1:{api_port}/app/oauth/authorize?client_id=impeccable-mac&redirect_uri=http%3A%2F%2F127.0.0.1%3A54321%2Fcallback&state=s2");
        let received_refusal = Arc::new(Mutex::new(String::new()));
        let recv_clone = received_refusal.clone();
        let sock_thread = thread::spawn(move || {
            let (mut s, _) = sock_listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            let reply = format!("{}\n", serde_json::json!({ "authorize": auth_url }));
            s.write_all(reply.as_bytes()).unwrap();
            s.flush().unwrap();
            let mut second = String::new();
            r.read_line(&mut second).unwrap();
            *recv_clone.lock().unwrap() = second;
        });

        let outcome = handoff_for_account(&account, &root);
        sock_thread.join().unwrap();
        api_thread.join().unwrap();

        assert_eq!(outcome, Outcome::Fallback);
        assert_eq!(
            message(&outcome).as_deref(),
            Some("Loop will ask you to sign in once in the browser.\n")
        );
        let refusal: serde_json::Value = serde_json::from_str(&received_refusal.lock().unwrap()).unwrap();
        assert_eq!(refusal["type"], "sign-in-refused");
        assert_eq!(refusal["reason"], "handoff_window");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn handoff_handles_already_signed_in_200_failure_and_bad_permissions() {
        // 1. Loop replies {"refused":"signed-in"} -> AlreadySignedIn (no browser message).
        let (root, account) = make_signed_in_account("already", "http://127.0.0.1:9");
        let (_sock, listener) = bind_signin_sock(&root, "dev");
        let t = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            let _ = r.read_line(&mut line);
            s.write_all(b"{\"refused\":\"signed-in\"}\n").unwrap();
        });
        assert_eq!(handoff_for_account(&account, &root), Outcome::AlreadySignedIn);
        assert_eq!(message(&Outcome::AlreadySignedIn), None);
        t.join().unwrap();

        // 2. Socket with loose permissions (0644) is refused without connecting.
        let (sock, _listener) = bind_signin_sock(&root, "dev");
        std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(handoff_for_account(&account, &root), Outcome::Fallback);

        // 3. Loopback returns 200 text/plain (failure) and socket closes without {"signedIn":true}:
        // must NOT trust the 200 status and must return Fallback.
        let cb_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let cb_port = cb_listener.local_addr().unwrap().port();
        let cb_t = thread::spawn(move || {
            let (mut s, _) = cb_listener.accept().unwrap();
            let _ = read_http_request(&mut s);
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 4\r\nConnection: close\r\n\r\nfail").unwrap();
        });
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_port = api_listener.local_addr().unwrap().port();
        let api_url = format!("http://127.0.0.1:{api_port}");
        let api_t = thread::spawn(move || {
            let (mut s, _) = api_listener.accept().unwrap();
            let _ = read_http_request(&mut s);
            let payload = serde_json::json!({
                "redirect": format!("http://127.0.0.1:{cb_port}/cb?code=c1")
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            s.write_all(resp.as_bytes()).unwrap();
        });
        let (root2, account2) = make_signed_in_account("200fail", &api_url);
        let (_sock2, listener2) = bind_signin_sock(&root2, "dev");
        let auth_url = format!("http://127.0.0.1:{api_port}/oauth/authorize?client_id=impeccable-mac&redirect_uri=http%3A%2F%2F127.0.0.1%3A{cb_port}%2Fcb&state=s3");
        let sock_t = thread::spawn(move || {
            let (mut s, _) = listener2.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            let _ = r.read_line(&mut line);
            let reply = format!("{}\n", serde_json::json!({ "authorize": auth_url }));
            s.write_all(reply.as_bytes()).unwrap();
            s.flush().unwrap();
            // Close without {"signedIn":true}.
            thread::sleep(std::time::Duration::from_millis(100));
        });
        assert_eq!(handoff_for_account(&account2, &root2), Outcome::Fallback);
        sock_t.join().unwrap();
        cb_t.join().unwrap();
        api_t.join().unwrap();

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&root2);
    }

    #[test]
    fn handoff_refuses_non_loopback_redirect_without_dialing() {
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_port = api_listener.local_addr().unwrap().port();
        let api_url = format!("http://127.0.0.1:{api_port}");
        let api_t = thread::spawn(move || {
            let (mut s, _) = api_listener.accept().unwrap();
            let _ = read_http_request(&mut s);
            let payload = r#"{"redirect":"https://evil.example/steal?code=SECRET"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            s.write_all(resp.as_bytes()).unwrap();
        });
        let (root, account) = make_signed_in_account("nonloop", &api_url);
        let (_sock, listener) = bind_signin_sock(&root, "dev");
        let auth_url = format!("http://127.0.0.1:{api_port}/oauth/authorize?client_id=impeccable-mac&redirect_uri=http%3A%2F%2F127.0.0.1%3A54321%2Fcallback&state=s4");
        let got_refusal = Arc::new(Mutex::new(String::new()));
        let got_clone = got_refusal.clone();
        let sock_t = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            let _ = r.read_line(&mut line);
            let reply = format!("{}\n", serde_json::json!({ "authorize": auth_url }));
            s.write_all(reply.as_bytes()).unwrap();
            s.flush().unwrap();
            let mut second = String::new();
            let _ = r.read_line(&mut second);
            *got_clone.lock().unwrap() = second;
        });

        let outcome = handoff_for_account(&account, &root);
        sock_t.join().unwrap();
        api_t.join().unwrap();

        assert_eq!(outcome, Outcome::Fallback);
        let refusal: serde_json::Value = serde_json::from_str(&got_refusal.lock().unwrap()).unwrap();
        assert_eq!(refusal["type"], "sign-in-refused");
        assert_eq!(refusal["reason"], "invalid_redirect");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn handoff_refuses_loopback_redirect_with_mismatched_port_or_path() {
        let wrong_port_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let wrong_port = wrong_port_listener.local_addr().unwrap().port();
        let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_port = api_listener.local_addr().unwrap().port();
        let api_url = format!("http://127.0.0.1:{api_port}");
        let api_t = thread::spawn(move || {
            let (mut s, _) = api_listener.accept().unwrap();
            let _ = read_http_request(&mut s);
            let payload = serde_json::json!({
                "redirect": format!("http://127.0.0.1:{wrong_port}/callback?code=SECRET")
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            s.write_all(resp.as_bytes()).unwrap();
        });
        let (root, account) = make_signed_in_account("wrongport", &api_url);
        let (_sock, listener) = bind_signin_sock(&root, "dev");
        let expected_port = wrong_port.wrapping_add(1).max(1024);
        let auth_url = format!(
            "http://127.0.0.1:{api_port}/oauth/authorize?client_id=impeccable-mac&redirect_uri=http%3A%2F%2F127.0.0.1%3A{expected_port}%2Fcallback&state=s5"
        );
        let got_refusal = Arc::new(Mutex::new(String::new()));
        let got_clone = got_refusal.clone();
        let sock_t = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            let _ = r.read_line(&mut line);
            let reply = format!("{}\n", serde_json::json!({ "authorize": auth_url }));
            s.write_all(reply.as_bytes()).unwrap();
            s.flush().unwrap();
            let mut second = String::new();
            let _ = r.read_line(&mut second);
            *got_clone.lock().unwrap() = second;
        });

        let outcome = handoff_for_account(&account, &root);
        sock_t.join().unwrap();
        api_t.join().unwrap();

        assert_eq!(outcome, Outcome::Fallback);
        let refusal: serde_json::Value = serde_json::from_str(&got_refusal.lock().unwrap()).unwrap();
        assert_eq!(refusal["type"], "sign-in-refused");
        assert_eq!(refusal["reason"], "invalid_redirect");
        // Verify the mismatched loopback listener was never dialed.
        wrong_port_listener.set_nonblocking(true).unwrap();
        assert!(wrong_port_listener.accept().is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn handoff_refuses_symlinked_socket_wrong_owner_and_reports_http_status_for_5xx() {
        // 1. Wrong owner is rejected for both channel dir and socket file.
        let me = my_uid();
        let other = me.wrapping_add(1);
        assert!(dir_entry_trusted(false, true, me, 0o700, me));
        assert!(!dir_entry_trusted(false, true, other, 0o700, me));
        assert!(!dir_entry_trusted(true, true, me, 0o700, me));
        assert!(!dir_entry_trusted(false, true, me, 0o755, me));
        assert!(sock_entry_trusted(false, true, me, 0o600, me));
        assert!(!sock_entry_trusted(false, true, other, 0o600, me));
        assert!(!sock_entry_trusted(true, true, me, 0o600, me));
        assert!(!sock_entry_trusted(false, true, me, 0o644, me));

        // 2. Symlinked signin.sock is refused before connecting.
        let (root, account) = make_signed_in_account("symlink", "http://127.0.0.1:9");
        let real_sock = root.join("real.sock");
        let _real_listener = UnixListener::bind(&real_sock).unwrap();
        std::fs::set_permissions(&real_sock, std::fs::Permissions::from_mode(0o600)).unwrap();
        let dir = root.join("Library/Application Support/Impeccable Loop/dev");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let link_sock = dir.join("signin.sock");
        std::os::unix::fs::symlink(&real_sock, &link_sock).unwrap();
        assert!(!verify_socket_paths(&link_sock));
        assert_eq!(handoff_for_account(&account, &root), Outcome::Fallback);
        let _ = std::fs::remove_dir_all(&root);

        // 3. Any non-200 without JSON error (e.g. 502) sends reason "http_<status>",
        // and 503 with { error: "terms_unavailable" } sends "terms_unavailable".
        for (status_line, body, want_reason) in [
            ("503 Service Unavailable", r#"{"error":"terms_unavailable"}"#, "terms_unavailable"),
            ("502 Bad Gateway", "", "http_502"),
        ] {
            let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let api_port = api_listener.local_addr().unwrap().port();
            let api_url = format!("http://127.0.0.1:{api_port}");
            let sl = status_line.to_string();
            let b = body.to_string();
            let api_t = thread::spawn(move || {
                let (mut s, _) = api_listener.accept().unwrap();
                let _ = read_http_request(&mut s);
                let resp = format!(
                    "HTTP/1.1 {sl}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",
                    b.len()
                );
                s.write_all(resp.as_bytes()).unwrap();
            });
            let (root2, account2) = make_signed_in_account(want_reason, &api_url);
            let (_sock, listener) = bind_signin_sock(&root2, "dev");
            let auth_url = format!("http://127.0.0.1:{api_port}/oauth/authorize?client_id=impeccable-mac&redirect_uri=http%3A%2F%2F127.0.0.1%3A54321%2Fcallback&state=s6");
            let got = Arc::new(Mutex::new(String::new()));
            let got_c = got.clone();
            let sock_t = thread::spawn(move || {
                let (mut s, _) = listener.accept().unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                let _ = r.read_line(&mut line);
                let reply = format!("{}\n", serde_json::json!({ "authorize": auth_url }));
                s.write_all(reply.as_bytes()).unwrap();
                s.flush().unwrap();
                let mut second = String::new();
                let _ = r.read_line(&mut second);
                *got_c.lock().unwrap() = second;
            });
            assert_eq!(handoff_for_account(&account2, &root2), Outcome::Fallback);
            sock_t.join().unwrap();
            api_t.join().unwrap();
            let refusal: serde_json::Value = serde_json::from_str(&got.lock().unwrap()).unwrap();
            assert_eq!(refusal["type"], "sign-in-refused");
            assert_eq!(refusal["reason"], want_reason);
            let _ = std::fs::remove_dir_all(&root2);
        }
    }

    #[test]
    fn login_name_lookup_is_bounded_by_deadline() {
        use impeccable_account::session::Session;
        use std::time::{Duration, Instant};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let api_url = format!("http://127.0.0.1:{port}");
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let server = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let _ = read_http_request(&mut s);
            // Stall until the client gives up on its bounded deadline.
            let _ = rx.recv_timeout(Duration::from_secs(5));
        });
        let (root, account) = make_signed_in_account("lookup-deadline", &api_url);
        let session = Session::load_quietly(&account).unwrap();
        let started = Instant::now();
        let login = lookup_login(&session, &account, Duration::from_millis(300));
        let elapsed = started.elapsed();
        let _ = tx.send(());
        server.join().unwrap();
        assert_eq!(login, None);
        assert!(
            elapsed < Duration::from_secs(2),
            "expected bounded lookup timeout, waited {elapsed:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn completion_read_enforces_overall_deadline_against_trickle_peer() {
        use std::os::unix::net::UnixStream;
        use std::time::{Duration, Instant};

        let (client, mut server) = UnixStream::pair().unwrap();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        let writer = thread::spawn(move || {
            // Trickle one space every 50ms: resets an inactivity-only timeout,
            // so only an overall wall-clock deadline stops the read loop.
            for _ in 0..40 {
                if stop_rx.try_recv().is_ok() {
                    break;
                }
                if server.write_all(b" ").is_err() || server.flush().is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
        });
        let mut reader = BufReader::new(client);
        let started = Instant::now();
        let (signed_in, login) =
            read_completion(&mut reader, Instant::now() + Duration::from_millis(250), None);
        let elapsed = started.elapsed();
        let _ = stop_tx.send(());
        writer.join().unwrap();
        assert!(!signed_in);
        assert_eq!(login, None);
        assert!(
            elapsed < Duration::from_secs(1),
            "expected overall completion deadline, waited {elapsed:?}"
        );
    }

    #[test]
    fn mac_id_validation_and_sign_in_body_omit_missing_or_malformed() {
        let valid = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert!(valid_mac_id(valid));
        assert_eq!(
            sign_in_body("q=1", Some(valid)),
            serde_json::json!({ "query": "q=1", "mac_id": valid })
        );
        assert_eq!(sign_in_body("q=1", None), serde_json::json!({ "query": "q=1" }));
        for bad in [
            "",
            "550e8400-e29b-41d4-a716-446655440000",
            "0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdeg",
        ] {
            assert!(!valid_mac_id(bad), "expected invalid mac_id: {bad}");
            let body = sign_in_body("q=1", Some(bad));
            assert_eq!(body, serde_json::json!({ "query": "q=1" }), "{bad}");
            assert!(body.get("mac_id").is_none());
        }
    }

    #[test]
    fn handoff_forwards_valid_mac_id_in_post_body_only_and_drops_malformed() {
        let valid_mac_id = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
        for (tag, sent_mac_id, expected_forwarded) in [
            ("valid-mac-id", valid_mac_id, Some(valid_mac_id)),
            ("raw-uuid-mac-id", "550e8400-e29b-41d4-a716-446655440000", None),
        ] {
            let cb_listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let cb_port = cb_listener.local_addr().unwrap().port();
            let cb_seen_path = Arc::new(Mutex::new(String::new()));
            let (tx_done, rx_done) = std::sync::mpsc::channel::<()>();
            let cb_seen_clone = cb_seen_path.clone();
            let cb_thread = thread::spawn(move || {
                let (mut s, _) = cb_listener.accept().unwrap();
                let (first, _, _) = read_http_request(&mut s);
                *cb_seen_clone.lock().unwrap() = first;
                let resp = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                s.write_all(resp.as_bytes()).unwrap();
                let _ = tx_done.send(());
            });

            let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let api_port = api_listener.local_addr().unwrap().port();
            let api_url = format!("http://127.0.0.1:{api_port}");
            let posted = Arc::new(Mutex::new((String::new(), String::new(), String::new())));
            let posted_clone = posted.clone();
            let api_thread = thread::spawn(move || {
                let (mut s, _) = api_listener.accept().unwrap();
                let (first, head, body) = read_http_request(&mut s);
                *posted_clone.lock().unwrap() = (first, head, body);
                let payload = serde_json::json!({
                    "redirect": format!("http://127.0.0.1:{cb_port}/callback?code=c1&state=st1"),
                    "login": "ada"
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    payload.len(),
                    payload
                );
                s.write_all(resp.as_bytes()).unwrap();
            });

            let (root, account) = make_signed_in_account(tag, &api_url);
            let (_sock, sock_listener) = bind_signin_sock(&root, "dev");
            let expected_query = format!(
                "client_id=impeccable-mac&redirect_uri=http%3A%2F%2F127.0.0.1%3A{cb_port}%2Fcallback&state=st1"
            );
            let auth_url = format!("http://127.0.0.1:{api_port}/app/oauth/authorize?{expected_query}");
            let mac_id_val = sent_mac_id.to_string();
            let sock_thread = thread::spawn(move || {
                let (mut s, _) = sock_listener.accept().unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let reply = format!(
                    "{}\n",
                    serde_json::json!({ "authorize": auth_url, "mac_id": mac_id_val })
                );
                s.write_all(reply.as_bytes()).unwrap();
                s.flush().unwrap();
                rx_done.recv().unwrap();
                s.write_all(b"{\"signedIn\":true}\n").unwrap();
                s.flush().unwrap();
            });

            let outcome = handoff_for_account(&account, &root);
            sock_thread.join().unwrap();
            cb_thread.join().unwrap();
            api_thread.join().unwrap();

            assert_eq!(outcome, Outcome::SignedIn(Some("ada".into())), "{tag}");
            let msg = message(&outcome).unwrap();
            assert!(!msg.contains(sent_mac_id), "mac_id must never appear in user output: {msg}");

            let (first, head, body) = posted.lock().unwrap().clone();
            assert_eq!(first, "POST /cli/v1/loop/sign-in HTTP/1.1", "mac_id must never appear in URL: {first}");
            assert!(!head.contains(sent_mac_id), "mac_id must never appear in headers: {head}");
            assert!(!cb_seen_path.lock().unwrap().contains(sent_mac_id), "mac_id must never appear in callback URL");

            let body_json: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert_eq!(body_json["query"], expected_query);
            assert_eq!(body_json.get("mac_id").and_then(serde_json::Value::as_str), expected_forwarded, "{tag}: {body_json}");

            let _ = std::fs::remove_dir_all(&root);
        }
    }
}
