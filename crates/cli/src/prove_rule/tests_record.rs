//! What the kept results add up to.

use super::judge::{Discarded, FiledBy, Judgement, Place, Verdict};
use super::record::{standing, Entry, Side, Standing, Usage};
use super::report::{status_text, text};
use super::{Outcome, RuleOutcome, StatusLine};

fn entry(verdict: Verdict) -> Entry {
    Entry {
        at: "2026-12-01T10:00:00Z".to_string(),
        rule: "ACME-ONE-1".to_string(),
        rule_hash: "text-1".to_string(),
        case_hash: "case-1".to_string(),
        control: false,
        models: vec!["finder: model-a".to_string()],
        backend: "api".to_string(),
        efficiency: None,
        build: "build-1".to_string(),
        sides: Vec::new(),
        usage: Usage::none(),
        judgement: Judgement {
            verdict,
            found_severity: None,
            filed_by: None,
            held: None,
            wrong: Vec::new(),
            others: Vec::new(),
            discarded: Vec::new(),
            skipped: None,
            not_judged: Vec::new(),
        },
    }
}

fn now(entries: &[Entry]) -> Standing {
    standing(entries, "text-1", "case-1")
}

fn not_proven(passed: usize) -> Standing {
    Standing::NotProven { passed, needed: 3 }
}

#[test]
fn three_of_three_prove_a_rule_and_a_failure_starts_again() {
    use Verdict::{Failed, Passed};
    assert_eq!(now(&[]), Standing::NoResult);
    let all = |v: &[Verdict]| now(&v.iter().map(|v| entry(*v)).collect::<Vec<_>>());
    assert_eq!(all(&[Passed, Passed]), not_proven(2));
    assert_eq!(all(&[Passed, Passed, Passed]), Standing::Proven);
    assert_eq!(all(&[Failed, Passed, Passed, Passed]), Standing::Proven);
    assert_eq!(all(&[Passed, Passed, Failed, Passed]), not_proven(1));
    assert_eq!(all(&[Passed, Passed, Passed, Failed]), not_proven(0));
}

#[test]
fn control_runs_and_repetitions_not_judged_count_for_nothing() {
    let mut control = entry(Verdict::NotFound);
    control.control = true;
    assert_eq!(now(std::slice::from_ref(&control)), Standing::NoResult);
    let pass = || entry(Verdict::Passed);
    let entries = [pass(), control, pass(), entry(Verdict::NotJudged), pass()];
    assert_eq!(now(&entries), Standing::Proven);
}

#[test]
fn a_changed_rule_text_or_case_makes_the_proof_out_of_date() {
    let three = vec![entry(Verdict::Passed); 3];
    let changed = |c: &str| Standing::OutOfDate {
        changed: c.to_string(),
    };
    assert_eq!(
        standing(&three, "text-2", "case-1"),
        changed("the rule text")
    );
    assert_eq!(standing(&three, "text-1", "case-2"), changed("the case"));
    // Results of the older text do not count for the new one.
    let mut mixed = three;
    mixed[2].rule_hash = "text-2".to_string();
    assert_eq!(standing(&mixed, "text-2", "case-1"), not_proven(1));
}

#[test]
fn other_models_or_another_backend_start_again_and_another_build_does_not() {
    let mut entries = vec![entry(Verdict::Passed); 3];
    entries[2].build = "build-2".to_string();
    assert_eq!(now(&entries), Standing::Proven);
    entries[2].models = vec!["finder: model-b".to_string()];
    assert_eq!(now(&entries), not_proven(1));
    entries[2] = entry(Verdict::Passed);
    entries[2].backend = "cli".to_string();
    assert_eq!(now(&entries), not_proven(1));
}

#[test]
fn passes_under_other_efficiency_settings_do_not_add_up() {
    let under = |terse: bool| -> Entry {
        let mut kept = serde_json::to_value(entry(Verdict::Passed)).expect("an entry");
        let settings = camerata_server::efficiency::EfficiencyConfig {
            terse_output: terse,
            ..Default::default()
        };
        kept["efficiency"] = serde_json::to_value(settings).expect("settings");
        serde_json::from_value(kept).expect("an entry")
    };
    let mixed = [under(true), under(true), under(false)];
    assert_eq!(now(&mixed), not_proven(1));
    assert_eq!(
        now(&[under(false), under(false), under(false)]),
        Standing::Proven
    );
}

#[test]
fn a_fault_that_was_held_for_review_starts_the_count_again() {
    let held: Verdict = serde_json::from_str("\"found_but_held\"").expect("a verdict");
    let pass = || entry(Verdict::Passed);
    assert_eq!(now(&[pass(), pass(), entry(held)]), not_proven(0));
}

#[test]
fn a_held_fault_and_a_thrown_out_row_are_said_with_their_reasons() {
    let mut kept = entry(Verdict::FoundButHeld);
    kept.judgement.found_severity = Some("high".to_string());
    kept.judgement.filed_by = Some(FiledBy::TheRuleFitJudge);
    kept.judgement.held = Some("the quoted code was not found".to_string());
    kept.judgement.discarded = vec![Discarded {
        place: Place {
            side: "fault".to_string(),
            at: "acme-one/a.py:7".to_string(),
            severity: "low".to_string(),
            rule: "ACME-ONE-1".to_string(),
            on: "elsewhere".to_string(),
        },
        reason: "its headline is a placeholder".to_string(),
    }];
    let listed = status_text(&[StatusLine {
        rule: "ACME-ONE-1".to_string(),
        standing: not_proven(0),
        newest: Some(kept.clone()),
        control: None,
        usage: Usage::none(),
    }]);
    let held = "found, but held for review: the quoted code was not found";
    assert!(listed.contains(held), "{listed}");
    let said = text(&Outcome {
        control: false,
        estimate_usd: 1.0,
        limit_usd: 2.0,
        rules: vec![RuleOutcome {
            rule: "ACME-ONE-1".to_string(),
            runs: vec![kept],
            usage: Usage::none(),
            standing: not_proven(0),
        }],
        usage: Usage::none(),
        stopped: None,
        not_kept: Vec::new(),
        exit_code: 1,
    });
    for part in [
        held,
        "assigned to the rule by the rule fit judge",
        "acme-one/a.py:7",
        "its headline is a placeholder",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
}

#[test]
fn a_rule_read_in_two_parts_or_beside_others_was_not_read_alone() {
    let mut side = Side {
        side: "fault".to_string(),
        parts: [("acme-one".to_string(), 1), ("acme-two".to_string(), 1)].into(),
        only_rule: true,
        usage: Usage::none(),
    };
    assert!(side.alone_in_one_part());
    side.only_rule = false;
    assert!(!side.alone_in_one_part());
    side.only_rule = true;
    side.parts.insert("acme-two".to_string(), 2);
    assert!(!side.alone_in_one_part());
    side.parts.clear();
    assert!(!side.alone_in_one_part(), "nothing was recorded");
}
