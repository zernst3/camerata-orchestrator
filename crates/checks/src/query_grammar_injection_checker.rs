//! `QueryGrammarInjectionChecker`: LEXICAL (comment-aware, not a bare regex) detection of
//! `SEC-NO-QUERY-GRAMMAR-INJECTION-1` — user-controlled data CONCATENATED or INTERPOLATED
//! into a query/filter/expression GRAMMAR string, rather than passed as a bound argument. See
//! the codebase-inspection hardening notes D3 and
//! `crates/rules/principles/universal/sec-no-query-grammar-injection-1.toml` (P3 already
//! grounded this rule id with CWE-943/74 + the PostgREST operators docs — this checker emits
//! under that SAME id rather than inventing a new one, exactly as D1/D2 reuse their own
//! P3-grounded ids).
//!
//! # Why this is an injection class, not "validate the param" hygiene
//!
//! A PostgREST `.or()`/`.filter()` string, a raw SQL query, a MongoDB `$where` clause, and an
//! LDAP filter string each have their OWN grammar — commas, parentheses, operator keywords —
//! distinct from ordinary data. Concatenating or interpolating user input into that grammar
//! lets an attacker inject additional clauses (an extra comma or closing paren reopens the
//! expression), exactly as string-built SQL does, even when every underlying call is otherwise
//! fully parameterized. **This is not contained by Row Level Security**: RLS restricts which
//! ROWS a correctly-formed query can see, but a grammar injection can forge a DIFFERENT query
//! entirely before RLS is ever evaluated — so "RLS probably contains it" is never a reason to
//! downgrade or hold this finding for review. Because this checker is deterministic (a floor
//! detector, not an LLM verdict), its findings never enter the AI calibration/citation-gate
//! pipeline in the first place (`report_export::is_ai_tier` keys on `confidence.is_some()` or
//! an `AI-` rule-id prefix, neither of which this checker's output carries) — see the module
//! doc on `weak_randomness_checker` for the identical D2 precedent, and the scan-path e2e test
//! in `crates/server/tests/query_grammar_injection_executor_e2e.rs` for the regression proof
//! that a co-present, CLEAN Row Level Security setup does not move this finding's severity or
//! bucket.
//!
//! # The four grammar families this checker recognizes
//!
//! - **PostgREST** `.or(...)` / `.or_(...)` (the Python client's underscore-suffixed form,
//!   since `or` is a reserved word there) / `.filter(...)` with a SINGLE string argument built
//!   via template-literal interpolation (`` `id.eq.${x}` ``) or `+` concatenation.
//! - **Raw SQL** issued via `.query(...)` / `.execute(...)` / `.raw(...)` whose first argument
//!   is a SQL string (starts with `select`/`insert`/`update`/`delete`) built the same way.
//! - **MongoDB `$where`**: an object property `$where: <expr>` whose value is interpolated or
//!   concatenated.
//! - **LDAP filters**: a `filter:` property passed to a `.search(...)` call whose value looks
//!   like an LDAP filter (`(attr=value)`) and is interpolated or concatenated.
//!
//! # The safe twin — bound arguments are never flagged
//!
//! `.eq(column, value)` and an `.ilike(column, pattern)` with a bound parameter are never
//! matched at all (this checker doesn't scan those method names — passing the value as a bound
//! argument the client library escapes is exactly the correct pattern). A `.filter(column, op,
//! value)` bound 3-argument form IS scanned (it shares a method name with the string-grammar
//! form) but is spared because it has MORE THAN ONE top-level argument — see
//! [`classify_call_args`]. A `.or()`/`.filter()` call whose single string argument is fully
//! STATIC (no `${...}`, no `+` concatenation) is also spared — a hand-written static filter
//! expression carries no user input at all.
//!
//! # Whose `filter` it is (#1736)
//!
//! Arrays, streams, data frames, jQuery and lodash have a `filter` as well, and a callback with a
//! `+` in it is ordinary code. A callback, a comparison and a named argument are never a query
//! text. A text with the grammar of PostgREST in it is always reported, and so is every text in
//! `.or(...)`. Any other text needs a condition in it, or a client in its chain or its file. The
//! `receiver` module holds these questions.
//!
//! # How the text is put together (#1741)
//!
//! JavaScript has template texts and `+`. Python, Ruby and Java have more ways, and the
//! `text_forms` module reads them and names the ones it doesn't. There a fixed value is no
//! finding, one that visibly comes from outside is a defect, and everything else is held for a
//! person ([`ViolationGrade::Review`]): see `value`.
//!
//! # What this deliberately does NOT do
//!
//! No string-literal awareness beyond simple quote-toggling, no cross-file identifier
//! tracking, and in JavaScript, Go and C# no attempt to prove the concatenated/interpolated
//! variable is ACTUALLY request-derived — ANY non-literal operand flowing into a query grammar string is flagged,
//! because the defect is the GRAMMAR being built from an expression at all, not the specific
//! provenance of that expression (a variable that looks internal today can become
//! request-derived after the next refactor, and the fix — bind, don't concatenate — is the
//! same either way). This mirrors `weak_randomness_checker`'s documented discipline: a false
//! negative on multi-line call arguments or cross-file expressions is explicitly preferred over
//! a false positive from a more aggressive parser.

use crate::arch_checker::{
    ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_HIGH, SEVERITY_MEDIUM,
};

mod code_lines;
mod origin;
mod receiver;
mod text_forms;
mod value;

use receiver::FileSigns;
use text_forms::Language;
use value::{Origin, Place};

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
        return (without_hash_comment(line).to_string(), false);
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

/// The line up to its `#` comment. A `#` in quotes is part of a text: `"id = #{id}"`.
fn without_hash_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match quote {
            Some(_) if ch == '\\' => escaped = true,
            Some(q) if ch == q => quote = None,
            Some(_) => {}
            None if ch == '#' => return &line[..idx],
            None if matches!(ch, '\'' | '"') => quote = Some(ch),
            None => {}
        }
    }
    match line.find('#') {
        // an apostrophe in a text over several lines opens no quote
        Some(pos) if quote.is_some() => &line[..pos],
        _ => line,
    }
}

/// Blanks the Python texts that go over several lines or stand alone as a description, because
/// a query in them is an example. What follows such a text keeps the depth of its first line.
fn without_long_texts(lines: Vec<String>) -> Vec<String> {
    let mut open: Option<(&str, usize)> = None;
    lines
        .into_iter()
        .map(|line| {
            if let Some((mark, indent)) = open {
                let Some(at) = line.find(mark) else {
                    return String::new();
                };
                open = None;
                return " ".repeat(indent + 4) + &line[at + mark.len()..];
            }
            let first = ["\"\"\"", "'''"]
                .into_iter()
                .filter_map(|mark| line.find(mark).map(|at| (at, mark)))
                .min();
            let Some((at, mark)) = first else {
                return line;
            };
            let indent = line.len() - line.trim_start().len();
            if line.matches(mark).count() % 2 == 1 {
                open = Some((mark, indent));
            }
            let alone = line[..at].trim().trim_matches(['r', 'R']).is_empty();
            if alone {
                let rest = line[at + mark.len()..].split_once(mark);
                return " ".repeat(indent) + rest.map_or("", |(_, rest)| rest);
            }
            line
        })
        .collect()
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

/// Whether `s` (already trimmed of surrounding whitespace) is a single literal: a fully
/// quoted/backtick string with no embedded unescaped matching quote, or a bare numeric
/// literal. Used to tell `'a' + 'b'` (static) apart from `'a' + userId` (a real
/// concatenation).
fn is_literal_segment(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() {
        return false;
    }
    let quoted = |q: char| s.starts_with(q) && s.ends_with(q) && s.len() >= 2;
    if quoted('\'') || quoted('"') || quoted('`') {
        return true;
    }
    // A bare numeric literal: digits, an optional single leading '-', '.', or '_' separators.
    s.chars()
        .enumerate()
        .all(|(i, c)| c.is_ascii_digit() || c == '.' || c == '_' || (i == 0 && c == '-'))
}

/// Split `e` on TOP-LEVEL `+` operators — quote-aware (a `+` inside a string literal, including
/// inside a template literal's `${...}` interpolation, is opaque and never a split point) and
/// depth-aware (a `+` inside a nested call/array/object argument is not top-level either).
/// Always returns at least one segment (the whole trimmed input) when no top-level `+` exists.
fn split_top_level_plus(e: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut depth: i32 = 0;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut start = 0usize;

    for (idx, ch) in e.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match quote {
            Some(q) => {
                if ch == '\\' {
                    escaped = true;
                } else if ch == q {
                    quote = None;
                }
            }
            None => match ch {
                '\'' | '"' | '`' => quote = Some(ch),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                '+' if depth == 0 => {
                    segments.push(e[start..idx].trim().to_string());
                    start = idx + ch.len_utf8();
                }
                _ => {}
            },
        }
    }
    segments.push(e[start..].trim().to_string());
    segments
}

/// Classify a single candidate expression (already isolated as one call argument, or one
/// object-property value) into an [`ExprShape`].
fn classify_expr(expr: &str) -> ExprShape {
    let e = expr.trim();
    if e.is_empty() {
        return ExprShape::NotAString;
    }
    // A template literal spanning the whole expression — the common PostgREST/SQL shape.
    if e.starts_with('`') && e.ends_with('`') && e.len() >= 2 {
        return if e.contains("${") {
            ExprShape::Interpolated
        } else {
            ExprShape::Static
        };
    }
    let segments = split_top_level_plus(e);
    if segments.len() > 1 {
        return if segments.iter().all(|s| is_literal_segment(s)) {
            ExprShape::Static
        } else {
            ExprShape::ConcatenatedWithVariable
        };
    }
    if is_literal_segment(e) {
        ExprShape::Static
    } else {
        ExprShape::NotAString
    }
}

/// A text that is put together from a value.
struct BuiltText {
    /// The parts of a sum, or the whole expression.
    segments: Vec<String>,
    /// The fixed parts of the text, or `None` when no part is written out.
    fixed: Option<String>,
    mechanism: &'static str,
    /// Nothing in the code shows that a value comes from outside, so a person decides.
    held: bool,
}

/// The text that `expr` puts together from a value, and how: `None` for a callback, a
/// comparison, a fixed text and everything else that is no such text (#1736). An expression with
/// branches is read branch by branch, so a condition around the text hides nothing.
fn built_text(expr: &str, place: Place) -> Option<BuiltText> {
    if receiver::is_callback(expr) {
        return None;
    }
    receiver::alternatives(expr)
        .into_iter()
        .filter(|part| !receiver::is_comparison(part))
        .filter_map(|part| built_part(&part, place))
        .min_by_key(|text| text.held)
}

fn built_part(part: &str, place: Place) -> Option<BuiltText> {
    let segments = split_top_level_plus(part);
    if place.language == Language::Other {
        let shape = classify_expr(part);
        let built = matches!(
            shape,
            ExprShape::Interpolated | ExprShape::ConcatenatedWithVariable
        );
        return built.then(|| BuiltText {
            fixed: receiver::fixed_parts(&segments),
            segments,
            mechanism: mechanism_for(shape),
            held: false,
        });
    }
    let text = text_forms::read(part, place.language)?;
    let start = place.lines[place.line].find(part);
    let place = Place {
        text: start.map_or(place.text, |start| (start, start + part.len())),
        ..place
    };
    let origins: Vec<Origin> = text.values.iter().map(|v| place.origin(v)).collect();
    if origins.iter().all(|origin| *origin == Origin::Fixed) {
        return None;
    }
    Some(BuiltText {
        held: !origins.contains(&Origin::Outside),
        segments,
        fixed: text.written.then_some(text.fixed),
        mechanism: text.how,
    })
}

/// Extract the raw content between a call's opening `(` (at byte offset `open_paren_byte` in
/// `code`, which MUST point at a `(` character) and its matching closing `)`, treating
/// `'`/`"`/`` ` `` as OPAQUE string delimiters (everything between a matching pair, including
/// any nested parens from a `${...}` interpolation, is ignored for depth-counting purposes —
/// the true call boundary is always OUTSIDE the string). Returns `(inner_content,
/// close_paren_byte)`, or `None` if the call is unterminated on this line (a bounded, per-line
/// lexical checker never scans across lines for this — see the module doc).
fn extract_call_inner(code: &str, open_paren_byte: usize) -> Option<(String, usize)> {
    if code.as_bytes().get(open_paren_byte) != Some(&b'(') {
        return None;
    }
    let mut depth: i32 = 1;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut end: Option<usize> = None;

    for (idx, ch) in code.char_indices() {
        if idx <= open_paren_byte {
            continue;
        }
        if escaped {
            escaped = false;
            continue;
        }
        match quote {
            Some(q) => {
                if ch == '\\' {
                    escaped = true;
                } else if ch == q {
                    quote = None;
                }
            }
            None => match ch {
                '\'' | '"' | '`' => quote = Some(ch),
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(idx);
                        break;
                    }
                }
                _ => {}
            },
        }
    }

    end.map(|e| (code[open_paren_byte + 1..e].to_string(), e))
}

/// Split a call's inner content into TOP-LEVEL comma-separated arguments — quote-aware (a comma
/// inside a string is never a split point) and depth-aware (a comma inside a nested
/// call/array/object argument is not top-level). Returns an empty vec for an empty (whitespace-
/// only) call.
fn split_top_level_args(inner: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut depth: i32 = 0;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut start = 0usize;

    for (idx, ch) in inner.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match quote {
            Some(q) => {
                if ch == '\\' {
                    escaped = true;
                } else if ch == q {
                    quote = None;
                }
            }
            None => match ch {
                '\'' | '"' | '`' => quote = Some(ch),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => {
                    args.push(inner[start..idx].trim().to_string());
                    start = idx + 1;
                }
                _ => {}
            },
        }
    }
    let tail = inner[start..].trim().to_string();
    if !tail.is_empty() || !args.is_empty() {
        args.push(tail);
    }
    args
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

/// One detected grammar-injection call site on a single line.
struct Hit {
    /// The API surface named in the message (`".or("`, `".query("`, `"$where"`, `"filter"`).
    api: &'static str,
    /// The offending expression, verbatim (for the `object` field and the detail text).
    expr: String,
    /// How the expression was built — feeds the message's mechanism clause.
    mechanism: &'static str,
    /// See [`BuiltText::held`].
    held: bool,
}

fn mechanism_for(shape: ExprShape) -> &'static str {
    match shape {
        ExprShape::Interpolated => "template-literal interpolation (`${...}`)",
        ExprShape::ConcatenatedWithVariable => "string concatenation (`+`)",
        _ => "an unbound expression",
    }
}

/// PostgREST `.or()`/`.or_()`/`.filter()` with a SINGLE string argument built via interpolation
/// or concatenation. A call with more than one top-level argument is the BOUND form
/// (`.filter(column, operator, value)`) and is never flagged, regardless of content. Neither is
/// the `filter` of an array, a stream, a data frame or a page library: see [`receiver`].
fn postgrest_violation(place: Place, file: FileSigns) -> Option<Hit> {
    let Place { lines, line, .. } = place;
    let code = &lines[line];
    let mut search_from = 0usize;
    // a defect further on in the line goes before a call that is held
    let mut held = None;
    loop {
        let Some((needle, pos)) = find_first_needle(code, POSTGREST_NEEDLES, search_from) else {
            return held;
        };
        // A callback can hold a query of its own, so the search goes on inside the call.
        search_from = pos + needle.len();
        let Some((inner, _)) = extract_call_inner(code, search_from - 1) else {
            continue;
        };
        let args = split_top_level_args(&inner);
        let [arg] = args.as_slice() else {
            continue;
        };
        let is_or = needle != ".filter(";
        let value = match receiver::named_argument(arg) {
            // `.filter(name='a' + b)` binds a value to a column.
            Some(_) if !is_or => continue,
            Some((_, value)) => value,
            None => arg,
        };
        let Some(text) = built_text(value, place) else {
            continue;
        };
        let chain = origin::full_chain(lines, line, pos);
        if receiver::is_client_filter(is_or, &text.segments, text.fixed.as_deref(), &chain, file) {
            let hit = Hit {
                api: needle,
                expr: arg.clone(),
                mechanism: text.mechanism,
                held: text.held,
            };
            if !hit.held {
                return Some(hit);
            }
            held.get_or_insert(hit);
        }
    }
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

/// A raw SQL string issued via `.query(`/`.execute(`/`.raw(` whose FIRST argument is a SQL
/// string built via interpolation or concatenation. A parameterized call
/// (`.query("SELECT ... WHERE id = $1", [id])`) has no `${...}`/`+`-with-a-variable in its
/// first argument at all, so `classify_expr` reports it `Static` and it is spared.
fn raw_sql_violation(place: Place) -> Option<Hit> {
    let Place { lines, line, .. } = place;
    let code = &lines[line];
    let mut search_from = 0usize;
    let mut held = None;
    loop {
        let Some((needle, pos)) = find_first_needle(code, RAW_QUERY_NEEDLES, search_from) else {
            return held;
        };
        let open_idx = pos + needle.len() - 1;
        match extract_call_inner(code, open_idx) {
            Some((inner, close_idx)) => {
                let args = split_top_level_args(&inner);
                if let Some(first) = args.first() {
                    // in JavaScript the text as it stands, with its names in it
                    let written = |text: &BuiltText| match place.language {
                        Language::Other => first.clone(),
                        _ => text.fixed.clone().unwrap_or_default(),
                    };
                    let is_sql = |text: &str| {
                        starts_with_sql_keyword(text)
                            && receiver::is_sql(text, &origin::full_chain(lines, line, pos))
                    };
                    let text = built_part(first, place).filter(|text| is_sql(&written(text)));
                    if let Some(text) = text {
                        let hit = Hit {
                            api: needle,
                            expr: first.clone(),
                            mechanism: text.mechanism,
                            held: text.held,
                        };
                        if !hit.held {
                            return Some(hit);
                        }
                        held.get_or_insert(hit);
                    }
                }
                search_from = close_idx + 1;
            }
            None => search_from = pos + needle.len(),
        }
    }
}

/// Extract the value expression starting at `s` (already positioned right after a property's
/// `:`), stopping at the first TOP-LEVEL `,`, `}`, or `)` — quote- and depth-aware, mirroring
/// [`split_top_level_args`]'s discipline for a single value rather than a full argument list.
fn extract_property_value(s: &str) -> String {
    let mut depth: i32 = 0;
    let mut quote: Option<char> = None;
    let mut escaped = false;

    for (idx, ch) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match quote {
            Some(q) => {
                if ch == '\\' {
                    escaped = true;
                } else if ch == q {
                    quote = None;
                }
            }
            None => match ch {
                '\'' | '"' | '`' => quote = Some(ch),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' if depth == 0 => return s[..idx].trim().to_string(),
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => return s[..idx].trim().to_string(),
                _ => {}
            },
        }
    }
    s.trim().to_string()
}

/// A MongoDB `$where` clause (a raw JS-expression escape hatch in the Mongo query language)
/// whose value is interpolated or concatenated. Scans the whole line for the `$where:` literal
/// rather than requiring a specific enclosing call name — `$where` is a rare, unambiguous
/// token that only ever appears as this Mongo property key.
fn mongo_where_violation(place: Place) -> Option<Hit> {
    let code = &place.lines[place.line];
    let idx = code.find("$where")?;
    let rest = &code[idx + "$where".len()..];
    let colon_rel = rest.find(':')?;
    let value = extract_property_value(rest[colon_rel + 1..].trim_start());
    let text = built_text(&value, place)?;
    Some(Hit {
        api: "$where",
        expr: value,
        mechanism: text.mechanism,
        held: text.held,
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
fn ldap_filter_violation(place: Place) -> Option<Hit> {
    let code = &place.lines[place.line];
    if !code.contains(".search(") {
        return None;
    }
    let idx = code.find("filter:").or_else(|| code.find("filter :"))?;
    let after = &code[idx..];
    let colon_rel = after.find(':')?;
    let value = extract_property_value(after[colon_rel + 1..].trim_start());
    let text = built_text(&value, place)?;
    looks_like_ldap_filter(&value).then_some(Hit {
        api: "filter",
        expr: value,
        mechanism: text.mechanism,
        held: text.held,
    })
}

fn message_for(hit: &Hit) -> String {
    let api = hit.api.trim_end_matches('(');
    if hit.held {
        return format!(
            "`{api}` puts a value into the text of a query via {mechanism}. The code around it \
             doesn't show where the value comes from. If somebody outside can choose it, they can \
             change what the query asks for, and Row Level Security doesn't prevent that. If it \
             only ever holds a text that the code itself sets, such as the name of a table, a \
             number or a value that was checked against a fixed list, nothing is wrong here. \
             Follow the value to where it is set. When it comes from outside, pass it as a bound \
             argument (e.g. `.eq(column, value)` or a parameterized query). Expression: `{}`.",
            hit.expr,
            mechanism = hit.mechanism,
        );
    }
    format!(
        "`{api}` is built via {mechanism} rather than a bound argument, so user-controlled data \
         can inject additional clauses into the query/filter GRAMMAR itself — an extra comma or \
         closing paren reopens the expression to add arbitrary conditions or columns, exactly as \
         string-concatenated SQL does. This is an injection class (CWE-943/CWE-74), not an \
         input-validation nicety, and it is NOT contained by Row Level Security: RLS restricts \
         which rows a correctly-formed query can see, but a grammar injection forges a DIFFERENT \
         query before RLS is ever evaluated. Rewrite this using the client library's bound-\
         argument methods (e.g. `.eq(column, value)` chains instead of a string-built `.or()`/\
         `.filter()`, a parameterized query instead of an interpolated SQL string) or escape the \
         grammar's reserved characters if a literal string is unavoidable. Offending expression: \
         `{}`.",
        hit.expr,
        mechanism = hit.mechanism,
    )
}

fn violations_in_file(path: &str, content: &str) -> Vec<ArchViolation> {
    let hash_comments = is_hash_comment_language(path);
    let mut in_block_comment = false;
    let lines: Vec<String> = content
        .lines()
        .map(|raw| {
            let (code, next_in_block) = strip_comments(raw, in_block_comment, hash_comments);
            in_block_comment = next_in_block;
            code
        })
        .collect();
    let language = Language::of(path);
    let lines = if language == Language::Python {
        without_long_texts(lines)
    } else {
        lines
    };
    let file = receiver::file_signs(&lines);
    let statements = match language {
        Language::Python => code_lines::statements(&lines),
        _ => Vec::new(),
    };
    let mut violations = Vec::new();

    for idx in 0..lines.len() {
        let place = Place {
            lines: &lines,
            line: idx,
            language,
            statements: &statements,
            text: (0, lines[idx].len()),
        };
        let hits = [
            postgrest_violation(place, file),
            raw_sql_violation(place),
            mongo_where_violation(place),
            ldap_filter_violation(place),
        ];
        for hit in hits.into_iter().flatten() {
            violations.push(ArchViolation {
                grade: if hit.held {
                    ViolationGrade::Review
                } else {
                    ViolationGrade::Defect
                },
                rule_id: RULE_QUERY_GRAMMAR_INJECTION.to_string(),
                file: path.to_string(),
                line: idx + 1,
                object: Some(hit.expr.clone()),
                severity: if hit.held {
                    SEVERITY_MEDIUM
                } else {
                    SEVERITY_HIGH
                },
                message: message_for(&hit),
            });
        }
    }

    violations
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view<'a>(files: &'a [(String, String)]) -> RepoView<'a> {
        RepoView {
            spec: "test/repo",
            files,
        }
    }

    fn files(pairs: Vec<(&str, &str)>) -> Vec<(String, String)> {
        pairs
            .into_iter()
            .map(|(p, c)| (p.to_string(), c.to_string()))
            .collect()
    }

    fn rule_hits(vs: &[ArchViolation]) -> Vec<&ArchViolation> {
        vs.iter()
            .filter(|v| v.rule_id == RULE_QUERY_GRAMMAR_INJECTION)
            .collect()
    }

    // ── positives: PostgREST ────────────────────────────────────────────────

    #[test]
    fn flags_or_with_template_interpolation_as_high() {
        let f = files(vec![(
            "src/api/orders.ts",
            "const { data } = await supabase.from('orders').or(`user_id.eq.${req.query.userId},status.eq.${req.query.status}`);\n",
        )]);
        let hits = QueryGrammarInjectionChecker.check(&view(&f));
        let vs = rule_hits(&hits);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(
            vs[0].severity, SEVERITY_HIGH,
            "not medium/needs-review: {vs:#?}"
        );
        assert_eq!(vs[0].line, 1);
        assert!(vs[0].message.contains("Row Level Security"));
    }

    #[test]
    fn flags_python_or_underscore_with_concatenation_as_high() {
        let f = files(vec![(
            "app/orders.py",
            "query = query.or_('status.eq.active,user_id.eq.' + request.args['user_id'])\n",
        )]);
        let hits = QueryGrammarInjectionChecker.check(&view(&f));
        let vs = rule_hits(&hits);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_HIGH);
    }

    #[test]
    fn flags_filter_with_single_interpolated_argument_as_high() {
        let f = files(vec![(
            "src/api/search.ts",
            "const rows = await table.filter(`name.ilike.*${term}*`);\n",
        )]);
        let hits = QueryGrammarInjectionChecker.check(&view(&f));
        let vs = rule_hits(&hits);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_HIGH);
    }

    // ── positives: raw SQL / Mongo / LDAP ──────────────────────────────────

    #[test]
    fn flags_raw_sql_template_interpolation_as_high() {
        let f = files(vec![(
            "src/db/orders.ts",
            "const rows = await db.query(`SELECT * FROM orders WHERE id = ${orderId}`);\n",
        )]);
        let hits = QueryGrammarInjectionChecker.check(&view(&f));
        let vs = rule_hits(&hits);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_HIGH);
    }

    #[test]
    fn flags_raw_sql_concatenation_as_high() {
        let f = files(vec![(
            "src/db/orders.ts",
            "await connection.execute('SELECT * FROM orders WHERE id = ' + orderId);\n",
        )]);
        let hits = QueryGrammarInjectionChecker.check(&view(&f));
        let vs = rule_hits(&hits);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_HIGH);
    }

    #[test]
    fn flags_mongo_where_interpolation_as_high() {
        let f = files(vec![(
            "src/db/users.js",
            "db.users.find({ $where: `this.name == '${username}'` });\n",
        )]);
        let hits = QueryGrammarInjectionChecker.check(&view(&f));
        let vs = rule_hits(&hits);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_HIGH);
    }

    #[test]
    fn flags_ldap_filter_interpolation_as_high() {
        let f = files(vec![(
            "src/directory/lookup.js",
            "client.search(base, { filter: `(uid=${username})` }, cb);\n",
        )]);
        let hits = QueryGrammarInjectionChecker.check(&view(&f));
        let vs = rule_hits(&hits);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_HIGH);
    }

    // ── safe twins: bound arguments ─────────────────────────────────────────

    #[test]
    fn eq_bound_argument_is_never_flagged() {
        // `.eq(` isn't even a scanned method name — a bound value is always safe.
        let f = files(vec![(
            "src/api/orders.ts",
            "const rows = await table.eq('status', status);\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn ilike_bound_argument_is_never_flagged() {
        let f = files(vec![(
            "src/api/search.ts",
            "const rows = await table.ilike('name', pattern);\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn filter_bound_three_argument_form_is_never_flagged() {
        let f = files(vec![(
            "src/api/orders.ts",
            "const rows = await table.filter('status', 'eq', status);\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn or_with_a_static_string_is_never_flagged() {
        let f = files(vec![(
            "src/api/orders.ts",
            "const rows = await table.or('status.eq.active,status.eq.pending');\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn or_with_a_static_template_literal_is_never_flagged() {
        let f = files(vec![(
            "src/api/orders.ts",
            "const rows = await table.or(`status.eq.active,status.eq.pending`);\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn parameterized_sql_with_numbered_placeholder_is_never_flagged() {
        let f = files(vec![(
            "src/db/orders.ts",
            "const rows = await db.query('SELECT * FROM orders WHERE id = $1', [orderId]);\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn parameterized_sql_via_template_literal_with_no_interpolation_is_never_flagged() {
        let f = files(vec![(
            "src/db/orders.ts",
            "const rows = await db.query(`SELECT * FROM orders WHERE id = $1`, [orderId]);\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn array_prototype_filter_callback_is_never_flagged() {
        let f = files(vec![(
            "src/lib/util.ts",
            "const active = items.filter(x => x.status === 'active');\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn array_prototype_find_is_not_scanned_at_all() {
        let f = files(vec![(
            "src/lib/util.ts",
            "const item = items.find(x => x.id === id);\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn ldap_search_with_a_static_filter_is_never_flagged() {
        let f = files(vec![(
            "src/directory/lookup.js",
            "client.search(base, { filter: '(uid=service-account)' }, cb);\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn mongo_find_without_where_is_never_flagged() {
        let f = files(vec![(
            "src/db/users.js",
            "db.users.find({ status: `${status}` });\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    // ── scoping / hygiene ────────────────────────────────────────────────────

    #[test]
    fn non_matching_extension_is_not_scoped_in() {
        let f = files(vec![(
            "README.md",
            "table.or(`user_id.eq.${req.query.id}`)\n",
        )]);
        assert!(!crate::arch_checker::checker_applies(
            &QueryGrammarInjectionChecker,
            &f
        ));
    }

    #[test]
    fn vendor_and_build_output_paths_are_skipped() {
        let f = files(vec![
            (
                "node_modules/pkg/index.js",
                "table.or(`user_id.eq.${req.query.id}`)\n",
            ),
            (
                "apps/ui/dist/bundle.js",
                "table.or(`user_id.eq.${req.query.id}`)\n",
            ),
        ]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn ignores_a_line_comment_occurrence() {
        let f = files(vec![(
            "a.ts",
            "// table.or(`user_id.eq.${req.query.id}`); is banned\nconst x = 1;\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn ignores_a_block_comment_occurrence() {
        let f = files(vec![(
            "a.ts",
            "/* table.or(`user_id.eq.${req.query.id}`); */\nconst x = 1;\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn ignores_a_python_hash_comment_occurrence() {
        let f = files(vec![(
            "app.py",
            "# query.or_('status.eq.' + status)\nx = 1\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn empty_file_does_not_panic() {
        let f = files(vec![("a.ts", "")]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn unterminated_call_does_not_panic() {
        let f = files(vec![("a.ts", "table.or(`user_id.eq.${req.query.id}\n")]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn non_ascii_content_does_not_panic() {
        let f = files(vec![(
            "a.ts",
            "// 日本語のコメント\nconst rows = await table.eq('status', status);\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn empty_or_call_does_not_panic_or_flag() {
        let f = files(vec![("a.ts", "table.or();\n")]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    // ── mutation-gap tests (the master sequence plan section 2b) ────────

    /// The scan gates each checker on its interest globs: if they stopped matching, the checker
    /// would silently never run on any repo.
    #[test]
    fn the_checker_applies_to_every_language_it_reads() {
        for path in [
            "a.ts", "a.tsx", "a.js", "a.jsx", "a.py", "a.go", "a.rb", "a.java", "a.cs",
        ] {
            let f = files(vec![(path, "x\n")]);
            assert!(
                crate::arch_checker::checker_applies(&QueryGrammarInjectionChecker, &f),
                "{path}"
            );
        }
        let f = files(vec![("a.md", "x\n")]);
        assert!(!crate::arch_checker::checker_applies(
            &QueryGrammarInjectionChecker,
            &f
        ));
    }

    #[test]
    fn a_static_plus_join_of_literals_is_never_flagged() {
        let f = files(vec![("a.ts", "table.or('a.eq.1,' + 'b.eq.2');\n")]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn a_template_literal_concatenated_with_a_variable_is_flagged() {
        // Starts with a backtick but is not one template literal: a `+` chain with a variable.
        let f = files(vec![("a.ts", "table.or(`user_id.eq.` + userId);\n")]);
        assert_eq!(
            rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).len(),
            1
        );
        // Ends with a backtick but does not start with one.
        let f = files(vec![("a.ts", "table.or(prefix + `.eq.1`);\n")]);
        assert_eq!(
            rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).len(),
            1
        );
    }

    #[test]
    fn a_nested_call_in_a_concatenated_argument_does_not_end_the_call_early() {
        let f = files(vec![("a.ts", "table.or(build(x) + ',status.eq.1');\n")]);
        assert_eq!(
            rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).len(),
            1
        );
    }

    #[test]
    fn a_bound_filter_whose_first_argument_has_a_nested_call_is_never_flagged() {
        let f = files(vec![(
            "a.ts",
            "table.filter(col(a) + suffix, 'eq', value);\n",
        )]);
        assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn the_earliest_call_on_a_line_is_the_one_reported() {
        let f = files(vec![("a.ts", "t.filter(`x.${p}`).or(`y.${q}`);\n")]);
        let hits = QueryGrammarInjectionChecker.check(&view(&f));
        let vs = rule_hits(&hits);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].object.as_deref(), Some("`x.${p}`"));
    }

    #[test]
    fn a_mongo_where_value_with_a_nested_call_is_read_whole() {
        let f = files(vec![(
            "a.js",
            "db.users.find({ $where: build(a, b) + userInput });\n",
        )]);
        let hits = QueryGrammarInjectionChecker.check(&view(&f));
        let vs = rule_hits(&hits);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].object.as_deref(), Some("build(a, b) + userInput"));
    }

    // ── #1736: which `.filter(...)` is a query ─────────────────────────────

    /// The number of findings for one file.
    fn count(path: &str, source: &str) -> usize {
        let f = files(vec![(path, source)]);
        rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).len()
    }

    /// Ordinary code. Before #1736 every line here was reported because of its `+` or `${...}`.
    const ORDINARY: &[(&str, &str)] = &[
        ("a.js", "items.filter((x) => x.price + x.tax > 10);"),
        ("a.js", "items.filter(x => x.price + x.tax);"),
        ("a.js", "items.filter(async (x) => x.a + x.b);"),
        (
            "a.ts",
            "items.filter((x: Item): x is Paid => x.a + x.b > 1);",
        ),
        ("a.js", "names.filter((n) => 'Hello ' + n !== label);"),
        ("a.js", "lines.filter((line) => /^\\s+at /.test(line));"),
        (
            "a.js",
            "_.filter(items.concat(more)).filter(x => x.a + x.b);",
        ),
        ("a.js", "_(items).filter(x => x.a + x.b > 1).value();"),
        ("a.js", "$('li').filter('.' + name).show();"),
        ("a.js", "$rows.filter(`tr.${kind}`).remove();"),
        ("a.js", "d3.selectAll('circle').filter('.' + kind);"),
        (
            "a.js",
            "items.filter(function (x) { return x.price + x.tax > 10; });",
        ),
        (
            "a.js",
            "d3.selectAll('circle').data(rows).filter('.' + kind);",
        ),
        ("a.js", "bits.or(low + 1);"),
        ("a.js", "rows.filter(low + high);"),
        (
            "A.java",
            "items.stream().filter(x -> x.price() + x.tax() > 10).toList();",
        ),
        ("A.cs", "items.Select(f).filter(x => x.Price + x.Tax > 10);"),
        ("a.py", "df.filter(pl.col('price') + pl.col('tax') > 10)"),
        ("a.py", "df.filter('price > ' + str(low))"),
        ("a.py", "rows.filter(lambda r: r.price + r.tax > 10)"),
        (
            "a.py",
            "session.query(User).filter(User.first + ' ' + User.last == name)",
        ),
        ("a.py", "User.objects.filter(name='Dr. ' + name)"),
        ("a.js", "task.execute('update ' + name);"),
        // the name holds something of another library
        (
            "a.js",
            "const q = $('tr');\nif (all) {\n  q.filter('[data-id=' + id + ']');\n  q.filter('ul > .' + kind);\n}",
        ),
        (
            "a.js",
            "const all = $(table)\n  .find('tr');\nconst odd = all.not('.even');\nodd.filter(`tr.${kind}`);",
        ),
        (
            "a.py",
            "import pandas as pd\nprices = pd.read_csv(path)\nprices.filter('price > ' + str(low))",
        ),
        (
            "a.js",
            "import { createClient } from '@supabase/supabase-js';\nrows.filter('.' + kind);\nrows.filter(`li.${kind}`);\nrows.filter('#' + id);",
        ),
        ("a.js", "menu.raw('select ' + label);"),
        ("a.js", "users.find({ $where: () => this.a + this.b > 3 });"),
        (
            "a.js",
            "fuse.search(q, { filter: (item) => item.a + item.b > 3 });",
        ),
    ];

    /// Unsafe forms the check missed before #1736.
    const NEWLY_FOUND: &[(&str, &str)] = &[
        ("a.ts", "query.or(('user_id.eq.' + id));"),
        ("a.ts", "query.or(all ? 'a.eq.1' : `user_id.eq.${id}`);"),
        ("a.ts", "ids.filter((id) => rows.or(`user_id.eq.${id}`));"),
    ];

    /// Every unsafe form the check reported before #1736. All of them stay reported.
    const UNSAFE: &[(&str, &str)] = &[
        // the text holds the grammar, whatever the receiver is called
        ("a.ts", "rows.or(`user_id.eq.${id},status.eq.${status}`);"),
        ("a.ts", "rows.or('user_id.eq.' + id);"),
        ("a.ts", "rows.or(prefix + `.eq.1`);"),
        ("a.ts", "rows.or(build(x) + ',status.eq.1');"),
        ("a.ts", "rows.filter(`name.ilike.*${term}*`);"),
        ("a.ts", "rows.filter('name=eq.' + name);"),
        ("a.ts", "rows.filter(`x.${rest}`);"),
        ("a.ts", "rows.filter(`${column}.${operator}.${value}`);"),
        (
            "a.py",
            "query = query.or_('status.eq.active,user_id.eq.' + user_id)",
        ),
        // no other library takes a text in `or`
        ("a.ts", "rows.or(`${first},${second}`);"),
        ("a.ts", "rows.or('(' + first + ')');"),
        // the receiver shows the client
        (
            "a.ts",
            "supabase.from('orders').select('id').filter(first + second);",
        ),
        ("a.ts", "supabase.from('orders').filter(`${anything}`);"),
        ("a.ts", "query.or(first + second);"),
        ("a.ts", "query.filter('(' + first + ')');"),
        ("a.py", "session.query(User).filter('name = ' + name)"),
        ("a.py", "User.objects.filter('name = ' + name)"),
        // an operator around the text hides nothing
        ("a.ts", "query.or(all ? 'a.eq.1' : 'user_id.eq.' + id);"),
        ("a.ts", "query.or(given || 'user_id.eq.' + id);"),
        ("a.ts", "query.or(kind === 1 && 'user_id.eq.' + id);"),
        // a named argument of the Python client
        ("a.py", "query.or_(filters='user_id.eq.' + user_id)"),
        // the text is SQL, or an unknown receiver gets a condition
        ("a.py", "table.filter(\"name = '\" + name + \"'\")"),
        ("a.ts", "$supabase.from('orders').filter(first + second);"),
        ("a.ts", "$rows.filter('name.eq.' + name);"),
        // OData, the filter language of Microsoft Graph
        (
            "a.ts",
            "graph.api('/users').filter(\"mail eq '\" + mail + \"'\");",
        ),
        (
            "a.ts",
            "graph.api('/users').filter(`startswith(displayName,'${q}')`);",
        ),
        (
            "A.java",
            "graph.users().buildRequest().filter(\"startswith(displayName,'\" + q + \"')\").get();",
        ),
        ("a.ts", "graph.api(path).filter(`age ge ${age}`);"),
        ("a.ts", "rows.filter('id in(' + ids + ')');"),
        // another library in the file changes nothing for this call
        (
            "a.py",
            "import pandas as pd\nq = session.query(User)\nq = q.filter(\"name = '\" + name + \"'\")",
        ),
        (
            "a.py",
            "import pandas as pd\nq = select(User).filter(\"name = '\" + name + \"'\")",
        ),
        (
            "a.py",
            "import pandas as pd\nq = select(User).filter(\"age > \" + age)",
        ),
        ("a.js", "$('a').show();\nq.filter(\"name = '\" + name + \"'\");"),
        (
            "a.js",
            "import * as d3 from 'd3';\nimport { createClient } from '@supabase/supabase-js';\nrows.filter(first + second);",
        ),
        (
            "a.ts",
            "const q = supabase.from('orders').select();\nif (all) {\n  q.filter(first + second);\n}",
        ),
        // the name belongs to another function
        (
            "a.js",
            "function a() {\n  const q = $('tr');\n  q.show();\n}\nfunction b(q) {\n  q.filter(\"name = '\" + name + \"'\");\n}",
        ),
        (
            "a.js",
            "const q = $('tr');\nfunction b(q) {\n  q.filter(\"name = '\" + name + \"'\");\n}",
        ),
        ("a.ts", "appDataSource.query('select id ' + rest);"),
        // the other three families
        (
            "a.ts",
            "db.query(`SELECT id FROM orders WHERE id = ${id}`);",
        ),
        (
            "a.ts",
            "db.query('SELECT id FROM orders WHERE id = ' + id);",
        ),
        ("a.ts", "db.query('select ' + columns + rest);"),
        (
            "a.ts",
            "orderRepository.query(`select ${columns} ${rest}`);",
        ),
        ("a.ts", "run.query('SELECT ' + columns + rest);"),
        ("a.ts", "run.query('select ' + columns + ' from orders');"),
        ("a.ts", "db.execute('delete from orders where id = ' + id);"),
        ("a.ts", "knex.raw(`update orders set state = '${state}'`);"),
        ("a.js", "users.find({ $where: 'this.name == ' + name });"),
        ("a.js", "users.find({ $where: a + b });"),
        (
            "a.js",
            "client.search(base, { filter: '(uid=' + name + ')' });",
        ),
    ];

    #[test]
    fn an_ordinary_filter_is_never_reported() {
        let wrong: Vec<_> = ORDINARY.iter().filter(|(p, c)| count(p, c) != 0).collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn every_unsafe_form_is_reported() {
        let lost: Vec<_> = UNSAFE
            .iter()
            .chain(NEWLY_FOUND)
            .filter(|(p, c)| count(p, c) != 1)
            .collect();
        assert!(lost.is_empty(), "{lost:#?}");
    }

    /// The client is found when the chain is spread over lines, and through its import.
    #[test]
    fn the_client_is_found_above_the_call_or_through_its_import() {
        let chain = "const { data } = await db\n  .from('orders')\n  .select(\n    'id',\n  )\n  .filter(first + second);\n";
        assert_eq!(count("a.ts", chain), 1);
        let import =
            "import { createClient } from '@supabase/supabase-js';\nrows.filter(first + second);\n";
        assert_eq!(count("a.ts", import), 1);
        let array = "const all = Array.from(set)\n  .filter(first + second);\n";
        assert_eq!(count("a.ts", array), 0);
    }

    /// A file that uses the client also holds ordinary code.
    #[test]
    fn a_client_in_the_file_makes_no_callback_a_query() {
        let import = "import { createClient } from '@supabase/supabase-js';\n";
        for (path, code) in ORDINARY {
            if path.ends_with(".js") && !code.starts_with("rows.") {
                assert_eq!(count(path, &format!("{import}{code}\n")), 0, "{code}");
            }
        }
    }
}
