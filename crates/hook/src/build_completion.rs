//! Completion feedback for a build explicitly owned by this native session.
use crate::hook_lib::{Cache, Runtime, ENVELOPE_PREFIX, ensure_session, persist_cache};
use impeccable_comp_verbs::completion;
use serde_json::{json, Value};
use std::path::Path;

fn literal_session_id(session: &str) -> bool {
    !session.is_empty() && session.len() <= 200
        && session.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-:.".contains(&b))
}

/// Gemini supplies identity to hooks, but not ordinary shell tool processes.
/// Its native BeforeTool argument transform carries that metadata into the
/// POSIX shell without adding model instructions or changing the command body.
/// Only `build-phase` reads IMPECCABLE_SESSION_ID (start records the owner,
/// completion scopes the report), so every other command passes through
/// untouched: a prefix would change its first word for Gemini's allowlist and
/// coreTools policy. This runs before every shell call, so it is string checks
/// only. Windows shell semantics require a separate transport; decline there.
pub fn gemini_shell_identity(rt: &Runtime, event: &serde_json::Map<String, Value>) -> Option<String> {
    if rt.win32 || event.get("tool_name")?.as_str()? != "run_shell_command" { return None; }
    let command = event.get("tool_input")?.get("command")?.as_str()?;
    if !command.contains("build-phase") || command.contains("--session-id") { return None; }
    let session = event.get("session_id")?.as_str()?;
    if !literal_session_id(session) { return None; }
    let prefix = format!("export IMPECCABLE_SESSION_ID='{session}'\n");
    if command.starts_with(&prefix) { return None; }
    Some(json!({"hookSpecificOutput":{"tool_input":{"command":format!("{prefix}{command}")}}}).to_string())
}

pub fn reminder(rt: &Runtime, cwd: &str, session: &str, active: bool, cache: &mut Cache) -> Option<String> {
    if session == "unknown" || session.is_empty() { return None; }
    // A continuation this hook started itself (findings shown over a recorded
    // ship) is ours to follow up once: the fixes it asked for changed the build.
    // The marker grants that one continuation and is spent on the first active
    // Stop, so a later continuation another hook starts is never taken over.
    let marker = if active {
        let taken = ensure_session(cache, session).remove(FINDINGS_AFTER_FINISH);
        if taken.is_some() && !persist_cache(rt, cwd, cache) { return None; }
        taken.and_then(|v| v.as_str().map(String::from))
    } else { None };
    let root = Path::new(cwd);
    let state: Value = serde_json::from_str(&std::fs::read_to_string(root.join(".impeccable/build/state.json")).ok()?).ok()?;
    let report = completion::report(root, Some(&state), Some(session));
    if report["canContinue"] != true { return None; }
    let build = state.get("startedAt")?.as_str()?;
    let artifact = state.get("artifact")?.as_str()?;
    let key = format!("{build}:{artifact}");
    // Every bound file, not only the entry: a stylesheet-only edit is new work too.
    let current_hash = completion::bound_fingerprint(root, &state)?;
    let old = ensure_session(cache, session).get("buildCompletionNotice").cloned().unwrap_or(Value::Null);
    let same_build = old["build"] == key;
    let count = if same_build { old["count"].as_u64().unwrap_or(0) } else { 0 };
    // Do not take over a continuation issued by another Stop hook. On a new
    // turn, unchanged old work must not consume another reminder either.
    let ours = marker.as_deref() == Some(key.as_str());
    if count >= 3 || (active && count == 0 && !ours)
        || (!active && same_build && old["boundSha256"] == current_hash) { return None; }
    ensure_session(cache, session).insert("buildCompletionNotice".into(), json!({
        "build":key, "count":count+1, "boundSha256":current_hash
    }));
    // Never emit an unbounded continuation if the counter cannot be saved.
    if !persist_cache(rt, cwd, cache) { return None; }
    let open = report["openPhases"].as_array()?.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
    if report["status"] == "changed-after-finish" {
        let changed = report["changedSinceFinish"].as_array().into_iter().flatten().filter_map(Value::as_str).take(6).collect::<Vec<_>>().join(", ");
        let changed = if changed.is_empty() { String::new() } else { format!(" ({changed})") };
        return Some(format!("Comp build for {artifact} is unfinished. A file the recorded finish bound changed after it{changed}, so that ship no longer covers the build. Run {} build-phase finish --disposition ship again before you stop: it rechecks the current files and must pass the responsive gate again. If it refuses, follow what it prints. If work is blocked, report what remains unresolved. This is completion pass {} of 3; existing fidelity gates still apply.", rt.self_command, count+1));
    }
    Some(format!("Comp build for {artifact} is unfinished. Open phases: {open}. Complete the remaining checks and record the actual finish disposition. If work is blocked, report what remains unresolved. This is completion pass {} of 3; existing fidelity gates still apply.", count+1))
}

const FINDINGS_AFTER_FINISH: &str = "findingsAfterFinish";

/// When the Stop pass is about to show findings over a comp build this session
/// already recorded as shipped, the note that tells the agent a fix voids that
/// finish. It also marks the build, so the next Stop, a continuation this hook
/// started, may ask for the finish again once the fixes changed the page.
pub fn finished_build_note(rt: &Runtime, cwd: &str, session: &str, cache: &mut Cache) -> Option<String> {
    if session == "unknown" || session.is_empty() { return None; }
    let root = Path::new(cwd);
    let state: Value = serde_json::from_str(&std::fs::read_to_string(root.join(".impeccable/build/state.json")).ok()?).ok()?;
    let report = completion::report(root, Some(&state), Some(session));
    if report["status"] != "complete" || report["sessionScope"] != "current-session" { return None; }
    let build = state.get("startedAt")?.as_str()?;
    let artifact = state.get("artifact")?.as_str()?;
    ensure_session(cache, session).insert(FINDINGS_AFTER_FINISH.into(), json!(format!("{build}:{artifact}")));
    Some(format!("{ENVELOPE_PREFIX} The comp build for {artifact} has finish --disposition ship recorded. A fix after it voids that finish: once the fixes are in, run {} build-phase finish --disposition ship again so the final check covers the current files.", rt.self_command))
}

/// Claude exposes a session-specific environment file at SessionStart. Store
/// only identity, not prompts or policy. Codex supplies CODEX_THREAD_ID itself.
///
/// Claude Code prepends this file to every Bash command, so one bad byte in it
/// breaks every command for the rest of the session. SessionStart fires on
/// every resume, and many sessions can resume at once (an app restart), so the
/// write keeps these invariants:
/// - the file holds exactly one identity line, the latest session's, and every
///   other line stays as it was, in order;
/// - NUL bytes (left where an interrupted write extended the file but never
///   filled it) and identity lines repeated by older engines are dropped;
/// - the new file is written beside the old one, synced, then renamed over it,
///   so a reader or a concurrent writer never sees a partial file;
/// - an unchanged file is not rewritten.
pub fn persist_session_identity(rt: &Runtime, session: &str) {
    if !literal_session_id(session) { return; }
    let Some(path) = rt.env("CLAUDE_ENV_FILE").filter(|p| !p.is_empty()) else { return; };
    let path = Path::new(&path);
    let existing = match std::fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return,
    };
    let next = env_file_with_identity(existing.as_deref().unwrap_or_default(), session);
    if existing.as_deref() == Some(next.as_slice()) { return; }
    let _ = replace_file(path, &next);
}

const IDENTITY_EXPORT: &[u8] = b"export IMPECCABLE_SESSION_ID=";

fn env_file_with_identity(existing: &[u8], session: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(existing.len() + 80);
    for raw in existing.split(|&b| b == b'\n') {
        if raw.is_empty() { continue; }
        let line: Vec<u8> = raw.iter().copied().filter(|&b| b != 0).collect();
        if line.is_empty() || line.starts_with(IDENTITY_EXPORT) { continue; }
        out.extend_from_slice(&line);
        out.push(b'\n');
    }
    out.extend_from_slice(IDENTITY_EXPORT);
    out.extend_from_slice(format!("'{session}'\n").as_bytes());
    out
}

/// Write `bytes` to a new file in `path`'s directory, sync it, then rename it
/// over `path`. The temp name never matches Claude Code's `*-hook-<n>.sh`.
fn replace_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = dir.join(format!(".{name}.{}-{nanos}-{}.tmp", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
    let written = (|| {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        if let Ok(meta) = std::fs::metadata(path) { let _ = file.set_permissions(meta.permissions()); }
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() { let _ = std::fs::remove_file(&tmp); }
    #[cfg(unix)]
    if written.is_ok() { if let Ok(d) = std::fs::File::open(dir) { let _ = d.sync_all(); } }
    written
}
