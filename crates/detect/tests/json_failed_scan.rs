//! `--json` prints `[]` only for a scan that ran: a target that could not be
//! scanned leaves stdout empty, so the run cannot read as zero findings
//! (#1713). A partial scan still prints the findings it has.

use std::collections::HashMap;

use impeccable_common::Io;
use impeccable_detect::cli::run_detect;
use impeccable_detect::{Engines, MissingHtmlEngine};

fn run(dir: &std::path::Path, targets: &[&str]) -> (i32, String) {
    let args: Vec<String> = ["--no-config", "--no-design-system", "--json"]
        .iter()
        .chain(targets)
        .map(|s| s.to_string())
        .collect();
    let (mut io, cap) = Io::captured("", dir.to_path_buf(), HashMap::new());
    let engines = Engines {
        html: &MissingHtmlEngine,
        url: None,
    };
    let code = run_detect(&args, &mut io, &engines);
    let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
    (code, out)
}

#[test]
fn failed_json_scan_prints_no_findings_array() {
    let dir = std::env::temp_dir().join(format!("impeccable-json-failed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("clean.css"), ".a { color: inherit; }\n").unwrap();
    std::fs::write(
        dir.join("stripe.css"),
        ".card { border-left: 4px solid #ff0000; border-radius: 12px; }\n",
    )
    .unwrap();

    assert_eq!(run(&dir, &["clean.css"]), (0, "[]\n".to_string()));
    // A URL this build cannot scan (no URL engine), as a timed-out page.
    assert_eq!(run(&dir, &["http://127.0.0.1:9/"]), (1, String::new()));
    assert_eq!(run(&dir, &["missing.css"]), (1, String::new()));
    assert_eq!(run(&dir, &["clean.css", "missing.css"]), (1, String::new()));

    let (code, out) = run(&dir, &["stripe.css", "missing.css"]);
    assert_eq!(code, 1);
    let findings: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(!findings.as_array().unwrap().is_empty(), "{out}");

    std::fs::remove_dir_all(&dir).unwrap();
}
