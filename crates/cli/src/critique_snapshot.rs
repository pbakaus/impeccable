//! Parser and XSS-safe Markdown renderer for `.impeccable/critique/*.md`
//! snapshots written by `impeccable critique-storage write`.
//!
//! Preserves 100% of the `/impeccable critique` design-director report
//! (frontmatter, 5-run trend, provenance, Nielsen's 10 heuristics table,
//! Design Specificity Verdict, Overall Impression, What's Working, Priority
//! Issues in both heading and bullet formats, Persona Red Flags, Cognitive
//! Load, Emotional Journey, Since Last Run, Minor Observations, Questions to
//! Consider, All Findings, and any additional `##` sections).

use std::path::Path;

use impeccable_context::critique_storage;
use serde_json::{Map, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeuristicRow {
    pub number: usize,
    pub name: String,
    pub score: Option<u8>, // None when n/a
    pub raw_score: String,
    pub key_issue: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriorityIssue {
    pub finding_id: Option<String>,
    pub severity: String, // "P0", "P1", "P2", "P3"
    pub title: String,
    pub why: String,
    pub fix: String,
    pub suggested_command: Option<String>,
    pub body_md: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonaFlag {
    pub persona: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrendPoint {
    pub timestamp: String,
    pub total_score: u64,
    pub max_score: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CritiqueSection {
    pub heading: String,
    pub slug: String,
    pub body_md: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CritiqueSnapshot {
    pub path: String,
    pub target: String,
    pub title: Option<String>,
    pub url: Option<String>,
    pub timestamp: String,
    pub slug: String,
    pub provenance: Option<String>,
    pub total_score: Option<u64>,
    pub max_score: u64,
    pub rating_band: String,
    pub p0_count: u64,
    pub p1_count: u64,
    pub p2_count: u64,
    pub p3_count: u64,
    pub heuristics: Vec<HeuristicRow>,
    pub priority_issues: Vec<PriorityIssue>,
    pub persona_flags: Vec<PersonaFlag>,
    pub sections: Vec<CritiqueSection>,
    pub trend: Vec<TrendPoint>,
}

/// Strip query string and fragment from an http(s) URL so signed preview
/// tokens never leak into rendered HTML (matching `clean_report_metadata`).
pub fn sanitize_display_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
        && trimmed.contains(['?', '#'])
    {
        if let Some(cut) = trimmed.find(['?', '#']) {
            return trimmed[..cut].to_string();
        }
    }
    trimmed.to_string()
}

/// Strip YAML frontmatter (`---\n...\n---`) from a critique snapshot and
/// return `(frontmatter_map, body_markdown)`.
pub fn split_frontmatter(text: &str) -> (Map<String, Value>, &str) {
    let meta = critique_storage::parse_frontmatter(text);
    let rest = if let Some(r) = text.strip_prefix("---\r\n") {
        r
    } else if let Some(r) = text.strip_prefix("---\n") {
        r
    } else {
        return (meta, text);
    };
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\n' && rest[i + 1..].starts_with("---") {
            let after_dashes = &rest[i + 4..];
            let body = after_dashes
                .strip_prefix("\r\n")
                .or_else(|| after_dashes.strip_prefix('\n'))
                .unwrap_or(after_dashes);
            return (meta, body);
        }
        i += 1;
    }
    (meta, text)
}

pub fn rating_band_for(score: u64, max_score: u64) -> &'static str {
    let max = max_score.max(1);
    let pct = (score * 100) / max;
    if pct >= 90 {
        "Excellent"
    } else if pct >= 70 {
        "Good"
    } else if pct >= 50 {
        "Acceptable"
    } else if pct >= 30 {
        "Poor"
    } else {
        "Critical"
    }
}

fn section_slug(heading: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in heading.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Load and parse a saved `.impeccable/critique/*.md` file, also reading its
/// up-to-5-run sibling trend from the same directory when present.
pub fn load_snapshot(path: &Path) -> Result<CritiqueSnapshot, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("Failed to read critique snapshot {}: {e}", path.display()))?;
    let mut snap = parse_snapshot_str(&text, &path.display().to_string());
    snap.trend = read_sibling_trend(path, &snap.slug, 5);
    Ok(snap)
}

fn read_sibling_trend(snapshot_path: &Path, slug: &str, limit: usize) -> Vec<TrendPoint> {
    if slug.is_empty() {
        return Vec::new();
    }
    let Some(dir) = snapshot_path.parent() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.ends_with(".md"))
        .collect();
    files.sort();
    let mut pts = Vec::new();
    for name in files {
        let full = dir.join(&name);
        let Ok(content) = std::fs::read_to_string(&full) else {
            continue;
        };
        let meta = critique_storage::parse_frontmatter(&content);
        let file_slug = meta.get("slug").and_then(Value::as_str).unwrap_or("");
        if file_slug != slug {
            continue;
        }
        let Some(total) = meta.get("total_score").and_then(Value::as_u64) else {
            continue;
        };
        let max_score = meta.get("max_score").and_then(Value::as_u64).unwrap_or(40);
        let ts = meta
            .get("timestamp")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        pts.push(TrendPoint {
            timestamp: ts,
            total_score: total,
            max_score,
        });
    }
    if pts.len() > limit {
        pts = pts[pts.len() - limit..].to_vec();
    }
    pts
}

pub fn parse_snapshot_str(text: &str, path_label: &str) -> CritiqueSnapshot {
    let (mut meta, body) = split_frontmatter(text);
    critique_storage::clean_report_metadata(&mut meta);

    let target = meta
        .get("target")
        .and_then(Value::as_str)
        .map(sanitize_display_url)
        .unwrap_or_default();
    let title = meta
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let url = meta
        .get("url")
        .and_then(Value::as_str)
        .map(sanitize_display_url)
        .filter(|s| !s.is_empty());
    let timestamp = meta
        .get("timestamp")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let slug = meta
        .get("slug")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let total_score = meta.get("total_score").and_then(Value::as_u64);
    let max_score = meta.get("max_score").and_then(Value::as_u64).unwrap_or(40);

    let mut provenance: Option<String> = None;
    let mut sections: Vec<CritiqueSection> = Vec::new();
    let mut cur_heading: Option<String> = None;
    let mut cur_lines: Vec<&str> = Vec::new();
    let mut in_fence = false;

    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
        }
        if !in_fence && cur_heading.is_none() {
            if trimmed.starts_with("Method:") || trimmed.starts_with("⚠") {
                provenance = Some(trimmed.to_string());
                continue;
            }
            if let Some(h1) = trimmed.strip_prefix("# ") {
                if title.is_none() && !h1.trim().is_empty() {
                    // Preserve H1 as fallback title handled below if needed.
                }
                continue;
            }
        }
        if !in_fence {
            if let Some(h) = trimmed
                .strip_prefix("#### ")
                .filter(|_| is_known_section_heading(trimmed.trim_start_matches('#').trim()))
                .or_else(|| trimmed.strip_prefix("## "))
            {
                if let Some(prev) = cur_heading.take() {
                    sections.push(CritiqueSection {
                        slug: section_slug(&prev),
                        heading: prev,
                        body_md: cur_lines.join("\n").trim().to_string(),
                    });
                    cur_lines.clear();
                }
                cur_heading = Some(h.trim().to_string());
                continue;
            }
        }
        if cur_heading.is_some() {
            cur_lines.push(line);
        }
    }
    if let Some(prev) = cur_heading.take() {
        sections.push(CritiqueSection {
            slug: section_slug(&prev),
            heading: prev,
            body_md: cur_lines.join("\n").trim().to_string(),
        });
    }

    let mut heuristics = Vec::new();
    let mut parsed_total: Option<(u64, u64, String)> = None;
    let mut priority_issues = Vec::new();
    let mut persona_flags = Vec::new();

    for sec in &sections {
        match sec.slug.as_str() {
            "design-health-score" => {
                let (rows, tot) = parse_heuristics_table(&sec.body_md);
                heuristics = rows;
                parsed_total = tot;
            }
            "priority-issues" => {
                priority_issues = parse_priority_issues(&sec.body_md);
            }
            "persona-red-flags" => {
                persona_flags = parse_persona_flags(&sec.body_md);
            }
            _ => {}
        }
    }

    let final_total = total_score.or_else(|| parsed_total.as_ref().map(|t| t.0));
    let final_max = if meta.get("max_score").is_some() {
        max_score
    } else if let Some((_, m, _)) = &parsed_total {
        *m
    } else if !heuristics.is_empty() {
        let applicable = heuristics.iter().filter(|h| h.score.is_some()).count() as u64;
        if applicable > 0 { applicable * 4 } else { 40 }
    } else {
        40
    };

    let rating_band = parsed_total
        .as_ref()
        .map(|t| t.2.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            final_total
                .map(|s| rating_band_for(s, final_max).to_string())
                .unwrap_or_default()
        });

    let count_from_issues = |sev: &str| {
        priority_issues
            .iter()
            .filter(|i| i.severity.eq_ignore_ascii_case(sev))
            .count() as u64
    };
    let p0_count = meta
        .get("p0_count")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| count_from_issues("P0"));
    let p1_count = meta
        .get("p1_count")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| count_from_issues("P1"));
    let p2_count = meta
        .get("p2_count")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| count_from_issues("P2"));
    let p3_count = meta
        .get("p3_count")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| count_from_issues("P3"));

    CritiqueSnapshot {
        path: path_label.to_string(),
        target,
        title,
        url,
        timestamp,
        slug,
        provenance,
        total_score: final_total,
        max_score: final_max,
        rating_band,
        p0_count,
        p1_count,
        p2_count,
        p3_count,
        heuristics,
        priority_issues,
        persona_flags,
        sections,
        trend: Vec::new(),
    }
}

fn is_known_section_heading(h: &str) -> bool {
    matches!(
        section_slug(h).as_str(),
        "design-health-score"
            | "design-specificity-verdict"
            | "anti-patterns-verdict"
            | "overall-impression"
            | "whats-working"
            | "what-s-working"
            | "priority-issues"
            | "cognitive-load"
            | "emotional-journey"
            | "persona-red-flags"
            | "minor-observations"
            | "questions-to-consider"
            | "since-last-run"
            | "all-findings"
    )
}

fn parse_table_cells(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    let inner = trimmed
        .strip_prefix('|')
        .unwrap_or(trimmed)
        .strip_suffix('|')
        .unwrap_or(trimmed);
    inner.split('|').map(|c| c.trim().to_string()).collect()
}

fn is_separator_row(cells: &[String]) -> bool {
    !cells.is_empty()
        && cells
            .iter()
            .all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
}

fn strip_bold(s: &str) -> String {
    s.trim()
        .trim_start_matches("**")
        .trim_end_matches("**")
        .trim()
        .to_string()
}

fn parse_heuristics_table(md: &str) -> (Vec<HeuristicRow>, Option<(u64, u64, String)>) {
    let mut rows = Vec::new();
    let mut total: Option<(u64, u64, String)> = None;
    for line in md.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') {
            continue;
        }
        let cells = parse_table_cells(trimmed);
        if cells.len() < 4 || is_separator_row(&cells) {
            continue;
        }
        let col0 = strip_bold(&cells[0]);
        if col0 == "#" || col0.eq_ignore_ascii_case("heuristic") {
            continue;
        }
        if col0.eq_ignore_ascii_case("total") {
            let raw_tot = strip_bold(&cells[2]);
            let band = strip_bold(&cells[3]);
            if let Some((num, den)) = raw_tot.split_once('/') {
                if let (Ok(n), Ok(d)) = (num.trim().parse::<u64>(), den.trim().parse::<u64>()) {
                    let short_band = band
                        .split(['—', '–', '-'])
                        .next()
                        .unwrap_or(&band)
                        .trim()
                        .to_string();
                    total = Some((n, d, short_band));
                }
            }
            continue;
        }
        let Ok(number) = col0.parse::<usize>() else {
            continue;
        };
        let name = strip_bold(&cells[1]);
        let raw_score = strip_bold(&cells[2]);
        let score = if raw_score.to_ascii_lowercase().starts_with("n/a") {
            None
        } else {
            raw_score
                .split('/')
                .next()
                .and_then(|s| s.trim().parse::<u8>().ok())
                .filter(|s| *s <= 4)
        };
        let key_issue = cells[3].clone();
        rows.push(HeuristicRow {
            number,
            name,
            score,
            raw_score,
            key_issue,
        });
    }
    (rows, total)
}

fn extract_severity_and_id(raw: &str) -> (Option<String>, String, String) {
    let trimmed = raw.trim();
    if let Some(after_open) = trimmed.strip_prefix('[') {
        if let Some(close) = after_open.find(']') {
            let tag = after_open[..close].trim();
            let rest = after_open[close + 1..].trim().trim_start_matches(':').trim();
            let mut finding_ids: Vec<String> = Vec::new();
            let mut sev = None;
            for part in tag.split(['·', '|', '/', ' ', '-', '+', ',']) {
                let p = part.trim();
                if p.is_empty() {
                    continue;
                }
                let up = p.to_ascii_uppercase();
                if matches!(up.as_str(), "P0" | "P1" | "P2" | "P3") {
                    sev = Some(up);
                } else if up.starts_with('F') && up[1..].chars().all(|c| c.is_ascii_digit()) && up.len() > 1 {
                    finding_ids.push(up);
                }
            }
            if let Some(s) = sev {
                let finding_id = if finding_ids.is_empty() {
                    None
                } else {
                    Some(finding_ids.join("+"))
                };
                return (finding_id, s, rest.to_string());
            }
        }
    }
    (None, "P2".to_string(), trimmed.to_string())
}

fn extract_labeled_field(block: &str, labels: &[&str]) -> String {
    for line in block.lines() {
        let t = line.trim().trim_start_matches('-').trim();
        for label in labels {
            let pat1 = format!("**{label}:**");
            let pat2 = format!("**{label}**:");
            if let Some(rest) = t.strip_prefix(&pat1).or_else(|| t.strip_prefix(&pat2)) {
                return rest.trim().to_string();
            }
        }
    }
    String::new()
}

fn extract_inline_command(s: &str) -> Option<String> {
    let cleaned = s.trim().trim_matches('`').trim();
    if cleaned.is_empty() {
        return None;
    }
    // Extract first backticked token if wrapped in prose.
    if let Some(start) = s.find('`') {
        if let Some(end) = s[start + 1..].find('`') {
            let tok = s[start + 1..start + 1 + end].trim();
            if !tok.is_empty() {
                return Some(tok.to_string());
            }
        }
    }
    Some(cleaned.to_string())
}

fn parse_priority_issues(md: &str) -> Vec<PriorityIssue> {
    let mut issues = Vec::new();
    // Format A: `### [P1] Title` or `### [F1 · P1] Title` blocks.
    let mut heading_blocks: Vec<(String, Vec<&str>)> = Vec::new();
    for line in md.lines() {
        let t = line.trim();
        if let Some(h) = t.strip_prefix("### ") {
            heading_blocks.push((h.trim().to_string(), Vec::new()));
        } else if let Some(last) = heading_blocks.last_mut() {
            last.1.push(line);
        }
    }
    if !heading_blocks.is_empty() {
        for (heading, lines) in heading_blocks {
            let (finding_id, severity, title) = extract_severity_and_id(&heading);
            let body_md = lines.join("\n").trim().to_string();
            let why = extract_labeled_field(&body_md, &["Why it matters", "Impact"]);
            let fix = extract_labeled_field(&body_md, &["Fix", "Recommendation"]);
            let cmd_raw = extract_labeled_field(&body_md, &["Suggested command", "Command"]);
            let suggested_command = if cmd_raw.is_empty() {
                None
            } else {
                extract_inline_command(&cmd_raw)
            };
            issues.push(PriorityIssue {
                finding_id,
                severity,
                title,
                why,
                fix,
                suggested_command,
                body_md,
            });
        }
        return issues;
    }

    // Format B: `- **[P1] Title.**`, `**[F1 · P1] Title.**`, or `1. **[P1] Title.**` with sub-bullets.
    fn strip_numbered_prefix(s: &str) -> Option<&str> {
        let digits = s.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits > 0 && s[digits..].starts_with(". ") {
            Some(s[digits + 2..].trim_start())
        } else {
            None
        }
    }
    let mut bullet_groups: Vec<Vec<&str>> = Vec::new();
    for line in md.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let is_top_issue = !line.starts_with("  ")
            && (trimmed.starts_with("- **[")
                || trimmed.starts_with("* **[")
                || trimmed.starts_with("**[")
                || strip_numbered_prefix(trimmed).is_some_and(|rest| rest.starts_with("**[")));
        if is_top_issue {
            bullet_groups.push(vec![line]);
        } else if let Some(last) = bullet_groups.last_mut() {
            last.push(line);
        }
    }
    for grp in bullet_groups {
        let first = grp[0].trim();
        let after_bullet = first
            .strip_prefix("- ")
            .or_else(|| first.strip_prefix("* "))
            .or_else(|| strip_numbered_prefix(first))
            .unwrap_or(first);
        let (bold_head, rest_first) = if let Some(after_open) = after_bullet.strip_prefix("**") {
            if let Some(close) = after_open.find("**") {
                (&after_open[..close], after_open[close + 2..].trim())
            } else {
                (after_bullet, "")
            }
        } else {
            (after_bullet, "")
        };
        let (finding_id, severity, mut title) = extract_severity_and_id(bold_head);
        let tail_joined = if grp.len() > 1 {
            format!("{rest_first}\n{}", grp[1..].join("\n"))
        } else {
            rest_first.to_string()
        };
        // Handle `- **[F1 · P1] What:** Actual title` and `- **[F1 · P1] What**: Actual title` formats from critique.md
        if title.trim_end_matches(':').eq_ignore_ascii_case("what") {
            let first_rest_line = rest_first
                .trim_start_matches(':')
                .trim()
                .lines()
                .next()
                .unwrap_or("")
                .trim();
            if !first_rest_line.is_empty() {
                title = first_rest_line.to_string();
            }
        }
        let mut why = extract_labeled_field(&tail_joined, &["Why it matters", "Impact"]);
        let mut fix = extract_labeled_field(&tail_joined, &["Fix", "Recommendation"]);
        let cmd_raw = extract_labeled_field(&tail_joined, &["Suggested command", "Command"]);
        let suggested_command = if cmd_raw.is_empty() {
            None
        } else {
            extract_inline_command(&cmd_raw)
        };
        // Inline `... **Fix:** ...` on a single paragraph bullet
        if fix.is_empty() {
            if let Some(idx) = tail_joined.find("**Fix:**").or_else(|| tail_joined.find("**Fix**:")) {
                let before = tail_joined[..idx].trim();
                let after = tail_joined[idx..]
                    .trim_start_matches("**Fix:**")
                    .trim_start_matches("**Fix**:")
                    .trim();
                if why.is_empty() && !before.is_empty() {
                    why = before.to_string();
                }
                fix = after.to_string();
            } else if why.is_empty() && !rest_first.is_empty() && !title.eq_ignore_ascii_case(rest_first) {
                why = rest_first.trim_start_matches(':').trim().to_string();
            }
        }
        issues.push(PriorityIssue {
            finding_id,
            severity,
            title: title.trim_end_matches('.').to_string(),
            why,
            fix,
            suggested_command,
            body_md: tail_joined.trim().to_string(),
        });
    }
    issues
}

fn parse_persona_flags(md: &str) -> Vec<PersonaFlag> {
    let mut out: Vec<PersonaFlag> = Vec::new();
    let mut current_persona: Option<String> = None;
    let mut current_bullets: Vec<String> = Vec::new();

    let flush = |persona: &mut Option<String>, bullets: &mut Vec<String>, out: &mut Vec<PersonaFlag>| {
        if let Some(p) = persona.take() {
            if !bullets.is_empty() {
                out.push(PersonaFlag {
                    persona: p,
                    summary: bullets.join(" · "),
                });
            }
            bullets.clear();
        }
    };

    for line in md.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // `### Persona Name` block heading
        if let Some(h) = trimmed.strip_prefix("### ") {
            flush(&mut current_persona, &mut current_bullets, &mut out);
            let p = strip_bold(h).trim().trim_end_matches(':').trim().to_string();
            if !p.is_empty() {
                current_persona = Some(p);
            }
            continue;
        }
        let is_bullet = trimmed.starts_with("- ") || trimmed.starts_with("* ");
        let t = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .unwrap_or(trimmed)
            .trim();
        if let Some(after) = t.strip_prefix("**") {
            if let Some(end) = after.find("**") {
                let persona = after[..end].trim().trim_end_matches(':').trim().to_string();
                let summary = after[end + 2..].trim().trim_start_matches(':').trim().to_string();
                if !persona.is_empty() {
                    if !summary.is_empty() {
                        flush(&mut current_persona, &mut current_bullets, &mut out);
                        out.push(PersonaFlag { persona, summary });
                        continue;
                    } else if !is_bullet {
                        // Standalone `**Jordan (first-timer)**` header followed by bullets
                        flush(&mut current_persona, &mut current_bullets, &mut out);
                        current_persona = Some(persona);
                        continue;
                    }
                }
            }
        }
        if current_persona.is_some() && !t.is_empty() {
            current_bullets.push(t.to_string());
        }
    }
    flush(&mut current_persona, &mut current_bullets, &mut out);
    out
}

pub fn esc_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Render inline Markdown (`**bold**`, `*italic*`, `` `code` ``, `[text](https://...)`)
/// safely by escaping all raw text first and allowlisting only `http://` / `https://` links.
pub fn render_inline_md(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 16);
    let mut i = 0;
    while i < bytes.len() {
        // Inline code
        if bytes[i] == b'`' {
            if let Some(rel) = s[i + 1..].find('`') {
                out.push_str("<code>");
                out.push_str(&esc_html(&s[i + 1..i + 1 + rel]));
                out.push_str("</code>");
                i += rel + 2;
                continue;
            }
        }
        // Bold **...**
        if s[i..].starts_with("**") {
            if let Some(rel) = s[i + 2..].find("**") {
                if rel > 0 {
                    out.push_str("<strong>");
                    out.push_str(&render_inline_md(&s[i + 2..i + 2 + rel]));
                    out.push_str("</strong>");
                    i += rel + 4;
                    continue;
                }
            }
        }
        // Link [label](url)
        if bytes[i] == b'[' {
            if let Some(close_b) = s[i + 1..].find("](") {
                let label = &s[i + 1..i + 1 + close_b];
                let url_start = i + 1 + close_b + 2;
                if let Some(close_p) = s[url_start..].find(')') {
                    let href = s[url_start..url_start + close_p].trim();
                    if href.starts_with("https://") || href.starts_with("http://") {
                        out.push_str("<a href=\"");
                        out.push_str(&esc_html(href));
                        out.push_str("\" target=\"_blank\" rel=\"noopener noreferrer\">");
                        out.push_str(&esc_html(label));
                        out.push_str("</a>");
                        i = url_start + close_p + 1;
                        continue;
                    }
                }
            }
        }
        // Italic *...* (single asterisk, not whitespace-padded)
        if bytes[i] == b'*' && !s[i..].starts_with("**") && s[i + 1..].chars().next().is_some_and(|c| !c.is_whitespace()) {
            if let Some(rel) = s[i + 1..].find('*') {
                if rel > 0 && !s[i + 1..i + 1 + rel].ends_with(char::is_whitespace) {
                    out.push_str("<em>");
                    out.push_str(&esc_html(&s[i + 1..i + 1 + rel]));
                    out.push_str("</em>");
                    i += rel + 2;
                    continue;
                }
            }
        }
        // Advance one UTF-8 char
        let ch = s[i..].chars().next().unwrap();
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
        i += ch.len_utf8();
    }
    out
}

/// Safe block Markdown renderer for arbitrary critique sections (paragraphs,
/// headings, bullet & numbered lists, blockquotes, fenced code, and pipe tables).
pub fn render_block_md(md: &str) -> String {
    let lines: Vec<&str> = md.lines().collect();
    let mut out = String::new();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        // Fenced code block
        if trimmed.starts_with("```") {
            i += 1;
            let mut code = Vec::new();
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                code.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            out.push_str("<pre class=\"cs-pre\"><code>");
            out.push_str(&esc_html(&code.join("\n")));
            out.push_str("</code></pre>");
            continue;
        }
        // Sub-heading ### / ####
        if let Some(h) = trimmed.strip_prefix("### ").or_else(|| trimmed.strip_prefix("#### ")) {
            out.push_str("<h4 class=\"cs-subhead\">");
            out.push_str(&render_inline_md(h.trim()));
            out.push_str("</h4>");
            i += 1;
            continue;
        }
        // Pipe table
        if is_table_start(&lines, i) {
            let header = parse_table_cells(trimmed);
            i += 2;
            out.push_str("<div class=\"cs-table-wrap\"><table class=\"cs-table\"><thead><tr>");
            for h in &header {
                out.push_str("<th>");
                out.push_str(&render_inline_md(h));
                out.push_str("</th>");
            }
            out.push_str("</tr></thead><tbody>");
            while i < lines.len() && lines[i].trim().starts_with('|') {
                let row = parse_table_cells(lines[i]);
                out.push_str("<tr>");
                for cell in &row {
                    out.push_str("<td>");
                    out.push_str(&render_inline_md(cell));
                    out.push_str("</td>");
                }
                out.push_str("</tr>");
                i += 1;
            }
            out.push_str("</tbody></table></div>");
            continue;
        }
        // Blockquote
        if trimmed.starts_with("> ") || trimmed == ">" {
            let mut bq = Vec::new();
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some(r) = t.strip_prefix("> ") {
                    bq.push(r);
                    i += 1;
                } else if t == ">" {
                    bq.push("");
                    i += 1;
                } else {
                    break;
                }
            }
            out.push_str("<blockquote class=\"cs-quote\">");
            out.push_str(&render_inline_md(&bq.join(" ")));
            out.push_str("</blockquote>");
            continue;
        }
        // Unordered list
        if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
            out.push_str("<ul class=\"cs-list\">");
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some(item) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
                    out.push_str("<li>");
                    out.push_str(&render_inline_md(item));
                    out.push_str("</li>");
                    i += 1;
                } else {
                    break;
                }
            }
            out.push_str("</ul>");
            continue;
        }
        // Ordered list (`1. ...`)
        if is_ordered_item(trimmed) {
            out.push_str("<ol class=\"cs-olist\">");
            while i < lines.len() && is_ordered_item(lines[i].trim()) {
                let t = lines[i].trim();
                if let Some((_, item)) = t.split_once(". ") {
                    out.push_str("<li>");
                    out.push_str(&render_inline_md(item));
                    out.push_str("</li>");
                }
                i += 1;
            }
            out.push_str("</ol>");
            continue;
        }
        // Paragraph
        let start_i = i;
        let mut para = Vec::new();
        while i < lines.len() {
            let t = lines[i].trim();
            if t.is_empty()
                || t.starts_with("```")
                || t.starts_with("### ")
                || t.starts_with("#### ")
                || t.starts_with("- ")
                || t.starts_with("* ")
                || t.starts_with("> ")
                || t == ">"
                || is_table_start(&lines, i)
                || is_ordered_item(t)
            {
                break;
            }
            para.push(t);
            i += 1;
        }
        if !para.is_empty() {
            out.push_str("<p>");
            out.push_str(&render_inline_md(&para.join(" ")));
            out.push_str("</p>");
        } else if i == start_i {
            // Defensive guarantee: every outer loop pass must advance.
            out.push_str("<p>");
            out.push_str(&render_inline_md(trimmed));
            out.push_str("</p>");
            i += 1;
        }
    }
    out
}

fn is_table_start(lines: &[&str], idx: usize) -> bool {
    if idx + 1 >= lines.len() {
        return false;
    }
    let cur = lines[idx].trim();
    let next = lines[idx + 1].trim();
    if !cur.starts_with('|') || !next.starts_with('|') {
        return false;
    }
    is_separator_row(&parse_table_cells(next))
}

fn is_ordered_item(trimmed: &str) -> bool {
    let Some((num, _)) = trimmed.split_once(". ") else {
        return false;
    };
    !num.is_empty() && num.chars().all(|c| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_HEADING_SNAPSHOT: &str = r#"---
target: site/pages/worlds/index.astro
total_score: 28
max_score: 40
p0_count: 0
p1_count: 2
p2_count: 1
timestamp: 2026-07-18T20-52-10Z
slug: site-pages-worlds-index-astro
url: https://example.com/worlds?token=secret123#frag
---
Method: dual-agent (A: design · B: detector)

## Design Health Score

| # | Heuristic | Score | Key Issue |
|---|-----------|-------|-----------|
| 1 | Visibility of System Status | 3/4 | Missing loading copy |
| 7 | Flexibility and Efficiency | n/a | Persuade landing surface |
| **Total** | | **28/40** | **Good — solid foundation** |

## Design Specificity Verdict

**LLM assessment:** Strongly authored for Impeccable.

## Priority Issues

### [F1 · P1] Global shortcuts commit without undo

**Why it matters:** Unmodified keys cause accidental writes.

**Fix:** Require Alt+A and add persistent Undo.

**Suggested command:** `/impeccable polish`

### [P2] Family navigation strip overflows on mobile

**Why it matters:** 37 flat pills wrap into a 6,000px strip.

**Fix:** Add search and progressive disclosure.

**Suggested command:** `/impeccable adapt`

## Persona Red Flags

**Alex (Power User):** Unmodified A/R commits accidentally without undo.

**Sam (Accessibility-dependent):** 110 linear tab stops before Approve.

## Questions to Consider

- Should 100% mean reviewed or approved?
"#;

    const SAMPLE_BULLET_SNAPSHOT: &str = r#"---
target: the homepage
total_score: 31
p0_count: 0
p1_count: 1
timestamp: 2026-05-29T05-45-19Z
slug: site-pages-index-astro
---
## Design Health Score

| # | Heuristic | Score | Key Issue |
|---|-----------|-------|-----------|
| 1 | Visibility of System Status | 3 | Hero narrates state well |
| **Total** | | **31/40** | **Good** |

## Priority Issues

- **[P1] Command wheel buries 18 commands at 1.4:1 contrast.** Off-focus links drop to 0.25 opacity. **Fix:** Raise floor opacity to 0.6.
"#;

    #[test]
    fn parses_heading_format_snapshot_and_strips_url_secrets() {
        let s = parse_snapshot_str(SAMPLE_HEADING_SNAPSHOT, "test.md");
        assert_eq!(s.target, "site/pages/worlds/index.astro");
        assert_eq!(s.url.as_deref(), Some("https://example.com/worlds"));
        assert_eq!(s.total_score, Some(28));
        assert_eq!(s.max_score, 40);
        assert_eq!(s.rating_band, "Good");
        assert_eq!(s.provenance.as_deref(), Some("Method: dual-agent (A: design · B: detector)"));
        assert_eq!(s.heuristics.len(), 2);
        assert_eq!(s.heuristics[0].score, Some(3));
        assert_eq!(s.heuristics[1].score, None);
        assert_eq!(s.priority_issues.len(), 2);
        assert_eq!(s.priority_issues[0].finding_id.as_deref(), Some("F1"));
        assert_eq!(s.priority_issues[0].severity, "P1");
        assert_eq!(
            s.priority_issues[0].suggested_command.as_deref(),
            Some("/impeccable polish")
        );
        assert_eq!(s.persona_flags.len(), 2);
        assert_eq!(s.persona_flags[0].persona, "Alex (Power User)");
    }

    #[test]
    fn parses_bullet_format_priority_issues() {
        let s = parse_snapshot_str(SAMPLE_BULLET_SNAPSHOT, "legacy.md");
        assert_eq!(s.total_score, Some(31));
        assert_eq!(s.priority_issues.len(), 1);
        assert_eq!(s.priority_issues[0].severity, "P1");
        assert!(s.priority_issues[0].title.contains("Command wheel"));
        assert!(s.priority_issues[0].fix.contains("Raise floor opacity"));
    }

    #[test]
    fn markdown_renderer_escapes_html_and_rejects_javascript_links() {
        let html = render_inline_md("Click [bad](javascript:alert(1)) or <script>x</script> and [good](https://impeccable.style)");
        assert!(!html.contains("<script>"));
        assert!(!html.contains("href=\"javascript:"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(html.contains("href=\"https://impeccable.style\""));
    }

    #[test]
    fn unfinished_pipe_table_renders_as_text_without_hanging() {
        let html = render_block_md("Intro line.\n| unfinished table\nTrailing line.");
        assert!(html.contains("Intro line."));
        assert!(html.contains("| unfinished table"));
        assert!(html.contains("Trailing line."));
    }

    #[test]
    fn bullet_priority_issue_with_what_colon_preserves_actual_title() {
        let md = r#"---
target: demo.html
total_score: 24
max_score: 40
---

## Priority Issues

- **[F1 · P1] What:** Navigation contrast drops below 3:1
  - **Why it matters:** Links are unreadable on paper.
  - **Fix:** Darken nav text to ink.
"#;
        let s = parse_snapshot_str(md, "what.md");
        assert_eq!(s.priority_issues.len(), 1);
        assert_eq!(s.priority_issues[0].finding_id.as_deref(), Some("F1"));
        assert_eq!(s.priority_issues[0].severity, "P1");
        assert_eq!(s.priority_issues[0].title, "Navigation contrast drops below 3:1");
        assert!(s.priority_issues[0].why.contains("unreadable"));
        assert!(s.priority_issues[0].fix.contains("Darken nav text"));
    }

    #[test]
    fn parses_bold_paragraph_priority_issues_and_multiline_persona_flags() {
        let md = r#"---
target: index.html
total_score: 25
max_score: 36
---

## Priority Issues

**[F1 · P1] The install sequence is out of order.**
- **Why it matters:** Step 1 installs before values are shown.
- **Fix:** Reorder to show values first.
- **Suggested command:** /impeccable clarify

**[F5 + F6 · P2] Disclaimers speak in the brief's voice.**
- **Why it matters:** "Not decided" signals vendor risk.
- **Fix:** Use "Not stated on this page."
- **Suggested command:** `/impeccable clarify`

1. **[P0] Primary CTA fails contrast on dark paper.**
- **Why it matters:** 2.1:1 text cannot be read.
- **Fix:** Raise contrast above 4.5:1.

## Persona Red Flags

**Jordan (first-timer)**
- Step 3 boxes look fillable and are not (F7).
- Nothing says where to paste the query (F4).

**Riley (stress tester)**
- Follows steps 1–3 literally and ends unconfigured (F1).
"#;
        let s = parse_snapshot_str(md, "bold.md");
        assert_eq!(s.priority_issues.len(), 3);
        assert_eq!(s.priority_issues[0].finding_id.as_deref(), Some("F1"));
        assert_eq!(s.priority_issues[0].severity, "P1");
        assert_eq!(s.priority_issues[0].title, "The install sequence is out of order");
        assert_eq!(s.priority_issues[0].suggested_command.as_deref(), Some("/impeccable clarify"));

        assert_eq!(s.priority_issues[1].finding_id.as_deref(), Some("F5+F6"));
        assert_eq!(s.priority_issues[1].severity, "P2");
        assert_eq!(s.priority_issues[1].suggested_command.as_deref(), Some("/impeccable clarify"));

        assert_eq!(s.priority_issues[2].finding_id, None);
        assert_eq!(s.priority_issues[2].severity, "P0");
        assert_eq!(s.priority_issues[2].title, "Primary CTA fails contrast on dark paper");

        assert_eq!(s.persona_flags.len(), 2);
        assert_eq!(s.persona_flags[0].persona, "Jordan (first-timer)");
        assert!(s.persona_flags[0].summary.contains("Step 3 boxes"));
        assert!(s.persona_flags[0].summary.contains("where to paste"));
        assert_eq!(s.persona_flags[1].persona, "Riley (stress tester)");
        assert!(s.persona_flags[1].summary.contains("unconfigured"));
    }
}
