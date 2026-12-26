//! Reading the rule fit judge's reply item by item.
//!
//! The judge answers for up to ten numbered items in one JSON object. Each item is read on its
//! own: a damaged one, one cut off at the end or one that names a rule it was not shown costs
//! that item alone, never its neighbours. Nothing is guessed: an item with no usable answer is
//! [`ItemAnswer::Open`] and one with two is [`ItemAnswer::Twice`], and the caller leaves both not
//! judged unless a later answer settles the open one.

use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;

use super::JudgeItem;

/// What a reply says about one item it was asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ItemAnswer {
    /// One usable answer: a rule listed under the item, spelled as listed, or `None` for no fit.
    Judged {
        rule: Option<String>,
        reason: String,
    },
    /// No usable answer, with why in plain words: damaged, cut off, left out, or a rule the item
    /// was not shown.
    Open(String),
    /// More than one answer for the item, so none is taken.
    Twice,
}

/// One reply, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReadReply {
    /// One entry for each item asked, in the order asked.
    pub answers: Vec<ItemAnswer>,
    /// The numbers the reply answered that nobody asked about, as they came.
    pub unasked: Vec<u64>,
}

impl ReadReply {
    /// Why nothing at all is settled: every item is open, or every item has two answers. `None`
    /// when the reply sorts its items, so that what it leaves is a shorter list than it was asked.
    pub(crate) fn settles_nothing(&self) -> Option<String> {
        if self.answers.iter().all(|a| *a == ItemAnswer::Twice) {
            return Some("every item has two answers".to_string());
        }
        let mut first = None;
        for answer in &self.answers {
            let ItemAnswer::Open(why) = answer else {
                return None;
            };
            first.get_or_insert(why);
        }
        first.cloned()
    }
}

/// One item as the judge writes it. `rule` has to be there: an item without it does not say "no
/// rule fits", it says nothing.
#[derive(Deserialize)]
struct ReplyItem {
    n: u64,
    #[serde(deserialize_with = "present")]
    rule: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

/// An optional value whose key is not optional.
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Option::deserialize(d)
}

/// One piece of the reply's list.
enum Piece {
    Item(ReplyItem),
    /// Not a usable item: its number, when that much is legible, and what is wrong with it.
    Damaged(Option<u64>, String),
}

/// The start of a list of answers.
static LIST_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"[{,]\s*"items"\s*:\s*\["#).expect("a static pattern"));

/// The number at the head of an item. What follows the digits has to be there too: a reply cut
/// off inside `14` says nothing about item 1.
static ITEM_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^\{\s*"n"\s*:\s*"?(\d+)"?\s*[,}"]"#).expect("a static pattern"));

/// Where an item can start after a damaged one: a brace behind the end of the one before, with
/// or without its comma, or behind a string and a comma when the closing brace was lost. A brace
/// anywhere else belongs to the damaged text, which may quote code that looks like an answer.
static NEXT_ITEM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?:\}\s*,?|"\s*,)\s*(\{)"#).expect("a static pattern"));

/// Every piece of every list in `text`, in order, and whether the last list came to its end.
/// `None` when the text holds no list of answers.
fn pieces(text: &str) -> Option<(Vec<Piece>, bool)> {
    let mut at = LIST_START.find(text)?.end();
    let mut out = Vec::new();
    loop {
        let rest = &text[at..];
        at += rest.len()
            - rest
                .trim_start_matches(|c: char| c.is_whitespace() || c == ',')
                .len();
        let rest = &text[at..];
        if rest.is_empty() {
            return Some((out, false));
        }
        if rest.starts_with(']') {
            // A second list (a draft and then the answer proper) is read like the first.
            match LIST_START.find_at(text, at) {
                Some(next) => at = next.end(),
                None => return Some((out, true)),
            }
            continue;
        }
        let mut stream =
            serde_json::Deserializer::from_str(rest).into_iter::<serde::de::IgnoredAny>();
        match stream.next() {
            Some(Ok(_)) => {
                let one = &rest[..stream.byte_offset()];
                out.push(serde_json::from_str(one).map_or_else(
                    |e| Piece::Damaged(number_of(one), format!("is not an answer: {e}")),
                    Piece::Item,
                ));
                at += one.len();
            }
            other => {
                let cut_off = !matches!(other, Some(Err(e)) if !e.is_eof());
                out.push(Piece::Damaged(
                    number_of(rest),
                    if cut_off { "was cut off" } else { "is damaged" }.to_string(),
                ));
                let item = NEXT_ITEM
                    .captures_at(text, at)
                    .and_then(|c| c.get(1))
                    .map(|m| m.start());
                let list = LIST_START.find_at(text, at + 1);
                at = match (item, list) {
                    (Some(item), Some(list)) if item > list.start() => list.end(),
                    (Some(item), _) => item,
                    (None, Some(list)) => list.end(),
                    (None, None) => return Some((out, false)),
                };
            }
        }
    }
}

fn number_of(item: &str) -> Option<u64> {
    ITEM_NUMBER.captures(item)?[1].parse().ok()
}

/// Whether `text` holds at least one sound item, for whoever stores a reply without knowing what
/// was asked.
pub(crate) fn holds_an_answer(text: &str) -> bool {
    pieces(text).is_some_and(|(pieces, _)| pieces.iter().any(|p| matches!(p, Piece::Item(_))))
}

/// Read `text` as the answer to `asked`.
pub(crate) fn read_reply(text: &str, asked: &[JudgeItem]) -> ReadReply {
    let Some((pieces, ended)) = pieces(text) else {
        let why = if text.trim().is_empty() {
            "the reply is empty"
        } else {
            "the reply holds no list of answers"
        };
        return ReadReply {
            answers: vec![ItemAnswer::Open(why.to_string()); asked.len()],
            unasked: Vec::new(),
        };
    };
    let mut answers: Vec<Option<ItemAnswer>> = vec![None; asked.len()];
    let mut unasked = Vec::new();
    for piece in pieces {
        let n = match &piece {
            Piece::Item(item) => item.n,
            Piece::Damaged(Some(n), _) => *n,
            Piece::Damaged(None, _) => continue,
        };
        let slot = usize::try_from(n)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .filter(|i| *i < asked.len());
        let Some(slot) = slot else {
            unasked.push(n);
            continue;
        };
        answers[slot] = Some(match piece {
            _ if answers[slot].is_some() => ItemAnswer::Twice,
            Piece::Damaged(_, why) => ItemAnswer::Open(format!("item {n} of the reply {why}")),
            Piece::Item(item) => answer_of(item, &asked[slot]),
        });
    }
    let missing = |n: usize| {
        ItemAnswer::Open(if ended {
            format!("item {n} has no readable answer in the reply")
        } else {
            format!("the reply ended before a readable answer for item {n}")
        })
    };
    ReadReply {
        answers: answers
            .into_iter()
            .enumerate()
            .map(|(i, a)| a.unwrap_or_else(|| missing(i + 1)))
            .collect(),
        unasked,
    }
}

/// What a sound item says about the item it answers.
fn answer_of(item: ReplyItem, asked: &JudgeItem) -> ItemAnswer {
    let named = item
        .rule
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty() && !r.eq_ignore_ascii_case("null"));
    let rule = match named {
        None => None,
        Some(named) => match listed(asked, named) {
            Some(rule) => Some(rule),
            None => return ItemAnswer::Open(not_listed(item.n, named)),
        },
    };
    ItemAnswer::Judged {
        rule,
        reason: item.reason.unwrap_or_default(),
    }
}

/// The rule `named` as it is listed under `item`, if it is.
fn listed(item: &JudgeItem, named: &str) -> Option<String> {
    item.rules
        .iter()
        .find(|(rule_id, _, _)| rule_id.eq_ignore_ascii_case(named))
        .map(|(rule_id, _, _)| rule_id.clone())
}

fn not_listed(n: u64, named: &str) -> String {
    format!("item {n} names the rule `{named}`, which is not one of the rules listed under it")
}

#[cfg(test)]
#[path = "reply_tests.rs"]
mod reply_tests;
