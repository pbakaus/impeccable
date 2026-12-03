//! `impeccable designer`: the person's own coding agent as Loop's designer for Live (REN-2916).
//!
//! `impeccable designer` starts `designer serve` in the background. It lives as long as the agent's
//! process, connects to Loop's `designer.sock` and registers this repository. Loop sends it draws
//! (an element to draw three versions of) and keeps (the version the person kept). The agent takes
//! them one at a time with `designer next`, replies with `designer answer <drawId> <file>`, and
//! reports `designer applied <txId>` once a kept version is in the source.
//!
//! Before a draw or a keep reaches the agent, serve checks that the process listening on the
//! origin's port runs inside this repository. Anything else is refused as `not-your-server`, so a
//! page served by someone else's process never steers this agent (captain-4's port-ownership rule).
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

/// One version's HTML or CSS, each.
const VERSION_MAX: usize = 64 * 1024;
/// One wire line.
const LINE_MAX: usize = 256 * 1024;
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

/// `answer`'s file: exactly three `{html, css}`, each part within [`VERSION_MAX`].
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
        if html.len() > VERSION_MAX || css.len() > VERSION_MAX {
            return Err(format!("Version {} is over 64 KB of html or css.", i + 1));
        }
        out.push(json!({ "variantId": (i + 1).to_string(), "html": html, "css": css }));
    }
    Ok(Value::Array(out))
}

/// Who serves an origin: captain-4's rule that a draw is only for pages this repository serves.
pub mod owner {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// Ok when the origin is on this machine and every process listening on its port runs inside
    /// `worktree` (its working directory is the worktree or below). The reason otherwise, which
    /// starts `not-your-server`.
    pub fn check(origin: &str, worktree: &Path) -> Result<(), String> {
        let url = url::Url::parse(origin).map_err(|_| format!("not-your-server: {origin} isn't an address"))?;
        let host = url.host_str().unwrap_or("").trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
        let local = host == "localhost" || host.ends_with(".localhost") || host == "::1" || host.starts_with("127.");
        if !local {
            return Err(format!("not-your-server: {host} isn't this machine"));
        }
        let port = url.port_or_known_default().ok_or_else(|| format!("not-your-server: {origin} names no port"))?;
        let pids = listeners(port);
        if pids.is_empty() {
            return Err(format!("not-your-server: nothing of yours is listening on port {port}"));
        }
        for pid in pids {
            let Some(cwd) = cwd_of(pid) else {
                return Err(format!("not-your-server: port {port} is served by a process this user can't read (pid {pid})"));
            };
            let cwd = std::fs::canonicalize(&cwd).unwrap_or(cwd);
            if !cwd.starts_with(worktree) {
                return Err(format!("not-your-server: port {port} is served from {}, outside {}", cwd.display(), worktree.display()));
            }
        }
        Ok(())
    }

    /// Pids listening on a TCP port, any address. `lsof` sees only this user's processes, which
    /// is the point: someone else's server never counts as ours.
    fn listeners(port: u16) -> Vec<u32> {
        let out = Command::new("lsof").args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN", "-t"]).output();
        let mut pids: Vec<u32> = out
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| l.trim().parse().ok()).collect())
            .unwrap_or_default();
        pids.sort_unstable();
        pids.dedup();
        pids
    }

    fn cwd_of(pid: u32) -> Option<PathBuf> {
        if let Ok(p) = std::fs::read_link(format!("/proc/{pid}/cwd")) {
            return Some(p);
        }
        let out = Command::new("lsof").args(["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"]).output().ok()?;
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

/// This repository's designer folder: the serve socket, its token and its pid.
fn session_dir(io: &Io, worktree: &Path) -> Option<PathBuf> {
    use sha2::{Digest, Sha256};
    let home = impeccable_account::config::impeccable_home(&io.env)?;
    let key = Sha256::digest(worktree.to_string_lossy().as_bytes());
    let hex: String = key.iter().take(8).map(|b| format!("{b:02x}")).collect();
    Some(home.join("designer").join(hex))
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
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    fn alive(pid: u32) -> bool {
        pid > 0 && unsafe { libc::kill(pid as libc::pid_t, 0) } == 0
    }

    /// The peer runs as this user: Loop and the designer are one person's processes.
    fn same_user(s: &UnixStream) -> bool {
        use std::os::unix::io::AsRawFd;
        let (mut uid, mut gid) = (0 as libc::uid_t, 0 as libc::gid_t);
        let ok = unsafe { libc::getpeereid(s.as_raw_fd(), &mut uid, &mut gid) } == 0;
        ok && uid == unsafe { libc::getuid() }
    }

    fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
        let tmp = path.with_extension("tmp");
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(text.as_bytes())?;
        std::fs::rename(tmp, path)
    }
    use std::os::unix::fs::OpenOptionsExt;

    fn token() -> String {
        let mut b = [0u8; 24];
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            let _ = f.read_exact(&mut b);
        }
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    fn send_line(s: &mut UnixStream, v: &Value) -> std::io::Result<()> {
        let mut line = serde_json::to_string(v).unwrap_or_default();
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

    pub fn start(io: &mut Io) -> i32 {
        let tree = match worktree(io) {
            Ok(t) => t,
            Err(e) => {
                io.err(&format!("{e}\n"));
                return 1;
            }
        };
        let Some(dir) = session_dir(io, &tree) else {
            io.err("HOME is not set.\n");
            return 1;
        };
        let repo = tree.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(pid) = std::fs::read_to_string(dir.join("serve.pid")).ok().and_then(|s| s.trim().parse::<u32>().ok()) {
            if alive(pid) {
                io.out(&format!("Already designing for {repo}. Run impeccable designer next to take Loop's next request.\n"));
                return 0;
            }
        }
        let (agent_pid, agent_name) = agent();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        let _ = std::fs::remove_file(dir.join("ready"));
        let _ = std::fs::remove_file(dir.join("error"));
        let Ok(exe) = std::env::current_exe() else {
            io.err("Couldn't find the impeccable binary to start the designer.\n");
            return 1;
        };
        let log = std::fs::File::create(dir.join("serve.log")).ok();
        let mut cmd = std::process::Command::new(exe);
        cmd.args(["designer", "serve", "--parent", &agent_pid.to_string(), "--agent", &agent_name])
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
            if dir.join("ready").exists() {
                let loop_state = std::fs::read_to_string(dir.join("ready")).unwrap_or_default();
                io.out(&format!(
                    "Designing for {repo} as long as this {agent_name} session runs.{}\n\
                     Now loop: run impeccable designer next. It prints one JSON request and waits up to {NEXT_WAIT_SECS} s.\n\
                     - draw: write three versions of element (html and css) as a JSON array of {{\"html\",\"css\"}} in a file, then run impeccable designer answer <drawId> <file>. Follow steer if it has one.\n\
                     - keep: put that version into the source at element.source, then run impeccable designer applied <txId>.\n\
                     - idle: run impeccable designer next again.\n",
                    if loop_state.trim() == "waiting" { " Loop isn't open yet; requests start when it is." } else { "" }
                ));
                return 0;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        io.err("The designer didn't start in time.\n");
        1
    }

    #[derive(Default)]
    struct State {
        queue: VecDeque<Value>,
        /// Draws handed to the agent and not yet answered: drawId -> (txId, the draw).
        draws: HashMap<String, (String, Value)>,
        /// What the agent proposed per draw: the designer's own record of its versions.
        proposed: HashMap<String, Value>,
        /// Keeps handed to the agent: txId, deduplicated per session generation.
        keeps: HashSet<String>,
        loop_conn: Option<UnixStream>,
        stop: bool,
    }

    struct Shared {
        state: Mutex<State>,
        wake: Condvar,
    }

    impl Shared {
        fn to_loop(&self, v: &Value) -> bool {
            let mut st = self.state.lock().unwrap();
            match st.loop_conn.as_mut() {
                Some(c) => send_line(c, v).is_ok(),
                None => false,
            }
        }
    }

    fn arg(args: &[String], name: &str) -> Option<String> {
        args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
    }

    pub fn serve(args: &[String], io: &mut Io) -> i32 {
        let tree = match worktree(io) {
            Ok(t) => t,
            Err(e) => {
                io.err(&format!("{e}\n"));
                return 1;
            }
        };
        let Some(dir) = session_dir(io, &tree) else { return 1 };
        let parent: u32 = arg(args, "--parent").and_then(|p| p.parse().ok()).unwrap_or(0);
        let agent_name = arg(args, "--agent").unwrap_or_else(|| "agent".into());
        let fail = |why: &str| {
            let _ = write_private(&dir.join("error"), &format!("{why}\n"));
            1
        };
        let sock = dir.join("serve.sock");
        let _ = std::fs::remove_file(&sock);
        let listener = match UnixListener::bind(&sock) {
            Ok(l) => l,
            Err(e) => return fail(&format!("Couldn't open the designer's socket: {e}")),
        };
        let _ = std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o600));
        let secret = token();
        if write_private(&dir.join("token"), &secret).is_err() || write_private(&dir.join("serve.pid"), &std::process::id().to_string()).is_err() {
            return fail("Couldn't write the designer's token.");
        }
        let session_gen = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let session_id = secret[..16].to_string();
        let register = json!({
            "t": "register", "proto": 1, "sessionId": session_id, "sessionGen": session_gen,
            "worktree": tree.to_string_lossy(), "repoName": tree.file_name().map(|n| n.to_string_lossy().into_owned()),
            "agentName": agent_name, "pid": parent,
        });
        let shared = Arc::new(Shared { state: Mutex::new(State::default()), wake: Condvar::new() });
        let loop_path = loop_socket(io);

        // Loop: connect, register, and read requests; reconnect while Loop is closed or restarts.
        {
            let shared = shared.clone();
            let tree = tree.clone();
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
                            shared.state.lock().unwrap().stop = true;
                            shared.wake.notify_all();
                            return;
                        }
                        _ => {
                            std::thread::sleep(Duration::from_secs(2));
                            continue;
                        }
                    }
                    shared.state.lock().unwrap().loop_conn = Some(conn);
                    if !said_ready {
                        let _ = write_private(&dir.join("ready"), "connected");
                        said_ready = true;
                    }
                    while let Some(msg) = read_line(&mut reader) {
                        // Connection-level refusal (superseded, account-changed, stopped, bad-frame): unbound, so stop.
                        if msg["t"] == "refused" && msg.get("txId").is_none() {
                            let why = msg["reason"].as_str().unwrap_or("stopped").to_string();
                            let _ = write_private(&dir.join("error"), &format!("Loop let this designer go: {why}\n"));
                            shared.state.lock().unwrap().stop = true;
                            shared.wake.notify_all();
                            return;
                        }
                        handle_from_loop(&shared, &tree, msg);
                    }
                    shared.state.lock().unwrap().loop_conn = None;
                    std::thread::sleep(Duration::from_secs(1));
                }
            });
        }

        // The agent's lifetime is ours.
        {
            let shared = shared.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(1));
                if parent != 0 && !alive(parent) {
                    shared.state.lock().unwrap().stop = true;
                    shared.wake.notify_all();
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
        for f in ["serve.sock", "token", "serve.pid", "ready"] {
            let _ = std::fs::remove_file(dir.join(f));
        }
        0
    }

    fn handle_from_loop(shared: &Shared, tree: &Path, msg: Value) {
        let kind = msg["t"].as_str().unwrap_or("");
        if kind == "cancel" {
            // A newer draw, a let go or lapsed ownership superseded it: forget it, queued or open.
            let draw = msg["drawId"].as_str().unwrap_or("");
            let mut st = shared.state.lock().unwrap();
            st.draws.remove(draw);
            st.queue.retain(|q| q["drawId"].as_str() != Some(draw));
            return;
        }
        if kind != "draw" && kind != "keep" {
            return;
        }
        let tx = msg["txId"].as_str().unwrap_or("").to_string();
        let draw = msg["drawId"].as_str().unwrap_or("").to_string();
        if tx.is_empty() || draw.is_empty() {
            return;
        }
        let origin = if kind == "draw" {
            msg["origin"].as_str().unwrap_or("").to_string()
        } else {
            shared.state.lock().unwrap().proposed.get(&draw).and_then(|p| p["origin"].as_str()).unwrap_or("").to_string()
        };
        if let Err(reason) = owner::check(&origin, tree) {
            let _ = shared.to_loop(&json!({ "t": "refused", "txId": tx, "drawId": draw, "reason": "not-your-server", "detail": reason }));
            return;
        }
        let mut st = shared.state.lock().unwrap();
        let item = if kind == "draw" {
            st.draws.insert(draw.clone(), (tx, msg.clone()));
            msg
        } else {
            // A keep applies a version this designer wrote itself, once per transaction.
            let variant = msg["variantId"].as_str().unwrap_or("").to_string();
            let Some(version) = st.proposed.get(&draw).and_then(|p| p["versions"].as_array()).and_then(|vs| vs.iter().find(|v| v["variantId"] == variant.as_str())).cloned() else {
                drop(st);
                let _ = shared.to_loop(&json!({ "t": "refused", "txId": tx, "drawId": draw, "reason": "unknown-version" }));
                return;
            };
            if !st.keeps.insert(tx.clone()) {
                return;
            }
            let element = st.proposed.get(&draw).map(|p| p["element"].clone()).unwrap_or(Value::Null);
            json!({ "t": "keep", "txId": tx, "drawId": draw, "variantId": variant, "element": element, "version": version })
        };
        st.queue.push_back(item);
        shared.wake.notify_all();
    }

    fn handle_agent(shared: &Shared, secret: &str, mut conn: UnixStream) {
        let mut reader = BufReader::new(conn.try_clone().expect("socket clone"));
        let Some(req) = read_line(&mut reader) else { return };
        if req["token"].as_str() != Some(secret) {
            let _ = send_line(&mut conn, &json!({ "error": "This designer belongs to another session." }));
            return;
        }
        let reply = match req["op"].as_str().unwrap_or("") {
            "next" => {
                let until = Instant::now() + Duration::from_secs(NEXT_WAIT_SECS);
                let mut st = shared.state.lock().unwrap();
                loop {
                    if let Some(item) = st.queue.pop_front() {
                        break item;
                    }
                    if st.stop {
                        break json!({ "t": "stopped" });
                    }
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break json!({ "t": "idle", "loop": if st.loop_conn.is_some() { "connected" } else { "waiting" } });
                    }
                    st = shared.wake.wait_timeout(st, left).unwrap().0;
                }
            }
            "answer" => {
                let draw = req["drawId"].as_str().unwrap_or("").to_string();
                let tx = shared.state.lock().unwrap().draws.remove(&draw);
                match tx {
                    None => json!({ "error": format!("Draw {draw} isn't open: it was answered, or Loop moved on to a newer one. Run impeccable designer next.") }),
                    Some((tx, asked)) => {
                        let sent = shared.to_loop(&json!({ "t": "answer", "txId": tx, "drawId": draw, "versions": req["versions"] }));
                        if sent {
                            shared.state.lock().unwrap().proposed.insert(draw.clone(), json!({ "versions": req["versions"], "origin": asked["origin"], "element": asked["element"] }));
                            json!({ "ok": true, "said": "Sent three versions to Loop." })
                        } else {
                            shared.state.lock().unwrap().draws.insert(draw, (tx, asked));
                            json!({ "error": "Loop isn't connected; nothing was sent. Run it again once Loop is open." })
                        }
                    }
                }
            }
            "applied" => {
                let tx = req["txId"].as_str().unwrap_or("").to_string();
                if !shared.state.lock().unwrap().keeps.contains(&tx) {
                    json!({ "error": format!("No keep {tx} was handed to this designer.") })
                } else if shared.to_loop(&json!({ "t": "applied", "txId": tx })) {
                    json!({ "ok": true, "said": "Told Loop it's applied." })
                } else {
                    json!({ "error": "Loop isn't connected; run it again once Loop is open." })
                }
            }
            "stop" => {
                shared.state.lock().unwrap().stop = true;
                shared.wake.notify_all();
                json!({ "ok": true, "said": "Stopped designing for this repository." })
            }
            _ => json!({ "error": "Unknown request." }),
        };
        let _ = send_line(&mut conn, &reply);
    }

    /// `next`, `answer`, `applied` and `stop`: one request to this repository's serve.
    pub fn client(io: &mut Io, mut req: Value) -> i32 {
        let tree = match worktree(io) {
            Ok(t) => t,
            Err(e) => {
                io.err(&format!("{e}\n"));
                return 1;
            }
        };
        let Some(dir) = session_dir(io, &tree) else { return 1 };
        let secret = std::fs::read_to_string(dir.join("token")).unwrap_or_default();
        let conn = UnixStream::connect(dir.join("serve.sock")).ok().filter(|_| !secret.is_empty());
        let Some(mut conn) = conn else {
            io.err("No designer is running for this repository. Run impeccable designer first.\n");
            return 1;
        };
        req["token"] = Value::String(secret.trim().to_string());
        if send_line(&mut conn, &req).is_err() {
            io.err("The designer stopped. Run impeccable designer again.\n");
            return 1;
        }
        let mut reader = BufReader::new(conn);
        let Some(reply) = read_line(&mut reader) else {
            io.err("The designer stopped. Run impeccable designer again.\n");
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
