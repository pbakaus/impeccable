//! `impeccable detect --gitlab` writes a GitLab Code Quality report and skips
//! the human-readable findings stream. A clean scan still writes `[]`.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::process::Command;

use impeccable_common::Io;
use impeccable_core::findings::{finding, Finding};
use impeccable_detect::cli::run_detect;
use impeccable_detect::engines::{EngineError, UrlEngine, UrlScan};
use impeccable_detect::{Engines, HtmlEngine, MissingHtmlEngine, ScanOptions};
use serde_json::Value;

struct CannedHtml(Vec<Finding>);

/// A URL / `--cdp` engine that reports the findings it was given, with `file`
/// set to the page URL (or the canned path, for an attached page).
struct CannedUrl {
    findings: Vec<Finding>,
    notes: Vec<String>,
    /// `file` stamped on a `--cdp` finding. A URL scan uses the target URL.
    cdp_file: String,
}

impl UrlEngine for CannedUrl {
    fn detect_url(&self, url: &str, _options: &ScanOptions) -> Result<Vec<Finding>, EngineError> {
        Ok(self
            .findings
            .iter()
            .map(|f| {
                let mut row = f.clone();
                row.file = url.to_string();
                row
            })
            .collect())
    }

    fn detect_url_scan(&self, url: &str, options: &ScanOptions) -> Result<UrlScan, EngineError> {
        Ok(UrlScan {
            findings: self.detect_url(url, options)?,
            notes: self.notes.clone(),
        })
    }

    fn detect_cdp_scan(
        &self,
        _endpoint: &impeccable_detect::cdp_endpoint::CdpEndpoint,
        _target: Option<&str>,
        _options: &ScanOptions,
    ) -> Result<UrlScan, EngineError> {
        Ok(UrlScan {
            findings: self
                .findings
                .iter()
                .map(|f| {
                    let mut row = f.clone();
                    row.file = self.cdp_file.clone();
                    row
                })
                .collect(),
            notes: self.notes.clone(),
        })
    }
}

impl HtmlEngine for CannedHtml {
    fn detect_html(
        &self,
        path: &str,
        _options: &ScanOptions,
        _stderr: &mut dyn Write,
    ) -> Result<Vec<Finding>, EngineError> {
        Ok(self
            .0
            .iter()
            .map(|f| {
                let mut row = f.clone();
                row.file = path.to_string();
                row
            })
            .collect())
    }
}

fn run_with(
    dir: &Path,
    args: &[&str],
    html: &dyn HtmlEngine,
    env: HashMap<String, String>,
) -> (i32, String, String) {
    run_engines(dir, args, html, None, env)
}

fn run_engines(
    dir: &Path,
    args: &[&str],
    html: &dyn HtmlEngine,
    url: Option<&dyn UrlEngine>,
    env: HashMap<String, String>,
) -> (i32, String, String) {
    let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let (mut io, cap) = Io::captured("", dir.to_path_buf(), env);
    let engines = Engines { html, url };
    let code = run_detect(&argv, &mut io, &engines);
    let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
    let err = String::from_utf8(cap.stderr.borrow().clone()).unwrap();
    (code, out, err)
}

fn stage_card(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(
        dir.join("card.html"),
        "<div style=\"border-left: 4px solid #ff0000; border-radius: 10px\">x</div>\n",
    )
    .unwrap();
}

fn gitlab(out: &str) -> Value {
    assert!(out.ends_with('\n'), "{out}");
    serde_json::from_str(out.trim_end()).unwrap_or_else(|e| panic!("{e}\n{out}"))
}

fn temp(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("impeccable-gitlab-{tag}-{}", std::process::id()))
}

#[test]
fn gitlab_writes_a_code_quality_report_to_stdout() {
    let dir = temp("ann");
    stage_card(&dir);
    let html = CannedHtml(vec![finding("side-tab", "", "border-left: 4px", 12.0)]);
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--gitlab", "card.html"],
        &html,
        HashMap::new(),
    );
    assert_eq!(code, 2, "{err}");
    assert!(err.is_empty(), "{err}");
    let report = gitlab(&out);
    let issue = &report[0];
    assert_eq!(issue["check_name"], "side-tab");
    assert_eq!(issue["severity"], "major");
    assert_eq!(issue["location"]["path"], "card.html");
    assert_eq!(issue["location"]["lines"]["begin"], 12);
    let description = issue["description"].as_str().unwrap();
    assert!(description.starts_with("side-tab: "), "{description}");
    assert!(description.contains("(border-left: 4px)"), "{description}");
    let fp = issue["fingerprint"].as_str().unwrap();
    assert_eq!(fp.len(), 32, "{fp}");
    assert!(fp.chars().all(|c| c.is_ascii_hexdigit()), "{fp}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn gitlab_severity_maps_advisory_to_info_and_catalog_error_to_major() {
    let dir = temp("sev");
    stage_card(&dir);
    let html = CannedHtml(vec![
        finding("side-tab", "", "bar", 1.0),
        finding("script-error", "", "TypeError: x", 9.0),
        finding("em-dash-overuse", "", "—", 2.0),
    ]);
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--gitlab", "card.html"],
        &html,
        HashMap::new(),
    );
    assert_eq!(code, 2, "{err}");
    let report = gitlab(&out);
    assert_eq!(report[0]["severity"], "major");
    assert_eq!(report[0]["check_name"], "side-tab");
    assert_eq!(report[1]["severity"], "major");
    assert_eq!(report[1]["check_name"], "script-error");
    assert_eq!(report[2]["severity"], "info");
    assert_eq!(report[2]["check_name"], "em-dash-overuse");
    // An advisory on its own does not fail the scan.
    let only = CannedHtml(vec![finding("em-dash-overuse", "", "—", 2.0)]);
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--gitlab", "card.html"],
        &only,
        HashMap::new(),
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(gitlab(&out)[0]["severity"], "info");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn gitlab_project_dir_relativizes_a_nested_cwd() {
    let dir = temp("ws");
    let nested = dir.join("packages").join("web");
    stage_card(&nested);
    let html = CannedHtml(vec![finding("side-tab", "", "snip", 1.0)]);
    let mut env = HashMap::new();
    env.insert("CI_PROJECT_DIR".into(), dir.to_string_lossy().into_owned());
    let (code, out, err) = run_with(
        &nested,
        &["--no-config", "--gitlab", "card.html"],
        &html,
        env,
    );
    assert_eq!(code, 2, "{err}");
    let report = gitlab(&out);
    assert_eq!(report[0]["location"]["path"], "packages/web/card.html");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn gitlab_keeps_a_url_and_a_cdp_page_as_the_path() {
    let dir = temp("url");
    std::fs::create_dir_all(&dir).unwrap();
    let url_engine = CannedUrl {
        findings: vec![finding("side-tab", "", "snip", 0.0)],
        notes: vec!["Capture note: the page was hidden.".into()],
        cdp_file: "https://app.example/page".into(),
    };
    let (code, out, err) = run_engines(
        &dir,
        &["--no-config", "--gitlab", "https://example.com/app"],
        &MissingHtmlEngine,
        Some(&url_engine),
        HashMap::new(),
    );
    assert_eq!(code, 2, "{err}");
    // A URL scan's notes stay off stdout. They are scan notes, and --gitlab
    // prints none of those.
    assert!(err.is_empty(), "{err}");
    assert!(!out.contains("Capture note"), "{out}");
    let report = gitlab(&out);
    assert_eq!(report[0]["location"]["path"], "https://example.com/app");
    assert_eq!(report[0]["location"]["lines"]["begin"], 1);

    let (code, out, err) = run_engines(
        &dir,
        &["--no-config", "--gitlab", "--cdp", "9222"],
        &MissingHtmlEngine,
        Some(&url_engine),
        HashMap::new(),
    );
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("Capture note: the page was hidden."), "{err}");
    assert!(!out.contains("Capture note"), "{out}");
    assert_eq!(
        gitlab(&out)[0]["location"]["path"],
        "https://app.example/page"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn gitlab_fingerprint_is_stable_across_a_line_move_and_distinct_per_snippet() {
    let dir = temp("fp");
    stage_card(&dir);
    let run = |snippet: &str, line: f64| {
        let html = CannedHtml(vec![finding("side-tab", "", snippet, line)]);
        let (code, out, err) = run_with(
            &dir,
            &["--no-config", "--gitlab", "card.html"],
            &html,
            HashMap::new(),
        );
        assert_eq!(code, 2, "{err}");
        gitlab(&out)[0]["fingerprint"].as_str().unwrap().to_string()
    };
    let at_one = run("border-left: 4px", 1.0);
    let moved = run("border-left: 4px", 40.0);
    let other = run("border-left: 8px", 1.0);
    assert_eq!(at_one, moved, "a pure line move keeps the fingerprint");
    assert_ne!(at_one, other, "a different snippet is a different finding");
    assert_eq!(at_one.len(), 32);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn gitlab_clean_scan_writes_an_empty_array() {
    let dir = temp("clean");
    stage_card(&dir);
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--gitlab", "card.html"],
        &CannedHtml(vec![]),
        HashMap::new(),
    );
    assert_eq!(code, 0, "{err}");
    assert!(err.is_empty(), "{err}");
    assert_eq!(out, "[]\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn gitlab_changed_with_no_files_writes_an_empty_array() {
    let dir = temp("changed");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ok.css"), "body { margin: 0; }\n").unwrap();
    git(&dir, &["init", "-q"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "init"]);
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--gitlab", "--changed"],
        &CannedHtml(vec![]),
        HashMap::new(),
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "[]\n");
    assert!(!err.contains("No changed UI files"), "{err}");
    std::fs::remove_dir_all(&dir).unwrap();
}

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
        ])
        .args([
            "-c",
            "user.email=test@example.com",
            "-c",
            "user.name=Test",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        status.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&status.stderr)
    );
}

/// GitLab collects `artifacts:reports` from a failed job, so a report from a
/// partial scan would show the unscanned file's findings as fixed. Nothing is
/// written, even though the scanned file had a finding.
#[test]
fn gitlab_partial_scan_exits_1_with_no_report() {
    let dir = temp("partial");
    stage_card(&dir);
    let html = CannedHtml(vec![finding("side-tab", "", "snip", 1.0)]);
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--gitlab", "card.html", "missing.html"],
        &html,
        HashMap::new(),
    );
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("cannot access"), "{err}");
    assert_eq!(out, "");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn gitlab_missing_file_exits_1_with_no_report() {
    // An empty report would resolve the merge request's open findings, so a
    // scan that did not run writes nothing (#1713).
    let dir = temp("miss");
    std::fs::create_dir_all(&dir).unwrap();
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--gitlab", "missing.html"],
        &MissingHtmlEngine,
        HashMap::new(),
    );
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("cannot access"), "{err}");
    assert_eq!(out, "");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn gitlab_clean_file_next_to_a_missing_one_writes_no_report() {
    let dir = temp("clean-miss");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ok.css"), "a { color: inherit; }\n").unwrap();
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--gitlab", "ok.css", "missing.html"],
        &MissingHtmlEngine,
        HashMap::new(),
    );
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("cannot access"), "{err}");
    assert_eq!(out, "");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn gitlab_conflicts_with_the_other_output_modes() {
    let dir = temp("conflict");
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        (
            &["--gitlab", "--json", "card.html"][..],
            "Error: --gitlab cannot be used with --json\n",
        ),
        (
            &["--gitlab", "--github", "card.html"][..],
            "Error: --gitlab cannot be used with --github\n",
        ),
        (
            &["--gitlab", "--sarif", "card.html"][..],
            "Error: --gitlab cannot be used with --sarif\n",
        ),
        (
            &["--list-rules", "--gitlab"][..],
            "Error: --gitlab writes a Code Quality report of scan findings and cannot be used with --list-rules\n",
        ),
        (
            &["--list-rules", "--gitlab", "--json"][..],
            "Error: --gitlab writes a Code Quality report of scan findings and cannot be used with --list-rules\n",
        ),
    ];
    for (args, message) in cases {
        let (code, out, err) = run_with(&dir, args, &MissingHtmlEngine, HashMap::new());
        assert_eq!(code, 1, "{args:?} {err}");
        assert!(out.is_empty(), "{args:?} {out}");
        assert_eq!(err, message, "{args:?}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn gitlab_conflicts_with_wiring_modes() {
    let dir = temp("wiring");
    std::fs::create_dir_all(&dir).unwrap();
    for mode in ["--before", "--kept"] {
        let (code, out, err) = run_with(
            &dir,
            &[mode, "--gitlab", "page.html"],
            &MissingHtmlEngine,
            HashMap::new(),
        );
        assert_eq!(code, 1, "{mode} {err}");
        assert!(out.is_empty(), "{out}");
        assert_eq!(
            err,
            format!("Error: {mode} works on local HTML files and cannot be used with --gitlab\n")
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn gitlab_conflicts_with_element() {
    let dir = temp("element");
    std::fs::create_dir_all(&dir).unwrap();
    let (code, out, err) = run_with(
        &dir,
        &["--element", ".cta", "--gitlab", "http://localhost:5173"],
        &MissingHtmlEngine,
        HashMap::new(),
    );
    assert_eq!(code, 1, "{err}");
    assert!(out.is_empty(), "{out}");
    assert_eq!(err, "Error: --element cannot be combined with --gitlab\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn gitlab_help_wins() {
    let (code, out, err) = run_with(
        Path::new("/tmp"),
        &[
            "--gitlab",
            "--json",
            "--github",
            "--sarif",
            "--list-rules",
            "--help",
        ],
        &MissingHtmlEngine,
        HashMap::new(),
    );
    assert_eq!(code, 0, "{err}");
    assert!(err.is_empty(), "{err}");
    assert!(out.starts_with("Usage: impeccable detect"));
    assert!(out.contains("--gitlab"));
    assert!(out.contains("Code Quality"));
    assert!(!out.contains("\"check_name\""));
}

#[test]
fn gitlab_quiet_still_writes_the_report() {
    let dir = temp("quiet");
    stage_card(&dir);
    let html = CannedHtml(vec![finding("side-tab", "", "snip", 4.0)]);
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--gitlab", "--quiet", "card.html"],
        &html,
        HashMap::new(),
    );
    assert_eq!(code, 2, "{err}");
    assert!(err.is_empty(), "{err}");
    assert_eq!(gitlab(&out)[0]["location"]["lines"]["begin"], 4);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn gitlab_no_advisory_drops_info() {
    let dir = temp("adv");
    stage_card(&dir);
    let html = CannedHtml(vec![
        finding("side-tab", "", "primary", 1.0),
        finding("em-dash-overuse", "", "—", 2.0),
    ]);
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--gitlab", "--no-advisory", "card.html"],
        &html,
        HashMap::new(),
    );
    assert_eq!(code, 2, "{err}");
    let report = gitlab(&out);
    assert_eq!(report.as_array().unwrap().len(), 1);
    assert_eq!(report[0]["check_name"], "side-tab");
    assert!(!out.contains("em-dash-overuse"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn gitlab_skips_the_regex_only_note() {
    let dir = temp("regex");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("probe.astro"), "<p>ok</p>\n").unwrap();
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--gitlab", "probe.astro"],
        &MissingHtmlEngine,
        HashMap::new(),
    );
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("regex matching only"), "{err}");
    assert_eq!(out, "[]\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

fn stage_framework_dir(tag: &str) -> std::path::PathBuf {
    let dir = temp(&format!("fw-{tag}"));
    stage_card(&dir);
    std::fs::write(
        dir.join("next.config.js"),
        "module.exports = { port: 59871 };\n",
    )
    .unwrap();
    dir
}

#[test]
fn gitlab_skips_the_framework_note() {
    let dir = stage_framework_dir("gitlab");
    let (code, _out, err) = run_with(
        &dir,
        &["--no-config", "--gitlab", "."],
        &CannedHtml(vec![]),
        HashMap::new(),
    );
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("project detected"), "{err}");
    assert!(!err.contains("dev server detected"), "{err}");
    std::fs::remove_dir_all(&dir).unwrap();
}

fn run_tty(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let (mut io, cap) = Io::captured("", dir.to_path_buf(), HashMap::new());
    io.stdin_is_tty = true;
    let html = CannedHtml(vec![]);
    let engines = Engines {
        html: &html,
        url: None,
    };
    let code = run_detect(&argv, &mut io, &engines);
    let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
    let err = String::from_utf8(cap.stderr.borrow().clone()).unwrap();
    (code, out, err)
}

#[test]
fn gitlab_skips_the_large_scan_prompt() {
    let dir = temp("many");
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..501 {
        std::fs::write(dir.join(format!("f{i}.css")), "body { margin: 0; }\n").unwrap();
    }
    let (code, _out, err) = run_tty(&dir, &["--no-config", "--gitlab", "."]);
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("Found 501 files"), "{err}");
    assert!(!err.contains("Continue?"), "{err}");
    std::fs::remove_dir_all(&dir).unwrap();
}
