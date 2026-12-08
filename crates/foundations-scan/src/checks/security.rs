use crate::checks::{
    any_fact, github_workflows, has_accounts, has_http_surface, has_web_app, is_browser_extension,
    CHECK_READ_CAP,
};
use crate::{ext, is_env_file, is_minified, is_test_path, name, Project, State};

/// Dependency lockfile committed alongside the repository's package manifest(s).
pub(crate) fn lockfile_committed(p: &Project<'_>, top: Option<&Project<'_>>) -> Option<State> {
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
        "gradle.lockfile",
        "deno.lock",
    ];
    let has_lock = |locks: &[&str]| {
        let in_proj = |proj: &Project<'_>| {
            proj.files
                .iter()
                .any(|f| f.matches('/').count() <= 2 && locks.contains(&name(f)))
        };
        in_proj(p) || top.is_some_and(in_proj)
    };

    // Pure Rust, Python, Swift, PHP, or Ruby libraries intentionally omit lockfiles by ecosystem convention,
    // and Maven/Gradle builds do not require lockfiles by default.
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
    let only_jvm_or_swift_lib = (p.has("pom.xml")
        || p.has("build.gradle")
        || p.has("build.gradle.kts")
        || (p.has("Package.swift") && !p.any(|f| name(f) == "main.swift")))
        && !p.has("package.json")
        && !p.has("Gemfile")
        && !p.has("Cargo.toml")
        && !p.has("go.mod")
        && !p.has("composer.json")
        && !p.has("pubspec.yaml");
    let only_ruby_gem = p.any(|f| ext(f) == "gemspec")
        && !p.has("config/routes.rb")
        && !p.has("package.json");
    if (only_rust_lib
        || only_py_lib
        || only_zero_dep_go
        || only_jvm_or_swift_lib
        || only_ruby_gem)
        && !has_lock(ALL_LOCKS)
    {
        return None;
    }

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
pub(crate) fn actions_pinned_to_shas(p: &Project<'_>, top: Option<&Project<'_>>) -> Option<State> {
    let target = if github_workflows(p).is_empty() {
        top.unwrap_or(p)
    } else {
        p
    };
    let workflows = github_workflows(target);
    if workflows.is_empty() {
        return None;
    }
    let mut saw_external = false;
    let found_unpinned = any_fact(target, workflows, CHECK_READ_CAP, |f| {
        saw_external |= f.ci_uses_external;
        f.ci_uses_unpinned
    })?;
    if found_unpinned {
        return Some(State::Failing);
    }
    saw_external.then_some(State::Checked)
}

/// Every GitHub Actions workflow declares explicit `permissions:` without `write-all`.
pub(crate) fn workflow_least_privilege(p: &Project<'_>, top: Option<&Project<'_>>) -> Option<State> {
    let target = if github_workflows(p).is_empty() {
        top.unwrap_or(p)
    } else {
        p
    };
    let workflows = github_workflows(target);
    if workflows.is_empty() {
        return None;
    }
    let found_bad = any_fact(target, workflows, CHECK_READ_CAP, |f| !f.ci_least_privilege)?;
    Some(if found_bad {
        State::Failing
    } else {
        State::Checked
    })
}

/// `.env` files are gitignored, no real `.env` is committed, and an example template exists.
pub(crate) fn env_safety(p: &Project<'_>) -> Option<State> {
    let is_template = |f: &str| {
        if f.matches('/').count() > 2 || is_test_path(f) {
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
            || (n.starts_with(".env.")
                && (n.ends_with(".example")
                    || n.ends_with(".sample")
                    || n.ends_with(".template")))
    };
    let is_committed_bare_env = |f: &str| {
        f.matches('/').count() <= 2 && !is_test_path(f) && name(f).eq_ignore_ascii_case(".env")
    };
    let is_committed_secret_env = |f: &str| {
        if f.matches('/').count() > 2 || is_test_path(f) {
            return false;
        }
        let n = name(f).to_ascii_lowercase();
        matches!(n.as_str(), ".env.local" | ".env.production" | ".env.prod")
    };
    let has_template = p.files.iter().any(|f| is_template(f));
    let has_bare_env = p.files.iter().any(|f| is_committed_bare_env(f));
    let has_secret_env = p.files.iter().any(|f| is_committed_secret_env(f));
    let uses_dotenv = ["dotenv", "@t3-oss/env-nextjs", "@t3-oss/env-core", "envalid"]
        .iter()
        .any(|d| p.any_dep(d))
        || p.other_dep("pyproject.toml", "pydantic-settings")
        || p.other_dep("pyproject.toml", "python-dotenv")
        || p.other_dep("requirements.txt", "python-dotenv")
        || p.other_dep("go.mod", "github.com/joho/godotenv")
        || p.other_dep("Gemfile", "dotenv-rails")
        || p.other_dep("Gemfile", "dotenv");

    if !has_template && !has_bare_env && !has_secret_env && !uses_dotenv {
        return None;
    }
    if has_secret_env {
        return Some(State::Failing);
    }
    let gitignores: Vec<&String> = p
        .files
        .iter()
        .filter(|f| name(f) == ".gitignore" && f.matches('/').count() <= 1)
        .collect();
    // Vite explicitly documents committing `.env` for non-secret defaults while gitignoring `.env.local` / `*.local`.
    if has_bare_env {
        let is_vite = p.any_dep("vite")
            || p.files.iter().any(|f| name(f).starts_with("vite.config."));
        let ignores_local = gitignores
            .iter()
            .any(|f| p.fact(f).is_some_and(|ft| ft.gitignore_ignores_env_local));
        if is_vite && ignores_local {
            return None;
        }
        return Some(State::Failing);
    }
    if !has_template {
        return Some(State::Failing);
    }
    let ignores_env = gitignores
        .iter()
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
            if is_test_path(f) || is_minified(f) {
                return false;
            }
            let n = name(f);
            matches!(
                ext(f),
                "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "vue" | "svelte" | "astro"
            ) || ((n.starts_with(".env")
                || n.starts_with("env-example")
                || n.starts_with("example.env"))
                && !is_env_file(n))
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let limit = CHECK_READ_CAP * 2;
    let capped = candidates.len() > limit;
    let exposed = any_fact(p, candidates, limit, |f| f.client_exposed_secret)?;
    if exposed {
        Some(State::Failing)
    } else if !capped {
        Some(State::Checked)
    } else {
        None
    }
}

/// Content-Security-Policy header configured in framework/server config, middleware, or MV3 manifest.
pub(crate) fn csp_header(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let csp_dep = p.any_dep("nuxt-security")
        || p.other_dep("pyproject.toml", "django-csp")
        || p.other_dep("requirements.txt", "django-csp")
        || p.other_dep("pyproject.toml", "flask-talisman")
        || p.other_dep("requirements.txt", "flask-talisman")
        || p.other_dep("Gemfile", "secure_headers")
        || p.other_dep("composer.json", "spatie/laravel-csp");
    if csp_dep {
        return Some(State::Checked);
    }
    let applicable = has_web_app(p) || is_browser_extension(p);
    let mut priority: Vec<&String> = Vec::new();
    let mut rest: Vec<&String> = Vec::new();
    for f in &p.files {
        if is_test_path(f) || is_minified(f) {
            continue;
        }
        let l = f.to_ascii_lowercase();
        let n = name(&l);
        let e = ext(&l);
        let is_priority = matches!(
            n,
            "_headers"
                | "vercel.json"
                | "netlify.toml"
                | "firebase.json"
                | "amplify.yml"
                | "render.yaml"
                | "staticwebapp.config.json"
                | "serve.json"
                | "nginx.conf"
                | "caddyfile"
                | "manifest.json"
                | "manifest.ts"
                | "manifest.js"
                | "main.ts"
                | "main.js"
                | "main.py"
                | "main.go"
                | "server.ts"
                | "server.js"
                | "server.go"
                | "router.go"
                | "middleware.go"
                | "middleware.py"
                | "settings.py"
                | "app.ts"
                | "app.js"
                | "app.py"
                | "application.rb"
                | "production.rb"
                | "csp.php"
                | "index.html"
                | "app.html"
                | "baseof.html"
                | "application.html.erb"
                | "app.blade.php"
        ) || n.starts_with("next.config.")
            || n.starts_with("nuxt.config.")
            || n.starts_with("svelte.config.")
            || n.starts_with("astro.config.")
            || n.starts_with("remix.config.")
            || n.starts_with("vite.config.")
            || n.starts_with("wxt.config.")
            || n.starts_with("middleware.")
            || n.starts_with("proxy.")
            || n.starts_with("headers.")
            || n.starts_with("hooks.server.")
            || n.starts_with("entry.server.")
            || n.starts_with("manifest.")
            || n.starts_with("layout.")
            || n.starts_with("root.")
            || n.starts_with("_document.")
            || n.contains("security")
            || n.contains("helmet")
            || n.contains("csp")
            || n.contains("content-security-policy")
            || n.contains("content_security_policy")
            || n.contains("bootstrap")
            || (matches!(e, "java" | "kt")
                && (n.contains("config") || n.contains("filter") || n.contains("header") || n.contains("application")))
            || (n == "package.json" && is_browser_extension(p));
        if is_priority {
            priority.push(f);
        } else if matches!(e, "html" | "htm" | "njk" | "liquid" | "hbs" | "erb") {
            rest.push(f);
        }
    }
    priority.extend(rest);
    if !priority.is_empty() && any_fact(p, priority, CHECK_READ_CAP, |f| f.has_csp_header)? {
        return Some(State::Checked);
    }
    applicable.then_some(State::Failing)
}

/// True when the repository depends on a vetted authentication or session library.
pub(crate) fn has_vetted_auth_dep(p: &Project<'_>) -> bool {
    const JS_AUTH: &[&str] = &[
        "next-auth",
        "@auth/core",
        "@auth/prisma-adapter",
        "better-auth",
        "@clerk/nextjs",
        "@clerk/clerk-react",
        "@clerk/express",
        "lucia",
        "oslo",
        "arctic",
        "iron-session",
        "express-session",
        "cookie-session",
        "@fastify/session",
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
        "supertokens-node",
        "openid-client",
        "keycloak-js",
        "@ory/client",
        "aws-amplify",
        "@aws-amplify/auth",
        "@stytch/nextjs",
        "@stytch/vanilla-js",
        "nuxt-auth-utils",
        "@sidebase/nuxt-auth",
        "@nuxtjs/supabase",
    ];
    JS_AUTH.iter().any(|d| p.any_dep(d))
        || p.dep_prefix("@auth/")
        || p.dep_prefix("@clerk/")
        || p.dep_prefix("passport-")
        || p.other_dep("pyproject.toml", "authlib")
        || p.other_dep("pyproject.toml", "django-allauth")
        || p.other_dep("pyproject.toml", "django")
        || p.other_dep("pyproject.toml", "fastapi-users")
        || p.other_dep("pyproject.toml", "flask-login")
        || p.other_dep("pyproject.toml", "flask-security")
        || (p.other_dep("pyproject.toml", "fastapi") && p.other_dep("pyproject.toml", "pyjwt"))
        || p.other_dep("requirements.txt", "authlib")
        || p.other_dep("requirements.txt", "django-allauth")
        || p.other_dep("requirements.txt", "django")
        || p.other_dep("requirements.txt", "flask-login")
        || p.other_dep("Gemfile", "devise")
        || p.other_dep("Gemfile", "doorkeeper")
        || p.other_dep("Gemfile", "omniauth")
        || p.other_dep("Gemfile", "rodauth")
        || p.other_dep("Gemfile", "sorcery")
        || p.other_dep("Gemfile", "clearance")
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
        || p.other_dep("composer.json", "laravel/fortify")
        || p.other_dep("composer.json", "laravel/jetstream")
        || p.other_dep("composer.json", "laravel/socialite")
        || p.other_dep("composer.json", "laravel/ui")
        || p.other_dep("composer.json", "tymon/jwt-auth")
        || p.other_dep("mix.exs", "pow")
        || p.other_dep("mix.exs", "guardian")
        || p.other_dep("mix.exs", "ueberauth")
        || ["pom.xml", "build.gradle", "build.gradle.kts"]
            .iter()
            .any(|m| {
                [
                    "spring-boot-starter-security",
                    "spring-security-oauth2",
                    "ktor-server-auth",
                ]
                .iter()
                .any(|d| p.other_dep(m, d))
            })
}

/// Uses a vetted authentication library or managed auth SDK rather than hand-rolled auth.
pub(crate) fn auth_library(p: &Project<'_>) -> Option<State> {
    if p.notes_only() || !has_accounts(p) {
        return None;
    }
    if has_vetted_auth_dep(p) {
        return Some(State::Checked);
    }
    // Only fail when there is clear hand-rolled password auth (password hashing combined with
    // custom token/login routes) and no vetted auth/session library. Do not fail merely because
    // `jose`, `bcrypt`, `argon2`, or a `session.ts` helper appears on its own.
    let has_pw_hash = ["bcryptjs", "bcrypt", "argon2"]
        .iter()
        .any(|d| p.any_dep(d));
    let has_custom_token_or_login = ["jose", "jsonwebtoken"]
        .iter()
        .any(|d| p.any_dep(d))
        && p.files.iter().any(|f| {
            if is_test_path(f) {
                return false;
            }
            let l = f.to_ascii_lowercase();
            l.contains("/login") || l.contains("/signin") || l.contains("/sign-in") || l.contains("/register") || l.contains("/auth/")
        });
    (has_pw_hash && has_custom_token_or_login).then_some(State::Failing)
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
        || p.other_dep("Gemfile", "rack-throttle")
        || p.other_dep("pyproject.toml", "slowapi")
        || p.other_dep("pyproject.toml", "django-ratelimit")
        || p.other_dep("pyproject.toml", "flask-limiter")
        || p.other_dep("requirements.txt", "slowapi")
        || p.other_dep("requirements.txt", "django-ratelimit")
        || p.other_dep("requirements.txt", "flask-limiter")
        || p.other_dep("Cargo.toml", "tower_governor")
        || p.other_dep("Cargo.toml", "governor")
        || p.other_dep("Cargo.toml", "actix-governor")
        || p.other_dep("go.mod", "golang.org/x/time/rate")
        || p.other_dep("go.mod", "github.com/didip/tollbooth")
        || p.other_dep("go.mod", "github.com/go-chi/httprate")
        || p.other_dep("go.mod", "github.com/ulule/limiter")
        || ["pom.xml", "build.gradle", "build.gradle.kts"]
            .iter()
            .any(|m| {
                ["bucket4j", "resilience4j-ratelimiter"]
                    .iter()
                    .any(|d| p.other_dep(m, d))
            });
    if has_dep {
        return Some(State::Checked);
    }
    let has_module = p.files.iter().any(|f| {
        if is_test_path(f) {
            return false;
        }
        let e = ext(f);
        if !matches!(
            e,
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "go" | "py" | "rb" | "rs" | "php" | "java" | "kt"
        ) {
            return false;
        }
        let lower = f.to_ascii_lowercase();
        lower.contains("rate-limit")
            || lower.contains("rate_limit")
            || lower.contains("ratelimit")
            || lower.contains("rack_attack")
            || lower.contains("throttler")
            || lower.contains("login-throttle")
            || lower.contains("login_throttle")
    });
    if has_module {
        return Some(State::Checked);
    }
    // Check built-in framework rate limiting (Laravel RateLimiter/throttle, Django DRF throttle, Rails 8 rate_limit).
    let fw_candidates: Vec<&String> = p
        .files
        .iter()
        .filter(|f| {
            if is_test_path(f) || is_minified(f) {
                return false;
            }
            let l = f.to_ascii_lowercase();
            let n = name(&l);
            matches!(
                n,
                "settings.py"
                    | "application_controller.rb"
                    | "routeserviceprovider.php"
                    | "appserviceprovider.php"
                    | "kernel.php"
                    | "api.php"
                    | "web.php"
            ) || l == "bootstrap/app.php"
        })
        .collect();
    if any_fact(p, fw_candidates, 20, |f| f.has_rate_limit_config)? {
        return Some(State::Checked);
    }
    if has_http_surface(p) {
        Some(State::Failing)
    } else {
        None
    }
}
