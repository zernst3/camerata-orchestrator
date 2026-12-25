//! The inspection screen with every switched-off part off: a step of version 1 must not call, name
//! or promise one of them.

use super::*;
use crate::features::{provide_only, Feature};

fn render(app: fn() -> Element) -> String {
    let mut vdom = VirtualDom::new(app);
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

fn convention() -> FindingView {
    serde_json::from_value(serde_json::json!({
        "repo": "me/api", "path": "src/lib.rs", "line": 7, "rule_id": "API-VERSIONING-1",
        "severity": "info", "snippet": "s", "detail": "d", "status": "active",
        "kind": "convention_observed", "convention_option_id": "versioned",
        "convention_label": "URI-versioned endpoints",
    }))
    .expect("a finding")
}

/// The panel with its one convention opened, and the dialog its button raises.
fn adoption(on: &[Feature]) -> Element {
    provide_only(on);
    let findings = vec![convention()];
    let mut model = AdoptionModel::default();
    let all = adoptable_conventions(&findings);
    model.mark_opened(&all[0].key());
    let plan = CommitPlan::conventions(&all, &model, "me/api");
    rsx! {
        ConventionsPanel { findings, model }
        ConventionCommitDialog {
            plan,
            typed: "me/api".to_string(),
            on_typed: |_| {},
            on_cancel: |_| {},
            on_review_unopened: |_| {},
            on_commit: |_| {},
        }
    }
}

#[test]
fn adopting_a_convention_promises_no_write_into_the_repository_while_that_is_off() {
    let off = render(|| adoption(&[]));
    for promise in [
        "AGENTS.md",
        "Writes ",
        "Write 1",
        "Write to",
        "You are writing",
    ] {
        assert!(!off.contains(promise), "{promise}: {off}");
    }
    assert!(off.contains("Save 1 to this project"), "{off}");
    assert!(
        off.contains("Nothing is written to the repository."),
        "{off}"
    );
    let on = render(|| adoption(&Feature::ALL));
    assert!(
        on.contains("AGENTS.md") && on.contains("Write 1 into me/api"),
        "{on}"
    );
}

/// The ruleset is saved, the emit route (refused while it is off) is not called, and the toast
/// reports a success.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn adopting_a_convention_saves_the_rule_and_calls_no_refused_route() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    let ruleset = "/api/projects/proj-1/ruleset";
    for (verb, answer) in [
        (
            "GET",
            serde_json::json!({ "ok": true, "ruleset": {
                "selections": [], "cross_repo": [], "process": [], "custom": [],
            }}),
        ),
        ("POST", serde_json::json!({ "ok": true })),
    ] {
        Mock::given(method(verb))
            .and(path(ruleset))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
            .mount(&server)
            .await;
    }
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let adopted = AdoptedRule {
        rule_id: "API-VERSIONING-1".to_string(),
        option_id: "versioned".to_string(),
        label: "URI-versioned endpoints".to_string(),
        opened: true,
    };
    let done = commit_adoptions(
        &AppFolder::default(),
        "proj-1",
        "me/api",
        &[adopted],
        &Default::default(),
        &[],
        false,
    )
    .await;
    let message = done.expect("saved");
    assert_eq!(message, "Saved 1 to this project's rules for me/api.");
    let calls: Vec<String> = server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .map(|r| format!("{} {}", r.method, r.url.path()))
        // Which data folder the server is on is asked before each request.
        .filter(|call| call != "GET /api/health")
        .collect();
    assert_eq!(calls, [format!("GET {ruleset}"), format!("POST {ruleset}")]);
}

fn intro(on: &[Feature]) -> Element {
    provide_only(on);
    rsx! { super::scan_results::QueueIntro {} }
}

#[test]
fn the_queue_intro_names_process_only_when_it_is_offered() {
    assert!(!render(|| intro(&[])).contains("Process"));
    assert!(render(|| intro(&Feature::ALL)).contains("Process the ignored"));
}

/// A saved report with the engine's contract for the set of repositories, and the library's rule
/// of the same id for one repository.
fn proposals(on: &[Feature]) -> Element {
    provide_only(on);
    let rule = |scope: &str| {
        serde_json::json!({
            "id": "INTEGRATION-API-CONTRACT-1", "title": "t", "kind": "review", "scope": scope,
            "placement": "", "finding_count": 0, "recommended": true,
        })
    };
    let report: ScanReportView = serde_json::from_value(serde_json::json!({
        "files_scanned": 0, "findings": [], "gated": false,
        "proposed_rules": [rule("cross-repo"), rule("repo-local")],
    }))
    .expect("a report");
    let scopes: Vec<String> = report
        .without_switched_off_proposals()
        .proposed_rules
        .into_iter()
        .map(|r| r.scope)
        .collect();
    rsx! { {scopes.join(" and ")} }
}

#[test]
fn the_integration_contract_is_proposed_only_with_governed_development() {
    assert_eq!(render(|| proposals(&[])), "repo-local");
    assert_eq!(
        render(|| proposals(&[Feature::GovernedDevelopment])),
        "cross-repo and repo-local"
    );
}

/// The proposals drawn for a report of an older version, with the languages of `parking` off
/// (#1787).
fn proposed_domains(parking: crate::features::LanguageParking) -> Element {
    crate::features::provide_parking(parking);
    let rule = |domain: &str| {
        serde_json::json!({
            "id": format!("{domain}-1"), "title": "t", "kind": "review", "scope": "repo-local",
            "domain": domain, "placement": "", "finding_count": 0, "recommended": true,
        })
    };
    let rules = ["go:gin", "rust", "javascript:react", "universal"].map(rule);
    let report: ScanReportView = serde_json::from_value(serde_json::json!({
        "files_scanned": 0, "findings": [], "gated": false, "proposed_rules": rules,
    }))
    .expect("a report");
    let count = report.shown_proposal_count();
    let shown = report.without_switched_off_proposals().proposed_rules;
    assert_eq!(shown.len(), count);
    let domains: Vec<String> = shown.into_iter().map(|r| r.domain).collect();
    rsx! { {domains.join(" and ")} }
}

#[test]
fn a_rule_of_a_language_that_is_off_is_not_offered_from_an_older_draft() {
    use crate::features::LanguageParking;
    assert_eq!(
        render(|| proposed_domains(LanguageParking::all_but::<&str>(&[]))),
        "javascript:react and universal"
    );
    assert_eq!(
        render(|| proposed_domains(LanguageParking::all_but(&["go"]))),
        "go:gin and javascript:react and universal"
    );
}

#[test]
fn an_onboarded_repository_is_not_sent_to_a_part_that_is_off() {
    let off = super::repo_picker::already_onboarded_sentence("me/api", "Acme", false);
    assert!(!off.contains("workspace"), "{off}");
    assert!(off.contains("Reset onboarding"), "{off}");
    let on = super::repo_picker::already_onboarded_sentence("me/api", "Acme", true);
    assert!(on.contains("add it to your workspace"), "{on}");
}

fn wire_ci_step(on: &[Feature]) -> Element {
    provide_only(on);
    let rule = CiRuleItem {
        id: "RUST-1".to_string(),
        title: "t".to_string(),
        enforcement: "mechanical".to_string(),
        linter: None,
    };
    rsx! {
        super::scan_results::WireCiStep {
            repos: vec!["me/api".to_string()],
            rules: vec![rule],
            hint: "a hint",
        }
    }
}

#[test]
fn the_step_that_wires_rules_into_ci_is_gone_while_ci_gate_setup_is_off() {
    let every_other: fn() -> Element = || {
        let others: Vec<Feature> = Feature::ALL
            .into_iter()
            .filter(|f| *f != Feature::CiGateSetup)
            .collect();
        wire_ci_step(&others)
    };
    let off = render(every_other);
    assert!(!off.contains("into CI") && !off.contains("a hint"), "{off}");
    let on = render(|| wire_ci_step(&[Feature::CiGateSetup]));
    assert!(
        on.contains("Optional: wire CI rules into CI") && on.contains("a hint"),
        "{on}"
    );
    // The screen draws the step in two places, and never the panel by itself.
    let source = include_str!("scan_results.rs");
    let screen = &source[source.find("fn ScanResults(").expect("the screen")..];
    let screen = &screen[..screen.find("fn WireCiStep(").expect("the step")];
    assert_eq!(screen.matches("WireCiStep {").count(), 2);
    assert!(!screen.contains("CiRulesPanel {"));
}

fn choose_rules(on: &[Feature]) -> Element {
    provide_only(on);
    rsx! { super::scan_results::ChooseRulesIntro {} }
}

#[test]
fn choosing_rules_names_the_governance_pr_only_when_rules_can_be_written() {
    let off = render(|| choose_rules(&[]));
    assert!(off.contains("you own the final set."), "{off}");
    let on = render(|| choose_rules(&[Feature::EmitRulesToRepos]));
    assert!(
        on.contains("the final set (arming generates the governance PR)."),
        "{on}"
    );
    let source = include_str!("scan_results.rs");
    assert_eq!(source.matches("arming generates").count(), 1);
    assert!(source.contains("ChooseRulesIntro {}"));
}
