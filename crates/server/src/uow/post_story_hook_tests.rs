use super::*;
use camerata_agent::post_story_hook::{DocConvention, StoryDocEmitter};
use camerata_worktracker::investigation::DecisionRecord;
use chrono::Utc;

fn approved_decision(story: &str, slug: &str) -> DecisionRecord {
    DecisionRecord::ai_proposed(
        story,
        format!("{story}/decision/{slug}"),
        "Some decision",
        "A question?",
        "Chosen rationale",
        vec![],
        Utc::now(),
    )
    .approve(Utc::now())
}

fn make_gate_prov(story: &str) -> GateProvenance {
    let prov = GateProvenance {
        run_id: "run-hook-1".to_string(),
        mode: "scripted".to_string(),
        allow_count: 2,
        deny_count: 1,
        total_bounces: 1,
        rules_fired: vec!["SEC-NO-PATH-ESCAPE-1".to_string()],
        recorded: Utc::now().to_rfc3339(),
    };
    // Use the story param only so the compiler doesn't warn about unused.
    // The provenance is story-scoped by the caller context, not by this record.
    // (`GateProvenance` now lives in `camerata_app_core::uow`, so this
    // test-uniqueness helper is a free fn — the orphan rule forbids an inherent
    // impl on the foreign type here.)
    apply_story(prov, story)
}

/// Helper: attach the provenance run_id suffix to make tests distinct (no real
/// mutation needed; purely for test uniqueness).
fn apply_story(prov: GateProvenance, story: &str) -> GateProvenance {
    GateProvenance {
        run_id: format!("{}-{story}", prov.run_id),
        ..prov
    }
}

#[test]
fn sign_off_with_hook_emits_docs_and_records_history() {
    let dir = tempfile::tempdir().unwrap();
    let emitter = Arc::new(StoryDocEmitter::new(DocConvention::PerStoryDocs));
    let store = UowStore::new()
        .with_story_doc_hook(emitter.clone())
        .with_workspace_root(dir.path().to_path_buf());

    // Seed decisions so the hook gets real content.
    store.set_decisions("CAM-H1", vec![approved_decision("CAM-H1", "auth")]);
    // Attach gate provenance so the run_summary section is populated.
    store.record_gate_provenance("CAM-H1", make_gate_prov("CAM-H1"));

    let uow = store.sign_off("CAM-H1", "zach", "run-hook-1-CAM-H1", None);

    // The doc files must exist on disk.
    let tech = StoryDocEmitter::technical_path(dir.path(), "CAM-H1");
    let guide = StoryDocEmitter::user_path(dir.path(), "CAM-H1");
    assert!(tech.exists(), "technical doc must be written to disk");
    assert!(guide.exists(), "user guide must be written to disk");

    // The UoW history must record the doc emission.
    assert!(
        uow.history
            .iter()
            .any(|h| h.kind == "story_docs" && h.text.contains("CAM-H1")),
        "story_docs history entry must record the emitted paths for CAM-H1"
    );

    // The sign-off itself must also be in the history.
    assert!(
        uow.history.iter().any(|h| h.kind == "sign_off"),
        "sign_off history entry must still be present"
    );
}

#[test]
fn sign_off_without_hook_does_not_emit_and_has_no_docs_history() {
    let dir = tempfile::tempdir().unwrap();
    let store = UowStore::new(); // no hook attached

    store.set_decisions("CAM-H2", vec![approved_decision("CAM-H2", "auth")]);
    let uow = store.sign_off("CAM-H2", "zach", "run-1", None);

    // No files must be created.
    let tech = StoryDocEmitter::technical_path(dir.path(), "CAM-H2");
    assert!(!tech.exists(), "no doc files without a hook");

    // No story_docs history entry.
    assert!(
        !uow.history.iter().any(|h| h.kind == "story_docs"),
        "no story_docs history without a hook"
    );
}

#[test]
fn sign_off_under_unimplemented_convention_records_honest_history() {
    let dir = tempfile::tempdir().unwrap();
    // living-central-docs is recognized but NOT yet implemented — the hook no-ops.
    let emitter = Arc::new(StoryDocEmitter::new(DocConvention::LivingCentralDocs));
    let store = UowStore::new()
        .with_story_doc_hook(emitter)
        .with_workspace_root(dir.path().to_path_buf());

    store.set_decisions("CAM-H3", vec![approved_decision("CAM-H3", "auth")]);
    let uow = store.sign_off("CAM-H3", "zach", "run-1", None);

    // No files were emitted (the convention is unimplemented).
    assert!(
        !StoryDocEmitter::technical_path(dir.path(), "CAM-H3").exists(),
        "an unimplemented convention must not write files"
    );
    // But the sign-off records an HONEST history line saying so — never silent.
    assert!(
        uow.history.iter().any(|h| h.kind == "story_docs"
            && h.text.contains("not yet implemented")
            && h.text.contains("living-central-docs")),
        "an unimplemented convention must record an honest 'not yet implemented' note"
    );
}

#[test]
fn sign_off_under_mechanical_minimum_records_no_docs_history() {
    let dir = tempfile::tempdir().unwrap();
    // mechanical-minimum is an INTENTIONAL no-op — it must NOT claim it was unimplemented.
    let emitter = Arc::new(StoryDocEmitter::new(DocConvention::MechanicalMinimum));
    let store = UowStore::new()
        .with_story_doc_hook(emitter)
        .with_workspace_root(dir.path().to_path_buf());

    store.set_decisions("CAM-H4", vec![approved_decision("CAM-H4", "auth")]);
    let uow = store.sign_off("CAM-H4", "zach", "run-1", None);

    assert!(
        !uow.history.iter().any(|h| h.kind == "story_docs"),
        "an intentional no-op convention records no story_docs history"
    );
}

// ── Selection + option gating of the hook (mirrors test_tamper_guard) ──────
//
// `with_story_doc_hook_for_selections` must attach the hook ONLY when
// PROC-STORY-DOCS-1 is selected, and build the emitter with the chosen option.
// These tests prove the gap is closed: an unselected rule emits nothing even
// when sign_off runs, a selected-default emits per-story docs, and a selected
// no-op option attaches a hook that no-ops.

fn rule_sel(rule_id: &str, opt: Option<&str>) -> crate::project::RuleSelection {
    crate::project::RuleSelection {
        rule_id: rule_id.to_string(),
        chosen_option: opt.map(String::from),
        repos: vec![],
        ..Default::default()
    }
}

#[test]
fn gated_builder_does_not_attach_when_rule_not_selected() {
    let dir = tempfile::tempdir().unwrap();
    // Some OTHER rule is selected; PROC-STORY-DOCS-1 is not.
    let selections = vec![rule_sel("SOME-OTHER-RULE", None)];
    let store = UowStore::new()
        .with_story_doc_hook_for_selections(&selections)
        .with_workspace_root(dir.path().to_path_buf());

    store.set_decisions("CAM-G1", vec![approved_decision("CAM-G1", "auth")]);
    let uow = store.sign_off("CAM-G1", "zach", "run-1", None);

    let tech = StoryDocEmitter::technical_path(dir.path(), "CAM-G1");
    assert!(
        !tech.exists(),
        "no docs when PROC-STORY-DOCS-1 is not selected"
    );
    assert!(
        !uow.history.iter().any(|h| h.kind == "story_docs"),
        "no story_docs history when the rule is not selected"
    );
}

#[test]
fn gated_builder_attaches_per_story_docs_when_selected_default() {
    let dir = tempfile::tempdir().unwrap();
    // Selected with no explicit option -> corpus default (per-story-docs).
    let selections = vec![rule_sel("PROC-STORY-DOCS-1", None)];
    let store = UowStore::new()
        .with_story_doc_hook_for_selections(&selections)
        .with_workspace_root(dir.path().to_path_buf());

    store.set_decisions("CAM-G2", vec![approved_decision("CAM-G2", "auth")]);
    let uow = store.sign_off("CAM-G2", "zach", "run-1", None);

    let tech = StoryDocEmitter::technical_path(dir.path(), "CAM-G2");
    let guide = StoryDocEmitter::user_path(dir.path(), "CAM-G2");
    assert!(
        tech.exists(),
        "selected default must emit the technical doc"
    );
    assert!(guide.exists(), "selected default must emit the user guide");
    assert!(
        uow.history
            .iter()
            .any(|h| h.kind == "story_docs" && h.text.contains("CAM-G2")),
        "story_docs history must record emission for the selected rule"
    );
}

#[test]
fn gated_builder_attaches_but_noops_for_mechanical_minimum_option() {
    let dir = tempfile::tempdir().unwrap();
    // Selected, but the chosen option is the explicit no-op convention.
    let selections = vec![rule_sel("PROC-STORY-DOCS-1", Some("mechanical-minimum"))];
    let store = UowStore::new()
        .with_story_doc_hook_for_selections(&selections)
        .with_workspace_root(dir.path().to_path_buf());

    store.set_decisions("CAM-G3", vec![approved_decision("CAM-G3", "auth")]);
    let uow = store.sign_off("CAM-G3", "zach", "run-1", None);

    // Hook is attached (rule selected) but the emitter no-ops for this option,
    // so no files and no story_docs history entry.
    let tech = StoryDocEmitter::technical_path(dir.path(), "CAM-G3");
    assert!(
        !tech.exists(),
        "mechanical-minimum option must not write docs"
    );
    assert!(
        !uow.history.iter().any(|h| h.kind == "story_docs"),
        "no story_docs history for a no-op convention"
    );
}

#[test]
fn sign_off_with_noop_convention_records_no_docs_history() {
    let dir = tempfile::tempdir().unwrap();
    let emitter = Arc::new(StoryDocEmitter::new(DocConvention::MechanicalMinimum));
    let store = UowStore::new()
        .with_story_doc_hook(emitter)
        .with_workspace_root(dir.path().to_path_buf());

    store.set_decisions("CAM-H3", vec![approved_decision("CAM-H3", "auth")]);
    let uow = store.sign_off("CAM-H3", "zach", "run-1", None);

    // No docs emitted for mechanical-minimum.
    let tech = StoryDocEmitter::technical_path(dir.path(), "CAM-H3");
    assert!(!tech.exists(), "mechanical-minimum must not emit files");

    // No story_docs history entry for a no-op convention.
    assert!(
        !uow.history.iter().any(|h| h.kind == "story_docs"),
        "no story_docs history for noop convention"
    );
}

#[test]
fn sign_off_doc_emit_does_not_change_sign_off_outcome() {
    let dir = tempfile::tempdir().unwrap();
    let emitter = Arc::new(StoryDocEmitter::new(DocConvention::PerStoryDocs));
    let store = UowStore::new()
        .with_story_doc_hook(emitter)
        .with_workspace_root(dir.path().to_path_buf());

    store.set_decisions("CAM-H4", vec![approved_decision("CAM-H4", "auth")]);
    let uow = store.sign_off("CAM-H4", "zach", "run-42", Some("LGTM"));

    // The sign-off must be present and correct regardless of the hook.
    let so = uow.sign_off.expect("sign-off must be present");
    assert_eq!(so.by, "zach");
    assert_eq!(so.run_id, "run-42");
    assert_eq!(so.note.as_deref(), Some("LGTM"));
}

#[test]
fn technical_doc_content_includes_decisions_and_run_summary() {
    let dir = tempfile::tempdir().unwrap();
    let emitter = Arc::new(StoryDocEmitter::new(DocConvention::PerStoryDocs));
    let store = UowStore::new()
        .with_story_doc_hook(emitter)
        .with_workspace_root(dir.path().to_path_buf());

    store.set_decisions(
        "CAM-H5",
        vec![approved_decision("CAM-H5", "database-choice")],
    );
    // Attach a gate provenance to get a populated run summary.
    store.record_gate_provenance(
        "CAM-H5",
        GateProvenance {
            run_id: "run-h5".to_string(),
            mode: "scripted".to_string(),
            allow_count: 3,
            deny_count: 0,
            total_bounces: 0,
            rules_fired: vec![],
            recorded: Utc::now().to_rfc3339(),
        },
    );

    store.sign_off("CAM-H5", "zach", "run-h5", None);

    let content =
        std::fs::read_to_string(StoryDocEmitter::technical_path(dir.path(), "CAM-H5")).unwrap();
    assert!(content.contains("CAM-H5"), "story id in technical doc");
    assert!(
        content.contains("Some decision"),
        "decision label in technical doc"
    );
    // Run summary derived from gate provenance.
    assert!(
        content.contains("run-h5"),
        "run id in technical doc summary"
    );
}
