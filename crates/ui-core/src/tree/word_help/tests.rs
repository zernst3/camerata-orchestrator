use camerata_api_types::flag_words::flag_words;
use camerata_api_types::review::{
    DisagreementField, EscalationReason, EscalationState, OutlierReason, Stage2Disagreement,
};
use camerata_api_types::review_view::{HoldReason, Marker, SiteRow, Stage2View};
use camerata_api_types::triage_words::{
    effort_sentence, escalation_sentence, hold_sentence, marker_sentence, outlier_sentence,
    Stage1Answer, KINDS, STAGE2_EMPTY, STAGE2_OTHER_SEVERITY,
};

use super::*;
use crate::tree::tests::data;
use crate::tree::{marker_cell, marker_chips};

fn row() -> SiteRow {
    let mut row = data().rows[0].clone();
    row.stage1.real = "unclear".into();
    row.stage1.effort = Some("low".into());
    row.stage1.confidence = Some("needs-review".into());
    row.stage1.reason = "the caller is not in view".into();
    row.stage2 = None;
    row.markers.clear();
    row.held = None;
    row
}

fn stage2(row: &mut SiteRow, state: EscalationState) -> &mut Stage2View {
    row.stage2.insert(Stage2View {
        state,
        reason: None,
        why: String::new(),
        stage2_rank: None,
        global_rank: None,
        over_budget_reason: None,
        outlier_reason: None,
        outlier_why: String::new(),
        subgroup_label: String::new(),
        subgroup_cause: String::new(),
        disagreements: Vec::new(),
    })
}

/// "? low" was read as a low severity: the hover says unsure first, then that low is the work,
/// then the cell in full words with the reviewer's own reason.
#[test]
fn the_stage_1_hover_says_unsure_and_a_small_fix_before_the_reason() {
    let hover = stage1_hover(&row());
    assert_eq!(
        hover,
        format!(
            "{}\n{}\n? low effort: the caller is not in view",
            Stage1Answer::Unclear.sentence(),
            effort_sentence("low").unwrap()
        )
    );
    assert!(hover.contains("not sure"), "{hover}");
    assert!(hover.contains("not the severity"), "{hover}");
}

#[test]
fn the_stage_1_hover_of_an_unread_row_says_only_that() {
    let mut row = row();
    row.stage1.real = String::new();
    assert_eq!(stage1_hover(&row), Stage1Answer::Unread.sentence());
    row.stage1.real = "yes".into();
    row.stage1.effort = None;
    row.stage1.reason = " ".into();
    row.stage1.confidence = Some("high".into());
    assert_eq!(
        stage1_hover(&row),
        format!("{}\nY", Stage1Answer::Yes.sentence())
    );
}

/// The table has no Confidence column: a confidence that says more than the answer is in the hover.
#[test]
fn a_confidence_that_differs_from_the_answer_is_in_the_stage_1_hover() {
    let mut row = row();
    row.stage1.real = "yes".into();
    let hover = stage1_hover(&row);
    assert!(
        hover.contains("Something about this row is uncertain"),
        "{hover}"
    );
    row.stage1.confidence = Some("high".into());
    assert!(!stage1_hover(&row).contains("uncertain"));
}

#[test]
fn the_stage_2_hover_says_the_sentence_and_then_the_reviewers_reason() {
    let mut row = row();
    for reason in EscalationReason::ALL {
        let s = stage2(&mut row, EscalationState::Escalated);
        s.reason = Some(reason);
        s.why = "the helper is in another file".into();
        // An outlier too: the cell shows the escalation, so the hover speaks of that.
        s.outlier_reason = Some(OutlierReason::DifferentObject);
        s.outlier_why = "a remark about the group".into();
        let hover = stage2_hover(&row);
        assert!(hover.starts_with(escalation_sentence(reason)), "{hover}");
        assert!(
            hover.ends_with(": the helper is in another file"),
            "{hover}"
        );
        assert!(hover.contains(&stage2_cell(&row)), "{hover}");
    }
}

/// An outlier that is no candidate keeps its own reason: the old hover showed the empty one of the
/// escalation.
#[test]
fn the_stage_2_hover_of_an_outlier_has_the_outliers_own_reason() {
    let mut row = row();
    for reason in OutlierReason::ALL {
        let s = stage2(&mut row, EscalationState::NotACandidate);
        s.outlier_reason = Some(reason);
        s.outlier_why = "it is about invoices".into();
        let hover = stage2_hover(&row);
        assert!(hover.starts_with(outlier_sentence(reason)), "{hover}");
        assert!(hover.ends_with(": it is about invoices"), "{hover}");
    }
}

#[test]
fn an_empty_stage_2_cell_says_what_empty_means() {
    let mut row = row();
    assert_eq!(stage2_hover(&row), STAGE2_EMPTY);
    stage2(&mut row, EscalationState::NotACandidate);
    assert_eq!(stage2_hover(&row), STAGE2_EMPTY);
    // An outlier the engine marked has no reason in this column, and it is no row to pass over.
    row.markers = vec![Marker::Outlier];
    assert_eq!(stage2_hover(&row), marker_sentence(Marker::Outlier));
}

/// The second reviewer rated the severity one step off. That puts the row on no list, so the cell is
/// empty, but there is a remark and the detail shows it.
#[test]
fn an_empty_stage_2_cell_says_when_the_second_reviewer_gave_another_severity() {
    let mut row = row();
    let s = stage2(&mut row, EscalationState::NotACandidate);
    s.disagreements = vec![Stage2Disagreement {
        field: DisagreementField::Severity,
        stage1: "medium".into(),
        mine: "low".into(),
        why: "only an admin reaches it".into(),
    }];
    assert_eq!(stage2_cell(&row), "");
    assert_eq!(stage2_hover(&row), STAGE2_OTHER_SEVERITY);
    assert!(
        crate::edits::severity_note(&row).is_some(),
        "the detail says it"
    );
    // An outlier of the engine besides: both are known.
    row.markers = vec![Marker::Outlier];
    let hover = stage2_hover(&row);
    assert!(hover.contains(marker_sentence(Marker::Outlier)), "{hover}");
    assert!(hover.contains(STAGE2_OTHER_SEVERITY), "{hover}");
    assert!(!hover.contains(STAGE2_EMPTY), "{hover}");
}

#[test]
fn the_heads_and_kinds_have_a_hover() {
    let heads: Vec<&str> = head_hovers().iter().map(|(label, _)| *label).collect();
    assert_eq!(heads, ["Kind", "Stage 1", "Stage 2"]);
    for tag in KINDS {
        let hover = kind_hover(tag);
        assert!(hover.contains(": ") && hover.ends_with('.'), "{hover}");
    }
}

/// Every chip says its marker's sentence, and says it before what is known about this row.
#[test]
fn every_marker_chip_starts_with_its_sentence() {
    let mut row = row();
    row.held = Some(HoldReason::EvidenceUnverified);
    let s = stage2(&mut row, EscalationState::Escalated);
    s.reason = Some(EscalationReason::NeedsMoreCode);
    s.global_rank = Some(12);
    s.outlier_reason = Some(OutlierReason::DifferentObject);
    s.outlier_why = "it is about invoices".into();
    for marker in Marker::PRECEDENCE {
        row.markers = vec![marker];
        let chip = marker_chips(&row).remove(0);
        assert!(chip.tip.contains(marker_sentence(marker)), "{chip:?}");
        if marker != Marker::Outlier {
            assert!(chip.tip.starts_with(marker_sentence(marker)), "{chip:?}");
        }
    }
    let tip_of = |row: &mut SiteRow, marker| {
        row.markers = vec![marker];
        marker_chips(row).remove(0).tip
    };
    let held = tip_of(&mut row, Marker::Held);
    assert!(
        held.contains(hold_sentence(HoldReason::EvidenceUnverified)),
        "{held}"
    );
    let esc = tip_of(&mut row, Marker::Escalated);
    assert!(
        esc.contains(escalation_sentence(EscalationReason::NeedsMoreCode)),
        "{esc}"
    );
    assert!(esc.contains("number 12"), "{esc}");
    let outlier = tip_of(&mut row, Marker::Outlier);
    assert!(
        outlier.starts_with(outlier_sentence(OutlierReason::DifferentObject)),
        "{outlier}"
    );
    assert!(outlier.ends_with("it is about invoices"), "{outlier}");
}

/// The chips behind "+N" explain themselves too.
#[test]
fn the_fold_says_what_each_folded_chip_means() {
    let mut row = row();
    row.markers = vec![
        Marker::Held,
        Marker::Candidate,
        Marker::Moved,
        Marker::Edited,
    ];
    let tip = marker_cell(&row).fold_tip();
    for marker in [Marker::Moved, Marker::Edited] {
        assert!(tip.contains(marker_sentence(marker)), "{tip}");
    }
}

#[test]
fn a_groups_flags_each_say_what_to_do() {
    let flags = vec![
        flag_words("summary_omits_member:src/a.rs"),
        flag_words("read_in_part:3"),
    ];
    let hover = flags_hover(&flags);
    assert!(
        hover.starts_with("The place named here differs from its group"),
        "{hover}"
    );
    for flag in &flags {
        assert!(hover.contains(flag.as_str()), "{hover}");
    }
    assert!(
        hover.contains("Part of the second AI reviewer's answer was lost"),
        "{hover}"
    );
}
