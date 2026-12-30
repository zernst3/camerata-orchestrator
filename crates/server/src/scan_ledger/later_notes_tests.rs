//! What is noted of a rule after it was recorded: the rule over all repositories says it too, also
//! when somebody has read it before.

use super::*;

const RULE: &str = "ARCH-TEST-NOTES-1";
const REPO: &str = "acme/one";

fn ledger() -> ScanLedger {
    let mut ledger = ScanLedger::new();
    ledger.record_rule(REPO, RULE, RuleTier::Architectural, true, None, 4, 0);
    assert!(ledger.rule(RULE).unwrap().verified_clean(), "the premise");
    ledger
}

#[test]
fn a_note_reaches_the_rule_over_all_repositories_after_it_was_read() {
    let mut open = ledger();
    open.note_app_server_open(RULE, REPO, "2 calls were not compared".to_string());
    let rule = open.rule(RULE).unwrap();
    assert!(!rule.verified_clean());
    let said = rule.app_server_open.as_deref().unwrap();
    assert!(said.contains("2 calls were not compared"), "{said}");

    let mut unfinished = ledger();
    unfinished.note_unfinished_check(RULE, REPO, "the check was ended early".to_string());
    let rule = unfinished.rule(RULE).unwrap();
    assert!(!rule.verified_clean());
    let said = rule.unfinished_check.as_deref().unwrap();
    assert!(said.contains("the check was ended early"), "{said}");

    let mut model = ledger();
    assert_eq!(model.rule(RULE).unwrap().model_took_part, Some(false));
    model.note_model_took_part(REPO, RULE, true);
    assert_eq!(model.rule(RULE).unwrap().model_took_part, Some(true));
}

/// One reason, and two kinds of gap: the reader is told on which repository a model worked.
#[test]
fn repositories_with_one_reason_are_told_apart_by_what_was_done_there() {
    let why = "the tool did not start";
    let mut ledger = ScanLedger::new();
    let tier = RuleTier::Deterministic;
    ledger.record_rule("acme/ran", RULE, tier, true, None, 4, 0);
    for repo in ["acme/model", "acme/nothing"] {
        ledger.record_rule(repo, RULE, tier, false, Some(why.to_string()), 0, 0);
    }
    ledger.note_model_took_part("acme/model", RULE, true);
    let said = ledger.rule(RULE).unwrap().partial_reason.clone().unwrap();
    assert!(
        said.contains(&format!("{IN_PART_ON}acme/model: {why}")),
        "{said}"
    );
    assert!(
        said.contains(&format!("{NOT_RUN_FOR}acme/nothing: {why}")),
        "{said}"
    );
}

/// A second pass over a repository says anew which files it left out; the other repositories keep
/// theirs.
#[test]
fn the_files_left_out_for_time_are_those_of_the_last_pass_of_each_repository() {
    let mut ledger = ScanLedger::new();
    ledger.record_left_out_for_time("acme/one", vec!["a.ts".to_string(), "b.ts".to_string()]);
    ledger.record_left_out_for_time("acme/two", vec!["c.ts".to_string()]);
    ledger.record_left_out_for_time("acme/one", vec!["b.ts".to_string()]);
    let left: Vec<(&str, &str)> = ledger
        .left_out_for_time()
        .iter()
        .map(|f| (f.repo.as_str(), f.path.as_str()))
        .collect();
    assert_eq!(left, [("acme/two", "c.ts"), ("acme/one", "b.ts")]);
}

#[test]
fn only_a_check_that_was_switched_off_says_that_the_checks_were() {
    let after = |why: &str| {
        let mut ledger = ScanLedger::new();
        let why = Some(why.to_string());
        ledger.record_rule(REPO, RULE, RuleTier::Deterministic, false, why, 0, 0);
        ledger.record_rule(REPO, "OTHER-1", RuleTier::Deterministic, true, None, 1, 0);
        ledger.deterministic_deselected()
    };
    assert!(after(DETERMINISTIC_DESELECTED_REASON));
    assert!(!after("the tool did not start"));
}

/// A rule left out for its language that the engine was never handed is still said to be left out.
#[test]
fn a_parked_rule_that_is_added_later_is_recorded_beside_the_others() {
    let parked = "GO-HANDLER-SERVICE-REPOSITORY-1";
    let mut corpus = camerata_rules::RuleSet::default();
    corpus.push(camerata_rules::bare_rule(parked, "go"));
    let none: [&str; 0] = [];
    let corpus = corpus.parked_by(crate::feature_flags::LanguageParking::all_but(&none));
    let picked = |repo: &str| crate::onboard::SelectedRule {
        id: parked.to_string(),
        directive: String::new(),
        repos: vec![repo.to_string()],
    };
    let mut ledger = ScanLedger::new();
    let first = crate::parked_rules::ParkedRules::of_run(&[picked("acme/one")], Some(&corpus));
    ledger.record_parked_rules(first);
    ledger.add_parked_rules(&[picked("acme/two")], Some(&corpus));
    let kept = ledger.parked_rules();
    let repos: Vec<&[String]> = kept.not_run.iter().map(|r| r.repos.as_slice()).collect();
    assert_eq!(repos, [["acme/one"], ["acme/two"]]);
    assert_eq!(kept.not_run_lines("acme/two").len(), 1);
}
