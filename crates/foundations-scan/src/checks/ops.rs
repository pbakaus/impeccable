use crate::{ext, name, Project, State};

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
