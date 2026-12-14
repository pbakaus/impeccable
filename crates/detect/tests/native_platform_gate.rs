//! iOS rules run only on code that builds for iPhone or iPad, and Android
//! rules only on modules that build for Android: Dynamic Type, 44 pt targets
//! and TalkBack don't apply to a macOS-only app or a desktop JVM module.
use impeccable_common::Io;
use impeccable_detect::{run_detect, Engines, MissingHtmlEngine};
use std::{collections::HashMap, path::Path};

const SWIFT: &str = "import SwiftUI\nText(\"Body\").font(.system(size: 9))\n";
const KOTLIN: &str = "import androidx.compose.material3.Text\nText(\"Body\", fontSize = 9.sp)\n";

fn scan(target: &Path) -> usize {
    let (mut io, out) = Io::captured("", target.to_path_buf(), HashMap::new());
    let code = run_detect(
        &["--json".into(), target.to_string_lossy().into_owned()],
        &mut io,
        &Engines { html: &MissingHtmlEngine, url: None },
    );
    assert_ne!(code, 1, "{}", String::from_utf8_lossy(&out.stderr.borrow()));
    let findings: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout.borrow()).unwrap();
    findings.len()
}

fn project(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("impeccable-native-gate-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (rel, body) in files {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
    root
}

#[test]
fn ios_rules_follow_the_project_platform() {
    let mac_package = project("mac-pkg", &[("Package.swift", "let p = Package(name: \"Disk\", platforms: [.macOS(.v14)])\n"), ("Sources/Disk/View.swift", SWIFT)]);
    assert_eq!(scan(&mac_package), 0, "a macOS-only Swift package");
    let ios_package = project("ios-pkg", &[("Package.swift", "let p = Package(name: \"App\", platforms: [.iOS(.v17), .macOS(.v14)])\n"), ("Sources/App/View.swift", SWIFT)]);
    assert!(scan(&ios_package) > 0, "a package that builds for iOS");
    let mac_xcode = project("mac-xcode", &[("Disk.xcodeproj/project.pbxproj", "SDKROOT = macosx;\nMACOSX_DEPLOYMENT_TARGET = 14.0;\n"), ("Disk/View.swift", SWIFT)]);
    assert_eq!(scan(&mac_xcode), 0, "a macOS-only Xcode project");
    let ios_xcode = project("ios-xcode", &[("App.xcodeproj/project.pbxproj", "IPHONEOS_DEPLOYMENT_TARGET = 17.0;\n"), ("App/View.swift", SWIFT)]);
    assert!(scan(&ios_xcode) > 0, "an iOS Xcode project");
    let bare = project("bare-swift", &[("View.swift", SWIFT)]);
    assert!(scan(&bare) > 0, "no project file: checked as before");
}

#[test]
fn android_rules_follow_the_module_platform() {
    let desktop = project("desktop", &[("settings.gradle.kts", ""), ("desktop/build.gradle.kts", "plugins { kotlin(\"jvm\"); id(\"org.jetbrains.compose\") }\n"), ("desktop/src/main/kotlin/Screen.kt", KOTLIN)]);
    assert_eq!(scan(&desktop), 0, "a desktop JVM module");
    let android = project("android", &[("settings.gradle.kts", ""), ("app/build.gradle.kts", "plugins { id(\"com.android.application\") }\n"), ("app/src/main/kotlin/Screen.kt", KOTLIN)]);
    assert!(scan(&android) > 0, "an Android app module");
    let convention = project("convention", &[("settings.gradle.kts", ""), ("feature/build.gradle.kts", "plugins { alias(libs.plugins.app.android.feature) }\n"), ("feature/src/main/kotlin/Screen.kt", KOTLIN)]);
    assert!(scan(&convention) > 0, "an Android module through a convention plugin");
    let shared = project("shared", &[("settings.gradle.kts", ""), ("ui/build.gradle.kts", "kotlin { androidTarget(); jvm(\"desktop\") }\n"), ("ui/src/commonMain/kotlin/Screen.kt", KOTLIN), ("ui/src/desktopMain/kotlin/Desktop.kt", KOTLIN)]);
    assert_eq!(scan(&shared), 1, "shared code is checked; the desktop source set isn't");
}
