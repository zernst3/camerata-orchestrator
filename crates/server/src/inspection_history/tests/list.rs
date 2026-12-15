//! The list: the rows, the states, the count, the search, the filters and the pages.

use super::*;
use crate::ai_audit::{FailedPass, FailureClass};

async fn page(fx: &Fx, query: &str) -> (StatusCode, serde_json::Value) {
    let uri = format!("/api/projects/{}/inspection-history{query}", fx.project_id);
    call(&fx.state, "GET", &uri, serde_json::json!(null)).await
}

/// Record an inspection of `REPO` with a report the closure shapes further.
fn inspect_with(fx: &Fx, started: &str, shape: impl FnOnce(&mut crate::onboard::ScanReport)) {
    let mut report = report_at(REPO, "2222222222222222222222222222222222222222");
    report.provenance.started_at = started.to_string();
    report.provenance.finished_at = started.to_string();
    shape(&mut report);
    fx.state.set_last_scan(fx.project_id.clone(), report);
}

fn failed_pass(class: FailureClass) -> FailedPass {
    FailedPass {
        repo: REPO.to_string(),
        pass: "scan".to_string(),
        reason: "the part did not finish".to_string(),
        files_not_reviewed: 0,
        class,
        files: Vec::new(),
        attempts: Vec::new(),
        scope_note: false,
    }
}

/// Each project lists its inspections, complete ones included and newest first, and a row says
/// the date, the state, the repositories and the count of major problems.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn every_inspection_is_listed_newest_first_with_its_date_state_repos_and_major_count() {
    let fx = fixture();
    let _env = sandbox(&fx);
    fx.state.projects.set_active(&fx.project_id);
    inspect(&fx, "2026-12-01T10:00:00Z", &["high", "low"]);
    inspect(
        &fx,
        "2026-12-02T11:30:00Z",
        &["critical", "high", "medium", "low"],
    );
    let (status, body) = page(&fx, "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 2);
    assert_eq!(body["matching"], 2);
    let rows = body["rows"].as_array().unwrap();
    assert_eq!(rows[0]["started"], "2026-12-02T11:30:00Z", "newest first");
    assert_eq!(rows[0]["state"], "complete");
    assert_eq!(rows[0]["repos"], serde_json::json!([REPO]));
    assert_eq!(rows[0]["major_problems"], 2, "critical and high count");
    assert_eq!(rows[0]["latest"], true);
    assert_eq!(rows[0]["can_open"], true);
    assert_eq!(rows[1]["started"], "2026-12-01T10:00:00Z");
    assert_eq!(rows[1]["major_problems"], 1);
    assert_eq!(rows[1]["latest"], false);
    assert_eq!(body["counts"]["complete"], 2);
    assert_eq!(body["repos"], serde_json::json!([REPO]));
}

/// The state is read from the report: a limit or an outage that stopped the run is stopped; a
/// part that failed, an AI review error or a repository not inspected is failed.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_report_that_stopped_early_reads_stopped_and_one_that_failed_reads_failed() {
    let fx = fixture();
    let _env = sandbox(&fx);
    fx.state.projects.set_active(&fx.project_id);
    inspect_with(&fx, "2026-12-01T10:00:00Z", |r| {
        r.failed_passes.push(failed_pass(FailureClass::SpendLimit));
    });
    inspect_with(&fx, "2026-12-02T10:00:00Z", |r| {
        r.failed_passes.push(failed_pass(FailureClass::SpendLimit));
        r.ai_error = Some("the model was not reachable".to_string());
    });
    inspect_with(&fx, "2026-12-03T10:00:00Z", |r| {
        r.repos_not_inspected
            .push(("acme/other".to_string(), "no clone".to_string()));
    });
    inspect(&fx, "2026-12-04T10:00:00Z", &["high"]);
    let (_, body) = page(&fx, "").await;
    let states: Vec<&str> = body["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["state"].as_str().unwrap())
        .collect();
    assert_eq!(
        states,
        ["complete", "failed", "failed", "stopped"],
        "{body}"
    );
    assert_eq!(body["counts"]["stopped"], 1);
    assert_eq!(body["counts"]["failed"], 2);
}

/// A run that was resumed records its report again: one inspection is one row.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resumed_run_is_one_row_and_its_newest_record_is_the_row() {
    let fx = fixture();
    let _env = sandbox(&fx);
    fx.state.projects.set_active(&fx.project_id);
    inspect_with(&fx, "2026-12-01T10:00:00Z", |r| {
        r.run_id = Some("run-1".to_string());
        r.failed_passes.push(failed_pass(FailureClass::SpendLimit));
    });
    inspect_with(&fx, "2026-12-01T10:00:00Z", |r| {
        r.run_id = Some("run-1".to_string());
        r.provenance.finished_at = "2026-12-01T10:20:00Z".to_string();
    });
    let (_, body) = page(&fx, "").await;
    assert_eq!(body["total"], 1, "{body}");
    assert_eq!(body["rows"][0]["state"], "complete");
}

/// The count, the search, the filters and the pages of a long list.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_long_list_has_a_count_a_search_filters_and_pages() {
    let fx = fixture();
    let _env = sandbox(&fx);
    fx.add_repo("acme/web");
    fx.state.projects.set_active(&fx.project_id);
    for day in 1..=45 {
        let started = format!("2026-11-{:02}T09:00:00Z", day.min(30));
        let started = if day > 30 {
            format!("2026-12-{:02}T09:00:00Z", day - 30)
        } else {
            started
        };
        inspect_with(&fx, &started, |r| {
            if day % 10 == 0 {
                r.failed_passes.push(failed_pass(FailureClass::SpendLimit));
            }
            if day % 3 == 0 {
                let web = "acme/web".to_string();
                r.repos.push(web.clone());
                r.provenance.audited_refs.push(crate::onboard::AuditedRef {
                    repo: web,
                    sha: Some("3333333333333333333333333333333333333333".to_string()),
                    ..crate::onboard::AuditedRef::default()
                });
            }
        });
    }
    // The whole list, in pages of 20.
    let (_, first) = page(&fx, "").await;
    assert_eq!(first["total"], 45);
    assert_eq!(first["pages"], 3);
    assert_eq!(first["rows"].as_array().unwrap().len(), 20);
    assert_eq!(first["rows"][0]["started"], "2026-12-15T09:00:00Z");
    let (_, last) = page(&fx, "?page=3").await;
    assert_eq!(last["rows"].as_array().unwrap().len(), 5);
    assert_eq!(last["page"], 3);
    let (_, past) = page(&fx, "?page=99").await;
    assert_eq!(past["page"], 3, "a page past the last is the last");
    let (_, small) = page(&fx, "?per_page=10&page=2").await;
    assert_eq!(small["pages"], 5);
    assert_eq!(small["rows"].as_array().unwrap().len(), 10);
    let (_, huge) = page(&fx, "?per_page=100000").await;
    assert_eq!(huge["per_page"], 100, "a page holds at most 100");

    // The state filter and the count it leaves.
    let (_, stopped) = page(&fx, "?state=stopped").await;
    assert_eq!(stopped["matching"], 4, "days 10, 20, 30 and 40");
    assert_eq!(stopped["total"], 45, "the total ignores the filter");
    assert_eq!(stopped["counts"]["stopped"], 4);
    // The repository filter.
    let (_, web) = page(&fx, "?repo=acme%2Fweb").await;
    assert_eq!(web["matching"], 15);
    // The search finds a repository, a state word and a date.
    let (_, by_day) = page(&fx, "?q=2026-12-15").await;
    assert_eq!(by_day["matching"], 1);
    let (_, by_state) = page(&fx, "?q=stopped%20web").await;
    assert_eq!(by_state["matching"], 1, "day 30 is stopped and covers web");
    let (_, none) = page(&fx, "?q=nothing-matches-this").await;
    assert_eq!(none["matching"], 0);
    assert_eq!(none["rows"].as_array().unwrap().len(), 0);
    assert_eq!(none["pages"], 1);
}

/// A state word that is none of the states is refused with one sentence, not answered as "no
/// match".
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_state_that_does_not_exist_is_refused_in_one_sentence() {
    let fx = fixture();
    let _env = sandbox(&fx);
    inspect(&fx, "2026-12-01T10:00:00Z", &["high"]);
    let (status, body) = page(&fx, "?state=sleeping").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["message"],
        "There is no inspection state \"sleeping\". Use complete, stopped, failed or running."
    );
    let (status, body) = call(
        &fx.state,
        "GET",
        "/api/projects/no-such-project/inspection-history",
        serde_json::json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

/// A project lists its own inspections only.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn another_projects_inspections_are_never_listed() {
    let fx = fixture();
    let _env = sandbox(&fx);
    let other = fx
        .state
        .projects
        .create("Other", vec!["acme/other".to_string()])
        .expect("a second project");
    inspect(&fx, "2026-12-01T10:00:00Z", &["high"]);
    let uri = format!("/api/projects/{}/inspection-history", other.id);
    let (status, body) = call(&fx.state, "GET", &uri, serde_json::json!(null)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 0);
}
