//! What the inspection screen keeps in the onboarding draft: the rules the project has saved, a
//! convention adopted beside it, an accepted option and a proposal this version does not show.
//! And the question **Complete onboarding** asks. The real screen over a stub server: the tests
//! read what the screen saves.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::inspection_screen_tests::{providers, requests_to, Screen};
use super::*;
use crate::cockpit::rules::SINGLE_REPO_SELECTION_KEY as ONE;
use crate::features::provide_only;

const DRAFT: &str = "/api/onboard/draft";
const COMPLETE: &str = "/api/onboard/complete";
const RULESET: &str = "/api/projects/p-1/ruleset";
const ACCEPT: &str = "/api/projects/p-1/accept-alternatives";
const CONTRACT: &str = camerata_api_types::features::INTEGRATION_CONTRACT_RULE_ID;
/// A rule of a language whose rules are off (#1787).
const OF_GO: &str = "GO-1";
/// The page's **Rule options** button (#1624).
const RULE_OPTIONS_BUTTON: &str = "kind-tab-Rule options";
const GO_DIRECTIVE: &str = "Go handlers stay thin";
const PATIENCE: Duration = Duration::from_secs(30);

/// A proposed rule with the options `loose` (the default) and `strict`.
fn rule(id: &str, scope: &str, recommended: bool) -> Value {
    json!({
        "id": id, "title": format!("Title of {id}"), "kind": "semantic",
        "enforcement": "structured", "scope": scope, "domain": "style",
        "repos": ["me/api", "me/web"], "is_auto_recommended": recommended,
        "recommended": recommended, "verification": "grounded", "default_option": "loose",
        "options": [
            { "id": "loose", "label": "Loose", "directive": "a" },
            { "id": "strict", "label": "Strict", "directive": "b" },
        ],
    })
}

fn scan(repos: &[&str]) -> Value {
    let mut of_go = rule(OF_GO, "repo-local", true);
    of_go["domain"] = json!("go:gin");
    of_go["options"][0]["directive"] = json!(GO_DIRECTIVE);
    json!({
        "repos": repos, "files_scanned": 1, "code_chars": 400, "findings": [], "gated": false,
        "proposed_rules": [
            rule("R-1", "repo-local", true),
            rule("R-2", "repo-local", false),
            rule("R-3", "repo-local", false),
            rule(CONTRACT, "cross-repo", true),
            of_go,
        ],
    })
}

fn page(scan: Value) -> Element {
    provide_only(&[]);
    providers(Some(serde_json::from_value(scan).expect("a scan")));
    rsx! { OnboardView { connection: None } }
}

fn one_repo() -> Element {
    page(scan(&["me/api"]))
}

fn two_repos() -> Element {
    page(scan(&["me/api", "me/web"]))
}

/// A scan of a project that has saved R-2 at the option that is not its default.
fn scanned_again() -> Element {
    let mut scan = scan(&["me/api"]);
    scan["saved_rules"] = json!([
        { "rule_id": "R-2", "list": "selections", "chosen_option": "strict", "repos": ["me/api"] },
        { "rule_id": "R-3", "list": "selections", "chosen_option": "strict", "repos": ["me/web"] },
    ]);
    page(scan)
}

async fn server(draft: Value) -> MockServer {
    let server = MockServer::start().await;
    for (verb, route, answer) in [
        ("GET", DRAFT, draft),
        ("POST", DRAFT, json!({ "ok": true })),
        (
            "GET",
            "/api/projects/p-1/decisions",
            json!({ "decisions": [], "standings": [], "migrated_from_draft": true,
                "latest_run_id": "" }),
        ),
        (
            "GET",
            "/api/projects/active",
            json!({ "id": "p-1", "name": "Hearth", "repos": ["me/api"],
                "client_engagement": false, "client_name": "" }),
        ),
        (
            "GET",
            RULESET,
            json!({ "ok": true, "ruleset": { "selections": [], "cross_repo": [], "process": [],
                "custom": [] } }),
        ),
        ("POST", RULESET, json!({ "ok": true })),
        (
            "POST",
            ACCEPT,
            json!({ "ok": true, "accepted": 0, "skipped": ["R-1"], "options": { "R-1": "strict" } }),
        ),
    ] {
        Mock::given(method(verb))
            .and(path(route))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
            .mount(&server)
            .await;
    }
    server
}

async fn until(screen: &mut Screen, what: &str, ready: impl Fn(&str) -> bool) {
    let start = Instant::now();
    loop {
        let html = screen.html();
        if ready(&html) {
            return;
        }
        assert!(start.elapsed() < PATIENCE, "never: {what}: {html}");
        screen.pump(20).await;
    }
}

/// The newest draft the screen saved, once `ready` holds for it.
async fn saved_draft(
    screen: &mut Screen,
    server: &MockServer,
    what: &str,
    ready: impl Fn(&Value) -> bool,
) -> Value {
    let start = Instant::now();
    loop {
        let last = requests_to(server, DRAFT).await.pop().unwrap_or_default();
        if ready(&last) {
            return last;
        }
        assert!(start.elapsed() < PATIENCE, "never saved: {what}: {last}");
        screen.pump(20).await;
    }
}

/// Open the list of the proposed rules.
async fn list_the_rules(screen: &mut Screen) {
    let start = Instant::now();
    while !screen
        .html()
        .split("<tr")
        .any(|row| row.contains("data-chorale-index=") && row.contains("R-2"))
    {
        assert!(start.elapsed() < PATIENCE, "the rules are never listed");
        if screen.html().contains("title=\"Expand all groups\"") {
            screen.click_title("Expand all groups");
        }
        screen.pump(100).await;
    }
}

/// The last draft the screen had saved when it last called `route`.
async fn draft_before(screen: &mut Screen, server: &MockServer, route: &str) -> Value {
    let start = Instant::now();
    while requests_to(server, route).await.is_empty() {
        assert!(start.elapsed() < PATIENCE, "never called: {route}");
        screen.pump(20).await;
    }
    let requests = server.received_requests().await.expect("the requests");
    let at = requests
        .iter()
        .rposition(|r| r.url.path() == route)
        .expect("the call");
    requests[..at]
        .iter()
        .rev()
        .find(|r| r.url.path() == DRAFT && r.method.as_str() == "POST")
        .and_then(|r| serde_json::from_slice(&r.body).ok())
        .expect("a saved draft")
}

fn ids(list: &Value) -> Vec<&str> {
    let mut out: Vec<&str> = list
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    out.sort_unstable();
    out
}

/// Opening an old draft and saving it again takes nothing from it that this version hides.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_hidden_proposal_and_its_tick_stay_in_the_saved_draft() {
    let repos = ["me/api", "me/web"];
    let server = server(json!({
        "scan": scan(&repos),
        "repo_selection": { "me/api": ["R-2", CONTRACT, OF_GO], "me/web": [CONTRACT] },
    }))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(two_repos);
    let draft = saved_draft(&mut screen, &server, "the restored ticks", |d| {
        ids(&d["repo_selection"]["me/api"]).contains(&"R-2")
    })
    .await;
    list_the_rules(&mut screen).await;
    let drawn = screen.html();
    assert!(
        !drawn.contains(CONTRACT) && !drawn.contains(OF_GO),
        "the proposals are not drawn"
    );
    let proposed = draft["scan"]["proposed_rules"].as_array().expect("rules");
    assert!(proposed.iter().any(|r| r["id"] == CONTRACT), "{draft}");
    assert!(proposed.iter().any(|r| r["id"] == OF_GO), "{draft}");
    assert_eq!(
        ids(&draft["repo_selection"]["me/api"]),
        [OF_GO, CONTRACT, "R-2"]
    );
    assert_eq!(ids(&draft["repo_selection"]["me/web"]), [CONTRACT]);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_new_scan_opens_with_the_rules_and_options_the_project_has_saved() {
    let server = server(Value::Null).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(scanned_again);
    let draft = saved_draft(&mut screen, &server, "the ticks", |d| {
        !d["repo_selection"][ONE].is_null()
    })
    .await;
    assert_eq!(ids(&draft["repo_selection"][ONE]), ["R-1", "R-2"]);
    assert_eq!(draft["chosen"]["me/api\u{0}R-2"], "strict");
    assert_eq!(draft["chosen"]["me/api\u{0}R-3"], "loose", "another repo's");
}

/// The saved draft of an inspected repository: one convention that R-2 names and one problem, which
/// opens the Queue with its **Rule options** view.
fn inspected() -> Value {
    json!({
        "scan": scan(&["me/api"]),
        "repo_selection": { ONE: ["R-1"] },
        "chosen": { "me/api\u{0}R-1": "loose", "me/api\u{0}R-2": "loose" },
        "audit": {
            "repos": ["me/api"], "files_scanned": 1, "gated": false,
            "proposed_rules": scan(&["me/api"])["proposed_rules"].clone(),
            "recommendations": { "R-1": {
                "rule_id": "R-1", "recommended_option_id": "strict",
                "recommendation_reasoning": "r", "applicable": true,
            } },
            "findings": [{
                "repo": "me/api", "path": "src/lib.rs", "line": 7, "rule_id": "R-2",
                "severity": "info", "snippet": "s", "detail": "d", "status": "active",
                "kind": "convention_observed", "convention_option_id": "strict",
                "convention_label": "Strict",
            }, {
                "repo": "me/api", "path": "src/main.rs", "line": 3, "rule_id": "R-3",
                "severity": "high", "snippet": "s", "detail": "d", "status": "active",
                "kind": "defect",
            }],
        },
    })
}

/// An earlier inspection of a Go app whose Go rule was run and found something.
fn inspected_go_app() -> Value {
    let mut draft = inspected();
    let audit = &mut draft["audit"];
    audit["findings"][1]["rule_id"] = json!(OF_GO);
    audit["findings"][1]["path"] = json!("main.go");
    audit["findings"][1]["evaluated_option_id"] = json!("loose");
    let recommendation = audit["recommendations"]["R-1"].clone();
    audit["recommendations"][OF_GO] = recommendation;
    audit["recommendations"][OF_GO]["rule_id"] = json!(OF_GO);
    draft
}

/// #1787: with Go off, an earlier inspection still shows what its Go rule asks for, its options
/// and its row in **Rule options**, while the rule is not offered for the next one.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_earlier_inspection_keeps_the_text_and_the_options_of_a_rule_that_is_off_now() {
    use crate::cockpit::review_stub;
    let draft = inspected_go_app();
    let mut found = draft["audit"]["findings"].clone();
    let server = server(draft).await;
    let found = found.as_array_mut().expect("the findings");
    for (at, finding) in found.iter_mut().enumerate() {
        finding["site_key"] = json!(format!("row-{at}"));
    }
    let found = found.clone();
    review_stub::serve(&server, move || review_stub::rows(&found, &[])).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(one_repo);
    until(&mut screen, "the table", |h| {
        review_stub::under(h, "all").is_some_and(|n| n > 1)
    })
    .await;
    review_stub::go_to(&screen.vdom, "row-1", OF_GO);
    until(&mut screen, "the rule's text", |h| h.contains(GO_DIRECTIVE)).await;
    screen.click_control(RULE_OPTIONS_BUTTON);
    until(&mut screen, "the view", |h| {
        h.contains(CTRL_RULE_OPTIONS_ACCEPT)
    })
    .await;
    let button = format!("data-control=\"{RULE_OPTIONS_BUTTON}\"");
    assert_eq!(
        review_stub::number_on(&screen.html(), &button),
        Some(2),
        "a row for R-1 and one for the Go rule"
    );
}

/// Open the dialog that adopts R-2 for me/api, type the name and press **Save**.
async fn press_save(screen: &mut Screen) {
    let tab = KindSurface::Conventions.label();
    until(screen, "the conventions tab", |h| {
        h.contains(&format!("data-kind=\"{tab}\""))
    })
    .await;
    screen.click_control(tab);
    until(screen, "the panel", |h| h.contains(CTRL_ADOPT_OPEN)).await;
    screen.click_control(CTRL_ADOPT_OPEN);
    until(screen, "the dialog", |h| h.contains(ADOPT_CONFIRM_ID)).await;
    screen.type_into(ADOPT_CONFIRM_ID, "me/api");
    until(screen, "the armed button", |h| {
        h.contains("adopt-dialog-commit armed")
    })
    .await;
    screen.click_control(CTRL_ADOPT_COMMIT);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_adopted_convention_is_ticked_with_its_option_in_the_draft() {
    let server = server(inspected()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(one_repo);
    press_save(&mut screen).await;
    let draft = saved_draft(&mut screen, &server, "the adoption", |d| {
        ids(&d["repo_selection"][ONE]).contains(&"R-2")
    })
    .await;
    assert_eq!(requests_to(&server, RULESET).await.len(), 1);
    assert_eq!(ids(&draft["repo_selection"][ONE]), ["R-1", "R-2"]);
    assert_eq!(draft["chosen"]["me/api\u{0}R-2"], "strict");
    // The table was drawn anew with it, so it does not write the old ticks back.
    screen.pump(300).await;
    let last = requests_to(&server, DRAFT).await.pop().expect("a draft");
    assert_eq!(ids(&last["repo_selection"][ONE]), ["R-1", "R-2"]);
}

/// A rule is ticked in the moment the answer to **Save** comes in. The table is drawn anew for the
/// adopted rule, and the tick is kept with it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_tick_made_in_the_moment_a_convention_is_adopted_is_kept() {
    let server = server(inspected()).await;
    Mock::given(method("POST"))
        .and(path(RULESET))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(1_000))
                .set_body_json(json!({ "ok": true })),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(one_repo);
    list_the_rules(&mut screen).await;
    press_save(&mut screen).await;
    while requests_to(&server, RULESET).await.is_empty() {
        screen.pump(5).await;
    }
    // The answer comes in while the page does nothing, so that both are there at its next turn.
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    screen.click_row_box("R-3");
    saved_draft(&mut screen, &server, "the adoption", |d| {
        ids(&d["repo_selection"][ONE]).contains(&"R-2")
    })
    .await;
    screen.pump(300).await;
    let last = requests_to(&server, DRAFT).await.pop().expect("a draft");
    let mut kept = ids(&last["repo_selection"][ONE]);
    kept.sort_unstable();
    assert_eq!(kept, ["R-1", "R-2", "R-3"]);
}

/// The project has R-2 with another option for a repository this scan does not cover. The dialog
/// says "for me/api", so the option of the other one is not changed without asking.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn adopting_an_option_another_repository_does_not_have_asks_before_it_saves() {
    let server = server(inspected()).await;
    Mock::given(method("GET"))
        .and(path(RULESET))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": true, "repos": ["me/api", "me/web"],
            "ruleset": { "cross_repo": [], "process": [], "selections": [
                { "rule_id": "R-2", "chosen_option": "loose", "repos": ["me/web"] },
            ] },
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(one_repo);
    press_save(&mut screen).await;
    until(&mut screen, "the question", |h| {
        h.contains("in me/api and &#34;Loose&#34; in me/web")
            || h.contains("in me/api and \"Loose\" in me/web")
    })
    .await;
    assert_eq!(
        requests_to(&server, RULESET).await.len(),
        0,
        "nothing saved"
    );
    let html = screen.html();
    assert!(html.contains("adopt-dialog-commit shut"), "{html}");
    screen.click_control("use-option-loose");
    until(&mut screen, "the armed button", |h| {
        h.contains("adopt-dialog-commit armed") && !h.contains("option-conflicts")
    })
    .await;
    screen.click_control(CTRL_ADOPT_COMMIT);
    let draft = saved_draft(&mut screen, &server, "the adoption", |d| {
        ids(&d["repo_selection"][ONE]).contains(&"R-2")
    })
    .await;
    assert_eq!(draft["chosen"]["me/api\u{0}R-2"], "loose");
    assert_eq!(draft["chosen"]["me/web\u{0}R-2"], "loose");
    let saved = requests_to(&server, RULESET).await;
    assert_eq!(saved.len(), 1);
    let rule = &saved[0]["selections"][0];
    assert_eq!(rule["chosen_option"], "loose");
    assert_eq!(rule["repos"], json!(["me/web", "me/api"]));
}

/// The server asks which option to keep: the answer goes back with the next Accept.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn accept_asks_which_option_to_keep_and_sends_the_answer() {
    let server = server(inspected()).await;
    Mock::given(method("POST"))
        .and(path(ACCEPT))
        .and(wiremock::matchers::body_json(json!({})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": false, "message": "Nothing was saved yet.",
            "conflicts": [{ "rule_id": "R-1", "options": [
                { "option": "strict", "label": "Strict", "repos": ["me/api"] },
                { "option": "loose", "label": "Loose", "repos": ["me/web"] },
            ] }],
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(one_repo);
    until(&mut screen, "the rule options button", |h| {
        h.contains(RULE_OPTIONS_BUTTON)
    })
    .await;
    screen.click_control(RULE_OPTIONS_BUTTON);
    until(&mut screen, "the view", |h| {
        h.contains(CTRL_RULE_OPTIONS_ACCEPT)
    })
    .await;
    screen.click_control(CTRL_RULE_OPTIONS_ACCEPT);
    until(&mut screen, "the question", |h| {
        h.contains("Nothing was saved yet.")
    })
    .await;
    let draft = requests_to(&server, DRAFT).await.pop().unwrap_or_default();
    assert_ne!(draft["chosen"]["me/api\u{0}R-1"], "strict", "{draft}");
    screen.click_control("use-option-strict");
    until(&mut screen, "the question is answered", |h| {
        !h.contains("option-conflicts")
    })
    .await;
    screen.click_control(CTRL_RULE_OPTIONS_ACCEPT);
    saved_draft(&mut screen, &server, "the pick", |d| {
        d["chosen"]["me/api\u{0}R-1"] == "strict"
    })
    .await;
    let sent = requests_to(&server, ACCEPT).await;
    assert_eq!(
        sent.last().expect("sent")["choices"],
        json!({ "R-1": "strict" })
    );
}

/// The server reads the open draft for the picks, so the last change has to reach it first.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn accept_waits_until_the_last_change_is_saved() {
    let server = server(inspected()).await;
    // Each save takes a while: a change waits behind the one before it.
    Mock::given(method("POST"))
        .and(path(DRAFT))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "ok": true }))
                .set_delay(Duration::from_secs(2)),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(one_repo);
    until(&mut screen, "the rule options button", |h| {
        h.contains(RULE_OPTIONS_BUTTON)
    })
    .await;
    screen.click_control(RULE_OPTIONS_BUTTON);
    until(&mut screen, "the view", |h| {
        h.contains(CTRL_RULE_OPTIONS_ACCEPT)
    })
    .await;
    // The first Accept picks an option in the draft, the second one has to find it there.
    for calls in 1..=2 {
        screen.click_control(CTRL_RULE_OPTIONS_ACCEPT);
        if calls == 2 {
            // The first one's pick is on its way.
            until(&mut screen, "what it waits for", |h| {
                h.contains(WAITS_FOR_THE_DRAFT)
            })
            .await;
        }
        let start = Instant::now();
        while requests_to(&server, ACCEPT).await.len() < calls
            || !screen.html().contains(">Accept alternatives<")
        {
            assert!(start.elapsed() < PATIENCE, "never accepted");
            screen.pump(20).await;
        }
        screen.pump(50).await;
    }
    let before = draft_before(&mut screen, &server, ACCEPT).await;
    assert_eq!(before["chosen"]["me/api\u{0}R-1"], "strict");
    assert!(!screen.html().contains(WAITS_FOR_THE_DRAFT));
}

/// The fix beside the old Queue's table is the one of the row's own repository. The one table's
/// pane has no fix text yet (part 2 of #1624 brings it, and this test with it).
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_fix_of_the_row_in_focus_is_asked_for_with_its_repository() {
    let _old = crate::cockpit::old_screens::for_this_test();
    let server = server(inspected()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(one_repo);
    let start = Instant::now();
    loop {
        let asked = server.received_requests().await.expect("the requests");
        let asked = asked
            .iter()
            .find(|r| r.url.path() == "/api/onboard/finding-fix");
        if let Some(asked) = asked {
            let query = asked.url.query().unwrap_or_default();
            assert!(query.contains("rule_id=R-3"), "{query}");
            assert!(query.contains("repo=me%2Fapi"), "{query}");
            return;
        }
        assert!(start.elapsed() < PATIENCE, "never asked for");
        if screen.html().contains("title=\"Expand all groups\"") {
            screen.click_title("Expand all groups");
        }
        screen.pump(50).await;
    }
}

/// The server saves an accepted option only for a rule the project has. The other one is picked
/// in the draft and not called accepted.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_accepted_option_the_server_skipped_is_picked_in_the_draft_and_not_marked_accepted() {
    let server = server(inspected()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(one_repo);
    until(&mut screen, "the rule options button", |h| {
        h.contains(RULE_OPTIONS_BUTTON)
    })
    .await;
    screen.click_control(RULE_OPTIONS_BUTTON);
    until(&mut screen, "the view", |h| {
        h.contains(CTRL_RULE_OPTIONS_ACCEPT)
    })
    .await;
    screen.click_control(CTRL_RULE_OPTIONS_ACCEPT);
    saved_draft(&mut screen, &server, "the pick", |d| {
        d["chosen"]["me/api\u{0}R-1"] == "strict"
    })
    .await;
    assert_eq!(requests_to(&server, ACCEPT).await.len(), 1);
    let html = screen.html();
    assert!(!html.contains(">Accepted<"), "{html}");
}

/// In one repository the pick and the recommendation differ: there is no "every repository".
#[test]
fn the_question_about_one_repository_speaks_of_one() {
    fn draw(repos: [&str; 2]) -> String {
        #[component]
        fn Harness(refusal: CompleteRefusal) -> Element {
            rsx! { OptionConflicts { refusal, on_choose: Callback::new(|_| {}) } }
        }
        let option = |id: &str, repo: &str| json!({ "option": id, "label": id, "repos": [repo] });
        let refusal = serde_json::from_value(json!({
            "message": "m",
            "conflicts": [{ "rule_id": "R-1", "options": [
                option("strict", repos[0]), option("loose", repos[1]),
            ] }],
        }))
        .expect("a refusal");
        let mut vdom = VirtualDom::new_with_props(Harness, HarnessProps { refusal });
        vdom.rebuild_in_place();
        dioxus_ssr::render(&vdom)
    }
    let one = draw(["me/api", "me/api"]);
    assert!(one.contains("Use \u{201c}strict\u{201d}"), "{one}");
    assert!(!one.contains("in every repository"), "{one}");
    let two = draw(["me/api", "me/web"]);
    assert!(two.contains("in every repository"), "{two}");
}

#[test]
fn the_accept_message_says_what_waits_for_complete() {
    assert_eq!(accepted_line(2, 0), "Accepted 2 alternative(s).");
    let waiting = accepted_line(1, 3);
    assert!(waiting.contains("3 more picked"), "{waiting}");
    assert!(waiting.contains("complete onboarding"), "{waiting}");
}

/// The answer names a repository outside this scan too: the choice is for it as well.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn complete_asks_which_option_to_keep_and_puts_the_choice_in_the_draft() {
    let server = server(Value::Null).await;
    Mock::given(method("POST"))
        .and(path(COMPLETE))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": false, "message": "Nothing was saved yet.",
            "conflicts": [{ "rule_id": "R-1", "options": [
                { "option": "strict", "label": "Strict", "repos": ["me/api"] },
                { "option": "loose", "label": "Loose", "repos": ["me/web", "me/old"] },
            ] }],
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(two_repos);
    saved_draft(&mut screen, &server, "a first draft", |d| !d.is_null()).await;
    screen.click_control(CTRL_COMPLETE);
    until(&mut screen, "the question", |h| {
        h.contains("Nothing was saved yet.") && h.contains("in every repository")
    })
    .await;
    screen.click_control("use-option-strict");
    let draft = saved_draft(&mut screen, &server, "the choice", |d| {
        d["chosen"]["me/api\u{0}R-1"] == "strict"
    })
    .await;
    assert_eq!(draft["chosen"]["me/web\u{0}R-1"], "strict");
    assert_eq!(draft["chosen"]["me/old\u{0}R-1"], "strict");
    until(&mut screen, "the question is answered", |h| {
        !h.contains("option-conflicts")
    })
    .await;
}

/// Let the page work until it has read the saved draft: it saves its own state then.
async fn until_the_draft_is_in(screen: &mut Screen, server: &MockServer) {
    let start = Instant::now();
    while requests_to(server, DRAFT).await.is_empty() {
        assert!(start.elapsed() < PATIENCE, "the draft is never read");
        screen.pump(20).await;
    }
}

/// The server completes the draft it has, so the last change has to reach it first.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn complete_waits_until_the_last_change_is_saved() {
    let server = server(json!({
        "scan": scan(&["me/api"]),
        "repo_selection": { ONE: ["R-1"] },
    }))
    .await;
    // Each save takes a while: the second change waits behind the first.
    Mock::given(method("POST"))
        .and(path(DRAFT))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "ok": true }))
                .set_delay(Duration::from_secs(1)),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(COMPLETE))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(one_repo);
    list_the_rules(&mut screen).await;
    // The saved ticks win over any made before they are read, and the page saves only after that.
    until_the_draft_is_in(&mut screen, &server).await;
    for rule in ["R-2", "R-3"] {
        screen.click_row_box(rule);
        screen.pump(50).await;
    }
    screen.click_control(CTRL_COMPLETE);
    until(&mut screen, "what it waits for", |h| {
        h.contains(WAITS_FOR_THE_DRAFT)
    })
    .await;
    let before = draft_before(&mut screen, &server, COMPLETE).await;
    assert_eq!(ids(&before["repo_selection"][ONE]), ["R-1", "R-2", "R-3"]);
}
