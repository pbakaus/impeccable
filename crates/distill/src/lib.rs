//! `impeccable detect --fix`: deterministic, zero-token slop rewriter.
//!
//! Removes mechanical AI-slop findings that `impeccable detect` itself reports
//! through the engine's own HTML5 parse, CSS Syntax Level 3 tokenizer, and
//! cascade — on the same paths and with the same config, scope, and inline
//! ignores. Never edits via raw-text regexes, and never without proving a
//! rewrite is safe.
//!
//! Enabled by default:
//! - `codex-grid-background`
//! - `dark-glow`
//! - `extreme-negative-tracking`
//! - `gradient-text`
//! - `radial-halo`
//! - `radial-spotlight-glow`
//!
//! Defaults to dry-run (prints unified diffs to stdout and a summary to stderr;
//! never mutates files unless `--write` is explicitly passed).

pub mod css_spans;
pub mod edit;
pub mod guards;
pub mod html_spans;
pub mod rendered;
pub mod rewrite_css;
pub mod rewrite_html;
pub mod rewrite_jsx;

use crate::edit::{apply_span_edits, unified_diff, FileOutcome, RunOutcome, RunSummary, SkipRecord, SpanEdit};
use impeccable_common::Io;
use impeccable_core::registry::{filter_by_scopes, rule_scopes};
use impeccable_detect::config::{
    filter_detection_findings, read_detection_config, should_ignore_detection_file, DetectionConfig,
};
use impeccable_detect::design_system::{load_design_system_for_target, DesignSystemCache};
use impeccable_detect::file_system::{uses_html_engine, walk_dir_reporting};
use impeccable_detect::github_annotations::is_advisory;
use impeccable_detect::jsp;
use impeccable_html::cascade::{build_static_style_map, collect_static_css_text};
use impeccable_html::dom::StaticDocument;
use impeccable_html::{DesignSystemHook, DetectDesignSystemHook};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const SUPPORTED_EXTS: &[&str] = &["html", "htm", "css", "jsx", "tsx", "vue", "svelte"];

#[cfg(test)]
const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "dist",
    "build",
    "target",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".impeccable",
    ".cache",
];

#[derive(Debug, Clone)]
pub struct DistillOptions {
    pub paths: Vec<PathBuf>,
    pub write: bool,
    pub rules: Option<HashSet<String>>,
    pub json: bool,
    pub quiet: bool,
    pub cwd: Option<PathBuf>,
    pub home: Option<PathBuf>,
    pub config_enabled: bool,
    pub inline_ignores_enabled: bool,
    pub design_system_enabled: bool,
    pub no_advisory: bool,
    pub scopes: Vec<String>,
    pub changed: bool,
    pub rendered: Option<PathBuf>,
}

impl Default for DistillOptions {
    fn default() -> Self {
        Self {
            paths: Vec::new(),
            write: false,
            rules: None,
            json: false,
            quiet: false,
            cwd: None,
            home: None,
            config_enabled: true,
            inline_ignores_enabled: true,
            design_system_enabled: true,
            no_advisory: false,
            scopes: Vec::new(),
            changed: false,
            rendered: None,
        }
    }
}

fn is_url_target(arg: &str) -> bool {
    let lower = arg.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("file://")
}

/// CLI entry point for `impeccable detect --fix`.
pub fn run_detect_fix(args_in: &[String], io: &mut Io) -> i32 {
    let mut args: Vec<String> = args_in
        .iter()
        .map(|a| match a.as_str() {
            "-json" => "--json".to_string(),
            _ => a.clone(),
        })
        .collect();
    if args.first().map(String::as_str) == Some("detect") {
        args.remove(0);
    }

    let mut targets: Vec<String> = Vec::new();
    let mut write = false;
    let mut explicit_dry_run = false;
    let mut rules: HashSet<String> = HashSet::new();
    let mut scopes: Vec<String> = Vec::new();
    let mut json = false;
    let mut quiet = false;
    let mut changed = false;
    let mut config_enabled = true;
    let mut no_inline_ignores = false;
    let mut no_design_system = false;
    let mut no_advisory = false;
    let mut rendered: Option<String> = None;

    let scopes_valid = rule_scopes().join(", ");
    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => {
                io.out(impeccable_detect::cli::USAGE);
                return 0;
            }
            "--fix" => {}
            "--dry-run" => {
                explicit_dry_run = true;
            }
            "--write" => {
                write = true;
            }
            "--json" => {
                json = true;
            }
            "--quiet" => {
                quiet = true;
            }
            "--changed" => {
                changed = true;
            }
            "--no-config" => {
                config_enabled = false;
            }
            "--no-inline-ignores" => {
                no_inline_ignores = true;
            }
            "--no-design-system" => {
                no_design_system = true;
            }
            "--no-advisory" => {
                no_advisory = true;
            }
            "--rule" => {
                i += 1;
                let Some(val) = args.get(i) else {
                    io.err("Error: --rule requires a rule id\n");
                    return 1;
                };
                if val.starts_with("--") {
                    io.err("Error: --rule requires a rule id\n");
                    return 1;
                }
                let mut added = false;
                for part in val.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() {
                        rules.insert(trimmed.to_string());
                        added = true;
                    }
                }
                if !added {
                    io.err("Error: --rule requires a rule id\n");
                    return 1;
                }
            }
            a if a.starts_with("--rule=") => {
                let val = &a["--rule=".len()..];
                let mut added = false;
                for part in val.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() {
                        rules.insert(trimmed.to_string());
                        added = true;
                    }
                }
                if !added {
                    io.err("Error: --rule requires a rule id\n");
                    return 1;
                }
            }
            "--rendered" => {
                if rendered.is_some() {
                    io.err("Error: --rendered may only be specified once\n");
                    return 1;
                }
                i += 1;
                let Some(val) = args.get(i) else {
                    io.err("Error: --rendered requires a directory path\n");
                    return 1;
                };
                if val.is_empty() || val.starts_with("--") {
                    io.err("Error: --rendered requires a directory path\n");
                    return 1;
                }
                rendered = Some(val.clone());
            }
            a if a.starts_with("--rendered=") => {
                if rendered.is_some() {
                    io.err("Error: --rendered may only be specified once\n");
                    return 1;
                }
                let val = a["--rendered=".len()..].trim();
                if val.is_empty() {
                    io.err("Error: --rendered requires a directory path\n");
                    return 1;
                }
                rendered = Some(val.to_string());
            }
            "--scope" => {
                i += 1;
                let parsed: Vec<String> = match args.get(i) {
                    Some(v) if !v.starts_with("--") => v
                        .split(',')
                        .map(|s| impeccable_core::js::trim(s).to_string())
                        .filter(|s| !s.is_empty())
                        .collect(),
                    _ => Vec::new(),
                };
                if parsed.is_empty() {
                    io.err(&format!(
                        "Error: --scope requires a value. Valid scopes: {scopes_valid}\n"
                    ));
                    return 1;
                }
                scopes.extend(parsed);
            }
            a if a.starts_with("--scope=") => {
                let val = &a["--scope=".len()..];
                let parsed: Vec<String> = val
                    .split(',')
                    .map(|s| impeccable_core::js::trim(s).to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                if parsed.is_empty() {
                    io.err(&format!(
                        "Error: --scope requires a value. Valid scopes: {scopes_valid}\n"
                    ));
                    return 1;
                }
                scopes.extend(parsed);
            }
            "--github"
            | "--sarif"
            | "--list-rules"
            | "--before"
            | "--kept"
            | "--report-unused-ignores"
            | "--cdp"
            | "--target"
            | "--viewport" => {
                io.err(&format!("Error: --fix cannot be combined with {arg}\n"));
                return 1;
            }
            a if a.starts_with("--cdp=")
                || a.starts_with("--target=")
                || a.starts_with("--viewport=") =>
            {
                let flag = a.split('=').next().unwrap_or(a);
                io.err(&format!("Error: --fix cannot be combined with {flag}\n"));
                return 1;
            }
            a if a.starts_with("--") => {
                io.err(&format!("Error: unknown option \"{a}\"\n"));
                return 1;
            }
            target => {
                targets.push(target.to_string());
            }
        }
        i += 1;
    }

    let valid_scopes = rule_scopes();
    let unknown_scopes: Vec<&str> = scopes
        .iter()
        .map(String::as_str)
        .filter(|s| !valid_scopes.contains(s))
        .collect();
    if !unknown_scopes.is_empty() {
        io.err(&format!(
            "Error: unknown --scope value(s): {}. Valid scopes: {scopes_valid}\n",
            unknown_scopes.join(", ")
        ));
        return 1;
    }

    if changed && !targets.is_empty() {
        io.err("Error: --changed scans the files git reports as changed and takes no file, URL, or --cdp targets\n");
        return 1;
    }

    for t in &targets {
        if is_url_target(t) {
            io.err(&format!(
                "Error: --fix only works on local files and directories (got \"{t}\")\n"
            ));
            return 1;
        }
    }

    if explicit_dry_run {
        write = false;
    }

    let paths: Vec<PathBuf> = if changed {
        Vec::new()
    } else if targets.is_empty() {
        vec![io.cwd.clone()]
    } else {
        targets
            .iter()
            .map(|t| {
                let p = PathBuf::from(t);
                if p.is_absolute() { p } else { io.cwd.join(p) }
            })
            .collect()
    };

    let inline_ignores_enabled = config_enabled && !no_inline_ignores;
    let design_system_enabled = config_enabled && !no_design_system;

    let rendered_path = rendered.map(|r| {
        let p = PathBuf::from(&r);
        if p.is_absolute() { p } else { io.cwd.join(p) }
    });

    let opts = DistillOptions {
        paths,
        write,
        rules: (!rules.is_empty()).then_some(rules),
        json,
        quiet,
        cwd: Some(io.cwd.clone()),
        home: io.home().map(PathBuf::from),
        config_enabled,
        inline_ignores_enabled,
        design_system_enabled,
        no_advisory,
        scopes,
        changed,
        rendered: rendered_path,
    };

    match execute(&opts) {
        Ok(outcome) => {
            if opts.json {
                let text = serde_json::to_string_pretty(&outcome).unwrap_or_else(|_| "{}".into());
                io.out(&format!("{text}\n"));
            } else if opts.changed && outcome.summary.files_scanned == 0 {
                if !opts.quiet {
                    io.err("No changed UI files to fix.\n");
                }
            } else {
                render_text_outcome(&outcome, opts.quiet, io);
            }
            0
        }
        Err(msg) => {
            if msg.starts_with("Error:") {
                io.err(&msg);
                if !msg.ends_with('\n') {
                    io.err("\n");
                }
            } else {
                io.err(&format!("Error: {msg}\n"));
            }
            1
        }
    }
}

struct DetectContext {
    cwd: String,
    home: String,
    config: DetectionConfig,
    inline_ignores_enabled: bool,
    design_system_enabled: bool,
    no_advisory: bool,
    scopes: Vec<String>,
    ds_cache: DesignSystemCache,
}

impl DetectContext {
    fn from_options(opts: &DistillOptions) -> Self {
        let cwd = opts
            .cwd
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .or_else(|| {
                opts.paths.first().and_then(|p| {
                    let dir = if p.is_dir() { p.as_path() } else { p.parent()? };
                    Some(dir.to_string_lossy().into_owned())
                })
            })
            .unwrap_or_else(|| ".".to_string());
        let home = opts
            .home
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let config = if opts.config_enabled {
            read_detection_config(&cwd)
        } else {
            DetectionConfig::raw()
        };
        let design_system_enabled =
            opts.config_enabled && opts.design_system_enabled && config.design_system_not_disabled();
        let inline_ignores_enabled = opts.config_enabled && opts.inline_ignores_enabled;
        Self {
            cwd,
            home,
            config,
            inline_ignores_enabled,
            design_system_enabled,
            no_advisory: opts.no_advisory,
            scopes: opts.scopes.clone(),
            ds_cache: DesignSystemCache::new(),
        }
    }

    fn raw_with_inline_ignores(inline_ignores_enabled: bool) -> Self {
        Self {
            cwd: ".".to_string(),
            home: String::new(),
            config: DetectionConfig::raw(),
            inline_ignores_enabled,
            design_system_enabled: false,
            no_advisory: false,
            scopes: Vec::new(),
            ds_cache: DesignSystemCache::new(),
        }
    }
}

struct LinkedHtmlPage {
    html_canon: PathBuf,
    html_path: String,
    html_source: String,
    link_span: (usize, usize),
    doc: StaticDocument,
    before_counts: HashMap<String, usize>,
    /// Sibling local stylesheets linked by the same HTML page (excluding this
    /// page's own `css_canon`), so shared custom properties, keyframes, and
    /// overlay class names used in another stylesheet are never deleted.
    sibling_css_sources: Vec<String>,
}

/// Run the exact `impeccable detect` static pipeline (HTML or text engine,
/// design system, inline ignores, `detector.ignoreRules` / `ignoreFiles` /
/// `ignoreValues`, `--scope`, and `--no-advisory`) and return per-rule counts
/// for findings `detect` itself reports.
fn detect_reported_rule_counts(
    source: &str,
    path_str: &str,
    ext: &str,
    ctx: &mut DetectContext,
) -> HashMap<String, usize> {
    let ds = if ctx.design_system_enabled {
        load_design_system_for_target(path_str, Some(&mut ctx.ds_cache), &ctx.cwd, &ctx.home)
    } else {
        None
    };
    let use_html = matches!(ext, "html" | "htm") || uses_html_engine(path_str, &ctx.config.extensions);
    let mut findings = if use_html {
        let text_analyzers = |html: &str, fp: &str| {
            impeccable_detect::detect_text::run_text_content_analyzers(html, fp, None)
        };
        let ds_hook = ds.as_deref().map(|d| DetectDesignSystemHook { design_system: d });
        let cwd_ref = ctx.cwd.as_str();
        let cfg_ref = &ctx.config;
        let ignored_sheet = |p: &str| should_ignore_detection_file(p, cwd_ref, cfg_ref);
        let opts = impeccable_html::DetectHtmlOptions {
            inline_ignores_disabled: !ctx.inline_ignores_enabled,
            design_system: ds_hook.as_ref().map(|h| h as &dyn DesignSystemHook),
            text_content_analyzers: Some(&text_analyzers),
            ignored_linked_stylesheet: Some(&ignored_sheet),
            ..Default::default()
        };
        impeccable_html::detect_html_source(source, Path::new(path_str), &opts)
    } else {
        let opts = impeccable_detect::detect_text::TextOptions {
            design_system: ds.as_deref(),
            inline_ignores: ctx.inline_ignores_enabled,
            ..Default::default()
        };
        impeccable_detect::detect_text::detect_text(source, path_str, &opts)
    };
    findings = filter_detection_findings(findings, &ctx.config);
    if !ctx.scopes.is_empty() {
        let scope_refs: Vec<&str> = ctx.scopes.iter().map(String::as_str).collect();
        findings = filter_by_scopes(findings, &scope_refs, |f| f.antipattern.as_str());
    }
    if ctx.no_advisory {
        findings.retain(|f| !is_advisory(f));
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    for f in findings {
        if f.category.as_deref() == Some("slop") {
            *counts.entry(f.antipattern).or_insert(0) += 1;
        }
    }
    counts
}

fn splice_inline_css(html_source: &str, link_span: (usize, usize), css: &str) -> String {
    let safe_css = css.replace("</style", "<\\/style");
    let mut out = String::with_capacity(html_source.len() + safe_css.len() + 20);
    out.push_str(&html_source[..link_span.0]);
    out.push_str("<style>");
    out.push_str(&safe_css);
    out.push_str("</style>");
    out.push_str(&html_source[link_span.1..]);
    out
}

fn canonical_or_raw(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Build a map from canonicalized `.css` path -> referencing HTML pages (parsed
/// with cascaded styles and exact baseline slop counts) so linked stylesheets
/// are verified against their real page DOMs while unlinked CSS is skipped.
fn build_linked_css_index(
    files_to_scan: &[PathBuf],
    detect_ctx: &mut DetectContext,
) -> HashMap<PathBuf, Vec<LinkedHtmlPage>> {
    let css_set: HashSet<PathBuf> = files_to_scan
        .iter()
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("css"))
        })
        .map(|p| canonical_or_raw(p))
        .collect();
    let mut map: HashMap<PathBuf, Vec<LinkedHtmlPage>> = HashMap::new();
    if css_set.is_empty() {
        return map;
    }

    for html_file in files_to_scan {
        let is_html = html_file
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"));
        if !is_html {
            continue;
        }
        let Ok(html_source) = std::fs::read_to_string(html_file) else {
            continue;
        };
        let html_dir = html_file.parent().unwrap_or_else(|| Path::new("."));
        let html_path = html_file.to_string_lossy().into_owned();
        let index = html_spans::scan_html_source(&html_source);

        // Find every local `<link rel="stylesheet" href="...">` resolving to a CSS file in `files_to_scan`.
        let mut matched_links: Vec<(PathBuf, (usize, usize))> = Vec::new();
        for el in &index.elements {
            if el.tag_lower != "link" {
                continue;
            }
            let is_stylesheet = el
                .attr("rel")
                .is_some_and(|a| a.value.to_ascii_lowercase().contains("stylesheet"));
            if !is_stylesheet {
                continue;
            }
            let Some(href_attr) = el.attr("href") else {
                continue;
            };
            let href = href_attr.value.trim();
            if href.is_empty()
                || href.starts_with("http://")
                || href.starts_with("https://")
                || href.starts_with("//")
                || href.starts_with("data:")
            {
                continue;
            }
            let clean_href = href.split(['?', '#']).next().unwrap_or(href);
            let candidate = html_dir.join(clean_href);
            let candidate_str = candidate.to_string_lossy();
            if should_ignore_detection_file(&candidate_str, &detect_ctx.cwd, &detect_ctx.config) {
                continue;
            }
            let canon = canonical_or_raw(&candidate);
            if css_set.contains(&canon) {
                matched_links.push((canon, (el.full_start, el.full_end)));
            }
        }
        if matched_links.is_empty() {
            continue;
        }

        let before_counts =
            detect_reported_rule_counts(&html_source, &html_path, "html", detect_ctx);
        let html_canon = canonical_or_raw(html_file);
        // Also collect every local stylesheet text linked by this page (even those
        // outside `files_to_scan`) so sibling CSS files protect shared vars/classes/keyframes.
        let mut all_page_links: Vec<(PathBuf, String)> = Vec::new();
        for el in &index.elements {
            if el.tag_lower != "link" {
                continue;
            }
            if !el
                .attr("rel")
                .is_some_and(|a| a.value.to_ascii_lowercase().contains("stylesheet"))
            {
                continue;
            }
            let Some(href_attr) = el.attr("href") else {
                continue;
            };
            let href = href_attr.value.trim();
            if href.is_empty()
                || href.starts_with("http://")
                || href.starts_with("https://")
                || href.starts_with("//")
                || href.starts_with("data:")
            {
                continue;
            }
            let clean_href = href.split(['?', '#']).next().unwrap_or(href);
            let candidate = html_dir.join(clean_href);
            let canon = canonical_or_raw(&candidate);
            if !all_page_links.iter().any(|(c, _)| c == &canon) {
                if let Ok(text) = std::fs::read_to_string(&candidate) {
                    all_page_links.push((canon, text));
                }
            }
        }
        for (css_canon, link_span) in matched_links {
            let mut doc = StaticDocument::parse(&html_source);
            let (css, _) = collect_static_css_text(&doc, html_dir, None, &html_path, None, None);
            build_static_style_map(&mut doc, &css, None, &html_path);
            let sibling_css_sources: Vec<String> = all_page_links
                .iter()
                .filter(|(c, _)| c != &css_canon)
                .map(|(_, text)| text.clone())
                .collect();
            map.entry(css_canon).or_default().push(LinkedHtmlPage {
                html_canon: html_canon.clone(),
                html_path: html_path.clone(),
                html_source: html_source.clone(),
                link_span,
                doc,
                before_counts: before_counts.clone(),
                sibling_css_sources,
            });
        }
    }
    map
}

/// Proven-clean deterministic mechanical slop rules enabled by default in `detect --fix`.
pub const DEFAULT_RULES: &[&str] = &[
    "codex-grid-background",
    "dark-glow",
    "extreme-negative-tracking",
    "gradient-text",
    "radial-halo",
    "radial-spotlight-glow",
];

/// Experimental rules that stay OFF by default and require explicit `--rule <id>`.
pub const EXPERIMENTAL_RULES: &[&str] = &[];

/// Full allowlist of rules accepted by `detect --fix`.
/// Every other slop rule (hero-eyebrow-chip, pulsing-dot, repeating-stripes-gradient,
/// side-tab, border-accent-on-rounded, em-dash-overuse, bounce-easing,
/// kicker-above-heading, blinking-cursor, plus creative/style rules) is intentionally
/// left to the model.
pub const ALLOWED_RULES: &[&str] = &[
    "codex-grid-background",
    "dark-glow",
    "extreme-negative-tracking",
    "gradient-text",
    "radial-halo",
    "radial-spotlight-glow",
];

fn filter_effective_rules(
    flagged: &HashSet<String>,
    user_rules: Option<&HashSet<String>>,
) -> HashSet<String> {
    match user_rules {
        None => flagged
            .iter()
            .filter(|r| DEFAULT_RULES.contains(&r.as_str()))
            .cloned()
            .collect(),
        Some(requested) => flagged
            .iter()
            .filter(|r| ALLOWED_RULES.contains(&r.as_str()) && requested.contains(r.as_str()))
            .cloned()
            .collect(),
    }
}

struct HtmlCrossFileInfo {
    rewritten: String,
    deleted_text: String,
    primary_rule: String,
}

pub fn execute(opts: &DistillOptions) -> Result<RunOutcome, String> {
    let mut detect_ctx = DetectContext::from_options(opts);
    let mut files_to_scan: Vec<PathBuf> = Vec::new();
    if opts.changed {
        let Some(changed_files) =
            impeccable_detect::changed::changed_ui_files(&detect_ctx.cwd, &detect_ctx.config.extensions)
        else {
            return Err(impeccable_detect::changed::NOT_A_REPO.to_string());
        };
        for f in changed_files {
            let resolved = jsp::resolve(&detect_ctx.cwd, &[&f]);
            if should_ignore_detection_file(&resolved, &detect_ctx.cwd, &detect_ctx.config) {
                continue;
            }
            let p = PathBuf::from(&resolved);
            if std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
                continue;
            }
            if is_supported_file(&p) || uses_html_engine(&resolved, &detect_ctx.config.extensions) {
                files_to_scan.push(p);
            }
        }
    } else {
        for p in &opts.paths {
            let resolved = jsp::resolve(&detect_ctx.cwd, &[&p.to_string_lossy()]);
            let resolved_path = PathBuf::from(&resolved);
            let stat = std::fs::metadata(&resolved_path)
                .map_err(|_| format!("cannot access {}", p.display()))?;
            if stat.is_dir() {
                let mut walk_err: Option<String> = None;
                let walked = walk_dir_reporting(
                    &resolved,
                    &detect_ctx.config.extensions,
                    &mut |dir, err| {
                        if walk_err.is_none() {
                            walk_err = Some(format!("cannot read directory {dir}: {err}"));
                        }
                    },
                );
                if let Some(err) = walk_err {
                    return Err(err);
                }
                for f in walked {
                    if should_ignore_detection_file(&f, &detect_ctx.cwd, &detect_ctx.config) {
                        continue;
                    }
                    let fp = PathBuf::from(&f);
                    if std::fs::symlink_metadata(&fp).is_ok_and(|m| m.file_type().is_symlink()) {
                        continue;
                    }
                    if is_supported_file(&fp)
                        || uses_html_engine(&f, &detect_ctx.config.extensions)
                    {
                        files_to_scan.push(fp);
                    }
                }
            } else if stat.is_file() {
                if should_ignore_detection_file(&resolved, &detect_ctx.cwd, &detect_ctx.config) {
                    continue;
                }
                if is_supported_file(&resolved_path)
                    || uses_html_engine(&resolved, &detect_ctx.config.extensions)
                {
                    files_to_scan.push(resolved_path);
                }
            }
        }
    }
    files_to_scan.sort();
    files_to_scan.dedup();

    // If `--rendered <dir>` is set, validate the directory early and exclude anything
    // inside `<dir>` from `files_to_scan` so `--write` can NEVER mutate rendered artifacts
    // (even when the user scans `.` and `<dir>` is named `out/` or `_site/`).
    let rendered_root_canon: Option<PathBuf> = match opts.rendered.as_ref() {
        Some(dir) => {
            let _ = rendered::walk_rendered_html(dir)?;
            let canon = std::fs::canonicalize(dir).map_err(|e| {
                format!("cannot resolve --rendered directory {}: {e}", dir.display())
            })?;
            files_to_scan.retain(|p| !canonical_or_raw(p).starts_with(&canon));
            Some(canon)
        }
        None => None,
    };

    // Link local stylesheets to their referencing HTML pages BEFORE mutating anything on disk.
    let linked_css = build_linked_css_index(&files_to_scan, &mut detect_ctx);

    // Phase 1 standalone CSS pairing (REN-2876): for `.css` files NOT linked from HTML,
    // pair CSS Modules (`*.module.css`) and imported component/page stylesheets against
    // their importing `.jsx`/`.tsx`/`.astro`/`.vue`/`.svelte` markup.
    let standalone_css_candidates: Vec<PathBuf> = files_to_scan
        .iter()
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("css"))
                && !linked_css.contains_key(&canonical_or_raw(p))
        })
        .cloned()
        .collect();
    let paired_standalone_css =
        impeccable_detect::css_graph::build_paired_standalone_css_for_paths(
            &files_to_scan,
            &standalone_css_candidates,
        );

    // Phase 2 Tier 1 (`--rendered <dir>`, Source Map v3): offline resolution against
    // compiled HTML + CSS source maps in `<rendered_dir>` (strictly read-only).
    let rendered_css_index = match opts.rendered.as_ref() {
        Some(dir) => Some(rendered::build_rendered_css_index(
            dir,
            &standalone_css_candidates,
        )?),
        None => None,
    };

    struct FileResult {
        path: PathBuf,
        orig: String,
        rewritten: String,
        outcome: FileOutcome,
    }

    let mut results: Vec<Option<FileResult>> = (0..files_to_scan.len()).map(|_| None).collect();
    let mut html_canon_to_idx: HashMap<PathBuf, usize> = HashMap::new();
    let mut html_cross_info: HashMap<PathBuf, HtmlCrossFileInfo> = HashMap::new();

    // Pass 1: Process all non-CSS files first so linked stylesheets see post-edit HTML
    // (enabling cross-file orphan `@keyframes` & arbitrary animation utility cleanup).
    for (idx, file) in files_to_scan.iter().enumerate() {
        let ext = file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "css" {
            continue;
        }
        let orig = std::fs::read_to_string(file)
            .map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let path_str = file.to_string_lossy().into_owned();
        let (rewritten, outcome) = process_source_with_context(
            &orig,
            &path_str,
            &ext,
            opts.rules.as_ref(),
            &mut detect_ctx,
        );
        let canon = canonical_or_raw(file);
        if matches!(ext.as_str(), "html" | "htm") {
            html_canon_to_idx.insert(canon.clone(), idx);
            if outcome.changed {
                let mut deleted_text = String::new();
                for e in &outcome.edits {
                    if e.replacement.is_empty() && e.start < e.end && e.end <= orig.len() {
                        deleted_text.push_str(&orig[e.start..e.end]);
                        deleted_text.push('\n');
                    }
                }
                let primary_rule = outcome
                    .edits
                    .first()
                    .map(|e| e.rule.clone())
                    .unwrap_or_default();
                html_cross_info.insert(
                    canon,
                    HtmlCrossFileInfo {
                        rewritten: rewritten.clone(),
                        deleted_text,
                        primary_rule,
                    },
                );
            }
        }
        results[idx] = Some(FileResult {
            path: file.clone(),
            orig,
            rewritten,
            outcome,
        });
    }

    // Pass 2: Process CSS files (with cross-file post-edit HTML awareness).
    // Queue any deleted pure overlay classes (e.g. `.grid-bg` in linked.css) for Pass 3.
    let mut pending_html_overlay_classes: HashMap<PathBuf, Vec<(String, String)>> = HashMap::new();
    for (idx, file) in files_to_scan.iter().enumerate() {
        let ext = file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext != "css" {
            continue;
        }
        let orig = std::fs::read_to_string(file)
            .map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let path_str = file.to_string_lossy().into_owned();
        let canon = canonical_or_raw(file);
        let (rewritten, outcome) = if let Some(pages) = linked_css.get(&canon) {
            let (rew, out) = process_linked_css(
                &orig,
                &path_str,
                pages,
                &html_cross_info,
                opts.rules.as_ref(),
                &mut detect_ctx,
            );
            if out.changed {
                let mut other_css: Vec<String> = Vec::new();
                for p in pages {
                    for s in &p.sibling_css_sources {
                        other_css.push(s.clone());
                    }
                    // Also include `<style>` blocks inside the referencing HTML page.
                    let html = html_cross_info
                        .get(&p.html_canon)
                        .map(|i| i.rewritten.as_str())
                        .unwrap_or(&p.html_source);
                    let h_idx = html_spans::scan_html_source(html);
                    for sb in &h_idx.style_blocks {
                        other_css.push(html[sb.content_start..sb.content_end].to_string());
                    }
                }
                let removed_classes =
                    rewrite_css::extract_deleted_overlay_classes(&orig, &other_css, &out.edits);
                if !removed_classes.is_empty() {
                    for p in pages {
                        let entry = pending_html_overlay_classes
                            .entry(p.html_canon.clone())
                            .or_default();
                        for pair in &removed_classes {
                            if !entry.iter().any(|(c, _)| c == &pair.0) {
                                entry.push(pair.clone());
                            }
                        }
                    }
                }
            }
            (rew, out)
        } else if let Some(binding) = rendered_css_index
            .as_ref()
            .and_then(|idx| idx.bindings.get(&canon))
            .filter(|_| {
                !paired_standalone_css
                    .get(&canon)
                    .is_some_and(|p| p.is_css_module && p.module_closed_world)
            })
        {
            let r_pages = &rendered_css_index.as_ref().unwrap().pages;
            process_rendered_standalone_css(
                &orig,
                &path_str,
                binding,
                r_pages,
                paired_standalone_css.get(&canon),
                opts.rules.as_ref(),
                &mut detect_ctx,
            )
        } else if let Some(paired) = paired_standalone_css.get(&canon) {
            process_paired_standalone_css(
                &orig,
                &path_str,
                paired,
                opts.rules.as_ref(),
                &mut detect_ctx,
            )
        } else if let Some(ridx) = rendered_css_index
            .as_ref()
            .filter(|idx| !idx.refusals.is_empty())
        {
            let (_edits, mut skipped) = rewrite_css::rewrite_css_file(&orig, opts.rules.as_ref());
            let refusal_msg = ridx
                .refusals
                .iter()
                .map(|r| r.refusal.message())
                .collect::<Vec<_>>()
                .join("; ");
            for s in &mut skipped {
                s.reason = refusal_msg.clone();
            }
            if skipped.is_empty() {
                skipped.push(SkipRecord {
                    rule: "rendered-source-map".to_string(),
                    line: 1,
                    snippet: path_str.clone(),
                    reason: refusal_msg,
                });
            }
            (
                orig.clone(),
                FileOutcome {
                    path: path_str,
                    changed: false,
                    edits: Vec::new(),
                    skipped,
                    diff: String::new(),
                },
            )
        } else {
            process_source_with_context(
                &orig,
                &path_str,
                &ext,
                opts.rules.as_ref(),
                &mut detect_ctx,
            )
        };
        results[idx] = Some(FileResult {
            path: file.clone(),
            orig,
            rewritten,
            outcome,
        });
    }

    // Pass 3: If a linked `.css` file removed a pure overlay rule (e.g. `.grid-bg`),
    // delete the now-empty decorative overlay element (`<div class="grid-bg"></div>`)
    // in the referencing HTML file too.
    for (html_canon, classes) in pending_html_overlay_classes {
        let Some(&idx) = html_canon_to_idx.get(&html_canon) else {
            continue;
        };
        let Some(ref mut fr) = results[idx] else {
            continue;
        };
        let path_str = fr.path.to_string_lossy().into_owned();
        let extra =
            rewrite_html::cleanup_dead_overlay_elements_for_classes(&fr.orig, &path_str, &classes);
        if !extra.is_empty() {
            let mut merged_edits = fr.outcome.edits.clone();
            merged_edits.extend(extra);
            let (new_rewritten, applied) = apply_span_edits(&fr.orig, merged_edits);
            if new_rewritten != fr.orig {
                if let Err(_why) = verify_html_file_invariant(&fr.orig, &new_rewritten, &applied) {
                    let rule_id = applied
                        .first()
                        .map(|e| e.rule.clone())
                        .unwrap_or_else(|| "codex-grid-background".to_string());
                    fr.rewritten = fr.orig.clone();
                    fr.outcome.changed = false;
                    fr.outcome.edits.clear();
                    fr.outcome.diff.clear();
                    fr.outcome.skipped.push(SkipRecord {
                        rule: rule_id,
                        line: 1,
                        snippet: path_str,
                        reason: "invariant".to_string(),
                    });
                } else {
                    fr.rewritten = new_rewritten.clone();
                    fr.outcome.changed = true;
                    fr.outcome.edits = applied;
                    fr.outcome.diff = unified_diff(&path_str, &fr.orig, &new_rewritten);
                }
            }
        }
    }

    let mut outcomes = Vec::with_capacity(files_to_scan.len());
    let mut summary = RunSummary {
        files_scanned: files_to_scan.len(),
        ..Default::default()
    };

    for item in results.into_iter().flatten() {
        if opts.write && item.outcome.changed {
            if let Some(ref rendered_root) = rendered_root_canon {
                if canonical_or_raw(&item.path).starts_with(rendered_root) {
                    return Err(format!(
                        "refusing to write inside --rendered directory: {}",
                        item.path.display()
                    ));
                }
            }
            std::fs::write(&item.path, &item.rewritten)
                .map_err(|e| format!("cannot write {}: {e}", item.path.display()))?;
        }
        if item.outcome.changed {
            summary.files_changed += 1;
        }
        summary.total_edits += item.outcome.edits.len();
        summary.total_skipped += item.outcome.skipped.len();
        for e in &item.outcome.edits {
            *summary.edits_by_rule.entry(e.rule.clone()).or_insert(0) += 1;
        }
        for s in &item.outcome.skipped {
            *summary.skipped_by_rule.entry(s.rule.clone()).or_insert(0) += 1;
        }
        outcomes.push(item.outcome);
    }

    Ok(RunOutcome {
        dry_run: !opts.write,
        files: outcomes,
        summary,
    })
}

#[cfg(test)]
fn collect_files(path: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if path.is_file() {
        if is_supported_file(path) {
            out.push(path.to_path_buf());
        }
        return Ok(());
    }
    let entries = std::fs::read_dir(path)
        .map_err(|e| format!("cannot read directory {}: {e}", path.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("dir entry error: {e}"))?;
        let ft = entry
            .file_type()
            .map_err(|e| format!("dir entry type error: {e}"))?;
        // Never follow discovered symlinks (prevents symlink loops and escaping the target tree).
        if ft.is_symlink() {
            continue;
        }
        let p = entry.path();
        if ft.is_dir() {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if SKIP_DIRS.contains(&name) {
                continue;
            }
            collect_files(&p, out)?;
        } else if ft.is_file() && is_supported_file(&p) {
            out.push(p);
        }
    }
    Ok(())
}

fn is_supported_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .is_some_and(|ext| SUPPORTED_EXTS.contains(&ext.as_str()))
}

pub fn process_source(
    source: &str,
    path_str: &str,
    ext: &str,
    rules: Option<&HashSet<String>>,
) -> (String, FileOutcome) {
    let mut ctx = DetectContext::raw_with_inline_ignores(true);
    process_source_with_context(source, path_str, ext, rules, &mut ctx)
}

fn process_source_with_context(
    source: &str,
    path_str: &str,
    ext: &str,
    rules: Option<&HashSet<String>>,
    detect_ctx: &mut DetectContext,
) -> (String, FileOutcome) {
    // Standalone `.css` with no page DOM behind it skips rather than guesses.
    if ext == "css" {
        let (_edits, skipped) = rewrite_css::rewrite_css_file(source, rules);
        return (
            source.to_string(),
            FileOutcome {
                path: path_str.to_string(),
                changed: false,
                edits: Vec::new(),
                skipped,
                diff: String::new(),
            },
        );
    }

    // Hard gate (1): run the exact `detect` pipeline first; never edit any rule
    // `detect` itself did not report on this file (after config, ignores, scope).
    let before_counts = detect_reported_rule_counts(source, path_str, ext, detect_ctx);
    let flagged: HashSet<String> = before_counts.keys().cloned().collect();
    let effective = filter_effective_rules(&flagged, rules);
    if effective.is_empty() {
        return (
            source.to_string(),
            FileOutcome {
                path: path_str.to_string(),
                changed: false,
                edits: Vec::new(),
                skipped: Vec::new(),
                diff: String::new(),
            },
        );
    }

    let use_html_rewriter = matches!(ext, "html" | "htm" | "vue" | "svelte")
        || uses_html_engine(path_str, &detect_ctx.config.extensions);
    let (raw_edits_unfiltered, mut skipped) = if use_html_rewriter {
        rewrite_html::rewrite_html_file_with_options(
            source,
            path_str,
            Some(&effective),
            detect_ctx.inline_ignores_enabled,
        )
    } else if matches!(ext, "jsx" | "tsx") {
        rewrite_jsx::rewrite_jsx_file(source, Some(&effective))
    } else {
        (Vec::new(), Vec::new())
    };

    let raw_edits = if detect_ctx.inline_ignores_enabled {
        filter_inline_ignored_edits(source, raw_edits_unfiltered, &mut skipped)
    } else {
        raw_edits_unfiltered
    };

    // Hard post-verification per rule: only keep a rule's edits if applying them
    // actually reduces `detect`'s reported finding count for that rule on this file.
    let verified_edits = verify_edits_reduce_findings(
        source,
        raw_edits,
        &before_counts,
        &mut skipped,
        |tentative| detect_reported_rule_counts(tentative, path_str, ext, detect_ctx),
    );

    let (mut rewritten, mut applied) = apply_span_edits(source, verified_edits);
    let mut changed = rewritten != source;
    // Hard per-file invariant (Round 6): compare before & after DOM. Visible text,
    // element tree, and class lists of every element outside explicit edit targets
    // must be identical — otherwise revert the entire file and record skip "invariant".
    if changed && use_html_rewriter {
        if let Err(_why) = verify_html_file_invariant(source, &rewritten, &applied) {
            let rule_id = applied
                .first()
                .map(|e| e.rule.clone())
                .unwrap_or_else(|| "detect-fix".to_string());
            rewritten = source.to_string();
            applied.clear();
            changed = false;
            skipped.push(SkipRecord {
                rule: rule_id,
                line: 1,
                snippet: path_str.to_string(),
                reason: "invariant".to_string(),
            });
        }
    }
    let diff = if changed {
        unified_diff(path_str, source, &rewritten)
    } else {
        String::new()
    };

    (
        rewritten,
        FileOutcome {
            path: path_str.to_string(),
            changed,
            edits: applied,
            skipped,
            diff,
        },
    )
}

fn strip_tag_blocks(html: &str, tag: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = String::with_capacity(html.len());
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find(&open) {
        let start = pos + rel;
        let next_b = lower.as_bytes().get(start + open.len()).copied();
        if !matches!(next_b, Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/')) {
            out.push_str(&html[pos..start + open.len()]);
            pos = start + open.len();
            continue;
        }
        out.push_str(&html[pos..start]);
        if let Some(end_rel) = lower[start..].find(&close) {
            pos = start + end_rel + close.len();
        } else {
            pos = html.len();
            break;
        }
    }
    if pos < html.len() {
        out.push_str(&html[pos..]);
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ElInvariantSnap {
    tag: String,
    id: Option<String>,
    href: Option<String>,
    src: Option<String>,
    classes: Vec<String>,
    text_empty: bool,
}

fn snapshot_doc_elements(clean_html: &str) -> (String, Vec<ElInvariantSnap>) {
    let doc = StaticDocument::parse(clean_html);
    let visible_text = doc
        .query_selector("body")
        .map(|b| impeccable_html::quality::collapse_ws(&b.text_content()).trim().to_string())
        .unwrap_or_default();
    let mut els = Vec::new();
    for el in doc.query_selector_all("*") {
        let tag = el.tag_lower();
        if matches!(tag.as_str(), "script" | "style" | "noscript") {
            continue;
        }
        let classes: Vec<String> = el
            .get_attribute("class")
            .map(|c| c.split_whitespace().map(|s| s.to_string()).collect())
            .unwrap_or_default();
        els.push(ElInvariantSnap {
            tag,
            id: el.get_attribute("id").map(|s| s.to_string()),
            href: el.get_attribute("href").map(|s| s.to_string()),
            src: el.get_attribute("src").map(|s| s.to_string()),
            classes,
            text_empty: el.text_content().trim().is_empty(),
        });
    }
    (visible_text, els)
}

fn is_allowed_class_edit(after: &[String], before: &[String]) -> bool {
    if after.len() < before.len() && after.iter().all(|c| before.contains(c)) {
        return true;
    }
    // Also allow Tailwind `gradient-text` fallback replacement: `bg-clip-text` +
    // `text-transparent` removed and replaced by at most one explicit `text-*` color class.
    let had_grad_text =
        before.iter().any(|c| c == "bg-clip-text") && before.iter().any(|c| c == "text-transparent");
    let removed_grad_text =
        !after.iter().any(|c| c == "bg-clip-text") && !after.iter().any(|c| c == "text-transparent");
    if had_grad_text && removed_grad_text {
        let added: Vec<&String> = after.iter().filter(|c| !before.contains(c)).collect();
        if added.len() == 1 && added[0].starts_with("text-") {
            return true;
        }
    }
    false
}

fn count_deleted_empty_tags_in_slice(slice: &str) -> usize {
    let lower = slice.to_ascii_lowercase();
    let mut count = 0usize;
    for tag in ["<div", "<span"] {
        let mut pos = 0usize;
        while let Some(rel) = lower[pos..].find(tag) {
            let after = pos + rel + tag.len();
            if matches!(
                lower.as_bytes().get(after).copied(),
                Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/')
            ) {
                count += 1;
            }
            pos = after;
        }
    }
    count.max(1)
}

/// Hard per-file HTML invariant: verify that visible text, element tree, and
/// class lists of every element outside explicit edit targets are identical
/// between `before_html` and `after_html`.
pub fn verify_html_file_invariant(
    before_html: &str,
    after_html: &str,
    applied_edits: &[SpanEdit],
) -> Result<(), &'static str> {
    let clean_before = strip_tag_blocks(&strip_tag_blocks(before_html, "script"), "style");
    let clean_after = strip_tag_blocks(&strip_tag_blocks(after_html, "script"), "style");
    let (before_text, before_els) = snapshot_doc_elements(&clean_before);
    let (after_text, after_els) = snapshot_doc_elements(&clean_after);

    if before_text != after_text {
        return Err("visible text changed");
    }

    let mut allowed_empty_del: usize = 0;
    let mut allowed_span_unwrap: usize = 0;
    let mut allowed_class_edits: usize = 0;
    for e in applied_edits {
        match e.action.as_str() {
            "remove-empty-decorative-element" => {
                if e.start < e.end && e.end <= before_html.len() {
                    allowed_empty_del += count_deleted_empty_tags_in_slice(&before_html[e.start..e.end]);
                } else {
                    allowed_empty_del += 1;
                }
            }
            "unwrap-bare-span" => {
                if e.start < e.end
                    && e.end <= before_html.len()
                    && before_html[e.start..e.end]
                        .trim_start()
                        .to_ascii_lowercase()
                        .starts_with("<span")
                {
                    allowed_span_unwrap += 1;
                }
            }
            "strip-tailwind-utilities"
            | "remove-empty-class-attr"
            | "remove-dead-class"
            | "strip-dead-animate-class" => {
                allowed_class_edits += 1;
            }
            _ => {}
        }
    }

    // Never allow edits to invent new elements.
    if after_els.len() > before_els.len() {
        return Err("element count grew");
    }

    let mut bi = 0usize;
    let mut ai = 0usize;
    while bi < before_els.len() && ai < after_els.len() {
        let b = &before_els[bi];
        let a = &after_els[ai];
        if b.tag == a.tag
            && b.id == a.id
            && b.href == a.href
            && b.src == a.src
            && b.classes == a.classes
        {
            bi += 1;
            ai += 1;
            continue;
        }
        let excess_before = (before_els.len() - bi) > (after_els.len() - ai);
        let next_exact_match = before_els.get(bi + 1).is_some_and(|nb| {
            nb.tag == a.tag
                && nb.id == a.id
                && nb.href == a.href
                && nb.src == a.src
                && nb.classes == a.classes
        });
        if !next_exact_match
            && b.tag == a.tag
            && b.id == a.id
            && b.href == a.href
            && b.src == a.src
            && b.text_empty == a.text_empty
            && is_allowed_class_edit(&a.classes, &b.classes)
            && allowed_class_edits > 0
        {
            allowed_class_edits -= 1;
            bi += 1;
            ai += 1;
            continue;
        }
        if excess_before && matches!(b.tag.as_str(), "div" | "span") && b.text_empty && allowed_empty_del > 0 {
            allowed_empty_del -= 1;
            bi += 1;
            continue;
        }
        if excess_before && b.tag == "span" && b.id.is_none() && allowed_span_unwrap > 0 {
            allowed_span_unwrap -= 1;
            bi += 1;
            continue;
        }
        if b.tag == a.tag
            && b.id == a.id
            && b.href == a.href
            && b.src == a.src
            && is_allowed_class_edit(&a.classes, &b.classes)
            && allowed_class_edits > 0
        {
            allowed_class_edits -= 1;
            bi += 1;
            ai += 1;
            continue;
        }
        return Err("unexpected element or class mutation outside edit target");
    }

    while bi < before_els.len() {
        let b = &before_els[bi];
        if matches!(b.tag.as_str(), "div" | "span") && b.text_empty && allowed_empty_del > 0 {
            allowed_empty_del -= 1;
            bi += 1;
        } else if b.tag == "span" && b.id.is_none() && allowed_span_unwrap > 0 {
            allowed_span_unwrap -= 1;
            bi += 1;
        } else {
            return Err("unaccounted trailing element deletion");
        }
    }

    if ai < after_els.len() {
        return Err("unaccounted extra elements after edit");
    }

    Ok(())
}

struct EditIgnoreProbe<'a> {
    rule: &'a str,
    line: usize,
}

impl impeccable_core::inline_ignores::IgnorableFinding for EditIgnoreProbe<'_> {
    fn antipattern(&self) -> Option<&str> {
        Some(self.rule)
    }

    fn line_number(&self) -> f64 {
        self.line as f64
    }
}

/// Filter out any candidate edit whose span (or containing CSS rule start line)
/// falls under an inline `impeccable-disable*` comment waiver.
fn filter_inline_ignored_edits(
    source: &str,
    edits: Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) -> Vec<SpanEdit> {
    if edits.is_empty() || !source.to_ascii_lowercase().contains("impeccable-disable") {
        return edits;
    }
    let ignores = impeccable_core::inline_ignores::parse_inline_ignores(Some(source));
    let mut kept = Vec::with_capacity(edits.len());
    for e in edits {
        let start_line = crate::edit::line_of_offset(source, e.start);
        let end_off = e.end.saturating_sub(1).max(e.start).min(source.len());
        let end_line = crate::edit::line_of_offset(source, end_off);
        let mut ignored = (start_line..=end_line).any(|ln| {
            impeccable_core::inline_ignores::is_inline_ignored(
                &EditIgnoreProbe {
                    rule: &e.rule,
                    line: ln,
                },
                &ignores,
            )
        });
        if !ignored && e.start <= source.len() && source.is_char_boundary(e.start) {
            if let Some(open_brace) = source[..e.start].rfind('{') {
                if !source[open_brace..e.start].contains('}') {
                    let rule_line = crate::edit::line_of_offset(source, open_brace);
                    if impeccable_core::inline_ignores::is_inline_ignored(
                        &EditIgnoreProbe {
                            rule: &e.rule,
                            line: rule_line,
                        },
                        &ignores,
                    ) {
                        ignored = true;
                    }
                }
            }
        }
        if ignored {
            skipped.push(SkipRecord {
                rule: e.rule,
                line: e.line,
                snippet: e.detail,
                reason: "waived via impeccable-disable comment".to_string(),
            });
        } else {
            kept.push(e);
        }
    }
    kept
}

fn verify_edits_reduce_findings<F>(
    source: &str,
    raw_edits: Vec<SpanEdit>,
    before_counts: &HashMap<String, usize>,
    skipped: &mut Vec<SkipRecord>,
    mut recheck: F,
) -> Vec<SpanEdit>
where
    F: FnMut(&str) -> HashMap<String, usize>,
{
    if raw_edits.is_empty() {
        return raw_edits;
    }
    let mut rules_present: Vec<String> = Vec::new();
    for e in &raw_edits {
        if !rules_present.contains(&e.rule) {
            rules_present.push(e.rule.clone());
        }
    }
    let mut kept_rules: HashSet<String> = HashSet::new();
    for rule_id in rules_present {
        let before = before_counts.get(&rule_id).copied().unwrap_or(0);
        if before == 0 {
            continue;
        }
        let rule_edits: Vec<SpanEdit> = raw_edits
            .iter()
            .filter(|e| e.rule == rule_id)
            .cloned()
            .collect();
        let (tentative, _) = apply_span_edits(source, rule_edits.clone());
        if tentative == source {
            continue;
        }
        let after_counts = recheck(&tentative);
        let after = after_counts.get(&rule_id).copied().unwrap_or(0);
        if after < before {
            kept_rules.insert(rule_id);
        } else if let Some(first) = rule_edits.first() {
            skipped.push(SkipRecord {
                rule: rule_id,
                line: first.line,
                snippet: first.detail.clone(),
                reason: "rewrite did not clear any detector finding for this rule".to_string(),
            });
        }
    }
    raw_edits
        .into_iter()
        .filter(|e| kept_rules.contains(&e.rule))
        .collect()
}

fn css_has_balanced_braces(css: &str) -> bool {
    let mut depth: i32 = 0;
    let bytes = css.as_bytes();
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
        } else if i + 1 < bytes.len() && b == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        } else {
            match b {
                b'\'' | b'"' => quote = Some(b),
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth < 0 {
                        return false;
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    depth == 0
}

fn process_paired_standalone_css(
    source: &str,
    path_str: &str,
    paired: &impeccable_detect::css_graph::PairedStandaloneCss,
    rules: Option<&HashSet<String>>,
    detect_ctx: &mut DetectContext,
) -> (String, FileOutcome) {
    use impeccable_detect::css_graph::PairedStandaloneCss;

    // 1. Parse each synthesized importer HTML document and run the static CSS cascade.
    let mut parsed_docs: Vec<StaticDocument> = Vec::with_capacity(paired.docs.len());
    let mut before_diff_counts: Vec<HashMap<String, usize>> = Vec::with_capacity(paired.docs.len());
    let mut baseline_doc_counts: Vec<HashMap<String, usize>> =
        Vec::with_capacity(paired.docs.len());
    let mut flagged: HashSet<String> = HashSet::new();

    // Include findings `detect_text` itself reports directly on the `.css` file.
    let before_text_counts = detect_reported_rule_counts(source, path_str, "css", detect_ctx);
    for r in before_text_counts.keys() {
        flagged.insert(r.clone());
    }

    // Plus differential DOM-backed findings strictly attributable to `source`
    // (exact parity with directory-mode `impeccable detect`).
    for doc_entry in &paired.docs {
        let mut sdoc = StaticDocument::parse(&doc_entry.synthesized_html);
        let dir = Path::new(&doc_entry.importer_path)
            .parent()
            .unwrap_or_else(|| Path::new("."));
        let (css, _) =
            collect_static_css_text(&sdoc, dir, None, &doc_entry.importer_path, None, None);
        build_static_style_map(&mut sdoc, &css, None, &doc_entry.importer_path);
        parsed_docs.push(sdoc);

        let with_counts = detect_reported_rule_counts(
            &doc_entry.synthesized_html,
            &doc_entry.importer_path,
            "html",
            detect_ctx,
        );
        let mut diff_map = HashMap::new();
        let without_counts = if !with_counts.is_empty() {
            let blanked = PairedStandaloneCss::splice_target_css(doc_entry, "");
            let without =
                detect_reported_rule_counts(&blanked, &doc_entry.importer_path, "html", detect_ctx);
            for (rule_id, &w_cnt) in &with_counts {
                let b_cnt = without.get(rule_id).copied().unwrap_or(0);
                if w_cnt > b_cnt {
                    diff_map.insert(rule_id.clone(), w_cnt - b_cnt);
                    flagged.insert(rule_id.clone());
                }
            }
            without
        } else {
            HashMap::new()
        };
        before_diff_counts.push(diff_map);
        baseline_doc_counts.push(without_counts);
    }

    let effective = filter_effective_rules(&flagged, rules);
    let mut verified_edits: Vec<SpanEdit> = Vec::new();
    let mut skipped: Vec<SkipRecord> = Vec::new();

    if !effective.is_empty() {
        let doc_refs: Vec<&StaticDocument> = parsed_docs.iter().collect();
        // Splice out the target CSS block from each synthesized doc before passing
        // into `extra_sources` so the unedited target stylesheet inside `synthesized_html`
        // does not falsely keep its own orphaned `@keyframes` alive.
        let extra_sources: Vec<String> = paired
            .docs
            .iter()
            .map(|d| {
                let without_target =
                    impeccable_detect::css_graph::PairedStandaloneCss::splice_target_css(d, "");
                rewrite_css::strip_script_blocks(&without_target)
            })
            .collect();
        let doc_ignores: Vec<Option<impeccable_core::inline_ignores::InlineIgnores>> =
            vec![None; doc_refs.len()];
        let guard = rewrite_css::StandaloneCssGuard {
            is_css_module: paired.is_css_module,
            module_closed_world: paired.module_closed_world,
            module_bailout_reason: paired.module_bailout_reason.as_deref(),
            closed_world_tokens: &paired.closed_world_tokens,
            open_world_tokens: &paired.open_world_tokens,
            project_has_multi_theme: paired.project_has_multi_theme,
            conditional_only_classes: &paired.conditional_only_classes,
            cotoggled_class_groups: &paired.cotoggled_class_groups,
            mapped_rule_starts: None,
            selector_overrides: None,
        };

        let project_other_css: Vec<&str> = paired
            .project_css_sheets
            .iter()
            .filter(|(canon, _)| canon != &paired.css_canon)
            .map(|(_, s)| s.as_str())
            .collect();
        let (raw_edits_unfiltered, raw_skipped) =
            rewrite_css::rewrite_css_file_with_standalone_guard(
                source,
                &doc_refs,
                &extra_sources,
                &project_other_css,
                &doc_ignores,
                &guard,
                Some(&effective),
            );
        skipped.extend(raw_skipped);
        let raw_edits = if detect_ctx.inline_ignores_enabled {
            filter_inline_ignored_edits(source, raw_edits_unfiltered, &mut skipped)
        } else {
            raw_edits_unfiltered
        };

        // Per-rule post-edit verification: CSS stays syntactically balanced AND
        // finding count strictly drops on either `detect_text` or a paired synthesized doc.
        let mut rules_present: Vec<String> = Vec::new();
        for e in &raw_edits {
            if !rules_present.contains(&e.rule) {
                rules_present.push(e.rule.clone());
            }
        }
        let mut kept_rules: HashSet<String> = HashSet::new();
        for rule_id in rules_present {
            let rule_edits: Vec<SpanEdit> = raw_edits
                .iter()
                .filter(|e| e.rule == rule_id)
                .cloned()
                .collect();
            let (tentative_css, _) = apply_span_edits(source, rule_edits.clone());
            if tentative_css == source || !css_has_balanced_braces(&tentative_css) {
                continue;
            }
            let mut cleared_any = false;
            let before_txt = before_text_counts.get(&rule_id).copied().unwrap_or(0);
            if before_txt > 0 {
                let after_txt = detect_reported_rule_counts(
                    &tentative_css,
                    path_str,
                    "css",
                    detect_ctx,
                )
                .get(&rule_id)
                .copied()
                .unwrap_or(0);
                if after_txt < before_txt {
                    cleared_any = true;
                }
            }
            if !cleared_any {
                for ((doc_entry, b_diff), base_counts) in paired
                    .docs
                    .iter()
                    .zip(before_diff_counts.iter())
                    .zip(baseline_doc_counts.iter())
                {
                    let before_d = b_diff.get(&rule_id).copied().unwrap_or(0);
                    if before_d == 0 {
                        continue;
                    }
                    let patched_after =
                        PairedStandaloneCss::splice_target_css(doc_entry, &tentative_css);
                    let after_with = detect_reported_rule_counts(
                        &patched_after,
                        &doc_entry.importer_path,
                        "html",
                        detect_ctx,
                    )
                    .get(&rule_id)
                    .copied()
                    .unwrap_or(0);
                    let base = base_counts.get(&rule_id).copied().unwrap_or(0);
                    let after_d = after_with.saturating_sub(base);
                    if after_d < before_d {
                        cleared_any = true;
                        break;
                    }
                }
            }
            if cleared_any {
                kept_rules.insert(rule_id);
            } else if let Some(first) = rule_edits.first() {
                skipped.push(SkipRecord {
                    rule: rule_id,
                    line: first.line,
                    snippet: first.detail.clone(),
                    reason: "rewrite did not clear any detector finding for this rule".to_string(),
                });
            }
        }

        verified_edits = raw_edits
            .into_iter()
            .filter(|e| kept_rules.contains(&e.rule))
            .collect();
    }

    let (rewritten, applied) = apply_span_edits(source, verified_edits);
    let changed = rewritten != source;
    let diff = if changed {
        unified_diff(path_str, source, &rewritten)
    } else {
        String::new()
    };
    (
        rewritten,
        FileOutcome {
            path: path_str.to_string(),
            changed,
            edits: applied,
            skipped,
            diff,
        },
    )
}

fn process_rendered_standalone_css(
    source: &str,
    path_str: &str,
    binding: &rendered::RenderedSourceBinding,
    all_pages: &[rendered::RenderedPage],
    paired_guard: Option<&impeccable_detect::css_graph::PairedStandaloneCss>,
    rules: Option<&HashSet<String>>,
    detect_ctx: &mut DetectContext,
) -> (String, FileOutcome) {
    let mut parsed_docs: Vec<StaticDocument> = Vec::with_capacity(binding.page_indices.len());
    let mut before_page_counts: Vec<HashMap<String, usize>> =
        Vec::with_capacity(binding.page_indices.len());
    let mut baseline_without_counts: Vec<HashMap<String, usize>> =
        Vec::with_capacity(binding.page_indices.len());
    let mut flagged: HashSet<String> = HashSet::new();

    let before_text_counts = detect_reported_rule_counts(source, path_str, "css", detect_ctx);
    for r in before_text_counts.keys() {
        flagged.insert(r.clone());
    }

    for &page_idx in &binding.page_indices {
        let page = &all_pages[page_idx];
        let mut sdoc = StaticDocument::parse(&page.inlined_html);
        let dir = Path::new(&page.html_path)
            .parent()
            .unwrap_or_else(|| Path::new("."));
        let (css, _) = collect_static_css_text(&sdoc, dir, None, &page.html_path, None, None);
        build_static_style_map(&mut sdoc, &css, None, &page.html_path);
        parsed_docs.push(sdoc);

        let with_counts =
            detect_reported_rule_counts(&page.inlined_html, &page.html_path, "html", detect_ctx);
        let page_mapped: Vec<rendered::MappedBuiltRule> = binding
            .mapped_rules
            .iter()
            .filter(|m| m.page_idx == page_idx)
            .cloned()
            .collect();
        let without_counts = if !with_counts.is_empty() && !page_mapped.is_empty() {
            let blanked = rendered::blank_mapped_rules_in_page(page, &page_mapped);
            let without =
                detect_reported_rule_counts(&blanked, &page.html_path, "html", detect_ctx);
            for (rule_id, &w_cnt) in &with_counts {
                let b_cnt = without.get(rule_id).copied().unwrap_or(0);
                if w_cnt > b_cnt {
                    flagged.insert(rule_id.clone());
                }
            }
            without
        } else {
            HashMap::new()
        };
        before_page_counts.push(with_counts);
        baseline_without_counts.push(without_counts);
    }

    let effective = filter_effective_rules(&flagged, rules);
    let mut verified_edits: Vec<SpanEdit> = Vec::new();
    let mut skipped: Vec<SkipRecord> = Vec::new();

    for reason in &binding.refusal_reasons {
        skipped.push(SkipRecord {
            rule: "rendered-source-map".to_string(),
            line: 1,
            snippet: path_str.to_string(),
            reason: reason.clone(),
        });
    }

    if !effective.is_empty() && !parsed_docs.is_empty() {
        let doc_refs: Vec<&StaticDocument> = parsed_docs.iter().collect();
        let extra_sources: Vec<String> = binding
            .page_indices
            .iter()
            .map(|&pi| rewrite_css::strip_script_blocks(&all_pages[pi].inlined_html))
            .collect();
        let project_other_css: Vec<&str> = binding
            .other_css_sources
            .iter()
            .map(String::as_str)
            .collect();
        let doc_ignores: Vec<Option<impeccable_core::inline_ignores::InlineIgnores>> =
            vec![None; doc_refs.len()];
        let empty_conditional: HashSet<String> = HashSet::new();
        let mut merged_open_tokens = binding.open_world_tokens.clone();
        let mut merged_closed_tokens = binding.closed_world_tokens.clone();
        if let Some(pg) = paired_guard {
            for tok in &pg.open_world_tokens {
                merged_open_tokens.insert(tok.clone());
                merged_closed_tokens.remove(tok);
            }
        }
        let paired_module_bailout = paired_guard
            .filter(|pg| pg.is_css_module && !pg.module_closed_world)
            .and_then(|pg| pg.module_bailout_reason.as_deref());
        let effective_bailout = binding.bailout_reason.as_deref().or(paired_module_bailout);
        let guard = rewrite_css::StandaloneCssGuard {
            is_css_module: false,
            module_closed_world: effective_bailout.is_none(),
            module_bailout_reason: effective_bailout,
            closed_world_tokens: &merged_closed_tokens,
            open_world_tokens: &merged_open_tokens,
            project_has_multi_theme: binding.project_has_multi_theme
                || paired_guard.is_some_and(|pg| pg.project_has_multi_theme),
            conditional_only_classes: paired_guard
                .map(|pg| &pg.conditional_only_classes)
                .unwrap_or(&empty_conditional),
            cotoggled_class_groups: paired_guard
                .map(|pg| pg.cotoggled_class_groups.as_slice())
                .unwrap_or(&[]),
            mapped_rule_starts: Some(&binding.mapped_rule_starts),
            selector_overrides: Some(&binding.selector_overrides),
        };

        let (raw_edits_unfiltered, raw_skipped) =
            rewrite_css::rewrite_css_file_with_standalone_guard(
                source,
                &doc_refs,
                &extra_sources,
                &project_other_css,
                &doc_ignores,
                &guard,
                Some(&effective),
            );
        skipped.extend(raw_skipped);
        let raw_edits = if detect_ctx.inline_ignores_enabled {
            filter_inline_ignored_edits(source, raw_edits_unfiltered, &mut skipped)
        } else {
            raw_edits_unfiltered
        };

        // Per-rule post-edit verification: source CSS stays syntactically balanced AND
        // either `detect_text` or a spliced rendered HTML page strictly lowers findings
        // for `rule_id` with zero regressions on any other rule.
        let mut rules_present: Vec<String> = Vec::new();
        for e in &raw_edits {
            if !rules_present.contains(&e.rule) {
                rules_present.push(e.rule.clone());
            }
        }
        let mut kept_rules: HashSet<String> = HashSet::new();
        for rule_id in rules_present {
            let rule_edits: Vec<SpanEdit> = raw_edits
                .iter()
                .filter(|e| e.rule == rule_id)
                .cloned()
                .collect();
            let (tentative_css, _) = apply_span_edits(source, rule_edits.clone());
            if tentative_css == source || !css_has_balanced_braces(&tentative_css) {
                continue;
            }
            let mut cleared_any = false;
            let mut regressed = false;

            let before_txt = before_text_counts.get(&rule_id).copied().unwrap_or(0);
            if before_txt > 0 {
                let after_txt_map =
                    detect_reported_rule_counts(&tentative_css, path_str, "css", detect_ctx);
                for (other_rule, &after_cnt) in &after_txt_map {
                    let prev_cnt = before_text_counts.get(other_rule).copied().unwrap_or(0);
                    if after_cnt > prev_cnt {
                        regressed = true;
                        break;
                    }
                }
                let after_txt = after_txt_map.get(&rule_id).copied().unwrap_or(0);
                if after_txt < before_txt {
                    cleared_any = true;
                }
            }

            for ((&page_idx, before_map), base_map) in binding
                .page_indices
                .iter()
                .zip(before_page_counts.iter())
                .zip(baseline_without_counts.iter())
            {
                let page = &all_pages[page_idx];
                let page_mapped: Vec<rendered::MappedBuiltRule> = binding
                    .mapped_rules
                    .iter()
                    .filter(|m| m.page_idx == page_idx)
                    .cloned()
                    .collect();
                if page_mapped.is_empty() {
                    continue;
                }
                let patched = rendered::splice_source_edits_into_page(
                    page,
                    source,
                    &page_mapped,
                    &rule_edits,
                );
                if patched == page.inlined_html {
                    continue;
                }
                let after_map =
                    detect_reported_rule_counts(&patched, &page.html_path, "html", detect_ctx);
                for (other_rule, &after_cnt) in &after_map {
                    let prev_cnt = before_map.get(other_rule).copied().unwrap_or(0);
                    if after_cnt > prev_cnt {
                        regressed = true;
                        break;
                    }
                }
                if regressed {
                    break;
                }
                let before_cnt = before_map.get(&rule_id).copied().unwrap_or(0);
                let base_cnt = base_map.get(&rule_id).copied().unwrap_or(0);
                let after_cnt = after_map.get(&rule_id).copied().unwrap_or(0);
                if before_cnt > base_cnt && after_cnt < before_cnt {
                    cleared_any = true;
                }
            }

            if cleared_any && !regressed {
                kept_rules.insert(rule_id);
            } else if let Some(first) = rule_edits.first() {
                skipped.push(SkipRecord {
                    rule: rule_id,
                    line: first.line,
                    snippet: first.detail.clone(),
                    reason: if regressed {
                        "rewrite introduced a regression on rendered page".to_string()
                    } else {
                        "rewrite did not clear any detector finding for this rule".to_string()
                    },
                });
            }
        }

        verified_edits = raw_edits
            .into_iter()
            .filter(|e| kept_rules.contains(&e.rule))
            .collect();
    }

    let (rewritten, applied) = apply_span_edits(source, verified_edits);
    let changed = rewritten != source;
    let diff = if changed {
        unified_diff(path_str, source, &rewritten)
    } else {
        String::new()
    };
    (
        rewritten,
        FileOutcome {
            path: path_str.to_string(),
            changed,
            edits: applied,
            skipped,
            diff,
        },
    )
}

fn process_linked_css(
    source: &str,
    path_str: &str,
    pages: &[LinkedHtmlPage],
    html_cross_info: &HashMap<PathBuf, HtmlCrossFileInfo>,
    rules: Option<&HashSet<String>>,
    detect_ctx: &mut DetectContext,
) -> (String, FileOutcome) {
    // Union of rules flagged by the static detector on any referencing HTML page.
    let mut flagged: HashSet<String> = HashSet::new();
    for p in pages {
        for r in p.before_counts.keys() {
            flagged.insert(r.clone());
        }
    }
    let effective = filter_effective_rules(&flagged, rules);

    let mut extra_sources_all: Vec<String> = pages
        .iter()
        .map(|p| {
            let html = html_cross_info
                .get(&p.html_canon)
                .map(|i| i.rewritten.as_str())
                .unwrap_or(&p.html_source);
            rewrite_css::strip_script_blocks(html)
        })
        .collect();
    for p in pages {
        for sib in &p.sibling_css_sources {
            extra_sources_all.push(sib.clone());
        }
    }

    let mut verified_edits: Vec<SpanEdit> = Vec::new();
    let mut skipped: Vec<SkipRecord> = Vec::new();

    if !effective.is_empty() {
        let doc_refs: Vec<&StaticDocument> = pages.iter().map(|p| &p.doc).collect();
        let doc_ignores: Vec<Option<impeccable_core::inline_ignores::InlineIgnores>> = pages
            .iter()
            .map(|p| {
                if detect_ctx.inline_ignores_enabled
                    && p.html_source
                        .to_ascii_lowercase()
                        .contains("impeccable-disable")
                {
                    Some(impeccable_core::inline_ignores::parse_inline_ignores(Some(
                        &p.html_source,
                    )))
                } else {
                    None
                }
            })
            .collect();
        let (raw_edits_unfiltered, raw_skipped) = rewrite_css::rewrite_css_file_with_context(
            source,
            &doc_refs,
            &extra_sources_all,
            &doc_ignores,
            Some(&effective),
        );
        skipped.extend(raw_skipped);
        let raw_edits = if detect_ctx.inline_ignores_enabled {
            filter_inline_ignored_edits(source, raw_edits_unfiltered, &mut skipped)
        } else {
            raw_edits_unfiltered
        };

        // In-memory apples-to-apples post-verification: splice original vs rewritten CSS
        // into each referencing HTML page and verify the detector count strictly drops.
        let mut before_inlined: Vec<HashMap<String, usize>> = Vec::new();
        if !raw_edits.is_empty() {
            for p in pages {
                let patched_before = splice_inline_css(&p.html_source, p.link_span, source);
                before_inlined.push(detect_reported_rule_counts(
                    &patched_before,
                    &p.html_path,
                    "html",
                    detect_ctx,
                ));
            }
        }

        let mut rules_present: Vec<String> = Vec::new();
        for e in &raw_edits {
            if !rules_present.contains(&e.rule) {
                rules_present.push(e.rule.clone());
            }
        }
        let mut kept_rules: HashSet<String> = HashSet::new();
        for rule_id in rules_present {
            let rule_edits: Vec<SpanEdit> = raw_edits
                .iter()
                .filter(|e| e.rule == rule_id)
                .cloned()
                .collect();
            let (tentative_css, _) = apply_span_edits(source, rule_edits.clone());
            if tentative_css == source {
                continue;
            }
            let mut cleared_any = false;
            for (p, b_counts) in pages.iter().zip(before_inlined.iter()) {
                let before = b_counts.get(&rule_id).copied().unwrap_or(0);
                if before == 0 {
                    continue;
                }
                let patched_after = splice_inline_css(&p.html_source, p.link_span, &tentative_css);
                let a_counts =
                    detect_reported_rule_counts(&patched_after, &p.html_path, "html", detect_ctx);
                let after = a_counts.get(&rule_id).copied().unwrap_or(0);
                if after < before {
                    cleared_any = true;
                    break;
                }
            }
            if cleared_any {
                kept_rules.insert(rule_id);
            } else if let Some(first) = rule_edits.first() {
                skipped.push(SkipRecord {
                    rule: rule_id,
                    line: first.line,
                    snippet: first.detail.clone(),
                    reason: "rewrite did not clear any detector finding for this rule".to_string(),
                });
            }
        }

        verified_edits = raw_edits
            .into_iter()
            .filter(|e| kept_rules.contains(&e.rule))
            .collect();
    }

    // Cross-file dead-code cleanup (#44): if a referencing HTML file deleted animated
    // elements (already verified to clear a detector finding), remove any now-orphaned
    // Tailwind arbitrary animation utility rules and `@keyframes` blocks in this CSS file.
    let mut deleted_html_text = String::new();
    let mut html_rule_id = String::new();
    for p in pages {
        if let Some(info) = html_cross_info.get(&p.html_canon) {
            if !info.deleted_text.is_empty() {
                deleted_html_text.push_str(&info.deleted_text);
                if html_rule_id.is_empty() {
                    html_rule_id = info.primary_rule.clone();
                }
            }
        }
    }
    if !deleted_html_text.is_empty() {
        let mut owned_post_docs: Vec<StaticDocument> = Vec::new();
        for p in pages {
            let html = html_cross_info
                .get(&p.html_canon)
                .map(|i| i.rewritten.as_str())
                .unwrap_or(&p.html_source);
            owned_post_docs.push(StaticDocument::parse(html));
        }
        let post_doc_refs: Vec<&StaticDocument> = owned_post_docs.iter().collect();
        rewrite_css::cleanup_cross_file_orphan_animations(
            source,
            &post_doc_refs,
            &extra_sources_all,
            &deleted_html_text,
            if html_rule_id.is_empty() {
                "radial-spotlight-glow"
            } else {
                html_rule_id.as_str()
            },
            &mut verified_edits,
        );
    }

    let (rewritten, applied) = apply_span_edits(source, verified_edits);
    let changed = rewritten != source;
    let diff = if changed {
        unified_diff(path_str, source, &rewritten)
    } else {
        String::new()
    };

    (
        rewritten,
        FileOutcome {
            path: path_str.to_string(),
            changed,
            edits: applied,
            skipped,
            diff,
        },
    )
}

fn render_text_outcome(outcome: &RunOutcome, quiet: bool, io: &mut Io) {
    if !quiet {
        for f in &outcome.files {
            if !f.diff.is_empty() {
                io.out(&f.diff);
            }
        }

        let any_changes = outcome.files.iter().any(|f| !f.edits.is_empty());
        let any_skipped = outcome.files.iter().any(|f| !f.skipped.is_empty());

        if any_changes {
            io.err("CHANGED:\n");
            for f in &outcome.files {
                for e in &f.edits {
                    io.err(&format!(
                        "  [{}] {}:{} ({}) {}\n",
                        e.rule, f.path, e.line, e.action, e.detail
                    ));
                }
            }
        }

        if any_skipped {
            io.err("SKIPPED (needs judgment or protected):\n");
            for f in &outcome.files {
                for s in &f.skipped {
                    io.err(&format!(
                        "  [{}] {}:{} skipped — {} ({})\n",
                        s.rule, f.path, s.line, s.reason, s.snippet
                    ));
                }
            }
        }
    }

    let mode = if outcome.dry_run {
        "dry-run (pass --write to apply)"
    } else {
        "applied"
    };
    io.err(&format!(
        "SUMMARY ({mode}): {} file(s) scanned, {} changed, {} edit(s), {} skipped\n",
        outcome.summary.files_scanned,
        outcome.summary.files_changed,
        outcome.summary.total_edits,
        outcome.summary.total_skipped
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_allowed_rules() -> HashSet<String> {
        ALLOWED_RULES.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn dry_run_defaults_to_true_and_never_mutates_file() {
        let dir = std::env::temp_dir().join(format!("distill-unit-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("sample.html");
        let original = "<!doctype html><html><head><style>\n.grid-bg {\n  position: absolute;\n  inset: 0;\n  background-image: linear-gradient(rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.08) 1px, transparent 1px);\n  background-size: 36px 36px;\n}\n</style></head><body><header><div class=\"grid-bg\"></div><h1>Hello</h1></header></body></html>\n";
        std::fs::write(&file, original).unwrap();

        let (mut io, cap) = Io::captured("", dir.clone(), std::collections::HashMap::new());
        let code = run_detect_fix(&["--fix".to_string(), file.to_string_lossy().into_owned()], &mut io);
        assert_eq!(code, 0);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
        let stdout = String::from_utf8_lossy(&cap.stdout.borrow()).into_owned();
        let stderr = String::from_utf8_lossy(&cap.stderr.borrow()).into_owned();
        assert!(stdout.contains("--- a/"), "expected unified diff on stdout: {stdout}");
        assert!(stderr.contains("dry-run (pass --write to apply)"), "expected summary on stderr: {stderr}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dark_glow_and_gradient_text_enabled_by_default_and_scoped_by_rule_flag() {
        let html = r#"<!doctype html><html><head><style>
body { background: #0f172a; color: #f8fafc; }
.card { background: #1e293b; border: 1px solid #334155; box-shadow: 0 0 24px rgba(99, 102, 241, 0.55); }
.title { background: linear-gradient(90deg, #6366f1, #ec4899); -webkit-background-clip: text; background-clip: text; -webkit-text-fill-color: transparent; }
</style></head><body><div class="card"><h1 class="title">Hello</h1></div></body></html>"#;

        // Default (`rules: None`): both dark-glow and gradient-text are now enabled by default.
        let (default_out, default_res) = process_source(html, "exp.html", "html", None);
        assert!(default_res.changed, "dark-glow and gradient-text should run by default: {:?}", default_res.skipped);
        assert!(!default_out.contains("box-shadow:"), "dark-glow removed by default: {default_out}");
        assert!(!default_out.contains("background-clip: text;"), "gradient-text removed by default: {default_out}");

        // Explicit `--rule dark-glow`: removes only dark-glow.
        let only_glow: HashSet<String> = ["dark-glow".to_string()].into_iter().collect();
        let (glow_out, glow_res) = process_source(html, "exp.html", "html", Some(&only_glow));
        assert!(glow_res.changed);
        assert!(!glow_out.contains("box-shadow:"));
        assert!(glow_out.contains("background-clip: text;"));

        // Explicit `--rule gradient-text`: removes only gradient-text.
        let only_grad: HashSet<String> = ["gradient-text".to_string()].into_iter().collect();
        let (grad_out, grad_res) = process_source(html, "exp.html", "html", Some(&only_grad));
        assert!(grad_res.changed);
        assert!(grad_out.contains("box-shadow:"));
        assert!(!grad_out.contains("background-clip: text;"));
    }

    #[test]
    fn rule_filter_restricts_rewrites_to_requested_rule() {
        let html = r#"<!doctype html><html><head><style>
body { background: #0f172a; color: #f8fafc; }
.card {
  background: #1e293b;
  border: 1px solid #334155;
  border-left: 4px solid #6366f1;
  border-radius: 10px;
  box-shadow: 0 0 24px rgba(99, 102, 241, 0.5);
}
</style></head><body><div class="card"><h2>Metrics</h2></div></body></html>"#;
        let only_glow: HashSet<String> = ["dark-glow".to_string()].into_iter().collect();
        let (out, outcome) = process_source(html, "sample.html", "html", Some(&only_glow));
        assert!(outcome.changed);
        assert!(out.contains("border-left: 4px solid #6366f1;"));
        assert!(!out.contains("box-shadow:"));
    }

    #[test]
    fn standalone_css_without_page_dom_skips_rather_than_guesses() {
        let css = ".card {\n  background: #1e293b;\n  border: 1px solid #334155;\n  border-left: 4px solid #6366f1;\n  border-radius: 10px;\n  box-shadow: 0 0 24px rgba(99, 102, 241, 0.5);\n}\n";
        let (out, outcome) = process_source(css, "orphan.css", "css", None);
        assert!(!outcome.changed, "standalone CSS with no DOM must not be edited");
        assert_eq!(out, css);
        assert!(
            outcome.skipped.iter().any(|s| s.reason.contains("no page DOM")),
            "expected explicit no-page-DOM skip, got {:?}",
            outcome.skipped
        );
    }

    #[test]
    fn border_accent_on_rounded_disabled_and_zero_width_borders_untouched() {
        let html = r#"<!doctype html><html><head><style>
.card { background: #fff; border: 1px solid #e5e7eb; border-top: 4px solid #6366f1; border-radius: 12px; }
.reset { background: #eef; border-top: 0px; border-radius: 28px; }
</style></head><body>
<div class="card">Top border card</div>
<div class="reset">Reset section</div>
</body></html>"#;
        let (out, outcome) = process_source(html, "top-border.html", "html", None);
        assert!(!outcome.changed, "border-accent-on-rounded and 0px borders must never be edited: {:?}", outcome.edits);
        assert_eq!(out, html);
    }

    #[test]
    fn neutral_low_alpha_shadows_live_dots_watermarks_and_hairlines_untouched() {
        let html = r##"<!doctype html><html><head><style>
.df-mark { font-size: 48cqw; background-image: radial-gradient(#94a3b8 1px, transparent 1px); background-size: 6px 6px; -webkit-background-clip: text; background-clip: text; color: transparent; }
.live-badge .dot { width: 8px; height: 8px; border-radius: 50%; background: #22c55e; animation: pulse 1.6s infinite; }
.timeline-line { background-image: repeating-linear-gradient(90deg, #94a3b8 0, #94a3b8 1px, transparent 1px, transparent 4px); }
.ad-slot { background-image: repeating-linear-gradient(-45deg, #e5e7eb 0 6px, transparent 6px 12px); }
@keyframes pulse { 50% { opacity: 0.4; } }
</style></head><body>
<div class="rounded-[18px] bg-white shadow-[0_8px_22px_rgba(26,25,21,.035)] shadow-[0_1px_2px_rgb(16_24_40/0.05)]">Card</div>
<div class="df-mark" aria-hidden="true">WATERMARK</div>
<div class="live-badge"><span class="dot"></span><span>LIVE · 2 nodes</span></div>
<div class="timeline-line"></div>
<div class="ad-slot"></div>
</body></html>"##;
        let (out, outcome) = process_source(html, "guards.html", "html", None);
        assert!(!outcome.changed, "expected zero edits, got: {:?}", outcome.edits);
        assert_eq!(out, html);
    }

    #[test]
    fn disabled_rules_never_emit_edits() {
        let html = r#"<!doctype html><html><head><style>
h2 { font-size: 32px; }
.k { font-size: 12px; text-transform: uppercase; letter-spacing: 0.14em; }
.card { background: #fff; border: 1px solid #e5e7eb; border-left: 4px solid #6366f1; border-top: 4px solid #ec4899; border-radius: 12px; transition: transform 300ms cubic-bezier(0.34, 1.56, 0.64, 1); }
.dot { width: 8px; height: 8px; border-radius: 50%; background: #10b981; animation: p 2s infinite; }
.stripe { background-image: repeating-linear-gradient(45deg, #ccc 0 8px, transparent 8px 16px); }
@keyframes p { 50% { opacity: 0.3; } }
</style></head><body>
<section><p class="k">Features</p><h2>Product Features</h2></section>
<div class="card"><span class="dot"></span><div class="stripe"></div></div>
<p>One — two — three — four — five — six — seven — eight — nine.</p>
</body></html>"#;
        let (out, outcome) = process_source(html, "disabled.html", "html", None);
        assert!(
            !outcome.changed,
            "disabled rules (side-tab, border-accent-on-rounded, bounce-easing, pulsing-dot, repeating-stripes-gradient, kicker-above-heading, em-dash-overuse) must never edit: {:?}",
            outcome.edits
        );
        assert_eq!(out, html);
    }

    #[test]
    fn gradient_text_resets_rgba_transparent_and_unwraps_bare_span_and_cleans_shimmer() {
        let html = r#"<!doctype html><html><head><style>
.label {
  background-image: linear-gradient(90deg, #6366f1, #ec4899);
  background-size: 260% 100%;
  background-position: 0% 50%;
  background-clip: text;
  color: rgba(0, 0, 0, 0);
  animation: sweep 4s linear infinite;
}
.btn::after {
  content: attr(data-label);
  position: absolute;
  inset: 0;
  background-image: linear-gradient(90deg, #6366f1, #ec4899);
  background-clip: text;
  color: rgba(0, 0, 0, 0);
}
@keyframes sweep { 0% { background-position: 0% 50%; } 100% { background-position: 100% 50%; } }
</style></head><body>
<h1 class="label">Deploy fast</h1>
<button class="btn" data-label="Ask AI">Ask AI</button>
<h2>Vibe <span class="bg-gradient-to-r from-indigo-500 to-pink-500 bg-clip-text text-transparent">Coded.</span></h2>
<h2>Ship <span class="bg-gradient-to-r from-slate-100 to-slate-200 bg-clip-text text-transparent">Clean.</span></h2>
</body></html>"#;
        let (out, outcome) = process_source(html, "grad-clean.html", "html", Some(&all_allowed_rules()));
        assert!(outcome.changed, "expected gradient-text rewrites");
        assert!(!out.contains("rgba(0, 0, 0, 0)"), "transparent rgba color must be removed: {out}");
        assert!(!out.contains("background-size:"), "dead background-size must be removed: {out}");
        assert!(!out.contains("background-position:"), "dead background-position must be removed: {out}");
        assert!(!out.contains("@keyframes sweep"), "orphan sweep keyframes must be removed: {out}");
        assert!(!out.contains(".btn::after"), "decorative shimmer ::after overlay must be removed: {out}");
        assert!(out.contains("<h2>Vibe <span class=\"text-indigo-500\">Coded.</span></h2>"), "accent span with readable stop must repaint to solid color: {out}");
        assert!(out.contains("<h2>Ship Clean.</h2>"), "bare <span> with unreadable stops must unwrap cleanly: {out}");
    }

    #[test]
    fn hero_eyebrow_chip_is_disabled_even_without_icons() {
        let html = r#"<!doctype html><html><head><style>
h1 { font-size: 56px; }
.eb { font-size: 12px; text-transform: uppercase; letter-spacing: 0.16em; }
</style></head><body>
<section><div class="eb"><svg width="16" height="16"><circle cx="8" cy="8" r="8"/></svg> Pricing</div><h1>Simple Pricing</h1></section>
<section><div class="eb">Pricing</div><h1>Simple Pricing</h1></section>
</body></html>"#;
        let (out, outcome) = process_source(html, "eyebrow-icon.html", "html", None);
        assert!(!outcome.changed, "hero-eyebrow-chip is disabled in Round 5 allowlist: {:?}", outcome.edits);
        assert_eq!(out, html);
    }

    #[test]
    fn dead_code_cleanup_removes_empty_rules_orphan_pseudos_empty_overlays_and_orphan_keyframes() {
        let html = r#"<!doctype html><html><head><style>
body { background: #0b0d13; color: #fff; }
.closing-cta::after { content: ""; position: absolute; inset: 0; background-image: radial-gradient(circle, rgba(99, 102, 241, 0.7), transparent 70%); pointer-events: none; }
.grid-bg { position: absolute; inset: 0; pointer-events: none; background-image: linear-gradient(rgba(255,255,255,0.06) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.06) 1px, transparent 1px); background-size: 32px 32px; mask-image: radial-gradient(ellipse, #000, transparent); }
.orb { position: absolute; width: 320px; height: 320px; }
@keyframes qr-drift { 0% { transform: translateY(0); } 100% { transform: translateY(10px); } }
</style></head><body>
<div class="closing-cta"><div class="grid-bg"></div><h1>Hello</h1></div>
<div class="absolute inset-0 opacity-[0.04]" style="background-image: linear-gradient(rgb(46, 184, 92) 1px, transparent 1px), linear-gradient(90deg, rgb(46, 184, 92) 1px, transparent 1px); background-size: 60px 60px;"></div>
<span class="orb absolute -right-[14%] block rounded-full blur-[6px] [animation:qr-drift_17s_ease-in-out_infinite]" style="background:radial-gradient(circle at 30% 30%, rgba(70,125,255,0.24), rgba(70,125,255,0) 68%)"></span>
</body></html>"#;
        let (out, outcome) = process_source(html, "dead-code.html", "html", None);
        assert!(outcome.changed, "expected dead-code cleanup edits");
        assert!(!out.contains(".closing-cta::after"), "orphan pseudo-element should be removed: {out}");
        assert!(!out.contains(".grid-bg {"), "paintless decorative overlay rule should be removed: {out}");
        assert!(!out.contains("<div class=\"grid-bg\"></div>"), "dead .grid-bg overlay div should be removed: {out}");
        assert!(!out.contains("opacity-[0.04]"), "empty absolute grid overlay div should be removed: {out}");
        assert!(!out.contains("qr-drift_17s"), "empty blurred drifting orb span should be removed: {out}");
        assert!(!out.contains("@keyframes qr-drift"), "orphan @keyframes qr-drift should be removed: {out}");
        assert!(!out.contains("style=\"\""), "empty style attribute must never remain: {out}");
        assert!(!out.contains("class=\"\""), "empty class attribute must never remain: {out}");
    }

    #[test]
    fn brand_logo_gradient_and_meaningful_borders_are_never_removed() {
        let html = r#"<!doctype html><html><head><style>
.brand-logo { background: linear-gradient(90deg, #38bdf8, #818cf8); -webkit-background-clip: text; -webkit-text-fill-color: transparent; }
blockquote { border-left: 4px solid #475569; border-radius: 8px; background: #fff; }
.alert-critical { border-left: 4px solid #dc2626; border-radius: 8px; background: #fef2f2; }
button:focus-visible { box-shadow: 0 0 14px rgba(59, 130, 246, 0.6); }
kbd { border: 1px solid #ccc; border-bottom: 2px solid #999; border-radius: 4px; }
</style></head><body>
<header><a href="/" class="brand-logo">ACME</a></header>
<blockquote>Real quote</blockquote>
<div class="alert-critical" role="alert">Outage</div>
<button>Go</button><kbd>Esc</kbd>
</body></html>"#;
        let (out, outcome) = process_source(html, "protected.html", "html", None);
        assert!(!outcome.changed, "expected zero edits, got: {:?}", outcome.edits);
        assert_eq!(out, html);
    }

    #[test]
    fn hero_eyebrow_chip_is_disabled_in_allowlist() {
        let html = r#"<!doctype html><html><head><style>
h1 { font-size: 56px; }
.eb { font-size: 12px; text-transform: uppercase; letter-spacing: 0.16em; }
</style></head><body>
<header><nav><a href="/changelog" aria-current="page">Changelog</a></nav></header>
<nav aria-label="Breadcrumb"><a href="/">Home</a><span>/</span><span>Receipt tracker</span></nav>
<section><span class="eb">Pricing</span><h1>Priced like software</h1></section>
<section><span class="eb">Receipt tracker</span><h1>Receipt tracker</h1></section>
<section><span class="eb">Documentation</span><h1>A backend your whole team can use.</h1></section>
<section><span class="eb">Features</span><h1>Built to be lived in, not just visited.</h1></section>
</body></html>"#;
        let (out, outcome) = process_source(html, "eyebrow.html", "html", None);
        assert!(!outcome.changed, "hero-eyebrow-chip must be disabled in Round 5 allowlist: {:?}", outcome.edits);
        assert_eq!(out, html);
    }

    #[test]
    fn dark_glow_lightness_and_saturation_floor_keeps_dark_and_muted_elevation_shadows() {
        let html = r#"<!doctype html><html><head><style>
body { background: #ffffff; color: #111827; }
.newsletter { background: #fff; border-radius: 10px; box-shadow: 0 0 150px 20px rgba(70, 27, 118, .15); }
.btn-primary { background: #111827; color: #fff; box-shadow: oklch(0.3 0.1 250 / 0.3) 0px 1px inset, oklch(0.2 0.1 250 / 0.35) 0px 6px 20px -6px; }
</style></head><body>
<div class="newsletter">Subscribe</div>
<button class="btn-primary">Continue</button>
</body></html>"#;
        let (out, outcome) = process_source(html, "dark-glow-floor.html", "html", Some(&all_allowed_rules()));
        assert!(!outcome.changed, "dark/muted elevation shadows (#16, #19) must not be stripped, got: {:?}", outcome.edits);
        assert_eq!(out, html);
    }

    #[test]
    fn dead_code_removes_empty_media_block_local_custom_props_and_dead_grid_class() {
        let html = r#"<!doctype html><html><head><style>
body { background: #0a0c14; color: #fff; }
.glow-card { border: 1px solid rgba(255,255,255,0.12); box-shadow: 0 0 25px rgba(99, 102, 241, 0.55); }
@media screen and (min-width: 768px) { .glow-card { box-shadow: 0 0 32px rgba(99, 102, 241, 0.65); } }
.layout-4 .sub { --sub-grad-1: #957efc; --sub-grad-2: #deb1ff; font-size: 14px; background: linear-gradient(91deg, var(--sub-grad-1) 0%, var(--sub-grad-2) 100%); background-clip: text; -webkit-background-clip: text; -webkit-text-fill-color: transparent; }
.grid-overlay { background-image: linear-gradient(rgba(255,255,255,0.12) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.12) 1px, transparent 1px); background-size: 60px 60px; }
</style></head><body>
<div class="glow-card">Card</div>
<div class="layout-4"><span class="sub">Subtitle</span></div>
<section class="hero grid-overlay"><h1>Heading</h1></section>
</body></html>"#;
        let (out, outcome) = process_source(html, "r5-deadcode.html", "html", Some(&all_allowed_rules()));
        assert!(outcome.changed);
        // Empty @media block deleted (#15).
        assert!(!out.contains("@media screen and (min-width: 768px)"), "empty @media block must be removed: {out}");
        // Unreferenced custom properties deleted (#23, #47).
        assert!(!out.contains("--sub-grad-1"), "orphan --sub-grad-1 must be removed: {out}");
        assert!(!out.contains("--sub-grad-2"), "orphan --sub-grad-2 must be removed: {out}");
        // Dead `.grid-overlay` class stripped from surviving `<section class="hero">` (#8).
        assert!(!out.contains("grid-overlay"), "dead .grid-overlay rule and class must be removed: {out}");
        assert!(out.contains("<section class=\"hero\">"), "surviving section must keep other classes: {out}");

        // Fixed-size 1920x1080 media frame grid must be preserved (#5).
        let frame_html = r#"<!doctype html><html><body>
<div style="width: 1920px; height: 1080px; overflow: hidden;"><div style="position: absolute; inset: 0px; opacity: 0.55; background-image: linear-gradient(rgb(233, 240, 250) 1px, transparent 1px), linear-gradient(90deg, rgb(233, 240, 250) 1px, transparent 1px); background-size: 72px 72px;"></div></div>
</body></html>"#;
        let (frame_out, frame_outcome) = process_source(frame_html, "frame-grid.html", "html", None);
        assert!(!frame_outcome.changed, "grid inside 1920x1080 overflow-hidden media frame must be preserved: {:?}", frame_outcome.edits);
        assert_eq!(frame_out, frame_html);
    }

    #[test]
    fn dark_glow_skips_inline_shadow_unmasking_utility_and_sole_edge_controls() {
        let html = r#"<!doctype html><html><head><style>
body { background: #ffffff; color: #111827; }
.swiper-btn-prev { width: 50px; height: 50px; background: #ffffff; box-shadow: rgba(0, 97, 201, 0.2) 0px 0px 30px; }
.base-rule-shadow { box-shadow: 0 25px 50px -12px rgba(0,0,0,0.25); }
</style></head><body>
<span class="relative block rounded-full shadow-2xl" style="box-shadow: rgba(34, 197, 94, 0.5) 0px 10px 28px;">Avatar</span>
<div class="base-rule-shadow" style="box-shadow: rgba(99, 102, 241, 0.6) 0px 0px 28px;">Card</div>
<button class="swiper-btn-prev">Prev</button>
</body></html>"#;
        let (out, outcome) = process_source(html, "dark-glow-guards.html", "html", Some(&all_allowed_rules()));
        assert!(!outcome.changed, "inline shadow unmasking class/rule and sole-edge control must be skipped, got edits: {:?}", outcome.edits);
        assert_eq!(out, html);
    }

    #[test]
    fn codex_grid_refuses_card_art_illustrations_and_cleans_dead_grid_element_and_card_lift() {
        let html = r#"<!doctype html><html><head><style>
.course-card {
  --course-card-bg: #fff;
  --course-card-grid: rgba(42, 74, 74, 0.14);
  position: relative;
  background: var(--course-card-bg);
}
.course-card::before {
  content: "";
  position: absolute;
  inset: 0px;
  background-image: linear-gradient(var(--course-card-grid) 1px, transparent 1px), linear-gradient(90deg, var(--course-card-grid) 1px, transparent 1px);
  background-size: 72px 72px;
  opacity: 0.34;
  pointer-events: none;
}
.course-card h2, .course-card p { position: relative; z-index: 1; }
.course-card div { position: relative; z-index: 1; }
.grid-bg {
  position: absolute;
  inset: 0;
  pointer-events: none;
  background-image: linear-gradient(rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.08) 1px, transparent 1px);
  background-size: 34px 34px;
}
</style></head><body>
<header><div class="grid-bg"></div><h1>Hero</h1></header>
<article class="course-card"><h2>Vision</h2><p>Course info</p></article>
</body></html>"#;
        let (out, outcome) = process_source(html, "grid-r4.html", "html", None);
        assert!(outcome.changed, "expected grid cleanup edits, skipped={:?}", outcome.skipped);
        // Header `.grid-bg` rule AND empty `<div class="grid-bg"></div>` both removed (#1, #7).
        assert!(!out.contains(".grid-bg"), "grid-bg rule should be removed: {out}");
        assert!(!out.contains("<div class=\"grid-bg\"></div>"), "empty grid-bg div should be removed: {out}");
        // Course card `::before` and orphan `--course-card-grid` removed (#6), while
        // EVERY descendant rule keeps `position: relative` so stretched links or positioned
        // children never lose their anchor (#2, #7), stripping only `z-index: 1`.
        assert!(!out.contains(".course-card::before"), "course-card::before should be removed: {out}");
        assert!(!out.contains("--course-card-grid"), "orphan --course-card-grid should be removed: {out}");
        assert!(out.contains(".course-card h2, .course-card p { position: relative; }"), "`.course-card h2, .course-card p` must keep `position: relative` while stripping `z-index: 1`: {out}");
        assert!(out.contains(".course-card div { position: relative; }"), "container `.course-card div` must keep `position: relative` while stripping `z-index: 1`: {out}");

        // Card art illustration grid must be refused (#5).
        let card_art_html = r#"<!doctype html><html><body>
<div class="card"><span class="relative block min-h-[154px] overflow-hidden"><span aria-hidden="true" class="absolute inset-0 opacity-[0.22]" style="background-image:linear-gradient(#334155 1px, transparent 1px), linear-gradient(90deg, #334155 1px, transparent 1px);background-size:28px 28px"></span><span aria-hidden="true" class="absolute inset-x-0 bottom-0 h-[30px] bg-slate-700"></span><span aria-hidden="true" class="absolute bottom-[62px] right-[18px] h-[10px] w-[72px] bg-slate-500"></span></span></div>
</body></html>"#;
        let (art_out, art_outcome) = process_source(card_art_html, "card-art.html", "html", None);
        assert!(!art_outcome.changed, "card illustration grid must be preserved, got edits: {:?}", art_outcome.edits);
        assert_eq!(art_out, card_art_html);
    }

    #[test]
    fn gradient_text_skips_wordmark_next_to_logo_and_cleans_invalid_webkit_and_anim_delays() {
        let html = r##"<!doctype html><html><head><style>
.start-label {
  background-image: linear-gradient(100deg, #111 0%, #38bdf8 50%, #ec4899 100%);
  color: rgba(0, 0, 0, 0);
  background-position: 130% 0px;
  background-size: 300% 100%;
  background-clip: text;
  font-weight: 600;
  animation: 3.6s ease-in-out infinite start-sweep;
}
.row:nth-child(2) .start-label { animation-delay: -1s; }
.row:nth-child(3) .start-label { animation-delay: -2s; }
@keyframes start-sweep { 0% { background-position-x: 130%; } 100% { background-position-x: -30%; } }
</style></head><body>
<div class="row"><button><svg><path d="M0 0"/></svg><span class="start-label">Create in Studio</span></button></div>
<span class="tooltip-text" style="color:transparent;background-image:radial-gradient(circle,#f779c8 0,#ff005b 100%);background-clip:text;webkit-background-clip:text;">Wan 3.0</span>
<footer><div><svg><path d="M0 0"/></svg><span class="text-xl font-bold bg-gradient-to-r from-indigo-400 to-pink-500 bg-clip-text text-transparent">Playful Game Verse</span></div></footer>
</body></html>"##;
        let (out, outcome) = process_source(html, "grad-r4.html", "html", Some(&all_allowed_rules()));
        assert!(outcome.changed);
        // Invalid `webkit-background-clip:text;` cleaned and empty style attribute removed (#23).
        assert!(!out.contains("webkit-background-clip"), "invalid webkit-background-clip must be removed: {out}");
        assert!(!out.contains("style=\"\""), "empty style attr must not remain: {out}");
        // Dead `:nth-child` animation-delay rules AND orphan `@keyframes start-sweep` removed (#29).
        assert!(!out.contains("animation-delay"), "orphan animation-delay rules must be removed: {out}");
        assert!(!out.contains("@keyframes start-sweep"), "orphan keyframes must be removed: {out}");
        // Wordmark next to logo SVG in footer preserved (#28).
        assert!(out.contains("from-indigo-400 to-pink-500 bg-clip-text text-transparent\">Playful Game Verse"), "wordmark next to logo must be preserved: {out}");
    }

    #[test]
    fn dark_glow_removes_dead_zero_hover_transition_base_shadow() {
        let html = r#"<!doctype html><html><head><style>
body { background: #0b0f19; color: #fff; }
.btn--primary { background: #3b82f6; color: #fff; box-shadow: 0 0 0 0 rgba(59,130,246,.5); }
.btn--primary:hover { transform: translateY(-2px); box-shadow: 0 14px 40px -10px rgba(59,130,246,.7); }
</style></head><body><button class="btn--primary">Start</button></body></html>"#;
        let (out, outcome) = process_source(html, "hover-zero.html", "html", Some(&all_allowed_rules()));
        assert!(outcome.changed);
        assert!(!out.contains("box-shadow:"), "both hover glow and zero base transition seed should be removed: {out}");
        assert!(out.contains("transform: translateY(-2px);"), "hover transform lift must be preserved: {out}");
    }

    #[test]
    fn radial_spotlight_removes_sibling_glow_series_whole_and_cleans_cross_file_keyframes() {
        let dir = std::env::temp_dir().join(format!("distill-r4-series-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let html_file = dir.join("index.html");
        let css_file = dir.join("linked.css");
        let html = r#"<!doctype html><html><head><link rel="stylesheet" href="./linked.css"></head><body>
<section class="relative">
  <div class="pointer-events-none absolute inset-0 z-0 overflow-hidden" aria-hidden="true"><span class="orb absolute block rounded-full blur-[6px] [animation:qr-drift_17s_ease-in-out_infinite]" style="background:radial-gradient(circle at 30% 30%, rgba(70,125,255,0.24), rgba(70,125,255,0) 68%)"></span><span class="orb absolute block rounded-full blur-[8px] [animation:qr-drift2_21s_ease-in-out_infinite]" style="background:radial-gradient(circle at 60% 40%, rgba(232,163,61,0.12), rgba(232,163,61,0) 68%)"></span><span class="absolute inset-0 block [mask-image:linear-gradient(black,transparent)]"></span></div>
  <h1>QuickRefs</h1>
</section>
<script>self.__next_f.push([1,"qr-drift qr-drift2"]);</script>
</body></html>"#;
        let css = r#"body { background: #0b0d13; color: #fff; }
.orb { position: absolute; width: 320px; height: 320px; }
.\[animation\:qr-drift_17s_ease-in-out_infinite\] { animation: 17s ease-in-out infinite qr-drift; }
.\[animation\:qr-drift2_21s_ease-in-out_infinite\] { animation: 21s ease-in-out infinite qr-drift2; }
@keyframes qr-drift { 0% { transform: translate(0, 0); } 100% { transform: translate(10px, 10px); } }
@keyframes qr-drift2 { 0% { transform: translate(0, 0); } 100% { transform: translate(-10px, 10px); } }
"#;
        std::fs::write(&html_file, html).unwrap();
        std::fs::write(&css_file, css).unwrap();

        let opts = DistillOptions {
            paths: vec![dir.clone()],
            write: true,
            rules: None,
            json: false,
            ..Default::default()
        };
        let outcome = execute(&opts).unwrap();
        assert!(outcome.summary.files_changed >= 2, "both index.html and linked.css should change: {:?}", outcome);
        let new_html = std::fs::read_to_string(&html_file).unwrap();
        let new_css = std::fs::read_to_string(&css_file).unwrap();
        // Both drifting orbs removed together (no partial series!), masked texture sibling preserved!
        assert!(!new_html.contains("qr-drift_17s"), "first orb should be removed: {new_html}");
        assert!(!new_html.contains("qr-drift2_21s"), "twin orb should also be removed as whole series: {new_html}");
        assert!(new_html.contains("[mask-image:"), "non-orb masked sibling should be preserved: {new_html}");
        // Cross-file orphan `@keyframes qr-drift` & `@keyframes qr-drift2` and utility rules removed!
        assert!(!new_css.contains("@keyframes qr-drift"), "orphan @keyframes qr-drift must be removed: {new_css}");
        assert!(!new_css.contains("@keyframes qr-drift2"), "orphan @keyframes qr-drift2 must be removed: {new_css}");
        assert!(!new_css.contains("qr-drift_17s"), "orphan arbitrary animation utility must be removed: {new_css}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn em_dash_overuse_is_disabled_in_allowlist() {
        let html = r#"<!doctype html><html><body><main>
<p>One — two — three.</p>
<p>Alpha — beta, gamma — delta.</p>
<p>Five — six — seven.</p>
<p>Eight — nine — ten.</p>
<p>Eleven — twelve — thirteen.</p>
<code>a — b — c</code>
<blockquote>Quote — Author</blockquote>
<footer>— Jane Doe</footer>
</main></body></html>"#;
        let (out, outcome) = process_source(html, "prose.html", "html", None);
        assert!(!outcome.changed, "em-dash-overuse is disabled in the allowlist");
        assert_eq!(out, html);
    }

    #[test]
    fn spinners_finite_pulses_and_non_cursor_shapes_are_never_removed() {
        let html = r#"<!doctype html><html><head><style>
.spinner { width: 14px; height: 14px; border-radius: 50%; border: 2px solid #ccc; border-top-color: #3b82f6; animation: spin 0.8s linear infinite; }
.fake-pulse { width: 8px; height: 8px; border-radius: 50%; animation: pulse-ring 1s linear infinite; }
.nudge { width: 8px; height: 8px; border-radius: 50%; animation: pulse 0.6s ease-out 3; }
.round-dot { display: inline-block; width: 8px; height: 8px; background: #22c55e; border-radius: 50%; animation: blink 2s steps(1) infinite; }
.big-panel { display: inline-block; width: 200px; height: 90px; background: #222; animation: blink 2s steps(1) infinite; }
@keyframes spin { to { transform: rotate(360deg); } }
@keyframes pulse-ring { to { transform: rotate(180deg); } }
@keyframes pulse { 50% { opacity: 0.4; } }
@keyframes blink { 50% { opacity: 0; } }
</style></head><body>
<div class="hero">
  <span class="spinner"></span>
  <span class="fake-pulse"></span>
  <span class="nudge"></span>
  <span class="round-dot"></span>
  <span class="big-panel"></span>
</div>
</body></html>"#;
        let (out, outcome) = process_source(html, "motion-pass.html", "html", None);
        assert!(!outcome.changed, "expected zero edits, got: {:?}", outcome.edits);
        assert_eq!(out, html);
    }

    #[test]
    fn pricing_matrix_em_dashes_do_not_trigger_prose_rewrite() {
        let html = r#"<!doctype html><html><body><main>
<p>Compare plans — one dash in prose.</p>
<table>
  <tr><th>Feature</th><th>Free</th><th>Pro</th></tr>
  <tr><td>SSO</td><td>—</td><td>Yes</td></tr>
  <tr><td>Audit log</td><td>—</td><td>Yes</td></tr>
  <tr><td>SAML</td><td>—</td><td>Yes</td></tr>
  <tr><td>SLA</td><td>—</td><td>Yes</td></tr>
  <tr><td>Support</td><td>—</td><td>Yes</td></tr>
  <tr><td>Custom</td><td>—</td><td>Yes</td></tr>
</table>
</main></body></html>"#;
        let (out, outcome) = process_source(html, "pricing.html", "html", None);
        assert!(!outcome.changed, "expected zero edits, got: {:?}", outcome.edits);
        assert_eq!(out, html);
    }

    #[test]
    fn rich_opaque_radial_artwork_is_never_removed() {
        let html = r#"<!doctype html><html><head><style>
body { background: #0b0d13; color: #fff; }
.art { width: 800px; height: 500px; background-image: radial-gradient(circle, rgba(255,0,128,0.90) 0%, rgba(121,40,202,0.85) 50%, transparent); }
</style></head><body><div class="art"><h1>Studio</h1></div></body></html>"#;
        let (out, outcome) = process_source(html, "art.html", "html", None);
        assert!(!outcome.changed, "expected zero edits, got: {:?}", outcome.edits);
        assert_eq!(out, html);
    }

    #[test]
    fn one_colour_gradient_text_and_list_separator_dashes_and_square_pseudo_bars_stay_untouched() {
        let html = r##"<!doctype html><html><body>
<h2 style="background-image: linear-gradient(rgb(14, 15, 18) 0%, rgb(14, 15, 18) 53%); -webkit-background-clip: text; background-clip: text; color: transparent">Solid ramp</h2>
<ul>
  <li><span>Time &amp; Date — A clean clock and calendar.</span></li>
  <li><span>Weather — Current conditions for any city.</span></li>
  <li><span>Headlines — Top national news stories.</span></li>
  <li><span>Quotes — A fresh quote every morning.</span></li>
  <li><span>Markets — Today's biggest stock movers.</span></li>
  <li><a href="#a">Getting started</a> — the demo and setup.</li>
</ul>
</body></html>"##;
        let (out, outcome) = process_source(html, "protected-list.html", "html", None);
        assert!(!outcome.changed, "expected zero edits, got: {:?}", outcome.edits);
        assert_eq!(out, html);

        let css = r##".p-before-square::before { content: ""; position: absolute; top: 0; bottom: 0; left: 0; width: 3px; background: #9ca3af; }
.p-reset { border-radius: 8px; border-left: 3px solid #0d9488; background: #fff; }
.p-reset { border-radius: 0; }
"##;
        let (css_out, css_outcome) = process_source(css, "square.css", "css", None);
        assert!(!css_outcome.changed, "expected zero CSS edits, got: {:?}", css_outcome.edits);
        assert_eq!(css_out, css);
    }

    #[test]
    fn uncoverroads_minified_single_line_regression_never_corrupts_offsets() {
        // Regression built from uncoverroads.com (Round 5 blocker #6 and #53):
        // minified single-line <body> containing 3 `grid-overlay` divs (including
        // non-painting inline `style="opacity: 1;"` and `style="transform: translateY(-3%);"`),
        // `text-gradient-glow`/`text-gradient-warm` spans, unrelated `mr-[0.3em]` / `text-2xl`
        // spans, an `<h3>The Gap-Filler</h3>` + badge, and a mailto icon button.
        let dir = std::env::temp_dir().join(format!("distill-r6-uncoverroads-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let html_file = dir.join("index.html");
        let css_file = dir.join("styles.css");
        let css = r#"body { background: #09090b; color: #fafafa; }
.grid-overlay { background-image: linear-gradient(rgba(255,255,255,0.06) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.06) 1px, transparent 1px); background-size: 64px 64px; }
.text-gradient-glow { background: linear-gradient(135deg, #fbbf24, #f97316); -webkit-background-clip: text; background-clip: text; -webkit-text-fill-color: transparent; }
.text-gradient-warm { background: linear-gradient(90deg, #f59e0b, #ef4444); -webkit-background-clip: text; background-clip: text; color: transparent; }
.halo-only { box-shadow: 0 0 28px rgba(59,130,246,0.65); }
"#;
        let html = concat!(
            "<!doctype html><html><head><title>Product</title><link rel=\"stylesheet\" href=\"./styles.css\"></head>",
            "<body><main>",
            "<section class=\"relative\"><div class=\"absolute inset-0 grid-overlay opacity-30\"></div>",
            "<div class=\"absolute inset-0 grid-overlay\" style=\"opacity: 1;\"></div>",
            "<div class=\"absolute inset-0 grid-overlay\" style=\"transform: translateY(-3%);\"></div>",
            "<h1><span class=\"mr-[0.3em]\">not</span> <span class=\"text-gradient-glow italic inline-block\">ordinary</span></h1>",
            "<div class=\"card halo-only\"><span class=\"text-2xl\">🗺️</span><h3>The Gap-Filler</h3><span class=\"badge\">Only when the day is light</span></div>",
            "<div class=\"card\"><span class=\"text-2xl\">🧭</span><p><span class=\"text-gradient-warm italic inline-block\">Route magic</span></p></div>",
            "<a href=\"mailto:hi@example.com\" class=\"h-7 w-7 rounded-full bg-primary flex items-center justify-center\"><svg><path d=\"M0 0\"/></svg></a>",
            "</section></main></body></html>"
        );
        std::fs::write(&html_file, html).unwrap();
        std::fs::write(&css_file, css).unwrap();

        let opts = DistillOptions {
            paths: vec![dir.clone()],
            write: true,
            rules: Some(all_allowed_rules()),
            json: false,
            ..Default::default()
        };
        let outcome = execute(&opts).unwrap();
        assert!(outcome.summary.files_changed >= 2, "expected both css and html updated: {:?}", outcome);
        let new_html = std::fs::read_to_string(&html_file).unwrap();
        let new_css = std::fs::read_to_string(&css_file).unwrap();

        assert!(!new_css.contains(".grid-overlay"), "grid-overlay rule should be removed: {new_css}");
        assert!(!new_css.contains(".halo-only"), "emptied halo-only rule should be removed: {new_css}");
        assert!(new_css.contains(".text-gradient-glow") && new_css.contains("color: #fbbf24"), "text-gradient-glow should repaint to solid stop #fbbf24: {new_css}");
        assert!(new_css.contains(".text-gradient-warm") && new_css.contains("color: #f59e0b"), "text-gradient-warm should repaint to solid stop #f59e0b: {new_css}");
        assert!(!new_html.contains("grid-overlay"), "all empty grid-overlay divs should be removed: {new_html}");
        assert!(!new_html.contains("halo-only"), "dead halo-only class stripped cleanly without offset corruption: {new_html}");
        assert!(!new_html.contains("style=\"opacity: 1;\""), "empty opacity overlay div should be removed: {new_html}");
        assert!(!new_html.contains("style=\"transform: translateY(-3%);\""), "empty transform overlay div should be removed: {new_html}");
        assert!(new_html.contains("<h3>The Gap-Filler</h3>"), "h3 content must be 100% preserved: {new_html}");
        assert!(new_html.contains("Only when the day is light"), "badge must be 100% preserved: {new_html}");
        assert!(new_html.contains("<span class=\"mr-[0.3em]\">not</span>"), "unrelated mr-[0.3em] class must be intact: {new_html}");
        assert!(new_html.contains("<span class=\"text-2xl\">🗺️</span>"), "emoji span class must be intact: {new_html}");
        assert!(new_html.contains("<span class=\"text-2xl\">🧭</span>"), "second emoji span class must be intact: {new_html}");
        assert!(new_html.contains("class=\"h-7 w-7 rounded-full bg-primary flex items-center justify-center\""), "mailto button classes must be intact: {new_html}");
        assert!(new_html.contains("<span class=\"text-gradient-glow italic inline-block\">ordinary</span>"), "repainted text-gradient-glow class stays intact: {new_html}");
        assert!(new_html.contains("<span class=\"text-gradient-warm italic inline-block\">Route magic</span>"), "repainted text-gradient-warm class stays intact: {new_html}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hard_html_invariant_catches_text_tree_and_class_corruption() {
        let before = "<!doctype html><html><body><div class=\"card\"><h3>The Gap-Filler</h3><span class=\"text-2xl\">Hi</span></div></body></html>";
        let bad_del = "<!doctype html><html><body><div class=\"card\"><span class=\"text-2xl\">Hi</span></div></body></html>";
        let fake_del = vec![SpanEdit {
            start: 49,
            end: 72,
            replacement: String::new(),
            rule: "codex-grid-background".to_string(),
            line: 1,
            action: "remove-empty-decorative-element".to_string(),
            detail: String::new(),
        }];
        assert!(
            verify_html_file_invariant(before, bad_del, &fake_del).is_err(),
            "invariant must reject visible text / h3 deletion"
        );

        let bad_cls = "<!doctype html><html><body><div class=\"card\"><h3>The Gap-Filler</h3><span class=\"italic inline-block\">Hi</span></div></body></html>";
        let fake_cls = vec![SpanEdit {
            start: 85,
            end: 93,
            replacement: "italic inline-block".to_string(),
            rule: "gradient-text".to_string(),
            line: 1,
            action: "remove-dead-class".to_string(),
            detail: String::new(),
        }];
        assert!(
            verify_html_file_invariant(before, bad_cls, &fake_cls).is_err(),
            "invariant must reject foreign class overwrite"
        );

        let before_ok = "<!doctype html><html><body><span class=\"text-gradient-glow italic\">Hi</span></body></html>";
        let after_ok = "<!doctype html><html><body><span class=\"italic\">Hi</span></body></html>";
        let real_cls = vec![SpanEdit {
            start: 40,
            end: 65,
            replacement: "italic".to_string(),
            rule: "gradient-text".to_string(),
            line: 1,
            action: "remove-dead-class".to_string(),
            detail: String::new(),
        }];
        assert!(
            verify_html_file_invariant(before_ok, after_ok, &real_cls).is_ok(),
            "invariant should allow legitimate strict-subset class strip"
        );
    }

    #[test]
    fn round6_codex_grid_canvas_frame_illustration_and_vue_drift_cleanup() {
        let flow_html = r#"<!doctype html><html><head><style>
.flow-frame {
  border: 1px solid #d4d4d8;
  overflow: hidden;
  background-image: linear-gradient(rgba(0,0,0,0.06) 1px, transparent 1px), linear-gradient(90deg, rgba(0,0,0,0.06) 1px, transparent 1px);
  background-position: -1px -1px;
  background-size: 96px 64px;
}
</style></head><body><div class="flow-frame"><div class="flow-window"><h3>Pipeline</h3></div></div></body></html>"#;
        let (flow_out, flow_outcome) = process_source(flow_html, "flow.html", "html", None);
        assert!(!flow_outcome.changed, ".flow-frame canvas holding content children must be refused: {:?}", flow_outcome.edits);
        assert_eq!(flow_out, flow_html);

        let art_html = r#"<!doctype html><html><body>
<div class="card"><span class="relative block min-h-[154px] flex-1 overflow-hidden bg-slate-900"><span aria-hidden="true" class="absolute inset-0 opacity-[0.22]" style="background-image:linear-gradient(#334155 1px, transparent 1px), linear-gradient(90deg, #334155 1px, transparent 1px);background-size:28px 28px"></span><span aria-hidden="true" class="absolute inset-x-0 bottom-0 h-[30px] bg-slate-700"></span><span aria-hidden="true" class="absolute bottom-[62px] right-[18px] h-[10px] w-[72px] bg-slate-500"></span><span class="relative text-xs">Node A</span></span></div>
</body></html>"#;
        let (art_out, art_outcome) = process_source(art_html, "engineforge.html", "html", None);
        assert!(!art_outcome.changed, "card-art panel grid must be refused: {:?}", art_outcome.edits);
        assert_eq!(art_out, art_html);

        let vue_grid_html = r#"<!doctype html><html><head><style>
.hero-bg-grid[data-v-46948a96] {
  position: absolute;
  inset: 0;
  pointer-events: none;
  background-image: linear-gradient(rgba(255,255,255,0.06) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.06) 1px, transparent 1px);
  background-position: -1px -1px;
  background-size: 40px 40px;
  animation: grid-drift-46948a96 20s linear infinite;
}
@keyframes grid-drift-46948a96 { 0% { transform: translate(0, 0); } 100% { transform: translate(40px, 40px); } }
</style></head><body><section><div class="hero-bg-grid" data-v-46948a96=""></div><h1>Welcome</h1></section></body></html>"#;
        let (vue_out, vue_outcome) = process_source(vue_grid_html, "vue-grid.html", "html", None);
        assert!(vue_outcome.changed, "expected vue hero-bg-grid removed: {:?}", vue_outcome.skipped);
        assert!(!vue_out.contains(".hero-bg-grid"), "emptied .hero-bg-grid rule should be deleted: {vue_out}");
        assert!(!vue_out.contains("grid-drift-46948a96"), "orphan grid-drift animation & keyframes should be deleted: {vue_out}");
        assert!(!vue_out.contains("<div class=\"hero-bg-grid\""), "empty hero-bg-grid div should be deleted: {vue_out}");
    }

    #[test]
    fn round6_gradient_text_product_name_guard_and_dead_code_cleanup() {
        let brand_html = r#"<!doctype html><html><head>
<title>Motor Speech Lab - Speech Therapy Made Fun</title>
<meta property="og:site_name" content="PACT - Website Compliance Audit Tool">
</head><body>
<h1><span>Motor Speech</span> <span class="bg-gradient-to-r from-indigo-500 to-pink-500 bg-clip-text text-transparent">Lab</span></h1>
<h2><span class="bg-gradient-to-r from-sky-400 to-indigo-500 bg-clip-text text-transparent">PACT</span></h2>
</body></html>"#;
        let (brand_out, brand_outcome) = process_source(brand_html, "brand-names.html", "html", Some(&all_allowed_rules()));
        assert!(!brand_outcome.changed, "product-name gradient-text must be skipped: {:?}", brand_outcome.edits);
        assert_eq!(brand_out, brand_html);

        let clean_html = r##"<!doctype html><html><head><title>Docs</title><style>
.AskAiButton_label__4YyvX::after {
  content: attr(data-label);
  position: absolute;
  inset: 0;
  background-image: linear-gradient(90deg, #ff0080, #7928ca, #0070f3);
  -webkit-background-clip: text;
  background-clip: text;
  color: transparent;
}
.AskAiButton_play__eJkPS .AskAiButton_label__4YyvX::after {
  animation: AskAiButton_label-gradient-in__n3UzD 1.2s ease forwards;
}
@keyframes AskAiButton_label-gradient-in__n3UzD { 0% { opacity: 0; } 100% { opacity: 1; } }
</style></head><body>
<h1>Build with <span style="background: linear-gradient(90deg, #3b82f6, #8b5cf6); -webkit-background-clip: text; background-clip: text; color: transparent">API</span></h1>
<h1>Ship <span style="background: linear-gradient(90deg, #f1f5f9, #cbd5e1); -webkit-background-clip: text; background-clip: text; color: transparent">Fast</span></h1>
<p class="animate-shiny font-semibold" style="background: linear-gradient(90deg, #fff, #94a3b8); -webkit-background-clip: text; background-clip: text; color: transparent">Fast shipping</p>
<h2 class="bg-gradient-to-r from-indigo-400 via-pink-500 to-amber-400 bg-clip-text text-transparent bg-[length:200%_auto] animate-gradient font-bold">Ship faster</h2>
<button class="AskAiButton_play__eJkPS"><span class="AskAiButton_label__4YyvX" data-label="Ask AI">Ask AI</span></button>
</body></html>"##;
        let (clean_out, clean_outcome) = process_source(clean_html, "grad-r6.html", "html", Some(&all_allowed_rules()));
        assert!(clean_outcome.changed, "expected Round 6 gradient-text cleanups: {:?}", clean_outcome.skipped);
        assert!(clean_out.contains("<h1>Build with <span style=\"color: #8b5cf6\">API</span></h1>"), "accent span with readable stop repaints to solid color: {clean_out}");
        assert!(clean_out.contains("<h1>Ship Fast</h1>"), "bare inline span with unreadable stops unwraps cleanly to inherited ink: {clean_out}");
        assert!(!clean_out.contains("animate-shiny"), "dead animate-shiny class must be removed: {clean_out}");
        assert!(clean_out.contains("class=\"font-semibold\""), "non-animation class kept: {clean_out}");
        assert!(!clean_out.contains("animate-gradient"), "dead animate-gradient class must be removed: {clean_out}");
        assert!(!clean_out.contains("bg-[length:200%_auto]"), "dead bg-[length:...] must be removed: {clean_out}");
        assert!(clean_out.contains("<h2 class=\"font-bold text-pink-500\">Ship faster</h2>"), "h2 keeps font-bold and gets contrast-checked text-pink-500: {clean_out}");
        assert!(!clean_out.contains("AskAiButton_label__4YyvX::after"), "both ::after base & modifier rules must be deleted: {clean_out}");
        assert!(!clean_out.contains("@keyframes AskAiButton_label-gradient-in__n3UzD"), "orphan ::after @keyframes must be deleted: {clean_out}");
    }

    #[test]
    fn round7_cochat_custom_props_preserved_when_still_referenced() {
        // #47 cochat.ai: when another declaration (in the same rule or another rule)
        // still uses `var(--value-color-1)`, `--value-color-1` MUST NOT be deleted.
        let still_used_html = r##"<!doctype html><html><head><style>
.pxl-heading__style-gradient { background: linear-gradient(90deg, #fff, #535353); background-clip: text; -webkit-background-clip: text; -webkit-text-fill-color: transparent; }
.pxl-image-box__content-sub-title {
  --value-color-1: #957efc;
  --value-color-2: #deb1ff;
  border-color: var(--value-color-1);
  background: linear-gradient(91deg, var(--value-color-1) -1.38%, var(--value-color-2) 100%);
  background-clip: text;
  -webkit-background-clip: text;
  -webkit-text-fill-color: transparent;
}
.other-badge { color: var(--value-color-2); }
</style></head><body>
<h2 class="pxl-heading__style-gradient">Headline</h2>
<div class="pxl-image-box__content-sub-title">Subtitle</div>
<span class="other-badge">Tag</span>
</body></html>"##;
        let (out, outcome) = process_source(still_used_html, "cochat.html", "html", Some(&all_allowed_rules()));
        assert!(outcome.changed, "gradient-text should still be removed: {:?}", outcome.skipped);
        assert!(out.contains("--value-color-1: #957efc;"), "--value-color-1 still used by border-color in same rule must be preserved: {out}");
        assert!(out.contains("--value-color-2: #deb1ff;"), "--value-color-2 still used by .other-badge must be preserved: {out}");

        // And when NOTHING else uses `--value-color-1/2`, both are cleaned up with the gradient.
        let unreferenced_html = r##"<!doctype html><html><head><style>
.pxl-image-box__content-sub-title {
  --value-color-1: #957efc;
  --value-color-2: #deb1ff;
  font-size: 14px;
  background: linear-gradient(91deg, var(--value-color-1) -1.38%, var(--value-color-2) 100%);
  background-clip: text;
  -webkit-background-clip: text;
  -webkit-text-fill-color: transparent;
}
</style></head><body><div class="pxl-image-box__content-sub-title">Subtitle</div></body></html>"##;
        let (out2, outcome2) = process_source(unreferenced_html, "cochat-clean.html", "html", Some(&all_allowed_rules()));
        assert!(outcome2.changed);
        assert!(!out2.contains("--value-color-1"), "truly unreferenced --value-color-1 should be removed: {out2}");
        assert!(!out2.contains("--value-color-2"), "truly unreferenced --value-color-2 should be removed: {out2}");
        assert!(out2.contains("font-size: 14px;"), "font-size preserved: {out2}");
    }

    #[test]
    fn round7_biglobe_modifier_override_glow_violet_halo_and_outreign_style_norm() {
        // #23 biglobe.ne.jp: modifier rule `.Service.--plus` solely overriding `.Service`'s base shadow must be skipped.
        let biglobe_html = r##"<!doctype html><html><head><style>
body { background: #f5f5f5; color: #111; }
.Service[data-astro-cid-u56yct4z] { border-radius: 11px; background-color: #fff; box-shadow: 0 1px 1px #00000014, 0 1px 6px #00000014; }
.Service[data-astro-cid-u56yct4z].--plus { box-shadow: 0 0 25px #b78f0d66; }
@media screen and (min-width: 768px) { .Service[data-astro-cid-u56yct4z].--plus { box-shadow: 0 0 32px #b78f0d66; } }
</style></head><body><a class="Service --plus" data-astro-cid-u56yct4z href="#p">Premium</a></body></html>"##;
        let (big_out, big_outcome) = process_source(biglobe_html, "biglobe.html", "html", Some(&all_allowed_rules()));
        assert!(!big_outcome.changed, "modifier rule overriding base shadow must be skipped: {:?}", big_outcome.edits);
        assert_eq!(big_out, biglobe_html);

        // #32 sonicscope.replit.app: outer zero-offset chromatic halo layer (`0.08 0 0 60px`)
        // paired with bright violet glow (`0.25 0 0 20px`) must ALSO be stripped cleanly.
        let sonic_html = r##"<!doctype html><html><head><style>
body { background: #0a0a16; color: #fff; }
.glass { background: rgba(10, 10, 22, 0.55); border: 1px solid rgba(255, 255, 255, 0.07); }
.glow-violet { box-shadow: rgba(139, 92, 246, 0.25) 0px 0px 20px, rgba(139, 92, 246, 0.08) 0px 0px 60px; }
</style></head><body><div class="glass glow-violet"><h1>SONICSCOPE</h1></div></body></html>"##;
        let (sonic_out, sonic_outcome) = process_source(sonic_html, "sonic.html", "html", Some(&all_allowed_rules()));
        assert!(sonic_outcome.changed, "expected .glow-violet completely removed: {:?}", sonic_outcome.skipped);
        assert!(!sonic_out.contains(".glow-violet"), "emptied .glow-violet rule must be removed completely: {sonic_out}");
        assert!(!sonic_out.contains("rgba(139, 92, 246, 0.08)"), "outer chromatic halo layer must not leak: {sonic_out}");
        assert!(sonic_out.contains("<div class=\"glass\">"), "dead glow-violet class stripped, glass kept: {sonic_out}");

        // #49, #54, #58, #61 outreign.io: strip `animate-shiny` + custom bg-position `animate-sweep`,
        // AND normalize leftover inline `style` value with ZERO leading space (`style="filter: ..."`).
        let outreign_html = r##"<!doctype html><html><head><style>
.animate-sweep { animation: bg-sweep 4s linear infinite; }
@keyframes bg-sweep { 0% { background-position: 0% 50%; } 100% { background-position: 200% 50%; } }
</style></head><body>
<h2><span class="italic animate-shiny" style="background-image: linear-gradient(to right, rgb(167, 139, 250) 0%, rgb(139, 92, 246) 50%, rgb(167, 139, 250) 100%); background-size: 200% auto; background-clip: text; -webkit-text-fill-color: transparent; filter: url(&quot;#c3-noise&quot;);">We tell you.</span></h2>
<h2><span class="italic" style="background-image: linear-gradient(to right, #f8fafc 0%, #e2e8f0 100%); background-clip: text; -webkit-text-fill-color: transparent; filter: url(&quot;#c3-noise&quot;);">Clean trim.</span></h2>
<h3 class="font-bold bg-gradient-to-r from-indigo-400 to-pink-500 bg-clip-text text-transparent animate-sweep">Sweep text</h3>
</body></html>"##;
        let (out_r, res_r) = process_source(outreign_html, "outreign.html", "html", Some(&all_allowed_rules()));
        assert!(res_r.changed, "expected outreign cleanups: {:?}", res_r.skipped);
        assert!(!out_r.contains("animate-shiny"), "dead animate-shiny must be stripped: {out_r}");
        assert!(out_r.contains("<h3 class=\"font-bold text-pink-500\">Sweep text</h3>"), "dead bg-position animate-sweep must be stripped from h3 and replaced with contrast-checked color: {out_r}");
        assert!(out_r.contains("style=\"color: #8b5cf6; filter: url(&quot;#c3-noise&quot;);\""), "accent span repaints to #8b5cf6 and preserves &quot;: {out_r}");
        assert!(out_r.contains("style=\"filter: url(&quot;#c3-noise&quot;);\""), "leftover inline style must have no leading space and preserve &quot;: {out_r}");
        assert!(!out_r.contains("style=\" filter:"), "must not leave leading space in style attr: {out_r}");
    }

    #[test]
    fn greptile_pr1761_regressions_all_fixed() {
        // 1. Grid removal preserves solid background color & unrelated linear gradients.
        let grid_bg_html = r#"<!doctype html><html><head><style>
.hero {
  background: linear-gradient(rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.08) 1px, transparent 1px) #0f172a;
  background-size: 40px 40px;
}
.banner {
  background-image: linear-gradient(180deg, #0b0d13, #141a2b), linear-gradient(rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.08) 1px, transparent 1px);
  background-size: 100% 100%, 40px 40px, 40px 40px;
}
</style></head><body><section class="hero"><h1>Hero</h1></section><section class="banner"><h2>Banner</h2></section></body></html>"#;
        let (out_g, res_g) = process_source(grid_bg_html, "grid-preserve.html", "html", None);
        assert!(res_g.changed);
        assert!(out_g.contains("background: #0f172a;"), "solid color in background shorthand must be preserved: {out_g}");
        assert!(out_g.contains("linear-gradient(180deg, #0b0d13, #141a2b)"), "non-grid gradient layer must be preserved: {out_g}");

        // 2. Shared custom property in sibling linked stylesheet is never deleted.
        let dir2 = std::env::temp_dir().join(format!("distill-sibling-css-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir2);
        std::fs::write(
            dir2.join("index.html"),
            r#"<!doctype html><html><head><link rel="stylesheet" href="./grid.css"><link rel="stylesheet" href="./theme.css"></head><body><div class="grid-bg"></div><p class="accent">Hi</p></body></html>"#,
        ).unwrap();
        std::fs::write(
            dir2.join("grid.css"),
            ":root { --accent: rgba(99,102,241,0.12); }\n.grid-bg { position: absolute; inset: 0; background-image: linear-gradient(var(--accent) 1px, transparent 1px), linear-gradient(90deg, var(--accent) 1px, transparent 1px); background-size: 32px 32px; }\n",
        ).unwrap();
        std::fs::write(
            dir2.join("theme.css"),
            ".accent { color: var(--accent); }\n",
        ).unwrap();
        let out2 = execute(&DistillOptions {
            paths: vec![dir2.clone()],
            write: true,
            rules: None,
            json: false,
            ..Default::default()
        }).unwrap();
        assert!(out2.summary.files_changed >= 1);
        let new_grid_css = std::fs::read_to_string(dir2.join("grid.css")).unwrap();
        assert!(new_grid_css.contains("--accent: rgba(99,102,241,0.12);"), "shared --accent used in sibling theme.css must not be deleted: {new_grid_css}");
        let _ = std::fs::remove_dir_all(&dir2);

        // 3. Empty overlay element referenced by `<script>` is NOT deleted.
        let script_html = r#"<!doctype html><html><head><style>
.grid-bg { position: absolute; inset: 0; background-image: linear-gradient(rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.08) 1px, transparent 1px); background-size: 36px 36px; }
</style></head><body><div class="grid-bg"></div><h1>Hi</h1><script>document.querySelector('.grid-bg').animate([], 100);</script></body></html>"#;
        let (out_s, res_s) = process_source(script_html, "script-ref.html", "html", None);
        assert!(res_s.changed);
        assert!(!out_s.contains(".grid-bg { position"), "grid rule deleted: {out_s}");
        assert!(out_s.contains("<div class=\"grid-bg\"></div>"), "script-referenced overlay div must stay in DOM: {out_s}");

        // 4. Inline `impeccable-disable-next-line` comment protects ignored rule (both CSS comment and HTML comment above heading) while unignored sibling still rewrites.
        let ignore_html = r#"<!doctype html><html><head><style>
/* impeccable-disable-next-line extreme-negative-tracking */
.tight-keep { font-size: 48px; letter-spacing: -0.09em; }
.tight-keep-html { font-size: 48px; letter-spacing: -0.09em; }
.tight-fix { font-size: 48px; letter-spacing: -0.09em; }
</style></head><body>
<h1 class="tight-keep">Keep this tight display headline</h1>
<!-- impeccable-disable-next-line extreme-negative-tracking -->
<h2 class="tight-keep-html">Keep via HTML comment ignore</h2>
<h2 class="tight-fix">Fix this tight display headline</h2>
</body></html>"#;
        let (out_i, res_i) = process_source(ignore_html, "ignore-comment.html", "html", None);
        assert!(res_i.changed);
        assert!(out_i.contains(".tight-keep { font-size: 48px; letter-spacing: -0.09em; }"), "CSS comment-ignored rule must stay untouched: {out_i}");
        assert!(out_i.contains(".tight-keep-html { font-size: 48px; letter-spacing: -0.09em; }"), "HTML comment-ignored heading rule must stay untouched: {out_i}");
        assert!(out_i.contains(".tight-fix { font-size: 48px; letter-spacing: -0.04em; }"), "unignored rule must still be fixed: {out_i}");

        // 5. CSS rule containing nested `& strong { ... }` keeps outer block instead of deleting nested styles.
        let nested_html = r#"<!doctype html><html><head><style>
.title {
  background: linear-gradient(90deg, #6366f1, #ec4899);
  -webkit-background-clip: text;
  background-clip: text;
  -webkit-text-fill-color: transparent;
  & strong { font-weight: 900; color: #111; }
}
</style></head><body><h1 class="title">Hello <strong>World</strong></h1></body></html>"#;
        let (out_n, res_n) = process_source(nested_html, "nested.html", "html", Some(&all_allowed_rules()));
        assert!(res_n.changed);
        assert!(out_n.contains("& strong { font-weight: 900; color: #111; }"), "nested CSS rule inside outer block must not be deleted: {out_n}");

        // 6. `collect_files` skips directory symlinks (no loop, no escape).
        #[cfg(unix)]
        {
            let dir6 = std::env::temp_dir().join(format!("distill-symlink-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir6);
            std::fs::create_dir_all(dir6.join("sub")).unwrap();
            std::fs::write(dir6.join("sub/index.html"), "<html></html>").unwrap();
            std::os::unix::fs::symlink(&dir6, dir6.join("sub/loop")).unwrap();
            let mut found = Vec::new();
            collect_files(&dir6, &mut found).unwrap();
            assert_eq!(found.len(), 1, "symlink loop must be skipped: {:?}", found);
            let _ = std::fs::remove_dir_all(&dir6);
        }

        // 7. `unified_diff` emits standard `\ No newline at end of file` marker.
        let diff_no_nl = unified_diff("a.txt", "line1\nold", "line1\nnew");
        assert!(
            diff_no_nl.contains("\\ No newline at end of file"),
            "unified_diff must mark unterminated EOF lines: {diff_no_nl}"
        );

        // 8. Multi-byte UTF-8 class name ending an edit span must not panic under `impeccable-disable` checks.
        let unicode_html = r#"<!doctype html><html><body>
<!-- impeccable-disable-next-line dark-glow -->
<h1 class="bg-gradient-to-r from-blue-500 to-pink-500 bg-clip-text text-transparent 标题">Hello</h1>
</body></html>"#;
        let (out_u, _) = process_source(unicode_html, "unicode-class.html", "html", Some(&all_allowed_rules()));
        assert!(out_u.contains("标题"), "unicode class edit must not panic and preserve unicode class: {out_u}");
    }

    #[test]
    fn detect_fix_respects_detect_config_ignores_scopes_and_no_inline_ignores() {
        let dir = std::env::temp_dir().join(format!("distill-detect-parity-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".impeccable")).unwrap();
        std::fs::create_dir_all(dir.join("vendor")).unwrap();
        std::fs::write(
            dir.join(".impeccable/config.json"),
            r#"{"detector":{"ignoreFiles":["vendor/**"],"ignoreRules":["codex-grid-background"]}}"#,
        )
        .unwrap();
        let page_html = r#"<!doctype html><html><head><style>
.grid-bg { position: absolute; inset: 0; background-image: linear-gradient(rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.08) 1px, transparent 1px); background-size: 36px 36px; }
.tight-keep { font-size: 48px; letter-spacing: -0.09em; }
.tight-fix { font-size: 48px; letter-spacing: -0.09em; }
</style></head><body>
<div class="grid-bg"></div>
<!-- impeccable-disable-next-line extreme-negative-tracking -->
<h1 class="tight-keep">Waived tight display headline</h1>
<h2 class="tight-fix">Reported tight display headline</h2>
</body></html>"#;
        std::fs::write(dir.join("index.html"), page_html).unwrap();
        std::fs::write(dir.join("vendor/ignored.html"), page_html).unwrap();

        // 1. Respects config ignoreFiles (vendor/**) + ignoreRules (codex-grid-background) + inline disable comment.
        let res = execute(&DistillOptions {
            paths: vec![dir.clone()],
            cwd: Some(dir.clone()),
            write: false,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(res.summary.files_scanned, 1, "vendor/ignored.html must be skipped by ignoreFiles");
        assert_eq!(res.summary.files_changed, 1);
        assert!(res.summary.edits_by_rule.get("codex-grid-background").is_none(), "ignoreRules must suppress codex-grid-background");
        assert_eq!(res.summary.edits_by_rule.get("extreme-negative-tracking"), Some(&1));
        assert!(res.files[0].diff.contains("+.tight-fix"), "unwaived heading fixed: {}", res.files[0].diff);
        assert!(!res.files[0].diff.contains("-.tight-keep"), "inline-ignored heading untouched: {}", res.files[0].diff);

        // 2. `--no-config` ignores config.json and inline comments alike (matches `detect --no-config`).
        let res_raw = execute(&DistillOptions {
            paths: vec![dir.clone()],
            cwd: Some(dir.clone()),
            write: false,
            config_enabled: false,
            inline_ignores_enabled: false,
            design_system_enabled: false,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(res_raw.summary.files_scanned, 2, "--no-config scans vendor/ignored.html too");
        assert!(res_raw.summary.edits_by_rule.get("codex-grid-background").is_some());

        // 3. `--scope type` fixes extreme-negative-tracking and does NOT touch codex-grid-background.
        let res_scope = execute(&DistillOptions {
            paths: vec![dir.join("index.html")],
            cwd: Some(dir.clone()),
            write: false,
            config_enabled: false,
            inline_ignores_enabled: false,
            design_system_enabled: false,
            scopes: vec!["type".to_string()],
            ..Default::default()
        })
        .unwrap();
        assert!(res_scope.summary.edits_by_rule.get("codex-grid-background").is_none(), "--scope type must exclude codex-grid-background");
        assert!(res_scope.summary.edits_by_rule.get("extreme-negative-tracking").is_some());

        // 4. `--changed` resolves returned relative paths against `opts.cwd` (not process cwd).
        let repo_dir = std::env::temp_dir().join(format!("distill-changed-cwd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo_dir);
        std::fs::create_dir_all(&repo_dir).unwrap();
        let git_ok = std::process::Command::new("git")
            .args(["-c", "init.defaultBranch=main", "init", "-q"])
            .current_dir(&repo_dir)
            .status()
            .is_ok_and(|s| s.success());
        if git_ok {
            let changed_html = r#"<!doctype html><html><head><style>.grid-bg { position: absolute; inset: 0; background-image: linear-gradient(rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.08) 1px, transparent 1px); background-size: 36px 36px; }</style></head><body><div class="grid-bg"></div><h1>Hi</h1></body></html>"#;
            std::fs::write(repo_dir.join("dirty.html"), changed_html).unwrap();
            let res_changed = execute(&DistillOptions {
                cwd: Some(repo_dir.clone()),
                changed: true,
                write: false,
                ..Default::default()
            })
            .unwrap();
            assert_eq!(res_changed.summary.files_scanned, 1, "--changed must resolve dirty.html against opts.cwd");
            assert_eq!(res_changed.summary.files_changed, 1);
            assert!(res_changed.files[0].path.ends_with("dirty.html"));
        }
        let _ = std::fs::remove_dir_all(&repo_dir);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn round8_dark_glow_partial_state_series_and_near_matching_fill_toggle_skipped() {
        let glow_only: HashSet<String> = ["dark-glow".to_string()].into_iter().collect();

        // #31 codecanary.org: `.uniq-pct` / `.uniq-pct.warn` share a state series with
        // `.uniq-pct.mid` (var glow) and `.uniq-pct.ok` (not in initial DOM) -> skip whole series!
        let state_series_html = r#"<!doctype html><html><head><style>
body { background: #0d1117; color: #f8fafc; }
.uniq-pct { font-size: 48px; color: #ff6b5c; text-shadow: 0 0 22px rgba(255,107,92,.28); }
.uniq-pct.warn { color: #ff6b5c; text-shadow: 0 0 22px rgba(255,107,92,.28); }
.uniq-pct.mid { color: #f59e0b; text-shadow: 0 0 22px var(--amber-glow); }
.uniq-pct.ok { color: #52c7b0; text-shadow: 0 0 22px rgba(82,199,176,.28); }
</style></head><body><div class="uniq-pct warn">94%</div></body></html>"#;
        let (out1, res1) = process_source(state_series_html, "codecanary.html", "html", Some(&glow_only));
        assert!(!res1.changed, "partial state series must be skipped whole: {:?}", res1.edits);
        assert_eq!(out1, state_series_html);

        // #34 zoptron.framer.ai: Framer toggle knob `rgb(0, 16, 79)` on track `rgb(0, 11, 42)`
        // has no border and near-identical fill -> inset blue shadow is sole visible edge -> skip!
        let framer_html = r#"<!doctype html><html><head><style>body { background: #000820; }</style></head><body>
<div data-framer-name="Toggle" style="background-color: var(--token-a, rgb(0, 11, 42)); opacity: 1;">
  <div class="framer-e1rg9f" data-framer-name="Indicator" style="background-color: var(--token-b, rgb(0, 16, 79)); box-shadow: inset 1px 2px 12px 0px var(--token-c, rgb(3, 74, 216)), inset -1px -2px 12px 0px var(--token-c, rgb(3, 74, 216)); opacity: 1;"></div>
</div>
</body></html>"#;
        let (out2, res2) = process_source(framer_html, "framer-toggle.html", "html", Some(&glow_only));
        assert!(!res2.changed, "Framer toggle knob whose fill nearly matches track must be skipped: {:?}", res2.edits);
        assert_eq!(out2, framer_html);
    }

    #[test]
    fn round8_gradient_text_explicit_contrast_fallback_dark_variants_and_strict_keyframes() {
        let grad_only: HashSet<String> = ["gradient-text".to_string()].into_iter().collect();

        // #42 cochat.ai/pricing/: on dark section with unverified inherited ink, write explicit
        // contrast-checked dominant stop (`color: #ffffff`) instead of deleting the rule!
        let cochat_dark = r##"<!doctype html><html><head><style>
body { background: #0b0d13; }
.pxl-heading__style-gradient { background: linear-gradient(90deg, #fff 17.81%, #535353 131.33%); background-clip: text; -webkit-background-clip: text; -webkit-text-fill-color: transparent; }
</style></head><body><h2 class="pxl-heading__style-gradient">Simple Pricing</h2></body></html>"##;
        let (out1, res1) = process_source(cochat_dark, "cochat-pricing.html", "html", Some(&grad_only));
        assert!(res1.changed, "expected cochat gradient-text rewritten: {:?}", res1.skipped);
        assert!(out1.contains("color: #ffffff"), "must emit explicit readable dominant stop color: {out1}");
        assert!(!out1.contains("background-clip: text"), "gradient clip must be removed: {out1}");

        // #57 myrecomy.com + #52 dark: variants:
        // - Dark card price "Free" (no light inherited color) gets explicit `text-[#E5B962]`!
        // - Cream hero h1 ("Now get paid") inside `<h1 class="text-[#4A3520]">` unwraps cleanly!
        // - `dark:from-accent dark:to-purple-400` stripped cleanly!
        let myrecomy_html = r##"<!doctype html><html><body class="bg-[#FAF6F0]">
<h1 class="text-4xl font-bold text-[#4A3520]">Recommend for free. <span class="bg-gradient-to-r from-[#E5B962] to-[#C69C36] bg-clip-text text-transparent dark:from-accent dark:to-purple-400">Now get paid</span></h1>
<div class="bg-[#16120F] border-[#36302A]">
  <h3 class="text-[#F2EBE0]">Starter</h3>
  <div class="flex items-end"><span class="text-3xl font-bold bg-gradient-to-r from-[#E5B962] to-[#C69C36] bg-clip-text text-transparent">Free</span></div>
</div>
</body></html>"##;
        let (out2, res2) = process_source(myrecomy_html, "myrecomy.html", "html", Some(&grad_only));
        assert!(res2.changed, "expected myrecomy gradient-text rewrites: {:?}", res2.skipped);
        assert!(out2.contains("Recommend for free. Now get paid</h1>"), "readable parent heading span unwraps cleanly: {out2}");
        assert!(!out2.contains("dark:from-accent"), "dark:from-accent must be stripped: {out2}");
        assert!(!out2.contains("dark:to-purple-400"), "dark:to-purple-400 must be stripped: {out2}");
        assert!(out2.contains("text-3xl font-bold text-[#E5B962]\">Free</span>"), "dark card Free must get explicit contrast-checked text-[#E5B962]: {out2}");

        // #56 adant.ai: unrelated `@keyframes studio-report-start-sweep` must NEVER be deleted
        // when only `.lp-sweep-text` (referencing `lp-text-sweep`) is removed!
        let adant_html = r##"<!doctype html><html><head><style>
body { background: #ffffff; color: #111111; }
.lp-sweep-text { background-image: linear-gradient(90deg, #111, #38bdf8); background-clip: text; color: transparent; animation: 1s ease lp-text-sweep; }
@keyframes lp-text-sweep { 0% { background-position: 100% 0; } 100% { background-position: 0 0; } }
@keyframes studio-report-start-sweep { 0% { background-position: 130% 0; } 100% { background-position: -30% 0; } }
</style></head><body><h1 class="lp-sweep-text">Launch</h1></body></html>"##;
        let (out3, res3) = process_source(adant_html, "adant.html", "html", Some(&grad_only));
        assert!(res3.changed);
        assert!(!out3.contains("@keyframes lp-text-sweep"), "referenced lp-text-sweep keyframes must be deleted: {out3}");
        assert!(out3.contains("@keyframes studio-report-start-sweep"), "unreferenced-by-removed-rule studio-report-start-sweep must be preserved: {out3}");
    }

    #[test]
    fn round9_r8_verdict_fixes_best_contrast_unproven_bg_tw_vars_and_hover_glow() {
        let grad_only: HashSet<String> = ["gradient-text".to_string()].into_iter().collect();
        let glow_only: HashSet<String> = ["dark-glow".to_string()].into_iter().collect();

        // R8 #37 (v0-tripura-sundari-mandir): gradient ancestor surface cannot be proven as
        // a single solid background -> skip rather than write palest stop `#fff3b0`.
        let mandir_html = r##"<!doctype html><html><head><style>
.text-gold-gradient { background-image: linear-gradient(rgb(255, 243, 176), rgb(255, 215, 0) 45%, rgb(224, 154, 0)); background-clip: text; color: transparent; }
</style></head><body><section class="bg-gradient-to-br from-[#2B0A0A] via-[#5A0000] to-[#8F0000]"><h1 class="text-gold-gradient">FAQ</h1></section></body></html>"##;
        let (out1, res1) = process_source(mandir_html, "mandir.html", "html", Some(&grad_only));
        assert!(!res1.changed, "unproven gradient ancestor background must be skipped: {out1}");

        // R8 #39 (heynoah.io): prefer the highest-contrast stop (`#111111`), not first stop (`#828282`).
        let noah_html = r#"<!doctype html><html><head><style>body { background: #ffffff; color: #111111; }</style></head><body><h2 style="background-image:linear-gradient(-73.5deg, rgb(130, 130, 130) 3.86%, rgb(17, 17, 17) 49.7%);-webkit-background-clip:text;-webkit-text-fill-color:transparent">Seamlessly integrated</h2></body></html>"#;
        let (out2, res2) = process_source(noah_html, "noah.html", "html", Some(&grad_only));
        assert!(res2.changed, "expected heynoah gradient removal");
        assert!(out2.contains("color: #111111"), "must pick highest-contrast stop #111111 over #828282: {out2}");
        assert!(!out2.contains("#828282"), "must not pick weaker #828282 stop: {out2}");

        // R8 #27 (vantage.neuron.com): strip orphaned `--tw-gradient-*` decls in same rule AND exact-selector sibling rules.
        let neuron_html = r##"<!doctype html><html><head><style>
body { background: #0a0c12; color: #f8fafc; }
.text-gradient { --tw-gradient-position: to right; }
.text-gradient { --tw-gradient-position: to right in oklab; }
.text-gradient { background-image: linear-gradient(var(--tw-gradient-stops)); --tw-gradient-from: #7dd3dc; --tw-gradient-to: #a855f7; --tw-gradient-stops: var(--tw-gradient-position), var(--tw-gradient-from), var(--tw-gradient-to); color: rgba(0, 0, 0, 0); background-clip: text; }
.other { background-image: linear-gradient(var(--tw-gradient-stops)); }
</style></head><body><h1 class="text-gradient">Vantage</h1></body></html>"##;
        let (out3, res3) = process_source(neuron_html, "neuron.html", "html", Some(&grad_only));
        assert!(res3.changed, "expected neuron gradient removal: {:?}", res3.skipped);
        assert!(!out3.contains("--tw-gradient-from"), "orphaned --tw-gradient-from must be removed: {out3}");
        assert!(!out3.contains("--tw-gradient-to"), "orphaned --tw-gradient-to must be removed: {out3}");
        assert!(!out3.contains("--tw-gradient-position"), "orphaned sibling --tw-gradient-position rules must be removed: {out3}");

        // R8 #16: all-or-none state series applies to state pseudo-classes too:
        // (a) `:hover` keeps its glow (`var(--hp-glow)`) -> base glow skipped too;
        // (b) both base and `:hover` glows removable -> both removed together;
        // (c) neutral elevation on `:hover` -> base glow still removed cleanly.
        let hover_glow_html = r#"<!doctype html><html><head><style>
:root { --hp-glow: rgba(57,211,83,0.65); }
body { background: #0d1117; color: #f8fafc; }
.hp-btn-kept { background-color: #39d353; color: #0d1117; box-shadow: 0 0 18px rgba(57,211,83,0.45); border: none; }
.hp-btn-kept:hover { background-color: #4be063; box-shadow: 0 0 28px var(--hp-glow); }
.hp-btn-both { background-color: #39d353; color: #0d1117; box-shadow: 0 0 18px rgba(57,211,83,0.45); border: none; }
.hp-btn-both:hover { background-color: #4be063; box-shadow: 0 0 28px rgba(57,211,83,0.65); }
.neutral-hover-card { background: #161b22; border: 1px solid #30363d; box-shadow: 0 0 24px rgba(57,211,83,0.55); }
.neutral-hover-card:hover { box-shadow: 0 4px 12px rgba(0,0,0,0.25); }
</style></head><body><a class="hp-btn-kept">Kept</a><a class="hp-btn-both">Both</a><div class="neutral-hover-card">Card</div></body></html>"#;
        let (out4, res4) = process_source(hover_glow_html, "hover-glow.html", "html", Some(&glow_only));
        assert!(res4.changed, "hp-btn-both and neutral-hover-card glows should be removed");
        assert!(out4.contains(".hp-btn-kept { background-color: #39d353; color: #0d1117; box-shadow: 0 0 18px rgba(57,211,83,0.45); border: none; }"), "base glow whose :hover keeps its glow must stay untouched: {out4}");
        assert!(!out4.contains("box-shadow: 0 0 28px rgba(57,211,83,0.65)"), "removable :hover glow must be removed alongside base: {out4}");
        assert!(!out4.contains("box-shadow: 0 0 24px rgba(57,211,83,0.55)"), "base glow with neutral :hover elevation must still be removed: {out4}");
        assert!(
            res4.edits.iter().any(|e| e.detail.contains("[paired .hp-btn-both:hover glow also removed]")),
            "paired :hover removal should be noted in detail: {:?}",
            res4.edits
        );
        assert!(
            res4.edits.iter().any(|e| e.detail.contains("[paired .neutral-hover-card:hover kept non-glow shadow]")),
            "paired neutral :hover should be noted in detail: {:?}",
            res4.edits
        );

        // R9 follow-up fixes:
        // (a) Extreme-lightness gradient-text stop prints the checked background hex.
        let extreme_html = r##"<!doctype html><html><head><style>
.text-gold-gradient { background-image: linear-gradient(rgb(255, 243, 176), rgb(255, 215, 0) 45%, rgb(224, 154, 0)); background-clip: text; color: transparent; }
</style></head><body><section class="bg-[#2B0A0A]"><h1 class="text-gold-gradient">Title</h1></section></body></html>"##;
        let (out5, res5) = process_source(extreme_html, "extreme.html", "html", Some(&grad_only));
        assert!(res5.changed && out5.contains("color: #fff3b0"));
        assert!(
            res5.edits.iter().any(|e| e.detail.contains("checked against #2b0a0a")),
            "extreme lightness stop (>85%) must print checked background hex: {:?}",
            res5.edits
        );

        // (b) Diff 20 (.neon-border): inset chromatic glow stripped alongside outer glow,
        // while crisp thin inset highlight (0px 2px 1px inset) stays preserved.
        let neon_inset_html = r#"<!doctype html><html><head><style>
body { background: #090d16; color: #f8fafc; }
.neon-border { border: 1px solid oklch(0.7 0.21 302 / 0.45); box-shadow: oklch(0.7 0.21 302 / 0.12) 0px 0px 24px inset, oklch(0.7 0.21 302 / 0.18) 0px 0px 22px; }
</style></head><body><div class="neon-border">Panel</div></body></html>"#;
        let (out6, res6) = process_source(neon_inset_html, "neon-inset.html", "html", Some(&glow_only));
        assert!(res6.changed, "neon-border glow should be removed");
        assert!(!out6.contains("box-shadow:"), "both outer and inset chromatic glows must be stripped: {out6}");
        assert!(
            res6.edits.iter().any(|e| e.detail.contains("[no paired base/:hover shadow rule]")),
            "unpaired dark-glow edit should state no paired base/:hover rule: {:?}",
            res6.edits
        );

        // (c) Diff 3 (.cta-primary): small tinted drop shadow (`0px 4px 12px`, blur/offset = 3.0 < 4.0) is preserved.
        let cta_elev_html = r#"<!doctype html><html><head><style>
body { background: #090d16; color: #f8fafc; }
.cta-primary { background: linear-gradient(135deg, #667eea, #764ba2); border: none; border-radius: 8px; padding: 14px 32px; color: #fff; box-shadow: rgba(102, 126, 234, 0.3) 0px 4px 12px; }
</style></head><body><button class="cta-primary">Launch</button></body></html>"#;
        let (out7, res7) = process_source(cta_elev_html, "cta-elev.html", "html", Some(&glow_only));
        assert!(!res7.changed, "small tinted drop shadow (blur/offset < 4x) must not be removed as glow: {out7}");
    }

    #[test]
    fn greptile_pr1810_regressions_all_fixed() {
        let grad_only: HashSet<String> = ["gradient-text".to_string()].into_iter().collect();
        let glow_only: HashSet<String> = ["dark-glow".to_string()].into_iter().collect();

        // 1. JSX gradient-text skips when readable fallback ink cannot be proved statically.
        let jsx = r#"export function Hero() {
  return (
    <div className="bg-black">
      <h1 className="bg-gradient-to-r from-white to-gray-200 bg-clip-text text-transparent">Hello</h1>
    </div>
  );
}"#;
        let (jsx_out, jsx_res) = process_source(jsx, "Hero.tsx", "tsx", Some(&grad_only));
        assert!(!jsx_res.changed, "JSX gradient-text must skip without proven fallback ink: {jsx_out}");
        assert!(
            jsx_res.skipped.iter().any(|s| s.rule == "gradient-text"),
            "expected skipped record for JSX gradient-text: {:?}",
            jsx_res.skipped
        );

        // 2. Translucent ancestor fill (alpha 0.8 on white body) returns unresolved instead
        // of reading through to white and choosing dark text over dark gray.
        let translucent_html = r#"<!doctype html><html><head><style>
body { background: #ffffff; color: #111111; }
.overlay { background-color: rgba(0, 0, 0, 0.8); }
.title { background-image: linear-gradient(90deg, #000000, #ffffff); -webkit-background-clip: text; background-clip: text; color: transparent; }
</style></head><body><section class="overlay"><h1 class="title">Readable</h1></section></body></html>"#;
        let (t_out, t_res) = process_source(translucent_html, "translucent.html", "html", Some(&grad_only));
        assert!(!t_res.changed, "translucent ancestor fill must be treated as unresolved: {t_out}");

        // 3. Existing low-contrast `color: #000` paired with `-webkit-text-fill-color: transparent`
        // on a black page must be replaced with a readable stop, NOT exposed as black-on-black.
        let bad_existing_color = r#"<!doctype html><html><head><style>
body { background: #000000; }
.title { color: #000000; background-image: linear-gradient(90deg, #ffffff, #cbd5e1); -webkit-background-clip: text; background-clip: text; -webkit-text-fill-color: transparent; }
</style></head><body><h1 class="title">Visible</h1></body></html>"#;
        let (c_out, c_res) = process_source(bad_existing_color, "bad-color.html", "html", Some(&grad_only));
        assert!(c_res.changed, "expected gradient-text rewrite with readable fallback");
        assert!(c_out.contains("color: #ffffff;"), "unreadable existing color must be replaced with readable stop: {c_out}");
        assert!(!c_out.contains("color: #000000;"), "black-on-black color must not remain: {c_out}");

        // 4. Surviving child reference to `var(--tw-gradient-from)` prevents deleting `--tw-gradient-from`
        // on both the gradient rule and sibling selector rules.
        let live_tw_var = r#"<!doctype html><html><head><style>
body { background: #0f172a; color: #f8fafc; }
.title { --tw-gradient-from: #6366f1; --tw-gradient-to: #ec4899; background-image: linear-gradient(90deg, #f8fafc, #94a3b8); -webkit-background-clip: text; background-clip: text; color: transparent; }
.title { --tw-gradient-position: to right; }
.title .badge { background-color: var(--tw-gradient-from); }
</style></head><body><h1 class="title">Hello <span class="badge">New</span></h1></body></html>"#;
        let (v_out, v_res) = process_source(live_tw_var, "live-var.html", "html", Some(&grad_only));
        assert!(v_res.changed, "expected gradient-text rewrite");
        assert!(v_out.contains("--tw-gradient-from: #6366f1;"), "referenced --tw-gradient-from must be preserved: {v_out}");
        assert!(!v_out.contains("--tw-gradient-to:"), "unreferenced --tw-gradient-to should still be removed: {v_out}");
        assert!(!v_out.contains("--tw-gradient-position:"), "unreferenced sibling --tw-gradient-position should still be removed: {v_out}");

        // 5. Mixed-layer dark-glow base shadow (`push_value_replace`) paired with an unresolved
        // `:hover` glow (`var(--btn-hover-glow)`) must be reverted by the all-or-none state guard.
        let mixed_state_html = r#"<!doctype html><html><head><style>
body { background: #090d16; color: #f8fafc; }
.btn { background: #1e293b; border: 1px solid #334155; box-shadow: 0 2px 6px rgba(0, 0, 0, 0.4), 0 0 24px rgba(99, 102, 241, 0.6); }
.btn:hover { box-shadow: var(--btn-hover-glow); }
</style></head><body><button class="btn">Go</button></body></html>"#;
        let (m_out, m_res) = process_source(mixed_state_html, "mixed-state.html", "html", Some(&glow_only));
        assert!(!m_res.changed, "mixed-layer base shadow must revert when :hover keeps unresolved glow: {m_out}");
    }

    #[test]
    fn dark_glow_inset_glass_keyframes_and_trailing_comment_fixes() {
        let glow_only: HashSet<String> = ["dark-glow".to_string()].into_iter().collect();

        // 1. Glassmorphism inset shadow (`0xDebabrata/commonplace` `.card` / `.suggestion`):
        // standalone inset shadow next to `backdrop-filter: blur(...)` + translucent gradient fill
        // must NOT be stripped as a neon glow.
        let glass_inset_html = r#"<!doctype html><html><head><style>
body { background: #0b1220; color: #f8fafc; }
.card {
  /* Glass effect */
  background: linear-gradient(180deg, rgba(79, 98, 121, 0.4698) 0%, rgba(79, 98, 121, 0.58) 100%);
  box-sizing: border-box;
  box-shadow: inset 0px 0px 50px rgba(10, 129, 171, 0.25);
  backdrop-filter: blur(50px);
  border-radius: 10px;
}
.plain-inset {
  background: #102030;
  border: 1px solid #334155;
  box-shadow: inset 0 0 36px rgba(10, 129, 171, 0.35);
}
.glass-outer-plus-inset {
  background: rgba(79, 98, 121, 0.45);
  backdrop-filter: blur(24px);
  border: 1px solid rgba(255, 255, 255, 0.12);
  box-shadow: 0 0 28px rgba(0, 255, 255, 0.5), inset 0 0 40px rgba(10, 129, 171, 0.25);
}
.neon-border {
  border: 1px solid oklch(0.7 0.21 302 / 0.45);
  box-shadow: oklch(0.7 0.21 302 / 0.12) 0px 0px 24px inset, oklch(0.7 0.21 302 / 0.18) 0px 0px 22px;
}
</style></head><body>
  <div class="card">Glass</div>
  <div class="plain-inset">Recessed</div>
  <div class="glass-outer-plus-inset">Glass + outer glow</div>
  <article class="neon-border bg-card/70 backdrop-blur">Neon border</article>
</body></html>"#;
        let (g_out, g_res) = process_source(glass_inset_html, "glass-inset.html", "html", Some(&glow_only));
        assert!(g_res.changed, "expected outer glows on .glass-outer-plus-inset and .neon-border to be removed");
        assert!(
            g_out.contains("box-shadow: inset 0px 0px 50px rgba(10, 129, 171, 0.25);"),
            "glassmorphism inset shadow must be preserved: {g_out}"
        );
        assert!(
            g_out.contains("box-shadow: inset 0 0 36px rgba(10, 129, 171, 0.35);"),
            "standalone inset shadow with no outer glow must be preserved: {g_out}"
        );
        assert!(
            g_out.contains("box-shadow: inset 0 0 40px rgba(10, 129, 171, 0.25);"),
            "glass surface must keep its inset shadow even when outer glow is stripped: {g_out}"
        );
        assert!(
            !g_out.contains("0 0 28px rgba(0, 255, 255, 0.5)"),
            "outer glow on glass card should still be stripped: {g_out}"
        );
        assert!(
            !g_out.contains("0px 0px 24px inset") && !g_out.contains("0px 0px 22px"),
            ".neon-border must still strip both outer and inset halos while preserving border: {g_out}"
        );

        // 2. Paired `:hover` animation resolving to `@keyframes` glow (`bengoEOZZ/portfolio`):
        // `.btn:hover .btnText` runs `superTextGlitch` which paints cyan `text-shadow` glows,
        // so removing the base `.btnText` glow must be skipped/reverted.
        // Meanwhile a `:hover` animation that only transforms (no shadow/glow) must NOT block removal.
        let kf_hover_html = r#"<!doctype html><html><head><style>
body { background: #050816; color: #ffffff; }
.btnText {
  color: #ffffff;
  text-shadow:
    0 0 1.25rem rgba(0, 255, 255, 1); /* 20px -> rem */
}
.btn:hover .btnText {
  animation: superTextGlitch 1.5s linear infinite;
}
@keyframes superTextGlitch {
  0% { text-shadow: 0 0 1.25rem rgba(0, 255, 255, 1); }
  80% { text-shadow: 0.25rem 0.125rem 0 rgba(255, 0, 0, 1), 0 0 5rem rgba(255, 255, 0, 1); }
}
.iconBadge {
  border: 1px solid #38bdf8;
  box-shadow: 0 0 24px rgba(0, 255, 255, 0.7);
}
.btn:hover .iconBadge {
  animation: superIconGlitch 1.5s linear infinite;
}
@keyframes superIconGlitch {
  0% { filter: drop-shadow(0 0 2rem rgba(0, 255, 255, 1)); }
}
.plainTitle {
  color: #ffffff;
  text-shadow: 0 0 1.25rem rgba(0, 255, 255, 1); /* 20px -> rem */
}
.btn:hover .plainTitle {
  animation: nudge 0.3s ease;
}
@keyframes nudge {
  50% { transform: translateY(-2px); }
}
</style></head><body>
  <button class="btn">
    <span class="btnText">Home</span>
    <span class="iconBadge">Go</span>
    <span class="plainTitle">Docs</span>
  </button>
</body></html>"#;
        let (k_out, k_res) = process_source(kf_hover_html, "kf-hover.html", "html", Some(&glow_only));
        assert!(k_res.changed, "non-glow @keyframes hover should still allow .plainTitle cleanup");
        assert!(
            k_out.contains("0 0 1.25rem rgba(0, 255, 255, 1); /* 20px -> rem */\n}"),
            ".btnText base glow paired with @keyframes superTextGlitch must be kept intact: {k_out}"
        );
        assert!(
            k_out.contains("box-shadow: 0 0 24px rgba(0, 255, 255, 0.7);"),
            ".iconBadge base glow paired with @keyframes drop-shadow glow must be kept intact: {k_out}"
        );
        assert!(
            k_res.skipped.iter().any(|s| s.snippet.contains(".btnText") && s.reason.contains("@keyframes")),
            "expected @keyframes skip reason for .btnText: {:?}",
            k_res.skipped
        );
        assert!(
            !k_out.contains(".plainTitle {\n  color: #ffffff;\n  text-shadow:"),
            ".plainTitle glow with transform-only hover animation should be removed: {k_out}"
        );

        // 3. Trailing same-line comments on removed declarations + multi-line layer comments
        // + ancestor-state pair annotation (`bengoEOZZ/portfolio` `Briefcase.module.css`).
        let comments_html = r#"<!doctype html><html><head><style>
body { background: #0d1117; color: #f8fafc; }
.briefcaseLabel {
  color: #d4af37;
  text-shadow:
    0 0 0.75rem rgba(212, 175, 55, 0.6),       /* 12px -> rem */
    0 0 0.375rem rgba(244, 228, 188, 0.6),     /* 6px -> rem */
    0 0.0625rem 0.25rem #000;                  /* 1px 4px -> rem */
}
.briefcase:hover .briefcaseLabel {
  color: #f4e4bc;
  text-shadow:
    0 0 0.75rem rgba(244, 228, 188, 0.9),      /* 12px -> rem */
    0 0 0.375rem rgba(255, 215, 0, 0.6);       /* 6px -> rem */
}
.inlineRule { text-shadow: 0 0 20px rgba(0, 255, 255, 0.9); /* keep next */ color: #ffffff; }
.inlineEnd { color: #ffffff; text-shadow: 0 0 20px rgba(0, 255, 255, 0.9); /* drop end */ }
</style></head><body>
  <div class="briefcase"><span class="briefcaseLabel">Work</span></div>
  <span class="inlineRule">A</span>
  <span class="inlineEnd">B</span>
</body></html>"#;
        let (cm_out, cm_res) = process_source(comments_html, "comments.html", "html", Some(&glow_only));
        assert!(cm_res.changed, "expected dark-glow cleanup on comments fixture");
        assert!(
            !cm_out.contains("/* 6px -> rem */") && !cm_out.contains("/* 12px -> rem */"),
            "removed declarations and stripped layers must not leave orphaned inline comments: {cm_out}"
        );
        assert!(
            cm_out.contains("0 0.0625rem 0.25rem #000;"),
            "neutral text-shadow drop shadow must be preserved: {cm_out}"
        );
        assert!(
            cm_out.contains("/* keep next */ color: #ffffff;"),
            "comment before a surviving same-line declaration must be preserved: {cm_out}"
        );
        assert!(
            !cm_out.contains("/* drop end */"),
            "trailing comment before `}}` on single-line rule should be dropped with its declaration: {cm_out}"
        );
        assert!(
            cm_res
                .edits
                .iter()
                .any(|e| e.detail.contains("[paired .briefcase:hover .briefcaseLabel glow also removed]")),
            "ancestor-state pair must annotate paired hover removal: {:?}",
            cm_res.edits
        );

        // 4. Greptile P1 edge cases:
        // (a) `animation-name: linear` and `-custom-glow` custom-ident animation names.
        // (b) Shared comma-separated base rule `.a, .b` where `.a:hover` animates a glow and
        //     `.b:hover` has a static glow must revert BOTH `.a, .b` AND `.b:hover` (fixed point).
        // (c) Multi-layer background with translucent fill in a LATER gradient layer preserves glass inset.
        let edge_html = r#"<!doctype html><html><head><style>
body { background: #050816; color: #ffffff; }
.animKeyword { color: #ffffff; text-shadow: 0 0 20px rgba(0, 255, 255, 1); }
.animKeyword:hover { animation-name: linear /* glow */, nudge; animation-duration: 1s; }
@keyframes linear { 50% { text-shadow: 0 0 30px rgba(0, 255, 255, 1); } }

.animDash { color: #ffffff; text-shadow: 0 0 20px rgba(0, 255, 255, 1); }
.animDash:hover { animation: -cyan-pulse 1s ease infinite; }
@keyframes -cyan-pulse { 50% { text-shadow: 0 0 30px rgba(0, 255, 255, 1); } }

.sharedA, .sharedB { border: 1px solid #38bdf8; box-shadow: 0 0 20px rgba(0, 255, 255, 0.8); }
.sharedA:hover { animation: -box-pulse 1s ease infinite; }
@keyframes -box-pulse { 50% { box-shadow: 0 0 30px rgba(0, 255, 255, 1); } }
.sharedB:hover { box-shadow: 0 0 28px rgba(0, 255, 255, 0.9); }

.layeredGlass {
  background: linear-gradient(transparent, transparent), linear-gradient(rgba(79, 98, 121, 0.45), rgba(79, 98, 121, 0.45));
  border: 1px solid rgba(255, 255, 255, 0.12);
  box-shadow: 0 0 28px rgba(0, 255, 255, 0.5), inset 0 0 40px rgba(10, 129, 171, 0.25);
}
.plainGlow { border: 1px solid #38bdf8; box-shadow: 0 0 28px rgba(0, 255, 255, 0.5); }
</style></head><body>
  <span class="animKeyword">K</span>
  <span class="animDash">D</span>
  <div class="sharedA">A</div>
  <div class="sharedB">B</div>
  <div class="layeredGlass">Glass</div>
  <div class="plainGlow">Plain</div>
</body></html>"#;
        let (e_out, e_res) = process_source(edge_html, "edge-cases.html", "html", Some(&glow_only));
        assert!(e_res.changed, "expected outer glow stripped on .layeredGlass");
        assert!(
            e_out.contains(".animKeyword { color: #ffffff; text-shadow: 0 0 20px rgba(0, 255, 255, 1); }"),
            "`animation-name: linear` must resolve `@keyframes linear`: {e_out}"
        );
        assert!(
            e_out.contains(".animDash { color: #ffffff; text-shadow: 0 0 20px rgba(0, 255, 255, 1); }"),
            "dash-prefixed `@keyframes -cyan-pulse` must be resolved: {e_out}"
        );
        assert!(
            e_out.contains(".sharedA, .sharedB { border: 1px solid #38bdf8; box-shadow: 0 0 20px rgba(0, 255, 255, 0.8); }")
                && e_out.contains(".sharedB:hover { box-shadow: 0 0 28px rgba(0, 255, 255, 0.9); }"),
            "reverting shared `.sharedA, .sharedB` must also revert `.sharedB:hover` via fixed-point loop: {e_out}"
        );
        assert!(
            e_out.contains("box-shadow: inset 0 0 40px rgba(10, 129, 171, 0.25);")
                && !e_out.contains("0 0 28px rgba(0, 255, 255, 0.5)"),
            "multi-layer translucent background must preserve glass inset while stripping outer glow: {e_out}"
        );
    }

    #[test]
    fn round2_shared_state_pairing_repaint_variant_and_cleanup_fixes() {
        let glow_only: HashSet<String> = ["dark-glow".to_string()].into_iter().collect();
        let grad_only: HashSet<String> = ["gradient-text".to_string()].into_iter().collect();
        let grid_only: HashSet<String> = ["codex-grid-background".to_string()].into_iter().collect();

        // 1. R2 #8/#25 (next-level-food): hover/active repeating base gradient with ONLY
        // `text-shadow` added must be skipped because removing glow makes hover equal base.
        // Meanwhile `.nav-link:hover` that adds a gradient absent from `.nav-link` still fixes.
        let hover_css = r#"body { background: #141418; color: #f8fafc; }
.creator a {
  background: linear-gradient(90deg, #f9572a, #ff8a05);
  background-clip: text;
  -webkit-background-clip: text;
  -webkit-text-fill-color: transparent;
}
.creator a:hover,
.creator a:active {
  background: linear-gradient(90deg, #f9572a, #ff8a05);
  background-clip: text;
  -webkit-background-clip: text;
  -webkit-text-fill-color: transparent;
  text-shadow: 0 0 18px rgba(248, 190, 42, 0.8);
}
.nav-link { color: #ddd6cb; }
.nav-link:hover,
.nav-link:active {
  background: linear-gradient(90deg, #ff8a05, #f9b331);
  background-clip: text;
  -webkit-background-clip: text;
  -webkit-text-fill-color: transparent;
  text-shadow: 0 0 18px rgba(248, 190, 42, 0.8);
}
"#;
        let hover_html = format!(
            "<!doctype html><html><head><style>{hover_css}</style></head><body><div class=\"creator\"><a href=\"/\">Chef</a></div><a class=\"nav-link\" href=\"/meals\">Meals</a></body></html>"
        );
        let hover_doc = StaticDocument::parse(&hover_html);
        let (h_edits, h_skipped) = rewrite_css::rewrite_css_file_with_docs(
            hover_css,
            &[&hover_doc],
            Some(&glow_only),
        );
        let (h_out, _) = apply_span_edits(hover_css, h_edits.clone());
        assert!(!h_edits.is_empty(), "expected .nav-link:hover glow stripped; skipped={h_skipped:?}");
        assert!(
            h_out.contains(".creator a:hover,\n.creator a:active {\n  background: linear-gradient(90deg, #f9572a, #ff8a05);\n  background-clip: text;\n  -webkit-background-clip: text;\n  -webkit-text-fill-color: transparent;\n  text-shadow: 0 0 18px rgba(248, 190, 42, 0.8);\n}"),
            ".creator a:hover glow must be skipped when removing it makes hover identical to base: {h_out}"
        );
        assert!(
            h_skipped.iter().any(|s| s.reason.contains("identical to base")),
            "expected identical-to-base skip record: {h_skipped:?}"
        );
        assert!(
            !h_out.contains(".nav-link:hover,\n.nav-link:active {\n  background: linear-gradient(90deg, #ff8a05, #f9b331);\n  background-clip: text;\n  -webkit-background-clip: text;\n  -webkit-text-fill-color: transparent;\n  text-shadow:"),
            ".nav-link:hover with distinct gradient change should still strip glow: {h_out}"
        );

        // 2. R2 #21 (react-deckbuilder): range slider thumb full state set (base + :hover +
        // :active + :focus-visible + Firefox ::-moz-range-thumb twin) must NOT strip only
        // webkit :hover/:active while base and -moz- keep their glow. Also verify multi-line
        // box-shadow stripping preserves original multi-line indentation (zero reflow).
        let slider_html = r#"<!doctype html><html><head><style>
body { background: #0f172a; color: #f8fafc; }
.volume-control input[type='range']::-webkit-slider-thumb {
  box-shadow:
    0 0 0 2px #7f1d1d,
    0 4px 8px rgba(0, 0, 0, 0.5),
    0 0 16px rgba(183, 28, 28, 0.6),
    inset 0 1px 2px rgba(255, 255, 255, 0.3);
}
.volume-control input[type='range']::-webkit-slider-thumb:hover {
  transform: scale(1.15);
  box-shadow:
    0 0 0 2px #7f1d1d,
    0 6px 12px rgba(0, 0, 0, 0.6),
    0 0 20px rgba(183, 28, 28, 0.9),
    inset 0 1px 2px rgba(255, 255, 255, 0.4);
}
.volume-control input[type='range']::-moz-range-thumb {
  box-shadow:
    0 0 0 2px #7f1d1d,
    0 4px 8px rgba(0, 0, 0, 0.5),
    0 0 16px rgba(183, 28, 28, 0.6),
    inset 0 1px 2px rgba(255, 255, 255, 0.3);
}
.cardMulti {
  border: 1px solid #334155;
  box-shadow:
    0 0 0 1px rgba(255, 255, 255, 0.1),
    0 6px 12px rgba(0, 0, 0, 0.6),
    0 0 24px rgba(0, 255, 255, 0.8),
    inset 0 1px 2px rgba(255, 255, 255, 0.2);
}
</style></head><body>
  <div class="volume-control"><input type="range" /></div>
  <div class="cardMulti">Card</div>
</body></html>"#;
        let (s_out, s_res) = process_source(slider_html, "slider.html", "html", Some(&glow_only));
        assert!(s_res.changed, "expected .cardMulti glow stripped");
        assert!(
            s_out.contains("0 0 20px rgba(183, 28, 28, 0.9)"),
            "webkit slider-thumb :hover must be reverted when base and -moz- twin keep glow: {s_out}"
        );
        assert!(
            s_out.contains("box-shadow:\n    0 0 0 1px rgba(255, 255, 255, 0.1),\n    0 6px 12px rgba(0, 0, 0, 0.6),\n    inset 0 1px 2px rgba(255, 255, 255, 0.2);"),
            "multi-line box-shadow strip must preserve multi-line formatting without reflow: {s_out}"
        );

        // 3. R2 #1 (CorvusX): state-flag / `!important` / modifier override rules must be skipped.
        let state_flag_html = r#"<!doctype html><html><head><style>
body { background: #0b0d14; color: #f8fafc; }
.panelInput { background: rgba(255, 255, 255, 0.15); border: 1px solid rgba(255, 255, 255, 0.18); }
.panelInputGhost { border-color: rgba(168, 85, 247, 0.5) !important; box-shadow: 0 0 12px rgba(168, 85, 247, 0.25) !important; }
.tab[data-state="active"] { border: 1px solid #38bdf8; box-shadow: 0 0 20px rgba(56, 189, 248, 0.5); }
.card--glow { border: 1px solid #38bdf8; box-shadow: 0 0 24px rgba(56, 189, 248, 0.6); }
</style></head><body>
  <input class="panelInput panelInputGhost" />
  <button class="tab" data-state="active">Tab</button>
  <div class="card card--glow">Featured</div>
</body></html>"#;
        let (sf_out, sf_res) = process_source(state_flag_html, "state-flags.html", "html", Some(&glow_only));
        assert!(!sf_res.changed, "state-flag, !important, and --glow variant selectors must all be skipped: {sf_out}");

        // 4. R2 #4 (react-next-portfolio): visible `content: "◆"` glyph on `::before, ::after`
        // must NEVER be deleted — it must repaint to solid color and keep `@media` overrides intact.
        let glyph_html = r#"<!doctype html><html><head><style>
body { background: #0f172a; color: #f8fafc; }
.sectionTitle { position: relative; }
.sectionTitle::before,
.sectionTitle::after {
  content: "◆";
  position: absolute;
  top: -40px;
  font-size: 1.5rem;
  background: linear-gradient(135deg, #a855f7, #ec4899);
  -webkit-background-clip: text;
  -webkit-text-fill-color: transparent;
  background-clip: text;
}
@media (max-width: 768px) {
  .sectionTitle::before,
  .sectionTitle::after { font-size: 1.2rem; }
}
</style></head><body><h2 class="sectionTitle">Projects</h2></body></html>"#;
        let (gl_out, gl_res) = process_source(glyph_html, "glyph.html", "html", Some(&grad_only));
        assert!(gl_res.changed, "expected visible glyph pseudo-element to repaint: {:?}", gl_res.skipped);
        assert!(gl_out.contains("content: \"◆\";"), "visible glyph content must NEVER be deleted: {gl_out}");
        assert!(gl_out.contains("color: #"), "visible glyph must be repainted with solid fallback color: {gl_out}");
        assert!(gl_out.contains("@media (max-width: 768px)"), "@media override for surviving glyph must remain: {gl_out}");

        // 5. R2 #9 (yellowmessenger/documentation): inline accent span `.gradient` inside a
        // heading with readable ink must repaint with a solid contrast-checked accent color
        // (NEVER delete `.gradient` to plain text) AND remove orphaned `@keyframes gradientShift`.
        let accent_span_html = r#"<!doctype html><html><head><style>
body { background: #ffffff; color: #111827; }
.title { font-size: 3.5rem; color: #111827; }
.gradient {
  background: linear-gradient(135deg, #3b82f6 0%, #8b5cf6 50%, #06b6d4 100%);
  -webkit-background-clip: text;
  background-clip: text;
  -webkit-text-fill-color: transparent;
  background-size: 200% 200%;
  animation: gradientShift 3s ease-in-out infinite;
}
@keyframes gradientShift {
  0%, 100% { background-position: 0% 50%; }
  50% { background-position: 100% 50%; }
}
</style></head><body><h1 class="title">Build <span class="gradient">AI Agents</span></h1></body></html>"#;
        let (ac_out, ac_res) = process_source(accent_span_html, "accent-span.html", "html", Some(&grad_only));
        assert!(ac_res.changed, "expected .gradient accent span to repaint");
        assert!(ac_out.contains(".gradient {\n  color: #"), ".gradient must repaint with solid accent color instead of being deleted: {ac_out}");
        assert!(!ac_out.contains("@keyframes gradientShift"), "orphaned @keyframes gradientShift must be cleaned up: {ac_out}");

        // 6. R2 #24 (snake-eater-ui): named grid variant `.snake-card-component__grid` paired
        // with `.snake-card-component--grid` must be skipped (the grid defines the variant).
        // Meanwhile an unrelated decorative `.heroGrid` with an attached comment cleans up cleanly
        // without leaving orphaned comments or double blank lines.
        let grid_variant_html = r#"<!doctype html><html><head><style>
body { background: #0b0b0f; color: #f8fafc; }
.snake-card-component--grid { position: relative; overflow: hidden; }
.snake-card-component__grid {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(0deg, rgba(189, 189, 189, 0.05) 1px, transparent 1px),
    linear-gradient(90deg, rgba(189, 189, 189, 0.05) 1px, transparent 1px);
  background-size: 60px 60px;
  pointer-events: none;
}
</style></head><body>
  <div class="snake-card-component snake-card-component--grid"><div class="snake-card-component__grid"></div><p>Grid card</p></div>
</body></html>"#;
        let (gv_out, gv_res) = process_source(grid_variant_html, "grid-variant.html", "html", Some(&grid_only));
        assert!(!gv_res.changed, "named grid variant must NOT be removed: {gv_out}");
        assert!(
            gv_res.skipped.iter().any(|s| s.reason.contains("named grid variant")),
            "expected named grid variant skip record: {:?}",
            gv_res.skipped
        );

        let decorative_grid_html = r#"<!doctype html><html><head><style>
body { background: #0b0b0f; color: #f8fafc; }

/* Decorative hero grid */
.heroGrid {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(rgba(142, 247, 250, 0.05) 1px, transparent 1px),
    linear-gradient(90deg, rgba(142, 247, 250, 0.05) 1px, transparent 1px);
  background-size: 64px 64px;
  pointer-events: none;
}

.heroContent { position: relative; }
</style></head><body>
  <section><div class="heroGrid"></div><div class="heroContent">Hero</div></section>
</body></html>"#;
        let (dg_out, dg_res) = process_source(decorative_grid_html, "decorative-grid.html", "html", Some(&grid_only));
        assert!(dg_res.changed, "expected decorative .heroGrid removed; skipped={:?}", dg_res.skipped);
        assert!(!dg_out.contains(".heroGrid"), "decorative .heroGrid should be removed: {dg_out}");
        assert!(!dg_out.contains("/* Decorative hero grid */"), "directly attached comment on deleted rule should be cleaned up: {dg_out}");
        assert!(!dg_out.contains("\n\n\n"), "deleting rule must not leave consecutive blank lines: {dg_out}");

        // 7. Greptile PR #1834 regressions:
        // (a) `.action:hover` with BOTH `box-shadow` and `text-shadow` glows and no other hover change
        // must evaluate combined proposed edits so hover feedback does not disappear.
        let dual_hover_css = r#"body { background: #0f172a; color: #f8fafc; }
.action { background: #1e293b; color: #f8fafc; }
.action:hover {
  box-shadow: 0 0 20px rgba(59, 130, 246, 0.7);
  text-shadow: 0 0 14px rgba(59, 130, 246, 0.8);
}
"#;
        let dual_hover_html = format!(
            "<!doctype html><html><head><style>{dual_hover_css}</style></head><body><button class=\"action\">Go</button></body></html>"
        );
        let dual_doc = StaticDocument::parse(&dual_hover_html);
        let (dh_edits, dh_skipped) = rewrite_css::rewrite_css_file_with_docs(
            dual_hover_css,
            &[&dual_doc],
            Some(&glow_only),
        );
        assert!(
            dh_edits.is_empty(),
            "combined box-shadow + text-shadow hover rule must be skipped: edits={dh_edits:?}"
        );
        assert!(
            dh_skipped.iter().any(|s| s.reason.contains("identical to base")),
            "expected identical-to-base skip for combined hover glows: {dh_skipped:?}"
        );

        // (b) Ancestor state flag `.menu.is-open .entry` must be skipped just like trailing `.is-*`.
        let ancestor_flag_html = r#"<!doctype html><html><head><style>
body { background: #0d1117; color: #f8fafc; }
.menu .entry { border: 1px solid #30363d; }
.menu.is-open .entry { box-shadow: 0 0 22px rgba(59, 130, 246, 0.65); }
</style></head><body><div class="menu is-open"><div class="entry">Item</div></div></body></html>"#;
        let (af_out, af_res) = process_source(ancestor_flag_html, "ancestor-flag.html", "html", Some(&glow_only));
        assert!(!af_res.changed, "ancestor .is-open state flag glow must be preserved: {af_out}");
        assert!(
            af_res.skipped.iter().any(|s| s.reason.contains("state-flag")),
            "expected state-flag skip for .menu.is-open .entry: {:?}",
            af_res.skipped
        );

        // (c) Small explicit CSS font-size on a `<span>` inside `<h1>` (`.caption { font-size: 12px }`)
        // must honor 4.5:1 small-text contrast and NOT repaint with 3.0-4.5 stop `#8b5cf6` (4.23:1 on white).
        let small_caption_html = r#"<!doctype html><html><head><style>
body { background: #ffffff; color: #111827; }
.caption { font-size: 12px; }
.small-accent {
  background: linear-gradient(90deg, #3b82f6, #8b5cf6);
  -webkit-background-clip: text;
  background-clip: text;
  -webkit-text-fill-color: transparent;
}
</style></head><body><h1>Headline <span class="caption small-accent">beta</span></h1></body></html>"#;
        let (sc_out, _sc_res) = process_source(small_caption_html, "small-caption.html", "html", Some(&grad_only));
        assert!(
            !sc_out.contains("color: #8b5cf6") && !sc_out.contains("color: #3b82f6"),
            "12px caption inside h1 must NOT receive <4.5:1 fallback color on white: {sc_out}"
        );
    }

    #[test]
    fn var_gradient_stops_and_narrowed_state_flag_scope() {
        let grad_only: HashSet<String> = ["gradient-text".to_string()].into_iter().collect();
        let glow_only: HashSet<String> = ["dark-glow".to_string()].into_iter().collect();

        // 1. Functional color wrappers (`hsl(var(--primary))`, `rgb(var(--c))`), chained vars,
        //    and top-level gradient custom properties (`background-image: var(--hero-grad)`).
        let var_grad_html = r#"<!doctype html><html><head><style>
:root {
  --background: 240 10% 4%;
  --foreground: 220 20% 92%;
  --brand-hue: 32 95% 55%;
  --primary: var(--brand-hue);
  --accent: 280 60% 60%;
  --rgb-stop: 56 189 248;
  --hero-grad: linear-gradient(135deg, rgb(var(--rgb-stop)), #6366f1);
}
body { background-color: hsl(var(--background)); color: hsl(var(--foreground)); }
.text-gradient-warm {
  background-clip: text;
  color: transparent;
  background-image: linear-gradient(135deg, hsl(var(--primary)), hsl(var(--accent)));
}
.hero-var-grad {
  background-clip: text;
  -webkit-background-clip: text;
  color: transparent;
  background-image: var(--hero-grad);
}
</style></head><body>
  <h2>Not another <span class="text-gradient-warm">travel app</span></h2>
  <h1><span class="hero-var-grad">Launch faster</span></h1>
</body></html>"#;
        let (vg_out, vg_res) = process_source(var_grad_html, "var-grad.html", "html", Some(&grad_only));
        assert!(vg_res.changed, "var() gradients should resolve and repaint: {:?}", vg_res.skipped);
        assert!(
            !vg_out.contains("background-clip: text") && !vg_out.contains("var(--hero-grad)"),
            "both var() gradient rules should be stripped cleanly: {vg_out}"
        );
        assert!(
            vg_out.contains("color: #f9941f;") && vg_out.contains("color: #38bdf8;"),
            "should repaint with contrast-checked resolved stops (#f9941f and #38bdf8): {vg_out}"
        );

        // 2. Theme-conflicted custom properties (`:root` vs `.dark`) must NOT guess a theme
        //    and bake one theme's hex into dual-theme CSS.
        let dual_theme_html = r#"<!doctype html><html><head><style>
:root { --background: 0 0% 100%; --primary: 221 83% 53%; --accent: 280 60% 50%; }
.dark { --background: 240 10% 4%; --primary: 32 95% 55%; --accent: 280 60% 70%; }
body { background-color: #09090b; color: #f8fafc; }
.dual-grad {
  background-clip: text;
  color: transparent;
  background-image: linear-gradient(135deg, hsl(var(--primary)), hsl(var(--accent)));
}
</style></head><body><h2><span class="dual-grad">Dual theme</span></h2></body></html>"#;
        let (dt_out, dt_res) = process_source(dual_theme_html, "dual-theme.html", "html", Some(&grad_only));
        assert!(
            !dt_res.changed,
            "dual-theme conflicted var() gradient must stay skipped instead of baking one theme's hex: {dt_out}"
        );

        // 3. Tailwind arbitrary `from-[hsl(var(--primary))]` and theme token `from-primary`
        //    backed by `.text-primary { color: hsl(var(--primary)); }`.
        let tw_var_html = r#"<!doctype html><html><head><style>
:root { --primary: 32 95% 55%; --accent: 280 60% 60%; }
body { background-color: #09090b; color: #f8fafc; }
.text-primary { color: hsl(var(--primary)); }
.text-accent { color: hsl(var(--accent)); }
</style></head><body>
  <h1><span class="bg-gradient-to-r from-primary to-accent bg-clip-text text-transparent">Theme token</span></h1>
  <h2><span class="bg-gradient-to-r from-[hsl(var(--primary))] to-[hsl(var(--accent))] bg-clip-text text-transparent">Arbitrary var</span></h2>
</body></html>"#;
        let (tw_out, tw_res) = process_source(tw_var_html, "tw-var.html", "html", Some(&grad_only));
        assert!(tw_res.changed, "Tailwind var() gradients should resolve and repaint: {:?}", tw_res.skipped);
        assert!(
            tw_out.contains("class=\"text-primary\"")
                && tw_out.contains("class=\"text-[hsl(var(--primary))]\""),
            "Tailwind var() gradients should select highest-contrast primary stop: {tw_out}"
        );

        // 4. Narrowed state-flag scope: structural/layout/lifecycle `.has-*`/`.is-*` classes
        //    and non-state camelCase child parts (`.heroTitle` over `.hero`) must NOT be skipped,
        //    while genuine interactive/emphasis state flags (`.is-highlight`, `.has-error`,
        //    `.state-active`, `.panelInputGhost`) remain protected.
        let narrow_flags_html = r#"<!doctype html><html><head><style>
body { background: #0d1117; color: #f8fafc; }
.hero { background: #0d1117; }
.heroTitle { color: #f8fafc; text-shadow: 0 0 26px rgba(56, 189, 248, 0.75); }
.card.has-icon { border: 1px solid #30363d; box-shadow: 0 0 26px rgba(56, 189, 248, 0.65); }
.panel.is-loaded { border: 1px solid #30363d; box-shadow: 0 0 26px rgba(168, 85, 247, 0.65); }
.field.has-error { border: 1px solid #ef4444; box-shadow: 0 0 22px rgba(239, 68, 68, 0.65); }
.tile.is-highlight { color: #ffe500; box-shadow: 0 0 28px rgba(255, 229, 0, 0.5); }
.item.state-active { border: 1px solid #38bdf8; box-shadow: 0 0 24px rgba(56, 189, 248, 0.6); }
</style></head><body>
  <section class="hero"><h1 class="heroTitle">Title</h1></section>
  <div class="card has-icon">Card</div>
  <div class="panel is-loaded">Panel</div>
  <div class="field has-error">Error</div>
  <div class="tile is-highlight">12</div>
  <div class="item state-active">Active</div>
</body></html>"#;
        let (nf_out, nf_res) = process_source(narrow_flags_html, "narrow-flags.html", "html", Some(&glow_only));
        assert!(nf_res.changed, "non-state .has-icon/.is-loaded/.heroTitle glows should strip: {:?}", nf_res.skipped);
        assert!(
            !nf_out.contains("text-shadow: 0 0 26px rgba(56, 189, 248, 0.75)"),
            ".heroTitle over .hero must NOT be misclassified as a state modifier: {nf_out}"
        );
        assert!(
            !nf_out.contains("box-shadow: 0 0 26px rgba(56, 189, 248, 0.65)"),
            ".card.has-icon must NOT be skipped as a state flag: {nf_out}"
        );
        assert!(
            !nf_out.contains("box-shadow: 0 0 26px rgba(168, 85, 247, 0.65)"),
            ".panel.is-loaded must NOT be skipped as a state flag: {nf_out}"
        );
        assert!(
            nf_out.contains("box-shadow: 0 0 22px rgba(239, 68, 68, 0.65)")
                && nf_out.contains("box-shadow: 0 0 28px rgba(255, 229, 0, 0.5)")
                && nf_out.contains("box-shadow: 0 0 24px rgba(56, 189, 248, 0.6)"),
            ".has-error, .is-highlight, and .state-active must remain protected: {nf_out}"
        );

        // 5. Full-bleed positioned dark backdrop sibling (`<div class="absolute inset-0 bg-gradient-to-br ...">`)
        //    under a white `body` with `h2.text-white` must NOT resolve background to white and pick dark blue
        //    `text-primary` on a dark section (`arbiproseller-app.vercel.app` regression).
        let backdrop_html = r#"<!doctype html><html><head><style>
:root { --background: 0 0% 100%; --primary: 221.2 83.2% 53.3%; }
body { background-color: hsl(var(--background)); }
.text-primary { color: hsl(var(--primary)); }
</style></head><body>
  <section class="relative overflow-hidden">
    <div class="absolute inset-0 bg-gradient-to-br from-[#020617] to-[#1e1b4b]"></div>
    <div class="relative z-10">
      <h2 class="text-3xl font-bold text-white">What <span class="bg-gradient-to-r from-primary to-purple-400 bg-clip-text text-transparent">S.P.R.I.N.T.</span> Stands For</h2>
    </div>
  </section>
</body></html>"#;
        let (bd_out, bd_res) = process_source(backdrop_html, "backdrop.html", "html", Some(&grad_only));
        assert!(
            !bd_res.changed,
            "full-bleed sibling backdrop contradicting body bg must skip instead of picking dark-on-dark text-primary: {bd_out}"
        );

        // 6. Greptile PR #1846 regressions:
        // (a) Scoped override of `:root` custom property (`.panel { --ink: 0 0% 100%; }`)
        //     must make `--ink` ambiguous rather than reading global black.
        let scoped_var_html = r#"<!doctype html><html><head><style>
:root { --ink: 0 0% 0%; }
body { background: #ffffff; }
.panel { background: #ffffff; --ink: 0 0% 100%; }
.grad-child {
  color: hsl(var(--ink));
  background-image: linear-gradient(90deg, #e2e8f0, #cbd5e1);
  -webkit-background-clip: text;
  background-clip: text;
  -webkit-text-fill-color: transparent;
}
</style></head><body><div class="panel"><span class="grad-child">Hi</span></div></body></html>"#;
        let (sv_out, sv_res) = process_source(scoped_var_html, "scoped-var.html", "html", Some(&grad_only));
        assert!(!sv_res.changed, "scoped --ink override must prevent trusting :root black ink: {sv_out}");

        // (b) `.text-primary` overridden under dark media query must NOT emit `text-primary`.
        let themed_tw_html = r#"<!doctype html><html><head><style>
body { background: #ffffff; color: #cbd5e1; }
.text-primary { color: #111111; }
@media (prefers-color-scheme: dark) {
  .text-primary { color: #ffffff; }
}
</style></head><body><h1><span class="bg-gradient-to-r from-primary to-slate-200 bg-clip-text text-transparent">Themed</span></h1></body></html>"#;
        let (tt_out, tt_res) = process_source(themed_tw_html, "themed-tw.html", "html", Some(&grad_only));
        assert!(
            !tt_res.changed && !tt_out.contains("class=\"text-primary\""),
            "conflicting @media .text-primary must not emit text-primary: {tt_out}"
        );

        // (c) Variable-backed `repeating-linear-gradient(...)` pattern fill must still be skipped.
        let var_pattern_html = r#"<!doctype html><html><head><style>
:root { --fill: repeating-linear-gradient(45deg, #000 0 2px, #fff 2px 4px); }
body { background: #ffffff; color: #111111; }
.striped-text {
  background-image: var(--fill);
  background-clip: text;
  color: transparent;
}
</style></head><body><h1 class="striped-text">Pattern</h1></body></html>"#;
        let (vp_out, vp_res) = process_source(var_pattern_html, "var-pattern.html", "html", Some(&grad_only));
        assert!(!vp_res.changed, "var()-backed repeating pattern fill must be skipped: {vp_out}");

        // (d) `opacity-100` on an `absolute inset-0` backdrop sibling must NOT be treated as
        //     low-opacity (`opacity-10` prefix bug).
        let opacity100_html = r#"<!doctype html><html><head><style>
body { background: #ffffff; }
</style></head><body>
  <section class="relative">
    <div class="absolute inset-0 opacity-100 bg-gradient-to-br from-[#020617] to-[#1e1b4b]"></div>
    <div class="relative z-10">
      <h1><span class="bg-gradient-to-r from-indigo-700 to-purple-300 bg-clip-text text-transparent">Dark</span></h1>
    </div>
  </section>
</body></html>"#;
        let (op_out, op_res) = process_source(opacity100_html, "opacity100.html", "html", Some(&grad_only));
        assert!(!op_res.changed, "opacity-100 full-bleed backdrop sibling must block guessing white body bg: {op_out}");

        // (e) Case-sensitive custom-property lookup: `--Brand` must NOT satisfy `var(--brand, ...)`.
        let case_var_html = r#"<!doctype html><html><head><style>
:root { --Brand: 0 0% 100%; }
body { background: #09090b; color: #f8fafc; }
.case-grad {
  background-clip: text;
  color: transparent;
  background-image: linear-gradient(135deg, hsl(var(--brand, 32 95% 55%)), hsl(var(--brand, 32 95% 55%)));
}
.case-grad-two {
  background-clip: text;
  color: transparent;
  background-image: linear-gradient(135deg, hsl(var(--brand, 32 95% 55%)), #38bdf8);
}
</style></head><body>
  <h2><span class="case-grad">One</span></h2>
  <h2><span class="case-grad-two">Two</span></h2>
</body></html>"#;
        let (cv_out, cv_res) = process_source(case_var_html, "case-var.html", "html", Some(&grad_only));
        assert!(cv_res.changed, "case-grad-two should use var(--brand) fallback #f9941f, not --Brand #ffffff: {:?}", cv_res.skipped);
        assert!(
            !cv_out.contains("color: #ffffff"),
            "--Brand must NOT match var(--brand): {cv_out}"
        );

        // (f) Hover-only `.text-primary:hover` without a bare `.text-primary` utility must NOT
        //     be treated as defining `text-primary`.
        let hover_only_tw_html = r#"<!doctype html><html><head><style>
body { background: #ffffff; color: #cbd5e1; }
.text-primary:hover { color: #111111; }
</style></head><body><h1><span class="bg-gradient-to-r from-primary to-slate-200 bg-clip-text text-transparent">HoverOnly</span></h1></body></html>"#;
        let (ho_out, ho_res) = process_source(hover_only_tw_html, "hover-only-tw.html", "html", Some(&grad_only));
        assert!(
            !ho_res.changed && !ho_out.contains("class=\"text-primary\""),
            "hover-only .text-primary:hover must not approve emitting text-primary: {ho_out}"
        );
    }

    #[test]
    fn round3_shared_multilayer_bg_lists_glow_orb_empty_media_rule_and_selectable_grid() {
        let grid_only: HashSet<String> = ["codex-grid-background".to_string()].into_iter().collect();
        let glow_and_radial: HashSet<String> = [
            "dark-glow".to_string(),
            "radial-halo".to_string(),
            "radial-spotlight-glow".to_string(),
        ]
        .into_iter()
        .collect();

        // (a) R3 Diff 15 (mxsm/rocketmq-rust auth.css): stripping 2 grid layers from a 4-layer
        //     `background` MUST shorten paired `background-size`, `background-position`, and
        //     `background-repeat` lists to match the surviving layer indices (and preserve formatting).
        let multilayer_html = r#"<!doctype html><html><head><style>
body { background: #050811; color: #f8fafc; }
.auth-console-grid {
  position: absolute;
  inset: 0;
  background: linear-gradient(90deg, rgba(148, 163, 184, 0.08) 1px, transparent 1px),
    linear-gradient(180deg, rgba(148, 163, 184, 0.08) 1px, transparent 1px),
    linear-gradient(90deg, transparent, rgba(34, 211, 238, 0.08), transparent),
    radial-gradient(circle at 50% 100%, rgba(15, 23, 42, 0.62), rgba(2, 6, 23, 0.2));
  background-size: 56px 56px, 56px 56px, auto, auto;
  background-position: 0 0, 0 0, center top, center bottom;
  background-repeat: repeat, repeat, no-repeat, no-repeat;
}
</style></head><body><div class="auth-console-grid"></div></body></html>"#;
        let (ml_out, ml_res) = process_source(multilayer_html, "auth.html", "html", Some(&grid_only));
        assert!(ml_res.changed, "grid layers should be stripped from .auth-console-grid: {:?}", ml_res.skipped);
        assert!(
            !ml_out.contains("56px 56px"),
            "paired background-size entries for removed grid layers must be dropped: {ml_out}"
        );
        assert!(
            ml_out.contains("background-size: auto, auto;")
                && ml_out.contains("background-position: center top, center bottom;")
                && ml_out.contains("background-repeat: no-repeat, no-repeat;"),
            "paired background-size/position/repeat lists must match the 2 surviving layers: {ml_out}"
        );

        // (b) R3 Diff 3 (AHMADMUGHAL322/CryptoPulseNextJs Hero.module.css): a dedicated glow-only
        //     element (`.glowEffect` with `filter: blur(30px)`, `animation: pulse`, and responsive
        //     `@media` sizing rules `.logoWrapper, .glowEffect`) is removed whole when all paint
        //     is stripped and the DOM element is cleanly removable, and skipped when only part of
        //     its paint can be removed (e.g. `--rule dark-glow` alone).
        let orb_with_media_html = r#"<!doctype html><html><head><style>
body { background: #090d16; color: #f8fafc; }
.glowEffect {
  position: absolute;
  top: 50%;
  left: 50%;
  transform: translate(-50%, -50%);
  width: 400px;
  height: 400px;
  border-radius: 50%;
  background: radial-gradient(circle, rgba(91, 104, 223, 0.4) 0%, rgba(0, 246, 255, 0.2) 50%, transparent 70%);
  filter: blur(30px);
  z-index: -1;
  animation: pulse 6s infinite ease-in-out;
  box-shadow: 0 0 80px rgba(91, 104, 223, 0.5);
}
@keyframes pulse {
  0%, 100% { transform: translate(-50%, -50%) scale(1); opacity: 0.7; }
  50% { transform: translate(-50%, -50%) scale(1.2); opacity: 0.4; }
}
@media (max-width: 768px) {
  .logoWrapper,
  .glowEffect {
    width: 250px;
    height: 250px;
  }
}
</style></head><body><div class="imageContent"><div class="logoWrapper"></div><div class="glowEffect"></div></div></body></html>"#;
        let (orb_out, orb_res) = process_source(orb_with_media_html, "hero-orb.html", "html", Some(&glow_and_radial));
        assert!(
            orb_res.changed,
            "cleanly removable dedicated glow-only element should be removed whole (skipped={:?}): {orb_out}",
            orb_res.skipped
        );
        assert!(
            !orb_out.contains("glowEffect") && !orb_out.contains("@keyframes pulse"),
            "whole-element removal must remove rule, @keyframes pulse, @media selector, and div: {orb_out}"
        );
        assert!(
            orb_out.contains(".logoWrapper {\n    width: 250px;"),
            "surviving .logoWrapper @media sizing rule must remain intact: {orb_out}"
        );
        let dark_glow_only: HashSet<String> = ["dark-glow".to_string()].into_iter().collect();
        let (orb_partial_out, orb_partial_res) =
            process_source(orb_with_media_html, "hero-orb-partial.html", "html", Some(&dark_glow_only));
        assert!(
            !orb_partial_res.changed,
            "partial dark-glow-only run with remaining radial-gradient must still skip: {orb_partial_out}"
        );
        assert!(
            orb_partial_res.skipped.iter().any(|s| s.reason.contains("dedicated glow-only element")),
            "expected dedicated glow-only element skip reason on partial filter: {:?}",
            orb_partial_res.skipped
        );
        // When nested inside `.logoWrapper`, `dark-glow` is waived by the brand/logo guard,
        // leaving `box-shadow` intact -> whole-orb guard must still skip cleanly (no half-stripped orb).
        let orb_in_logo_html = orb_with_media_html.replace(
            "<div class=\"logoWrapper\"></div><div class=\"glowEffect\"></div>",
            "<div class=\"logoWrapper\"><div class=\"glowEffect\"></div></div>",
        );
        let (_, orb_in_logo_res) =
            process_source(&orb_in_logo_html, "hero-orb-logo.html", "html", Some(&glow_and_radial));
        assert!(
            !orb_in_logo_res.changed,
            "orb whose box-shadow is waived by brand/logo guard must still skip cleanly"
        );

        // (c) R3 Diff 19: an orphan custom-property cleanup inside `@media` MUST collapse
        //     the emptied CSS rule (and empty `@media` if nothing remains) instead of leaving
        //     `.hero-grid { }` behind.
        let media_var_html = r#"<!doctype html><html><head><style>
body { background: #090d16; color: #f8fafc; }
.hero-grid {
  position: absolute;
  inset: 0;
  --grid-color: rgba(79, 79, 79, 0.18);
  background-image:
    linear-gradient(to right, var(--grid-color) 1px, transparent 1px),
    linear-gradient(to bottom, var(--grid-color) 1px, transparent 1px);
  background-size: 24px 24px;
}
@media (prefers-color-scheme: light) {
  .other { background: #f0f0f0; }
  .hero-grid {
    --grid-color: rgba(0, 0, 0, 0.1);
  }
}
</style></head><body><div class="hero-grid"></div><div class="other">Hi</div></body></html>"#;
        let (mv_out, mv_res) = process_source(media_var_html, "media-var.html", "html", Some(&grid_only));
        assert!(mv_res.changed, "decorative .hero-grid should be cleaned: {:?}", mv_res.skipped);
        assert!(
            !mv_out.contains(".hero-grid {"),
            "emptied .hero-grid rule inside @media must be collapsed completely: {mv_out}"
        );
        assert!(
            mv_out.contains(".other { background: #f0f0f0; }"),
            "sibling rule inside @media must stay intact: {mv_out}"
        );

        // (d) R3 Diffs 11 & 19 (CubeSeven/tabplusplus ntp.css): a grid that defines a selectable
        //     background design (`/* Design 2: Grid Mask */`, sibling of Design 1 and Design 3)
        //     must be skipped as a named design/variant rather than stripped as decoration.
        let selectable_design_html = r#"<!doctype html><html><head><style>
body { background: #030303; color: #f8fafc; }
/* Design 1: SVG Blobs Layer */
.bg-layer-1 svg { filter: blur(40px); }

/* Design 2: Grid Mask */
.grid-mask-bg {
  background: #000;
}
.grid-pattern {
  position: absolute;
  inset: 0;
  --grid-color: rgba(79, 79, 79, 0.18);
  background-image:
    linear-gradient(to right, var(--grid-color) 2px, transparent 2px),
    linear-gradient(to bottom, var(--grid-color) 1px, transparent 1px);
  background-size: 14px 24px;
  mask-image: radial-gradient(ellipse 80% 50% at 50% 0%, #000 70%, transparent 110%);
}

/* Design 3: Grid SVG */
.bg-layer-3 { background: #000; }

@media (prefers-color-scheme: light) {
  .grid-pattern {
    --grid-color: rgba(0, 0, 0, 0.1);
  }
}
</style></head><body><div class="bg-layer active grid-mask-bg"><div class="grid-pattern"></div></div></body></html>"#;
        let (sd_out, sd_res) = process_source(selectable_design_html, "ntp.html", "html", Some(&grid_only));
        assert!(
            !sd_res.changed,
            "selectable 'Design 2: Grid Mask' variant must be skipped completely: {sd_out}"
        );
        assert!(
            sd_res.skipped.iter().any(|s| s.reason.contains("named grid variant")),
            "expected named grid variant skip for Design 2: Grid Mask: {:?}",
            sd_res.skipped
        );

        // (e) Greptile PR #1849 regressions:
        // (1) Surviving `none` / `var(...)` layers must keep their paired `background-size` entries.
        let none_layer_html = r#"<!doctype html><html><head><style>
body { background: #050811; }
.mixed-grid {
  background-image:
    linear-gradient(90deg, rgba(148, 163, 184, 0.08) 1px, transparent 1px),
    linear-gradient(180deg, rgba(148, 163, 184, 0.08) 1px, transparent 1px),
    none,
    url("a.png"),
    url("b.png");
  background-size: 56px 56px, 56px 56px, 10px 10px, 100px 100px, cover;
}
</style></head><body><div class="mixed-grid"></div></body></html>"#;
        let (nl_out, nl_res) = process_source(none_layer_html, "none-layer.html", "html", Some(&grid_only));
        assert!(nl_res.changed, "grid layer should strip while keeping none/url layers");
        assert!(
            nl_out.contains("background-size: 10px 10px, 100px 100px, cover;"),
            "surviving none + 2 url layers must keep all 3 paired sizes: {nl_out}"
        );

        // (2) Competing fallback + winning `background-image` declarations: paired `background-size`
        //     must use the winning (last) declaration's surviving layer indices, not the earlier fallback.
        let fallback_bg_html = r#"<!doctype html><html><head><style>
body { background: #050811; }
.fallback-grid {
  background-image:
    linear-gradient(90deg, rgba(148, 163, 184, 0.08) 1px, transparent 1px),
    url("fallback.png");
  background-image:
    linear-gradient(90deg, rgba(148, 163, 184, 0.08) 1px, transparent 1px),
    linear-gradient(180deg, rgba(148, 163, 184, 0.08) 1px, transparent 1px),
    url("modern.webp");
  background-size: 56px 56px, 100px 100px, cover;
}
</style></head><body><div class="fallback-grid"></div></body></html>"#;
        let (fb_out, fb_res) = process_source(fallback_bg_html, "fallback-bg.html", "html", Some(&grid_only));
        assert!(fb_res.changed, "fallback + winning grid layers should strip");
        assert!(
            fb_out.contains("background-size: cover;"),
            "paired background-size must match the winning (last) declaration (cover, not 100px 100px): {fb_out}"
        );

        // (3) Linked CSS painting `.hero-grid` (e.g. solid background in another stylesheet):
        //     Pass 2 of `collapse_all_emptied_css_rules` must check `ctx.stylesheet_rules` and
        //     keep `.hero-grid { position: absolute; inset: 0; }` alive when linked CSS paints it.
        let dir = std::env::temp_dir().join(format!("distill-r3-linked-paint-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let html_file = dir.join("index.html");
        let linked_file = dir.join("theme.css");
        std::fs::write(&linked_file, ".hero-grid { background: #1e293b; }\n").unwrap();
        std::fs::write(
            &html_file,
            r#"<!doctype html><html><head><link rel="stylesheet" href="./theme.css"><style>
body { background: #090d16; }
.hero-grid {
  position: absolute;
  inset: 0;
  --grid-color: rgba(79, 79, 79, 0.18);
  background-image:
    linear-gradient(to right, var(--grid-color) 1px, transparent 1px),
    linear-gradient(to bottom, var(--grid-color) 1px, transparent 1px);
  background-size: 24px 24px;
}
@media (prefers-color-scheme: light) {
  .hero-grid {
    --grid-color: rgba(0, 0, 0, 0.1);
  }
}
</style></head><body><div class="hero-grid"></div></body></html>"#,
        )
        .unwrap();
        let opts = DistillOptions {
            paths: vec![dir.clone()],
            write: true,
            rules: Some(grid_only.clone()),
            json: false,
            ..Default::default()
        };
        let _ = execute(&opts).unwrap();
        let new_html = std::fs::read_to_string(&html_file).unwrap();
        assert!(
            new_html.contains("position: absolute;") && new_html.contains("inset: 0;"),
            "positioning on .hero-grid must stay intact when linked CSS paints it: {new_html}"
        );
        assert!(
            !new_html.contains("@media (prefers-color-scheme: light)"),
            "emptied @media rule must still be collapsed: {new_html}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn structural_selectable_variant_guard_protects_switched_layers() {
        let grid_only: HashSet<String> = ["codex-grid-background".to_string()].into_iter().collect();
        let radial_only: HashSet<String> = [
            "radial-halo".to_string(),
            "radial-spotlight-glow".to_string(),
        ]
        .into_iter()
        .collect();

        // 1. Signal 1a: CSS hidden-by-default + active reveal on generic sibling layers
        //    (zero variant/design/bg-layer names anywhere; grid on child inside sibling wrapper).
        let css_toggle_html = r#"<!doctype html><html><head><style>
body { background: #030303; }
.stage { position: fixed; inset: 0; }
.pane { position: absolute; inset: 0; opacity: 0; visibility: hidden; }
.pane.shown { opacity: 1; visibility: visible; }
.lines {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(79, 79, 79, 0.18) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(79, 79, 79, 0.18) 1px, transparent 1px);
  background-size: 20px 20px;
}
</style></head><body>
  <div class="stage">
    <div class="pane pane-a shown"><svg viewBox="0 0 100 100"><circle cx="50" cy="50" r="30"/></svg></div>
    <div class="pane pane-b"><div class="lines"></div></div>
    <div class="pane pane-c"><svg viewBox="0 0 100 100"><rect width="40" height="40"/></svg></div>
  </div>
</body></html>"#;
        let (out1, res1) = process_source(css_toggle_html, "css-toggle.html", "html", Some(&grid_only));
        assert!(!res1.changed, "CSS-toggled sibling layer must be protected: {out1}");
        assert!(
            res1.skipped.iter().any(|s| s.reason.contains("selectable variant layer")),
            "expected structural selectable variant skip: {:?}",
            res1.skipped
        );

        // 2. Signal 1b: Pure-CSS `:checked ~` radio switcher (no shared base class).
        let checked_css_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.surf-a, .surf-b { display: none; position: fixed; inset: 0; }
#pick-a:checked ~ .surf-a { display: block; background: #111827; }
#pick-b:checked ~ .surf-b { display: block; }
.surf-b {
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 24px 24px;
}
</style></head><body>
  <div class="picker">
    <input type="radio" id="pick-a" name="surf" checked>
    <input type="radio" id="pick-b" name="surf">
    <div class="surf-a"></div>
    <div class="surf-b"></div>
  </div>
</body></html>"#;
        let (out2, res2) = process_source(checked_css_html, "checked-css.html", "html", Some(&grid_only));
        assert!(!res2.changed, "pure-CSS :checked ~ sibling switcher must be protected: {out2}");
        assert!(res2.skipped.iter().any(|s| s.reason.contains("selectable variant layer")));

        // 3. Signal 2a: Radio input group matching sibling `data-*` attribute values.
        let radio_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.opt-lines {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 28px 28px;
}
</style></head><body>
  <form>
    <input type="radio" name="backdrop" value="plain" checked>
    <input type="radio" name="backdrop" value="mesh">
  </form>
  <div class="stage">
    <div class="opt-plain" data-backdrop="plain"></div>
    <div class="opt-lines" data-backdrop="mesh"></div>
  </div>
</body></html>"#;
        let (out3, res3) = process_source(radio_html, "radio.html", "html", Some(&grid_only));
        assert!(!res3.changed, "radio-switched sibling layer must be protected: {out3}");
        assert!(res3.skipped.iter().any(|s| s.reason.contains("selectable variant layer")));

        // 4. Signal 2b: `<select><option>` switcher matching sibling unique class suffixes.
        let select_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.canvas-lines {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 32px 32px;
}
</style></head><body>
  <select aria-label="Surface">
    <option value="solid">Solid</option>
    <option value="lines">Lines</option>
  </select>
  <div class="stage">
    <div class="canvas-solid"></div>
    <div class="canvas-lines"></div>
  </div>
</body></html>"#;
        let (out4, res4) = process_source(select_html, "select.html", "html", Some(&grid_only));
        assert!(!res4.changed, "select-switched sibling layer must be protected: {out4}");
        assert!(res4.skipped.iter().any(|s| s.reason.contains("selectable variant layer")));

        // 5. Signal 2c: `<button data-pick="...">` switcher (also protects radial glow variant).
        let button_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.opt-lines {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 32px 32px;
}
.opt-aurora {
  position: absolute;
  inset: 0;
  background-image: radial-gradient(circle at 50% 0%, rgba(99, 102, 241, 0.45), transparent 70%);
}
</style></head><body>
  <div class="toolbar">
    <button type="button" data-pick="0">Clean</button>
    <button type="button" data-pick="1">Lines</button>
    <button type="button" data-pick="2">Aurora</button>
  </div>
  <div class="stage">
    <div class="opt-clean" data-pick="0"></div>
    <div class="opt-lines" data-pick="1"></div>
    <div class="opt-aurora" data-pick="2"></div>
  </div>
</body></html>"#;
        let (out5a, res5a) = process_source(button_html, "button-grid.html", "html", Some(&grid_only));
        assert!(!res5a.changed, "button data-attr switched grid layer must be protected: {out5a}");
        let (out5b, res5b) = process_source(button_html, "button-radial.html", "html", Some(&radial_only));
        assert!(!res5b.changed, "button data-attr switched radial layer must be protected: {out5b}");

        // 6. Signal 3a: Inline `<script>` toggling shared `.pane` class (no CSS hide rule, no controls).
        let js_shared_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.opt-lines {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 24px 24px;
}
</style></head><body>
  <div class="stage">
    <div class="pane opt-solid"></div>
    <div class="pane opt-lines"></div>
  </div>
  <script>
    let current = 0;
    const panes = document.querySelectorAll('.pane');
    window.addEventListener('keydown', () => {
      current = (current + 1) % panes.length;
      panes.forEach((p, idx) => p.classList.toggle('is-on', idx === current));
    });
  </script>
</body></html>"#;
        let (out6, res6) = process_source(js_shared_html, "js-shared.html", "html", Some(&grid_only));
        assert!(!res6.changed, "inline JS toggling shared sibling class must protect layer: {out6}");
        assert!(res6.skipped.iter().any(|s| s.reason.contains("selectable variant layer")));

        // 7. Signal 3b: Inline `<script>` toggling sibling IDs via template prefix + inline style grid.
        let js_prefix_inline_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
</style></head><body>
  <div class="stage">
    <div id="layer-0" style="position:absolute;inset:0;background:#111;"></div>
    <div id="layer-1" style="position:absolute;inset:0;background-image:linear-gradient(to right, rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(to bottom, rgba(255,255,255,0.08) 1px, transparent 1px);background-size:24px 24px;"></div>
  </div>
  <script>
    function showLayer(n) {
      for (let i = 0; i < 2; i++) {
        document.getElementById(`layer-${i}`).style.display = i === n ? 'block' : 'none';
      }
    }
  </script>
</body></html>"#;
        let (out7, res7) =
            process_source(js_prefix_inline_html, "js-inline.html", "html", Some(&grid_only));
        assert!(
            !res7.changed,
            "inline style grid toggled by JS template prefix must be protected: {out7}"
        );

        // 8. Linked `.css` file verified against referencing HTML switcher page.
        let dir = std::env::temp_dir().join(format!("distill-struct-variant-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let html_file = dir.join("index.html");
        let css_file = dir.join("styles.css");
        std::fs::write(
            &css_file,
            r#"body { background: #030303; }
.pane { position: absolute; inset: 0; opacity: 0; visibility: hidden; }
.pane.active { opacity: 1; visibility: visible; }
.lines {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(79, 79, 79, 0.18) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(79, 79, 79, 0.18) 1px, transparent 1px);
  background-size: 14px 24px;
}
"#,
        )
        .unwrap();
        std::fs::write(
            &html_file,
            r#"<!doctype html><html><head><link rel="stylesheet" href="styles.css"></head><body>
  <div class="stage">
    <div class="pane pane-0 active"><svg viewBox="0 0 100 100"><circle cx="50" cy="50" r="40"/></svg></div>
    <div class="pane pane-1"><div class="lines"></div></div>
  </div>
</body></html>"#,
        )
        .unwrap();
        let opts = DistillOptions {
            paths: vec![dir.clone()],
            write: true,
            rules: Some(grid_only.clone()),
            json: false,
            ..Default::default()
        };
        let outcome = execute(&opts).unwrap();
        assert_eq!(
            outcome.summary.total_edits, 0,
            "linked CSS selectable variant layer must have zero edits: {:?}",
            outcome.files
        );
        let _ = std::fs::remove_dir_all(&dir);

        // 9. Negative / False-positive guards — ordinary decorative grids MUST STILL BE STRIPPED:
        // (a) Decorative hero grid sitting next to a decorative orb + unrelated button + Next.js payload.
        let hero_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.hero { position: relative; min-height: 400px; }
.hero-grid {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 24px 24px;
}
.hero-orb { position: absolute; width: 300px; height: 300px; border-radius: 9999px; }
</style></head><body>
  <section class="hero">
    <div class="hero-orb"></div>
    <div class="hero-grid"></div>
    <div class="hero-copy"><h1>Ship faster</h1><button data-open="true">Start</button></div>
  </section>
  <script>self.__next_f.push([1,"hero-grid hero-orb classList.toggle"])</script>
</body></html>"#;
        let (neg_a, res_neg_a) = process_source(hero_html, "hero-neg.html", "html", Some(&grid_only));
        assert!(
            res_neg_a.changed && !neg_a.contains("linear-gradient"),
            "ordinary hero grid next to orb + Next.js payload must still be stripped: {neg_a}"
        );

        // (b) Decorative grid inside a prose-bearing content tab panel switched by role="tab".
        let tab_panel_html = r#"<!doctype html><html><head><style>
body { background: #090d16; color: #fff; }
.tab-panel { display: none; position: relative; }
.tab-panel.active { display: block; }
.panel-grid {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 24px 24px;
}
</style></head><body>
  <div role="tablist">
    <button role="tab" aria-controls="panel-1">Analytics</button>
    <button role="tab" aria-controls="panel-2">Billing</button>
  </div>
  <div class="panels">
    <div id="panel-1" class="tab-panel active">
      <div class="panel-grid"></div>
      <h2>Analytics</h2>
      <p>Track all your production metrics in real time across every region.</p>
    </div>
    <div id="panel-2" class="tab-panel">
      <h2>Billing</h2>
      <p>Automated invoicing and usage-based metering out of the box.</p>
    </div>
  </div>
</body></html>"#;
        let (neg_b, res_neg_b) = process_source(tab_panel_html, "tabs-neg.html", "html", Some(&grid_only));
        assert!(
            res_neg_b.changed && !neg_b.contains("linear-gradient"),
            "decorative grid inside prose-bearing content tab panel must still be stripped: {neg_b}"
        );

        // (c) One-way scroll-reveal IntersectionObserver on sibling decorative divs.
        let scroll_reveal_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.reveal { opacity: 0; transform: translateY(20px); }
.reveal.visible { opacity: 1; transform: none; }
.grid-backdrop {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 24px 24px;
}
</style></head><body>
  <div class="hero">
    <div class="reveal grid-backdrop"></div>
    <div class="reveal orb-backdrop"></div>
  </div>
  <script>
    const io = new IntersectionObserver((entries) => {
      entries.forEach((e) => { if (e.isIntersecting) e.target.classList.add('visible'); });
    });
    document.querySelectorAll('.reveal').forEach((el) => io.observe(el));
  </script>
</body></html>"#;
        let (neg_c, res_neg_c) =
            process_source(scroll_reveal_html, "scroll-neg.html", "html", Some(&grid_only));
        assert!(
            res_neg_c.changed && !neg_c.contains("linear-gradient"),
            "scroll-reveal decorative grid must still be stripped: {neg_c}"
        );

        // (d) Identical decorative grid applied to ALL sibling panes (not a variant choice).
        let uniform_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.pane {
  display: none;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 24px 24px;
}
.pane.active { display: block; }
</style></head><body>
  <div class="stage">
    <div class="pane active" id="p1"></div>
    <div class="pane" id="p2"></div>
  </div>
</body></html>"#;
        let (neg_d, res_neg_d) = process_source(uniform_html, "uniform-neg.html", "html", Some(&grid_only));
        assert!(
            res_neg_d.changed && !neg_d.contains("linear-gradient"),
            "uniform grid applied to ALL siblings must still be stripped: {neg_d}"
        );

        // 10. Greptile PR #1856 regressions:
        // (a) Unicode CSS values (e.g. `font-family: 微软雅黑;`, 12 bytes) must never panic in `strip_important_trimmed`.
        let unicode_css_html = r#"<!doctype html><html><head><style>
body { background: #090d16; font-family: 微软雅黑; }
.hero-orb { position: absolute; width: 200px; height: 200px; }
.hero-grid {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 24px 24px;
}
</style></head><body>
  <div class="hero">
    <div class="hero-orb"></div>
    <div class="hero-grid"></div>
  </div>
</body></html>"#;
        let (u_out, u_res) = process_source(unicode_css_html, "unicode-css.html", "html", Some(&grid_only));
        assert!(
            u_res.changed && !u_out.contains("linear-gradient"),
            "unicode CSS must not panic and must still strip ordinary hero grid: {u_out}"
        );

        // (b) Ancestor-scoped `.modal .pane { display: none }` must NOT protect `.pane` siblings outside `.modal`.
        let unrelated_ancestor_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.modal .pane { display: none; }
.modal .pane.active { display: block; }
.hero-grid {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 24px 24px;
}
</style></head><body>
  <div class="hero">
    <div class="pane hero-orb"></div>
    <div class="pane hero-grid"></div>
  </div>
</body></html>"#;
        let (ua_out, ua_res) =
            process_source(unrelated_ancestor_html, "unrelated-ancestor.html", "html", Some(&grid_only));
        assert!(
            ua_res.changed && !ua_out.contains("linear-gradient"),
            "ancestor-scoped .modal .pane rules must not protect siblings outside .modal: {ua_out}"
        );

        // (c) One-way constant metadata `setAttribute('aria-hidden', 'true')` must NOT mark
        //     always-visible decorative siblings as selectable, whereas dynamic `setAttribute` does.
        let metadata_write_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.hero-grid {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 24px 24px;
}
</style></head><body>
  <div class="hero">
    <div class="decoration hero-orb"></div>
    <div class="decoration hero-grid"></div>
  </div>
  <script>
    document.querySelectorAll('.decoration').forEach((el) => el.setAttribute('aria-hidden', 'true'));
  </script>
</body></html>"#;
        let (mw_out, mw_res) =
            process_source(metadata_write_html, "metadata-write.html", "html", Some(&grid_only));
        assert!(
            mw_res.changed && !mw_out.contains("linear-gradient"),
            "one-way setAttribute('aria-hidden', 'true') must not protect decorative siblings: {mw_out}"
        );

        let dynamic_attr_switch_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.opt-lines {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 24px 24px;
}
</style></head><body>
  <div class="stage">
    <div class="pane opt-solid"></div>
    <div class="pane opt-lines"></div>
  </div>
  <script>
    function select(idx) {
      document.querySelectorAll('.pane').forEach((el, i) => {
        el.setAttribute('aria-hidden', i === idx ? 'false' : 'true');
      });
    }
  </script>
</body></html>"#;
        let (da_out, da_res) =
            process_source(dynamic_attr_switch_html, "dynamic-attr.html", "html", Some(&grid_only));
        assert!(
            !da_res.changed,
            "dynamic setAttribute('aria-hidden', ternary) switcher must still protect layer: {da_out}"
        );

        // (d) Identical inline grid on ALL switched `.pane` siblings must be stripped
        //     just like the equivalent uniform stylesheet rule.
        let uniform_inline_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.pane { display: none; }
.pane.active { display: block; }
</style></head><body>
  <div class="stage">
    <div class="pane active" id="p1" style="background-image: linear-gradient(to right, rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(to bottom, rgba(255,255,255,0.08) 1px, transparent 1px); background-size: 24px 24px;"></div>
    <div class="pane" id="p2" style="background-image: linear-gradient(to right, rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(to bottom, rgba(255,255,255,0.08) 1px, transparent 1px); background-size: 24px 24px;"></div>
  </div>
</body></html>"#;
        let (ui_out, ui_res) =
            process_source(uniform_inline_html, "uniform-inline.html", "html", Some(&grid_only));
        assert!(
            ui_res.changed && !ui_out.contains("linear-gradient"),
            "identical inline grids across all switched siblings must be stripped: {ui_out}"
        );

        // (e) Functional pseudo-class containing `[data-*]` (e.g. `.host:not([data-off]) .pane`)
        //     must stay valid CSS after stripping dynamic state and keep switched layers protected.
        let functional_prefix_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.host:not([data-off]) .pane { display: none; }
.host:not([data-off]) .pane.active { display: block; }
.opt-lines {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 24px 24px;
}
</style></head><body>
  <div class="host">
    <div class="pane opt-solid active"></div>
    <div class="pane opt-lines"></div>
  </div>
</body></html>"#;
        let (fp_out, fp_res) =
            process_source(functional_prefix_html, "func-prefix.html", "html", Some(&grid_only));
        assert!(
            !fp_res.changed,
            "functional :not([data-off]) prefix on switched panes must keep layer protected: {fp_out}"
        );

        // (f) Mixed property + attribute switch (`p.hidden = true` + `selected.removeAttribute('hidden')`)
        //     must be recognized as a two-way toggle.
        let mixed_hidden_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.opt-lines {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 24px 24px;
}
</style></head><body>
  <div class="stage">
    <div class="pane opt-solid"></div>
    <div class="pane opt-lines" hidden></div>
  </div>
  <script>
    function show(idx) {
      const panes = document.querySelectorAll('.pane');
      panes.forEach((p) => { p.hidden = true; });
      panes[idx].removeAttribute('hidden');
    }
  </script>
</body></html>"#;
        let (mh_out, mh_res) =
            process_source(mixed_hidden_html, "mixed-hidden.html", "html", Some(&grid_only));
        assert!(
            !mh_res.changed,
            "mixed p.hidden = true + removeAttribute('hidden') switcher must protect layer: {mh_out}"
        );

        // (g) Two switched panes sharing the same inline gradient while their classes set
        //     different stylesheet `background-size` values (16px vs 48px) are distinct choices
        //     and must both stay protected.
        let diff_size_inline_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.pane { display: none; }
.pane.active { display: block; }
.fine { background-size: 16px 16px; }
.coarse { background-size: 48px 48px; }
</style></head><body>
  <div class="stage">
    <div class="pane fine active" style="background-image: linear-gradient(to right, rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(to bottom, rgba(255,255,255,0.08) 1px, transparent 1px);"></div>
    <div class="pane coarse" style="background-image: linear-gradient(to right, rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(to bottom, rgba(255,255,255,0.08) 1px, transparent 1px);"></div>
  </div>
</body></html>"#;
        let (ds_out, ds_res) =
            process_source(diff_size_inline_html, "diff-size-inline.html", "html", Some(&grid_only));
        assert!(
            !ds_res.changed,
            "switched panes with same inline gradient but different stylesheet background-size must stay protected: {ds_out}"
        );

        // (h) Static scope inside `:is(.modal[data-ready]) .pane` must be preserved so
        //     unrelated `.pane` siblings outside `.modal` are still stripped.
        let is_modal_scope_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
:is(.modal[data-ready]) .pane { display: none; }
:is(.modal[data-ready]) .pane.active { display: block; }
.hero-grid {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 24px 24px;
}
</style></head><body>
  <div class="hero">
    <div class="pane hero-orb"></div>
    <div class="pane hero-grid"></div>
  </div>
</body></html>"#;
        let (im_out, im_res) =
            process_source(is_modal_scope_html, "is-modal-scope.html", "html", Some(&grid_only));
        assert!(
            im_res.changed && !im_out.contains("linear-gradient"),
            ":is(.modal[data-ready]) .pane must preserve .modal scope and still strip siblings outside .modal: {im_out}"
        );

        // (i) Quoted commas inside attribute selectors (e.g. `:is(.host[data-tags="a,b"]) .pane`)
        //     must not split branches and must keep switched layers inside `.host` protected.
        let quoted_comma_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
:is(.host[data-tags="a,b"]) .pane { display: none; }
:is(.host[data-tags="a,b"]) .pane.active { display: block; }
.opt-lines {
  position: absolute;
  inset: 0;
  background-image:
    linear-gradient(to right, rgba(255, 255, 255, 0.08) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.08) 1px, transparent 1px);
  background-size: 24px 24px;
}
</style></head><body>
  <div class="host">
    <div class="pane opt-solid active"></div>
    <div class="pane opt-lines"></div>
  </div>
</body></html>"#;
        let (qc_out, qc_res) =
            process_source(quoted_comma_html, "quoted-comma.html", "html", Some(&grid_only));
        assert!(
            !qc_res.changed,
            "quoted commas inside :is(.host[data-tags=\"a,b\"]) must keep switched layer protected: {qc_out}"
        );
    }

    #[test]
    fn glow_only_whole_element_removal_cleans_rule_media_keyframes_and_dom() {
        let glow_and_radial: HashSet<String> = [
            "dark-glow".to_string(),
            "radial-halo".to_string(),
            "radial-spotlight-glow".to_string(),
        ]
        .into_iter()
        .collect();

        // 1. Full 5-`@media` Hero.module.css reproduction in single-file HTML:
        //    base `.glowEffect`, `@keyframes pulse`, `.glowEffect` in all 5 `@media` blocks,
        //    and `<div class="glowEffect"></div>` are all cleanly removed while `.logoWrapper`
        //    survives in all 5 `@media` blocks.
        let five_media_css = r#"body { background: #090d16; color: #f8fafc; }
.logoWrapper { position: relative; width: 400px; height: 400px; }
.glowEffect {
  position: absolute;
  top: 50%;
  left: 50%;
  transform: translate(-50%, -50%);
  width: 400px;
  height: 400px;
  border-radius: 50%;
  background: radial-gradient(circle, rgba(91, 104, 223, 0.4) 0%, rgba(0, 246, 255, 0.2) 50%, transparent 70%);
  filter: blur(30px);
  z-index: -1;
  animation: pulse 6s infinite ease-in-out;
  box-shadow: 0 0 80px rgba(91, 104, 223, 0.5);
}
@keyframes pulse {
  0%, 100% { transform: translate(-50%, -50%) scale(1); opacity: 0.7; }
  50% { transform: translate(-50%, -50%) scale(1.2); opacity: 0.4; }
}
@media (max-width: 1200px) {
  .logoWrapper,
  .glowEffect {
    width: 350px;
    height: 350px;
  }
}
@media (max-width: 992px) {
  .logoWrapper,
  .glowEffect {
    width: 300px;
    height: 300px;
  }
}
@media (max-width: 576px) {
  .logoWrapper,
  .glowEffect {
    width: 250px;
    height: 250px;
  }
}
@media (max-width: 480px) {
  .logoWrapper,
  .glowEffect {
    width: 220px;
    height: 220px;
  }
}
@media (max-width: 380px) {
  .logoWrapper,
  .glowEffect {
    width: 200px;
    height: 200px;
  }
}
"#;
        let five_media_html = format!(
            "<!doctype html><html><head><style>\n{five_media_css}</style></head><body>\n  <div class=\"imageContent\">\n    <div class=\"logoWrapper\"><span>Logo</span></div>\n    <div class=\"glowEffect\"></div>\n  </div>\n</body></html>"
        );
        let (out1, res1) =
            process_source(&five_media_html, "hero-5media.html", "html", Some(&glow_and_radial));
        assert!(res1.changed, "5-media glowEffect must be removed whole");
        assert!(
            !out1.contains("glowEffect"),
            "every trace of .glowEffect (rule, 5 @media selectors, and div) must be gone: {out1}"
        );
        assert!(
            !out1.contains("@keyframes pulse"),
            "orphaned @keyframes pulse must be deleted: {out1}"
        );
        for sz in ["350px", "300px", "250px", "220px", "200px"] {
            assert!(
                out1.contains(&format!("  .logoWrapper {{\n    width: {sz};")),
                "expected clean surviving .logoWrapper rule at {sz}: {out1}"
            );
        }

        // 2. Cross-file linked `.css` + `index.html`: removes base rule, all 5 `@media` selectors,
        //    `@keyframes pulse` in `hero.css` AND deletes `<div class="glowEffect"></div>` in `index.html`.
        let dir = std::env::temp_dir().join(format!("distill-glow-whole-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let css_path = dir.join("hero.css");
        let html_path = dir.join("index.html");
        std::fs::write(&css_path, five_media_css).unwrap();
        std::fs::write(
            &html_path,
            "<!doctype html><html><head><link rel=\"stylesheet\" href=\"hero.css\"></head><body>\n  <div class=\"imageContent\">\n    <div class=\"logoWrapper\"><span>Logo</span></div>\n    <div class=\"glowEffect\"></div>\n  </div>\n</body></html>\n",
        )
        .unwrap();
        let outcome = execute(&DistillOptions {
            paths: vec![dir.clone()],
            write: true,
            rules: Some(glow_and_radial.clone()),
            json: false,
            ..Default::default()
        })
        .unwrap();
        assert!(outcome.summary.total_edits > 0, "expected cross-file glow-orb edits");
        let new_css = std::fs::read_to_string(&css_path).unwrap();
        let new_html = std::fs::read_to_string(&html_path).unwrap();
        assert!(
            !new_css.contains("glowEffect") && !new_css.contains("@keyframes pulse"),
            "linked hero.css must remove .glowEffect, 5 @media selectors, and @keyframes pulse: {new_css}"
        );
        assert!(
            !new_html.contains("glowEffect"),
            "referencing index.html must delete <div class=\"glowEffect\"></div>: {new_html}"
        );
        assert!(
            new_html.contains("logoWrapper") && new_css.contains(".logoWrapper"),
            "surviving .logoWrapper markup and rules must remain intact"
        );
        let _ = std::fs::remove_dir_all(&dir);

        // 3. Dedicated single-selector `@media` rule + leading/middle/single-line comma selectors:
        let multi_pos_html = r#"<!doctype html><html><head><style>
body { background: #090d16; }
.orb {
  position: absolute;
  width: 300px;
  height: 300px;
  border-radius: 50%;
  background: radial-gradient(circle, rgba(91, 104, 223, 0.4), transparent 70%);
  filter: blur(24px);
}
@media (max-width: 900px) {
  .orb {
    width: 180px;
    height: 180px;
  }
}
@media (max-width: 600px) {
  .orb, .card {
    opacity: 0.8;
  }
  .a,
  .orb,
  .b {
    transform: scale(0.9);
  }
}
</style></head><body><div class="orb"></div><div class="card">hi</div><div class="a">a</div><div class="b">b</div></body></html>"#;
        let (out3, res3) =
            process_source(multi_pos_html, "orb-multi.html", "html", Some(&glow_and_radial));
        assert!(res3.changed && !out3.contains(".orb") && !out3.contains("class=\"orb\""), "orb must be fully removed: {out3}");
        assert!(!out3.contains("@media (max-width: 900px)"), "emptied @media (max-width: 900px) must collapse: {out3}");
        assert!(out3.contains("  .card {\n    opacity: 0.8;"), "leading comma trim must leave .card cleanly: {out3}");
        assert!(out3.contains("  .a,\n  .b {\n    transform: scale(0.9);"), "middle comma trim must leave .a, .b cleanly: {out3}");

        // 4. Refusal / safety guards — MUST STILL SKIP cleanly (zero ghosts):
        // (a) Functional `id` attribute on DOM element.
        let id_orb = five_media_html.replace(
            "<div class=\"glowEffect\"></div>",
            "<div id=\"hero-glow\" class=\"glowEffect\"></div>",
        );
        let (_, r_id) = process_source(&id_orb, "orb-id.html", "html", Some(&glow_and_radial));
        assert!(!r_id.changed, "orb with functional id attribute must skip whole-element removal");

        // (b) Non-utility extra class on DOM element (e.g. `bgElement` + `parallax`).
        let extra_cls_orb = five_media_html.replace(
            "<div class=\"glowEffect\"></div>",
            "<div class=\"bgElement glowEffect parallax\"></div>",
        );
        let (_, r_cls) =
            process_source(&extra_cls_orb, "orb-extra-cls.html", "html", Some(&glow_and_radial));
        assert!(!r_cls.changed, "orb with non-utility extra class must skip whole-element removal");

        // (c) Inline `<script>` referencing class name.
        let script_orb = five_media_html.replace(
            "</body>",
            "<script>document.querySelector('.glowEffect').style.opacity = '0.5';</script></body>",
        );
        let (_, r_js) =
            process_source(&script_orb, "orb-script.html", "html", Some(&glow_and_radial));
        assert!(!r_js.changed, "orb referenced in <script> must skip whole-element removal");

        // (d) Sibling combinator rule `.glowEffect + .title` (deleting div would break layout!).
        let comb_orb = five_media_html.replace(
            "@media (max-width: 380px)",
            ".glowEffect + .logoWrapper { margin-top: 2rem; }\n@media (max-width: 380px)",
        );
        let (_, r_comb) =
            process_source(&comb_orb, "orb-comb.html", "html", Some(&glow_and_radial));
        assert!(!r_comb.changed, "orb used in sibling combinator rule must skip whole-element removal");

        // (e) Non-glow paint in sibling `@media` rule (`border: 1px solid #ccc`).
        let paint_orb = five_media_html.replace(
            "@media (max-width: 380px)",
            "@media (prefers-color-scheme: light) { .glowEffect { border: 1px solid #ccc; } }\n@media (max-width: 380px)",
        );
        let (_, r_paint) =
            process_source(&paint_orb, "orb-paint.html", "html", Some(&glow_and_radial));
        assert!(!r_paint.changed, "orb with non-glow paint in sibling rule must skip whole-element removal");

        // (f) Another linked stylesheet also references `.glowEffect`.
        let dir2 = std::env::temp_dir().join(format!("distill-glow-other-css-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir2);
        let _ = std::fs::create_dir_all(&dir2);
        std::fs::write(dir2.join("hero.css"), five_media_css).unwrap();
        std::fs::write(dir2.join("extra.css"), ".glowEffect { opacity: 0.4; }\n").unwrap();
        std::fs::write(
            dir2.join("index.html"),
            "<!doctype html><html><head><link rel=\"stylesheet\" href=\"hero.css\"><link rel=\"stylesheet\" href=\"extra.css\"></head><body><div class=\"logoWrapper\"></div><div class=\"glowEffect\"></div></body></html>\n",
        )
        .unwrap();
        let outcome2 = execute(&DistillOptions {
            paths: vec![dir2.clone()],
            write: true,
            rules: Some(glow_and_radial.clone()),
            json: false,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            outcome2.summary.total_edits, 0,
            "orb referenced in another linked stylesheet must skip whole-element removal"
        );
        let _ = std::fs::remove_dir_all(&dir2);

        // (g) Greptile PR #1857 P1: unselected rule in sibling `@media` (`box-shadow` when only
        //     `radial-spotlight-glow` is selected) must refuse whole-orb removal.
        let radial_only: HashSet<String> = ["radial-spotlight-glow".to_string()].into_iter().collect();
        let unselected_shadow_html = r#"<!doctype html><html><head><style>
body { background: #070b14; }
.orb {
  position: absolute;
  width: 300px;
  height: 300px;
  border-radius: 50%;
  background: radial-gradient(circle, rgba(56, 189, 248, 0.35), transparent 70%);
  filter: blur(40px);
}
@media (max-width: 768px) {
  .orb {
    box-shadow: 0 0 60px rgba(56, 189, 248, 0.6);
  }
}
</style></head><body><div class="orb"></div></body></html>"#;
        let (_, r_unsel) =
            process_source(unselected_shadow_html, "orb-unsel.html", "html", Some(&radial_only));
        assert!(
            !r_unsel.changed,
            "sibling @media box-shadow must block whole-orb removal when dark-glow is not selected"
        );

        // (h) Greptile PR #1857 P1: non-removable radial artwork in sibling `@media` (rich opaque
        //     multi-stop sphere preserved by `check_rule_radial_glow`) must refuse whole-orb removal.
        let artwork_sibling_html = r#"<!doctype html><html><head><style>
body { background: #070b14; }
.orb {
  position: absolute;
  width: 300px;
  height: 300px;
  border-radius: 50%;
  background: radial-gradient(circle, rgba(56, 189, 248, 0.35), transparent 70%);
  filter: blur(40px);
}
@media (max-width: 768px) {
  .orb {
    background: radial-gradient(circle at 30% 30%, #fde68a 0%, #f59e0b 45%, #78350f 100%);
  }
}
</style></head><body><div class="orb"></div></body></html>"#;
        let (_, r_art) =
            process_source(artwork_sibling_html, "orb-art.html", "html", Some(&glow_and_radial));
        assert!(
            !r_art.changed,
            "rich opaque radial-gradient artwork in sibling @media must block whole-orb removal"
        );

        // (i) Greptile PR #1857 P2: escaped comma in comma-grouped sibling selector (`.card\,wide, .orb`)
        //     must NOT split on `\,` — surviving selector must remain `.card\,wide`.
        let escaped_comma_html = r#"<!doctype html><html><head><style>
body { background: #070b14; }
.orb {
  position: absolute;
  width: 300px;
  height: 300px;
  border-radius: 50%;
  background: radial-gradient(circle, rgba(56, 189, 248, 0.35), transparent 70%);
  filter: blur(40px);
}
@media (max-width: 768px) {
  .card\,wide, .orb {
    width: 200px;
  }
}
</style></head><body><div class="card,wide">hi</div><div class="orb"></div></body></html>"#;
        let (esc_out, r_esc) =
            process_source(escaped_comma_html, "orb-esc.html", "html", Some(&glow_and_radial));
        assert!(r_esc.changed, "orb with escaped-comma sibling should still be cleanly removed");
        assert!(
            esc_out.contains(".card\\,wide {"),
            "escaped comma in surviving selector must stay intact without inserting space: {esc_out}"
        );
        assert!(
            !esc_out.contains(".card\\, wide"),
            "escaped comma must never be split into descendant selector: {esc_out}"
        );

        // (j) Interactive-state refusal: sibling `:hover`/`:focus`/`:active` rule on the orb
        //     or an ancestor (like Case 7 `.s404-char-2:hover .s404-zero-glow`) must refuse removal.
        let hover_orb_html = r#"<!doctype html><html><head><style>
body { background: #070b14; }
.stage { position: relative; }
.zero-glow {
  position: absolute;
  width: 240px;
  height: 240px;
  border-radius: 50%;
  background: radial-gradient(circle, rgba(242, 212, 0, 0.6), transparent 75%);
  filter: blur(28px);
  pointer-events: none;
}
.stage:hover .zero-glow {
  transform: scale(1.4);
  opacity: 1;
}
</style></head><body><div class="stage"><div class="zero-glow"></div><span>0</span></div></body></html>"#;
        let (_, r_hover) =
            process_source(hover_orb_html, "orb-hover.html", "html", Some(&glow_and_radial));
        assert!(
            !r_hover.changed,
            "orb with ancestor :hover interactive sibling rule must refuse whole-element removal"
        );

        // (k) Interactive-state refusal: script-toggled state class on an ancestor (both when
        //     initially present in DOM and toggled via `classList.toggle`, and when absent from
        //     static DOM like `.card.is-dragging .zero-glow` toggled by inline or external JS).
        let script_state_orb_html = r#"<!doctype html><html><head><style>
body { background: #070b14; }
.stage { position: relative; }
.zero-glow {
  position: absolute;
  width: 240px;
  height: 240px;
  border-radius: 50%;
  background: radial-gradient(circle, rgba(242, 212, 0, 0.6), transparent 75%);
  filter: blur(28px);
  pointer-events: none;
}
.stage.is-active .zero-glow {
  transform: scale(1.4);
  opacity: 1;
}
</style></head><body><div class="stage is-active"><div class="zero-glow"></div><span>0</span></div><script>document.querySelector('.stage').classList.toggle('is-active');</script></body></html>"#;
        let (_, r_script_state) = process_source(
            script_state_orb_html,
            "orb-script-state.html",
            "html",
            Some(&glow_and_radial),
        );
        assert!(
            !r_script_state.changed,
            "orb with script-toggled ancestor state class must refuse whole-element removal"
        );

        let dynamic_unmatched_orb_html = r#"<!doctype html><html><head><style>
body { background: #070b14; }
.stage { position: relative; }
.zero-glow {
  position: absolute;
  width: 240px;
  height: 240px;
  border-radius: 50%;
  background: radial-gradient(circle, rgba(242, 212, 0, 0.6), transparent 75%);
  filter: blur(28px);
  pointer-events: none;
}
.stage.is-dragging .zero-glow {
  transform: scale(1.4);
  opacity: 1;
}
</style></head><body><div class="stage"><div class="zero-glow"></div><span>0</span></div></body></html>"#;
        let (_, r_dyn) = process_source(
            dynamic_unmatched_orb_html,
            "orb-dyn-state.html",
            "html",
            Some(&glow_and_radial),
        );
        assert!(
            !r_dyn.changed,
            "orb with runtime-only ancestor state class (.is-dragging) must refuse whole-element removal"
        );
    }

    #[test]
    fn ren_2876_phase1_standalone_css_closed_world_and_safety_guards() {
        let base = std::env::temp_dir().join(format!(
            "impeccable-ren2876-unit-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);

        // 1. CSS Module closed-world: dark-glow, gradient-text, codex-grid-background,
        // and extreme-negative-tracking all fix cleanly; JSX component file stays untouched!
        let mod_dir = base.join("css-module-ok");
        std::fs::create_dir_all(&mod_dir).unwrap();
        let mod_css = mod_dir.join("Hero.module.css");
        let mod_tsx = mod_dir.join("Hero.tsx");
        std::fs::write(
            &mod_css,
            r#".wrap { background: #0b1120; color: #f8fafc; }
.gridBg { position: absolute; inset: 0; pointer-events: none; background-image: linear-gradient(rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.08) 1px, transparent 1px); background-size: 32px 32px; }
.title { font-size: 48px; letter-spacing: -0.09em; background-image: linear-gradient(90deg, #94a3b8, #f8fafc); -webkit-background-clip: text; background-clip: text; color: transparent; }
.card { background: #131c31; border: 1px solid #334155; box-shadow: 0 0 28px rgba(99, 102, 241, 0.6); }
"#,
        )
        .unwrap();
        let tsx_src = r#"import styles from './Hero.module.css';
export function Hero() {
  return (
    <section className={styles.wrap}>
      <div className={styles.gridBg} />
      <h1 className={styles.title}>Ship cleaner interfaces faster</h1>
      <article className={styles.card}><p>Metrics</p></article>
    </section>
  );
}
"#;
        std::fs::write(&mod_tsx, tsx_src).unwrap();

        let run1 = execute(&DistillOptions {
            paths: vec![mod_dir.clone()],
            write: true,
            ..Default::default()
        })
        .expect("execute on css-module-ok");
        assert_eq!(run1.summary.files_changed, 1, "files={:?}", run1.files);
        let after_css = std::fs::read_to_string(&mod_css).unwrap();
        assert!(!after_css.contains("box-shadow:"), "dark-glow must be removed: {after_css}");
        assert!(!after_css.contains("background-clip: text;"), "gradient-text must be removed: {after_css}");
        assert!(after_css.contains("color: #f8fafc;"), "contrast-checked fallback color must be set: {after_css}");
        assert!(after_css.contains("letter-spacing: -0.04em;"), "extreme tracking must be clamped: {after_css}");
        assert!(!after_css.contains("linear-gradient("), "codex-grid-background must be removed: {after_css}");
        // CSS-only v1: JSX file must NOT be mutated across files.
        assert_eq!(std::fs::read_to_string(&mod_tsx).unwrap(), tsx_src);

        // 2. CSS Module dynamic styles[kind] bailout + PascalCase <ThemeCard> unknown-bg guard.
        let dyn_dir = base.join("css-module-dyn");
        std::fs::create_dir_all(&dyn_dir).unwrap();
        let dyn_css = dyn_dir.join("Btn.module.css");
        let dyn_tsx = dyn_dir.join("Btn.tsx");
        std::fs::write(
            &dyn_css,
            ".glow { background: #111827; border: 1px solid #334155; box-shadow: 0 0 24px rgba(99, 102, 241, 0.6); }\n",
        )
        .unwrap();
        std::fs::write(
            &dyn_tsx,
            "import styles from './Btn.module.css';\nexport function Btn({ kind }: { kind: string }) { return <button className={styles[kind]}>Go</button>; }\n",
        )
        .unwrap();
        let run2 = execute(&DistillOptions {
            paths: vec![dyn_dir.clone()],
            write: false,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(run2.summary.files_changed, 0, "dynamic CSS Module must skip safely");

        let comp_dir = base.join("css-module-unknown-comp");
        std::fs::create_dir_all(&comp_dir).unwrap();
        std::fs::write(
            comp_dir.join("Grad.module.css"),
            ".grad { background-image: linear-gradient(90deg, #94a3b8, #f8fafc); -webkit-background-clip: text; background-clip: text; color: transparent; }\n",
        )
        .unwrap();
        std::fs::write(
            comp_dir.join("Grad.tsx"),
            "import styles from './Grad.module.css';\nexport function Grad() { return <ThemeCard><h1 className={styles.grad}>Hi</h1></ThemeCard>; }\n",
        )
        .unwrap();
        let run3 = execute(&DistillOptions {
            paths: vec![comp_dir.clone()],
            write: false,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(run3.summary.files_changed, 0, "gradient-text inside unknown PascalCase component must skip");

        // 3. Global `.css` imported by `.astro`: closed-world `.hero-only` fixes, while
        // open-world `.shared-card` (referenced in `other.hbs`) skips cleanly!
        let astro_dir = base.join("astro-global");
        std::fs::create_dir_all(&astro_dir).unwrap();
        let astro_css = astro_dir.join("home.css");
        std::fs::write(
            &astro_css,
            r#"body { background: #0b1120; color: #f8fafc; }
.hero-only { background: #131c31; border: 1px solid #334155; box-shadow: 0 0 28px rgba(99, 102, 241, 0.6); }
.shared-card { background: #131c31; border: 1px solid #334155; box-shadow: 0 0 28px rgba(99, 102, 241, 0.6); }
"#,
        )
        .unwrap();
        std::fs::write(
            astro_dir.join("index.astro"),
            "---\nimport './home.css';\n---\n<main><section class=\"hero-only\">A</section><section class=\"shared-card\">B</section></main>\n",
        )
        .unwrap();
        std::fs::write(
            astro_dir.join("other.hbs"),
            "<div class=\"shared-card\">Used in Handlebars too</div>\n",
        )
        .unwrap();
        let run4 = execute(&DistillOptions {
            paths: vec![astro_dir.clone()],
            write: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(run4.summary.files_changed, 1);
        let after_astro_css = std::fs::read_to_string(&astro_css).unwrap();
        // `.hero-only` had its glow stripped; `.shared-card` kept its glow!
        let hero_line = after_astro_css.lines().find(|l| l.contains(".hero-only")).unwrap();
        let shared_line = after_astro_css.lines().find(|l| l.contains(".shared-card")).unwrap();
        assert!(!hero_line.contains("box-shadow:"), "closed-world .hero-only should fix: {hero_line}");
        assert!(shared_line.contains("box-shadow:"), "open-world .shared-card must stay untouched: {shared_line}");

        // 4. Multi-theme project (`.dark` in `tokens.css`) skips `gradient-text` on themed root surface,
        // AND cross-file `:hover` glow in another stylesheet reverts base `dark-glow`.
        let theme_dir = base.join("multi-theme-cross-file");
        std::fs::create_dir_all(&theme_dir).unwrap();
        std::fs::write(
            theme_dir.join("tokens.css"),
            ":root { --bg: #0f172a; }\n.dark { --bg: #020617; }\nbody { background: var(--bg); color: #f8fafc; }\n.btn:hover { box-shadow: var(--hover-glow); }\n",
        )
        .unwrap();
        std::fs::write(
            theme_dir.join("page.css"),
            ".themed-grad { background-image: linear-gradient(90deg, #94a3b8, #f8fafc); -webkit-background-clip: text; background-clip: text; color: transparent; }\n.btn { background: #1e293b; border: 1px solid #334155; box-shadow: 0 0 24px rgba(99, 102, 241, 0.6); }\n",
        )
        .unwrap();
        std::fs::write(
            theme_dir.join("index.astro"),
            "---\nimport './tokens.css';\nimport './page.css';\n---\n<main><h1 class=\"themed-grad\">Hello</h1><button class=\"btn\">Go</button></main>\n",
        )
        .unwrap();
        let run5 = execute(&DistillOptions {
            paths: vec![theme_dir.clone()],
            write: false,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            run5.summary.files_changed, 0,
            "multi-theme gradient-text and cross-file :hover dark-glow must both skip safely"
        );

        // 5. Synthesized standalone component with NO explicit ancestor background must NOT
        // assume browser-default white (#ffffff) for `gradient-text` (real-repo catch: code_challenge_and_quiz).
        let no_bg_dir = base.join("css-module-no-explicit-bg");
        std::fs::create_dir_all(&no_bg_dir).unwrap();
        std::fs::write(
            no_bg_dir.join("Page.module.css"),
            ".title { background: linear-gradient(90deg, #ffd700, #532eb2); background-clip: text; -webkit-text-fill-color: transparent; }\n",
        )
        .unwrap();
        std::fs::write(
            no_bg_dir.join("Page.tsx"),
            "import styles from './Page.module.css';\nexport function Page() { return <main><h1 className={styles.title}>Quiz</h1></main>; }\n",
        )
        .unwrap();
        let run6 = execute(&DistillOptions {
            paths: vec![no_bg_dir.clone()],
            write: false,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            run6.summary.files_changed, 0,
            "standalone component without explicit ancestor bg must skip gradient-text"
        );

        // 6. Earlier fallback `background: #4285f4;` clipped to text must be deleted with the gradient
        // (never unmasked into a solid box behind the heading; real-repo catch: fitbit-sleep-vis).
        let fb_html = r#"<!doctype html><html><head><style>
body { background: #ffffff; color: #111111; }
.title { font-weight: bold; background: #4285f4; background: linear-gradient(to right, #d1f01f, #11fdf1); background-clip: text; color: transparent; }
</style></head><body><h1 class="title">Sleep</h1></body></html>"#;
        let grad_only: HashSet<String> = ["gradient-text".to_string()].into_iter().collect();
        let (fb_out, fb_res) = process_source(fb_html, "fallback-bg.html", "html", Some(&grad_only));
        assert!(fb_res.changed, "expected gradient-text rewrite");
        assert!(!fb_out.contains("background: #4285f4;"), "fallback background must not be unmasked: {fb_out}");

        // 7. 3D perspective synthwave floor grid (`transform: perspective(...) rotateX(...)`) skips
        // `codex-grid-background` (real-repo catch: neonav-client-web).
        let persp_html = r#"<!doctype html><html><head><style>
body { background: #090910; }
.floor::after { content: ""; position: absolute; inset: 0; transform: perspective(200px) rotateX(40deg); background-size: 40px 40px; background-image: linear-gradient(to right, #7a04eb 2px, transparent 2px), linear-gradient(to bottom, #7a04eb 2px, transparent 2px); }
</style></head><body><div class="floor"></div></body></html>"#;
        let grid_only: HashSet<String> = ["codex-grid-background".to_string()].into_iter().collect();
        let (p_out, p_res) = process_source(persp_html, "persp.html", "html", Some(&grid_only));
        assert!(!p_res.changed, "3D perspective floor grid must be preserved: {p_out}");

        // 8. Multi-layer `text-shadow` strips companion zero-offset inner chromatic halo (0 0 6px)
        // and leading orphaned inline comment while preserving the dark drop shadow (real-repo catch: bengoEOZZ/portfolio).
        let ts_html = r#"<!doctype html><html><head><style>
body { background: #0b1120; color: #d4af37; }
.label {
  text-shadow:
    0 0 0.75rem rgba(212, 175, 55, 0.8), /* 12px */
    0 0 0.375rem rgba(244, 228, 188, 0.6), /* 6px */
    0 0.125rem 0.25rem rgba(0, 0, 0, 0.8);
}
</style></head><body><span class="label">Vault</span></body></html>"#;
        let glow_only: HashSet<String> = ["dark-glow".to_string()].into_iter().collect();
        let (ts_out, ts_res) = process_source(ts_html, "ts.html", "html", Some(&glow_only));
        assert!(ts_res.changed, "expected text-shadow glow stripped");
        assert!(!ts_out.contains("0.375rem rgba(244"), "companion inner chromatic text-shadow halo must be stripped: {ts_out}");
        assert!(!ts_out.contains("/* 12px */"), "orphaned leading comment must not leak onto kept layer: {ts_out}");
        assert!(ts_out.contains("0 0.125rem 0.25rem rgba(0, 0, 0, 0.8)"), "neutral dark drop shadow must stay: {ts_out}");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ren_2876_phase1_round2_module_keyframes_cotoggled_and_docusaurus_guards() {
        let base = std::env::temp_dir().join(format!(
            "impeccable-ren2876-r2-guards-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);

        // 1. CSS Module orphan `@keyframes` cleanup: `Hero.module.css` repaints `.gradient`
        // AND deletes its now-orphaned `@keyframes gradientShift` even when a sibling CSS Module
        // `Highlights.module.css` defines its own private `@keyframes gradientShift`.
        let kf_dir = base.join("kf-mod");
        std::fs::create_dir_all(&kf_dir).unwrap();
        std::fs::write(
            kf_dir.join("Hero.module.css"),
            r#".hero { background: #ffffff; color: #111827; }
.title { font-size: 3.5rem; font-weight: 700; color: #111827; }
.gradient {
  background: linear-gradient(135deg, #3b82f6 0%, #8b5cf6 50%, #06b6d4 100%);
  -webkit-background-clip: text;
  background-clip: text;
  -webkit-text-fill-color: transparent;
  background-size: 200% 200%;
  animation: gradientShift 3s ease-in-out infinite;
}

@keyframes gradientShift {
  0%, 100% { background-position: 0% 50%; }
  50% { background-position: 100% 50%; }
}
"#,
        )
        .unwrap();
        std::fs::write(
            kf_dir.join("Hero.tsx"),
            r#"import styles from './Hero.module.css';
export function Hero() {
  return <section className={styles.hero}><h1 className={styles.title}>Automate <span className={styles.gradient}>everything</span></h1></section>;
}
"#,
        )
        .unwrap();
        std::fs::write(
            kf_dir.join("Highlights.module.css"),
            r#".hl { animation: gradientShift 5s linear infinite; }
@keyframes gradientShift { 0% { opacity: 0.8; } 100% { opacity: 1; } }
"#,
        )
        .unwrap();
        let kf_res = execute(&DistillOptions {
            paths: vec![kf_dir.clone()],
            write: true,
            rules: Some(["gradient-text".to_string()].into_iter().collect()),
            ..Default::default()
        })
        .unwrap();
        let hero_css = std::fs::read_to_string(kf_dir.join("Hero.module.css")).unwrap();
        assert!(kf_res.summary.files_changed >= 1, "Hero.module.css should repaint: {:?}", kf_res);
        assert!(hero_css.contains("color: #8b5cf6"), ".gradient should repaint to solid accent #8b5cf6: {hero_css}");
        assert!(!hero_css.contains("@keyframes gradientShift"), "module-local orphaned @keyframes gradientShift must be deleted: {hero_css}");

        // 2. JSX conditional state-flag & co-toggled sibling (`isGhostActive` toggles both
        // `ghostGlow` with `@keyframes` glow and `panelInputGhost` static glow -> skip both).
        let ghost_dir = base.join("ghost-mod");
        std::fs::create_dir_all(&ghost_dir).unwrap();
        let ghost_css_orig = r#".wrapper { background: #0d1117; color: #f8fafc; }
.panelCard { border: 1px solid #30363d; }
.ghostGlow { animation: pulse-border-glow 2s ease-in-out infinite; }
.panelInput { background: #161b22; border: 1px solid #30363d; }
.panelInputGhost { border-color: #a855f7; box-shadow: 0 0 18px rgba(168, 85, 247, 0.55); }
@keyframes pulse-border-glow {
  0%, 100% { box-shadow: 0 0 16px rgba(168, 85, 247, 0.5); }
  50% { box-shadow: 0 0 28px rgba(168, 85, 247, 0.85); }
}
"#;
        std::fs::write(ghost_dir.join("DemoWizard.module.css"), ghost_css_orig).unwrap();
        std::fs::write(
            ghost_dir.join("DemoWizard.tsx"),
            r#"import styles from './DemoWizard.module.css';
export function DemoWizard({ isGhostActive }: { isGhostActive: boolean }) {
  return (
    <div className={styles.wrapper}>
      <div className={`${styles.panelCard} ${isGhostActive ? styles.ghostGlow : ''}`}>
        <input className={`${styles.panelInput} ${isGhostActive ? styles.panelInputGhost : ''}`} />
      </div>
    </div>
  );
}
"#,
        )
        .unwrap();
        let ghost_res = execute(&DistillOptions {
            paths: vec![ghost_dir.clone()],
            write: true,
            rules: Some(["dark-glow".to_string()].into_iter().collect()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            ghost_res.summary.files_changed, 0,
            "conditionally toggled state-flag / co-toggled sibling must not be edited: {:?}",
            ghost_res
        );

        // 3. Docusaurus `--ifm-` multi-theme background (`background: var(--ifm-color-background-base, #ffffff)`):
        // must skip rather than hardcode a single-theme hex onto a theme-switching surface.
        let doc_dir = base.join("docusaurus-mod");
        std::fs::create_dir_all(&doc_dir).unwrap();
        std::fs::write(
            doc_dir.join("Hero.module.css"),
            r#".hero { background: var(--ifm-color-background-base, #ffffff); }
.title { font-size: 3.5rem; font-weight: 700; color: var(--ifm-color-text-base); }
.gradient {
  background: linear-gradient(135deg, #3b82f6 0%, #8b5cf6 50%, #06b6d4 100%);
  -webkit-background-clip: text;
  background-clip: text;
  -webkit-text-fill-color: transparent;
}
"#,
        )
        .unwrap();
        std::fs::write(
            doc_dir.join("Hero.tsx"),
            r#"import styles from './Hero.module.css';
export function Hero() {
  return <section className={styles.hero}><h1 className={styles.title}>Docs <span className={styles.gradient}>Portal</span></h1></section>;
}
"#,
        )
        .unwrap();
        let doc_res = execute(&DistillOptions {
            paths: vec![doc_dir.clone()],
            write: true,
            rules: Some(["gradient-text".to_string()].into_iter().collect()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            doc_res.summary.files_changed, 0,
            "Docusaurus --ifm- theme-dependent background must skip gradient-text: {:?}",
            doc_res
        );

        // 4. Literal-color `.dark .surface { background: #111 }` theme override in a sibling
        // stylesheet (no `var(...)`, no `:global(...)`) must skip `gradient-text` (Greptile P1 #2).
        let dark_lit_dir = base.join("dark-literal-override");
        std::fs::create_dir_all(&dark_lit_dir).unwrap();
        std::fs::write(
            dark_lit_dir.join("hero.css"),
            r#".surface { background: #ffffff; }
.title {
  font-size: 48px;
  font-weight: 700;
  background: linear-gradient(135deg, #3b82f6, #8b5cf6);
  -webkit-background-clip: text;
  background-clip: text;
  -webkit-text-fill-color: transparent;
}
"#,
        )
        .unwrap();
        std::fs::write(
            dark_lit_dir.join("theme.css"),
            ".dark .surface { background: #111111; }\n",
        )
        .unwrap();
        std::fs::write(
            dark_lit_dir.join("Hero.tsx"),
            r#"import './hero.css';
import './theme.css';
export function Hero() {
  return <section className="surface"><h1 className="title">Dual Theme</h1></section>;
}
"#,
        )
        .unwrap();
        let dark_lit_res = execute(&DistillOptions {
            paths: vec![dark_lit_dir.clone()],
            write: true,
            rules: Some(["gradient-text".to_string()].into_iter().collect()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            dark_lit_res.summary.files_changed, 0,
            "literal-color .dark .surface override must skip gradient-text: {:?}",
            dark_lit_res
        );

        // 5. Conditional ancestor background (`flag ? styles.day : styles.night`) must NOT
        // combine both branches into one winning surface and rewrite `gradient-text` (Greptile P1).
        let cond_bg_dir = base.join("cond-bg-ternary");
        std::fs::create_dir_all(&cond_bg_dir).unwrap();
        std::fs::write(
            cond_bg_dir.join("Banner.module.css"),
            r#".day { background: #ffffff; }
.night { background: #0f172a; }
.title {
  font-size: 48px;
  font-weight: 700;
  background: linear-gradient(135deg, #3b82f6, #8b5cf6);
  -webkit-background-clip: text;
  background-clip: text;
  -webkit-text-fill-color: transparent;
}
"#,
        )
        .unwrap();
        std::fs::write(
            cond_bg_dir.join("Banner.tsx"),
            r#"import styles from './Banner.module.css';
export function Banner({ flag }: { flag: boolean }) {
  return <section className={flag ? styles.day : styles.night}><h1 className={styles.title}>Switchable</h1></section>;
}
"#,
        )
        .unwrap();
        let cond_bg_res = execute(&DistillOptions {
            paths: vec![cond_bg_dir.clone()],
            write: true,
            rules: Some(["gradient-text".to_string()].into_iter().collect()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            cond_bg_res.summary.files_changed, 0,
            "ternary conditional ancestor background (day vs night) must skip gradient-text: {:?}",
            cond_bg_res
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rendered_tier1_rewrites_source_mapped_css_and_never_mutates_rendered_dir() {
        let base = std::env::temp_dir().join(format!(
            "impeccable-rendered-e2e-astro-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let src_styles = base.join("src").join("styles");
        let dist_dir = base.join("dist");
        let dist_astro = dist_dir.join("_astro");
        std::fs::create_dir_all(&src_styles).unwrap();
        std::fs::create_dir_all(&dist_astro).unwrap();
        std::fs::write(base.join("package.json"), r#"{"name":"rendered-demo"}"#).unwrap();

        let src_css = src_styles.join("home.css");
        let orig_src_css = r#".hero-grid {
  background-image: linear-gradient(to right, rgba(255, 255, 255, 0.06) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255, 255, 255, 0.06) 1px, transparent 1px);
  background-size: 40px 40px;
}

.hero-title {
  font-size: 56px;
  font-weight: 700;
  letter-spacing: -0.12em;
  background: linear-gradient(135deg, #38bdf8, #818cf8);
  -webkit-background-clip: text;
  background-clip: text;
  -webkit-text-fill-color: transparent;
}
"#;
        std::fs::write(&src_css, orig_src_css).unwrap();

        let built_css_path = dist_astro.join("home.bundle.css");
        let built_css = ".hero-grid{background-image:linear-gradient(to right,rgba(255,255,255,.06) 1px,transparent 1px),linear-gradient(to bottom,rgba(255,255,255,.06) 1px,transparent 1px);background-size:40px 40px}\n.hero-title{font-size:56px;font-weight:700;letter-spacing:-0.12em;background:linear-gradient(135deg,#38bdf8,#818cf8);-webkit-background-clip:text;background-clip:text;-webkit-text-fill-color:transparent}\n/*# sourceMappingURL=home.bundle.css.map */\n";
        std::fs::write(&built_css_path, built_css).unwrap();
        // Line 0 col 0 -> src 0 line 0 col 0 (`AAAA`); Line 1 col 0 -> src 0 line 6 col 0 (`AAMA`, delta +6).
        let built_map_path = dist_astro.join("home.bundle.css.map");
        let built_map = r#"{"version":3,"sources":["../../src/styles/home.css"],"mappings":"AAAA;AAMA"}"#;
        std::fs::write(&built_map_path, built_map).unwrap();

        let dist_html_path = dist_dir.join("index.html");
        let dist_html = r#"<!doctype html>
<html>
<head><link rel="stylesheet" href="/_astro/home.bundle.css"></head>
<body style="background:#0b1120;color:#f8fafc">
  <div class="hero-grid"></div>
  <h1 class="hero-title">Observe Faster With Deterministic Precision</h1>
</body>
</html>
"#;
        std::fs::write(&dist_html_path, dist_html).unwrap();

        let outcome = execute(&DistillOptions {
            paths: vec![src_styles.clone()],
            rendered: Some(dist_dir.clone()),
            write: true,
            ..Default::default()
        })
        .unwrap();

        assert_eq!(
            outcome.summary.files_changed, 1,
            "expected source home.css to be rewritten via --rendered source map: {outcome:?}"
        );
        let rewritten = std::fs::read_to_string(&src_css).unwrap();
        assert!(
            !rewritten.contains("background-clip: text"),
            "gradient-text should be fixed:\n{rewritten}"
        );
        assert!(
            !rewritten.contains("letter-spacing: -0.12em"),
            "extreme-negative-tracking should be fixed:\n{rewritten}"
        );
        assert!(
            !rewritten.contains("background-size: 40px 40px"),
            "codex-grid-background should be fixed:\n{rewritten}"
        );

        // Hard invariant: `--write` must NEVER mutate anything inside `--rendered <dir>`.
        assert_eq!(std::fs::read_to_string(&dist_html_path).unwrap(), dist_html);
        assert_eq!(std::fs::read_to_string(&built_css_path).unwrap(), built_css);
        assert_eq!(std::fs::read_to_string(&built_map_path).unwrap(), built_map);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rendered_tier1_refuses_outside_repo_and_symlink_source_maps_e2e() {
        let outer = std::env::temp_dir().join(format!(
            "impeccable-rendered-e2e-security-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&outer);
        let repo = outer.join("repo");
        let src_styles = repo.join("src").join("styles");
        let dist_dir = repo.join("dist");
        std::fs::create_dir_all(&src_styles).unwrap();
        std::fs::create_dir_all(&dist_dir).unwrap();
        std::fs::write(repo.join("package.json"), r#"{"name":"sec-demo"}"#).unwrap();

        // 1. Source map pointing outside repo root (`../../outside.css`).
        let outside_css = outer.join("outside.css");
        std::fs::write(
            &outside_css,
            ".hero-grid {\n  background-image: linear-gradient(to right, rgba(255,255,255,0.06) 1px, transparent 1px), linear-gradient(to bottom, rgba(255,255,255,0.06) 1px, transparent 1px);\n  background-size: 40px 40px;\n}\n",
        )
        .unwrap();
        let src_css = src_styles.join("home.css");
        std::fs::write(
            &src_css,
            ".hero-grid {\n  background-image: linear-gradient(to right, rgba(255,255,255,0.06) 1px, transparent 1px), linear-gradient(to bottom, rgba(255,255,255,0.06) 1px, transparent 1px);\n  background-size: 40px 40px;\n}\n",
        )
        .unwrap();
        std::fs::write(
            dist_dir.join("bundle.css"),
            ".hero-grid{background-image:linear-gradient(to right,rgba(255,255,255,.06) 1px,transparent 1px),linear-gradient(to bottom,rgba(255,255,255,.06) 1px,transparent 1px);background-size:40px 40px}\n/*# sourceMappingURL=bundle.css.map */\n",
        )
        .unwrap();
        std::fs::write(
            dist_dir.join("bundle.css.map"),
            r#"{"version":3,"sources":["../../outside.css"],"mappings":"AAAA"}"#,
        )
        .unwrap();
        std::fs::write(
            dist_dir.join("index.html"),
            r#"<!doctype html><html><head><link rel="stylesheet" href="bundle.css"></head><body><div class="hero-grid"></div></body></html>"#,
        )
        .unwrap();

        let res_outside = execute(&DistillOptions {
            paths: vec![src_styles.clone()],
            rendered: Some(dist_dir.clone()),
            write: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(res_outside.summary.files_changed, 0);
        assert!(
            res_outside.files.iter().any(|f| f
                .skipped
                .iter()
                .any(|s| s.reason.contains("escapes repository root"))),
            "expected outside-repo refusal reason in skip records: {res_outside:?}"
        );

        // 2. Symlinked `.css.map` inside `dist` must be refused cleanly.
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let real_map = dist_dir.join("real.css.map");
            std::fs::write(
                &real_map,
                r#"{"version":3,"sources":["../src/styles/home.css"],"mappings":"AAAA"}"#,
            )
            .unwrap();
            let _ = std::fs::remove_file(dist_dir.join("bundle.css.map"));
            symlink(&real_map, dist_dir.join("bundle.css.map")).unwrap();

            let res_symlink = execute(&DistillOptions {
                paths: vec![src_styles.clone()],
                rendered: Some(dist_dir.clone()),
                write: true,
                ..Default::default()
            })
            .unwrap();
            assert_eq!(res_symlink.summary.files_changed, 0);
            assert!(
                res_symlink.files.iter().any(|f| f
                    .skipped
                    .iter()
                    .any(|s| s.reason.contains("symlink not permitted"))),
                "expected symlink refusal reason in skip records: {res_symlink:?}"
            );
        }

        let _ = std::fs::remove_dir_all(&outer);
    }

    #[test]
    fn rendered_cli_validates_flag_errors() {
        let (mut io, cap) = Io::captured("", std::env::temp_dir(), HashMap::new());
        let code = run_detect_fix(
            &["detect".into(), "--fix".into(), "--rendered".into()],
            &mut io,
        );
        assert_eq!(code, 1);
        let err = String::from_utf8_lossy(&cap.stderr.borrow()).into_owned();
        assert!(err.contains("--rendered requires a directory path"), "stderr: {err}");

        let empty_dir = std::env::temp_dir().join(format!(
            "impeccable-rendered-empty-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&empty_dir);
        std::fs::create_dir_all(&empty_dir).unwrap();
        let (mut io2, cap2) = Io::captured("", empty_dir.clone(), HashMap::new());
        let code2 = run_detect_fix(
            &[
                "detect".into(),
                "--fix".into(),
                format!("--rendered={}", empty_dir.display()),
            ],
            &mut io2,
        );
        assert_eq!(code2, 1);
        let err2 = String::from_utf8_lossy(&cap2.stderr.borrow()).into_owned();
        assert!(err2.contains("contains no .html/.htm files"), "stderr: {err2}");

        // Missing directory exits 1 loudly.
        let missing = empty_dir.join("no-such-dir");
        let (mut io3, cap3) = Io::captured("", empty_dir.clone(), HashMap::new());
        let code3 = run_detect_fix(
            &[
                "detect".into(),
                "--fix".into(),
                "--rendered".into(),
                missing.to_string_lossy().into_owned(),
            ],
            &mut io3,
        );
        assert_eq!(code3, 1);
        let err3 = String::from_utf8_lossy(&cap3.stderr.borrow()).into_owned();
        assert!(err3.contains("cannot access --rendered"), "stderr: {err3}");

        // Non-directory path exits 1 loudly.
        let regular_file = empty_dir.join("file.html");
        std::fs::write(&regular_file, "<html></html>").unwrap();
        let (mut io4, cap4) = Io::captured("", empty_dir.clone(), HashMap::new());
        let code4 = run_detect_fix(
            &[
                "detect".into(),
                "--fix".into(),
                format!("--rendered={}", regular_file.display()),
            ],
            &mut io4,
        );
        assert_eq!(code4, 1);
        let err4 = String::from_utf8_lossy(&cap4.stderr.borrow()).into_owned();
        assert!(err4.contains("not a directory"), "stderr: {err4}");

        let _ = std::fs::remove_dir_all(&empty_dir);
    }

    #[test]
    fn rendered_tier1_write_never_mutates_rendered_dir_even_when_scanning_root() {
        let base = std::env::temp_dir().join(format!(
            "impeccable-rendered-out-dir-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let src_dir = base.join("src");
        // Named `out/` (NOT in `SKIP_DIRS`) so scanning `base` would walk into it unless excluded.
        let out_dir = base.join("out");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&out_dir).unwrap();
        std::fs::write(base.join("package.json"), r#"{"name":"out-guard"}"#).unwrap();

        let src_css = src_dir.join("home.css");
        std::fs::write(
            &src_css,
            ".hero-title {\n  font-size: 56px;\n  letter-spacing: -0.12em;\n}\n",
        )
        .unwrap();
        let out_css = out_dir.join("bundle.css");
        let orig_out_css = ".hero-title{font-size:56px;letter-spacing:-0.12em}\n/*# sourceMappingURL=bundle.css.map */\n";
        std::fs::write(&out_css, orig_out_css).unwrap();
        let out_map = out_dir.join("bundle.css.map");
        let orig_out_map = r#"{"version":3,"sources":["../src/home.css"],"mappings":"AAAA"}"#;
        std::fs::write(&out_map, orig_out_map).unwrap();
        let out_html = out_dir.join("index.html");
        let orig_out_html = r#"<!doctype html><html><head><link rel="stylesheet" href="bundle.css"></head><body><h1 class="hero-title">Observe Faster With Deterministic Precision</h1></body></html>"#;
        std::fs::write(&out_html, orig_out_html).unwrap();

        let outcome = execute(&DistillOptions {
            paths: vec![base.clone()],
            rendered: Some(out_dir.clone()),
            write: true,
            ..Default::default()
        })
        .unwrap();

        assert_eq!(outcome.summary.files_changed, 1);
        assert!(std::fs::read_to_string(&src_css)
            .unwrap()
            .contains("-0.04em"));
        assert_eq!(std::fs::read_to_string(&out_html).unwrap(), orig_out_html);
        assert_eq!(std::fs::read_to_string(&out_css).unwrap(), orig_out_css);
        assert_eq!(std::fs::read_to_string(&out_map).unwrap(), orig_out_map);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rendered_tier1_skips_on_truncation_and_dynamic_class_names() {
        // 1. Truncated rendered directory (> 250 HTML pages) -> skips cleanly with 0 edits.
        let base = std::env::temp_dir().join(format!(
            "impeccable-rendered-trunc-dyn-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let src_dir = base.join("src");
        let dist_dir = base.join("dist");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&dist_dir).unwrap();
        std::fs::write(base.join("package.json"), r#"{"name":"trunc-demo"}"#).unwrap();

        let src_css = src_dir.join("home.css");
        let orig_css = ".hero-title {\n  font-size: 56px;\n  letter-spacing: -0.12em;\n}\n";
        std::fs::write(&src_css, orig_css).unwrap();
        std::fs::write(
            dist_dir.join("bundle.css"),
            ".hero-title{font-size:56px;letter-spacing:-0.12em}\n/*# sourceMappingURL=bundle.css.map */\n",
        )
        .unwrap();
        std::fs::write(
            dist_dir.join("bundle.css.map"),
            r#"{"version":3,"sources":["../src/home.css"],"mappings":"AAAA"}"#,
        )
        .unwrap();
        for i in 0..=rendered::MAX_RENDERED_HTML {
            std::fs::write(
                dist_dir.join(format!("page-{i:03}.html")),
                r#"<!doctype html><html><head><link rel="stylesheet" href="bundle.css"></head><body><h1 class="hero-title">Observe Faster With Deterministic Precision</h1></body></html>"#,
            )
            .unwrap();
        }
        let res_trunc = execute(&DistillOptions {
            paths: vec![src_dir.clone()],
            rendered: Some(dist_dir.clone()),
            write: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(res_trunc.summary.files_changed, 0, "truncated dir must skip: {res_trunc:?}");
        assert_eq!(std::fs::read_to_string(&src_css).unwrap(), orig_css);

        // 2. Non-truncated dir with dynamic JS class toggle -> skips cleanly with 0 edits.
        let dyn_base = base.join("dyn");
        let dyn_src = dyn_base.join("src");
        let dyn_dist = dyn_base.join("dist");
        std::fs::create_dir_all(&dyn_src).unwrap();
        std::fs::create_dir_all(&dyn_dist).unwrap();
        std::fs::write(dyn_base.join("package.json"), r#"{"name":"dyn-demo"}"#).unwrap();
        let dyn_css = dyn_src.join("home.css");
        std::fs::write(&dyn_css, orig_css).unwrap();
        std::fs::write(
            dyn_src.join("app.js"),
            "export function toggle(el) { el.classList.toggle('hero-title'); }\n",
        )
        .unwrap();
        std::fs::write(
            dyn_dist.join("bundle.css"),
            ".hero-title{font-size:56px;letter-spacing:-0.12em}\n/*# sourceMappingURL=bundle.css.map */\n",
        )
        .unwrap();
        std::fs::write(
            dyn_dist.join("bundle.css.map"),
            r#"{"version":3,"sources":["../src/home.css"],"mappings":"AAAA"}"#,
        )
        .unwrap();
        std::fs::write(
            dyn_dist.join("index.html"),
            r#"<!doctype html><html><head><link rel="stylesheet" href="bundle.css"></head><body><h1 class="hero-title">Observe Faster With Deterministic Precision</h1></body></html>"#,
        )
        .unwrap();
        let res_dyn = execute(&DistillOptions {
            paths: vec![dyn_css.clone()],
            rendered: Some(dyn_dist.clone()),
            write: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(res_dyn.summary.files_changed, 0, "dynamic class must skip: {res_dyn:?}");
        assert_eq!(std::fs::read_to_string(&dyn_css).unwrap(), orig_css);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rendered_tier1_fixtures_end_to_end() {
        let fixtures_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/distill-fix/rendered-css");

        // 1. Valid Astro fixture (dry-run): rewrites source CSS cleanly.
        let valid = fixtures_root.join("valid-astro");
        let valid_res = execute(&DistillOptions {
            paths: vec![valid.join("src")],
            rendered: Some(valid.join("dist")),
            write: false,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(valid_res.summary.files_changed, 1, "valid-astro: {valid_res:?}");
        assert!(valid_res.summary.edits_by_rule.contains_key("codex-grid-background"));
        assert!(valid_res.summary.edits_by_rule.contains_key("gradient-text"));
        assert!(valid_res.summary.edits_by_rule.contains_key("extreme-negative-tracking"));

        // 2. Inline base64 source map + scoped Astro selector fixture (dry-run).
        let inline = fixtures_root.join("inline-sourcemap");
        let inline_res = execute(&DistillOptions {
            paths: vec![inline.join("src")],
            rendered: Some(inline.join("dist")),
            write: false,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(inline_res.summary.files_changed, 1, "inline-sourcemap: {inline_res:?}");
        assert!(inline_res.summary.edits_by_rule.contains_key("extreme-negative-tracking"));

        // 3. Outside-repo source map escape fixture: must refuse with 0 edits.
        let outside = fixtures_root.join("outside-repo").join("repo");
        let outside_res = execute(&DistillOptions {
            paths: vec![outside.join("src")],
            rendered: Some(outside.join("dist")),
            write: false,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(outside_res.summary.files_changed, 0, "outside-repo: {outside_res:?}");
        assert!(
            outside_res.files.iter().any(|f| f
                .skipped
                .iter()
                .any(|s| s.reason.contains("escapes repository root"))),
            "expected outside-repo refusal: {outside_res:?}"
        );

        // 4. Preprocessor (.scss) source map target fixture: must skip with 0 edits.
        let preproc = fixtures_root.join("preprocessor-scss");
        let preproc_res = execute(&DistillOptions {
            paths: vec![preproc.join("src")],
            rendered: Some(preproc.join("dist")),
            write: false,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(preproc_res.summary.files_changed, 0, "preprocessor-scss: {preproc_res:?}");
        assert!(
            preproc_res.files.iter().any(|f| f
                .skipped
                .iter()
                .any(|s| s.reason.contains("preprocessor"))),
            "expected preprocessor refusal: {preproc_res:?}"
        );

        // 5. Tier 2 unique fingerprint fixture (no source map, minified built CSS): rewrites cleanly.
        let fp_unique = fixtures_root.join("fingerprint-unique");
        let fp_unique_res = execute(&DistillOptions {
            paths: vec![fp_unique.join("src")],
            rendered: Some(fp_unique.join("dist")),
            write: false,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(fp_unique_res.summary.files_changed, 1, "fingerprint-unique: {fp_unique_res:?}");
        assert!(fp_unique_res.summary.edits_by_rule.contains_key("codex-grid-background"));
        assert!(fp_unique_res.summary.edits_by_rule.contains_key("gradient-text"));
        assert!(fp_unique_res.summary.edits_by_rule.contains_key("extreme-negative-tracking"));

        // 6. Tier 2 ambiguous fingerprint fixture (same rule in src/a.css and src/b.css): skips cleanly.
        let fp_amb = fixtures_root.join("fingerprint-ambiguous");
        let fp_amb_res = execute(&DistillOptions {
            paths: vec![fp_amb.join("src")],
            rendered: Some(fp_amb.join("dist")),
            write: false,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(fp_amb_res.summary.files_changed, 0, "fingerprint-ambiguous: {fp_amb_res:?}");
        assert!(
            fp_amb_res.files.iter().any(|f| f
                .skipped
                .iter()
                .any(|s| s.reason.contains("ambiguous rendered CSS fingerprint"))),
            "expected ambiguous fingerprint skip reason: {fp_amb_res:?}"
        );
    }

    #[test]
    fn rendered_tier2_respects_inline_script_dynamic_class_and_multitheme_guards() {
        let base = std::env::temp_dir().join(format!(
            "impeccable-rendered-t2-guards-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let src_dir = base.join("src");
        let dist_dir = base.join("dist");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&dist_dir).unwrap();
        std::fs::write(base.join("package.json"), r#"{"name":"t2-guards"}"#).unwrap();

        // 1. Dynamic class toggled in an inline `<script>` inside rendered HTML -> skipped!
        let src_css = src_dir.join("home.css");
        let orig_css = ".hero-title {\n  font-size: 56px;\n  letter-spacing: -0.12em;\n}\n";
        std::fs::write(&src_css, orig_css).unwrap();
        std::fs::write(
            dist_dir.join("bundle.css"),
            ".hero-title{font-size:56px;letter-spacing:-.12em}\n",
        )
        .unwrap();
        std::fs::write(
            dist_dir.join("index.html"),
            r#"<!doctype html><html><head><link rel="stylesheet" href="bundle.css"></head><body><h1 class="hero-title">Observe Faster With Deterministic Precision</h1><script>document.querySelector('h1').classList.toggle('hero-title');</script></body></html>"#,
        )
        .unwrap();

        let res_dyn = execute(&DistillOptions {
            paths: vec![src_dir.clone()],
            rendered: Some(dist_dir.clone()),
            write: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(res_dyn.summary.files_changed, 0, "inline script dynamic class must skip: {res_dyn:?}");
        assert_eq!(std::fs::read_to_string(&src_css).unwrap(), orig_css);

        // 2. Multi-theme project CSS (`[data-theme="dark"]`) protects `gradient-text` fallback color!
        let mt_base = base.join("multitheme");
        let mt_src = mt_base.join("src");
        let mt_dist = mt_base.join("dist");
        std::fs::create_dir_all(&mt_src).unwrap();
        std::fs::create_dir_all(&mt_dist).unwrap();
        std::fs::write(mt_base.join("package.json"), r#"{"name":"mt-demo"}"#).unwrap();
        std::fs::write(
            mt_src.join("theme.css"),
            "[data-theme=\"dark\"] body { background: #0f172a; color: #f8fafc; }\n",
        )
        .unwrap();
        let mt_css = mt_src.join("hero.css");
        let mt_orig = ".hero-grad {\n  font-size: 56px;\n  background: linear-gradient(135deg, #38bdf8, #818cf8);\n  -webkit-background-clip: text;\n  background-clip: text;\n  -webkit-text-fill-color: transparent;\n}\n";
        std::fs::write(&mt_css, mt_orig).unwrap();
        std::fs::write(
            mt_dist.join("hero.min.css"),
            ".hero-grad{font-size:56px;background:linear-gradient(135deg,#38bdf8,#818cf8);-webkit-background-clip:text;background-clip:text;-webkit-text-fill-color:transparent}\n",
        )
        .unwrap();
        std::fs::write(
            mt_dist.join("index.html"),
            r#"<!doctype html><html><head><link rel="stylesheet" href="hero.min.css"></head><body style="background:#0f172a;color:#f8fafc"><h1 class="hero-grad">Observe Faster With Deterministic Precision</h1></body></html>"#,
        )
        .unwrap();

        let res_mt = execute(&DistillOptions {
            paths: vec![mt_css.clone()],
            rendered: Some(mt_dist.clone()),
            write: true,
            ..Default::default()
        })
        .unwrap();
        // Multi-theme guard forbids hardcoding a single-theme hex color fallback for gradient-text.
        let mt_after = std::fs::read_to_string(&mt_css).unwrap();
        assert!(
            !mt_after.contains("color: #"),
            "multi-theme guard must not hardcode single-theme hex fallback on gradient-text: {res_mt:?}\n{mt_after}"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rendered_preserves_media_print_isolation_and_dynamic_css_module_bailout() {
        let base = std::env::temp_dir().join(format!(
            "impeccable-rendered-media-mod-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);

        // 1. Print-only stylesheet (`media="print"`) must NOT apply to screen or be rewritten.
        let pr_base = base.join("print-only");
        let pr_src = pr_base.join("src");
        let pr_dist = pr_base.join("dist");
        std::fs::create_dir_all(&pr_src).unwrap();
        std::fs::create_dir_all(&pr_dist).unwrap();
        std::fs::write(pr_base.join("package.json"), r#"{"name":"print-demo"}"#).unwrap();
        let pr_css = pr_src.join("print.css");
        let pr_orig = ".hero-title {\n  font-size: 56px;\n  letter-spacing: -0.12em;\n}\n";
        std::fs::write(&pr_css, pr_orig).unwrap();
        std::fs::write(
            pr_dist.join("print.css"),
            ".hero-title{font-size:56px;letter-spacing:-.12em}\n/*# sourceMappingURL=print.css.map */\n",
        )
        .unwrap();
        std::fs::write(
            pr_dist.join("print.css.map"),
            r#"{"version":3,"sources":["../src/print.css"],"mappings":"AAAA"}"#,
        )
        .unwrap();
        std::fs::write(
            pr_dist.join("index.html"),
            r#"<!doctype html><html><head><link rel="stylesheet" media="print" href="print.css"></head><body><h1 class="hero-title">Observe Faster With Deterministic Precision</h1></body></html>"#,
        )
        .unwrap();

        let res_print = execute(&DistillOptions {
            paths: vec![pr_src.clone()],
            rendered: Some(pr_dist.clone()),
            write: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            res_print.summary.files_changed, 0,
            "media=print stylesheet must not match screen DOM or rewrite: {res_print:?}"
        );
        assert_eq!(std::fs::read_to_string(&pr_css).unwrap(), pr_orig);

        // 2. Dynamic CSS Module lookup (`styles[variant]`) keeps its Phase 1 bailout under --rendered.
        let dm_base = base.join("dyn-module");
        let dm_src = dm_base.join("src");
        let dm_dist = dm_base.join("dist");
        std::fs::create_dir_all(&dm_src).unwrap();
        std::fs::create_dir_all(&dm_dist).unwrap();
        std::fs::write(dm_base.join("package.json"), r#"{"name":"dm-demo"}"#).unwrap();
        let dm_css = dm_src.join("Card.module.css");
        let dm_orig = ".glow {\n  box-shadow: 0 0 28px rgba(56, 189, 248, 0.55);\n}\n";
        std::fs::write(&dm_css, dm_orig).unwrap();
        std::fs::write(
            dm_src.join("Card.tsx"),
            "import styles from './Card.module.css';\nexport function Card({ variant }: { variant: string }) {\n  return <div className={styles[variant]}>Hello</div>;\n}\n",
        )
        .unwrap();
        std::fs::write(
            dm_dist.join("bundle.css"),
            ".Card_glow__x1{box-shadow:0 0 28px rgba(56,189,248,.55)}\n/*# sourceMappingURL=bundle.css.map */\n",
        )
        .unwrap();
        std::fs::write(
            dm_dist.join("bundle.css.map"),
            r#"{"version":3,"sources":["../src/Card.module.css"],"mappings":"AAAA"}"#,
        )
        .unwrap();
        std::fs::write(
            dm_dist.join("index.html"),
            r#"<!doctype html><html><head><link rel="stylesheet" href="bundle.css"></head><body style="background:#0f172a"><div class="Card_glow__x1">Hello</div></body></html>"#,
        )
        .unwrap();

        let res_dm = execute(&DistillOptions {
            paths: vec![dm_src.clone()],
            rendered: Some(dm_dist.clone()),
            write: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            res_dm.summary.files_changed, 0,
            "dynamic CSS Module lookup must keep Phase 1 bailout under --rendered: {res_dm:?}"
        );
        assert_eq!(std::fs::read_to_string(&dm_css).unwrap(), dm_orig);

        let _ = std::fs::remove_dir_all(&base);
    }
}
