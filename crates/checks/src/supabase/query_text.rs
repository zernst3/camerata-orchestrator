//! The query string a plpgsql body hands to `EXECUTE`: whether the caller sends all of it, and
//! whether every value put into it is quoted.
//!
//! One function body is read at a time, with its comments already removed. Two sets of names are
//! worked out before the body is walked:
//!
//! - [`Names::caller_sql`]: the function's input parameters, and the local variables that were
//!   only ever set from one. An `EXECUTE` of such a name runs any SQL the caller sends. A name
//!   that is also set from something else (a fixed text, `SELECT ... INTO`, a loop) is left out.
//! - [`Names::quoted`]: the local variables of which every assignment is built from fixed text
//!   and quoted values alone. One is as safe to concatenate as the pieces it was built from,
//!   which is how a statement assembled over several lines is written.
//!
//! A third set comes before both: [`Names::harmless`], the parameters and local variables whose
//! type can't carry SQL ([`super::harmless_types`]). Nothing that is assigned to one changes that.

use std::collections::{BTreeMap, BTreeSet};

use super::function_access::Parameter;
use super::harmless_types::is_harmless;
use super::sql_quotes::{closing_paren, code_chars, quoted_end};

/// The PostgreSQL functions that make a value safe to put into a query string.
const QUOTING_FUNCTIONS: &[&str] = &["quote_ident", "quote_literal", "quote_nullable"];

/// Words that end the query expression of an `EXECUTE`.
const CLAUSES_AFTER_QUERY: &[&str] = &["into", "using", "loop"];

/// Words after which a new plpgsql statement (or declaration) starts.
const STATEMENT_OPENERS: &[&str] = &["begin", "declare", "then", "else", "loop"];

#[derive(Debug, Default)]
pub(super) struct Names {
    caller_sql: BTreeSet<String>,
    quoted: BTreeSet<String>,
    harmless: BTreeSet<String>,
}

/// Whether every declaration of a variable has a type that can't carry SQL, by its name.
type Declared = BTreeMap<String, bool>;

/// Every value a variable is given: the expression, or `None` when it comes from a query or loop.
type Assignments = BTreeMap<String, Vec<Option<String>>>;

impl Names {
    /// `params` are the input parameters in order.
    pub(super) fn read(body: &str, params: &[Parameter]) -> Self {
        let (assignments, mut declared) = assignments(body);
        for param in params {
            if let Some(name) = &param.name {
                // A variable of the same name hides the parameter: both have to be harmless.
                *declared.entry(name.clone()).or_insert(true) &= param.harmless;
            }
        }
        let mut names = Self {
            harmless: declared
                .into_iter()
                .filter_map(|(name, harmless)| harmless.then_some(name))
                .collect(),
            ..Self::default()
        };
        for (index, param) in params.iter().enumerate() {
            let position = format!("${}", index + 1);
            if param.harmless {
                names.harmless.insert(position);
                continue;
            }
            names.caller_sql.insert(position);
            if let Some(name) = &param.name {
                if !assignments.contains_key(name) {
                    names.caller_sql.insert(name.clone());
                }
            }
        }
        // Grows until nothing is added: a variable set from a variable set from a parameter.
        loop {
            let next = assignments.iter().find(|(name, values)| {
                !names.caller_sql.contains(*name)
                    && !names.harmless.contains(*name)
                    && values
                        .iter()
                        .all(|v| v.as_deref().is_some_and(|v| names.is_caller_sql(v)))
            });
            let Some((name, _)) = next else { break };
            names.caller_sql.insert(name.clone());
        }
        // Starts with every local variable and shrinks: `v := v || ...` refers to itself.
        names.quoted = assignments
            .keys()
            .filter(|name| !params.iter().any(|p| p.name.as_ref() == Some(*name)))
            .cloned()
            .collect();
        loop {
            let unsafe_name = names
                .quoted
                .iter()
                .find(|name| {
                    !assignments[*name]
                        .iter()
                        .all(|v| v.as_deref().is_some_and(|v| names.is_quoted(v)))
                })
                .cloned();
            let Some(name) = unsafe_name else { break };
            names.quoted.remove(&name);
        }
        names
    }

    /// Whether `expr` is nothing but the SQL a caller sends: a name of [`Names::caller_sql`],
    /// alone, in parentheses, cast or written `function.name`.
    pub(super) fn is_caller_sql(&self, expr: &str) -> bool {
        let expr = unwrap(expr).to_lowercase();
        let name = expr
            .rsplit_once('.')
            .filter(|(function, _)| is_name(function))
            .map_or(expr.as_str(), |(_, name)| name);
        self.caller_sql.contains(name)
    }

    /// Whether everything `expr` puts into a query string is fixed text, quoted or of a type that
    /// can't carry SQL.
    pub(super) fn is_quoted(&self, expr: &str) -> bool {
        let segments = split_top_level(expr, "||");
        if segments.len() > 1 {
            return segments.iter().all(|s| self.is_quoted(s));
        }
        if is_cast_to_harmless(expr) {
            return true;
        }
        let inner = unwrap(expr);
        if inner != expr.trim() {
            return self.is_quoted(inner);
        }
        let name = inner.to_lowercase();
        if is_literal(inner) || self.quoted.contains(&name) || self.harmless.contains(&name) {
            return true;
        }
        let Some((name, args)) = whole_call(inner) else {
            return false;
        };
        let name = name.to_lowercase();
        let name = name.strip_prefix("pg_catalog.").unwrap_or(&name);
        match name {
            "format" => !self.format_is_unsafe(args),
            // It hands back one of its arguments as it is.
            "coalesce" => split_top_level(args, ",").iter().all(|a| self.is_quoted(a)),
            _ => QUOTING_FUNCTIONS.contains(&name),
        }
    }

    /// Whether `expr` joins pieces with `||` of which at least one is neither fixed nor quoted.
    pub(super) fn concatenates_unquoted(&self, expr: &str) -> bool {
        // Split first: a cast at the end belongs to the last piece, not to the whole.
        let mut segments = split_top_level(expr, "||");
        if segments.len() == 1 {
            segments = split_top_level(unwrap(expr), "||");
        }
        segments.len() > 1 && !segments.iter().all(|s| self.is_quoted(s))
    }

    /// Whether `expr` holds a `format()` call, at any depth, that puts an unquoted value in.
    pub(super) fn formats_unquoted(&self, expr: &str) -> bool {
        let mut found = false;
        walk(expr, |at, _, word| {
            let after = at + word.len();
            let open = after + (expr.len() - after - expr[after..].trim_start().len());
            if word.eq_ignore_ascii_case("format") {
                found |= closing(expr, open)
                    .is_some_and(|close| self.format_is_unsafe(&expr[open + 1..close]));
            }
            !found
        });
        found
    }

    /// Whether `format()` arguments put an unquoted value through `%s`. The placeholders are not
    /// matched to the arguments one by one: any unquoted argument beside any `%s` counts.
    fn format_is_unsafe(&self, args: &str) -> bool {
        let args = split_top_level(args, ",");
        args.first().is_some_and(|template| template.contains("%s"))
            && !args[1..].iter().all(|a| self.is_quoted(a))
    }
}

/// The query expression at the start of `text` (what follows `EXECUTE`), without the `INTO`,
/// `USING` or `LOOP` that ends it.
pub(super) fn query_expression(text: &str) -> &str {
    let mut end = text.len();
    walk(text, |at, depth, word| {
        let ends = depth == 0 && CLAUSES_AFTER_QUERY.contains(&word.to_lowercase().as_str());
        if ends {
            end = at;
        }
        !ends
    });
    text[..end].trim()
}

/// A quoted text, `NULL` or a number.
fn is_literal(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() {
        return false;
    }
    if is_text(s) {
        return true;
    }
    s.eq_ignore_ascii_case("null")
        || s.chars()
            .enumerate()
            .all(|(i, c)| c.is_ascii_digit() || matches!(c, '.' | '_') || (i == 0 && c == '-'))
}

/// The marks PostgreSQL allows directly before a single-quoted text (`E'\n'`, `U&'\0061'`).
const TEXT_PREFIXES: &[&str] = &["u&", "e", "b", "x", "n"];

/// Whether `s` is fixed text and nothing else: `'...'`, `E'...'` or `$tag$...$tag$`, or several
/// of them in a row, which PostgreSQL reads as one text.
fn is_text(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let prefix = TEXT_PREFIXES.iter().map(|p| p.len()).find(|&n| {
            bytes.get(i + n) == Some(&b'\'')
                && TEXT_PREFIXES
                    .iter()
                    .any(|p| p.as_bytes().eq_ignore_ascii_case(&bytes[i..i + n]))
        });
        i += prefix.unwrap_or(0);
        match quoted_end(bytes, i) {
            Some(end) if bytes[i] != b'"' => i = end,
            _ => return false,
        }
    }
    !bytes.is_empty()
}

/// `expr` without the parentheses around all of it and without casts (`::text`) after it.
fn unwrap(expr: &str) -> &str {
    let mut expr = expr.trim();
    loop {
        let before = expr;
        if let Some((value, cast)) = expr.rsplit_once("::") {
            let is_type = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | ' ' | '"');
            if !cast.trim().is_empty() && cast.chars().all(is_type) {
                expr = value.trim();
            }
        }
        if expr.starts_with('(') && closing(expr, 0) == Some(expr.len() - 1) {
            expr = expr[1..expr.len() - 1].trim();
        }
        if expr == before {
            return expr;
        }
    }
}

/// Whether `expr` is one value cast to a type that can't carry SQL (`p_table::regclass`). A cast
/// binds tighter than every operator, so in `a - b::int` it says nothing about the whole.
fn is_cast_to_harmless(expr: &str) -> bool {
    let Some((value, ty)) = expr.trim().rsplit_once("::") else {
        return false;
    };
    let value = value.trim();
    let is_one_value = value.split('.').all(is_name)
        || value
            .strip_prefix('$')
            .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
        || is_text(value)
        || whole_call(value).is_some()
        || closing(value, 0) == value.len().checked_sub(1);
    is_harmless(ty) && is_one_value
}

/// `name(args)` when that is all of `expr`.
fn whole_call(expr: &str) -> Option<(&str, &str)> {
    let open = expr.find('(')?;
    let name = expr[..open].trim();
    let is_function = name.split('.').all(is_name);
    (is_function && closing(expr, open) == Some(expr.len() - 1))
        .then(|| (name, &expr[open + 1..expr.len() - 1]))
}

fn is_name(s: &str) -> bool {
    s.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// The byte index of the `)` that closes the `(` at byte `open`.
fn closing(text: &str, open: usize) -> Option<usize> {
    closing_paren(text.as_bytes(), open)
}

/// Split at every `separator` outside quotes and parentheses.
fn split_top_level<'a>(text: &'a str, separator: &str) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, c) in code_chars(text) {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            _ if depth == 0 && i >= start && text[i..].starts_with(separator) => {
                parts.push(text[start..i].trim());
                start = i + separator.len();
            }
            _ => {}
        }
    }
    parts.push(text[start..].trim());
    parts
}

/// Call `visit` with the byte index, the parenthesis depth and the text of every word outside
/// quotes, until it returns `false`.
fn walk(text: &str, mut visit: impl FnMut(usize, i32, &str) -> bool) {
    let mut depth = 0i32;
    let mut word: Option<usize> = None;
    for (i, c) in code_chars(text).chain([(text.len(), ';')]) {
        if c.is_alphanumeric() || c == '_' {
            word.get_or_insert(i);
            continue;
        }
        if let Some(start) = word.take() {
            if !visit(start, depth, &text[start..i]) {
                return;
            }
        }
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            _ => {}
        }
    }
}

/// Every assignment of a plpgsql body, by lower-cased variable name: `:=`, the bare `=` at the
/// start of a statement, the initial value of a declaration, and what `INTO` and `FOR` fill. With
/// them, what the declarations say of the types.
fn assignments(body: &str) -> (Assignments, Declared) {
    let mut found = Assignments::new();
    let mut declared = Declared::new();
    let mut declaring = false;
    for statement in statements(body) {
        let mut words: Vec<(usize, String)> = Vec::new();
        walk(statement, |at, depth, word| {
            if depth == 0 {
                words.push((at, word.to_lowercase()));
            }
            true
        });
        // Where this statement really starts: after the last `begin`, `then`, `else`, `loop` or
        // `declare` that stands before its first `:=` or `=`.
        let sign = assignment_sign(statement);
        let limit = sign.map_or(statement.len(), |(at, _)| at);
        let mut first = 0;
        for (index, (at, word)) in words.iter().enumerate() {
            if *at < limit && STATEMENT_OPENERS.contains(&word.as_str()) {
                declaring = word == "declare" || (declaring && word != "begin");
                first = index + 1;
            }
        }
        if let Some((at, name)) = words.get(first).filter(|_| declaring) {
            let constant = words.get(first + 1).filter(|(_, word)| word == "constant");
            let after = constant.map_or(at + name.len(), |(at, word)| at + word.len());
            *declared.entry(name.clone()).or_insert(true) &= is_harmless(&statement[after..]);
        }
        let default = declaring
            .then(|| {
                words[first.min(words.len())..]
                    .iter()
                    .find(|(_, w)| w == "default")
            })
            .flatten()
            .map(|(at, w)| (*at, at + w.len()));
        if let (Some((_, name)), Some((sign, value))) = (words.get(first), default.or(sign)) {
            // A comparison (`if a = b then`) is no assignment: only a declaration has words
            // between the name and the sign.
            let between = words[first + 1..].iter().any(|(at, _)| *at < sign);
            if declaring || !between {
                found
                    .entry(name.clone())
                    .or_default()
                    .push(Some(statement[value..].trim().to_string()));
            }
        }
        for (index, (at, word)) in words.iter().enumerate() {
            let targets = match word.as_str() {
                "into" => &statement[at + word.len()..],
                "for" | "foreach" => words.get(index + 1).map_or("", |(_, w)| w.as_str()),
                _ => continue,
            };
            for target in targets.split(',') {
                let mut parts = target.split_whitespace();
                let name = match parts.next() {
                    Some(w) if w.eq_ignore_ascii_case("strict") => parts.next(),
                    other => other,
                };
                match name {
                    Some(name) if is_name(name) => {
                        found.entry(name.to_lowercase()).or_default().push(None);
                    }
                    _ => break,
                }
                // `into a, b from t`: the list ends at the first target followed by a word.
                if parts.next().is_some() {
                    break;
                }
            }
        }
    }
    (found, declared)
}

/// The body cut at every `;` outside quotes and parentheses.
fn statements(body: &str) -> Vec<&str> {
    split_top_level(body, ";")
}

/// The first `:=` outside quotes and parentheses, or a bare `=` when there is none: where it
/// stands and where the value starts.
fn assignment_sign(statement: &str) -> Option<(usize, usize)> {
    let mut depth = 0i32;
    let mut bare = None;
    let mut previous = ' ';
    for (i, c) in code_chars(statement) {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '=' if depth == 0 && previous == ':' => return Some((i - 1, i + 1)),
            '=' if depth == 0 && bare.is_none() && !matches!(previous, '<' | '>' | '!') => {
                bare = Some((i, i + 1));
            }
            _ => {}
        }
        previous = c;
    }
    bare
}
