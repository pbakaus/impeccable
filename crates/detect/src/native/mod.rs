//! Conservative source-only native UI checks, independent of the web registry.
pub mod catalog;
mod context;
mod fonts;
mod kotlin;
mod kotlin_semantics;
mod lex;
mod paths;
mod precision;
mod rendering;
mod reuse;
mod scope;
mod swift;
mod swift_receivers;
mod swift_structure;
mod swift_taps;
mod swift_typography;
mod values;
use impeccable_core::findings::{finding_for, Finding};
use lex::Source;
struct Report {
    findings: Vec<Finding>,
    path: String,
    suppressed: Vec<(usize, usize)>,
    rasterized: Vec<(usize, usize)>,
}
impl Report {
    fn add(&mut self, id: &str, source: &Source, token: usize) {
        if reuse::propagated(id)
            && self
                .suppressed
                .iter()
                .any(|&(a, b)| a <= token && token < b)
        {
            return;
        }
        self.add_resolved(id, source, token);
    }
    // Contextual checks already followed a concrete use into a local helper.
    fn add_resolved(&mut self, id: &str, source: &Source, token: usize) {
        if rendering::font_rule(id)
            && self
                .rasterized
                .iter()
                .any(|&(a, b)| a <= token && token < b)
        {
            return;
        }
        let line = source.tokens[token].line as f64;
        if self
            .findings
            .iter()
            .any(|f| f.antipattern == id && f.line == line)
        {
            return;
        }
        let rule = catalog::get(id).expect("native rule");
        self.findings
            .push(finding_for(rule, &self.path, rule.description, line));
    }
}
pub fn detect(source: &str, path: &str, ignores: bool) -> Vec<Finding> {
    detect_with_root(source, path, ignores, None)
}
/// Scan a file with a directory-scan or editor-project fallback for markerless projects.
pub fn detect_with_root(
    source: &str,
    path: &str,
    ignores: bool,
    scan_root: Option<&str>,
) -> Vec<Finding> {
    detect_with_comments(source, path, ignores, scan_root).0
}
/// Findings and the exact comment-only source used by native waiver handling.
pub fn detect_with_comments(
    source: &str,
    path: &str,
    ignores: bool,
    scan_root: Option<&str>,
) -> (Vec<Finding>, String) {
    let ios = path.to_ascii_lowercase().ends_with(".swift");
    if scope::excluded_path(path, ios, scan_root) || !paths::ships_to_phone(path, ios) {
        return (vec![], String::new());
    }
    let masked = if ios {
        context::ios_source(source)
    } else {
        source.to_string()
    };
    let s = scope::without_previews(Source::with_language(&masked, ios));
    if scope::excluded_import(&s) {
        return (vec![], String::new());
    }
    let ui = s.text(0, s.tokens.len());
    if (ios && !ui.contains("importSwiftUI")) || (!ios && !ui.contains("importandroidx.compose")) {
        return (vec![], s.comments);
    }
    let mut report = Report {
        findings: vec![],
        path: path.into(),
        suppressed: reuse::suppressed(&s, &reuse::helpers(&s)),
        rasterized: if ios { rendering::ranges(&s) } else { vec![] },
    };
    let swift = path.to_ascii_lowercase().ends_with(".swift");
    if swift {
        if s.text(0, s.tokens.len()).contains("importSwiftUI") {
            swift::scan(&s, &mut report);
        }
    } else {
        kotlin::scan(&s, path, &mut report);
    }
    report.suppressed.clear();
    reuse::scan(&s, path, &mut report);
    report.findings.sort_by(|a, b| {
        a.line
            .total_cmp(&b.line)
            .then(a.antipattern.cmp(&b.antipattern))
    });
    // The snippet shows the code the finding points at, as web findings do.
    let lines: Vec<&str> = source.lines().collect();
    for f in &mut report.findings {
        if let Some(text) = lines.get((f.line as usize).saturating_sub(1)) {
            f.snippet = text.trim().chars().take(160).collect();
        }
    }
    let findings = if ignores {
        impeccable_core::inline_ignores::apply_inline_ignores(report.findings, Some(&s.comments))
    } else {
        report.findings
    };
    (findings, s.comments)
}
pub fn filter_scopes(findings: Vec<Finding>, scopes: &[&str]) -> Vec<Finding> {
    findings
        .into_iter()
        .filter(|f| {
            if let Some(rule) = catalog::get(&f.antipattern) {
                scopes.is_empty()
                    || rule
                        .scopes
                        .unwrap_or(&[])
                        .iter()
                        .any(|s| scopes.contains(s))
            } else {
                !impeccable_core::registry::filter_by_scopes(vec![f.clone()], scopes, |f| {
                    f.antipattern.as_str()
                })
                .is_empty()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixtures() {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/native");
        let mut failures = vec![];
        for lang in ["swift", "kotlin"] {
            for entry in std::fs::read_dir(root.join(lang)).unwrap() {
                let path = entry.unwrap().path();
                let source = std::fs::read_to_string(&path).unwrap();
                let expected: std::collections::BTreeSet<_> = source
                    .lines()
                    .enumerate()
                    .flat_map(|(i, l)| {
                        l.split_once("// expect: ")
                            .into_iter()
                            .flat_map(move |(_, ids)| {
                                ids.split(',').map(move |id| (id.trim().to_string(), i + 1))
                            })
                    })
                    .collect();
                let actual: std::collections::BTreeSet<_> = detect(
                    &source,
                    &format!("App/{}", path.file_name().unwrap().to_string_lossy()),
                    true,
                )
                .into_iter()
                .map(|f| (f.antipattern, f.line as usize))
                .collect();
                if actual != expected {
                    failures.push(format!(
                        "{}\n actual: {:?}\n expected: {:?}",
                        path.display(),
                        actual,
                        expected
                    ));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    }
}

#[cfg(test)]
mod guards {
    use super::*;
    #[test]
    fn line_comments_waive_but_strings_do_not() {
        let source = r##"import SwiftUI
let text = #"// impeccable-disable ios-tiny-text"#
Text("Hi").font(.system(size: 8)) // impeccable-disable-line ios-tiny-text
// impeccable-disable-next-line ios-tiny-text
Text("Hi").font(.system(size: 8))
Text("Hi").font(.system(size: 8))
"##;
        let findings = detect(source, "View.swift", true);
        let tiny: Vec<_> = findings
            .iter()
            .filter(|f| f.antipattern == "ios-tiny-text")
            .map(|f| f.line as usize)
            .collect();
        assert_eq!(tiny, vec![6]);
    }
    #[test]
    fn literal_contents_and_nested_templates_are_opaque() {
        let source = r####"import androidx.compose.runtime.Composable
val demo = """Text("Hi", fontSize = 8.sp)"""
val template = "${run { "Text(hi, fontSize = 8.sp)" }}"
// Text("Hi", fontSize = 8.sp)
/* /* nested */ Text("Hi", fontSize = 8.sp) */
"####;
        assert!(detect(source, "View.kt", true).is_empty());
        let swift = "import SwiftUI\nlet demo = \"\"\"Text(hi).font(.system(size: 8))\"\"\"";
        assert!(detect(swift, "View.swift", true).is_empty());
    }
    #[test]
    fn native_routing_and_scope() {
        assert!(crate::file_system::has_scannable_extension("View.swift"));
        assert!(crate::file_system::has_scannable_extension("View.KT"));
        let source = "import SwiftUI\nText(\"Hi\").font(.system(size: 8))";
        let findings = crate::detect_text::detect_text(
            source,
            "View.swift",
            &crate::detect_text::TextOptions::default(),
        );
        assert_eq!(filter_scopes(findings.clone(), &["ios"]).len(), 2);
        assert!(filter_scopes(findings, &["android"]).is_empty());
        assert!(detect("let value=Font.system(size: 8)", "Model.swift", true).is_empty());
        assert!(detect(
            "fun model() { Text(\"hi\",fontSize=8.sp) }",
            "Model.kt",
            true
        )
        .is_empty());
    }
}

#[cfg(test)]
mod precision_guards {
    use super::*;
    #[test]
    fn callbacks_child_modifiers_and_font_metrics_are_not_inline_issues() {
        let source = r#"import androidx.compose.runtime.Composable
BackHandler(onBack = dismissKeyboard)
ListItem(leadingContent = { Image(modifier = Modifier.size(24.dp)) }, modifier = Modifier.clickable {})
"#;
        assert!(detect(source, "Player.kt", true).is_empty());
        let swift = r#"import SwiftUI
let family = UIFont(name: "Custom", size: 1)
let roundedFamily = UIFont.systemFont(ofSize: 1).rounded()
"#;
        assert!(detect(swift, "Settings.swift", true).is_empty());
    }
}

#[cfg(test)]
mod platform_paths {
    #[test]
    fn paths_distinguish_ios_from_other_apple_platforms() {
        let source = "import SwiftUI\nText(\"Body\").font(.system(size: 14))";
        for path in [
            "App/View.swift",
            "App iOS/View.swift",
            "MyApp-iPadOS/View.swift",
            "Shared/View.swift",
        ] {
            assert_eq!(super::detect(source, path, true).len(), 1, "{path}");
        }
        for path in [
            "App tvOS/View.swift",
            "MyApp-watchOS/View.swift",
            "macOS/View.swift",
            "App visionOS/View.swift",
            "Nested/WatchOS Extension/View.swift",
        ] {
            assert!(super::detect(source, path, true).is_empty(), "{path}");
        }
    }
}
