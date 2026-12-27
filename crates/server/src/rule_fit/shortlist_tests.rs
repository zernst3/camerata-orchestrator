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
    let ids = invented_ids(&[row(id, "src/orders.ts", 4, headline)]);
    let list = RuleWords::of(corpus).shortlist(&ids[0], selected);
    assert!(list.len() <= SHORTLIST_SIZE, "{list:?}");
    list.iter().map(|r| r.id_str().to_string()).collect()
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

/// Told in the app's own words such a fault shares no word with the rule, so the rule has a place on
/// the list wherever the inspection checks it.
#[tokio::test]
async fn the_app_and_server_rule_is_always_shown_where_it_is_checked() {
    let corpus = whole_library().await;
    let ask = |rules: &[SelectedRule]| {
        let headline = "The invoice hook reads due_date, and due_on is what arrives";
        listed(&corpus, "AI-WRONG-DUE-DATE", headline, rules)
    };
    let without = ask(&[]);
    assert!(!without.contains(&RULE.to_string()), "{without:?}");
    let with = ask(&selected(&[RULE]));
    assert_eq!(with.len(), SHORTLIST_SIZE);
    assert_eq!(with.last().map(String::as_str), Some(RULE));
    assert_eq!(with[..SHORTLIST_SIZE - 1], without[..SHORTLIST_SIZE - 1]);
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
