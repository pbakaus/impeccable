//! Spanned CSS parser built directly on `impeccable_html::cascade::csstree::tokenizer`.
//!
//! Produces exact byte spans into the original source string for every style
//! rule, selector prelude, block, and declaration (descending into `@media`,
//! `@supports`, and `@layer` while skipping `@keyframes`, `@font-face`, etc.).

use impeccable_html::cascade::csstree::tokenizer::{
    TokenStream, AT_KEYWORD, CDC, CDO, COLON, COMMENT, FUNCTION, IDENT, LEFT_CURLY_BRACKET,
    LEFT_PARENTHESIS, LEFT_SQUARE_BRACKET, RIGHT_CURLY_BRACKET, RIGHT_PARENTHESIS,
    RIGHT_SQUARE_BRACKET, SEMICOLON, WHITESPACE,
};

#[derive(Debug, Clone)]
pub struct CssDeclSpan {
    /// Byte span of the full declaration including its trailing `;` if present
    /// (relative to the whole file when `base_offset` is added).
    pub full_start: usize,
    pub full_end: usize,
    /// Byte span of the property name.
    pub prop_start: usize,
    pub prop_end: usize,
    pub prop_raw: String,
    pub prop_lower: String,
    /// Byte span of the trimmed declaration value (excluding `!important` and `;`).
    pub value_start: usize,
    pub value_end: usize,
    pub value_raw: String,
    pub important: bool,
}

#[derive(Debug, Clone)]
pub struct CssRuleSpan {
    /// Byte span of the full rule (`selector { ... }`).
    pub rule_start: usize,
    pub rule_end: usize,
    /// Byte span of the selector prelude.
    pub selector_start: usize,
    pub selector_end: usize,
    /// Normalized trimmed selector text (comments stripped).
    pub selector: String,
    /// Byte offsets of `{` and `}`.
    pub block_open: usize,
    pub block_close: usize,
    pub decls: Vec<CssDeclSpan>,
}

struct CharByteMap {
    offsets: Vec<usize>,
}

impl CharByteMap {
    fn new(s: &str) -> Self {
        let mut offsets: Vec<usize> = s.char_indices().map(|(b, _)| b).collect();
        offsets.push(s.len());
        Self { offsets }
    }

    fn byte(&self, char_idx: usize) -> usize {
        self.offsets
            .get(char_idx)
            .copied()
            .unwrap_or_else(|| *self.offsets.last().unwrap_or(&0))
    }
}

fn is_opener(ty: u8) -> bool {
    matches!(
        ty,
        LEFT_CURLY_BRACKET | LEFT_PARENTHESIS | LEFT_SQUARE_BRACKET | FUNCTION
    )
}

fn is_closer(ty: u8) -> bool {
    matches!(
        ty,
        RIGHT_CURLY_BRACKET | RIGHT_PARENTHESIS | RIGHT_SQUARE_BRACKET
    )
}

/// Parse a CSS stylesheet slice starting at `base_offset` in the outer file.
pub fn parse_css_rules_spanned(css: &str, base_offset: usize) -> Vec<CssRuleSpan> {
    let mut ts = TokenStream::new(css);
    let map = CharByteMap::new(css);
    let mut rules = Vec::new();
    parse_rule_list(&mut ts, css, &map, base_offset, false, &mut rules);
    rules
}

/// Parse an inline `style="..."` declaration list starting at `base_offset`.
pub fn parse_inline_decls_spanned(style_css: &str, base_offset: usize) -> Vec<CssDeclSpan> {
    let mut ts = TokenStream::new(style_css);
    let map = CharByteMap::new(style_css);
    parse_decl_list(&mut ts, style_css, &map, base_offset, false)
}

fn parse_rule_list(
    ts: &mut TokenStream,
    css: &str,
    map: &CharByteMap,
    base_offset: usize,
    stop_at_rcurly: bool,
    out: &mut Vec<CssRuleSpan>,
) {
    while !ts.eof {
        match ts.token_type {
            WHITESPACE | COMMENT | CDO | CDC | SEMICOLON => {
                ts.next();
            }
            RIGHT_CURLY_BRACKET if stop_at_rcurly => {
                ts.next();
                break;
            }
            AT_KEYWORD => {
                let raw_name = ts.substring(ts.token_start, ts.token_end);
                let name = raw_name.trim_start_matches('@').to_ascii_lowercase();
                ts.next();
                // Skip prelude up to `{` or `;`.
                let mut depth = 0usize;
                while !ts.eof {
                    let ty = ts.token_type;
                    if depth == 0 && (ty == LEFT_CURLY_BRACKET || ty == SEMICOLON) {
                        break;
                    }
                    if is_opener(ty) {
                        depth += 1;
                    } else if is_closer(ty) {
                        depth = depth.saturating_sub(1);
                    }
                    ts.next();
                }
                if ts.token_type == SEMICOLON {
                    ts.next();
                } else if ts.token_type == LEFT_CURLY_BRACKET {
                    ts.next(); // consume `{`
                    if matches!(name.as_str(), "media" | "supports" | "layer") {
                        parse_rule_list(ts, css, map, base_offset, true, out);
                    } else {
                        skip_balanced_block(ts);
                    }
                }
            }
            _ => {
                // Qualified style rule: collect selector prelude until `{`.
                let sel_start_char = ts.token_start;
                let mut sel_end_char = sel_start_char;
                let mut sel_clean = String::new();
                let mut depth = 0usize;
                while !ts.eof {
                    let ty = ts.token_type;
                    if depth == 0 && (ty == LEFT_CURLY_BRACKET || ty == SEMICOLON) {
                        break;
                    }
                    if depth == 0 && stop_at_rcurly && ty == RIGHT_CURLY_BRACKET {
                        break;
                    }
                    if is_opener(ty) {
                        depth += 1;
                    } else if is_closer(ty) {
                        depth = depth.saturating_sub(1);
                    }
                    if ty != COMMENT {
                        let tok_b0 = map.byte(ts.token_start);
                        let tok_b1 = map.byte(ts.token_end);
                        sel_clean.push_str(&css[tok_b0..tok_b1]);
                    }
                    if ty != WHITESPACE && ty != COMMENT {
                        sel_end_char = ts.token_end;
                    }
                    ts.next();
                }
                if ts.token_type == LEFT_CURLY_BRACKET {
                    let block_open = base_offset + map.byte(ts.token_start);
                    ts.next(); // consume `{`
                    let decls = parse_decl_list(ts, css, map, base_offset, true);
                    let block_close = if ts.token_type == RIGHT_CURLY_BRACKET {
                        let c = base_offset + map.byte(ts.token_start);
                        ts.next();
                        c
                    } else {
                        base_offset + css.len()
                    };
                    let rule_start = base_offset + map.byte(sel_start_char);
                    let rule_end = (block_close + 1).min(base_offset + css.len());
                    let selector_start = rule_start;
                    let selector_end = base_offset + map.byte(sel_end_char);
                    let selector = sel_clean.trim().to_string();
                    if !selector.is_empty() {
                        out.push(CssRuleSpan {
                            rule_start,
                            rule_end,
                            selector_start,
                            selector_end,
                            selector,
                            block_open,
                            block_close,
                            decls,
                        });
                    }
                } else if ts.token_type == SEMICOLON {
                    ts.next();
                } else if stop_at_rcurly && ts.token_type == RIGHT_CURLY_BRACKET {
                    ts.next();
                    break;
                }
            }
        }
    }
}

fn skip_balanced_block(ts: &mut TokenStream) {
    let mut depth = 1usize;
    while !ts.eof && depth > 0 {
        match ts.token_type {
            LEFT_CURLY_BRACKET => depth += 1,
            RIGHT_CURLY_BRACKET => depth -= 1,
            _ => {}
        }
        ts.next();
    }
}

fn parse_decl_list(
    ts: &mut TokenStream,
    css: &str,
    map: &CharByteMap,
    base_offset: usize,
    stop_at_rcurly: bool,
) -> Vec<CssDeclSpan> {
    let mut decls = Vec::new();
    while !ts.eof {
        match ts.token_type {
            WHITESPACE | COMMENT | SEMICOLON => {
                ts.next();
            }
            RIGHT_CURLY_BRACKET if stop_at_rcurly => {
                break;
            }
            IDENT => {
                let prop_start_c = ts.token_start;
                let prop_end_c = ts.token_end;
                let prop_b0 = map.byte(prop_start_c);
                let prop_b1 = map.byte(prop_end_c);
                let prop_raw = css[prop_b0..prop_b1].to_string();
                let prop_lower = prop_raw.to_ascii_lowercase();
                ts.next();
                ts.skip_sc();
                if ts.token_type != COLON {
                    // Not a declaration (e.g. nested rule); skip to `;` or `}` at depth 0.
                    skip_to_decl_end(ts, stop_at_rcurly);
                    continue;
                }
                ts.next(); // consume `:`
                ts.skip_sc();

                // Collect tokens of the declaration value until `;` or `}` at depth 0.
                let mut val_tokens: Vec<(u8, usize, usize)> = Vec::new();
                let mut depth = 0usize;
                let mut saw_nested_block = false;
                while !ts.eof {
                    let ty = ts.token_type;
                    if depth == 0 && (ty == SEMICOLON || (stop_at_rcurly && ty == RIGHT_CURLY_BRACKET)) {
                        break;
                    }
                    if ty == LEFT_CURLY_BRACKET {
                        saw_nested_block = true;
                        depth += 1;
                    } else if is_opener(ty) {
                        depth += 1;
                    } else if is_closer(ty) {
                        depth = depth.saturating_sub(1);
                    }
                    val_tokens.push((ty, ts.token_start, ts.token_end));
                    ts.next();
                }

                let full_end_c = if ts.token_type == SEMICOLON {
                    let e = ts.token_end;
                    ts.next();
                    e
                } else {
                    val_tokens
                        .last()
                        .map(|(_, _, e)| *e)
                        .unwrap_or(prop_end_c)
                };

                if saw_nested_block {
                    continue;
                }

                // Strip trailing whitespace/comments and detect `!important`.
                while val_tokens
                    .last()
                    .is_some_and(|(ty, _, _)| *ty == WHITESPACE || *ty == COMMENT)
                {
                    val_tokens.pop();
                }

                let mut important = false;
                if val_tokens.len() >= 2 {
                    let last = val_tokens.last().unwrap();
                    let last_text = &css[map.byte(last.1)..map.byte(last.2)];
                    if last.0 == IDENT && last_text.eq_ignore_ascii_case("important") {
                        // Walk back past optional whitespace to `!`.
                        let mut k = val_tokens.len() - 1;
                        while k > 0
                            && (val_tokens[k - 1].0 == WHITESPACE
                                || val_tokens[k - 1].0 == COMMENT)
                        {
                            k -= 1;
                        }
                        if k > 0 {
                            let bang = val_tokens[k - 1];
                            let bang_text = &css[map.byte(bang.1)..map.byte(bang.2)];
                            if bang_text == "!" {
                                important = true;
                                val_tokens.truncate(k - 1);
                                while val_tokens.last().is_some_and(|(ty, _, _)| {
                                    *ty == WHITESPACE || *ty == COMMENT
                                }) {
                                    val_tokens.pop();
                                }
                            }
                        }
                    }
                }

                let (val_start_b, val_end_b) = match (val_tokens.first(), val_tokens.last()) {
                    (Some(first), Some(last)) => (map.byte(first.1), map.byte(last.2)),
                    _ => (prop_b1, prop_b1),
                };

                let value_raw = css[val_start_b..val_end_b].trim().to_string();
                decls.push(CssDeclSpan {
                    full_start: base_offset + prop_b0,
                    full_end: base_offset + map.byte(full_end_c),
                    prop_start: base_offset + prop_b0,
                    prop_end: base_offset + prop_b1,
                    prop_raw,
                    prop_lower,
                    value_start: base_offset + val_start_b,
                    value_end: base_offset + val_end_b,
                    value_raw,
                    important,
                });
            }
            _ => {
                skip_to_decl_end(ts, stop_at_rcurly);
            }
        }
    }
    decls
}

fn skip_to_decl_end(ts: &mut TokenStream, stop_at_rcurly: bool) {
    let mut depth = 0usize;
    while !ts.eof {
        let ty = ts.token_type;
        if depth == 0 && ty == SEMICOLON {
            ts.next();
            break;
        }
        if depth == 0 && stop_at_rcurly && ty == RIGHT_CURLY_BRACKET {
            break;
        }
        if is_opener(ty) {
            depth += 1;
        } else if is_closer(ty) {
            depth = depth.saturating_sub(1);
        }
        ts.next();
    }
}
