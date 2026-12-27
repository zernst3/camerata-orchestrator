//! Whether a value in a filter string can change the filter, as far as its own file shows it.
//!
//! The question is what is known to be safe, not what looks like user input: a value that is not
//! read whole counts as an unchecked one.

use super::guard::{is_checked, is_cleaned};
use super::python_text;
use super::scope::{
    all_bindings, binding_above, has_word, is_constant_at, is_name, is_plain_parameter,
    list_of_loop, may_set, only_binding, takes_apart, Binding,
};
use super::text::{
    closing_bracket, code_chars, is_literal, operands, string_end, top_level,
    values_with_the_text_before, ways, without_outer_brackets,
};

/// How many bindings a value is followed through.
const STEPS: usize = 6;

/// Ordered by how much is to be done about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Origin {
    /// A constant, a number, a date, an id of the verified session, an escaped text or one that a
    /// check or a replacement limits, and the file shows every way it gets its value.
    CannotChangeTheFilter,
    /// The plain parameter of a function that this file does not call, or an imported name.
    NotInThisFile,
    /// Everything else: user input, or a value that is not read whole.
    NotLimited,
}

/// The kind of filter string a value stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Grammar {
    Postgrest,
    Ldap,
    Other,
}

/// Reads of the session that check it with the server or its signature.
const VERIFIED_SESSION: &[&str] = &[
    "auth.getUser(",
    "auth.get_user(",
    "auth.getClaims(",
    "auth.get_claims(",
];

/// The steps from such a read to its id. Every other part of a session (`user_metadata`) may be
/// written by the user.
const SESSION_STEPS: &[&str] = &["", "const", "data", "user", "claims", "session", "error"];

/// The file a value stands in.
#[derive(Clone, Copy)]
pub(super) struct Place<'a> {
    pub(super) path: &'a str,
    pub(super) code: &'a [String],
}

impl Place<'_> {
    pub(super) fn is_python(&self) -> bool {
        self.path.ends_with(".py")
    }

    /// The values in a built text, each with the text in front of it, as the language reads it.
    pub(super) fn operands(&self, expr: &str) -> Vec<(String, String)> {
        if self.is_python() {
            values_with_the_text_before(python_text::pieces(expr))
        } else {
            operands(expr)
        }
    }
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
        .iter()
        .map(|way| follow_one(place, idx, way, steps))
        .max()
        .unwrap_or(Origin::NotLimited)
}

fn follow_one(place: Place<'_>, idx: usize, value: &str, steps: usize) -> Origin {
    let code = place.code;
    if value.is_empty() {
        return Origin::NotLimited;
    }
    let parts = place.operands(value);
    let is_joined = parts.len() != 1 || parts[0].0 != value;
    if is_joined {
        return parts
            .iter()
            .map(|(part, _)| follow(place, idx, part, steps))
            .max()
            .unwrap_or(Origin::CannotChangeTheFilter);
    }
    if is_harmless_kind(place, value) || is_cleaned(value) || is_verified_id(code, idx, value) {
        return Origin::CannotChangeTheFilter;
    }
    if steps == 0 || !value.chars().all(is_name) {
        return Origin::NotLimited;
    }
    follow_name(place, idx, value, steps - 1)
}

/// Where a plain name gets its value, if every place that sets it is read.
fn follow_name(place: Place<'_>, idx: usize, name: &str, steps: usize) -> Origin {
    let code = place.code;
    match binding_above(code, idx, name) {
        Binding::Set(at, bound) => {
            let is_constant = is_constant_at(code, at, idx, name);
            let is_only = only_binding(code, name).is_some();
            if (is_constant || is_only) && is_checked(code, at + 1, idx, name) {
                return Origin::CannotChangeTheFilter;
            }
            let bindings = if is_constant {
                vec![(at, bound)]
            } else {
                all_bindings(code, name)
            };
            // Without `const`, any line of the file may set the name, so all of them are read.
            let is_read = |line: &String| {
                !takes_apart(line, name) && (is_constant || sets_the_name(line, name))
            };
            if !bindings.iter().all(|(line, _)| is_read(&code[*line]))
                || (!is_constant && code.iter().any(|line| may_set(line, name)))
            {
                return Origin::NotLimited;
            }
            bindings
                .iter()
                .map(|(line, bound)| follow(place, *line, bound, steps))
                .max()
                .unwrap_or(Origin::NotLimited)
        }
        Binding::Taken(at) => {
            if !all_bindings(code, name).is_empty() {
                return Origin::NotLimited;
            }
            if let Some(list) = list_of_loop(&code[at], name) {
                return follow_list(place, at, &list, steps);
            }
            match is_plain_parameter(code, at, name) {
                Some(_) if code.iter().any(|line| may_set(line, name)) => Origin::NotLimited,
                Some(_) if is_checked(code, at + 1, idx, name) => Origin::CannotChangeTheFilter,
                Some(false) => Origin::NotInThisFile,
                Some(true) | None => Origin::NotLimited,
            }
        }
        Binding::NotFound => {
            let is_imported_at_most = |(at, line): (usize, &String)| {
                let times = if at == idx { 1 } else { 0 };
                line.starts_with("import ")
                    || line.starts_with("from ")
                    || line.split(|c| !is_name(c)).filter(|w| *w == name).count() <= times
            };
            if code.iter().enumerate().all(is_imported_at_most) {
                Origin::NotInThisFile
            } else {
                Origin::NotLimited
            }
        }
    }
}

/// A value of a list is as good as the list: only one that comes in from another file is open.
fn follow_list(place: Place<'_>, at: usize, list: &str, steps: usize) -> Origin {
    if list.chars().all(is_name) && steps > 0 {
        follow_name(place, at, list, steps - 1).max(Origin::NotInThisFile)
    } else {
        Origin::NotLimited
    }
}

/// A literal, a number or a date: it holds no comma, quote or parenthesis of a user.
fn is_harmless_kind(place: Place<'_>, value: &str) -> bool {
    let code = place.code;
    if is_literal(value) {
        return true;
    }
    let numbers: &[&str] = if place.is_python() {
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
        }) && !is_made_here(code, name.split('.').next().unwrap_or(name))
    }) || [".toISOString()", ".isoformat()"]
        .iter()
        .any(|end| value.strip_suffix(end).is_some_and(is_one_term))
}

/// Whether `value` in Python code is written in the file: a literal, a number that the code made, a
/// list of marks such as `", ".join(["%s"] * len(ids))`, or a name that the file sets once, to one
/// of these. Stricter than [`of`]: nothing is held for it, so no check on the way counts.
pub(super) fn is_fixed(place: Place<'_>, idx: usize, value: &str) -> bool {
    is_fixed_within(place, idx, value, 2)
}

fn is_fixed_within(place: Place<'_>, idx: usize, value: &str, steps: usize) -> bool {
    ways(value).iter().all(|way| {
        let parts = place.operands(way);
        if parts.len() != 1 || parts[0].0 != *way {
            return !way.is_empty()
                && parts
                    .iter()
                    .all(|(part, _)| is_fixed_within(place, idx, part, steps));
        }
        let is_length = way
            .strip_prefix("len")
            .is_some_and(|rest| closing_bracket(rest) == Some(rest.len().saturating_sub(1)))
            && !is_made_here(place.code, "len");
        if is_length || is_harmless_kind(place, way) || repeats_a_literal(way) {
            return true;
        }
        if steps == 0 || !way.chars().all(is_name) {
            return false;
        }
        // The name must be the one this line sees, and no parameter of the same name.
        if !matches!(binding_above(place.code, idx, way), Binding::Set(..)) {
            return false;
        }
        only_binding(place.code, way).is_some_and(|(at, bound)| {
            sets_the_name(&place.code[at], way) && is_fixed_within(place, at, &bound, steps - 1)
        })
    })
}

/// Whether `line` gives `name` its whole value: `team.name = "a"` sets a part of a value that comes
/// from elsewhere.
fn sets_the_name(line: &str, name: &str) -> bool {
    let left = line.split(['=', ':']).next().unwrap_or_default();
    left.trim() == name
}

/// `",".join("?" for _ in ids)` and `", ".join(["%s"] * len(ids))`: only written text, repeated.
fn repeats_a_literal(value: &str) -> bool {
    let Some(at) = top_level(value)
        .into_iter()
        .map(|(at, _)| at)
        .find(|at| value[*at..].starts_with(".join("))
    else {
        return false;
    };
    let open = at + ".join".len();
    if !is_literal(&value[..at]) || closing_bracket(&value[open..]) != Some(value.len() - open - 1)
    {
        return false;
    }
    let list = without_outer_brackets(&value[open..]);
    let whole = list
        .strip_prefix('[')
        .filter(|_| closing_bracket(list) == Some(list.len() - 1))
        .map_or(list, |inner| &inner[..inner.len() - 1]);
    // `["%s"] * n`: the literal alone in the brackets.
    let first = match whole.strip_prefix('[') {
        Some(inner) => closing_bracket(whole).map(|end| (&inner[..end - 1], &whole[end + 1..])),
        None => string_end(whole, false).map(|end| (&whole[..end], &whole[end..])),
    };
    first.is_some_and(|(literal, rest)| {
        let rest = rest.trim_start();
        literal.starts_with(['"', '\''])
            && is_literal(literal)
            && (rest.starts_with('*') || rest.starts_with("for "))
            && !rest.contains('+')
    })
}

/// Whether the file gives the name of a built-in function a meaning of its own.
fn is_made_here(code: &[String], name: &str) -> bool {
    !all_bindings(code, name).is_empty()
        || code.iter().any(|line| {
            let line = line.trim_start();
            has_word(line, name)
                && (line.starts_with("import ")
                    || line.starts_with("from ")
                    || line.contains(&format!("function {name}"))
                    || line.contains(&format!("def {name}")))
        })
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
    let Some(owner) = plain
        .strip_suffix(".id")
        .or_else(|| plain.strip_suffix(".sub"))
    else {
        return false;
    };
    is_part_of_the_session(code, idx, owner, 2)
}

/// Whether `value` is `user`, `data.user` and the like, set only by a verified read of the session.
fn is_part_of_the_session(code: &[String], idx: usize, value: &str, steps: usize) -> bool {
    let value = value.replace(['?', '!'], "");
    let (root, path) = value.split_once('.').unwrap_or((&value, ""));
    let is_the_session = |(line, bound): &(usize, String)| {
        let left = code[*line].split('=').next().unwrap_or_default();
        (!left.contains('{') || has_only_session_steps(left))
            && (reads_the_session(bound)
                || (steps > 0 && is_part_of_the_session(code, *line, bound, steps - 1)))
    };
    let Binding::Set(at, bound) = binding_above(code, idx, root) else {
        return false;
    };
    let bindings = if is_constant_at(code, at, idx, root) {
        vec![(at, bound)]
    } else {
        all_bindings(code, root)
    };
    value.chars().all(|c| is_name(c) || c == '.')
        && has_only_session_steps(path)
        && bindings.iter().all(is_the_session)
        && !code
            .iter()
            .any(|line| line.contains(&format!("assign({root}")))
}

/// Whether every name in `text` is a known step from the session to its user.
fn has_only_session_steps(text: &str) -> bool {
    text.split(|c| !is_name(c))
        .all(|word| SESSION_STEPS.contains(&word) || word.ends_with("Error"))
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
            is_path(&read[..at]) && tail.is_some_and(|t| is_path(t) && has_only_session_steps(t))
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

/// Whether the filter escape of an LDAP package makes the value: the file imports its name from
/// a package whose name says LDAP. An escape for another place (a DN) keeps the brackets.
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
    let lower = name.to_lowercase();
    is_whole
        && name.chars().all(|c| is_name(c) || c == '.')
        && lower.contains("escape")
        && lower.contains("filter")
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
