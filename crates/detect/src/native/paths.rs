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
