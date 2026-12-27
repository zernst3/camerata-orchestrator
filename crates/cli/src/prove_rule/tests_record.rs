//! What the kept results add up to.

use super::judge::{Discarded, FiledBy, Judgement, Place, Rated, Rating, Verdict, Words};
use super::record::{
    of_case, of_rule, standing, CaseResult, Entry, SeverityProof, Side, Standing, Usage,
};
use super::report::{status_text, text};
use super::{exit_code_of, CaseStatus, Outcome, RuleOutcome, StatusLine};
use crate::arch_proof::key::{Accepted, Severity};

fn entry(verdict: Verdict) -> Entry {
    Entry {
        at: "2026-12-01T10:00:00Z".to_string(),
        rule: "ACME-ONE-1".to_string(),
        case: String::new(),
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
            shared_with: None,
            ai_severity: None,
            rating: None,
            filed_by: None,
            held: None,
            found: Vec::new(),
            also_at: Vec::new(),
            wrong: Vec::new(),
            others: Vec::new(),
            discarded: Vec::new(),
            not_assessed: Vec::new(),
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
            words: None,
        },
        reason: "its headline is a placeholder".to_string(),
    }];
    let one = CaseResult {
        case: String::new(),
        accepted: Accepted::default(),
        standing: not_proven(0),
        severity: SeverityProof::NoCase,
        settings: None,
    };
    let listed = status_text(&[StatusLine {
        rule: "ACME-ONE-1".to_string(),
        standing: not_proven(0),
        severity: SeverityProof::NoCase,
        cases: vec![CaseStatus {
            result: one.clone(),
            newest: Some(kept.clone()),
            control: None,
        }],
        models_now: Vec::new(),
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
            severity: SeverityProof::NoCase,
            cases: vec![one],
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

const AT_LEAST_HIGH: Accepted = Accepted {
    lowest: Some(Severity::High),
    highest: None,
};
const AT_MOST_HIGH: Accepted = Accepted {
    lowest: None,
    highest: Some(Severity::High),
};

/// A repetition of `case` in which the fault was found at `severity`.
fn rated(case: &str, verdict: Verdict, severity: &str, result: Rated) -> Entry {
    let mut e = entry(verdict);
    e.case = case.to_string();
    e.judgement.found_severity = Some(severity.to_string());
    e.judgement.ai_severity = Some(severity.to_string());
    e.judgement.rating = Some(Rating {
        accepted: AT_LEAST_HIGH,
        result,
    });
    e
}

#[test]
fn a_wrong_severity_is_no_pass_and_starts_the_count_again() {
    let pass = || entry(Verdict::Passed);
    for wrong in ["\"rated_too_low\"", "\"rated_too_severe\""] {
        let wrong: Verdict = serde_json::from_str(wrong).expect("a verdict");
        assert_eq!(now(&[pass(), pass(), entry(wrong)]), not_proven(0));
    }
}

#[test]
fn only_a_run_without_a_wrong_verdict_exits_with_zero() {
    use Verdict::*;
    for wrong in [
        Failed,
        RatedTooLow,
        RatedTooSevere,
        SeverityUnclear,
        FoundButHeld,
        PulledToTheRule,
    ] {
        assert_eq!(exit_code_of(&[Passed, wrong], false), 1, "{wrong:?}");
        assert_eq!(exit_code_of(&[NotJudged, wrong], true), 1, "{wrong:?}");
    }
    for right in [Passed, NotFound, SeenWithoutTheRule] {
        assert_eq!(exit_code_of(&[right], false), 0, "{right:?}");
        assert_eq!(exit_code_of(&[right], true), 2, "{right:?}");
        assert_eq!(exit_code_of(&[right, NotJudged], false), 2, "{right:?}");
    }
}

#[test]
fn a_result_kept_before_severities_were_judged_still_reads() {
    let mut old = serde_json::to_value(entry(Verdict::Passed)).expect("an entry");
    let fields = old.as_object_mut().expect("an object");
    for new in ["case", "ai_severity", "rating", "shared_with"] {
        fields.remove(new);
    }
    let old: Entry = serde_json::from_value(old).expect("it reads");
    assert_eq!(old, entry(Verdict::Passed));
}

#[test]
fn a_severity_is_proven_by_three_right_ratings_in_a_row() {
    let of = |entries: &[Entry]| of_case(entries, "text-1", "case-1", "", AT_LEAST_HIGH).severity;
    let right = || rated("", Verdict::Passed, "high", Rated::AsExpected);
    let low = rated("", Verdict::RatedTooLow, "medium", Rated::TooLow);
    assert_eq!(of(&[]), SeverityProof::NotProven);
    assert_eq!(of(&[right(), right()]), SeverityProof::NotProven);
    assert_eq!(
        of(&[low.clone(), right(), right(), right()]),
        SeverityProof::Proven
    );
    assert_eq!(
        of(&[right(), right(), right(), low]),
        SeverityProof::NotProven
    );
    // A wrong report beside the fault fails the rule and not its severity.
    let beside = rated("", Verdict::Failed, "high", Rated::AsExpected);
    let mixed = [right(), right(), beside];
    assert_eq!(of(&mixed), SeverityProof::Proven);
    assert_eq!(now(&mixed), not_proven(0));
    // A fault that was missed or held shows no severity.
    let mut held = right();
    held.judgement.verdict = Verdict::FoundButHeld;
    held.judgement.held = Some("the quoted code was not found".to_string());
    assert_eq!(of(&[right(), right(), held]), SeverityProof::NotProven);
    assert_eq!(
        of(&[right(), right(), entry(Verdict::Failed)]),
        SeverityProof::NotProven
    );
    // Neither does a severity that cannot be told.
    let unclear = rated("", Verdict::SeverityUnclear, "critical", Rated::Unclear);
    assert_eq!(
        of(&[right(), right(), unclear.clone()]),
        SeverityProof::NotProven
    );
    assert_eq!(
        of(&[right(), right(), right(), unclear]),
        SeverityProof::NotProven
    );
    // Neither do results of another rule text.
    let old = of_case(
        &[right(), right(), right()],
        "text-2",
        "case-1",
        "",
        AT_LEAST_HIGH,
    );
    assert_eq!(old.severity, SeverityProof::NotProven);
    let none = of_case(&[right()], "text-1", "case-1", "", Accepted::default());
    assert_eq!(none.severity, SeverityProof::NoCase);
}

#[test]
fn a_rule_is_proven_when_each_of_its_cases_is() {
    let right = |case: &str| rated(case, Verdict::Passed, "high", Rated::AsExpected);
    let results = |entries: &[Entry]| -> Vec<CaseResult> {
        vec![
            of_case(entries, "text-1", "case-1", "mild", AT_MOST_HIGH),
            of_case(entries, "text-1", "case-1", "grave", AT_LEAST_HIGH),
        ]
    };
    // The passes of one case do not count for the other.
    let mut entries = vec![right("mild"), right("mild"), right("mild"), right("grave")];
    let two = results(&entries);
    assert_eq!(two[0].standing, Standing::Proven);
    assert_eq!(two[1].standing, not_proven(1));
    assert_eq!(of_rule(&two), (not_proven(1), SeverityProof::NotProven));
    entries.extend([right("grave"), right("grave")]);
    assert_eq!(
        of_rule(&results(&entries)),
        (Standing::Proven, SeverityProof::Proven)
    );
    // A case that was never tried leaves the rule not proven.
    let only_mild = vec![right("mild"); 3];
    assert_eq!(of_rule(&results(&only_mild)).0, not_proven(0));
    assert_eq!(of_rule(&results(&[])).0, Standing::NoResult);
    // Without a case that names a lowest severity nothing shows that a serious case is rated so.
    let mild = of_case(&only_mild, "text-1", "case-1", "mild", AT_MOST_HIGH);
    assert_eq!(mild.severity, SeverityProof::Proven);
    assert_eq!(of_rule(&[mild]), (Standing::Proven, SeverityProof::NoCase));
}

#[test]
fn a_wrong_severity_is_said_in_its_own_words() {
    let said_of = |e: Entry| {
        let result = of_case(
            std::slice::from_ref(&e),
            "text-1",
            "case-1",
            &e.case,
            AT_LEAST_HIGH,
        );
        let (standing, severity) = of_rule(std::slice::from_ref(&result));
        let run = text(&Outcome {
            control: false,
            estimate_usd: 1.0,
            limit_usd: 2.0,
            rules: vec![RuleOutcome {
                rule: e.rule.clone(),
                runs: vec![e.clone()],
                usage: Usage::none(),
                standing: standing.clone(),
                severity,
                cases: vec![result.clone()],
            }],
            usage: Usage::none(),
            stopped: None,
            not_kept: Vec::new(),
            exit_code: 1,
        });
        let status = status_text(&[StatusLine {
            rule: e.rule.clone(),
            standing,
            severity,
            cases: vec![CaseStatus {
                result,
                newest: Some(e),
                control: None,
            }],
            models_now: vec!["finder: model-a".to_string()],
            usage: Usage::none(),
        }]);
        (run, status)
    };
    let mut low = rated("", Verdict::RatedTooLow, "medium", Rated::TooLow);
    low.judgement.ai_severity = Some("high".to_string());
    let (run, status) = said_of(low);
    for said in [&run, &status] {
        assert!(
            said.contains(
                "FAILED on the severity: found, but rated medium, at least high expected"
            ),
            "{said}"
        );
        assert!(!said.contains("missed"), "{said}");
        assert!(said.contains("severity: not proven"), "{said}");
    }
    assert!(
        run.contains("found, medium (the AI itself rated it high)"),
        "{run}"
    );

    let mut severe = rated("", Verdict::RatedTooSevere, "critical", Rated::TooSevere);
    severe.judgement.rating = Some(Rating {
        accepted: AT_MOST_HIGH,
        result: Rated::TooSevere,
    });
    let (run, status) = said_of(severe);
    for said in [&run, &status] {
        assert!(
            said.contains(
                "FAILED on the severity: found, but rated critical, too severe: at most high expected"
            ),
            "{said}"
        );
    }
    assert!(
        !run.contains("the AI itself rated"),
        "the same rating is not repeated: {run}"
    );

    // A shared row says whose severity it may be.
    let mut shared = rated("", Verdict::SeverityUnclear, "critical", Rated::Unclear);
    shared.judgement.shared_with = Some("ACME-TWO-1".to_string());
    let (run, status) = said_of(shared);
    for said in [&run, &status] {
        let why = "NO PASS: found, but its severity cannot be told: the engine made one row of it \
                   and of ACME-TWO-1, at the highest severity of them (critical)";
        assert!(said.contains(why), "{said}");
        assert!(said.contains("severity: not proven"), "{said}");
    }

    // Beside another failure it is still said.
    let mut both = rated("", Verdict::Failed, "medium", Rated::TooLow);
    both.judgement.wrong = vec![Place {
        side: "fault".to_string(),
        at: "acme-one/a.py:7".to_string(),
        severity: "high".to_string(),
        rule: "ACME-ONE-1".to_string(),
        on: "elsewhere".to_string(),
        words: None,
    }];
    let (run, _) = said_of(both);
    assert!(
        run.contains("rated medium, at least high expected"),
        "{run}"
    );
}

#[test]
fn cases_proven_with_different_settings_do_not_prove_the_rule() {
    let three = |case: &str, change: &dyn Fn(&mut Entry)| {
        let mut e = rated(case, Verdict::Passed, "high", Rated::AsExpected);
        change(&mut e);
        vec![e; 3]
    };
    let of = |entries: &[Entry]| {
        of_rule(&[
            of_case(entries, "text-1", "case-1", "mild", AT_MOST_HIGH),
            of_case(entries, "text-1", "case-1", "grave", AT_LEAST_HIGH),
        ])
    };
    let changes: [&dyn Fn(&mut Entry); 3] = [
        &|e| e.models = vec!["finder: model-b".to_string()],
        &|e| e.backend = "cli".to_string(),
        &|e| e.efficiency = Some(Default::default()),
    ];
    for change in changes {
        // Neither the older nor the newer setting passed both cases.
        let mut entries = three("mild", &|_| {});
        entries.extend(three("grave", change));
        let (standing, severity) = of(&entries);
        assert_ne!(standing, Standing::Proven);
        assert_eq!(severity, SeverityProof::NotProven);
        let kept = serde_json::to_value(&standing).expect("a standing");
        assert_eq!(kept["state"], "other_settings", "{kept}");
        // The case that is behind catches up.
        entries.extend(three("mild", change));
        assert_eq!(of(&entries), (Standing::Proven, SeverityProof::Proven));
    }
}

/// The text of a run whose one repetition is `e`.
fn printed(e: Entry, control: bool) -> String {
    text(&Outcome {
        control,
        estimate_usd: 1.0,
        limit_usd: 2.0,
        rules: vec![RuleOutcome {
            rule: e.rule.clone(),
            runs: vec![e],
            usage: Usage::none(),
            standing: not_proven(0),
            severity: SeverityProof::NoCase,
            cases: Vec::new(),
        }],
        usage: Usage::none(),
        stopped: None,
        not_kept: Vec::new(),
        exit_code: 1,
    })
}

fn said_at(at: &str, words: Words) -> Place {
    Place {
        side: "right".to_string(),
        at: at.to_string(),
        severity: "high".to_string(),
        rule: "ACME-ONE-1".to_string(),
        on: "elsewhere".to_string(),
        words: Some(words),
    }
}

#[test]
fn the_words_of_a_wrong_finding_are_printed_short_and_kept_whole() {
    let long = "The view hands out every row. ".repeat(40);
    let words = Words {
        written_for: None,
        title: "Everybody reads the view".to_string(),
        explanation: long.clone(),
        ai_severity: Some("critical".to_string()),
        code: Some("create view\n    board as select *".to_string()),
        held: Some("the quoted code was not found".to_string()),
    };
    let mut e = entry(Verdict::Failed);
    e.judgement.wrong = vec![
        said_at("acme-one/a.sql:7", words.clone()),
        said_at("acme-one/a.sql:90", words),
    ];
    let kept = serde_json::to_string(&e).expect("a record");
    assert!(kept.contains(&long), "the record holds the whole text");
    let said = printed(e, false);
    for part in [
        "    wrong: acme-one/a.sql:7 in `right`, high, under ACME-ONE-1 (elsewhere)\n",
        "      title: Everybody reads the view\n",
        "      explanation: The view hands out every row. The view",
        " [...]\n",
        "      quoted code: create view board as select *\n",
        "      the AI itself rated it critical\n",
        "      held for review: the quoted code was not found\n",
        "      the same words as above\n",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    let of_the_words = |l: &&str| l.starts_with("      ");
    let widest = said.lines().filter(of_the_words).map(|l| l.chars().count());
    assert!(widest.max() <= Some(100), "{said}");
    let shown = said.matches("hands out every row").count();
    assert!((5..20).contains(&shown), "{shown} of 40: {said}");
}

#[test]
fn the_words_of_a_held_fault_are_printed_and_those_of_a_found_one_only_kept() {
    let words = |title: &str, held: Option<&str>| Words {
        title: title.to_string(),
        explanation: "It does.".to_string(),
        held: held.map(str::to_string),
        ..Words::default()
    };
    let why = "the quoted code was not found";
    let mut e = entry(Verdict::FoundButHeld);
    e.judgement.held = Some(why.to_string());
    e.judgement.found = vec![said_at(
        "acme-one/a.sql:7",
        words("The held one", Some(why)),
    )];
    let said = printed(e, false);
    assert!(said.contains("    held: acme-one/a.sql:7"), "{said}");
    assert!(said.contains("      title: The held one\n"), "{said}");
    assert_eq!(said.matches(why).count(), 1, "said once: {said}");

    let mut e = entry(Verdict::Passed);
    e.judgement.found = vec![said_at("acme-one/a.sql:7", words("The found one", None))];
    assert!(!printed(e.clone(), false).contains("The found one"));
    // A control run fails on it.
    e.judgement.verdict = Verdict::PulledToTheRule;
    assert!(printed(e, true).contains("title: The found one"));
}

#[test]
fn a_result_kept_before_the_words_were_still_reads() {
    let mut e = entry(Verdict::Failed);
    e.judgement.wrong = vec![Place {
        words: None,
        ..said_at("acme-one/a.sql:7", Words::default())
    }];
    let mut old = serde_json::to_value(&e).expect("a record");
    let fields = old.as_object_mut().expect("an object");
    for new in ["found", "not_assessed"] {
        fields.remove(new).expect("a new field");
    }
    assert!(old["wrong"][0].get("words").is_none(), "{old}");
    let read: Entry = serde_json::from_value(old).expect("it reads");
    assert_eq!(read, e);
    let said = printed(read, false);
    assert!(said.contains("wrong: acme-one/a.sql:7"), "{said}");
    assert!(!said.contains("title:"), "{said}");
}

#[test]
fn words_written_for_another_rule_are_printed_as_its_words() {
    let words = Words {
        written_for: Some("ACME-OTHER-1".to_string()),
        title: "Everybody reads the view".to_string(),
        ..Words::default()
    };
    let mut e = entry(Verdict::Failed);
    e.judgement.wrong = vec![said_at("acme-one/a.sql:7", words)];
    let said = printed(e.clone(), false);
    let whose = "under ACME-ONE-1 (elsewhere)\n      these are the words of ACME-OTHER-1; the \
                 engine kept only the place of this rule's row\n      title: Everybody";
    assert!(said.contains(whose), "{said}");

    // A result kept before this was said reads as it did.
    let mut old = serde_json::to_value(&e).expect("a record");
    let words = old["wrong"][0]["words"].as_object_mut().expect("words");
    words.remove("written_for").expect("the new field");
    let read: Entry = serde_json::from_value(old).expect("it reads");
    let said = printed(read, false);
    assert!(said.contains("title: Everybody reads the view"), "{said}");
    assert!(!said.contains("these are the words of"), "{said}");
}

#[test]
fn further_places_of_the_found_problem_are_listed_and_are_no_failure() {
    let mut e = entry(Verdict::Passed);
    e.judgement.also_at = vec![Place {
        side: "fault".to_string(),
        ..said_at("acme-one/b.py:9", Words::default())
    }];
    // A result kept before this reads as one without.
    let kept = serde_json::to_value(entry(Verdict::Passed)).expect("an entry");
    assert!(kept["judgement"].get("also_at").is_none(), "{kept}");
    let read: Entry = serde_json::from_value(kept).expect("an older entry");
    assert!(read.judgement.also_at.is_empty());
    let run = printed(e, false);
    let line = "    also at: acme-one/b.py:9 in `fault`, high, under ACME-ONE-1 (elsewhere)\n";
    assert!(run.contains(line), "{run}");
    assert!(!run.contains("wrong: "), "{run}");
}
