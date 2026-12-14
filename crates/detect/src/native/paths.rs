//! Scope names belong to the source's project, never to its host directories.
use std::path::{Component, Path, PathBuf};

fn normalized(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            _ => out.push(part.as_os_str()),
        }
    }
    out
}
fn project(dir: &Path) -> bool {
    dir.join(".git").exists()
        || [
            "Package.swift",
            "settings.gradle",
            "settings.gradle.kts",
            "build.gradle",
            "build.gradle.kts",
        ]
        .iter()
        .any(|name| dir.join(name).is_file())
        || std::fs::read_dir(dir).is_ok_and(|entries| {
            entries.filter_map(Result::ok).any(|entry| {
                matches!(
                    entry.path().extension().and_then(|s| s.to_str()),
                    Some("xcodeproj" | "xcworkspace")
                ) && entry.path().is_dir()
            })
        })
}
pub fn relative(path: &str, scan_root: Option<&str>) -> String {
    let path = path.replace('\\', "/");
    let input = Path::new(&path);
    // Synthetic source paths are already relative to the caller's project.
    // Real callers supply absolute paths, or a relative file that exists.
    let absolute = if input.is_absolute() {
        normalized(input)
    } else if input.exists() {
        std::env::current_dir()
            .map(|cwd| normalized(&cwd.join(input)))
            .unwrap_or_else(|_| input.to_path_buf())
    } else {
        return path;
    };
    let parent = absolute.parent().unwrap_or(&absolute);
    let root = parent
        .ancestors()
        .find(|dir| project(dir))
        .map(Path::to_path_buf)
        .or_else(|| {
            scan_root
                .map(Path::new)
                .map(normalized)
                .filter(|root| absolute.starts_with(root))
        })
        .unwrap_or_else(|| parent.to_path_buf());
    absolute
        .strip_prefix(root)
        .unwrap_or(&absolute)
        .to_string_lossy()
        .into_owned()
}

/// What the nearest project file says about a platform: it builds for it,
/// it clearly doesn't, or it doesn't say.
#[derive(Clone, Copy, PartialEq)]
enum Builds {
    Yes,
    No,
    Unknown,
}

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// iOS evidence in one directory: an Xcode project's build settings, a Swift
/// package's platforms, or an XcodeGen spec.
fn ios_in(dir: &Path) -> Builds {
    let mut verdict = Builds::Unknown;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("xcodeproj") {
                if let Some(pbx) = read(&path.join("project.pbxproj")) {
                    if pbx.contains("iphoneos") || pbx.contains("IPHONEOS_DEPLOYMENT_TARGET") {
                        return Builds::Yes;
                    }
                    if pbx.contains("SDKROOT = macosx") || pbx.contains("MACOSX_DEPLOYMENT_TARGET") {
                        verdict = Builds::No;
                    }
                }
            }
        }
    }
    if let Some(pkg) = read(&dir.join("Package.swift")) {
        if pkg.contains(".iOS(") || pkg.contains(".iOS,") {
            return Builds::Yes;
        }
        if pkg.contains("platforms:") {
            verdict = Builds::No;
        }
    }
    if let Some(spec) = read(&dir.join("project.yml")) {
        if spec.contains("iOS") {
            return Builds::Yes;
        }
        if spec.contains("macOS") {
            verdict = Builds::No;
        }
    }
    verdict
}

/// Android evidence in one directory: the module's Gradle build file.
fn android_in(dir: &Path) -> Builds {
    for name in ["build.gradle.kts", "build.gradle"] {
        if let Some(build) = read(&dir.join(name)) {
            // Android plugins come in many spellings (com.android.application,
            // androidTarget(), convention plugins such as `app.android.feature`);
            // a JVM or desktop-only module doesn't mention Android at all.
            let lower = build.to_ascii_lowercase();
            if lower.contains("android") {
                return Builds::Yes;
            }
            // Only an explicit JVM or desktop target rules Android out; an
            // empty or plugin-less build file says nothing.
            if ["kotlin(\"jvm\")", "kotlin.jvm", "jvm(", "compose.desktop", "org.jetbrains.compose"]
                .iter()
                .any(|s| lower.contains(s))
            {
                return Builds::No;
            }
            return Builds::Unknown;
        }
    }
    Builds::Unknown
}

static VERDICTS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<(PathBuf, bool), bool>>> = std::sync::OnceLock::new();

/// Whether the source at `path` ships to an iPhone/iPad (Swift) or an Android
/// phone/tablet (Kotlin), judged by the nearest project file that says.
/// No project file at all keeps today's behaviour: the file is checked.
pub fn ships_to_phone(path: &str, ios: bool) -> bool {
    let path = path.replace('\\', "/");
    let input = Path::new(&path);
    let absolute = if input.is_absolute() {
        normalized(input)
    } else if input.exists() {
        match std::env::current_dir() {
            Ok(cwd) => normalized(&cwd.join(input)),
            Err(_) => return true,
        }
    } else {
        return true;
    };
    if !ios
        && absolute
            .components()
            .any(|c| matches!(c.as_os_str().to_str(), Some("desktopMain" | "jvmMain" | "iosMain" | "jsMain" | "wasmJsMain")))
    {
        return false;
    }
    let Some(dir) = absolute.parent() else { return true };
    let cache = VERDICTS.get_or_init(Default::default);
    let key = (dir.to_path_buf(), ios);
    if let Some(v) = cache.lock().ok().and_then(|c| c.get(&key).copied()) {
        return v;
    }
    let mut ships = true;
    for ancestor in dir.ancestors() {
        match if ios { ios_in(ancestor) } else { android_in(ancestor) } {
            Builds::Yes => break,
            Builds::No => {
                ships = false;
                break;
            }
            Builds::Unknown => {}
        }
        if ancestor.join(".git").exists() {
            break;
        }
    }
    if let Ok(mut c) = cache.lock() {
        c.insert(key, ships);
    }
    ships
}
