//! The value-aware key check on text the app sends to a code host (#1006): every issue, ticket,
//! comment and pull request the app writes passes the seal sweep's own check
//! ([`super::FoundKeyValues::refuse_send`], which runs [`super::refuse_text`] once per key value
//! list) before the request is built. A refusal sends nothing, names no value and uses the seal
//! sweep's sentence; a list that is missing or cannot be read refuses every send (fail closed).
//!
//! The code host is the recording fake in [`crate::workspace::outbound`]: a send primitive reports
//! itself there before it builds a request, and a repository whose owner starts with `recorded-`
//! stops there. "No recorded call" is the proof that nothing was sent; the clean twin of each
//! test shows the same request reaching the host. Every value is made up at runtime by
//! `camerata_secrets::fixtures`.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_secrets::fixtures::wallet_hex_key;
use http_body_util::BodyExt;
use tempfile::TempDir;
use tower::ServiceExt;

use super::*;
use crate::workspace::outbound;
use crate::AppState;

/// The repository the planted value was found in (a client's), never one a test sends to.
const FOUND_IN: &str = "acme/chain-donations";

struct Rig {
    _tmp: TempDir,
    state: AppState,
    /// An internal project: the repositories it lists are the ones a send may reach.
    internal: String,
    /// A client engagement: its inspection is where the planted value was found.
    client: String,
}

/// A state with a GitHub token and a workspace folder, an internal project listing `repos` and a
/// client engagement.
fn rig(repos: &[&str]) -> Rig {
    rig_with(repos, |_| {})
}

/// [`rig`], with `prepare` run over the data folder before the state opens it.
fn rig_with(repos: &[&str], prepare: impl FnOnce(&std::path::Path)) -> Rig {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    prepare(&root.join("data"));
    let state = AppState::from_data_dir(&root.join("data"));
    state
        .credential_store
        .set(crate::credentials::GITHUB_TOKEN, "made-up-test-token")
        .expect("memory credential store");
    state
        .settings
        .set_workspace_root(Some(root.join("work").to_string_lossy().into_owned()));
    let client = state
        .projects
        .create("Example Client Ltd", vec![FOUND_IN.to_string()])
        .unwrap();
    let internal = state
        .projects
        .create(
            "Own tools",
            repos.iter().map(|r| (*r).to_string()).collect(),
        )
        .unwrap();
    state
        .projects
        .update(&internal.id, |p| p.client_engagement = false)
        .unwrap();
    state.projects.set_active(&internal.id);
    Rig {
        _tmp: tmp,
        state,
        internal: internal.id,
        client: client.id,
    }
}

/// A saved inspection of `project_id` whose key value record is `record`.
fn save_inspection(state: &AppState, project_id: &str, run_id: &str, record: KeyValueRecord) {
    let mut report = crate::onboard::ScanReport::gated(&[FOUND_IN.to_string()]);
    report.gated = false;
    report.message = None;
    report.run_id = Some(run_id.to_string());
    report.provenance.started_at = "2026-12-01T10:00:00Z".to_string();
    report.ledger.record_key_values(record);
    state
        .inspections
        .append(crate::inspections::InspectionEntry::from_report(
            project_id,
            report,
            crate::inspections::InspectionKind::Full,
        ))
        .unwrap();
}

/// The record of a run whose secret search found the fixture wallet key `seed` in a client file.
fn found(seed: u64) -> (String, KeyValueRecord) {
    let key = wallet_hex_key(seed);
    let mut run = RunKeyValues::start();
    run.record_files(
        FOUND_IN,
        &[(
            "src/signer.ts".to_string(),
            format!("const signer = new Wallet(\"{key}\");\n"),
        )],
    );
    (key, run.into_record())
}

/// Plant the fixture key `seed` in a saved inspection of the client engagement; returns the key.
fn plant(rig: &Rig, seed: u64) -> String {
    let (key, record) = found(seed);
    save_inspection(&rig.state, &rig.client, "run-planted", record);
    key
}

async fn call(
    state: &AppState,
    uri: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value, String) {
    let resp = crate::router(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let raw = String::from_utf8_lossy(&bytes).into_owned();
    let json = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| serde_json::json!({ "raw": raw.clone() }));
    (status, json, raw)
}

/// The answer is the key-value refusal: 409, `refused: "key_values"`, the seal sweep's sentence,
/// and the value nowhere in it (with or without its `0x`).
fn assert_refused(what: &str, status: StatusCode, json: &serde_json::Value, raw: &str, key: &str) {
    assert_eq!(status, StatusCode::CONFLICT, "{what}: {raw}");
    assert_eq!(json["refused"], SEND_REFUSED, "{what}: {raw}");
    assert_eq!(json["gate"], SEND_REFUSED, "{what}: {raw}");
    let message = json["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("was not written")
            && message.contains("the secret search found at acme/chain-donations: src/signer.ts")
            && message.contains("(value-aware seal sweep)"),
        "{what}: the seal sweep's sentence: {message}"
    );
    assert_eq!(json["error"], json["message"], "{what}");
    assert!(
        !raw.contains(key.trim_start_matches("0x")),
        "{what}: the answer names the value: {raw}"
    );
}

// ── Routes, a planted value and the clean twin ───────────────────────────────────────────────

#[tokio::test]
async fn a_comment_on_a_work_item_that_holds_a_found_key_is_refused_and_sends_nothing() {
    let repo = "recorded-own/kv-comment";
    let rig = rig(&[repo]);
    let key = plant(&rig, 61);
    let (status, json, raw) = call(
        &rig.state,
        "/api/workitems/comment",
        serde_json::json!({
            "work_item_id": format!("github:{repo}#1"),
            "body": format!("The signer still uses {key}, please rotate it."),
        }),
    )
    .await;
    assert_refused("comment", status, &json, &raw, &key);
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    // The clean twin reaches the code host.
    let _ = call(
        &rig.state,
        "/api/workitems/comment",
        serde_json::json!({
            "work_item_id": format!("github:{repo}#1"),
            "body": "The signer key was rotated.",
        }),
    )
    .await;
    assert_eq!(
        outbound::calls_for(repo),
        vec!["comment_on_issue".to_string()]
    );
}

#[tokio::test]
async fn a_comment_on_a_units_pull_request_that_holds_a_found_key_is_refused_before_anything_is_asked(
) {
    let repo = "recorded-own/kv-pr-comment";
    let rig = rig(&[repo]);
    let key = plant(&rig, 62);
    let story = "S-kv-pr-comment";
    rig.state.uow.link_work_item(story, &format!("{repo}#1"));
    let (status, json, raw) = call(
        &rig.state,
        &format!("/api/uow/{story}/pr/comment"),
        serde_json::json!({ "body": format!("key: {key}") }),
    )
    .await;
    assert_refused("pull request comment", status, &json, &raw, &key);
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    // The clean twin passes the check and goes on to look the pull request up (there is none on
    // this machine, so it stops there).
    let (status, json, _) = call(
        &rig.state,
        &format!("/api/uow/{story}/pr/comment"),
        serde_json::json!({ "body": "Rotated." }),
    )
    .await;
    assert_ne!(json["refused"], SEND_REFUSED, "{json}");
    assert_eq!(status, StatusCode::BAD_REQUEST, "{json}");
}

#[tokio::test]
async fn publishing_a_unit_whose_story_holds_a_found_key_is_refused_and_creates_no_issue() {
    let repo = "recorded-own/kv-publish";
    let rig = rig(&[repo]);
    let key = plant(&rig, 63);
    rig.state.uow.append_authoring_turn(
        "S-kv-publish",
        "draft it",
        "drafted",
        "Rotate the donation signer",
        &format!("The signer is created with `{key}` in src/signer.ts."),
    );
    let (status, json, raw) = call(
        &rig.state,
        "/api/uow/S-kv-publish/publish",
        serde_json::json!({ "repo": repo }),
    )
    .await;
    assert_refused("unit publish", status, &json, &raw, &key);
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    rig.state.uow.append_authoring_turn(
        "S-kv-publish",
        "draft it again",
        "drafted",
        "Rotate the donation signer",
        "The signer key in src/signer.ts must move to the vault.",
    );
    let _ = call(
        &rig.state,
        "/api/uow/S-kv-publish/publish",
        serde_json::json!({ "repo": repo }),
    )
    .await;
    assert_eq!(
        outbound::calls_for(repo),
        vec!["create_issue_returning_id".to_string()]
    );
}

/// A finding as the triage sends it; the ticket body carries its `detail` (never its snippet).
fn finding(detail: &str) -> serde_json::Value {
    serde_json::json!({
        "repo": "recorded-own/kv-ticket",
        "path": "src/signer.ts",
        "line": 1,
        "rule_id": "SEC-NO-HARDCODED-SECRETS-1",
        "severity": "critical",
        "snippet": "const signer = new Wallet(SIGNER);",
        "detail": detail,
    })
}

#[tokio::test]
async fn a_tech_debt_ticket_that_holds_a_found_key_is_refused_and_files_nothing() {
    let repo = "recorded-own/kv-ticket";
    let rig = rig(&[repo]);
    let key = plant(&rig, 64);
    let (status, json, raw) = call(
        &rig.state,
        "/api/onboard/ticket",
        serde_json::json!({
            "repo": repo,
            "findings": [finding(&format!("The wallet key {key} is written in the code."))],
        }),
    )
    .await;
    assert_refused("tech debt ticket", status, &json, &raw, &key);
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    let _ = call(
        &rig.state,
        "/api/onboard/ticket",
        serde_json::json!({
            "repo": repo,
            "findings": [finding("A wallet key is written in the code.")],
        }),
    )
    .await;
    assert_eq!(outbound::calls_for(repo), vec!["create_issue".to_string()]);
}

#[tokio::test]
async fn a_ci_rules_story_that_holds_a_found_key_is_refused_and_files_nothing() {
    let repo = "recorded-own/kv-ci";
    let rig = rig(&[repo]);
    let key = plant(&rig, 65);
    let (status, json, raw) = call(
        &rig.state,
        "/api/onboard/ci-rules",
        serde_json::json!({
            "repo": repo,
            "tier": "mechanical",
            "rules": [{ "id": "R-1", "title": format!("never commit {key}") }],
        }),
    )
    .await;
    assert_refused("CI rules story", status, &json, &raw, &key);
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    let _ = call(
        &rig.state,
        "/api/onboard/ci-rules",
        serde_json::json!({
            "repo": repo,
            "tier": "mechanical",
            "rules": [{ "id": "R-1", "title": "never commit a wallet key" }],
        }),
    )
    .await;
    assert_eq!(outbound::calls_for(repo), vec!["create_issue".to_string()]);
}

#[tokio::test]
async fn ship_with_a_pull_request_that_holds_a_found_key_is_refused_before_the_push() {
    let repo = "recorded-own/kv-ship";
    let rig = rig(&[repo]);
    let key = plant(&rig, 66);
    let pid = rig.internal.clone();
    let (status, json, raw) = call(
        &rig.state,
        &format!("/api/projects/{pid}/ship"),
        serde_json::json!({
            "repo": repo,
            "branch": "work",
            "title": "Rotate the signer",
            "body": format!("Replaces {key}."),
        }),
    )
    .await;
    assert_refused("ship", status, &json, &raw, &key);
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    let _ = call(
        &rig.state,
        &format!("/api/projects/{pid}/ship"),
        serde_json::json!({
            "repo": repo,
            "branch": "work",
            "title": "Rotate the signer",
            "body": "Moves the signer key to the vault.",
        }),
    )
    .await;
    assert_eq!(outbound::calls_for(repo), vec!["ship".to_string()]);
}

/// A unit whose key (and so the machine title of its pull request) holds the planted value, linked
/// to an item of `repo`, with a branch.
fn unit_with_branch(rig: &Rig, repo: &str, key: &str) -> String {
    let story = format!("S-{}", key.trim_start_matches("0x"));
    rig.state.uow.link_work_item(&story, &format!("{repo}#1"));
    rig.state
        .uow
        .set_branch(&story, Some("camerata/kv".to_string()));
    story
}

#[tokio::test]
async fn opening_a_units_pull_request_whose_text_holds_a_found_key_is_refused_before_the_push() {
    let repo = "recorded-own/kv-open";
    let rig = rig(&[repo]);
    let key = plant(&rig, 67);
    let story = unit_with_branch(&rig, repo, &key);
    let (status, json, raw) = call(
        &rig.state,
        &format!("/api/uow/{story}/pr/open"),
        serde_json::json!({}),
    )
    .await;
    assert_refused("pull request open", status, &json, &raw, &key);
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    // The clean twin passes the check and stops at the local clone, which this machine lacks.
    let clean = "S-kv-open-clean";
    rig.state.uow.link_work_item(clean, &format!("{repo}#2"));
    rig.state
        .uow
        .set_branch(clean, Some("camerata/kv".to_string()));
    let (status, json, _) = call(
        &rig.state,
        &format!("/api/uow/{clean}/pr/open"),
        serde_json::json!({}),
    )
    .await;
    assert_ne!(json["refused"], SEND_REFUSED, "{json}");
    assert_eq!(status, StatusCode::BAD_REQUEST, "{json}");
    assert!(
        json["error"]
            .as_str()
            .unwrap_or_default()
            .contains("not resolved locally"),
        "{json}"
    );
}

#[tokio::test]
async fn shipping_a_unit_whose_pull_request_text_holds_a_found_key_is_refused_before_the_push() {
    let repo = "recorded-own/kv-intake";
    let rig = rig(&[repo]);
    let key = plant(&rig, 68);
    let story = unit_with_branch(&rig, repo, &key);
    let (status, json, raw) = call(
        &rig.state,
        &format!("/api/uow/{story}/intake/ship"),
        serde_json::json!({}),
    )
    .await;
    assert_refused("unit ship", status, &json, &raw, &key);
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    let clean = "S-kv-intake-clean";
    rig.state.uow.link_work_item(clean, &format!("{repo}#2"));
    rig.state
        .uow
        .set_branch(clean, Some("camerata/kv".to_string()));
    let (status, json, _) = call(
        &rig.state,
        &format!("/api/uow/{clean}/intake/ship"),
        serde_json::json!({}),
    )
    .await;
    assert_ne!(json["refused"], SEND_REFUSED, "{json}");
    assert_eq!(status, StatusCode::BAD_REQUEST, "{json}");
}

#[tokio::test]
async fn a_new_app_whose_description_holds_a_found_key_is_refused_before_anything_is_created() {
    let rig = rig(&[]);
    let key = plant(&rig, 69);
    let login = "recorded-own-kv-app";
    let transport = camerata_worktracker::FakeTransport::new()
        .on(
            "GET",
            "api.github.com/user",
            200,
            format!(r#"{{"login":"{login}"}}"#),
        )
        .on(
            "POST",
            "api.github.com/user/repos",
            201,
            format!(
                r#"{{"full_name":"{login}/new_app","html_url":"https://github.com/{login}/new_app"}}"#
            ),
        );
    let pusher = crate::create_app::LiveRepoPusher(rig.state.projects.clone());
    let reqs = |description: String| camerata_scaffold::AppRequirements {
        name: "New App".to_string(),
        description,
        summary: "an app".to_string(),
        ..Default::default()
    };
    let err = crate::create_app::run_create_app(
        &rig.state,
        reqs(format!("Signs with {key}.")),
        &transport,
        &pusher,
    )
    .await
    .unwrap_err();
    assert!(
        err.contains("was not written") && err.contains("(value-aware seal sweep)"),
        "{err}"
    );
    assert!(!err.contains(key.trim_start_matches("0x")), "{err}");
    assert!(
        transport.recorded_calls().is_empty(),
        "the code host was asked"
    );
    assert!(outbound::calls_for(&format!("{login}/new_app")).is_empty());

    // The clean twin creates the repository and reaches the push.
    let _ = crate::create_app::run_create_app(
        &rig.state,
        reqs("A test app.".to_string()),
        &transport,
        &pusher,
    )
    .await;
    assert_eq!(
        outbound::calls_for(&format!("{login}/new_app")),
        vec!["push_branch".to_string()]
    );
}

#[tokio::test]
async fn a_sign_off_whose_evidence_holds_a_found_key_is_recorded_and_the_comment_is_skipped() {
    let repo = "recorded-own/kv-signoff";
    let rig = rig(&[repo]);
    let key = plant(&rig, 74);
    // The evidence comment names the unit, so a unit key that holds the value carries it there.
    let sign_off = |story: String| {
        let state = rig.state.clone();
        async move {
            let mut record =
                crate::evidence::UowEvidenceRecord::new(&story, "run-x", "2026-12-01T00:00:00Z");
            record.compute_hash();
            state.uow.attach_evidence(&story, record);
            let run = state
                .runs
                .create(&story, "live", crate::run::RunKind::Watched);
            call(
                &state,
                &format!("/api/runs/{run}/sign-off"),
                serde_json::json!({ "by": "arch", "pr_number": 3, "pr_repo": repo }),
            )
            .await
        }
    };
    let (status, json, raw) = sign_off(format!("S-{}", key.trim_start_matches("0x"))).await;
    assert!(status.is_success(), "the sign-off is recorded: {raw}");
    assert!(json["sign_off"].is_object(), "{raw}");
    let skipped: Vec<&str> = json["history"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| h["kind"] == "evidence_pr_comment_skipped")
        .filter_map(|h| h["text"].as_str())
        .collect();
    assert_eq!(skipped.len(), 1, "the skip is in the history: {raw}");
    assert!(
        skipped[0].contains("The comment was not written")
            && skipped[0].contains("(value-aware seal sweep)"),
        "{}",
        skipped[0]
    );
    assert!(
        !skipped[0].contains(key.trim_start_matches("0x")),
        "the skip names the value: {}",
        skipped[0]
    );
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    let (status, _, _) = sign_off("S-kv-signoff-clean".to_string()).await;
    assert!(status.is_success());
    assert_eq!(
        outbound::calls_for(repo),
        vec!["post_pr_comment".to_string()]
    );
}

#[tokio::test]
async fn publishing_a_design_whose_node_holds_a_found_key_skips_that_node_with_the_sentence() {
    let repo = "recorded-own/kv-design";
    let rig = rig(&[repo]);
    let key = plant(&rig, 75);
    let (status, blank, raw) = call(
        &rig.state,
        "/api/designs/blank",
        serde_json::json!({ "root_type": "Epic" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{raw}");
    let design = blank["design_id"].as_str().unwrap().to_string();
    rig.state.uow.append_authoring_turn(
        &design,
        "draft it",
        "drafted",
        "Rotate the donation signer",
        &format!("Replace {key}."),
    );
    let (status, json, raw) = call(
        &rig.state,
        &format!("/api/designs/{design}/publish"),
        serde_json::json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{raw}");
    let warnings = json["warnings"].to_string();
    assert!(
        warnings.contains("The issue was not written")
            && warnings.contains("(value-aware seal sweep)"),
        "{raw}"
    );
    assert!(!raw.contains(key.trim_start_matches("0x")), "{raw}");
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    rig.state.uow.append_authoring_turn(
        &design,
        "draft it again",
        "drafted",
        "Rotate the donation signer",
        "Move the signer key to the vault.",
    );
    let _ = call(
        &rig.state,
        &format!("/api/designs/{design}/publish"),
        serde_json::json!({}),
    )
    .await;
    assert_eq!(
        outbound::calls_for(repo),
        vec!["create_issue_returning_id".to_string()]
    );
}

#[tokio::test]
async fn a_clarifying_question_that_holds_a_found_key_stays_on_this_machine() {
    let repo = "recorded-own/kv-clarify";
    let rig = rig(&[repo]);
    let key = plant(&rig, 76);
    let tracker = std::sync::Arc::new(RecordingTracker::default());
    rig.state
        .provider
        .replace(crate::provider::ProviderHandle::new(
            tracker.clone(),
            "recording".to_string(),
            true,
        ));
    let story = crate::github_issues::issue_to_story(repo, 9, "Rotate", "Rotate the signer.");
    let story_id = story.id.clone();
    rig.state.stories.upsert(story).await.unwrap();
    let path = format!(
        "/api/stories/{}/clarifications",
        story_id.replace('/', "%2F").replace('#', "%23")
    );
    let (status, json, raw) = call(
        &rig.state,
        &path,
        serde_json::json!({ "question": format!("Is {key} still in use?"), "addressee": "po" }),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the question is recorded here: {raw}"
    );
    assert!(json.is_object(), "{raw}");
    assert!(
        tracker.writes.lock().unwrap().is_empty(),
        "the tracker was asked"
    );
    // Review round 1, must-fix 3: the operator is told, in the unit's history, with the
    // sentence and never the value.
    let history = rig.state.uow.get_or_create(&story_id).history;
    let skipped: Vec<&crate::uow::HistoryEntry> = history
        .iter()
        .filter(|h| h.kind == "clarification_not_posted")
        .collect();
    assert_eq!(skipped.len(), 1, "{history:?}");
    assert!(
        skipped[0].text.contains("was not written")
            && skipped[0].text.contains("(value-aware seal sweep)"),
        "{}",
        skipped[0].text
    );
    assert!(
        !skipped[0].text.contains(key.trim_start_matches("0x")),
        "the history names the value"
    );

    let _ = call(
        &rig.state,
        &path,
        serde_json::json!({ "question": "Is the old key still in use?", "addressee": "po" }),
    )
    .await;
    assert_eq!(*tracker.writes.lock().unwrap(), vec!["post 9".to_string()]);
    let history = rig.state.uow.get_or_create(&story_id).history;
    assert_eq!(
        history
            .iter()
            .filter(|h| h.kind == "clarification_not_posted")
            .count(),
        1,
        "a question that was written adds no note"
    );
}

/// Review round 1, must-fix 1: an ignore writes the baseline file to the code host, and its
/// reason and ticket are text the operator types. Checked before the baseline is even read.
#[tokio::test]
async fn an_ignore_whose_reason_holds_a_found_key_is_refused_and_writes_nothing() {
    let repo = "recorded-own/kv-ignore";
    let rig = rig(&[repo]);
    let key = plant(&rig, 81);
    let ignore = |reason: String, ticket: Option<String>| {
        serde_json::json!({
            "repo": repo,
            "findings": [{ "rule_id": "R", "path": "a.rs", "snippet": "x" }],
            "reason": reason,
            "ticket": ticket,
        })
    };
    let (status, json, raw) = call(
        &rig.state,
        "/api/onboard/ignore",
        ignore(
            format!("Accepted: the test signer {key} is a fixture."),
            None,
        ),
    )
    .await;
    assert_refused("ignore reason", status, &json, &raw, &key);
    let (status, json, raw) = call(
        &rig.state,
        "/api/onboard/ignore",
        ignore("Accepted.".to_string(), Some(format!("Ticket for {key}"))),
    )
    .await;
    assert_refused("ignore ticket", status, &json, &raw, &key);
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    // The clean twin reads the baseline and writes it.
    let _ = call(
        &rig.state,
        "/api/onboard/ignore",
        ignore("Accepted: a test fixture.".to_string(), None),
    )
    .await;
    assert_eq!(
        outbound::calls_for(repo),
        vec!["fetch_baseline".to_string(), "arm_repo".to_string()]
    );
}

// ── Fail closed: a list that is missing or cannot be read ────────────────────────────────────

#[tokio::test]
async fn a_send_is_refused_while_any_inspection_has_no_readable_key_list() {
    for (seed, record, why) in [
        (
            1u64,
            KeyValueRecord::SavedBeforeRecording,
            "did not record the key values",
        ),
        (
            2,
            KeyValueRecord::Unreadable {
                reason: "the saved record does not load".to_string(),
            },
            "cannot be read",
        ),
    ] {
        let repo = format!("recorded-own/kv-closed-{seed}");
        let rig = rig(&[&repo]);
        save_inspection(&rig.state, &rig.client, "run-old", record);
        let (status, json, raw) = call(
            &rig.state,
            "/api/workitems/comment",
            serde_json::json!({
                "work_item_id": format!("github:{repo}#1"),
                "body": "Nothing secret here.",
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{raw}");
        assert_eq!(json["refused"], SEND_REFUSED, "{raw}");
        let message = json["message"].as_str().unwrap_or_default();
        assert!(message.contains(why), "{message}");
        assert!(message.contains(KEY_VALUE_CHECK_WAY_OUT), "{message}");
        // The inspection whose list cannot be read is named, so the operator knows which one.
        assert!(
            message.contains("(the inspection of Example Client Ltd started 2026-12-01T10:00:00Z)"),
            "{message}"
        );
        assert!(
            outbound::calls_for(&repo).is_empty(),
            "the code host was asked"
        );
    }
}

#[tokio::test]
async fn a_machine_with_only_clean_or_unsearched_inspections_sends() {
    let repo = "recorded-own/kv-clean";
    let rig = rig(&[repo]);
    save_inspection(
        &rig.state,
        &rig.client,
        "run-clean",
        RunKeyValues::start().into_record(),
    );
    save_inspection(
        &rig.state,
        &rig.internal,
        "run-gated",
        KeyValueRecord::NotSearched,
    );
    let _ = call(
        &rig.state,
        "/api/workitems/comment",
        serde_json::json!({ "work_item_id": format!("github:{repo}#1"), "body": "Hello." }),
    )
    .await;
    assert_eq!(
        outbound::calls_for(repo),
        vec!["comment_on_issue".to_string()]
    );
}

/// A report of a run on `run_id` whose key value record is `record`, as a scan keeps it before
/// (or without) a saved inspection.
fn report_with(run_id: &str, record: KeyValueRecord) -> crate::onboard::ScanReport {
    let mut report = crate::onboard::ScanReport::gated(&[FOUND_IN.to_string()]);
    report.gated = false;
    report.message = None;
    report.run_id = Some(run_id.to_string());
    report.ledger.record_key_values(record);
    report
}

/// The lists are read wherever a run is kept, not only in the saved inspections: a project's
/// last inspection (`last_scan`) and the most recent one (`recent_scan`) are each checked, and a
/// value found only there is refused.
#[tokio::test]
async fn a_found_key_kept_only_in_a_last_or_most_recent_inspection_is_refused() {
    let repo = "recorded-own/kv-last";
    let one = rig(&[repo]);
    let (key, record) = found(71);
    one.state
        .last_scan
        .lock()
        .unwrap()
        .insert(one.client.clone(), report_with("run-last", record));
    let (status, json, raw) = call(
        &one.state,
        "/api/workitems/comment",
        serde_json::json!({
            "work_item_id": format!("github:{repo}#1"),
            "body": format!("Rotate {key}."),
        }),
    )
    .await;
    assert_refused("last inspection", status, &json, &raw, &key);

    let repo = "recorded-own/kv-recent";
    let other = rig(&[repo]);
    let (key, record) = found(72);
    *other.state.recent_scan.lock().unwrap() = Some(report_with("run-recent", record));
    let (status, json, raw) = call(
        &other.state,
        "/api/workitems/comment",
        serde_json::json!({
            "work_item_id": format!("github:{repo}#1"),
            "body": format!("Rotate {key}."),
        }),
    )
    .await;
    assert_refused("most recent inspection", status, &json, &raw, &key);
    assert!(outbound::calls_for("recorded-own/kv-last").is_empty());
    assert!(outbound::calls_for(repo).is_empty());
}

/// The app opened again on the same data folder: what a restart of Camerata reads.
fn reopen(rig: &Rig) -> AppState {
    let data = rig
        .state
        .inspections
        .dir()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let state = AppState::from_data_dir(&data);
    state
        .credential_store
        .set(crate::credentials::GITHUB_TOKEN, "made-up-test-token")
        .expect("memory credential store");
    state.settings.set_workspace_root(Some(
        data.parent()
            .unwrap()
            .join("work")
            .to_string_lossy()
            .into_owned(),
    ));
    state.projects.set_active(&rig.internal);
    state
}

/// A valid inspection file of the project `proj-x` whose record holds the fixture key `seed`,
/// written by a store of its own (never by the store under test); returns the key and the bytes.
fn inspection_file_with_key(seed: u64) -> (String, Vec<u8>) {
    let (key, record) = found(seed);
    let scratch = TempDir::new().unwrap();
    let store = crate::inspections::InspectionStore::at(scratch.path().to_path_buf());
    store
        .append(crate::inspections::InspectionEntry::from_report(
            "proj-x",
            report_with("run-restored", record),
            crate::inspections::InspectionKind::Full,
        ))
        .unwrap();
    let bytes = std::fs::read(store.file_for("proj-x").unwrap()).unwrap();
    (key, bytes)
}

/// Review rounds 1 and 2: an inspection file that cannot be read is set aside when the app
/// opens, and the key values its inspections found are then unknown. Every send refuses, naming
/// the file (never its content). A file put back while the app runs is still not read: sends
/// stay refused and say Camerata must be restarted; after a restart the file's key values are
/// checked like any other. Removing the file clears the refusal at once.
#[tokio::test]
async fn a_send_is_refused_while_an_inspection_file_cannot_be_read() {
    // A file that does not parse: moved aside to `proj-x.json.corrupt` when the app opens.
    let repo = "recorded-own/kv-unread-1";
    let rig = rig_with(&[repo], |data| {
        let dir = data.join("inspections");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("proj-x.json"), "this is not an inspection").unwrap();
    });
    let comment = |repo: &str, body: &str| serde_json::json!({ "work_item_id": format!("github:{repo}#1"), "body": body });
    let (status, json, raw) = call(
        &rig.state,
        "/api/workitems/comment",
        comment(repo, "Hello."),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{raw}");
    assert_eq!(json["refused"], SEND_REFUSED, "{raw}");
    let message = json["message"].as_str().unwrap();
    assert!(
        message.contains("(the inspection file proj-x.json.corrupt)"),
        "{message}"
    );
    assert!(message.contains("could not be read"), "{message}");
    assert!(
        !message.contains("this is not an inspection"),
        "the file's content is shown: {message}"
    );
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    // The file is put back, repaired, while the app runs: its inspections are still not in
    // memory, so a comment that holds the key it found is refused, naming the file and the
    // restart, never the value.
    let dir = rig.state.inspections.dir().unwrap().to_path_buf();
    let (key, restored) = inspection_file_with_key(73);
    std::fs::write(dir.join("proj-x.json"), &restored).unwrap();
    std::fs::remove_file(dir.join("proj-x.json.corrupt")).unwrap();
    let planted = format!("Rotate {key}.");
    let (status, json, raw) = call(
        &rig.state,
        "/api/workitems/comment",
        comment(repo, &planted),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "a restored file: {raw}");
    assert_eq!(json["refused"], SEND_REFUSED, "{raw}");
    let message = json["message"].as_str().unwrap();
    assert!(
        message.contains("(the inspection file proj-x.json)"),
        "{message}"
    );
    assert!(message.contains("restart"), "{message}");
    assert!(
        !raw.contains(key.trim_start_matches("0x")),
        "the answer names the value: {raw}"
    );
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
    // A save for that project while it waits never overwrites the file the store has not read.
    let saved = rig
        .state
        .inspections
        .append(crate::inspections::InspectionEntry::from_report(
            "proj-x",
            report_with("run-meanwhile", KeyValueRecord::NotSearched),
            crate::inspections::InspectionKind::Full,
        ));
    assert!(saved.is_err(), "the unread file was written over");
    assert_eq!(std::fs::read(dir.join("proj-x.json")).unwrap(), restored);

    // A restart reads it: the planted comment is refused by the key itself, a clean one is sent.
    let restarted = reopen(&rig);
    let (status, json, raw) = call(
        &restarted,
        "/api/workitems/comment",
        comment(repo, &planted),
    )
    .await;
    assert_refused("after a restart", status, &json, &raw, &key);
    assert!(!raw.contains("restart"), "{raw}");
    let _ = call(
        &restarted,
        "/api/workitems/comment",
        comment(repo, "Hello."),
    )
    .await;
    assert_eq!(
        outbound::calls_for(repo),
        vec!["comment_on_issue".to_string()]
    );

    // A file already set aside before the app opened refuses the same way, and removing it
    // clears the refusal at once.
    let repo = "recorded-own/kv-unread-2";
    let other = rig_with(&[repo], |data| {
        let dir = data.join("inspections");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("proj-y.json.corrupt"), "{").unwrap();
    });
    let (status, json, raw) = call(
        &other.state,
        "/api/workitems/comment",
        comment(repo, "Hello."),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{raw}");
    assert!(
        json["message"]
            .as_str()
            .unwrap()
            .contains("(the inspection file proj-y.json.corrupt)"),
        "{raw}"
    );
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
    std::fs::remove_file(
        other
            .state
            .inspections
            .dir()
            .unwrap()
            .join("proj-y.json.corrupt"),
    )
    .unwrap();
    let _ = call(
        &other.state,
        "/api/workitems/comment",
        comment(repo, "Hello."),
    )
    .await;
    assert_eq!(
        outbound::calls_for(repo),
        vec!["comment_on_issue".to_string()]
    );

    // A project file copied into the folder while the app runs is not read either.
    let repo = "recorded-own/kv-unread-3";
    let third = rig_with(&[repo], |_| {});
    let dir = third.state.inspections.dir().unwrap().to_path_buf();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("proj-x.json"), &restored).unwrap();
    let (status, json, raw) = call(
        &third.state,
        "/api/workitems/comment",
        comment(repo, "Hello."),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "a copied-in file: {raw}");
    assert!(
        json["message"]
            .as_str()
            .unwrap()
            .contains("(the inspection file proj-x.json)"),
        "{raw}"
    );
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
}

/// A run can be kept more than once under one run id: a recheck of an inspection already exported
/// is added beside it as a new entry (#646). Each copy is read; a key value found only by the later
/// copy is refused.
#[tokio::test]
async fn every_copy_of_a_run_is_read_not_only_the_first_with_its_run_id() {
    let repo = "recorded-own/kv-same-run";
    let rig = rig(&[repo]);
    let (_, first) = found(74);
    let (key, later) = found(75);
    save_inspection(&rig.state, &rig.client, "run-twice", first);
    save_inspection(&rig.state, &rig.client, "run-twice", later);
    let (status, json, raw) = call(
        &rig.state,
        "/api/workitems/comment",
        serde_json::json!({
            "work_item_id": format!("github:{repo}#1"),
            "body": format!("Rotate {key}."),
        }),
    )
    .await;
    assert_refused("the later copy of a run", status, &json, &raw, &key);
    assert!(outbound::calls_for(repo).is_empty());
}

/// Review round 2 (with #814's per-repository notice): Apply reports each repository on its own.
/// A rule whose text holds a found key value is refused in that repository's result, marked
/// `refused: "key_values"` with the seal sweep's sentence (never the value), so the screen shows
/// the notice under Apply. Nothing reaches the code host; the clean twin is pushed.
#[tokio::test]
async fn apply_marks_a_repository_whose_rules_hold_a_found_key_as_a_key_value_refusal() {
    let repo = "recorded-own/kv-apply";
    let rig = rig(&[repo]);
    let key = plant(&rig, 76);
    let root = rig.state.settings.workspace_root().unwrap();
    let dir = crate::workspace::repo_dir(std::path::Path::new(&root), repo);
    std::fs::create_dir_all(&dir).unwrap();
    let ok = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&dir)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git init");
    // The clone's own identity, so the commit before the push does not depend on the machine's.
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
    ] {
        let ok = std::process::Command::new("git")
            .args(["config", key, value])
            .current_dir(&dir)
            .status()
            .unwrap()
            .success();
        assert!(ok, "git config {key}");
    }
    let apply = |directive: String| {
        serde_json::json!({ "rules": [{
            "id": "R-1", "title": "A rule", "directive": directive,
            "enforcement": "prose", "scope": "repo-local", "repos": [repo]
        }] })
    };
    let (_, json, raw) = call(
        &rig.state,
        "/api/onboard/apply",
        apply(format!("Never ship {key}.")),
    )
    .await;
    let result = &json["results"][0];
    assert_eq!(result["repo"], repo, "{raw}");
    assert_eq!(result["ok"], false, "{raw}");
    assert_eq!(result["refused"], SEND_REFUSED, "{raw}");
    let message = result["message"].as_str().unwrap_or_default();
    assert!(
        message.starts_with("The governance update was not written: ")
            && message.contains("(value-aware seal sweep)"),
        "{message}"
    );
    assert!(
        !raw.contains(key.trim_start_matches("0x")),
        "the answer names the value: {raw}"
    );
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );

    let (_, json, raw) = call(
        &rig.state,
        "/api/onboard/apply",
        apply("Do the thing.".to_string()),
    )
    .await;
    assert!(json["results"][0].get("refused").is_none(), "{raw}");
    assert_eq!(
        outbound::calls_for(repo),
        vec!["apply_local push".to_string()],
        "{raw}"
    );
}

/// A per-repository failure carries a key-value refusal as the check's sentence and its mark,
/// and any other failure keeps its words and no mark.
#[test]
fn a_repo_failure_marks_a_key_value_refusal_with_its_sentence() {
    let (key, record) = found(77);
    let keys = FoundKeyValues::records(vec![("(planted)".to_string(), record)]);
    let refusal = keys
        .refuse_send("The governance update", &format!("Never ship {key}."))
        .unwrap_err();
    let sentence = refusal.to_string();
    let entry = crate::client_delivery::repo_failure(
        "acme/app",
        &anyhow::Error::new(refusal).context("push acme/app"),
    );
    assert_eq!(entry["refused"], SEND_REFUSED, "{entry}");
    assert_eq!(entry["message"], sentence.as_str(), "{entry}");
    assert!(!entry.to_string().contains(key.trim_start_matches("0x")));
    let failed = crate::client_delivery::repo_failure("acme/app", &anyhow::anyhow!("rejected"));
    assert!(failed.get("refused").is_none(), "{failed}");
}

// ── The primitives, called directly ──────────────────────────────────────────────────────────

/// A tracker that records what it was asked to write.
#[derive(Default)]
struct RecordingTracker {
    writes: std::sync::Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl camerata_worktracker::WorkItemProvider for RecordingTracker {
    fn kind(&self) -> camerata_worktracker::Provider {
        camerata_worktracker::Provider::GitHub
    }
    async fn ingest_story(
        &self,
        _: &camerata_worktracker::ExternalRef,
    ) -> anyhow::Result<camerata_worktracker::CanonicalStory> {
        anyhow::bail!("not used")
    }
    async fn push_status(
        &self,
        r: &camerata_worktracker::ExternalRef,
        _: &camerata_worktracker::FeatureStatusReport,
    ) -> anyhow::Result<()> {
        self.writes
            .lock()
            .unwrap()
            .push(format!("push_status {}", r.external_id));
        Ok(())
    }
    async fn post_clarifying_questions(
        &self,
        r: &camerata_worktracker::ExternalRef,
        _: &[String],
    ) -> anyhow::Result<String> {
        self.writes
            .lock()
            .unwrap()
            .push(format!("post {}", r.external_id));
        Ok("c-1".to_string())
    }
    async fn poll(
        &self,
        _: Option<&str>,
    ) -> anyhow::Result<(Vec<camerata_worktracker::InboundWorkItemEvent>, String)> {
        anyhow::bail!("not used")
    }
}

/// `err` is the key-value refusal, with the seal sweep's sentence and not the value.
fn assert_refused_err(what: &str, err: &anyhow::Error, key: &str) {
    let refusal = send_refusal_in(err).unwrap_or_else(|| panic!("{what}: not refused: {err}"));
    let text = refusal.to_string();
    assert!(
        text.contains("(value-aware seal sweep)") && text.contains("was not written"),
        "{what}: {text}"
    );
    assert!(
        !text.contains(key.trim_start_matches("0x")) && !err.to_string().contains(key),
        "{what}: names the value: {text}"
    );
}

#[tokio::test]
async fn every_send_primitive_refuses_text_that_holds_a_found_key_and_sends_clean_text() {
    let (key, record) = found(71);
    let keys = FoundKeyValues::records(vec![("(planted)".to_string(), record)]);
    let bad = format!("The signer uses {key}.");
    let good = "The signer key was rotated.";
    let owner = "recorded-own";
    let names = [
        "kvp-comment",
        "kvp-pr-comment",
        "kvp-issue-id",
        "kvp-labels",
        "kvp-issue",
        "kvp-ticket",
        "kvp-arm-comment",
        "kvp-pr",
        "kvp-branch-pr",
        "kvp-ship",
        "kvp-arm",
        "kvp-apply",
    ];
    let repos: Vec<String> = names.iter().map(|n| format!("{owner}/{n}")).collect();
    let listed: Vec<&str> = repos.iter().map(String::as_str).collect();
    let p = &crate::project::ProjectStore::with_internal_repos_for_test(&listed);
    let dir = TempDir::new().unwrap();
    let ticket = |detail: &str| -> Vec<crate::onboard::Finding> {
        vec![serde_json::from_value(finding(detail)).unwrap()]
    };

    // Each send twice: with the found value (refused, nothing recorded), then clean (recorded).
    macro_rules! twice {
        ($what:expr, $repo:expr, $expected:expr, |$text:ident| $call:expr) => {{
            let $text: &str = &bad;
            let err = $call.await.map(|_| ()).unwrap_err();
            assert_refused_err($what, &err, &key);
            assert!(
                outbound::calls_for($repo).is_empty(),
                "{}: the host was asked",
                $what
            );
            let $text: &str = good;
            let _ = $call.await;
            assert_eq!(
                outbound::calls_for($repo),
                vec![$expected.to_string()],
                "{}",
                $what
            );
        }};
    }
    twice!("comment_on_issue", &repos[0], "comment_on_issue", |t| {
        crate::github_issues::comment_on_issue(p, &keys, &repos[0], 1, t, "tok")
    });
    twice!("pr::post_pr_comment", &repos[1], "comment_on_issue", |t| {
        crate::pr::post_pr_comment(p, &keys, &repos[1], 1, t, "tok")
    });
    twice!(
        "create_issue_returning_id",
        &repos[2],
        "create_issue_returning_id",
        |t| crate::github_issues::create_issue_returning_id(
            p,
            &keys,
            owner,
            names[2],
            "tok",
            "Rotate the signer",
            t
        )
    );
    twice!(
        "add_labels_to_issue",
        &repos[3],
        "add_labels_to_issue",
        |t| {
            crate::github_issues::add_labels_to_issue(p, &keys, owner, names[3], 1, &[t], "tok")
        }
    );
    twice!("onboard::create_issue", &repos[4], "create_issue", |t| {
        crate::onboard::create_issue(p, &keys, owner, names[4], "tok", t, "body")
    });
    twice!("create_tech_debt_ticket", &repos[5], "create_issue", |t| {
        crate::onboard::create_tech_debt_ticket(
            p,
            &keys,
            owner,
            names[5],
            "tok",
            "Tech debt",
            &ticket(t),
        )
    });
    twice!("arm::post_pr_comment", &repos[6], "post_pr_comment", |t| {
        crate::arm::post_pr_comment(p, &keys, owner, names[6], 1, t, "tok")
    });
    twice!("open_pr_with_base", &repos[7], "open_pr_with_base", |t| {
        crate::workspace::open_pr_with_base(p, &keys, &repos[7], "work", None, "Rotate", t, "tok")
    });
    twice!("open_branch_pr", &repos[8], "open_pr_with_base", |t| {
        crate::workspace::open_branch_pr(p, &keys, &repos[8], "work", t, "body", "tok")
    });
    twice!("ship", &repos[9], "ship", |t| {
        crate::workspace::ship(p, &keys, &repos[9], "work", "Rotate", t, dir.path(), "tok")
    });
    // Review round 1, must-fix 1: the governance files (custom rule text, an ignore's reason).
    twice!("arm_repo", &repos[10], "arm_repo", |t| {
        crate::arm::arm_repo(
            p,
            &keys,
            owner,
            names[10],
            "tok",
            &[(".camerata/rules.md".to_string(), t.to_string())],
        )
    });
    let clone = TempDir::new().unwrap();
    let init = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(clone.path())
        .output()
        .unwrap();
    assert!(init.status.success(), "git init");
    twice!("apply_local push", &repos[11], "apply_local push", |t| {
        crate::workspace::apply_local(
            p,
            &keys,
            clone.path(),
            &repos[11],
            None,
            "camerata/onboard-governance",
            &[(".camerata/rules.md".to_string(), t.to_string())],
            "Add governance",
            "tok",
            false,
            true,
        )
    });
}

#[tokio::test]
async fn the_tracker_writes_refuse_text_that_holds_a_found_key_and_pass_clean_text() {
    let (key, record) = found(72);
    let keys = FoundKeyValues::records(vec![("(planted)".to_string(), record)]);
    let p = &crate::project::ProjectStore::with_internal_repos_for_test(&["acme/own"]);
    let tracker = std::sync::Arc::new(RecordingTracker::default());
    let handle =
        crate::provider::ProviderHandle::new(tracker.clone(), "recording".to_string(), true);
    let item = camerata_worktracker::ExternalRef {
        provider: camerata_worktracker::Provider::GitHub,
        external_id: "4".to_string(),
        container: Some("acme/own".to_string()),
        url: String::new(),
        revision: None,
    };
    let report = |url: String| camerata_worktracker::FeatureStatusReport {
        status: camerata_worktracker::FeatureStatus::Intake,
        pr_links: Vec::new(),
        gate_results: Vec::new(),
        sign_off: None,
        provenance_url: url,
    };
    let err = handle
        .post_clarifying_questions(p, &keys, &item, &[format!("Is {key} still used?")])
        .await
        .unwrap_err();
    assert_refused_err("clarifying questions", &err, &key);
    let err = handle
        .push_status(
            p,
            &keys,
            &item,
            &report(format!("https://example.test/{key}")),
        )
        .await
        .unwrap_err();
    assert_refused_err("status comment", &err, &key);
    assert!(
        tracker.writes.lock().unwrap().is_empty(),
        "the tracker was asked"
    );

    handle
        .post_clarifying_questions(p, &keys, &item, &["Is the old key still used?".to_string()])
        .await
        .unwrap();
    handle
        .push_status(
            p,
            &keys,
            &item,
            &report("https://example.test/run".to_string()),
        )
        .await
        .unwrap();
    assert_eq!(
        *tracker.writes.lock().unwrap(),
        vec!["post 4".to_string(), "push_status 4".to_string()]
    );
}

#[test]
fn a_refusal_names_every_place_and_the_inspection_whose_list_cannot_be_read_never_the_value() {
    let (key, record) = found(73);
    let keys = FoundKeyValues::records(vec![
        ("(the inspection of Acme started then)".to_string(), record),
        (
            "(the inspection of Old started long ago)".to_string(),
            KeyValueRecord::SavedBeforeRecording,
        ),
    ]);
    let text = format!("line one\nkey {key}\nline three");
    let refusal = keys.refuse_send("The comment", &text).unwrap_err();
    assert_eq!(refusal.file, "The comment");
    let places: Vec<&str> = refusal.problems.iter().map(|(at, _)| at.as_str()).collect();
    assert_eq!(
        places,
        vec!["line 2", "(the inspection of Old started long ago)"],
        "{refusal}"
    );
    let body = refusal.send_body().to_string();
    assert!(!body.contains(key.trim_start_matches("0x")), "{body}");
    assert!(!format!("{refusal:?}").contains(key.trim_start_matches("0x")));
    // A list with nothing found and no text that holds a value pass.
    assert!(FoundKeyValues::none()
        .refuse_send("The comment", &text)
        .is_ok());
}

// ── Source scan: the check is first in every send primitive ──────────────────────────────────

/// The functions that send text to a code host, each of which runs the check itself before it
/// reports to the test host or builds a request. `(file, function, what it sends)`.
const TEXT_SENDS: &[(&str, &str)] = &[
    ("github_issues.rs", "comment_on_issue"),
    ("github_issues.rs", "create_issue_returning_id"),
    ("github_issues.rs", "add_labels_to_issue"),
    ("onboard/report.rs", "create_issue"),
    ("arm.rs", "post_pr_comment"),
    ("arm.rs", "arm_repo"),
    ("workspace.rs", "ship"),
    ("workspace.rs", "apply_local"),
    ("workspace.rs", "open_pr_with_base"),
    ("provider.rs", "post_clarifying_questions"),
    ("provider.rs", "push_status"),
];

/// Functions in the same files that send to a code host but carry no text the app writes:
/// `(file, function, why)`. A new send in these files fails the scan until it is in one list.
const NO_TEXT_SENDS: &[(&str, &str, &str)] = &[
    (
        "github_issues.rs",
        "list_open_issues_with_parents",
        "a read: the GraphQL query and the repository name",
    ),
    ("github_issues.rs", "add_assignee_to_issue", "a login"),
    ("github_issues.rs", "link_sub_issue", "two issue ids"),
    (
        "create_app.rs",
        "create_and_push_repo",
        "checked by its one caller, scaffold_and_register",
    ),
];

/// `(name, body)` of every function in `live`, the body running to the next function.
fn functions(live: &str) -> Vec<(String, String)> {
    let re =
        regex::Regex::new(r"(?m)^\s*(?:pub(?:\([a-z]+\))? )?(?:async )?fn ([a-z_0-9]+)").unwrap();
    let starts: Vec<(usize, String)> = re
        .captures_iter(live)
        .map(|c| (c.get(0).unwrap().start(), c[1].to_string()))
        .collect();
    starts
        .iter()
        .enumerate()
        .map(|(i, (at, name))| {
            let end = starts.get(i + 1).map_or(live.len(), |(next, _)| *next);
            (name.clone(), live[*at..end].to_string())
        })
        .collect()
}

/// The source of `file` before its test module.
fn live_source(file: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(file);
    let text = std::fs::read_to_string(path).unwrap();
    match text.find("#[cfg(test)]\nmod tests") {
        Some(at) => text[..at].to_string(),
        None => text,
    }
}

#[test]
fn every_function_that_sends_text_to_a_code_host_runs_the_check_first() {
    for (file, name) in TEXT_SENDS {
        let live = live_source(file);
        let body = functions(&live)
            .into_iter()
            .find(|(n, _)| n == name)
            .map(|(_, b)| b)
            .unwrap_or_else(|| panic!("{file}: no fn {name}"));
        let check = body
            .find("keys.refuse_send(")
            .unwrap_or_else(|| panic!("{file}: {name} does not run the key-value check"));
        for later in [
            "intercept(",
            "ReqwestTransport::new",
            "transport.post(",
            "git(",
            ".provider.",
        ] {
            if let Some(at) = body.find(later) {
                assert!(
                    check < at,
                    "{file}: {name} runs `{later}` before the key-value check"
                );
            }
        }
    }
    // create_app's one sender is checked by its caller, before anything is created.
    let live = live_source("create_app.rs");
    let caller = functions(&live)
        .into_iter()
        .find(|(n, _)| n == "scaffold_and_register")
        .unwrap()
        .1;
    let check = caller.find(".refuse_send(").expect("create_app checks");
    for later in [
        "resolve_login(",
        "scaffold_skeleton(",
        "create_and_push_repo(",
    ] {
        assert!(
            check < caller.find(later).unwrap(),
            "create_app: {later} first"
        );
    }
}

#[test]
fn no_function_sends_to_a_code_host_without_being_listed() {
    let files = [
        "github_issues.rs",
        "onboard/report.rs",
        "arm.rs",
        "pr.rs",
        "workspace.rs",
        "create_app.rs",
        "provider.rs",
    ];
    for file in files {
        let live = live_source(file);
        for (name, body) in functions(&live) {
            let sends = body.contains("transport.post(")
                || body.contains("transport.put(")
                || body.contains("\n        .post(")
                || body.contains("\n            .put(")
                || body.contains("\n        .put(")
                || body.contains("\n            .post(");
            if !sends {
                continue;
            }
            let listed = TEXT_SENDS.iter().any(|(f, n)| *f == file && *n == name)
                || NO_TEXT_SENDS
                    .iter()
                    .any(|(f, n, _)| *f == file && *n == name);
            assert!(
                listed,
                "{file}: `{name}` sends to a code host but is in neither TEXT_SENDS (it runs the \
                 key-value check, #1006) nor NO_TEXT_SENDS (it carries no text the app writes)"
            );
        }
    }
}

/// The work of one send and of the list at real size, 13 repositories and 8,500 findings: each
/// saved list is read once, wherever its run is kept, and no report is copied out of a store.
#[test]
fn at_13_repositories_and_8500_findings_a_send_reads_each_list_once_and_copies_no_report() {
    use crate::review_view::saved_inspection_tests::saved::{Saved, FINDINGS, REPOS};
    let saved = Saved::in_memory(FINDINGS);
    let state = &saved.state;
    let entry = state
        .inspections
        .latest(&saved.project_id)
        .expect("an inspection");
    assert_eq!(entry.report.findings.len(), 8_500);
    let append = |report: &crate::onboard::ScanReport| {
        state
            .inspections
            .append(crate::inspections::InspectionEntry::from_report(
                &saved.project_id,
                report.clone(),
                crate::inspections::InspectionKind::Full,
            ))
            .expect("saved");
    };
    // Two more inspections of the same size. One was saved before values were recorded.
    let mut report = entry.report.clone();
    report
        .ledger
        .record_key_values(KeyValueRecord::SavedBeforeRecording);
    append(&report);
    // One holds a found value in each of the 13 repositories, and is also the project's last
    // and most recent inspection.
    let mut run = RunKeyValues::start();
    for n in 0..REPOS {
        let key = wallet_hex_key(900 + n as u64);
        run.record_files(
            &format!("acme/service-{n:02}"),
            &[(
                "src/signer.ts".to_string(),
                format!("const signer = new Wallet(\"{key}\");\n"),
            )],
        );
    }
    report.run_id = Some("run-real-size".to_string());
    report.ledger.record_key_values(run.into_record());
    append(&report);
    state
        .last_scan
        .lock()
        .unwrap()
        .insert(saved.project_id.clone(), report.clone());
    *state.recent_scan.lock().unwrap() = Some(report.clone());

    send_work::take();
    let refused = FoundKeyValues::of(state).refuse_send("The comment", "Fixed in the last commit.");
    let (lists_read, copied) = send_work::take();

    assert!(refused.is_err(), "one inspection has no list to check");
    assert_eq!(lists_read, 3, "one for each saved inspection");
    assert_eq!(copied, 0, "a send copied a report");

    let unchecked = unchecked_inspections(state);
    let (_, copied) = send_work::take();

    assert_eq!(unchecked.len(), 1, "{unchecked:?}");
    assert_eq!(copied, 0, "the list copied a report");
}
