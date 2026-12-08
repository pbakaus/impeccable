use crate::checks::{any_fact, ci_config_files, CHECK_READ_CAP};
use crate::{ext, is_test_path, name, Project, State};

/// Helper: check `p` first, then fall back to the enclosing repo's `top` config when scanning a subfolder.
fn with_top(
    p: &Project<'_>,
    top: Option<&Project<'_>>,
    check: impl Fn(&Project<'_>) -> Option<State>,
) -> Option<State> {
    let here = check(p);
    if here == Some(State::Checked) {
        return here;
    }
    if let Some(t) = top {
        if check(t) == Some(State::Checked) {
            return Some(State::Checked);
        }
    }
    here
}

/// GitHub reads CODEOWNERS from the repository root, `.github/`, or `docs/`.
pub(crate) fn codeowners(p: &Project<'_>, top: Option<&Project<'_>>) -> Option<State> {
    with_top(p, top, |proj| {
        if proj.files.is_empty() {
            return None;
        }
        let found = ["CODEOWNERS", ".github/CODEOWNERS", "docs/CODEOWNERS"]
            .iter()
            .any(|path| proj.has(path));
        Some(if found { State::Checked } else { State::Failing })
    })
}

/// Root LICENSE/LICENCE/COPYING file, or a declared license in a root manifest.
pub(crate) fn license_present(p: &Project<'_>, top: Option<&Project<'_>>) -> Option<State> {
    with_top(p, top, |proj| {
        if proj.files.is_empty() {
            return None;
        }
        let file_found = proj.files.iter().any(|f| {
            if f.contains('/') {
                return false;
            }
            let lower = name(f).to_ascii_lowercase();
            let stem = lower.split('.').next().unwrap_or("");
            matches!(stem, "license" | "licence" | "copying")
                || lower.starts_with("license-")
                || lower.starts_with("licence-")
                || lower.starts_with("license_")
        });
        if file_found {
            return Some(State::Checked);
        }
        let manifest_found = ["package.json", "Cargo.toml", "pyproject.toml"]
            .iter()
            .any(|m| proj.has(m) && proj.fact(m).is_some_and(|f| f.manifest_license));
        Some(if manifest_found {
            State::Checked
        } else {
            State::Failing
        })
    })
}

/// Real test files (or inline Rust `#[cfg(test)]` modules) live in the repository alongside code.
pub(crate) fn tests_exist(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const CODE_EXTS: &[&str] = &[
        "js", "jsx", "ts", "tsx", "mjs", "cjs", "py", "rb", "go", "rs", "php", "java", "kt",
        "swift", "dart", "ex", "exs", "cs", "cpp", "cc", "c", "vue", "svelte",
    ];
    let found = p.files.iter().any(|f| {
        let e = ext(f);
        if !CODE_EXTS.contains(&e) {
            return false;
        }
        let n = name(f).to_ascii_lowercase();
        let stem = n.strip_suffix(&format!(".{e}")).unwrap_or(&n);
        if n.contains(".test.")
            || n.contains(".spec.")
            || stem.ends_with("_test")
            || stem.ends_with("_spec")
            || (e == "py" && stem.starts_with("test_"))
            || (matches!(e, "java" | "kt" | "php" | "cs" | "swift")
                && (stem.ends_with("test") || stem.ends_with("tests")))
        {
            return true;
        }
        let lower = f.to_ascii_lowercase();
        lower.split('/').any(|seg| {
            matches!(seg, "tests" | "test" | "__tests__" | "spec" | "e2e")
        }) && !matches!(
            stem,
            "setup" | "config" | "helpers" | "helper" | "utils" | "util" | "index" | "types" | "conftest"
        ) && !lower.contains("/fixtures/")
            && !lower.contains("/__fixtures__/")
            && !lower.contains("/__mocks__/")
    });
    if found {
        return Some(State::Checked);
    }
    // Rust crates commonly colocate unit tests inside `src/*.rs` via `#[cfg(test)]`.
    let rs_files: Vec<&String> = p
        .files
        .iter()
        .filter(|f| ext(f) == "rs" && !is_test_path(f))
        .collect();
    if !rs_files.is_empty() {
        let has_inline = any_fact(p, rs_files, 40, |facts| facts.has_inline_rust_tests)?;
        if has_inline {
            return Some(State::Checked);
        }
    }
    Some(State::Failing)
}

/// Automated code linter configuration across major ecosystems.
pub(crate) fn linter_configured(p: &Project<'_>, top: Option<&Project<'_>>) -> Option<State> {
    with_top(p, top, linter_configured_inner)
}

fn linter_configured_inner(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let config_found = p.files.iter().any(|f| {
        if f.matches('/').count() > 3 || is_test_path(f) {
            return false;
        }
        let n = name(f).to_ascii_lowercase();
        n == ".eslintrc"
            || n.starts_with(".eslintrc.")
            || n.starts_with("eslint.config.")
            || n == ".stylelintrc"
            || n.starts_with(".stylelintrc.")
            || n.starts_with("stylelint.config.")
            || matches!(
                n.as_str(),
                "biome.json"
                    | "biome.jsonc"
                    | ".oxlintrc"
                    | ".oxlintrc.json"
                    | "oxlint.json"
                    | "ruff.toml"
                    | ".ruff.toml"
                    | ".flake8"
                    | ".pylintrc"
                    | "pylintrc"
                    | "pylint.rc"
                    | ".pylint.rc"
                    | ".rubocop.yml"
                    | ".rubocop.yaml"
                    | ".standard.yml"
                    | ".golangci.yml"
                    | ".golangci.yaml"
                    | ".golangci.toml"
                    | "clippy.toml"
                    | ".clippy.toml"
                    | "phpstan.neon"
                    | "phpstan.neon.dist"
                    | "phpstan.dist.neon"
                    | "psalm.xml"
                    | "psalm.xml.dist"
                    | "phpcs.xml"
                    | "phpcs.xml.dist"
                    | "analysis_options.yaml"
                    | ".swiftlint.yml"
                    | ".swiftlint.yaml"
                    | ".credo.exs"
                    | "detekt.yml"
                    | "detekt-config.yml"
                    | "checkstyle.xml"
                    | "pmd.xml"
                    | ".luacheckrc"
                    | ".jshintrc"
                    | "tslint.json"
            )
    });
    if config_found || p.dep_prefix("@stylistic/") {
        return Some(State::Checked);
    }
    let dep_found = [
        "eslint",
        "@biomejs/biome",
        "oxlint",
        "xo",
        "standard",
        "@antfu/eslint-config",
        "eslint-config-next",
        "@nuxt/eslint",
        "@nuxt/eslint-config",
        "stylelint",
        "typescript-eslint",
        "@typescript-eslint/eslint-plugin",
        "@typescript-eslint/parser",
    ]
    .iter()
    .any(|d| p.any_dep(d))
        || p.deps.iter().any(|d| {
            d.contains("eslint-config")
                || d.starts_with("@eslint/")
                || d.starts_with("eslint-plugin-")
                || d.starts_with("stylelint-config-")
        })
        || [
            "pyproject.toml",
            "requirements.txt",
            "requirements-dev.txt",
            "dev-requirements.txt",
            "Pipfile",
        ]
        .iter()
        .any(|m| {
            ["ruff", "flake8", "pylint", "bandit"]
                .iter()
                .any(|d| p.other_dep(m, d))
        })
        || ["rubocop", "rubocop-rails-omakase", "standard", "standardrb", "brakeman", "reek"]
            .iter()
            .any(|d| p.other_dep("Gemfile", d))
        || [
            "phpstan/phpstan",
            "larastan/larastan",
            "nunomaduro/larastan",
            "vimeo/psalm",
            "squizlabs/php_codesniffer",
        ]
        .iter()
        .any(|d| p.other_dep("composer.json", d))
        || p.other_dep("mix.exs", "credo")
        || p.other_dep("Package.swift", "swiftlint")
        || ["build.gradle", "build.gradle.kts", "pom.xml"]
            .iter()
            .any(|m| {
                [
                    "io.gitlab.arturbosch.detekt",
                    "detekt",
                    "org.jlleitschuh.gradle.ktlint",
                    "ktlint",
                    "checkstyle",
                    "maven-checkstyle-plugin",
                    "spotbugs",
                    "spotbugs-maven-plugin",
                    "maven-pmd-plugin",
                    "errorprone",
                ]
                .iter()
                .any(|d| p.other_dep(m, d))
            });
    if dep_found {
        return Some(State::Checked);
    }
    if any_fact(p, ci_config_files(p), CHECK_READ_CAP, |f| f.ci_linter)? {
        return Some(State::Checked);
    }
    let manifests: Vec<&String> = p
        .files
        .iter()
        .filter(|f| {
            if f.matches('/').count() > 2 || is_test_path(f) {
                return false;
            }
            let n = name(f);
            let nl = n.to_ascii_lowercase();
            matches!(
                n,
                "package.json"
                    | "pyproject.toml"
                    | "Cargo.toml"
                    | "setup.cfg"
                    | "tox.ini"
                    | "deno.json"
                    | "deno.jsonc"
                    | ".pre-commit-config.yaml"
                    | "lefthook.yml"
                    | ".lefthook.yml"
                    | "lefthook.yaml"
                    | "Makefile"
                    | "justfile"
                    | "Justfile"
                    | "Taskfile.yml"
                    | "composer.json"
                    | "build.gradle"
                    | "build.gradle.kts"
                    | "pom.xml"
            ) || nl.starts_with(".lintstagedrc")
                || nl.starts_with("lint-staged.config.")
        })
        .collect();
    let manifest_found = any_fact(p, manifests, 30, |f| f.manifest_linter)?;
    Some(if manifest_found {
        State::Checked
    } else {
        State::Failing
    })
}

/// Automated code formatter configuration across major ecosystems.
pub(crate) fn formatter_configured(p: &Project<'_>, top: Option<&Project<'_>>) -> Option<State> {
    with_top(p, top, formatter_configured_inner)
}

fn formatter_configured_inner(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let config_found = p.files.iter().any(|f| {
        if f.matches('/').count() > 3 || is_test_path(f) {
            return false;
        }
        let n = name(f).to_ascii_lowercase();
        n == ".prettierrc"
            || n.starts_with(".prettierrc.")
            || n.starts_with("prettier.config.")
            || matches!(
                n.as_str(),
                ".prettierignore"
                    | "biome.json"
                    | "biome.jsonc"
                    | ".oxfmtrc"
                    | ".oxfmtrc.json"
                    | "oxfmt.json"
                    | "dprint.json"
                    | "dprint.jsonc"
                    | "rustfmt.toml"
                    | ".rustfmt.toml"
                    | ".rubocop.yml"
                    | ".rubocop.yaml"
                    | ".standard.yml"
                    | "pint.json"
                    | ".php-cs-fixer.php"
                    | ".php-cs-fixer.dist.php"
                    | ".php_cs"
                    | ".php_cs.dist"
                    | "ruff.toml"
                    | ".ruff.toml"
                    | ".clang-format"
                    | ".swiftformat"
                    | ".swift-format"
                    | ".formatter.exs"
                    | ".scalafmt.conf"
                    | ".yapf"
                    | ".style.yapf"
            )
    });
    if config_found || p.dep_prefix("@stylistic/") {
        return Some(State::Checked);
    }
    // Exact dependency checks (standalone prettier-plugin-* without prettier itself does not match).
    let dep_found = [
        "prettier",
        "@biomejs/biome",
        "oxfmt",
        "dprint",
        "@antfu/eslint-config",
        "eslint-plugin-prettier",
        "standard",
    ]
    .iter()
    .any(|d| p.any_dep(d))
        || [
            "pyproject.toml",
            "requirements.txt",
            "requirements-dev.txt",
            "dev-requirements.txt",
            "Pipfile",
        ]
        .iter()
        .any(|m| ["ruff", "black", "yapf", "autopep8"].iter().any(|d| p.other_dep(m, d)))
        || ["rubocop", "rubocop-rails-omakase", "standard", "standardrb"]
            .iter()
            .any(|d| p.other_dep("Gemfile", d))
        || ["laravel/pint", "friendsofphp/php-cs-fixer"]
            .iter()
            .any(|d| p.other_dep("composer.json", d))
        || p.other_dep("Package.swift", "swift-format")
        || ["build.gradle", "build.gradle.kts", "pom.xml"]
            .iter()
            .any(|m| {
                [
                    "com.diffplug.spotless",
                    "spotless",
                    "org.jlleitschuh.gradle.ktlint",
                    "ktlint",
                    "ktfmt",
                    "google-java-format",
                ]
                .iter()
                .any(|d| p.other_dep(m, d))
            });
    if dep_found {
        return Some(State::Checked);
    }
    let editorconfigs: Vec<&String> = p
        .files
        .iter()
        .filter(|f| f.matches('/').count() <= 1 && name(f) == ".editorconfig")
        .collect();
    if any_fact(p, editorconfigs, 5, |f| f.editorconfig_has_indent)? {
        return Some(State::Checked);
    }
    let manifests: Vec<&String> = p
        .files
        .iter()
        .filter(|f| {
            if f.matches('/').count() > 2 || is_test_path(f) {
                return false;
            }
            let n = name(f);
            let nl = n.to_ascii_lowercase();
            matches!(
                n,
                "package.json"
                    | "pyproject.toml"
                    | "composer.json"
                    | ".golangci.yml"
                    | ".golangci.yaml"
                    | ".golangci.toml"
                    | "deno.json"
                    | "deno.jsonc"
                    | ".pre-commit-config.yaml"
                    | "lefthook.yml"
                    | ".lefthook.yml"
                    | "lefthook.yaml"
                    | "Makefile"
                    | "justfile"
                    | "Justfile"
                    | "Taskfile.yml"
            ) || nl.starts_with(".lintstagedrc")
                || nl.starts_with("lint-staged.config.")
        })
        .collect();
    if any_fact(p, manifests, 30, |f| f.manifest_formatter)? {
        return Some(State::Checked);
    }
    let ci_found = any_fact(p, ci_config_files(p), CHECK_READ_CAP, |f| f.ci_formatter)?;
    Some(if ci_found {
        State::Checked
    } else {
        State::Failing
    })
}

/// TypeScript strict mode enabled in tsconfig.json (following local extends chains and known strict presets).
pub(crate) fn typescript_strict(p: &Project<'_>) -> Option<State> {
    let has_ts_source = p.files.iter().any(|f| {
        matches!(ext(f), "ts" | "tsx")
            && !is_test_path(f)
            && !f.starts_with("docs/")
            && !f.ends_with(".d.ts")
    });
    if !has_ts_source {
        return None;
    }
    let configs: Vec<&String> = if p.has("tsconfig.json") {
        p.files
            .iter()
            .filter(|f| f.as_str() == "tsconfig.json")
            .collect()
    } else {
        p.files
            .iter()
            .filter(|f| {
                name(f) == "tsconfig.json"
                    && f.matches('/').count() <= 2
                    && !is_test_path(f)
                    && !f.starts_with("docs/")
            })
            .collect()
    };
    if configs.is_empty() {
        return None;
    }

    let resolve_tsconfig = |from: &str, target: &str| -> Option<String> {
        let base_dir = match from.rfind('/') {
            Some(i) => &from[..i],
            None => "",
        };
        let mut parts: Vec<&str> = if base_dir.is_empty() {
            Vec::new()
        } else {
            base_dir.split('/').collect()
        };
        for seg in target.split('/') {
            match seg {
                "" | "." => {}
                ".." => {
                    parts.pop()?;
                }
                s => parts.push(s),
            }
        }
        let joined = parts.join("/");
        if joined.ends_with(".json") {
            Some(joined)
        } else {
            Some(format!("{joined}.json"))
        }
    };

    let check_one = |start: &str| -> Option<bool> {
        let mut cur = start.to_string();
        for _ in 0..5 {
            let facts = p.fact(&cur)?;
            if let Some(strict) = facts.tsconfig_strict {
                return Some(strict);
            }
            let Some(ext_ref) = facts.tsconfig_extends.as_deref() else {
                return Some(false);
            };
            if ext_ref.contains("astro/tsconfigs/strict")
                || ext_ref.contains("@tsconfig/strictest")
                || ext_ref.contains("@tsconfig/bun")
                || ext_ref.contains("@tsconfig/recommended")
                || ext_ref.contains("@sindresorhus/tsconfig")
                || ext_ref.contains("@total-typescript/tsconfig")
            {
                return Some(true);
            }
            if ext_ref.starts_with('.') {
                if let Some(next) = resolve_tsconfig(&cur, ext_ref) {
                    cur = next;
                    continue;
                }
            }
            if let Some(file_name) = ext_ref.rsplit('/').next() {
                let target_name = if file_name.ends_with(".json") {
                    file_name.to_string()
                } else {
                    format!("{file_name}.json")
                };
                if let Some(hit) = p.files.iter().find(|f| {
                    name(f) == target_name && f.contains("tsconfig") && f.as_str() != cur.as_str()
                }) {
                    cur = hit.clone();
                    continue;
                }
            }
            return Some(false);
        }
        Some(false)
    };

    let mut any_strict = false;
    let mut all_resolved = true;
    for cfg in configs {
        match check_one(cfg) {
            Some(true) => any_strict = true,
            Some(false) => {}
            None => all_resolved = false,
        }
    }
    if any_strict {
        Some(State::Checked)
    } else if all_resolved {
        Some(State::Failing)
    } else {
        None
    }
}

/// Runtime version pinned via dotfile or manifest constraint.
pub(crate) fn runtime_version_pinned(p: &Project<'_>, top: Option<&Project<'_>>) -> Option<State> {
    with_top(p, top, runtime_version_pinned_inner)
}

fn runtime_version_pinned_inner(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const PIN_FILES: &[&str] = &[
        ".nvmrc",
        ".node-version",
        ".bun-version",
        ".deno-version",
        ".dvmrc",
        ".python-version",
        ".python-versions",
        ".ruby-version",
        ".go-version",
        ".php-version",
        ".elixir-version",
        ".swift-version",
        ".xcode-version",
        ".tool-versions",
        ".mise.toml",
        "mise.toml",
        "rust-toolchain",
        "rust-toolchain.toml",
        ".java-version",
        ".sdkmanrc",
        ".fvmrc",
        "fvm_config.json",
        "runtime.txt",
        "global.json",
        "flake.nix",
        "devbox.json",
    ];
    let file_found = p.files.iter().any(|f| {
        (f.matches('/').count() <= 1 && PIN_FILES.contains(&name(f)))
            || matches!(
                f.as_str(),
                ".fvm/fvm_config.json" | ".config/mise.toml"
            )
    });
    if file_found {
        return Some(State::Checked);
    }
    let manifests: Vec<&String> = p
        .files
        .iter()
        .filter(|f| {
            f.matches('/').count() <= 2
                && !is_test_path(f)
                && (matches!(
                    name(f),
                    "package.json"
                        | "pyproject.toml"
                        | "setup.py"
                        | "setup.cfg"
                        | "Pipfile"
                        | "Cargo.toml"
                        | "go.mod"
                        | "pubspec.yaml"
                        | "Gemfile"
                        | "composer.json"
                        | "Package.swift"
                        | "build.gradle"
                        | "build.gradle.kts"
                        | "pom.xml"
                        | "hugo.toml"
                        | "hugo.yaml"
                        | "config.toml"
                ) || ext(f) == "gemspec")
        })
        .collect();
    if !p.has_manifest && manifests.is_empty() {
        return None;
    }
    let manifest_found = any_fact(p, manifests, 25, |f| f.manifest_runtime_pin)?;
    Some(if manifest_found {
        State::Checked
    } else {
        State::Failing
    })
}

/// Project changelog, release notes, release-notes automation, or status page present.
pub(crate) fn status_or_changelog(p: &Project<'_>) -> Option<State> {
    if p.files.is_empty() {
        return None;
    }
    let tooling_dep = ["@changesets/cli", "semantic-release"]
        .iter()
        .any(|d| p.any_dep(d));
    if tooling_dep {
        return Some(State::Checked);
    }
    let found = p.files.iter().any(|f| {
        if is_test_path(f) {
            return false;
        }
        let lower = f.to_ascii_lowercase();
        let depth = f.matches('/').count();
        let n = name(&lower);
        let e = ext(&lower);
        // Automated release-notes tooling configs (changesets, semantic-release, release-please, release-drafter).
        if lower.starts_with(".changeset/")
            || matches!(
                lower.as_str(),
                ".github/release-drafter.yml"
                    | ".github/release-drafter.yaml"
                    | "release-please-config.json"
                    | ".release-please-manifest.json"
                    | ".releaserc"
                    | ".releaserc.json"
                    | ".releaserc.yml"
                    | ".releaserc.yaml"
                    | ".releaserc.js"
                    | ".releaserc.cjs"
                    | ".releaserc.mjs"
                    | "release.config.js"
                    | "release.config.cjs"
                    | "release.config.mjs"
                    | "release.config.ts"
            )
        {
            return true;
        }
        let stem = n.split('.').next().unwrap_or("");
        let is_doc_or_plain = matches!(e, "" | "md" | "mdx" | "markdown" | "txt" | "rst");
        let is_root_log_stem = matches!(
            stem,
            "changelog"
                | "history"
                | "changes"
                | "releases"
                | "release-notes"
                | "release_notes"
                | "news"
        );
        if depth == 0 && is_root_log_stem && is_doc_or_plain {
            return true;
        }
        let is_sub_log_stem = matches!(
            stem,
            "changelog" | "history" | "changes" | "releases" | "release-notes" | "release_notes"
        );
        let is_doc_or_view = matches!(
            e,
            "md" | "mdx" | "markdown" | "txt" | "rst" | "html" | "erb"
        );
        if is_sub_log_stem
            && is_doc_or_view
            && (lower.starts_with("docs/")
                || lower.starts_with("packages/")
                || lower.starts_with("apps/")
                || lower.starts_with("app/")
                || lower.starts_with("crates/")
                || lower.starts_with("libs/")
                || lower.starts_with("services/")
                || lower.starts_with("modules/")
                || lower.starts_with("content/")
                || lower.starts_with("pages/")
                || lower.starts_with("src/"))
        {
            return true;
        }
        let is_route_root = lower.starts_with("app/")
            || lower.starts_with("src/app/")
            || lower.starts_with("pages/")
            || lower.starts_with("src/pages/")
            || lower.starts_with("routes/")
            || lower.starts_with("src/routes/")
            || lower.starts_with("content/");
        if is_route_root && crate::PAGE_EXTS.contains(&e) {
            if lower.split('/').any(|seg| seg == "changelog") || stem == "changelog" {
                return true;
            }
            // Only treat a top-level `/status` route as a service status page, not nested order/task status views.
            if matches!(
                lower.as_str(),
                "app/status/page.tsx"
                    | "app/status/page.jsx"
                    | "app/status/page.js"
                    | "src/app/status/page.tsx"
                    | "src/app/status/page.jsx"
                    | "src/app/status/page.js"
                    | "pages/status.tsx"
                    | "pages/status.jsx"
                    | "pages/status.js"
                    | "pages/status/index.tsx"
                    | "pages/status/index.jsx"
                    | "src/pages/status.tsx"
                    | "src/pages/status.jsx"
                    | "src/pages/status/index.tsx"
                    | "src/routes/status/+page.svelte"
                    | "routes/status.tsx"
                    | "routes/status.jsx"
            ) {
                return true;
            }
        }
        false
    });
    if found {
        return Some(State::Checked);
    }
    if any_fact(p, ci_config_files(p), CHECK_READ_CAP, |f| f.ci_release_notes)? {
        return Some(State::Checked);
    }
    Some(State::Failing)
}
