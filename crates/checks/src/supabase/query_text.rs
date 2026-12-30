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
//! What stays unquoted is told apart by where it comes from ([`Origin`]): a parameter, a new row or
//! the request is a fault, for anything else a reader has to look.
//!
//! A third set comes before both: [`Names::harmless`], the parameters and local variables whose
//! type can't carry SQL ([`super::harmless_types`]). Nothing that is assigned to one changes that.

use std::collections::{BTreeMap, BTreeSet};

use super::do_block::has_word;
use super::fixed_values::{fixed_names, listed_statements, Reason};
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
    /// Names that hold only text nobody outside chose, and why ([`super::fixed_values`]).
    fixed: BTreeMap<String, Reason>,
    /// Names that carry text of the caller's, a new row's or the request's.
    outside: BTreeSet<String>,
    /// Names that hold a statement out of a fixed list.
    never_sent: BTreeSet<String>,
    /// Names that some text with a `%s` is put into: as a template they take a value as it is.
    templates: BTreeSet<String>,
    /// The local variables, whose fields (`r.name`) are no names of their own.
    locals: BTreeSet<String>,
}

/// Where the unquoted values of an expression come from. A later one is the graver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Origin {
    /// Nobody outside chose them, for this reason.
    Fixed(Reason),
    /// The code does not show it: a table, a function without arguments of the caller's.
    Unknown,
    /// The caller, a new row or the request.
    Outside,
}

/// What a `format()` call puts into a query string without quotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PutIn<'a> {
    /// A value, through `%s`.
    Value,
    /// Its own template, which is no fixed text.
    Template(&'a str),
}

/// Whether every declaration of a variable has a type that can't carry SQL, by its name.
type Declared = BTreeMap<String, bool>;

/// Every value a variable is given.
pub(super) type Assignments = BTreeMap<String, Vec<Value>>;

#[derive(Debug, Clone)]
pub(super) enum Value {
    /// The expression it is set to.
    Is(String),
    /// The query or list that `INTO` or `FOR` fills it from, up to its `WHERE`.
    FilledBy(String),
}

impl Value {
    fn expression(&self) -> Option<&str> {
        match self {
            Self::Is(value) => Some(value),
            Self::FilledBy(_) => None,
        }
    }
}

/// Words that name what a request or a new row carries.
const FROM_OUTSIDE: &[&str] = &["new", "old", "current_setting", "jwt"];

/// Functions whose first argument is still a statement when it was one.
const STILL_A_STATEMENT: &[&str] = &[
    "trim",
    "btrim",
    "ltrim",
    "rtrim",
    "lower",
    "upper",
    "replace",
    "regexp_replace",
    "nullif",
    "format",
    "left",
    "right",
    "substr",
    "substring",
];

impl Names {
    /// `params` are the input parameters in order.
    pub(super) fn read(body: &str, params: &[Parameter]) -> Self {
        let (assignments, mut declared) = assignments(body);
        let own: Vec<String> = params.iter().filter_map(|p| p.name.clone()).collect();
        let known: BTreeSet<String> = declared.keys().cloned().collect();
        let locals = declared.keys().chain(assignments.keys());
        let locals: BTreeSet<String> = locals.filter(|n| !own.contains(n)).cloned().collect();
        for param in params {
            if let Some(name) = &param.name {
                // A variable of the same name hides the parameter: both have to be harmless.
                *declared.entry(name.clone()).or_insert(true) &= param.harmless;
            }
        }
        let has_gap = |v: &Value| {
            let text = v.expression().map(text_positions);
            text.is_some_and(|at| at.is_none_or(|at| !at.is_empty()))
        };
        let templates = assignments.iter().filter(|(_, v)| v.iter().any(has_gap));
        let mut names = Self {
            templates: templates.map(|(name, _)| name.clone()).collect(),
            harmless: declared
                .into_iter()
                .filter_map(|(name, harmless)| harmless.then_some(name))
                .collect(),
            locals,
            ..Self::default()
        };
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
                        .all(|v| v.expression().is_some_and(|v| names.is_quoted(v)))
                })
                .cloned();
            let Some(name) = unsafe_name else { break };
            names.quoted.remove(&name);
        }
        let unquoted = |expr: &str| -> Vec<String> {
            let pieces = names.unquoted_pieces(expr).into_iter();
            pieces.map(str::to_string).collect()
        };
        let declared = |name: &str| known.contains(name);
        let listed = listed_statements(body, &assignments, &own, &unquoted);
        names.fixed = fixed_names(body, &assignments, &own, declared, &unquoted);
        names.never_sent = listed.into_iter().collect();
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
                        .all(|v| v.expression().is_some_and(|v| names.is_caller_sql(v)))
            });
            let Some((name, _)) = next else { break };
            names.caller_sql.insert(name.clone());
        }
        names.pass_on(body, &assignments, &own);
        names
    }

    /// Follow the values through the local variables: what is built from fixed names alone is
    /// fixed, and what something from outside gets into without quotes is from outside.
    fn pass_on(&mut self, body: &str, assignments: &Assignments, params: &[String]) {
        let open: Vec<&String> = assignments
            .keys()
            .filter(|name| !self.harmless.contains(*name) && !self.quoted.contains(*name))
            .collect();
        loop {
            let next = open.iter().find_map(|name| {
                let values = &assignments[*name];
                let reasons = values.iter().map(|value| {
                    let value = value.expression()?;
                    if self.is_quoted(value) {
                        return Some(None);
                    }
                    match self.origin(value) {
                        Origin::Fixed(reason) => Some(Some(reason)),
                        _ => None,
                    }
                });
                let reasons: Option<Vec<Option<Reason>>> = reasons.collect();
                let reason = reasons?.into_iter().flatten().next()?;
                let new = !self.fixed.contains_key(*name) && !params.contains(name);
                new.then(|| ((*name).clone(), reason))
            });
            let Some((name, reason)) = next else { break };
            self.fixed.insert(name, reason);
        }
        let counts =
            |name: &String| !self.harmless.contains(name) && !self.fixed.contains_key(name);
        self.outside = params.iter().filter(|p| counts(p)).cloned().collect();
        let open: Vec<&String> = open.into_iter().filter(|name| counts(name)).collect();
        // The query of a cursor stands somewhere else, so what it hands over may be the caller's.
        let by_cursor =
            !self.outside.is_empty() && (has_word(body, "cursor") || has_word(body, "refcursor"));
        loop {
            let next = open.iter().find(|name| {
                !self.outside.contains(**name)
                    && assignments[**name].iter().any(|value| match value {
                        Value::Is(value) => self.origin(value) == Origin::Outside,
                        Value::FilledBy(source) => by_cursor || self.mentions_outside(source),
                    })
            });
            let Some(name) = next else { break };
            self.outside.insert((*name).clone());
        }
    }

    /// Where the values come from that `expr` puts in without quotes, the gravest of them.
    pub(super) fn origin(&self, expr: &str) -> Origin {
        let pieces = self.unquoted_pieces(expr);
        let of = |piece: &&str| {
            if let Some(reason) = self.fixed.get(&piece.to_lowercase()) {
                Origin::Fixed(reason)
            } else if self.mentions_outside(piece) {
                Origin::Outside
            } else {
                Origin::Unknown
            }
        };
        pieces.iter().map(of).max().unwrap_or(Origin::Unknown)
    }

    fn mentions_outside(&self, text: &str) -> bool {
        let mut found = false;
        walk(text, |at, _, word| {
            let word = word.to_lowercase();
            let before = &text[..at];
            let field_of = before.strip_suffix('.').map(|rest| {
                let start = rest.rfind(|c: char| !(c.is_alphanumeric() || c == '_'));
                rest[start.map_or(0, |i| i + 1)..].to_lowercase()
            });
            found |= if before.ends_with('$') {
                self.caller_sql.contains(&format!("${word}"))
            } else if field_of.is_some_and(|owner| self.locals.contains(&owner)) {
                false
            } else {
                self.outside.contains(&word) || FROM_OUTSIDE.contains(&word.as_str())
            };
            !found
        });
        // A name in double quotes is stepped over by the walk.
        let lower = text.to_lowercase();
        let quoted = |name: &String| lower.contains(&format!("\"{name}\""));
        found || self.outside.iter().any(quoted)
    }

    /// Whether `expr` is nothing but the SQL a caller sends: a name of [`Names::caller_sql`],
    /// alone, in parentheses, cast or written `function.name`, also through a function that hands
    /// a statement back as one.
    pub(super) fn is_caller_sql(&self, expr: &str) -> bool {
        let names = self.handed_back(expr);
        names.iter().any(|name| self.caller_sql.contains(name))
    }

    /// The names of which `expr` is one, as they are or as good as that: `v`, `trim(v)` and
    /// `coalesce(v, w)`. One that holds only fixed text counts by itself alone.
    pub(super) fn handed_back(&self, expr: &str) -> Vec<String> {
        let alone = unwrap(expr);
        let ends = given_back(expr).into_iter().map(|end| {
            let end = unwrap(end);
            let name = end.to_lowercase();
            let of_function = name.rsplit_once('.').filter(|(owner, _)| is_name(owner));
            (
                end == alone,
                of_function.map_or(name.clone(), |(_, name)| name.to_string()),
            )
        });
        ends.filter(|(alone, name)| *alone || !self.fixed.contains_key(name))
            .map(|(_, name)| name)
            .collect()
    }

    /// Whether the values that `name` is set to can tell that it holds what the caller sent.
    pub(super) fn may_be_sent(&self, name: &str) -> bool {
        !self.never_sent.contains(name) && !self.harmless.contains(name)
    }

    /// Whether everything `expr` puts into a query string is fixed text, quoted or of a type that
    /// can't carry SQL.
    pub(super) fn is_quoted(&self, expr: &str) -> bool {
        self.unquoted_pieces(expr).is_empty()
    }

    /// The parts of `expr` that are none of these.
    fn unquoted_pieces<'a>(&self, expr: &'a str) -> Vec<&'a str> {
        let all = |parts: Vec<&'a str>| -> Vec<&'a str> {
            let pieces = parts.into_iter().map(|part| self.unquoted_pieces(part));
            pieces.flatten().collect()
        };
        let segments = joined_parts(expr);
        if segments.len() > 1 {
            return all(segments);
        }
        if is_cast_to_harmless(expr) {
            return Vec::new();
        }
        let inner = unwrap(expr);
        if inner != expr.trim() {
            return self.unquoted_pieces(inner);
        }
        if let Some(results) = case_results(inner) {
            return all(results);
        }
        let name = inner.to_lowercase();
        if is_literal(inner) || self.quoted.contains(&name) || self.harmless.contains(&name) {
            return Vec::new();
        }
        let Some((name, args)) = whole_call(inner) else {
            return vec![inner];
        };
        let name = name.to_lowercase();
        match name.strip_prefix("pg_catalog.").unwrap_or(&name) {
            "format" => all(self.put_in_as_text(args)),
            // It hands back one of its arguments as it is.
            "coalesce" => all(split_top_level(args, ",")),
            name if QUOTING_FUNCTIONS.contains(&name) => Vec::new(),
            _ => vec![inner],
        }
    }

    /// Whether `expr` joins pieces with `||` of which at least one is neither fixed nor quoted.
    pub(super) fn concatenates_unquoted(&self, expr: &str) -> bool {
        // Split first: a cast at the end belongs to the last piece, not to the whole.
        let mut segments = joined_parts(expr);
        if segments.len() == 1 {
            segments = joined_parts(unwrap(expr));
        }
        segments.len() > 1 && !segments.iter().all(|s| self.is_quoted(s))
    }

    /// The arguments that `format()` puts in as they are, through `%s`. When the placeholders can't
    /// be matched to the arguments (a template that is no plain text, a width from an argument, a
    /// `VARIADIC` list), one `%s` stands for all of them, and the template itself is one of them:
    /// `format(p)` runs what the caller sends.
    fn put_in_as_text<'a>(&self, args: &'a str) -> Vec<&'a str> {
        let args = split_top_level(args, ",");
        let (template, values) = args.split_first().map_or(("", &args[..]), |(t, v)| (*t, v));
        let variadic = |value: &&str| value.to_lowercase().starts_with("variadic");
        let positions =
            text_positions(template).filter(|_| is_text(template) && !values.iter().any(variadic));
        match positions {
            Some(at) => at.iter().filter_map(|&i| values.get(i).copied()).collect(),
            None if template.contains("%s")
                || template.contains('*')
                || self.templates.contains(&template.to_lowercase()) =>
            {
                args
            }
            None => vec![template],
        }
    }

    /// What a `format()` call in `expr`, at any depth, puts in without quotes.
    pub(super) fn formats_unquoted<'a>(&self, expr: &'a str) -> Option<PutIn<'a>> {
        let mut found = None;
        walk(expr, |at, _, word| {
            let after = at + word.len();
            let open = after + (expr.len() - after - expr[after..].trim_start().len());
            if word.eq_ignore_ascii_case("format") {
                found = closing(expr, open).and_then(|close| {
                    let args = &expr[open + 1..close];
                    let template = *split_top_level(args, ",").first()?;
                    let values = self.put_in_as_text(args);
                    let mut unquoted = values.iter().filter(|value| !self.is_quoted(value));
                    let first = *unquoted.next()?;
                    // The template comes first in a list that holds it.
                    Some(if first == template {
                        PutIn::Template(template)
                    } else {
                        PutIn::Value
                    })
                });
            }
            found.is_none()
        });
        found
    }
}

/// Which arguments the `%s` placeholders of a `format()` template take, counted from zero. `None`
/// when an argument sets a width.
fn text_positions(template: &str) -> Option<Vec<usize>> {
    let mut found = Vec::new();
    let mut next = 0;
    let mut chars = template.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            continue;
        }
        let mut number = String::new();
        loop {
            match chars.next()? {
                '*' => return None,
                '$' => {
                    next = number.parse::<usize>().ok()?.checked_sub(1)?;
                    number.clear();
                }
                '%' => break,
                '-' => {}
                digit if digit.is_ascii_digit() => number.push(digit),
                kind => {
                    if kind == 's' {
                        found.push(next);
                    }
                    next += 1;
                    break;
                }
            }
        }
    }
    Some(found)
}

/// The parts of `expr` between its `||`. One inside a `CASE` joins only what that branch gives.
fn joined_parts(expr: &str) -> Vec<&str> {
    let mut cases: Vec<(usize, usize)> = Vec::new();
    let mut open = Vec::new();
    walk(expr, |at, _, word| {
        if word.eq_ignore_ascii_case("case") {
            open.push(at);
        } else if word.eq_ignore_ascii_case("end") {
            cases.extend(open.pop().map(|start| (start, at)));
        }
        true
    });
    let mut parts = Vec::new();
    let mut start = 0;
    let mut depth = 0i32;
    for (i, c) in code_chars(expr) {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '|' if depth == 0
                && i >= start
                && expr[i..].starts_with("||")
                && !cases.iter().any(|(from, to)| (*from..*to).contains(&i)) =>
            {
                parts.push(expr[start..i].trim());
                start = i + 2;
            }
            _ => {}
        }
    }
    parts.push(expr[start..].trim());
    parts
}

/// The parts of `expr` of which it hands one back as it is, or nearly: each result of a `case`,
/// each value of a `coalesce` and what a function of [`STILL_A_STATEMENT`] works on. A cast stays.
pub(super) fn given_back<'a>(expr: &'a str) -> Vec<&'a str> {
    let inner = unwrap(expr);
    let all = |parts: Vec<&'a str>| parts.into_iter().flat_map(given_back).collect();
    if let Some(results) = case_results(inner) {
        return all(results);
    }
    let Some((function, args)) = whole_call(inner) else {
        return vec![expr];
    };
    let mut args = split_top_level(args, ",");
    let function = function.to_lowercase();
    match function.strip_prefix("pg_catalog.").unwrap_or(&function) {
        "coalesce" => {}
        name if STILL_A_STATEMENT.contains(&name) => args.truncate(1),
        _ => return vec![expr],
    }
    all(args)
}

/// What `case when ... then a else b end` can give, when that is all of `expr`.
fn case_results(expr: &str) -> Option<Vec<&str>> {
    let mut depth = 0;
    let mut start = None;
    let mut results = Vec::new();
    let mut whole = false;
    walk(expr, |at, brackets, word| {
        let word = word.to_lowercase();
        if at == 0 && word != "case" {
            return false;
        }
        match word.as_str() {
            "case" => depth += 1,
            "end" => depth -= 1,
            _ => {}
        }
        let own = brackets == 0 && depth == i32::from(word != "end");
        if own && matches!(word.as_str(), "when" | "else" | "end") {
            if let Some(from) = start.take() {
                results.push(expr[from..at].trim());
            }
        }
        if own && matches!(word.as_str(), "then" | "else") {
            start = Some(at + word.len());
        }
        whole = own && word == "end" && at + word.len() == expr.len();
        depth > 0
    });
    whole.then_some(results)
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
pub(super) fn is_literal(s: &str) -> bool {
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
pub(super) fn is_text(s: &str) -> bool {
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
pub(super) fn unwrap(expr: &str) -> &str {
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
pub(super) fn whole_call(expr: &str) -> Option<(&str, &str)> {
    let open = expr.find('(')?;
    let name = expr[..open].trim();
    let is_function = name.split('.').all(is_name);
    (is_function && closing(expr, open) == Some(expr.len() - 1))
        .then(|| (name, &expr[open + 1..expr.len() - 1]))
}

pub(super) fn is_name(s: &str) -> bool {
    s.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// The byte index of the `)` that closes the `(` at byte `open`.
pub(super) fn closing(text: &str, open: usize) -> Option<usize> {
    closing_paren(text.as_bytes(), open)
}

/// Split at every `separator` outside quotes and parentheses.
pub(super) fn split_top_level<'a>(text: &'a str, separator: &str) -> Vec<&'a str> {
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
pub(super) fn walk(text: &str, mut visit: impl FnMut(usize, i32, &str) -> bool) {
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
pub(super) fn assignments(body: &str) -> (Assignments, Declared) {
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
            // between the name and the sign. A field (`r.name := p`) changes the whole record.
            let between = words[first + 1..].iter().any(|(at, _)| *at < sign)
                && !statement[words[first].0 + name.len()..].starts_with('.');
            if declaring || !between {
                found
                    .entry(name.clone())
                    .or_default()
                    .push(Value::Is(statement[value..].trim().to_string()));
            }
        }
        for (index, (at, word)) in words.iter().enumerate() {
            let (targets, source) = match word.as_str() {
                "into" => {
                    let start = words.get(first).map_or(0, |(at, _)| *at);
                    (&statement[at + word.len()..], source(&statement[start..]))
                }
                "for" | "foreach" => (
                    words.get(index + 1).map_or("", |(_, w)| w.as_str()),
                    words
                        .get(index + 2)
                        .map_or("", |(at, w)| source(&statement[at + w.len()..])),
                ),
                _ => continue,
            };
            // `select a || b into v` without a table is an assignment.
            let query = &statement[words.get(first).map_or(0, |(at, _)| *at)..];
            let assigned = if word == "into" && !has_word(query, "from") {
                filled_by(query)
            } else {
                Vec::new()
            };
            for name in filled_names(targets).0 {
                let value = assigned.iter().find(|(target, _)| *target == name);
                let value = value.and_then(|(_, value)| *value).map_or_else(
                    || Value::FilledBy(source.to_string()),
                    |value| Value::Is(value.to_string()),
                );
                found.entry(name).or_default().push(value);
            }
        }
    }
    (found, declared)
}

/// The variables that an `INTO` or a loop fills, from its start on, and what follows them.
/// `into a, b from t`: the list ends at the first target followed by a word.
pub(super) fn filled_names(text: &str) -> (Vec<String>, &str) {
    let mut names = Vec::new();
    let mut rest = text;
    loop {
        let start = rest.trim_start();
        let word = |text: &str| {
            let end = text.find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.')));
            end.unwrap_or(text.len())
        };
        let start = match &start[..word(start)] {
            strict if strict.eq_ignore_ascii_case("strict") => start[strict.len()..].trim_start(),
            _ => start,
        };
        let (target, after) = start.split_at(word(start));
        let Some(name) = target.split('.').next().filter(|name| is_name(name)) else {
            return (names, rest);
        };
        names.push(name.to_lowercase());
        rest = after.trim_start();
        let Some(more) = rest.strip_prefix(',') else {
            return (names, rest);
        };
        rest = more;
    }
}

/// The variables that a statement with an `INTO` fills, each with the expression that it gets.
/// There is none for a value that the code does not show (`select * into r`, `fetch c into v`).
pub(super) fn filled_by(statement: &str) -> Vec<(String, Option<&str>)> {
    let mut words: Vec<(usize, String)> = Vec::new();
    walk(statement, |at, depth, word| {
        if depth == 0 {
            words.push((at, word.to_lowercase()));
        }
        true
    });
    let into = (0..words.len()).find(|&i| {
        words[i].1 == "into" && !(i > 0 && ["insert", "merge"].contains(&words[i - 1].1.as_str()))
    });
    let Some(into) = into else { return Vec::new() };
    let (names, after) = filled_names(&statement[words[into].0 + "into".len()..]);
    // What stands from `at` on, up to the word that ends a list of expressions.
    let list_from = |at: usize| {
        let ends = [
            "into", "from", "where", "group", "having", "order", "limit", "union",
        ];
        let end = words
            .iter()
            .find(|(place, word)| *place >= at && ends.contains(&word.as_str()));
        statement[at..end.map_or(statement.len(), |(place, _)| *place)].trim()
    };
    let opens = words[..into]
        .iter()
        .rfind(|(_, word)| ["select", "returning"].contains(&word.as_str()));
    let list = opens.map_or("", |(at, word)| {
        let list = list_from(at + word.len());
        if list.is_empty() {
            list_from(statement.len() - after.len())
        } else {
            list
        }
    });
    let without_name = |item: &str| {
        let mut end = item.len();
        walk(item, |at, depth, word| {
            if depth == 0 && word.eq_ignore_ascii_case("as") {
                end = at;
            }
            true
        });
        end
    };
    let items = split_top_level(list, ",").into_iter();
    let mut items = items.map(|item| item[..without_name(item)].trim());
    names
        .into_iter()
        .map(|name| (name, items.next().filter(|item| !item.is_empty())))
        .collect()
}

/// The variable that a declaration makes, and its start value.
pub(super) fn declared_value(statement: &str) -> Option<(String, Option<&str>)> {
    let mut name = None;
    let mut default = None;
    walk(statement, |at, depth, word| {
        name.get_or_insert_with(|| word.to_lowercase());
        if depth == 0 && word.eq_ignore_ascii_case("default") {
            default = Some(at + word.len());
        }
        default.is_none()
    });
    let start = default.or(assignment_sign(statement).map(|(_, value)| value));
    Some((name?, start.map(|at| statement[at..].trim())))
}

/// What `foreach v in array list loop` puts into `v`: a text that is cut into pieces stands for
/// each of them.
pub(super) fn values_of_loop(statement: &str) -> Vec<&str> {
    let Some(list) = array_of_loop(statement) else {
        return Vec::new();
    };
    let list = unwrap(list);
    let start = list.get(..5).filter(|w| w.eq_ignore_ascii_case("array"));
    let own = start.and_then(|w| list[w.len()..].trim().strip_prefix('['));
    if let Some(items) = own.and_then(|items| items.strip_suffix(']')) {
        return split_top_level(items, ",");
    }
    match whole_call(list) {
        Some((function, args)) if CUTS.contains(&function.to_lowercase().as_str()) => {
            split_top_level(args, ",").into_iter().take(1).collect()
        }
        _ => vec![list],
    }
}

/// Functions that make a list of the pieces of a text.
const CUTS: &[&str] = &["string_to_array", "regexp_split_to_array"];

fn array_of_loop(statement: &str) -> Option<&str> {
    let mut start = None;
    let mut end = None;
    walk(statement, |at, depth, word| {
        if depth == 0 && start.is_none() && word.eq_ignore_ascii_case("array") {
            start = Some(at + word.len());
        } else if depth == 0 && word.eq_ignore_ascii_case("loop") {
            end = Some(at);
        }
        end.is_none()
    });
    // `p::text[]` is a cast of `p` like any other.
    Some(statement[start?..end?].trim().trim_end_matches("[]"))
}

/// The start of a query or list, up to what only picks rows. A query that goes on with another one
/// is taken as a whole.
fn source(text: &str) -> &str {
    if ["union", "intersect", "except", "returning"]
        .iter()
        .any(|word| has_word(text, word))
    {
        return text;
    }
    let mut end = text.len();
    walk(text, |at, depth, word| {
        let word = word.to_lowercase();
        let ends = depth == 0 && ["where", "loop"].contains(&word.as_str());
        if ends {
            end = at;
        }
        !ends
    });
    text[..end].trim()
}

/// The body cut at every `;` outside quotes and parentheses.
fn statements(body: &str) -> Vec<&str> {
    split_top_level(body, ";")
}

/// The first `:=` outside quotes and parentheses, or a bare `=` when there is none: where it
/// stands and where the value starts.
pub(super) fn assignment_sign(statement: &str) -> Option<(usize, usize)> {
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
