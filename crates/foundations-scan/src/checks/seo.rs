use crate::{ext, is_minified, is_test_path, Project, State, TEMPLATE_EXTS, UI_EXTS};

/// XML sitemap file, route, or framework sitemap integration present.
pub(crate) fn sitemap(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const DEPS: &[&str] = &[
        "@astrojs/sitemap",
        "next-sitemap",
        "gatsby-plugin-sitemap",
        "@nuxtjs/sitemap",
        "vite-plugin-sitemap",
        "sitemap",
    ];
    if DEPS.iter().any(|d| p.any_dep(d)) {
        return Some(State::Checked);
    }
    let found = p.files.iter().any(|f| {
        if is_test_path(f) {
            return false;
        }
        let lower = f.to_ascii_lowercase();
        let n = crate::name(&lower);
        matches!(
            n,
            "sitemap.xml"
                | "sitemap.ts"
                | "sitemap.tsx"
                | "sitemap.js"
                | "sitemap.mjs"
                | "sitemap.xml.ts"
                | "sitemap.xml.js"
                | "sitemap.xml.tsx"
                | "[sitemap.xml].tsx"
                | "[sitemap.xml].ts"
                | "sitemap-index.xml"
                | "next-sitemap.js"
                | "next-sitemap.config.js"
                | "next-sitemap.config.mjs"
                | "next-sitemap.config.cjs"
                | "next-sitemap.config.ts"
                | "theme.toml"
                | "hugo.toml"
                | "hugo.yaml"
                | "hugo.json"
        ) || (n.starts_with("sitemap.") && n.contains("xml"))
    });
    if found {
        Some(State::Checked)
    } else if crate::checks::web::has_web_ui(p) {
        Some(State::Failing)
    } else {
        None
    }
}

/// Crawling policy present via robots.txt file, route, or sitemap generator config.
pub(crate) fn robots_txt(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let mut sitemap_configs: Vec<&String> = Vec::new();
    for f in &p.files {
        if is_test_path(f) {
            continue;
        }
        let lower = f.to_ascii_lowercase();
        let n = crate::name(&lower);
        if matches!(
            n,
            "robots.txt"
                | "robots.ts"
                | "robots.tsx"
                | "robots.js"
                | "robots.mjs"
                | "robots.txt.ts"
                | "robots.txt.js"
                | "robots.txt.tsx"
                | "[robots.txt].tsx"
                | "[robots.txt].ts"
                | "robotstxt.js"
                | "robotstxt.ts"
        ) {
            return Some(State::Checked);
        }
        if n.starts_with("next-sitemap") {
            sitemap_configs.push(f);
        }
    }
    let mut iter = sitemap_configs.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.generates_robots_txt {
            return Some(State::Checked);
        }
    }
    crate::checks::web::has_web_ui(p).then_some(State::Failing)
}

pub(crate) fn seo_candidate_files<'p>(p: &'p Project<'_>) -> Vec<&'p String> {
    let mut priority: Vec<&String> = Vec::new();
    let mut rest: Vec<&String> = Vec::new();
    for f in &p.files {
        if is_test_path(f) || is_minified(f) {
            continue;
        }
        let e = ext(f);
        if matches!(e, "css" | "scss" | "sass" | "less") {
            continue;
        }
        if !(UI_EXTS.contains(&e) || TEMPLATE_EXTS.contains(&e) || matches!(e, "ts" | "js" | "mjs"))
        {
            continue;
        }
        let lower = f.to_ascii_lowercase();
        let n = crate::name(&lower);
        if n.contains("seo")
            || n.contains("meta")
            || n.contains("head")
            || n.contains("layout")
            || n.contains("schema")
            || n.contains("json-ld")
            || n.contains("jsonld")
            || n.contains("structured")
            || matches!(
                n,
                "page.tsx"
                    | "page.jsx"
                    | "page.js"
                    | "root.tsx"
                    | "root.jsx"
                    | "index.html"
                    | "baseof.html"
                    | "_document.tsx"
                    | "_document.jsx"
                    | "_document.js"
                    | "theme.config.tsx"
                    | "theme.config.jsx"
                    | "contentlayer.config.ts"
            )
        {
            priority.push(f);
        } else {
            rest.push(f);
        }
    }
    priority.extend(rest);
    priority
}

/// Canonical URL links or framework canonical metadata configured.
pub(crate) fn canonical_urls(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let candidates = seo_candidate_files(p);
    if candidates.is_empty() {
        return None;
    }
    let mut iter = candidates.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.has_canonical_url {
            return Some(State::Checked);
        }
    }
    Some(State::Failing)
}

/// Schema.org JSON-LD structured data emitted for public pages.
pub(crate) fn structured_data(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    if p.any_dep("schema-dts") {
        return Some(State::Checked);
    }
    let candidates = seo_candidate_files(p);
    if candidates.is_empty() {
        return None;
    }
    let mut iter = candidates.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.has_structured_data {
            return Some(State::Checked);
        }
    }
    Some(State::Failing)
}

/// Pages configure both document titles and meta descriptions.
pub(crate) fn page_titles_and_descriptions(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let candidates = seo_candidate_files(p);
    if candidates.is_empty() {
        return None;
    }
    let mut saw_title = p.any_dep("nextra") || p.any_dep("nextra-theme-blog") || p.any_dep("nextra-theme-docs");
    let mut saw_desc = false;
    let mut iter = candidates.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.has_page_title {
            saw_title = true;
        }
        if facts.has_meta_description {
            saw_desc = true;
        }
        if saw_title && saw_desc {
            return Some(State::Checked);
        }
    }
    Some(State::Failing)
}

/// Images use framework image optimisation, responsive srcset, or explicit dimensions.
pub(crate) fn image_optimisation(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    if p.any_dep("@nuxt/image") || p.any_dep("gatsby-plugin-image") || p.any_dep("astro-imagetools")
    {
        return Some(State::Checked);
    }
    let mut priority: Vec<&String> = Vec::new();
    let mut rest: Vec<&String> = Vec::new();
    for f in &p.files {
        if is_test_path(f) || is_minified(f) {
            continue;
        }
        let e = ext(f);
        if matches!(e, "css" | "scss" | "sass" | "less") {
            continue;
        }
        if !(UI_EXTS.contains(&e)
            || TEMPLATE_EXTS.contains(&e)
            || matches!(e, "ts" | "js" | "mdx"))
        {
            continue;
        }
        let lower = f.to_ascii_lowercase();
        let n = crate::name(&lower);
        if n.contains("image")
            || n.contains("img")
            || n.contains("photo")
            || n.contains("gallery")
            || n.contains("cover")
            || n.contains("hero")
            || n.contains("card")
            || n.contains("thumbnail")
            || matches!(n, "index.html" | "page.tsx" | "page.jsx")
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
    let mut saw_raw = false;
    let mut iter = priority.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.has_image_opt {
            return Some(State::Checked);
        }
        if facts.has_raw_img {
            saw_raw = true;
        }
    }
    saw_raw.then_some(State::Failing)
}
