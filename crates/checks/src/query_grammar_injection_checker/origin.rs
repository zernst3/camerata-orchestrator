//! Where a value in a filter string comes from, as far as its own file shows it.

use super::guard::{checks, is_checked};
use super::scope::{
    all_bindings, binding_above, bindings_between, bound_value, has_word, indent_of, is_name,
    NoBinding,
};
use super::text::{closing_bracket, code_chars, is_literal, operands, split_top_level, ways};

/// How many bindings a value is followed through.
const STEPS: usize = 6;

/// Ordered by how much is to be done about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Origin {
    /// A constant, a number, a date, an id of the verified session or an escaped text, and the
    /// file shows every way it gets its value.
    CannotChangeTheFilter,
    /// The file does not show it, or it passed a check or a function that can't be judged here.
    Unknown,
    /// What a request or a form field holds, unchecked.
    UserInput,
}

/// The kind of filter string a value stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Grammar {
    Postgrest,
    Ldap,
    Other,
}

/// Where request and form values come from.
const INPUT_SOURCES: &[&str] = &[
    "req.query",
    "req.params",
    "req.body",
    "req.headers",
    "req.cookies",
    "req.nextUrl",
    "req.json(",
    "req.param(",
    "req.url",
    "request.query",
    "request.params",
    "request.body",
    "request.headers",
    "request.cookies",
    "request.nextUrl",
    "request.json",
    "request.url",
    "request.args",
    "request.form",
    "request.GET",
    "request.POST",
    "request.data",
    "request.values",
    "request.path_params",
    "c.req.query(",
    "c.req.param(",
    "c.req.json(",
    "ctx.query",
    "ctx.params",
    "ctx.request.body",
    "event.body",
    "event.queryStringParameters",
    "event.pathParameters",
    "searchParams",
    "useParams(",
    "formData.get(",
    "target.value",
    "currentTarget.value",
];

/// Calls that keep a text as it is, as far as the grammar of a filter goes.
const KEEPS_THE_TEXT: &[&str] = &[
    "String",
    "str",
    "trim",
    "strip",
    "toLowerCase",
    "toUpperCase",
    "lower",
    "upper",
    "get",
    "getAll",
    "query",
    "param",
    "json",
    "parse",
    "URL",
    "URLSearchParams",
    "decodeURIComponent",
    "toString",
    "join",
    "useState",
    "useParams",
    "useSearchParams",
    "Object",
    "fromEntries",
    "slice",
    "useDebounce",
    "useDeferredValue",
    "normalize",
    "headers",
    "cookies",
    "escapeHtml",
    "escape_html",
    "encodeURI",
    "encodeURIComponent",
];

/// Reads of the session that check it with the server or its signature.
const VERIFIED_SESSION: &[&str] = &[
    "auth.getUser(",
    "auth.get_user(",
    "auth.getClaims(",
    "auth.get_claims(",
    "getServerSession(",
];

/// The file a value stands in.
#[derive(Clone, Copy)]
pub(super) struct Place<'a> {
    pub(super) path: &'a str,
    pub(super) code: &'a [String],
}

/// Where `value`, which stands in line `idx` right after the text `before`, comes from.
pub(super) fn of(
    place: Place<'_>,
    idx: usize,
    value: &str,
    before: &str,
    grammar: Grammar,
) -> Origin {
    let escaped = match grammar {
        Grammar::Postgrest => before.ends_with('"') && escapes_quotes(value),
        Grammar::Ldap => is_escaped_by_a_library(place.code, value),
        Grammar::Other => false,
    };
    if escaped {
        return Origin::CannotChangeTheFilter;
    }
    follow(place, idx, value, STEPS)
}

/// The worst of all the ways `value` may get what it holds.
fn follow(place: Place<'_>, idx: usize, value: &str, steps: usize) -> Origin {
    ways(value)
        .into_iter()
        .map(|way| {
            let origin = follow_one(place, idx, &way.value, steps);
            let is_the_checked_branch = way
                .condition
                .is_some_and(|(condition, holds)| checks(&condition, &way.value) == Some(holds));
            if origin == Origin::UserInput && is_the_checked_branch {
                Origin::Unknown
            } else {
                origin
            }
        })
        .max()
        .unwrap_or(Origin::Unknown)
}

fn follow_one(place: Place<'_>, idx: usize, value: &str, steps: usize) -> Origin {
    let Place { path, code } = place;
    if value.is_empty() {
        return Origin::Unknown;
    }
    let parts = operands(value);
    let is_joined = parts.len() != 1 || parts[0].0 != value;
    if is_joined {
        return parts
            .iter()
            .map(|(part, _)| follow(place, idx, part, steps))
            .max()
            .unwrap_or(Origin::CannotChangeTheFilter);
    }
    if is_harmless_kind(path, value) || is_verified_id(code, idx, value) {
        return Origin::CannotChangeTheFilter;
    }
    if steps == 0 || changes_the_text(code, value) || looks_up_a_list(path, value) {
        return Origin::Unknown;
    }
    if names_input(path, value) {
        return if is_checked(code, 0, idx, value) {
            Origin::Unknown
        } else {
            Origin::UserInput
        };
    }
    let Some(root) = leading_name(value) else {
        return Origin::Unknown;
    };
    let (at, bound) = match binding_above(code, idx, &root) {
        Ok(binding) => binding,
        Err(NoBinding::Taken(Some((at, list)))) => {
            // A value of a list is as good as the list, but a check of it is not seen here.
            let origin = follow(place, at, &list, steps - 1);
            return if origin == Origin::UserInput && !is_checked(code, at, idx, &root) {
                origin
            } else {
                Origin::Unknown
            };
        }
        Err(_) => return Origin::Unknown,
    };
    let origin = bindings_between(code, at, idx, &root)
        .into_iter()
        .map(|(line, bound)| follow(place, line, &bound, steps - 1))
        .fold(follow(place, at, &bound, steps - 1), Origin::max);
    match origin {
        // Every place that sets the name has to be harmless, and only the name itself is.
        Origin::CannotChangeTheFilter
            if value == root
                && all_bindings(code, &root).iter().all(|(line, bound)| {
                    follow(place, *line, bound, steps - 1) == Origin::CannotChangeTheFilter
                }) =>
        {
            origin
        }
        Origin::UserInput if !is_checked(code, at + 1, idx, &root) => origin,
        _ => Origin::Unknown,
    }
}

/// A literal, a number or a date: it holds no comma, quote or parenthesis of a user.
fn is_harmless_kind(path: &str, value: &str) -> bool {
    if is_literal(value) {
        return true;
    }
    let numbers: &[&str] = if path.ends_with(".py") {
        &["int", "float"]
    } else {
        &[
            "Number",
            "parseInt",
            "parseFloat",
            "Number.parseInt",
            "Math.floor",
            "Math.round",
            "Date.now",
        ]
    };
    numbers.iter().any(|name| {
        value.strip_prefix(name).is_some_and(|rest| {
            rest.starts_with('(') && closing_bracket(rest) == Some(rest.len() - 1)
        })
    }) || [".toISOString()", ".isoformat()"]
        .iter()
        .any(|end| value.strip_suffix(end).is_some_and(is_one_term))
}

/// Whether `s` has no operator outside brackets.
fn is_one_term(s: &str) -> bool {
    let bare = s.strip_prefix("new ").unwrap_or(s);
    let mut depth = 0i32;
    !code_chars(bare).into_iter().any(|(_, c)| {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            _ => {}
        }
        depth == 0 && !(is_name(c) || matches!(c, '.' | ')' | ']' | '!'))
    })
}

/// `user.id`, `data.user.id` or `claims.sub` of a session that this file reads in a verified way.
fn is_verified_id(code: &[String], idx: usize, value: &str) -> bool {
    let plain = value.replace(['?', '!'], "");
    let is_id = plain.ends_with(".id") || plain.ends_with(".sub");
    if !is_id || !plain.chars().all(|c| is_name(c) || c == '.') {
        return false;
    }
    let is_set_by = |line: usize, name: &str, reads: &dyn Fn(usize, &str) -> bool| {
        binding_above(code, line, name).is_ok()
            && all_bindings(code, name)
                .iter()
                .all(|(line, bound)| reads(*line, bound))
    };
    leading_name(&plain).is_some_and(|root| {
        is_set_by(idx, &root, &|line, bound| {
            reads_the_session(bound)
                || leading_name(bound).is_some_and(|from| {
                    from != root
                        && is_one_term(bound)
                        && bound.ends_with(".user")
                        && is_set_by(line, &from, &|_, b| reads_the_session(b))
                })
        })
    })
}

/// Whether `bound` is a verified read of the session and nothing else.
fn reads_the_session(bound: &str) -> bool {
    let read = bound.trim_start_matches('(').trim_start();
    let read = read.strip_prefix("await ").unwrap_or(read);
    let read = read.trim_start_matches('(');
    VERIFIED_SESSION.iter().any(|call| {
        read.find(call).is_some_and(|at| {
            let open = at + call.len() - 1;
            let tail = closing_bracket(&read[open..]).map(|end| &read[open + end + 1..]);
            let is_path = |s: &str| s.chars().all(|c| is_name(c) || ".?!)".contains(c));
            is_path(&read[..at]) && tail.is_some_and(is_path)
        })
    })
}

/// Whether `value` is one text with its quotes and backslashes escaped.
fn escapes_quotes(value: &str) -> bool {
    let compact = value.replace(' ', "");
    [
        r#".replace(/["\\]/g,"#,
        r#".replace(/[\\"]/g,"#,
        r#".replace(/(["\\])/g,"#,
        r#".replace(/([\\"])/g,"#,
    ]
    .iter()
    .filter_map(|form| compact.split_once(form))
    .any(|(text, to)| {
        let to = to.trim_end_matches(')').trim_matches(['\'', '"']);
        is_one_term(text) && matches!(to, r"\\$&" | r"\\$1")
    })
}

/// Whether the escape function of an LDAP package makes the value: the file imports its name from
/// a package whose name says LDAP. A function of the app's own is not judged here.
fn is_escaped_by_a_library(code: &[String], value: &str) -> bool {
    let Some(open) = value.find(['(', '`']) else {
        return false;
    };
    let name = &value[..open];
    let is_whole = if value[open..].starts_with('`') {
        super::text::is_template(&value[open..])
    } else {
        closing_bracket(&value[open..]) == Some(value.len() - open - 1)
    };
    let root = name.split('.').next().unwrap_or(name);
    is_whole
        && name.chars().all(|c| is_name(c) || c == '.')
        && name.to_lowercase().contains("escape")
        && code.iter().any(|line| {
            let from = line
                .split(['\'', '"'])
                .nth(1)
                .or_else(|| line.trim_start().strip_prefix("from ")?.split(' ').next());
            has_word(line, root)
                && (line.contains("import") || line.contains("require("))
                && from.is_some_and(|p| p.contains("ldap") && !p.starts_with(['.', '/', '@', '~']))
        })
}

/// `COLUMNS[req.query.sort]` gives what the list holds, not what the request does.
fn looks_up_a_list(path: &str, value: &str) -> bool {
    value.split_once('[').is_some_and(|(list, _)| {
        !list.is_empty() && list.chars().all(|c| is_name(c) || c == '.') && !names_input(path, list)
    })
}

fn names_input(path: &str, value: &str) -> bool {
    let is_route_file = ["route.ts", "route.js", "page.tsx", "page.jsx", "page.js"]
        .iter()
        .any(|end| path.ends_with(end));
    INPUT_SOURCES
        .iter()
        .any(|source| find_from_word_start(value, source))
        || (is_route_file && find_from_word_start(value, "params."))
}

/// Whether the value goes through a call that may check or clean it.
fn changes_the_text(code: &[String], value: &str) -> bool {
    calls_in(value).iter().any(|name| {
        if REPLACES.contains(&name.as_str()) {
            return takes_out_separators(value);
        }
        !keeps_the_text(name) && !is_own_plain_function(code, name)
    })
}

const REPLACES: &[&str] = &["replace", "replaceAll", "sub"];

/// Whether the replacements in `value` leave no comma and no bracket: they take these out, or
/// everything but a list of characters.
fn takes_out_separators(value: &str) -> bool {
    let patterns: String = REPLACES
        .iter()
        .flat_map(|name| value.match_indices(name).map(|(at, name)| at + name.len()))
        .filter_map(|end| value[end..].strip_prefix('('))
        .map(|rest| {
            let first = split_top_level(rest, ',').into_iter().next();
            first.unwrap_or_default()
        })
        .collect();
    patterns.contains("[^")
        || patterns.contains("\\W")
        || (patterns.contains(',') && patterns.contains(')'))
}

/// The names of the calls in `text`; `JSON.parse` keeps its first part, a schema's `parse` is
/// `.parse`.
fn calls_in(text: &str) -> Vec<String> {
    text.match_indices('(')
        .filter_map(|(at, _)| {
            let start = text[..at]
                .char_indices()
                .rev()
                .take_while(|(_, c)| is_name(*c))
                .last()
                .map(|(i, _)| i)?;
            let name = &text[start..at];
            Some(if name != "parse" {
                name.to_string()
            } else if text[..start].ends_with("JSON.") {
                "JSON.parse".to_string()
            } else {
                ".parse".to_string()
            })
        })
        .collect()
}

fn keeps_the_text(name: &str) -> bool {
    name == "JSON.parse" || KEEPS_THE_TEXT.contains(&name)
}

/// Whether this file writes the function `name` and nothing in it could clean a text: it calls
/// nothing but what keeps the text.
fn is_own_plain_function(code: &[String], name: &str) -> bool {
    let is_head = |line: &str| {
        let line = line.trim_start().trim_start_matches("export ");
        let line = line.trim_start_matches("async ");
        [format!("function {name}("), format!("def {name}(")]
            .iter()
            .any(|head| line.starts_with(head))
            || (line.contains("=>") && bound_value(line, name).is_some())
    };
    let Some(at) = code.iter().position(|line| is_head(line)) else {
        return false;
    };
    let own = indent_of(&code[at]);
    let body = code[at + 1..]
        .iter()
        .take_while(|line| line.trim().is_empty() || indent_of(line) > own);
    std::iter::once(&code[at])
        .chain(body)
        .flat_map(|line| calls_in(line))
        .all(|call| call == name || keeps_the_text(&call) || matches!(&*call, "return" | "if"))
        && !code[at].contains(" in ")
}

/// The name an expression starts with, past `await`, `(` and `new`.
fn leading_name(value: &str) -> Option<String> {
    let mut rest = value.trim_start_matches(['(', '!']);
    for word in ["await ", "String(", "str("] {
        rest = rest
            .strip_prefix(word)
            .unwrap_or(rest)
            .trim_start_matches('(');
    }
    let name: String = rest.chars().take_while(|c| is_name(*c)).collect();
    (!name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit())).then_some(name)
}

fn find_from_word_start(text: &str, word: &str) -> bool {
    text.match_indices(word)
        .any(|(at, _)| !text[..at].chars().next_back().is_some_and(is_name))
}
