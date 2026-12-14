//! Tokens retain source locations; literal contents never become executable tokens.
#[derive(Debug, Clone)]
pub struct Token {
    pub text: String,
    pub literal: Option<String>,
    pub line: usize,
    pub pair: Option<usize>,
}
pub struct Source {
    pub tokens: Vec<Token>,
    pub comments: String,
    bindings: std::cell::OnceCell<Vec<super::values::Binding>>,
    scaled: std::cell::OnceCell<Vec<usize>>,
    declarations: std::cell::OnceCell<Vec<super::context::Declaration>>,
}
impl Source {
    pub fn new(input: &str) -> Self {
        Self::with_language(input, false)
    }
    pub fn with_language(input: &str, swift: bool) -> Self {
        let b = input.as_bytes();
        let mut tokens: Vec<Token> = vec![];
        let mut comments = vec![b' '; b.len()];
        let (mut i, mut line) = (0, 1);
        while i < b.len() {
            if b[i] == b'\n' {
                comments[i] = b'\n';
                line += 1;
                i += 1;
                continue;
            }
            if b[i].is_ascii_whitespace() {
                i += 1;
                continue;
            }
            if b[i..].starts_with(b"//") {
                while i < b.len() && b[i] != b'\n' {
                    comments[i] = b[i];
                    i += 1;
                }
                continue;
            }
            if b[i..].starts_with(b"/*") {
                let mut depth = 1;
                i += 2;
                while i < b.len() && depth > 0 {
                    if b[i..].starts_with(b"/*") {
                        depth += 1;
                        i += 2;
                    } else if b[i..].starts_with(b"*/") {
                        depth -= 1;
                        i += 2;
                    } else {
                        if b[i] == b'\n' {
                            comments[i] = b'\n';
                            line += 1;
                        }
                        i += 1;
                    }
                }
                continue;
            }
            let start = i;
            let token_line = line;
            let mut hashes = 0;
            while i + hashes < b.len() && b[i + hashes] == b'#' {
                hashes += 1;
            }
            let quote = i + hashes;
            if quote < b.len() && (b[quote] == b'"' || (hashes == 0 && b[quote] == b'\'')) {
                let triple = b[quote..].starts_with(b"\"\"\"");
                let count = if triple { 3 } else { 1 };
                i = skip_string(b, quote, count, hashes, swift);
                for j in start..i {
                    if b[j] == b'\n' {
                        comments[j] = b'\n';
                    }
                }
                line += b[start..i].iter().filter(|&&v| v == b'\n').count();
                tokens.push(Token {
                    text: "STRING".into(),
                    literal: input
                        .get(quote + count..i.saturating_sub(count + hashes))
                        .map(str::to_string),
                    line: token_line,
                    pair: None,
                });
                continue;
            }
            if b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'$' {
                i += 1;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
            } else {
                i += 1;
                while i < b.len() && !input.is_char_boundary(i) {
                    i += 1;
                }
            }
            tokens.push(Token {
                text: input[start..i].into(),
                literal: None,
                line: token_line,
                pair: None,
            });
        }
        let mut stack: Vec<usize> = vec![];
        for i in 0..tokens.len() {
            match tokens[i].text.as_str() {
                "(" | "{" | "[" => stack.push(i),
                ")" | "}" | "]" => {
                    if let Some(j) = stack.pop() {
                        let good = matches!(
                            (tokens[j].text.as_str(), tokens[i].text.as_str()),
                            ("(", ")") | ("{", "}") | ("[", "]")
                        );
                        if good {
                            tokens[j].pair = Some(i);
                            tokens[i].pair = Some(j);
                        }
                    }
                }
                _ => {}
            }
        }
        Self {
            tokens,
            comments: String::from_utf8_lossy(&comments).into_owned(),
            bindings: std::cell::OnceCell::new(),
            scaled: std::cell::OnceCell::new(),
            declarations: std::cell::OnceCell::new(),
        }
    }
    pub fn from_tokens(mut tokens: Vec<Token>) -> Self {
        let mut stack = vec![];
        for i in 0..tokens.len() {
            tokens[i].pair = None;
            match tokens[i].text.as_str() {
                "(" | "{" | "[" => stack.push(i),
                ")" | "}" | "]" => {
                    if let Some(j) = stack.pop() {
                        tokens[j].pair = Some(i);
                        tokens[i].pair = Some(j);
                    }
                }
                _ => {}
            }
        }
        Self {
            tokens,
            comments: String::new(),
            bindings: std::cell::OnceCell::new(),
            scaled: std::cell::OnceCell::new(),
            declarations: std::cell::OnceCell::new(),
        }
    }
    pub fn scaled_bindings(&self) -> &[usize] {
        self.scaled
            .get_or_init(|| super::precision::scaled_bindings(self))
    }
    pub fn bindings(&self) -> &[super::values::Binding] {
        self.bindings.get_or_init(|| super::values::bindings(self))
    }
    pub fn declarations(&self) -> &[super::context::Declaration] {
        self.declarations
            .get_or_init(|| super::context::declarations(self))
    }
    pub fn resolved(&self, a: usize, b: usize) -> String {
        super::values::text(self, a, b)
    }
    pub fn at(&self, i: usize) -> &str {
        self.tokens.get(i).map(|t| t.text.as_str()).unwrap_or("")
    }
    pub fn text(&self, a: usize, b: usize) -> String {
        self.tokens[a.min(self.tokens.len())..b.min(self.tokens.len())]
            .iter()
            .map(|t| t.text.as_str())
            .collect()
    }
    pub fn blank_literal(&self, a: usize, b: usize) -> bool {
        a + 1 == b
            && self
                .tokens
                .get(a)
                .and_then(|t| t.literal.as_deref())
                .is_some_and(|v| v.trim().is_empty())
    }
    pub fn close(&self, i: usize) -> Option<usize> {
        self.tokens.get(i)?.pair
    }
    pub fn call(&self, i: usize) -> Option<Call> {
        if !self.at(i).chars().next()?.is_ascii_alphabetic() {
            return None;
        }
        let (mut end, args) = if self.at(i + 1) == "(" {
            let end = self.close(i + 1)? + 1;
            (end, (i + 2, end - 1))
        } else if self.at(i + 1) == "{" {
            (i + 1, (i + 1, i + 1))
        } else {
            return None;
        };
        let mut bodies = vec![];
        loop {
            if self.at(end) == "{" {
                let close = self.close(end)?;
                bodies.push((end + 1, close));
                end = close + 1;
            } else if self.at(end + 1) == ":" && self.at(end + 2) == "{" {
                end += 2;
            } else {
                break;
            }
        }
        Some(Call {
            start: i,
            args,
            bodies,
            end,
        })
    }
    /// Named arguments at this call's own depth, excluding child lambdas.
    pub fn named_range(&self, c: &Call, key: &str, separator: &str) -> Option<(usize, usize)> {
        let mut i = c.args.0;
        while i < c.args.1 {
            if self.at(i) == key && self.at(i + 1) == separator {
                let a = i + 2;
                i = a;
                while i < c.args.1 && self.at(i) != "," {
                    i = self
                        .close(i)
                        .filter(|&end| end > i)
                        .map_or(i + 1, |end| end + 1);
                }
                return Some((a, i));
            }
            i = self
                .close(i)
                .filter(|&end| end > i)
                .map_or(i + 1, |end| end + 1);
        }
        None
    }
    pub fn named(&self, c: &Call, key: &str) -> Option<String> {
        let (a, b) = self.named_range(c, key, "=")?;
        Some(self.resolved(a, b))
    }
    pub fn anchor(&self, c: &Call, key: &str, separator: &str) -> usize {
        self.named_range(c, key, separator)
            .map_or(c.start, |(a, _)| a.saturating_sub(2))
    }
    pub fn calls(&self) -> Vec<Call> {
        (0..self.tokens.len())
            .filter_map(|i| self.call(i))
            .collect()
    }
    pub fn chain(&self, c: &Call) -> Vec<Call> {
        let mut out = vec![];
        let mut end = c.end;
        while self.at(end) == "." {
            let Some(m) = self.call(end + 1) else {
                break;
            };
            end = m.end;
            out.push(m);
        }
        out
    }
}
#[derive(Debug, Clone)]
pub struct Call {
    pub start: usize,
    pub args: (usize, usize),
    pub bodies: Vec<(usize, usize)>,
    pub end: usize,
}
impl Call {
    pub fn args(&self, s: &Source) -> String {
        s.resolved(self.args.0, self.args.1)
    }
    pub fn body(&self, s: &Source) -> String {
        self.bodies.iter().map(|&(a, b)| s.text(a, b)).collect()
    }
}
/// Word boundaries used by platform path segments.
pub fn name_words(name: &str) -> Vec<String> {
    let chars: Vec<_> = name.chars().collect();
    let mut words = vec![];
    let mut word = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let camel = c.is_ascii_uppercase()
            && !word.is_empty()
            && (chars[i - 1].is_ascii_lowercase()
                || chars[i - 1].is_ascii_digit()
                || chars.get(i + 1).is_some_and(|c| c.is_ascii_lowercase()));
        if c == '-' || c == '_' || camel {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            if c == '-' || c == '_' {
                continue;
            }
        }
        word.push(c.to_ascii_lowercase());
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// Only a complete literal value qualifies; computed dimensions remain unknown.
pub fn number(s: &str) -> Option<f64> {
    s.parse().ok().filter(|n: &f64| n.is_finite())
}
// Skip Kotlin interpolation as part of its containing literal, including nested
// quoted strings and lambdas; none of that text is a UI expression.
fn skip_string(b: &[u8], quote: usize, count: usize, hashes: usize, swift: bool) -> usize {
    let mut i = quote + count;
    let end = vec![b[quote]; count];
    let suffix = vec![b'#'; hashes];
    while i < b.len() {
        // Swift multiline strings escape quotes (and raw strings use \#... escapes).
        // Kotlin triple-quoted strings keep backslashes literally.
        if b[i] == b'\\'
            && ((hashes == 0 && (count == 1 || swift))
                || swift && b.get(i + 1..i + 1 + hashes) == Some(suffix.as_slice()))
        {
            i = (i + 2 + hashes).min(b.len());
            continue;
        }
        if b[i..].starts_with(&end) && b.get(i + count..i + count + hashes) == Some(&suffix[..]) {
            return i + count + hashes;
        }
        if hashes == 0 && b[i..].starts_with(b"${") {
            i += 2;
            let mut depth = 1;
            while i < b.len() && depth > 0 {
                if b[i] == b'"' || b[i] == b'\'' {
                    let n = if b[i..].starts_with(b"\"\"\"") { 3 } else { 1 };
                    i = skip_string(b, i, n, 0, swift);
                } else {
                    if b[i] == b'{' {
                        depth += 1;
                    }
                    if b[i] == b'}' {
                        depth -= 1;
                    }
                    i += 1;
                }
            }
            continue;
        }
        i += 1;
    }
    i
}
