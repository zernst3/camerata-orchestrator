//! What **Complete onboarding** keeps, saves and removes, over the real routes with every part of
//! [`crate::feature_gate::Feature`] switched off (version 1).

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use camerata_api_types::features::INTEGRATION_CONTRACT_RULE_ID as CONTRACT;
use camerata_rules::merged_ids::current_id;

use crate::feature_flags::FeatureFlags;
use crate::project::{ProjectRuleset, RuleSelection};
use crate::AppState;

/// The key the app saves the ticks of a one-repository scan under.
const ONE: &str = "\u{0}__single_repo__";

struct Rig {
    state: AppState,
    project: String,
}

/// A project of `repos` with every part off.
fn rig(repos: &[&str]) -> Rig {
    let mut state = AppState::seeded();
    state.feature_flags = FeatureFlags::default();
    let repos = repos.iter().map(|r| (*r).to_string()).collect();
    let project = state.projects.create("Acme", repos).expect("a project").id;
    state.projects.set_active(&project);
    Rig { state, project }
}

impl Rig {
    async fn post(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        let request = Request::post(uri)
            .header("host", "127.0.0.1")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("a request");
        let answer = crate::router(self.state.clone())
            .oneshot(request)
            .await
            .expect("an answer");
        let status = answer.status();
        let bytes = answer.into_body().collect().await.expect("a body");
        let body = serde_json::from_slice(&bytes.to_bytes()).unwrap_or(Value::Null);
        (status, body)
    }

    async fn save_draft(&self, draft: Value) {
        let (_, answer) = self
            .post(
                &format!("/api/onboard/draft?project_id={}", self.project),
                draft,
            )
            .await;
        assert_eq!(answer["ok"], true, "{answer}");
    }

    async fn complete(&self) -> Value {
        self.post("/api/onboard/complete", json!({})).await.1
    }

    async fn completed(&self) {
        let answer = self.complete().await;
        assert_eq!(answer["ok"], true, "{answer}");
    }

    fn save_rules(&self, change: impl Fn(&mut ProjectRuleset)) {
        let saved = self
            .state
            .projects
            .update(&self.project, |p| change(&mut p.ruleset));
        assert!(saved.is_some());
    }

    fn rules(&self) -> ProjectRuleset {
        let project = self.state.projects.get(&self.project);
        project.expect("the project").ruleset
    }

    /// What the app does on **Adopt**: read the saved rules, add one, write them back.
    async fn adopt(&self, rule: &str, option: &str, repo: &str) {
        let mut rules = self.rules();
        rules.selections.push(saved(rule, option, &[repo]));
        let uri = format!("/api/projects/{}/ruleset", self.project);
        let (_, answer) = self.post(&uri, json!(rules)).await;
        assert_eq!(answer["ok"], true, "{answer}");
    }
}

fn saved(rule: &str, option: &str, repos: &[&str]) -> RuleSelection {
    RuleSelection {
        rule_id: rule.to_string(),
        chosen_option: Some(option.to_string()),
        repos: repos.iter().map(|r| (*r).to_string()).collect(),
        ..Default::default()
    }
}

/// A rule the scan proposes, with the options `loose` (the default) and `strict`.
fn proposed(id: &str) -> Value {
    json!({
        "id": id, "scope": "repo-local", "default_option": "loose",
        "options": [
            { "id": "loose", "label": "Loose", "directive": "a" },
            { "id": "strict", "label": "Strict", "directive": "b" },
        ],
    })
}

fn draft(repos: &[&str], rules: &[Value], ticks: Value, chosen: Value) -> Value {
    json!({
        "scan": { "repos": repos, "proposed_rules": rules },
        "repo_selection": ticks, "chosen": chosen,
    })
}

/// `rule|option|repo,repo` for each entry, sorted.
fn lines(list: &[RuleSelection]) -> Vec<String> {
    let mut out: Vec<String> = list
        .iter()
        .map(|s| {
            let option = s.chosen_option.as_deref().unwrap_or("none");
            format!("{}|{option}|{}", s.rule_id, s.repos.join(","))
        })
        .collect();
    out.sort();
    out
}

/// A screen may hold a draft of a project this server does not have, or does not have open: it was
/// made for a server that was on this address before.
#[tokio::test]
async fn a_draft_of_another_project_is_refused_and_replaces_nothing() {
    let rig = rig(&["me/api"]);
    let other = rig.state.projects.create("Other", vec![]).expect("one");
    rig.state.projects.set_active(&rig.project);
    let ours = json!({ "viewed_repo": "ours" });
    rig.save_draft(ours.clone()).await;
    for id in ["nobody-has-this-one", &other.id, ""] {
        let uri = format!("/api/onboard/draft?project_id={id}");
        let (status, answer) = rig.post(&uri, json!({ "viewed_repo": "theirs" })).await;
        assert_eq!(status, StatusCode::CONFLICT, "{id}: {answer}");
        assert_eq!(answer["code"], camerata_api_types::DRAFT_OF_ANOTHER_PROJECT);
        assert_eq!(rig.state.draft.load(&rig.project), Some(ours.clone()));
        assert_eq!(rig.state.draft.load(id).filter(|_| id != rig.project), None);
    }
    let (status, _) = rig.post("/api/onboard/draft", json!({})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "the project is not named");
    assert_eq!(rig.state.draft.load(&rig.project), Some(ours));
}

/// An inspection is the project's the screen shows, whichever one another window opened since. With a
/// project the server does not have, or with none named while one is open, nothing paid starts.
#[tokio::test]
async fn an_inspection_belongs_to_the_project_the_start_names() {
    let rig = rig(&["me/api"]);
    let other = rig.state.projects.create("Other", vec![]).expect("one");
    rig.state.projects.set_active(&other.id);
    let body = json!({ "repos": ["me/api"], "rules": [], "run_ai_review": false });
    let start = |id: &str| format!("/api/onboard/audit/start?project_id={id}");
    let (_, answer) = rig.post(&start(&rig.project), body.clone()).await;
    let job = answer["job_id"].as_str().expect("a job");
    let job = rig.state.jobs.get(job).expect("the job");
    assert_eq!(job.project_id.as_deref(), Some(rig.project.as_str()));
    for id in ["nobody-has-this-one", ""] {
        let (status, answer) = rig.post(&start(id), body.clone()).await;
        assert_eq!(status, StatusCode::CONFLICT, "{id}: {answer}");
        assert!(answer["job_id"].is_null(), "{id}: {answer}");
        assert!(answer["error"].is_string(), "{id}: {answer}");
    }
}

/// **Start over** on a screen whose project is no longer the open one drops nothing.
#[tokio::test]
async fn only_the_named_project_is_started_over() {
    let rig = rig(&["me/api"]);
    let ours = json!({ "viewed_repo": "ours" });
    rig.save_draft(ours.clone()).await;
    for id in ["nobody-has-this-one", ""] {
        let uri = format!("/api/onboard/draft/clear?project_id={id}");
        let (status, answer) = rig.post(&uri, json!({})).await;
        assert_eq!(status, StatusCode::CONFLICT, "{id}: {answer}");
        assert_eq!(answer["code"], camerata_api_types::DRAFT_OF_ANOTHER_PROJECT);
        assert_eq!(rig.state.draft.load(&rig.project), Some(ours.clone()));
    }
    let named = format!("/api/onboard/draft/clear?project_id={}", rig.project);
    for uri in [named.as_str(), "/api/onboard/draft/clear"] {
        rig.save_draft(ours.clone()).await;
        let (_, answer) = rig.post(uri, json!({})).await;
        assert_eq!(answer["ok"], true, "{uri}: {answer}");
        assert_eq!(rig.state.draft.load(&rig.project), None, "{uri}");
    }
}

#[tokio::test]
async fn complete_keeps_a_saved_rule_the_draft_does_not_know() {
    let rig = rig(&["me/api"]);
    rig.save_rules(|r| r.selections = vec![saved("OTHER-1", "strict", &["me/api"])]);
    let rules = [proposed("RULE-A")];
    rig.save_draft(draft(
        &["me/api"],
        &rules,
        json!({ ONE: ["RULE-A"] }),
        json!({}),
    ))
    .await;
    rig.completed().await;
    assert_eq!(
        lines(&rig.rules().selections),
        ["OTHER-1|strict|me/api", "RULE-A|loose|me/api"]
    );
}

#[tokio::test]
async fn an_adoption_made_beside_an_open_draft_survives_complete() {
    let rig = rig(&["me/api"]);
    // RULE-B is on the list and not ticked; RULE-C is ticked at its default.
    let rules = [proposed("RULE-A"), proposed("RULE-B"), proposed("RULE-C")];
    let chosen = json!({ "me/api\u{0}RULE-B": "loose", "me/api\u{0}RULE-C": "loose" });
    let ticks = json!({ ONE: ["RULE-A", "RULE-C"] });
    rig.save_draft(draft(&["me/api"], &rules, ticks, chosen))
        .await;
    rig.adopt("RULE-B", "strict", "me/api").await;
    rig.adopt("RULE-C", "strict", "me/api").await;
    let open = rig.state.draft.load(&rig.project).expect("the draft");
    assert_eq!(
        open["repo_selection"][ONE],
        json!(["RULE-A", "RULE-C", "RULE-B"]),
        "the adoption is ticked in the draft"
    );
    assert_eq!(open["chosen"]["me/api\u{0}RULE-B"], "strict");
    rig.completed().await;
    assert_eq!(
        lines(&rig.rules().selections),
        [
            "RULE-A|loose|me/api",
            "RULE-B|strict|me/api",
            "RULE-C|strict|me/api"
        ]
    );
}

#[tokio::test]
async fn complete_removes_a_saved_rule_the_user_unticked() {
    let rig = rig(&["me/api", "me/web"]);
    rig.save_rules(|r| {
        r.selections = vec![
            saved("RULE-A", "loose", &["me/api"]),
            saved("RULE-B", "loose", &["me/api", "me/web"]),
        ];
    });
    let rules = [proposed("RULE-A"), proposed("RULE-B")];
    // The scan read one of the project's two repositories.
    rig.save_draft(draft(
        &["me/api"],
        &rules,
        json!({ ONE: ["RULE-A"] }),
        json!({}),
    ))
    .await;
    rig.completed().await;
    assert_eq!(
        lines(&rig.rules().selections),
        ["RULE-A|loose|me/api", "RULE-B|loose|me/web"],
        "the repository the scan did not read keeps its rule"
    );
}

#[tokio::test]
async fn complete_saves_the_option_that_was_picked_under_the_real_repository() {
    let rig = rig(&[]);
    let rules = [proposed("RULE-A"), proposed("RULE-B")];
    let chosen = json!({ "me/api\u{0}RULE-A": "strict", "me/api\u{0}RULE-B": "loose" });
    rig.save_draft(draft(
        &["me/api"],
        &rules,
        json!({ ONE: ["RULE-A", "RULE-B"] }),
        chosen,
    ))
    .await;
    rig.completed().await;
    assert_eq!(
        lines(&rig.rules().selections),
        ["RULE-A|strict|me/api", "RULE-B|loose|me/api"]
    );
}

#[tokio::test]
async fn complete_keeps_the_saved_option_of_a_rule_the_draft_has_no_pick_for() {
    let rig = rig(&["me/api"]);
    rig.save_rules(|r| r.selections = vec![saved("RULE-A", "strict", &["me/api"])]);
    let ticks = json!({ ONE: ["RULE-A"] });
    rig.save_draft(draft(&["me/api"], &[proposed("RULE-A")], ticks, json!({})))
        .await;
    rig.completed().await;
    assert_eq!(lines(&rig.rules().selections), ["RULE-A|strict|me/api"]);
}

#[tokio::test]
async fn a_different_pick_per_repository_is_asked_about_and_never_decided() {
    let rig = rig(&["me/api", "me/web"]);
    rig.save_rules(|r| r.selections = vec![saved("RULE-A", "loose", &["me/api"])]);
    let ticks = json!({ "me/api": ["RULE-A"], "me/web": ["RULE-A"] });
    let mut open = draft(
        &["me/api", "me/web"],
        &[proposed("RULE-A")],
        ticks,
        json!({ "me/api\u{0}RULE-A": "strict", "me/web\u{0}RULE-A": "loose" }),
    );
    rig.save_draft(open.clone()).await;
    let answer = rig.complete().await;
    assert_eq!(answer["ok"], false, "{answer}");
    let message = answer["message"].as_str().expect("a message");
    for part in ["RULE-A", "Strict", "me/api", "Loose", "me/web"] {
        assert!(message.contains(part), "{part} is not in: {message}");
    }
    assert_eq!(
        answer["conflicts"],
        json!([{ "rule_id": "RULE-A", "options": [
            { "option": "strict", "label": "Strict", "repos": ["me/api"] },
            { "option": "loose", "label": "Loose", "repos": ["me/web"] },
        ] }])
    );
    assert_eq!(lines(&rig.rules().selections), ["RULE-A|loose|me/api"]);
    assert!(
        rig.state.draft.load(&rig.project).is_some(),
        "the draft stays"
    );

    // The user chose one option for both.
    open["chosen"]["me/web\u{0}RULE-A"] = json!("strict");
    rig.save_draft(open).await;
    rig.completed().await;
    assert_eq!(
        lines(&rig.rules().selections),
        ["RULE-A|strict|me/api,me/web"]
    );
}

#[tokio::test]
async fn a_rule_for_the_whole_project_stays_one_while_it_is_ticked_everywhere() {
    let rig = rig(&["me/api", "me/web"]);
    rig.save_rules(|r| {
        r.selections = vec![
            saved("RULE-A", "loose", &[]),
            saved("RULE-B", "loose", &[]),
            saved("RULE-C", "loose", &[]),
        ];
    });
    let rules = [proposed("RULE-A"), proposed("RULE-B"), proposed("RULE-C")];
    let ticks = json!({ "me/api": ["RULE-A", "RULE-B"], "me/web": ["RULE-A"] });
    rig.save_draft(draft(&["me/api", "me/web"], &rules, ticks, json!({})))
        .await;
    rig.completed().await;
    assert_eq!(
        lines(&rig.rules().selections),
        ["RULE-A|loose|", "RULE-B|loose|me/api"]
    );
}

/// A repository the scan did not read keeps its option, unless the user chose one for all.
#[tokio::test]
async fn an_option_that_differs_from_a_repository_outside_the_scan_is_asked_about_too() {
    let rig = rig(&["me/api", "me/web"]);
    rig.save_rules(|r| r.selections = vec![saved("RULE-A", "loose", &["me/web"])]);
    let ticks = json!({ ONE: ["RULE-A"] });
    let chosen = json!({ "me/api\u{0}RULE-A": "strict" });
    let mut open = draft(&["me/api"], &[proposed("RULE-A")], ticks, chosen);
    rig.save_draft(open.clone()).await;
    let answer = rig.complete().await;
    assert_eq!(answer["ok"], false, "{answer}");
    assert_eq!(
        answer["conflicts"][0]["options"][1]["repos"],
        json!(["me/web"])
    );
    open["chosen"]["me/web\u{0}RULE-A"] = json!("strict");
    rig.save_draft(open).await;
    rig.completed().await;
    assert_eq!(
        lines(&rig.rules().selections),
        ["RULE-A|strict|me/api,me/web"]
    );
}

/// Rules saved under the one-repository key by an earlier version are that repository's.
#[tokio::test]
async fn a_rule_saved_under_the_one_repository_key_is_read_as_that_repository() {
    let rig = rig(&["me/api"]);
    rig.save_rules(|r| {
        r.selections = vec![
            saved("RULE-A", "strict", &[ONE]),
            saved("RULE-B", "loose", &[ONE]),
        ];
    });
    let rules = [proposed("RULE-A"), proposed("RULE-B")];
    let ticks = json!({ ONE: ["RULE-A"] });
    rig.save_draft(draft(&["me/api"], &rules, ticks, json!({})))
        .await;
    rig.completed().await;
    assert_eq!(lines(&rig.rules().selections), ["RULE-A|strict|me/api"]);
}

/// A new scan after onboarding: the screen starts from the saved rules, so it is told them.
#[tokio::test]
async fn a_new_scan_answers_the_rules_the_project_has_saved() {
    let rig = rig(&["me/api"]);
    let folder = tempfile::tempdir().expect("a folder");
    crate::test_git::git(folder.path(), &["init", "-q", "-b", "main"]);
    crate::test_git::write_file(folder.path(), "a.rs", "fn a() {}\n");
    crate::test_git::commit_all(folder.path(), "one");
    let path = folder.path().to_string_lossy().into_owned();
    rig.state.settings.set_repo_path("me/api", Some(path));
    rig.save_rules(|r| {
        r.selections = vec![
            saved("RULE-A", "strict", &[ONE]),
            saved("RULE-B", "loose", &["me/web"]),
        ];
        r.process = vec![saved("PROC-A", "strict", &[])];
    });
    let (_, scan) = rig
        .post("/api/onboard/scan", json!({ "repos": ["me/api"] }))
        .await;
    assert_eq!(scan["repos"], json!(["me/api"]), "{scan}");
    assert_eq!(
        scan["saved_rules"],
        json!([
            { "rule_id": "RULE-A", "list": "selections", "chosen_option": "strict",
              "repos": ["me/api"] },
            { "rule_id": "PROC-A", "list": "process", "chosen_option": "strict", "repos": [] },
        ])
    );
}

#[test]
fn the_chat_is_told_the_option_that_was_picked() {
    let ticks = json!({ "me/api": ["RULE-A", "RULE-B"], "me/web": ["RULE-A"] });
    let chosen = json!({
        "me/api\u{0}RULE-A": "strict", "me/web\u{0}RULE-A": "strict", "me/api\u{0}RULE-B": "loose",
    });
    let rules = [proposed("RULE-A"), proposed("RULE-B")];
    let open = draft(&["me/api", "me/web"], &rules, ticks, chosen);
    let text = crate::render_selected_rules_for_chat(&open).expect("a list");
    let line = |id: &str| text.lines().find(|l| l.contains(id)).expect(id).to_string();
    assert!(line("RULE-A").contains("chosen: Strict"), "{text}");
    assert!(line("RULE-B").contains("[default option]"), "{text}");
}

fn contract(scope: &str) -> Value {
    json!({ "id": CONTRACT, "scope": scope })
}

#[tokio::test]
async fn complete_keeps_the_integration_contract_this_version_does_not_show() {
    let rig = rig(&["me/api", "me/web"]);
    let both = ["me/api", "me/web"];
    rig.save_rules(|r| r.cross_repo = vec![saved(CONTRACT, "x", &both)]);
    // The library's rule of the same id is on the list and ticked in one repository.
    let rules = [
        proposed("RULE-A"),
        contract("repo-local"),
        contract("cross-repo"),
    ];
    let ticks = json!({ "me/api": ["RULE-A", CONTRACT], "me/web": [] });
    rig.save_draft(draft(&both, &rules, ticks, json!({}))).await;
    rig.completed().await;
    let now = rig.rules();
    assert_eq!(
        lines(&now.cross_repo),
        [format!("{CONTRACT}|x|me/api,me/web")]
    );
    assert_eq!(
        lines(&now.selections),
        [
            // The library's rule goes on under the name it was merged into, the contract doesn't.
            format!("{}|none|me/api", current_id(CONTRACT)),
            "RULE-A|loose|me/api".to_string()
        ]
    );
}

/// #1787: a rule whose language is off is not on the list, so completing neither removes a saved
/// one nor drops one an older draft has ticked.
#[tokio::test]
async fn complete_keeps_the_rules_of_a_language_that_is_switched_off() {
    let rig = rig(&["me/api"]);
    rig.save_rules(|r| r.selections = vec![saved("GO-SAVED-1", "strict", &["me/api"])]);
    let of = |id: &str, domain: &str| {
        let mut rule = proposed(id);
        rule["domain"] = json!(domain);
        rule
    };
    let rules = [
        of("GO-SAVED-1", "go"),
        of("GO-TICKED-1", "go:gin"),
        of("GO-UNTICKED-1", "go"),
        of("RULE-A", "universal"),
    ];
    let ticks = json!({ ONE: ["GO-TICKED-1", "RULE-A"] });
    rig.save_draft(draft(&["me/api"], &rules, ticks, json!({})))
        .await;
    rig.completed().await;
    assert_eq!(
        lines(&rig.rules().selections),
        [
            "GO-SAVED-1|strict|me/api",
            "GO-TICKED-1|loose|me/api",
            "RULE-A|loose|me/api"
        ]
    );
}

/// #1787, the app's own routes: a Go app is offered no Go rule while Go is off, and the check
/// before the start says that the Go rules are not applied.
#[tokio::test]
async fn the_scan_offers_no_rule_of_a_language_that_is_switched_off() {
    let mut rig = rig(&["me/api"]);
    let folder = tempfile::tempdir().expect("a folder");
    crate::test_git::git(folder.path(), &["init", "-q", "-b", "main"]);
    crate::test_git::write_file(folder.path(), "go.mod", "module example.test/a\n");
    crate::test_git::write_file(folder.path(), "main.go", "package main\n");
    crate::test_git::commit_all(folder.path(), "one");
    let path = folder.path().to_string_lossy().into_owned();
    rig.state.settings.set_repo_path("me/api", Some(path));
    let mut go_rules = Vec::new();
    let mut notes = Vec::new();
    for on in [Vec::new(), vec!["go"]] {
        rig.state.feature_flags.rule_languages_on = on;
        let body = json!({ "repos": ["me/api"] });
        let (_, scan) = rig.post("/api/onboard/scan", body).await;
        let rules = scan["proposed_rules"].as_array().expect("rules");
        assert!(rules.iter().any(|r| r["domain"] == "universal"), "{scan}");
        let of_go = |r: &&Value| r["domain"].as_str().is_some_and(|d| d.starts_with("go"));
        go_rules.push(rules.iter().filter(of_go).count());
        let body = json!({ "repos": ["me/api"] });
        let (_, sizes) = rig.post("/api/onboard/preflight", body).await;
        notes.push(sizes[0]["general_rules_only"].clone());
    }
    let off = "Go: read under the general rules only; the rules for Go were not applied in this \
               inspection.";
    assert_eq!(notes, [json!([off]), json!([])]);
    assert_eq!(go_rules[0], 0);
    assert!(go_rules[1] > 0, "back with its own setting");
}

#[tokio::test]
async fn complete_saves_the_integration_contract_an_older_draft_has_ticked() {
    let rig = rig(&["me/api", "me/web"]);
    let ticks = json!({ "me/api": [CONTRACT], "me/web": [CONTRACT] });
    let rules = [contract("cross-repo")];
    rig.save_draft(draft(&["me/api", "me/web"], &rules, ticks, json!({})))
        .await;
    rig.completed().await;
    assert_eq!(
        lines(&rig.rules().cross_repo),
        [format!("{CONTRACT}|none|me/api,me/web")]
    );
}

#[tokio::test]
async fn reading_the_repositories_rules_removes_nothing_while_none_can_be_written_there() {
    let rig = rig(&["me/api"]);
    let repo = tempfile::tempdir().expect("a folder");
    std::fs::create_dir(repo.path().join(".camerata")).expect("a folder");
    std::fs::write(
        repo.path().join(".camerata/rules.json"),
        r#"[{"id":"SEC-NO-HARDCODED-SECRETS-1"},{"id":"RULE-A","option":"loose"}]"#,
    )
    .expect("a file");
    let path = repo.path().to_string_lossy().into_owned();
    rig.state.settings.set_repo_path("me/api", Some(path));
    rig.save_rules(|r| {
        r.selections = vec![
            saved("RULE-A", "strict", &["me/api"]),
            saved("ADOPTED-1", "strict", &["me/api"]),
        ];
    });
    let uri = format!("/api/projects/{}/reconcile", rig.project);
    let (_, answer) = rig.post(&uri, json!({})).await;
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(
        lines(&rig.rules().selections),
        [
            "ADOPTED-1|strict|me/api",
            "RULE-A|strict|me/api",
            "SEC-NO-HARDCODED-SECRETS-1|none|me/api"
        ]
    );
}

#[tokio::test]
async fn the_checkout_is_not_changed_under_a_running_inspection() {
    use crate::test_git::{commit_all, git, write_file};
    let rig = rig(&["me/api"]);
    let folder = tempfile::tempdir().expect("a folder");
    let repo = folder.path();
    git(repo, &["init", "-q", "-b", "main"]);
    write_file(repo, "a.txt", "one\n");
    commit_all(repo, "one");
    git(repo, &["branch", "release"]);
    let path = repo.to_string_lossy().into_owned();
    rig.state.settings.set_repo_path("me/api", Some(path));
    rig.state
        .credential_store
        .set(crate::credentials::GITHUB_TOKEN, "t")
        .expect("a token");

    let running = rig.state.source_ops.begin_scan(&rig.project);
    let git_routes = [
        (
            "git/checkout",
            json!({ "repo": "me/api", "branch": "release" }),
        ),
        ("git/pull", json!({ "repo": "me/api", "branch": "main" })),
    ];
    for (route, body) in &git_routes {
        let uri = format!("/api/projects/{}/{route}", rig.project);
        let (status, answer) = rig.post(&uri, body.clone()).await;
        assert_eq!(status, StatusCode::CONFLICT, "{route}: {answer}");
        assert_eq!(answer["code"], "scan_in_progress", "{route}: {answer}");
        assert_eq!(answer["ok"], false);
    }
    // Clone / update all repos pulls too. Its page reads the reason from `error`.
    let uri = format!("/api/projects/{}/checkout", rig.project);
    let (status, answer) = rig.post(&uri, json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT, "{answer}");
    let why = answer["error"].as_str().unwrap_or_default();
    assert!(why.contains("A scan is running"), "{answer}");
    assert_eq!(git(repo, &["rev-parse", "--abbrev-ref", "HEAD"]), "main");

    drop(running);
    let uri = format!("/api/projects/{}/git/checkout", rig.project);
    let (_, answer) = rig.post(&uri, git_routes[0].1.clone()).await;
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(git(repo, &["rev-parse", "--abbrev-ref", "HEAD"]), "release");
}

/// The other way round: an inspection does not start while a switch or a pull changes the files.
#[tokio::test]
async fn no_inspection_starts_while_the_checkout_is_being_changed() {
    let rig = rig(&["me/api", "me/web"]);
    let folder = tempfile::tempdir().expect("a folder");
    let repo = folder.path();
    crate::test_git::git(repo, &["init", "-q", "-b", "main"]);
    crate::test_git::write_file(repo, "a.rs", "fn a() {}\n");
    crate::test_git::commit_all(repo, "one");
    let path = repo.to_string_lossy().into_owned();
    rig.state.settings.set_repo_path("me/api", Some(path));
    let changing =
        crate::client_source::guard::begin_tree_change(&rig.state, &rig.project, "me/api")
            .unwrap_or_else(|_| panic!("nothing runs"));
    let body =
        json!({ "repos": ["me/api"], "rules": [], "run_ai_review": false, "max_cost_usd": 5.0 });
    let (_, answer) = rig.post("/api/onboard/audit/start", body).await;
    let job = answer["job_id"].as_str().expect("a job");
    let job = rig.state.jobs.get(job).expect("the job");
    assert_eq!(job.status, "failed", "{:?}", job.message);
    let why = job.message.unwrap_or_default();
    assert!(
        why.contains("The files of me/api are being changed"),
        "{why}"
    );
    // The scan that opens onboarding reads them too.
    let (_, answer) = rig
        .post("/api/onboard/scan", json!({ "repos": ["me/api"] }))
        .await;
    assert!(answer.to_string().contains("are being changed"), "{answer}");
    drop(changing);
    let (_, answer) = rig
        .post("/api/onboard/scan", json!({ "repos": ["me/api"] }))
        .await;
    assert!(
        !answer.to_string().contains("are being changed"),
        "{answer}"
    );
}
