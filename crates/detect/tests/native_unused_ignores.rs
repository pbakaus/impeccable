use impeccable_common::Io;
use impeccable_detect::{run_detect, Engines, MissingHtmlEngine};
use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

fn project(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "impeccable-native-waivers-{name}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("Package.swift"), "").unwrap();
    root
}
fn scan(root: &Path, file: &str, report: bool) -> Vec<Value> {
    let (mut io, out) = Io::captured("", root.to_path_buf(), HashMap::new());
    let mut args = vec!["--json".into()];
    if report {
        args.push("--report-unused-ignores".into());
    }
    args.push(file.into());
    let code = run_detect(
        &args,
        &mut io,
        &Engines {
            html: &MissingHtmlEngine,
            url: None,
        },
    );
    assert_ne!(code, 1, "{}", String::from_utf8_lossy(&out.stderr.borrow()));
    let result = serde_json::from_slice(&out.stdout.borrow()).unwrap();
    result
}
#[test]
fn native_waiver_strings_never_suppress_live_findings_or_create_stale_waivers() {
    let root = project("strings");
    for (name,source,expected) in [
        ("Screen.swift", "import SwiftUI\nlet sample = \"impeccable-disable ios-fixed-font-size -- example\"\nlet stale = #\"impeccable-disable ios-tap-gesture-not-button -- example\"#\nText(\"Live\").font(.system(size: 14))", "ios-fixed-font-size"),
        ("Screen.kt", "import androidx.compose.runtime.Composable\nval sample = \"impeccable-disable android-tiny-text -- example\"\nval stale = \"\"\"impeccable-disable android-back-handler-trap -- example\"\"\"\nText(\"Live\", fontSize = 9.sp)", "android-tiny-text"),
        ("Escaped.swift", r####"import SwiftUI
let sample = """
Escaped quotes: \"""
// impeccable-disable ios-fixed-font-size -- sample text
"""
Text("Live").font(.system(size: 14))"####, "ios-fixed-font-size"),
    ] {
        std::fs::write(root.join(name),source).unwrap();
        let ordinary=scan(&root,name,false);
        let reporting=scan(&root,name,true);
        assert_eq!(ordinary.len(),1);
        assert_eq!(ordinary[0]["antipattern"],expected);
        assert_eq!(reporting,ordinary,"{name}");
    }
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn native_comment_waivers_report_only_stale_rules_at_their_source_lines() {
    let root = project("comments");
    for (name,source,rule,unused,line) in [
        ("Screen.swift", "import SwiftUI\n// impeccable-disable-next-line ios-fixed-font-size -- used\nText(\"Live\").font(.system(size: 14))\n// impeccable-disable-next-line ios-tiny-text -- stale\nText(\"Style\").font(.body)\n// impeccable-disable android-tiny-text -- other platform\n// impeccable-disable overused-font -- other engine", "ios-fixed-font-size", "ios-tiny-text", 4),
        ("Screen.kt", "import androidx.compose.runtime.Composable\nText(\"Live\", fontSize = 9.sp) // impeccable-disable-line android-tiny-text -- used\n// impeccable-disable-next-line android-icon-button-no-description -- stale\nIcon(icon, contentDescription = null)\n// impeccable-disable ios-tiny-text -- other platform\n// impeccable-disable overused-font -- other engine", "android-tiny-text", "android-icon-button-no-description", 3),
    ] {
        std::fs::write(root.join(name),source).unwrap();
        assert!(scan(&root,name,false).is_empty(),"{rule}");
        let findings=scan(&root,name,true);
        assert_eq!(findings.len(),1,"{name}: {findings:?}");
        assert_eq!(findings[0]["antipattern"],"unused-ignore");
        assert_eq!(findings[0]["line"],line);
        assert!(findings[0]["snippet"].as_str().unwrap().ends_with(unused));
    }
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn native_file_and_wildcard_waivers_use_the_native_comment_mask() {
    let root = project("wildcards");
    for (name,source,line) in [
        ("Screen.swift", "import SwiftUI\n// impeccable-disable ios-fixed-font-size -- used\nText(\"Live\").font(.system(size: 14))\n// impeccable-disable-next-line * -- stale\nText(\"Style\").font(.body)",4),
        ("Screen.kt", "import androidx.compose.runtime.Composable\n// impeccable-disable * -- used\nText(\"Live\",fontSize=9.sp)\nText(\"Style\") // impeccable-disable-line android-tiny-text -- stale",4),
    ] {
        std::fs::write(root.join(name),source).unwrap();
        let findings=scan(&root,name,true);
        assert_eq!(findings.len(),1,"{name}: {findings:?}");
        assert_eq!(findings[0]["antipattern"],"unused-ignore");
        assert_eq!(findings[0]["line"],line);
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn native_stale_waivers_are_judged_even_without_ui_findings() {
    let root = project("no-ui");
    for (name, source) in [
        (
            "Model.swift",
            "// impeccable-disable ios-fixed-font-size -- stale\nlet answer = 42",
        ),
        (
            "Model.kt",
            "// impeccable-disable android-tiny-text -- stale\nval answer = 42",
        ),
    ] {
        std::fs::write(root.join(name), source).unwrap();
        assert!(scan(&root, name, false).is_empty());
        let findings = scan(&root, name, true);
        assert_eq!(findings.len(), 1, "{name}: {findings:?}");
        assert_eq!(findings[0]["antipattern"], "unused-ignore");
        assert_eq!(findings[0]["line"], 1);
    }
    std::fs::remove_dir_all(root).unwrap();
}
