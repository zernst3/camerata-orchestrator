//! The tables a piece of SQL reads and writes, for SQL that stands in the code of the app or in a
//! job of the database. The tables themselves come from the migrations ([`super::sql`]).

use std::collections::BTreeSet;

use super::links::HOLE;
use super::sql::{table_name, tokens, Token};

/// The tables of one text.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Tables {
    pub reads: BTreeSet<String>,
    pub writes: BTreeSet<String>,
    /// Some table is named by a value that is only known while the app runs.
    pub open: bool,
}

impl Tables {
    pub(super) fn is_empty(&self) -> bool {
        self.reads.is_empty() && self.writes.is_empty() && !self.open
    }
}

/// Words that follow a table and are no name for it.
const AFTER_TABLE: &[&str] = &[
    "where",
    "join",
    "left",
    "right",
    "inner",
    "full",
    "cross",
    "on",
    "order",
    "group",
    "limit",
    "union",
    "set",
    "values",
    "returning",
    "having",
    "using",
    "natural",
    "for",
    "window",
];

pub(super) fn tables(text: &str) -> Tables {
    let tokens = tokens(text);
    let named = with_names(&tokens);
    let mut out = Tables::default();
    // The words in front of each open bracket: `extract(year from day)` names no table.
    let mut open: Vec<Option<&str>> = Vec::new();
    let mut at = 0;
    while let Some(token) = tokens.get(at) {
        let before = at.checked_sub(1).and_then(|i| word(&tokens, i));
        at += 1;
        let keyword = match token {
            Token::Sign('(') => {
                open.push(before);
                continue;
            }
            Token::Sign(')') => {
                open.pop();
                continue;
            }
            Token::Word(word) => word.as_str(),
            _ => continue,
        };
        let in_function = matches!(
            open.last(),
            Some(Some(
                "extract" | "substring" | "trim" | "overlay" | "position"
            ))
        );
        let writes = match keyword {
            "from" if in_function || before == Some("distinct") => continue,
            "from" => before == Some("delete"),
            "join" => false,
            "into" => matches!(before, Some("insert" | "merge" | "replace")),
            "update" if matches!(before, Some("for" | "do" | "on" | "no" | "key")) => continue,
            "update" => true,
            "truncate" => true,
            _ => continue,
        };
        // `into` of `select ... into` makes a value and no table of the app.
        if keyword == "into" && !writes {
            continue;
        }
        loop {
            while matches!(
                word(&tokens, at),
                Some("only" | "table" | "lateral" | "ignore")
            ) {
                at += 1;
            }
            let Some((name, next)) = one_name(&tokens, at) else {
                out.open |= tokens.get(at) == Some(&Token::Sign(HOLE));
                break;
            };
            // `from generate_series(1, 3)` is a function.
            let is_call = tokens.get(next) == Some(&Token::Sign('(')) && keyword != "into";
            at = next;
            if is_call {
                break;
            }
            if name.contains(HOLE) {
                out.open = true;
            } else if !named.contains(name.as_str()) {
                let list = if writes {
                    &mut out.writes
                } else {
                    &mut out.reads
                };
                list.insert(name);
            }
            // `from orders o, customers c`
            if keyword != "from" {
                break;
            }
            if word(&tokens, at) == Some("as") {
                at += 1;
            }
            if word(&tokens, at).is_some_and(|w| !AFTER_TABLE.contains(&w)) {
                at += 1;
            }
            if tokens.get(at) != Some(&Token::Sign(',')) {
                break;
            }
            at += 1;
        }
    }
    out
}

fn word(tokens: &[Token], at: usize) -> Option<&str> {
    match tokens.get(at) {
        Some(Token::Word(word)) => Some(word),
        _ => None,
    }
}

/// `orders`, `public.orders` or a name with a hole in it, and where the tokens go on.
fn one_name(tokens: &[Token], at: usize) -> Option<(String, usize)> {
    let first = word(tokens, at)?.to_string();
    let mut next = at + 1;
    let mut name = first;
    if tokens.get(next) == Some(&Token::Sign('.')) {
        match tokens.get(next + 1) {
            Some(Token::Word(table)) => {
                name = table_name(&name, table);
                next += 2;
            }
            Some(Token::Sign(HOLE)) => return Some((HOLE.to_string(), next + 2)),
            _ => {}
        }
    } else if tokens.get(next) == Some(&Token::Sign(HOLE)) {
        // `orders_${year}`
        return Some((HOLE.to_string(), next + 1));
    }
    Some((name, next))
}

/// The names of `with late as (...)`: they stand for a query and not for a table.
fn with_names(tokens: &[Token]) -> BTreeSet<&str> {
    if !tokens.contains(&Token::Word("with".into())) {
        return BTreeSet::new();
    }
    (0..tokens.len())
        .filter(|i| word(tokens, i + 1) == Some("as"))
        .filter(|i| {
            let after = i + 2;
            let skip = usize::from(word(tokens, after) == Some("materialized"));
            tokens.get(after + skip) == Some(&Token::Sign('('))
        })
        .filter_map(|i| word(tokens, i))
        .collect()
}
