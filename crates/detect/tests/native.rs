use impeccable_common::Io;
use impeccable_detect::{run_detect, Engines, MissingHtmlEngine};
use std::collections::HashMap;

fn run(dir: &std::path::Path, args: &[&str]) -> (i32, serde_json::Value) {
    let (mut io, cap) = Io::captured("", dir.to_path_buf(), HashMap::new());
    let args = args.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let code = run_detect(
        &args,
        &mut io,
        &Engines {
            html: &MissingHtmlEngine,
            url: None,
        },
    );
    let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
    assert_ne!(code, 1, "{}", String::from_utf8_lossy(&cap.stderr.borrow()));
    (code, serde_json::from_str(&out).unwrap())
}
#[test]
fn native_catalog_is_opt_in_and_files_scan_by_default() {
    let dir = std::env::temp_dir().join(format!("impeccable-native-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("View.swift"),
        "import SwiftUI\nText(\"Hi\").font(.system(size: 8))",
    )
    .unwrap();
    std::fs::write(
        dir.join("View.kt"),
        "import androidx.compose.runtime.Composable\nText(\"Hi\",fontSize=8.sp)",
    )
    .unwrap();
    let (code, all) = run(&dir, &["--json", "."]);
    assert_eq!(code, 2);
    assert_eq!(all.as_array().unwrap().len(), 3);
    let (_, swift) = run(&dir, &["--json", "--scope", "ios", "View.swift"]);
    assert_eq!(swift.as_array().unwrap().len(), 2);
    let (_, catalog) = run(&dir, &["--json", "--list-rules"]);
    assert!(!catalog
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"].as_str().unwrap().starts_with("ios-")));
    let (_, native) = run(&dir, &["--json", "--list-rules", "--scope", "ios"]);
    assert_eq!(native.as_array().unwrap().len(), 4);
    std::fs::create_dir_all(dir.join(".impeccable")).unwrap();
    std::fs::write(
        dir.join(".impeccable/config.json"),
        r#"{"detector":{"ignoreRules":["ios-tiny-text","ios-fixed-font-size"]}}"#,
    )
    .unwrap();
    let (_, ignored) = run(&dir, &["--json", "View.swift"]);
    assert!(ignored.as_array().unwrap().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}
