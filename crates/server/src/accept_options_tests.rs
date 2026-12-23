//! **Accept alternatives** over the real route.

use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::ai_audit::RuleRecommendation;
use crate::onboard::ScanReport;
use crate::project::RuleSelection;
use crate::AppState;

const RULE: &str = "ACME-CHOICE-1";

/// A project of two repositories that holds [`RULE`] with option `a` for the repositories of
/// `held`, and an inspection of `inspected` with `recommended` (repository, option).
fn state(
    held: &[&str],
    inspected: &[&str],
    recommended: Vec<RuleRecommendation>,
) -> (AppState, String) {
    let state = AppState::seeded();
    let repos = vec!["me/one".to_string(), "me/two".to_string()];
    let id = state.projects.create("Acme", repos).expect("a project").id;
    state.projects.set_active(&id);
    state.projects.update(&id, |p| {
        p.ruleset.selections = vec![RuleSelection {
            rule_id: RULE.to_string(),
            chosen_option: Some("a".to_string()),
            repos: held.iter().map(|r| r.to_string()).collect(),
            ..RuleSelection::default()
        }];
    });
    let names: Vec<String> = inspected.iter().map(|r| r.to_string()).collect();
    let mut report = ScanReport::gated(&names);
    report.gated = false;
    report.fold_rescan_recommendations(recommended);
    state.set_last_scan(id.clone(), report);
    (state, id)
}

fn recommend(repo: &str, option: &str) -> RuleRecommendation {
    RuleRecommendation {
        repo: repo.to_string(),
        rule_id: RULE.to_string(),
        recommended_option_id: option.to_string(),
        applicable: true,
        ..RuleRecommendation::default()
    }
}

async fn accept(state: &AppState, id: &str, body: Value) -> Value {
    let request = Request::post(format!("/api/projects/{id}/accept-alternatives"))
        .header("host", "127.0.0.1")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("a request");
    let answer = crate::router(state.clone())
        .oneshot(request)
        .await
        .expect("an answer");
    let bytes = answer.into_body().collect().await.expect("a body");
    serde_json::from_slice(&bytes.to_bytes()).expect("json")
}

/// The option [`RULE`] is saved with.
fn saved(state: &AppState, id: &str) -> Option<String> {
    let project = state.projects.get(id).expect("the project");
    project.ruleset.selections[0].chosen_option.clone()
}

#[tokio::test]
async fn a_rule_with_no_convention_keeps_its_saved_option() {
    let mut split = recommend("me/one", "");
    split.no_convention = true;
    // The mark alone is enough, and so is an id that names nothing.
    let mut named = recommend("me/one", "b");
    named.no_convention = true;
    for rec in [split, named, recommend("me/one", " ")] {
        let (state, id) = state(&["me/one"], &["me/one"], vec![rec]);
        let answer = accept(&state, &id, json!({})).await;
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(answer["accepted"], 0, "{answer}");
        assert_eq!(answer["skipped"], json!([RULE]), "{answer}");
        assert_eq!(answer["options"], json!({}), "{answer}");
        assert_eq!(saved(&state, &id).as_deref(), Some("a"));
    }
}

#[tokio::test]
async fn different_recommendations_per_repository_are_asked_about() {
    let both = ["me/one", "me/two"];
    let recommended = vec![recommend("me/one", "b"), recommend("me/two", "c")];
    let (state, id) = state(&both, &both, recommended);
    let answer = accept(&state, &id, json!({})).await;
    assert_eq!(answer["ok"], false, "{answer}");
    assert_eq!(
        answer["conflicts"],
        json!([{ "rule_id": RULE, "options": [
            { "option": "b", "label": "b", "repos": ["me/one"] },
            { "option": "c", "label": "c", "repos": ["me/two"] },
        ] }])
    );
    assert_eq!(saved(&state, &id).as_deref(), Some("a"), "nothing is saved");
    // An answer that was not offered is no answer.
    let answer = accept(&state, &id, json!({ "choices": { RULE: "z" } })).await;
    assert_eq!(answer["ok"], false, "{answer}");
    let answer = accept(&state, &id, json!({ "choices": { RULE: "b" } })).await;
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["options"], json!({ RULE: "b" }));
    assert_eq!(saved(&state, &id).as_deref(), Some("b"));
}

#[tokio::test]
async fn an_option_saved_for_a_repository_that_was_not_inspected_is_asked_about() {
    // Saved for one repository by name, or for the whole project: no repository named.
    for held in [&["me/one"][..], &[]] {
        let (state, id) = state(held, &["me/two"], vec![recommend("me/two", "b")]);
        let answer = accept(&state, &id, json!({})).await;
        assert_eq!(answer["ok"], false, "{answer}");
        let options = &answer["conflicts"][0]["options"];
        assert_eq!(options[1]["option"], "a", "{answer}");
        assert_eq!(options[1]["repos"], json!(["me/one"]), "{answer}");
        assert_eq!(saved(&state, &id).as_deref(), Some("a"));
    }
    // The same option everywhere is no question, and neither is a rule nobody else holds.
    let (same, id) = state(&["me/one"], &["me/two"], vec![recommend("me/two", "a")]);
    assert_eq!(accept(&same, &id, json!({})).await["accepted"], 1);
    let (alone, id) = state(&["me/two"], &["me/two"], vec![recommend("me/two", "b")]);
    assert_eq!(accept(&alone, &id, json!({})).await["accepted"], 1);
    assert_eq!(saved(&alone, &id).as_deref(), Some("b"));
}
