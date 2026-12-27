use std::sync::Arc;

use axum::body::Body;
use axum::http::Request;
use camerata_worktracker::InMemoryStoryStore;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use super::*;
use crate::feature_flags::Feature;
use crate::inspections::{InspectionEntry, InspectionKind, InspectionStore};
use crate::onboard::ScanReport;
use crate::reinspection::after_fixes::evidence::{FileRead, ReportDigest, Verdict};
use crate::reinspection::after_fixes::fixture::{row, Case, REPO};
use crate::reinspection::delivered::Severity;

struct Fx {
    _dir: tempfile::TempDir,
    state: AppState,
    project: String,
    inspection: String,
}

impl Fx {
    /// A project with a delivered inspection and one after its fixes: `p1` is fixed, `p2` open.
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut state = AppState::new(Arc::new(InMemoryStoryStore::new()));
        state.inspections = InspectionStore::at(dir.path().to_path_buf());
        let project = state
            .projects
            .create("Acme", vec![REPO.to_string()])
            .expect("a project")
            .id;
        let mut case = Case::new()
            .row(row(
                "p1",
                Severity::High,
                "ACME-A-1",
                ("src/a.ts", 3),
                "one(x, y)",
            ))
            .row(row(
                "p2",
                Severity::High,
                "ACME-B-1",
                ("src/b.ts", 3),
                "two(x, y)",
            ))
            .edited("src/a.ts", (3, 1, 3, 1))
            .file("src/a.ts", FileRead::InFull, "clean(x)")
            .answer("p1", 0, Verdict::NoLongerPresent, "clean(x)")
            .found(row("n1", Severity::High, "ACME-B-1", ("src/b.ts", 3), "x"));
        let entry = |started: &str| {
            let mut report = ScanReport::gated(&[REPO.to_string()]);
            report.provenance.started_at = started.to_string();
            InspectionEntry::from_report(&project, report, InspectionKind::Full)
        };
        let mut first = entry("2026-11-02T10:00:00Z");
        // Another package went out before it, with another row.
        let mut older = case.delivered.clone();
        older.package.0 = "ee".repeat(32);
        older.rows.pop();
        first.delivered = vec![older, case.delivered.clone()];
        let first = state.inspections.append(first).expect("saved");
        case.original.inspection.0 = first.id;
        let mut second = entry("2026-12-20T09:00:00Z");
        second.earlier = Some(case.original.clone());
        second.report.findings = vec![crate::tests::client_package::finding(
            REPO, "ACME-B-1", "src/b.ts", 3, "high",
        )];
        second.report.assign_site_keys();
        case.evidence.report = ReportDigest::of(&second.report);
        second.after_fixes = Some(AfterFixes {
            verification: case.verify(),
            events: Vec::new(),
        });
        let inspection = state.inspections.append(second).expect("saved").id;
        Self {
            _dir: dir,
            state,
            project,
            inspection,
        }
    }

    async fn send(&self, method: &str, tail: &str, body: Value) -> (StatusCode, Value, Vec<u8>) {
        self.send_to(&self.inspection, method, tail, body).await
    }

    async fn send_to(
        &self,
        inspection: &str,
        method: &str,
        tail: &str,
        body: Value,
    ) -> (StatusCode, Value, Vec<u8>) {
        let uri = format!(
            "/api/projects/{}/inspections/{inspection}/after-fixes{tail}",
            self.project
        );
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("a request");
        let answer = crate::router(self.state.clone())
            .oneshot(request)
            .await
            .expect("an answer");
        let status = answer.status();
        let bytes = answer.into_body().collect().await.expect("a body");
        let bytes = bytes.to_bytes().to_vec();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            bytes,
        )
    }

    async fn confirm(&self, id: &str) -> (StatusCode, Value) {
        let (_, shown, _) = self.send("GET", "", Value::Null).await;
        let problems = shown["problems"].as_array().expect("problems").clone();
        let problem = problems.iter().find(|p| p["row"] == id).expect("the row");
        let body = json!({
            "row": id, "do": "confirm", "mark": problem["mark"], "by": "The owner",
        });
        let (status, answer, _) = self.send("POST", "/review", body).await;
        (status, answer)
    }
}

#[tokio::test]
async fn the_owner_reads_confirms_and_the_events_outlive_a_restart() {
    let fx = Fx::new();
    let (status, shown, _) = fx.send("GET", "", Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{shown}");
    assert_eq!(shown["waiting"], json!(["p1", "p2"]));
    assert_eq!(shown["problems"][0]["status"], "fixed");
    assert_eq!(shown["problems"][1]["status"], "still_open");
    let claim = shown["claim"][0].as_str().expect("a claim");
    assert!(claim.contains("1 of the 2 critical and high problems"));

    let (status, answer) = fx.confirm("p1").await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["waiting"], json!(["p2"]));
    assert_eq!(answer["events"][0]["by"], "The owner");
    assert!(answer["events"][0]["at"]
        .as_str()
        .is_some_and(|t| t.len() > 10));

    let reopened = InspectionStore::at(fx._dir.path().to_path_buf());
    let entry = reopened
        .get(&fx.project, &fx.inspection)
        .expect("the entry");
    assert_eq!(entry.after_fixes.expect("the review").events.len(), 1);
}

#[tokio::test]
async fn a_refused_event_says_why_and_keeps_nothing() {
    let fx = Fx::new();
    let (_, shown, _) = fx.send("GET", "", Value::Null).await;
    let mark = &shown["problems"][1]["mark"];
    let mut body = json!({ "row": "p2", "do": "correct", "status": "fixed",
        "reason": "Trust me.", "by": "The owner", "mark": mark });
    let (status, answer, _) = fx.send("POST", "/review", body.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        answer["message"],
        "It cannot be called fixed: The problem was found at the final commit."
    );
    // A correction says what the owner was shown.
    body.as_object_mut().expect("a body").remove("mark");
    let (status, _, _) = fx.send("POST", "/review", body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, shown, _) = fx.send("GET", "", Value::Null).await;
    assert_eq!(shown["events"], json!([]));

    for (method, tail) in [("GET", ""), ("POST", "/review"), ("POST", "/report")] {
        let body = json!({ "row": "p1", "do": "revoke", "by": "x" });
        let (status, _, _) = fx.send_to("insp-none", method, tail, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {tail}");
    }
}

#[tokio::test]
async fn the_report_is_refused_until_every_status_is_confirmed() {
    if !camerata_test_env::typst_on_path_for("the_report_is_refused_until") {
        return;
    }
    let fx = Fx::new();
    let (status, answer, _) = fx.send("POST", "/report", Value::Null).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(answer["problems"][0]["check"], "confirmed");
    assert!(answer["message"]
        .as_str()
        .is_some_and(|m| m.contains("2 critical or high statuses are not confirmed.")));
    for id in ["p1", "p2"] {
        assert_eq!(fx.confirm(id).await.0, StatusCode::OK);
    }
    let (status, answer, pdf) = fx.send("POST", "/report", Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert!(pdf.starts_with(b"%PDF"));
}

#[tokio::test]
async fn an_inspection_whose_report_was_replaced_needs_its_statuses_again() {
    let fx = Fx::new();
    assert_eq!(fx.confirm("p1").await.0, StatusCode::OK);
    // The same report with the key values recorded when the app opened it: no row changed.
    let entry = fx.state.inspections.get(&fx.project, &fx.inspection);
    let entry = entry.expect("the entry");
    let mut same = entry.report.clone();
    let other_values = crate::key_values::KeyValueRecord::saved_before_recording();
    assert_ne!(same.ledger.key_values(), &other_values);
    same.ledger.record_key_values(other_values);
    let replace = |report: ScanReport| {
        let replaced = fx.state.inspections.replace_report(&fx.inspection, report);
        assert!(replaced.expect("saved"));
    };
    replace(same);
    let (_, shown, _) = fx.send("GET", "", Value::Null).await;
    assert_eq!(shown["outdated"], false);

    let mut other = entry.report.clone();
    other.findings.push(crate::tests::client_package::finding(
        REPO,
        "ACME-NEW-1",
        "src/c.ts",
        9,
        "critical",
    ));
    replace(other);
    let (_, shown, _) = fx.send("GET", "", Value::Null).await;
    assert_eq!(shown["outdated"], true);
    let (review, answer) = fx.confirm("p2").await;
    let (report, refused, _) = fx.send("POST", "/report", Value::Null).await;
    let says = "The final inspection changed after its statuses were found. Find them again.";
    for (status, answer) in [(review, answer), (report, refused)] {
        assert_eq!(status, StatusCode::CONFLICT, "{answer}");
        assert_eq!(answer["message"], says);
    }
    // The statuses and the event that was there before are still on record.
    let kept = fx.state.inspections.get(&fx.project, &fx.inspection);
    let kept = kept.expect("the entry").after_fixes.expect("the review");
    assert_eq!(kept.events.len(), 1);
    // The digest outlives a restart: the same report reads back as the same.
    let reopened = InspectionStore::at(fx._dir.path().to_path_buf());
    let read = reopened.get(&fx.project, &fx.inspection).expect("it");
    let now = fx.state.inspections.get(&fx.project, &fx.inspection);
    assert_eq!(
        ReportDigest::of(&read.report),
        ReportDigest::of(&now.expect("it").report)
    );
}

#[tokio::test]
async fn an_event_that_could_not_be_saved_did_not_happen() {
    let fx = Fx::new();
    // A file where the folder was: nothing can be written there.
    std::fs::remove_dir_all(fx._dir.path()).expect("removed");
    std::fs::write(fx._dir.path(), b"").expect("a file");
    let (status, answer) = fx.confirm("p1").await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{answer}");
    let (_, shown, _) = fx.send("GET", "", Value::Null).await;
    assert_eq!(shown["events"], json!([]));
    assert_eq!(shown["waiting"], json!(["p1", "p2"]));
}

#[tokio::test]
async fn with_the_switch_off_every_address_is_refused() {
    let mut fx = Fx::new();
    fx.state
        .feature_flags
        .set(Feature::InspectionAfterFixes, false);
    for (method, tail) in [("GET", ""), ("POST", "/review"), ("POST", "/report")] {
        let (status, answer, _) = fx.send(method, tail, json!({})).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {tail}");
        assert_eq!(answer["refused"], "feature_off");
    }
}
