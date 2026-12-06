use crate::{ext, is_minified, is_test_path, Project, State, STYLE_EXTS, TEMPLATE_EXTS};

/// True when the repository contains at least one non-test web UI template/page file.
pub(crate) fn has_web_ui(p: &Project<'_>) -> bool {
    p.files.iter().any(|f| {
        if is_test_path(f) || is_minified(f) {
            return false;
        }
        let lower = f.to_ascii_lowercase();
        if lower.contains("/emails/") || lower.contains("/mailers/") || lower.contains("/email/") {
            return false;
        }
        matches!(
            ext(&lower),
            "html" | "htm" | "tsx" | "jsx" | "astro" | "svelte" | "vue" | "erb" | "mdx"
        )
    })
}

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

/// Public accessibility statement page or document present.
pub(crate) fn accessibility_statement(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let found = p.files.iter().any(|f| {
        if is_test_path(f) {
            return false;
        }
        let lower = f.to_ascii_lowercase();
        let n = crate::name(&lower);
        let stem = n.split('.').next().unwrap_or("");
        let depth = f.matches('/').count();
        if depth <= 1
            && matches!(stem, "accessibility" | "accessibility-statement" | "accessibility_statement")
            && matches!(ext(&lower), "md" | "mdx" | "txt" | "html")
        {
            return true;
        }
        lower.split('/').any(|seg| {
            let s = seg.split('.').next().unwrap_or("");
            matches!(s, "accessibility" | "accessibility-statement" | "accessibility_statement")
        }) && crate::PAGE_EXTS.contains(&ext(&lower))
            && (lower.starts_with("app/")
                || lower.starts_with("src/app/")
                || lower.starts_with("pages/")
                || lower.starts_with("src/pages/")
                || lower.starts_with("routes/")
                || lower.starts_with("src/routes/")
                || lower.starts_with("content/")
                || lower.starts_with("legal/")
                || lower.starts_with("docs/"))
    });
    Some(if found { State::Checked } else { State::Failing })
}

/// Candidate root HTML / layout entry files in a web repository.
fn html_entry_files<'p>(p: &'p Project<'_>) -> Vec<&'p String> {
    p.files
        .iter()
        .filter(|f| {
            if is_test_path(f) || is_minified(f) {
                return false;
            }
            let lower = f.to_ascii_lowercase();
            // Skip email templates, static error stubs, dev previews, and third-party CMS embeds
            if lower.contains("/emails/")
                || lower.contains("/mailers/")
                || lower.contains("/email/")
                || lower.contains("mailer.html")
                || lower.contains("lookbook")
                || lower.contains("decapcms")
                || lower.contains("doorkeeper/admin")
                || lower.contains("404.html")
                || lower.contains("500.html")
                || lower.contains("422.html")
                || lower.contains("offline.html")
            {
                return false;
            }
            let n = crate::name(&lower);
            matches!(
                n,
                "index.html"
                    | "app.html"
                    | "baseof.html"
                    | "base.html"
                    | "layout.tsx"
                    | "layout.jsx"
                    | "layout.astro"
                    | "document.tsx"
                    | "_document.tsx"
                    | "_document.jsx"
                    | "_document.js"
                    | "root.tsx"
                    | "root.jsx"
                    | "application.html.erb"
            ) || (lower.contains("layout") && matches!(ext(&lower), "astro" | "html" | "erb" | "tsx" | "jsx"))
        })
        .collect()
}

/// Root HTML document sets the `lang` attribute.
pub(crate) fn html_lang(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let candidates = html_entry_files(p);
    if candidates.is_empty() {
        return None;
    }
    let mut saw_html = false;
    let mut iter = candidates.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.has_html_tag {
            saw_html = true;
            if !facts.has_html_lang {
                return Some(State::Failing);
            }
        }
    }
    saw_html.then_some(State::Checked)
}

/// Responsive viewport meta configured without disabling user pinch-zoom.
pub(crate) fn viewport_meta(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let is_mobile_webview = |lower: &str| {
        lower.contains("-ionic/")
            || lower.contains("/ionic/")
            || lower.contains("/cordova/")
            || lower.contains("/capacitor/")
    };
    let mut candidates: Vec<&String> = html_entry_files(p)
        .into_iter()
        .filter(|f| !is_mobile_webview(&f.to_ascii_lowercase()))
        .collect();
    for f in &p.files {
        if is_test_path(f) || is_minified(f) {
            continue;
        }
        let lower = f.to_ascii_lowercase();
        if is_mobile_webview(&lower) {
            continue;
        }
        let n = crate::name(&lower);
        let e = ext(&lower);
        if (n.contains("head") || n.contains("seo") || n.contains("meta"))
            && matches!(e, "html" | "htm" | "erb" | "astro" | "tsx" | "jsx" | "ts" | "js" | "vue" | "svelte")
            && !candidates.contains(&f)
        {
            candidates.push(f);
        }
    }
    // Next.js (App or Pages Router) and Nuxt inject a responsive viewport meta by default
    // unless explicitly overridden to disable user zoom.
    let next_app = p.any_dep("next");
    let nuxt_app = p.files.iter().any(|f| crate::name(f).starts_with("nuxt.config."));
    if candidates.is_empty() && !next_app && !nuxt_app {
        return None;
    }
    let mut saw_viewport = next_app || nuxt_app;
    let mut saw_html = false;
    let mut iter = candidates.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.viewport_disables_zoom {
            return Some(State::Failing);
        }
        if facts.has_viewport_meta {
            saw_viewport = true;
        }
        if facts.has_html_tag {
            saw_html = true;
        }
    }
    if saw_viewport {
        Some(State::Checked)
    } else if saw_html {
        Some(State::Failing)
    } else {
        None
    }
}

/// Skip-to-main-content link present in layout, header, or navigation.
pub(crate) fn skip_link(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let mut priority: Vec<&String> = Vec::new();
    let mut rest: Vec<&String> = Vec::new();
    for f in &p.files {
        if is_test_path(f) || is_minified(f) {
            continue;
        }
        let e = ext(f);
        if !(crate::UI_EXTS.contains(&e)
            || TEMPLATE_EXTS.contains(&e)
            || matches!(e, "js" | "ts"))
        {
            continue;
        }
        if matches!(e, "css" | "scss" | "sass" | "less") {
            continue;
        }
        let lower = f.to_ascii_lowercase();
        let n = crate::name(&lower);
        if n.contains("layout")
            || n.contains("header")
            || n.contains("navbar")
            || n.contains("topbar")
            || n.contains("nav")
            || n.contains("shell")
            || n.contains("skip")
            || matches!(
                n,
                "index.html"
                    | "app.html"
                    | "root.tsx"
                    | "root.jsx"
                    | "baseof.html"
                    | "base.html"
                    | "application.html.erb"
                    | "_app.tsx"
                    | "_app.jsx"
                    | "_app.js"
                    | "app.tsx"
                    | "app.jsx"
                    | "app.vue"
            )
        {
            priority.push(f);
        } else {
            rest.push(f);
        }
    }
    priority.extend(rest);
    if priority.is_empty() {
        return None;
    }
    let mut iter = priority.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.has_skip_link {
            return Some(State::Checked);
        }
    }
    Some(State::Failing)
}

/// Custom runtime error page or ErrorBoundary present to recover from crashes.
pub(crate) fn error_page(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    if p.any_dep("react-error-boundary") {
        return Some(State::Checked);
    }
    let mut has_error_file = false;
    let mut candidates: Vec<&String> = Vec::new();
    for f in &p.files {
        if is_test_path(f) || is_minified(f) {
            continue;
        }
        let lower = f.to_ascii_lowercase();
        let n = crate::name(&lower);
        let e = ext(&lower);
        if matches!(
            n,
            "error.tsx"
                | "error.jsx"
                | "error.ts"
                | "error.js"
                | "global-error.tsx"
                | "global-error.jsx"
                | "global-error.ts"
                | "global-error.js"
                | "_error.tsx"
                | "_error.jsx"
                | "_error.js"
                | "+error.svelte"
                | "error.vue"
                | "500.tsx"
                | "500.jsx"
                | "500.js"
                | "500.html"
                | "500.astro"
                | "500.svelte"
                | "500.html.erb"
        ) || (matches!(e, "tsx" | "jsx" | "ts" | "js" | "vue" | "svelte")
            && (n.contains("errorboundary")
                || n.contains("error-boundary")
                || n.contains("error_boundary")))
        {
            has_error_file = true;
            break;
        }
        if matches!(
            n,
            "root.tsx"
                | "root.jsx"
                | "__root.tsx"
                | "__root.jsx"
                | "app.tsx"
                | "app.jsx"
                | "_app.tsx"
                | "_app.jsx"
                | "_app.js"
                | "main.tsx"
                | "main.jsx"
                | "layout.tsx"
                | "layout.jsx"
        ) {
            candidates.push(f);
        }
    }
    if has_error_file {
        return Some(State::Checked);
    }
    if !has_web_ui(p) {
        return None;
    }
    // Pure static site generators (Hugo, Astro, Jekyll, Eleventy) have no server/client
    // runtime crash surface unless they explicitly opt into an error page.
    let is_static_generator = p.files.iter().any(|f| {
        let l = f.to_ascii_lowercase();
        let n = crate::name(&l);
        n.starts_with("astro.config.")
            || matches!(
                n,
                "theme.toml" | "hugo.toml" | "hugo.yaml" | "hugo.json" | "_config.yml" | ".eleventy.js" | "eleventy.config.js"
            )
            || l.contains("layouts/_default/baseof.html")
            || l.contains("layouts/_partials/head.html")
    });
    if is_static_generator {
        return None;
    }
    let mut iter = candidates.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.error_boundary {
            return Some(State::Checked);
        }
    }
    Some(State::Failing)
}

/// Custom web fonts use font-display swap/fallback, preload, or a framework font loader.
pub(crate) fn font_loading(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    if p.dep_prefix("@fontsource/")
        || p.dep_prefix("@fontsource-variable/")
        || p.any_dep("geist")
    {
        return Some(State::Checked);
    }
    let mut priority: Vec<&String> = Vec::new();
    let mut styles: Vec<&String> = Vec::new();
    for f in &p.files {
        if is_test_path(f) || is_minified(f) {
            continue;
        }
        let lower = f.to_ascii_lowercase();
        let n = crate::name(&lower);
        let e = ext(&lower);
        if n.contains("font")
            || n.starts_with("astro.config.")
            || matches!(
                n,
                "layout.tsx"
                    | "layout.jsx"
                    | "layout.astro"
                    | "_app.tsx"
                    | "_app.jsx"
                    | "_app.js"
                    | "_document.tsx"
                    | "_document.jsx"
                    | "_document.js"
                    | "root.tsx"
                    | "root.jsx"
                    | "index.html"
                    | "app.html"
                    | "head.html"
                    | "_head.html.erb"
                    | "application.html.erb"
                    | "main.js"
                    | "main.ts"
                    | "main.tsx"
            )
        {
            if crate::UI_EXTS.contains(&e)
                || TEMPLATE_EXTS.contains(&e)
                || matches!(e, "ts" | "js" | "mjs")
            {
                priority.push(f);
            }
        } else if matches!(e, "css" | "scss" | "sass" | "less") {
            styles.push(f);
        }
    }
    priority.extend(styles);
    if priority.is_empty() {
        return None;
    }
    let mut saw_raw_font = false;
    let mut iter = priority.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.has_good_font_loading {
            return Some(State::Checked);
        }
        if facts.has_raw_custom_font {
            saw_raw_font = true;
        }
    }
    saw_raw_font.then_some(State::Failing)
}

/// Every UI `<img>` element provides an `alt` attribute (empty `alt=""` for decorative images).
pub(crate) fn image_alt_text(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let candidates: Vec<&String> = p
        .files
        .iter()
        .filter(|f| {
            if is_test_path(f) || is_minified(f) {
                return false;
            }
            let lower = f.to_ascii_lowercase();
            if lower.starts_with("docs/")
                || lower.contains("/docs/")
                || lower.contains("/emails/")
                || lower.contains("/mailers/")
                || lower.contains("/email/")
                || lower.contains("transaction-processes/")
            {
                return false;
            }
            matches!(
                ext(&lower),
                "html" | "htm" | "tsx" | "jsx" | "js" | "astro" | "vue" | "svelte" | "erb" | "mdx"
            )
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let mut saw_img = false;
    let mut iter = candidates.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.img_missing_alt {
            return Some(State::Failing);
        }
        if facts.has_img_tag {
            saw_img = true;
        }
    }
    saw_img.then_some(State::Checked)
}

/// Interactive form `<input>` and `<textarea>` elements carry labels or ARIA labels.
pub(crate) fn form_inputs_labelled(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let candidates: Vec<&String> = p
        .files
        .iter()
        .filter(|f| {
            if is_test_path(f) || is_minified(f) {
                return false;
            }
            let lower = f.to_ascii_lowercase();
            if lower.starts_with("docs/")
                || lower.contains("/docs/")
                || lower.contains("/vendor/")
                || lower.contains("/emails/")
                || lower.contains("/mailers/")
                || lower.contains("/email/")
            {
                return false;
            }
            matches!(
                ext(&lower),
                "html" | "htm" | "tsx" | "jsx" | "js" | "astro" | "vue" | "svelte" | "erb"
            )
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let mut saw_input = false;
    let mut iter = candidates.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.unlabelled_form_input {
            return Some(State::Failing);
        }
        if facts.has_form_input {
            saw_input = true;
        }
    }
    saw_input.then_some(State::Checked)
}
