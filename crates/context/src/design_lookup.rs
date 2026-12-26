//! `impeccable design-lookup <term>…`: one token, component or DESIGN.md section on demand (REN-2129, S4).
//!
//! `context` carries DESIGN.md as a map; this answers what the map leaves out without reading a whole file. It looks in
//! DESIGN.md's frontmatter, its sidecar (colour roles, shadows, motion, radii, type roles and components), the custom
//! properties of the token files DESIGN.md names, and its sections (in `.impeccable/design-full.md` once compacted), and
//! prints only what matches, each with where it lives.

use crate::design_compact::ARCHIVE;
use crate::design_map::{component_item_name, component_subheading, Subheading, is_relative_path, path_mentions, MAP_MARKER};
use crate::design_parser::parse_design_md;
use crate::jsp;
use crate::util::safe_read;
use impeccable_common::Io;
use serde_json::Value;
use std::path::Path;

const SIDECAR: &str = ".impeccable/design.json";
/// The most a lookup prints (about 600 tokens): a few entries and one section, never a file.
const OUT_SIZE: usize = 2400;
/// The most one entry or one section may take.
const ENTRY_SIZE: usize = 600;
const SECTION_SIZE: usize = 1400;

fn usage() -> &'static str {
    "Usage: impeccable design-lookup <term>... [--target <path>]\n\n\
Print the design tokens, components and DESIGN.md sections whose name or value\n\
contains a term (case-insensitive), each with the file it lives in: DESIGN.md's\n\
frontmatter, .impeccable/design.json, the token files DESIGN.md names, and its\n\
sections. Use it for a detail the DESIGN.md map in `context` leaves out instead\n\
of reading a whole file.\n\n\
  --target <path>  Select a workspace in a monorepo."
}

/// One thing a term can find: what it is called, its value or summary, and where it lives.
struct Entry {
    name: String,
    text: String,
    at: String,
}

fn clip(s: &str, max: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.len() <= max {
        return flat;
    }
    let mut cut = max.saturating_sub(1);
    while !flat.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}…", &flat[..cut])
}

/// Every scalar of the frontmatter, by its key path (`colors.brand`, `typography.body.fontFamily`).
fn frontmatter_entries(design: &str, rel: &str, out: &mut Vec<Entry>) {
    fn walk(prefix: &str, v: &Value, at: &str, out: &mut Vec<Entry>) {
        match v {
            Value::Object(m) => m.iter().for_each(|(k, v)| walk(&if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") }, v, at, out)),
            Value::Array(a) => a.iter().enumerate().for_each(|(i, v)| walk(&format!("{prefix}.{i}"), v, at, out)),
            Value::String(s) => out.push(Entry { name: prefix.to_string(), text: s.clone(), at: at.to_string() }),
            Value::Null => {}
            other => out.push(Entry { name: prefix.to_string(), text: other.to_string(), at: at.to_string() }),
        }
    }
    if let Some(fm) = parse_design_md(design).frontmatter {
        walk("", &Value::Object(fm), &format!("{rel} frontmatter"), out);
    }
}

/// The sidecar's named entries: colour roles, the vocabularies `document` records, and components with their CSS.
fn sidecar_entries(sidecar: &Value, at: &str, out: &mut Vec<Entry>) {
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    // A value, then its description: a full stop between them unless one is already there.
    let join = |parts: &[String]| {
        parts.iter().filter(|p| !p.is_empty()).fold(String::new(), |acc, p| {
            if acc.is_empty() { p.clone() } else if acc.ends_with('.') { format!("{acc} {p}") } else { format!("{acc}. {p}") }
        })
    };
    if let Some(meta) = sidecar.pointer("/extensions/colorMeta").and_then(Value::as_object) {
        for (key, m) in meta {
            let role = s(m, "role");
            out.push(Entry {
                name: format!("{} ({key}{})", s(m, "displayName"), if role.is_empty() { String::new() } else { format!(", {role}") }),
                text: join(&[s(m, "canonical"), s(m, "description")]),
                at: at.to_string(),
            });
        }
    }
    for (group, kind) in [("shadows", "shadow"), ("motion", "motion"), ("breakpoints", "breakpoint")] {
        for item in sidecar.pointer(&format!("/extensions/{group}")).and_then(Value::as_array).into_iter().flatten() {
            out.push(Entry { name: format!("{} ({kind})", s(item, "name")), text: join(&[s(item, "value"), s(item, "purpose")]), at: at.to_string() });
        }
    }
    for (group, kind) in [("roundedMeta", "radius"), ("typographyMeta", "type")] {
        for (key, m) in sidecar.pointer(&format!("/extensions/{group}")).and_then(Value::as_object).into_iter().flatten() {
            let name = s(m, "displayName");
            out.push(Entry {
                name: format!("{} ({kind})", if name.is_empty() { key.clone() } else { format!("{name}, {key}") }),
                text: join(&[s(m, "value"), s(m, "purpose")]),
                at: at.to_string(),
            });
        }
    }
    for c in sidecar.get("components").and_then(Value::as_array).into_iter().flatten() {
        out.push(Entry {
            name: format!("{} (component{})", s(c, "name"), if s(c, "refersTo").is_empty() { String::new() } else { format!(", {}", s(c, "refersTo")) }),
            text: join(&[s(c, "description"), s(c, "css")]),
            at: at.to_string(),
        });
    }
}

/// `css` with its comments blanked to spaces (newlines kept, so every line number still points at the file); a `/*`
/// inside a quoted string is text, not a comment.
fn without_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let (mut quote, mut comment) = (None::<char>, false);
    let mut chars = css.chars().peekable();
    while let Some(c) = chars.next() {
        if comment {
            if c == '*' && chars.peek() == Some(&'/') {
                chars.next();
                out.push_str("  ");
                comment = false;
            } else {
                out.push(if c == '\n' { '\n' } else { ' ' });
            }
            continue;
        }
        match quote {
            Some(q) => {
                if c == '\\' {
                    out.push(c);
                    if let Some(n) = chars.next() {
                        out.push(n);
                    }
                    continue;
                }
                if c == q {
                    quote = None;
                }
            }
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '/' && chars.peek() == Some(&'*') => {
                chars.next();
                out.push_str("  ");
                comment = true;
                continue;
            }
            None => {}
        }
        out.push(c);
    }
    out
}

/// Where a declaration's value ends: the first of `ends` (`;` or `}` in CSS) outside a quoted string and outside brackets, so
/// `url("data:image/svg+xml;base64,…")` stays whole.
pub(crate) fn value_end(rest: &str, ends: &[char]) -> usize {
    let (mut quote, mut depth, mut escaped) = (None::<char>, 0i32, false);
    for (i, c) in rest.char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            _ if depth <= 0 && ends.contains(&c) => return i,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    rest.len()
}

/// Each custom property a token file declares (`--name: value`, wherever it sits on a line and however many share one;
/// a value over several lines joined), with the line it starts on. Commented-out declarations are not tokens. The value
/// is kept whole, so a term deep in a long value still matches; only the printed line is clipped.
fn custom_properties(css: &str, rel: &str, out: &mut Vec<Entry>) {
    static DECL: once_cell::sync::Lazy<regex::Regex> =
        once_cell::sync::Lazy::new(|| regex::Regex::new(r"(?:^|[\s{;])--([A-Za-z0-9_-]+)\s*:").unwrap());
    let css = without_comments(css);
    for c in DECL.captures_iter(&css) {
        let (name, whole) = (c.get(1).unwrap(), c.get(0).unwrap());
        let rest = &css[whole.end()..];
        let value = &rest[..value_end(rest, &[';', '}'])];
        let line = css[..name.start()].matches('\n').count() + 1;
        out.push(Entry { name: format!("--{}", name.as_str()), text: value.split_whitespace().collect::<Vec<_>>().join(" "), at: format!("{rel}:{line}") });
    }
}

/// The `#`-headed sections of `doc` whose heading contains `term`, each whole up to `SECTION_SIZE`, with its line.
fn sections(doc: &str, rel: &str, term: &str) -> Vec<String> {
    let lines: Vec<&str> = doc.lines().collect();
    let level = |l: &str| if l.starts_with('#') { l.chars().take_while(|&c| c == '#').count() } else { 0 };
    let mut found = Vec::new();
    let mut fence = false;
    for (i, line) in lines.iter().enumerate() {
        if line.trim_start().starts_with("```") {
            fence = !fence;
        }
        let depth = level(line);
        if fence || depth == 0 || !line[depth..].starts_with(' ') || !line.to_lowercase().contains(term) {
            continue;
        }
        // The section ends at the next heading as deep or shallower, outside a code fence.
        let mut inner = false;
        let end = (i + 1..lines.len())
            .find(|&j| {
                if lines[j].trim_start().starts_with("```") {
                    inner = !inner;
                }
                !inner && (1..=depth).contains(&level(lines[j])) && lines[j][level(lines[j])..].starts_with(' ')
            })
            .unwrap_or(lines.len());
        let mut body = lines[i..end].join("\n").trim_end().to_string();
        if body.len() > SECTION_SIZE {
            let mut cut = SECTION_SIZE;
            while !body.is_char_boundary(cut) {
                cut -= 1;
            }
            body.truncate(cut);
            body.push_str(&format!("\n… (continues in {rel} from line {})", i + 1));
        }
        found.push(format!("{body}\n({rel}:{})", i + 1));
    }
    found
}

/// Alphanumeric lowercase key so `AlertDialog` and `alert-dialog` match each other.
fn norm_key(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// Component bullets and table rows under `## Components` / `## Primitives` in DESIGN.md.
fn component_entries(doc: &str, rel: &str, out: &mut Vec<Entry>) {
    let mut comp_level: Option<usize> = None;
    // Whether rows here list components (see `design_map`): not under a component's own or a topic subheading.
    let mut lists_components = false;
    let mut fence = false;
    let lines: Vec<&str> = doc.lines().collect();
    for (idx, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.starts_with("```") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        if t.starts_with('#') {
            let level = t.chars().take_while(|&c| c == '#').count();
            let heading = t[level..].trim().to_lowercase();
            let base = heading.split('(').next().unwrap_or(&heading).trim();
            if (base.contains("component") || base.contains("primitive")) && comp_level.is_none_or(|l| level <= l) {
                comp_level = Some(level);
                lists_components = true;
            } else if comp_level.is_some_and(|l| level <= l) {
                comp_level = None;
                lists_components = false;
            } else if comp_level.is_some() {
                let sub = component_subheading(t[level..].trim());
                lists_components = sub == Subheading::List;
                // A component named by its subheading: the map lists it, so lookup must find it by name too.
                if let Subheading::Component(name) = sub {
                    let detail = lines[idx + 1..].iter().map(|l| l.trim()).find(|l| !l.is_empty()).filter(|l| !l.starts_with('#'));
                    out.push(Entry {
                        name: format!("{name} (component)"),
                        text: detail.unwrap_or(&name).to_string(),
                        at: format!("{rel}:{}", idx + 1),
                    });
                }
            }
            continue;
        }
        if comp_level.is_some() && lists_components {
            if let Some(name) = component_item_name(t) {
                let detail = t
                    .trim_start_matches(['-', '*', '|'])
                    .trim()
                    .trim_start_matches("**")
                    .trim_start_matches('`')
                    .trim_start_matches(&name)
                    .trim_start_matches("**")
                    .trim_start_matches('`')
                    .trim_start_matches(|c: char| matches!(c, ' ' | '|' | ':' | '-' | '—' | '–'))
                    .trim();
                out.push(Entry {
                    name: format!("{name} (component)"),
                    text: if detail.is_empty() { t.to_string() } else { detail.to_string() },
                    at: format!("{rel}:{}", idx + 1),
                });
            }
        }
    }
}

/// What `terms` find in the design system DESIGN.md (`design`, at `rel` in `dir`) describes, within `OUT_SIZE`.
pub fn lookup(design: &str, rel: &str, dir: &Path, terms: &[String]) -> String {
    // Files beside DESIGN.md are named from where the lookup ran, as `rel` is (`apps/web/styles/tokens.css`).
    let base = Path::new(rel).parent().filter(|p| !p.as_os_str().is_empty());
    let shown = |p: &str| base.map_or(p.to_string(), |b| b.join(p).to_string_lossy().replace('\\', "/"));
    let (sidecar_rel, archive_rel) = (shown(SIDECAR), shown(ARCHIVE));
    let mut entries = Vec::new();
    frontmatter_entries(design, rel, &mut entries);
    if let Some(sidecar) = safe_read(&dir.join(SIDECAR).to_string_lossy()).and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        sidecar_entries(&sidecar, &sidecar_rel, &mut entries);
    }
    // Once compacted, the sections (and the files they name) are in the archive.
    let archived = design.contains(MAP_MARKER).then(|| safe_read(&dir.join(ARCHIVE).to_string_lossy())).flatten();
    let (doc, doc_rel) = match &archived {
        Some(full) => (full.as_str(), archive_rel.as_str()),
        None => (design, rel),
    };
    component_entries(doc, doc_rel, &mut entries);
    // A link's `#fragment` or `?query` is not part of the file's name.
    let mut files: Vec<String> = [design, doc]
        .iter()
        .flat_map(|d| d.lines().flat_map(path_mentions))
        .map(|p| p.split(['#', '?']).next().unwrap_or("").to_string())
        .collect();
    files.retain(|p| is_relative_path(p) && crate::staleness_deep::is_token_file(p));
    files.sort();
    files.dedup();
    for f in &files {
        if let Some(css) = safe_read(&dir.join(f).to_string_lossy()) {
            custom_properties(&css, &shown(f), &mut entries);
        }
    }

    let terms: Vec<(String, String)> = terms.iter().map(|t| (t.to_lowercase(), norm_key(t))).filter(|(t, _)| !t.is_empty()).collect();
    // Names that match come before values and descriptions that do; kebab/PascalCase variants match via norm_key.
    let mut hits: Vec<(usize, &Entry)> = entries
        .iter()
        .filter_map(|e| {
            let (name, text) = (e.name.to_lowercase(), e.text.to_lowercase());
            let (name_n, text_n) = (norm_key(&e.name), norm_key(&e.text));
            terms
                .iter()
                .filter_map(|(t, tn)| {
                    if name.contains(t.as_str()) || (tn.len() >= 3 && name_n.contains(tn.as_str())) {
                        Some(0)
                    } else if text.contains(t.as_str()) || (tn.len() >= 3 && text_n.contains(tn.as_str())) {
                        Some(1)
                    } else {
                        None
                    }
                })
                .min()
                .map(|rank| (rank, e))
        })
        .collect();
    hits.sort_by_key(|(rank, _)| *rank);
    // A section two terms both find prints once.
    let mut found_sections: Vec<String> = Vec::new();
    for s in terms.iter().flat_map(|(t, _)| sections(doc, doc_rel, t)) {
        if !found_sections.contains(&s) {
            found_sections.push(s);
        }
    }

    let mut out = String::new();
    let mut left = 0;
    for (_, e) in &hits {
        let line = format!("{}: {} ({})\n", e.name, clip(&e.text, ENTRY_SIZE), e.at);
        if out.len() + line.len() > OUT_SIZE {
            left += 1;
            continue;
        }
        out.push_str(&line);
    }
    for s in &found_sections {
        if out.len() + s.len() + 2 > OUT_SIZE {
            left += 1;
            continue;
        }
        out.push('\n');
        out.push_str(s);
        out.push('\n');
    }
    if left > 0 {
        out.push_str(&format!("\n{left} more match{}; use a narrower term.\n", if left == 1 { "" } else { "es" }));
    }
    if out.is_empty() {
        let mut looked = vec![format!("{rel} (frontmatter and sections)"), sidecar_rel.clone()];
        if archived.is_some() {
            looked.push(archive_rel.clone());
        }
        let (here, gone): (Vec<String>, Vec<String>) = files.into_iter().partition(|f| dir.join(f).is_file());
        looked.extend(here.iter().map(|f| shown(f)));
        out = format!("Nothing matches {} in {}.\n", terms.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(", "), looked.join(", "));
        if !gone.is_empty() {
            out.push_str(&format!("DESIGN.md names token files that are not there: {}.\n", gone.iter().map(|f| shown(f)).collect::<Vec<_>>().join(", ")));
        }
        if out.len() > OUT_SIZE {
            out = format!("{}\n", clip(&out, OUT_SIZE));
        }
    }
    out
}

pub fn run(args: &[String], io: &mut Io) -> i32 {
    let (mut terms, mut passthrough) = (Vec::new(), Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--help" | "-h" => {
                io.out(&format!("{}\n", usage()));
                return 0;
            }
            "--target" => {
                passthrough.push(a.clone());
                passthrough.extend(it.next().cloned());
            }
            _ if a.starts_with("--target=") => passthrough.push(a.clone()),
            // Anything else is a term, a custom property's name (`--brand`) included.
            _ => terms.push(a.clone()),
        }
    }
    if terms.is_empty() {
        io.err(&format!("{}\n", usage()));
        return 1;
    }
    let cwd = io.cwd.to_string_lossy().into_owned();
    let ctx = match crate::design_compact::context_for(&passthrough, &cwd, &io.env) {
        Ok(c) => c,
        Err(msg) => {
            io.err(&format!("{msg}\n"));
            return 1;
        }
    };
    if let Some(rel) = ctx.design_path.clone() {
        let path = jsp::resolve(&cwd, &[&rel]);
        let Some(design) = safe_read(&path) else {
            io.err(&format!("Could not read {rel}.\n"));
            return 1;
        };
        let dir = Path::new(&path).parent().map(Path::to_path_buf).unwrap_or_default();
        io.out(&lookup(&design, &rel, &dir, &terms));
        return 0;
    }
    if ctx.design_from_account {
        if let Some(design) = ctx.design.as_deref() {
            let dir = Path::new(ctx.design_context_dir.as_deref().unwrap_or(&ctx.repo_root));
            io.out(&lookup(design, crate::context::ACCOUNT_DESIGN_LABEL, dir, &terms));
            return 0;
        }
    }
    io.out("No DESIGN.md here. `/impeccable document` writes one from the code.\n");
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh directory holding `files`, unique per test and process.
    fn dir_with(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("impeccable-lookup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (p, body) in files {
            let path = dir.join(p);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body).unwrap();
        }
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const DESIGN: &str = "---\nname: Demo\ncolors:\n  brand: \"#c8552b\"\n  ink: \"#111\"\n---\n\n# Demo\n\nTokens live in `src/tokens.css`.\n\n## Elevation\n\nCards rest on borders. Lift is for hover only.\n\n```css\n# not a heading\n```\n\n## Typography\n\nOne family.\n";

    #[test]
    fn finds_a_custom_property_with_its_line_and_a_frontmatter_colour_by_value() {
        let dir = dir_with("prop", &[("src/tokens.css", ":root {\n  --brand: #c8552b;\n  --cap-lift:\n    inset 0 1px 0 white,\n    0 2px 3px black;\n}\n")]);
        let out = lookup(DESIGN, "DESIGN.md", &dir, &["cap-lift".into()]);
        assert_eq!(out, "--cap-lift: inset 0 1px 0 white, 0 2px 3px black (src/tokens.css:3)\n");
        let out = lookup(DESIGN, "DESIGN.md", &dir, &["#C8552B".into()]);
        assert!(out.starts_with("colors.brand: #c8552b (DESIGN.md frontmatter)\n--brand: #c8552b (src/tokens.css:2)\n"), "{out}");
    }

    #[test]
    fn a_heading_brings_its_whole_section_and_a_fenced_hash_is_not_a_heading() {
        let dir = dir_with("section", &[]);
        let out = lookup(DESIGN, "DESIGN.md", &dir, &["elevation".into()]);
        assert!(out.contains("## Elevation\n\nCards rest on borders. Lift is for hover only.") && out.contains("(DESIGN.md:12)"), "{out}");
        assert!(!out.contains("One family"), "{out}");
        assert!(lookup(DESIGN, "DESIGN.md", &dir, &["not a heading".into()]).starts_with("Nothing matches"));
    }

    #[test]
    fn reads_the_sidecar_and_a_compacted_file_s_archive() {
        let sidecar = r#"{"extensions":{"shadows":[{"name":"CTA Lift","value":"0 18px 48px black","purpose":"Hover lift."}]},"components":[{"name":"Primary Button","refersTo":"button-primary","description":"Filled CTA.","css":".btn { color: gold; }"}]}"#;
        let compacted = format!("---\nname: Demo\n---\n\n# Demo\n\n{MAP_MARKER}\nFull: {ARCHIVE}\n");
        let dir = dir_with("sidecar", &[(SIDECAR, sidecar), (ARCHIVE, DESIGN), ("src/tokens.css", "--brand: #c8552b;\n")]);
        let out = lookup(&compacted, "DESIGN.md", &dir, &["lift".into(), "button".into(), "elevation".into()]);
        assert!(out.contains("CTA Lift (shadow): 0 18px 48px black. Hover lift. (.impeccable/design.json)"), "{out}");
        assert!(out.contains("Primary Button (component, button-primary): Filled CTA. .btn { color: gold; } (.impeccable/design.json)"), "{out}");
        // The archive's section, and the token file only the archive names.
        assert!(out.contains(&format!("({ARCHIVE}:12)")), "{out}");
        assert!(lookup(&compacted, "DESIGN.md", &dir, &["--brand".into()]).contains("(src/tokens.css:1)"));
    }

    #[test]
    fn inline_declarations_linked_files_and_a_full_property_name_all_count() {
        let design = "# D\n\nTokens: [colors](styles/tokens.css#colors).\n";
        let dir = dir_with("inline", &[("styles/tokens.css", ":root { --paper: white; --ink: black; }\n")]);
        assert_eq!(lookup(design, "DESIGN.md", &dir, &["--ink".into()]), "--ink: black (styles/tokens.css:1)\n");
        assert!(lookup(design, "DESIGN.md", &dir, &["paper".into()]).contains("--paper: white (styles/tokens.css:1)"));
    }

    #[test]
    fn a_fenced_heading_never_ends_a_section_and_two_terms_print_it_once() {
        let design = "# D\n\n## Elevation shadows\n\n```md\n# example\n```\nAfter the fence.\n\n## Next\n";
        let dir = dir_with("fence", &[]);
        let out = lookup(design, "DESIGN.md", &dir, &["elevation".into(), "shadows".into()]);
        assert!(out.contains("```\nAfter the fence.\n(DESIGN.md:3)"), "{out}");
        assert_eq!(out.matches("## Elevation shadows").count(), 1, "{out}");
    }

    #[test]
    fn a_long_multibyte_value_never_panics_and_still_matches_deep_inside_and_comments_are_not_tokens() {
        let long = format!("url(\"data:image/svg+xml,{}é{}needle\")", "a".repeat(1199), "b".repeat(700));
        let css = format!("/* --old: red; */\n:root {{\n  --icon: {long};\n  --ink: black;\n}}\n");
        let design = "# D\n\nTokens: `styles/tokens.css`.\n";
        let dir = dir_with("long", &[("styles/tokens.css", &css)]);
        let out = lookup(design, "DESIGN.md", &dir, &["needle".into()]);
        assert!(out.starts_with("--icon: url(") && out.contains("(styles/tokens.css:3)"), "{out}");
        assert!(lookup(design, "DESIGN.md", &dir, &["--old".into()]).starts_with("Nothing matches"));
        // A comment marker inside a quoted value opens no comment.
        let dir = dir_with("quoted", &[("styles/tokens.css", ":root { --comment-open: \"/*\"; --brand: red; /* palette */ }\n")]);
        assert_eq!(lookup(design, "DESIGN.md", &dir, &["--brand".into()]), "--brand: red (styles/tokens.css:1)\n");
    }

    #[test]
    fn a_quoted_semicolon_keeps_the_value_whole_and_a_workspace_names_its_files() {
        let design = "# D\n\nTokens: `styles/tokens.css`.\n";
        let dir = dir_with("workspace", &[("styles/tokens.css", ":root { --icon: url(\"data:image/svg+xml;base64,PHN2Zz4=\"); }\n")]);
        assert_eq!(
            lookup(design, "apps/web/DESIGN.md", &dir, &["base64".into()]),
            "--icon: url(\"data:image/svg+xml;base64,PHN2Zz4=\") (apps/web/styles/tokens.css:1)\n"
        );
    }

    #[test]
    fn output_is_bounded_and_says_how_much_it_left() {
        let css: String = (0..200).map(|i| format!("--gold-{i}: oklch({i}% 0.1 80);\n")).collect();
        let dir = dir_with("bounded", &[("src/tokens.css", &css)]);
        let out = lookup(DESIGN, "DESIGN.md", &dir, &["gold".into()]);
        assert!(out.len() <= OUT_SIZE + 60, "{}", out.len());
        assert!(out.trim_end().ends_with("more matches; use a narrower term."), "{out}");
    }

    #[test]
    fn finds_markdown_components_and_normalizes_kebab_and_pascal_case() {
        let design = "---\nname: Demo\n---\n\n# Demo\n\n## Components (2)\n\n- **AlertDialog** | `src/ui/alert-dialog.tsx:10` | Destructive confirm modal\n- `EmptyState` | `src/ui/empty-state.tsx:4` | Zero-state panel\n";
        let dir = dir_with("comps", &[]);
        let out = lookup(design, "DESIGN.md", &dir, &["alert-dialog".into()]);
        assert!(out.contains("AlertDialog (component): `src/ui/alert-dialog.tsx:10` | Destructive confirm modal (DESIGN.md:9)"), "{out}");
        let out2 = lookup(design, "DESIGN.md", &dir, &["emptystate".into()]);
        assert!(out2.contains("EmptyState (component): `src/ui/empty-state.tsx:4` | Zero-state panel (DESIGN.md:10)"), "{out2}");
    }

    // Catches (Greptile on #1933): a component named only by its subheading missing from lookup's
    // punctuation-blind match, and its property bullets (`document`'s `- **Shape:**`) indexed as components.
    #[test]
    fn finds_components_named_by_subheading_and_leaves_their_properties_out() {
        let design = "---\nname: Demo\n---\n\n# Demo\n\n## Components\n\n### AlertDialog\n\nDestructive confirm modal.\n\n- **Shape:** 8px radius\n- **Primary:** brand fill\n";
        let dir = dir_with("comp-headings", &[]);
        let out = lookup(design, "DESIGN.md", &dir, &["alert-dialog".into()]);
        assert!(out.contains("AlertDialog (component): Destructive confirm modal. (DESIGN.md:9)"), "{out}");
        let out = lookup(design, "DESIGN.md", &dir, &["shape".into()]);
        assert!(!out.contains("Shape (component)"), "{out}");
        // A topic subheading (impeccable-lead's review) names no component, and neither do its bullets.
        let topics = "---\nname: Demo\n---\n\n# Demo\n\n## Components\n\n### States\n\n- **Hover**: darker\n";
        assert!(!lookup(topics, "DESIGN.md", &dir, &["hover".into()]).contains("(component)"));
        assert!(!lookup(topics, "DESIGN.md", &dir, &["states".into()]).contains("States (component)"));
        // A grouping subheading (Greptile on #1933) keeps the table under it as components.
        let grouped = "---\nname: Demo\n---\n\n# Demo\n\n## Components\n\n### Overview\n\n| Component | Use |\n|---|---|\n| AlertDialog | Destructive confirm |\n";
        let out = lookup(grouped, "DESIGN.md", &dir, &["alert-dialog".into()]);
        assert!(out.contains("AlertDialog (component)"), "{out}");
        assert!(crate::design_map::map(grouped, &dir, "DESIGN.md").contains("Components (1): AlertDialog"));
    }

    #[test]
    fn falls_back_to_account_design_file_only_when_no_local_design_exists() {
        let repo = dir_with(
            "account-fallback",
            &[("src/tokens.css", ":root { --brand: #c8552b; }\n")],
        );
        let cache = dir_with("account-fallback-cache", &[]);
        let cached_md = cache.join("design-file.md");
        std::fs::write(
            &cached_md,
            "---\nname: Remote\n---\n\n# Remote\n\nTokens live in `src/tokens.css`.\n\n## Components\n\n- **AlertDialog** | `src/ui/alert.tsx:1` | Confirm modal\n",
        )
        .unwrap();
        let mut env = crate::util::Env::new();
        env.insert(
            crate::context::ACCOUNT_DESIGN_FILE_ENV.into(),
            cached_md.to_string_lossy().into_owned(),
        );
        let (mut io, cap) = Io::captured("", repo.clone(), env.clone());
        assert_eq!(run(&["alert-dialog".into()], &mut io), 0);
        let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
        assert!(out.contains("AlertDialog (component)"), "{out}");

        // Token lookup resolves relative paths against the repository root, not the cache dir.
        let (mut io2, cap2) = Io::captured("", repo.clone(), env.clone());
        assert_eq!(run(&["--brand".into()], &mut io2), 0);
        let out2 = String::from_utf8(cap2.stdout.borrow().clone()).unwrap();
        assert!(out2.contains("--brand: #c8552b"), "{out2}");

        // Adding a local DESIGN.md immediately overrides the account-served file.
        std::fs::write(repo.join("DESIGN.md"), "# Local\n\n## Components\n\n- **LocalBanner** | `src/banner.tsx:1` | Local only\n").unwrap();
        let (mut io3, cap3) = Io::captured("", repo.clone(), env);
        assert_eq!(run(&["alert-dialog".into()], &mut io3), 0);
        let out3 = String::from_utf8(cap3.stdout.borrow().clone()).unwrap();
        assert!(out3.starts_with("Nothing matches"), "{out3}");
    }

    #[test]
    fn account_design_resolves_token_paths_against_git_root_from_subdirectory() {
        let repo = dir_with(
            "account-subdir",
            &[
                (".git/HEAD", "ref: refs/heads/main\n"),
                ("src/tokens.css", ":root { --brand: #123456; }\n"),
            ],
        );
        let subdir = repo.join("src");
        let cache = dir_with("account-subdir-cache", &[]);
        let cached_md = cache.join("design-file.md");
        std::fs::write(
            &cached_md,
            "---\nname: Remote\n---\n\n# Remote\n\nTokens live in `src/tokens.css`.\n",
        )
        .unwrap();
        let mut env = crate::util::Env::new();
        env.insert(
            crate::context::ACCOUNT_DESIGN_FILE_ENV.into(),
            cached_md.to_string_lossy().into_owned(),
        );
        env.insert(
            crate::context::ACCOUNT_DESIGN_REPO_ROOT_ENV.into(),
            subdir.to_string_lossy().into_owned(),
        );
        let (mut io, cap) = Io::captured("", subdir.clone(), env);
        assert_eq!(run(&["--brand".into()], &mut io), 0);
        let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
        assert!(out.contains("--brand: #123456"), "{out}");
    }
}
