//! JS: skill/scripts/hook-lib.mjs. The shared library behind `hook`,
//! `hook-before-edit`, and `hooks` (hook-admin): constants, config, the
//! session cache, harness detection and event normalization, target
//! expansion, finding filtering, rendering, and the audit log.
//!
//! Everything that reaches stdout or a file goes through JS string semantics
//! (UTF-16 lengths, `String()` coercions) so the goldens match byte for byte.

use std::collections::HashMap;
use std::rc::Rc;

use impeccable_core::findings::Finding;
use impeccable_core::js;
use impeccable_detect::config::{
    extract_finding_ignore_value, filter_detection_findings, matches_any_glob,
    normalize_ignore_rule, normalize_ignore_value, normalize_ignore_value_entries, DetectionConfig,
    IgnoreValueEntry,
};
pub use impeccable_detect::config::{
    match_configured_extension, merge_extensions, normalize_extension_entries, ExtensionEntry,
};
use impeccable_detect::design_system::{load_design_system_for_cwd, resolve_design_md_path, resolve_design_sidecar_path, DesignSystem};
use impeccable_detect::detect_text::{detect_text, TextOptions};
use impeccable_detect::engines::{HtmlEngine, ScanOptions};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{Map, Value};

use crate::util::{
    exists, iso_now, js_str_cmp, js_string, jsp, map_set, now_value, obj_field, safe_read,
    safe_read_json, slice_prefix, slice_utf16, str_field, truthy_value, utf16_len,
};

pub const ENVELOPE_PREFIX: &str = "[impeccable@1]";

pub const ALLOWED_EXTS: &[&str] = &[
    ".tsx", ".jsx", ".html", ".htm", ".vue", ".svelte", ".astro", ".css", ".scss", ".sass",
    ".less", ".ts", ".js",
];

/// Plain scripts: mostly not UI (a server, a CLI, a config file), so the hook
/// scans them only in a project that uses Impeccable (#1237). Markup, style
/// and component files are UI wherever they are.
pub const PLAIN_SCRIPT_EXTS: &[&str] = &[".ts", ".js"];

/// Whether `root` uses Impeccable: a PRODUCT.md or DESIGN.md where context
/// resolution looks (the root, `.agents/context`, `docs`), or an `.impeccable`
/// folder, at `root` or at the project and repo roots context resolution
/// inherits from (a monorepo app with its own package.json takes the
/// workspace root's DESIGN.md). A few stats, then one project resolution,
/// paid only for a plain script.
pub fn uses_impeccable(root: &str, env: &HashMap<String, String>) -> bool {
    if marks_impeccable(root) {
        return true;
    }
    let project = impeccable_context::context::resolve_project(
        root,
        &impeccable_context::target_args::TargetOptions::default(),
        env,
    );
    let inherited = [project.project_root.as_str(), project.repo_root.as_str()]
        .into_iter()
        .any(|dir| dir != root && marks_impeccable(dir));
    inherited
}

fn marks_impeccable(root: &str) -> bool {
    use impeccable_context::context::{DESIGN_NAMES, FALLBACK_DIRS, PRODUCT_NAMES};
    if exists(&jsp::join(&[root, ".impeccable"])) {
        return true;
    }
    std::iter::once(root.to_string())
        .chain(FALLBACK_DIRS.iter().map(|d| jsp::join(&[root, d])))
        .any(|dir| PRODUCT_NAMES.iter().chain(DESIGN_NAMES.iter()).any(|name| exists(&jsp::join(&[&dir, name]))))
}

/// False for a plain script (not claimed by a configured extension) in a
/// project that does not use Impeccable.
pub fn plain_script_out_of_scope(ext: &str, configured: bool, root: &str, env: &HashMap<String, String>) -> bool {
    !configured && PLAIN_SCRIPT_EXTS.contains(&ext) && !uses_impeccable(root, env)
}

pub const ACK_EXTS: &[&str] = &[
    ".tsx", ".jsx", ".html", ".htm", ".vue", ".svelte", ".astro", ".css", ".scss", ".sass", ".less",
];

const WS: &str = impeccable_core::js::WS;

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: Lazy<Regex> = Lazy::new(|| Regex::new(&$pat).expect(stringify!($name)));
    };
}

// JS: SENSITIVE_PATH (case-insensitive). The lookahead `(?=[._-])` in the
// secret/credential branch is rewritten as an optional consuming
// `[._-][^/\\]*` before the final `\.ext$`, which accepts the same strings.
re!(
    SENSITIVE_PATH_RE,
    [
        r"(?:^|[/\\])\.env(?:\.|$)",
        r"(?:^|[/\\])\.git(?:[/\\]|$)",
        r"(?:^|[/\\])id_rsa(?:$|[._-])[^/\\]*$",
        r"(?:^|[/\\])[^/\\]*\.pem$",
        r"(?:^|[/\\])(?:[^/\\]*[._-])?(?:secret|secrets|credential|credentials)(?:[._-][^/\\]*)?\.(?:json|ya?ml|toml|ini|conf|config|env|txt|key|cert|crt|pem|js|ts)$",
    ]
    .iter()
    .map(|p| format!("(?i:{p})"))
    .collect::<Vec<_>>()
    .join("|")
);


pub fn is_sensitive_path(p: &str) -> bool {
    SENSITIVE_PATH_RE.is_match(p)
}

/// Lives in `impeccable-detect` so `detect --changed` skips the same paths.
pub use impeccable_detect::file_system::is_generated_path;

/// JS: truthy(value) — `/^(1|true|yes|on)$/i` on a string (no trim).
pub fn truthy(value: Option<&str>) -> bool {
    matches!(
        value.map(|v| v.to_ascii_lowercase()).as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

/// JS: depthIsSet(value)
pub fn depth_is_set(value: Option<&str>) -> bool {
    let Some(v) = value else { return false };
    let text = js::trim(v);
    if text.is_empty() {
        return false;
    }
    if truthy(Some(text)) {
        return true;
    }
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) && text.bytes().any(|b| b != b'0')
}

/// The immediate tier, owned by the registry so wasm consumers can read the
/// same list without linking this native-only crate.
pub use impeccable_core::registry::IMMEDIATE_TIER_RULES;

/// A legacy id fallback that keeps older detector findings recognizable when
/// they carry neither the runtime flag nor the canonical advisory severity.
/// Current findings are classified by their serialized metadata (#709).
pub const ADVISORY_RULES: &[&str] = &["em-dash-overuse"];

/// JS: isAdvisoryFinding(finding)
pub fn is_advisory_finding(f: &Finding) -> bool {
    let id = normalize_ignore_rule(&f.antipattern);
    !id.is_empty()
        && (ADVISORY_RULES.contains(&id.as_str())
            || f.advisory == Some(true)
            || f.severity == "advisory")
}

pub const HOOK_LOCAL_IGNORE_PATTERNS: &[&str] = &[
    ".impeccable/hook.cache.json",
    ".impeccable/hook.pending.json",
    ".impeccable/config.local.json",
];
const HOOK_IGNORE_MARKER_OPEN: &str = "# impeccable-hook-ignore-start";
const HOOK_IGNORE_MARKER_CLOSE: &str = "# impeccable-hook-ignore-end";
const CACHE_MAX_SESSIONS: usize = 8;
pub const EDIT_COUNT_THRESHOLD: u64 = 6;
pub const MAX_SCAN_TARGETS: usize = 6;
pub const STOP_MAX_FILES: usize = 20;
const STEER_LINE: &str = "That does not mean the design is good: keep following the project design system and the impeccable skill guidance.";

// ── paths ─────────────────────────────────────────────────────────────────

pub fn get_config_path(cwd: &str) -> String {
    jsp::join(&[cwd, ".impeccable", "config.json"])
}
pub fn get_local_config_path(cwd: &str) -> String {
    jsp::join(&[cwd, ".impeccable", "config.local.json"])
}
/// JS: hook-lib.mjs#hookStateDir (issue #422) — where mutable hook state
/// (cache + pending) lives. Defaults to the project-local `.impeccable/`
/// dir. When IMPECCABLE_CACHE_ROOT is set, state relocates to a per-project
/// subdirectory of that root instead, so project roots stay free of tool
/// artifacts. User-authored config (config.json, config.local.json,
/// design.json) deliberately stays project-local — only disposable state
/// relocates.
///
/// Read from the process env (the JS read process.env, not runHook's
/// injected env): the cache root is a machine-scoped setting like
/// CURSOR_PROJECT_DIR, not a per-invocation switch. Trim guards against
/// stray whitespace in env files; `~/` (or the Windows `~\` spelling)
/// expands via os.homedir(), and when no home dir can be determined the
/// expansion is rejected — state falls back to the project-local default
/// rather than anchoring under the hook process's cwd. Resolving both sides
/// makes the slug deterministic when callers hand in a trailing separator or
/// unnormalized cwd. The slug is the readable separator-mapped path PLUS an
/// 8-hex sha256 of the resolved path: the readable part alone is lossy
/// (`/x/my.app` and `/x/my-app` would both map to `-x-my-app` and share
/// state), so the digest disambiguates while keeping the dir name
/// human-scannable.
fn hook_state_dir(cwd: &str) -> String {
    let raw = std::env::var("IMPECCABLE_CACHE_ROOT").unwrap_or_default();
    let mut root = impeccable_core::js::trim(&raw).to_string();
    if root.starts_with("~/") || root.starts_with("~\\") || root == "~" {
        // JS: os.homedir() || '' — HOME on unix, USERPROFILE on Windows.
        let home = if cfg!(windows) {
            std::env::var("USERPROFILE").unwrap_or_default()
        } else {
            std::env::var("HOME").unwrap_or_default()
        };
        root = if home.is_empty() {
            String::new()
        } else {
            let rest = if root.len() > 2 { &root[2..] } else { "" };
            jsp::join(&[&home, rest])
        };
    }
    if !root.is_empty() {
        let proc_cwd = std::env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| jsp::SEP.to_string());
        let resolved = jsp::resolve(&proc_cwd, &[cwd]);
        let slug: String = resolved
            .chars()
            .map(|c| if matches!(c, ':' | '\\' | '/' | '.') { '-' } else { c })
            .collect();
        let digest = {
            use sha2::Digest;
            let mut h = sha2::Sha256::new();
            h.update(resolved.as_bytes());
            format!("{:x}", h.finalize())[..8].to_string()
        };
        return jsp::join(&[&jsp::resolve(&proc_cwd, &[&root]), &format!("{}-{}", slug, digest)]);
    }
    jsp::join(&[cwd, ".impeccable"])
}

pub fn get_cache_path(cwd: &str) -> String {
    jsp::join(&[&hook_state_dir(cwd), "hook.cache.json"])
}
pub fn get_pending_path(cwd: &str) -> String {
    jsp::join(&[&hook_state_dir(cwd), "hook.pending.json"])
}

// ── runtime handle ────────────────────────────────────────────────────────

/// What the JS reached through `process.*`, `import.meta.url` and
/// `lib/provider.mjs`: the process cwd, the environment, the command names
/// printed in messages, and the detector engines.
pub struct Runtime<'a> {
    pub rule_pack: Option<&'static dyn impeccable_core::rule_pack::RulePack>,
    pub proc_cwd: String,
    pub env: HashMap<String, String>,
    /// `IMPECCABLE_COMMAND` (`/impeccable` or `$impeccable`).
    pub impeccable_command: String,
    /// The `HOOK_ADMIN_COMMAND` printed in the full footer
    /// (JS: `node '<abs>/hook-admin.mjs'`; here `'<self>' hooks`).
    pub hook_admin_command: String,
    /// The engine as the printed commands spell it (`'<self>'`).
    pub self_command: String,
    pub html: &'a dyn HtmlEngine,
    /// `process.platform === 'win32'` (command-arg quoting).
    pub win32: bool,
    canonical_cache: std::cell::RefCell<HashMap<String, String>>,
}

impl<'a> Runtime<'a> {
    pub fn new(
        proc_cwd: String,
        env: HashMap<String, String>,
        impeccable_command: String,
        self_cmd: &str,
        html: &'a dyn HtmlEngine,
    ) -> Self {
        let win32 = cfg!(windows);
        let self_command = self_command_spelling(self_cmd, win32);
        Runtime {
            rule_pack: None,
            proc_cwd,
            env,
            impeccable_command,
            hook_admin_command: format!("{self_command} hooks"),
            self_command,
            html,
            win32,
            canonical_cache: std::cell::RefCell::new(HashMap::new()),
        }
    }

    pub fn env(&self, key: &str) -> Option<&str> {
        self.env.get(key).map(String::as_str)
    }

    /// `path.resolve(...)` against the process cwd.
    pub fn resolve(&self, parts: &[&str]) -> String {
        jsp::resolve(&self.proc_cwd, parts)
    }

    /// `path.relative(from, to)`.
    pub fn relative(&self, from: &str, to: &str) -> String {
        jsp::relative(&self.proc_cwd, from, to)
    }

    /// `os.homedir()`.
    pub fn homedir(&self) -> String {
        impeccable_context::util::homedir(&self.env)
    }

    /// JS: envProjectDir(fallback) — `$CURSOR_PROJECT_DIR` when non-empty.
    fn env_project_dir(&self) -> Option<&str> {
        self.env("CURSOR_PROJECT_DIR").filter(|v| !v.is_empty())
    }
}

/// JS: resolveProjectCwd(event, fallback)
pub fn resolve_project_cwd(
    rt: &Runtime,
    event: Option<&Map<String, Value>>,
    fallback: &str,
) -> String {
    if let Some(ev) = event {
        if let Some(c) = str_field(ev, "cwd") {
            return c.to_string();
        }
        if let Some(Value::Array(roots)) = ev.get("workspace_roots") {
            if let Some(Value::String(r)) = roots.first() {
                if !r.is_empty() {
                    return r.clone();
                }
            }
        }
    }
    if let Some(d) = rt.env_project_dir() {
        return d.to_string();
    }
    fallback.to_string()
}

/// JS: looksLikeProjectRoot(dir)
pub fn looks_like_project_root(dir: &str) -> bool {
    [".git", "package.json", ".impeccable"]
        .iter()
        .any(|m| exists(&jsp::join(&[dir, m])))
}

/// JS: resolveCacheCwd(primaryFile, sessionCwd)
pub fn resolve_cache_cwd(rt: &Runtime, primary_file: Option<&str>, session_cwd: &str) -> String {
    let base = rt.resolve(&[if session_cwd.is_empty() {
        &rt.proc_cwd
    } else {
        session_cwd
    }]);
    let Some(primary) = primary_file.filter(|p| !p.is_empty()) else {
        return base;
    };
    if has_path_traversal(primary) {
        return base;
    }
    if looks_like_project_root(&base) {
        return base;
    }
    let mut dir = jsp::dirname(&rt.resolve(&[primary]));
    let home = rt.resolve(&[&rt.homedir()]);
    loop {
        if dir == home {
            return base;
        }
        if looks_like_project_root(&dir) {
            return dir;
        }
        let parent = jsp::dirname(&dir);
        if parent == dir {
            return base;
        }
        dir = parent;
    }
}

/// The Stop event names no file, so the per-edit pass may have keyed this
/// session's cache to a project root above the session cwd (#1088). Use the
/// nearest directory, from the session cwd up to (not including) the home
/// dir, whose cache lists files this session touched; else the session cwd.
pub fn resolve_stop_cwd(rt: &Runtime, session_cwd: &str, session_id: &str) -> String {
    let mut dir = session_cwd.to_string();
    let home = rt.resolve(&[&rt.homedir()]);
    while dir != home {
        if !edited_files(&read_cache(&dir), session_id).is_empty() {
            return dir;
        }
        let parent = jsp::dirname(&dir);
        if parent == dir {
            break;
        }
        dir = parent;
    }
    session_cwd.to_string()
}

/// A project's declared platform, and the repo root a web-file check stops at.
#[derive(Clone)]
pub struct ProjectPlatform {
    pub platform: Option<String>,
    repo_root: String,
}

impl ProjectPlatform {
    pub fn is_native(&self) -> bool {
        is_native_platform(self.platform.as_deref())
    }

    /// Whether the hook leaves `file` alone: native source in a native
    /// project. Web code there is still scanned, as context treats a web
    /// target (#1644).
    pub fn skips(&self, file: &str) -> bool {
        self.is_native() && !impeccable_context::context::is_web_target(file, &self.repo_root)
    }
}

/// JS: resolveProjectPlatform(cwd) — `extractPlatform(loadContext(cwd).product)`.
/// Only the platform is observable, so this reads PRODUCT.md through the same
/// resolution and skips loadContext's surface-brief and visual-implementation
/// work.
pub fn resolve_project_platform(rt: &Runtime, cwd: &str) -> ProjectPlatform {
    let options = impeccable_context::target_args::TargetOptions::default();
    let resolved = impeccable_context::context::resolve_context(cwd, &options, &rt.env);
    let product = resolved.product_path.as_deref().and_then(safe_read);
    ProjectPlatform {
        platform: impeccable_context::context::extract_platform(product.as_deref()),
        repo_root: resolved.repo_root,
    }
}

/// JS: isNativePlatform(platform)
pub fn is_native_platform(platform: Option<&str>) -> bool {
    matches!(platform, Some("ios" | "android" | "adaptive"))
}

// ── config ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    pub max_findings: f64,
    pub max_chars: f64,
    pub max_file_bytes: f64,
}

/// JS: DEFAULT_CONFIG / readConfig() result.
#[derive(Debug, Clone, PartialEq)]
pub struct HookConfig {
    pub enabled: bool,
    pub quiet: bool,
    pub audit_log: Option<String>,
    pub design_system_enabled: bool,
    pub ignore_rules: Vec<String>,
    pub ignore_files: Vec<String>,
    pub ignore_values: Vec<IgnoreValueEntry>,
    pub extensions: Vec<ExtensionEntry>,
    pub per_edit_rules: String,
    pub advisory_rules: String,
    pub limits: Limits,
}

impl Default for HookConfig {
    fn default() -> Self {
        HookConfig {
            enabled: true,
            quiet: false,
            audit_log: None,
            design_system_enabled: true,
            ignore_rules: vec![],
            ignore_files: vec![],
            ignore_values: vec![],
            extensions: vec![],
            per_edit_rules: "immediate".to_string(),
            advisory_rules: "exclude".to_string(),
            limits: Limits {
                max_findings: 5.0,
                max_chars: 8000.0,
                max_file_bytes: 131072.0,
            },
        }
    }
}

pub const DEFAULT_MAX_FINDINGS: f64 = 5.0;
pub const DEFAULT_MAX_CHARS: f64 = 8000.0;

/// JS: hookSection(raw)
pub fn hook_section(raw: Option<&Value>) -> Option<&Map<String, Value>> {
    match raw {
        Some(Value::Object(o)) => obj_field(o, "hook"),
        _ => None,
    }
}

/// JS: detectorSection(raw)
pub fn detector_section(raw: Option<&Value>) -> Option<&Map<String, Value>> {
    match raw {
        Some(Value::Object(o)) => obj_field(o, "detector"),
        _ => None,
    }
}

/// JS: readConfig(cwd)
pub fn read_config(cwd: &str) -> HookConfig {
    let mut config = HookConfig::default();
    for file_path in [get_config_path(cwd), get_local_config_path(cwd)] {
        let raw = safe_read_json(&file_path);
        apply_config_source(&mut config, hook_section(raw.as_ref()));
        apply_detector_config_source(&mut config, detector_section(raw.as_ref()));
    }
    config
}

/// JS: numberOr(value, fallback)
fn number_or(value: Option<&Value>, fallback: f64) -> f64 {
    match value {
        Some(Value::Number(n)) => match n.as_f64() {
            Some(f) if f.is_finite() && f > 0.0 => f,
            _ => fallback,
        },
        _ => fallback,
    }
}

fn unique_strings(values: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in values {
        if !out.contains(&v) {
            out.push(v);
        }
    }
    out
}

/// JS: applyDetectorConfigSource(config, raw)
fn apply_detector_config_source(config: &mut HookConfig, raw: Option<&Map<String, Value>>) {
    let Some(raw) = raw else { return };
    if let Some(Value::String(s)) = raw.get("advisoryRules") {
        if s == "include" || s == "exclude" {
            config.advisory_rules = s.clone();
        }
    }
    if let Some(ds) = obj_field(raw, "designSystem") {
        config.design_system_enabled = ds.get("enabled") != Some(&Value::Bool(false));
    }
    if let Some(Value::Array(list)) = raw.get("ignoreRules") {
        let all = config
            .ignore_rules
            .iter()
            .cloned()
            .chain(list.iter().map(js_string));
        config.ignore_rules = unique_strings(all);
    }
    if let Some(Value::Array(list)) = raw.get("ignoreFiles") {
        let all = config
            .ignore_files
            .iter()
            .cloned()
            .chain(list.iter().map(js_string));
        config.ignore_files = unique_strings(all);
    }
    if let Some(Value::Array(list)) = raw.get("ignoreValues") {
        config.ignore_values = merge_ignore_values(&config.ignore_values, list);
    }
    if let Some(Value::Array(list)) = raw.get("extensions") {
        config.extensions = merge_extensions(&config.extensions, list);
    }
}

/// JS: applyConfigSource(config, raw)
fn apply_config_source(config: &mut HookConfig, raw: Option<&Map<String, Value>>) {
    let Some(raw) = raw else { return };
    if raw.contains_key("enabled") {
        config.enabled = raw.get("enabled") != Some(&Value::Bool(false));
    }
    if raw.contains_key("quiet") {
        config.quiet = raw.get("quiet") == Some(&Value::Bool(true));
    }
    if let Some(Value::String(s)) = raw.get("perEditRules") {
        if s == "all" || s == "immediate" {
            config.per_edit_rules = s.clone();
        }
    }
    if let Some(Value::String(s)) = raw.get("auditLog") {
        if !js::trim(s).is_empty() {
            config.audit_log = Some(js::trim(s).to_string());
        }
    }
    apply_detector_config_source(config, Some(raw));
    // JS: `raw.limits && typeof raw.limits === 'object'` (arrays included).
    let limits: Option<&Map<String, Value>> = match raw.get("limits") {
        Some(Value::Object(o)) => Some(o),
        Some(Value::Array(_)) => Some(&EMPTY_MAP),
        _ => None,
    };
    if let Some(l) = limits {
        config.limits = Limits {
            max_findings: number_or(l.get("maxFindings"), config.limits.max_findings),
            max_chars: number_or(l.get("maxChars"), config.limits.max_chars),
            max_file_bytes: number_or(l.get("maxFileBytes"), config.limits.max_file_bytes),
        };
    }
}

static EMPTY_MAP: Lazy<Map<String, Value>> = Lazy::new(Map::new);

/// JS: ignoreValueFilesKey(files)
pub fn ignore_value_files_key(files: Option<&Vec<String>>) -> String {
    match files {
        Some(f) if !f.is_empty() => {
            let mut sorted = f.clone();
            sorted.sort_by(|a, b| js_str_cmp(a, b));
            sorted.join("\u{1f}")
        }
        _ => String::new(),
    }
}

/// JS: `${rule}\0${value}\0${filesKey}`
pub fn ignore_value_entry_key(entry: &IgnoreValueEntry) -> String {
    format!(
        "{}\0{}\0{}",
        entry.rule,
        entry.value,
        ignore_value_files_key(entry.files.as_ref())
    )
}

/// JS: mergeIgnoreValues(existing, incoming) (also hook-admin's
/// mergeIgnoreValueEntries).
pub fn merge_ignore_values(
    existing: &[IgnoreValueEntry],
    incoming: &[Value],
) -> Vec<IgnoreValueEntry> {
    let mut map: Vec<(String, IgnoreValueEntry)> = Vec::new();
    let existing_raw: Vec<Value> = existing.iter().map(IgnoreValueEntry::to_json).collect();
    for entry in normalize_ignore_value_entries(&existing_raw) {
        map_set(&mut map, ignore_value_entry_key(&entry), entry);
    }
    for entry in normalize_ignore_value_entries(incoming) {
        map_set(&mut map, ignore_value_entry_key(&entry), entry);
    }
    map.into_iter().map(|(_, e)| e).collect()
}

// ── cache ─────────────────────────────────────────────────────────────────

/// The `.impeccable/hook.cache.json` document, kept as ordered JSON so
/// insertion order (and any foreign keys) round-trip like the JS object.
pub type Cache = Map<String, Value>;

/// JS: readCache(cwd)
pub fn read_cache(cwd: &str) -> Cache {
    let raw = safe_read_json(&get_cache_path(cwd));
    let mut cache = Map::new();
    cache.insert("version".into(), Value::from(1));
    let sessions = match raw {
        Some(Value::Object(o)) if o.get("version").and_then(Value::as_f64) == Some(1.0) => {
            match o.get("sessions") {
                Some(Value::Object(s)) => s.clone(),
                _ => Map::new(),
            }
        }
        _ => Map::new(),
    };
    cache.insert("sessions".into(), Value::Object(sessions));
    cache
}

fn sessions_mut(cache: &mut Cache) -> &mut Map<String, Value> {
    if !matches!(cache.get("sessions"), Some(Value::Object(_))) {
        cache.insert("sessions".into(), Value::Object(Map::new()));
    }
    cache.get_mut("sessions").unwrap().as_object_mut().unwrap()
}

pub fn sessions(cache: &Cache) -> Option<&Map<String, Value>> {
    obj_field(cache, "sessions")
}

/// JS: persistCache(cwd, cache)
pub fn persist_cache(rt: &Runtime, cwd: &str, cache: &Cache) -> bool {
    let mut cache = cache.clone();
    let ids: Vec<String> = sessions(&cache)
        .map(|s| s.keys().cloned().collect())
        .unwrap_or_default();
    if ids.len() > CACHE_MAX_SESSIONS {
        let sess = sessions(&cache).cloned().unwrap_or_default();
        let mut ordered: Vec<(String, f64)> = ids
            .iter()
            .map(|id| {
                let updated = sess
                    .get(id)
                    .and_then(|s| s.as_object())
                    .and_then(|s| s.get("updatedAt"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                (id.clone(), updated)
            })
            .collect();
        // JS: `.sort((a, b) => b[1] - a[1])` — stable, descending.
        ordered.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        let mut next = Map::new();
        for (id, _) in ordered.into_iter().take(CACHE_MAX_SESSIONS) {
            if let Some(v) = sess.get(&id) {
                next.insert(id, v.clone());
            }
        }
        cache.insert("sessions".into(), Value::Object(next));
    }
    let target = get_cache_path(cwd);
    ensure_hook_git_excludes(rt, cwd);
    if std::fs::create_dir_all(jsp::dirname(&target)).is_err() {
        return false;
    }
    // Write beside the target and rename, so two hook processes that save at
    // once leave one whole cache. The shared helper keeps a symlinked cache's
    // link and the file's permissions.
    let body = serde_json::to_string(&Value::Object(cache)).unwrap_or_default();
    impeccable_common::fsx::write_atomic(&target, body.as_bytes()).is_ok()
}

#[derive(Debug, Clone, PartialEq)]
pub struct GitExcludeResult {
    pub mode: &'static str,
    pub file: Option<String>,
    pub changed: bool,
    pub patterns: Vec<String>,
}

fn escape_regexp(value: &str) -> String {
    regex::escape(value)
}

/// JS: ensureHookGitExcludes(cwd)
pub fn ensure_hook_git_excludes(rt: &Runtime, cwd: &str) -> GitExcludeResult {
    let default_patterns: Vec<String> = HOOK_LOCAL_IGNORE_PATTERNS
        .iter()
        .map(|s| s.to_string())
        .collect();
    let Some(target) = resolve_hook_git_exclude_target(rt, cwd) else {
        return GitExcludeResult {
            mode: "none",
            file: None,
            changed: false,
            patterns: default_patterns,
        };
    };
    let patterns: Vec<String> = if target.pattern_prefix.is_empty() {
        default_patterns.clone()
    } else {
        HOOK_LOCAL_IGNORE_PATTERNS
            .iter()
            .map(|p| format!("{}/{}", target.pattern_prefix, p))
            .collect()
    };
    let marker_suffix = if target.pattern_prefix.is_empty() {
        "."
    } else {
        target.pattern_prefix.as_str()
    };
    let marker_open = format!("{HOOK_IGNORE_MARKER_OPEN} {marker_suffix}");
    let marker_close = format!("{HOOK_IGNORE_MARKER_CLOSE} {marker_suffix}");
    let existing = if exists(&target.path) {
        match safe_read(&target.path) {
            Some(s) => s,
            None => {
                return GitExcludeResult {
                    mode: "error",
                    file: None,
                    changed: false,
                    patterns: default_patterns,
                }
            }
        }
    } else {
        String::new()
    };
    let mut block_lines = vec![marker_open.clone()];
    block_lines.extend(patterns.iter().cloned());
    block_lines.push(marker_close.clone());
    let block = block_lines.join("\n");
    let marker_re = Regex::new(&format!(
        "{}(?s:.)*?{}",
        escape_regexp(&marker_open),
        escape_regexp(&marker_close)
    ));
    let Ok(marker_re) = marker_re else {
        return GitExcludeResult {
            mode: "error",
            file: None,
            changed: false,
            patterns: default_patterns,
        };
    };
    let updated = if marker_re.is_match(&existing) {
        marker_re
            .replacen(&existing, 1, block.as_str())
            .into_owned()
    } else {
        let prefix = if existing.is_empty() {
            String::new()
        } else if existing.ends_with('\n') {
            existing.clone()
        } else {
            format!("{existing}\n")
        };
        let gap = if prefix.ends_with("\n\n") || prefix.is_empty() {
            ""
        } else {
            "\n"
        };
        format!("{prefix}{gap}{block}\n")
    };
    if updated != existing {
        if std::fs::create_dir_all(jsp::dirname(&target.path)).is_err()
            || std::fs::write(&target.path, &updated).is_err()
        {
            return GitExcludeResult {
                mode: "error",
                file: None,
                changed: false,
                patterns: default_patterns,
            };
        }
    }
    GitExcludeResult {
        mode: "git-info-exclude",
        file: Some(jsp::to_posix(
            &rt.relative(&rt.resolve(&[cwd]), &target.path),
        )),
        changed: updated != existing,
        patterns,
    }
}

struct GitExcludeTarget {
    path: String,
    pattern_prefix: String,
}

/// JS: resolveHookGitExcludeTarget(cwd)
fn resolve_hook_git_exclude_target(rt: &Runtime, cwd: &str) -> Option<GitExcludeTarget> {
    let start = rt.resolve(&[cwd]);
    let mut dir = start.clone();
    loop {
        let dot_git = jsp::join(&[&dir, ".git"]);
        if exists(&dot_git) {
            let git_dir = resolve_git_dir(rt, &dot_git, &dir)?;
            let rel_prefix = jsp::to_posix(&rt.relative(&dir, &start));
            return Some(GitExcludeTarget {
                path: impeccable_common::git::info_exclude(&git_dir),
                pattern_prefix: if rel_prefix.is_empty() || rel_prefix == "." {
                    String::new()
                } else {
                    rel_prefix
                },
            });
        }
        let parent = jsp::dirname(&dir);
        if parent == dir {
            return None;
        }
        dir = parent;
    }
}

re!(
    GITDIR_RE,
    r"^(?i:gitdir):[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]*([^\n\r\x{2028}\x{2029}]+)$"
);

/// JS: resolveGitDir(dotGit, worktreeDir)
fn resolve_git_dir(rt: &Runtime, dot_git: &str, worktree_dir: &str) -> Option<String> {
    let meta = std::fs::metadata(dot_git).ok()?;
    if meta.is_dir() {
        return Some(dot_git.to_string());
    }
    if !meta.is_file() {
        return None;
    }
    let body = safe_read(dot_git)?;
    let body = js::trim(&body);
    let m = GITDIR_RE.captures(body)?;
    let target = m.get(1)?.as_str();
    Some(if jsp::is_absolute(target) {
        target.to_string()
    } else {
        rt.resolve(&[worktree_dir, target])
    })
}

/// JS: ensureSession(cache, sessionId)
pub fn ensure_session<'c>(cache: &'c mut Cache, session_id: &str) -> &'c mut Map<String, Value> {
    let sessions = sessions_mut(cache);
    if !matches!(sessions.get(session_id), Some(Value::Object(_))) {
        let mut s = Map::new();
        s.insert("updatedAt".into(), now_value());
        s.insert("files".into(), Value::Object(Map::new()));
        sessions.insert(session_id.to_string(), Value::Object(s));
    }
    sessions
        .get_mut(session_id)
        .unwrap()
        .as_object_mut()
        .unwrap()
}

fn files_mut(session: &mut Map<String, Value>) -> &mut Map<String, Value> {
    if !matches!(session.get("files"), Some(Value::Object(_))) {
        session.insert("files".into(), Value::Object(Map::new()));
    }
    session.get_mut("files").unwrap().as_object_mut().unwrap()
}

/// JS: ensureFile(cache, sessionId, filePath)
pub fn ensure_file<'c>(
    cache: &'c mut Cache,
    session_id: &str,
    file_path: &str,
) -> &'c mut Map<String, Value> {
    let session = ensure_session(cache, session_id);
    let files = files_mut(session);
    if !matches!(files.get(file_path), Some(Value::Object(_))) {
        let mut f = Map::new();
        f.insert("editCount".into(), Value::from(0));
        f.insert("findings".into(), Value::Array(vec![]));
        files.insert(file_path.to_string(), Value::Object(f));
    }
    files.get_mut(file_path).unwrap().as_object_mut().unwrap()
}

/// The touched-file list of a session (JS `Object.keys(cache.sessions[sid].files)`).
pub fn touched_files(cache: &Cache, session_id: &str) -> Vec<String> {
    sessions(cache)
        .and_then(|s| s.get(session_id))
        .and_then(Value::as_object)
        .and_then(|s| s.get("files"))
        .and_then(Value::as_object)
        .map(|f| f.keys().cloned().collect())
        .unwrap_or_default()
}

/// Files THIS session actually edited (excluding companion stylesheets only
/// co-scanned alongside another file's edit).
pub fn edited_files(cache: &Cache, session_id: &str) -> Vec<String> {
    sessions(cache)
        .and_then(|s| s.get(session_id))
        .and_then(Value::as_object)
        .and_then(|s| s.get("files"))
        .and_then(Value::as_object)
        .map(|f| {
            f.iter()
                .filter(|(_, entry)| {
                    !entry
                        .as_object()
                        .and_then(|o| o.get("coScanned"))
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                })
                .map(|(k, _)| k.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// Marks a companion file that was co-scanned during another file's edit.
/// Never overwrites a file this session has already edited directly.
pub fn mark_co_scanned(cache: &mut Cache, session_id: &str, file_path: &str) {
    let entry = ensure_file(cache, session_id, file_path);
    if entry.get("editCount").and_then(Value::as_f64).unwrap_or(0.0) == 0.0 {
        entry.insert("coScanned".into(), Value::Bool(true));
    }
}

/// JS: bumpEditCount(cache, sessionId, filePath)
pub fn bump_edit_count(cache: &mut Cache, session_id: &str, file_path: &str) -> f64 {
    let entry = ensure_file(cache, session_id, file_path);
    entry.remove("coScanned");
    let count = entry
        .get("editCount")
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
        + 1.0;
    entry.insert("editCount".into(), num_value(count));
    ensure_session(cache, session_id).insert("updatedAt".into(), now_value());
    count
}

fn num_value(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 9e15 {
        Value::from(v as i64)
    } else {
        serde_json::Number::from_f64(v)
            .map(Value::Number)
            .unwrap_or(Value::Null)
    }
}

/// JS: touchFile(cache, sessionId, filePath)
pub fn touch_file(cache: &mut Cache, session_id: &str, file_path: &str) {
    ensure_file(cache, session_id, file_path);
    ensure_session(cache, session_id).insert("updatedAt".into(), now_value());
}

/// JS: suppressionNotice(filePath)
pub fn suppression_notice(rt: &Runtime, file_path: &str) -> String {
    format!(
        "{ENVELOPE_PREFIX} Suppressing further design hints on {file_path}. More than {EDIT_COUNT_THRESHOLD} edits in this session reached. Run {} audit to revisit.",
        rt.impeccable_command
    )
}

// ── findings ──────────────────────────────────────────────────────────────

/// JS: filterFindings(findings, content, ext, config)
pub fn filter_findings(findings: Vec<Finding>, config: &HookConfig) -> Vec<Finding> {
    if findings.is_empty() {
        return vec![];
    }
    let include_advisory = config.advisory_rules == "include";
    let kept: Vec<Finding> = findings
        .into_iter()
        .filter(|f| include_advisory || !is_advisory_finding(f))
        .collect();
    let dc = DetectionConfig {
        ignore_rules: config.ignore_rules.clone(),
        ignore_files: vec![],
        ignore_values: config.ignore_values.clone(),
        design_system_enabled: None,
        advisory_rules: None,
        extensions: vec![],
    };
    filter_detection_findings(kept, &dc)
}

/// JS: splitFindingsByTier(findings) -> (immediate, deferred)
pub fn split_findings_by_tier(findings: Vec<Finding>) -> (Vec<Finding>, Vec<Finding>) {
    let mut immediate = Vec::new();
    let mut deferred = Vec::new();
    for f in findings {
        if IMMEDIATE_TIER_RULES.contains(&normalize_ignore_rule(&f.antipattern).as_str()) {
            immediate.push(f);
        } else {
            deferred.push(f);
        }
    }
    (immediate, deferred)
}

/// JS: perEditTieringActive(config, harness) — Claude Code, Codex, and
/// Grok Build dispatch our Stop hook; Cursor and GitHub Copilot have no
/// deep pass wired, so deferring for them would silently drop the
/// non-immediate rules entirely. Cursor's `stop` hook can only answer with a
/// `followup_message` that Cursor submits as a new user turn, which is not
/// wired (#1061), so its post-edit hook keeps the full rule set. VS Code's
/// Copilot extension only honors a blocking Stop reply, and nothing shows its
/// agent host using Stop output at all (#1249), so it keeps the full set too.
pub fn per_edit_tiering_active(config: &HookConfig, harness: &str) -> bool {
    if matches!(harness, "cursor" | "github" | "vscode") {
        return false;
    }
    config.per_edit_rules != "all"
}

/// JS: findingCacheKey(finding). The pending ack's label for a finding, with
/// its line; no longer a cache key (see [`finding_cache_keys`]).
pub fn pending_label(f: &Finding) -> String {
    let line = if f.line.is_nan() { 0.0 } else { f.line };
    let value = extract_finding_ignore_value(f);
    if line > 0.0 && !value.is_empty() {
        return format!("{}:{}:{}", f.antipattern, js::number_to_string(line), value);
    }
    if line > 0.0 {
        return format!("{}:{}", f.antipattern, js::number_to_string(line));
    }
    if !value.is_empty() {
        return format!("{}:0:{}", f.antipattern, value);
    }
    let (uncounted, _) = impeccable_core::checks::rules::split_more_count(&f.snippet);
    let snippet = slice_prefix(js::trim(&uncounted), 80);
    if snippet.is_empty() {
        format!("{}:0", f.antipattern)
    } else {
        format!("{}:0:{}", f.antipattern, snippet)
    }
}

/// What a finding says, without where it sits: an edit above it must not
/// make it a new finding.
fn finding_identity(f: &Finding) -> String {
    let value = extract_finding_ignore_value(f);
    if !value.is_empty() {
        return format!("{}:{}", f.antipattern, value);
    }
    // A finding that counts the copies it speaks for is the same finding
    // when the count moves: one more link wearing a reported colour pair is
    // not a new finding to repeat.
    let (uncounted, _) = impeccable_core::checks::rules::split_more_count(&f.snippet);
    let snippet = slice_prefix(js::trim(&uncounted), 80);
    if snippet.is_empty() {
        f.antipattern.to_string()
    } else {
        format!("{}:{}", f.antipattern, snippet)
    }
}

/// Cache keys, index-aligned with `findings`: identity plus the occurrence
/// among identical findings, top to bottom (identical findings on one line
/// are one occurrence, and so is a line-less page finding with the first
/// located copy it repeats). An edit above a finding leaves its key alone, and
/// one more identical finding on a new line adds exactly one fresh key.
pub fn finding_cache_keys(findings: &[Finding]) -> Vec<String> {
    let line = |i: usize| if findings[i].line.is_nan() { 0.0 } else { findings[i].line };
    let mut order: Vec<usize> = (0..findings.len()).collect();
    order.sort_by(|&a, &b| line(a).total_cmp(&line(b)).then(a.cmp(&b)));
    let mut seen: HashMap<String, (usize, Option<f64>)> = HashMap::new();
    let mut keys = vec![String::new(); findings.len()];
    for i in order {
        let identity = finding_identity(&findings[i]);
        let (n, last) = seen.entry(identity.clone()).or_insert((0, None));
        if last.is_none_or(|l| l != line(i) && l != 0.0) {
            *n += 1;
        }
        *last = Some(line(i));
        keys[i] = format!("{identity}#{n}");
    }
    keys
}

pub fn known_findings(entry: &Map<String, Value>) -> Vec<String> {
    match entry.get("findings") {
        Some(Value::Array(list)) => list.iter().map(js_string).collect(),
        _ => vec![],
    }
}

/// JS: dedupeAgainstCache(findings, cache, sessionId, filePath)
pub fn dedupe_against_cache(
    findings: &[Finding],
    keys: &[String],
    cache: &mut Cache,
    session_id: &str,
    file_path: &str,
) -> Vec<Finding> {
    if findings.is_empty() {
        return vec![];
    }
    let entry = ensure_file(cache, session_id, file_path);
    let mut known = known_findings(entry);
    let mut fresh = Vec::new();
    for (f, key) in findings.iter().zip(keys) {
        if known.contains(key) {
            continue;
        }
        known.push(key.clone());
        fresh.push(f.clone());
    }
    fresh
}

/// JS: rememberFindings(cache, sessionId, filePath, findings) — replaces.
pub fn remember_findings(
    cache: &mut Cache,
    session_id: &str,
    file_path: &str,
    keys: &[String],
) {
    let entry = ensure_file(cache, session_id, file_path);
    let mut unique: Vec<String> = Vec::new();
    for k in keys {
        if !unique.contains(k) {
            unique.push(k.clone());
        }
    }
    entry.insert(
        "findings".into(),
        Value::Array(unique.into_iter().map(Value::String).collect()),
    );
    ensure_session(cache, session_id).insert("updatedAt".into(), now_value());
}

/// Stable per-session finding identity: `(project_relative_file, rule, normalized_snippet)`
/// hashed with SHA-256 so a given finding is reported at most once per session
/// without leaking source snippets into cache files, while remaining
/// deterministic across checkouts and temp workspaces.
pub fn reported_finding_key(rt: &Runtime, project_cwd: &str, file_path: &str, f: &Finding) -> String {
    use sha2::{Digest, Sha256};
    let rel = relativize(rt, file_path, project_cwd);
    let rule = normalize_ignore_rule(&f.antipattern);
    let (uncounted, _) = impeccable_core::checks::rules::split_more_count(&f.snippet);
    let snippet = collapse_ws(js::trim(&uncounted));
    let mut h = Sha256::new();
    h.update(rel.as_bytes());
    h.update(b"\0");
    h.update(rule.as_bytes());
    h.update(b"\0");
    h.update(snippet.as_bytes());
    format!("{:x}", h.finalize())
}

/// Findings already reported in `session_id` (append-only for the session).
pub fn reported_findings(cache: &Cache, session_id: &str) -> Vec<String> {
    sessions(cache)
        .and_then(|s| s.get(session_id))
        .and_then(Value::as_object)
        .and_then(|s| s.get("reportedFindings"))
        .and_then(Value::as_array)
        .map(|list| list.iter().map(js_string).collect())
        .unwrap_or_default()
}

/// Appends newly reported finding keys to `cache.sessions[session_id].reportedFindings`.
pub fn record_reported_findings(cache: &mut Cache, session_id: &str, keys: &[String]) {
    if keys.is_empty() {
        return;
    }
    let session = ensure_session(cache, session_id);
    let mut list: Vec<String> = match session.get("reportedFindings") {
        Some(Value::Array(arr)) => arr.iter().map(js_string).collect(),
        _ => Vec::new(),
    };
    let mut changed = false;
    for k in keys {
        if !k.is_empty() && !list.contains(k) {
            list.push(k.clone());
            changed = true;
        }
    }
    if changed {
        session.insert(
            "reportedFindings".into(),
            Value::Array(list.into_iter().map(Value::String).collect()),
        );
        session.insert("updatedAt".into(), now_value());
    }
}

/// Keeps only findings whose `(file, rule, snippet)` key is not in
/// `already_reported` (and deduplicates identical findings within this batch).
pub fn filter_unreported_findings(
    rt: &Runtime,
    project_cwd: &str,
    file_path: &str,
    findings: &[Finding],
    already_reported: &[String],
) -> Vec<(Finding, String)> {
    let mut batch_seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for f in findings {
        let key = reported_finding_key(rt, project_cwd, file_path, f);
        if already_reported.iter().any(|k| k == &key) || batch_seen.contains(&key) {
            continue;
        }
        batch_seen.push(key.clone());
        out.push((f.clone(), key));
    }
    out
}

// ── rendering ─────────────────────────────────────────────────────────────

/// JS: quoteCommandArg(value)
/// How printed hook commands spell the engine: the quoted self path, or
/// `& '<path>'` when it is the Windows `.cmd` launcher (#744).
pub fn self_command_spelling(self_cmd: &str, win32: bool) -> String {
    impeccable_common::launcher::with_call_operator(self_cmd, quote_command_arg(self_cmd, win32))
}

pub fn quote_command_arg(value: &str, win32: bool) -> String {
    let text = js::trim(value);
    if !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
    {
        return text.to_string();
    }
    if win32 {
        return format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
    }
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// JS: relativize(filePath, cwd)
pub fn relativize(rt: &Runtime, file_path: &str, cwd: &str) -> String {
    relativize_from(&rt.proc_cwd, file_path, cwd)
}

/// Whether `detector.ignoreFiles` waives `file_path`: its path relative to
/// `cwd` (when inside it) or the path as given matches a glob.
pub fn is_ignored_file(proc_cwd: &str, file_path: &str, cwd: &str, globs: &[String]) -> bool {
    matches_any_glob_list(&relativize_from(proc_cwd, file_path, cwd), globs)
        || matches_any_glob_list(file_path, globs)
}

/// [`relativize`] for a caller that holds the process cwd instead of a
/// [`Runtime`].
fn relativize_from(proc_cwd: &str, file_path: &str, cwd: &str) -> String {
    let rel = jsp::relative(proc_cwd, cwd, file_path);
    if rel.is_empty() || rel.starts_with("..") {
        return file_path.to_string();
    }
    jsp::to_posix(&rel)
}

re!(TRAILING_DOTS_RE, format!(r"\.+{WS}*$"));
re!(WS_RUN_RE, format!("{WS}+"));

/// JS: `.replace(/\s+/g, ' ').trim()`
fn collapse_ws(s: &str) -> String {
    js::trim(&WS_RUN_RE.replace_all(s, " ")).to_string()
}

/// JS: extractFindingIgnoreValueRaw(finding, rule) — the display (un-lowercased)
/// value the ignore hint quotes. Mirrors the detect crate's private helper.
fn extract_finding_ignore_value_raw(f: &Finding, rule: &str) -> String {
    let extra = |k: &str| match f.extras.get(k) {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(v)
            if !matches!(v, Value::Null | Value::Bool(false)) && !matches!(v, Value::String(_)) =>
        {
            Some(js_string(v))
        }
        _ => None,
    };
    let direct = clean_ignore_value_display(
        &extra("ignoreValue")
            .or_else(|| extra("value"))
            .unwrap_or_default(),
    );
    if !direct.is_empty() {
        return direct;
    }
    let mut candidates: Vec<String> = Vec::new();
    if let Some(Value::String(d)) = f.extras.get("detail") {
        if !d.is_empty() {
            candidates.push(d.clone());
        }
    }
    if !f.snippet.is_empty() {
        candidates.push(f.snippet.clone());
    }
    for text in &candidates {
        if rule == "bounce-easing" {
            let motion = extract_motion_ignore_value(text);
            if !motion.is_empty() {
                return motion;
            }
            continue;
        }
        if let Some(m) = PRIMARY_FONT_RE.captures(text) {
            return clean_ignore_value_display(&m[1]);
        }
        if let Some(m) = GOOGLE_LABEL_RE.captures(text) {
            return clean_ignore_value_display(&m[1]);
        }
        if let Some(m) = FAMILY_RE.captures(text) {
            return clean_ignore_value_display(&m[1]);
        }
        if let Some(m) = GOOGLE_PARAM_RE.captures(text) {
            return clean_ignore_value_display(&impeccable_detect::config::decode_uri_component(
                &m[1],
            ));
        }
    }
    String::new()
}

re!(
    PRIMARY_FONT_RE,
    format!("(?i:Primary font):{WS}*([^()\n;]+)")
);
re!(
    GOOGLE_LABEL_RE,
    format!("(?i:Google Fonts):{WS}*([^()\n;]+)")
);
re!(
    FAMILY_RE,
    format!(r#"(?i:font-family){WS}*:{WS}*["']?([^'",;\n]+)"#)
);
re!(GOOGLE_PARAM_RE, "[?&](?i:family)=([^&:;\n]+)");
re!(ANIMATE_BOUNCE_RE, r"(?-u:\b)(?i:animate-bounce)(?-u:\b)");
re!(BEZIER_RE, r"(?i:cubic-bezier)\([^)]+\)");
re!(
    ANIMATION_RE,
    format!("(?i:animation)(?:-(?i:name))?{WS}*:{WS}*([^;\n]+)")
);
re!(MOTION_TOKEN_RE, "(?i:bounce|elastic|wobble|jiggle|spring)");
re!(
    COMMA_WS_SPLIT_RE,
    format!("[,{}]+", impeccable_core::js::WS_CHARS)
);
re!(EDGE_QUOTE_RE, r#"^["']|["']$"#);

fn extract_motion_ignore_value(text: &str) -> String {
    if let Some(m) = ANIMATE_BOUNCE_RE.find(text) {
        return clean_ignore_value_display(m.as_str());
    }
    if let Some(m) = BEZIER_RE.find(text) {
        return clean_ignore_value_display(m.as_str());
    }
    if let Some(m) = ANIMATION_RE.captures(text) {
        if let Some(t) = COMMA_WS_SPLIT_RE
            .split(&m[1])
            .find(|part| MOTION_TOKEN_RE.is_match(part))
        {
            return clean_ignore_value_display(t);
        }
    }
    String::new()
}

/// JS: cleanIgnoreValueDisplay(value)
fn clean_ignore_value_display(value: &str) -> String {
    let t = js::trim(value);
    let t = EDGE_QUOTE_RE.replace_all(t, "");
    let t = t.replace('+', " ");
    WS_RUN_RE.replace_all(&t, " ").into_owned()
}

/// JS: formatFindingIgnoreHint(finding)
fn format_finding_ignore_hint(rt: &Runtime, f: &Finding) -> String {
    let rule = normalize_ignore_rule(&f.antipattern);
    if rule.is_empty() {
        return String::new();
    }
    let normalized = extract_finding_ignore_value(f);
    if normalized.is_empty() {
        return String::new();
    }
    let value_arg = quote_command_arg(&extract_finding_ignore_value_raw(f, &rule), rt.win32);
    format!("ignore-value {rule} {value_arg}")
}

/// JS: formatFindingLine(f, { compact })
fn format_finding_line(rt: &Runtime, f: &Finding, compact: bool) -> String {
    let prefix = if f.line > 0.0 {
        format!("- L{}", js::number_to_string(f.line))
    } else {
        "-".to_string()
    };
    let desc = if compact {
        ""
    } else {
        js::trim(&f.description)
    };
    let name = js::trim(&f.name);
    let name_segment = if name.is_empty() {
        String::new()
    } else {
        format!("{}.", TRAILING_DOTS_RE.replacen(name, 1, ""))
    };
    let hint = format_finding_ignore_hint(rt, f);
    let ignore_segment = if hint.is_empty() {
        String::new()
    } else {
        format!(" If intentional: `{hint}`.")
    };
    collapse_ws(&format!(
        "{prefix} [{}] {name_segment} {desc}{ignore_segment}",
        f.antipattern
    ))
}

/// JS: formatDedupedFindingLine(finding, seenRules)
fn format_deduped_finding_line(rt: &Runtime, f: &Finding, seen_rules: &mut Vec<String>) -> String {
    let rule = normalize_ignore_rule(&f.antipattern);
    let compact = !rule.is_empty() && seen_rules.contains(&rule);
    if !rule.is_empty() && !compact {
        seen_rules.push(rule);
    }
    format_finding_line(rt, f, compact)
}

/// JS: directiveFooter({ mode })
pub fn directive_footer(rt: &Runtime, short: bool) -> String {
    if short {
        return "Fix real issues, suppress false positives via `ignore-value`, or note why left.".to_string();
    }
    format!(
        "Fix real issues. For false positives or intentional exceptions, run `{} ignore-value <rule> \"<value>\" --reason \"<why>\"` (use `\"*\"` with `--file <path>` if no value shown); ask before `ignore-file`/`ignore-rule`. Unsure: leave as is and note why.",
        rt.hook_admin_command
    )
}

/// Render options (JS `opts`).
#[derive(Clone, Default)]
pub struct RenderOpts {
    pub cwd: Option<String>,
    /// `opts.footer === 'short'`
    pub short_footer: bool,
    pub reserve_chars: f64,
}

pub(crate) fn cap_of(config: &HookConfig) -> usize {
    let mf = config.limits.max_findings;
    let mf = if mf == 0.0 || mf.is_nan() {
        DEFAULT_MAX_FINDINGS
    } else {
        mf
    };
    // JS `slice(0, cap)` truncates a fractional cap.
    js::math_max(1.0, mf).floor() as usize
}

fn max_chars_of(config: &HookConfig, opts: &RenderOpts) -> f64 {
    let mc = config.limits.max_chars;
    let mc = if mc == 0.0 || mc.is_nan() {
        DEFAULT_MAX_CHARS
    } else {
        mc
    };
    js::math_max(500.0, mc) - opts.reserve_chars
}

fn is_finding_line(line: &str) -> bool {
    line.starts_with("- ")
}

fn footer_fallbacks(rt: &Runtime, footer: &str) -> Vec<String> {
    let short = directive_footer(rt, true);
    if footer == short {
        vec![footer.to_string()]
    } else {
        vec![footer.to_string(), short]
    }
}

/// Result of rendering hook findings, carrying the exact `(group_idx, finding_idx)`
/// pairs actually included in `text` (after `maxFindings` and `maxChars` caps).
pub struct RenderedFindings {
    pub text: String,
    pub shown: Vec<(usize, usize)>,
}

/// JS: renderTemplate(findings, filePath, config, opts)
pub fn render_template(
    rt: &Runtime,
    findings: &[Finding],
    file_path: &str,
    config: &HookConfig,
    opts: &RenderOpts,
) -> String {
    render_template_with_shown(rt, findings, file_path, config, opts).0
}

fn render_template_with_shown(
    rt: &Runtime,
    findings: &[Finding],
    file_path: &str,
    config: &HookConfig,
    opts: &RenderOpts,
) -> (String, Vec<usize>) {
    if findings.is_empty() {
        return (String::new(), Vec::new());
    }
    let cap = cap_of(config);
    let max_chars = max_chars_of(config, opts);
    let cwd = opts.cwd.clone().unwrap_or_else(|| rt.proc_cwd.clone());
    let display = relativize(rt, file_path, &cwd);
    let total = findings.len();
    let shown = &findings[..findings.len().min(cap)];
    let remaining = total - shown.len();

    let header = format!(
        "{ENVELOPE_PREFIX} Design hook findings requiring review in {display} ({total} issue(s)):"
    );
    let mut seen_rules: Vec<String> = Vec::new();
    let lines: Vec<String> = shown
        .iter()
        .map(|f| format_deduped_finding_line(rt, f, &mut seen_rules))
        .collect();
    let more = if remaining > 0 {
        Some(format!(
            "... and {remaining} more (see {} audit).",
            rt.impeccable_command
        ))
    } else {
        None
    };
    let footer = directive_footer(rt, opts.short_footer);

    let mut blocks: Vec<String> = vec![header.clone()];
    blocks.extend(lines.iter().cloned());
    if let Some(m) = &more {
        blocks.push(m.clone());
    }
    blocks.push(String::new());
    blocks.push(footer.clone());
    let text = blocks.join("\n");
    if utf16_len(&text) as f64 > max_chars {
        return clamp_to_budget(rt, &header, &lines, more.as_deref(), &footer, max_chars);
    }
    (text, (0..shown.len()).collect())
}

fn assemble_single(header: &str, lines: &[String], more: Option<&str>, footer: &str) -> String {
    let mut blocks: Vec<&str> = vec![header];
    blocks.extend(lines.iter().map(String::as_str));
    if let Some(m) = more {
        blocks.push(m);
    }
    blocks.push("");
    blocks.push(footer);
    blocks.join("\n")
}

/// JS: clampToBudget(header, lines, more, footer, maxChars)
fn clamp_to_budget(
    rt: &Runtime,
    header: &str,
    lines: &[String],
    more: Option<&str>,
    footer: &str,
    max_chars: f64,
) -> (String, Vec<usize>) {
    let more_generic = format!("... and more (see {} audit).", rt.impeccable_command);
    let mut last_more: Option<String> = more.map(str::to_string);
    for footer_text in footer_fallbacks(rt, footer) {
        let mut working: Vec<String> = lines.to_vec();
        let mut more_text: Option<String> = more.map(str::to_string);
        let mut assembled = assemble_single(header, &working, more_text.as_deref(), &footer_text);
        while utf16_len(&assembled) as f64 > max_chars && working.len() > 1 {
            working.pop();
            more_text = Some(more_generic.clone());
            assembled = assemble_single(header, &working, more_text.as_deref(), &footer_text);
        }
        last_more = more_text;
        if utf16_len(&assembled) as f64 <= max_chars {
            return (assembled, (0..working.len()).collect());
        }
    }
    let picked = lines
        .iter()
        .enumerate()
        .find(|(_, l)| is_finding_line(l))
        .or_else(|| lines.first().map(|l| (0usize, l)));
    let line = picked.map(|(_, l)| l.as_str()).unwrap_or("");
    let (text, included_line) = clamp_last_line(
        rt,
        &|l: &[String], f: &str| assemble_single(header, l, last_more.as_deref(), f),
        line,
        max_chars,
    );
    let shown = if included_line {
        picked.map(|(i, _)| vec![i]).unwrap_or_default()
    } else {
        Vec::new()
    };
    (text, shown)
}

/// JS: clampLastLine(build, line, maxChars)
fn clamp_last_line(
    rt: &Runtime,
    build: &dyn Fn(&[String], &str) -> String,
    line: &str,
    max_chars: f64,
) -> (String, bool) {
    let footer_text = directive_footer(rt, true);
    let bare = build(&[], &footer_text);
    let room = max_chars - utf16_len(&bare) as f64 - 1.0;
    if room >= 24.0 {
        let clipped = if utf16_len(line) as f64 > room {
            format!("{}…", slice_prefix(line, (room - 1.0) as usize))
        } else {
            line.to_string()
        };
        return (build(&[clipped], &footer_text), !line.is_empty());
    }
    if utf16_len(&bare) as f64 <= max_chars {
        return (bare, false);
    }
    let head_len = js::math_max(0.0, max_chars - utf16_len(&footer_text) as f64 - 4.0);
    let head = slice_prefix(&bare, head_len as usize);
    (format!("{head}…\n\n{footer_text}"), false)
}

/// One file's fresh findings (JS `{ filePath, findings }`).
pub struct Group {
    pub file_path: String,
    pub findings: Vec<Finding>,
}

/// JS: renderGroupedTemplate(groups, config, opts)
pub fn render_grouped_template(
    rt: &Runtime,
    groups: &[Group],
    config: &HookConfig,
    opts: &RenderOpts,
) -> String {
    render_grouped_template_with_shown(rt, groups, config, opts).text
}

/// Renders grouped findings and returns the exact `(group_idx, finding_idx)`
/// pairs actually shown in the emitted message.
pub fn render_grouped_template_with_shown(
    rt: &Runtime,
    groups: &[Group],
    config: &HookConfig,
    opts: &RenderOpts,
) -> RenderedFindings {
    let real: Vec<(usize, &Group)> = groups
        .iter()
        .enumerate()
        .filter(|(_, g)| !g.findings.is_empty())
        .collect();
    if real.is_empty() {
        return RenderedFindings {
            text: String::new(),
            shown: Vec::new(),
        };
    }
    if real.len() == 1 {
        let (gi, group) = real[0];
        let (text, shown_fi) =
            render_template_with_shown(rt, &group.findings, &group.file_path, config, opts);
        return RenderedFindings {
            text,
            shown: shown_fi.into_iter().map(|fi| (gi, fi)).collect(),
        };
    }
    let cap = cap_of(config);
    let max_chars = max_chars_of(config, opts);
    let cwd = opts.cwd.clone().unwrap_or_else(|| rt.proc_cwd.clone());
    let total: usize = real.iter().map(|(_, g)| g.findings.len()).sum();
    let header = format!(
        "{ENVELOPE_PREFIX} Design hook findings requiring review across {} files ({total} issue(s)):",
        real.len()
    );
    let mut entries: Vec<(String, Option<(usize, usize)>)> = Vec::new();
    let mut shown_count = 0usize;
    let mut seen_rules: Vec<String> = Vec::new();
    for &(gi, group) in &real {
        let display = relativize(rt, &group.file_path, &cwd);
        entries.push((format!("{display} ({} issue(s)):", group.findings.len()), None));
        let remaining_cap = cap.saturating_sub(shown_count);
        let shown = &group.findings[..group.findings.len().min(remaining_cap)];
        for (fi, f) in shown.iter().enumerate() {
            entries.push((
                format_deduped_finding_line(rt, f, &mut seen_rules),
                Some((gi, fi)),
            ));
        }
        shown_count += shown.len();
        let hidden = group.findings.len() - shown.len();
        if hidden > 0 {
            entries.push((
                format!(
                    "- ... {hidden} more in {display} (see {} audit).",
                    rt.impeccable_command
                ),
                None,
            ));
        }
    }
    let footer = directive_footer(rt, opts.short_footer);
    let mut blocks: Vec<String> = vec![header.clone()];
    blocks.extend(entries.iter().map(|(l, _)| l.clone()));
    blocks.push(String::new());
    blocks.push(footer.clone());
    let text = blocks.join("\n");
    if utf16_len(&text) as f64 > max_chars {
        return clamp_grouped_to_budget(rt, &header, &entries, &footer, max_chars);
    }
    let shown = entries.iter().filter_map(|(_, tag)| *tag).collect();
    RenderedFindings { text, shown }
}

/// JS: clampGroupedToBudget(header, lines, footer, maxChars)
fn clamp_grouped_to_budget(
    rt: &Runtime,
    header: &str,
    entries: &[(String, Option<(usize, usize)>)],
    footer: &str,
    max_chars: f64,
) -> RenderedFindings {
    let more_generic = format!("... and more (see {} audit).", rt.impeccable_command);
    let assemble = |l: &[String], omitted: bool, f: &str| -> String {
        let mut blocks: Vec<&str> = vec![header];
        blocks.extend(l.iter().map(String::as_str));
        if omitted {
            blocks.push(&more_generic);
        }
        blocks.push("");
        blocks.push(f);
        blocks.join("\n")
    };
    let all_lines: Vec<String> = entries.iter().map(|(l, _)| l.clone()).collect();
    for footer_text in footer_fallbacks(rt, footer) {
        let mut working: Vec<String> = all_lines.clone();
        let mut omitted = false;
        let mut assembled = assemble(&working, omitted, &footer_text);
        while utf16_len(&assembled) as f64 > max_chars && working.len() > 1 {
            working.pop();
            omitted = true;
            assembled = assemble(&working, omitted, &footer_text);
        }
        if utf16_len(&assembled) as f64 <= max_chars && working.iter().any(|l| is_finding_line(l)) {
            let shown = entries[..working.len()]
                .iter()
                .filter_map(|(_, tag)| *tag)
                .collect();
            return RenderedFindings {
                text: assembled,
                shown,
            };
        }
    }
    let picked = entries
        .iter()
        .find(|(l, _)| is_finding_line(l))
        .or(entries.first());
    let line = picked.map(|(l, _)| l.as_str()).unwrap_or("");
    let (text, included_line) = clamp_last_line(
        rt,
        &|l: &[String], f: &str| assemble(l, true, f),
        line,
        max_chars,
    );
    let shown = if included_line {
        picked.and_then(|(_, tag)| *tag).into_iter().collect()
    } else {
        Vec::new()
    };
    RenderedFindings { text, shown }
}

/// JS: renderCleanAck(filePath, opts)
pub fn render_clean_ack(rt: &Runtime, file_path: &str, cwd: &str) -> String {
    let display = relativize(rt, file_path, cwd);
    format!("{ENVELOPE_PREFIX} Design hook scanned {display}. No deterministic design-quality issues found. {STEER_LINE}")
}

/// JS: renderPendingAck(filePath, knownFindings, opts)
pub fn render_pending_ack(rt: &Runtime, file_path: &str, known: &[String], cwd: &str) -> String {
    let display = relativize(rt, file_path, cwd);
    let count = known.len();
    let sample = known.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    let more = if count > 3 {
        format!(", +{} more", count - 3)
    } else {
        String::new()
    };
    format!("{ENVELOPE_PREFIX} Design hook scanned {display}. Still has {count} finding(s) flagged earlier this session ({sample}{more}). Handle them before finalizing — the previous reminder still applies.")
}

/// JS: shouldEmitAckForFile(filePath, config)
pub fn should_emit_ack_for_file(file_path: &str, config: &HookConfig) -> bool {
    let ext = js::to_lower_case(&jsp::extname(file_path));
    if ACK_EXTS.contains(&ext.as_str()) {
        return true;
    }
    match_configured_extension(file_path, &config.extensions)
        .map(|c| c.engine == "html")
        .unwrap_or(false)
}

/// The detector option object the hook builds (`{ designSystem? }`).
#[derive(Default, Clone)]
pub struct HookScanOptions {
    pub rule_pack: Option<&'static dyn impeccable_core::rule_pack::RulePack>,
    pub design_system: Option<Rc<DesignSystem>>,
    /// `ScanOptions::ignored_linked_stylesheet`, from the hook's
    /// `detector.ignoreFiles`.
    pub ignored_linked_stylesheet: Option<Rc<dyn Fn(&str) -> bool>>,
}

impl HookScanOptions {
    pub fn md_newer_than_json(&self) -> bool {
        self.design_system
            .as_ref()
            .map(|d| d.md_newer_than_json)
            .unwrap_or(false)
    }
    pub fn to_scan_options(&self) -> ScanOptions {
        ScanOptions {
            inline_ignores: true,
            design_system: self.design_system.clone(),
            viewport: None,
            profile: None,
            rule_pack: self.rule_pack,
            keep_consent_banners: false,
            keep_overlays: false,
            unreported_rules: Vec::new(),
            image_samples: impeccable_detect::engines::ImageSamples::CacheOnly,
            ignored_linked_stylesheet: self.ignored_linked_stylesheet.clone(),
        }
    }
}

/// JS: designSystemOptions(config, detector, projectCwd)
pub fn design_system_options(config: &HookConfig, project_cwd: &str) -> HookScanOptions {
    if !config.design_system_enabled {
        return HookScanOptions::default();
    }
    HookScanOptions {
        design_system: load_design_system_for_cwd(project_cwd).map(Rc::new),
        ..HookScanOptions::default()
    }
}

/// Resolve design rules for the edited workspace without moving hook state,
/// and waive the linked stylesheets `detector.ignoreFiles` covers, matched
/// like the edited file ([`is_ignored_file`]).
/// The design documents a Stop pass under `root` reads: the DESIGN.md and
/// sidecar of the project root and of the repo root, resolved the way
/// [`design_system_options_for_file`] resolves them. The turn-end claim keys
/// on them, so a turn that only edited an inherited DESIGN.md is a new pass.
pub fn stop_design_inputs(rt: &Runtime, root: &str) -> Vec<String> {
    let project = impeccable_context::context::resolve_project(
        root,
        &impeccable_context::target_args::TargetOptions::default(),
        &rt.env,
    );
    let mut out = Vec::new();
    for dir in [&project.project_root, &project.repo_root] {
        if let Some(doc) = resolve_design_md_path(dir) {
            if !out.contains(&doc.path) {
                out.push(doc.path.clone());
            }
            if let Some(sidecar) = resolve_design_sidecar_path(dir, &doc.context_dir) {
                if !out.contains(&sidecar) {
                    out.push(sidecar);
                }
            }
        }
    }
    out
}

const NON_UI_DIR_SEGMENTS: &[&str] = &[
    "test", "tests", "__test__", "__tests__", "spec", "specs", "e2e", "playwright", "cypress",
    "fixture", "fixtures", "__fixtures__", "mock", "mocks", "__mocks__",
    "testdata", "test-data", "stubs", "snapshots", "__snapshots__", "golden", "goldens", "oracle",
    "script", "scripts", "bin", "tools", "tooling", "migrations", "seeds", "tasks", "xtask",
    "bench", "benchmarks", "evals",
];

// Matches lowercase HTML/SVG markup tags (not preceded by an identifier char,
// so TypeScript generics like `Promise<Article>` or `Array<Header>` do not
// match), custom uppercase JSX component tags (self-closing `<Box ... />`,
// JSX attributes `<Card title=...>`, spread `<Box {...p}>`, closing `</Box>`,
// or fragments `</>`), React/JSX runtime element builders, CSS-in-JS template
// tags, or DOM creation/HTML-injection APIs.
re!(
    RENDERED_MARKUP_OR_UI_STYLE_RE,
    r"(?:^|[^A-Za-z0-9_$])<(?:!(?i:doctype)\b|(?:html|head|body|main|section|article|aside|header|footer|nav|div|span|h[1-6]|button|input|form|label|select|textarea|ul|ol|li|table|thead|tbody|tr|td|th|img|svg|canvas|video|audio|iframe|dialog|details|summary|style|link)(?:[\s>/]|$)|[ap](?:\s+[a-z][a-z0-9-]*\s*=|>[^<]*</[ap]>)|[A-Z][A-Za-z0-9_$.]*(?:[^>]*/>|\s+(?:[A-Za-z_$][A-Za-z0-9_$-]*\s*=|\{\s*\.\.\.)))|</(?:[A-Z][A-Za-z0-9_$.]*\s*)?>|(?:\bReact\.createElement\s*\(|\b(?:createElement|jsx|jsxs)\s*\(|\bstyled(?:\.[A-Za-z]+|\s*\()|\b(?:createGlobalStyle|injectGlobal|css|html|keyframes)\s*`|\bdocument\.createElement\s*\(|\.(?:innerHTML|outerHTML)\s*=|\binsertAdjacentHTML\s*\(|\bcustomElements\.define\s*\(|\battachShadow\s*\()"
);

re!(
    TYPED_STYLE_TAG_RE,
    r"\b(?:css|createGlobalStyle|injectGlobal|keyframes|html)\s*<"
);

/// Matches typed CSS-in-JS / HTML tagged template literals such as
/// `css<Props>\`...\``, `css<{ active: boolean }>\`...\``, or
/// `createGlobalStyle<Theme>\`...\``, using the same balanced `<...>` scan
/// (ignoring `=>`) as `crates/detect/src/detect_text.rs`.
fn has_typed_style_template(text: &str) -> bool {
    let bytes = text.as_bytes();
    for m in TYPED_STYLE_TAG_RE.find_iter(text) {
        let mut cursor = m.end() - 1; // points at '<'
        let mut depth = 0i64;
        while cursor < bytes.len() {
            let b = bytes[cursor];
            if b == b'<' {
                depth += 1;
            } else if b == b'>' && cursor > 0 && bytes[cursor - 1] != b'=' {
                depth -= 1;
            }
            cursor += 1;
            if depth == 0 {
                break;
            }
        }
        if depth != 0 {
            continue;
        }
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if bytes.get(cursor) == Some(&b'`') {
            return true;
        }
    }
    false
}

fn is_non_ui_path(rel_posix: &str) -> bool {
    let lower = rel_posix.to_ascii_lowercase();
    let mut parts = lower.split('/').peekable();
    let mut base = "";
    while let Some(seg) = parts.next() {
        if parts.peek().is_none() {
            base = seg;
        } else if NON_UI_DIR_SEGMENTS.contains(&seg) {
            return true;
        }
    }
    if base.contains(".test.")
        || base.contains(".spec.")
        || base.contains(".e2e.")
        || base.contains("_test.")
        || base.contains("_spec.")
        || base.contains(".fixture.")
        || base.contains(".mock.")
        || base.contains(".stub.")
        || base.contains(".snap.")
        || base.starts_with("test_")
        || base.starts_with("spec_")
        || base.starts_with("conftest.")
        || base.starts_with("setuptests.")
        || base.starts_with("test-utils.")
        || base.starts_with("testutils.")
        || base.starts_with("test-helpers.")
        || base.starts_with("testhelpers.")
        || base.starts_with("gruntfile.")
        || base.starts_with("gulpfile.")
        || base.ends_with(".config.js")
        || base.ends_with(".config.ts")
        || base.ends_with(".config.mjs")
        || base.ends_with(".config.cjs")
    {
        return true;
    }
    false
}

/// Whether `file_path` is a UI file eligible for `design-system-*` rules.
/// Skips tests, scripts, fixtures, native packages, non-UI packages, and plain
/// `.ts`/`.js` files that contain no rendered markup or CSS-in-JS. Reuses
/// `impeccable_context::context::package_ui_kind` for native and UI-framework
/// detection.
pub fn is_ui_file_for_design_system(
    rt: &Runtime,
    project_cwd: &str,
    repo_root: &str,
    file_path: &str,
    content: Option<&str>,
) -> bool {
    let rel = relativize(rt, file_path, project_cwd);
    if is_non_ui_path(&rel) {
        return false;
    }
    let ext = js::to_lower_case(&jsp::extname(file_path));
    if matches!(
        ext.as_str(),
        ".html" | ".htm" | ".vue" | ".svelte" | ".astro" | ".css" | ".scss" | ".sass" | ".less"
    ) {
        return true;
    }
    if matches!(ext.as_str(), ".tsx" | ".jsx") {
        let kind = impeccable_context::context::package_ui_kind(file_path, repo_root);
        return kind != impeccable_context::context::PackageUiKind::Native;
    }
    if matches!(ext.as_str(), ".ts" | ".js" | ".mjs" | ".cjs") {
        let kind = impeccable_context::context::package_ui_kind(file_path, repo_root);
        if matches!(
            kind,
            impeccable_context::context::PackageUiKind::Native
                | impeccable_context::context::PackageUiKind::NonUi
        ) {
            return false;
        }
        let owned;
        let text = match content {
            Some(c) => c,
            None => {
                owned = safe_read(file_path).unwrap_or_default();
                owned.as_str()
            }
        };
        return RENDERED_MARKUP_OR_UI_STYLE_RE.is_match(text) || has_typed_style_template(text);
    }
    true
}

pub fn design_system_options_for_file(
    rt: &Runtime,
    config: &HookConfig,
    project_cwd: &str,
    file_path: &str,
) -> HookScanOptions {
    design_system_options_for_file_content(rt, config, project_cwd, file_path, None)
}

pub fn design_system_options_for_file_content(
    rt: &Runtime,
    config: &HookConfig,
    project_cwd: &str,
    file_path: &str,
    content: Option<&str>,
) -> HookScanOptions {
    let ignored_linked_stylesheet: Option<Rc<dyn Fn(&str) -> bool>> = {
        let (proc_cwd, globs, cwd) =
            (rt.proc_cwd.clone(), config.ignore_files.clone(), project_cwd.to_string());
        Some(Rc::new(move |path: &str| is_ignored_file(&proc_cwd, path, &cwd, &globs)))
    };
    if !config.design_system_enabled {
        return HookScanOptions { rule_pack: rt.rule_pack, ignored_linked_stylesheet, ..HookScanOptions::default() };
    }
    let project = impeccable_context::context::resolve_project(
        project_cwd,
        &impeccable_context::target_args::TargetOptions {
            target_path: Some(file_path.to_string()),
        },
        &rt.env,
    );
    if !is_ui_file_for_design_system(rt, project_cwd, &project.repo_root, file_path, content) {
        return HookScanOptions { rule_pack: rt.rule_pack, ignored_linked_stylesheet, ..HookScanOptions::default() };
    }
    // A local DESIGN.md owns the scope even if it has no usable frontmatter.
    // Fall back only when the app has no document, never to a sibling app.
    let root = if resolve_design_md_path(&project.project_root).is_some() {
        &project.project_root
    } else {
        &project.repo_root
    };
    HookScanOptions { rule_pack: rt.rule_pack, ignored_linked_stylesheet, ..design_system_options(config, root) }
}

/// The detector the hook drives: the regex engine from `impeccable-detect`
/// and the static HTML engine through the `HtmlEngine` seam.
pub fn detector_detect_text(
    content: &str,
    file_path: &str,
    scan: &HookScanOptions,
) -> Vec<Finding> {
    let opts = TextOptions {
        profile: None,
        design_system: scan.design_system.as_deref(),
        inline_ignores: true,
        rule_pack: scan.rule_pack,
        tokens: None,
    };
    detect_text(content, file_path, &opts)
}

pub fn detector_detect_html(
    rt: &Runtime,
    file_path: &str,
    scan: &HookScanOptions,
) -> Result<Vec<Finding>, String> {
    let mut sink = std::io::sink();
    rt.html
        .detect_html(file_path, &scan.to_scan_options(), &mut sink)
        .map_err(|e| e.message)
}

pub fn detector_detect_html_source(
    rt: &Runtime,
    content: &str,
    file_path: &str,
    scan: &HookScanOptions,
) -> Result<Vec<Finding>, String> {
    let mut sink = std::io::sink();
    rt.html
        .detect_html_source(content, file_path, &scan.to_scan_options(), &mut sink)
        .map_err(|e| e.message)
}

pub fn design_stale_note(rt: &Runtime) -> String {
    format!(
        "{ENVELOPE_PREFIX} DESIGN.md is newer than .impeccable/design.json. Run {} document to refresh the design-system sidecar.",
        rt.impeccable_command
    )
}

/// JS: appendDesignSystemNote(text, scanOptions)
pub fn append_design_system_note(rt: &Runtime, text: &str, scan: &HookScanOptions) -> String {
    if text.is_empty() || !scan.md_newer_than_json() {
        return text.to_string();
    }
    format!("{text}\n\n{}", design_stale_note(rt))
}

/// JS: consumeSessionNoticeFlag(cache, sessionId, flag)
fn consume_session_notice_flag(cache: &mut Cache, session_id: &str, flag: &str) -> bool {
    let session = ensure_session(cache, session_id);
    if truthy_value(session.get(flag)) {
        return false;
    }
    session.insert(flag.to_string(), Value::Bool(true));
    session.insert("updatedAt".into(), now_value());
    true
}

/// JS: appendDesignSystemNoteOnce(text, scanOptions, cache, sessionId, config)
pub fn append_design_system_note_once(
    rt: &Runtime,
    text: &str,
    scan: &HookScanOptions,
    cache: &mut Cache,
    session_state: &mut crate::hook_sessions::SessionState,
    session_id: &str,
    config: &HookConfig,
) -> String {
    if text.is_empty() || !scan.md_newer_than_json() {
        return text.to_string();
    }
    if session_state.design_note_shown {
        return text.to_string();
    }
    let mc = config.limits.max_chars;
    let mc = if mc == 0.0 || mc.is_nan() {
        DEFAULT_MAX_CHARS
    } else {
        mc
    };
    let max_chars = js::math_max(500.0, mc);
    let note = design_stale_note(rt);
    if (utf16_len(text) + utf16_len(&note) + 2) as f64 > max_chars {
        return text.to_string();
    }
    if !consume_session_notice_flag(cache, session_id, "designNoteShown") {
        session_state.design_note_shown = true;
        return text.to_string();
    }
    if !crate::hook_sessions::claim_session_flag(
        rt,
        session_id,
        crate::hook_sessions::SessionFlag::DesignNoteShown,
    ) {
        session_state.design_note_shown = true;
        return text.to_string();
    }
    session_state.design_note_shown = true;
    append_design_system_note(rt, text, scan)
}

/// JS: designNoteReserve(scanOptions, cache, sessionId)
pub fn design_note_reserve(
    rt: &Runtime,
    scan: &HookScanOptions,
    cache: &mut Cache,
    session_state: &crate::hook_sessions::SessionState,
    session_id: &str,
) -> f64 {
    if !scan.md_newer_than_json() {
        return 0.0;
    }
    if session_state.design_note_shown
        || truthy_value(ensure_session(cache, session_id).get("designNoteShown"))
    {
        return 0.0;
    }
    (utf16_len(&design_stale_note(rt)) + 2) as f64
}

/// JS: footerModeForSession(cache, sessionId) — true when the short footer applies.
pub fn footer_mode_short(
    cache: &mut Cache,
    session_state: &crate::hook_sessions::SessionState,
    session_id: &str,
) -> bool {
    session_state.footer_shown
        || truthy_value(ensure_session(cache, session_id).get("footerShown"))
}

/// Like [`footer_mode_short`], but when the full footer has not yet been shown,
/// atomically claims `FooterShown` under the shared session-flags lock so
/// concurrent edits in the same session never both emit the full footer.
pub fn claim_footer_mode_short(
    rt: &Runtime,
    cache: &mut Cache,
    session_state: &mut crate::hook_sessions::SessionState,
    session_id: &str,
) -> bool {
    if footer_mode_short(cache, session_state, session_id) {
        return true;
    }
    let won = crate::hook_sessions::claim_session_flag(
        rt,
        session_id,
        crate::hook_sessions::SessionFlag::FooterShown,
    );
    session_state.footer_shown = true;
    !won
}

/// JS: commitFooterShown(cache, sessionId, text)
pub fn commit_footer_shown(
    rt: &Runtime,
    cache: &mut Cache,
    session_state: &mut crate::hook_sessions::SessionState,
    session_id: &str,
    text: &str,
) {
    if text.is_empty()
        || (!text.contains(&directive_footer(rt, false))
            && !text.contains(&directive_footer(rt, true)))
    {
        return;
    }
    session_state.footer_shown = true;
    let session = ensure_session(cache, session_id);
    if truthy_value(session.get("footerShown")) {
        return;
    }
    session.insert("footerShown".into(), Value::Bool(true));
    session.insert("updatedAt".into(), now_value());
}

/// JS: payload(text, eventName, harness)
pub fn payload(text: &str, event_name: &str, harness: &str) -> String {
    let mut out = Map::new();
    if harness == "cursor" {
        out.insert("additional_context".into(), Value::String(text.to_string()));
    } else if harness == "github" {
        out.insert("additionalContext".into(), Value::String(text.to_string()));
    } else if matches!(harness, "codex" | "gemini" | "hermes" | "antigravity") && event_name == "Stop" {
        // Codex shares Claude Code's PostToolUse additional-context shape,
        // but its Stop schema rejects unknown fields. Findings that should
        // continue the turn must be a top-level blocking decision (#603).
        // https://developers.openai.com/codex/hooks#stop
        // Hermes' pre_verify plugin hands this same shape to its verify gate.
        // Antigravity expects {"decision":"continue","reason":"..."} on Stop.
        if js::trim(text).is_empty() {
            return String::new();
        }
        let decision = match harness {
            "gemini" => "deny",
            "antigravity" => "continue",
            _ => "block",
        };
        out.insert("decision".into(), Value::String(decision.to_string()));
        out.insert("reason".into(), Value::String(text.to_string()));
    } else {
        let mut inner = Map::new();
        inner.insert(
            "hookEventName".into(),
            Value::String(event_name.to_string()),
        );
        inner.insert("additionalContext".into(), Value::String(text.to_string()));
        out.insert("hookSpecificOutput".into(), Value::Object(inner));
        // VS Code's Copilot extension reads the nested field, its agent host only
        // the top-level one (#1249).
        if harness == "vscode" {
            out.insert("additionalContext".into(), Value::String(text.to_string()));
        }
    }
    serde_json::to_string(&Value::Object(out)).unwrap_or_default()
}

// ── events / harness ──────────────────────────────────────────────────────

re!(
    APPLY_PATCH_FILE_RE,
    r"(?m)^\*\*\* (?:Update|Add) File: ([^\n\r\x{2028}\x{2029}]+)(?:\r\n|\n|\r|\x{2028}|\x{2029}|\z)"
);

/// JS: parseApplyPatchPaths(command, projectCwd)
pub fn parse_apply_patch_paths(rt: &Runtime, command: &str, project_cwd: &str) -> Vec<String> {
    let mut out = Vec::new();
    for m in APPLY_PATCH_FILE_RE.captures_iter(command) {
        let p = js::trim(&m[1]);
        if p.is_empty() {
            continue;
        }
        out.push(if jsp::is_absolute(p) {
            p.to_string()
        } else {
            rt.resolve(&[project_cwd, p])
        });
    }
    out
}

/// JS: resolveTargetFiles(event, projectCwd)
pub fn resolve_target_files(
    rt: &Runtime,
    event: &Map<String, Value>,
    project_cwd: &str,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |p: &str| {
        if !p.is_empty() && !out.iter().any(|x| x == p) {
            out.push(p.to_string());
        }
    };
    let ti = obj_field(event, "tool_input");
    if event.get("tool_name") == Some(&Value::String("apply_patch".to_string())) {
        // Claude Code and Codex carry the patch in `command`; DeepSeek Harness
        // names the same field `input` (#1663).
        if let Some(cmd) = ti.and_then(|t| str_field_any(t, "command")).or_else(|| ti.and_then(|t| str_field_any(t, "input"))) {
            for p in parse_apply_patch_paths(rt, cmd, project_cwd) {
                add(&p);
            }
        }
    }
    if let Some(p) = ti.and_then(|t| str_field(t, "file_path")) {
        add(p);
    }
    if let Some(p) = ti.and_then(|t| str_field(t, "path")) {
        add(p);
    }
    if let Some(p) = str_field(event, "file_path") {
        add(p);
    }
    out
}

fn str_field_any<'a>(map: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    crate::util::str_field_any(map, key)
}

/// JS: resolveHarness(env, event)
pub fn resolve_harness(rt: &Runtime, event: Option<&Map<String, Value>>) -> &'static str {
    match rt.env("IMPECCABLE_HOOK_HARNESS") {
        Some("cursor") => return "cursor",
        Some("github") => return "github",
        Some("grok") => return "grok",
        Some("claude") => return "claude",
        Some("codex") => return "codex",
        Some("gemini") => return "gemini",
        Some("hermes") => return "hermes",
        Some("antigravity") => return "antigravity",
        Some("dsh") => return "dsh",
        _ => {}
    }
    if let Some(ev) = event {
        if matches!(str_field(ev, "hook_event_name"), Some("BeforeTool" | "AfterAgent")) {
            return "gemini";
        }
        if str_field(ev, "conversationId").is_some() && !ev.contains_key("conversation_id") {
            return "antigravity";
        }
        // Grok Build sends camelCase `toolName`/`toolInput`/`hookEventName`
        // and no snake_case pair. GitHub Copilot sends camelCase
        // `toolName`/`toolArgs`. Check Grok first: the old GitHub heuristic
        // (`toolName` and no `tool_input`) also matches Grok, which is how
        // live PostToolUse was classified as Copilot and then skipped with
        // no-file-path (#646).
        if looks_like_grok_envelope(ev) {
            return "grok";
        }
        let has_tool_name = matches!(ev.get("toolName"), Some(Value::String(_)));
        let has_tool_args = ev.contains_key("toolArgs");
        if (has_tool_name || has_tool_args)
            && !ev.contains_key("tool_name")
            && !ev.contains_key("tool_input")
        {
            return "github";
        }
        if str_field(ev, "conversation_id").is_some() {
            return "cursor";
        }
        // Codex turn-scoped events carry `turn_id`. Claude Code does not.
        // Detecting it here means an already-installed Codex hook emits the
        // Codex Stop contract without rewriting the hook command to set
        // IMPECCABLE_HOOK_HARNESS (#603).
        if str_field(ev, "turn_id").is_some() {
            return "codex";
        }
    }
    // The plugin manifest sets this in the handler's `env`, which Grok honors too,
    // so it ranks below the event shapes above.
    if rt.env("IMPECCABLE_HOOK_HARNESS") == Some("vscode") {
        return "vscode";
    }
    "claude"
}

/// JS: hook-lib.mjs#looksLikeGrokEnvelope
fn looks_like_grok_envelope(ev: &Map<String, Value>) -> bool {
    if ev.contains_key("hook_event_name")
        || ev.contains_key("tool_name")
        || ev.contains_key("tool_input")
    {
        return false;
    }
    if ev.contains_key("toolArgs") {
        return false;
    }
    if matches!(ev.get("hookEventName"), Some(Value::String(_))) {
        return true;
    }
    matches!(ev.get("toolName"), Some(Value::String(_))) && ev.contains_key("toolInput")
}

/// JS: hook-lib.mjs#isStopEvent — Stop arrives as Claude's
/// `hook_event_name: "Stop"` or Grok Build's `hookEventName: "stop"`.
/// hook.mjs routes on the raw stdin, before any normalize, so both casings
/// must match here.
pub fn is_stop_event(ev: &Map<String, Value>) -> bool {
    let name = match ev.get("hook_event_name").filter(|v| truthy_value(Some(v))) {
        Some(v) => Some(v),
        None => ev.get("hookEventName"),
    };
    if let Some(Value::String(s)) = name {
        return matches!(js::to_lower_case(s).as_str(), "stop" | "afteragent");
    }
    // Antigravity's documented Stop input carries no event name: it is the
    // conversation envelope plus `terminationReason` / `fullyIdle`, with no
    // `toolCall`. Recognise it by shape so a nameless Stop is not run as an
    // edit.
    name.is_none()
        && matches!(ev.get("conversationId"), Some(Value::String(_)))
        && !ev.contains_key("toolCall")
        && (ev.contains_key("terminationReason") || ev.contains_key("fullyIdle"))
}

/// JS: parseGitHubToolArgs(toolArgs)
pub fn parse_github_tool_args(tool_args: Option<&Value>) -> Map<String, Value> {
    match tool_args {
        Some(Value::Object(o)) => o.clone(),
        Some(Value::String(s)) if !js::trim(s).is_empty() => match serde_json::from_str::<Value>(s)
        {
            Ok(Value::Object(o)) => o,
            _ => Map::new(),
        },
        _ => Map::new(),
    }
}

re!(
    APPLY_PATCH_MARKER_RE,
    r"\*\*\* (?:Begin Patch|Add File:|Update File:|Delete File:)"
);

/// JS: looksLikeApplyPatch(rawArgs)
fn looks_like_apply_patch(raw: Option<&Value>) -> bool {
    let Some(Value::String(s)) = raw else {
        return false;
    };
    if !APPLY_PATCH_MARKER_RE.is_match(s) {
        return false;
    }
    match serde_json::from_str::<Value>(s) {
        Ok(Value::Object(_)) | Ok(Value::Array(_)) => false,
        _ => true,
    }
}

/// JS: applyPatchText(rawArgs)
fn apply_patch_text(raw: Option<&Value>) -> String {
    let pick = |o: &Map<String, Value>| -> String {
        for k in ["patch", "input", "command"] {
            if truthy_value(o.get(k)) {
                return js_string(o.get(k).unwrap());
            }
        }
        String::new()
    };
    match raw {
        Some(Value::String(s)) => {
            if APPLY_PATCH_MARKER_RE.is_match(s) {
                return s.clone();
            }
            pick(&parse_github_tool_args(raw))
        }
        Some(Value::Object(o)) => pick(o),
        _ => String::new(),
    }
}

/// JS: normalizeGitHubEvent(event, projectCwd)
fn normalize_github_event(
    rt: &Runtime,
    event: &Map<String, Value>,
    project_cwd: &str,
) -> Map<String, Value> {
    let cwd = str_field(event, "cwd")
        .map(str::to_string)
        .or_else(|| rt.env_project_dir().map(str::to_string))
        .unwrap_or_else(|| project_cwd.to_string());
    let session_id = event
        .get("sessionId")
        .filter(|v| truthy_value(Some(v)))
        .or_else(|| event.get("session_id").filter(|v| truthy_value(Some(v))))
        .cloned()
        .unwrap_or_else(|| Value::String("unknown".to_string()));
    let tool_name = event
        .get("toolName")
        .filter(|v| truthy_value(Some(v)))
        .or_else(|| event.get("tool_name").filter(|v| truthy_value(Some(v))))
        .cloned()
        .unwrap_or(Value::Null);
    let mut tool_input = obj_field(event, "tool_input").cloned().unwrap_or_default();
    let raw_args = event.get("toolArgs");
    let mut normalized_tool_name = tool_name.clone();
    if tool_name == Value::String("apply_patch".to_string()) || looks_like_apply_patch(raw_args) {
        let patch = apply_patch_text(raw_args);
        if !patch.is_empty() {
            tool_input.insert("command".into(), Value::String(patch));
            normalized_tool_name = Value::String("apply_patch".to_string());
        }
    } else {
        let args = parse_github_tool_args(raw_args);
        let fp = ["path", "file_path", "filePath", "target_file"]
            .iter()
            .find_map(|k| args.get(*k).filter(|v| truthy_value(Some(v))));
        if let Some(Value::String(p)) = fp {
            tool_input.insert("file_path".into(), Value::String(p.clone()));
        }
    }
    let mut out = event.clone();
    out.insert("cwd".into(), Value::String(cwd));
    out.insert("session_id".into(), session_id);
    out.insert("tool_name".into(), normalized_tool_name);
    out.insert("tool_input".into(), Value::Object(tool_input));
    out
}

/// VS Code reports edits in its tools' own shapes (#1249): the agent host's
/// `Edit` carries the patch itself as `tool_input`; the Copilot extension's tools
/// take `filePath`, `replacements[].filePath`, or a patch under `input`. Patches go
/// through the `apply_patch` path, which handles several files.
fn normalize_vscode_event(event: &Map<String, Value>) -> Map<String, Value> {
    let raw = event.get("tool_input");
    let input = raw.and_then(Value::as_object);
    let replaced = input.and_then(|o| o.get("replacements")).and_then(Value::as_array).map(|edits| {
        edits
            .iter()
            .filter_map(|edit| edit.get("filePath").and_then(Value::as_str))
            .map(|path| format!("*** Update File: {path}\n"))
            .collect::<String>()
    });
    let patch = if looks_like_apply_patch(raw) {
        Some(apply_patch_text(raw))
    } else if let Some(patch) = input.and_then(|o| o.get("input")).filter(|v| looks_like_apply_patch(Some(v))) {
        Some(apply_patch_text(Some(patch)))
    } else {
        replaced
    };
    let mut out = event.clone();
    let mut tool_input = input.cloned().unwrap_or_default();
    if let Some(patch) = patch {
        tool_input.insert("command".into(), Value::String(patch));
        out.insert("tool_name".into(), Value::String("apply_patch".to_string()));
    } else if let Some(path) = tool_input.get("filePath").cloned() {
        tool_input.insert("file_path".into(), path);
    }
    out.insert("tool_input".into(), Value::Object(tool_input));
    out
}

/// JS: hook-lib.mjs#normalizeGrokEvent — Grok Build 1.0.5 (captured
/// 2026-08-24) sends camelCase `toolName` / `toolInput` / `sessionId` /
/// `stopHookActive`, plus `cwd` alongside a trailing-slashed
/// `workspaceRoot` (every consumer path.resolve()s, so no stripping here).
/// Only the fields the hook reads are copied; the event name stays
/// camelCase because routing already happened on the raw stdin
/// (is_stop_event) and nothing downstream reads `hook_event_name`.
fn normalize_grok_event(
    rt: &Runtime,
    event: &Map<String, Value>,
    project_cwd: &str,
) -> Map<String, Value> {
    // JS: event.cwd || event.workspaceRoot || envProjectDir(projectCwd) || projectCwd
    let cwd = event
        .get("cwd")
        .filter(|v| truthy_value(Some(v)))
        .cloned()
        .or_else(|| event.get("workspaceRoot").filter(|v| truthy_value(Some(v))).cloned())
        .or_else(|| {
            rt.env("CURSOR_PROJECT_DIR")
                .filter(|v| !v.is_empty())
                .map(|v| Value::String(v.to_string()))
        })
        .unwrap_or_else(|| Value::String(project_cwd.to_string()));
    let session_id = event
        .get("sessionId")
        .filter(|v| truthy_value(Some(v)))
        .or_else(|| event.get("session_id").filter(|v| truthy_value(Some(v))))
        .cloned()
        .unwrap_or_else(|| Value::String("unknown".to_string()));
    // JS: event.toolInput ?? event.tool_input (nullish coalescing)
    let raw_input = match event.get("toolInput") {
        Some(Value::Null) | None => event.get("tool_input"),
        v => v,
    };
    let tool_input = match raw_input {
        Some(Value::Object(o)) => o.clone(),
        _ => Map::new(),
    };
    let tool_name = event
        .get("toolName")
        .filter(|v| truthy_value(Some(v)))
        .or_else(|| event.get("tool_name").filter(|v| truthy_value(Some(v))))
        .cloned()
        .unwrap_or(Value::Null);
    let mut out = event.clone();
    out.insert("cwd".into(), cwd);
    out.insert("session_id".into(), session_id);
    out.insert("tool_name".into(), tool_name);
    out.insert("tool_input".into(), Value::Object(tool_input));
    if event.contains_key("stopHookActive") && !event.contains_key("stop_hook_active") {
        out.insert("stop_hook_active".into(), event.get("stopHookActive").cloned().unwrap_or(Value::Null));
    }
    out
}

/// The workspace folder that contains `edited` (the deepest one when folders
/// nest), else the first folder. Separators and, on Windows, case are compared
/// loosely, since Antigravity may report either spelling.
fn antigravity_workspace_root(roots: &[Value], edited: Option<&str>) -> Option<String> {
    let roots: Vec<&str> = roots.iter().filter_map(Value::as_str).filter(|r| !r.is_empty()).collect();
    let norm = |p: &str| {
        let p = p.replace('\\', "/");
        let p = p.trim_end_matches('/').to_string();
        if cfg!(windows) { p.to_lowercase() } else { p }
    };
    let holder = edited.map(norm).and_then(|file| {
        roots
            .iter()
            .filter(|r| {
                let root = norm(r);
                file == root || file.starts_with(&format!("{root}/"))
            })
            .max_by_key(|r| norm(r).len())
            .copied()
    });
    holder.or_else(|| roots.first().copied()).map(str::to_string)
}

#[cfg(test)]
mod antigravity_workspace_root_tests {
    use super::antigravity_workspace_root;
    use serde_json::json;

    #[test]
    fn an_edit_belongs_to_the_folder_holding_its_file() {
        let roots = json!(["/work/repo-a", "/work/repo-b", "/work/repo-b/packages/ui"]);
        let roots = roots.as_array().unwrap();
        assert_eq!(antigravity_workspace_root(roots, Some("/work/repo-b/src/page.html")).as_deref(), Some("/work/repo-b"));
        assert_eq!(antigravity_workspace_root(roots, Some("/work/repo-b/packages/ui/a.tsx")).as_deref(), Some("/work/repo-b/packages/ui"));
        // A sibling whose name only starts the same way is not a match.
        assert_eq!(antigravity_workspace_root(roots, Some("/work/repo-ab/x.css")).as_deref(), Some("/work/repo-a"));
        assert_eq!(antigravity_workspace_root(roots, None).as_deref(), Some("/work/repo-a"));
        assert_eq!(antigravity_workspace_root(&[], Some("/x")), None);
    }
}

/// Antigravity (`agy` CLI, IDE, 2.0) sends camelCase `conversationId`,
/// `workspacePaths`, `toolCall: { id, name, args }`, and on Stop
/// `continuationActive` and `terminationReason`.
fn normalize_antigravity_event(
    event: &Map<String, Value>,
    project_cwd: &str,
) -> Map<String, Value> {
    let session_id = event
        .get("conversationId")
        .filter(|v| truthy_value(Some(v)))
        .cloned()
        .unwrap_or_else(|| Value::String("unknown".to_string()));
    let tool_call = obj_field(event, "toolCall");
    let tool_name = tool_call
        .and_then(|tc| tc.get("name"))
        .filter(|v| truthy_value(Some(v)))
        .cloned()
        .unwrap_or(Value::Null);
    let mut tool_input = tool_call
        .and_then(|tc| obj_field(tc, "args"))
        .cloned()
        .unwrap_or_default();
    if !tool_input.contains_key("file_path") {
        let file_path = tool_input
            .get("Path")
            .filter(|v| truthy_value(Some(v)))
            .or_else(|| tool_input.get("TargetFile").filter(|v| truthy_value(Some(v))))
            .or_else(|| tool_input.get("path").filter(|v| truthy_value(Some(v))))
            .cloned();
        if let Some(fp) = file_path {
            tool_input.insert("file_path".into(), fp);
        }
    }
    let mut out = event.clone();
    // A multi-root workspace lists every folder; the edit belongs to the one
    // that holds its file, and `record_session_root` carries that into Stop.
    let edited = tool_input.get("file_path").and_then(Value::as_str);
    let cwd = str_field(event, "cwd")
        .map(str::to_string)
        .or_else(|| match event.get("workspacePaths") {
            Some(Value::Array(roots)) => antigravity_workspace_root(roots, edited),
            _ => None,
        })
        .unwrap_or_else(|| project_cwd.to_string());
    out.insert("cwd".into(), Value::String(cwd));
    out.insert("session_id".into(), session_id);
    out.insert("tool_name".into(), tool_name);
    out.insert("tool_input".into(), Value::Object(tool_input));
    if event.get("continuationActive") == Some(&Value::Bool(true))
        && !event.contains_key("stop_hook_active")
    {
        out.insert("stop_hook_active".into(), Value::Bool(true));
    }
    out
}

/// JS: normalizeHookEvent(event, projectCwd, harness)
pub fn normalize_hook_event(
    rt: &Runtime,
    event: &Map<String, Value>,
    project_cwd: &str,
    harness: &str,
) -> Map<String, Value> {
    if harness == "antigravity" {
        return normalize_antigravity_event(event, project_cwd);
    }
    if harness == "github" {
        return normalize_github_event(rt, event, project_cwd);
    }
    if harness == "grok" {
        return normalize_grok_event(rt, event, project_cwd);
    }
    if harness == "vscode" {
        return normalize_vscode_event(event);
    }
    if harness != "cursor" {
        return event.clone();
    }
    let cwd = str_field(event, "cwd")
        .map(str::to_string)
        .or_else(|| match event.get("workspace_roots") {
            Some(Value::Array(roots)) => match roots.first() {
                Some(Value::String(r)) if !r.is_empty() => Some(r.clone()),
                _ => None,
            },
            _ => None,
        })
        .or_else(|| rt.env_project_dir().map(str::to_string))
        .unwrap_or_else(|| project_cwd.to_string());
    let session_id = event
        .get("session_id")
        .filter(|v| truthy_value(Some(v)))
        .or_else(|| {
            event
                .get("conversation_id")
                .filter(|v| truthy_value(Some(v)))
        })
        .cloned()
        .unwrap_or_else(|| Value::String("unknown".to_string()));
    let ti = obj_field(event, "tool_input").cloned().unwrap_or_default();
    let file_path = ti
        .get("file_path")
        .filter(|v| truthy_value(Some(v)))
        .or_else(|| ti.get("path").filter(|v| truthy_value(Some(v))))
        .or_else(|| event.get("file_path").filter(|v| truthy_value(Some(v))))
        .cloned();
    let mut out = event.clone();
    out.insert("cwd".into(), Value::String(cwd));
    out.insert("session_id".into(), session_id);
    if let Some(fp) = file_path {
        let mut ti = ti;
        ti.insert("file_path".into(), fp);
        out.insert("tool_input".into(), Value::Object(ti));
    }
    out
}

// ── targets ───────────────────────────────────────────────────────────────

const UI_CODE_EXTS: &[&str] = &[".jsx", ".tsx", ".vue", ".svelte", ".astro"];
const STYLE_EXTS: &[&str] = &[".css", ".scss", ".sass", ".less"];
const CO_SCAN_STYLE_NAMES: &[&str] = &[
    "styles.css",
    "styles.scss",
    "styles.sass",
    "styles.less",
    "index.css",
    "index.scss",
    "index.sass",
    "index.less",
    "global.css",
    "global.scss",
    "global.sass",
    "global.less",
    "globals.css",
    "globals.scss",
    "globals.sass",
    "globals.less",
];

re!(
    STATIC_STYLE_IMPORT_RE,
    format!(
        r#"(?i)import{WS}+(?:[A-Za-z0-9_*{{}}{},$]+{WS}+from{WS}+)?['"]([^'"]+\.(?:css|scss|sass|less))['"]"#,
        impeccable_core::js::WS_CHARS
    )
);

/// JS: hasPathTraversal(filePath)
pub fn has_path_traversal(p: &str) -> bool {
    p.contains("..")
}

/// JS: isInsideProject(filePath, projectCwd)
pub fn is_inside_project(rt: &Runtime, file_path: &str, project_cwd: &str) -> bool {
    if file_path.is_empty() || project_cwd.is_empty() || has_path_traversal(file_path) {
        return false;
    }
    let rel = rt.relative(project_cwd, file_path);
    rel.is_empty() || (!rel.starts_with("..") && !jsp::is_absolute(&rel))
}

/// JS: canonicalPath(p) — realpath of the nearest existing ancestor plus the
/// remainder; memoized per process.
fn canonical_path(rt: &Runtime, p: &str) -> String {
    let resolved = rt.resolve(&[p]);
    if let Some(c) = rt.canonical_cache.borrow().get(&resolved) {
        return c.clone();
    }
    let mut canonical = resolved.clone();
    let mut dir = resolved.clone();
    let mut tail: Vec<String> = Vec::new();
    loop {
        if let Ok(real) = std::fs::canonicalize(&dir) {
            let real = real.to_string_lossy().into_owned();
            canonical = if tail.is_empty() {
                real
            } else {
                let mut parts: Vec<&str> = vec![real.as_str()];
                parts.extend(tail.iter().map(String::as_str));
                jsp::join(&parts)
            };
            break;
        }
        let parent = jsp::dirname(&dir);
        if parent == dir {
            break;
        }
        tail.insert(0, jsp::basename(&dir));
        dir = parent;
    }
    let mut cache = rt.canonical_cache.borrow_mut();
    if cache.len() >= 1024 {
        cache.clear();
    }
    cache.insert(resolved, canonical.clone());
    canonical
}

/// JS: isScanTargetInsideProject(filePath, projectCwd)
pub fn is_scan_target_inside_project(rt: &Runtime, file_path: &str, project_cwd: &str) -> bool {
    if file_path.is_empty() || project_cwd.is_empty() {
        return false;
    }
    is_inside_project(
        rt,
        &canonical_path(rt, file_path),
        &canonical_path(rt, project_cwd),
    )
}

/// JS: parseStaticStyleImports(content, fromFile, projectCwd)
pub fn parse_static_style_imports(
    rt: &Runtime,
    content: &str,
    from_file: &str,
    project_cwd: &str,
) -> Vec<String> {
    if content.is_empty() {
        return vec![];
    }
    let dir = jsp::dirname(from_file);
    let mut out = Vec::new();
    for m in STATIC_STYLE_IMPORT_RE.captures_iter(content) {
        let p = js::trim(&m[1]);
        if p.is_empty() {
            continue;
        }
        let p = if p.starts_with('.') {
            rt.resolve(&[&dir, p])
        } else if !jsp::is_absolute(p) {
            rt.resolve(&[project_cwd, p])
        } else {
            p.to_string()
        };
        if !is_inside_project(rt, &p, project_cwd) {
            continue;
        }
        out.push(p);
    }
    out
}

/// JS: coLocatedStylesheets(filePath)
pub fn co_located_stylesheets(file_path: &str) -> Vec<String> {
    let dir = jsp::dirname(file_path);
    let base = jsp::basename_ext(file_path, &jsp::extname(file_path));
    let mut candidates: Vec<String> = Vec::new();
    for suffix in [
        ".css",
        ".module.css",
        ".scss",
        ".module.scss",
        ".sass",
        ".module.sass",
        ".less",
        ".module.less",
    ] {
        let p = jsp::join(&[&dir, &format!("{base}{suffix}")]);
        if !candidates.contains(&p) {
            candidates.push(p);
        }
    }
    for name in CO_SCAN_STYLE_NAMES {
        let p = jsp::join(&[&dir, name]);
        if !candidates.contains(&p) {
            candidates.push(p);
        }
    }
    candidates.into_iter().filter(|p| exists(p)).collect()
}

/// JS: normalizeScanTargets(primaryTargets, projectCwd)
pub fn normalize_scan_targets(
    rt: &Runtime,
    primaries: &[String],
    project_cwd: &str,
) -> Vec<String> {
    let base_cwd = if project_cwd.is_empty() {
        rt.proc_cwd.as_str()
    } else {
        project_cwd
    };
    let mut ordered: Vec<String> = Vec::new();
    for p in primaries {
        if ordered.len() >= MAX_SCAN_TARGETS {
            break;
        }
        let abs = if has_path_traversal(p) || jsp::is_absolute(p) {
            p.clone()
        } else {
            rt.resolve(&[base_cwd, p])
        };
        if !ordered.contains(&abs) {
            ordered.push(abs);
        }
    }
    ordered
}

/// JS: expandScanTargets(primaryTargets, projectCwd)
pub fn expand_scan_targets(rt: &Runtime, primaries: &[String], project_cwd: &str) -> Vec<String> {
    let mut ordered = normalize_scan_targets(rt, primaries, project_cwd);
    if ordered.is_empty() {
        return vec![];
    }
    let base_cwd = if project_cwd.is_empty() {
        rt.proc_cwd.clone()
    } else {
        project_cwd.to_string()
    };
    let normalized_primaries = ordered.clone();
    let add = |ordered: &mut Vec<String>, p: &str| {
        if ordered.len() >= MAX_SCAN_TARGETS {
            return;
        }
        let abs = if has_path_traversal(p) || jsp::is_absolute(p) {
            p.to_string()
        } else {
            rt.resolve(&[&base_cwd, p])
        };
        if !ordered.contains(&abs) {
            ordered.push(abs);
        }
    };
    for p in &normalized_primaries {
        if ordered.len() >= MAX_SCAN_TARGETS {
            break;
        }
        if !is_inside_project(rt, p, &base_cwd) {
            continue;
        }
        let ext = js::to_lower_case(&jsp::extname(p));
        if STYLE_EXTS.contains(&ext.as_str()) || !UI_CODE_EXTS.contains(&ext.as_str()) {
            continue;
        }
        let content = safe_read(p).unwrap_or_default();
        for imp in parse_static_style_imports(rt, &content, p, project_cwd) {
            add(&mut ordered, &imp);
            if ordered.len() >= MAX_SCAN_TARGETS {
                break;
            }
        }
        for col in co_located_stylesheets(p) {
            add(&mut ordered, &col);
            if ordered.len() >= MAX_SCAN_TARGETS {
                break;
            }
        }
    }
    ordered
}

// ── audit log ─────────────────────────────────────────────────────────────

/// JS: writeAuditLog(env, entry, cwd)
pub fn write_audit_log(rt: &Runtime, entry: &Map<String, Value>, cwd: &str) -> bool {
    let base_cwd = str_field(entry, "cwd").unwrap_or(cwd).to_string();
    let target = match rt.env("IMPECCABLE_HOOK_LOG").filter(|v| !v.is_empty()) {
        Some(t) => Some(t.to_string()),
        None => read_config(&base_cwd).audit_log,
    };
    let Some(target) = target.filter(|t| !t.is_empty()) else {
        return false;
    };
    let expanded = if let Some(rest) = target.strip_prefix("~/") {
        let home = rt
            .env("HOME")
            .filter(|v| !v.is_empty())
            .or_else(|| rt.env("USERPROFILE").filter(|v| !v.is_empty()))
            .unwrap_or(".");
        jsp::join(&[home, rest])
    } else if jsp::is_absolute(&target) {
        target.clone()
    } else {
        rt.resolve(&[&base_cwd, &target])
    };
    if std::fs::create_dir_all(jsp::dirname(&expanded)).is_err() {
        return false;
    }
    let mut record = Map::new();
    record.insert("ts".into(), Value::String(iso_now()));
    for (k, v) in entry {
        record.insert(k.clone(), v.clone());
    }
    let line = format!(
        "{}\n",
        serde_json::to_string(&Value::Object(record)).unwrap_or_default()
    );
    use std::io::Write;
    match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&expanded)
    {
        Ok(mut f) => f.write_all(line.as_bytes()).is_ok(),
        Err(_) => false,
    }
}

/// `matchesAnyGlob` re-export for the verbs.
pub fn matches_any_glob_list(file_path: &str, globs: &[String]) -> bool {
    matches_any_glob(file_path, globs)
}

/// The value normalizer, re-exported for hook-admin.
pub fn normalize_ignore_value_str(v: &str) -> String {
    normalize_ignore_value(v)
}

/// The rule normalizer, re-exported.
pub fn normalize_rule_id(v: &str) -> String {
    normalize_ignore_rule(v)
}

/// UTF-16 slice helper re-export used by the before-edit projection.
pub fn js_slice(s: &str, start: usize, end: usize) -> String {
    slice_utf16(s, start, end)
}

/// A live variant session owns files carrying preview scaffolding: the
/// wrapper a generate publishes and the carbonize block an accept leaves
/// until cleanup. Findings on those files are noise (variants are meant to
/// be tried, not audited) and acting on them derails the session mid-cycle,
/// so every hook entry stands down on the markers; `live-complete` verifies
/// the file once the accepted variant is permanent.
pub fn has_live_preview_markers(content: &str) -> bool {
    content.contains("data-impeccable-variants=") || content.contains("impeccable-carbonize-start")
}
