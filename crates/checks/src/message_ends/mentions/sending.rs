//! Texts that hold the start of a channel and can neither send nor receive on it.
//!
//! `room:` stands in many places that have nothing to do with messages: a key in a cache, an id on
//! a page, a rule of who may read. A channel with a full name stands in few, so it is not asked for.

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

/// Whether a text in code is the name of something that is kept: in a store, among the queries of
/// a page, or on the page itself.
pub(super) fn is_key(tree: &Syntax<'_>, text: NodeId) -> bool {
    let mut node = text;
    loop {
        let up = tree.parent(node);
        let named = |field: &str| tree.child(up, field).map(|n| plain_key(tree.text(n)));
        match tree.kind(up) {
            "array" | "arguments" | "jsx_expression" => {}
            "pair" => return named("key").is_some_and(|key| OF_QUERIES.contains(&key)),
            "call_expression" => {
                let callee = tree.child(up, "function");
                let method = callee.and_then(|callee| tree.child(callee, "property"));
                return method.is_some_and(|method| OF_STORES.contains(&tree.text(method)));
            }
            // `<Room channel={..}>` is code of the app, `<div id={..}>` is a page.
            "jsx_attribute" => {
                let element = tree.child(tree.parent(up), "name").map(|n| tree.text(n));
                return element.is_some_and(|name| name.starts_with(|c: char| c.is_lowercase()));
            }
            _ => return false,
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

    /// Whether what stands at `at` may be the other end of `one`, as far as the text shows it.
    pub(super) fn may_meet(&self, one: &Wanted, other: &Other<'_>, at: usize) -> bool {
        if !is_part(one) {
            return true;
        }
        let may_send = |road: &Road| match other.kind {
            Kind::File => {
                self.0.contains(road)
                    && !(other.path.ends_with(".sql") && only_keeps(road, other.text, at))
            }
            _ => true,
        };
        !other.is_key && one.ends.iter().any(may_send)
    }
}

/// Whether only a part of the channel's name is known.
fn is_part(one: &Wanted) -> bool {
    one.is_channel && (one.is_start || one.is_rest)
}

fn has_sign(road: &Road, text: &str) -> bool {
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

/// Whether a statement of SQL only says who may read, or puts away a row that nobody sends.
fn only_keeps(road: &Road, text: &str, at: usize) -> bool {
    let start = text[..at].rfind(';').map_or(0, |end| end + 1);
    let end = text[at..].find(';').map_or(text.len(), |end| at + end);
    let statement = &text[start..end];
    let code = statement
        .lines()
        .filter(|line| !line.trim_start().starts_with("--"));
    let words: Vec<String> = code
        .flat_map(str::split_whitespace)
        .take(2)
        .map(str::to_lowercase)
        .collect();
    match [words.first(), words.get(1)].map(|w| w.map_or("", String::as_str)) {
        ["create" | "alter", "policy"] => true,
        ["insert", "into"] => !has_sign(road, statement),
        _ => false,
    }
}
