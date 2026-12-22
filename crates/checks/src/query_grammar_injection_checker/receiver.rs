//! Which `.filter(...)` or `.or(...)` is a query of a database client (#1736).
//!
//! Arrays, streams, data frames, jQuery and lodash have a `filter` too. Three things tell them
//! apart: what is passed (a callback, a comparison and a sum are no query text), what the text
//! says (the filter grammar of a client) and what the call hangs on (its chain, followed to where
//! it starts by `origin`). A client in the file makes an unclear text a query. Nothing in the file
//! makes a query silent.

/// Stands for a value inside a text whose fixed parts are known.
pub(super) const VALUE: char = '\u{1}';

/// The operators of the PostgREST filter grammar (`column.operator.value`).
const POSTGREST_OPERATORS: &[&str] = &[
    "eq",
    "neq",
    "gt",
    "gte",
    "lt",
    "lte",
    "like",
    "ilike",
    "match",
    "imatch",
    "is",
    "isdistinct",
    "in",
    "cs",
    "cd",
    "ov",
    "sl",
    "sr",
    "nxl",
    "nxr",
    "adj",
    "fts",
    "plfts",
    "phfts",
    "wfts",
    "not",
    "or",
    "and",
    "all",
    "any",
];

/// What a condition says in SQL and in OData, the filter language of Microsoft Graph.
const CONDITION_WORDS: &[&str] = &[
    " like ",
    " ilike ",
    " in (",
    " in(",
    " between ",
    " is ",
    " eq ",
    " ne ",
    " gt ",
    " ge ",
    " lt ",
    " le ",
    "startswith(",
    "endswith(",
    "contains(",
];

/// How many lines above a call its chain is read.
const CHAIN_LINES: usize = 60;

/// What a file says about the libraries it uses.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct FileSigns {
    /// It names a PostgREST client.
    client: bool,
}

pub(super) fn file_signs(code: &[String]) -> FileSigns {
    let mut signs = FileSigns::default();
    for line in code {
        let lower = line.to_ascii_lowercase();
        signs.client |= lower.contains("supabase") || lower.contains("postgrest");
    }
    signs
}

/// Calls `visit` for each character of `e` that stands outside quotes and brackets.
pub(super) fn at_top_level(e: &str, mut visit: impl FnMut(usize, char) -> bool) {
    let mut depth: i32 = 0;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in e.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if let Some(q) = quote {
            if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' | '`' => quote = Some(ch),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ if depth == 0 && !visit(idx, ch) => return,
            _ => {}
        }
    }
}

/// A function: `x => ..`, `x -> ..`, `function (x) ..` or `lambda x: ..`.
pub(super) fn is_callback(e: &str) -> bool {
    let e = e.trim();
    let start = e.strip_prefix("async ").unwrap_or(e).trim_start();
    if start.starts_with("function") || start.starts_with("lambda ") {
        return true;
    }
    let mut arrow = false;
    at_top_level(e, |idx, _| {
        arrow = e[idx..].starts_with("=>") || e[idx..].starts_with("->");
        !arrow
    });
    arrow
}

/// The values an expression can have: the branches of a condition and the sides of an
/// "or", an "and" and a default. A bracket around the whole expression is taken off.
pub(super) fn alternatives(e: &str) -> Vec<String> {
    let e = e.trim();
    if let Some(inner) = without_outer_brackets(e) {
        return alternatives(inner);
    }
    let mut parts = Vec::new();
    let mut start = 0;
    let mut skip_to = 0;
    at_top_level(e, |idx, ch| {
        if idx < skip_to {
            return true;
        }
        let rest = &e[idx..];
        let word = [" if ", " else ", " or ", " and "]
            .into_iter()
            .find(|w| rest.starts_with(w))
            .map(|w| w.len() - 1);
        let len = match ch {
            '?' if rest.starts_with("??") => Some(2),
            // `a?.b` reads a property
            '?' if !rest.starts_with("?.") => Some(1),
            // `Orders::TABLE` is one name
            ':' if rest.starts_with("::") || e[..idx].ends_with(':') => None,
            ':' => Some(1),
            '|' if rest.starts_with("||") => Some(2),
            '&' if rest.starts_with("&&") => Some(2),
            _ => word,
        };
        if let Some(len) = len {
            parts.push(&e[start..idx]);
            start = idx + len;
            skip_to = start;
        }
        true
    });
    if parts.is_empty() {
        return vec![e.to_string()];
    }
    parts.push(&e[start..]);
    parts.into_iter().flat_map(alternatives).collect()
}

pub(super) fn without_outer_brackets(e: &str) -> Option<&str> {
    let inner = e.strip_prefix('(')?.strip_suffix(')')?;
    // `(a) + (b)` starts and ends with a bracket too
    let mut outside = false;
    at_top_level(e, |_, _| {
        outside = true;
        false
    });
    let mut depth = 0i32;
    let mut closes = 0;
    for ch in e.chars() {
        depth += i32::from(ch == '(') - i32::from(ch == ')');
        closes += i32::from(depth == 0);
    }
    (!outside && closes == 1).then_some(inner)
}

/// `a + b > 10`: the result is a yes or a no, not a text.
pub(super) fn is_comparison(e: &str) -> bool {
    let mut found = false;
    at_top_level(e, |idx, _| {
        let rest = &e[idx..];
        found = ["==", "!=", "<=", ">=", " < ", " > "]
            .iter()
            .any(|sign| rest.starts_with(sign));
        !found
    });
    found
}

/// The value of a named argument (`filters='a.eq.' + id`), and the argument's name.
pub(super) fn named_argument(e: &str) -> Option<(&str, &str)> {
    let (name, value) = e.split_once('=')?;
    let name = name.trim();
    let is_name = !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.starts_with(|c: char| c.is_ascii_digit());
    (is_name && !value.starts_with(['=', '>'])).then_some((name, value.trim()))
}

/// The fixed parts of a text that is put together, with [`VALUE`] for each value in it, or
/// `None` when no part is a text (`first + second`).
pub(super) fn fixed_parts(segments: &[String]) -> Option<String> {
    let mut out = String::new();
    let mut any = false;
    for segment in segments {
        let s = segment.trim();
        let body = s.trim_start_matches(|c: char| c.is_ascii_alphabetic());
        let quoted = ['\'', '"', '`']
            .into_iter()
            .find(|q| body.starts_with(*q) && body.ends_with(*q) && body.len() >= 2);
        match quoted {
            // at most two letters in front: `f'..'`, `rb'..'`
            Some(q) if s.len() - body.len() <= 2 => {
                any = true;
                let inner = &body[1..body.len() - 1];
                out.push_str(&if q == '`' {
                    without_values(inner)
                } else {
                    inner.to_string()
                });
            }
            _ => out.push(VALUE),
        }
    }
    any.then_some(out)
}

/// `a.eq.${id}` with each `${..}` replaced by [`VALUE`].
fn without_values(template: &str) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(at) = rest.find("${") {
        out.push_str(&rest[..at]);
        out.push(VALUE);
        let mut depth = 0i32;
        let end = rest[at + 1..].char_indices().find_map(|(i, c)| {
            depth += i32::from(c == '{') - i32::from(c == '}');
            (depth == 0).then_some(at + 1 + i + 1)
        });
        match end {
            Some(end) => rest = &rest[end..],
            None => return out,
        }
    }
    out + rest
}

/// `column.operator.value` with the operator written out, or `name=eq.value`.
fn has_postgrest_operator(text: &str) -> bool {
    POSTGREST_OPERATORS
        .iter()
        .any(|op| text.contains(&format!(".{op}.")) || text.contains(&format!("={op}.")))
        || text.contains(&format!("{VALUE}.{VALUE}."))
}

/// A column with a value behind it (`name.${rest}`), or a comparison as SQL writes it. A
/// selector for an attribute (`[data-id="3"]`) has an equals sign too.
fn may_be_a_condition(text: &str) -> bool {
    if is_selector(text) {
        return false;
    }
    let column = text
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .count();
    if column > 0 && text[column..].starts_with(&format!(".{VALUE}")) {
        return true;
    }
    // `a:contains(..)` is a selector
    let lower = text.to_ascii_lowercase().replace(":contains(", "");
    !text.contains('[')
        && (text.contains(['=', '<', '>'])
            || CONDITION_WORDS.iter().any(|word| lower.contains(word)))
}

/// A selector of a page: `.even`, `#row-1`, `:contains(..)`, `li.${kind}`, `ul > li`.
fn is_selector(text: &str) -> bool {
    // names that no column has
    const TAGS: &[&str] = &[
        "tr", "td", "th", "li", "ul", "ol", "div", "span", "tbody", "thead", "img", "svg",
    ];
    let first = text.split(|c: char| !c.is_ascii_alphanumeric()).next();
    text.starts_with(['.', '#', ':']) || first.is_some_and(|name| TAGS.contains(&name))
}

/// The names of the chain in front of a call, first to last: `db.from('a').select()` gives
/// `db`, `from`, `select`. Empty when the chain starts with something that is no name.
pub(super) fn chain_before(code: &[String], line: usize, column: usize) -> Vec<String> {
    let mut text = String::new();
    for above in &code[line.saturating_sub(CHAIN_LINES)..line] {
        text.push_str(above);
        text.push('\n');
    }
    text.push_str(&code[line][..column]);
    let chars = without_quoted_text(&text);

    let is_name = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let is_gap = |c: char| c.is_whitespace() || matches!(c, '\\' | '?' | '!');
    let mut names = Vec::new();
    let mut end = chars.len();
    loop {
        while end > 0 && is_gap(chars[end - 1]) {
            end -= 1;
        }
        // the arguments, and the type in front of them: `from<Row>('a')`
        while end > 0 && matches!(chars[end - 1], ')' | ']' | '>') {
            let Some(open) = opening_of(&chars, end - 1) else {
                return names;
            };
            end = open;
        }
        let stop = end;
        while end > 0 && is_name(chars[end - 1]) {
            end -= 1;
        }
        if end == stop {
            return names;
        }
        names.insert(0, chars[end..stop].iter().collect());
        while end > 0 && is_gap(chars[end - 1]) {
            end -= 1;
        }
        if end == 0 || chars[end - 1] != '.' {
            return names;
        }
        end -= 1;
    }
}

/// Where the bracket that closes at `close` was opened.
fn opening_of(chars: &[char], close: usize) -> Option<usize> {
    let (open, shut) = match chars[close] {
        ')' => ('(', ')'),
        ']' => ('[', ']'),
        _ => ('<', '>'),
    };
    let mut depth = 0i32;
    for at in (0..=close).rev() {
        depth += i32::from(chars[at] == shut) - i32::from(chars[at] == open);
        if depth == 0 {
            return Some(at);
        }
    }
    None
}

/// The text with a blank for each character inside quotes, so that a bracket in a text counts
/// for nothing. A single or double quote ends with its line at the latest.
pub(super) fn without_quoted_text(text: &str) -> Vec<char> {
    let mut quote: Option<char> = None;
    text.chars()
        .map(|c| match quote {
            Some(q) if c == q || (c == '\n' && q != '`') => {
                quote = None;
                c
            }
            Some(_) => ' ',
            None => {
                if matches!(c, '\'' | '"' | '`') {
                    quote = Some(c);
                }
                c
            }
        })
        .collect()
}

/// The chain belongs to a library whose `filter` is no query: jQuery, lodash, D3, a data frame,
/// an array.
fn is_other_filter(chain: &[String]) -> bool {
    chain.first().is_some_and(|root| {
        let lower = root.to_ascii_lowercase();
        root.starts_with('$') && !is_client_chain(chain)
            || lower.ends_with("_df")
            || matches!(
                lower.as_str(),
                "_" | "lodash" | "d3" | "jquery" | "cheerio" | "df" | "pl" | "pd" | "spark"
            )
            || matches!(root.as_str(), "Array" | "Object")
    })
}

fn is_client_chain(chain: &[String]) -> bool {
    chain.iter().enumerate().any(|(i, name)| {
        let lower = name.to_ascii_lowercase();
        let called = i > 0;
        lower.contains("supabase")
            || lower.contains("postgrest")
            || (called
                && matches!(
                    name.as_str(),
                    "from" | "from_" | "rpc" | "objects" | "query"
                ))
            || matches!(lower.as_str(), "db" | "qb" | "qs" | "knex")
            || (lower.ends_with("query") && lower != "jquery")
            || lower.ends_with("queryset")
    })
}

/// The chain or the text shows raw SQL and not another text that starts with a word of SQL,
/// such as `task.execute('update ' + name)`.
pub(super) fn is_sql(expr: &str, chain: &[String]) -> bool {
    const SECOND_WORDS: &[&str] = &[
        "from",
        "into",
        "set",
        "where",
        "values",
        "returning",
        "join",
        "table",
        "distinct",
    ];
    const DATABASES: &[&str] = &[
        "db",
        "sql",
        "pool",
        "client",
        "conn",
        "connection",
        "cursor",
        "cur",
        "knex",
        "tx",
        "trx",
        "session",
        "engine",
        "database",
        "datasource",
        "sequelize",
        "prisma",
        "pg",
        "sqlite",
        "statement",
        "stmt",
        "template",
        "manager",
        "query",
        "queryrunner",
        "transaction",
    ];
    let first = expr
        .trim()
        .trim_start_matches(['`', '\'', '"'])
        .trim_start();
    if first.starts_with(|c: char| c.is_ascii_uppercase()) || expr.contains('*') {
        return true;
    }
    expr.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|word| SECOND_WORDS.contains(&word))
        || chain.iter().any(|name| {
            let lower = name.to_ascii_lowercase();
            lower.contains("repo") || DATABASES.iter().any(|known| lower.ends_with(known))
        })
}

/// Whether a text, put together from `segments` and passed to `.or(...)` or `.filter(...)`, is
/// the filter of a database client. `fixed` holds its fixed parts, if one is written out.
pub(super) fn is_client_filter(
    is_or: bool,
    segments: &[String],
    fixed: Option<&str>,
    chain: &[String],
    file: FileSigns,
) -> bool {
    let Some(text) = fixed else {
        // `first + second`: a text or a sum. A number in it says sum.
        let sum = segments
            .iter()
            .any(|s| s.is_empty() || s.chars().all(|c| c.is_ascii_digit() || c == '.'));
        return !is_other_filter(chain) && (is_client_chain(chain) || (file.client && !sum));
    };
    // No other library takes a text in `or`.
    if is_or || has_postgrest_operator(text) {
        return true;
    }
    if is_other_filter(chain) {
        return false;
    }
    if is_client_chain(chain) {
        return true;
    }
    may_be_a_condition(text) || (file.client && !is_selector(text))
}
