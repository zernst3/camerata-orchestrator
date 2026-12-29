//! Texts that hold the start of a channel and can neither send nor receive on it.
//!
//! `room:` stands in many places that have nothing to do with messages: a key in a cache, an id on
//! a page, a rule of who may read. A channel with a full name stands in few, so it is not asked for.
//!
//! Most of them only look as if they can't: a row may go to a table that a function sends from. Such
//! a text hides nothing, but a person decides then ([`MaySend::Perhaps`]).

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;

use super::{Kind, Other, Wanted};
use crate::client_server::syntax::plain_key;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::message_ends::form::Road;

/// The methods of a store of keys and values.
const OF_STORES: &[&str] = &[
    "get",
    "set",
    "has",
    "del",
    "delete",
    "exists",
    "expire",
    "incr",
    "decr",
    "hget",
    "hset",
    "sadd",
    "srem",
    "smembers",
    "zadd",
    "getItem",
    "setItem",
    "removeItem",
];

/// The names under which a page keeps what it has asked for.
const OF_QUERIES: &[&str] = &["queryKey", "mutationKey"];

/// Whether a text with the start of a channel may stand for its other end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MaySend {
    /// It sends and receives nothing: an id on a page, a rule of who may read.
    Never,
    /// It does not look like it, and nobody can be sure.
    Perhaps,
    Yes,
}

/// What the code around a text says. The name of something that is kept, in a store or among the
/// queries of a page, is hardly a channel, and one on the page itself is none.
pub(super) fn may_send(tree: &Syntax<'_>, text: NodeId) -> MaySend {
    let perhaps = |is_kept: bool| match is_kept {
        true => MaySend::Perhaps,
        false => MaySend::Yes,
    };
    let mut node = text;
    loop {
        let up = tree.parent(node);
        let named = |field: &str| tree.child(up, field).map(|n| plain_key(tree.text(n)));
        match tree.kind(up) {
            "array" | "arguments" | "jsx_expression" => {}
            "pair" => return perhaps(named("key").is_some_and(|key| OF_QUERIES.contains(&key))),
            "call_expression" => {
                let callee = tree.child(up, "function");
                let method = callee.and_then(|callee| tree.child(callee, "property"));
                return perhaps(method.is_some_and(|m| OF_STORES.contains(&tree.text(m))));
            }
            // `<Room channel={..}>` is code of the app, `<div id={..}>` is a page.
            "jsx_attribute" => {
                let element = tree.child(tree.parent(up), "name").map(|n| tree.text(n));
                return match element {
                    Some(name) if name.starts_with(|c: char| c.is_lowercase()) => MaySend::Never,
                    _ => MaySend::Yes,
                };
            }
            _ => return MaySend::Yes,
        }
        node = up;
    }
}

/// The roads that a file in another language may use.
pub(super) struct Senders(Vec<Road>);

impl Senders {
    pub(super) fn new(wanted: &[Wanted], others: &[Other<'_>]) -> Self {
        let parts = wanted.iter().filter(|one| is_part(one));
        let mut roads: Vec<Road> = parts.flat_map(|one| one.ends.clone()).collect();
        roads.sort_unstable();
        roads.dedup();
        roads.retain(|road| {
            let mut files = others.iter().filter(|other| other.kind == Kind::File);
            road.signs.is_empty() || files.any(|other| has_sign(road, other.text))
        });
        Senders(roads)
    }

    /// To ask about the places in one text.
    pub(super) fn in_text<'a>(&'a self, other: &'a Other<'a>) -> InText<'a> {
        InText {
            senders: self,
            other,
            statements: OnceCell::new(),
            signs: RefCell::default(),
        }
    }
}

/// One text. What a statement of SQL does is found out once, however many channels stand in it: a
/// copy of a table's data is one statement.
pub(super) struct InText<'a> {
    senders: &'a Senders,
    other: &'a Other<'a>,
    /// In the order of the text.
    statements: OnceCell<Vec<Statement<'a>>>,
    /// Whether the statement that begins here shows a sign of this road.
    signs: RefCell<HashMap<(usize, &'static str), bool>>,
}

impl InText<'_> {
    /// Whether what stands at `at` may be the other end of `one`, as far as the text shows it.
    pub(super) fn may_meet(&self, one: &Wanted, at: usize) -> MaySend {
        if !is_part(one) {
            // A file of texts for the page or of data runs nothing.
            let is_data = [".json", ".po", ".lock"]
                .iter()
                .any(|end| self.other.path.ends_with(end))
                && !self.other.path.ends_with("package.json");
            let says_enough = one.ends.iter().all(|road| road.names_say_enough);
            return match is_data && says_enough {
                true => MaySend::Never,
                false => MaySend::Yes,
            };
        }
        if self.other.kind != Kind::File {
            return self.other.may_send;
        }
        let is_sql = self.other.path.ends_with(".sql");
        let statement = is_sql.then(|| self.statement(at)).flatten();
        let is_rule = statement.is_some_and(|of| of.does == Does::Rule);
        let is_page = [".html", ".htm"]
            .iter()
            .any(|end| self.other.path.ends_with(end));
        if is_rule || is_page && is_id(&self.other.text[..at]) {
            return MaySend::Never;
        }
        let may_send = |road: &Road| {
            let is_only_kept =
                statement.is_some_and(|of| of.does == Does::Row && !self.has_sign(road, of));
            self.senders.0.contains(road) && !is_only_kept
        };
        match one.ends.iter().any(may_send) {
            true => MaySend::Yes,
            false => MaySend::Perhaps,
        }
    }

    /// The statement of SQL around `at`.
    fn statement(&self, at: usize) -> Option<&Statement<'_>> {
        let all = self.statements.get_or_init(|| statements(self.other.text));
        let next = all.partition_point(|of| of.start <= at);
        all.get(next.checked_sub(1)?)
    }

    fn has_sign(&self, road: &Road, of: &Statement<'_>) -> bool {
        let mut signs = self.signs.borrow_mut();
        let known = signs.entry((of.start, road.name));
        *known.or_insert_with(|| has_sign(road, of.text))
    }
}

/// Whether the value of an `id` on one of the page's own elements begins after `before`:
/// `<div id="`. An element with a hyphen in its name runs code of the app.
fn is_id(before: &str) -> bool {
    let quoted = before.strip_suffix(['"', '\'']);
    let tag = quoted.and_then(|before| before.strip_suffix("id="));
    let tag = tag.filter(|tag| tag.ends_with(char::is_whitespace));
    let Some(tag) = tag.and_then(|tag| tag.rfind(['<', '>']).map(|at| &tag[at..])) else {
        return false;
    };
    let name = tag
        .strip_prefix('<')
        .and_then(|tag| tag.split(char::is_whitespace).next());
    name.is_some_and(|name| {
        name.starts_with(|c: char| c.is_ascii_alphabetic())
            && name.chars().all(|c| c.is_ascii_alphanumeric())
    })
}

/// One statement of SQL, from the last semicolon to the next.
struct Statement<'a> {
    start: usize,
    text: &'a str,
    does: Does,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Does {
    /// Says who may read.
    Rule,
    /// Puts a row into a table.
    Row,
    Else,
}

fn statements(text: &str) -> Vec<Statement<'_>> {
    #[cfg(test)]
    crate::ends_shared::steps::add(text.len());
    let mut start = 0;
    let parts = text.split(';').map(|text| {
        let of = Statement {
            start,
            text,
            does: does(text),
        };
        start += text.len() + 1;
        of
    });
    parts.collect()
}

fn does(statement: &str) -> Does {
    let code = statement
        .lines()
        .filter(|line| !line.trim_start().starts_with("--"));
    let mut words = code.flat_map(str::split_whitespace).map(str::to_lowercase);
    let first: [String; 2] = std::array::from_fn(|_| words.next().unwrap_or_default());
    match first.each_ref().map(String::as_str) {
        ["create" | "alter", "policy"] => Does::Rule,
        ["insert", "into"] => Does::Row,
        _ => Does::Else,
    }
}

/// Whether only a part of the channel's name is known.
fn is_part(one: &Wanted) -> bool {
    one.is_channel && (one.is_start || one.is_rest)
}

fn has_sign(road: &Road, text: &str) -> bool {
    #[cfg(test)]
    crate::ends_shared::steps::add(text.len());
    let text = text.to_lowercase();
    let stands = |word: &str| {
        text.match_indices(word).any(|(at, _)| {
            let (before, after) = (&text[..at], &text[at + word.len()..]);
            let is_quote = |c: char| matches!(c, '"' | '\'' | '`');
            // `topic:1` is the name of a channel, and `realtime.topic()` asks for one.
            let is_name = before.ends_with(is_quote) && !after.starts_with(is_quote);
            !is_name && !before.ends_with("realtime.")
        })
    };
    road.signs.iter().any(|sign| match sign.contains(' ') {
        true => sign.split(' ').all(stands),
        false => text.contains(sign),
    })
}
