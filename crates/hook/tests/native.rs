use impeccable_common::jsp;
use impeccable_detect::MissingHtmlEngine;
use impeccable_hook::{
    hook,
    hook_lib::{resolve_project_platform, Runtime},
};
use serde_json::json;
use std::collections::HashMap;

#[test]
fn declared_native_projects_scan_native_edits() {
    let root = std::env::temp_dir().join(format!("impeccable-native-hook-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let cwd = root.to_string_lossy().to_string();
    let html = MissingHtmlEngine;
    let mut env = HashMap::new();
    env.insert("HOME".into(), jsp::join(&[&cwd, "isolated-home"]));
    let rt = Runtime::new(
        cwd.clone(),
        env,
        "/impeccable".into(),
        "/opt/bin/impeccable",
        &html,
    );
    for (platform, name, source, rule) in [
        (
            "ios",
            "Screen.swift",
            "import SwiftUI\nText(\"Hi\").font(.system(size: 14))",
            "ios-fixed-font-size",
        ),
        (
            "android",
            "Screen.kt",
            "import androidx.compose.runtime.Composable\nText(\"Hi\",fontSize=9.sp)",
            "android-tiny-text",
        ),
        (
            "adaptive",
            "Adaptive.swift",
            "import SwiftUI\nText(\"Hi\").font(.system(size: 14))",
            "ios-fixed-font-size",
        ),
    ] {
        std::fs::write(
            root.join("PRODUCT.md"),
            format!("# Product\n\n## Platform\n{platform}\n"),
        )
        .unwrap();
        let file = root.join(name);
        std::fs::write(&file, source).unwrap();
        assert!(!resolve_project_platform(&rt, &cwd).skips(file.to_str().unwrap()));
        let event = json!({"cwd":cwd,"session_id":"s1","hook_event_name":"PostToolUse","tool_name":"Edit","tool_input":{"file_path":file}});
        let result = hook::run_hook(&rt, &event.to_string());
        assert!(
            result.stdout.contains(rule),
            "{platform}: {} {:?}",
            result.stdout,
            result.audit
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn native_hook_scope_ignores_parent_names_and_keeps_project_exclusions() {
    let temp = std::env::temp_dir().join(format!(
        "impeccable-native-parent-hook-{}",
        std::process::id()
    ));
    for marker in [Some("Package.swift"), Some("build.gradle.kts"), None] {
        let root = temp.join(format!(
            "{}/test/MacApps/Debug/PhoneApp",
            marker.unwrap_or("unmarked")
        ));
        std::fs::create_dir_all(&root).unwrap();
        if let Some(marker) = marker {
            std::fs::write(root.join(marker), "").unwrap();
        }
        std::fs::write(root.join("PRODUCT.md"), "# Product\n\n## Platform\nios\n").unwrap();
        let cwd = root.to_string_lossy().to_string();
        let html = MissingHtmlEngine;
        let mut env = HashMap::new();
        env.insert("HOME".into(), jsp::join(&[&cwd, "isolated-home"]));
        let rt = Runtime::new(
            cwd.clone(),
            env,
            "/impeccable".into(),
            "/opt/bin/impeccable",
            &html,
        );
        for (name, expected) in [
            ("Screen.swift", true),
            ("Tests/Screen.swift", false),
            ("Debug/Screen.swift", false),
        ] {
            let file = root.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(
                &file,
                "import SwiftUI\nText(\"Hi\").font(.system(size: 14))",
            )
            .unwrap();
            let event = json!({"cwd":cwd,"hook_event_name":"PostToolUse","tool_name":"Edit","tool_input":{"file_path":file}});
            let result = hook::run_hook(&rt, &event.to_string());
            assert_eq!(
                result.stdout.contains("ios-fixed-font-size"),
                expected,
                "{marker:?}/{name}: {} {:?}",
                result.stdout,
                result.audit
            );
        }
    }
    std::fs::remove_dir_all(temp).unwrap();
}
