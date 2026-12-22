//! `DynamicSqlExecInjectionChecker`: detects `SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1` —
//! a SQL/plpgsql `FUNCTION` (or `PROCEDURE`) whose body `EXECUTE`s a dynamically-assembled
//! query string built via NON-QUOTING interpolation — `||` string concatenation, or a
//! `format()` call using the non-escaping `%s` placeholder — rather than `format()`'s own
//! escaping placeholders (`%L` quotes a literal, `%I` quotes an identifier) or a bound
//! `EXECUTE '...' USING ...` argument. A function that `EXECUTE`s one of its own parameters as
//! the whole statement is the same defect with nothing left to interpolate, and is reported too.
//!
//! # Why this is a distinct gap from `SEC-NO-QUERY-GRAMMAR-INJECTION-1`
//!
//! `query_grammar_injection_checker` catches raw-SQL concatenation in APPLICATION code
//! (`.query(...)`, `.execute(...)`, `.raw(...)` calls in TS/JS/Python/Go/Ruby/Java/C#) — but
//! it only scans those language extensions, never `.sql` files, and it has no concept of a
//! plpgsql function body at all. A migration that defines a `SECURITY DEFINER` (or plain)
//! Postgres function whose body dynamically builds and `EXECUTE`s a query string from one of
//! its own parameters is a DIFFERENT shape of the same CWE-89 defect, invisible to every
//! existing checker — this was the one detection miss found on an unseen hold-out repo (see
//! the hardening-cycle writeup this closes, private working notes).
//!
//! # The mechanism, precisely
//!
//! A finding requires an `EXECUTE` of SQL the caller sends (see the next section), or BOTH:
//! 1. the function body contains an `EXECUTE` statement (plpgsql's dynamic-SQL execution
//!    statement — covers `EXECUTE '...'`, `EXECUTE format(...)`, and `RETURN QUERY EXECUTE
//!    ...`, since the search is for the bare keyword wherever it appears), AND
//! 2. the executed expression is assembled via NON-QUOTING interpolation: a `format()` call
//!    whose template string contains the literal `%s` placeholder (which does NOT escape its
//!    argument — unlike `%L`, which quotes a literal, or `%I`, which quotes an identifier)
//!    paired with at least one NON-LITERAL argument, OR a top-level `||` concatenation chain
//!    with at least one non-literal segment.
//!
//! For the second form this does NOT attempt to prove the non-literal operand is actually
//! request-derived, nor does it require it to textually match one of the function's declared
//! parameter names. ANY expression that is neither fixed text nor quoted and flows into the
//! executed string through one of these two channels is flagged. A hand-rolled local variable
//! that looks "internal" today can become caller-derived after the next refactor, and the fix is
//! the same either way.
//!
//! # SQL the caller sends
//!
//! `EXECUTE p_sql` runs whatever the caller passes. The statement counts as the caller's when it
//! is an input parameter of the function (by name, as `$1`, in parentheses, cast or written
//! `function.parameter`) or a local variable that was only ever set from one. A variable that is
//! also set from something else is left alone, and so is a parameter the body assigns to first.
//! The message says to remove the function or give it one single named job, because quoting a
//! whole statement protects nothing. See [`super::query_text`].
//!
//! # Severity: who can call it drives it
//!
//! A dynamic-SQL function nobody outside can reach is still a real defect (HIGH), but one an API
//! caller can reach is CRITICAL: they can use the injection directly. A new function is reachable
//! until `public`, `anon` and `authenticated` have each lost the right to call it. See
//! [`super::function_access`]. This mirrors `rls_checker`'s own reachability-driven severity key
//! (see its `SEVERITY_INFO` doc comment): the technical defect is identical either way and what
//! changes is who can trigger it.
//!
//! # Safe twins — the class boundary
//!
//! - `format('... %L ...', p)` / `format('... %I ...', p)` — the ESCAPING placeholders. A
//!   template with no `%s` at all is never flagged, regardless of its arguments.
//! - `EXECUTE '... $1 ...' USING p` — a bound argument; `USING` is Postgres's own
//!   parameterized dynamic-SQL form, exactly analogous to a prepared-statement placeholder.
//! - `'... ' || quote_literal(p)`, and `quote_ident` or `quote_nullable` in its place: the way the
//!   PostgreSQL manual shows. One operand in the same statement without them still counts.
//! - A local variable of which every assignment is built from fixed text and quoted values alone.
//! - A fully static query string with no interpolation at all.
//! - `format()`/`||` where every operand is a literal (a quoted string, a number, `NULL`) —
//!   carries no runtime-determined content, so there is nothing to inject.
//!
//! # Intra-function dataflow: the build-then-EXECUTE idiom
//!
//! The inline shape above (`EXECUTE format(...)` / `EXECUTE '...' || p` with the unsafe
//! expression written directly at the `EXECUTE` site) is not the only way plpgsql code builds
//! dynamic SQL — arguably the MORE common idiom assembles the string into a local variable
//! first, then `EXECUTE`s the variable:
//!
//! ```sql
//! declare v_sql text;
//! begin
//!   v_sql := 'select * from reports where name = ' || p_name;
//!   execute v_sql;
//! end;
//! ```
//!
//! [`unsafe_dynamic_exec`] tracks this with a single forward scan over the (comment-stripped)
//! body, bounded to that ONE function — no cross-function analysis, matching every other
//! checker in this corpus's "a function body is the unit of analysis" convention. As it walks
//! the body left to right, it maintains a map from local-variable name to that variable's
//! CURRENT classification (unsafe-with-mechanism, or safe), updated every time an
//! `<ident> := <expr>;` assignment statement is seen, reusing [`classify_expr`]
//! verbatim, so a variable assigned `format('...%s...', p)` or `'...' || p` is marked unsafe
//! exactly like the inline case, and a later REASSIGNMENT to a safe expression (`format(
//! '...%L...', p)`, a literal) overwrites that state, matching plpgsql's own "last write wins"
//! runtime semantics. When the scan later reaches a bare `EXECUTE <ident>;` or
//! `EXECUTE <ident> USING ...;` / `EXECUTE <ident> INTO ...;` statement whose target is
//! nothing but that one variable reference, it looks up the variable's CURRENT state at that
//! point in the scan and fires if it is still unsafe. The CRITICAL/HIGH severity split
//! is untouched: it is computed once per function after a hit is found,
//! regardless of which scan path (inline or dataflow) produced it.
//!
//! For an unquoted value only the `:=` assignment operator is tracked (not PL/pgSQL's alternate bare-`=` assignment
//! form) — `=` is also a comparison operator throughout `IF`/`WHEN`/`WHERE` conditions, and
//! disambiguating "statement-level assignment" from "equality test" from text alone risks
//! treating a conditional comparison as if it reassigned the variable; `:=` is unambiguous, so
//! restricting to it accepts a handful of false negatives (an unusual `=`-style assignment)
//! rather than invent a new false-positive surface. A `DECLARE v_sql text := format(...);`
//! initializer (the assignment folded into the declaration itself, rather than a separate
//! statement in the body) is likewise not tracked — same "false negative over false positive"
//! floor-detector call as every other scope line in this module. The caller-SQL and quoted-value
//! readings do see both forms: missing an assignment there would report a safe function.
//!
//! # What this deliberately does NOT do
//!
//! Only DOLLAR-QUOTED function bodies (`AS $$ ... $$` / `AS $tag$ ... $tag$`) are parsed — a
//! function body supplied as an ordinary single-quoted string (rare for plpgsql, since the
//! body would need to double every embedded quote) is not inspected. No positional mapping
//! between a `format()` call's `%s` occurrences and its argument list — ANY non-literal
//! argument alongside ANY `%s` in the template is flagged, even if that particular argument's
//! position corresponds to a `%L`/`%I` placeholder instead.

use super::function_access::{input_parameters, FunctionAccess, Reach, FUNCTION_RULE_GLOBS};
use super::query_text::{query_expression, Names};
use super::splitter::{parse_dollar_tag, SqlStatement};
use crate::arch_checker::{
    ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_CRITICAL, SEVERITY_HIGH,
};

pub const RULE_DYNAMIC_SQL_EXEC_INJECTION: &str = "SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1";

const RULE_IDS: &[&str] = &[RULE_DYNAMIC_SQL_EXEC_INJECTION];

const DEFAULT_SCHEMA: &str = "public";

pub struct DynamicSqlExecInjectionChecker;

impl ArchChecker for DynamicSqlExecInjectionChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        FUNCTION_RULE_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        FunctionAccess::read(repo)
            .functions(parse_create_function_candidate)
            .iter()
            .filter_map(|(f, facts)| {
                let hit = unsafe_dynamic_exec(&f.body, &f.params)?;
                let severity = if facts.reach == Reach::No {
                    SEVERITY_HIGH
                } else {
                    SEVERITY_CRITICAL
                };
                Some(ArchViolation {
                    grade: ViolationGrade::Defect,
                    rule_id: RULE_DYNAMIC_SQL_EXEC_INJECTION.to_string(),
                    file: f.file.clone(),
                    line: f.line,
                    object: Some(format!("{}.{}", f.schema, f.name)),
                    severity,
                    message: message_for(f, &hit, facts.reach),
                })
            })
            .collect()
    }
}

/// One `CREATE [OR REPLACE] FUNCTION`/`PROCEDURE` this checker was able to parse: enough to
/// scan its body and attribute a finding.
struct CandidateFunction {
    schema: String,
    name: String,
    /// The names of its input parameters, `None` for one written as a type alone.
    params: Vec<Option<String>>,
    /// The dollar-quoted body's verbatim interior text (comments NOT yet stripped — see
    /// [`unsafe_dynamic_exec`], which strips them before scanning).
    body: String,
    file: String,
    line: usize,
}

/// Why an `EXECUTE` is reported.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Hit {
    /// The whole statement is what the caller sends.
    CallerSql,
    /// A value is put into the statement without quotes, by this mechanism.
    Unquoted(String),
}

fn message_for(f: &CandidateFunction, hit: &Hit, reach: Reach) -> String {
    let name = if f.schema == "public" {
        format!("`{}`", f.name)
    } else {
        format!("`{}.{}`", f.schema, f.name)
    };
    let place = format!("Defined at {}:{}.", f.file, f.line);
    let reach = match reach.sentence() {
        "" => String::new(),
        sentence => format!(" {sentence}"),
    };
    let settled = "This reflects the migration history in this repo only. Confirm the deployed \
                   function definition and its grants match before treating this as settled.";
    match hit {
        Hit::CallerSql => format!(
            "One of your database functions ({name}) runs any SQL its caller sends: a parameter \
             holds the whole statement and the body hands it to `EXECUTE`.{reach} This is SQL \
             injection (CWE-89) with nothing left to break out of, so whoever can call the \
             function can read, change or delete whatever it is allowed to. {place} Fix: remove \
             the function, or replace it with one that does one single named job and takes only \
             the values that job needs. Quoting the parameter does not help, because the \
             parameter is the statement. {settled}"
        ),
        Hit::Unquoted(mechanism) => format!(
            "One of your database functions ({name}) runs a dynamically-assembled query string \
             via `EXECUTE` built with {mechanism} rather than an escaping/bound channel.{reach} \
             This is SQL injection (CWE-89): an attacker-controlled value flowing into this \
             expression can terminate the intended query and append arbitrary SQL, exactly as \
             string-concatenated SQL in application code does. {place} Fix: use `format()`'s \
             escaping placeholders (`%I` to quote an identifier such as a table or column name, \
             `%L` to quote a literal value) instead of `%s`, wrap the value in `quote_ident` or \
             `quote_literal`, or pass it as a bound `USING` argument to `EXECUTE` instead of \
             concatenating it into the string. {settled}"
        ),
    }
}

// ── CREATE FUNCTION / PROCEDURE candidate parsing ───────────────────────────────────────
//
// Deliberately duplicated (not shared via `pub(crate)`) from the analogous lexical helpers in
// `sql_parse.rs` and `query_grammar_injection_checker.rs` — this mirrors those two modules'
// own documented convention (see e.g. `weak_randomness_checker`'s precedent, cited in
// `query_grammar_injection_checker`'s module doc) of each lexical checker owning its own
// small parsing primitives rather than threading a shared dependency through the tree.

fn skip_ws(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    i
}

/// Match a sequence of literal (lowercase) keywords against `chars` (expected pre-lowered)
/// starting at `i`, requiring whitespace BETWEEN words and a non-identifier boundary
/// immediately before the first word and after the last. Mirrors `sql_parse::match_kw_seq`.
fn match_kw_seq(chars: &[char], mut i: usize, words: &[&str]) -> Option<usize> {
    for (wi, w) in words.iter().enumerate() {
        if wi > 0 {
            let before = i;
            i = skip_ws(chars, i);
            if i == before {
                return None;
            }
        }
        let word_start = i;
        let wchars: Vec<char> = w.chars().collect();
        if word_start + wchars.len() > chars.len() {
            return None;
        }
        if chars[word_start..word_start + wchars.len()] != wchars[..] {
            return None;
        }
        if word_start > 0 {
            let prev = chars[word_start - 1];
            if prev.is_alphanumeric() || prev == '_' {
                return None;
            }
        }
        let after = word_start + wchars.len();
        if after < chars.len() {
            let c = chars[after];
            if c.is_alphanumeric() || c == '_' {
                return None;
            }
        }
        i = after;
    }
    Some(i)
}

/// Parse one identifier at `i`: a double-quoted identifier (case preserved) or a bareword
/// (folded to lowercase, matching Postgres's own case-folding). Mirrors `sql_parse::parse_ident`.
fn parse_ident(chars: &[char], i: usize) -> Option<(String, usize)> {
    let mut i = skip_ws(chars, i);
    let c = *chars.get(i)?;
    if c == '"' {
        let mut out = String::new();
        i += 1;
        loop {
            match chars.get(i) {
                None => break,
                Some('"') => {
                    if chars.get(i + 1) == Some(&'"') {
                        out.push('"');
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                }
                Some(&ch) => {
                    out.push(ch);
                    i += 1;
                }
            }
        }
        return Some((out, i));
    }
    if c.is_alphabetic() || c == '_' {
        let start = i;
        while let Some(&ch) = chars.get(i) {
            if ch.is_alphanumeric() || ch == '_' || ch == '$' {
                i += 1;
            } else {
                break;
            }
        }
        let raw_ident: String = chars[start..i].iter().collect();
        return Some((raw_ident.to_lowercase(), i));
    }
    None
}

/// Parse a possibly schema-qualified name, defaulting the schema to `public`. Mirrors
/// `sql_parse::parse_qualified_name`.
fn parse_qualified_name(chars: &[char], i: usize) -> Option<((String, String), usize)> {
    let (first, j) = parse_ident(chars, i)?;
    let k = skip_ws(chars, j);
    if chars.get(k) == Some(&'.') {
        if let Some((second, j2)) = parse_ident(chars, k + 1) {
            return Some(((first, second), j2));
        }
    }
    Some(((DEFAULT_SCHEMA.to_string(), first), j))
}

/// Extract the content between a `(` at `open_idx` and its matching `)`, quote-aware
/// (`'`/`"` are opaque) and depth-aware (nested parens don't close early). Returns
/// `(inner_chars, close_idx)`.
fn extract_paren_inner(chars: &[char], open_idx: usize) -> Option<(Vec<char>, usize)> {
    if chars.get(open_idx) != Some(&'(') {
        return None;
    }
    let mut depth: i32 = 1;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let start = open_idx + 1;
    let mut i = start;
    while i < chars.len() {
        let ch = chars[i];
        if escaped {
            escaped = false;
            i += 1;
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
                '\'' | '"' => quote = Some(ch),
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some((chars[start..i].to_vec(), i));
                    }
                }
                _ => {}
            },
        }
        i += 1;
    }
    None
}

/// If a dollar-quote begins at or after `from`, return `(after_open_idx, close_start_idx)` —
/// the body's interior span (exclusive of both delimiters). Scans forward past any `$` that
/// doesn't actually open a valid dollar-quote tag (e.g. a stray `$` in a default-value
/// expression).
fn find_dollar_quoted_body(chars: &[char], from: usize) -> Option<(usize, usize)> {
    let open_idx =
        (from..chars.len()).find(|&i| chars[i] == '$' && parse_dollar_tag(chars, i).is_some())?;
    let (tag, after_open) = parse_dollar_tag(chars, open_idx)?;
    let mut i = after_open;
    while i < chars.len() {
        if chars[i] == '$' {
            if let Some((tag2, after2)) = parse_dollar_tag(chars, i) {
                if tag2 == tag {
                    let _ = after2;
                    return Some((after_open, i));
                }
            }
        }
        i += 1;
    }
    None
}

/// Parse one `CREATE [OR REPLACE] FUNCTION|PROCEDURE schema.name(...) ... AS $tag$ body $tag$
/// ...` statement into a [`CandidateFunction`]. Returns `None` for anything else (including a
/// function whose body isn't dollar-quoted — see the module doc's scope note), never panics.
fn parse_create_function_candidate(stmt: &SqlStatement, file: &str) -> Option<CandidateFunction> {
    let raw: Vec<char> = stmt.text.chars().collect();
    let lower: Vec<char> = raw.iter().map(|c| c.to_ascii_lowercase()).collect();

    let i = skip_ws(&lower, 0);
    let i = match_kw_seq(&lower, i, &["create"])?;
    let mut i = skip_ws(&lower, i);
    if let Some(i2) = match_kw_seq(&lower, i, &["or", "replace"]) {
        i = skip_ws(&lower, i2);
    }
    let i = match_kw_seq(&lower, i, &["function"])
        .or_else(|| match_kw_seq(&lower, i, &["procedure"]))?;
    let i = skip_ws(&lower, i);
    let ((schema, name), after_name) = parse_qualified_name(&raw, i)?;

    let mut after_params = skip_ws(&lower, after_name);
    let mut params = Vec::new();
    if lower.get(after_params) == Some(&'(') {
        if let Some((inner, close_idx)) = extract_paren_inner(&raw, after_params) {
            params = input_parameters(&inner.iter().collect::<String>());
            after_params = close_idx + 1;
        }
    }

    let (body_start, body_end) = find_dollar_quoted_body(&raw, after_params)?;
    let body: String = raw[body_start..body_end].iter().collect();

    Some(CandidateFunction {
        schema,
        name,
        params,
        body,
        file: file.to_string(),
        line: stmt.line,
    })
}

// ── function-body scan: EXECUTE + non-quoting interpolation ────────────────────────────

/// Strip `--` line comments and `/* */` block comments (non-nesting) from a plpgsql body,
/// treating `'...'` and `"..."` as opaque. Deliberately does NOT handle a nested dollar-quoted
/// string inside the body (e.g. a function that itself builds a `$sql$...$sql$` literal) — see
/// the module doc's scope note; this is a conscious simplification, not an oversight.
fn strip_sql_comments(body: &str) -> String {
    let chars: Vec<char> = body.chars().collect();
    let mut out = String::with_capacity(body.len());
    let mut i = 0usize;
    let mut quote: Option<char> = None;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = quote {
            out.push(c);
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if c == '\'' || c == '"' {
            quote = Some(c);
            out.push(c);
            i += 1;
            continue;
        }
        if c == '-' && chars.get(i + 1) == Some(&'-') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Find the next occurrence of `word` (a standalone token) in `chars`, starting the search at
/// `from`.
fn find_word_from(chars: &[char], from: usize, word: &str) -> Option<usize> {
    let w: Vec<char> = word.chars().collect();
    if w.is_empty() || from + w.len() > chars.len() {
        return None;
    }
    let mut i = from;
    while i + w.len() <= chars.len() {
        if chars[i..i + w.len()] == w[..] {
            let before_ok = i == 0 || !(chars[i - 1].is_alphanumeric() || chars[i - 1] == '_');
            let end = i + w.len();
            let after_ok =
                end == chars.len() || !(chars[end].is_alphanumeric() || chars[end] == '_');
            if before_ok && after_ok {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// From `from` (just past the `EXECUTE` keyword), find the end of this one dynamic-SQL
/// statement: the next top-level `;` (quote/paren-depth aware), or the end of the body.
/// Returns `(expr_end_exclusive, next_search_from)`.
fn find_statement_end(chars: &[char], from: usize) -> (usize, usize) {
    let mut depth: i32 = 0;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut i = from;
    while i < chars.len() {
        let c = chars[i];
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        match quote {
            Some(q) => {
                if c == '\\' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                }
            }
            None => match c {
                '\'' | '"' => quote = Some(c),
                '(' => depth += 1,
                ')' => depth -= 1,
                ';' if depth <= 0 => return (i, i + 1),
                _ => {}
            },
        }
        i += 1;
    }
    (chars.len(), chars.len())
}

/// Classify the query expression of an `EXECUTE`, or what a variable is set to: the unquoted
/// channel it uses, or `None` for every safe shape (see the module doc's safe twins).
fn classify_expr(expr: &str, names: &Names) -> Option<&'static str> {
    let chars: Vec<char> = expr.chars().collect();
    let lower: Vec<char> = chars.iter().map(|c| c.to_ascii_lowercase()).collect();

    let mut from = 0;
    while let Some(format_kw) = find_word_from(&lower, from, "format") {
        from = format_kw + "format".len();
        let args = extract_paren_inner(&chars, skip_ws(&lower, from));
        if args.is_some_and(|(inner, _)| names.format_is_unsafe(&inner.iter().collect::<String>()))
        {
            return Some(
                "a `format()` call using the non-escaping `%s` placeholder with a non-literal \
                 argument",
            );
        }
    }
    names
        .concatenates_unquoted(expr)
        .then_some("string concatenation (`||`)")
}

/// Parse a bare (unquoted) identifier starting EXACTLY at `lower[pos]`, requiring a real word
/// boundary immediately before `pos` (start of string, or a non-identifier character) — used
/// by [`unsafe_dynamic_exec`]'s single forward scan to recognize both a `:=` assignment target
/// and the `execute` keyword without re-deriving a word-boundary scan from scratch at every
/// position. Returns `(lowercased identifier, index just past it)`; `None` if `pos` is not the
/// START of a bare identifier.
fn parse_bare_ident_at(lower: &[char], pos: usize) -> Option<(String, usize)> {
    let c = *lower.get(pos)?;
    if !(c.is_alphabetic() || c == '_') {
        return None;
    }
    if pos > 0 {
        let prev = lower[pos - 1];
        if prev.is_alphanumeric() || prev == '_' {
            return None;
        }
    }
    let mut i = pos;
    while i < lower.len() && (lower[i].is_alphanumeric() || lower[i] == '_') {
        i += 1;
    }
    Some((lower[pos..i].iter().collect(), i))
}

/// Scan a function body for an unsafe `EXECUTE`: SQL the caller sends, a statement built INLINE
/// at the `EXECUTE` site (see [`classify_expr`]) or one built in a local variable one or more
/// statements earlier (see the module doc's "intra-function dataflow" section). Comments are
/// stripped before scanning (see [`strip_sql_comments`]) and quoted text is stepped over, so an
/// `EXECUTE` that is only mentioned is never mistaken for live code.
///
/// Implemented as a SINGLE forward pass over the body: a map of variable name -> current
/// classification is threaded through the scan and updated in place every time a `name :=
/// expr;` assignment is encountered, so a variable's state at any `EXECUTE` always reflects
/// its MOST RECENT assignment at that point in the body, not merely its first one.
fn unsafe_dynamic_exec(body: &str, params: &[Option<String>]) -> Option<Hit> {
    let stripped = strip_sql_comments(body);
    let names = Names::read(&stripped, params);
    let chars: Vec<char> = stripped.chars().collect();
    let lower: Vec<char> = chars.iter().map(|c| c.to_ascii_lowercase()).collect();

    // Variable name -> current classification (`None` once reassigned to something safe).
    let mut var_state: std::collections::HashMap<String, Option<&'static str>> =
        std::collections::HashMap::new();
    let mut first_unquoted = None;

    let mut pos = 0usize;
    while pos < lower.len() {
        if matches!(lower[pos], '\'' | '"') {
            let quote = lower[pos];
            let end = (pos + 1..lower.len()).find(|&i| lower[i] == quote);
            pos = end.map_or(lower.len(), |i| i + 1);
            continue;
        }
        let Some((ident, after_ident)) = parse_bare_ident_at(&lower, pos) else {
            pos += 1;
            continue;
        };

        if ident == "execute" {
            let expr_start = skip_ws(&chars, after_ident);
            let (expr_end, _) = find_statement_end(&chars, expr_start);
            let statement: String = chars[expr_start..expr_end.max(expr_start)].iter().collect();
            let expr = query_expression(&statement);
            // SQL the caller sends is the graver of the two, so it is what the finding names
            // even when an unquoted value comes first in the body.
            if names.is_caller_sql(expr) {
                return Some(Hit::CallerSql);
            }
            let inline = classify_expr(expr, &names).map(ToString::to_string);
            let hit = inline.or_else(|| {
                let state = var_state.get(&expr.to_lowercase()).copied().flatten()?;
                Some(format!(
                    "{state}, assigned to a local variable before being EXECUTEd"
                ))
            });
            first_unquoted = first_unquoted.or(hit);
            // What follows the query (`LOOP` and the first statement of its body) is read too.
            pos = expr_start + expr.chars().count();
            continue;
        }

        // Assignment? `ident := expr;` is the only form tracked here (see module doc).
        let after_ws = skip_ws(&lower, after_ident);
        if lower.get(after_ws) == Some(&':') && lower.get(after_ws + 1) == Some(&'=') {
            let expr_start = skip_ws(&chars, after_ws + 2);
            let (expr_end, next_from) = find_statement_end(&chars, expr_start);
            let expr: String = chars[expr_start..expr_end.max(expr_start)].iter().collect();
            var_state.insert(ident, classify_expr(&expr, &names));
            pos = next_from.max(after_ws + 2);
            continue;
        }

        pos = after_ident;
    }
    first_unquoted.map(Hit::Unquoted)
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
            .filter(|v| v.rule_id == RULE_DYNAMIC_SQL_EXEC_INJECTION)
            .collect()
    }

    // ── positives ────────────────────────────────────────────────────────────────────

    #[test]
    fn format_percent_s_of_a_parameter_with_anon_grant_is_critical() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.run_report(p text) returns void as $$ \
             begin execute format('select * from reports where name = %s', p); end; \
             $$ language plpgsql;\n\
             grant execute on function public.run_report(text) to anon;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
        assert_eq!(vs[0].object.as_deref(), Some("public.run_report"));
        assert!(vs[0].message.contains("anon"), "{}", vs[0].message);
    }

    #[test]
    fn format_percent_s_of_a_parameter_without_grant_is_critical() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.run_report(p text) returns void as $$ \
             begin execute format('select * from reports where name = %s', p); end; \
             $$ language plpgsql;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
    }

    #[test]
    fn format_percent_s_of_a_parameter_revoked_from_every_broad_role_is_high() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.run_report(p text) returns void as $$ \
             begin execute format('select * from reports where name = %s', p); end; \
             $$ language plpgsql;\n\
             revoke execute on function public.run_report(text) from public, anon, authenticated;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_HIGH);
    }

    #[test]
    fn double_pipe_concatenation_of_a_parameter_fires() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.search_users(p text) returns void as $$ \
             begin execute 'select * from users where name = ' || p; end; \
             $$ language plpgsql;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
    }

    #[test]
    fn create_or_replace_function_dialect_variant_fires() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create or replace function public.search_users(p text) returns void as $$ \
             begin execute 'select * from users where name = ' || p; end; \
             $$ language plpgsql;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn clauses_after_the_dollar_quoted_body_dialect_variant_still_fires() {
        // Signature options (LANGUAGE, SECURITY DEFINER, ...) can legally appear AFTER the
        // dollar-quoted body in Postgres — the body-boundary parser must still find the body.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.search_users(p text) returns void as $$ \
             begin execute 'select * from users where name = ' || p; end; \
             $$ language plpgsql security definer set search_path = public, pg_temp;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn stored_procedure_variant_fires() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create procedure public.search_users(p text) as $$ \
             begin execute 'select * from users where name = ' || p; end; \
             $$ language plpgsql;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    // ── safe twins: same-file discrimination ────────────────────────────────────────

    #[test]
    fn percent_l_placeholder_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.search_users(p text) returns void as $$ \
             begin execute format('select * from users where name = %L', p); end; \
             $$ language plpgsql;\n",
        )]);
        assert!(rule_hits(&DynamicSqlExecInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn percent_i_placeholder_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.sort_table(col text) returns void as $$ \
             begin execute format('select * from t order by %I', col); end; \
             $$ language plpgsql;\n",
        )]);
        assert!(rule_hits(&DynamicSqlExecInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn execute_using_bound_argument_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.search_users(p text) returns void as $$ \
             begin execute 'select * from users where name = $1' using p; end; \
             $$ language plpgsql;\n",
        )]);
        assert!(rule_hits(&DynamicSqlExecInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn fully_static_query_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.cleanup() returns void as $$ \
             begin execute 'delete from sessions where expired = true'; end; \
             $$ language plpgsql;\n",
        )]);
        assert!(rule_hits(&DynamicSqlExecInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn all_five_shapes_in_one_file_discriminate_correctly() {
        // One file, one unsafe function, four safe twins — proves the checker isn't simply
        // flagging every function containing the word EXECUTE.
        let f = files(vec![(
            "supabase/migrations/0001_fns.sql",
            "create function public.unsafe_fn(p text) returns void as $$ \
             begin execute 'select * from t where x = ' || p; end; \
             $$ language plpgsql;\n\
             create function public.safe_l(p text) returns void as $$ \
             begin execute format('select * from t where x = %L', p); end; \
             $$ language plpgsql;\n\
             create function public.safe_i(p text) returns void as $$ \
             begin execute format('select * from t order by %I', p); end; \
             $$ language plpgsql;\n\
             create function public.safe_using(p text) returns void as $$ \
             begin execute 'select * from t where x = $1' using p; end; \
             $$ language plpgsql;\n\
             create function public.safe_static() returns void as $$ \
             begin execute 'select 1'; end; \
             $$ language plpgsql;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(
            vs.len(),
            1,
            "expected exactly the one unsafe function: {vs:#?}"
        );
        assert_eq!(vs[0].object.as_deref(), Some("public.unsafe_fn"));
    }

    #[test]
    fn concatenation_of_only_literal_segments_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.f() returns void as $$ \
             begin execute 'select ' || '* from t'; end; \
             $$ language plpgsql;\n",
        )]);
        assert!(rule_hits(&DynamicSqlExecInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn non_security_definer_function_is_still_in_scope() {
        // This rule is orthogonal to SECURITY DEFINER/INVOKER — a plain invoker-rights
        // function that builds unsafe dynamic SQL is still exploitable by whatever role can
        // call it at all.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.search_users(p text) returns void as $$ \
             begin execute 'select * from users where name = ' || p; end; \
             $$ language plpgsql;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    // ── GRANT correlation across files ──────────────────────────────────────────────

    #[test]
    fn grant_in_a_different_file_in_the_same_scan_still_drives_critical() {
        let f = files(vec![
            (
                "supabase/migrations/0001_fn.sql",
                "create function public.run_report(p text) returns void as $$ \
                 begin execute format('select * from reports where name = %s', p); end; \
                 $$ language plpgsql;\n",
            ),
            (
                "supabase/migrations/0002_grants.sql",
                "grant execute on function public.run_report(text) to authenticated;\n",
            ),
        ]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
    }

    #[test]
    fn grant_to_an_ordinary_non_public_role_does_not_drive_critical() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.run_report(p text) returns void as $$ \
             begin execute format('select * from reports where name = %s', p); end; \
             $$ language plpgsql;\n\
             revoke execute on function public.run_report(text) from public, anon, authenticated;\n\
             grant execute on function public.run_report(text) to service_role_internal;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(
            vs[0].severity, SEVERITY_HIGH,
            "a grant to an ordinary non-public role must not escalate severity: {vs:#?}"
        );
    }

    #[test]
    fn grant_on_an_unrelated_function_does_not_drive_this_ones_severity() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.run_report(p text) returns void as $$ \
             begin execute format('select * from reports where name = %s', p); end; \
             $$ language plpgsql;\n\
             create function public.other_fn() returns void as $$ begin null; end; $$ language plpgsql;\n\
             revoke execute on function public.run_report(text) from public, anon, authenticated;\n\
             grant execute on function public.other_fn() to anon;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(
            vs[0].severity, SEVERITY_HIGH,
            "the grant targets a DIFFERENT function and must not leak severity: {vs:#?}"
        );
    }

    // ── scoping / hygiene ────────────────────────────────────────────────────────────

    #[test]
    fn no_supabase_files_never_applies() {
        let f = files(vec![("README.md", "hello")]);
        assert!(!crate::arch_checker::checker_applies(
            &DynamicSqlExecInjectionChecker,
            &f
        ));
    }

    #[test]
    fn plain_postgres_layout_outside_supabase_folder_is_inspected() {
        let f = files(vec![(
            "db/migrations/0001_fn.sql",
            "create function public.search_users(p text) returns void as $$ \
             begin execute 'select * from users where name = ' || p; end; \
             $$ language plpgsql;\n",
        )]);
        assert!(crate::arch_checker::checker_applies(
            &DynamicSqlExecInjectionChecker,
            &f
        ));
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn execute_mentioned_only_inside_a_comment_is_not_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.f(p text) returns void as $$ \
             begin \
             -- execute format('select %s', p); \
             null; end; \
             $$ language plpgsql;\n",
        )]);
        assert!(rule_hits(&DynamicSqlExecInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn empty_file_does_not_panic() {
        let f = files(vec![("a.sql", "")]);
        assert!(rule_hits(&DynamicSqlExecInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn unterminated_function_body_does_not_panic() {
        let f = files(vec![(
            "a.sql",
            "create function public.f(p text) returns void as $$ begin execute 'x' || p",
        )]);
        let _ = DynamicSqlExecInjectionChecker.check(&view(&f)); // must not panic
    }

    #[test]
    fn create_or_replace_supersedes_prior_definition_last_write_wins() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.f(p text) returns void as $$ \
             begin execute 'x' || p; end; \
             $$ language plpgsql;\n\
             create or replace function public.f(p text) returns void as $$ \
             begin execute format('select %L', p); end; \
             $$ language plpgsql;\n",
        )]);
        assert!(
            rule_hits(&DynamicSqlExecInjectionChecker.check(&view(&f))).is_empty(),
            "the LATER (safe) definition must win, mirroring timeline's CREATE OR REPLACE semantics"
        );
    }

    // ── intra-function dataflow: build-then-EXECUTE (the two-statement idiom) ────────

    #[test]
    fn declare_then_concat_assignment_then_bare_execute_fires() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.search_users(p text) returns void as $$ \
             declare v_sql text; \
             begin \
             v_sql := 'select * from users where name = ' || p; \
             execute v_sql; \
             end; \
             $$ language plpgsql;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
        assert!(
            vs[0].message.contains("local variable"),
            "the message should name the dataflow mechanism: {}",
            vs[0].message
        );
    }

    #[test]
    fn declare_then_format_percent_s_assignment_then_bare_execute_fires_critical_with_grant() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.run_report(p text) returns void as $$ \
             declare v_sql text; \
             begin \
             v_sql := format('select * from reports where name = %s', p); \
             execute v_sql; \
             end; \
             $$ language plpgsql;\n\
             grant execute on function public.run_report(text) to anon;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
    }

    #[test]
    fn multi_segment_concat_assignment_then_bare_execute_fires() {
        // A shape variant on the concat form: more than two `||` segments, the non-literal
        // operand in the MIDDLE rather than at the end.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.f(p text) returns void as $$ \
             declare v_sql text; \
             begin \
             v_sql := 'select * from t where x = ' || p || ' limit 1'; \
             execute v_sql; \
             end; \
             $$ language plpgsql;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn return_query_execute_of_a_dataflow_built_variable_fires() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.search_users(p text) returns setof text as $$ \
             declare v_sql text; \
             begin \
             v_sql := 'select name from users where name = ' || p; \
             return query execute v_sql; \
             end; \
             $$ language plpgsql;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn execute_bare_variable_with_using_clause_still_classifies_the_assignment() {
        // `USING` on a bare-variable EXECUTE doesn't change the mechanism search — the variable
        // itself was still built by unsafe concatenation.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.f(p text, q text) returns void as $$ \
             declare v_sql text; \
             begin \
             v_sql := 'select * from t where x = ' || p; \
             execute v_sql using q; \
             end; \
             $$ language plpgsql;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn create_or_replace_dialect_variant_fires_for_dataflow_shape() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create or replace function public.search_users(p text) returns void as $$ \
             declare v_sql text; \
             begin \
             v_sql := 'select * from users where name = ' || p; \
             execute v_sql; \
             end; \
             $$ language plpgsql;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn clauses_after_the_dollar_quoted_body_dialect_variant_fires_for_dataflow_shape() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.search_users(p text) returns void as $$ \
             declare v_sql text; \
             begin \
             v_sql := 'select * from users where name = ' || p; \
             execute v_sql; \
             end; \
             $$ language plpgsql security definer set search_path = public, pg_temp;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn reassignment_to_an_unsafe_expression_after_a_safe_one_still_fires_at_the_later_execute() {
        // Last-assignment-wins semantics: the variable is first assigned safely, then
        // reassigned unsafely before the one EXECUTE that actually runs it.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.f(p text) returns void as $$ \
             declare v_sql text; \
             begin \
             v_sql := format('select * from t where x = %L', p); \
             v_sql := 'select * from t where x = ' || p; \
             execute v_sql; \
             end; \
             $$ language plpgsql;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(
            vs.len(),
            1,
            "the LATER (unsafe) assignment must be what the EXECUTE sees: {vs:#?}"
        );
    }

    // ── intra-function dataflow: safe twins ───────────────────────────────────────────

    #[test]
    fn dataflow_variable_built_with_percent_l_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.f(p text) returns void as $$ \
             declare v_sql text; \
             begin \
             v_sql := format('select * from t where x = %L', p); \
             execute v_sql; \
             end; \
             $$ language plpgsql;\n",
        )]);
        assert!(rule_hits(&DynamicSqlExecInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn dataflow_variable_built_with_percent_i_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.f(col text) returns void as $$ \
             declare v_sql text; \
             begin \
             v_sql := format('select * from t order by %I', col); \
             execute v_sql; \
             end; \
             $$ language plpgsql;\n",
        )]);
        assert!(rule_hits(&DynamicSqlExecInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn dataflow_variable_is_a_static_string_executed_with_using_placeholder_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.f(p text) returns void as $$ \
             declare v_sql text; \
             begin \
             v_sql := 'select * from t where x = $1'; \
             execute v_sql using p; \
             end; \
             $$ language plpgsql;\n",
        )]);
        assert!(rule_hits(&DynamicSqlExecInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn dataflow_variable_built_from_literals_only_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.f() returns void as $$ \
             declare v_sql text; \
             begin \
             v_sql := 'select ' || '* from t'; \
             execute v_sql; \
             end; \
             $$ language plpgsql;\n",
        )]);
        assert!(rule_hits(&DynamicSqlExecInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn dataflow_variable_assigned_unsafely_but_never_executed_is_never_flagged() {
        // The unsafe variable is only RAISE NOTICE'd, never EXECUTEd — no finding, because the
        // defect this rule targets is the EXECUTE of attacker-controlled SQL, not merely
        // building an interpolated string.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.f(p text) returns void as $$ \
             declare v_sql text; \
             begin \
             v_sql := 'select * from t where x = ' || p; \
             raise notice 'would run: %', v_sql; \
             end; \
             $$ language plpgsql;\n",
        )]);
        assert!(rule_hits(&DynamicSqlExecInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn dataflow_variable_returned_but_never_executed_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.f(p text) returns text as $$ \
             declare v_sql text; \
             begin \
             v_sql := 'select * from t where x = ' || p; \
             return v_sql; \
             end; \
             $$ language plpgsql;\n",
        )]);
        assert!(rule_hits(&DynamicSqlExecInjectionChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn reassignment_to_a_safe_expression_after_an_unsafe_one_is_never_flagged() {
        // The mirror image of the "reassignment still fires" test above: the variable is
        // first assigned UNSAFELY, then reassigned SAFELY before the one EXECUTE that runs it.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.f(p text) returns void as $$ \
             declare v_sql text; \
             begin \
             v_sql := 'select * from t where x = ' || p; \
             v_sql := format('select * from t where x = %L', p); \
             execute v_sql; \
             end; \
             $$ language plpgsql;\n",
        )]);
        assert!(
            rule_hits(&DynamicSqlExecInjectionChecker.check(&view(&f))).is_empty(),
            "the LATER (safe) assignment must be what the EXECUTE sees"
        );
    }

    #[test]
    fn dataflow_and_inline_shapes_coexist_and_discriminate_in_one_file() {
        let f = files(vec![(
            "supabase/migrations/0001_fns.sql",
            "create function public.inline_unsafe(p text) returns void as $$ \
             begin execute 'select * from t where x = ' || p; end; \
             $$ language plpgsql;\n\
             create function public.dataflow_unsafe(p text) returns void as $$ \
             declare v_sql text; \
             begin v_sql := 'select * from t where x = ' || p; execute v_sql; end; \
             $$ language plpgsql;\n\
             create function public.dataflow_safe(p text) returns void as $$ \
             declare v_sql text; \
             begin v_sql := format('select * from t where x = %L', p); execute v_sql; end; \
             $$ language plpgsql;\n",
        )]);
        let violations = DynamicSqlExecInjectionChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        let mut objects: Vec<&str> = vs.iter().filter_map(|v| v.object.as_deref()).collect();
        objects.sort();
        assert_eq!(
            objects,
            vec!["public.dataflow_unsafe", "public.inline_unsafe"],
            "{vs:#?}"
        );
    }
}
