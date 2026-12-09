//! `impeccable designer`: the person's own coding agent as Loop's designer for Live (REN-2916).
//!
//! `impeccable designer` starts `designer serve` in the background. It lives as long as the agent's
//! process, connects to Loop's `designer.sock` and registers this repository. Loop sends it draws
//! (an element to draw three versions of), keeps (the version the person kept), applies (a version
//! drawn elsewhere, by Instant, for the agent to write) and removes (an element the person took
//! away). The agent takes them one at a time with `designer next`, replies with
//! `designer answer <drawId> <file>`, and reports `designer applied <txId>` once the source has it.
//!
//! Before a draw or a keep reaches the agent, serve checks who serves the origin's port: every
//! listener this user can see must be this user's own process with its working directory inside the
//! repository, and no loopback address may answer that a visible listener doesn't cover. Anything
//! else is refused as `not-your-server` (captain-4's port-ownership rule). It is a snapshot, taken
//! when the request arrives and again when it is handed to the agent: a working directory doesn't
//! prove what a process serves, so it keeps someone else's server out, not a hostile process of the
//! person's own.
//!
//! Wire to Loop: newline-delimited JSON, one object per line, at most [`LINE_MAX`] bytes.

use impeccable_common::Io;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const USAGE: &str = "Usage: impeccable designer [next | answer <drawId> <file> | applied <txId> | findings <txId> <file> | stop]

Lets Impeccable Loop ask your coding agent for versions of what you pick in your page (Live).

  impeccable designer              start, for this repository, while your agent runs
  impeccable designer next         wait for the next request; prints one JSON object
  impeccable designer answer <drawId> <file>
                                   send three versions: a JSON array of {\"html\",\"css\"}
  impeccable designer applied <txId>
                                   say the source has the kept version, or the removal
  impeccable designer findings <txId> <file>
                                   send a critique's findings: a JSON array of
                                   {\"severity\",\"what\",\"fix\",\"where\"}
  impeccable designer stop         stop for this repository
";

/// One version, its HTML and CSS together.
const VERSION_MAX: usize = 64 * 1024;
/// One wire line: room for three full versions after JSON escaping.
const LINE_MAX: usize = 1024 * 1024;
/// How long `next` waits before answering `idle`, under an agent's usual two-minute tool limit.
const NEXT_WAIT_SECS: u64 = 90;

/// How this binary is spelled in the commands it prints: the launcher's IMPECCABLE_SELF (the npm
/// shim's `npx impeccable`, or `npx impeccable@beta` for the beta), else plain `impeccable`.
fn me() -> String {
    std::env::var("IMPECCABLE_SELF")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(|v| impeccable_common::launcher::spell_self(&v))
        .unwrap_or_else(|| "impeccable".into())
}

pub fn run(args: &[String], io: &mut Io) -> i32 {
    let rest = args.get(1..).unwrap_or(&[]);
    match args.first().map(String::as_str) {
        None => imp::start(io),
        Some("serve") => imp::serve(rest, io),
        Some("next") => imp::client(io, json!({ "op": "next" })),
        Some("answer") => match rest {
            [draw, file] => match read_versions(io, file) {
                Ok(versions) => imp::client(io, json!({ "op": "answer", "drawId": draw, "versions": versions })),
                Err(e) => {
                    io.err(&format!("{e}\n"));
                    1
                }
            },
            _ => usage_error(io),
        },
        Some("applied") => match rest {
            [tx] => imp::client(io, json!({ "op": "applied", "txId": tx })),
            _ => usage_error(io),
        },
        Some("findings") => match rest {
            [tx, file] => match read_findings(io, file) {
                Ok(rows) => imp::client(io, json!({ "op": "findings", "txId": tx, "findings": rows })),
                Err(e) => {
                    io.err(&format!("{e}\n"));
                    1
                }
            },
            _ => usage_error(io),
        },
        Some("stop") => imp::client(io, json!({ "op": "stop" })),
        // Not for agents: the port-ownership check alone, for tests and for seeing why a page was refused.
        Some("check-origin") => match rest {
            // Outside git, the folder it runs in stands for the repository.
            [origin] => match worktree(io).or_else(|_| std::fs::canonicalize(&io.cwd).map_err(|e| e.to_string())).and_then(|w| owner::check(origin, &w)) {
                Ok(()) => {
                    io.out("ok\n");
                    0
                }
                Err(e) => {
                    io.out(&format!("refused: {e}\n"));
                    1
                }
            },
            _ => usage_error(io),
        },
        Some("-h" | "--help" | "help") => {
            io.out(USAGE);
            0
        }
        Some(_) => usage_error(io),
    }
}

fn usage_error(io: &mut Io) -> i32 {
    io.err(USAGE);
    1
}

/// The repository this designer works for: git's top level of the current folder, resolved.
fn worktree(io: &Io) -> Result<PathBuf, String> {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(&io.cwd)
        .output()
        .map_err(|_| "git isn't available here.".to_string())?;
    let top = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || top.is_empty() {
        return Err(format!("Run {} designer inside your project's repository.", me()));
    }
    std::fs::canonicalize(&top).map_err(|e| format!("Couldn't read {top}: {e}"))
}

/// A critique's findings for one pick: at most this many, each field at most [`FINDING_FIELD_MAX`] characters.
const FINDINGS_MAX: usize = 12;
const FINDING_FIELD_MAX: usize = 400;

/// `findings`' file: a JSON array of `{severity, what, fix, where}`, severity P0 to P3 and `what` required. Rows go out
/// numbered from 1 in the order given, in the shape Check's list draws (`n`, `kind`, `what`, `fix`, `where`), so one
/// renderer shows both. Nothing else in a row leaves.
fn read_findings(io: &Io, file: &str) -> Result<Value, String> {
    let path = io.cwd.join(file);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Couldn't read {file}: {e}"))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{file} isn't JSON: {e}"))?;
    let list = v.get("findings").unwrap_or(&v).as_array().cloned().ok_or_else(|| {
        format!("{file} needs a JSON array of {{\"severity\", \"what\", \"fix\", \"where\"}}.")
    })?;
    if list.len() > FINDINGS_MAX {
        return Err(format!("{file} has {} findings; send the {FINDINGS_MAX} most severe.", list.len()));
    }
    let field = |row: &Value, key: &str| row.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let mut out = Vec::new();
    for (i, row) in list.iter().enumerate() {
        let severity = field(row, "severity").to_ascii_uppercase();
        if !["P0", "P1", "P2", "P3"].contains(&severity.as_str()) {
            return Err(format!("Finding {} needs a severity of P0, P1, P2 or P3.", i + 1));
        }
        let (what, fix, at) = (field(row, "what"), field(row, "fix"), field(row, "where"));
        if what.is_empty() {
            return Err(format!("Finding {} has no \"what\".", i + 1));
        }
        if [&what, &fix, &at].iter().any(|s| s.chars().count() > FINDING_FIELD_MAX) {
            return Err(format!("Finding {} has a field over {FINDING_FIELD_MAX} characters.", i + 1));
        }
        out.push(json!({ "n": i + 1, "kind": severity, "what": what, "fix": fix, "where": at }));
    }
    Ok(Value::Array(out))
}

/// `answer`'s file: exactly three `{html, css}`, each version within [`VERSION_MAX`].
fn read_versions(io: &Io, file: &str) -> Result<Value, String> {
    let path = io.cwd.join(file);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Couldn't read {file}: {e}"))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{file} isn't JSON: {e}"))?;
    let list = v.get("versions").unwrap_or(&v).as_array().cloned().unwrap_or_default();
    if list.len() != 3 {
        return Err(format!("{file} needs exactly three versions, as a JSON array of {{\"html\", \"css\"}}; it has {}.", list.len()));
    }
    let mut out = Vec::new();
    for (i, item) in list.iter().enumerate() {
        let html = item.get("html").and_then(Value::as_str).unwrap_or("");
        let css = item.get("css").and_then(Value::as_str).unwrap_or("");
        if html.trim().is_empty() {
            return Err(format!("Version {} has no html.", i + 1));
        }
        if html.len() + css.len() > VERSION_MAX {
            return Err(format!("Version {} is over 64 KB of html and css together.", i + 1));
        }
        if let Some(sel) = unrooted(css) {
            return Err(format!(
                "Version {}'s css has a rule Loop won't show: `{sel}` doesn't start with .v-root. Start every selector with .v-root, the version's root element: `.v-root` for the root itself, `.v-root .card` inside it.",
                i + 1
            ));
        }
        out.push(json!({ "variantId": (i + 1).to_string(), "html": html, "css": css }));
    }
    Ok(Value::Array(out))
}

/// The first selector in `css` that Loop's preview drops: the extension's sanitize (extension/account/live/sanitize.js,
/// `ROOTED`) keeps a style rule's selector only when it starts with `.v-root`, at the top level or inside @media,
/// @supports or @container, and drops the rest without a word. Other at-rules' blocks (@keyframes and the rest) and
/// nested rules aren't selectors it judges, so they're skipped here too.
fn unrooted(css: &str) -> Option<String> {
    const WS: &[char] = &[' ', '\t', '\n', '\x0C', '\r'];
    // Calls `at(i)` for each byte index outside quotes, escapes, brackets and parentheses, as sanitize's scan does;
    // stops when it returns true and gives that index, else the length.
    fn scan(text: &str, mut at: impl FnMut(usize, char) -> bool) -> usize {
        let (mut depth, mut quote, mut chars) = (0i32, None, text.char_indices().peekable());
        while let Some((i, ch)) = chars.next() {
            if ch == '\\' {
                chars.next();
                continue;
            }
            if let Some(q) = quote {
                if ch == q {
                    quote = None;
                }
                continue;
            }
            match ch {
                '"' | '\'' => quote = Some(ch),
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                _ if depth == 0 && at(i, ch) => return i,
                _ => {}
            }
        }
        text.len()
    }
    fn rooted(sel: &str) -> bool {
        sel.strip_prefix(".v-root").is_some_and(|rest| rest.chars().next().is_none_or(|c| " \t\n\x0C\r.#:[>~+".contains(c)))
    }
    // The index just past the `}` that closes the block opened before `from`.
    /// Where the block opened just before `from` ends: (just past its `}`, where its inside stops).
    /// An unclosed block runs to the end of the text, inside and all, so no slice lands mid-character.
    fn block_end(text: &str, from: usize) -> (usize, usize) {
        let mut depth = 1;
        let end = scan(&text[from..], |_, ch| {
            match ch {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            depth == 0
        });
        let brace = from + end;
        if brace < text.len() { (brace + 1, brace) } else { (text.len(), text.len()) }
    }
    fn rules(text: &str) -> Option<String> {
        let mut pos = 0;
        while pos < text.len() {
            let rest = &text[pos..];
            let stop = scan(rest, |_, ch| ch == '{' || ch == ';' || ch == '}');
            let prelude = rest[..stop].trim_matches(WS);
            let Some(ch) = rest[stop..].chars().next() else { return None };
            if ch != '{' {
                pos += stop + 1;
                continue;
            }
            let open = pos + stop + 1;
            let (close, inside) = block_end(text, open);
            if let Some(at) = prelude.strip_prefix('@') {
                let name = at.split(|c: char| !(c.is_alphanumeric() || c == '-')).next().unwrap_or("").to_ascii_lowercase();
                if matches!(name.as_str(), "media" | "supports" | "container") {
                    if let Some(sel) = rules(&text[open..inside]) {
                        return Some(sel);
                    }
                }
            } else {
                let mut start = 0;
                let mut first = None;
                let mut check = |part: &str| {
                    let sel = part.trim_matches(WS);
                    if first.is_none() && !sel.is_empty() && !rooted(sel) {
                        first = Some(sel.to_string());
                    }
                };
                scan(prelude, |i, ch| {
                    if ch == ',' {
                        check(&prelude[start..i]);
                        start = i + 1;
                    }
                    false
                });
                check(&prelude[start..]);
                if first.is_some() {
                    return first;
                }
            }
            pos = close;
        }
        None
    }
    // Comments go first, as the browser's parser drops them; a `/*` inside a string isn't one.
    let mut plain = String::with_capacity(css.len());
    let (mut quote, mut chars) = (None, css.chars().peekable());
    while let Some(ch) = chars.next() {
        match quote {
            Some(q) => {
                plain.push(ch);
                if ch == '\\' {
                    plain.extend(chars.next());
                } else if ch == q {
                    quote = None;
                }
            }
            None if ch == '/' && chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
                plain.push(' ');
            }
            None => {
                if ch == '"' || ch == '\'' {
                    quote = Some(ch);
                }
                plain.push(ch);
                if ch == '\\' {
                    plain.extend(chars.next());
                }
            }
        }
    }
    rules(&plain)
}

/// Who serves an origin: captain-4's rule that a draw is only for pages this repository serves.
///
/// Nothing on macOS lists another user's sockets to our binary (netstat prints nothing under an ad-hoc
/// signed parent; lsof sees only this user's processes), so the rule proves who answers: for each address
/// the browser can reach the origin on, a test connection's accepting socket must turn up, by its exact
/// address pair, in this user's own process running inside the repository. A server of another user's
/// never turns up, so it refuses. Every listener of this user's on the port (SO_REUSEPORT can share one)
/// must run inside the repository too (captain-4's ruling, REN-2916). A listener that never answers a
/// connection isn't seen.
///
/// It needs `lsof`, `ps` and a user id, so it runs on Unix only. Elsewhere it refuses every page: a server
/// it can't see is never taken for this repository's.
pub mod owner {
    fn refuse<T>(why: String) -> Result<T, String> {
        Err(format!("not-your-server: {why}"))
    }

    #[cfg(not(unix))]
    pub fn check(_origin: &str, _worktree: &std::path::Path) -> Result<(), String> {
        refuse("designer's port check needs macOS or Linux".into())
    }

    #[cfg(unix)]
    pub use unix::check;

    #[cfg(unix)]
    mod unix {
        use super::refuse;
        use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
        use std::path::{Path, PathBuf};
        use std::process::Command;
        use std::time::{Duration, Instant};

        /// A process serving the port, by pid and start time, so a reused pid is a different process.
        #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
        struct Server {
            pid: u32,
            start: String,
            uid: u32,
        }

        /// Ok when the origin is on this machine and everything of this user's serving its port, including
        /// whatever answers each address the browser can use, runs inside `worktree`. The reason otherwise,
        /// which starts `not-your-server`.
        pub fn check(origin: &str, worktree: &Path) -> Result<(), String> {
            let Ok(url) = url::Url::parse(origin) else { return refuse(format!("{origin} isn't an address")) };
            let loopback = [IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)];
            let addrs: Vec<IpAddr> = match url.host() {
                Some(url::Host::Ipv4(ip)) if ip.is_loopback() => vec![IpAddr::V4(ip)],
                Some(url::Host::Ipv6(ip)) if ip.is_loopback() => vec![IpAddr::V6(ip)],
                Some(url::Host::Domain(d)) if d.eq_ignore_ascii_case("localhost") || d.to_ascii_lowercase().ends_with(".localhost") => {
                    loopback.to_vec()
                }
                _ => return refuse(format!("{} isn't this machine", url.host_str().unwrap_or(origin))),
            };
            let Some(port) = url.port_or_known_default() else { return refuse(format!("{origin} names no port")) };
            let first = servers(port, &addrs)?;
            if first.is_empty() {
                return refuse(format!("nothing is listening on port {port}"));
            }
            let me = unsafe { libc::getuid() } as u32;
            for s in &first {
                if s.uid != me {
                    return refuse(format!("port {port} is served by another user's process (pid {})", s.pid));
                }
                let Some(cwd) = cwd_of(s.pid) else {
                    return refuse(format!("couldn't read where pid {} runs", s.pid));
                };
                let Ok(cwd) = std::fs::canonicalize(&cwd) else {
                    return refuse(format!("couldn't resolve where pid {} runs", s.pid));
                };
                if !cwd.starts_with(worktree) {
                    return refuse(format!("port {port} is served from {}, outside {}", cwd.display(), worktree.display()));
                }
            }
            // The same processes, by pid and start time, still serve it: nothing changed mid-check.
            if servers(port, &addrs)? != first {
                return refuse(format!("what serves port {port} changed while it was checked"));
            }
            Ok(())
        }

        /// The processes answering each address on the port, plus every listener of this user's on it.
        /// Empty when nothing listens.
        fn servers(port: u16, addrs: &[IpAddr]) -> Result<Vec<Server>, String> {
            let mut pids = lsof_pids(&[&format!("-iTCP:{port}"), "-sTCP:LISTEN"], None)?;
            for ip in addrs {
                let at = SocketAddr::new(*ip, port);
                let conn = match TcpStream::connect_timeout(&at, Duration::from_secs(2)) {
                    Ok(c) => c,
                    Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => continue,
                    Err(_) => return refuse(format!("couldn't reach {at}")),
                };
                let (Ok(mine), Ok(theirs)) = (conn.local_addr(), conn.peer_addr()) else {
                    return refuse(format!("couldn't reach {at}"));
                };
                // The server's side of this connection, as lsof names it: `127.0.0.1:5173->127.0.0.1:51345`.
                // It shows once the server has accepted, so give that a moment.
                let pair = format!("{theirs}->{mine}");
                let until = Instant::now() + Duration::from_millis(1500);
                let found = loop {
                    let found = lsof_pids(&[&format!("-iTCP:{}", mine.port())], Some(&pair))?;
                    if !found.is_empty() || Instant::now() > until {
                        break found;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                };
                if found.is_empty() {
                    return refuse(format!("{at} is answered by a process you can't see"));
                }
                pids.extend(found);
                drop(conn);
            }
            pids.sort();
            pids.dedup();
            let mut out = Vec::new();
            for pid in pids {
                let Some((uid, start)) = identity(pid) else { return refuse(format!("couldn't read who runs pid {pid}")) };
                out.push(Server { pid, start, uid });
            }
            out.sort();
            Ok(out)
        }

        /// Pids of this user's processes holding a socket lsof selects, only those with a socket named `name`
        /// when given.
        fn lsof_pids(select: &[&str], name: Option<&str>) -> Result<Vec<u32>, String> {
            let out = Command::new("lsof")
                .args(["-nP", "-a", "-Fpn"])
                .args(select)
                .output()
                .map_err(|_| "not-your-server: lsof isn't available to tell who serves the page".to_string())?;
            let text = String::from_utf8_lossy(&out.stdout);
            // Complete answers only: exit 0 with nothing on stderr, or lsof's clean "selected nothing" (exit 1,
            // no output at all). A signal, another code or any diagnostic may mean a partial list, so it refuses.
            let clean = out.stderr.is_empty() && (out.status.code() == Some(0) || (out.status.code() == Some(1) && text.is_empty()));
            if !clean {
                return refuse("lsof couldn't list who serves the page".into());
            }
            let (mut pids, mut pid) = (Vec::new(), None);
            for line in text.lines() {
                if let Some(p) = line.strip_prefix('p') {
                    pid = p.parse::<u32>().ok();
                } else if let (Some(n), Some(p)) = (line.strip_prefix('n'), pid) {
                    if name.is_none_or(|want| n == want) {
                        pids.push(p);
                    }
                }
            }
            pids.dedup();
            Ok(pids)
        }

        /// A process's owner and start time, from `ps`.
        fn identity(pid: u32) -> Option<(u32, String)> {
            let out = Command::new("ps").args(["-o", "uid=,lstart=", "-p", &pid.to_string()]).output().ok()?;
            let text = String::from_utf8_lossy(&out.stdout);
            let (uid, start) = text.trim().split_once(char::is_whitespace)?;
            (out.status.success()).then(|| (uid.parse().ok(), start.trim().to_string())).and_then(|(u, s)| Some((u?, s)))
        }

        fn cwd_of(pid: u32) -> Option<PathBuf> {
            if let Ok(p) = std::fs::read_link(format!("/proc/{pid}/cwd")) {
                return Some(p);
            }
            let out = Command::new("lsof").args(["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"]).output().ok()?;
            if !out.status.success() {
                return None;
            }
            String::from_utf8_lossy(&out.stdout).lines().find_map(|l| l.strip_prefix('n')).map(PathBuf::from)
        }
    }
}

/// Loop's socket for this account's service: staging's when the CLI is pointed at staging.
fn loop_socket(io: &Io) -> Option<PathBuf> {
    if let Some(p) = io.env("IMPECCABLE_LOOP_DESIGNER_SOCK").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let url = io.env("IMPECCABLE_ACCOUNT_URL").unwrap_or("");
    let channel = if url.contains("staging") {
        "staging"
    } else if url.contains("localhost") || url.contains("127.0.0.1") {
        "dev"
    } else {
        "prod"
    };
    Some(io.home()?.join("Library/Application Support/Impeccable Loop").join(channel).join("designer.sock"))
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::*;
    fn unsupported(io: &mut Io) -> i32 {
        io.err("impeccable designer works with Impeccable Loop, which runs on macOS.\n");
        1
    }
    pub fn start(io: &mut Io) -> i32 {
        unsupported(io)
    }
    pub fn serve(_: &[String], io: &mut Io) -> i32 {
        unsupported(io)
    }
    pub fn client(io: &mut Io, _: Value) -> i32 {
        unsupported(io)
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use std::collections::{HashMap, VecDeque};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    fn my_uid() -> u32 {
        unsafe { libc::getuid() as u32 }
    }

    /// The peer runs as this user: Loop and the designer are one person's processes.
    fn same_user(s: &UnixStream) -> bool {
        use std::os::unix::io::AsRawFd;
        let (mut uid, mut gid) = (0 as libc::uid_t, 0 as libc::gid_t);
        let ok = unsafe { libc::getpeereid(s.as_raw_fd(), &mut uid, &mut gid) } == 0;
        ok && uid as u32 == my_uid()
    }

    /// No one else can rename or replace anything along `dir`: every folder up to `/` is this user's or
    /// root's, and none is writable by others unless sticky (as `/tmp` is).
    fn trusted_chain(dir: &Path) -> Result<(), String> {
        let me = my_uid();
        for at in dir.ancestors() {
            let meta = std::fs::symlink_metadata(at).map_err(|e| format!("Couldn't read {}: {e}", at.display()))?;
            let shared = meta.mode() & 0o022 != 0 && meta.mode() & 0o1000 == 0;
            if !meta.file_type().is_dir() || (meta.uid() != me && meta.uid() != 0) || shared {
                return Err(format!("{} can be changed by someone else, so the designer won't keep its files under it. Set IMPECCABLE_HOME to a folder of your own.", at.display()));
            }
        }
        Ok(())
    }

    /// A folder this user owns, not a link, that no one else may enter. Created 0700 when missing.
    fn private_dir(dir: &Path) -> Result<(), String> {
        if std::fs::symlink_metadata(dir).is_err() {
            std::fs::DirBuilder::new().mode(0o700).create(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
        }
        let meta = std::fs::symlink_metadata(dir).map_err(|e| format!("Couldn't read {}: {e}", dir.display()))?;
        if !meta.file_type().is_dir() || meta.uid() != my_uid() || meta.mode() & 0o077 != 0 {
            return Err(format!("{} isn't a private folder of yours; remove it and run {} designer again.", dir.display(), me()));
        }
        Ok(())
    }

    /// This repository's designer folder: private at every level Impeccable makes, under a chain no one
    /// else can change.
    fn session_dir(io: &Io, worktree: &Path) -> Result<PathBuf, String> {
        use sha2::{Digest, Sha256};
        let home = impeccable_account::config::impeccable_home(&io.env).ok_or("HOME is not set.")?;
        std::fs::create_dir_all(&home).map_err(|e| format!("Couldn't create {}: {e}", home.display()))?;
        let home = std::fs::canonicalize(&home).map_err(|e| format!("Couldn't read {}: {e}", home.display()))?;
        trusted_chain(&home)?;
        let root = home.join("designer");
        private_dir(&root)?;
        let key = Sha256::digest(worktree.to_string_lossy().as_bytes());
        let dir = root.join(key.iter().take(8).map(|b| format!("{b:02x}")).collect::<String>());
        private_dir(&dir)?;
        Ok(dir)
    }

    /// Opened without following a link at its name, created 0600.
    fn open_private(path: &Path, truncate: bool) -> std::io::Result<std::fs::File> {
        std::fs::OpenOptions::new().write(true).create(true).truncate(truncate).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(path)
    }

    /// Written whole or not at all, 0600, in a folder [`private_dir`] vouched for.
    fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
        let tmp = path.with_extension("tmp");
        let _ = std::fs::remove_file(&tmp);
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&tmp)?;
        f.write_all(text.as_bytes())?;
        std::fs::rename(tmp, path)
    }

    fn token() -> Result<String, String> {
        let mut b = [0u8; 24];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut b))
            .map_err(|_| "Couldn't make the designer's token.".to_string())?;
        Ok(b.iter().map(|x| format!("{x:02x}")).collect())
    }

    fn frame(v: &Value) -> Option<String> {
        let mut line = serde_json::to_string(v).ok()?;
        (line.len() <= LINE_MAX).then(|| {
            line.push('\n');
            line
        })
    }

    fn send_line(s: &mut UnixStream, v: &Value) -> std::io::Result<()> {
        let line = frame(v).ok_or_else(|| std::io::Error::other("too large"))?;
        s.write_all(line.as_bytes())
    }

    /// One line, at most LINE_MAX bytes.
    fn read_line(r: &mut impl BufRead) -> Option<Value> {
        let mut buf = Vec::new();
        let n = r.take(LINE_MAX as u64 + 1).read_until(b'\n', &mut buf).ok()?;
        if n == 0 || buf.len() > LINE_MAX {
            return None;
        }
        serde_json::from_slice(&buf).ok()
    }

    /// For an agent whose shell runs commands in a sandbox (Codex, Antigravity): the designer needs the process list,
    /// `~/.impeccable`, `lsof` and Loop's socket, none of which the sandbox opens. One line the agent can act on, so it
    /// asks the person once to run the command outside it (pristine-live, REN-2916).
    const SANDBOXED: &str = "Live's designer can't run inside your sandbox: it needs to see this session's processes and reach Loop. Run this command again with permission to run outside the sandbox.\n";

    /// Whether this looks like a sandboxed agent shell: Codex says so in `CODEX_SANDBOX`, and any sandbox that denies
    /// `ps` (as Codex's and agy's do) shows it by refusing to list this very process.
    fn sandboxed(env: &std::collections::HashMap<String, String>) -> bool {
        env.get("CODEX_SANDBOX").is_some_and(|v| !v.is_empty()) || started(std::process::id()).is_none()
    }

    /// A process as `ps` names it by start time, so a reused pid isn't taken for it.
    fn started(pid: u32) -> Option<String> {
        let out = std::process::Command::new("ps").args(["-o", "lstart=", "-p", &pid.to_string()]).output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (out.status.success() && !s.is_empty()).then_some(s)
    }

    /// The agent process this designer lives as long as: the harness above us, else our parent.
    fn agent() -> (u32, String) {
        let me = std::process::id();
        let procs = impeccable_mcp::presence::snapshot();
        if let Some(p) = impeccable_mcp::presence::harness_process(&procs, me) {
            let name = p.args.first().map(|a| a.rsplit('/').next().unwrap_or(a).to_string()).unwrap_or_default();
            return (p.pid, if name.is_empty() { "agent".into() } else { name });
        }
        (unsafe { libc::getppid() } as u32, "agent".into())
    }

    /// One authenticated request to this repository's serve: its socket must be this user's, and it
    /// must answer to the token. `None` when no designer answers.
    fn ask(dir: &Path, req: &Value) -> Option<Value> {
        let secret = std::fs::read_to_string(dir.join("token")).ok()?;
        let mut conn = UnixStream::connect(dir.join("serve.sock")).ok().filter(same_user)?;
        let mut req = req.clone();
        req["token"] = Value::String(secret.trim().to_string());
        send_line(&mut conn, &req).ok()?;
        read_line(&mut BufReader::new(conn))
    }

    pub fn start(io: &mut Io) -> i32 {
        let prepared = worktree(io).and_then(|t| session_dir(io, &t).map(|d| (t, d)));
        let (tree, dir) = match prepared {
            Ok(p) => p,
            Err(e) => {
                io.err(&format!("{e}\n"));
                return 1;
            }
        };
        let repo = tree.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // One start at a time per repository.
        let Ok(lock) = open_private(&dir.join("start.lock"), false) else {
            io.err("Couldn't start the designer.\n");
            return 1;
        };
        use std::os::unix::io::AsRawFd;
        unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) };
        if ask(&dir, &json!({ "op": "ping" })).is_some_and(|r| r["ok"] == true) {
            io.out(&format!("Already designing for {repo}. Run {} designer next to take Loop's next request.\n", me()));
            return 0;
        }
        let (agent_pid, agent_name) = agent();
        let Some(agent_start) = started(agent_pid) else {
            io.err(if sandboxed(&io.env) { SANDBOXED } else { "Couldn't find the agent process the designer should live with.\n" });
            return 1;
        };
        for f in ["ready", "error"] {
            let _ = std::fs::remove_file(dir.join(f));
        }
        let Ok(exe) = std::env::current_exe() else {
            io.err("Couldn't find the impeccable binary to start the designer.\n");
            return 1;
        };
        let _ = std::fs::remove_file(dir.join("serve.log"));
        let log = open_private(&dir.join("serve.log"), true).ok();
        let mut cmd = std::process::Command::new(exe);
        cmd.args(["designer", "serve", "--parent", &agent_pid.to_string(), "--parent-start", &agent_start, "--agent", &agent_name])
            .current_dir(&tree)
            .env_clear()
            .envs(io.env.iter())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null());
        match log {
            Some(f) => cmd.stderr(f),
            None => cmd.stderr(std::process::Stdio::null()),
        };
        use std::os::unix::process::CommandExt;
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        if let Err(e) = cmd.spawn() {
            io.err(&format!("Couldn't start the designer: {e}\n"));
            return 1;
        }
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if let Ok(e) = std::fs::read_to_string(dir.join("error")) {
                io.err(&e);
                return 1;
            }
            if let Ok(state) = std::fs::read_to_string(dir.join("ready")) {
                let me = me();
                io.out(&format!(
                    "Designing for {repo} as long as this {agent_name} session runs.{}\n\
                     Now loop: run {me} designer next. It prints one JSON request and waits up to {NEXT_WAIT_SECS} s.\n\
                     - draw: write three versions of element (html and css) as a JSON array of {{\"html\",\"css\"}} in a file, then run {me} designer answer <drawId> <file>. Every css selector starts with .v-root, the version's root element: .v-root for the root itself, .v-root .card inside it. Follow steer if it has one.\n\
                     - keep or apply: put that version into the source at element.source, then run {me} designer applied <txId>.\n\
                     - remove: delete element from the source at element.source, then run {me} designer applied <txId>.\n\
                     - critique or audit: run /impeccable critique or audit with element as the target (the skill's element-scope.md), then run {me} designer findings <txId> <file>.\n\
                     - idle: run {me} designer next again.\n",
                    if state.trim() == "waiting" { " Loop isn't open yet; requests start when it is." } else { "" }
                ));
                return 0;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        io.err("The designer didn't start in time.\n");
        1
    }

    /// A draw's life within one binding. A cancel leaves a tombstone, so nothing about it moves again.
    enum Draw {
        /// Queued for the agent or handed to it.
        Open { tx: String, asked: Value },
        /// The agent's answer is on its way to Loop.
        Answering,
        /// Sent: the versions this designer proposed, the only ones a keep may apply.
        Proposed { asked: Value, versions: Value },
        Cancelled,
    }

    /// A transaction's life: queued, then handed to the agent; only a handed one may be reported done. `op` says which
    /// report closes it: a keep, removal or apply is `applied`; a critique or audit is `findings`.
    struct Keep {
        draw: String,
        handed: bool,
        op: &'static str,
    }

    /// What `designer findings` sends back: a critique or an audit, not a source change.
    const READS: [&str; 2] = ["critique", "audit"];

    #[derive(Default)]
    struct State {
        queue: VecDeque<Value>,
        draws: HashMap<String, Draw>,
        keeps: HashMap<String, Keep>,
        /// Which binding to Loop this state belongs to; 0 while unbound. Work from an older one never commits.
        binding: u64,
        bindings: u64,
        stop: bool,
    }

    impl State {
        /// Unbound: nothing waiting or open may reach the agent until Loop sends it again on a new binding.
        fn forget(&mut self) {
            self.queue.clear();
            self.draws.clear();
            self.keeps.clear();
            self.binding = 0;
        }

        fn drop_draw(&mut self, draw: &str) {
            self.queue.retain(|q| q["drawId"].as_str() != Some(draw));
            self.keeps.retain(|_, k| k.draw != draw);
        }
    }

    struct Shared {
        state: Mutex<State>,
        wake: Condvar,
        /// Loop's connection and its binding, apart from the state. Held for a whole frame, so frames never
        /// interleave; a failed write closes the connection, so no frame follows a partial one.
        writer: Mutex<Option<(u64, UnixStream)>>,
        tree: PathBuf,
    }

    impl Shared {
        /// Sends one frame on `binding`'s connection; false when that binding is gone or the write failed.
        fn to_loop(&self, binding: u64, v: &Value) -> bool {
            let mut w = self.writer.lock().unwrap();
            let Some((b, conn)) = w.as_mut() else { return false };
            if *b != binding {
                return false;
            }
            if send_line(conn, v).is_ok() {
                return true;
            }
            let _ = conn.shutdown(std::net::Shutdown::Both);
            *w = None;
            false
        }

        fn stop(&self) {
            let mut st = self.state.lock().unwrap();
            st.forget();
            st.stop = true;
            self.wake.notify_all();
        }
    }

    fn arg(args: &[String], name: &str) -> Option<String> {
        args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
    }

    /// The origin a queued request is for: a draw's own, a keep's from the draw it applies.
    fn origin_of(item: &Value) -> String {
        if item["t"] == "draw" { item["origin"].as_str() } else { item["element"]["origin"].as_str() }.unwrap_or("").to_string()
    }

    pub fn serve(args: &[String], io: &mut Io) -> i32 {
        let prepared = worktree(io).and_then(|t| session_dir(io, &t).map(|d| (t, d)));
        let Ok((tree, dir)) = prepared else { return 1 };
        let parent: u32 = arg(args, "--parent").and_then(|p| p.parse().ok()).unwrap_or(0);
        let parent_start = arg(args, "--parent-start").unwrap_or_default();
        let agent_name = arg(args, "--agent").unwrap_or_else(|| "agent".into());
        let fail = |why: &str| {
            let _ = write_private(&dir.join("error"), &format!("{why}\n"));
            1
        };
        let secret = match token() {
            Ok(t) => t,
            Err(e) => return fail(&e),
        };
        // The folder is 0700 and ours, so the socket is reachable by no one else even before its chmod.
        let sock = dir.join("serve.sock");
        let _ = std::fs::remove_file(&sock);
        let listener = match UnixListener::bind(&sock) {
            Ok(l) => l,
            Err(e) => return fail(&format!("Couldn't open the designer's socket: {e}")),
        };
        let _ = std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o600));
        if write_private(&dir.join("token"), &secret).is_err() {
            return fail("Couldn't write the designer's token.");
        }
        let session_gen = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        // `agent`: the session's key exactly as `agents running` lists it (and `--url` names as `agent`), so
        // Loop ties this designer to the session it matched for a page, even with two sessions in one checkout
        // (REN-2916). Read again at each registration: a session's MCP may connect after the designer starts.
        let env = io.env.clone();
        let fixed = register_frame(&secret[..16], session_gen, &tree, &agent_name, parent);
        let agent_key = Arc::new(move || impeccable_mcp::presence::key_for_harness(&env, parent));
        let register = move |agent: &Option<String>| {
            let mut frame = fixed.clone();
            frame["agent"] = json!(agent);
            frame
        };
        let shared = Arc::new(Shared { state: Mutex::new(State::default()), wake: Condvar::new(), writer: Mutex::new(None), tree: tree.clone() });
        let loop_path = loop_socket(io);

        // Loop: connect, register, and read requests; reconnect while Loop is closed or restarts.
        {
            let shared = shared.clone();
            let dir = dir.clone();
            std::thread::spawn(move || {
                let mut said_ready = false;
                loop {
                    let conn = loop_path.as_ref().and_then(|p| UnixStream::connect(p).ok()).filter(same_user);
                    let Some(mut conn) = conn else {
                        if !said_ready {
                            let _ = write_private(&dir.join("ready"), "waiting");
                            said_ready = true;
                        }
                        std::thread::sleep(Duration::from_secs(2));
                        continue;
                    };
                    let _ = conn.set_write_timeout(Some(Duration::from_secs(2)));
                    let agent = agent_key();
                    if send_line(&mut conn, &register(&agent)).is_err() {
                        std::thread::sleep(Duration::from_secs(2));
                        continue;
                    }
                    let mut reader = BufReader::new(conn.try_clone().expect("socket clone"));
                    match read_line(&mut reader) {
                        Some(v) if v["t"] == "registered" => {}
                        Some(v) if v["t"] == "refused" => {
                            let why = v["reason"].as_str().unwrap_or("Loop refused this designer").to_string();
                            let _ = write_private(&dir.join("error"), &format!("Loop refused the designer: {why}\n"));
                            shared.stop();
                            return;
                        }
                        _ => {
                            std::thread::sleep(Duration::from_secs(2));
                            continue;
                        }
                    }
                    let binding = {
                        let mut st = shared.state.lock().unwrap();
                        st.forget();
                        st.bindings += 1;
                        st.binding = st.bindings;
                        st.binding
                    };
                    *shared.writer.lock().unwrap() = Some((binding, conn));
                    if !said_ready {
                        let _ = write_private(&dir.join("ready"), "connected");
                        said_ready = true;
                    }
                    // The session's key can change while Loop stays connected (its MCP connects or restarts).
                    // Then this connection is dropped, so the next registration names the key `agents running`
                    // now lists and Loop can still match this designer (Greptile on #1931).
                    let bound = Arc::new(std::sync::atomic::AtomicBool::new(true));
                    if let Ok(watched) = reader.get_ref().try_clone() {
                        let (bound, agent_key, agent) = (bound.clone(), agent_key.clone(), agent.clone());
                        std::thread::spawn(move || loop {
                            std::thread::sleep(Duration::from_secs(10));
                            if !bound.load(std::sync::atomic::Ordering::Relaxed) {
                                return;
                            }
                            if agent_key() != agent {
                                let _ = watched.shutdown(std::net::Shutdown::Both);
                                return;
                            }
                        });
                    }
                    while let Some(msg) = read_line(&mut reader) {
                        // Connection-level refusal (superseded, account-changed, stopped, bad-frame): unbound, so stop.
                        if msg["t"] == "refused" && msg.get("txId").is_none() {
                            let why = msg["reason"].as_str().unwrap_or("stopped").to_string();
                            let _ = write_private(&dir.join("error"), &format!("Loop let this designer go: {why}\n"));
                            *shared.writer.lock().unwrap() = None;
                            shared.stop();
                            return;
                        }
                        handle_from_loop(&shared, binding, msg);
                    }
                    bound.store(false, std::sync::atomic::Ordering::Relaxed);
                    // Lost: whatever Loop asked for is void until it asks again on a new binding.
                    {
                        let mut w = shared.writer.lock().unwrap();
                        if w.as_ref().is_some_and(|(b, _)| *b == binding) {
                            *w = None;
                        }
                    }
                    shared.state.lock().unwrap().forget();
                    std::thread::sleep(Duration::from_secs(1));
                }
            });
        }

        // The agent's lifetime is ours: the same process, start time and all, not just its pid.
        {
            let shared = shared.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(1));
                if parent != 0 && started(parent).as_deref() != Some(parent_start.as_str()) {
                    shared.stop();
                    return;
                }
            });
        }

        listener.set_nonblocking(true).ok();
        loop {
            if shared.state.lock().unwrap().stop {
                break;
            }
            match listener.accept() {
                Ok((conn, _)) => {
                    let _ = conn.set_nonblocking(false);
                    if !same_user(&conn) {
                        continue;
                    }
                    let shared = shared.clone();
                    let secret = secret.clone();
                    std::thread::spawn(move || handle_agent(&shared, &secret, conn));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
        for f in ["serve.sock", "token", "ready"] {
            let _ = std::fs::remove_file(dir.join(f));
        }
        0
    }

    fn refuse_to_loop(shared: &Shared, binding: u64, tx: &str, draw: &str, reason: &str, detail: Option<&str>) {
        let mut v = json!({ "t": "refused", "txId": tx, "drawId": draw, "reason": reason });
        if let Some(d) = detail {
            v["detail"] = Value::String(d.to_string());
        }
        let _ = shared.to_loop(binding, &v);
    }

    /// A refusal for a drawless transaction: an ask (critique, audit) names no draw at all; a removal or an apply keeps
    /// the keep's frame, with an empty drawId.
    fn refuse_drawless(shared: &Shared, binding: u64, tx: &str, op: &str, reason: &str, detail: Option<&str>) {
        if !READS.contains(&op) {
            return refuse_to_loop(shared, binding, tx, "", reason, detail);
        }
        let mut v = json!({ "t": "refused", "txId": tx, "reason": reason });
        if let Some(d) = detail {
            v["detail"] = Value::String(d.to_string());
        }
        let _ = shared.to_loop(binding, &v);
    }

    fn handle_from_loop(shared: &Shared, binding: u64, msg: Value) {
        let kind = msg["t"].as_str().unwrap_or("").to_string();
        if ["remove", "apply", "critique", "audit"].contains(&kind.as_str()) {
            return take_drawless(shared, binding, &kind, &msg);
        }
        // An ask Loop let go (the pick changed, the page went, the key was pressed again): forget it, queued or handed,
        // so its findings are refused and nothing reaches the agent for it.
        if kind == "cancel" && msg["drawId"].as_str().unwrap_or("").is_empty() {
            let tx = msg["txId"].as_str().unwrap_or("");
            let mut st = shared.state.lock().unwrap();
            if st.binding == binding && st.keeps.get(tx).is_some_and(|k| READS.contains(&k.op)) {
                st.keeps.remove(tx);
                st.queue.retain(|q| q["txId"].as_str() != Some(tx));
            }
            return;
        }
        let draw = msg["drawId"].as_str().unwrap_or("").to_string();
        if draw.is_empty() {
            return;
        }
        if kind == "cancel" {
            // A newer draw, a let go or lapsed ownership superseded it: forget it, queued, open or proposed.
            let mut st = shared.state.lock().unwrap();
            if st.binding == binding {
                st.draws.insert(draw.clone(), Draw::Cancelled);
                st.drop_draw(&draw);
            }
            return;
        }
        let tx = msg["txId"].as_str().unwrap_or("").to_string();
        if tx.is_empty() || (kind != "draw" && kind != "keep") {
            return;
        }
        let item = {
            let st = shared.state.lock().unwrap();
            if st.binding != binding {
                return;
            }
            if kind == "draw" {
                if st.draws.contains_key(&draw) {
                    return;
                }
                msg
            } else {
                // A keep applies a version this designer itself proposed for that draw, once per transaction.
                if st.keeps.contains_key(&tx) {
                    return;
                }
                let variant = msg["variantId"].as_str().unwrap_or("").to_string();
                let found = match st.draws.get(&draw) {
                    Some(Draw::Proposed { asked, versions }) => {
                        versions.as_array().and_then(|vs| vs.iter().find(|v| v["variantId"] == variant.as_str())).map(|v| (asked.clone(), v.clone()))
                    }
                    _ => None,
                };
                let Some((asked, version)) = found else {
                    drop(st);
                    refuse_to_loop(shared, binding, &tx, &draw, "unknown-version", None);
                    return;
                };
                let mut element = asked["element"].clone();
                element["origin"] = asked["origin"].clone();
                json!({ "t": "keep", "txId": tx, "drawId": draw, "variantId": variant, "element": element, "version": version })
            }
        };
        if let Err(reason) = owner::check(&origin_of(&item), &shared.tree) {
            refuse_to_loop(shared, binding, &tx, &draw, "not-your-server", Some(&reason));
            return;
        }
        let mut st = shared.state.lock().unwrap();
        if st.binding != binding || st.stop || matches!(st.draws.get(&draw), Some(Draw::Cancelled)) {
            return;
        }
        if kind == "draw" {
            if st.draws.contains_key(&draw) {
                return;
            }
            st.draws.insert(draw, Draw::Open { tx, asked: item.clone() });
        } else {
            if st.keeps.contains_key(&tx) {
                return;
            }
            st.keeps.insert(tx, Keep { draw, handed: false, op: "keep" });
        }
        st.queue.push_back(item);
        shared.wake.notify_all();
    }

    /// What this designer tells Loop when it registers. `capabilities`: the requests it takes beyond draws and keeps,
    /// so Loop sends a removal or an apply only to a designer that won't drop it.
    fn register_frame(session_id: &str, session_gen: u64, tree: &Path, agent_name: &str, parent: u32) -> Value {
        json!({
            "t": "register", "proto": 1, "sessionId": session_id, "sessionGen": session_gen,
            "worktree": tree.to_string_lossy(), "repoName": tree.file_name().map(|n| n.to_string_lossy().into_owned()),
            "agentName": agent_name, "pid": parent, "capabilities": ["remove", "apply", "critique", "audit"],
        })
    }

    /// A removal, a version Instant drew, or a critique or audit of the pick (REN-2916 wire addendum, REN-3145): a
    /// transaction of its own, tied to no draw of this designer's. The agent sees the element with its origin and source
    /// inside it, as a keep's.
    fn take_drawless(shared: &Shared, binding: u64, kind: &str, msg: &Value) {
        let Some(op) = ["remove", "apply", "critique", "audit"].into_iter().find(|k| *k == kind) else { return };
        let tx = msg["txId"].as_str().unwrap_or("").to_string();
        let html_ok = msg["element"]["html"].is_string() && (op != "apply" || msg["version"]["html"].is_string());
        if tx.is_empty() || !html_ok {
            return;
        }
        let mut element = msg["element"].clone();
        element["origin"] = msg["origin"].clone();
        element["source"] = msg["source"].clone();
        let mut item = json!({ "t": kind, "txId": tx, "element": element });
        if kind == "apply" {
            item["version"] = msg["version"].clone();
        }
        if shared.state.lock().unwrap().keeps.contains_key(&tx) {
            return;
        }
        if let Err(reason) = owner::check(&origin_of(&item), &shared.tree) {
            refuse_drawless(shared, binding, &tx, op, "not-your-server", Some(&reason));
            return;
        }
        let mut st = shared.state.lock().unwrap();
        if st.binding != binding || st.stop || st.keeps.contains_key(&tx) {
            return;
        }
        st.keeps.insert(tx, Keep { draw: String::new(), handed: false, op });
        st.queue.push_back(item);
        shared.wake.notify_all();
    }

    /// The next request for the agent, checked again as it is handed over: the port's owner may have
    /// changed while it waited.
    fn next_item(shared: &Shared) -> Value {
        let until = Instant::now() + Duration::from_secs(NEXT_WAIT_SECS);
        loop {
            let (item, binding) = {
                let mut st = shared.state.lock().unwrap();
                loop {
                    if st.stop {
                        return json!({ "t": "stopped" });
                    }
                    if let Some(item) = st.queue.pop_front() {
                        break (item, st.binding);
                    }
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return json!({ "t": "idle", "loop": if st.binding != 0 { "connected" } else { "waiting" } });
                    }
                    st = shared.wake.wait_timeout(st, left).unwrap().0;
                }
            };
            let draw = item["drawId"].as_str().unwrap_or("").to_string();
            let tx = item["txId"].as_str().unwrap_or("").to_string();
            let checked = owner::check(&origin_of(&item), &shared.tree);
            let mut st = shared.state.lock().unwrap();
            // A removal or an apply belongs to no draw: only its binding has to hold.
            let drawless = ["remove", "apply", "critique", "audit"].iter().any(|k| item["t"] == *k);
            let live = st.binding == binding && binding != 0 && !st.stop && (drawless || !matches!(st.draws.get(&draw), Some(Draw::Cancelled) | None));
            match checked {
                Ok(()) if live => {
                    if item["t"] != "draw" {
                        match st.keeps.get_mut(&tx) {
                            Some(k) => k.handed = true,
                            None => continue,
                        }
                    }
                    return item;
                }
                Ok(()) => {}
                Err(reason) => {
                    if item["t"] == "draw" {
                        st.draws.remove(&draw);
                    } else {
                        st.keeps.remove(&tx);
                    }
                    drop(st);
                    if live && draw.is_empty() {
                        refuse_drawless(shared, binding, &tx, item["t"].as_str().unwrap_or(""), "not-your-server", Some(&reason));
                    } else if live {
                        refuse_to_loop(shared, binding, &tx, &draw, "not-your-server", Some(&reason));
                    }
                }
            }
        }
    }

    /// `next`'s reply to the agent; a request it can't be written to goes back for the agent's next `next`.
    fn hand_over(shared: &Shared, conn: &mut UnixStream, item: Value) {
        if send_line(conn, &item).is_err() {
            requeue(shared, item);
        }
    }

    /// A request whose `next` was gone before it could hear it (the agent's shell timed the command out mid-wait):
    /// back at the front, unhanded, for the agent's next `next`, which checks it again as any other.
    fn requeue(shared: &Shared, item: Value) {
        if !matches!(item["t"].as_str(), Some("draw" | "keep" | "remove" | "apply" | "critique" | "audit")) {
            return;
        }
        let mut st = shared.state.lock().unwrap();
        if item["t"] != "draw" {
            match st.keeps.get_mut(item["txId"].as_str().unwrap_or("")) {
                Some(k) => k.handed = false,
                None => return,
            }
        }
        st.queue.push_front(item);
        shared.wake.notify_all();
    }

    fn answer(shared: &Shared, req: &Value) -> Value {
        let draw = req["drawId"].as_str().unwrap_or("").to_string();
        let versions = req["versions"].clone();
        let closed = || json!({ "error": format!("Draw {draw} isn't open: it was answered, or Loop moved on to a newer one. Run {} designer next.", me()) });
        let (tx, asked, binding) = {
            let mut st = shared.state.lock().unwrap();
            if !matches!(st.draws.get(&draw), Some(Draw::Open { .. })) {
                return closed();
            }
            let Some(Draw::Open { tx, asked }) = st.draws.insert(draw.clone(), Draw::Answering) else { return closed() };
            (tx, asked, st.binding)
        };
        let frame_v = json!({ "t": "answer", "txId": tx, "drawId": draw, "versions": versions });
        if frame(&frame_v).is_none() {
            let mut st = shared.state.lock().unwrap();
            if st.binding == binding && matches!(st.draws.get(&draw), Some(Draw::Answering)) {
                st.draws.insert(draw, Draw::Open { tx, asked });
            }
            return json!({ "error": "These versions are too large to send together; make them smaller." });
        }
        let moved_on = || json!({ "error": format!("Loop moved on from draw {draw} while it was being sent. Run {} designer next.", me()) });
        {
            // Proposed before the send: Loop can answer with a keep the moment the versions reach it, and a keep
            // finds only a proposed draw's versions (review on #1881). A cancel or a lost connection meanwhile
            // still wins, and nothing missing is ever recreated.
            let mut st = shared.state.lock().unwrap();
            if st.binding != binding || !matches!(st.draws.get(&draw), Some(Draw::Answering)) {
                return moved_on();
            }
            st.draws.insert(draw.clone(), Draw::Proposed { asked, versions });
        }
        let sent = shared.to_loop(binding, &frame_v);
        let mut st = shared.state.lock().unwrap();
        if st.binding != binding || !matches!(st.draws.get(&draw), Some(Draw::Proposed { .. })) {
            return moved_on();
        }
        if sent {
            json!({ "ok": true, "said": "Sent three versions to Loop." })
        } else {
            st.draws.remove(&draw);
            json!({ "error": "Loop's connection dropped; nothing was sent. Loop will ask again once it's back." })
        }
    }

    fn applied(shared: &Shared, req: &Value) -> Value {
        let tx = req["txId"].as_str().unwrap_or("").to_string();
        let binding = {
            let mut st = shared.state.lock().unwrap();
            // A removal's or an apply's transaction has no draw to outlive.
            let ok = st.keeps.get(&tx).is_some_and(|k| k.handed && (k.draw.is_empty() || !matches!(st.draws.get(&k.draw), Some(Draw::Cancelled) | None)));
            if !ok {
                return json!({ "error": format!("Keep {tx} isn't open: it wasn't handed to this designer, or Loop moved on.") });
            }
            if READS.contains(&st.keeps[&tx].op) {
                return json!({ "error": format!("{tx} is a critique: send its findings with {} designer findings {tx} <file>.", me()) });
            }
            st.keeps.remove(&tx);
            st.binding
        };
        if shared.to_loop(binding, &json!({ "t": "applied", "txId": tx })) {
            json!({ "ok": true, "said": "Told Loop it's applied." })
        } else {
            json!({ "error": "Loop's connection dropped before it heard; the change is in your source." })
        }
    }

    /// A critique's or an audit's findings, back to Loop for the pick (REN-3145). Once per transaction, and only for
    /// one handed to this agent; the rows were checked by `read_findings` before they came.
    fn findings(shared: &Shared, req: &Value) -> Value {
        let tx = req["txId"].as_str().unwrap_or("").to_string();
        let binding = {
            let mut st = shared.state.lock().unwrap();
            let ok = st.keeps.get(&tx).is_some_and(|k| k.handed && READS.contains(&k.op));
            if !ok {
                return json!({ "error": format!("{tx} isn't an open critique or audit: it wasn't handed to this designer, or Loop moved on.") });
            }
            st.keeps.remove(&tx);
            st.binding
        };
        let rows = req["findings"].as_array().cloned().unwrap_or_default();
        let n = rows.len();
        if shared.to_loop(binding, &json!({ "t": "findings", "txId": tx, "findings": rows })) {
            json!({ "ok": true, "said": format!("Sent {n} finding{} to Loop.", if n == 1 { "" } else { "s" }) })
        } else {
            json!({ "error": "Loop's connection dropped before it heard; the critique is still saved in .impeccable." })
        }
    }

    fn handle_agent(shared: &Shared, secret: &str, mut conn: UnixStream) {
        let mut reader = BufReader::new(conn.try_clone().expect("socket clone"));
        let Some(req) = read_line(&mut reader) else { return };
        if req["token"].as_str() != Some(secret) {
            let _ = send_line(&mut conn, &json!({ "error": "This designer belongs to another session." }));
            return;
        }
        let reply = match req["op"].as_str().unwrap_or("") {
            "ping" => json!({ "ok": true }),
            "next" => return hand_over(shared, &mut conn, next_item(shared)),
            "answer" => answer(shared, &req),
            "applied" => applied(shared, &req),
            "findings" => findings(shared, &req),
            "stop" => {
                shared.stop();
                json!({ "ok": true, "said": "Stopped designing for this repository." })
            }
            _ => json!({ "error": "Unknown request." }),
        };
        let _ = send_line(&mut conn, &reply);
    }

    /// `next`, `answer`, `applied` and `stop`: one request to this repository's serve.
    pub fn client(io: &mut Io, req: Value) -> i32 {
        let dir = match worktree(io).and_then(|t| session_dir(io, &t)) {
            Ok(d) => d,
            Err(e) => {
                io.err(&format!("{e}\n"));
                return 1;
            }
        };
        let Some(reply) = ask(&dir, &req) else {
            io.err(&format!("No designer is running for this repository. Run {} designer first.\n", me()));
            return 1;
        };
        if let Some(e) = reply["error"].as_str() {
            io.err(&format!("{e}\n"));
            return 1;
        }
        if let Some(said) = reply["said"].as_str() {
            io.out(&format!("{said}\n"));
        } else {
            io.out(&format!("{}\n", serde_json::to_string(&reply).unwrap_or_default()));
        }
        0
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        // Catches (review on #1881) a valid keep refused as unknown-version: the versions reached Loop while the
        // draw still read Answering, so a keep that came straight back found nothing proposed to apply.
        #[test]
        fn a_draw_is_proposed_by_the_time_loop_can_read_its_versions() {
            let (ours, mut loops) = UnixStream::pair().unwrap();
            let shared = Arc::new(Shared {
                state: Mutex::new(State::default()),
                wake: Condvar::new(),
                writer: Mutex::new(Some((1, ours))),
                tree: PathBuf::from("/"),
            });
            {
                let mut st = shared.state.lock().unwrap();
                st.binding = 1;
                st.draws.insert("d1".into(), Draw::Open { tx: "t1".into(), asked: json!({ "element": {} }) });
            }
            let reader = {
                let shared = shared.clone();
                std::thread::spawn(move || {
                    let mut line = String::new();
                    BufReader::new(&mut loops).read_line(&mut line).unwrap();
                    // Loop holds the frame: a keep it sends now must find the versions.
                    let proposed = matches!(shared.state.lock().unwrap().draws.get("d1"), Some(Draw::Proposed { .. }));
                    (serde_json::from_str::<Value>(&line).unwrap(), proposed)
                })
            };
            let versions = json!([{ "variantId": "a" }, { "variantId": "b" }, { "variantId": "c" }]);
            let said = answer(&shared, &json!({ "drawId": "d1", "versions": versions }));
            assert_eq!(said["ok"], true, "{said}");
            let (frame, proposed) = reader.join().unwrap();
            assert_eq!((frame["t"].clone(), frame["drawId"].clone()), (json!("answer"), json!("d1")));
            assert!(proposed, "the draw was still being answered when Loop could read the versions");

            // A cancel while the versions are on their way still wins.
            shared.state.lock().unwrap().draws.insert("d1".into(), Draw::Cancelled);
            let again = answer(&shared, &json!({ "drawId": "d1", "versions": versions }));
            assert!(again.get("error").is_some(), "{again}");
        }

        // Catches (REN-2916 item 6) a request lost to an agent shell that killed `designer next` mid-wait: the serve
        // took it for the dead command, its reply had nowhere to go, and Loop waited on versions no agent ever saw.
        #[test]
        fn a_request_its_next_never_heard_waits_for_the_next_next() {
            let (ours, _loops) = UnixStream::pair().unwrap();
            let shared = Arc::new(Shared {
                state: Mutex::new(State::default()),
                wake: Condvar::new(),
                writer: Mutex::new(Some((1, ours))),
                tree: PathBuf::from("/"),
            });
            let (mut agent, mut serve) = UnixStream::pair().unwrap();
            send_line(&mut agent, &json!({ "token": "s", "op": "next" })).unwrap();
            // Close `serve`'s write side before dropping `agent`: on macOS `socketpair` has no
            // `SOCK_CLOEXEC`, so a sibling test spawning `lsof`/`ps` can inherit `agent`'s fd
            // before `FIOCLEX` and keep `serve` writable across `drop(agent)`.
            serve.shutdown(std::net::Shutdown::Write).unwrap();
            drop(agent);
            let draw = json!({ "t": "draw", "drawId": "d1", "txId": "t1" });
            let keep = json!({ "t": "keep", "drawId": "d1", "txId": "t2" });
            {
                let mut st = shared.state.lock().unwrap();
                st.keeps.insert("t2".into(), Keep { draw: "d1".into(), handed: true, op: "keep" });
                st.queue.push_back(json!({ "t": "draw", "drawId": "d2", "txId": "t3" }));
            }
            // The agent's end is gone: each reply can't be written, so neither request is lost.
            hand_over(&shared, &mut serve, keep);
            hand_over(&shared, &mut serve, draw);
            hand_over(&shared, &mut serve, json!({ "t": "idle" }));
            let st = shared.state.lock().unwrap();
            let order: Vec<_> = st.queue.iter().map(|i| i["txId"].clone()).collect();
            assert_eq!(order, [json!("t1"), json!("t2"), json!("t3")]);
            assert!(!st.keeps["t2"].handed, "a keep no agent heard reads as handed");
        }

        // Catches a removal or an apply lost the same way: they have no draw, but their transaction still waits on
        // the agent, so a dead `next` must hand them back too.
        #[test]
        fn a_removal_or_apply_its_next_never_heard_waits_for_the_next_next() {
            let (ours, _loops) = UnixStream::pair().unwrap();
            let shared = Arc::new(Shared {
                state: Mutex::new(State::default()),
                wake: Condvar::new(),
                writer: Mutex::new(Some((1, ours))),
                tree: PathBuf::from("/"),
            });
            let (mut agent, mut serve) = UnixStream::pair().unwrap();
            send_line(&mut agent, &json!({ "token": "s", "op": "next" })).unwrap();
            // Close `serve`'s write side before dropping `agent`: on macOS `socketpair` has no
            // `SOCK_CLOEXEC`, so a sibling test spawning `lsof`/`ps` can inherit `agent`'s fd
            // before `FIOCLEX` and keep `serve` writable across `drop(agent)`.
            serve.shutdown(std::net::Shutdown::Write).unwrap();
            drop(agent);
            {
                let mut st = shared.state.lock().unwrap();
                st.keeps.insert("r1".into(), Keep { draw: String::new(), handed: true, op: "remove" });
                st.keeps.insert("a1".into(), Keep { draw: String::new(), handed: true, op: "apply" });
                st.keeps.insert("c1".into(), Keep { draw: String::new(), handed: true, op: "critique" });
            }
            hand_over(&shared, &mut serve, json!({ "t": "critique", "txId": "c1", "element": {} }));
            hand_over(&shared, &mut serve, json!({ "t": "apply", "txId": "a1", "element": {}, "version": {} }));
            hand_over(&shared, &mut serve, json!({ "t": "remove", "txId": "r1", "element": {} }));
            let st = shared.state.lock().unwrap();
            let order: Vec<_> = st.queue.iter().map(|i| i["txId"].clone()).collect();
            assert_eq!(order, [json!("r1"), json!("a1"), json!("c1")]);
            assert!(["r1", "a1", "c1"].iter().all(|tx| !st.keeps[*tx].handed), "a request no agent heard reads as handed");
        }

        // Catches (REN-2916) Loop sending a removal or an apply to a designer that never said it takes them.
        #[test]
        fn registering_says_it_takes_removals_and_applies() {
            let frame = register_frame("s", 1, Path::new("/tmp/tavola"), "claude", 7);
            assert_eq!((frame["t"].clone(), frame["repoName"].clone()), (json!("register"), json!("tavola")));
            assert_eq!(frame["capabilities"], json!(["remove", "apply", "critique", "audit"]));
        }

        // Catches (REN-2916, Delete on a pick) a removal or an Instant version dropped for having no draw: the agent
        // never heard it, and Loop waited on a source change nobody was asked to make.
        #[test]
        fn a_removal_and_an_apply_reach_the_agent_and_their_applied_reaches_loop() {
            // The page's server: this test, listening and accepting, so the port-owner check finds it.
            let page = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let at = page.local_addr().unwrap();
            let origin = format!("http://127.0.0.1:{}", at.port());
            let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let server = {
                let done = done.clone();
                std::thread::spawn(move || {
                    let mut held = Vec::new();
                    for c in page.incoming() {
                        if done.load(std::sync::atomic::Ordering::SeqCst) {
                            break;
                        }
                        held.push(c);
                    }
                })
            };
            let (ours, loops) = UnixStream::pair().unwrap();
            let shared = Arc::new(Shared {
                state: Mutex::new(State::default()),
                wake: Condvar::new(),
                writer: Mutex::new(Some((1, ours))),
                tree: PathBuf::from("/"),
            });
            shared.state.lock().unwrap().binding = 1;
            let element = json!({ "name": "Reserve", "html": "<div class=\"reserve\"></div>", "css": "" });
            let source = json!({ "file": "book.html", "line": 118 });
            handle_from_loop(&shared, 1, json!({ "t": "remove", "txId": "r1", "origin": origin, "element": element, "source": source }));
            handle_from_loop(&shared, 1, json!({ "t": "apply", "txId": "a1", "origin": origin, "element": element, "source": source, "version": { "html": "<b>Reserve</b>", "css": "" } }));
            // An apply without its version is no request.
            handle_from_loop(&shared, 1, json!({ "t": "apply", "txId": "a2", "origin": origin, "element": element, "source": source }));

            let removal = next_item(&shared);
            assert_eq!((removal["t"].clone(), removal["txId"].clone()), (json!("remove"), json!("r1")), "{removal}");
            assert_eq!((removal["element"]["origin"].clone(), removal["element"]["source"].clone()), (json!(origin), source.clone()));
            let apply = next_item(&shared);
            assert_eq!((apply["t"].clone(), apply["version"]["html"].clone()), (json!("apply"), json!("<b>Reserve</b>")), "{apply}");
            assert!(shared.state.lock().unwrap().queue.is_empty(), "an apply without its version was queued");

            let mut from_loop = BufReader::new(loops);
            for tx in ["r1", "a1"] {
                let said = applied(&shared, &json!({ "txId": tx }));
                assert_eq!(said["ok"], true, "{said}");
                let mut line = String::new();
                from_loop.read_line(&mut line).unwrap();
                assert_eq!(serde_json::from_str::<Value>(&line).unwrap(), json!({ "t": "applied", "txId": tx }));
            }
            // Once, each.
            assert!(applied(&shared, &json!({ "txId": "r1" })).get("error").is_some());
            // The page's server stops: one last connection wakes it to see it's done, and its connections close with it.
            done.store(true, std::sync::atomic::Ordering::SeqCst);
            let _ = std::net::TcpStream::connect(at);
            server.join().unwrap();
        }

        // Catches (REN-3145) a critique of the pick that never reaches the agent, closes on `applied` as if the source
        // changed, or sends its findings twice.
        #[test]
        fn a_critique_reaches_the_agent_and_only_its_findings_close_it() {
            let page = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let at = page.local_addr().unwrap();
            let origin = format!("http://127.0.0.1:{}", at.port());
            let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let server = {
                let done = done.clone();
                std::thread::spawn(move || {
                    let mut held = Vec::new();
                    for c in page.incoming() {
                        if done.load(std::sync::atomic::Ordering::SeqCst) {
                            break;
                        }
                        held.push(c);
                    }
                })
            };
            let (ours, loops) = UnixStream::pair().unwrap();
            let shared = Arc::new(Shared {
                state: Mutex::new(State::default()),
                wake: Condvar::new(),
                writer: Mutex::new(Some((1, ours))),
                tree: PathBuf::from("/"),
            });
            shared.state.lock().unwrap().binding = 1;
            let element = json!({ "name": "Reserve", "html": "<div class=\"reserve\"></div>", "css": "" });
            let source = json!({ "file": "book.html", "line": 118 });
            let mut from_loop = BufReader::new(loops);
            // An ask on a page nobody here serves is refused, naming no draw.
            let dead = { let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); l.local_addr().unwrap().port() };
            handle_from_loop(&shared, 1, json!({ "t": "critique", "txId": "c0", "origin": format!("http://127.0.0.1:{dead}"), "element": element, "source": source }));
            let mut line = String::new();
            from_loop.read_line(&mut line).unwrap();
            let refused: Value = serde_json::from_str(&line).unwrap();
            assert_eq!((refused["t"].clone(), refused["txId"].clone(), refused.get("drawId")), (json!("refused"), json!("c0"), None), "{refused}");
            // Asks Loop lets go are forgotten, queued or handed: none reaches the agent, and no findings are taken.
            handle_from_loop(&shared, 1, json!({ "t": "critique", "txId": "c2", "origin": origin, "element": element, "source": source }));
            handle_from_loop(&shared, 1, json!({ "t": "cancel", "txId": "c2" }));
            assert!(shared.state.lock().unwrap().queue.is_empty(), "a cancelled ask stayed queued");
            handle_from_loop(&shared, 1, json!({ "t": "critique", "txId": "c3", "origin": origin, "element": element, "source": source }));
            assert_eq!(next_item(&shared)["txId"], json!("c3"));
            handle_from_loop(&shared, 1, json!({ "t": "cancel", "txId": "c3" }));
            assert!(findings(&shared, &json!({ "txId": "c3", "findings": [] })).get("error").is_some(), "a cancelled ask took findings");
            handle_from_loop(&shared, 1, json!({ "t": "audit", "txId": "c1", "origin": origin, "element": element, "source": source }));
            handle_from_loop(&shared, 1, json!({ "t": "remove", "txId": "r1", "origin": origin, "element": element, "source": source }));

            let audit = next_item(&shared);
            assert_eq!((audit["t"].clone(), audit["txId"].clone(), audit["element"]["source"].clone()), (json!("audit"), json!("c1"), source.clone()), "{audit}");
            let _removal = next_item(&shared);
            // A critique isn't a source change, and a removal has no findings.
            assert!(applied(&shared, &json!({ "txId": "c1" })).get("error").is_some());
            assert!(findings(&shared, &json!({ "txId": "r1", "findings": [] })).get("error").is_some());

            let rows = json!([{ "n": 1, "kind": "P1", "what": "Reserve is 36 px tall", "fix": "Make it 44 px", "where": ".reserve .btn" }]);
            assert_eq!(findings(&shared, &json!({ "txId": "c1", "findings": rows }))["ok"], true);
            line.clear();
            from_loop.read_line(&mut line).unwrap();
            assert_eq!(serde_json::from_str::<Value>(&line).unwrap(), json!({ "t": "findings", "txId": "c1", "findings": rows }));
            // Once.
            assert!(findings(&shared, &json!({ "txId": "c1", "findings": rows })).get("error").is_some());
            done.store(true, std::sync::atomic::Ordering::SeqCst);
            let _ = std::net::TcpStream::connect(at);
            server.join().unwrap();
        }
    }
}

#[cfg(test)]
mod unrooted_tests {
    use super::unrooted;

    // Catches (REN-2916, pristine-live's film) an agent's `.card { … }` reaching Loop, where sanitize drops it and the
    // version looks unchanged: the first selector sanitize would drop is named, inside @media too.
    #[test]
    fn names_the_first_selector_sanitize_would_drop() {
        assert_eq!(unrooted(".card { color: red }").as_deref(), Some(".card"));
        assert_eq!(unrooted(".v-root, .card { color: red }").as_deref(), Some(".card"));
        assert_eq!(unrooted(".v-root-ish { color: red }").as_deref(), Some(".v-root-ish"));
        assert_eq!(unrooted("@media (min-width: 40em) { .v-root { gap: 1rem } h2 { margin: 0 } }").as_deref(), Some("h2"));
        assert_eq!(unrooted("@supports (display: grid) { @media print { .x {} } }").as_deref(), Some(".x"));
    }

    // Catches a refusal of css sanitize keeps: rooted selectors, comments, strings and blocks it never judges.
        // Catches (Greptile on #1931): an unclosed grouping rule ending in a multi-byte character panicking
    // `designer answer` instead of answering.
    #[test]
    fn an_unclosed_block_never_panics() {
        assert_eq!(unrooted("@media all { .v-root { --label: café"), None);
        assert_eq!(unrooted("@media all { .card { --label: café").as_deref(), Some(".card"));
    }

#[test]
    fn passes_what_sanitize_keeps() {
        for css in [
            "",
            ".v-root { display: grid }",
            ".v-root .card, .v-root>h2, .v-root:hover, .v-root.big, .v-root[data-x=\"a,b\"] { color: red }",
            "/* .card { } */ .v-root { content: \"} .card {\" }",
            "@keyframes fade { from { opacity: 0 } to { opacity: 1 } } .v-root { animation: fade 1s }",
            "@media (max-width: 30em) { .v-root .card { padding: 0 } }",
            "@font-face { font-family: X; src: local(X) } @import url(x.css);",
            ".v-root :is(.a, .b) { color: red }",
        ] {
            assert_eq!(unrooted(css), None, "{css}");
        }
    }
}

#[cfg(test)]
mod findings_tests {
    use super::read_findings;
    use impeccable_common::Io;
    use serde_json::json;

    fn read(body: &str) -> Result<serde_json::Value, String> {
        let dir = std::env::temp_dir().join(format!("designer-findings-{}-{}", std::process::id(), body.len()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("f.json"), body).unwrap();
        let (io, _) = Io::captured("", dir.clone(), Default::default());
        let out = read_findings(&io, "f.json");
        let _ = std::fs::remove_dir_all(&dir);
        out
    }

    // Catches (REN-3145) findings reaching Loop in a shape its list can't draw, past the cap, or carrying fields beyond
    // the four a finding has.
    #[test]
    fn findings_go_out_numbered_in_checks_shape_and_nothing_else() {
        let rows = read(r#"[{"severity":"p1","what":" Reserve is 36 px tall ","fix":"Make it 44 px","where":".btn","secret":"x"},{"severity":"P3","what":"Gap reads loose"}]"#).unwrap();
        assert_eq!(rows, json!([
            { "n": 1, "kind": "P1", "what": "Reserve is 36 px tall", "fix": "Make it 44 px", "where": ".btn" },
            { "n": 2, "kind": "P3", "what": "Gap reads loose", "fix": "", "where": "" },
        ]));
        assert!(read(r#"{"findings":[]}"#).unwrap().as_array().unwrap().is_empty(), "no findings is a finished critique too");
        for bad in [
            r#"[{"severity":"high","what":"x"}]"#,
            r#"[{"severity":"P1","what":"  "}]"#,
            r#"{"what":"x"}"#,
            "not json",
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
        let thirteen = format!("[{}]", vec![r#"{"severity":"P2","what":"x"}"#; 13].join(","));
        assert!(read(&thirteen).is_err());
        assert!(read(&format!(r#"[{{"severity":"P2","what":"{}"}}]"#, "x".repeat(401))).is_err());
    }
}
