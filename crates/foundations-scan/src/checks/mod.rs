pub(crate) mod code;
pub(crate) mod commerce;
pub(crate) mod ops;
pub(crate) mod security;
pub(crate) mod seo;
pub(crate) mod web;

use crate::{ext, is_minified, is_test_path, name, FileFacts, Project};

/// Bounded per-check scan ceiling so new file checks never starve earlier signals of reads.
pub(crate) const CHECK_READ_CAP: usize = 80;

/// Scans up to `limit` candidate files, prefetching remaining candidates on the first uncached read.
/// Returns `Some(true)` on the first match, `Some(false)` if all checked files were present without
/// matching, or `None` when waiting on a host fetch.
pub(crate) fn any_fact<'p>(
    p: &Project<'_>,
    candidates: Vec<&'p String>,
    limit: usize,
    mut pred: impl FnMut(&FileFacts) -> bool,
) -> Option<bool> {
    let mut iter = candidates.into_iter().take(limit);
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if pred(&facts) {
            return Some(true);
        }
    }
    Some(false)
}

/// GitHub Actions workflow files under `.github/workflows/`.
pub(crate) fn github_workflows<'p>(p: &'p Project<'_>) -> Vec<&'p String> {
    p.files
        .iter()
        .filter(|f| f.starts_with(".github/workflows/") && matches!(ext(f), "yml" | "yaml"))
        .collect()
}

/// All CI pipeline configuration files across GitHub, GitLab, CircleCI, and Bitbucket.
pub(crate) fn ci_config_files<'p>(p: &'p Project<'_>) -> Vec<&'p String> {
    p.files
        .iter()
        .filter(|f| {
            (f.starts_with(".github/workflows/") && matches!(ext(f), "yml" | "yaml"))
                || matches!(
                    f.as_str(),
                    ".gitlab-ci.yml" | ".circleci/config.yml" | "bitbucket-pipelines.yml"
                )
        })
        .collect()
}

/// Shared predicate for paths related to user accounts, profiles, or auth settings.
pub(crate) fn is_account_area_path(lower: &str) -> bool {
    lower.contains("account")
        || lower.contains("user")
        || lower.contains("profile")
        || lower.contains("auth")
        || lower.contains("setting")
        || lower.contains("login")
        || lower.contains("security")
}

/// True when the repository targets iOS/Android mobile platforms (Expo, React Native, Flutter).
pub(crate) fn is_mobile_app(p: &Project<'_>) -> bool {
    p.any_dep("react-native")
        || p.any_dep("expo")
        || p.files.iter().any(|f| name(f) == "pubspec.yaml")
}

/// True when the repository appears to be a browser extension (WebExtension manifest or framework).
pub(crate) fn is_browser_extension(p: &Project<'_>) -> bool {
    if p.any_dep("plasmo")
        || p.any_dep("wxt")
        || p.any_dep("webextension-polyfill")
        || p.any_dep("@types/chrome")
    {
        return true;
    }
    p.files.iter().any(|f| {
        if is_test_path(f) {
            return false;
        }
        let n = name(f).to_ascii_lowercase();
        matches!(n.as_str(), "manifest.json" | "manifest.ts" | "manifest.js")
            && p.fact(f).is_some_and(|ft| ft.is_webext_manifest)
    })
}

/// True when the repository contains a web framework or non-test UI/template pages.
pub(crate) fn has_web_app(p: &Project<'_>) -> bool {
    if is_library_only(p) || is_cli_only(p) {
        return false;
    }
    let has_web_framework = [
        "next",
        "nuxt",
        "astro",
        "@sveltejs/kit",
        "@remix-run/react",
        "@react-router/dev",
        "gatsby",
        "@shopify/hydrogen",
        "@angular/core",
        "react-dom",
        "vue",
        "svelte",
        "solid-js",
    ]
    .iter()
    .any(|d| p.any_dep(d));
    has_web_framework || p.is_web() || web::has_web_ui(p)
}

/// True when the repository is a reusable code library/package rather than a deployed app, site, or CLI.
pub(crate) fn is_library_only(p: &Project<'_>) -> bool {
    if p.is_web() || ops::has_backend_server(p) || is_mobile_app(p) || is_browser_extension(p) {
        return false;
    }
    let has_app_framework = [
        "next",
        "nuxt",
        "astro",
        "@sveltejs/kit",
        "@remix-run/react",
        "@react-router/dev",
        "gatsby",
        "@shopify/hydrogen",
        "@angular/core",
        "electron",
    ]
    .iter()
    .any(|d| p.any_dep(d));
    if has_app_framework {
        return false;
    }
    // Rust crate with no binary entrypoint
    if p.has("Cargo.toml")
        && !p.has("package.json")
        && !p.has("src/main.rs")
        && !p.any(|f| f.ends_with("/src/main.rs") || f.starts_with("src/bin/"))
    {
        return true;
    }
    // Python package with no web/API server
    if (p.has("pyproject.toml") || p.has("setup.py") || p.has("setup.cfg"))
        && !p.has("package.json")
        && !p.has("Dockerfile")
        && !web::has_web_ui(p)
    {
        return true;
    }
    // Go module with no main entrypoint
    if p.has("go.mod")
        && !p.has("package.json")
        && !p.any(|f| name(f) == "main.go" || f.starts_with("cmd/"))
    {
        return true;
    }
    // JS/TS package exposing main/exports without a CLI bin or app pages
    if p.has("package.json") {
        let root_pkg = p.fact("package.json");
        if root_pkg
            .as_ref()
            .is_some_and(|ft| ft.package_library && !ft.package_has_bin)
            && !p.any(|f| {
                let l = f.to_ascii_lowercase();
                l == "index.html"
                    || l == "public/index.html"
                    || l.starts_with("app/")
                    || l.starts_with("src/app/")
                    || l.starts_with("pages/")
                    || l.starts_with("src/pages/")
            })
        {
            return true;
        }
    }
    false
}

/// True when the repository is a CLI or terminal tool without a web app or HTTP server.
pub(crate) fn is_cli_only(p: &Project<'_>) -> bool {
    if p.is_web() || ops::has_backend_server(p) || is_mobile_app(p) || is_browser_extension(p) {
        return false;
    }
    if p.has("Cargo.toml")
        && !p.has("package.json")
        && (p.has("src/main.rs") || p.any(|f| f.ends_with("/src/main.rs") || f.starts_with("src/bin/")))
        && !web::has_web_ui(p)
    {
        return true;
    }
    if p.has("go.mod")
        && !p.has("package.json")
        && p.any(|f| name(f) == "main.go" || f.starts_with("cmd/"))
        && !web::has_web_ui(p)
    {
        return true;
    }
    if p.has("package.json")
        && p.fact("package.json")
            .is_some_and(|ft| ft.package_has_bin)
        && !web::has_web_ui(p)
    {
        return true;
    }
    false
}

/// Public-facing web site or web application (excludes libraries, CLIs, mobile-only shells, and browser extensions).
pub(crate) fn is_public_web_site(p: &Project<'_>) -> bool {
    has_web_app(p) && !is_browser_extension(p) && !is_mobile_app(p)
}

/// True when the repository uses a static-site, documentation, or content publishing framework.
pub(crate) fn is_static_or_content_site(p: &Project<'_>) -> bool {
    if p.hugo() || p.jekyll() || p.has("mkdocs.yml") || p.has("mkdocs.yaml") {
        return true;
    }
    [
        "astro",
        "gatsby",
        "nextra",
        "nextra-theme-docs",
        "nextra-theme-blog",
        "@docusaurus/core",
        "vitepress",
        "vuepress",
        "@11ty/eleventy",
        "contentlayer",
        "contentlayer2",
    ]
    .iter()
    .any(|d| p.any_dep(d))
}

/// Deployable web, server, or mobile application (excludes libraries, CLIs, and browser extensions).
pub(crate) fn is_deployable_app(p: &Project<'_>) -> bool {
    !is_library_only(p)
        && !is_cli_only(p)
        && !is_browser_extension(p)
        && (has_web_app(p) || ops::has_backend_server(p) || is_mobile_app(p))
}

/// True when the repository exposes an HTTP server or server-side API route surface.
pub(crate) fn has_http_surface(p: &Project<'_>) -> bool {
    if is_library_only(p) || is_cli_only(p) || is_browser_extension(p) {
        return false;
    }
    if ops::has_backend_server(p) {
        return true;
    }
    p.files.iter().any(|f| {
        if is_test_path(f) {
            return false;
        }
        let l = f.to_ascii_lowercase();
        l.starts_with("app/api/")
            || l.starts_with("src/app/api/")
            || l.starts_with("pages/api/")
            || l.starts_with("src/pages/api/")
            || l.starts_with("api/")
            || l.starts_with("functions/")
            || l.starts_with("supabase/functions/")
            || l.contains("/app/api/")
            || l.contains("/pages/api/")
            || l.starts_with("server/")
            || l.starts_with("backend/")
            || l.contains("/server/")
            || l.contains("/backend/")
    })
}

/// True when the repository has user authentication or account management code.
pub(crate) fn has_accounts(p: &Project<'_>) -> bool {
    if is_library_only(p) || is_cli_only(p) {
        return false;
    }
    if security::has_vetted_auth_dep(p) {
        return true;
    }
    p.files.iter().any(|f| {
        if is_test_path(f) || is_minified(f) {
            return false;
        }
        let e = ext(f);
        if !matches!(
            e,
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "go" | "py" | "rb" | "php" | "rs" | "dart" | "vue" | "svelte"
        ) {
            return false;
        }
        let l = f.to_ascii_lowercase();
        l.contains("/auth/")
            || l.contains("/login")
            || l.contains("/signin")
            || l.contains("/sign-in")
            || l.contains("/signup")
            || l.contains("/sign-up")
            || l.contains("/register")
            || l.contains("/account")
            || l.contains("auth.ts")
            || l.contains("auth.js")
            || l.contains("auth.py")
            || l.contains("auth.go")
            || l.contains("session.ts")
            || l.contains("session.js")
            || l.contains("oauth")
    })
}

/// True when the repository includes payment, billing, subscription, or storefront checkout code.
pub(crate) fn has_payments_or_commerce(p: &Project<'_>) -> bool {
    if is_library_only(p) || is_cli_only(p) || is_browser_extension(p) {
        return false;
    }
    if commerce::has_billing_dep(p) {
        return true;
    }
    p.files.iter().any(|f| {
        if is_test_path(f) || is_minified(f) {
            return false;
        }
        let e = ext(f);
        if !matches!(
            e,
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "go" | "py" | "rb" | "php" | "rs" | "dart" | "vue" | "svelte" | "erb"
        ) {
            return false;
        }
        let l = f.to_ascii_lowercase();
        l.contains("checkout")
            || l.contains("billing")
            || l.contains("stripe")
            || l.contains("paddle")
            || l.contains("subscription")
            || l.contains("/cart")
            || l.contains("payment")
            || l.contains("invoice")
            || l.contains("storefront")
    })
}

/// True when the repository appears to be an online store / commerce app (orders, cart, checkout, products).
pub(crate) fn has_order_commerce(p: &Project<'_>) -> bool {
    if is_library_only(p) || is_cli_only(p) || is_browser_extension(p) {
        return false;
    }
    if [
        "@shopify/hydrogen",
        "@medusajs/js-sdk",
        "@medusajs/framework",
        "@saleor/auth-sdk",
    ]
    .iter()
    .any(|d| p.any_dep(d))
        || p.other_dep("Gemfile", "spree")
        || p.other_dep("Gemfile", "spree_core")
        || p.other_dep("Gemfile", "spree_emails")
    {
        return true;
    }
    let has_store_files = p.files.iter().any(|f| {
        if is_test_path(f) || is_minified(f) {
            return false;
        }
        let l = f.to_ascii_lowercase();
        l.contains("checkout") || l.contains("/cart") || l.contains("order_mailer") || l.contains("order-mailer")
    });
    has_store_files && has_payments_or_commerce(p)
}
