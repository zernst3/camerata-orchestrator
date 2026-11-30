use super::*;
use camerata_persistence::{ArtifactKind, ArtifactStore, SqliteStore};
use camerata_worktracker::investigation::{
    decisions_approved_for_development, DecisionRecord, InvestigationArtifact,
};
use chrono::Utc;
use std::sync::Arc;

/// A `UowStore` (in-memory map, no JSON file) backed by a fresh in-memory
/// `SqliteStore` so decisions/investigation notes are persisted with history.
async fn store_backed() -> UowStore {
    let sqlite = SqliteStore::open("sqlite::memory:")
        .await
        .expect("in-memory sqlite");
    let artifacts: Arc<dyn ArtifactStore> = Arc::new(sqlite);
    UowStore::new().with_artifacts(artifacts)
}

fn approved(story: &str, slug: &str) -> DecisionRecord {
    DecisionRecord::ai_proposed(
        story,
        format!("{story}/decision/{slug}"),
        "Decision",
        "Question?",
        "Rationale",
        vec![],
        Utc::now(),
    )
    .approve(Utc::now())
}

fn pending(story: &str, slug: &str) -> DecisionRecord {
    DecisionRecord::ai_proposed(
        story,
        format!("{story}/decision/{slug}"),
        "Decision",
        "Question?",
        "Rationale",
        vec![],
        Utc::now(),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn decisions_persist_and_reload_via_artifact_store() {
    let store = store_backed().await;

    // First write: creates revision 1.
    store.set_decisions("CAM-100", vec![pending("CAM-100", "a")]);
    let loaded = store.decisions_for("CAM-100");
    assert_eq!(loaded.len(), 1);
    assert!(loaded[0].needs_review(), "first decision is pending");

    // Second write: a fresh revision (history grows).
    store.set_decisions("CAM-100", vec![approved("CAM-100", "a")]);
    let loaded2 = store.decisions_for("CAM-100");
    assert_eq!(loaded2.len(), 1);
    assert!(!loaded2[0].needs_review(), "decision now approved");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_set_decisions_is_a_new_revision_with_history() {
    let sqlite = SqliteStore::open("sqlite::memory:").await.expect("sqlite");
    let artifacts: Arc<dyn ArtifactStore> = Arc::new(sqlite);
    let store = UowStore::new().with_artifacts(artifacts.clone());

    store.set_decisions("CAM-200", vec![pending("CAM-200", "a")]);
    store.set_decisions("CAM-200", vec![approved("CAM-200", "a")]);
    store.set_decisions(
        "CAM-200",
        vec![approved("CAM-200", "a"), approved("CAM-200", "b")],
    );

    // The store keeps the full revision history for this story's decisions.
    let history = artifacts
        .history(
            UOW_ARTIFACT_PROJECT,
            ArtifactKind::DecisionRecord,
            &decisions_artifact_id("CAM-200"),
        )
        .await
        .expect("history");
    assert_eq!(history.len(), 3, "three set_decisions = three revisions");
    assert_eq!(history[0].version, 1);
    assert_eq!(history[2].version, 3);

    // The latest revision is the source of truth the gate reads.
    let current = store.decisions_for("CAM-200");
    assert_eq!(current.len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn gate_reads_store_backed_decisions() {
    let store = store_backed().await;
    store.begin_investigation("CAM-300").unwrap();

    // Pending in the store: gate blocks.
    store.set_decisions("CAM-300", vec![pending("CAM-300", "a")]);
    assert!(
        !decisions_approved_for_development(&store.decisions_for("CAM-300")),
        "pending store-backed decision must block the gate"
    );
    assert!(store.approve_decisions("CAM-300").is_err());

    // Approved in the store: gate opens (read THROUGH the store).
    store.set_decisions("CAM-300", vec![approved("CAM-300", "a")]);
    assert!(decisions_approved_for_development(
        &store.decisions_for("CAM-300")
    ));
    let uow = store
        .approve_decisions("CAM-300")
        .expect("gate satisfied via store");
    assert_eq!(uow.stage, UowStage::DecisionsApproved);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn back_compat_inline_decisions_hydrate_into_store() {
    // Simulate a UoW loaded from an older uow.json: decisions live inline, the
    // store has no revision yet. The first store-backed read must migrate them.
    let store = store_backed().await;

    // Seed the inline field directly via the in-memory map (mimicking a legacy
    // `uow.json` load that set decisions before any store existed).
    {
        let mut map = store.mem.lock().expect("mutex");
        map.insert(
            "CAM-LEGACY".to_string(),
            UnitOfWork {
                story_id: "CAM-LEGACY".to_string(),
                decisions: vec![approved("CAM-LEGACY", "a")],
                ..Default::default()
            },
        );
    }

    // Before the read-through, the store has no revision for this story.
    assert!(
        store.load_decisions_from_store("CAM-LEGACY").is_none(),
        "store starts empty for the legacy story"
    );

    // decisions_for triggers the one-time hydrate, then reads from the store.
    let loaded = store.decisions_for("CAM-LEGACY");
    assert_eq!(loaded.len(), 1, "legacy inline decision is preserved");
    assert!(!loaded[0].needs_review());

    // The hydrate seeded a revision in the store (no data lost).
    assert!(
        store.load_decisions_from_store("CAM-LEGACY").is_some(),
        "legacy inline decisions were migrated into the store"
    );

    // Hydrate is idempotent: a second read does not add another revision.
    store.decisions_for("CAM-LEGACY");
    let history = store
        .load_decisions_from_store("CAM-LEGACY")
        .expect("present");
    assert_eq!(history.len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn investigation_note_persists_and_reloads() {
    let store = store_backed().await;
    let t = Utc::now();

    // No note yet.
    assert!(store.investigation_note_for("CAM-400").is_none());

    // AI authors a note: revision 1.
    let note = InvestigationArtifact::ai_authored("CAM-400", "Found an ambiguity.", t);
    let v1 = store.set_investigation_note(&note).expect("recorded");
    assert_eq!(v1, 1);

    let loaded = store
        .investigation_note_for("CAM-400")
        .expect("note present");
    assert_eq!(loaded.story_id, "CAM-400");
    assert!(!loaded.reviewed, "note starts unreviewed");

    // Architect reviews it: revision 2, attributed to the user.
    let reviewed = loaded.mark_reviewed(t);
    let v2 = store.set_investigation_note(&reviewed).expect("recorded");
    assert_eq!(v2, 2);

    let loaded2 = store
        .investigation_note_for("CAM-400")
        .expect("note present");
    assert!(loaded2.reviewed, "review state survives the round-trip");
}

#[test]
fn no_store_attached_keeps_inline_decisions_behaviour() {
    // A plain in-memory UowStore (no artifact store) must behave exactly as before:
    // decisions_for returns the inline field and the gate reads it.
    let store = UowStore::new();
    store.set_decisions("CAM-500", vec![approved("CAM-500", "a")]);
    let loaded = store.decisions_for("CAM-500");
    assert_eq!(loaded.len(), 1);
    assert!(decisions_approved_for_development(&loaded));
    // No store means no investigation-note persistence.
    let note = InvestigationArtifact::ai_authored("CAM-500", "x", Utc::now());
    assert!(store.set_investigation_note(&note).is_none());
    assert!(store.investigation_note_for("CAM-500").is_none());
}
