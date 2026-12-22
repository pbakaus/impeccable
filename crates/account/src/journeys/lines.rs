//! What a journey's refusals and early endings say, read from the one table
//! the extension and the service read too (`extension/walks/journey-lines.js`).
//! The terminal reads the `cli` line of a row.

use serde_json::Value;
use std::sync::OnceLock;

const SOURCE: &str = include_str!("../../../../extension/walks/journey-lines.js");

/// The table: everything after `export default`, which is plain JSON.
fn table() -> &'static Value {
    static TABLE: OnceLock<Value> = OnceLock::new();
    TABLE.get_or_init(|| {
        let json = SOURCE
            .split_once("export default ")
            .and_then(|(_, rest)| rest.trim_end().strip_suffix(';'))
            .expect("journey-lines.js ends `export default {...};`");
        serde_json::from_str(json).expect("journey-lines.js holds JSON")
    })
}

/// The `key` line (`cli`, or a `cli-…` variant) of `code`'s row in
/// `section` (`refused` or `ended`), with `vars` and the table's facts
/// filled in. A code an older service sends reads the row its alias names
/// for this door. `None` when the row or the line isn't there.
pub(super) fn line(section: &str, code: &str, key: &str, vars: &[(&str, &str)]) -> Option<String> {
    let door = key.split('-').next().unwrap_or(key);
    let code = table()["aliases"][section][code][door].as_str().unwrap_or(code);
    let template = table()[section].get(code)?.get(key)?.as_str()?;
    Some(fill(template, vars))
}

/// `code`'s `cli` line in `section`, for a line with no values to fill. The
/// table's test checks every row the engine says this way has one.
pub(super) fn said(section: &str, code: &str) -> String {
    line(section, code, "cli", &[]).unwrap_or_default()
}

/// Fills `{name}` and `{name|fallback}` from `vars`, then the table's facts.
/// One pass: a filled value is never read again. A name with no value and no
/// fallback is left out.
fn fill(template: &str, vars: &[(&str, &str)]) -> String {
    let facts = &table()["facts"];
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}').map(|i| open + i) else { break };
        out.push_str(&rest[..open]);
        let inner = &rest[open + 1..close];
        let (name, fallback) = inner.split_once('|').map_or((inner, None), |(n, f)| (n, Some(f)));
        let given = vars.iter().find(|(k, v)| *k == name && !v.is_empty()).map(|(_, v)| *v);
        out.push_str(given.or_else(|| facts[name].as_str()).or(fallback).unwrap_or(""));
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names a line may ask for: the table's facts, and what the doors fill in.
    const NAMES: &[&str] = &[
        "repo", "repo-name", "owner", "app", "persona", "url", "pr", "page", "step", "workflow", "save", "host", "login",
        "personas", "saved", "setup", "plan-page", "status", "how", "apps",
    ];

    /// Every section of the table.
    const SECTIONS: [&str; 4] = ["refused", "ended", "chrome", "answer"];

    fn names(template: &str) -> Vec<&str> {
        template.split('{').skip(1).filter_map(|s| s.split_once('}')).map(|(inner, _)| inner.split('|').next().unwrap()).collect()
    }

    // Catches: a line naming a value no door fills (it would print blank), a
    // row whose doors drop one of the facts it shares (the five minutes, the
    // no-credit note), and a line that is neither text nor an explicit null.
    #[test]
    fn every_line_names_known_values_and_states_its_rows_facts() {
        let facts = table()["facts"].as_object().unwrap();
        for section in SECTIONS {
            for (code, row) in table()[section].as_object().unwrap() {
                let shared: Vec<&str> = row.get("facts").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
                for (key, line) in row.as_object().unwrap() {
                    if key == "facts" || key == "note" {
                        continue;
                    }
                    assert!(line.is_string() || line.is_null(), "{section}.{code}.{key}");
                    let Some(line) = line.as_str() else { continue };
                    for name in names(line) {
                        assert!(facts.contains_key(name) || NAMES.contains(&name), "{section}.{code}.{key} names {{{name}}}");
                    }
                    for fact in &shared {
                        assert!(facts.contains_key(*fact) && line.contains(&format!("{{{fact}}}")), "{section}.{code}.{key} doesn't say {fact}");
                    }
                }
                for door in ["cli", "panel", "mcp"] {
                    assert!(row.get(door).is_some(), "{section}.{code} has no {door} line or null");
                }
            }
        }
    }

    // Catches: a row the engine says with no values (`said`) missing from the
    // table or left without a terminal line, which would print nothing.
    #[test]
    fn every_row_the_engine_says_plainly_has_a_terminal_line() {
        assert_eq!(table().as_object().unwrap().keys().filter(|k| *k != "facts" && *k != "aliases").count(), SECTIONS.len());
        for (section, code) in [
            ("chrome", "no-extension"),
            ("chrome", "extension-offline"),
            ("chrome", "extension-outdated"),
            ("chrome", "site-unanswered"),
            ("chrome", "site-not-allowed"),
            ("chrome", "not-picked-up"),
            ("ended", "protocol"),
            ("answer", "answer-in-chrome"),
            ("answer", "nothing-needed"),
            ("answer", "bad-request"),
            ("answer", "question-changed"),
            ("answer", "not-started"),
            ("answer", "not-built"),
        ] {
            assert!(!said(section, code).is_empty(), "{section}.{code}");
        }
    }

    // Catches: an alias that names no row, or shadows a row of its own name
    // (which would then never be read).
    #[test]
    fn every_alias_names_a_row_of_its_section() {
        for (section, codes) in table()["aliases"].as_object().unwrap() {
            for (code, doors) in codes.as_object().unwrap() {
                assert!(table()[section].get(code).is_none(), "{section}.{code} is a row and an alias");
                for (door, row) in doors.as_object().unwrap().iter().filter(|(door, _)| *door != "note") {
                    assert!(table()[section].get(row.as_str().unwrap()).is_some(), "{section}.{code}.{door} names no row");
                }
            }
        }
    }

    // Catches: the terminal reading a row differently from the extension and
    // the service (tests/fixtures/journey-lines-render.json holds the lines
    // all three must print).
    #[test]
    fn renders_the_shared_examples() {
        let cases: Value = serde_json::from_str(include_str!("../../../../tests/fixtures/journey-lines-render.json")).unwrap();
        for case in cases.as_array().unwrap() {
            let vars: Vec<(&str, &str)> = case["vars"].as_object().unwrap().iter().map(|(k, v)| (k.as_str(), v.as_str().unwrap())).collect();
            let said = line(case["section"].as_str().unwrap(), case["code"].as_str().unwrap(), case["door"].as_str().unwrap(), &vars);
            assert_eq!(said.as_deref(), case["says"].as_str(), "{case}");
        }
    }
}
