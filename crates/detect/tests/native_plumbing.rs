use impeccable_common::Io;
use impeccable_detect::{run_detect, Engines, MissingHtmlEngine};
use std::collections::HashMap;

#[test]
fn explicit_native_catalogs_are_available_in_both_argument_forms() {
    for platform in ["ios", "android"] {
        for inline in [false, true] {
            let mut args = vec!["--list-rules".to_string(), "--json".into()];
            if inline {
                args.push(format!("--scope={platform}"));
            } else {
                args.extend(["--scope".into(), platform.into()]);
            }
            let (mut io, out) = Io::captured("", std::env::temp_dir(), HashMap::new());
            let code = run_detect(
                &args,
                &mut io,
                &Engines {
                    html: &MissingHtmlEngine,
                    url: None,
                },
            );
            assert_eq!(code, 0, "{}", String::from_utf8_lossy(&out.stderr.borrow()));
            let rows: serde_json::Value = serde_json::from_slice(&out.stdout.borrow()).unwrap();
            let rows = rows.as_array().unwrap();
            assert!(!rows.is_empty());
            for row in rows {
                assert_eq!(row["platform"], platform);
                assert!(!row["name"]
                    .as_str()
                    .unwrap()
                    .to_ascii_lowercase()
                    .starts_with(platform));
                assert!(!row["name"].as_str().unwrap().starts_with("Ios "));
            }
        }
    }
}
#[test]
fn source_walk_ignores_native_dependencies_and_build_output() {
    let root = std::env::temp_dir().join(format!("impeccable-native-walk-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("Screen.swift"), "import SwiftUI").unwrap();
    for dir in [
        "Pods",
        "Carthage",
        "SourcePackages",
        "DerivedData",
        ".build",
        "build",
        ".gradle",
    ] {
        let p = root.join(dir);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("Vendor.swift"), "import SwiftUI").unwrap();
    }
    let files = impeccable_detect::file_system::walk_dir(root.to_str().unwrap());
    assert_eq!(
        files,
        vec![root.join("Screen.swift").to_string_lossy().to_string()]
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn native_extensions_always_use_the_native_text_route() {
    use impeccable_detect::{config::ExtensionEntry, file_system::uses_html_engine};
    for ext in [".swift", ".kt", ".SWIFT", ".KT"] {
        let entry = ExtensionEntry {
            ext: ext.to_ascii_lowercase(),
            engine: "html".into(),
        };
        assert!(!uses_html_engine(&format!("Screen{ext}"), &[entry]));
    }
    assert!(uses_html_engine("Screen.html", &[]));
}

#[test]
fn native_catalog_contains_only_supported_save_time_rules() {
    let expected = [
        "ios-fixed-font-size",
        "ios-tiny-text",
        "ios-tap-gesture-not-button",
        "ios-reduce-motion-ignored",
        "android-tiny-text",
        "android-small-touch-target",
        "android-icon-button-no-description",
        "android-font-scale-cancelled",
        "android-clickable-text-not-button",
        "android-back-handler-trap",
    ]
    .into_iter()
    .collect::<std::collections::BTreeSet<_>>();
    let actual = impeccable_detect::native::catalog::RULES
        .iter()
        .map(|row| row.rule.id)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(actual, expected);
    assert_eq!(
        impeccable_detect::native::catalog::get("ios-reduce-motion-ignored")
            .unwrap()
            .severity,
        Some("advisory")
    );
}
