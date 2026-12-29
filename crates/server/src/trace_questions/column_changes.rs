//! The statements that may take back what a column says: another type for it, the column or its
//! table dropped, renamed or made again. Which one counts in the end is for the agent to read.

use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::answers::Quoted;
use super::judge::Judge;
use super::others::plain;
use super::source::{words, Source};
use super::suppliers::runs;
use crate::two_ends::out_of_room;

/// A statement that may change the column. `path` is the one in the agent's room.
pub(super) struct Change {
    pub path: String,
    pub line: usize,
}

/// What a statement may do to a column of the table it names. `{of}` is a name in it.
const LOOKS: &[(What, &str)] = &[
    (
        What::Column,
        r"\balter\s+(?:column\s+)?(?:if\s+exists\s+)?(\w+)",
    ),
    (What::Column, r"\bmodify\s+(?:column\s+)?(\w+)"),
    (What::Column, r"\bchange\s+(?:column\s+)?(\w+)"),
    (
        What::Column,
        r"\bdrop\s+(?:column\s+)?(?:if\s+exists\s+)?(\w+)",
    ),
    (What::Column, r"\brename\s+(?:column\s+)?(\w+)\s+to\b"),
    (What::Column, r"\brename\s+(?:column\s+)?\w+\s+to\s+(\w+)"),
    (What::Constraint, r"\bdrop\s+constraint\b"),
    (What::Constraint, r"\bdrop\s+check\b"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    /// The look has the name of a column, and only that one is changed.
    Column,
    Constraint,
}

fn looks() -> &'static [(What, Regex)] {
    static ALL: OnceLock<Vec<(What, Regex)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let all = LOOKS.iter();
        all.filter_map(|(what, look)| Some((*what, Regex::new(&format!("(?i){look}")).ok()?)))
            .collect()
    })
}

/// The statements that name a whole table: what is done, and the name.
fn tables() -> Option<&'static Regex> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?i)\b(?P<what>create|alter|drop)\s+(?:(?:global|local|temp|temporary|unlogged|foreign)\s+)*table\s+(?:if\s+(?:not\s+)?exists\s+)?(?:only\s+)?(?P<name>\w+(?:\s*\.\s*\w+)*(?:\s*,\s*\w+(?:\s*\.\s*\w+)*)*)";
    FIND.get_or_init(|| Regex::new(look).ok()).as_ref()
}

fn renames() -> Option<&'static Regex> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    FIND.get_or_init(|| Regex::new(r"(?i)\brename\s+to\s+(\w+(?:\s*\.\s*\w+)*)").ok())
        .as_ref()
}

/// The code of a file of SQL with nothing in the place of its texts and of the signs around a name.
/// Every byte stays where it was.
fn without_texts(code: &str) -> String {
    let mut is_text = false;
    code.chars()
        .map(|c| match c {
            '\'' => {
                is_text = !is_text;
                ' '
            }
            '\n' => '\n',
            c if is_text && c.is_ascii() => ' ',
            '"' | '`' | '[' | ']' => ' ',
            c => c,
        })
        .collect()
}

/// The statements of a text, by their bytes.
fn statements(text: &str) -> Vec<Range<usize>> {
    let mut from = 0;
    let mut found = Vec::new();
    for (at, _) in text.match_indices(';') {
        found.push(from..at);
        from = at + 1;
    }
    found.push(from..text.len());
    found
}

/// The statements that may loosen the column quoted at `at`.
pub(super) fn changes(judge: &Judge<'_>, table: &str, column: &str, at: &Quoted) -> Vec<Change> {
    let own = out_of_room(judge.code, &at.path);
    let there = judge.stands(at).map(|(_, there)| there);
    let is_table = |name: &str| {
        let last = |name: &str| plain(name.trim().rsplit('.').next().unwrap_or(name).trim());
        name.split(',').any(|one| last(one) == last(table))
    };
    let mut found = Vec::new();
    for repo in judge.code {
        for (path, text) in &repo.files {
            let is_own = own.is_some_and(|(of, own)| of.repo == repo.repo && own == path);
            let mut add = |line: usize| {
                found.push(Change {
                    path: repo.in_room(path),
                    line,
                });
            };
            if !path.ends_with(".sql") {
                let has = |line: &str| words(line).any(&is_table);
                let changes = || words(text).any(|w| plain(w) == column) && says_a_change(text);
                if !is_own && runs(path) && (is_migration(path) || changes()) {
                    if let Some(line) = text.lines().position(has) {
                        add(line + 1);
                    }
                }
                continue;
            }
            let source = Source::of(path, text);
            let sql = without_texts(&source.code);
            for range in statements(&sql) {
                let holds_the_quote = is_own
                    && there
                        .as_ref()
                        .is_some_and(|there| range.contains(&(there.end.max(1) - 1)));
                for hit in in_statement(&sql[range.clone()], is_table, column) {
                    let start = range.start + hit.start;
                    let is_the_quote = holds_the_quote
                        && (hit.is_whole
                            || there.as_ref().is_some_and(|there| there.contains(&start)));
                    if !is_the_quote {
                        add(source.line(start));
                    }
                }
                // A statement put together as a text.
                let raw = &source.code[range.clone()];
                let is_made = words(raw).any(|w| w.eq_ignore_ascii_case("execute"));
                if is_made && !holds_the_quote && words(raw).any(is_table) {
                    add(source.line(range.start + (raw.len() - raw.trim_start().len())));
                }
            }
        }
    }
    found.sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
    found.dedup_by(|a, b| (&a.path, a.line) == (&b.path, b.line));
    found
}

struct Hit {
    start: usize,
    /// The whole table is made, dropped or renamed.
    is_whole: bool,
}

fn in_statement(statement: &str, is_table: impl Fn(&str) -> bool, column: &str) -> Vec<Hit> {
    let mut hits = Vec::new();
    let all: Vec<_> = tables()
        .into_iter()
        .flat_map(|find| find.captures_iter(statement))
        .collect();
    for (n, table) in all.iter().enumerate() {
        let Some(whole) = table.get(0) else {
            continue;
        };
        let is_this = is_table(&table["name"]);
        let start = whole.start();
        let end = all.get(n + 1).and_then(|next| next.get(0));
        let rest = whole.end()..end.map_or(statement.len(), |next| next.start());
        if !table["what"].eq_ignore_ascii_case("alter") {
            if is_this {
                hits.push(Hit {
                    start,
                    is_whole: true,
                });
            }
            continue;
        }
        let text = &statement[rest.clone()];
        let renamed = renames().and_then(|find| find.captures(text));
        if renamed.is_some_and(|to| is_this || is_table(&to[1])) {
            hits.push(Hit {
                start,
                is_whole: false,
            });
        }
        if !is_this {
            continue;
        }
        for (what, look) in looks() {
            for hit in look.captures_iter(text) {
                let is_column = *what == What::Constraint
                    || hit.get(1).is_some_and(|of| plain(of.as_str()) == column);
                if let Some(whole) = hit.get(0).filter(|_| is_column) {
                    hits.push(Hit {
                        start: rest.start + whole.start(),
                        is_whole: false,
                    });
                }
            }
        }
    }
    hits
}

/// Whether a text of any language has the words for a change of a table, wherever it stands.
fn says_a_change(text: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?i)\balter[_\s]*(?:table|column)|(?:change|modify|rename|drop|add|recreate|retype)_?(?:column|data_?type|table)\b|\.alter\(\)";
    let find = FIND.get_or_init(|| Regex::new(look).ok()).as_ref();
    find.is_none_or(|find| find.is_match(text))
}

/// A file that changes the database in another language than SQL.
fn is_migration(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let mut folders: Vec<&str> = lower.split('/').collect();
    folders.pop();
    let is_code = [
        ".py", ".js", ".ts", ".mjs", ".cjs", ".rb", ".php", ".go", ".cs", ".java", ".kt", ".ex",
        ".exs", ".xml", ".yml", ".yaml", ".json",
    ]
    .iter()
    .any(|end| lower.ends_with(end));
    is_code
        && folders.iter().any(|folder| {
            folder.contains("migration")
                || matches!(*folder, "migrate" | "versions" | "changes" | "patches")
                || folder.contains("changelog")
        })
}
