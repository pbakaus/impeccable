use std::collections::HashSet;

use crate::checks::{any_fact, has_web_app, is_public_web_site, CHECK_READ_CAP};
use crate::{ext, is_minified, is_test_path, name, Project, State, STYLE_EXTS, TEMPLATE_EXTS, UI_EXTS};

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

/// Web UI adapts to dark mode via prefers-color-scheme, Tailwind `dark:`, dark theme tokens, or mounted theme switcher.
pub(crate) fn dark_mode_respected(p: &Project<'_>) -> Option<State> {
    if p.notes_only() || !has_web_app(p) {
        return None;
    }
    if p.any_dep("@nuxtjs/color-mode") {
        return Some(State::Checked);
    }
    let mut css_first: Vec<&String> = Vec::new();
    let mut ui_templates: Vec<&String> = Vec::new();
    let mut scripts_rest: Vec<&String> = Vec::new();
    for f in &p.files {
        let e = ext(f);
        if is_test_path(f) || is_minified(f) {
            continue;
        }
        if matches!(e, "css" | "scss" | "sass" | "less") {
            let lower_n = name(f).to_ascii_lowercase();
            if lower_n.contains("dark") && (lower_n.contains("theme") || lower_n.starts_with("dark"))
            {
                return Some(State::Checked);
            }
            css_first.push(f);
        } else if UI_EXTS.contains(&e) || TEMPLATE_EXTS.contains(&e) {
            ui_templates.push(f);
        } else if STYLE_EXTS.contains(&e) {
            scripts_rest.push(f);
        }
    }
    css_first.extend(ui_templates);
    css_first.extend(scripts_rest);
    if css_first.is_empty() {
        return None;
    }
    let found = any_fact(p, css_first, CHECK_READ_CAP, |f| f.has_dark_mode)?;
    Some(if found { State::Checked } else { State::Failing })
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
        let n = name(&lower);
        let stem = n.split('.').next().unwrap_or("");
        let depth = f.matches('/').count();
        if depth <= 1
            && matches!(
                stem,
                "accessibility" | "accessibility-statement" | "accessibility_statement"
            )
            && matches!(ext(&lower), "md" | "mdx" | "txt" | "html")
        {
            return true;
        }
        lower.split('/').any(|seg| {
            let s = seg.split('.').next().unwrap_or("");
            matches!(
                s,
                "accessibility" | "accessibility-statement" | "accessibility_statement"
            )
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
    if found {
        Some(State::Checked)
    } else if is_public_web_site(p) {
        Some(State::Failing)
    } else {
        None
    }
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
            // Skip email templates, static error stubs, and docs/example pages
            if lower.contains("/emails/")
                || lower.contains("/mailers/")
                || lower.contains("/mailer/")
                || lower.contains("/email/")
                || lower.contains("/emails/")
                || lower.contains("/mail/")
                || lower.contains("mailer.html")
                || lower.contains("print.html")
                || lower.contains("pdf.html")
                || lower.contains("preview.html")
                || lower.contains("embed.html")
                || lower.contains("iframe.html")
                || lower.contains("storybook")
                || lower.contains("404.html")
                || lower.contains("500.html")
                || lower.contains("422.html")
                || lower.contains("offline.html")
                || lower.starts_with("docs/")
                || lower.contains("/docs/")
            {
                return false;
            }
            let nested_in_public = lower
                .strip_prefix("public/")
                .or_else(|| lower.split_once("/public/").map(|(_, rest)| rest))
                .is_some_and(|rest| rest.contains('/'));
            if nested_in_public {
                return false;
            }
            let n = name(&lower);
            matches!(
                n,
                "index.html"
                    | "app.html"
                    | "baseof.html"
                    | "base.html"
                    | "default.html"
                    | "base.njk"
                    | "default.njk"
                    | "base.liquid"
                    | "default.liquid"
                    | "layout.njk"
                    | "layout.liquid"
                    | "layout.hbs"
                    | "base.twig"
                    | "base.html.twig"
                    | "app.blade.php"
                    | "layout.blade.php"
                    | "guest.blade.php"
                    | "master.blade.php"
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
                    | "_htmldoc.html.erb"
            ) || n.starts_with("nuxt.config.")
                || (n.contains("layout")
                    && matches!(
                        ext(&lower),
                        "astro" | "html" | "erb" | "tsx" | "jsx" | "php" | "njk" | "liquid" | "twig" | "j2" | "jinja2"
                    ))
        })
        .collect()
}

/// Root HTML document sets the `lang` attribute.
pub(crate) fn html_lang(p: &Project<'_>) -> Option<State> {
    if p.notes_only() || !has_web_app(p) {
        return None;
    }
    let candidates = html_entry_files(p);
    if candidates.is_empty() {
        return None;
    }
    let mut saw_html = false;
    let found_missing = any_fact(p, candidates, CHECK_READ_CAP, |f| {
        if f.has_html_tag {
            saw_html = true;
            return !f.has_html_lang;
        }
        false
    })?;
    if found_missing {
        return Some(State::Failing);
    }
    saw_html.then_some(State::Checked)
}

/// Responsive viewport meta configured without disabling user pinch-zoom.
pub(crate) fn viewport_meta(p: &Project<'_>) -> Option<State> {
    if p.notes_only() || !has_web_app(p) {
        return None;
    }
    let is_mobile_webview = |lower: &str| {
        lower.contains("-ionic/")
            || lower.contains("/ionic/")
            || lower.contains("/cordova/")
            || lower.contains("/capacitor/")
    };
    let mut candidates: Vec<&String> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for f in html_entry_files(p) {
        if !is_mobile_webview(&f.to_ascii_lowercase()) && seen.insert(f.as_str()) {
            candidates.push(f);
        }
    }
    for f in &p.files {
        if is_test_path(f) || is_minified(f) {
            continue;
        }
        let lower = f.to_ascii_lowercase();
        if is_mobile_webview(&lower) {
            continue;
        }
        let n = name(&lower);
        let e = ext(&lower);
        if (n.contains("head") || n.contains("seo") || n.contains("meta"))
            && matches!(
                e,
                "html" | "htm" | "erb" | "astro" | "tsx" | "jsx" | "ts" | "js" | "vue" | "svelte"
            )
            && seen.insert(f.as_str())
        {
            candidates.push(f);
        }
    }
    let next_app = p.any_dep("next");
    let nuxt_app = p.files.iter().any(|f| name(f).starts_with("nuxt.config."));
    if candidates.is_empty() && !next_app && !nuxt_app {
        return None;
    }
    let mut saw_viewport = next_app || nuxt_app;
    let mut saw_html = false;
    let zoom_disabled = any_fact(p, candidates, CHECK_READ_CAP, |f| {
        saw_viewport |= f.has_viewport_meta;
        saw_html |= f.has_html_tag;
        f.viewport_disables_zoom
    })?;
    if zoom_disabled {
        return Some(State::Failing);
    }
    if saw_viewport {
        Some(State::Checked)
    } else if saw_html {
        // When read-capped, never report absence as Failing.
        (!p.read_capped.get() && !p.truncated).then_some(State::Failing)
    } else {
        None
    }
}

/// Skip-to-main-content link present in layout, header, or navigation.
pub(crate) fn skip_link(p: &Project<'_>) -> Option<State> {
    if p.notes_only() || !is_public_web_site(p) {
        return None;
    }
    let mut priority: Vec<&String> = Vec::new();
    let mut rest: Vec<&String> = Vec::new();
    for f in &p.files {
        if is_test_path(f) || is_minified(f) {
            continue;
        }
        let e = ext(f);
        if !(UI_EXTS.contains(&e) || TEMPLATE_EXTS.contains(&e) || matches!(e, "js" | "ts"))
            || matches!(e, "css" | "scss" | "sass" | "less")
        {
            continue;
        }
        let lower = f.to_ascii_lowercase();
        let n = name(&lower);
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
                    | "base.njk"
                    | "base.liquid"
                    | "default.njk"
                    | "app.blade.php"
                    | "application.html.erb"
                    | "+layout.svelte"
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
    let found = any_fact(p, priority, CHECK_READ_CAP, |f| f.has_skip_link)?;
    Some(if found { State::Checked } else { State::Failing })
}

/// Custom runtime error page or ErrorBoundary present to recover from crashes.
pub(crate) fn error_page(p: &Project<'_>) -> Option<State> {
    if p.notes_only() || !has_web_app(p) {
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
        let n = name(&lower);
        let e = ext(&lower);
        let is_next_app_error = matches!(
            n,
            "error.tsx" | "error.jsx" | "error.js" | "global-error.tsx" | "global-error.jsx" | "global-error.js"
        ) && (lower.starts_with("app/")
            || lower.starts_with("src/app/")
            || lower.contains("/app/"));
        if is_next_app_error
            || matches!(
                n,
                "_error.tsx"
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
                    | "500.blade.php"
                    | "500.html.j2"
                    | "500.jinja"
            )
            || (matches!(e, "tsx" | "jsx" | "ts" | "js" | "vue" | "svelte")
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
    // Pure static site generators have no server/client runtime crash surface unless opting in.
    let is_static_generator = p.any_dep("@docusaurus/core")
        || p.any_dep("vitepress")
        || p.any_dep("vuepress")
        || p.any_dep("@11ty/eleventy")
        || p.files.iter().any(|f| {
            let l = f.to_ascii_lowercase();
            let n = name(&l);
            n.starts_with("astro.config.")
                || n.starts_with("gatsby-config.")
                || matches!(
                    n,
                    "theme.toml"
                        | "hugo.toml"
                        | "hugo.yaml"
                        | "hugo.json"
                        | "_config.yml"
                        | ".eleventy.js"
                        | "eleventy.config.js"
                        | "eleventy.config.mjs"
                        | "eleventy.config.cjs"
                        | "mkdocs.yml"
                        | "mkdocs.yaml"
                )
                || l.contains("layouts/_default/baseof.html")
                || l.contains("layouts/_partials/head.html")
                || l.starts_with("config/_default/")
        });
    if is_static_generator {
        return None;
    }
    let found = any_fact(p, candidates, CHECK_READ_CAP, |f| f.error_boundary)?;
    Some(if found { State::Checked } else { State::Failing })
}

/// Custom web fonts use font-display swap/fallback, preload, or a framework font loader.
pub(crate) fn font_loading(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    if p.dep_prefix("@fontsource/")
        || p.dep_prefix("@fontsource-variable/")
        || p.any_dep("geist")
        || p.any_dep("@nuxt/fonts")
        || p.any_dep("@nuxtjs/google-fonts")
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
        let n = name(&lower);
        let e = ext(&lower);
        if n.contains("font")
            || n.starts_with("astro.config.")
            || n.starts_with("nuxt.config.")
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
                    | "base.njk"
                    | "base.liquid"
                    | "app.blade.php"
                    | "_head.html.erb"
                    | "application.html.erb"
                    | "main.js"
                    | "main.ts"
                    | "main.tsx"
            )
        {
            if UI_EXTS.contains(&e) || TEMPLATE_EXTS.contains(&e) || matches!(e, "ts" | "js" | "mjs")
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
    if any_fact(p, priority, CHECK_READ_CAP, |f| {
        saw_raw_font |= f.has_raw_custom_font;
        f.has_good_font_loading
    })? {
        return Some(State::Checked);
    }
    (saw_raw_font && has_web_app(p)).then_some(State::Failing)
}

/// UI `<img>` elements provide an `alt` attribute (empty `alt=""` for decorative images).
/// Aggregates counts across files so a single isolated local miss in a large codebase does not
/// falsely fail the entire repository.
pub(crate) fn image_alt_text(p: &Project<'_>) -> Option<State> {
    if p.notes_only() || !has_web_app(p) {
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
    let mut total_imgs = 0u32;
    let mut missing_alt = 0u32;
    let capped = candidates.len() > CHECK_READ_CAP;
    any_fact(p, candidates, CHECK_READ_CAP, |f| {
        total_imgs = total_imgs.saturating_add(f.img_total);
        missing_alt = missing_alt.saturating_add(f.img_missing_alt);
        missing_alt >= 2
    })?;
    if total_imgs == 0 {
        return None;
    }
    if missing_alt == 0 {
        (!capped).then_some(State::Checked)
    } else if missing_alt >= 2 || total_imgs <= 3 {
        Some(State::Failing)
    } else {
        None
    }
}

/// Interactive form `<input>` and `<textarea>` elements carry accessible labels or ARIA labels.
/// Aggregates counts across files so a single isolated local miss in a large codebase (where a
/// parent component may supply the label) does not falsely fail the entire repository.
pub(crate) fn form_inputs_labelled(p: &Project<'_>) -> Option<State> {
    if p.notes_only() || !has_web_app(p) {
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
    let mut total_inputs = 0u32;
    let mut unlabelled = 0u32;
    let capped = candidates.len() > CHECK_READ_CAP;
    any_fact(p, candidates, CHECK_READ_CAP, |f| {
        total_inputs = total_inputs.saturating_add(f.form_input_total);
        unlabelled = unlabelled.saturating_add(f.form_input_unlabelled);
        unlabelled >= 2
    })?;
    if total_inputs == 0 {
        return None;
    }
    if unlabelled == 0 {
        (!capped).then_some(State::Checked)
    } else if unlabelled >= 2 || total_inputs <= 3 {
        Some(State::Failing)
    } else {
        None
    }
}
