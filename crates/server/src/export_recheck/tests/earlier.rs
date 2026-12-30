//! The client export of an EARLIER inspection (#1189) is re-checked too (#559), against its own
//! commit. The recorded holds are the latest inspection's: an earlier one neither writes nor reads
//! them, and because it can no longer be decided its refusal says so.
//!
//! The two inspections of these tests read two commits of one clone, which stands at the newer.

use super::*;
use camerata_api_types::decisions::{DecisionState, NewDecisionReq, Scope};

/// A row of `src/old.ts`, which the first commit holds and the second does not.
fn old_row() -> Finding {
    model_row("src/old.ts", 1, "db.query(old)")
}

struct Two {
    state: crate::AppState,
    id: String,
    earlier: String,
    dir: tempfile::TempDir,
}

/// The project inspected twice: `rows` at the first commit (or at `earlier_sha`), then
/// [`old_row`] at the second, where its file is gone.
fn inspected_twice(rows: Vec<Finding>, earlier_sha: Option<&str>) -> Two {
    let dir = tempfile::tempdir().expect("temp dir");
    let first = crate::test_git::init_repo(
        dir.path(),
        &[
            ("src/old.ts", "export const o = db.query(old);\n"),
            ("src/app.ts", "export const app = 1;\n"),
        ],
    );
    std::fs::remove_file(dir.path().join("src/old.ts")).expect("removable");
    let second = crate::test_git::commit_all(dir.path(), "the old file is gone");
    let run = |rows, sha: &str, run_id: &str| {
        let mut report = stored_report(rows, sha);
        report.run_id = Some(run_id.to_string());
        report
    };
    let (state, id) = route_state(
        run(rows, earlier_sha.unwrap_or(&first), "run-1"),
        Some(dir.path()),
    );
    let earlier = state.inspections.latest(&id).expect("the first one").id;
    state.set_last_scan(id.clone(), run(vec![old_row()], &second, "run-2"));
    crate::export_rules::test_support::attach_bundled_rules(&state, &id);
    assert_eq!(state.inspections.list(&id).len(), 2);
    Two {
        state,
        id,
        earlier,
        dir,
    }
}

#[derive(Clone, Copy, Debug)]
enum Route {
    Package,
    Pdf,
}

const ROUTES: [Route; 2] = [Route::Package, Route::Pdf];

impl Two {
    async fn export(
        &self,
        route: Route,
        inspection: Option<&str>,
    ) -> (axum::http::StatusCode, serde_json::Value) {
        let query = serde_json::from_value(serde_json::json!({ "inspection": inspection }))
            .expect("the query");
        let (state, id, query) = (
            axum::extract::State(self.state.clone()),
            axum::extract::Path(self.id.clone()),
            axum::extract::Query(query),
        );
        let resp = match route {
            Route::Package => {
                crate::export_product(state, id, query, request(HashMap::new())).await
            }
            Route::Pdf => {
                crate::export_audit_report(state, id, query, request(HashMap::new())).await
            }
        };
        body_json(resp).await
    }

    fn holds(&self) -> BTreeMap<String, HoldRecord> {
        self.state.recheck_holds().get(&self.id)
    }
}

/// Exported, or past every gate and stopped where Typst is missing.
fn assert_past_the_gates(
    route: Route,
    (status, body): (axum::http::StatusCode, serde_json::Value),
) {
    if camerata_test_env::typst_on_path() {
        assert_eq!(status, axum::http::StatusCode::OK, "{route:?}: {body}");
        return;
    }
    assert_eq!(
        status,
        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        "{route:?}: {body}"
    );
    assert!(body["gate"].is_null(), "{route:?}: a gate refusal: {body}");
    let message = body["message"].as_str().unwrap_or_default().to_lowercase();
    assert!(message.contains("typst"), "{route:?}: {body}");
}

/// The clone stands at the newer commit. The older one is in it, so the earlier inspection is
/// checked there and exported, although the latest holds the row of the same place.
#[tokio::test]
async fn an_earlier_inspection_is_checked_at_its_own_commit_and_leaves_the_latests_holds_alone() {
    for route in ROUTES {
        let two = inspected_twice(vec![old_row()], None);
        let (_, body) = two.export(Route::Package, None).await;
        assert_eq!(body["gate"], "evidence_recheck_hold", "{body}");
        let held = two.holds();
        assert_eq!(held.len(), 1, "the latest holds its row");

        let answer = two.export(route, Some(&two.earlier)).await;
        assert_past_the_gates(route, answer);
        assert_eq!(two.holds(), held, "{route:?}: the latest's holds changed");
    }
}

/// A quote that is not in the file at the earlier inspection's own commit refuses its export,
/// every time, and records nothing. A ruling it had does not release it: it was made without
/// knowing, and none can be made any more.
#[tokio::test]
async fn an_earlier_inspection_with_a_quote_that_is_gone_is_refused_and_says_it_cannot_be_decided()
{
    for route in ROUTES {
        let row = model_row("src/app.ts", 1, "eval(input)");
        let two = inspected_twice(vec![row], None);
        let key = two
            .state
            .inspections
            .get(&two.id, &two.earlier)
            .expect("it")
            .report
            .findings[0]
            .site_key
            .clone();
        confirm(&two, &key);
        for attempt in 1..=2 {
            let (status, body) = two.export(route, Some(&two.earlier)).await;
            assert_eq!(
                status,
                axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                "{route:?}, attempt {attempt}: {body}"
            );
            assert_eq!(
                body["gate"], "release",
                "{route:?}, attempt {attempt}: {body}"
            );
            let message = body["message"].as_str().expect("a message");
            assert!(message.contains("src/app.ts line 1"), "{message}");
            assert!(
                message.contains("an earlier inspection cannot be decided any more"),
                "{message}"
            );
            assert!(!message.contains("Open it, then confirm it"), "{message}");
            assert!(two.holds().is_empty(), "{route:?}: a hold was recorded");
        }
    }
}

/// A Confirmed ruling on `key`, made while the first inspection was the latest.
fn confirm(two: &Two, key: &str) {
    let req = NewDecisionReq {
        seen_severity: None,
        scope: Scope::Site,
        key: key.to_string(),
        state: DecisionState::Confirmed,
        reason: "read it".to_string(),
        decided_by: "reviewer".to_string(),
        needed_me: None,
        sample_verdict: None,
        except: Vec::new(),
        run_id: String::new(),
        decided_at: String::new(),
        ruling_scope: None,
        replaces: None,
        seen_members: None,
        seen_decision: None,
    };
    let ctx = crate::decisions::DecisionCtx {
        run_id: "run-1",
        engine_version: "test",
        now: HOLD_TIME,
    };
    two.state
        .decisions
        .record_site(&two.id, &req, ctx)
        .expect("the decision is stored");
}

/// The earlier commit is not in the clone: refused, with the repository and the commit named. The
/// latest inspection still needs the clone AT its commit.
#[tokio::test]
async fn an_earlier_inspection_whose_commit_is_not_in_the_clone_is_refused() {
    let gone = "1111111111111111111111111111111111111111";
    for route in ROUTES {
        let two = inspected_twice(vec![old_row()], Some(gone));
        let (status, body) = two.export(route, Some(&two.earlier)).await;
        assert_eq!(
            status,
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            "{body}"
        );
        assert_eq!(body["gate"], "evidence_recheck", "{body}");
        let message = body["message"].as_str().expect("a message");
        assert!(
            message.contains(REPO) && message.contains("does not hold the commit 111111111111"),
            "{route:?}: {message}"
        );

        crate::test_git::write_file(two.dir.path(), "src/new.ts", "export const n = 1;\n");
        crate::test_git::commit_all(two.dir.path(), "newer than both");
        let (_, body) = two.export(route, None).await;
        assert_eq!(body["gate"], "evidence_recheck", "{body}");
        let message = body["message"].as_str().expect("a message");
        assert!(message.contains("the clone is at"), "{message}");
    }
}

/// A saved report names its commit by its full id. Anything else, a branch of the clone for
/// one, is not the commit the inspection read.
#[tokio::test]
async fn a_name_that_is_not_the_commits_own_id_is_not_found_in_the_clone() {
    for name in ["main", "--all", "HEAD"] {
        let two = inspected_twice(vec![old_row()], Some(name));
        crate::test_git::git(two.dir.path(), &["branch", "-f", "side"]);
        let (_, body) = two.export(Route::Package, Some(&two.earlier)).await;
        assert_eq!(body["gate"], "evidence_recheck", "{name}: {body}");
    }
}

/// The review, the export gate and the operator's files of an earlier inspection do not show the
/// latest's holds either.
#[tokio::test]
async fn an_earlier_inspection_is_read_without_the_latests_holds() {
    let two = inspected_twice(vec![old_row()], None);
    let (_, body) = two.export(Route::Package, None).await;
    assert_eq!(body["gate"], "evidence_recheck_hold", "{body}");
    let marked = |reviewed: &ReviewedReport| {
        reviewed.report().findings[0]
            .captures
            .contains_key(RECHECK_SINCE_CAPTURE)
    };
    let all = two.state.inspections.list(&two.id);
    for (entry, held) in [(&all[0], true), (&all[1], false)] {
        let sealed = entry.report.clone().seal();
        let screen =
            crate::edits::routes::overlay_of(&two.state, &two.id, &entry.id, &sealed, None);
        assert_eq!(marked(&screen), held, "the review of {}", entry.id);
        let earlier = (!held).then_some(entry.id.as_str());
        let file = crate::reviewed_for_export_of(
            &two.state,
            &two.id,
            &sealed,
            &HashMap::new(),
            earlier,
            None,
        )
        .expect("readable stamps");
        assert_eq!(marked(&file), held, "the files of {}", entry.id);
        let internal = crate::recheck_reviewed(
            &two.state,
            &two.id,
            &sealed,
            crate::reviewed_before_recheck(
                &two.state,
                &two.id,
                &sealed,
                &HashMap::new(),
                earlier,
                None,
            )
            .expect("readable stamps"),
            &audit_req(true),
            !held,
        )
        .await
        .expect("an internal export is not checked");
        assert_eq!(
            marked(&internal),
            held,
            "the internal export of {}",
            entry.id
        );
    }
}
