//! Bounded same-file view structure and modifier ownership.
use super::lex::{Call, Source};

pub fn expressions(s: &Source) -> Vec<Call> {
    let mut out = s.calls();
    for i in 0..s.tokens.len() {
        if s.at(i + 1) == "."
            && s.at(i.saturating_sub(1)) != "var"
            && s.declarations().iter().any(|d| {
                d.kind == "var"
                    && d.name == s.at(i)
                    && s.text(d.start, d.header_end).contains("someView")
            })
        {
            out.push(Call {
                start: i,
                args: (i + 1, i + 1),
                bodies: vec![],
                end: i + 1,
            });
        }
    }
    out
}
pub fn has(s: &Source, c: &Call, names: &[&str], depth: usize) -> bool {
    if depth > 4 {
        return false;
    }
    if names.contains(&s.at(c.start)) {
        return true;
    }
    if c.bodies
        .iter()
        .any(|&(a, b)| range_has(s, a, b, names, depth + 1))
    {
        return true;
    }
    let candidates: Vec<_> = s
        .declarations()
        .iter()
        .filter(|d| d.name == s.at(c.start) && ["var", "func", "struct"].contains(&d.kind.as_str()))
        .collect();
    candidates.len() == 1
        && range_has(
            s,
            candidates[0].body.0,
            candidates[0].body.1,
            names,
            depth + 1,
        )
}
pub fn range_has(s: &Source, a: usize, b: usize, names: &[&str], depth: usize) -> bool {
    if depth > 4 {
        return false;
    }
    let mut i = a;
    while i < b {
        if ["background", "overlay", "toolbar"].contains(&s.at(i)) {
            if let Some(c) = s.call(i) {
                i = c.end;
                continue;
            }
        }
        if names.contains(&s.at(i)) && (s.call(i).is_some() || s.at(i + 1) == ".") {
            return true;
        }
        if s.declarations()
            .iter()
            .any(|d| d.name == s.at(i) && d.start != i.saturating_sub(1))
        {
            let c = s.call(i).unwrap_or(Call {
                start: i,
                args: (i + 1, i + 1),
                bodies: vec![],
                end: i + 1,
            });
            if has(s, &c, names, depth + 1) {
                return true;
            }
        }
        i += 1;
    }
    false
}
pub fn button_semantics(s: &Source, c: &Call) -> bool {
    let defs: Vec<_> = s
        .declarations()
        .iter()
        .filter(|d| d.name == s.at(c.start) && ["struct", "func", "var"].contains(&d.kind.as_str()))
        .collect();
    if defs.len() != 1 {
        return false;
    }
    let d = defs[0];
    (d.body.0..d.body.1).filter_map(|i| s.call(i)).any(|m| {
        s.at(m.start) == "accessibilityAction"
            || s.at(m.start) == "accessibilityAddTraits" && m.args(s).contains(".isButton")
    })
}
