//! Reading the rule fit judge's replies item by item.
//!
//! The judge answers for up to ten numbered items in one JSON object, when it proposes a rule for
//! each ([`read_reply`]) and when it checks a proposed rule against the rule's full text
//! ([`read_check`]). Each item is read on its own: a damaged one, one cut off at the end or one
//! that names a rule it was not shown costs that item alone, never its neighbours. Nothing is
//! guessed: an item with no usable answer is [`ItemAnswer::Open`], one that names a rule it was
//! not shown is [`ItemAnswer::Unlisted`] and one with two answers that do not agree is
//! [`ItemAnswer::Twice`]. The caller asks about all three once more, and about the last two a third
//! time, alone.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;

use super::judge::Proposal;
use super::{JudgeItem, ListedRule};

/// What a reply says about one item it was asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ItemAnswer {
    /// One usable answer: a rule listed under the item, spelled as listed, or `None` for no fit.
    /// Of a check, the rule when its text covers the findings, else `None`.
    Judged {
        rule: Option<String>,
        reason: String,
    },
    /// The item names this rule, which was not listed under it.
    Unlisted(String),
    /// No usable answer, with why in plain words: damaged, cut off or left out.
    Open(String),
    /// Two answers for the item that do not agree, so none is taken.
    Twice,
}

impl ItemAnswer {
    /// Why the item has no usable answer, in plain words. `None` for one that has.
    pub(crate) fn left(&self) -> Option<String> {
        match self {
            Self::Judged { .. } => None,
            Self::Unlisted(rule) => Some(format!(
                "it names the rule `{rule}`, which is not one of the rules listed under it"
            )),
            Self::Open(why) => Some(why.clone()),
            Self::Twice => Some("the reply holds two answers for it that do not agree".to_string()),
        }
    }

    /// Whether `self` and `other` say the same about one item, whatever reasons they give. Two
    /// that cannot be used say the same: nothing.
    fn agrees_with(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Judged { rule: a, .. }, Self::Judged { rule: b, .. }) => a == b,
            (Self::Unlisted(a), Self::Unlisted(b)) => a.eq_ignore_ascii_case(b),
            (Self::Open(_), Self::Open(_)) => true,
            _ => false,
        }
    }
}

/// One reply, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReadReply {
    /// One entry for each item asked, in the order asked.
    pub answers: Vec<ItemAnswer>,
    /// The numbers the reply answered that nobody asked about, as they came.
    pub unasked: Vec<u64>,
    /// The unlisted rule an item named although it was told before that it is not listed, by id.
    /// Whoever knows the reply before fills it in.
    pub named_again: BTreeMap<String, String>,
}

impl ReadReply {
    /// Why the reply is of no use at all: every item is open. `None` when it settles an item, and
    /// when it names a rule that was not listed or gives two answers that do not agree: that says
    /// something, and which question follows depends on it, so a resume has to find it.
    pub(crate) fn settles_nothing(&self) -> Option<String> {
        if self
            .answers
            .iter()
            .any(|a| !matches!(a, ItemAnswer::Open(_)))
        {
            return None;
        }
        self.answers.first().and_then(ItemAnswer::left)
    }
}

/// One item of a reply.
trait Numbered: serde::de::DeserializeOwned {
    fn n(&self) -> u64;
}

/// One item as the judge writes it when it proposes a rule. `rule` has to be there: an item without it does not say "no
/// rule fits", it says nothing.
#[derive(Deserialize)]
struct ReplyItem {
    n: u64,
    #[serde(deserialize_with = "present")]
    rule: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

impl Numbered for ReplyItem {
    fn n(&self) -> u64 {
        self.n
    }
}

/// One item as the judge writes it when it checks a proposed rule.
#[derive(Deserialize)]
struct CheckReplyItem {
    n: u64,
    verdict: String,
    /// The words of the rule's text that decide, copied.
    #[serde(default)]
    words: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

impl Numbered for CheckReplyItem {
    fn n(&self) -> u64 {
        self.n
    }
}

/// An optional value whose key is not optional.
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Option::deserialize(d)
}

/// One piece of the reply's list.
enum Piece<T> {
    Item(T),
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
fn pieces<T: Numbered>(text: &str) -> Option<(Vec<Piece<T>>, bool)> {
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
    fn any<T: Numbered>(text: &str) -> bool {
        pieces::<T>(text)
            .is_some_and(|(pieces, _)| pieces.iter().any(|p| matches!(p, Piece::Item(_))))
    }
    any::<ReplyItem>(text) || any::<CheckReplyItem>(text)
}

/// Read `text` as the rules proposed for `asked`.
pub(crate) fn read_reply(text: &str, asked: &[JudgeItem]) -> ReadReply {
    read_items(text, asked, answer_of)
}

/// Read `text` as the check of `asked`.
pub(crate) fn read_check(text: &str, asked: &[Proposal]) -> ReadReply {
    read_items(text, asked, checked)
}

/// Read `text` as one answer for each of `asked`; `answer` says what a sound item means.
fn read_items<T: Numbered, Q>(
    text: &str,
    asked: &[Q],
    answer: impl Fn(T, &Q) -> ItemAnswer,
) -> ReadReply {
    let Some((pieces, ended)) = pieces::<T>(text) else {
        let why = if text.trim().is_empty() {
            "the reply is empty"
        } else {
            "the reply holds no list of answers"
        };
        return ReadReply {
            answers: vec![ItemAnswer::Open(why.to_string()); asked.len()],
            unasked: Vec::new(),
            named_again: BTreeMap::new(),
        };
    };
    let mut answers: Vec<Option<ItemAnswer>> = vec![None; asked.len()];
    let mut unasked = Vec::new();
    for piece in pieces {
        let n = match &piece {
            Piece::Item(item) => item.n(),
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
        let new = match piece {
            Piece::Damaged(_, why) => ItemAnswer::Open(format!("item {n} of the reply {why}")),
            Piece::Item(item) => answer(item, &asked[slot]),
        };
        answers[slot] = Some(match answers[slot].take() {
            None => new,
            Some(first) if first.agrees_with(&new) => first,
            Some(_) => ItemAnswer::Twice,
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
        named_again: BTreeMap::new(),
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
            None => return ItemAnswer::Unlisted(named.to_string()),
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
        .find(|rule| rule.id.eq_ignore_ascii_case(named))
        .map(|rule| rule.id.clone())
}

// ── The check of a proposed rule ───────────────────────────────────────────────────────────

/// The rule's text describes the fault of every finding of the item.
pub(super) const COVERED: &str = "covered";
/// The rule's text names a case like this as correct.
pub(super) const CORRECT: &str = "correct";
/// The rule's text is about something else, or covers only some of the findings.
pub(super) const NOT_COVERED: &str = "not_covered";
/// The check cannot tell.
pub(super) const UNSURE: &str = "unsure";

/// The fewest words a quote of the rule's text must have to be a reason.
const MIN_QUOTED_WORDS: usize = 3;

/// What a sound item says about the proposal it checks. Only `covered` files the findings under
/// the rule, and where the finder had reviewed that code with this rule and found it right, only
/// with words that really are in the rule's text.
fn checked(item: CheckReplyItem, asked: &Proposal) -> ItemAnswer {
    let rule = asked.rule.id.clone();
    let reason = item.reason.unwrap_or_default();
    let kept = |why: String| ItemAnswer::Judged {
        rule: None,
        reason: if reason.trim().is_empty() {
            why
        } else {
            format!("{why}: {}", reason.trim())
        },
    };
    let verdict = item.verdict.trim().to_ascii_lowercase().replace(' ', "_");
    match verdict.as_str() {
        COVERED => {
            if !asked.rule.answered_clean.is_empty()
                && !quotes(&asked.rule, item.words.as_deref().unwrap_or_default())
            {
                return kept(format!(
                    "the finder answered that this code follows {rule}, and the check named no \
                     words of the rule's text against that"
                ));
            }
            ItemAnswer::Judged {
                rule: Some(rule),
                reason,
            }
        }
        CORRECT => kept(format!("the text of {rule} names this as correct")),
        NOT_COVERED => kept(format!("the text of {rule} does not cover this")),
        UNSURE => kept(format!(
            "it is not certain that the text of {rule} covers this"
        )),
        _ => ItemAnswer::Open(format!(
            "item {} gives `{}`, which is none of the four answers",
            item.n,
            item.verdict.trim()
        )),
    }
}

/// Whether `words` are words of `rule`'s text, whatever the case, the punctuation and the spaces.
fn quotes(rule: &ListedRule, words: &str) -> bool {
    let plain = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let words = plain(words);
    words.len() >= MIN_QUOTED_WORDS
        && plain(&rule.text)
            .windows(words.len())
            .any(|part| part == words)
}

#[cfg(test)]
#[path = "reply_tests.rs"]
pub(super) mod reply_tests;
