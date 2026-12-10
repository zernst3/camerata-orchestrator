//! The hand-over reader (#792) over the made-up `acme-shop` engagement. Made-up data only.

use super::*;
use crate::fix_verification_fixture::*;
use crate::fix_work_counts::WorkState;

fn read(
    engagement: &EngagementStatus,
    hand_over: &HandOver,
) -> Result<VerificationStart, StartRefusal> {
    read_hand_over(StartInput {
        engagement,
        hand_over: Some(hand_over),
        library: &loaded(),
    })
}

fn refusal(hand_over: &HandOver) -> StartRefusal {
    read(&closed(), hand_over).expect_err("the hand-over must be refused")
}

fn all_merged() -> HandOver {
    let mut h = hand_over();
    h.repositories[0].families.truncate(2);
    h.repositories.truncate(1);
    h.findings
        .retain(|f| !matches!(&f.outcome, FindingOutcome::InFix { fix, .. } if fix.as_str() == "fx05" || fix.as_str() == "fx06"));
    h
}

#[test]
fn reads_the_base_inspection_the_pinned_rules_and_the_kind() {
    let start = read(&closed(), &hand_over()).expect("the acme-shop hand-over is whole");
    assert_eq!(start.kind, InspectionKind::FixVerification);
    assert_eq!(start.base_inspection, BASE_ID);
    assert_eq!(start.base_inspection_date, BASE_DATE);
    assert_eq!(start.rules_fingerprint, RULES_FP);
    assert_eq!(start.hand_over_closed_at, CLOSED_AT);
}

#[test]
fn inspects_each_repository_at_its_merged_commit_with_merged_families_only() {
    let start = read(&closed(), &hand_over()).unwrap();
    assert_eq!(
        start.repositories,
        vec![
            RepositoryToInspect {
                repository: WEB.to_string(),
                commit: Some(WEB_MERGED.to_string()),
                merged_families: vec!["F-1".to_string(), "F-2".to_string()],
            },
            RepositoryToInspect {
                repository: API.to_string(),
                commit: None,
                merged_families: vec![],
            },
        ]
    );
}

#[test]
fn lists_every_family_that_is_not_merged() {
    let start = read(&closed(), &hand_over()).unwrap();
    assert_eq!(
        start.not_merged,
        vec![
            NotMergedFamily {
                repository: WEB.to_string(),
                family: "F-3".to_string(),
                delivered: true,
            },
            NotMergedFamily {
                repository: API.to_string(),
                family: "F-4".to_string(),
                delivered: false,
            },
        ]
    );
}

#[test]
fn carries_the_fix_outcome_of_every_finding() {
    let start = read(&closed(), &hand_over()).unwrap();
    assert_eq!(start.findings, findings());
}

#[test]
fn the_dialog_names_the_inspection_the_rules_each_repository_and_the_unmerged_families() {
    let start = read(&closed(), &hand_over()).unwrap();
    let dialog = start.dialog();
    assert_eq!(dialog.title, "Start verification inspection");
    assert_eq!(
        dialog.lines,
        vec![
            "Original inspection: insp-acme-shop-0412 of 2026-10-02.".to_string(),
            "Same rule library as the original inspection.".to_string(),
            "acme-shop/web: inspect commit 1111111, merged F-1 and F-2.".to_string(),
            "acme-shop/api: nothing merged, not inspected.".to_string(),
            "The verification covers merged work only. 2 Families are not merged.".to_string(),
            "Not merged: F-3 in acme-shop/web (delivered, not merged) and F-4 in acme-shop/api (not delivered).".to_string(),
        ]
    );
    assert_eq!(dialog.start_label, "Start with merged work only");
}

#[test]
fn three_merged_families_are_listed_without_a_serial_comma() {
    let mut h = all_merged();
    h.repositories[0]
        .families
        .push(family("F-5", vec![fix("fx08", "Fix 8")], merged(F3_COMMIT)));
    let start = read(&closed(), &h).unwrap();
    assert_eq!(
        start.dialog().lines[2],
        "acme-shop/web: inspect commit 1111111, merged F-1, F-2 and F-5."
    );
}

#[test]
fn one_unmerged_family_is_singular() {
    let mut h = all_merged();
    h.repositories[0].families.push(family(
        "F-3",
        vec![fix("fx05", "Fix 5")],
        delivered(F3_COMMIT),
    ));
    let start = read(&closed(), &h).unwrap();
    assert_eq!(
        start.not_merged_line().as_deref(),
        Some("The verification covers merged work only. 1 Family is not merged.")
    );
    let lines = start.dialog().lines;
    assert_eq!(
        lines[lines.len() - 2..],
        [
            "The verification covers merged work only. 1 Family is not merged.".to_string(),
            "Not merged: F-3 in acme-shop/web (delivered, not merged).".to_string(),
        ]
    );
}

#[test]
fn every_family_merged_has_no_not_merged_line_and_a_plain_start() {
    let start = read(&closed(), &all_merged()).unwrap();
    assert!(start.not_merged.is_empty());
    assert_eq!(start.not_merged_line(), None);
    let dialog = start.dialog();
    assert_eq!(dialog.start_label, "Start verification");
    assert!(!dialog.lines.iter().any(|l| l.contains("not merged")));
}

#[test]
fn an_open_or_reopened_engagement_is_refused() {
    for engagement in [
        EngagementStatus::Open,
        EngagementStatus::Reopened {
            reopened_on: "2026-12-01".to_string(),
        },
    ] {
        let r = read(&engagement, &hand_over()).unwrap_err();
        assert_eq!(r, StartRefusal::NotClosed);
        assert_eq!(
            r.sentence(),
            "Not started: the Fix engagement is not closed. Close it first."
        );
    }
}

#[test]
fn a_closed_engagement_without_a_hand_over_is_refused() {
    let r = read_hand_over(StartInput {
        engagement: &closed(),
        hand_over: None,
        library: &loaded(),
    })
    .unwrap_err();
    assert_eq!(r, StartRefusal::NoHandOver);
    assert_eq!(
        r.sentence(),
        "Not started: the closed engagement has no hand-over. Reopen it and close it again."
    );
}

#[test]
fn a_hand_over_without_its_base_inspection_or_rules_is_refused() {
    let mut h = hand_over();
    h.base.id = " ".to_string();
    assert_eq!(refusal(&h), StartRefusal::NoBaseInspection);
    assert_eq!(
        refusal(&h).sentence(),
        "Not started: the hand-over names no original inspection."
    );

    let mut h = hand_over();
    h.base.rules_fingerprint = String::new();
    assert_eq!(refusal(&h), StartRefusal::NoRuleLibraryPinned);
    assert_eq!(
        refusal(&h).sentence(),
        "Not started: the hand-over names no rule library for the original inspection."
    );
}

#[test]
fn a_rule_library_that_cannot_be_loaded_is_refused_with_its_reason() {
    let library = PinnedLibrary::NotLoaded {
        reason: "rule SEC-12 no longer parses".to_string(),
    };
    let r = read_hand_over(StartInput {
        engagement: &closed(),
        hand_over: Some(&hand_over()),
        library: &library,
    })
    .unwrap_err();
    assert_eq!(
        r.sentence(),
        "Not started: the original inspection's rule library could not be loaded (rule SEC-12 no longer parses)."
    );
}

#[test]
fn another_rule_library_is_refused() {
    let library = PinnedLibrary::Loaded {
        fingerprint: "rules-fp-current".to_string(),
    };
    let r = read_hand_over(StartInput {
        engagement: &closed(),
        hand_over: Some(&hand_over()),
        library: &library,
    })
    .unwrap_err();
    assert_eq!(r, StartRefusal::RuleLibraryDiffers);
    assert_eq!(
        r.sentence(),
        "Not started: the rule library that loaded is not the original inspection's."
    );
}

#[test]
fn a_hand_over_that_does_not_hold_together_is_refused_naming_the_part() {
    let mut h = hand_over();
    h.repositories[1].repository = WEB.to_string();
    assert_eq!(
        refusal(&h).sentence(),
        "Not started: the hand-over lists repository acme-shop/web twice."
    );

    let mut h = hand_over();
    h.repositories[1].families[0].id = "F-1".to_string();
    assert_eq!(
        refusal(&h).sentence(),
        "Not started: the hand-over lists Family F-1 twice."
    );

    let mut h = hand_over();
    h.repositories[1].families[0]
        .fixes
        .push(fix("fx01", "Fix 1"));
    assert_eq!(
        refusal(&h).sentence(),
        "Not started: the hand-over lists Fix 1 twice."
    );

    let mut h = hand_over();
    h.not_requested.push(fix("fx03", "Fix 3"));
    assert_eq!(
        refusal(&h),
        StartRefusal::FixTwice {
            fix: "Fix 3".to_string()
        }
    );

    let mut h = hand_over();
    h.repositories[0].families[1].delivery = merged("  ");
    assert_eq!(
        refusal(&h).sentence(),
        "Not started: Family F-2 has no commit."
    );

    let mut h = hand_over();
    h.repositories[0].families[2].delivery = delivered("");
    assert_eq!(
        refusal(&h),
        StartRefusal::NoCommit {
            family: "F-3".to_string()
        }
    );

    let mut h = hand_over();
    h.repositories[0].merged_commit = None;
    assert_eq!(
        refusal(&h).sentence(),
        "Not started: acme-shop/web has merged Families but no merged commit."
    );

    let mut h = hand_over();
    h.repositories[0].merged_commit = Some(String::new());
    assert_eq!(
        refusal(&h),
        StartRefusal::NoMergedCommit {
            repository: WEB.to_string()
        }
    );

    let mut h = hand_over();
    let again = h.findings[0].clone();
    h.findings.push(again);
    assert_eq!(
        refusal(&h).sentence(),
        format!(
            "Not started: the hand-over lists finding {} twice.",
            row("cart")
        )
    );

    let mut h = hand_over();
    h.findings.push(finding(
        "orphan",
        "high",
        in_fix("fx99", WorkState::Merged, true),
    ));
    assert_eq!(
        refusal(&h).sentence(),
        "Not started: a finding is held by Fix fx99, which the hand-over does not name."
    );
}

#[test]
fn nothing_merged_is_refused() {
    let mut h = hand_over();
    h.repositories[0].families[0].delivery = delivered(F1_COMMIT);
    h.repositories[0].families[1].delivery = FamilyDelivery::NotDelivered;
    h.repositories[0].merged_commit = None;
    let r = refusal(&h);
    assert_eq!(r, StartRefusal::NothingMerged);
    assert_eq!(
        r.sentence(),
        "Not started: no Family is merged yet. Refresh pull requests once the client merges."
    );
}

#[test]
fn a_closed_engagement_is_checked_before_the_rule_library() {
    let library = PinnedLibrary::NotLoaded {
        reason: "missing".to_string(),
    };
    let r = read_hand_over(StartInput {
        engagement: &EngagementStatus::Open,
        hand_over: None,
        library: &library,
    })
    .unwrap_err();
    assert_eq!(r, StartRefusal::NotClosed);
}

#[test]
fn the_start_serialises_its_kind_as_a_fix_verification() {
    let start = read(&closed(), &hand_over()).unwrap();
    let json = serde_json::to_value(&start).unwrap();
    assert_eq!(json["kind"], "fix_verification");
    assert_eq!(json["rules_fingerprint"], RULES_FP);
    assert!(
        !json.to_string().contains("src/cart.ts"),
        "no raw site key leaves the reader"
    );
}

// ---- Reopening blocks export of an unreleased verification --------------------------------

#[test]
fn an_unreleased_verification_of_the_current_close_may_export() {
    let start = read(&closed(), &hand_over()).unwrap();
    assert_eq!(export_refusal(&closed(), &start, false), None);
}

#[test]
fn reopening_blocks_export_of_an_unreleased_verification() {
    let start = read(&closed(), &hand_over()).unwrap();
    let reopened = EngagementStatus::Reopened {
        reopened_on: "2026-12-01".to_string(),
    };
    assert_eq!(
        export_refusal(&reopened, &start, false).as_deref(),
        Some("Not exported: the Fix engagement was reopened on 2026-12-01. Close it again, then start a new verification.")
    );
    assert_eq!(
        export_refusal(&EngagementStatus::Open, &start, false).as_deref(),
        Some("Not exported: the Fix engagement is open. Close it, then start a new verification.")
    );
}

#[test]
fn closing_again_after_the_start_blocks_export_of_an_unreleased_verification() {
    let start = read(&closed(), &hand_over()).unwrap();
    let closed_again = EngagementStatus::Closed {
        closed_on: "2026-12-02".to_string(),
        closed_at: "2026-12-02T09:00:00Z".to_string(),
    };
    assert_eq!(
        export_refusal(&closed_again, &start, false).as_deref(),
        Some("Not exported: the Fix engagement was closed again on 2026-12-02, after this verification started. Start a new verification.")
    );
}

#[test]
fn a_released_verification_is_not_blocked_by_a_reopen() {
    let start = read(&closed(), &hand_over()).unwrap();
    for engagement in [
        EngagementStatus::Open,
        EngagementStatus::Reopened {
            reopened_on: "2026-12-01".to_string(),
        },
        EngagementStatus::Closed {
            closed_on: "2026-12-02".to_string(),
            closed_at: "2026-12-02T09:00:00Z".to_string(),
        },
        closed(),
    ] {
        assert_eq!(export_refusal(&engagement, &start, true), None);
    }
}
