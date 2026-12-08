//! `impeccable foundations --json` on small projects built in temp dirs:
//! each check's pass and fail, and what an empty folder reports.
use serde_json::Value;
use std::path::Path;
use std::process::{Command, Stdio};

fn foundations(dir: &Path) -> Value {
    // Nothing answers here: the registry's items stay unsettled.
    foundations_with(dir, "http://127.0.0.1:9")
}

fn foundations_with(dir: &Path, registry: &str) -> Value {
    let home = dir.parent().unwrap().join(format!(
        "{}-home",
        dir.file_name().unwrap().to_string_lossy()
    ));
    std::fs::create_dir_all(&home).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_impeccable"))
        .args(["foundations", "--json"])
        .current_dir(dir)
        .env_clear()
        .envs(
            ["PATH", "SystemRoot", "TEMP", "TMP"]
                .iter()
                .filter_map(|k| std::env::var(k).ok().map(|v| (*k, v))),
        )
        .env("IMPECCABLE_HOME", &home)
        .env("HOME", &home)
        .env("CI", "1")
        .env("IMPECCABLE_NPM_REGISTRY", registry)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&home);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.email=t@example.com", "-c", "user.name=t"])
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

const NESTED_CARDS: &str = include_str!("../../../tests/fixtures/antipatterns/nested-cards.html");
const WORKFLOW_TESTS: &str = "on:\n  pull_request:\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - run: npm ci\n      - run: npm test\n";
const WORKFLOW_BUILD: &str =
    "on: [push]\njobs:\n  build:\n    steps:\n      - run: npm run build\n";
const REACT: &str = r#"{"dependencies":{"react":"19.0.0"},"scripts":{"dev":"vite"}}"#;
const NEXT: &str = r#"{"dependencies":{"next":"15.0.0","react":"19.0.0"}}"#;
const SVELTEKIT: &str = r#"{"devDependencies":{"@sveltejs/kit":"2.0.0"}}"#;

#[test]
fn each_check_passes_and_fails_on_its_own_evidence() {
    // Catches: a check that misses its pass evidence, passes without it, or
    // claims an item it can't judge (an unknown framework, a non-web project).
    let stripe = format!("sk_{}_{}", "live", "4eC39HqLyjWDarjtT1zdp7dcAbCdEf12");
    let pem_body = "MIIEpAIBAAKCAQEA3Tz2mr7SZiAMfQyuvBjM9Oi4eFkE1JZhqrJr7Lw0xQ9vQb8Z\n".repeat(3);
    let github = format!("ghp_{}", "R8x2Kq9LmZ4vT7wN1pB6sD3fH5jY0cE2gA8u");
    let google = format!("AI{}{}", "za", "R8x2Kq9LmZ4vT7wN1pB6sD3fH5jY0cE2gA8");
    let big: String = (0..1_200)
        .map(|i| format!("export const v{i} = {i};\n"))
        .collect();
    let many_hex: String = (0..25)
        .map(|i| format!(".c{i} {{ color: #{:06x}; }}\n", i * 4097))
        .collect();
    #[rustfmt::skip]
    let cases: Vec<(&str, Vec<(&str, String)>, bool, &str, Option<&str>)> = vec![
        ("review 1 pnpm -r test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: pnpm -r test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 pnpm --filter web test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: pnpm --filter web test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 yarn workspaces foreach -A run test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: yarn workspaces foreach -A run test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 node --test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: node --test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 make test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: make test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 make check", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: make check\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 just test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: just test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 turbo run test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: turbo run test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 nx test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: nx test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 nx run-many -t test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: nx run-many -t test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 deno test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: deno test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 tox", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: tox\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 nox", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: nox\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 mvn test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: mvn test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 mvn verify", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: mvn verify\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 gradle test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: gradle test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 gradle check", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: gradle check\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 dotnet test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: dotnet test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 swift test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: swift test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 mix test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: mix test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 phpunit", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: phpunit\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 rspec", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: rspec\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 bundle exec rake test", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: bundle exec rake test\n".into())], false, "ci-runs-tests", Some("checked")),
        ("review 1 unknown command", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: ./scripts/verify\n".into())], false, "ci-runs-tests", None),
        ("review 1 setup only", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - uses: actions/checkout@v4\n      - uses: actions/setup-node@v4\n".into())], false, "ci-runs-tests", Some("failing")),
        ("review 2 public/icons", vec![("index.html", "<h1>Site</h1>".into()), ("public/icons/favicon.svg", "x".into()), ("public/icons/icon-192.png", "x".into())], false, "app-icons", Some("checked")),
        ("review 2 static/icons", vec![("index.html", "<h1>Site</h1>".into()), ("static/icons/favicon.svg", "x".into()), ("static/icons/icon-192.png", "x".into())], false, "app-icons", Some("checked")),
        ("review 2 public/images", vec![("index.html", "<h1>Site</h1>".into()), ("public/images/favicon.svg", "x".into()), ("public/images/icon-192.png", "x".into())], false, "app-icons", Some("checked")),
        ("review 2 linked icons anywhere", vec![("index.html", "<link rel=\"icon\" href=\"/brand/tab.svg\"><link rel=\"apple-touch-icon\" href=\"/brand/touch.png\">".into()), ("brand/tab.svg", "x".into()), ("brand/touch.png", "x".into())], false, "app-icons", Some("checked")),
        ("review 2 manifest anywhere", vec![("index.html", "<link rel=\"icon\" href=\"/brand/tab.svg\"><link rel=\"manifest\" href=\"/brand/app.webmanifest\">".into()), ("brand/tab.svg", "x".into()), ("brand/app.webmanifest", "{\"icons\":[{\"src\":\"touch.png\",\"sizes\":\"192x192\"}]}".into()), ("brand/touch.png", "x".into())], false, "app-icons", Some("checked")),
        ("review 3 nuxt", vec![("index.html", "<h1>Site</h1>".into()), ("src/App.vue", "useSeoMeta({ ogImage: '/og.png' })".into())], false, "social-previews", Some("checked")),
        ("review 3 nuxt head", vec![("index.html", "<h1>Site</h1>".into()), ("src/App.vue", "useHead({ meta: [{ property: 'og:image', content: '/og.png' }] })".into())], false, "social-previews", Some("checked")),
        ("review 3 svelte", vec![("index.html", "<h1>Site</h1>".into()), ("src/App.svelte", "<svelte:head><meta property=\"og:image\" content=\"/og.png\"></svelte:head>".into())], false, "social-previews", Some("checked")),
        ("review 3 astro", vec![("index.html", "<h1>Site</h1>".into()), ("src/Layout.astro", "<meta property=\"og:image\" content=\"/og.png\">".into())], false, "social-previews", Some("checked")),
        ("review 3 next", vec![("index.html", "<h1>Site</h1>".into()), ("src/page.tsx", "export function generateMetadata() { return { openGraph: { images: ['/og.png'] } }; }".into())], false, "social-previews", Some("checked")),
        ("review 4 entities", vec![("src/App.tsx", "<p>&#039; &#160;</p>\n".repeat(25))], false, "design-tokens", None),
        ("review 5 npm", vec![("package.json", "{\"main\":\"index.js\"}".into())], false, "infrastructure-as-code", None),
        ("review 5 crate", vec![("Cargo.toml", "[package]\nname=\"lib\"\n".into())], false, "infrastructure-as-code", None),
        ("review 5 gem", vec![("x.gemspec", "Gem::Specification.new {}".into())], false, "infrastructure-as-code", None),
        ("review 5 pypi", vec![("pyproject.toml", "[project]\nname=\"lib\"\n".into())], false, "infrastructure-as-code", None),
        ("review 6 card only", vec![("index.html", "<meta name=\"twitter:card\" content=\"summary_large_image\">".into())], false, "social-previews", Some("failing")),
        ("review 6 comments", vec![("index.html", "<!-- <meta property=\"og:image\" content=\"/og.png\"> -->".into()), ("src/meta.ts", "/* openGraph: { images: ['/og.png'] } */\n// og:image\n".into())], false, "social-previews", Some("failing")),
        ("review 7 commented guard", vec![("src/App.tsx", "// prefers-reduced-motion\n/* prefers-reduced-motion */\nexport const A = () => <div className=\"animate-spin\"/>;".into())], false, "reduced-motion", Some("failing")),
        ("review 7 waapi", vec![("src/App.svelte", "element.animate([{opacity:0}, {opacity:1}]);".into())], false, "reduced-motion", Some("failing")),
        ("review 7 svelte in", vec![("src/App.svelte", "<div in:fly/>".into())], false, "reduced-motion", Some("failing")),
        ("review 7 svelte out", vec![("src/App.svelte", "<div out:fade/>".into())], false, "reduced-motion", Some("failing")),
        ("review 7 svelte transition", vec![("src/App.svelte", "<div transition:slide/>".into())], false, "reduced-motion", Some("failing")),
        ("review 7 motion", vec![("src/App.svelte", "<motion.div animate={{x:10}}/>".into())], false, "reduced-motion", Some("failing")),
        ("review 7 tailwind", vec![("src/App.svelte", "<div class=\"animate-wiggle\"/>".into())], false, "reduced-motion", Some("failing")),
        ("review 8 third party", vec![("a.css", ":root { --swiper-color:#123; --tw-color:#456; --bs-color:#789; --mdc-color:#abc; }".into())], false, "design-tokens", None),
        ("review 8 project colours", vec![("a.css", ":root { --brand:#123; --surface:#456; --ink:#789; }\na { color: var(--ink); background: var(--surface); }\n".into())], false, "design-tokens", Some("checked")),
        ("review 9 commented step", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - uses: actions/checkout@v4\n      # - run: npm test\n".into())], false, "ci-runs-tests", Some("failing")),
        ("review 10 bootstrap", vec![("package.json", "{}".into()), ("README.md", "Bootstrapped with `npx create-next-app`.".into())], false, "readme-runs", Some("failing")),
        ("review 10 prose", vec![("README.md", "Please npm install then npm run dev.".into()), ("package.json", "{\"scripts\":{\"dev\":\"vite\"}}".into())], false, "readme-runs", Some("failing")),
        ("review 10 spans", vec![("README.md", "Install with `npm install`, then `npm run dev`.".into()), ("package.json", "{\"scripts\":{\"dev\":\"vite\"}}".into())], false, "readme-runs", Some("checked")),
        ("review 11 source icon", vec![("index.html", "<h1>Site</h1>".into()), ("src/Icon.tsx", "export const Icon = () => <svg/>;".into()), ("public/apple-touch-icon.png", "x".into())], false, "app-icons", Some("failing")),
        ("linked public URL images", vec![("index.html", "<link rel='icon' href='/brand/tab.svg'><link rel='apple-touch-icon' href='/brand/home.png'>".into()), ("public/brand/tab.svg", "x".into()), ("public/brand/home.png", "x".into())], false, "app-icons", Some("checked")),
        ("readme npx runner", vec![("package.json", "{}".into()), ("README.md", "Run `npx vite`.".into())], false, "readme-runs", Some("checked")),
        ("CI echo is not tests", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  test:\n    steps:\n      - run: echo npm test\n".into())], false, "ci-runs-tests", Some("failing")),
        ("CI recognised non-test steps", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  ci:\n    steps:\n      - run: npm ci\n      - run: npm run build\n      - run: npm run lint\n      - run: npm run format\n      - run: npm run typecheck\n      - run: npm run deploy\n      - run: echo done\n".into())], false, "ci-runs-tests", Some("failing")),
        ("CI unknown script among known commands", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  ci:\n    steps:\n      - run: npm ci\n      - run: ./scripts/ci.sh\n      - run: npm run build\n".into())], false, "ci-runs-tests", None),
        ("CI unknown make task", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  ci:\n    steps:\n      - run: make ci\n".into())], false, "ci-runs-tests", None),
        ("CI unknown task runner", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  ci:\n    steps:\n      - run: task all\n".into())], false, "ci-runs-tests", None),
        ("CI unknown binary", vec![(".github/workflows/ci.yml", "on: [push]\njobs:\n  ci:\n    steps:\n      - run: custom-ci\n".into())], false, "ci-runs-tests", None),
        ("project colour defined and used", vec![("a.css", ":root { --brand:#123; } a { color:var(--brand); }".into())], false, "design-tokens", Some("checked")),
        ("project colour unused", vec![("a.css", ":root { --brand:#123; }".into())], false, "design-tokens", None),
        ("third-party colours used", vec![("a.css", ":root { --swiper-color:#123; --tw-color:#456; --bs-color:#789; --mdc-color:#abc; } a { color:var(--swiper-color); background:var(--tw-color); border-color:var(--bs-color); outline-color:var(--mdc-color); }".into())], false, "design-tokens", None),
        ("project colour used in another file", vec![("a.css", ":root { --brand:#123; }".into()), ("b.css", "a { color:var( --brand , #fff); }".into())], false, "design-tokens", Some("checked")),
        ("project colour used only in comment", vec![("a.css", ":root { --brand:#123; } /* color:var(--brand); */".into())], false, "design-tokens", None),
        ("A Firebase web config", vec![("src/firebase.ts", format!(r#"const firebaseConfig = {{ apiKey: "{google}", authDomain: "x.firebaseapp.com", messagingSenderId: "123" }};"#))], true, "secrets-out-of-repo", Some("checked")),
        ("A Firebase marker authDomain", vec![("src/firebase.ts", format!("authDomain {google}"))], true, "secrets-out-of-repo", Some("checked")),
        ("A Firebase marker firebaseapp.com", vec![("src/firebase.ts", format!("firebaseapp.com {google}"))], true, "secrets-out-of-repo", Some("checked")),
        ("A Firebase marker messagingSenderId", vec![("src/firebase.ts", format!("messagingSenderId {google}"))], true, "secrets-out-of-repo", Some("checked")),
        ("A Google key without Firebase", vec![("src/maps.ts", format!(r#"const key = "{google}";"#))], true, "secrets-out-of-repo", Some("failing")),
        ("A android/google-services.json", vec![("android/google-services.json", google.clone())], true, "secrets-out-of-repo", Some("checked")),
        ("A ios/GoogleService-Info.plist", vec![("ios/GoogleService-Info.plist", google.clone())], true, "secrets-out-of-repo", Some("checked")),
        ("A Firebase with other secret", vec![("src/firebase.ts", format!("authDomain {google} {stripe}"))], true, "secrets-out-of-repo", Some("failing")),
        ("B keycloak", vec![(".env", "KEYCLOAK_URL=http://localhost:8080\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B keyboard", vec![(".env", "KEYBOARD=us\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B braced reference", vec![(".env", "STRIPE_KEY=${STRIPE_KEY}\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B reference", vec![(".env", "STRIPE_KEY=$STRIPE_KEY\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B your hyphen", vec![(".env", "API_KEY=your-api-key-here\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B changeme", vec![(".env", "SECRET_KEY=changeme\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B public DSN", vec![(".env", "SENTRY_DSN=https://abc@o1.ingest.sentry.io/42\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B secret URL without password", vec![(".env", "API_KEY=https://example.com\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B change-me", vec![(".env", "API_KEY=change-me\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B your underscore", vec![(".env", "API_KEY=your_key\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B xxx", vec![(".env", "API_KEY=xxxx\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B angle", vec![(".env", "API_KEY=<insert-key>\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B example", vec![(".env", "API_KEY=example\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B placeholder", vec![(".env", "API_KEY=placeholder\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B todo", vec![(".env", "API_KEY=todo\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B dummy", vec![(".env", "API_KEY=dummy\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B test", vec![(".env", "API_KEY=test\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("B real value", vec![(".env", "STRIPE_KEY=4eC39HqLyjWDarjtT1zdp7dc\n".into())], true, "secrets-out-of-repo", Some("failing")),
        ("B URL password", vec![(".env", "SENTRY_DSN=https://user:secret@localhost/42\n".into())], true, "secrets-out-of-repo", Some("failing")),
        ("C Flask API app-icons", vec![("requirements.txt", "flask\n".into()), ("app/__init__.py", "from flask import Flask\napp = Flask(__name__)\n".into())], false, "app-icons", None),
        ("C Flask API social-previews", vec![("requirements.txt", "flask\n".into()), ("app/__init__.py", "from flask import Flask\napp = Flask(__name__)\n".into())], false, "social-previews", None),
        ("C Flask API legal-pages", vec![("requirements.txt", "flask\n".into()), ("app/__init__.py", "from flask import Flask\napp = Flask(__name__)\n".into())], false, "legal-pages", None),
        ("C Flask API error-tracking", vec![("requirements.txt", "flask\n".into()), ("app/__init__.py", "from flask import Flask\napp = Flask(__name__)\n".into())], false, "error-tracking", None),
        ("C Flask API not-found-page", vec![("requirements.txt", "flask\n".into()), ("app/__init__.py", "from flask import Flask\napp = Flask(__name__)\n".into())], false, "not-found-page", None),
        ("C Flask templates app-icons", vec![("requirements.txt", "flask\n".into()), ("app/__init__.py", "from flask import Flask\napp = Flask(__name__)\n".into()), ("templates/index.html", "<h1>Site</h1>".into())], false, "app-icons", Some("failing")),
        ("C Flask templates social-previews", vec![("requirements.txt", "flask\n".into()), ("app/__init__.py", "from flask import Flask\napp = Flask(__name__)\n".into()), ("templates/index.html", "<h1>Site</h1>".into())], false, "social-previews", Some("failing")),
        ("C Flask templates legal-pages", vec![("requirements.txt", "flask\n".into()), ("app/__init__.py", "from flask import Flask\napp = Flask(__name__)\n".into()), ("templates/index.html", "<h1>Site</h1>".into())], false, "legal-pages", Some("failing")),
        ("C Flask templates error-tracking", vec![("requirements.txt", "flask\n".into()), ("app/__init__.py", "from flask import Flask\napp = Flask(__name__)\n".into()), ("templates/index.html", "<h1>Site</h1>".into())], false, "error-tracking", Some("failing")),
        ("C Flask templates not-found-page", vec![("requirements.txt", "flask\n".into()), ("app/__init__.py", "from flask import Flask\napp = Flask(__name__)\n".into()), ("templates/index.html", "<h1>Site</h1>".into())], false, "not-found-page", None),
        ("C Rails api_only app-icons", vec![("Gemfile", "gem 'rails'\n".into()), ("app/controllers/api.rb", "class ApiController; end\n".into()), ("config/application.rb", "config.api_only = true\n".into()), ("app/views/home/index.html.erb", "<h1>Site</h1>".into())], false, "app-icons", None),
        ("C Rails api_only social-previews", vec![("Gemfile", "gem 'rails'\n".into()), ("app/controllers/api.rb", "class ApiController; end\n".into()), ("config/application.rb", "config.api_only = true\n".into()), ("app/views/home/index.html.erb", "<h1>Site</h1>".into())], false, "social-previews", None),
        ("C Rails api_only legal-pages", vec![("Gemfile", "gem 'rails'\n".into()), ("app/controllers/api.rb", "class ApiController; end\n".into()), ("config/application.rb", "config.api_only = true\n".into()), ("app/views/home/index.html.erb", "<h1>Site</h1>".into())], false, "legal-pages", None),
        ("C Rails api_only error-tracking", vec![("Gemfile", "gem 'rails'\n".into()), ("app/controllers/api.rb", "class ApiController; end\n".into()), ("config/application.rb", "config.api_only = true\n".into()), ("app/views/home/index.html.erb", "<h1>Site</h1>".into())], false, "error-tracking", None),
        ("C Rails api_only not-found-page", vec![("Gemfile", "gem 'rails'\n".into()), ("app/controllers/api.rb", "class ApiController; end\n".into()), ("config/application.rb", "config.api_only = true\n".into()), ("app/views/home/index.html.erb", "<h1>Site</h1>".into())], false, "not-found-page", None),
        ("C Rails views app-icons", vec![("Gemfile", "gem 'rails'\n".into()), ("app/controllers/api.rb", "class ApiController; end\n".into()), ("app/views/home/index.html.erb", "<h1>Site</h1>".into())], false, "app-icons", Some("failing")),
        ("C Rails views social-previews", vec![("Gemfile", "gem 'rails'\n".into()), ("app/controllers/api.rb", "class ApiController; end\n".into()), ("app/views/home/index.html.erb", "<h1>Site</h1>".into())], false, "social-previews", Some("failing")),
        ("C Rails views legal-pages", vec![("Gemfile", "gem 'rails'\n".into()), ("app/controllers/api.rb", "class ApiController; end\n".into()), ("app/views/home/index.html.erb", "<h1>Site</h1>".into())], false, "legal-pages", Some("failing")),
        ("C Rails views error-tracking", vec![("Gemfile", "gem 'rails'\n".into()), ("app/controllers/api.rb", "class ApiController; end\n".into()), ("app/views/home/index.html.erb", "<h1>Site</h1>".into())], false, "error-tracking", Some("failing")),
        ("C Rails views not-found-page", vec![("Gemfile", "gem 'rails'\n".into()), ("app/controllers/api.rb", "class ApiController; end\n".into()), ("app/views/home/index.html.erb", "<h1>Site</h1>".into())], false, "not-found-page", Some("failing")),
        ("C FastAPI API app-icons", vec![("requirements.txt", "fastapi\n".into()), ("app/main.py", "from fastapi import FastAPI\n".into())], false, "app-icons", None),
        ("C FastAPI API social-previews", vec![("requirements.txt", "fastapi\n".into()), ("app/main.py", "from fastapi import FastAPI\n".into())], false, "social-previews", None),
        ("C FastAPI API legal-pages", vec![("requirements.txt", "fastapi\n".into()), ("app/main.py", "from fastapi import FastAPI\n".into())], false, "legal-pages", None),
        ("C FastAPI API error-tracking", vec![("requirements.txt", "fastapi\n".into()), ("app/main.py", "from fastapi import FastAPI\n".into())], false, "error-tracking", None),
        ("C FastAPI API not-found-page", vec![("requirements.txt", "fastapi\n".into()), ("app/main.py", "from fastapi import FastAPI\n".into())], false, "not-found-page", None),
        ("C Django API app-icons", vec![("requirements.txt", "django\n".into()), ("app/views.py", "def api(request): pass\n".into())], false, "app-icons", None),
        ("C Django API social-previews", vec![("requirements.txt", "django\n".into()), ("app/views.py", "def api(request): pass\n".into())], false, "social-previews", None),
        ("C Django API legal-pages", vec![("requirements.txt", "django\n".into()), ("app/views.py", "def api(request): pass\n".into())], false, "legal-pages", None),
        ("C Django API error-tracking", vec![("requirements.txt", "django\n".into()), ("app/views.py", "def api(request): pass\n".into())], false, "error-tracking", None),
        ("C Django API not-found-page", vec![("requirements.txt", "django\n".into()), ("app/views.py", "def api(request): pass\n".into())], false, "not-found-page", None),
        ("C Express API app-icons", vec![("package.json", "{\"dependencies\":{\"express\":\"5\"}}".into()), ("app/index.js", "export {};".into())], false, "app-icons", None),
        ("C Express API social-previews", vec![("package.json", "{\"dependencies\":{\"express\":\"5\"}}".into()), ("app/index.js", "export {};".into())], false, "social-previews", None),
        ("C Express API legal-pages", vec![("package.json", "{\"dependencies\":{\"express\":\"5\"}}".into()), ("app/index.js", "export {};".into())], false, "legal-pages", None),
        ("C Express API error-tracking", vec![("package.json", "{\"dependencies\":{\"express\":\"5\"}}".into()), ("app/index.js", "export {};".into())], false, "error-tracking", None),
        ("C Express API not-found-page", vec![("package.json", "{\"dependencies\":{\"express\":\"5\"}}".into()), ("app/index.js", "export {};".into())], false, "not-found-page", None),
        ("D Expo EAS", vec![("package.json", "{\"dependencies\":{\"expo\":\"52\",\"react-native\":\"0.76\"}}".into()), ("eas.json", "{\"build\":{\"production\":{}}}".into())], false, "infrastructure-as-code", Some("checked")),
        ("D Expo no hosting", vec![("package.json", "{\"dependencies\":{\"expo\":\"52\",\"react-native\":\"0.76\"}}".into()), ("app/index.tsx", "export default function App() {}".into())], false, "infrastructure-as-code", Some("failing")),
        ("D React Native no hosting", vec![("package.json", "{\"dependencies\":{\"react-native\":\"0.76\"}}".into()), ("src/App.tsx", "export const App = () => null;".into())], false, "infrastructure-as-code", None),
        ("E notes only ci-runs-tests", vec![("README.md", "# Notes\n".into()), ("notes/ideas.txt", "Ideas\n".into())], false, "ci-runs-tests", None),
        ("E notes only infrastructure-as-code", vec![("README.md", "# Notes\n".into()), ("notes/ideas.txt", "Ideas\n".into())], false, "infrastructure-as-code", None),
        ("E notes only readme-runs", vec![("README.md", "# Notes\n".into()), ("notes/ideas.txt", "Ideas\n".into())], false, "readme-runs", None),
        ("ci pass", vec![("package.json", REACT.into()), (".github/workflows/ci.yml", WORKFLOW_TESTS.into())], false, "ci-runs-tests", Some("checked")),
        ("ci no tests", vec![("package.json", REACT.into()), (".github/workflows/ci.yml", WORKFLOW_BUILD.into())], false, "ci-runs-tests", Some("failing")),
        ("dependabot", vec![("package.json", REACT.into()), (".github/dependabot.yml", "version: 2\n".into())], false, "dependency-scanning", Some("checked")),
        ("no dependabot", vec![("package.json", REACT.into())], false, "dependency-scanning", Some("failing")),
        ("no manifest", vec![("README.md", "# Notes\n".into())], false, "dependency-scanning", None),
        ("icons", vec![("package.json", NEXT.into()), ("app/favicon.ico", "x".into()), ("app/apple-icon.png", "x".into())], false, "app-icons", Some("checked")),
        ("screenshot is no icon", vec![("package.json", NEXT.into()), ("app/favicon.ico", "x".into()), ("public/screenshot-1920x1080.png", "x".into())], false, "app-icons", Some("failing")),
        ("component names are no legal pages", vec![("package.json", NEXT.into()), ("app/page.tsx", "x\n".into()), ("components/PrivacyToggle.tsx", "x\n".into()), ("lib/terms.ts", "x\n".into())], false, "legal-pages", Some("failing")),
        ("nested app is judged in its own folder", vec![("package.json", "{}".into()), ("apps/web/package.json", NEXT.into())], false, "not-found-page", None),
        ("page read by the html engine", vec![("index.html", "<!doctype html><html><body><p>Hello</p></body></html>".into())], false, "readable-contrast", Some("checked")),
        ("component read by regex only", vec![("index.html", "<!doctype html><html><body><div id=root></div></body></html>".into()), ("src/App.tsx", "export const App = () => <p>Hello</p>;\n".into())], false, "readable-contrast", None),
        ("favicon only", vec![("package.json", NEXT.into()), ("app/favicon.ico", "x".into())], false, "app-icons", Some("failing")),
        ("next icon routes drawn in code", vec![("package.json", NEXT.into()), ("app/icon.tsx", "export default function Icon() {}\n".into()), ("app/apple-icon.tsx", "export default function Icon() {}\n".into())], false, "app-icons", Some("checked")),
        ("a sized logo png is a large icon", vec![("package.json", REACT.into()), ("index.html", "<link rel=\"icon\" href=\"data:image/svg+xml,%3Csvg/%3E\"><div id=root></div>\n".into()), ("public/pwa-512x512.png", "x".into())], false, "app-icons", Some("checked")),
        ("an inline favicon alone is no large icon", vec![("package.json", REACT.into()), ("index.html", "<link rel=\"icon\" href=\"data:image/svg+xml,%3Csvg/%3E\"><div id=root></div>\n".into())], false, "app-icons", Some("failing")),
        ("not web", vec![("Cargo.toml", "[package]\nname = \"x\"\n".into()), ("src/main.rs", "fn main() {}\n".into())], false, "app-icons", None),
        ("next 404", vec![("package.json", NEXT.into()), ("app/not-found.tsx", "export default function N() {}\n".into())], false, "not-found-page", Some("checked")),
        ("sveltekit no error page", vec![("package.json", SVELTEKIT.into()), ("src/routes/+page.svelte", "<h1>Hi</h1>\n".into())], false, "not-found-page", Some("failing")),
        ("og image", vec![("index.html", "<meta property=\"og:image\" content=\"/og.png\">\n".into())], false, "social-previews", Some("checked")),
        ("no og image", vec![("index.html", "<title>Hi</title>\n".into())], false, "social-previews", Some("failing")),
        ("legal", vec![("package.json", NEXT.into()), ("app/privacy/page.tsx", "x\n".into()), ("app/terms/page.tsx", "x\n".into())], false, "legal-pages", Some("checked")),
        ("privacy only", vec![("package.json", NEXT.into()), ("app/privacy/page.tsx", "x\n".into())], false, "legal-pages", Some("failing")),
        ("motion guarded", vec![("a.css", "a { transition: color 1s; }\n@media (prefers-reduced-motion: reduce) { a { transition: none; } }\n".into())], false, "reduced-motion", Some("checked")),
        ("tailwind transition unguarded", vec![("package.json", REACT.into()), ("src/Card.tsx", "export const C = () => <div className=\"hover:scale-110 transition-transform\" />;\n".into())], false, "reduced-motion", Some("failing")),
        ("vue views legal pages", vec![("package.json", r#"{"dependencies":{"vue":"3.5.0"}}"#.into()), ("index.html", "<div id=app></div>\n".into()), ("src/views/Privacy.vue", "<template><h1>Privacy</h1></template>\n".into()), ("src/views/Terms.vue", "<template><h1>Terms</h1></template>\n".into())], false, "legal-pages", Some("checked")),
        ("key past the read cap", vec![("src/data.ts", format!("{}export const key = \"{stripe}\";\n", "// padding\n".repeat(60_000)))], true, "secrets-out-of-repo", Some("failing")),
        ("js component read by regex only", vec![("index.html", "<!doctype html><html><body><div id=root></div></body></html>".into()), ("src/App.js", "export const App = () => <p>Hello</p>;\n".into())], false, "readable-contrast", None),
        ("tailwind variant transition unguarded", vec![("package.json", REACT.into()), ("src/Card.tsx", "export const C = () => (\n  <div\n    className=\"p-4\n      hover:transition-transform\"\n  />\n);\n".into())], false, "reduced-motion", Some("failing")),
        ("readme script only in a nested app", vec![("package.json", "{}".into()), ("apps/web/package.json", REACT.into()), ("README.md", "```\nnpm install\nnpm run dev\n```\n".into())], false, "readme-runs", Some("failing")),
        ("the word transition in copy", vec![("package.json", REACT.into()), ("src/About.tsx", "const transition = 1;\nexport const A = () => <p className=\"text-lg\">We help teams transition to new tools.</p>;\n".into())], false, "reduced-motion", Some("checked")),
        ("transition in a shared class string", vec![("package.json", REACT.into()), ("src/Card.tsx", "const card = \"hover:scale-110 transition duration-200\";\nexport const C = () => <div className={cn(card, { [`${x}`]: y })} />;\n".into())], false, "reduced-motion", Some("failing")),
        ("arbitrary variant transition", vec![("package.json", REACT.into()), ("src/Menu.tsx", "export const M = () => <div className=\"data-[state=open]:transition-all\" />;\n".into())], false, "reduced-motion", Some("failing")),
        ("bare transition after a template interpolation", vec![("package.json", REACT.into()), ("src/Tab.tsx", "export const T = ({ x }) => <div className={`p-4 ${x} transition`} disabled />;\n".into())], false, "reduced-motion", Some("failing")),
        ("transition after an @-utility and an interpolation", vec![("package.json", REACT.into()), ("src/Box.tsx", "export const B = ({ x }) => <div className={`@container ${x} transition`} />;\n".into())], false, "reduced-motion", Some("failing")),
        ("a PEM header alone", vec![("src/auth.ts", "// expects -----BEGIN RSA PRIVATE KEY-----\nconst ok = pem.includes('-----BEGIN RSA PRIVATE KEY-----');\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("a PEM key with its body", vec![("deploy/key.pem", format!("-----BEGIN RSA PRIVATE KEY-----\n{}\n-----END RSA PRIVATE KEY-----\n", pem_body))], true, "secrets-out-of-repo", Some("failing")),
        ("placeholder keys in a redaction test", vec![("test/redact.spec.ts", "redact(\"AKIAABCDEFGHIJKLMNOP\");\nredact(\"ghp_abcdefghijklmnopqrstuvwxyz0123456789\");\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("a realistic key in a test file", vec![("test/redact.spec.ts", format!("redact(\"{github}\");\n"))], true, "secrets-out-of-repo", Some("failing")),
        ("public names in a tracked env file", vec![(".env.production", "PUBLIC_POSTHOG_PROJECT_TOKEN=phc_123\nPUBLIC_POSTHOG_HOST=https://eu.posthog.com\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("a password in a tracked env file", vec![(".env.production", "APP_NAME=shop\nDATABASE_PASSWORD=hunter2\n".into())], true, "secrets-out-of-repo", Some("failing")),
        ("a tracked env example", vec![(".env.example", "STRIPE_SECRET_KEY=\nDATABASE_URL=postgres://user:password@localhost/db\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("astro srcDir icons", vec![("package.json", r#"{"devDependencies":{"astro":"5.0.0"}}"#.into()), ("astro.config.mjs", "export default defineConfig({ srcDir: './site', publicDir: './site/public' });\n".into()), ("site/public/favicon.svg", "x".into()), ("site/public/apple-touch-icon.png", "x".into())], false, "app-icons", Some("checked")),
        ("app one folder down", vec![("package.json", "{}".into()), ("web/package.json", NEXT.into()), ("web/next.config.js", "module.exports = {};\n".into()), ("web/app/not-found.tsx", "export default function N() {}\n".into())], false, "not-found-page", Some("checked")),
        ("unrecognised web layout", vec![("package.json", NEXT.into()), ("lib/site.ts", "export {};\n".into())], false, "app-icons", None),
        ("slop markup in components only", vec![("src/App.tsx", NESTED_CARDS.into()), ("src/app.css", ".card { padding: 1rem; }\n".into())], false, "no-generic-ai-patterns", None),
        ("tailwind from a CDN", vec![("index.html", "<!doctype html><html><head><script src=\"https://cdn.tailwindcss.com\"></script></head><body class=\"bg-white\"><p class=\"text-gray-200\">Faint</p></body></html>".into())], false, "readable-contrast", None),
        ("styles from a remote stylesheet", vec![("index.html", "<!doctype html><html><head><link rel=\"stylesheet\" href=\"https://example.com/site.css\"></head><body><p class=\"faint\">Faint</p></body></html>".into())], false, "readable-contrast", None),
        ("styles from an imported remote stylesheet", vec![("index.html", "<!doctype html><html><head><style>@import url(\"https://example.com/site.css\");</style></head><body><p class=\"faint\">Faint</p></body></html>".into())], false, "readable-contrast", None),
        ("a local stylesheet imports a remote one", vec![("index.html", "<!doctype html><html><head><link rel=\"stylesheet\" href=\"site.css\"></head><body><p class=\"faint\">Faint</p></body></html>".into()), ("site.css", "@import 'https://example.com/theme.css';\n".into())], false, "readable-contrast", None),
        ("a linked local stylesheet that doesn't exist yet", vec![("index.html", "<!doctype html><html><head><link rel=\"stylesheet\" href=\"dist/site.css\"></head><body><p>Hello</p></body></html>".into())], false, "readable-contrast", None),
        ("a local import is no outside style", vec![("index.html", "<!doctype html><html><head><link rel=\"stylesheet\" href=\"site.css\"></head><body><p>Hello</p></body></html>".into()), ("site.css", "@import './base.css';\n".into()), ("base.css", "p { color: #111; }\n".into())], false, "readable-contrast", Some("checked")),
        ("styles set by an inline script", vec![("index.html", "<!doctype html><html><body><p id=\"p\">Faint</p><script>document.getElementById('p').style.color = '#eee';</script></body></html>".into())], false, "readable-contrast", None),
        ("a JSON-LD block runs nothing", vec![("index.html", "<!doctype html><html><head><script type=\"application/ld+json\">{\"@type\":\"WebSite\"}</script></head><body><p>Hello</p></body></html>".into())], false, "readable-contrast", Some("checked")),
        ("a script named json.js still runs", vec![("index.html", "<!doctype html><html><head><script src=\"json.js\"></script><script id=\"importmap-loader\">document.body.style.color = '#eee';</script></head><body><p>Hello</p></body></html>".into())], false, "readable-contrast", None),
        ("an import map runs nothing", vec![("index.html", "<!doctype html><html><head><script type='importmap'>{\"imports\":{}}</script></head><body><p>Hello</p></body></html>".into())], false, "readable-contrast", Some("checked")),
        ("a suppressed contrast finding", vec![("index.html", "<!doctype html><html><body><!-- impeccable-disable low-contrast --><p style=\"color:#bbb;background:#fff\">Faint</p></body></html>".into())], false, "readable-contrast", None),
        ("a vite library", vec![("package.json", r#"{"devDependencies":{"vite":"6.0.0"}}"#.into()), ("vite.config.ts", "export default {};\n".into()), ("src/index.ts", "export const x = 1;\n".into())], false, "app-icons", None),
        ("an expo app is not a site", vec![("package.json", r#"{"dependencies":{"expo":"52.0.0","react-native":"0.76.0","expo-router":"4.0.0"}}"#.into()), ("app.json", "{\"expo\":{}}\n".into()), ("app/index.tsx", "export default function I() {}\n".into())], false, "app-icons", None),
        ("app.json is no infrastructure", vec![("package.json", r#"{"dependencies":{"expo":"52.0.0","react-native":"0.76.0"}}"#.into()), ("app.json", "{\"expo\":{}}\n".into())], false, "infrastructure-as-code", Some("failing")),
        ("laravel 404 view", vec![("composer.json", r#"{"require":{"laravel/framework":"^11.0"}}"#.into()), ("package.json", r#"{"devDependencies":{"vite":"6.0.0","laravel-vite-plugin":"1.0.0"}}"#.into()), ("resources/views/errors/404.blade.php", "<h1>Not found</h1>\n".into()), ("resources/views/welcome.blade.php", "<h1>Hi</h1>\n".into())], false, "not-found-page", Some("checked")),
        ("a public env file", vec![(".env.production", "NEXT_PUBLIC_SITE_URL=https://example.com\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("the AWS documentation key", vec![("README.md", "Set `AWS_ACCESS_KEY_ID=AKIAIOSFODNN7EXAMPLE`.\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("a quoted brace in a class value", vec![("package.json", REACT.into()), ("src/Quote.tsx", "export const Q = () => <q className={\"after:content-['}'] transition\"} />;\n".into())], false, "reduced-motion", Some("failing")),
        ("an openssh private key", vec![("deploy/id_ed25519", format!("-----BEGIN OPENSSH PRIVATE {}-----\nb3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW\n{}-----END OPENSSH PRIVATE KEY-----\n", "KEY", pem_body))], true, "secrets-out-of-repo", Some("failing")),
        ("astro leftovers in the default public folder", vec![("package.json", r#"{"devDependencies":{"astro":"5.0.0"}}"#.into()), ("astro.config.mjs", "export default defineConfig({ publicDir: './static' });\n".into()), ("public/favicon.svg", "x".into()), ("public/apple-touch-icon.png", "x".into()), ("static/robots.txt", "x".into()), ("src/pages/index.astro", "<h1>Hi</h1>\n".into())], false, "app-icons", Some("failing")),
        ("a canonical link is no outside style", vec![("index.html", "<!doctype html><html><head><link rel=\"canonical\" href=\"https://example.com/\"></head><body><p>Hello</p></body></html>".into())], false, "readable-contrast", Some("checked")),
        ("a suppressed finding in a scanned test page", vec![("index.html", "<!doctype html><html><body><p>Hello</p></body></html>".into()), ("tests/page.html", "<!doctype html><html><body><!-- impeccable-disable low-contrast --><p style=\"color:#bbb;background:#fff\">Hi</p></body></html>".into())], false, "readable-contrast", None),
        ("an escaped quote and a comment in a class value", vec![("package.json", REACT.into()), ("src/Esc.tsx", "export const E = () => <q className={cn(\"before:content-['\\\\'']\", /* it's */ \"transition\")} />;\n".into())], false, "reduced-motion", Some("failing")),
        ("a URL inside a template class value", vec![("package.json", REACT.into()), ("src/Bg.tsx", "export const B = ({ x }) => <div className={`bg-[url(https://example.com/bg.png)] ${x}`}><p>We help teams transition to new tools.</p></div>;\n".into())], false, "reduced-motion", Some("checked")),
        ("motion unguarded", vec![("a.css", "a { transition: color 1s; }\n".into())], false, "reduced-motion", Some("failing")),
        ("tokens", vec![("a.css", ":root { --brand: #3355ff; }\na { color: var(--brand); }\n".into())], false, "design-tokens", Some("checked")),
        ("hard-coded colors", vec![("a.css", many_hex)], false, "design-tokens", Some("failing")),
        ("tracked key", vec![("src/config.ts", format!("export const key = \"{stripe}\";\n"))], true, "secrets-out-of-repo", Some("failing")),
        ("tracked env", vec![(".env", "TOKEN=1\n".into()), (".env.example", "TOKEN=\n".into())], true, "secrets-out-of-repo", Some("failing")),
        ("clean repo", vec![(".env.example", "TOKEN=\n".into()), ("src/a.ts", "export {};\n".into())], true, "secrets-out-of-repo", Some("checked")),
        ("sentry", vec![("index.html", "<div id=root></div>\n".into()), ("package.json", r#"{"dependencies":{"react":"19.0.0","@sentry/react":"9.0.0"}}"#.into())], false, "error-tracking", Some("checked")),
        ("no sentry", vec![("index.html", "<div id=root></div>\n".into()), ("package.json", REACT.into())], false, "error-tracking", Some("failing")),
        ("posthog exception capture in a snippet", vec![("index.html", "<div id=root></div>\n".into()), ("package.json", REACT.into()), ("src/analytics.ts", "posthog.init('k', { capture_exceptions: true });\n".into())], false, "error-tracking", Some("checked")),
        ("a sentry loader script", vec![("index.html", "<div id=root></div><script src=\"https://js.sentry-cdn.com/abc.min.js\" crossorigin></script>\n".into()), ("package.json", REACT.into())], false, "error-tracking", Some("checked")),
        ("exception capture switched off", vec![("index.html", "<div id=root></div>\n".into()), ("package.json", REACT.into()), ("src/analytics.ts", "posthog.init('k', { capture_exceptions: false });\n".into())], false, "error-tracking", Some("failing")),
        ("exception capture in a go comment", vec![("index.html", "<div id=root></div>\n".into()), ("package.json", REACT.into()), ("server/report.go", "package server\n// posthog.captureException(err)\n".into())], false, "error-tracking", Some("failing")),
        ("a sentry loader in an ejs layout", vec![("package.json", "{\"dependencies\":{\"express\":\"5\"}}".into()), ("app/index.js", "export {};".into()), ("views/layout.ejs", "<script src=\"https://js.sentry-cdn.com/abc.min.js\"></script>\n".into())], false, "error-tracking", Some("checked")),
        ("a sentry loader commented out in a pug layout", vec![("package.json", "{\"dependencies\":{\"express\":\"5\"}}".into()), ("app/index.js", "export {};".into()), ("views/layout.pug", "html\n  //-\n    script(src=\"https://js.sentry-cdn.com/abc.min.js\")\n  body\n".into())], false, "error-tracking", Some("failing")),
        ("a sentry loader in a pug layout", vec![("package.json", "{\"dependencies\":{\"express\":\"5\"}}".into()), ("app/index.js", "export {};".into()), ("views/layout.pug", "html\n  script(src=\"https://js.sentry-cdn.com/abc.min.js\")\n".into())], false, "error-tracking", Some("checked")),
        ("analytics alone is no error tracking", vec![("index.html", "<div id=root></div>\n".into()), ("package.json", REACT.into()), ("src/analytics.ts", "posthog.capture('pageview');\n".into())], false, "error-tracking", Some("failing")),
        ("error capture named only in a comment", vec![("index.html", "<div id=root></div>\n".into()), ("package.json", REACT.into()), ("src/analytics.ts", "/* capture_exceptions later */\nexport {};\n".into())], false, "error-tracking", Some("failing")),
        ("exceptions sent by a server beside the web app's folder", vec![("web/vite.config.js", "export default {};\n".into()), ("web/package.json", REACT.into()), ("web/index.html", "<div id=root></div>\n".into()), ("web/src/main.ts", "export {};\n".into()), ("src/report.ts", "fetch(url, { body: JSON.stringify({ event: '$exception' }) });\n".into())], false, "error-tracking", Some("checked")),
        ("legal pages beside the web app's folder", vec![("web/vite.config.js", "export default {};\n".into()), ("web/package.json", REACT.into()), ("web/index.html", "<div id=root></div>\n".into()), ("web/src/main.ts", "export {};\n".into()), ("legal/terms.md", "# Terms\n".into()), ("legal/privacy.md", "# Privacy\n".into())], false, "legal-pages", Some("checked")),
        ("only privacy beside the web app's folder", vec![("web/vite.config.js", "export default {};\n".into()), ("web/package.json", REACT.into()), ("web/index.html", "<div id=root></div>\n".into()), ("web/src/main.ts", "export {};\n".into()), ("legal/privacy.md", "# Privacy\n".into())], false, "legal-pages", Some("failing")),
        ("wrangler", vec![("wrangler.toml", "name = \"x\"\n".into())], false, "infrastructure-as-code", Some("checked")),
        ("no iac", vec![("package.json", REACT.into())], false, "infrastructure-as-code", Some("failing")),
        ("readme runs", vec![("package.json", REACT.into()), ("README.md", "```\nnpm install\nnpm run dev\n```\n".into())], false, "readme-runs", Some("checked")),
        ("readme with an indented code block", vec![("package.json", REACT.into()), ("README.md", "# App\n\nRun it:\n\n    npm install\n    npm run dev\n".into())], false, "readme-runs", Some("checked")),
        ("gitlab inline script list", vec![("package.json", REACT.into()), (".gitlab-ci.yml", "test:\n  script: [npm ci, npm test]\n".into())], false, "ci-runs-tests", Some("checked")),
        ("a palette of unused tokens is not hard-coded colour", vec![("a.css", format!(":root {{\n{}}}\n", (0..24).map(|i| format!("  --c{i}: #{:06x};\n", i * 4369)).collect::<String>()))], false, "design-tokens", None),
        ("animate-none is no motion", vec![("package.json", REACT.into()), ("src/A.tsx", "export const A = () => <div className=\"animate-none\">Hi</div>;\n".into())], false, "reduced-motion", Some("checked")),
        ("icon extensions in capitals", vec![("package.json", NEXT.into()), ("public/favicon.ICO", "x".into()), ("public/apple-touch-icon.PNG", "x".into())], false, "app-icons", Some("checked")),
        ("a comma inside a quoted list entry", vec![("package.json", REACT.into()), (".gitlab-ci.yml", "notes:\n  script: ['echo \"Next steps, npm test\"']\n".into())], false, "ci-runs-tests", Some("failing")),
        ("an apostrophe in a plain list entry", vec![("package.json", REACT.into()), (".gitlab-ci.yml", "test:\n  script: [echo it's fine, npm test]\n".into())], false, "ci-runs-tests", Some("checked")),
        ("a list quote that never closes", vec![("package.json", REACT.into()), (".gitlab-ci.yml", "test:\n  script: ['echo hi, npm run build]\n".into())], false, "ci-runs-tests", None),
        ("a test command inside a list quote that never closes", vec![("package.json", REACT.into()), (".gitlab-ci.yml", "test:\n  script: ['echo hi && npm test]\n".into())], false, "ci-runs-tests", None),
        ("ejs layout carries the share image", vec![("package.json", r#"{"dependencies":{"express":"4.19.0","ejs":"3.1.0"}}"#.into()), ("views/layout.ejs", "<head><meta property=\"og:image\" content=\"/og.png\"></head>\n".into())], false, "social-previews", Some("checked")),
        ("ejs legal pages", vec![("package.json", r#"{"dependencies":{"express":"4.19.0","ejs":"3.1.0"}}"#.into()), ("views/index.ejs", "<h1>Hi</h1>\n".into()), ("views/privacy.ejs", "<h1>Privacy</h1>\n".into()), ("views/terms.ejs", "<h1>Terms</h1>\n".into())], false, "legal-pages", Some("checked")),
        ("a php front controller is no website", vec![("composer.json", r#"{"require":{"laravel/framework":"^11.0"}}"#.into()), ("public/index.php", "<?php require __DIR__.'/../vendor/autoload.php';\n".into()), ("routes/api.php", "<?php\n".into())], false, "app-icons", None),
        ("notes with a licence and a gitignore", vec![("README.md", "# Notes\n".into()), ("LICENSE", "MIT\n".into()), (".gitignore", "*.tmp\n".into())], false, "ci-runs-tests", None),
        ("an icon link inside a template comment", vec![("package.json", r#"{"dependencies":{"express":"4.19.0"}}"#.into()), ("views/layout.jinja2", "<head>{# <link rel=\"icon\" href=\"/brand/tab.svg\"> <link rel=\"apple-touch-icon\" href=\"/brand/tab.svg\"> #}</head>\n".into()), ("public/brand/tab.svg", "x".into())], false, "app-icons", Some("failing")),
        ("a plain php site is a website", vec![("public/index.php", "<!doctype html><html><body><h1>Hi</h1></body></html>\n".into()), ("public/about.php", "<html><body>About</body></html>\n".into())], false, "app-icons", Some("failing")),
        ("a script named like a licence is source", vec![("README.md", "# Tool\n".into()), ("LICENSE", "MIT\n".into()), ("license_check.py", "print(1)\n".into())], false, "ci-runs-tests", Some("failing")),
        ("notes with a photo in capitals", vec![("README.md", "# Notes\n".into()), ("trip/IMG_0001.JPG", "x".into())], false, "ci-runs-tests", None),
        ("notes with split licences", vec![("README.md", "# Notes\n".into()), ("LICENSE-MIT", "MIT\n".into()), ("LICENSE-APACHE", "Apache\n".into()), ("COPYING.LESSER", "LGPL\n".into())], false, "ci-runs-tests", None),
        ("blade unescaped output hides nothing", vec![("composer.json", r#"{"require":{"laravel/framework":"^11.0"}}"#.into()), ("resources/views/layout.blade.php", "<head>{!! $seo !!}<meta property=\"og:image\" content=\"/og.png\"><title>{{ $title }}</title></head>\n".into())], false, "social-previews", Some("checked")),
        ("a php mailer with an html heredoc is no website", vec![("public/mail.php", "<?php\n$body = <<<HTML\n<p>Hello</p>\nHTML;\nmail($to, 'Hi', $body);\n".into())], false, "app-icons", None),
        ("readme names a missing script", vec![("package.json", REACT.into()), ("README.md", "```\nnpm install\nnpm run start:prod\n```\n".into())], false, "readme-runs", Some("failing")),
        ("giant file", vec![("src/big.ts", big.clone())], false, "no-giant-files", Some("failing")),
        ("giant fixture", vec![("tests/fixtures/big.ts", big), ("src/a.ts", "export {};\n".into())], false, "no-giant-files", Some("checked")),
        ("down migration", vec![("db/migrations/001_users.up.sql", "create table u();\n".into()), ("db/migrations/001_users.down.sql", "drop table u;\n".into())], false, "reversible-migrations", Some("checked")),
        ("no down migration", vec![("db/migrations/001_users.up.sql", "create table u();\n".into())], false, "reversible-migrations", Some("failing")),
        ("prisma", vec![("prisma/migrations/1_init/migration.sql", "create table u();\n".into())], false, "reversible-migrations", None),
    ];
    let tmp = std::env::temp_dir().join(format!("impeccable-foundations-{}", std::process::id()));
    let mut failures = Vec::new();
    for (i, (name, files, tracked, id, want)) in cases.iter().enumerate() {
        let dir = tmp.join(format!("case-{i}"));
        for (path, body) in files {
            let p = dir.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        }
        if *tracked {
            git(&dir, &["init", "-q"]);
            git(&dir, &["add", "-A"]);
        }
        let got = foundations(&dir);
        let state = got["items"].get(*id).and_then(Value::as_str);
        if state != *want {
            failures.push(format!(
                "{name}: {id} = {state:?}, want {want:?} ({})",
                got["items"]
            ));
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_subfolder_is_judged_with_its_repository() {
    // Catches: a subfolder run failing CI and dependency scanning that live
    // at the repository's top, or judging the top's README as its own.
    let dir =
        std::env::temp_dir().join(format!("impeccable-foundations-sub-{}", std::process::id()));
    for (path, body) in [
        (".github/workflows/ci.yml", WORKFLOW_TESTS),
        (".github/dependabot.yml", "version: 2\n"),
        ("README.md", "```\nnpm install\nnpm run dev\n```\n"),
        ("frontend/package.json", REACT),
        ("frontend/src/main.ts", "export {};\n"),
    ] {
        let p = dir.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    }
    git(&dir, &["init", "-q"]);
    let got = foundations(&dir.join("frontend"));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(got["items"]["ci-runs-tests"], "checked", "{got}");
    assert_eq!(got["items"]["dependency-scanning"], "checked", "{got}");
    assert!(got["items"].get("readme-runs").is_none(), "{got}");
}

#[test]
fn an_empty_folder_claims_nothing() {
    // Catches: an empty project crashing the verb or reporting vacuous passes.
    let dir = std::env::temp_dir().join(format!(
        "impeccable-foundations-empty-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let got = foundations(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(got, serde_json::json!({ "items": {}, "notApplicable": [], "next": null }));
}

#[test]
fn a_capped_walk_proves_no_detector_pass() {
    // Catches: a "none found" pass for contrast or generic patterns when the
    // walk stopped at its file cap and so left pages unseen.
    let dir =
        std::env::temp_dir().join(format!("impeccable-foundations-cap-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("notes")).unwrap();
    std::fs::write(
        dir.join("index.html"),
        "<!doctype html><html><body><p>Hello</p></body></html>",
    )
    .unwrap();
    for i in 0..20_001 {
        std::fs::write(dir.join(format!("notes/{i}.txt")), "").unwrap();
    }
    let got = foundations(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    for id in ["readable-contrast", "no-generic-ai-patterns"] {
        assert_eq!(got["items"].get(id), None, "{id}: {}", got["items"]);
    }
}

/// A registry that knows `react` (latest 19) and nothing else.
fn fake_registry() -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let (status, body) = if req.starts_with("GET /-/package/react/dist-tags ") {
                ("200 OK", r#"{"latest":"19.1.0"}"#)
            } else {
                ("404 Not Found", r#"{"error":"Not found"}"#)
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    format!("http://{addr}")
}

#[test]
fn the_registry_settles_invented_and_far_behind_packages() {
    // Catches an invented name passing, a private scoped one failing, and a
    // dependency three majors behind called current.
    let root = std::env::temp_dir().join(format!(
        "impeccable-foundations-registry-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q"]);
    std::fs::write(
        root.join("package.json"),
        r#"{"dependencies":{"react":"^16.8.0","@acme/ui":"^1.0.0","zz-not-a-real-pkg":"^1.0.0"}}"#,
    )
    .unwrap();
    let registry = fake_registry();
    let v = foundations_with(&root, &registry);
    assert_eq!(v["items"]["real-packages"], "failing", "{v}");
    assert_eq!(v["items"]["current-dependencies"], "failing", "{v}");
    std::fs::write(root.join("package.json"), r#"{"dependencies":{"react":"^18.0.0","@acme/ui":"^1.0.0"}}"#).unwrap();
    let v = foundations_with(&root, &registry);
    assert_eq!(v["items"]["real-packages"], "checked", "{v}");
    assert_eq!(v["items"]["current-dependencies"], "checked", "{v}");
    // Nothing answering: neither is claimed.
    std::fs::write(root.join("package.json"), r#"{"dependencies":{"vite":"^5.0.0"}}"#).unwrap();
    let v = foundations(&root);
    let _ = std::fs::remove_dir_all(&root);
    assert!(v["items"].get("real-packages").is_none(), "{v}");
    assert!(v["items"].get("current-dependencies").is_none(), "{v}");
}

#[test]
fn the_deployed_site_is_found_in_committed_files_and_kept_for_a_day() {
    // Catches: the outside checks asking a host that isn't the product's
    // (a code host), sending anything with no site named, or asking the
    // network again within a day instead of keeping the last answers.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    for (name, homepage, cached_host, want) in [
        ("own", Some("https://acme.dev/"), "acme.dev", true),
        ("codehost", Some("https://github.com/acme/app"), "github.com", false),
        ("none", None, "acme.dev", false),
        ("untracked", Some("https://acme.dev/"), "acme.dev", false),
    ] {
        let dir = std::env::temp_dir()
            .join(format!("impeccable-foundations-site-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pkg = match homepage {
            Some(h) => format!(r#"{{"homepage":"{h}","dependencies":{{"react":"19.0.0"}}}}"#),
            None => REACT.to_string(),
        };
        std::fs::write(dir.join("package.json"), pkg).unwrap();
        git(&dir, &["init", "-q"]);
        // Only a committed file names the site.
        if name != "untracked" {
            git(&dir, &["add", "package.json"]);
        }
        let home = dir.parent().unwrap().join(format!("{}-home", dir.file_name().unwrap().to_string_lossy()));
        std::fs::create_dir_all(&home).unwrap();
        let key = dir.canonicalize().unwrap().to_string_lossy().into_owned();
        let cache = serde_json::json!({ key: { "host": cached_host, "probed": now - 60, "items": {
            "https-enforced": { "state": "checked", "at": now - 60 },
            "security-txt": { "state": "failing", "at": now - 60 },
        } } });
        std::fs::write(home.join("foundations-site.json"), cache.to_string()).unwrap();
        let got = foundations(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        if want {
            assert_eq!(got["items"]["https-enforced"], "checked", "{name}: {got}");
            assert_eq!(got["items"]["security-txt"], "failing", "{name}: {got}");
        } else {
            assert!(got["items"].get("https-enforced").is_none(), "{name}: {got}");
        }
    }
}
