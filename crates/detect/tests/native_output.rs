//! What a person sees for native findings: the offending source line as the
//! snippet, and a note that says what the native rules can't cover.
use impeccable_common::Io;
use impeccable_detect::{run_detect, Engines, MissingHtmlEngine};
use std::collections::HashMap;

fn run(args: &[&str], cwd: &std::path::Path) -> (String, String) {
    let (mut io, out) = Io::captured("", cwd.to_path_buf(), HashMap::new());
    run_detect(
        &args.iter().map(|a| a.to_string()).collect::<Vec<_>>(),
        &mut io,
        &Engines { html: &MissingHtmlEngine, url: None },
    );
    let stdout = String::from_utf8_lossy(&out.stdout.borrow()).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr.borrow()).into_owned();
    (stdout, stderr)
}

#[test]
fn native_findings_show_the_source_line_and_a_native_note() {
    let root = std::env::temp_dir().join(format!("impeccable-native-output-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("Badge.swift"), "import SwiftUI\n\nstruct Badge: View {\n    var body: some View {\n        Text(\"3\")\n            .font(.system(size: 9))\n    }\n}\n").unwrap();

    let (json, _) = run(&["--json", "."], &root);
    let findings: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
    assert!(!findings.is_empty());
    for f in &findings {
        assert_eq!(f["line"], 6);
        assert_eq!(f["snippet"], ".font(.system(size: 9))", "the snippet is the offending line, not the rule's description");
    }

    let (_, stderr) = run(&["."], &root);
    assert!(stderr.contains("1 SwiftUI or Jetpack Compose file checked with the native rules"), "{stderr}");
    assert!(!stderr.contains("regex matching only"), "native files aren't reported as regex-only: {stderr}");
    assert!(!stderr.contains("dev server"), "no dev-server advice for a native app: {stderr}");
}
