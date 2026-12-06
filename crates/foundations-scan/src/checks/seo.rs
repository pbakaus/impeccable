use crate::{is_test_path, Project, State};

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
    Some(if found { State::Checked } else { State::Failing })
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
    Some(State::Failing)
}
