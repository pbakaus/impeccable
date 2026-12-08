use crate::checks::{
    any_fact, has_accounts, has_order_commerce, is_public_web_site, is_static_or_content_site,
    CHECK_READ_CAP,
};
use crate::{ext, is_minified, is_test_path, name, Project, State, TEMPLATE_EXTS, UI_EXTS};

/// XML sitemap file, route, or framework sitemap integration present.
pub(crate) fn sitemap(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const DEPS: &[&str] = &[
        "@astrojs/sitemap",
        "astro-sitemap",
        "next-sitemap",
        "gatsby-plugin-sitemap",
        "gatsby-plugin-advanced-sitemap",
        "@nuxtjs/sitemap",
        "@nuxtjs/seo",
        "nuxt-simple-sitemap",
        "nuxt-sitemap",
        "vite-plugin-sitemap",
        "vite-plugin-pages-sitemap",
        "@docusaurus/plugin-sitemap",
        "@docusaurus/preset-classic",
        "vitepress",
        "eleventy-plugin-sitemap",
        "@11ty/eleventy-plugin-sitemap",
        "@quasibit/eleventy-plugin-sitemap",
        "remix-sitemap",
        "@nasa-gcn/remix-seo",
        "super-sitemap",
        "svelte-sitemap",
        "sitemap",
    ];
    let dep_found = DEPS.iter().any(|d| p.any_dep(d))
        || p.other_dep("Gemfile", "jekyll-sitemap")
        || p.other_dep("Gemfile", "sitemap_generator")
        || p.other_dep("composer.json", "spatie/laravel-sitemap")
        || p.other_dep("pyproject.toml", "sphinx-sitemap")
        || p.other_dep("requirements.txt", "sphinx-sitemap");
    if dep_found {
        return Some(State::Checked);
    }
    // Hugo and MkDocs generate sitemap.xml automatically as part of their built-in build.
    let auto_ssg = p.hugo()
        || p.has("mkdocs.yml")
        || p.has("mkdocs.yaml")
        || p.files.iter().any(|f| {
            let l = f.to_ascii_lowercase();
            matches!(
                l.as_str(),
                "config/_default/hugo.toml"
                    | "config/_default/hugo.yaml"
                    | "config/_default/config.toml"
                    | "config/_default/config.yaml"
            )
        });
    if auto_ssg {
        return Some(State::Checked);
    }
    let found = p.files.iter().any(|f| {
        if is_test_path(f) {
            return false;
        }
        let lower = f.to_ascii_lowercase();
        let n = name(&lower);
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
                | "sitemap.xml.jsx"
                | "sitemap[.]xml.ts"
                | "sitemap[.]xml.tsx"
                | "sitemap[.]xml.js"
                | "sitemap[.]xml.jsx"
                | "[sitemap.xml].tsx"
                | "[sitemap.xml].ts"
                | "sitemap-index.xml"
                | "next-sitemap.js"
                | "next-sitemap.config.js"
                | "next-sitemap.config.mjs"
                | "next-sitemap.config.cjs"
                | "next-sitemap.config.ts"
                | "theme.toml"
                | "sitemaps.py"
                | "sitemap.py"
                | "sitemaps_controller.rb"
                | "sitemap_controller.rb"
                | "sitemap.njk"
                | "sitemap.liquid"
                | "sitemap.hbs"
                | "sitemap.11ty.js"
                | "sitemap.11ty.cjs"
                | "sitemap.11ty.mjs"
        ) || (n.starts_with("sitemap.")
            && (n.contains("xml")
                || matches!(
                    ext(&lower),
                    "erb" | "builder" | "njk" | "liquid" | "hbs" | "twig" | "php"
                )))
            || lower.contains("/sitemap.xml/route.")
            || lower.contains("/sitemap/route.")
            || lower.contains("/sitemap.xml/+server.")
            || lower.contains("/sitemap/+server.")
            || lower.contains("/routes/sitemap")
    });
    if found {
        return Some(State::Checked);
    }
    // Check Django (`django.contrib.sitemaps`) and Jekyll (`jekyll-sitemap` in `_config.yml`).
    let config_candidates: Vec<&String> = p
        .files
        .iter()
        .filter(|f| {
            !is_test_path(f)
                && f.matches('/').count() <= 2
                && matches!(name(f), "_config.yml" | "_config.yaml" | "urls.py" | "settings.py")
        })
        .collect();
    if any_fact(p, config_candidates, 15, |f| f.has_sitemap_config)? {
        return Some(State::Checked);
    }
    // Sitemaps apply to marketing, content, and commerce sites; skip failing on authenticated apps
    // that have user accounts without commerce or a static/content generator.
    let applicable = is_public_web_site(p)
        && (!has_accounts(p) || has_order_commerce(p) || is_static_or_content_site(p));
    applicable.then_some(State::Failing)
}

/// Public marketing, content, or commerce site where SEO signals apply (excludes authenticated apps).
fn is_seo_site(p: &Project<'_>) -> bool {
    is_public_web_site(p)
        && (!has_accounts(p) || has_order_commerce(p) || is_static_or_content_site(p))
}

/// Crawling policy present via robots.txt file, route, or sitemap generator config.
pub(crate) fn robots_txt(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const DEPS: &[&str] = &[
        "@nuxtjs/robots",
        "nuxt-robots",
        "@nuxtjs/seo",
        "gatsby-plugin-robots-txt",
        "astro-robots-txt",
        "astro-robots",
    ];
    if DEPS.iter().any(|d| p.any_dep(d)) {
        return Some(State::Checked);
    }
    let mut sitemap_configs: Vec<&String> = Vec::new();
    for f in &p.files {
        if is_test_path(f) {
            continue;
        }
        let lower = f.to_ascii_lowercase();
        let n = name(&lower);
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
                | "robots.txt.jsx"
                | "robots[.]txt.ts"
                | "robots[.]txt.tsx"
                | "robots[.]txt.js"
                | "[robots.txt].tsx"
                | "[robots.txt].ts"
                | "robotstxt.js"
                | "robotstxt.ts"
                | "robots.njk"
                | "robots.liquid"
                | "robots.txt.njk"
                | "robots.txt.liquid"
                | "robots.txt.erb"
                | "robots.txt.twig"
                | "robots.txt.hbs"
                | "robots.11ty.js"
        ) || lower.contains("/robots.txt/route.")
            || lower.contains("/robots/route.")
            || lower.contains("/robots.txt/+server.")
            || lower.contains("/robots/+server.")
        {
            return Some(State::Checked);
        }
        if n.starts_with("next-sitemap") {
            sitemap_configs.push(f);
        }
    }
    if any_fact(p, sitemap_configs, 10, |f| f.generates_robots_txt)? {
        return Some(State::Checked);
    }
    is_seo_site(p).then_some(State::Failing)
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
        let n = name(&lower);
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
                    | "app.html"
                    | "baseof.html"
                    | "base.html"
                    | "base.njk"
                    | "base.liquid"
                    | "app.blade.php"
                    | "application.html.erb"
                    | "+layout.svelte"
                    | "_document.tsx"
                    | "_document.jsx"
                    | "_document.js"
                    | "theme.config.tsx"
                    | "theme.config.jsx"
                    | "contentlayer.config.ts"
            ) || n.starts_with("nuxt.config.")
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
    if p.notes_only() || !is_seo_site(p) {
        return None;
    }
    let candidates = seo_candidate_files(p);
    if candidates.is_empty() {
        return None;
    }
    let found = any_fact(p, candidates, CHECK_READ_CAP, |f| f.has_canonical_url)?;
    Some(if found { State::Checked } else { State::Failing })
}

/// Schema.org JSON-LD structured data emitted for public pages.
pub(crate) fn structured_data(p: &Project<'_>) -> Option<State> {
    if p.notes_only() || !is_seo_site(p) {
        return None;
    }
    if p.any_dep("schema-dts") || p.any_dep("@nuxtjs/seo") || p.any_dep("nuxt-schema-org") {
        return Some(State::Checked);
    }
    let candidates = seo_candidate_files(p);
    if candidates.is_empty() {
        return None;
    }
    let found = any_fact(p, candidates, CHECK_READ_CAP, |f| f.has_structured_data)?;
    Some(if found { State::Checked } else { State::Failing })
}

/// Pages configure both document titles and meta descriptions.
pub(crate) fn page_titles_and_descriptions(p: &Project<'_>) -> Option<State> {
    if p.notes_only() || !is_seo_site(p) {
        return None;
    }
    let candidates = seo_candidate_files(p);
    if candidates.is_empty() {
        return None;
    }
    let mut saw_title =
        p.any_dep("nextra") || p.any_dep("nextra-theme-blog") || p.any_dep("nextra-theme-docs");
    let mut saw_desc = false;
    let found = any_fact(p, candidates, CHECK_READ_CAP, |f| {
        saw_title |= f.has_page_title;
        saw_desc |= f.has_meta_description;
        saw_title && saw_desc
    })?;
    Some(if found { State::Checked } else { State::Failing })
}

/// Images use framework image optimisation, responsive srcset, or explicit dimensions.
pub(crate) fn image_optimisation(p: &Project<'_>) -> Option<State> {
    if p.notes_only() || !is_seo_site(p) {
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
        if !(UI_EXTS.contains(&e) || TEMPLATE_EXTS.contains(&e) || matches!(e, "ts" | "js" | "mdx"))
        {
            continue;
        }
        let lower = f.to_ascii_lowercase();
        let n = name(&lower);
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
    if any_fact(p, priority, CHECK_READ_CAP, |f| {
        saw_raw |= f.has_raw_img;
        f.has_image_opt
    })? {
        return Some(State::Checked);
    }
    saw_raw.then_some(State::Failing)
}
