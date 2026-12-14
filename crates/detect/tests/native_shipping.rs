use impeccable_detect::native::detect;

#[test]
fn only_phone_and_tablet_paths_are_native_scan_targets() {
    let swift = "import SwiftUI\nText(\"Body\").font(.system(size: 8))";
    for path in [
        "App/Screen.swift",
        "Shared/Screen.swift",
        "iPad/Screen.swift",
        "App/Latest.swift",
    ] {
        assert!(!detect(swift, path, true).is_empty(), "{path}");
    }
    for path in [
        "Tests/Screen.swift",
        "UITests/Screen.swift",
        "ScreenTests.swift",
        "ScreenSnapshot.swift",
        "ScreenshotTests/Screen.swift",
        "Debug/Screen.swift",
        "Debug.swift",
        "debug/Screen.swift",
        "Shared/ScreenPreview.swift",
        "watchOS/Screen.swift",
        "My Watch App/Screen.swift",
        "WatchKit Extension/Screen.swift",
        "TV/Screen.swift",
        "PlayerTV/Screen.swift",
        "MyMacApp/Screen.swift",
        "MyApp-tvOS/Screen.swift",
        "Mac/Screen.swift",
        "App macOS/Screen.swift",
    ] {
        assert!(detect(swift, path, true).is_empty(), "{path}");
    }
    let kotlin="import androidx.compose.runtime.Composable\nText(\"Body\",fontSize=9.sp)\nIconButton(onClick={}) { Icon(icon,contentDescription=null) }";
    for path in [
        "app/src/main/Screen.kt",
        "tablet/Screen.kt",
        "app/Latest.kt",
    ] {
        assert!(!detect(kotlin, path, true).is_empty(), "{path}");
    }
    for path in [
        "app/src/test/Screen.kt",
        "app/src/androidTest/Screen.kt",
        "ScreenTest.kt",
        "ScreenSnapshot.kt",
        "ScreenshotTests.kt",
        "app/src/debug/Screen.kt",
        "ScreenPreview.kt",
        "wear/src/main/Screen.kt",
        "tv/src/main/Screen.kt",
        "automotive/src/main/Screen.kt",
        "androidTv/src/main/Screen.kt",
    ] {
        assert!(detect(kotlin, path, true).is_empty(), "{path}");
    }
    for import in [
        "androidx.wear.compose.material.Text",
        "androidx.tv.material3.Text",
    ] {
        assert!(detect(&format!("import {import}\n{kotlin}"), "app/Screen.kt", true).is_empty());
    }
}
