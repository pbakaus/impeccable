//! `artifact.asset` (REN-2123), answered here rather than by the service: the agent names a file on this machine and
//! gets back its content key; the bytes go straight from here to Impeccable, uploaded once per workspace, and never
//! pass through the model. The service's own `artifact.asset` (which reserves an upload by digest) is hidden from the
//! agent's list and called from here.
use crate::confined::{clean_relative, ConfinedDir, OpenError, OpenedFile};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const NAME: &str = "artifact.asset";
/// The service's cap on one asset.
pub const MAX_BYTES: u64 = 50 * 1024 * 1024;

/// The content types the service stores, by file extension.
const TYPES: &[(&str, &str)] = &[
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("webp", "image/webp"),
    ("gif", "image/gif"),
    ("avif", "image/avif"),
    ("svg", "image/svg+xml"),
    ("mp4", "video/mp4"),
    ("webm", "video/webm"),
    ("mp3", "audio/mpeg"),
    ("woff2", "font/woff2"),
    ("woff", "font/woff"),
    ("css", "text/css"),
    ("js", "text/javascript"),
    ("mjs", "text/javascript"),
    ("json", "application/json"),
];

/// The tool as the agent sees it.
pub fn tool() -> Value {
    json!({
        "name": NAME,
        "description": "Upload a file from your working folder for an artifact to use, once: returns its key for artifact.create and artifact.update's assets. Images, video, audio, fonts, CSS, JS or JSON, up to 50 MB.",
        "inputSchema": { "type": "object", "properties": {
            "path": { "type": "string", "description": "The file inside your working folder (relative to it, or its full path inside it)." },
            "workspace": { "type": "string" }
        }, "required": ["path"] }
    })
}

/// What the service is asked to reserve, from the file at `path`; Err is the line the agent reads.
#[derive(Debug)]
pub struct Local {
    pub bytes: Vec<u8>,
    pub sha256: String,
    pub content_type: &'static str,
}

/// Read the file the agent named: a plain regular file confined beneath `cwd` (never escaping the working folder
/// and never following symlinks or junctions at any component), of a type the service stores, within the size cap.
pub fn read(cwd: &Path, path: &str) -> Result<Local, String> {
    if path.is_empty() {
        return Err("There's no file at .".into());
    }
    let root = ConfinedDir::open_root(cwd).map_err(|_| format!("There's no file at {path}."))?;
    read_in(&root, cwd, path)
}

/// Read the file the agent named strictly beneath an already-pinned working-directory handle.
pub(crate) fn read_in(root: &ConfinedDir, cwd: &Path, path: &str) -> Result<Local, String> {
    if path.is_empty() {
        return Err("There's no file at .".into());
    }
    let rel = relative_to_root(cwd, root.root_path(), path)
        .ok_or_else(|| format!("{path} is outside your working folder. Assets must sit inside your working folder."))?;
    let opened = match root.open_file(&rel) {
        Ok(f) => f,
        Err(OpenError::NotFound | OpenError::NotDirectory) => return Err(format!("There's no file at {path}.")),
        Err(OpenError::Symlink | OpenError::NotRegularFile) => {
            return Err(format!("{path} isn't a plain file (a symlink or folder can't be uploaded)."));
        }
        Err(OpenError::Io(e)) => return Err(format!("Couldn't read {path}: {e}.")),
    };
    read_opened(opened, &rel, path)
}

/// Resolve `path` lexically to a clean relative path beneath `cwd` / `canonical_root`, without following symlinks.
fn relative_to_root(cwd: &Path, canonical_root: &Path, path: &str) -> Option<PathBuf> {
    let raw = Path::new(path);
    if raw.is_absolute() {
        let stripped = raw
            .strip_prefix(cwd)
            .ok()
            .or_else(|| raw.strip_prefix(canonical_root).ok())
            .or_else(|| strip_verbatim_prefix(canonical_root).and_then(|plain| raw.strip_prefix(plain).ok()))?;
        return clean_relative(stripped);
    }
    if path.starts_with('/') || path.starts_with('\\') {
        return None;
    }
    clean_relative(raw)
}

#[cfg(windows)]
fn strip_verbatim_prefix(p: &Path) -> Option<&Path> {
    p.to_str().and_then(|s| s.strip_prefix(r"\\?\")).map(Path::new)
}

#[cfg(not(windows))]
fn strip_verbatim_prefix(_p: &Path) -> Option<&Path> {
    None
}

/// Return the MIME content type for a supported Studio artifact asset extension, if any.
pub(crate) fn content_type_for(file: &Path) -> Option<&'static str> {
    let ext = file.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase)?;
    TYPES.iter().find(|(e, _)| *e == ext).map(|(_, ct)| *ct)
}

/// Read an already-opened confined file handle as an artifact asset, using `named` in any error message.
pub(crate) fn read_opened(opened: OpenedFile, rel: &Path, named: &str) -> Result<Local, String> {
    let len = opened.len();
    if len == 0 || len > MAX_BYTES {
        return Err(format!("{named} is {len} bytes; an asset is 1 byte to 50 MB."));
    }
    let Some(content_type) = content_type_for(rel) else {
        let known: Vec<&str> = TYPES.iter().map(|(e, _)| *e).collect();
        return Err(format!("{named} isn't a type an artifact can use. Use one of: {}.", known.join(", ")));
    };
    let bytes = opened.read_bytes(named, MAX_BYTES, "an asset is 1 byte to 50 MB")?;
    let sha256 = hash_bytes(&bytes);
    Ok(Local { bytes, sha256, content_type })
}

pub(crate) fn hash_bytes(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// The service's reservation answer, from its tool result: the key, and the upload address when the bytes are new.
pub fn reservation(result: &Value) -> Result<(String, Option<String>), String> {
    let text = result.pointer("/content/0/text").and_then(Value::as_str).unwrap_or("");
    if result.get("isError") == Some(&Value::Bool(true)) {
        return Err(if text.is_empty() { "Impeccable refused that upload.".into() } else { text.to_string() });
    }
    let unread = || "Impeccable's answer couldn't be read. Try again.".to_string();
    let v: Value = serde_json::from_str(text).map_err(|_| unread())?;
    let key = v["key"].as_str().filter(|k| !k.is_empty()).ok_or_else(unread)?.to_string();
    // Either the workspace has it, or there's somewhere to send it: anything else is no answer.
    match (v["exists"].as_bool(), v.pointer("/upload/url").and_then(Value::as_str)) {
        (Some(true), _) => Ok((key, None)),
        (_, Some(url)) => Ok((key, Some(url.to_string()))),
        _ => Err(unread()),
    }
}

/// The tool result the agent reads: its key, nothing else.
pub fn done(key: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": json!({ "key": key }).to_string() }] })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_file_by_type_and_refuses_what_it_cant_send() {
        let dir = std::env::temp_dir().join(format!("impeccable-asset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("hero.PNG"), b"png bytes").unwrap();
        let local = read(&dir, "hero.PNG").unwrap();
        assert_eq!((local.content_type, local.bytes.len()), ("image/png", 9));
        assert!(local.sha256.len() == 64 && local.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        assert!(read(&dir, "notes.txt").unwrap_err().contains("isn't a type"));
        assert!(read(&dir, "missing.png").unwrap_err().contains("no file"));

        // Absolute path inside working folder succeeds; paths outside working folder are refused.
        let abs_inside = dir.join("hero.PNG");
        assert_eq!(read(&dir, abs_inside.to_str().unwrap()).unwrap().bytes, b"png bytes");
        let outside = std::env::temp_dir().join(format!("impeccable-asset-outside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret.png"), b"secret").unwrap();
        assert!(read(&dir, "../secret.png").unwrap_err().contains("outside your working folder"));
        assert!(read(&dir, outside.join("secret.png").to_str().unwrap()).unwrap_err().contains("outside your working folder"));
        assert!(read(&dir, &format!("{}/../secret.png", dir.display())).unwrap_err().contains("outside your working folder"));

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("hero.PNG"), dir.join("link.png")).unwrap();
            assert!(read(&dir, "link.png").unwrap_err().contains("symlink"));
            std::os::unix::fs::symlink(&outside, dir.join("linked")).unwrap();
            assert!(read(&dir, "linked/secret.png").unwrap_err().contains("symlink"));
        }
        let _ = std::fs::remove_dir_all(&outside);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_the_services_answer() {
        let text = |v: Value| json!({ "content": [{ "type": "text", "text": v.to_string() }] });
        assert_eq!(reservation(&text(json!({ "key": "k", "exists": true }))).unwrap(), ("k".into(), None));
        assert_eq!(reservation(&text(json!({ "key": "k", "upload": { "url": "https://x/u", "expiresAt": "t" } }))).unwrap(), ("k".into(), Some("https://x/u".into())));
        let refused = json!({ "isError": true, "content": [{ "type": "text", "text": "Your plan's storage is full." }] });
        assert_eq!(reservation(&refused).unwrap_err(), "Your plan's storage is full.");
        // An incomplete answer is never read as success.
        assert!(reservation(&text(json!({ "key": "k", "exists": false }))).is_err());
        assert!(reservation(&text(json!({ "key": "k", "upload": {} }))).is_err());
    }
}
