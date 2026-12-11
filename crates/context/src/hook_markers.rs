//! How an Impeccable-owned hook command is recognized inside a harness
//! manifest. Two generations coexist in the wild:
//!
//! * the JS era, `node "<...>/skills/impeccable/scripts/hook.mjs"` (and the
//!   `hook-before-edit` / `hook-probe` / `hook-after-edit` / `hook-stop`
//!   siblings), and
//! * the binary era, `"<...>/skills/impeccable/scripts/impeccable" hook`
//!   (`impeccable.cmd` on Windows; Cursor manifests written before the
//!   post-edit hook ran `hook-before-edit` on `preToolUse`).
//!
//! `impeccable hooks on` repairs the old form to the new one, so pruning and
//! merging must recognize both; `doctor` and `context`'s automatic-hook scan
//! must accept either as "installed".

use once_cell::sync::Lazy;
use regex::Regex;

/// The JS-era script markers, still recognized so old installs are pruned
/// and repaired rather than duplicated.
pub const LEGACY_HOOK_SCRIPT_MARKERS: &[&str] = &[
    "skills/impeccable/scripts/hook-probe.mjs",
    "skills/impeccable/scripts/hook.mjs",
    "skills/impeccable/scripts/hook-before-edit.mjs",
    "skills/impeccable/scripts/hook-after-edit.mjs",
    "skills/impeccable/scripts/hook-stop.mjs",
];

/// Matches the launcher path (`.../skills/impeccable/scripts/impeccable` or
/// `impeccable.cmd`), the closing quote if any, then the hook verb.
static LAUNCHER_HOOK_MARKER: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"skills/impeccable/scripts/impeccable(?:\.cmd|\.exe)?["']?\s+hook(?:-before-edit|-probe|-after-edit|-stop)?(?:\s|$|["'&|;)])"#).unwrap()
});

/// User-scope Windows commands embed a JSON-quoted path whose backslashes are
/// doubled in the command string (#784). #604's single `\`→`/` replace is not
/// enough: `\\` becomes `//`, which breaks `skills/impeccable` matching.
/// A leading `//` after a quote (or at the start of the string) is a UNC
/// prefix and stays two slashes, so doctor still probes `//server/share/...`.
fn normalize_hook_separators(command: &str) -> String {
    let mut out = String::with_capacity(command.len());
    let mut chars = command.chars().peekable();
    let mut prev: Option<char> = None;
    while let Some(ch) = chars.next() {
        if ch != '\\' && ch != '/' {
            out.push(ch);
            prev = Some(ch);
            continue;
        }
        let mut n = 1usize;
        while matches!(chars.peek(), Some('\\' | '/')) {
            chars.next();
            n += 1;
        }
        out.push('/');
        if n >= 2 && matches!(prev, None | Some('"' | '\'')) {
            out.push('/');
        }
        prev = Some('/');
    }
    out
}

/// True when `command` invokes an Impeccable hook in either generation's spelling.
pub fn is_impeccable_hook_command(command: &str) -> bool {
    let command = normalize_hook_separators(command);
    LEGACY_HOOK_SCRIPT_MARKERS.iter().any(|m| command.contains(m)) || LAUNCHER_HOOK_MARKER.is_match(&command)
}

/// True when `command` invokes an Impeccable hook in the launcher generation
/// only (any hook verb). Tells a repaired manifest from a stale `.mjs`-only
/// one: install/update use this to decide which manifests still need
/// migrating to the launcher form.
pub fn is_launcher_hook_command(command: &str) -> bool {
    LAUNCHER_HOOK_MARKER.is_match(&normalize_hook_separators(command))
}

/// The Windows hook string for a harness that runs it in the session shell
/// (Codex `commandWindows`, Grok `command`; #848, #859): the `.cmd` shim of
/// `launcher` behind an `if exist` guard. Built here, beside the recognizers,
/// so install and `hooks on` write one string (`transformers/hooks.js`
/// `windowsLauncherCommand` is the build's twin). That shell is PowerShell by
/// default, where a bare `if exist (...)` or POSIX guard is a parse error;
/// `cmd /c` is an ordinary command there, in cmd.exe, and in Git Bash with
/// MSYS path conversion off (how Grok runs it), and hands the guard to
/// cmd.exe. A missing shim exits 0. A failing one exits non-zero, though
/// PowerShell's `-Command` reports any native failure as 1. Backslash
/// separators because PowerShell drops the quotes around a space-free argument
/// and cmd.exe reads a bare `/` as a switch. `GROK_SHELL=cmd` stays
/// unsupported: Grok escapes the quotes as `\"` on the way to cmd.exe, which
/// no quoted path survives.
pub fn windows_launcher_hook_command(launcher: &str, verb: &str) -> String {
    let shim = format!("\"{}.cmd\"", launcher.replace('/', "\\"));
    format!("cmd /c if exist {shim} {shim} {verb}")
}

/// The POSIX twin of `guardedLauncher` in `transformers/hooks.js` (#399), for
/// an already-quoted launcher: `[ ! -f X ] || X verb`, not `|| true`, so a
/// missing launcher exits 0 and a present one's exit code reaches the harness.
pub fn guarded_launcher_hook_command(quoted: &str, verb: &str) -> String {
    format!("[ ! -f {quoted} ] || {quoted} {verb}")
}

/// The guarded launcher hook string for Claude Code on Windows, which runs
/// hooks through Git Bash: double quotes, `/` separators (#1462). A UNC
/// `\\server\share` becomes `//server/share`, which Git Bash accepts. Built
/// here so install and `hooks on` write one string.
pub fn git_bash_launcher_hook_command(launcher: &str, verb: &str) -> String {
    let q = serde_json::to_string(&launcher.replace('\\', "/")).unwrap_or_default();
    guarded_launcher_hook_command(&q, verb)
}

/// The guarded launcher hook string for Gemini CLI on Windows, which runs
/// hooks through PowerShell with no per-OS field, so the `.cmd` shim goes
/// behind a `Test-Path` guard. PowerShell reads `$env:GEMINI_PROJECT_DIR`,
/// which Gemini's textual substitution leaves alone. Built here so install
/// and `hooks on` write one string.
pub fn gemini_windows_launcher_hook_command(launcher: &str, verb: &str) -> String {
    let cmd = format!("{launcher}.cmd");
    let q = if launcher.starts_with("$GEMINI_PROJECT_DIR") {
        format!("\"{}\"", cmd.replacen("$GEMINI_PROJECT_DIR", "$env:GEMINI_PROJECT_DIR", 1))
    } else {
        format!("'{}'", cmd.replace('\'', "''"))
    };
    format!("if (Test-Path -LiteralPath {q}) {{ & {q} {verb} }}")
}

/// The launcher-era markers `context` and `doctor` treat as the design hook
/// proper (the per-edit hook and Cursor's before-edit gate). Legacy siblings
/// like `hook-probe` are admin-only and do not count as an installed hook.
static LAUNCHER_DESIGN_HOOK: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"skills/impeccable/scripts/impeccable(?:\.cmd|\.exe)?["']?\s+hook(?:-before-edit)?(?:\s|$|["'&|;)])"#).unwrap()
});

/// True when `command` runs the design hook itself (`hook` or
/// `hook-before-edit`) in either spelling; the JS `context.mjs` scan and
/// `staleness-deep` HOOK_SCRIPT_MARKERS both meant exactly these two.
pub fn is_design_hook_command(command: &str) -> bool {
    let command = normalize_hook_separators(command);
    command.contains("skills/impeccable/scripts/hook.mjs")
        || command.contains("skills/impeccable/scripts/hook-before-edit.mjs")
        || LAUNCHER_DESIGN_HOOK.is_match(&command)
}

/// True when `command` runs the design hook (`hook` / `hook-before-edit`) in
/// the launcher spelling only. `context`'s automatic-hook scan uses this, not
/// `is_design_hook_command`: a manifest that still names only the JS-era
/// `.mjs` path is a stale pre-launcher install whose script no longer exists,
/// so the hook is dead and `MANUAL_DETECTOR_REQUIRED` must fire until an
/// install/update repairs it.
pub fn is_launcher_design_hook_command(command: &str) -> bool {
    LAUNCHER_DESIGN_HOOK.is_match(&normalize_hook_separators(command))
}

/// The shell token that names the hook program inside `command`, for
/// existence checks: the `.mjs` script path in the JS form, the launcher
/// path in the binary form. `None` when the command carries no marker or
/// the token cannot be isolated (a `'\''` escape sequence, for instance).
pub fn hook_program_token(command: &str) -> Option<String> {
    if command.contains("'\\''") {
        return None;
    }
    let command = normalize_hook_separators(command);
    if !is_design_hook_command(&command) {
        return None;
    }
    static QUOTED: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#""([^"]*skills/impeccable/scripts/(?:hook(?:-before-edit)?\.mjs|impeccable(?:\.cmd|\.exe)?))""#).unwrap()
    });
    static SINGLE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"'([^']*skills/impeccable/scripts/(?:hook(?:-before-edit)?\.mjs|impeccable(?:\.cmd|\.exe)?))'").unwrap()
    });
    static BARE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"([^\s"'|&;()]*skills/impeccable/scripts/(?:hook(?:-before-edit)?\.mjs|impeccable(?:\.cmd|\.exe)?))"#).unwrap()
    });
    if let Some(m) = QUOTED.captures(&command) {
        return Some(m[1].to_string());
    }
    if let Some(m) = SINGLE.captures(&command) {
        return Some(m[1].to_string());
    }
    BARE.captures(&command).map(|m| m[1].to_string())
}

/// Cursor's design hook runs after the edit lands, like every other harness:
/// `postToolUse` filtered to Cursor's file-write tool. Cursor tests `matcher`
/// as an unanchored regex against `tool_name`, and every agent file edit
/// (whole-file write or search-replace) reports `tool_name: "Write"` with
/// `tool_input: { file_path, content }`; the anchors keep `WriteShellStdin`
/// out. `postToolUse` is the event whose response feeds `additional_context`
/// back to the agent; `afterFileEdit` has no response the agent sees.
pub const CURSOR_HOOK_EVENT: &str = "postToolUse";
pub const CURSOR_HOOK_MATCHER: &str = "^Write$";
/// The event the retired before-edit gate (`hook-before-edit`) ran on.
pub const CURSOR_RETIRED_HOOK_EVENT: &str = "preToolUse";

/// The Impeccable part of a Cursor `.cursor/hooks.json`, for a given hook
/// command. `hooks on` and install/update both build the manifest here so
/// the two writers cannot drift (`transformers/hooks.js`
/// `buildCursorHooksManifest` is the build's twin).
pub fn cursor_hook_manifest(command: &str, timeout_seconds: i64) -> serde_json::Value {
    let mut hooks = serde_json::Map::new();
    hooks.insert(
        CURSOR_HOOK_EVENT.to_string(),
        serde_json::json!([{
            "command": command,
            "matcher": CURSOR_HOOK_MATCHER,
            "timeout": timeout_seconds,
        }]),
    );
    serde_json::json!({ "version": 1, "hooks": hooks })
}

/// True when a Cursor manifest still runs an Impeccable hook on
/// `preToolUse`: the before-edit write gate, retired in favor of the
/// post-edit hook. The gate verb keeps working, so this is a migration, not
/// a broken hook.
pub fn cursor_manifest_has_retired_gate(manifest: &serde_json::Value) -> bool {
    manifest
        .get("hooks")
        .and_then(|h| h.get(CURSOR_RETIRED_HOOK_EVENT))
        .is_some_and(value_has_impeccable_hook_marker)
}

/// True when any string under `v` is an Impeccable hook command of either
/// era and any verb.
pub fn value_has_impeccable_hook_marker(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::String(s) => is_impeccable_hook_command(s),
        serde_json::Value::Array(a) => a.iter().any(value_has_impeccable_hook_marker),
        serde_json::Value::Object(o) => o.values().any(value_has_impeccable_hook_marker),
        _ => false,
    }
}

/// The events an Antigravity named hook may carry. Antigravity's
/// `hooks.json` has no top-level `hooks` key: each top-level key names a hook,
/// and that hook holds event arrays (`PreToolUse` / `PostToolUse` grouped by
/// `matcher`, the rest flat handler lists) beside an optional `enabled`.
pub const NAMED_HOOK_EVENTS: &[&str] =
    &["PreToolUse", "PostToolUse", "Stop", "SessionStart", "PreInvocation", "PostInvocation"];

/// True when `v` is an Antigravity named hook: an object with at least one
/// known event key holding an array. The shape gate keeps every other
/// top-level settings block (Claude `permissions`, `env`, ...) out of reach.
pub fn is_named_hook(v: &serde_json::Value) -> bool {
    v.as_object().is_some_and(|o| NAMED_HOOK_EVENTS.iter().any(|e| o.get(*e).is_some_and(serde_json::Value::is_array)))
}

/// True when a manifest without a `hooks` key holds Antigravity named hooks.
pub fn is_named_hook_manifest(root: &serde_json::Value) -> bool {
    root.as_object().is_some_and(|o| !o.contains_key("hooks") && o.values().any(is_named_hook))
}

fn named_hook_subtree(root: &serde_json::Value, active_only: bool) -> Option<serde_json::Value> {
    let o = root.as_object()?;
    if let Some(h) = o.get("hooks") {
        return Some(h.clone());
    }
    let named: serde_json::Map<String, serde_json::Value> = o
        .iter()
        .filter(|(_, v)| is_named_hook(v))
        .filter(|(_, v)| !active_only || v.get("enabled") != Some(&serde_json::Value::Bool(false)))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    (!named.is_empty()).then_some(serde_json::Value::Object(named))
}

/// The hook-bearing part of a manifest, the one place readers find it: the
/// `hooks` value when the root has one (every harness but Antigravity),
/// otherwise an object of the root's Antigravity named hooks, disabled ones
/// included (pruning and repair must still see them). `None` when neither.
pub fn manifest_hook_subtree(root: &serde_json::Value) -> Option<serde_json::Value> {
    named_hook_subtree(root, false)
}

/// `manifest_hook_subtree` without named hooks set to `enabled: false`: the
/// subtree that actually runs, for "is a hook active" checks.
pub fn active_manifest_hook_subtree(root: &serde_json::Value) -> Option<serde_json::Value> {
    named_hook_subtree(root, true)
}

/// Strips Impeccable entries from every Antigravity named hook in `root`
/// with `strip` (the caller's `strip_impeccable_hook_entries`), entry by
/// entry. An emptied event is dropped, a named hook left with no event is
/// dropped, and everything else (other hooks, their `enabled`, non-hook
/// keys) is kept as it was.
pub fn strip_named_hooks(
    root: &serde_json::Map<String, serde_json::Value>,
    strip: impl Fn(Option<&serde_json::Value>) -> Vec<serde_json::Value>,
) -> serde_json::Map<String, serde_json::Value> {
    use serde_json::Value;
    let mut out = serde_json::Map::new();
    for (name, hook) in root {
        let Some(fields) = hook.as_object().filter(|_| is_named_hook(hook)) else {
            out.insert(name.clone(), hook.clone());
            continue;
        };
        let mut next = serde_json::Map::new();
        for (k, v) in fields {
            if NAMED_HOOK_EVENTS.contains(&k.as_str()) && v.is_array() {
                let kept = strip(Some(v));
                if !kept.is_empty() {
                    next.insert(k.clone(), Value::Array(kept));
                }
            } else {
                next.insert(k.clone(), v.clone());
            }
        }
        if next.keys().any(|k| NAMED_HOOK_EVENTS.contains(&k.as_str())) {
            out.insert(name.clone(), Value::Object(next));
        }
    }
    out
}

/// Merges a fresh Antigravity named-hook manifest into `existing`: strips
/// Impeccable entries everywhere first, then appends each fresh hook's event
/// entries to a surviving hook of the same name (keeping its `enabled` and
/// any user entries) or inserts the fresh hook whole.
pub fn merge_named_hooks(
    existing: &serde_json::Map<String, serde_json::Value>,
    fresh: &serde_json::Map<String, serde_json::Value>,
    strip: impl Fn(Option<&serde_json::Value>) -> Vec<serde_json::Value>,
) -> serde_json::Map<String, serde_json::Value> {
    use serde_json::Value;
    let mut merged = strip_named_hooks(existing, strip);
    for (name, hook) in fresh {
        // A user's `enabled: false` is their switch, not ours: keep it even
        // when stripping our entries emptied (and dropped) that hook.
        let disabled = existing.get(name).and_then(|h| h.get("enabled")) == Some(&Value::Bool(false));
        if disabled {
            if let (Some(Value::Object(current)), true) = (merged.get_mut(name), is_named_hook(hook)) {
                current.insert("enabled".into(), Value::Bool(false));
            }
        }
        match (merged.get_mut(name), hook) {
            (Some(Value::Object(current)), Value::Object(added)) if is_named_hook(hook) => {
                for (event, entries) in added {
                    match (current.get_mut(event), entries) {
                        (Some(Value::Array(have)), Value::Array(more)) => have.extend(more.iter().cloned()),
                        _ => {
                            current.insert(event.clone(), entries.clone());
                        }
                    }
                }
            }
            _ => {
                let mut added = hook.clone();
                if disabled {
                    if let Value::Object(fields) = &mut added {
                        fields.insert("enabled".into(), Value::Bool(false));
                    }
                }
                merged.insert(name.clone(), added);
            }
        }
    }
    merged
}

/// Moves a Cursor manifest's launcher-form `preToolUse` gate entry to the
/// post-edit hook in place: the same launcher command with `hook-before-edit`
/// swapped for `hook`, under `postToolUse` with the `^Write$` matcher. Other
/// tools' entries are kept, an emptied `preToolUse` is dropped, and an
/// existing Impeccable `postToolUse` entry is not duplicated. `None` when
/// there is no gate, or when a gate entry is in the JS-era `.mjs` spelling
/// (its script is gone; `impeccable hooks on` rewrites those). `doctor --fix`
/// uses this; install/update and `hooks on` rebuild the manifest instead.
pub fn migrate_cursor_gate_in_place(manifest: &serde_json::Value) -> Option<serde_json::Value> {
    use serde_json::Value;
    static GATE_VERB: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(skills[/\\]+impeccable[/\\]+scripts[/\\]+impeccable(?:\.cmd|\.exe)?["']?\s+)hook-before-edit"#).unwrap()
    });
    if !cursor_manifest_has_retired_gate(manifest) {
        return None;
    }
    let mut root = manifest.as_object()?.clone();
    let mut hooks = root.get("hooks")?.as_object()?.clone();
    let pre = hooks.get(CURSOR_RETIRED_HOOK_EVENT)?.as_array()?.clone();
    let mut kept = Vec::new();
    let mut moved: Option<(String, Value)> = None;
    for entry in pre {
        let command = entry.get("command").and_then(Value::as_str);
        match command {
            Some(c) if is_impeccable_hook_command(c) => {
                if !is_launcher_hook_command(c) {
                    return None;
                }
                if moved.is_none() {
                    let timeout = entry.get("timeout").cloned().unwrap_or(Value::from(5));
                    moved = Some((GATE_VERB.replace(c, "${1}hook").into_owned(), timeout));
                }
            }
            _ => kept.push(entry),
        }
    }
    // A gate nested somewhere other than a top-level `command` is not a
    // shape any Impeccable writer produced; leave it to `hooks on`.
    let (command, timeout) = moved?;
    if kept.is_empty() {
        hooks.remove(CURSOR_RETIRED_HOOK_EVENT);
    } else {
        hooks.insert(CURSOR_RETIRED_HOOK_EVENT.to_string(), Value::Array(kept));
    }
    let mut post = match hooks.get(CURSOR_HOOK_EVENT) {
        Some(Value::Array(a)) => a.clone(),
        _ => Vec::new(),
    };
    let has_post = post.iter().any(|e| {
        e.get("command").and_then(Value::as_str).is_some_and(is_impeccable_hook_command)
    });
    if !has_post {
        post.push(serde_json::json!({
            "command": command,
            "matcher": CURSOR_HOOK_MATCHER,
            "timeout": timeout,
        }));
    }
    hooks.insert(CURSOR_HOOK_EVENT.to_string(), Value::Array(post));
    root.insert("hooks".to_string(), Value::Object(hooks));
    Some(Value::Object(root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_legacy_script_forms() {
        assert!(is_impeccable_hook_command("node \"${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/hook.mjs\""));
        assert!(is_impeccable_hook_command("[ ! -f '/x/.cursor/skills/impeccable/scripts/hook-before-edit.mjs' ] || node '/x/.cursor/skills/impeccable/scripts/hook-before-edit.mjs'"));
        assert!(is_impeccable_hook_command("node .agents/skills/impeccable/scripts/hook-probe.mjs"));
        assert!(is_design_hook_command("node \".agents/skills/impeccable/scripts/hook.mjs\""));
        assert!(!is_design_hook_command("node .agents/skills/impeccable/scripts/hook-probe.mjs"));
    }

    #[test]
    fn recognizes_launcher_forms() {
        for cmd in [
            "\"${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/impeccable\" hook",
            "\".agents/skills/impeccable/scripts/impeccable\" hook",
            "\".agents/skills/impeccable/scripts/impeccable.cmd\" hook",
            "\".cursor/skills/impeccable/scripts/impeccable\" hook-before-edit",
            "\"$(git rev-parse --show-toplevel)/.github/skills/impeccable/scripts/impeccable\" hook",
            "[ ! -f '/x/.claude/skills/impeccable/scripts/impeccable' ] || '/x/.claude/skills/impeccable/scripts/impeccable' hook",
            "if exist \".agents/skills/impeccable/scripts/impeccable.cmd\" (\".agents/skills/impeccable/scripts/impeccable.cmd\" hook & exit /b)",
            r#"cmd /c if exist ".grok\skills\impeccable\scripts\impeccable.cmd" ".grok\skills\impeccable\scripts\impeccable.cmd" hook"#,
        ] {
            assert!(is_impeccable_hook_command(cmd), "{cmd}");
            assert!(is_design_hook_command(cmd), "{cmd}");
        }
    }

    #[test]
    fn launcher_recognizers_reject_stale_mjs() {
        // A stale `.mjs`-only manifest is still "ours" (so it is pruned and
        // repaired) but no longer counts as an active launcher hook.
        for cmd in [
            "node \".claude/skills/impeccable/scripts/hook.mjs\"",
            "[ ! -f '/x/.cursor/skills/impeccable/scripts/hook-before-edit.mjs' ] || node '/x/.cursor/skills/impeccable/scripts/hook-before-edit.mjs'",
        ] {
            assert!(is_impeccable_hook_command(cmd), "{cmd}");
            assert!(is_design_hook_command(cmd), "{cmd}");
            assert!(!is_launcher_hook_command(cmd), "{cmd}");
            assert!(!is_launcher_design_hook_command(cmd), "{cmd}");
        }
        // The launcher form counts as active exactly as before.
        for cmd in [
            "\".claude/skills/impeccable/scripts/impeccable\" hook",
            "'/x/.cursor/skills/impeccable/scripts/impeccable' hook-before-edit",
        ] {
            assert!(is_launcher_hook_command(cmd), "{cmd}");
            assert!(is_launcher_design_hook_command(cmd), "{cmd}");
        }
    }

    #[test]
    fn rejects_unrelated_commands() {
        for cmd in [
            "node \"${CLAUDE_PROJECT_DIR}/.claude/skills/other/scripts/hook.mjs\"",
            "\".claude/skills/impeccable/scripts/impeccable\" context",
            "impeccable hook",
            "echo skills/impeccable/scripts/impeccable-hook",
        ] {
            assert!(!is_impeccable_hook_command(cmd), "{cmd}");
        }
    }

    #[test]
    fn extracts_program_token() {
        assert_eq!(
            hook_program_token("node \"${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/hook.mjs\"").as_deref(),
            Some("${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/hook.mjs")
        );
        assert_eq!(
            hook_program_token("\"${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/impeccable\" hook").as_deref(),
            Some("${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/impeccable")
        );
        assert_eq!(
            hook_program_token("'/x/.cursor/skills/impeccable/scripts/impeccable' hook-before-edit").as_deref(),
            Some("/x/.cursor/skills/impeccable/scripts/impeccable")
        );
        assert_eq!(
            hook_program_token(".agents/skills/impeccable/scripts/impeccable hook").as_deref(),
            Some(".agents/skills/impeccable/scripts/impeccable")
        );
        assert_eq!(
            hook_program_token(&windows_launcher_hook_command(r"C:\Users\a b\.agents\skills\impeccable\scripts\impeccable", "hook")).as_deref(),
            Some("C:/Users/a b/.agents/skills/impeccable/scripts/impeccable.cmd")
        );
        assert_eq!(hook_program_token("'/x/it'\\''s/.claude/skills/impeccable/scripts/impeccable' hook"), None);
        assert_eq!(hook_program_token("echo hi"), None);
    }

    #[test]
    fn migrates_the_cursor_gate_in_place() {
        let gate = serde_json::json!({"version": 1, "hooks": {
            "preToolUse": [
                {"command": "./audit.sh", "matcher": "Shell"},
                {"command": "[ ! -f '/x/.cursor/skills/impeccable/scripts/impeccable' ] || '/x/.cursor/skills/impeccable/scripts/impeccable' hook-before-edit", "timeout": 7},
            ],
        }});
        assert!(cursor_manifest_has_retired_gate(&gate));
        let next = migrate_cursor_gate_in_place(&gate).unwrap();
        assert_eq!(next, serde_json::json!({"version": 1, "hooks": {
            "preToolUse": [{"command": "./audit.sh", "matcher": "Shell"}],
            "postToolUse": [{
                "command": "[ ! -f '/x/.cursor/skills/impeccable/scripts/impeccable' ] || '/x/.cursor/skills/impeccable/scripts/impeccable' hook",
                "matcher": "^Write$",
                "timeout": 7,
            }],
        }}));
        assert!(!cursor_manifest_has_retired_gate(&next));
        assert_eq!(migrate_cursor_gate_in_place(&next), None);
        // The JS-era spelling has no launcher to keep; `hooks on` rewrites it.
        let mjs = serde_json::json!({"hooks": {"preToolUse": [{"command": "node \".cursor/skills/impeccable/scripts/hook-before-edit.mjs\""}]}});
        assert!(cursor_manifest_has_retired_gate(&mjs));
        assert_eq!(migrate_cursor_gate_in_place(&mjs), None);
        // An existing post-edit entry is not duplicated.
        let both = serde_json::json!({"hooks": {
            "preToolUse": [{"command": "\".cursor/skills/impeccable/scripts/impeccable\" hook-before-edit"}],
            "postToolUse": [{"command": "\".cursor/skills/impeccable/scripts/impeccable\" hook", "matcher": "^Write$"}],
        }});
        let next = migrate_cursor_gate_in_place(&both).unwrap();
        assert_eq!(next["hooks"].as_object().unwrap().len(), 1);
        assert_eq!(next["hooks"]["postToolUse"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn named_hook_subtree_is_shape_gated() {
        let cmd = "\"../.agent/skills/impeccable/scripts/impeccable\" hook";
        let m = serde_json::json!({
            "impeccable": {"PostToolUse": [{"matcher": "write_to_file", "hooks": [{"type": "command", "command": cmd}]}]},
            "off": {"enabled": false, "Stop": [{"type": "command", "command": cmd}]},
            "permissions": {"allow": [cmd]},
        });
        assert!(is_named_hook_manifest(&m));
        let all = manifest_hook_subtree(&m).unwrap();
        assert!(all.get("impeccable").is_some() && all.get("off").is_some() && all.get("permissions").is_none());
        let active = active_manifest_hook_subtree(&m).unwrap();
        assert!(active.get("off").is_none());
        // A Claude settings file with no `hooks` key is not a named-hook
        // manifest, even when a permission names the launcher.
        let claude = serde_json::json!({"permissions": {"allow": [cmd]}});
        assert!(!is_named_hook_manifest(&claude));
        assert_eq!(manifest_hook_subtree(&claude), None);
        assert_eq!(manifest_hook_subtree(&serde_json::json!({"hooks": {"Stop": []}})), Some(serde_json::json!({"Stop": []})));
    }

    #[test]
    fn strip_and_merge_named_hooks_keep_user_entries() {
        let ours = serde_json::json!({"type": "command", "command": "\"../.agent/skills/impeccable/scripts/impeccable\" hook"});
        let strip = |v: Option<&serde_json::Value>| -> Vec<serde_json::Value> {
            v.and_then(|v| v.as_array()).map(|a| a.iter().filter(|e| !value_has_impeccable_hook_marker(e)).cloned().collect()).unwrap_or_default()
        };
        let existing = serde_json::json!({
            "impeccable": {"enabled": false, "Stop": [ours.clone(), {"type": "command", "command": "./mine.sh"}]},
            "lint": {"PostToolUse": [{"matcher": "write_to_file", "hooks": [{"type": "command", "command": "./lint.sh"}]}]},
            "only-ours": {"Stop": [ours.clone()]},
            "settings": {"x": 1},
        });
        let stripped = strip_named_hooks(existing.as_object().unwrap(), strip);
        assert_eq!(serde_json::Value::Object(stripped.clone()), serde_json::json!({
            "impeccable": {"enabled": false, "Stop": [{"type": "command", "command": "./mine.sh"}]},
            "lint": {"PostToolUse": [{"matcher": "write_to_file", "hooks": [{"type": "command", "command": "./lint.sh"}]}]},
            "settings": {"x": 1},
        }));
        let fresh = serde_json::json!({"impeccable": {"Stop": [ours.clone()]}});
        let merged = merge_named_hooks(existing.as_object().unwrap(), fresh.as_object().unwrap(), strip);
        assert_eq!(merged["impeccable"], serde_json::json!({"enabled": false, "Stop": [{"type": "command", "command": "./mine.sh"}, ours]}));
        assert!(merged.get("only-ours").is_none());
        assert_eq!(merged["lint"], existing["lint"]);
    }

    #[test]
    fn recognizes_json_escaped_windows_launcher_path() {
        let launcher = r"C:\Users\alice\.claude\skills\impeccable\scripts\impeccable";
        let quoted = serde_json::to_string(launcher).unwrap();
        let cmd = format!("[ ! -f {quoted} ] || {quoted} hook");
        assert!(is_impeccable_hook_command(&cmd), "{cmd}");
        assert!(is_launcher_hook_command(&cmd), "{cmd}");
        assert!(is_design_hook_command(&cmd), "{cmd}");
        assert_eq!(
            hook_program_token(&cmd).as_deref(),
            Some("C:/Users/alice/.claude/skills/impeccable/scripts/impeccable")
        );
    }

    #[test]
    fn recognizes_single_backslash_windows_path() {
        let cmd = r#"[ ! -f "C:\Users\alice\.claude\skills\impeccable\scripts\impeccable" ] || "C:\Users\alice\.claude\skills\impeccable\scripts\impeccable" hook"#;
        assert!(is_impeccable_hook_command(cmd), "{cmd}");
        assert!(is_launcher_hook_command(cmd), "{cmd}");
        assert!(is_design_hook_command(cmd), "{cmd}");
    }

    #[test]
    fn preserves_unc_prefix_in_program_token() {
        let launcher = r"\\server\share\.claude\skills\impeccable\scripts\impeccable";
        let quoted = serde_json::to_string(launcher).unwrap();
        let json_escaped = format!("[ ! -f {quoted} ] || {quoted} hook");
        assert!(is_impeccable_hook_command(&json_escaped), "{json_escaped}");
        assert_eq!(
            hook_program_token(&json_escaped).as_deref(),
            Some("//server/share/.claude/skills/impeccable/scripts/impeccable")
        );

        let single = r#"[ ! -f "\\server\share\.claude\skills\impeccable\scripts\impeccable" ] || "\\server\share\.claude\skills\impeccable\scripts\impeccable" hook"#;
        assert!(is_impeccable_hook_command(single), "{single}");
        assert_eq!(
            hook_program_token(single).as_deref(),
            Some("//server/share/.claude/skills/impeccable/scripts/impeccable")
        );
    }
}

/// Removes `//` and `/* */` comments outside JSON strings, the dialect
/// Gemini CLI reads its `settings.json` in (`strip-json-comments`). Returns
/// the stripped text and whether any comment was removed, so a writer that
/// cannot preserve comments knows to keep a backup.
pub fn strip_json_comments(text: &str) -> (String, bool) {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let (mut in_string, mut escaped, mut stripped) = (false, false, false);
    while let Some(ch) = chars.next() {
        if in_string {
            out.push(ch);
            if escaped { escaped = false } else if ch == '\\' { escaped = true } else if ch == '"' { in_string = false }
            continue;
        }
        match (ch, chars.peek()) {
            ('"', _) => { in_string = true; out.push(ch); }
            ('/', Some('/')) => {
                stripped = true;
                while let Some(&c) = chars.peek() { if c == '\n' { break } chars.next(); }
            }
            ('/', Some('*')) => {
                stripped = true;
                chars.next();
                let mut prev = '\0';
                for c in chars.by_ref() { if prev == '*' && c == '/' { break } prev = c; }
                out.push(' ');
            }
            _ => out.push(ch),
        }
    }
    (out, stripped)
}

/// Parses a hook manifest that may be empty/whitespace or carry JSONC comments
/// and trailing commas (the dialect Gemini CLI reads its `settings.json` in).
/// `None` when it is not valid JSON even after JSONC normalization.
pub fn parse_manifest_jsonc(text: &str) -> Option<(serde_json::Value, bool)> {
    let (stripped, had_jsonc) = impeccable_common::jsonc::strip_jsonc(text).ok()?;
    if stripped.trim().is_empty() {
        return Some((serde_json::json!({}), had_jsonc));
    }
    serde_json::from_str(&stripped).ok().map(|v| (v, had_jsonc))
}

#[cfg(test)]
mod jsonc_tests {
    use super::*;

    #[test]
    fn strips_comments_outside_strings_only() {
        let (v, had) = parse_manifest_jsonc("{\n // a\n \"u\": \"http://x//y\", /* b */ \"s\": \"/* no */\\\"//\"\n}").unwrap();
        assert!(had);
        assert_eq!(v["u"], "http://x//y");
        assert_eq!(v["s"], "/* no */\"//");
        assert_eq!(parse_manifest_jsonc("{\"a\": 1}").unwrap().1, false);
        assert!(parse_manifest_jsonc("{ \"a\": ").is_none());
        assert_eq!(crate::context_cli::hook_manifests_for("gemini"), &[".gemini/settings.json"]);
    }
}
