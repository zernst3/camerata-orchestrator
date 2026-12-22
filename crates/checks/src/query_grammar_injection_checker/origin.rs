//! Where a value in a filter string comes from, as far as its own file shows it.

/// How many bindings a value is followed through.
const STEPS: usize = 4;

/// How many lines above the use a check of the value is looked for.
const LINES_ABOVE: usize = 60;

/// Ordered by how much is to be done about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Origin {
    /// A constant, a number, a date, an id of the verified session or an escaped text.
    CannotChangeTheFilter,
    /// The file does not show it, or a check stands in between that can't be judged here.
    Unknown,
    /// What a request or a form field holds, unchecked.
    UserInput,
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
];

/// Reads of the session that check it with the server or its signature.
const VERIFIED_SESSION: &[&str] = &[
    "auth.getUser(",
    "auth.get_user(",
    "auth.getClaims(",
    "auth.get_claims(",
    "getServerSession(",
    "await auth()",
];

/// Signs of a check on a line that names the value.
const CHECKS: &[&str] = &[
    ".test(",
    ".includes(",
    ".has(",
    ".indexOf(",
    ".match(",
    ".matches(",
    ".safeParse(",
    "fullmatch(",
    " in ",
    "!== '",
    "!== \"",
    "!= '",
    "!= \"",
    "case ",
];

/// Where `value`, which stands in line `idx` right after the text `before`, comes from.
pub(super) fn of(
    path: &str,
    code: &[String],
    idx: usize,
    value: &str,
    before: &str,
    is_ldap: bool,
) -> Origin {
    // `"${q.replace(/[\\"]/g, ...)}"`: a text in double quotes with quotes and backslashes escaped.
    if before.ends_with('"') && escapes_quotes(value) {
        return Origin::CannotChangeTheFilter;
    }
    if is_ldap && is_escaped_by_a_library(code, value) {
        return Origin::CannotChangeTheFilter;
    }
    follow(path, code, idx, value, STEPS)
}

fn follow(path: &str, code: &[String], idx: usize, value: &str, steps: usize) -> Origin {
    let value = value.trim();
    if is_harmless_kind(value) || is_verified_id(code, value) {
        return Origin::CannotChangeTheFilter;
    }
    if changes_the_text(value) || steps == 0 {
        return Origin::Unknown;
    }
    let root = leading_name(value);
    if names_input(path, value) {
        return if is_checked_above(code, idx, value) {
            Origin::Unknown
        } else {
            Origin::UserInput
        };
    }
    let Some(root) = root else {
        return Origin::Unknown;
    };
    let Some((at, bound)) = binding_above(code, idx, &root) else {
        return Origin::Unknown;
    };
    let origin = follow(path, code, at, &bound, steps - 1);
    match origin {
        // Every place that sets the name has to be harmless, and only the name itself is.
        Origin::CannotChangeTheFilter
            if value == root
                && all_bindings(code, &root).iter().all(|(line, bound)| {
                    follow(path, code, *line, bound, steps - 1) == Origin::CannotChangeTheFilter
                }) =>
        {
            origin
        }
        Origin::UserInput if !is_checked_above(code, idx, &root) => origin,
        _ => Origin::Unknown,
    }
}

/// A literal, a number, a date or a length: it holds no comma, quote or parenthesis of a user.
fn is_harmless_kind(value: &str) -> bool {
    if super::is_literal_segment(value) && !value.contains("${") {
        return true;
    }
    let is_one_call = |name: &str| {
        value
            .strip_prefix(name)
            .is_some_and(|rest| rest.starts_with('(') && closes_at_the_end(rest))
    };
    [
        "Number",
        "parseInt",
        "parseFloat",
        "Number.parseInt",
        "Math.floor",
        "Math.round",
        "int",
        "float",
        "Date.now",
    ]
    .iter()
    .any(|name| is_one_call(name))
        || [".toISOString()", ".isoformat()"]
            .iter()
            .any(|end| value.strip_suffix(end).is_some_and(is_one_term))
}

/// Whether the parenthesis that opens `s` closes at its end.
fn closes_at_the_end(s: &str) -> bool {
    let mut depth = 0i32;
    for (at, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return at + 1 == s.len();
                }
            }
            _ => {}
        }
    }
    false
}

/// Whether `s` has no operator outside parentheses (`q || new Date()` has one).
fn is_one_term(s: &str) -> bool {
    let mut depth = 0i32;
    let bare = s.strip_prefix("new ").unwrap_or(s);
    !bare.chars().any(|c| {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            _ => {}
        }
        depth == 0 && matches!(c, ' ' | '|' | '?' | '+')
    })
}

/// `user.id`, `data.user.id` or `claims.sub` of a session that this file reads in a verified way.
fn is_verified_id(code: &[String], value: &str) -> bool {
    let plain = value.replace(['?', '!'], "");
    let is_id = plain.ends_with(".id") || plain.ends_with(".sub");
    if !is_id || !plain.chars().all(|c| is_name(c) || c == '.') {
        return false;
    }
    let Some(root) = leading_name(&plain) else {
        return false;
    };
    let bindings = all_bindings(code, &root);
    !bindings.is_empty()
        && bindings.iter().all(|(_, bound)| {
            VERIFIED_SESSION.iter().any(|read| bound.contains(read))
                || leading_name(bound).is_some_and(|from| {
                    from != root
                        && bound.trim_end_matches(';').ends_with(".user")
                        && !all_bindings(code, &from).is_empty()
                        && all_bindings(code, &from)
                            .iter()
                            .all(|(_, b)| VERIFIED_SESSION.iter().any(|read| b.contains(read)))
                })
        })
}

fn escapes_quotes(value: &str) -> bool {
    let compact = value.replace(' ', "");
    [
        r#".replace(/["\\]/g,"#,
        r#".replace(/[\\"]/g,"#,
        r#".replace(/(["\\])/g,"#,
        r#".replace(/([\\"])/g,"#,
    ]
    .iter()
    .any(|form| compact.contains(form) && compact.contains(r"\\"))
}

/// Whether an LDAP library's escape function makes the value. One written in the same file is
/// not judged here.
fn is_escaped_by_a_library(code: &[String], value: &str) -> bool {
    let Some(open) = value.find(['(', '`']) else {
        return false;
    };
    let name = &value[..open];
    let last = name.rsplit('.').next().unwrap_or(name);
    let closes = value[open..].starts_with('`') || closes_at_the_end(&value[open..]);
    closes
        && name.chars().all(|c| is_name(c) || c == '.')
        && name.to_lowercase().contains("escape")
        && !code.iter().any(|line| {
            (line.contains("function ") || line.contains("def ") || line.contains("=>"))
                && has_word(line, last)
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
fn changes_the_text(value: &str) -> bool {
    let mut from = 0;
    while let Some(at) = value[from..].find('(').map(|p| from + p) {
        let name: String = value[..at]
            .chars()
            .rev()
            .take_while(|c| is_name(*c))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        // `schema.parse(` checks, `JSON.parse(` does not.
        let is_schema = name == "parse" && !value[..at].ends_with("JSON.parse");
        if is_schema || (!name.is_empty() && !KEEPS_THE_TEXT.contains(&name.as_str())) {
            return true;
        }
        from = at + 1;
    }
    false
}

/// Whether a line above, up to [`LINES_ABOVE`], checks `name`.
fn is_checked_above(code: &[String], idx: usize, name: &str) -> bool {
    code[idx.saturating_sub(LINES_ABOVE)..idx]
        .iter()
        .any(|line| {
            let lower = line.to_lowercase();
            line.contains(name)
                && (CHECKS.iter().any(|check| line.contains(check))
                    || ["valid", "isuuid", "assert", "check", "sanitize"]
                        .iter()
                        .any(|word| lower.contains(word)))
        })
}

/// The nearest line above that sets `name` where line `idx` can see it, with what it is set to.
fn binding_above(code: &[String], idx: usize, name: &str) -> Option<(usize, String)> {
    let mut indent = indent_of(&code[idx]);
    for at in (0..idx).rev() {
        let line = &code[at];
        if line.trim().is_empty() {
            continue;
        }
        let own = indent_of(line);
        if own <= indent {
            if let Some(bound) = bound_value(line, name) {
                return Some((at, state_input(code, line, &bound)));
            }
            // The head of the enclosing function takes it as a parameter.
            let opens = own < indent;
            let is_head = line.contains("function")
                || line.contains("=>")
                || line.contains("def ")
                || line.trim_end().ends_with(") {");
            if opens && is_head && has_word(line, name) {
                return None;
            }
            indent = own;
        }
    }
    None
}

/// `[search, setSearch] = useState('')` holds what a form field gives to `setSearch`.
fn state_input(code: &[String], line: &str, bound: &str) -> String {
    if !bound.trim_start().starts_with("useState") {
        return bound.to_string();
    }
    let setter = line
        .split_once(',')
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(setter, _)| setter.trim())
        .filter(|setter| !setter.is_empty());
    let takes_a_field = setter.is_some_and(|setter| {
        code.iter().any(|l| {
            l.contains(&format!("{setter}(")) && l.contains("arget.value")
                || l.contains(&format!("onChangeText={{{setter}}}"))
        })
    });
    if takes_a_field {
        "event.target.value".to_string()
    } else {
        String::new()
    }
}

fn all_bindings(code: &[String], name: &str) -> Vec<(usize, String)> {
    code.iter()
        .enumerate()
        .filter_map(|(at, line)| Some((at, bound_value(line, name)?)))
        .collect()
}

/// What `line` sets `name` to: `name = x`, `const { name } = x`, `const [name] = x`.
fn bound_value(line: &str, name: &str) -> Option<String> {
    let mut from = 0;
    let at = loop {
        let at = from + line[from..].find('=')?;
        let next = line[at + 1..].chars().next();
        let previous = line[..at].chars().next_back();
        let is_plain = !matches!(next, Some('=' | '>'))
            && !matches!(
                previous,
                Some('=' | '!' | '<' | '>' | '+' | '-' | '|' | '&' | '?')
            );
        if is_plain {
            break at;
        }
        from = at + 1;
        if matches!(next, Some('=')) {
            from += 1;
        }
    };
    let left = line[..at].trim();
    if left.contains('(') && !left.contains(['{', '[']) || !has_word(left, name) {
        return None;
    }
    // `obj.name = x` sets a property, and `name: Type = x` the name.
    if left.contains(&format!(".{name}")) {
        return None;
    }
    Some(line[at + 1..].trim().trim_end_matches(';').to_string())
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

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$')
}

fn find_from_word_start(text: &str, word: &str) -> bool {
    text.match_indices(word)
        .any(|(at, _)| !text[..at].chars().next_back().is_some_and(is_name))
}

fn has_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        !text[..at].chars().next_back().is_some_and(is_name)
            && !text[at + word.len()..].chars().next().is_some_and(is_name)
    })
}
