use crate::{name, Project, State};

/// GitHub reads CODEOWNERS from the repository root, `.github/`, or `docs/`.
pub(crate) fn codeowners(p: &Project<'_>) -> Option<State> {
    if p.files.is_empty() {
        return None;
    }
    let found = ["CODEOWNERS", ".github/CODEOWNERS", "docs/CODEOWNERS"]
        .iter()
        .any(|path| p.has(path));
    Some(if found { State::Checked } else { State::Failing })
}

/// Root LICENSE/LICENCE/COPYING file, or a declared license in a root manifest.
pub(crate) fn license_present(p: &Project<'_>) -> Option<State> {
    if p.files.is_empty() {
        return None;
    }
    let file_found = p.files.iter().any(|f| {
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
        .any(|m| p.has(m) && p.fact(m).is_some_and(|f| f.manifest_license));
    Some(if manifest_found {
        State::Checked
    } else {
        State::Failing
    })
}

/// Real test files live in the repository alongside code.
pub(crate) fn tests_exist(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const CODE_EXTS: &[&str] = &[
        "js", "jsx", "ts", "tsx", "mjs", "cjs", "py", "rb", "go", "rs", "php", "java", "kt",
        "swift", "dart", "ex", "exs", "cs", "cpp", "cc", "c", "vue", "svelte",
    ];
    let found = p.files.iter().any(|f| {
        let e = crate::ext(f);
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
    Some(if found { State::Checked } else { State::Failing })
}

/// Automated code linter configuration across major ecosystems.
pub(crate) fn linter_configured(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let config_found = p.files.iter().any(|f| {
        if f.matches('/').count() > 3 || crate::is_test_path(f) {
            return false;
        }
        let n = name(f).to_ascii_lowercase();
        n == ".eslintrc"
            || n.starts_with(".eslintrc.")
            || n.starts_with("eslint.config.")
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
                    | ".rubocop.yml"
                    | ".rubocop.yaml"
                    | ".golangci.yml"
                    | ".golangci.yaml"
                    | ".golangci.toml"
                    | "clippy.toml"
                    | ".clippy.toml"
                    | "phpstan.neon"
                    | "phpstan.neon.dist"
                    | "psalm.xml"
                    | "analysis_options.yaml"
                    | ".swiftlint.yml"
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
    ]
    .iter()
    .any(|d| p.any_dep(d))
        || p.deps
            .iter()
            .any(|d| d.contains("eslint-config") || d.starts_with("@eslint/"))
        || p.other_dep("pyproject.toml", "ruff")
        || p.other_dep("requirements.txt", "ruff")
        || p.other_dep("pyproject.toml", "flake8")
        || p.other_dep("requirements.txt", "flake8")
        || p.other_dep("Gemfile", "rubocop")
        || p.other_dep("Gemfile", "rubocop-rails-omakase");
    if dep_found {
        return Some(State::Checked);
    }
    let ci_found = p
        .files
        .iter()
        .filter(|f| {
            (f.starts_with(".github/workflows/") && matches!(crate::ext(f), "yml" | "yaml"))
                || matches!(
                    f.as_str(),
                    ".gitlab-ci.yml" | ".circleci/config.yml" | "bitbucket-pipelines.yml"
                )
        })
        .any(|f| p.fact(f).is_some_and(|facts| facts.ci_linter));
    if ci_found {
        return Some(State::Checked);
    }
    let manifest_found = p
        .files
        .iter()
        .filter(|f| {
            f.matches('/').count() <= 2
                && matches!(name(f), "package.json" | "pyproject.toml" | "Cargo.toml")
        })
        .any(|f| p.fact(f).is_some_and(|facts| facts.manifest_linter));
    Some(if manifest_found {
        State::Checked
    } else {
        State::Failing
    })
}

/// Automated code formatter configuration across major ecosystems.
pub(crate) fn formatter_configured(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let config_found = p.files.iter().any(|f| {
        if f.matches('/').count() > 3 || crate::is_test_path(f) {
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
                    | ".oxfmtrc.json"
                    | "oxfmt.json"
                    | "dprint.json"
                    | "rustfmt.toml"
                    | ".rustfmt.toml"
                    | ".rubocop.yml"
                    | ".rubocop.yaml"
                    | "pint.json"
                    | ".php-cs-fixer.php"
                    | ".php-cs-fixer.dist.php"
                    | "ruff.toml"
                    | ".ruff.toml"
            )
    });
    if config_found || p.dep_prefix("@stylistic/") {
        return Some(State::Checked);
    }
    let fact_found = p
        .files
        .iter()
        .filter(|f| {
            f.matches('/').count() <= 2
                && matches!(
                    name(f),
                    "package.json"
                        | "pyproject.toml"
                        | ".editorconfig"
                        | ".golangci.yml"
                        | ".golangci.yaml"
                        | ".golangci.toml"
                )
        })
        .any(|f| p.fact(f).is_some_and(|facts| facts.manifest_formatter));
    if fact_found {
        return Some(State::Checked);
    }
    let ci_found = p
        .files
        .iter()
        .filter(|f| {
            (f.starts_with(".github/workflows/") && matches!(crate::ext(f), "yml" | "yaml"))
                || matches!(
                    f.as_str(),
                    ".gitlab-ci.yml" | ".circleci/config.yml" | "bitbucket-pipelines.yml"
                )
        })
        .any(|f| p.fact(f).is_some_and(|facts| facts.ci_formatter));
    Some(if ci_found {
        State::Checked
    } else {
        State::Failing
    })
}

/// TypeScript strict mode enabled in tsconfig.json (following local extends chains and known strict presets).
pub(crate) fn typescript_strict(p: &Project<'_>) -> Option<State> {
    let has_ts_source = p.files.iter().any(|f| {
        matches!(crate::ext(f), "ts" | "tsx")
            && !crate::is_test_path(f)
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
                    && !crate::is_test_path(f)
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
            // Workspace package extends (e.g. "@org/tsconfig/base.json"): look for matching basename in repo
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
pub(crate) fn runtime_version_pinned(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const PIN_FILES: &[&str] = &[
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
        ".java-version",
        ".sdkmanrc",
        ".fvmrc",
    ];
    let file_found = p.files.iter().any(|f| {
        f.matches('/').count() <= 1 && PIN_FILES.contains(&name(f))
    });
    if file_found {
        return Some(State::Checked);
    }
    if !p.has_manifest {
        return None;
    }
    let manifest_found = p
        .files
        .iter()
        .filter(|f| {
            f.matches('/').count() <= 2
                && matches!(
                    name(f),
                    "package.json"
                        | "pyproject.toml"
                        | "Cargo.toml"
                        | "go.mod"
                        | "pubspec.yaml"
                        | "Gemfile"
                        | "composer.json"
                )
        })
        .any(|f| p.fact(f).is_some_and(|facts| facts.manifest_runtime_pin));
    Some(if manifest_found {
        State::Checked
    } else {
        State::Failing
    })
}

/// Project changelog, release notes, or status page present.
pub(crate) fn status_or_changelog(p: &Project<'_>) -> Option<State> {
    if p.files.is_empty() {
        return None;
    }
    let found = p.files.iter().any(|f| {
        if crate::is_test_path(f) {
            return false;
        }
        let lower = f.to_ascii_lowercase();
        let depth = f.matches('/').count();
        let n = name(&lower);
        let stem = n.split('.').next().unwrap_or("");
        let is_log_stem = matches!(
            stem,
            "changelog" | "history" | "changes" | "release-notes" | "release_notes" | "news"
        );
        if depth == 0 && is_log_stem {
            return true;
        }
        let is_doc_or_view = matches!(
            crate::ext(&lower),
            "md" | "mdx" | "markdown" | "txt" | "rst" | "html" | "erb"
        );
        if is_log_stem
            && is_doc_or_view
            && (lower.starts_with("docs/")
                || lower.starts_with("packages/")
                || lower.starts_with("apps/")
                || lower.starts_with("app/")
                || lower.starts_with("proto/")
                || lower.starts_with("content/")
                || lower.starts_with("pages/")
                || lower.starts_with("src/"))
        {
            return true;
        }
        // Dedicated changelog or status route/page
        lower.split('/').any(|seg| matches!(seg, "changelog" | "status"))
            && crate::PAGE_EXTS.contains(&crate::ext(&lower))
            && (lower.starts_with("app/")
                || lower.starts_with("src/app/")
                || lower.starts_with("pages/")
                || lower.starts_with("src/pages/")
                || lower.starts_with("routes/")
                || lower.starts_with("src/routes/")
                || lower.starts_with("content/"))
    });
    Some(if found { State::Checked } else { State::Failing })
}
