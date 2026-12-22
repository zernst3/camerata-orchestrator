//! The fix record line and the agreement check (#793) over the made-up `acme-shop` engagement.
//! Made-up data only.

use super::*;
use crate::fix_verification_fixture::*;
use crate::fix_work_counts::{DecidedBy, NotAttemptedReason, WorkState};

fn line_of(name: &str) -> String {
    let h = hand_over();
    let work = h
        .findings
        .iter()
        .find(|f| f.row_id == row(name))
        .unwrap()
        .clone();
    FixRecord::new(&h).line(&work).unwrap()
}

fn line_for(outcome: FindingOutcome) -> Result<String, RecordError> {
    let h = hand_over();
    FixRecord::new(&h).line(&finding("any", "high", outcome))
}

// ---- The fix record line --------------------------------------------------------------------

#[test]
fn each_outcome_prints_its_fix_record_line() {
    assert_eq!(
        line_of("cart"),
        "Fixed in Fix 1, Unit of Work U-1, merged at a1a1a1a"
    );
    assert_eq!(
        line_of("login"),
        "Fixed in Fix 3, Unit of Work U-2, merged at b2b2b2b"
    );
    assert_eq!(
        line_of("token"),
        "Fix 4 in Unit of Work U-2, merged at b2b2b2b, not verified"
    );
    assert_eq!(
        line_of("upload"),
        "Fixed in Fix 5, Unit of Work U-3, delivered at c3c3c3c, not merged"
    );
    assert_eq!(
        line_of("search"),
        "Fixed in Fix 6, Unit of Work U-4, not delivered"
    );
    assert_eq!(line_of("theme"), "Not requested");
    assert_eq!(line_of("cookie"), "Accepted by the client");
    assert_eq!(line_of("readme"), "Not attempted: information only");
}

#[test]
fn the_other_outcomes_print_their_own_words() {
    assert_eq!(
        line_for(in_fix("fx05", WorkState::Delivered, false)).unwrap(),
        "Fix 5 in Unit of Work U-3, delivered at c3c3c3c, not verified, not merged"
    );
    assert_eq!(
        line_for(in_fix("fx06", WorkState::StillOpen, false)).unwrap(),
        "Fix 6 in Unit of Work U-4: Still open"
    );
    assert_eq!(
        line_for(in_fix("fx06", WorkState::CouldNotVerify, false)).unwrap(),
        "Fix 6 in Unit of Work U-4: Could not verify"
    );
    assert_eq!(
        line_for(FindingOutcome::Accepted {
            decided_by: DecidedBy::SealedInspection
        })
        .unwrap(),
        "Accepted in the original inspection"
    );
    assert_eq!(
        line_for(FindingOutcome::RuledOut {
            decided_by: DecidedBy::AtFixTime {
                client_person: None
            }
        })
        .unwrap(),
        "Ruled out by the client"
    );
    assert_eq!(
        line_for(FindingOutcome::RuledOut {
            decided_by: DecidedBy::SealedInspection
        })
        .unwrap(),
        "Ruled out in the original inspection"
    );
    assert_eq!(
        line_for(FindingOutcome::NotAttempted {
            reason: NotAttemptedReason::AwaitingDecision
        })
        .unwrap(),
        "Not attempted: awaiting a decision"
    );
}

#[test]
fn the_word_fixed_appears_only_on_a_finding_that_counts_as_fixed() {
    let h = hand_over();
    let record = FixRecord::new(&h);
    for state in WorkState::ALL {
        for fixed in [false, true] {
            let Ok(line) = record.line(&finding("any", "high", in_fix("fx06", state, fixed)))
            else {
                continue;
            };
            assert_eq!(
                line.to_lowercase().contains("fixed"),
                fixed,
                "{state:?} fixed={fixed}: {line}"
            );
        }
    }
}

#[test]
fn a_line_that_cannot_be_written_is_refused() {
    let r = line_for(in_fix("fx99", WorkState::Merged, true)).unwrap_err();
    assert_eq!(
        r,
        RecordError::FixNotNamed {
            fix: "fx99".to_string()
        }
    );
    assert_eq!(
        r.sentence(),
        "The fix record cannot be written: the hand-over does not name Fix fx99."
    );

    // Fix 5 is in U-3, delivered but not merged: a Merged outcome contradicts it.
    let r = line_for(in_fix("fx05", WorkState::Merged, true)).unwrap_err();
    assert_eq!(
        r.sentence(),
        "The fix record cannot be written: Fix 5 reads Merged but Unit of Work U-3 is delivered, not merged."
    );
    // Fix 6 is in U-4, never delivered.
    let r = line_for(in_fix("fx06", WorkState::Delivered, true)).unwrap_err();
    assert_eq!(
        r.sentence(),
        "The fix record cannot be written: Fix 6 reads Delivered but Unit of Work U-4 is not delivered."
    );
    let r = line_for(in_fix("fx01", WorkState::Delivered, true)).unwrap_err();
    assert_eq!(
        r.sentence(),
        "The fix record cannot be written: Fix 1 reads Delivered but Unit of Work U-1 is merged."
    );

    // A Unit of Work is as far as its least advanced Fix, so a delivered or merged Unit of Work
    // cannot hold a Fix below Verified.
    let r = line_for(in_fix("fx03", WorkState::StillOpen, false)).unwrap_err();
    assert_eq!(
        r.sentence(),
        "The fix record cannot be written: Fix 3 reads Still open but Unit of Work U-2 is merged."
    );
    let r = line_for(in_fix("fx05", WorkState::ToDo, false)).unwrap_err();
    assert_eq!(
        r.sentence(),
        "The fix record cannot be written: Fix 5 reads To do but Unit of Work U-3 is delivered, not merged."
    );
    for state in [
        WorkState::ToDo,
        WorkState::Building,
        WorkState::AwaitingApproval,
        WorkState::CouldNotVerify,
        WorkState::StillOpen,
    ] {
        for fix in ["fx01", "fx03", "fx05"] {
            assert!(
                matches!(
                    line_for(in_fix(fix, state, false)),
                    Err(RecordError::DeliveryDisagrees { .. })
                ),
                "{fix} at {state:?} in a delivered or merged Unit of Work"
            );
        }
        assert!(
            line_for(in_fix("fx06", state, false)).is_ok(),
            "{state:?} in U-4"
        );
    }

    // A fixed mark on a state that never counts as fixed, or none on Verified.
    let r = line_for(in_fix("fx06", WorkState::StillOpen, true)).unwrap_err();
    assert_eq!(
        r.sentence(),
        "The fix record cannot be written: Fix 6 is marked fixed in a state that does not count as fixed."
    );
    assert_eq!(
        line_for(in_fix("fx06", WorkState::Verified, false)).unwrap_err(),
        RecordError::FixedMarkDisagrees {
            fix: "Fix 6".to_string(),
            marked_fixed: false,
        }
    );
    assert_eq!(
        line_for(in_fix("fx06", WorkState::Verified, false))
            .unwrap_err()
            .sentence(),
        "The fix record cannot be written: Fix 6 reads Verified but is not marked fixed."
    );
    // Not requested is in no Unit of Work; a Not requested Fix that is in a Unit of Work is not.
    assert_eq!(
        line_for(in_fix("fx07", WorkState::Merged, true))
            .unwrap_err()
            .sentence(),
        "The fix record cannot be written: Fix 7 reads Merged but it was not requested."
    );
    assert_eq!(
        line_for(in_fix("fx03", WorkState::NotRequested, false))
            .unwrap_err()
            .sentence(),
        "The fix record cannot be written: Fix 3 reads Not requested but Unit of Work U-2 holds it."
    );
}

// ---- The agreement check, per combination ---------------------------------------------------

use ReinspectionStatus::{Fixed, NotReinspected, StillOpen};

#[test]
fn every_claim_and_status_combination_agrees_or_is_held_as_ruled() {
    let table = [
        (RecordClaim::FixedAndMerged, Fixed, true),
        (RecordClaim::FixedAndMerged, StillOpen, false),
        (RecordClaim::FixedAndMerged, NotReinspected, false),
        (RecordClaim::MergedNotVerified, Fixed, true),
        (RecordClaim::MergedNotVerified, StillOpen, true),
        (RecordClaim::MergedNotVerified, NotReinspected, false),
        (RecordClaim::NotInMergedCode, Fixed, false),
        (RecordClaim::NotInMergedCode, StillOpen, true),
        (RecordClaim::NotInMergedCode, NotReinspected, true),
    ];
    for (claim, status, want) in table {
        assert_eq!(agrees(claim, status), want, "{claim:?} with {status:?}");
    }
}

#[test]
fn each_outcome_makes_its_claim() {
    assert_eq!(
        RecordClaim::of(&in_fix("fx01", WorkState::Merged, true)),
        RecordClaim::FixedAndMerged
    );
    assert_eq!(
        RecordClaim::of(&in_fix("fx04", WorkState::Merged, false)),
        RecordClaim::MergedNotVerified
    );
    for state in WorkState::ALL {
        if state == WorkState::Merged {
            continue;
        }
        for fixed in [false, true] {
            assert_eq!(
                RecordClaim::of(&in_fix("fx01", state, fixed)),
                RecordClaim::NotInMergedCode,
                "{state:?}"
            );
        }
    }
    for outcome in [
        FindingOutcome::Accepted {
            decided_by: DecidedBy::SealedInspection,
        },
        FindingOutcome::RuledOut {
            decided_by: DecidedBy::SealedInspection,
        },
        FindingOutcome::NotAttempted {
            reason: NotAttemptedReason::InformationOnly,
        },
    ] {
        assert_eq!(RecordClaim::of(&outcome), RecordClaim::NotInMergedCode);
    }
}

#[test]
fn the_statuses_print_the_verification_views_words() {
    assert_eq!(Fixed.label(), "Fixed");
    assert_eq!(StillOpen.label(), "Still open");
    assert_eq!(NotReinspected.label(), "Not re-inspected");
}

#[test]
fn the_held_line_is_one_sentence_naming_both_values() {
    assert_eq!(
        held_sentence("Fixed in Fix 3, Unit of Work U-2, merged at b2b2b2b", StillOpen),
        "The fix record says \"Fixed in Fix 3, Unit of Work U-2, merged at b2b2b2b\" but the re-inspection says \"Still open\"."
    );
}

// ---- The check over the Verification view ---------------------------------------------------

/// The five original critical and high problems with statuses that all agree.
fn agreeing_rows() -> Vec<VerificationRow> {
    vec![
        VerificationRow {
            row_id: row("cart"),
            status: Fixed,
        },
        VerificationRow {
            row_id: row("login"),
            status: Fixed,
        },
        VerificationRow {
            row_id: row("token"),
            status: StillOpen,
        },
        VerificationRow {
            row_id: row("upload"),
            status: StillOpen,
        },
        VerificationRow {
            row_id: row("search"),
            status: NotReinspected,
        },
        VerificationRow {
            row_id: row("cookie"),
            status: StillOpen,
        },
    ]
}

fn set(rows: &mut [VerificationRow], name: &str, status: ReinspectionStatus) {
    rows.iter_mut()
        .find(|r| r.row_id == row(name))
        .unwrap()
        .status = status;
}

#[test]
fn every_critical_and_high_row_shows_its_fix_record_line() {
    let report = check_agreement(&hand_over(), &agreeing_rows(), &[]).unwrap();
    let lines: Vec<(String, &str, &str)> = report
        .rows
        .iter()
        .map(|r| (r.row_id.clone(), r.severity, r.record_line.as_str()))
        .collect();
    assert_eq!(
        lines,
        vec![
            (
                row("cart"),
                "critical",
                "Fixed in Fix 1, Unit of Work U-1, merged at a1a1a1a"
            ),
            (
                row("login"),
                "high",
                "Fixed in Fix 3, Unit of Work U-2, merged at b2b2b2b"
            ),
            (
                row("token"),
                "high",
                "Fix 4 in Unit of Work U-2, merged at b2b2b2b, not verified"
            ),
            (
                row("upload"),
                "high",
                "Fixed in Fix 5, Unit of Work U-3, delivered at c3c3c3c, not merged"
            ),
            (
                row("search"),
                "critical",
                "Fixed in Fix 6, Unit of Work U-4, not delivered"
            ),
            (row("cookie"), "high", "Accepted by the client"),
        ]
    );
    assert!(report.held().is_empty());
    assert_eq!(report.gate_line(), None);
    assert_eq!(report.export_refusal(), None);
}

#[test]
fn a_disagreement_is_held_with_one_sentence_and_refuses_export() {
    let mut rows = agreeing_rows();
    set(&mut rows, "login", StillOpen);
    let report = check_agreement(&hand_over(), &rows, &[]).unwrap();
    let held = report.held();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].row_id, row("login"));
    assert_eq!(
        held[0].held.as_deref(),
        Some("The fix record says \"Fixed in Fix 3, Unit of Work U-2, merged at b2b2b2b\" but the re-inspection says \"Still open\".")
    );
    assert_eq!(
        report.gate_line().as_deref(),
        Some("1 critical or high status disagrees with its fix record.")
    );
    assert_eq!(
        report.export_refusal().as_deref(),
        Some("Not exported: 1 critical or high status disagrees with its fix record.")
    );
}

#[test]
fn the_reverse_disagreement_is_held_too_and_the_count_is_plural() {
    let mut rows = agreeing_rows();
    set(&mut rows, "upload", Fixed); // delivered, not merged, yet fixed in the merged code
    set(&mut rows, "cart", NotReinspected); // fixed and merged, but the merged code not read
    let report = check_agreement(&hand_over(), &rows, &[]).unwrap();
    let held: Vec<&str> = report
        .held()
        .iter()
        .map(|r| r.record_line.as_str())
        .collect();
    assert_eq!(
        held,
        vec![
            "Fixed in Fix 1, Unit of Work U-1, merged at a1a1a1a",
            "Fixed in Fix 5, Unit of Work U-3, delivered at c3c3c3c, not merged",
        ]
    );
    assert_eq!(
        report.gate_line().as_deref(),
        Some("2 critical or high statuses disagree with their fix record.")
    );
}

#[test]
fn a_settlement_of_the_same_two_values_releases_the_row() {
    let mut rows = agreeing_rows();
    set(&mut rows, "login", StillOpen);
    let settlement = Settlement {
        row_id: row("login"),
        record_line: "Fixed in Fix 3, Unit of Work U-2, merged at b2b2b2b".to_string(),
        status: StillOpen,
    };
    let report = check_agreement(&hand_over(), &rows, std::slice::from_ref(&settlement)).unwrap();
    assert!(report.held().is_empty());
    let login = report
        .rows
        .iter()
        .find(|r| r.row_id == row("login"))
        .unwrap();
    assert!(login.settled);
    assert_eq!(login.held, None);
    assert_eq!(report.export_refusal(), None);

    // A settlement on a row that agrees changes nothing.
    let report = check_agreement(&hand_over(), &agreeing_rows(), &[settlement]).unwrap();
    assert!(report.rows.iter().all(|r| !r.settled));
}

#[test]
fn a_settlement_of_other_values_does_not_release_the_row() {
    let mut rows = agreeing_rows();
    set(&mut rows, "login", NotReinspected);
    let stale_status = Settlement {
        row_id: row("login"),
        record_line: "Fixed in Fix 3, Unit of Work U-2, merged at b2b2b2b".to_string(),
        status: StillOpen,
    };
    let stale_line = Settlement {
        row_id: row("login"),
        record_line: "Fixed in Fix 3, Unit of Work U-2, merged at 0000000".to_string(),
        status: NotReinspected,
    };
    let other_row = Settlement {
        row_id: row("cart"),
        record_line: "Fixed in Fix 3, Unit of Work U-2, merged at b2b2b2b".to_string(),
        status: NotReinspected,
    };
    let report =
        check_agreement(&hand_over(), &rows, &[stale_status, stale_line, other_row]).unwrap();
    assert_eq!(report.held().len(), 1);
    assert!(!report.held()[0].settled);
}

#[test]
fn medium_and_low_problems_are_not_checked() {
    let report = check_agreement(&hand_over(), &agreeing_rows(), &[]).unwrap();
    assert!(!report
        .rows
        .iter()
        .any(|r| r.row_id == row("theme") || r.row_id == row("readme")));
}

#[test]
fn a_view_that_is_not_the_original_critical_and_high_problems_is_refused() {
    let mut rows = agreeing_rows();
    rows.retain(|r| r.row_id != row("search"));
    let e = check_agreement(&hand_over(), &rows, &[]).unwrap_err();
    assert_eq!(
        e,
        AgreementError::NoStatus {
            row_id: row("search")
        }
    );
    assert_eq!(
        e.sentence(),
        format!(
            "Not checked: the verification has no status for {}.",
            row("search")
        )
    );

    let mut rows = agreeing_rows();
    rows.push(VerificationRow {
        row_id: row("cart"),
        status: StillOpen,
    });
    let e = check_agreement(&hand_over(), &rows, &[]).unwrap_err();
    assert_eq!(
        e.sentence(),
        format!("Not checked: the verification lists {} twice.", row("cart"))
    );

    for name in ["theme", "nowhere"] {
        let mut rows = agreeing_rows();
        rows.push(VerificationRow {
            row_id: row(name),
            status: StillOpen,
        });
        let e = check_agreement(&hand_over(), &rows, &[]).unwrap_err();
        assert_eq!(
            e.sentence(),
            format!(
                "Not checked: {} is not an original critical or high problem.",
                row(name)
            )
        );
    }
}

#[test]
fn a_record_that_cannot_be_written_refuses_the_check() {
    let mut h = hand_over();
    h.findings[1].outcome = in_fix("fx99", WorkState::Merged, true);
    let e = check_agreement(&h, &agreeing_rows(), &[]).unwrap_err();
    assert_eq!(
        e.sentence(),
        "The fix record cannot be written: the hand-over does not name Fix fx99."
    );
}

#[test]
fn the_report_serialises_the_column_and_the_held_line() {
    let mut rows = agreeing_rows();
    set(&mut rows, "login", StillOpen);
    let json = serde_json::to_value(check_agreement(&hand_over(), &rows, &[]).unwrap()).unwrap();
    let login = &json["rows"][1];
    assert_eq!(
        login["record_line"],
        "Fixed in Fix 3, Unit of Work U-2, merged at b2b2b2b"
    );
    assert_eq!(login["status"], "still_open");
    assert!(login["held"].as_str().unwrap().contains("Still open"));
    assert!(
        !json.to_string().contains("src/login.ts"),
        "no raw site key in the report"
    );
}

// ---- A finding several Fixes hold (product owner ruling on #793, 2026-12-10) ----------------

/// The upload finding held by Fix 5 (U-3, delivered, not merged; it is counted there) and by
/// Fix 3 (U-2, merged). Listed out of Fix order on purpose.
fn upload_held_by_fix_3_and_fix_5() -> HandOver {
    let mut h = hand_over();
    h.shared = vec![shared(
        "upload",
        &[("fx05", WorkState::Delivered), ("fx03", WorkState::Merged)],
    )];
    h
}

#[test]
fn a_held_finding_several_fixes_hold_names_each_fix_and_how_far_it_got() {
    let mut rows = agreeing_rows();
    set(&mut rows, "upload", Fixed);
    let report = check_agreement(&upload_held_by_fix_3_and_fix_5(), &rows, &[]).unwrap();
    let held = report.held();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].row_id, row("upload"));
    assert_eq!(
        held[0].held.as_deref(),
        Some("The fix record says \"Fix 3: Merged; Fix 5: Delivered\" but the re-inspection says \"Fixed\".")
    );
    // The Fix record column still prints the line of the Fix it is counted under.
    assert_eq!(
        held[0].record_line,
        "Fixed in Fix 5, Unit of Work U-3, delivered at c3c3c3c, not merged"
    );
    assert_eq!(
        report.gate_line().as_deref(),
        Some("1 critical or high status disagrees with its fix record.")
    );

    // Settled with the column's line and the status, it is released like any held row.
    let settled = [Settlement {
        row_id: row("upload"),
        record_line: "Fixed in Fix 5, Unit of Work U-3, delivered at c3c3c3c, not merged".to_string(),
        status: Fixed,
    }];
    let report = check_agreement(&upload_held_by_fix_3_and_fix_5(), &rows, &settled).unwrap();
    assert!(report.held().is_empty());

    // A verified Fix among the holders reads Verified (Fix 6, never delivered, is after Fix 5
    // in the hand-over).
    let mut h = hand_over();
    h.shared = vec![shared(
        "upload",
        &[
            ("fx06", WorkState::Verified),
            ("fx05", WorkState::Delivered),
        ],
    )];
    assert_eq!(
        check_agreement(&h, &rows, &[]).unwrap().held()[0].held.as_deref(),
        Some("The fix record says \"Fix 5: Delivered; Fix 6: Verified\" but the re-inspection says \"Fixed\".")
    );

    // A shared finding that agrees is not held.
    let report = check_agreement(&upload_held_by_fix_3_and_fix_5(), &agreeing_rows(), &[]).unwrap();
    assert!(report.held().is_empty());
}

#[test]
fn the_same_finding_held_by_one_fix_reads_as_before() {
    let mut rows = agreeing_rows();
    set(&mut rows, "upload", Fixed);
    let report = check_agreement(&hand_over(), &rows, &[]).unwrap();
    assert_eq!(
        report.held()[0].held.as_deref(),
        Some("The fix record says \"Fixed in Fix 5, Unit of Work U-3, delivered at c3c3c3c, not merged\" but the re-inspection says \"Fixed\".")
    );
}

#[test]
fn shared_fixes_that_do_not_hold_together_refuse_the_check() {
    let rows = agreeing_rows();
    let refused = |entries: Vec<SharedFinding>| {
        let mut h = hand_over();
        h.shared = entries;
        check_agreement(&h, &rows, &[]).unwrap_err().sentence()
    };
    let up = row("upload");
    let cases = [
        (
            vec![shared(
                "upload",
                &[("fx03", WorkState::Merged), ("fx06", WorkState::Verified)],
            )],
            format!("The fix record cannot be written: the Fixes listed for finding {up} do not include the Fix it is counted under at its state."),
        ),
        (
            // The counted Fix is listed, but at a state other than the one it is counted at.
            vec![shared(
                "upload",
                &[("fx05", WorkState::Merged), ("fx03", WorkState::Merged)],
            )],
            format!("The fix record cannot be written: the Fixes listed for finding {up} do not include the Fix it is counted under at its state."),
        ),
        (
            vec![shared(
                "upload",
                &[("fx05", WorkState::Delivered), ("fx01", WorkState::Delivered)],
            )],
            "The fix record cannot be written: Fix 1 reads Delivered but Unit of Work U-1 is merged.".to_string(),
        ),
        (
            vec![shared("upload", &[("fx05", WorkState::Delivered)])],
            format!("The fix record cannot be written: the Fixes listed for finding {up} name fewer than two Fixes."),
        ),
        (
            vec![shared(
                "upload",
                &[("fx05", WorkState::Delivered), ("fx05", WorkState::Delivered)],
            )],
            format!("The fix record cannot be written: the Fixes listed for finding {up} name a Fix twice."),
        ),
        (
            vec![
                shared(
                    "upload",
                    &[("fx05", WorkState::Delivered), ("fx03", WorkState::Merged)],
                ),
                shared(
                    "upload",
                    &[("fx05", WorkState::Delivered), ("fx01", WorkState::Merged)],
                ),
            ],
            format!("The fix record cannot be written: the Fixes listed for finding {up} are listed twice."),
        ),
        (
            vec![shared(
                "cookie",
                &[("fx05", WorkState::Delivered), ("fx03", WorkState::Merged)],
            )],
            format!(
                "The fix record cannot be written: the Fixes listed for finding {} belong to no finding a Fix holds.",
                row("cookie")
            ),
        ),
        (
            vec![shared(
                "upload",
                &[("fx05", WorkState::Delivered), ("fx99", WorkState::Merged)],
            )],
            "The fix record cannot be written: the hand-over does not name Fix fx99.".to_string(),
        ),
        (
            vec![shared(
                "upload",
                &[("fx05", WorkState::Delivered), ("fx06", WorkState::Merged)],
            )],
            "The fix record cannot be written: Fix 6 reads Merged but Unit of Work U-4 is not delivered.".to_string(),
        ),
    ];
    for (entries, sentence) in cases {
        assert_eq!(refused(entries), sentence);
    }
}
