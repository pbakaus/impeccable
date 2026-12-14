//! Lexical declaration and platform context shared by the native analyses.
use super::lex::Source;

#[derive(Clone, Debug)]
pub struct Declaration {
    pub name: String,
    pub kind: String,
    pub start: usize,
    pub header_end: usize,
    pub body: (usize, usize),
    pub params: Option<(usize, usize)>,
}
pub fn declarations(s: &Source) -> Vec<Declaration> {
    let mut out = vec![];
    for i in 0..s.tokens.len() {
        if ![
            "struct",
            "class",
            "enum",
            "object",
            "extension",
            "func",
            "fun",
            "var",
        ]
        .contains(&s.at(i))
        {
            continue;
        }
        let kind = s.at(i).to_string();
        let mut name = s.at(i + 1).to_string();
        if name.is_empty() {
            continue;
        }
        let mut j = i + 2;
        let mut params = None;
        while j < s.tokens.len() {
            if s.at(j) == "(" {
                if params.is_none() {
                    if ["fun", "func"].contains(&kind.as_str())
                        && s.at(j - 1)
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_alphabetic())
                    {
                        name = s.at(j - 1).to_string();
                    }
                    params = s.close(j).map(|end| (j + 1, end));
                }
                j = s.close(j).map_or(j + 1, |end| end + 1);
            } else if s.at(j) == "{" {
                if let Some(end) = s.close(j) {
                    out.push(Declaration {
                        name,
                        kind,
                        start: i,
                        header_end: j,
                        body: (j + 1, end),
                        params,
                    });
                }
                break;
            } else if s.at(j) == "=" && kind == "fun" {
                let a = j + 1;
                let mut end = a;
                while end < s.tokens.len() && ![";", "}"].contains(&s.at(end)) {
                    if end > a && s.tokens[end].line > s.tokens[end - 1].line && s.at(end) != "." {
                        break;
                    }
                    end = s.close(end).filter(|&k| k > end).map_or(end + 1, |k| k + 1);
                }
                out.push(Declaration {
                    name,
                    kind,
                    start: i,
                    header_end: j,
                    body: (a, end),
                    params,
                });
                break;
            } else if ["=", ";", "}", "func", "fun", "struct", "var", "let", "val"]
                .contains(&s.at(j))
            {
                break;
            } else {
                j += 1;
            }
        }
    }
    out
}
/// Preserve byte offsets and newlines while excluding known non-iOS branches.
pub fn ios_source(source: &str) -> String {
    let parsed = Source::new(source);
    let directive_lines: std::collections::HashSet<usize> = parsed
        .tokens
        .iter()
        .enumerate()
        .filter(|(i, t)| {
            t.text == "#" && ["if", "else", "elseif", "endif"].contains(&parsed.at(i + 1))
        })
        .map(|(_, t)| t.line)
        .collect();
    let mut out = String::with_capacity(source.len());
    let mut stack: Vec<(bool, Option<bool>)> = vec![];
    let mut active = true;
    for (index, line) in source.split_inclusive('\n').enumerate() {
        if !directive_lines.contains(&(index + 1)) {
            out.push_str(&if active {
                line.to_string()
            } else {
                blank(line)
            });
            continue;
        }
        let trim = line.trim_start();
        if let Some(condition) = trim.strip_prefix("#if ") {
            let value = condition_value(condition.trim());
            stack.push((active, value));
            active = active && value != Some(false);
            out.push_str(&blank(line));
        } else if trim.starts_with("#else") || trim.starts_with("#elseif") {
            if let Some((parent, previous)) = stack.last_mut() {
                if let Some(condition) = trim.strip_prefix("#elseif ") {
                    let next = condition_value(condition.trim());
                    active = *parent && *previous != Some(true) && next != Some(false);
                    *previous = match (*previous, next) {
                        (Some(true), _) | (_, Some(true)) => Some(true),
                        (Some(false), Some(false)) => Some(false),
                        _ => None,
                    };
                } else {
                    active = *parent && *previous != Some(true);
                }
            }
            out.push_str(&blank(line));
        } else if trim.starts_with("#endif") {
            if let Some((parent, _)) = stack.pop() {
                active = parent;
            }
            out.push_str(&blank(line));
        } else if active {
            out.push_str(line);
        } else {
            out.push_str(&blank(line));
        }
    }
    out
}
fn blank(s: &str) -> String {
    s.bytes()
        .map(|b| if b == b'\n' { '\n' } else { ' ' })
        .collect()
}
fn condition_value(input: &str) -> Option<bool> {
    // Comments in compiler directives do not change their condition.
    let parsed = Source::new(input);
    evaluate_condition(&parsed.text(0, parsed.tokens.len()))
}
fn evaluate_condition(mut s: &str) -> Option<bool> {
    while s.starts_with('(') && s.ends_with(')') {
        let mut depth = 0;
        let wraps = s.bytes().enumerate().all(|(i, b)| {
            if b == b'(' {
                depth += 1;
            } else if b == b')' {
                depth -= 1;
            }
            depth > 0 || i + 1 == s.len()
        });
        if !wraps {
            break;
        }
        s = &s[1..s.len() - 1];
    }
    for operator in ["||", "&&"] {
        let mut depth = 0;
        for (i, b) in s.bytes().enumerate() {
            if b == b'(' {
                depth += 1;
            } else if b == b')' {
                depth -= 1;
            }
            if depth == 0 && s.is_char_boundary(i) && s[i..].starts_with(operator) {
                let a = evaluate_condition(&s[..i]);
                let b = evaluate_condition(&s[i + 2..]);
                return if operator == "||" {
                    match (a, b) {
                        (Some(true), _) | (_, Some(true)) => Some(true),
                        (Some(false), Some(false)) => Some(false),
                        _ => None,
                    }
                } else {
                    match (a, b) {
                        (Some(false), _) | (_, Some(false)) => Some(false),
                        (Some(true), Some(true)) => Some(true),
                        _ => None,
                    }
                };
            }
        }
    }
    if let Some(rest) = s.strip_prefix('!') {
        return evaluate_condition(rest).map(|v| !v);
    }
    match s {
        "os(iOS)" => Some(true),
        "os(tvOS)"
        | "os(watchOS)"
        | "os(macOS)"
        | "os(visionOS)"
        | "targetEnvironment(macCatalyst)"
        | "DEBUG" => Some(false),
        _ => None,
    }
}
