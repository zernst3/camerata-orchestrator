//! The checks and replacements that keep special characters out of a filter string. Only a few
//! whole shapes count, each read to its end: a pattern that allows letters, digits, `_` and `-`
//! from the start to the end of the text, a list of constants written in the file, and a
//! replacement that takes out everything else. Anything else counts as no check.

use super::scope::{has_word, indent_of, is_name, only_binding, stand_in_one_block};
use super::text::{closing_bracket, is_literal, split_top_level};

/// Whether a line in `from..idx` stops every `name` that could change a filter.
pub(super) fn is_checked(code: &[String], from: usize, idx: usize, name: &str) -> bool {
    (from..idx).any(|at| stops_the_rest(code, at, name) && stand_in_one_block(code, at, idx))
}

/// `if (!<check of name>) return`, on one line or with the exit on the block's own level.
fn stops_the_rest(code: &[String], at: usize, name: &str) -> bool {
    let line = code[at].trim();
    let Some(rest) = line.strip_prefix("if") else {
        return false;
    };
    let rest = rest.trim_start();
    let (condition, after) = if rest.starts_with('(') {
        let Some(end) = closing_bracket(rest) else {
            return false;
        };
        (&rest[1..end], &rest[end + 1..])
    } else if let Some(condition) = rest.strip_suffix(':') {
        (condition, "")
    } else {
        return false;
    };
    if !fails_for_the_rest(code, condition.trim(), name) {
        return false;
    }
    let after = after.trim_start().trim_start_matches('{');
    if !after.trim().is_empty() {
        return is_exit(after);
    }
    let body: Vec<&String> = code[at + 1..]
        .iter()
        .filter(|line| !line.trim().is_empty())
        .take_while(|line| indent_of(line) > indent_of(&code[at]))
        .collect();
    body.iter()
        .any(|line| indent_of(line) == indent_of(body[0]) && is_exit(line))
}

fn is_exit(text: &str) -> bool {
    ["return", "throw", "raise", "continue"].iter().any(|word| {
        text.trim_start()
            .strip_prefix(word)
            .is_some_and(|rest| !rest.starts_with(is_name))
    })
}

/// Whether `condition` holds for every `name` that a safe pattern or a fixed list does not allow.
fn fails_for_the_rest(code: &[String], condition: &str, name: &str) -> bool {
    if let Some(list) = condition
        .strip_prefix(name)
        .and_then(|rest| rest.strip_prefix(" not in "))
    {
        return is_fixed_list(code, list.trim());
    }
    if let Some(call) = condition.strip_prefix("not re.fullmatch(r") {
        let pattern = call.strip_suffix(&format!(", {name})"));
        return pattern
            .and_then(unquoted)
            .is_some_and(allows_only_safe_characters);
    }
    let Some(call) = condition.strip_prefix('!') else {
        return false;
    };
    let before = |method: &str| call.strip_suffix(&format!(".{method}({name})"));
    if let Some(pattern) = before("test") {
        let pattern = if pattern.starts_with('/') {
            Some(pattern.to_string())
        } else {
            only_binding(code, pattern).map(|(_, bound)| bound)
        };
        return pattern.is_some_and(|p| is_safe_pattern(&p));
    }
    before("includes")
        .or_else(|| before("has"))
        .is_some_and(|list| is_fixed_list(code, list))
}

/// `/^[a-z0-9_-]+$/`: every character of the text is one of the safe ones.
fn is_safe_pattern(pattern: &str) -> bool {
    let inner = pattern
        .strip_prefix("/^")
        .and_then(|p| p.strip_suffix("$/").or_else(|| p.strip_suffix("$/i")));
    inner.is_some_and(allows_only_safe_characters)
}

/// Whether a text that `pattern` describes from start to end holds letters, digits, `_` and `-`
/// only. A pattern with two ways (`|`) or anything else that is not known here does not.
fn allows_only_safe_characters(pattern: &str) -> bool {
    let mut rest = pattern;
    while let Some(c) = rest.chars().next() {
        let end = match c {
            '[' => rest
                .find(']')
                .filter(|end| is_safe_class(&rest[1..*end]))
                .map(|end| end + 1),
            '{' => rest
                .find('}')
                .filter(|end| is_a_count(&rest[1..*end]))
                .map(|end| end + 1),
            '\\' => ["\\d", "\\w", "\\-"]
                .iter()
                .any(|known| rest.starts_with(known))
                .then_some(2),
            '(' if rest.starts_with("(?:") => Some(3),
            '(' | ')' | '+' | '*' | '?' | '-' | '_' => Some(1),
            _ => c.is_ascii_alphanumeric().then_some(1),
        };
        let Some(end) = end else {
            return false;
        };
        rest = &rest[end..];
    }
    !pattern.is_empty()
}

/// `3`, `1,` or `1,40`.
fn is_a_count(text: &str) -> bool {
    let mut digits = text
        .splitn(2, ',')
        .map(|n| n.trim_matches(char::is_numeric));
    text.starts_with(|c: char| c.is_ascii_digit()) && digits.all(str::is_empty)
}

/// The inside of `[...]`: known ranges and single safe characters. Another range (`A-z`, ` -~`)
/// may hold a quote or a bracket.
fn is_safe_class(class: &str) -> bool {
    let mut singles = class.to_string();
    for known in [
        "a-z", "A-Z", "0-9", "a-f", "A-F", "1-5", "1-8", "\\w", "\\d", "\\-",
    ] {
        singles = singles.replacen(known, "", 1);
    }
    let singles = singles.strip_prefix('-').unwrap_or(&singles);
    let singles = singles.strip_suffix('-').unwrap_or(singles);
    !class.is_empty()
        && singles
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Whether `name` is a list of constants that the file sets once and only looks things up in.
fn is_fixed_list(code: &[String], name: &str) -> bool {
    let Some((at, bound)) = only_binding(code, name) else {
        return false;
    };
    let list = bound
        .strip_prefix("new Set(")
        .and_then(|set| set.strip_suffix(')'))
        .unwrap_or(&bound);
    let list = list.strip_suffix(" as const").unwrap_or(list);
    let opens = list.starts_with(['[', '(', '{']) && closing_bracket(list) == Some(list.len() - 1);
    opens
        && split_top_level(&list[1..list.len() - 1], ',')
            .iter()
            .all(|item| item.is_empty() || is_literal(item))
        && code
            .iter()
            .enumerate()
            .filter(|(line, text)| *line != at && has_word(text, name))
            .all(|(_, line)| only_looks_up(line, name))
}

fn only_looks_up(line: &str, name: &str) -> bool {
    line.match_indices(name).all(|(at, _)| {
        let after = &line[at + name.len()..];
        after.starts_with(".includes(")
            || after.starts_with(".has(")
            || line[..at].ends_with(" in ")
            || line[..at].ends_with("typeof ")
    })
}

/// `x.replace(/[^a-z0-9]/g, '')` or `re.sub(r'[^a-z0-9]', '', x)`, with nothing after it.
pub(super) fn is_cleaned(value: &str) -> bool {
    let class = if let Some(call) = value.strip_prefix("re.sub(r") {
        let whole = closing_bracket(&value[6..]) == Some(value.len() - 7);
        let parts = split_top_level(call.strip_suffix(')').unwrap_or(call), ',');
        (whole && parts.len() == 3 && is_empty_text(&parts[1]))
            .then(|| parts[0].clone())
            .and_then(|pattern| unquoted(&pattern).map(str::to_string))
    } else {
        value.rfind(".replace(/").and_then(|at| {
            let call = value[at + ".replace(/".len()..].strip_suffix(')')?;
            let (rest, to) = call.rsplit_once(',')?;
            let pattern = rest
                .strip_suffix("/g")
                .or_else(|| rest.strip_suffix("/gi"))?;
            is_empty_text(to.trim()).then(|| pattern.to_string())
        })
    };
    class
        .as_deref()
        .and_then(|class| class.strip_prefix("[^")?.strip_suffix(']'))
        .is_some_and(is_safe_class)
}

fn is_empty_text(text: &str) -> bool {
    matches!(text, "''" | "\"\"")
}

fn unquoted(text: &str) -> Option<&str> {
    ['\'', '"']
        .iter()
        .find_map(|q| text.strip_prefix(*q)?.strip_suffix(*q))
}
