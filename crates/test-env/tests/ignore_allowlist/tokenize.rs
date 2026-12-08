//! The tokenizer under the scan: enough of Rust's lexical grammar to tell code from comments
//! and literals. Line, doc and nested block comments and whitespace are dropped; string, raw
//! string, byte and C string literals are one token each (their text kept, for a reason);
//! character literals, lifetimes and numbers are one opaque token each. A raw identifier's
//! `r#` is removed, so `r#ignore` reads as `ignore`.

#[derive(Debug, PartialEq)]
pub enum Kind {
    /// An identifier or keyword, a raw identifier's `r#` removed.
    Ident(String),
    Punct(char),
    /// A string literal's text, escapes resolved, whitespace runs collapsed to one space.
    Str(String),
    /// A number, character or lifetime: nothing this scanner reads.
    Other,
}

pub struct Token {
    pub kind: Kind,
    pub line: usize,
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Splits `text` into tokens, dropping whitespace and comments.
pub fn tokenize(text: &str) -> Vec<Token> {
    let s: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    let mut line = 1;
    while i < s.len() {
        let c = s[i];
        let start_line = line;
        let at = |k: usize| s.get(i + k).copied();
        if c == '\n' {
            line += 1;
            i += 1;
        } else if c.is_whitespace() {
            i += 1;
        } else if c == '/' && at(1) == Some('/') {
            while i < s.len() && s[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && at(1) == Some('*') {
            i = skip_block_comment(&s, i, &mut line);
        } else if c == '"' {
            let (end, text) = read_string(&s, i + 1, &mut line);
            tokens.push(Token {
                kind: Kind::Str(text),
                line: start_line,
            });
            i = end;
        } else if c == '\'' {
            i = skip_char_or_lifetime(&s, i);
            tokens.push(Token {
                kind: Kind::Other,
                line: start_line,
            });
        } else if is_ident_start(c) {
            let mut j = i;
            while j < s.len() && is_ident_char(s[j]) {
                j += 1;
            }
            let word: String = s[i..j].iter().collect();
            let next = s.get(j).copied();
            let prefix = matches!(word.as_str(), "r" | "br" | "cr");
            if prefix && (next == Some('"') || (next == Some('#') && raw_string_follows(&s, j))) {
                let (end, text) = read_raw_string(&s, j, &mut line);
                tokens.push(Token {
                    kind: Kind::Str(text),
                    line: start_line,
                });
                i = end;
            } else if matches!(word.as_str(), "b" | "c") && next == Some('"') {
                let (end, text) = read_string(&s, j + 1, &mut line);
                tokens.push(Token {
                    kind: Kind::Str(text),
                    line: start_line,
                });
                i = end;
            } else if word == "r" && next == Some('#') {
                // A raw identifier, `r#name`.
                let mut k = j + 1;
                while k < s.len() && is_ident_char(s[k]) {
                    k += 1;
                }
                let name: String = s[j + 1..k].iter().collect();
                tokens.push(Token {
                    kind: Kind::Ident(name),
                    line: start_line,
                });
                i = k;
            } else {
                tokens.push(Token {
                    kind: Kind::Ident(word),
                    line: start_line,
                });
                i = j;
            }
        } else if c.is_ascii_digit() {
            while i < s.len() && is_ident_char(s[i]) {
                i += 1;
            }
            tokens.push(Token {
                kind: Kind::Other,
                line: start_line,
            });
        } else {
            tokens.push(Token {
                kind: Kind::Punct(c),
                line: start_line,
            });
            i += 1;
        }
    }
    tokens
}

/// Skips a block comment starting at `i` (`/*`), nested ones included. Returns the index after it.
fn skip_block_comment(s: &[char], mut i: usize, line: &mut usize) -> usize {
    let mut depth = 0usize;
    while i < s.len() {
        if s[i] == '/' && s.get(i + 1) == Some(&'*') {
            depth += 1;
            i += 2;
        } else if s[i] == '*' && s.get(i + 1) == Some(&'/') {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return i;
            }
        } else {
            if s[i] == '\n' {
                *line += 1;
            }
            i += 1;
        }
    }
    i
}

/// After `'` at `i`: a character literal (`'a'`, `'\''`, `'\u{1F600}'`) or a lifetime or label
/// (`'a`, `'static`). Returns the index after it.
fn skip_char_or_lifetime(s: &[char], i: usize) -> usize {
    if s.get(i + 1) == Some(&'\\') {
        // An escaped character literal: skip the escaped character, then up to the quote.
        let mut j = i + 3;
        while j < s.len() && s[j] != '\'' && s[j] != '\n' {
            j += 1;
        }
        return j + 1;
    }
    if s.get(i + 2) == Some(&'\'') {
        return i + 3;
    }
    // A lifetime or label: the quote alone; the name that follows is an ordinary identifier.
    i + 1
}

/// Reads a string body starting just after its opening quote. Returns the index after the
/// closing quote and the text: escapes resolved (a backslash at the end of a line joins the
/// next line without its indentation) and every whitespace run collapsed to one space.
fn read_string(s: &[char], mut i: usize, line: &mut usize) -> (usize, String) {
    let mut out = String::new();
    while i < s.len() {
        match s[i] {
            '"' => return (i + 1, collapse(&out)),
            '\\' => {
                match s.get(i + 1) {
                    Some('\n') => {
                        *line += 1;
                        i += 2;
                        while i < s.len() && s[i].is_whitespace() {
                            if s[i] == '\n' {
                                *line += 1;
                            }
                            i += 1;
                        }
                        continue;
                    }
                    Some('n') | Some('t') | Some('r') => out.push(' '),
                    Some(&other) => out.push(other),
                    None => {}
                }
                i += 2;
            }
            c => {
                if c == '\n' {
                    *line += 1;
                }
                out.push(c);
                i += 1;
            }
        }
    }
    (i, collapse(&out))
}

/// True when `#`s at `j` lead to a `"`: `r#"..."#`, not the raw identifier `r#name`.
fn raw_string_follows(s: &[char], mut j: usize) -> bool {
    while s.get(j) == Some(&'#') {
        j += 1;
    }
    s.get(j) == Some(&'"')
}

/// Reads a raw string whose hashes start at `j` (just after the `r`). Returns the index after
/// it and its text.
fn read_raw_string(s: &[char], mut j: usize, line: &mut usize) -> (usize, String) {
    let mut hashes = 0;
    while s.get(j) == Some(&'#') {
        hashes += 1;
        j += 1;
    }
    j += 1; // the opening quote
    let mut out = String::new();
    while j < s.len() {
        if s[j] == '"' && (1..=hashes).all(|k| s.get(j + k) == Some(&'#')) {
            return (j + 1 + hashes, collapse(&out));
        }
        if s[j] == '\n' {
            *line += 1;
        }
        out.push(s[j]);
        j += 1;
    }
    (j, collapse(&out))
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
