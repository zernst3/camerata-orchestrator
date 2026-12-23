use super::*;

use crate::ai_audit::RuleRecommendation;
use crate::onboard::ScanReport;

const RULE: &str = "ACME-CHOICE-1";

fn map(entries: &[(&str, &str)]) -> HashMap<String, String> {
    entries
        .iter()
        .map(|(rule, option)| (rule.to_string(), option.to_string()))
        .collect()
}

/// A report of `repos`, each run with the options beside it.
fn ran_with(repos: &[(&str, &[(&str, &str)])]) -> ScanReport {
    let names: Vec<String> = repos.iter().map(|(repo, _)| repo.to_string()).collect();
    let mut report = ScanReport::gated(&names);
    for (repo, options) in repos {
        report
            .ledger
            .record_rule_options(recorded(repo, &map(options), None));
    }
    report
}

#[test]
fn the_exports_read_the_options_of_the_run_and_not_the_saved_ones() {
    let report = ran_with(&[("me/one", &[(RULE, "b")]), ("me/two", &[(RULE, "b")])]);
    // Nothing is saved before onboarding is completed, and something else can be saved later.
    for saved in [map(&[]), map(&[(RULE, "c")])] {
        let options = for_report(&report, &saved);
        assert_eq!(of(&options, "me/one", RULE), Some("b"));
        assert_eq!(of(&options, "Me/Two", "acme-choice-1"), Some("b"));
        assert_eq!(of(&options, "", RULE), Some("b"));
    }
    // A run with the default says so, whatever is saved now.
    let report = ran_with(&[("me/one", &[])]);
    let options = for_report(&report, &map(&[(RULE, "c")]));
    assert_eq!(of(&options, "me/one", RULE), None);
}

#[test]
fn each_repository_keeps_the_option_it_was_inspected_with() {
    let report = ran_with(&[("me/one", &[(RULE, "b")]), ("me/two", &[])]);
    let options = for_report(&report, &map(&[]));
    assert_eq!(of(&options, "me/one", RULE), Some("b"));
    assert_eq!(of(&options, "me/two", RULE), None);
    assert_eq!(
        of(&options, "", RULE),
        None,
        "no one option for a row of no repository"
    );
}

#[test]
fn an_inspection_from_before_the_record_uses_the_saved_options() {
    let report = ScanReport::gated(&["me/one".to_string()]);
    let options = for_report(&report, &map(&[(RULE, "c")]));
    assert_eq!(of(&options, "me/one", RULE), Some("c"));
}

#[test]
fn a_recommendation_counts_once_it_is_accepted_or_the_rule_was_judged_under_it_again() {
    let mut report = ran_with(&[("me/one", &[]), ("me/two", &[])]);
    let recommend = |repo: &str, option: &str, operator_chosen: bool| RuleRecommendation {
        repo: repo.to_string(),
        rule_id: RULE.to_string(),
        recommended_option_id: option.to_string(),
        operator_chosen,
        ..RuleRecommendation::default()
    };
    report.recommendations_by_repo = vec![
        recommend("me/one", "b", false),
        recommend("me/two", "", false),
    ];
    assert_eq!(of(&for_report(&report, &map(&[])), "me/one", RULE), None);
    let accepted = for_report(&report, &map(&[(RULE, "b")]));
    assert_eq!(of(&accepted, "me/one", RULE), Some("b"));
    assert_eq!(of(&accepted, "me/two", RULE), None);
    report.recommendations_by_repo[0] = recommend("me/one", "c", true);
    let judged_again = for_report(&report, &map(&[]));
    assert_eq!(of(&judged_again, "me/one", RULE), Some("c"));
}

#[test]
fn the_record_leaves_out_the_defaults() {
    let mut corpus = camerata_rules::RuleSet::default();
    let mut rule = camerata_rules::bare_rule(RULE, "universal");
    rule.default_option = Some("a".to_string());
    corpus.push(rule);
    let options = map(&[(RULE, "a"), ("ACME-OTHER-1", "x")]);
    let kept = recorded("me/one", &options, Some(&corpus));
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(kept[0].rule_id, "ACME-OTHER-1");
}
