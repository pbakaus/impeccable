//! Core edit/skip/outcome types, non-overlapping span application, and unified
//! diff generation.

use serde::Serialize;
use std::collections::BTreeMap;

/// A single surgical byte-span replacement in a source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpanEdit {
    pub start: usize,
    pub end: usize,
    pub replacement: String,
    pub rule: String,
    pub line: usize,
    pub action: String,
    pub detail: String,
}

/// A finding that `distill-fix` intentionally left untouched, with the exact
/// reason so an agent can decide whether to act on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkipRecord {
    pub rule: String,
    pub line: usize,
    pub snippet: String,
    pub reason: String,
}

/// Per-file outcome returned by `distill-fix`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileOutcome {
    pub path: String,
    pub changed: bool,
    pub edits: Vec<SpanEdit>,
    pub skipped: Vec<SkipRecord>,
    pub diff: String,
}

/// Aggregate run outcome for `--json` output.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunOutcome {
    pub dry_run: bool,
    pub files: Vec<FileOutcome>,
    pub summary: RunSummary,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunSummary {
    pub files_scanned: usize,
    pub files_changed: usize,
    pub total_edits: usize,
    pub total_skipped: usize,
    pub edits_by_rule: BTreeMap<String, usize>,
    pub skipped_by_rule: BTreeMap<String, usize>,
}

/// Compute 1-based line number for byte `offset` in `source`.
pub fn line_of_offset(source: &str, offset: usize) -> usize {
    let clamped = offset.min(source.len());
    source.as_bytes()[..clamped]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

/// Expand a byte range `start..end` to consume its surrounding line when the
/// span is the only non-whitespace content on its line(s). Keeps formatting
/// crisp when deleting standalone elements or CSS declarations/rules.
pub fn expand_whole_line_deletion(source: &str, start: usize, end: usize) -> (usize, usize) {
    let bytes = source.as_bytes();
    let mut ls = start;
    while ls > 0 && bytes[ls - 1] != b'\n' {
        if bytes[ls - 1] == b' ' || bytes[ls - 1] == b'\t' {
            ls -= 1;
        } else {
            return (start, end);
        }
    }
    let mut le = end;
    while le < bytes.len() && bytes[le] != b'\n' && bytes[le] != b'\r' {
        if bytes[le] == b' ' || bytes[le] == b'\t' {
            le += 1;
        } else {
            return (start, end);
        }
    }
    if le < bytes.len() && bytes[le] == b'\r' {
        le += 1;
    }
    if le < bytes.len() && bytes[le] == b'\n' {
        le += 1;
        return (ls, le);
    }
    // End of file without trailing newline: drop the preceding newline if any.
    if ls > 0 && bytes[ls - 1] == b'\n' {
        let mut prev = ls - 1;
        if prev > 0 && bytes[prev - 1] == b'\r' {
            prev -= 1;
        }
        return (prev, le);
    }
    (ls, le)
}

/// Deduplicate and apply non-overlapping byte-span edits to `source`.
/// Returns `(rewritten_text, applied_edits)`. If two edits overlap, the earlier
/// (higher-specificity / first-recorded) edit wins and the conflicting one is
/// dropped so output is always syntactically consistent.
pub fn apply_span_edits(source: &str, mut edits: Vec<SpanEdit>) -> (String, Vec<SpanEdit>) {
    if edits.is_empty() {
        return (source.to_string(), Vec::new());
    }
    // Sort by start ascending, then longer span first so outer deletions win over inner edits.
    edits.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| b.end.cmp(&a.end)));

    let mut accepted: Vec<SpanEdit> = Vec::with_capacity(edits.len());
    let mut last_end = 0usize;
    for edit in edits {
        if edit.start > edit.end || edit.end > source.len() {
            continue;
        }
        if !source.is_char_boundary(edit.start) || !source.is_char_boundary(edit.end) {
            continue;
        }
        if !accepted.is_empty() && edit.start < last_end {
            continue;
        }
        // Skip no-op replacements.
        if &source[edit.start..edit.end] == edit.replacement.as_str() {
            continue;
        }
        last_end = edit.end;
        accepted.push(edit);
    }

    if accepted.is_empty() {
        return (source.to_string(), Vec::new());
    }

    let mut out = String::with_capacity(source.len());
    let mut cursor = 0usize;
    for edit in &accepted {
        out.push_str(&source[cursor..edit.start]);
        out.push_str(&edit.replacement);
        cursor = edit.end;
    }
    out.push_str(&source[cursor..]);
    (out, accepted)
}

/// Generate a standard unified diff with 3 lines of context.
pub fn unified_diff(path: &str, before: &str, after: &str) -> String {
    if before == after {
        return String::new();
    }
    let old_lines: Vec<&str> = split_lines(before);
    let new_lines: Vec<&str> = split_lines(after);
    let ops = diff_lines(&old_lines, &new_lines);
    let hunks = build_hunks(&ops, 3);
    if hunks.is_empty() {
        return String::new();
    }

    let mut out = String::new();
    out.push_str(&format!("--- a/{path}\n"));
    out.push_str(&format!("+++ b/{path}\n"));
    for hunk in hunks {
        out.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            hunk.old_start, hunk.old_len, hunk.new_start, hunk.new_len
        ));
        for line in hunk.lines {
            out.push_str(&line);
            if !line.ends_with('\n') {
                out.push_str("\n\\ No newline at end of file\n");
            }
        }
    }
    out
}

fn split_lines(s: &str) -> Vec<&str> {
    if s.is_empty() {
        return Vec::new();
    }
    s.split_inclusive('\n').collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffOp<'a> {
    Equal(&'a str),
    Delete(&'a str),
    Insert(&'a str),
}

fn diff_lines<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<DiffOp<'a>> {
    // Trim common prefix and suffix to keep the DP small even on large files.
    let mut prefix = 0usize;
    while prefix < old.len() && prefix < new.len() && old[prefix] == new[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < (old.len() - prefix)
        && suffix < (new.len() - prefix)
        && old[old.len() - 1 - suffix] == new[new.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let old_mid = &old[prefix..old.len() - suffix];
    let new_mid = &new[prefix..new.len() - suffix];

    let mut ops = Vec::with_capacity(old.len() + new.len());
    for &l in &old[..prefix] {
        ops.push(DiffOp::Equal(l));
    }

    let m = old_mid.len();
    let n = new_mid.len();
    // Guard against huge middle regions (fallback to block replace if > 4M cells).
    if m.saturating_mul(n) > 4_000_000 {
        for &l in old_mid {
            ops.push(DiffOp::Delete(l));
        }
        for &l in new_mid {
            ops.push(DiffOp::Insert(l));
        }
    } else {
        let cols = n + 1;
        let mut dp = vec![0u32; (m + 1) * cols];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i * cols + j] = if old_mid[i] == new_mid[j] {
                    dp[(i + 1) * cols + (j + 1)] + 1
                } else {
                    dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
                };
            }
        }
        let mut i = 0usize;
        let mut j = 0usize;
        while i < m && j < n {
            if old_mid[i] == new_mid[j] {
                ops.push(DiffOp::Equal(old_mid[i]));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
                ops.push(DiffOp::Delete(old_mid[i]));
                i += 1;
            } else {
                ops.push(DiffOp::Insert(new_mid[j]));
                j += 1;
            }
        }
        while i < m {
            ops.push(DiffOp::Delete(old_mid[i]));
            i += 1;
        }
        while j < n {
            ops.push(DiffOp::Insert(new_mid[j]));
            j += 1;
        }
    }

    for &l in &old[old.len() - suffix..] {
        ops.push(DiffOp::Equal(l));
    }
    ops
}

struct Hunk {
    old_start: usize,
    old_len: usize,
    new_start: usize,
    new_len: usize,
    lines: Vec<String>,
}

fn build_hunks(ops: &[DiffOp<'_>], context: usize) -> Vec<Hunk> {
    // Find indices of non-equal ops.
    let changed: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter_map(|(i, op)| (!matches!(op, DiffOp::Equal(_))).then_some(i))
        .collect();
    if changed.is_empty() {
        return Vec::new();
    }

    // Group changed indices into ranges separated by at most 2 * context equal ops.
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut start = changed[0].saturating_sub(context);
    let mut end = (changed[0] + context + 1).min(ops.len());
    for &idx in &changed[1..] {
        let next_start = idx.saturating_sub(context);
        let next_end = (idx + context + 1).min(ops.len());
        if next_start <= end {
            end = next_end;
        } else {
            ranges.push((start, end));
            start = next_start;
            end = next_end;
        }
    }
    ranges.push((start, end));

    // Precompute 1-based line numbers before each op.
    let mut old_line = vec![1usize; ops.len() + 1];
    let mut new_line = vec![1usize; ops.len() + 1];
    for (i, op) in ops.iter().enumerate() {
        old_line[i + 1] = old_line[i] + usize::from(!matches!(op, DiffOp::Insert(_)));
        new_line[i + 1] = new_line[i] + usize::from(!matches!(op, DiffOp::Delete(_)));
    }

    let mut hunks = Vec::with_capacity(ranges.len());
    for (rs, re) in ranges {
        let o_start = old_line[rs];
        let n_start = new_line[rs];
        let o_len = old_line[re] - o_start;
        let n_len = new_line[re] - n_start;
        let mut lines = Vec::with_capacity(re - rs);
        for op in &ops[rs..re] {
            match op {
                DiffOp::Equal(s) => lines.push(format!(" {s}")),
                DiffOp::Delete(s) => lines.push(format!("-{s}")),
                DiffOp::Insert(s) => lines.push(format!("+{s}")),
            }
        }
        hunks.push(Hunk {
            old_start: if o_len == 0 { o_start.saturating_sub(1) } else { o_start },
            old_len: o_len,
            new_start: if n_len == 0 { n_start.saturating_sub(1) } else { n_start },
            new_len: n_len,
            lines,
        });
    }
    hunks
}
