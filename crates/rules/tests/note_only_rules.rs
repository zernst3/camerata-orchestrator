//! The rules that never report a fault and only note which way an app does it: the mark in the
//! rule file (`note_only = true`) and the rule's own text have to say the same.

use camerata_rules::{corpus_path, load_corpus, rules_with_invalid_note_only, RuleKind, RuleSet};

/// The sentence the approved texts use for it.
const SENTENCE: &str = "Report nothing by this rule";

/// The owner's decision of the next-rules round, by id.
const DECIDED: [&str; 8] = [
    "ARCH-CURSOR-PAGINATION-1",
    "ARCH-MONOLITH-FIRST-1",
    "JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1",
    "JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1",
    "JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1",
    "PROC-FEATURE-FLAGS-1",
    "PYTHON-TESTING-PARAMETRIZE-1",
    "SQL-AUDIT-COLUMNS-1",
];

async fn corpus() -> RuleSet {
    load_corpus(&corpus_path()).await.expect("corpus loads")
}

#[tokio::test]
async fn the_rules_decided_to_only_note_are_marked_and_stay_on_by_default() {
    let set = corpus().await;
    for id in DECIDED {
        let r = set
            .iter()
            .find(|r| r.id.0 == id)
            .unwrap_or_else(|| panic!("{id} is in the library"));
        assert!(r.note_only, "{id} is not marked `note_only = true`");
        assert!(r.is_auto_recommended(), "{id} is no longer on by default");
    }
}

/// A text that says "Report nothing by this rule" without the mark would be reported anyway, and
/// a mark on a rule whose text asks for reports would silence it.
#[tokio::test]
async fn the_mark_and_the_text_say_the_same_in_every_rule() {
    let set = corpus().await;
    let mut problems = Vec::new();
    for r in set.iter() {
        let says = r.options.iter().any(|o| {
            let words: Vec<&str> = o.directive.split_whitespace().collect();
            words.join(" ").contains(SENTENCE)
        });
        if says != r.note_only {
            problems.push(format!(
                "{}: its text says it: {says}, note_only = {}",
                r.id.0, r.note_only
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[tokio::test]
async fn a_note_only_rule_is_a_plain_choice_and_the_gate_finds_one_that_is_not() {
    let set = corpus().await;
    assert_eq!(rules_with_invalid_note_only(&set), Vec::<String>::new());

    let mut r = set
        .iter()
        .find(|r| r.id.0 == DECIDED[0])
        .expect("in the library")
        .clone();
    r.kind = Some(RuleKind::DefaultWithExceptions);
    r.options[1].violates = true;
    r.min_severity = Some("high".to_owned());
    let mut broken = RuleSet::default();
    broken.push(r);
    assert_eq!(rules_with_invalid_note_only(&broken).len(), 3);
}
