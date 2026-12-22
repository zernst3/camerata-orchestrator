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
//! SQL text that `.query(`, `.execute(` or `.raw(` sends is never accused here: the rule gives it to
//! `SEC-NO-RAW-SQL-CONCAT-1`. Its check in the gate does not read every form of it, so the row is
//! held for a person instead of dropped.
//!
//! # Accused or held ([`origin`])
//!
//! An `.or()` built from a string is not a fault by itself: Supabase has no other form for it.
//! What counts is what stands in the string. User input with nothing in between is a defect.
//! Constants, numbers, dates, the id of the verified session, escaped text in double quotes and
//! the output of an LDAP library's escape function can't change the filter: the row is held and
//! says why the rule text calls it correct. For everything else (a function's parameter, a value that went through a check this checker
//! can't judge) the rule's answer is "not determined", so the row is held for a person.
//!
//! # Severity
//!
//! The rule goes by what the added condition reaches. High where the file uses a service key or
//! the query is part of a sign-in or a token check, and for `$where` and LDAP, which no row
//! policy limits. Medium otherwise, because Row Level Security may limit the rows and the file
//! does not say.
//!
//! # The safe twin: bound arguments are never flagged
//!
//! `.eq(column, value)` and `.ilike(column, pattern)` are never matched at all. A
//! `.filter(column, op, value)` shares a method name with the string form but is spared because
//! it has MORE THAN ONE top-level argument. A call whose single string argument is fully STATIC
//! is spared too.
//!
//! # What this deliberately does NOT do
//!
//! No cross-file tracking and no call that spans lines: the call itself has to stand on one line.
//! A missed fault there is preferred over a false one from a more aggressive parser.

use crate::arch_checker::{
    ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_HIGH, SEVERITY_MEDIUM,
};

mod origin;

use origin::Origin;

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

/// Signs that the file queries with a key that no row policy limits.
const SERVICE_KEY_MARKS: &[&str] = &[
    "service_role",
    "servicerole",
    "supabase_secret_key",
    "supabaseadmin",
    "supabase_admin",
    "adminclient",
    "admin_client",
];

/// Signs that the query itself is part of a sign-in or a token check.
const SIGN_IN_MARKS: &[&str] = &["password", "token.", "_token", "secret", "api_key", "otp"];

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

/// PostgREST `.or()`/`.or_()`/`.filter()` with a SINGLE string argument built via interpolation
/// or concatenation. A call with more than one top-level argument is the BOUND form
/// (`.filter(column, operator, value)`) and is never flagged, regardless of content.
fn postgrest_violation(code: &str) -> Option<Hit> {
    let mut search_from = 0usize;
    loop {
        let (needle, pos) = find_first_needle(code, POSTGREST_NEEDLES, search_from)?;
        let open_idx = pos + needle.len() - 1;
        match extract_call_inner(code, open_idx) {
            Some((inner, close_idx)) => {
                let args = split_top_level_args(&inner);
                if args.len() == 1 {
                    let shape = classify_expr(&args[0]);
                    if matches!(
                        shape,
                        ExprShape::Interpolated | ExprShape::ConcatenatedWithVariable
                    ) {
                        return Some(Hit {
                            api: needle,
                            expr: args[0].clone(),
                            mechanism: mechanism_for(shape),
                        });
                    }
                }
                search_from = close_idx + 1;
            }
            None => search_from = pos + needle.len(),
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

/// A SQL string issued via `.query(`/`.execute(`/`.raw(` whose FIRST argument is a SQL
/// string built via interpolation or concatenation. A parameterized call
/// (`.query("SELECT ... WHERE id = $1", [id])`) has no `${...}`/`+`-with-a-variable in its
/// first argument at all, so `classify_expr` reports it `Static` and it is spared.
fn sql_text_hit(code: &str) -> Option<Hit> {
    let mut search_from = 0usize;
    loop {
        let (needle, pos) = find_first_needle(code, RAW_QUERY_NEEDLES, search_from)?;
        let open_idx = pos + needle.len() - 1;
        match extract_call_inner(code, open_idx) {
            Some((inner, close_idx)) => {
                let args = split_top_level_args(&inner);
                if let Some(first) = args.first() {
                    let shape = classify_expr(first);
                    if matches!(
                        shape,
                        ExprShape::Interpolated | ExprShape::ConcatenatedWithVariable
                    ) && starts_with_sql_keyword(first)
                    {
                        return Some(Hit {
                            api: needle,
                            expr: first.clone(),
                            mechanism: mechanism_for(shape),
                        });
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
fn mongo_where_violation(code: &str) -> Option<Hit> {
    let idx = code.find("$where")?;
    let rest = &code[idx + "$where".len()..];
    let colon_rel = rest.find(':')?;
    let value = extract_property_value(rest[colon_rel + 1..].trim_start());
    let shape = classify_expr(&value);
    if matches!(
        shape,
        ExprShape::Interpolated | ExprShape::ConcatenatedWithVariable
    ) {
        Some(Hit {
            api: "$where",
            expr: value,
            mechanism: mechanism_for(shape),
        })
    } else {
        None
    }
}

/// The parts of a built string that are not literal text, each with the text in front of it.
fn operands(expr: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut literal = String::new();
    for segment in split_top_level_plus(expr.trim()) {
        if !(segment.len() >= 2 && segment.starts_with('`') && segment.ends_with('`')) {
            if is_literal_segment(&segment) {
                literal.push_str(segment.trim_matches(['\'', '"', '`']));
            } else {
                out.push((segment, std::mem::take(&mut literal)));
            }
            continue;
        }
        let mut rest = &segment[1..segment.len() - 1];
        while let Some(open) = rest.find("${") {
            literal.push_str(&rest[..open]);
            let inside = &rest[open + 2..];
            let end = closing_brace(inside).unwrap_or(inside.len());
            let value = &inside[..end];
            out.push((value.trim().to_string(), std::mem::take(&mut literal)));
            rest = inside.get(end + 1..).unwrap_or_default();
        }
        literal.push_str(rest);
    }
    out
}

/// Where the `}` stands that closes an interpolation whose inside starts at `s`. Quotes are not
/// tracked: a regular expression may hold a single one, and reading past the end would hide the
/// values that follow.
fn closing_brace(s: &str) -> Option<usize> {
    let mut depth = 0i32;
    for (idx, ch) in s.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' if depth == 0 => return Some(idx),
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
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
fn ldap_filter_violation(code: &str) -> Option<Hit> {
    if !code.contains(".search(") {
        return None;
    }
    let idx = code.find("filter:").or_else(|| code.find("filter :"))?;
    let after = &code[idx..];
    let colon_rel = after.find(':')?;
    let value = extract_property_value(after[colon_rel + 1..].trim_start());
    let shape = classify_expr(&value);
    if matches!(
        shape,
        ExprShape::Interpolated | ExprShape::ConcatenatedWithVariable
    ) && looks_like_ldap_filter(&value)
    {
        Some(Hit {
            api: "filter",
            expr: value,
            mechanism: mechanism_for(shape),
        })
    } else {
        None
    }
}

fn message_for(hit: &Hit) -> String {
    let api = hit.api.trim_end_matches('(');
    format!(
        "User input goes into the `{api}` filter string via {mechanism} with no check in between, \
         so whoever sends it can add conditions of their own: in a filter string a comma, a quote \
         or a parenthesis ends the value and starts the next condition (CWE-943/CWE-74). The \
         query then returns or matches rows it should not. Row Level Security still limits which \
         rows a signed-in user can reach, but it does not stop the added condition, and it limits \
         nothing for a query that runs with a service key. Pass the value separately (e.g. \
         `.eq(column, value)`), check it first as a UUID, a number or one of a fixed list, or put \
         it in double quotes with inner quotes and backslashes escaped. Offending expression: \
         `{expr}`.",
        mechanism = hit.mechanism,
        expr = hit.expr,
    )
}

fn held_message_for(hit: &Hit) -> String {
    let api = hit.api.trim_end_matches('(');
    format!(
        "The `{api}` filter string is built via {mechanism}, and this file does not show where \
         every value in it comes from or whether it was checked. It is correct when the values \
         can't contain special characters, because they are constants, ids from the verified \
         session or values checked as a UUID, a number or one of a fixed list. If user input \
         reaches it unchecked, a comma or a parenthesis in it adds a condition (CWE-943), also \
         under Row Level Security. Expression: `{expr}`.",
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
         or the output of an LDAP library's escape function. Confirm that this is so, for user \
         input that reaches the string another way could add a condition (CWE-943). Expression: \
         `{expr}`.",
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

/// How serious an added condition is: by what the query can reach.
fn severity_for(hit: &Hit, lower_content: &str) -> &'static str {
    let is_postgrest = POSTGREST_NEEDLES.contains(&hit.api);
    let lower = hit.expr.to_lowercase();
    let reaches_everything = SERVICE_KEY_MARKS.iter().any(|m| lower_content.contains(m))
        || SIGN_IN_MARKS.iter().any(|m| lower.contains(m));
    if !is_postgrest || reaches_everything {
        SEVERITY_HIGH
    } else {
        SEVERITY_MEDIUM
    }
}

fn violations_in_file(path: &str, content: &str) -> Vec<ArchViolation> {
    let hash_comments = is_hash_comment_language(path);
    let mut in_block_comment = false;
    let mut code: Vec<String> = Vec::new();
    for raw_line in content.lines() {
        let (line, next_in_block) = strip_comments(raw_line, in_block_comment, hash_comments);
        in_block_comment = next_in_block;
        code.push(line);
    }
    let lower_content = code.join("\n").to_lowercase();

    let mut violations = Vec::new();
    for (idx, line) in code.iter().enumerate() {
        let hits = [
            postgrest_violation(line),
            sql_text_hit(line),
            mongo_where_violation(line),
            ldap_filter_violation(line),
        ];
        for hit in hits.into_iter().flatten() {
            let is_ldap = hit.api == "filter";
            // A `.filter()` string with no PostgREST operator may belong to any library.
            let is_other_filter = hit.api == ".filter(" && !has_postgrest_operator(&hit.expr);
            let worst = operands(&hit.expr)
                .iter()
                .map(|(value, before)| origin::of(path, &code, idx, value, before, is_ldap))
                .max()
                .unwrap_or(Origin::Unknown);
            let (grade, message) = if RAW_QUERY_NEEDLES.contains(&hit.api) {
                (ViolationGrade::Review, sql_message_for(&hit))
            } else {
                match worst {
                    Origin::CannotChangeTheFilter => {
                        (ViolationGrade::Review, correct_message_for(&hit))
                    }
                    Origin::UserInput if !is_other_filter => {
                        (ViolationGrade::Defect, message_for(&hit))
                    }
                    Origin::UserInput | Origin::Unknown => {
                        (ViolationGrade::Review, held_message_for(&hit))
                    }
                }
            };
            violations.push(ArchViolation {
                grade,
                rule_id: RULE_QUERY_GRAMMAR_INJECTION.to_string(),
                file: path.to_string(),
                line: idx + 1,
                object: Some(hit.expr.clone()),
                severity: severity_for(&hit, &lower_content),
                message,
            });
        }
    }

    violations
}

/// Whether the string holds a PostgREST condition (`name.ilike.`, `id.eq.`).
fn has_postgrest_operator(expr: &str) -> bool {
    [
        "eq", "neq", "gt", "gte", "lt", "lte", "like", "ilike", "match", "imatch", "in", "is",
        "fts", "plfts", "phfts", "wfts", "cs", "cd", "ov", "not",
    ]
    .iter()
    .any(|op| expr.contains(&format!(".{op}.")))
}

#[cfg(test)]
mod correct_code_tests;
#[cfg(test)]
mod tests;
