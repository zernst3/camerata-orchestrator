//! `QueryGrammarInjectionChecker`: LEXICAL (comment-aware, not a bare regex) detection of
//! `SEC-NO-QUERY-GRAMMAR-INJECTION-1`: user input CONCATENATED or INTERPOLATED into a filter
//! string that has a grammar of its own, rather than passed as a bound argument. See
//! `crates/rules/principles/universal/sec-no-query-grammar-injection-1.toml`.
//!
//! # The three grammar families this checker recognizes
//!
//! - **PostgREST** `.or(...)` / `.or_(...)` (the Python client's underscore-suffixed form,
//!   since `or` is a reserved word there) / `.filter(...)` with a SINGLE string argument built
//!   via template-literal interpolation (`` `id.eq.${x}` ``) or `+` concatenation.
//! - **MongoDB `$where`**: an object property `$where: <expr>` whose value is interpolated or
//!   concatenated.
//! - **LDAP filters**: a `filter:` property passed to a `.search(...)` call whose value looks
//!   like an LDAP filter (`(attr=value)`) and is interpolated or concatenated.
//!
//! SQL text that `.query(`, `.execute(` or `.raw(` sends belongs to `SEC-NO-RAW-SQL-CONCAT-1`. The
//! check of that rule in the gate does not read every form of it, so a value in SQL text that
//! nothing here limits is a defect here too, and any other value in it is held for a person.
//!
//! # Accused or held ([`origin`])
//!
//! An `.or()` built from a string is not a fault by itself: Supabase has no other form for it.
//! What counts is what stands in the string. Constants, numbers, dates, the id of the verified
//! session, escaped text in double quotes, the output of an LDAP library's filter escape and a
//! value that a whole known check or replacement limits ([`guard`]) can't change the filter: the
//! row is held and says why the rule text calls it correct. The plain parameter of a function
//! that the file does not call and an imported name are "not determined", so the row is held for a
//! person. Everything else, also a value that is not read whole, is a defect.
//!
//! # Severity
//!
//! Always high. The rule calls it low where other filters and Row Level Security already limit the
//! rows, and one file does not show that.
//!
//! # The safe twin: bound arguments are never flagged
//!
//! `.eq(column, value)` and `.ilike(column, pattern)` are never matched at all. A
//! `.filter(column, op, value)` shares a method name with the string form but is spared because
//! it has MORE THAN ONE top-level argument. A call whose single string argument is fully STATIC
//! is spared too.
//!
//! # Whose `filter` it is ([`receiver`])
//!
//! Arrays, streams, data frames and page libraries have a `filter` as well, and a `+` in one is
//! ordinary code: `items.filter((x) => x.price + x.tax > 10)`. A function, a comparison, a named
//! argument of a model and a selector of jQuery are no query text. An expression with branches is
//! read branch by branch. A receiver that the file does not explain stays reported. So does a text
//! for a data frame, because Spark reads it as a condition in SQL.
//!
//! # How a language puts a value into a text
//!
//! JavaScript and TypeScript: a template and a sum. Python ([`python_text`], #1741): an f-string,
//! `.format(...)`, `%`, a sum, and texts side by side. An f-string and its relatives are silent
//! when everything in them is written in the file or is a number the code made
//! ([`origin::is_fixed`]). Every other language: a sum.
//!
//! # What this deliberately does NOT do
//!
//! No cross-file tracking and no call that spans lines: the call itself has to stand on one line.
//! A missed fault there is preferred over a false one from a more aggressive parser.
//!
//! These forms are not read either, so silence says nothing about them:
//! - a second argument beside the text (`.or_(f"...", reference_table="b")`)
//! - a list that is joined, `.concat(...)`, `string.Template`
//! - a text in a name (`q.or_(text)`), in another call, or with a method behind it
//! - SQL in an f-string, `.format(...)` or `%`: SEC-NO-RAW-SQL-CONCAT-1 reads those
//! - an LDAP filter that is an argument of its own (`conn.search(base, f"(uid={uid})")`)
//! - Ruby's `"#{...}"`, `%`, `format(...)` and `<<`, and Java's `String.format(...)`
//! - every call in Go and C#, whose methods start with a capital letter (`db.Query(...)`)

use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_HIGH};

mod guard;
mod origin;
mod python_text;
mod receiver;
mod scope;
pub(crate) mod text;

use origin::{Grammar, Origin, Place};
use text::{split_top_level, ways};

pub const RULE_QUERY_GRAMMAR_INJECTION: &str = "SEC-NO-QUERY-GRAMMAR-INJECTION-1";

const RULE_IDS: &[&str] = &[RULE_QUERY_GRAMMAR_INJECTION];

const INTEREST_GLOBS: &[&str] = &[
    "**/*.ts",
    "**/*.tsx",
    "**/*.js",
    "**/*.jsx",
    "**/*.py",
    "**/*.go",
    "**/*.rb",
    "**/*.java",
    "**/*.cs",
];

const SKIP_PATH_FRAGMENTS: &[&str] = &[
    "node_modules/",
    "/dist/",
    "/build/",
    "/.next/",
    ".min.js",
    "vendor/",
];

/// PostgREST-style grammar-building calls: the client's own `.or()`/`.filter()` string DSL.
/// `.or_(` is the Python `supabase-py` client's spelling (`or` is a reserved word there).
const POSTGREST_NEEDLES: &[&str] = &[".or(", ".or_(", ".filter("];

/// Calls that issue a raw query string as their first argument.
const RAW_QUERY_NEEDLES: &[&str] = &[".query(", ".execute(", ".raw("];

const SQL_KEYWORDS: &[&str] = &["select", "insert", "update", "delete"];

pub struct QueryGrammarInjectionChecker;

impl ArchChecker for QueryGrammarInjectionChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        repo.files
            .iter()
            .filter(|(path, _)| crate::arch_checker::matches_any_glob(INTEREST_GLOBS, path))
            .filter(|(path, _)| !SKIP_PATH_FRAGMENTS.iter().any(|frag| path.contains(frag)))
            .flat_map(|(path, content)| violations_in_file(path, content))
            .collect()
    }
}

/// Mirrors `weak_randomness_checker::is_hash_comment_language` exactly (duplicated per this
/// repo's existing convention of each lexical checker owning its own comment-stripping —
/// see that module's doc comment on why it isn't shared).
fn is_hash_comment_language(path: &str) -> bool {
    path.ends_with(".py") || path.ends_with(".rb")
}

/// Byte-identical port of `weak_randomness_checker::strip_comments` — see that function's doc
/// comment for the full rationale (duplicated rather than shared: it is private to its own
/// module, and this checker needs the exact same `//`/`/* */`/`#` discipline).
fn strip_comments(line: &str, mut in_block_comment: bool, hash_comments: bool) -> (String, bool) {
    if hash_comments {
        let code = match line.find('#') {
            Some(pos) => &line[..pos],
            None => line,
        };
        return (code.to_string(), false);
    }

    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        if in_block_comment {
            if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if chars[i] == '/' && chars.get(i + 1) == Some(&'/') {
            break;
        }
        if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
            in_block_comment = true;
            i += 2;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    (out, in_block_comment)
}

/// How a candidate grammar-string argument/value was built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExprShape {
    /// A fully literal expression (a static string, a static `+`-join of literals, a plain
    /// number) — carries no runtime-determined content at all.
    Static,
    /// A template literal containing at least one `${...}` interpolation.
    Interpolated,
    /// A `+`-joined chain where at least one segment is NOT a literal (a variable, a call, a
    /// property access, ...).
    ConcatenatedWithVariable,
    /// Not a string-shaped expression at all (an identifier alone, a callback/arrow function,
    /// an object literal, ...) — the common case for `Array.prototype.filter`/`.find`.
    NotAString,
}

/// Classify a single candidate expression (already isolated as one call argument, or one
/// object-property value) into an [`ExprShape`].
fn classify_expr(expr: &str) -> ExprShape {
    let e = expr.trim();
    if e.is_empty() {
        return ExprShape::NotAString;
    }
    if text::is_literal(e) {
        return ExprShape::Static;
    }
    if e.starts_with('`') && e.ends_with('`') && e.contains("${") {
        return ExprShape::Interpolated;
    }
    let segments = split_top_level(e, '+');
    if segments.len() == 1 {
        ExprShape::NotAString
    } else if segments.iter().all(|s| text::is_literal(s)) {
        ExprShape::Static
    } else {
        ExprShape::ConcatenatedWithVariable
    }
}

/// The arguments of the call whose `(` stands at byte `open` of `code`, with the byte where it
/// closes. `None` when it does not close on this line: calls over several lines are not read.
fn call_arguments(code: &str, open: usize) -> Option<(Vec<String>, usize)> {
    let close = open + text::closing_bracket(&code[open..])?;
    Some((split_top_level(&code[open + 1..close], ','), close))
}

/// Find the first occurrence (lowest byte offset, searching from `from`) of any needle in
/// `needles`, returning the matched needle and its byte offset.
fn find_first_needle<'a>(code: &str, needles: &[&'a str], from: usize) -> Option<(&'a str, usize)> {
    if from > code.len() {
        return None;
    }
    let mut best: Option<(&str, usize)> = None;
    for &needle in needles {
        if let Some(rel) = code[from..].find(needle) {
            let pos = from + rel;
            if best.map(|(_, bp)| pos < bp).unwrap_or(true) {
                best = Some((needle, pos));
            }
        }
    }
    best
}

/// One filter string with values built into it, on a single line.
struct Hit {
    /// The API surface named in the message (`".or("`, `"$where"`, `"filter"`).
    api: &'static str,
    /// The offending expression, verbatim (for the `object` field and the detail text).
    expr: String,
    /// How the expression was built — feeds the message's mechanism clause.
    mechanism: &'static str,
}

fn mechanism_for(shape: ExprShape) -> &'static str {
    match shape {
        ExprShape::Interpolated => "template-literal interpolation (`${...}`)",
        ExprShape::ConcatenatedWithVariable => "string concatenation (`+`)",
        _ => "an unbound expression",
    }
}

/// How `expr` puts a value into a text, or `None` when it is no such text: a function, a
/// comparison, a fixed text. An expression with branches is one when any of them is.
fn built(place: Place<'_>, expr: &str) -> Option<&'static str> {
    if place.is_python() {
        first_built(expr, |way| python_text::read(way).map(|text| text.how))
    } else {
        first_built(expr, template_or_sum)
    }
}

fn first_built(expr: &str, read: impl Fn(&str) -> Option<&'static str>) -> Option<&'static str> {
    if receiver::is_function(expr) {
        return None;
    }
    ways(expr)
        .iter()
        .filter(|way| !receiver::is_function(way) && !receiver::is_comparison(way))
        .find_map(|way| read(way))
}

fn template_or_sum(expr: &str) -> Option<&'static str> {
    let shape = classify_expr(expr);
    matches!(
        shape,
        ExprShape::Interpolated | ExprShape::ConcatenatedWithVariable
    )
    .then(|| mechanism_for(shape))
}

/// Each call of one of the `needles` in line `idx` with what stands between its brackets: the
/// needle, the byte where it starts and the arguments. The search goes on inside a call, for a
/// function that is passed on may hold a query of its own.
fn calls(code: &str, needles: &[&'static str]) -> Vec<(&'static str, usize, Vec<String>)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some((needle, pos)) = find_first_needle(code, needles, from) {
        from = pos + needle.len();
        if let Some((args, _)) = call_arguments(code, from - 1) {
            found.push((needle, pos, args));
        }
    }
    found
}

/// PostgREST `.or()`/`.or_()`/`.filter()` with a SINGLE string argument built via interpolation
/// or concatenation. A call with more than one top-level argument is the BOUND form
/// (`.filter(column, operator, value)`) and is never flagged, regardless of content.
fn postgrest_hits(place: Place<'_>, idx: usize) -> Vec<Hit> {
    let single = |(needle, pos, args): (&'static str, usize, Vec<String>)| {
        let is_single = args.len() == 1 || (args.len() == 2 && args[1].is_empty());
        let mut expr = args.first().filter(|_| is_single)?.as_str();
        let chain = || receiver::chain_before(place.code, idx, pos);
        if place.path.ends_with(".py") {
            if let Some((name, value)) = receiver::named_argument(expr) {
                if needle == ".filter(" && receiver::is_bound_to_a_column(name, &chain()) {
                    return None;
                }
                expr = value;
            }
        }
        let mechanism = built(place, expr)?;
        (!receiver::takes_no_query(place, needle, expr, &chain())).then(|| Hit {
            api: needle,
            expr: expr.to_string(),
            mechanism,
        })
    };
    let calls = calls(&place.code[idx], POSTGREST_NEEDLES);
    calls.into_iter().filter_map(single).collect()
}

/// SQL text issued via `.query(`/`.execute(`/`.raw(` whose first argument is built. A
/// parameterized call (`.query("SELECT ... WHERE id = $1", [id])`) has a static first argument. In
/// Python only a sum is read here: SEC-NO-RAW-SQL-CONCAT-1 reads the f-string and its relatives.
fn sql_text_hits(code: &str) -> Vec<Hit> {
    let sends_sql = |(needle, _, args): (&'static str, usize, Vec<String>)| {
        let first = args
            .first()
            .filter(|first| starts_with_sql_keyword(first))?;
        first_built(first, template_or_sum).map(|mechanism| Hit {
            api: needle,
            expr: first.clone(),
            mechanism,
        })
    };
    let calls = calls(code, RAW_QUERY_NEEDLES);
    calls.into_iter().filter_map(sends_sql).collect()
}

fn starts_with_sql_keyword(expr: &str) -> bool {
    let trimmed = expr
        .trim()
        .trim_start_matches(['`', '\'', '"'])
        .trim_start();
    let lower = trimmed.to_ascii_lowercase();
    SQL_KEYWORDS
        .iter()
        .any(|k| lower.starts_with(&format!("{k} ")))
}

/// The value that starts at `s`, right after a property's `:`, up to the `,` or the bracket that
/// ends it.
fn extract_property_value(s: &str) -> String {
    let mut depth = 0i32;
    for (at, c) in text::code_chars(s) {
        match c {
            ')' | ']' | '}' | ',' if depth == 0 => return s[..at].trim().to_string(),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    s.trim().to_string()
}

/// A MongoDB `$where` clause (a raw JS-expression escape hatch in the Mongo query language)
/// whose value is interpolated or concatenated. Scans the whole line for the `$where:` literal
/// rather than requiring a specific enclosing call name — `$where` is a rare, unambiguous
/// token that only ever appears as this Mongo property key.
fn mongo_where_violation(place: Place<'_>, code: &str) -> Option<Hit> {
    let idx = code.find("$where")?;
    let rest = &code[idx + "$where".len()..];
    let colon_rel = rest.find(':')?;
    let value = extract_property_value(rest[colon_rel + 1..].trim_start());
    built(place, &value).map(|mechanism| Hit {
        api: "$where",
        expr: value.clone(),
        mechanism,
    })
}

/// A loose LDAP-filter shape check: a parenthesized `(attr=value)` expression — the LDAP filter
/// grammar's own delimiter. Checked against the value's literal content with its own quoting
/// stripped, since interpolation/concatenation is expected inside.
fn looks_like_ldap_filter(expr: &str) -> bool {
    let inner = expr.trim().trim_matches(['`', '\'', '"']);
    let inner = inner.trim();
    inner.starts_with('(') && inner.contains('=')
}

/// An LDAP `filter:` property passed to a `.search(...)` call, built via interpolation or
/// concatenation, whose value looks like an LDAP filter expression. Gated on `.search(`
/// appearing on the same line so the common English word "filter" doesn't fire on unrelated
/// object literals.
fn ldap_filter_violation(place: Place<'_>, code: &str) -> Option<Hit> {
    if !code.contains(".search(") {
        return None;
    }
    let idx = code.find("filter:").or_else(|| code.find("filter :"))?;
    let after = &code[idx..];
    let colon_rel = after.find(':')?;
    let value = extract_property_value(after[colon_rel + 1..].trim_start());
    let mechanism = built(place, &value).filter(|_| looks_like_ldap_filter(&value))?;
    Some(Hit {
        api: "filter",
        expr: value,
        mechanism,
    })
}

fn message_for(hit: &Hit) -> String {
    let api = hit.api.trim_end_matches('(');
    format!(
        "A value goes into the `{api}` filter string via {mechanism}, and nothing in this file \
         is known to limit what it may hold. If it can come from a user, whoever sends it can add \
         conditions of their own: in a filter string a comma, a quote or a parenthesis ends the \
         value and starts the next condition (CWE-943/CWE-74). The query then returns or matches \
         rows it should not. Row Level Security still limits which rows a signed-in user can \
         reach, but it does not stop the added condition, and it limits nothing for a query that \
         runs with a service key. Pass the value separately (e.g. `.eq(column, value)`), check it \
         first as a UUID, a number or one of a fixed list, or put it in double quotes with inner \
         quotes and backslashes escaped. Offending expression: `{expr}`.",
        mechanism = hit.mechanism,
        expr = hit.expr,
    )
}

fn held_message_for(hit: &Hit) -> String {
    let api = hit.api.trim_end_matches('(');
    format!(
        "The `{api}` filter string is built via {mechanism}, and this file does not show where a \
         value in it comes from: it is the parameter of a function that nothing here calls, or an \
         imported name. It is correct when the value can't contain special characters, because it \
         is a constant, an id from the verified session or was checked as a UUID, a number or one \
         of a fixed list. If user input reaches it unchecked, a comma or a parenthesis in it adds \
         a condition (CWE-943), also under Row Level Security. Expression: `{expr}`.",
        mechanism = hit.mechanism,
        expr = hit.expr,
    )
}

/// For a string in which no value can add a condition.
fn correct_message_for(hit: &Hit) -> String {
    let api = hit.api.trim_end_matches('(');
    format!(
        "The `{api}` filter string is built via {mechanism}. The rule text calls this correct \
         because no value in it can add a condition: each one is a constant, a number, a date, an \
         id of the verified session, a text in double quotes with quotes and backslashes escaped, \
         the output of an LDAP library's filter escape, or limited by a check or a replacement in \
         this file to letters, digits, `_` and `-` or to a list of constants. Confirm that this is so, for user \
         input that reaches the string another way could add a condition (CWE-943). Expression: \
         `{expr}`.",
        mechanism = hit.mechanism,
        expr = hit.expr,
    )
}

/// For SQL text with a value in it that nothing is known to limit. The rule leaves SQL text to another one, whose check does
/// not read every form.
fn sql_input_message_for(hit: &Hit) -> String {
    let api = hit.api.trim_end_matches('(');
    format!(
        "`{api}` sends SQL text with a value built into it via {mechanism}, and nothing in this \
         file is known to limit what it may hold. If it can come from a user, whoever sends it can \
         change the statement (CWE-89). \
         SEC-NO-RAW-SQL-CONCAT-1 is the rule for SQL text; both name the same place. Pass the \
         value as a bound parameter. Offending expression: `{expr}`.",
        mechanism = hit.mechanism,
        expr = hit.expr,
    )
}

/// For SQL text, which the rule leaves to another one.
fn sql_message_for(hit: &Hit) -> String {
    let api = hit.api.trim_end_matches('(');
    format!(
        "`{api}` sends SQL text that is built via {mechanism}. This rule is about filter strings \
         and leaves SQL text to SEC-NO-RAW-SQL-CONCAT-1, so nothing is claimed here. Read this \
         place under that rule: a value from outside in the text can change the statement \
         (CWE-89), while a constant, a number or a name from a fixed list can't. Pass values as \
         bound parameters. Expression: `{expr}`.",
        mechanism = hit.mechanism,
        expr = hit.expr,
    )
}

/// Whether an f-string, a `.format(...)` or a `%` text of Python holds nothing but what the file
/// writes itself. A sum keeps its row, as in every language: it is held and says why it is correct.
fn is_written_here(place: Place<'_>, idx: usize, hit: &Hit) -> bool {
    place.is_python()
        && !RAW_QUERY_NEEDLES.contains(&hit.api)
        && ways(&hit.expr)
            .iter()
            .filter_map(|way| python_text::read(way))
            .all(|text| !text.is_a_sum())
        && place
            .operands(&hit.expr)
            .iter()
            .all(|(value, _)| origin::is_fixed(place, idx, value))
}

fn violations_in_file(path: &str, content: &str) -> Vec<ArchViolation> {
    let hash_comments = is_hash_comment_language(path);
    let mut in_block_comment = false;
    let mut code: Vec<String> = Vec::new();
    if path.ends_with(".py") {
        code = python_text::code_lines(content);
    } else {
        for raw_line in content.lines() {
            let (line, next_in_block) = strip_comments(raw_line, in_block_comment, hash_comments);
            in_block_comment = next_in_block;
            code.push(line);
        }
    }

    let mut violations = Vec::new();
    let place = Place { path, code: &code };
    for (idx, line) in code.iter().enumerate() {
        let mut hits = postgrest_hits(place, idx);
        hits.extend(sql_text_hits(line));
        hits.extend(mongo_where_violation(place, line));
        hits.extend(ldap_filter_violation(place, line));
        hits.retain(|hit| !is_written_here(place, idx, hit));
        for hit in hits {
            let is_sql = RAW_QUERY_NEEDLES.contains(&hit.api);
            let grammar = if POSTGREST_NEEDLES.contains(&hit.api) {
                Grammar::Postgrest
            } else if hit.api == "filter" {
                Grammar::Ldap
            } else {
                Grammar::Other
            };
            let worst = place
                .operands(&hit.expr)
                .iter()
                .map(|(value, before)| origin::of(place, idx, value, before, grammar))
                .max()
                .unwrap_or(Origin::NotLimited);
            let (grade, message) = match worst {
                Origin::NotLimited if is_sql => {
                    (ViolationGrade::Defect, sql_input_message_for(&hit))
                }
                _ if is_sql => (ViolationGrade::Review, sql_message_for(&hit)),
                Origin::NotLimited => (ViolationGrade::Defect, message_for(&hit)),
                Origin::NotInThisFile => (ViolationGrade::Review, held_message_for(&hit)),
                Origin::CannotChangeTheFilter => {
                    (ViolationGrade::Review, correct_message_for(&hit))
                }
            };
            violations.push(ArchViolation {
                grade,
                rule_id: RULE_QUERY_GRAMMAR_INJECTION.to_string(),
                file: path.to_string(),
                line: idx + 1,
                object: Some(hit.expr.clone()),
                severity: SEVERITY_HIGH,
                message,
            });
        }
    }

    violations
}

#[cfg(test)]
mod complete_shapes_tests;
#[cfg(test)]
mod correct_code_tests;
#[cfg(test)]
mod hostile_tests;
#[cfg(test)]
mod python_text_tests;
#[cfg(test)]
mod receiver_tests;
#[cfg(test)]
mod tests;
