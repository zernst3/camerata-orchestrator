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
    let rule = json!({
        "id": RULE, "title": "A choice", "kind": "review", "enforcement": "structured",
        "scope": "repo-local", "default_option": "a", "verification": "grounded",
        "enforcement_point": "", "repos": inspected, "placement": "", "finding_count": 0,
        "recommended": true,
    });
    report.proposed_rules = vec![serde_json::from_value(rule).expect("a rule")];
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
    post(
        state,
        &format!("/api/projects/{id}/accept-alternatives"),
        body,
    )
    .await
}

async fn post(state: &AppState, uri: &str, body: Value) -> Value {
    let request = Request::post(uri)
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

/// A new project of two repositories with nothing saved. The open draft has [`RULE`] ticked in the
/// repositories of `ticked`, with the option of `picks` in one and in two. The inspection offers
/// the options `a` (the default), `b` and `c` in both.
async fn before_complete(
    ticked: &[&str],
    picks: [&str; 2],
    recommended: Vec<RuleRecommendation>,
) -> (AppState, String) {
    use camerata_api_types::audit::{OptionCensus, RuleConvention};
    let both = ["me/one", "me/two"];
    let (state, id) = state(&[], &both, recommended);
    state.projects.update(&id, |p| p.ruleset.selections.clear());
    let option = |o: &str| json!({ "id": o, "label": o.to_uppercase(), "directive": o });
    let ticks: serde_json::Map<String, Value> = both
        .iter()
        .map(|r| {
            let ids = if ticked.contains(r) {
                json!([RULE])
            } else {
                json!([])
            };
            (r.to_string(), ids)
        })
        .collect();
    let chosen: serde_json::Map<String, Value> = both
        .iter()
        .zip(picks)
        .map(|(r, o)| (format!("{r}\u{0}{RULE}"), json!(o)))
        .collect();
    let draft = json!({
        "scan": { "repos": both, "proposed_rules": [{
            "id": RULE, "scope": "repo-local", "default_option": "a",
            "options": [option("a"), option("b"), option("c")],
        }] },
        "repo_selection": ticks, "chosen": chosen,
    });
    let answer = post(
        &state,
        &format!("/api/onboard/draft?project_id={id}"),
        draft,
    )
    .await;
    assert_eq!(answer["ok"], true, "{answer}");
    let mut report = state.get_last_scan(&id).expect("the inspection");
    // Only an inspection that read a repository is kept, and only a kept one can be ruled on.
    report.provenance.audited_refs = both
        .iter()
        .map(|repo| {
            serde_json::from_value(json!({ "repo": repo, "sha": "a".repeat(40) })).expect("a ref")
        })
        .collect();
    report.conventions = both
        .iter()
        .map(|repo| RuleConvention {
            repo: repo.to_string(),
            rule_id: RULE.to_string(),
            default_option_id: Some("a".to_string()),
            options: ["a", "b", "c"]
                .map(|o| OptionCensus {
                    option_id: o.to_string(),
                    label: o.to_string(),
                    violates: false,
                    count: Some(1),
                    places: vec![],
                })
                .to_vec(),
            ..RuleConvention::default()
        })
        .collect();
    state.set_last_scan(id.clone(), report);
    (state, id)
}

/// The reviewer sets `option` for [`RULE`] in `repo` with **Change**.
async fn change(state: &AppState, id: &str, repo: &str, option: &str) {
    let body = json!({ "repo": repo, "rule_id": RULE,
        "choice": { "accept": { "option_id": option } } });
    let answer = post(state, &format!("/api/projects/{id}/standards"), body).await;
    assert_eq!(answer["repo"], repo, "{answer}");
}

/// Nothing is saved before onboarding is completed: the open draft holds what was picked.
#[tokio::test]
async fn an_option_picked_for_another_repository_in_the_open_draft_is_asked_about() {
    let both = ["me/one", "me/two"];
    let mut split = recommend("me/two", "");
    split.no_convention = true;
    let recommended = || vec![recommend("me/one", "b"), split.clone()];
    let (state, id) = before_complete(&both, ["a", "c"], recommended()).await;
    let answer = accept(&state, &id, json!({})).await;
    assert_eq!(answer["ok"], false, "{answer}");
    assert_eq!(
        answer["conflicts"][0]["options"],
        json!([
            { "option": "b", "label": "b", "repos": ["me/one"] },
            { "option": "c", "label": "c", "repos": ["me/two"] },
        ])
    );
    // The default it is ticked with is the option it has.
    let (state, id) = before_complete(&both, ["a", "a"], recommended()).await;
    let answer = accept(&state, &id, json!({})).await;
    assert_eq!(
        answer["conflicts"][0]["options"][1]["option"], "a",
        "{answer}"
    );
    // A pick stands where the rule is not ticked too; its default alone is no pick there.
    let (state, id) = before_complete(&["me/one"], ["a", "c"], recommended()).await;
    assert_eq!(accept(&state, &id, json!({})).await["ok"], false);
    let (state, id) = before_complete(&["me/one"], ["a", "a"], recommended()).await;
    let answer = accept(&state, &id, json!({})).await;
    assert_eq!(answer["options"], json!({ RULE: "b" }), "{answer}");
    // The same option in both is no question.
    let (state, id) = before_complete(&both, ["a", "b"], recommended()).await;
    let answer = accept(&state, &id, json!({})).await;
    assert_eq!(answer["options"], json!({ RULE: "b" }), "{answer}");
    // A rule the code of a repository has no place for says nothing against the pick there.
    let mut elsewhere = recommend("me/two", "a");
    elsewhere.applicable = false;
    let recommended = vec![recommend("me/one", "b"), elsewhere];
    let (state, id) = before_complete(&both, ["a", "c"], recommended).await;
    let answer = accept(&state, &id, json!({})).await;
    assert_eq!(
        answer["conflicts"][0]["options"][1]["option"], "c",
        "{answer}"
    );
}

/// Change, Accept, Complete: the option of the reviewer is the one that is saved.
#[tokio::test]
async fn an_option_set_with_change_is_accepted_in_place_of_the_recommendation() {
    let both = ["me/one", "me/two"];
    let mut split = recommend("me/two", "");
    split.no_convention = true;
    let recommended = || vec![recommend("me/one", "b"), split.clone()];
    let (state, id) = before_complete(&both, ["a", "a"], recommended()).await;
    change(&state, &id, "me/one", "c").await;
    // Only one of the two was changed: the other one's option differs, so it is asked about.
    let answer = accept(&state, &id, json!({})).await;
    assert_eq!(
        answer["conflicts"][0]["options"][0]["option"], "c",
        "{answer}"
    );
    assert_eq!(
        answer["conflicts"][0]["options"][1]["option"], "a",
        "{answer}"
    );
    // Also where the code follows no one option.
    change(&state, &id, "me/two", "c").await;
    let answer = accept(&state, &id, json!({})).await;
    assert_eq!(answer["options"], json!({ RULE: "c" }), "{answer}");
    // The screen puts the accepted option into the draft; completing saves it.
    let mut draft = state.draft.load(&id).expect("the draft");
    for repo in both {
        draft["chosen"][format!("{repo}\u{0}{RULE}")] = answer["options"][RULE].clone();
    }
    post(
        &state,
        &format!("/api/onboard/draft?project_id={id}"),
        draft,
    )
    .await;
    let answer = post(&state, "/api/onboard/complete", json!({})).await;
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(saved(&state, &id).as_deref(), Some("c"));
    // Accept on a saved rule keeps to it as well.
    let answer = accept(&state, &id, json!({})).await;
    assert_eq!(answer["accepted"], 1, "{answer}");
    assert_eq!(saved(&state, &id).as_deref(), Some("c"));
}

/// A rule left to the client has no recommendation to accept.
#[tokio::test]
async fn a_rule_left_to_the_client_keeps_its_saved_option() {
    let (state, id) =
        before_complete(&["me/one"], ["a", "a"], vec![recommend("me/one", "b")]).await;
    let body = json!({ "repo": "me/one", "rule_id": RULE, "choice": "leave_to_client" });
    let answer = post(&state, &format!("/api/projects/{id}/standards"), body).await;
    assert_eq!(answer["repo"], "me/one", "{answer}");
    let answer = accept(&state, &id, json!({})).await;
    assert_eq!(answer["skipped"], json!([RULE]), "{answer}");
    assert_eq!(answer["options"], json!({}), "{answer}");
}

/// The option that was picked in the repository itself is not replaced without a question.
#[tokio::test]
async fn a_pick_that_differs_from_the_recommendation_is_asked_about_in_one_repository() {
    let one = |pick| async move {
        let picks = [pick, "a"];
        before_complete(&["me/one"], picks, vec![recommend("me/one", "b")]).await
    };
    let (state, id) = one("c").await;
    let answer = accept(&state, &id, json!({})).await;
    assert_eq!(answer["ok"], false, "{answer}");
    assert_eq!(
        answer["conflicts"],
        json!([{ "rule_id": RULE, "options": [
            { "option": "c", "label": "c", "repos": ["me/one"] },
            { "option": "b", "label": "b", "repos": ["me/one"] },
        ] }])
    );
    let message = answer["message"].as_str().expect("a message");
    assert!(
        message.contains("\"c\" in me/one or \"b\" recommended for me/one"),
        "{message}"
    );
    let draft = state.draft.load(&id).expect("the draft");
    assert_eq!(draft["chosen"][format!("me/one\u{0}{RULE}")], "c");
    let project = state.projects.get(&id).expect("the project");
    assert!(project.ruleset.selections.is_empty(), "nothing is saved");

    // The answer, whichever it is, is what completing saves.
    for chosen in ["c", "b"] {
        let (state, id) = one("c").await;
        let answer = accept(&state, &id, json!({ "choices": { RULE: chosen } })).await;
        assert_eq!(answer["options"], json!({ RULE: chosen }), "{answer}");
        let mut draft = state.draft.load(&id).expect("the draft");
        draft["chosen"][format!("me/one\u{0}{RULE}")] = answer["options"][RULE].clone();
        post(
            &state,
            &format!("/api/onboard/draft?project_id={id}"),
            draft,
        )
        .await;
        let answer = post(&state, "/api/onboard/complete", json!({})).await;
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(saved(&state, &id).as_deref(), Some(chosen));
    }

    // At its default, or picked as recommended, there is nothing to ask.
    for pick in ["a", "b"] {
        let (state, id) = one(pick).await;
        let answer = accept(&state, &id, json!({})).await;
        assert_eq!(answer["options"], json!({ RULE: "b" }), "{pick}: {answer}");
    }
    // Set with Change, or inspected again with the option of the reviewer: that is the answer.
    let (state, id) = one("c").await;
    change(&state, &id, "me/one", "b").await;
    let answer = accept(&state, &id, json!({})).await;
    assert_eq!(answer["options"], json!({ RULE: "b" }), "{answer}");
}

/// The same for an option that is saved, unless the rule was inspected again with another one.
#[tokio::test]
async fn a_saved_option_that_differs_from_the_recommendation_is_asked_about() {
    let with = |operator_chosen: bool| {
        let mut rec = recommend("me/one", "b");
        rec.operator_chosen = operator_chosen;
        let (state, id) = state(&["me/one"], &["me/one"], vec![rec]);
        state.projects.set_rule_chosen_option(&id, RULE, "c");
        (state, id)
    };
    let (state, id) = with(false);
    let answer = accept(&state, &id, json!({})).await;
    assert_eq!(
        answer["conflicts"][0]["options"][0]["option"], "c",
        "{answer}"
    );
    assert_eq!(
        answer["conflicts"][0]["options"][1]["option"], "b",
        "{answer}"
    );
    assert_eq!(saved(&state, &id).as_deref(), Some("c"));
    let (state, id) = with(true);
    assert_eq!(accept(&state, &id, json!({})).await["accepted"], 1);
    assert_eq!(saved(&state, &id).as_deref(), Some("b"));
}
