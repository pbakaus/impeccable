//! The fixed-size font rule is limited to Apple's explicitly fixed-size factories.
use super::lex::{Call, Source};

pub fn size_key(s: &Source, c: &Call, implicit_font: bool) -> Option<&'static str> {
    typed_size_key(s, c, if implicit_font { "Font" } else { "" })
}
pub fn typed_size_key(s: &Source, c: &Call, font_type: &str) -> Option<&'static str> {
    let name = s.at(c.start);
    let owner = if c.start >= 2 && s.at(c.start - 1) == "." {
        s.at(c.start - 2)
    } else {
        ""
    };
    let owner = if c.start > 0
        && s.at(c.start - 1) == "."
        && (owner.is_empty()
            || owner == "return"
            || !owner.chars().next().is_some_and(|c| c.is_alphanumeric()))
    {
        font_type
    } else {
        owner
    };
    let key = match (owner, name) {
        ("Font", "system" | "custom") => Some("size"),
        ("UIFont", "systemFont" | "boldSystemFont" | "monospacedSystemFont") => Some("ofSize"),
        ("", "UIFont") if s.named_range(c, "name", ":").is_some() => Some("size"),
        ("UIFont", "init") if s.named_range(c, "name", ":").is_some() => Some("size"),
        _ => None,
    }?;
    let key = if name == "custom" {
        s.named_range(c, "fixedSize", ":")?;
        "fixedSize"
    } else {
        key
    };
    let platform_owner = if owner == "UIFont" || name == "UIFont" {
        "UIFont"
    } else {
        "Font"
    };
    let explicit_module = c.start >= 4
        && s.at(c.start - 3) == "."
        && ["SwiftUI", "UIKit"].contains(&s.at(c.start - 4));
    if !explicit_module
        && s.declarations().iter().any(|d| {
            d.name == platform_owner
                && ["struct", "class", "enum", "object"].contains(&d.kind.as_str())
        })
    {
        return None;
    }
    if !owner.is_empty() && c.start >= 4 && s.at(c.start - 3) == "." {
        let module = if owner == "UIFont" {
            "UIKit"
        } else {
            "SwiftUI"
        };
        if s.at(c.start - 4) != module {
            return None;
        }
    }
    let labels: &[&str] = match name {
        "system" => &["size", "weight", "design"],
        "custom" => &["fixedSize"],
        "systemFont" => &["ofSize", "weight", "width"],
        "monospacedSystemFont" => &["ofSize", "weight"],
        "boldSystemFont" => &["ofSize"],
        "UIFont" | "init" => &["name", "size"],
        _ => return None,
    };
    let mut i = c.args.0;
    while i < c.args.1 {
        if s.at(i + 1) == ":" && !labels.contains(&s.at(i)) {
            return None;
        }
        while i < c.args.1 && s.at(i) != "," {
            i = s
                .close(i)
                .filter(|&end| end > i)
                .map_or(i + 1, |end| end + 1);
        }
        i += 1;
    }
    Some(key)
}
pub fn metrics_read(s: &Source, c: &Call) -> bool {
    let mut end = s.chain(c).last().map_or(c.end, |m| m.end);
    // Font(UIFont(...)).pointSize is also a metrics read, not rendered text.
    while s.at(end) == ")"
        && s.close(end)
            .is_some_and(|open| open > 0 && s.at(open - 1) == "Font")
    {
        let open = s.close(end).unwrap();
        if let Some(parent) = s.call(open - 1) {
            end = s.chain(&parent).last().map_or(parent.end, |m| m.end);
        } else {
            break;
        }
    }
    if s.at(end) == "?" || s.at(end) == "!" {
        end += 1;
    }
    s.at(end) == "."
        && [
            "lineHeight",
            "familyName",
            "pointSize",
            "fontName",
            "fontDescriptor",
            "ascender",
            "descender",
            "capHeight",
            "xHeight",
            "leading",
        ]
        .contains(&s.at(end + 1))
}
pub fn only_metrics_uses(s: &Source, c: &Call) -> bool {
    let Some(binding) = s
        .bindings()
        .iter()
        .find(|binding| binding.value.0 <= c.start && c.end <= binding.value.1)
    else {
        return false;
    };
    let mut count = 0;
    for i in 0..s.tokens.len() {
        if s.at(i) != binding.name
            || i == binding.declaration + 1
            || (binding.value.0 <= i && i < binding.value.1)
        {
            continue;
        }
        if !super::values::lookup(s, s.at(i), i)
            .is_some_and(|found| found.declaration == binding.declaration)
        {
            continue;
        }
        count += 1;
        let mut j = i + 1;
        if ["?", "!"].contains(&s.at(j)) {
            j += 1;
        }
        if s.at(j) != "."
            || ![
                "lineHeight",
                "familyName",
                "pointSize",
                "fontName",
                "fontDescriptor",
                "ascender",
                "descender",
                "capHeight",
                "xHeight",
                "leading",
            ]
            .contains(&s.at(j + 1))
        {
            return false;
        }
    }
    count > 0
}
fn expression(s: &Source, mut a: usize, b: usize, implicit: bool) -> Option<Call> {
    if ["SwiftUI", "UIKit"].contains(&s.at(a)) && s.at(a + 1) == "." {
        a += 2;
    }
    let start = if s.at(a) == "." { a + 1 } else { a };
    let root = s.call(start).or_else(|| {
        if ["Font", "UIFont"].contains(&s.at(a)) && s.at(a + 1) == "." {
            s.call(a + 2)
        } else {
            None
        }
    })?;
    if s.at(root.start) == "Font" && root.args.0 < root.args.1 {
        return expression(s, root.args.0, root.args.1, false);
    }
    // A qualified factory begins at its type, not at an intervening helper.
    let root = if ["Font", "UIFont"].contains(&s.at(start)) && s.at(start + 1) == "." {
        s.call(start + 2)?
    } else {
        root
    };
    let implicit = implicit && s.at(a) == ".";
    size_key(s, &root, implicit)?;
    if root.end > b || metrics_read(s, &root) {
        return None;
    }
    Some(root)
}
pub fn source(s: &Source, font: &Call) -> Option<(Call, &'static str, usize, usize)> {
    // font(size:...) is an app-defined view helper, not a Font expression.
    let root = expression(s, font.args.0, font.args.1, true)?;
    let key = size_key(s, &root, true)?;
    let (a, b) = s.named_range(&root, key, ":")?;
    Some((root, key, a, b))
}
pub fn size(s: &Source, font: &Call) -> Option<(f64, usize)> {
    let (root, key, a, b) = source(s, font)?;
    let (n, _) = super::values::numeric(s, a, b)?;
    Some((n, s.anchor(&root, key, ":")))
}
