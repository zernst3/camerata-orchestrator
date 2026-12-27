//! What a row says once the reviewer decided it, and what it says while nobody has: the list it
//! stands on, its words, the reason of its severity, and the glossary's words for the fix order.

use super::*;
use crate::xlsx_export::vocabulary as v;

fn unsure(rule: &str) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: "src/a.rs".to_string(),
        line: 3,
        rule_id: rule.to_string(),
        severity: "medium".to_string(),
        snippet: "load()".to_string(),
        detail: "Something is off \u{2014} It is not checked.".to_string(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..Finding::default()
    }
}

fn bucket(f: &Finding, d: Disposition) -> &'static str {
    effective_bucket(f, d, &f.severity, None, 0, None)
}

fn waits(f: &Finding, d: Disposition) -> Option<&'static str> {
    row_waiting_reason(
        f,
        d,
        &f.severity,
        None,
        0,
        None,
        &HashMap::new(),
        bucket(f, d),
    )
}

/// Each way a row can wait ends with the reviewer's decision.
#[test]
fn a_decided_row_waits_for_nothing() {
    let mut hedged = unsure("MADEUP-PLAIN-1");
    hedged.needs_review = true;
    hedged.confidence = Some("needs-review".to_string());
    // A finding of the AI's own, with no standard behind it.
    let uncited = unsure("AI-MADEUP-1");
    for f in [&hedged, &uncited] {
        assert_eq!(bucket(f, Disposition::Unresolved), "held", "{}", f.rule_id);
        assert!(waits(f, Disposition::Unresolved).is_some());
        for (decided, goes) in [
            (Disposition::Confirmed, "plan"),
            (Disposition::TechDebtNow, "do_now"),
            (Disposition::TechDebtLater, "plan"),
            (Disposition::Ignored, "accepted"),
        ] {
            assert_eq!(bucket(f, decided), goes, "{} {decided:?}", f.rule_id);
            assert_eq!(waits(f, decided), None, "{} {decided:?}", f.rule_id);
        }
    }
}

/// Every label of a row nobody decided opens with the one wording, whatever follows in brackets.
#[test]
fn every_undecided_label_opens_with_the_one_wording() {
    for bucket in ["do_now", "do_next", "plan", "held", "informational"] {
        let label = disposition_label(Disposition::Unresolved, "", bucket, false);
        assert!(
            label.starts_with(v::NOT_INDIVIDUALLY_REVIEWED),
            "{bucket}: {label}"
        );
    }
    assert_eq!(
        serde_json::to_value(Disposition::Unresolved).unwrap(),
        v::NOT_INDIVIDUALLY_REVIEWED
    );
}

/// The Glossary's words for First, Next and Later are the rule the code follows: every severity,
/// effort and decision is named under the order the fix plan gives it, and under no other.
#[test]
fn the_glossary_explains_the_fix_order_the_code_follows() {
    let meaning = |term: &str| {
        v::GLOSSARY_ENTRIES
            .iter()
            .find(|e| e.term == term)
            .unwrap_or_else(|| panic!("{term} is in the glossary"))
            .meaning
    };
    let mut cases = Vec::new();
    for severity in ["critical", "high", "medium", "low", "info"] {
        for effort in [None, Some("low"), Some("medium"), Some("high")] {
            // Without the first letter where the entry can open with it.
            let clause = match (severity, effort) {
                ("critical", _) => "very critical problem",
                ("high", None | Some("low")) => {
                    "every high problem whose effort is low or not estimated"
                }
                ("high", _) => "very high problem whose effort is medium or high",
                _ => "very medium, low or info problem",
            };
            cases.push((Disposition::Unresolved, severity, effort, clause));
            cases.push((Disposition::Confirmed, severity, effort, clause));
            cases.push((
                Disposition::TechDebtNow,
                severity,
                effort,
                "every problem the reviewer marked as tech debt to resolve now",
            ));
            cases.push((
                Disposition::TechDebtLater,
                severity,
                effort,
                "every problem the reviewer put off as tech debt",
            ));
        }
    }
    // The three parts of the "Fix order" entry, each naming one order.
    let order = meaning("Fix order");
    let part = |from: &str, to: &str| {
        let start = order
            .find(from)
            .unwrap_or_else(|| panic!("{from:?} in {order}"));
        let end = order[start..]
            .find(to)
            .unwrap_or_else(|| panic!("{to:?} in {order}"));
        &order[start..start + end]
    };
    let texts = [
        ("do_now", "First", part("First is", "Next is")),
        ("do_next", "Next", part("Next is", "Later is")),
        ("plan", "Later", part("Later is", "A fix with several")),
    ];
    for (disposition, severity, effort, clause) in cases {
        let bucket = matrix_bucket(disposition, severity, effort);
        for (tier, term, in_order) in texts {
            for text in [meaning(term), in_order] {
                assert_eq!(
                    text.contains(clause),
                    tier == bucket,
                    "{disposition:?} {severity} {effort:?} is {bucket}; {term} says: {text}"
                );
            }
        }
    }
}

/// The reason of a severity the reviewer changed is theirs, else that they changed it.
#[test]
fn a_changed_severity_gives_the_reviewers_reason() {
    let mut f = unsure("MADEUP-PLAIN-1");
    assert_eq!(overlay::severity_reason(&f), None, "not theirs");
    f.captures.insert(
        overlay::REVIEWER_FIELDS_CAPTURE.to_string(),
        "severity".to_string(),
    );
    assert_eq!(
        crate::severity_bounds::severity_adjustment_lines(&f, None),
        ["Changed by the reviewer"]
    );
    f.captures.insert(
        overlay::REVIEWER_SEVERITY_REASON_CAPTURE.to_string(),
        "Only staff can reach it.".to_string(),
    );
    assert_eq!(
        crate::severity_bounds::severity_adjustment_lines(&f, None),
        ["Only staff can reach it."]
    );
}
