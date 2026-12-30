//! One HTTP test per route of [`INSPECTION_ROUTES`] (#790): an unknown id is refused with one
//! sentence and changes nothing; an earlier inspection is served to a read and refused to a write,
//! and nothing is written either way; the latest's own id is the same as no id.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_api_types::checks::wire::{AnswerCheckReq, ChecksReq, NewCheckReq, UseCheckAgainReq};
use camerata_api_types::decisions::{
    DecisionState, NeededMeReq, NewDecisionReq, PostStandardReq, Scope, StandardChoice,
};
use camerata_api_types::edits::{
    AddFindingReq, ClientAckReq, DiscardReq, EditField, GroupSeverityReq, MergeReq, NewEditReq,
    ReapplyReq, SeveritySeen, SplitReq,
};
use camerata_api_types::review::EscalationReason;
use camerata_api_types::review_view::{
    ClientTextChoice, ClientTextsReq, EngineCheckVerdictReq, EscalationBudgetReq, SampleSizeReq,
};
use camerata_worktracker::InMemoryStoryStore;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use super::{unknown_inspection, Access, InspectionRoute, INSPECTION_ROUTES, NOT_KEPT, READ_ONLY};
use crate::inspections::{InspectionEntry, InspectionKind};
use crate::onboard::{Finding, ScanReport};
use crate::{router, AppState};

const REPO: &str = "acme/app";
const UNKNOWN: &str = "insp-acme-unknown";

fn row(rule_id: &str, path: &str, line: usize, snippet: &str) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule_id.to_string(),
        severity: "high".to_string(),
        snippet: snippet.to_string(),
        detail: format!("{rule_id} at {path}"),
        ..Finding::default()
    }
}

/// `finding` as the AI pass proposes it (an AI-tier row, which the triage log counts).
fn proposed(finding: Finding) -> Finding {
    Finding {
        confidence: Some("high".to_string()),
        ..finding
    }
}

/// `s` percent-encoded for a path segment or a query value (a site key holds NUL bytes).
pub(super) fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// A finished inspection of one row, started at `started`.
pub(super) fn inspection(pid: &str, finding: Finding, started: &str) -> InspectionEntry {
    let mut report = ScanReport::gated(&[REPO.to_string()]);
    report.gated = false;
    report.findings = vec![finding];
    report.provenance.started_at = started.to_string();
    report.provenance.finished_at = started.to_string();
    report.attach_tree();
    InspectionEntry::from_report(pid, report, InspectionKind::Full)
}

/// A project with an earlier inspection (one SQL concatenation row) and the latest (one command
/// injection row), a site decision and an edit on the latest row, made the way the review screen
/// makes them.
pub(super) struct Fixture {
    pub state: AppState,
    pub app: axum::Router,
    pub pid: String,
    pub earlier: InspectionEntry,
    pub latest: InspectionEntry,
    pub decision_id: String,
    pub edit_id: String,
}

impl Fixture {
    pub async fn new() -> Self {
        let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
        let pid = state
            .projects
            .create("Acme", vec![REPO.to_string()])
            .unwrap()
            .id;
        // Both inspections kept the rules they ran with, as a real run does, so their exports
        // are not refused for want of them (#560).
        let (digest, bytes) = crate::run_store::rule_snapshot::encode(
            crate::export_rules::test_support::bundled_rules(),
        );
        state
            .inspections
            .keep_rule_snapshot(&digest, &bytes)
            .unwrap();
        let kept = |mut entry: InspectionEntry| {
            entry.rule_digest = Some(digest.clone());
            entry
        };
        let earlier = state
            .inspections
            .append(kept(inspection(
                &pid,
                proposed(row(
                    "SEC-NO-RAW-SQL-CONCAT-1",
                    "src/a.rs",
                    10,
                    "let a = secret_a();",
                )),
                "2026-11-01T10:00:00Z",
            )))
            .unwrap();
        let latest = state
            .inspections
            .append(kept(inspection(
                &pid,
                proposed(row(
                    "SEC-NO-COMMAND-INJECTION-1",
                    "src/b.rs",
                    20,
                    "let b = secret_b();",
                )),
                "2026-11-08T10:00:00Z",
            )))
            .unwrap();
        let app = router(state.clone());
        let mut fx = Self {
            state,
            app,
            pid,
            earlier,
            latest,
            decision_id: String::new(),
            edit_id: String::new(),
        };
        let (status, body) = fx
            .send(
                "POST",
                &format!("/api/projects/{}/decisions", fx.pid),
                Some(json!({
                    "scope": "site", "key": fx.latest_key(), "state": "ignored",
                    "reason": "accepted for now", "decided_by": "reviewer"
                })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        fx.decision_id = body["decision"]["id"].as_str().unwrap().to_string();
        let (status, body) = fx
            .send(
                "POST",
                &format!("/api/projects/{}/edits", fx.pid),
                Some(json!({
                    "key": fx.latest_key(), "field": "headline", "new": "A clearer headline",
                    "reason": "plainer words", "by": "reviewer"
                })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        fx.edit_id = body["edit"]["id"].as_str().unwrap().to_string();
        fx
    }

    pub fn earlier_key(&self) -> String {
        self.earlier.report.findings[0].site_key.clone()
    }

    pub fn latest_key(&self) -> String {
        self.latest.report.findings[0].site_key.clone()
    }

    /// Everything a route could write: the decisions, edits, additions, rulings, Engine Check
    /// verdicts and draws, the review settings and the inspections themselves (packages included).
    pub fn snapshot(&self) -> Value {
        let s = &self.state;
        let pid = &self.pid;
        json!({
            "decisions": s.decisions.list(pid),
            "standards": s.decisions.standards(pid),
            "edits": s.edits.list(pid),
            "added": s.edits.added(pid),
            "client_texts": s.edits.client_texts(pid),
            "verdicts": s.engine_check.list(pid),
            "second_look_earlier": s.engine_check.second_look(pid, &self.earlier.id),
            "second_look_latest": s.engine_check.second_look(pid, &self.latest.id),
            "review_settings": s.projects.get(pid).unwrap().review,
            "inspections": s.inspections.list(pid),
        })
    }

    /// Send one request; the body as JSON (`Null` when it is not JSON) and as text.
    pub async fn send_raw(
        &self,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value, String) {
        let mut builder = Request::builder().method(method).uri(uri);
        let body = match body {
            Some(v) => {
                builder = builder.header("content-type", "application/json");
                Body::from(v.to_string())
            }
            None => Body::empty(),
        };
        let resp = self
            .app
            .clone()
            .oneshot(builder.body(body).unwrap())
            .await
            .unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let text = String::from_utf8_lossy(&bytes).to_string();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            text,
        )
    }

    pub async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let (status, json, _) = self.send_raw(method, uri, body).await;
        (status, json)
    }

    /// The request a route is called with: its path filled in, the query it needs, and a body
    /// that the route would act on.
    fn request(
        &self,
        route: &InspectionRoute,
        inspection: Option<&str>,
    ) -> (String, Option<Value>) {
        let path = route
            .path
            .replace(":id", &self.pid)
            .replace(":key", &enc(&self.latest_key()))
            .replace(":decision_id", &self.decision_id)
            .replace(":edit_id", &self.edit_id)
            .replace(":group_id", "group-none")
            .replace(":ruling_id", "std-none");
        let mut query: Vec<String> = match route.path {
            "/api/projects/:id/review/sites" => {
                vec!["node=rule%3ASEC-NO-RAW-SQL-CONCAT-1".to_string()]
            }
            "/api/projects/:id/chat/finding" => vec![format!("key={}", enc(&self.earlier_key()))],
            _ => Vec::new(),
        };
        if let Some(id) = inspection {
            query.push(format!("inspection={id}"));
        }
        let uri = if query.is_empty() {
            path
        } else {
            format!("{path}?{}", query.join("&"))
        };
        (uri, self.body_for(route))
    }

    fn body_for(&self, route: &InspectionRoute) -> Option<Value> {
        if route.method == "GET" {
            return None;
        }
        let key = self.latest_key();
        let budget = EscalationBudgetReq {
            rate_per_kloc: 1.5,
            floor: 4,
            over_budget_reasons: vec![EscalationReason::EvidenceUnverified],
        };
        let value = match route.path {
            "/api/projects/:id/review/engine-check/:key" => json!(EngineCheckVerdictReq {
                right: true,
                wrong: None,
                correction: None,
                by: "reviewer".to_string(),
            }),
            "/api/projects/:id/escalation-budget/preview"
            | "/api/projects/:id/escalation-budget" => {
                json!(budget)
            }
            "/api/projects/:id/sample-size" => json!(SampleSizeReq {
                sample_size_per_run: 7
            }),
            "/api/projects/:id/decisions" => json!(confirmed(key)),
            "/api/projects/:id/checks" => json!(NewCheckReq {
                question: crate::checks::tests::payload_question(),
                until: None,
                decision: confirmed(key),
            }),
            "/api/projects/:id/checks/answer" => json!(AnswerCheckReq {
                checks: vec!["chk-000001".to_string()],
                answer: 0,
                said_by: "the team".to_string(),
                note: String::new(),
                by: "reviewer".to_string(),
            }),
            "/api/projects/:id/checks/undo" | "/api/projects/:id/checks/finish" => {
                json!(ChecksReq {
                    checks: vec!["chk-000001".to_string()],
                    answer: false,
                })
            }
            "/api/projects/:id/checks/use-again" => json!(UseCheckAgainReq {
                check: "chk-000001".to_string(),
                decision: confirmed(key),
            }),
            "/api/projects/:id/decisions/:decision_id/revoke" => json!({}),
            "/api/projects/:id/decisions/:decision_id/apply-to-kept" => json!({}),
            "/api/projects/:id/decisions/:decision_id/needed-me" => {
                json!(NeededMeReq { needed_me: true })
            }
            "/api/projects/:id/decisions/:decision_id/client-ack" => json!(ClientAckReq {
                by: "Example Client Ltd".to_string(),
                note: "accepted".to_string(),
            }),
            "/api/projects/:id/standards" => json!(PostStandardReq {
                seen_ruling: None,
                repo: REPO.to_string(),
                rule_id: "SEC-NO-COMMAND-INJECTION-1".to_string(),
                choice: StandardChoice::LeaveToClient,
                reason: "the client decides".to_string(),
            }),
            "/api/projects/:id/standards/:ruling_id/revoke" => return None,
            "/api/projects/:id/edits" => json!(NewEditReq {
                key,
                field: EditField::Severity,
                new: "low".to_string(),
                reason: "only reachable in tests".to_string(),
                by: "reviewer".to_string(),
                run_id: String::new(),
            }),
            "/api/projects/:id/client-texts" => json!(ClientTextsReq {
                texts: vec![ClientTextChoice {
                    shown: "It eases a compliance review.".to_string(),
                    new: Some("It eases a review.".to_string()),
                }],
                by: "reviewer".to_string(),
            }),
            "/api/projects/:id/edits/split" => json!(SplitReq {
                keys: vec![key],
                subgroup: "Reads".to_string(),
                reason: "a different cause".to_string(),
                by: "reviewer".to_string(),
            }),
            "/api/projects/:id/edits/group-severity" => json!(GroupSeverityReq {
                node: "rule:SEC-NO-COMMAND-INJECTION-1".to_string(),
                severity: "low".to_string(),
                reason: "one cause".to_string(),
                by: "reviewer".to_string(),
                run_id: String::new(),
                rows: vec![SeveritySeen {
                    key,
                    severity: self.latest.report.findings[0].severity.clone(),
                    edit: String::new(),
                }],
            }),
            "/api/projects/:id/edits/groups/:group_id/discard" => json!({}),
            "/api/projects/:id/edits/:edit_id/reapply" => json!(ReapplyReq::default()),
            "/api/projects/:id/edits/:edit_id/discard" => json!(DiscardReq::default()),
            "/api/projects/:id/added-findings" => json!(AddFindingReq {
                repo: REPO.to_string(),
                path: "src/b.rs".to_string(),
                line: 21,
                rule_id: "SEC-NO-COMMAND-INJECTION-1".to_string(),
                severity: "high".to_string(),
                snippet: "let c = secret_c();".to_string(),
                headline: "Another secret read".to_string(),
                detail: "The engine missed it.".to_string(),
                fix: String::new(),
                kind: Some(camerata_api_types::audit::FindingKind::Defect),
                category: None,
                reason: "seen in review".to_string(),
                by: "reviewer".to_string(),
            }),
            "/api/projects/:id/merge" => json!(MergeReq {
                key,
                target: self.earlier_key(),
                reason: "the same problem".to_string(),
                by: "reviewer".to_string(),
                seen_decision: None,
                replaces: None,
                decided_at: String::new(),
            }),
            "/api/projects/:id/chat/look-up" => json!({
                "key": self.earlier_key(),
                "mark": "0123456789abcdef0123456789abcdef",
                "look_ups": [{ "kind": "find", "name": "secret_a" }],
            }),
            "/api/projects/:id/audit-report" | "/api/projects/:id/product-export" => json!({}),
            other => panic!("no body written for {} {other}", route.method),
        };
        Some(value)
    }

    pub async fn call(
        &self,
        route: &InspectionRoute,
        inspection: Option<&str>,
    ) -> (StatusCode, Value, String) {
        let (uri, body) = self.request(route, inspection);
        self.send_raw(route.method, &uri, body).await
    }
}

/// An ordinary Confirmed of one row.
fn confirmed(key: String) -> NewDecisionReq {
    NewDecisionReq {
        seen_severity: None,
        seen_decision: None,
        seen_members: None,
        scope: Scope::Site,
        key,
        state: DecisionState::Confirmed,
        reason: String::new(),
        decided_by: "reviewer".to_string(),
        needed_me: None,
        sample_verdict: None,
        except: Vec::new(),
        run_id: String::new(),
        decided_at: String::new(),
        ruling_scope: None,
        replaces: None,
    }
}

/// A refusal's `code`, or blank.
fn code(body: &Value) -> &str {
    body["code"].as_str().unwrap_or_default()
}

/// What shows a read served the earlier inspection and not the latest. A route whose answer does
/// not name its inspection (the settings, the gate, the rulings, a file the gate refuses) is
/// covered by the unknown-id refusal and by writing nothing.
fn served_the_earlier(path: &str, fx: &Fixture, status: StatusCode, body: &Value, text: &str) {
    let named_run = |b: &Value| b["run_id"].as_str().unwrap_or_default().to_string();
    match path {
        "/api/projects/:id/review"
        | "/api/projects/:id/review/tree"
        | "/api/projects/:id/review/sites"
        | "/api/projects/:id/review/queue"
        | "/api/projects/:id/review/engine-check" => {
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(named_run(body), fx.earlier.id, "{body}");
        }
        "/api/projects/:id/decisions" => {
            assert_eq!(status, StatusCode::OK, "{body}");
            // The standings are the decided sites of the inspection served: the latest's decided
            // row is not one of the earlier inspection's sites.
            let standings = body["standings"].to_string();
            assert!(!standings.contains(&fx.latest_key()), "{body}");
            // The latest stays named as the latest.
            assert_eq!(body["latest_run_id"], fx.latest.id.as_str(), "{body}");
        }
        "/api/projects/:id/reviewed-report" => {
            assert_eq!(status, StatusCode::OK, "{body}");
            let keys: Vec<&str> = body["findings"]
                .as_array()
                .map(|a| a.iter().filter_map(|f| f["site_key"].as_str()).collect())
                .unwrap_or_default();
            assert_eq!(keys, vec![fx.earlier_key().as_str()], "{body}");
        }
        "/api/projects/:id/chat/finding" => {
            assert_eq!(status, StatusCode::OK, "{body}");
        }
        "/api/projects/:id/rewrite-advisory" => {
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(
                body["rewrite_advisory"]["finished_at"], "2026-11-01T10:00:00Z",
                "the advisory of the earlier inspection: {body}"
            );
        }
        "/api/projects/:id/triage-log.csv" => {
            assert_eq!(status, StatusCode::OK, "{text}");
            assert!(text.contains("SEC-NO-RAW-SQL-CONCAT-1"), "{text}");
            assert!(!text.contains("SEC-NO-COMMAND-INJECTION-1"), "{text}");
        }
        _ => {}
    }
}

/// The whole check of one route. See the module docs.
async fn check_route(method: &str, path: &str) {
    let route = *INSPECTION_ROUTES
        .iter()
        .find(|r| r.method == method && r.path == path)
        .unwrap_or_else(|| panic!("{method} {path} is not in INSPECTION_ROUTES"));
    let fx = Fixture::new().await;

    // An id the project does not have: one sentence, and nothing else happens.
    let before = fx.snapshot();
    let (status, body, _) = fx.call(&route, Some(UNKNOWN)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}: {body}");
    assert_eq!(code(&body), "no_such_inspection", "{method} {path}: {body}");
    assert_eq!(
        body["message"],
        unknown_inspection(UNKNOWN).as_str(),
        "{body}"
    );
    assert_eq!(
        fx.snapshot(),
        before,
        "{method} {path} wrote on an unknown id"
    );

    // The earlier inspection.
    let (status, body, text) = fx.call(&route, Some(&fx.earlier.id)).await;
    match route.access {
        Access::Write => {
            assert_eq!(status, StatusCode::CONFLICT, "{method} {path}: {body}");
            assert_eq!(code(&body), "read_only", "{method} {path}: {body}");
            assert_eq!(body["message"], READ_ONLY, "{body}");
        }
        Access::LatestOnly => {
            assert_eq!(status, StatusCode::CONFLICT, "{method} {path}: {body}");
            assert_eq!(code(&body), "not_kept", "{method} {path}: {body}");
            assert_eq!(body["message"], NOT_KEPT, "{body}");
        }
        Access::Export => {
            // An earlier inspection is exported again (#1189): whatever the answer is, it is
            // not a refusal for being earlier.
            assert!(
                !matches!(
                    code(&body),
                    "no_such_inspection" | "read_only" | "not_rebuilt" | "not_kept"
                ),
                "{method} {path} refused the earlier inspection: {body}"
            );
        }
        Access::Read => {
            assert!(
                !matches!(
                    code(&body),
                    "no_such_inspection" | "read_only" | "run_changed" | "not_kept"
                ),
                "{method} {path} refused the earlier inspection: {body}"
            );
            served_the_earlier(path, &fx, status, &body, &text);
        }
    }
    assert_eq!(
        fx.snapshot(),
        before,
        "{method} {path} wrote while serving the earlier inspection"
    );

    // The latest's own id is the same as no id.
    if route.access != Access::Write {
        let (plain, plain_body, _) = fx.call(&route, None).await;
        let (named, named_body, _) = fx.call(&route, Some(&fx.latest.id)).await;
        assert_eq!(plain, named, "{method} {path}: {plain_body} / {named_body}");
        assert!(
            !matches!(
                code(&named_body),
                "no_such_inspection" | "read_only" | "not_kept"
            ),
            "{method} {path}: {named_body}"
        );
    } else {
        let (status, body, _) = fx.call(&route, Some(&fx.latest.id)).await;
        assert!(
            !matches!(code(&body), "no_such_inspection" | "read_only"),
            "{method} {path} refused the latest inspection ({status}): {body}"
        );
    }
}

macro_rules! per_route {
    ($($name:ident: $method:literal $path:literal;)*) => {
        $(
            #[tokio::test]
            async fn $name() {
                check_route($method, $path).await;
            }
        )*
        /// The routes the tests above check, one test each.
        const TESTED: &[(&str, &str)] = &[$(($method, $path)),*];
    };
}

per_route! {
    review_shell: "GET" "/api/projects/:id/review";
    review_tree: "GET" "/api/projects/:id/review/tree";
    review_sites: "GET" "/api/projects/:id/review/sites";
    review_queue: "GET" "/api/projects/:id/review/queue";
    review_engine_check: "GET" "/api/projects/:id/review/engine-check";
    engine_check_verdict: "POST" "/api/projects/:id/review/engine-check/:key";
    review_export_gate: "GET" "/api/projects/:id/review/export-gate";
    review_framework_references: "GET" "/api/projects/:id/review/framework-references";
    review_settings: "GET" "/api/projects/:id/review/settings";
    escalation_budget_preview: "POST" "/api/projects/:id/escalation-budget/preview";
    escalation_budget: "POST" "/api/projects/:id/escalation-budget";
    sample_size: "POST" "/api/projects/:id/sample-size";
    decisions_read: "GET" "/api/projects/:id/decisions";
    decisions_write: "POST" "/api/projects/:id/decisions";
    decision_revoke: "POST" "/api/projects/:id/decisions/:decision_id/revoke";
    decision_apply_to_kept: "POST" "/api/projects/:id/decisions/:decision_id/apply-to-kept";
    decision_needed_me: "POST" "/api/projects/:id/decisions/:decision_id/needed-me";
    decision_client_ack: "POST" "/api/projects/:id/decisions/:decision_id/client-ack";
    standards_read: "GET" "/api/projects/:id/standards";
    standards_write: "POST" "/api/projects/:id/standards";
    standard_revoke: "POST" "/api/projects/:id/standards/:ruling_id/revoke";
    edits_read: "GET" "/api/projects/:id/edits";
    edits_write: "POST" "/api/projects/:id/edits";
    edits_split: "POST" "/api/projects/:id/edits/split";
    edits_group_severity: "POST" "/api/projects/:id/edits/group-severity";
    edits_group_discard: "POST" "/api/projects/:id/edits/groups/:group_id/discard";
    edit_reapply: "POST" "/api/projects/:id/edits/:edit_id/reapply";
    edit_discard: "POST" "/api/projects/:id/edits/:edit_id/discard";
    client_texts_read: "GET" "/api/projects/:id/client-texts";
    client_texts_write: "POST" "/api/projects/:id/client-texts";
    added_findings: "POST" "/api/projects/:id/added-findings";
    merge: "POST" "/api/projects/:id/merge";
    check_write: "POST" "/api/projects/:id/checks";
    check_answer: "POST" "/api/projects/:id/checks/answer";
    check_undo: "POST" "/api/projects/:id/checks/undo";
    check_finish: "POST" "/api/projects/:id/checks/finish";
    check_use_again: "POST" "/api/projects/:id/checks/use-again";
    reviewed_report: "GET" "/api/projects/:id/reviewed-report";
    chat_finding: "GET" "/api/projects/:id/chat/finding";
    chat_look_up: "POST" "/api/projects/:id/chat/look-up";
    rewrite_advisory: "GET" "/api/projects/:id/rewrite-advisory";
    audit_report: "POST" "/api/projects/:id/audit-report";
    product_export: "POST" "/api/projects/:id/product-export";
    triage_log: "GET" "/api/projects/:id/triage-log.csv";
    deep_report: "GET" "/api/projects/:id/deep-report";
}

#[test]
fn every_listed_route_has_its_own_test() {
    for r in INSPECTION_ROUTES {
        assert!(
            TESTED.contains(&(r.method, r.path)),
            "{} {} has no test of its own in route_tests.rs",
            r.method,
            r.path
        );
    }
    assert_eq!(
        TESTED.len(),
        INSPECTION_ROUTES.len(),
        "a test names a route not listed"
    );
}

#[tokio::test]
async fn without_an_id_every_review_read_serves_the_latest_as_before() {
    let fx = Fixture::new().await;
    for path in [
        "review",
        "review/tree",
        "review/queue",
        "review/engine-check",
    ] {
        let (status, body) = fx
            .send("GET", &format!("/api/projects/{}/{path}", fx.pid), None)
            .await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        assert_eq!(body["run_id"], fx.latest.id.as_str(), "{path}: {body}");
    }
    let (_, shell) = fx
        .send("GET", &format!("/api/projects/{}/review", fx.pid), None)
        .await;
    assert_eq!(shell["read_only"], false, "{shell}");
}

#[tokio::test]
async fn the_shell_of_an_earlier_inspection_says_it_is_read_only() {
    let fx = Fixture::new().await;
    let (status, shell) = fx
        .send(
            "GET",
            &format!(
                "/api/projects/{}/review?inspection={}",
                fx.pid, fx.earlier.id
            ),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{shell}");
    assert_eq!(shell["run_id"], fx.earlier.id.as_str(), "{shell}");
    assert_eq!(shell["read_only"], true, "{shell}");
}

#[tokio::test]
async fn a_screen_on_an_earlier_inspection_is_not_told_the_run_changed() {
    // The screen sends the inspection it shows as `run_id` too: that is the one served.
    let fx = Fixture::new().await;
    let (status, body) = fx
        .send(
            "GET",
            &format!(
                "/api/projects/{}/review/tree?inspection={}&run_id={}",
                fx.pid, fx.earlier.id, fx.earlier.id
            ),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // A run_id that is neither still answers run_changed.
    let (status, body) = fx
        .send(
            "GET",
            &format!(
                "/api/projects/{}/review/tree?inspection={}&run_id={}",
                fx.pid, fx.earlier.id, fx.latest.id
            ),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(code(&body), "run_changed", "{body}");
}

#[tokio::test]
async fn reading_an_earlier_inspections_engine_check_lane_records_no_draw() {
    // A row the engine flagged (a test file) ruled a false positive is drawn for a second look
    // when the lane is read, and the draw is recorded. Reading the earlier inspection must not
    // record one; reading the latest still does (the fixture draws).
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let pid = state
        .projects
        .create("Acme", vec![REPO.to_string()])
        .unwrap()
        .id;
    let mut flagged = row(
        "SEC-NO-RAW-SQL-CONCAT-1",
        "tests/a.rs",
        10,
        "let a = secret_a();",
    );
    flagged.in_test = true;
    let earlier = state
        .inspections
        .append(inspection(&pid, flagged.clone(), "2026-11-01T10:00:00Z"))
        .unwrap();
    let latest = state
        .inspections
        .append(inspection(&pid, flagged, "2026-11-08T10:00:00Z"))
        .unwrap();
    let settings = camerata_api_types::project::ReviewSettings {
        sample_size_per_run: 0,
        ..state.projects.get(&pid).unwrap().review
    };
    state
        .projects
        .set_review_settings(&pid, settings)
        .unwrap()
        .unwrap();
    let app = router(state.clone());
    let fx = Fixture {
        state: state.clone(),
        app,
        pid: pid.clone(),
        earlier: earlier.clone(),
        latest: latest.clone(),
        decision_id: String::new(),
        edit_id: String::new(),
    };
    let key = earlier.report.findings[0].site_key.clone();
    let (status, body) = fx
        .send(
            "POST",
            &format!("/api/projects/{pid}/decisions"),
            Some(json!({
                "scope": "site", "key": key, "state": "false_positive",
                "reason": "test code only", "decided_by": "reviewer"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = fx
        .send(
            "GET",
            &format!(
                "/api/projects/{pid}/review/engine-check?inspection={}",
                earlier.id
            ),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["run_id"], earlier.id.as_str(), "{body}");
    assert!(
        state.engine_check.second_look(&pid, &earlier.id).is_empty(),
        "reading the earlier inspection recorded a second-look draw on it"
    );
    assert!(
        state.engine_check.second_look(&pid, &latest.id).is_empty(),
        "reading the earlier inspection recorded a second-look draw on the latest"
    );

    let (status, body) = fx
        .send(
            "GET",
            &format!("/api/projects/{pid}/review/engine-check"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        state.engine_check.second_look(&pid, &latest.id),
        vec![key],
        "the latest still records its draw (the fixture draws)"
    );
}

/// One project never reaches another's inspection by its id (round 1 ruling, must-fix 3). Project
/// A's routes are called with each of project B's inspection ids: every one answers that A has
/// no such inspection, and neither project's review changes.
#[tokio::test]
async fn a_project_cannot_read_or_write_another_projects_inspection_by_its_id() {
    let a = Fixture::new().await;
    let b_pid = a
        .state
        .projects
        .create("Other", vec!["acme/other".to_string()])
        .unwrap()
        .id;
    let b_earlier = a
        .state
        .inspections
        .append(proposed_inspection(
            &b_pid,
            "src/c.rs",
            "2026-11-02T10:00:00Z",
        ))
        .unwrap();
    let b_latest = a
        .state
        .inspections
        .append(proposed_inspection(
            &b_pid,
            "src/d.rs",
            "2026-11-09T10:00:00Z",
        ))
        .unwrap();
    let b = Fixture {
        state: a.state.clone(),
        app: a.app.clone(),
        pid: b_pid,
        earlier: b_earlier,
        latest: b_latest,
        decision_id: String::new(),
        edit_id: String::new(),
    };
    // Project B has a decision of its own, so a write that leaked into it would show.
    let (status, body) = b
        .send(
            "POST",
            &format!("/api/projects/{}/decisions", b.pid),
            Some(json!({
                "scope": "site", "key": b.latest_key(), "state": "ignored",
                "reason": "accepted for now", "decided_by": "reviewer"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (a_before, b_before) = (a.snapshot(), b.snapshot());
    for route in INSPECTION_ROUTES {
        for other in [&b.earlier.id, &b.latest.id] {
            let (status, body, _) = a.call(route, Some(other)).await;
            let what = format!("{} {} with project B's {other}", route.method, route.path);
            assert_eq!(status, StatusCode::NOT_FOUND, "{what}: {body}");
            assert_eq!(code(&body), "no_such_inspection", "{what}: {body}");
            assert_eq!(
                body["message"],
                unknown_inspection(other).as_str(),
                "{what}"
            );
        }
    }
    assert_eq!(a.snapshot(), a_before, "project A's review changed");
    assert_eq!(b.snapshot(), b_before, "project B's review changed");
}

/// A finished inspection of one AI-proposed row at `path`, for a second project.
fn proposed_inspection(pid: &str, path: &str, started: &str) -> InspectionEntry {
    inspection(
        pid,
        proposed(row(
            "SEC-NO-RAW-SQL-CONCAT-1",
            path,
            10,
            "let c = secret_c();",
        )),
        started,
    )
}
