use crate::{ext, is_minified, is_test_path, Project, State, STYLE_EXTS, TEMPLATE_EXTS};

/// Web UI adapts to dark mode via prefers-color-scheme, Tailwind `dark:`, dark theme tokens, or theme provider.
pub(crate) fn dark_mode_respected(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    if p.any_dep("next-themes") {
        return Some(State::Checked);
    }
    let mut css_first: Vec<&String> = Vec::new();
    let mut ui_rest: Vec<&String> = Vec::new();
    for f in &p.files {
        let e = ext(f);
        if is_test_path(f) || is_minified(f) {
            continue;
        }
        if matches!(e, "css" | "scss" | "sass" | "less") {
            let lower_n = crate::name(f).to_ascii_lowercase();
            if lower_n.contains("dark") && (lower_n.contains("theme") || lower_n.starts_with("dark")) {
                return Some(State::Checked);
            }
            css_first.push(f);
        } else if crate::name(f).starts_with("tailwind.config.") {
            css_first.push(f);
        } else if STYLE_EXTS.contains(&e) || TEMPLATE_EXTS.contains(&e) {
            ui_rest.push(f);
        }
    }
    css_first.extend(ui_rest);
    if css_first.is_empty() {
        return None;
    }
    let mut iter = css_first.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.has_dark_mode {
            return Some(State::Checked);
        }
    }
    Some(State::Failing)
}
