//! The decision page `serve-question` serves: one hand-edited file,
//! `question_page.html`, with a named `@@slot@@` wherever serve_question.rs
//! fills something in.
//! Paper, ink and the dark theme follow impeccable-site; the inline logo
//! outlines reuse its site/public/assets/brand/impeccable-logo-on-light.svg
//! (at eb5348e48fcd94d0d74895488b985988a401a2e2) with a tight viewBox and
//! theme-aware fills. All type is system fonts.

const TEMPLATE: &str = include_str!("question_page.html");
const THEME_CSS: &str = include_str!("../../../ui/component-review/theme.css");

/// The page with each `@@name@@` slot filled from `slots`. One pass over the
/// template: a filled value is never scanned again, so payload text that
/// spells a slot's name stays as written.
pub fn render(slots: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(TEMPLATE.len() + THEME_CSS.len() + slots.iter().map(|s| s.1.len()).sum::<usize>());
    let mut rest = TEMPLATE;
    while let Some(at) = rest.find("@@") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let name = after.find("@@").map(|end| &after[..end]);
        let value = name.and_then(|n| if n == "theme_css" { Some(THEME_CSS) } else { slots.iter().find(|s| s.0 == n).map(|s| s.1) });
        match (name, value) {
            (Some(n), Some(v)) => {
                out.push_str(v);
                rest = &after[n.len() + 2..];
            }
            _ => {
                out.push_str("@@");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_slot_in_the_template_is_one_the_page_fills() {
        let names: Vec<&str> = TEMPLATE.split("@@").skip(1).step_by(2).collect();
        assert_eq!(names, ["doc_title", "theme_css", "title", "question", "cards", "ask", "followup", "key", "beat", "idle_grace_ms", "await_next"]);
    }
}
