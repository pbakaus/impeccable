//! Local-only `loop.attach` MCP tool: lets an agent declare where its work lives
//! (files, dev-server URLs, preview/staging hosts, or apps) so Loop on macOS floats related
//! cards beside that window on focus.
//!
//! Privacy & security invariants:
//! - Never forwarded upstream: paths, URLs, hosts, and app names stay strictly on this machine.
//! - Writes owner-only (`0700` dir, `0600` files, `O_NOFOLLOW`, per-key `flock`, atomic rename)
//!   records under `<loop_root>/attachments/` (`version: 1`) read locally by Loop.
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const NAME: &str = "loop.attach";
pub const FOLDER_NAME: &str = "attachments";
/// The one line the agent reads at start (beside the service's Loop instructions) so it declares its work unasked.
pub const INSTRUCTION: &str =
    "When your work has a window (a file, deck or page you're changing), call loop.attach once with it.";
pub const CURRENT_VERSION: u32 = 1;
pub const MAX_ENTRIES_PER_FIELD: usize = 32;
pub const MAX_ENTRY_LEN: usize = 1_024;
pub const MAX_FILE_BYTES: usize = 16_384;

const HARNESSES: &[&str] = &["claude", "codex", "cursor", "copilot", "opencode", "antigravity"];

/// Whether `name` names `loop.attach` (dotted or underscore spelling).
pub fn is_attach_tool(name: &str) -> bool {
    crate::loop_name(name) == NAME
}

/// The `loop.attach` MCP tool schema. One concise line: every listed tool costs every turn.
pub fn tool() -> Value {
    let strings = || json!({ "type": "array", "items": { "type": "string" } });
    json!({
        "name": NAME,
        "description": "Declare where this session's work lives locally (files, dev-server urls, preview/staging hosts, or apps) so Loop floats related cards beside that window on focus; stays strictly on this machine.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "files": strings(),
                "urls": strings(),
                "hosts": strings(),
                "apps": strings(),
                "from": { "type": "string" },
                "replace": { "type": "boolean" },
                "clear": { "type": "boolean" }
            }
        }
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Session { harness: String, session: String },
    Label(String),
}

impl Key {
    pub fn file_name(&self) -> Option<String> {
        match self {
            Key::Session { harness, session } => {
                if !HARNESSES.contains(&harness.as_str()) || !canonical_uuid(session) {
                    return None;
                }
                Some(format!("{harness}-{session}.json"))
            }
            Key::Label(raw) => {
                let trimmed = raw.trim().to_lowercase();
                if trimmed.is_empty()
                    || trimmed.chars().count() > 80
                    || trimmed.chars().any(char::is_control)
                {
                    return None;
                }
                let digest = Sha256::digest(trimmed.as_bytes());
                let hex: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
                Some(format!("label-{hex}.json"))
            }
        }
    }

    fn scope_name(&self) -> &'static str {
        match self {
            Key::Session { .. } => "session",
            Key::Label(_) => "label",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub version: u32,
    pub updated_at: i64,
    pub harness: Option<String>,
    pub session: Option<String>,
    pub from: Option<String>,
    pub cwd: Option<String>,
    pub files: Vec<String>,
    pub urls: Vec<String>,
    pub hosts: Vec<String>,
    pub apps: Vec<String>,
}

impl Record {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.urls.is_empty() && self.hosts.is_empty() && self.apps.is_empty()
    }

    fn merge(&self, incoming: &Record, updated_at: i64) -> Result<Record, String> {
        let files = merge_field("files", &self.files, &incoming.files)?;
        let urls = merge_field("urls", &self.urls, &incoming.urls)?;
        let hosts = merge_field("hosts", &self.hosts, &incoming.hosts)?;
        let apps = merge_field("apps", &self.apps, &incoming.apps)?;
        Ok(Record {
            version: CURRENT_VERSION,
            updated_at,
            harness: incoming.harness.clone().or_else(|| self.harness.clone()),
            session: incoming.session.clone().or_else(|| self.session.clone()),
            from: incoming.from.clone().or_else(|| self.from.clone()),
            cwd: incoming.cwd.clone().or_else(|| self.cwd.clone()),
            files,
            urls,
            hosts,
            apps,
        })
    }

    fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("version".into(), json!(self.version));
        map.insert("updatedAt".into(), json!(self.updated_at));
        if let Some(h) = &self.harness {
            map.insert("harness".into(), json!(h));
        }
        if let Some(s) = &self.session {
            map.insert("session".into(), json!(s));
        }
        if let Some(f) = &self.from {
            map.insert("from".into(), json!(f));
        }
        if let Some(c) = &self.cwd {
            map.insert("cwd".into(), json!(c));
        }
        map.insert("files".into(), json!(self.files));
        map.insert("urls".into(), json!(self.urls));
        map.insert("hosts".into(), json!(self.hosts));
        map.insert("apps".into(), json!(self.apps));
        Value::Object(map)
    }

    fn from_json(v: &Value) -> Option<Record> {
        let obj = v.as_object()?;
        let version = obj.get("version")?.as_u64()? as u32;
        if version != CURRENT_VERSION {
            return None;
        }
        let updated_at = obj.get("updatedAt")?.as_i64()?;
        let str_opt = |k: &str| obj.get(k).and_then(Value::as_str).map(str::to_string);
        let str_vec = |k: &str| -> Vec<String> {
            obj.get(k)
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default()
        };
        Some(Record {
            version,
            updated_at,
            harness: str_opt("harness"),
            session: str_opt("session"),
            from: str_opt("from"),
            cwd: str_opt("cwd"),
            files: clean_list(str_vec("files").into_iter()),
            urls: clean_list(str_vec("urls").into_iter()),
            hosts: clean_list(str_vec("hosts").into_iter()),
            apps: clean_list(str_vec("apps").into_iter()),
        })
    }
}

/// Handle a `tools/call` request for `loop.attach` strictly locally, returning a JSON-RPC reply.
pub fn handle(
    request: &Value,
    loop_root: Option<&Path>,
    session: Option<(&str, &str)>,
    default_from: Option<&str>,
    cwd: Option<&Path>,
) -> Value {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    #[cfg(not(unix))]
    {
        let _ = (loop_root, session, default_from, cwd);
        return tool_error(&id, "Loop work attachments are only supported on macOS today.");
    }
    #[cfg(unix)]
    {
        let Some(root) = loop_root else {
            return tool_error(&id, "Could not find Loop's local folder on this machine.");
        };
        let args = request
            .pointer("/params/arguments")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();

        let explicit_from = args
            .get("from")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let from = explicit_from
            .or_else(|| default_from.map(str::trim).filter(|s| !s.is_empty()))
            .map(str::to_string);

        let key = if let Some((h, s)) = session {
            Key::Session { harness: h.to_string(), session: s.to_string() }
        } else if let Some(label) = from.clone() {
            Key::Label(label)
        } else {
            return tool_error(
                &id,
                "Pass \"from\" (your agent name, matching loop.post) when no Loop session hook is active.",
            );
        };

        let clear = json_bool(args.get("clear"));
        let replace = json_bool(args.get("replace"));

        if clear {
            return match unix::clear(root, &key) {
                Ok(()) => tool_ok(
                    &id,
                    "Cleared local Loop work attachment.",
                    json!({
                        "attached": false,
                        "cleared": true,
                        "scope": key.scope_name(),
                        "counts": { "files": 0, "urls": 0, "hosts": 0, "apps": 0 }
                    }),
                ),
                Err(msg) => tool_error(&id, &msg),
            };
        }

        let resolved_cwd = args
            .get("cwd")
            .and_then(Value::as_str)
            .filter(|c| c.starts_with('/'))
            .map(PathBuf::from)
            .or_else(|| cwd.map(Path::to_path_buf));

        let files = match resolve_files(
            string_list(args.get("files")).into_iter().chain(string_list(args.get("file"))),
            resolved_cwd.as_deref(),
        ) {
            Ok(v) => v,
            Err(msg) => return tool_error(&id, &msg),
        };
        let urls = match clean_field(
            "urls",
            string_list(args.get("urls")).into_iter().chain(string_list(args.get("url"))),
        ) {
            Ok(v) => v,
            Err(msg) => return tool_error(&id, &msg),
        };
        let hosts = match clean_field(
            "hosts",
            string_list(args.get("hosts")).into_iter().chain(string_list(args.get("host"))),
        ) {
            Ok(v) => v,
            Err(msg) => return tool_error(&id, &msg),
        };
        let apps = match clean_field(
            "apps",
            string_list(args.get("apps")).into_iter().chain(string_list(args.get("app"))),
        ) {
            Ok(v) => v,
            Err(msg) => return tool_error(&id, &msg),
        };

        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let record = Record {
            version: CURRENT_VERSION,
            updated_at: now_ms,
            harness: session.map(|(h, _)| h.to_string()),
            session: session.map(|(_, s)| s.to_string()),
            from,
            cwd: resolved_cwd.as_ref().and_then(|p| p.to_str()).map(str::to_string),
            files,
            urls,
            hosts,
            apps,
        };
        if record.is_empty() {
            return tool_error(
                &id,
                "Pass at least one valid entry in files, urls, hosts, or apps (or set clear: true).",
            );
        }

        match unix::write(root, &key, &record, replace, now_ms) {
            Ok(saved) => {
                let summary = describe_counts(&saved);
                tool_ok(
                    &id,
                    &format!("Attached locally for Loop ({summary}). Stays on this Mac."),
                    json!({
                        "attached": true,
                        "cleared": false,
                        "scope": key.scope_name(),
                        "counts": {
                            "files": saved.files.len(),
                            "urls": saved.urls.len(),
                            "hosts": saved.hosts.len(),
                            "apps": saved.apps.len()
                        }
                    }),
                )
            }
            Err(msg) => tool_error(&id, &msg),
        }
    }
}

fn describe_counts(r: &Record) -> String {
    let mut parts = Vec::new();
    for (n, singular, plural) in [
        (r.files.len(), "file", "files"),
        (r.urls.len(), "url", "urls"),
        (r.hosts.len(), "host", "hosts"),
        (r.apps.len(), "app", "apps"),
    ] {
        if n > 0 {
            parts.push(format!("{n} {}", if n == 1 { singular } else { plural }));
        }
    }
    parts.join(", ")
}

fn tool_ok(id: &Value, text: &str, structured: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "content": [{ "type": "text", "text": text }],
            "structuredContent": structured,
            "isError": false
        }
    })
}

fn tool_error(id: &Value, text: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "content": [{ "type": "text", "text": text }],
            "isError": true
        }
    })
}

fn canonical_uuid(s: &str) -> bool {
    s.len() == 36
        && s.char_indices().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == '-'
            } else {
                c.is_ascii_digit() || ('a'..='f').contains(&c)
            }
        })
}

fn json_bool(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "1"),
        Some(Value::Number(n)) => n.as_i64() == Some(1),
        _ => false,
    }
}

fn string_list(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        _ => Vec::new(),
    }
}

fn clean_field(name: &str, raw: impl Iterator<Item = String>) -> Result<Vec<String>, String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for entry in raw {
        let trimmed = entry.trim();
        if trimmed.is_empty()
            || trimmed.chars().count() > MAX_ENTRY_LEN
            || trimmed.chars().any(char::is_control)
        {
            continue;
        }
        let s = trimmed.to_string();
        if seen.insert(s.clone()) {
            if out.len() >= MAX_ENTRIES_PER_FIELD {
                return Err(format!(
                    "Too many entries in {name} (limit {MAX_ENTRIES_PER_FIELD}); pass replace: true or clear: true."
                ));
            }
            out.push(s);
        }
    }
    Ok(out)
}

fn merge_field(name: &str, existing: &[String], incoming: &[String]) -> Result<Vec<String>, String> {
    clean_field(name, existing.iter().chain(incoming.iter()).cloned())
}

fn clean_list(raw: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for entry in raw {
        if out.len() >= MAX_ENTRIES_PER_FIELD {
            break;
        }
        let trimmed = entry.trim();
        if trimmed.is_empty()
            || trimmed.chars().count() > MAX_ENTRY_LEN
            || trimmed.chars().any(char::is_control)
        {
            continue;
        }
        let s = trimmed.to_string();
        if seen.insert(s.clone()) {
            out.push(s);
        }
    }
    out
}

fn resolve_files(raw: impl Iterator<Item = String>, cwd: Option<&Path>) -> Result<Vec<String>, String> {
    let resolved = raw.filter_map(|entry| {
        let trimmed = entry.trim();
        if trimmed.is_empty()
            || trimmed.chars().count() > MAX_ENTRY_LEN
            || trimmed.chars().any(char::is_control)
        {
            return None;
        }
        if trimmed.to_ascii_lowercase().starts_with("file://") {
            if trimmed.contains("/../") || trimmed.ends_with("/..") {
                return None;
            }
            return Some(trimmed.to_string());
        }
        let path = if trimmed.starts_with('/') {
            PathBuf::from(trimmed)
        } else {
            let base = cwd.filter(|c| c.is_absolute())?;
            base.join(trimmed)
        };
        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return None;
        }
        let mut normalized = PathBuf::new();
        for comp in path.components() {
            match comp {
                Component::CurDir => {}
                Component::ParentDir => return None,
                other => normalized.push(other.as_os_str()),
            }
        }
        normalized.to_str().map(str::to_string)
    });
    clean_field("files", resolved)
}

#[cfg(unix)]
mod unix {
    use super::{Key, Record, FOLDER_NAME, MAX_FILE_BYTES};
    use serde_json::Value;
    use std::fs::{self, File, OpenOptions};
    use std::io::{Read, Write};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
    use std::os::unix::io::AsRawFd;
    use std::path::{Path, PathBuf};

    fn current_uid() -> u32 {
        unsafe { libc::getuid() }
    }

    fn is_private_dir(meta: &fs::Metadata) -> bool {
        meta.file_type().is_dir() && meta.uid() == current_uid() && (meta.mode() & 0o077) == 0
    }

    fn is_private_file(meta: &fs::Metadata) -> bool {
        meta.file_type().is_file() && meta.uid() == current_uid() && (meta.mode() & 0o077) == 0
    }

    fn ensure_private_dir(dir: &Path) -> Result<(), String> {
        if let Some(parent) = dir.parent() {
            if !parent.exists() {
                fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(parent)
                    .map_err(|_| "Could not create Loop's local folder.".to_string())?;
            }
        }
        match fs::DirBuilder::new().mode(0o700).create(dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err("Could not create Loop's attachments folder.".into()),
        }
        let meta = fs::symlink_metadata(dir)
            .map_err(|_| "Could not verify Loop's attachments folder.".to_string())?;
        if !is_private_dir(&meta) {
            return Err("Loop's attachments folder is not a private owner-only directory.".into());
        }
        Ok(())
    }

    struct KeyLock(File);
    impl Drop for KeyLock {
        fn drop(&mut self) {
            unsafe {
                libc::flock(self.0.as_raw_fd(), libc::LOCK_UN);
            }
        }
    }

    fn lock_key(dir: &Path, file_name: &str) -> Result<KeyLock, String> {
        let lock_path = dir.join(format!(".{file_name}.lock"));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&lock_path)
            .map_err(|_| "Could not lock Loop's local attachment file.".to_string())?;
        let meta = file
            .metadata()
            .map_err(|_| "Could not verify Loop's attachment lock.".to_string())?;
        if !is_private_file(&meta) {
            return Err("Loop's attachment lock is not a private owner-only file.".into());
        }
        // Bounded non-blocking flock wait so a paused peer can never wedge the MCP reply loop.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
            if rc == 0 {
                return Ok(KeyLock(file));
            }
            let err = std::io::Error::last_os_error();
            let would_block = err.raw_os_error() == Some(libc::EWOULDBLOCK)
                || err.raw_os_error() == Some(libc::EAGAIN);
            if !would_block {
                return Err("Could not acquire Loop's attachment lock.".into());
            }
            if std::time::Instant::now() >= deadline {
                return Err("Timed out waiting for Loop's local attachment lock.".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn read_existing(path: &Path) -> Option<Record> {
        let mut file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(path)
            .ok()?;
        let meta = file.metadata().ok()?;
        if !is_private_file(&meta) || meta.len() == 0 || meta.len() > MAX_FILE_BYTES as u64 {
            return None;
        }
        let mut buf = Vec::with_capacity(meta.len() as usize);
        file.read_to_end(&mut buf).ok()?;
        let v: Value = serde_json::from_slice(&buf).ok()?;
        Record::from_json(&v)
    }

    fn random_suffix() -> Result<String, String> {
        let mut bytes = [0u8; 8];
        File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut bytes))
            .map_err(|_| "Could not generate a temporary filename.".to_string())?;
        Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }

    pub fn write(
        root: &Path,
        key: &Key,
        incoming: &Record,
        replace: bool,
        now_ms: i64,
    ) -> Result<Record, String> {
        let file_name = key
            .file_name()
            .ok_or_else(|| "Invalid Loop attachment key.".to_string())?;
        let dir = root.join(FOLDER_NAME);
        ensure_private_dir(&dir)?;
        let _guard = lock_key(&dir, &file_name)?;
        let target: PathBuf = dir.join(&file_name);
        if let Ok(meta) = fs::symlink_metadata(&target) {
            if !is_private_file(&meta) {
                return Err("Refused to overwrite a non-private or symlinked attachment file.".into());
            }
        }
        let merged = if replace {
            incoming.clone()
        } else if let Some(existing) = read_existing(&target) {
            existing.merge(incoming, now_ms)?
        } else {
            incoming.clone()
        };
        let bytes = serde_json::to_vec(&merged.to_json())
            .map_err(|_| "Could not encode Loop attachment JSON.".to_string())?;
        if bytes.len() > MAX_FILE_BYTES {
            return Err("Loop attachment exceeds the 16 KB local size limit.".into());
        }
        let tmp = dir.join(format!(".{file_name}.{}.tmp", random_suffix()?));
        let wrote = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&tmp)
            .and_then(|mut f| f.write_all(&bytes));
        if wrote.is_err() || fs::rename(&tmp, &target).is_err() {
            let _ = fs::remove_file(&tmp);
            return Err("Could not save Loop attachment locally.".into());
        }
        Ok(merged)
    }

    pub fn clear(root: &Path, key: &Key) -> Result<(), String> {
        let file_name = key
            .file_name()
            .ok_or_else(|| "Invalid Loop attachment key.".to_string())?;
        let dir = root.join(FOLDER_NAME);
        let dir_meta = match fs::symlink_metadata(&dir) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err("Could not inspect Loop's attachments folder.".to_string()),
        };
        if !is_private_dir(&dir_meta) {
            return Err("Loop's attachments folder is not a private owner-only directory.".into());
        }
        let _guard = lock_key(&dir, &file_name)?;
        let target = dir.join(&file_name);
        match fs::symlink_metadata(&target) {
            Ok(meta) => {
                if !is_private_file(&meta) {
                    return Err("Refused to remove a non-private or symlinked attachment file.".into());
                }
                fs::remove_file(&target)
                    .map_err(|_| "Could not clear Loop attachment.".to_string())?;
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err("Could not inspect Loop attachment file.".into()),
        }
    }
}
