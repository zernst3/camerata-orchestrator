//! Finds the ignore attributes in one Rust source file and names the test each belongs to.
//!
//! A small tokenizer, not a line match: comments (line, doc and nested block comments) are
//! skipped and string, raw string and character literals are single tokens, so a mention of
//! `#[ignore]` in prose or inside a fixture string is never taken for an attribute, and a
//! reason that runs over several lines is read whole. An ignore attribute is one of:
//!
//! - `#[ignore]` (the reason is "(no reason given)");
//! - `#[ignore = "reason"]`;
//! - `#[cfg_attr(<condition>, ignore ...)]`: a conditional ignore is still an ignore;
//! - any of these as an inner attribute (`#![ignore]`) first in a test fn's body;
//! - `r#ignore` and `r#cfg_attr` in any of these places.
//!
//! An outer attribute belongs to the `fn` that follows it directly, after other attributes and
//! qualifiers (`pub`, `async`, `unsafe`, `const`, `extern`). An ignore with anything else
//! between it and a `fn` (a macro argument, a `mod`, a `struct`) has no name, and neither has a
//! test fn whose attribute is a macro meta-variable (`#[$m] fn $n()`, the repeated
//! `$(#[$m])* #[test] $vis fn $n()` and `#[cfg_attr($c, $m)]`), which may be an ignore passed
//! in by the caller. The check refuses both: a test it cannot name cannot have a row.
//!
//! The scan also records each inline `mod name { ... }` around an ignore and each `mod name;`
//! declaration, with or without `#[path = "..."]`, so the check can work out a test's full path.

/// One ignore attribute.
pub struct Ignore {
    /// The test fn the attribute belongs to; `None` when it cannot be tied to a named fn.
    pub name: Option<String>,
    /// The inline modules (`mod name { ... }`) around the attribute, outermost first.
    pub inline_mods: Vec<String>,
    /// The 1-based line of the attribute's `#`.
    pub line: usize,
    /// The reason as written, on one line.
    pub reason: String,
}

/// A `#[path = "<path>"] mod <name>;` declaration.
pub struct PathMod {
    /// The path as written, relative to the declaring file's folder.
    pub path: String,
    /// The inline modules around the declaration, then the declared module's name.
    pub module: Vec<String>,
}

use crate::tokenize::{tokenize, Kind, Token};

/// What one file holds.
pub struct Scan {
    pub ignores: Vec<Ignore>,
    pub path_mods: Vec<PathMod>,
    /// Each plain `mod name;` (no `#[path]`): the inline modules around it, then its name.
    pub child_mods: Vec<Vec<String>>,
}

fn is(token: Option<&Token>, kind: &Kind) -> bool {
    token.is_some_and(|t| &t.kind == kind)
}

fn ident(token: Option<&Token>, word: &str) -> bool {
    matches!(token.map(|t| &t.kind), Some(Kind::Ident(x)) if x == word)
}

/// Every ignore attribute in `text`, in order (for the tests below; the check calls [`scan`]).
fn ignores_in(text: &str) -> Vec<Ignore> {
    scan(text).ignores
}

/// Scans one file.
pub fn scan(text: &str) -> Scan {
    let tokens = tokenize(text);
    let mut out = Scan {
        ignores: Vec::new(),
        path_mods: Vec::new(),
        child_mods: Vec::new(),
    };
    // Inline modules open around the current token: (name, brace depth inside it).
    let mut mods: Vec<(String, usize)> = Vec::new();
    let mut depth = 0usize;
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i].kind {
            Kind::Punct('{') => {
                depth += 1;
                // `mod name {`: the module is open until its closing brace.
                if ident(i.checked_sub(2).and_then(|k| tokens.get(k)), "mod") {
                    if let Some(Kind::Ident(name)) = tokens.get(i - 1).map(|t| &t.kind) {
                        mods.push((name.clone(), depth));
                    }
                }
            }
            Kind::Ident(word) if word == "mod" && is(tokens.get(i + 2), &Kind::Punct(';')) => {
                if let Some(Kind::Ident(name)) = tokens.get(i + 1).map(|t| &t.kind) {
                    let mut module: Vec<String> = mods.iter().map(|(m, _)| m.clone()).collect();
                    module.push(name.clone());
                    // A `#[path]` declaration of this module was recorded by its attribute.
                    if !out.path_mods.iter().any(|p| p.module == module) {
                        out.child_mods.push(module);
                    }
                }
            }
            Kind::Punct('}') => {
                if mods.last().is_some_and(|(_, d)| *d == depth) {
                    mods.pop();
                }
                depth = depth.saturating_sub(1);
            }
            Kind::Punct('#') => {
                let inner = is(tokens.get(i + 1), &Kind::Punct('!'));
                let open = if inner { i + 2 } else { i + 1 };
                if is(tokens.get(open), &Kind::Punct('[')) {
                    // An attribute that never closes does not compile; the rest of the file is
                    // still read, so no later ignore is missed.
                    if let Some(close) = closing_bracket(&tokens, open) {
                        let inline_mods: Vec<String> =
                            mods.iter().map(|(m, _)| m.clone()).collect();
                        attribute(&tokens, i, open, close, inner, inline_mods, &mut out);
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// Reads the attribute `tokens[hash..=close]` (body `tokens[open + 1..close]`).
fn attribute(
    tokens: &[Token],
    hash: usize,
    open: usize,
    close: usize,
    inner: bool,
    inline_mods: Vec<String>,
    out: &mut Scan,
) {
    let body = &tokens[open + 1..close];
    let line = tokens[hash].line;
    if !inner {
        if let Some(path_mod) = path_declaration(body, &tokens[close + 1..], &inline_mods) {
            out.path_mods.push(path_mod);
            return;
        }
        // `#[$m]` or `#[cfg_attr($c, $m)]` on a test fn made by a macro: the caller may pass
        // `ignore` in.
        let meta_variable = matches!(body, [dollar, Token { kind: Kind::Ident(_), .. }] if dollar.kind == Kind::Punct('$'));
        if (meta_variable || cfg_attr_passes_a_meta_variable(body))
            && macro_fn_follows(&tokens[close + 1..])
        {
            out.ignores.push(Ignore {
                name: None,
                inline_mods,
                line,
                reason: "(an attribute passed into a macro as a meta-variable, so it may be an \
                         ignore; the macro makes the test fn)"
                    .to_string(),
            });
            return;
        }
    }
    let Some(reason) = ignore_reason(body) else {
        return;
    };
    let name = if inner {
        enclosing_fn(tokens, hash)
    } else {
        fn_follows(&tokens[close + 1..]).flatten()
    };
    out.ignores.push(Ignore {
        name,
        inline_mods,
        line,
        reason,
    });
}

/// `#[path = "p"]` followed directly by `mod name;`.
fn path_declaration(body: &[Token], rest: &[Token], inline_mods: &[String]) -> Option<PathMod> {
    let [key, eq, Token {
        kind: Kind::Str(path),
        ..
    }] = body
    else {
        return None;
    };
    if !ident(Some(key), "path") || eq.kind != Kind::Punct('=') {
        return None;
    }
    let at = skip_qualifiers(rest);
    if !ident(rest.get(at), "mod") || !is(rest.get(at + 2), &Kind::Punct(';')) {
        return None;
    }
    let Some(Kind::Ident(name)) = rest.get(at + 1).map(|t| &t.kind) else {
        return None;
    };
    let mut module = inline_mods.to_vec();
    module.push(name.clone());
    Some(PathMod {
        path: path.clone(),
        module,
    })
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

/// The index of the first token of `rest` past other attributes and item qualifiers.
fn skip_qualifiers(rest: &[Token]) -> usize {
    let mut j = 0;
    loop {
        let here = rest.get(j);
        if is(here, &Kind::Punct('#')) {
            let open = if is(rest.get(j + 1), &Kind::Punct('!')) {
                j + 2
            } else {
                j + 1
            };
            match closing_bracket(rest, open) {
                Some(close) if is(rest.get(open), &Kind::Punct('[')) => j = close + 1,
                _ => return j,
            }
        } else if ident(here, "pub") && is(rest.get(j + 1), &Kind::Punct('(')) {
            // `pub(crate)`, `pub(in path)`.
            match rest.iter().skip(j).position(|t| t.kind == Kind::Punct(')')) {
                Some(k) => j += k + 1,
                None => return j,
            }
        } else if ["pub", "async", "unsafe", "const", "extern", "default"]
            .iter()
            .any(|w| ident(here, w))
            || matches!(here.map(|t| &t.kind), Some(Kind::Str(_)))
        {
            j += 1;
        } else {
            return j;
        }
    }
}

/// When a `fn` follows `rest` directly: `Some(Some(name))`, or `Some(None)` when its name is
/// not an identifier (`fn $name` in a macro). `None` when something else comes first.
fn fn_follows(rest: &[Token]) -> Option<Option<String>> {
    let at = skip_qualifiers(rest);
    if !ident(rest.get(at), "fn") {
        return None;
    }
    Some(match rest.get(at + 1).map(|t| &t.kind) {
        Some(Kind::Ident(name)) => Some(name.clone()),
        _ => None,
    })
}

/// True when a `fn` follows `rest` inside a macro body, past other attributes, qualifiers and
/// the repetition punctuation `$( ... )*` around them.
fn macro_fn_follows(rest: &[Token]) -> bool {
    let mut j = 0;
    loop {
        j += skip_qualifiers(&rest[j.min(rest.len())..]);
        match rest.get(j).map(|t| &t.kind) {
            // `$vis`, `$async`: a meta-variable the caller fills, read as a qualifier.
            Some(Kind::Punct('$'))
                if matches!(rest.get(j + 1).map(|t| &t.kind), Some(Kind::Ident(_))) =>
            {
                j += 2
            }
            Some(Kind::Punct('$' | '(' | ')' | '*' | '+' | '?' | ',')) => j += 1,
            Some(Kind::Ident(word)) => return word == "fn",
            _ => return false,
        }
    }
}

/// True for `cfg_attr(<condition>, <attributes>)` when one of the attributes (not the
/// condition) holds a `$` meta-variable: `#[cfg_attr($c, $m)]` may expand to an ignore.
fn cfg_attr_passes_a_meta_variable(body: &[Token]) -> bool {
    if !ident(body.first(), "cfg_attr") || !is(body.get(1), &Kind::Punct('(')) {
        return false;
    }
    let mut depth = 0usize;
    let mut past_condition = false;
    for token in &body[1..] {
        match token.kind {
            Kind::Punct('(' | '[' | '{') => depth += 1,
            Kind::Punct(')' | ']' | '}') => depth = depth.saturating_sub(1),
            Kind::Punct(',') if depth == 1 => past_condition = true,
            Kind::Punct('$') if past_condition => return true,
            _ => {}
        }
    }
    false
}

/// The fn whose body an inner attribute at `hash` opens: the attribute must come right after
/// the body's `{` (or after other inner attributes), and the fn is the nearest `fn` before it.
fn enclosing_fn(tokens: &[Token], hash: usize) -> Option<String> {
    let before = hash.checked_sub(1).and_then(|k| tokens.get(k));
    if !is(before, &Kind::Punct('{')) && !is(before, &Kind::Punct(']')) {
        return None;
    }
    // `mod name { #![...] }`: the attribute is the module's, not a fn's.
    if is(before, &Kind::Punct('{'))
        && ident(hash.checked_sub(3).and_then(|k| tokens.get(k)), "mod")
    {
        return None;
    }
    let at = tokens[..hash]
        .iter()
        .rposition(|t| t.kind == Kind::Ident("fn".to_string()))?;
    match tokens.get(at + 1).map(|t| &t.kind) {
        Some(Kind::Ident(name)) => Some(name.clone()),
        _ => None,
    }
}

/// The reason, when the attribute body `attr` (between `[` and `]`) is an ignore.
fn ignore_reason(attr: &[Token]) -> Option<String> {
    let first = attr.first();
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
        let at = attr.iter().position(|t| ident(Some(t), "ignore"))?;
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
