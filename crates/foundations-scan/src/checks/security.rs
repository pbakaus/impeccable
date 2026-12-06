use crate::{name, Project, State};

/// Dependency lockfile committed alongside the repository's package manifest(s).
pub(crate) fn lockfile_committed(p: &Project<'_>) -> Option<State> {
    if !p.has_manifest {
        return None;
    }
    const JS_LOCKS: &[&str] = &[
        "package-lock.json",
        "pnpm-lock.yaml",
        "yarn.lock",
        "bun.lock",
        "bun.lockb",
        "npm-shrinkwrap.json",
    ];
    const ALL_LOCKS: &[&str] = &[
        "package-lock.json",
        "pnpm-lock.yaml",
        "yarn.lock",
        "bun.lock",
        "bun.lockb",
        "npm-shrinkwrap.json",
        "Cargo.lock",
        "Gemfile.lock",
        "poetry.lock",
        "uv.lock",
        "Pipfile.lock",
        "pdm.lock",
        "go.sum",
        "composer.lock",
        "pubspec.lock",
        "mix.lock",
        "Package.resolved",
    ];
    let has_lock = |locks: &[&str]| {
        p.files
            .iter()
            .any(|f| f.matches('/').count() <= 2 && locks.contains(&name(f)))
    };

    // Pure Rust or Python libraries intentionally omit lockfiles by ecosystem convention.
    let only_rust_lib = p.has("Cargo.toml")
        && !p.has("package.json")
        && !p.has("src/main.rs")
        && !p.any(|f| f.ends_with("/src/main.rs"));
    let only_py_lib = (p.has("pyproject.toml") || p.has("setup.py"))
        && !p.has("package.json")
        && !p.has("Dockerfile")
        && !p.has("requirements.txt")
        && !p.is_web();
    let only_zero_dep_go = p.has("go.mod")
        && !p.has("package.json")
        && !p.has("Gemfile")
        && !p.has("Cargo.toml")
        && !p.has("pyproject.toml")
        && p.fact("go.mod").is_some_and(|f| !f.go_mod_has_require);
    if (only_rust_lib || only_py_lib || only_zero_dep_go) && !has_lock(ALL_LOCKS) {
        return None;
    }

    // Check primary root manifest's ecosystem lockfile when present so multi-sample repos
    // committing only one secondary lockfile don't pass falsely.
    if p.has("package.json") && !has_lock(JS_LOCKS) {
        return Some(State::Failing);
    }
    if p.has("Gemfile") && !has_lock(&["Gemfile.lock"]) {
        return Some(State::Failing);
    }
    if p.has("pubspec.yaml") && !has_lock(&["pubspec.lock"]) {
        return Some(State::Failing);
    }

    Some(if has_lock(ALL_LOCKS) {
        State::Checked
    } else {
        State::Failing
    })
}

/// Every external GitHub Action in `.github/workflows/*.yml` is pinned to a 40-char commit SHA.
pub(crate) fn actions_pinned_to_shas(p: &Project<'_>) -> Option<State> {
    let workflows: Vec<&String> = p
        .files
        .iter()
        .filter(|f| f.starts_with(".github/workflows/") && matches!(crate::ext(f), "yml" | "yaml"))
        .collect();
    if workflows.is_empty() {
        return None;
    }
    let mut saw_external = false;
    let mut iter = workflows.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.ci_uses_unpinned {
            return Some(State::Failing);
        }
        saw_external |= facts.ci_uses_external;
    }
    saw_external.then_some(State::Checked)
}

/// Every GitHub Actions workflow declares explicit `permissions:` without `write-all`.
pub(crate) fn workflow_least_privilege(p: &Project<'_>) -> Option<State> {
    let workflows: Vec<&String> = p
        .files
        .iter()
        .filter(|f| f.starts_with(".github/workflows/") && matches!(crate::ext(f), "yml" | "yaml"))
        .collect();
    if workflows.is_empty() {
        return None;
    }
    let mut iter = workflows.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if !facts.ci_least_privilege {
            return Some(State::Failing);
        }
    }
    Some(State::Checked)
}

/// `.env` files are gitignored, no real `.env` is committed, and an example template exists.
pub(crate) fn env_safety(p: &Project<'_>) -> Option<State> {
    let is_template = |f: &str| {
        if f.matches('/').count() > 2 || crate::is_test_path(f) {
            return false;
        }
        let n = name(f).to_ascii_lowercase();
        matches!(
            n.as_str(),
            ".env.example"
                | ".env.sample"
                | ".env.template"
                | ".env.local.example"
                | ".env.example.local"
                | ".env-template"
                | ".env-example"
                | ".example.env"
                | "example.env"
                | ".env.defaults"
                | ".env.dist"
        ) || n.starts_with("env-example")
            || n.starts_with("example.env")
            || (n.starts_with(".env.") && (n.ends_with(".example") || n.ends_with(".sample") || n.ends_with(".template")))
    };
    let is_committed_real_env = |f: &str| {
        if f.matches('/').count() > 2 || crate::is_test_path(f) {
            return false;
        }
        let n = name(f).to_ascii_lowercase();
        matches!(n.as_str(), ".env" | ".env.local" | ".env.production" | ".env.prod")
    };
    let has_template = p.files.iter().any(|f| is_template(f));
    let has_real_env = p.files.iter().any(|f| is_committed_real_env(f));
    let uses_dotenv = ["dotenv", "@t3-oss/env-nextjs", "@t3-oss/env-core", "envalid"]
        .iter()
        .any(|d| p.any_dep(d))
        || p.other_dep("pyproject.toml", "pydantic-settings")
        || p.other_dep("pyproject.toml", "python-dotenv")
        || p.other_dep("requirements.txt", "python-dotenv")
        || p.other_dep("go.mod", "github.com/joho/godotenv")
        || p.other_dep("Gemfile", "dotenv-rails")
        || p.other_dep("Gemfile", "dotenv");

    if !has_template && !has_real_env && !uses_dotenv {
        return None;
    }
    if has_real_env || !has_template {
        return Some(State::Failing);
    }
    let ignores_env = p
        .files
        .iter()
        .filter(|f| name(f) == ".gitignore" && f.matches('/').count() <= 1)
        .any(|f| p.fact(f).is_some_and(|facts| facts.gitignore_ignores_env));
    Some(if ignores_env {
        State::Checked
    } else {
        State::Failing
    })
}

/// No secret/server-only credentials exposed through client-bundled env var prefixes.
pub(crate) fn no_client_exposed_secrets(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let candidates: Vec<&String> = p
        .files
        .iter()
        .filter(|f| {
            if crate::is_test_path(f) || crate::is_minified(f) {
                return false;
            }
            let n = name(f);
            matches!(
                crate::ext(f),
                "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "vue" | "svelte" | "astro"
            ) || ((n.starts_with(".env")
                || n.starts_with("env-example")
                || n.starts_with("example.env"))
                && !crate::is_env_file(n))
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let mut iter = candidates.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.client_exposed_secret {
            return Some(State::Failing);
        }
    }
    Some(State::Checked)
}

/// Content-Security-Policy header configured in framework/server config, middleware, or MV3 manifest.
pub(crate) fn csp_header(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    // Plasmo builds Manifest V3 browser extensions with MV3's strict default CSP.
    if p.any_dep("plasmo") {
        return Some(State::Checked);
    }
    let candidates: Vec<&String> = p
        .files
        .iter()
        .filter(|f| {
            if crate::is_test_path(f) || crate::is_minified(f) {
                return false;
            }
            let n = name(f).to_ascii_lowercase();
            let e = crate::ext(f);
            n == "_headers"
                || n == "vercel.json"
                || n == "netlify.toml"
                || n == "manifest.json"
                || n == "manifest.ts"
                || n == "manifest.js"
                || n.starts_with("next.config.")
                || n.starts_with("nuxt.config.")
                || n.starts_with("svelte.config.")
                || n.starts_with("middleware.")
                || n.starts_with("entry.server.")
                || n.contains("security")
                || n.contains("helmet")
                || n.contains("csp")
                || n.contains("bootstrap")
                || f.to_ascii_lowercase().contains("manifest-parser")
                || n == "main.ts"
                || n == "server.ts"
                || n == "server.js"
                || n == "app.ts"
                || n == "app.js"
                || n == "index.html"
                || f.ends_with("config/initializers/content_security_policy.rb")
                || matches!(e, "html" | "htm")
        })
        .collect();
    if candidates.is_empty() {
        return Some(State::Failing);
    }
    let mut iter = candidates.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.has_csp_header {
            return Some(State::Checked);
        }
    }
    Some(State::Failing)
}

/// Uses a vetted authentication library or managed auth SDK rather than hand-rolled auth.
pub(crate) fn auth_library(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const JS_AUTH: &[&str] = &[
        "next-auth",
        "@auth/core",
        "@auth/prisma-adapter",
        "better-auth",
        "@clerk/nextjs",
        "@clerk/clerk-react",
        "@clerk/express",
        "lucia",
        "passport",
        "@nestjs/passport",
        "express-jwt",
        "@supabase/ssr",
        "@supabase/supabase-js",
        "@supabase/auth-helpers-nextjs",
        "firebase",
        "@auth0/nextjs-auth0",
        "auth0",
        "@kinde-oss/kinde-auth-nextjs",
        "@workos-inc/authkit-nextjs",
        "@shopify/hydrogen",
        "@medusajs/js-sdk",
        "@medusajs/framework",
        "@saleor/auth-sdk",
        "@medplum/react",
        "sharetribe-flex-sdk",
        "supertokens-node",
        "openid-client",
    ];
    let has_vetted = JS_AUTH.iter().any(|d| p.any_dep(d))
        || p.dep_prefix("@auth/")
        || p.dep_prefix("@clerk/")
        || p.dep_prefix("passport-")
        || p.other_dep("pyproject.toml", "authlib")
        || p.other_dep("pyproject.toml", "django-allauth")
        || p.other_dep("pyproject.toml", "fastapi-users")
        || (p.other_dep("pyproject.toml", "fastapi") && p.other_dep("pyproject.toml", "pyjwt"))
        || p.other_dep("requirements.txt", "authlib")
        || p.other_dep("requirements.txt", "django-allauth")
        || p.other_dep("Gemfile", "devise")
        || p.other_dep("Gemfile", "doorkeeper")
        || p.other_dep("Gemfile", "omniauth")
        || p.other_dep("Gemfile", "rodauth")
        || p.other_dep("Gemfile", "spree")
        || p.other_dep("Gemfile", "spree_core")
        || p.other_dep("go.mod", "golang.org/x/oauth2")
        || p.other_dep("go.mod", "github.com/golang-jwt/jwt/v5")
        || p.other_dep("go.mod", "github.com/golang-jwt/jwt/v4")
        || p.other_dep("go.mod", "github.com/markbates/goth")
        || p.other_dep("pubspec.yaml", "firebase_auth")
        || p.other_dep("pubspec.yaml", "firebase_ui_auth")
        || p.other_dep("pubspec.yaml", "supabase_flutter")
        || p.other_dep("composer.json", "laravel/sanctum")
        || p.other_dep("composer.json", "laravel/passport")
        || p.other_dep("composer.json", "laravel/breeze")
        || p.other_dep("composer.json", "laravel/fortify");
    if has_vetted {
        return Some(State::Checked);
    }
    // Fail when the repo itself hand-rolls password/JWT/OAuth/PKCE authentication;
    // client-only frontends that merely store tokens from an external first-party API are n/a.
    let hand_rolled = ["bcryptjs", "bcrypt", "argon2", "jose"]
        .iter()
        .any(|d| p.any_dep(d))
        || p.files.iter().any(|f| {
            if crate::is_test_path(f) {
                return false;
            }
            let l = f.to_ascii_lowercase();
            let n = name(&l);
            matches!(n, "oauth.rs" | "session.ts" | "session.js")
                || l.contains("auth/session")
                || l.contains("auth/oauth")
        });
    hand_rolled.then_some(State::Failing)
}

/// Request rate limiting configured via middleware, library, or dedicated rate-limiter module.
pub(crate) fn rate_limiting(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const JS_RL: &[&str] = &[
        "@upstash/ratelimit",
        "express-rate-limit",
        "@nestjs/throttler",
        "rate-limiter-flexible",
        "@fastify/rate-limit",
        "hono-rate-limiter",
        "@arcjet/next",
        "@arcjet/node",
        "koa-ratelimit",
    ];
    let has_dep = JS_RL.iter().any(|d| p.any_dep(d))
        || p.other_dep("Gemfile", "rack-attack")
        || p.other_dep("pyproject.toml", "slowapi")
        || p.other_dep("pyproject.toml", "django-ratelimit")
        || p.other_dep("pyproject.toml", "flask-limiter")
        || p.other_dep("requirements.txt", "slowapi")
        || p.other_dep("requirements.txt", "django-ratelimit")
        || p.other_dep("requirements.txt", "flask-limiter")
        || p.other_dep("Cargo.toml", "tower_governor")
        || p.other_dep("Cargo.toml", "governor");
    if has_dep {
        return Some(State::Checked);
    }
    // Client-only mobile apps and static Vite/CRA SPAs without a server/functions/Next/Remix
    // directory have no HTTP endpoints to rate-limit.
    let is_client_only_shell = p.any_dep("react-native")
        || p.any_dep("expo")
        || p.files.iter().any(|f| name(f) == "pubspec.yaml")
        || (p.any_dep("vite") && !p.any_dep("next") && !p.any_dep("@shopify/hydrogen"));
    let has_backend = crate::checks::ops::has_backend_server(p)
        || p.files.iter().any(|f| {
            let l = f.to_ascii_lowercase();
            l.starts_with("server/")
                || l.starts_with("backend/")
                || l.starts_with("api/")
                || l.starts_with("functions/")
                || l.starts_with("supabase/functions/")
                || l.contains("/server/")
                || l.contains("/backend/")
        });
    if is_client_only_shell && !has_backend {
        return None;
    }
    let has_module = p.files.iter().any(|f| {
        if crate::is_test_path(f) {
            return false;
        }
        let e = crate::ext(f);
        if !matches!(
            e,
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "go" | "py" | "rb" | "rs" | "php"
        ) {
            return false;
        }
        let lower = f.to_ascii_lowercase();
        if lower.contains("/messaging/") && lower.contains("/steps/") {
            return false;
        }
        lower.contains("rate-limit")
            || lower.contains("rate_limit")
            || lower.contains("ratelimit")
            || lower.contains("rack_attack")
            || lower.contains("throttler")
            || lower.contains("login-throttle")
            || lower.contains("login_throttle")
    });
    Some(if has_module {
        State::Checked
    } else {
        State::Failing
    })
}
