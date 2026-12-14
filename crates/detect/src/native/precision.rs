//! Shared guards for text scaling, click roles, and spoken names.
use super::{
    kotlin_semantics::modifier,
    lex::{Call, Source},
};

pub fn named_clickable(s: &Source, c: &Call) -> bool {
    s.calls()
        .iter()
        .filter(|p| p.start <= c.start && c.end <= p.end)
        .any(|p| {
            modifier(s, p).iter().any(|m| {
                s.at(m.start) == "clearAndSetSemantics"
                    || p.start == c.start
                        && ((["clickable", "combinedClickable"].contains(&s.at(m.start))
                            && s.named(m, "onClickLabel").is_some_and(|v| v != "null"))
                            || s.at(m.start) == "semantics"
                                && m.body(s).contains("contentDescription="))
            })
        })
}
/// Text belongs to its own clickable control, including text in local UI helpers.
/// Never borrow the name from an enclosing or sibling independent control.
pub fn merged_text_label(s: &Source, c: &Call) -> bool {
    fn text_in(s: &Source, a: usize, b: usize, depth: usize) -> bool {
        if depth > 6 {
            return false;
        }
        let mut i = a;
        while i < b {
            let Some(child) = s.call(i) else {
                i += 1;
                continue;
            };
            if ["Text", "BasicText"].contains(&s.at(i))
                && !s.named_range(&child, "text", "=").map_or_else(
                    || s.blank_literal(child.args.0, child.args.1),
                    |(a, b)| s.blank_literal(a, b),
                )
            {
                return true;
            }
            let separate = [
                "Button",
                "TextButton",
                "IconButton",
                "IconToggleButton",
                "FloatingActionButton",
            ]
            .contains(&s.at(i))
                || ["Surface", "Card"].contains(&s.at(i)) && s.named(&child, "onClick").is_some()
                || modifier(s, &child)
                    .iter()
                    .any(|m| ["clickable", "combinedClickable"].contains(&s.at(m.start)));
            if !separate {
                if child
                    .bodies
                    .iter()
                    .any(|&(a, b)| text_in(s, a, b, depth + 1))
                {
                    return true;
                }
                let defs: Vec<_> = s
                    .declarations()
                    .iter()
                    .filter(|d| d.kind == "fun" && d.name == s.at(i))
                    .collect();
                if defs.len() == 1 && text_in(s, defs[0].body.0, defs[0].body.1, depth + 1) {
                    return true;
                }
            }
            i = child.end;
        }
        false
    }
    c.bodies.iter().any(|&(a, b)| text_in(s, a, b, 0))
}

fn in_slot(s: &Source, child: &Call, parent: &Call, key: &str) -> bool {
    s.named_range(parent, key, "=")
        .is_some_and(|(a, b)| a <= child.start && child.end <= b)
}
pub fn standalone_text_action(s: &Source, c: &Call, click: &Call, mods: &[Call]) -> bool {
    if !["Text", "BasicText"].contains(&s.at(c.start)) {
        return false;
    }
    let calls = s.calls();
    if calls.iter().any(|p| {
        p.start < c.start
            && c.end <= p.end
            && [
                "LazyColumn",
                "LazyRow",
                "LazyVerticalGrid",
                "LazyHorizontalGrid",
                "items",
                "itemsIndexed",
                "item",
                "ListItem",
                "NavigationDrawerItem",
                "DropdownMenuItem",
            ]
            .contains(&s.at(p.start))
    }) {
        return false;
    }
    if calls.iter().any(|p| {
        ["confirmButton", "dismissButton"]
            .iter()
            .any(|key| in_slot(s, c, p, key))
    }) {
        return true;
    }
    if s.named(c, "textDecoration")
        .is_some_and(|v| v.contains("Underline"))
    {
        return true;
    }
    if mods
        .iter()
        .any(|m| s.at(m.start) == "semantics" && m.body(s).contains("link"))
    {
        return true;
    }
    if mods.iter().any(|m| {
        s.at(m.start) == "background"
            && !["Color.Transparent", "Color.Unspecified"]
                .iter()
                .any(|value| m.args(s).contains(value))
    }) {
        return true;
    }
    let a = click.body(s) + &click.args(s);
    // A self-inverting Bool drives an expand/collapse action without guessing copy.
    let words: Vec<_> = (click.start..click.end).collect();
    if words
        .iter()
        .any(|&j| s.at(j + 1) == "=" && s.at(j + 2) == "!" && s.at(j + 3) == s.at(j))
    {
        return true;
    }
    a.contains(".toggle()")
}
fn metrics_calls(s: &Source) -> Vec<Call> {
    s.calls()
        .into_iter()
        .filter(|c| {
            if !["scaledValue", "scaledFont"].contains(&s.at(c.start))
                || c.start < 2
                || s.at(c.start - 1) != "."
            {
                return false;
            }
            let receiver = c.start - 2;
            if s.at(receiver) == ")" {
                return s
                    .close(receiver)
                    .is_some_and(|open| open > 0 && s.at(open - 1) == "UIFontMetrics");
            }
            if s.at(receiver) == "default"
                && receiver >= 2
                && s.at(receiver - 1) == "."
                && s.at(receiver - 2) == "UIFontMetrics"
            {
                return true;
            }
            super::values::lookup(s, s.at(receiver), receiver)
                .is_some_and(|b| s.at(b.value.0) == "UIFontMetrics")
        })
        .collect()
}
fn reference<'a>(s: &'a Source, mut a: usize, mut b: usize) -> Option<&'a super::values::Binding> {
    while s.at(a) == "(" && s.close(a) == Some(b.saturating_sub(1)) {
        a += 1;
        b -= 1;
    }
    if b == a + 1 {
        return super::values::lookup(s, s.at(a), a);
    }
    if b == a + 3 && s.at(a + 1) == "." {
        if ["self", "Self"].contains(&s.at(a)) {
            return super::values::lookup(s, s.at(a + 2), a);
        }
        let d = s.declarations().iter().find(|d| {
            d.name == s.at(a) && ["struct", "class", "enum", "object"].contains(&d.kind.as_str())
        })?;
        return s
            .bindings()
            .iter()
            .find(|binding| binding.name == s.at(a + 2) && binding.scope == d.body);
    }
    None
}
fn metrics_result_start(s: &Source, c: &Call) -> usize {
    let receiver = c.start - 2;
    let start = if s.at(receiver) == ")" {
        s.close(receiver).unwrap() - 1
    } else if s.at(receiver) == "default" && receiver >= 2 && s.at(receiver - 2) == "UIFontMetrics"
    {
        receiver - 2
    } else {
        receiver
    };
    if start >= 2 && s.at(start - 1) == "." && ["UIKit", "self", "Self"].contains(&s.at(start - 2))
    {
        start - 2
    } else {
        start
    }
}
pub fn scaled_bindings(s: &Source) -> Vec<usize> {
    let calls = metrics_calls(s);
    let mut scaled: Vec<_> = s
        .bindings()
        .iter()
        .filter(|binding| {
            calls
                .iter()
                .any(|c| binding.value == (metrics_result_start(s, c), c.end))
        })
        .map(|binding| binding.declaration)
        .collect();
    // Aliases of the returned result stay scaled; aliases of its input do not.
    for _ in 0..8 {
        let mut changed = false;
        for binding in s.bindings() {
            if !scaled.contains(&binding.declaration)
                && reference(s, binding.value.0, binding.value.1)
                    .is_some_and(|value| scaled.contains(&value.declaration))
            {
                scaled.push(binding.declaration);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    scaled
}
fn only_scaled_uses(
    s: &Source,
    binding: &super::values::Binding,
    metrics: &[Call],
    seen: &[usize],
) -> bool {
    if seen.len() >= 8 || seen.contains(&binding.declaration) {
        return false;
    }
    let mut seen = seen.to_vec();
    seen.push(binding.declaration);
    let mut uses = 0;
    for i in 0..s.tokens.len() {
        if s.at(i) != binding.name
            || i == binding.declaration + 1
            || binding.value.0 <= i && i < binding.value.1
            || [":", "="].contains(&s.at(i + 1))
        {
            continue;
        }
        let start = if i >= 2 && s.at(i - 1) == "." {
            i - 2
        } else {
            i
        };
        if !reference(s, start, i + 1).is_some_and(|value| value.declaration == binding.declaration)
        {
            continue;
        }
        uses += 1;
        if metrics.iter().any(|c| {
            s.named_range(c, "for", ":")
                .is_some_and(|(a, b)| a <= start && i < b)
        }) {
            continue;
        }
        let alias = s.bindings().iter().find(|alias| {
            alias.value.0 <= start
                && i < alias.value.1
                && reference(s, alias.value.0, alias.value.1)
                    .is_some_and(|value| value.declaration == binding.declaration)
        });
        if alias.is_none_or(|alias| !only_scaled_uses(s, alias, metrics, &seen)) {
            return false;
        }
    }
    uses > 0
}
pub fn font_scaled(s: &Source, a: usize, b: usize) -> bool {
    let ids = s.scaled_bindings();
    if reference(s, a, b).is_some_and(|binding| ids.contains(&binding.declaration)) {
        return true;
    }
    let metrics = metrics_calls(s);
    if metrics.is_empty() {
        return false;
    }
    // A font constructed directly in a metrics input is consumed only there.
    if metrics.iter().any(|c| {
        s.named_range(c, "for", ":")
            .is_some_and(|(x, y)| x <= a && b <= y)
    }) {
        return true;
    }
    // A stored font is exempt only if every use (including aliases) scales it.
    s.bindings().iter().any(|binding| {
        binding.value.0 <= a && b <= binding.value.1 && only_scaled_uses(s, binding, &metrics, &[])
    })
}
