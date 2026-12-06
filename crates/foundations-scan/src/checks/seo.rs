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
