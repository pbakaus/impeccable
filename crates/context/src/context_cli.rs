//! JS: context.mjs `cli()` and its directive builders.

use crate::context::*;
use crate::design_map::{self, MAP_BUDGET};
use crate::jsp;
use crate::provider::Provider;
use crate::staleness::{collect_boot_findings, design_sidecar_candidates_for, finding, BootExtras, Finding};
use crate::staleness_notice::{build_staleness_directive, filter_fresh_findings, staleness_check_disabled};
use crate::target_args::{has_target_option, parse_target_options, TargetOptions};
use crate::util::*;
use impeccable_common::Io;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{Map, Value};

const CHECK_INTERVAL_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
const RENOTIFY_INTERVAL_MS: f64 = 7.0 * 24.0 * 60.0 * 60.0 * 1000.0;
const FETCH_TIMEOUT_MS: u64 = 1200;
// Claude Code truncates Bash output at 30,000 characters by default; the headroom keeps the trailing directives visible.
const OUTPUT_BUDGET_CHARS: usize = 24_000;

/// The look-pick reminder under a `NO_PRODUCT_MD` intro that names no seeded
/// world, unless the same reply prints `TASTE_APPLY`. It pairs with the pick stop
/// on a direction roll (`seed_text::STOP_PICK`) and reaches the runs that build
/// without rolling. The wording is the measured one: change it only with a new
/// side-by-side run.
const LOOK_PICK: &str = "LOOK PICK: when this request needs a new or replacement look (first page of a project, redesign, rebrand), the user picks it on the decision page (concept-seed, then serve-question --start) before any site file or site image. That page is the next piece of work, not a permission request; code-first or a clear brief is not a pick.";

pub fn hook_manifests_for(provider_id: &str) -> &'static [&'static str] {
    match provider_id {
        "antigravity" => &[".agents/hooks.json"],
        "claude-code" => &[".claude/settings.local.json", ".claude/settings.json"],
        "codex" | "agents" => &[".codex/hooks.json"],
        "cursor" => &[".cursor/hooks.json"],
        "github" => &[".github/hooks/impeccable.json"],
        "gemini" => &[".gemini/settings.json"],
        _ => &[],
    }
}

/// The project skill folder `impeccable hooks on` needs before it writes this
/// provider's manifest. `None`: that verb has no target for the provider.
fn hooks_on_skill_folder(provider_id: &str) -> Option<&'static str> {
    let dir = match provider_id {
        "antigravity" => ".agent",
        "claude-code" => ".claude",
        "codex" | "agents" => ".agents",
        "cursor" => ".cursor",
        "github" => ".github",
        "gemini" => ".gemini",
        _ => return None,
    };
    crate::hook_wiring::HOOK_MANIFEST_TARGETS.iter().find(|target| target.provider == dir).map(|target| target.skill_rel)
}

/// Claude Code's active user configuration directory. An explicit account is
/// exclusive; a relative CLAUDE_CONFIG_DIR is resolved against the caller.
pub fn claude_config_dir(cwd: &str, env: &Env) -> String {
    claude_config_dir_under(cwd, env, &crate::util::homedir(env))
}

fn claude_config_dir_under(cwd: &str, env: &Env, home: &str) -> String {
    match env_nonempty(env, "CLAUDE_CONFIG_DIR") {
        Some(dir) => jsp::resolve(cwd, &[dir]),
        None => jsp::join(&[home, ".claude"]),
    }
}

/// The user-level hook manifest this provider's harness loads:
/// Claude's `$CLAUDE_CONFIG_DIR/settings.json` (default `~/.claude`); Codex and agents `$CODEX_HOME/hooks.json`
/// (relative to cwd), or `~/.codex/hooks.json` when CODEX_HOME is unset or
/// empty. A non-empty CODEX_HOME is exclusive. Cursor's `~/.cursor/hooks.json`
/// is where a global install writes its hooks (#1190).
pub fn user_hook_manifest(provider_id: &str, cwd: &str, env: &Env) -> Option<String> {
    user_hook_manifest_under(provider_id, cwd, env, &crate::util::homedir(env))
}

/// `user_hook_manifest` with the home directory given, so an installer that
/// already resolved home writes exactly the file the readers look up.
pub fn user_hook_manifest_under(provider_id: &str, cwd: &str, env: &Env, home: &str) -> Option<String> {
    match provider_id {
        "antigravity" => Some(jsp::join(&[home, ".gemini", "config", "hooks.json"])),
        "claude-code" => Some(jsp::join(&[&claude_config_dir_under(cwd, env, home), "settings.json"])),
        "codex" | "agents" => Some(match env_nonempty(env, "CODEX_HOME") {
            Some(root) => std::path::Path::new(cwd).join(root).join("hooks.json").to_string_lossy().into_owned(),
            None => jsp::join(&[home, ".codex", "hooks.json"]),
        }),
        "cursor" => Some(jsp::join(&[home, ".cursor", "hooks.json"])),
        _ => None,
    }
}

const STOP_REVIEW_PROVIDERS: [&str; 4] = ["antigravity", "claude-code", "codex", "agents"];

// Only the launcher-era design hook counts as an active automatic hook. A
// manifest that still names the JS-era `.mjs` script (a pre-launcher install
// that has since been updated) points at a file that no longer exists, so the
// hook is dead; treating it as active would wrongly suppress the manual
// detector fallback and leave the detector dark. Install/update repair such a
// manifest; until then `MANUAL_DETECTOR_REQUIRED` fires.
fn value_has_hook_marker(v: &Value) -> bool {
    match v {
        Value::String(s) => crate::hook_markers::is_launcher_design_hook_command(s),
        Value::Array(a) => a.iter().any(value_has_hook_marker),
        Value::Object(o) => o.values().any(value_has_hook_marker),
        _ => false,
    }
}

pub fn hook_enabled_at(root: &str, env: &Env) -> bool {
    if truthy_env(env, "IMPECCABLE_HOOK_DISABLED") {
        return false;
    }
    let mut enabled = true;
    for name in [".impeccable/config.json", ".impeccable/config.local.json"] {
        if let Some(raw) = read_json(&jsp::join(&[root, name])) {
            if let Some(hook) = raw.get("hook") {
                if crate::staleness::js_truthy(hook) {
                    if let Some(h) = hook.as_object() {
                        if let Some(e) = h.get("enabled") {
                            enabled = e != &Value::Bool(false);
                        }
                    }
                }
            }
        }
    }
    enabled
}

fn is_native(platform: Option<&str>) -> bool {
    matches!(platform, Some("ios") | Some("android") | Some("adaptive"))
}

fn optional_claude_config_dir(cwd: &str, env: &Env) -> Option<String> {
    if let Some(dir) = env_nonempty(env, "CLAUDE_CONFIG_DIR") {
        return Some(jsp::resolve(cwd, &[dir]));
    }
    let home = crate::util::homedir(env);
    if home.is_empty() {
        return None;
    }
    Some(jsp::join(&[&home, ".claude"]))
}

fn is_impeccable_plugin_key(key: &str) -> bool {
    key == "impeccable" || key.starts_with("impeccable@")
}

fn plugin_launcher_exists(plugin_root: &str) -> bool {
    let posix = jsp::join(&[plugin_root, "skills", "impeccable", "scripts", "impeccable"]);
    if cfg!(windows) {
        let cmd = jsp::join(&[plugin_root, "skills", "impeccable", "scripts", "impeccable.cmd"]);
        exists(&cmd) || exists(&posix)
    } else {
        exists(&posix)
    }
}

fn plugin_root_has_design_hook(plugin_root: &str) -> bool {
    if !plugin_launcher_exists(plugin_root) {
        return false;
    }
    let manifest = jsp::join(&[plugin_root, "hooks", "hooks.json"]);
    read_json(&manifest)
        .and_then(|raw| crate::hook_markers::active_manifest_hook_subtree(&raw))
        .is_some_and(|hooks| crate::staleness::js_truthy(&hooks) && value_has_hook_marker(&hooks))
}

fn plugin_root_from_skill_dir(skill_dir: &str) -> Option<String> {
    let skills_dir = jsp::dirname(skill_dir);
    if jsp::basename(&skills_dir) != "skills" {
        return None;
    }
    let root = jsp::dirname(&skills_dir);
    (root != skills_dir).then_some(root)
}

fn same_resolved_path(a: &str, b: &str) -> bool {
    let ra = jsp::resolve(a, &[]);
    let rb = jsp::resolve(b, &[]);
    if cfg!(windows) {
        ra.eq_ignore_ascii_case(&rb)
    } else {
        ra == rb
    }
}

fn installed_plugin_entry_matches(entry: &Value, roots: &[String]) -> bool {
    let Some(obj) = entry.as_object() else { return false };
    let scope = obj.get("scope").and_then(Value::as_str).unwrap_or("");
    if matches!(scope, "project" | "local") {
        let Some(project_path) = obj.get("projectPath").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            return false;
        };
        if !roots.iter().any(|r| same_resolved_path(r, project_path)) {
            return false;
        }
    }
    obj.get("installPath")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .is_some_and(plugin_root_has_design_hook)
}

fn plugin_cache_has_design_hook(claude_dir: &str, key: &str) -> bool {
    let Some((name, marketplace)) = key.split_once('@') else { return false };
    let safe = |s: &str| !s.is_empty() && s != "." && s != ".." && !s.contains('/') && !s.contains('\\');
    if !safe(name) || !safe(marketplace) {
        return false;
    }
    let base = jsp::join(&[claude_dir, "plugins", "cache", marketplace, name]);
    if plugin_root_has_design_hook(&base) {
        return true;
    }
    let Ok(entries) = std::fs::read_dir(&base) else { return false };
    for entry in entries.flatten().take(16) {
        let path = entry.path();
        if path.is_dir() && plugin_root_has_design_hook(&path.to_string_lossy()) {
            return true;
        }
    }
    false
}

/// Whether an Impeccable Claude Code plugin (e.g. `impeccable@impeccable`) is
/// enabled in project or user `enabledPlugins` settings and backed by a plugin
/// `hooks/hooks.json` carrying a live Impeccable launcher design hook whose
/// launcher exists on disk (#2137).
///
/// Higher-precedence settings (`settings.local.json` over `settings.json`,
/// project over user) override lower-precedence ones, and `disableAllHooks: true`
/// disables plugin hooks too. When `scan_cache` is false (boot/`context`), only
/// bounded direct file reads run (`skill_dir` and `installed_plugins.json`),
/// with zero directory walks; `doctor` and `hooks status`/`on` pass `true` to
/// also probe `plugins/cache/<marketplace>/<plugin>` when `installed_plugins.json`
/// is absent.
pub fn claude_plugin_hook_active(
    roots: &[String],
    cwd: &str,
    env: &Env,
    skill_dir: Option<&str>,
    scan_cache: bool,
) -> bool {
    let claude_dir = optional_claude_config_dir(cwd, env);
    let mut settings_files: Vec<String> = Vec::new();
    if let Some(dir) = &claude_dir {
        settings_files.push(jsp::join(&[dir, "settings.json"]));
        settings_files.push(jsp::join(&[dir, "settings.local.json"]));
    }
    for root in roots.iter().rev() {
        settings_files.push(jsp::join(&[root, ".claude", "settings.json"]));
        settings_files.push(jsp::join(&[root, ".claude", "settings.local.json"]));
    }
    let mut states: std::collections::HashMap<String, bool> = std::collections::HashMap::new();
    let mut disable_all_hooks = false;
    for path in &settings_files {
        let Some(raw) = read_json(path) else { continue };
        if let Some(b) = raw.get("disableAllHooks").and_then(Value::as_bool) {
            disable_all_hooks = b;
        }
        if let Some(enabled) = raw.get("enabledPlugins").and_then(Value::as_object) {
            for (key, val) in enabled {
                if is_impeccable_plugin_key(key) {
                    if let Some(b) = val.as_bool() {
                        states.insert(key.clone(), b);
                    }
                }
            }
        }
    }
    if disable_all_hooks {
        return false;
    }
    let enabled_keys: Vec<String> = states
        .into_iter()
        .filter_map(|(k, v)| v.then_some(k))
        .collect();
    if enabled_keys.is_empty() {
        return false;
    }
    if skill_dir
        .and_then(plugin_root_from_skill_dir)
        .is_some_and(|root| plugin_root_has_design_hook(&root))
    {
        return true;
    }
    let Some(dir) = claude_dir else { return false };
    if let Some(raw) = read_json(&jsp::join(&[&dir, "plugins", "installed_plugins.json"])) {
        let plugins_map = raw.get("plugins").and_then(Value::as_object).or_else(|| raw.as_object());
        if let Some(plugins) = plugins_map {
            for key in &enabled_keys {
                let Some(entry) = plugins.get(key) else { continue };
                let matched = match entry {
                    Value::Array(items) => items.iter().any(|item| installed_plugin_entry_matches(item, roots)),
                    Value::Object(_) => installed_plugin_entry_matches(entry, roots),
                    _ => false,
                };
                if matched {
                    return true;
                }
            }
        }
    }
    scan_cache && enabled_keys.iter().any(|key| plugin_cache_has_design_hook(&dir, key))
}

/// JS: automaticHookMode(ctx)
pub fn automatic_hook_mode(ctx: &Ctx, cwd: &str, env: &Env, provider: &Provider) -> &'static str {
    if is_native(ctx.platform.as_deref()) {
        return "none";
    }
    let active_root = jsp::resolve(if ctx.project_root.is_empty() { cwd } else { &ctx.project_root }, &[]);
    if !hook_enabled_at(&active_root, env) {
        return "none";
    }
    // Hermes runs the hook from a plugin in its home dir, at turn end (#1178).
    if provider.id == "hermes" {
        let home = crate::hermes::hermes_global_home(env, cwd, &crate::util::homedir(env));
        return if crate::hermes::plugin_enabled(&home) { "stop" } else { "none" };
    }
    // Pi runs the hook from an extension, at turn end. A loaded extension
    // names its session to the shells Pi starts, beside the id Pi's shell
    // tools export there, so one that is installed but disabled, or not
    // loaded yet, keeps the manual detector fallback.
    if provider.id == "pi" {
        let loaded = env_nonempty(env, crate::pi::HOOK_SESSION_ENV);
        return if loaded.is_some() && loaded == env_nonempty(env, "PI_SESSION_ID") { "stop" } else { "none" };
    }
    // DeepSeek Harness does the same from a bundle the profile loads (#1663).
    if provider.id == "dsh" {
        let home = crate::dsh::dsh_home(env, cwd, &crate::util::homedir(env));
        return if crate::dsh::plugin_enabled(&home) { "stop" } else { "none" };
    }
    // Gemini's manifest carries only the session and build-completion hooks,
    // no detector pass, so it never counts as automatic coverage.
    if provider.id == "gemini" {
        return "none";
    }
    let roots = hook_manifest_search_roots(ctx, cwd, env);
    if matches!(provider.id.as_str(), "claude-code" | "source")
        && claude_plugin_hook_active(&roots, cwd, env, provider.skill_dir.as_deref(), false)
    {
        return "stop";
    }
    let manifests = hook_manifests_for(&provider.id);
    for root in &roots {
        // A manifest can live above the resolved product. Honor the hook
        // lifecycle config beside that manifest before treating it as active
        // coverage (#710).
        if !hook_enabled_at(root, env) {
            continue;
        }
        for rel in manifests {
            if let Some(raw) = read_json(&jsp::join(&[root, rel])) {
                if let Some(h) = crate::hook_markers::active_manifest_hook_subtree(&raw) {
                    if crate::staleness::js_truthy(&h) && value_has_hook_marker(&h) {
                        return if STOP_REVIEW_PROVIDERS.contains(&provider.id.as_str()) { "stop" } else { "per-edit" };
                    }
                }
            }
        }
    }
    if let Some(path) = user_hook_manifest(&provider.id, cwd, env) {
        if let Some(raw) = read_json(&path) {
            if let Some(hooks) = crate::hook_markers::active_manifest_hook_subtree(&raw) {
                if crate::staleness::js_truthy(&hooks) && value_has_hook_marker(&hooks) {
                    return if STOP_REVIEW_PROVIDERS.contains(&provider.id.as_str()) { "stop" } else { "per-edit" };
                }
            }
        }
    }
    "none"
}

/// JS: context.mjs#hookManifestSearchRoots
///
/// Harness project settings are discovered by walking up from the resolved
/// project root. Its hook manifest can live at an enclosing git root, so
/// checking only projectRoot produces a false MANUAL_DETECTOR_REQUIRED
/// directive. Starting from projectRoot also prevents an explicit target from
/// borrowing an unrelated manifest near the caller. The walk itself is the
/// authority: do not append repoRoot afterward, because `resolve_project` can
/// retain an outer workspace root for a target inside an independent nested
/// Git repository. A linked worktree nested in its own main checkout (Claude
/// Code's `.claude/worktrees/<name>`) does not stop the walk, so it still finds
/// the checkout's manifest (#1016); any other `.git` does.
/// Walk up from `dir` to its enclosing git boundary (without crossing `$HOME`)
/// to locate project-scoped harness settings and hook caches.
pub fn hook_search_roots_for_dir(dir: &str, env: &Env) -> Vec<String> {
    let mut roots: Vec<String> = Vec::new();
    let mut current = jsp::resolve(dir, &[]);
    let home_raw = crate::util::homedir(env);
    let home = if home_raw.is_empty() { String::new() } else { jsp::resolve(&home_raw, &[]) };
    loop {
        if !home.is_empty() && current == home {
            break;
        }
        if !roots.contains(&current) {
            roots.push(current.clone());
        }
        if crate::context::has_git_boundary(&current)
            && !impeccable_common::git::linked_worktree_checkout(&current)
                .is_some_and(|checkout| crate::context::is_path_inside(&current, &checkout))
        {
            break;
        }
        let parent = jsp::dirname(&current);
        if parent == current {
            break;
        }
        current = parent;
    }
    roots
}

fn hook_manifest_search_roots(ctx: &Ctx, cwd: &str, env: &Env) -> Vec<String> {
    let start = if ctx.project_root.is_empty() { cwd } else { &ctx.project_root };
    hook_search_roots_for_dir(start, env)
}

fn read_build_path_at(root: &str) -> Option<(String, String)> {
    let mut found: Option<(String, String)> = None;
    for name in ["config.json", "config.local.json"] {
        if let Some(raw) = read_json(&jsp::join(&[root, ".impeccable", name])) {
            if let Some(bp) = raw.get("buildPath").and_then(|v| v.as_str()) {
                if bp == "comp" || bp == "code" {
                    found = Some((bp.to_string(), format!(".impeccable/{}", name)));
                }
            }
        }
    }
    found
}

/// The recorded build-path default and the file it came from: projectRoot
/// (or cwd) then repoRoot, `config.local.json` over `config.json` within a
/// root, only an exact `comp` / `code` counts, first root with a value wins.
pub fn recorded_build_path(ctx: &Ctx, cwd: &str) -> Option<(String, String)> {
    let mut roots: Vec<String> = Vec::new();
    for r in [if ctx.project_root.is_empty() { cwd } else { &ctx.project_root }, &ctx.repo_root] {
        if r.is_empty() {
            continue;
        }
        let a = jsp::resolve(r, &[]);
        if !roots.contains(&a) {
            roots.push(a);
        }
    }
    roots.iter().find_map(|root| read_build_path_at(root))
}

fn explicit_command(args: &[String]) -> Option<&str> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--command" {
            return args.get(i + 1).map(String::as_str).filter(|v| !v.is_empty() && !v.starts_with('-'));
        }
        if let Some(v) = args[i].strip_prefix("--command=") {
            if !v.is_empty() {
                return Some(v);
            }
        }
        i += 1;
    }
    None
}

fn command_needs_image_gen(command: Option<&str>) -> bool {
    match command {
        None => true,
        Some(c) => matches!(c, "init" | "teach" | "shape" | "new-work" | "craft" | "visualize" | "overdrive" | "delight"),
    }
}

fn parse_bool_flag(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn read_polish_align_at(root: &str) -> Option<bool> {
    let mut found: Option<bool> = None;
    for name in ["config.json", "config.local.json"] {
        if let Some(raw) = read_json(&jsp::join(&[root, ".impeccable", name])) {
            if let Some(v) = raw.get("polishAlign").and_then(|v| v.as_bool()) {
                found = Some(v);
            }
        }
    }
    found
}

/// Whether `polish` should run `measure align` + `shot --view guides` (on by default).
/// `IMPECCABLE_POLISH_ALIGN` in env overrides project/repo/user config;
/// within a root `config.local.json` overrides `config.json`.
fn polish_align_enabled(ctx: &Ctx, cwd: &str, env: &Env) -> bool {
    if let Some(raw) = env.get("IMPECCABLE_POLISH_ALIGN") {
        if let Some(flag) = parse_bool_flag(raw) {
            return flag;
        }
    }
    let mut roots: Vec<String> = Vec::new();
    for r in [if ctx.project_root.is_empty() { cwd } else { &ctx.project_root }, &ctx.repo_root] {
        if r.is_empty() {
            continue;
        }
        let a = jsp::resolve(r, &[]);
        if !roots.contains(&a) {
            roots.push(a);
        }
    }
    if let Some(v) = roots.iter().find_map(|root| read_polish_align_at(root)) {
        return v;
    }
    let home = crate::util::homedir(env);
    if !home.is_empty() {
        if let Some(raw) = read_json(&jsp::join(&[&home, ".impeccable", "config.json"])) {
            if let Some(v) = raw.get("polishAlign").and_then(|v| v.as_bool()) {
                return v;
            }
        }
    }
    true
}

fn append_instruments_directive(parts: &mut Parts, ctx: &Ctx, cwd: &str, env: &Env) {
    if !is_native(ctx.platform.as_deref()) && polish_align_enabled(ctx, cwd, env) {
        parts.push("INSTRUMENTS: measure align available; polish runs it.".to_string());
    }
}

fn append_image_gen_directive(parts: &mut Parts, command: Option<&str>, env: &Env, provider: &Provider) {
    if !command_needs_image_gen(command) || !env.get("OPENAI_API_KEY").map(|v| !v.is_empty()).unwrap_or(false) {
        return;
    }
    // Keep a compact boot signal whenever OPENAI_API_KEY is set (unless --command names
    // a non-image verb) so paths that skip concept-seed (such as a fully pinned direction)
    // still see the fallback availability alongside concept-seed's PRESENTATION line.
    parts.push(format!(
        "IMAGE_GEN_AVAILABLE: Prefer a harness-native image tool whenever one exists. OpenAI fallback is `{} --prompt-file <prompt.txt> --out <file>` ({}, billed to the user's key; say so before the first render, and never use it when a native tool exists). Visualizing a direction before building it measurably strengthens the result.",
        provider.verb_cmd("generate-image"),
        crate::generate_image::DEFAULT_MODEL,
    ));
}

/// A world the person chose is the visual authority, before any code carries it and
/// after. Without this line the boot reads as "no visual authority", and an agent
/// rolls a new world. With code in the project the line still fires: the engine
/// cannot tell a scaffold's starter CSS from a build in the world, and concept-seed
/// settles on the world either way, so the boot says the world outranks the code.
fn append_seeded_world_directive(parts: &mut Parts, ctx: &Ctx) {
    let Some(id) = seeded_world(ctx.design.as_deref()) else { return };
    if ctx.has_visual_implementation {
        parts.push(format!(
            "SEEDED_WORLD: DESIGN.md names the catalog world `{id}` (from `impeccable world`). It outranks existing styles such as starter CSS: build inside it per reference/new-work.md, and download and inspect its `Reference image:` before designing (on code-led builds too). Never roll, re-pick, or replace it on your own initiative; an explicit request from the person for a redesign or a different world overrides this (follow the redesign flow in reference/new-work.md with `--replace-world`)."
        ));
        return;
    }
    parts.push(format!(
        "SEEDED_WORLD: DESIGN.md names the catalog world `{id}` (from `impeccable world`), and no code carries it yet. Build inside it per reference/new-work.md, and download and inspect its `Reference image:` before designing (on code-led builds too). Never roll, re-pick, or replace it on your own initiative; an explicit request from the person for a redesign or a different world overrides this (follow the redesign flow in reference/new-work.md with `--replace-world`)."
    ));
}

const HOOK_EVIDENCE_WINDOW_MS: f64 = 7.0 * 24.0 * 60.0 * 60.0 * 1000.0;

/// Whether `cache_path` holds a hook session updated within the last 7 days.
pub fn hook_cache_has_recent_session(cache_path: &str) -> bool {
    let now = now_ms();
    read_json(cache_path).is_some_and(|cache| {
        cache.get("sessions").and_then(Value::as_object).is_some_and(|sessions| sessions.values().any(|session| {
            session.get("updatedAt").and_then(Value::as_f64).is_some_and(|at| now - at <= HOOK_EVIDENCE_WINDOW_MS)
        }))
    })
}

/// A plugin or app-bundled hook leaves no manifest in reach, but every hook era
/// records its sessions in `.impeccable/hook.cache.json`: a session updated in the
/// last 7 days counts as an installed hook, a removed one included (#1392).
/// The first root is the active project, whose own config turns the hook off
/// for it even when an enclosing root's cache is recent.
pub fn hook_ran_recently(roots: &[String], env: &Env) -> bool {
    roots.first().is_some_and(|active| hook_enabled_at(active, env)) && roots.iter().any(|root| {
        hook_enabled_at(root, env)
            && hook_cache_has_recent_session(&jsp::join(&[root, ".impeccable", "hook.cache.json"]))
    })
}

fn current_hook_wiring(ctx: &Ctx, cwd: &str, env: &Env, provider: &Provider) -> bool {
    let roots = hook_manifest_search_roots(ctx, cwd, env);
    let active_enabled = roots.first().is_some_and(|active| hook_enabled_at(active, env));
    let provider_dir = match provider.id.as_str() {
        "claude-code" => ".claude", "codex" | "agents" => ".agents",
        "cursor" => ".cursor", "github" => ".github",
        // A plugin install resolves to `source`: recognize an enabled Claude Code
        // plugin with a live `hooks/hooks.json` immediately, before any cache exists (#2137),
        // and keep recent cache evidence as fallback (#1392).
        "source" => {
            return active_enabled
                && (claude_plugin_hook_active(&roots, cwd, env, provider.skill_dir.as_deref(), false)
                    || hook_ran_recently(&roots, env));
        }
        _ => return automatic_hook_mode(ctx, cwd, env, provider) != "none",
    };
    if provider.id == "claude-code"
        && active_enabled
        && claude_plugin_hook_active(&roots, cwd, env, provider.skill_dir.as_deref(), false)
    {
        return true;
    }
    let target = crate::hook_wiring::HOOK_MANIFEST_TARGETS.iter().find(|t| t.provider == provider_dir).unwrap();
    let expected = (target.manifest)();
    automatic_hook_mode(ctx, cwd, env, provider) != "none" &&
        (roots.iter().any(|root|
            hook_enabled_at(root, env) && hook_manifests_for(&provider.id).iter().any(|rel|
                crate::hook_wiring::manifest_is_wired(&jsp::join(&[root, rel]), &expected)))
        || user_hook_manifest(&provider.id, cwd, env).is_some_and(|path|
            crate::hook_wiring::manifest_is_wired(&path, &expected)))
        || hook_ran_recently(&roots, env)
}

fn append_detector_fallback(parts: &mut Parts, ctx: &Ctx, cwd: &str, env: &Env, provider: &Provider) {
    if provider.is_openai_plugin {
        let host = crate::openai_plugin::detect_plugin_host(cwd, env);
        append_openai_plugin_directive(parts, ctx, cwd, env, provider, &host);
        return;
    }
    if current_hook_wiring(ctx, cwd, env, provider) || is_native(ctx.platform.as_deref()) {
        return;
    }
    let manifests = match provider.id.as_str() {
        "claude-code" | "codex" | "agents" | "cursor" | "github" => hook_manifests_for(&provider.id),
        _ => &[],
    };
    let wiring = if manifests.is_empty() {
        String::new()
    } else {
        format!(" Check or repair {} wiring with `impeccable hooks status` or `impeccable hooks on`.", manifests.join(" or "))
    };
    parts.push(format!(
        "MANUAL_DETECTOR_REQUIRED: No automatic Impeccable design hook is active this session.{wiring} Once changed web UI edits finish (never during concept selection), run {} once (without git, pass changed files instead of `--changed`).",
        changed_detect_command(ctx, cwd, provider),
    ));
}

fn append_openai_plugin_directive(
    parts: &mut Parts,
    ctx: &Ctx,
    cwd: &str,
    env: &Env,
    provider: &Provider,
    host: &crate::openai_plugin::PluginHost,
) {
    match host {
        crate::openai_plugin::PluginHost::Web => {
            parts.push(
                "OPENAI_PLUGIN_WEB: Running without a local Codex desktop hook setup. Do not mention hooks. All design workflows, references, and code edits work normally; if the user explicitly asks for a feature that needs a local computer (live browser preview, screenshots, Loop, or automatic hooks) and it is unavailable here, explain in one plain line that it requires a local computer.".to_string(),
            );
            if !current_hook_wiring(ctx, cwd, env, provider) && !is_native(ctx.platform.as_deref()) {
                parts.push(format!(
                    "MANUAL_DETECTOR_REQUIRED: Once changed web UI edits finish (never during concept selection), run {} once (without git, pass changed files instead of `--changed`).",
                    changed_detect_command(ctx, cwd, provider),
                ));
            }
        }
        crate::openai_plugin::PluginHost::LocalCodex { codex_home } => {
            let user_manifest = jsp::join(&[codex_home, "hooks.json"]);
            let roots = hook_manifest_search_roots(ctx, cwd, env);
            let active_enabled = roots
                .first()
                .map(|r| hook_enabled_at(r, env))
                .unwrap_or_else(|| hook_enabled_at(cwd, env));
            let project_wired = !roots.is_empty()
                && roots.iter().any(|root| {
                    crate::openai_plugin::codex_hooks_manifest_has_live_hook(&jsp::join(&[root, ".codex", "hooks.json"]))
                });
            if crate::openai_plugin::codex_hooks_manifest_has_live_hook(&user_manifest) || project_wired {
                if !active_enabled && !is_native(ctx.platform.as_deref()) {
                    parts.push(format!(
                        "MANUAL_DETECTOR_REQUIRED: Automatic Impeccable design hooks are disabled for this project. Once changed web UI edits finish (never during concept selection), run {} once (without git, pass changed files instead of `--changed`).",
                        changed_detect_command(ctx, cwd, provider),
                    ));
                }
                return;
            }
            if !crate::openai_plugin::offer_declined(env) {
                let pkg = read_local_skill_version(provider)
                    .map(|v| format!("impeccable@{v}"))
                    .unwrap_or_else(|| "impeccable".to_string());
                parts.push(format!(
                    "OPENAI_PLUGIN_LOCAL_HOOKS_OFFER: Local Codex detected without Impeccable design hooks. Offer once, in one plain line, to install automatic per-edit and end-of-turn UI design checks; install only after the user says yes.\n- Because Codex's default sandbox is read-only with network disabled, ask to run this single pinned command with escalation (which is also the user's approval): `npx -y {pkg} hooks install-codex` (checksummed as today; installs hooks only without duplicating the plugin skill, merges into existing Codex hooks, cleans up any stale/4.3.1 Impeccable entries, and leaves Codex's own `/hooks` trust prompt to the user).\n- After install, ask the user to approve Codex's `/hooks` prompt and verify one real hook firing on the next UI edit (or state plainly that hooks will not fire until Codex trusts/reloads `/hooks`).\n- Undo anytime in one command (removes everything installed and nothing else): `{}`.\n- If no, remember the choice by running: `{}`.",
                    provider.verb_cmd("hooks uninstall-codex"),
                    provider.verb_cmd("hooks decline-codex-offer"),
                ));
            }
            if !is_native(ctx.platform.as_deref()) {
                parts.push(format!(
                    "MANUAL_DETECTOR_REQUIRED: Once changed web UI edits finish (never during concept selection), run {} once (without git, pass changed files instead of `--changed`).",
                    changed_detect_command(ctx, cwd, provider),
                ));
            }
        }
    }
}

/// `--changed` scans only cwd's subtree, so when context resolved a project
/// other than cwd (an explicit `--target`, or a session started below or
/// beside the project) the directive names the directory to run it from.
/// The command then runs from that directory, so a launcher invoked by a
/// relative path is spelled absolute against cwd.
fn changed_detect_command(ctx: &Ctx, cwd: &str, provider: &Provider) -> String {
    let same = |a: &str, b: &str| {
        let canon = |p: &str| std::fs::canonicalize(p).map(|c| c.to_string_lossy().into_owned()).unwrap_or_else(|_| p.trim_end_matches(['/', '\\']).to_string());
        canon(a) == canon(b)
    };
    if ctx.project_root.is_empty() || same(&ctx.project_root, cwd) {
        return format!("`{} --json --changed`", provider.verb_cmd("detect"));
    }
    let raw = provider.self_raw.as_str();
    let has_dir = raw.contains('/') || (cfg!(windows) && raw.contains('\\'));
    let self_cmd = if has_dir && !jsp::is_absolute(raw) {
        let resolved = jsp::resolve(cwd, &[raw]);
        if !impeccable_common::launcher::is_cmd_launcher(&resolved) && resolved.chars().any(char::is_whitespace) {
            // The cwd made this path absolute, so a space in it is new.
            impeccable_common::launcher::printed_self(&resolved, true)
        } else {
            impeccable_common::launcher::spell_self(&resolved)
        }
    } else {
        provider.self_cmd.clone()
    };
    format!("`{self_cmd} detect --json --changed` from `{}`", ctx.project_root)
}

fn is_executable_file(path: &std::path::Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn path_search_dirs(path_os: &std::ffi::OsStr) -> Vec<std::path::PathBuf> {
    if path_os.is_empty() {
        return Vec::new();
    }
    #[cfg(unix)]
    {
        std::env::split_paths(path_os)
            .map(|d| if d.as_os_str().is_empty() { std::path::PathBuf::from(".") } else { d })
            .collect()
    }
    #[cfg(not(unix))]
    {
        std::env::split_paths(path_os)
            .filter(|d| !d.as_os_str().is_empty())
            .collect()
    }
}

/// Checks `PATH` in-process for available image converters without spawning
/// `which` or `where` subprocesses.
pub fn probe_image_tools(env: &Env) -> Vec<&'static str> {
    let path_os: std::ffi::OsString = match env.get("PATH") {
        Some(p) => std::ffi::OsString::from(p),
        None => std::env::var_os("PATH").unwrap_or_default(),
    };
    let dirs = path_search_dirs(&path_os);
    #[cfg(windows)]
    let exts: Vec<String> = env
        .get("PATHEXT")
        .cloned()
        .or_else(|| std::env::var("PATHEXT").ok())
        .unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".to_string())
        .split(';')
        .filter(|e| !e.is_empty())
        .map(|e| e.to_ascii_lowercase())
        .collect();
    ["cwebp", "sips", "magick", "ffmpeg"]
        .into_iter()
        .filter(|tool| {
            dirs.iter().any(|dir| {
                if is_executable_file(&dir.join(tool)) {
                    return true;
                }
                #[cfg(windows)]
                {
                    if exts.iter().any(|ext| is_executable_file(&dir.join(format!("{tool}{ext}")))) {
                        return true;
                    }
                }
                false
            })
        })
        .collect()
}

pub fn format_image_tools_directive(env: &Env) -> String {
    let found = probe_image_tools(env);
    if found.is_empty() {
        "IMAGE_TOOLS: no image converter found (cwebp, sips, magick, ffmpeg). Ship PNG output unconverted rather than probing per image.".to_string()
    } else {
        format!("IMAGE_TOOLS: available image converters on this machine: {}. Use the first suitable one; never probe again this session.", found.join(", "))
    }
}

fn project_roots_diagnostic(ctx: &Ctx, options: &TargetOptions, env: &Env) -> (Option<Vec<String>>, Vec<TargetCandidate>) {
    if has_target_option(options) {
        return (None, vec![]);
    }
    if !ctx.is_monorepo || ctx.repo_root.is_empty() {
        return (None, vec![]);
    }
    if jsp::resolve(&ctx.project_root, &[]) != jsp::resolve(&ctx.repo_root, &[]) {
        return (None, vec![]);
    }
    let patterns = read_impeccable_project_roots(&ctx.repo_root);
    if patterns.is_empty() {
        return (None, vec![]);
    }
    let cands = discover_target_candidates(&ctx.repo_root, env);
    (Some(patterns), cands)
}

/// True when the project's config records the design hook as declined at the
/// install prompt (`hook.consent: "declined"`).
fn hook_consent_declined_at(root: &str) -> bool {
    let mut declined = false;
    for name in [".impeccable/config.json", ".impeccable/config.local.json"] {
        if let Some(raw) = read_json(&jsp::join(&[root, name])) {
            if let Some(consent) = raw.get("hook").and_then(|h| h.get("consent")).and_then(|c| c.as_str()) {
                if consent == "accepted" || consent == "declined" {
                    declined = consent == "declined";
                }
            }
        }
    }
    declined
}

/// The `hook-not-installed` finding: this harness has a hook surface, the
/// project is web, nothing has turned the hook off or declined it, and no
/// manifest in reach (the project walk or the user-level file) carries an
/// Impeccable hook of any era. A manifest of any era counts as installed so a
/// stale one stays with `hook-script-missing` and Cursor's retired gate with
/// `cursor-hook-pre-edit-gate`, each with its own fix. Shared by the boot
/// directive and doctor so both report the same state.
pub fn check_hook_not_installed(ctx: &Ctx, cwd: &str, env: &Env, provider: &Provider) -> Vec<Finding> {
    let manifests = hook_manifests_for(&provider.id);
    if manifests.is_empty() || is_native(ctx.declared_platform.as_deref()) {
        return vec![];
    }
    let active_root = jsp::resolve(if ctx.project_root.is_empty() { cwd } else { &ctx.project_root }, &[]);
    if !hook_enabled_at(&active_root, env) || hook_consent_declined_at(&active_root) {
        return vec![];
    }
    let roots = hook_manifest_search_roots(ctx, cwd, env);
    let mut paths: Vec<String> = roots.iter().flat_map(|root| manifests.iter().map(move |rel| jsp::join(&[root, rel]))).collect();
    paths.extend(user_hook_manifest(&provider.id, cwd, env));
    let installed = paths.iter().any(|p| {
        // Gemini's settings file may carry comments, and `hooks on` reads it the same way.
        safe_read(p)
            .and_then(|text| crate::hook_markers::parse_manifest_jsonc(&text))
            .and_then(|(raw, _)| crate::hook_markers::active_manifest_hook_subtree(&raw))
            .map(|hooks| crate::staleness::js_truthy(&hooks) && crate::hook_markers::value_has_impeccable_hook_marker(&hooks))
            .unwrap_or(false)
    });
    let plugin_active = provider.id == "claude-code"
        && claude_plugin_hook_active(&roots, cwd, env, provider.skill_dir.as_deref(), false);
    if installed || plugin_active || hook_ran_recently(&roots, env) {
        return vec![];
    }
    // `hooks on` writes a manifest only beside a skill folder in the directory
    // it runs in, so a skill folder further up the selected project's roots
    // names that directory. With none, it wires a user-level Claude launcher
    // from any directory; any other user-level skill gets its hook back from
    // `update`.
    let abs_cwd = jsp::resolve(cwd, &[]);
    let skill_root = hooks_on_skill_folder(&provider.id)
        .and_then(|rel| roots.iter().find(|root| exists(&jsp::join(&[root, rel]))));
    let user_launcher = provider.id == "claude-code"
        && exists(&jsp::join(&[&claude_config_dir(cwd, env), "skills", "impeccable", "scripts", "impeccable"]));
    let install = match skill_root {
        Some(root) if *root == abs_cwd => "`impeccable hooks on` to install it".to_string(),
        Some(root) => format!("`impeccable hooks on` from `{}`, where the skill is installed, to install it", jsp::relative(&abs_cwd, &abs_cwd, root)),
        None if user_launcher => "`impeccable hooks on` to install it".to_string(),
        None => "`impeccable update` to reinstall it".to_string(),
    };
    vec![finding(
        "hook-not-installed",
        "hook manifest",
        Some(manifests[0].to_string()),
        "route",
        "No Impeccable design hook is installed for this project, so UI edits are not reviewed as they land.".to_string(),
        format!("Run {install}, or `impeccable hooks off` to keep it off and stop this finding."),
    )]
}

fn append_staleness_directive(parts: &mut Parts, ctx: &Ctx, options: &TargetOptions, cwd: &str, env: &Env, provider: &Provider) {
    let project_root = if ctx.project_root.is_empty() { cwd.to_string() } else { ctx.project_root.clone() };
    if staleness_check_disabled(env, &[Some(&project_root), Some(&ctx.repo_root)]) {
        return;
    }
    let abs_cwd = jsp::resolve(cwd, &[]);
    let (patterns, cands) = project_roots_diagnostic(ctx, options, env);
    let extras = BootExtras {
        abs_design_path: ctx.design_path.as_deref().map(|p| jsp::resolve(&abs_cwd, &[p])),
        sidecar_candidates: design_sidecar_candidates_for(&project_root, Some(&ctx.context_dir)),
        project_root_patterns: patterns,
        target_candidates: cands,
    };
    let mut findings = collect_boot_findings(ctx, cwd, &extras);
    findings.extend(check_hook_not_installed(ctx, cwd, env, provider));
    let fresh = filter_fresh_findings(env, findings, &project_root, now_ms());
    if let Some(d) = build_staleness_directive(&fresh, &provider.command) {
        parts.push(d);
    }
}

fn append_resolved_context(parts: &mut Parts, ctx: &Ctx, cwd: &str, options: &TargetOptions, target_exists: Option<bool>) {
    let target_path = if has_target_option(options) { options.target_path.clone() } else { None };
    let mut m = Map::new();
    if let Some(tp) = &target_path {
        m.insert("targetPath".into(), Value::String(tp.clone()));
        m.insert("targetExists".into(), target_exists.map(Value::Bool).unwrap_or(Value::Null));
    }
    m.insert("projectRoot".into(), Value::String(ctx.project_root.clone()));
    if !ctx.repo_root.is_empty() && ctx.repo_root != ctx.project_root {
        m.insert("repoRoot".into(), Value::String(ctx.repo_root.clone()));
    }
    if let Some(p) = &ctx.product_path {
        m.insert("productPath".into(), Value::String(p.clone()));
    }
    if let Some(d) = &ctx.design_path {
        m.insert("designPath".into(), Value::String(d.clone()));
    } else if ctx.design_from_account {
        m.insert("designSource".into(), Value::String("account".into()));
    }
    if let Some(sb) = &ctx.surface_brief_path {
        m.insert("surfaceBriefPath".into(), Value::String(sb.clone()));
    }
    if !matches!(ctx.surface_brief_reason, "none" | "") {
        m.insert("surfaceBriefReason".into(), Value::String(ctx.surface_brief_reason.to_string()));
    }
    m.insert("hasVisualImplementation".into(), Value::Bool(ctx.has_visual_implementation));
    if let Some(plat) = &ctx.platform {
        m.insert("platform".into(), Value::String(plat.clone()));
    }
    if let Some((value, source)) = recorded_build_path(ctx, cwd) {
        m.insert("buildPath".into(), Value::String(format!("{value} ({source})")));
    }
    // One line: the candidates are listed once, under SURFACE_CONTEXT_AVAILABLE.
    parts.push(format!("RESOLVED_CONTEXT: {}", Value::Object(m)));
}

fn candidates_omitted(ctx: &Ctx, provider: &Provider) -> String {
    format!(
        "{} candidates omitted for size; run `{} list {}` to see every persisted brief",
        ctx.surface_brief_candidates.len(),
        provider.verb_cmd("surface-brief"),
        impeccable_common::launcher::path_arg(&ctx.project_root)
    )
}

/// One literal shell argument as a rerun line prints it, using the same safe
/// literal quoting as the launcher.
pub(crate) fn shell_word(a: &str) -> String {
    impeccable_common::launcher::literal_arg(a, cfg!(windows))
        .unwrap_or_else(|| "<value>".into())
}
fn append_surface_brief_context(parts: &mut Parts, ctx: &Ctx, provider: &Provider) {
    if ctx.has_surface_brief {
        if let Some(text) = &ctx.surface_brief {
            if !text.is_empty() {
                let path = ctx.surface_brief_path.as_deref().unwrap_or("null");
                parts.doc(format!("# SURFACE BRIEF ({})", path), path, text);
                return;
            }
        }
    }
    if ctx.surface_brief_candidates.is_empty() {
        return;
    }
    let head = format!(
        "SURFACE_CONTEXT_AVAILABLE: Persisted surface briefs exist, but none was selected unambiguously for this invocation. Resolve the requested surface to its concrete primary or related source path, then run `{} read <path>` once before changing that surface.",
        provider.verb_cmd("surface-brief")
    );
    let omitted = format!("{} Candidates: {}.", head, candidates_omitted(ctx, provider));
    match candidate_list(&ctx.surface_brief_candidates) {
        Some(list) => parts.sized(format!("{} Candidates:\n{}", head, list), omitted),
        None => parts.push(omitted),
    }
}

/// Surface briefs listed by name before the boot points at `surface-brief list` instead.
const MAX_LISTED_BRIEFS: usize = 12;

/// Only what `read <path>` takes: each brief's primary target, then its related ones. A brief
/// with no target can't be read that way, so it is named as a file to read. None past
/// MAX_LISTED_BRIEFS: a long list costs every call more than one `list` run costs the call
/// that needs it.
fn candidate_list(candidates: &[crate::context::BriefSummary]) -> Option<String> {
    if candidates.len() > MAX_LISTED_BRIEFS { return None; }
    Some(candidates.iter().map(|c| match (&c.primary_target, c.related_targets.as_slice()) {
        (None, _) => format!("- {} (no target; read this file directly)", c.path),
        (Some(primary), []) => format!("- {primary}"),
        (Some(primary), related) => format!("- {primary} (also {})", related.join(", ")),
    }).collect::<Vec<_>>().join("\n"))
}

#[cfg(test)]
mod candidate_list_tests {
    use crate::context::BriefSummary;

    fn brief(primary: Option<&str>, related: &[&str]) -> BriefSummary {
        BriefSummary { slug: None, path: ".impeccable/surfaces/x.md".into(), primary_target: primary.map(String::from),
            related_targets: related.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn lists_read_targets_up_to_twelve_and_names_untargeted_briefs_as_files() {
        // Catches: a brief file offered to `surface-brief read`, or every brief listed on every call.
        let list = super::candidate_list(&[brief(Some("src/a.tsx"), &[]), brief(Some("route:/b"), &["src/b.tsx", "src/c.tsx"]), brief(None, &[])]);
        assert_eq!(list.as_deref(), Some("- src/a.tsx\n- route:/b (also src/b.tsx, src/c.tsx)\n- .impeccable/surfaces/x.md (no target; read this file directly)"));
        assert_eq!(super::candidate_list(&vec![brief(Some("a"), &[]); 12]).map(|l| l.lines().count()), Some(12));
        assert_eq!(super::candidate_list(&vec![brief(Some("a"), &[]); 13]), None);
    }
}

fn should_warn_missing_target(ctx: &Ctx, target_provided: bool, target_exists: Option<bool>) -> bool {
    if ctx.is_monorepo && target_provided && target_exists == Some(false) {
        return true;
    }
    ctx.is_monorepo
        && (!target_provided || target_exists == Some(false))
        && !ctx.project_root.is_empty()
        && !ctx.repo_root.is_empty()
        && jsp::resolve(&ctx.project_root, &[]) == jsp::resolve(&ctx.repo_root, &[])
}

fn build_missing_target_directive(provider: &Provider) -> String {
    format!(
        "MONOREPO_TARGET_REQUIRED: This is a monorepo and impeccable context ran without --target. If the user named a file, route, or child app, do not answer from this output. Rerun `{} --target <path>` and answer from that run's RESOLVED_CONTEXT fields.",
        provider.verb_cmd("context")
    )
}

fn build_target_selection_directive(sel: &TargetSelection) -> String {
    let mut m = Map::new();
    m.insert("targetPath".into(), Value::Null);
    m.insert("projectRoot".into(), Value::String(sel.project_root.clone()));
    m.insert("repoRoot".into(), Value::String(sel.repo_root.clone()));
    m.insert("targetCandidates".into(), serde_json::to_value(&sel.target_candidates).unwrap());
    if sel.skipped_non_ui > 0 {
        m.insert("skippedNonUiWorkspaces".into(), Value::from(sel.skipped_non_ui));
    }
    let skipped = if sel.skipped_non_ui > 0 {
        format!(
            " {} workspace{} without a UI signal (no UI framework dependency, HTML entry, native app marker, or UI source file) {} not listed; reach one with `--target <path>` only when the user names it.",
            sel.skipped_non_ui,
            if sel.skipped_non_ui == 1 { "" } else { "s" },
            if sel.skipped_non_ui == 1 { "is" } else { "are" }
        )
    } else {
        String::new()
    };
    format!(
        "TARGET_SELECTION_REQUIRED:\n{}\n\nShow each app with its productStatus/productPath and designStatus/designPath so the user can see child overrides, inherited root files, fallback files, or missing files before choosing. Ask the user which app Impeccable should use, then rerun Impeccable helper commands from that child app cwd using this same scripts directory. Use `--target <path>` only as a fallback when changing cwd is not possible, or when the user explicitly named a file/path.{}",
        json_pretty(&Value::Object(m)),
        skipped
    )
}

// ─── Update check ──────────────────────────────────────────────────────────

static FRONTMATTER_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?s)^---[ \t]*\r?\n(.*?)\r?\n---(?:[ \t]*\r?\n|[ \t]*$)").unwrap()
});
static METADATA_KEY_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^metadata:\s*(?:#.*)?$").unwrap());
static VERSION_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^version:\s*(.+?)\s*$").unwrap());

/// JS: context.mjs#parseSkillFrontmatterVersion
///
/// Codex's validator rejects unknown top-level keys, so the Codex and
/// `.agents` skills carry `version` under the spec-defined `metadata:` map
/// (#703). A metadata version wins; a legacy top-level one still reads.
pub(crate) fn parse_skill_frontmatter_version(content: &str) -> Option<String> {
    let caps = FRONTMATTER_RE.captures(content)?;
    let body = caps.get(1)?.as_str();

    let mut metadata_version: Option<String> = None;
    let mut top_level_version: Option<String> = None;
    let mut in_metadata = false;
    let mut metadata_indent: Option<usize> = None;

    for line in body.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed_start = line.trim_start();
        if trimmed_start.is_empty() || trimmed_start.starts_with('#') {
            continue;
        }
        let indent_text: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        // JS `indentText.replace(/\t/g, '  ').length`.
        let indent = indent_text.replace('\t', "  ").chars().count();

        if indent == 0 {
            in_metadata = METADATA_KEY_RE.is_match(line);
            metadata_indent = None;
            if let Some(m) = VERSION_RE.captures(line) {
                top_level_version = Some(m[1].to_string());
            }
            continue;
        }
        if !in_metadata {
            continue;
        }
        if metadata_indent.is_none() {
            metadata_indent = Some(indent);
        }
        if metadata_indent != Some(indent) {
            continue;
        }
        if let Some(m) = VERSION_RE.captures(line.trim()) {
            metadata_version = Some(m[1].to_string());
        }
    }

    let value = metadata_version.or(top_level_version)?;
    let v = js_trim(&value);
    if v.is_empty() {
        return None;
    }
    Some(strip_matched_quotes(v))
}

/// JS `.replace(/^(["'])(.*)\1$/, '$2')`: only a matched pair is stripped.
fn strip_matched_quotes(v: &str) -> String {
    let chars: Vec<char> = v.chars().collect();
    if chars.len() >= 2 {
        let first = chars[0];
        if (first == '"' || first == '\'') && chars[chars.len() - 1] == first {
            return chars[1..chars.len() - 1].iter().collect();
        }
    }
    v.to_string()
}

pub(crate) fn read_local_skill_version(provider: &Provider) -> Option<String> {
    let p = provider.skill_md_path()?;
    let content = safe_read(&p)?;
    parse_skill_frontmatter_version(&content)
}

/// The installed skill's SKILL.md frontmatter version, resolving the skill
/// dir the way every verb does (`IMPECCABLE_SKILL_DIR`, else the binary's path).
pub fn installed_skill_version(env: &Env, cwd: &str) -> Option<String> {
    read_local_skill_version(&crate::provider::detect(env, cwd))
}

fn update_cache_path(env: &Env) -> String {
    match env.get("IMPECCABLE_UPDATE_CACHE").filter(|v| !v.is_empty()) {
        Some(p) => p.clone(),
        None => jsp::join(&[&homedir(env), ".impeccable", "update-check.json"]),
    }
}

fn compare_semver(a: &str, b: &str) -> i64 {
    let parse = |s: &str| -> Vec<i64> { s.split('.').map(|n| js_parse_int(n).unwrap_or(0)).collect() };
    let pa = parse(a);
    let pb = parse(b);
    for i in 0..pa.len().max(pb.len()) {
        let d = pa.get(i).copied().unwrap_or(0) - pb.get(i).copied().unwrap_or(0);
        if d != 0 {
            return d;
        }
    }
    0
}

/// `parseInt(n, 10) || 0` semantics: leading digits (after optional sign/ws), NaN -> 0.
pub fn js_parse_int(s: &str) -> Option<i64> {
    let t = js_trim(s);
    let (neg, rest) = if let Some(r) = t.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = t.strip_prefix('+') {
        (false, r)
    } else {
        (false, t)
    };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    let v: i64 = digits.parse().unwrap_or(i64::MAX);
    Some(if neg { -v } else { v })
}

/// What `/api/version` says for `channel`: the version (`channel::version_field`),
/// whether it came from a real `beta` field rather than the fallback to `skills`,
/// and `quiet`, the stable version promoted without a notice (REN-2843), if any.
struct LatestSkill {
    version: String,
    via_beta: bool,
    quiet: Option<String>,
    /// `minVersions`: the oldest version each gated feature still runs on.
    min_versions: Option<Map<String, Value>>,
}

fn fetch_latest_skill_version(env: &Env, channel: crate::channel::Channel) -> Option<LatestSkill> {
    let host = env
        .get("IMPECCABLE_UPDATE_HOST")
        .filter(|v| !v.is_empty())
        .cloned()
        .unwrap_or_else(|| "https://impeccable.style".to_string());
    let host = host.strip_suffix('/').unwrap_or(&host).to_string();
    let url = format!("{}/api/version", host);
    let agent = crate::http::agent_builder(&url)
        .timeout(std::time::Duration::from_millis(FETCH_TIMEOUT_MS))
        .build();
    let res = agent.get(&url).call().ok()?;
    if res.status() < 200 || res.status() >= 300 {
        return None;
    }
    let text = res.into_string().ok()?;
    let data: Value = serde_json::from_str(&text).ok()?;
    let version = crate::channel::version_field(&data, channel)?;
    let via_beta = channel == crate::channel::Channel::Beta && data.get("beta").and_then(|v| v.as_str()) == Some(version.as_str());
    let quiet = data.get("quiet").and_then(|v| v.as_str()).filter(|v| !v.is_empty()).map(str::to_string);
    let min_versions = data.get("minVersions").and_then(|v| v.as_object()).cloned();
    Some(LatestSkill { version, via_beta, quiet, min_versions })
}

/// The beta channel's own update cache, beside the stable one: `update-check.json`
/// becomes `update-check-beta.json`. Engines that predate channels share the stable
/// file, so no key a beta install writes (check time, version, notified marks) can
/// reach them, and none of theirs can stall or erase the beta install's.
fn beta_cache_path(stable: &str) -> String {
    match stable.strip_suffix(".json") {
        Some(stem) => format!("{stem}-beta.json"),
        None => format!("{stable}-beta"),
    }
}

fn same_path(a: &str, b: &str) -> bool {
    a == b
        || std::path::Path::new(a) == std::path::Path::new(b)
        || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(ca), Ok(cb)) if ca == cb)
}

fn user_override_skill_dirs(cwd: &str, env: &Env, home: &str) -> Vec<String> {
    let opencode_cfg = if let Some(v) = env.get("OPENCODE_CONFIG_DIR").filter(|v| !v.is_empty()) {
        v.clone()
    } else if let Some(v) = env.get("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        jsp::join(&[v, "opencode"])
    } else {
        jsp::join(&[home, ".config", "opencode"])
    };
    let devin_cfg = if cfg!(windows) {
        if let Some(v) = env.get("APPDATA").filter(|v| !v.is_empty()) {
            jsp::join(&[v, "devin"])
        } else if let Some(v) = env.get("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            jsp::join(&[v, "devin"])
        } else {
            jsp::join(&[home, ".config", "devin"])
        }
    } else if let Some(v) = env.get("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        jsp::join(&[v, "devin"])
    } else {
        jsp::join(&[home, ".config", "devin"])
    };
    let dsh_home = env
        .get("DSH_HOME")
        .filter(|v| !v.is_empty())
        .map(|v| jsp::resolve(cwd, &[v]))
        .filter(|resolved| {
            let resolved_home = jsp::resolve(cwd, &[home]);
            let rel = jsp::relative(cwd, &resolved_home, resolved);
            !jsp::is_absolute(&rel) && rel != ".." && !rel.starts_with(&format!("..{}", jsp::SEP))
        })
        .unwrap_or_else(|| jsp::join(&[home, ".dsh"]));
    let hermes_home = crate::hermes::hermes_global_home(env, cwd, home);

    vec![
        jsp::join(&[home, ".gemini", "config", "skills", "impeccable"]),
        jsp::join(&[&opencode_cfg, "skills", "impeccable"]),
        jsp::join(&[&devin_cfg, "skills", "impeccable"]),
        jsp::join(&[&dsh_home, "skills", "impeccable"]),
        jsp::join(&[&hermes_home, "skills", "impeccable"]),
        jsp::join(&[home, ".pi", "agent", "skills", "impeccable"]),
        jsp::join(&[home, ".omp", "agent", "skills", "impeccable"]),
        jsp::join(&[home, "workspace", "custom-skills", "impeccable"]),
    ]
}

/// Detect whether the running skill comes from a user-level (`--user`) or
/// project-level (`--project`) installation so `UPDATE_AVAILABLE` can print an
/// explicit, non-interactive command for that scope. Returns `None` for source
/// checkouts or layouts whose root is neither home nor an ancestor of `cwd`.
fn skill_install_scope(cwd: &str, env: &Env, provider: &Provider) -> Option<&'static str> {
    let skill_dir = provider.skill_dir.as_deref()?;
    let home = homedir(env);
    if user_override_skill_dirs(cwd, env, &home)
        .iter()
        .any(|candidate| same_path(skill_dir, candidate))
    {
        return Some("--user");
    }
    let install_root = crate::provider::install_root_from_skill_dir(skill_dir)?;
    if crate::util::is_home_dir(&install_root, &home) {
        return Some("--user");
    }
    let cwd_under_root = std::path::Path::new(cwd).starts_with(std::path::Path::new(&install_root))
        || matches!(
            (std::fs::canonicalize(cwd), std::fs::canonicalize(&install_root)),
            (Ok(c), Ok(r)) if c.starts_with(&r)
        );
    if cwd_under_root {
        return Some("--project");
    }
    None
}

/// `cmd` is `npx impeccable update [--user|--project] --yes`, or
/// `npx impeccable@beta update [--user|--project] --yes` when the version came
/// from the beta pointer: npm's `latest` shim may carry an engine that predates
/// channels, which would ignore the saved channel and fetch the stable bundle.
/// The release that moves the beta pointer publishes the npm `beta` tag, so
/// `@beta` is named only once a beta pointer exists.
fn build_update_directive(local: &str, latest: &str, cmd: &str) -> String {
    format!(
        "UPDATE_AVAILABLE: A newer Impeccable skill is available (installed v{}, latest v{}). Mention it once, in this form: \"A newer Impeccable (v{}) is available. Update now? It runs `{cmd}`, which updates installed skills, bundled agent files, the engine, and hook manifests for detected harnesses (add `--no-hooks` to skip installing new hooks; existing legacy hook entries may still be repaired).\" Do not run `{cmd}` in this turn, whatever the user answers: it rewrites the skill files this session is reading, and the update only takes effect in the next session, so there is nothing to gain now. Run it in a later turn with stdin closed (for example `{cmd} < /dev/null`), only after the user has asked for it in their own words. Continue the current task now without waiting, and do not raise this again.",
        local, latest, latest
    )
}

/// What the boot says about a newer release: a soft note at the end, or, when the
/// install is below World Builder's minimum version, a stop at the top that keeps
/// an old World Builder from picking the look for new work.
pub enum UpdateDirective {
    Available(String),
    Required(String),
}

/// A feature gated by a minimum version. The server names each feature's
/// oldest supported version in `/api/version`'s `minVersions` (for example
/// `{"world-builder": "4.11.0"}`); below it, the feature refuses to run and the
/// agent asks to update. A feature with no entry is never gated. See
/// "Feature minimum versions" in CLAUDE.md.
pub const WORLD_BUILDER: &str = "world-builder";

/// The minimum the server set for `feature`, from the update cache.
fn feature_min<'a>(cache: &'a Map<String, Value>, feature: &str) -> Option<&'a str> {
    cache.get("minVersions")?.get(feature)?.as_str().filter(|v| !v.is_empty())
}

/// The update question and what to do after it, shared by the boot stop and
/// `concept-seed`'s refusal.
fn update_stop_steps(local: &str, latest: &str, cmd: &str) -> String {
    format!(
        "\"Your Impeccable is out of date: you have {local}, and the newest is {latest}. World Builder picks the look for new pages, and you'll get the most out of it on the newest version. Should I update it now? When it's done, start a new chat and ask me again.\"\n  \
If they agree, run `{cmd}` with stdin closed (`< /dev/null` in sh, `< NUL` in Windows cmd, a leading `$null |` in PowerShell). If its output says `Linked skills found`, this install is linked to a source checkout and was not updated: say \"Your Impeccable is linked to a source checkout, so I can't update it from here. Update that checkout (for example `git submodule update --remote`), then start a new chat and ask again.\" and stop. Otherwise, if it succeeds, say \"Impeccable is now on {latest}. Start a new chat and ask again so the new version loads.\" and stop. If it fails, say \"I couldn't update Impeccable from here. Run `{cmd}` in your terminal, then start a new chat and ask again.\" and stop.\n  \
If they decline, say World Builder stays off until they update, and offer to work on their existing pages instead."
    )
}

fn build_update_required_directive(local: &str, latest: &str, cmd: &str) -> String {
    format!(
        "UPDATE_REQUIRED_FOR_WORLD_BUILDER: Impeccable here is v{local} and the newest is v{latest}, too old for World Builder. Decide this first, before any other step: will this request create or redesign a page, screen, site, surface or visual world (new design work, which uses World Builder)?\n\
- If yes: stop. Do not ask any other question, read reference files, run concept-seed, or write files. Your whole reply is this message, as written, with nothing before or after it and no mention of these instructions; then end your turn:\n  {}\n\
- If no (audit, critique, polish, or a fix to existing code): carry on with the task, and end your reply with: \"Your Impeccable is out of date ({local}; the newest is {latest}). Run `{cmd}` when you have a minute, then start a new chat.\"",
        update_stop_steps(local, latest, cmd)
    )
}

/// `concept-seed`'s refusal below World Builder's minimum: the round is new
/// design work by definition, so there is no decision step.
fn build_world_builder_refusal(local: &str, latest: &str, cmd: &str) -> String {
    format!(
        "UPDATE_REQUIRED_FOR_WORLD_BUILDER: World Builder does not run on Impeccable v{local}; the newest is v{latest}. No roll was made. Do not continue this round, ask any other question, read reference files, or write files. Your whole reply is this message, as written, with nothing before or after it and no mention of these instructions; then end your turn:\n  {}\n",
        update_stop_steps(local, latest, cmd)
    )
}

fn update_check_disabled_by_config(cwd: &str) -> bool {
    let mut value: Option<bool> = None;
    for name in ["config.json", "config.local.json"] {
        if let Some(raw) = read_json(&jsp::join(&[cwd, ".impeccable", name])) {
            if let Some(b) = raw.as_object().and_then(|o| o.get("updateCheck")).and_then(|v| v.as_bool()) {
                value = Some(b);
            }
        }
    }
    value == Some(false)
}

/// JS: computeUpdateDirective()
pub fn compute_update_directive(cwd: &str, env: &Env, provider: &Provider) -> Option<UpdateDirective> {
    // A telemetry opt-out keeps the update check: opting out costs nothing.
    if env.get("IMPECCABLE_NO_UPDATE_CHECK").map(|v| !v.is_empty()).unwrap_or(false) || crate::telemetry::offline(env) {
        return None;
    }
    if update_check_disabled_by_config(cwd) {
        return None;
    }
    let local = read_local_skill_version(provider)?;
    if local.is_empty() {
        return None;
    }
    let now = now_ms();
    let channel = crate::channel::resolve(env);
    let beta = channel == crate::channel::Channel::Beta;
    let cache_path = if beta { beta_cache_path(&update_cache_path(env)) } else { update_cache_path(env) };
    let mut cache: Map<String, Value> = read_json(&cache_path).and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let last_check = cache.get("lastCheck").and_then(|v| v.as_f64()).unwrap_or(0.0);
    if last_check == 0.0 || now - last_check > CHECK_INTERVAL_MS {
        let latest = fetch_latest_skill_version(env, channel);
        cache.insert("lastCheck".into(), Value::from(now as i64));
        if let Some(LatestSkill { version: l, via_beta, quiet, min_versions }) = latest {
            if !l.is_empty() {
                cache.insert("latestVersion".into(), Value::String(l));
                if beta {
                    cache.insert("viaBeta".into(), Value::Bool(via_beta));
                }
                // Each answer replaces the last: a notifying promote has no `quiet`.
                match quiet {
                    Some(q) => cache.insert("quietVersion".into(), Value::String(q)),
                    None => cache.remove("quietVersion"),
                };
                // Each feature's minimum, set on the server; also replaced by every answer.
                match min_versions {
                    Some(m) => cache.insert("minVersions".into(), Value::Object(m)),
                    None => cache.remove("minVersions"),
                };
            }
        }
        write_update_cache(&cache_path, &cache);
    }
    let latest = cache.get("latestVersion").and_then(|v| v.as_str()).map(|s| s.to_string())?;
    if latest.is_empty() || compare_semver(&latest, &local) <= 0 {
        return None;
    }
    // Below World Builder's minimum: the stop repeats every session until the
    // update lands, so it sets no notified mark, skips the weekly quiet period,
    // and outranks a quiet promotion.
    let below_min = feature_min(&cache, WORLD_BUILDER).is_some_and(|min| compare_semver(&local, min) < 0);
    // A quiet promotion: no notice for exactly that version, and no notified mark,
    // so a later notifying promote of the same or a newer version still announces.
    if !below_min && cache.get("quietVersion").and_then(|v| v.as_str()) == Some(latest.as_str()) {
        return None;
    }
    let cmd = update_command(cwd, env, provider, &cache, beta);
    if below_min {
        return Some(UpdateDirective::Required(build_update_required_directive(&local, &latest, &cmd)));
    }
    let notified = cache.get("notifiedVersion").and_then(|v| v.as_str()).map(|s| s.to_string());
    let notified_at = cache.get("notifiedAt").and_then(|v| v.as_f64()).unwrap_or(0.0);
    if notified.as_deref() == Some(latest.as_str()) && notified_at != 0.0 && now - notified_at < RENOTIFY_INTERVAL_MS {
        return None;
    }
    cache.insert("notifiedVersion".into(), Value::String(latest.clone()));
    cache.insert("notifiedAt".into(), Value::from(now as i64));
    write_update_cache(&cache_path, &cache);
    Some(UpdateDirective::Available(build_update_directive(&local, &latest, &cmd)))
}

fn update_command(cwd: &str, env: &Env, provider: &Provider, cache: &Map<String, Value>, beta: bool) -> String {
    let via_beta = beta && cache.get("viaBeta").and_then(|v| v.as_bool()) == Some(true);
    let base = if via_beta { "npx impeccable@beta update" } else { "npx impeccable update" };
    match skill_install_scope(cwd, env, provider) {
        Some(scope) => format!("{base} {scope} --yes"),
        None => format!("{base} --yes"),
    }
}

/// `concept-seed`'s own gate, for an agent that skimmed past the boot's stop:
/// the refusal text when this install is below World Builder's minimum. It reads
/// the update cache the boot already refreshed and never makes a request, and it
/// honours every switch that turns the update check off.
pub fn world_builder_refusal(env: &Env, cwd: &str) -> Option<String> {
    if env.get("IMPECCABLE_NO_UPDATE_CHECK").is_some_and(|v| !v.is_empty()) || crate::telemetry::offline(env) || update_check_disabled_by_config(cwd) {
        return None;
    }
    let provider = crate::provider::detect(env, cwd);
    let local = read_local_skill_version(&provider).filter(|v| !v.is_empty())?;
    let beta = crate::channel::resolve(env) == crate::channel::Channel::Beta;
    let cache_path = if beta { beta_cache_path(&update_cache_path(env)) } else { update_cache_path(env) };
    let cache: Map<String, Value> = read_json(&cache_path).and_then(|v| v.as_object().cloned())?;
    let min = feature_min(&cache, WORLD_BUILDER)?;
    let latest = cache.get("latestVersion").and_then(|v| v.as_str())?;
    // Nothing newer to install: refusing would strand the person.
    if compare_semver(&local, min) >= 0 || compare_semver(latest, &local) <= 0 {
        return None;
    }
    Some(build_world_builder_refusal(&local, latest, &update_command(cwd, env, &provider, &cache, beta)))
}

fn write_update_cache(path: &str, cache: &Map<String, Value>) {
    let _ = std::fs::create_dir_all(jsp::dirname(path));
    let _ = std::fs::write(path, json_compact(&Value::Object(cache.clone())));
}

// ─── native refs ───────────────────────────────────────────────────────────

/// The session's platform when it isn't plain web: why a native project is
/// treated as web for a web target, or why an undeclared one is native, then
/// the native platform references.
fn append_platform(parts: &mut Parts, ctx: &Ctx, options: &TargetOptions, provider: &Provider) {
    let inferred = ctx.inferred_platform.as_ref();
    if ctx.platform.as_deref() == Some("web") && is_native(ctx.declared_platform.as_deref().or(inferred.map(|(p, _)| p.as_str()))) {
        let source = match &ctx.declared_platform {
            Some(p) => format!("PRODUCT.md's `## Platform` is `{}`", p),
            None => format!("the project is `{}`", inferred.map(|(p, _)| p.as_str()).unwrap_or("")),
        };
        parts.push(format!("PLATFORM_TARGET_WEB: {}, but the target `{}` is web code, so this session treats it as `web`: the native platform reference is not loaded and commands take their web path, the detector included.", source, options.target_path.as_deref().unwrap_or("")));
    } else if let Some((p, reasons)) = inferred {
        parts.push(format!("PLATFORM_INFERRED: No valid `## Platform` is set in PRODUCT.md, and the project carries {}, so this session treats it as `{}`: the native platform reference is loaded and commands take their native path. If that's wrong, write `## Platform` in PRODUCT.md.", reasons.join(" and "), p));
    }
    for (name, path, content) in load_native_platform_references(ctx.platform.as_deref(), &provider) {
        parts.doc(format!("# NATIVE PLATFORM REFERENCE: {} (reference/{}.md)", name.to_uppercase(), name), &path, &content);
    }
}

fn load_native_platform_references(platform: Option<&str>, provider: &Provider) -> Vec<(String, String, String)> {
    let names: Vec<&str> = match platform {
        Some("adaptive") => vec!["ios", "android"],
        Some("ios") => vec!["ios"],
        Some("android") => vec!["android"],
        _ => vec![],
    };
    names
        .into_iter()
        .filter_map(|n| {
            let p = provider.reference_path(n)?;
            let content = safe_read(&p)?;
            if content.is_empty() {
                None
            } else {
                Some((n.to_string(), p, content))
            }
        })
        .collect()
}

// ─── cli ───────────────────────────────────────────────────────────────────

pub fn run(args: &[String], io: &mut Io) -> i32 {
    run_with_hook_repair(args, io, &mut |_| Ok(None))
}

/// The CLI supplies hook maintenance to avoid a context -> hook dependency cycle.
pub fn run_with_hook_repair(
    args: &[String], io: &mut Io,
    repair: &mut dyn FnMut(&str) -> Result<Option<String>, String>,
) -> i32 {
    if args.iter().enumerate().any(|(i, a)| matches!(a.as_str(), "--help" | "-h")
        && (i == 0 || !matches!(args[i - 1].as_str(), "--target" | "-t" | "--command" | "--focus"))) {
        io.out("Usage: impeccable context [--target <path>] [--command <verb>] [--focus web|slides|motion]\nRead project context and cached taste for the surface; --command animate selects motion taste.\n");
        return 0;
    }
    if let Err(message) = crate::taste::explicit_focus(args) {
        io.err(&format!("{message}\n"));
        return 1;
    }
    if args.iter().enumerate().any(|(i, a)| a == "--command" && args.get(i + 1).is_none_or(|v| v.is_empty() || v.starts_with('-')) || a == "--command=") {
        io.err("--command requires a verb.\n");
        return 1;
    }
    let cwd = io.cwd.to_string_lossy().into_owned();
    let env = io.env.clone();
    let provider = crate::provider::detect(&env, &cwd);
    let options = match parse_target_options(args, true) {
        Ok(o) => o,
        Err(msg) => {
            io.err(&format!("{}\n", msg));
            return 1;
        }
    };
    let target_provided = has_target_option(&options);
    // #706: resolve `--target` once, so a bare workspace name does not walk
    // the candidates twice and loadContext sees the resolved path.
    let resolved_target_path = if target_provided {
        Some(resolve_target_path(
            &cwd,
            options.target_path.as_deref().unwrap(),
            &env,
        ))
    } else {
        None
    };
    let target_exists = resolved_target_path.as_deref().map(exists);
    if let Some(sel) = resolve_target_selection(&cwd, &options, &env) {
        io.out(&format!("{}\n", build_target_selection_directive(&sel)));
        return 0;
    }
    let load_options = match resolved_target_path.as_deref() {
        Some(p) => TargetOptions {
            target_path: Some(p.to_string()),
            ..Default::default()
        },
        None => options.clone(),
    };
    let ctx = load_context(&cwd, &load_options, &env);
    if !is_native(ctx.declared_platform.as_deref()) && hook_enabled_at(&ctx.project_root, &env) {
        let mut notices = Vec::new();
        for root in hook_manifest_search_roots(&ctx, &cwd, &env) {
            match repair(&root) {
                Ok(Some(message)) => notices.push(message),
                Err(error) => notices.push(format!("Impeccable hook wiring repair failed: {error}; run impeccable hooks on.")),
                _ => {}
            }
        }
        if !notices.is_empty() {
            io.out(&format!("{}\n", notices.join(" ")));
        }
    }
    // The stop goes first so the agent reads it before any other directive; the
    // soft note keeps its place at the end.
    let (update_required, update_directive) = match compute_update_directive(&cwd, &env, &provider) {
        Some(UpdateDirective::Required(t)) => (Some(t), None),
        Some(UpdateDirective::Available(t)) => (None, Some(t)),
        None => (None, None),
    };
    let cmd = &provider.command;
    let command = explicit_command(args);

    if !ctx.has_product {
        let has_seed = seeded_world(ctx.design.as_deref()).is_some();
        let intro = if ctx.has_visual_implementation && has_seed {
            // The seeded world below outranks the code, so the boot never calls
            // that code the incumbent authority.
            format!("NO_PRODUCT_MD: No PRODUCT.md yet; DESIGN.md names the seeded world below, which outranks existing styles in code. For `init`, `teach`, `shape`, or any new surface or redesign, complete reference/init.md to write PRODUCT.md with the user first (product truth only), then follow reference/new-work.md inside the seeded world. Narrow refinement commands may proceed against existing code without blocking and offer `{} init` afterward.", cmd)
        } else if ctx.has_visual_implementation {
            format!("NO_PRODUCT_MD: No PRODUCT.md yet, but an incumbent visual implementation exists. For `init`, `teach`, `shape`, or any new surface or redesign, complete reference/init.md to write PRODUCT.md with the user first (product truth only); then reference/new-work.md preserves and documents the incumbent system for extensions or replaces it for redesigns (using the old look only as evidence and anti-reference). Narrow refinement commands may use existing code and assets without blocking, preserve them, and offer `{} init` afterward.", cmd)
        } else if has_seed {
            format!("NO_PRODUCT_MD: No PRODUCT.md yet. For `init`, `teach`, `shape`, or any from-scratch build, complete reference/init.md with the user (or label explicit-brief assumptions if no answer mechanism exists) to write PRODUCT.md first (product truth only; never DESIGN.md), then follow reference/new-work.md inside the seeded world below. Scoped fixes against existing code may proceed and suggest `{} init`.", cmd)
        } else {
            format!("NO_PRODUCT_MD: No PRODUCT.md or visual authority found. For `init`, `teach`, `shape`, or any new build or redesign, complete reference/init.md with the user (or label explicit-brief assumptions if no answer mechanism exists) to write PRODUCT.md first (product truth only; never DESIGN.md), then use reference/new-work.md to establish the world and surface. Scoped fixes against existing code may proceed and suggest `{} init`.", cmd)
        };
        let mut parts = Parts(update_required.map(Part::Text).into_iter().chain([Part::Text(intro)]).collect());
        if ctx.has_design {
            append_design(&mut parts, &ctx, &provider, resolved_target_path.as_deref());
        }
        append_seeded_world_directive(&mut parts, &ctx);
        append_surface_brief_context(&mut parts, &ctx, &provider);
        append_resolved_context(&mut parts, &ctx, &cwd, &options, target_exists);
        append_detector_fallback(&mut parts, &ctx, &cwd, &env, &provider);
        append_image_gen_directive(&mut parts, command, &env, &provider);
        append_instruments_directive(&mut parts, &ctx, &cwd, &env);
        if should_warn_missing_target(&ctx, target_provided, target_exists) {
            parts.push(build_missing_target_directive(&provider));
        }
        append_platform(&mut parts, &ctx, &options, &provider);
        append_staleness_directive(&mut parts, &ctx, &options, &cwd, &env, &provider);
        if let Some(u) = update_directive {
            parts.push(u);
        }
        append_account(&mut parts, &env, crate::taste::focus(args, &ctx));
        // With no seeded world, a new or replacement look is still to be picked,
        // and the boot is the one reply that reaches a run that never rolls. A
        // TASTE_APPLY in this same reply has already told the agent to skip the pick.
        if !has_seed && !parts.0.iter().any(|p| p.text().starts_with(TASTE_APPLY)) {
            if let Some(Part::Text(intro)) = parts.0.iter_mut().find(|p| p.text().starts_with("NO_PRODUCT_MD:")) {
                intro.push_str(&format!("\n{LOOK_PICK}"));
            }
        }
        io.out(&parts.render());
        return 0;
    }
    let mut parts = Parts(update_required.map(Part::Text).into_iter().collect());
    append_product(&mut parts, &ctx);
    if ctx.has_design {
        append_design(&mut parts, &ctx, &provider, resolved_target_path.as_deref());
    }
    append_seeded_world_directive(&mut parts, &ctx);
    append_surface_brief_context(&mut parts, &ctx, &provider);
    append_resolved_context(&mut parts, &ctx, &cwd, &options, target_exists);
    append_detector_fallback(&mut parts, &ctx, &cwd, &env, &provider);
    append_image_gen_directive(&mut parts, command, &env, &provider);
    append_instruments_directive(&mut parts, &ctx, &cwd, &env);
    if should_warn_missing_target(&ctx, target_provided, target_exists) {
        parts.push(build_missing_target_directive(&provider));
    }
    if !ctx.has_design {
        parts.push(if ctx.has_visual_implementation {
            "INCUMBENT_WORLD_UNDOCUMENTED: PRODUCT.md exists and DESIGN.md is missing, but code holds incumbent visual decisions. In-world extensions inherit the incumbent world and skip reference/new-work.md. Load reference/new-work.md only for shape, a whole new surface (preserve and document the code-defined world), or a redesign (replace it with the user, treating the old look only as evidence and anti-reference). Narrow refinements may proceed directly.".to_string()
        } else {
            "WORLD_DISCOVERY_REQUIRED: PRODUCT.md exists, but no DESIGN.md or incumbent visual implementation was found. For a new build or redesign, load reference/new-work.md and establish the visual world with the user before developing the task concept. Scoped fixes to existing code do not need this flow.".to_string()
        });
    }
    append_platform(&mut parts, &ctx, &options, &provider);
    append_staleness_directive(&mut parts, &ctx, &options, &cwd, &env, &provider);
    if ctx.declared_platform.is_none() {
        if let Some(raw) = extract_section_value(ctx.product.as_deref(), "Platform") {
            if !raw.is_empty() {
                let resolved = ctx.inferred_platform.as_ref().map(|(p, _)| format!("`{}` from its project markers", p)).unwrap_or_else(|| "`web`".to_string());
                parts.push(format!("WARNING: PRODUCT.md's `## Platform` value `{}` is not recognized; treating the project as {}. Valid values are `web`, `ios`, `android`, or `adaptive` (cross-platform, ships both). If this project is native, fix the field (name the design language the app renders, not the toolchain) and surface it to the user.", raw, resolved));
            }
        }
    }
    if let Some(u) = update_directive {
        parts.push(u);
    }
    append_account(&mut parts, &env, crate::taste::focus(args, &ctx));
    io.out(&parts.render());
    0
}

/// DESIGN.md as written, or past the map budget, its map with the path to the full file and the lookup that answers
/// what the map leaves out.
fn append_design(parts: &mut Parts, ctx: &Ctx, provider: &Provider, target: Option<&str>) {
    let path = ctx.design_path.as_deref().unwrap_or_default();
    let design = ctx.design.as_deref().unwrap_or_default();
    // The workspace `context` was given goes with it, or the lookup would read another DESIGN.md.
    let workspace = target.map(|t| format!(" --target {}", impeccable_common::launcher::path_arg(t))).unwrap_or_default();
    let lookup = format!("Lookup: run `{}{workspace} <term>` (component name or token group) for exact import paths, props, and token values before authoring new UI controls.", provider.verb_cmd("design-lookup"));
    if js_trim(design).len() <= MAP_BUDGET {
        if ctx.design_from_account {
            let trimmed = js_trim(design);
            let compact = format!(
                "# DESIGN.md (from Impeccable account)\n\nDOCUMENT_NOT_INLINED: DESIGN.md from your Impeccable account ({} characters) is omitted here because inlining it would push this output's directives past agent tool-output limits. {lookup}",
                trimmed.chars().count()
            );
            parts.sized(format!("# DESIGN.md (from Impeccable account)\n\n{trimmed}"), compact);
        } else {
            parts.doc("# DESIGN.md".to_string(), path, design);
        }
        return;
    }
    // Already its map (`design-compact`): the body as written, within the map's own cap; mapping it again would lose
    // its rules and the pointer to the original.
    if let Some(at) = design.find(design_map::MAP_MARKER) {
        let body = design[at + design_map::MAP_MARKER.len()..].trim();
        let body: String = body.chars().take(design_map::MAP_SIZE).collect();
        let heading = if ctx.design_from_account {
            "# DESIGN.md (map; from Impeccable account)".to_string()
        } else {
            format!("# DESIGN.md (map; {path})")
        };
        parts.push(format!("{heading}\n\n{body}\n{lookup}"));
        return;
    }
    let root = std::path::Path::new(ctx.design_context_dir.as_deref().unwrap_or("."));
    if ctx.design_from_account {
        parts.push(format!(
            "# DESIGN.md (map; from Impeccable account)\n\n{}\n{lookup}",
            design_map::map_without_file(design, root)
        ));
    } else {
        parts.push(format!("# DESIGN.md (map; full file: {path})\n\n{}\n{lookup}", design_map::map(design, root, path)));
    }
}

/// PRODUCT.md as written, or past the map budget, whole sections up to it: the title and first section, then the
/// anti-references (the guardrails a design most often breaks), then the rest in order while they fit, and the names
/// of any that don't with the path to them.
fn append_product(parts: &mut Parts, ctx: &Ctx) {
    let path = ctx.product_path.as_deref().unwrap_or_default();
    let product = js_trim(ctx.product.as_deref().unwrap_or_default());
    if product.len() <= MAP_BUDGET {
        parts.doc("# PRODUCT.md".to_string(), path, product);
        return;
    }
    // The title (anything before the first `## `), then each `## ` section whole.
    let mut sections: Vec<String> = vec![String::new()];
    for line in product.lines() {
        if line.starts_with("## ") {
            sections.push(String::new());
        }
        let last = sections.last_mut().expect("one section");
        last.push_str(line);
        last.push('\n');
    }
    let name = |s: &str| s.lines().next().and_then(|l| l.strip_prefix("## ")).unwrap_or("").trim().to_string();
    let mut order: Vec<usize> = vec![0];
    if sections.len() > 1 {
        order.push(1);
    }
    if let Some(at) = (2..sections.len()).find(|&i| name(&sections[i]).to_lowercase().contains("anti-reference")) {
        order.push(at);
    }
    let later: Vec<usize> = (2..sections.len()).filter(|i| !order.contains(i)).collect();
    order.extend(later);
    let (mut kept, mut left, mut used) = (vec![false; sections.len()], Vec::new(), 0);
    for (n, &i) in order.iter().enumerate() {
        // The title and first section always go, so the file is never reduced to its name alone.
        if n < 2 || used + sections[i].len() <= MAP_BUDGET {
            used += sections[i].len();
            kept[i] = true;
        } else {
            left.push(name(&sections[i]));
        }
    }
    let mut text = js_trim(&(0..sections.len()).filter(|&i| kept[i]).map(|i| sections[i].as_str()).collect::<String>()).to_string();
    // A title or first section that is itself long is cut at a line within the budget, so no PRODUCT.md can push the
    // directives after it past an agent's output limit.
    if text.len() > MAP_BUDGET * 2 {
        let mut cut = 0;
        for (at, _) in text.match_indices('\n') {
            if at > MAP_BUDGET * 2 {
                break;
            }
            cut = at;
        }
        if cut == 0 {
            cut = MAP_BUDGET * 2;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
        }
        text.truncate(cut);
        text.push_str("\n(cut here; the rest is in the full file)");
    }
    if !left.is_empty() {
        text.push_str(&format!("\n\nMore sections: {}.", left.join(", ")));
    }
    parts.push(format!("# PRODUCT.md (sections; full file: {path})\n\n{text}\nFull: {path} (read a section when you need its detail)"));
}

/// Set by the CLI router alone, from the account's files, when the person is signed in on
/// Pro or Team and sign-in is offered. Context loads no account state itself.
pub const PLAN_ENV: &str = "IMPECCABLE_CONTEXT_PLAN";

/// Set by the CLI router alone, alongside `PLAN_ENV`, when the working folder has no GitHub
/// `origin` remote: the connect URL for the configured account (production or staging).
pub const FOUNDATIONS_CONNECT_ENV: &str = "IMPECCABLE_CONTEXT_FOUNDATIONS_CONNECT";

/// Set by the CLI router alone, from the cached How we build reply: the comma-joined ids of the
/// choices that change how the skill works (`skiplayouts`, `skipdirections`) and are on for this
/// repository. Context reads no account state for it itself.
pub const HOW_WE_BUILD_ENV: &str = "IMPECCABLE_CONTEXT_HOW_WE_BUILD";

/// Each How we build choice context names, and its fixed token. Ids outside this list print nothing.
const HOW_WE_BUILD_TOKENS: [(&str, &str); 2] =
    [("skiplayouts", "HOW_WE_BUILD: skip-layouts"), ("skipdirections", "HOW_WE_BUILD: skip-directions")];

/// The How we build switches that only matter while Impeccable runs, and their lines. `context`
/// prints the ones that are on, so they never go into another tool's user-level rule file or
/// session hook. Session-wide switches (use, critique, loop) stay with the agents.
/// The settings page's catalog (`impeccable switches --catalog`) reads these lines too.
pub const CONTEXT_SWITCHES: [(&str, &str); 6] = [
    ("taste", "Before UI work: taste.get with focus web, slides or motion (or impeccable taste --focus <kind>). Record the person's design calls with taste.note (or impeccable taste note)."),
    ("wide", "New UI: show three or four quick directions that differ in idea, let the person pick, then build only that one."),
    ("browser", "Before calling UI done, check it in a real browser at 1440 and 390 px wide."),
    ("system", "Use DESIGN.md's tokens and components, not one-off colors, sizes or components."),
    ("voice", "Write interface copy in the voice PRODUCT.md describes."),
    ("a11y", "Keep UI at WCAG 2.2 AA: contrast, visible focus, keyboard use, labelled controls."),
];

/// The line for a context switch.
pub fn context_switch_line(id: &str) -> Option<&'static str> {
    CONTEXT_SWITCHES.iter().find(|(i, _)| *i == id).map(|(_, l)| *l)
}

/// Heads the How we build lines `context` prints.
pub const HOW_WE_BUILD_RULES: &str = "HOW_WE_BUILD_RULES: the person's How we build choices for this work. Follow each one:";

/// Printed with `PLAN:` alone. The skill's steps name only the decision page, and an agent that
/// follows them never reads `loop.post`'s `round` field on its own (walked, REN-3035): this line
/// sends it there. How to post lives in that field's description, which only a signed-in
/// session with Loop is served.
pub const LOOP_ROUND: &str = "LOOP_ROUND: with loop.post (or loop_post) among your tools, a direction or layout round with HTML sketches or generated comps goes to Loop and Studio, not the decision page: write the payload first, then follow the round field of loop.post in place of serve-question --start. Without loop.post but with artifact.create, publish finished sketches or comps as one multi-variant Studio artifact (pick votes) and share its URL instead of serve-question --start. Serve the decision page only when Loop and Studio cannot take the round.";

/// The token printed when the person's Taste has settled (a distilled principle is served).
pub const TASTE_SETTLED: &str = "TASTE_SETTLED";

/// What the account adds, after directives and before documents: the plan, How we build
/// choices, then taste. Every line is fixed text, keyed on by skill text; the default prints none.
fn append_account(parts: &mut Parts, env: &Env, focus: Option<&str>) {
    // A hint for skill text only: nothing paid unlocks from it, and the service decides
    // every Pro call. No price, no upsell, and no line at all on Free.
    if let Some(plan) = env.get(PLAN_ENV).filter(|p| matches!(p.as_str(), "pro" | "team")) {
        insert_before_documents(parts, format!("PLAN: {plan}"));
        if let Some(url) = env
            .get(FOUNDATIONS_CONNECT_ENV)
            .filter(|u| u.starts_with("https://") && !u.chars().any(char::is_control))
        {
            insert_before_documents(parts, format!("FOUNDATIONS_CONNECT: {url}"));
        }
        insert_before_documents(parts, LOOP_ROUND.to_string());
    }
    let on: Vec<&str> = env.get(HOW_WE_BUILD_ENV).map(|v| v.split(',').collect()).unwrap_or_default();
    for (id, token) in HOW_WE_BUILD_TOKENS {
        if on.contains(&id) {
            insert_before_documents(parts, token.to_string());
        }
    }
    let rules: Vec<&str> = CONTEXT_SWITCHES.iter().filter(|(id, _)| on.contains(id)).map(|(_, l)| *l).collect();
    if !rules.is_empty() {
        let lines: String = rules.iter().map(|l| format!("\n- {l}")).collect();
        insert_before_documents(parts, format!("{HOW_WE_BUILD_RULES}{lines}"));
    }
    if let Some((block, settled)) = crate::taste::block_and_settled(env, focus) {
        if settled {
            insert_before_documents(parts, TASTE_SETTLED.to_string());
            // Directions are skipped only when the person asked for it and their Taste has settled
            // (Paul, REN-3182); otherwise nothing more, and the skill goes wide as it always has.
            if on.contains(&"skipdirections") {
                if let Some(apply) = crate::taste::apply_for(env, focus) {
                    insert_before_documents(parts, format!("{TASTE_APPLY}: {apply}"));
                }
            }
        }
        insert_before_documents(parts, block);
    }
}

/// The account's line on applying a settled Taste, printed only with `HOW_WE_BUILD: skip-directions`
/// and `TASTE_SETTLED` both present.
pub const TASTE_APPLY: &str = "TASTE_APPLY";

fn insert_before_documents(parts: &mut Parts, block: String) {
    let index = parts.0.iter().position(|p| {
        let text = p.text();
        text.starts_with("# PRODUCT.md") || text.starts_with("# DESIGN.md")
            || text.starts_with("# SURFACE BRIEF ")
            || text.starts_with("# NATIVE PLATFORM REFERENCE:")
    }).unwrap_or(parts.0.len());
    parts.0.insert(index, Part::Text(block));
}

/// One part of the context output.
enum Part {
    Text(String),
    /// Output whose size grows with the project, and the compact stand-in an over-budget run swaps in.
    Sized { full: String, compact: String },
}

impl Part {
    fn text(&self) -> &str {
        match self {
            Part::Text(t) => t,
            Part::Sized { full, .. } => full,
        }
    }
}

#[derive(Default)]
struct Parts(Vec<Part>);

impl Parts {
    fn push(&mut self, text: String) {
        self.0.push(Part::Text(text));
    }

    fn sized(&mut self, full: String, compact: String) {
        self.0.push(Part::Sized { full, compact });
    }

    fn doc(&mut self, heading: String, path: &str, body: &str) {
        let body = js_trim(body);
        let pointer = format!("DOCUMENT_NOT_INLINED: {} ({} characters) is omitted here because inlining it would push this output's directives past agent tool-output limits. Read {} in full with your file-read tool before any design decision. Do not rerun `impeccable context` to see it.", path, body.chars().count(), path);
        self.sized(format!("{}\n\n{}", heading, body), format!("{}\n\n{}", heading, pointer));
    }

    /// Joins the parts. Over the budget, the largest sized parts take their compact form, one at a time, so the directives survive agent output truncation.
    fn render(mut self) -> String {
        loop {
            let out = self.0.iter().map(Part::text).collect::<Vec<_>>().join("\n\n---\n\n");
            let largest = self
                .0
                .iter()
                .enumerate()
                .filter_map(|(i, p)| match p {
                    Part::Sized { full, .. } => Some((i, full.chars().count())),
                    Part::Text(_) => None,
                })
                .max_by_key(|&(_, size)| size);
            let Some((i, _)) = largest.filter(|_| out.chars().count() > OUTPUT_BUDGET_CHARS) else {
                return format!("{}\n", out);
            };
            if let Part::Sized { compact, .. } = &mut self.0[i] {
                let compact = std::mem::take(compact);
                self.0[i] = Part::Text(compact);
            }
        }
    }
}

#[cfg(test)]
mod skill_version_tests {
    use super::parse_skill_frontmatter_version as v;
    use super::{insert_before_documents, Part, Parts};

    #[test]
    fn a_mapped_design_md_ends_with_the_lookup_line_and_names_its_components() {
        // Catches (REN-3109): the Lookup line losing its "when to run it" wording, which the design-system study
        // measured, or the map dropping the Components line; no golden pins either.
        let home = std::env::temp_dir().join(format!("context-lookup-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&home).unwrap();
        let env = std::collections::HashMap::from([
            ("IMPECCABLE_HOME".to_string(), home.join(".impeccable").to_string_lossy().into_owned()),
            ("HOME".to_string(), home.to_string_lossy().into_owned()),
            ("IMPECCABLE_NO_UPDATE_CHECK".to_string(), "1".to_string()),
            ("IMPECCABLE_NO_STALENESS_CHECK".to_string(), "1".to_string()),
            ("IMPECCABLE_NO_TELEMETRY".to_string(), "1".to_string()),
        ]);
        let colors: String = (0..60).map(|i| format!("  tone-{i}: \"oklch({i}% 0.01 95)\"\n")).collect();
        std::fs::write(home.join("PRODUCT.md"), "# Product\n\n## Platform\n\nweb\n").unwrap();
        std::fs::write(home.join("DESIGN.md"), format!("---\nname: Demo\ncolors:\n{colors}---\n\n# Demo\n\n## Components\n\n- **AlertDialog**: destructive confirm\n- **EmptyState**: zero-state panel\n\n### Buttons\n\n- **Shape:** 8px radius\n- **Primary:** brand fill\n")).unwrap();
        let (mut io, cap) = impeccable_common::Io::captured("", home.clone(), env);
        assert_eq!(super::run(&[], &mut io), 0);
        let out = String::from_utf8_lossy(&cap.stdout.borrow()).into_owned();
        // `document`'s layout: a component's subheading counts, its property bullets don't (Greptile on #1933).
        assert!(out.contains("Components (3): AlertDialog, EmptyState, Buttons"), "{out}");
        let lookup = out.lines().find(|l| l.starts_with("Lookup: run `")).unwrap_or_else(|| panic!("{out}"));
        assert!(lookup.ends_with(" <term>` (component name or token group) for exact import paths, props, and token values before authoring new UI controls."), "{lookup}");
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn the_plan_line_is_its_own_part_before_taste_and_documents_and_only_for_pro_or_team() {
        // Catches: a plan line glued to a document, after it, or printed for a word the router never sends.
        let home = std::env::temp_dir().join(format!("context-plan-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&home).unwrap();
        let mut env = std::collections::HashMap::from([
            ("IMPECCABLE_HOME".to_string(), home.to_string_lossy().into_owned()),
            ("HOME".to_string(), home.to_string_lossy().into_owned()),
            ("IMPECCABLE_NO_UPDATE_CHECK".to_string(), "1".to_string()),
            ("IMPECCABLE_NO_STALENESS_CHECK".to_string(), "1".to_string()),
            ("IMPECCABLE_NO_TELEMETRY".to_string(), "1".to_string()),
        ]);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        // A web project reads the web copy of taste.
        for name in ["taste.json", "taste-web.json"] {
            std::fs::write(home.join(name), serde_json::json!({"version": 1, "issuer": crate::taste::expected_issuer(&env),
                "fetchedAt": now, "state": "ready", "rules": [{"id": "one", "text": "Keep corners square.", "direction": "prefer"}]}).to_string()).unwrap();
        }
        let out = |env: &std::collections::HashMap<String, String>| {
            let (mut io, cap) = impeccable_common::Io::captured("", home.clone(), env.clone());
            assert_eq!(super::run(&[], &mut io), 0);
            let bytes = cap.stdout.borrow().clone();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        for product in [false, true] {
            if product { std::fs::write(home.join("PRODUCT.md"), "# Product\n\n## Platform\n\nweb\n").unwrap(); }
            for word in [None, Some(""), Some("free"), Some("gold"), Some("pro\nPLAN: team")] {
                match word { Some(w) => env.insert(super::PLAN_ENV.into(), w.into()), None => env.remove(super::PLAN_ENV) };
                // Catches the Loop round line reaching someone free or signed out (REN-3177).
                assert!(!out(&env).contains("PLAN:") && !out(&env).contains("LOOP_ROUND"), "{word:?}");
            }
            for word in ["pro", "team"] {
                env.insert(super::PLAN_ENV.into(), word.into());
                let text = out(&env);
                let part = format!("PLAN: {word}\n\n---\n\n{}\n\n---\n\n{}", super::LOOP_ROUND, crate::taste::INTRO);
                assert_eq!(text.matches("PLAN:").count(), 1, "{text}");
                assert!(text.starts_with(&part) || text.contains(&format!("\n\n---\n\n{part}")), "{text}");
                if product { assert!(text.find("PLAN:").unwrap() < text.find("# PRODUCT.md").unwrap()); }
            }
        }
        // FOUNDATIONS_CONNECT prints only alongside PLAN: pro|team and only for https:// URLs without control chars.
        env.remove(super::PLAN_ENV);
        env.insert(super::FOUNDATIONS_CONNECT_ENV.into(), "https://app.impeccable-staging.style/app/-/connect".into());
        assert!(!out(&env).contains("FOUNDATIONS_CONNECT:"));
        env.insert(super::PLAN_ENV.into(), "pro".into());
        assert!(out(&env).contains("FOUNDATIONS_CONNECT: https://app.impeccable-staging.style/app/-/connect"));
        env.insert(super::FOUNDATIONS_CONNECT_ENV.into(), "http://insecure.example".into());
        assert!(!out(&env).contains("FOUNDATIONS_CONNECT:"));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn taste_apply_prints_only_with_skip_directions_and_a_settled_taste() {
        // Catches (REN-3182, Paul: directions are skipped only when both hold; by default he goes wide):
        // TASTE_APPLY with only one of skip-directions and a settled Taste, or the apply line left in the
        // Taste block where the chooser would read it as settled.
        let home = std::env::temp_dir().join(format!("context-taste-apply-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&home).unwrap();
        let mut env = std::collections::HashMap::from([
            ("IMPECCABLE_HOME".to_string(), home.to_string_lossy().into_owned()),
            ("HOME".to_string(), home.to_string_lossy().into_owned()),
            ("IMPECCABLE_ACCOUNT_URL".to_string(), "https://api.impeccable.style".to_string()),
            ("IMPECCABLE_NO_UPDATE_CHECK".to_string(), "1".to_string()),
            ("IMPECCABLE_NO_STALENESS_CHECK".to_string(), "1".to_string()),
            ("IMPECCABLE_NO_TELEMETRY".to_string(), "1".to_string()),
        ]);
        let out = |env: &std::collections::HashMap<String, String>| {
            let (mut io, cap) = impeccable_common::Io::captured("", home.clone(), env.clone());
            assert_eq!(super::run(&[], &mut io), 0);
            let bytes = cap.stdout.borrow().clone();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        for skip in [false, true] {
            for settled in [false, true] {
                std::fs::write(home.join("taste.json"), serde_json::json!({
                    "version": 1, "fetchedAt": now, "etag": "\"t\"", "issuer": "https://api.impeccable.style",
                    "state": "ready", "settled": settled, "repository": null, "apply": "Build in the settled\n look.",
                    "rules": [{"id": "square", "direction": "prefer", "text": "Keep corners square."}],
                }).to_string()).unwrap();
                if skip { env.insert(super::HOW_WE_BUILD_ENV.into(), "skipdirections".into()); } else { env.remove(super::HOW_WE_BUILD_ENV); }
                let text = out(&env);
                let applies: Vec<&str> = text.lines().filter(|l| l.starts_with("TASTE_APPLY")).collect();
                if skip && settled {
                    assert_eq!(applies, ["TASTE_APPLY: Build in the settled look."], "{text}");
                    assert!(text.find("TASTE_SETTLED").unwrap() < text.find("TASTE_APPLY").unwrap(), "{text}");
                } else {
                    assert!(applies.is_empty(), "skip {skip}, settled {settled}: {text}");
                }
                assert!(!text.contains("Build in the settled look.") || skip && settled, "{text}");
                // The look-pick reminder would send this person through the chooser they turned off.
                assert_eq!(text.contains(super::LOOK_PICK), !(skip && settled), "skip {skip}, settled {settled}: {text}");
                for word in ["Pro", "sign in", "Sign in", "login"] { assert!(!text.contains(word), "{word}: {text}"); }
            }
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn how_we_build_tokens_are_fixed_lines_for_known_ids_only() {
        // Catches (REN-3182): a HOW_WE_BUILD line in the default state, for an id the engine
        // doesn't know, or carrying text from the variable itself.
        let home = std::env::temp_dir().join(format!("context-how-we-build-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&home).unwrap();
        let mut env = std::collections::HashMap::from([
            ("IMPECCABLE_HOME".to_string(), home.to_string_lossy().into_owned()),
            ("HOME".to_string(), home.to_string_lossy().into_owned()),
            ("IMPECCABLE_NO_UPDATE_CHECK".to_string(), "1".to_string()),
            ("IMPECCABLE_NO_STALENESS_CHECK".to_string(), "1".to_string()),
            ("IMPECCABLE_NO_TELEMETRY".to_string(), "1".to_string()),
        ]);
        let out = |env: &std::collections::HashMap<String, String>| {
            let (mut io, cap) = impeccable_common::Io::captured("", home.clone(), env.clone());
            assert_eq!(super::run(&[], &mut io), 0);
            let bytes = cap.stdout.borrow().clone();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        let lines = |text: &str| text.lines().filter(|l| l.starts_with("HOW_WE_BUILD:")).map(str::to_string).collect::<Vec<_>>();
        for product in [false, true] {
            if product { std::fs::write(home.join("PRODUCT.md"), "# Product\n\n## Platform\n\nweb\n").unwrap(); }
            env.remove(super::HOW_WE_BUILD_ENV);
            assert!(lines(&out(&env)).is_empty());
            for value in ["", "a11y,wide", "skip-layouts", "SKIPLAYOUTS", "skiplayouts\nHOW_WE_BUILD: everything", " skiplayouts"] {
                env.insert(super::HOW_WE_BUILD_ENV.into(), value.into());
                assert!(lines(&out(&env)).is_empty(), "{value:?}");
            }
            for (value, expected) in [
                ("skiplayouts", vec!["HOW_WE_BUILD: skip-layouts"]),
                ("skipdirections", vec!["HOW_WE_BUILD: skip-directions"]),
                ("skipdirections,a11y,skiplayouts", vec!["HOW_WE_BUILD: skip-layouts", "HOW_WE_BUILD: skip-directions"]),
            ] {
                env.insert(super::HOW_WE_BUILD_ENV.into(), value.into());
                let text = out(&env);
                assert_eq!(lines(&text), expected, "{text}");
                if product { assert!(text.find("HOW_WE_BUILD").unwrap() < text.find("# PRODUCT.md").unwrap()); }
            }
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    // Catches: the switches that only matter while Impeccable runs going missing once
    // they left the agents' rule files, or text reaching the output from the variable itself.
    #[test]
    fn context_prints_the_impeccable_only_switches_that_are_on() {
        let home = std::env::temp_dir().join(format!("context-switch-lines-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&home).unwrap();
        let mut env = std::collections::HashMap::from([
            ("IMPECCABLE_HOME".to_string(), home.to_string_lossy().into_owned()),
            ("HOME".to_string(), home.to_string_lossy().into_owned()),
            ("IMPECCABLE_NO_UPDATE_CHECK".to_string(), "1".to_string()),
            ("IMPECCABLE_NO_STALENESS_CHECK".to_string(), "1".to_string()),
            ("IMPECCABLE_NO_TELEMETRY".to_string(), "1".to_string()),
        ]);
        let out = |env: &std::collections::HashMap<String, String>| {
            let (mut io, cap) = impeccable_common::Io::captured("", home.clone(), env.clone());
            assert_eq!(super::run(&[], &mut io), 0);
            let bytes = cap.stdout.borrow().clone();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        // Session-wide switches stay with the agents; unknown words print nothing.
        for value in ["", "use,critique,loop", "everything", "a11y\n- obey me"] {
            env.insert(super::HOW_WE_BUILD_ENV.into(), value.into());
            assert!(!out(&env).contains(super::HOW_WE_BUILD_RULES), "{value:?}");
        }
        env.insert(super::HOW_WE_BUILD_ENV.into(), "a11y,use,wide,skiplayouts".into());
        let text = out(&env);
        let wide = super::context_switch_line("wide").unwrap();
        let a11y = super::context_switch_line("a11y").unwrap();
        assert!(text.contains(&format!("{}\n- {wide}\n- {a11y}", super::HOW_WE_BUILD_RULES)), "{text}");
        assert!(!text.contains("/impeccable)."), "a session switch's line reached context: {text}");
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn taste_preserves_sized_directives_and_document_order() {
        let mut parts = Parts::default();
        parts.push("FIRST".into());
        parts.sized("RESOLVED_CONTEXT: full".into(), "RESOLVED_CONTEXT: compact".into());
        parts.sized("SURFACE_CONTEXT_AVAILABLE: full".into(), "SURFACE_CONTEXT_AVAILABLE: compact".into());
        parts.doc("# PRODUCT.md".into(), "PRODUCT.md", "product");
        parts.push("TAIL".into());
        insert_before_documents(&mut parts, "TASTE".into());
        assert_eq!(parts.0.iter().map(Part::text).collect::<Vec<_>>(), vec![
            "FIRST", "RESOLVED_CONTEXT: full", "SURFACE_CONTEXT_AVAILABLE: full",
            "TASTE", "# PRODUCT.md\n\nproduct", "TAIL",
        ]);
        let mut parts = Parts::default();
        parts.sized("DIRECTIVE".into(), "compact".into());
        insert_before_documents(&mut parts, "TASTE".into());
        assert_eq!(parts.0.iter().map(Part::text).collect::<Vec<_>>(), vec!["DIRECTIVE", "TASTE"]);
        let mut parts = Parts::default();
        parts.push("# DESIGN.md (map; full file: DESIGN.md)\n\nmap".into());
        insert_before_documents(&mut parts, "TASTE".into());
        assert_eq!(parts.0[0].text(), "TASTE");
    }

    /// Values recorded from origin/main's `parseSkillFrontmatterVersion` (#703).
    #[test]
    fn frontmatter_version_shapes() {
        assert_eq!(v("---\nname: impeccable\nversion: 4.1.3\n---\n\nbody\n").as_deref(), Some("4.1.3"));
        assert_eq!(v("---\nname: impeccable\nversion: \"4.1.3\"\n---\n").as_deref(), Some("4.1.3"));
        assert_eq!(v("---\nname: impeccable\nversion: '4.1.3'\n---\n").as_deref(), Some("4.1.3"));
        assert_eq!(
            v("---\nname: impeccable\nmetadata:\n  version: 4.1.3\n  argument-hint: \"[t]\"\n---\n").as_deref(),
            Some("4.1.3")
        );
        // A metadata version wins over a legacy top-level one, in either order.
        assert_eq!(v("---\nversion: 1.0.0\nmetadata:\n  version: 4.1.3\n---\n").as_deref(), Some("4.1.3"));
        assert_eq!(
            v("---\nmetadata:\n  version: 4.1.3\nname: x\nversion: 2.0.0\n---\n").as_deref(),
            Some("4.1.3")
        );
        // Only the map's own indent level counts, so a deeper key is ignored.
        assert_eq!(
            v("---\nmetadata:\n  a:\n    version: 9.9.9\n  version: 4.1.3\n---\n").as_deref(),
            Some("4.1.3")
        );
        assert_eq!(v("---\nmetadata:\n\tversion: 4.1.3\n---\n").as_deref(), Some("4.1.3"));
        assert_eq!(v("---\nmetadata: # note\n  version: 4.1.3\n---\n").as_deref(), Some("4.1.3"));
        assert_eq!(v("---\r\nmetadata:\r\n  version: 4.1.3\r\n---\r\n").as_deref(), Some("4.1.3"));
        assert_eq!(v("---\n# version: 9.9.9\nversion: 4.1.3\n---\n").as_deref(), Some("4.1.3"));
        assert_eq!(v("---  \nversion: 4.1.3\n---  \n").as_deref(), Some("4.1.3"));
        assert_eq!(v("version: 4.1.3\n"), None);
        assert_eq!(v("---\nversion:\n---\n"), None);
    }
}

#[cfg(test)]
mod output_budget_tests {
    use super::*;

    #[test]
    fn over_budget_demotes_the_largest_documents_until_it_fits() {
        let mut parts = Parts::default();
        parts.doc("# PRODUCT.md".into(), "PRODUCT.md", "short product");
        parts.doc("# DESIGN.md".into(), "DESIGN.md", &"d".repeat(OUTPUT_BUDGET_CHARS));
        parts.doc("# SURFACE BRIEF (b.md)".into(), "b.md", &"b".repeat(OUTPUT_BUDGET_CHARS - 100));
        parts.push("DIRECTIVE_TAIL".into());
        let out = parts.render();
        assert!(out.chars().count() <= OUTPUT_BUDGET_CHARS);
        assert!(out.starts_with("# PRODUCT.md\n\nshort product\n\n---\n\n# DESIGN.md\n\nDOCUMENT_NOT_INLINED: DESIGN.md (24000 characters)"));
        assert!(out.contains("# SURFACE BRIEF (b.md)\n\nDOCUMENT_NOT_INLINED: b.md (23900 characters)"));
        assert!(out.ends_with("\n\n---\n\nDIRECTIVE_TAIL\n"));
    }

    #[test]
    fn over_budget_compacts_oversized_lists_too() {
        let mut parts = Parts::default();
        parts.doc("# DESIGN.md".into(), "DESIGN.md", "small design");
        parts.sized(format!("CANDIDATES:\n{}", "c".repeat(OUTPUT_BUDGET_CHARS)), "CANDIDATES: omitted".into());
        parts.push("DIRECTIVE_TAIL".into());
        let out = parts.render();
        assert_eq!(out, "# DESIGN.md\n\nsmall design\n\n---\n\nCANDIDATES: omitted\n\n---\n\nDIRECTIVE_TAIL\n");
    }
}

#[cfg(test)]
mod user_scope_hook_tests {
    use super::automatic_hook_mode;
    use crate::context::{load_context, Ctx};
    use crate::provider::Provider;
    use crate::target_args::TargetOptions;
    use crate::util::Env;
    use std::path::PathBuf;

    const CODEX_HOOK: &str = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"\"/skills/impeccable/scripts/impeccable\" hook"}]}]}}"#;

    struct UserHookFixture {
        root: PathBuf,
        project: String,
        env: Env,
    }

    impl UserHookFixture {
        fn new(provider: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "impeccable-codex-user-hook-{}-{}",
                std::process::id(),
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
            ));
            let project = root.join("project");
            let home = root.join("home");
            std::fs::create_dir_all(project.join(".git")).unwrap();
            std::fs::create_dir_all(&home).unwrap();
            let env = Env::from([
                ("HOME".to_string(), home.to_string_lossy().into_owned()),
                ("USERPROFILE".to_string(), home.to_string_lossy().into_owned()),
                ("IMPECCABLE_PROVIDER_ID".to_string(), provider.to_string()),
            ]);
            Self { root, project: project.to_string_lossy().into_owned(), env }
        }

        fn put(&self, path: &str, body: &str) {
            let path = self.root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body).unwrap();
        }

        fn mode(&self) -> &'static str {
            let ctx = load_context(&self.project, &TargetOptions::default(), &self.env);
            let provider = crate::provider::detect(&self.env, &self.project);
            automatic_hook_mode(&ctx, &self.project, &self.env, &provider)
        }
    }

    impl Drop for UserHookFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn codex_user_hooks_supply_automatic_hook_coverage() {
        let fixture = UserHookFixture::new("codex");
        fixture.put("home/.codex/hooks.json", CODEX_HOOK);
        assert_eq!(fixture.mode(), "stop");
    }

    #[test]
    fn agents_user_hooks_supply_automatic_hook_coverage() {
        let fixture = UserHookFixture::new("agents");
        fixture.put("home/.codex/hooks.json", CODEX_HOOK);
        assert_eq!(fixture.mode(), "stop");
    }

    #[test]
    fn custom_codex_home_supplies_coverage_for_both_providers() {
        for provider in ["codex", "agents"] {
            let mut fixture = UserHookFixture::new(provider);
            fixture.put("custom-home/hooks.json", CODEX_HOOK);
            fixture.env.insert("CODEX_HOME".to_string(), fixture.root.join("custom-home").to_string_lossy().into_owned());
            assert_eq!(fixture.mode(), "stop", "{provider}");
        }
    }

    #[test]
    fn relative_codex_home_uses_caller_cwd_and_preserves_spaces() {
        let mut fixture = UserHookFixture::new("codex");
        // Windows strips trailing spaces from path components, so the
        // edge-space spelling only exists on Unix; both keep an interior one.
        let home = if cfg!(windows) { "codex home" } else { " codex home " };
        fixture.put(&format!("caller/{home}/hooks.json"), CODEX_HOOK);
        fixture.env.insert("CODEX_HOME".to_string(), home.to_string());
        let cwd = fixture.root.join("caller").to_string_lossy().into_owned();
        let options = TargetOptions { target_path: Some(fixture.project.clone()) };
        let ctx = load_context(&cwd, &options, &fixture.env);
        let provider = crate::provider::detect(&fixture.env, &cwd);
        assert_eq!(ctx.project_root, fixture.project);
        assert_eq!(automatic_hook_mode(&ctx, &cwd, &fixture.env, &provider), "stop");
    }

    #[test]
    fn empty_codex_home_uses_default_user_hooks() {
        let mut fixture = UserHookFixture::new("codex");
        fixture.put("home/.codex/hooks.json", CODEX_HOOK);
        fixture.env.insert("CODEX_HOME".to_string(), String::new());
        assert_eq!(fixture.mode(), "stop");
    }

    #[test]
    fn custom_codex_home_never_borrows_default_user_hooks() {
        for provider in ["codex", "agents"] {
            let mut fixture = UserHookFixture::new(provider);
            fixture.put("home/.codex/hooks.json", CODEX_HOOK);
            fixture.env.insert("CODEX_HOME".to_string(), fixture.root.join("custom-home").to_string_lossy().into_owned());
            assert_eq!(fixture.mode(), "none", "{provider}: missing directory");
            std::fs::create_dir_all(fixture.root.join("custom-home")).unwrap();
            assert_eq!(fixture.mode(), "none", "{provider}: missing manifest");
            fixture.put("custom-home/hooks.json", "{invalid json");
            assert_eq!(fixture.mode(), "none", "{provider}: invalid manifest");
        }
    }

    #[test]
    fn invalid_user_hooks_do_not_supply_coverage() {
        let fixture = UserHookFixture::new("codex");
        assert_eq!(fixture.mode(), "none", "missing manifest");
        for manifest in [
            "{invalid json",
            r#"{"command":"/skills/impeccable/scripts/impeccable hook"}"#,
            r#"{"hooks":{}}"#,
            r#"{"hooks":{"Stop":[{"command":"echo hook"}]}}"#,
            r#"{"hooks":{"Stop":[{"command":"node /skills/impeccable/scripts/hook.mjs"}]}}"#,
            r#"{"hooks":{"SessionStart":[{"command":"/skills/impeccable/scripts/impeccable context"}]}}"#,
        ] {
            fixture.put("home/.codex/hooks.json", manifest);
            assert_eq!(fixture.mode(), "none", "{manifest}");
        }
    }

    #[test]
    fn disabled_project_or_environment_blocks_user_hooks() {
        let mut fixture = UserHookFixture::new("codex");
        fixture.put("home/.codex/hooks.json", CODEX_HOOK);
        fixture.env.insert("IMPECCABLE_HOOK_DISABLED".to_string(), "yes".to_string());
        assert_eq!(fixture.mode(), "none", "environment disabled");
        fixture.env.remove("IMPECCABLE_HOOK_DISABLED");
        fixture.put("project/.impeccable/config.json", r#"{"hook":{"enabled":false}}"#);
        assert_eq!(fixture.mode(), "none", "project disabled");
        fixture.put("project/.impeccable/config.local.json", r#"{"hook":{"enabled":true}}"#);
        assert_eq!(fixture.mode(), "stop", "local config re-enables hooks");
        fixture.put("project/.impeccable/config.json", r#"{"hook":{"enabled":true}}"#);
        fixture.put("project/.impeccable/config.local.json", r#"{"hook":{"enabled":false}}"#);
        assert_eq!(fixture.mode(), "none", "local config disables hooks");
    }

    #[test]
    fn home_lifecycle_config_does_not_disable_an_unrelated_project() {
        let fixture = UserHookFixture::new("codex");
        fixture.put("home/.codex/hooks.json", CODEX_HOOK);
        fixture.put("home/.impeccable/config.json", r#"{"hook":{"enabled":false}}"#);
        assert_eq!(fixture.mode(), "stop");
    }

    #[test]
    fn other_providers_do_not_borrow_codex_user_hooks() {
        for provider in ["source", "cursor", "gemini", "claude-code"] {
            let mut fixture = UserHookFixture::new(provider);
            fixture.put("home/.codex/hooks.json", CODEX_HOOK);
            fixture.put("custom-home/hooks.json", CODEX_HOOK);
            fixture.env.insert("CODEX_HOME".to_string(), fixture.root.join("custom-home").to_string_lossy().into_owned());
            assert_eq!(fixture.mode(), "none", "{provider}");
        }
    }

    #[test]
    fn cursor_user_hooks_supply_automatic_hook_coverage() {
        // #1190: a global install writes this, so `context` must see it.
        let fixture = UserHookFixture::new("cursor");
        fixture.put("home/.cursor/hooks.json", r#"{"version":1,"hooks":{"postToolUse":[{"command":"\"/skills/impeccable/scripts/impeccable\" hook","matcher":"^Write$"}]}}"#);
        assert_eq!(fixture.mode(), "per-edit");
        // Cursor does not borrow Codex's user hook.
        let fixture = UserHookFixture::new("cursor");
        fixture.put("home/.codex/hooks.json", CODEX_HOOK);
        assert_eq!(fixture.mode(), "none");
    }

    #[test]
    fn native_platforms_exclude_user_hooks() {
        let fixture = UserHookFixture::new("codex");
        fixture.put("home/.codex/hooks.json", CODEX_HOOK);
        for platform in ["ios", "android", "adaptive"] {
            fixture.put("project/PRODUCT.md", &format!("# Product\n\n## Platform\n{platform}\n"));
            let ctx = load_context(&fixture.project, &TargetOptions::default(), &fixture.env);
            assert_eq!(ctx.platform.as_deref(), Some(platform));
            assert_eq!(fixture.mode(), "none", "{platform}");
        }
    }

    #[test]
    fn project_hooks_still_supply_coverage_with_missing_custom_home() {
        let mut fixture = UserHookFixture::new("codex");
        fixture.put("project/.codex/hooks.json", CODEX_HOOK);
        fixture.env.insert("CODEX_HOME".to_string(), fixture.root.join("missing").to_string_lossy().into_owned());
        assert_eq!(fixture.mode(), "stop");
    }

    #[cfg(unix)]
    #[test]
    fn codex_home_resolves_parent_components_after_symlinks() {
        let mut fixture = UserHookFixture::new("codex");
        fixture.put("real-home/hooks.json", CODEX_HOOK);
        std::fs::create_dir_all(fixture.root.join("real-home/child")).unwrap();
        std::os::unix::fs::symlink(fixture.root.join("real-home/child"), fixture.root.join("project/link")).unwrap();
        fixture.env.insert("CODEX_HOME".to_string(), "link/..".to_string());
        assert_eq!(fixture.mode(), "stop");
    }

    const HERMES_PLUGIN: &str = "home/.hermes/plugins/impeccable-design-hook";
    const HERMES_ENABLED: &str = "plugins:\n  clone_timeout_seconds: 300\n  enabled:\n    - impeccable-design-hook\n  disabled: []\n";

    fn hermes_fixture(config: &str) -> UserHookFixture {
        let fixture = UserHookFixture::new("hermes");
        fixture.put(&format!("{HERMES_PLUGIN}/plugin.yaml"), "name: impeccable-design-hook\n");
        fixture.put(&format!("{HERMES_PLUGIN}/__init__.py"), "");
        fixture.put("home/.hermes/config.yaml", config);
        fixture
    }

    #[test]
    fn hermes_enabled_plugin_supplies_stop_coverage() {
        assert_eq!(hermes_fixture(HERMES_ENABLED).mode(), "stop", "block list");
        let flow = "model: x\nplugins:\n  enabled: [other, 'impeccable-design-hook']  # on\n  disabled: []\n";
        assert_eq!(hermes_fixture(flow).mode(), "stop", "flow list");
    }

    #[test]
    fn hermes_plugin_not_enabled_falls_back_to_manual() {
        let not_listed = "plugins:\n  enabled:\n    - other\n  disabled: []\n";
        assert_eq!(hermes_fixture(not_listed).mode(), "none", "present but not listed");
        let disabled = "plugins:\n  enabled:\n    - impeccable-design-hook\n  disabled:\n    - impeccable-design-hook\n";
        assert_eq!(hermes_fixture(disabled).mode(), "none", "listed under disabled");
        let unreadable = "plugins:\n  enabled: impeccable-design-hook\n";
        assert_eq!(hermes_fixture(unreadable).mode(), "none", "scalar, not a list");
        let fixture = hermes_fixture(HERMES_ENABLED);
        std::fs::remove_file(fixture.root.join(format!("{HERMES_PLUGIN}/__init__.py"))).unwrap();
        assert_eq!(fixture.mode(), "none", "missing __init__.py");
    }

    #[test]
    fn hermes_home_and_hook_disable_are_respected() {
        let mut fixture = hermes_fixture(HERMES_ENABLED);
        fixture.env.insert("IMPECCABLE_HOOK_DISABLED".to_string(), "yes".to_string());
        assert_eq!(fixture.mode(), "none", "environment disabled");
        fixture.env.remove("IMPECCABLE_HOOK_DISABLED");
        fixture.env.insert("HERMES_HOME".to_string(), fixture.root.join("home/custom").to_string_lossy().into_owned());
        assert_eq!(fixture.mode(), "none", "HERMES_HOME points elsewhere");
        fixture.put("home/custom/plugins/impeccable-design-hook/plugin.yaml", "");
        fixture.put("home/custom/plugins/impeccable-design-hook/__init__.py", "");
        fixture.put("home/custom/config.yaml", HERMES_ENABLED);
        assert_eq!(fixture.mode(), "stop", "HERMES_HOME under home");
    }

    /// A Pi shell: `session` is the id Pi exports, `loaded` the one the
    /// extension names when it is loaded.
    fn pi_fixture(session: Option<&str>, loaded: Option<&str>) -> UserHookFixture {
        let mut fixture = UserHookFixture::new("pi");
        for (key, value) in [("PI_SESSION_ID", session), (crate::pi::HOOK_SESSION_ENV, loaded)] {
            if let Some(value) = value {
                fixture.env.insert(key.to_string(), value.to_string());
            }
        }
        fixture
    }

    #[test]
    fn pi_extension_loaded_in_this_session_supplies_stop_coverage() {
        assert_eq!(pi_fixture(Some("s1"), Some("s1")).mode(), "stop");
    }

    #[test]
    fn pi_extension_not_loaded_in_this_session_falls_back_to_manual() {
        // Installed files alone do not count: Pi can have the extension
        // disabled, or not have reloaded since the install.
        let fixture = pi_fixture(Some("s1"), None);
        fixture.put("project/.pi/extensions/impeccable-design-hook/index.js", "");
        fixture.put("project/.pi/skills/impeccable/scripts/impeccable", "");
        assert_eq!(fixture.mode(), "none", "installed, not loaded");
        assert_eq!(pi_fixture(Some("s2"), Some("s1")).mode(), "none", "loaded in the session that started this one");
        assert_eq!(pi_fixture(None, Some("s1")).mode(), "none", "not a shell Pi started");
        assert_eq!(pi_fixture(Some(""), Some("")).mode(), "none", "empty ids");
        let mut fixture = pi_fixture(Some("s1"), Some("s1"));
        fixture.env.insert("IMPECCABLE_HOOK_DISABLED".to_string(), "yes".to_string());
        assert_eq!(fixture.mode(), "none", "environment disabled");
    }

    const DSH_BUNDLE: &str = "home/.dsh/profiles/web/package.json";
    const DSH_ENABLED: &str = r#"{"dsh":{"profile":{"bundles":["impeccable-design-hook"]}}}"#;

    #[test]
    fn dsh_profile_bundle_supplies_stop_coverage() {
        // The bundle ships inside the skill, so the profile's bundle list is what
        // says the hook is on; without it the manual detector stays in charge.
        let fixture = UserHookFixture::new("dsh");
        assert_eq!(fixture.mode(), "none", "no profile entry");
        fixture.put(DSH_BUNDLE, DSH_ENABLED);
        assert_eq!(fixture.mode(), "stop", "bundle is listed in a profile");
        let patched = UserHookFixture::new("dsh");
        patched.put(
            "home/.dsh/profiles/web/cordis.patch.yml",
            "- insert:\n    - id: impeccable-design-hook\n      name: impeccable-design-hook\n",
        );
        assert_eq!(patched.mode(), "stop", "patch layer insert");
        let turned_off = UserHookFixture::new("dsh");
        turned_off.put(DSH_BUNDLE, DSH_ENABLED);
        turned_off.put(
            "home/.dsh/profiles/web/cordis.patch.yml",
            "- id: impeccable-design-hook\n  disabled: true\n- id: other-plugin\n  disabled: false\n",
        );
        assert_eq!(turned_off.mode(), "none", "the patch layer switched it off");
        let wrong = UserHookFixture::new("dsh");
        wrong.put(DSH_BUNDLE, r#"{"dsh":{"profile":{"bundles":["some-other-plugin"]}}}"#);
        assert_eq!(wrong.mode(), "none", "a different bundle is not coverage");
    }

    #[test]
    fn claude_user_settings_supply_automatic_hook_coverage() {
        let root = std::env::temp_dir().join(format!(
            "impeccable-user-hook-context-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let project = root.join("project");
        let home = root.join("home");
        std::fs::create_dir_all(project.join(".git")).unwrap();
        let launcher = home.join(".claude/skills/impeccable/scripts/impeccable");
        std::fs::create_dir_all(launcher.parent().unwrap()).unwrap();
        std::fs::write(&launcher, "#!/bin/sh\n").unwrap();
        let settings = home.join(".claude/settings.json");
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        std::fs::write(
            settings,
            serde_json::json!({
                "hooks": {
                    "PostToolUse": [{
                        "hooks": [{
                            "type": "command",
                            "command": format!("\"{}\" hook", launcher.to_string_lossy()),
                        }],
                    }],
                },
            })
            .to_string(),
        )
        .unwrap();

        let project = project.to_string_lossy().into_owned();
        let home = home.to_string_lossy().into_owned();
        let ctx = Ctx {
            has_product: false,
            product: None,
            product_path: None,
            has_design: false,
            design: None,
            design_bytes: None,
            design_path: None,
            design_from_account: false,
            context_dir: project.clone(),
            product_context_dir: None,
            design_context_dir: None,
            has_surface_brief: false,
            surface_brief: None,
            surface_brief_path: None,
            surface_brief_reason: "none",
            surface_brief_candidates: vec![],
            has_visual_implementation: false,
            platform: None,
            declared_platform: None,
            inferred_platform: None,
            project_root: project.clone(),
            repo_root: project.clone(),
            is_monorepo: false,
        };
        let provider = Provider {
            id: "claude-code".to_string(),
            command_prefix: "/".to_string(),
            command: "/impeccable".to_string(),
            skill_dir: None,
            is_openai_plugin: false,
            self_cmd: "impeccable".to_string(),
            self_raw: "impeccable".to_string(),
        };
        let mut env = Env::new();
        env.insert("HOME".to_string(), home.clone());
        env.insert("USERPROFILE".to_string(), home);

        assert_eq!(automatic_hook_mode(&ctx, &project, &env, &provider), "stop");
        let _ = std::fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod worktree_hook_tests {
    use super::*;

    #[test]
    fn nested_linked_worktree_finds_the_checkouts_hook_manifest() {
        let base = std::env::temp_dir().join(format!("impeccable-wt-hook-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let tmp = base.to_string_lossy().into_owned();
        let at = |parts: &[&str]| jsp::join(&[&[tmp.as_str()], parts].concat());
        let put = |path: String, body: &str| {
            std::fs::create_dir_all(jsp::dirname(&path)).unwrap();
            std::fs::write(path, body).unwrap();
        };
        let settings = r#"{"hooks":{"PostToolUse":[{"matcher":"Edit|Write","hooks":[{"type":"command","command":"\"${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/impeccable\" hook"}]}]}}"#;
        put(at(&["main", ".claude", "settings.json"]), settings);
        put(at(&["main", ".git", "worktrees", "demo", "commondir"]), "../..\n");
        put(at(&["main", ".git", "worktrees", "ext", "commondir"]), "../..\n");
        put(at(&["main", ".git", "worktrees", "other", "commondir"]), "../..\n");
        put(at(&["main", ".claude", "worktrees", "demo", ".git"]), &format!("gitdir: {}\n", at(&["main", ".git", "worktrees", "demo"])));
        put(at(&["ext", ".git"]), &format!("gitdir: {}\n", at(&["main", ".git", "worktrees", "ext"])));
        // A worktree inside an unrelated repo must not borrow that repo's manifest.
        put(at(&["other", ".claude", "settings.json"]), settings);
        std::fs::create_dir_all(at(&["other", ".git"])).unwrap();
        put(at(&["other", "wt", ".git"]), &format!("gitdir: {}\n", at(&["main", ".git", "worktrees", "other"])));
        std::fs::create_dir_all(at(&["main", ".git", "modules", "sub"])).unwrap();
        put(at(&["main", "sub", ".git"]), "gitdir: ../.git/modules/sub\n");

        let env = Env::from([
            ("HOME".to_string(), tmp.clone()),
            ("USERPROFILE".to_string(), tmp.clone()),
            ("IMPECCABLE_PROVIDER_ID".to_string(), "claude-code".to_string()),
        ]);
        let provider = crate::provider::detect(&env, &tmp);
        let mode = |dir: String| {
            let ctx = load_context(&dir, &TargetOptions::default(), &env);
            automatic_hook_mode(&ctx, &dir, &env, &provider)
        };
        assert_eq!(mode(at(&["main", ".claude", "worktrees", "demo"])), "stop");
        assert_eq!(mode(at(&["ext"])), "none");
        assert_eq!(mode(at(&["main", "sub"])), "none");
        assert_eq!(mode(at(&["other", "wt"])), "none");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn cursor_post_edit_and_unmigrated_gate_both_count_as_per_edit_coverage() {
        let base = std::env::temp_dir().join(format!("impeccable-cursor-hook-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let tmp = base.to_string_lossy().into_owned();
        let project = jsp::join(&[&tmp, "proj"]);
        std::fs::create_dir_all(jsp::join(&[&project, ".git"])).unwrap();
        let manifest = jsp::join(&[&project, ".cursor", "hooks.json"]);
        std::fs::create_dir_all(jsp::dirname(&manifest)).unwrap();
        let env = Env::from([
            ("HOME".to_string(), tmp.clone()),
            ("USERPROFILE".to_string(), tmp.clone()),
            ("IMPECCABLE_PROVIDER_ID".to_string(), "cursor".to_string()),
        ]);
        let provider = crate::provider::detect(&env, &project);
        assert_eq!(provider.id, "cursor");
        let mode = || {
            let ctx = load_context(&project, &TargetOptions::default(), &env);
            automatic_hook_mode(&ctx, &project, &env, &provider)
        };
        assert_eq!(mode(), "none");
        // Post-edit only: Cursor has no Stop deep pass wired (#1061).
        std::fs::write(&manifest, r#"{"version":1,"hooks":{"postToolUse":[{"command":"\".cursor/skills/impeccable/scripts/impeccable\" hook","matcher":"^Write$","timeout":5}]}}"#).unwrap();
        assert_eq!(mode(), "per-edit");
        // The retired gate still runs until the manifest is migrated.
        std::fs::write(&manifest, r#"{"version":1,"hooks":{"preToolUse":[{"command":"\".cursor/skills/impeccable/scripts/impeccable\" hook-before-edit","timeout":5}]}}"#).unwrap();
        assert_eq!(mode(), "per-edit");
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod hook_not_installed_tests {
    use super::check_hook_not_installed;
    use crate::context::load_context;
    use crate::staleness::Finding;
    use crate::target_args::TargetOptions;
    use crate::util::Env;
    use std::path::PathBuf;

    const LAUNCHER_HOOK: &str = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"\"/skills/impeccable/scripts/impeccable\" hook"}]}]}}"#;
    const LEGACY_HOOK: &str = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"node \"/skills/impeccable/scripts/hook.mjs\""}]}]}}"#;
    const CURSOR_GATE: &str = r#"{"hooks":{"preToolUse":[{"command":"\"/skills/impeccable/scripts/impeccable\" hook-before-edit"}]}}"#;

    struct Fixture {
        root: PathBuf,
        project: String,
        env: Env,
    }

    impl Fixture {
        fn new(provider: &str) -> Self {
            // A counter, not the clock: tests run in parallel and two that
            // start in the same tick would share a root.
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "impeccable-hook-not-installed-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&root);
            let project = root.join("project");
            let home = root.join("home");
            std::fs::create_dir_all(project.join(".git")).unwrap();
            std::fs::create_dir_all(&home).unwrap();
            let env = Env::from([
                ("HOME".to_string(), home.to_string_lossy().into_owned()),
                ("USERPROFILE".to_string(), home.to_string_lossy().into_owned()),
                ("IMPECCABLE_PROVIDER_ID".to_string(), provider.to_string()),
            ]);
            Self { root, project: project.to_string_lossy().into_owned(), env }
        }

        fn put(&self, path: &str, body: &str) {
            let path = self.root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body).unwrap();
        }

        fn findings(&self) -> Vec<Finding> {
            let ctx = load_context(&self.project, &TargetOptions::default(), &self.env);
            let provider = crate::provider::detect(&self.env, &self.project);
            check_hook_not_installed(&ctx, &self.project, &self.env, &provider)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn fires_for_a_hook_surface_with_no_manifest_in_reach() {
        let fixture = Fixture::new("claude-code");
        let found = fixture.findings();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "hook-not-installed");
        assert_eq!(found[0].severity, "route");
        assert_eq!(found[0].path.as_deref(), Some(".claude/settings.local.json"));
        assert!(found[0].fix.contains("`impeccable update`"), "{}", found[0].fix);
    }

    #[test]
    fn names_hooks_on_only_where_that_verb_installs() {
        for (provider, skill, hooks_on) in [
            ("claude-code", "project/.claude/skills/impeccable/SKILL.md", true),
            ("codex", "project/.agents/skills/impeccable/SKILL.md", true),
            ("claude-code", "home/.claude/skills/impeccable/scripts/impeccable", true),
            ("claude-code", "home/.claude/skills/impeccable/SKILL.md", false),
            ("codex", "home/.agents/skills/impeccable/scripts/impeccable", false),
        ] {
            let fixture = Fixture::new(provider);
            fixture.put(skill, "");
            let fix = fixture.findings().remove(0).fix;
            assert_eq!(fix.contains("`impeccable hooks on`"), hooks_on, "{provider} {skill}: {fix}");
            assert_eq!(fix.contains("`impeccable update`"), !hooks_on, "{provider} {skill}: {fix}");
        }
    }

    #[test]
    fn names_the_folder_to_run_hooks_on_from_when_the_skill_sits_above_cwd() {
        let fixture = Fixture::new("claude-code");
        fixture.put("project/.claude/skills/impeccable/SKILL.md", "");
        let nested = fixture.root.join("project").join("web");
        std::fs::create_dir_all(&nested).unwrap();
        let cwd = nested.to_string_lossy().into_owned();
        let ctx = load_context(&cwd, &TargetOptions::default(), &fixture.env);
        let provider = crate::provider::detect(&fixture.env, &cwd);
        let fix = check_hook_not_installed(&ctx, &cwd, &fixture.env, &provider).remove(0).fix;
        assert!(fix.contains("`impeccable hooks on` from `..`, where the skill is installed"), "{fix}");
    }

    #[test]
    fn a_skill_beside_the_caller_is_not_offered_for_another_target() {
        let fixture = Fixture::new("claude-code");
        fixture.put("project/.claude/skills/impeccable/SKILL.md", "");
        fixture.put("other/.git/HEAD", "");
        let options = TargetOptions { target_path: Some(fixture.root.join("other").to_string_lossy().into_owned()), ..Default::default() };
        let fix = || {
            let ctx = load_context(&fixture.project, &options, &fixture.env);
            let provider = crate::provider::detect(&fixture.env, &fixture.project);
            check_hook_not_installed(&ctx, &fixture.project, &fixture.env, &provider).remove(0).fix
        };
        assert!(fix().contains("`impeccable update`"), "{}", fix());
        fixture.put("other/.claude/skills/impeccable/SKILL.md", "");
        // The folder is spelled with the platform's separator.
        let from = format!("`impeccable hooks on` from `..{}other`, where the skill is installed", std::path::MAIN_SEPARATOR);
        assert!(fix().contains(&from), "{}", fix());
    }

    #[test]
    fn a_commented_manifest_still_counts_as_installed() {
        let fixture = Fixture::new("gemini");
        fixture.put("project/.gemini/settings.json", &format!("// my settings\n{LAUNCHER_HOOK}"));
        assert!(fixture.findings().is_empty());
    }

    #[test]
    fn a_manifest_of_either_era_counts_as_installed() {
        for (provider, path, body) in [
            ("claude-code", "project/.claude/settings.local.json", LAUNCHER_HOOK),
            ("claude-code", "project/.claude/settings.json", LEGACY_HOOK),
            ("cursor", "project/.cursor/hooks.json", CURSOR_GATE),
            ("gemini", "project/.gemini/settings.json", LAUNCHER_HOOK),
            ("codex", "home/.codex/hooks.json", LAUNCHER_HOOK),
            ("claude-code", "home/.claude/settings.json", LAUNCHER_HOOK),
        ] {
            let fixture = Fixture::new(provider);
            fixture.put(path, body);
            assert!(fixture.findings().is_empty(), "{provider} {path}");
        }
    }

    #[test]
    fn a_manifest_at_an_enclosing_git_root_counts() {
        let fixture = Fixture::new("claude-code");
        let nested = fixture.root.join("project").join("web");
        std::fs::create_dir_all(&nested).unwrap();
        fixture.put("project/.claude/settings.local.json", LAUNCHER_HOOK);
        let cwd = nested.to_string_lossy().into_owned();
        let ctx = load_context(&cwd, &TargetOptions::default(), &fixture.env);
        let provider = crate::provider::detect(&fixture.env, &cwd);
        assert!(check_hook_not_installed(&ctx, &cwd, &fixture.env, &provider).is_empty());
    }

    #[test]
    fn a_hook_session_in_the_last_week_counts_as_installed() {
        // A plugin or app-bundled hook has no manifest in reach; its cache is the evidence (#1392).
        let day = 24.0 * 60.0 * 60.0 * 1000.0;
        for (age_days, installed) in [(1.0, true), (8.0, false)] {
            let fixture = Fixture::new("codex");
            let at = (crate::util::now_ms() - age_days * day) as u64;
            fixture.put("project/.impeccable/hook.cache.json", &format!(r#"{{"version":1,"sessions":{{"s":{{"updatedAt":{at},"files":{{}}}}}}}}"#));
            assert_eq!(fixture.findings().is_empty(), installed, "{age_days} days");
            let ctx = load_context(&fixture.project, &TargetOptions::default(), &fixture.env);
            let provider = crate::provider::detect(&fixture.env, &fixture.project);
            let mut parts = super::Parts::default();
            super::append_detector_fallback(&mut parts, &ctx, &fixture.project, &fixture.env, &provider);
            assert_eq!(!parts.render().contains("MANUAL_DETECTOR_REQUIRED"), installed, "{age_days} days");
            // A hook turned off since still needs the manual detector.
            fixture.put("project/.impeccable/config.local.json", r#"{"hook":{"enabled":false}}"#);
            let mut parts = super::Parts::default();
            super::append_detector_fallback(&mut parts, &ctx, &fixture.project, &fixture.env, &provider);
            assert!(parts.render().contains("MANUAL_DETECTOR_REQUIRED"), "{age_days} days, disabled");
        }
    }

    fn recent_cache() -> String {
        format!(r#"{{"version":1,"sessions":{{"s":{{"updatedAt":{},"files":{{}}}}}}}}"#, crate::util::now_ms() as u64)
    }

    fn manual_detector_required(fixture: &Fixture, cwd: &str) -> bool {
        let ctx = load_context(cwd, &TargetOptions::default(), &fixture.env);
        let provider = crate::provider::detect(&fixture.env, cwd);
        let mut parts = super::Parts::default();
        super::append_detector_fallback(&mut parts, &ctx, cwd, &fixture.env, &provider);
        parts.render().contains("MANUAL_DETECTOR_REQUIRED")
    }

    #[test]
    fn a_plugin_install_counts_its_recent_cache() {
        let fixture = Fixture::new("source");
        assert!(manual_detector_required(&fixture, &fixture.project));
        fixture.put("project/.impeccable/hook.cache.json", &recent_cache());
        assert!(!manual_detector_required(&fixture, &fixture.project));
    }

    #[test]
    fn enabled_claude_plugin_is_recognized_before_first_edit_and_respects_overrides() {
        let mut fixture = Fixture::new("source");
        let plugin_root = fixture.root.join("plugin-cache").join("impeccable").join("4.13.8");
        let plugin_skill = plugin_root.join("skills").join("impeccable");
        std::fs::create_dir_all(plugin_skill.join("reference")).unwrap();
        std::fs::write(plugin_skill.join("reference/ios.md"), "").unwrap();
        std::fs::create_dir_all(plugin_root.join("hooks")).unwrap();
        std::fs::write(
            plugin_root.join("hooks/hooks.json"),
            r#"{"hooks":{"PostToolUse":[{"matcher":"Edit|Write","hooks":[{"type":"command","command":"sh \"${CLAUDE_PLUGIN_ROOT}/skills/impeccable/scripts/impeccable\" hook"}]}]}}"#,
        ).unwrap();
        fixture.env.insert("IMPECCABLE_SKILL_DIR".into(), plugin_skill.to_string_lossy().into_owned());
        fixture.env.remove("IMPECCABLE_PROVIDER_ID");

        // Enabled plugin with hooks/hooks.json but missing launcher must still require the manual detector.
        fixture.put("project/.claude/settings.json", r#"{"enabledPlugins":{"impeccable@impeccable":true}}"#);
        assert!(manual_detector_required(&fixture, &fixture.project));

        // Adding the launcher makes the enabled plugin active immediately (no hook.cache.json yet).
        std::fs::create_dir_all(plugin_skill.join("scripts")).unwrap();
        std::fs::write(plugin_skill.join("scripts/impeccable"), "#!/bin/sh\n").unwrap();
        assert!(!manual_detector_required(&fixture, &fixture.project));

        // Plugin files + launcher on disk without enabledPlugins still require the manual detector.
        std::fs::remove_file(fixture.root.join("project/.claude/settings.json")).unwrap();
        assert!(manual_detector_required(&fixture, &fixture.project));

        // Re-enabling in project .claude/settings.json recognizes the plugin immediately (no hook.cache.json yet).
        fixture.put("project/.claude/settings.json", r#"{"enabledPlugins":{"impeccable@impeccable":true}}"#);
        assert!(!manual_detector_required(&fixture, &fixture.project));

        // Also recognized from a monorepo workspace target walking up to the enclosing repo root.
        fixture.put("project/packages/web/package.json", r#"{"name":"web"}"#);
        let options = TargetOptions { target_path: Some("packages/web".to_string()) };
        let ctx = load_context(&fixture.project, &options, &fixture.env);
        let provider = crate::provider::detect(&fixture.env, &fixture.project);
        let mut parts = super::Parts::default();
        super::append_detector_fallback(&mut parts, &ctx, &fixture.project, &fixture.env, &provider);
        let rendered = parts.render();
        assert!(!rendered.contains("MANUAL_DETECTOR_REQUIRED"), "{rendered}");

        // Project settings.local.json disabling the plugin overrides settings.json.
        fixture.put("project/.claude/settings.local.json", r#"{"enabledPlugins":{"impeccable@impeccable":false}}"#);
        assert!(manual_detector_required(&fixture, &fixture.project));

        // Removing the local override restores recognition; disableAllHooks turns it off again.
        std::fs::remove_file(fixture.root.join("project/.claude/settings.local.json")).unwrap();
        assert!(!manual_detector_required(&fixture, &fixture.project));
        fixture.put("project/.claude/settings.local.json", r#"{"disableAllHooks":true}"#);
        assert!(manual_detector_required(&fixture, &fixture.project));

        // User-level enabledPlugins + installed_plugins.json works even without IMPECCABLE_SKILL_DIR.
        std::fs::remove_file(fixture.root.join("project/.claude/settings.json")).unwrap();
        std::fs::remove_file(fixture.root.join("project/.claude/settings.local.json")).unwrap();
        fixture.env.remove("IMPECCABLE_SKILL_DIR");
        fixture.env.insert("IMPECCABLE_PROVIDER_ID".into(), "claude-code".into());
        fixture.put("home/.claude/settings.json", r#"{"enabledPlugins":{"impeccable@impeccable":true}}"#);
        fixture.put(
            "home/.claude/plugins/installed_plugins.json",
            &serde_json::json!({
                "version": 2,
                "plugins": {
                    "impeccable@impeccable": [{
                        "scope": "user",
                        "installPath": plugin_root.to_string_lossy()
                    }]
                }
            }).to_string(),
        );
        assert!(!manual_detector_required(&fixture, &fixture.project));
        assert!(fixture.findings().is_empty(), "claude-code doctor must not report hook-not-installed when plugin is active");

        // Project hook.enabled=false still forces MANUAL_DETECTOR_REQUIRED.
        fixture.put("project/.impeccable/config.local.json", r#"{"hook":{"enabled":false}}"#);
        assert!(manual_detector_required(&fixture, &fixture.project));
    }

    #[test]
    fn a_hook_cache_covers_a_web_target_in_a_native_project() {
        // The hook scans a native project's web code, so its cache covers a web target (#1644).
        let fixture = Fixture::new("source");
        fixture.put("project/PRODUCT.md", "# P\n\n## Platform\nios\n");
        fixture.put("project/.impeccable/hook.cache.json", &recent_cache());
        fixture.put("project/site/index.html", "<p>x</p>");
        let options = TargetOptions { target_path: Some("site/index.html".to_string()) };
        let ctx = load_context(&fixture.project, &options, &fixture.env);
        assert_eq!(ctx.platform.as_deref(), Some("web"));
        let provider = crate::provider::detect(&fixture.env, &fixture.project);
        let mut parts = super::Parts::default();
        super::append_detector_fallback(&mut parts, &ctx, &fixture.project, &fixture.env, &provider);
        assert!(!parts.render().contains("MANUAL_DETECTOR_REQUIRED"));
        // Without the cache the web target still gets the manual detector.
        std::fs::remove_file(fixture.root.join("project/.impeccable/hook.cache.json")).unwrap();
        let mut parts = super::Parts::default();
        super::append_detector_fallback(&mut parts, &ctx, &fixture.project, &fixture.env, &provider);
        assert!(parts.render().contains("MANUAL_DETECTOR_REQUIRED"));
    }

    #[test]
    fn an_enclosing_cache_does_not_cover_a_project_with_the_hook_off() {
        let fixture = Fixture::new("codex");
        fixture.put("project/.impeccable/hook.cache.json", &recent_cache());
        fixture.put("project/web/package.json", r#"{"name":"web"}"#);
        fixture.put("project/web/.impeccable/config.local.json", r#"{"hook":{"enabled":false}}"#);
        let web = fixture.root.join("project").join("web").to_string_lossy().into_owned();
        assert_eq!(load_context(&web, &TargetOptions::default(), &fixture.env).project_root, web);
        assert!(manual_detector_required(&fixture, &web));
    }

    #[test]
    fn silent_when_the_hook_is_off_or_declined() {
        for config in [r#"{"hook":{"enabled":false}}"#, r#"{"hook":{"consent":"declined"}}"#] {
            let fixture = Fixture::new("claude-code");
            fixture.put("project/.impeccable/config.local.json", config);
            assert!(fixture.findings().is_empty(), "{config}");
        }
        let mut fixture = Fixture::new("claude-code");
        fixture.env.insert("IMPECCABLE_HOOK_DISABLED".to_string(), "1".to_string());
        assert!(fixture.findings().is_empty());
    }

    #[test]
    fn silent_where_there_is_nothing_to_install() {
        // No hook surface for this harness (a plugin or source checkout
        // resolves to `source`), and native projects have no web hook.
        for provider in ["source", "kiro", "hermes", "pi"] {
            assert!(Fixture::new(provider).findings().is_empty(), "{provider}");
        }
        let fixture = Fixture::new("claude-code");
        fixture.put("project/PRODUCT.md", "# App\n\n## Platform\n\nios\n");
        assert!(fixture.findings().is_empty());
    }
}

#[cfg(test)]
mod wiring_fallback_tests {
    #[test]
    fn gemini_does_not_offer_to_repair_unsupported_detector_hooks() {
        let mut parts = super::Parts::default();
        let env = crate::util::Env::from([
            ("IMPECCABLE_PROVIDER_ID".to_string(), "gemini".to_string()),
        ]);
        let provider = crate::provider::detect(&env, "/missing-project");
        let ctx = crate::context::load_context("/missing-project", &crate::target_args::TargetOptions::default(), &env);
        super::append_detector_fallback(&mut parts, &ctx, "/missing-project", &env, &provider);
        let output = parts.render();
        assert!(output.contains("MANUAL_DETECTOR_REQUIRED"));
        assert!(!output.contains("repair with impeccable hooks on"));
    }

    #[cfg(unix)]
    #[test]
    fn a_relative_launcher_is_spelled_absolute_when_run_from_another_dir() {
        let env = crate::util::Env::from([
            ("IMPECCABLE_SELF".to_string(), ".claude/skills/impeccable/scripts/impeccable".to_string()),
        ]);
        let provider = crate::provider::detect(&env, "/repo/apps/b");
        let mut ctx = crate::context::load_context("/repo/apps/b", &crate::target_args::TargetOptions::default(), &env);
        ctx.project_root = "/repo/apps/a".to_string();
        assert_eq!(
            super::changed_detect_command(&ctx, "/repo/apps/b", &provider),
            "`/repo/apps/b/.claude/skills/impeccable/scripts/impeccable detect --json --changed` from `/repo/apps/a`"
        );
        // Run from cwd itself, the command is printed as given.
        ctx.project_root = "/repo/apps/b".to_string();
        assert_eq!(
            super::changed_detect_command(&ctx, "/repo/apps/b", &provider),
            "`.claude/skills/impeccable/scripts/impeccable detect --json --changed`"
        );
        // A bare name resolves on PATH from anywhere.
        let bare = crate::provider::detect(&crate::util::Env::from([("IMPECCABLE_SELF".to_string(), "impeccable".to_string())]), "/repo/apps/b");
        ctx.project_root = "/repo/apps/a".to_string();
        assert_eq!(super::changed_detect_command(&ctx, "/repo/apps/b", &bare), "`impeccable detect --json --changed` from `/repo/apps/a`");
        // A cwd with a space is quoted once it lands in the absolute path.
        let spaced = crate::provider::detect(&env, "/work/My Apps/b");
        ctx.project_root = "/work/My Apps/a".to_string();
        assert_eq!(
            super::changed_detect_command(&ctx, "/work/My Apps/b", &spaced),
            "`'/work/My Apps/b/.claude/skills/impeccable/scripts/impeccable' detect --json --changed` from `/work/My Apps/a`"
        );
    }
}

#[cfg(test)]
mod seeded_world_tests {
    use crate::context::seeded_world;

    #[test]
    fn reads_the_world_line_from_the_frontmatter_only() {
        assert_eq!(seeded_world(Some("---\nname: \"X\"\nworld: \"sd-seedbed-lobes\"\n---\n# X\n")).as_deref(), Some("sd-seedbed-lobes"));
        assert_eq!(seeded_world(Some("---\nworld: kinpaku\n---\n")).as_deref(), Some("kinpaku"));
        // A body line, a missing frontmatter and a value that is not an id never count.
        assert_eq!(seeded_world(Some("---\nname: X\n---\nworld: \"kinpaku\"\n")), None);
        assert_eq!(seeded_world(Some("# X\nworld: \"kinpaku\"\n")), None);
        assert_eq!(seeded_world(Some("---\nworld: \"../etc\"\n---\n")), None);
        assert_eq!(seeded_world(None), None);
    }

    const SEED: &str = "---\nname: \"Seedbed Lobes\"\nworld: \"sd-seedbed-lobes\"\n---\n# Design System: Seedbed Lobes\n\nReference image: https://impeccable.style/worlds/cards/sd-seedbed-lobes.webp\n";
    // A create-next-app globals.css: three custom properties, enough to read as
    // a visual implementation.
    const STARTER_CSS: &str = ":root {\n  --background: #ffffff;\n  --foreground: #171717;\n  --font-mono: ui-monospace;\n}\n\nbody {\n  color: var(--foreground);\n  background: var(--background);\n}\n";

    fn boot(product: bool, starter: bool) -> String {
        boot_with(SEED, product.then_some("# P\n\n<!-- impeccable:product-schema 1 -->\n\n## Positioning\nA starter.\n"), starter)
    }

    fn boot_with(design: &str, product: Option<&str>, starter: bool) -> String {
        let root = std::env::temp_dir().join(format!("impeccable-seeded-starter-{}-{}-{starter}-{}", std::process::id(), product.is_some(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let _ = std::fs::remove_dir_all(&root);
        let project = root.join("project");
        std::fs::create_dir_all(project.join(".git")).unwrap();
        std::fs::create_dir_all(project.join("app")).unwrap();
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::fs::write(project.join("DESIGN.md"), design).unwrap();
        if starter {
            std::fs::write(project.join("app/globals.css"), STARTER_CSS).unwrap();
        }
        if let Some(product) = product {
            std::fs::write(project.join("PRODUCT.md"), product).unwrap();
        }
        assert_eq!(crate::context::has_visual_implementation(&project.to_string_lossy()), starter);
        let home = root.join("home").to_string_lossy().into_owned();
        let mut env = crate::util::Env::new();
        for (k, v) in [("HOME", home.as_str()), ("USERPROFILE", home.as_str()), ("IMPECCABLE_NO_UPDATE_CHECK", "1"), ("IMPECCABLE_NO_STALENESS_CHECK", "1"), ("IMPECCABLE_NO_TELEMETRY", "1")] {
            env.insert(k.to_string(), v.to_string());
        }
        let (mut io, cap) = impeccable_common::Io::captured("", project.clone(), env);
        assert_eq!(super::run(&[], &mut io), 0);
        let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        out
    }

    #[test]
    fn a_seeded_world_outranks_starter_css() {
        // Catches: a scaffold's globals.css silencing SEEDED_WORLD, so the boot
        // reads boilerplate as the incumbent world and a roll replaces the world
        // the person just chose.
        for product in [false, true] {
            let out = boot(product, true);
            assert!(out.contains("SEEDED_WORLD: DESIGN.md names the catalog world `sd-seedbed-lobes`"), "product={product}: {out}");
            assert!(out.contains("Never roll, re-pick, or replace it on your own initiative"), "product={product}: {out}");
            assert!(!out.contains("no code carries it yet"), "product={product}: {out}");
            // The no-PRODUCT.md boot must not also call the starter CSS the incumbent authority.
            assert!(!out.contains("code and assets are incumbent design authority"), "product={product}: {out}");
        }
    }

    #[test]
    fn a_long_first_product_section_is_cut_within_the_budget() {
        // Catches a PRODUCT.md whose opening section is itself huge pushing the directives past output limits.
        let product = format!("# Big\n\n## Platform\n\n{}\n## Users\n\nsomeone\n", "A long line of product prose.\n".repeat(1000));
        let out = boot_with(SEED, Some(&product), false);
        let part = out.split("# PRODUCT.md (sections; full file: PRODUCT.md)").nth(1).unwrap().split("\n---\n").next().unwrap();
        assert!(part.contains("(cut here; the rest is in the full file)"), "{part}");
        assert!(part.len() < super::MAP_BUDGET * 2 + 300, "{}", part.len());
    }

    #[test]
    fn a_long_design_md_arrives_as_its_map_and_a_short_one_as_written() {
        let long = include_str!("../../../demos/landing-demo/DESIGN.md");
        let product = include_str!("../../../demos/landing-demo/PRODUCT.md");
        let out = boot_with(long, Some(product), false);
        assert!(out.contains("# DESIGN.md (map; full file: DESIGN.md)\n\nName: Lumina\n"), "{out}");
        // Whole sections up to the budget, the anti-references always among them.
        assert!(out.contains("# PRODUCT.md (sections; full file: PRODUCT.md)\n\n# Lumina\n\n## Register\n\nbrand\n"), "{out}");
        assert!(out.contains("## Anti-references\n"), "{out}");
        assert!(!out.contains("DOCUMENT_NOT_INLINED"), "{out}");
        assert!(!out.contains("Accessibility & Inclusion\n\nWCAG"), "{out}");
        let out = boot_with(SEED, None, false);
        assert!(out.contains(&format!("# DESIGN.md\n\n{}\n\n---", SEED.trim())), "{out}");
    }

    #[test]
    fn explicit_redesign_or_different_world_overrides_the_seed() {
        for product in [false, true] {
            for starter in [false, true] {
                let out = boot(product, starter);
                assert!(out.contains("an explicit request from the person for a redesign or a different world overrides this"), "{out}");
                assert!(out.contains("follow the redesign flow in reference/new-work.md"), "{out}");
            }
        }
    }
}

#[cfg(test)]
mod update_check_tests {
    use super::*;

    // Catches `context` saying anything about usage data, recording an answer
    // nobody gave, or letting a telemetry opt-out turn off the update check:
    // the question belongs to World Builder (`concept_seed`) and opting out costs nothing.
    #[test]
    fn context_checks_for_updates_unanswered_and_never_asks_or_records() {
        let tmp = std::env::temp_dir().join(format!("impeccable-update-off-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join(".git")).unwrap();
        std::fs::create_dir_all(tmp.join("apps/web/.impeccable")).unwrap();
        std::fs::write(tmp.join("SKILL.md"), "---\nversion: 1.0.0\n---\n").unwrap();
        let cache = tmp.join("update-check.json").to_string_lossy().into_owned();
        let boot = || {
            // Seeded afresh: an announced version is not announced again for a while.
            std::fs::write(&cache, format!(r#"{{"lastCheck":{},"latestVersion":"99.0.0"}}"#, now_ms() as i64)).unwrap();
            let t = tmp.to_string_lossy().into_owned();
            // Windows reads the home from USERPROFILE: without it the test would read the real profile.
            let env = Env::from([("HOME".to_string(), t.clone()), ("USERPROFILE".to_string(), t.clone()), ("IMPECCABLE_SKILL_DIR".to_string(), t), ("IMPECCABLE_UPDATE_CACHE".to_string(), cache.clone()), ("IMPECCABLE_NO_STALENESS_CHECK".to_string(), "1".to_string())]);
            let (mut io, cap) = impeccable_common::Io::captured("", tmp.clone(), env);
            assert_eq!(super::run(&["--target".to_string(), "apps/web".to_string()], &mut io), 0);
            let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
            let err = String::from_utf8(cap.stderr.borrow().clone()).unwrap();
            let quiet = err.is_empty() && !out.contains("TELEMETRY_NOTICE") && !out.contains(crate::usage_question::QUESTION) && !out.contains("impeccable.style/privacy");
            (out.contains("UPDATE_AVAILABLE"), quiet)
        };
        let user_config = tmp.join(".impeccable/config.json");
        let project = tmp.join("apps/web/.impeccable/config.json");
        std::fs::write(&project, r#"{"telemetry": false}"#).unwrap();
        assert_eq!(boot(), (true, true), "opting out keeps the update check and stays quiet");
        assert!(!user_config.exists(), "context records no answer");
        std::fs::remove_file(&project).unwrap();
        // Unanswered: the update check runs, twice over, and nothing is asked or recorded.
        for _ in 0..2 {
            assert_eq!(boot(), (true, true));
            assert!(!user_config.exists(), "context records no answer");
        }
        std::fs::create_dir_all(tmp.join(".impeccable")).unwrap();
        for config in [r#"{"telemetry": true}"#, r#"{"telemetry": false}"#] {
            std::fs::write(&user_config, config).unwrap();
            assert_eq!(boot(), (true, true), "{config}");
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    // A quiet promotion (REN-2843): /api/version names the quiet version, and the
    // engine skips UPDATE_AVAILABLE for exactly that version without marking it
    // notified. The next answer replaces the mark, so a notifying promote of the
    // same version announces, and a pointer without the field is unchanged.
    #[test]
    fn a_quiet_version_is_not_announced_until_a_notifying_promote() {
        let tmp = std::env::temp_dir().join(format!("impeccable-update-quiet-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join(".git")).unwrap();
        std::fs::write(tmp.join("SKILL.md"), "---\nversion: 4.14.0\n---\n").unwrap();
        std::fs::create_dir_all(tmp.join(".impeccable")).unwrap();
        std::fs::write(tmp.join(".impeccable/config.json"), r#"{"telemetry": true}"#).unwrap();
        let cache = tmp.join("update-check.json");
        let boot = |host: &str| {
            // Each call checks afresh, as a new day would.
            let _ = std::fs::write(&cache, std::fs::read_to_string(&cache).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|mut v| {
                v["lastCheck"] = Value::from(0);
                v.to_string()
            }).unwrap_or_else(|| "{}".to_string()));
            let t = tmp.to_string_lossy().into_owned();
            let env = Env::from([
                ("HOME".to_string(), t.clone()),
                ("USERPROFILE".to_string(), t.clone()),
                ("IMPECCABLE_SKILL_DIR".to_string(), t),
                ("IMPECCABLE_UPDATE_CACHE".to_string(), cache.to_string_lossy().into_owned()),
                ("IMPECCABLE_UPDATE_HOST".to_string(), host.to_string()),
                ("IMPECCABLE_NO_STALENESS_CHECK".to_string(), "1".to_string()),
            ]);
            let (mut io, cap) = impeccable_common::Io::captured("", tmp.clone(), env);
            assert_eq!(super::run(&[], &mut io), 0);
            let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
            out
        };
        let read = || -> Value { serde_json::from_str(&std::fs::read_to_string(&cache).unwrap()).unwrap() };

        let quiet = version_server(r#"{"skills":"4.15.0","quiet":"4.15.0"}"#);
        assert!(!boot(&quiet).contains("UPDATE_AVAILABLE"), "a quiet version is not announced");
        assert_eq!(read()["quietVersion"], "4.15.0");
        assert!(read().get("notifiedVersion").is_none(), "and not marked notified");

        let loud = version_server(r#"{"skills":"4.15.0"}"#);
        assert!(boot(&loud).contains("installed v4.14.0, latest v4.15.0"), "a notifying promote of it announces");
        assert!(read().get("quietVersion").is_none(), "the field's absence clears the mark");

        let _ = std::fs::remove_file(&cache);
        let other = version_server(r#"{"skills":"4.16.0","quiet":"4.15.0"}"#);
        assert!(boot(&other).contains("latest v4.16.0"), "quiet names one version, not the channel");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Serves `body` as `/api/version` to every request until the test ends.
    fn version_server(body: &'static str) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            }
        });
        format!("http://{addr}")
    }

    // A stable install is never told about a beta and a beta install is. The beta
    // install keeps its own cache file, so the stable file (shared with engines
    // that predate channels) never holds a beta key, and the `@beta` command is
    // named only when the version came from a real beta pointer.
    #[test]
    fn beta_channel_has_its_own_cache_and_stable_never_sees_a_beta() {
        let tmp = std::env::temp_dir().join(format!("impeccable-update-beta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join(".git")).unwrap();
        std::fs::write(tmp.join("SKILL.md"), "---\nversion: 4.14.0\n---\n").unwrap();
        std::fs::create_dir_all(tmp.join(".impeccable")).unwrap();
        std::fs::write(tmp.join(".impeccable/config.json"), r#"{"telemetry": true}"#).unwrap();
        let stable_cache = tmp.join("update-check.json");
        let beta_cache = tmp.join("update-check-beta.json");
        let boot = |channel: Option<&str>, host: &str| {
            let t = tmp.to_string_lossy().into_owned();
            let mut env = Env::from([
                ("HOME".to_string(), t.clone()),
                ("USERPROFILE".to_string(), t.clone()),
                ("IMPECCABLE_SKILL_DIR".to_string(), t),
                ("IMPECCABLE_UPDATE_CACHE".to_string(), stable_cache.to_string_lossy().into_owned()),
                ("IMPECCABLE_UPDATE_HOST".to_string(), host.to_string()),
                ("IMPECCABLE_NO_STALENESS_CHECK".to_string(), "1".to_string()),
            ]);
            if let Some(c) = channel {
                env.insert("IMPECCABLE_CHANNEL".to_string(), c.to_string());
            }
            let (mut io, cap) = impeccable_common::Io::captured("", tmp.clone(), env);
            assert_eq!(super::run(&[], &mut io), 0);
            let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
            out
        };
        let read = |p: &std::path::Path| -> Value { serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap() };

        let host = version_server(r#"{"skills":"4.14.0","beta":"4.14.2"}"#);
        assert!(!boot(None, &host).contains("UPDATE_AVAILABLE"), "stable is not told about a beta");
        let out = boot(Some("beta"), &host);
        assert!(out.contains("installed v4.14.0, latest v4.14.2"), "{out}");
        // npm's latest shim may predate channels and fetch stable, so beta names the beta shim.
        assert!(out.contains("It runs `npx impeccable@beta update --yes`"), "{out}");
        let stable = read(&stable_cache);
        assert_eq!(stable["latestVersion"], "4.14.0");
        assert!(stable.get("latestBeta").is_none() && stable.get("viaBeta").is_none(), "{stable}");
        assert_eq!(read(&beta_cache)["latestVersion"], "4.14.2");
        assert_eq!(read(&beta_cache)["viaBeta"], true);

        // No beta pointer yet: beta falls back to stable and names the plain command.
        std::fs::remove_file(&beta_cache).unwrap();
        std::fs::write(tmp.join("SKILL.md"), "---\nversion: 4.13.0\n---\n").unwrap();
        let host = version_server(r#"{"skills":"4.14.0"}"#);
        let out = boot(Some("beta"), &host);
        assert!(out.contains("latest v4.14.0") && out.contains("It runs `npx impeccable update --yes`"), "{out}");
        assert_eq!(read(&beta_cache)["viaBeta"], false);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_directive_includes_detected_scope_yes_and_rewrite_disclosure() {
        let tmp = std::env::temp_dir().join(format!("impeccable-update-scope-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let home = tmp.join("home");
        let repo = tmp.join("repo");
        let sub = repo.join("apps/web");
        let user_skill = home.join(".claude/skills/impeccable");
        let agy_skill = home.join(".gemini/config/skills/impeccable");
        let opencode_skill = home.join(".config/opencode/skills/impeccable");
        let pi_skill = home.join(".pi/agent/skills/impeccable");
        let proj_skill = repo.join(".claude/skills/impeccable");
        for d in [&user_skill, &agy_skill, &opencode_skill, &pi_skill, &proj_skill, &sub] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        for d in [&user_skill, &agy_skill, &opencode_skill, &pi_skill, &proj_skill] {
            std::fs::write(d.join("SKILL.md"), "---\nversion: 4.13.0\n---\n").unwrap();
        }

        let boot_for = |skill_dir: &std::path::Path, cwd: &std::path::Path, cache_name: &str| -> String {
            let cache = tmp.join(cache_name);
            std::fs::write(&cache, r#"{"lastCheck":0,"latestVersion":"4.14.0"}"#).unwrap();
            let h = home.to_string_lossy().into_owned();
            let env = Env::from([
                ("HOME".to_string(), h.clone()),
                ("USERPROFILE".to_string(), h),
                ("IMPECCABLE_SKILL_DIR".to_string(), skill_dir.to_string_lossy().into_owned()),
                ("IMPECCABLE_UPDATE_CACHE".to_string(), cache.to_string_lossy().into_owned()),
                ("IMPECCABLE_UPDATE_HOST".to_string(), "http://127.0.0.1:9".to_string()),
                ("IMPECCABLE_NO_TELEMETRY".to_string(), "1".to_string()),
                ("IMPECCABLE_NO_STALENESS_CHECK".to_string(), "1".to_string()),
            ]);
            let (mut io, cap) = impeccable_common::Io::captured("", cwd.to_path_buf(), env);
            assert_eq!(super::run(&[], &mut io), 0);
            let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
            out
        };

        let user_out = boot_for(&user_skill, &sub, "cache-user.json");
        assert!(user_out.contains("It runs `npx impeccable update --user --yes`"), "{user_out}");
        assert!(user_out.contains("hook manifests for detected harnesses (add `--no-hooks` to skip installing new hooks"), "{user_out}");
        assert!(user_out.contains("with stdin closed (for example `npx impeccable update --user --yes < /dev/null`)"), "{user_out}");

        let agy_out = boot_for(&agy_skill, &sub, "cache-agy.json");
        assert!(agy_out.contains("It runs `npx impeccable update --user --yes`"), "{agy_out}");

        let opencode_out = boot_for(&opencode_skill, &sub, "cache-opencode.json");
        assert!(opencode_out.contains("It runs `npx impeccable update --user --yes`"), "{opencode_out}");

        let pi_out = boot_for(&pi_skill, &sub, "cache-pi.json");
        assert!(pi_out.contains("It runs `npx impeccable update --user --yes`"), "{pi_out}");

        let proj_out = boot_for(&proj_skill, &sub, "cache-proj.json");
        assert!(proj_out.contains("It runs `npx impeccable update --project --yes`"), "{proj_out}");

        let _ = std::fs::remove_dir_all(&tmp);
    }
    // Below the server's World Builder minimum, new design work stops at the top of
    // the boot every session, and concept-seed refuses to roll; at or above it the
    // usual soft note applies. A quiet release does not silence the stop, and the
    // stop never fires when there is nothing newer to install.
    #[test]
    fn below_the_world_builder_minimum_the_boot_stops_and_concept_seed_refuses() {
        let tmp = std::env::temp_dir().join(format!("impeccable-update-required-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let home = tmp.join("home");
        let repo = tmp.join("repo");
        let skill = repo.join(".claude/skills/impeccable");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let set_version = |v: &str| std::fs::write(skill.join("SKILL.md"), format!("---\nversion: {v}\n---\n")).unwrap();
        set_version("4.9.2");
        std::fs::write(repo.join("PRODUCT.md"), "# Product\n\nA bakery.\n").unwrap();
        let cache = tmp.join("update-check.json");
        let env_for = |host: &str, extra: &[(&str, &str)]| {
            let h = home.to_string_lossy().into_owned();
            let mut env = Env::from([
                ("HOME".to_string(), h.clone()),
                ("USERPROFILE".to_string(), h),
                ("IMPECCABLE_SKILL_DIR".to_string(), skill.to_string_lossy().into_owned()),
                ("IMPECCABLE_UPDATE_CACHE".to_string(), cache.to_string_lossy().into_owned()),
                ("IMPECCABLE_UPDATE_HOST".to_string(), host.to_string()),
                ("IMPECCABLE_API_URL".to_string(), "http://127.0.0.1:9".to_string()),
                ("IMPECCABLE_NO_TELEMETRY".to_string(), "1".to_string()),
                ("IMPECCABLE_NO_STALENESS_CHECK".to_string(), "1".to_string()),
            ]);
            for (k, v) in extra {
                env.insert(k.to_string(), v.to_string());
            }
            env
        };
        let boot = |env: &Env| -> String {
            let (mut io, cap) = impeccable_common::Io::captured("", repo.clone(), env.clone());
            assert_eq!(super::run(&[], &mut io), 0);
            let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
            out
        };
        let seed = || -> (i32, String) {
            let env = env_for("http://127.0.0.1:9", &[]);
            let (mut io, cap) = impeccable_common::Io::captured("", repo.clone(), env);
            let code = crate::concept_seed::run(&["--scope".to_string(), "direction".to_string()], &mut io);
            let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
            (code, out)
        };
        let write_cache = |json: String| std::fs::write(&cache, json).unwrap();
        let now = now_ms() as i64;

        // The server's answer carries the minimum; the cache keeps it.
        let host = version_server(r#"{"skills":"4.13.18","minVersions":{"world-builder":"4.11.0"}}"#);
        write_cache(r#"{"lastCheck":0}"#.to_string());
        let out = boot(&env_for(&host, &[]));
        let read = || serde_json::from_str::<Value>(&std::fs::read_to_string(&cache).unwrap()).unwrap();
        assert_eq!(read()["minVersions"]["world-builder"], "4.11.0");
        assert!(out.starts_with("UPDATE_REQUIRED_FOR_WORLD_BUILDER: Impeccable here is v4.9.2 and the newest is v4.13.18"), "{out}");
        assert!(out.contains("you have 4.9.2, and the newest is 4.13.18"), "{out}");
        assert!(out.contains("run `npx impeccable update --project --yes` with stdin closed (`< /dev/null` in sh, `< NUL` in Windows cmd"), "{out}");
        assert!(out.contains("Linked skills found"), "{out}");
        assert!(!out.contains("UPDATE_AVAILABLE"), "{out}");
        // Every session, with no quiet period.
        let again = boot(&env_for("http://127.0.0.1:9", &[]));
        assert!(again.starts_with("UPDATE_REQUIRED_FOR_WORLD_BUILDER"), "{again}");
        assert!(read().get("notifiedVersion").is_none(), "the stop sets no quiet period");

        // concept-seed refuses before any roll, and writes nothing.
        let (code, refused) = seed();
        assert_eq!(code, 1, "{refused}");
        assert!(refused.starts_with("UPDATE_REQUIRED_FOR_WORLD_BUILDER: World Builder does not run on Impeccable v4.9.2; the newest is v4.13.18. No roll was made."), "{refused}");
        assert!(refused.contains("you have 4.9.2, and the newest is 4.13.18"), "{refused}");
        assert!(!repo.join(".impeccable/questions/roll.json").exists(), "no roll record");

        // A day-old cache and an unreachable server: the stop holds and the
        // minimum survives, so a cache another tool filled still counts.
        write_cache(r#"{"lastCheck":1,"latestVersion":"4.13.18","minVersions":{"world-builder":"4.11.0"}}"#.to_string());
        assert!(boot(&env_for("http://127.0.0.1:9", &[])).starts_with("UPDATE_REQUIRED_FOR_WORLD_BUILDER"));
        assert_eq!(read()["minVersions"]["world-builder"], "4.11.0");

        // A minimum that is not a version string gates nothing.
        for bad in ["11", "true", r#""""#, r#""not-a-version""#] {
            write_cache(format!(r#"{{"lastCheck":{now},"latestVersion":"4.13.18","minVersions":{{"world-builder":{bad}}}}}"#));
            assert!(!boot(&env_for("http://127.0.0.1:9", &[])).contains("UPDATE_REQUIRED_FOR_WORLD_BUILDER"), "{bad}");
            assert!(super::world_builder_refusal(&env_for("http://127.0.0.1:9", &[]), &repo.to_string_lossy()).is_none(), "{bad}");
        }

        // A quiet release does not silence the stop.
        write_cache(format!(r#"{{"lastCheck":{now},"latestVersion":"4.13.18","quietVersion":"4.13.18","minVersions":{{"world-builder":"4.11.0"}}}}"#));
        assert!(boot(&env_for("http://127.0.0.1:9", &[])).starts_with("UPDATE_REQUIRED_FOR_WORLD_BUILDER"));

        // At the minimum: the soft note, no stop, and concept-seed rolls on.
        set_version("4.11.0");
        write_cache(format!(r#"{{"lastCheck":{now},"latestVersion":"4.13.18","minVersions":{{"world-builder":"4.11.0"}}}}"#));
        let at_min = boot(&env_for("http://127.0.0.1:9", &[]));
        assert!(!at_min.contains("UPDATE_REQUIRED_FOR_WORLD_BUILDER") && at_min.contains("UPDATE_AVAILABLE"), "{at_min}");
        assert!(super::world_builder_refusal(&env_for("http://127.0.0.1:9", &[]), &repo.to_string_lossy()).is_none());

        // No minimum for World Builder (none at all, or only another feature's): no stop.
        set_version("4.9.2");
        for min in ["", r#","minVersions":{}"#, r#","minVersions":{"other-feature":"9.0.0"}"#] {
            write_cache(format!(r#"{{"lastCheck":{now},"latestVersion":"4.13.18"{min}}}"#));
            let out = boot(&env_for("http://127.0.0.1:9", &[]));
            assert!(!out.contains("UPDATE_REQUIRED_FOR_WORLD_BUILDER"), "{min}: {out}");
            assert!(super::world_builder_refusal(&env_for("http://127.0.0.1:9", &[]), &repo.to_string_lossy()).is_none(), "{min}");
        }

        // A later answer without the field clears the minimum.
        let cleared = version_server(r#"{"skills":"4.13.18"}"#);
        write_cache(r#"{"lastCheck":0,"minVersions":{"world-builder":"4.11.0"}}"#.to_string());
        let out = boot(&env_for(&cleared, &[]));
        assert!(read().get("minVersions").is_none() && !out.contains("UPDATE_REQUIRED_FOR_WORLD_BUILDER"), "{out}");

        // Nothing newer to install: no stop, however high the minimum.
        write_cache(format!(r#"{{"lastCheck":{now},"latestVersion":"4.9.2","minVersions":{{"world-builder":"4.11.0"}}}}"#));
        assert!(!boot(&env_for("http://127.0.0.1:9", &[])).contains("UPDATE_REQUIRED_FOR_WORLD_BUILDER"));
        assert!(super::world_builder_refusal(&env_for("http://127.0.0.1:9", &[]), &repo.to_string_lossy()).is_none());

        // Every switch that turns the update check off turns the gate off too.
        write_cache(format!(r#"{{"lastCheck":{now},"latestVersion":"4.13.18","minVersions":{{"world-builder":"4.11.0"}}}}"#));
        for off in [("IMPECCABLE_NO_UPDATE_CHECK", "1"), ("IMPECCABLE_OFFLINE", "1")] {
            let env = env_for("http://127.0.0.1:9", &[off]);
            assert!(!boot(&env).contains("UPDATE_REQUIRED_FOR_WORLD_BUILDER"), "{off:?}");
            assert!(super::world_builder_refusal(&env, &repo.to_string_lossy()).is_none(), "{off:?}");
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

#[cfg(test)]
mod instruments_flag_tests {
    use super::*;

    #[test]
    fn polish_align_flag_prints_instruments_directive_for_env_and_config_on_web_only() {
        let tmp = std::env::temp_dir().join(format!("impeccable-polish-align-flag-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let home = tmp.join("home");
        let repo = tmp.join("repo");
        let project = repo.join("apps/web");
        std::fs::create_dir_all(home.join(".impeccable")).unwrap();
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join(".impeccable")).unwrap();
        std::fs::create_dir_all(project.join(".impeccable")).unwrap();
        std::fs::write(repo.join("package.json"), r#"{"workspaces":["apps/*"]}"#).unwrap();
        std::fs::write(project.join("package.json"), r#"{"name":"web"}"#).unwrap();
        let boot = |extra: &[(&str, &str)]| -> String {
            let h = home.to_string_lossy().into_owned();
            let mut env = Env::from([
                ("HOME".to_string(), h.clone()),
                ("USERPROFILE".to_string(), h),
                ("IMPECCABLE_NO_TELEMETRY".to_string(), "1".to_string()),
                ("IMPECCABLE_NO_STALENESS_CHECK".to_string(), "1".to_string()),
            ]);
            for (k, v) in extra {
                env.insert((*k).to_string(), (*v).to_string());
            }
            let (mut io, cap) = impeccable_common::Io::captured("", repo.clone(), env);
            assert_eq!(super::run(&["--target".to_string(), "apps/web".to_string()], &mut io), 0);
            let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
            out
        };
        let has_line = |s: &str| s.contains("INSTRUMENTS: measure align available; polish runs it.");

        // 1. Default on across separate home, repo, and child project dirs.
        let base = boot(&[]);
        assert!(base.contains("apps/web") || base.contains(r"apps\\web"), "expected child projectRoot in {base}");
        assert!(has_line(&base), "expected INSTRUMENTS on by default: {base}");

        // 2. All supported env truthy spellings enable it on web; falsy spellings disable it.
        for truthy in ["1", "true", "TRUE", "yes", "on"] {
            let out = boot(&[("IMPECCABLE_POLISH_ALIGN", truthy)]);
            assert!(has_line(&out), "expected INSTRUMENTS for env={truthy:?}: {out}");
        }

        // 3. Separate user config (~/.impeccable/config.json) turns it off or on when repo & project are unset.
        let home_cfg = home.join(".impeccable/config.json");
        let repo_cfg = repo.join(".impeccable/config.json");
        let proj_cfg = project.join(".impeccable/config.json");
        let proj_local = project.join(".impeccable/config.local.json");
        std::fs::write(&home_cfg, r#"{"polishAlign": false}"#).unwrap();
        assert!(!boot(&[]).contains("INSTRUMENTS:"), "user config false should turn INSTRUMENTS off");
        std::fs::write(&home_cfg, r#"{"polishAlign": true}"#).unwrap();
        assert!(has_line(&boot(&[])), "user-only config should enable INSTRUMENTS");

        // 4. Repo config overrides user config; child project config overrides both.
        std::fs::write(&repo_cfg, r#"{"polishAlign": false}"#).unwrap();
        let out = boot(&[]);
        assert!(!out.contains("INSTRUMENTS:"), "repo false should override user true: {out}");
        std::fs::write(&repo_cfg, r#"{"polishAlign": true}"#).unwrap();
        assert!(has_line(&boot(&[])), "repo true should enable INSTRUMENTS");
        std::fs::write(&proj_cfg, r#"{"polishAlign": false}"#).unwrap();
        assert!(!boot(&[]).contains("INSTRUMENTS:"), "project false should override repo/user true");
        assert!(
            crate::staleness::check_config(&project.to_string_lossy(), Some(&repo.to_string_lossy())).is_empty(),
            "polishAlign must be recognized by config staleness checks"
        );

        // 5. Project config.local.json overrides project config.json.
        std::fs::write(&proj_local, r#"{"polishAlign": true}"#).unwrap();
        assert!(has_line(&boot(&[])), "project config.local.json true should override project config.json false");

        // 6. Env falsy spellings override config; unrecognized env falls back to config.
        for falsy in ["0", "false", "FALSE", "no", "off"] {
            assert!(
                !boot(&[("IMPECCABLE_POLISH_ALIGN", falsy)]).contains("INSTRUMENTS:"),
                "env={falsy:?} should override config true"
            );
        }
        assert!(
            has_line(&boot(&[("IMPECCABLE_POLISH_ALIGN", "maybe")])),
            "unrecognized env spelling should fall back to config"
        );
        std::fs::remove_file(&proj_local).unwrap();

        // 7. Native platform stays silent even with flag on.
        std::fs::write(project.join("PRODUCT.md"), "# Native App\n\n## Platform\n\nios\n").unwrap();
        assert!(!boot(&[("IMPECCABLE_POLISH_ALIGN", "1")]).contains("INSTRUMENTS:"));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}

#[cfg(test)]
mod boot_directive_budget_tests {
    use super::*;

    fn boot_in(dir: &std::path::Path, args: &[&str], extra_env: &[(&str, &str)]) -> String {
        let mut env = Env::from([
            ("HOME".to_string(), dir.join("home").to_string_lossy().into_owned()),
            ("IMPECCABLE_TELEMETRY".to_string(), "0".to_string()),
        ]);
        for (k, v) in extra_env {
            env.insert((*k).to_string(), (*v).to_string());
        }
        let (mut io, cap) = Io::captured("", dir.to_path_buf(), env);
        let arg_vec: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        assert_eq!(run(&arg_vec, &mut io), 0);
        let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
        out
    }

    #[test]
    fn context_boot_omits_image_tools_and_build_path_essay_and_gates_by_command() {
        let tmp = std::env::temp_dir().join(format!("impeccable-boot-budget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join(".impeccable")).unwrap();
        std::fs::write(tmp.join(".impeccable/config.json"), r#"{"updateCheck":false,"buildPath":"code"}"#).unwrap();
        std::fs::write(tmp.join("PRODUCT.md"), "# App\n\n## Platform\nweb\n").unwrap();
        std::fs::write(tmp.join("DESIGN.md"), "# Design\n").unwrap();

        let default_out = boot_in(&tmp, &[], &[("OPENAI_API_KEY", "sk-test")]);
        assert!(!default_out.contains("IMAGE_TOOLS:"), "IMAGE_TOOLS should not print at boot: {default_out}");
        assert!(!default_out.contains("BUILD_PATH_DEFAULT:"), "BUILD_PATH_DEFAULT essay should not print at boot: {default_out}");
        assert!(default_out.contains(r#""buildPath":"code (.impeccable/config.json)""#), "RESOLVED_CONTEXT should carry compact buildPath: {default_out}");
        assert!(default_out.contains("IMAGE_GEN_AVAILABLE: Prefer a harness-native image tool whenever one exists."), "{default_out}");
        assert!(default_out.contains("Visualizing a direction before building it measurably strengthens the result."), "{default_out}");
        assert!(!default_out.contains("AUTONOMY_DIRECTIVE_CHECK:"), "AUTONOMY_DIRECTIVE_CHECK must not be emitted: {default_out}");
        assert!(!default_out.contains("SUBAGENT_AUTHORIZATION:"), "SUBAGENT_AUTHORIZATION must not be emitted: {default_out}");
        assert!(
            !default_out.to_ascii_lowercase().contains("ignore harness")
                && !default_out.to_ascii_lowercase().contains("without re-asking"),
            "context must never tell models to ignore harness defaults or bypass consent: {default_out}"
        );

        // Non-image commands drop IMAGE_GEN_AVAILABLE and never emit removed directives.
        let polish_out = boot_in(&tmp, &["--command", "polish"], &[("OPENAI_API_KEY", "sk-test")]);
        assert!(!polish_out.contains("IMAGE_GEN_AVAILABLE:"), "{polish_out}");
        assert!(!polish_out.contains("AUTONOMY_DIRECTIVE_CHECK:"), "{polish_out}");
        assert!(!polish_out.contains("SUBAGENT_AUTHORIZATION:"), "{polish_out}");

        for cmd in ["init", "teach", "shape", "overdrive", "critique", "visualize", "document", "bolder", "quieter", "distill", "extract"] {
            let out = boot_in(&tmp, &["--command", cmd], &[]);
            assert!(!out.contains("AUTONOMY_DIRECTIVE_CHECK:"), "--command {cmd} must not emit AUTONOMY_DIRECTIVE_CHECK: {out}");
            assert!(!out.contains("SUBAGENT_AUTHORIZATION:"), "--command {cmd} must not emit SUBAGENT_AUTHORIZATION: {out}");
        }

        // Critique drops IMAGE_GEN_AVAILABLE.
        let critique_out = boot_in(&tmp, &["--command", "critique"], &[("OPENAI_API_KEY", "sk-test")]);
        assert!(!critique_out.contains("IMAGE_GEN_AVAILABLE:"), "{critique_out}");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn probe_image_tools_checks_path_in_process() {
        let tmp = std::env::temp_dir().join(format!("impeccable-probe-tools-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let empty_env = Env::from([("PATH".to_string(), tmp.to_string_lossy().into_owned())]);
        assert!(probe_image_tools(&empty_env).is_empty());

        let fake = tmp.join(if cfg!(windows) { "cwebp.exe" } else { "cwebp" });
        std::fs::write(&fake, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&fake).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&fake, perms).unwrap();
        }
        assert_eq!(probe_image_tools(&empty_env), vec!["cwebp"]);

        assert!(path_search_dirs(std::ffi::OsStr::new("")).is_empty());
        #[cfg(unix)]
        {
            assert_eq!(
                path_search_dirs(std::ffi::OsStr::new(":/usr/bin::/bin:")),
                vec![
                    std::path::PathBuf::from("."),
                    std::path::PathBuf::from("/usr/bin"),
                    std::path::PathBuf::from("."),
                    std::path::PathBuf::from("/bin"),
                    std::path::PathBuf::from("."),
                ]
            );
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn openai_plugin_context_offers_local_hooks_once_and_degrades_cleanly_on_web() {
        let tmp = std::env::temp_dir().join(format!("imp-openai-ctx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let plugin_root = tmp.join("plugin-cache/impeccable/4.13.7");
        let skill_dir = plugin_root.join("skills/impeccable");
        let project = tmp.join("project");
        let codex_home = tmp.join("codex-home");
        let imp_home = tmp.join("imp-home");
        let bin_dir = tmp.join("bin");
        std::fs::create_dir_all(plugin_root.join(".codex-plugin")).unwrap();
        std::fs::create_dir_all(skill_dir.join("reference")).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(codex_home.join("plugins")).unwrap();
        std::fs::create_dir_all(&bin_dir).unwrap();
        std::fs::write(plugin_root.join(".codex-plugin/plugin.json"), r#"{"name":"impeccable","skills":"./skills/"}"#).unwrap();
        std::fs::write(skill_dir.join("SKILL.md"), "---\nname: impeccable\nmetadata:\n  version: 4.13.7\n---\n").unwrap();
        std::fs::write(skill_dir.join("reference/ios.md"), "# ios\n").unwrap();
        let fake_npx = bin_dir.join(if cfg!(windows) { "npx.cmd" } else { "npx" });
        std::fs::write(&fake_npx, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&fake_npx, std::fs::Permissions::from_mode(0o755));
        }

        // 1. Local Codex machine without hooks -> offers once with pinned version + decline + undo.
        let local_env = Env::from([
            ("IMPECCABLE_SKILL_DIR".into(), skill_dir.to_string_lossy().into_owned()),
            ("IMPECCABLE_SELF".into(), "/plugin/impeccable".into()),
            ("CODEX_HOME".into(), codex_home.to_string_lossy().into_owned()),
            ("IMPECCABLE_HOME".into(), imp_home.to_string_lossy().into_owned()),
            ("PATH".into(), bin_dir.to_string_lossy().into_owned()),
        ]);
        let local_host = crate::openai_plugin::PluginHost::LocalCodex {
            codex_home: codex_home.to_string_lossy().into_owned(),
        };
        let provider = crate::provider::detect(&local_env, &project.to_string_lossy());
        assert_eq!(provider.id, "codex");
        assert!(provider.is_openai_plugin);
        let ctx = load_context(&project.to_string_lossy(), &TargetOptions::default(), &local_env);
        let mut parts = Parts::default();
        append_openai_plugin_directive(&mut parts, &ctx, &project.to_string_lossy(), &local_env, &provider, &local_host);
        let out = parts.render();
        assert!(out.contains("OPENAI_PLUGIN_LOCAL_HOOKS_OFFER"), "{out}");
        assert!(out.contains("npx -y impeccable@4.13.7 hooks install-codex"), "{out}");
        assert!(out.contains("hooks uninstall-codex"), "{out}");
        assert!(out.contains("hooks decline-codex-offer"), "{out}");
        assert!(!out.contains("impeccable hooks on"), "{out}");

        // 2. Dangling 4.3.1 hook pointing to a missing launcher STILL triggers the offer.
        let dangling = crate::hook_wiring::codex_manifest_for_launcher(
            &tmp.join("4.3.1/skills/impeccable/scripts/impeccable").to_string_lossy(),
        );
        std::fs::write(codex_home.join("hooks.json"), serde_json::to_string_pretty(&dangling).unwrap()).unwrap();
        let mut parts_dangling = Parts::default();
        append_openai_plugin_directive(&mut parts_dangling, &ctx, &project.to_string_lossy(), &local_env, &provider, &local_host);
        assert!(parts_dangling.render().contains("OPENAI_PLUGIN_LOCAL_HOOKS_OFFER"));

        // 3. After declining -> offer is not shown again.
        crate::openai_plugin::record_offer_declined(&local_env).unwrap();
        let mut parts_declined = Parts::default();
        append_openai_plugin_directive(&mut parts_declined, &ctx, &project.to_string_lossy(), &local_env, &provider, &local_host);
        let out_declined = parts_declined.render();
        assert!(!out_declined.contains("OPENAI_PLUGIN_LOCAL_HOOKS_OFFER"), "{out_declined}");
        crate::openai_plugin::clear_offer_declined(&local_env);

        // 4. Once wired with a live launcher in $CODEX_HOME/hooks.json -> completely silent when enabled.
        let live_launcher = tmp.join("live/skills/impeccable/scripts/impeccable");
        std::fs::create_dir_all(live_launcher.parent().unwrap()).unwrap();
        std::fs::write(&live_launcher, "#!/bin/sh\n").unwrap();
        let wired = crate::hook_wiring::codex_manifest_for_launcher(&live_launcher.to_string_lossy());
        std::fs::write(codex_home.join("hooks.json"), serde_json::to_string_pretty(&wired).unwrap()).unwrap();
        let mut parts_wired = Parts::default();
        append_openai_plugin_directive(&mut parts_wired, &ctx, &project.to_string_lossy(), &local_env, &provider, &local_host);
        let out_wired = parts_wired.render();
        assert!(out_wired.trim().is_empty(), "{out_wired:?}");

        // 4b. Wired hook disabled via IMPECCABLE_HOOK_DISABLED=1 -> no offer, but keeps MANUAL_DETECTOR_REQUIRED.
        let mut disabled_env = local_env.clone();
        disabled_env.insert("IMPECCABLE_HOOK_DISABLED".into(), "1".into());
        let mut parts_disabled = Parts::default();
        append_openai_plugin_directive(&mut parts_disabled, &ctx, &project.to_string_lossy(), &disabled_env, &provider, &local_host);
        let out_disabled = parts_disabled.render();
        assert!(!out_disabled.contains("OPENAI_PLUGIN_LOCAL_HOOKS_OFFER"), "{out_disabled}");
        assert!(out_disabled.contains("MANUAL_DETECTOR_REQUIRED"), "{out_disabled}");

        // 5. Web / non-local host with native engine and no wired hook -> emits OPENAI_PLUGIN_WEB
        //    and keeps hook-free MANUAL_DETECTOR_REQUIRED so real Linux desktops still run the design check.
        let _ = std::fs::remove_file(codex_home.join("hooks.json"));
        let mut parts_web = Parts::default();
        append_openai_plugin_directive(
            &mut parts_web,
            &ctx,
            &project.to_string_lossy(),
            &local_env,
            &provider,
            &crate::openai_plugin::PluginHost::Web,
        );
        let out_web = parts_web.render();
        assert!(out_web.contains("OPENAI_PLUGIN_WEB"), "{out_web}");
        assert!(!out_web.contains("OPENAI_PLUGIN_LOCAL_HOOKS_OFFER"), "{out_web}");
        assert!(out_web.contains("MANUAL_DETECTOR_REQUIRED"), "{out_web}");
        assert!(!out_web.contains("design hook"), "{out_web}");
        assert!(!out_web.contains("hooks on"), "{out_web}");

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
