//! Stage-to-phase and stage-to-label mapping tests.

use super::{stage_to_phase, stage_to_status_label, PhaseTab, UowStage};

#[test]
fn stage_to_phase_maps_every_stage_to_its_bucket() {
    // Intake is its own phase.
    assert_eq!(stage_to_phase(UowStage::Intake), PhaseTab::Intake);
    // Both investigation-era stages collapse into Investigation.
    assert_eq!(
        stage_to_phase(UowStage::Investigating),
        PhaseTab::Investigation
    );
    assert_eq!(
        stage_to_phase(UowStage::DecisionsApproved),
        PhaseTab::Investigation
    );
    // Development, Awaiting QA, and the terminal Signed Off all map to Development
    // (the caller separately stamps `meta.done` for SignedOff).
    assert_eq!(stage_to_phase(UowStage::Development), PhaseTab::Development);
    assert_eq!(stage_to_phase(UowStage::AwaitingQa), PhaseTab::Development);
    assert_eq!(stage_to_phase(UowStage::SignedOff), PhaseTab::Development);
}

#[test]
fn stage_to_phase_default_stage_is_intake() {
    // The default UowStage must not silently land in a non-Intake phase.
    assert_eq!(stage_to_phase(UowStage::default()), PhaseTab::Intake);
}

#[test]
fn stage_to_status_label_covers_all_stages() {
    assert_eq!(stage_to_status_label(UowStage::Intake), "Intake");
    assert_eq!(
        stage_to_status_label(UowStage::Investigating),
        "Investigating"
    );
    assert_eq!(
        stage_to_status_label(UowStage::DecisionsApproved),
        "Decisions Approved"
    );
    assert_eq!(
        stage_to_status_label(UowStage::Development),
        "In Development"
    );
    assert_eq!(stage_to_status_label(UowStage::AwaitingQa), "Awaiting QA");
    assert_eq!(stage_to_status_label(UowStage::SignedOff), "Signed Off");
}
