//! Bounded same-file literal evaluation; unresolved branches stay unknown.
use super::lex::{number, Source, Token};
#[derive(Clone, Debug)]
pub struct Binding {
    pub name: String,
    pub value: (usize, usize),
    pub scope: (usize, usize),
    pub declaration: usize,
}
pub fn bindings(s: &Source) -> Vec<Binding> {
    let mut out = vec![];
    for i in 0..s.tokens.len() {
        if !["let", "val", "var"].contains(&s.at(i)) {
            continue;
        }
        let name = s.at(i + 1);
        if name.is_empty() || name == "(" {
            continue;
        }
        let mut j = i + 2;
        while j < s.tokens.len()
            && s.tokens[j].line == s.tokens[i].line
            && !["=", ";", "{"].contains(&s.at(j))
        {
            j += 1;
        }
        if s.at(j) != "=" || s.at(i) == "var" {
            let scope = (0..i)
                .rev()
                .find(|&j| s.at(j) == "{" && s.close(j).is_some_and(|end| end > i))
                .map(|j| (j + 1, s.close(j).unwrap()))
                .unwrap_or((0, s.tokens.len()));
            out.push(Binding {
                name: name.into(),
                value: (i, i),
                scope,
                declaration: i,
            });
            continue;
        }
        let a = j + 1;
        j = a;
        while j < s.tokens.len() {
            if [";", "}"].contains(&s.at(j)) {
                break;
            }
            if j > a
                && s.tokens[j].line > s.tokens[j - 1].line
                && ![".", "?", ":", "+", "-", "*", "/"].contains(&s.at(j))
                && !["=", ".", ":", "?", "+", "-", "*", "/"].contains(&s.at(j - 1))
            {
                break;
            }
            j = s
                .close(j)
                .filter(|&end| end > j)
                .map_or(j + 1, |end| end + 1);
        }
        let scope = (0..i)
            .rev()
            .find(|&j| s.at(j) == "{" && s.close(j).is_some_and(|end| end > i))
            .map(|j| (j + 1, s.close(j).unwrap()))
            .unwrap_or((0, s.tokens.len()));
        if a < j {
            out.push(Binding {
                name: name.into(),
                value: (a, j),
                scope,
                declaration: i,
            });
        }
    }
    // Closure parameters shadow file constants just as function parameters do.
    for i in 0..s.tokens.len() {
        if s.at(i) != "{" {
            continue;
        }
        let Some(end) = s.close(i) else {
            continue;
        };
        let mut j = i + 1;
        while j < end && j < i + 24 {
            if s.at(j) == "in" || (s.at(j) == "-" && s.at(j + 1) == ">") {
                for k in i + 1..j {
                    if (k == i + 1 || [",", "("].contains(&s.at(k - 1)))
                        && s.at(k) != "_"
                        && s.at(k).chars().next().is_some_and(|c| c.is_alphabetic())
                    {
                        out.push(Binding {
                            name: s.at(k).into(),
                            value: (k, k),
                            scope: (i + 1, end),
                            declaration: i,
                        });
                    }
                }
                break;
            }
            if [
                "let", "val", "var", "for", "if", "guard", "return", "=", "{", ";", "STRING",
            ]
            .contains(&s.at(j))
            {
                break;
            }
            j += 1;
        }
    }
    out
}
pub fn lookup<'a>(s: &'a Source, name: &str, at: usize) -> Option<&'a Binding> {
    let candidates: Vec<_> = s
        .bindings()
        .iter()
        .filter(|b| b.name == name && b.scope.0 <= at && at < b.scope.1)
        .collect();
    let nearest = candidates
        .into_iter()
        .min_by_key(|b| (b.scope.1 - b.scope.0, usize::MAX - b.declaration));
    let parameter = s.declarations().iter().any(|d| {
        d.body.0 <= at
            && at < d.body.1
            && d.params
                .is_some_and(|(a, b)| (a..b).any(|j| s.at(j) == name && s.at(j + 1) == ":"))
            && nearest.is_none_or(|b| b.declaration < d.body.0)
    });
    if parameter {
        return None;
    }
    nearest
}
pub fn expand(s: &Source, a: usize, b: usize, depth: usize) -> Vec<Token> {
    let mut out = vec![];
    let mut i = a;
    while i < b {
        let mut used = 1;
        let binding = if i + 2 < b && s.at(i + 1) == "." {
            let prefix = s.at(i);
            if ["self", "Self"].contains(&prefix) {
                used = 3;
                lookup(s, s.at(i + 2), i)
            } else if let Some(d) = s.declarations().iter().find(|d| {
                d.name == prefix && ["struct", "class", "enum", "object"].contains(&d.kind.as_str())
            }) {
                used = 3;
                s.bindings()
                    .iter()
                    .find(|binding| binding.name == s.at(i + 2) && binding.scope == d.body)
            } else {
                lookup(s, s.at(i), i)
            }
        } else if i == 0 || s.at(i - 1) != "." {
            lookup(s, s.at(i), i)
        } else {
            None
        };
        if depth < 8
            && ![":", "="].contains(&s.at(i + used))
            && !binding.is_some_and(|binding| s.scaled_bindings().contains(&binding.declaration))
        {
            if let Some(binding) = binding {
                if !(binding.value.0 <= i && i < binding.value.1) {
                    let expanded = expand(s, binding.value.0, binding.value.1, depth + 1);
                    let text: String = expanded.iter().map(|t| t.text.as_str()).collect();
                    // Transparent backgrounds do not establish a standalone text action.
                    if matches!(text.as_str(), "Color.Transparent" | "Color.Unspecified")
                        || numeric_tokens(&expanded).is_some()
                    {
                        out.extend(expanded.into_iter().map(|mut t| {
                            t.line = s.tokens[i].line;
                            t
                        }));
                        i += used;
                        continue;
                    }
                }
            }
        }
        out.push(s.tokens[i].clone());
        i += 1;
    }
    out
}

pub fn numeric(s: &Source, a: usize, b: usize) -> Option<(f64, String)> {
    numeric_tokens(&expand(s, a, b, 0))
}
fn numeric_tokens(tokens: &[Token]) -> Option<(f64, String)> {
    if tokens.is_empty() {
        return None;
    }
    let source = Source::from_tokens(tokens.to_vec());
    fn eval(s: &Source, mut a: usize, mut b: usize) -> Option<(f64, String)> {
        while s.at(a) == "(" && s.close(a) == Some(b.saturating_sub(1)) {
            a += 1;
            b -= 1;
        }
        if let Some((yes, no, end)) = ternary(s, a, b) {
            return minimum(eval(s, yes, no - 1), eval(s, no, end));
        }
        if s.at(a) == "if" {
            let mut start = a + 1;
            if s.at(start) == "(" {
                start = s.close(start)? + 1;
            } else {
                while start < b && s.at(start) != "{" {
                    start += 1;
                }
            }
            if s.at(start) == "{" {
                let end = s.close(start)?;
                if s.at(end + 1) == "else" && s.at(end + 2) == "{" {
                    let last = s.close(end + 2)?;
                    return minimum(eval(s, start + 1, end), eval(s, end + 3, last));
                }
            } else {
                let mut j = start;
                while j < b && s.at(j) != "else" {
                    j += 1;
                }
                if j < b {
                    return minimum(eval(s, start, j), eval(s, j + 1, b));
                }
            }
        }
        let mut unit = String::new();
        if b >= a + 2 && s.at(b - 2) == "." && ["dp", "sp"].contains(&s.at(b - 1)) {
            unit = s.at(b - 1).to_string();
            b -= 2;
            while s.at(a) == "(" && s.close(a) == Some(b.saturating_sub(1)) {
                a += 1;
                b -= 1;
            }
        }
        let text = s.text(a, b);
        number(&text).map(|n| (n, unit))
    }
    eval(&source, 0, source.tokens.len())
}
fn minimum(a: Option<(f64, String)>, b: Option<(f64, String)>) -> Option<(f64, String)> {
    match (a, b) {
        (Some(a), Some(b)) if a.1 == b.1 => Some(if a.0 < b.0 { a } else { b }),
        (Some(a), None) | (None, Some(a)) => Some(a),
        _ => None,
    }
}
/// Returns the true branch, false branch, and end, ignoring a ternary's condition.
pub fn ternary(s: &Source, a: usize, b: usize) -> Option<(usize, usize, usize)> {
    let mut i = a;
    let mut question = None;
    let mut depth = 0;
    while i < b {
        match s.at(i) {
            "?" if question.is_none() => {
                question = Some(i);
            }
            "?" => depth += 1,
            ":" if question.is_some() && depth == 0 => {
                return Some((question.unwrap() + 1, i + 1, b))
            }
            ":" if depth > 0 => depth -= 1,
            _ => {}
        }
        i = s.close(i).filter(|&j| j > i).map_or(i + 1, |j| j + 1);
    }
    None
}
pub fn text(s: &Source, a: usize, b: usize) -> String {
    if let Some((n, unit)) = numeric(s, a, b) {
        return format!(
            "{n}{}",
            if unit.is_empty() {
                unit
            } else {
                format!(".{unit}")
            }
        );
    }
    expand(s, a, b, 0).iter().map(|t| t.text.as_str()).collect()
}
