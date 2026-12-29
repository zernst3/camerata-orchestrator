use std::cell::Cell;

use camerata_api_types::decisions::{DecisionState, NewDecisionReq, Scope};
use camerata_api_types::edits::{EditField, NewEditReq};
use camerata_api_types::review_view::{ReviewViewError, TreeView, SITES_PAGE_SIZE};
use camerata_ui_core::test_support::review_fixtures::{dataset_30k, dataset_base};
use camerata_ui_core::tree::state::{TreeIndex, TreeState};
use wiremock::matchers::{body_json, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::review_source::FixtureReviewSource;

fn http(server: &MockServer) -> HttpReviewSource {
    HttpReviewSource::new(&server.uri(), "p1".to_string())
}

#[tokio::test]
async fn the_http_source_reads_the_tree_from_the_review_route() {
    let server = MockServer::start().await;
    let tree = dataset_base().tree;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review/tree"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&tree))
        .expect(1)
        .mount(&server)
        .await;
    let got = http(&server).tree().await.unwrap();
    assert_eq!(got, tree);
}

#[tokio::test]
async fn a_pinned_run_is_sent_as_run_id() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review/tree"))
        .and(query_param("run_id", "insp-9"))
        .respond_with(ResponseTemplate::new(200).set_body_json(dataset_base().tree))
        .expect(1)
        .mount(&server)
        .await;
    let src = http(&server).for_run("insp-9");
    assert!(src.tree().await.is_ok());
}

#[tokio::test]
async fn sites_come_with_the_node_the_cursor_and_the_limit() {
    let server = MockServer::start().await;
    let ds = dataset_base();
    let node = ds.tree.nodes[0].id.clone();
    let page = ds.sites_page(&node, None, 10).unwrap();
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review/sites"))
        .and(query_param("node", node.as_str()))
        .and(query_param("cursor", "abcd"))
        .and(query_param("limit", "10"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&page))
        .expect(1)
        .mount(&server)
        .await;
    let got = http(&server)
        .sites_page(&node, Some("abcd"), 10)
        .await
        .unwrap();
    assert_eq!(got, page);
}

#[tokio::test]
async fn a_refusal_comes_back_as_the_servers_own_words() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review/tree"))
        .respond_with(
            ResponseTemplate::new(409).set_body_json(ReviewViewError {
                ok: false,
                code: "no_inspection".to_string(),
                message: "This project has no completed inspection to review. Run an audit first."
                    .to_string(),
            }),
        )
        .mount(&server)
        .await;
    let err = http(&server).tree().await.unwrap_err();
    assert_eq!(
        err.message,
        "This project has no completed inspection to review. Run an audit first."
    );
}

#[tokio::test]
async fn a_body_that_is_not_a_refusal_gets_the_status() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review/tree"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&server)
        .await;
    let err = http(&server).tree().await.unwrap_err();
    assert_eq!(err.message, "The request failed with status 500.");
}

#[tokio::test]
async fn a_server_that_is_not_there_is_named() {
    let src = HttpReviewSource::new("http://127.0.0.1:1", "p1".to_string());
    let err = src.tree().await.unwrap_err();
    assert!(
        err.message.contains("did not answer at http://127.0.0.1:1"),
        "{err}"
    );
}

/// A server that takes a write and never answers: every write gives up in time, or it would hold
/// back every export (third look at PR 1846). What became of it is not known.
#[tokio::test]
async fn a_text_and_apply_to_them_too_do_not_wait_for_ever() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_delay(std::time::Duration::from_secs(120)))
        .mount(&server)
        .await;
    let api = http(&server);
    let edit = NewEditReq {
        key: "sub:R-A/1".to_string(),
        field: EditField::Summary,
        new: "The versions are in the address.".to_string(),
        reason: "it named another rule".to_string(),
        by: String::new(),
        run_id: "insp-1".to_string(),
    };
    let (text, applied) = tokio::join!(api.post_edit(edit), api.apply_to_kept("dec-1", Vec::new()));
    assert!(text.expect_err("no answer").outcome_unknown());
    assert!(applied.expect_err("no answer").outcome_unknown());
}

/// A Save whose answer was lost waits for this read, so it gives up in time too.
#[tokio::test]
async fn the_read_of_a_rows_edits_does_not_wait_for_ever() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/edits"))
        .respond_with(ResponseTemplate::new(200).set_delay(std::time::Duration::from_secs(120)))
        .mount(&server)
        .await;
    let api = http(&server);
    let read = tokio::time::timeout(std::time::Duration::from_secs(30), api.edits_on("k1"));
    let read = read.await.expect("it gives up by itself");
    assert!(read.expect_err("no answer").outcome_unknown());
}

#[tokio::test]
async fn a_decision_is_posted_as_json_and_the_record_comes_back() {
    let server = MockServer::start().await;
    let req = NewDecisionReq {
        seen_decision: None,
        seen_members: None,
        replaces: None,
        ruling_scope: None,
        scope: Scope::Node("sub:X/1".to_string()),
        key: String::new(),
        state: DecisionState::Confirmed,
        reason: "same pattern".to_string(),
        decided_by: String::new(),
        needed_me: None,
        sample_verdict: None,
        except: vec!["k1".to_string()],
        run_id: "insp-1".to_string(),
        decided_at: "2026-12-22T10:00:00Z".to_string(),
    };
    let writes = RecordingWrites::default();
    let recorded = writes.post_decision(req.clone()).await.unwrap();
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/decisions"))
        .and(body_json(&req))
        .respond_with(ResponseTemplate::new(200).set_body_json(&recorded))
        .expect(1)
        .mount(&server)
        .await;
    let got = http(&server).post_decision(req).await.unwrap();
    assert_eq!(got, recorded);
}

#[tokio::test]
async fn the_settings_writes_go_to_their_routes_and_a_budget_request_carries_the_locked_reason() {
    use camerata_api_types::review::EscalationReason;
    use camerata_api_types::review_view::SampleSizeReq;
    use camerata_ui_core::review_settings::{escalation_req, SettingsDraft};

    let server = MockServer::start().await;
    let view = dataset_base().settings;
    // Every other reason switched off: the evidence-unverified one still rides along.
    let mut draft = SettingsDraft::from_view(&view);
    draft.reasons.clear();
    draft.rate = "2.5".to_string();
    let req = escalation_req(&draft, &view.limits).unwrap();
    assert_eq!(
        req.over_budget_reasons,
        [EscalationReason::EvidenceUnverified]
    );
    assert!(
        serde_json::to_string(&req)
            .unwrap()
            .contains("evidence_unverified"),
        "on the wire"
    );
    let outcome = FixtureReviewSource::base()
        .preview_budget(req.clone())
        .await
        .unwrap();
    for (route, applied) in [
        ("escalation-budget/preview", false),
        ("escalation-budget", true),
    ] {
        let mut body = outcome.clone();
        body.applied = applied;
        Mock::given(method("POST"))
            .and(path(format!("/api/projects/p1/{route}")))
            .and(body_json(&req))
            .respond_with(ResponseTemplate::new(200).set_body_json(&body))
            .expect(1)
            .mount(&server)
            .await;
    }
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/sample-size"))
        .and(body_json(SampleSizeReq {
            sample_size_per_run: 0,
        }))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            camerata_api_types::review_view::SampleSizeResp {
                sample_size_per_run: 0,
                lane_off: true,
            },
        ))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/step-models"))
        .and(body_json(
            serde_json::json!({ "step": "group_review", "model": "claude-opus-5-5" }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })))
        .expect(1)
        .mount(&server)
        .await;
    let src = http(&server);
    assert!(!src.preview_budget(req.clone()).await.unwrap().applied);
    assert!(src.apply_budget(req).await.unwrap().applied);
    assert!(src.set_sample_size(0).await.unwrap().lane_off);
    src.set_stage_model("group_review", "claude-opus-5-5")
        .await
        .unwrap();
}

#[tokio::test]
async fn a_step_models_refusal_arrives_with_a_200_and_is_shown_as_the_servers_message() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/step-models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            serde_json::json!({ "ok": false, "message": "model must not be empty" }),
        ))
        .mount(&server)
        .await;
    let err = http(&server)
        .set_stage_model("audit", " ")
        .await
        .unwrap_err();
    assert_eq!(err.message, "model must not be empty");
    // A reply with neither says so in words rather than passing as saved.
    assert_eq!(
        step_models_outcome(&serde_json::json!({}))
            .unwrap_err()
            .message,
        "The model was not saved."
    );
    assert!(step_models_outcome(&serde_json::json!({ "ok": true })).is_ok());
}

#[tokio::test]
async fn the_recording_writes_log_the_settings_writes_in_order() {
    let writes = RecordingWrites::default();
    let req = camerata_api_types::review_view::EscalationBudgetReq {
        rate_per_kloc: 2.0,
        floor: 20,
        over_budget_reasons: Vec::new(),
    };
    writes.preview_budget(req.clone()).await.unwrap();
    writes.apply_budget(req.clone()).await.unwrap();
    writes.set_sample_size(5).await.unwrap();
    writes.set_stage_model("fix", "m").await.unwrap();
    assert_eq!(
        *writes.log.borrow(),
        [
            Written::PreviewBudget(req.clone()),
            Written::ApplyBudget(req),
            Written::SampleSize(5),
            Written::StageModel("fix".to_string(), "m".to_string()),
        ]
    );
    *writes.refuse.borrow_mut() = Some("read only".to_string());
    assert!(writes.set_sample_size(1).await.is_err());
    assert_eq!(
        writes.log.borrow().len(),
        4,
        "a refused write is not logged"
    );
}

#[tokio::test]
async fn an_undo_posts_a_revoke_and_an_edit_posts_to_the_edits_route() {
    let server = MockServer::start().await;
    let revoke = RevokeResp {
        decided_since: Vec::new(),
        revoked: vec!["dec-000007".to_string()],
        revoked_at: "2026-11-04T09:00:05Z".to_string(),
    };
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/decisions/dec-000007/revoke"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&revoke))
        .expect(1)
        .mount(&server)
        .await;
    let req = NewEditReq {
        key: "rule:SEC-1".to_string(),
        field: EditField::Summary,
        new: "x".to_string(),
        reason: "r".to_string(),
        by: String::new(),
        run_id: String::new(),
    };
    let writes = RecordingWrites::default();
    let recorded = writes.post_edit(req.clone()).await.unwrap();
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/edits"))
        .and(body_json(&req))
        .respond_with(ResponseTemplate::new(200).set_body_json(&recorded))
        .expect(1)
        .mount(&server)
        .await;
    let src = http(&server);
    assert_eq!(src.revoke_decision("dec-000007").await.unwrap(), revoke);
    assert_eq!(src.post_edit(req).await.unwrap(), recorded);
}

#[tokio::test]
async fn the_recording_writes_keep_what_they_were_asked_and_can_refuse() {
    let writes = RecordingWrites::default();
    let req = NewEditReq {
        key: "n".to_string(),
        field: EditField::Summary,
        new: "x".to_string(),
        reason: "r".to_string(),
        by: String::new(),
        run_id: String::new(),
    };
    writes.post_edit(req.clone()).await.unwrap();
    writes.revoke_decision("dec-1").await.unwrap();
    assert_eq!(
        *writes.log.borrow(),
        vec![
            Written::Edit(req.clone()),
            Written::Revoke("dec-1".to_string())
        ]
    );
    *writes.refuse.borrow_mut() = Some("read only".to_string());
    assert_eq!(
        writes.post_edit(req).await.unwrap_err().message,
        "read only"
    );
}

#[test]
fn the_api_handle_compares_by_the_source_it_shares() {
    let a = ReviewApi::http("http://x", "p".to_string());
    let b = a.clone();
    let c = ReviewApi::http("http://x", "p".to_string());
    assert!(a == b);
    assert!(a != c);
}

#[test]
fn a_refusal_is_read_whatever_route_wrote_it() {
    use camerata_api_types::decisions::DecisionError;
    use camerata_api_types::edits::EditError;
    let d = serde_json::to_vec(&DecisionError {
        ok: false,
        code: "reason_required".to_string(),
        message: "a decision on a group needs a reason, unless it confirms the group".to_string(),
        rows: Vec::new(),
    })
    .unwrap();
    assert_eq!(
        refusal_message(422, &d),
        "a decision on a group needs a reason, unless it confirms the group"
    );
    let e = serde_json::to_vec(&EditError {
        ok: false,
        code: "no_change".to_string(),
        message: "the new value is the one the field already has".to_string(),
    })
    .unwrap();
    assert_eq!(
        refusal_message(422, &e),
        "the new value is the one the field already has"
    );
}

/// #798: the refusal of a decision whose row's stale decision changed comes back in the shared
/// words, which the lanes know and read the row again on.
#[test]
fn a_decision_refused_because_the_stale_decision_changed_says_the_shared_words() {
    use camerata_api_types::decisions::{
        DecisionError, REPLACES_CHANGED_CODE, REPLACES_CHANGED_MESSAGE,
    };
    let body = serde_json::to_vec(&DecisionError {
        ok: false,
        code: REPLACES_CHANGED_CODE.to_string(),
        message: "an older server's own wording".to_string(),
        rows: Vec::new(),
    })
    .unwrap();
    let said = refusal_message(409, &body);
    assert_eq!(said, REPLACES_CHANGED_MESSAGE);
    assert!(camerata_ui_core::edits::replaces::read_again_after(&said));
}

#[test]
fn a_decision_refused_because_its_fix_was_split_says_so_in_plain_words() {
    use camerata_api_types::decisions::DecisionError;
    let body = serde_json::to_vec(&DecisionError {
        ok: false,
        code: "fix_was_split".to_string(),
        message: "the server's own wording".to_string(),
        rows: Vec::new(),
    })
    .unwrap();
    assert_eq!(
        refusal_message(422, &body),
        "This Fix was split per repository. Reload to decide each repository's Fix."
    );
}

/// Counts the sites reads a host makes.
struct Counting {
    inner: FixtureReviewSource,
    pages: Cell<usize>,
}

impl ReviewSource for Counting {
    fn shell(&self) -> SourceFuture<'_, ReviewShellView> {
        self.inner.shell()
    }
    fn tree(&self) -> SourceFuture<'_, TreeView> {
        self.inner.tree()
    }
    fn sites_page<'a>(
        &'a self,
        node: &'a str,
        cursor: Option<&'a str>,
        limit: usize,
    ) -> SourceFuture<'a, SitesPage> {
        self.pages.set(self.pages.get() + 1);
        self.inner.sites_page(node, cursor, limit)
    }
    fn queue(&self, a: bool, b: usize, c: usize) -> SourceFuture<'_, QueueView> {
        self.inner.queue(a, b, c)
    }
    fn engine_check(&self) -> SourceFuture<'_, EngineCheckLane> {
        self.inner.engine_check()
    }
    fn export_gate(&self) -> SourceFuture<'_, ExportGateView> {
        self.inner.export_gate()
    }
    fn settings(&self) -> SourceFuture<'_, ReviewSettingsView> {
        self.inner.settings()
    }
}

#[tokio::test]
async fn tree_never_requests_more_than_one_sites_page_per_open() {
    // Driven the way the host drives it: the state says what to read, the source is asked once.
    let source = Counting {
        inner: FixtureReviewSource::scale_30k(),
        pages: Cell::new(0),
    };
    let tree = source.tree().await.unwrap();
    let index = TreeIndex::new(&tree);
    let big = tree
        .nodes
        .iter()
        .filter(|n| {
            n.counts.sites > SITES_PAGE_SIZE
                && n.level == camerata_api_types::review_view::TreeLevel::Subgroup
        })
        .max_by_key(|n| n.counts.sites)
        .expect("a rule group of more than one page")
        .id
        .clone();
    let mut state = TreeState::default();
    let requests = state.open_path(&index, &big);
    assert_eq!(requests.len(), 1);
    for req in &requests {
        let page = fetch_page(&source, req).await.unwrap();
        state.apply_page(&page);
    }
    assert_eq!(source.pages.get(), 1, "one page for one open");
    // Opening, closing and opening again reads nothing more.
    assert!(state.open_node(&index, &big).is_empty());
    state.close_node(&index, &big);
    assert!(state.open_node(&index, &big).is_empty());
    assert_eq!(source.pages.get(), 1);
    // "Show next 500" is one more page, once.
    let more = state.request_more(&big).unwrap();
    assert!(state.request_more(&big).is_none());
    let page = fetch_page(&source, &more).await.unwrap();
    state.apply_page(&page);
    assert_eq!(source.pages.get(), 2);
    let total = tree
        .nodes
        .iter()
        .find(|n| n.id == big)
        .unwrap()
        .counts
        .sites;
    assert_eq!(
        state.loaded[&big].rows.len(),
        (2 * SITES_PAGE_SIZE).min(total),
        "two pages are loaded and nothing more"
    );
}

#[tokio::test]
async fn a_batch_plan_reads_every_page_of_the_node_but_holds_none_of_it() {
    let ds = dataset_30k();
    let node = ds
        .tree
        .nodes
        .iter()
        .filter(|n| n.level == camerata_api_types::review_view::TreeLevel::Category)
        .max_by_key(|n| n.counts.sites)
        .unwrap();
    let total = node.counts.sites;
    let source = Counting {
        inner: FixtureReviewSource::scale_30k(),
        pages: Cell::new(0),
    };
    let mut seen = Vec::new();
    let rows = read_all_sites(&source, &node.id, |read, of| seen.push((read, of)))
        .await
        .unwrap();
    assert_eq!(rows.len(), total, "every site of the node");
    assert_eq!(source.pages.get(), total.div_ceil(SITES_PAGE_SIZE));
    assert_eq!(seen.len(), source.pages.get(), "told after each page");
    assert_eq!(seen.last(), Some(&(total, total)));
}

#[tokio::test]
async fn a_read_that_fails_part_way_fails_the_plan() {
    let source = FixtureReviewSource::failing("the server is down");
    let err = read_all_sites(&source, "cat:authorization", |_, _| {})
        .await
        .unwrap_err();
    assert_eq!(err.message, "the server is down");
}

// ── The site detail's writes (spec section 8) ─────────────────────────────────────────────

fn an_edit(id: &str) -> Edit {
    Edit {
        id: id.to_string(),
        key: "k".to_string(),
        field: EditField::Headline,
        old: "Old".to_string(),
        new: "New".to_string(),
        reason: "r".to_string(),
        by: "zach".to_string(),
        at: "2026-11-04T09:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        fingerprint_at_edit: "f".to_string(),
        stale: false,
        discarded_at: None,
        reapplied_from: None,
        group: None,
        group_node: None,
    }
}

#[tokio::test]
async fn a_discard_and_a_reapply_post_to_the_edit_s_own_routes() {
    use camerata_api_types::edits::EditDiscarded;
    let server = MockServer::start().await;
    let mut gone = an_edit("edit-000001");
    gone.discarded_at = Some("2026-11-04T09:00:05Z".to_string());
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/edits/edit-000001/discard"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(EditDiscarded { edit: gone.clone() }),
        )
        .expect(1)
        .mount(&server)
        .await;
    let mut again = an_edit("edit-000002");
    again.reapplied_from = Some("edit-000001".to_string());
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/edits/edit-000001/reapply"))
        .respond_with(ResponseTemplate::new(200).set_body_json(EditRecorded {
            edit: again.clone(),
        }))
        .expect(1)
        .mount(&server)
        .await;
    let src = http(&server);
    assert_eq!(src.discard_edit("edit-000001").await.unwrap().edit, gone);
    assert_eq!(src.reapply_edit("edit-000001").await.unwrap().edit, again);
}

#[tokio::test]
async fn an_added_finding_posts_the_form_and_a_refusal_comes_back_in_the_servers_words() {
    use camerata_api_types::edits::{AddFindingReq, FindingAdded};
    let server = MockServer::start().await;
    let req = AddFindingReq {
        repo: "acme/app".to_string(),
        path: "web/env.ts".to_string(),
        line: 3,
        rule_id: "SEC-KEY-2".to_string(),
        severity: "high".to_string(),
        snippet: "const k = import.meta.env.VITE_KEY;".to_string(),
        headline: "Key in a public variable".to_string(),
        detail: "It ships to the browser.".to_string(),
        fix: String::new(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        category: None,
        reason: "missed".to_string(),
        by: String::new(),
    };
    let held = FindingAdded {
        key: "k".to_string(),
        evidence_verified: false,
        evidence_note: "The quoted code was not found near line 3.".to_string(),
    };
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/added-findings"))
        .and(body_json(&req))
        .respond_with(ResponseTemplate::new(200).set_body_json(&held))
        .expect(1)
        .mount(&server)
        .await;
    assert_eq!(http(&server).add_finding(req.clone()).await.unwrap(), held);

    // An incomplete form is a 422 with the store's own words.
    let refused = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/added-findings"))
        .respond_with(ResponseTemplate::new(422).set_body_json(
            camerata_api_types::edits::EditError {
                ok: false,
                code: "added_finding_incomplete".to_string(),
                message: "a finding the reviewer adds needs a rule id".to_string(),
            },
        ))
        .mount(&refused)
        .await;
    let err = http(&refused).add_finding(req).await.unwrap_err();
    assert_eq!(err.message, "a finding the reviewer adds needs a rule id");
}

#[tokio::test]
async fn the_client_acknowledgement_posts_who_and_the_note_on_the_decision() {
    use camerata_api_types::decisions::ClientAck;
    use camerata_api_types::edits::{ClientAckRecorded, ClientAckReq};
    let server = MockServer::start().await;
    let ack = ClientAckReq {
        by: "cto@acme.test".to_string(),
        note: "signed off".to_string(),
    };
    let dec = FixtureReviewSource::base()
        .recorded
        .post_decision(NewDecisionReq {
            seen_decision: None,
            seen_members: None,
            replaces: None,
            ruling_scope: None,
            scope: Scope::Site,
            key: "k".to_string(),
            state: DecisionState::Ignored,
            reason: "behind the proxy".to_string(),
            decided_by: String::new(),
            needed_me: None,
            sample_verdict: None,
            except: Vec::new(),
            run_id: String::new(),
            decided_at: String::new(),
        })
        .await
        .unwrap()
        .decision;
    let mut acked = dec.clone();
    acked.confirmed_by_client = Some(ClientAck {
        by: ack.by.clone(),
        at: "2026-11-05T10:00:00Z".to_string(),
        note: ack.note.clone(),
    });
    let body = ClientAckRecorded {
        decision: acked,
        also_acknowledged: 0,
    };
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/decisions/dec-000001/client-ack"))
        .and(body_json(&ack))
        .respond_with(ResponseTemplate::new(200).set_body_json(&body))
        .expect(1)
        .mount(&server)
        .await;
    let got = http(&server).client_ack("dec-000001", ack).await.unwrap();
    assert_eq!(got, body);
}

#[tokio::test]
async fn the_source_window_is_read_from_finding_context_for_this_project() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/finding-context"))
        .and(query_param("repo", "acme/app"))
        .and(query_param("path", "web/env.ts"))
        .and(query_param("line", "3"))
        .and(query_param("project", "p1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "ok", "lines": ["a", "b", "c"], "start_line": 2, "end_line": 4,
            "violation_line": 3, "kind": "function", "language": "ts", "matches_snippet": true
        })))
        .expect(1)
        .mount(&server)
        .await;
    let got = http(&server)
        .source_window("acme/app", "web/env.ts", 3)
        .await
        .unwrap();
    assert_eq!(got.start_line, 2);
    assert_eq!(got.lines, ["a", "b", "c"]);

    // The server's one-line reason is what the form shows when the code cannot be read.
    let gone = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/finding-context"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "file_missing", "reason": "file not found, changed since scan?"
        })))
        .mount(&gone)
        .await;
    let err = http(&gone)
        .source_window("acme/app", "web/env.ts", 3)
        .await
        .unwrap_err();
    assert_eq!(err.message, "file not found, changed since scan?");
}

#[tokio::test]
async fn the_recording_writes_keep_the_detail_s_writes_in_order_and_can_refuse() {
    use camerata_api_types::edits::{AddFindingReq, ClientAckReq};
    let writes = RecordingWrites::default();
    let add = AddFindingReq {
        repo: "r".to_string(),
        path: "p".to_string(),
        line: 1,
        rule_id: "X".to_string(),
        severity: "low".to_string(),
        snippet: "s".to_string(),
        headline: "h".to_string(),
        detail: "d".to_string(),
        fix: String::new(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        category: None,
        reason: "why".to_string(),
        by: String::new(),
    };
    let ack = ClientAckReq {
        by: "c".to_string(),
        note: String::new(),
    };
    writes.discard_edit("edit-000001").await.unwrap();
    writes.reapply_edit("edit-000002").await.unwrap();
    let added = writes.add_finding(add.clone()).await.unwrap();
    assert!(added.evidence_verified);
    writes.client_ack("dec-000009", ack.clone()).await.unwrap();
    assert_eq!(
        *writes.log.borrow(),
        vec![
            Written::DiscardEdit("edit-000001".to_string()),
            Written::ReapplyEdit("edit-000002".to_string()),
            Written::AddFinding(add.clone()),
            Written::ClientAck("dec-000009".to_string(), ack.clone()),
        ]
    );
    *writes.refuse.borrow_mut() = Some("read only".to_string());
    assert_eq!(
        writes.add_finding(add).await.unwrap_err().message,
        "read only"
    );
    assert_eq!(
        writes.client_ack("d", ack).await.unwrap_err().message,
        "read only"
    );
    assert_eq!(
        writes.log.borrow().len(),
        4,
        "a refused write is not logged"
    );
}

#[tokio::test]
async fn a_write_side_that_predates_the_detail_refuses_in_words() {
    struct Old;
    impl ReviewWrites for Old {
        fn post_decision(&self, _: NewDecisionReq) -> SourceFuture<'_, DecisionRecorded> {
            unreachable!()
        }
        fn revoke_decision<'a>(&'a self, _: &'a str) -> SourceFuture<'a, RevokeResp> {
            unreachable!()
        }
        fn post_edit(&self, _: NewEditReq) -> SourceFuture<'_, EditRecorded> {
            unreachable!()
        }
        fn preview_budget(
            &self,
            _: camerata_api_types::review_view::EscalationBudgetReq,
        ) -> SourceFuture<'_, camerata_api_types::review_view::EscalationBudgetOutcome> {
            unreachable!()
        }
        fn apply_budget(
            &self,
            _: camerata_api_types::review_view::EscalationBudgetReq,
        ) -> SourceFuture<'_, camerata_api_types::review_view::EscalationBudgetOutcome> {
            unreachable!()
        }
        fn set_sample_size(
            &self,
            _: usize,
        ) -> SourceFuture<'_, camerata_api_types::review_view::SampleSizeResp> {
            unreachable!()
        }
        fn set_stage_model<'a>(&'a self, _: &'a str, _: &'a str) -> SourceFuture<'a, ()> {
            unreachable!()
        }
        fn post_engine_verdict<'a>(
            &'a self,
            _: &'a str,
            _: EngineCheckVerdictReq,
        ) -> SourceFuture<'a, camerata_api_types::review_view::EngineCheckVerdict> {
            unreachable!()
        }
        fn set_needed_me<'a>(
            &'a self,
            _: &'a str,
            _: bool,
        ) -> SourceFuture<'a, camerata_api_types::decisions::Decision> {
            unreachable!()
        }
    }
    let err = Old.discard_edit("e").await.unwrap_err();
    assert!(
        err.message.contains("cannot do discarding an edit"),
        "{err}"
    );
}

#[tokio::test]
async fn the_fixture_source_serves_a_window_and_answers_the_detail_writes() {
    let fixture = FixtureReviewSource::base();
    let row = dataset_base().rows[0].clone();
    let window = fixture
        .source_window(&row.repo, &row.path, row.line)
        .await
        .unwrap();
    let at = row.line - window.start_line;
    assert_eq!(
        window.lines[at].trim(),
        row.snippet.lines().next().unwrap_or_default().trim(),
        "the line asked about is the site's own snippet"
    );
    fixture.discard_edit("edit-000001").await.unwrap();
    assert!(fixture.calls().contains(&"discard_edit".to_string()));
}

// ── The queue's and the Engine Check lane's writes (WO11a) ─────────────────────────────────

#[tokio::test]
async fn a_verdict_posts_to_the_engine_check_route_with_the_key_as_one_encoded_segment() {
    use camerata_api_types::review_view::{CorrectionRef, EngineCheckError, EngineCheckVerdict};

    let server = MockServer::start().await;
    // A real key: repo, path, fingerprint and ordinal split by NUL, with slashes in it.
    let key = "acme/app\0src/a.rs\0f1\x001";
    let encoded = camerata_ui_core::engine_check::path_segment(key);
    let req = EngineCheckVerdictReq {
        right: false,
        wrong: Some(EngineCheckError::WrongSeverity),
        correction: Some(CorrectionRef::Edit("edit-000003".to_string())),
        by: String::new(),
    };
    let stored = EngineCheckVerdict {
        key: key.to_string(),
        run_id: "insp-1".to_string(),
        right: false,
        wrong: Some(EngineCheckError::WrongSeverity),
        correction: Some(CorrectionRef::Edit("edit-000003".to_string())),
        by: "reviewer".to_string(),
        at: "2026-11-04T09:00:00Z".to_string(),
        carried_from: None,
    };
    Mock::given(method("POST"))
        .and(path(format!(
            "/api/projects/p1/review/engine-check/{encoded}"
        )))
        .and(body_json(serde_json::json!({
            "right": false,
            "wrong": "wrong_severity",
            "correction": {"edit": "edit-000003"},
            "by": "",
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(&stored))
        .expect(1)
        .mount(&server)
        .await;
    let got = http(&server).post_engine_verdict(key, req).await.unwrap();
    assert_eq!(got, stored);
}

#[tokio::test]
async fn needed_me_posts_the_flag_to_the_decisions_needed_me_route() {
    let server = MockServer::start().await;
    let decision = RecordingWrites::default()
        .set_needed_me("dec-000009", true)
        .await
        .unwrap();
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/decisions/dec-000009/needed-me"))
        .and(body_json(serde_json::json!({"needed_me": true})))
        .respond_with(ResponseTemplate::new(200).set_body_json(&decision))
        .expect(1)
        .mount(&server)
        .await;
    let got = http(&server)
        .set_needed_me("dec-000009", true)
        .await
        .unwrap();
    assert_eq!(got.needed_me, Some(true));
    assert_eq!(got.id, "dec-000009");
}

#[tokio::test]
async fn the_recording_writes_log_a_verdict_and_a_needed_me_and_refuse_when_told_to() {
    let writes = RecordingWrites::default();
    let verdict = writes
        .post_engine_verdict(
            "k1",
            crate::review_io::EngineCheckVerdictReq {
                right: true,
                wrong: None,
                correction: None,
                by: String::new(),
            },
        )
        .await
        .unwrap();
    assert!(verdict.right && verdict.key == "k1" && verdict.carried_from.is_none());
    writes.set_needed_me("dec-1", false).await.unwrap();
    {
        let log = writes.log.borrow();
        assert!(matches!(&log[0], Written::EngineVerdict(k, r) if k == "k1" && r.right));
        assert_eq!(log[1], Written::NeededMe("dec-1".to_string(), false));
    }
    *writes.refuse.borrow_mut() = Some("The server said no.".to_string());
    let err = writes.set_needed_me("dec-1", true).await.unwrap_err();
    assert_eq!(err.message, "The server said no.");
    assert_eq!(writes.log.borrow().len(), 2, "a refusal writes nothing");
}

// ── #790: an inspection opened by its id ─────────────────────────────────────────────────

#[tokio::test]
async fn an_opened_inspection_rides_on_every_read_and_every_write() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review/tree"))
        .and(query_param("inspection", "insp-early"))
        .respond_with(ResponseTemplate::new(200).set_body_json(dataset_base().tree))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/decisions"))
        .and(query_param("inspection", "insp-early"))
        .respond_with(ResponseTemplate::new(409).set_body_json(ReviewViewError {
            ok: false,
            code: "read_only".to_string(),
            message: "This is an earlier inspection. It is read only.".to_string(),
        }))
        .expect(1)
        .mount(&server)
        .await;
    let src = http(&server).for_inspection(Some("insp-early"));
    assert!(src.tree().await.is_ok());
    let refused = src
        .post_decision(NewDecisionReq {
            seen_decision: None,
            seen_members: None,
            scope: Scope::Site,
            key: "k1".to_string(),
            state: DecisionState::Confirmed,
            reason: String::new(),
            decided_by: String::new(),
            needed_me: None,
            sample_verdict: None,
            except: Vec::new(),
            run_id: String::new(),
            decided_at: String::new(),
            ruling_scope: None,
            replaces: None,
        })
        .await
        .unwrap_err();
    assert_eq!(
        refused.message,
        "This is an earlier inspection. It is read only."
    );
}

#[tokio::test]
async fn the_latest_sends_no_inspection_id() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review/tree"))
        .and(wiremock::matchers::query_param_is_missing("inspection"))
        .respond_with(ResponseTemplate::new(200).set_body_json(dataset_base().tree))
        .expect(1)
        .mount(&server)
        .await;
    assert!(http(&server).for_inspection(None).tree().await.is_ok());
}

/// Every write of the review names the data folder of the window, whoever answers now.
#[tokio::test]
async fn a_review_write_names_the_folder_the_window_was_opened_on() {
    let header = camerata_api_types::DATA_FOLDER_HEADER;
    let own = MockServer::start().await;
    Mock::given(path("/api/health"))
        .respond_with(ResponseTemplate::new(200).insert_header(header, "ours"))
        .mount(&own)
        .await;
    let folder = AppFolder::default();
    folder.learn(&own.uri()).await.unwrap();
    let other = MockServer::start().await;
    let refusal = serde_json::json!({
        "ok": false, "code": "other_data_folder", "message": "Another data folder.",
    });
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/decisions/d1/revoke"))
        .and(wiremock::matchers::header(header, "ours"))
        .respond_with(ResponseTemplate::new(409).set_body_json(refusal))
        .expect(1)
        .mount(&other)
        .await;
    let api = ReviewApi::http_for(&other.uri(), "p1".to_string(), None, folder);
    let refused = api.writes.revoke_decision("d1").await.unwrap_err();
    assert_eq!(refused.message, "Another data folder.");
}

/// A queue with one decision that waited on the row `a` and has left it: `stored` is its record
/// when the queue stored it, `None` when it gave way to another window's.
#[derive(Default)]
struct Queue {
    project: &'static str,
    waits: bool,
    stored: Option<String>,
    kept: Cell<usize>,
}

impl WaitingDecisions for Queue {
    fn is_of(&self, project_id: &str) -> bool {
        self.project == project_id
    }
    fn keep(&self, _: &NewDecisionReq, _: bool) -> bool {
        self.kept.set(self.kept.get() + 1);
        true
    }
    fn keep_undo(&self, _: &str, _: bool) {
        self.kept.set(self.kept.get() + 1);
    }
    fn keep_apply(&self, _: &str, _: &camerata_api_types::decisions::ApplyKeptReq) {
        self.kept.set(self.kept.get() + 1);
    }
    fn in_the_way(&self, _: &NewDecisionReq) -> Option<&'static str> {
        None
    }
    fn prepare(&self, req: &mut NewDecisionReq) {
        let waiting = camerata_ui_core::decision_queue::waiting_id("a");
        if let (Some(stored), true) = (&self.stored, req.seen_decision == Some(waiting)) {
            req.seen_decision = Some(stored.clone());
        }
    }
    fn stored(&self, _: &NewDecisionReq, _: &Decision) {}
    fn applied(&self, _: &Decision) {}
    fn taken_back(&self, _: &RevokeResp) {}
    fn undo(&self, _: &str, _: bool) -> bool {
        self.waits
    }
    fn part_of_an_ask(&self, _: &str) -> Option<&'static str> {
        None
    }
    fn rows(&self) -> camerata_ui_core::tree::after_decision::Waits {
        let mut waits = camerata_ui_core::tree::after_decision::Waits::default();
        if self.waits {
            waits.rows.insert("a".to_string(), None);
        }
        waits
    }
    fn decided(&self, _: &str) -> bool {
        false
    }
    fn stored_on(&self, _: &str) -> Option<String> {
        self.stored.clone()
    }
    fn busy(&self) -> bool {
        false
    }
    fn read_soon(&self) {}
}

fn over(server: &MockServer, queue: Queue) -> (HttpReviewSource, Rc<Queue>) {
    let queue = Rc::new(queue);
    (http(server).keeping(Some(queue.clone())), queue)
}

/// The row `a` as a screen shows it with no decision.
fn on_a() -> camerata_api_types::decisions::SeenMember {
    camerata_api_types::decisions::SeenMember::undecided("a", false)
}

/// The decision of the row `a`, pressed on a row that shows the one that waited.
fn pressed_on_the_waiting_one() -> NewDecisionReq {
    let state = DecisionState::Confirmed;
    let mut req =
        camerata_ui_core::tree::batch::site_decision_request(&on_a(), state, "", "insp-1");
    req.seen_decision = Some(camerata_ui_core::decision_queue::waiting_id("a"));
    req
}

/// 1805: every way to decide says when it was decided, so a decision whose answer was lost is found
/// in the store and is not sent a second time.
#[tokio::test]
async fn every_decision_is_sent_with_the_moment_it_was_made() {
    let server = MockServer::start().await;
    let state = DecisionState::Confirmed;
    let on_a_row = camerata_ui_core::tree::batch::site_decision_request(&on_a(), state, "", "i");
    let on_a_group = NewDecisionReq {
        key: String::new(),
        scope: Scope::Node("sub:X/1".to_string()),
        ..on_a_row.clone()
    };
    for req in [on_a_row, on_a_group] {
        assert_eq!(req.decided_at, "");
        let _ = http(&server).post_decision(req).await;
    }
    let sent = server.received_requests().await.unwrap();
    let sent = sent.iter().filter(|r| r.url.path().ends_with("/decisions"));
    let moments: Vec<_> = sent
        .map(|r| r.body_json::<serde_json::Value>().unwrap()["decided_at"].clone())
        .collect();
    assert_eq!(moments.len(), 2);
    assert!(
        moments
            .iter()
            .all(|at| at.as_str().is_some_and(|at| at.ends_with('Z'))),
        "{moments:?}"
    );
}

/// Second look at PR 1846. The waiting decision gave way to one of another window, and the row on
/// the screen does not show that yet. A press on it, or its Undo, went to the other window's
/// decision, which nobody had seen here. Neither is sent.
#[tokio::test]
async fn a_press_on_a_decision_that_gave_way_never_reaches_the_newer_one() {
    let server = MockServer::start().await;
    let gone = Queue {
        project: "p1",
        ..Queue::default()
    };
    let (source, queue) = over(&server, gone);
    let changed = camerata_api_types::decisions::DECISION_CHANGED_MESSAGE;
    let press = source.post_decision(pressed_on_the_waiting_one()).await;
    assert_eq!(press.unwrap_err().message, changed);
    let id = camerata_ui_core::decision_queue::waiting_id("a");
    let undo = source.revoke_decision(&id).await;
    assert_eq!(undo.unwrap_err().message, changed);
    assert!(server.received_requests().await.unwrap().is_empty());
    assert_eq!(queue.kept.get(), 0);
}

/// The queue stored it itself: the press and the Undo are about that record.
#[tokio::test]
async fn a_press_on_a_decision_the_queue_has_stored_is_about_its_record() {
    let server = MockServer::start().await;
    let (source, _) = over(
        &server,
        Queue {
            project: "p1",
            stored: Some("dec-7".to_string()),
            ..Queue::default()
        },
    );
    let _ = source.post_decision(pressed_on_the_waiting_one()).await;
    let id = camerata_ui_core::decision_queue::waiting_id("a");
    let _ = source.revoke_decision(&id).await;
    let asked = server.received_requests().await.unwrap();
    let asked: Vec<_> = asked
        .iter()
        .filter(|r| r.url.path().contains("/decisions"))
        .collect();
    let body: serde_json::Value = serde_json::from_slice(&asked[0].body).unwrap();
    assert_eq!(body["seen_decision"], "dec-7");
    assert_eq!(
        asked[1].url.path(),
        "/api/projects/p1/decisions/dec-7/revoke"
    );
}

/// The queue is of another project than the table: nothing of the table waits there, and nothing
/// that waits there is on the table.
#[tokio::test]
async fn a_queue_of_another_project_takes_nothing_and_shows_nothing() {
    let nowhere = HttpReviewSource::new("http://127.0.0.1:9", "p1".to_string());
    let queue = Rc::new(Queue {
        project: "p2",
        waits: true,
        ..Queue::default()
    });
    let source = nowhere.keeping(Some(queue.clone()));
    let state = DecisionState::Confirmed;
    let req = camerata_ui_core::tree::batch::site_decision_request(&on_a(), state, "", "insp-1");
    assert!(source.post_decision(req).await.unwrap_err().unanswered);
    assert!(source.revoke_decision("dec-1").await.is_err());
    assert_eq!(queue.kept.get(), 0);
    let mut row = dataset_base().rows[0].clone();
    row.site_key = "a".to_string();
    let before = row.clone();
    source.with_waiting([&mut row]);
    assert_eq!(row, before);
}

/// A server that could not store something and says why has answered: nothing is unknown.
#[tokio::test]
async fn a_failure_with_a_reason_is_not_an_unknown_outcome() {
    let server = MockServer::start().await;
    for (body, unknown) in [
        (serde_json::json!({ "message": "The disk is full." }), false),
        (serde_json::json!({ "message": " " }), true),
        (serde_json::Value::Null, true),
    ] {
        server.reset().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(503).set_body_json(&body))
            .mount(&server)
            .await;
        let failed = http(&server)
            .apply_to_kept("dec-1", Vec::new())
            .await
            .unwrap_err();
        assert!(
            failed.unanswered,
            "{body}: a row's decision waits all the same"
        );
        assert_eq!(failed.outcome_unknown(), unknown, "{body}");
        assert_eq!(failed.message.contains("The disk is full."), !unknown);
    }
}
