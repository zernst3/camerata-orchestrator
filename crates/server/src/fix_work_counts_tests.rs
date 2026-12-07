//! Fix work counts (#412) over the made-up `acme-shop` engagement. Made-up data only.

use std::collections::HashMap;

use camerata_app_core::fix_state::{CouldNotVerify, FixState, Hold};

use super::*;
use crate::report_export::counts::ProblemCounts;
use crate::review_tree::FixOrder;

const FOR_ACTION: PlaceClass = PlaceClass::ForAction(FixOrder::First);

fn key(name: &str) -> FindingKey {
    FindingKey::new(format!("acme-shop/web\nsrc/{name}.ts\nSYN-{name}\n0"))
}

fn sealed(name: &str, severity: &str, class: PlaceClass) -> SealedFinding {
    SealedFinding {
        key: key(name),
        severity: severity.to_string(),
        class,
    }
}

fn fix(id: &str, names: &[&str], state: FixState) -> FixWork {
    FixWork {
        id: FixId::new(id),
        findings: names.iter().map(|n| key(n)).collect(),
        state,
    }
}

fn decide(name: &str, outcome: DecisionOutcome, person: Option<&str>) -> FixTimeDecision {
    FixTimeDecision {
        finding: key(name),
        outcome,
        client_person: person.map(str::to_string),
    }
}

/// Sealed counts that agree with `findings`: the total, the four classes and the severity tiers.
fn counts_for(findings: &[SealedFinding]) -> ReportCounts {
    let mut p = ProblemCounts {
        total: findings.len(),
        ..ProblemCounts::default()
    };
    for f in findings {
        p.by_severity.add(&f.severity);
        match f.class {
            PlaceClass::NeedsDecision => p.needs_decision += 1,
            PlaceClass::ForAction(_) => {
                p.for_action += 1;
                p.first += 1;
            }
            PlaceClass::InformationOnly => p.information_only += 1,
            PlaceClass::AcceptedRisk => p.accepted += 1,
        }
    }
    ReportCounts {
        problems: p,
        ..ReportCounts::default()
    }
}

fn run(
    findings: &[SealedFinding],
    fixes: &[FixWork],
    decisions: &[FixTimeDecision],
) -> Result<FixWorkCounts, CountsError> {
    let counts = counts_for(findings);
    fix_work_counts(&FixWorkInput {
        sealed_counts: &counts,
        sealed_findings: findings,
        fixes,
        decisions,
    })
}

fn every_state() -> Vec<(FixState, WorkState)> {
    vec![
        (FixState::NotRequested, WorkState::NotRequested),
        (FixState::ToDo, WorkState::ToDo),
        (
            FixState::Stopped {
                reason: "Stopped by the budget".to_string(),
            },
            WorkState::ToDo,
        ),
        (FixState::Building, WorkState::Building),
        (
            FixState::ClaimedFixed {
                holds: vec![Hold::NoReview],
            },
            WorkState::Building,
        ),
        (
            FixState::ClaimedFixed {
                holds: vec![Hold::ReviewSentBack],
            },
            WorkState::Building,
        ),
        (FixState::StillOpen, WorkState::StillOpen),
        (
            FixState::CouldNotVerify {
                reasons: vec![CouldNotVerify::RulesChanged],
            },
            WorkState::CouldNotVerify,
        ),
        (FixState::AwaitingApproval, WorkState::AwaitingApproval),
        (FixState::ApprovedNotVerified, WorkState::CouldNotVerify),
        (FixState::VerifiedFixed, WorkState::Verified),
        (FixState::Delivered { verified: true }, WorkState::Delivered),
        (
            FixState::Delivered { verified: false },
            WorkState::Delivered,
        ),
        (FixState::Merged { verified: true }, WorkState::Merged),
        (FixState::Merged { verified: false }, WorkState::Merged),
    ]
}

fn blocked(rest: &str) -> String {
    format!("{COUNTS_DO_NOT_ADD_UP} {rest}")
}

/// The acme-shop engagement behind the strip "To do 4, Building 2, Awaiting approval 1,
/// Verified 6, Delivered 3, Merged 2, Not requested 1", plus a Fix in each state the strip does
/// not show and findings outside the Fixes.
fn acme_shop() -> (Vec<SealedFinding>, Vec<FixWork>, Vec<FixTimeDecision>) {
    let stopped = FixState::Stopped {
        reason: "Stopped by the budget".to_string(),
    };
    let claimed = FixState::ClaimedFixed {
        holds: vec![Hold::NoTestRun],
    };
    let cnv = FixState::CouldNotVerify {
        reasons: vec![CouldNotVerify::AiReviewIncomplete],
    };
    // (Fix id, its findings, state). Fix 01 and Fix 07 hold two findings each.
    let plan: Vec<(&str, Vec<&str>, FixState)> = vec![
        ("fx01", vec!["cart-a", "cart-b"], FixState::ToDo),
        ("fx02", vec!["search"], FixState::ToDo),
        ("fx03", vec!["login"], FixState::ToDo),
        ("fx04", vec!["upload"], stopped),
        ("fx05", vec!["orders"], FixState::Building),
        ("fx06", vec!["coupons"], claimed),
        ("fx07", vec!["pay-a", "pay-b"], FixState::AwaitingApproval),
        ("fx08", vec!["csrf"], FixState::VerifiedFixed),
        ("fx09", vec!["cors"], FixState::VerifiedFixed),
        ("fx10", vec!["xss"], FixState::VerifiedFixed),
        ("fx11", vec!["sqli"], FixState::VerifiedFixed),
        ("fx12", vec!["jwt"], FixState::VerifiedFixed),
        ("fx13", vec!["hash"], FixState::VerifiedFixed),
        (
            "fx14",
            vec!["redirect"],
            FixState::Delivered { verified: true },
        ),
        (
            "fx15",
            vec!["session"],
            FixState::Delivered { verified: true },
        ),
        (
            "fx16",
            vec!["headers"],
            FixState::Delivered { verified: false },
        ),
        ("fx17", vec!["secrets"], FixState::Merged { verified: true }),
        ("fx18", vec!["deps"], FixState::Merged { verified: false }),
        ("fx19", vec!["admin"], FixState::NotRequested),
        ("fx20", vec!["logs"], cnv),
        ("fx21", vec!["cache"], FixState::StillOpen),
        ("fx22", vec!["export"], FixState::ApprovedNotVerified),
    ];
    let mut findings: Vec<SealedFinding> = plan
        .iter()
        .flat_map(|(_, names, _)| names.iter().map(|n| sealed(n, "high", FOR_ACTION)))
        .collect();
    findings[0].severity = "critical".to_string();
    findings[2].severity = "medium".to_string();
    findings.extend([
        sealed("legacy-md5", "low", PlaceClass::AcceptedRisk),
        sealed("todo-note", "low", PlaceClass::InformationOnly),
        sealed("raw-sql", "critical", PlaceClass::NeedsDecision),
        sealed("debug-route", "medium", PlaceClass::NeedsDecision),
        sealed("test-key", "low", PlaceClass::NeedsDecision),
        sealed("old-api", "medium", FOR_ACTION),
    ]);
    let fixes = plan
        .into_iter()
        .map(|(id, names, state)| fix(id, &names, state))
        .collect();
    let decisions = vec![
        decide(
            "debug-route",
            DecisionOutcome::AcceptedByClient,
            Some("Dana, Acme security lead"),
        ),
        decide("test-key", DecisionOutcome::RuledOut, None),
        decide("old-api", DecisionOutcome::RuledOut, Some("Sam at Acme")),
    ];
    (findings, fixes, decisions)
}

// ---------------------------------------------------------------------------------------------
// Counts over each mix of states.

#[test]
fn the_strip_reads_its_seven_numbers_from_one_call() {
    let (findings, fixes, decisions) = acme_shop();
    let c = run(&findings, &fixes, &decisions).expect("acme-shop adds up");
    assert_eq!(
        c.fixes.strip(),
        [
            ("To do", 4),
            ("Building", 2),
            ("Awaiting approval", 1),
            ("Verified", 6),
            ("Delivered", 3),
            ("Merged", 2),
            ("Not requested", 1),
        ]
    );
}

#[test]
fn the_acme_shop_engagement_counts_every_fix_and_every_finding() {
    let (findings, fixes, decisions) = acme_shop();
    let c = run(&findings, &fixes, &decisions).expect("acme-shop adds up");
    assert_eq!(
        c.fixes,
        StateCounts {
            to_do: 4,
            building: 2,
            awaiting_approval: 1,
            verified: 6,
            delivered: 3,
            merged: 2,
            not_requested: 1,
            could_not_verify: 2,
            still_open: 1,
            approved_not_verified: 1,
            delivered_not_verified: 1,
            merged_not_verified: 1,
        }
    );
    assert_eq!(c.fixes.total(), 22);
    // Fix 01 (To do) and Fix 07 (Awaiting approval) hold two findings each.
    assert_eq!(
        c.findings,
        StateCounts {
            to_do: 5,
            building: 2,
            awaiting_approval: 2,
            verified: 6,
            delivered: 3,
            merged: 2,
            not_requested: 1,
            could_not_verify: 2,
            still_open: 1,
            approved_not_verified: 1,
            delivered_not_verified: 1,
            merged_not_verified: 1,
        }
    );
    assert_eq!(c.findings.total(), 24);
    // Verified 6, delivered verified 2, merged verified 1.
    assert_eq!(c.findings_fixed, 9);
    assert_eq!(
        c.accepted,
        DecisionTally {
            total: 2,
            in_sealed_inspection: 1,
            at_fix_time: 1,
        }
    );
    assert_eq!(
        c.ruled_out,
        DecisionTally {
            total: 2,
            in_sealed_inspection: 0,
            at_fix_time: 2,
        }
    );
    assert_eq!(
        c.not_attempted,
        NotAttemptedTally {
            total: 2,
            information_only: 1,
            awaiting_decision: 1,
        }
    );
    assert_eq!(c.before.problems.total, 30);
    assert_eq!(24 + 2 + 2 + 2, c.before.problems.total);
    assert!(c.adds_up());
}

#[test]
fn every_fix_state_maps_to_its_work_state() {
    for (state, want) in every_state() {
        assert_eq!(WorkState::of(&state), want, "{state:?}");
        let findings = [sealed("cart", "high", FOR_ACTION)];
        let c = run(&findings, &[fix("fx01", &["cart"], state.clone())], &[]).unwrap();
        assert_eq!(c.fixes.of(want), 1, "{state:?}");
        assert_eq!(c.fixes.total(), 1, "{state:?}");
        assert_eq!(c.findings.of(want), 1, "{state:?}");
        assert_eq!(c.findings.total(), 1, "{state:?}");
        assert_eq!(c.per_fix[0].state, want, "{state:?}");
        assert_eq!(
            c.per_fix[0].counts_as_fixed,
            state.counts_as_fixed(),
            "{state:?}"
        );
        assert_eq!(
            c.findings_fixed,
            usize::from(state.counts_as_fixed()),
            "{state:?}"
        );
        assert_eq!(
            c.per_finding[0].outcome,
            FindingOutcome::InFix {
                fix: FixId::new("fx01"),
                state: want,
            },
            "{state:?}"
        );
        let not_verified = (
            c.findings.approved_not_verified,
            c.findings.delivered_not_verified,
            c.findings.merged_not_verified,
        );
        let want_not_verified = match state {
            FixState::ApprovedNotVerified => (1, 0, 0),
            FixState::Delivered { verified: false } => (0, 1, 0),
            FixState::Merged { verified: false } => (0, 0, 1),
            _ => (0, 0, 0),
        };
        assert_eq!(not_verified, want_not_verified, "{state:?}");
        assert_eq!(
            (
                c.fixes.approved_not_verified,
                c.fixes.delivered_not_verified,
                c.fixes.merged_not_verified,
            ),
            want_not_verified,
            "{state:?}"
        );
    }
}

#[test]
fn an_approved_not_verified_fix_is_never_in_verified() {
    let findings = [
        sealed("cart", "high", FOR_ACTION),
        sealed("pay", "high", FOR_ACTION),
    ];
    let c = run(
        &findings,
        &[
            fix("fx01", &["cart"], FixState::ApprovedNotVerified),
            fix("fx02", &["pay"], FixState::VerifiedFixed),
        ],
        &[],
    )
    .unwrap();
    assert_eq!(c.fixes.verified, 1);
    assert_eq!(c.findings.verified, 1);
    assert_eq!(c.findings.could_not_verify, 1);
    assert_eq!(c.findings.approved_not_verified, 1);
    assert_eq!(c.findings_fixed, 1);
    assert!(!c.per_fix[0].counts_as_fixed);
    assert!(c.per_fix[1].counts_as_fixed);
}

#[test]
fn a_not_requested_fix_is_counted_on_its_own() {
    let findings = [
        sealed("admin-a", "critical", FOR_ACTION),
        sealed("admin-b", "low", FOR_ACTION),
        sealed("cart", "high", FOR_ACTION),
    ];
    let c = run(
        &findings,
        &[
            fix("fx07", &["admin-a", "admin-b"], FixState::NotRequested),
            fix("fx01", &["cart"], FixState::ToDo),
        ],
        &[],
    )
    .unwrap();
    assert_eq!(c.fixes.not_requested, 1);
    assert_eq!(c.findings.not_requested, 2);
    assert_eq!(c.fixes.to_do, 1);
    assert_eq!(c.findings.to_do, 1);
    assert_eq!(c.not_attempted, NotAttemptedTally::default());
    assert_eq!(c.ruled_out, DecisionTally::default());
    assert_eq!(c.fixes.strip()[6], ("Not requested", 1));
    assert!(c.adds_up());
}

#[test]
fn the_identity_holds_for_every_mix_of_states() {
    let states = every_state();
    let findings = [
        sealed("a", "critical", FOR_ACTION),
        sealed("b", "high", FOR_ACTION),
        sealed("c", "medium", FOR_ACTION),
        sealed("d", "low", FOR_ACTION),
        sealed("accepted", "low", PlaceClass::AcceptedRisk),
        sealed("info", "low", PlaceClass::InformationOnly),
        sealed("undecided", "high", PlaceClass::NeedsDecision),
        sealed("decided", "high", PlaceClass::NeedsDecision),
    ];
    let mut runs = 0;
    for (s1, w1) in &states {
        for (s2, w2) in &states {
            for (s3, w3) in &states {
                for outcome in [DecisionOutcome::AcceptedByClient, DecisionOutcome::RuledOut] {
                    let fixes = [
                        fix("fx1", &["a", "b"], s1.clone()),
                        fix("fx2", &["c"], s2.clone()),
                        fix("fx3", &["d"], s3.clone()),
                    ];
                    let decisions = [decide("decided", outcome, None)];
                    let c = run(&findings, &fixes, &decisions).unwrap();
                    assert!(c.adds_up(), "{s1:?} {s2:?} {s3:?} {outcome:?}");
                    assert_eq!(c.fixes.total(), 3);
                    assert_eq!(c.findings.total(), 4);
                    assert_eq!(
                        c.findings.total()
                            + c.accepted.total
                            + c.ruled_out.total
                            + c.not_attempted.total,
                        findings.len()
                    );
                    let verified = [(w1, 2), (w2, 1), (w3, 1)]
                        .iter()
                        .filter(|(w, _)| **w == WorkState::Verified)
                        .map(|(_, n)| n)
                        .sum::<usize>();
                    assert_eq!(c.findings.verified, verified);
                    let fixed = [(s1, 2), (s2, 1), (s3, 1)]
                        .iter()
                        .filter(|(s, _)| s.counts_as_fixed())
                        .map(|(_, n)| n)
                        .sum::<usize>();
                    assert_eq!(c.findings_fixed, fixed);
                    runs += 1;
                }
            }
        }
    }
    assert_eq!(runs, states.len().pow(3) * 2);
}

// ---------------------------------------------------------------------------------------------
// Findings outside the Fixes.

#[test]
fn findings_outside_the_fixes_are_accepted_ruled_out_or_not_attempted() {
    let findings = [
        sealed("legacy-md5", "low", PlaceClass::AcceptedRisk),
        sealed("todo-note", "low", PlaceClass::InformationOnly),
        sealed("raw-sql", "critical", PlaceClass::NeedsDecision),
        sealed("debug-route", "medium", PlaceClass::NeedsDecision),
        sealed("test-key", "low", PlaceClass::NeedsDecision),
        sealed("old-api", "medium", FOR_ACTION),
        sealed("cookie", "high", PlaceClass::InformationOnly),
    ];
    let decisions = [
        decide(
            "debug-route",
            DecisionOutcome::AcceptedByClient,
            Some("Dana, Acme security lead"),
        ),
        decide("test-key", DecisionOutcome::RuledOut, None),
        decide("old-api", DecisionOutcome::RuledOut, Some("Sam at Acme")),
        decide("cookie", DecisionOutcome::AcceptedByClient, None),
    ];
    let c = run(&findings, &[], &decisions).unwrap();
    let outcomes: Vec<(FindingKey, &'static str, FindingOutcome)> = c
        .per_finding
        .iter()
        .map(|w| (w.finding.clone(), w.severity, w.outcome.clone()))
        .collect();
    assert_eq!(
        outcomes,
        vec![
            (
                key("legacy-md5"),
                "low",
                FindingOutcome::Accepted {
                    decided_by: DecidedBy::SealedInspection,
                },
            ),
            (
                key("todo-note"),
                "low",
                FindingOutcome::NotAttempted {
                    reason: NotAttemptedReason::InformationOnly,
                },
            ),
            (
                key("raw-sql"),
                "critical",
                FindingOutcome::NotAttempted {
                    reason: NotAttemptedReason::AwaitingDecision,
                },
            ),
            (
                key("debug-route"),
                "medium",
                FindingOutcome::Accepted {
                    decided_by: DecidedBy::AtFixTime {
                        client_person: Some("Dana, Acme security lead".to_string()),
                    },
                },
            ),
            (
                key("test-key"),
                "low",
                FindingOutcome::RuledOut {
                    decided_by: DecidedBy::AtFixTime {
                        client_person: None,
                    },
                },
            ),
            (
                key("old-api"),
                "medium",
                FindingOutcome::RuledOut {
                    decided_by: DecidedBy::AtFixTime {
                        client_person: Some("Sam at Acme".to_string()),
                    },
                },
            ),
            (
                key("cookie"),
                "high",
                FindingOutcome::Accepted {
                    decided_by: DecidedBy::AtFixTime {
                        client_person: None,
                    },
                },
            ),
        ]
    );
    assert_eq!(
        c.accepted,
        DecisionTally {
            total: 3,
            in_sealed_inspection: 1,
            at_fix_time: 2,
        }
    );
    assert_eq!(
        c.ruled_out,
        DecisionTally {
            total: 2,
            in_sealed_inspection: 0,
            at_fix_time: 2,
        }
    );
    assert_eq!(
        c.not_attempted,
        NotAttemptedTally {
            total: 2,
            information_only: 1,
            awaiting_decision: 1,
        }
    );
    assert_eq!(c.findings, StateCounts::default());
    assert_eq!(c.fixes, StateCounts::default());
    assert!(c.adds_up());
}

#[test]
fn a_finding_of_any_sealed_class_in_a_fix_is_counted_under_the_fix() {
    // "Fix it" on a finding that needed a decision places it in a Fix; so can the owner with an
    // accepted or information only finding.
    let findings = [
        sealed("raw-sql", "critical", PlaceClass::NeedsDecision),
        sealed("legacy-md5", "low", PlaceClass::AcceptedRisk),
        sealed("todo-note", "medium", PlaceClass::InformationOnly),
    ];
    let c = run(
        &findings,
        &[fix(
            "fx01",
            &["raw-sql", "legacy-md5", "todo-note"],
            FixState::Building,
        )],
        &[],
    )
    .unwrap();
    assert_eq!(c.findings.building, 3);
    assert_eq!(c.accepted, DecisionTally::default());
    assert_eq!(c.not_attempted, NotAttemptedTally::default());
    assert!(c.adds_up());
}

#[test]
fn per_fix_rows_carry_the_findings_and_their_severities() {
    let findings = [
        sealed("cart-a", "critical", FOR_ACTION),
        sealed("cart-b", "info", FOR_ACTION),
        sealed("cart-c", "high", FOR_ACTION),
        sealed("pay", "medium", FOR_ACTION),
    ];
    let c = run(
        &findings,
        &[
            fix(
                "fx01",
                &["cart-a", "cart-b", "cart-c"],
                FixState::Merged { verified: true },
            ),
            fix("fx02", &["pay"], FixState::ToDo),
            fix("fx03", &[], FixState::ToDo),
        ],
        &[],
    )
    .unwrap();
    assert_eq!(
        c.per_fix,
        vec![
            FixWorkRow {
                fix: FixId::new("fx01"),
                state: WorkState::Merged,
                counts_as_fixed: true,
                findings: 3,
                by_severity: SeverityCounts {
                    critical: 1,
                    high: 1,
                    medium: 0,
                    low: 1,
                },
            },
            FixWorkRow {
                fix: FixId::new("fx02"),
                state: WorkState::ToDo,
                counts_as_fixed: false,
                findings: 1,
                by_severity: SeverityCounts {
                    critical: 0,
                    high: 0,
                    medium: 1,
                    low: 0,
                },
            },
            FixWorkRow {
                fix: FixId::new("fx03"),
                state: WorkState::ToDo,
                counts_as_fixed: false,
                findings: 0,
                by_severity: SeverityCounts::default(),
            },
        ]
    );
    assert_eq!(c.per_finding[1].severity, "low");
    assert_eq!(c.fixes.to_do, 2);
    assert_eq!(c.findings.to_do, 1);
    assert_eq!(c.findings_fixed, 3);
    assert!(c.adds_up());
}

// ---------------------------------------------------------------------------------------------
// The adds-up check.

#[test]
fn a_finding_for_action_in_no_fix_and_undecided_is_missing() {
    let findings = [
        sealed("cart", "high", FOR_ACTION),
        sealed("search", "medium", FOR_ACTION),
    ];
    let err = run(&findings, &[fix("fx01", &["cart"], FixState::ToDo)], &[]).unwrap_err();
    assert_eq!(
        err,
        CountsError::Missing {
            finding: key("search"),
        }
    );
    assert_eq!(
        err.to_string(),
        blocked(&format!(
            "Finding {} is in no Fix and has no decision, and the sealed inspection lists it \
                 for action.",
            key("search").printed_id()
        ))
    );
}

#[test]
fn a_finding_in_two_fixes_is_counted_twice() {
    let findings = [sealed("cart", "high", FOR_ACTION)];
    let err = run(
        &findings,
        &[
            fix("fx01", &["cart"], FixState::ToDo),
            fix("fx02", &["cart"], FixState::Building),
        ],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        err,
        CountsError::CountedTwice {
            finding: key("cart"),
            first: Holder::Fix(FixId::new("fx01")),
            second: Holder::Fix(FixId::new("fx02")),
        }
    );
    assert_eq!(
        err.to_string(),
        blocked(&format!(
            "Finding {} is counted twice: in Fix fx01 and in Fix fx02.",
            key("cart").printed_id()
        ))
    );
}

#[test]
fn a_finding_listed_twice_in_one_fix_is_counted_twice() {
    let findings = [sealed("cart", "high", FOR_ACTION)];
    let err = run(
        &findings,
        &[fix("fx01", &["cart", "cart"], FixState::ToDo)],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        err,
        CountsError::CountedTwice {
            finding: key("cart"),
            first: Holder::Fix(FixId::new("fx01")),
            second: Holder::Fix(FixId::new("fx01")),
        }
    );
}

#[test]
fn a_finding_in_a_fix_and_decided_is_counted_twice() {
    let findings = [
        sealed("cart", "high", FOR_ACTION),
        sealed("pay", "high", FOR_ACTION),
    ];
    let fixes = [fix("fx01", &["cart", "pay"], FixState::ToDo)];
    let err = run(
        &findings,
        &fixes,
        &[decide("pay", DecisionOutcome::RuledOut, None)],
    )
    .unwrap_err();
    assert_eq!(
        err,
        CountsError::CountedTwice {
            finding: key("pay"),
            first: Holder::Fix(FixId::new("fx01")),
            second: Holder::Decision(DecisionOutcome::RuledOut),
        }
    );
    assert_eq!(
        err.to_string(),
        blocked(&format!(
            "Finding {} is counted twice: in Fix fx01 and ruled out.",
            key("pay").printed_id()
        ))
    );
    let err = run(
        &findings,
        &fixes,
        &[decide("cart", DecisionOutcome::AcceptedByClient, None)],
    )
    .unwrap_err();
    assert_eq!(
        err.to_string(),
        blocked(&format!(
            "Finding {} is counted twice: in Fix fx01 and accepted by the client.",
            key("cart").printed_id()
        ))
    );
}

#[test]
fn a_finding_decided_twice_is_counted_twice() {
    let findings = [sealed("raw-sql", "high", PlaceClass::NeedsDecision)];
    let err = run(
        &findings,
        &[],
        &[
            decide("raw-sql", DecisionOutcome::AcceptedByClient, None),
            decide("raw-sql", DecisionOutcome::RuledOut, None),
        ],
    )
    .unwrap_err();
    assert_eq!(
        err,
        CountsError::CountedTwice {
            finding: key("raw-sql"),
            first: Holder::Decision(DecisionOutcome::AcceptedByClient),
            second: Holder::Decision(DecisionOutcome::RuledOut),
        }
    );
}

#[test]
fn a_finding_the_sealed_package_does_not_have_is_refused() {
    let findings = [sealed("cart", "high", FOR_ACTION)];
    let err = run(
        &findings,
        &[fix("fx01", &["cart", "ghost"], FixState::ToDo)],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        err,
        CountsError::NotInSealedInspection {
            finding: key("ghost"),
            held: Holder::Fix(FixId::new("fx01")),
        }
    );
    assert_eq!(
        err.to_string(),
        blocked(&format!(
            "Finding {}, in Fix fx01, is not in the sealed inspection.",
            key("ghost").printed_id()
        ))
    );
    let err = run(
        &findings,
        &[fix("fx01", &["cart"], FixState::ToDo)],
        &[decide("ghost", DecisionOutcome::AcceptedByClient, None)],
    )
    .unwrap_err();
    assert_eq!(
        err,
        CountsError::NotInSealedInspection {
            finding: key("ghost"),
            held: Holder::Decision(DecisionOutcome::AcceptedByClient),
        }
    );
}

#[test]
fn a_sealed_finding_listed_twice_is_refused() {
    let findings = [
        sealed("cart", "high", FOR_ACTION),
        sealed("cart", "high", FOR_ACTION),
    ];
    let err = run(&findings, &[fix("fx01", &["cart"], FixState::ToDo)], &[]).unwrap_err();
    assert_eq!(
        err,
        CountsError::SealedTwice {
            finding: key("cart"),
        }
    );
    assert_eq!(
        err.to_string(),
        blocked(&format!(
            "Finding {} is listed twice in the sealed inspection.",
            key("cart").printed_id()
        ))
    );
}

#[test]
fn a_fix_listed_twice_is_refused() {
    let findings = [sealed("cart", "high", FOR_ACTION)];
    let err = run(
        &findings,
        &[
            fix("fx01", &["cart"], FixState::ToDo),
            fix("fx01", &[], FixState::ToDo),
        ],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        err,
        CountsError::FixTwice {
            fix: FixId::new("fx01"),
        }
    );
    assert_eq!(err.to_string(), blocked("Fix fx01 is listed twice."));
}

#[test]
fn sealed_findings_that_disagree_with_the_sealed_counts_are_refused() {
    let findings = [
        sealed("cart", "critical", FOR_ACTION),
        sealed("legacy-md5", "high", PlaceClass::AcceptedRisk),
        sealed("todo-note", "medium", PlaceClass::InformationOnly),
        sealed("raw-sql", "low", PlaceClass::NeedsDecision),
    ];
    let fixes = [fix("fx01", &["cart"], FixState::ToDo)];
    let good = counts_for(&findings);
    let check = |counts: &ReportCounts| {
        fix_work_counts(&FixWorkInput {
            sealed_counts: counts,
            sealed_findings: &findings,
            fixes: &fixes,
            decisions: &[],
        })
    };
    assert!(
        check(&good).is_ok(),
        "anti-vacuity: the matching counts pass"
    );
    type Tamper = fn(&mut ProblemCounts);
    let cases: [(Tamper, &str, usize, usize); 9] = [
        (|p| p.total += 1, "problems", 4, 5),
        (|p| p.for_action += 1, "problems for action", 1, 2),
        (|p| p.accepted += 1, "accepted problems", 1, 2),
        (
            |p| p.information_only += 1,
            "problems that are information only",
            1,
            2,
        ),
        (
            |p| p.needs_decision += 1,
            "problems that need a decision",
            1,
            2,
        ),
        (|p| p.by_severity.critical += 1, "critical problems", 1, 2),
        (|p| p.by_severity.high += 1, "high problems", 1, 2),
        (|p| p.by_severity.medium += 1, "medium problems", 1, 2),
        (|p| p.by_severity.low += 1, "low problems", 1, 2),
    ];
    for (tamper, what, listed, sealed_n) in cases {
        let mut bad = good.clone();
        tamper(&mut bad.problems);
        let err = check(&bad).unwrap_err();
        assert_eq!(
            err,
            CountsError::SealedListDisagrees {
                what,
                listed,
                sealed: sealed_n,
            },
            "{what}"
        );
        assert_eq!(
            err.to_string(),
            blocked(&format!(
                "The sealed inspection counts {sealed_n} {what} but {listed} are listed."
            )),
            "{what}"
        );
    }
}

#[test]
fn adds_up_is_false_when_any_part_is_off() {
    let (findings, fixes, decisions) = acme_shop();
    let good = run(&findings, &fixes, &decisions).unwrap();
    assert!(good.adds_up());
    type Tamper = fn(&mut FixWorkCounts);
    let cases: [(Tamper, &str); 8] = [
        (|c| c.findings.to_do += 1, "a finding state"),
        (|c| c.accepted.total += 1, "accepted"),
        (|c| c.ruled_out.total += 1, "ruled out"),
        (|c| c.not_attempted.total += 1, "not attempted"),
        (|c| c.before.problems.total += 1, "the sealed total"),
        (|c| c.fixes.still_open += 1, "a Fix state"),
        (|c| c.findings.to_do -= 1, "a finding state, down"),
        (|c| c.fixes.to_do -= 1, "a Fix state, down"),
    ];
    for (tamper, what) in cases {
        let mut bad = good.clone();
        tamper(&mut bad);
        assert!(!bad.adds_up(), "{what}");
    }
}

#[test]
fn state_counts_total_and_of_read_each_field() {
    let s = StateCounts {
        to_do: 1,
        building: 2,
        awaiting_approval: 4,
        verified: 8,
        delivered: 16,
        merged: 32,
        not_requested: 64,
        could_not_verify: 128,
        still_open: 256,
        approved_not_verified: 1000,
        delivered_not_verified: 2000,
        merged_not_verified: 4000,
    };
    assert_eq!(s.total(), 511);
    let each = [
        (WorkState::ToDo, 1),
        (WorkState::Building, 2),
        (WorkState::AwaitingApproval, 4),
        (WorkState::Verified, 8),
        (WorkState::Delivered, 16),
        (WorkState::Merged, 32),
        (WorkState::NotRequested, 64),
        (WorkState::CouldNotVerify, 128),
        (WorkState::StillOpen, 256),
    ];
    for (state, n) in each {
        assert_eq!(s.of(state), n, "{state:?}");
    }
    assert_eq!(
        s.strip(),
        [
            ("To do", 1),
            ("Building", 2),
            ("Awaiting approval", 4),
            ("Verified", 8),
            ("Delivered", 16),
            ("Merged", 32),
            ("Not requested", 64),
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// The before counts come from the sealed counts, through the existing counts path.

#[test]
fn before_counts_equal_the_sealed_package_counts_exactly() {
    use crate::onboard::Finding;
    use crate::report_export::{finding_key, report_counts, ReportOptions, ReviewedReport};

    let row = |rule: &str, path: &str, line: usize, severity: &str| Finding {
        repo: "acme-shop/web".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("made-up line {line} of {path}"),
        detail: format!("made-up detail for {rule}"),
        ..Finding::default()
    };
    let mut held = row("SYN-PAY-1", "src/pay.ts", 4, "critical");
    held.needs_review = true;
    let mut report = crate::release_gate::test_scan_report();
    report.repos = vec!["acme-shop/web".to_string()];
    report.findings = vec![
        row("SYN-CART-1", "src/cart.ts", 10, "high"),
        // The same place as the row above: one finding, headed by the high row.
        row("SYN-CART-2", "src/cart.ts", 10, "medium"),
        held,
        row("SYN-SEARCH-1", "src/search.ts", 22, "medium"),
    ];
    report.provenance.audited_rule_ids = ["SYN-CART-1", "SYN-CART-2", "SYN-PAY-1", "SYN-SEARCH-1"]
        .into_iter()
        .map(String::from)
        .collect();
    let sealed_report = report.seal();
    let sealed_counts = report_counts(
        &ReviewedReport::unreviewed(&sealed_report, &HashMap::new()),
        None,
        &ReportOptions::default(),
    );
    assert_eq!(
        sealed_counts.problems.total, 3,
        "anti-vacuity: three places"
    );
    assert_eq!(sealed_counts.problems.needs_decision, 1);
    assert_eq!(sealed_counts.problems.for_action, 2);

    let key_of = |rule: &str| {
        FindingKey::new(finding_key(
            sealed_report
                .findings
                .iter()
                .find(|f| f.rule_id == rule)
                .expect("the made-up row"),
        ))
    };
    let findings = [
        SealedFinding {
            key: key_of("SYN-CART-1"),
            severity: "high".to_string(),
            class: FOR_ACTION,
        },
        SealedFinding {
            key: key_of("SYN-PAY-1"),
            severity: "critical".to_string(),
            class: PlaceClass::NeedsDecision,
        },
        SealedFinding {
            key: key_of("SYN-SEARCH-1"),
            severity: "medium".to_string(),
            class: FOR_ACTION,
        },
    ];
    let fixes = [
        FixWork {
            id: FixId::new("fx-cart"),
            findings: vec![key_of("SYN-CART-1")],
            state: FixState::VerifiedFixed,
        },
        FixWork {
            id: FixId::new("fx-search"),
            findings: vec![key_of("SYN-SEARCH-1")],
            state: FixState::ToDo,
        },
    ];
    let c = fix_work_counts(&FixWorkInput {
        sealed_counts: &sealed_counts,
        sealed_findings: &findings,
        fixes: &fixes,
        decisions: &[],
    })
    .expect("the made-up package adds up");
    assert_eq!(c.before, sealed_counts);
    assert!(c.adds_up());
    assert_eq!(c.not_attempted.awaiting_decision, 1);
}

// ---------------------------------------------------------------------------------------------
// Names and shapes.

#[test]
fn a_finding_is_named_by_the_row_id_the_package_prints() {
    let k = key("cart");
    assert_eq!(k.printed_id(), crate::report_export::site_id(k.as_str()));
    assert_eq!(k.printed_id().len(), 16);
    assert_eq!(FixId::new("fx01").as_str(), "fx01");
}

#[test]
fn the_counts_serialize_with_plain_names() {
    let findings = [
        sealed("cart", "high", FOR_ACTION),
        sealed("raw-sql", "critical", PlaceClass::NeedsDecision),
    ];
    let c = run(
        &findings,
        &[fix("fx01", &["cart"], FixState::AwaitingApproval)],
        &[decide(
            "raw-sql",
            DecisionOutcome::RuledOut,
            Some("Sam at Acme"),
        )],
    )
    .unwrap();
    let json = serde_json::to_value(&c).unwrap();
    assert_eq!(json["fixes"]["awaiting_approval"], 1);
    assert_eq!(
        json["per_finding"][0]["outcome"],
        serde_json::json!({"outcome": "in_fix", "fix": "fx01", "state": "awaiting_approval"})
    );
    assert_eq!(
        json["per_finding"][1]["outcome"],
        serde_json::json!({
            "outcome": "ruled_out",
            "decided_by": {"decided": "at_fix_time", "client_person": "Sam at Acme"}
        })
    );
    assert_eq!(json["before"]["problems"]["total"], 2);
}
