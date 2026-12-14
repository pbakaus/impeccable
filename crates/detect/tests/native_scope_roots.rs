use impeccable_common::Io;
use impeccable_detect::{run_detect, Engines, MissingHtmlEngine};
use std::{collections::HashMap, path::Path};

const SWIFT: &str = "import SwiftUI\nText(\"Body\").font(.system(size: 9))";
const KOTLIN: &str = "import androidx.compose.runtime.Composable\nText(\"Body\", fontSize=9.sp)";
fn scan(cwd: &Path, target: &Path) -> Vec<serde_json::Value> {
    let (mut io, out) = Io::captured("", cwd.to_path_buf(), HashMap::new());
    let code = run_detect(
        &["--json".into(), target.to_string_lossy().into_owned()],
        &mut io,
        &Engines {
            html: &MissingHtmlEngine,
            url: None,
        },
    );
    assert_ne!(code, 1, "{}", String::from_utf8_lossy(&out.stderr.borrow()));
    let findings = serde_json::from_slice(&out.stdout.borrow()).unwrap();
    findings
}
fn sources(root: &Path) {
    std::fs::create_dir_all(root.join("Sources")).unwrap();
    std::fs::write(root.join("Sources/Screen.swift"), SWIFT).unwrap();
    std::fs::write(root.join("Sources/Screen.kt"), KOTLIN).unwrap();
    for excluded in ["Tests", "src/test", "Debug", "UITests", "src/androidTest"] {
        std::fs::create_dir_all(root.join(excluded)).unwrap();
        std::fs::write(root.join(excluded).join("Screen.swift"), SWIFT).unwrap();
        std::fs::write(root.join(excluded).join("Screen.kt"), KOTLIN).unwrap();
    }
}
#[test]
fn native_scope_uses_nearest_project_marker_not_its_parent_folders() {
    let temp = std::env::temp_dir().join(format!("impeccable-native-roots-{}", std::process::id()));
    for (i, marker) in [
        ".git",
        "Package.swift",
        "Bundle.xcodeproj",
        "Bundle.xcworkspace",
        "settings.gradle",
        "settings.gradle.kts",
        "build.gradle",
        "build.gradle.kts",
    ]
    .iter()
    .enumerate()
    {
        let root = temp.join(format!("{i}/test/MacApps/Debug/MyApp"));
        sources(&root);
        if [".git", "Bundle.xcodeproj", "Bundle.xcworkspace"].contains(marker) {
            std::fs::create_dir(root.join(marker)).unwrap();
        } else {
            std::fs::write(root.join(marker), "").unwrap();
        }
        assert_eq!(scan(&temp, &root).len(), 3, "{marker}");
        assert_eq!(
            scan(&temp, &root.join("Sources/Screen.swift")).len(),
            2,
            "{marker}"
        );
        assert_eq!(
            scan(&temp, &root.join("Sources/Screen.kt")).len(),
            1,
            "{marker}"
        );
        assert!(
            scan(&temp, &root.join("Tests/Screen.swift")).is_empty(),
            "{marker}"
        );
    }
    // A nearer package wins over a repository above a folder called Tests.
    let outer = temp.join("outer");
    std::fs::create_dir_all(outer.join(".git")).unwrap();
    let inner = outer.join("Tests/PhonePackage");
    sources(&inner);
    std::fs::write(inner.join("Package.swift"), "").unwrap();
    assert_eq!(scan(&temp, &inner).len(), 3);
    std::fs::remove_dir_all(temp).unwrap();
}
#[test]
fn markerless_native_directory_scans_use_each_scan_root() {
    let temp =
        std::env::temp_dir().join(format!("impeccable-native-fallback-{}", std::process::id()));
    for parent in ["test", "MacApps", "Debug", "wear"] {
        let root = temp.join(parent).join("PhoneApp");
        sources(&root);
        assert_eq!(scan(&temp, &root).len(), 3, "{parent}");
    }
    std::fs::remove_dir_all(temp).unwrap();
}
