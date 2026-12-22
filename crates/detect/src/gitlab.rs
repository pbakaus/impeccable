//! GitLab Code Quality for `impeccable detect --gitlab`.
//!
//! One JSON array on stdout, one object per finding, in the shape GitLab's
//! merge-request widget reads from `artifacts:reports:codequality`
//! (`app/validators/json_schemas/codequality_report_format.json`). A clean
//! scan still writes `[]`: GitLab compares reports by `fingerprint`, and a
//! missing artifact leaves the previous findings in place.
//!
//! The fingerprint is the same identity design health uses
//! (`crates/account/src/health.rs`): SHA-256 over the length-prefixed rule,
//! the repo-relative path and the snippet with its whitespace collapsed, the
//! first 32 hex characters. The line is left out, so a finding that only
//! moves is not "fixed" on one line and "new" on another. GitLab folds
//! issues that share a fingerprint into one, so a second copy of the same
//! rule, path and snippet adds its copy number (2, 3, ...) as a fourth part.

use std::collections::HashMap;

use impeccable_core::findings::Finding;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::github_annotations::{annotation_file, is_advisory};

pub const GITLAB_JSON_CONFLICT: &str = "Error: --gitlab cannot be used with --json\n";
pub const GITLAB_GITHUB_CONFLICT: &str = "Error: --gitlab cannot be used with --github\n";
pub const GITLAB_SARIF_CONFLICT: &str = "Error: --gitlab cannot be used with --sarif\n";
pub const GITLAB_LIST_RULES_CONFLICT: &str =
    "Error: --gitlab writes a Code Quality report of scan findings and cannot be used with --list-rules\n";

/// One Code Quality report. Pretty-printed, no trailing newline (the caller adds it).
pub fn format_gitlab(findings: &[Finding], cwd: &str, project_dir: Option<&str>) -> String {
    // Copies of one rule, path and snippet, counted in scan order.
    let mut copies: HashMap<(String, String, String), u64> = HashMap::new();
    let issues: Vec<Value> = findings
        .iter()
        .map(|finding| {
            let path = reported_path(finding, cwd, project_dir);
            let check_name = check_name(finding);
            let copy = copies
                .entry((check_name.clone(), path.clone(), collapse(&finding.snippet)))
                .or_default();
            *copy += 1;
            issue(finding, path, check_name, *copy)
        })
        .collect();
    serde_json::to_string_pretty(&issues).unwrap_or_else(|_| "[]".into())
}

fn issue(finding: &Finding, path: String, check_name: String, copy: u64) -> Value {
    let fingerprint = fingerprint(&check_name, &path, &finding.snippet, copy);
    json!({
        "description": description(finding, &check_name),
        "check_name": check_name,
        "fingerprint": fingerprint,
        "severity": severity(finding),
        "location": {
            "path": path,
            "lines": { "begin": begin_line(finding.line) },
        },
    })
}

/// `<antipattern>: <description> (<snippet>)`. An empty description or snippet
/// is left out, and an id no rule carries becomes `impeccable`, so GitLab's
/// `minLength: 1` on `description` still holds.
fn description(finding: &Finding, check_name: &str) -> String {
    match (finding.description.is_empty(), finding.snippet.is_empty()) {
        (false, false) => format!(
            "{check_name}: {} ({})",
            finding.description, finding.snippet
        ),
        (false, true) => format!("{check_name}: {}", finding.description),
        (true, false) => format!("{check_name}: ({})", finding.snippet),
        (true, true) => check_name.to_string(),
    }
}

fn check_name(finding: &Finding) -> String {
    if finding.antipattern.is_empty() {
        "impeccable".to_string()
    } else {
        finding.antipattern.clone()
    }
}

/// Advisory is `info`. A primary finding is `major`, unless the catalog
/// itself carries a severity: `error` stays `major` and `warning` is `minor`.
/// A rule with no catalog severity (the finding then says `warning`) stays
/// `major`: that default is not the catalog speaking.
fn severity(finding: &Finding) -> &'static str {
    if is_advisory(finding) {
        return "info";
    }
    catalog_severity_label(
        impeccable_core::registry::get_ap(&finding.antipattern).and_then(|rule| rule.severity),
    )
}

/// The catalog half of [`severity`]. A `warning` row (no built-in has one;
/// a rule pack can) is `minor`; everything else a primary finding carries is
/// `major`.
fn catalog_severity_label(severity: Option<&str>) -> &'static str {
    match severity {
        Some("error") => "major",
        Some("warning") => "minor",
        _ => "major",
    }
}

/// Relative to `CI_PROJECT_DIR` when that is a prefix, else cwd. The same
/// path `--github` writes, with the project dir in place of `GITHUB_WORKSPACE`.
/// A URL (and a `--cdp` page URL) is kept. GitLab requires a non-empty path;
/// a finding with no file is reported at `.`.
fn reported_path(finding: &Finding, cwd: &str, project_dir: Option<&str>) -> String {
    let path = annotation_file(&finding.file, cwd, project_dir);
    if path.is_empty() {
        ".".to_string()
    } else {
        path
    }
}

/// `lines.begin` is at least 1. A finding with no line is anchored at line 1
/// rather than omitted: the schema rejects a begin below 1, and dropping the
/// key would drop the finding from the widget.
fn begin_line(line: f64) -> u32 {
    if line.is_finite() && line >= 1.0 && line <= u32::MAX as f64 {
        line.floor() as u32
    } else {
        1
    }
}

fn collapse(snippet: &str) -> String {
    snippet.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// SHA-256 over length-prefixed parts, first 16 bytes as hex (32 characters).
/// The first copy matches `health.rs`: the line is not a part. Copy 2 and
/// later add the copy number, so GitLab keeps each one. Copies are numbered
/// in scan order, so removing one of two copies reports one as fixed.
fn fingerprint(rule: &str, path: &str, snippet: &str, copy: u64) -> String {
    let snippet = collapse(snippet);
    let copy = (copy > 1).then(|| copy.to_string());
    let mut parts = vec![rule, path, snippet.as_str()];
    if let Some(copy) = &copy {
        parts.push(copy);
    }
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update((part.len() as u64).to_be_bytes());
        hasher.update(part.as_bytes());
    }
    let digest: [u8; 32] = hasher.finalize().into();
    hex(&digest[..16])
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use impeccable_core::findings::finding;

    fn parse(findings: &[Finding], project_dir: Option<&str>) -> Value {
        let text = format_gitlab(findings, "/repo", project_dir);
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
    }

    /// GitLab's Code Quality schema: a JSON array. Each issue needs
    /// `description`, `check_name`, `fingerprint` and `severity`
    /// (`info` | `minor` | `major` | `critical` | `blocker`), plus
    /// `location.path` and `location.lines.begin` >= 1. Extra keys are
    /// refused: the schema sets `additionalProperties` to false.
    fn assert_code_quality(report: &Value) {
        let items = report
            .as_array()
            .unwrap_or_else(|| panic!("not an array: {report}"));
        for item in items {
            let obj = item
                .as_object()
                .unwrap_or_else(|| panic!("not an object: {item}"));
            let keys: Vec<&str> = obj.keys().map(String::as_str).collect();
            assert_eq!(
                keys,
                [
                    "description",
                    "check_name",
                    "fingerprint",
                    "severity",
                    "location"
                ]
            );
            for key in ["description", "check_name", "fingerprint"] {
                let text = item[key].as_str().unwrap_or_else(|| panic!("{key}"));
                assert!(!text.is_empty(), "{key} empty");
            }
            assert!(
                matches!(
                    item["severity"].as_str(),
                    Some("info" | "minor" | "major" | "critical" | "blocker")
                ),
                "{}",
                item["severity"]
            );
            let location = item["location"].as_object().expect("location");
            let loc_keys: Vec<&str> = location.keys().map(String::as_str).collect();
            assert_eq!(loc_keys, ["path", "lines"]);
            assert!(!item["location"]["path"].as_str().unwrap().is_empty());
            let lines = item["location"]["lines"].as_object().expect("lines");
            assert_eq!(
                lines.keys().map(String::as_str).collect::<Vec<_>>(),
                ["begin"]
            );
            let begin = item["location"]["lines"]["begin"].as_u64().expect("begin");
            assert!(begin >= 1, "{begin}");
            let fp = item["fingerprint"].as_str().unwrap();
            assert_eq!(fp.len(), 32, "{fp}");
            assert!(
                fp.chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
                "{fp}"
            );
        }
    }

    #[test]
    fn report_matches_the_code_quality_schema_and_the_description_shape() {
        let findings = vec![
            finding("side-tab", "/repo/src/card.html", "border-left: 4px", 12.0),
            finding("em-dash-overuse", "copy.html", "—", 3.0),
            finding("script-error", "app.js", "TypeError: x", 8.0),
        ];
        let report = parse(&findings, None);
        assert_code_quality(&report);
        assert_eq!(report.as_array().unwrap().len(), 3);
        let side = &report[0];
        assert_eq!(side["check_name"], "side-tab");
        assert_eq!(side["severity"], "major");
        assert_eq!(side["location"]["path"], "src/card.html");
        assert_eq!(side["location"]["lines"]["begin"], 12);
        let description = side["description"].as_str().unwrap();
        assert!(description.starts_with("side-tab: "), "{description}");
        assert!(
            description.contains("A bar down one side of a rounded box"),
            "{description}"
        );
        assert!(
            description.ends_with(" (border-left: 4px)"),
            "{description}"
        );
        assert_eq!(report[1]["severity"], "info");
        assert_eq!(report[1]["check_name"], "em-dash-overuse");
        // Catalog severity `error` maps to major, the same label as a primary
        // rule that carries no severity of its own.
        assert_eq!(report[2]["severity"], "major");
        assert_eq!(report[2]["check_name"], "script-error");
    }

    #[test]
    fn catalog_warning_is_minor_and_a_default_warning_stays_major() {
        assert_eq!(
            severity(&finding("side-tab", "a.html", "s", 1.0)),
            "major",
            "no catalog severity: the finding's default warning is not minor"
        );
        assert_eq!(
            severity(&finding("script-error", "a.html", "s", 1.0)),
            "major"
        );
        assert_eq!(
            severity(&finding("em-dash-overuse", "a.html", "s", 1.0)),
            "info"
        );
        // No built-in carries catalog severity `warning`; rule packs can.
        // The match arm is the one [`severity`] calls.
        assert_eq!(super::catalog_severity_label(Some("warning")), "minor");
        assert_eq!(super::catalog_severity_label(Some("error")), "major");
        assert_eq!(super::catalog_severity_label(None), "major");
    }

    #[test]
    fn fingerprint_ignores_line_and_collapsed_whitespace_and_tracks_snippet() {
        let a = finding("side-tab", "/repo/src/card.html", "border-left: 4px", 1.0);
        let moved = finding("side-tab", "/repo/src/card.html", "border-left: 4px", 80.0);
        let spaced = finding("side-tab", "src/card.html", "border-left:   4px\n", 2.0);
        let other = finding("side-tab", "/repo/src/card.html", "border-left: 8px", 1.0);
        let elsewhere = finding("side-tab", "/repo/other.html", "border-left: 4px", 1.0);
        // One scan each: in one report these would be copies of each other.
        let fp = |f: Finding| {
            parse(&[f], None)[0]["fingerprint"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let base = fp(a);
        assert_eq!(base, fp(moved), "a moved line is the same finding");
        assert_eq!(
            base,
            fp(spaced),
            "whitespace and a relative path do not change it"
        );
        assert_ne!(
            base,
            fp(other),
            "a different snippet is a different finding"
        );
        assert_ne!(
            base,
            fp(elsewhere),
            "a different path is a different finding"
        );
        let mut other_rule = finding("side-tab", "/repo/src/card.html", "border-left: 4px", 1.0);
        other_rule.antipattern = "low-contrast".into();
        assert_ne!(base, fp(other_rule));
    }

    #[test]
    fn repeated_copies_get_distinct_fingerprints_numbered_in_scan_order() {
        let copy = |line: f64| finding("side-tab", "/repo/src/card.html", "border-left: 4px", line);
        let report = parse(&[copy(3.0), copy(9.0), copy(20.0)], None);
        assert_code_quality(&report);
        let fps: Vec<&str> = (0..3)
            .map(|i| report[i]["fingerprint"].as_str().unwrap())
            .collect();
        assert_ne!(fps[0], fps[1]);
        assert_ne!(fps[1], fps[2]);
        assert_ne!(fps[0], fps[2]);
        // The first copy keeps the single-finding fingerprint, and each copy
        // keeps its number when the lines move.
        let single = parse(&[copy(3.0)], None);
        assert_eq!(fps[0], single[0]["fingerprint"].as_str().unwrap());
        let moved = parse(&[copy(5.0), copy(40.0)], None);
        assert_eq!(fps[0], moved[0]["fingerprint"].as_str().unwrap());
        assert_eq!(fps[1], moved[1]["fingerprint"].as_str().unwrap());
        // A copy elsewhere in the scan does not shift another file's numbers.
        let mixed = parse(
            &[
                finding("side-tab", "/repo/other.html", "border-left: 4px", 1.0),
                copy(3.0),
                copy(9.0),
            ],
            None,
        );
        assert_eq!(fps[0], mixed[1]["fingerprint"].as_str().unwrap());
        assert_eq!(fps[1], mixed[2]["fingerprint"].as_str().unwrap());
    }

    #[test]
    fn project_dir_relativizes_a_nested_cwd_and_urls_stay_urls() {
        let nested = finding("side-tab", "src/card.html", "snip", 4.0);
        let report = parse(&[nested], Some("/repo"));
        // cwd is /repo, so the relative file is already repo-relative.
        assert_eq!(report[0]["location"]["path"], "src/card.html");

        let abs = finding("side-tab", "/repo/packages/web/src/card.html", "snip", 4.0);
        let report = parse(std::slice::from_ref(&abs), Some("/repo"));
        assert_eq!(report[0]["location"]["path"], "packages/web/src/card.html");

        let url = finding("side-tab", "https://example.com/x", "snip", 0.0);
        let report = parse(&[url], Some("/repo"));
        assert_eq!(report[0]["location"]["path"], "https://example.com/x");
        assert_eq!(report[0]["location"]["lines"]["begin"], 1);

        let cdp = finding("low-contrast", "cdp-target:abc", "snip", f64::NAN);
        let report = parse(&[cdp], Some("/repo"));
        assert_eq!(report[0]["location"]["path"], "cdp-target:abc");
        assert_eq!(report[0]["location"]["lines"]["begin"], 1);
    }

    #[test]
    fn empty_parts_still_satisfy_the_schema() {
        let mut bare = finding("side-tab", "", "", 0.0);
        bare.description.clear();
        bare.snippet.clear();
        bare.antipattern.clear();
        let report = parse(&[bare], None);
        assert_code_quality(&report);
        assert_eq!(report[0]["check_name"], "impeccable");
        assert_eq!(report[0]["description"], "impeccable");
        assert_eq!(report[0]["location"]["path"], ".");
        assert_eq!(report[0]["location"]["lines"]["begin"], 1);
        assert_eq!(format_gitlab(&[], "/repo", None), "[]");
    }

    #[test]
    fn a_runtime_advisory_demotion_is_info() {
        let mut demoted = finding("script-error", "app.js", "hydration", 2.0);
        demoted.severity = "advisory".into();
        demoted.advisory = Some(true);
        assert_eq!(severity(&demoted), "info");
    }
}
