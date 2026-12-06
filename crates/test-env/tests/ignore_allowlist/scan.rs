//! Finds the `#[ignore]` attributes in one Rust source file and names the test each belongs to.
//!
//! A small tokenizer, not a line match: comments (line, doc and nested block comments) are
//! skipped and string, raw string and character literals are single tokens, so a mention of
//! `#[ignore]` in prose or inside a fixture string is never taken for an attribute, and a
//! reason that runs over several lines is read whole. An ignore attribute is one of:
//!
//! - `#[ignore]` (the reason is "(no reason given)");
//! - `#[ignore = "reason"]`;
//! - `#[cfg_attr(<condition>, ignore ...)]`: a conditional ignore is still an ignore.
//!
//! The test is the next `fn <name>` after the attribute. An attribute with no `fn` after it in
//! the file has no name, and the check refuses it.

/// One ignore attribute.
pub struct Ignore {
    /// The test fn the attribute belongs to; `None` when no `fn` follows it.
    pub name: Option<String>,
    /// The 1-based line of the attribute's `#`.
    pub line: usize,
    /// The reason as written, on one line.
    pub reason: String,
}

#[derive(Debug, PartialEq)]
enum Kind {
    Ident(String),
    Punct(char),
    /// A string literal's text, escapes resolved, whitespace runs collapsed to one space.
    Str(String),
    /// A number, character or lifetime: nothing this scanner reads.
    Other,
}

struct Token {
    kind: Kind,
    line: usize,
}

/// Every ignore attribute in `text`, in order.
pub fn ignores_in(text: &str) -> Vec<Ignore> {
    let tokens = tokenize(text);
    let mut found = Vec::new();
    let mut i = 0;
    while i + 1 < tokens.len() {
        if tokens[i].kind != Kind::Punct('#') || tokens[i + 1].kind != Kind::Punct('[') {
            i += 1;
            continue;
        }
        let Some(close) = closing_bracket(&tokens, i + 1) else {
            // An attribute that never closes does not compile; keep reading the rest of the
            // file rather than stop, so no later ignore is missed.
            i += 1;
            continue;
        };
        if let Some(reason) = ignore_reason(&tokens[i + 2..close]) {
            found.push(Ignore {
                name: next_fn_name(&tokens[close..]),
                line: tokens[i].line,
                reason,
            });
        }
        i = close + 1;
    }
    found
}

/// The index of the `]` that closes the `[` at `open`.
fn closing_bracket(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (j, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            Kind::Punct('[') => depth += 1,
            Kind::Punct(']') => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
    }
    None
}

/// The reason, when the attribute body `attr` (between `#[` and `]`) is an ignore.
fn ignore_reason(attr: &[Token]) -> Option<String> {
    let ident = |t: &Token, s: &str| matches!(&t.kind, Kind::Ident(x) if x == s);
    let first = attr.first()?;
    if ident(first, "ignore") {
        return Some(match attr.get(1..) {
            Some([]) => "(no reason given)".to_string(),
            Some([eq, value, ..]) if eq.kind == Kind::Punct('=') => match &value.kind {
                Kind::Str(s) => s.clone(),
                _ => "(the reason is not a string literal)".to_string(),
            },
            // `#[ignore(...)]` or another shape rustc rejects: still reported, never missed.
            _ => "(an ignore attribute of an unknown shape)".to_string(),
        });
    }
    if ident(first, "cfg_attr") {
        let at = attr.iter().position(|t| ident(t, "ignore"))?;
        let given = match (attr.get(at + 1), attr.get(at + 2)) {
            (
                Some(eq),
                Some(Token {
                    kind: Kind::Str(s), ..
                }),
            ) if eq.kind == Kind::Punct('=') => s.clone(),
            _ => "(no reason given)".to_string(),
        };
        return Some(format!("conditional ignore: {given}"));
    }
    None
}

/// The name after the first `fn` in `rest`; `None` when there is no `fn` or no name after it
/// (a `fn $name` inside a macro has no name the list could hold).
fn next_fn_name(rest: &[Token]) -> Option<String> {
    let at = rest
        .iter()
        .position(|t| matches!(&t.kind, Kind::Ident(x) if x == "fn"))?;
    match &rest.get(at + 1)?.kind {
        Kind::Ident(name) => Some(name.strip_prefix("r#").unwrap_or(name).to_string()),
        _ => None,
    }
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Splits `text` into tokens, dropping whitespace and comments.
fn tokenize(text: &str) -> Vec<Token> {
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
                let name: String = s[i..k].iter().collect();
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

#[test]
fn the_tokenizer_keeps_lines_across_strings_and_comments() {
    let text = "/* a\n b */\nlet x = \"one\ntwo\";\n#[ignore]\nfn t() {}\n";
    let found = ignores_in(text);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].line, 5);
    assert_eq!(found[0].name.as_deref(), Some("t"));
}

#[test]
fn an_escaped_quote_character_does_not_open_a_string() {
    let found = ignores_in("let q = '\\'';\nlet d = '\"';\n#[ignore]\nfn after_quotes() {}\n");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name.as_deref(), Some("after_quotes"));
}

#[test]
fn an_attribute_that_never_closes_does_not_hide_a_later_ignore() {
    let found = ignores_in("#[cfg(test\nfn broken() {}\n#[ignore]\nfn later() {}\n");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name.as_deref(), Some("later"));
}

#[test]
fn an_escaped_double_quote_character_does_not_open_a_string() {
    let found =
        ignores_in("let q = '\\\"';\n#[ignore]\nfn after_an_escaped_quote() {}\nlet e = \"\";\n");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name.as_deref(), Some("after_an_escaped_quote"));
}
