//! Compose text scaling and control semantics, using argument and modifier ownership.
use super::{
    lex::{Call, Source},
    Report,
};

pub fn modifier_range(s: &Source, c: &Call) -> Option<(usize, usize)> {
    if let Some(range) = s.named_range(c, "modifier", "=") {
        return Some(range);
    }
    let mut i = c.args.0;
    while i < c.args.1 {
        if s.at(i) == "Modifier" {
            let a = i;
            while i < c.args.1 && s.at(i) != "," {
                i = s.close(i).filter(|&j| j > i).map_or(i + 1, |j| j + 1);
            }
            return Some((a, i));
        }
        i = s.close(i).filter(|&j| j > i).map_or(i + 1, |j| j + 1);
    }
    None
}
pub fn modifier(s: &Source, c: &Call) -> Vec<Call> {
    let Some((a, b)) = modifier_range(s, c) else {
        return vec![];
    };
    let mut out = vec![];
    let mut i = a;
    while i < b {
        if s.at(i) == "." {
            if let Some(m) = s.call(i + 1) {
                i = m.end;
                out.push(m);
                continue;
            }
        }
        i = s.close(i).filter(|&j| j > i).map_or(i + 1, |j| j + 1);
    }
    out
}
pub fn argument_token(s: &Source, c: &Call, key: &str) -> usize {
    s.anchor(c, key, "=")
}
pub fn scan(s: &Source, report: &mut Report) {
    let calls = s.calls();
    // Resolve simple local aliases for density/configuration.fontScale.
    let mut scales = vec!["fontScale".to_string()];

    for i in 0..s.tokens.len() {
        if s.at(i) == "fontScale" && i >= 2 && s.at(i - 1) == "." {
            // val scale = LocalDensity.current.fontScale, including .let-free aliases.
            let start = (0..i)
                .rev()
                .find(|&j| s.at(j) == "val" || s.at(j) == ";" || s.at(j) == "}");
            if let Some(j) = start.filter(|&j| s.at(j) == "val" && s.at(j + 2) == "=") {
                scales.push(s.at(j + 1).into());
            }
        }
    }
    for c in &calls {
        let name = s.at(c.start);
        let mods = modifier(s, c);
        let clickable = mods
            .iter()
            .find(|m| ["clickable", "combinedClickable"].contains(&s.at(m.start)));
        if ["Text", "BasicText"].contains(&name) {
            if let Some(m) = clickable {
                let has_role = s
                    .named(m, "role")
                    .is_some_and(|v| v.starts_with("Role.") && v != "Role.None");
                let semantic_role = mods.iter().any(|m| {
                    ["semantics", "clearAndSetSemantics"].contains(&s.at(m.start))
                        && m.body(s).contains("role=")
                });
                // A row may inherit a role through a directly enclosing semantics block.
                if !has_role
                    && !semantic_role
                    && super::precision::standalone_text_action(s, c, m, &mods)
                {
                    report.add("android-clickable-text-not-button", s, m.start);
                }
            }
        }
        if ["Text", "BasicText", "TextStyle", "SpanStyle"].contains(&name) {
            if let Some((a, b)) = s.named_range(c, "fontSize", "=") {
                let value = s.text(a, b);
                let dp_conversion = value.contains(".dp.toSp(");
                let divides = (a..b).any(|i| {
                    s.at(i) == "/"
                        && ((i + 1..b)
                            .take_while(|&j| ![",", ";", "+", "-", "*", "/"].contains(&s.at(j)))
                            .any(|j| scales.iter().any(|v| v == s.at(j))))
                });
                if dp_conversion || divides {
                    report.add("android-font-scale-cancelled", s, a.saturating_sub(2));
                }
            }
        }
        if name == "Density"
            && s.named(c, "fontScale")
                .is_some_and(|v| ["1", "1f", "1.0f", "1.0"].contains(&v.as_str()))
        {
            let provided = calls.iter().any(|p| {
                s.at(p.start) == "CompositionLocalProvider"
                    && p.args.0 < c.start
                    && c.end <= p.args.1
                    && {
                        let prefix = s.text(p.args.0, c.start);
                        prefix.ends_with("LocalDensityprovides")
                    }
            });
            if provided {
                report.add(
                    "android-font-scale-cancelled",
                    s,
                    argument_token(s, c, "fontScale"),
                );
            }
        }
    }
    for i in 0..s.tokens.len() {
        if s.at(i) != "/" {
            continue;
        }
        let inside_font = calls.iter().any(|c| {
            s.named_range(c, "fontSize", "=")
                .is_some_and(|(a, b)| a <= i && i < b)
        });
        if inside_font {
            continue;
        }
        let end = (i + 16).min(s.tokens.len());
        let scale = (i + 1..end)
            .take_while(|&j| ![";", "{", "}", ",", "+", "-", "*", "/"].contains(&s.at(j)))
            .any(|j| scales.iter().any(|v| v == s.at(j)));
        let sp = (i >= 2 && s.at(i - 1) == "sp" && s.at(i - 2) == ".")
            || (0..i).rev().any(|j| {
                s.at(j) == "("
                    && s.close(j)
                        .is_some_and(|k| k > i && s.at(k + 1) == "." && s.at(k + 2) == "sp")
            });
        if scale && sp {
            report.add("android-font-scale-cancelled", s, i);
        }
    }
}

pub fn padding(s: &Source, p: &Call, axis: &str) -> Option<f64> {
    let literal = |v: String| v.strip_suffix(".dp").and_then(super::lex::number);
    literal(p.args(s)).or_else(|| s.named(p, axis).and_then(literal))
}
