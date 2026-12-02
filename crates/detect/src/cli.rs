//! Port of `cli/engine/cli/main.mjs`: `detectCli()`, the text formatter, and
//! stdin dispatch.

use std::collections::{BTreeSet, HashMap};
use std::io::Write;

use impeccable_common::Io;
use impeccable_core::findings::Finding;
use impeccable_core::registry::{all_antipatterns, filter_by_scopes, rule_scopes};
use serde_json::Value;

use crate::config::{
    filter_detection_findings, find_config_root, normalize_ignore_rule, read_detection_config,
    should_ignore_detection_file, DetectionConfig, ExtensionEntry,
};
use crate::design_system::{load_design_system_for_target, DesignSystemCache};
use crate::detect_text::{detect_text, ext_from_file_path, TextOptions};
use crate::project_tokens::{may_need_tokens, ProjectTokens};
use crate::engines::{EngineError, Engines, ScanOptions};
use crate::file_system::{
    build_import_graph_reporting, detect_framework_config, is_port_listening, uses_html_engine,
    walk_dir_reporting_with_exts,
};
use crate::github_annotations::{
    format_github_annotations, is_advisory, GITHUB_JSON_CONFLICT, GITHUB_LIST_RULES_CONFLICT,
};
use crate::gitlab::{
    format_gitlab, GITLAB_GITHUB_CONFLICT, GITLAB_JSON_CONFLICT, GITLAB_LIST_RULES_CONFLICT,
    GITLAB_SARIF_CONFLICT,
};
use crate::jsp;
use crate::list_rules::{
    collect_catalog_rules, format_list_rules_ids, format_list_rules_json, format_list_rules_text,
    LIST_RULES_SCAN_ERROR,
};
use crate::sarif::{
    format_sarif, SARIF_GITHUB_CONFLICT, SARIF_JSON_CONFLICT, SARIF_LIST_RULES_CONFLICT,
};
use crate::unused_ignores::{
    merge_unused_ignores, partition_unused_ignores, ScanEngine, NEEDS_INLINE_IGNORES,
};
use crate::util::{exists, re, D};

pub const USAGE: &str = "Usage: impeccable detect [options] [file-or-dir-or-url...]

Scan files or URLs for UI anti-patterns and design quality issues.

Options:
  --json              Output results as JSON
  --changed[=<ref>]   Scan the UI files git reports as changed under the
                      current directory: modified or staged tracked files
                      and untracked files git does not ignore. With a ref
                      (--changed=origin/main, or --changed origin/main),
                      scan files changed since that ref's merge base with
                      HEAD, including commits on this branch. Takes no
                      targets
  --quiet             In text mode, only print the final findings count
  --github            Write GitHub Actions annotations for each
                      finding. Not with --json, --sarif, --gitlab or --list-rules
  --sarif             Write a SARIF 2.1.0 log for code scanning.
                      Not with --json, --github, --gitlab or --list-rules
  --gitlab            Write a GitLab Code Quality report.
                      Not with --json, --github, --sarif or --list-rules
  --list-rules        Print the detector rule catalog and exit. --json
                      for JSON, --quiet for ids only. Takes no targets
  --scope <name>      Only report rules in the given design domain
                      (type, layout). Comma-separated.
  --viewport <WxH>    Browser viewport for URL scans (default 1280x800),
                      e.g. --viewport 390x844 for a mobile-width pass
  --element <sel>     Measure one rendered element on a URL (or --cdp page):
                      text contrast runs, target size of the element and its
                      interactive children, and :focus-visible / :focus
                      indicators. Takes one URL (or local HTML file) or --cdp
  --no-config         Do not apply project config, detector ignores, inline
                      ignore comments, or DESIGN.md
  --no-inline-ignores Do not honor in-file impeccable-disable* ignore comments
  --report-unused-ignores
                      Report inline ignore comments that waived no
                      finding. Not with --no-inline-ignores or
                      --no-config
  --no-design-system  Do not load local DESIGN.md / .impeccable/design.json context
  --no-advisory       Suppress advisory findings entirely (e.g. em-dash overuse)
  --no-consent-hiding URL scans: keep known consent managers' banners
                      (OneTrust, Cookiebot, ...) on the page instead of hiding
                      them before the scan
  --no-overlay-hiding URL scans: keep product tours (driver.js) and
                      preloaders still covering the page instead of hiding
                      them before the scan
  --cdp <port|url>    Scan a page of a running Chromium-based desktop app
                      (Electron, NW.js, CEF, WebView2) through its local
                      DevTools port instead of loading a URL. The page is
                      scanned as shown and left as found: never navigated,
                      resized or closed. Takes no file or URL targets
  --target <text>     With --cdp: pick the page whose URL or title contains
                      this text when the app has more than one
  --before            Record the wiring of each local .html file (links,
                      forms, fields, buttons, handlers, ids, test hooks,
                      scripts, label targets) under .impeccable/wiring/
  --kept              Compare each local .html file with its --before
                      inventory: exit 1 when wiring went missing, 2 when
                      a file has no inventory. New items are listed
  --fix               Show a unified diff of deterministic fixes for reported
                      findings without modifying files (local paths only)
  --write             With --fix: apply the fixes to disk in place
  --rule <id>         With --fix: restrict fixes to one or more rule ids
                      (repeatable or comma-separated)
  --help              Show this help message

Advisory findings:
  Some rules are advisory: detected and listed in a separate section, but never
  counted as failures and never changing the exit code. They stay out of the
  failure count so they never block automation. --no-advisory hides them.

Output streams:
  Human-readable findings go to stderr so stdout stays available for structured
  output. Use --json for JSON on stdout, or redirect text with 2> findings.txt.
  --github writes Actions annotations to stdout (no human findings).
  --sarif writes a SARIF 2.1.0 log to stdout (no human findings). A clean
  scan still writes one, so code scanning can close alerts.
  --gitlab writes a GitLab Code Quality report to stdout (no human findings).
  A clean scan still writes [], so a merge request can resolve old findings.
  --list-rules writes the catalog to stdout (no scan).
  --fix writes unified diffs (or JSON with --json) to stdout and the fix
  summary to stderr.

Exit status:
  0  Scan completed with no primary findings (advisories may still be listed)
  1  At least one requested target could not be scanned
  2  Scan completed with primary findings
  Operational failure takes precedence when a multi-target scan is partial.
  --changed outside a git work tree exits 1 with an error and scans nothing.
  --changed=<ref> exits 1 and scans nothing when the ref is unknown or has
  no merge base (a shallow clone). The error names the ref.
  --kept: 0 wiring kept, 1 a wiring item is missing, 2 a file could not be
  compared (no --before inventory); 2 takes precedence. --before: 0 saved,
  1 a file could not be recorded.
  --fix: 0 completed, 1 invalid arguments or target could not be read/written.

Fix mode:
  --fix rewrites only findings detect itself reports, on the same paths and
  with the same config, scope, and inline ignores. Default rules:
  codex-grid-background, dark-glow, extreme-negative-tracking, gradient-text,
  radial-halo, radial-spotlight-glow.

Project config:
  Respects .impeccable/config.json and .impeccable/config.local.json detector
  settings: detector.ignoreRules, detector.ignoreFiles, detector.ignoreValues,
  and detector.designSystem.enabled.

Inline ignores:
  In-file comments waive a finding where it lives and travel with the file:
    <!-- impeccable-disable overused-font -- exported brand doc -->
    .brand { font-family: Inter } /* impeccable-disable-line overused-font */
    // impeccable-disable-next-line bounce-easing: intentional bounce
  impeccable-disable applies to the whole file; -line / -next-line are scoped.
  List one or more rule ids (comma-separated), or omit them / use * for all.
  --report-unused-ignores lists each rule in those comments that waived
  nothing, as a warning (unused-ignore) on the same findings stream. A *
  waiver is listed only when it waived no finding at all. Advisory findings
  count as a use. URL and --cdp scans have no source text and report none.

Detection modes:
  HTML files     Static HTML/CSS analysis (default, catches linked CSS)
  Non-HTML files Regex pattern matching (CSS, JSX, TSX, etc.)
  URLs           Puppeteer full browser rendering (auto-detected;
                 http(s):// and file:// URLs; accessible linked CSS included)
  Running apps   --cdp: a page of a Chromium-based app, attached through its
                 DevTools port and scanned like a URL

Examples:
  impeccable detect src/
  impeccable detect index.html
  impeccable detect https://example.com
  impeccable detect --element \".hero button\" --viewport 1280x800 --json http://localhost:5173
  impeccable detect --cdp 9222 --target \"My App\" --json
  impeccable detect --json .
  impeccable detect --json --changed
  impeccable detect --github --changed=origin/main
  impeccable detect --github src/
  impeccable detect --sarif src/
  impeccable detect --gitlab src/
  impeccable detect --list-rules
  impeccable detect --report-unused-ignores src/
  impeccable detect --no-config src/
  impeccable detect --before index.html
  impeccable detect --kept index.html
  impeccable detect --fix src/
  impeccable detect --fix --write src/
  impeccable detect --fix --rule codex-grid-background src/
";

/// Remove every `--name <value>` / `--name=<value>` from `args`. `None` when
/// the flag is absent, `Some(None)` when it has no value (the end of the
/// arguments, or another `--` flag next), else the last value given.
fn take_value_flag(args: &mut Vec<String>, name: &str) -> Option<Option<String>> {
    let inline_prefix = format!("{name}=");
    let mut found: Option<Option<String>> = None;
    let mut i = 0;
    while i < args.len() {
        if let Some(v) = args[i].strip_prefix(&inline_prefix) {
            found = Some(Some(v.to_string()).filter(|v| !v.is_empty()));
            args.remove(i);
            continue;
        }
        if args[i] != name {
            i += 1;
            continue;
        }
        args.remove(i);
        match args.get(i) {
            Some(v) if !v.starts_with("--") => found = Some(Some(args.remove(i))),
            _ => found = Some(None),
        }
    }
    found
}

/// `--changed` / `--changed=<ref>` / `--changed <ref>`. `None` when the flag
/// is absent, `Some(None)` for a bare `--changed`, `Some(Some(ref))` when a
/// base was given. The flag and its ref are removed so a ref is never a
/// target. A following argument is a ref only when it does not start with
/// `--` and resolves to a commit, so `--changed src` still treats `src` as
/// a target. An empty ref (`--changed=` or `--changed ""`, an unset
/// `$BASE_REF`) is kept as `Some(Some(""))` so the caller can reject it
/// instead of quietly scanning only the work tree. The last occurrence wins.
fn take_changed_flag(args: &mut Vec<String>, cwd: &str) -> Option<Option<String>> {
    let mut found: Option<Option<String>> = None;
    let mut i = 0;
    while i < args.len() {
        if let Some(v) = args[i].strip_prefix("--changed=") {
            found = Some(Some(v.to_string()));
            args.remove(i);
            continue;
        }
        if args[i] != "--changed" {
            i += 1;
            continue;
        }
        args.remove(i);
        match args.get(i).map(String::as_str) {
            Some(v)
                if v.is_empty()
                    || (!v.starts_with("--") && crate::changed::resolves_to_commit(cwd, v)) =>
            {
                found = Some(Some(args.remove(i)));
            }
            _ => found = Some(None),
        }
    }
    found
}

/// The summary line. `--report-unused-ignores` findings are counted on
/// their own: a stale waiver is not an anti-pattern, and a run whose only
/// findings are stale waivers should not read as one that found
/// anti-patterns. With none, this is the usual line, byte for byte.
fn format_finding_summary(count: usize, unused: usize) -> String {
    let unused = unused.min(count);
    let antipatterns = count - unused;
    let ap = format!(
        "{antipatterns} anti-pattern{}",
        if antipatterns == 1 { "" } else { "s" }
    );
    if unused == 0 {
        return format!("{ap} found.");
    }
    let ui = format!(
        "{unused} unused inline ignore{}",
        if unused == 1 { "" } else { "s" }
    );
    if antipatterns == 0 {
        format!("{ui} found.")
    } else {
        format!("{ap} and {ui} found.")
    }
}

fn count_unused_ignores(findings: &[&Finding]) -> usize {
    findings
        .iter()
        .filter(|f| f.antipattern == crate::unused_ignores::UNUSED_IGNORE_ID)
        .count()
}

/// JS: main.mjs#expandJoinedUrlTargets
///
/// Some agent runners hand a shell-ready URL list to the process as one argv
/// value. A browser accepts the spaces as part of one encoded URL, producing a
/// plausible scan attributed to a bogus joined path. Expand only when every
/// whitespace-delimited token is independently a URL, preserving ordinary
/// filesystem paths that contain spaces.
fn expand_joined_url_targets(targets: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(targets.len());
    for target in targets {
        if !WHITESPACE_RE.is_match(&target) {
            out.push(target);
            continue;
        }
        let parts: Vec<&str> = WS_RUN_RE
            .split(impeccable_core::js::trim(&target))
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() > 1 && parts.iter().all(|p| URL_RE.is_match(p)) {
            out.extend(parts.into_iter().map(str::to_string));
        } else {
            out.push(target);
        }
    }
    out
}

fn partition_advisory(findings: &[Finding]) -> (Vec<&Finding>, Vec<&Finding>) {
    let mut primary = Vec::new();
    let mut advisory = Vec::new();
    for f in findings {
        if is_advisory(f) {
            advisory.push(f);
        } else {
            primary.push(f);
        }
    }
    (primary, advisory)
}

/// JS `dim(text)`: ANSI dim only when stderr is a TTY.
fn dim(text: &str, stderr_tty: bool) -> String {
    if stderr_tty {
        format!("\x1b[2m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

fn imported_by(f: &Finding) -> Vec<String> {
    match f.extras.get("importedBy") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .collect(),
        _ => vec![],
    }
}

fn format_findings_body(findings: &[&Finding]) -> Vec<String> {
    let mut grouped: Vec<(String, Vec<&Finding>)> = Vec::new();
    for f in findings {
        if let Some(slot) = grouped.iter_mut().find(|(k, _)| *k == f.file) {
            slot.1.push(f);
        } else {
            grouped.push((f.file.clone(), vec![f]));
        }
    }
    let mut out = Vec::new();
    for (file, items) in grouped {
        let importers = imported_by(items[0]);
        let import_note = if importers.is_empty() {
            String::new()
        } else {
            format!(" (imported by {})", importers.join(", "))
        };
        out.push(format!("\n{file}{import_note}"));
        for item in items {
            let line = if item.line != 0.0 && !item.line.is_nan() {
                format!(
                    "line {}: ",
                    impeccable_core::js::number_to_string(item.line)
                )
            } else {
                String::new()
            };
            out.push(format!("  {line}[{}] {}", item.antipattern, item.snippet));
            out.push(format!("    → {}", item.description));
        }
    }
    out
}

fn format_advisory_section(advisory: &[&Finding], stderr_tty: bool) -> String {
    if advisory.is_empty() {
        return String::new();
    }
    let mut lines = vec![format!(
        "\n{}",
        dim("── Advisory (not counted as failures) ──", stderr_tty)
    )];
    for line in format_findings_body(advisory) {
        lines.push(dim(&line, stderr_tty));
    }
    lines.push(dim(
        &format!(
            "\n{} advisory note{}. Suppress with --no-advisory.",
            advisory.len(),
            if advisory.len() == 1 { "" } else { "s" }
        ),
        stderr_tty,
    ));
    lines.join("\n")
}

/// JS: main.mjs#formatFindings
pub fn format_findings(findings: &[Finding], json_mode: bool, stderr_tty: bool) -> String {
    if json_mode {
        return serde_json::to_string_pretty(findings).unwrap_or_else(|_| "[]".into());
    }
    let (primary, advisory) = partition_advisory(findings);
    let mut out = format_findings_body(&primary);
    out.push(format!(
        "\n{}",
        format_finding_summary(primary.len(), count_unused_ignores(&primary))
    ));
    let section = format_advisory_section(&advisory, stderr_tty);
    if !section.is_empty() {
        out.push(section);
    }
    out.join("\n")
}

/// The reasons `detectCli` stops before scanning: an exit code the router
/// returns as-is.
struct Exit(i32);

struct Ctx<'a> {
    io: &'a mut Io,
    engines: &'a Engines<'a>,
    cwd: String,
    home: String,
    config: DetectionConfig,
    config_enabled: bool,
    no_design_system: bool,
    scopes: Vec<String>,
    config_cache: HashMap<String, DetectionConfig>,
    json_mode: bool,
    quiet_mode: bool,
    github_mode: bool,
    sarif_mode: bool,
    gitlab_mode: bool,
    base: ScanOptions,
    cache: DesignSystemCache,
    stdin_tty: bool,
    /// JS `hadOperationalFailure`: at least one requested target could not be
    /// scanned, which forces exit 1 (#711).
    had_operational_failure: bool,
    /// Local files that went to the regex engine instead of the static HTML
    /// engine, so the run can say its findings are an undercount (#884).
    regex_only_files: usize,
    /// Local files the engines read.
    files_scanned: usize,
    /// Of those, the UI files (markup, styles, components) and the ones the
    /// static HTML engine read, for foundations.
    ui_files_scanned: usize,
    html_files_scanned: usize,
    regex_component_files: usize,
    /// Their extensions, lowercased and sorted, for the note.
    regex_only_exts: BTreeSet<String>,
    /// Each scanned directory's framework dev-server port, deduplicated, so
    /// the note can spell the URL scan that runs every rule.
    dev_server_ports: BTreeSet<u32>,
    /// One line per design system that switched a check off for a scanned
    /// target (a DESIGN.md that declares a purple), and per URL scan note (a
    /// consent banner the engine hid), in first-seen order.
    design_notes: Vec<String>,
    /// `--report-unused-ignores`: engines returned raw findings, and this
    /// run appends a warning for each waiver that matched nothing.
    report_unused_ignores: bool,
    /// Custom properties per project, read once for the stripe colours a
    /// component takes from a token sheet elsewhere.
    tokens: ProjectTokens,
}

impl<'a> Ctx<'a> {
    /// JS: main.mjs#reportLocalScanFailure
    fn report_local_scan_failure(&mut self, target: &str, message: &str) {
        self.had_operational_failure = true;
        self.io.err(&format!("Error: cannot scan {target}: {message}\n"));
    }

    fn config_for_file(&mut self, local_path: &str) -> (String, DetectionConfig) {
        if !self.config_enabled {
            return (self.cwd.clone(), DetectionConfig::raw());
        }
        let root = find_config_root(local_path, &self.cwd, &self.home);
        if root == self.cwd {
            return (root, self.config.clone());
        }
        let cfg = self
            .config_cache
            .entry(root.clone())
            .or_insert_with(|| read_detection_config(&root))
            .clone();
        (root, cfg)
    }

    fn filter_findings_for_config(
        &self,
        findings: Vec<Finding>,
        config: &DetectionConfig,
    ) -> Vec<Finding> {
        if self.report_unused_ignores {
            let (rest, unused) = partition_unused_ignores(findings);
            let mut filtered = filter_detection_findings(rest, config);
            filtered.extend(unused);
            filtered
        } else {
            filter_detection_findings(findings, config)
        }
    }

    fn scan_options_for_config(
        &mut self,
        local_path: Option<&str>,
        cfg_root: &str,
        cfg: &DetectionConfig,
    ) -> ScanOptions {
        let mut opts = self.base.clone();
        if cfg_root != self.cwd {
            opts.unreported_rules = unreported_rules(&cfg.ignore_rules, &self.scopes);
            let root = cfg_root.to_string();
            let config = cfg.clone();
            opts.ignored_linked_stylesheet = Some(std::rc::Rc::new(move |path: &str| {
                should_ignore_detection_file(path, &root, &config)
            }));
        }
        let ds_enabled =
            self.config_enabled && !self.no_design_system && cfg.design_system_not_disabled();
        let (Some(local_path), true) = (local_path, ds_enabled) else {
            return opts;
        };
        if let Some(ds) = load_design_system_for_target(
            local_path,
            Some(&mut self.cache),
            &self.cwd,
            &self.home,
        ) {
            opts.design_system = Some(ds);
        }
        opts
    }

    fn scan_options_for(&mut self, local_path: Option<&str>) -> ScanOptions {
        let (cfg_root, cfg) = match local_path {
            Some(p) => self.config_for_file(p),
            None => (self.cwd.clone(), self.config.clone()),
        };
        self.scan_options_for_config(local_path, &cfg_root, &cfg)
    }

    /// Record the note a design system owes for a target once its scan has
    /// run: a scan that failed switched nothing off.
    fn note_scanned(&mut self, options: &ScanOptions) {
        let Some(ds) = options.design_system.as_deref() else { return };
        if let Some(note) = crate::design_system::declared_purple_note(ds) {
            if !self.design_notes.contains(&note) {
                self.design_notes.push(note);
            }
        }
    }

    /// The file's findings, plus the source text when the regex path read
    /// it (`None` for the HTML engine, which reads the file itself).
    fn detect_local_file(
        &mut self,
        file_path: &str,
        options: &ScanOptions,
        extensions: &[ExtensionEntry],
    ) -> Result<(Vec<Finding>, Option<String>), EngineError> {
        if uses_html_engine(file_path, extensions) {
            return self
                .engines
                .html
                .detect_html(file_path, options, &mut *self.io.stderr)
                .map(|findings| (findings, None));
        }
        let content = match std::fs::read_to_string(file_path) {
            Ok(c) => c,
            Err(e) => {
                // JS `fs.readFileSync` throws with Node's errno message.
                return Err(EngineError::new(match e.kind() {
                    std::io::ErrorKind::PermissionDenied => {
                        format!("EACCES: permission denied, open '{file_path}'")
                    }
                    std::io::ErrorKind::InvalidData => e.to_string(),
                    _ => format!("ENOENT: no such file or directory, open '{file_path}'"),
                }));
            }
        };
        self.regex_only_files += 1;
        self.regex_only_exts.insert(ext_from_file_path(file_path));
        let tokens = may_need_tokens(&content).then(|| self.tokens.for_file(file_path));
        let findings = detect_text(
            &content,
            file_path,
            &TextOptions {
                profile: options.profile.as_deref(),
                design_system: options.design_system.as_deref(),
                inline_ignores: options.inline_ignores,
                rule_pack: options.rule_pack,
                tokens: tokens.as_deref(),
            },
        );
        Ok((findings, Some(content)))
    }

    /// [`detect_local_file`], then (only under `--report-unused-ignores`)
    /// re-apply the file's waivers and append one finding per rule that
    /// waived nothing. The flag-off path returns the engine findings as-is.
    fn scan_local_file(
        &mut self,
        file_path: &str,
        options: &ScanOptions,
        extensions: &[ExtensionEntry],
    ) -> Result<Vec<Finding>, EngineError> {
        let (findings, source) = self.detect_local_file(file_path, options, extensions)?;
        if !self.report_unused_ignores {
            return Ok(findings);
        }
        // The regex path hands back the text it scanned. The HTML engine
        // reads the file itself, so read it once more with the same decode as
        // its `read_source` (`String::from_utf8_lossy`): `read_to_string`
        // fails on a non-UTF-8 file that engine still scanned, and returning
        // those raw findings would leak every waiver (and report no
        // unused-ignore). A real IO failure is a scan error, same as the
        // first read, so the run says so instead of publishing ignores-off
        // findings.
        let source_was_regex = source.is_some();
        let content = match source {
            Some(content) => content,
            None => match std::fs::read(file_path) {
                Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Err(err) => return Err(EngineError::new(node_scan_error(file_path, &err))),
            },
        };
        // The regex path is the one that handed back its text.
        let engine = if source_was_regex {
            ScanEngine::regex_for(&content, file_path)
        } else {
            ScanEngine::Html
        };
        Ok(merge_unused_ignores(
            file_path,
            findings,
            &content,
            engine,
            options.design_system.as_deref(),
        ))
    }

    fn handle_stdin(&mut self) -> Result<Vec<Finding>, EngineError> {
        let input = self.io.stdin().to_string();
        if let Ok(parsed) = serde_json::from_str::<Value>(&input) {
            let fp = parsed
                .get("tool_input")
                .and_then(|t| t.get("file_path"))
                .and_then(|f| f.as_str())
                .map(|s| s.to_string());
            if let Some(fp) = fp {
                if !fp.is_empty() && exists(&fp) {
                    let (cfg_root, cfg) = self.config_for_file(&fp);
                    if should_ignore_detection_file(&fp, &cfg_root, &cfg) {
                        return Ok(Vec::new());
                    }
                    let opts = self.scan_options_for_config(Some(&fp), &cfg_root, &cfg);
                    let found = self.scan_local_file(&fp, &opts, &cfg.extensions)?;
                    self.note_scanned(&opts);
                    return Ok(self.filter_findings_for_config(found, &cfg));
                }
            }
        }
        let opts = self.scan_options_for(None);
        let found = detect_text(
            &input,
            "<stdin>",
            &TextOptions {
                profile: opts.profile.as_deref(),
                design_system: opts.design_system.as_deref(),
                inline_ignores: opts.inline_ignores,
                rule_pack: opts.rule_pack,
                tokens: None,
            },
        );
        let found = if self.report_unused_ignores {
            merge_unused_ignores(
                "<stdin>",
                found,
                &input,
                ScanEngine::regex_for(&input, "<stdin>"),
                opts.design_system.as_deref(),
            )
        } else {
            found
        };
        Ok(self.filter_findings_for_config(found, &self.config))
    }
}

re!(VIEWPORT_RE, format!("^({D}{{2,5}})[xX]({D}{{2,5}})$"));
re!(URL_RE, "^(?i:https?|file)://");
re!(WHITESPACE_RE, impeccable_core::js::WS.to_string());
re!(WS_RUN_RE, format!("{}+", impeccable_core::js::WS));
re!(FILE_URL_RE, "^(?i:file):");

/// `fileURLToPath` for the `file:` URLs the CLI accepts; None when it can't map.
fn file_url_to_local_path(url: &str) -> Option<String> {
    let rest = url.get(5..)?; // after "file:"
    let path = if let Some(r) = rest.strip_prefix("//") {
        // file://host/path: only an empty host or localhost maps on posix.
        let (host, p) = match r.find('/') {
            Some(i) => (&r[..i], &r[i..]),
            None => (r, ""),
        };
        if !host.is_empty() && host != "localhost" && !cfg!(windows) {
            return None;
        }
        p.to_string()
    } else {
        rest.to_string()
    };
    if path.is_empty() {
        return None;
    }
    let decoded = crate::config::decode_uri_component(&path);
    if decoded.contains('\0') {
        return None;
    }
    if cfg!(windows) {
        // Node win32 fileURLToPath: `/C:/x` -> `C:\x` (drive letter required
        // for a hostless URL; `file://host/share/x` -> `\\host\share\x`).
        let mut host = String::new();
        if let Some(r) = rest.strip_prefix("//") {
            host = match r.find('/') {
                Some(i) => r[..i].to_string(),
                None => r.to_string(),
            };
        }
        let win = decoded.replace('/', "\\");
        if !host.is_empty() && host != "localhost" {
            return Some(format!("\\\\{host}{win}"));
        }
        let b = win.as_bytes();
        // Expect `\X:` after decoding.
        if b.len() < 3 || b[0] != b'\\' || !b[1].is_ascii_alphabetic() || b[2] != b':' {
            return None;
        }
        return Some(win[1..].to_string());
    }
    Some(decoded)
}

/// JS: main.mjs#detectCli. `args` are the argv after the `detect` verb (the
/// leading `detect` the JS strips itself is also stripped here).
pub fn run_detect(args: &[String], io: &mut Io, engines: &Engines) -> i32 {
    run_detect_with_pack(args, io, engines, None)
}

/// A completed scan of one whole local directory, which the foundations checks
/// read and whose root DESIGN.md sync uploads from. Only a scan that could be the whole
/// project produces one: the working directory or a single directory target,
/// with no `--scope`, no `--cdp`, no stdin, no URL and no file left unscanned.
/// Whether `root` is the top of a git work tree is the caller's check.
#[derive(Debug, Clone)]
pub struct FullScan {
    /// The scanned directory, absolute.
    pub root: String,
    pub files_scanned: usize,
    /// Scanned markup, style and component files (not plain .js/.ts).
    pub ui_files_scanned: usize,
    /// Scanned files the static HTML engine read, the only local files the
    /// element rules (low contrast among them) run on.
    pub html_files_scanned: usize,
    /// Scanned non-style files (components, scripts) that only the regex
    /// engine read, so element rules never judged any markup in them.
    pub regex_component_files: usize,
    /// What detect reported, after the config, ignores and `--no-advisory`.
    pub findings: Vec<Finding>,
    /// Everything besides the engine that decides which findings can exist:
    /// each enabled rule id (sorted), then each setting as `name=value`.
    /// Formatting flags are left out.
    pub ruleset: Vec<String>,
}

/// Markup, style and component files: the scannable ones besides plain scripts.
fn is_ui_file(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    [
        ".html", ".htm", ".css", ".scss", ".sass", ".less", ".jsx", ".tsx", ".vue", ".svelte",
        ".astro", ".blade.php",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

fn is_style_file(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    [".css", ".scss", ".sass", ".less"].iter().any(|ext| lower.ends_with(ext))
}

/// [`run_detect_with_pack`] that also hands back a [`FullScan`] when the run
/// was one. Output and exit code are the same either way.
pub fn run_detect_reporting(
    args: &[String],
    io: &mut Io,
    engines: &Engines,
    rule_pack: Option<&'static dyn impeccable_core::rule_pack::RulePack>,
    report: &mut Option<FullScan>,
) -> i32 {
    match detect_cli(args, io, engines, rule_pack, Some(report)) {
        Ok(code) => code,
        Err(Exit(code)) => code,
    }
}

/// CLI scanning with a build-supplied source/browser hook.
pub fn run_detect_with_pack(
    args: &[String],
    io: &mut Io,
    engines: &Engines,
    rule_pack: Option<&'static dyn impeccable_core::rule_pack::RulePack>,
) -> i32 {
    match detect_cli(args, io, engines, rule_pack, None) {
        Ok(code) => code,
        Err(Exit(code)) => code,
    }
}

fn detect_cli(
    args_in: &[String],
    io: &mut Io,
    engines: &Engines,
    rule_pack: Option<&'static dyn impeccable_core::rule_pack::RulePack>,
    report: Option<&mut Option<FullScan>>,
) -> Result<i32, Exit> {
    let mut args: Vec<String> = args_in
        .iter()
        .map(|a| match a.as_str() {
            "-json" => "--json".to_string(),
            "-fast" => "--fast".to_string(),
            _ => a.clone(),
        })
        .collect();
    if args.first().map(String::as_str) == Some("detect") {
        args.remove(0);
    }
    let has = |args: &[String], flag: &str| args.iter().any(|a| a == flag);
    let json_mode = has(&args, "--json");
    let quiet_mode = has(&args, "--quiet");
    let github_mode = has(&args, "--github");
    let sarif_mode = has(&args, "--sarif");
    let gitlab_mode = has(&args, "--gitlab");
    let help_mode = has(&args, "--help");
    let no_advisory = has(&args, "--no-advisory");
    if has(&args, "--fast") {
        io.err("Note: --fast is deprecated and ignored. The full scan is fast now and runs every rule.\n");
    }
    if has(&args, "--gpt") || has(&args, "--gemini") {
        io.err("Note: --gpt and --gemini are deprecated and ignored. Generated-UI tells now run by default.\n");
    }
    let config_enabled = !has(&args, "--no-config");
    let cwd = io.cwd.to_string_lossy().into_owned();
    let detection_config = if config_enabled {
        read_detection_config(&cwd)
    } else {
        DetectionConfig::raw()
    };
    let scopes_valid = rule_scopes().join(", ");
    let mut scopes: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let inline = args[i].starts_with("--scope=");
        if args[i] != "--scope" && !inline {
            i += 1;
            continue;
        }
        let value: Option<String> = if inline {
            Some(args[i]["--scope=".len()..].to_string())
        } else {
            args.get(i + 1).cloned()
        };
        let parsed: Vec<String> = match value {
            Some(v) if !v.starts_with("--") => v
                .split(',')
                .map(|s| impeccable_core::js::trim(s).to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            _ => vec![],
        };
        if parsed.is_empty() {
            io.err(&format!(
                "Error: --scope requires a value. Valid scopes: {scopes_valid}\n"
            ));
            return Err(Exit(1));
        }
        scopes.extend(parsed);
        let n = if inline { 1 } else { 2 };
        for _ in 0..n {
            if i < args.len() {
                args.remove(i);
            }
        }
    }
    let mut viewport: Option<(u32, u32)> = None;
    let mut i = 0;
    while i < args.len() {
        let inline = args[i].starts_with("--viewport=");
        if args[i] != "--viewport" && !inline {
            i += 1;
            continue;
        }
        let value: String = if inline {
            args[i]["--viewport=".len()..].to_string()
        } else {
            args.get(i + 1).cloned().unwrap_or_default()
        };
        let Some(m) = VIEWPORT_RE.captures(&value) else {
            io.err("Error: --viewport requires a WxH value, e.g. --viewport 390x844\n");
            return Err(Exit(1));
        };
        viewport = Some((m[1].parse().unwrap_or(0), m[2].parse().unwrap_or(0)));
        let n = if inline { 1 } else { 2 };
        for _ in 0..n {
            if i < args.len() {
                args.remove(i);
            }
        }
    }
    let valid = rule_scopes();
    let unknown: Vec<&String> = scopes
        .iter()
        .filter(|s| !valid.contains(&s.as_str()))
        .collect();
    if !unknown.is_empty() {
        let list: Vec<&str> = unknown.iter().map(|s| s.as_str()).collect();
        io.err(&format!(
            "Error: unknown --scope value(s): {}. Valid scopes: {scopes_valid}\n",
            list.join(", ")
        ));
        return Err(Exit(1));
    }
    let cdp_value = take_value_flag(&mut args, "--cdp");
    let target_filter = take_value_flag(&mut args, "--target");
    let element_value = take_value_flag(&mut args, "--element");
    let element_selector = match element_value {
        None => None,
        Some(Some(v)) if !impeccable_core::js::trim(&v).is_empty() => {
            Some(impeccable_core::js::trim(&v).to_string())
        }
        Some(_) => {
            io.err("Error: --element requires a CSS selector, e.g. --element \".hero button\"\n");
            return Err(Exit(1));
        }
    };
    let cdp = match cdp_value {
        None => None,
        Some(None) => {
            io.err(crate::cdp_endpoint::CDP_VALUE_ERROR);
            return Err(Exit(1));
        }
        Some(Some(v)) => match crate::cdp_endpoint::parse_cdp_endpoint(&v) {
            Ok(endpoint) => Some(endpoint),
            Err(line) => {
                io.err(&line);
                return Err(Exit(1));
            }
        },
    };
    let target_filter = match target_filter {
        None => None,
        Some(Some(v)) if !impeccable_core::js::trim(&v).is_empty() => Some(v),
        Some(_) => {
            io.err("Error: --target requires a substring of the page's URL or title, e.g. --target localhost:5173\n");
            return Err(Exit(1));
        }
    };
    if target_filter.is_some() && cdp.is_none() {
        io.err("Error: --target picks a page of the app --cdp attaches to; pass --cdp <port> with it\n");
        return Err(Exit(1));
    }
    if cdp.is_some() && viewport.is_some() {
        io.err("Error: --viewport does not apply with --cdp: the attached window keeps its own size\n");
        return Err(Exit(1));
    }
    let no_design_system = has(&args, "--no-design-system");
    let inline_ignores_enabled = config_enabled && !has(&args, "--no-inline-ignores");
    let report_unused_ignores = has(&args, "--report-unused-ignores");
    let base = ScanOptions {
        // The flag asks the engines for raw findings. The CLI applies the
        // waivers itself so it can see which comments matched nothing.
        inline_ignores: inline_ignores_enabled && !report_unused_ignores,
        design_system: None,
        viewport,
        profile: None,
        // The `impeccable` binary installs no rule pack; a library caller that
        // does sets this before handing the options to an engine.
        rule_pack,
        keep_consent_banners: has(&args, "--no-consent-hiding"),
        keep_overlays: has(&args, "--no-overlay-hiding"),
        unreported_rules: unreported_rules(&detection_config.ignore_rules, &scopes),
        image_samples: crate::engines::ImageSamples::Decode,
        ignored_linked_stylesheet: Some({
            let (cwd, config) = (cwd.clone(), detection_config.clone());
            std::rc::Rc::new(move |path: &str| should_ignore_detection_file(path, &cwd, &config))
        }),
    };
    // Stripped before targets are read, so `--changed origin/main` does not
    // treat the ref as a file argument.
    let changed_flag = take_changed_flag(&mut args, &cwd);
    let changed_mode = changed_flag.is_some();
    let targets: Vec<String> = expand_joined_url_targets(
        args.iter()
            .filter(|a| !a.starts_with("--"))
            .cloned()
            .collect(),
    );

    if help_mode {
        io.out(USAGE);
        return Ok(0);
    }
    if let Some(selector) = element_selector {
        let mut conflicts: Vec<&str> = Vec::new();
        for flag in [
            "--before",
            "--kept",
            "--list-rules",
            "--github",
            "--sarif",
            "--gitlab",
            "--changed",
            "--fix",
            "--write",
            "--report-unused-ignores",
        ] {
            // --changed was already taken out of args above.
            if has(&args, flag) || (flag == "--changed" && changed_mode) {
                conflicts.push(flag);
            }
        }
        if args.iter().any(|a| a == "--rule" || a.starts_with("--rule=")) {
            conflicts.push("--rule");
        }
        if !conflicts.is_empty() {
            io.err(&format!(
                "Error: --element cannot be combined with {}\n",
                conflicts.join(", ")
            ));
            return Err(Exit(1));
        }
        let result = if let Some(endpoint) = cdp.as_ref() {
            if !targets.is_empty() {
                io.err("Error: --cdp scans the page of a running app and takes no file or URL targets\n");
                return Err(Exit(1));
            }
            match engines.url {
                Some(u) => u.measure_element_cdp(endpoint, target_filter.as_deref(), &selector, &base),
                None => crate::engines::UrlEngine::measure_element_cdp(
                    &crate::engines::MissingUrlEngine,
                    endpoint,
                    target_filter.as_deref(),
                    &selector,
                    &base,
                ),
            }
        } else {
            if targets.len() != 1 {
                io.err("Error: --element requires exactly one URL (or local HTML file) target, or --cdp\n");
                return Err(Exit(1));
            }
            let raw_target = &targets[0];
            let url = if URL_RE.is_match(raw_target) {
                raw_target.clone()
            } else {
                let resolved = jsp::resolve(&cwd, &[raw_target.as_str()]);
                let path = std::path::Path::new(&resolved);
                if !path.is_file() {
                    io.err(&format!("Error: target not found: {raw_target}\n"));
                    return Err(Exit(1));
                }
                match std::fs::canonicalize(path) {
                    Ok(canon) => {
                        let shown = canon.display().to_string();
                        let plain = shown.strip_prefix(r"\\?\").unwrap_or(&shown).replace('\\', "/");
                        let encoded = plain
                            .replace('%', "%25")
                            .replace(' ', "%20")
                            .replace('#', "%23")
                            .replace('?', "%3F");
                        if encoded.starts_with('/') {
                            format!("file://{encoded}")
                        } else {
                            format!("file:///{encoded}")
                        }
                    }
                    Err(e) => {
                        io.err(&format!("Error: cannot open {raw_target}: {e}\n"));
                        return Err(Exit(1));
                    }
                }
            };
            match engines.url {
                Some(u) => u.measure_element_url(&url, &selector, &base),
                None => crate::engines::UrlEngine::measure_element_url(
                    &crate::engines::MissingUrlEngine,
                    &url,
                    &selector,
                    &base,
                ),
            }
        };
        match result {
            Ok(measure) => {
                if json_mode {
                    let json = serde_json::to_string_pretty(&measure)
                        .unwrap_or_else(|_| "{}".to_string());
                    io.out(&format!("{json}\n"));
                } else {
                    io.out(&crate::element_measure::format_element_measure_text(&measure));
                }
                return Ok(0);
            }
            Err(e) => {
                io.err(&format!("Error: {}\n", e.message));
                return Err(Exit(1));
            }
        }
    }
    if has(&args, "--write") {
        io.err("Error: --write requires --fix\n");
        return Err(Exit(1));
    }
    if args.iter().any(|a| a == "--rule" || a.starts_with("--rule=")) {
        io.err("Error: --rule requires --fix\n");
        return Err(Exit(1));
    }
    let before_mode = has(&args, "--before");
    let kept_mode = has(&args, "--kept");
    if before_mode || kept_mode {
        use crate::wiring::{run_before, run_kept, usage_error, Mode};
        let mode = if before_mode { Mode::Before } else { Mode::Kept };
        let mut other: Vec<&str> = Vec::new();
        if before_mode && kept_mode {
            other.push("--kept");
        }
        if cdp.is_some() {
            other.push("--cdp");
        }
        for flag in ["--list-rules", "--github", "--sarif", "--gitlab"] {
            if has(&args, flag) {
                other.push(flag);
            }
        }
        if changed_mode {
            other.push("--changed");
        }
        if let Some(message) = usage_error(mode, &targets, &other) {
            io.err(&message);
            return Err(Exit(1));
        }
        return Ok(match mode {
            Mode::Before => run_before(&targets, json_mode, io, engines),
            Mode::Kept => run_kept(&targets, json_mode, io, engines),
        });
    }
    if has(&args, "--list-rules") {
        if github_mode {
            io.err(GITHUB_LIST_RULES_CONFLICT);
            return Err(Exit(1));
        }
        if sarif_mode {
            io.err(SARIF_LIST_RULES_CONFLICT);
            return Err(Exit(1));
        }
        if gitlab_mode {
            io.err(GITLAB_LIST_RULES_CONFLICT);
            return Err(Exit(1));
        }
        if cdp.is_some() || !targets.is_empty() || changed_mode {
            io.err(LIST_RULES_SCAN_ERROR);
            return Err(Exit(1));
        }
        let rules = collect_catalog_rules(&scopes, no_advisory);
        if json_mode {
            io.out(&format!("{}\n", format_list_rules_json(&rules)));
        } else if quiet_mode {
            io.out(&format_list_rules_ids(&rules));
        } else {
            io.out(&format_list_rules_text(&rules));
        }
        return Ok(0);
    }
    if sarif_mode && json_mode {
        io.err(SARIF_JSON_CONFLICT);
        return Err(Exit(1));
    }
    if sarif_mode && github_mode {
        io.err(SARIF_GITHUB_CONFLICT);
        return Err(Exit(1));
    }
    if github_mode && json_mode {
        io.err(GITHUB_JSON_CONFLICT);
        return Err(Exit(1));
    }
    if gitlab_mode && json_mode {
        io.err(GITLAB_JSON_CONFLICT);
        return Err(Exit(1));
    }
    if gitlab_mode && github_mode {
        io.err(GITLAB_GITHUB_CONFLICT);
        return Err(Exit(1));
    }
    if gitlab_mode && sarif_mode {
        io.err(GITLAB_SARIF_CONFLICT);
        return Err(Exit(1));
    }
    if report_unused_ignores && !inline_ignores_enabled {
        io.err(NEEDS_INLINE_IGNORES);
        return Err(Exit(1));
    }
    if cdp.is_some() && !targets.is_empty() {
        io.err("Error: --cdp scans the page of a running app and takes no file or URL targets\n");
        return Err(Exit(1));
    }
    if changed_mode && (cdp.is_some() || !targets.is_empty()) {
        io.err("Error: --changed scans the files git reports as changed and takes no file, URL, or --cdp targets\n");
        return Err(Exit(1));
    }
    // Resolved before the scan so stdin is never read under --changed.
    let changed: Option<Vec<String>> = if let Some(base) = changed_flag {
        let listed = match base {
            Some(base) if base.is_empty() => {
                io.err(crate::changed::EMPTY_REF);
                return Err(Exit(1));
            }
            Some(base) => crate::changed::changed_ui_files_since(&cwd, &base, &detection_config.extensions),
            None => crate::changed::changed_ui_files(&cwd, &detection_config.extensions)
                .ok_or(crate::changed::ChangedError::NotARepo),
        };
        match listed {
            Ok(files) => Some(files),
            Err(e) => {
                io.err(&e.message());
                return Err(Exit(crate::changed::NOT_A_REPO_EXIT));
            }
        }
    } else {
        None
    };

    let stdin_tty = io.stdin_is_tty;
    let stderr_tty = stderr_is_tty();
    let home = io
        .home()
        .map(|h| h.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut ctx = Ctx {
        io,
        engines,
        cwd: cwd.clone(),
        home,
        config: detection_config,
        config_enabled,
        no_design_system,
        scopes: scopes.clone(),
        config_cache: HashMap::new(),
        json_mode,
        quiet_mode,
        github_mode,
        sarif_mode,
        gitlab_mode,
        base,
        cache: DesignSystemCache::new(),
        stdin_tty,
        had_operational_failure: false,
        regex_only_files: 0,
        files_scanned: 0,
        ui_files_scanned: 0,
        html_files_scanned: 0,
        regex_component_files: 0,
        regex_only_exts: BTreeSet::new(),
        dev_server_ports: BTreeSet::new(),
        design_notes: Vec::new(),
        tokens: ProjectTokens::default(),
        report_unused_ignores,
    };

    let mut all: Vec<Finding> = Vec::new();
    if let Some(endpoint) = cdp.as_ref() {
        // http(s) URL scans never load a design system, and neither does an
        // attached page: its URL says nothing about which project it is.
        let options = ctx.base.clone();
        let result = match ctx.engines.url {
            Some(u) => u.detect_cdp_scan(endpoint, target_filter.as_deref(), &options),
            None => crate::engines::UrlEngine::detect_cdp_scan(
                &crate::engines::MissingUrlEngine,
                endpoint,
                target_filter.as_deref(),
                &options,
            ),
        };
        match result {
            Ok(scan) => {
                all.extend(ctx.filter_findings_for_config(scan.findings, &ctx.config));
                for note in scan.notes {
                    // JSON mode prints no notes, but an attached scan's capture
                    // notes say which checks did not run (a hidden window skips
                    // the pixel reads), so they go to stderr there and stdout
                    // stays the JSON.
                    if ctx.json_mode || ctx.github_mode || ctx.sarif_mode || ctx.gitlab_mode {
                        ctx.io.err(&format!("{note}\n"));
                    } else if !ctx.design_notes.contains(&note) {
                        ctx.design_notes.push(note);
                    }
                }
            }
            Err(e) => {
                ctx.had_operational_failure = true;
                ctx.io.err(&format!("Error: {}\n", e.message));
            }
        }
    } else if changed.as_ref().is_some_and(|files| files.is_empty()) {
        if !json_mode && !quiet_mode && !github_mode && !gitlab_mode {
            ctx.io.err("No changed UI files to scan.\n");
        }
    } else if !stdin_tty && targets.is_empty() && changed.is_none() {
        all = ctx.handle_stdin().map_err(|e| fatal(ctx.io, e))?;
    } else {
        let paths: Vec<String> = if let Some(files) = changed.as_ref() {
            files.clone()
        } else if targets.is_empty() {
            vec![cwd.clone()]
        } else {
            targets.clone()
        };
        let url_count = paths.iter().filter(|p| URL_RE.is_match(p)).count();
        let mut shared = if url_count > 1 {
            engines.url.and_then(|u| u.open_shared())
        } else {
            None
        };
        // JS: `await createBrowserDetector()` throws before the loop; the
        // failure is reported once and every URL target is skipped (#711).
        let mut browser_setup_failed = false;
        if let Some(s) = shared.as_deref() {
            if let Err(e) = s.ensure_launched() {
                browser_setup_failed = true;
                ctx.had_operational_failure = true;
                ctx.io.err(&format!("Error: {}\n", e.message));
            }
        }
        if browser_setup_failed {
            if let Some(s) = shared.take() {
                s.close();
            }
        }
        let result = scan_targets(
            &mut ctx,
            &paths,
            shared.as_deref(),
            browser_setup_failed,
            &mut all,
        );
        if let Some(s) = shared {
            s.close();
        }
        result?;
        if !json_mode && !quiet_mode && !github_mode && !sarif_mode && !gitlab_mode && ctx.regex_only_files > 0 {
            let note = regex_only_note(ctx.regex_only_files, &ctx.regex_only_exts, &ctx.dev_server_ports);
            ctx.io.err(&note);
        }
    }

    // Hold unused-ignore findings out of the scope filter. Each target's own
    // nearest config filter already ran while scanning it.
    let unused_reports = if ctx.report_unused_ignores {
        let (rest, unused) = partition_unused_ignores(std::mem::take(&mut all));
        all = rest;
        unused
    } else {
        Vec::new()
    };
    let scope_refs: Vec<&str> = scopes.iter().map(|s| s.as_str()).collect();
    all = filter_by_scopes(all, &scope_refs, |f: &Finding| f.antipattern.as_str());
    if no_advisory {
        all.retain(|f| !is_advisory(f));
    }
    if let Some(report) = report {
        // One local directory, the whole of it, with nothing skipped.
        let whole = cdp.is_none()
            && changed.is_none()
            && (stdin_tty || !targets.is_empty())
            && targets.len() <= 1
            && scopes.is_empty()
            && !ctx.had_operational_failure;
        let root = match targets.first() {
            None => Some(cwd.clone()),
            Some(t) if !URL_RE.is_match(t) => Some(jsp::resolve(&cwd, &[t.as_str()])),
            Some(_) => None,
        };
        if let Some(root) = root.filter(|r| whole && std::path::Path::new(r).is_dir()) {
            let (_, report_cfg) = ctx.config_for_file(&root);
            let mut ruleset: Vec<String> = impeccable_core::registry::all_antipatterns()
                .map(|ap| ap.id.to_string())
                .filter(|id| !report_cfg.ignore_rules.iter().any(|r| normalize_ignore_rule(r) == *id))
                .collect();
            ruleset.sort();
            ruleset.dedup();
            let mut files = report_cfg.ignore_files.clone();
            files.sort();
            // Only what decides a match: when or why a value was ignored doesn't.
            let mut values: Vec<String> = report_cfg
                .ignore_values
                .iter()
                .map(|v| serde_json::json!([v.rule, v.value, v.files]).to_string())
                .collect();
            values.sort();
            let mut extensions: Vec<String> = report_cfg
                .extensions
                .iter()
                .map(|e| serde_json::json!([e.ext, e.engine]).to_string())
                .collect();
            extensions.sort();
            // The design systems the scan read decide matches too (allowed
            // colors, fonts, radii): a changed DESIGN.md is a new ruleset, not
            // a round of fixes. Paths are left out so every checkout agrees.
            let mut design_systems: Vec<String> = ctx
                .cache
                .iter()
                .filter_map(|(key, ds)| {
                    let mut ds = (**ds.as_ref()?).clone();
                    ds.source_path = None;
                    ds.sidecar_path = None;
                    // A timestamp comparison that only feeds the edit
                    // hook's staleness note; it decides no finding.
                    ds.md_newer_than_json = false;
                    let dir = key.strip_prefix("root:").unwrap_or(key);
                    let dir = std::path::Path::new(dir)
                        .strip_prefix(&root)
                        .map(|p| p.to_string_lossy().replace('\\', "/"))
                        // Discovery stops at the repo's own .git, so a root
                        // outside it isn't expected; never hash its path.
                        .unwrap_or_else(|_| "<outside>".to_string());
                    Some(format!("design-system:{dir}={ds:?}"))
                })
                .collect();
            design_systems.sort();
            ruleset.extend(design_systems);
            ruleset.extend([
                format!("config={config_enabled}"),
                format!("inline-ignores={inline_ignores_enabled}"),
                format!(
                    "design-system={}",
                    config_enabled && !no_design_system && report_cfg.design_system_not_disabled()
                ),
                format!("no-advisory={no_advisory}"),
                format!("advisory-rules={}", report_cfg.advisory_rules.as_deref().unwrap_or("")),
                format!("ignore-files={}", serde_json::json!(files)),
                format!("ignore-values={}", serde_json::json!(values)),
                format!("extensions={}", serde_json::json!(extensions)),
            ]);
            *report = Some(FullScan {
                root,
                files_scanned: ctx.files_scanned,
                ui_files_scanned: ctx.ui_files_scanned,
                html_files_scanned: ctx.html_files_scanned,
                regex_component_files: ctx.regex_component_files,
                findings: all.clone(),
                ruleset,
            });
        }
    }
    // Unused-ignore findings join after the full-scan snapshot: they are not
    // catalog rules, so they must not count toward the foundations checks.
    all.extend(unused_reports);
    let (primary, advisory) = partition_advisory(&all);
    let (primary_len, advisory_len) = (primary.len(), advisory.len());
    let unused_len = count_unused_ignores(&primary);
    // Exit 1 means at least one requested scan could not complete. It takes
    // precedence over exit 2 because findings from the remaining targets do
    // not turn a partial scan into a complete one (#711).
    let exit_code = if ctx.had_operational_failure {
        1
    } else if primary_len > 0 {
        2
    } else {
        0
    };
    if !all.is_empty() {
        if json_mode {
            let text = format_findings(&all, true, stderr_tty);
            ctx.io.out(&format!("{text}\n"));
        } else if github_mode {
            let workspace = ctx.io.env("GITHUB_WORKSPACE");
            let text = format_github_annotations(&all, &ctx.cwd, workspace);
            if !text.is_empty() {
                ctx.io.out(&text);
            }
        } else if sarif_mode {
            emit_sarif(&mut ctx, &all, &scopes, no_advisory);
        } else if gitlab_mode {
            // GitLab collects `artifacts:reports` from a failed job too, and
            // a report missing an unscanned target's findings would show
            // them as fixed. A partial scan writes no report.
            if !ctx.had_operational_failure {
                emit_gitlab(&mut ctx, &all);
            }
        } else if quiet_mode {
            ctx.io.err(&format!(
                "{}\n",
                format_finding_summary(primary_len, unused_len)
            ));
            if advisory_len > 0 {
                let note = dim(
                    &format!(
                        "{advisory_len} advisory note{} (not counted).",
                        if advisory_len == 1 { "" } else { "s" }
                    ),
                    stderr_tty,
                );
                ctx.io.err(&format!("{note}\n"));
            }
        } else {
            let text = format_findings(&all, false, stderr_tty);
            ctx.io.err(&format!("{text}\n"));
            print_design_notes(&mut ctx, true);
        }
        return Ok(exit_code);
    }
    if json_mode {
        // `[]` is a clean scan. A scan that did not run prints nothing, as
        // text mode does, so stdout cannot read as zero findings (#1713).
        if !ctx.had_operational_failure {
            ctx.io.out("[]\n");
        }
    } else if sarif_mode {
        emit_sarif(&mut ctx, &all, &scopes, no_advisory);
    } else if gitlab_mode {
        // A clean report resolves a merge request's open findings, so a scan
        // that did not run prints nothing rather than `[]` (#1713), as a
        // partial scan with findings does above.
        if !ctx.had_operational_failure {
            emit_gitlab(&mut ctx, &all);
        }
    } else if !github_mode && !quiet_mode {
        print_design_notes(&mut ctx, false);
    }
    Ok(exit_code)
}

/// `--sarif` writes a log on every completed scan, including a clean one.
fn emit_sarif(ctx: &mut Ctx, findings: &[Finding], scopes: &[String], no_advisory: bool) {
    let rules = collect_catalog_rules(scopes, no_advisory);
    let text = format_sarif(
        findings,
        &rules,
        &ctx.cwd,
        ctx.io.env("GITHUB_WORKSPACE"),
        env!("CARGO_PKG_VERSION"),
        !ctx.had_operational_failure,
    );
    ctx.io.out(&format!("{text}\n"));
}

/// `--gitlab` writes a report on every completed scan, including a clean one
/// (`[]`); a clean scan that did not run writes nothing.
fn emit_gitlab(ctx: &mut Ctx, findings: &[Finding]) {
    let text = format_gitlab(findings, &ctx.cwd, ctx.io.env("CI_PROJECT_DIR"));
    ctx.io.out(&format!("{text}\n"));
}

/// Text mode: say which checks a project's DESIGN.md switched off, after the
/// findings (or alone, when there are none).
/// Template extensions the static HTML engine can parse, so the note can
/// offer the `detector.extensions` opt-in for them. JSX is not on the list:
/// the parser reads nothing useful from it.
const HTML_LIKE_TEMPLATE_EXTS: &[&str] = &[".astro", ".svelte", ".vue"];
/// A scan large enough to ask before it starts: past this many files, or this many HTML files (each processed alone).
const LARGE_SCAN_FILES: usize = 500;
const LARGE_SCAN_HTML: usize = 50;

/// The #884 note: which files only got the regex engine, what that misses,
/// and the scan that would run every rule.
/// The rules whose findings this run removes after the scan, for the
/// browser engine ([`ScanOptions::unreported_rules`]): every `ignoreRules`
/// entry, and, when `--scope` narrows the report, every registered rule in
/// none of the requested scopes ([`filter_by_scopes`]).
fn unreported_rules(ignore_rules: &[String], scopes: &[String]) -> Vec<String> {
    let mut out: Vec<String> = ignore_rules.iter().map(|r| normalize_ignore_rule(r)).collect();
    if !scopes.is_empty() {
        for rule in all_antipatterns() {
            let in_scope = rule.scopes.unwrap_or(&[]).iter().any(|s| scopes.iter().any(|w| w == s));
            if !in_scope {
                out.push(rule.id.to_string());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn regex_only_note(n: usize, exts: &BTreeSet<String>, ports: &BTreeSet<u32>) -> String {
    let listed: Vec<&str> = exts.iter().map(String::as_str).filter(|e| !e.is_empty()).collect();
    let mut note = format!(
        "\n{n} file{} scanned with regex matching only{}.\nRules that need a parsed page (tiny-text, low-contrast and other element rules) did not run on them; findings are an undercount, not a clean bill of health.\n",
        if n == 1 { "" } else { "s" },
        if listed.is_empty() { String::new() } else { format!(" ({})", listed.join(", ")) }
    );
    if ports.is_empty() {
        note.push_str(
            "For the full check, scan the running dev server (npx impeccable detect http://localhost:PORT) or a static site's built .html.\n",
        );
    } else {
        // One URL per scanned project, so a run over a Vite app and a Next
        // app names both.
        note.push_str(if ports.len() == 1 {
            "For the full check, scan the running app:\n"
        } else {
            "For the full check, scan each running app:\n"
        });
        for p in ports {
            note.push_str(&format!("  npx impeccable detect http://localhost:{p}\n"));
        }
    }
    let templates: Vec<&str> = listed
        .iter()
        .copied()
        .filter(|e| HTML_LIKE_TEMPLATE_EXTS.contains(e))
        .collect();
    if let Some(first) = templates.first() {
        note.push_str(&format!(
            "{} files can take the HTML engine instead: add {{ \"ext\": \"{first}\", \"engine\": \"html\" }} under detector.extensions in .impeccable/config.json (trades the regex rules and line numbers for the element rules).\n",
            templates.join("/")
        ));
    }
    note
}

fn print_design_notes(ctx: &mut Ctx, after_findings: bool) {
    if ctx.design_notes.is_empty() {
        return;
    }
    let lead = if after_findings { "\n" } else { "" };
    let text = ctx.design_notes.join("\n");
    ctx.io.err(&format!("{lead}{text}\n"));
}

/// The `error.message` Node hands `reportLocalScanFailure` for a failed
/// `readdirSync` / `readFileSync`.
fn node_scan_error(path: &str, err: &std::io::Error) -> String {
    let syscall = if std::fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false) {
        "scandir"
    } else {
        "open"
    };
    match err.kind() {
        std::io::ErrorKind::NotFound => {
            format!("ENOENT: no such file or directory, {syscall} '{path}'")
        }
        std::io::ErrorKind::PermissionDenied => {
            format!("EACCES: permission denied, {syscall} '{path}'")
        }
        _ => format!("{err}"),
    }
}

/// An engine error outside a per-URL try: the JS lets it propagate to
/// `cli.js`, which prints the message and exits 1.
fn fatal(io: &mut Io, e: EngineError) -> Exit {
    io.err(&format!("{}\n", e.message));
    Exit(1)
}

fn scan_targets(
    ctx: &mut Ctx,
    paths: &[String],
    shared: Option<&dyn crate::engines::SharedBrowser>,
    browser_setup_failed: bool,
    all: &mut Vec<Finding>,
) -> Result<(), Exit> {
    for target in paths {
        if URL_RE.is_match(target) {
            if browser_setup_failed {
                continue;
            }
            let (url_options, url_cfg) = if FILE_URL_RE.is_match(target) {
                let local = file_url_to_local_path(target);
                match local.as_deref() {
                    Some(p) => {
                        let (cfg_root, cfg) = ctx.config_for_file(p);
                        let opts = ctx.scan_options_for_config(Some(p), &cfg_root, &cfg);
                        (opts, cfg)
                    }
                    None => (ctx.base.clone(), ctx.config.clone()),
                }
            } else {
                (ctx.base.clone(), ctx.config.clone())
            };
            let result = match (shared, ctx.engines.url) {
                (Some(s), _) => s.detect_url_scan(target, &url_options),
                (None, Some(u)) => u.detect_url_scan(target, &url_options),
                (None, None) => crate::engines::UrlEngine::detect_url_scan(
                    &crate::engines::MissingUrlEngine,
                    target,
                    &url_options,
                ),
            };
            match result {
                Ok(scan) => {
                    ctx.note_scanned(&url_options);
                    all.extend(ctx.filter_findings_for_config(scan.findings, &url_cfg));
                    for note in scan.notes {
                        if !ctx.design_notes.contains(&note) {
                            ctx.design_notes.push(note);
                        }
                    }
                }
                Err(e) => {
                    ctx.had_operational_failure = true;
                    ctx.io.err(&format!("Error: {}\n", e.message));
                }
            }
            continue;
        }
        let resolved = jsp::resolve(&ctx.cwd, &[target]);
        let Ok(stat) = std::fs::metadata(&resolved) else {
            ctx.had_operational_failure = true;
            ctx.io.err(&format!("Warning: cannot access {target}\n"));
            continue;
        };
        if stat.is_dir() {
            if !ctx.json_mode && !ctx.quiet_mode && !ctx.github_mode && !ctx.sarif_mode && !ctx.gitlab_mode {
                if let Some(fw) = detect_framework_config(&resolved) {
                    ctx.dev_server_ports.insert(fw.port);
                    let probe = is_port_listening(fw.port, Some(fw.fingerprint));
                    let msg = if probe.listening && probe.matched {
                        format!(
                            "\n{} dev server detected on localhost:{}.\nFor more accurate results, scan the running site:\n  npx impeccable detect http://localhost:{}\n\n",
                            fw.name, fw.port, fw.port
                        )
                    } else if probe.listening && !probe.matched {
                        format!(
                            "\n{} project detected ({}).\nPort {} is in use by another service. Start the {} dev server and scan via URL for best results.\n\n",
                            fw.name,
                            jsp::basename(&fw.config_path),
                            fw.port,
                            fw.name
                        )
                    } else {
                        format!(
                            "\n{} project detected ({}).\nStart the dev server and scan via URL for best results:\n  npx impeccable detect http://localhost:{}\n\n",
                            fw.name,
                            jsp::basename(&fw.config_path),
                            fw.port
                        )
                    };
                    ctx.io.err(&msg);
                }
            }
            let (_, dir_cfg) = ctx.config_for_file(&resolved);
            // Unreadable directories and files are reported, not silently
            // skipped, and each one forces exit 1 (#711).
            let mut walk_failures: Vec<(String, String)> = Vec::new();
            let walked = walk_dir_reporting_with_exts(
                &resolved,
                &dir_cfg.extensions,
                &mut |d| Some(ctx.config_for_file(d).1.extensions),
                &mut |dir, err| {
                    walk_failures.push((dir.to_string(), node_scan_error(dir, err)));
                },
            );
            let mut files: Vec<String> = Vec::new();
            let mut html_count = 0usize;
            for f in walked {
                let (cfg_root, cfg) = ctx.config_for_file(&f);
                if should_ignore_detection_file(&f, &cfg_root, &cfg) {
                    continue;
                }
                if uses_html_engine(&f, &cfg.extensions) {
                    html_count += 1;
                }
                files.push(f);
            }
            for (dir, message) in walk_failures {
                ctx.report_local_scan_failure(&dir, &message);
            }
            // Asked only when a scan will take a while: a few dozen files scan in seconds (Paul, 16 Nov: 52 files asked).
            if (files.len() > LARGE_SCAN_FILES || html_count > LARGE_SCAN_HTML) && ctx.stdin_tty && !ctx.json_mode && !ctx.quiet_mode && !ctx.github_mode && !ctx.sarif_mode && !ctx.gitlab_mode {
                // "in ." read as "in .." before its full stop: the working folder is named in words.
                let place = if target == "." || target == "./" { "this folder".to_string() } else { target.to_string() };
                ctx.io.err(&format!(
                    "\nFound {} files ({} HTML) in {}.\nScanning may take a while{}.\nTarget a specific subdirectory to narrow scope.\n",
                    files.len(),
                    html_count,
                    place,
                    if html_count > 10 { " (static HTML/CSS processes each HTML file individually)" } else { "" }
                ));
                if !confirm(ctx.io, "Continue?") {
                    ctx.io.err("Aborted.\n");
                    return Err(Exit(0));
                }
            }
            let mut unreadable_files: Vec<String> = Vec::new();
            let mut read_failures: Vec<(String, String)> = Vec::new();
            let graph = build_import_graph_reporting(&files, &mut |file, err| {
                unreadable_files.push(file.to_string());
                read_failures.push((file.to_string(), node_scan_error(file, err)));
            });
            for (file, message) in read_failures {
                ctx.report_local_scan_failure(&file, &message);
            }
            let mut imported_by_map: Vec<(String, Vec<String>)> = Vec::new();
            for (importer, imports) in &graph {
                for imported in imports {
                    if let Some(slot) = imported_by_map.iter_mut().find(|(k, _)| k == imported) {
                        if !slot.1.contains(importer) {
                            slot.1.push(importer.clone());
                        }
                    } else {
                        imported_by_map.push((imported.clone(), vec![importer.clone()]));
                    }
                }
            }
            for file in &files {
                if unreadable_files.contains(file) {
                    continue;
                }
                let (cfg_root, cfg) = ctx.config_for_file(file);
                let opts = ctx.scan_options_for_config(Some(file), &cfg_root, &cfg);
                let mut file_findings = match ctx.scan_local_file(file, &opts, &cfg.extensions) {
                    Ok(f) => {
                        ctx.note_scanned(&opts);
                        ctx.files_scanned += 1;
                        if uses_html_engine(file, &cfg.extensions) {
                            ctx.html_files_scanned += 1;
                            ctx.ui_files_scanned += 1;
                        } else {
                            if is_ui_file(file) {
                                ctx.ui_files_scanned += 1;
                            }
                            // Plain .js/.ts can hold JSX too.
                            if !is_style_file(file) {
                                ctx.regex_component_files += 1;
                            }
                        }
                        f
                    }
                    Err(e) => {
                        let message = e.message.clone();
                        ctx.report_local_scan_failure(file, &message);
                        continue;
                    }
                };
                if let Some((_, importers)) = imported_by_map.iter().find(|(k, _)| k == file) {
                    if !importers.is_empty() {
                        let names: Vec<Value> = importers
                            .iter()
                            .map(|f| Value::String(jsp::basename(f)))
                            .collect();
                        for f in &mut file_findings {
                            f.extras
                                .insert("importedBy".into(), Value::Array(names.clone()));
                        }
                    }
                }
                all.extend(ctx.filter_findings_for_config(file_findings, &cfg));
            }
        } else if stat.is_file() {
            let (cfg_root, cfg) = ctx.config_for_file(&resolved);
            if should_ignore_detection_file(&resolved, &cfg_root, &cfg) {
                continue;
            }
            let opts = ctx.scan_options_for_config(Some(&resolved), &cfg_root, &cfg);
            match ctx.scan_local_file(&resolved, &opts, &cfg.extensions) {
                Ok(f) => {
                    ctx.note_scanned(&opts);
                    all.extend(ctx.filter_findings_for_config(f, &cfg))
                }
                Err(e) => {
                    let message = e.message.clone();
                    ctx.report_local_scan_failure(target, &message);
                }
            }
        }
    }
    Ok(())
}

/// JS `confirm(question)`: readline on a TTY stdin, prompt to stderr.
fn confirm(io: &mut Io, question: &str) -> bool {
    io.err(&format!("{question} [Y/n] "));
    let _ = io.stderr.flush();
    let mut answer = String::new();
    // Only reached when stdin is a TTY, so a direct line read is what the
    // JS readline does too.
    let _ = std::io::stdin().read_line(&mut answer);
    let a = impeccable_core::js::trim(&answer);
    a.is_empty() || a.eq_ignore_ascii_case("y") || a.eq_ignore_ascii_case("yes")
}

fn stderr_is_tty() -> bool {
    #[cfg(unix)]
    {
        extern "C" {
            fn isatty(fd: i32) -> i32;
        }
        unsafe { isatty(2) == 1 }
    }
    #[cfg(not(unix))]
    {
        std::io::IsTerminal::is_terminal(&std::io::stderr())
    }
}

#[cfg(test)]
mod design_note_tests {
    use super::*;
    use crate::engines::{HtmlEngine, MissingHtmlEngine};

    struct CleanHtml;
    impl HtmlEngine for CleanHtml {
        fn detect_html(
            &self,
            _path: &str,
            _options: &ScanOptions,
            _stderr: &mut dyn std::io::Write,
        ) -> Result<Vec<Finding>, EngineError> {
            Ok(Vec::new())
        }
    }

    fn run(dir: &std::path::Path, target: &str, html: &dyn HtmlEngine) -> (i32, String) {
        let (mut io, captured) = Io::captured_reader(
            Box::new(std::io::empty()),
            dir.to_path_buf(),
            std::collections::HashMap::new(),
        );
        let engines = Engines { html, url: None };
        let code = run_detect(&[target.to_string()], &mut io, &engines);
        let err = String::from_utf8(captured.stderr.borrow().clone()).unwrap();
        (code, err)
    }

    #[test]
    fn the_purple_note_follows_only_a_scan_that_ran() {
        let dir = std::env::temp_dir().join(format!("impeccable-design-note-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("DESIGN.md"), "---\ncolors:\n  primary: \"#5c2d91\"\n---\n# Design\n").unwrap();
        std::fs::write(dir.join("page.html"), "<!doctype html><p>Hi</p>").unwrap();
        let page = dir.join("page.html").to_string_lossy().into_owned();

        // The file: URL cannot be scanned here (no URL engine), so the check
        // was never switched off for anything.
        let (code, err) = run(&dir, &format!("file://{page}"), &MissingHtmlEngine);
        assert_eq!(code, 1, "{err}");
        assert!(err.contains("Error: "), "{err}");
        assert!(!err.contains("check is off"), "{err}");

        // A local scan that ran says so.
        let (_, err) = run(&dir, &page, &CleanHtml);
        assert!(err.contains("purple/violet check is off"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod unreported_rules_tests {
    use super::unreported_rules;

    /// `low-contrast` declares no scope, so `--scope type` reports
    /// `tiny-text` and never `low-contrast`: the browser engine is told, so
    /// a finding the run drops does not stand in for one it keeps.
    #[test]
    fn ignored_and_out_of_scope_rules_are_unreported() {
        assert!(unreported_rules(&[], &[]).is_empty());
        let ignored = unreported_rules(&[" Low-Contrast ".to_string()], &[]);
        assert_eq!(ignored, vec!["low-contrast".to_string()]);
        let scoped = unreported_rules(&[], &["type".to_string()]);
        assert!(scoped.iter().any(|r| r == "low-contrast"), "{scoped:?}");
        assert!(!scoped.iter().any(|r| r == "tiny-text"), "{scoped:?}");
    }
}

#[cfg(test)]
mod nearest_config_tests {
    use super::*;
    use crate::engines::MissingHtmlEngine;

    fn run_detect_json(cwd: &std::path::Path, home: &std::path::Path, args: &[&str]) -> (i32, Vec<Value>) {
        let mut env = std::collections::HashMap::new();
        env.insert("HOME".into(), home.to_string_lossy().into_owned());
        env.insert("USERPROFILE".into(), home.to_string_lossy().into_owned());
        let (mut io, cap) = Io::captured("", cwd.to_path_buf(), env);
        let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let engines = Engines {
            html: &MissingHtmlEngine,
            url: None,
        };
        let code = run_detect(&argv, &mut io, &engines);
        let stdout = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
        let parsed: Vec<Value> = if stdout.trim().is_empty() {
            Vec::new()
        } else {
            serde_json::from_str(&stdout).expect("valid JSON findings")
        };
        (code, parsed)
    }

    #[test]
    fn detect_uses_nearest_project_config_when_run_from_parent_folder() {
        let root = std::env::temp_dir().join(format!(
            "impeccable-nearest-cfg-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        let workspace = root.join("workspace");
        let repo_a = workspace.join("repo-a");
        let repo_b = workspace.join("repo-b");
        std::fs::create_dir_all(home.join(".impeccable")).unwrap();
        std::fs::create_dir_all(repo_a.join(".git")).unwrap();
        std::fs::create_dir_all(repo_a.join(".impeccable")).unwrap();
        std::fs::create_dir_all(repo_a.join("src")).unwrap();
        std::fs::create_dir_all(repo_b.join(".git")).unwrap();
        std::fs::create_dir_all(repo_b.join("src")).unwrap();

        // $HOME/.impeccable/config.json must never act as a project config.
        std::fs::write(
            home.join(".impeccable/config.json"),
            r#"{"detector":{"ignoreRules":["overused-font","side-tab"]}}"#,
        )
        .unwrap();

        let slop_css = "body { font-family: 'Inter', sans-serif; }\n.card { border-left: 4px solid #6366f1; border-radius: 8px; }\n";
        std::fs::write(repo_a.join("src/app.css"), slop_css).unwrap();
        std::fs::write(repo_a.join("src/ignored.css"), slop_css).unwrap();
        std::fs::write(repo_b.join("src/app.css"), slop_css).unwrap();

        // repo-a ignores overused-font, side-tab, and src/ignored.css.
        std::fs::write(
            repo_a.join(".impeccable/config.json"),
            r#"{"detector":{"ignoreRules":["overused-font","side-tab"],"ignoreFiles":["src/ignored.css"]}}"#,
        )
        .unwrap();

        // 1. Single-file detect from parent folder matches running inside repo-a: 0 findings.
        let (code_a_inside, findings_a_inside) =
            run_detect_json(&repo_a, &home, &["--json", "src/app.css"]);
        let (code_a_parent, findings_a_parent) =
            run_detect_json(&workspace, &home, &["--json", "repo-a/src/app.css"]);
        assert_eq!(code_a_inside, 0, "{findings_a_inside:?}");
        assert_eq!(code_a_parent, 0, "{findings_a_parent:?}");
        assert!(findings_a_parent.is_empty(), "{findings_a_parent:?}");

        // 2. Relative ignoreFiles in repo-a/.impeccable/config.json applies relative to repo-a.
        let (code_ign, findings_ign) =
            run_detect_json(&workspace, &home, &["--json", "repo-a/src/ignored.css"]);
        assert_eq!(code_ign, 0, "{findings_ign:?}");
        assert!(findings_ign.is_empty());

        // 3. Directory detect of workspace from parent applies repo-a's config to repo-a only,
        // while repo-b (no config) still reports its findings.
        let (code_all, findings_all) = run_detect_json(&workspace, &home, &["--json", "."]);
        assert_eq!(code_all, 2, "{findings_all:?}");
        assert!(
            findings_all
                .iter()
                .all(|f| f["file"].as_str().unwrap_or("").contains("repo-b")),
            "expected only repo-b findings, got: {findings_all:?}"
        );
        assert!(!findings_all.is_empty());

        // 4. Parent folder config applies only as fallback for repo-b (no closer config),
        // while repo-a's closer config still wins over parent's config.
        std::fs::create_dir_all(workspace.join(".impeccable")).unwrap();
        std::fs::write(
            workspace.join(".impeccable/config.json"),
            r#"{"detector":{"ignoreRules":["overused-font"]}}"#,
        )
        .unwrap();
        let (_, findings_fallback) = run_detect_json(&workspace, &home, &["--json", "."]);
        assert!(
            findings_fallback
                .iter()
                .all(|f| f["file"].as_str().unwrap_or("").contains("repo-b")),
            "repo-a closer config must keep suppressing side-tab: {findings_fallback:?}"
        );
        assert!(
            findings_fallback
                .iter()
                .all(|f| f["antipattern"].as_str() != Some("overused-font")),
            "workspace fallback config must apply to repo-b: {findings_fallback:?}"
        );
        assert!(
            findings_fallback
                .iter()
                .any(|f| f["antipattern"].as_str() == Some("side-tab")),
            "repo-b should still report side-tab: {findings_fallback:?}"
        );

        // 5. --no-config disables both closer and fallback configs.
        let (code_no_cfg, findings_no_cfg) =
            run_detect_json(&workspace, &home, &["--json", "--no-config", "repo-a/src/app.css"]);
        assert_eq!(code_no_cfg, 2);
        assert!(!findings_no_cfg.is_empty());

        // 6. Directory walk from parent picks up custom extensions declared only in a nested repo.
        let repo_c = workspace.join("repo-c");
        std::fs::create_dir_all(repo_c.join(".git")).unwrap();
        std::fs::create_dir_all(repo_c.join(".impeccable")).unwrap();
        std::fs::create_dir_all(repo_c.join("views")).unwrap();
        std::fs::write(
            repo_c.join(".impeccable/config.json"),
            r#"{"detector":{"extensions":[{"ext":".html.erb","engine":"text"}]}}"#,
        )
        .unwrap();
        std::fs::write(
            repo_c.join("views/card.html.erb"),
            "<style>.title { background: linear-gradient(90deg, #f472b6, #a78bfa); -webkit-background-clip: text; color: transparent; }</style><h1 class=\"title\">Hi</h1>\n",
        )
        .unwrap();
        let (_, findings_ext) = run_detect_json(&workspace, &home, &["--json", "."]);
        assert!(
            findings_ext
                .iter()
                .any(|f| f["file"].as_str().unwrap_or("").contains("card.html.erb")),
            "directory scan from parent must include nested custom extensions: {findings_ext:?}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod element_cli_tests {
    use super::*;
    use crate::element_measure::*;
    use crate::engines::{MissingHtmlEngine, UrlEngine};

    struct MockUrl;
    impl UrlEngine for MockUrl {
        fn detect_url(&self, _url: &str, _options: &ScanOptions) -> Result<Vec<Finding>, EngineError> {
            Ok(Vec::new())
        }
        fn measure_element_url(
            &self,
            url: &str,
            selector: &str,
            options: &ScanOptions,
        ) -> Result<ElementMeasure, EngineError> {
            if selector == ".missing" {
                return Err(EngineError::new(format!(
                    "No element matched selector \"{selector}\" on {url}"
                )));
            }
            let (w, h) = options.viewport.unwrap_or((1280, 800));
            Ok(ElementMeasure {
                url: url.to_string(),
                selector: selector.to_string(),
                matched_count: 1,
                viewport: ViewportSize { width: w, height: h },
                element: ElementIdentity {
                    tag: "button".into(),
                    role: Some("button".into()),
                    label: Some("Save".into()),
                    selector: "button.cta".into(),
                    rect: ElementBox { x: 10.0, y: 20.0, width: 88.0, height: 44.0 },
                },
                target_size: TargetSizeReport {
                    rect: ElementBox { x: 10.0, y: 20.0, width: 88.0, height: 44.0 },
                    interactive: true,
                    meets_24px: true,
                    meets_44px: true,
                    interactive_children: Vec::new(),
                    truncated: false,
                },
                contrast: ContrastReport {
                    run_count: 1,
                    failing_count: 0,
                    unmeasured_count: 0,
                    min_ratio: Some(7.5),
                    runs: vec![ContrastRun {
                        text: "Save".into(),
                        selector: "button.cta".into(),
                        ratio: Some(7.5),
                        fg: "#ffffff".into(),
                        bg: Some("#0b5fff".into()),
                        font_size_px: 15.0,
                        font_weight: 600,
                        large_text: false,
                        aa_threshold: 4.5,
                        passes_aa: Some(true),
                        has_background_image: false,
                        unmeasured: false,
                        unmeasured_reason: None,
                    }],
                    truncated: false,
                },
                focus: FocusReport {
                    focusable_count: 1,
                    missing_visible_focus_count: 0,
                    entries: vec![FocusEntry {
                        selector: "button.cta".into(),
                        tag: "button".into(),
                        role: Some("button".into()),
                        label: Some("Save".into()),
                        focus_visible_changed: true,
                        focus_changed: false,
                        outline_suppressed: false,
                        indicators: vec!["outline: 2px solid #0b5fff (offset 2px)".into()],
                        outline: "2px solid #0b5fff (offset 2px)".into(),
                        box_shadow: "none".into(),
                        unmeasured: false,
                    }],
                    truncated: false,
                    note: None,
                },
                notes: Vec::new(),
            })
        }
    }

    fn run_args(args: &[&str]) -> (i32, String, String) {
        let dir = std::env::temp_dir();
        let (mut io, captured) = Io::captured_reader(
            Box::new(std::io::empty()),
            dir,
            std::collections::HashMap::new(),
        );
        let engines = Engines { html: &MissingHtmlEngine, url: Some(&MockUrl) };
        let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let code = run_detect(&argv, &mut io, &engines);
        let out = String::from_utf8(captured.stdout.borrow().clone()).unwrap();
        let err = String::from_utf8(captured.stderr.borrow().clone()).unwrap();
        (code, out, err)
    }

    #[test]
    fn element_flag_outputs_json_and_text_and_validates_errors() {
        let (code, out, err) = run_args(&[
            "--element", ".cta", "--viewport", "390x844", "--json", "http://localhost:5173",
        ]);
        assert_eq!(code, 0, "stderr: {err}");
        let v: serde_json::Value = serde_json::from_str(&out).expect("valid json");
        assert_eq!(v["viewport"]["width"], 390);
        assert_eq!(v["viewport"]["height"], 844);
        assert_eq!(v["contrast"]["minRatio"], 7.5);
        assert_eq!(v["focus"]["missingVisibleFocusCount"], 0);

        let (code, out, err) = run_args(&["--element=.cta", "http://localhost:5173"]);
        assert_eq!(code, 0, "stderr: {err}");
        assert!(out.contains("Target size:"), "{out}");
        assert!(out.contains("Contrast (1 runs"), "{out}");
        assert!(out.contains("Focus (1 focusable"), "{out}");

        let (code, _, err) = run_args(&["--element", ".missing", "http://localhost:5173"]);
        assert_eq!(code, 1);
        assert!(err.contains("No element matched selector"), "{err}");

        let (code, _, err) = run_args(&["--element", "http://localhost:5173"]);
        assert_eq!(code, 1);
        assert!(err.contains("requires exactly one URL"), "{err}");

        let (code, _, err) = run_args(&["--element", ".cta", "--changed", "http://localhost:5173"]);
        assert_eq!(code, 1);
        assert!(err.contains("cannot be combined"), "{err}");
        let (code, _, err) = run_args(&["--element", ".cta", "--changed=main", "http://localhost:5173"]);
        assert_eq!(code, 1);
        assert!(err.contains("cannot be combined"), "{err}");

        let (code, _, err) = run_args(&[
            "--element",
            ".cta",
            "--report-unused-ignores",
            "http://localhost:5173",
        ]);
        assert_eq!(code, 1);
        assert!(err.contains("cannot be combined"), "{err}");
    }
}
