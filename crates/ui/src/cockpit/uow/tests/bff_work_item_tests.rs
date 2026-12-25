//! Tier-2 network-helper tests (wiremock): the UoW fetch, status and transitions, work items,
//! authoring, review, and CI rules. See `bff_tests` for the shared conventions.

use super::*;

// ── fetch_uow: GET /api/uow/:id → Option<UowView> ───────────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_uow_parses_story_and_stage() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/uow/CAM-5"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "story_id": "CAM-5",
            "stage": "development",
            "branch": "feature/x",
        })))
        .expect(1)
        .mount(&server)
        .await;

    // enc_seg("CAM-5") leaves it unchanged → the path is /api/uow/CAM-5.
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::fetch_uow("CAM-5").await;

    let uow = out.expect("valid UowView parses");
    assert_eq!(uow.story_id, "CAM-5");
    assert_eq!(uow.stage, UowStage::Development);
    assert_eq!(uow.branch.as_deref(), Some("feature/x"));
}

// ── post_uow_status: POST /api/uow/:id/status (wire str) ─────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn post_uow_status_sends_wire_string_and_returns_some_on_2xx() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/status"))
        .and(body_json(serde_json::json!({ "status": "in_progress" })))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "any": "body" })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::post_uow_status(&AppFolder::default(), "CAM-1", DevStatus::InProgress).await;

    assert_eq!(out, Some(()));
}

// ── post_uow_transition: 2xx → Ok, 409 → Blocked ────────────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn post_uow_transition_ok_on_2xx() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/approve-decisions"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::post_uow_transition(&AppFolder::default(), "CAM-1", "approve-decisions").await;

    assert!(matches!(out, TransitionOutcome::Ok));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn post_uow_transition_maps_409_to_blocked() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/approve-decisions"))
        .respond_with(
            ResponseTemplate::new(409)
                .set_body_json(serde_json::json!({ "reason": "decisions pending" })),
        )
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::post_uow_transition(&AppFolder::default(), "CAM-1", "approve-decisions").await;

    match out {
        TransitionOutcome::Blocked(r) => assert_eq!(r, "decisions pending"),
        _ => panic!("a 409 must map to Blocked"),
    }
}

// ── pull_work_items: POST /api/workitems/pull → items ───────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn pull_work_items_parses_items_envelope() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/workitems/pull"))
        .and(body_json(serde_json::json!({})))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "items": [{ "id": "github:o/r#1", "number": 1, "title": "Bug" }]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::pull_work_items().await;

    let items = out.expect("items parse");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "github:o/r#1");
    assert_eq!(items[0].title, "Bug");
}

// ── assign_work_item: POST /api/workitems/assign builds the right call ──────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn assign_work_item_posts_login_and_returns_updated_assignees() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    // The request body MUST carry the work_item_id + the login as `assignee`.
    Mock::given(method("POST"))
        .and(path("/api/workitems/assign"))
        .and(body_json(serde_json::json!({
            "work_item_id": "github:o/r#20",
            "assignee": "octocat"
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "assignees": ["octocat"],
            "updated_at": "2026-07-06T08:00:00Z"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::assign_work_item("github:o/r#20", "octocat").await;

    let result = out.done().expect("assign result");
    assert_eq!(result.assignees, vec!["octocat".to_string()]);
    assert_eq!(result.updated_at, "2026-07-06T08:00:00Z");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn assign_work_item_fails_when_not_ok() {
    use crate::delivery_notice::Delivery;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/workitems/assign"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": false
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::assign_work_item("github:o/r#20", "octocat").await;

    assert!(
        matches!(out, Delivery::Failed),
        "ok:false must map to Failed so the caller toasts"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn assign_work_item_reads_a_delivery_refusal_as_refused() {
    use crate::delivery_notice::{Delivery, NOTICE};
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/workitems/assign"))
        .respond_with(ResponseTemplate::new(409).set_body_json(serde_json::json!({
            "ok": false,
            "refused": "client_delivery",
            "message": NOTICE,
            "error": NOTICE,
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::assign_work_item("github:o/r#20", "octocat").await;

    assert!(
        matches!(out, Delivery::Refused(ref notice) if notice == NOTICE),
        "a client-delivery refusal carries the server's notice"
    );
}

// ── fetch_me_login: GET /api/me → login ─────────────────────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_me_login_reads_login_and_none_when_null() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    // Present login.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/me"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "login": "octocat" })),
        )
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::fetch_me_login().await;
    assert_eq!(out, Some("octocat".to_string()));

    // Null login → None (button hidden).
    let server2 = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/me"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "login": null })),
        )
        .mount(&server2)
        .await;
    let _env2 = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server2.uri());
    let out2 = super::fetch_me_login().await;
    assert!(out2.is_none());
}

// ── check_work_items_updated: POST /api/workitems/updated-check → updates ────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn check_work_items_updated_parses_update_rows() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/workitems/updated-check"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "updates": [
                { "work_item_id": "github:o/r#20", "updated_at": "2026-07-06T08:00:00Z", "state": "open" }
            ]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let items = vec![("github:o/r#20".to_string(), "o/r".to_string(), 20u64)];
    let out = super::check_work_items_updated(&items).await;

    let rows = out.expect("updates parse");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].work_item_id, "github:o/r#20");
    assert_eq!(rows[0].updated_at, "2026-07-06T08:00:00Z");
    assert_eq!(rows[0].state, "open");
}

// ── fetch_uows: GET /api/uows → uows ────────────────────────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_uows_parses_uows_envelope() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/uows"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "uows": [{ "id": "CAM-1", "stage": "intake", "authoring": false }]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::fetch_uows().await;

    let uows = out.expect("uows parse");
    assert_eq!(uows.len(), 1);
    assert_eq!(uows[0].id, "CAM-1");
    assert_eq!(uows[0].stage, UowStage::Intake);
}

// ── create_uow_from_work_item: POST /api/uow/from-workitem ───────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn create_uow_from_work_item_sends_id_and_parses_result() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/from-workitem"))
        .and(body_json(
            serde_json::json!({ "work_item_id": "github:o/r#1" }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "uow_id": "CAM-1", "created": true
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::create_uow_from_work_item("github:o/r#1").await;

    let res = out.expect("result parses");
    assert_eq!(res.uow_id, "CAM-1");
    assert!(res.created);
}

// ── create_blank_uow: normalizes empty parent → null ────────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn create_blank_uow_normalizes_empty_parent_to_null() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/blank"))
        .and(body_json(serde_json::json!({ "parent_id": null })))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "uow_id": "CAM-9" })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let id = super::create_blank_uow(Some("   ".to_string())).await;

    assert_eq!(id.as_deref(), Some("CAM-9"));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn create_blank_uow_sends_non_empty_parent() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/blank"))
        .and(body_json(serde_json::json!({ "parent_id": "42" })))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "uow_id": "CAM-9" })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let id = super::create_blank_uow(Some("42".to_string())).await;

    assert_eq!(id.as_deref(), Some("CAM-9"));
}

// ── delete_uow: DELETE /api/uow/:id ─────────────────────────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn delete_uow_true_on_2xx() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path("/api/uow/CAM-1"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::delete_uow("CAM-1").await;

    assert!(ok);
}

// ── set_draft_parent: empty → null, else value ──────────────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_draft_parent_clears_with_null_on_empty() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/set-draft-parent"))
        .and(body_json(serde_json::json!({ "parent_id": null })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::set_draft_parent("CAM-1", "   ").await;

    assert!(ok);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_draft_parent_sends_trimmed_value() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/set-draft-parent"))
        .and(body_json(serde_json::json!({ "parent_id": "42" })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::set_draft_parent("CAM-1", "  42  ").await;

    assert!(ok);
}

// ── fetch_authoring_uow: GET /api/uow/:id → AuthoringUowView ─────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_authoring_uow_parses_authoring_state() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/uow/CAM-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "story_id": "CAM-1",
            "authoring": { "draft_title": "T", "draft_body": "B", "chat": [] },
            "parent_id": "9",
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::fetch_authoring_uow("CAM-1").await;

    let v = out.expect("authoring view parses");
    assert_eq!(v.story_id, "CAM-1");
    let authoring = v.authoring.expect("authoring present");
    assert_eq!(authoring.draft_title, "T");
    assert_eq!(v.parent_id.as_deref(), Some("9"));
}

// ── post_author_message: empty model omits the model field ──────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn post_author_message_omits_model_when_blank() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/author"))
        .and(body_json(serde_json::json!({ "message": "hi" })))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "story_id": "CAM-1" })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::post_author_message("CAM-1", "hi", "  ").await;

    assert_eq!(out.expect("parses").story_id, "CAM-1");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn post_author_message_includes_trimmed_model() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/author"))
        .and(body_json(
            serde_json::json!({ "message": "hi", "model": "claude-opus-5" }),
        ))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "story_id": "CAM-1" })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::post_author_message("CAM-1", "hi", "  claude-opus-5  ").await;

    assert!(out.is_some());
}

// ── post_publish: 2xx → Ok, 4xx → Rejected(reason) ──────────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn post_publish_ok_on_2xx() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/publish"))
        .and(body_json(serde_json::json!({ "repo": "o/r" })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::post_publish("CAM-1", "o/r").await;

    assert!(matches!(
        out,
        crate::delivery_notice::Delivery::Done(PublishOutcome::Ok)
    ));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn post_publish_rejected_uses_error_field() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/publish"))
        .respond_with(
            ResponseTemplate::new(400)
                .set_body_json(serde_json::json!({ "error": "title required" })),
        )
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::post_publish("CAM-1", "o/r").await;

    match out {
        crate::delivery_notice::Delivery::Done(PublishOutcome::Rejected(r)) => {
            assert_eq!(r, "title required")
        }
        _ => panic!("a 400 must map to Rejected"),
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn post_publish_refusal_is_a_delivery_refusal() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/publish"))
        .respond_with(
            ResponseTemplate::new(409)
                .set_body_json(crate::delivery_notice::click_support::refusal_body()),
        )
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::post_publish("CAM-1", "o/r").await;

    match out {
        crate::delivery_notice::Delivery::Refused(notice) => {
            assert_eq!(notice, crate::delivery_notice::NOTICE)
        }
        _ => panic!("a 409 refusal must map to Delivery::Refused"),
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn post_publish_transport_failure_is_failed() {
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", "http://127.0.0.1:1");
    let out = super::post_publish("CAM-1", "o/r").await;

    assert!(matches!(out, crate::delivery_notice::Delivery::Failed));
}

// ── refresh_work_item: unwraps the { item } envelope ────────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn refresh_work_item_unwraps_item() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/workitems/refresh"))
        .and(body_json(
            serde_json::json!({ "work_item_id": "github:o/r#1" }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "item": { "id": "github:o/r#1", "title": "Refreshed", "number": 1 }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::refresh_work_item("github:o/r#1").await;

    let item = out.expect("item parses");
    assert_eq!(item.title, "Refreshed");
}

// ── comment_on_work_item: ok=true → url, ok=false → None ────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn comment_on_work_item_returns_url_when_ok() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/workitems/comment"))
        .and(body_json(
            serde_json::json!({ "work_item_id": "wi-1", "body": "note" }),
        ))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "ok": true, "url": "http://gh/c" })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::comment_on_work_item("wi-1", "note").await.done();

    assert_eq!(out.as_deref(), Some("http://gh/c"));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn comment_on_work_item_none_when_not_ok() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/workitems/comment"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": false })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::comment_on_work_item("wi-1", "note").await.done();

    assert!(out.is_none());
}

// ── set_work_item_parent: ok → Ok(()), refusal → the notice, else Err(message) ──
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_work_item_parent_ok() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/workitems/set-parent"))
        .and(body_json(
            serde_json::json!({ "work_item_id": "wi-1", "parent_number": "42" }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::set_work_item_parent("wi-1", "42").await;

    assert_eq!(out.done(), Some(Ok(())));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_work_item_parent_err_uses_message() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/workitems/set-parent"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "ok": false, "message": "no such parent" })),
        )
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::set_work_item_parent("wi-1", "42").await;

    assert_eq!(out.done(), Some(Err("no such parent".to_string())));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_work_item_parent_refusal_is_the_notice() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/workitems/set-parent"))
        .respond_with(
            ResponseTemplate::new(409)
                .set_body_json(crate::delivery_notice::click_support::refusal_body()),
        )
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::set_work_item_parent("wi-1", "42").await;

    assert_eq!(
        out,
        crate::delivery_notice::Delivery::Refused(crate::delivery_notice::NOTICE.to_string())
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_work_item_parent_transport_failure_is_failed() {
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", "http://127.0.0.1:1");
    let out = super::set_work_item_parent("wi-1", "42").await;

    assert_eq!(out, crate::delivery_notice::Delivery::Failed);
}

// ── fetch_work_item_comments / _assignees: degrade to empty ─────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_work_item_comments_parses_list() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/workitems/comments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "comments": [{ "author": "bob", "body": "hi", "created_at": "2026-01-01" }]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::fetch_work_item_comments("wi-1").await;

    assert_eq!(out.len(), 1);
    assert_eq!(out[0].author, "bob");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_work_item_assignees_parses_users() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/workitems/assignees"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "users": ["alice", "bob"]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::fetch_work_item_assignees("wi-1").await;

    assert_eq!(out, vec!["alice", "bob"]);
}

// ── fetch_investigation_review: GET /api/uow/:id/investigation ──────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_investigation_review_parses_note_and_decisions() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/uow/CAM-1/investigation"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "story_id": "CAM-1",
            "note_present": true,
            "note": { "story_id": "CAM-1", "note": "found X", "reviewed": false },
            "decisions": [],
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::fetch_investigation_review("CAM-1").await;

    let v = out.expect("review parses");
    assert!(v.note_present);
    assert_eq!(v.note.expect("note").note, "found X");
}

// ── post_decisions: POSTs the serialized record set verbatim ────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn post_decisions_posts_serialized_records() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let decisions = vec![DecisionRecordView {
        artifact_id: "a1".into(),
        story_id: "CAM-1".into(),
        label: "Storage".into(),
        question: "Which backend?".into(),
        rationale: "fast".into(),
        alternatives_considered: vec!["sql".into()],
        option_descriptions: Vec::new(),
        outcome: DecisionOutcomeView::Approved,
        provenance: RevisionProvenanceView::default(),
    }];
    // The helper serializes the slice directly; compute the exact expected JSON.
    let expected = serde_json::to_value(&decisions).expect("serializes");

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/decisions"))
        .and(body_json(expected))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::post_decisions(&AppFolder::default(), "CAM-1", &decisions).await;

    assert!(ok);
}

// ── mark_investigation_reviewed: ok=true → true ─────────────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn mark_investigation_reviewed_true_when_ok() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/investigation/review"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::mark_investigation_reviewed(&AppFolder::default(), "CAM-1").await;

    assert!(ok);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn mark_investigation_reviewed_false_when_not_ok() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/investigation/review"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": false })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::mark_investigation_reviewed(&AppFolder::default(), "CAM-1").await;

    assert!(!ok);
}

// ── wire_ci_rules_tier: POST /api/onboard/ci-rules → Done(Ok(url)) / Done(Err(message)) / Refused ──
#[tokio::test]
#[serial_test::serial(process_env)]
async fn wire_ci_rules_tier_sends_payload_and_returns_url() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let rules = vec![CiRuleItem {
        id: "LINT-1".into(),
        title: "No any".into(),
        enforcement: "mechanical".into(),
        linter: Some("eslint".into()),
    }];
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/ci-rules"))
        .and(body_json(serde_json::json!({
            "repo": "o/r",
            "tier": "mechanical",
            "rules": rules.clone(),
        })))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "ok": true, "url": "http://gh/issue/1" })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::wire_ci_rules_tier(&AppFolder::default(), "o/r", "mechanical", rules).await;

    assert_eq!(out.done(), Some(Ok("http://gh/issue/1".to_string())));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn wire_ci_rules_tier_err_uses_message() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/ci-rules"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "ok": false, "message": "repo not onboarded" })),
        )
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out =
        super::wire_ci_rules_tier(&AppFolder::default(), "o/r", "mechanical", Vec::new()).await;

    assert_eq!(out.done(), Some(Err("repo not onboarded".to_string())));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn wire_ci_rules_tier_refusal_is_the_delivery_notice() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/ci-rules"))
        .respond_with(
            ResponseTemplate::new(409)
                .set_body_json(crate::delivery_notice::click_support::refusal_body()),
        )
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out =
        super::wire_ci_rules_tier(&AppFolder::default(), "o/r", "mechanical", Vec::new()).await;

    assert_eq!(
        out,
        crate::delivery_notice::Delivery::Refused(crate::delivery_notice::NOTICE.to_string())
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn wire_ci_rules_tier_missing_url_is_an_error() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/ci-rules"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out =
        super::wire_ci_rules_tier(&AppFolder::default(), "o/r", "mechanical", Vec::new()).await;

    assert_eq!(
        out.done(),
        Some(Err("server returned ok but no url".to_string()))
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn wire_ci_rules_tier_missing_message_uses_unknown_error() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/ci-rules"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": false })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out =
        super::wire_ci_rules_tier(&AppFolder::default(), "o/r", "mechanical", Vec::new()).await;

    assert_eq!(out.done(), Some(Err("unknown error".to_string())));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn wire_ci_rules_tier_unreadable_answer_keeps_the_reason() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/ci-rules"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not json"))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out =
        super::wire_ci_rules_tier(&AppFolder::default(), "o/r", "mechanical", Vec::new()).await;

    assert_eq!(
        out.done(),
        Some(Err(
            "invalid response: error decoding response body".to_string()
        ))
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn wire_ci_rules_tier_send_error_keeps_the_reason() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind a free port");
    let port = listener.local_addr().expect("local addr").port();
    drop(listener);
    let base = format!("http://127.0.0.1:{port}");
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", &base);
    let out =
        super::wire_ci_rules_tier(&AppFolder::default(), "o/r", "mechanical", Vec::new()).await;

    assert_eq!(
        out.done(),
        Some(Err(format!(
            "request failed: the server could not be reached (error sending request for url ({base}/api/health))."
        )))
    );
}
