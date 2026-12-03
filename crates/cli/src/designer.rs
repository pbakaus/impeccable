//! `impeccable designer`: the person's own coding agent as Loop's designer for Live (REN-2916).
//!
//! `impeccable designer` starts `designer serve` in the background. It lives as long as the agent's
//! process, connects to Loop's `designer.sock` and registers this repository. Loop sends it draws
//! (an element to draw three versions of) and keeps (the version the person kept). The agent takes
//! them one at a time with `designer next`, replies with `designer answer <drawId> <file>`, and
//! reports `designer applied <txId>` once a kept version is in the source.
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

const USAGE: &str = "Usage: impeccable designer [next | answer <drawId> <file> | applied <txId> | stop]

Lets Impeccable Loop ask your coding agent for versions of what you pick in your page (Live).

  impeccable designer              start, for this repository, while your agent runs
  impeccable designer next         wait for the next request; prints one JSON object
  impeccable designer answer <drawId> <file>
                                   send three versions: a JSON array of {\"html\",\"css\"}
  impeccable designer applied <txId>
                                   say the kept version is in the source
  impeccable designer stop         stop for this repository
";

/// One version, its HTML and CSS together.
const VERSION_MAX: usize = 64 * 1024;
/// One wire line: room for three full versions after JSON escaping.
const LINE_MAX: usize = 1024 * 1024;
/// How long `next` waits before answering `idle`, under an agent's usual two-minute tool limit.
const NEXT_WAIT_SECS: u64 = 90;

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
        return Err("Run impeccable designer inside your project's repository.".into());
    }
    std::fs::canonicalize(&top).map_err(|e| format!("Couldn't read {top}: {e}"))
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
        out.push(json!({ "variantId": (i + 1).to_string(), "html": html, "css": css }));
    }
    Ok(Value::Array(out))
}

/// Who serves an origin: captain-4's rule that a draw is only for pages this repository serves.
pub mod owner {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::Duration;

    #[derive(Debug, PartialEq, Eq)]
    struct Listener {
        pid: u32,
        uid: u32,
        v6: bool,
        /// lsof's name for the bound address: `127.0.0.1:5173`, `[::1]:5173`, `*:5173`.
        addr: String,
    }

    impl Listener {
        /// Whether this listener takes connections to the loopback address of its family.
        fn covers_loopback(&self, v6: bool) -> bool {
            self.v6 == v6 && (self.addr.starts_with("*:") || if v6 { self.addr.starts_with("[::1]:") } else { self.addr.starts_with("127.") })
        }
    }

    /// Ok when the origin is on this machine and everything listening on its port is this user's own
    /// process running inside `worktree`. The reason otherwise, which starts `not-your-server`.
    pub fn check(origin: &str, worktree: &Path) -> Result<(), String> {
        fn refuse<T>(why: String) -> Result<T, String> {
            Err(format!("not-your-server: {why}"))
        }
        let Ok(url) = url::Url::parse(origin) else { return refuse(format!("{origin} isn't an address")) };
        let local = match url.host() {
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            Some(url::Host::Domain(d)) => {
                let d = d.to_ascii_lowercase();
                d == "localhost" || d.ends_with(".localhost")
            }
            None => false,
        };
        if !local {
            return refuse(format!("{} isn't this machine", url.host_str().unwrap_or(origin)));
        }
        let Some(port) = url.port_or_known_default() else { return refuse(format!("{origin} names no port")) };
        let first = listeners(port).or_else(refuse)?;
        if first.is_empty() {
            return refuse(format!("nothing of yours is listening on port {port}"));
        }
        // What lsof shows must account for every loopback address that answers: a listener it can't
        // see (another user's) would otherwise hide behind one of ours on the other family.
        for (v6, ip) in [(false, IpAddr::V4(Ipv4Addr::LOCALHOST)), (true, IpAddr::V6(Ipv6Addr::LOCALHOST))] {
            let answers = TcpStream::connect_timeout(&SocketAddr::new(ip, port), Duration::from_millis(300)).is_ok();
            if answers && !first.iter().any(|l| l.covers_loopback(v6)) {
                return refuse(format!("something you can't see also listens on {ip} port {port}"));
            }
        }
        let me = unsafe { libc::getuid() } as u32;
        for l in &first {
            if l.uid != me {
                return refuse(format!("port {port} is served by another user's process (pid {})", l.pid));
            }
            let Some(cwd) = cwd_of(l.pid) else {
                return refuse(format!("couldn't read where pid {} runs", l.pid));
            };
            let Ok(cwd) = std::fs::canonicalize(&cwd) else {
                return refuse(format!("couldn't resolve where pid {} runs", l.pid));
            };
            if !cwd.starts_with(worktree) {
                return refuse(format!("port {port} is served from {}, outside {}", cwd.display(), worktree.display()));
            }
        }
        // The same processes still hold the port: a pid that exited and was reused mid-check fails here.
        if listeners(port).or_else(refuse)? != first {
            return refuse(format!("what listens on port {port} changed while it was checked"));
        }
        Ok(())
    }

    /// Listening sockets on a TCP port, any address, from `lsof -F`: complete or an error, never a
    /// partial answer read as whole.
    fn listeners(port: u16) -> Result<Vec<Listener>, String> {
        let out = Command::new("lsof")
            .args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN", "-F", "putn"])
            .output()
            .map_err(|_| "lsof isn't available to tell who listens".to_string())?;
        let text = String::from_utf8_lossy(&out.stdout);
        // lsof exits 1 both for "none found" and for failures; only an empty answer means none.
        if !out.status.success() {
            return if text.trim().is_empty() && out.status.code() == Some(1) { Ok(Vec::new()) } else { Err(format!("couldn't list who listens on port {port}")) };
        }
        let (mut pid, mut uid, mut v6) = (None, None, false);
        let mut found = Vec::new();
        for line in text.lines() {
            let (tag, value) = line.split_at(line.len().min(1));
            match tag {
                "p" => {
                    pid = value.parse().ok();
                    uid = None;
                }
                "u" => uid = value.parse().ok(),
                "t" => v6 = value == "IPv6",
                "n" => {
                    let (Some(pid), Some(uid)) = (pid, uid) else { return Err(format!("couldn't read lsof's answer for port {port}")) };
                    found.push(Listener { pid, uid, v6, addr: value.to_string() });
                }
                _ => {}
            }
        }
        if found.is_empty() {
            return Err(format!("couldn't read lsof's answer for port {port}"));
        }
        found.sort_by(|a, b| (a.pid, a.v6, &a.addr).cmp(&(b.pid, b.v6, &b.addr)));
        found.dedup();
        Ok(found)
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

#[cfg(not(unix))]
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

#[cfg(unix)]
mod imp {
    use super::*;
    use std::collections::{HashMap, HashSet, VecDeque};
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

    /// A folder this user owns, not a link, that no one else may enter. Created 0700 when missing.
    fn private_dir(dir: &Path) -> Result<(), String> {
        match std::fs::symlink_metadata(dir) {
            Err(_) => std::fs::DirBuilder::new().mode(0o700).create(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?,
            Ok(_) => {}
        }
        let meta = std::fs::symlink_metadata(dir).map_err(|e| format!("Couldn't read {}: {e}", dir.display()))?;
        if !meta.file_type().is_dir() || meta.uid() != my_uid() || meta.mode() & 0o077 != 0 {
            return Err(format!("{} isn't a private folder of yours; remove it and run impeccable designer again.", dir.display()));
        }
        Ok(())
    }

    /// This repository's designer folder, checked private at every level Impeccable makes.
    fn session_dir(io: &Io, worktree: &Path) -> Result<PathBuf, String> {
        use sha2::{Digest, Sha256};
        let home = impeccable_account::config::impeccable_home(&io.env).ok_or("HOME is not set.")?;
        std::fs::create_dir_all(&home).map_err(|e| format!("Couldn't create {}: {e}", home.display()))?;
        let root = home.join("designer");
        private_dir(&root)?;
        let key = Sha256::digest(worktree.to_string_lossy().as_bytes());
        let dir = root.join(key.iter().take(8).map(|b| format!("{b:02x}")).collect::<String>());
        private_dir(&dir)?;
        Ok(dir)
    }

    /// Written whole or not at all, 0600, in a folder [`private_dir`] vouched for.
    fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
        let tmp = path.with_extension("tmp");
        let _ = std::fs::remove_file(&tmp);
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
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

    fn send_line(s: &mut UnixStream, v: &Value) -> std::io::Result<()> {
        let mut line = serde_json::to_string(v).unwrap_or_default();
        if line.len() > LINE_MAX {
            return Err(std::io::Error::other("too large"));
        }
        line.push('\n');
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

    /// A process as `ps` names it: its pid and start time, so a reused pid isn't taken for it.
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
        let lock = std::fs::OpenOptions::new().write(true).create(true).mode(0o600).open(dir.join("start.lock"));
        let Ok(lock) = lock else {
            io.err("Couldn't start the designer.\n");
            return 1;
        };
        use std::os::unix::io::AsRawFd;
        unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) };
        if ask(&dir, &json!({ "op": "ping" })).is_some_and(|r| r["ok"] == true) {
            io.out(&format!("Already designing for {repo}. Run impeccable designer next to take Loop's next request.\n"));
            return 0;
        }
        let (agent_pid, agent_name) = agent();
        let Some(agent_start) = started(agent_pid) else {
            io.err("Couldn't find the agent process the designer should live with.\n");
            return 1;
        };
        for f in ["ready", "error"] {
            let _ = std::fs::remove_file(dir.join(f));
        }
        let Ok(exe) = std::env::current_exe() else {
            io.err("Couldn't find the impeccable binary to start the designer.\n");
            return 1;
        };
        let log = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(dir.join("serve.log")).ok();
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
                io.out(&format!(
                    "Designing for {repo} as long as this {agent_name} session runs.{}\n\
                     Now loop: run impeccable designer next. It prints one JSON request and waits up to {NEXT_WAIT_SECS} s.\n\
                     - draw: write three versions of element (html and css) as a JSON array of {{\"html\",\"css\"}} in a file, then run impeccable designer answer <drawId> <file>. Follow steer if it has one.\n\
                     - keep: put that version into the source at element.source, then run impeccable designer applied <txId>.\n\
                     - idle: run impeccable designer next again.\n",
                    if state.trim() == "waiting" { " Loop isn't open yet; requests start when it is." } else { "" }
                ));
                return 0;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        io.err("The designer didn't start in time.\n");
        1
    }

    /// A draw's life here. A cancel leaves a tombstone, so nothing about that draw moves again.
    enum Draw {
        /// Handed to the agent (or queued for it).
        Open { tx: String, asked: Value },
        /// The agent's answer is on its way to Loop.
        Answering,
        /// Sent: the versions this designer proposed, the only ones a keep may apply.
        Proposed { asked: Value, versions: Value },
        Cancelled,
    }

    #[derive(Default)]
    struct State {
        queue: VecDeque<Value>,
        draws: HashMap<String, Draw>,
        /// Keeps handed to the agent, one per transaction.
        keeps: HashSet<String>,
        bound: bool,
        stop: bool,
    }

    impl State {
        /// Unbound: nothing waiting or open may reach the agent until Loop sends it again.
        fn forget(&mut self) {
            self.queue.clear();
            self.draws.clear();
            self.keeps.clear();
            self.bound = false;
        }
    }

    struct Shared {
        state: Mutex<State>,
        wake: Condvar,
        /// Loop's connection, apart from the state: a stalled write never holds the state's lock.
        writer: Mutex<Option<UnixStream>>,
        tree: PathBuf,
    }

    impl Shared {
        fn to_loop(&self, v: &Value) -> bool {
            let conn = self.writer.lock().unwrap().as_ref().and_then(|c| c.try_clone().ok());
            match conn {
                Some(mut c) => send_line(&mut c, v).is_ok(),
                None => false,
            }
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
        if item["t"] == "keep" { item["element"]["origin"].as_str() } else { item["origin"].as_str() }.unwrap_or("").to_string()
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
        let register = json!({
            "t": "register", "proto": 1, "sessionId": secret[..16], "sessionGen": session_gen,
            "worktree": tree.to_string_lossy(), "repoName": tree.file_name().map(|n| n.to_string_lossy().into_owned()),
            "agentName": agent_name, "pid": parent,
        });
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
                    if send_line(&mut conn, &register).is_err() {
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
                    *shared.writer.lock().unwrap() = Some(conn);
                    shared.state.lock().unwrap().bound = true;
                    if !said_ready {
                        let _ = write_private(&dir.join("ready"), "connected");
                        said_ready = true;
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
                        handle_from_loop(&shared, msg);
                    }
                    // Lost: whatever Loop asked for is void until it asks again on a new binding.
                    *shared.writer.lock().unwrap() = None;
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

    fn handle_from_loop(shared: &Shared, msg: Value) {
        let kind = msg["t"].as_str().unwrap_or("").to_string();
        let kind = kind.as_str();
        let draw = msg["drawId"].as_str().unwrap_or("").to_string();
        if draw.is_empty() {
            return;
        }
        if kind == "cancel" {
            // A newer draw, a let go or lapsed ownership superseded it: forget it, queued, open or proposed.
            let mut st = shared.state.lock().unwrap();
            st.draws.insert(draw.clone(), Draw::Cancelled);
            st.queue.retain(|q| q["drawId"].as_str() != Some(draw.as_str()));
            return;
        }
        if kind != "draw" && kind != "keep" {
            return;
        }
        let tx = msg["txId"].as_str().unwrap_or("").to_string();
        if tx.is_empty() {
            return;
        }
        let item = {
            let st = shared.state.lock().unwrap();
            if kind == "draw" {
                if st.draws.contains_key(&draw) {
                    return;
                }
                msg
            } else {
                // A keep applies a version this designer itself proposed for that draw, once per transaction.
                let variant = msg["variantId"].as_str().unwrap_or("").to_string();
                let found = match st.draws.get(&draw) {
                    Some(Draw::Proposed { asked, versions }) => {
                        versions.as_array().and_then(|vs| vs.iter().find(|v| v["variantId"] == variant.as_str())).map(|v| (asked.clone(), v.clone()))
                    }
                    _ => None,
                };
                let Some((asked, version)) = found else {
                    drop(st);
                    let _ = shared.to_loop(&json!({ "t": "refused", "txId": tx, "drawId": draw, "reason": "unknown-version" }));
                    return;
                };
                if st.keeps.contains(&tx) {
                    return;
                }
                let mut element = asked["element"].clone();
                element["origin"] = asked["origin"].clone();
                json!({ "t": "keep", "txId": tx, "drawId": draw, "variantId": variant, "element": element, "version": version })
            }
        };
        if let Err(reason) = owner::check(&origin_of(&item), &shared.tree) {
            let _ = shared.to_loop(&json!({ "t": "refused", "txId": tx, "drawId": draw, "reason": "not-your-server", "detail": reason }));
            return;
        }
        let mut st = shared.state.lock().unwrap();
        if !st.bound || st.stop || matches!(st.draws.get(&draw), Some(Draw::Cancelled)) {
            return;
        }
        if kind == "draw" {
            st.draws.insert(draw, Draw::Open { tx, asked: item.clone() });
        } else if !st.keeps.insert(tx) {
            return;
        }
        st.queue.push_back(item);
        shared.wake.notify_all();
    }

    /// The next request for the agent, checked again as it is handed over: the port's owner may have
    /// changed while it waited.
    fn next_item(shared: &Shared) -> Value {
        let until = Instant::now() + Duration::from_secs(NEXT_WAIT_SECS);
        loop {
            let item = {
                let mut st = shared.state.lock().unwrap();
                loop {
                    if st.stop {
                        return json!({ "t": "stopped" });
                    }
                    if !st.bound {
                        st.queue.clear();
                    }
                    if let Some(item) = st.queue.pop_front() {
                        break item;
                    }
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return json!({ "t": "idle", "loop": if st.bound { "connected" } else { "waiting" } });
                    }
                    st = shared.wake.wait_timeout(st, left).unwrap().0;
                }
            };
            let draw = item["drawId"].as_str().unwrap_or("").to_string();
            let tx = item["txId"].as_str().unwrap_or("").to_string();
            match owner::check(&origin_of(&item), &shared.tree) {
                Ok(()) => {
                    let st = shared.state.lock().unwrap();
                    let live = st.bound && !st.stop && !matches!(st.draws.get(&draw), Some(Draw::Cancelled) | None);
                    if live {
                        return item;
                    }
                }
                Err(reason) => {
                    {
                        let mut st = shared.state.lock().unwrap();
                        if item["t"] == "draw" {
                            st.draws.remove(&draw);
                        }
                    }
                    let _ = shared.to_loop(&json!({ "t": "refused", "txId": tx, "drawId": draw, "reason": "not-your-server", "detail": reason }));
                }
            }
        }
    }

    fn answer(shared: &Shared, req: &Value) -> Value {
        let draw = req["drawId"].as_str().unwrap_or("").to_string();
        let versions = req["versions"].clone();
        let (tx, asked) = {
            let mut st = shared.state.lock().unwrap();
            match st.draws.remove(&draw) {
                Some(Draw::Open { tx, asked }) => {
                    st.draws.insert(draw.clone(), Draw::Answering);
                    (tx, asked)
                }
                other => {
                    if let Some(d) = other {
                        st.draws.insert(draw.clone(), d);
                    }
                    return json!({ "error": format!("Draw {draw} isn't open: it was answered, or Loop moved on to a newer one. Run impeccable designer next.") });
                }
            }
        };
        let frame = json!({ "t": "answer", "txId": tx, "drawId": draw, "versions": versions });
        if serde_json::to_string(&frame).map(|s| s.len()).unwrap_or(usize::MAX) > LINE_MAX {
            shared.state.lock().unwrap().draws.insert(draw, Draw::Open { tx, asked });
            return json!({ "error": "These versions are too large to send together; make them smaller." });
        }
        let sent = shared.to_loop(&frame);
        let mut st = shared.state.lock().unwrap();
        // A cancel that arrived meanwhile wins: its tombstone stays, and no keep can apply these.
        if matches!(st.draws.get(&draw), Some(Draw::Cancelled)) {
            return json!({ "error": format!("Loop moved on from draw {draw} while it was being sent. Run impeccable designer next.") });
        }
        if sent {
            st.draws.insert(draw, Draw::Proposed { asked, versions });
            json!({ "ok": true, "said": "Sent three versions to Loop." })
        } else {
            st.draws.insert(draw, Draw::Open { tx, asked });
            json!({ "error": "Loop isn't connected; nothing was sent. Run it again once Loop is open." })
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
            "next" => next_item(shared),
            "answer" => answer(shared, &req),
            "applied" => {
                let tx = req["txId"].as_str().unwrap_or("").to_string();
                let known = shared.state.lock().unwrap().keeps.contains(&tx);
                if !known {
                    json!({ "error": format!("No keep {tx} was handed to this designer.") })
                } else if shared.to_loop(&json!({ "t": "applied", "txId": tx })) {
                    json!({ "ok": true, "said": "Told Loop it's applied." })
                } else {
                    json!({ "error": "Loop isn't connected; run it again once Loop is open." })
                }
            }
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
            io.err("No designer is running for this repository. Run impeccable designer first.\n");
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
}
