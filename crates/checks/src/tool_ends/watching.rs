//! Code out of sight that every tool call passes on its way: it counts, saves or shows the call.
//!
//! Such code gets the call as it is. It is no reason to doubt what the tool itself reads.

use super::compare::words;

/// What code does with what it is given, by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Does {
    /// It writes it down.
    Keeps,
    /// It may give the arguments other keys: `normalize(args)`.
    Changes,
    /// The name says nothing.
    NotSaid,
}

/// First words of what writes something down.
const KEEPS: &[&str] = &[
    "log",
    "save",
    "record",
    "store",
    "persist",
    "track",
    "trace",
    "audit",
    "insert",
    "capture",
    "increment",
    "incr",
    "count",
    "print",
    "show",
    "display",
    "render",
    "remember",
    "observe",
];

/// First words of what adds to something, which may be a list of calls that still have to run.
const ADDS: &[&str] = &["push", "append", "add", "write", "unshift"];

/// Last words of the names of what is only looked at later.
const NOTES: &[&str] = &[
    "log",
    "logs",
    "logger",
    "history",
    "messages",
    "transcript",
    "trace",
    "traces",
    "events",
    "audit",
    "metrics",
    "stats",
    "records",
    "steps",
];

const CHANGES: &[&str] = &[
    "validate",
    "normalize",
    "normalise",
    "clean",
    "coerce",
    "fix",
    "repair",
    "fill",
    "set",
    "apply",
    "inject",
    "merge",
    "update",
    "patch",
    "prepare",
    "parse",
    "convert",
    "transform",
    "resolve",
    "enrich",
    "strip",
    "sanitize",
    "sanitise",
    "delete",
    "remove",
    "rename",
    "map",
    "migrate",
    "expand",
    "default",
    "defaults",
    "assign",
    "ensure",
    "process",
    "extend",
];

/// First words of what is asked whether something may happen: `approve(name, args)`.
const ASKS: &[&str] = &[
    "approve",
    "approved",
    "ask",
    "confirm",
    "confirmed",
    "consent",
    "authorize",
    "authorise",
    "permit",
    "permitted",
    "allow",
    "allowed",
    "allows",
    "needs",
    "requires",
    "should",
    "must",
    "may",
    "can",
    "is",
    "has",
];

/// What somebody is asked for: `requestApproval`, `get_permission`.
const ASKED: &[&str] = &["approval", "permission", "consent", "confirmation"];

/// Whether the code called as `callee` says, by its name, whether something may happen.
pub(super) fn asks_leave(callee: &str) -> bool {
    let is_part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
    let words = words(callee.rsplit(|c| !is_part(c)).next().unwrap_or_default());
    let is_in = |word: Option<&String>, list: &[&str]| {
        word.is_some_and(|word| list.contains(&word.as_str()))
    };
    is_in(words.first(), ASKS) || is_in(words.last(), ASKED)
}

/// What the code that is called as `callee` does. Each call of a chain counts:
/// `db.insert(calls).values`.
pub(super) fn does(callee: &str) -> Does {
    let mut found = Does::NotSaid;
    let mut before = String::new();
    let is_part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
    let mut rest = callee;
    while !rest.is_empty() {
        let end = rest.find(|c| !is_part(c)).unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);
        // Only what is called does something: `store.run` runs.
        if !word.is_empty() && (after.is_empty() || after.starts_with('(')) {
            let first = words(word).into_iter().next().unwrap_or_default();
            let first = first.as_str();
            if CHANGES.contains(&first) {
                return Does::Changes;
            }
            let noted = words(&before).pop();
            let is_noted = noted.is_some_and(|word| NOTES.contains(&word.as_str()));
            if KEEPS.contains(&first) || (ADDS.contains(&first) && is_noted) {
                found = Does::Keeps;
            }
        }
        if !word.is_empty() {
            before = word.to_string();
        }
        rest = after.trim_start_matches(|c| !is_part(c));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_says_whether_leave_is_asked() {
        for (callee, expected) in [
            ("approve", true),
            ("ctx.requestApproval", true),
            ("self.ask_user", true),
            ("is_allowed", true),
            ("approval.run", false),
            ("runTool", false),
        ] {
            assert_eq!(asks_leave(callee), expected, "{callee}");
        }
    }

    #[test]
    fn the_name_says_what_code_does() {
        for (callee, expected) in [
            ("saveCall", Does::Keeps),
            ("db.insert(calls).values", Does::Keeps),
            ("self.recorder.record_tool_call", Does::Keeps),
            ("session.log.push", Does::Keeps),
            ("history.append", Does::Keeps),
            ("queue.push", Does::NotSaid),
            ("store.run", Does::NotSaid),
            ("logger.wrap", Does::NotSaid),
            ("runTool", Does::NotSaid),
            ("normalizeArgs", Does::Changes),
            ("log.normalize", Does::Changes),
        ] {
            assert_eq!(does(callee), expected, "{callee}");
        }
    }
}
