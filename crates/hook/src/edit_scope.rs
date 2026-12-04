//! Extracts the verified pre-edit text and 1-based changed line ranges for a
//! PostToolUse edit event across harnesses (Claude Code `tool_response`,
//! Codex/Copilot/VS Code `apply_patch`, and `tool_input` `old`/`new` edits).
//!
//! Conservative by design: an unverified or ambiguous payload returns an empty
//! [`EditScope`] so the hook fails open rather than silently dropping slop.

use impeccable_core::js;
use serde_json::{Map, Value};

use crate::hook_lib::{parse_github_tool_args, Runtime};
use crate::util::{obj_field, str_field_any};

pub const MAX_SCOPE_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EditScope {
    /// Verified pre-edit content of the edited file, when reconstructed and
    /// proven consistent with `post_content` currently on disk.
    pub original: Option<String>,
    /// Merged, sorted 1-based inclusive line ranges `(start, end)` in
    /// `post_content` that the edit modified or inserted.
    pub changed_lines: Vec<(usize, usize)>,
}

impl EditScope {
    pub fn line_overlaps(&self, line: f64) -> bool {
        line_in_ranges(line, &self.changed_lines)
    }
}

pub fn line_in_ranges(line: f64, ranges: &[(usize, usize)]) -> bool {
    if !line.is_finite() || line < 1.0 || ranges.is_empty() {
        return false;
    }
    let l = line as usize;
    ranges.iter().any(|&(start, end)| l >= start && l <= end)
}

/// Extract verified pre-edit text and changed line ranges for `file_path`
/// whose post-edit contents on disk are `post_content`.
pub fn extract(
    rt: &Runtime,
    event: &Map<String, Value>,
    harness: &str,
    file_path: &str,
    post_content: &str,
) -> EditScope {
    if post_content.len() > MAX_SCOPE_BYTES {
        return EditScope::default();
    }
    if harness == "claude" && event.get("tool_response").is_some() {
        // When Claude provides tool_response, it is authoritative: a rejected
        // result (userModified, wrong path, mismatched originalFile) must fail
        // open rather than falling through to tool_input replacement.
        return from_claude_tool_response(rt, event, file_path, post_content).unwrap_or_default();
    }
    if let Some(scope) = from_apply_patch(rt, event, file_path, post_content) {
        return scope;
    }
    if let Some(scope) = from_tool_input_replace(event, post_content) {
        return scope;
    }
    EditScope::default()
}

fn same_path(rt: &Runtime, cwd: &str, a: &str, b: &str) -> bool {
    let a = js::trim(a);
    let b = js::trim(b);
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let ra = rt.resolve(&[cwd, a]);
    let rb = rt.resolve(&[cwd, b]);
    if cfg!(windows) {
        ra.eq_ignore_ascii_case(&rb)
    } else {
        ra == rb
    }
}

fn from_claude_tool_response(
    rt: &Runtime,
    event: &Map<String, Value>,
    file_path: &str,
    post_content: &str,
) -> Option<EditScope> {
    let response = event.get("tool_response").and_then(Value::as_object)?;
    let path = response.get("filePath").and_then(Value::as_str)?;
    let cwd = event
        .get("cwd")
        .and_then(Value::as_str)
        .unwrap_or(&rt.proc_cwd);
    if !same_path(rt, cwd, path, file_path) {
        return None;
    }
    if response.get("userModified") == Some(&Value::Bool(true)) {
        return None;
    }
    let tool = event.get("tool_name").and_then(Value::as_str)?;
    match tool {
        "Write" => {
            let kind = response.get("type").and_then(Value::as_str)?;
            if !matches!(kind, "create" | "update") {
                return None;
            }
            let content = response.get("content").and_then(Value::as_str)?;
            if content.len() > MAX_SCOPE_BYTES || content != post_content {
                return None;
            }
            let original = match response.get("originalFile") {
                Some(Value::String(text)) if text.len() <= MAX_SCOPE_BYTES => text.clone(),
                // null on an update may mean "too large", not an empty original.
                Some(Value::Null) if kind == "create" => String::new(),
                _ => return None,
            };
            let changed_lines = if original.is_empty() {
                all_lines(post_content)
            } else {
                diff_changed_lines(&original, post_content)
            };
            Some(EditScope {
                original: Some(original),
                changed_lines,
            })
        }
        "Edit" => {
            let original_opt = match response.get("originalFile") {
                Some(Value::String(text)) if text.len() <= MAX_SCOPE_BYTES => Some(text.as_str()),
                _ => None,
            };
            if let (Some(orig), Some(old), Some(new), Some(replace_all)) = (
                original_opt,
                response.get("oldString").and_then(Value::as_str),
                response.get("newString").and_then(Value::as_str),
                response.get("replaceAll").and_then(Value::as_bool),
            ) {
                if !old.is_empty() && new.len() <= MAX_SCOPE_BYTES && orig.contains(old) {
                    let expected = if replace_all {
                        let occurrences = orig.matches(old).count();
                        let size = orig.len() - occurrences * old.len()
                            + occurrences.saturating_mul(new.len());
                        if size <= MAX_SCOPE_BYTES {
                            Some(orig.replace(old, new))
                        } else {
                            None
                        }
                    } else if orig.matches(old).count() == 1 {
                        Some(orig.replacen(old, new, 1))
                    } else {
                        None
                    };
                    if expected.as_deref() == Some(post_content) {
                        let changed_lines =
                            edit_changed_lines(orig, post_content, old, new, replace_all);
                        return Some(EditScope {
                            original: Some(orig.to_string()),
                            changed_lines,
                        });
                    }
                }
            }
            None
        }
        "MultiEdit" => {
            let orig = match response.get("originalFile") {
                Some(Value::String(text)) if text.len() <= MAX_SCOPE_BYTES => text.as_str(),
                _ => return None,
            };
            let edits = response
                .get("edits")
                .and_then(Value::as_array)
                .or_else(|| {
                    obj_field(event, "tool_input")
                        .and_then(|ti| ti.get("edits"))
                        .and_then(Value::as_array)
                })?;
            if edits.is_empty() {
                return None;
            }
            let mut projected = orig.to_string();
            for edit in edits {
                let obj = edit.as_object()?;
                let old = first_str(obj, &["old_string", "oldString"])?;
                let new = first_str(obj, &["new_string", "newString"])?;
                if old.is_empty() || new.len() > MAX_SCOPE_BYTES {
                    return None;
                }
                let replace_all = obj
                    .get("replace_all")
                    .or_else(|| obj.get("replaceAll"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if replace_all {
                    let count = projected.matches(old).count();
                    if count == 0 {
                        return None;
                    }
                    let size = projected.len() - count * old.len()
                        + count.saturating_mul(new.len());
                    if size > MAX_SCOPE_BYTES {
                        return None;
                    }
                    projected = projected.replace(old, new);
                } else {
                    if projected.matches(old).count() != 1 {
                        return None;
                    }
                    let size = projected.len() - old.len() + new.len();
                    if size > MAX_SCOPE_BYTES {
                        return None;
                    }
                    projected = projected.replacen(old, new, 1);
                }
            }
            if projected != post_content {
                return None;
            }
            Some(EditScope {
                original: Some(orig.to_string()),
                changed_lines: diff_changed_lines(orig, post_content),
            })
        }
        _ => None,
    }
}

fn from_apply_patch(
    rt: &Runtime,
    event: &Map<String, Value>,
    file_path: &str,
    post_content: &str,
) -> Option<EditScope> {
    if event.get("tool_name").and_then(Value::as_str) != Some("apply_patch") {
        return None;
    }
    let command = obj_field(event, "tool_input").and_then(|ti| str_field_any(ti, "command"))?;
    let cwd = event
        .get("cwd")
        .and_then(Value::as_str)
        .unwrap_or(&rt.proc_cwd);

    let patch_lines: Vec<&str> = command.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let mut i = 0;
    while i < patch_lines.len() {
        let line = patch_lines[i];
        if let Some(rest) = line.strip_prefix("*** Add File: ") {
            i += 1;
            while i < patch_lines.len() && !patch_lines[i].starts_with("*** ") {
                i += 1;
            }
            if same_path(rt, cwd, rest, file_path) {
                return Some(EditScope {
                    original: Some(String::new()),
                    changed_lines: all_lines(post_content),
                });
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("*** Update File: ") {
            let mut target = rest;
            i += 1;
            if i < patch_lines.len() {
                if let Some(moved) = patch_lines[i].strip_prefix("*** Move to: ") {
                    target = moved;
                    i += 1;
                }
            }
            let section_start = i;
            while i < patch_lines.len() && !patch_lines[i].starts_with("*** ") {
                i += 1;
            }
            if same_path(rt, cwd, target, file_path) {
                return reverse_apply_update_hunks(&patch_lines[section_start..i], post_content);
            }
            continue;
        }
        i += 1;
    }
    None
}

struct PatchHunk<'a> {
    pre: Vec<&'a str>,
    post: Vec<&'a str>,
    added_offsets: Vec<usize>,
}

fn reverse_apply_update_hunks(section: &[&str], post_content: &str) -> Option<EditScope> {
    let mut hunks: Vec<PatchHunk<'_>> = Vec::new();
    let mut cur: Option<PatchHunk<'_>> = None;
    for &line in section {
        if line.starts_with("@@") {
            if let Some(h) = cur.take() {
                hunks.push(h);
            }
            cur = Some(PatchHunk {
                pre: Vec::new(),
                post: Vec::new(),
                added_offsets: Vec::new(),
            });
            continue;
        }
        let Some(h) = cur.as_mut() else { continue };
        if let Some(body) = line.strip_prefix(' ') {
            h.pre.push(body);
            h.post.push(body);
        } else if let Some(body) = line.strip_prefix('-') {
            h.pre.push(body);
        } else if let Some(body) = line.strip_prefix('+') {
            h.added_offsets.push(h.post.len());
            h.post.push(body);
        }
    }
    if let Some(h) = cur {
        hunks.push(h);
    }
    if hunks.is_empty() {
        return None;
    }

    let line_ending = if post_content.contains("\r\n") { "\r\n" } else { "\n" };
    let trailing_nl = post_content.ends_with('\n');
    let raw_post_lines: Vec<&str> = if post_content.is_empty() {
        Vec::new()
    } else {
        let trimmed = post_content
            .strip_suffix("\r\n")
            .or_else(|| post_content.strip_suffix('\n'))
            .unwrap_or(post_content);
        trimmed.split('\n').map(|l| l.trim_end_matches('\r')).collect()
    };

    let mut orig_lines: Vec<&str> = Vec::with_capacity(raw_post_lines.len());
    let mut changed = Vec::new();
    let mut cursor = 0usize;
    for hunk in &hunks {
        // A hunk with no post-edit lines (pure deletion with zero context)
        // cannot be located unambiguously in the post-edit file.
        if hunk.post.is_empty() {
            return None;
        }
        let matches = find_subslice_all(&raw_post_lines, &hunk.post, cursor);
        if matches.len() != 1 {
            return None;
        }
        let pos = matches[0];
        orig_lines.extend_from_slice(&raw_post_lines[cursor..pos]);
        orig_lines.extend_from_slice(&hunk.pre);
        for &offset in &hunk.added_offsets {
            let line_no = pos + offset + 1;
            changed.push((line_no, line_no));
        }
        cursor = pos + hunk.post.len();
    }
    orig_lines.extend_from_slice(&raw_post_lines[cursor..]);

    let mut original = orig_lines.join(line_ending);
    if trailing_nl && !orig_lines.is_empty() {
        original.push_str(line_ending);
    }
    if original.len() > MAX_SCOPE_BYTES {
        return None;
    }
    Some(EditScope {
        original: Some(original),
        changed_lines: merge_ranges(changed),
    })
}

fn find_subslice_all(haystack: &[&str], needle: &[&str], start: usize) -> Vec<usize> {
    if needle.is_empty() || start + needle.len() > haystack.len() {
        return vec![];
    }
    let mut out = Vec::new();
    for i in start..=(haystack.len() - needle.len()) {
        if &haystack[i..i + needle.len()] == needle {
            out.push(i);
        }
    }
    out
}

fn from_tool_input_replace(event: &Map<String, Value>, post_content: &str) -> Option<EditScope> {
    let mut sources: Vec<Map<String, Value>> = Vec::new();
    if let Some(ti) = obj_field(event, "tool_input") {
        sources.push(ti.clone());
    }
    if event.contains_key("toolArgs") {
        let parsed = parse_github_tool_args(event.get("toolArgs"));
        if !parsed.is_empty() {
            sources.push(parsed);
        }
    }
    for input in &sources {
        let old = first_str(
            input,
            &["old_string", "oldString", "old_str", "TargetContent", "target"],
        );
        let new = first_str(
            input,
            &[
                "new_string",
                "newString",
                "new_str",
                "ReplacementContent",
                "replacement",
            ],
        );
        if let (Some(old), Some(new)) = (old, new) {
            let replace_all = input
                .get("replace_all")
                .or_else(|| input.get("replaceAll"))
                .or_else(|| input.get("AllowMultiple"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if replace_all || old.is_empty() || new.is_empty() || old == new {
                continue;
            }
            if post_content.matches(new).count() != 1 {
                continue;
            }
            let pos = post_content.find(new)?;
            let orig_len = post_content.len() - new.len() + old.len();
            if orig_len > MAX_SCOPE_BYTES {
                continue;
            }
            let original = format!(
                "{}{}{}",
                &post_content[..pos],
                old,
                &post_content[pos + new.len()..]
            );
            if original.matches(old).count() != 1 {
                continue;
            }
            let changed_lines = edit_changed_lines(&original, post_content, old, new, false);
            return Some(EditScope {
                original: Some(original),
                changed_lines,
            });
        }
    }
    None
}

fn first_str<'a>(map: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| str_field_any(map, k))
}

/// 1-based line range covering the entire file (empty when `text` is empty).
pub fn all_lines(text: &str) -> Vec<(usize, usize)> {
    if text.is_empty() {
        return vec![];
    }
    let count = line_count(text);
    if count == 0 {
        vec![]
    } else {
        vec![(1, count)]
    }
}

fn line_count(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let trimmed = text.strip_suffix('\n').unwrap_or(text);
    trimmed.bytes().filter(|&b| b == b'\n').count() + 1
}

fn line_number_at(text: &str, byte_offset: usize) -> usize {
    let clamped = byte_offset.min(text.len());
    text.as_bytes()[..clamped]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

/// Split `s` into lines keeping each line's trailing `\n` attached, paired with
/// its byte offset inside `s`.
fn lines_with_offsets(s: &str) -> Vec<(usize, &str)> {
    if s.is_empty() {
        return vec![];
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    for (idx, b) in s.bytes().enumerate() {
        if b == b'\n' {
            out.push((start, &s[start..=idx]));
            start = idx + 1;
        }
    }
    if start < s.len() {
        out.push((start, &s[start..]));
    }
    out
}

/// Narrow `(old, new)` to the byte range within `new` that actually differs from
/// `old`, trimming unchanged leading/trailing context lines.
fn differing_byte_span_in_new(old: &str, new: &str) -> Option<(usize, usize)> {
    if old == new || new.is_empty() {
        return None;
    }
    let old_lines = lines_with_offsets(old);
    let new_lines = lines_with_offsets(new);
    let min_len = old_lines.len().min(new_lines.len());
    let mut prefix = 0usize;
    while prefix < min_len && old_lines[prefix].1 == new_lines[prefix].1 {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while prefix + suffix < min_len
        && old_lines[old_lines.len() - 1 - suffix].1 == new_lines[new_lines.len() - 1 - suffix].1
    {
        suffix += 1;
    }
    if prefix + suffix >= new_lines.len() {
        // Pure line deletion from `old` (every remaining line in `new` matched
        // context). Nothing in `new` was added or modified.
        return None;
    }
    let start = new_lines[prefix].0;
    let last_idx = new_lines.len() - 1 - suffix;
    let (last_start, last_slice) = new_lines[last_idx];
    let mut end = last_start + last_slice.len();
    // Do not include a trailing newline in the span so the line following the
    // edit is not counted as changed.
    if end > start && new.as_bytes()[end - 1] == b'\n' {
        end -= 1;
    }
    Some((start, end))
}

fn edit_changed_lines(
    original: &str,
    post: &str,
    old: &str,
    new: &str,
    replace_all: bool,
) -> Vec<(usize, usize)> {
    let Some((diff_start, diff_end)) = differing_byte_span_in_new(old, new) else {
        return vec![];
    };
    let mut ranges = Vec::new();
    let mut orig_cursor = 0usize;
    let mut post_cursor = 0usize;
    while let Some(rel) = original[orig_cursor..].find(old) {
        let post_match_start = post_cursor + rel;
        let span_start = post_match_start + diff_start;
        let span_end = post_match_start + diff_end;
        let start_line = line_number_at(post, span_start);
        let end_line = line_number_at(post, span_end);
        ranges.push((start_line, end_line));
        orig_cursor += rel + old.len();
        post_cursor = post_match_start + new.len();
        if !replace_all {
            break;
        }
    }
    merge_ranges(ranges)
}

/// Compute 1-based inclusive line ranges in `post` that differ from `original`.
pub fn diff_changed_lines(original: &str, post: &str) -> Vec<(usize, usize)> {
    if original == post || post.is_empty() {
        return vec![];
    }
    let orig_lines: Vec<&str> = lines_with_offsets(original).into_iter().map(|(_, l)| l).collect();
    let post_lines: Vec<&str> = lines_with_offsets(post).into_iter().map(|(_, l)| l).collect();
    let min_len = orig_lines.len().min(post_lines.len());
    let mut prefix = 0usize;
    while prefix < min_len && orig_lines[prefix] == post_lines[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while prefix + suffix < min_len
        && orig_lines[orig_lines.len() - 1 - suffix] == post_lines[post_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }
    if prefix + suffix >= post_lines.len() {
        return vec![];
    }
    let a = &orig_lines[prefix..orig_lines.len() - suffix];
    let b = &post_lines[prefix..post_lines.len() - suffix];
    // For moderate diffs, compute exact LCS hunks so edits at top and bottom of
    // a file do not mark the untouched middle as changed.
    if a.len().saturating_mul(b.len()) <= 200_000 {
        let m = a.len();
        let n = b.len();
        let mut dp = vec![0u32; (m + 1) * (n + 1)];
        let stride = n + 1;
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i * stride + j] = if a[i] == b[j] {
                    dp[(i + 1) * stride + (j + 1)] + 1
                } else {
                    dp[(i + 1) * stride + j].max(dp[i * stride + (j + 1)])
                };
            }
        }
        let mut ranges = Vec::new();
        let (mut i, mut j) = (0usize, 0usize);
        while i < m && j < n {
            if a[i] == b[j] {
                i += 1;
                j += 1;
            } else if dp[(i + 1) * stride + j] >= dp[i * stride + (j + 1)] {
                i += 1;
            } else {
                let line_no = prefix + j + 1;
                ranges.push((line_no, line_no));
                j += 1;
            }
        }
        while j < n {
            let line_no = prefix + j + 1;
            ranges.push((line_no, line_no));
            j += 1;
        }
        return merge_ranges(ranges);
    }
    vec![(prefix + 1, post_lines.len() - suffix)]
}

fn merge_ranges(mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    if ranges.is_empty() {
        return ranges;
    }
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        if let Some(last) = merged.last_mut() {
            if start <= last.1.saturating_add(1) {
                last.1 = last.1.max(end);
                continue;
            }
        }
        merged.push((start, end));
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use impeccable_detect::MissingHtmlEngine;
    use serde_json::json;
    use std::collections::HashMap;

    static HTML: MissingHtmlEngine = MissingHtmlEngine;

    fn test_rt(cwd: &str) -> Runtime<'static> {
        Runtime::new(
            cwd.to_string(),
            HashMap::new(),
            "/impeccable".to_string(),
            "/opt/impeccable",
            &HTML,
        )
    }

    #[test]
    fn claude_edit_narrows_context_lines_to_exact_changed_line() {
        let rt = test_rt("/proj");
        let original = "a\nb\n<h1>Old</h1>\nd\ne\n";
        let post = "a\nb\n<h1>New</h1>\nd\ne\n";
        let event = json!({
            "cwd": "/proj",
            "tool_name": "Edit",
            "tool_response": {
                "filePath": "/proj/hero.html",
                "originalFile": original,
                "oldString": "b\n<h1>Old</h1>\nd\n",
                "newString": "b\n<h1>New</h1>\nd\n",
                "replaceAll": false,
                "userModified": false
            }
        });
        let scope = extract(&rt, event.as_object().unwrap(), "claude", "/proj/hero.html", post);
        assert_eq!(scope.original.as_deref(), Some(original));
        assert_eq!(scope.changed_lines, vec![(3, 3)]);
    }

    #[test]
    fn claude_write_create_and_update() {
        let rt = test_rt("/proj");
        let create = json!({
            "cwd": "/proj",
            "tool_name": "Write",
            "tool_response": {
                "type": "create",
                "filePath": "/proj/new.css",
                "originalFile": null,
                "content": ".a {}\n.b {}\n",
                "userModified": false
            }
        });
        let s1 = extract(&rt, create.as_object().unwrap(), "claude", "/proj/new.css", ".a {}\n.b {}\n");
        assert_eq!(s1.original.as_deref(), Some(""));
        assert_eq!(s1.changed_lines, vec![(1, 2)]);

        let update = json!({
            "cwd": "/proj",
            "tool_name": "Write",
            "tool_response": {
                "type": "update",
                "filePath": "/proj/a.css",
                "originalFile": "l1\nl2\nl3\nl4\nl5\n",
                "content": "l1\nl2-changed\nl3\nl4\nl5-changed\n",
                "userModified": false
            }
        });
        let s2 = extract(
            &rt,
            update.as_object().unwrap(),
            "claude",
            "/proj/a.css",
            "l1\nl2-changed\nl3\nl4\nl5-changed\n",
        );
        assert_eq!(s2.original.as_deref(), Some("l1\nl2\nl3\nl4\nl5\n"));
        assert_eq!(s2.changed_lines, vec![(2, 2), (5, 5)]);
    }

    #[test]
    fn apply_patch_reconstructs_original_and_changed_lines() {
        let rt = test_rt("/proj");
        let patch = "*** Begin Patch\n*** Update File: src/hero.html\n@@\n <body>\n-<h1>Old</h1>\n+<h1>New</h1>\n <p>Stay</p>\n*** End Patch\n";
        let post = "<html>\n<body>\n<h1>New</h1>\n<p>Stay</p>\n</body>\n";
        let event = json!({
            "cwd": "/proj",
            "tool_name": "apply_patch",
            "tool_input": { "command": patch }
        });
        let scope = extract(&rt, event.as_object().unwrap(), "codex", "/proj/src/hero.html", post);
        assert_eq!(
            scope.original.as_deref(),
            Some("<html>\n<body>\n<h1>Old</h1>\n<p>Stay</p>\n</body>\n")
        );
        assert_eq!(scope.changed_lines, vec![(3, 3)]);
    }

    #[test]
    fn apply_patch_fails_open_when_hunk_does_not_match_disk() {
        let rt = test_rt("/proj");
        let patch = "*** Begin Patch\n*** Update File: src/Card.module.css\n@@\n-x\n+y\n*** End Patch\n";
        let post = ".card { border-left: 4px solid #6366f1; border-radius: 8px; }\n";
        let event = json!({
            "cwd": "/proj",
            "tool_name": "apply_patch",
            "tool_input": { "command": patch }
        });
        let scope = extract(&rt, event.as_object().unwrap(), "codex", "/proj/src/Card.module.css", post);
        assert_eq!(scope, EditScope::default());
    }

    #[test]
    fn tool_input_unique_replace_reconstructs_original() {
        let rt = test_rt("/proj");
        let post = "<body>\n<h1>Ship faster</h1>\n<p>Keep</p>\n</body>\n";
        let event = json!({
            "cwd": "/proj",
            "tool_name": "edit",
            "toolArgs": "{\"path\":\"src/hero.html\",\"old_str\":\"<h1>Supercharge</h1>\",\"new_str\":\"<h1>Ship faster</h1>\"}"
        });
        let scope = extract(&rt, event.as_object().unwrap(), "github", "/proj/src/hero.html", post);
        assert_eq!(
            scope.original.as_deref(),
            Some("<body>\n<h1>Supercharge</h1>\n<p>Keep</p>\n</body>\n")
        );
        assert_eq!(scope.changed_lines, vec![(2, 2)]);
    }

    #[test]
    fn formatted_post_content_mismatch_fails_open() {
        let rt = test_rt("/proj");
        let event = json!({
            "cwd": "/proj",
            "tool_name": "Edit",
            "tool_input": {
                "file_path": "/proj/a.css",
                "old_string": "color: blue;",
                "new_string": "color: green;"
            },
            "tool_response": {
                "filePath": "/proj/a.css",
                "originalFile": ".a { color: red; }\n.b { color: blue; }\n",
                "oldString": "color: blue;",
                "newString": "color: green;",
                "replaceAll": false,
                "userModified": false,
                "structuredPatch": [{
                    "oldStart": 1, "oldLines": 2, "newStart": 1, "newLines": 2,
                    "lines": [" .a { color: red; }", "-.b { color: blue; }", "+.b { color: green; }"]
                }]
            }
        });
        // Simulated formatter shifted lines so on-disk content != expected:
        // must fail open rather than filtering against stale structuredPatch ranges
        // or falling back to tool_input replacement.
        let post = ".a {\n  color: red;\n}\n.b { color: green; }\n";
        let scope = extract(&rt, event.as_object().unwrap(), "claude", "/proj/a.css", post);
        assert_eq!(scope, EditScope::default());
    }

    #[test]
    fn rejected_claude_tool_response_does_not_fall_back_to_tool_input() {
        let rt = test_rt("/proj");
        let post = ".a { color: red; }\n.b { color: green; }\n";
        for (user_modified, path) in [(true, "/proj/a.css"), (false, "/proj/other.css")] {
            let event = json!({
                "cwd": "/proj",
                "tool_name": "Edit",
                "tool_input": {
                    "file_path": "/proj/a.css",
                    "old_string": "color: blue;",
                    "new_string": "color: green;"
                },
                "tool_response": {
                    "filePath": path,
                    "originalFile": ".a { color: red; }\n.b { color: blue; }\n",
                    "oldString": "color: blue;",
                    "newString": "color: green;",
                    "replaceAll": false,
                    "userModified": user_modified
                }
            });
            let scope = extract(&rt, event.as_object().unwrap(), "claude", "/proj/a.css", post);
            assert_eq!(scope, EditScope::default());
        }
    }

    #[test]
    fn same_path_normalizes_both_sides_and_rejects_empty() {
        let rt = test_rt("/proj");
        assert!(same_path(&rt, "/proj", "./src/hero.html", "/proj/src/hero.html"));
        assert!(same_path(&rt, "/proj", "/proj/src/../hero.html", "hero.html"));
        assert!(!same_path(&rt, "/proj", "", "/proj"));
        assert!(!same_path(&rt, "/proj", "/proj/a.html", "/proj/b.html"));
    }
}
