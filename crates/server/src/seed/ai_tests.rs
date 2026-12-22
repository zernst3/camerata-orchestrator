//! The AI lane's seeds (#759): `ai` opens a project whose inspection recorded an AI map, so the
//! shell shows the AI lane and its read returns the call sites; `no-ai` opens one whose stack was
//! detected with no AI library, so the lane is not there and its read refuses.

use std::path::Path;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_api_types::ai_inventory::{
    AiLaneView, MODEL_LITERAL, MODEL_NOT_DETERMINED, NOT_DETERMINED, NO_AI_USE, NO_AI_USE_CODE,
};
use camerata_api_types::review_view::{ExportGateView, ReviewShellView};
use tower::ServiceExt;

use super::ai::{made_up_key, AI_RULE, AI_SITE_ID, ASSISTANT_PATH, PROMPT_WORDS, TRANSLATE_PATH};
use super::{seed_review, SeedOptions, Seeded, Variant};
use crate::{router, AppState};

async fn seed(variant: Variant) -> (tempfile::TempDir, Seeded) {
    let dir = tempfile::tempdir().expect("temp dir");
    let seeded = seed_review(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/review-demo"),
        dir.path(),
        &SeedOptions {
            variant,
            force: false,
        },
    )
    .await
    .unwrap_or_else(|e| panic!("the {variant:?} seed must succeed: {e}"));
    (dir, seeded)
}

/// `GET /api/projects/<id>/<tail>` on a server opened on the seeded directory: status and body.
async fn read(seeded: &Seeded, tail: &str) -> (StatusCode, String) {
    let app = router(AppState::from_data_dir(&seeded.store_dir));
    let uri = format!("/api/projects/{}/{tail}", seeded.project_id);
    let resp = app
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn read_json<T: serde::de::DeserializeOwned>(seeded: &Seeded, tail: &str) -> T {
    let (status, body) = read(seeded, tail).await;
    assert_eq!(status, 200, "{tail}: {body}");
    serde_json::from_str(&body).unwrap_or_else(|e| panic!("{tail} does not parse: {e}\n{body}"))
}

#[tokio::test]
async fn the_ai_seed_has_the_ai_lane_with_both_calls() {
    let (_dir, seeded) = seed(Variant::Ai).await;
    let shell: ReviewShellView = read_json(&seeded, "review").await;
    assert!(
        shell.lanes.ai,
        "the shell offers the AI lane: {:?}",
        shell.lanes
    );

    let lane: AiLaneView = read_json(&seeded, "review/ai").await;
    let sites = &lane.section.call_sites;
    let files: Vec<&str> = sites.iter().map(|s| s.file.as_str()).collect();
    assert_eq!(files, [ASSISTANT_PATH, TRANSLATE_PATH], "{sites:#?}");
    assert_eq!(lane.section.model_not_determined, 1);
    // The seeded repo is mostly Rust, which the map does not read, and the lane says so (#1132).
    assert_eq!(
        lane.section.incomplete,
        [
            "acme/portal: the AI call map reads JavaScript, TypeScript and Python only, so these \
          files were not read for model calls: .rs (16 files)."
        ]
    );

    let literal = &sites[0];
    assert_eq!(literal.function, "suggestReply");
    assert_eq!(literal.model, "acme-chat-small-3");
    assert_eq!(literal.model_status, MODEL_LITERAL);
    let open = &sites[1];
    assert_eq!(open.function, "translate");
    assert_eq!(open.model, NOT_DETERMINED);
    assert_eq!(open.model_status, MODEL_NOT_DETERMINED);
    assert!(
        !open.model_note.is_empty(),
        "a not determined model says why"
    );
}

#[tokio::test]
async fn the_ai_seed_links_its_browser_finding_to_the_literal_call() {
    let (_dir, seeded) = seed(Variant::Ai).await;
    let lane: AiLaneView = read_json(&seeded, "review/ai").await;
    let literal = &lane.section.call_sites[0];
    assert_eq!(literal.finding_count, 1, "{literal:#?}");
    assert_eq!(literal.findings[0].rule_id, AI_RULE);
    assert!(!literal.findings[0].key.is_empty(), "the lane can open it");
    assert_eq!(lane.section.call_sites[1].finding_count, 0);
    assert_eq!(lane.findings.len(), 1, "{:#?}", lane.findings);
    assert_eq!(lane.findings[0].entry_id, literal.entry_id);
    assert!(
        lane.findings[0].finding.key.contains(AI_SITE_ID)
            || !lane.findings[0].finding.node_id.is_empty(),
        "{:#?}",
        lane.findings[0]
    );

    // The seed is the clean project: the AI finding is decided, so nothing is held.
    let gate: ExportGateView = read_json(&seeded, "review/export-gate").await;
    assert!(gate.held.is_empty(), "{:?}", gate.held);
    assert!(gate.merged_without_decision.is_empty());
}

#[tokio::test]
async fn the_ai_lane_read_never_carries_prompt_text_or_the_key() {
    let (_dir, seeded) = seed(Variant::Ai).await;
    let (status, body) = read(&seeded, "review/ai").await;
    assert_eq!(status, 200, "{body}");
    for words in PROMPT_WORDS {
        assert!(!body.contains(words), "the prompt text {words:?} leaked");
    }
    assert!(!body.contains(&made_up_key()), "the key leaked");
}

#[tokio::test]
async fn the_ai_seed_gives_the_same_lane_every_time() {
    let (_a, first) = seed(Variant::Ai).await;
    let (_b, second) = seed(Variant::Ai).await;
    let one: AiLaneView = read_json(&first, "review/ai").await;
    let two: AiLaneView = read_json(&second, "review/ai").await;
    assert_eq!(one.section, two.section);
}

#[tokio::test]
async fn the_no_ai_seed_has_no_ai_lane_and_its_read_refuses() {
    let (_dir, seeded) = seed(Variant::NoAi).await;
    let shell: ReviewShellView = read_json(&seeded, "review").await;
    assert!(!shell.lanes.ai, "no AI lane: {:?}", shell.lanes);

    let (status, body) = read(&seeded, "review/ai").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let refusal: serde_json::Value = serde_json::from_str(&body).expect("a json refusal");
    assert_eq!(refusal["code"], NO_AI_USE_CODE, "{body}");
    assert_eq!(refusal["message"], NO_AI_USE, "{body}");
}

#[tokio::test]
async fn the_no_ai_seed_detected_its_stack() {
    // The no-ai run is not "no AI" by omission: the stack was detected and named no AI library.
    let (_dir, seeded) = seed(Variant::NoAi).await;
    let state = AppState::from_data_dir(&seeded.store_dir);
    let latest = state.inspections().latest(&seeded.project_id).unwrap();
    let (_, reviewed) = crate::edits::routes::review_of(&state, &seeded.project_id, &latest);
    let report = reviewed.report();
    assert!(!report.stacks.is_empty(), "the run records its stack");
    assert!(
        report
            .stacks
            .iter()
            .all(|s| !s.frameworks.iter().any(|f| f == "AI app")),
        "{:?}",
        report.stacks
    );
    assert!(report.ai_call_map.armed().is_empty());
}
