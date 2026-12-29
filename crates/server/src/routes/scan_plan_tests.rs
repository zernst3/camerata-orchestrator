//! #564: a client inspection started from the app needs a spend limit, a limit under the
//! projection refuses as the command line's does, and the pre-flight route shows the plan
//! `camerata inspect --plan-only` prints. No test here starts a run that could call a model: every
//! start is refused before anything is spawned, and the passing cases call the decision itself.

use axum::body::Body;
use axum::http::{header, Request};
use http_body_util::BodyExt;
use tower::ServiceExt;

use crate::client_source::test_support::{fixture, Fx};

/// The fixture's project as a client engagement on the API backend.
fn client_project() -> Fx {
    let fx = fixture();
    fx.state
        .projects
        .set_backend(&fx.project_id, crate::project::ProjectBackend::Api)
        .expect("project exists");
    fx.state
        .projects
        .set_client_engagement(&fx.project_id, true, false)
        .expect("project exists");
    fx
}

async fn post(fx: &Fx, uri: &str, body: serde_json::Value) -> serde_json::Value {
    let resp = crate::router(fx.state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{uri}: {}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice(&bytes).unwrap_or_else(|e| {
        panic!(
            "{uri} answered with no JSON ({e}): {}",
            String::from_utf8_lossy(&bytes)
        )
    })
}

fn request(limit: Option<f64>) -> serde_json::Value {
    serde_json::json!({ "repos": ["acme/app"], "rules": [], "max_cost_usd": limit })
}

/// Start through `POST /api/onboard/audit/start` and read the job back.
async fn start(fx: &Fx, limit: Option<f64>) -> crate::jobs::JobState {
    let body = post(fx, "/api/onboard/audit/start", request(limit)).await;
    let id = body["job_id"].as_str().expect("a job id").to_string();
    fx.state.jobs.get(&id).expect("the job")
}

fn audit_req(limit: Option<f64>) -> crate::AuditReq {
    serde_json::from_value(request(limit)).unwrap()
}

const NEEDS_LIMIT: &str = "needs a spend limit";

#[tokio::test]
async fn a_client_inspection_with_a_blank_limit_does_not_start() {
    let fx = client_project();
    let job = start(&fx, None).await;
    let why = job.message.clone().unwrap_or_default();
    assert_eq!(job.status, "failed", "{why}");
    assert!(why.contains(NEEDS_LIMIT), "{why}");
}

#[tokio::test]
async fn a_client_inspection_with_a_zero_limit_does_not_start() {
    let fx = client_project();
    let job = start(&fx, Some(0.0)).await;
    let why = job.message.clone().unwrap_or_default();
    assert_eq!(job.status, "failed", "{why}");
    assert!(why.contains(NEEDS_LIMIT), "{why}");
}

#[tokio::test]
async fn a_client_inspection_with_a_negative_limit_does_not_start() {
    let fx = client_project();
    let job = start(&fx, Some(-5.0)).await;
    let why = job.message.clone().unwrap_or_default();
    assert_eq!(job.status, "failed", "{why}");
    assert!(why.contains(NEEDS_LIMIT), "{why}");
}

#[tokio::test]
async fn a_limit_under_the_projection_does_not_start() {
    let fx = client_project();
    let job = start(&fx, Some(0.0001)).await;
    let why = job.message.clone().unwrap_or_default();
    assert_eq!(job.status, "failed", "{why}");
    assert!(why.contains("under the projection"), "{why}");
    assert!(!why.contains(NEEDS_LIMIT), "{why}");
}

/// Not a client engagement: no limit is needed (the switch is what asks for one).
#[tokio::test]
async fn an_internal_inspection_needs_no_spend_limit() {
    let fx = client_project();
    fx.state
        .projects
        .set_client_engagement(&fx.project_id, false, false)
        .expect("project exists");
    let project = fx.state.projects.get(&fx.project_id);
    assert_eq!(
        super::start_spend_refusal(&fx.state, project.as_ref(), &audit_req(None)).await,
        None
    );
    assert_eq!(super::client_limit_refusal(false, None), None);
    assert_eq!(super::client_limit_refusal(false, Some(0.0)), None);
}

/// A limit above the projection passes the spend checks; the start goes on to its others.
#[tokio::test]
async fn a_limit_above_the_projection_passes_the_spend_checks() {
    let fx = client_project();
    let project = fx.state.projects.get(&fx.project_id);
    assert_eq!(
        super::start_spend_refusal(&fx.state, project.as_ref(), &audit_req(Some(1000.0))).await,
        None
    );
    assert_eq!(super::client_limit_refusal(true, Some(0.01)), None);
}

/// A run with the AI review off calls no model, so it has nothing to project and is not refused
/// for a small limit.
#[tokio::test]
async fn a_run_with_no_ai_review_is_not_refused_for_its_projection() {
    let fx = client_project();
    let project = fx.state.projects.get(&fx.project_id);
    let mut req = audit_req(Some(0.0001));
    req.run_ai_review = false;
    assert_eq!(
        super::start_spend_refusal(&fx.state, project.as_ref(), &req).await,
        None
    );
}

/// The pre-flight route: the plan's figures and wording, the suggested limit, the warnings and
/// what Start would say.
#[tokio::test]
async fn the_plan_route_shows_the_plan_and_what_start_would_say() {
    let fx = client_project();
    crate::test_git::write_file(
        &fx.checkout,
        "seeds/big.js",
        &"x".repeat(crate::onboard::files::MAX_FILE_BYTES + 1),
    );
    let body = post(&fx, "/api/onboard/plan", request(None)).await;
    assert_eq!(body["ok"], true, "{body}");
    let plan = &body["plan"];
    assert_eq!(plan["repos"][0]["repo"], "acme/app", "{body}");
    assert!(plan["repos"][0]["files"].as_u64().unwrap() > 0, "{body}");
    assert!(plan["total_lines"].as_u64().unwrap() > 0, "{body}");
    assert!(
        plan["repos"][0]["left_out"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["files"] == 1),
        "the file over the read limit is left out: {body}"
    );
    assert!(plan["projected_usd"].as_f64().unwrap() > 0.0, "{body}");
    assert!(plan["full_scan"]["limit"].as_f64().unwrap() > 0.0, "{body}");
    assert!(
        plan["suggested_limit_usd"].as_f64().unwrap() > 0.0,
        "the pre-flight's own suggestion: {body}"
    );
    let text = plan["text"].as_str().unwrap();
    for want in [
        "== ADMISSION (what a real run would read) ==",
        "== PRE-FLIGHT (as a real run prints it) ==",
        "Suggested spend limit: $",
        "spend limit it would run under: none",
    ] {
        assert!(text.contains(want), "missing {want:?} in:\n{text}");
    }
    assert!(
        plan["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().unwrap_or("").contains("seeds/big.js")),
        "the file over the read limit is a warning: {body}"
    );
    assert!(
        body["start_refusal"]
            .as_str()
            .unwrap_or("")
            .contains(NEEDS_LIMIT),
        "{body}"
    );

    let body = post(&fx, "/api/onboard/plan", request(Some(0.0001))).await;
    assert!(
        body["start_refusal"]
            .as_str()
            .unwrap_or("")
            .contains("under the projection"),
        "{body}"
    );
    let body = post(&fx, "/api/onboard/plan", request(Some(1000.0))).await;
    assert_eq!(body["start_refusal"], serde_json::Value::Null, "{body}");
    assert!(
        body["plan"]["text"]
            .as_str()
            .unwrap()
            .contains("spend limit it would run under: $1000.00"),
        "{body}"
    );
}

/// A start with no project is a client engagement (the routes treat it so): it needs a limit.
#[tokio::test]
async fn a_start_with_no_project_needs_a_spend_limit() {
    let fx = client_project();
    let why = super::start_spend_refusal(&fx.state, None, &audit_req(None))
        .await
        .unwrap_or_default();
    assert!(why.contains(NEEDS_LIMIT), "{why}");
}

// ── #1185: the pre-flight names a missing Anthropic API key ────────────────────────────────────

/// What the key's own made-up value looks like in these tests: built when the test runs, so no
/// literal in the source looks like a real key.
fn made_up_key() -> String {
    format!("sk-ant-test-{:032x}", std::process::id())
}

/// The plan route's answer for the fixture's project, with the developer's own key out of reach
/// (the resolver falls back to the environment) and no real keychain: the fixture's store is in
/// memory.
async fn plan_body(fx: &Fx, req: serde_json::Value) -> serde_json::Value {
    post(fx, "/api/onboard/plan", req).await
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_plan_names_the_missing_anthropic_key_on_the_api_backend() {
    let _env = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
    let fx = client_project();
    let body = plan_body(&fx, request(Some(1000.0))).await;
    assert_eq!(body["ok"], true, "{body}");
    let missing = &body["missing_credential"];
    assert_eq!(missing["name"], "anthropic_api_key", "{body}");
    assert_eq!(missing["label"], "Anthropic API key", "{body}");
    let message = missing["message"].as_str().unwrap_or_default();
    assert!(message.contains("Anthropic API key"), "{message}");
    assert!(
        message.contains("Nothing was sent to a model"),
        "the sentence says no model was called: {message}"
    );
    assert!(!message.to_lowercase().contains("scan"), "{message}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_plan_reports_no_missing_key_once_a_key_is_saved() {
    let _env = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
    let fx = client_project();
    fx.state
        .credential_store
        .set(crate::credentials::ANTHROPIC_API_KEY, &made_up_key())
        .expect("the memory store takes a key");
    let body = plan_body(&fx, request(Some(1000.0))).await;
    assert_eq!(body["ok"], true, "{body}");
    assert_eq!(
        body["missing_credential"],
        serde_json::Value::Null,
        "{body}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_plan_asks_for_no_key_on_the_cli_backend() {
    let _env = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
    let fx = client_project();
    fx.state
        .projects
        .set_backend(&fx.project_id, crate::project::ProjectBackend::Cli)
        .expect("project exists");
    let body = plan_body(&fx, request(Some(1000.0))).await;
    assert_eq!(
        body["missing_credential"],
        serde_json::Value::Null,
        "{body}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_plan_asks_for_no_key_when_no_model_is_called() {
    let _env = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
    let fx = client_project();
    let mut req = request(Some(1000.0));
    req["run_ai_review"] = serde_json::json!(false);
    let body = plan_body(&fx, req).await;
    assert_eq!(
        body["missing_credential"],
        serde_json::Value::Null,
        "{body}"
    );
}

/// #1202: the spend limit the pre-flight suggests is one its own check accepts. The operator types
/// the suggested figure into the Spend limit field and presses Inspect again: no refusal shows.
/// Run over several sizes of project, so a rounding or a margin that only bites on some of them
/// is caught.
#[tokio::test]
async fn the_suggested_spend_limit_passes_the_pre_flight() {
    let fx = client_project();
    for (round, extra_files) in [0usize, 1, 3, 7, 20].into_iter().enumerate() {
        for i in 0..extra_files {
            crate::test_git::write_file(
                &fx.checkout,
                &format!("seeds/spread_{round}_{i}.js"),
                &"const value = compute(1, 2, 3);\n".repeat(40 + i * 13),
            );
        }
        let body = post(&fx, "/api/onboard/plan", request(None)).await;
        // The figure the pre-flight shows as the suggestion, as the operator types it.
        let suggested = body["plan"]["suggested_limit_usd"]
            .as_f64()
            .expect("a suggested limit");
        let again = post(&fx, "/api/onboard/plan", request(Some(suggested))).await;
        assert_eq!(
            again["start_refusal"],
            serde_json::Value::Null,
            "the suggested limit ${suggested:.2} (projected {:?}) was refused: {again}",
            body["plan"]["projected_usd"]
        );
        assert_eq!(
            again["plan"]["refusal"],
            serde_json::Value::Null,
            "the plan refuses its own suggestion ${suggested:.2}: {again}"
        );
    }
}

/// #1202: the lowest limit the pre-flight names is the edge of its own check: a limit at it passes
/// and one two cents under it is refused, so the suggestion is built on the check and not beside
/// it. (The check compares at whole cents, rounding the projection to the nearest, and the named
/// minimum rounds it up, so a limit one cent under the minimum can still pass. Two never does.)
#[tokio::test]
async fn the_minimum_limit_is_the_edge_of_the_pre_flight_check() {
    let fx = client_project();
    let body = post(&fx, "/api/onboard/plan", request(None)).await;
    let minimum = body["plan"]["minimum_limit_usd"]
        .as_f64()
        .expect("the fixture's projection is over one cent");
    let suggested = body["plan"]["suggested_limit_usd"].as_f64().unwrap();
    assert!(suggested >= minimum, "{suggested} under {minimum}");
    let at = post(&fx, "/api/onboard/plan", request(Some(minimum))).await;
    assert_eq!(at["start_refusal"], serde_json::Value::Null, "{at}");
    // A run at this edge pauses at its first part that costs more than expected, so the pre-flight
    // says so before the start. At the suggested limit there is nothing to say.
    let little_room = |answer: &serde_json::Value| {
        let warnings = answer["plan"]["warnings"].to_string();
        warnings.contains("leaves little room") && warnings.contains("soon after the start")
    };
    assert!(little_room(&at), "{at}");
    let enough = post(&fx, "/api/onboard/plan", request(Some(suggested))).await;
    assert!(!little_room(&enough), "{enough}");
    let under = post(&fx, "/api/onboard/plan", request(Some(minimum - 0.02))).await;
    assert!(
        !little_room(&under),
        "a refused limit has its own words: {under}"
    );
    assert!(
        under["start_refusal"]
            .as_str()
            .unwrap_or("")
            .contains("under the projection"),
        "two cents under the minimum is refused: {under}"
    );
    let text = body["plan"]["text"].as_str().unwrap();
    assert!(
        text.contains("Suggested spend limit for this run: $"),
        "the plan text says what the suggestion is: {text}"
    );
}

/// Found by the first full click-through: with a clone rule selected there are two checks before the
/// first piece, and the refusal named the limit of the one that stopped first. That limit was then
/// refused by the second. Whatever limit is refused, the one the refusal names is accepted.
#[tokio::test]
async fn the_limit_a_refusal_names_is_accepted_with_a_clone_rule_selected() {
    let fx = client_project();
    // Two parts, so there are calls between them: only the second check counts those.
    for i in 0..40 {
        crate::test_git::write_file(
            &fx.checkout,
            &format!("src/part_{i}.js"),
            &"const value = compute(1, 2, 3);\n".repeat(600),
        );
    }
    let with_clone_rule = |limit: Option<f64>| {
        let mut req = request(limit);
        req["rules"] = serde_json::json!([{
            "id": camerata_ui_core::scan::inspection_run::CLONE_RULE_IDS[0],
            "directive": "Do not copy code."
        }]);
        req
    };
    let minimum = post(&fx, "/api/onboard/plan", with_clone_rule(None)).await["plan"]
        ["minimum_limit_usd"]
        .as_f64()
        .expect("a minimum");
    for refused in [0.01, minimum - 1.0, minimum - 0.02] {
        let body = post(&fx, "/api/onboard/plan", with_clone_rule(Some(refused))).await;
        let why = body["start_refusal"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            why.contains(&format!("${minimum:.2}")),
            "at {refused:.2}: {why}"
        );
        assert!(!why.contains("Paused") && !why.contains("resume"), "{why}");
    }
    let at = post(&fx, "/api/onboard/plan", with_clone_rule(Some(minimum))).await;
    assert_eq!(at["start_refusal"], serde_json::Value::Null, "{at}");
}

/// #1202 round 2: a model with no list price cannot be costed, so no limit can be enforced and
/// typing a suggestion in is always refused. The pre-flight suggests none and says why.
#[tokio::test]
async fn a_model_with_no_list_price_gets_no_suggested_limit_and_a_reason() {
    let fx = client_project();
    // The run's group review runs on a model the registry has no price for.
    let project = fx
        .state
        .projects
        .get(&fx.project_id)
        .expect("project exists");
    let settings = camerata_api_types::project::ReviewSettings {
        group_review_model: "acme-unpriced-model-1".to_string(),
        ..project.review
    };
    fx.state
        .projects
        .set_review_settings(&fx.project_id, settings)
        .expect("project exists")
        .expect("settings saved");
    let body = post(&fx, "/api/onboard/plan", request(None)).await;
    assert_eq!(body["ok"], true, "{body}");
    assert_eq!(
        body["plan"]["suggested_limit_usd"],
        serde_json::Value::Null,
        "no suggestion for a run that cannot be costed: {body}"
    );
    let why = body["plan"]["suggested_limit_none_reason"]
        .as_str()
        .unwrap_or_default();
    assert!(
        why.contains("list price"),
        "the reason is a plain sentence: {body}"
    );
    let text = body["plan"]["text"].as_str().unwrap();
    assert!(
        !text.contains("Suggested spend limit for this run: $"),
        "the plan text names no figure: {text}"
    );
}

/// #1202 round 2: the suggestion is built on the run's own projection, never on the full-scan
/// figure, even when that one is the largest (many short lines make the line count large and the
/// projection, which follows the pieces, small).
#[tokio::test]
async fn the_suggestion_ignores_the_full_scan_figure_when_it_is_the_largest() {
    let fx = client_project();
    crate::test_git::write_file(&fx.checkout, "seeds/lines.js", &"a;\n".repeat(60_000));
    let body = post(&fx, "/api/onboard/plan", request(None)).await;
    let plan = &body["plan"];
    let full_scan = plan["full_scan"]["limit"].as_f64().unwrap();
    let suggested = plan["suggested_limit_usd"].as_f64().unwrap();
    let projected = plan["projected_usd"].as_f64().unwrap();
    assert!(
        suggested < full_scan,
        "the suggestion took the full-scan figure ({suggested} against {full_scan}): {body}"
    );
    let own = plan["minimum_limit_usd"]
        .as_f64()
        .unwrap_or(0.0)
        .max(projected)
        * 1.5;
    assert!(
        (suggested - own).abs() < 0.0101,
        "the suggestion is 1.5 times the run's own projection ({own}), not the full-scan {full_scan}: {suggested}"
    );
}
