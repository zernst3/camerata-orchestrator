//! The steps of an inspection that could bring a parked rule back, and what is kept for a project
//! that has saved one (#1787). The whole path over sample apps is in
//! `tests/parked_languages_e2e.rs`.

use axum::extract::{Path, Query, State};
use axum::response::IntoResponse;

use super::*;
use crate::cockpit_resume_tests::{app_rig, audit_request, body_json, finished};
use crate::feature_flags::FeatureFlags;
use crate::project::RuleSelection;

const GO_RULE: &str = "GO-HANDLER-SERVICE-REPOSITORY-1";
const GENERAL: &str = "ARCH-DEAD-CODE-1";

fn all_off() -> LanguageParking {
    LanguageParking::all_but::<&str>(&[])
}

fn library(rules: &[(&str, &str)]) -> RuleSet {
    let mut set = RuleSet::default();
    for (id, domain) in rules {
        set.push(camerata_rules::bare_rule(id, domain));
    }
    set.parked_by(all_off())
}

fn picked(id: &str, repos: &[&str]) -> SelectedRule {
    SelectedRule {
        id: id.to_string(),
        directive: "d".to_string(),
        repos: repos.iter().map(|r| (*r).to_string()).collect(),
    }
}

fn finding(rule: &str) -> Finding {
    Finding {
        rule_id: rule.to_string(),
        ..Finding::default()
    }
}

/// Semgrep runs its whole rule file once one selected rule needs it, so it also reports for the
/// Ruby rule: that finding goes, the general one stays.
#[test]
fn a_tool_that_runs_for_another_rule_reports_nothing_for_a_parked_one() {
    let corpus = library(&[
        ("RUBY-AVOID-EVAL-SEND-1", "ruby"),
        ("SEC-NO-SSRF-1", "universal"),
    ]);
    let of_ruby = "camerata.security.taint-ruby-eval-send";
    assert_eq!(
        crate::external_tool_floor_category(of_ruby),
        Some("RUBY-AVOID-EVAL-SEND-1"),
        "the premise: Semgrep's own id stands for the Ruby rule"
    );
    let all = || {
        vec![
            finding(of_ruby),
            finding("RUBY-AVOID-EVAL-SEND-1"),
            finding("SEC-NO-SSRF-1"),
            finding("not.a.library.rule"),
        ]
    };
    let mut kept = all();
    drop_tool_findings(&mut kept, Some(&corpus));
    let ids: Vec<&str> = kept.iter().map(|f| f.rule_id.as_str()).collect();
    assert_eq!(ids, ["SEC-NO-SSRF-1", "not.a.library.rule"]);

    let mut on = all();
    drop_tool_findings(
        &mut on,
        Some(&corpus.clone().parked_by(LanguageParking::none())),
    );
    assert_eq!(on.len(), 4, "with the language on nothing is dropped");
}

/// A finding under a name the model made up is never filed under a parked rule.
#[test]
fn a_made_up_id_is_not_fitted_to_a_parked_rule() {
    let corpus = library(&[
        ("GO-CONTEXT-IGNORED-CALLS-1", "go"),
        ("ARCH-UNBOUNDED-QUERY-1", "api-layer"),
    ]);
    let fit = |id: &str, corpus: &RuleSet| {
        let mut row = finding(id);
        row.detail = "Context ignored calls".to_string();
        let invented = crate::rule_fit::invented_ids(&[row]);
        let shown: Vec<String> = crate::rule_fit::shortlist::RuleWords::of(corpus)
            .shortlist(&invented[0], &[], false)
            .iter()
            .map(|r| r.id_str().to_string())
            .collect();
        let fitted = crate::rule_fit::engine_fit(&invented[0], corpus, &[], None);
        (fitted.map(|(rule, _)| rule), shown)
    };
    let id = "AI-GO-CONTEXT-IGNORED-CALLS";
    assert_eq!(fit(id, &corpus), (None, Vec::new()));
    let on = corpus.clone().parked_by(LanguageParking::none());
    let (fitted, shown) = fit(id, &on);
    assert_eq!(fitted.as_deref(), Some("GO-CONTEXT-IGNORED-CALLS-1"));
    assert_eq!(shown, ["GO-CONTEXT-IGNORED-CALLS-1"]);
}

/// One line per language, in the table's order, for the repository the rule is saved for.
#[test]
fn what_was_not_run_is_said_per_language_and_repository() {
    let corpus = library(&[("GO-A-1", "go"), ("GO-B-1", "go:gin"), ("RUBY-A-1", "ruby")]);
    let selected = [
        picked("GO-B-1", &["me/api"]),
        picked("RUBY-A-1", &[]),
        picked("GO-A-1", &["me/api"]),
        picked("GO-A-1", &["me/api"]),
        picked("MY-OWN-1", &[]),
    ];
    let parked = ParkedRules::of_run(&selected, Some(&corpus));
    assert_eq!(
        parked.not_run_lines("me/api"),
        [
            "Go: 2 selected rules were not run, because the rules for Go were not applied in this \
             inspection: GO-A-1, GO-B-1.",
            "Ruby: 1 selected rule was not run, because the rules for Ruby were not applied in this \
             inspection: RUBY-A-1.",
        ]
    );
    assert_eq!(
        parked.not_run_lines("me/web"),
        ["Ruby: 1 selected rule was not run, because the rules for Ruby were not applied in this \
             inspection: RUBY-A-1."]
    );
    assert!(ParkedRules::of_run(&selected, None).is_none());
}

/// The whole job of a project that saved a Go rule before the switch: the scan does not propose
/// it, the inspection does not run it and says so, the project still has it, and a resume of the
/// run leaves out the same languages although they were switched on since.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_saved_project_keeps_its_rule_and_its_run_keeps_the_setting_it_started_with() {
    if !camerata_test_env::python3_on_path_for("a_saved_project_keeps_its_rule") {
        return;
    }
    // The group review answers with a 503: the first run ends incomplete and can be resumed.
    let rig = app_rig("down", false);
    let mut state = rig.state.clone();
    state.feature_flags = FeatureFlags::default();
    state.projects.update(&rig.project_id, |p| {
        p.ruleset.selections = [GO_RULE, GENERAL]
            .map(|rule| RuleSelection {
                rule_id: rule.to_string(),
                repos: vec!["acme/one".to_string()],
                ..Default::default()
            })
            .to_vec();
    });
    let saved = || {
        let project = state.projects.get(&rig.project_id).expect("the project");
        let rules = project.ruleset.selections.into_iter();
        rules.map(|s| s.rule_id).collect::<Vec<_>>()
    };

    let mut request = audit_request();
    request.run_deterministic = true;
    let options = crate::AuditJobOptions::default();
    let job = crate::start_audit_job(&state, request, options).await;
    let job = finished(&state, &job).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    let first = state.get_last_scan(&rig.project_id).expect("the scan");
    let record = first.ledger.parked_rules().clone();
    assert_eq!(record.parking(), all_off());
    assert_eq!(
        record.not_run,
        [ParkedRule {
            rule_id: GO_RULE.to_string(),
            language: "go".to_string(),
            repos: vec!["acme/one".to_string()],
        }],
        "the report says which saved rule was not run"
    );
    assert_eq!(saved(), [GO_RULE, GENERAL], "the project keeps its choice");

    // Every language is switched on; what remains of the run still leaves the same ones out.
    state.feature_flags.parked_languages = true;
    let run_id = first.run_id.clone().expect("a saved run");
    assert_eq!(
        crate::run_store::languages_parked_in(&run_id),
        Some(all_off())
    );
    std::fs::remove_file(&rig.outage_flag).expect("the outage ends");
    let resume = crate::run_resume_start(
        State(state.clone()),
        Path(run_id.clone()),
        Query(crate::ResumeQuery::default()),
    )
    .await
    .into_response();
    let answer = body_json(resume).await;
    let job = answer["job_id"]
        .as_str()
        .unwrap_or_else(|| panic!("{answer}"));
    let job = finished(&state, job).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    let second = state.get_last_scan(&rig.project_id).expect("the scan");
    assert_eq!(second.run_id.as_deref(), Some(run_id.as_str()));
    assert_eq!(second.ledger.parked_rules(), &record);
}

/// Another option can be tried only for a rule an inspection runs.
#[tokio::test]
async fn another_option_of_a_parked_rule_is_not_tried() {
    let mut state = crate::AppState::seeded();
    state.feature_flags = FeatureFlags::default();
    let (corpus, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let parked = corpus.clone().parked_by(all_off());
    let rule = corpus
        .iter()
        .find(|r| parked.parked_language(r).is_some() && r.options.len() > 1)
        .expect("a parked rule with options");
    let project = state.projects.create("Acme", vec!["me/api".to_string()]);
    let body = serde_json::json!({
        "overrides": [{ "rule_id": rule.id_str(), "chosen_option_id": rule.options[0].id }],
    });
    let request = axum::http::Request::post(format!(
        "/api/projects/{}/rescan-alternatives",
        project.expect("a project").id
    ))
    .header("host", "127.0.0.1")
    .header("content-type", "application/json")
    .body(axum::body::Body::from(body.to_string()))
    .expect("a request");
    let answer = tower::ServiceExt::oneshot(crate::router(state), request)
        .await
        .expect("an answer");
    let answer = body_json(answer).await;
    assert_eq!(answer["ok"], false, "{answer}");
    let text = answer.to_string();
    assert!(text.contains("are switched off in inspections"), "{text}");
}
