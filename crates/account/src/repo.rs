//! Which repository a folder is, as the account service keys it: the normalized `origin` remote's hash, or a
//! random local id for a repository without one, plus its name. Every upload that names a repository (DESIGN.md,
//! critiques, prototypes) and every read that keys by one (Taste, switches, presence) uses this.

use crate::config::impeccable_home;
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const MAX_LABEL: usize = 100;
/// Each git question (top level, remote, branch).
const GIT_DEADLINE: Duration = Duration::from_secs(2);

/// [`GIT_DEADLINE`], unless a test raises it (see [`test_git_deadline`]).
fn git_deadline() -> Duration {
    test_git_deadline().unwrap_or(GIT_DEADLINE)
}

/// `IMPECCABLE_TEST_GIT_DEADLINE_MS`, set only by tests: a loaded CI runner has
/// taken over 2 s to answer a git question (REN-2117). It lifts git's deadline
/// and the DESIGN.md and critique upload budgets that contain those questions
/// (REN-2190).
pub(crate) fn test_git_deadline() -> Option<Duration> {
    std::env::var("IMPECCABLE_TEST_GIT_DEADLINE_MS")
        .ok()
        .and_then(|ms| ms.parse().ok())
        .map(Duration::from_millis)
}

/// A critique's repo questions share its two-second upload budget, so each gets
/// 150 ms, unless a test raises it: a loaded runner misses that and the
/// critique uploads without its repo key.
fn critique_git_deadline() -> Duration {
    test_git_deadline().unwrap_or(Duration::from_millis(150))
}

/// The top level of the git work tree `dir` is in, or `None` outside one
/// (or when git can't answer in time).
pub fn repo_top(dir: &str) -> Option<String> {
    git(dir, &["rev-parse", "--show-toplevel"])
}

/// [`repo_top`], telling a git that didn't answer in time (`Err`) from a folder
/// outside any repository (`Ok(None)`).
pub fn repo_top_in_time(dir: &str) -> Result<Option<String>, ()> {
    git_run(dir, &["rev-parse", "--show-toplevel"], git_deadline())
}

/// The repo an upload belongs to, as the service sees it.
pub(crate) struct Repo {
    pub key: String,
    pub label: Option<String>,
    pub was: Option<Was>,
}

impl Repo {
    /// `None` unless `root` is the top of a git work tree.
    pub(crate) fn of(root: &str, env: &std::collections::HashMap<String, String>) -> Option<Repo> {
        let top = git(root, &["rev-parse", "--show-toplevel"])?;
        let same = |a: &str, b: &str| match (Path::new(a).canonicalize(), Path::new(b).canonicalize()) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        };
        if !same(&top, root) {
            return None;
        }
        let configured = git(root, &["config", "--get", "remote.origin.url"]);
        let remote = configured.as_deref().and_then(resolve_remote);
        let key = match &remote {
            Some(remote) => hex(&Sha256::digest(remote.as_bytes())),
            None => hex(&Sha256::digest(local_repo_id(&top, env)?.as_bytes())),
        };
        let label = repo_name(&top, configured.is_some(), remote.as_deref());
        let was = remote.is_some().then(|| Was::of(&top, env)).flatten();
        Some(Repo { key, label, was })
    }
}

/// One short git question, given at most [`git_deadline`] and never
/// fsmonitor, which can hang. `None` on any failure.
pub(crate) fn git(dir: &str, args: &[&str]) -> Option<String> {
    git_with_timeout(dir, args, git_deadline())
}

/// The repository at `root` as the service keys it (SHA-256 of its normalized origin, as every upload sends) and
/// its label: what an agent's presence record names its repository by (REN-2124).
pub fn repo_key(root: &str, env: &std::collections::HashMap<String, String>) -> Option<(String, Option<String>)> {
    critique_repo(root, env)
}

/// [`repo_key`]'s key and the branch checked out (`None` when detached), from the same deadline-bounded git reads.
pub fn repo_key_and_branch(root: &str, env: &std::collections::HashMap<String, String>) -> Option<(String, Option<String>)> {
    critique_repo_at(root, env).map(|r| (r.key, r.branch))
}

/// Critiques use the same repo identity, including for native projects and subdirectories.
pub(crate) fn critique_repo(
    root: &str,
    env: &std::collections::HashMap<String, String>,
) -> Option<(String, Option<String>)> {
    critique_repo_at(root, env).map(|r| (r.key, r.label))
}

/// Where a critique ran, as its upload names it.
pub(crate) struct CritiqueRepo {
    pub key: String,
    pub label: Option<String>,
    /// `HEAD`'s commit, once the repository has one.
    pub head_sha: Option<String>,
    /// The checked-out branch's short name; `None` when HEAD is detached.
    pub branch: Option<String>,
    pub was: Option<Was>,
}

/// [`critique_repo`] plus `HEAD`'s commit, the branch and the key the repository had before its remote.
pub(crate) fn critique_repo_at(
    root: &str,
    env: &std::collections::HashMap<String, String>,
) -> Option<CritiqueRepo> {
    let short = env
        .get("IMPECCABLE_TEST_GIT_DEADLINE_MS")
        .and_then(|ms| ms.parse().ok())
        .map(Duration::from_millis)
        .unwrap_or_else(critique_git_deadline);
    // One question answers the top, HEAD's commit and the branch. It fails
    // only before the first commit, which then asks for the top alone; a git
    // that ran out of time ends the lookup, as it always has.
    let (top, head_sha, branch) = match git_run(root, &["rev-parse", "--show-toplevel", "HEAD", "--abbrev-ref", "HEAD"], short).ok()? {
        Some(out) => {
            let mut lines = out.lines().map(str::trim);
            let top = lines.next().filter(|t| !t.is_empty())?.to_string();
            let sha = lines.next().filter(|s| matches!(s.len(), 40 | 64) && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
            let branch = lines.next().filter(|b| *b != "HEAD" && !b.is_empty() && b.chars().count() <= 255 && !b.chars().any(char::is_control));
            (top, sha.map(str::to_owned), branch.map(str::to_owned))
        }
        None => (git_with_timeout(root, &["rev-parse", "--show-toplevel"], short)?, None, None),
    };
    // The remote is resolved once (an SSH host can take `ssh -G`'s half second) for the key and `was` alike.
    let configured = git_run(root, &["config", "--get", "remote.origin.url"], short).ok()?;
    let resolved = configured.as_deref().and_then(resolve_remote);
    let pushed = resolved.is_some();
    let (key, label) = identity_of(&top, configured.is_some(), resolved, env)?;
    let was = pushed.then(|| Was::of(&top, env)).flatten();
    Some(CritiqueRepo { key, label, head_sha, branch, was })
}

/// GitHub owner/name using the same bounded origin read and resolver as uploads.
pub fn github_repository(root: &str) -> Option<String> {
    Origin::read(root).github_repository()
}

/// The `origin` remote, read once (one bounded git question) and resolved once, for a caller that
/// needs both the Taste repository name and the repository key, as `context`'s boot does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin(Result<Option<Remote>, ()>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Remote {
    /// [`resolve_remote`]'s reading; `None` for a remote that can't be read as a host's URL (a local path).
    resolved: Option<String>,
}

impl Origin {
    /// The same read [`github_repository`] has always made. A read that ran out of time is kept apart
    /// from "no remote", since only the second may fall back to a local id.
    pub fn read(root: &str) -> Origin {
        let raw = git_run(root, &["config", "--get", "remote.origin.url"], critique_git_deadline());
        Origin(raw.map(|r| r.map(|raw| Remote { resolved: resolve_remote(&raw) })))
    }

    /// An origin as read elsewhere: `Ok(None)` for no remote, `Err(())` for a read that didn't answer.
    pub fn from_raw(raw: Result<Option<&str>, ()>) -> Origin {
        Origin(raw.map(|r| r.map(|raw| Remote { resolved: resolve_remote(raw) })))
    }

    /// GitHub owner/name, for Taste.
    pub fn github_repository(&self) -> Option<String> {
        let remote = self.0.as_ref().ok()?.as_ref()?.resolved.as_deref()?;
        let name = remote.strip_prefix("https://github.com/")?;
        crate::taste::valid_repository(name).then(|| name.to_string())
    }

    /// [`repo_key`]'s key for the repository at `cwd`, from this read and files alone: no git process
    /// and no write. A remote gives its key. Without one, the repository top is found by its `.git`
    /// boundary and its local id read if one was ever kept (never created here). `Some(None)` outside
    /// any repository (the person's own key). `None` when the key can't be known that way: a read that
    /// didn't answer, or a repository without a remote or a kept id.
    pub fn boot_repo_key(&self, cwd: &str, env: &std::collections::HashMap<String, String>) -> Option<Option<String>> {
        let remote = self.0.as_ref().ok()?;
        if let Some(resolved) = remote.as_ref().and_then(|r| r.resolved.as_deref()) {
            return Some(Some(hex(&Sha256::digest(resolved.as_bytes()))));
        }
        let Some(top) = git_top(cwd, env) else {
            // A remote that isn't a host's URL outside any repository is not a repository either.
            return Some(None);
        };
        let id = read_id(&local_id_file(&top, env)?)?;
        Some(Some(hex(&Sha256::digest(id.as_bytes()))))
    }
}

/// The nearest folder at or above `cwd` holding a `.git`, from file checks alone. Unlike the
/// context crate's boundary walk, the home folder's own `.git` counts (a repository rooted at
/// HOME is a repository); the walk stops after it.
fn git_top(cwd: &str, env: &std::collections::HashMap<String, String>) -> Option<String> {
    let home = impeccable_context::jsp::resolve(&impeccable_context::util::homedir(env), &[]);
    let mut dir = impeccable_context::jsp::resolve(cwd, &[]);
    loop {
        if impeccable_context::context::has_git_boundary(&dir) {
            return Some(dir);
        }
        let parent = impeccable_context::jsp::dirname(&dir);
        if dir == home || parent == dir {
            return None;
        }
        dir = parent;
    }
}

/// The repo's name as the service shows it: from its remote; with none, its folder's
/// name, so two local repositories aren't both "Local repository" (Paul, REN-2028, 15 Nov 2026).
/// Only a repository with no remote at all: one whose remote can't be read as a
/// host's URL (a local path) sends no name rather than its folder's.
fn repo_name(top: &str, configured: bool, remote: Option<&str>) -> Option<String> {
    match (remote, configured) {
        (Some(remote), _) => repo_label(remote),
        (None, true) => None,
        (None, false) => Path::new(top).file_name().and_then(|n| n.to_str()).and_then(label),
    }
}

/// The key and the name, from a remote already resolved.
fn identity_of(
    top: &str,
    configured: bool,
    remote: Option<String>,
    env: &std::collections::HashMap<String, String>,
) -> Option<(String, Option<String>)> {
    let label = repo_name(top, configured, remote.as_deref());
    let identity = remote.or_else(|| local_repo_id(top, env))?;
    Some((hex(&Sha256::digest(identity.as_bytes())), label))
}

/// A repository's name on an upload body, only when known. Never the folder
/// it sits in (REN-2530).
pub(crate) fn name_body(body: &mut Value, label: Option<&str>) {
    if let Some(label) = label {
        body["label"] = label.into();
    }
}

fn git_with_timeout(dir: &str, args: &[&str], timeout: Duration) -> Option<String> {
    git_run(dir, args, timeout).ok().flatten()
}

#[cfg(test)]
thread_local! {
    /// Git processes this thread started, so a test can pin a path that must start none.
    pub(crate) static GIT_RUNS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `Err` when git didn't answer in time (or couldn't start), `Ok(None)` when it
/// answered with a failure or nothing.
fn git_run(dir: &str, args: &[&str], timeout: Duration) -> Result<Option<String>, ()> {
    #[cfg(test)]
    GIT_RUNS.with(|n| n.set(n.get() + 1));
    let mut git = Command::new("git");
    git.args(["-c", "core.fsmonitor=false", "-C", dir]).args(args);
    output_within(git, timeout, false)
}

/// A command's trimmed stdout, given at most `timeout`: `Err` when it didn't
/// answer in time (or couldn't start), `Ok(None)` on a failure or no output.
/// With `drain`, stdout is read while it runs, for output that can pass the
/// pipe's buffer (`ssh -G` on a large config); git's answers here never do.
fn output_within(mut command: Command, timeout: Duration, drain: bool) -> Result<Option<String>, ()> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ())?;
    let read = |mut stdout: std::process::ChildStdout| {
        let mut out = String::new();
        std::io::Read::read_to_string(&mut stdout, &mut out).ok().map(|_| out)
    };
    let reader = match drain {
        true => child.stdout.take().map(|o| std::thread::spawn(move || read(o))),
        false => None,
    };
    let until = std::time::Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if std::time::Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(5))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(());
            }
        }
    };
    let out = match reader {
        Some(reader) => reader.join().ok().flatten(),
        None => child.stdout.take().and_then(read),
    };
    let Some(out) = out else { return Ok(None) };
    let s = out.trim().to_string();
    Ok((status.success() && !s.is_empty()).then_some(s))
}

/// A repo with no `origin` gets a random id, kept under `IMPECCABLE_HOME`
/// by the repo's path, never in the work tree (whose files the repo
/// controls). A moved repo starts a new trend.
fn local_repo_id(top: &str, env: &std::collections::HashMap<String, String>) -> Option<String> {
    let file = local_id_file(top, env)?;
    if let Some(id) = read_id(&file) {
        return Some(id);
    }
    let mut bytes = [0u8; 16];
    SystemRandom::new().fill(&mut bytes).ok()?;
    std::fs::create_dir_all(file.parent()?).ok()?;
    publish_id(&file, &hex(&bytes))
}

/// Where [`local_repo_id`] keeps the id of the repository at `top`.
fn local_id_file(top: &str, env: &std::collections::HashMap<String, String>) -> Option<std::path::PathBuf> {
    let canonical = Path::new(top).canonicalize().ok()?;
    let name = hex(&Sha256::digest(canonical.to_string_lossy().as_bytes()));
    // `health/repos` is where these ids have always lived: moving them would give every repository without a
    // remote a new key, and with it new critiques, Taste and switches.
    Some(impeccable_home(env)?.join("health").join("repos").join(name))
}

/// The key a repository had before it gained an `origin` (REN-2047): the
/// key its saved local id gave it. Uploads send it as `was` beside the new
/// key, so the service can move the person's own stream to it. The first
/// answered upload settles it either way, and the saved id is then removed.
#[derive(Clone)]
pub(crate) struct Was {
    key: String,
    file: std::path::PathBuf,
}

impl Was {
    /// Only reads: a pushed repository never gets a local id of its own.
    fn of(top: &str, env: &std::collections::HashMap<String, String>) -> Option<Was> {
        let file = local_id_file(top, env)?;
        let id = read_id(&file)?;
        Some(Was { key: hex(&Sha256::digest(id.as_bytes())), file })
    }

    pub(crate) fn put(was: Option<&Was>, body: &mut Value) {
        if let Some(was) = was {
            body["was"] = was.key.clone().into();
        }
    }

    /// The service answered an upload that carried it.
    pub(crate) fn settled(was: Option<&Was>) {
        if let Some(was) = was {
            let _ = std::fs::remove_file(&was.file);
        }
    }
}

fn read_id(file: &Path) -> Option<String> {
    let id = std::fs::read_to_string(file).ok()?;
    let id = id.trim();
    (id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())).then(|| id.to_string())
}

/// Save `id` as the repo's id unless another scan saved one first, and
/// return whichever won: two first scans racing must not split one repo
/// into two trends. A hard link never replaces an existing file.
fn publish_id(file: &Path, id: &str) -> Option<String> {
    let staged = file.with_extension(format!("{id}.new"));
    crate::store::write_private(&staged, format!("{id}\n").as_bytes()).ok()?;
    let linked = std::fs::hard_link(&staged, file);
    let _ = std::fs::remove_file(&staged);
    match linked {
        Ok(()) => Some(id.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => read_id(file),
        Err(_) => None,
    }
}

/// The `origin` remote as [`normalize_remote`] spells it, after reading an SSH
/// host alias as the host it stands for, so a clone of `git@work:org/repo`
/// (`Host work` with `HostName github.com` in the SSH config) is keyed as its
/// repository (REN-2058).
pub fn resolve_remote(raw: &str) -> Option<String> {
    normalize_remote(&unalias(raw, ssh_hostname))
}

/// `raw` with its SSH host replaced by what `hostname` says it stands for.
/// Any other remote, or a host `hostname` can't resolve, is unchanged.
fn unalias(raw: &str, hostname: impl Fn(&str, &str) -> Option<String>) -> String {
    let raw = raw.trim();
    if !raw.contains("://") {
        // scp-like: [user@]host:path
        let Some((login, path)) = raw.split_once(':') else { return raw.to_string() };
        let (user, host) = login.rsplit_once('@').map_or(("", login), |(u, h)| (u, h));
        return match hostname(user, host) {
            Some(real) if !login.contains('/') && real != host => {
                let at = if user.is_empty() { "" } else { "@" };
                format!("{user}{at}{real}:{path}")
            }
            _ => raw.to_string(),
        };
    }
    let Ok(mut url) = url::Url::parse(raw) else { return raw.to_string() };
    if !matches!(url.scheme(), "ssh" | "git+ssh") {
        return raw.to_string();
    }
    let user = url.username().to_string();
    match url.host_str().and_then(|h| hostname(&user, h)) {
        Some(real) if url.set_host(Some(&real)).is_ok() => url.to_string(),
        _ => raw.to_string(),
    }
}

/// The host `ssh` connects to for `alias` as `user` (the remote's login, which a
/// `Match user` block can depend on), from the SSH config (`ssh -G`, which reads
/// it and connects nowhere). `None` for anything that isn't a plain name or when
/// ssh can't say within half a second.
fn ssh_hostname(user: &str, alias: &str) -> Option<String> {
    let plain = |v: &str| {
        !v.starts_with('-') && v.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    if alias.is_empty() || !plain(alias) || !plain(user) {
        return None;
    }
    let mut ssh = Command::new("ssh");
    ssh.arg("-G");
    if !user.is_empty() {
        ssh.args(["-l", user]);
    }
    ssh.arg(alias);
    let out = output_within(ssh, Duration::from_millis(500), true).ok()??;
    let real = out.lines().find_map(|l| l.strip_prefix("hostname "))?.trim().to_lowercase();
    (!real.is_empty()).then_some(real)
}

/// The `origin` remote in one spelling, so every clone of a repo hashes the
/// same: credentials dropped, `git@host:path` and `ssh://` read as
/// `https://host/path`, scheme and host lower-cased, a trailing `/` and
/// `.git` removed. GitHub reads owner and name in any case, so a github.com
/// path is lower-cased too: `Org/Repo` and `org/repo` are one repository, as
/// the service matches it (REN-2058).
pub fn normalize_remote(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let (host, path) = if !raw.contains("://") {
        // scp-like: [user@]host:path
        let (host, path) = raw.split_once(':')?;
        if host.contains('/') {
            return None; // a local path
        }
        let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
        (host.to_lowercase(), path.trim_start_matches('/').to_string())
    } else {
        let url = url::Url::parse(raw).ok()?;
        let host = url.host_str()?.to_lowercase();
        let host = match (url.scheme(), url.port()) {
            ("https" | "http", Some(port)) => format!("{host}:{port}"),
            _ => host,
        };
        (host, url.path().trim_start_matches('/').to_string())
    };
    let mut path = path.trim_end_matches('/');
    path = path.strip_suffix(".git").unwrap_or(path);
    let path = path.trim_end_matches('/');
    if host.is_empty() || path.is_empty() {
        return None;
    }
    if host == "github.com" {
        return Some(format!("https://{host}/{}", path.to_lowercase()));
    }
    Some(format!("https://{host}/{path}"))
}

/// SHA-256 over length-prefixed parts, so no two lists hash alike.
pub(crate) fn hash(parts: &[&str]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts {
        h.update((p.len() as u64).to_be_bytes());
        h.update(p.as_bytes());
    }
    h.finalize().into()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A random version 4 UUID.
pub(crate) fn uuid() -> String {
    let mut b = [0u8; 16];
    SystemRandom::new()
        .fill(&mut b)
        .expect("the OS random source");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex(&b);
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// The repo's name, the last path segment of its normalized remote, as its
/// label. No remote, no label.
fn repo_label(remote: &str) -> Option<String> {
    let path = remote.split_once("://").map_or(remote, |(_, rest)| rest);
    let (_, path) = path.split_once('/')?;
    label(path.rsplit('/').find(|s| !s.is_empty())?)
}

/// A name as a label, unless it looks like an address or carries invisible
/// characters (the service's rule).
fn label(name: &str) -> Option<String> {
    let l = name.trim();
    let format = |c: char| {
        matches!(c, '\u{AD}' | '\u{600}'..='\u{605}' | '\u{61C}' | '\u{6DD}' | '\u{70F}' | '\u{180E}'
            | '\u{890}'..='\u{891}' | '\u{8E2}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}'
            | '\u{110BD}' | '\u{110CD}' | '\u{13430}'..='\u{1343F}' | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}' | '\u{E0001}' | '\u{E0020}'..='\u{E007F}')
    };
    let ok = !l.is_empty()
        && l.chars().count() <= MAX_LABEL
        && !name
            .chars()
            .any(|c| matches!(c, '@' | ':' | '/' | '\\') || c.is_control() || format(c));
    ok.then(|| l.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spelling_of_a_remote_is_one_repo() {
        // Catches: one repo splitting into several trends because clones spell the remote differently, or credentials reaching the hash.
        for raw in [
            "git@github.com:a/b.git",
            "ssh://git@GitHub.com/a/b/",
            "https://user:tok@github.com/a/b",
            "HTTPS://github.com/a/b.git/",
            "ssh://git@github.com:22/a/b.git",
        ] {
            assert_eq!(
                normalize_remote(raw).as_deref(),
                Some("https://github.com/a/b"),
                "{raw}"
            );
        }
        // A self-hosted server's SSH port is how this clone connects, not
        // which repo it is: its HTTPS clone (no port) is the same repo.
        assert_eq!(
            normalize_remote("ssh://git@git.example.com:2222/a/b.git"),
            normalize_remote("https://git.example.com/a/b")
        );
        assert_eq!(
            normalize_remote("https://git.example.com:8443/a/b").as_deref(),
            Some("https://git.example.com:8443/a/b")
        );
        // Catches (REN-2058): a mixed-case GitHub clone missing its repository. Other hosts keep the path's case.
        assert_eq!(normalize_remote("git@github.com:Crit-Co/Web.git").as_deref(), Some("https://github.com/crit-co/web"));
        assert_eq!(normalize_remote("https://git.example.com/A/b").as_deref(), Some("https://git.example.com/A/b"));
        assert_eq!(normalize_remote("/srv/repos/b.git"), None);
        assert_eq!(normalize_remote("../b"), None);
    }

    #[test]
    fn an_ssh_host_alias_reads_as_the_host_it_stands_for() {
        // Catches (REN-2058): a clone through an SSH host alias never matching its repository.
        let config = |user: &str, host: &str| match (user, host) {
            ("git", "work") | (_, "github.com-work") => Some("github.com".to_string()),
            (_, other) => Some(other.to_lowercase()),
        };
        for raw in ["git@work:a/b.git", "github.com-work:a/b", "ssh://git@work/a/b.git", "git+ssh://git@github.com-work:22/a/b"] {
            assert_eq!(normalize_remote(&unalias(raw, config)).as_deref(), Some("https://github.com/a/b"), "{raw}");
        }
        // Not SSH, a local path, or a host ssh can't resolve: unchanged.
        for raw in ["https://work/a/b", "/srv/work:a/b", "git@unknown:a/b"] {
            assert_eq!(unalias(raw, |_, _| None), raw);
        }
        assert_eq!(unalias("https://work/a/b", config), "https://work/a/b");
        // The remote's login reaches the lookup, for a `Match user` block.
        assert_eq!(normalize_remote(&unalias("deploy@work:a/b", config)).as_deref(), Some("https://work/a/b"));
        // Only plain names reach ssh.
        assert_eq!(ssh_hostname("git", "-oProxyCommand=x"), None);
        assert_eq!(ssh_hostname("-oProxyCommand=x", "work"), None);
        assert_eq!(ssh_hostname("", "a b"), None);
    }

    #[test]
    fn a_github_clone_is_keyed_as_the_cloud_keys_its_repository() {
        // Catches: the repository key drifting from the one the account service computes
        // to show a person's local critiques on their team's repository (pristine
        // src/app-rpc/views/local-critiques.ts `cliRepoKey`, pinned to the same hex).
        // The key a clone gets is the one critique uploads send: `critique_repo` on a real repository.
        let dir = std::env::temp_dir().join(format!("impeccable-repo-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| assert!(Command::new("git").args(["-c", "core.fsmonitor=false", "-C"]).arg(&dir).args(args).output().unwrap().status.success());
        git(&["init", "-q"]);
        for raw in ["git@github.com:crit-co/web.git", "https://github.com/crit-co/web", "https://github.com/Crit-Co/Web.git"] {
            git(&["config", "remote.origin.url", raw]);
            // `critique_repo` gives git 150 ms a call; a loaded machine gets a few tries.
            let key = (0..5).find_map(|_| critique_repo(&dir.to_string_lossy(), &std::collections::HashMap::new())).map(|(key, _)| key);
            assert_eq!(key.as_deref(), Some("589c2f960e539d4adf1f5100f4b185bf4e5f972a8f9ee47b948ad732d788f7e6"), "{raw}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repo_key_matches_with_and_without_dot_git_suffix() {
        // Catches (REN-3029): a clone with `.git` and one without hashing to different
        // `Impeccable-Project` keys so the service can't match the repository's workspace.
        assert_eq!(
            normalize_remote("https://github.com/acme/crewline.git").as_deref(),
            Some("https://github.com/acme/crewline")
        );
        assert_eq!(
            normalize_remote("https://github.com/acme/crewline.git"),
            normalize_remote("https://github.com/acme/crewline")
        );
        let dir = std::env::temp_dir().join(format!("impeccable-repo-dotgit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            assert!(Command::new("git").args(["-c", "core.fsmonitor=false", "-C"]).arg(&dir).args(args).output().unwrap().status.success());
        };
        git(&["init", "-q"]);
        let env = std::collections::HashMap::from([(
            "IMPECCABLE_TEST_GIT_DEADLINE_MS".to_string(),
            "15000".to_string(),
        )]);
        let key_for = |raw: &str| {
            git(&["config", "remote.origin.url", raw]);
            (0..5)
                .find_map(|_| repo_key(&dir.to_string_lossy(), &env))
                .map(|(key, _)| key)
                .expect("repo_key")
        };
        let with_git = key_for("https://github.com/acme/crewline.git");
        let without_git = key_for("https://github.com/acme/crewline");
        assert_eq!(with_git, without_git);
        assert_eq!(with_git.len(), 64);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn labels_follow_the_services_rules() {
        assert_eq!(label(" impeccable ").as_deref(), Some("impeccable"));
        assert_eq!(label("me@host"), None);
        assert_eq!(label("repo\\secret"), None);
        assert_eq!(label("\tname"), None);
        assert_eq!(label("a\u{E0001}b"), None);
        assert_eq!(label("a\u{200B}b"), None);
        // The service refuses a backslash anywhere (pristine#4721), so it is never sent.
        assert_eq!(label("acme\\site"), None);
        assert_eq!(label(&"x".repeat(101)), None);
        // A remote names the repository by its own name, never its host or owner.
        assert_eq!(repo_label("https://github.com/acme/site-repo").as_deref(), Some("site-repo"));
        assert_eq!(repo_label("https://gitlab.com/group/sub/tool").as_deref(), Some("tool"));
        assert_eq!(repo_label("https://github.com"), None);
        let id = uuid();
        assert!(id.len() == 36 && &id[14..15] == "4", "{id}");
    }

    #[test]
    fn a_racing_first_scan_takes_the_id_already_saved() {
        // Catches (review, Greptile): two first scans of a repo without a remote each keeping their own id.
        let dir = std::env::temp_dir().join(format!("impeccable-repo-id-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("repo");
        let first = "a".repeat(32);
        assert_eq!(publish_id(&file, &first).as_deref(), Some(first.as_str()));
        assert_eq!(publish_id(&file, &"b".repeat(32)).as_deref(), Some(first.as_str()));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no staged file left behind");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod repo_identity_tests {
    use super::*;

    /// The key and label from the remote read's outcome. A read that timed out is
    /// not a repo without a remote: falling back to the local id then would name a
    /// different project, so it sends no key.
    fn repo_identity(
        top: &str,
        remote: Result<Option<String>, ()>,
        env: &std::collections::HashMap<String, String>,
    ) -> Option<(String, Option<String>)> {
        let configured = remote.ok()?;
        let resolved = configured.as_deref().and_then(resolve_remote);
        identity_of(top, configured.is_some(), resolved, env)
    }

    #[test]
    fn a_timed_out_remote_sends_no_key_and_a_missing_one_keeps_the_local_id() {
        // Catches: a slow `git config` read under load fell back to the local id, so one
        // repo was reported as another project.
        let home = std::env::temp_dir().join(format!("impeccable-repo-identity-{}", std::process::id()));
        let top = home.join("repo");
        std::fs::create_dir_all(&top).unwrap();
        let env: std::collections::HashMap<String, String> =
            [("IMPECCABLE_HOME".to_string(), home.join(".impeccable").display().to_string())].into();
        let top = top.to_string_lossy().into_owned();
        assert_eq!(repo_identity(&top, Err(()), &env), None);
        let local = repo_identity(&top, Ok(None), &env).expect("local id");
        // No remote: named after its folder (Paul, REN-2028).
        assert_eq!(local.1.as_deref(), Some("repo"));
        // A remote that is a local path is still a remote: no name, never the folder's.
        for path in ["/srv/repos/site.git", "file:///srv/repos/site.git"] {
            assert_eq!(repo_identity(&top, Ok(Some(path.into())), &env).expect("local id").1, None, "{path}");
        }
        assert_eq!(repo_identity(&top, Ok(None), &env), Some(local.clone()), "the local id is kept");
        let remote = repo_identity(&top, Ok(Some("git@github.com:ada/pristine.git".into())), &env).unwrap();
        assert_ne!(remote.0, local.0);
        assert!(remote.1.is_some());
        std::fs::remove_dir_all(home).unwrap();
    }
}
