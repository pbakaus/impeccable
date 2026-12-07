//! Conservative session baseline attribution for PostToolUse and Stop. Never
//! use HEAD as a session baseline: the working tree may already be dirty. Only
//! a verified first Edit/Write/patch preimage from the edit payload establishes
//! a baseline, for both text and static HTML scans.

use impeccable_core::findings::Finding;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::edit_scope::{line_in_ranges, EditScope};
use crate::hook_lib::{
    detector_detect_html_source, detector_detect_text, ensure_file, sessions, Cache,
    HookScanOptions, Runtime,
};

const FIELD: &str = "stopBaseline";
const MAX_FINDINGS: usize = 256;
const MAX_COUNT_PER_KEY: u64 = 65_535;

/// Exclude line numbers so an unrelated insertion/deletion does not make old
/// debt new. Preserve multiplicity so adding an identical occurrence is new.
/// Hash the detector identity rather than storing source or snippets in cache.
///
/// - Grouped findings carrying `(and N more)` (such as `low-contrast` colour
///   pairs) are weighted by `1 + N` on their uncounted snippet so removing one
///   of 3 pre-existing elements does not look like a brand-new finding while
///   adding a 4th is still caught.
/// - Static-HTML whole-page `design-system-*` findings (`line == 0` with an
///   `ignoreValue`) hash without the sampled element text so editing copy inside
///   an element that already violated a token does not look new.
/// - Every ordinary finding without `(and N more)` keeps the exact v1 digest.
fn key_and_weight(finding: &Finding) -> (String, u64) {
    let (uncounted, more) = impeccable_core::checks::rules::split_more_count(&finding.snippet);
    let weight = 1u64.saturating_add(more as u64).min(MAX_COUNT_PER_KEY);
    let is_static_ds = finding.line == 0.0
        && finding.antipattern.starts_with("design-system-")
        && finding.extras.contains_key("ignoreValue");
    let identity = if is_static_ds {
        json!([finding.antipattern, finding.extras])
    } else {
        json!([finding.antipattern, uncounted, finding.extras])
    };
    (
        format!("{:x}", Sha256::digest(identity.to_string().as_bytes())),
        weight,
    )
}

pub fn counts_map(findings: &[Finding]) -> Map<String, Value> {
    let mut counts = Map::new();
    for finding in findings {
        let (key, weight) = key_and_weight(finding);
        let count = counts.get(&key).and_then(Value::as_u64).unwrap_or(0);
        let next = count.saturating_add(weight).min(MAX_COUNT_PER_KEY);
        counts.insert(key, Value::from(next));
    }
    counts
}

fn entry<'a>(cache: &'a Cache, session: &str, file: &str) -> Option<&'a Map<String, Value>> {
    sessions(cache)?
        .get(session)?
        .get("files")?
        .get(file)?
        .as_object()
}

pub fn has_file_entry(cache: &Cache, session: &str, file: &str) -> bool {
    entry(cache, session, file).is_some()
}

fn baseline(cache: &Cache, session: &str, file: &str) -> Option<Map<String, Value>> {
    let value = entry(cache, session, file)?.get(FIELD)?;
    if value.get("version")?.as_u64()? != 1
        || value.get("engine")?.as_str()? != env!("CARGO_PKG_VERSION")
    {
        return None;
    }
    let counts = value.get("counts")?.as_object()?;
    if counts.len() > MAX_FINDINGS
        || counts.iter().any(|(k, v)| {
            k.len() != 64
                || !k.bytes().all(|b| b.is_ascii_hexdigit())
                || !matches!(v.as_u64(), Some(1..=MAX_COUNT_PER_KEY))
        })
    {
        return None;
    }
    Some(counts.clone())
}

pub fn has_baseline(cache: &Cache, session: &str, file: &str) -> bool {
    baseline(cache, session, file).is_some()
}

pub fn has_nonempty_baseline(cache: &Cache, session: &str, file: &str) -> bool {
    baseline(cache, session, file).is_some_and(|m| !m.is_empty())
}

/// Scan `original` using the same engine and options as the post-edit scan.
pub fn scan_text_or_html(
    rt: &Runtime,
    content: &str,
    file: &str,
    html: bool,
    scan: &HookScanOptions,
) -> Option<Vec<Finding>> {
    if content.is_empty() {
        return Some(Vec::new());
    }
    if html {
        detector_detect_html_source(rt, content, file, scan).ok()
    } else {
        Some(detector_detect_text(content, file, scan))
    }
}

/// Record a session baseline on the first primary edit of `file`, using the
/// verified pre-edit text from `scope`.
///
/// Fast path: when `original` is empty (newly created file) or the post-edit
/// scan `current_findings` is empty (clean file after edit), `reconcile` would
/// leave `counts: {}` regardless of what existed before, so no pre-edit scan
/// is needed.
pub fn capture_from_scope(
    rt: &Runtime,
    cache: &mut Cache,
    session: &str,
    file: &str,
    html: bool,
    scan: &HookScanOptions,
    scope: &EditScope,
    current_findings: &[Finding],
) {
    if session.is_empty() || session == "unknown" {
        return;
    }
    let Some(original) = scope.original.as_deref() else {
        return;
    };
    let counts = if original.is_empty() || current_findings.is_empty() {
        Map::new()
    } else {
        let Some(before_findings) = scan_text_or_html(rt, original, file, html, scan) else {
            return;
        };
        if before_findings.len() > MAX_FINDINGS {
            return;
        }
        let map = counts_map(&before_findings);
        if map.len() > MAX_FINDINGS {
            return;
        }
        map
    };
    ensure_file(cache, session, file).insert(
        FIELD.into(),
        json!({
            "version": 1,
            "engine": env!("CARGO_PKG_VERSION"),
            "counts": counts,
        }),
    );
}

/// Once existing debt disappears, it cannot exempt a later reintroduction.
pub fn reconcile(cache: &mut Cache, session: &str, file: &str, findings: &[Finding]) {
    let Some(mut old) = baseline(cache, session, file) else {
        return;
    };
    let current = counts_map(findings);
    old.retain(|key, value| {
        let count = current
            .get(key)
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(value.as_u64().unwrap_or(0));
        *value = Value::from(count);
        count > 0
    });
    ensure_file(cache, session, file).get_mut(FIELD).unwrap()["counts"] = Value::Object(old);
}

/// Do not retain an exemption through edits we deliberately stop scanning.
pub fn invalidate(cache: &mut Cache, session: &str, file: &str) {
    ensure_file(cache, session, file).remove(FIELD);
}

#[derive(Default)]
pub struct Classified {
    pub findings: Vec<Finding>,
    /// Input index of each entry in `findings`.
    pub kept: Vec<usize>,
    pub pre_existing: usize,
    pub new: usize,
}

/// Classify `findings` against an explicit pre-edit `counts` multiset.
/// When `changed_lines` is non-empty, findings on untouched lines consume the
/// pre-existing budget first so a newly added duplicate on a changed line is
/// the one that survives.
pub fn classify_counts(
    counts: &mut Map<String, Value>,
    findings: Vec<Finding>,
    changed_lines: &[(usize, usize)],
) -> Classified {
    let mut suppressed = vec![false; findings.len()];
    let consume = |idx: usize,
                   finding: &Finding,
                   counts: &mut Map<String, Value>,
                   suppressed: &mut [bool]| {
        let (k, weight) = key_and_weight(finding);
        let avail = counts.get(&k).and_then(Value::as_u64).unwrap_or(0);
        if avail >= weight {
            counts.insert(k, Value::from(avail - weight));
            suppressed[idx] = true;
        } else if avail > 0 {
            counts.insert(k, Value::from(0));
        }
    };
    if !changed_lines.is_empty() {
        for (i, f) in findings.iter().enumerate() {
            if !line_in_ranges(f.line, changed_lines) {
                consume(i, f, counts, &mut suppressed);
            }
        }
        for (i, f) in findings.iter().enumerate() {
            if !suppressed[i] && line_in_ranges(f.line, changed_lines) {
                consume(i, f, counts, &mut suppressed);
            }
        }
    } else {
        for (i, f) in findings.iter().enumerate() {
            consume(i, f, counts, &mut suppressed);
        }
    }
    let mut result = Classified::default();
    for (i, f) in findings.into_iter().enumerate() {
        if suppressed[i] {
            result.pre_existing += 1;
        } else {
            result.new += 1;
            result.findings.push(f);
            result.kept.push(i);
        }
    }
    result
}

pub fn classify_with_ranges(
    cache: &Cache,
    session: &str,
    file: &str,
    findings: Vec<Finding>,
    changed_lines: &[(usize, usize)],
) -> Classified {
    let Some(mut counts) = baseline(cache, session, file) else {
        let len = findings.len();
        return Classified {
            findings,
            kept: (0..len).collect(),
            pre_existing: 0,
            new: 0,
        };
    };
    classify_counts(&mut counts, findings, changed_lines)
}

pub fn classify(cache: &Cache, session: &str, file: &str, findings: Vec<Finding>) -> Classified {
    classify_with_ranges(cache, session, file, findings, &[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use impeccable_core::findings::finding;

    #[test]
    fn stop_baseline_suppresses_pre_existing_design_system_findings_when_recorded() {
        let mut cache = Cache::new();
        let font = finding("design-system-font", "a.css", "font-family: serif", 1.0);
        ensure_file(&mut cache, "s", "a.css").insert(
            FIELD.into(),
            json!({
                "version": 1, "engine": env!("CARGO_PKG_VERSION"), "counts": counts_map(std::slice::from_ref(&font)),
            }),
        );
        let res = classify(&cache, "s", "a.css", vec![font]);
        assert_eq!(res.pre_existing, 1);
        assert!(res.findings.is_empty());
    }

    #[test]
    fn stop_baseline_survivors_keep_their_occurrence_keys() {
        use crate::hook_lib::{dedupe_against_cache, finding_cache_keys, remember_findings};
        let same = |line: f64| finding("side-tab", "a.css", "border-left: 4px solid red", line);
        let scan = [same(1.0), same(2.0), same(3.0), same(4.0)];
        let mut cache = Cache::new();
        ensure_file(&mut cache, "s", "a.css").insert(
            FIELD.into(),
            json!({
                "version": 1, "engine": env!("CARGO_PKG_VERSION"), "counts": counts_map(&scan[..2]),
            }),
        );
        let keys = finding_cache_keys(&scan);
        // Stop already reported the first three; the fourth is the new one.
        remember_findings(&mut cache, "s", "a.css", &keys[..3]);
        let classified = classify(&cache, "s", "a.css", scan.to_vec());
        assert_eq!(classified.kept, vec![2, 3]);
        let kept: Vec<String> = classified.kept.iter().map(|&i| keys[i].clone()).collect();
        let fresh = dedupe_against_cache(&classified.findings, &kept, &mut cache, "s", "a.css");
        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh[0].line, 4.0);
    }

    #[test]
    fn stop_baseline_old_engine_and_malformed_cache_keep_findings_without_suppressing() {
        let mut cache = Cache::new();
        let f = finding("side-tab", "a.css", "border-left: 4px solid red", 1.0);
        for record in [
            json!({"version": 1, "engine": "0.0.0", "counts": {}}),
            json!({"version": 1, "engine": env!("CARGO_PKG_VERSION"), "counts": {"bad": -1}}),
        ] {
            ensure_file(&mut cache, "s", "a.css").insert(FIELD.into(), record);
            let res = classify(&cache, "s", "a.css", vec![f.clone()]);
            assert_eq!(res.pre_existing, 0);
            assert_eq!(res.findings.len(), 1);
            assert!(!res.findings[0].name.contains("[attribution unknown]"));
        }
    }

    #[test]
    fn classify_with_ranges_keeps_duplicate_on_changed_line_over_untouched_line() {
        let mut cache = Cache::new();
        let old_one = finding("gradient-text", "hero.html", "background-clip: text + gradient", 11.0);
        let page_dup = finding("gradient-text", "hero.html", "background-clip: text + gradient", 0.0);
        ensure_file(&mut cache, "s", "hero.html").insert(
            FIELD.into(),
            json!({
                "version": 1,
                "engine": env!("CARGO_PKG_VERSION"),
                "counts": counts_map(&[old_one.clone(), page_dup.clone()]),
            }),
        );
        // Edit added a second gradient-text on line 3 (above line 11).
        let added = finding("gradient-text", "hero.html", "background-clip: text + gradient", 3.0);
        let res = classify_with_ranges(
            &cache,
            "s",
            "hero.html",
            vec![added, old_one, page_dup],
            &[(3, 3)],
        );
        assert_eq!(res.pre_existing, 2);
        assert_eq!(res.new, 1);
        assert_eq!(res.findings.len(), 1);
        assert_eq!(res.findings[0].line, 3.0);
    }

    #[test]
    fn grouped_more_count_suppresses_reduction_and_flags_increase() {
        let mut cache = Cache::new();
        let three = finding(
            "low-contrast",
            "hero.html",
            "3.7:1 (need 4.5:1) — text #666666 on #000000 (and 2 more)",
            12.0,
        );
        ensure_file(&mut cache, "s", "hero.html").insert(
            FIELD.into(),
            json!({
                "version": 1,
                "engine": env!("CARGO_PKG_VERSION"),
                "counts": counts_map(&[three]),
            }),
        );
        // Fixing 1 of 3 pre-existing elements leaves 2 -> must NOT flag as new.
        let two = finding(
            "low-contrast",
            "hero.html",
            "3.7:1 (need 4.5:1) — text #666666 on #000000 (and 1 more)",
            12.0,
        );
        reconcile(&mut cache, "s", "hero.html", std::slice::from_ref(&two));
        let after_fix = classify(&cache, "s", "hero.html", vec![two]);
        assert!(after_fix.findings.is_empty());
        // Adding a 3rd back -> 3 > 2 -> MUST flag as new.
        let three_again = finding(
            "low-contrast",
            "hero.html",
            "3.7:1 (need 4.5:1) — text #666666 on #000000 (and 2 more)",
            12.0,
        );
        let after_add = classify(&cache, "s", "hero.html", vec![three_again]);
        assert_eq!(after_add.findings.len(), 1);
    }

    #[test]
    fn static_design_system_key_ignores_element_copy_changes() {
        let mut cache = Cache::new();
        let mut before = finding(
            "design-system-font",
            "hero.html",
            "h1 \"Supercharge your workflow\" uses Inter; not declared in DESIGN.md typography",
            0.0,
        );
        before.extras.insert("ignoreValue".into(), json!("Inter"));
        ensure_file(&mut cache, "s", "hero.html").insert(
            FIELD.into(),
            json!({
                "version": 1,
                "engine": env!("CARGO_PKG_VERSION"),
                "counts": counts_map(&[before]),
            }),
        );
        let mut after_copy = finding(
            "design-system-font",
            "hero.html",
            "h1 \"Ship faster with less noise\" uses Inter; not declared in DESIGN.md typography",
            0.0,
        );
        after_copy.extras.insert("ignoreValue".into(), json!("Inter"));
        assert!(classify(&cache, "s", "hero.html", vec![after_copy]).findings.is_empty());

        let mut new_font = finding(
            "design-system-font",
            "hero.html",
            "h1 \"Ship faster\" uses Poppins; not declared in DESIGN.md typography",
            0.0,
        );
        new_font.extras.insert("ignoreValue".into(), json!("Poppins"));
        assert_eq!(classify(&cache, "s", "hero.html", vec![new_font]).findings.len(), 1);
    }
}
