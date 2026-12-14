//! Shipping phone/tablet source, filtered before any rule or helper inference.
use super::lex::Source;

pub fn excluded_path(path: &str, ios: bool, scan_root: Option<&str>) -> bool {
    let path = super::paths::relative(path, scan_root).replace('\\', "/");
    let parts: Vec<_> = path.split('/').collect();
    let file = parts.last().copied().unwrap_or("");
    let lower = file.to_ascii_lowercase();
    if ["debug.swift", "debug.kt"].contains(&lower.as_str())
        || lower.contains("preview")
        || lower.contains("snapshot")
        || lower.contains("screenshottests")
        || file.ends_with("Tests.swift")
        || file.ends_with("Test.kt")
    {
        return true;
    }
    parts.iter().any(|part_original| {
        let part = part_original.to_ascii_lowercase();
        if [
            "test",
            "tests",
            "uitests",
            "androidtest",
            "screenshottests",
            "debug",
        ]
        .contains(&part.as_str())
        {
            return true;
        }
        let words: Vec<_> = part_original
            .split(|c: char| !c.is_ascii_alphanumeric())
            .flat_map(super::lex::name_words)
            .collect();
        if ios {
            ["watchos", "tvos", "macos", "visionos", "watchkit"]
                .iter()
                .any(|v| part.contains(v))
                || words.iter().any(|v| ["tv", "mac"].contains(&v.as_str()))
                || words.windows(2).any(|v| v[0] == "watch" && v[1] == "app")
        } else {
            words
                .iter()
                .any(|v| ["wear", "wearos", "tv", "androidtv", "automotive"].contains(&v.as_str()))
        }
    })
}
pub fn excluded_import(s: &Source) -> bool {
    let text = s.text(0, s.tokens.len());
    text.contains("importandroidx.wear.compose") || text.contains("importandroidx.tv")
}
fn annotated(s: &Source, start: usize, name: &str) -> bool {
    let begin = (0..start)
        .rev()
        .find(|&i| ["}", "{", ";"].contains(&s.at(i)))
        .map_or(0, |i| i + 1);
    (begin..start).any(|i| s.at(i) == "@" && s.at(i + 1) == name)
}
pub fn without_previews(s: Source) -> Source {
    let mut ranges = vec![];
    for i in 0..s.tokens.len() {
        if s.at(i) == "#" && s.at(i + 1) == "Preview" {
            if let Some(c) = s.call(i + 1) {
                ranges.push((i, c.end));
            }
        }
    }
    for d in s.declarations() {
        let header = s.text(d.start, d.header_end);
        if header.contains("PreviewProvider")
            || header.contains("XCTestCase")
            || (["fun", "func"].contains(&d.kind.as_str())
                && (annotated(&s, d.start, "Preview") || annotated(&s, d.start, "Test")))
        {
            let end = if s.at(d.body.1) == "}" {
                d.body.1 + 1
            } else {
                d.body.1
            };
            ranges.push((d.start, end));
        }
    }
    if ranges.is_empty() {
        return s;
    }
    let comments = s.comments.clone();
    let tokens = s
        .tokens
        .into_iter()
        .enumerate()
        .filter_map(|(i, t)| (!ranges.iter().any(|&(a, b)| a <= i && i < b)).then_some(t))
        .collect();
    let mut out = Source::from_tokens(tokens);
    out.comments = comments;
    out
}
