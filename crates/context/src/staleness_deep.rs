//! JS: lib/staleness-deep.mjs (Tier 2, doctor only)

use crate::context::{extract_platform, TargetCandidate};
use crate::design_lookup::value_end;
use crate::design_parser::parse_design_md;
use crate::jsp;
use crate::staleness::{check_native_platform_evidence, finding, js_truthy, to_relative, unique_roots, Finding};
use crate::util::{exists, js_trim, read_json, safe_read};
use impeccable_core::color::{named_color, parse_any_color, Rgba};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{Map, Value};

const LEGACY_LIVE_PATHS: [&str; 2] = [".impeccable-live.json", ".impeccable-live"];

/// Stylesheets a DESIGN.md can map; a script or JSON file counts only when its name says it holds tokens.
const STYLE_EXTENSIONS: [&str; 4] = ["css", "scss", "sass", "less"];
const TOKEN_SCRIPT_EXTENSIONS: [&str; 6] = ["json", "js", "ts", "mjs", "cjs", "mts"];
const TOKEN_NAMES: [&str; 4] = ["token", "theme", "tailwind", "design"];

fn is_stylesheet(p: &str) -> bool {
    STYLE_EXTENSIONS.contains(&p.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str())
}

/// A file whose values DESIGN.md's colours should be found in.
pub(crate) fn is_token_file(p: &str) -> bool {
    let lower = p.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let ext = name.rsplit('.').next().unwrap_or("");
    is_stylesheet(name) || (TOKEN_SCRIPT_EXTENSIONS.contains(&ext) && TOKEN_NAMES.iter().any(|t| name.contains(t)))
}

/// A value that parses as no colour, as written either way: lower case, no spaces, no leading zero (`oklch(14% 0.018 95)` is
/// `oklch(14%.018 95)`), and short hex spelled out (`#fff` is `#ffffff`).
fn colour_key(v: &str) -> String {
    static LEADING_ZERO: Lazy<Regex> = Lazy::new(|| Regex::new(r"(^|[^0-9])0\.").unwrap());
    static SHORT_HEX: Lazy<Regex> = Lazy::new(|| Regex::new(r"#([0-9a-f])([0-9a-f])([0-9a-f])([0-9a-f])?\b").unwrap());
    let lower = v.to_ascii_lowercase();
    let long = SHORT_HEX.replace_all(&lower, |c: &regex::Captures| {
        let a = c.get(4).map(|m| m.as_str().repeat(2)).unwrap_or_default();
        format!("#{0}{0}{1}{1}{2}{2}{a}", &c[1], &c[2], &c[3])
    });
    LEADING_ZERO.replace_all(&long, "$1.").chars().filter(|c| !c.is_whitespace()).collect()
}

/// The text of a token file without its comments. `//` opens one everywhere but in plain CSS; quoted strings, `url(…)`
/// and the `//` of an address are not comments.
fn without_comments(text: &str, css: bool) -> String {
    const KEPT: &str = r#""(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|(?i:url)\([^"')]*\)|://"#;
    static CSS: Lazy<Regex> = Lazy::new(|| Regex::new(&format!(r"(?s)(?P<kept>{KEPT})|/\*.*?(?:\*/|\z)")).unwrap());
    static OTHER: Lazy<Regex> = Lazy::new(|| Regex::new(&format!(r"(?s)(?P<kept>{KEPT}|`(?:\\.|[^`\\])*`)|/\*.*?(?:\*/|\z)|//[^\n]*")).unwrap());
    let comments = if css { &CSS } else { &OTHER };
    comments.replace_all(text, |c: &regex::Captures| c.name("kept").map_or(" ", |m| m.as_str()).to_string()).into_owned()
}

/// `parse_any_color`, except `color-mix()` when it or any nested `color-mix()` is outside `in srgb`:
/// `parse_color_mix` mixes RGB channels directly regardless of space, so other spaces stay on normalized text matching.
fn parse_exact_colour(v: &str) -> Option<Rgba> {
    static SRGB_MIX: Lazy<Regex> = Lazy::new(|| Regex::new(r"^color-mix\(\s*in\s+srgb\s*,").unwrap());
    let lower = v.trim().to_ascii_lowercase();
    if lower.match_indices("color-mix(").any(|(i, _)| !SRGB_MIX.is_match(&lower[i..])) {
        return None;
    }
    parse_any_color(Some(&lower))
}

/// Split a Sass `(...)` or Less `{...}` map body (with optional trailing `!default`/`!global`) into top-level `,`/`;`
/// entries using string-aware `value_end`, then recurse into `key: value` pairs for named colours.
fn push_map_named_colours(value: &str, colours: &mut Vec<Rgba>) {
    let trimmed = value.trim();
    let close = match trimmed.chars().next() {
        Some('(') => ')',
        Some('{') => '}',
        _ => return,
    };
    let end = 1 + value_end(&trimmed[1..], &[close]);
    if end >= trimmed.len() {
        return;
    }
    let tail = trimmed[end + 1..].trim();
    if !tail.is_empty() && !tail.starts_with('!') {
        return;
    }
    let mut rest = &trimmed[1..end];
    while !rest.is_empty() {
        let n = value_end(rest, &[',', ';']);
        let entry = rest[..n].trim();
        let c = value_end(entry, &[':']);
        if c < entry.len() {
            let val = entry[c + 1..].trim();
            let bare = val[..value_end(val, &['!'])].trim();
            colours.extend(named_color(bare));
            push_map_named_colours(val, colours);
        }
        rest = if n < rest.len() { &rest[n + 1..] } else { "" };
    }
}

/// The colours a token file (comments already gone) declares, in any notation `parse_any_color` reads. A stylesheet
/// declares them in custom properties and in Sass or Less variables, maps included; a script or JSON file has no one
/// form of declaration, so each of its strings counts.
fn token_colours(name: &str, text: &str) -> Vec<Rgba> {
    static DECLARATION: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?:^|[\s{};(,])(?:--|[$@])[\w-]+\s*:").unwrap());
    static STRING: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?s)"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`(?:\\.|[^`\\])*`"#).unwrap());
    // `color-mix()` first and whole: its ingredients are not declared colours.
    static COLOUR: Lazy<Regex> = Lazy::new(|| Regex::new(r"\bcolor-mix\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)|#[0-9a-f]{3,8}\b|\b(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color)\([^()]*\)").unwrap());
    let mut colours = Vec::new();
    // Every colour written in a value, and a value that is a colour's name (`white`, `white !default`, or map entries).
    let mut read = |value: &str, named: bool| {
        let value = value.to_ascii_lowercase();
        colours.extend(COLOUR.find_iter(&value).filter_map(|m| parse_exact_colour(m.as_str())));
        if named {
            colours.extend(value.split('!').next().and_then(|v| named_color(v.trim())));
            push_map_named_colours(&value, &mut colours);
        }
    };
    if is_stylesheet(name) {
        // Indented Sass ends a value with its line.
        let ends: &[char] = if name.to_ascii_lowercase().ends_with(".sass") { &['\n', '\r'] } else { &[';', '}'] };
        for head in DECLARATION.find_iter(text) {
            let rest = &text[head.end()..];
            read(&rest[..value_end(rest, ends)], true);
        }
    } else {
        for string in STRING.find_iter(text) {
            // `"white": "#fefae0"`: a key names a token, it is not the colour white; a ternary (`dark ? 'white' : 'black'`) is a value.
            let key = text[string.end()..].trim_start().starts_with(':')
                && matches!(text[..string.start()].trim_end().chars().last(), Some('{' | ',') | None);
            read(&string.as_str()[1..string.len() - 1], !key);
        }
    }
    colours
}

/// The same colour, give or take the rounding of a conversion between notations.
fn same_colour(a: &Rgba, b: &Rgba) -> bool {
    [a.r - b.r, a.g - b.g, a.b - b.b].iter().all(|d| d.abs() <= 1.0) && (a.alpha_or_one() - b.alpha_or_one()).abs() <= 0.01
}

/// At most this many names per finding; the rest are counted.
const NAMED: usize = 5;

/// The files DESIGN.md names (backticked paths and link targets with a `/`, not globs, `{…}` patterns or `@` package and
/// alias names; a link's `#…` or `?…` cut off), resolved beside DESIGN.md or under the repo root: (live with the resolved path, dead). A missing
/// name is dead only when its last segment has a file extension starting with a letter or its first segment exists, so
/// package names (`motion/react`), Tailwind utilities (`white/70`) and formats (`16px/1.5`) are not taken for files.
fn named_files(design: &str, design_path: &str, repo_root: Option<&str>) -> (Vec<(String, std::path::PathBuf)>, Vec<String>) {
    let mut bases: Vec<std::path::PathBuf> = vec![std::path::Path::new(design_path).parent().map(std::path::Path::to_path_buf).unwrap_or_default()];
    if let Some(r) = repo_root.filter(|r| !r.is_empty()).map(std::path::PathBuf::from) {
        if r != bases[0] {
            bases.push(r);
        }
    }
    let mut named: Vec<String> = Vec::new();
    for line in design.lines() {
        for p in crate::design_map::path_mentions(line) {
            let p = p.split(['#', '?']).next().unwrap_or_default().to_string();
            if p.contains('/') && crate::design_map::is_relative_path(&p) && !p.starts_with(['@', '$']) && !p.contains(['*', '{', '}']) && !named.contains(&p) {
                named.push(p);
            }
        }
    }
    let (mut live, mut dead) = (Vec::new(), Vec::new());
    for p in named {
        if let Some(found) = bases.iter().map(|b| b.join(&p)).find(|f| f.exists()) {
            live.push((p, found));
            continue;
        }
        let last = p.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
        let has_ext = last.rsplit_once('.').is_some_and(|(_, e)| e.starts_with(|c: char| c.is_ascii_alphabetic()));
        let first = p.split('/').next().unwrap_or_default();
        if has_ext || bases.iter().any(|b| b.join(first).exists()) {
            dead.push(p);
        }
    }
    (live, dead)
}

/// Files DESIGN.md names that are gone (REN-2129): a contradiction, not a suspicion. Cheap enough for every boot: it
/// reads nothing but checks that paths exist, on the DESIGN.md text already loaded.
pub fn check_design_dead_paths(design: Option<&str>, design_path: Option<&str>, project_root: &str, repo_root: Option<&str>) -> Vec<Finding> {
    let (Some(design), Some(design_path)) = (design, design_path) else { return vec![] };
    if project_root.is_empty() {
        return vec![];
    }
    let rel_design = to_relative(Some(design_path), project_root).unwrap_or_else(|| "DESIGN.md".to_string());
    let (_, dead) = named_files(design, design_path, repo_root);
    if dead.is_empty() {
        return vec![];
    }
    vec![finding(
        "design-md-dead-path",
        "DESIGN.md",
        Some(rel_design.clone()),
        "route",
        format!("{} names {} that no longer {}: {}.", rel_design, if dead.len() == 1 { "a file" } else { "files" }, if dead.len() == 1 { "exists" } else { "exist" }, listed(&dead)),
        "Point each line at where its file lives now, or drop it. `document` regenerates DESIGN.md from the code.".to_string(),
    )]
}

/// Colours DESIGN.md's frontmatter declares that none of the token files it names still contain (doctor only: it reads
/// those files). Colours are compared by value, not by notation; what `parse_any_color` cannot read is looked for as
/// text. Said only when at least one declared colour is found, so a palette kept in a form neither way finds (bare HSL
/// channels) is silent rather than flagged whole.
pub fn check_design_colour_drift(design: Option<&str>, design_path: Option<&str>, project_root: &str, repo_root: Option<&str>) -> Vec<Finding> {
    let (Some(design), Some(design_path)) = (design, design_path) else { return vec![] };
    if project_root.is_empty() {
        return vec![];
    }
    let rel_design = to_relative(Some(design_path), project_root).unwrap_or_else(|| "DESIGN.md".to_string());
    let (live, _) = named_files(design, design_path, repo_root);
    let files: Vec<(&String, String)> = live
        .iter()
        .filter(|(name, _)| is_token_file(name))
        .filter_map(|(name, path)| safe_read(&path.to_string_lossy()).map(|t| (name, without_comments(&t, name.to_ascii_lowercase().ends_with(".css")))))
        .collect();
    if files.is_empty() {
        return vec![];
    }
    let tokens = files.iter().map(|(_, t)| colour_key(t)).collect::<Vec<_>>().join("\n");
    let token_colours: Vec<Rgba> = files.iter().flat_map(|(name, t)| token_colours(name, t)).collect();
    let holds = |v: &str| match parse_exact_colour(v) {
        Some(colour) => token_colours.iter().any(|t| same_colour(t, &colour)),
        None => tokens.contains(&colour_key(v)),
    };
    let fm = parse_design_md(design).frontmatter.unwrap_or_default();
    let declared: Vec<(&String, &str)> = fm
        .get("colors")
        .and_then(Value::as_object)
        .map(|colors| colors.iter().filter_map(|(name, v)| v.as_str().map(|v| (name, v.trim()))).filter(|(_, v)| !v.is_empty()).collect())
        .unwrap_or_default();
    let (found, missing): (Vec<_>, Vec<_>) = declared.iter().partition(|(_, v)| holds(v));
    if found.is_empty() || missing.is_empty() {
        return vec![];
    }
    let missing: Vec<String> = missing.iter().map(|(name, v)| format!("{name} {v}")).collect();
    vec![finding(
        "design-md-color-drift",
        "DESIGN.md",
        Some(rel_design.clone()),
        "route",
        format!("{} declares {} the token files it names no longer contain: {}.", rel_design.clone(), if missing.len() == 1 { "a colour" } else { "colours" }, listed(&missing)),
        "If the palette moved, `document` regenerates DESIGN.md from the code; if DESIGN.md is right, the code has drifted from it.".to_string(),
    )]
}

/// Names in backticks, the first few, then how many more.
fn listed(names: &[String]) -> String {
    let shown: Vec<String> = names.iter().take(NAMED).map(|n| format!("`{n}`")).collect();
    let more = names.len().saturating_sub(NAMED);
    if more > 0 { format!("{} and {} more", shown.join(", "), more) } else { shown.join(", ") }
}

fn has_coverage_value(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Array(a)) => a.iter().any(|x| has_coverage_value(Some(x))),
        Some(Value::Object(o)) => o.values().any(|x| has_coverage_value(Some(x))),
        Some(Value::String(s)) => {
            let t = js_trim(s);
            if t.is_empty() {
                return false;
            }
            // /^(?:\[\s*\]|\{\s*\})$/
            let inner_empty = |open: char, close: char| -> bool {
                t.starts_with(open) && t.ends_with(close) && t.len() >= 2 && t[1..t.len() - 1].chars().all(|c| c.is_whitespace())
            };
            !(inner_empty('[', ']') || inner_empty('{', '}'))
        }
        _ => false,
    }
}

const SEED_MARKER_TAIL: &str = "impeccable document once there's code to capture the actual tokens and components. -->";

/// JS: checkDesignCoverage
pub fn check_design_coverage(design: Option<&str>, design_path: Option<&str>) -> Vec<Finding> {
    let Some(design) = design.filter(|d| !d.is_empty()) else { return vec![] };
    let model = parse_design_md(design);
    let is_seed = ["/", "$"].iter().any(|p| {
        design.contains(&format!("<!-- SEED: established with the user before implementation; re-run {}{}", p, SEED_MARKER_TAIL))
    });
    let required: Vec<&str> = if is_seed { vec!["colors", "typography"] } else { vec!["colors", "typography", "components"] };
    let missing: Vec<&str> = required
        .into_iter()
        .filter(|s| !model.has_section(s) && !has_coverage_value(model.frontmatter.as_ref().and_then(|f| f.get(*s))))
        .collect();
    if missing.is_empty() {
        return vec![];
    }
    vec![finding(
        "design-md-coverage",
        "DESIGN.md",
        design_path.map(|s| s.to_string()),
        "mention",
        format!(
            "{} has no {} section. Agents generating new screens get no normative guidance for those, and the live design panel renders generic approximations in their place.",
            design_path.filter(|p| !p.is_empty()).unwrap_or("DESIGN.md"),
            missing.join(", ")
        ),
        "Ask whether the section never applied or was never written. `document` fills it from the code if the project has the answer in its CSS.".to_string(),
    )]
}

fn wrap_ticks(items: &[String]) -> String {
    items.iter().map(|k| format!("`{}`", k)).collect::<Vec<_>>().join(", ")
}

/// JS String(x) for config list entries.
fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::String(s) => s.clone(),
        other => crate::critique_storage::js_string_value(other),
    }
}

/// JS: checkDetectorIgnores
pub fn check_detector_ignores(project_root: &str, known_rule_ids: Option<&[String]>) -> Vec<Finding> {
    let mut out = Vec::new();
    if project_root.is_empty() {
        return out;
    }
    for name in ["config.json", "config.local.json"] {
        let fp = jsp::join(&[project_root, ".impeccable", name]);
        let Some(raw) = read_json(&fp) else { continue };
        let Some(detector) = raw.get("detector") else { continue };
        if !js_truthy(detector) || !(detector.is_object() || detector.is_array()) {
            continue;
        }
        let rel = to_relative(Some(&fp), project_root).unwrap();
        if let (Some(known), Some(rules)) = (known_rule_ids, detector.get("ignoreRules").and_then(|v| v.as_array())) {
            let unknown: Vec<String> = rules
                .iter()
                .map(|r| js_trim(&js_string_or_empty(r)).to_lowercase())
                .filter(|r| !r.is_empty() && r != "*" && !known.contains(r))
                .collect();
            if !unknown.is_empty() {
                out.push(finding(
                    "detector-ignore-rules-unknown",
                    "config.json",
                    Some(rel.clone()),
                    "mention",
                    format!(
                        "{} ignores rule id(s) the detector does not have: {}. Either the rule was renamed or removed, or the id was mistyped and has never suppressed anything.",
                        rel,
                        wrap_ticks(&unknown)
                    ),
                    "Report the exact ids. Removing them is safe; keeping a dead ignore hides that the rule is gone.".to_string(),
                ));
            }
        }
        if let Some(files) = detector.get("ignoreFiles").and_then(|v| v.as_array()) {
            let missing: Vec<String> = files
                .iter()
                .map(|e| js_trim(&js_string_or_empty(e)).to_string())
                .filter(|e| !e.is_empty() && !e.contains('*') && !exists(&jsp::join(&[project_root, e])))
                .collect();
            if !missing.is_empty() {
                out.push(finding(
                    "detector-ignore-files-missing",
                    "config.json",
                    Some(rel.clone()),
                    "mention",
                    format!("{} ignores file path(s) that no longer exist: {}.", rel, wrap_ticks(&missing)),
                    "Ask whether the file moved (repoint the entry) or was deleted (drop it). A stale entry silently stops covering the file that replaced it.".to_string(),
                ));
            }
        }
    }
    out
}

/// `String(rule || '')`
fn js_string_or_empty(v: &Value) -> String {
    if js_truthy(v) {
        js_string(v)
    } else {
        String::new()
    }
}

fn collect_hook_commands(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => {
            if crate::hook_markers::is_design_hook_command(s) {
                out.push(s.clone());
            }
        }
        Value::Array(a) => {
            for e in a {
                collect_hook_commands(e, out);
            }
        }
        Value::Object(o) => {
            for e in o.values() {
                collect_hook_commands(e, out);
            }
        }
        _ => {}
    }
}

static PLACEHOLDER: Lazy<Regex> = Lazy::new(|| Regex::new(r"\$\{[^}]*\}|\$[A-Za-z_]").unwrap());

/// The `.mjs` script (JS-era manifests) or the launcher (binary-era
/// manifests) a hook command runs; see `hook_markers`.
fn hook_script_token_from(command: &str) -> Option<String> {
    crate::hook_markers::hook_program_token(command)
}

fn resolve_hook_script_path(token: &str, root: &str) -> Option<String> {
    if token.is_empty() {
        return None;
    }
    if token.contains("$(") || token.contains('`') {
        return None;
    }
    let expanded = token.replace("${CLAUDE_PROJECT_DIR}", root);
    if PLACEHOLDER.is_match(&expanded) {
        return None;
    }
    Some(if jsp::is_absolute(&expanded) { expanded } else { jsp::join(&[root, &expanded]) })
}

/// JS: checkHookInstallation
pub fn check_hook_installation(
    project_root: &str,
    repo_root: Option<&str>,
    provider_id: &str,
    user_manifest: Option<&str>,
) -> Vec<Finding> {
    let mut out = Vec::new();
    let manifests = crate::context_cli::hook_manifests_for(provider_id);
    if manifests.is_empty() {
        return out;
    }
    let project_roots = unique_roots(project_root, repo_root);
    let mut entries: Vec<(&str, String, bool)> = Vec::new();
    for root in &project_roots {
        for rel in manifests {
            entries.push((root, jsp::join(&[root, rel]), false));
        }
    }
    if let Some(mp) = user_manifest {
        let mp = jsp::resolve(mp, &[]);
        if !entries.iter().any(|(_, existing, _)| *existing == mp) {
            entries.push((project_root, mp, true));
        }
    }
    let mut installed_at: Option<String> = None;
    for (root, mp, is_user) in &entries {
        let Some(raw) = read_json(mp) else { continue };
        let Some(hooks) = crate::hook_markers::active_manifest_hook_subtree(&raw) else { continue };
        if !js_truthy(&hooks) {
            continue;
        }
        let mut commands = Vec::new();
        collect_hook_commands(&hooks, &mut commands);
        if commands.is_empty() {
            continue;
        }
        let base = if project_root.is_empty() { *root } else { project_root };
        installed_at = to_relative(Some(mp), base);
        let broken: Vec<&String> = commands
            .iter()
            .filter(|c| {
                let Some(token) = hook_script_token_from(c) else { return false };
                // Antigravity runs each hook command from the directory that
                // holds its `hooks.json`, so a relative launcher resolves there.
                let base = if provider_id == "antigravity" { jsp::dirname(mp) } else { root.to_string() };
                let Some(abs) = resolve_hook_script_path(&token, &base) else { return false };
                !exists(&abs)
            })
            .collect();
        if provider_id == "cursor" && crate::hook_markers::cursor_manifest_has_retired_gate(&raw) {
            let ia = installed_at.clone().unwrap();
            out.push(finding(
                "cursor-hook-pre-edit-gate",
                "hook manifest",
                Some(ia.clone()),
                "auto",
                format!(
                    "{} still runs the design hook as Grok Build's `preToolUse` write gate, which is retired. Grok Build now runs it after each edit on `postToolUse` and hands the findings to the agent as context.",
                    ia
                ),
                "Move the entry to `postToolUse`: `impeccable doctor --fix`, `impeccable hooks on`, or the next `impeccable update` does it.".to_string(),
            ));
        }
        if !broken.is_empty() {
            let ia = installed_at.clone().unwrap();
            out.push(finding(
                "hook-script-missing",
                "hook manifest",
                Some(ia.clone()),
                "mention",
                format!(
                    "{} installs the design hook, but its script path does not exist: {}. The hook runs as a no-op, so UI edits have been going unscanned while the project looks covered.",
                    ia,
                    broken.iter().map(|c| format!("`{}`", c)).collect::<Vec<_>>().join(", ")
                ),
                // `update --user` rewrites only Claude's user manifest; other
                // providers get project hooks, and a launcher entry in their
                // home file is never repointed.
                if *is_user && matches!(provider_id, "claude-code" | "antigravity") {
                    "Reinstall with `impeccable update --user`, which rewrites this user-level manifest against the skill's current location."
                } else if *is_user {
                    "Edit this user-level manifest by hand: point the command at the installed skill's launcher, or remove the Impeccable entry. `impeccable update --user` installs project hooks and does not repoint this file."
                } else {
                    "Reinstall with `impeccable hooks on`, which rewrites the manifest against the skill's current location."
                }
                .to_string(),
            ));
        }
    }
    if let Some(ia) = installed_at {
        for root in &project_roots {
            for name in ["config.json", "config.local.json"] {
                let cp = jsp::join(&[root, ".impeccable", name]);
                let Some(raw) = read_json(&cp) else { continue };
                let Some(hook) = raw.get("hook") else { continue };
                if js_truthy(hook) && hook.get("enabled") == Some(&Value::Bool(false)) {
                    let base = if project_root.is_empty() { root.as_str() } else { project_root };
                    out.push(finding(
                        "hook-enabled-conflict",
                        "config.json",
                        to_relative(Some(&cp), base),
                        "mention",
                        format!(
                            "{} installs the design hook while this config sets `hook.enabled: false`, so the hook fires and then declines to scan.",
                            ia
                        ),
                        "Ask which was intended: `impeccable hooks on` to enable, or `impeccable hooks off` to uninstall the manifest entry as well.".to_string(),
                    ));
                    return out;
                }
            }
        }
    }
    out
}

/// JS: checkLegacyLiveState
pub fn check_legacy_live_state(project_root: &str) -> Vec<Finding> {
    if project_root.is_empty() {
        return vec![];
    }
    let present: Vec<&str> = LEGACY_LIVE_PATHS.iter().copied().filter(|rel| exists(&jsp::join(&[project_root, rel]))).collect();
    if present.is_empty() {
        return vec![];
    }
    vec![finding(
        "legacy-live-state",
        "live state",
        Some(present.join(", ")),
        "auto",
        format!(
            "Live-mode state sits in retired location(s): {}. Current live mode writes under `.impeccable/live/`.",
            present.iter().map(|r| format!("`{}`", r)).collect::<Vec<_>>().join(", ")
        ),
        "These are read only through backward-compatible fallbacks and are safe to delete once no live session is running. No user decision is needed.".to_string(),
    )]
}

/// What is still on disk of the rejected comps, gate diffs, and captures
/// `build-phase finish --disposition ship` recorded as spent (`finish.spent`).
/// The build phase decides what a re-ship still reads; this only reports.
pub fn check_spent_build_artifacts(project_root: &str) -> Vec<Finding> {
    if project_root.is_empty() {
        return vec![];
    }
    let Some(state) = read_json(&jsp::join(&[project_root, ".impeccable", "build", "state.json"])) else {
        return vec![];
    };
    let spent: Vec<&str> = state
        .pointer("/finish/spent")
        .and_then(Value::as_array)
        // The list sits in an editable project file and the finding says to delete what it names.
        .map(|files| {
            files
                .iter()
                .filter_map(Value::as_str)
                .filter(|f| (f.starts_with(".impeccable/mocks/") || f.starts_with(".impeccable/review/")) && !f.split('/').any(|p| p == ".."))
                .filter(|f| exists(&jsp::join(&[project_root, f])))
                .collect()
        })
        .unwrap_or_default();
    if spent.is_empty() {
        return vec![];
    }
    let dirs: Vec<&str> = [".impeccable/mocks", ".impeccable/review"].into_iter().filter(|d| spent.iter().any(|f| f.starts_with(&format!("{d}/")))).collect();
    let named = spent.iter().take(5).map(|f| format!("`{}`", f)).collect::<Vec<_>>().join(", ");
    let more = if spent.len() > 5 { format!(" and {} more", spent.len() - 5) } else { String::new() };
    vec![finding(
        "spent-build-artifacts",
        "build output",
        Some(dirs.join(", ")),
        "mention",
        format!("The last build shipped and left {} rejected comp, gate diff, or capture file(s) that nothing reads any more: {}{}.", spent.len(), named, more),
        "Delete those files to reclaim the space; the next gate run recaptures what it needs. Leave the rest of both directories: a re-ship reads the approved comp, its sidecar, `review/hero.json`, and `review/native/` (`build-phase restore-comp` recovers a lost approved comp). Doctor never deletes files.".to_string(),
    )]
}

pub struct WorkspaceRow {
    pub name: String,
    pub path: String,
    pub product_status: &'static str,
    pub product_path: Option<String>,
    pub design_status: &'static str,
    pub design_path: Option<String>,
    pub platform: Option<String>,
}

impl WorkspaceRow {
    pub fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert("name".into(), Value::String(self.name.clone()));
        m.insert("path".into(), Value::String(self.path.clone()));
        m.insert("productStatus".into(), Value::String(self.product_status.to_string()));
        m.insert("productPath".into(), self.product_path.clone().map(Value::String).unwrap_or(Value::Null));
        m.insert("designStatus".into(), Value::String(self.design_status.to_string()));
        m.insert("designPath".into(), self.design_path.clone().map(Value::String).unwrap_or(Value::Null));
        m.insert("platform".into(), self.platform.clone().map(Value::String).unwrap_or(Value::Null));
        Value::Object(m)
    }
}

/// JS: checkWorkspaces
pub fn check_workspaces(repo_root: &str, candidates: &[TargetCandidate]) -> (Vec<Finding>, Vec<WorkspaceRow>) {
    if repo_root.is_empty() || candidates.is_empty() {
        return (vec![], vec![]);
    }
    let mut findings = Vec::new();
    let mut workspaces = Vec::new();
    for c in candidates {
        let workspace_root = jsp::join(&[repo_root, &c.path]);
        let product_path = c.product_path.as_deref().map(|p| jsp::join(&[repo_root, p]));
        let product = product_path.as_deref().and_then(safe_read);
        let platform = extract_platform(product.as_deref());
        workspaces.push(WorkspaceRow {
            name: c.name.clone(),
            path: c.path.clone(),
            product_status: c.product_status,
            product_path: c.product_path.clone(),
            design_status: c.design_status,
            design_path: c.design_path.clone(),
            platform: platform.clone().or_else(|| {
                if let Some((inferred, _)) = crate::staleness::infer_native_platform(&workspace_root) {
                    Some(format!("{inferred} (inferred)"))
                } else if product.as_deref().map(|p| !p.is_empty()).unwrap_or(false) {
                    Some("web (default)".to_string())
                } else {
                    None
                }
            }),
        });
        let native = check_native_platform_evidence(&workspace_root, platform.as_deref(), product.as_deref(), c.product_path.as_deref());
        for entry in native {
            let inherited = c.product_status == "inherited";
            findings.push(finding(
                "workspace-platform-native-evidence",
                "PRODUCT.md",
                Some(c.product_path.clone().unwrap_or_else(|| format!("{}/PRODUCT.md", c.path))),
                "mention",
                format!(
                    "Workspace `{}` {}, and the workspace itself carries native build files. {}",
                    c.path,
                    if inherited { "inherits the repo-root PRODUCT.md" } else { "has a PRODUCT.md" },
                    entry.summary
                ),
                if inherited {
                    format!(
                        "Give `{}` its own PRODUCT.md with the right `## Platform`. An inherited record cannot describe two platforms at once.",
                        c.path
                    )
                } else {
                    entry.fix
                },
            ));
        }
    }
    let inherited: Vec<&WorkspaceRow> = workspaces.iter().filter(|w| w.product_status == "inherited").collect();
    if !inherited.is_empty() {
        findings.push(finding(
            "workspace-context-inherited",
            "PRODUCT.md",
            None,
            "mention",
            format!(
                "{} of {} workspace(s) inherit the repo-root PRODUCT.md: {}. Inheritance is intended; whether one record truthfully describes these apps is not something this check can tell.",
                inherited.len(),
                workspaces.len(),
                inherited.iter().map(|w| format!("`{}`", w.path)).collect::<Vec<_>>().join(", ")
            ),
            "Ask the user whether the inherited record describes each app. Where it does not, `init` in that workspace writes a child PRODUCT.md that overrides it.".to_string(),
        ));
    }
    (findings, workspaces)
}

/// JS: loadKnownRuleIds -> the bundled registry, lowercased ids.
pub fn load_known_rule_ids() -> Option<Vec<String>> {
    Some(impeccable_core::registry::ANTIPATTERNS.iter().map(|r| r.id.to_lowercase()).collect())
}

#[cfg(test)]
mod tests {
    use super::{check_hook_installation, check_spent_build_artifacts};

    static TMP_SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    fn tmp() -> String {
        let base = std::env::temp_dir().join(format!(
            "impeccable-doctor-hook-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(),
            // A per-process counter: Windows' clock is coarse enough that two
            // parallel tests can share a nanosecond stamp and then delete each
            // other's directories.
            TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&base).unwrap();
        // Like Node's `realpathSync`: on Windows, `canonicalize` yields a
        // `\\?\` verbatim path, which the kernel takes literally, so the `/`
        // separators a hook command appends would not resolve under it.
        let real = std::fs::canonicalize(&base).unwrap().to_string_lossy().into_owned();
        real.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(real)
    }

    fn write(root: &str, rel: &str, body: &str) {
        let p = std::path::Path::new(root).join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    }

    /// Catches drift reported from a count of commits instead of what DESIGN.md contradicts: a named file that is gone
    /// (a link's fragment is not part of its name), a declared colour no named token file still contains (short hex is
    /// the same colour), silence when no declared colour can be found at all, and none once it holds.
    #[test]
    fn design_drift_names_dead_paths_and_colours_the_token_files_lost() {
        use super::{check_design_colour_drift, check_design_dead_paths};
        let root = tmp();
        write(&root, "styles/tokens.css", ":root { --brand: #C8552B; --paper: #fff; --ink: oklch(20% 0 0); --mist: oklch(96%  .012 95); }\n");
        write(&root, "src/Button.tsx", "export {};\n");
        // A script named for something else is no token file: its values are never searched.
        write(&root, "src/live.js", "const gold = '#d4af37';\n");
        let design = "---\ncolors:\n  brand: \"#c8552b\"\n  paper: \"#FFFFFF\"\n  ink: \"oklch(20% 0 0)\"\n  mist: \"oklch(96% 0.012 95)\"\n  gold: \"#d4af37\"\n---\n# D\n\nTokens live in `styles/tokens.css` ([colours](styles/tokens.css#colors)); buttons in `src/Button.tsx`; the overlay in `src/live.js`.\nCards were in `src/Card.tsx` and [the nav](src/nav/Nav.astro).\nGlobs like `src/**/*.tsx` and words like `e.g.` are not files.\n";
        let path = format!("{root}/DESIGN.md");
        let dead = check_design_dead_paths(Some(design), Some(&path), &root, None);
        assert_eq!(dead.iter().map(|f| f.summary.as_str()).collect::<Vec<_>>(), ["DESIGN.md names files that no longer exist: `src/Card.tsx`, `src/nav/Nav.astro`."]);
        let colours = check_design_colour_drift(Some(design), Some(&path), &root, None);
        assert_eq!(colours.iter().map(|f| f.summary.as_str()).collect::<Vec<_>>(), ["DESIGN.md declares a colour the token files it names no longer contain: `gold #d4af37`."]);
        // Written another way throughout: brand and paper are the same colours as rgb(), the rest are not there.
        write(&root, "styles/tokens.css", ":root { --brand: rgb(200 85 43); --paper: rgb(255 255 255); --ink: lab(20 0 0); --mist: lab(96 1 2); }\n");
        let colours = check_design_colour_drift(Some(design), Some(&path), &root, None);
        assert_eq!(colours.iter().map(|f| f.summary.as_str()).collect::<Vec<_>>(), ["DESIGN.md declares colours the token files it names no longer contain: `ink oklch(20% 0 0)`, `mist oklch(96% 0.012 95)`, `gold #d4af37`."]);
        // Written in a form that is no colour on its own (bare HSL channels): no colour is found, so nothing is said.
        write(&root, "styles/tokens.css", ":root { --brand: 16 65% 48%; --paper: 0 0% 100%; --ink: 0 0% 9%; --mist: 50 20% 95%; }\n");
        assert!(check_design_colour_drift(Some(design), Some(&path), &root, None).is_empty());
        // The map holds: no finding.
        write(&root, "src/Card.tsx", "export {};\n");
        write(&root, "src/nav/Nav.astro", "");
        write(&root, "styles/tokens.css", ":root { --brand: #c8552b; --paper: #fff; --ink: oklch(20% 0 0); --mist: oklch(96% .012 95); --gold: #D4AF37; }\n");
        assert!(check_design_dead_paths(Some(design), Some(&path), &root, None).is_empty());
        assert!(check_design_colour_drift(Some(design), Some(&path), &root, None).is_empty());
    }

    /// The colours `tokens` (a file called `name`) no longer holds, of a DESIGN.md that declares `tint` and `ink`.
    fn lost_colours(name: &str, tokens: &str) -> Vec<String> {
        let root = tmp();
        write(&root, name, tokens);
        let design = format!("---\ncolors:\n  tint: \"#d2d7c7\"\n  ink: \"#2c241c\"\n---\n# D\n\nTokens live in `{name}`.\n");
        let found = super::check_design_colour_drift(Some(&design), Some(&format!("{root}/DESIGN.md")), &root, None);
        ["tint #d2d7c7", "ink #2c241c"].iter().filter(|c| found.iter().any(|f| f.summary.contains(*c))).map(|c| c.to_string()).collect()
    }

    /// Catches a colour reported lost although the token file holds it in another notation (issue 2342).
    #[test]
    fn colour_drift_reads_a_token_in_any_notation() {
        for tint in [
            "#d2d7c7",
            "#D2D7C7FF",
            "color(srgb 0.824314 0.842353 0.779608)",
            "rgb(210 215 199)",
            "RGBA(210, 215, 199, 1)",
            "hsl(79 17% 81%)",
            "oklch(0.871 0.022 121)",
            "color-mix(in srgb, rgb(210 215 199) 100%, #000)",
            "var(--sage, rgb(210 215 199))",
        ] {
            assert_eq!(lost_colours("src/tokens.css", &format!(":root {{\n  --tint: {tint};\n  --ink: #2c241c;\n}}\n")), [""; 0], "{tint}");
        }
        // Another colour, however it is written, is still drift; so is the same colour at another opacity.
        for tint in ["color(srgb 0.1 0.2 0.3)", "rgb(210 215 189)", "#d2d7c780", "rgb(210 215 199 / 50%)"] {
            assert_eq!(lost_colours("src/tokens.css", &format!(":root {{ --tint: {tint}; --ink: #2c241c; }}\n")), ["tint #d2d7c7"], "{tint}");
        }
    }

    /// Catches a change hidden by the old value outside a token's declaration: in a comment, or an id selector or an
    /// ordinary property that happens to spell it (issue 2342).
    #[test]
    fn colour_drift_reads_token_declarations_not_comments() {
        for css in [
            ":root { --tint: color(srgb 0.1 0.2 0.3); /* was #d2d7c7 */ --ink: #2c241c; }\n",
            ":root {\n  /* --tint: #d2d7c7; */\n  --tint: #112233;\n  --ink: #2c241c;\n}\n",
            ":root { --tint: #112233; --ink: #2c241c; }\n#d2d7c7 { margin: 0 }\n.card { color: #d2d7c7 }\n",
        ] {
            assert_eq!(lost_colours("src/tokens.css", css), ["tint #d2d7c7"], "{css}");
        }
        // A quoted `/*` opens no comment, and `//` is no comment in plain CSS.
        assert_eq!(lost_colours("src/tokens.css", ":root { --glob: \"/*\"; --tint: #d2d7c7; --end: \"*/\"; --ink: #2c241c; }\n"), [""; 0]);
        assert_eq!(lost_colours("src/tokens.css", ":root { --img: url(//cdn.test/a.png); --tint: #d2d7c7; --ink: #2c241c; }\n"), [""; 0]);
    }

    /// Catches a palette kept outside CSS custom properties taken for lost: Sass and Less variables and maps, and the
    /// strings of a script or JSON file. Their comments, `//` ones included, hold no tokens.
    #[test]
    fn colour_drift_reads_sass_less_script_and_json_tokens() {
        for (name, tokens) in [
            ("src/_tokens.scss", "// the palette, don't edit\n$tint: rgb(210 215 199);\n$ink: #2c241c !default;\n"),
            ("src/_tokens.scss", "$palette: (\n  tint: rgb(210 215 199), // sage\n  'ink': #2c241c,\n);\n"),
            ("src/tokens.sass", "$tint: rgb(210 215 199)\n$ink: #2c241c\n"),
            ("src/tokens.less", "@tint: rgb(210, 215, 199);\n@ink: #2c241c;\n"),
            ("src/tokens.less", "@palette: {\n  tint: rgb(210, 215, 199);\n  ink: #2c241c;\n}\n"),
            ("src/theme.ts", "// don't edit\nexport const theme = { tint: 'rgb(210 215 199)', ink: dark ? \"#2c241c\" : `#fff` };\n"),
            ("app/tailwind.config.js", "module.exports = { docs: 'https://x.test', colors: { tint: ['rgb(210 215 199)', '#000'], ink: '#2c241c' } };\n"),
            ("src/tokens.json", "{ \"tint\": { \"$value\": \"rgb(210 215 199)\" }, \"ink\": { \"$value\": \"#2c241c\" } }\n"),
        ] {
            assert_eq!(lost_colours(name, tokens), [""; 0], "{name}: {tokens}");
        }
        for (name, tokens) in [
            ("src/_tokens.scss", "$tint: #112233; // was #d2d7c7\n$ink: #2c241c;\n"),
            ("src/tokens.sass", "$tint: #112233 // was #d2d7c7\n$ink: #2c241c\n"),
            ("src/tokens.less", "// @tint: #d2d7c7;\n@tint: #112233;\n@ink: #2c241c;\n"),
            ("src/theme.ts", "export const theme = {\n  // tint: '#d2d7c7',\n  tint: '#112233', /* '#d2d7c7' */\n  ink: '#2c241c',\n};\n"),
            ("src/tokens.json", "{\n  // \"tint\": \"#d2d7c7\",\n  \"tint\": \"#112233\",\n  \"ink\": \"#2c241c\"\n}\n"),
        ] {
            assert_eq!(lost_colours(name, tokens), ["tint #d2d7c7"], "{name}: {tokens}");
        }
    }

    /// A colour's name is a value, never the name of the token that holds it.
    #[test]
    fn colour_drift_reads_named_colours_as_values_only() {
        let lost = |name: &str, tokens: &str| {
            let root = tmp();
            write(&root, name, tokens);
            let design = format!("---\ncolors:\n  white: \"#ffffff\"\n  ink: \"#2c241c\"\n---\n# D\n\nTokens: `{name}`.\n");
            super::check_design_colour_drift(Some(&design), Some(&format!("{root}/DESIGN.md")), &root, None).len()
        };
        assert_eq!(lost("src/tokens.css", ":root { --white: white; --ink: #2c241c; }\n"), 0);
        assert_eq!(lost("src/tokens.json", "{ \"white\": \"White\", \"ink\": \"#2c241c\" }\n"), 0);
        assert_eq!(lost("src/tokens.css", ":root { --white: #fefae0; --ink: #2c241c; }\n"), 1);
        assert_eq!(lost("src/tokens.json", "{ \"white\": \"#fefae0\", \"ink\": \"#2c241c\" }\n"), 1);
    }

    /// Catches raw ingredients inside `color-mix()` leaking as declared token values.
    #[test]
    fn colour_drift_does_not_leak_color_mix_ingredients() {
        for tint in [
            "color-mix(in srgb, #d2d7c7 20%, #000)",
            "color-mix(in srgb, rgb(210 215 199) 20%, #000)",
            "color-mix(in oklch, #d2d7c7 20%, #000)",
        ] {
            assert_eq!(lost_colours("src/tokens.css", &format!(":root {{ --tint: {tint}; --ink: #2c241c; }}\n")), ["tint #d2d7c7"], "{tint}");
        }
        // A mix whose result equals #d2d7c7 still matches even when neither ingredient is #d2d7c7.
        assert_eq!(
            lost_colours("src/tokens.css", ":root { --tint: color-mix(in srgb, #a4ae8f 50%, #ffffff 50%); --ink: #2c241c; }\n"),
            [""; 0]
        );
    }

    /// Catches indented `.sass` declarations scanning past line end, breaking named colours and leaking ordinary rules.
    #[test]
    fn colour_drift_ends_indented_sass_declarations_at_newline() {
        let root = tmp();
        write(&root, "src/tokens.sass", "$white: white\n$ink: #2c241c\n");
        let design = "---\ncolors:\n  white: \"#ffffff\"\n  ink: \"#2c241c\"\n---\n# D\n\nTokens: `src/tokens.sass`.\n";
        assert!(super::check_design_colour_drift(Some(design), Some(&format!("{root}/DESIGN.md")), &root, None).is_empty());

        assert_eq!(
            lost_colours("src/tokens.sass", "$tint: #112233\n$ink: #2c241c\n.card\n  color: #d2d7c7\n"),
            ["tint #d2d7c7"]
        );
        // Multi-line parenthesized Sass maps still span newlines inside parens without leaking rules after them.
        assert_eq!(
            lost_colours("src/tokens.sass", "$palette: (\n  tint: rgb(210 215 199),\n  ink: #2c241c\n)\n.card\n  color: #000\n"),
            [""; 0]
        );
    }

    /// Catches CSS `!important` and Sass `!default`/`!global` hiding a declared named colour.
    #[test]
    fn colour_drift_strips_declaration_flags_from_named_colours() {
        let lost = |name: &str, tokens: &str| {
            let root = tmp();
            write(&root, name, tokens);
            let design = format!("---\ncolors:\n  white: \"#ffffff\"\n  ink: \"#2c241c\"\n---\n# D\n\nTokens: `{name}`.\n");
            super::check_design_colour_drift(Some(&design), Some(&format!("{root}/DESIGN.md")), &root, None).len()
        };
        assert_eq!(lost("src/tokens.scss", "$white: white !default;\n$ink: #2c241c;\n"), 0);
        assert_eq!(lost("src/tokens.scss", "$white: white !global;\n$ink: #2c241c;\n"), 0);
        assert_eq!(lost("src/tokens.scss", "$white: white !default !global;\n$ink: #2c241c;\n"), 0);
        assert_eq!(lost("src/tokens.css", ":root { --white: white !important; --ink: #2c241c; }\n"), 0);
        assert_eq!(lost("src/tokens.sass", "$white: white !default\n$ink: #2c241c\n"), 0);
    }

    /// Catches a JS/TS ternary expression misclassifying a named colour string before `:` as an object key.
    #[test]
    fn colour_drift_reads_named_colours_in_js_ternaries() {
        let lost = |name: &str, tokens: &str| {
            let root = tmp();
            write(&root, name, tokens);
            let design = format!("---\ncolors:\n  white: \"#ffffff\"\n  ink: \"#2c241c\"\n---\n# D\n\nTokens: `{name}`.\n");
            super::check_design_colour_drift(Some(&design), Some(&format!("{root}/DESIGN.md")), &root, None).len()
        };
        assert_eq!(lost("src/theme.ts", "export const theme = { bg: dark ? 'white' : 'black', ink: '#2c241c' };\n"), 0);
        assert_eq!(lost("src/theme.ts", "export const theme = { bg: a ? b ? 'gray' : 'white' : 'black', ink: '#2c241c' };\n"), 0);
        // Object keys named after colours still do not count as declared colour values.
        assert_eq!(lost("src/theme.ts", "export const theme = { 'white': '#fefae0', ink: '#2c241c' };\n"), 1);
    }

    /// Catches named colours inside Sass and Less maps being dropped because `named_color` saw the whole map.
    #[test]
    fn colour_drift_reads_named_colours_in_sass_and_less_maps() {
        let lost = |name: &str, tokens: &str| {
            let root = tmp();
            write(&root, name, tokens);
            let design = format!("---\ncolors:\n  paper: white\n  ink: \"#2c241c\"\n---\n# D\n\nTokens: `{name}`.\n");
            super::check_design_colour_drift(Some(&design), Some(&format!("{root}/DESIGN.md")), &root, None).len()
        };
        assert_eq!(lost("src/tokens.scss", "$palette: (paper: white, ink: #2c241c);\n"), 0);
        assert_eq!(lost("src/tokens.less", "@palette: { paper: white; ink: #2c241c; };\n"), 0);
        assert_eq!(lost("src/tokens.scss", "$palette: (\n  paper: white,\n  ink: #2c241c,\n) !default;\n"), 0);
        assert_eq!(lost("src/tokens.scss", "$palette: (\n  paper: white,\n  ink: #2c241c,\n) !global;\n"), 0);
        assert_eq!(lost("src/tokens.scss", "$themes: (light: (paper: white, ink: #2c241c)) !default;\n"), 0);
        // Quotes inside map keys/values must neither hide real named colours nor fabricate missing ones.
        assert_eq!(lost("src/tokens.scss", "$palette: (note: \"hi (there\", paper: white, ink: #2c241c);\n"), 0);
        assert_eq!(lost("src/tokens.scss", "$palette: (\"https://example.com\": white, ink: #2c241c);\n"), 0);
        let fabricated = |tokens: &str| {
            let root = tmp();
            write(&root, "src/tokens.scss", tokens);
            let design = "---\ncolors:\n  brand: red\n  ink: \"#2c241c\"\n---\n# D\n\nTokens: `src/tokens.scss`.\n";
            super::check_design_colour_drift(Some(design), Some(&format!("{root}/DESIGN.md")), &root, None).len()
        };
        assert_eq!(fabricated("$palette: (note: \"foo, x: red, bar\", ink: #2c241c);\n"), 1);
        assert_eq!(fabricated("$palette: (\"a:red!x\": #123456, ink: #2c241c);\n"), 1);
    }

    /// Catches `color-mix()` in different colour spaces comparing equal because `parse_color_mix` mixes RGB channels directly.
    #[test]
    fn colour_drift_does_not_equate_different_color_mix_spaces() {
        let drift = |design_mix: &str, css: &str| {
            let root = tmp();
            write(&root, "src/tokens.css", css);
            let design = format!("---\ncolors:\n  mix: \"{design_mix}\"\n  ink: \"#2c241c\"\n---\n# D\n\nTokens: `src/tokens.css`.\n");
            super::check_design_colour_drift(Some(&design), Some(&format!("{root}/DESIGN.md")), &root, None)
        };
        assert_eq!(
            drift("color-mix(in srgb-linear, #000, #fff)", ":root { --mix: color-mix(in srgb, #000, #fff); --ink: #2c241c; }\n").len(),
            1
        );
        assert_eq!(
            drift("color-mix(in srgb, #000, #fff)", ":root { --mix: color-mix(in srgb-linear, #000, #fff); --ink: #2c241c; }\n").len(),
            1
        );
        assert_eq!(
            drift("color-mix(in srgb-linear, #000, #fff)", ":root { --mix: color-mix(in srgb-linear, #000000, #ffffff); --ink: #2c241c; }\n").len(),
            0
        );
        // Nested non-sRGB color-mix() inside an outer `in srgb` mix must not falsely match pure `in srgb`.
        assert_eq!(
            drift(
                "color-mix(in srgb, color-mix(in srgb, #000, #fff), #fff)",
                ":root { --m: color-mix(in srgb, color-mix(in oklch, #000, #fff), #fff); --ink: #2c241c; }\n"
            ).len(),
            1
        );
        assert_eq!(
            drift("#c0c0c0", ":root { --m: color-mix(in srgb, color-mix(in srgb, #000, #fff), #fff); --ink: #2c241c; }\n").len(),
            0
        );
    }

    /// Package names, Tailwind utilities, file-name patterns and formats are not files; names resolve from the repo
    /// root as well as beside DESIGN.md; a genuinely missing file (or a missing path under a real directory) is still named.
    #[test]
    fn design_dead_paths_skip_names_that_are_not_files_and_resolve_from_the_repo_root() {
        use super::check_design_dead_paths;
        let root = tmp();
        write(&root, ".claude/skills/design-system/references/x.md", "");
        write(&root, "apps/web/public/covers/a-b.svg", "");
        write(&root, "apps/web/components/ui/Button.tsx", "");
        write(&root, "apps/web/src/main.ts", "");
        let design = "# D\n\n`@phosphor-icons/react` `motion/react` `white/70` `hover:bg-bg-sunken/50` `focus-visible:ring-ring/65` `ring-ring/65` `text-muted-foreground/60` `public/covers/{type}-{subject}.svg` `current/max` `412/50,000` `16px/1.5` `@fontsource/inter/400.css` `gone/thing`\n`apps/web` `.claude/skills/design-system/references/` `.claude/skills/design-system/references/x.md` `public/covers/a-b.svg` `components/ui/Button.tsx` `src/`\n`components/ui/DoesNotExist.tsx` `src/gone` `gone/File.tsx`\n";
        let path = format!("{root}/apps/web/DESIGN.md");
        let dead = check_design_dead_paths(Some(design), Some(&path), &root, Some(&root));
        assert_eq!(dead.iter().map(|f| f.summary.as_str()).collect::<Vec<_>>(), ["apps/web/DESIGN.md names files that no longer exist: `components/ui/DoesNotExist.tsx`, `src/gone`, `gone/File.tsx`."]);
        // Resolved beside DESIGN.md alone, the repo-root file is taken for a dead one.
        let alone = check_design_dead_paths(Some(design), Some(&path), &root, None);
        assert!(alone[0].summary.contains("`.claude/skills/design-system/references/x.md`"), "{}", alone[0].summary);
        // Colour drift reads a token file found only at the repo root, and the one beside DESIGN.md wins when both exist.
        use super::check_design_colour_drift;
        let colours = "---\ncolors:\n  brand: \"#c8552b\"\n  gold: \"#d4af37\"\n---\n# D\n\nTokens: `styles/tokens.css`.\n";
        let drift = |root: &str| check_design_colour_drift(Some(colours), Some(&path), root, Some(root)).iter().map(|f| f.summary.clone()).collect::<Vec<_>>();
        write(&root, "styles/tokens.css", ":root { --brand: #c8552b; }\n");
        assert_eq!(drift(&root), ["apps/web/DESIGN.md declares a colour the token files it names no longer contain: `gold #d4af37`."]);
        write(&root, "apps/web/styles/tokens.css", ":root { --gold: #d4af37; }\n");
        assert_eq!(drift(&root), ["apps/web/DESIGN.md declares a colour the token files it names no longer contain: `brand #c8552b`."]);
    }

    #[test]
    fn hook_script_missing_resolves_launcher_and_legacy_forms() {
        let root = tmp();
        // Launcher form pointing at a launcher that exists: no finding.
        write(&root, ".claude/skills/impeccable/scripts/impeccable", "#!/bin/sh\n");
        write(
            &root,
            ".claude/settings.local.json",
            r#"{"hooks":{"PostToolUse":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/impeccable\" hook"}]}]}}"#,
        );
        assert!(check_hook_installation(&root, None, "claude-code", None).is_empty());

        // Launcher form pointing at a missing launcher: reported.
        write(
            &root,
            ".claude/settings.local.json",
            r#"{"hooks":{"PostToolUse":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PROJECT_DIR}/.other/skills/impeccable/scripts/impeccable\" hook"}]}]}}"#,
        );
        let f = check_hook_installation(&root, None, "claude-code", None);
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!(f[0].id, "hook-script-missing");

        // Legacy .mjs form is still resolved: reported when the script is gone.
        write(
            &root,
            ".claude/settings.local.json",
            r#"{"hooks":{"PostToolUse":[{"hooks":[{"type":"command","command":"node \"${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/hook.mjs\""}]}]}}"#,
        );
        let f = check_hook_installation(&root, None, "claude-code", None);
        assert_eq!(f.len(), 1, "{f:?}");
        write(&root, ".claude/skills/impeccable/scripts/hook.mjs", "");
        assert!(check_hook_installation(&root, None, "claude-code", None).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn spent_build_artifacts_report_what_is_left_of_the_recorded_list() {
        let root = tmp();
        let rm = |rel: &str| std::fs::remove_file(std::path::Path::new(&root).join(rel)).unwrap();
        // A comp from a later round is on disk but was never recorded as spent.
        for rel in [".impeccable/mocks/comp-2.png", ".impeccable/review/diff/hero/side-by-side.png", ".impeccable/mocks/decision/next.png"] {
            write(&root, rel, "x");
        }
        assert!(check_spent_build_artifacts(&root).is_empty(), "no state");
        write(&root, ".impeccable/build/state.json", r#"{"finish":{"disposition":"fix"}}"#);
        assert!(check_spent_build_artifacts(&root).is_empty(), "no recorded ship");
        // Entries outside the two runtime directories are never named, even when they exist.
        write(&root, "src/app.css", "x");
        write(&root, ".impeccable/build/state.json", r#"{"finish":{"disposition":"ship","spent":["src/app.css",".impeccable/mocks/../../src/app.css"]}}"#);
        assert!(check_spent_build_artifacts(&root).is_empty(), "outside paths");
        write(&root, ".impeccable/build/state.json", r#"{"finish":{"disposition":"ship","spent":[".impeccable/mocks/comp-2.png",".impeccable/mocks/comp-3.png",".impeccable/review/diff/hero/side-by-side.png"]}}"#);
        let f = check_spent_build_artifacts(&root);
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!((f[0].id.as_str(), f[0].severity), ("spent-build-artifacts", "mention"));
        assert_eq!(f[0].path.as_deref(), Some(".impeccable/mocks, .impeccable/review"));
        assert!(f[0].summary.ends_with(" 2 rejected comp, gate diff, or capture file(s) that nothing reads any more: `.impeccable/mocks/comp-2.png`, `.impeccable/review/diff/hero/side-by-side.png`."), "{}", f[0].summary);
        rm(".impeccable/mocks/comp-2.png");
        rm(".impeccable/review/diff/hero/side-by-side.png");
        assert!(check_spent_build_artifacts(&root).is_empty(), "all deleted");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cursor_gate_is_an_auto_finding_and_the_post_edit_hook_is_not() {
        let root = tmp();
        write(&root, ".cursor/skills/impeccable/scripts/impeccable", "#!/bin/sh\n");
        write(&root, ".cursor/hooks.json", r#"{"version":1,"hooks":{"preToolUse":[{"command":"\".cursor/skills/impeccable/scripts/impeccable\" hook-before-edit","timeout":5}]}}"#);
        let f = check_hook_installation(&root, None, "cursor", None);
        assert_eq!(f.len(), 1, "{:?}", f.iter().map(|x| &x.id).collect::<Vec<_>>());
        assert_eq!(f[0].id, "cursor-hook-pre-edit-gate");
        assert_eq!(f[0].severity, "auto");
        write(&root, ".cursor/hooks.json", r#"{"version":1,"hooks":{"postToolUse":[{"command":"\".cursor/skills/impeccable/scripts/impeccable\" hook","matcher":"^Write$","timeout":5}]}}"#);
        assert!(check_hook_installation(&root, None, "cursor", None).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn user_scope_claude_hook_is_checked_from_home() {
        let root = tmp();
        let project = crate::jsp::join(&[&root, "project"]);
        let home = crate::jsp::join(&[&root, "home"]);
        std::fs::create_dir_all(&project).unwrap();
        let launcher = crate::jsp::join(&[
            &home,
            ".claude",
            "skills",
            "impeccable",
            "scripts",
            "impeccable",
        ]);
        let manifest = crate::jsp::join(&[&home, ".claude", "settings.json"]);
        write(&home, ".claude/skills/impeccable/scripts/impeccable", "#!/bin/sh\n");
        write(
            &home,
            ".claude/settings.json",
            &serde_json::json!({
                "hooks": {
                    "PostToolUse": [{
                        "hooks": [{
                            "type": "command",
                            "command": format!("\"{launcher}\" hook"),
                        }],
                    }],
                },
            })
            .to_string(),
        );
        write(
            &home,
            ".claude/settings.local.json",
            r#"{"hooks":{"PostToolUse":[{"hooks":[{"type":"command","command":"\"/missing/user-local/impeccable\" hook"}]}]}}"#,
        );
        assert!(check_hook_installation(&project, None, "claude-code", Some(&manifest)).is_empty());

        std::fs::remove_file(&launcher).unwrap();
        let findings = check_hook_installation(&project, None, "claude-code", Some(&manifest));
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].id, "hook-script-missing");
        assert!(findings[0].fix.starts_with("Reinstall with `impeccable update --user`"), "{:?}", findings[0].fix);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn antigravity_named_hook_resolves_relative_launcher_from_manifest_dir() {
        let root = tmp();
        write(&root, ".agent/skills/impeccable/scripts/impeccable", "#!/bin/sh\n");
        let cmd = "\"../.agent/skills/impeccable/scripts/impeccable\" hook";
        write(
            &root,
            ".agents/hooks.json",
            &serde_json::json!({"impeccable": {"Stop": [{"type": "command", "command": cmd}]}}).to_string(),
        );
        // The launcher exists one level up from `.agents/`, where Antigravity
        // runs the command; resolving it from the project root would miss it.
        assert!(check_hook_installation(&root, None, "antigravity", None).is_empty());
        std::fs::remove_file(crate::jsp::join(&[&root, ".agent/skills/impeccable/scripts/impeccable"])).unwrap();
        let findings = check_hook_installation(&root, None, "antigravity", None);
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].id, "hook-script-missing");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn user_scope_codex_hook_is_checked_from_codex_home() {
        let root = tmp();
        let project = crate::jsp::join(&[&root, "project"]);
        let home = crate::jsp::join(&[&root, "home"]);
        std::fs::create_dir_all(&project).unwrap();
        let launcher = crate::jsp::join(&[&home, ".agents", "skills", "impeccable", "scripts", "impeccable"]);
        let manifest = crate::jsp::join(&[&root, "codex-home", "hooks.json"]);
        write(&home, ".agents/skills/impeccable/scripts/impeccable", "#!/bin/sh\n");
        write(
            &root,
            "codex-home/hooks.json",
            &serde_json::json!({
                "hooks": {
                    "Stop": [{
                        "hooks": [{
                            "type": "command",
                            "command": format!("[ ! -f '{launcher}' ] || '{launcher}' hook"),
                        }],
                    }],
                },
            })
            .to_string(),
        );
        assert!(check_hook_installation(&project, None, "codex", Some(&manifest)).is_empty());

        std::fs::remove_file(&launcher).unwrap();
        let findings = check_hook_installation(&project, None, "codex", Some(&manifest));
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].id, "hook-script-missing");
        assert!(findings[0].fix.contains("by hand"), "{:?}", findings[0].fix);
        let _ = std::fs::remove_dir_all(&root);
    }
}
