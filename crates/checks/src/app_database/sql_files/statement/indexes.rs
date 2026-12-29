//! Indexes: a unique one is a rule on its columns.

use super::{is_word, Change, Statement};
use crate::app_database::sql_files::tokens::{listed, Cursor, Spanned, Token};

impl Statement<'_> {
    /// `unique index orders_no on orders (no) where not is_draft`
    ///
    /// One for some rows only counts as well: that is what a model means that can't say it.
    pub(super) fn unique_index(&self, mut at: Cursor<'_>) -> Option<Change> {
        if !at.take(&["unique", "index"]) {
            return None;
        }
        at.take(&["concurrently"]);
        at.take(&["if", "not", "exists"]);
        let is_on = |at: &Cursor<'_>| at.rest().first().is_some_and(|s| is_word(s, "on"));
        let name = if is_on(&at) {
            None
        } else {
            at.qualified("").map(|n| n.name)
        };
        if !at.take(&["on"]) {
            return None;
        }
        at.take(&["only"]);
        let table = at.qualified(self.schema)?;
        if at.take(&["using"]) {
            at.name()?;
        }
        let items = listed(at.group()?);
        let rules = match items.as_slice() {
            // An index on `lower(email)` keeps the emails apart too.
            [only] => match plain(only) {
                Some(name) => vec![vec![name]],
                None => names(only).into_iter().map(|name| vec![name]).collect(),
            },
            several => vec![several
                .iter()
                .map(|one| plain(one).unwrap_or_default())
                .collect()],
        };
        Some(Change::UniqueIndex { name, table, rules })
    }
}

/// The column that a part of an index is: `no`, `no desc`, `no text_ops`.
fn plain(item: &[Spanned]) -> Option<String> {
    let mut at = Cursor::new(item);
    let name = at.name()?;
    (!matches!(at.rest().first(), Some(s) if s.token == Token::Sign('('))).then_some(name)
}

fn names(item: &[Spanned]) -> Vec<String> {
    let name = |s: &Spanned| match &s.token {
        Token::Word(name) | Token::Quoted(name) => Some(name.clone()),
        Token::Text | Token::Sign(_) => None,
    };
    item.iter().filter_map(name).collect()
}

/// Step over `[INDEX | KEY] [name]` when columns in brackets follow.
pub(super) fn name_before_columns(at: &mut Cursor<'_>) -> Option<String> {
    let mut ahead = *at;
    ahead.take_one_of(&["index", "key"]);
    if holds_names(ahead) {
        *at = ahead;
        return None;
    }
    let name = ahead.name()?;
    if !holds_names(ahead) {
        return None;
    }
    *at = ahead;
    Some(name)
}

/// `INDEX orders_no (no)` or `KEY (no)` in a table of MySQL. A column may be called `key` as well,
/// and what stands in the brackets of its type is no name.
pub(super) fn is_plain_index(mut at: Cursor<'_>) -> bool {
    at.take_one_of(&["fulltext", "spatial"]);
    if !at.take_one_of(&["index", "key"]) {
        return false;
    }
    if holds_names(at) {
        return true;
    }
    at.name().is_some() && holds_names(at)
}

fn holds_names(mut at: Cursor<'_>) -> bool {
    let first = at.group().and_then(|inside| inside.first());
    first.is_some_and(|s| match &s.token {
        Token::Word(word) => !word.starts_with(|c: char| c.is_ascii_digit()),
        Token::Quoted(_) => true,
        Token::Text | Token::Sign(_) => false,
    })
}

/// `DROP INDEX x` and `DROP FOREIGN KEY x` in an `ALTER TABLE` of MySQL. A column called `index` has
/// nothing behind it.
pub(super) fn drops_a_rule(at: &mut Cursor<'_>) -> bool {
    if at.take(&["foreign", "key"]) {
        return true;
    }
    let mut ahead = *at;
    if ahead.take_one_of(&["index", "key"]) && ahead.name().is_some() {
        at.take_one_of(&["index", "key"]);
        return true;
    }
    false
}

/// `INDEX [IF EXISTS] a, b [CASCADE]`, without its first word.
pub(super) fn dropped(mut at: Cursor<'_>) -> Change {
    at.take(&["concurrently"]);
    at.take(&["if", "exists"]);
    let names = listed(at.rest()).into_iter();
    let names = names.filter_map(|one| Cursor::new(one).qualified(""));
    Change::DropIndexes(names.map(|n| n.name).collect())
}

/// `INDEX a RENAME TO b`
pub(super) fn renamed(mut at: Cursor<'_>) -> Option<Change> {
    if !at.take(&["index"]) {
        return None;
    }
    at.take(&["if", "exists"]);
    let from = at.qualified("")?.name;
    let to = at.take(&["rename", "to"]).then(|| at.name()).flatten()?;
    Some(Change::RenameIndex { from, to })
}
