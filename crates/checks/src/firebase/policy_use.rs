//! What the body of an `authPolicy` callback does with the caller: whether a name that holds the
//! caller is compared with something, looked up in a list or handed to another function (the policy
//! decides who gets in), or is only asked to be there (any signed in user gets in).

use super::functions::is_ident_char;

/// Calls that tell nothing about who the caller is.
const NOT_A_DECISION: &[&str] = &[
    "Boolean",
    "isSignedIn",
    "resolve",
    "if",
    "while",
    "return",
    "await",
    "typeof",
];

/// Values that a comparison only uses to ask whether the caller is there at all.
const NOTHING: &[&str] = &[
    "null",
    "undefined",
    "void 0",
    "true",
    "false",
    "\"\"",
    "''",
    "``",
    "\"undefined\"",
    "'undefined'",
];

/// Logging calls: `console.info(`, `Sentry.setUser(`, a plain `log(`.
const LOGGING: &[&str] = &["console.", "logger.", "Sentry.", "log("];

/// What strict TypeScript asks for behind an id that may be missing.
const FALLBACKS: &[&str] = &[
    "?? \"\"",
    "?? ''",
    "?? ``",
    "|| \"\"",
    "|| ''",
    "|| ``",
    "as string",
];

/// Split `text` at every `at` outside brackets.
pub(super) fn split_top(text: &str, at: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, c) in text.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            c if c == at && depth == 0 => {
                parts.push(text[start..i].trim());
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(text[start..].trim());
    parts
}

/// A parameter without its type, its default value and its question mark: the text up to the first
/// `:`, `=` or `?` outside brackets.
pub(super) fn without_type(param: &str) -> &str {
    [':', '=', '?']
        .iter()
        .fold(param.trim(), |rest, at| split_top(rest, *at)[0])
}

/// The names that a parameter binds: the name itself, or each name of a pattern
/// (`{ uid: owner = "", ...rest }` binds `owner` and `rest`).
pub(super) fn bound_names(param: &str) -> Vec<String> {
    let param = without_type(param.trim().trim_start_matches("..."));
    let inner = param
        .strip_prefix('{')
        .and_then(|p| p.strip_suffix('}'))
        .or_else(|| param.strip_prefix('[').and_then(|p| p.strip_suffix(']')));
    let Some(inner) = inner else {
        let is_name = !param.is_empty() && param.chars().all(is_ident_char);
        return is_name.then(|| param.to_string()).into_iter().collect();
    };
    split_top(inner, ',')
        .into_iter()
        .flat_map(|entry| {
            // `key: name` binds what stands behind the colon.
            let renamed = split_top(split_top(entry, '=')[0], ':');
            bound_names(renamed.last().copied().unwrap_or_default())
        })
        .collect()
}

/// `body` without its [`LOGGING`] calls: a log line decides nothing.
pub(super) fn without_logging(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(at) = LOGGING
        .iter()
        .flat_map(|log| rest.match_indices(log))
        .map(|(at, _)| at)
        .filter(|at| !rest[..*at].ends_with(|c| is_ident_char(c) || c == '.'))
        .min()
    {
        out.push_str(&rest[..at]);
        let call = &rest[at..];
        let after_call = call.find('(').and_then(|open| {
            let args = super::functions::balanced(&call[open..], '(', ')')?;
            Some(args.1)
        });
        let Some(after) = after_call else {
            out.push_str(call);
            return out;
        };
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Whether the body decides by one of `names`, each of which holds the caller or a part of it.
pub(super) fn decides_by(names: &[String], body: &str) -> bool {
    let mut names = names.to_vec();
    for name in names.clone() {
        names.extend(aliases(&name, body));
    }
    names
        .iter()
        .any(|name| uses(body, name).any(|(start, end)| use_decides(body, start, end)))
}

/// Names assigned from the caller: `const uid = auth?.uid;`, `const { uid } = auth;`.
fn aliases(name: &str, body: &str) -> Vec<String> {
    uses(body, name)
        .filter_map(|(start, _)| {
            let before = body[..start].trim_end().strip_suffix('=')?;
            let at = ["const ", "let ", "var "]
                .iter()
                .filter_map(|keyword| before.rfind(keyword).map(|i| i + keyword.len()))
                .max()?;
            let target = &before[at..];
            (!target.contains([';', '\n'])).then(|| bound_names(target))
        })
        .flatten()
        .collect()
}

/// Every place where `name` stands as a whole word, with a following `.uid`, a fallback for a missing
/// id (`?? ""`) and brackets of its own (`(auth?.uid ?? "")`) as a part of it.
fn uses<'a>(body: &'a str, name: &'a str) -> impl Iterator<Item = (usize, usize)> + 'a {
    body.match_indices(name).filter_map(move |(start, _)| {
        let mut end = start + name.len();
        let glued = body[..start]
            .chars()
            .last()
            .is_some_and(|c| is_ident_char(c) || c == '.')
            && !body[..start].ends_with("...");
        if glued || body[end..].starts_with(is_ident_char) {
            return None;
        }
        end += non_null(&body[end..]);
        for uid in ["?.uid", ".uid"] {
            if let Some(after) = body[end..].strip_prefix(uid) {
                if !after.starts_with(is_ident_char) {
                    end += uid.len();
                    end += non_null(&body[end..]);
                    break;
                }
            }
        }
        end += fallback(&body[end..]);
        Some(with_own_brackets(body, start, end))
    })
}

/// The length of one of [`FALLBACKS`] at the start of `after`, with the white space before it.
fn fallback(after: &str) -> usize {
    let text = after.trim_start();
    FALLBACKS
        .iter()
        .find(|f| starts_with_word(text, f))
        .map_or(0, |f| after.len() - text.len() + f.len())
}

/// `start..end` with the plain brackets around it. The brackets of a call stay outside.
fn with_own_brackets(body: &str, start: usize, end: usize) -> (usize, usize) {
    let before = body[..start].trim_end();
    let after = body[end..].trim_start();
    let (Some(outer), true) = (before.strip_suffix('('), after.starts_with(')')) else {
        return (start, end);
    };
    let outer_text = outer.trim_end();
    let is_plain = !outer_text.ends_with(|c| is_ident_char(c) || matches!(c, ')' | ']' | '.'))
        || ends_with_word(outer_text, "return")
        || ends_with_word(outer_text, "await");
    if !is_plain {
        return (start, end);
    }
    with_own_brackets(body, outer.len(), body.len() - after.len() + 1)
}

/// The length of TypeScript's `!` behind a name, which is no part of a `!=`.
fn non_null(after: &str) -> usize {
    usize::from(after.starts_with('!') && !after.starts_with("!="))
}

/// Whether the use of the caller at `start..end` decides who gets in.
fn use_decides(body: &str, start: usize, end: usize) -> bool {
    let before = body[..start].trim_end();
    let after = body[end..].trim_start();
    if ends_with_word(before, "typeof") {
        return false;
    }
    // Compared with something: `auth.uid === OWNER`, `OWNER === auth.uid`.
    for operator in ["===", "!==", "==", "!="] {
        if let Some(other) = after.strip_prefix(operator) {
            return !NOTHING
                .iter()
                .any(|n| starts_with_word(other.trim_start(), n));
        }
        if let Some(other) = before.strip_suffix(operator) {
            return !NOTHING.iter().any(|n| ends_with_word(other.trim_end(), n));
        }
    }
    if ["startsWith(", "endsWith("].iter().any(|test| {
        after
            .trim_start_matches('?')
            .strip_prefix('.')
            .is_some_and(|call| call.starts_with(test))
    }) {
        return true;
    }
    // Part of a text, which names a record, or a key looked up in a list.
    if before.ends_with("${")
        || before.ends_with('+')
        || after.starts_with('+')
        || after.starts_with("in ")
    {
        return true;
    }
    before.ends_with(['(', ',', '[', '{', ':'])
        && after.starts_with([')', ',', ']', '}'])
        && handed_on(before)
}

/// Whether the innermost call or lookup around the end of `before` takes the caller as an argument:
/// `isAdmin(`, `isAdmin({ uid: `, `ADMINS[`. A plain bracket, `if (` and `Boolean(` do not count.
fn handed_on(before: &str) -> bool {
    let mut depth = 0i32;
    for (i, c) in before.char_indices().rev() {
        match c {
            ')' | ']' | '}' => depth += 1,
            '(' | '[' | '{' if depth > 0 => depth -= 1,
            '(' | '[' => {
                let callee = before[..i].trim_end().trim_end_matches("?.");
                let name = &callee[callee
                    .rfind(|c: char| !is_ident_char(c))
                    .map_or(0, |at| at + 1)..];
                if NOT_A_DECISION.contains(&name) {
                    return false;
                }
                if !name.is_empty() || callee.ends_with([')', ']']) {
                    return true;
                }
            }
            ';' if depth == 0 => return false,
            _ => {}
        }
    }
    false
}

fn starts_with_word(text: &str, word: &str) -> bool {
    text.strip_prefix(word)
        .is_some_and(|rest| !rest.starts_with(is_ident_char))
}

fn ends_with_word(text: &str, word: &str) -> bool {
    text.strip_suffix(word)
        .is_some_and(|rest| !rest.ends_with(is_ident_char))
}
