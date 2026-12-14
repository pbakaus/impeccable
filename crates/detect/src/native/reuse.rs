//! Instantiate local UI helpers with bounded literal substitution.
//! Findings caused by a reusable declaration are attributed to its use.
use super::{
    context::Declaration,
    lex::{Call, Source, Token},
    Report,
};
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Builder,
    Modifier,
    ButtonStyle,
    LabelStyle,
}
#[derive(Clone)]
pub struct Helper {
    decl: Declaration,
    body: (usize, usize),
    kind: Kind,
}
fn annotation(s: &Source, d: &Declaration, name: &str) -> bool {
    let start = (0..d.start)
        .rev()
        .find(|&j| ["}", ";", "{"].contains(&s.at(j)))
        .map_or(0, |j| j + 1);
    s.text(start, d.start).contains(name)
}
pub fn helpers(s: &Source) -> Vec<Helper> {
    let declarations = s.declarations();
    let mut out = vec![];
    for d in declarations
        .iter()
        .filter(|d| ["struct", "class"].contains(&d.kind.as_str()))
    {
        let header = s.text(d.start, d.header_end);
        let kind = if header.contains("ViewModifier") {
            Kind::Modifier
        } else if header.contains("ButtonStyle") {
            Kind::ButtonStyle
        } else if header.contains("LabelStyle") {
            Kind::LabelStyle
        } else if header.contains(":View") || header.contains(",View") {
            Kind::Builder
        } else {
            continue;
        };
        if let Some(method) = declarations.iter().find(|m| {
            ["body", "makeBody"].contains(&m.name.as_str())
                && d.body.0 <= m.start
                && m.body.1 < d.body.1
        }) {
            out.push(Helper {
                decl: d.clone(),
                body: method.body,
                kind,
            });
        }
    }
    for d in declarations
        .iter()
        .filter(|d| ["func", "fun", "var"].contains(&d.kind.as_str()))
    {
        if out.iter().any(|h| {
            h.kind != Kind::Builder && h.decl.body.0 <= d.start && d.body.1 < h.decl.body.1
        }) {
            continue;
        }
        if d.name == "body" {
            continue;
        }
        let header = s.text(d.start, d.header_end);
        if annotation(s, d, "ViewBuilder")
            || annotation(s, d, "Composable")
            || header.contains("someView")
        {
            out.push(Helper {
                decl: d.clone(),
                body: d.body,
                kind: Kind::Builder,
            });
        }
    }
    out
}
fn inside(h: &Helper, c: &Call) -> bool {
    h.decl.start <= c.start && c.start <= h.decl.body.1
}
fn params(s: &Source, h: &Helper) -> Vec<(String, String, Option<(usize, usize)>)> {
    let mut out = vec![];
    if let Some((a, b)) = h.decl.params {
        let mut i = a;
        while i < b {
            let start = i;
            while i < b && s.at(i) != ":" {
                i += 1;
            }
            if i >= b {
                break;
            }
            let name = s.at(i - 1).to_string();
            let label = s.at(start).to_string();
            let mut default = None;
            while i < b && s.at(i) != "," {
                if s.at(i) == "=" {
                    let begin = i + 1;
                    i = begin;
                    while i < b && s.at(i) != "," {
                        i = s.close(i).filter(|&j| j > i).map_or(i + 1, |j| j + 1);
                    }
                    default = Some((begin, i));
                    break;
                }
                i = s.close(i).filter(|&j| j > i).map_or(i + 1, |j| j + 1);
            }
            out.push((label, name, default));
            i += 1;
        }
    } else {
        // Memberwise initializers of local Swift style/modifier types.
        for i in h.decl.body.0..h.decl.body.1 {
            if ["let", "var"].contains(&s.at(i)) && s.at(i + 2) == ":" {
                // Stored properties, not nested method-local variables.
                let nested = s.declarations().iter().any(|d| {
                    h.decl.start < d.start
                        && d.start < i
                        && i < d.body.1
                        && d.body.1 < h.decl.body.1
                });
                if !nested {
                    out.push((s.at(i + 1).into(), s.at(i + 1).into(), None));
                }
            }
        }
    }
    out
}
fn substitutions(s: &Source, h: &Helper, c: &Call) -> Vec<(String, Vec<Token>)> {
    let mut out = vec![];
    let separator = if s.text(0, s.tokens.len()).contains("importSwiftUI") {
        ":"
    } else {
        "="
    };
    let mut positional = vec![];
    let mut i = c.args.0;
    while i < c.args.1 {
        let start = i;
        while i < c.args.1 && s.at(i) != "," {
            i = s.close(i).filter(|&j| j > i).map_or(i + 1, |j| j + 1);
        }
        if ![":", "="].contains(&s.at(start + 1)) {
            positional.push((start, i));
        }
        i += 1;
    }
    let mut next = 0;
    for (label, name, default) in params(s, h) {
        let range = s
            .named_range(c, &label, separator)
            .or_else(|| {
                let value = positional.get(next).copied();
                if value.is_some() {
                    next += 1;
                }
                value
            })
            .or(default);
        if let Some((a, b)) = range {
            out.push((name, super::values::expand(s, a, b, 0)));
        }
    }
    out
}
fn owner(s: &Source, c: &Call) -> Option<Call> {
    s.calls()
        .into_iter()
        .filter(|p| {
            p.start < c.start
                && s.chain(p)
                    .iter()
                    .any(|m| m.start <= c.start && c.end <= m.end)
        })
        .min_by_key(|p| c.end - p.start)
}
fn host(
    s: &Source,
    c: &Call,
    kind: Kind,
    icon: bool,
    caller: &str,
    caller_icon: bool,
) -> Vec<Token> {
    let name = owner(s, c)
        .map(|p| s.at(p.start).to_string())
        .unwrap_or_default();
    let name = if caller.is_empty() {
        name
    } else {
        caller.to_string()
    };
    let icon = icon
        || caller_icon
        || name == "Image"
        || owner(s, c).is_some_and(|p| {
            s.chain(&p)
                .iter()
                .any(|m| s.at(m.start) == "labelStyle" && m.args(s) == ".iconOnly")
        });
    let button = kind == Kind::ButtonStyle
        || ["Button", "Link", "NavigationLink", "Toggle", "Menu"].contains(&name.as_str());
    let source = if button && icon {
        r#"Button {} label: { Image(systemName: "symbol") }"#
    } else if button {
        r#"Button("Action") {}"#
    } else if icon {
        r#"Image(systemName: "symbol")"#
    } else {
        r#"Text("Content")"#
    };
    Source::new(source).tokens
}
fn instance(s: &Source, h: &Helper, c: &Call, caller: &str, caller_icon: bool) -> Source {
    let replacements = substitutions(s, h, c);
    let mut body = vec![];
    let mut i = h.body.0;
    while i < h.body.1 {
        if s.at(i) == "return" {
            i += 1;
            continue;
        }
        let field = if ["self", "configuration"].contains(&s.at(i)) && s.at(i + 1) == "." {
            Some(i + 2)
        } else {
            None
        };
        if (h.kind == Kind::Modifier && s.at(i) == "content")
            || (matches!(h.kind, Kind::ButtonStyle | Kind::LabelStyle)
                && s.at(i) == "configuration"
                && s.at(i + 1) == "."
                && ["label", "title", "icon"].contains(&s.at(i + 2)))
            || (h.kind == Kind::Builder
                && s.at(i) == "self"
                && s.at(i + 1) == "."
                && s.at(i + 3) == "(")
        {
            let mut receiver = host(
                s,
                c,
                h.kind,
                field.is_some_and(|j| s.at(j) == "icon"),
                caller,
                caller_icon,
            );
            for token in &mut receiver {
                token.line = s.tokens[i].line;
            }
            body.extend(receiver);
            i += if s.at(i) == "configuration" { 3 } else { 1 };
            continue;
        }
        let key = field.unwrap_or(i);
        if let Some((_, tokens)) = replacements.iter().find(|(name, _)| name == s.at(key)) {
            // Replace a value, never a named argument's key.
            let shadowed = field.is_none()
                && super::values::lookup(s, s.at(key), key).is_some_and(|binding| {
                    binding.declaration >= h.body.0 && binding.declaration < key
                });
            if !shadowed
                && ![":", "="].contains(&s.at(key + 1))
                && !(s.at(key + 1) == "(" && key > 0 && s.at(key - 1) == ".")
            {
                body.extend(tokens.iter().cloned());
                i = key + 1;
                continue;
            }
        }
        let end = if i + 2 < h.body.1 && s.at(i + 1) == "." {
            i + 3
        } else {
            i + 1
        };
        body.extend(super::values::expand(s, i, end, 0));
        i = end;
    }
    let prefix = if s.text(0, s.tokens.len()).contains("importSwiftUI") {
        "import SwiftUI\n"
    } else {
        "import androidx.compose.runtime.Composable\n"
    };
    let mut tokens = Source::new(prefix).tokens;
    tokens.extend(body);
    Source::from_tokens(tokens)
}
fn uses(s: &Source, defs: &[Helper]) -> Vec<Call> {
    let mut calls = s.calls();
    for i in 0..s.tokens.len() {
        if defs
            .iter()
            .any(|h| h.decl.kind == "var" && h.decl.name == s.at(i))
            && s.at(i + 1) != "("
            && ![":", "="].contains(&s.at(i + 1))
            && !(i > 0 && ["var", "let"].contains(&s.at(i - 1)))
        {
            calls.push(Call {
                start: i,
                args: (i + 1, i + 1),
                end: i + 1,
                bodies: vec![],
            });
        }
    }
    calls
}
fn select<'a>(s: &Source, defs: &'a [Helper], c: &Call) -> Option<&'a Helper> {
    // A framework-qualified constructor cannot be a local helper of that name.
    if c.start >= 2 && s.at(c.start - 1) == "." && ["SwiftUI", "UIKit"].contains(&s.at(c.start - 2))
    {
        return None;
    }
    let mut candidates: Vec<_> = defs
        .iter()
        .filter(|h| h.decl.name == s.at(c.start))
        .collect();
    if candidates.len() == 1 {
        return candidates.pop();
    }
    let local: Vec<_> = candidates
        .into_iter()
        .filter(|h| {
            s.declarations().iter().any(|owner| {
                owner.start < h.decl.start
                    && h.decl.body.1 < owner.body.1
                    && owner.body.0 <= c.start
                    && c.start < owner.body.1
            })
        })
        .collect();
    if local.len() == 1 {
        Some(local[0])
    } else {
        None
    }
}
pub fn suppressed(s: &Source, helpers: &[Helper]) -> Vec<(usize, usize)> {
    let calls = uses(s, helpers);
    helpers
        .iter()
        .filter(|h| {
            calls.iter().any(|c| {
                !inside(h, c)
                    && select(s, helpers, c).is_some_and(|found| found.decl.start == h.decl.start)
            })
        })
        .map(|h| (h.decl.body.0, h.decl.body.1))
        .collect()
}
fn dependent(s: &Source, h: &Helper, line: usize, id: &str) -> bool {
    let names: Vec<_> = params(s, h).into_iter().map(|(_, name, _)| name).collect();
    if names.is_empty() {
        return false;
    }
    let eligible: &[&str] = match id {
        "ios-fixed-font-size" | "ios-tiny-text" => &[
            "font",
            "system",
            "custom",
            "UIFont",
            "systemFont",
            "boldSystemFont",
            "monospacedSystemFont",
        ],
        "android-tiny-text" => &["Text", "BasicText", "TextStyle", "SpanStyle"],
        "android-small-touch-target" => &["size", "requiredSize", "width", "height"],
        _ => return false,
    };
    let call = s
        .calls()
        .into_iter()
        .filter(|c| {
            h.body.0 <= c.start
                && c.end <= h.body.1
                && s.tokens[c.start].line <= line
                && line <= s.tokens[c.end - 1].line
                && eligible.contains(&s.at(c.start))
        })
        .min_by_key(|c| c.end - c.start);
    if let Some(c) = call {
        let keys = if id.contains("font") || id.contains("tiny-text") {
            vec!["size", "ofSize", "fontSize"]
        } else {
            vec!["width", "height"]
        };
        for key in keys {
            for separator in [":", "="] {
                if let Some((a, b)) = s.named_range(&c, key, separator) {
                    return (a..b).any(|j| names.iter().any(|name| name == s.at(j)));
                }
            }
        }
        return (c.args.0..c.args.1).any(|j| names.iter().any(|name| name == s.at(j)));
    }
    false
}
pub fn propagated(id: &str) -> bool {
    [
        "ios-fixed-font-size",
        "ios-tiny-text",
        "android-tiny-text",
        "android-small-touch-target",
    ]
    .contains(&id)
}
pub fn scan(s: &Source, path: &str, report: &mut Report) {
    let defs = helpers(s);
    expand_uses(s, s, &defs, path, report, &[], 0, None);
}
fn expand_uses(
    original: &Source,
    current: &Source,
    defs: &[Helper],
    path: &str,
    report: &mut Report,
    stack: &[String],
    depth: usize,
    anchor: Option<usize>,
) {
    if depth >= 4 {
        return;
    }
    let hidden = if depth == 0 {
        suppressed(current, defs)
    } else {
        vec![]
    };
    for c in uses(current, defs) {
        let Some(h) = select(current, defs, &c) else {
            continue;
        };
        if stack.contains(&h.decl.name) {
            continue;
        }
        if depth == 0
            && (defs
                .iter()
                .any(|h| h.decl.start <= c.start && c.start < h.decl.header_end)
                || hidden.iter().any(|&(a, b)| a <= c.start && c.start < b))
        {
            continue;
        }
        // Transfer argument tokens into a source sharing the declaration context.
        let mut combined = original.tokens.clone();
        let offset = combined.len();
        combined.extend(super::values::expand(current, c.start, c.end, 0));
        let combined = Source::from_tokens(combined);
        let call = combined.call(offset).unwrap_or(Call {
            start: offset,
            args: (offset + 1, offset + 1),
            end: offset + 1,
            bodies: vec![],
        });
        let parent = owner(current, &c);
        let caller = parent.as_ref().map(|p| current.at(p.start)).unwrap_or("");
        let caller_icon = parent.as_ref().is_some_and(|p| {
            super::swift_receivers::image_label(current, p).is_some()
                || current
                    .chain(p)
                    .iter()
                    .any(|m| current.at(m.start) == "labelStyle" && m.args(current) == ".iconOnly")
        });
        let rendered = instance(&combined, h, &call, caller, caller_icon);
        let root_anchor = anchor.unwrap_or(c.start);
        let mut local = Report {
            findings: vec![],
            path: path.into(),
            suppressed: vec![],
            rasterized: vec![],
        };
        if path.to_ascii_lowercase().ends_with(".swift") {
            super::swift::scan(&rendered, &mut local);
        } else {
            super::kotlin::scan(&rendered, path, &mut local);
        }
        for f in local.findings {
            if propagated(&f.antipattern) {
                let token = if dependent(original, h, f.line as usize, &f.antipattern) {
                    root_anchor
                } else {
                    original
                        .tokens
                        .iter()
                        .position(|t| t.line == f.line as usize)
                        .unwrap_or(root_anchor)
                };
                report.add(&f.antipattern, original, token);
            }
        }
        let mut stack = stack.to_vec();
        stack.push(h.decl.name.clone());
        expand_uses(
            original,
            &rendered,
            defs,
            path,
            report,
            &stack,
            depth + 1,
            Some(root_anchor),
        );
    }
}
