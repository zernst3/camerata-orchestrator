//! The route table against the router, and what an address of a switched-off part answers.

use std::collections::{BTreeMap, BTreeSet};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use tower::ServiceExt;

use camerata_api_types::features::INTEGRATION_CONTRACT_RULE_ID;

use super::*;
use crate::AppState;

/// Every route pattern of the built router, read from its debug form (axum has no list).
fn router_paths() -> BTreeSet<String> {
    let text = format!("{:?}", crate::router(AppState::seeded()));
    let start = text.find("paths: {").expect("the router prints its paths") + "paths: {".len();
    let end = start + text[start..].find('}').expect("the map ends");
    // `RouteId(0): "/api/health", ...`; a pattern holds no quote.
    text[start..end]
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

#[test]
fn every_route_is_in_the_table_exactly_once_and_nothing_else_is() {
    let routes = router_paths();
    assert!(routes.len() > 150, "read {} routes", routes.len());
    let mut table = BTreeSet::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for (path, part) in ROUTE_TABLE {
        assert!(table.insert(path.to_string()), "{path} is listed twice");
        *counts.entry(format!("{part:?}")).or_default() += 1;
    }
    let missing: Vec<_> = routes.difference(&table).collect();
    let stale: Vec<_> = table.difference(&routes).collect();
    assert!(missing.is_empty(), "not decided on: {missing:?}");
    assert!(stale.is_empty(), "no such route: {stale:?}");
    println!("{counts:#?}");
}

fn off_state() -> AppState {
    let mut state = AppState::seeded();
    state.feature_flags = FeatureFlags::default();
    state
}

async fn send(state: AppState, method: Method, path: &str) -> (StatusCode, String) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("host", "127.0.0.1")
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .expect("request");
    let response = crate::router(state).oneshot(request).await.expect("answer");
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (status, String::from_utf8_lossy(&body).into_owned())
}

/// One concrete address per part that has addresses.
const ONE_PER_PART: [(Feature, &str); 10] = [
    (Feature::GovernedDevelopment, "/api/uows"),
    (Feature::DesignCanvas, "/api/projects/p1/designs"),
    (Feature::Routines, "/api/routines"),
    (
        Feature::ScheduledInspections,
        "/api/schedule/scheduler-entry",
    ),
    (Feature::CreateApp, "/api/apps"),
    (Feature::RepoGitWrites, "/api/projects/p1/git/commit"),
    (Feature::EmitRulesToRepos, "/api/projects/p1/emit-local"),
    (Feature::DeepSecurityReview, "/api/projects/p1/deep-report"),
    (Feature::RuleUpdates, "/api/projects/p1/rule-drift"),
    (Feature::CiGateSetup, "/api/onboard/ci-rules"),
];

#[tokio::test]
async fn a_switched_off_address_refuses_with_the_one_sentence_and_answers_when_on() {
    for (feature, path) in ONE_PER_PART {
        for method in [Method::GET, Method::POST, Method::DELETE, Method::PATCH] {
            let (status, body) = send(off_state(), method.clone(), path).await;
            assert_eq!(status, SWITCHED_OFF_STATUS, "{method} {path}: {body}");
            assert!(
                body.contains(SWITCHED_OFF_SENTENCE),
                "{method} {path}: {body}"
            );
        }
        let mut state = off_state();
        state.feature_flags.set(feature, true);
        let (_, body) = send(state, Method::GET, path).await;
        assert!(
            !body.contains(SWITCHED_OFF_SENTENCE),
            "{path} with {feature:?} on: {body}"
        );
    }
}

#[tokio::test]
async fn switching_one_part_on_opens_no_other() {
    let mut state = off_state();
    state.feature_flags.set(Feature::Routines, true);
    let (status, _) = send(state, Method::GET, "/api/uows").await;
    assert_eq!(status, SWITCHED_OFF_STATUS);
}

#[tokio::test]
async fn guessed_spellings_of_a_switched_off_address_run_nothing() {
    for path in [
        "/api/routines/",
        "/api/Routines",
        "/api//routines",
        "/api/routines%2F",
    ] {
        let (status, _) = send(off_state(), Method::GET, path).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
    }
    for (method, path) in [
        (Method::HEAD, "/api/routines"),
        (Method::OPTIONS, "/api/routines"),
        (Method::GET, "/api/routines?x=/api/health"),
        (Method::GET, "/api/uow/uow-anything"),
    ] {
        let (status, _) = send(off_state(), method.clone(), path).await;
        assert_eq!(status, SWITCHED_OFF_STATUS, "{method} {path}");
    }
}

/// The saved inspections, and adding a repository by its URL, are steps of version 1.
#[tokio::test]
async fn saved_inspections_and_add_by_url_are_not_refused_with_every_part_off() {
    for (method, path) in [
        (Method::GET, "/api/projects/none/inspection-history"),
        (Method::GET, "/api/projects/inspections"),
        (Method::POST, "/api/git/clone"),
        (Method::GET, "/api/git/clone/none"),
    ] {
        let (status, body) = send(off_state(), method.clone(), path).await;
        assert_ne!(status, SWITCHED_OFF_STATUS, "{method} {path}: {body}");
    }
}

#[tokio::test]
async fn version_one_addresses_answer_with_every_part_off() {
    for path in [
        "/api/health",
        "/api/projects",
        "/api/settings",
        "/api/feature-flags",
        "/api/rules",
        "/api/inspections",
        "/api/development/context",
        "/api/updates/check",
    ] {
        // The release check reaches the network; only the gate's answer is judged.
        if path == "/api/updates/check" {
            assert_eq!(part_of(path), Some(Part::V1));
            continue;
        }
        let (status, body) = send(off_state(), Method::GET, path).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
    }
}

fn due_routine(state: &AppState) -> String {
    let routine = state.routines.create(
        &serde_json::from_value(serde_json::json!({
            "name": "Nightly", "intent": "check", "prompt": "check",
            "schedule": "every 1m", "scope": "read",
        }))
        .expect("a routine request"),
    );
    state.routines.set_provisioned(&routine.id);
    state.routines.set_enabled(&routine.id, true);
    routine.id
}

#[tokio::test]
async fn a_saved_routine_is_not_fired_while_routines_are_off_and_stays_saved() {
    let state = off_state();
    let id = due_routine(&state);
    let before = serde_json::to_value(state.routines.list()).expect("json");
    assert!(crate::start_routine_scheduler(&state).is_none());
    let (status, _) = send(
        state.clone(),
        Method::POST,
        &format!("/api/routines/{id}/run"),
    )
    .await;
    assert_eq!(status, SWITCHED_OFF_STATUS);
    assert_eq!(
        serde_json::to_value(state.routines.list()).expect("json"),
        before
    );

    let mut on = state;
    on.feature_flags.set(Feature::Routines, true);
    let task = crate::start_routine_scheduler(&on).expect("it starts when on");
    tokio::task::yield_now().await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    task.abort();
}

/// #1808: what the assistant is told while everything is off, byte for byte as the code before the
/// comparisons of messages, settings, schedules, AI tools and stored data told it. Those are off
/// too, and a switch that is off changes no prompt.
#[test]
fn the_assistants_text_stays_as_it_was() {
    assert_eq!(
        assistant_note(&FeatureFlags::default()).as_deref(),
        Some(
            "These parts of Camerata are switched off in this version: governed development, \
             design canvas, routines, scheduled inspections, create app, repo git writes, emit \
             rules to repos, deep security review, walkthrough, rule updates, ci gate setup. Do \
             not offer them, and do not tell the user to open or use them. In this version an \
             inspection does not apply the rules written for these languages: C# (.NET), Go, \
             Java, Ruby, Rust. Code in them is still read under the general and the security \
             rules. Do not suggest adding a rule written for one of them."
        )
    );
}

#[test]
fn the_assistant_is_told_which_parts_are_off() {
    let note = assistant_note(&FeatureFlags::default()).expect("parts are off");
    for feature in Feature::ALL {
        // #1776, #1787, #1808: not parts of the app; the languages are named in a sentence of
        // their own.
        let named = note.contains(&feature.name().replace('_', " "));
        let of_the_app = !matches!(
            feature,
            Feature::CompareAppAndServer
                | Feature::CompareAppAndDatabase
                | Feature::CompareMessages
                | Feature::CompareSettings
                | Feature::CompareSchedules
                | Feature::CompareAiTools
                | Feature::CountStoredData
                | Feature::TraceOpenQuestions
                | Feature::TextPerPlace
                | Feature::ParkedLanguages
                | Feature::InspectChangedCode
                | Feature::InspectionAfterFixes
        );
        assert_eq!(named, of_the_app, "{note}");
    }
    for language in FeatureFlags::default().language_parking().languages() {
        assert!(note.contains(language.name), "{}: {note}", language.name);
    }
    let mut flags = FeatureFlags::all_on();
    assert_eq!(assistant_note(&flags), None);
    flags.set(Feature::ParkedLanguages, false);
    flags.rule_languages_on = vec!["go"];
    let one = assistant_note(&flags).expect("languages are off");
    assert!(one.contains("C# (.NET), Java, Ruby, Rust."), "{one}");
    assert!(!one.contains("These parts"), "{one}");
    flags.set(Feature::ParkedLanguages, true);
    flags.set(Feature::Routines, false);
    let note = assistant_note(&flags).expect("one is off");
    assert!(
        note.contains("routines") && !note.contains("design canvas"),
        "{note}"
    );
}

/// A route somebody added without giving it a part is refused, even with every part on.
#[tokio::test]
async fn an_address_nobody_decided_on_is_refused() {
    use axum::routing::get;
    let app = axum::Router::new()
        .route("/api/new-thing", get(|| async { "ran" }))
        .route("/api/health", get(|| async { "ran" }))
        .layer(axum::middleware::from_fn_with_state(
            FeatureFlags::all_on(),
            gate,
        ));
    for (path, status) in [
        ("/api/new-thing", SWITCHED_OFF_STATUS),
        ("/api/health", StatusCode::OK),
    ] {
        let request = Request::get(path).body(Body::empty()).expect("request");
        let answer = app.clone().oneshot(request).await.expect("answer");
        assert_eq!(answer.status(), status, "{path}");
    }
}

async fn checkout(state: &AppState, branch: &str, create: bool) -> (StatusCode, serde_json::Value) {
    let body = serde_json::json!({ "repo": "acme/app", "branch": branch, "create": create });
    let request = Request::post("/api/projects/p1/git/checkout")
        .header("host", "127.0.0.1")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("request");
    let answer = crate::router(state.clone())
        .oneshot(request)
        .await
        .expect("answer");
    let status = answer.status();
    let body = axum::body::to_bytes(answer.into_body(), usize::MAX)
        .await
        .expect("body");
    (status, serde_json::from_slice(&body).expect("json"))
}

/// Choosing the branch to inspect is version 1; creating one is not, and a "branch" that git would
/// read as an option or a file changes nothing.
#[tokio::test]
async fn with_git_writes_off_a_branch_can_be_chosen_and_nothing_else_done() {
    use crate::test_git::{commit_all, git, write_file};
    let folder = tempfile::tempdir().expect("tempdir");
    let repo = folder.path();
    git(repo, &["init", "-q", "-b", "main"]);
    write_file(repo, "a.txt", "one\n");
    commit_all(repo, "one");
    git(repo, &["branch", "release"]);
    write_file(repo, "a.txt", "an edit nobody committed\n");
    let state = off_state();
    state
        .settings
        .set_repo_path("acme/app", Some(repo.to_string_lossy().into_owned()));

    let (status, answer) = checkout(&state, "new-one", true).await;
    assert_eq!(status, SWITCHED_OFF_STATUS, "{answer}");
    for name in ["a.txt", ".", "--detach", "-f", "new-one"] {
        let (status, answer) = checkout(&state, name, false).await;
        assert_eq!(status, StatusCode::OK, "{name}: {answer}");
        assert_eq!(answer["ok"], false, "{name}: {answer}");
    }
    let edited = std::fs::read_to_string(repo.join("a.txt")).expect("the file");
    assert_eq!(edited, "an edit nobody committed\n");

    let (_, answer) = checkout(&state, "release", false).await;
    assert_eq!(answer["ok"], true, "{answer}");
    let now = crate::workspace::list_branches(repo).await.expect("git");
    assert_eq!(now.current, "release");
    assert_eq!(now.branches.len(), 2, "no branch was created: {now:?}");
}

#[test]
fn the_integration_contract_is_withheld_while_governed_development_is_off() {
    use crate::onboard::ScanReport;
    let repos = ["me/api".to_string(), "me/web".to_string()];
    let proposed = |flags: &FeatureFlags| -> Vec<String> {
        let mut report = ScanReport::gated(&repos);
        report.proposed_rules = crate::onboard::propose_rules(&[], &repos);
        // The library's rule of the same id, for one repository.
        let mut library = report.proposed_rules[0].clone();
        library.id = INTEGRATION_CONTRACT_RULE_ID.to_string();
        library.scope = "repo-local".to_string();
        report.proposed_rules.push(library);
        withhold_integration_contract(flags, &mut report);
        report
            .proposed_rules
            .into_iter()
            .filter(|r| r.id == INTEGRATION_CONTRACT_RULE_ID)
            .map(|r| r.scope)
            .collect()
    };
    assert_eq!(proposed(&FeatureFlags::default()), ["repo-local"]);
    assert_eq!(
        proposed(&FeatureFlags::all_on()),
        ["cross-repo", "repo-local"]
    );
}
