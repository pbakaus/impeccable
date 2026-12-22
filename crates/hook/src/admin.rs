//! JS: skill/scripts/hook-admin.mjs (`impeccable hooks` / `hook-admin`):
//! status, on, off, ignore-rule, ignore-file, ignore-value, reset over
//! `.impeccable/config.json` / `config.local.json`, plus the harness manifest
//! repair `on` performs. Manifests are written as JSON with 2-space
//! indentation and a trailing newline, in the JS key order.
//!
//! Where the JS wrote `node "<skill>/scripts/hook.mjs"`, the binary writes
//! `"<skill>/scripts/impeccable" hook`: the launcher shipped next to the
//! skill picks the platform binary, so no Node is needed. Old `.mjs`
//! manifests are still recognized (`impeccable_context::hook_markers`) so
//! `on` repairs them to the new form and `off` prunes either.

use impeccable_core::js;
use impeccable_context::hook_wiring::{HOOK_MANIFEST_TARGETS, claude_manifest_for_command, manifest_is_wired};
use serde_json::{Map, Value};

use crate::hook_lib::*;
use crate::util::{exists, iso_now, js_str_cmp, js_string, json_pretty, jsp, obj_field, safe_read};

const ACTIONS: &[&str] = &[
    "status",
    "on",
    "off",
    "ignore-rule",
    "ignore-file",
    "ignore-value",
    "reset",
];
const DETECTOR_CONFIG_KEYS: &[&str] = &[
    "ignoreRules",
    "ignoreFiles",
    "ignoreValues",
    "designSystem",
    "advisoryRules",
];

/// The guarded absolute-launcher command a user-scope install writes into
/// `~/.claude/settings.json` (the `update --user` form): POSIX single quotes,
/// the Git Bash form on Windows.
fn user_claude_hook_command(skill_root: &str, win32: bool) -> String {
    let launcher = jsp::join(&[skill_root, "scripts", "impeccable"]);
    if win32 {
        return impeccable_context::hook_markers::git_bash_launcher_hook_command(&launcher, "hook");
    }
    let q = format!("'{}'", launcher.replace('\'', "'\\''"));
    format!("[ ! -f {q} ] || {q} hook")
}

/// The command a user-scope `hooks on` writes into Antigravity's global
/// `~/.gemini/config/hooks.json`: the install's form for `.agent`, the
/// guarded absolute launcher on POSIX and the `cmd /c if exist` shim on
/// Windows, where Antigravity runs commands through `cmd /c`.
fn user_antigravity_hook_command(skill_root: &str, win32: bool) -> String {
    let launcher = jsp::join(&[skill_root, "scripts", "impeccable"]);
    if win32 {
        impeccable_context::hook_markers::windows_launcher_hook_command(&launcher, "hook")
    } else {
        let q = format!("'{}'", launcher.replace('\'', "'\\''"));
        format!("[ ! -f {q} ] || {q} hook")
    }
}

struct RawFile {
    exists: bool,
    malformed: bool,
    raw: Option<Value>,
}

/// JS: readRawConfigFile(filePath)
fn read_raw_config_file(path: &str) -> RawFile {
    if !exists(path) {
        return RawFile {
            exists: false,
            malformed: false,
            raw: None,
        };
    }
    match safe_read(path).and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        Some(v) => RawFile {
            exists: true,
            malformed: false,
            raw: Some(v),
        },
        None => RawFile {
            exists: true,
            malformed: true,
            raw: None,
        },
    }
}

fn config_file(cwd: &str, local: bool) -> String {
    if local {
        get_local_config_path(cwd)
    } else {
        get_config_path(cwd)
    }
}

/// JS: readRawHookConfig(cwd, opts)
fn read_raw_hook_config(cwd: &str, local: bool) -> Option<Map<String, Value>> {
    let unified = read_raw_config_file(&config_file(cwd, local)).raw;
    hook_section(unified.as_ref()).cloned()
}

/// JS: readRawDetectorConfig(cwd, opts)
fn read_raw_detector_config(cwd: &str, local: bool) -> Map<String, Value> {
    let unified = read_raw_config_file(&config_file(cwd, local)).raw;
    let merged = merge_detector_config(hook_section(unified.as_ref()), None);
    merge_detector_config(detector_section(unified.as_ref()), Some(&merged))
}

/// JS: stripDetectorKeys(raw)
fn strip_detector_keys(raw: Option<&Map<String, Value>>) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(raw) = raw {
        for (k, v) in raw {
            if !DETECTOR_CONFIG_KEYS.contains(&k.as_str()) {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

/// JS: pickDetectorKeys(raw)
fn pick_detector_keys(raw: Option<&Map<String, Value>>) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(raw) = raw {
        for (k, v) in raw {
            if DETECTOR_CONFIG_KEYS.contains(&k.as_str()) {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

fn existing_object(raw: Option<Value>) -> Map<String, Value> {
    match raw {
        Some(Value::Object(o)) => o,
        _ => Map::new(),
    }
}

fn write_json(path: &str, value: &Value) -> Result<(), String> {
    std::fs::create_dir_all(jsp::dirname(path)).map_err(|e| e.to_string())?;
    std::fs::write(path, format!("{}\n", json_pretty(value))).map_err(|e| e.to_string())
}

/// JS: writeHookConfig(cwd, hookConfig, opts)
fn write_hook_config(
    rt: &Runtime,
    cwd: &str,
    hook_config: &Map<String, Value>,
    local: bool,
) -> Result<String, String> {
    let file_path = config_file(cwd, local);
    if local {
        ensure_hook_git_excludes(rt, cwd);
    }
    let existing = existing_object(read_raw_config_file(&file_path).raw);
    let existing_hook_section = obj_field(&existing, "hook");
    let existing_hook = strip_detector_keys(existing_hook_section);
    let legacy_detector = pick_detector_keys(existing_hook_section);
    let mut next = existing.clone();
    let mut hook = existing_hook;
    for (k, v) in hook_config {
        hook.insert(k.clone(), v.clone());
    }
    next.insert("hook".into(), Value::Object(hook));
    if !legacy_detector.is_empty() {
        let existing_detector = obj_field(&existing, "detector")
            .cloned()
            .unwrap_or_default();
        let merged_legacy = merge_detector_config(Some(&legacy_detector), None);
        let merged = merge_detector_config(Some(&existing_detector), Some(&merged_legacy));
        let mut det = existing_detector;
        for (k, v) in merged {
            det.insert(k, v);
        }
        next.insert("detector".into(), Value::Object(det));
    }
    write_json(&file_path, &Value::Object(next))?;
    Ok(file_path)
}

/// JS: writeDetectorConfig(cwd, detectorConfig, opts)
fn write_detector_config(
    rt: &Runtime,
    cwd: &str,
    detector_config: &Map<String, Value>,
    local: bool,
) -> Result<String, String> {
    let file_path = config_file(cwd, local);
    if local {
        ensure_hook_git_excludes(rt, cwd);
    }
    let existing = existing_object(read_raw_config_file(&file_path).raw);
    let next_hook = strip_detector_keys(obj_field(&existing, "hook"));
    let existing_detector_section = obj_field(&existing, "detector")
        .cloned()
        .unwrap_or_default();
    let existing_detector = merge_detector_config(Some(&existing_detector_section), None);
    let merged = merge_detector_config(Some(detector_config), Some(&existing_detector));
    let mut next = existing.clone();
    let mut det = existing_detector_section;
    for (k, v) in merged {
        det.insert(k, v);
    }
    next.insert("detector".into(), Value::Object(det));
    if !next_hook.is_empty() {
        next.insert("hook".into(), Value::Object(next_hook));
    } else {
        next.shift_remove("hook");
    }
    write_json(&file_path, &Value::Object(next))?;
    Ok(file_path)
}

fn is_finite_number(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Number(n)) if n.as_f64().map(f64::is_finite).unwrap_or(false))
}

/// JS: mergeHookConfig(existing)
fn merge_hook_config(existing: Option<&Map<String, Value>>) -> Map<String, Value> {
    let base = existing.cloned().unwrap_or_default();
    let limits = obj_field(&base, "limits");
    let pick = |key: &str, fallback: f64| -> Value {
        match limits.and_then(|l| l.get(key)) {
            Some(v) if is_finite_number(Some(v)) => v.clone(),
            _ => Value::from(fallback as i64),
        }
    };
    let mut out = Map::new();
    out.insert(
        "enabled".into(),
        Value::Bool(base.get("enabled") != Some(&Value::Bool(false))),
    );
    let mut l = Map::new();
    l.insert(
        "maxFindings".into(),
        pick("maxFindings", DEFAULT_MAX_FINDINGS),
    );
    l.insert("maxChars".into(), pick("maxChars", DEFAULT_MAX_CHARS));
    out.insert("limits".into(), Value::Object(l));
    out
}

fn string_array(v: Option<&Value>) -> Option<Vec<String>> {
    match v {
        Some(Value::Array(list)) => Some(list.iter().map(js_string).collect()),
        _ => None,
    }
}

fn unique(values: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in values {
        if !out.contains(&v) {
            out.push(v);
        }
    }
    out
}

fn ignore_values_json(entries: &[impeccable_detect::config::IgnoreValueEntry]) -> Value {
    Value::Array(entries.iter().map(|e| e.to_json()).collect())
}

/// JS: mergeDetectorConfig(existing, seed)
fn merge_detector_config(
    existing: Option<&Map<String, Value>>,
    seed: Option<&Map<String, Value>>,
) -> Map<String, Value> {
    let base = existing.cloned().unwrap_or_default();
    let mut out = Map::new();
    let seed_values = |key: &str| -> Vec<Value> {
        match seed.and_then(|s| s.get(key)) {
            Some(Value::Array(a)) => a.clone(),
            _ => vec![],
        }
    };
    if seed.is_some() {
        out.insert(
            "ignoreRules".into(),
            Value::Array(seed_values("ignoreRules")),
        );
        out.insert(
            "ignoreFiles".into(),
            Value::Array(seed_values("ignoreFiles")),
        );
        out.insert(
            "ignoreValues".into(),
            ignore_values_json(&impeccable_detect::config::normalize_ignore_value_entries(
                &seed_values("ignoreValues"),
            )),
        );
    } else {
        out.insert("ignoreRules".into(), Value::Array(vec![]));
        out.insert("ignoreFiles".into(), Value::Array(vec![]));
        out.insert("ignoreValues".into(), Value::Array(vec![]));
    }
    if let Some(ds) = seed.and_then(|s| obj_field(s, "designSystem")) {
        out.insert("designSystem".into(), Value::Object(ds.clone()));
    }
    if let Some(Value::String(a)) = seed.and_then(|s| s.get("advisoryRules")) {
        if a == "include" || a == "exclude" {
            out.insert("advisoryRules".into(), Value::String(a.clone()));
        }
    }
    if let Some(ds) = obj_field(&base, "designSystem") {
        let mut merged = obj_field(&out, "designSystem").cloned().unwrap_or_default();
        merged.insert(
            "enabled".into(),
            Value::Bool(ds.get("enabled") != Some(&Value::Bool(false))),
        );
        out.insert("designSystem".into(), Value::Object(merged));
    }
    if let Some(Value::String(a)) = base.get("advisoryRules") {
        if a == "include" || a == "exclude" {
            out.insert("advisoryRules".into(), Value::String(a.clone()));
        }
    }
    if let Some(rules) = string_array(base.get("ignoreRules")) {
        let cur: Vec<String> = string_array(out.get("ignoreRules")).unwrap_or_default();
        let all = unique(cur.into_iter().chain(rules).collect());
        out.insert(
            "ignoreRules".into(),
            Value::Array(all.into_iter().map(Value::String).collect()),
        );
    }
    if let Some(files) = string_array(base.get("ignoreFiles")) {
        let cur: Vec<String> = string_array(out.get("ignoreFiles")).unwrap_or_default();
        let all = unique(cur.into_iter().chain(files).collect());
        out.insert(
            "ignoreFiles".into(),
            Value::Array(all.into_iter().map(Value::String).collect()),
        );
    }
    if let Some(Value::Array(incoming)) = base.get("ignoreValues") {
        let cur = match out.get("ignoreValues") {
            Some(Value::Array(a)) => a.clone(),
            _ => vec![],
        };
        let existing_entries = impeccable_detect::config::normalize_ignore_value_entries(&cur);
        let merged = merge_ignore_values(&existing_entries, incoming);
        out.insert("ignoreValues".into(), ignore_values_json(&merged));
    }
    out
}

/// JS: ignoreValueEntryKey(entry) on a raw JSON entry.
fn ignore_value_entry_key_json(entry: &Map<String, Value>) -> String {
    let files = match entry.get("files") {
        Some(Value::Array(f)) if !f.is_empty() => {
            let mut sorted: Vec<String> = f.iter().map(js_string).collect();
            sorted.sort_by(|a, b| js_str_cmp(a, b));
            sorted.join("\u{1f}")
        }
        _ => String::new(),
    };
    format!(
        "{}\0{}\0{}",
        entry.get("rule").map(js_string).unwrap_or_default(),
        entry.get("value").map(js_string).unwrap_or_default(),
        files
    )
}

fn hermes_hook_is_wired(rt: &Runtime) -> bool {
    let home = impeccable_context::hermes::hermes_global_home(&rt.env, &rt.proc_cwd, &rt.homedir());
    impeccable_context::hermes::plugin_enabled(&home)
}

/// The Pi extension with its launcher, in this project or in Pi's agent dir.
fn pi_hook_is_wired(rt: &Runtime, cwd: &str) -> bool {
    use impeccable_context::pi;
    pi::hook_ready(&jsp::join(&[cwd, ".pi", "skills"])) || pi::hook_ready(&pi::global_skills_dir(&rt.homedir()))
}

fn claude_plugin_hook_is_wired(rt: &Runtime, cwd: &str) -> bool {
    let roots = impeccable_context::context_cli::hook_search_roots_for_dir(cwd, &rt.env);
    let skill_dir = impeccable_context::provider::detect(&rt.env, &rt.proc_cwd).skill_dir;
    impeccable_context::context_cli::claude_plugin_hook_active(&roots, &rt.proc_cwd, &rt.env, skill_dir.as_deref(), true)
}

fn recent_hook_cache_active(rt: &Runtime, cwd: &str) -> bool {
    let roots = impeccable_context::context_cli::hook_search_roots_for_dir(cwd, &rt.env);
    roots
        .first()
        .is_some_and(|active| impeccable_context::context_cli::hook_enabled_at(active, &rt.env))
        && roots.iter().any(|root| {
            impeccable_context::context_cli::hook_enabled_at(root, &rt.env)
                && impeccable_context::context_cli::hook_cache_has_recent_session(&get_cache_path(root))
        })
}

fn dsh_hook_is_wired(rt: &Runtime) -> bool {
    let home = impeccable_context::dsh::dsh_home(&rt.env, &rt.proc_cwd, &rt.homedir());
    impeccable_context::dsh::plugin_enabled(&home)
}

fn target_is_wired(rt: &Runtime, cwd: &str, target: &impeccable_context::hook_wiring::ManifestTarget) -> bool {
    let fresh = (target.manifest)();
    let provider_id = match target.provider {
        ".claude" => "claude-code", ".agents" => "codex", ".agent" => "antigravity", ".cursor" => "cursor", _ => "",
    };
    manifest_is_wired(&jsp::join(&[cwd, target.dest_rel]), &fresh)
        || target.shared_dest_rel.is_some_and(|rel| manifest_is_wired(&jsp::join(&[cwd, rel]), &fresh))
        || impeccable_context::context_cli::user_hook_manifest(provider_id, &rt.proc_cwd, &rt.env)
            .is_some_and(|path| manifest_is_wired(&path, &fresh))
}

/// JS: statusReport(cwd)
fn status_report(rt: &Runtime, cwd: &str) -> String {
    let shared = read_raw_config_file(&get_config_path(cwd));
    let local = read_raw_config_file(&get_local_config_path(cwd));
    let cfg = read_config(cwd);
    let env_state = match rt.env("IMPECCABLE_HOOK_DISABLED").filter(|v| !v.is_empty()) {
        Some(v) => format!("IMPECCABLE_HOOK_DISABLED={v}"),
        None => "unset".to_string(),
    };
    let rel = |p: &str, fallback: &str| -> String {
        let r = rt.relative(cwd, p);
        if r.is_empty() {
            fallback.to_string()
        } else {
            r
        }
    };
    let cfg_path = rel(&get_config_path(cwd), ".impeccable/config.json");
    let local_path = rel(&get_local_config_path(cwd), ".impeccable/config.local.json");
    let cache_path = rel(&get_cache_path(cwd), ".impeccable/hook.cache.json");
    let file_state = |info: &RawFile, rel_path: &str, absent: &str| -> String {
        if info.malformed {
            format!("{rel_path} (malformed; ignored)")
        } else if info.exists {
            rel_path.to_string()
        } else {
            format!("{rel_path} ({absent})")
        }
    };
    let ignore_values: Vec<String> = cfg
        .ignore_values
        .iter()
        .map(|e| {
            let scope = match &e.files {
                Some(f) if !f.is_empty() => format!(" [{}]", f.join(", ")),
                _ => String::new(),
            };
            format!("{}={}{}", e.rule, e.value, scope)
        })
        .collect();
    let list = |v: &[String]| {
        if v.is_empty() {
            "(none)".to_string()
        } else {
            v.join(", ")
        }
    };
    let mut lines = vec![
        "Impeccable design hook".to_string(),
        format!(
            "  state:        {}",
            if cfg.enabled { "enabled" } else { "disabled" }
        ),
        format!(
            "  shared file:  {}",
            file_state(&shared, &cfg_path, "using defaults; file not present")
        ),
        format!(
            "  local file:   {}",
            file_state(&local, &local_path, "not present")
        ),
        format!("  ignoreRules:  {}", list(&cfg.ignore_rules)),
        format!("  ignoreFiles:  {}", list(&cfg.ignore_files)),
        format!("  ignoreValues: {}", list(&ignore_values)),
        format!(
            "  maxFindings:  {}",
            js::number_to_string(cfg.limits.max_findings)
        ),
        format!(
            "  maxChars:     {}",
            js::number_to_string(cfg.limits.max_chars)
        ),
        format!("  env override: {env_state}"),
        format!(
            "  cache file:   {}",
            if exists(&get_cache_path(cwd)) {
                cache_path
            } else {
                format!("{cache_path} (not present)")
            }
        ),
    ];
    let hermes_wired = hermes_hook_is_wired(rt);
    let pi_wired = pi_hook_is_wired(rt, cwd);
    let claude_plugin_wired = claude_plugin_hook_is_wired(rt, cwd);
    let dsh_wired = dsh_hook_is_wired(rt);
    let mut any = hermes_wired || pi_wired || claude_plugin_wired || dsh_wired;
    for target in HOOK_MANIFEST_TARGETS {
        let wired = target_is_wired(rt, cwd, target);
        if target.provider != ".gemini" { any |= wired; }
        let label = if wired {
            "wired"
        } else if target.provider == ".claude" && claude_plugin_wired {
            "wired (enabled plugin)"
        } else {
            "not wired (missing or stale entries)"
        };
        lines.push(format!("  wiring {}: {}", target.provider, label));
    }
    if hermes_wired {
        lines.push("  wiring .hermes: wired (enabled plugin)".to_string());
    }
    if pi_wired {
        lines.push("  wiring .pi: wired (extension)".to_string());
    }
    if dsh_wired {
        lines.push("  wiring .dsh: wired (enabled plugin)".to_string());
    }
    if !any && recent_hook_cache_active(rt, cwd) {
        any = true;
        lines.push("  wiring plugin: active (recent hook activity in hook.cache.json)".to_string());
    }
    if cfg.enabled && !any {
        lines.push("enabled in config, not wired in any harness; repair with: impeccable hooks on".to_string());
    }
    lines.join("\n")
}

/// Context may restore previously consented hooks, never grant consent itself.
pub fn repair_for_context(rt: &Runtime, cwd: &str) -> Result<Option<String>, String> {
    if !read_config(cwd).enabled || rt.env("IMPECCABLE_HOOK_DISABLED").is_some_and(|v| !v.is_empty() && v != "0" && v != "false") {
        return Ok(None);
    }
    let local = read_raw_config_file(&get_local_config_path(cwd));
    if local.raw.as_ref().and_then(|v| v.pointer("/hook/consent")).and_then(Value::as_str) != Some("accepted") {
        return Ok(None);
    }
    let result = repair_hook_manifests(rt, cwd, true)?;
    Ok(if result.written.is_empty() { None } else {
        Some(format!("Repaired Impeccable hook wiring for: {}.", result.written.join(", ")))
    })
}

fn rel_or(rt: &Runtime, cwd: &str, target: &str) -> String {
    let r = rt.relative(cwd, target);
    if r.is_empty() {
        target.to_string()
    } else {
        r
    }
}

/// JS: setEnabled(cwd, value)
fn set_enabled(rt: &Runtime, cwd: &str, value: bool) -> Result<String, String> {
    let mut config = merge_hook_config(read_raw_hook_config(cwd, false).as_ref());
    config.insert("enabled".into(), Value::Bool(value));
    let target = write_hook_config(rt, cwd, &config, false)?;
    if !value {
        return Ok(format!(
            "Design hook disabled for this project (wrote {}).",
            rel_or(rt, cwd, &target)
        ));
    }
    let mut consent = Map::new();
    consent.insert("consent".into(), Value::from("accepted"));
    let local_target = write_hook_config(rt, cwd, &consent, true)?;
    let repaired = repair_hook_manifests(rt, cwd, false)?;
    let hermes_wired = hermes_hook_is_wired(rt);
    let pi_wired = pi_hook_is_wired(rt, cwd);
    let claude_plugin_wired = claude_plugin_hook_is_wired(rt, cwd);
    let dsh_wired = dsh_hook_is_wired(rt);
    let mut parts = vec![
        format!(
            "Design hook enabled for this project (wrote {}).",
            rel_or(rt, cwd, &target)
        ),
        format!(
            "Recorded local hook consent in {}.",
            rel_or(rt, cwd, &local_target)
        ),
    ];
    if !repaired.written.is_empty() {
        parts.push(format!(
            "Installed or repaired hook manifests for: {}.",
            repaired.written.join(", ")
        ));
    } else if !repaired.already.is_empty() {
        parts.push(format!(
            "Hook manifests already installed for: {}.",
            repaired.already.join(", ")
        ));
    } else if claude_plugin_wired {
        parts.push("Claude Code design hook plugin is already enabled.".to_string());
    } else if hermes_wired {
        parts.push("Hermes design hook plugin is already enabled.".to_string());
    } else if pi_wired {
        parts.push("Pi design hook extension is already installed.".to_string());
    } else if dsh_wired {
        parts.push("DeepSeek Harness design hook plugin is already enabled.".to_string());
    } else if repaired.skipped.is_empty() {
        parts.push("No installed provider skill folders found to repair.".to_string());
    }
    if !repaired.skipped.is_empty() {
        parts.push(format!(
            "Skipped {}: not valid JSON, and it holds your other settings too; fix it and re-run.",
            repaired.skipped.join(", ")
        ));
    }
    if !repaired.backups.is_empty() {
        let names: Vec<String> = repaired
            .backups
            .iter()
            .map(|b| rel_or(rt, cwd, b))
            .collect();
        parts.push(format!(
            "Backed up malformed manifest(s): {}.",
            names.join(", ")
        ));
    }
    if !hermes_wired
        && !pi_wired
        && !claude_plugin_wired
        && !dsh_wired
        && !HOOK_MANIFEST_TARGETS.iter().any(|target| target.provider != ".gemini" && target_is_wired(rt, cwd, target))
    {
        let user_dir = impeccable_context::context_cli::claude_config_dir(&rt.proc_cwd, &rt.env);
        parts.push(format!(
            "No design harness is wired. Checked Claude Code project skill {} and user launcher {}. Install the skill for your harness or fix the skipped settings, then run impeccable hooks on.",
            jsp::join(&[cwd, ".claude/skills/impeccable"]),
            jsp::join(&[&user_dir, "skills/impeccable/scripts/impeccable"]),
        ));
    }
    Ok(parts.join(" "))
}

struct Repaired {
    written: Vec<String>,
    already: Vec<String>,
    backups: Vec<String>,
    skipped: Vec<String>,
}

/// JS: repairHookManifests(cwd)
fn repair_hook_manifests(rt: &Runtime, cwd: &str, safe_only: bool) -> Result<Repaired, String> {
    let mut result = Repaired {
        written: vec![],
        already: vec![],
        backups: vec![],
        skipped: vec![],
    };
    let claude_plugin_wired = claude_plugin_hook_is_wired(rt, cwd);
    for target in HOOK_MANIFEST_TARGETS {
        if target.provider == ".claude" && claude_plugin_wired {
            continue;
        }
        if safe_only && target_is_wired(rt, cwd, target) {
            continue;
        }
        let mut dest = jsp::join(&[cwd, target.dest_rel]);
        if safe_only && exists(&dest) && read_manifest(&dest).is_none() {
            result.skipped.push(target.dest_rel.to_string());
            continue;
        }
        let shared_dest = target.shared_dest_rel.map(|s| jsp::join(&[cwd, s]));
        let project_skill = jsp::join(&[cwd, target.skill_rel]);
        let user_claude_dir = impeccable_context::context_cli::claude_config_dir(&rt.proc_cwd, &rt.env);
        let user_skill = if target.provider == ".claude" {
            jsp::join(&[&user_claude_dir, "skills", "impeccable"])
        } else if target.provider == ".agent" {
            jsp::join(&[&rt.homedir(), ".gemini", "config", "skills", "impeccable"])
        } else {
            jsp::join(&[&rt.homedir(), target.skill_rel])
        };
        let (skill_root, user_scoped) = if exists(&project_skill) {
            (project_skill, false)
        } else if matches!(target.provider, ".claude" | ".agent")
            // The launcher itself, not just the skill folder: a user hook
            // naming a missing launcher is a no-op, and switching to it would
            // prune a project hook that may still run another installation.
            && exists(&jsp::join(&[&user_skill, "scripts", "impeccable"]))
        {
            (user_skill, true)
        } else {
            continue;
        };
        let mut user_settings = target.user_settings;
        // The project manifest to prune once the user-scope hook is confirmed.
        let mut prune_after: Option<String> = None;
        if user_scoped {
            // A user-scope skill gets its hook where a user-scope install
            // writes it: the active Claude config dir, with the absolute launcher.
            // In the project only the gitignored `settings.local.json` loses
            // its Impeccable entries, and only after the user hook is written
            // or already present: an unreadable user file is skipped, and the
            // project hook is then the only one the machine has. The committed
            // `settings.json` belongs to the team and is never rewritten with
            // a home path.
            if target.provider == ".claude" {
                prune_after = Some(dest.clone());
                dest = jsp::join(&[&user_claude_dir, "settings.json"]);
                user_settings = true;
            } else {
                // Antigravity's global hooks file. The project
                // `.agents/hooks.json` is a shared workspace file and is left
                // as it is; with no project skill its entry is a guarded no-op.
                dest = jsp::join(&[&rt.homedir(), ".gemini", "config", "hooks.json"]);
            }
        } else if let Some(sd) = &shared_dest {
            if manifest_is_wired(sd, &(target.manifest)()) {
                prune_impeccable_hook_from_manifest(&dest)?;
                result.already.push(target.provider.to_string());
                continue;
            }
        }
        let fresh = if user_scoped && target.provider == ".agent" {
            impeccable_context::hook_wiring::antigravity_manifest_for_command(&user_antigravity_hook_command(&skill_root, rt.win32))
        } else if user_scoped {
            claude_manifest_for_command(&user_claude_hook_command(&skill_root, rt.win32))
        } else {
            (target.manifest)()
        };
        let mut next = fresh.clone();
        let mut had_comments = false;
        if exists(&dest) {
            match read_manifest(&dest) {
                Some((existing, commented)) => {
                    had_comments = commented;
                    next = merge_hook_manifests(&existing, &fresh);
                }
                // The user's whole settings file: never replace it.
                None if user_settings => {
                    result.skipped.push(if user_scoped { dest.clone() } else { target.dest_rel.to_string() });
                    continue;
                }
                None => {
                    let backup = format!("{dest}.bak");
                    std::fs::copy(&dest, &backup).map_err(|e| e.to_string())?;
                    result.backups.push(backup);
                }
            }
        }
        let serialized = format!("{}\n", json_pretty(&next));
        let current = if exists(&dest) {
            safe_read(&dest)
        } else {
            None
        };
        if current.as_deref() == Some(serialized.as_str()) {
            if let Some(project_manifest) = &prune_after {
                prune_impeccable_hook_from_manifest(project_manifest)?;
            }
            result.already.push(target.provider.to_string());
            continue;
        }
        backup_commented(&dest, had_comments)?;
        std::fs::create_dir_all(jsp::dirname(&dest)).map_err(|e| e.to_string())?;
        if user_settings {
            impeccable_common::fsx::write_atomic(&dest, serialized.as_bytes()).map_err(|e| e.to_string())?;
        } else {
            std::fs::write(&dest, serialized).map_err(|e| e.to_string())?;
        }
        if let Some(project_manifest) = &prune_after {
            prune_impeccable_hook_from_manifest(project_manifest)?;
        }
        result.written.push(target.provider.to_string());
    }
    Ok(result)
}

fn as_object(v: &Value) -> Map<String, Value> {
    match v {
        Value::Object(o) => o.clone(),
        _ => Map::new(),
    }
}

/// JS: mergeHookManifests(existing, fresh)
fn merge_hook_manifests(existing: &Value, fresh: &Value) -> Value {
    let existing_object = as_object(existing);
    let fresh_object = as_object(fresh);
    if impeccable_context::hook_markers::is_named_hook_manifest(fresh) {
        return Value::Object(impeccable_context::hook_markers::merge_named_hooks(
            &existing_object,
            &fresh_object,
            strip_impeccable_hook_entries,
        ));
    }
    let existing_hooks = obj_field(&existing_object, "hooks")
        .cloned()
        .unwrap_or_default();
    let fresh_hooks = obj_field(&fresh_object, "hooks")
        .cloned()
        .unwrap_or_default();
    let mut merged = existing_object.clone();
    merged.insert("hooks".into(), Value::Object(Map::new()));
    if let Some(v) = fresh_object.get("version") {
        merged.insert("version".into(), v.clone());
    }
    if let Some(d) = fresh_object.get("description") {
        merged.insert("description".into(), d.clone());
    } else if merged.get("description").and_then(Value::as_str) == Some(impeccable_context::hook_wiring::CLAUDE_MANIFEST_DESCRIPTION) {
        merged.shift_remove("description");
    }
    let mut events: Vec<String> = existing_hooks.keys().cloned().collect();
    for k in fresh_hooks.keys() {
        if !events.contains(k) {
            events.push(k.clone());
        }
    }
    let mut hooks = Map::new();
    for event in events {
        let preserved = strip_impeccable_hook_entries(existing_hooks.get(&event));
        let added: Vec<Value> = match fresh_hooks.get(&event) {
            Some(Value::Array(a)) => a.clone(),
            _ => vec![],
        };
        let mut merged_entries = preserved;
        merged_entries.extend(added);
        if !merged_entries.is_empty() {
            hooks.insert(event, Value::Array(merged_entries));
        }
    }
    merged.insert("hooks".into(), Value::Object(hooks));
    Value::Object(merged)
}

/// A manifest parsed with comments tolerated (Gemini's `settings.json`
/// allows them); the flag says a rewrite would drop comments.
fn read_manifest(path: &str) -> Option<(Value, bool)> {
    impeccable_context::hook_markers::parse_manifest_jsonc(&safe_read(path)?)
}

/// Keep the original of a commented manifest before the JSON writer drops
/// its comments.
fn backup_commented(path: &str, had_comments: bool) -> Result<(), String> {
    if had_comments {
        std::fs::copy(path, format!("{path}.bak")).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// JS: fileHasImpeccableHookMarker(filePath)
fn file_has_impeccable_hook_marker(path: &str) -> bool {
    if !exists(path) {
        return false;
    }
    let Some((parsed, _)) = read_manifest(path) else {
        return false;
    };
    let Value::Object(o) = parsed else {
        return false;
    };
    match impeccable_context::hook_markers::manifest_hook_subtree(&Value::Object(o)) {
        Some(h @ (Value::Object(_) | Value::Array(_))) => value_has_impeccable_hook_marker(&h),
        _ => false,
    }
}

/// JS: valueHasImpeccableHookMarker(value)
fn value_has_impeccable_hook_marker(value: &Value) -> bool {
    match value {
        Value::String(s) => impeccable_context::hook_markers::is_impeccable_hook_command(s),
        Value::Array(a) => a.iter().any(value_has_impeccable_hook_marker),
        Value::Object(o) => o.values().any(value_has_impeccable_hook_marker),
        _ => false,
    }
}

fn marker_in(entry: &Map<String, Value>, key: &str) -> bool {
    entry
        .get(key)
        .map(value_has_impeccable_hook_marker)
        .unwrap_or(false)
}

/// JS: stripImpeccableHookEntry(entry) — `None` drops the entry.
fn strip_impeccable_hook_entry(entry: &Value) -> Option<Value> {
    let Value::Object(e) = entry else {
        // JS: `!entry || typeof entry !== 'object'` returns the entry as-is
        // (a null/primitive survives until `.filter(Boolean)`; an array is
        // an object with none of the inspected keys and no `hooks` array).
        return Some(entry.clone());
    };
    if marker_in(e, "command")
        || marker_in(e, "commandWindows")
        || marker_in(e, "args")
        || marker_in(e, "bash")
        || marker_in(e, "powershell")
    {
        return None;
    }
    let Some(Value::Array(hooks)) = e.get("hooks") else {
        return Some(entry.clone());
    };
    let stripped: Vec<Value> = hooks
        .iter()
        .filter_map(strip_impeccable_hook_entry)
        .filter(|v| truthy_json(v))
        .collect();
    if stripped.is_empty() && hooks.iter().any(value_has_impeccable_hook_marker) {
        return None;
    }
    let mut out = e.clone();
    out.insert("hooks".into(), Value::Array(stripped));
    Some(Value::Object(out))
}

/// JS `.filter(Boolean)` on the mapped entries.
fn truthy_json(v: &Value) -> bool {
    crate::util::truthy_value(Some(v))
}

/// JS: stripImpeccableHookEntries(entries)
fn strip_impeccable_hook_entries(entries: Option<&Value>) -> Vec<Value> {
    match entries {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(strip_impeccable_hook_entry)
            .filter(|v| truthy_json(v))
            .collect(),
        _ => vec![],
    }
}

/// JS: pruneImpeccableHookFromManifest(manifestPath)
fn prune_impeccable_hook_from_manifest(path: &str) -> Result<bool, String> {
    if !file_has_impeccable_hook_marker(path) {
        return Ok(false);
    }
    let Some((parsed, had_comments)) = read_manifest(path) else {
        return Ok(false);
    };
    backup_commented(path, had_comments)?;
    let parsed = as_object(&parsed);
    let existing_hooks = obj_field(&parsed, "hooks").cloned().unwrap_or_default();
    let mut cleaned = Map::new();
    for (event, entries) in &existing_hooks {
        let kept = strip_impeccable_hook_entries(Some(entries));
        if !kept.is_empty() {
            cleaned.insert(event.clone(), Value::Array(kept));
        }
    }
    let mut next = parsed.clone();
    if !parsed.contains_key("hooks") {
        // Antigravity named hooks (`file_has_impeccable_hook_marker` already
        // confirmed the shape): strip entry by entry, keep everything else.
        next = impeccable_context::hook_markers::strip_named_hooks(&parsed, strip_impeccable_hook_entries);
    } else if !cleaned.is_empty() {
        next.insert("hooks".into(), Value::Object(cleaned));
    } else {
        next.shift_remove("hooks");
        next.shift_remove("description");
        next.shift_remove("version");
    }
    if next.is_empty() {
        let _ = std::fs::remove_file(path);
    } else {
        std::fs::write(path, format!("{}\n", json_pretty(&Value::Object(next))))
            .map_err(|e| e.to_string())?;
    }
    Ok(true)
}

fn normalize_rule(rule: &str) -> String {
    js::to_lower_case(js::trim(rule))
}

/// JS: parseIgnoreRuleArgs(args)
fn parse_ignore_rule_args(args: &[String]) -> Result<(String, bool), String> {
    let mut positionals: Vec<String> = Vec::new();
    let mut all_values = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--all-values" {
            all_values = true;
        } else if arg == "--reason" {
            while i + 1 < args.len() && !args[i + 1].starts_with("--") {
                i += 1;
            }
        } else if arg.starts_with("--reason=") {
            // accepted, discarded
        } else if arg.starts_with("--") {
            return Err(format!("Unknown ignore-rule flag: {arg}"));
        } else {
            positionals.push(arg.to_string());
        }
        i += 1;
    }
    Ok((
        normalize_rule(positionals.first().map(String::as_str).unwrap_or("")),
        all_values,
    ))
}

/// JS: addIgnoreRule(cwd, args)
fn add_ignore_rule(rt: &Runtime, cwd: &str, args: &[String]) -> Result<String, String> {
    let (rule, all_values) = parse_ignore_rule_args(args)?;
    let cmd = &rt.impeccable_command;
    if rule.is_empty() {
        return Err(format!(
            "Pass a rule id, e.g. {cmd} hooks ignore-rule side-tab"
        ));
    }
    if rule == "overused-font" && !all_values {
        return Err(format!("overused-font is value-specific by default. Use {cmd} hooks ignore-value overused-font <font> for a confirmed font, or {cmd} hooks ignore-rule overused-font --all-values only when the user asked to ignore overused fonts generally."));
    }
    let mut config = merge_detector_config(Some(&read_raw_detector_config(cwd, false)), None);
    let mut rules = string_array(config.get("ignoreRules")).unwrap_or_default();
    if !rules.contains(&rule) {
        rules.push(rule.clone());
    }
    config.insert(
        "ignoreRules".into(),
        Value::Array(rules.iter().cloned().map(Value::String).collect()),
    );
    write_detector_config(rt, cwd, &config, false)?;
    Ok(format!(
        "Added \"{rule}\" to detector.ignoreRules. Current: {}",
        rules.join(", ")
    ))
}

/// JS: parseIgnoreFileArgs(args)
fn parse_ignore_file_args(args: &[String]) -> Result<(Option<String>, bool), String> {
    let mut positionals: Vec<String> = Vec::new();
    let mut shared = false;
    let mut local = false;
    for arg in args {
        if arg == "--shared" {
            shared = true;
        } else if arg == "--local" {
            local = true;
        } else if arg == "--reason" || arg.starts_with("--reason=") {
            return Err("--reason is not supported for ignore-file because detector.ignoreFiles stores globs only; use ignore-value when a documented rule-specific exception fits".to_string());
        } else if arg.starts_with("--") {
            return Err(format!("Unknown ignore-file flag: {arg}"));
        } else {
            positionals.push(arg.clone());
        }
    }
    if shared && local {
        return Err("Pass only one scope flag: --shared or --local".to_string());
    }
    if positionals.len() > 1 {
        return Err("Pass exactly one glob to ignore-file".to_string());
    }
    Ok((positionals.into_iter().next(), local))
}

/// JS: addIgnoreFile(cwd, args)
fn add_ignore_file(rt: &Runtime, cwd: &str, args: &[String]) -> Result<String, String> {
    let (glob, local) = parse_ignore_file_args(args)?;
    let glob = match glob {
        Some(g) if !g.is_empty() => g,
        _ => {
            return Err(format!(
                "Pass a glob, e.g. {} hooks ignore-file \"src/legacy/**\"",
                rt.impeccable_command
            ))
        }
    };
    let mut config = merge_detector_config(Some(&read_raw_detector_config(cwd, local)), None);
    let mut files = string_array(config.get("ignoreFiles")).unwrap_or_default();
    if !files.contains(&glob) {
        files.push(glob.clone());
    }
    config.insert(
        "ignoreFiles".into(),
        Value::Array(files.iter().cloned().map(Value::String).collect()),
    );
    let target = write_detector_config(rt, cwd, &config, local)?;
    let scope = if local {
        "local detector.ignoreFiles"
    } else {
        "shared detector.ignoreFiles"
    };
    Ok(format!(
        "Added \"{glob}\" to {scope} ({}). Current: {}",
        rel_or(rt, cwd, &target),
        files.join(", ")
    ))
}

/// JS: requireGlob(raw, flag)
fn require_glob(raw: &str, flag: &str) -> Result<String, String> {
    let glob = js::trim(raw);
    if glob.is_empty() {
        return Err(format!("{flag} requires a non-empty glob"));
    }
    if glob.starts_with("--") {
        return Err(format!("{flag} requires a glob, got the flag {glob}"));
    }
    Ok(glob.to_string())
}

struct IgnoreValueArgs {
    rule: String,
    value: String,
    files: Vec<String>,
    shared: bool,
    local: bool,
    reason: String,
}

/// JS: parseIgnoreValueArgs(args)
fn parse_ignore_value_args(args: &[String]) -> Result<IgnoreValueArgs, String> {
    let mut positionals: Vec<String> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    let mut shared = false;
    let mut local = false;
    let mut reason = String::new();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--shared" {
            shared = true;
        } else if arg == "--local" {
            local = true;
        } else if arg == "--reason" {
            let mut chunks: Vec<String> = Vec::new();
            while i + 1 < args.len() && !args[i + 1].starts_with("--") {
                i += 1;
                chunks.push(args[i].clone());
            }
            reason = js::trim(&chunks.join(" ")).to_string();
        } else if let Some(r) = arg.strip_prefix("--reason=") {
            reason = js::trim(r).to_string();
        } else if arg == "--file" || arg == "--files" {
            if i + 1 >= args.len() {
                return Err(format!("{arg} requires a glob"));
            }
            i += 1;
            files.push(require_glob(&args[i], arg)?);
        } else if let Some(g) = arg.strip_prefix("--file=") {
            files.push(require_glob(g, "--file")?);
        } else if let Some(g) = arg.strip_prefix("--files=") {
            files.push(require_glob(g, "--files")?);
        } else if arg.starts_with("--") {
            return Err(format!("Unknown ignore-value flag: {arg}"));
        } else {
            positionals.push(arg.to_string());
        }
        i += 1;
    }
    let rule = positionals.first().cloned().unwrap_or_default();
    let value_parts: Vec<String> = positionals.iter().skip(1).cloned().collect();
    let mut uniq = unique(files.into_iter().filter(|f| !f.is_empty()).collect());
    uniq.sort_by(|a, b| js_str_cmp(a, b));
    Ok(IgnoreValueArgs {
        rule: js::to_lower_case(js::trim(&rule)),
        value: normalize_ignore_value_str(&value_parts.join(" ")),
        files: uniq,
        shared,
        local,
        reason,
    })
}

/// JS: addIgnoreValue(cwd, args)
fn add_ignore_value(rt: &Runtime, cwd: &str, args: &[String]) -> Result<String, String> {
    let parsed = parse_ignore_value_args(args)?;
    let cmd = &rt.impeccable_command;
    if parsed.rule.is_empty() || parsed.value.is_empty() {
        return Err(format!(
            "Pass a rule id and value, e.g. {cmd} hooks ignore-value overused-font Inter"
        ));
    }
    if parsed.shared && parsed.local {
        return Err("Pass only one scope flag: --shared or --local".to_string());
    }
    if parsed.value == "*" && parsed.files.is_empty() {
        let project_wide = if parsed.rule == "overused-font" {
            format!("{cmd} hooks ignore-rule {} --all-values", parsed.rule)
        } else {
            format!("{cmd} hooks ignore-rule {}", parsed.rule)
        };
        return Err(format!("Wildcard value ignores must be scoped with --file <glob>, e.g. {cmd} hooks ignore-value design-system-font-size \"*\" --file \"src/widget.js\". To suppress the rule project-wide use {project_wide}."));
    }
    // JS: refuse inert exact entries — a value the extractor can never
    // produce for this rule would silently match nothing (upstream be87f5eb,
    // issue #662). Shared with `ignores add-value` via impeccable-detect.
    if parsed.value != "*"
        && impeccable_detect::config::synthetic_ignore_value(&parsed.rule, &parsed.value).is_empty()
    {
        return Err(format!(
            "{rule} has no extractable ignore value. Use {cmd} hooks ignore-value {rule} \"*\" --file <glob> to suppress it in matching files.",
            rule = parsed.rule
        ));
    }
    let local = parsed.local;
    let mut config = merge_detector_config(Some(&read_raw_detector_config(cwd, local)), None);
    let mut probe = Map::new();
    probe.insert("rule".into(), Value::String(parsed.rule.clone()));
    probe.insert("value".into(), Value::String(parsed.value.clone()));
    probe.insert(
        "files".into(),
        Value::Array(parsed.files.iter().cloned().map(Value::String).collect()),
    );
    let key = ignore_value_entry_key_json(&probe);
    let mut entries: Vec<Value> = match config.get("ignoreValues") {
        Some(Value::Array(a)) => a.clone(),
        _ => vec![],
    };
    let existing_idx = entries.iter().position(|e| {
        e.as_object()
            .map(|o| ignore_value_entry_key_json(o) == key)
            .unwrap_or(false)
    });
    match existing_idx {
        Some(idx) => {
            if !parsed.reason.is_empty() {
                if let Some(o) = entries[idx].as_object_mut() {
                    o.insert("reason".into(), Value::String(parsed.reason.clone()));
                }
            }
        }
        None => {
            let mut entry = Map::new();
            entry.insert("rule".into(), Value::String(parsed.rule.clone()));
            entry.insert("value".into(), Value::String(parsed.value.clone()));
            if !parsed.files.is_empty() {
                entry.insert(
                    "files".into(),
                    Value::Array(parsed.files.iter().cloned().map(Value::String).collect()),
                );
            }
            entry.insert("createdAt".into(), Value::String(iso_now()));
            if !parsed.reason.is_empty() {
                entry.insert("reason".into(), Value::String(parsed.reason.clone()));
            }
            entries.push(Value::Object(entry));
        }
    }
    config.insert("ignoreValues".into(), Value::Array(entries));
    let target = write_detector_config(rt, cwd, &config, local)?;
    let scope = if local {
        "local detector.ignoreValues"
    } else {
        "shared detector.ignoreValues"
    };
    let scope_suffix = if parsed.files.is_empty() {
        String::new()
    } else {
        format!(" scoped to {}", parsed.files.join(", "))
    };
    Ok(format!(
        "Added {}={}{scope_suffix} to {scope} ({}).",
        parsed.rule,
        parsed.value,
        rel_or(rt, cwd, &target)
    ))
}

/// JS: reset(cwd)
fn reset(rt: &Runtime, cwd: &str) -> String {
    let mut removed: Vec<String> = Vec::new();
    for file_path in [get_config_path(cwd), get_local_config_path(cwd)] {
        let raw = read_raw_config_file(&file_path).raw;
        let Some(Value::Object(raw)) = raw else {
            continue;
        };
        if !raw.contains_key("hook") && !raw.contains_key("detector") {
            continue;
        }
        let mut rest = raw.clone();
        rest.shift_remove("hook");
        rest.shift_remove("detector");
        let ok = if rest.is_empty() {
            std::fs::remove_file(&file_path).is_ok()
        } else {
            std::fs::write(
                &file_path,
                format!("{}\n", json_pretty(&Value::Object(rest))),
            )
            .is_ok()
        };
        if ok {
            removed.push(rel_or(rt, cwd, &file_path));
        }
    }
    for file_path in [get_cache_path(cwd), get_pending_path(cwd)] {
        if exists(&file_path) && std::fs::remove_file(&file_path).is_ok() {
            removed.push(rel_or(rt, cwd, &file_path));
        }
    }
    if crate::hook_sessions::clear_project_state(rt, cwd) > 0 {
        removed.push("session state".to_string());
    }
    // JS #668: `on` writes three things: config, consent, and hook entries in
    // the provider manifests. Reset must undo all three (issue #512), or a
    // leftover manifest entry keeps invoking the hook after the config was
    // deleted. destRel only (the local manifest `on` writes); never the
    // team-shared sharedDestRel. No skill-folder gate: a reset mid-uninstall is
    // exactly the case that needs the prune. The manifest entries are the
    // launcher-era shape the engine writes (`impeccable hook ...`), not the old
    // `node hook.mjs` form; prune_impeccable_hook_from_manifest keys on the
    // impeccable marker, so it removes whichever form is present.
    let mut pruned: Vec<String> = Vec::new();
    for target in HOOK_MANIFEST_TARGETS {
        let dest = jsp::join(&[cwd, target.dest_rel]);
        if let Ok(true) = prune_impeccable_hook_from_manifest(&dest) {
            pruned.push(target.provider.to_string());
        }
    }
    // Retired `.grok` cleanup: still prune leftover Impeccable hook entries on reset.
    let retired_grok = jsp::join(&[cwd, ".grok/hooks/impeccable.json"]);
    if let Ok(true) = prune_impeccable_hook_from_manifest(&retired_grok) {
        pruned.push(".grok".to_string());
    }
    let mut parts: Vec<String> = Vec::new();
    if !removed.is_empty() {
        parts.push(format!(
            "Reset design hook config and cache (removed: {}).",
            removed.join(", ")
        ));
    }
    if !pruned.is_empty() {
        parts.push(format!("Removed hook entries from: {}.", pruned.join(", ")));
    }
    if parts.is_empty() {
        "No hook config or cache to remove. Already at defaults.".to_string()
    } else {
        parts.join(" ")
    }
}

/// Stage a self-contained hook launcher under `<impeccable_home>/codex-hooks/`
/// pointing at a verified copy of the running engine binary so hooks survive
/// plugin cache updates and ephemeral `npx` cache evictions without creating a
/// duplicate `$impeccable` skill directory.
fn stage_codex_hook_launcher(env: &impeccable_context::util::Env) -> Result<String, String> {
    let root = impeccable_context::openai_plugin::staged_codex_hooks_root(env)
        .ok_or_else(|| "Could not determine user home directory.".to_string())?;
    let launcher = impeccable_context::openai_plugin::staged_codex_hook_launcher_path(env)
        .ok_or_else(|| "Could not determine hook launcher path.".to_string())?;
    let exe = std::env::current_exe().map_err(|e| format!("Could not resolve engine binary: {e}"))?;
    let bin_dir = jsp::join(&[&root, "bin"]);
    let scripts_dir = jsp::join(&[&root, "skills", "impeccable", "scripts"]);
    std::fs::create_dir_all(&bin_dir).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&scripts_dir).map_err(|e| e.to_string())?;

    let bin_name = if cfg!(windows) { "impeccable.exe" } else { "impeccable" };
    let staged_bin = jsp::join(&[&bin_dir, bin_name]);
    let tmp_bin = jsp::join(&[&bin_dir, &format!(".impeccable.tmp.{}", std::process::id())]);
    std::fs::copy(&exe, &tmp_bin).map_err(|e| format!("Could not stage engine binary: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp_bin, std::fs::Permissions::from_mode(0o755));
    }
    std::fs::rename(&tmp_bin, &staged_bin)
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp_bin);
            format!("Could not finalize staged engine binary: {e}")
        })?;

    let posix_bin_escaped = staged_bin.replace('\'', "'\\''");
    let posix_wrapper = format!("#!/bin/sh\nexec '{posix_bin_escaped}' \"$@\"\n");
    std::fs::write(&launcher, posix_wrapper).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755));
    }

    let win_launcher = format!("{launcher}.cmd");
    let win_bin = staged_bin.replace('/', "\\");
    let win_wrapper = format!("@echo off\r\n\"{win_bin}\" %*\r\n");
    std::fs::write(&win_launcher, win_wrapper).map_err(|e| e.to_string())?;

    Ok(launcher)
}

/// Install or refresh Impeccable's user-level Codex hooks (`PostToolUse` + `Stop`)
/// into `$CODEX_HOME/hooks.json` (default `~/.codex/hooks.json`), merging with
/// any existing hooks and leaving Codex's own `/hooks` trust prompt to the user.
fn install_codex_hooks(cwd: &str, env: &impeccable_context::util::Env) -> Result<String, String> {
    let dest = impeccable_context::openai_plugin::codex_hooks_manifest_path(cwd, env)
        .ok_or_else(|| "Could not determine Codex home directory.".to_string())?;
    let launcher = stage_codex_hook_launcher(env)?;
    let fresh = impeccable_context::hook_wiring::codex_manifest_for_launcher(&launcher);

    if let Some(parent) = std::path::Path::new(&dest).parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    let mut next = fresh.clone();
    let mut backup_note = String::new();
    if exists(&dest) {
        match read_manifest(&dest) {
            Some((existing, _commented)) => {
                next = merge_hook_manifests(&existing, &fresh);
            }
            None => {
                let backup = format!("{dest}.bak");
                std::fs::copy(&dest, &backup).map_err(|e| e.to_string())?;
                backup_note = format!(" Backed up unreadable manifest to {backup}.");
            }
        }
    }

    let serialized = format!("{}\n", json_pretty(&next));
    let current = if exists(&dest) { safe_read(&dest) } else { None };
    let already = current.as_deref() == Some(serialized.as_str());
    if !already {
        std::fs::write(&dest, serialized).map_err(|e| e.to_string())?;
    }
    impeccable_context::openai_plugin::clear_offer_declined(env);

    let undo_pkg = env
        .get("IMPECCABLE_CLI_VERSION")
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
        .map(|v| format!("impeccable@{v}"))
        .unwrap_or_else(|| "impeccable".to_string());

    if already {
        Ok(format!(
            "Impeccable design hooks are already installed in {dest}. Approve them in Codex's `/hooks` prompt if you haven't yet. Undo anytime with `npx -y {undo_pkg} hooks uninstall-codex`."
        ))
    } else {
        Ok(format!(
            "Installed Impeccable design hooks into {dest}.{backup_note} Approve them in Codex's `/hooks` prompt to enable them. Undo anytime with `npx -y {undo_pkg} hooks uninstall-codex`."
        ))
    }
}

/// Remove Impeccable's user-level Codex hooks from `$CODEX_HOME/hooks.json`
/// (preserving all other user hooks) and delete the staged hook launcher.
fn uninstall_codex_hooks(cwd: &str, env: &impeccable_context::util::Env) -> Result<String, String> {
    let dest = impeccable_context::openai_plugin::codex_hooks_manifest_path(cwd, env)
        .ok_or_else(|| "Could not determine Codex home directory.".to_string())?;
    let pruned = prune_impeccable_hook_from_manifest(&dest)?;
    let mut removed_dir = false;
    if let Some(root) = impeccable_context::openai_plugin::staged_codex_hooks_root(env) {
        if std::path::Path::new(&root).exists() {
            std::fs::remove_dir_all(&root).map_err(|e| e.to_string())?;
            removed_dir = true;
        }
    }
    if pruned || removed_dir {
        Ok(format!("Removed Impeccable design hooks from {dest}."))
    } else {
        Ok(format!("No Impeccable design hooks found in {dest}."))
    }
}

/// Record that the user declined the one-time Codex plugin hook install offer.
fn decline_codex_offer(env: &impeccable_context::util::Env) -> Result<String, String> {
    impeccable_context::openai_plugin::record_offer_declined(env)?;
    Ok("Got it — Impeccable will not ask to install Codex design hooks again.".to_string())
}

/// `impeccable hooks [action] [args...]` (hook-admin.mjs main). Returns the exit code.
pub fn run(rt: &Runtime, args: &[String], io: &mut impeccable_common::Io) -> i32 {
    let action = js::to_lower_case(
        args.first()
            .map(String::as_str)
            .filter(|a| !a.is_empty())
            .unwrap_or("status"),
    );
    let rest: Vec<String> = args.iter().skip(1).cloned().collect();
    let cwd = rt.proc_cwd.clone();
    let wants_help = rest.iter().any(|a| a == "-h" || a == "--help");
    let out = match action.as_str() {
        "install-codex" if wants_help => Ok(
            "Usage: impeccable hooks install-codex\n\nInstall Impeccable's user-level Codex design hooks (PostToolUse + Stop) into $CODEX_HOME/hooks.json (default ~/.codex/hooks.json) and stage the hook binary under ~/.impeccable/codex-hooks/ without duplicating the plugin skill. Existing user hooks are preserved. Undo anytime with `impeccable hooks uninstall-codex`.".to_string()
        ),
        "uninstall-codex" if wants_help => Ok(
            "Usage: impeccable hooks uninstall-codex\n\nRemove Impeccable's user-level Codex design hooks from $CODEX_HOME/hooks.json (preserving all other user hooks) and delete ~/.impeccable/codex-hooks/.".to_string()
        ),
        "decline-codex-offer" if wants_help => Ok(
            "Usage: impeccable hooks decline-codex-offer\n\nRecord in ~/.impeccable/codex-plugin-hooks.json that you do not want the one-time Codex plugin hook install offer shown again.".to_string()
        ),
        "install-codex" => install_codex_hooks(&cwd, &rt.env),
        "uninstall-codex" => uninstall_codex_hooks(&cwd, &rt.env),
        "decline-codex-offer" => decline_codex_offer(&rt.env),
        _ => {
            if !ACTIONS.contains(&action.as_str()) {
                io.err(&format!(
                    "Unknown action: {action}\nValid: {}\n",
                    ACTIONS.join(", ")
                ));
                return 1;
            }
            match action.as_str() {
                "status" => Ok(status_report(rt, &cwd)),
                "on" => set_enabled(rt, &cwd, true),
                "off" => set_enabled(rt, &cwd, false),
                "ignore-rule" => add_ignore_rule(rt, &cwd, &rest),
                "ignore-file" => add_ignore_file(rt, &cwd, &rest),
                "ignore-value" => add_ignore_value(rt, &cwd, &rest),
                "reset" => Ok(reset(rt, &cwd)),
                _ => Ok(String::new()),
            }
        }
    };
    match out {
        Ok(text) => {
            io.out(&format!("{text}\n"));
            0
        }
        Err(message) => {
            io.err(&format!("Error: {message}\n"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_user_claude_hook_command_uses_forward_slashes() {
        assert_eq!(
            super::user_claude_hook_command(r"C:\Users\a b\.claude\skills\impeccable", true),
            r#"[ ! -f "C:/Users/a b/.claude/skills/impeccable/scripts/impeccable" ] || "C:/Users/a b/.claude/skills/impeccable/scripts/impeccable" hook"#
        );
    }

    #[test]
    fn install_and_uninstall_codex_hooks_merge_idempotently_and_preserve_user_hooks() {
        let tmp = std::env::temp_dir().join(format!("imp-codex-hooks-admin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let codex_home = tmp.join("codex-home");
        let imp_home = tmp.join("imp-home");
        std::fs::create_dir_all(&codex_home).unwrap();
        let hooks_path = codex_home.join("hooks.json");
        let config_path = codex_home.join("config.toml");
        std::fs::write(&config_path, "# user config untouched\n").unwrap();
        std::fs::write(
            &hooks_path,
            serde_json::to_string_pretty(&serde_json::json!({
                "hooks": {
                    "PostToolUse": [
                        {
                            "matcher": "Bash",
                            "hooks": [{ "type": "command", "command": "echo user-hook" }]
                        }
                    ]
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let mut env = impeccable_context::util::Env::new();
        env.insert("CODEX_HOME".into(), codex_home.to_string_lossy().into_owned());
        env.insert("IMPECCABLE_HOME".into(), imp_home.to_string_lossy().into_owned());
        env.insert("IMPECCABLE_CLI_VERSION".into(), "4.13.8".into());
        let cwd = tmp.to_string_lossy().into_owned();

        // --help prints usage and never mutates hooks.json or stages files.
        let before_help = std::fs::read_to_string(&hooks_path).unwrap();
        let html = impeccable_detect::MissingHtmlEngine;
        let rt = crate::Runtime::new(cwd.clone(), env.clone(), "$impeccable".into(), "impeccable", &html);
        let (mut io, cap) = impeccable_common::Io::captured("", std::path::PathBuf::from(&cwd), env.clone());
        let code = super::run(&rt, &["install-codex".into(), "--help".into()], &mut io);
        assert_eq!(code, 0);
        let help_out = String::from_utf8_lossy(&cap.stdout.borrow()).into_owned();
        assert!(help_out.contains("Usage: impeccable hooks install-codex"), "{help_out}");
        assert_eq!(std::fs::read_to_string(&hooks_path).unwrap(), before_help);
        assert!(!imp_home.join("codex-hooks").exists());

        // Decline is remembered, then install clears it.
        super::decline_codex_offer(&env).unwrap();
        assert!(impeccable_context::openai_plugin::offer_declined(&env));

        // First install merges with existing hooks and leaves config.toml untouched.
        let msg1 = super::install_codex_hooks(&cwd, &env).unwrap();
        assert!(msg1.contains("Installed Impeccable design hooks"), "{msg1}");
        assert!(msg1.contains("/hooks"), "{msg1}");
        assert!(msg1.contains("npx -y impeccable@4.13.8 hooks uninstall-codex"), "{msg1}");
        assert!(!impeccable_context::openai_plugin::offer_declined(&env));
        assert_eq!(std::fs::read_to_string(&config_path).unwrap(), "# user config untouched\n");
        let after1 = std::fs::read_to_string(&hooks_path).unwrap();
        assert!(after1.contains("echo user-hook"), "{after1}");
        assert!(after1.contains("skills/impeccable/scripts/impeccable"), "{after1}");
        assert!(after1.contains("\"Stop\""), "{after1}");

        // Second install is idempotent and produces identical hooks.json.
        let msg2 = super::install_codex_hooks(&cwd, &env).unwrap();
        assert!(msg2.contains("already installed"), "{msg2}");
        assert_eq!(std::fs::read_to_string(&hooks_path).unwrap(), after1);

        // Single-command uninstall removes Impeccable hooks and staged dir, keeping user hooks.
        let msg3 = super::uninstall_codex_hooks(&cwd, &env).unwrap();
        assert!(msg3.contains("Removed Impeccable design hooks"), "{msg3}");
        let after_rm = std::fs::read_to_string(&hooks_path).unwrap();
        assert!(after_rm.contains("echo user-hook"), "{after_rm}");
        assert!(!after_rm.contains("skills/impeccable/scripts/impeccable"), "{after_rm}");
        assert!(!imp_home.join("codex-hooks").exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
