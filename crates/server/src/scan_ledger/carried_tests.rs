//! What a rule says after some or none of its files were read again (#1798).

use super::super::{CellState, RuleLedgerEntry};
use super::*;

const RULE: &str = "SYN-RULE-1";
const REPO: &str = "acme/app";
const NO_FILES: &str = "no python files matched this inspection's file set";

fn ran() -> RuleJudgment {
    RuleJudgment {
        ran: true,
        ..RuleJudgment::default()
    }
}

fn not_applicable() -> RuleJudgment {
    RuleJudgment {
        not_applicable: true,
        ..ran()
    }
}

fn not_a_problem() -> RuleJudgment {
    RuleJudgment {
        not_a_problem: true,
        ..ran()
    }
}

fn no_files() -> RuleJudgment {
    RuleJudgment {
        skip_reason: Some(NO_FILES.to_string()),
        ..RuleJudgment::default()
    }
}

fn partly() -> RuleJudgment {
    RuleJudgment {
        partial_reason: Some("no answer for 2 parts".to_string()),
        ..ran()
    }
}

/// The entry after `earlier` was joined with `now`, the judgment of the files read again.
fn after(earlier: &RuleJudgment, now: &RuleJudgment) -> RuleLedgerEntry {
    let mut ledger = ScanLedger::new();
    if now.not_applicable {
        ledger.note_not_applicable_rule(REPO, RULE);
    }
    if now.not_a_problem {
        ledger.note_not_a_problem_rule(REPO, RULE);
    }
    let why = now.skip_reason.clone();
    ledger.record_rule(REPO, RULE, RuleTier::Semantic, now.ran, why, 1, 0);
    let read = RuleJudgment::of(ledger.rule_for_repo(RULE, REPO).unwrap());
    let joined = earlier.with_files_read_again(&read, false);
    ledger.carry_judgment(REPO, RULE, &joined, Some("0123456789abcdef"));
    // A tool that reports after the model does not undo it.
    ledger.correct_rule_after_external_pass(REPO, RULE, joined.ran, joined.skip_reason, 0);
    ledger.rule_for_repo(RULE, REPO).unwrap().clone()
}

fn reason(entry: &RuleLedgerEntry) -> String {
    match entry.cell_state() {
        CellState::NotReviewed { reason } => reason,
        other => panic!("expected a rule not shown clean, got {other:?}"),
    }
}

#[test]
fn a_clean_rule_stays_clean_where_nothing_new_was_found() {
    for now in [ran(), not_applicable(), no_files()] {
        let entry = after(&ran(), &now);
        assert_eq!(entry.cell_state(), CellState::Clean, "{now:?}");
        assert!(entry.verified_clean(), "{now:?}");
    }
}

#[test]
fn a_rule_that_did_not_apply_is_not_clean_because_the_changed_files_are() {
    for now in [not_applicable(), no_files()] {
        let entry = after(&not_applicable(), &now);
        assert!(
            matches!(entry.cell_state(), CellState::NotApplicable { .. }),
            "{now:?}: {entry:?}"
        );
    }
    let entry = after(&not_applicable(), &ran());
    assert_eq!(
        reason(&entry),
        "no problem was found, and what the inspection of commit 0123456 says of the files that \
         have not changed since does not show that they keep the rule"
    );
    assert!(!entry.verified_clean());
    assert!(!entry.not_checked_in_full(), "every file was looked at");
    assert!(entry.looked_at_and_not_clean());
}

#[test]
fn a_rule_judged_not_a_problem_stays_so() {
    for (earlier, now) in [
        (not_a_problem(), ran()),
        (not_a_problem(), not_applicable()),
        (not_a_problem(), no_files()),
        (ran(), not_a_problem()),
        (not_applicable(), not_a_problem()),
    ] {
        let entry = after(&earlier, &now);
        assert!(entry.judged_not_a_problem, "{earlier:?} {now:?}");
        assert!(!entry.verified_clean(), "{earlier:?} {now:?}");
        assert!(entry.looked_at_and_not_clean(), "{earlier:?} {now:?}");
    }
}

#[test]
fn a_rule_without_files_before_is_judged_on_the_files_it_has_now() {
    assert!(after(&no_files(), &ran()).verified_clean());
    let still_none = after(&no_files(), &no_files());
    assert_eq!(
        still_none.cell_state(),
        CellState::NotApplicable {
            reason: NO_FILES.to_string()
        }
    );
}

#[test]
fn a_partly_checked_rule_stays_partly_checked_with_its_reason() {
    let earlier = partly();
    for now in [ran(), not_applicable(), no_files()] {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(REPO, RULE, RuleTier::Semantic, true, None, 1, 0);
        let joined = earlier.with_files_read_again(&now, false);
        ledger.carry_judgment(REPO, RULE, &joined, None);
        let entry = ledger.rule_for_repo(RULE, REPO).unwrap();
        assert_eq!(
            entry.partial_reason.as_deref(),
            Some("no answer for 2 parts"),
            "{now:?}"
        );
        assert!(entry.not_checked_in_full(), "{now:?}");
    }
    // The same reason is said once, another one beside it.
    let both = earlier.with_files_read_again(&partly(), false);
    assert_eq!(both.partial_reason, earlier.partial_reason);
}

/// An inspection saved before the judgments were kept: a gap with its reason, however well the
/// files read again came out.
#[test]
fn a_rule_without_a_recorded_judgment_says_so_and_is_never_clean() {
    for now in [ran(), not_applicable(), not_a_problem(), no_files()] {
        let entry = after(&RuleJudgment::not_recorded(), &now);
        assert_eq!(reason(&entry), format!("not fully checked: {NOT_RECORDED}"));
        assert!(!entry.verified_clean());
        assert!(entry.not_checked_in_full());
        // It stays that until the files are read.
        let again = RuleJudgment::of(&entry).with_files_read_again(&ran(), false);
        assert_eq!(again.open(), Some(CarriedOpen::NotRecorded));
    }
    let mut ledger = ScanLedger::new();
    ledger.record_rule("acme/lib", RULE, RuleTier::Semantic, true, None, 1, 0);
    ledger.carry_judgment(REPO, RULE, &RuleJudgment::not_recorded(), None);
    assert_eq!(ledger.excluded_rules(), [(RULE, NOT_RECORDED)]);
    assert!(ledger.healthy_rule_ids().is_empty());
}

#[test]
fn a_convention_no_row_records_any_more_is_not_clean() {
    let earlier = RuleJudgment {
        convention: true,
        ..ran()
    };
    let lost = earlier.with_files_read_again(&ran(), false);
    assert_eq!(lost.open(), Some(CarriedOpen::NotCleanBefore));
    let kept = earlier.with_files_read_again(&ran(), true);
    assert_eq!(kept.open(), None);
}

/// The review of the changed files stopped before it began: what the earlier one said of the other
/// files does not make the rule clean.
#[test]
fn a_rule_whose_changed_files_were_not_reviewed_is_not_clean() {
    let stopped = RuleJudgment {
        skip_reason: Some("the inspection reached its spending limit".to_string()),
        ..RuleJudgment::default()
    };
    for earlier in [ran(), not_a_problem(), partly()] {
        let entry = after(&earlier, &stopped);
        assert!(!entry.ran, "{earlier:?}");
        assert_eq!(entry.skip_reason, stopped.skip_reason, "{earlier:?}");
        assert!(!entry.verified_clean(), "{earlier:?}");
        assert!(entry.not_checked_in_full(), "{earlier:?}");
    }
}

/// Only a rule that was looked at in the whole repository can be "looked at and not clean".
#[test]
fn a_gap_in_the_check_is_never_looked_at_and_not_clean() {
    let whole = || after(&ran(), &not_a_problem());
    assert!(whole().looked_at_and_not_clean());
    let with = |change: fn(&mut RuleLedgerEntry)| {
        let mut entry = whole();
        change(&mut entry);
        entry.looked_at_and_not_clean()
    };
    assert!(!with(|e| e.ran = false));
    assert!(!with(|e| e.partial_reason = Some("no answer".to_string())));
    assert!(!with(
        |e| e.unfinished_check = Some("ended early".to_string())
    ));
    assert!(!with(|e| e.not_applicable = true));
    assert!(!with(|e| e.carried = RuleJudgment::not_recorded().carried));
    // Clean is not "not clean".
    assert!(!with(|e| e.judged_not_a_problem = false));
}

/// A judgment on a rule the new run has no entry for, and on one of our own check.
#[test]
fn a_carried_judgment_says_why_a_rule_did_not_run_and_never_unsays_a_check() {
    let mut ledger = ScanLedger::new();
    ledger.carry_judgment(REPO, RULE, &no_files(), None);
    let entry = ledger.rule_for_repo(RULE, REPO).unwrap();
    assert_eq!(entry.skip_reason.as_deref(), Some(NO_FILES));
    assert_eq!((entry.files_evaluated, entry.findings_emitted), (0, 0));

    let mut ledger = ScanLedger::new();
    let own = Some("the check was switched off".to_string());
    ledger.record_rule(REPO, RULE, RuleTier::Semantic, false, own.clone(), 0, 0);
    ledger.carry_judgment(REPO, RULE, &no_files(), None);
    assert_eq!(ledger.rule_for_repo(RULE, REPO).unwrap().skip_reason, own);

    for (judgment, model) in [(no_files(), false), (ran(), true)] {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(REPO, RULE, RuleTier::Architectural, true, None, 5, 0);
        ledger.carry_judgment(REPO, RULE, &judgment, None);
        let entry = ledger.rule_for_repo(RULE, REPO).unwrap();
        assert!(entry.ran, "{judgment:?}");
        assert_eq!(entry.skip_reason, None, "{judgment:?}");
        assert_eq!(entry.model_took_part, Some(model), "{judgment:?}");
    }
}

/// A rule nobody gave a reason for says that much; a check of our own has none to give for the
/// model.
#[test]
fn a_judgment_of_a_rule_that_did_not_run_keeps_a_reason() {
    let of = |tier| {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(REPO, RULE, tier, false, None, 0, 0);
        RuleJudgment::of(ledger.rule_for_repo(RULE, REPO).unwrap()).skip_reason
    };
    let unsaid = crate::scan_ledger::NOT_RUN_PLACEHOLDER;
    assert_eq!(of(RuleTier::Semantic).as_deref(), Some(unsaid));
    assert_eq!(of(RuleTier::Architectural), None);
}

/// Two repositories whose judgments come from two inspections: the rule names neither commit.
#[test]
fn a_rule_over_all_repositories_names_a_commit_only_when_it_is_the_same() {
    let whole = |second: &str| {
        let mut ledger = ScanLedger::new();
        ledger.carry_judgment(REPO, RULE, &not_applicable(), Some("first"));
        ledger.carry_judgment(
            "acme/lib",
            RULE,
            &RuleJudgment::not_recorded(),
            Some(second),
        );
        ledger.rule(RULE).unwrap().carried.clone().unwrap()
    };
    assert_eq!(whole("first").from.as_deref(), Some("first"));
    assert_eq!(whole("second").from, None);
    assert_eq!(whole("second").open, Some(CarriedOpen::NotRecorded));
}

/// A judgment carried on twice names the commit it was made at.
#[test]
fn a_judgment_keeps_the_commit_it_was_made_at() {
    let mut ledger = ScanLedger::new();
    ledger.carry_judgment(REPO, RULE, &not_applicable(), Some("first"));
    let once = RuleJudgment::of(ledger.rule_for_repo(RULE, REPO).unwrap());
    let mut next = ScanLedger::new();
    next.carry_judgment(REPO, RULE, &once, Some("second"));
    let entry = next.rule_for_repo(RULE, REPO).unwrap();
    assert_eq!(
        entry.carried.as_ref().unwrap().from.as_deref(),
        Some("first")
    );
}

/// The model's part of a rule one of our own checks also ran: that check runs again by itself.
#[test]
fn a_rule_of_our_own_check_carries_the_models_part_only() {
    let mut ledger = ScanLedger::new();
    ledger.record_rule(REPO, RULE, RuleTier::Architectural, true, None, 5, 2);
    let without_model = RuleJudgment::of(ledger.rule_for_repo(RULE, REPO).unwrap());
    assert!(!without_model.ran);
    assert!(without_model.with_files_read_again(&ran(), false).ran);
    ledger.record_rule(REPO, RULE, RuleTier::Semantic, true, None, 5, 0);
    assert!(RuleJudgment::of(ledger.rule_for_repo(RULE, REPO).unwrap()).ran);
}

/// A ledger and a manifest from before the field load, and a judgment survives the round trip.
#[test]
fn a_saved_entry_without_the_field_loads() {
    let mut ledger = ScanLedger::new();
    ledger.record_rule(REPO, RULE, RuleTier::Semantic, true, None, 1, 0);
    let entry = ledger.rule_for_repo(RULE, REPO).unwrap();
    let json = serde_json::to_value(entry).unwrap();
    assert!(json.get("carried").is_none(), "not written: {json}");
    let back: RuleLedgerEntry = serde_json::from_value(json).unwrap();
    assert_eq!(&back, entry);
    let judgment = RuleJudgment::not_recorded();
    let text = serde_json::to_string(&judgment).unwrap();
    assert_eq!(
        serde_json::from_str::<RuleJudgment>(&text).unwrap(),
        judgment
    );
}
