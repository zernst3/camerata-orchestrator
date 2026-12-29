//! Version 1 from a new project to the client package, over the real router, with every part of
//! [`crate::feature_gate::Feature`] switched as the installed app has them: off, but for the ones that
//! are on by default. (A test's own [`AppState`] has all on, so the walk switches them itself.) No address the walk calls may
//! answer with the switched-off refusal, and each one does its work.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::cockpit_resume_tests::{app_rig, finished, use_engine_finder, AppRig};
use crate::feature_flags::FeatureFlags;
use crate::feature_gate::{Feature, SWITCHED_OFF_SENTENCE};
use crate::test_git::git;
use crate::AppState;

const REPOS: [&str; 2] = ["acme/one", "acme/two"];

/// The rule the walk ticks, with an accepted option that is not the rule's default. The fake model
/// reports every finding under it.
const PICKED: (&str, &str) = (
    "ARCH-API-DTOS-1",
    "the-project-uses-a-single-shared-model-type-acro",
);
/// The rule the walk adopts as the project's convention, again not at its default option.
const ADOPTED: (&str, &str) = (
    "ARCH-CURSOR-PAGINATION-1",
    "list-endpoints-paginate-by-offset-page-n-page-size-k",
);

/// What the reviewer asked the chat about a finding.
const ASKED: &str = "PRIVATE-WORDS-OF-THE-REVIEWER";

/// Option `option` of library rule `rule`, which must not be the rule's default.
async fn library_option(rule: &str, option: &str) -> camerata_rules::RuleOption {
    let (library, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let rule = library.get_by_id(rule).expect("a library rule");
    assert_ne!(rule.default_option.as_deref(), Some(option), "the default");
    let found = rule.options.iter().find(|o| o.id == option);
    found.expect("an option of the rule").clone()
}

/// The rig's fake model and fixture repository, and the server state with every part off that is
/// off by default.
pub(crate) fn rig_with_every_part_off() -> (AppRig, AppState) {
    // No stage is called "none": nothing is down.
    let rig = app_rig("drop:none", false);
    let mut state = rig.state.clone();
    state.feature_flags = FeatureFlags::default();
    for feature in Feature::ALL {
        let on = feature.is_on_by_default();
        assert_eq!(state.feature_flags.is_on(feature), on, "{feature:?}");
    }
    (rig, state)
}

/// One request through the whole router: `200`, and never the switched-off refusal.
pub(crate) async fn call(state: &AppState, method: &str, uri: &str, body: Value) -> Vec<u8> {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "127.0.0.1")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("a request");
    let response = crate::router(state.clone())
        .oneshot(request)
        .await
        .expect("an answer");
    let status = response.status();
    let bytes = response.into_body().collect().await.expect("a body");
    let bytes = bytes.to_bytes().to_vec();
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        status != StatusCode::FORBIDDEN && !text.contains(SWITCHED_OFF_SENTENCE),
        "{method} {uri} is refused as switched off"
    );
    assert_eq!(status, StatusCode::OK, "{method} {uri}: {text}");
    bytes
}

pub(crate) async fn get(state: &AppState, uri: &str) -> Value {
    let bytes = call(state, "GET", uri, Value::Null).await;
    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{uri}: {e}"))
}

pub(crate) async fn post(state: &AppState, uri: &str, body: Value) -> Value {
    let bytes = call(state, "POST", uri, body).await;
    let answer: Value = serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{uri}: {e}"));
    assert_ne!(answer["ok"], json!(false), "{uri}: {answer}");
    answer
}

/// Start an inspection over HTTP and wait for its end; the finished job as the app polls it.
pub(crate) async fn inspect(state: &AppState, request: &Value) -> Value {
    let started = post(state, "/api/onboard/audit/start", request.clone()).await;
    let job = started["job_id"].as_str().expect("a job id").to_string();
    finished(state, &job).await;
    let answer = get(state, &format!("/api/onboard/audit/job/{job}")).await;
    assert_eq!(answer["job"]["status"], "done", "{answer}");
    answer["job"].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn version_one_runs_from_a_new_project_to_the_client_package_with_every_part_off() {
    if !camerata_test_env::python3_on_path_for("version_one_runs_with_every_part_off") {
        return;
    }
    let (rig, state) = rig_with_every_part_off();
    let fake = rig.root.path().join("bin/claude");
    let script = std::fs::read_to_string(&fake).expect("the fake model");
    let named = script.replace("unchecked-input", PICKED.0);
    assert_ne!(named, script);
    std::fs::write(&fake, named).expect("the fake model");
    let picked = library_option(PICKED.0, PICKED.1).await;
    let one = rig.root.path().join("repo");
    git(&one, &["branch", "release"]);
    let two = rig.root.path().join("repo-two");
    git(
        rig.root.path(),
        &["clone", "-q", "repo", &two.to_string_lossy()],
    );

    git(
        &one,
        &["remote", "add", "origin", "https://github.com/acme/one.git"],
    );
    git(
        &two,
        &[
            "remote",
            "set-url",
            "origin",
            "https://github.com/acme/two.git",
        ],
    );

    // A project without repositories, as the app creates it; each is then pointed at its folder.
    let made = post(
        &state,
        "/api/projects",
        json!({ "name": "Version one", "repos": [] }),
    )
    .await;
    let id = made["project"]["id"].as_str().expect("an id").to_string();
    post(&state, "/api/projects/active", json!({ "id": id })).await;
    for (repo, dir) in REPOS.iter().zip([&one, &two]) {
        post(
            &state,
            "/api/repo-path",
            json!({ "repo": repo, "path": dir, "project": id, "confirm": true }),
        )
        .await;
    }
    post(
        &state,
        &format!("/api/projects/{id}/client-engagement"),
        json!({ "client_engagement": false }),
    )
    .await;
    post(
        &state,
        &format!("/api/projects/{id}/client-name"),
        json!({ "client_name": "Example Client" }),
    )
    .await;
    // The fake model plays the command line program and the engine's passes. A new project uses
    // the API and the agent finder.
    post(
        &state,
        &format!("/api/projects/{id}/backend"),
        json!({ "backend": "cli" }),
    )
    .await;
    use_engine_finder(&state, &id);

    // The scan proposes rules. Tick one in both repositories, with an option that is not its
    // default, and keep the draft.
    let scan = post(&state, "/api/onboard/scan", json!({ "repos": REPOS })).await;
    let proposed = scan["proposed_rules"].as_array().expect("proposed rules");
    for (rule, _) in [PICKED, ADOPTED] {
        assert!(proposed.iter().any(|r| r["id"] == rule), "{rule}");
    }
    let mut picks = serde_json::Map::new();
    let mut ticks = serde_json::Map::new();
    for repo in REPOS {
        ticks.insert(repo.to_string(), json!([PICKED.0]));
        for rule in proposed {
            let id = rule["id"].as_str().expect("an id");
            let option = if id == PICKED.0 {
                json!(PICKED.1)
            } else {
                rule["default_option"].clone()
            };
            if !option.is_null() {
                picks.insert(format!("{repo}\u{0}{id}"), option);
            }
        }
    }
    post(
        &state,
        &format!("/api/onboard/draft?project_id={id}"),
        json!({ "scan": scan, "audit": null, "repo_selection": ticks, "chosen": picks }),
    )
    .await;
    post(&state, "/api/onboard/preflight", json!({ "repos": REPOS })).await;

    // Inspect. A saved request may still ask for the pass that is off: it does not run.
    let request = json!({
        "repos": REPOS,
        "rules": [
            { "id": PICKED.0, "directive": picked.directive, "repos": REPOS },
        ],
        "mode": "parallel",
        "incremental": false,
        "run_ai_review": true,
        "run_deterministic": true,
        "deep": true,
    });
    let job = inspect(&state, &request).await;
    let report = &job["report"];
    assert!(report["deep"].is_null(), "the extra review did not run");
    // The AI review ran: nothing failed, and its findings carry the picked option.
    let failed: Vec<&Value> = report["failed_passes"]
        .as_array()
        .map(|a| a.iter().filter(|p| p["scope_note"] != true).collect())
        .unwrap_or_default();
    assert!(failed.is_empty(), "{failed:?}");
    let reviewed = report["findings"].as_array().expect("findings").iter();
    let reviewed = reviewed.filter(|f| f["rule_id"] == PICKED.0).count();
    assert!(reviewed > 0, "the AI review found nothing: {report}");
    assert!(
        !report["proposed_rules"]
            .as_array()
            .expect("the engine's proposals")
            .iter()
            .any(|r| r["id"] == camerata_api_types::features::INTEGRATION_CONTRACT_RULE_ID),
        "the integration contract belongs to governed development"
    );
    let kept = state.get_last_scan(&id).expect("the saved report");
    assert!(
        kept.proposed_rules
            .iter()
            .any(|r| r.id == camerata_api_types::features::INTEGRATION_CONTRACT_RULE_ID),
        "it is left out of the answer, not out of what is saved"
    );

    // Export before onboarding is completed: the project's rules do not hold the pick yet. A
    // finding can come without an option of its own, as a rule merged into another row does, and
    // still gets the fix of the option it was inspected with. So does the finding's window.
    let mut bare = kept;
    for f in &mut bare.findings {
        f.evaluated_option_id = None;
    }
    state.amend_last_scan(id.clone(), bare);
    let rules = get(&state, &format!("/api/projects/{id}/ruleset")).await;
    assert!(!rules.to_string().contains(PICKED.1), "{rules}");
    export(&state, &id, &picked).await;
    let uri = format!(
        "/api/onboard/finding-fix?rule_id={}&project_id={id}",
        PICKED.0
    );
    let shown = get(&state, &uri).await;
    let shown = shown["fix"].as_str().expect("a fix");
    assert!(shown.contains(&first_sentence(&picked)), "{shown}");

    // Adopt a convention: the app reads the project's rules, adds it and writes them back.
    let uri = format!("/api/projects/{id}/ruleset");
    let mut rules = get(&state, &uri).await["ruleset"].take();
    rules["selections"]
        .as_array_mut()
        .expect("selections")
        .push(json!({ "rule_id": ADOPTED.0, "chosen_option": ADOPTED.1, "repos": ["acme/one"] }));
    post(&state, &uri, rules).await;

    // Finish onboarding. Both choices are in the project's rules now.
    post(&state, "/api/onboard/complete", json!({})).await;
    let rules = get(&state, &uri).await["ruleset"].take();
    for ((rule, option), repos) in [(PICKED, json!(REPOS)), (ADOPTED, json!(["acme/one"]))] {
        let saved = rules["selections"].as_array().expect("selections");
        let saved = saved.iter().find(|s| s["rule_id"] == rule);
        let saved = saved.unwrap_or_else(|| panic!("{rule} is not saved: {rules}"));
        assert_eq!(saved["chosen_option"], option, "{rule}");
        assert_eq!(saved["repos"], repos, "{rule}");
    }

    // Choose the branch the next inspection reads: the list is there once onboarding is done.
    let branches = get(
        &state,
        &format!("/api/projects/{id}/git/branches?repo=acme%2Fone"),
    )
    .await;
    assert!(branches["branches"]
        .as_array()
        .is_some_and(|b| b.contains(&json!("release"))));
    post(
        &state,
        &format!("/api/projects/{id}/git/checkout"),
        json!({ "repo": "acme/one", "branch": "release", "create": false }),
    )
    .await;
    assert_eq!(git(&one, &["rev-parse", "--abbrev-ref", "HEAD"]), "release");

    // The pass that is off is not in the saved request either, so a resume does not price it.
    let run = report["run_id"].as_str().expect("the run is saved");
    let runs = get(&state, "/api/inspections").await;
    assert!(runs.to_string().contains(run), "{runs}");
    let saved = crate::run_store::read_record_in(&crate::run_store::runs_dir().join(run));
    assert_eq!(saved.expect("the saved run").args["deep"], false);

    // List the findings and decide one.
    get(&state, &format!("/api/projects/{id}/review")).await;
    get(&state, &format!("/api/projects/{id}/review/queue")).await;
    let tree = get(&state, &format!("/api/projects/{id}/review/tree")).await;
    let node = tree["nodes"][0]["id"].as_str().expect("a group");
    let node = node.replace(':', "%3A").replace('/', "%2F");
    let sites = get(
        &state,
        &format!("/api/projects/{id}/review/sites?node={node}"),
    )
    .await;
    let key = sites["rows"][0]["site_key"].as_str().expect("a finding");
    post(
        &state,
        &format!("/api/projects/{id}/decisions"),
        json!({
            "scope": "site", "key": key, "state": "false_positive",
            "reason": "The input is checked by the caller.", "decided_by": "Reviewer",
        }),
    )
    .await;
    let decisions = get(&state, &format!("/api/projects/{id}/decisions")).await;
    assert!(
        decisions["decisions"]
            .as_array()
            .is_some_and(|d| d.iter().any(|d| d["key"] == key)),
        "the decision is kept: {decisions}"
    );
    get(&state, &format!("/api/projects/{id}/review/export-gate")).await;

    // Ask about it in the chat: the conversation is kept, and no package has any of it.
    let asked = json!({ "key": key, "question": ASKED });
    let asked = post(&state, &format!("/api/projects/{id}/chats/ask"), asked).await;
    let chat = asked["chat"].as_str().expect("a conversation");
    let answer = json!({ "exchange": asked["exchange"], "answer": { "text": ASKED } });
    let uri = format!("/api/projects/{id}/chats/{chat}/answer");
    post(&state, &uri, answer).await;

    // Export what the client gets.
    export(&state, &id, &picked).await;

    // Inspect again after a commit, and export again.
    crate::test_git::write_file(&one, "src/added.rs", "pub fn added() {}\n");
    crate::test_git::commit_all(&one, "one more file");
    let again = post(
        &state,
        &format!("/api/projects/{id}/repos/acme%2Fone/rescan-changes"),
        json!({}),
    )
    .await;
    let job = again["job_id"].as_str().expect("a rescan starts");
    let done = finished(&state, job).await;
    assert_eq!(done.status, "done");
    // The rescan used both choices, not the rules' defaults.
    let run = done.report.and_then(|r| r.run_id).expect("a saved run");
    let saved = crate::run_store::read_record_in(&crate::run_store::runs_dir().join(run));
    let asked = saved.expect("the saved run").args["rules"].take();
    for (rule, option) in [PICKED, ADOPTED] {
        let directive = library_option(rule, option).await.directive;
        let used = asked.as_array().expect("rules").iter();
        let used = used.clone().find(|r| r["id"] == rule);
        assert_eq!(used.expect(rule)["directive"], directive, "{rule}");
    }
    export(&state, &id, &picked).await;
}

/// Every file of a zip as text: a workbook by its parts, a PDF by the words on its pages.
fn members(bytes: &[u8]) -> Vec<(String, String)> {
    use crate::release_gate::text_style::{pdf_text, PdfText};
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a zip");
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).expect("a member");
        let name = file.name().expect("a name").into_owned();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut bytes).expect("it reads");
        match name.rsplit('.').next() {
            Some("xlsx") => out.extend(members(&bytes)),
            Some("pdf") => match pdf_text(&bytes) {
                PdfText::Pages(pages) => out.push((name, pages.join("\n"))),
                _ => panic!("{name} cannot be read"),
            },
            _ => out.push((name, String::from_utf8_lossy(&bytes).into_owned())),
        }
    }
    out
}

/// The client package, when the machine has the program that makes its PDF. Its fix for the
/// findings of [`PICKED`] is the picked option's.
async fn export(state: &AppState, id: &str, picked: &camerata_rules::RuleOption) {
    if !camerata_test_env::typst_on_path_for("the client package of the version one walk") {
        return;
    }
    let package = call(
        state,
        "POST",
        &format!("/api/projects/{id}/product-export"),
        json!({}),
    )
    .await;
    let asked: Vec<_> = members(&package)
        .into_iter()
        .filter(|(_, text)| text.contains(ASKED))
        .map(|(name, _)| name)
        .collect();
    assert!(asked.is_empty(), "{asked:?} have the reviewer's chat");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(package)).expect("a zip");
    let mut text = String::new();
    let mut report = zip.by_name("json/inspection.json").expect("the report");
    std::io::Read::read_to_string(&mut report, &mut text).expect("text");
    let fix = first_sentence(picked);
    assert!(words(&text).contains(&fix), "{fix} is not in: {text}");
}

fn words(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The first sentence of the fix the library has for `option` that is printed as it stands: in one
/// with `<path>` the place is filled in.
fn first_sentence(option: &camerata_rules::RuleOption) -> String {
    let fix = words(option.remediation.as_deref().expect("an authored fix"));
    let mut sentences = fix.split('.').map(str::trim);
    let as_it_stands = sentences.find(|s| !s.is_empty() && !s.contains("<path>"));
    as_it_stands.expect("a sentence").to_string()
}
