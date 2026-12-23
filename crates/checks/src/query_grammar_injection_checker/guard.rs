//! Whether a value was checked on every way to the line that uses it. What the check allows is not
//! judged, so a checked value is open and never correct.

use super::scope::{indent_of, is_name};

/// How many lines above the use a check is looked for.
const LINES_ABOVE: usize = 60;

/// Methods of a list or a pattern that answer whether it holds a value.
const LIST_CHECKS: &[&str] = &["test", "includes", "has", "match", "matches", "fullmatch"];

/// Parts of the name of a function that checks what kind of text a value is.
const KIND_CHECKS: &[&str] = &[
    "uuid", "valid", "allowed", "numeric", "number", "integer", "digit", "alnum", "known",
];

/// Whether a line in `from..idx` checks `name` and lets only what passed go on to line `idx`: it
/// leaves when the check fails, or line `idx` stands in the block of the check that holds.
pub(super) fn is_checked(code: &[String], from: usize, idx: usize, name: &str) -> bool {
    let from = from.max(idx.saturating_sub(LINES_ABOVE));
    (from..idx).any(|at| {
        let own = indent_of(&code[at]);
        let between = || {
            code[at + 1..=idx]
                .iter()
                .filter(|line| !line.trim().is_empty())
        };
        if between().any(|line| indent_of(line) < own) {
            return false;
        }
        let line = code[at].trim();
        if is_assertion(line, name) {
            return true;
        }
        let Some(condition) = condition_of(line) else {
            return false;
        };
        match checks(condition, name) {
            Some(false) => leaves(code, at, condition),
            Some(true) => between().all(|line| indent_of(line) > own),
            None => false,
        }
    }) || condition_of(code[idx].trim())
        .is_some_and(|condition| checks(condition, name) == Some(true))
}

/// What stands between the brackets of an `if`, or before the colon in Python.
fn condition_of(line: &str) -> Option<&str> {
    let rest = line
        .strip_prefix("if ")
        .or_else(|| line.strip_prefix("if("))
        .or_else(|| line.strip_prefix("elif "))
        .or_else(|| line.strip_prefix("} else if "))?;
    if rest.trim_start().starts_with('(') {
        let start = line.find('(')?;
        let end = super::text::closing_bracket(&line[start..])?;
        return Some(&line[start + 1..start + end]);
    }
    if line.starts_with("if(") {
        let end = super::text::closing_bracket(&line[2..])?;
        return Some(&line[3..2 + end]);
    }
    rest.rsplit_once(':').map(|(condition, _)| condition)
}

/// Whether `condition` is a check of `name` alone: `Some(true)` when it holds for a value that
/// passed, `Some(false)` when it holds for one that failed.
pub(super) fn checks(condition: &str, name: &str) -> Option<bool> {
    let condition = condition.trim();
    if ["&&", "||", " and ", " or ", "?"]
        .iter()
        .any(|w| condition.contains(w))
    {
        return None;
    }
    if let Some(list) = condition.strip_prefix(name) {
        let list = list.trim_start();
        return if list.starts_with("in ") {
            Some(true)
        } else if list.starts_with("not in ") {
            Some(false)
        } else {
            None
        };
    }
    let (call, fails) = match condition
        .strip_prefix('!')
        .or_else(|| condition.strip_prefix("not "))
    {
        Some(call) => (call, true),
        None => (condition, false),
    };
    let open = call.rfind('(')?;
    let argument = call[open + 1..].strip_suffix(')')?;
    let argument = argument.split(',').next().unwrap_or(argument).trim();
    if argument != name {
        return None;
    }
    let function: String = call[..open]
        .chars()
        .rev()
        .take_while(|c| is_name(*c))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let lower = function.to_lowercase();
    if function == "isNaN" {
        return Some(fails);
    }
    let is_check = LIST_CHECKS.contains(&function.as_str())
        || KIND_CHECKS.iter().any(|part| lower.contains(part));
    is_check.then_some(!fails)
}

/// `assertUuid(id);` or `Id.parse(id);`, which throw for a value that fails.
fn is_assertion(line: &str, name: &str) -> bool {
    let line = line.trim_end_matches(';');
    let takes_it = line.ends_with(&format!("({name})"));
    takes_it
        && !line.contains('=')
        && (line.starts_with("assert")
            || (line.ends_with(&format!(".parse({name})")) && !line.starts_with("JSON.")))
}

/// Whether the block of the `if` in line `at` leaves the function or the loop.
fn leaves(code: &[String], at: usize, condition: &str) -> bool {
    let is_exit = |text: &str| {
        let text = text.trim_start_matches([' ', '{', ')', ':']);
        ["return", "throw", "raise", "abort(", "continue", "break"]
            .iter()
            .any(|word| text.starts_with(word))
    };
    let same_line = code[at]
        .split_once(condition)
        .is_some_and(|(_, rest)| rest.split(';').any(is_exit));
    let own = indent_of(&code[at]);
    same_line
        || code[at + 1..]
            .iter()
            .take_while(|line| line.trim().is_empty() || indent_of(line) > own)
            .any(|line| indent_of(line) > own && is_exit(line))
}
