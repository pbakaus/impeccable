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

/// Real test files live in the repository alongside code.
pub(crate) fn tests_exist(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const CODE_EXTS: &[&str] = &[
        "js", "jsx", "ts", "tsx", "mjs", "cjs", "py", "rb", "go", "rs", "php", "java", "kt",
        "swift", "dart", "ex", "exs", "cs", "cpp", "cc", "c", "vue", "svelte",
    ];
    let found = p.files.iter().any(|f| {
        let e = crate::ext(f);
        if !CODE_EXTS.contains(&e) {
            return false;
        }
        let n = name(f).to_ascii_lowercase();
        let stem = n.strip_suffix(&format!(".{e}")).unwrap_or(&n);
        if n.contains(".test.")
            || n.contains(".spec.")
            || stem.ends_with("_test")
            || stem.ends_with("_spec")
            || (e == "py" && stem.starts_with("test_"))
            || (matches!(e, "java" | "kt" | "php" | "cs" | "swift")
                && (stem.ends_with("test") || stem.ends_with("tests")))
        {
            return true;
        }
        let lower = f.to_ascii_lowercase();
        lower.split('/').any(|seg| {
            matches!(seg, "tests" | "test" | "__tests__" | "spec" | "e2e")
        }) && !matches!(
            stem,
            "setup" | "config" | "helpers" | "helper" | "utils" | "util" | "index" | "types" | "conftest"
        ) && !lower.contains("/fixtures/")
            && !lower.contains("/__fixtures__/")
            && !lower.contains("/__mocks__/")
    });
    Some(if found { State::Checked } else { State::Failing })
}
