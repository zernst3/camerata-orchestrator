use camerata_api_types::audit::{FindingKind, NoConventionKind};

use super::super::agent_finder::reply::{FINDER_PROBLEM_CAPTURE, FINDER_SURE_CAPTURE};
use super::*;
use crate::ai_audit::record_severity_adjustment;

const SKIPPED_TEST: &str = "JAVASCRIPT-TESTING-MOCK-AT-BOUNDARIES-1";

fn agent_row(rule: &str, severity: &str, detail: &str) -> Finding {
    let mut f = Finding {
        repo: "acme/app".to_string(),
        path: "src/orders.ts".to_string(),
        line: 7,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: "return orders;".to_string(),
        detail: detail.to_string(),
        ..Finding::default()
    };
    f.captures
        .insert(FINDER_PROBLEM_CAPTURE.to_string(), "1".to_string());
    f
}

fn rated(f: Finding) -> Finding {
    apply_severity_ceiling_rules(apply_severity_calibration_rules(vec![f])).remove(0)
}

const NO_LOGIN: &str = "Orders are open: Any unauthenticated caller can delete every order.";

/// The wording floor of the code before PR 1833: a row that only asks was raised too.
fn raised_by_the_earlier_code(mut f: Finding) -> Finding {
    let before = f.severity.clone();
    let why = "Severity floor: unauthenticated access or a path to full-account compromise is \
               always Critical.";
    record_severity_adjustment(&mut f, &before, "critical", why);
    f.severity = "critical".to_string();
    f.calibration_rationale = Some(why.to_string());
    f
}

/// The test file ceiling of the code before PR 1837: a rule about tests was capped too.
fn capped_by_the_earlier_code(mut f: Finding) -> Finding {
    let before = f.severity.clone();
    let why = format!(
        "Severity ceiling: this row is in a test file, which is not shipped. Capped from {before} \
         to low and marked as test scope so it does not rank ahead of production code. A secret \
         is the one exception and keeps its severity."
    );
    record_severity_adjustment(&mut f, &before, "low", &why);
    f.severity = "low".to_string();
    f.in_test = true;
    f.needs_review = true;
    f.calibration_rationale = Some(why);
    f
}

fn settle(f: &Finding) -> Finding {
    let mut rows = vec![f.clone()];
    settle_kept_rows(&mut rows, None, &[]);
    rows.remove(0)
}

fn json(f: &Finding) -> serde_json::Value {
    serde_json::to_value(f).unwrap()
}

#[test]
fn a_kept_question_takes_the_severity_it_was_given_again() {
    let mut asked = agent_row("SEC-AUTHZ-1", "low", NO_LOGIN);
    asked
        .captures
        .insert(FINDER_SURE_CAPTURE.to_string(), "unsure".to_string());
    let kept = settle(&raised_by_the_earlier_code(asked.clone()));
    assert_eq!(json(&kept), json(&rated(asked)), "as a new row is rated");
    assert_eq!(kept.severity, "low");
}

#[test]
fn a_kept_row_of_a_rule_about_tests_takes_its_severity_back() {
    let mut skipped = agent_row(
        SKIPPED_TEST,
        "high",
        "A test is off: The refund test is skipped.",
    );
    skipped.path = "src/refund.test.ts".to_string();
    assert!(crate::ai_audit::is_test_rule_row(&skipped));
    let kept = settle(&capped_by_the_earlier_code(skipped.clone()));
    assert_eq!(json(&kept), json(&rated(skipped.clone())));
    assert_eq!((kept.severity.as_str(), kept.in_test), ("high", false));
    assert!(!kept.needs_review);

    // A row held for a reason of its own stays held.
    skipped.confidence = Some("needs-review".to_string());
    let kept = settle(&capped_by_the_earlier_code(skipped));
    assert_eq!(kept.severity, "high");
    assert!(kept.needs_review);
}

/// The code of today raises a row that the code of the earlier inspection left alone.
#[test]
fn a_kept_row_that_todays_code_raises_is_raised() {
    let missed = agent_row("SEC-AUTHZ-1", "medium", NO_LOGIN);
    let kept = settle(&missed);
    assert_eq!(kept.severity, "critical");
    assert_eq!(json(&kept), json(&rated(missed)));
}

#[test]
fn the_bounds_between_do_not_hide_what_the_code_did() {
    let mut asked = agent_row("SEC-AUTHZ-1", "low", NO_LOGIN);
    asked
        .captures
        .insert(FINDER_SURE_CAPTURE.to_string(), "unsure".to_string());
    let mut raised = raised_by_the_earlier_code(asked);
    record_severity_adjustment(
        &mut raised,
        "critical",
        "high",
        camerata_rules::severity_bounds::MAX_CAP_WHY,
    );
    raised.severity = "high".to_string();
    // The bounds of the rule run on every row afterwards.
    assert_eq!(settle(&raised).severity, "low");
}

#[test]
fn what_a_reviewer_or_a_merge_made_of_a_row_stays() {
    // Two rows became one and the higher severity counts: no wording rule says so.
    let mut merged = agent_row("SEC-AUTHZ-1", "low", "Orders: The list is not sorted.");
    merged.severity = "high".to_string();
    record_severity_adjustment(
        &mut merged,
        "low",
        "high",
        "a row collapsed into this one at the same place was rated higher",
    );
    assert_eq!(json(&settle(&merged)), json(&merged));

    // The Engine finder writes the text again after the words were read, so its words prove
    // nothing. What the row is, still does.
    let mut rewritten = raised_by_the_earlier_code(agent_row(
        "SEC-AUTHZ-1",
        "low",
        "Orders are open: The list has no check.",
    ));
    rewritten.captures.remove(FINDER_PROBLEM_CAPTURE);
    assert_eq!(json(&settle(&rewritten)), json(&rewritten));
    rewritten.rule_id = super::super::OPEN_QUESTION_RULE.to_string();
    assert_eq!(settle(&rewritten).severity, "low");

    // A row that is not a problem is rated by nobody.
    let mut note = agent_row("SEC-AUTHZ-1", "info", NO_LOGIN);
    note.kind = Some(FindingKind::NoConvention(NoConventionKind {
        observed_options: Vec::new(),
        left_to_client: false,
    }));
    note.captures.remove(FINDER_PROBLEM_CAPTURE);
    assert_eq!(json(&settle(&note)), json(&note));
}

/// A row that today's code rated is not touched, whatever it says and wherever it is, so a rescan
/// changes nothing while the code is the same.
#[test]
fn a_row_of_todays_code_is_left_as_it_is() {
    let details = [
        "Orders: The list is not sorted.",
        NO_LOGIN,
        "A redirect: The login has an open redirect to any address.",
        "Origins: The server reflects any origin with credentials (CORS).",
        "Admin: The admin check runs only on the client side.",
        "Public bucket: This is likely intentional, confirm whether it is.",
    ];
    let rules = [
        "SEC-AUTHZ-1",
        "SEC-CORS-1",
        "ARCH-OBSERVABILITY-1",
        SKIPPED_TEST,
        "AI-SOMETHING",
        super::super::OPEN_QUESTION_RULE,
    ];
    for detail in details {
        for rule in rules {
            for path in ["src/orders.ts", "src/orders.test.ts"] {
                for severity in ["info", "low", "medium", "high", "critical"] {
                    for unsure in [false, true] {
                        let mut f = agent_row(rule, severity, detail);
                        f.path = path.to_string();
                        if unsure {
                            f.captures
                                .insert(FINDER_SURE_CAPTURE.to_string(), "unsure".to_string());
                        }
                        let mut now = vec![rated(f)];
                        let before = json(&now[0]);
                        let what = format!("{rule} {severity} {path} {unsure}: {detail}");
                        assert_eq!(settle_kept_rows(&mut now, None, &[]), 0, "{what}");
                        assert_eq!(json(&now[0]), before, "{what}");
                    }
                }
            }
        }
    }
}

/// A critical problem that the code before 2026-12-27 filed as a deviation of `rule`.
fn capped_deviation(rule: &str) -> Finding {
    let mut f = agent_row(
        rule,
        "critical",
        "A repeated request: Two components ask for it.",
    );
    f.kind = Some(FindingKind::Deviation(
        camerata_api_types::audit::DeviationKind {
            deviating_sites: 1,
            assessed_sites: Some(9),
            convention_option_id: None,
            convention_label: String::new(),
            standard_source: None,
            differs_from_default: None,
            following_sites: None,
        },
    ));
    crate::severity_bounds::apply_scan_severity_bounds(std::slice::from_mut(&mut f), None);
    assert_eq!(f.severity, "medium", "the cap for a deviation");
    f
}

const CHOICE: &str = "ACME-CHOICE-1";

/// A rule with two accepted ways and one that is always wrong. `text` is that of an accepted way.
fn choice(text: &str) -> RuleSet {
    let mut rule = camerata_rules::bare_rule(CHOICE, "test-fixture");
    rule.kind = Some(camerata_rules::RuleKind::Decision);
    rule.options = [("a", text, false), ("b", "Do B.", false), ("c", "C.", true)]
        .map(|(id, directive, violates)| camerata_rules::RuleOption {
            id: id.to_string(),
            label: id.to_string(),
            directive: directive.to_string(),
            violates,
            why: String::new(),
            remediation: None,
            finding_headline: None,
            finding_detail: None,
            escalation: None,
            effort: None,
        })
        .to_vec();
    let mut corpus = RuleSet::default();
    corpus.push(rule);
    corpus
}

/// The place of the row is recorded under `way`.
fn place_under(way: &str) -> RuleConvention {
    use camerata_api_types::audit::{CensusPlace, OptionCensus};
    let place = CensusPlace {
        path: "src/orders.ts".to_string(),
        line: 7,
        ..CensusPlace::default()
    };
    RuleConvention {
        repo: "acme/app".to_string(),
        rule_id: CHOICE.to_string(),
        options: vec![OptionCensus {
            option_id: way.to_string(),
            violates: way == "c",
            places: vec![place],
            ..OptionCensus::default()
        }],
        ..RuleConvention::default()
    }
}

/// A named fault is no deviation today, so a kept one takes back what the cap took off.
#[test]
fn a_kept_fault_that_was_capped_as_a_deviation_takes_its_severity_back() {
    let naming = choice("Do A. Worth a note is a component that repeats a request.");
    let silent = choice("Do A.");
    for (corpus, way, severity) in [
        (&naming, "b", "critical"),
        (&silent, "c", "critical"),
        (&silent, "b", "medium"),
    ] {
        let was = capped_deviation(CHOICE);
        let mut rows = vec![was.clone()];
        let changed = settle_kept_rows(&mut rows, Some(corpus), &[place_under(way)]);
        crate::severity_bounds::apply_scan_severity_bounds(&mut rows, Some(corpus));
        assert_eq!(rows[0].severity, severity, "{way}");
        if severity == "medium" {
            assert_eq!((changed, json(&rows[0])), (0, json(&was)), "{way}");
            continue;
        }
        assert_eq!(changed, 1);
        assert_eq!(rows[0].kind, Some(FindingKind::Defect));
        assert!(crate::conventions::is_named_fault_of(&rows[0], CHOICE));
        assert!(recorded_adjustments(&rows[0]).is_empty(), "no cap is told");
        let again = json(&rows[0]);
        assert_eq!(settle_kept_rows(&mut rows, Some(corpus), &[]), 0);
        assert_eq!(json(&rows[0]), again);
    }
}

#[test]
fn a_deviation_from_the_projects_own_way_or_one_that_a_person_rated_keeps_its_severity() {
    let naming = choice("Do A. Worth a note is a component that repeats a request.");
    let mut own = place_under("b");
    own.judged_option_id = Some("a".to_string());
    let mut rows = vec![capped_deviation(CHOICE)];
    assert_eq!(settle_kept_rows(&mut rows, Some(&naming), &[own]), 0);
    // A merge or a reviewer moved the severity after the cap.
    let mut moved = capped_deviation(CHOICE);
    record_severity_adjustment(&mut moved, "medium", "low", "the reviewer rated it");
    moved.severity = "low".to_string();
    let mut rows = vec![moved];
    assert_eq!(settle_kept_rows(&mut rows, Some(&naming), &[]), 0);
    assert_eq!(rows[0].severity, "low");
}

/// A rescan can take the way away that a row departed from.
#[test]
fn a_problem_that_departs_from_nothing_any_more_has_no_cap() {
    let capped = capped_deviation(CHOICE);
    let mut departs_no_more = capped.clone();
    departs_no_more.kind = Some(FindingKind::Defect);
    let mut rows = vec![capped.clone(), departs_no_more];
    uncap_what_is_no_deviation(&mut rows);
    assert_eq!(json(&rows[0]), json(&capped));
    assert_eq!(rows[1].severity, "critical");
}

/// Two rows of one place became one, with the higher severity of the other. That one is not there
/// any more, so the kept row stays as high as the inspection said.
#[test]
fn a_kept_row_is_not_lower_than_the_row_that_was_joined_into_it() {
    let mut asked = agent_row(
        "ARCH-STRICT-LAYERING-1",
        "medium",
        "A shortcut: This is likely intentional, confirm whether it is.",
    );
    asked.needs_review = true;
    let mut joined = rated(asked);
    assert_eq!(joined.severity, "low", "lowered by its words");
    record_severity_adjustment(
        &mut joined,
        "low",
        "high",
        "a row collapsed into this one at the same place was rated higher",
    );
    joined.severity = "high".to_string();
    assert_eq!(json(&settle(&joined)), json(&joined));

    // Today's code still raises it.
    let mut open = agent_row("SEC-AUTHZ-1", "low", NO_LOGIN);
    record_severity_adjustment(
        &mut open,
        "low",
        "medium",
        "a row collapsed into this one at the same place was rated higher",
    );
    open.severity = "medium".to_string();
    assert_eq!(settle(&open).severity, "critical");
}
