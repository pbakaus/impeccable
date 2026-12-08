use crate::checks::{
    any_fact, github_workflows, has_accounts, is_account_area_path, is_deployable_app,
    is_mobile_app, CHECK_READ_CAP,
};
use crate::{ext, is_minified, is_test_path, name, Project, State};

/// Preview deployments configured via platform config or a PR deploy workflow.
pub(crate) fn preview_deployments(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const CONFIGS: &[&str] = &[
        "vercel.json",
        "netlify.toml",
        "wrangler.toml",
        "wrangler.jsonc",
        "wrangler.json",
        "render.yaml",
        "amplify.yml",
    ];
    let config_found = p
        .files
        .iter()
        .any(|f| f.matches('/').count() <= 1 && CONFIGS.contains(&name(f)));
    if config_found {
        return Some(State::Checked);
    }
    if any_fact(p, github_workflows(p), CHECK_READ_CAP, |f| f.ci_preview_deploy)? {
        return Some(State::Checked);
    }
    (is_deployable_app(p) && !is_mobile_app(p)).then_some(State::Failing)
}

/// Self-serve account deletion route, action, or settings UI present.
pub(crate) fn account_deletion(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let mut priority: Vec<&String> = Vec::new();
    let mut rest: Vec<&String> = Vec::new();
    for f in &p.files {
        if is_test_path(f) || is_minified(f) {
            continue;
        }
        let lower = f.to_ascii_lowercase();
        let n = name(&lower);
        if n.contains("delete-account")
            || n.contains("delete_account")
            || n.contains("deleteaccount")
            || n.contains("close-account")
            || n.contains("remove-account")
        {
            return Some(State::Checked);
        }
        if matches!(
            ext(&lower),
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "go" | "py" | "rb" | "php" | "erb" | "html" | "vue" | "svelte" | "dart" | "java" | "kt"
        ) && is_account_area_path(&lower)
        {
            if lower.contains("setting") || lower.contains("profile") || lower.contains("account") {
                priority.push(f);
            } else {
                rest.push(f);
            }
        }
    }
    priority.extend(rest);
    if !priority.is_empty() && any_fact(p, priority, CHECK_READ_CAP, |f| f.has_account_deletion)? {
        return Some(State::Checked);
    }
    has_accounts(p).then_some(State::Failing)
}

/// Automated database backup configuration present for database-backed apps.
pub(crate) fn database_backups(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let has_direct_db = p.files.iter().any(|f| {
        if is_test_path(f) {
            return false;
        }
        let l = f.to_ascii_lowercase();
        let n = name(&l);
        matches!(
            n,
            "schema.prisma"
                | "drizzle.config.ts"
                | "drizzle.config.js"
                | "drizzle.config.mjs"
                | "database.yml"
                | "schema.sql"
                | "medusa-config.ts"
                | "medusa-config.js"
                | "alembic.ini"
        ) || l == "supabase/config.toml"
            || l.contains("db/migrate/")
            || l.contains("src/migrations/")
            || l.contains("prisma/migrations/")
    }) || p.any_dep("drizzle-orm")
        || p.any_dep("@prisma/client")
        || p.any_dep("typeorm")
        || p.any_dep("mongoose")
        || p.other_dep("Gemfile", "pg")
        || p.other_dep("pyproject.toml", "sqlmodel")
        || p.other_dep("pyproject.toml", "sqlalchemy");

    let has_db = if has_direct_db {
        true
    } else {
        // Inspect compose files so Redis-only or cache-only stacks are not treated as persistent DBs.
        let compose_files: Vec<&String> = p
            .files
            .iter()
            .filter(|f| {
                if is_test_path(f) {
                    return false;
                }
                let l = f.to_ascii_lowercase();
                let n = name(&l);
                matches!(
                    n,
                    "compose.yml"
                        | "compose.yaml"
                        | "compose.example.yml"
                        | "docker-compose.yml"
                        | "docker-compose.yaml"
                )
            })
            .collect();
        if compose_files.is_empty() {
            false
        } else {
            any_fact(p, compose_files, 10, |f| f.compose_has_persistent_db)?
        }
    };
    if !has_db {
        return None;
    }
    let has_backup_file = p.files.iter().any(|f| {
        if is_test_path(f) {
            return false;
        }
        let n = name(f).to_ascii_lowercase();
        matches!(n.as_str(), "litestream.yml" | "litestream.yaml" | "pgbackrest.conf")
    });
    if has_backup_file {
        return Some(State::Checked);
    }
    let candidates: Vec<&String> = p
        .files
        .iter()
        .filter(|f| {
            !is_test_path(f)
                && ((f.starts_with(".github/workflows/") && matches!(ext(f), "yml" | "yaml"))
                    || matches!(ext(f), "tf" | "hcl"))
        })
        .collect();
    let found = any_fact(p, candidates, CHECK_READ_CAP, |f| f.has_db_backup_config)?;
    Some(if found { State::Checked } else { State::Failing })
}

/// True when the repository appears to contain a backend HTTP/API server rather than
/// a pure library or frontend-only client/storefront.
pub(crate) fn has_backend_server(p: &Project<'_>) -> bool {
    const SERVER_DEPS: &[&str] = &[
        "express",
        "fastify",
        "koa",
        "hono",
        "@nestjs/core",
        "@nestjs/common",
        "@medusajs/framework",
        "@apollo/server",
    ];
    if SERVER_DEPS.iter().any(|d| p.any_dep(d))
        || p.other_dep("pyproject.toml", "fastapi")
        || p.other_dep("pyproject.toml", "django")
        || p.other_dep("pyproject.toml", "flask")
        || p.other_dep("requirements.txt", "fastapi")
        || p.other_dep("requirements.txt", "django")
        || p.other_dep("requirements.txt", "flask")
        || p.other_dep("Gemfile", "rails")
        || p.other_dep("Cargo.toml", "axum")
        || p.other_dep("Cargo.toml", "actix-web")
        || p.other_dep("Cargo.toml", "rocket")
        || p.other_dep("composer.json", "laravel/framework")
    {
        return true;
    }
    p.files.iter().any(|f| {
        if is_test_path(f) {
            return false;
        }
        let l = f.to_ascii_lowercase();
        let n = name(&l);
        l == "config/routes.rb"
            || (l.starts_with("server/")
                && matches!(n, "server.go" | "server.py" | "server.js" | "server.ts"))
            || (l.starts_with("backend/")
                && matches!(n, "main.py" | "app.py" | "server.ts" | "server.js"))
    })
}

/// True when the backend looks like an API service rather than a server-rendered HTML monolith.
fn is_api_service(p: &Project<'_>) -> bool {
    if !has_backend_server(p) {
        return false;
    }
    // Server-rendered Rails/Laravel/Django monoliths with HTML templates and no API-only config
    // are not OpenAPI-first services.
    let has_ssr_views = p.files.iter().any(|f| {
        if is_test_path(f) {
            return false;
        }
        let l = f.to_ascii_lowercase();
        l.starts_with("app/views/") || l.starts_with("resources/views/") || l.starts_with("templates/")
    });
    let rails_api_only = p
        .files
        .iter()
        .any(|f| f == "config/application.rb" && p.fact(f).is_some_and(|ft| ft.rails_api_only));
    !has_ssr_views || rails_api_only
}

/// Exposes a health or readiness endpoint (/health, /healthz, /ready, /up, etc.).
pub(crate) fn health_endpoint(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let dep_found = [
        "@nestjs/terminus",
        "@medusajs/framework",
        "@godaddy/terminus",
        "express-healthcheck",
        "fastify-healthcheck",
        "lightship",
    ]
    .iter()
    .any(|d| p.any_dep(d))
        || p.other_dep("pyproject.toml", "django-health-check")
        || p.other_dep("requirements.txt", "django-health-check")
        || p.other_dep("Gemfile", "health_check")
        || p.other_dep("Gemfile", "okcomputer")
        || p.other_dep("composer.json", "spatie/laravel-health")
        || ["pom.xml", "build.gradle", "build.gradle.kts"]
            .iter()
            .any(|m| {
                [
                    "spring-boot-starter-actuator",
                    "quarkus-smallrye-health",
                    "micronaut-management",
                ]
                .iter()
                .any(|d| p.other_dep(m, d))
            });
    if dep_found {
        return Some(State::Checked);
    }
    let mut priority: Vec<&String> = Vec::new();
    let mut rest: Vec<&String> = Vec::new();
    for f in &p.files {
        if is_test_path(f) || is_minified(f) {
            continue;
        }
        let l = f.to_ascii_lowercase();
        let n = name(&l);
        let e = ext(&l);
        if matches!(
            e,
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "go" | "py" | "rb" | "rs" | "php" | "java" | "kt" | "swift"
        ) && (n.starts_with("health.")
            || n.starts_with("healthz.")
            || n.starts_with("health-check.")
            || n.starts_with("health_check.")
            || n.starts_with("healthcheck")
            || n.starts_with("health_controller.")
            || n.starts_with("health_check_controller.")
            || n == "healthcontroller.java"
            || n == "healthcontroller.kt"
            || n == "healthcheckcontroller.java"
            || n == "healthcheckcontroller.kt"
            || n.starts_with("ready.")
            || n.starts_with("readyz.")
            || n.starts_with("livez.")
            || l.contains("/health/route.")
            || l.contains("/healthz/route.")
            || l.contains("/health/ready/route.")
            || l.contains("/ready/route.")
            || l.contains("/live/route.")
            || l.contains("/up/route.")
            || l.contains("/health/+server.")
            || l.contains("/healthz/+server.")
            || l.contains("/ready/+server.")
            || l.contains("/health/health.controller.")
            || (l.contains("routes/") && n.contains("healthcheck")))
        {
            return Some(State::Checked);
        }
        if matches!(
            e,
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "go" | "py" | "rb" | "rs" | "php" | "java" | "kt" | "swift"
        ) {
            if n.contains("health")
                || n.contains("ready")
                || n.contains("live")
                || n.contains("ping")
                || matches!(
                    n,
                    "routes.rb"
                        | "urls.py"
                        | "views.py"
                        | "api.py"
                        | "endpoints.py"
                        | "server.go"
                        | "main.go"
                        | "router.go"
                        | "routes.go"
                        | "handlers.go"
                        | "handler.go"
                        | "main.py"
                        | "app.py"
                        | "utils.py"
                        | "server.ts"
                        | "server.js"
                        | "app.ts"
                        | "app.js"
                        | "main.ts"
                        | "main.rs"
                        | "lib.rs"
                        | "routes.swift"
                        | "configure.swift"
                        | "web.php"
                        | "api.php"
                )
                || l == "bootstrap/app.php"
                || l.contains("routes/")
                || l.contains("router")
            {
                priority.push(f);
            } else if n.ends_with(".controller.ts")
                || n.ends_with("controller.java")
                || n.ends_with("controller.kt")
                || n.ends_with("_controller.rb")
                || matches!(n, "index.ts" | "index.js" | "mod.rs")
            {
                rest.push(f);
            }
        }
    }
    priority.extend(rest);
    if any_fact(p, priority, CHECK_READ_CAP, |f| f.has_health_endpoint)? {
        return Some(State::Checked);
    }
    has_backend_server(p).then_some(State::Failing)
}

/// Uses a structured logging library (Pino, Winston, Bunyan, slog, Lograge, NestJS Logger, etc.).
pub(crate) fn structured_logging(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const JS_LOGGERS: &[&str] = &[
        "pino",
        "pino-http",
        "nestjs-pino",
        "winston",
        "bunyan",
        "roarr",
        "tslog",
        "@logtape/logtape",
        "@medusajs/framework",
    ];
    let has_dep = JS_LOGGERS.iter().any(|d| p.any_dep(d))
        || p.other_dep("Gemfile", "lograge")
        || p.other_dep("Gemfile", "logtail-rails")
        || p.other_dep("Gemfile", "semantic_logger")
        || p.other_dep("pyproject.toml", "structlog")
        || p.other_dep("pyproject.toml", "loguru")
        || p.other_dep("pyproject.toml", "python-json-logger")
        || p.other_dep("requirements.txt", "structlog")
        || p.other_dep("requirements.txt", "loguru")
        || p.other_dep("requirements.txt", "python-json-logger")
        || p.other_dep("go.mod", "go.uber.org/zap")
        || p.other_dep("go.mod", "github.com/rs/zerolog")
        || p.other_dep("go.mod", "github.com/sirupsen/logrus")
        || p.other_dep("Cargo.toml", "tracing")
        || p.other_dep("composer.json", "monolog/monolog")
        || p.other_dep("Package.swift", "swift-log")
        || ["pom.xml", "build.gradle", "build.gradle.kts"]
            .iter()
            .any(|m| {
                [
                    "logstash-logback-encoder",
                    "logback-classic",
                    "kotlin-logging",
                ]
                .iter()
                .any(|d| p.other_dep(m, d))
            });
    if has_dep {
        return Some(State::Checked);
    }
    let candidates: Vec<&String> = p
        .files
        .iter()
        .filter(|f| {
            if is_test_path(f) || is_minified(f) {
                return false;
            }
            let l = f.to_ascii_lowercase();
            let n = name(&l);
            let e = ext(&l);
            matches!(e, "go" | "ts" | "js" | "mjs" | "rb" | "py")
                && (n.contains("log")
                    || matches!(
                        n,
                        "main.ts"
                            | "main.go"
                            | "server.ts"
                            | "server.go"
                            | "server.js"
                            | "app.ts"
                            | "production.rb"
                    )
                    || l.contains("config/"))
        })
        .collect();
    if any_fact(p, candidates, CHECK_READ_CAP, |f| f.has_structured_logging)? {
        return Some(State::Checked);
    }
    is_api_service(p).then_some(State::Failing)
}

/// API exposes an OpenAPI / Swagger specification via static file or framework generator.
pub(crate) fn openapi_spec(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const DEPS: &[&str] = &[
        "@nestjs/swagger",
        "swagger-ui-express",
        "swagger-jsdoc",
        "@asteasolutions/zod-to-openapi",
        "@fastify/swagger",
        "@hono/zod-openapi",
        "tsoa",
        "openapi-typescript",
    ];
    let has_dep = DEPS.iter().any(|d| p.any_dep(d))
        || p.other_dep("pyproject.toml", "fastapi")
        || p.other_dep("requirements.txt", "fastapi")
        || p.other_dep("pyproject.toml", "drf-spectacular")
        || p.other_dep("Gemfile", "rswag")
        || p.other_dep("Cargo.toml", "utoipa")
        || p.other_dep("go.mod", "github.com/swaggo/swag");
    if has_dep {
        return Some(State::Checked);
    }
    let has_file = p.files.iter().any(|f| {
        if is_test_path(f) {
            return false;
        }
        let n = name(f).to_ascii_lowercase();
        matches!(
            n.as_str(),
            "openapi.yaml" | "openapi.yml" | "openapi.json" | "swagger.yaml" | "swagger.yml" | "swagger.json"
        )
    });
    if has_file {
        return Some(State::Checked);
    }
    is_api_service(p).then_some(State::Failing)
}
