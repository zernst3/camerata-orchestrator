//! Names in a plpgsql body that can only hold text nobody outside chose: a value that was compared
//! with a fixed list, and what PostgreSQL itself supplies. `SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1`
//! calls both correct in a query string.
//!
//! A comparison counts only when no other value gets past it:
//!
//! - It stands directly in the body, not in a branch, a loop or an inner block, whose handler could
//!   swallow the exception.
//! - One side of an `OR` at the most: with an `AND` other values pass.
//! - It leaves the function (`RAISE EXCEPTION`, `RETURN`) or sets a fixed value. `RAISE NOTICE`,
//!   `RETURN NEXT` and `RETURN QUERY` go on.
//! - No `EXECUTE` comes before it, none stands in a handler, and the name is not set again.

use std::collections::{BTreeMap, BTreeSet};

use super::query_text::{
    assignment_sign, assignments, closing, is_literal, is_name, is_text, split_top_level, unwrap,
    walk, whole_call, Assignments, Value,
};

/// Why a name holds only such text, for a finding's text.
pub(super) type Reason = &'static str;

const LISTED: Reason = "the value was compared with a fixed list before";
const SUPPLIED: Reason = "PostgreSQL supplies that name";

/// What the special variables of a trigger hold that names a table, an operation or a time.
const TRIGGER_VARIABLES: &[&str] = &[
    "tg_table_name",
    "tg_table_schema",
    "tg_relname",
    "tg_name",
    "tg_op",
    "tg_when",
    "tg_level",
    "tg_event",
    "tg_tag",
];

/// The functions that tell an event trigger what happened, and the columns that PostgreSQL has
/// already quoted or that are one of its own words.
const EVENT_FUNCTIONS: &[&str] = &[
    "pg_event_trigger_ddl_commands()",
    "pg_event_trigger_dropped_objects()",
];
const EVENT_COLUMNS: &[&str] = &["object_identity", "object_type", "command_tag"];

/// Words that open a block which an `END` closes.
const BLOCKS: &[&str] = &["begin", "if", "loop", "case"];

/// Functions of a value that leave no other text than the list when their result is in it.
const SAME_TEXT: &[&str] = &["lower", "upper"];

/// All of them, as they are written in the body. `params` are the function's own, `declared` its
/// local variables: a name with a meaning of its own is supplied by nobody.
pub(super) fn fixed_names(
    body: &str,
    all: &Assignments,
    params: &[String],
    declared: impl Fn(&str) -> bool,
) -> BTreeMap<String, Reason> {
    let taken = |name: &str| declared(name) || params.iter().any(|p| p == name);
    let own = TRIGGER_VARIABLES.iter().filter(|name| !taken(name));
    let mut names: BTreeMap<String, Reason> =
        own.map(|name| ((*name).to_string(), SUPPLIED)).collect();
    for (name, values) in all {
        let events = |v: &Value| matches!(v, Value::FilledBy(query) if reads_events(query));
        if values.iter().all(events) {
            let columns = EVENT_COLUMNS.iter();
            names.extend(columns.map(|column| (format!("{name}.{column}"), SUPPLIED)));
        }
    }
    let listed = listed_names(body, all, params).into_iter();
    names.extend(listed.map(|name| (name, LISTED)));
    names
}

/// `select * from pg_event_trigger_ddl_commands()`, with plain column names at the most: an
/// expression could carry one of the names above.
fn reads_events(query: &str) -> bool {
    let query = query.to_lowercase();
    let mut from = None;
    walk(&query, |at, depth, word| {
        if depth == 0 && word == "from" {
            from = Some(at);
        }
        from.is_none()
    });
    let Some(from) = from else { return false };
    let Some(columns) = query[..from].trim().strip_prefix("select ") else {
        return false;
    };
    let plain = split_top_level(columns, ",")
        .iter()
        .all(|column| *column == "*" || is_name(column));
    let source = query[from + "from".len()..].trim();
    let source = source.strip_prefix("pg_catalog.").unwrap_or(source);
    plain && EVENT_FUNCTIONS.contains(&source)
}

/// The names that only hold a value of a fixed list from the first `EXECUTE` on.
fn listed_names(body: &str, all: &Assignments, params: &[String]) -> BTreeSet<String> {
    let words = words(body);
    let handler = (1..words.len())
        .find(|&i| words[i].1 == "when" && words[i - 1].1 == "exception")
        .unwrap_or(words.len());
    let mut found = BTreeSet::new();
    if words[handler..].iter().any(|(_, word)| word == "execute") {
        return found;
    }
    let mut depth = 0;
    for i in 0..words.len() {
        let word = words[i].1.as_str();
        if word == "execute" {
            break;
        }
        let closes = i > 0 && words[i - 1].1 == "end";
        if word == "end" {
            depth -= 1;
        } else if BLOCKS.contains(&word) && !closes {
            if word == "if" && depth == 1 {
                let statement = split_top_level(&body[words[i].0..], ";")[0];
                let after = &body[words[i].0 + statement.len()..];
                found.extend(
                    kept_by(statement, all).into_iter().filter(|name| {
                        set_once_before(name, all, params) && !set_after(name, after)
                    }),
                );
            }
            depth += 1;
        }
    }
    found
}

/// Whether the body asks whether `name` is in a fixed list and uses it in that branch. A reader has
/// to see whether that is the only use.
pub(super) fn may_be_listed(body: &str, name: &str, all: &Assignments) -> bool {
    let words = words(body);
    (1..words.len()).any(|i| {
        let (at, word) = &words[i];
        let after = &body[at + word.len()..];
        let open = after.len() - after.trim_start().len();
        let Some(close) = closing(after, open) else {
            return false;
        };
        let list = &after[open..=close];
        let asks = words[i - 1].1 == name
            && match word.as_str() {
                "in" => is_fixed_list(list),
                "any" => is_fixed_array(list, all),
                _ => false,
            };
        let rest: Vec<&str> = words[i..]
            .iter()
            .filter(|(start, _)| *start > at + word.len() + close)
            .map(|(_, w)| w.as_str())
            .collect();
        let used = rest
            .iter()
            .find(|w| ["execute", "end", "else", "elsif"].contains(w));
        asks && rest.first() == Some(&"then")
            && (rest.get(1) == Some(&name) || used == Some(&"execute"))
    })
}

/// The names whose other values do not get past `if ... then ...`, a statement without its `;`.
fn kept_by(statement: &str, all: &Assignments) -> Vec<String> {
    let mut then = None;
    walk(statement, |at, depth, word| {
        if depth == 0 && word.eq_ignore_ascii_case("then") {
            then = Some(at);
        }
        then.is_none()
    });
    let Some(then) = then else { return Vec::new() };
    let action = &statement[then + "then".len()..];
    let next: Vec<String> = words(action).into_iter().map(|(_, w)| w).collect();
    let second = next.get(1).map_or("", String::as_str);
    let leaves = match next.first().map(String::as_str) {
        Some("raise") => !["notice", "warning", "info", "log", "debug"].contains(&second),
        Some("return") => !["next", "query"].contains(&second),
        _ => false,
    };
    let sets = assignment_sign(action)
        .filter(|(_, value)| is_text(&action[*value..]))
        .map(|(sign, _)| action[..sign].trim().to_lowercase());
    alternatives(&statement["if".len()..then])
        .into_iter()
        .filter_map(|part| other_than_listed(part, all))
        .filter(|name| leaves || sets.as_ref() == Some(name))
        .collect()
}

/// The sides of the `OR`s of a condition.
fn alternatives(condition: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    walk(condition, |at, depth, word| {
        if depth == 0 && word.eq_ignore_ascii_case("or") {
            parts.push(condition[start..at].trim());
            start = at + word.len();
        }
        true
    });
    parts.push(condition[start..].trim());
    parts
}

/// The name in `p not in ('a', 'b')`, `not (p in (...))`, `p <> all (array[...])` and
/// `not p = any (array[...])`, when that is all of `condition`.
fn other_than_listed(condition: &str, all: &Assignments) -> Option<String> {
    let condition = unwrap(condition);
    let negated = condition
        .get(..3)
        .filter(|start| start.eq_ignore_ascii_case("not"))
        .map(|_| &condition[3..])
        .filter(|rest| rest.starts_with(|c: char| c.is_whitespace() || c == '('))
        .map(unwrap);
    let text = negated.unwrap_or(condition);
    let mut operator = None;
    walk(text, |at, depth, word| {
        let word = word.to_lowercase();
        if depth == 0 && ["in", "any", "all"].contains(&word.as_str()) {
            operator = Some((at, word));
        }
        operator.is_none()
    });
    let (at, word) = operator?;
    let (left, list) = (text[..at].trim(), text[at + word.len()..].trim());
    if closing(list, 0) != Some(list.len().checked_sub(1)?) {
        return None;
    }
    let left = left.to_lowercase();
    let before = |end: &str| left.strip_suffix(end);
    let value = match (word.as_str(), negated.is_some()) {
        ("in", false) => before("not").filter(|_| is_fixed_list(list)),
        ("in", true) => Some(left.as_str()).filter(|_| is_fixed_list(list)),
        ("all", false) => before("<>")
            .or_else(|| before("!="))
            .filter(|_| is_fixed_array(list, all)),
        ("any", true) => before("=").filter(|_| is_fixed_array(list, all)),
        _ => None,
    }?;
    let value = unwrap(value);
    let name = whole_call(value)
        .filter(|(function, _)| SAME_TEXT.contains(function))
        .map_or(value, |(_, inner)| unwrap(inner));
    is_name(name).then(|| name.to_string())
}

/// `('a', 'b')`.
fn is_fixed_list(list: &str) -> bool {
    let inner = &list[1..list.len() - 1];
    split_top_level(inner, ",").iter().all(|item| is_text(item))
}

/// `(array['a', 'b'])`, `('{a,b}')` or a variable that is set to one of them once.
fn is_fixed_array(list: &str, all: &Assignments) -> bool {
    let fixed = |text: &str| {
        let text = text.trim();
        let text = unwrap(text.strip_suffix("::text[]").unwrap_or(text));
        let items = text
            .get(..5)
            .filter(|start| start.eq_ignore_ascii_case("array"))
            .and_then(|_| text[5..].trim().strip_prefix('[')?.strip_suffix(']'));
        is_text(text)
            || items.is_some_and(|items| split_top_level(items, ",").iter().all(|i| is_text(i)))
    };
    let inner = unwrap(list);
    fixed(inner)
        || match all.get(&inner.to_lowercase()).map(Vec::as_slice) {
            Some([Value::Is(value)]) => fixed(value),
            _ => false,
        }
}

/// Whether `name` holds one value until the comparison: another variable may have been built from
/// an earlier one. A parameter may be written in small letters first.
fn set_once_before(name: &str, all: &Assignments, params: &[String]) -> bool {
    let set: Vec<&Value> = all
        .get(name)
        .into_iter()
        .flatten()
        .filter(|v| !matches!(v, Value::Is(value) if is_literal(value)))
        .collect();
    if !params.iter().any(|p| p == name) {
        return set.len() == 1;
    }
    set.iter().all(|v| {
        matches!(v, Value::Is(value) if whole_call(value).is_some_and(|(function, inner)| {
            SAME_TEXT.contains(&function.to_lowercase().as_str())
                && inner.trim().eq_ignore_ascii_case(name)
        }))
    })
}

/// Whether `rest` sets `name` to something that is no fixed text.
fn set_after(name: &str, rest: &str) -> bool {
    let (later, _) = assignments(rest);
    later.get(name).is_some_and(|values| {
        !values
            .iter()
            .all(|v| matches!(v, Value::Is(value) if is_literal(value)))
    })
}

/// Every word outside quotes in lower case, with where it stands.
fn words(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    walk(text, |at, _, word| {
        found.push((at, word.to_lowercase()));
        true
    });
    found
}
