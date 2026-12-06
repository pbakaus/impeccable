use crate::{ext, is_minified, is_test_path, name, Project, State};

/// Preview deployments configured via platform config or a PR deploy workflow.
pub(crate) fn preview_deployments(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const CONFIGS: &[&str] = &[
        "vercel.json",
        "netlify.toml",
        "wrangler.toml",
        "wrangler.jsonc",
        "wrangler.json",
        "render.yaml",
        "amplify.yml",
    ];
    let config_found = p
        .files
        .iter()
        .any(|f| f.matches('/').count() <= 2 && CONFIGS.contains(&name(f)));
    if config_found {
        return Some(State::Checked);
    }
    let workflows: Vec<&String> = p
        .files
        .iter()
        .filter(|f| f.starts_with(".github/workflows/") && matches!(ext(f), "yml" | "yaml"))
        .collect();
    let mut iter = workflows.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.ci_preview_deploy {
            return Some(State::Checked);
        }
    }
    Some(State::Failing)
}

/// Self-serve account deletion route, action, or settings UI present.
pub(crate) fn account_deletion(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let mut candidates: Vec<&String> = Vec::new();
    for f in &p.files {
        if is_test_path(f) || is_minified(f) {
            continue;
        }
        let lower = f.to_ascii_lowercase();
        let n = name(&lower);
        if n.contains("delete-account")
            || n.contains("delete_account")
            || n.contains("deleteaccount")
            || n.contains("close-account")
            || n.contains("remove-account")
        {
            return Some(State::Checked);
        }
        if matches!(
            ext(&lower),
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "go" | "py" | "rb" | "php" | "erb" | "html" | "vue" | "svelte" | "dart"
        ) && (lower.contains("account")
            || lower.contains("user")
            || lower.contains("profile")
            || lower.contains("auth")
            || lower.contains("setting")
            || lower.contains("login")
            || lower.contains("security")
            || lower.contains("collective"))
        {
            candidates.push(f);
        }
    }
    let mut iter = candidates.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.has_account_deletion {
            return Some(State::Checked);
        }
    }
    Some(State::Failing)
}
