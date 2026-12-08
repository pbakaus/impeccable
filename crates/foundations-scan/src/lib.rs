//! The foundations a project's own files can settle: one bounded walk of
//! the root, then a check per item. Each check answers `Checked`,
//! `Failing`, or nothing (not sent) when the files can't prove either way.
//!
//! Every file is reached through a [`Source`]: the CLI's reads a checkout
//! (`impeccable foundations`, a full `detect`), and [`ListingScan`] accepts a
//! repository's tree listing and streamed blobs for hosts without a filesystem
//! (a wasm32 Worker). [`scan_listing`] remains as a map-based convenience
//! wrapper. Nothing here touches the filesystem, a process, a thread or the
//! clock.

use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;

mod checks;
mod listing;
pub use listing::{scan_listing, ListingOptions, ListingScan, Outcome};

/// Paths the walk lists before it stops.
pub const MAX_FILES: usize = 20_000;
/// Directory entries the walk looks at, files and directories alike.
pub const MAX_ENTRIES: usize = 100_000;
/// Whole text retained for structural files. Other files become facts.
const MAX_WHOLE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum number of structural files whose text can be retained.
const MAX_WHOLE_FILES: usize = 128;
/// Bytes the secrets scan reads in all; past it, nothing is proven.
const MAX_SECRET_BYTES: u64 = 256 * 1024 * 1024;
/// Files read for their content.
const MAX_READS: usize = 6_000;
/// Bytes read from one file.
pub const MAX_BYTES: u64 = 512 * 1024;
/// Larger files are data or bundles, not source anyone wrote: never read.
pub const MAX_FILE: u64 = 2 * 1024 * 1024;
const GIANT_LINES: usize = 1_000;
/// Tracked files read for key formats.
const MAX_SECRET_READS: usize = 20_000;

const SKIP_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    "dist",
    "build",
    "target",
    "vendor",
    ".next",
    ".svelte-kit",
    ".nuxt",
    ".output",
    "out",
    "coverage",
    "__pycache__",
    ".venv",
    "venv",
    ".turbo",
    ".cache",
    ".vercel",
    ".netlify",
    ".astro",
    ".parcel-cache",
    "bower_components",
    "Pods",
    ".gradle",
    "storybook-static",
    "public/build",
];
/// Hidden directories the checks need; every other one is skipped.
const HIDDEN_KEPT: &[&str] = &[
    ".github",
    ".circleci",
    ".gitlab",
    ".storybook",
    ".renovaterc",
    ".changeset",
    ".devcontainer",
    ".fvm",
    ".config",
];

/// Where the scan's files come from.
pub trait Source {
    /// The walk's files: relative, `/`-separated and sorted (build it with
    /// [`walk`]), and whether a cap stopped the walk early.
    fn files(&self) -> (Vec<String>, bool);
    /// The first [`MAX_BYTES`] of a regular file no larger than
    /// [`MAX_FILE`]; `None` for anything else or a file that can't be read.
    /// Any path may be asked for, listed or not.
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    /// Per-file facts computed from one bounded read. Sources that accept
    /// streaming input can override this and return facts without retaining
    /// the file text. The default implementation reads and summarizes once.
    fn file_facts(&self, path: &str) -> FactRead {
        let Some(bytes) = self.read(path) else {
            return FactRead::Unreadable;
        };
        let Some(text) = text_of(bytes) else {
            return FactRead::Unreadable;
        };
        let unread =
            if matches!(ext(path), "html" | "htm") && text.to_ascii_lowercase().contains("<link") {
                let doc = impeccable_html::dom::StaticDocument::parse(&text);
                self.unread_stylesheet(path, &doc)
            } else {
                false
            };
        FactRead::Present(FileFacts::from_text(path, &text, unread))
    }
    /// Read and summarize one tracked file for the secrets check. Listing
    /// sources can answer from per-file secret facts and never return text.
    fn secret_read(&self, path: &str, left: u64) -> SecretRead {
        let Some(bytes) = self.read_whole(path, left.saturating_add(1)) else {
            return SecretRead::Skipped { read_bytes: 0 };
        };
        let head = &bytes[..bytes.len().min(8192)];
        if head.contains(&0) {
            return SecretRead::Skipped {
                read_bytes: head.len() as u64,
            };
        }
        let read_bytes = bytes.len() as u64;
        if read_bytes > left {
            return SecretRead::OverBudget { read_bytes };
        }
        let text = String::from_utf8_lossy(&bytes);
        SecretRead::Text {
            read_bytes,
            facts: SecretFacts::from_text(path, &text),
        }
    }
    /// Up to `limit` bytes of a regular file, for the secrets scan; `None`
    /// for anything else or a file that can't be read. A source may stop
    /// after the first 8,192 bytes once they hold a NUL byte.
    fn read_whole(&self, path: &str, limit: u64) -> Option<Vec<u8>>;
    /// The files git tracks under the root, for the secrets scan.
    fn tracked(&self) -> Tracked;
    /// Whether a page links a local stylesheet that isn't there to read:
    /// `impeccable_html`'s own test, resolved from `page`'s folder.
    fn unread_stylesheet(&self, page: &str, doc: &impeccable_html::dom::StaticDocument) -> bool;
    /// The repository's top when the root is a folder inside it: a source
    /// whose [`Source::files`] lists just the [`TOP_CONFIG`] files there
    /// (and `.github/workflows/*`).
    fn top(&self) -> Option<Box<dyn Source + '_>> {
        None
    }
    /// A file a check will ask for once the one before it arrives. A source
    /// that fetches in passes notes it now, so both come in one pass. Never a
    /// read, and not counted against the scan's reads; others ignore it.
    fn prefetch(&self, _path: &str) {}
}

/// The result of summarizing one file from a source.
#[derive(Clone, Debug, Default)]
pub enum FactRead {
    /// The listing has not supplied this file yet.
    Missing,
    /// The file was supplied but is binary, oversized, or unreadable.
    #[default]
    Unreadable,
    /// The text was summarized and then dropped, except for bounded
    /// structural files retained whole by [`FileFacts`].
    Present(FileFacts),
}

/// A redacted location discovered during the one-time secrets pass.
#[derive(Clone, Debug)]
pub struct SecretFact {
    line: usize,
    kind: &'static str,
}

/// Per-file secrets summary. It contains locations and kinds only, never a
/// matched key or value.
#[derive(Clone, Debug, Default)]
pub struct SecretFacts {
    bytes: u64,
    nul_at: Option<usize>,
    firebase: bool,
    env_lines: Vec<usize>,
    hits: Vec<SecretFact>,
}

impl SecretFacts {
    fn from_text(path: &str, text: &str) -> Self {
        let bytes = text.len() as u64;
        let nul_at = text.as_bytes().iter().take(8192).position(|b| *b == 0);
        let mut facts = SecretFacts {
            bytes,
            nul_at,
            firebase: matches!(
                name(path),
                "google-services.json" | "GoogleService-Info.plist"
            ) || ["authDomain", "firebaseapp.com", "messagingSenderId"]
                .iter()
                .any(|marker| text.contains(marker)),
            env_lines: if is_env_file(name(path)) {
                secret_env_lines(text).into_iter().take(5).collect()
            } else {
                Vec::new()
            },
            hits: Vec::new(),
        };
        let mut line = 1usize;
        let mut at = 0usize;
        for matched in secrets_regex().find_iter(text) {
            line += text[at..matched.start()].matches('\n').count();
            at = matched.start();
            if facts.firebase && matched.as_str().starts_with("AIza") {
                continue;
            }
            if !matched.as_str().starts_with("-----") && is_placeholder(matched.as_str()) {
                continue;
            }
            if facts.hits.len() < 5 {
                facts.hits.push(SecretFact {
                    line,
                    kind: secret_kind(matched.as_str()).unwrap_or("key"),
                });
            }
        }
        facts
    }

    fn estimated_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.env_lines.capacity() * std::mem::size_of::<usize>()
            + self.hits.capacity() * std::mem::size_of::<SecretFact>()
    }
}

/// Result of a bounded secrets read. `Missing` is used only by incremental
/// listing sources and means the host should fetch the requested path.
#[derive(Clone, Debug)]
pub enum SecretRead {
    Missing,
    Skipped { read_bytes: u64 },
    OverBudget { read_bytes: u64 },
    Text { read_bytes: u64, facts: SecretFacts },
}

/// Small check-specific facts derived from one file. Structural files may
/// retain whole text, up to 128 files and 4 MiB total per scan, for parsers
/// that have no smaller equivalent representation; all other file text is
/// dropped after these facts are computed.
#[derive(Clone, Debug, Default)]
pub struct FileFacts {
    whole: Option<Rc<str>>,
    bytes: usize,
    inline_ignore: bool,
    page_unresolved: bool,
    php_page: bool,
    ci_test: bool,
    ci_trigger: bool,
    ci_unknown: bool,
    ci_linter: bool,
    ci_formatter: bool,
    ci_release_notes: bool,
    ci_uses_external: bool,
    ci_uses_unpinned: bool,
    ci_least_privilege: bool,
    ci_preview_deploy: bool,
    editorconfig_has_indent: bool,
    has_sitemap_config: bool,
    gitignore_ignores_env: bool,
    client_exposed_secret: bool,
    has_csp_header: bool,
    has_rate_limit_config: bool,
    has_dark_mode: bool,
    has_html_tag: bool,
    has_html_lang: bool,
    has_viewport_meta: bool,
    viewport_disables_zoom: bool,
    has_skip_link: bool,
    has_good_font_loading: bool,
    has_raw_custom_font: bool,
    generates_robots_txt: bool,
    has_canonical_url: bool,
    has_structured_data: bool,
    has_page_title: bool,
    has_meta_description: bool,
    has_image_opt: bool,
    has_raw_img: bool,
    has_account_deletion: bool,
    has_raw_card_input: bool,
    has_db_backup_config: bool,
    has_health_endpoint: bool,
    has_structured_logging: bool,
    has_tax_handling: bool,
    has_img_tag: bool,
    img_total: u32,
    img_missing_alt: u32,
    form_input_total: u32,
    form_input_unlabelled: u32,
    manifest_formatter: bool,
    tsconfig_strict: Option<bool>,
    tsconfig_extends: Option<String>,
    deps: BTreeSet<String>,
    package_valid: bool,
    package_library: bool,
    package_has_bin: bool,
    is_webext_manifest: bool,
    gitignore_ignores_env_local: bool,
    compose_has_persistent_db: bool,
    has_inline_rust_tests: bool,
    package_renovate: bool,
    manifest_license: bool,
    manifest_linter: bool,
    manifest_runtime_pin: bool,
    go_mod_has_require: bool,
    scripts: BTreeSet<String>,
    package_dependencies: BTreeSet<String>,
    icon_links: Vec<(String, String)>,
    manifest_icons: Vec<String>,
    has_icons: bool,
    error_boundary: bool,
    catch_all: bool,
    social_preview: bool,
    captures_errors: bool,
    motion_guard: bool,
    has_motion: bool,
    design_vars: BTreeSet<String>,
    design_uses: BTreeSet<String>,
    design_theme: bool,
    design_tailwind_colors: bool,
    hardcoded_colors: usize,
    giant_lines: Option<usize>,
    generated: bool,
    migration_seen: bool,
    migration_missing: bool,
    rails_api_only: bool,
    routes_privacy: bool,
    routes_terms: bool,
    astro_src_dir: Option<String>,
    astro_public_dir: Option<String>,
}

impl FileFacts {
    fn estimated_bytes(&self) -> usize {
        let set_bytes = |values: &BTreeSet<String>| {
            values
                .iter()
                // String header, backing allocation, and an estimate for its
                // share of the B-tree node that owns it.
                .map(|value| value.capacity() + std::mem::size_of::<String>() + 32)
                .sum::<usize>()
        };
        std::mem::size_of::<Self>()
            + self.whole.as_ref().map_or(0, |text| text.len())
            + set_bytes(&self.deps)
            + set_bytes(&self.scripts)
            + set_bytes(&self.package_dependencies)
            + set_bytes(&self.design_vars)
            + set_bytes(&self.design_uses)
            + self.icon_links.capacity() * std::mem::size_of::<(String, String)>()
            + self
                .icon_links
                .iter()
                .map(|(a, b)| a.capacity() + b.capacity())
                .sum::<usize>()
            + self.manifest_icons.capacity() * std::mem::size_of::<String>()
            + self
                .manifest_icons
                .iter()
                .map(String::capacity)
                .sum::<usize>()
            + self.astro_src_dir.as_ref().map_or(0, String::capacity)
            + self.astro_public_dir.as_ref().map_or(0, String::capacity)
            + self.tsconfig_extends.as_ref().map_or(0, String::capacity)
    }

    fn from_text(path: &str, text: &str, stylesheet_unresolved: bool) -> Self {
        let sample_len = text.len().min(MAX_BYTES as usize);
        let text = String::from_utf8_lossy(&text.as_bytes()[..sample_len]);
        let text = text.as_ref();
        let evidence = evidence_text(path, text);
        let mut facts = Self {
            bytes: text.len(),
            inline_ignore: text.contains("impeccable-disable")
                || text.contains("impeccable-ignore"),
            page_unresolved: stylesheet_unresolved,
            ..Self::default()
        };

        if UI_EXTS.contains(&ext(path)) {
            static OUTSIDE: OnceLock<Regex> = OnceLock::new();
            static SCRIPT: OnceLock<Regex> = OnceLock::new();
            static KIND: OnceLock<Regex> = OnceLock::new();
            static IMPORT: OnceLock<Regex> = OnceLock::new();
            let outside = re(
                &OUTSIDE,
                r#"(?is)<link\b[^>]*\bstylesheet\b[^>]*\bhref\s*=\s*["']?(?:https?:)?//|<link\b[^>]*\bhref\s*=\s*["']?(?:https?:)?//[^>]*\bstylesheet\b"#,
            );
            let script = re(&SCRIPT, r"(?is)<script\b[^>]*>");
            let kind = re(
                &KIND,
                r#"(?i)\stype\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#,
            );
            let import = re(&IMPORT, r#"(?i)@import\s+(?:url\(\s*)?["']?(?:https?:)?//"#);
            let runs_script = script.find_iter(text).any(|m| {
                let Some(c) = kind.captures(m.as_str()) else {
                    return true;
                };
                let value = c
                    .get(1)
                    .or(c.get(2))
                    .or(c.get(3))
                    .map_or("", |v| v.as_str())
                    .trim()
                    .to_ascii_lowercase();
                !(value == "importmap" || value == "application/json" || value.ends_with("+json"))
            });
            facts.page_unresolved |= match ext(path) {
                "html" | "htm" => outside.is_match(text) || runs_script || import.is_match(text),
                "css" | "scss" | "sass" | "less" => import.is_match(text),
                _ => false,
            };
        }

        if ext(path) == "php" {
            static PAGE: OnceLock<Regex> = OnceLock::new();
            facts.php_page = re(
                &PAGE,
                r"(?i)<!doctype html|(?:^|[^<])<(?:html|head|body)[\s>]",
            )
            .is_match(&evidence);
        }

        let n = name(path);
        if n == "package.json" && path.matches('/').count() <= 2 {
            if let Ok(value) = serde_json::from_str::<Value>(text) {
                for key in ["dependencies", "devDependencies", "peerDependencies"] {
                    if let Some(object) = value.get(key).and_then(Value::as_object) {
                        facts.deps.extend(object.keys().cloned());
                        facts.package_dependencies.extend(object.keys().cloned());
                    }
                }
                if let Some(scripts) = value.get("scripts").and_then(Value::as_object) {
                    facts.scripts.extend(scripts.keys().cloned());
                    static PKG_SCRIPT_LINT: OnceLock<Regex> = OnceLock::new();
                    static PKG_SCRIPT_FMT: OnceLock<Regex> = OnceLock::new();
                    let script_lint = re(
                        &PKG_SCRIPT_LINT,
                        r"\b(?:eslint|nuxt\s+lint|oxlint|biome\s+(?:lint|check)|stylelint|xo|standard)\b",
                    );
                    let script_fmt = re(
                        &PKG_SCRIPT_FMT,
                        r"\b(?:prettier|biome\s+(?:format|check)|oxfmt|dprint\s+(?:fmt|check)|rustfmt|cargo\s+fmt|gofmt|gofumpt|dart\s+format|ruff\s+format|black\b|pint\b|php-cs-fixer|mix\s+format|deno\s+fmt|swiftformat|ktlint)\b",
                    );
                    for cmd in scripts.values().filter_map(Value::as_str) {
                        if script_lint.is_match(cmd) {
                            facts.manifest_linter = true;
                        }
                        if script_fmt.is_match(cmd) {
                            facts.manifest_formatter = true;
                        }
                    }
                }
                facts.package_has_bin = value.get("bin").is_some();
                facts.package_library = ["main", "exports", "module", "bin"]
                    .iter()
                    .any(|k| value.get(*k).is_some());
                facts.package_renovate = value.get("renovate").is_some();
                facts.manifest_linter |= value.get("eslintConfig").is_some()
                    || value.get("xo").is_some()
                    || value.get("biome").is_some()
                    || value.get("stylelint").is_some();
                let pkg_fmt_dep = ["dependencies", "devDependencies"].iter().any(|section| {
                    value
                        .get(*section)
                        .and_then(Value::as_object)
                        .is_some_and(|d| {
                            [
                                "prettier",
                                "@biomejs/biome",
                                "oxfmt",
                                "dprint",
                                "@antfu/eslint-config",
                                "eslint-plugin-prettier",
                            ]
                            .iter()
                            .any(|k| d.contains_key(*k))
                        })
                });
                facts.manifest_formatter |= value.get("prettier").is_some()
                    || value.get("biome").is_some()
                    || pkg_fmt_dep;
                facts.manifest_runtime_pin = value
                    .get("engines")
                    .and_then(Value::as_object)
                    .is_some_and(|m| !m.is_empty())
                    || value
                        .get("devEngines")
                        .and_then(Value::as_object)
                        .is_some_and(|m| !m.is_empty())
                    || value
                        .get("packageManager")
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.trim().is_empty())
                    || value
                        .get("volta")
                        .and_then(Value::as_object)
                        .is_some_and(|m| !m.is_empty());
                facts.manifest_license = value
                    .get("license")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty())
                    || value
                        .get("licenses")
                        .and_then(Value::as_array)
                        .is_some_and(|a| !a.is_empty());
                facts.package_valid = true;
            }
        }
        if matches!(n, "Cargo.toml" | "pyproject.toml") && path.matches('/').count() <= 2 {
            if !path.contains('/') {
                static TOML_LIC: OnceLock<Regex> = OnceLock::new();
                facts.manifest_license =
                    re(&TOML_LIC, r#"(?m)^\s*license(?:-file)?\s*="#).is_match(text);
            }
            if n == "pyproject.toml" {
                facts.manifest_linter = text.contains("[tool.ruff")
                    || text.contains("[tool.flake8")
                    || text.contains("[tool.pylint");
                facts.manifest_formatter = text.contains("[tool.black")
                    || text.contains("[tool.ruff")
                    || text.contains("[tool.yapf");
                static POETRY_PY: OnceLock<Regex> = OnceLock::new();
                facts.manifest_runtime_pin = text.contains("requires-python")
                    || (text.contains("[tool.poetry")
                        && re(&POETRY_PY, r#"(?m)^\s*python\s*=\s*["']"#).is_match(text));
            } else if n == "Cargo.toml" {
                facts.manifest_linter = text.contains("[lints.clippy]")
                    || text.contains("[workspace.lints.clippy]");
                facts.manifest_runtime_pin = text.contains("rust-version");
            }
        }
        if n == ".editorconfig" && path.matches('/').count() <= 1 {
            let mut has_style = false;
            let mut has_size = false;
            for line in text.lines() {
                let l = line.trim().to_ascii_lowercase();
                if l.is_empty() || l.starts_with('#') || l.starts_with(';') {
                    continue;
                }
                if l.starts_with("indent_style") && l.contains('=') {
                    has_style = true;
                } else if l.starts_with("indent_size") && l.contains('=') {
                    has_size = true;
                }
            }
            facts.editorconfig_has_indent = has_style && has_size;
        }
        if path.matches('/').count() <= 2 && !is_test_path(path) {
            let nl = n.to_ascii_lowercase();
            if matches!(n, "setup.cfg" | "tox.ini") {
                facts.manifest_linter |= text.contains("[flake8]")
                    || text.contains("[pylint")
                    || text.contains("[ruff");
                facts.manifest_runtime_pin |= text.contains("python_requires");
            } else if n == "setup.py" {
                facts.manifest_runtime_pin |= text.contains("python_requires");
            } else if n == "Pipfile" {
                facts.manifest_runtime_pin |= text.contains("python_version");
            } else if ext(path) == "gemspec" {
                facts.manifest_runtime_pin |= text.contains("required_ruby_version");
            } else if n == "Package.swift" {
                facts.manifest_runtime_pin |= text.contains("swift-tools-version");
            } else if matches!(n, "build.gradle" | "build.gradle.kts") {
                facts.manifest_runtime_pin |= text.contains("jvmToolchain")
                    || text.contains("JavaLanguageVersion.of")
                    || text.contains("sourceCompatibility")
                    || text.contains("targetCompatibility")
                    || text.contains("jvmTarget");
                facts.manifest_linter |= text.contains("detekt")
                    || text.contains("ktlint")
                    || text.contains("checkstyle")
                    || text.contains("spotbugs");
                facts.manifest_formatter |= text.contains("spotless")
                    || text.contains("ktlint")
                    || text.contains("ktfmt");
            } else if n == "pom.xml" {
                facts.manifest_runtime_pin |= text.contains("<java.version>")
                    || text.contains("<maven.compiler.source>")
                    || text.contains("<maven.compiler.release>")
                    || text.contains("<maven.compiler.target>")
                    || text.contains("<jdk.version>");
                facts.manifest_linter |= text.contains("checkstyle")
                    || text.contains("spotbugs")
                    || text.contains("maven-pmd-plugin")
                    || text.contains("detekt");
                facts.manifest_formatter |= text.contains("spotless")
                    || text.contains("ktlint")
                    || text.contains("fmt-maven-plugin");
            } else if matches!(n, "hugo.toml" | "hugo.yaml" | "config.toml") {
                let low = text.to_ascii_lowercase();
                facts.manifest_runtime_pin |= low.contains("hugoversion");
            } else if matches!(n, "deno.json" | "deno.jsonc") {
                facts.manifest_linter |= text.contains("\"lint\"");
                facts.manifest_formatter |= text.contains("\"fmt\"");
            } else if matches!(
                n,
                ".pre-commit-config.yaml"
                    | "lefthook.yml"
                    | ".lefthook.yml"
                    | "lefthook.yaml"
                    | "Makefile"
                    | "justfile"
                    | "Justfile"
                    | "Taskfile.yml"
                    | "composer.json"
            ) || nl.starts_with(".lintstagedrc")
                || nl.starts_with("lint-staged.config.")
            {
                static TOOL_LINT: OnceLock<Regex> = OnceLock::new();
                static TOOL_FMT: OnceLock<Regex> = OnceLock::new();
                facts.manifest_linter |= re(
                    &TOOL_LINT,
                    r"\b(?:eslint|oxlint|biome\s+(?:check|lint)|stylelint|ruff\s+check|flake8|pylint|rubocop|standardrb|golangci-lint|go\s+vet|cargo\s+clippy|phpstan|larastan|psalm|phpcs|flutter\s+analyze|dart\s+analyze|mix\s+credo|swiftlint|ktlint|detekt|deno\s+lint)\b",
                )
                .is_match(&evidence);
                facts.manifest_formatter |= re(
                    &TOOL_FMT,
                    r"\b(?:prettier|biome\s+(?:format|check)|oxfmt|dprint\s+(?:fmt|check)|rustfmt|cargo\s+fmt|gofmt|gofumpt|goimports|go\s+fmt|ruff\s+format|black\b|dart\s+format|php-cs-fixer|pint\b|mix\s+format|deno\s+fmt|swiftformat|swift-format|ktlint|spotless|clang-format|rubocop|standardrb)\b",
                )
                .is_match(&evidence);
            }
            if matches!(n, "_config.yml" | "_config.yaml") {
                facts.has_sitemap_config = evidence.contains("jekyll-sitemap");
            } else if matches!(n, "urls.py" | "settings.py") {
                facts.has_sitemap_config = evidence.contains("django.contrib.sitemaps");
            }
        }
        if (n.starts_with("tsconfig") || path.to_ascii_lowercase().contains("tsconfig"))
            && ext(path) == "json"
        {
            // Strip only standalone // comment lines, never /* ... */ which collides with globs like "@/*" and "**/*".
            let clean: String = text
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            static STRICT_TRUE: OnceLock<Regex> = OnceLock::new();
            static STRICT_FALSE: OnceLock<Regex> = OnceLock::new();
            static EXTENDS: OnceLock<Regex> = OnceLock::new();
            if re(&STRICT_TRUE, r#""strict"\s*:\s*true\b"#).is_match(&clean) {
                facts.tsconfig_strict = Some(true);
            } else if re(&STRICT_FALSE, r#""strict"\s*:\s*false\b"#).is_match(&clean) {
                facts.tsconfig_strict = Some(false);
            }
            if let Some(cap) = re(&EXTENDS, r#""extends"\s*:\s*"([^"]+)""#).captures(&clean) {
                facts.tsconfig_extends = Some(cap[1].to_string());
            }
        }
        let check_client_env = matches!(
            ext(path),
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "vue" | "svelte" | "astro"
        ) || ((n.starts_with(".env")
            || n.starts_with("env-example")
            || n.starts_with("example.env"))
            && !is_env_file(n));
        if check_client_env && !is_test_path(path) && !is_minified(path) {
            static CLIENT_SECRET: OnceLock<Regex> = OnceLock::new();
            let pat = re(
                &CLIENT_SECRET,
                r"(?-u:\b)(?:NEXT_PUBLIC|VITE|NUXT_PUBLIC|PUBLIC|EXPO_PUBLIC|REACT_APP|GATSBY|PLASMO_PUBLIC)_(?:[A-Z0-9_]*_)?(?:SECRET|PRIVATE_KEY|SERVICE_ROLE|DATABASE_URL|DB_PASSWORD|POSTGRES_PASSWORD|OPENAI_API_KEY|ANTHROPIC_API_KEY|GEMINI_API_KEY|GROQ_API_KEY|REPLICATE_API_TOKEN|SOURCE_TOKEN|WEBHOOK_SECRET|SIGNING_KEY|ADMIN_KEY|MASTER_KEY)(?:_[A-Z0-9_]*)?(?-u:\b)",
            );
            facts.client_exposed_secret = pat.find_iter(&evidence).any(|m| {
                let s = m.as_str();
                !s.contains("PUBLISHABLE")
                    && !s.contains("ANON")
                    && !s.contains("PUBLIC_KEY")
                    && !s.contains("SITE_KEY")
            });
        }
        if (UI_EXTS.contains(&ext(path))
            || TEMPLATE_EXTS.contains(&ext(path))
            || matches!(ext(path), "ts" | "js" | "mjs" | "mdx"))
            && !is_test_path(path)
            && !is_minified(path)
        {
            static HTML_TAG: OnceLock<Regex> = OnceLock::new();
            static HTML_LANG: OnceLock<Regex> = OnceLock::new();
            if n.starts_with("nuxt.config.") {
                if evidence.contains("htmlAttrs") && evidence.contains("lang") {
                    facts.has_html_tag = true;
                    facts.has_html_lang = true;
                }
            } else if let Some(m) = re(&HTML_TAG, r"(?i)<html(?:\s|>|/)").find(&evidence) {
                facts.has_html_tag = true;
                // Find the closing `>` of the `<html ...>` opening tag while skipping
                // quoted strings, `{...}` expressions, and template arrows (`%>`, `->`, `=>`).
                let bytes = evidence.as_bytes();
                let start = m.start();
                let limit = bytes.len().min(start + 512);
                let mut i = start + 5;
                let mut brace_depth = 0u32;
                let mut quote: Option<u8> = None;
                let mut end = limit;
                while i < limit {
                    let b = bytes[i];
                    if let Some(q) = quote {
                        if b == b'\\' {
                            i += 2;
                            continue;
                        }
                        if b == q {
                            quote = None;
                        }
                    } else {
                        match b {
                            b'"' | b'\'' | b'`' => quote = Some(b),
                            b'{' => brace_depth += 1,
                            b'}' => brace_depth = brace_depth.saturating_sub(1),
                            b'>' if brace_depth == 0 => {
                                let prev = if i > start { bytes[i - 1] } else { 0 };
                                if !matches!(prev, b'%' | b'-' | b'=') {
                                    end = i + 1;
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    i += 1;
                }
                while end < bytes.len() && !evidence.is_char_boundary(end) {
                    end += 1;
                }
                let tag_slice = &evidence[start..end];
                facts.has_html_lang = re(
                    &HTML_LANG,
                    r"(?i)(?:\blang\s*=|\{\.\.\.|htmlattributes|data-htmlattr|htmlattrs|tag\.attributes)",
                )
                .is_match(tag_slice);
            }
            static VIEWPORT_META: OnceLock<Regex> = OnceLock::new();
            static VIEWPORT_ZOOM_BAN: OnceLock<Regex> = OnceLock::new();
            static NEXT_VIEWPORT_BAN: OnceLock<Regex> = OnceLock::new();
            if let Some(m) = re(
                &VIEWPORT_META,
                r#"(?is)<meta\b[^>]*\bname\s*=\s*["']viewport["'][^>]*>|<meta\b[^>]*\bcontent\s*=\s*["'][^"']*width\s*=\s*device-width[^"']*["'][^>]*>"#,
            )
            .find(&evidence)
            {
                facts.has_viewport_meta = true;
                if re(
                    &VIEWPORT_ZOOM_BAN,
                    r"(?i)(?:user-scalable\s*=\s*(?:no|0)|maximum-scale\s*=\s*1(?:\.0+)?(?:\D|$))",
                )
                .is_match(m.as_str())
                {
                    facts.viewport_disables_zoom = true;
                }
            }
            if re(
                &NEXT_VIEWPORT_BAN,
                r"(?is)\bviewport\b[^;]{0,200}(?:maximumScale\s*:\s*1(?:\.0+)?(?:\D|$)|userScalable\s*:\s*false)",
            )
            .is_match(&evidence)
            {
                facts.has_viewport_meta = true;
                facts.viewport_disables_zoom = true;
            }
            static SKIP_LINK: OnceLock<Regex> = OnceLock::new();
            facts.has_skip_link = re(
                &SKIP_LINK,
                r#"(?is)(?:skip\s+to\s+(?:main\s+)?content|skip\s+navigation|skip[-_]?to[-_]?(?:main[-_]?)?content|skip[-_]?link|skipToMain(?:Content)?|SkipNavLink|<a\b[^>]*\bhref\s*=\s*["']#(?:skip|main[-_]?content|maincontent|main)["'])"#,
            )
            .is_match(&evidence);
            static GOOD_FONT: OnceLock<Regex> = OnceLock::new();
            facts.has_good_font_loading = re(
                &GOOD_FONT,
                r#"(?is)(?:next/font/|geist/font/|@fontsource(?:-variable)?/|font-display\s*:\s*(?:swap|fallback|optional)|fonts\.googleapis\.com/[^"'\s)]*display=(?:swap|fallback|optional)|<link\b[^>]*rel\s*=\s*["']preload["'][^>]*as\s*=\s*["']font["']|<link\b[^>]*as\s*=\s*["']font["'][^>]*rel\s*=\s*["']preload["']|\bfontProviders\.)"#,
            )
            .is_match(&evidence);
            facts.has_raw_custom_font = evidence.contains("@font-face")
                || evidence.contains("fonts.googleapis.com");
            static CANONICAL: OnceLock<Regex> = OnceLock::new();
            facts.has_canonical_url = re(
                &CANONICAL,
                r#"(?i)(?:rel\s*=\s*["']canonical["']|(?-u:\b)alternates(?-u:\b)[^}]{0,200}(?-u:\b)canonical(?-u:\b)|(?-u:\b)alternates\.canonical(?-u:\b)|(?-u:\b)canonical\s*=\s*\{|(?-u:\b)canonicalUrl(?-u:\b)|(?-u:\b)canonicalURL(?-u:\b))"#,
            )
            .is_match(&evidence)
                || (evidence.contains("astro-seo") && evidence.contains("canonical:"));
            facts.has_structured_data = evidence.contains("application/ld+json")
                || (evidence.contains("schema.org") && evidence.contains("@context"));
            static PAGE_TITLE_TAG: OnceLock<Regex> = OnceLock::new();
            static META_DESC_TAG: OnceLock<Regex> = OnceLock::new();
            static OBJ_TITLE: OnceLock<Regex> = OnceLock::new();
            static OBJ_DESC: OnceLock<Regex> = OnceLock::new();
            let has_meta_obj = evidence.contains("metadata")
                || evidence.contains("generateMetadata")
                || evidence.contains("useSeoMeta")
                || evidence.contains("useHead")
                || evidence.contains("getSeoMeta")
                || evidence.contains("export const meta")
                || evidence.contains("export function meta")
                || evidence.contains("seoProps")
                || evidence.contains("SEOProps")
                || (n.starts_with("nuxt.config.") && evidence.contains("head:"));
            facts.has_page_title = re(
                &PAGE_TITLE_TAG,
                r"(?i)<title(?-u:\b)|<SEO(?-u:\b)[^>]{0,200}(?-u:\b)title\s*=",
            )
            .is_match(&evidence)
                || (has_meta_obj && re(&OBJ_TITLE, r"(?-u:\b)title\s*:").is_match(&evidence));
            facts.has_meta_description = re(
                &META_DESC_TAG,
                r#"(?i)<meta(?-u:\b)[^>]{0,200}(?-u:\b)name\s*=\s*["']description["']|(?-u:\b)name\s*:\s*["']description["']|<SEO(?-u:\b)[^>]{0,200}(?-u:\b)description\s*="#,
            )
            .is_match(&evidence)
                || (has_meta_obj && re(&OBJ_DESC, r"(?-u:\b)description\s*:").is_match(&evidence));
            static IMG_OPT: OnceLock<Regex> = OnceLock::new();
            static RAW_IMG: OnceLock<Regex> = OnceLock::new();
            facts.has_image_opt = re(
                &IMG_OPT,
                r#"(?is)(?:["']next/image["']|["']astro:assets["']|["']@nuxt/image["']|["']gatsby-plugin-image["']|["']@unpic/|\bImage\b[^;\n]*from\s+["']@shopify/hydrogen["']|<img\b[^>]*\bsrcset\s*=|\bsrcSet\s*[:=]|<picture\b)"#,
            )
            .is_match(&evidence);
            facts.has_raw_img = re(&RAW_IMG, r"(?i)<img\b").is_match(&evidence);
            static RAW_CARD: OnceLock<Regex> = OnceLock::new();
            facts.has_raw_card_input = re(
                &RAW_CARD,
                r#"(?is)<input\b[^>]*\b(?:autocomplete\s*=\s*["']cc-(?:number|csc)["']|name\s*=\s*["'](?:card_?number|credit_?card_?number|cc_?number|card_?cvv|card_?cvc)["'])"#,
            )
            .is_match(&evidence);
            if matches!(
                ext(path),
                "html" | "htm" | "tsx" | "jsx" | "js" | "astro" | "vue" | "svelte" | "erb" | "mdx"
            ) {
                let (img_total, img_missing) = scan_img_alt(&evidence);
                facts.has_img_tag = img_total > 0;
                facts.img_total = img_total;
                facts.img_missing_alt = img_missing;
                if ext(path) != "mdx" {
                    let (input_total, input_unlabelled) = scan_form_inputs(path, &evidence);
                    facts.form_input_total = input_total;
                    facts.form_input_unlabelled = input_unlabelled;
                }
            }
        }
        if !is_test_path(path)
            && !is_minified(path)
            && matches!(
                ext(path),
                "ts" | "tsx" | "js" | "jsx" | "mjs" | "go" | "py" | "rb" | "rs" | "php" | "erb" | "html" | "vue" | "svelte" | "dart" | "java" | "kt" | "swift"
            )
        {
            static ACCT_DEL: OnceLock<Regex> = OnceLock::new();
            let lp = path.to_ascii_lowercase();
            if checks::is_account_area_path(&lp) {
                facts.has_account_deletion = re(
                    &ACCT_DEL,
                    r#"(?i-u)(?:\bdeleteAccount(?:Mutation)?\b|\bdeleteOwn(?:User|Account)\b|\bdeleteMyAccount\b|\bdelete_user_me\b|\bdelete_account\b|@Delete\(\s*['"]me['"]\s*\)|\.delete\(\s*['"]/(?:users/)?me['"]|deleteUser\s*:\s*\{(?u:[^}]){0,120}enabled\s*:\s*true|current_user\.destroy|request\.user\.delete\(\)|->user\(\)->delete\(\)|Auth::user\(\)->delete\(\)|Delete account|Delete my account|Close account)"#,
                )
                .is_match(&evidence);
            }
            static HEALTH_EP: OnceLock<Regex> = OnceLock::new();
            facts.has_health_endpoint = re(
                &HEALTH_EP,
                r#"(?i-u)(?:["'`]/(?:api/(?:v\d+/)?(?:utils/)?|actuator/)?(?:_?_?health(?:z|[-_]?check)?|readyz?|readiness|livez?|liveness|ping|up)/?["'`]|["']rails/health(?:#show)?|\bget\s+["']/?up["']\s*=>|\bhealth\s*:\s*['"]/up['"]|@(?:Controller|Get|GetMapping|RequestMapping)\(\s*["']/?(?:health(?:z|[-_]?check)?|readyz?|livez?|up)["']\s*\)|\bpath\(\s*["']/?(?:health(?:z|[-_]?check)?|readyz?|livez?|up)/?["']|\bapp\.get\(\s*["'](?:health(?:z|[-_]?check)?|readyz?|livez?|up)["'])"#,
            )
            .is_match(&evidence);
            facts.has_structured_logging = evidence.contains("\"log/slog\"")
                || evidence.contains("from 'pino'")
                || evidence.contains("from \"pino\"")
                || evidence.contains("from 'winston'")
                || evidence.contains("from \"winston\"")
                || evidence.contains("from 'bunyan'")
                || evidence.contains("from \"bunyan\"")
                || (evidence.contains("@nestjs/common") && evidence.contains("Logger"));
            static TAX_HANDLING: OnceLock<Regex> = OnceLock::new();
            facts.has_tax_handling = re(
                &TAX_HANDLING,
                r"(?i)(?:automatic_tax\s*[:=]\s*\{?\s*enabled\s*[:=]\s*true|\bautomatic_taxes\b|\btax_total\b|\btotalTax(?:Amount)?\b|\bcalculateTax\b)",
            )
            .is_match(&evidence);
        }
        if (STYLE_EXTS.contains(&ext(path)) || TEMPLATE_EXTS.contains(&ext(path)))
            && !is_test_path(path)
            && !is_minified(path)
        {
            static DARK_MODE: OnceLock<Regex> = OnceLock::new();
            // Exclude `<link ... media="(prefers-color-scheme: dark)">` favicon-only hints.
            let is_css = matches!(ext(path), "css" | "scss" | "sass" | "less");
            let dark_css = is_css
                && (evidence.contains("prefers-color-scheme: dark")
                    || evidence.contains("prefers-color-scheme:dark")
                    || evidence.contains("light-dark(")
                    || re(
                        &DARK_MODE,
                        r#"(?i)(?:^|[\s,{])(?:body\.dark(?-u:\b)|\.dark(?-u:\b)|\.dark-theme(?-u:\b)|\.theme-dark(?-u:\b)|\[data-theme\s*=\s*["']dark["']\]|\[data-mode\s*=\s*["']dark["']\]|color-scheme\s*:\s*(?:light\s+dark|dark\s+light)|@custom-variant\s+dark(?-u:\b))"#,
                    )
                    .is_match(&evidence));
            static DARK_TW: OnceLock<Regex> = OnceLock::new();
            let dark_ui = re(
                &DARK_TW,
                r#"(?:[\s"'`])dark:(?:bg|text|border|from|to|via|ring|fill|stroke|prose|divide|placeholder|hover|focus)-[a-z0-9]|(?-u:\b)matchMedia\(\s*['"]\(prefers-color-scheme:\s*dark\)['"]\s*\)|<ThemeProvider(?-u:\b)|(?-u:\b)useTheme\s*\(|(?-u:\b)useColorMode\s*\(|classList\.(?:add|toggle)\(\s*['"]dark['"]|(?-u:\b)(?:theme|colorScheme|colorMode)\s*===?\s*["']dark["']|(?-u:\b)theme\s*===?\s*["']light["']\s*\?\s*["']dark["']"#,
            )
            .is_match(&evidence);
            facts.has_dark_mode = dark_css || dark_ui;
        }
        if !is_test_path(path)
            && !is_minified(path)
            && matches!(ext(path), "php" | "py" | "rb")
        {
            facts.has_rate_limit_config = evidence.contains("RateLimiter::for")
                || evidence.contains("throttle:")
                || evidence.contains("DEFAULT_THROTTLE_CLASSES")
                || evidence.contains("AnonRateThrottle")
                || evidence.contains("UserRateThrottle")
                || evidence.contains("rate_limit to:");
        }
        if !is_test_path(path)
            && !is_minified(path)
            && (matches!(
                ext(path),
                "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "rb" | "py" | "go" | "php" | "java" | "kt" | "html" | "htm" | "njk" | "liquid" | "hbs" | "erb" | "svelte" | "vue" | "astro" | "json" | "toml" | "yml" | "yaml" | "conf"
            ) || matches!(n.to_ascii_lowercase().as_str(), "_headers" | "caddyfile"))
        {
            static CSP_HDR: OnceLock<Regex> = OnceLock::new();
            let has_header = re(
                &CSP_HDR,
                r#"(?i-u)(?:["'`]content-security-policy(?:-report-only)?["'`]|http-equiv\s*=\s*["']content-security-policy["']|\bcreateContentSecurityPolicy\b|\bcontent_security_policy\s+do\b|\bhelmet\.contentSecurityPolicy\s*\(|\bcontentSecurityPolicy\s*:\s*\{|\bcontentSecurityPolicy\s*\(|\bCSP_DEFAULT_SRC\b|\bCONTENT_SECURITY_POLICY\s*=|\bTalisman\s*\(|\bsecureHeaders\s*\(|SecureHeaders::Configuration)"#,
            )
            .is_match(&evidence);
            let helmet_call = evidence.contains("helmet(")
                && !evidence.contains("contentSecurityPolicy: false")
                && !evidence.contains("contentSecurityPolicy:false");
            static FRAMEWORK_CSP: OnceLock<Regex> = OnceLock::new();
            let nl = n.to_ascii_lowercase();
            let framework_csp = (nl.starts_with("svelte.config.")
                || nl.starts_with("astro.config."))
                && re(&FRAMEWORK_CSP, r"\bcsp\s*:\s*(?:\{|true\b)").is_match(&evidence);
            // MV3 browser extensions enforce a strict default CSP automatically unless
            // the manifest explicitly weakens it with unsafe-eval or unsafe-inline.
            let is_ext_manifest_file = nl == "manifest.json"
                || nl == "manifest.ts"
                || nl == "manifest.js"
                || (nl.starts_with("manifest.") && ext(path) == "json");
            facts.is_webext_manifest = is_ext_manifest_file && evidence.contains("manifest_version");
            let is_mv3_manifest = is_ext_manifest_file
                && (evidence.contains("\"manifest_version\": 3")
                    || evidence.contains("\"manifest_version\":3")
                    || evidence.contains("manifest_version: 3"))
                && !evidence.contains("unsafe-eval")
                && !evidence.contains("unsafe-inline");
            let ext_manifest_csp = is_mv3_manifest
                || (is_ext_manifest_file
                    && evidence.contains("content_security_policy")
                    && !evidence.contains("unsafe-eval"));
            let proxy_or_headers_file = matches!(nl.as_str(), "_headers" | "nginx.conf" | "caddyfile")
                && evidence.to_ascii_lowercase().contains("content-security-policy");
            facts.has_csp_header =
                has_header || helmet_call || framework_csp || ext_manifest_csp || proxy_or_headers_file;
        }
        if n == ".gitignore" {
            for raw_line in text.lines() {
                let l = raw_line.trim();
                if l.starts_with('#') || l.starts_with('!') || l.is_empty() {
                    continue;
                }
                if l == ".env"
                    || l == "/.env"
                    || l == "**/.env"
                    || l == ".env*"
                    || l == ".env.*"
                    || l == "*.env"
                    || l.starts_with(".env.")
                    || l.ends_with("/.env")
                {
                    facts.gitignore_ignores_env = true;
                }
                if l == ".env.local"
                    || l == "/.env.local"
                    || l == "*.local"
                    || l == ".env*.local"
                    || l == ".env.*.local"
                    || l == ".env*"
                    || l == ".env.*"
                {
                    facts.gitignore_ignores_env_local = true;
                }
            }
        }
        if matches!(
            n.to_ascii_lowercase().as_str(),
            "compose.yml"
                | "compose.yaml"
                | "compose.example.yml"
                | "docker-compose.yml"
                | "docker-compose.yaml"
        ) {
            let low = text.to_ascii_lowercase();
            facts.compose_has_persistent_db = [
                "postgres",
                "postgis",
                "timescaledb",
                "mysql",
                "mariadb",
                "mongo",
                "cockroach",
                "clickhouse",
                "mssql",
            ]
            .iter()
            .any(|db| low.contains(db));
        }
        if ext(path) == "rs" && !is_test_path(path) {
            facts.has_inline_rust_tests =
                text.contains("#[cfg(test)]") || text.contains("#[test]");
        }
        if matches!(n, ".golangci.yml" | ".golangci.yaml" | ".golangci.toml") {
            facts.manifest_formatter = text.contains("gofmt")
                || text.contains("gofumpt")
                || text.contains("goimports");
        }
        if path.matches('/').count() <= 2 {
            if n == "go.mod" {
                static GO_VER: OnceLock<Regex> = OnceLock::new();
                facts.manifest_runtime_pin =
                    re(&GO_VER, r"(?m)^(?:go\s+\d+\.\d+|toolchain\s+go)").is_match(text);
                facts.go_mod_has_require = text.contains("require");
            } else if n == "pubspec.yaml" {
                facts.manifest_runtime_pin =
                    text.contains("environment:") && text.contains("sdk:");
            } else if n == "Gemfile" {
                static RB_VER: OnceLock<Regex> = OnceLock::new();
                facts.manifest_runtime_pin =
                    re(&RB_VER, r#"(?m)^\s*ruby\s+["']"#).is_match(text);
            } else if n == "composer.json" {
                facts.manifest_runtime_pin = text.contains("\"php\"");
            }
        }
        if matches!(
            n,
            "requirements.txt"
                | "requirements-dev.txt"
                | "dev-requirements.txt"
                | "pyproject.toml"
                | "Pipfile"
                | "Gemfile"
                | "go.mod"
                | "Cargo.toml"
                | "composer.json"
                | "pubspec.yaml"
                | "mix.exs"
                | "Package.swift"
                | "pom.xml"
                | "build.gradle"
                | "build.gradle.kts"
        ) {
            for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || "-_/@.".contains(c))) {
                if !word.is_empty() {
                    facts
                        .deps
                        .insert(format!("{n}:{}", word.to_ascii_lowercase()));
                }
            }
        }

        facts.has_icons = evidence.contains("icons");
        facts.icon_links = extract_icon_links(&evidence);
        // A page's `rel="manifest"` may link a file of any name, so any JSON
        // object that could hold icons keeps their sources.
        if text.trim_start().starts_with('{') && text.contains("icons") {
            facts.manifest_icons = serde_json::from_str::<Value>(text)
                .ok()
                .and_then(|v| v.get("icons").and_then(Value::as_array).cloned())
                .unwrap_or_default()
                .into_iter()
                .filter_map(|i| i.get("src").and_then(Value::as_str).map(str::to_string))
                .collect();
        }
        facts.error_boundary = text.contains("ErrorBoundary")
            || text.contains("errorComponent")
            || text.contains("componentDidCatch")
            || text.contains("getDerivedStateFromError");
        static CATCH_ALL: OnceLock<Regex> = OnceLock::new();
        facts.catch_all = re(
            &CATCH_ALL,
            r#"path\s*[=:]\s*\{?\s*["'`](\*|/\*|\*\*)["'`]|/:pathMatch\(\.\*\)\*|/:catchAll\(\.\*\)|\bnotFoundComponent\s*[:=]"#,
        )
        .is_match(text);
        facts.social_preview = {
            let t = evidence.as_str();
            t.contains("og:image")
                || t.contains("twitter:image")
                || (t.contains("useSeoMeta") && t.contains("ogImage"))
                || (t.contains("openGraph") && (t.contains("images") || t.contains("image")))
        };
        static CAPTURE: OnceLock<Regex> = OnceLock::new();
        let capture = re(
            &CAPTURE,
            r#"\bcapture_exceptions["']?\s*[:=]\s*(?:true|True|\{)|\bposthog\??\.captureException\b|["'`]\$exception["'`]|\bsentry-cdn\.com/|\.ingest\.(?:[a-z]{2}\.)?sentry\.io\b|\b_rollbarConfig\b|\bDD_RUM\.init\b|\bdatadoghq-browser-agent\b|\bcdn\.logrocket\.(?:io|com)/|\bjs\.honeybadger\.io/|\bbugsnag(?:\.min)?\.js\b"#,
        );
        facts.captures_errors = capture.is_match(&evidence);

        static MOTION: OnceLock<Regex> = OnceLock::new();
        static GUARD: OnceLock<Regex> = OnceLock::new();
        let motion = re(
            &MOTION,
            r#"@keyframes\b|\banimation\s*:|\btransition\s*:|\banimate-[\w\[]+|\.animate\s*\(|\b(?:in|out|transition):[a-z]|\btransition:[a-z]|<motion\."#,
        );
        let guard = re(
            &GUARD,
            r"prefers-reduced-motion|\bmotion-(safe|reduce):|\buseReducedMotion\b|\breducedMotion\b|\bMotionConfig\b",
        );
        facts.motion_guard = guard.is_match(&evidence);
        facts.has_motion = motion
            .find_iter(&evidence)
            .any(|m| m.as_str() != "animate-none")
            || tailwind_transition(&evidence);

        static COLOR_VAR: OnceLock<Regex> = OnceLock::new();
        static COLOR_USE: OnceLock<Regex> = OnceLock::new();
        static HARD: OnceLock<Regex> = OnceLock::new();
        static THEME: OnceLock<Regex> = OnceLock::new();
        let color_var = re(
            &COLOR_VAR,
            r"(?i)--[\w-]+\s*:\s*(#[0-9a-f]{3,8}\b|rgba?\(|hsla?\(|oklch\(|oklab\(|lab\(|lch\(|color-mix\()",
        );
        let color_use = re(&COLOR_USE, r"\bvar\(\s*(--[\w-]+)\s*[,)]");
        let hard = re(&HARD, r"(?i)#[0-9a-f]{6}\b|#[0-9a-f]{3}\b|\brgba?\(\s*\d");
        let theme = re(
            &THEME,
            r"\b(createTheme|extendTheme|createStitches|defineTokens|defineSemanticTokens|createGlobalTheme|createThemeContract)\s*\(",
        );
        for m in color_var.find_iter(&evidence) {
            let property = m.as_str().split(':').next().unwrap_or("");
            if !["--swiper-", "--tw-", "--bs-", "--mdc-"]
                .iter()
                .any(|p| property.starts_with(p))
            {
                facts.design_vars.insert(property.trim().to_string());
            }
        }
        facts
            .design_uses
            .extend(color_use.captures_iter(&evidence).map(|c| c[1].to_string()));
        facts.design_theme = theme.is_match(&evidence)
            || (evidence.contains("@theme") && evidence.contains("--color-"));
        facts.design_tailwind_colors =
            name(path).starts_with("tailwind.config.") && evidence.contains("colors");
        let stripped = color_var.replace_all(&evidence, "");
        facts.hardcoded_colors = hard
            .find_iter(&stripped)
            .filter(|m| m.start() == 0 || stripped.as_bytes()[m.start() - 1] != b'&')
            .count();

        facts.giant_lines = Some(text.lines().count());
        let head = text
            .lines()
            .take(5)
            .collect::<Vec<_>>()
            .join("\n")
            .to_ascii_lowercase();
        facts.generated = head.contains("@generated")
            || head.contains("do not edit")
            || head.contains("auto-generated")
            || head.contains("autogenerated");
        static API_ONLY: OnceLock<Regex> = OnceLock::new();
        facts.rails_api_only =
            re(&API_ONLY, r"\bconfig\.api_only\s*=\s*true\b").is_match(&evidence);
        if matches!(path, "config/routes.rb" | "routes/web.php") || name(path) == "urls.py" {
            static R_PRIV: OnceLock<Regex> = OnceLock::new();
            static R_TERMS: OnceLock<Regex> = OnceLock::new();
            facts.routes_privacy = re(
                &R_PRIV,
                r#"(?i)(?:\bget\s+["']/?|Route::(?:get|view)\(\s*["']/?|\bpath\(\s*["']/?)privacy(?:[-_]policy)?/?["']"#,
            )
            .is_match(&evidence);
            facts.routes_terms = re(
                &R_TERMS,
                r#"(?i)(?:\bget\s+["']/?|Route::(?:get|view)\(\s*["']/?|\bpath\(\s*["']/?)(?:terms(?:[-_]of[-_](?:service|use))?|tos)/?["']"#,
            )
            .is_match(&evidence);
        }
        let lower_path = path.to_ascii_lowercase();
        if lower_path.ends_with(".up.sql") {
            facts.migration_seen = true;
        } else if matches!(
            ext(path),
            "rb" | "php" | "js" | "ts" | "cjs" | "mjs" | "sql"
        ) {
            facts.migration_seen = false;
        }
        if ext(path) == "rb" && lower_path.contains("db/migrate/") {
            facts.migration_seen = true;
            facts.migration_missing = !(text.contains("def change")
                || text.contains("def down")
                || text.contains("def self.down"));
        } else if ext(path) == "py" && lower_path.contains("alembic/versions/") {
            if text.contains("def upgrade") {
                facts.migration_seen = true;
                facts.migration_missing = !text.contains("def downgrade");
            }
        } else if ext(path) == "php"
            && lower_path.contains("migrations/")
            && text.contains("function up")
        {
            facts.migration_seen = true;
            facts.migration_missing = !text.contains("function down");
        } else if ["js", "ts", "cjs", "mjs"].contains(&ext(path))
            && lower_path.contains("migrations/")
        {
            static UP: OnceLock<Regex> = OnceLock::new();
            static DOWN: OnceLock<Regex> = OnceLock::new();
            let up = re(
                &UP,
                r"\b(exports\.up|function\s+up|async\s+up\s*\(|\bup\s*[:=]\s*(async\s*)?(\(|function)|public\s+async\s+up\s*\()",
            );
            let down = re(
                &DOWN,
                r"\b(exports\.down|function\s+down|async\s+down\s*\(|\bdown\s*[:=]\s*(async\s*)?(\(|function)|public\s+async\s+down\s*\()",
            );
            facts.migration_seen = up.is_match(&text);
            facts.migration_missing = facts.migration_seen && !down.is_match(&text);
        } else if ext(path) == "sql"
            && !lower_path.ends_with(".up.sql")
            && !lower_path.ends_with(".down.sql")
        {
            let marker = if text.contains("-- migrate:up") {
                Some("-- migrate:down")
            } else if text.contains("-- +goose Up") {
                Some("-- +goose Down")
            } else {
                None
            };
            if let Some(marker) = marker {
                facts.migration_seen = true;
                let body = text.split(marker).nth(1).unwrap_or("");
                facts.migration_missing = !body
                    .lines()
                    .map(str::trim)
                    .any(|l| !l.is_empty() && !l.starts_with("--"));
            }
        }

        if n.starts_with("next-sitemap") {
            facts.generates_robots_txt = evidence.contains("generateRobotsTxt")
                && !evidence.contains("generateRobotsTxt: false")
                && !evidence.contains("generateRobotsTxt:false");
        }
        if n.starts_with("astro.config.") {
            static DIR: OnceLock<Regex> = OnceLock::new();
            let dir = re(
                &DIR,
                r#"\b(srcDir|publicDir)\s*:\s*['"`](?:\./)?([^'"`]+?)/?['"`]"#,
            );
            for capture in dir.captures_iter(text) {
                if &capture[1] == "srcDir" {
                    facts.astro_src_dir = Some(capture[2].to_string());
                } else {
                    facts.astro_public_dir = Some(capture[2].to_string());
                }
            }
        }

        let ci_file = (path.starts_with(".github/workflows/")
            && matches!(ext(path), "yml" | "yaml"))
            || matches!(
                path,
                ".gitlab-ci.yml"
                    | ".circleci/config.yml"
                    | "bitbucket-pipelines.yml"
                    | "azure-pipelines.yml"
            );
        if ci_file {
            static CI_TEST: OnceLock<Regex> = OnceLock::new();
            static CI_TRIGGER: OnceLock<Regex> = OnceLock::new();
            let test = re(
                &CI_TEST,
                r#"(?m)(?:^|&&|;|\|\|)[ \t]*['"]?(?:(?:bundle[ \t]+exec)[ \t]+)?(?:\./)?(?:\b(npm|pnpm|yarn|bun)\s+(?:(?:-r|--filter\s+\S+)\s+)?(run\s+)?test\b|\bnpm\s+t\b|\b(npx|pnpx|bunx)\s+(vitest|jest|playwright|mocha|ava)\b|\bvitest\b|\bjest\b|\bplaywright\s+test\b|\bpytest\b|\bcargo\s+(test|nextest)\b|\bgo\s+test\b|\brspec\b|\bphpunit\b|\bpest\b|\bmix\s+test\b|\bdeno\s+test\b|\bgradlew?\s+(test|check)\b|\bmvnw?\b.*\b(test|verify)\b|\bdotnet\s+test\b|\b(turbo|nx)\s+(run\s+)?test\b|\b(make|just)\s+(test|check)\b|\bnode\s+--test\b|\byarn\s+workspaces\b[^\n]*\btest\b|\bnx\s+run-many\b[^\n]*\s(?:-t|--target[= ])\s*test\b|\bbin/rails\s+test\b|\brake\s+(test|spec)\b|\btox\b|\bnox\b|\bswift\s+test\b|\bflutter\s+test\b)"#,
            );
            let trigger = re(&CI_TRIGGER, r"\b(push|pull_request|pull_request_target)\b");
            let ci = evidence_text(path, text);
            let commands = ci_commands(&ci);
            let unknown = ci.lines().any(|l| {
                (l.contains("uses:")
                    && !l.contains("actions/checkout@")
                    && !l.contains("actions/setup-"))
                    || l.trim_start().starts_with("- task:")
            }) || !ci_known_non_test_commands(&commands);
            facts.ci_test = test.is_match(&commands);
            facts.ci_trigger = !path.starts_with(".github/")
                || trigger.is_match(ci.split("\njobs:").next().unwrap_or(&ci));
            facts.ci_unknown = unknown;
            static CI_LINT: OnceLock<Regex> = OnceLock::new();
            facts.ci_linter = re(
                &CI_LINT,
                r"\b(?:cargo\s+clippy|golangci-lint|go\s+vet|staticcheck|ruff\s+check|flake8|pylint|rubocop|standardrb|brakeman|eslint|next\s+lint|nuxt\s+lint|oxlint|biome\s+(?:check|lint)|stylelint|phpstan|larastan|psalm|phpcs|swiftlint|ktlint|detekt|flutter\s+analyze|dart\s+analyze|mix\s+credo|deno\s+lint|(?:npm|pnpm|yarn|bun)\s+(?:(?:-r|--filter\s+\S+)\s+)?(?:run\s+)?lint|(?:turbo|nx)\s+(?:run\s+)?lint|(?:make|just)\s+lint)\b",
            )
            .is_match(&commands)
                || ci.contains("golangci-lint-action")
                || ci.contains("ruff-action")
                || ci.contains("clippy-action")
                || ci.contains("super-linter");
            static CI_FMT: OnceLock<Regex> = OnceLock::new();
            facts.ci_formatter = re(
                &CI_FMT,
                r"\b(?:cargo\s+fmt|rustfmt|gofmt|gofumpt|goimports|go\s+fmt|prettier|biome\s+(?:format|check)|oxfmt|dprint\s+(?:check|fmt)|ruff\s+format|black\b|dart\s+format|mix\s+format|deno\s+fmt|pint\b|php-cs-fixer|ktlint|spotless|swiftformat|swift-format|clang-format|rubocop|standardrb|(?:npm|pnpm|yarn|bun)\s+(?:(?:-r|--filter\s+\S+)\s+)?(?:run\s+)?(?:format|fmt)|(?:make|just)\s+(?:format|fmt))\b",
            )
            .is_match(&commands);
            facts.ci_release_notes = ci.contains("release-please")
                || ci.contains("release-drafter")
                || ci.contains("changesets/action")
                || ci.contains("semantic-release");
            if path.starts_with(".github/workflows/") {
                let (ext_uses, unpinned) = check_workflow_action_pins(text);
                facts.ci_uses_external = ext_uses;
                facts.ci_uses_unpinned = unpinned;
                facts.ci_least_privilege = check_workflow_permissions(text);
                static PR_DEPLOY: OnceLock<Regex> = OnceLock::new();
                let trigger_header = ci.split("\njobs:").next().unwrap_or(&ci);
                let triggers_pr = trigger_header.contains("pull_request")
                    || trigger_header.contains("deployment_status");
                facts.ci_preview_deploy = triggers_pr
                    && re(
                        &PR_DEPLOY,
                        r"(?i)(?:vercel-action|actions-netlify|wrangler-action|pages-action|flyctl-actions|vercel\s+deploy|netlify\s+deploy|wrangler\s+(?:pages\s+)?deploy|deploy[-_ ]?preview|preview[-_ ]?deploy|deployment_status)",
                    )
                    .is_match(&ci);
                static DB_BAK: OnceLock<Regex> = OnceLock::new();
                facts.has_db_backup_config = trigger_header.contains("schedule")
                    && re(
                        &DB_BAK,
                        r"(?i)\b(?:pg_dump|mysqldump|mongodump|pgbackrest|wal-g|litestream|backup[-_]?db|db[-_]?backup)\b",
                    )
                    .is_match(&ci);
            }
        }
        if matches!(ext(path), "tf" | "hcl") && !is_test_path(path) {
            facts.has_db_backup_config = evidence.contains("backup_retention_period")
                || evidence.contains("backup_configuration")
                || evidence.contains("automated_backup");
        }

        // Already cut to MAX_BYTES above; a cut through a character decodes a
        // few bytes longer, and the sample still stands, as the old read's did.
        if whole_candidate(path) {
            facts.whole = Some(Rc::from(text));
        }
        facts
    }
}

fn whole_candidate(path: &str) -> bool {
    let n = name(path);
    let depth = path.matches('/').count();
    depth == 0
        && matches!(
            n.to_ascii_lowercase().as_str(),
            "readme" | "readme.md" | "readme.markdown" | "readme.txt" | "readme.rst"
        )
}

/// Finds the exclusive byte end of a JSX/HTML tag starting at `start`, tracking quotes and
/// `{...}` brace expressions so arrow functions like `onLoad={() => ...}` do not terminate early.
/// Returns `Some(end)` when closed within 2048 bytes, or `None` (caller advances past `start`).
fn find_tag_end(bytes: &[u8], start: usize, after_name: usize) -> Option<usize> {
    let len = bytes.len();
    let limit = len.min(start + 2048);
    let mut j = after_name;
    let mut brace_depth = 0u32;
    let mut quote: Option<u8> = None;
    while j < limit {
        let b = bytes[j];
        if let Some(q) = quote {
            if b == b'\\' {
                j += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
        } else {
            match b {
                b'"' | b'\'' | b'`' => quote = Some(b),
                b'{' => brace_depth += 1,
                b'}' => brace_depth = brace_depth.saturating_sub(1),
                b'>' if brace_depth == 0 => return Some(j + 1),
                _ => {}
            }
        }
        j += 1;
    }
    None
}

/// Returns `(total_imgs, missing_alt_imgs)` in a single linear O(n) pass over `text`.
fn scan_img_alt(text: &str) -> (u32, u32) {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut total = 0u32;
    let mut missing = 0u32;
    while i + 5 < len {
        if bytes[i] == b'<' {
            let is_lower_img = bytes[i + 1..].starts_with(b"img")
                && bytes.get(i + 4).is_some_and(|b| b.is_ascii_whitespace());
            let is_upper_img = (bytes[i + 1..].starts_with(b"Image")
                && bytes.get(i + 6).is_some_and(|b| b.is_ascii_whitespace()))
                || (bytes[i + 1..].starts_with(b"Picture")
                    && bytes.get(i + 8).is_some_and(|b| b.is_ascii_whitespace()));
            if is_lower_img || is_upper_img {
                let after = i + if is_lower_img { 4 } else { 6 };
                if let Some(end) = find_tag_end(bytes, i, after) {
                    let lower_tag = text[i..end].to_ascii_lowercase();
                    if lower_tag.contains("src")
                        || lower_tag.contains("data=")
                        || lower_tag.contains("{...")
                    {
                        total = total.saturating_add(1);
                        let has_alt = lower_tag.contains("alt=")
                            || lower_tag.contains("alt =")
                            || lower_tag.contains("{alt}")
                            || lower_tag.contains("[alt]")
                            || lower_tag.contains(":alt")
                            || lower_tag.contains("alt:")
                            || lower_tag.contains("{...")
                            || lower_tag.contains("aria-hidden=\"true\"")
                            || lower_tag.contains("aria-hidden='true'")
                            || lower_tag.contains("aria-hidden={true}")
                            || lower_tag.contains("role=\"presentation\"")
                            || lower_tag.contains("role=\"none\"");
                        if !has_alt && is_lower_img {
                            missing = missing.saturating_add(1);
                        }
                    }
                    i = end;
                    continue;
                }
                i = (i + 2048).min(len);
                continue;
            }
        }
        i += 1;
    }
    (total, missing)
}

/// Checks if `bytes[pos..]` starts with an ASCII case-insensitive tag name followed by a boundary.
fn match_tag_ci(bytes: &[u8], pos: usize, tag: &[u8]) -> Option<usize> {
    let end = pos + tag.len();
    if end > bytes.len() || !bytes[pos..end].eq_ignore_ascii_case(tag) {
        return None;
    }
    let next = bytes.get(end).copied();
    if next.is_some_and(|b| b.is_ascii_whitespace() || b == b'>' || b == b'/') {
        Some(end)
    } else {
        None
    }
}

/// Returns `(total_inputs, unlabelled_inputs)` in a single linear O(n) pass over `text`.
/// Tracks `<label>`/`<Label>`/`<FormLabel>`/`<FormField>` nesting in O(1) without backward scans.
fn scan_form_inputs(path: &str, text: &str) -> (u32, u32) {
    let lower_path = path.to_ascii_lowercase();
    let n = name(&lower_path);
    // Skip reusable low-level UI input primitive wrappers (labels are passed by callers).
    if (lower_path.contains("/ui/")
        || lower_path.contains("/primitives/")
        || lower_path.contains("/components/input"))
        && matches!(
            n,
            "input.tsx"
                | "input.jsx"
                | "input.js"
                | "textarea.tsx"
                | "textarea.jsx"
                | "textarea.js"
                | "index.tsx"
        )
        && text.contains("forwardRef")
    {
        return (0, 0);
    }
    let file_has_label = text.contains("<label")
        || text.contains("<Label")
        || text.contains("<FormLabel")
        || text.contains("<InputLabel")
        || text.contains("<FormControl")
        || text.contains("<FormField")
        || text.contains("mat-label")
        || text.contains("<mat-form-field")
        || text.contains("label_tag")
        || text.contains(".label ");
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut total = 0u32;
    let mut unlabelled = 0u32;
    let mut label_depth = 0usize;
    while i + 5 < len {
        if bytes[i] == b'<' {
            // Track enclosing `<label>` / `<Label>` / `<FormLabel>` / `<Field>` / `<FormField>` linearly.
            if bytes.get(i + 1) == Some(&b'/') {
                if match_tag_ci(bytes, i + 2, b"label").is_some()
                    || match_tag_ci(bytes, i + 2, b"formlabel").is_some()
                    || match_tag_ci(bytes, i + 2, b"formfield").is_some()
                    || match_tag_ci(bytes, i + 2, b"field").is_some()
                {
                    label_depth = label_depth.saturating_sub(1);
                }
                i += 2;
                continue;
            }
            if let Some(after_lbl) = match_tag_ci(bytes, i + 1, b"label")
                .or_else(|| match_tag_ci(bytes, i + 1, b"formlabel"))
                .or_else(|| match_tag_ci(bytes, i + 1, b"formfield"))
                .or_else(|| match_tag_ci(bytes, i + 1, b"field"))
            {
                if let Some(end) = find_tag_end(bytes, i, after_lbl) {
                    let self_closing = end >= 2 && bytes[end - 2] == b'/';
                    if !self_closing {
                        label_depth += 1;
                    }
                    i = end;
                    continue;
                }
            }

            let tag_match = if let Some(after) = match_tag_ci(bytes, i + 1, b"input") {
                let is_comp = bytes[i + 1] == b'I';
                Some((after, is_comp))
            } else if let Some(after) = match_tag_ci(bytes, i + 1, b"textarea") {
                let is_comp = bytes[i + 1] == b'T';
                Some((after, is_comp))
            } else {
                None
            };
            if let Some((after, is_component)) = tag_match {
                if let Some(end) = find_tag_end(bytes, i, after) {
                    let lower_tag = text[i..end].to_ascii_lowercase();
                    // Non-interactive, hidden, or file-picker inputs (usually driven by custom triggers)
                    let non_interactive = [
                        "hidden", "file", "submit", "button", "reset", "image",
                    ]
                    .iter()
                    .any(|ty| {
                        lower_tag.contains(&format!("type=\"{ty}\""))
                            || lower_tag.contains(&format!("type='{ty}'"))
                            || lower_tag.contains(&format!("type={{\"{ty}\"}}"))
                            || lower_tag.contains(&format!("type={{'{ty}'}}"))
                    }) || lower_tag.contains("aria-hidden=\"true\"")
                        || lower_tag.contains("aria-hidden='true'")
                        || lower_tag.contains("aria-hidden={true}");
                    if !non_interactive {
                        total = total.saturating_add(1);
                        let has_direct_label = lower_tag.contains("aria-label")
                            || lower_tag.contains("aria-labelledby")
                            || lower_tag.contains("title=")
                            || lower_tag.contains("label=")
                            || lower_tag.contains("{...");
                        let wrapped_in_label = label_depth > 0;
                        let has_id = lower_tag.contains(" id=")
                            || lower_tag.contains("\nid=")
                            || lower_tag.contains("\tid=")
                            || lower_tag.contains("[id]=")
                            || lower_tag.contains(":id=");
                        let id_labelled = has_id && file_has_label;
                        let is_unlabelled = if is_component {
                            lower_tag.contains("placeholder")
                                && !has_direct_label
                                && !wrapped_in_label
                                && !file_has_label
                        } else {
                            !has_direct_label && !wrapped_in_label && !id_labelled
                        };
                        if is_unlabelled {
                            unlabelled = unlabelled.saturating_add(1);
                        }
                    }
                    i = end;
                    continue;
                }
                i = (i + 2048).min(len);
                continue;
            }
        }
        i += 1;
    }
    (total, unlabelled)
}

fn extract_icon_links(text: &str) -> Vec<(String, String)> {
    static LINK: OnceLock<Regex> = OnceLock::new();
    static REL: OnceLock<Regex> = OnceLock::new();
    static HREF: OnceLock<Regex> = OnceLock::new();
    static DYN_HREF: OnceLock<Regex> = OnceLock::new();
    re(&LINK, r"(?is)<link\b[^>]*>")
        .find_iter(text)
        .filter_map(|link| {
            let tag = link.as_str();
            let rel = re(&REL, r#"(?i)\brel\s*=\s*["']([^"']+)["']"#).captures(tag)?;
            if let Some(href) = re(&HREF, r#"(?i)\bhref\s*=\s*["']([^"']+)["']"#).captures(tag) {
                let val = href[1].to_string();
                let mapped = if val.contains("{{") || val.contains("${") {
                    "{dynamic}".to_string()
                } else {
                    val
                };
                return Some((rel[1].to_ascii_lowercase(), mapped));
            }
            if re(&DYN_HREF, r"(?i)\bhref\s*=\s*\{\{?").is_match(tag) {
                return Some((rel[1].to_ascii_lowercase(), "{dynamic}".to_string()));
            }
            None
        })
        .collect()
}

/// What git says it tracks.
pub enum Tracked {
    /// The root isn't in a git work tree: the walk stands in.
    NotRepo,
    /// Git failed or ran past its deadline: nothing is proven.
    Failed,
    /// The host skips the secrets scan: no item, nothing read for it.
    Unscanned,
    /// Relative, `/`-separated paths. `complete` is false when the list
    /// itself was capped: a found key still fails, a pass isn't claimed.
    Files { files: Vec<String>, complete: bool },
}

/// A directory entry the walk is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
    /// A symlink, a device, or an entry whose type can't be read: skipped.
    Other,
}

/// The repository-root CI, dependency, governance, lockfile, runtime, linter and formatter
/// configs read at a repository's top when scanning a subfolder inside it, besides `.github/workflows/*`.
pub const TOP_CONFIG: &[&str] = &[
    ".gitlab-ci.yml",
    ".circleci/config.yml",
    "bitbucket-pipelines.yml",
    "azure-pipelines.yml",
    ".github/dependabot.yml",
    ".github/dependabot.yaml",
    "renovate.json",
    "renovate.json5",
    ".renovaterc",
    ".renovaterc.json",
    ".github/renovate.json",
    ".github/renovate.json5",
    ".gitlab/renovate.json",
    ".snyk",
    "CODEOWNERS",
    ".github/CODEOWNERS",
    "docs/CODEOWNERS",
    "LICENSE",
    "LICENSE.md",
    "LICENSE.txt",
    "LICENCE",
    "COPYING",
    "package.json",
    "package-lock.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lock",
    "bun.lockb",
    "Cargo.toml",
    "Cargo.lock",
    "pyproject.toml",
    "poetry.lock",
    "uv.lock",
    "Gemfile",
    "Gemfile.lock",
    "go.mod",
    "go.sum",
    "composer.json",
    "composer.lock",
    "pubspec.yaml",
    "pubspec.lock",
    ".nvmrc",
    ".node-version",
    ".bun-version",
    ".python-version",
    ".ruby-version",
    ".go-version",
    ".tool-versions",
    ".mise.toml",
    "mise.toml",
    "rust-toolchain",
    "rust-toolchain.toml",
    ".eslintrc",
    ".eslintrc.json",
    ".eslintrc.js",
    ".eslintrc.cjs",
    "eslint.config.js",
    "eslint.config.mjs",
    "eslint.config.ts",
    "biome.json",
    "biome.jsonc",
    "ruff.toml",
    ".ruff.toml",
    ".rubocop.yml",
    ".golangci.yml",
    ".prettierrc",
    ".prettierrc.json",
    ".prettierrc.js",
    ".prettierrc.cjs",
    "prettier.config.js",
    "prettier.config.mjs",
    "rustfmt.toml",
    ".rustfmt.toml",
    ".editorconfig",
    ".pre-commit-config.yaml",
    "deno.json",
    "deno.jsonc",
    "Makefile",
    "justfile",
    "dprint.json",
    "pint.json",
    ".formatter.exs",
    ".clang-format",
    ".swiftformat",
    ".stylelintrc.json",
    "runtime.txt",
    "global.json",
    "flake.nix",
    "devbox.json",
    "Package.swift",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    ".swiftlint.yml",
    "phpstan.neon",
    "psalm.xml",
    "analysis_options.yaml",
];

/// The bounded walk every source lists through: depth first in name order,
/// skipping build output, dependencies and hidden folders, stopping at
/// [`MAX_FILES`] files or [`MAX_ENTRIES`] entries. `list(dir, budget)`
/// gives a folder's entries (`""` is the root) in name order, or `None`
/// when it can't be read; past `budget` entries it may stop reading, since
/// the walk stops there. Returns the files, sorted, and whether a cap
/// stopped the walk.
pub fn walk(
    mut list: impl FnMut(&str, usize) -> Option<Vec<(String, Kind)>>,
) -> (Vec<String>, bool) {
    let mut files = Vec::new();
    let mut truncated = false;
    let mut stack = vec![String::new()];
    let mut seen = 0usize;
    'walk: while let Some(dir) = stack.pop() {
        let Some(entries) = list(&dir, MAX_ENTRIES - seen + 1) else {
            continue;
        };
        if seen + entries.len() > MAX_ENTRIES {
            truncated = true;
            break 'walk;
        }
        seen += entries.len();
        let mut subdirs = Vec::new();
        for (n, kind) in entries {
            let rel = if dir.is_empty() {
                n.clone()
            } else {
                format!("{dir}/{n}")
            };
            match kind {
                Kind::Dir => {
                    let hidden = n.starts_with('.') && !HIDDEN_KEPT.contains(&n.as_str());
                    if !hidden
                        && !SKIP_DIRS.contains(&n.as_str())
                        && !SKIP_DIRS.contains(&rel.as_str())
                    {
                        subdirs.push(rel);
                    }
                }
                Kind::File => {
                    if files.len() >= MAX_FILES {
                        truncated = true;
                        break 'walk;
                    }
                    files.push(rel);
                }
                Kind::Other => {}
            }
        }
        // Depth first, in name order.
        stack.extend(subdirs.into_iter().rev());
    }
    files.sort();
    (files, truncated)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Checked,
    Failing,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Checked => "checked",
            State::Failing => "failing",
        }
    }
}

/// Where a key-shaped string sits in a tracked file. Shown on the terminal
/// only: never uploaded, never in `--json`, and never the value itself.
pub struct SecretHit {
    pub file: String,
    pub line: usize,
    pub kind: &'static str,
}

#[derive(Default)]
pub struct Report {
    pub items: BTreeMap<&'static str, State>,
    pub secrets: Vec<SecretHit>,
    pub giant_files: Vec<(String, usize)>,
    /// No file at all under the root.
    pub empty: bool,
    /// A UI file carries an inline detector ignore, which can hide a finding.
    pub inline_ignores: bool,
    /// A page runs a script, takes styles from another host (a linked or
    /// imported stylesheet) or links a local stylesheet that isn't there, so
    /// its styles aren't all in the files the detector read.
    pub unresolved_pages: bool,
    /// The walk or the reads hit a cap: some file went unseen.
    pub incomplete: bool,
}

struct Project<'a> {
    src: &'a dyn Source,
    /// Relative, `/`-separated, sorted.
    files: Vec<String>,
    truncated: bool,
    reads: std::cell::Cell<usize>,
    read_capped: std::cell::Cell<bool>,
    /// Files the source hasn't fetched yet, as distinct from ones it can't read.
    missing: std::cell::RefCell<std::collections::HashSet<String>>,
    facts: std::cell::RefCell<std::collections::HashMap<String, Option<Rc<FileFacts>>>>,
    whole_files: std::cell::Cell<usize>,
    whole_bytes: std::cell::Cell<usize>,
    /// The root package.json's dependencies: they name the framework.
    root_deps: BTreeSet<String>,
    /// Every manifest's, nested ones included: for SDK lookups.
    deps: BTreeSet<String>,
    scripts: BTreeSet<String>,
    has_package_json: bool,
    package_renovate: bool,
    has_manifest: bool,
    /// A web view's file names, mapped back to the real ones.
    alias: std::collections::HashMap<String, String>,
}

pub fn scan(src: &dyn Source) -> Report {
    let (files, truncated) = src.files();
    let mut p = Project::new(src, files, truncated);
    let mut r = Report {
        empty: p.files.is_empty() && !p.truncated,
        ..Report::default()
    };
    if r.empty {
        return r;
    }
    p.load_manifests();
    // A folder inside a repository: CI and dependency config live at the
    // repository's top.
    let top = src.top();
    let top_config = top.as_deref().map(|t| {
        let mut tc = Project::new(t, t.files().0, false);
        tc.load_manifests();
        tc
    });
    let mut put = |id: &'static str, s: Option<State>| {
        if let Some(s) = s {
            r.items.insert(id, s);
        }
    };
    let ci = match &top_config {
        Some(t) if t.ci_runs_tests() != Some(State::Failing) => t.ci_runs_tests(),
        _ => p.ci_runs_tests(),
    };
    put("ci-runs-tests", ci.filter(|_| !p.notes_only()));
    let configured = p.dependency_configured()
        || top_config
            .as_ref()
            .is_some_and(|t| t.dependency_configured());
    put(
        "dependency-scanning",
        if configured {
            Some(State::Checked)
        } else {
            p.has_manifest.then_some(State::Failing)
        },
    );
    put("infrastructure-as-code", p.infrastructure_as_code());
    // A subfolder without a README of its own isn't judged by the top's.
    put(
        "readme-runs",
        p.readme_runs()
            .filter(|_| top.is_none() || p.readme().is_some()),
    );
    put("reversible-migrations", p.reversible_migrations());
    // The web app may sit in a folder of its own (an Astro srcDir, one app
    // folder beside the config): judge its items there.
    let view = p.web_view();
    let w = view.as_ref().unwrap_or(&p);
    if w.is_web() && w.recognised_layout() {
        put("app-icons", Some(w.app_icons()));
        put("not-found-page", w.not_found_page());
        put("social-previews", Some(w.social_previews()));
        // A web app in a folder of its own often isn't all that the site
        // serves: legal pages and error capture may live beside it (a backend
        // at the repository's top, its `legal/` texts). Either place lays them.
        let either = |a: State, b: &dyn Fn() -> State| {
            if a == State::Checked || (view.is_some() && b() == State::Checked) {
                State::Checked
            } else {
                a
            }
        };
        put(
            "legal-pages",
            Some(either(w.legal_pages(), &|| p.legal_pages())),
        );
        put(
            "error-tracking",
            Some(either(w.error_tracking(), &|| p.error_tracking())),
        );
    } else if checks::is_deployable_app(&p) && p.has_manifest && !p.notes_only() {
        put("error-tracking", Some(p.error_tracking()));
    }
    let (ignores, unresolved) = p.page_hints();
    r.inline_ignores = ignores;
    r.unresolved_pages = unresolved;
    put("reduced-motion", p.reduced_motion());
    put("design-tokens", p.design_tokens());
    let (giant, giant_state) = p.giant_files();
    put("no-giant-files", giant_state);
    r.giant_files = giant;
    let top_ref = top_config.as_ref();
    put("codeowners", checks::code::codeowners(&p, top_ref));
    put("license-present", checks::code::license_present(&p, top_ref));
    put("tests-exist", checks::code::tests_exist(&p));
    put(
        "linter-configured",
        checks::code::linter_configured(&p, top_ref),
    );
    put(
        "formatter-configured",
        checks::code::formatter_configured(&p, top_ref),
    );
    put("typescript-strict", checks::code::typescript_strict(&p));
    put(
        "runtime-version-pinned",
        checks::code::runtime_version_pinned(&p, top_ref),
    );
    put("status-or-changelog", checks::code::status_or_changelog(&p));
    put(
        "lockfile-committed",
        checks::security::lockfile_committed(&p, top_ref),
    );
    put(
        "actions-pinned-to-shas",
        checks::security::actions_pinned_to_shas(&p, top_ref),
    );
    put(
        "workflow-least-privilege",
        checks::security::workflow_least_privilege(&p, top_ref),
    );
    put("env-safety", checks::security::env_safety(&p));
    put(
        "no-client-exposed-secrets",
        checks::security::no_client_exposed_secrets(&p),
    );
    put("csp-header", checks::security::csp_header(&p));
    put("dark-mode-respected", checks::web::dark_mode_respected(&p));
    put(
        "accessibility-statement",
        checks::web::accessibility_statement(&p),
    );
    put("preview-deployments", checks::ops::preview_deployments(&p));
    put("html-lang", checks::web::html_lang(&p));
    put("viewport-meta", checks::web::viewport_meta(&p));
    put("skip-link", checks::web::skip_link(&p));
    put("error-page", checks::web::error_page(&p));
    put("font-loading", checks::web::font_loading(&p));
    put("sitemap", checks::seo::sitemap(&p));
    put("robots-txt", checks::seo::robots_txt(&p));
    put("canonical-urls", checks::seo::canonical_urls(&p));
    put("structured-data", checks::seo::structured_data(&p));
    put(
        "page-titles-and-descriptions",
        checks::seo::page_titles_and_descriptions(&p),
    );
    put("image-optimisation", checks::seo::image_optimisation(&p));
    put("account-deletion", checks::ops::account_deletion(&p));
    put("auth-library", checks::security::auth_library(&p));
    put("billing-provider", checks::commerce::billing_provider(&p));
    put("rate-limiting", checks::security::rate_limiting(&p));
    put("hosted-checkout", checks::commerce::hosted_checkout(&p));
    put("database-backups", checks::ops::database_backups(&p));
    put("health-endpoint", checks::ops::health_endpoint(&p));
    put("structured-logging", checks::ops::structured_logging(&p));
    put("order-emails", checks::commerce::order_emails(&p));
    put("tax-handling", checks::commerce::tax_handling(&p));
    put("image-alt-text", checks::web::image_alt_text(&p));
    put("form-inputs-labelled", checks::web::form_inputs_labelled(&p));
    put("openapi-spec", checks::ops::openapi_spec(&p));
    // Past a cap some file went unread: only states a found file proves
    // stand then, never one that rests on not having found something.
    if p.read_capped.get() || p.truncated {
        r.items.retain(|id, s| cap_keeps(id, *s));
    }
    // Git's file list and its own budget: the walk's caps don't touch it,
    // unless the walk stood in for git.
    let (secrets, secret_state, walked) = p.secrets();
    let incomplete = walked && (p.read_capped.get() || p.truncated);
    if let Some(s) = secret_state.filter(|s| !incomplete || *s == State::Failing) {
        r.items.insert("secrets-out-of-repo", s);
    }
    r.secrets = secrets;
    r.incomplete = p.read_capped.get() || p.truncated;
    r
}

/// When a scan hits a read or tree cap, only verdicts proven by a file that was actually seen
/// may survive — never a verdict that depends on not having found something.
fn cap_keeps(id: &str, state: State) -> bool {
    match (id, state) {
        (
            "ci-runs-tests"
            | "dependency-scanning"
            | "infrastructure-as-code"
            | "design-tokens"
            | "app-icons"
            | "not-found-page"
            | "social-previews"
            | "legal-pages"
            | "error-tracking"
            | "codeowners"
            | "license-present"
            | "tests-exist"
            | "linter-configured"
            | "formatter-configured"
            | "runtime-version-pinned"
            | "status-or-changelog"
            | "lockfile-committed"
            | "csp-header"
            | "dark-mode-respected"
            | "accessibility-statement"
            | "preview-deployments"
            | "skip-link"
            | "error-page"
            | "font-loading"
            | "sitemap"
            | "robots-txt"
            | "canonical-urls"
            | "structured-data"
            | "page-titles-and-descriptions"
            | "image-optimisation"
            | "account-deletion"
            | "auth-library"
            | "billing-provider"
            | "rate-limiting"
            | "database-backups"
            | "health-endpoint"
            | "structured-logging"
            | "order-emails"
            | "tax-handling"
            | "openapi-spec",
            State::Checked,
        ) => true,
        (
            "secrets-out-of-repo"
            | "no-giant-files"
            | "reversible-migrations"
            | "actions-pinned-to-shas"
            | "workflow-least-privilege"
            | "no-client-exposed-secrets"
            | "html-lang"
            | "viewport-meta"
            | "hosted-checkout"
            | "image-alt-text"
            | "form-inputs-labelled",
            State::Failing,
        ) => true,
        _ => false,
    }
}

fn ext(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rfind('.') {
        Some(i) if i > 0 => &name[i + 1..],
        _ => "",
    }
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("valid pattern"))
}

const UI_EXTS: &[&str] = &[
    "html", "htm", "css", "scss", "sass", "less", "jsx", "tsx", "vue", "svelte", "astro",
];
const STYLE_EXTS: &[&str] = &[
    "css", "scss", "sass", "less", "html", "htm", "jsx", "tsx", "vue", "svelte", "astro", "js",
    "ts", "mjs",
];
const PAGE_EXTS: &[&str] = &[
    "html", "htm", "md", "mdx", "astro", "svelte", "vue", "tsx", "jsx", "ts", "js", "erb", "php",
    "liquid", "njk", "hbs", "ejs", "pug", "haml", "slim", "twig", "jinja", "jinja2", "j2",
];
/// Server-side template formats: what makes a server framework a website,
/// and so what every web check must also be able to read.
const TEMPLATE_EXTS: &[&str] = &[
    "erb", "php", "ejs", "pug", "haml", "slim", "twig", "njk", "jinja", "jinja2", "j2", "liquid",
    "hbs",
];

impl<'a> Project<'a> {
    fn new(src: &'a dyn Source, files: Vec<String>, truncated: bool) -> Project<'a> {
        Project {
            src,
            files,
            truncated,
            reads: Default::default(),
            read_capped: Default::default(),
            missing: Default::default(),
            facts: Default::default(),
            whole_files: Default::default(),
            whole_bytes: Default::default(),
            root_deps: BTreeSet::new(),
            deps: BTreeSet::new(),
            scripts: BTreeSet::new(),
            has_package_json: false,
            package_renovate: false,
            has_manifest: false,
            alias: Default::default(),
        }
    }

    /// The web app's own view when it doesn't sit at the root in the
    /// conventional layout: an Astro `srcDir`/`publicDir`, or the one
    /// folder beside the root that holds a framework config. Paths in the
    /// view are the conventional ones (`src/`, `public/`, the app root).
    fn web_view(&self) -> Option<Project<'a>> {
        const CONFIGS: &[&str] = &[
            "astro.config.",
            "next.config.",
            "svelte.config.",
            "nuxt.config.",
            "vite.config.",
            "gatsby-config.",
            "remix.config.",
            "react-router.config.",
            "angular.json",
        ];
        let is_config = |f: &str| CONFIGS.iter().any(|c| name(f).starts_with(c));
        let mut app = String::new();
        if !self.files.iter().any(|f| !f.contains('/') && is_config(f)) {
            let dirs: BTreeSet<&str> = self
                .files
                .iter()
                .filter(|f| f.matches('/').count() == 1 && is_config(f))
                .filter_map(|f| f.split('/').next())
                .collect();
            if dirs.len() == 1 {
                app = format!("{}/", dirs.into_iter().next().unwrap_or_default());
            }
        }
        // Astro names its source and public folders in its config.
        let (mut src, mut public) = (None, None);
        if let Some(cfg) = self.files.iter().find(|f| {
            f.strip_prefix(app.as_str())
                .is_some_and(|r| !r.contains('/') && r.starts_with("astro.config."))
        }) {
            if let Some(facts) = self.fact(cfg) {
                src = facts.astro_src_dir.as_ref().map(|d| format!("{app}{d}/"));
                public = facts
                    .astro_public_dir
                    .as_ref()
                    .map(|d| format!("{app}{d}/"));
            }
        }
        if app.is_empty() && src.is_none() && public.is_none() {
            return None;
        }
        let mut alias = std::collections::HashMap::new();
        // A folder the config moved away from isn't the app's any more.
        let moved = |f: &str, dir: &Option<String>, conventional: &str| {
            dir.is_some() && f.starts_with(&format!("{app}{conventional}"))
        };
        for f in &self.files {
            let virt = if let Some(rest) = public.as_deref().and_then(|p| f.strip_prefix(p)) {
                format!("public/{rest}")
            } else if let Some(rest) = src.as_deref().and_then(|p| f.strip_prefix(p)) {
                format!("src/{rest}")
            } else if moved(f, &public, "public/") || moved(f, &src, "src/") {
                continue;
            } else if let Some(rest) = f.strip_prefix(app.as_str()) {
                rest.to_string()
            } else {
                continue;
            };
            alias.entry(virt).or_insert_with(|| f.clone());
        }
        let mut files: Vec<String> = alias.keys().cloned().collect();
        files.sort();
        let mut root_deps = self.root_deps.clone();
        if !app.is_empty() {
            if let Some(facts) = self.fact(&format!("{app}package.json")) {
                root_deps.extend(facts.package_dependencies.iter().cloned());
            }
        }
        Some(Project {
            src: self.src,
            files,
            truncated: self.truncated,
            reads: Default::default(),
            read_capped: Default::default(),
            missing: Default::default(),
            facts: Default::default(),
            whole_files: Default::default(),
            whole_bytes: Default::default(),
            root_deps,
            deps: self.deps.clone(),
            scripts: self.scripts.clone(),
            has_package_json: false,
            package_renovate: false,
            has_manifest: self.has_manifest,
            alias,
        })
    }

    /// A layout the web checks know where to look in. Anything else sends
    /// nothing for them rather than a failure.
    fn recognised_layout(&self) -> bool {
        const PLACES: &[&str] = &[
            "public/",
            "static/",
            "src/",
            "app/",
            "pages/",
            "routes/",
            "layouts/",
            "_layouts/",
            "templates/",
            "views/",
            "resources/views/",
        ];
        self.any(|f| PLACES.iter().any(|p| f.starts_with(p)) || f == "index.html")
    }

    /// Inline detector ignores in UI files, and HTML pages whose styles
    /// come from outside the files (a remote stylesheet, a linked local one
    /// that isn't there to read, any script). Unread files count as both, so a pass is never assumed.
    fn page_hints(&self) -> (bool, bool) {
        let (mut ignores, mut unresolved) = (false, false);
        let mut pages = self.files.iter().filter(|f| UI_EXTS.contains(&ext(f)));
        while let Some(f) = pages.next() {
            let Some(fact) = self.fact(f) else {
                self.prefetch_after(f, pages);
                return (true, true);
            };
            ignores |= fact.inline_ignore;
            unresolved |= fact.page_unresolved;
        }
        (ignores, unresolved)
    }

    /// When `blocked` is only not fetched yet, the files a check would read
    /// after it are asked for too, so a source that fetches in passes brings
    /// them in one pass, not one a pass. Nothing is read, and the scan's
    /// reads are left for the checks after this one; no more is asked for
    /// than the scan has reads left to use.
    fn prefetch_after<'f>(&self, blocked: &str, rest: impl Iterator<Item = &'f String>) {
        if !self.missing.borrow().contains(blocked) {
            return;
        }
        let left = MAX_READS.saturating_sub(self.reads.get());
        for f in rest.filter(|f| !self.facts.borrow().contains_key(f.as_str())).take(left) {
            self.src.prefetch(self.alias.get(f.as_str()).map_or(f.as_str(), String::as_str));
        }
    }

    fn has(&self, rel: &str) -> bool {
        self.files.binary_search_by(|f| f.as_str().cmp(rel)).is_ok()
    }

    fn any(&self, mut f: impl FnMut(&str) -> bool) -> bool {
        self.files.iter().any(|p| f(p))
    }

    /// The small facts for a file, keeping only bounded structural text.
    fn fact(&self, rel: &str) -> Option<Rc<FileFacts>> {
        if let Some(hit) = self.facts.borrow().get(rel) {
            return hit.clone();
        }
        if self.reads.get() >= MAX_READS {
            self.read_capped.set(true);
            return None;
        }
        self.reads.set(self.reads.get() + 1);
        let real = self.alias.get(rel).map_or(rel, String::as_str);
        match self.src.file_facts(real) {
            // Not fetched yet: noted as wanted once, and not asked for (or
            // counted against MAX_READS) again this pass.
            read @ (FactRead::Missing | FactRead::Unreadable) => {
                if matches!(read, FactRead::Missing) {
                    self.missing.borrow_mut().insert(rel.to_string());
                }
                self.facts.borrow_mut().insert(rel.to_string(), None);
                None
            }
            FactRead::Present(mut facts) => {
                let whole_size = facts.whole.as_ref().map_or(0, |text| text.len());
                if whole_size > 0
                    && (self.whole_files.get() >= MAX_WHOLE_FILES
                        || self.whole_bytes.get().saturating_add(whole_size) > MAX_WHOLE_BYTES)
                {
                    facts.whole = None;
                } else if whole_size > 0 {
                    self.whole_files.set(self.whole_files.get() + 1);
                    self.whole_bytes.set(self.whole_bytes.get() + whole_size);
                }
                let facts = Rc::new(facts);
                self.facts
                    .borrow_mut()
                    .insert(rel.to_string(), Some(facts.clone()));
                Some(facts)
            }
        }
    }

    /// A structural file's retained whole text, when it fits the scan's
    /// count and byte limits.
    fn read(&self, rel: &str) -> Option<Rc<str>> {
        self.fact(rel)?.whole.clone()
    }

    fn load_manifests(&mut self) {
        let manifests = [
            "Cargo.toml",
            "pyproject.toml",
            "requirements.txt",
            "Pipfile",
            "Gemfile",
            "go.mod",
            "composer.json",
            "pom.xml",
            "build.gradle",
            "build.gradle.kts",
            "mix.exs",
            "pubspec.yaml",
            "Package.swift",
            "package.json",
        ];
        let other_manifests = [
            "requirements.txt",
            "requirements-dev.txt",
            "dev-requirements.txt",
            "pyproject.toml",
            "Pipfile",
            "Gemfile",
            "go.mod",
            "Cargo.toml",
            "composer.json",
            "pubspec.yaml",
            "mix.exs",
            "Package.swift",
            "pom.xml",
            "build.gradle",
            "build.gradle.kts",
        ];
        let mut pkgs = Vec::new();
        let mut others = Vec::new();
        for f in &self.files {
            let depth = f.matches('/').count();
            if depth > 2 {
                continue;
            }
            if manifests.contains(&name(f)) {
                self.has_manifest = true;
            }
            if name(f) == "package.json" {
                pkgs.push(f.clone());
            } else if other_manifests.contains(&name(f)) {
                others.push(f.clone());
            }
        }
        for f in pkgs {
            let Some(facts) = self.fact(&f) else { continue };
            self.deps.extend(facts.deps.iter().cloned());
            self.scripts.extend(facts.scripts.iter().cloned());
            if f == "package.json" {
                self.root_deps
                    .extend(facts.package_dependencies.iter().cloned());
            }
            if facts.package_valid {
                self.has_package_json = true;
                self.package_renovate |= facts.package_renovate;
            }
        }
        // Other ecosystems' dependency names, coarse: for SDK lookups only.
        for f in others {
            if let Some(facts) = self.fact(&f) {
                self.deps.extend(facts.deps.iter().cloned());
            }
        }
    }

    fn notes_only(&self) -> bool {
        !self.has_manifest
            && !self.files.is_empty()
            && self.files.iter().all(|f| {
                let n = name(f).to_ascii_lowercase();
                let e = ext(&n);
                let prose = matches!(e, "md" | "markdown" | "txt" | "text" | "rst");
                // The papers any repository carries: `LICENSE`, `NOTICE.txt`.
                // By whole name, so `license_check.py` stays source.
                // `LICENSE-MIT`, `COPYING.LESSER` and `LICENSE.txt` too.
                static PAPERS: OnceLock<Regex> = OnceLock::new();
                let papers = re(
                    &PAPERS,
                    r"^(readme|license|licence|notice|copying|authors|codeowners)(-[a-z0-9.-]+)?(\.(md|markdown|txt|text|rst|lesser|mit|apache|bsd|gpl|lgpl|agpl))?$",
                )
                .is_match(&n);
                prose
                    || papers
                    || n.starts_with('.')
                    || matches!(e, "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "pdf")
            })
    }

    fn has_templates(&self) -> bool {
        self.any(|f| {
            let e = ext(f);
            let html = matches!(e, "html" | "htm");
            let served = f.starts_with("public/") || f.starts_with("static/");
            // In a served folder a PHP file is a page only when it writes
            // one: `public/index.php` is also every API's front controller.
            let php_page = || e == "php" && self.fact(f).is_some_and(|fact| fact.php_page);
            !is_test_path(f)
                && ((served && (html || php_page()))
                    || ((html || TEMPLATE_EXTS.contains(&e))
                        && (f.split('/').any(|p| p == "templates")
                            || f.starts_with("app/views/")
                            || f.starts_with("resources/views/")
                            || f.starts_with("views/"))))
        })
    }

    /// A root dependency: what the project at this root is built with.
    fn dep(&self, name: &str) -> bool {
        self.root_deps.contains(name)
    }

    /// A dependency of any package in the repo.
    fn any_dep(&self, name: &str) -> bool {
        self.deps.contains(name)
    }

    fn dep_prefix(&self, prefix: &str) -> bool {
        self.deps.iter().any(|d| d.starts_with(prefix))
    }

    fn other_dep(&self, manifest: &str, word: &str) -> bool {
        self.deps.contains(&format!("{manifest}:{word}"))
    }

    /// A web project at this root: an app framework or its config, an HTML
    /// entry, markup templates, or UI files in page directories.
    /// Nested apps in a monorepo are judged by running on their own folder.
    fn is_web(&self) -> bool {
        // A native app (React Native, Expo) is not a website.
        if self.dep("react-native") || self.dep("expo") {
            return false;
        }
        // Rails API applications may still carry scaffolded HTML views.
        if self.other_dep("Gemfile", "rails")
            && self
                .fact("config/application.rb")
                .is_some_and(|fact| fact.rails_api_only)
        {
            return false;
        }
        const APP_FRAMEWORKS: &[&str] = &[
            "next",
            "nuxt",
            "@sveltejs/kit",
            "astro",
            "gatsby",
            "@remix-run/react",
            "@react-router/dev",
            "@angular/core",
            "@builder.io/qwik",
            "ember-source",
            "@11ty/eleventy",
        ];
        const CONFIGS: &[&str] = &[
            "next.config.",
            "nuxt.config.",
            "svelte.config.",
            "astro.config.",
            "gatsby-config.",
            "remix.config.",
            "react-router.config.",
            "vue.config.",
            "angular.json",
            ".eleventy.js",
            "eleventy.config.",
        ];
        // A Vite config alone may build a library; its HTML entry decides.
        if APP_FRAMEWORKS.iter().any(|d| self.dep(d))
            || self.any(|f| !f.contains('/') && CONFIGS.iter().any(|c| f.starts_with(c)))
        {
            return true;
        }
        if [
            "index.html",
            "public/index.html",
            "src/index.html",
            "static/index.html",
        ]
        .iter()
        .any(|f| self.has(f))
        {
            return true;
        }
        if self.has_templates() || self.hugo() || self.jekyll() {
            return true;
        }
        self.any(|f| {
            ["pages/", "routes/", "src/pages/", "src/routes/"]
                .iter()
                .any(|d| f.starts_with(d))
                && UI_EXTS.contains(&ext(f))
        })
    }

    fn hugo(&self) -> bool {
        ["hugo.toml", "hugo.yaml", "hugo.json"]
            .iter()
            .any(|f| self.has(f))
            || (self.has("config.toml")
                && self.any(|f| f.starts_with("layouts/") || f.starts_with("themes/")))
    }

    fn jekyll(&self) -> bool {
        self.has("_config.yml")
            && (self.other_dep("Gemfile", "jekyll") || self.any(|f| f.starts_with("_layouts/")))
    }

    // --- checks ---------------------------------------------------------

    fn ci_runs_tests(&self) -> Option<State> {
        if self.notes_only() {
            return None;
        }
        let ci: Vec<&String> = self
            .files
            .iter()
            .filter(|f| {
                (f.starts_with(".github/workflows/") && matches!(ext(f), "yml" | "yaml"))
                    || matches!(
                        f.as_str(),
                        ".gitlab-ci.yml"
                            | ".circleci/config.yml"
                            | "bitbucket-pipelines.yml"
                            | "azure-pipelines.yml"
                    )
            })
            .collect();
        let mut unknown = false;
        let mut ci = ci.into_iter();
        while let Some(f) = ci.next() {
            let Some(facts) = self.fact(f) else {
                self.prefetch_after(f, ci);
                return None;
            };
            unknown |= facts.ci_unknown;
            if facts.ci_test && facts.ci_trigger {
                return Some(State::Checked);
            }
        }
        (!unknown).then_some(State::Failing)
    }

    fn dependency_configured(&self) -> bool {
        [
            ".github/dependabot.yml",
            ".github/dependabot.yaml",
            "renovate.json",
            "renovate.json5",
            ".renovaterc",
            ".renovaterc.json",
            ".github/renovate.json",
            ".github/renovate.json5",
            ".gitlab/renovate.json",
            ".snyk",
        ]
        .iter()
        .any(|f| self.has(f))
            || self.package_renovate
    }

    fn infrastructure_as_code(&self) -> Option<State> {
        if self.notes_only() {
            return None;
        }
        // Reusable static-site themes (e.g. a Hugo theme with theme.toml and no deployable site) are n/a.
        if self.has("theme.toml") && !self.has("hugo.toml") && !self.has("hugo.yaml") {
            return None;
        }
        // Expo builds and ships through EAS, set up in `eas.json`. A bare
        // React Native app has no one place for it, so nothing is claimed.
        if self.dep("expo") || self.dep("react-native") {
            return if self.has("eas.json") {
                Some(State::Checked)
            } else {
                self.dep("expo").then_some(State::Failing)
            };
        }
        let named = [
            "wrangler.toml",
            "wrangler.jsonc",
            "wrangler.json",
            "vercel.json",
            "netlify.toml",
            "fly.toml",
            "render.yaml",
            "railway.json",
            "railway.toml",
            "app.yaml",
            "serverless.yml",
            "serverless.yaml",
            "Pulumi.yaml",
            "cdk.json",
            "docker-compose.yml",
            "docker-compose.yaml",
            "compose.yml",
            "compose.yaml",
            "Dockerfile",
            "Procfile",
            "Chart.yaml",
            "skaffold.yaml",
            "amplify.yml",
            "firebase.json",
            "apprunner.yaml",
            "nixpacks.toml",
        ];
        let found = self.any(|f| {
            let n = name(f);
            named.contains(&n)
                || n.starts_with("sst.config.")
                || n.starts_with("Dockerfile.")
                || ext(f) == "tf"
                || f.starts_with("k8s/")
                || f.starts_with("kubernetes/")
                || f.starts_with("helm/")
        });
        if found {
            return Some(State::Checked);
        }
        // Package projects without app evidence have nothing to deploy.
        let library = self
            .fact("package.json")
            .is_some_and(|facts| facts.package_library)
            || self.has("Cargo.toml")
            || self.has("pyproject.toml")
            || self.has("setup.py")
            || self.has("setup.cfg")
            || self.any(|f| ext(f) == "gemspec");
        if library && !self.is_web() && !self.dep("expo") && !self.dep("react-native") {
            None
        } else {
            Some(State::Failing)
        }
    }

    fn readme(&self) -> Option<&'static str> {
        [
            "README.md",
            "README",
            "README.markdown",
            "README.rst",
            "README.txt",
            "readme.md",
            "Readme.md",
        ]
        .into_iter()
        .find(|f| self.has(f))
    }

    fn readme_runs(&self) -> Option<State> {
        if self.notes_only() {
            return None;
        }
        self.readme_runs_state()
    }

    fn readme_runs_state(&self) -> Option<State> {
        let Some(readme) = self.readme() else {
            return Some(State::Failing);
        };
        let Some(raw_readme) = self.read(readme) else {
            return Some(State::Failing);
        };
        let text = readme_commands(&evidence_text(readme, &raw_readme));
        static INSTALL: OnceLock<Regex> = OnceLock::new();
        static RUN: OnceLock<Regex> = OnceLock::new();
        static NO_INSTALL: OnceLock<Regex> = OnceLock::new();
        static SCRIPT: OnceLock<Regex> = OnceLock::new();
        let install = re(
            &INSTALL,
            r"(?m)\b(npm|pnpm|yarn|bun)\s+(install|i|ci)\b|^\s*\$?\s*(yarn|pnpm|bun)\s*$|\bpip3?\s+install\b|\bpipx\s+install\b|\bpoetry\s+install\b|\bpdm\s+install\b|\brye\s+sync\b|\bpipenv\s+install\b|\buv\s+(sync|pip\s+install|tool\s+install)\b|\bbundle(\s+install)?\s*$|\bbundle\s+install\b|\bgem\s+install\b|\bcomposer\s+install\b|\bmix\s+deps\.get\b|\bgo\s+(mod\s+download|install|build)\b|\bcargo\s+(install|build)\b|\bbrew\s+install\b|\bdeno\s+install\b|\b(?:flutter|dart)\s+pub\s+get\b|\bpod\s+install\b|\bdotnet\s+restore\b|\bswift\s+package\s+resolve\b|\b(?:winget|scoop|choco)\s+install\b|\bnix\s+(?:profile\s+install|develop|shell)\b|\bmise\s+install\b|\bmake\s+(install|setup|deps|init)\b|\bjust\s+(install|setup|deps|init)\b|\bbin/setup\b|\bdocker\s+(?:build|pull)\b",
        );
        let run = re(
            &RUN,
            r"\b(npm|pnpm|yarn|bun)\s+(run\s+)?(dev|start|serve|preview)(?:[:\w-]*)\b|\b(npm|pnpm|yarn|bun)\s+run\s+[\w:.-]+|\bcargo\s+run\b|\bgo\s+run\b|\bpython3?\s+(-m\s+\S+|\S+\.py)|\b(?:poetry|uv|pdm|pipenv)\s+run\b|\bflask\s+run\b|\bfastapi\s+(?:dev|run)\b|\buvicorn\b|\bgunicorn\b|\bmanage\.py\s+runserver\b|\b(?:bin/)?rails\s+s(erver)?\b|\bbundle\s+exec\s+(?:rails|rackup|jekyll|rake|puma|foreman|rspec)\b|\bbin/dev\b|\b(?:docker|podman)[\s-]compose(?:\s+\S+)*\s+up\b|\b(?:docker|podman)\s+run\b|\b(?:make|just)\s+(run|dev|start|serve|up|build)\b|\bdeno\s+(task|run)\b|\bhugo\s+(?:server|serve)\b|\bjekyll\s+serve\b|\b(?:php\s+)?artisan\s+serve\b|\b(?:\./vendor/bin/)?sail\s+up\b|\bmix\s+(?:phx\.server|run)\b|\b(?:flutter|dart)\s+run\b|\bexpo\s+start\b|\bswift\s+(?:run|build)\b|\bxcodebuild\b|\b(?:\./)?gradlew?\s+(?:run|bootRun|build|quarkusDev)\b|\b(?:\./)?mvnw?\s+(?:spring-boot:run|quarkus:dev|exec:java|package|install)\b|\bjava\s+-jar\b|\bdotnet\s+run\b|\b(?:npx|pnpx|bunx)\s+[\w@/.-]+|\b(?:vite|next|nuxt|astro|remix|wrangler|supabase)\s+(?:dev|start|serve|preview)\b|\b(?:node|tsx)\s+\S+",
        );
        // Tools that fetch or build their own dependencies on first run.
        let no_install = re(
            &NO_INSTALL,
            r"\bcargo\s+(?:run|build)\b|\bgo\s+(?:run|build)\b|\b(?:docker|podman)[\s-]compose(?:\s+\S+)*\s+up\b|\b(?:docker|podman)\s+run\b|\b(?:\./vendor/bin/)?sail\s+up\b|\bdeno\s+(task|run)\b|\b(?:npx|pnpx|bunx)\s+[\w@/.-]+|\buv\s+run\b|\bhugo\s+(?:server|serve)\b|\bswift\s+(?:run|build)\b|\b(?:\./)?gradlew?\b|\b(?:\./)?mvnw?\b|\bjava\s+-jar\b|\bdotnet\s+run\b|\b(?:flutter|dart)\s+run\b|\b(?:make|just)\b|\bnix\s+run\b",
        );
        let has_known_script_run = self.has_package_json
            && re(&SCRIPT, r"\b(?:pnpm|yarn|bun)\s+([\w:.-]+)")
                .captures_iter(&text)
                .any(|c| self.scripts.contains(&c[1]));
        let has_install = install.is_match(&text);
        let has_run = run.is_match(&text) || has_known_script_run;
        // Libraries pass with install + usage/import snippets (no server/CLI run command).
        let is_library = crate::checks::is_library_only(self)
            || self
                .files
                .iter()
                .filter(|f| f.matches('/').count() <= 2 && name(f) == "package.json")
                .any(|f| self.fact(f).is_some_and(|ft| ft.package_library))
            || (self.has("Cargo.toml") && self.has("src/lib.rs") && !self.has("src/main.rs"))
            || (self.has("go.mod") && !self.files.iter().any(|f| name(f) == "main.go"))
            || (self.has("pyproject.toml") && !crate::checks::ops::has_backend_server(self))
            || (self.has("Package.swift")
                && !self.files.iter().any(|f| name(f) == "main.swift"))
            || self.files.iter().any(|f| ext(f) == "gemspec")
            || ((self.has("pom.xml") || self.has("build.gradle") || self.has("build.gradle.kts"))
                && !crate::checks::ops::has_backend_server(self))
            || (self.has("composer.json") && !crate::checks::ops::has_backend_server(self))
            || (self.has("pubspec.yaml") && !self.has("lib/main.dart"));
        static LIB_INSTALL: OnceLock<Regex> = OnceLock::new();
        let lib_installed = has_install
            || re(
                &LIB_INSTALL,
                r#"(?m)\b(?:npm|pnpm|yarn|bun)\s+add\b|\bgo\s+get\b|\bcargo\s+add\b|\[dependencies\]|\b(?:pip3?|uv|poetry|pdm)\s+(?:install|add)\b|\bgem\s+install\b|\bbundle\s+add\b|\bcomposer\s+require\b|\b(?:flutter|dart)\s+pub\s+add\b|\bdotnet\s+add\b|\bswift\s+package\b|implementation\(|<dependency>|pod\s+['"]"#,
            )
            .is_match(&raw_readme);
        // CLI packages installed via package managers or curl|sh show install + usage blocks.
        static CLI_INSTALL: OnceLock<Regex> = OnceLock::new();
        let cli_installed = re(
            &CLI_INSTALL,
            r"\b(?:brew|go|cargo|pipx|winget|scoop|choco)\s+install\b|\buv\s+tool\s+install\b|\b(?:npm|bun)\s+(?:install|i)\s+-g\b|\bpnpm\s+add\s+-g\b|\bnix\s+(?:profile\s+install|run)\b|curl\b[^\n]*\|\s*(?:ba)?sh\b|\bdocker\s+run\b",
        )
        .is_match(&text);
        let ext_build = crate::checks::is_browser_extension(self)
            && has_install
            && re(
                &SCRIPT,
                r"\b(?:npm|pnpm|yarn|bun)\s+(?:run\s+)?(?:build|dev)\b",
            )
            .is_match(&text);
        let raw_code_blocks = raw_readme.matches("```").count() / 2;
        if !(has_run && (has_install || no_install.is_match(&text)))
            && !(cli_installed && raw_code_blocks >= 2)
            && !(is_library && lib_installed && raw_code_blocks >= 2)
            && !ext_build
        {
            // If the README explicitly delegates setup/dev docs to an existing local doc file,
            // don't emit a false failure from the root README alone.
            static SETUP_LINK: OnceLock<Regex> = OnceLock::new();
            let links_local_doc = re(
                &SETUP_LINK,
                r"(?i)\b(?:CONTRIBUTING|DEVELOPMENT|SETUP|INSTALL|GETTING[-_]STARTED|LOCAL[-_]DEV)\.md\b",
            )
            .is_match(&raw_readme);
            let has_local_setup_doc = self.files.iter().any(|f| {
                f.matches('/').count() <= 1
                    && matches!(
                        name(f).to_ascii_lowercase().as_str(),
                        "contributing.md"
                            | "development.md"
                            | "setup.md"
                            | "install.md"
                            | "getting-started.md"
                            | "local-dev.md"
                    )
            });
            if links_local_doc && has_local_setup_doc {
                return None;
            }
            return Some(State::Failing);
        }
        // When the README names npm/pnpm/yarn/bun scripts (and doesn't already run via a non-JS tool),
        // at least one named script must exist.
        static NON_JS_RUN: OnceLock<Regex> = OnceLock::new();
        let has_non_js_run = re(
            &NON_JS_RUN,
            r"\b(?:cargo\s+run|go\s+run|python3?\s|flask\s+run|fastapi\s|uvicorn|gunicorn|manage\.py\s+runserver|(?:bin/)?rails\s+s|bundle\s+exec|bin/dev|(?:docker|podman)[\s-]compose|(?:docker|podman)\s+run|hugo\s+(?:server|serve)|jekyll\s+serve|artisan\s+serve|sail\s+up|mix\s+(?:phx\.server|run)|(?:flutter|dart)\s+run|swift\s+(?:run|build)|gradlew?|mvnw?|java\s+-jar|dotnet\s+run|deno\s+(?:task|run)|make\s|just\s)\b",
        )
        .is_match(&text);
        static NAMED_SCRIPT: OnceLock<Regex> = OnceLock::new();
        let script = re(
            &NAMED_SCRIPT,
            r"\b(?:npm|pnpm|yarn|bun)\s+run\s+([\w:.-]+)|\bnpm\s+(start|test)(?:$|[\s`'&|;])|\b(?:pnpm|yarn|bun)\s+(dev|start|build|preview|serve|lint)(?:$|[\s`'&|;])",
        );
        if self.has_package_json && !has_non_js_run {
            let mut named_count = 0usize;
            let mut valid_count = 0usize;
            for c in script.captures_iter(&text) {
                let s = c
                    .get(1)
                    .or(c.get(2))
                    .or(c.get(3))
                    .map(|m| m.as_str())
                    .unwrap_or("");
                if s.is_empty() {
                    continue;
                }
                named_count += 1;
                if self.scripts.contains(s) || (s == "start" && self.has("server.js")) {
                    valid_count += 1;
                }
            }
            if named_count > 0 && valid_count == 0 && !has_known_script_run {
                return Some(State::Failing);
            }
        }
        Some(State::Checked)
    }

    fn reversible_migrations(&self) -> Option<State> {
        let mut seen = 0usize;
        let mut missing = 0usize;
        let in_migrations = |f: &str| {
            f.split('/')
                .any(|s| matches!(s, "migrations" | "migration" | "migrate" | "db" | "drizzle" | "alembic"))
        };
        for f in &self.files {
            if !in_migrations(f) || is_test_path(f) {
                continue;
            }
            let n = name(f);
            match ext(f) {
                "rb" if f.contains("db/migrate/") => {
                    // Exclude third-party copied Rails gem/engine migrations (`<ts>_<name>.<engine>.rb`).
                    if n.matches('.').count() >= 2 {
                        continue;
                    }
                    let Some(facts) = self.fact(f) else { continue };
                    if !facts.migration_seen {
                        continue;
                    }
                    seen += 1;
                    if facts.migration_missing {
                        missing += 1;
                    }
                }
                "py" if f.contains("alembic/versions/") => {
                    let Some(facts) = self.fact(f) else { continue };
                    if !facts.migration_seen {
                        continue;
                    }
                    seen += 1;
                    if facts.migration_missing {
                        missing += 1;
                    }
                }
                "php" if f.contains("migrations/") => {
                    let Some(facts) = self.fact(f) else { continue };
                    if !facts.migration_seen {
                        continue;
                    }
                    seen += 1;
                    if facts.migration_missing {
                        missing += 1;
                    }
                }
                "js" | "ts" | "cjs" | "mjs" if f.contains("migrations/") => {
                    let Some(facts) = self.fact(f) else { continue };
                    if !facts.migration_seen {
                        continue;
                    }
                    seen += 1;
                    if facts.migration_missing {
                        missing += 1;
                    }
                }
                "sql" => {
                    if n.ends_with(".up.sql") {
                        seen += 1;
                        let pair = format!("{}.down.sql", &f[..f.len() - ".up.sql".len()]);
                        if !self.has(&pair) {
                            missing += 1;
                        }
                        continue;
                    }
                    if n.ends_with(".down.sql") {
                        continue;
                    }
                    let Some(facts) = self.fact(f) else { continue };
                    if !facts.migration_seen {
                        continue;
                    }
                    seen += 1;
                    if facts.migration_missing {
                        missing += 1;
                    }
                }
                _ => {}
            }
        }
        match (seen, missing) {
            (0, _) => None,
            (_, 0) => Some(State::Checked),
            _ => Some(State::Failing),
        }
    }

    fn app_icons(&self) -> State {
        let in_dirs = |f: &str| {
            if is_test_path(f) || f.starts_with("docs/") {
                return false;
            }
            if !f.contains('/') {
                return true;
            }
            let dir = &f[..f.rfind('/').unwrap_or(0)];
            dir.split('/').any(|seg| {
                matches!(
                    seg,
                    "public" | "static" | "assets" | "icons" | "favicons" | "images" | "app" | "web"
                )
            }) || dir == "src"
        };
        let image = |f: &str| {
            matches!(
                ext(f).to_ascii_lowercase().as_str(),
                "ico" | "svg" | "png" | "jpg" | "jpeg" | "webp" | "avif" | "gif"
            )
        };
        // Next's icon routes: `app/icon.tsx` and `app/apple-icon.tsx` draw the
        // icon in code. The exact lower-case name in the app folder only, so
        // a component such as `src/Icon.tsx` is never one.
        let next_route = |f: &str, stem: &str| {
            ["app/", "src/app/"].iter().any(|d| {
                f.strip_prefix(d).is_some_and(|n| {
                    ["tsx", "jsx", "ts", "js"]
                        .iter()
                        .any(|e| n == format!("{stem}.{e}"))
                })
            })
        };
        let mut favicon = self.any(|f| {
            next_route(f, "icon")
                || (in_dirs(f) && image(f) && {
                    let n = name(f).to_ascii_lowercase();
                    n.starts_with("favicon")
                        || matches!(n.as_str(), "icon.svg" | "icon.png" | "icon.ico")
                })
        });
        // A sized PNG named as an icon: `logo192.png`, `pwa-512x512.png`.
        static SIZE: OnceLock<Regex> = OnceLock::new();
        let size = re(&SIZE, r"(^|[^0-9])(180|192|512)([^0-9]|$)");
        let mut large = self.any(|f| {
            in_dirs(f) && image(f) && {
                let n = name(f).to_ascii_lowercase();
                [
                    "apple-touch-icon",
                    "apple-icon",
                    "icon-192",
                    "icon-512",
                    "android-chrome-",
                ]
                .iter()
                .any(|p| n.starts_with(p))
                    || (n.ends_with(".png")
                        && size.is_match(&n)
                        && ["icon", "android-chrome", "logo", "touch", "pwa"]
                            .iter()
                            .any(|w| n.contains(w)))
            }
        }) || self.any(|f| next_route(f, "apple-icon"))
            || self.any(|f| {
                next_route(f, "manifest") && self.fact(f).is_some_and(|facts| facts.has_icons)
            });
        for f in self.files.iter().filter(|f| {
            (UI_EXTS.contains(&ext(f)) || TEMPLATE_EXTS.contains(&ext(f))) && !is_test_path(f)
        }) {
            let Some(facts) = self.fact(f) else { continue };
            for (rel, href) in &facts.icon_links {
                // An icon written into the page itself or bound via a template expression.
                if href.starts_with("data:image/") || href == "{dynamic}" {
                    favicon |= rel.split_whitespace().any(|r| r == "icon");
                    if href == "{dynamic}" {
                        large |= rel == "apple-touch-icon";
                    }
                    continue;
                }
                let Some(target) = self.icon_target(f, href) else {
                    continue;
                };
                if image(&target) {
                    favicon |= rel.split_whitespace().any(|r| r == "icon");
                    large |= rel == "apple-touch-icon";
                }
                if rel == "manifest" {
                    large |= self.manifest_has_icon(&target);
                }
            }
        }
        for f in &self.files {
            if matches!(
                name(f),
                "manifest.json" | "site.webmanifest" | "manifest.webmanifest"
            ) {
                large |= self.manifest_has_icon(f);
            }
        }
        if favicon && large {
            State::Checked
        } else {
            State::Failing
        }
    }

    /// Resolve local URLs against the source folder and conventional public roots.
    fn icon_target(&self, file: &str, url: &str) -> Option<String> {
        if url.contains(":") || url.starts_with("//") {
            return None;
        }
        let url = url.split(['?', '#']).next()?;
        let path = if url.starts_with('/') {
            PathBuf::from(url.trim_start_matches('/'))
        } else {
            Path::new(file).parent()?.join(url)
        };
        let mut parts = Vec::new();
        for part in path.components() {
            match part {
                std::path::Component::Normal(p) => parts.push(p.to_str()?),
                std::path::Component::ParentDir => {
                    parts.pop()?;
                }
                std::path::Component::CurDir => {}
                _ => return None,
            }
        }
        let target = parts.join("/");
        [
            target.clone(),
            format!("public/{target}"),
            format!("static/{target}"),
        ]
        .into_iter()
        .find(|f| self.has(f))
    }

    fn manifest_has_icon(&self, f: &str) -> bool {
        self.fact(f).is_some_and(|facts| {
            facts.manifest_icons.iter().any(|src| {
                let Some(target) = self.icon_target(f, src) else {
                    return false;
                };
                self.has(&target)
                    && matches!(
                        ext(&target).to_ascii_lowercase().as_str(),
                        "png" | "svg" | "ico" | "webp" | "jpg" | "jpeg"
                    )
            })
        })
    }

    fn not_found_page(&self) -> Option<State> {
        static NEXT_APP: OnceLock<Regex> = OnceLock::new();
        static PAGE_404: OnceLock<Regex> = OnceLock::new();
        let next_app = re(
            &NEXT_APP,
            r"^(src/)?app/(.*/)?not-found\.(tsx|jsx|ts|js|mdx)$",
        );
        let page_404 = |prefix: &str, f: &str| {
            f.strip_prefix(prefix)
                .is_some_and(|rest| re(&PAGE_404, r"^404(\.[a-z]+|/index\.[a-z]+)$").is_match(rest))
        };
        let found = if self.dep("next") {
            self.any(|f| next_app.is_match(f) || page_404("pages/", f) || page_404("src/pages/", f))
        } else if self.dep("nuxt") {
            ["error.vue", "app/error.vue", "src/error.vue"]
                .iter()
                .any(|f| self.has(f))
        } else if self.dep("@sveltejs/kit") {
            self.any(|f| f.starts_with("src/routes/") && name(f) == "+error.svelte")
        } else if self.dep("astro") {
            self.any(|f| page_404("src/pages/", f))
        } else if self.dep("@remix-run/react") || self.dep("@react-router/dev") {
            let root_boundary = ["app/root.tsx", "app/root.jsx", "app/root.ts", "app/root.js"]
                .iter()
                .any(|f| self.has(f) && self.fact(f).is_some_and(|fact| fact.error_boundary));
            root_boundary || self.any(|f| f.starts_with("app/routes/") && name(f).starts_with("$."))
        } else if self.dep("gatsby") {
            self.any(|f| page_404("src/pages/", f))
        } else if self.hugo() || self.any(|f| f.starts_with("layouts/")) {
            self.any(|f| {
                f == "layouts/404.html"
                    || f == "content/404.md"
                    || (f.starts_with("themes/") && f.ends_with("/layouts/404.html"))
            })
        } else if self.jekyll() || self.any_dep("@11ty/eleventy") {
            self.any(|f| {
                let l = f.to_ascii_lowercase();
                matches!(
                    l.as_str(),
                    "404.html"
                        | "404.md"
                        | "404.njk"
                        | "404.liquid"
                        | "src/404.html"
                        | "src/404.md"
                        | "src/404.njk"
                        | "content/404.md"
                        | "content/404.njk"
                )
            })
        } else if self.other_dep("composer.json", "laravel/framework") {
            self.any(|f| f.starts_with("resources/views/errors/404."))
        } else if self.other_dep("Gemfile", "rails") {
            self.has("public/404.html")
                || self.any(|f| {
                    f.starts_with("app/views/errors/not_found")
                        || f.starts_with("app/views/errors/404.")
                })
        } else if self.other_dep("pyproject.toml", "django")
            || self.other_dep("requirements.txt", "django")
        {
            self.any(|f| {
                let l = f.to_ascii_lowercase();
                l == "templates/404.html" || l.ends_with("/templates/404.html")
            })
        } else if self.has("index.html") || self.has("public/index.html") {
            // A static 404, or the client router's catch-all route.
            ["404.html", "public/404.html", "static/404.html"]
                .iter()
                .any(|f| self.has(f))
                || self
                    .files
                    .iter()
                    .filter(|f| {
                        f.starts_with("src/")
                            && matches!(ext(f), "tsx" | "jsx" | "ts" | "js" | "vue")
                    })
                    .any(|f| self.fact(f).is_some_and(|fact| fact.catch_all))
        } else {
            return None;
        };
        Some(if found {
            State::Checked
        } else {
            State::Failing
        })
    }

    fn social_previews(&self) -> State {
        if self.any(|f| {
            let n = name(f);
            n.starts_with("opengraph-image.") || n.starts_with("twitter-image.")
        }) {
            return State::Checked;
        }
        let mut iter = self
            .files
            .iter()
            .filter(|f| {
                let e = ext(f);
                TEMPLATE_EXTS.contains(&e)
                    || matches!(
                        e,
                        "html" | "htm" | "astro" | "svelte" | "vue" | "tsx" | "jsx" | "ts" | "js"
                    )
            })
            .filter(|f| !is_test_path(f));
        while let Some(f) = iter.next() {
            let Some(facts) = self.fact(f) else {
                self.prefetch_after(f, iter);
                return State::Failing;
            };
            if facts.social_preview {
                return State::Checked;
            }
        }
        State::Failing
    }

    /// Pages, routes or content named privacy and terms, at the root or in
    /// the directories pages live in.
    fn legal_pages(&self) -> State {
        const DIRS: &[&str] = &[
            "pages/",
            "app/",
            "routes/",
            "src/pages/",
            "src/app/",
            "src/routes/",
            "src/views/",
            "src/screens/",
            "src/containers/",
            "content/",
            "src/content/",
            "public/",
            "static/",
            "legal/",
            "src/legal/",
            "templates/",
            "views/",
            "app/views/",
            "resources/views/",
            "_pages/",
            "site/",
        ];
        let named = |f: &str, names: &[&str]| {
            let in_place = !f.contains('/') || DIRS.iter().any(|d| f.starts_with(d));
            in_place
                && PAGE_EXTS.contains(&ext(f))
                && !is_test_path(f)
                && f.split('/').any(|seg| {
                    let seg = seg.to_ascii_lowercase();
                    let raw = seg
                        .split('.')
                        .next()
                        .unwrap_or("")
                        .trim_start_matches('(')
                        .trim_end_matches(')');
                    let normalized = raw
                        .strip_suffix("page")
                        .or_else(|| raw.strip_suffix("view"))
                        .or_else(|| raw.strip_suffix("screen"))
                        .or_else(|| raw.strip_suffix("component"))
                        .unwrap_or(raw)
                        .trim_end_matches(['-', '_']);
                    names.contains(&raw) || names.contains(&normalized)
                })
        };
        let route_files: Vec<&String> = self
            .files
            .iter()
            .filter(|f| {
                matches!(f.as_str(), "config/routes.rb" | "routes/web.php")
                    || (name(f) == "urls.py" && f.matches('/').count() <= 2)
            })
            .collect();
        let route_privacy = route_files
            .iter()
            .any(|f| self.fact(f).is_some_and(|ft| ft.routes_privacy));
        let route_terms = route_files
            .iter()
            .any(|f| self.fact(f).is_some_and(|ft| ft.routes_terms));
        let privacy = route_privacy
            || self.any(|f| {
                named(
                    f,
                    &[
                        "privacy",
                        "privacy-policy",
                        "privacy_policy",
                        "privacypolicy",
                        "datenschutz",
                    ],
                )
            });
        let terms = route_terms
            || self.any(|f| {
                named(
                    f,
                    &[
                        "terms",
                        "tos",
                        "terms-of-service",
                        "terms_of_service",
                        "terms-of-use",
                        "terms_of_use",
                        "terms-and-conditions",
                        "terms_and_conditions",
                        "termsofservice",
                    ],
                )
            });
        if privacy && terms {
            State::Checked
        } else {
            State::Failing
        }
    }

    fn error_tracking(&self) -> State {
        let js = [
            "rollbar",
            "logrocket",
            "raygun4js",
            "highlight.run",
            "@datadog/browser-rum",
            "trackjs",
            "airbrake-js",
            "sentry-expo",
            "@react-native-firebase/crashlytics",
        ];
        let js_prefixes = [
            "@sentry/",
            "@bugsnag/",
            "@honeybadger-io/",
            "@highlight-run/",
            "@airbrake/",
            "@appsignal/",
        ];
        let other = [
            ("requirements.txt", "sentry-sdk"),
            ("pyproject.toml", "sentry-sdk"),
            ("Pipfile", "sentry-sdk"),
            ("requirements.txt", "bugsnag"),
            ("requirements.txt", "rollbar"),
            ("requirements.txt", "honeybadger"),
            ("Gemfile", "sentry-ruby"),
            ("Gemfile", "sentry-rails"),
            ("Gemfile", "bugsnag"),
            ("Gemfile", "rollbar"),
            ("Gemfile", "honeybadger"),
            ("Gemfile", "airbrake"),
            ("Gemfile", "appsignal"),
            ("Cargo.toml", "sentry"),
            ("go.mod", "github.com/getsentry/sentry-go"),
            ("go.mod", "github.com/bugsnag/bugsnag-go"),
            ("go.mod", "github.com/rollbar/rollbar-go"),
            ("composer.json", "sentry/sentry-laravel"),
            ("composer.json", "sentry/sentry"),
            ("composer.json", "bugsnag/bugsnag-laravel"),
            ("composer.json", "spatie/laravel-flare"),
            ("composer.json", "facade/flare-client-php"),
            ("composer.json", "honeybadger-io/honeybadger-laravel"),
            ("composer.json", "rollbar/rollbar-laravel"),
            ("pubspec.yaml", "sentry_flutter"),
            ("pubspec.yaml", "firebase_crashlytics"),
            ("pubspec.yaml", "bugsnag_flutter"),
            ("Package.swift", "sentry-cocoa"),
            ("Package.swift", "firebase-ios-sdk"),
            ("Package.swift", "bugsnag-cocoa"),
            ("mix.exs", "sentry"),
            ("mix.exs", "honeybadger"),
            ("mix.exs", "appsignal"),
            ("mix.exs", "rollbax"),
            ("pom.xml", "sentry-spring-boot"),
            ("pom.xml", "sentry-spring-boot-starter"),
            ("pom.xml", "io.sentry"),
            ("pom.xml", "bugsnag"),
            ("pom.xml", "rollbar-java"),
            ("build.gradle", "sentry-spring-boot"),
            ("build.gradle", "sentry-android"),
            ("build.gradle", "io.sentry"),
            ("build.gradle.kts", "sentry-spring-boot"),
            ("build.gradle.kts", "sentry-android"),
            ("build.gradle.kts", "io.sentry"),
        ];
        let found = js.iter().any(|d| self.any_dep(d))
            || js_prefixes.iter().any(|p| self.dep_prefix(p))
            || other.iter().any(|(m, w)| self.other_dep(m, w))
            || self.captures_errors();
        if found {
            State::Checked
        } else {
            State::Failing
        }
    }

    /// Error capture with no package to show for it: a provider's loader
    /// script in a page, or exceptions sent from code over the provider's
    /// own API (PostHog's `$exception` events and `capture_exceptions`, a
    /// Sentry ingest address). Comments don't count.
    fn captures_errors(&self) -> bool {
        const CODE: &[&str] = &[
            "js", "jsx", "ts", "tsx", "mjs", "cjs", "svelte", "vue", "astro", "html", "htm", "py",
            "rb", "go", "php", "erb", "ex", "exs", "rs",
        ];
        let mut iter = self.files.iter().filter(|f| {
            (CODE.contains(&ext(f)) || TEMPLATE_EXTS.contains(&ext(f)))
                && !is_test_path(f)
                && !is_minified(f)
        });
        while let Some(f) = iter.next() {
            let Some(facts) = self.fact(f) else {
                self.prefetch_after(f, iter);
                return false;
            };
            if facts.captures_errors {
                return true;
            }
        }
        false
    }

    fn reduced_motion(&self) -> Option<State> {
        let motion_dep = [
            "framer-motion",
            "motion",
            "gsap",
            "animejs",
            "@react-spring/web",
            "react-spring",
            "lottie-web",
            "@formkit/auto-animate",
        ]
        .iter()
        .any(|d| self.any_dep(d));
        let mut has_ui = false;
        let mut has_motion = motion_dep;
        for f in self
            .files
            .iter()
            .filter(|f| STYLE_EXTS.contains(&ext(f)) && !is_test_path(f) && !is_minified(f))
        {
            if UI_EXTS.contains(&ext(f)) {
                has_ui = true;
            }
            let Some(facts) = self.fact(f) else { continue };
            if facts.motion_guard {
                return Some(State::Checked);
            }
            // `animate-none` turns an animation off; it is not one.
            has_motion |= facts.has_motion;
        }
        if !has_ui {
            return None;
        }
        Some(if has_motion {
            State::Failing
        } else {
            State::Checked
        })
    }

    fn design_tokens(&self) -> Option<State> {
        if self.any(|f| {
            let n = name(f).to_ascii_lowercase();
            n == "tokens.json"
                || n.ends_with(".tokens.json")
                || n.starts_with("design-tokens")
                || n.starts_with("tokens.css")
        }) {
            return Some(State::Checked);
        }
        let mut project_colors = BTreeSet::new();
        let mut used_colors = BTreeSet::new();
        let mut hardcoded = 0usize;
        let mut ui = false;
        for f in &self.files {
            let e = ext(f);
            let tailwind_config = name(f).starts_with("tailwind.config.");
            if !(tailwind_config || STYLE_EXTS.contains(&e)) || is_test_path(f) || is_minified(f) {
                continue;
            }
            if UI_EXTS.contains(&e) {
                ui = true;
            }
            let Some(facts) = self.fact(f) else { continue };
            project_colors.extend(facts.design_vars.iter().cloned());
            used_colors.extend(facts.design_uses.iter().cloned());
            if facts.design_tailwind_colors
                || facts.design_theme
                || !project_colors.is_disjoint(&used_colors)
            {
                return Some(State::Checked);
            }
            if UI_EXTS.contains(&e) {
                hardcoded += facts.hardcoded_colors;
            }
        }
        (ui && hardcoded >= 20).then_some(State::Failing)
    }

    fn giant_files(&self) -> (Vec<(String, usize)>, Option<State>) {
        const SOURCE: &[&str] = &[
            "js", "jsx", "ts", "tsx", "mjs", "cjs", "vue", "svelte", "astro", "py", "rb", "go",
            "rs", "java", "kt", "swift", "php", "css", "scss", "sass", "less", "html", "c", "cc",
            "cpp", "h", "hpp", "cs", "ex", "exs", "dart", "scala", "m", "mm", "lua", "zig",
        ];
        let mut giant = Vec::new();
        let mut any = false;
        for f in &self.files {
            let lower = f.to_ascii_lowercase();
            if !SOURCE.contains(&ext(f))
                || lower.ends_with(".d.ts")
                || is_minified(f)
                || is_test_path(f)
                || lower.split('/').any(|s| {
                    matches!(
                        s,
                        "generated"
                            | "__generated__"
                            | "gen"
                            | "migrations"
                            | "migrate"
                            | "fixtures"
                            | "__fixtures__"
                            | "__snapshots__"
                            | "snapshots"
                            | "third_party"
                            | "third-party"
                            | "assets"
                    )
                })
                || lower.contains(".gen.")
                || lower.contains(".generated.")
                || lower.contains("_pb.")
                || lower.contains(".pb.")
                || lower.contains("bundle")
                || lower.ends_with("supabase/types.ts")
                || lower.ends_with("database.types.ts")
                || lower.ends_with("types/supabase.ts")
                || matches!(name(&lower), "svg.html" | "icons.html" | "sprites.html")
            {
                continue;
            }
            any = true;
            let Some(facts) = self.fact(f) else { continue };
            if facts.generated {
                continue;
            }
            let lines = facts.giant_lines.unwrap_or(0);
            // Long lines on average: minified or data, not hand-written.
            if lines > GIANT_LINES && facts.bytes / lines.max(1) < 200 {
                giant.push((f.clone(), lines));
            }
        }
        let state = if !giant.is_empty() {
            Some(State::Failing)
        } else if any {
            Some(State::Checked)
        } else {
            None
        };
        (giant, state)
    }

    /// Key formats in tracked files, and tracked env files. Without git,
    /// the walked files (env files there are expected, so not counted).
    /// The locations to show (at most five), the state, and whether the
    /// walk stood in for git.
    fn secrets(&self) -> (Vec<SecretHit>, Option<State>, bool) {
        let tracked = self.src.tracked();
        let in_git = !matches!(tracked, Tracked::NotRepo);
        let mut complete = true;
        let files: Vec<String> = match tracked {
            Tracked::Files { files, complete: c } => {
                complete = c;
                files
                    .into_iter()
                    .filter(|f| !f.split('/').any(|s| s == "node_modules"))
                    .collect()
            }
            // A git that failed or timed out: nothing is proven.
            Tracked::Failed | Tracked::Unscanned => return (Vec::new(), None, false),
            Tracked::NotRepo => self.files.clone(),
        };
        let mut hits = Vec::new();
        let mut found = false;
        let mut reads = 0usize;
        let mut bytes = 0u64;
        let mut hit = |h: SecretHit, found: &mut bool| {
            *found = true;
            if hits.len() < 5 {
                hits.push(h);
            }
        };
        for f in &files {
            let n = name(f);
            let env = is_env_file(n);
            // Outside git an env file is where keys belong.
            if env && !in_git {
                continue;
            }
            if is_lockfile(n) || is_binary_ext(ext(f)) {
                continue;
            }
            // Its own budget, so the other checks' reads never cost this one.
            reads += 1;
            // The whole file, within what's left of the budget: a key past
            // a per-file cap would pass unseen.
            let left = MAX_SECRET_BYTES.saturating_sub(bytes);
            let read = if reads > MAX_SECRET_READS {
                SecretRead::OverBudget { read_bytes: 0 }
            } else {
                self.src.secret_read(f, left)
            };
            let read_bytes = match &read {
                SecretRead::Missing => 0,
                SecretRead::Skipped { read_bytes }
                | SecretRead::OverBudget { read_bytes }
                | SecretRead::Text { read_bytes, .. } => *read_bytes,
            };
            // Every byte read counts, skipped binaries included.
            bytes += read_bytes;
            let facts = match read {
                SecretRead::Text { facts, .. } => facts,
                SecretRead::Skipped { .. } | SecretRead::Missing => continue,
                SecretRead::OverBudget { .. } => {
                    drop(hit);
                    return (hits, found.then_some(State::Failing), !in_git);
                }
            };
            // A tracked env file: a value under a secret-looking name.
            if env {
                for l in facts.env_lines {
                    hit(
                        SecretHit {
                            file: f.clone(),
                            line: l,
                            kind: "secret in an environment file",
                        },
                        &mut found,
                    );
                }
            }
            for secret in facts.hits {
                hit(
                    SecretHit {
                        file: f.clone(),
                        line: secret.line,
                        kind: secret.kind,
                    },
                    &mut found,
                );
            }
        }
        drop(hit);
        // A capped list proves no pass.
        let state = if found {
            Some(State::Failing)
        } else {
            complete.then_some(State::Checked)
        };
        (hits, state, !in_git)
    }
}

fn is_test_path(f: &str) -> bool {
    let lower = f.to_ascii_lowercase();
    lower.split('/').any(|s| {
        matches!(
            s,
            "test"
                | "tests"
                | "__tests__"
                | "spec"
                | "e2e"
                | "fixtures"
                | "__fixtures__"
                | "__mocks__"
                | "testdata"
        )
    }) || lower.contains(".test.")
        || lower.contains(".spec.")
        || lower.contains(".stories.")
}

fn is_minified(f: &str) -> bool {
    let n = name(f);
    n.contains(".min.") || n.contains("-min.") || n.contains(".bundle.")
}

fn is_env_file(n: &str) -> bool {
    if n != ".env" && !n.starts_with(".env.") {
        return false;
    }
    let lower = n.to_ascii_lowercase();
    ![
        "example", "sample", "template", "dist", "defaults", "schema", "test", "ci",
    ]
    .iter()
    .any(|s| lower.ends_with(&format!(".{s}")) || lower.contains(&format!(".{s}.")))
}

fn is_lockfile(n: &str) -> bool {
    matches!(
        n,
        "package-lock.json"
            | "yarn.lock"
            | "pnpm-lock.yaml"
            | "bun.lockb"
            | "bun.lock"
            | "Cargo.lock"
            | "Gemfile.lock"
            | "poetry.lock"
            | "composer.lock"
            | "go.sum"
            | "uv.lock"
            | "Pipfile.lock"
    )
}

fn is_binary_ext(e: &str) -> bool {
    matches!(
        e.to_ascii_lowercase().as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "avif"
            | "ico"
            | "woff"
            | "woff2"
            | "ttf"
            | "otf"
            | "eot"
            | "pdf"
            | "zip"
            | "gz"
            | "tgz"
            | "br"
            | "wasm"
            | "mp4"
            | "webm"
            | "mov"
            | "mp3"
            | "wav"
            | "jar"
            | "so"
            | "dylib"
            | "dll"
            | "exe"
            | "bin"
            | "psd"
            | "sketch"
            | "fig"
    )
}

/// Well-known key formats with realistic lengths, so docs and the patterns
/// themselves don't match.
const KEY_FORMATS: &[(&str, &str)] = &[
    (r"\bAKIA[0-9A-Z]{16}\b", "AWS access key"),
    (r"\b[sr]k_live_[0-9A-Za-z]{24,}", "Stripe live key"),
    (r"\bwhsec_[0-9A-Za-z+/=]{32,}", "Stripe webhook secret"),
    (r"\bgh[pousr]_[0-9A-Za-z]{36,}", "GitHub token"),
    (r"\bgithub_pat_[0-9A-Za-z_]{60,}", "GitHub token"),
    (r"\bxox[bpas]-[0-9]{8,}-[0-9A-Za-z-]{16,}", "Slack token"),
    (r"\bsk-ant-[0-9A-Za-z_-]{40,}", "Anthropic key"),
    (
        r"\bsk-(proj|svcacct|admin)-[0-9A-Za-z_-]{40,}",
        "OpenAI key",
    ),
    (
        r"\bsk-[0-9A-Za-z]{20}T3BlbkFJ[0-9A-Za-z]{20}\b",
        "OpenAI key",
    ),
    (r"\bAIza[0-9A-Za-z_-]{35}\b", "Google API key"),
    (
        // A header alone (a comment, a string a check looks for) is no key.
        r"-----BEGIN (RSA |EC |OPENSSH |DSA |ENCRYPTED )?PRIVATE KEY-----(?:\s|\\[nr])*[A-Za-z0-9+/=]{64}",
        "private key",
    ),
];

fn secrets_regex() -> &'static Regex {
    static ALL: OnceLock<Regex> = OnceLock::new();
    ALL.get_or_init(|| {
        let alt: Vec<String> = KEY_FORMATS
            .iter()
            .map(|(p, _)| format!("(?:{p})"))
            .collect();
        Regex::new(&alt.join("|")).expect("valid pattern")
    })
}

/// A Tailwind `transition` utility: a specific one (`transition-transform`,
/// `hover:transition`, `transition duration-200`) anywhere, since prose
/// doesn't spell those; a bare `transition` only inside a class value or
/// `@apply`.
fn tailwind_transition(text: &str) -> bool {
    static SPECIFIC: OnceLock<Regex> = OnceLock::new();
    static CLASSES: OnceLock<Regex> = OnceLock::new();
    static BARE: OnceLock<Regex> = OnceLock::new();
    let specific = re(
        &SPECIFIC,
        r#"(?:^|[\s"'`{])(?:[^\s"'`{}]*:)*transition-(?:all|colors|opacity|shadow|transform)(?:$|[\s"'`};])|(?:^|[\s"'`{])(?:[^\s"'`{}]*:)+transition(?:$|[\s"'`};])|\btransition\s+(?:duration|ease|delay)-"#,
    );
    if specific.is_match(text) {
        return true;
    }
    let classes = re(
        &CLASSES,
        r#"(?s)(?:\bclass(?:Name)?|:class)\s*=\s*(?:"[^"]{0,2000}"|'[^']{0,2000}'|`[^`]{0,2000}`)|@apply\b[^;]{0,300};"#,
    );
    let bare = re(&BARE, r#"(?:^|[\s"'`{])transition(?:$|[\s"'`};])"#);
    if classes.find_iter(text).any(|m| bare.is_match(m.as_str())) {
        return true;
    }
    // A braced value (`className={...}`) runs to its matching brace, so
    // template interpolations and nested objects stay inside it.
    static OPEN: OnceLock<Regex> = OnceLock::new();
    let open = re(&OPEN, r#"(?:\bclass(?:Name)?|:class)\s*=\s*\{"#);
    open.find_iter(text).any(|m| {
        let mut depth = 1usize;
        let rest = &text[m.end()..];
        let mut end = rest.len();
        // Braces inside '...', "..." or `...` are text, not code,
        // and so are comments; a backslash escapes the next character.
        let mut quote: Option<char> = None;
        let mut comment: Option<char> = None;
        let mut chars = rest.char_indices().take(4000).peekable();
        while let Some((i, c)) = chars.next() {
            if let Some(kind) = comment {
                let next = chars.peek().map(|(_, n)| *n);
                if (kind == '/' && c == '\n') || (kind == '*' && c == '*' && next == Some('/')) {
                    comment = None;
                    if kind == '*' {
                        chars.next();
                    }
                }
                continue;
            }
            if let Some(q) = quote {
                if c == '\\' {
                    chars.next();
                } else if c == q {
                    quote = None;
                }
                continue;
            }
            if c == '/' {
                if let Some((_, n @ ('/' | '*'))) = chars.peek().copied() {
                    comment = Some(n);
                    chars.next();
                    continue;
                }
            }
            match c {
                // A template is text too; its `${}` braces balance inside it.
                '\'' | '"' | '`' => quote = Some(c),
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = i;
                        break;
                    }
                }
                _ => {}
            }
        }
        let end = rest
            .char_indices()
            .nth(4000)
            .map_or(end, |(i, _)| end.min(i));
        bare.is_match(&rest[..end])
    })
}

/// The kind of a matched key. Never returns the value.
fn secret_kind(matched: &str) -> Option<&'static str> {
    static EACH: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    let each = EACH.get_or_init(|| {
        KEY_FORMATS
            .iter()
            .map(|(p, k)| (Regex::new(p).expect("valid pattern"), *k))
            .collect()
    });
    each.iter()
        .find(|(r, _)| r.is_match(matched))
        .map(|(_, k)| *k)
}

/// A capped read's text; `None` for a binary one.
fn text_of(buf: Vec<u8>) -> Option<String> {
    if buf.iter().take(8192).any(|b| *b == 0) {
        return None;
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// An obvious stand-in rather than a key: EXAMPLE, an ascending run of
/// six (abcdef, 123456), or one character six times in a row.
fn is_placeholder(key: &str) -> bool {
    if key.to_ascii_uppercase().contains("EXAMPLE") {
        return true;
    }
    let b = key.as_bytes();
    let (mut up, mut same) = (1, 1);
    for w in b.windows(2) {
        up = if w[0].is_ascii_alphanumeric() && w[1] == w[0] + 1 {
            up + 1
        } else {
            1
        };
        same = if w[1] == w[0] { same + 1 } else { 1 };
        if up >= 6 || same >= 6 {
            return true;
        }
    }
    false
}

/// Lines of an env file that hold a non-empty value under a secret-looking
/// name segment (or a URL with a password), skipping public names and stand-ins.
/// Only line numbers leave this function, never names or values.
fn secret_env_lines(text: &str) -> Vec<usize> {
    const PUBLIC: &[&str] = &[
        "PUBLIC_",
        "NEXT_PUBLIC_",
        "VITE_",
        "NUXT_PUBLIC_",
        "EXPO_PUBLIC_",
        "REACT_APP_",
        "GATSBY_",
    ];
    const SECRET: &[&str] = &[
        "KEY",
        "SECRET",
        "TOKEN",
        "PASSWORD",
        "PASSWD",
        "PWD",
        "CREDENTIAL",
        "PRIVATE",
    ];
    static URL_PASSWORD: OnceLock<Regex> = OnceLock::new();
    let url_password = re(&URL_PASSWORD, r"://[^/\s:@]+:[^@\s]+@");
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        let line = line.strip_prefix("export ").unwrap_or(line);
        if line.starts_with('#') {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim().to_ascii_uppercase();
        let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
        if env_placeholder(value) || PUBLIC.iter().any(|p| name.starts_with(p)) {
            continue;
        }
        let password = url_password.is_match(value);
        let secret_name = name.split('_').any(|part| SECRET.contains(&part));
        if password || (secret_name && !value.contains("://")) {
            out.push(i + 1);
        }
    }
    out
}

/// Environment examples and references are not literal credentials.
fn env_placeholder(value: &str) -> bool {
    static REFERENCE: OnceLock<Regex> = OnceLock::new();
    let lower = value.to_ascii_lowercase();
    value.is_empty()
        || re(
            &REFERENCE,
            r"^\$(?:[A-Za-z_][A-Za-z0-9_]*|\{[A-Za-z_][A-Za-z0-9_]*\})$",
        )
        .is_match(value)
        || matches!(
            lower.as_str(),
            "changeme" | "change-me" | "example" | "placeholder" | "todo" | "dummy" | "test"
        )
        || lower.starts_with("your-")
        || lower.starts_with("your_")
        || (lower.len() >= 3 && lower.bytes().all(|b| b == b'x'))
        || (value.starts_with('<') && value.ends_with('>'))
}

/// Cheap evidence-only comment removal, never used by the secret scanner.
fn evidence_text(file: &str, text: &str) -> String {
    static BLOCK: OnceLock<Regex> = OnceLock::new();
    static TEMPLATE: OnceLock<Regex> = OnceLock::new();
    let text = re(&BLOCK, r"(?s)<!--.*?-->|/\*.*?\*/").replace_all(text, " ");
    // The template languages' own comments: Jinja and Twig `{# #}`, ERB and
    // EJS `<%# %>`, Blade `{{-- --}}`, Handlebars `{{! }}`, Liquid's block.
    static HANDLEBARS: OnceLock<Regex> = OnceLock::new();
    let text = if TEMPLATE_EXTS.contains(&ext(file)) {
        let text = re(
            &TEMPLATE,
            r"(?s)\{#.*?#\}|<%#.*?%>|\{\{--.*?--\}\}|\{%-?\s*comment\s*-?%\}.*?\{%-?\s*endcomment\s*-?%\}",
        )
        .replace_all(&text, " ");
        // Only in Handlebars: Blade's `{!! $html !!}` opens the same way.
        if ext(file) == "hbs" {
            std::borrow::Cow::Owned(
                re(&HANDLEBARS, r"(?s)\{\{!--.*?--\}\}|\{\{!.*?\}\}")
                    .replace_all(&text, " ")
                    .into_owned(),
            )
        } else {
            text
        }
    } else {
        text
    };
    let slash = matches!(
        ext(file),
        "js" | "jsx"
            | "ts"
            | "tsx"
            | "mjs"
            | "cjs"
            | "vue"
            | "svelte"
            | "astro"
            | "scss"
            | "less"
            | "go"
            | "rs"
            | "php"
    );
    let hash = matches!(
        ext(file),
        "yml" | "yaml" | "sh" | "py" | "rb" | "toml" | "php" | "ex" | "exs"
    );
    // Indented templates comment a line and everything indented under it:
    // Pug `//`, Haml `-#` and `/`, Slim `/`.
    let indented = |l: &str| match ext(file) {
        "pug" => l.starts_with("//"),
        "haml" => l.starts_with("-#") || l.starts_with('/'),
        "slim" => l.starts_with('/'),
        _ => false,
    };
    let mut under: Option<usize> = None;
    text.lines()
        .filter(|line| {
            let l = line.trim_start();
            let depth = line.len() - l.len();
            if let Some(d) = under {
                if l.is_empty() || depth > d {
                    return false;
                }
                under = None;
            }
            if indented(l) {
                under = Some(depth);
                return false;
            }
            !(slash && l.starts_with("//") || hash && l.starts_with('#'))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A closed list: anything outside these non-test operations may run tests.
fn ci_known_non_test_commands(text: &str) -> bool {
    static SEPARATOR: OnceLock<Regex> = OnceLock::new();
    static KNOWN: OnceLock<Regex> = OnceLock::new();
    let known = re(
        &KNOWN,
        r"(?x)^(?:
            (?:npm|pnpm|yarn|bun)\s+(?:(?:-r|--filter\s+\S+)\s+)?(?:run\s+)?
                (?:ci|i|install|build|lint|format|fmt|typecheck|type-check|deploy|setup)(?:[ :\s]|$)
            |(?:make|just|cargo|go|gradle|gradlew|mvn|mvnw|dotnet|swift|mix)\s+
                (?:install|build|lint|format|fmt|typecheck|type-check|deploy|setup|check|restore|compile|package)(?:[ :\s]|$)
            |(?:(?:npx|pnpx|bunx)\s+)?(?:eslint|prettier|tsc|biome|ruff|black|rustfmt)\b
            |(?:pip3?|poetry|uv|bundle|composer)\s+(?:install|sync|check|update)\b
            |(?:echo|printf|cd|pwd|true|exit)\b
        )",
    );
    re(&SEPARATOR, r"&&|\|\||[;\n|]")
        .split(text)
        .map(|command| command.trim().trim_matches(['\'', '"']))
        .filter(|command| !command.is_empty())
        .all(|command| known.is_match(command))
}

/// Inspect `uses:` directives in a GitHub Actions workflow, supporting quotes,
/// trailing `# v4` comments, and in-file YAML anchors (`&anchor` / `*anchor`).
fn check_workflow_action_pins(text: &str) -> (bool, bool) {
    static USES: OnceLock<Regex> = OnceLock::new();
    static PINNED_SHA: OnceLock<Regex> = OnceLock::new();
    static DOCKER_DIGEST: OnceLock<Regex> = OnceLock::new();
    let uses_re = re(&USES, r#"^\s*(?:-\s*)?uses\s*:\s*(.+)$"#);
    let sha_re = re(&PINNED_SHA, r"@[0-9a-fA-F]{40}$");
    let docker_re = re(&DOCKER_DIGEST, r"@sha256:[0-9a-fA-F]{64}$");
    let mut anchors: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut external = false;
    let mut unpinned = false;
    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        // Strip inline YAML comment preceded by whitespace.
        let line = match raw_line.find(" #") {
            Some(i) => &raw_line[..i],
            None => raw_line,
        };
        let Some(cap) = uses_re.captures(line) else {
            continue;
        };
        let mut val = cap[1].trim();
        // Handle YAML anchor definition `&name value` or alias `*name`.
        if let Some(rest) = val.strip_prefix('&') {
            if let Some((anchor, actual)) = rest.split_once(char::is_whitespace) {
                let cleaned = actual.trim().trim_matches(|c| c == '"' || c == '\'');
                anchors.insert(anchor.to_string(), cleaned.to_string());
                val = cleaned;
            }
        } else if let Some(alias) = val.strip_prefix('*') {
            if let Some(resolved) = anchors.get(alias.trim()) {
                val = resolved.as_str();
            } else {
                continue;
            }
        } else {
            val = val.trim_matches(|c| c == '"' || c == '\'');
        }
        if val.is_empty() || val.starts_with("./") || val.starts_with("../") {
            continue;
        }
        external = true;
        let is_pinned = if val.starts_with("docker://") {
            docker_re.is_match(val)
        } else {
            sha_re.is_match(val)
        };
        if !is_pinned {
            unpinned = true;
        }
    }
    (external, unpinned)
}

/// Verify a GitHub Actions workflow declares explicit least-privilege `permissions:`
/// (either top-level or on jobs) and never grants `write-all`.
fn check_workflow_permissions(text: &str) -> bool {
    static WRITE_ALL: OnceLock<Regex> = OnceLock::new();
    static JOB_KEY: OnceLock<Regex> = OnceLock::new();
    let job_key_re = re(&JOB_KEY, r"^[A-Za-z0-9_-]+:$");
    let mut top_level = false;
    let mut reusable_call = false;
    let mut in_jobs = false;
    let mut job_indent: Option<usize> = None;
    let mut job_count = 0usize;
    let mut jobs_with_perm = 0usize;
    let mut current_job_has_perm = false;

    for raw in text.lines() {
        let stripped = match raw.find(" #") {
            Some(i) => &raw[..i],
            None => raw,
        };
        let trimmed = stripped.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if re(&WRITE_ALL, r"\bpermissions\s*:\s*write-all\b").is_match(trimmed) {
            return false;
        }
        if !in_jobs && trimmed.starts_with("workflow_call:") {
            reusable_call = true;
        }
        let indent = raw.len() - raw.trim_start().len();
        if indent == 0 {
            if trimmed.starts_with("permissions:") {
                top_level = true;
            }
            if trimmed.starts_with("jobs:") {
                in_jobs = true;
            } else if in_jobs && !trimmed.starts_with('-') {
                in_jobs = false;
            }
            continue;
        }
        if in_jobs {
            if job_indent.is_none() && job_key_re.is_match(trimmed) {
                job_indent = Some(indent);
            }
            if Some(indent) == job_indent && job_key_re.is_match(trimmed) {
                if job_count > 0 && current_job_has_perm {
                    jobs_with_perm += 1;
                }
                job_count += 1;
                current_job_has_perm = false;
            } else if job_indent.is_some_and(|ji| indent > ji)
                && trimmed.starts_with("permissions:")
            {
                current_job_has_perm = true;
            }
        }
    }
    if job_count > 0 && current_job_has_perm {
        jobs_with_perm += 1;
    }
    top_level
        || (job_count > 0
            && (jobs_with_perm * 2 >= job_count
                || (reusable_call && jobs_with_perm > 0)))
}

fn ci_commands(text: &str) -> String {
    static STEP: OnceLock<Regex> = OnceLock::new();
    let step = re(
        &STEP,
        r"^(\s*)(?:-\s*)?(?:run|script|command|bash|powershell|pwsh):\s*(.*)$",
    );
    let mut out = String::new();
    let mut block = None;
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(c) = step.captures(line) {
            let command = c[2].trim();
            block = matches!(command, "" | "|" | ">" | "|-" | ">-").then_some(c[1].len());
            if block.is_none() {
                // An inline list, `script: [npm ci, npm test]`, is one
                // command per entry.
                match command.strip_prefix('[').and_then(|c| c.strip_suffix(']')) {
                    Some(list) => {
                        // Split on the commas between entries, never on
                        // one inside a quoted entry.
                        let (mut quote, mut entry) = (None, String::new());
                        // A quote opens only at the start of an entry: an
                        // apostrophe inside a plain one is just a letter.
                        for ch in list.chars().chain([',']) {
                            match (quote, ch) {
                                (None, '"' | '\'') if entry.trim().is_empty() => quote = Some(ch),
                                (Some(q), c) if c == q => quote = None,
                                (None, ',') => {
                                    out.push_str(entry.trim());
                                    out.push('\n');
                                    entry.clear();
                                }
                                _ => entry.push(ch),
                            }
                        }
                        // A quote that never closed: keep what's left as one
                        // command nobody can classify, so nothing is claimed.
                        if quote.is_some() {
                            // The marker alone: the entry's own words
                            // must not reach the test matcher.
                            out.push_str("unreadable-list-entry\n");
                        }
                    }
                    None => {
                        out.push_str(command);
                        out.push('\n');
                    }
                }
            }
        } else if let Some(indent) = block {
            if line.len() - line.trim_start().len() > indent {
                out.push_str(line.trim().trim_start_matches("- "));
                out.push('\n');
            } else {
                block = None;
            }
        }
    }
    out
}

/// Only Markdown code containing a command, not surrounding prose.
fn readme_commands(text: &str) -> String {
    static INLINE: OnceLock<Regex> = OnceLock::new();
    static COMMAND: OnceLock<Regex> = OnceLock::new();
    static ENV_PREFIX: OnceLock<Regex> = OnceLock::new();
    let command = re(
        &COMMAND,
        r"^\s*(?:[\$>]\s*)?(?:npx|pnpx|bunx|npm|pnpm|yarn|bun|pip3?|pipx|poetry|pdm|rye|pipenv|uv|bundle|gem|rake|composer|php|mix|elixir|go|deno|make|just|bin/setup|bin/dev|bin/rails|\./vendor/bin/sail|sail|cargo|python3?|pytest|flask|fastapi|uvicorn|gunicorn|rails|docker|podman|hugo|jekyll|artisan|brew|stripe|swift|xcodebuild|pod|flutter|dart|expo|\./gradlew|gradlew|gradle|\./mvnw|mvnw|mvn|java|dotnet|node|tsx|vite|next|nuxt|astro|remix|wrangler|supabase|nix|mise|winget|scoop|choco|curl|bash|sh)\b",
    );
    let env_prefix = re(&ENV_PREFIX, r"^(?:[A-Za-z_][A-Za-z0-9_]*=\S+\s+)+");
    let push_segments = |raw: &str, out: &mut String| {
        for seg in raw.split("&&").flat_map(|s| s.split(';')) {
            let trimmed = seg.trim().trim_start_matches('$').trim_start_matches('>').trim();
            let stripped = env_prefix.replace(trimmed, "");
            let candidate = stripped.trim();
            if candidate.is_empty() {
                continue;
            }
            let words: Vec<_> = candidate.split_whitespace().collect();
            if command.is_match(candidate)
                && !(words.first() == Some(&"npx")
                    && words.get(1).is_some_and(|w| {
                        w.starts_with("create-") || w.contains("/create-") || *w == "degit"
                    }))
            {
                out.push_str(candidate);
                out.push('\n');
            }
        }
    };
    let mut fence = None;
    let mut out = String::new();
    for line in text.lines() {
        let l = line.trim_start();
        let marker = if l.starts_with("```") {
            Some('`')
        } else if l.starts_with("~~~") {
            Some('~')
        } else {
            None
        };
        if let Some(m) = marker {
            if fence == Some(m) {
                fence = None;
            } else if fence.is_none() {
                fence = Some(m);
            }
            continue;
        }
        if fence.is_some() {
            push_segments(line, &mut out);
        } else if line.starts_with("    ") || line.starts_with('\t') {
            // An indented code block, Markdown's or reStructuredText's.
            push_segments(line, &mut out);
        } else {
            for c in re(&INLINE, r"`([^`\n]+)`").captures_iter(line) {
                push_segments(&c[1], &mut out);
            }
        }
    }
    out
}
