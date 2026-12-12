//! Minimal JSONC normalizer shared across config-file readers and writers.
//!
//! Strips an optional UTF-8 BOM, `//` line comments, `/* ... */` block comments,
//! and trailing commas before `}` or `]` — strictly outside JSON strings.
//! Unterminated block comments return an error so broken files are never
//! silently truncated.

/// Strip a leading UTF-8 BOM (`\u{feff}`), if present.
pub fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// True when `bytes` is empty or contains only an optional UTF-8 BOM and ASCII
/// whitespace.
pub fn is_blank_bytes(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    bytes.iter().all(|b| b.is_ascii_whitespace())
}

/// Strip `//` and `/* */` comments plus trailing commas outside JSON strings.
///
/// Returns `(normalized_json, had_jsonc)` where `had_jsonc` is `true` if any
/// comment or trailing comma was removed. Returns `Err` if a block comment is
/// unterminated.
pub fn strip_jsonc(text: &str) -> Result<(String, bool), &'static str> {
    let text = strip_bom(text);
    // Pass 1: strip `//` and `/* ... */` comments outside JSON strings.
    let mut no_comments = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let (mut in_string, mut escaped, mut changed) = (false, false, false);
    while let Some(ch) = chars.next() {
        if in_string {
            no_comments.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match (ch, chars.peek()) {
            ('"', _) => {
                in_string = true;
                no_comments.push(ch);
            }
            ('/', Some('/')) => {
                changed = true;
                while let Some(&c) = chars.peek() {
                    if c == '\r' || c == '\n' {
                        break;
                    }
                    chars.next();
                }
            }
            ('/', Some('*')) => {
                changed = true;
                chars.next();
                let mut closed = false;
                let mut prev = '\0';
                for c in chars.by_ref() {
                    if prev == '*' && c == '/' {
                        closed = true;
                        break;
                    }
                    prev = c;
                }
                if !closed {
                    return Err("unterminated block comment");
                }
                no_comments.push(' ');
            }
            _ => no_comments.push(ch),
        }
    }

    // Pass 2: strip single trailing commas before `}` or `]` outside strings.
    let mut out = String::with_capacity(no_comments.len());
    let bytes = no_comments.as_bytes();
    let (mut in_string, mut escaped) = (false, false);
    let mut last_sig: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let ch = no_comments[i..].chars().next().unwrap();
        let len = ch.len_utf8();
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
                last_sig = Some(b'"');
            }
            i += len;
            continue;
        }
        if ch == '"' {
            in_string = true;
            out.push(ch);
            i += len;
            continue;
        }
        if ch == ',' {
            let mut j = i + len;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let after_value = !matches!(last_sig, None | Some(b'{') | Some(b'[') | Some(b','));
            if after_value && j < bytes.len() && matches!(bytes[j], b'}' | b']') {
                changed = true;
                i += len;
                continue;
            }
        }
        if !ch.is_ascii_whitespace() {
            last_sig = Some(bytes[i]);
        }
        out.push(ch);
        i += len;
    }

    Ok((out, changed))
}

/// True when `text` contains at least one `//` or `/*` comment outside JSON strings.
pub fn has_comments(text: &str) -> bool {
    let text = strip_bom(text);
    let mut chars = text.chars().peekable();
    let (mut in_string, mut escaped) = (false, false);
    while let Some(ch) = chars.next() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match (ch, chars.peek()) {
            ('"', _) => in_string = true,
            ('/', Some('/' | '*')) => return true,
            _ => {}
        }
    }
    false
}

#[derive(Clone, Copy)]
struct EntrySpan {
    key_start: usize,
    val_start: usize,
    val_end: usize,
    comma_before: Option<usize>,
    comma_after: Option<usize>,
}

fn next_sig(bytes: &[u8], mut i: usize) -> Option<usize> {
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'/' {
                i += 2;
                while i < bytes.len() && !matches!(bytes[i], b'\r' | b'\n') {
                    i += 1;
                }
                continue;
            }
            if bytes[i + 1] == b'*' {
                i += 2;
                let mut closed = false;
                while i + 1 < bytes.len() {
                    if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        i += 2;
                        closed = true;
                        break;
                    }
                    i += 1;
                }
                if !closed {
                    return None;
                }
                continue;
            }
        }
        return Some(i);
    }
    None
}

fn skip_string(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut i = start + 1;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        i += 1;
        if escaped {
            escaped = false;
        } else if b == b'\\' {
            escaped = true;
        } else if b == b'"' {
            return Some(i);
        }
    }
    None
}

fn skip_value(bytes: &[u8], start: usize) -> Option<usize> {
    let i = next_sig(bytes, start)?;
    match bytes[i] {
        b'"' => skip_string(bytes, i),
        b'{' => {
            let (_, end) = find_compound_bounds(bytes, i, b'{', b'}')?;
            Some(end + 1)
        }
        b'[' => {
            let (_, end) = find_compound_bounds(bytes, i, b'[', b']')?;
            Some(end + 1)
        }
        _ => {
            let mut j = i;
            while j < bytes.len()
                && !bytes[j].is_ascii_whitespace()
                && !matches!(bytes[j], b',' | b'}' | b']' | b'/')
            {
                j += 1;
            }
            (j > i).then_some(j)
        }
    }
}

fn find_compound_bounds(bytes: &[u8], start: usize, open: u8, close: u8) -> Option<(usize, usize)> {
    if bytes.get(start) != Some(&open) {
        return None;
    }
    let mut depth = 0usize;
    let mut i = start;
    while let Some(pos) = next_sig(bytes, i) {
        let b = bytes[pos];
        if b == b'"' {
            i = skip_string(bytes, pos)?;
            continue;
        }
        if b == open {
            depth += 1;
        } else if b == close {
            depth -= 1;
            if depth == 0 {
                return Some((start, pos));
            }
        }
        i = pos + 1;
    }
    None
}

fn scan_object_entries(
    text: &str,
    obj_start: usize,
    obj_end: usize,
) -> Option<Vec<(String, EntrySpan)>> {
    let bytes = text.as_bytes();
    let mut entries = Vec::new();
    let mut i = obj_start + 1;
    let mut prev_comma: Option<usize> = None;
    loop {
        let pos = next_sig(bytes, i)?;
        if pos >= obj_end {
            return (pos == obj_end).then_some(entries);
        }
        if bytes[pos] != b'"' {
            return None;
        }
        let key_end = skip_string(bytes, pos)?;
        let raw_key = &text[pos + 1..key_end - 1];
        // Bail out on escaped keys so we never misidentify a key.
        if raw_key.contains('\\') {
            return None;
        }
        let colon = next_sig(bytes, key_end)?;
        if colon >= obj_end || bytes[colon] != b':' {
            return None;
        }
        let val_start = next_sig(bytes, colon + 1)?;
        if val_start >= obj_end {
            return None;
        }
        let val_end = skip_value(bytes, val_start)?;
        let after = next_sig(bytes, val_end)?;
        let comma_after = if after < obj_end && bytes[after] == b',' {
            Some(after)
        } else {
            None
        };
        entries.push((
            raw_key.to_string(),
            EntrySpan {
                key_start: pos,
                val_start,
                val_end,
                comma_before: prev_comma,
                comma_after,
            },
        ));
        if let Some(c) = comma_after {
            prev_comma = Some(c);
            i = c + 1;
        } else if after == obj_end {
            return Some(entries);
        } else {
            return None;
        }
    }
}

fn indent_multiline(json: &str, indent: &str) -> String {
    let mut out = String::with_capacity(json.len() + 32);
    for (idx, line) in json.lines().enumerate() {
        if idx > 0 {
            out.push('\n');
            out.push_str(indent);
        }
        out.push_str(line);
    }
    out
}

/// Upsert (`Some(pretty_json)`) or remove (`None`) `doc[section][key]` in place
/// inside a JSONC document while preserving all `//` and `/* */` comments.
///
/// Returns `None` if the document layout cannot be safely spliced in place;
/// callers should verify the result by re-parsing and comparing against the
/// expected JSON value.
pub fn splice_nested_object_entry(
    text: &str,
    section: &str,
    key: &str,
    value_json: Option<&str>,
) -> Option<String> {
    let bytes = text.as_bytes();
    let bom_len = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let first = next_sig(bytes, bom_len);
    let Some(root_start) = first else {
        // Comment-only or blank file: append a fresh object after existing comments.
        let Some(val) = value_json else {
            return Some(text.to_string());
        };
        let mut out = text.to_string();
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        let indented = indent_multiline(val, "    ");
        out.push_str(&format!(
            "{{\n  \"{section}\": {{\n    \"{key}\": {indented}\n  }}\n}}\n"
        ));
        return Some(out);
    };
    let (root_start, root_end) = find_compound_bounds(bytes, root_start, b'{', b'}')?;
    // Reject trailing non-comment tokens after root object.
    if next_sig(bytes, root_end + 1).is_some() {
        return None;
    }
    let root_entries = scan_object_entries(text, root_start, root_end)?;

    if let Some((_, sec_span)) = root_entries.iter().find(|(k, _)| k == section) {
        let (sec_start, sec_end) = find_compound_bounds(bytes, sec_span.val_start, b'{', b'}')?;
        let sec_entries = scan_object_entries(text, sec_start, sec_end)?;
        if let Some((_, entry)) = sec_entries.iter().find(|(k, _)| k == key) {
            match value_json {
                Some(val) => {
                    let indented = indent_multiline(val, "    ");
                    let mut out = String::with_capacity(text.len() + indented.len());
                    out.push_str(&text[..entry.val_start]);
                    out.push_str(&indented);
                    out.push_str(&text[entry.val_end..]);
                    return Some(out);
                }
                None => {
                    let mut out = String::with_capacity(text.len());
                    let line_start = text[..entry.key_start]
                        .rfind('\n')
                        .map_or(entry.key_start, |nl| {
                            if text[nl + 1..entry.key_start]
                                .bytes()
                                .all(|b| b.is_ascii_whitespace())
                            {
                                nl + 1
                            } else {
                                entry.key_start
                            }
                        });
                    if let Some(comma) = entry.comma_after {
                        let mut end = comma + 1;
                        if text.as_bytes().get(end) == Some(&b'\r') {
                            end += 1;
                        }
                        if text.as_bytes().get(end) == Some(&b'\n') {
                            end += 1;
                        }
                        out.push_str(&text[..line_start]);
                        out.push_str(&text[end..]);
                    } else if let Some(comma) = entry.comma_before {
                        let mut end = entry.val_end;
                        if text.as_bytes().get(end) == Some(&b'\r') {
                            end += 1;
                        }
                        if text.as_bytes().get(end) == Some(&b'\n') {
                            end += 1;
                        }
                        let entry_start = line_start.max(comma + 1);
                        out.push_str(&text[..comma]);
                        out.push_str(&text[comma + 1..entry_start]);
                        out.push_str(&text[end..]);
                    } else {
                        let mut end = entry.val_end;
                        if text.as_bytes().get(end) == Some(&b'\r') {
                            end += 1;
                        }
                        if text.as_bytes().get(end) == Some(&b'\n') {
                            end += 1;
                        }
                        out.push_str(&text[..line_start]);
                        out.push_str(&text[end..]);
                    }
                    return Some(out);
                }
            }
        }
        // Key absent inside existing section object.
        let Some(val) = value_json else {
            return Some(text.to_string());
        };
        let indented = indent_multiline(val, "    ");
        let insertion = format!("    \"{key}\": {indented}\n  ");
        let mut out = String::with_capacity(text.len() + insertion.len() + 8);
        if let Some((_, last)) = sec_entries.last() {
            if last.comma_after.is_none() {
                // Insert the separating comma immediately after the last entry's
                // value so any `//` comment before `}` never swallows the comma.
                out.push_str(&text[..last.val_end]);
                out.push(',');
                let between = &text[last.val_end..sec_end];
                out.push_str(between);
                if !between.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str(&insertion);
                out.push_str(&text[sec_end..]);
            } else {
                let before_close = &text[..sec_end];
                out.push_str(before_close);
                if !before_close.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str(&insertion);
                out.push_str(&text[sec_end..]);
            }
        } else {
            out.push_str(&text[..sec_end]);
            if !text[..sec_end].ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&insertion);
            out.push_str(&text[sec_end..]);
        }
        return Some(out);
    }

    // Section absent in root object.
    let Some(val) = value_json else {
        return Some(text.to_string());
    };
    let indented = indent_multiline(val, "    ");
    let insertion = format!("  \"{section}\": {{\n    \"{key}\": {indented}\n  }}\n");
    let mut out = String::with_capacity(text.len() + insertion.len() + 8);
    if let Some((_, last)) = root_entries.last() {
        if last.comma_after.is_none() {
            out.push_str(&text[..last.val_end]);
            out.push(',');
            let between = &text[last.val_end..root_end];
            out.push_str(between);
            if !between.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&insertion);
            out.push_str(&text[root_end..]);
        } else {
            let before_close = &text[..root_end];
            out.push_str(before_close);
            if !before_close.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&insertion);
            out.push_str(&text[root_end..]);
        }
    } else {
        out.push_str(&text[..root_end]);
        if !text[..root_end].ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&insertion);
        out.push_str(&text[root_end..]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_comments_and_trailing_commas_outside_strings_only() {
        let input = "\u{feff}{\n  // line comment\n  \"url\": \"http://a//b\",\n  /* block */ \"tricky\": \"/* no */\\\"//,}\",\n  \"arr\": [1, 2,],\n}\n";
        let (clean, changed) = strip_jsonc(input).unwrap();
        assert!(changed);
        assert!(clean.contains("\"url\": \"http://a//b\""));
        assert!(clean.contains("\"tricky\": \"/* no */\\\"//,}\""));
        assert!(clean.contains("[1, 2]"));
        assert!(!clean.contains(",]"));
        assert!(!clean.contains(",\n}"));
    }

    #[test]
    fn plain_json_reports_unchanged() {
        let (clean, changed) = strip_jsonc("{\"a\": [1, 2]}").unwrap();
        assert!(!changed);
        assert_eq!(clean, "{\"a\": [1, 2]}");
    }

    #[test]
    fn unterminated_block_comment_is_rejected() {
        assert!(strip_jsonc("{ /* oops ").is_err());
    }

    #[test]
    fn lone_or_double_commas_stay_invalid() {
        assert_eq!(strip_jsonc("{\"a\": 1,,}").unwrap().0, "{\"a\": 1,,}");
        assert_eq!(strip_jsonc("{,}").unwrap().0, "{,}");
        assert_eq!(strip_jsonc("[,]").unwrap().0, "[,]");
    }

    #[test]
    fn cr_only_line_comments_preserve_following_json() {
        let input = "// servers\r{\"mcpServers\":{\"mine\":{\"command\":\"mine\"}}}";
        let (clean, changed) = strip_jsonc(input).unwrap();
        assert!(changed);
        assert_eq!(clean, "\r{\"mcpServers\":{\"mine\":{\"command\":\"mine\"}}}");
        let spliced = splice_nested_object_entry(
            input,
            "mcpServers",
            "impeccable",
            Some("{\"command\":\"/x/mcp\"}"),
        )
        .unwrap();
        assert!(spliced.starts_with("// servers\r"), "{spliced}");
        let (stripped, _) = strip_jsonc(&spliced).unwrap();
        assert!(stripped.contains("\"mine\""), "{stripped}");
        assert!(stripped.contains("\"impeccable\""), "{stripped}");
    }

    #[test]
    fn blank_bytes_accepts_empty_whitespace_and_bom() {
        assert!(is_blank_bytes(b""));
        assert!(is_blank_bytes(b" \t\r\n "));
        assert!(is_blank_bytes("\u{feff}\n ".as_bytes()));
        assert!(!is_blank_bytes(b"{}"));
    }
}
