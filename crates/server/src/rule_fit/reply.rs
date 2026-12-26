//! Reading the rule fit judge's reply item by item.
//!
//! The judge answers for up to ten numbered items in one JSON object. Each item is read on its
//! own: a damaged one, one cut off at the end or one that names a rule it was not shown costs
//! that item alone, never its neighbours. Nothing is guessed: an item with no usable answer is
//! [`ItemAnswer::Open`] and one with two is [`ItemAnswer::Twice`], and the caller leaves both not
//! judged unless a later answer settles the open one.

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
    /// How many items have a usable answer.
    pub(crate) fn judged(&self) -> usize {
        self.answers
            .iter()
            .filter(|a| matches!(a, ItemAnswer::Judged { .. }))
            .count()
    }
}

#[derive(Deserialize)]
struct Reply {
    items: Vec<ReplyItem>,
}

#[derive(Deserialize)]
struct ReplyItem {
    n: usize,
    #[serde(default)]
    rule: Option<String>,
    #[serde(default)]
    reason: String,
}

/// Read `text` as the answer to `asked`.
pub(crate) fn read_reply(text: &str, asked: &[JudgeItem]) -> ReadReply {
    let refused = |why: String| ReadReply {
        answers: vec![ItemAnswer::Open(why); asked.len()],
        unasked: Vec::new(),
    };
    let Some(json) = crate::ai_audit::extract_json_object(text) else {
        return refused("the reply holds no JSON object".to_string());
    };
    let reply: Reply = match serde_json::from_str(json) {
        Ok(reply) => reply,
        Err(e) => return refused(format!("the reply is not the object asked for: {e}")),
    };
    let mut answers: Vec<Option<ItemAnswer>> = vec![None; asked.len()];
    for answer in reply.items {
        let Some(slot) = answer
            .n
            .checked_sub(1)
            .filter(|i| *i < asked.len() && answers[*i].is_none())
        else {
            continue;
        };
        let named = answer
            .rule
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty() && !r.eq_ignore_ascii_case("null"));
        let rule = match named {
            None => None,
            Some(named) => match listed(&asked[slot], named) {
                Some(rule) => Some(rule),
                None => return refused(not_listed(answer.n, named)),
            },
        };
        answers[slot] = Some(ItemAnswer::Judged {
            rule,
            reason: answer.reason,
        });
    }
    if let Some(missing) = answers.iter().position(Option::is_none) {
        return refused(format!(
            "item {} has no answer; every numbered item needs one",
            missing + 1
        ));
    }
    ReadReply {
        answers: answers.into_iter().flatten().collect(),
        unasked: Vec::new(),
    }
}

/// The rule `named` as it is listed under `item`, if it is.
fn listed(item: &JudgeItem, named: &str) -> Option<String> {
    item.rules
        .iter()
        .find(|(rule_id, _, _)| rule_id.eq_ignore_ascii_case(named))
        .map(|(rule_id, _, _)| rule_id.clone())
}

fn not_listed(n: usize, named: &str) -> String {
    format!("item {n} names the rule `{named}`, which is not one of the rules listed under it")
}

#[cfg(test)]
#[path = "reply_tests.rs"]
mod reply_tests;
