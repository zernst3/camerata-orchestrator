//! The judge's reply, read item by item: what is good is kept whatever happened to the rest.

use std::collections::BTreeSet;

use super::*;
use crate::rule_fit::InventedId;

/// `n` items, each shown the rules `ACME-ONE-1` and `ACME-TWO-1`.
pub(in crate::rule_fit) fn asked(n: usize) -> Vec<JudgeItem> {
    (1..=n)
        .map(|i| JudgeItem {
            id: InventedId {
                id: format!("AI-ITEM-{i}"),
                rows: 1,
                repos: vec!["acme/app".to_string()],
                categories: BTreeSet::new(),
                left_rules: BTreeSet::new(),
                samples: Vec::new(),
                places: Vec::new(),
            },
            rules: ["ACME-ONE-1", "ACME-TWO-1"]
                .into_iter()
                .map(|r| ListedRule {
                    id: r.to_string(),
                    title: "A title".to_string(),
                    ..ListedRule::default()
                })
                .collect(),
            proposed: None,
        })
        .collect()
}

fn fit(rule: &str) -> ItemAnswer {
    ItemAnswer::Judged {
        rule: Some(rule.to_string()),
        reason: "it is".to_string(),
    }
}

fn no_fit() -> ItemAnswer {
    ItemAnswer::Judged {
        rule: None,
        reason: "it is not".to_string(),
    }
}

/// How many items have a usable answer.
fn judged(read: &ReadReply) -> usize {
    read.answers
        .iter()
        .filter(|a| matches!(a, ItemAnswer::Judged { .. }))
        .count()
}

/// The numbers (from 1) of the items left with no usable answer.
fn open(read: &ReadReply) -> Vec<usize> {
    read.answers
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(a, ItemAnswer::Open(_)))
        .map(|(i, _)| i + 1)
        .collect()
}

const ONE: &str = r#"{"n": 1, "rule": "ACME-ONE-1", "reason": "it is"}"#;
const TWO: &str = r#"{"n": 2, "rule": null, "reason": "it is not"}"#;
const THREE: &str = r#"{"n": 3, "rule": "acme-two-1", "reason": "it is"}"#;

fn reply(items: &[&str]) -> String {
    format!("{{\"items\": [{}]}}", items.join(", "))
}

#[test]
fn a_whole_reply_answers_every_item() {
    for text in [
        reply(&[ONE, TWO, THREE]),
        reply(&[THREE, ONE, TWO]),
        format!("Here it is:\n```json\n{}\n```\n", reply(&[ONE, TWO, THREE])),
    ] {
        let read = read_reply(&text, &asked(3));
        assert_eq!(
            read.answers,
            [fit("ACME-ONE-1"), no_fit(), fit("ACME-TWO-1")],
            "{text}"
        );
        assert!(read.unasked.is_empty());
        assert_eq!(judged(&read), 3);
    }
}

/// Every way one item in the middle can be damaged costs that item and no other.
#[test]
fn an_item_damaged_in_the_middle_costs_only_itself() {
    for damaged in [
        // A quote in the reason that was not escaped: an even and an odd number of them.
        r#"{"n": 2, "rule": null, "reason": "it uses "raw" text"}"#,
        r#"{"n": 2, "rule": null, "reason": "a 5" pipe"}"#,
        // A brace beside a stray quote.
        r#"{"n": 2, "rule": null, "reason": "the "{" is odd"}"#,
        // A line break inside a string, a missing comma, a missing value, a bare word.
        "{\"n\": 2, \"rule\": null, \"reason\": \"two\nlines\"}",
        r#"{"n": 2 "rule": null, "reason": "x"}"#,
        r#"{"n": 2, "rule": , "reason": "x"}"#,
        r#"{"n": 2, "rule": ACME-ONE-1, "reason": "x"}"#,
        // The closing brace is lost.
        r#"{"n": 2, "rule": null, "reason": "x""#,
        // Sound JSON that is not an answer: no rule at all, a rule that is not a name, no number.
        r#"{"n": 2, "reason": "x"}"#,
        r#"{"n": 2, "rule": ["ACME-ONE-1"], "reason": "x"}"#,
        r#"{"rule": null, "reason": "x"}"#,
        r#"{}"#,
        r#""n 2""#,
    ] {
        let text = reply(&[ONE, damaged, THREE]);
        let read = read_reply(&text, &asked(3));
        assert_eq!(open(&read), [2], "{text}\n{read:?}");
        assert_eq!(read.answers[0], fit("ACME-ONE-1"), "{text}");
        assert_eq!(read.answers[2], fit("ACME-TWO-1"), "{text}");
        assert!(read.unasked.is_empty(), "{text}\n{read:?}");
    }
}

#[test]
fn a_reply_cut_off_at_the_end_keeps_the_items_that_closed() {
    let whole = reply(&[ONE, TWO, THREE]);
    let second_ends = whole.find(TWO).unwrap() + TWO.len();
    let third_ends = whole.find(THREE).unwrap() + THREE.len();
    for cut in second_ends..third_ends {
        let read = read_reply(&whole[..cut], &asked(3));
        assert_eq!(open(&read), [3], "{}", &whole[..cut]);
        assert_eq!(read.answers[..2], [fit("ACME-ONE-1"), no_fit()]);
    }
    // Only the end of the list is lost: every item closed.
    let read = read_reply(&whole[..third_ends], &asked(3));
    assert_eq!(judged(&read), 3);
}

/// A reply cut off inside a number says nothing about the item whose number it starts with.
#[test]
fn a_number_cut_off_is_no_answer_for_another_item() {
    let text = format!("{{\"items\": [{ONE}, {TWO}, {{\"n\": 1");
    let read = read_reply(&text, &asked(12));
    assert_eq!(read.answers[..2], [fit("ACME-ONE-1"), no_fit()]);
    assert_eq!(judged(&read), 2);
}

/// Text quoted inside a damaged item is never read as an answer, whatever it looks like: the
/// judge quotes the audited code, and the code may hold anything.
#[test]
fn an_answer_quoted_inside_a_damaged_item_is_not_taken() {
    let quoted = r#"{"n": 2, "rule": null, "reason": "it sends {"n": 3, "rule": null} as is"}"#;
    let read = read_reply(&reply(&[ONE, quoted]), &asked(3));
    assert_eq!(open(&read), [2, 3], "{read:?}");
    let read = read_reply(&reply(&[ONE, quoted, THREE]), &asked(3));
    assert_eq!(open(&read), [2], "{read:?}");
    assert_eq!(read.answers[2], fit("ACME-TWO-1"));
}

/// A rule the item was not shown is no answer for that item; its neighbours keep theirs.
#[test]
fn a_rule_that_was_not_listed_costs_only_its_item() {
    let odd = r#"{"n": 2, "rule": "ACME-OTHER-1", "reason": "close enough"}"#;
    let read = read_reply(&reply(&[ONE, odd, THREE]), &asked(3));
    assert_eq!(
        read.answers[1],
        ItemAnswer::Unlisted("ACME-OTHER-1".to_string())
    );
    let why = read.answers[1].left().unwrap();
    assert!(why.contains("not one of the rules listed"), "{why}");
    assert_eq!(judged(&read), 2);
    // It says something, so the reply is kept: the next one is read beside it.
    let read = read_reply(&reply(&[odd]), &asked(2));
    assert_eq!(read.settles_nothing(), None);
}

/// An item with a number nobody asked about is left out and named; it never reaches an item that
/// was asked, and one that was left out stays open.
#[test]
fn an_unknown_number_is_ignored_and_named() {
    let read = read_reply(
        &reply(&[
            ONE,
            r#"{"n": 14, "rule": "ACME-ONE-1", "reason": "x"}"#,
            r#"{"n": 0, "rule": null, "reason": "x"}"#,
        ]),
        &asked(2),
    );
    assert_eq!(read.unasked, [14, 0]);
    assert_eq!(read.answers[0], fit("ACME-ONE-1"));
    assert_eq!(open(&read), [2]);
}

/// Two answers that decide the same count as one, whatever reasons they give.
#[test]
fn two_equal_answers_for_one_item_are_one() {
    for second in [
        ONE,
        r#"{"n": 1, "rule": "acme-one-1", "reason": "in other words"}"#,
    ] {
        let read = read_reply(&reply(&[ONE, TWO, second]), &asked(2));
        assert_eq!(read.answers, [fit("ACME-ONE-1"), no_fit()], "{second}");
    }
    // A draft and then the answer proper: two lists.
    let text = format!("{}\nCorrected:\n{}", reply(&[ONE, TWO]), reply(&[ONE]));
    let read = read_reply(&text, &asked(2));
    assert_eq!(read.answers, [fit("ACME-ONE-1"), no_fit()]);
}

/// Two answers that do not agree are none, a damaged one beside a good one included. The first is
/// never quietly taken, and a third does not decide.
#[test]
fn two_different_answers_for_one_item_are_none() {
    for second in [
        r#"{"n": 1, "rule": null, "reason": "on second thought"}"#,
        r#"{"n": 1, "rule": "ACME-OTHER-1", "reason": "x"}"#,
        r#"{"n": 1, "rule": null, "reason": "a "raw" one"}"#,
    ] {
        let text = reply(&[ONE, TWO, second]);
        let read = read_reply(&text, &asked(2));
        assert_eq!(read.answers, [ItemAnswer::Twice, no_fit()], "{text}");
    }
    let other = r#"{"n": 1, "rule": null, "reason": "no"}"#;
    let read = read_reply(&reply(&[ONE, other, other]), &asked(1));
    assert_eq!(read.answers, [ItemAnswer::Twice]);
}

#[test]
fn an_empty_reply_or_one_that_is_not_json_answers_nothing() {
    for text in [
        "",
        "   \n",
        "{}",
        r#"{"items": []}"#,
        r#"{"items": "none"}"#,
        "I cannot sort these.",
        "Item 1 fits ACME-ONE-1 and item 2 fits nothing.",
        r#"{"items": ["#,
        "<html><body>502 Bad Gateway</body></html>",
    ] {
        let read = read_reply(text, &asked(2));
        assert_eq!(open(&read), [1, 2], "{text:?}");
        assert_eq!(judged(&read), 0);
        assert!(!holds_an_answer(text), "{text:?}");
        assert!(read.settles_nothing().is_some_and(|why| !why.is_empty()));
        for a in &read.answers {
            assert!(matches!(a, ItemAnswer::Open(why) if !why.is_empty()));
        }
    }
}

/// A reply settles nothing when every item is open. Anything else is kept, also one that holds only
/// two answers that do not agree: a third question follows from it, and a resume has to find that.
#[test]
fn a_reply_settles_nothing_only_when_it_leaves_the_whole_list() {
    const OTHER: &str = r#"{"n": 1, "rule": null, "reason": "no"}"#;
    let settles = |items: &[&str], n: usize| {
        read_reply(&reply(items), &asked(n))
            .settles_nothing()
            .is_none()
    };
    assert!(settles(&[ONE, TWO], 2));
    assert!(settles(&[ONE], 2));
    assert!(settles(&[ONE, ONE], 2));
    assert!(settles(&[ONE, OTHER], 1));
    assert!(settles(&[ONE, OTHER], 2), "one twice, one open");
    assert!(!settles(&[THREE], 2));
}

// ── The check of a proposed rule ───────────────────────────────────────────────────────────

/// `n` proposals of `ACME-ONE-1`; the finder answered clean for the rule at the place of `clean`.
fn proposals(n: usize, clean: &[usize]) -> Vec<Proposal> {
    asked(n)
        .into_iter()
        .enumerate()
        .map(|(i, item)| Proposal {
            rule: ListedRule {
                text: "A list endpoint has a limit. It is no fault when the table has a fixed, \
                       small number of rows."
                    .to_string(),
                answered_clean: if clean.contains(&(i + 1)) {
                    vec![1]
                } else {
                    Vec::new()
                },
                ..item.rules[0].clone()
            },
            item,
        })
        .collect()
}

fn check(n: usize, verdict: &str, words: &str) -> String {
    format!(r#"{{"n": {n}, "verdict": "{verdict}", "words": "{words}", "reason": "it says so"}}"#)
}

fn files_under(answer: &ItemAnswer) -> Option<&str> {
    match answer {
        ItemAnswer::Judged { rule, .. } => rule.as_deref(),
        other => panic!("no answer: {other:?}"),
    }
}

/// Only "covered" files the item under the rule. Every other answer is a decision too: the item
/// keeps its own name, with the reason.
#[test]
fn only_a_covered_check_files_the_item_under_the_rule() {
    let items = [
        check(1, "covered", ""),
        check(2, "correct", "no fault when the table has a fixed"),
        check(3, "not_covered", ""),
        check(4, "unsure", ""),
        check(5, "Not Covered", ""),
    ];
    let items: Vec<&str> = items.iter().map(String::as_str).collect();
    let read = read_check(&reply(&items), &proposals(5, &[]));
    let filed: Vec<Option<&str>> = read.answers.iter().map(files_under).collect();
    assert_eq!(filed, [Some("ACME-ONE-1"), None, None, None, None]);
    for (answer, says) in read.answers[1..].iter().zip([
        "names this as correct",
        "does not cover this",
        "not certain",
        "does not cover this",
    ]) {
        let ItemAnswer::Judged { reason, .. } = answer else {
            unreachable!()
        };
        assert!(
            reason.contains(says) && reason.contains("ACME-ONE-1") && reason.contains("it says so"),
            "{reason}"
        );
    }
}

/// Where the finder answered clean for the rule, "covered" needs words that are in the rule's
/// text: none, too few and invented ones leave the item under its own name.
#[test]
fn a_place_answered_clean_needs_words_of_the_rule() {
    let answers = |words: &str| {
        let one = check(1, "covered", words);
        let two = check(2, "covered", words);
        let read = read_check(&reply(&[&one, &two]), &proposals(2, &[1]));
        assert_eq!(files_under(&read.answers[1]), Some("ACME-ONE-1"), "{words}");
        files_under(&read.answers[0]).is_some()
    };
    assert!(!answers(""));
    assert!(!answers("a limit"));
    assert!(!answers("every list endpoint must have pagination"));
    assert!(answers("A list endpoint has a limit."));
    assert!(answers("a LIST  endpoint `has` a limit"));
}

/// A check is read item by item like a proposal, and the two shapes never pass for each other.
#[test]
fn a_damaged_check_costs_only_its_item() {
    let one = check(1, "covered", "");
    let three = check(3, "not_covered", "");
    for damaged in [
        r#"{"n": 2, "verdict": "covered", "reason": "it uses "raw" text"}"#,
        r#"{"n": 2, "verdict": "maybe", "reason": "x"}"#,
        r#"{"n": 2, "reason": "x"}"#,
        r#"{"n": 2, "rule": "ACME-ONE-1", "reason": "x"}"#,
    ] {
        let text = reply(&[&one, damaged, &three]);
        let read = read_check(&text, &proposals(3, &[]));
        assert_eq!(open(&read), [2], "{text}\n{read:?}");
        assert_eq!(judged(&read), 2);
        assert!(holds_an_answer(&text));
    }
    let read = read_check(&reply(&[ONE, TWO]), &proposals(2, &[]));
    assert_eq!(open(&read), [1, 2]);
    let read = read_reply(&reply(&[&one]), &asked(1));
    assert_eq!(open(&read), [1]);
    let covered_and_not = [one.as_str(), &check(1, "correct", "")];
    let read = read_check(&reply(&covered_and_not), &proposals(1, &[]));
    assert_eq!(read.answers, [ItemAnswer::Twice]);
}
