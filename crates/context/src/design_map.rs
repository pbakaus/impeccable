//! A compact map of a long DESIGN.md, built by fixed code, that `context`
//! carries in place of the full file: its tokens (colours by role when the
//! sidecar names them), North Star, named rules, elevation vocabulary, Do and
//! Don't leads, the files it points at, and where the full file is.

use crate::design_parser::parse_design_md;
use serde_json::Value;
use std::path::Path;

/// Bytes a document may take in `context` before it is carried as a map.
pub const MAP_BUDGET: usize = 1600;
/// Bytes the map itself may take (about 700 tokens): room for every rule of a large system plus a compact
/// component index, without crowding out guardrails (REN-2129 gate, 17 Nov; REN-3109).
pub const MAP_SIZE: usize = 2800;
/// Marks a DESIGN.md that `design-compact` wrote as its map: `context` carries its body as written, never a map of a map.
pub const MAP_MARKER: &str = "<!-- impeccable:design-map -->";
const COLOR_LINE_BUDGET: usize = 240;
/// The colour-role line is shorter: one colour per role says more than the long tail of a ramp.
const ROLE_LINE_BUDGET: usize = 200;
/// The sidecar `document` writes beside DESIGN.md; its `extensions.colorMeta` names each colour's role.
const SIDECAR: &str = ".impeccable/design.json";
/// Colour roles in the order the map lists them; any other role follows in the sidecar's order.
const ROLE_ORDER: [&str; 8] = ["primary", "interaction", "secondary", "tertiary", "surface", "neutral", "accent", "state"];
const SCALE_LINE_BUDGET: usize = 200;
/// Budget for the compact inline component list (`Components (N): Button, Dialog, ...`).
const COMPONENTS_LINE_BUDGET: usize = 360;
/// The longest any one line of the map may be.
const LINE_MAX: usize = 280;
const MAX_MAP_PATHS: usize = 8;

/// The map of `design`, whose file is `path`; mentioned files are checked under `root`.
pub fn map(design: &str, root: &Path, path: &str) -> String {
    map_with_footer(design, root, format!("Full: {path} (read a section when you need its detail)"))
}

/// The map of an account-served `design` that has no local file path to open; mentioned files are
/// checked under `root`.
pub fn map_without_file(design: &str, root: &Path) -> String {
    map_with_footer(
        design,
        root,
        "Source: DESIGN.md from your Impeccable account (use Lookup below when you need a section's detail)".to_string(),
    )
}

fn map_with_footer(design: &str, root: &Path, footer: String) -> String {
    let fm = parse_design_md(design).frontmatter.unwrap_or_default();
    let mut head = Vec::new();
    if let Some(name) = fm.get("name").and_then(Value::as_str) {
        head.push(format!("Name: {name}"));
    }
    if let Some(world) = fm.get("world").and_then(Value::as_str) {
        head.push(format!("World: {world}"));
    }
    let colors = fm.get("colors").and_then(Value::as_object);
    // The sidecar, read once for the colour roles and the component names.
    let sidecar: Option<Value> = std::fs::read_to_string(root.join(SIDECAR)).ok().and_then(|t| serde_json::from_str(&t).ok());
    if let Some(line) = role_colors(sidecar.as_ref(), colors) {
        head.push(line);
    } else if let Some(colors) = colors {
        let entries: Vec<String> = colors.iter().filter_map(|(k, v)| v.as_str().map(|v| format!("{k} {v}"))).collect();
        if !entries.is_empty() {
            head.push(capped_line("Colors: ", &entries, ", ", COLOR_LINE_BUDGET, "in the frontmatter"));
        }
    }
    if let Some(type_roles) = fm.get("typography").and_then(Value::as_object) {
        let mut families: Vec<(String, Vec<&str>)> = Vec::new();
        let mut sizes: Vec<String> = Vec::new();
        for (role, spec) in type_roles {
            if let Some(family) = spec.get("fontFamily").and_then(Value::as_str) {
                let first = family.split(',').next().unwrap_or("").trim().trim_matches(['"', '\'']).to_string();
                match families.iter_mut().find(|(f, _)| *f == first) {
                    Some((_, roles)) => roles.push(role),
                    None => families.push((first, vec![role])),
                }
            }
            if let Some(size) = spec.get("fontSize").and_then(Value::as_str) {
                sizes.push(format!("{role} {size}"));
            }
        }
        if !families.is_empty() {
            let fonts: Vec<String> = families.iter().map(|(f, roles)| format!("{f} ({})", roles.join(", "))).collect();
            head.push(format!("Fonts: {}", fonts.join("; ")));
        }
        if !sizes.is_empty() {
            head.push(capped_line("Type sizes: ", &sizes, ", ", SCALE_LINE_BUDGET, "in the frontmatter"));
        }
    }

    // The spacing and radius scales: off-scale values are what an agent gets wrong without them.
    for (key, label) in [("spacing", "Spacing: "), ("rounded", "Radius: ")] {
        if let Some(scale) = fm.get(key).and_then(Value::as_object) {
            let entries: Vec<String> = scale.iter().filter_map(|(k, v)| v.as_str().map(|v| format!("{k} {v}"))).collect();
            if !entries.is_empty() {
                head.push(capped_line(label, &entries, ", ", SCALE_LINE_BUDGET, "in the frontmatter"));
            }
        }
    }

    let body = body_lines(design);
    let mut rules = Vec::new();
    let mut elevation = Vec::new();
    // Whether each elevation item gives a value: those are the vocabulary an agent can't infer, so they outlast the rules.
    let mut valued: Vec<bool> = Vec::new();
    let mut dos = Vec::new();
    let mut donts = Vec::new();
    let mut components: Vec<String> = Vec::new();
    let mut paths: Vec<String> = Vec::new();
    let mut section = Section::Other;
    // The heading level of the shadow, elevation or depth section the line is in, if any.
    let mut depth_level: Option<usize> = None;
    let mut comp_level: Option<usize> = None;
    // Whether bullets and rows here list components: directly under the components heading or a grouping
    // subheading, yes; under a component's own subheading (its properties) or a topic one (`### States`), no.
    let mut lists_components = false;
    let mut fence = false;
    for line in &body {
        let t = line.trim();
        if t.starts_with("```") {
            fence = !fence;
        }
        // A fenced example names no component (as design-lookup reads it).
        let in_fence = fence || t.starts_with("```");
        if t.starts_with('#') && !in_fence {
            let heading = t.trim_start_matches('#').trim();
            section = Section::of(heading);
            let level = t.len() - t.trim_start_matches('#').len();
            let lower = heading.to_lowercase();
            if ["shadow", "elevation", "depth"].iter().any(|w| lower.contains(w)) {
                depth_level = Some(depth_level.map_or(level, |l| l.min(level)));
            } else if depth_level.is_some_and(|l| level <= l) {
                depth_level = None;
            }
            if section == Section::Components && comp_level.is_none_or(|cl| level <= cl) {
                comp_level = Some(level);
                lists_components = true;
            } else if let Some(cl) = comp_level {
                if level <= cl {
                    comp_level = None;
                    lists_components = false;
                } else {
                    let sub = component_subheading(heading);
                    lists_components = sub == Subheading::List;
                    if let Subheading::Component(name) = sub {
                        if !components.contains(&name) {
                            components.push(name);
                        }
                    }
                }
            }
        }
        if let Some(star) = north_star(t) {
            head.push(format!("North Star: {star}"));
        } else if t.starts_with("Reference image:") {
            head.push(t.to_string());
        } else if let Some(rule) = named_rule(t) {
            rules.push(rule);
        } else if let Some(name) = (comp_level.is_some() && lists_components && !in_fence && !t.starts_with('#'))
            .then(|| component_item_name(t))
            .flatten()
        {
            if !components.contains(&name) {
                components.push(name);
            }
        } else if let Some(item) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            let plain = item.replace("**", "");
            let kind = match section {
                Section::Do | Section::Dont | Section::Rules => section,
                Section::Components | Section::Other => match plain.split_whitespace().next().map(|w| w.trim_end_matches([':', '.'])) {
                    Some("Don't" | "Don’t") => Section::Dont,
                    Some("Do") if plain.starts_with("Do not ") => Section::Dont,
                    Some("Do") => Section::Do,
                    _ => Section::Other,
                },
            };
            let lead = first_sentence(plain.trim());
            match kind {
                Section::Do => dos.push(lead),
                Section::Dont => donts.push(lead),
                Section::Rules => {
                    if plain.starts_with("Do not ") || plain.starts_with("Don't") || plain.starts_with("Don’t") {
                        donts.push(lead);
                    } else {
                        rules.push(lead);
                    }
                }
                Section::Other if depth_level.is_some() && item.starts_with("**") => {
                    let (entry, has_value) = elevation_item(item, lead);
                    elevation.push(entry);
                    valued.push(has_value);
                }
                Section::Components | Section::Other => {}
            }
        }
        for candidate in path_mentions(t) {
            if paths.len() < MAX_MAP_PATHS && !paths.contains(&candidate) && is_relative_path(&candidate) && root.join(&candidate).exists() {
                paths.push(candidate);
            }
        }
    }

    for name in sidecar_components(sidecar.as_ref()) {
        if !components.contains(&name) {
            components.push(name);
        }
    }

    let mut tail: Vec<String> = Vec::new();
    if !components.is_empty() {
        let label = format!("Components ({}): ", components.len());
        tail.push(capped_line(&label, &components, ", ", COMPONENTS_LINE_BUDGET, "in DESIGN.md"));
    }
    tail.extend(paths.iter().map(|p| format!("Map: {p}")));
    tail.push(footer);
    // Over the cap, the Do bullets give way first, to none (they restate the rules, and the `Full:` line covers them); then the elevation items that
    // give no value, the rules, the elevation values, and the Don'ts last. The last three keep at least their first
    // item, and each list names what it dropped.
    let mut lists = [("Rules:", rules, 0usize), ("Elevation:", elevation, 0), ("Don't:", donts, 0), ("Do:", dos, 0)];
    loop {
        let out = render(&head, &lists, &tail);
        if out.len() <= MAP_SIZE {
            return out;
        }
        let prose = valued.iter().rposition(|v| !v).filter(|_| lists[1].1.len() > 1);
        let (i, at) = if !lists[3].1.is_empty() {
            (3, lists[3].1.len() - 1)
        } else if let Some(at) = prose {
            (1, at)
        } else if let Some(i) = [0, 1, 2].into_iter().find(|&i| lists[i].1.len() > 1) {
            (i, lists[i].1.len() - 1)
        } else {
            return capped(&out, &tail);
        };
        lists[i].1.remove(at);
        lists[i].2 += 1;
        if i == 1 {
            valued.remove(at);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Section {
    Do,
    Dont,
    Rules,
    Components,
    Other,
}

impl Section {
    fn of(heading: &str) -> Section {
        let h = heading.trim_end_matches(':').to_lowercase().replace('’', "'");
        let h = h.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ' ');
        // Strip trailing count such as `components (38)`
        let base = h.split('(').next().unwrap_or(h).trim();
        match base {
            "do" | "do's" | "dos" => Section::Do,
            "don't" | "don'ts" | "do not" | "donts" => Section::Dont,
            "rules" | "guardrails" => Section::Rules,
            _ if base.contains("component") || base.contains("primitive") => Section::Components,
            _ => Section::Other,
        }
    }
}

/// Extract a clean component name from a bullet or markdown table row under `## Components`.
pub(crate) fn component_item_name(line: &str) -> Option<String> {
    if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
        let item = item.trim();
        if item.starts_with("(+") || item.starts_with("...") {
            return None;
        }
        let raw = if let Some(rest) = item.strip_prefix("**") {
            rest.split("**").next()?
        } else if let Some(rest) = item.strip_prefix('`') {
            rest.split('`').next()?
        } else {
            // A plain bullet names a component only as `Name: …` / `Name | …` / `Name — …`, never as a short note.
            let (name, rest) = item.split_once(['|', ':', '—', '–'])?;
            if rest.trim().is_empty() {
                return None;
            }
            name
        };
        return clean_component_name(raw);
    }
    // A table row, never its separator (`|---|`, `|:--|`, `| -- |`).
    if line.starts_with('|') && !line.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
        let first = line.split('|').nth(1)?.trim();
        let lower = first.to_lowercase();
        if matches!(lower.as_str(), "" | "component" | "name" | "primitive" | "control") {
            return None;
        }
        return clean_component_name(first);
    }
    None
}

/// What a subheading under the components heading is.
#[derive(Debug, PartialEq)]
pub(crate) enum Subheading {
    /// One component, by name: the bullets under it are its properties.
    Component(String),
    /// It groups a list (`### Overview`): the bullets and rows under it are components.
    List,
    /// A topic about components (`### States`, `### Usage`, `### Rules`): what's under it names none.
    Topic,
}

pub(crate) fn component_subheading(heading: &str) -> Subheading {
    let lower = heading.to_lowercase();
    let base = lower.split('(').next().unwrap_or(&lower).trim();
    if ["overview", "list", "inventory", "catalog", "catalogue", "index", "library", "all components"].contains(&base) {
        return Subheading::List;
    }
    const TOPICS: [&str; 20] = [
        "usage", "guidelines", "notes", "rules", "guardrails", "states", "variants", "props", "properties", "tokens",
        "accessibility", "anatomy", "behavior", "behaviour", "examples", "do", "don't", "don’t", "dos", "patterns",
    ];
    if TOPICS.iter().any(|w| base == *w || base.starts_with(&format!("{w} "))) {
        return Subheading::Topic;
    }
    match clean_component_name(heading) {
        Some(name) => Subheading::Component(name),
        None => Subheading::Topic,
    }
}

fn clean_component_name(raw: &str) -> Option<String> {
    let s = raw.trim().trim_matches(['*', '`', ':']).trim();
    // No control characters: a name from the sidecar can't add a line to the map.
    if s.is_empty() || s.len() > 48 || s.contains('/') || s.chars().any(char::is_control) || s.split_whitespace().count() > 3 {
        return None;
    }
    Some(s.to_string())
}

fn sidecar_components(sidecar: Option<&Value>) -> Vec<String> {
    let Some(sidecar) = sidecar else { return Vec::new() };
    sidecar
        .get("components")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| c.get("name").and_then(Value::as_str).and_then(clean_component_name))
                .collect()
        })
        .unwrap_or_default()
}

/// The map within `MAP_SIZE` whatever its entries: whole lines up to the cap, then the `Full:` pointer, so long
/// single entries (a first rule, a font list) can never push what follows `context` past an output limit.
fn capped(out: &str, tail: &[String]) -> String {
    let pointer = tail.last().cloned().unwrap_or_default();
    let mut kept = String::new();
    for line in out.lines() {
        if *line == *pointer {
            break;
        }
        if kept.len() + line.len() + pointer.len() + 2 > MAP_SIZE {
            break;
        }
        kept.push_str(line);
        kept.push('\n');
    }
    format!("{kept}{pointer}")
}

/// One line as the map carries it: at most `LINE_MAX` bytes, cut at a character boundary with an ellipsis.
fn short(line: String) -> String {
    if line.len() <= LINE_MAX {
        return line;
    }
    let mut cut = LINE_MAX - 3;
    while !line.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}...", &line[..cut])
}

fn render(head: &[String], lists: &[(&str, Vec<String>, usize)], tail: &[String]) -> String {
    let mut lines: Vec<String> = head.iter().cloned().map(short).collect();
    for (label, items, dropped) in lists {
        if items.is_empty() {
            continue;
        }
        lines.push(label.to_string());
        lines.extend(items.iter().map(|i| short(format!("- {i}"))));
        if *dropped > 0 {
            lines.push(format!("- (+{dropped} more)"));
        }
    }
    lines.extend(tail.iter().cloned());
    lines.join("\n")
}

/// `Colors:` by the roles the sidecar's `colorMeta` gives them: the first colour of each role (primary first),
/// then the rest, each with its frontmatter value (else the sidecar's canonical one); `None` without a sidecar
/// that names a role.
fn role_colors(sidecar: Option<&Value>, colors: Option<&serde_json::Map<String, Value>>) -> Option<String> {
    let meta = sidecar?.pointer("/extensions/colorMeta")?.as_object()?;
    let mut entries: Vec<(bool, usize, String)> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for (name, m) in meta {
        let Some(role) = m.get("role").and_then(Value::as_str).filter(|r| !r.is_empty()) else { continue };
        let Some(value) = colors.and_then(|c| c.get(name)).or_else(|| m.get("canonical")).and_then(Value::as_str) else { continue };
        let rank = ROLE_ORDER.iter().position(|r| r.eq_ignore_ascii_case(role)).unwrap_or(ROLE_ORDER.len());
        entries.push((seen.contains(&role), rank, format!("{role}: {name} {value}")));
        seen.push(role);
    }
    entries.sort_by_key(|(repeat, rank, _)| (*repeat, *rank));
    let entries: Vec<String> = entries.into_iter().map(|(_, _, e)| e).collect();
    (!entries.is_empty()).then(|| capped_line("Colors: ", &entries, "; ", ROLE_LINE_BUDGET, "in the sidecar"))
}

fn capped_line(label: &str, entries: &[String], separator: &str, budget: usize, rest: &str) -> String {
    let mut line = label.to_string();
    for (i, entry) in entries.iter().enumerate() {
        let sep = if i == 0 { "" } else { separator };
        if i > 0 && line.len() + sep.len() + entry.len() > budget {
            return format!("{line} (+{} more {rest})", entries.len() - i);
        }
        line.push_str(sep);
        line.push_str(entry);
    }
    line
}

/// The lines after the frontmatter.
fn body_lines(design: &str) -> Vec<&str> {
    let lines: Vec<&str> = design.lines().collect();
    if lines.first().map(|l| l.trim()) == Some("---") {
        if let Some(end) = lines.iter().skip(1).position(|l| l.trim() == "---") {
            return lines[end + 2..].to_vec();
        }
    }
    lines
}

fn north_star(line: &str) -> Option<String> {
    let idx = line.find("North Star:")?;
    let rest = line[idx + "North Star:".len()..].trim().trim_end_matches("**").trim();
    (!rest.is_empty()).then(|| rest.to_string())
}

/// A bold-led item of the shadow vocabulary: `Name: value` when a backticked value follows its name, else its first
/// sentence; and whether it gave a value.
fn elevation_item(item: &str, lead: String) -> (String, bool) {
    let mut parts = item.trim_start_matches("**").splitn(2, "**");
    let (name, rest) = (parts.next().unwrap_or("").trim().trim_end_matches(':'), parts.next().unwrap_or(""));
    // `**Name:** `value`` as written, or `**Name** (`box-shadow: value`)` as the `document` template writes it.
    let rest = rest.trim_start_matches(':').trim_start();
    let value = rest.trim_start_matches('(').strip_prefix('`').and_then(|v| v.split('`').next());
    let value = value.map(|v| v.strip_prefix("box-shadow:").unwrap_or(v).trim());
    match value.filter(|v| !v.trim().is_empty() && !name.is_empty()) {
        Some(value) => (format!("{name}: {value}"), true),
        None => (lead.replace('`', ""), false),
    }
}

/// `**The X Rule.** First sentence.` -> `The X Rule. First sentence.`
fn named_rule(line: &str) -> Option<String> {
    let inner = line.strip_prefix("**")?;
    let end = inner.find("**")?;
    let lead = inner[..end].trim().trim_end_matches('.');
    if !lead.ends_with("Rule") && !lead.ends_with("rule") {
        return None;
    }
    let sentence = first_sentence(inner[end + 2..].trim().replace("**", "").as_str());
    Some(if sentence.is_empty() { format!("{lead}.") } else { format!("{lead}. {sentence}") })
}

/// Text up to the first `.`, `!` or `?` followed by whitespace or the end, outside backticks and brackets.
fn first_sentence(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let (mut code, mut depth) = (false, 0i32);
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '`' => code = !code,
            '(' | '[' if !code => depth += 1,
            ')' | ']' if !code => depth -= 1,
            '.' | '!' | '?' if !code && depth <= 0 => {
                if chars.get(i + 1).is_none_or(|n| n.is_whitespace()) {
                    return chars[..=i].iter().collect();
                }
            }
            _ => {}
        }
    }
    text.to_string()
}

/// Backticked spans and markdown link targets that look like file paths.
pub(crate) fn path_mentions(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (i, span) in line.split('`').enumerate() {
        if i % 2 == 1 {
            found.push(span.to_string());
        }
    }
    let mut rest = line;
    while let Some(at) = rest.find("](") {
        rest = &rest[at + 2..];
        if let Some(end) = rest.find(')') {
            found.push(rest[..end].to_string());
            rest = &rest[end..];
        }
    }
    found.retain(|p| !p.is_empty() && !p.contains(char::is_whitespace) && !p.contains("://") && (p.contains('/') || p.contains('.')));
    found
}

pub(crate) fn is_relative_path(p: &str) -> bool {
    let path = Path::new(p);
    !path.is_absolute() && !p.starts_with('~') && path.components().all(|c| matches!(c, std::path::Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landing_demo_keeps_its_guardrails_in_budget() {
        let design = include_str!("../../../demos/landing-demo/DESIGN.md");
        let out = map(design, Path::new("/nonexistent"), "DESIGN.md");
        assert!(out.len() <= MAP_SIZE, "{} bytes:\n{out}", out.len());
        // The spacing and radius scales: off-scale values were the gate's one regression.
        assert!(out.contains("Spacing: xs 8px, sm 16px, md 24px") && out.contains("Radius: card 20px"), "{out}");
        for kept in [
            "The 10% Accent Rule. The burnt orange covers no more than 10% of any rendered surface.",
            "Don't add box-shadows to surfaces.",
            "Fraunces (",
            "Inter (",
            "accent #c8552b",
            "North Star: \"Editorial confidence in warm light.\"",
            "Full: DESIGN.md (read a section when you need its detail)",
        ] {
            assert!(out.contains(kept), "missing {kept:?}:\n{out}");
        }
    }

    #[test]
    fn a_map_of_huge_entries_stays_within_its_cap() {
        // Catches single long entries (a rule, a font list) pushing the map, and so `context`, past its cap.
        let long = "x".repeat(5000);
        let design = format!("---\nname: Big\n---\n\n**North Star: {long}**\n\n**The Only Rule.** {long}.\n\n## Don't\n\n- Don't {long}.\n\n## Do\n\n- Do {long}.\n");
        let out = map(&design, Path::new("."), "DESIGN.md");
        assert!(out.len() <= MAP_SIZE, "{}", out.len());
        assert!(out.ends_with("Full: DESIGN.md (read a section when you need its detail)"), "{out}");
    }

    #[test]
    fn this_repo_carries_its_colour_roles_and_shadow_values_with_every_guardrail() {
        // Catches the gate's gold-glow break: the CTA's shadow value and the colour roles must arrive inline,
        // without costing a Don't.
        let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let out = map(include_str!("../../../DESIGN.md"), root, "DESIGN.md");
        assert!(out.len() <= MAP_SIZE, "{} bytes:\n{out}", out.len());
        // The hover gold arrives beside the gold itself (interaction ranks right after primary), and patina-deep, the
        // one colour that may carry text on paper, before the surfaces.
        assert!(out.contains("Colors: primary: kinpaku oklch(84% 0.19 80.46); interaction: kinpaku-vivid oklch(87% 0.20 85); secondary: patina-deep oklch(46% 0.08 188)"), "{out}");
        // The controls' raised cap by its token and value (the gate's missing CTA Lift was this).
        assert!(out.contains("- --ks-cap-lift: inset 0 1px 0 oklch(100% 0 0 / 0.9), 0 1px 0 oklch(13% 0 0 / 0.14), 0 2px 3px oklch(13% 0 0 / 0.08)\n"), "{out}");
        // Every Don't: they give way last.
        let donts = out.split("Don't:\n").nth(1).unwrap().lines().take_while(|l| l.starts_with("- "));
        assert!(!donts.into_iter().any(|l| l.starts_with("- (+")), "{out}");
    }

    #[test]
    fn colour_roles_come_from_the_sidecar_primary_first() {
        let root = std::env::temp_dir().join(format!("impeccable-design-map-roles-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".impeccable")).unwrap();
        let sidecar = r##"{"extensions":{"colorMeta":{
            "paper":{"role":"neutral","canonical":"oklch(97% 0 0)"},
            "ink":{"role":"neutral","canonical":"oklch(15% 0 0)"},
            "warn":{"role":"state","canonical":"oklch(60% 0.2 30)"},
            "brand":{"role":"primary","canonical":"oklch(60% 0.2 40)"}}}}"##;
        std::fs::write(root.join(".impeccable/design.json"), sidecar).unwrap();
        let design = "---\ncolors:\n  aaa: \"#000001\"\n  brand: \"#c8552b\"\n---\n";
        let out = map(design, &root, "DESIGN.md");
        let _ = std::fs::remove_dir_all(&root);
        // One colour per role first, so a long neutral ramp can't crowd out the state colours; frontmatter values win.
        assert!(out.starts_with("Colors: primary: brand #c8552b; neutral: paper oklch(97% 0 0); state: warn oklch(60% 0.2 30); neutral: ink oklch(15% 0 0)\n"), "{out}");
        // Without a sidecar, the frontmatter's colours in order.
        assert!(map(design, Path::new("/nonexistent"), "DESIGN.md").starts_with("Colors: aaa #000001, brand #c8552b\n"));
    }

    #[test]
    fn elevation_carries_the_shadow_sections_bold_items_and_gives_way_in_order() {
        let design = "## Elevation and Material\n\n### Shadow Vocabulary\n\n- **Lift:** `0 8px 24px oklch(0% 0 0 / 0.3)` for CTAs only.\n- **Halo** (`box-shadow: 0 0 0 1px gold`): rings.\n- **No Card Shadow:** Cards rest on borders. More.\n- plain bullet\n\n### Material Rules\n\n- **Grain:** kept, still under Elevation.\n\n## Components\n\n- **Button:** `0 1px 0 red`\n";
        let out = map(design, Path::new("/nonexistent"), "DESIGN.md");
        assert!(out.starts_with("Elevation:\n- Lift: 0 8px 24px oklch(0% 0 0 / 0.3)\n- Halo: 0 0 0 1px gold\n- No Card Shadow: Cards rest on borders.\n- Grain: kept, still under Elevation.\nComponents (1): Button\nFull:"), "{out}");
        // Over the cap: Do goes first (to none), then elevation prose, then rules, then elevation values.
        let dos: String = (0..4).map(|i| format!("- Do d{i}.\n")).collect();
        let (mut prose_before_rules, mut rules_before_values) = (false, false);
        for n in 1..80 {
            let rules: String = (0..n).map(|i| format!("**The R{i} Rule.** {}.\n\n", "r".repeat(20))).collect();
            let out = map(&format!("{rules}{design}\n## Do\n\n{dos}"), Path::new("/nonexistent"), "DESIGN.md");
            assert!(out.len() <= MAP_SIZE, "{}", out.len());
            let all_rules = out.contains(&format!("- The R{} Rule.", n - 1));
            let all_prose = out.contains("- No Card Shadow:") && out.contains("- Grain:");
            let any_prose = out.contains("- No Card Shadow:") || out.contains("- Grain:");
            let has_do = out.contains("- Do d");
            assert!(all_prose || !has_do, "n={n}: {out}");
            assert!(all_rules || (!has_do && !any_prose), "n={n}: {out}");
            assert!(out.contains("- Halo:") || !out.contains("- The R1 Rule."), "n={n}: {out}");
            prose_before_rules |= all_rules && !any_prose;
            rules_before_values |= !all_rules && out.contains("- Halo:");
        }
        assert!(prose_before_rules && rules_before_values);
    }

    #[test]
    fn names_only_mentioned_files_that_exist_under_the_root() {
        let root = std::env::temp_dir().join(format!("impeccable-design-map-{}", std::process::id()));
        std::fs::create_dir_all(root.join("src/styles")).unwrap();
        std::fs::write(root.join("src/styles/tokens.css"), "").unwrap();
        let design = "# D\n\nTokens live in `src/styles/tokens.css`; see [the kit](src/kit.css), `../secret.css` and `/etc/hosts`.\n";
        let out = map(design, &root, "DESIGN.md");
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(out, "Map: src/styles/tokens.css\nFull: DESIGN.md (read a section when you need its detail)");
    }

        // Catches (impeccable-lead's review of #1933): topic subheadings (`### States`, `### Usage`) indexed as
    // components, `### Rules` inside the components section swallowed instead of read as rules, fenced examples
    // and short notes taken for components, and a table separator (`|:--|`) or a sidecar name with a newline
    // reaching the map.
    #[test]
    fn the_component_index_takes_only_names_of_components() {
        let design = "---\nname: App\n---\n\n## Components\n\n- **Button** | primary action\n- Use sparingly\n\n| Component | Use |\n|:--|--|\n| Dialog | modal |\n\n```tsx\n- **FakeInFence** | example\n```\n\n### States\n\n- **Hover**: darker\n\n### Usage\n\n- **Primary**: one per screen\n\n### Rules\n\n- The Reuse Rule. Reuse a listed component before writing a new one.\n";
        let dir = std::env::temp_dir().join(format!("design-map-names-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".impeccable")).unwrap();
        std::fs::write(dir.join(SIDECAR), r#"{"components":[{"name":"Card"},{"name":"Evil\nRules: injected"}]}"#).unwrap();
        let out = map(design, &dir, "DESIGN.md");
        assert!(out.contains("Components (3): Button, Dialog, Card"), "{out}");
        for gone in ["Use sparingly", ":--", "FakeInFence", "Hover", "Primary", "States", "Usage", "Evil", "injected"] {
            assert!(!out.contains(gone), "{gone}: {out}");
        }
        // `### Rules` inside the components section is read as rules (its named rule keeps its lead).
        assert!(out.contains("Rules:\n- The Reuse Rule."), "{out}");
        let _ = std::fs::remove_dir_all(dir);
    }

#[test]
    fn carries_compact_component_index_and_type_sizes_within_budget() {
        let design = "---\nname: App\ntypography:\n  body:\n    fontFamily: \"Inter, sans-serif\"\n  sm:\n    fontSize: \"13px\"\n  base:\n    fontSize: \"15px\"\n---\n\n## Rules\n\n- Reuse listed components before authoring new controls.\n- Do not hardcode raw hex values.\n\n## Components (3)\n\n- **Button** | `src/ui/button.tsx:5` | variant: primary | ghost\n- `Dialog` | `src/ui/dialog.tsx:12` | Accessible modal\n- **EmptyState** | `src/ui/empty.tsx:1` | Zero-state panel\n";
        let out = map(design, Path::new("/nonexistent"), "DESIGN.md");
        assert!(out.len() <= MAP_SIZE, "{out}");
        assert!(out.contains("Type sizes: sm 13px, base 15px"), "{out}");
        assert!(out.contains("Components (3): Button, Dialog, EmptyState"), "{out}");
        assert!(out.contains("- Reuse listed components before authoring new controls."), "{out}");
        assert!(out.contains("- Do not hardcode raw hex values."), "{out}");
    }

    #[test]
    fn account_map_footer_points_to_lookup_instead_of_a_nonexistent_file() {
        let root = std::env::temp_dir().join(format!("impeccable-design-map-acct-{}", std::process::id()));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/tokens.css"), "").unwrap();
        let design = "# D\n\nTokens live in `src/tokens.css`.\n";
        let out = map_without_file(design, &root);
        let _ = std::fs::remove_dir_all(&root);
        assert!(out.contains("Map: src/tokens.css"), "{out}");
        assert!(out.contains("Source: DESIGN.md from your Impeccable account (use Lookup below"), "{out}");
        assert!(!out.contains("Full: "), "{out}");
    }
}
