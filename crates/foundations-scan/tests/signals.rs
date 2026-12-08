//! Synthetic pass/fail tests for Foundations file-scan signals and applicability gates.
use impeccable_foundations_scan::{scan_listing, ListingOptions, State};
use std::collections::BTreeMap;

fn run_tree(tree: &[(&str, &str)]) -> BTreeMap<String, State> {
    let files: Vec<(String, u64)> = tree
        .iter()
        .map(|(p, t)| (p.to_string(), t.len() as u64))
        .collect();
    let mut contents = BTreeMap::new();
    let opts = ListingOptions {
        capped: false,
        secrets: false,
    };
    for _ in 0..16 {
        let out = scan_listing(&files, &contents, opts);
        if out.wanted.is_empty() {
            return out.items;
        }
        for path in &out.wanted {
            let text = tree.iter().find(|(p, _)| p == path).expect("listed").1;
            contents.insert(path.clone(), Some(text.to_string()));
        }
    }
    panic!("scan_listing did not settle");
}

#[test]
fn error_tracking_reads_nested_manifests_and_non_web_apps() {
    let pass_py = run_tree(&[
        ("backend/pyproject.toml", "[project]\ndependencies = [\"fastapi\", \"sentry-sdk\"]\n"),
        ("backend/main.py", "print('ok')\n"),
    ]);
    assert_eq!(pass_py.get("error-tracking"), Some(&State::Checked));

    let pass_flutter = run_tree(&[
        ("pubspec.yaml", "name: app\ndependencies:\n  sentry_flutter: ^8.0.0\n"),
    ]);
    assert_eq!(pass_flutter.get("error-tracking"), Some(&State::Checked));

    let fail_api = run_tree(&[
        ("package.json", r#"{"dependencies":{"express":"4.19.0"}}"#),
        ("src/server.ts", "export const ok = true;\n"),
    ]);
    assert_eq!(fail_api.get("error-tracking"), Some(&State::Failing));
}

#[test]
fn not_found_page_recognises_tanstack_angular_and_hugo_layouts() {
    let tanstack = run_tree(&[
        ("index.html", "<!doctype html><div id='root'></div>"),
        (
            "src/routes/__root.tsx",
            "export const Route = createRootRoute({ notFoundComponent: () => <NotFound /> });\n",
        ),
    ]);
    assert_eq!(tanstack.get("not-found-page"), Some(&State::Checked));

    let angular = run_tree(&[
        ("index.html", "<!doctype html><app-root></app-root>"),
        (
            "src/app/app.routes.ts",
            "export const routes = [{ path: '**', component: NotFoundComponent }];\n",
        ),
    ]);
    assert_eq!(angular.get("not-found-page"), Some(&State::Checked));

    let missing = run_tree(&[
        ("index.html", "<!doctype html><div id='root'></div>"),
        ("src/App.tsx", "export const App = () => <main>Hi</main>;\n"),
    ]);
    assert_eq!(missing.get("not-found-page"), Some(&State::Failing));
}

#[test]
fn app_icons_recognises_nested_static_folders_and_template_links() {
    let nested = run_tree(&[
        ("index.html", "<!doctype html><h1>Blog</h1>"),
        ("public/static/favicons/favicon.ico", "ico"),
        ("public/static/favicons/apple-touch-icon.png", "png"),
    ]);
    assert_eq!(nested.get("app-icons"), Some(&State::Checked));

    let template = run_tree(&[
        ("hugo.toml", "baseURL = 'https://example.com'\n"),
        (
            "layouts/_partials/head.html",
            r#"<link rel="icon" href="{{ .Site.Params.favicon }}"><link rel="apple-touch-icon" href="{{ .Site.Params.appleIcon }}">"#,
        ),
    ]);
    assert_eq!(template.get("app-icons"), Some(&State::Checked));

    let only_favicon = run_tree(&[
        ("index.html", "<!doctype html><h1>Site</h1>"),
        ("public/favicon.ico", "ico"),
    ]);
    assert_eq!(only_favicon.get("app-icons"), Some(&State::Failing));
}

#[test]
fn social_previews_recognises_astro_seo_and_open_graph() {
    let astro = run_tree(&[
        ("package.json", r#"{"dependencies":{"astro":"4.0.0"}}"#),
        (
            "src/layouts/Layout.astro",
            r#"<SEO openGraph={{ basic: { title: "Hi", image: "/og.jpg" } }} />"#,
        ),
    ]);
    assert_eq!(astro.get("social-previews"), Some(&State::Checked));

    let og = run_tree(&[
        ("index.html", r#"<!doctype html><head><meta property="og:image" content="/og.png" /></head>"#),
    ]);
    assert_eq!(og.get("social-previews"), Some(&State::Checked));

    let none = run_tree(&[
        ("index.html", "<!doctype html><title>Site</title>"),
    ]);
    assert_eq!(none.get("social-previews"), Some(&State::Failing));
}

#[test]
fn legal_pages_recognises_standard_pages_and_rails_routes() {
    let standard = run_tree(&[
        ("index.html", "<!doctype html><div id='root'></div>"),
        ("pages/privacy-policy.tsx", "export default function P() {}"),
        ("pages/terms-of-service.tsx", "export default function T() {}"),
    ]);
    assert_eq!(standard.get("legal-pages"), Some(&State::Checked));

    let rails = run_tree(&[
        ("Gemfile", "gem 'rails'\n"),
        ("app/views/layouts/application.html.erb", "<html></html>"),
        ("config/routes.rb", "Rails.application.routes.draw do\n  get \"privacy\", to: redirect(\"/p\")\n  get \"terms\", to: redirect(\"/t\")\nend\n"),
    ]);
    assert_eq!(rails.get("legal-pages"), Some(&State::Checked));

    let only_privacy = run_tree(&[
        ("index.html", "<!doctype html><div id='root'></div>"),
        ("pages/privacy.tsx", "export default function P() {}"),
    ]);
    assert_eq!(only_privacy.get("legal-pages"), Some(&State::Failing));
}

#[test]
fn reversible_migrations_recognises_alembic_rails_self_down_and_ignores_forward_only_sql() {
    let alembic = run_tree(&[(
        "backend/app/alembic/versions/001_init.py",
        "def upgrade():\n    pass\ndef downgrade():\n    pass\n",
    )]);
    assert_eq!(alembic.get("reversible-migrations"), Some(&State::Checked));

    let rails_self = run_tree(&[(
        "db/migrate/20240101_create_settings.rb",
        "class CreateSettings < ActiveRecord::Migration[7.2]\n  def self.up\n  end\n  def self.down\n  end\nend\n",
    )]);
    assert_eq!(rails_self.get("reversible-migrations"), Some(&State::Checked));

    // Forward-only SQL tools (Prisma/Drizzle/Supabase) have no down files by design.
    let prisma = run_tree(&[(
        "prisma/migrations/20240101_init/migration.sql",
        "CREATE TABLE users (id INT PRIMARY KEY);\n",
    )]);
    assert_eq!(prisma.get("reversible-migrations"), None);
}

#[test]
fn readme_runs_handles_docker_nested_scripts_and_colon_script_names() {
    let docker = run_tree(&[
        ("Dockerfile", "FROM alpine\n"),
        ("README.md", "```bash\ndocker compose -f docker/docker-compose.yml up -d\n```\n"),
    ]);
    assert_eq!(docker.get("readme-runs"), Some(&State::Checked));

    let colon = run_tree(&[
        ("package.json", r#"{"scripts":{"start:dev":"tsx watch src/index.ts"}}"#),
        ("README.md", "```bash\npnpm install\npnpm start:dev\n```\n"),
    ]);
    assert_eq!(colon.get("readme-runs"), Some(&State::Checked));

    let nested = run_tree(&[
        ("app/package.json", r#"{"scripts":{"dev":"vite"}}"#),
        ("README.md", "```bash\nnpm install\nnpm run dev\n```\n"),
    ]);
    assert_eq!(nested.get("readme-runs"), Some(&State::Checked));

    let broken = run_tree(&[
        ("package.json", r#"{"scripts":{"build":"tsc"}}"#),
        ("README.md", "```bash\nnpm install\nnpm run nonexistent\n```\n"),
    ]);
    assert_eq!(broken.get("readme-runs"), Some(&State::Failing));
}

#[test]
fn codeowners_passes_when_present_in_standard_locations() {
    let pass = run_tree(&[(".github/CODEOWNERS", "* @org/maintainers\n")]);
    assert_eq!(pass.get("codeowners"), Some(&State::Checked));

    let fail = run_tree(&[("README.md", "# App\n")]);
    assert_eq!(fail.get("codeowners"), Some(&State::Failing));
}

#[test]
fn license_present_checks_root_file_and_manifest_field() {
    let file = run_tree(&[("LICENSE", "MIT License\n")]);
    assert_eq!(file.get("license-present"), Some(&State::Checked));

    let pkg = run_tree(&[("package.json", r#"{"name":"x","license":"Apache-2.0"}"#)]);
    assert_eq!(pkg.get("license-present"), Some(&State::Checked));

    let missing = run_tree(&[("package.json", r#"{"name":"x"}"#)]);
    assert_eq!(missing.get("license-present"), Some(&State::Failing));
}

#[test]
fn tests_exist_detects_real_test_files_across_languages() {
    let pass_ts = run_tree(&[
        ("src/math.ts", "export const add = (a: number, b: number) => a + b;\n"),
        ("src/math.test.ts", "test('add', () => {});\n"),
    ]);
    assert_eq!(pass_ts.get("tests-exist"), Some(&State::Checked));

    let pass_go = run_tree(&[("pkg/sum.go", "package pkg\n"), ("pkg/sum_test.go", "package pkg\n")]);
    assert_eq!(pass_go.get("tests-exist"), Some(&State::Checked));

    let fail = run_tree(&[
        ("package.json", r#"{"name":"app"}"#),
        ("src/index.ts", "console.log('hi');\n"),
    ]);
    assert_eq!(fail.get("tests-exist"), Some(&State::Failing));
}

#[test]
fn linter_configured_detects_configs_and_dependencies() {
    let pass_biome = run_tree(&[("biome.json", r#"{"linter":{"enabled":true}}"#)]);
    assert_eq!(pass_biome.get("linter-configured"), Some(&State::Checked));

    let pass_go = run_tree(&[
        ("main.go", "package main\n"),
        (".golangci.yml", "linters:\n  enable:\n    - govet\n"),
    ]);
    assert_eq!(pass_go.get("linter-configured"), Some(&State::Checked));

    let fail = run_tree(&[
        ("package.json", r#"{"scripts":{"lint":"next lint"}}"#),
        ("src/index.ts", "export const x = 1;\n"),
    ]);
    assert_eq!(fail.get("linter-configured"), Some(&State::Failing));
}

#[test]
fn runtime_version_pinned_checks_dotfiles_and_manifests() {
    let nvmrc = run_tree(&[("package.json", r#"{"name":"a"}"#), (".nvmrc", "22\n")]);
    assert_eq!(nvmrc.get("runtime-version-pinned"), Some(&State::Checked));

    let engines = run_tree(&[("package.json", r#"{"engines":{"node":">=20"}}"#)]);
    assert_eq!(engines.get("runtime-version-pinned"), Some(&State::Checked));

    let gomod = run_tree(&[("go.mod", "module example.com/app\n\ngo 1.23\n")]);
    assert_eq!(gomod.get("runtime-version-pinned"), Some(&State::Checked));

    let missing = run_tree(&[("package.json", r#"{"name":"a"}"#)]);
    assert_eq!(missing.get("runtime-version-pinned"), Some(&State::Failing));
}

#[test]
fn status_or_changelog_detects_changelog_history_and_routes() {
    let md = run_tree(&[("CHANGELOG.md", "# Changelog\n## 1.0.0\n")]);
    assert_eq!(md.get("status-or-changelog"), Some(&State::Checked));

    let hist = run_tree(&[("HISTORY.md", "# History\n")]);
    assert_eq!(hist.get("status-or-changelog"), Some(&State::Checked));

    let none = run_tree(&[("README.md", "# App\n")]);
    assert_eq!(none.get("status-or-changelog"), Some(&State::Failing));
}

#[test]
fn lockfile_committed_checks_ecosystem_lockfiles() {
    let pass = run_tree(&[
        ("package.json", r#"{"dependencies":{"react":"19.0.0"}}"#),
        ("pnpm-lock.yaml", "lockfileVersion: '9.0'\n"),
    ]);
    assert_eq!(pass.get("lockfile-committed"), Some(&State::Checked));

    let fail = run_tree(&[("package.json", r#"{"dependencies":{"react":"19.0.0"}}"#)]);
    assert_eq!(fail.get("lockfile-committed"), Some(&State::Failing));

    let rust_lib = run_tree(&[
        ("Cargo.toml", "[package]\nname = \"my-lib\"\nversion = \"0.1.0\"\n"),
        ("src/lib.rs", "pub fn hi() {}\n"),
    ]);
    assert_eq!(rust_lib.get("lockfile-committed"), None);
}

#[test]
fn formatter_configured_detects_formatters_and_rejects_unformatted_repos() {
    let prettier = run_tree(&[("package.json", r#"{"name":"a"}"#), (".prettierrc", "{}\n")]);
    assert_eq!(prettier.get("formatter-configured"), Some(&State::Checked));

    // `.editorconfig` with explicit indent rules counts; bare `.editorconfig` without indent rules fails.
    let editorconfig_indent = run_tree(&[
        ("src/index.ts", "export const x = 1;\n"),
        (".editorconfig", "[*]\nindent_style = space\nindent_size = 2\n"),
    ]);
    assert_eq!(editorconfig_indent.get("formatter-configured"), Some(&State::Checked));

    let editorconfig_bare = run_tree(&[
        ("src/index.ts", "export const x = 1;\n"),
        (".editorconfig", "root = true\n[*]\nend_of_line = lf\n"),
    ]);
    assert_eq!(editorconfig_bare.get("formatter-configured"), Some(&State::Failing));

    // Standalone prettier plugin without prettier itself or a config fails.
    let plugin_only = run_tree(&[
        (
            "package.json",
            r#"{"devDependencies":{"prettier-plugin-tailwindcss":"0.6.0"}}"#,
        ),
        ("src/index.ts", "export const x = 1;\n"),
    ]);
    assert_eq!(plugin_only.get("formatter-configured"), Some(&State::Failing));

    let none = run_tree(&[
        ("package.json", r#"{"dependencies":{"react":"19.0.0"}}"#),
        ("src/index.ts", "export const x = 1;\n"),
    ]);
    assert_eq!(none.get("formatter-configured"), Some(&State::Failing));
}

#[test]
fn typescript_strict_follows_extends_and_presets() {
    let direct = run_tree(&[
        ("tsconfig.json", r#"{"compilerOptions":{"strict":true}}"#),
        ("src/index.ts", "export const x = 1;\n"),
    ]);
    assert_eq!(direct.get("typescript-strict"), Some(&State::Checked));

    let extended = run_tree(&[
        ("tsconfig.json", r#"{"extends":"./.configs/tsconfig.base.json"}"#),
        (".configs/tsconfig.base.json", r#"{"compilerOptions":{"strict":true}}"#),
        ("src/index.ts", "export const x = 1;\n"),
    ]);
    assert_eq!(extended.get("typescript-strict"), Some(&State::Checked));

    let off = run_tree(&[
        ("tsconfig.json", r#"{"compilerOptions":{"strict":false}}"#),
        ("src/index.ts", "export const x = 1;\n"),
    ]);
    assert_eq!(off.get("typescript-strict"), Some(&State::Failing));
}

#[test]
fn actions_pinned_to_shas_checks_workflow_uses() {
    let pinned = run_tree(&[(
        ".github/workflows/ci.yml",
        "on: [push]\njobs:\n  test:\n    steps:\n      - uses: actions/checkout@11bd71901bbe5b1630ceea73d27597364c9af683 # v4\n      - uses: ./local-action\n",
    )]);
    assert_eq!(pinned.get("actions-pinned-to-shas"), Some(&State::Checked));

    let tag = run_tree(&[(
        ".github/workflows/ci.yml",
        "on: [push]\njobs:\n  test:\n    steps:\n      - uses: actions/checkout@v4\n",
    )]);
    assert_eq!(tag.get("actions-pinned-to-shas"), Some(&State::Failing));
}

#[test]
fn workflow_least_privilege_requires_permissions_on_every_workflow() {
    let top = run_tree(&[(
        ".github/workflows/ci.yml",
        "on: [push]\npermissions:\n  contents: read\njobs:\n  test:\n    steps:\n      - run: npm test\n",
    )]);
    assert_eq!(top.get("workflow-least-privilege"), Some(&State::Checked));

    let partial = run_tree(&[(
        ".github/workflows/ci.yml",
        "on: [push]\njobs:\n  lint:\n    steps:\n      - run: npm run lint\n  test:\n    steps:\n      - run: npm test\n  deploy:\n    permissions:\n      contents: read\n    steps:\n      - run: echo ok\n",
    )]);
    assert_eq!(partial.get("workflow-least-privilege"), Some(&State::Failing));

    let write_all = run_tree(&[(
        ".github/workflows/ci.yml",
        "on: [push]\npermissions: write-all\njobs:\n  test:\n    steps:\n      - run: npm test\n",
    )]);
    assert_eq!(write_all.get("workflow-least-privilege"), Some(&State::Failing));
}

#[test]
fn env_safety_requires_gitignored_env_and_example_template() {
    let pass = run_tree(&[
        (".gitignore", "node_modules/\n.env\n.env*.local\n"),
        (".env.example", "DATABASE_URL=postgres://localhost/app\n"),
    ]);
    assert_eq!(pass.get("env-safety"), Some(&State::Checked));

    let committed = run_tree(&[
        (".gitignore", ".env\n"),
        (".env.example", "API_KEY=\n"),
        (".env", "API_KEY=local\n"),
    ]);
    assert_eq!(committed.get("env-safety"), Some(&State::Failing));

    let no_ignore = run_tree(&[
        (".gitignore", "node_modules/\n"),
        (".env.example", "API_KEY=\n"),
    ]);
    assert_eq!(no_ignore.get("env-safety"), Some(&State::Failing));
}

#[test]
fn no_client_exposed_secrets_flags_secret_prefixes_and_allows_publishable_keys() {
    let safe = run_tree(&[
        ("src/stripe.ts", "export const k = process.env.NEXT_PUBLIC_STRIPE_PUBLISHABLE_KEY;\n"),
        (".env.example", "NEXT_PUBLIC_SUPABASE_ANON_KEY=abc\nSTRIPE_SECRET_KEY=sk_test\n"),
    ]);
    assert_eq!(safe.get("no-client-exposed-secrets"), Some(&State::Checked));

    let leaked = run_tree(&[(
        "src/ai.ts",
        "export const k = process.env.NEXT_PUBLIC_OPENAI_API_KEY;\n",
    )]);
    assert_eq!(leaked.get("no-client-exposed-secrets"), Some(&State::Failing));

    let secret = run_tree(&[
        ("src/app.ts", "export const x = 1;\n"),
        (".env.example", "VITE_JWT_SECRET=changeme\n"),
    ]);
    assert_eq!(secret.get("no-client-exposed-secrets"), Some(&State::Failing));
}

#[test]
fn csp_header_detects_real_csp_and_ignores_commented_rails_and_next_image_sandbox() {
    let pass = run_tree(&[(
        "next.config.js",
        r#"module.exports = { async headers() { return [{ headers: [{ key: "Content-Security-Policy", value: "default-src 'self'" }] }]; } };"#,
    )]);
    assert_eq!(pass.get("csp-header"), Some(&State::Checked));

    let commented_rails = run_tree(&[
        ("Gemfile", "gem 'rails'\n"),
        (
            "app/views/layouts/application.html.erb",
            "<!doctype html><html><body><%= yield %></body></html>",
        ),
        (
            "config/initializers/content_security_policy.rb",
            "# Rails.application.configure do\n#   config.content_security_policy do |policy|\n#   end\n# end\n",
        ),
    ]);
    assert_eq!(commented_rails.get("csp-header"), Some(&State::Failing));

    // API-only backends without a web UI are not applicable for browser CSP.
    let api_only = run_tree(&[
        ("Gemfile", "gem 'rails'\n"),
        ("config/application.rb", "config.api_only = true\n"),
    ]);
    assert_eq!(api_only.get("csp-header"), None);

    let svg_only = run_tree(&[
        ("package.json", r#"{"dependencies":{"next":"15.0.0"}}"#),
        (
            "next.config.ts",
            r#"export default { images: { dangerouslyAllowSVG: true, contentSecurityPolicy: "default-src 'self'; sandbox;" } };"#,
        ),
    ]);
    assert_eq!(svg_only.get("csp-header"), Some(&State::Failing));
}

#[test]
fn dark_mode_respected_checks_media_queries_tailwind_dark_and_themes() {
    let tw = run_tree(&[(
        "src/Card.tsx",
        r#"export const Card = () => <div className="bg-white dark:bg-zinc-900">Hi</div>;"#,
    )]);
    assert_eq!(tw.get("dark-mode-respected"), Some(&State::Checked));

    let light_only = run_tree(&[
        ("index.html", "<!doctype html><h1>Site</h1>"),
        ("src/app.css", "body { background: #fff; color: #111; }\n"),
    ]);
    assert_eq!(light_only.get("dark-mode-respected"), Some(&State::Failing));
}

#[test]
fn accessibility_statement_checks_doc_and_route() {
    let doc = run_tree(&[("index.html", "<h1>Site</h1>"), ("ACCESSIBILITY.md", "# Accessibility\n")]);
    assert_eq!(doc.get("accessibility-statement"), Some(&State::Checked));

    let none = run_tree(&[("index.html", "<h1>Site</h1>"), ("README.md", "# App\n")]);
    assert_eq!(none.get("accessibility-statement"), Some(&State::Failing));
}

#[test]
fn preview_deployments_detects_platform_configs_and_pr_deploy_workflows() {
    let vercel = run_tree(&[("vercel.json", "{}\n"), ("index.html", "<h1>Hi</h1>")]);
    assert_eq!(vercel.get("preview-deployments"), Some(&State::Checked));

    let pr_wf = run_tree(&[(
        ".github/workflows/preview.yml",
        "on: [pull_request]\njobs:\n  deploy:\n    steps:\n      - run: vercel deploy\n",
    )]);
    assert_eq!(pr_wf.get("preview-deployments"), Some(&State::Checked));

    let none = run_tree(&[("index.html", "<h1>Hi</h1>")]);
    assert_eq!(none.get("preview-deployments"), Some(&State::Failing));
}

#[test]
fn html_lang_requires_lang_on_root_html_elements() {
    let pass = run_tree(&[("index.html", "<!doctype html><html lang=\"en\"><head></head></html>")]);
    assert_eq!(pass.get("html-lang"), Some(&State::Checked));

    let fail = run_tree(&[("index.html", "<!doctype html><html><head></head></html>")]);
    assert_eq!(fail.get("html-lang"), Some(&State::Failing));
}

#[test]
fn viewport_meta_passes_responsive_and_fails_disabled_zoom() {
    let pass = run_tree(&[(
        "index.html",
        "<html lang=\"en\"><head><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"></head></html>",
    )]);
    assert_eq!(pass.get("viewport-meta"), Some(&State::Checked));

    let next_pass = run_tree(&[
        ("package.json", r#"{"dependencies":{"next":"15.0.0"}}"#),
        ("app/layout.tsx", "export default function L({children}:any){return <html lang=\"en\"><body>{children}</body></html>;}"),
    ]);
    assert_eq!(next_pass.get("viewport-meta"), Some(&State::Checked));

    let zoom_ban = run_tree(&[(
        "index.html",
        "<html lang=\"en\"><head><meta name=\"viewport\" content=\"width=device-width, initial-scale=1, user-scalable=no\"></head></html>",
    )]);
    assert_eq!(zoom_ban.get("viewport-meta"), Some(&State::Failing));

    let next_ban = run_tree(&[
        ("package.json", r#"{"dependencies":{"next":"15.0.0"}}"#),
        ("app/layout.tsx", "export const viewport = { maximumScale: 1 }; export default function L({children}:any){return <html lang=\"en\"><body>{children}</body></html>;}"),
    ]);
    assert_eq!(next_ban.get("viewport-meta"), Some(&State::Failing));
}

#[test]
fn skip_link_detects_skip_to_content_anchor_in_layout() {
    let pass = run_tree(&[(
        "src/Header.tsx",
        "export function Header(){return <header><a href=\"#main-content\" className=\"sr-only\">Skip to content</a></header>;}",
    )]);
    assert_eq!(pass.get("skip-link"), Some(&State::Checked));

    let fail = run_tree(&[(
        "src/Header.tsx",
        "export function Header(){return <header><nav><a href=\"/\">Home</a></nav></header>;}",
    )]);
    assert_eq!(fail.get("skip-link"), Some(&State::Failing));
}

#[test]
fn error_page_detects_framework_error_routes_and_boundaries() {
    let next = run_tree(&[("app/layout.tsx", "export default function L(){}"), ("app/error.tsx", "export default function E(){}")]);
    assert_eq!(next.get("error-page"), Some(&State::Checked));

    let boundary = run_tree(&[("src/App.tsx", "export function App(){return <ErrorBoundary><div/></ErrorBoundary>;}")]);
    assert_eq!(boundary.get("error-page"), Some(&State::Checked));

    let none = run_tree(&[("app/layout.tsx", "export default function L(){return <html lang=\"en\"><body/></html>;}")]);
    assert_eq!(none.get("error-page"), Some(&State::Failing));
}

#[test]
fn font_loading_checks_swap_preload_and_framework_font_loaders() {
    let next_font = run_tree(&[(
        "app/layout.tsx",
        "import { Inter } from 'next/font/google'; export default function L(){return <html lang=\"en\"/>;}",
    )]);
    assert_eq!(next_font.get("font-loading"), Some(&State::Checked));

    let swap = run_tree(&[(
        "src/fonts.css",
        "@font-face { font-family: 'Brand'; src: url('/brand.woff2'); font-display: swap; }",
    )]);
    assert_eq!(swap.get("font-loading"), Some(&State::Checked));

    let unoptimised = run_tree(&[
        ("index.html", "<!doctype html><h1>Site</h1>"),
        (
            "src/styles.css",
            "@font-face { font-family: 'Brand'; src: url('/brand.woff2'); }",
        ),
    ]);
    assert_eq!(unoptimised.get("font-loading"), Some(&State::Failing));

    let system_only = run_tree(&[("src/styles.css", "body { font-family: system-ui, sans-serif; }")]);
    assert_eq!(system_only.get("font-loading"), None);
}

#[test]
fn sitemap_detects_files_routes_and_integrations() {
    let route = run_tree(&[("app/sitemap.ts", "export default function sitemap(){return [];}")]);
    assert_eq!(route.get("sitemap"), Some(&State::Checked));

    let astro = run_tree(&[
        ("package.json", r#"{"dependencies":{"@astrojs/sitemap":"^3.0.0"}}"#),
        ("src/pages/index.astro", "<h1>Hi</h1>"),
    ]);
    assert_eq!(astro.get("sitemap"), Some(&State::Checked));

    let none = run_tree(&[("app/page.tsx", "export default function P(){return <main/>;}")]);
    assert_eq!(none.get("sitemap"), Some(&State::Failing));
}

#[test]
fn robots_txt_detects_static_routes_and_next_sitemap_generation() {
    let static_file = run_tree(&[("index.html", "<h1>Hi</h1>"), ("public/robots.txt", "User-agent: *\nAllow: /\n")]);
    assert_eq!(static_file.get("robots-txt"), Some(&State::Checked));

    let next_sitemap = run_tree(&[("next-sitemap.js", "module.exports = { generateRobotsTxt: true };")]);
    assert_eq!(next_sitemap.get("robots-txt"), Some(&State::Checked));

    let none = run_tree(&[("app/page.tsx", "export default function P(){return <main/>;}")]);
    assert_eq!(none.get("robots-txt"), Some(&State::Failing));
}

#[test]
fn canonical_urls_detects_link_tag_and_nextjs_alternates() {
    let html = run_tree(&[("index.html", "<head><link rel=\"canonical\" href=\"https://example.com/\" /></head>")]);
    assert_eq!(html.get("canonical-urls"), Some(&State::Checked));

    let next = run_tree(&[("app/layout.tsx", "export const metadata = { alternates: { canonical: './' } };")]);
    assert_eq!(next.get("canonical-urls"), Some(&State::Checked));

    let none = run_tree(&[("app/layout.tsx", "export const metadata = { title: 'Hi' };")]);
    assert_eq!(none.get("canonical-urls"), Some(&State::Failing));
}

#[test]
fn structured_data_detects_json_ld_and_schema_org_context() {
    let jsonld = run_tree(&[(
        "app/page.tsx",
        "export default function P(){return <script type=\"application/ld+json\" dangerouslySetInnerHTML={{__html:'{}'}}/>;}",
    )]);
    assert_eq!(jsonld.get("structured-data"), Some(&State::Checked));

    let none = run_tree(&[("app/page.tsx", "export default function P(){return <main/>;}")]);
    assert_eq!(none.get("structured-data"), Some(&State::Failing));
}

#[test]
fn page_titles_and_descriptions_requires_both_title_and_meta_description() {
    let html = run_tree(&[(
        "index.html",
        "<head><title>App</title><meta name=\"description\" content=\"My app\"></head>",
    )]);
    assert_eq!(html.get("page-titles-and-descriptions"), Some(&State::Checked));

    let next = run_tree(&[(
        "app/layout.tsx",
        "export const metadata = { title: 'App', description: 'My app' };",
    )]);
    assert_eq!(next.get("page-titles-and-descriptions"), Some(&State::Checked));

    let title_only = run_tree(&[("index.html", "<head><title>App</title></head>")]);
    assert_eq!(title_only.get("page-titles-and-descriptions"), Some(&State::Failing));
}

#[test]
fn image_optimisation_detects_framework_image_srcset_and_raw_img() {
    let next_img = run_tree(&[(
        "components/Hero.tsx",
        "import Image from 'next/image'; export function Hero(){return <Image src='/a.png' width={100} height={100} alt='a'/>;}",
    )]);
    assert_eq!(next_img.get("image-optimisation"), Some(&State::Checked));

    let raw_img = run_tree(&[(
        "components/Hero.tsx",
        "export function Hero(){return <img src='/a.png' alt='a'/>;}",
    )]);
    assert_eq!(raw_img.get("image-optimisation"), Some(&State::Failing));
}

#[test]
fn account_deletion_detects_self_serve_deletion_routes_and_ui() {
    let ui = run_tree(&[("components/settings/DeleteAccount.tsx", "export function DeleteAccount(){return <button>Delete</button>;}")]);
    assert_eq!(ui.get("account-deletion"), Some(&State::Checked));

    let api = run_tree(&[("src/auth/auth.controller.ts", "export class AuthController { @Delete('me') remove() {} }")]);
    assert_eq!(api.get("account-deletion"), Some(&State::Checked));

    let none = run_tree(&[("src/auth/login.ts", "export function login() { return true; }")]);
    assert_eq!(none.get("account-deletion"), Some(&State::Failing));
}

#[test]
fn auth_library_passes_vetted_sdks_and_fails_hand_rolled_auth() {
    let vetted = run_tree(&[("package.json", r#"{"dependencies":{"better-auth":"^1.0.0"}}"#)]);
    assert_eq!(vetted.get("auth-library"), Some(&State::Checked));

    let hand_rolled = run_tree(&[
        ("package.json", r#"{"dependencies":{"bcryptjs":"^2.4.3","jose":"^5.0.0"}}"#),
        ("src/auth/login.ts", "export function login() {}"),
    ]);
    assert_eq!(hand_rolled.get("auth-library"), Some(&State::Failing));
}

#[test]
fn billing_provider_detects_payment_sdks_and_commerce_platforms() {
    let stripe = run_tree(&[("package.json", r#"{"dependencies":{"stripe":"^16.0.0"}}"#)]);
    assert_eq!(stripe.get("billing-provider"), Some(&State::Checked));

    let custom_billing = run_tree(&[
        ("package.json", r#"{"dependencies":{"next":"^15.0.0"}}"#),
        ("app/checkout/page.tsx", "export default function Checkout(){return <form/>;}"),
    ]);
    assert_eq!(custom_billing.get("billing-provider"), Some(&State::Failing));
}

#[test]
fn rate_limiting_detects_libraries_and_dedicated_limiters() {
    let lib = run_tree(&[("package.json", r#"{"dependencies":{"express-rate-limit":"^7.0.0"}}"#)]);
    assert_eq!(lib.get("rate-limiting"), Some(&State::Checked));

    let module = run_tree(&[("src/lib/auth-rate-limit.ts", "export function limit() {}")]);
    assert_eq!(module.get("rate-limiting"), Some(&State::Checked));

    let none = run_tree(&[
        ("package.json", r#"{"dependencies":{"express":"^4.19.0"}}"#),
        ("src/server.ts", "export function serve() {}"),
    ]);
    assert_eq!(none.get("rate-limiting"), Some(&State::Failing));
}

#[test]
fn hosted_checkout_passes_tokenised_providers_and_fails_raw_card_inputs() {
    let stripe = run_tree(&[
        ("package.json", r#"{"dependencies":{"@stripe/react-stripe-js":"^2.0.0"}}"#),
        ("src/components/CheckoutForm.tsx", "export function CheckoutForm(){return <PaymentElement/>;}"),
    ]);
    assert_eq!(stripe.get("hosted-checkout"), Some(&State::Checked));

    let raw_card = run_tree(&[
        ("package.json", r#"{"dependencies":{"stripe":"^16.0.0"}}"#),
        ("src/components/CheckoutForm.tsx", "export function CheckoutForm(){return <input name=\"cardNumber\" autocomplete=\"cc-number\"/>;}"),
    ]);
    assert_eq!(raw_card.get("hosted-checkout"), Some(&State::Failing));
}

#[test]
fn database_backups_checks_scheduled_backups_for_db_backed_apps() {
    let litestream = run_tree(&[("prisma/schema.prisma", "model User {}"), ("litestream.yml", "dbs: []\n")]);
    assert_eq!(litestream.get("database-backups"), Some(&State::Checked));

    let cron = run_tree(&[
        ("prisma/schema.prisma", "model User {}"),
        (".github/workflows/backup.yml", "on:\n  schedule:\n    - cron: '0 2 * * *'\njobs:\n  b:\n    steps:\n      - run: pg_dump $DB > out.sql\n"),
    ]);
    assert_eq!(cron.get("database-backups"), Some(&State::Checked));

    let none = run_tree(&[("prisma/schema.prisma", "model User {}")]);
    assert_eq!(none.get("database-backups"), Some(&State::Failing));
}

#[test]
fn health_endpoint_detects_health_routes_and_controllers() {
    let route = run_tree(&[("app/api/health/route.ts", "export function GET(){return Response.json({ok:true});}")]);
    assert_eq!(route.get("health-endpoint"), Some(&State::Checked));

    let rails = run_tree(&[("config/routes.rb", "Rails.application.routes.draw do\n  get \"up\" => \"rails/health#show\"\nend\n")]);
    assert_eq!(rails.get("health-endpoint"), Some(&State::Checked));

    let none = run_tree(&[
        ("package.json", r#"{"dependencies":{"express":"^4.19.0"}}"#),
        ("src/server.ts", "app.get('/', (req, res) => res.send('ok'));"),
    ]);
    assert_eq!(none.get("health-endpoint"), Some(&State::Failing));
}

#[test]
fn structured_logging_detects_structured_loggers_across_ecosystems() {
    let pino = run_tree(&[("package.json", r#"{"dependencies":{"pino":"^9.0.0"}}"#)]);
    assert_eq!(pino.get("structured-logging"), Some(&State::Checked));

    let slog = run_tree(&[("cmd/app/log.go", "package main\nimport \"log/slog\"\nfunc init(){slog.Info(\"hi\")}\n")]);
    assert_eq!(slog.get("structured-logging"), Some(&State::Checked));

    let none = run_tree(&[
        ("package.json", r#"{"dependencies":{"express":"^4.19.0"}}"#),
        ("src/main.ts", "console.log('started');"),
    ]);
    assert_eq!(none.get("structured-logging"), Some(&State::Failing));
}

#[test]
fn order_emails_detects_transactional_order_templates_and_mailers() {
    let tpl = run_tree(&[("src/emails/order-confirmation.tsx", "export default function E(){return <div/>;}")]);
    assert_eq!(tpl.get("order-emails"), Some(&State::Checked));

    let none = run_tree(&[
        ("package.json", r#"{"dependencies":{"@shopify/hydrogen":"^2025.1.0"}}"#),
        ("src/emails/invite-member.tsx", "export default function E(){return <div/>;}"),
    ]);
    assert_eq!(none.get("order-emails"), Some(&State::Failing));
}

#[test]
fn tax_handling_detects_tax_providers_and_uncommented_automatic_tax() {
    let enabled = run_tree(&[(
        "server/checkout.ts",
        "stripe.checkout.sessions.create({ automatic_tax: { enabled: true } });",
    )]);
    assert_eq!(enabled.get("tax-handling"), Some(&State::Checked));

    let commented = run_tree(&[(
        "server/checkout.ts",
        "// automatic_tax: { enabled: true }\nstripe.checkout.sessions.create({ mode: 'payment' });",
    )]);
    assert_eq!(commented.get("tax-handling"), Some(&State::Failing));
}

#[test]
fn image_alt_text_requires_alt_on_img_elements_and_handles_jsx_arrows() {
    let pass = run_tree(&[(
        "src/Hero.tsx",
        "export function Hero(){return <img src=\"/hero.png\" onLoad={() => console.log(1)} alt=\"Hero\" />;}",
    )]);
    assert_eq!(pass.get("image-alt-text"), Some(&State::Checked));

    let decorative = run_tree(&[("index.html", "<img src=\"/bg.png\" alt=\"\" />")]);
    assert_eq!(decorative.get("image-alt-text"), Some(&State::Checked));

    let missing = run_tree(&[("src/Logo.tsx", "export function Logo(){return <img src=\"/logo.svg\" className=\"size-6\" />;}")]);
    assert_eq!(missing.get("image-alt-text"), Some(&State::Failing));
}

#[test]
fn form_inputs_labelled_checks_label_aria_and_placeholder_only_inputs() {
    let labelled = run_tree(&[(
        "src/Form.tsx",
        "export function F(){return <form><label htmlFor=\"email\">Email</label><input id=\"email\" type=\"email\" /></form>;}",
    )]);
    assert_eq!(labelled.get("form-inputs-labelled"), Some(&State::Checked));

    let aria = run_tree(&[("index.html", "<input type=\"search\" aria-label=\"Search\" />")]);
    assert_eq!(aria.get("form-inputs-labelled"), Some(&State::Checked));

    let placeholder_only = run_tree(&[(
        "src/Search.tsx",
        "export function S(){return <input type=\"search\" placeholder=\"Search...\" />;}",
    )]);
    assert_eq!(placeholder_only.get("form-inputs-labelled"), Some(&State::Failing));
}

#[test]
fn openapi_spec_detects_static_specs_and_swagger_generators() {
    let swagger = run_tree(&[("package.json", r#"{"dependencies":{"@nestjs/swagger":"^7.0.0"}}"#)]);
    assert_eq!(swagger.get("openapi-spec"), Some(&State::Checked));

    let none = run_tree(&[
        ("package.json", r#"{"dependencies":{"express":"^4.19.0"}}"#),
        ("src/server.ts", "app.get('/users', handler);"),
    ]);
    assert_eq!(none.get("openapi-spec"), Some(&State::Failing));
}

#[test]
fn applicability_gates_avoid_false_failures_on_cli_library_and_plain_next_app() {
    let rust_cli = run_tree(&[
        ("Cargo.toml", "[package]\nname = \"my-cli\"\nversion = \"0.1.0\"\n"),
        ("src/main.rs", "fn main() { println!(\"hello\"); }\n"),
    ]);
    for sig in [
        "billing-provider",
        "tax-handling",
        "order-emails",
        "hosted-checkout",
        "accessibility-statement",
        "csp-header",
        "rate-limiting",
        "preview-deployments",
        "error-tracking",
        "account-deletion",
        "auth-library",
        "sitemap",
        "robots-txt",
        "canonical-urls",
        "structured-data",
        "page-titles-and-descriptions",
        "skip-link",
        "dark-mode-respected",
        "openapi-spec",
        "structured-logging",
    ] {
        assert_ne!(
            rust_cli.get(sig),
            Some(&State::Failing),
            "Rust CLI should not fail {sig}"
        );
    }

    let npm_lib = run_tree(&[
        (
            "package.json",
            r#"{"name":"my-lib","version":"1.0.0","exports":{"./index":"./dist/index.js"},"main":"./dist/index.js"}"#,
        ),
        ("src/index.ts", "export const add = (a: number, b: number) => a + b;\n"),
    ]);
    for sig in [
        "billing-provider",
        "tax-handling",
        "order-emails",
        "hosted-checkout",
        "accessibility-statement",
        "csp-header",
        "rate-limiting",
        "preview-deployments",
        "error-tracking",
        "account-deletion",
        "auth-library",
        "sitemap",
        "robots-txt",
        "canonical-urls",
        "structured-data",
        "page-titles-and-descriptions",
        "skip-link",
        "dark-mode-respected",
    ] {
        assert_ne!(
            npm_lib.get(sig),
            Some(&State::Failing),
            "npm library should not fail {sig}"
        );
    }

    let plain_next = run_tree(&[
        ("package.json", r#"{"dependencies":{"next":"15.0.0","react":"19.0.0","react-dom":"19.0.0"}}"#),
        ("app/layout.tsx", "export default function L({children}:any){return <html lang=\"en\"><body>{children}</body></html>;}"),
        ("app/page.tsx", "export default function Home(){return <main><h1>Hello</h1></main>;}"),
    ]);
    for sig in [
        "billing-provider",
        "tax-handling",
        "order-emails",
        "hosted-checkout",
        "account-deletion",
        "auth-library",
        "rate-limiting",
        "openapi-spec",
        "database-backups",
    ] {
        assert_eq!(
            plain_next.get(sig),
            None,
            "plain Next.js app should treat {sig} as not-applicable"
        );
    }
}

#[test]
fn auth_library_does_not_fail_on_iron_session_or_bare_jose_or_session_ts() {
    let iron = run_tree(&[
        ("package.json", r#"{"dependencies":{"iron-session":"^8.0.0"}}"#),
        ("lib/session.ts", "export function getSession() {}"),
    ]);
    assert_eq!(iron.get("auth-library"), Some(&State::Checked));

    let bare_jose = run_tree(&[
        ("package.json", r#"{"dependencies":{"jose":"^5.0.0"}}"#),
        ("lib/session.ts", "export function verifyJwt() {}"),
    ]);
    assert_ne!(bare_jose.get("auth-library"), Some(&State::Failing));
}

#[test]
fn form_inputs_and_img_alt_handle_uppercase_label_file_input_svelte_and_single_miss() {
    let forms = run_tree(&[(
        "src/Form.tsx",
        "export function F(){return <form><Label><input name=\"email\" /></Label><input type=\"file\" /></form>;}",
    )]);
    assert_eq!(forms.get("form-inputs-labelled"), Some(&State::Checked));

    let svelte_img = run_tree(&[(
        "src/Avatar.svelte",
        "<script>export let src; export let alt;</script><img {src} {alt} />",
    )]);
    assert_eq!(svelte_img.get("image-alt-text"), Some(&State::Checked));

    // Single isolated miss in a multi-image codebase should not fail the entire repository.
    let single_miss = run_tree(&[(
        "src/Gallery.tsx",
        "export function G(){return <div><img src=\"1.png\" alt=\"a\"/><img src=\"2.png\" alt=\"b\"/><img src=\"3.png\" alt=\"c\"/><img src=\"4.png\" alt=\"d\"/><img src=\"5.png\" /></div>;}",
    )]);
    assert_ne!(single_miss.get("image-alt-text"), Some(&State::Failing));
}

#[test]
fn regression_fixes_redis_compose_vite_env_inline_rust_tests_and_word_boundaries() {
    let redis_only = run_tree(&[(
        "docker-compose.yml",
        "services:\n  redis:\n    image: redis:7-alpine\n",
    )]);
    assert_eq!(redis_only.get("database-backups"), None);

    let vite_env = run_tree(&[
        ("package.json", r#"{"devDependencies":{"vite":"^6.0.0"}}"#),
        (".env", "VITE_APP_NAME=Demo\n"),
        (".gitignore", "node_modules\n.env.local\n"),
    ]);
    assert_ne!(vite_env.get("env-safety"), Some(&State::Failing));

    let inline_rust_tests = run_tree(&[
        ("Cargo.toml", "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n"),
        ("src/lib.rs", "pub fn ok() -> bool { true }\n#[cfg(test)]\nmod tests { #[test] fn works() { assert!(super::ok()); } }\n"),
    ]);
    assert_eq!(inline_rust_tests.get("tests-exist"), Some(&State::Checked));

    let secretary = run_tree(&[(
        "src/config.ts",
        "export const name = process.env.NEXT_PUBLIC_SECRETARY_NAME;\n",
    )]);
    assert_eq!(
        secretary.get("no-client-exposed-secrets"),
        Some(&State::Checked)
    );

    let push_only = run_tree(&[
        ("index.html", "<h1>Site</h1>"),
        (
            ".github/workflows/deploy.yml",
            "on: [push]\njobs:\n  deploy:\n    steps:\n      - run: vercel deploy\n",
        ),
    ]);
    assert_eq!(push_only.get("preview-deployments"), Some(&State::Failing));

    let plain_error_ts = run_tree(&[
        ("app/layout.tsx", "export default function L(){return <html lang=\"en\"><body/></html>;}"),
        ("src/lib/error.ts", "export class AppError extends Error {}\n"),
    ]);
    assert_eq!(plain_error_ts.get("error-page"), Some(&State::Failing));

    let rails_ssr = run_tree(&[
        ("Gemfile", "gem 'rails'\n"),
        ("app/views/layouts/application.html.erb", "<html></html>"),
        ("config/routes.rb", "Rails.application.routes.draw do\nend\n"),
    ]);
    assert_eq!(rails_ssr.get("openapi-spec"), None);
}

#[test]
fn large_500kb_tsx_file_scans_quickly_without_regex_or_tag_blowup() {
    let mut big = String::with_capacity(512 * 1024);
    big.push_str("export const metadata = { other: 1 };\n");
    for _ in 0..6_500 {
        big.push_str("<div className=\"p-4\"><span data-x=\"metadata\">hello world</span></div>\n");
    }
    big.push_str("<img src=\"/ok.png\" alt=\"ok\" /><label><input name=\"q\" /></label>\n");
    let start = std::time::Instant::now();
    let items = run_tree(&[("app/page.tsx", &big)]);
    let elapsed = start.elapsed();
    assert!(
        elapsed.as_millis() < 2_000,
        "500KB TSX scan took {}ms (expected linear-time < 2000ms)",
        elapsed.as_millis()
    );
    assert_eq!(items.get("image-alt-text"), Some(&State::Checked));
    assert_eq!(items.get("form-inputs-labelled"), Some(&State::Checked));
}

#[test]
fn subfolder_scan_inherits_repo_root_configs_from_top_source() {
    use impeccable_foundations_scan::{scan, Source, Tracked};
    use std::collections::BTreeMap;

    struct MemSource {
        files: BTreeMap<String, Vec<u8>>,
        parent: Option<BTreeMap<String, Vec<u8>>>,
    }
    impl Source for MemSource {
        fn files(&self) -> (Vec<String>, bool) {
            (self.files.keys().cloned().collect(), false)
        }
        fn read(&self, path: &str) -> Option<Vec<u8>> {
            self.files.get(path).cloned()
        }
        fn read_whole(&self, path: &str, _limit: u64) -> Option<Vec<u8>> {
            self.files.get(path).cloned()
        }
        fn tracked(&self) -> Tracked {
            Tracked::Unscanned
        }
        fn unread_stylesheet(&self, _page: &str, _doc: &impeccable_html::dom::StaticDocument) -> bool {
            false
        }
        fn top(&self) -> Option<Box<dyn Source + '_>> {
            self.parent.as_ref().map(|p| {
                Box::new(MemSource {
                    files: p.clone(),
                    parent: None,
                }) as Box<dyn Source>
            })
        }
    }

    let parent: BTreeMap<String, Vec<u8>> = [
        ("CODEOWNERS", "* @team\n"),
        ("LICENSE", "MIT\n"),
        ("package-lock.json", "{}\n"),
        (".nvmrc", "22\n"),
        (".eslintrc.json", "{}\n"),
        (".prettierrc", "{}\n"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))
    .collect();
    let sub: BTreeMap<String, Vec<u8>> = [
        ("package.json", r#"{"name":"web","dependencies":{"next":"15.0.0"}}"#),
        ("app/page.tsx", "export default function P(){return <main/>;}"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))
    .collect();

    let report = scan(&MemSource {
        files: sub,
        parent: Some(parent),
    });
    for sig in [
        "codeowners",
        "license-present",
        "lockfile-committed",
        "runtime-version-pinned",
        "linter-configured",
        "formatter-configured",
    ] {
        assert_eq!(
            report.items.get(sig),
            Some(&State::Checked),
            "subfolder scan should inherit {sig} from top_config"
        );
    }
}

#[test]
fn ecosystem_coverage_for_changelog_linters_formatters_and_runtime_pins() {
    // status-or-changelog: changesets, release-drafter, RELEASES.md, release-please workflow.
    let changesets = run_tree(&[(".changeset/config.json", r#"{"baseBranch":"main"}"#)]);
    assert_eq!(changesets.get("status-or-changelog"), Some(&State::Checked));

    let release_drafter = run_tree(&[(".github/release-drafter.yml", "template: $CHANGES\n")]);
    assert_eq!(release_drafter.get("status-or-changelog"), Some(&State::Checked));

    let releases_md = run_tree(&[("RELEASES.md", "# Releases\n## v1.0.0\n")]);
    assert_eq!(releases_md.get("status-or-changelog"), Some(&State::Checked));

    let release_wf = run_tree(&[(
        ".github/workflows/release.yml",
        "on: [push]\njobs:\n  release:\n    steps:\n      - uses: googleapis/release-please-action@v4\n",
    )]);
    assert_eq!(release_wf.get("status-or-changelog"), Some(&State::Checked));

    // linter-configured: stylelint, detekt, golangci-lint-action, composer phpstan.
    let stylelint = run_tree(&[(".stylelintrc.json", "{}\n"), ("src/a.css", "a{}\n")]);
    assert_eq!(stylelint.get("linter-configured"), Some(&State::Checked));

    let kotlin_detekt = run_tree(&[(
        "build.gradle.kts",
        "plugins { id(\"io.gitlab.arturbosch.detekt\") }\nkotlin { jvmToolchain(21) }\n",
    )]);
    assert_eq!(kotlin_detekt.get("linter-configured"), Some(&State::Checked));
    assert_eq!(kotlin_detekt.get("runtime-version-pinned"), Some(&State::Checked));

    let go_action = run_tree(&[
        ("go.mod", "module example.com/app\n\ngo 1.23\n"),
        (
            ".github/workflows/ci.yml",
            "on: [push]\njobs:\n  lint:\n    steps:\n      - uses: golangci/golangci-lint-action@v6\n",
        ),
    ]);
    assert_eq!(go_action.get("linter-configured"), Some(&State::Checked));

    let laravel = run_tree(&[(
        "composer.json",
        r#"{"require":{"php":"^8.3","laravel/framework":"^11.0"},"require-dev":{"laravel/pint":"^1.0","larastan/larastan":"^2.0"}}"#,
    )]);
    assert_eq!(laravel.get("linter-configured"), Some(&State::Checked));
    assert_eq!(laravel.get("formatter-configured"), Some(&State::Checked));
    assert_eq!(laravel.get("runtime-version-pinned"), Some(&State::Checked));

    // runtime-version-pinned: Poetry pyproject, Swift Package.swift, Maven pom.xml.
    let poetry = run_tree(&[(
        "pyproject.toml",
        "[tool.poetry.dependencies]\npython = \"^3.12\"\n",
    )]);
    assert_eq!(poetry.get("runtime-version-pinned"), Some(&State::Checked));

    let swift = run_tree(&[(
        "Package.swift",
        "// swift-tools-version:5.9\nimport PackageDescription\n",
    )]);
    assert_eq!(swift.get("runtime-version-pinned"), Some(&State::Checked));

    let maven = run_tree(&[(
        "pom.xml",
        "<project><properties><java.version>21</java.version></properties></project>",
    )]);
    assert_eq!(maven.get("runtime-version-pinned"), Some(&State::Checked));
}

#[test]
fn ecosystem_coverage_for_csp_sitemap_health_and_readme_runs() {
    // csp-header: SvelteKit config, Django settings, Spring Security.
    let svelte_csp = run_tree(&[
        ("package.json", r#"{"dependencies":{"@sveltejs/kit":"2.0.0"}}"#),
        ("svelte.config.js", "export default { kit: { csp: { mode: 'auto' } } };\n"),
    ]);
    assert_eq!(svelte_csp.get("csp-header"), Some(&State::Checked));

    let django_csp = run_tree(&[
        ("requirements.txt", "django==5.1\n"),
        ("templates/base.html", "<html><body>hi</body></html>"),
        ("app/settings.py", "CSP_DEFAULT_SRC = (\"'self'\",)\n"),
    ]);
    assert_eq!(django_csp.get("csp-header"), Some(&State::Checked));

    // sitemap: SvelteKit +server route, Eleventy plugin, Django sitemaps, and auth-app exclusion.
    let svelte_sitemap = run_tree(&[
        ("package.json", r#"{"dependencies":{"@sveltejs/kit":"2.0.0"}}"#),
        ("src/routes/sitemap.xml/+server.ts", "export function GET() { return new Response(''); }\n"),
    ]);
    assert_eq!(svelte_sitemap.get("sitemap"), Some(&State::Checked));

    let eleventy_sitemap = run_tree(&[(
        "package.json",
        r#"{"devDependencies":{"@11ty/eleventy":"3.0.0","@quasibit/eleventy-plugin-sitemap":"2.0.0"}}"#,
    )]);
    assert_eq!(eleventy_sitemap.get("sitemap"), Some(&State::Checked));

    let auth_saas = run_tree(&[
        ("package.json", r#"{"dependencies":{"next":"15.0.0","next-auth":"5.0.0"}}"#),
        ("app/page.tsx", "export default function P(){return <main/>;}"),
    ]);
    assert_eq!(auth_saas.get("sitemap"), None);

    // health-endpoint: Laravel 11 bootstrap, Spring Boot Actuator, SvelteKit route.
    let laravel_health = run_tree(&[
        ("composer.json", r#"{"require":{"laravel/framework":"^11.0"}}"#),
        ("bootstrap/app.php", "<?php\nApplication::configure()->withRouting(web: __DIR__.'/../routes/web.php', health: '/up');\n"),
    ]);
    assert_eq!(laravel_health.get("health-endpoint"), Some(&State::Checked));

    let spring_health = run_tree(&[(
        "pom.xml",
        "<project><dependencies><dependency><artifactId>spring-boot-starter-actuator</artifactId></dependency></dependencies></project>",
    )]);
    assert_eq!(spring_health.get("health-endpoint"), Some(&State::Checked));

    // Rails 7.1+ default health route (`#show` sits after `#` which comment stripping would cut).
    let rails_up = run_tree(&[
        ("Gemfile", "gem 'rails'\n"),
        (
            "config/routes.rb",
            "Rails.application.routes.draw do\n  get \"up\" => \"rails/health#show\", as: :rails_health_check\nend\n",
        ),
    ]);
    assert_eq!(rails_up.get("health-endpoint"), Some(&State::Checked));

    // readme-runs: compound shell commands, Gradle, Laravel, Swift, and delegated setup doc.
    let compound = run_tree(&[
        ("package.json", r#"{"scripts":{"dev":"vite"}}"#),
        ("README.md", "# App\n```sh\ncd web && npm install && npm run dev\n```\n"),
    ]);
    assert_eq!(compound.get("readme-runs"), Some(&State::Checked));

    // Scaffold-only README (`pnpm create ...` without local install/run) should fail.
    let scaffold_only = run_tree(&[
        ("package.json", r#"{"scripts":{"dev":"next dev"}}"#),
        ("README.md", "# Starter\n```sh\npnpm create next-app my-app\n```\n"),
    ]);
    assert_eq!(scaffold_only.get("readme-runs"), Some(&State::Failing));

    let gradle_app = run_tree(&[
        ("build.gradle.kts", "plugins { kotlin(\"jvm\") }\n"),
        ("README.md", "# Service\n```sh\n./gradlew bootRun\n```\n"),
    ]);
    assert_eq!(gradle_app.get("readme-runs"), Some(&State::Checked));

    let laravel_app = run_tree(&[
        ("composer.json", r#"{"require":{"laravel/framework":"^11.0"}}"#),
        ("README.md", "# App\n```sh\ncomposer install\nphp artisan serve\n```\n"),
    ]);
    assert_eq!(laravel_app.get("readme-runs"), Some(&State::Checked));

    let delegated = run_tree(&[
        ("package.json", r#"{"name":"app"}"#),
        ("README.md", "# App\nSee [CONTRIBUTING.md](CONTRIBUTING.md) for local setup.\n"),
        ("CONTRIBUTING.md", "# Dev\nRun npm install && npm run dev.\n"),
    ]);
    assert_eq!(delegated.get("readme-runs"), None);
}

#[test]
fn multi_ecosystem_fixes_for_html_lang_dark_mode_lockfile_migrations_and_frameworks() {
    // html-lang: ERB/Blade arrows inside `<html ...>` and Nuxt `htmlAttrs.lang`.
    let blade_lang = run_tree(&[
        ("composer.json", r#"{"require":{"laravel/framework":"^11.0"}}"#),
        (
            "resources/views/layouts/app.blade.php",
            "<!doctype html>\n<html class=\"h-full\" lang=\"{{ str_replace('_', '-', app()->getLocale()) }}\">\n<head></head></html>",
        ),
    ]);
    assert_eq!(blade_lang.get("html-lang"), Some(&State::Checked));

    let erb_lang = run_tree(&[
        ("Gemfile", "gem 'rails'\n"),
        (
            "app/views/layouts/shared/_htmldoc.html.erb",
            "<!doctype html>\n<html <%= tag.attributes(data: { theme: 'light' }) %> lang=\"en\">\n<head></head></html>",
        ),
    ]);
    assert_eq!(erb_lang.get("html-lang"), Some(&State::Checked));

    let nuxt_lang = run_tree(&[
        ("package.json", r#"{"dependencies":{"nuxt":"3.14.0"}}"#),
        ("nuxt.config.ts", "export default defineNuxtConfig({ app: { head: { htmlAttrs: { lang: 'en' } } } });\n"),
    ]);
    assert_eq!(nuxt_lang.get("html-lang"), Some(&State::Checked));

    // A `lang=` attribute on a later child tag must not satisfy `<html ...>`.
    let child_lang_only = run_tree(&[(
        "index.html",
        "<!doctype html>\n<html><body><code lang=\"en\">hi</code></body></html>",
    )]);
    assert_eq!(child_lang_only.get("html-lang"), Some(&State::Failing));

    // Nested static helper pages under `public/<subdir>/index.html` and secondary dev layouts
    // inside `layouts/` must not override a valid root layout's `lang`.
    let nested_public_and_dev_layout = run_tree(&[
        ("package.json", r#"{"dependencies":{"astro":"5.0.0"}}"#),
        ("src/layouts/Layout.astro", "<!doctype html><html lang={lang}><body><slot /></body></html>"),
        ("public/cms/index.html", "<!doctype html><html><body>CMS</body></html>"),
    ]);
    assert_eq!(nested_public_and_dev_layout.get("html-lang"), Some(&State::Checked));

    // dark-mode-respected: unmounted next-themes or stock tailwind darkMode fails; mounted ThemeProvider passes.
    let unmounted_dark = run_tree(&[
        ("package.json", r#"{"dependencies":{"next":"15.0.0","next-themes":"0.4.0"}}"#),
        ("tailwind.config.js", "module.exports = { darkMode: 'class', content: [] };\n"),
        ("app/page.tsx", "export default function P(){return <main className=\"bg-white\">Hi</main>;}"),
    ]);
    assert_eq!(unmounted_dark.get("dark-mode-respected"), Some(&State::Failing));

    let mounted_dark = run_tree(&[
        ("package.json", r#"{"dependencies":{"next":"15.0.0","next-themes":"0.4.0"}}"#),
        ("app/layout.tsx", "import { ThemeProvider } from 'next-themes';\nexport default function L({children}){return <ThemeProvider>{children}</ThemeProvider>;}"),
    ]);
    assert_eq!(mounted_dark.get("dark-mode-respected"), Some(&State::Checked));

    // lockfile-committed: Maven/Gradle and Swift library packages do not false-fail.
    let maven = run_tree(&[("pom.xml", "<project><modelVersion>4.0.0</modelVersion></project>")]);
    assert_eq!(maven.get("lockfile-committed"), None);

    let swift_lib = run_tree(&[
        ("Package.swift", "// swift-tools-version:5.9\nimport PackageDescription\n"),
        ("Sources/MyLib/Lib.swift", "public struct Lib {}\n"),
    ]);
    assert_eq!(swift_lib.get("lockfile-committed"), None);

    // reversible-migrations: copied Rails gem/engine migrations (`*.engine.rb`) are excluded.
    let rails_migrations = run_tree(&[
        ("Gemfile", "gem 'rails'\n"),
        ("db/migrate/20250101000001_create_users.rb", "class CreateUsers < ActiveRecord::Migration[7.1]\n  def change\n    create_table :users\n  end\nend\n"),
        ("db/migrate/20250101000002_engine_setup.active_storage.rb", "class EngineSetup < ActiveRecord::Migration[7.1]\n  def up\n    execute 'SELECT 1'\n  end\nend\n"),
    ]);
    assert_eq!(rails_migrations.get("reversible-migrations"), Some(&State::Checked));

    // error-page, not-found-page, rate-limiting, legal-pages, account-deletion, robots-txt across Laravel/Django/Eleventy/Go.
    let laravel = run_tree(&[
        ("composer.json", r#"{"require":{"laravel/framework":"^11.0","laravel/jetstream":"^5.0"}}"#),
        ("resources/views/layouts/app.blade.php", "<html><body>hi</body></html>"),
        ("resources/views/errors/500.blade.php", "<h1>500</h1>"),
        ("routes/web.php", "<?php\nRoute::get('/privacy', fn() => view('p'));\nRoute::get('/terms', fn() => view('t'));\n"),
        ("app/Providers/AppServiceProvider.php", "<?php\nRateLimiter::for('api', fn() => Limit::perMinute(60));\n"),
        ("app/Http/Controllers/ProfileController.php", "<?php\npublic function destroy(Request $request) { $request->user()->delete(); }\n"),
    ]);
    assert_eq!(laravel.get("error-page"), Some(&State::Checked));
    assert_eq!(laravel.get("rate-limiting"), Some(&State::Checked));
    assert_eq!(laravel.get("auth-library"), Some(&State::Checked));
    assert_eq!(laravel.get("legal-pages"), Some(&State::Checked));
    assert_eq!(laravel.get("account-deletion"), Some(&State::Checked));

    let django = run_tree(&[
        ("requirements.txt", "django==5.1\n"),
        ("templates/404.html", "<h1>Not found</h1>"),
        ("app/settings.py", "REST_FRAMEWORK = {'DEFAULT_THROTTLE_CLASSES': ['rest_framework.throttling.AnonRateThrottle']}\n"),
    ]);
    assert_eq!(django.get("not-found-page"), Some(&State::Checked));
    assert_eq!(django.get("rate-limiting"), Some(&State::Checked));

    let eleventy = run_tree(&[
        ("package.json", r#"{"devDependencies":{"@11ty/eleventy":"3.0.0"}}"#),
        ("eleventy.config.mjs", "export default function() {}\n"),
        ("src/index.njk", "<!doctype html><html lang=\"en\"><body>Hi</body></html>"),
        ("src/404.njk", "<h1>404</h1>"),
    ]);
    assert_eq!(eleventy.get("error-page"), None);
    assert_eq!(eleventy.get("not-found-page"), Some(&State::Checked));
}
