//! JS: critique-storage.mjs -> `impeccable critique-storage`

use crate::context::resolve_project_root;
use crate::jsp;
use crate::target_args::TargetOptions;
use crate::target_slug::{legacy_slug_from_target, slug_from_target};
use crate::util::{exists, iso_now, js_trim, json_pretty, node_read_error, read_dir_names, safe_read, Env};
use impeccable_common::Io;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

pub fn get_critique_dir(root: &str) -> String {
    jsp::join(&[root, ".impeccable", "critique"])
}

/// The project root `impeccable context --target <target>` resolves, so a
/// report lands where polish reads it (#1598). No local target: cwd's root.
fn storage_root(target: &str, cwd: &str, env: &Env) -> String {
    // As `context` resolves `--target`, a bare workspace name included.
    let target_path = resolve_local_target_path(target, cwd).map(|_| crate::context::resolve_target_path(cwd, target, env));
    let options = TargetOptions { target_path };
    resolve_project_root(cwd, &options, env)
}

/// JS: nowFilenameStamp(date)
pub fn now_filename_stamp() -> String {
    let iso = iso_now(); // 2026-05-12T18:30:00.123Z
    let replaced: String = iso.chars().map(|c| if c == ':' || c == '.' { '-' } else { c }).collect();
    // remove /-\d+Z$/
    let bytes = replaced.as_bytes();
    let mut i = bytes.len() - 1; // 'Z'
    let mut j = i;
    while j > 0 && bytes[j - 1].is_ascii_digit() {
        j -= 1;
    }
    if j > 0 && bytes[j - 1] == b'-' && j < i {
        let _ = &mut i;
        return format!("{}Z", &replaced[..j - 1]);
    }
    replaced
}

/// Optional report detail is best effort: malformed fields never block a save.
pub fn clean_report_metadata(meta: &mut Map<String, Value>) {
    if let Some(value) = meta.remove("title") {
        if let Some(title) = value.as_str() {
            static UNSAFE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
                regex::Regex::new(r"[\p{Cc}\p{Cf}]").unwrap()
            });
            // Preserve word boundaries from whitespace controls before removing Cc/Cf.
            let spaced = title.split_whitespace().collect::<Vec<_>>().join(" ");
            let clean = UNSAFE.replace_all(&spaced, "");
            let title: String = clean.split_whitespace().collect::<Vec<_>>().join(" ")
                .chars().take(120).collect::<String>().trim().to_string();
            if !title.is_empty() {
                meta.insert("title".into(), title.into());
            }
        }
    }
    // A query or fragment can carry a token (a signed preview, an access link):
    // only the origin and path are stored, synced or opened again (#1715), for
    // the viewed `url` and for a `target` that is one.
    for key in ["url", "target"] {
        if let Some(Value::String(v)) = meta.get_mut(key) {
            if let Some(cut) = v.find(['?', '#']).filter(|_| key == "url" || is_http(v)) {
                v.truncate(cut);
            }
        }
    }
    if let Some(value) = meta.remove("heuristics") {
        if let Some(entries) = value.as_array() {
            let mut seen = std::collections::HashSet::new();
            let entries = entries.iter().filter_map(|entry| {
                let n = entry.get("n")?.as_u64().filter(|n| (1..=10).contains(n))?;
                let score = entry.get("score")?.as_u64().filter(|score| *score <= 4)?;
                seen.insert(n).then(|| serde_json::json!({"n": n, "score": score}))
            }).collect();
            meta.insert("heuristics".into(), Value::Array(entries));
        }
    }
    for key in ["p2_count", "p3_count"] {
        if meta.get(key).is_some_and(|v| v.as_u64().filter(|n| *n <= 100).is_none()) {
            meta.remove(key);
        }
    }
}

fn serialize_frontmatter(obj: &Map<String, Value>) -> String {
    let mut lines = vec!["---".to_string()];
    for (k, v) in obj {
        if v.is_null() {
            continue;
        }
        let (s, is_string) = match v {
            Value::String(s) => (s.clone(), true),
            Value::Bool(b) => (b.to_string(), false),
            Value::Number(n) => (js_number_value_string(n), false),
            Value::Array(_) if k == "heuristics" => (v.to_string(), false),
            Value::Array(_) | Value::Object(_) => (js_string_of(v), false),
            Value::Null => unreachable!(),
        };
        let multiline = s.contains(['\n', '\r']);
        let needs_quotes = k == "title" || multiline || (is_string && (s.contains(':') || s.contains('#')));
        lines.push(format!(
            "{}: {}",
            k,
            if needs_quotes {
                serde_json::to_string(&s).unwrap()
            } else {
                s
            }
        ));
    }
    lines.push("---".to_string());
    lines.join("\n")
}

fn js_number_value_string(n: &serde_json::Number) -> String {
    if let Some(i) = n.as_i64() {
        return i.to_string();
    }
    if let Some(u) = n.as_u64() {
        return u.to_string();
    }
    crate::util::js_number_to_string(n.as_f64().unwrap_or(0.0))
}

/// `String(value)` for arrays/objects: arrays join with ',', objects "[object Object]".
fn js_string_of(v: &Value) -> String {
    match v {
        Value::Array(a) => a
            .iter()
            .map(|e| match e {
                Value::Null => String::new(),
                Value::String(s) => s.clone(),
                Value::Bool(b) => b.to_string(),
                Value::Number(n) => js_number_value_string(n),
                other => js_string_of(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => js_number_value_string(n),
        Value::Null => "null".to_string(),
    }
}

/// JS: parseFrontmatter(text) -> object (string values, JSON-quoted parsed, ints -> Number)
pub fn parse_frontmatter(text: &str) -> Map<String, Value> {
    let mut out = Map::new();
    // /^---\r?\n([\s\S]*?)\r?\n---/
    let rest = if let Some(r) = text.strip_prefix("---\r\n") {
        r
    } else if let Some(r) = text.strip_prefix("---\n") {
        r
    } else {
        return out;
    };
    let bytes = rest.as_bytes();
    let mut inner: Option<&str> = None;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\n' && rest[i + 1..].starts_with("---") {
            let end = if i > 0 && bytes[i - 1] == b'\r' { i - 1 } else { i };
            inner = Some(&rest[..end]);
            break;
        }
        i += 1;
    }
    let Some(inner) = inner else { return out };
    for line in inner.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let Some(colon) = line.find(':') else { continue };
        let key = js_trim(&line[..colon]);
        let value = js_trim(&line[colon + 1..]);
        let v: Value = if key == "heuristics" && value.starts_with('[') {
            serde_json::from_str(value).unwrap_or_else(|_| Value::String(value.to_string()))
        } else if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') && !value[1..].contains('\n') {
            match serde_json::from_str::<Value>(value) {
                Ok(parsed) => parsed,
                Err(_) => Value::String(value.to_string()),
            }
        } else if is_int_literal(value) {
            match value.parse::<i64>() {
                Ok(n) => Value::from(n),
                Err(_) => Value::from(value.parse::<f64>().unwrap_or(0.0)),
            }
        } else if value == "true" || value == "false" {
            // JS #660: frontmatter now carries the boolean `closed` flag.
            Value::Bool(value == "true")
        } else {
            Value::String(value.to_string())
        };
        out.insert(key.to_string(), v);
    }
    out
}

fn is_int_literal(s: &str) -> bool {
    let d = s.strip_prefix('-').unwrap_or(s);
    !d.is_empty() && d.chars().all(|c| c.is_ascii_digit())
}

fn is_snapshot_name(f: &str) -> bool {
    // JS #660: ^\d{4}-\d{2}-\d{2}T\d{2}-\d{2}-\d{2}Z(?:~\d{4})?__.+\.md$
    let b = f.as_bytes();
    if b.len() < 20 {
        return false;
    }
    let pat = b"0000-00-00T00-00-00Z";
    for (i, p) in pat.iter().enumerate() {
        match p {
            b'0' => {
                if !b[i].is_ascii_digit() {
                    return false;
                }
            }
            _ => {
                if b[i] != *p {
                    return false;
                }
            }
        }
    }
    let mut idx = 20usize;
    // optional collision suffix ~\d{4}
    if b.get(idx) == Some(&b'~') {
        if b.len() < idx + 5 {
            return false;
        }
        for j in idx + 1..idx + 5 {
            if !b[j].is_ascii_digit() {
                return false;
            }
        }
        idx += 5;
    }
    if b.get(idx) != Some(&b'_') || b.get(idx + 1) != Some(&b'_') {
        return false;
    }
    idx += 2;
    let rest = &f[idx..];
    rest.ends_with(".md") && rest.len() > 3 && !rest[..rest.len() - 3].is_empty() && !rest.contains('\n')
}

pub fn list_snapshots(suffix: &str, root: &str) -> Vec<String> {
    let dir = get_critique_dir(root);
    if !exists(&dir) {
        return vec![];
    }
    let Some(names) = read_dir_names(&dir) else { return vec![] };
    let mut names: Vec<String> = names.into_iter().filter(|f| is_snapshot_name(f) && f.ends_with(suffix)).collect();
    names.sort();
    names.into_iter().map(|f| jsp::join(&[&dir, &f])).collect()
}

/// A newly written report. Body bytes are separate from local frontmatter.
pub struct SavedReport {
    pub path: String,
    pub body: String,
    pub meta: Map<String, Value>,
}

pub struct Snapshot {
    pub path: String,
    pub body: String,
    pub meta: Map<String, Value>,
}

/// JS #660: `/^https?:\/\//i.test(target)`.
fn is_http(target: &str) -> bool {
    let l = target.to_ascii_lowercase();
    l.starts_with("http://") || l.starts_with("https://")
}

/// JS #660: resolveLocalTargetPath(target, { cwd }).
fn resolve_local_target_path(target: &str, cwd: &str) -> Option<String> {
    if target.is_empty() || is_http(target) {
        return None;
    }
    // path.isAbsolute(target) ? path.resolve(target) : path.resolve(cwd, target)
    Some(jsp::resolve(cwd, &[target]))
}

/// JS #660: resolveTargetIdentity(target, { cwd }).
fn resolve_target_identity(target: &str, cwd: &str) -> Option<String> {
    if target.is_empty() {
        return None;
    }
    if is_http(target) {
        let u = crate::url::parse(target)?;
        // url.pathname.replace(/\/+$/, '') || '/'
        let trimmed = u.pathname.trim_end_matches('/');
        let pathname = if trimmed.is_empty() { "/" } else { trimmed };
        return Some(format!("url:{}{}", u.origin(), pathname));
    }
    resolve_local_target_path(target, cwd).map(|fp| format!("file:{}", fp))
}

/// JS #660: fingerprintTarget(target, { cwd }).
///
/// An element target, `<file>#<selector>` (a Live pick, reference/element-scope.md), is fingerprinted by its file: the
/// selector stays in its identity, so its snapshots keep apart from the page's, while an edit to the file still closes
/// them. A file whose own name holds `#` is taken as named first.
fn fingerprint_target(target: &str, cwd: &str) -> Option<String> {
    let file = |t: &str| resolve_local_target_path(t, cwd).filter(|p| std::fs::metadata(p).map(|m| m.is_file()).unwrap_or(false));
    let file_path = file(target).or_else(|| target.split_once('#').and_then(|(f, _)| file(f)))?;
    let bytes = std::fs::read(&file_path).ok()?;
    Some(format!("sha256:{}", hex_lower(&Sha256::digest(&bytes))))
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

/// JS #660: readSnapshot(filePath).
fn read_snapshot_at(path: &str) -> Option<Snapshot> {
    let body = safe_read(path)?;
    let meta = parse_frontmatter(&body);
    Some(Snapshot { path: path.to_string(), body, meta })
}

/// JS #660: snapshotTargetIdentity(snapshot).
fn snapshot_target_identity(s: &Snapshot) -> Option<String> {
    if let Some(Value::String(id)) = s.meta.get("target_identity") {
        if !id.is_empty() {
            return Some(id.clone());
        }
    }
    if let Some(Value::String(tp)) = s.meta.get("target_path") {
        if !tp.is_empty() {
            return Some(format!("file:{}", tp));
        }
    }
    None
}

fn meta_closed(s: &Snapshot) -> bool {
    matches!(s.meta.get("closed"), Some(Value::Bool(true)))
}

/// JS #660: readNewestSnapshot(slug).
fn read_newest_snapshot(slug: &str, root: &str) -> Option<Snapshot> {
    let fp = list_snapshots(&format!("__{}.md", slug), root).last()?.clone();
    read_snapshot_at(&fp)
}

/// JS #660: readNewestSnapshotForIdentity(slug, targetIdentity).
fn read_newest_snapshot_for_identity(slug: &str, target_identity: Option<&str>, root: &str) -> Option<Snapshot> {
    let want = target_identity.map(|s| s.to_string());
    list_snapshots(&format!("__{}.md", slug), root)
        .iter()
        .filter_map(|f| read_snapshot_at(f))
        .filter(|s| snapshot_target_identity(s) == want)
        .last()
}

/// JS #660: closeSnapshot(snapshotFile, { cwd }). Ok(Some(path)) marks it
/// closed, Ok(None) is a silent no-op, Err mirrors the JS `throw`.
fn close_snapshot(snapshot_file: &str, cwd: &str, root: &str) -> Result<Option<String>, String> {
    if snapshot_file.is_empty() {
        return Ok(None);
    }
    let dir = jsp::resolve(cwd, &[&get_critique_dir(root)]);
    let snapshot_path = if jsp::is_absolute(snapshot_file) {
        jsp::resolve(cwd, &[snapshot_file])
    } else {
        jsp::resolve(cwd, &[&dir, snapshot_file])
    };
    let filename = jsp::basename(&snapshot_path);
    if jsp::dirname(&snapshot_path) != dir || !is_snapshot_name(&filename) {
        return Ok(None);
    }
    let md = match std::fs::symlink_metadata(&snapshot_path) {
        Ok(m) => m,
        Err(_) => return Ok(None),
    };
    if !md.is_file() {
        return Ok(None);
    }
    let Some(snapshot) = read_snapshot_at(&snapshot_path) else {
        return Ok(None);
    };
    if meta_closed(&snapshot) {
        return Ok(None);
    }
    // body.replace(/^(---\r?\n[\s\S]*?)(\r?\n---)/, '$1\nclosed: true$2')
    let closed_body = insert_closed_flag(&snapshot.body);
    if closed_body == snapshot.body {
        return Err(format!("Cannot close snapshot without frontmatter: {}", snapshot.path));
    }
    let _ = std::fs::write(&snapshot.path, closed_body);
    Ok(Some(snapshot.path))
}

/// Insert `\nclosed: true` before the closing `---` of the first frontmatter
/// block. Mirrors the JS regex `/^(---\r?\n[\s\S]*?)(\r?\n---)/`.
fn insert_closed_flag(body: &str) -> String {
    static RE: once_cell::sync::Lazy<regex::Regex> =
        once_cell::sync::Lazy::new(|| regex::Regex::new(r"^(---\r?\n[\s\S]*?)(\r?\n---)").expect("closed-flag RE"));
    RE.replace(body, "${1}\nclosed: true${2}").into_owned()
}

/// JS #660: isReadySlug(value).
fn is_ready_slug(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub fn read_latest_snapshot(slug: &str, root: &str) -> Option<Snapshot> {
    let latest = read_newest_snapshot(slug, root)?;
    if meta_closed(&latest) {
        None
    } else {
        Some(latest)
    }
}

/// JS #660: readLatestSnapshotAcrossTargets({ cwd }).
/// From a monorepo root it also reads each workspace's store (#1598).
pub fn read_latest_snapshot_across_targets(cwd: &str, env: &Env) -> Option<Snapshot> {
    let mut roots = vec![resolve_project_root(cwd, &TargetOptions::default(), env)];
    if let Some(sel) = crate::context::resolve_workspace_selection(cwd, &TargetOptions::default(), env) {
        roots.extend(sel.target_candidates.iter().map(|c| jsp::join(&[&sel.repo_root, &c.path])));
    }
    let mut streams: Vec<(String, Snapshot)> = Vec::new();
    for root in &roots {
        let snapshots: Vec<Snapshot> = list_snapshots(".md", root).iter().filter_map(|f| read_snapshot_at(f)).collect();
        let mut identified_slugs: std::collections::HashSet<String> = std::collections::HashSet::new();
        for s in &snapshots {
            if snapshot_target_identity(s).is_some() {
                if let Some(Value::String(slug)) = s.meta.get("slug") {
                    identified_slugs.insert(slug.clone());
                }
            }
        }
        for s in snapshots {
            let slug = match s.meta.get("slug") {
                Some(Value::String(v)) if !v.is_empty() => v.clone(),
                _ => continue,
            };
            let target_identity = snapshot_target_identity(&s);
            if target_identity.is_none() && identified_slugs.contains(&slug) {
                continue;
            }
            // A target's identity spans stores; a bare slug is relative to its own store.
            streams.push((target_identity.unwrap_or_else(|| format!("{}\nslug:{}", root, slug)), s));
        }
    }
    // Snapshot names start with the ISO stamp, so this orders by age across stores.
    streams.sort_by_key(|(_, s)| jsp::basename(&s.path));
    // Insertion-ordered stream map: later (newer) snapshot wins per key.
    let mut latest_by_target: Vec<(String, Snapshot)> = Vec::new();
    for (stream_key, s) in streams {
        if let Some(slot) = latest_by_target.iter_mut().find(|(k, _)| *k == stream_key) {
            slot.1 = s;
        } else {
            latest_by_target.push((stream_key, s));
        }
    }
    let mut open: Vec<Snapshot> = latest_by_target.into_iter().map(|(_, s)| s).filter(|s| !meta_closed(s)).collect();
    open.sort_by_key(|s| jsp::basename(&s.path));
    open.pop()
}

/// A path target's slug is relative to the store root, so the same file gets
/// the same name from any cwd (#1598). URLs pass through unchanged.
fn slug_input(v: &str, cwd: &str) -> String {
    resolve_local_target_path(js_trim(v), cwd).unwrap_or_else(|| v.to_string())
}

fn coerce_slug(value: Option<&str>, cwd: &str, root: &str) -> Option<String> {
    let v = value?;
    if v.is_empty() {
        return None;
    }
    if is_ready_slug(v) {
        return Some(v.to_string());
    }
    slug_from_target(Some(&slug_input(v, cwd)), root)
}

fn slug_candidates(value: Option<&str>, cwd: &str, root: &str) -> Vec<String> {
    let Some(v) = value.filter(|v| !v.is_empty()) else {
        return vec![];
    };
    if is_ready_slug(v) {
        return vec![v.to_string()];
    }
    let v = slug_input(v, cwd);
    let mut slugs = Vec::new();
    // Every key after the first needs a matching recorded identity: the
    // pre-hash slug, and the cwd-relative keys reports carried before #1598.
    for slug in [
        slug_from_target(Some(&v), root),
        legacy_slug_from_target(Some(&v), root),
        slug_from_target(Some(&v), cwd),
        legacy_slug_from_target(Some(&v), cwd),
    ]
    .into_iter()
    .flatten()
    {
        if !slugs.contains(&slug) {
            slugs.push(slug);
        }
    }
    slugs
}

fn read_newest_safe_snapshot_for_slugs(
    slugs: &[String],
    target_identity: Option<&str>,
    root: &str,
) -> Option<Snapshot> {
    let current = slugs.first().and_then(|slug| read_newest_snapshot(slug, root));
    let legacy = target_identity.into_iter().flat_map(|identity| {
        slugs.iter().skip(1).filter_map(move |slug| read_newest_snapshot_for_identity(slug, Some(identity), root))
    });
    current.into_iter().chain(legacy).max_by(|a, b| a.path.cmp(&b.path))
}

fn read_newest_snapshot_for_identity_slugs(
    slugs: &[String],
    target_identity: Option<&str>,
    root: &str,
) -> Option<Snapshot> {
    let current = slugs.first().and_then(|slug| read_newest_snapshot_for_identity(slug, target_identity, root));
    let legacy = target_identity.into_iter().flat_map(|identity| {
        slugs.iter().skip(1).filter_map(move |slug| read_newest_snapshot_for_identity(slug, Some(identity), root))
    });
    current.into_iter().chain(legacy).max_by(|a, b| a.path.cmp(&b.path))
}

/// The project's `reports` settings: `enabled` (default true) saves a report
/// on every write, `commit` (default false) leaves the folder trackable
/// instead of self-ignored. `.impeccable/config.local.json` wins per key.
pub struct ReportSettings {
    pub enabled: bool,
    pub commit: bool,
}

pub fn report_settings(root: &str) -> ReportSettings {
    let mut settings = ReportSettings { enabled: true, commit: false };
    for name in ["config.json", "config.local.json"] {
        let Some(cfg) = crate::util::read_json(&jsp::join(&[root, ".impeccable", name])) else { continue };
        let Some(reports) = cfg.get("reports").and_then(Value::as_object) else { continue };
        if let Some(b) = reports.get("enabled").and_then(Value::as_bool) {
            settings.enabled = b;
        }
        if let Some(b) = reports.get("commit").and_then(Value::as_bool) {
            settings.commit = b;
        }
    }
    settings
}

/// `.impeccable/<kind>/` under the project root.
fn store_dir(root: &str, kind: &str) -> String {
    jsp::join(&[root, ".impeccable", kind])
}

const MAX_REPORT_BYTES: u64 = 64 * 1024;

/// Check the opened handle, not a path that can be swapped after a stat.
/// Temp reports outside the project are allowed; final symlinks and special
/// files are refused. The bounded read also catches growth after metadata().
fn read_report_input(path: &str) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let invalid = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "report input must be a regular file of at most 65536 bytes",
        )
    };
    let before = std::fs::symlink_metadata(path)?;
    if !before.is_file() || before.len() > MAX_REPORT_BYTES {
        return Err(invalid());
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(invalid());
        } // reparse point
    }
    if !meta.is_file() || meta.len() > MAX_REPORT_BYTES {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    file.take(MAX_REPORT_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_REPORT_BYTES {
        return Err(invalid());
    }
    Ok(bytes)
}

/// `write <slug-or-target> <body-file>` for any report kind. Prints the path
/// it wrote, or a `REPORTS OFF:` line when the project turned reports off.
fn write_report(
    kind: &str,
    rest: &[String],
    io: &mut Io,
    cwd: &str,
    env: &Env,
    mut saved: Option<&mut dyn FnMut(SavedReport)>,
) -> i32 {
    // `--meta <file>`: the metadata as a JSON file, so page text (a title, a URL)
    // never has to sit inside a shell command (#1715).
    let mut meta_file = None;
    let mut positional = Vec::new();
    let mut args = rest.iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--meta" => meta_file = Some(args.next().cloned().unwrap_or_default()),
            _ => positional.push(a.clone()),
        }
    }
    let rest = &positional[..];
    let slug_arg = rest.first().map(String::as_str).unwrap_or("");
    let root = storage_root(slug_arg, cwd, env);
    let settings = report_settings(&root);
    if !settings.enabled {
        io.out(&format!("REPORTS OFF: this project turned saved reports off (reports.enabled is false in its .impeccable config), so the {kind} report was not saved. Carry on; nothing else changes.\n"));
        return 0;
    }
    // An audit may cover the whole project (`.`), which has no slug of its
    // own; it is stored as `project`. Critique keeps skipping a root target.
    let slug = coerce_slug(rest.first().map(String::as_str), cwd, &root)
        .or_else(|| (kind == "audit" && rest.get(1).is_some()).then(|| "project".to_string()));
    let body_file = rest.get(1).filter(|s| !s.is_empty());
    let (Some(slug), Some(body_file)) = (slug, body_file) else {
        io.err("usage: write <slug-or-target> <body-file>\n");
        return 1;
    };
    // Both kinds upload, so both read only a small regular file (never a link to one).
    let raw = match read_report_input(body_file) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) => {
            // JS: uncaught exception -> stack trace on stderr, exit 1
            io.err(&format!("{}\n", uncaught(&node_read_error(body_file, &e))));
            return 1;
        }
    };
    let mut parsed_meta: Map<String, Value> = Map::new();
    let from_file = match meta_file.as_deref() {
        Some(path) => match read_report_input(path) {
            Ok(b) => Some(String::from_utf8_lossy(&b).into_owned()),
            Err(e) => {
                io.err(&format!("could not read the metadata file {path}: {e}\n"));
                return 1;
            }
        },
        None => None,
    };
    // The env vars still work for older skill copies.
    let text = from_file.or_else(|| {
        env.get("IMPECCABLE_REPORT_META").or_else(|| env.get("IMPECCABLE_CRITIQUE_META")).filter(|s| !s.is_empty()).cloned()
    });
    if let Some(m) = text {
        if let Ok(Value::Object(o)) = serde_json::from_str::<Value>(&m) {
            parsed_meta = o;
        }
    }
    clean_report_metadata(&mut parsed_meta);
    // JS #660: the helper, not caller metadata, owns the target
    // fingerprint/identity. Drop any caller-supplied copies (preserving
    // the order of the rest) and append the freshly resolved values.
    let mut meta: Map<String, Value> = Map::new();
    for (k, v) in parsed_meta {
        if k != "target_fingerprint" && k != "target_path" && k != "target_identity" {
            meta.insert(k, v);
        }
    }
    if let Some(id) = resolve_target_identity(slug_arg, cwd) {
        meta.insert("target_identity".into(), Value::String(id));
    }
    if let Some(fp) = fingerprint_target(slug_arg, cwd) {
        meta.insert("target_fingerprint".into(), Value::String(fp));
        if let Some(lp) = resolve_local_target_path(slug_arg, cwd) {
            meta.insert("target_path".into(), Value::String(lp));
        }
    }
    let dir = store_dir(&root, kind);
    let _ = std::fs::create_dir_all(&dir);
    // Reports are local runtime output unless the project commits them;
    // `ignore.md` is the one hand-edited, team-shared file here.
    if settings.commit {
        // Opting in after a default write: drop only the rules this helper
        // wrote, so reports become committable and user lines survive.
        impeccable_common::git::release_dir_ignored(&dir, &["*", "!ignore.md"]);
    } else {
        impeccable_common::git::ensure_dir_ignored(&dir, &["*", "!ignore.md"]);
    }
    let timestamp = now_filename_stamp();
    let mut front = meta.clone();
    front.insert("timestamp".into(), Value::String(timestamp.clone()));
    front.insert("slug".into(), Value::String(slug.clone()));
    let contents = format!("{}\n{}\n", serialize_frontmatter(&front), js_trim(&raw));
    // JS #660: exclusive create with a fixed-width collision suffix so a
    // second critique in the same UTC second cannot replace history.
    let mut written: Option<String> = None;
    for collision in 0..=9999u32 {
        let suffix = if collision == 0 { String::new() } else { format!("~{:04}", collision) };
        let file_path = jsp::join(&[&dir, &format!("{}{}__{}.md", timestamp, suffix, slug)]);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&file_path) {
            Ok(mut f) => {
                use std::io::Write;
                let complete = f.write_all(contents.as_bytes()).is_ok();
                if complete {
                    if let Some(callback) = saved.as_mut() {
                        callback(SavedReport {
                            path: file_path.clone(),
                            body: format!("{}\n", js_trim(&raw)),
                            // Keep the original string types: plain numeric target names
                            // are otherwise coerced by the legacy frontmatter parser.
                            meta: front.clone(),
                        });
                    }
                }
                written = Some(file_path);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                io.err(&format!("{}\n", uncaught(&e.to_string())));
                return 1;
            }
        }
    }
    match written {
        Some(fp) => {
            io.out(&format!("{}\n", fp));
            0
        }
        None => {
            io.err(&format!("{}\n", uncaught(&format!("Too many {} snapshots for {} at {}", kind, slug, timestamp))));
            1
        }
    }
}

/// `impeccable audit-storage`: saves audit reports under `.impeccable/audit/`
/// through the same store as critique. Only `slug` and `write`: nothing reads
/// audit history yet.
pub fn run_audit(args: &[String], io: &mut Io) -> i32 {
    run_audit_with_saved(args, io, &mut |_| {})
}

/// Hands only a newly saved audit to the CLI, as `run_with_saved` a critique.
pub fn run_audit_with_saved(args: &[String], io: &mut Io, saved: &mut dyn FnMut(SavedReport)) -> i32 {
    let cwd = io.cwd.to_string_lossy().into_owned();
    let env = io.env.clone();
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match args.first().map(String::as_str).unwrap_or("") {
        "slug" => run(args, io),
        "write" => write_report("audit", rest, io, &cwd, &env, Some(saved)),
        _ => {
            io.err("usage: audit-storage <slug|write> ...\n  slug <target>\n  write <slug-or-target> <body-file>\n");
            1
        }
    }
}

pub fn run(args: &[String], io: &mut Io) -> i32 {
    run_with_saved(args, io, &mut |_| {})
}

/// Hands only a newly saved critique to the CLI, never a read or close.
pub fn run_with_saved(args: &[String], io: &mut Io, saved: &mut dyn FnMut(SavedReport)) -> i32 {
    let cwd = io.cwd.to_string_lossy().into_owned();
    let env = io.env.clone();
    let cmd = args.first().map(String::as_str).unwrap_or("");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match cmd {
        "slug" => {
            let target = rest.first().map(String::as_str).unwrap_or("");
            let root = storage_root(target, &cwd, &env);
            let slug = rest.first().and_then(|v| slug_from_target(Some(&slug_input(v, &cwd)), &root));
            match slug {
                Some(s) => {
                    io.out(&format!("{}\n", s));
                    0
                }
                None => {
                    io.err("no stable slug for input\n");
                    1
                }
            }
        }
        "write" => write_report("critique", rest, io, &cwd, &env, Some(saved)),
        "latest" => {
            let target = rest.first().map(String::as_str).unwrap_or("");
            let format = rest.get(1).map(String::as_str);
            let root = storage_root(target, &cwd, &env);
            let slugs = slug_candidates(rest.first().map(String::as_str), &cwd, &root);
            // JS: format && format !== '--json'  (format truthy = non-empty)
            let bad_format = format.map(|f| !f.is_empty() && f != "--json").unwrap_or(false);
            if slugs.is_empty() || bad_format {
                io.err("usage: latest <slug-or-target> [--json]\n");
                return 1;
            }
            let format_is_json = format == Some("--json");
            let target_fingerprint = fingerprint_target(target, &cwd);
            let target_path = resolve_local_target_path(target, &cwd);
            let target_identity = resolve_target_identity(target, &cwd);
            let ready_slug = is_ready_slug(target);
            let Some(newest_for_slug) =
                read_newest_safe_snapshot_for_slugs(&slugs, target_identity.as_deref(), &root)
            else {
                return 2;
            };
            let mut latest =
                read_newest_snapshot_for_identity_slugs(&slugs, target_identity.as_deref(), &root);
            if latest.is_none() && !ready_slug {
                // Identity-less snapshots are safe only under the new/current
                // collision-resistant slug. A pre-hash slug suffix alone cannot
                // prove which long target owned the historical snapshot.
                latest = slugs.first().and_then(|slug| read_newest_snapshot_for_identity(slug, None, &root));
            }
            let latest = latest.unwrap_or(newest_for_slug);
            if meta_closed(&latest) {
                return 2;
            }
            let recorded_target_identity = snapshot_target_identity(&latest);
            let matching_identity = recorded_target_identity == target_identity;
            if ready_slug && target_path.as_deref().map(exists).unwrap_or(false) && !matching_identity {
                io.err("ambiguous snapshot slug; use an explicit ./path or remove the local name collision\n");
                return 2;
            }
            let concrete_target = !ready_slug || matching_identity;
            if concrete_target && recorded_target_identity.is_some() && !matching_identity {
                return 2;
            }
            let concrete_local_target = concrete_target && target_path.is_some();
            if concrete_local_target {
                let recorded_fp = match latest.meta.get("target_fingerprint") {
                    Some(Value::String(s)) => Some(s.clone()),
                    _ => None,
                };
                // JS strict `!==`: equal only when both are the same string;
                // undefined/null on either side always differ.
                let differ = !matches!((&recorded_fp, &target_fingerprint), (Some(a), Some(b)) if a == b);
                if differ {
                    return match close_snapshot(&latest.path, &cwd, &root) {
                        Err(e) => {
                            io.err(&format!("{}\n", uncaught(&e)));
                            1
                        }
                        _ => 2,
                    };
                }
            }
            if format_is_json {
                let mut m = Map::new();
                m.insert("snapshot_file".into(), Value::String(jsp::basename(&latest.path)));
                m.insert("body".into(), Value::String(latest.body.clone()));
                io.out(&format!("{}\n", json_pretty(&Value::Object(m))));
            } else {
                io.out(&latest.body);
            }
            0
        }
        "close" => {
            let slug_arg = rest.first().map(String::as_str).unwrap_or("");
            let snapshot_file = rest.get(1).map(String::as_str);
            let root = storage_root(slug_arg, &cwd, &env);
            let slugs = slug_candidates(rest.first().map(String::as_str), &cwd, &root);
            let snapshot_file_ok = snapshot_file.map(|s| !s.is_empty()).unwrap_or(false);
            if slugs.is_empty() || !snapshot_file_ok || rest.len() > 2 {
                io.err("usage: close <resolved-target> <snapshot-file>\n");
                return 1;
            }
            let snapshot_file = snapshot_file.unwrap();
            if jsp::basename(snapshot_file) != snapshot_file
                || !is_snapshot_name(snapshot_file)
                || !slugs.iter().any(|slug| snapshot_file.ends_with(&format!("__{}.md", slug)))
            {
                return 2;
            }
            let snapshot_path = jsp::join(&[&get_critique_dir(&root), snapshot_file]);
            let md = match std::fs::symlink_metadata(&snapshot_path) {
                Ok(m) => m,
                Err(_) => return 2,
            };
            if !md.is_file() {
                return 2;
            }
            let Some(snapshot) = read_snapshot_at(&snapshot_path) else {
                return 2;
            };
            // JS #660: a slug + filename does not prove ownership; require the
            // resolved target to match a modern snapshot's recorded identity.
            let recorded_target_identity = snapshot_target_identity(&snapshot);
            let legacy_match = slugs.iter().skip(1).any(|slug| snapshot_file.ends_with(&format!("__{}.md", slug)));
            if legacy_match && recorded_target_identity.is_none() {
                return 2;
            }
            if let Some(rid) = &recorded_target_identity {
                if Some(rid.clone()) != resolve_target_identity(slug_arg, &cwd) {
                    return 2;
                }
            }
            match close_snapshot(snapshot_file, &cwd, &root) {
                Err(e) => {
                    io.err(&format!("{}\n", uncaught(&e)));
                    1
                }
                Ok(None) => 2,
                Ok(Some(p)) => {
                    io.out(&format!("{}\n", p));
                    0
                }
            }
        }
        "trend" => {
            let target = rest.first().map(String::as_str).unwrap_or("");
            let root = storage_root(target, &cwd, &env);
            let mut slugs = slug_candidates(rest.first().map(String::as_str), &cwd, &root);
            if slugs.is_empty() {
                slugs.push("null".to_string());
            }
            let limit: f64 = match rest.get(1).filter(|s| !s.is_empty()) {
                Some(l) => js_number(l),
                None => 5.0,
            };
            let target_identity = resolve_target_identity(target, &cwd);
            let mut all: Vec<String> = slugs
                .first()
                .into_iter()
                .flat_map(|slug| list_snapshots(&format!("__{}.md", slug), &root))
                .collect();
            for legacy in slugs.iter().skip(1) {
                all.extend(
                    list_snapshots(&format!("__{}.md", legacy), &root)
                        .into_iter()
                        .filter(|path| {
                            read_snapshot_at(path)
                                .and_then(|snapshot| snapshot_target_identity(&snapshot))
                                .as_deref()
                                == target_identity.as_deref()
                        }),
                );
            }
            all.sort();
            let slice = js_slice_last(&all, limit);
            let rows: Vec<Value> = slice
                .iter()
                .map(|f| Value::Object(parse_frontmatter(&safe_read(f).unwrap_or_default())))
                .collect();
            io.out(&format!("{}\n", json_pretty(&Value::Array(rows))));
            0
        }
        _ => {
            io.err("usage: impeccable critique-storage <slug|write|latest|trend|close> [args]\n");
            1
        }
    }
}

/// `Number(str)`
pub fn js_number(s: &str) -> f64 {
    let t = js_trim(s);
    if t.is_empty() {
        return 0.0;
    }
    if t == "Infinity" || t == "+Infinity" {
        return f64::INFINITY;
    }
    if t == "-Infinity" {
        return f64::NEG_INFINITY;
    }
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return i64::from_str_radix(h, 16).map(|v| v as f64).unwrap_or(f64::NAN);
    }
    // Reject things Rust accepts but JS doesn't (e.g. "nan", "inf")
    if t.chars().any(|c| c.is_ascii_alphabetic() && c != 'e' && c != 'E') {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// `arr.slice(-limit)` for a JS number limit.
fn js_slice_last(all: &[String], limit: f64) -> Vec<String> {
    let n = all.len() as f64;
    // slice(-limit): start = max(n - limit, 0) when limit finite; NaN -> 0 -> whole array
    let start = if limit.is_nan() {
        0.0
    } else {
        let s = -limit;
        let s = s.trunc();
        if s < 0.0 {
            (n + s).max(0.0)
        } else {
            s.min(n)
        }
    };
    all[start as usize..].to_vec()
}

fn uncaught(msg: &str) -> String {
    format!("Error: {}", msg)
}

/// `String(v)` for a JSON value (used where JS coerces sidecar fields).
pub fn js_string_value(v: &Value) -> String {
    js_string_of(v)
}

#[cfg(test)]
mod tests_660 {
    use super::*;
    use impeccable_common::Io;
    use std::collections::HashMap;
    use std::path::PathBuf;

    static TMP_SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    fn tmp() -> String {
        let base = std::env::temp_dir().join(format!(
            "impeccable-critique-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(),
            // A per-process counter: Windows' clock is coarse enough that two
            // parallel tests can share a nanosecond stamp and then delete each
            // other's directories.
            TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&base).unwrap();
        // Like Node's `realpathSync`: no `\\?\` verbatim prefix on Windows,
        // so paths the verb joins with `/` resolve under this root.
        let real = std::fs::canonicalize(&base).unwrap().to_string_lossy().into_owned();
        real.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(real)
    }

    fn run_capture(cwd: &str, args: &[&str]) -> (i32, String, String) {
        let (mut io, cap) = Io::captured("", PathBuf::from(cwd), HashMap::new());
        let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let code = run(&owned, &mut io);
        let out = String::from_utf8_lossy(&cap.stdout.borrow()).into_owned();
        let err = String::from_utf8_lossy(&cap.stderr.borrow()).into_owned();
        (code, out, err)
    }

    #[test]
    fn snapshot_name_accepts_collision_suffix() {
        assert!(is_snapshot_name("2026-05-12T18-30-00Z__slug.md"));
        assert!(is_snapshot_name("2026-05-12T18-30-00Z~0001__slug.md"));
        // three-digit suffix is not the fixed width \d{4}
        assert!(!is_snapshot_name("2026-05-12T18-30-00Z~001__slug.md"));
        assert!(!is_snapshot_name("2026-05-12T18-30-00Z__slug.txt"));
        assert!(!is_snapshot_name("2026-05-12T18-30-00Z__.md"));
    }

    #[test]
    fn target_identity_file_url_and_trailing_slash() {
        let cwd = "/work";
        // The file identity is the platform's resolved path (Node `path.resolve`
        // semantics through `jsp`), so it carries the host's separators.
        let expected_file = format!("file:{}", jsp::resolve(cwd, &["src/App.tsx"]));
        assert_eq!(resolve_target_identity("src/App.tsx", cwd), Some(expected_file));
        assert_eq!(resolve_target_identity("http://example.com/pricing/", cwd), Some("url:http://example.com/pricing".to_string()));
        assert_eq!(resolve_target_identity("http://example.com", cwd), Some("url:http://example.com/".to_string()));
        assert_eq!(resolve_target_identity("", cwd), None);
    }

    #[test]
    fn ready_slug_shape() {
        assert!(is_ready_slug("foo-bar"));
        assert!(!is_ready_slug("src/App.tsx"));
        assert!(!is_ready_slug(""));
    }

    #[test]
    fn insert_closed_flag_only_with_frontmatter() {
        let with = "---\nslug: x\n---\nbody\n";
        assert!(insert_closed_flag(with).contains("closed: true\n---"));
        let without = "no frontmatter here\n";
        assert_eq!(insert_closed_flag(without), without);
    }

    #[test]
    fn close_verb_round_trip_and_ownership() {
        let cwd = tmp();
        let dir = jsp::join(&[&cwd, ".impeccable", "critique"]);
        std::fs::create_dir_all(&dir).unwrap();
        let name = "2026-05-12T18-30-00Z__app-tsx.md";
        // The identity exactly as the verb resolves it for this target from this
        // cwd, so the test holds on every platform's path semantics.
        let identity = resolve_target_identity("App.tsx", &cwd).unwrap();
        // Frontmatter values are JSON scalars (`parse_frontmatter` reads them
        // with serde_json), so the identity is JSON-quoted: a Windows path's
        // backslashes must be escaped or the value fails to parse.
        let body = format!(
            "---\ntarget_identity: {}\nslug: app-tsx\n---\n# Critique\n",
            serde_json::to_string(&identity).unwrap()
        );
        std::fs::write(jsp::join(&[&dir, name]), &body).unwrap();

        // Wrong target identity: refused (exit 2), snapshot untouched.
        let (code, _, _) = run_capture(&cwd, &["close", "Other.tsx", name]);
        assert_eq!(code, 2);
        assert!(!std::fs::read_to_string(jsp::join(&[&dir, name])).unwrap().contains("closed: true"));

        // Correct target: closes, prints the path, marks the file.
        let (code, out, _) = run_capture(&cwd, &["close", "App.tsx", name]);
        assert_eq!(code, 0);
        assert!(out.trim_end().ends_with(name));
        assert!(std::fs::read_to_string(jsp::join(&[&dir, name])).unwrap().contains("closed: true"));

        // Second close is a silent no-op (already closed) -> exit 2.
        let (code, _, _) = run_capture(&cwd, &["close", "App.tsx", name]);
        assert_eq!(code, 2);

        // latest on a closed snapshot -> exit 2.
        let (code, _, _) = run_capture(&cwd, &["latest", "App.tsx"]);
        assert_eq!(code, 2);

        let _ = std::fs::remove_dir_all(&cwd);
    }

    // Catches (Greptile on #1978) an element snapshot, `book.html#.reserve`, closed by the very next `latest`: its target
    // was fingerprinted as a file named with the selector, which never exists.
    #[test]
    fn an_element_target_stays_open_until_its_file_changes() {
        let cwd = tmp();
        let page = jsp::join(&[&cwd, "book.html"]);
        std::fs::write(&page, "<section class=\"reserve\"></section>").unwrap();
        let body = jsp::join(&[&cwd, "body.md"]);
        std::fs::write(&body, "# Critique\n").unwrap();
        assert_eq!(run_capture(&cwd, &["write", "book.html#.reserve", &body]).0, 0);
        assert_eq!(run_capture(&cwd, &["latest", "book.html#.reserve"]).0, 0, "open after writing");
        assert_eq!(run_capture(&cwd, &["latest", "book.html#.reserve"]).0, 0, "still open");
        // Its own trend: the page's target has no snapshot.
        assert_eq!(run_capture(&cwd, &["latest", "book.html"]).0, 2);
        // An edit to the file closes it, as for a page.
        std::fs::write(&page, "<section class=\"reserve\">changed</section>").unwrap();
        assert_eq!(run_capture(&cwd, &["latest", "book.html#.reserve"]).0, 2);
        let _ = std::fs::remove_dir_all(&cwd);
    }

    #[test]
    fn write_keeps_snapshots_out_of_git_but_not_ignore_md() {
        let cwd = tmp();
        let body = jsp::join(&[&cwd, "body.md"]);
        std::fs::write(&body, "# Critique\n").unwrap();
        assert_eq!(run_capture(&cwd, &["write", "demo", &body]).0, 0);
        let ignore = jsp::join(&[&cwd, ".impeccable", "critique", ".gitignore"]);
        let expected = format!("{}\n*\n!ignore.md\n", impeccable_common::git::RUNTIME_IGNORE_HEADER);
        assert_eq!(std::fs::read_to_string(&ignore).unwrap(), expected);
        assert_eq!(run_capture(&cwd, &["write", "demo", &body]).0, 0);
        assert_eq!(std::fs::read_to_string(&ignore).unwrap(), expected, "idempotent");
        let _ = std::fs::remove_dir_all(&cwd);
    }

    #[test]
    fn latest_json_emits_snapshot_file_and_body() {
        let cwd = tmp();
        let dir = jsp::join(&[&cwd, ".impeccable", "critique"]);
        std::fs::create_dir_all(&dir).unwrap();
        // A URL-target snapshot: no local fingerprint, so latest stays current.
        let name = "2026-05-12T18-30-00Z__example-com-pricing.md";
        let body = "---\ntarget_identity: \"url:http://example.com/pricing\"\nslug: example-com-pricing\n---\n# Critique\n";
        std::fs::write(jsp::join(&[&dir, name]), body).unwrap();
        let (code, out, _) = run_capture(&cwd, &["latest", "http://example.com/pricing", "--json"]);
        assert_eq!(code, 0);
        assert!(out.contains("\"snapshot_file\": \"2026-05-12T18-30-00Z__example-com-pricing.md\""));
        assert!(out.contains("\"body\":"));
        let _ = std::fs::remove_dir_all(&cwd);
    }

    #[test]
    fn explicit_long_targets_find_and_close_pre_hash_snapshots() {
        let cwd = tmp();
        let dir = jsp::join(&[&cwd, ".impeccable", "critique"]);
        std::fs::create_dir_all(&dir).unwrap();
        let target = "https://example.com/a-very-long-directory-structure-with-many-segments/component-name";
        let legacy_slug = legacy_slug_from_target(Some(target), &cwd).unwrap();
        assert_ne!(legacy_slug, slug_from_target(Some(target), &cwd).unwrap());
        let name = format!("2026-05-12T18-30-00Z__{legacy_slug}.md");
        let identity = resolve_target_identity(target, &cwd).unwrap();
        let body = format!(
            "---\ntarget_identity: {}\nslug: {}\n---\n# Legacy critique\n",
            serde_json::to_string(&identity).unwrap(),
            legacy_slug
        );
        std::fs::write(jsp::join(&[&dir, &name]), body).unwrap();

        let (code, out, _) = run_capture(&cwd, &["latest", target, "--json"]);
        assert_eq!(code, 0);
        assert!(out.contains(&name));

        let (code, out, _) = run_capture(&cwd, &["trend", target, "5"]);
        assert_eq!(code, 0);
        assert!(out.contains(&legacy_slug));

        let (code, _, _) = run_capture(&cwd, &["close", target, &name]);
        assert_eq!(code, 0);
        assert!(std::fs::read_to_string(jsp::join(&[&dir, &name])).unwrap().contains("closed: true"));

        let _ = std::fs::remove_dir_all(&cwd);
    }

    #[test]
    fn pre_hash_slug_collisions_require_matching_identity() {
        let cwd = tmp();
        let dir = jsp::join(&[&cwd, ".impeccable", "critique"]);
        std::fs::create_dir_all(&dir).unwrap();
        let target = "https://example.com/first-prefix-that-is-long-enough/a-very-long-shared-tail/component-name";
        let collision = "https://example.com/second-prefix-that-is-long-enough/a-very-long-shared-tail/component-name";
        let legacy_slug = legacy_slug_from_target(Some(target), &cwd).unwrap();
        assert_eq!(legacy_slug, legacy_slug_from_target(Some(collision), &cwd).unwrap());
        assert_ne!(slug_from_target(Some(target), &cwd), slug_from_target(Some(collision), &cwd));

        let unidentified_name = format!("2026-05-12T18-30-00Z__{legacy_slug}.md");
        let unidentified_body = format!("---\nslug: {legacy_slug}\n---\n# Ambiguous legacy critique\n");
        std::fs::write(jsp::join(&[&dir, &unidentified_name]), unidentified_body).unwrap();

        assert_eq!(run_capture(&cwd, &["latest", target]).0, 2);
        assert_eq!(run_capture(&cwd, &["latest", collision]).0, 2);
        assert_eq!(run_capture(&cwd, &["trend", target, "5"]).1.trim(), "[]");
        assert_eq!(run_capture(&cwd, &["close", target, &unidentified_name]).0, 2);
        let (code, out, _) = run_capture(&cwd, &["latest", &legacy_slug]);
        assert_eq!(code, 0);
        assert!(out.contains("# Ambiguous legacy critique"));
        assert!(run_capture(&cwd, &["trend", &legacy_slug, "5"]).1.contains(&legacy_slug));
        assert_eq!(run_capture(&cwd, &["close", &legacy_slug, &unidentified_name]).0, 0);

        let identified_name = format!("2026-05-12T18-31-00Z__{legacy_slug}.md");
        let identity = resolve_target_identity(target, &cwd).unwrap();
        let identified_body = format!(
            "---\ntarget_identity: {}\nslug: {}\n---\n# Identified legacy critique\n",
            serde_json::to_string(&identity).unwrap(),
            legacy_slug
        );
        std::fs::write(jsp::join(&[&dir, &identified_name]), identified_body).unwrap();

        assert_eq!(run_capture(&cwd, &["latest", target]).0, 0);
        assert_eq!(run_capture(&cwd, &["latest", collision]).0, 2);
        assert!(run_capture(&cwd, &["trend", target, "5"]).1.contains("target_identity"));
        assert_eq!(run_capture(&cwd, &["trend", collision, "5"]).1.trim(), "[]");
        assert_eq!(run_capture(&cwd, &["close", collision, &identified_name]).0, 2);
        assert_eq!(run_capture(&cwd, &["close", target, &identified_name]).0, 0);

        let _ = std::fs::remove_dir_all(&cwd);
    }

    #[test]
    fn snapshots_follow_the_target_project_not_cwd() {
        // #1598: a critique run from projB about a file in projA lands in projA.
        let root = tmp();
        let site = jsp::join(&[&root, "projA", "site"]);
        let proj_b = jsp::join(&[&root, "projB"]);
        std::fs::create_dir_all(&site).unwrap();
        std::fs::create_dir_all(&proj_b).unwrap();
        std::fs::write(jsp::join(&[&site, "index.html"]), "<!doctype html><p>x</p>\n").unwrap();
        let body = jsp::join(&[&proj_b, "b.md"]);
        std::fs::write(&body, "# Critique\n").unwrap();
        let target = "../projA/site/index.html";
        let (code, out, _) = run_capture(&proj_b, &["write", target, &body]);
        assert_eq!(code, 0);
        assert!(out.trim_end().starts_with(&jsp::join(&[&site, ".impeccable", "critique"])), "{out}");
        assert!(!exists(&jsp::join(&[&proj_b, ".impeccable"])));
        assert_eq!(run_capture(&proj_b, &["latest", target, "--json"]).0, 0);
        let name = jsp::basename(out.trim_end());
        assert_eq!(run_capture(&proj_b, &["close", target, &name]).0, 0);
        let rows: Value = serde_json::from_str(&run_capture(&proj_b, &["trend", target]).1).unwrap();
        assert_eq!(rows.as_array().unwrap().len(), 1);

        // The slug is relative to that project, so a lookup from inside it
        // finds a report written from the sibling repo.
        let proj_a = jsp::join(&[&root, "projA"]);
        std::fs::create_dir_all(jsp::join(&[&proj_a, ".git"])).unwrap();
        std::fs::create_dir_all(jsp::join(&[&proj_a, "src"])).unwrap();
        std::fs::write(jsp::join(&[&proj_a, "src", "App.tsx"]), "x\n").unwrap();
        let (code, out, _) = run_capture(&proj_b, &["write", "../projA/src/App.tsx", &body]);
        assert_eq!(code, 0);
        assert!(out.trim_end().ends_with("__src-app-tsx.md"), "{out}");
        assert_eq!(run_capture(&proj_a, &["latest", "src/App.tsx"]).0, 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cwd_relative_snapshots_from_before_1598_stay_visible() {
        // A workspace subdir once saved `App.tsx` as `__app-tsx.md` in the
        // workspace store; the root-relative key is now `src-app-tsx`.
        let root = tmp();
        let web = jsp::join(&[&root, "apps", "web"]);
        let src = jsp::join(&[&web, "src"]);
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(jsp::join(&[&root, "package.json"]), r#"{"workspaces":["apps/*"]}"#).unwrap();
        std::fs::write(jsp::join(&[&web, "package.json"]), r#"{"name":"web"}"#).unwrap();
        std::fs::write(jsp::join(&[&src, "App.tsx"]), "x\n").unwrap();
        let dir = jsp::join(&[&web, ".impeccable", "critique"]);
        std::fs::create_dir_all(&dir).unwrap();
        let name = "2026-05-12T18-30-00Z__app-tsx.md";
        let identity = resolve_target_identity("App.tsx", &src).unwrap();
        let fingerprint = fingerprint_target("App.tsx", &src).unwrap();
        let old = format!(
            "---\ntarget_identity: {}\ntarget_fingerprint: {}\nslug: app-tsx\n---\n# Old\n",
            serde_json::to_string(&identity).unwrap(),
            serde_json::to_string(&fingerprint).unwrap()
        );
        std::fs::write(jsp::join(&[&dir, name]), old).unwrap();
        let (code, out, _) = run_capture(&src, &["latest", "App.tsx"]);
        assert_eq!(code, 0);
        assert!(out.contains("# Old"), "{out}");
        let rows: Value = serde_json::from_str(&run_capture(&src, &["trend", "App.tsx"]).1).unwrap();
        assert_eq!(rows.as_array().unwrap().len(), 1);
        // Another file with the same key never claims it.
        std::fs::write(jsp::join(&[&web, "App.tsx"]), "y\n").unwrap();
        assert_eq!(run_capture(&web, &["latest", "App.tsx"]).0, 2);
        assert_eq!(run_capture(&src, &["close", "App.tsx", name]).0, 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn monorepo_root_reads_newest_snapshot_across_workspace_stores() {
        let root = tmp();
        std::fs::write(jsp::join(&[&root, "package.json"]), r#"{"workspaces":["apps/*"]}"#).unwrap();
        let mut files = Vec::new();
        for (app, stamp) in [("web", "2026-05-12T18-30-00Z"), ("admin", "2026-05-13T09-00-00Z")] {
            let ws = jsp::join(&[&root, "apps", app]);
            let dir = jsp::join(&[&ws, ".impeccable", "critique"]);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(jsp::join(&[&ws, "package.json"]), format!(r#"{{"name":"{app}"}}"#)).unwrap();
            let file = jsp::join(&[&dir, &format!("{stamp}__src-app-tsx.md")]);
            std::fs::write(&file, format!("---\nslug: src-app-tsx\n---\n# {app}\n")).unwrap();
            files.push((ws, file));
        }
        let env = HashMap::new();
        assert_eq!(read_latest_snapshot_across_targets(&root, &env).unwrap().path, files[1].1);
        assert_eq!(read_latest_snapshot_across_targets(&files[0].0, &env).unwrap().path, files[0].1);
        // A newer closed report of the same target in another store ends that stream.
        let id = "target_identity: \"url:https://x.test/\"\n";
        let admin = std::fs::read_to_string(&files[1].1).unwrap().replacen("---\n", &format!("---\n{id}"), 1);
        std::fs::write(&files[1].1, admin).unwrap();
        let root_dir = jsp::join(&[&root, ".impeccable", "critique"]);
        std::fs::create_dir_all(&root_dir).unwrap();
        let closed = format!("---\n{id}slug: x\nclosed: true\n---\n");
        std::fs::write(jsp::join(&[&root_dir, "2026-05-14T00-00-00Z__x.md"]), closed).unwrap();
        assert_eq!(read_latest_snapshot_across_targets(&root, &env).unwrap().path, files[0].1);
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod tests_reports {
    use super::*;
    use impeccable_common::Io;
    use std::collections::HashMap;
    use std::path::PathBuf;

    #[test]
    fn page_text_reaches_a_report_only_through_a_metadata_file() {
        // Catches (#1715): the skill put the page title and URL in a single-quoted
        // shell literal, so a hostile title could break out into the shell, and the
        // full URL, token and all, was stored and synced.
        let cwd = tmp();
        let body = jsp::join(&[&cwd, "body.md"]);
        std::fs::write(&body, "# Critique\n").unwrap();
        let hostile = "L'audit $(touch pwned) `id` '; rm -rf ~ #";
        let meta = jsp::join(&[&cwd, "meta.json"]);
        std::fs::write(
            &meta,
            serde_json::json!({
                "target": "Pricing", "title": hostile,
                "url": "https://preview.example.com/p/x?token=SECRET123#frag",
                "total_score": 20, "max_score": 40, "p0_count": 0, "p1_count": 1,
            })
            .to_string(),
        )
        .unwrap();
        for (runner, kind) in [(run as fn(&[String], &mut Io) -> i32, "critique"), (run_audit, "audit")] {
            let (code, out, err) = call(runner, &cwd, &["write", "demo", &body, "--meta", &meta]);
            assert_eq!(code, 0, "{kind}: {err}");
            let saved = std::fs::read_to_string(out.lines().next().unwrap().trim()).unwrap();
            assert!(!saved.contains("SECRET123") && !saved.contains("frag"), "{kind}: {saved}");
            let front = parse_frontmatter(&saved);
            assert_eq!(front["title"], hostile, "{kind}");
            assert_eq!(front["url"], "https://preview.example.com/p/x", "{kind}");
        }
        assert!(!std::path::Path::new(&jsp::join(&[&cwd, "pwned"])).exists());
        // #1731 review: the person's own phrasing can be that URL too, in `target` and as the target named.
        let secret = "https://preview.example.com/p/x?token=SECRET123#frag";
        std::fs::write(&meta, serde_json::json!({ "target": secret, "url": secret, "total_score": 20, "max_score": 40 }).to_string()).unwrap();
        let (code, out, err) = call(run, &cwd, &["write", secret, &body, "--meta", &meta]);
        assert_eq!(code, 0, "{err}");
        let path = out.lines().next().unwrap().trim().to_string();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!format!("{path}{saved}").contains("SECRET123") && !format!("{path}{saved}").contains("frag"), "{path}\n{saved}");
        assert_eq!(parse_frontmatter(&saved)["target"], "https://preview.example.com/p/x");
        let _ = std::fs::remove_dir_all(&cwd);
    }

    #[test]
    fn optional_metadata_round_trips_through_frontmatter() {
        let mut meta = serde_json::json!({
            "title": "  00404\u{e0001} ",
            "heuristics": [{"n":1,"score":0},{"n":10,"score":4},{"n":2,"score":-1}],
            "p2_count": 0, "p3_count": 100
        }).as_object().unwrap().clone();
        clean_report_metadata(&mut meta);
        assert_eq!(meta["title"], "00404");
        assert_eq!(meta["heuristics"], serde_json::json!([{"n":1,"score":0},{"n":10,"score":4}]));
        assert_eq!(parse_frontmatter(&serialize_frontmatter(&meta)), meta);
    }

    static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    fn tmp() -> String {
        let base = std::env::temp_dir().join(format!(
            "impeccable-reports-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join(".git")).unwrap();
        let real = std::fs::canonicalize(&base).unwrap().to_string_lossy().into_owned();
        real.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(real)
    }

    fn call(f: fn(&[String], &mut Io) -> i32, cwd: &str, args: &[&str]) -> (i32, String, String) {
        let (mut io, cap) = Io::captured("", PathBuf::from(cwd), HashMap::new());
        let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let code = f(&owned, &mut io);
        let out = String::from_utf8_lossy(&cap.stdout.borrow()).into_owned();
        let err = String::from_utf8_lossy(&cap.stderr.borrow()).into_owned();
        (code, out, err)
    }

    fn body(cwd: &str) -> String {
        let p = format!("{cwd}/body.md");
        std::fs::write(&p, "# Audit\n\nScore 14/20.\n").unwrap();
        p
    }

    #[test]
    fn audit_reports_are_saved_and_kept_out_of_git() {
        let cwd = tmp();
        let (code, out, err) = call(run_audit, &cwd, &["write", "src/App.tsx", &body(&cwd)]);
        assert_eq!(code, 0, "{err}");
        let path = out.trim();
        // Windows joins with `\`; compare in one spelling.
        let norm = path.replace('\\', "/");
        assert!(norm.starts_with(&format!("{}/.impeccable/audit/", cwd.replace('\\', "/"))) && norm.ends_with("__src-app-tsx.md"), "{path}");
        assert!(std::fs::read_to_string(path).unwrap().contains("Score 14/20."));
        let ignore = std::fs::read_to_string(format!("{cwd}/.impeccable/audit/.gitignore")).unwrap();
        assert!(ignore.lines().any(|l| l == "*"), "{ignore}");
    }

    #[test]
    fn critique_snapshots_are_kept_out_of_git_too() {
        let cwd = tmp();
        let (code, _, err) = call(run, &cwd, &["write", "src/App.tsx", &body(&cwd)]);
        assert_eq!(code, 0, "{err}");
        assert!(std::fs::read_to_string(format!("{cwd}/.impeccable/critique/.gitignore")).unwrap().contains('*'));
    }

    #[test]
    fn reports_off_saves_nothing() {
        let cwd = tmp();
        std::fs::create_dir_all(format!("{cwd}/.impeccable")).unwrap();
        std::fs::write(format!("{cwd}/.impeccable/config.json"), r#"{"reports":{"enabled":false}}"#).unwrap();
        for f in [run_audit as fn(&[String], &mut Io) -> i32, run] {
            let (code, out, _) = call(f, &cwd, &["write", "src/App.tsx", &body(&cwd)]);
            assert_eq!(code, 0);
            assert!(out.starts_with("REPORTS OFF:"), "{out}");
        }
        assert!(!std::path::Path::new(&format!("{cwd}/.impeccable/audit")).exists());
        assert!(!std::path::Path::new(&format!("{cwd}/.impeccable/critique")).exists());
    }

    #[test]
    fn a_local_config_overrides_the_shared_one() {
        let cwd = tmp();
        std::fs::create_dir_all(format!("{cwd}/.impeccable")).unwrap();
        std::fs::write(format!("{cwd}/.impeccable/config.json"), r#"{"reports":{"enabled":false}}"#).unwrap();
        std::fs::write(format!("{cwd}/.impeccable/config.local.json"), r#"{"reports":{"enabled":true}}"#).unwrap();
        let (_, out, _) = call(run_audit, &cwd, &["write", "x", &body(&cwd)]);
        assert!(out.replace('\\', "/").contains("/.impeccable/audit/"), "{out}");
    }

    #[test]
    fn committed_reports_skip_the_ignore_file() {
        let cwd = tmp();
        std::fs::create_dir_all(format!("{cwd}/.impeccable")).unwrap();
        std::fs::write(format!("{cwd}/.impeccable/config.json"), r#"{"reports":{"commit":true}}"#).unwrap();
        let (code, _, _) = call(run_audit, &cwd, &["write", "x", &body(&cwd)]);
        assert_eq!(code, 0);
        assert!(!std::path::Path::new(&format!("{cwd}/.impeccable/audit/.gitignore")).exists());
    }

    #[test]
    fn opting_in_to_commit_lifts_the_helper_ignore_rules() {
        let cwd = tmp();
        call(run_audit, &cwd, &["write", "x", &body(&cwd)]);
        let ignore = format!("{cwd}/.impeccable/audit/.gitignore");
        let mut text = std::fs::read_to_string(&ignore).unwrap();
        text.push_str("scratch.txt\n");
        std::fs::write(&ignore, text).unwrap();
        std::fs::write(format!("{cwd}/.impeccable/config.json"), r#"{"reports":{"commit":true}}"#).unwrap();
        call(run_audit, &cwd, &["write", "x", &body(&cwd)]);
        let after = std::fs::read_to_string(&ignore).unwrap();
        assert!(!after.lines().any(|l| l == "*" || l == "!ignore.md"), "{after}");
        assert!(after.lines().any(|l| l == "scratch.txt"), "user lines stay: {after}");
    }

    #[test]
    fn opting_in_removes_an_ignore_file_that_held_only_helper_rules() {
        let cwd = tmp();
        call(run_audit, &cwd, &["write", "x", &body(&cwd)]);
        std::fs::write(format!("{cwd}/.impeccable/config.json"), r#"{"reports":{"commit":true}}"#).unwrap();
        call(run_audit, &cwd, &["write", "x", &body(&cwd)]);
        assert!(!std::path::Path::new(&format!("{cwd}/.impeccable/audit/.gitignore")).exists());
    }

    #[test]
    fn a_project_wide_audit_is_saved_as_project() {
        let cwd = tmp();
        let (code, out, err) = call(run_audit, &cwd, &["write", ".", &body(&cwd)]);
        assert_eq!(code, 0, "{err}");
        assert!(out.trim().ends_with("__project.md"), "{out}");
    }

    #[test]
    fn audit_storage_takes_only_slug_and_write() {
        let cwd = tmp();
        let (code, _, err) = call(run_audit, &cwd, &["trend", "x"]);
        assert_eq!(code, 1);
        assert!(err.contains("usage: audit-storage"), "{err}");
    }
}
