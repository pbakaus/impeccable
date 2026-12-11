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
                    if c == '\n' {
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
    fn blank_bytes_accepts_empty_whitespace_and_bom() {
        assert!(is_blank_bytes(b""));
        assert!(is_blank_bytes(b" \t\r\n "));
        assert!(is_blank_bytes("\u{feff}\n ".as_bytes()));
        assert!(!is_blank_bytes(b"{}"));
    }
}
