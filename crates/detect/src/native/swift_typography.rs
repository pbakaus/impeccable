//! Fixed fonts and tiny type, attributed to modifiers or reusable font definitions.
use super::{
    lex::{Call, Source},
    swift_receivers as receivers, Report,
};
fn font_type(s: &Source, c: &Call) -> &'static str {
    for binding in s
        .bindings()
        .iter()
        .filter(|b| b.value.0 <= c.start && c.end <= b.value.1)
    {
        let i = binding.declaration;
        if s.at(i + 2) == ":" {
            let mut at = i + 3;
            if ["SwiftUI", "UIKit"].contains(&s.at(at)) && s.at(at + 1) == "." {
                at += 2;
            }
            match s.at(at) {
                "Font" => return "Font",
                "UIFont" => return "UIFont",
                _ => {}
            }
        }
    }
    let mut defs: Vec<_> = s
        .declarations()
        .iter()
        .filter(|d| d.body.0 <= c.start && c.end <= d.body.1)
        .collect();
    defs.sort_by_key(|d| d.body.1 - d.body.0);
    for d in &defs {
        let start = if d.kind == "var" && s.at(d.start + 2) == ":" {
            Some(d.start + 3)
        } else if ["func", "fun"].contains(&d.kind.as_str()) {
            d.params.and_then(|(_, end)| {
                (end..d.header_end)
                    .find(|&i| s.at(i) == "-" && s.at(i + 1) == ">")
                    .map(|i| i + 2)
            })
        } else {
            None
        };
        if let Some(mut i) = start {
            if ["SwiftUI", "UIKit"].contains(&s.at(i)) && s.at(i + 1) == "." {
                i += 2;
            }
            match s.at(i) {
                "Font" => return "Font",
                "UIFont" => return "UIFont",
                _ => {}
            }
        }
    }
    for d in defs {
        if d.kind == "extension" {
            match d.name.as_str() {
                "Font" => return "Font",
                "UIFont" => return "UIFont",
                _ => {}
            }
        }
    }
    ""
}
fn only_icons(s: &Source, c: &Call, owners: &[(Call, Call)]) -> bool {
    let binding = s
        .bindings()
        .iter()
        .find(|b| b.value.0 <= c.start && c.end <= b.value.1);
    let Some(binding) = binding else {
        return false;
    };
    let refs: Vec<_> = (0..s.tokens.len())
        .filter(|&i| {
            s.at(i) == binding.name
                && i != binding.declaration + 1
                && !(binding.value.0 <= i && i < binding.value.1)
                && super::values::lookup(s, s.at(i), i)
                    .is_some_and(|b| b.declaration == binding.declaration)
        })
        .collect();
    !refs.is_empty()
        && refs.iter().all(|&i| {
            owners.iter().any(|(owner, font)| {
                font.args.0 <= i && i < font.args.1 && receivers::icon(s, owner, 0)
            })
        })
}
pub fn scan(s: &Source, report: &mut Report) {
    let expressions = receivers::expressions(s);
    let mut owners: Vec<(Call, Call)> = vec![];
    for owner in &expressions {
        for font in s
            .chain(owner)
            .into_iter()
            .filter(|m| s.at(m.start) == "font")
        {
            if let Some((old, _)) = owners.iter_mut().find(|(_, m)| m.start == font.start) {
                if owner.start < old.start {
                    *old = owner.clone();
                }
            } else {
                owners.push((owner.clone(), font));
            }
        }
    }
    for (owner, font) in &owners {
        if receivers::icon(s, owner, 0) {
            continue;
        }
        if let Some((n, anchor)) = super::fonts::size(s, font) {
            let scaled = super::fonts::source(s, font)
                .is_some_and(|(_, _, a, b)| super::precision::font_scaled(s, a, b));
            if !scaled {
                report.add("ios-fixed-font-size", s, anchor);
                if n < 11. {
                    report.add("ios-tiny-text", s, anchor);
                }
            }
        }
    }
    for c in s.calls() {
        let Some(key) = super::fonts::typed_size_key(s, &c, font_type(s, &c)) else {
            continue;
        };
        let Some((a, b)) = s.named_range(&c, key, ":") else {
            continue;
        };
        let Some((n, _)) = super::values::numeric(s, a, b) else {
            continue;
        };
        if owners
            .iter()
            .any(|(_, font)| font.args.0 <= c.start && c.end <= font.args.1)
            || expressions.iter().any(|p| {
                p.start < c.start
                    && receivers::icon(s, p, 0)
                    && s.chain(p)
                        .iter()
                        .any(|m| m.args.0 <= c.start && c.end <= m.args.1)
            })
            || only_icons(s, &c, &owners)
            || super::fonts::metrics_read(s, &c)
            || super::fonts::only_metrics_uses(s, &c)
            // One-point UIKit templates can select a font family without drawing text.
            || (key == "ofSize" || s.at(c.start) == "UIFont") && n <= 1.
            || super::precision::font_scaled(s, a, b)
        {
            continue;
        }
        let anchor = s.anchor(&c, key, ":");
        report.add("ios-fixed-font-size", s, anchor);
        if n < 11. {
            report.add("ios-tiny-text", s, anchor);
        }
    }
}
