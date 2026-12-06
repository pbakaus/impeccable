use crate::{name, Project, State};

/// Dependency lockfile committed alongside the repository's package manifest(s).
pub(crate) fn lockfile_committed(p: &Project<'_>) -> Option<State> {
    if !p.has_manifest {
        return None;
    }
    const JS_LOCKS: &[&str] = &[
        "package-lock.json",
        "pnpm-lock.yaml",
        "yarn.lock",
        "bun.lock",
        "bun.lockb",
        "npm-shrinkwrap.json",
    ];
    const ALL_LOCKS: &[&str] = &[
        "package-lock.json",
        "pnpm-lock.yaml",
        "yarn.lock",
        "bun.lock",
        "bun.lockb",
        "npm-shrinkwrap.json",
        "Cargo.lock",
        "Gemfile.lock",
        "poetry.lock",
        "uv.lock",
        "Pipfile.lock",
        "pdm.lock",
        "go.sum",
        "composer.lock",
        "pubspec.lock",
        "mix.lock",
        "Package.resolved",
    ];
    let has_lock = |locks: &[&str]| {
        p.files
            .iter()
            .any(|f| f.matches('/').count() <= 2 && locks.contains(&name(f)))
    };

    // Pure Rust or Python libraries intentionally omit lockfiles by ecosystem convention.
    let only_rust_lib = p.has("Cargo.toml")
        && !p.has("package.json")
        && !p.has("src/main.rs")
        && !p.any(|f| f.ends_with("/src/main.rs"));
    let only_py_lib = (p.has("pyproject.toml") || p.has("setup.py"))
        && !p.has("package.json")
        && !p.has("Dockerfile")
        && !p.has("requirements.txt")
        && !p.is_web();
    let only_zero_dep_go = p.has("go.mod")
        && !p.has("package.json")
        && !p.has("Gemfile")
        && !p.has("Cargo.toml")
        && !p.has("pyproject.toml")
        && p.fact("go.mod").is_some_and(|f| !f.go_mod_has_require);
    if (only_rust_lib || only_py_lib || only_zero_dep_go) && !has_lock(ALL_LOCKS) {
        return None;
    }

    // Check primary root manifest's ecosystem lockfile when present so multi-sample repos
    // committing only one secondary lockfile don't pass falsely.
    if p.has("package.json") && !has_lock(JS_LOCKS) {
        return Some(State::Failing);
    }
    if p.has("Gemfile") && !has_lock(&["Gemfile.lock"]) {
        return Some(State::Failing);
    }
    if p.has("pubspec.yaml") && !has_lock(&["pubspec.lock"]) {
        return Some(State::Failing);
    }

    Some(if has_lock(ALL_LOCKS) {
        State::Checked
    } else {
        State::Failing
    })
}

/// Every external GitHub Action in `.github/workflows/*.yml` is pinned to a 40-char commit SHA.
pub(crate) fn actions_pinned_to_shas(p: &Project<'_>) -> Option<State> {
    let workflows: Vec<&String> = p
        .files
        .iter()
        .filter(|f| f.starts_with(".github/workflows/") && matches!(crate::ext(f), "yml" | "yaml"))
        .collect();
    if workflows.is_empty() {
        return None;
    }
    let mut saw_external = false;
    let mut iter = workflows.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.ci_uses_unpinned {
            return Some(State::Failing);
        }
        saw_external |= facts.ci_uses_external;
    }
    saw_external.then_some(State::Checked)
}

/// Every GitHub Actions workflow declares explicit `permissions:` without `write-all`.
pub(crate) fn workflow_least_privilege(p: &Project<'_>) -> Option<State> {
    let workflows: Vec<&String> = p
        .files
        .iter()
        .filter(|f| f.starts_with(".github/workflows/") && matches!(crate::ext(f), "yml" | "yaml"))
        .collect();
    if workflows.is_empty() {
        return None;
    }
    let mut iter = workflows.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if !facts.ci_least_privilege {
            return Some(State::Failing);
        }
    }
    Some(State::Checked)
}
