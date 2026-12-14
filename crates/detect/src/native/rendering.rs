//! Views used exclusively in a local rasterization pipeline are not live text.
use super::lex::{Call, Source};

pub fn font_rule(id: &str) -> bool {
    ["ios-fixed-font-size", "ios-tiny-text"].contains(&id)
}
fn inside(ranges: &[(usize, usize)], i: usize) -> bool {
    ranges.iter().any(|&(a, b)| a <= i && i < b)
}
fn receiver(s: &Source, c: &Call) -> usize {
    let mut i = c.start;
    while i >= 2 && s.at(i - 1) == "." {
        i -= 2;
    }
    i
}
fn add(ranges: &mut Vec<(usize, usize)>, range: (usize, usize)) -> bool {
    if ranges.contains(&range) {
        return false;
    }
    ranges.push(range);
    true
}
fn framework_factory(s: &Source, c: &Call, module: &str) -> bool {
    if c.start >= 2 && s.at(c.start - 1) == "." {
        return s.at(c.start - 2) == module;
    }
    !s.declarations().iter().any(|d| d.name == s.at(c.start))
}
pub fn ranges(s: &Source) -> Vec<(usize, usize)> {
    let calls = s.calls();
    let mut ranges = vec![];
    for c in &calls {
        match s.at(c.start) {
            "ImageRenderer" if framework_factory(s, c, "SwiftUI") => {
                ranges.push((c.start, c.end));
            }
            "UIGraphicsImageRenderer" if framework_factory(s, c, "UIKit") => {
                if let Some(image) = s
                    .chain(c)
                    .iter()
                    .find(|m| ["image", "jpegData", "pngData"].contains(&s.at(m.start)))
                {
                    ranges.push((c.start, image.end));
                }
            }
            "drawHierarchy" => {
                ranges.push((receiver(s, c), c.end));
            }
            _ => {}
        }
    }
    // A renderer can be held in a local constant before its image method is used.
    for binding in s.bindings().iter().filter(|v| {
        let c = s.call(v.value.0).or_else(|| {
            (s.at(v.value.0) == "UIKit" && s.at(v.value.0 + 1) == ".")
                .then(|| s.call(v.value.0 + 2))
                .flatten()
        });
        c.is_some_and(|c| {
            s.at(c.start) == "UIGraphicsImageRenderer" && framework_factory(s, &c, "UIKit")
        })
    }) {
        for c in calls.iter().filter(|c| {
            ["image", "jpegData", "pngData"].contains(&s.at(c.start))
                && s.at(receiver(s, c)) == binding.name
                && super::values::lookup(s, &binding.name, receiver(s, c))
                    .is_some_and(|b| b.declaration == binding.declaration)
        }) {
            ranges.push((receiver(s, c), c.end));
        }
    }
    if ranges.is_empty() {
        return ranges;
    }
    for _ in 0..8 {
        let mut changed = false;
        for binding in s.bindings().iter().filter(|v| v.value.0 < v.value.1) {
            let refs: Vec<_> = (0..s.tokens.len())
                .filter(|&i| {
                    s.at(i) == binding.name
                        && i != binding.declaration + 1
                        && !(binding.value.0 <= i && i < binding.value.1)
                        && super::values::lookup(s, s.at(i), i)
                            .is_some_and(|b| b.declaration == binding.declaration)
                })
                .collect();
            if !refs.is_empty() && refs.iter().all(|&i| inside(&ranges, i)) {
                changed |= add(&mut ranges, binding.value);
            }
        }
        for d in s.declarations() {
            if ["body", "makeBody"].contains(&d.name.as_str()) {
                continue;
            }
            let header = s.text(d.start, d.header_end);
            if !(header.contains(":View")
                || header.contains(",View")
                || header.contains("someView"))
            {
                continue;
            }
            let refs: Vec<_> = (0..s.tokens.len())
                .filter(|&i| s.at(i) == d.name && !(d.start <= i && i <= d.body.1))
                .collect();
            if !refs.is_empty() && refs.iter().all(|&i| inside(&ranges, i)) {
                changed |= add(&mut ranges, (d.start, d.body.1 + 1));
            }
        }
        if !changed {
            break;
        }
    }
    ranges
}
