//! View receivers, including values without a constructor call at the use site.
use super::lex::{Call, Source};
fn identifier(s: &str) -> bool {
    s.chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
}
fn value(s: &Source, start: usize) -> Option<Call> {
    if !identifier(s.at(start)) {
        return None;
    }
    let mut end = start + 1;
    loop {
        if ["?", "!"].contains(&s.at(end)) {
            end += 1;
        }
        if s.at(end) == "." && identifier(s.at(end + 1)) && s.call(end + 1).is_none() {
            end += 2;
        } else {
            break;
        }
    }
    Some(Call {
        start,
        args: (start + 1, start + 1),
        bodies: vec![],
        end,
    })
}
pub fn expressions(s: &Source) -> Vec<Call> {
    let mut out = s.calls();
    for i in 0..s.tokens.len() {
        if s.call(i).is_some()
            || (i > 0 && s.at(i - 1) == ".")
            || ["SwiftUI", "UIKit"].contains(&s.at(i))
        {
            continue;
        }
        if let Some(c) = value(s, i) {
            if s.at(c.end) == "."
                && s.call(c.end + 1).is_some_and(|m| {
                    s.at(m.start)
                        .chars()
                        .next()
                        .is_some_and(|ch| ch.is_ascii_lowercase())
                })
            {
                out.push(c);
            }
        }
    }
    out
}
pub fn single(s: &Source, mut a: usize, b: usize) -> Option<Call> {
    if s.at(a) == "return" {
        a += 1;
    }
    if ["SwiftUI", "UIKit"].contains(&s.at(a)) && s.at(a + 1) == "." {
        a += 2;
    }
    let c = s.call(a).or_else(|| value(s, a))?;
    (s.chain(&c).last().map_or(c.end, |m| m.end) == b).then_some(c)
}
fn value_name(s: &Source, c: &Call) -> usize {
    let mut i = c.end.saturating_sub(1);
    while i > c.start && ["?", "!"].contains(&s.at(i)) {
        i -= 1;
    }
    i
}
fn framework(s: &Source, c: &Call) -> bool {
    if c.start >= 2 && s.at(c.start - 1) == "." {
        return s.at(c.start - 2) == "SwiftUI";
    }
    !s.declarations()
        .iter()
        .any(|d| d.name == s.at(c.start) && ["struct", "class", "enum"].contains(&d.kind.as_str()))
}
pub fn icon(s: &Source, c: &Call, depth: usize) -> bool {
    if depth > 6 {
        return false;
    }
    if s.at(c.start) == "configuration"
        && s.at(c.start + 1) == "."
        && s.at(c.start + 2) == "icon"
        && s.declarations().iter().any(|d| {
            d.body.0 <= c.start
                && c.start < d.body.1
                && s.text(d.start, d.header_end).contains("LabelStyle")
        })
    {
        return true;
    }
    let name = s.at(c.start);
    let chain = s.chain(c);
    if name == "Image" && framework(s, c) {
        return true;
    }
    if name == "Label" && framework(s, c) {
        return chain
            .iter()
            .any(|m| s.at(m.start) == "labelStyle" && m.args(s) == ".iconOnly");
    }
    if ["Button", "Link", "NavigationLink", "Menu", "Toggle"].contains(&name) {
        if let Some((a, b)) = label_range(s, c) {
            return single(s, a, b).is_some_and(|label| icon(s, &label, depth + 1));
        }
    }
    if ["Group", "HStack", "VStack", "ZStack"].contains(&name) {
        if let Some(&(a, b)) = c.bodies.first() {
            if let Some(child) = single(s, a, b) {
                return icon(s, &child, depth + 1);
            }
        }
    }
    let at = if s.call(c.start).is_none() {
        value_name(s, c)
    } else {
        c.start
    };
    if let Some(binding) = super::values::lookup(s, s.at(at), at) {
        if binding.value.0 < binding.value.1 {
            if let Some(v) = single(s, binding.value.0, binding.value.1) {
                return icon(s, &v, depth + 1);
            }
        }
        let d = binding.declaration;
        if s.at(d + 2) == ":" && s.at(d + 3) == "Image" {
            return true;
        }
    }
    let defs: Vec<_> = s
        .declarations()
        .iter()
        .filter(|d| d.name == s.at(at) && ["var", "func", "struct"].contains(&d.kind.as_str()))
        .collect();
    if defs.len() == 1 {
        let d = defs[0];
        let body = if d.kind == "struct" {
            s.declarations()
                .iter()
                .find(|v| v.name == "body" && d.body.0 <= v.start && v.body.1 < d.body.1)
                .map(|v| v.body)
        } else {
            Some(d.body)
        };
        if let Some((a, b)) = body {
            if let Some(v) = single(s, a, b) {
                return icon(s, &v, depth + 1);
            }
        }
    }
    // A concrete Image parameter is visible evidence; generic View parameters are not.
    if s.declarations().iter().any(|d| {
        d.body.0 <= at
            && at < d.body.1
            && d.params.is_some_and(|(a, b)| {
                (a..b).any(|i| s.at(i) == s.at(at) && s.at(i + 1) == ":" && s.at(i + 2) == "Image")
            })
    }) {
        return true;
    }
    false
}

pub fn label_range(s: &Source, c: &Call) -> Option<(usize, usize)> {
    let (a, b) = if let Some(&(a, b)) = c.bodies.last() {
        (a, b)
    } else {
        let (a, b) = s.named_range(c, "label", ":")?;
        if s.at(a) != "{" {
            return None;
        }
        (a + 1, b - 1)
    };
    Some((a, b))
}
pub fn image_label(s: &Source, c: &Call) -> Option<Call> {
    let (a, b) = label_range(s, c)?;
    fn sole_image(s: &Source, mut a: usize, b: usize, depth: usize) -> Option<Call> {
        if depth > 4 {
            return None;
        }
        if s.at(a) == "return" {
            a += 1;
        }
        let root = s.call(a)?;
        if s.chain(&root).last().map_or(root.end, |m| m.end) != b {
            return None;
        }
        if s.at(a) == "Image" {
            return Some(root);
        }
        if ["Group", "HStack", "VStack", "ZStack"].contains(&s.at(a)) && root.bodies.len() == 1 {
            let (a, b) = root.bodies[0];
            return sole_image(s, a, b, depth + 1);
        }
        None
    }
    sole_image(s, a, b, 0)
}
