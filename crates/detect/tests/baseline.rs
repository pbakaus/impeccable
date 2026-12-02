//! `impeccable detect --baseline` reports only findings a saved `--json`
//! scan did not already contain.

use std::io::Write;
use std::path::{Path, PathBuf};

use impeccable_common::Io;
use impeccable_core::findings::{finding, Finding};
use impeccable_detect::cli::run_detect;
use impeccable_detect::engines::EngineError;
use impeccable_detect::{Engines, HtmlEngine, MissingHtmlEngine, ScanOptions};
use serde_json::Value;

struct CannedHtml(Vec<Finding>);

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

fn run_with(dir: &Path, args: &[&str], html: &dyn HtmlEngine) -> (i32, String, String) {
    let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let (mut io, cap) = Io::captured("", dir.to_path_buf(), std::collections::HashMap::new());
    let engines = Engines { html, url: None };
    let code = run_detect(&argv, &mut io, &engines);
    let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
    let err = String::from_utf8(cap.stderr.borrow().clone()).unwrap();
    (code, out, err)
}

fn temp(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("impeccable-baseline-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("card.html"), "<div>x</div>\n").unwrap();
    dir
}

fn save(dir: &Path, findings: &[Finding]) {
    std::fs::write(
        dir.join("baseline.json"),
        serde_json::to_vec_pretty(findings).unwrap(),
    )
    .unwrap();
}

fn json_findings(out: &str) -> Vec<Value> {
    serde_json::from_str(out.trim_end()).unwrap_or_else(|e| panic!("{e}\n{out}"))
}

#[test]
fn baseline_own_json_reports_nothing_and_exits_0() {
    let dir = temp("self");
    let html = CannedHtml(vec![
        finding("side-tab", "", "border-left: 4px", 3.0),
        finding("em-dash-overuse", "", "a — b", 4.0),
    ]);
    let (code, out, err) = run_with(&dir, &["--no-config", "--json", "card.html"], &html);
    assert_eq!(code, 2, "{err}");
    assert!(err.is_empty(), "{err}");
    std::fs::write(dir.join("baseline.json"), &out).unwrap();

    let (code, out, err) = run_with(
        &dir,
        &[
            "--no-config",
            "--json",
            "--baseline",
            "baseline.json",
            "card.html",
        ],
        &html,
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "[]\n");
    assert!(err.is_empty(), "{err}");

    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--baseline", "baseline.json", "card.html"],
        &html,
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.is_empty(), "{out}");
    assert_eq!(
        err,
        "2 findings matched the baseline and were not reported.\n"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn baseline_new_finding_is_reported_and_exits_2() {
    let dir = temp("new");
    save(&dir, &[finding("side-tab", "card.html", "old", 1.0)]);
    let html = CannedHtml(vec![
        finding("side-tab", "", "old", 50.0),
        finding("side-tab", "", "new", 8.0),
    ]);
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--baseline", "baseline.json", "card.html"],
        &html,
    );
    assert_eq!(code, 2, "{err}");
    assert!(out.is_empty(), "{out}");
    assert!(err.contains("[side-tab] new"), "{err}");
    assert!(!err.contains("[side-tab] old"), "{err}");
    assert!(err.contains("1 anti-pattern found."), "{err}");
    assert!(
        err.contains("1 finding matched the baseline and was not reported."),
        "{err}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn baseline_duplicate_beyond_count_is_reported() {
    let dir = temp("dup");
    save(&dir, &[finding("side-tab", "card.html", "same", 1.0)]);
    let html = CannedHtml(vec![
        finding("side-tab", "", "same", 1.0),
        finding("side-tab", "", "same", 2.0),
    ]);
    let (code, out, err) = run_with(
        &dir,
        &[
            "--no-config",
            "--json",
            "--baseline",
            "baseline.json",
            "card.html",
        ],
        &html,
    );
    assert_eq!(code, 2, "{err}");
    assert!(err.is_empty(), "{err}");
    let rows = json_findings(&out);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["snippet"], "same");
    assert_eq!(rows[0]["line"], 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn baseline_relative_path_matches_absolute_scan_path() {
    let dir = temp("rel");
    let abs = dir.join("card.html").to_string_lossy().into_owned();
    save(&dir, &[finding("side-tab", &abs, "snip   x", 1.0)]);
    let html = CannedHtml(vec![finding("side-tab", "", "snip x", 20.0)]);
    let (code, out, err) = run_with(
        &dir,
        &[
            "--no-config",
            "--json",
            "--baseline",
            "baseline.json",
            "card.html",
        ],
        &html,
    );
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(out, "[]\n");

    save(&dir, &[finding("side-tab", "card.html", "snip x", 99.0)]);
    let (code, out, err) = run_with(
        &dir,
        &[
            "--no-config",
            "--json",
            "--baseline",
            "baseline.json",
            "card.html",
        ],
        &html,
    );
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(out, "[]\n");
    assert!(err.is_empty(), "{err}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `--json` writes absolute paths, so a baseline saved in another checkout
/// (a laptop folder, read in a CI workspace) carries that folder's prefix.
/// It still matches once rebased onto cwd, and a new finding is reported.
#[test]
fn baseline_saved_in_another_checkout_matches() {
    let dir = temp("moved");
    save(
        &dir,
        &[
            finding("side-tab", "/home/alice/app/card.html", "old", 1.0),
            finding("side-tab", "/home/alice/app/gone.html", "fixed", 1.0),
        ],
    );
    let html = CannedHtml(vec![
        finding("side-tab", "", "old", 7.0),
        finding("side-tab", "", "new", 8.0),
    ]);
    let (code, out, err) = run_with(
        &dir,
        &[
            "--no-config",
            "--json",
            "--baseline",
            "baseline.json",
            "card.html",
        ],
        &html,
    );
    assert_eq!(code, 2, "{err}");
    let rows = json_findings(&out);
    assert_eq!(rows.len(), 1, "{out}");
    assert_eq!(rows[0]["snippet"], "new");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn baseline_path_is_part_of_the_key() {
    let dir = temp("paths");
    std::fs::write(dir.join("other.html"), "<div>y</div>\n").unwrap();
    save(&dir, &[finding("side-tab", "card.html", "same", 1.0)]);
    let html = CannedHtml(vec![finding("side-tab", "", "same", 1.0)]);
    let (code, out, err) = run_with(
        &dir,
        &[
            "--no-config",
            "--json",
            "--baseline",
            "baseline.json",
            "card.html",
            "other.html",
        ],
        &html,
    );
    assert_eq!(code, 2, "{err}");
    let rows = json_findings(&out);
    assert_eq!(rows.len(), 1, "{out}");
    assert!(
        rows[0]["file"].as_str().unwrap().ends_with("other.html"),
        "{out}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn baseline_json_github_and_sarif_omit_matches_and_the_note() {
    let dir = temp("modes");
    save(&dir, &[finding("side-tab", "card.html", "old", 1.0)]);
    let html = CannedHtml(vec![
        finding("side-tab", "", "old", 1.0),
        finding("side-tab", "", "new", 2.0),
    ]);
    let (code, out, err) = run_with(
        &dir,
        &[
            "--no-config",
            "--json",
            "--baseline",
            "baseline.json",
            "card.html",
        ],
        &html,
    );
    assert_eq!(code, 2, "{err}");
    assert!(err.is_empty(), "{err}");
    let rows = json_findings(&out);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["snippet"], "new");

    let (code, out, err) = run_with(
        &dir,
        &[
            "--no-config",
            "--github",
            "--baseline",
            "baseline.json",
            "card.html",
        ],
        &html,
    );
    assert_eq!(code, 2, "{err}");
    assert!(err.is_empty(), "{err}");
    assert!(out.contains("[side-tab] new"), "{out}");
    assert!(!out.contains("[side-tab] old"), "{out}");
    assert_eq!(out.lines().count(), 1);

    let (code, out, err) = run_with(
        &dir,
        &[
            "--no-config",
            "--sarif",
            "--baseline",
            "baseline.json",
            "card.html",
        ],
        &html,
    );
    assert_eq!(code, 2, "{err}");
    assert!(err.is_empty(), "{err}");
    let log: Value = serde_json::from_str(out.trim_end()).unwrap();
    let results = log["runs"][0]["results"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert!(
        results[0]["message"]["text"]
            .as_str()
            .unwrap()
            .starts_with("new\n"),
        "{out}"
    );

    let (code, out, err) = run_with(
        &dir,
        &[
            "--no-config",
            "--quiet",
            "--baseline",
            "baseline.json",
            "card.html",
        ],
        &html,
    );
    assert_eq!(code, 2, "{err}");
    assert!(out.is_empty(), "{out}");
    assert_eq!(
        err,
        "1 anti-pattern found.\n1 finding matched the baseline and was not reported.\n"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn baseline_quiet_with_github_omits_the_matched_line() {
    let dir = temp("quiet-github");
    save(&dir, &[finding("side-tab", "card.html", "old", 1.0)]);
    let matched = CannedHtml(vec![finding("side-tab", "", "old", 4.0)]);

    let (code, out, err) = run_with(
        &dir,
        &[
            "--no-config",
            "--quiet",
            "--baseline",
            "baseline.json",
            "card.html",
        ],
        &matched,
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.is_empty(), "{out}");
    assert_eq!(
        err,
        "1 finding matched the baseline and was not reported.\n"
    );

    // Nothing remains: `--github` stays annotation-only, `--quiet` included.
    let (code, out, err) = run_with(
        &dir,
        &[
            "--no-config",
            "--quiet",
            "--github",
            "--baseline",
            "baseline.json",
            "card.html",
        ],
        &matched,
    );
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.is_empty(), "{out}");
    assert!(err.is_empty(), "{err}");

    let kept = CannedHtml(vec![
        finding("side-tab", "", "old", 4.0),
        finding("side-tab", "", "new", 5.0),
    ]);
    let (code, out, err) = run_with(
        &dir,
        &[
            "--no-config",
            "--quiet",
            "--github",
            "--baseline",
            "baseline.json",
            "card.html",
        ],
        &kept,
    );
    assert_eq!(code, 2, "{err}");
    assert!(err.is_empty(), "{err}");
    assert!(out.contains("[side-tab] new"), "{out}");
    assert!(!out.contains("matched the baseline"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn baseline_advisory_matches_and_does_not_set_exit_2() {
    let dir = temp("adv");
    save(
        &dir,
        &[finding("em-dash-overuse", "card.html", "a — b", 1.0)],
    );
    let html = CannedHtml(vec![finding("em-dash-overuse", "", "a — b", 6.0)]);
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--baseline", "baseline.json", "card.html"],
        &html,
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.is_empty(), "{out}");
    assert_eq!(
        err,
        "1 finding matched the baseline and was not reported.\n"
    );

    let html = CannedHtml(vec![finding("em-dash-overuse", "", "fresh", 6.0)]);
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--baseline", "baseline.json", "card.html"],
        &html,
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.is_empty(), "{out}");
    assert!(err.contains("[em-dash-overuse] fresh"), "{err}");
    assert!(!err.contains("matched the baseline"), "{err}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn baseline_unscannable_target_still_exits_1() {
    let dir = temp("partial");
    save(&dir, &[finding("side-tab", "card.html", "old", 1.0)]);
    let html = CannedHtml(vec![finding("side-tab", "", "new", 2.0)]);
    let (code, out, err) = run_with(
        &dir,
        &[
            "--no-config",
            "--json",
            "--baseline",
            "baseline.json",
            "card.html",
            "missing.html",
        ],
        &html,
    );
    assert_eq!(code, 1, "{out}{err}");
    assert!(err.contains("Warning: cannot access missing.html"), "{err}");
    let rows = json_findings(&out);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["snippet"], "new");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn baseline_bad_file_exits_1_and_scans_nothing() {
    let dir = temp("bad");
    let html = CannedHtml(vec![finding("side-tab", "", "new", 1.0)]);
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--baseline", "no-such.json", "card.html"],
        &html,
    );
    assert_eq!(code, 1);
    assert!(out.is_empty(), "{out}");
    assert_eq!(
        err,
        "Error: --baseline cannot read no-such.json: ENOENT: no such file or directory, open 'no-such.json'\n"
    );
    assert!(!err.contains("side-tab"));

    for body in ["{}", "[1]", "nope", "{\"findings\":[]}"] {
        std::fs::write(dir.join("baseline.json"), body).unwrap();
        let (code, out, err) = run_with(
            &dir,
            &[
                "--no-config",
                "--json",
                "--baseline",
                "baseline.json",
                "card.html",
            ],
            &html,
        );
        assert_eq!(code, 1, "{body} {err}");
        assert!(out.is_empty(), "{body} {out}");
        assert_eq!(
            err,
            "Error: --baseline baseline.json is not a JSON array of findings\n"
        );
    }

    let path = dir.join("locked.json");
    std::fs::write(&path, "[]").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&path).unwrap().permissions();
        perms.set_mode(0o000);
        std::fs::set_permissions(&path, perms).unwrap();
        let (code, out, err) = run_with(
            &dir,
            &["--no-config", "--baseline", "locked.json", "card.html"],
            &html,
        );
        let mut perms = std::fs::metadata(&path).unwrap().permissions();
        perms.set_mode(0o644);
        std::fs::set_permissions(&path, perms).unwrap();
        assert_eq!(code, 1, "{err}");
        assert!(out.is_empty(), "{out}");
        assert_eq!(
            err,
            "Error: --baseline cannot read locked.json: EACCES: permission denied, open 'locked.json'\n"
        );
    }

    // One byte past the cap in baseline.rs. Sparse, so the refusal does not
    // write the bytes; a scan must not start.
    let big = dir.join("big.json");
    let file = std::fs::File::create(&big).unwrap();
    file.set_len(32 * 1024 * 1024 + 1).unwrap();
    drop(file);
    let (code, out, err) = run_with(
        &dir,
        &["--no-config", "--baseline", "big.json", "card.html"],
        &html,
    );
    assert_eq!(code, 1, "{err}");
    assert!(out.is_empty(), "{out}");
    assert_eq!(
        err,
        "Error: --baseline cannot read big.json: file is larger than 33554432 bytes\n"
    );
    assert!(!err.contains("side-tab"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A named pipe with no writer never returns from `open`, so a `--baseline`
/// pointing at one must be refused by the stat before it instead of hanging.
#[cfg(unix)]
#[test]
fn baseline_named_pipe_without_a_writer_is_refused_instead_of_hanging() {
    // Catches: `--baseline` blocking forever in `open` of a FIFO no one writes.
    let dir = temp("fifo");
    assert!(std::process::Command::new("mkfifo")
        .arg(dir.join("baseline.json"))
        .status()
        .unwrap()
        .success());
    // The scan runs on a thread so a regression blocks there and fails the
    // deadline instead of hanging the test binary.
    let (tx, rx) = std::sync::mpsc::channel();
    let scan_dir = dir.clone();
    std::thread::spawn(move || {
        let html = CannedHtml(vec![finding("side-tab", "", "new", 1.0)]);
        let engines = Engines {
            html: &html,
            url: None,
        };
        let (mut io, cap) = Io::captured("", scan_dir, std::collections::HashMap::new());
        let argv: Vec<String> = ["--no-config", "--baseline", "baseline.json", "card.html"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let code = run_detect(&argv, &mut io, &engines);
        let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
        let err = String::from_utf8(cap.stderr.borrow().clone()).unwrap();
        let _ = tx.send((code, out, err));
    });
    let (code, out, err) = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("detect hung on the named-pipe baseline");
    assert_eq!(code, 1, "{out}{err}");
    assert!(out.is_empty(), "{out}");
    assert_eq!(
        err,
        "Error: --baseline cannot read baseline.json: not a regular file\n"
    );
    assert!(!err.contains("side-tab"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn baseline_conflicts_and_missing_value_exit_1() {
    let dir = temp("conflict");
    let (code, out, err) = run_with(&dir, &["--baseline"], &MissingHtmlEngine);
    assert_eq!(code, 1);
    assert!(out.is_empty(), "{out}");
    assert_eq!(
        err,
        "Error: --baseline requires a path to a --json report, e.g. --baseline detect-baseline.json\n"
    );

    let (code, out, err) = run_with(&dir, &["--baseline", "--json"], &MissingHtmlEngine);
    assert_eq!(code, 1);
    assert!(out.is_empty(), "{out}");
    assert!(err.contains("requires a path"), "{err}");

    let (code, out, err) = run_with(
        &dir,
        &["--list-rules", "--baseline", "no-such.json"],
        &MissingHtmlEngine,
    );
    assert_eq!(code, 1);
    assert!(out.is_empty(), "{out}");
    assert_eq!(
        err,
        "Error: --baseline compares a saved scan and cannot be used with --list-rules\n"
    );

    for mode in ["--before", "--kept"] {
        let (code, out, err) = run_with(
            &dir,
            &[mode, "--baseline", "no-such.json", "page.html"],
            &MissingHtmlEngine,
        );
        assert_eq!(code, 1, "{mode} {err}");
        assert!(out.is_empty(), "{out}");
        assert_eq!(
            err,
            format!("Error: {mode} works on local HTML files and cannot be used with --baseline\n")
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn baseline_help_wins_over_a_missing_file() {
    let (code, out, err) = run_with(
        Path::new("/tmp"),
        &[
            "--baseline",
            "no-such.json",
            "--list-rules",
            "--before",
            "--help",
        ],
        &MissingHtmlEngine,
    );
    assert_eq!(code, 0, "{err}");
    assert!(err.is_empty(), "{err}");
    assert!(out.starts_with("Usage: impeccable detect"));
    assert!(out.contains("--baseline <file>"));
    assert!(out.contains("detect-baseline.json"));
    assert!(!out.contains("no-such.json"));
}
