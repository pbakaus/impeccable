//! `impeccable distill-fix`: deterministic, zero-token slop rewriter.
//!
//! Hidden engine verb that removes mechanical AI-slop patterns through the
//! engine's own HTML5 parse, CSS Syntax Level 3 tokenizer, and cascade — never
//! via raw-text regexes, and never without proving a rewrite is safe.
//!
//! Defaults to `--dry-run` (prints a unified diff and structured outcome; never
//! mutates files unless `--write` is explicitly passed).

pub mod css_spans;
pub mod edit;
pub mod guards;
pub mod html_spans;
pub mod rewrite_css;
pub mod rewrite_html;
pub mod rewrite_jsx;

use crate::edit::{apply_span_edits, unified_diff, FileOutcome, RunOutcome, RunSummary};
use impeccable_common::Io;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const USAGE: &str = "\
Usage: impeccable distill-fix <path...> [options]

Deterministically rewrites mechanical AI-slop findings across HTML, CSS, JSX,
TSX, Vue, and Svelte source files. Defaults to dry-run (never edits without
--write).

Options:
  --dry-run        Preview unified diffs without modifying files (default)
  --write          Apply rewrites in place
  --rule <id>      Restrict to one or more rule IDs (repeatable or comma-separated)
  --json           Output structured JSON outcome
  -h, --help       Show this help
";

const SUPPORTED_EXTS: &[&str] = &["html", "htm", "css", "jsx", "tsx", "vue", "svelte"];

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
}

/// CLI entry point for `impeccable distill-fix`.
pub fn run(args: &[String], io: &mut Io) -> i32 {
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut write = false;
    let mut explicit_dry_run = false;
    let mut rules: HashSet<String> = HashSet::new();
    let mut json = false;

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                io.out(USAGE);
                return 0;
            }
            "--dry-run" => {
                explicit_dry_run = true;
            }
            "--write" | "--apply" => {
                write = true;
            }
            "--json" => {
                json = true;
            }
            "--rule" => {
                i += 1;
                let Some(val) = args.get(i) else {
                    io.err("distill-fix: --rule requires a rule id\n");
                    return 1;
                };
                for part in val.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() {
                        rules.insert(trimmed.to_string());
                    }
                }
            }
            arg if arg.starts_with("--rule=") => {
                let val = &arg["--rule=".len()..];
                for part in val.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() {
                        rules.insert(trimmed.to_string());
                    }
                }
            }
            arg if arg.starts_with('-') => {
                io.err(&format!("distill-fix: unknown option \"{arg}\"\n"));
                return 1;
            }
            target => {
                let p = PathBuf::from(target);
                let resolved = if p.is_absolute() { p } else { io.cwd.join(p) };
                paths.push(resolved);
            }
        }
        i += 1;
    }

    if explicit_dry_run {
        write = false;
    }

    if paths.is_empty() {
        io.err("distill-fix: provide at least one file or directory path\n");
        io.err(USAGE);
        return 1;
    }

    let opts = DistillOptions {
        paths,
        write,
        rules: (!rules.is_empty()).then_some(rules),
        json,
    };

    match execute(&opts) {
        Ok(outcome) => {
            if opts.json {
                let text = serde_json::to_string_pretty(&outcome).unwrap_or_else(|_| "{}".into());
                io.out(&format!("{text}\n"));
            } else {
                render_text_outcome(&outcome, io);
            }
            0
        }
        Err(msg) => {
            io.err(&format!("distill-fix: {msg}\n"));
            1
        }
    }
}

pub fn execute(opts: &DistillOptions) -> Result<RunOutcome, String> {
    let mut files_to_scan: Vec<PathBuf> = Vec::new();
    for p in &opts.paths {
        if !p.exists() {
            return Err(format!("path not found: {}", p.display()));
        }
        collect_files(p, &mut files_to_scan)?;
    }
    files_to_scan.sort();
    files_to_scan.dedup();

    let mut outcomes = Vec::with_capacity(files_to_scan.len());
    let mut summary = RunSummary {
        files_scanned: files_to_scan.len(),
        ..Default::default()
    };

    for file in files_to_scan {
        let outcome = process_file(&file, opts.rules.as_ref(), opts.write)?;
        if outcome.changed {
            summary.files_changed += 1;
        }
        summary.total_edits += outcome.edits.len();
        summary.total_skipped += outcome.skipped.len();
        for e in &outcome.edits {
            *summary.edits_by_rule.entry(e.rule.clone()).or_insert(0) += 1;
        }
        for s in &outcome.skipped {
            *summary.skipped_by_rule.entry(s.rule.clone()).or_insert(0) += 1;
        }
        outcomes.push(outcome);
    }

    Ok(RunOutcome {
        dry_run: !opts.write,
        files: outcomes,
        summary,
    })
}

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
        let p = entry.path();
        if p.is_dir() {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if SKIP_DIRS.contains(&name) {
                continue;
            }
            collect_files(&p, out)?;
        } else if is_supported_file(&p) {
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
    let (raw_edits, skipped) = match ext {
        "html" | "htm" | "vue" | "svelte" => {
            rewrite_html::rewrite_html_file(source, path_str, rules)
        }
        "css" => rewrite_css::rewrite_css_file(source, rules),
        "jsx" | "tsx" => rewrite_jsx::rewrite_jsx_file(source, rules),
        _ => (Vec::new(), Vec::new()),
    };

    let (rewritten, applied) = apply_span_edits(source, raw_edits);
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

fn process_file(
    path: &Path,
    rules: Option<&HashSet<String>>,
    write: bool,
) -> Result<FileOutcome, String> {
    let source = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let path_str = path.to_string_lossy().into_owned();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let (rewritten, outcome) = process_source(&source, &path_str, &ext, rules);
    if write && outcome.changed {
        std::fs::write(path, &rewritten)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    Ok(outcome)
}

fn render_text_outcome(outcome: &RunOutcome, io: &mut Io) {
    for f in &outcome.files {
        if !f.diff.is_empty() {
            io.out(&f.diff);
        }
    }

    let any_changes = outcome.files.iter().any(|f| !f.edits.is_empty());
    let any_skipped = outcome.files.iter().any(|f| !f.skipped.is_empty());

    if any_changes {
        io.out("\nCHANGED:\n");
        for f in &outcome.files {
            for e in &f.edits {
                io.out(&format!(
                    "  [{}] {}:{} ({}) {}\n",
                    e.rule, f.path, e.line, e.action, e.detail
                ));
            }
        }
    }

    if any_skipped {
        io.out("\nSKIPPED (needs judgment or protected):\n");
        for f in &outcome.files {
            for s in &f.skipped {
                io.out(&format!(
                    "  [{}] {}:{} skipped — {} ({})\n",
                    s.rule, f.path, s.line, s.reason, s.snippet
                ));
            }
        }
    }

    let mode = if outcome.dry_run {
        "dry-run (pass --write to apply)"
    } else {
        "applied"
    };
    io.out(&format!(
        "\nSUMMARY ({mode}): {} file(s) scanned, {} changed, {} edit(s), {} skipped\n",
        outcome.summary.files_scanned,
        outcome.summary.files_changed,
        outcome.summary.total_edits,
        outcome.summary.total_skipped
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_run_defaults_to_true_and_never_mutates_file() {
        let dir = std::env::temp_dir().join(format!("distill-unit-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("sample.css");
        let original = ".hero-title {\n  background: linear-gradient(90deg, #6366f1, #ec4899);\n  -webkit-background-clip: text;\n  background-clip: text;\n  -webkit-text-fill-color: transparent;\n}\n";
        std::fs::write(&file, original).unwrap();

        let (mut io, cap) = Io::captured("", dir.clone(), std::collections::HashMap::new());
        let code = run(&[file.to_string_lossy().into_owned()], &mut io);
        assert_eq!(code, 0);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
        let stdout = String::from_utf8_lossy(&cap.stdout.borrow()).into_owned();
        assert!(stdout.contains("--- a/"), "expected unified diff: {stdout}");
        assert!(stdout.contains("dry-run (pass --write to apply)"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rule_filter_restricts_rewrites_to_requested_rule() {
        let css = ".card {\n  border: 1px solid #ccc;\n  border-left: 4px solid #6366f1;\n  border-radius: 10px;\n  box-shadow: 0 0 24px rgba(99, 102, 241, 0.5);\n}\n";
        let only_glow: HashSet<String> = ["dark-glow".to_string()].into_iter().collect();
        let (out, outcome) = process_source(css, "sample.css", "css", Some(&only_glow));
        assert!(outcome.changed);
        assert!(out.contains("border-left: 4px solid #6366f1;"));
        assert!(!out.contains("box-shadow:"));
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
    fn informational_eyebrow_is_skipped_while_boilerplate_is_removed() {
        let html = r#"<!doctype html><html><head><style>
h1 { font-size: 56px; }
.eb { font-size: 12px; text-transform: uppercase; letter-spacing: 0.16em; }
</style></head><body>
<section><span class="eb">AI-Powered Platform</span><h1>Fast Builds</h1></section>
<section><span class="eb">Python library · MIT licensed</span><h1>Brinepool</h1></section>
</body></html>"#;
        let (out, outcome) = process_source(html, "eyebrow.html", "html", None);
        assert!(outcome.changed);
        assert!(!out.contains("AI-Powered Platform"));
        assert!(out.contains("Python library · MIT licensed"));
        assert!(outcome.skipped.iter().any(|s| s.rule == "hero-eyebrow-chip"));
    }

    #[test]
    fn em_dash_rewrite_preserves_code_quotes_and_attributions() {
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
        assert!(outcome.changed);
        assert!(out.contains("<p>One, two, three.</p>"));
        assert!(out.contains("<p>Alpha (beta, gamma) delta.</p>"));
        assert!(out.contains("<code>a — b — c</code>"));
        assert!(out.contains("<blockquote>Quote — Author</blockquote>"));
        assert!(out.contains("<footer>— Jane Doe</footer>"));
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
}
