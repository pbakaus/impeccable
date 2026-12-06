use crate::{name, Project, State};

/// GitHub reads CODEOWNERS from the repository root, `.github/`, or `docs/`.
pub(crate) fn codeowners(p: &Project<'_>) -> Option<State> {
    if p.files.is_empty() {
        return None;
    }
    let found = ["CODEOWNERS", ".github/CODEOWNERS", "docs/CODEOWNERS"]
        .iter()
        .any(|path| p.has(path));
    Some(if found { State::Checked } else { State::Failing })
}

/// Root LICENSE/LICENCE/COPYING file, or a declared license in a root manifest.
pub(crate) fn license_present(p: &Project<'_>) -> Option<State> {
    if p.files.is_empty() {
        return None;
    }
    let file_found = p.files.iter().any(|f| {
        if f.contains('/') {
            return false;
        }
        let lower = name(f).to_ascii_lowercase();
        let stem = lower.split('.').next().unwrap_or("");
        matches!(stem, "license" | "licence" | "copying")
            || lower.starts_with("license-")
            || lower.starts_with("licence-")
            || lower.starts_with("license_")
    });
    if file_found {
        return Some(State::Checked);
    }
    let manifest_found = ["package.json", "Cargo.toml", "pyproject.toml"]
        .iter()
        .any(|m| p.has(m) && p.fact(m).is_some_and(|f| f.manifest_license));
    Some(if manifest_found {
        State::Checked
    } else {
        State::Failing
    })
}
