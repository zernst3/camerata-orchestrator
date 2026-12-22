//! #885: the agent finder's rule index figures have a ledger field of their own, beside the
//! finder's coverage block, instead of a line in the runner notes.

use super::*;

fn record(repo: &str, from_index: usize) -> FinderRuleIndexRecord {
    FinderRuleIndexRecord {
        repo: repo.to_string(),
        rules_asked: 10,
        not_applicable: 4,
        not_applicable_from_index: from_index,
        rules_text_not_given: 5,
    }
}

/// One record for each repository: a second record of the same repository replaces the first,
/// another repository gets its own. None of it lands in the runner notes.
#[test]
fn the_rule_index_figures_are_kept_once_for_each_repository() {
    let mut ledger = ScanLedger::new();
    ledger.record_finder_rule_index(record("acme/web", 1));
    ledger.record_finder_rule_index(record("acme/api", 2));
    ledger.record_finder_rule_index(record("acme/web", 3));
    assert_eq!(
        ledger.finder_rule_index(),
        &[record("acme/api", 2), record("acme/web", 3)]
    );
    assert!(ledger.runner_notes().is_empty());
}

/// The field round trips and is not written while empty. A ledger saved before it existed reads
/// back as having none.
#[test]
fn the_rule_index_field_round_trips_and_is_absent_while_empty() {
    let empty = serde_json::to_value(ScanLedger::new()).unwrap();
    assert!(empty.get("finder_rule_index").is_none(), "{empty:#}");
    let back: ScanLedger = serde_json::from_value(empty).unwrap();
    assert!(back.finder_rule_index().is_empty());

    let mut ledger = ScanLedger::new();
    ledger.record_finder_rule_index(record("acme/web", 3));
    let saved = serde_json::to_value(&ledger).unwrap();
    assert_eq!(
        saved["finder_rule_index"],
        serde_json::json!([{
            "repo": "acme/web",
            "rules_asked": 10,
            "not_applicable": 4,
            "not_applicable_from_index": 3,
            "rules_text_not_given": 5,
        }])
    );
    let back: ScanLedger = serde_json::from_value(saved).unwrap();
    assert_eq!(back.finder_rule_index(), &[record("acme/web", 3)]);
}

/// #1126: a record saved before the count existed reads back with none, so an older ledger
/// still loads.
#[test]
fn a_record_saved_before_the_text_count_reads_back_as_none() {
    let older = serde_json::json!({
        "repo": "acme/web",
        "rules_asked": 10,
        "not_applicable": 4,
        "not_applicable_from_index": 3,
    });
    let back: FinderRuleIndexRecord = serde_json::from_value(older).unwrap();
    assert_eq!(back.rules_text_not_given, 0);
    assert_eq!(back.not_applicable_from_index, 3);
}
