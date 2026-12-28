//! Which library rules the judge is shown, on the whole library with made-up findings. The switch
//! for the comparison of an app with its server plays no part here: the finder can report the rule
//! without it.

use camerata_rules::RuleSet;

use super::shortlist::RuleWords;
use super::tests::{library, row, selected};
use super::{invented_ids, SHORTLIST_SIZE};
use crate::app_server::stage::RULE;
use crate::onboard::SelectedRule;

async fn whole_library() -> RuleSet {
    let path = std::path::Path::new(camerata_rules::DEFAULT_CORPUS_PATH);
    let parked = crate::feature_flags::LanguageParking::all_but::<&str>(&[]);
    camerata_rules::load_corpus(path)
        .await
        .expect("the library loads")
        .parked_by(parked)
}

fn listed(corpus: &RuleSet, id: &str, headline: &str, selected: &[SelectedRule]) -> Vec<String> {
    listed_in(corpus, id, headline, selected, false)
}

fn listed_in(
    corpus: &RuleSet,
    id: &str,
    headline: &str,
    selected: &[SelectedRule],
    nothing_to_compare: bool,
) -> Vec<String> {
    let ids = invented_ids(&[row(id, "src/orders.ts", 4, headline)]);
    let list = RuleWords::of(corpus).shortlist(&ids[0], selected, nothing_to_compare);
    let list: Vec<String> = list.iter().map(|r| r.id_str().to_string()).collect();
    let others = list.iter().filter(|r| *r != RULE).count();
    assert!(others <= SHORTLIST_SIZE && list.len() <= SHORTLIST_SIZE + 1);
    list
}

#[tokio::test]
async fn the_app_and_server_rule_is_shown_for_a_contract_mismatch() {
    let corpus = whole_library().await;
    for headline in [
        "The list page reads a field that the endpoint nests one level deeper",
        "The orders screen calls an endpoint that doesn't exist",
        "The export button sends POST to a handler that only accepts GET",
        "The members page expects an array and the API returns an object",
    ] {
        for id in ["AI-ARCH-CONTRACT-MISMATCH", "AI-API-CONTRACT-MISMATCH"] {
            let list = listed(&corpus, id, headline, &[]);
            assert!(list.contains(&RULE.to_string()), "{headline}: {list:?}");
        }
    }
}

/// Told in the app's own words such a fault shares no word with the rule, so the rule has a place of
/// its own on the list wherever the inspection checks it and has a server. It takes no other
/// rule's.
#[tokio::test]
async fn the_app_and_server_rule_has_a_ninth_place_where_it_is_checked() {
    let corpus = whole_library().await;
    let ask = |rules: &[SelectedRule], nothing_to_compare| {
        let headline = "The invoice hook reads due_date, and due_on is what arrives";
        listed_in(
            &corpus,
            "AI-WRONG-DUE-DATE",
            headline,
            rules,
            nothing_to_compare,
        )
    };
    let without = ask(&[], false);
    assert!(!without.contains(&RULE.to_string()), "{without:?}");
    assert_eq!(without.len(), SHORTLIST_SIZE);
    let with = ask(&selected(&[RULE]), false);
    assert_eq!(with.len(), SHORTLIST_SIZE + 1);
    assert_eq!(with.last().map(String::as_str), Some(RULE));
    assert_eq!(with[..SHORTLIST_SIZE], without[..]);
    // An inspection without an app and a server has no such fault.
    assert_eq!(ask(&selected(&[RULE]), true), without);
}

/// The same from the ledger of the inspection, and the judge reads all nine.
#[tokio::test]
async fn the_ninth_rule_reaches_the_judge_unless_there_was_nothing_to_compare() {
    use crate::scan_ledger::{RuleTier, ScanLedger};
    let corpus = whole_library().await;
    let rows = [row(
        "AI-WRONG-DUE-DATE",
        "src/orders.ts",
        4,
        "The invoice hook reads due_date, and due_on is what arrives",
    )];
    let mut ledger = ScanLedger::new();
    ledger.record_rule(&rows[0].repo, RULE, RuleTier::Semantic, true, None, 1, 0);
    let shown = |ledger: &ScanLedger| {
        let mut block = super::RuleFitBlock::default();
        let rules = selected(&[RULE]);
        let items = super::settle_by_engine(&rows, &mut block, Some(&corpus), &rules, Some(ledger));
        items[0]
            .rules
            .iter()
            .map(|r| r.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&ledger).len(), SHORTLIST_SIZE + 1);
    let why = crate::app_server::NOTHING_TO_COMPARE.to_string();
    ledger.note_app_server_open(RULE, &rows[0].repo, why);
    let without = shown(&ledger);
    assert!(!without.contains(&RULE.to_string()), "{without:?}");
}

/// A long text shares a chance word with every finding, which is not to be about it.
#[tokio::test]
async fn a_rule_with_a_long_text_does_not_push_out_the_one_that_is_meant() {
    let corpus = whole_library().await;
    let headline = "find_singer says that it returns a Singer and returns None for an unknown \
                    number. Its callers check for None, so nothing crashes today.";
    let list = listed(&corpus, "AI-SINGER-HINT-THAT-HIDES-NONE", headline, &[]);
    assert!(
        list.contains(&"PYTHON-TYPE-HINTS-1".to_string()),
        "{list:?}"
    );
}

#[tokio::test]
async fn a_rule_that_the_finding_names_is_shown_also_by_its_old_name() {
    let corpus = whole_library().await;
    let of = |rule: &str| format!("The total is stale (see {rule}).");
    let list = listed(&corpus, "AI-STALE-TOTAL", &of("ARCH-IAC-1"), &[]);
    assert!(list.contains(&"ARCH-IAC-1".to_string()), "{list:?}");
    let old = of("INTEGRATION-EVENT-WIRING-1");
    let list = listed(&corpus, "AI-STALE-TOTAL", &old, &[]);
    let now = "ARCH-MESSAGE-BOTH-ENDS-1".to_string();
    assert!(list.contains(&now), "{list:?}");
}

/// Two rules use the finding's word once, one in a way that is right and one in a way that is always
/// wrong. All else is equal, and by its id the first would stand first.
#[test]
fn a_word_of_a_way_that_is_always_wrong_counts_more() {
    let option = |violates: bool, directive: &str| {
        let id = "ARCH-A-1";
        let template = camerata_rules::ruleset_with_unauthored_rule(id);
        let mut option = template.get_by_id(id).unwrap().options[0].clone();
        option.id = if violates { "wrong" } else { "right" }.to_string();
        option.violates = violates;
        option.label = String::new();
        option.directive = directive.to_string();
        option.why = String::new();
        option
    };
    let mut corpus = RuleSet::default();
    for (id, right, wrong) in [
        ("ARCH-A-1", "Refunds", "Ledger"),
        ("ARCH-B-1", "Ledger", "Refunds"),
    ] {
        let mut rule = camerata_rules::bare_rule(id, "api-layer");
        rule.title = "Every order has an owner".to_string();
        rule.options = vec![option(false, right), option(true, wrong)];
        corpus.push(rule);
    }
    let list = listed(&corpus, "AI-REFUNDS", "Something", &[]);
    assert_eq!(list, ["ARCH-B-1", "ARCH-A-1"]);
}

#[test]
fn a_rare_word_counts_more_than_one_that_many_rules_use() {
    let corpus = library(&[
        ("ARCH-A-1", "api-layer", "Every record has a record owner"),
        ("ARCH-B-1", "api-layer", "Every record has a history"),
        ("ARCH-C-1", "api-layer", "Every record has a label"),
        ("ARCH-D-1", "api-layer", "Refunds are checked"),
    ]);
    let list = listed(&corpus, "AI-ARCH-REFUNDS", "Something", &[]);
    assert_eq!(list[0], "ARCH-D-1");
    let nothing = listed(&corpus, "AI-ZEBRA", "Quokka", &selected(&["ARCH-A-1"]));
    assert!(nothing.is_empty(), "{nothing:?}");
}
