//! What an export keeps of a decision, and what the small texts of a package say in each case.

use super::*;
use crate::review_view::test_support::{row, sealed};
use crate::scan_ledger::RuleTier;

const RULE: &str = "ACME-FIRST-1";
const FLOOR: &str = "SEC-NO-HARDCODED-SECRETS-1";

fn ruled_out() -> DispositionWire {
    DispositionWire {
        state: "FalsePositive".to_string(),
        reason: "It is a sample".to_string(),
        bucket: String::new(),
        confirmed_by_client: false,
    }
}

/// A repository outside GitHub gets a shorter name in the package. A saved row without a key of its
/// own is found by its place, which holds that name: its decision stays with it all the same.
#[test]
fn a_decision_stays_with_its_row_when_the_repository_gets_a_shorter_name() {
    let mut f = row(RULE, "src/a.ts", 7, "high");
    f.repo = "non_github/orders".to_string();
    f.site_key = String::new();
    let mut report = crate::release_gate::tests::scan_report();
    report.repos = vec![f.repo.clone()];
    report.findings = vec![f.clone()];
    let wires = HashMap::from([(finding_key(&f), ruled_out())]);
    let reviewed = ReviewedReport::unreviewed(&report.seal(), &wires);
    let options = ReportOptions::default();
    let (short, _) = reviewed.with_client_repo_names(&options).unwrap().unwrap();
    let row = &short.report().findings[0];
    assert_eq!(row.repo, "orders");
    assert!(super::ruled_out(short.dispositions(), row));
}

/// What came of a rule is worked out once and kept. Decisions that come later change it.
#[test]
fn the_result_of_a_rule_follows_a_decision_that_comes_later() {
    let f = row(RULE, "src/a.ts", 7, "high");
    let repo = f.repo.clone();
    let report = sealed(vec![f], |report| {
        let tier = RuleTier::Architectural;
        report
            .ledger
            .record_rule(&repo, RULE, tier, true, None, 4, 1);
    });
    let result = |r: &ReviewedReport| r.rule_outcomes().get(RULE).unwrap().result;
    let reviewed = ReviewedReport::unreviewed(&report, &HashMap::new());
    assert_eq!(result(&reviewed), rule_results::RuleResult::Found);
    let wires = HashMap::from([(finding_key(&report.findings[0]), ruled_out())]);
    let later = reviewed.with_legacy_dispositions(wires);
    assert_ne!(result(&later), rule_results::RuleResult::Found);
}

/// The advice says what the file is: names and values, a text, or code.
#[test]
fn each_kind_of_file_gets_the_words_for_it() {
    let at = |path: &str| {
        let text = format!("Change the code at {path} to read it from there.");
        kind_of_file::for_the_kind_of_file(path, &text)
    };
    for values in [".env", "app/.env.local", "deploy/prod.env"] {
        assert!(
            at(values).contains("which is a file of settings"),
            "{values}"
        );
    }
    for text in ["docs/a.md", "README", "app/TODO"] {
        assert!(at(text).contains("which is a text file"), "{text}");
    }
    for code in ["Dockerfile", "src/env.ts", "notes.ts"] {
        assert!(at(code).starts_with("Change the code at "), "{code}");
    }
    assert!(at("app/settings.yml").starts_with("Change app/settings.yml"));
}

/// Without a producer on the row and without a ledger: a finding of a rule our code answers is
/// ours, unless a model rated it or wrote it. "needs-review" is no rating.
#[test]
fn a_row_with_no_producer_is_ours_only_when_nothing_says_a_model() {
    let ways = how_checked::WaysChecked::of(&crate::scan_ledger::ScanLedger::new());
    let of = |rule: &str, confidence: Option<&str>| {
        let mut f = row(rule, "src/a.ts", 7, "high");
        f.captures.remove(crate::onboard::PRODUCED_TIER_CAPTURE);
        f.confidence = confidence.map(str::to_string);
        ways.provenance(&f)
    };
    let ours = crate::onboard::AUDIT_RULES[0];
    assert_eq!(of(ours, None), how_checked::DETERMINISTIC);
    assert_eq!(of(ours, Some("needs-review")), how_checked::DETERMINISTIC);
    assert_eq!(of(ours, Some("high")), how_checked::MODEL);
    assert_eq!(of(RULE, None), how_checked::MODEL);
}

/// A rule of an old run whose candidates a model may have judged: our code found them for sure,
/// so it is named beside whoever wrote the rows.
#[test]
fn a_rule_whose_candidates_come_from_code_names_the_code() {
    use crate::xlsx_export::vocabulary as v;
    let rule = camerata_checks::clone_rules::RULE_IDS[0];
    let mut ledger = crate::scan_ledger::ScanLedger::new();
    ledger.record_rule("acme/app", rule, RuleTier::Architectural, true, None, 4, 1);
    // The run was saved before the ledger said whether a model took part.
    let mut saved = serde_json::to_value(&ledger).unwrap();
    let field = "model_took_part";
    let entry = saved["rules"][0].as_object_mut().unwrap();
    assert!(entry.remove(field).is_some(), "the premise: {entry:?}");
    let ledger = serde_json::from_value(saved).unwrap();
    let ways = how_checked::WaysChecked::of(&ledger);
    let both = [v::SOURCE_DETERMINISTIC, v::SOURCE_MODEL_REVIEWED].join(", ");
    assert_eq!(ways.label(rule, [how_checked::MODEL]), both);
    assert_eq!(ways.label(rule, []), v::HOW_NOT_RECORDED);
}

/// The line on a part of the inspection that did not finish starts like a sentence.
#[test]
fn a_part_that_did_not_finish_is_named_like_a_sentence() {
    let failed: Vec<crate::ai_audit::FailedPass> = serde_json::from_value(serde_json::json!([
        {"pass": "calibration", "repo": "acme/app", "reason": "no answer"}
    ]))
    .expect("a saved failed part");
    let ledger = crate::scan_ledger::ScanLedger::new();
    let line = |internal| marking::failed_pass_disclosures(&failed, &ledger, internal);
    assert_eq!(line(false), ["Calibration for acme/app: did not complete."]);
    let own = "Calibration for acme/app: not computed, pass failed (no answer).";
    assert_eq!(line(true), [own]);
}

/// A rule left out because the checks by code were off is listed as such, and no other is.
#[test]
fn only_a_rule_left_out_with_the_checks_by_code_counts_as_deselected() {
    let listed = |why: &str| {
        let mut report = crate::release_gate::tests::scan_report();
        let (tier, why) = (RuleTier::Deterministic, Some(why.to_string()));
        report.ledger = crate::scan_ledger::ScanLedger::new();
        report
            .ledger
            .record_rule("acme/app", FLOOR, tier, false, why, 0, 0);
        classification::deselected_rules_listed(&report)
    };
    assert!(listed(crate::scan_ledger::DETERMINISTIC_DESELECTED_REASON));
    assert!(!listed("the tool did not start"));
}

/// A report with no problem and a rule that was not checked in full says that there may be one.
#[test]
fn a_report_with_no_problem_names_the_rules_that_were_not_finished() {
    let of = |rows: usize, gaps: usize| {
        let mut counts = ReportCounts::default();
        counts.rows.total = rows;
        counts.other.rules_with_gap = gaps;
        counts_prose::narrative(&counts, ReviewState::Raw)
    };
    let hedge = "not fully checked, so there may be problems this report does not show";
    // With no row at all, and with rows that are no problem.
    for rows in [0, 1] {
        assert!(!of(rows, 0).contains(hedge), "{}", of(rows, 0));
        let one = of(rows, 1);
        assert!(one.contains(&format!(" 1 rule was {hedge}")), "{one}");
        let two = of(rows, 2);
        assert!(two.contains(&format!(" 2 rules were {hedge}")), "{two}");
    }
}
