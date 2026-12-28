//! #1591: the Start panel on its own. The rules table is not on the page in any of these, so what
//! Start and Add rules send can only come from the shared ticks (`repo_selection`). The panel is
//! the real one, clicked for real.

use std::cell::RefCell;
use std::collections::HashMap;

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::inspection_screen_tests::{requests_to, visible_text, Screen};
use super::*;
use crate::cockpit::rules::{chosen_key, SINGLE_REPO_SELECTION_KEY};
use crate::delivery_notice::click_support::Mounted;
use crate::delivery_notice::CTRL_APPLY_RULES;
use camerata_ui_core::readiness::ScanBlock;

type Ticks = HashMap<String, Vec<String>>;

/// The html id of the page's own button (an expression, so a test can find it by it).
const TICK_R_2_ALONE: &str = "tick-r-2-alone";

const APPLY_PREFLIGHT: &str = "/api/onboard/apply/preflight";

thread_local! {
    /// What Start asked for, one entry per press.
    static SENT: RefCell<Vec<Vec<SelectedAuditRule>>> = const { RefCell::new(Vec::new()) };
    /// The ticks the page starts with.
    static TICKS: RefCell<Ticks> = RefCell::new(HashMap::new());
    /// The page's ticks as last drawn, to see that the panel never writes them.
    static DRAWN: RefCell<Ticks> = RefCell::new(HashMap::new());
}

fn ticks(entries: &[(&str, &[&str])]) -> Ticks {
    entries
        .iter()
        .map(|(repo, ids)| {
            (
                (*repo).to_string(),
                ids.iter().map(|id| (*id).to_string()).collect(),
            )
        })
        .collect()
}

fn rule(id: &str, repos: &[&str], recommended: bool) -> ProposedRuleView {
    serde_json::from_value(json!({
        "id": id, "title": format!("Title of {id}"), "kind": "semantic",
        "enforcement": "structured", "scope": "repo-local", "domain": "style",
        "repos": repos, "is_auto_recommended": recommended, "recommended": recommended,
        "verification": "grounded",
    }))
    .expect("a rule")
}

/// R-1 is recommended for the first repository, R-2 for nobody, and R-3 has two alternatives.
fn rules() -> Vec<ProposedRuleView> {
    let mut with_options = rule("R-3", &["me/api", "me/web"], false);
    with_options.options = serde_json::from_value(json!([
        { "id": "a", "label": "A", "directive": "Do it the A way" },
        { "id": "b", "label": "B", "directive": "Do it the B way" },
    ]))
    .expect("two alternatives");
    vec![
        rule("R-1", &["me/api"], true),
        rule("R-2", &["me/api"], false),
        with_options,
    ]
}

/// The page: the panel and what it reads, with no rules table. `view_repo` is empty for a project
/// of one repository, as the results screen passes it. The extra button stands in for a view of the
/// rules that ticks R-2 alone.
fn page(view_repo: &str, scan_block: Option<ScanBlock>) -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| {
        Signal::new(HashMap::from([
            (chosen_key("me/api", "R-3"), "a".to_string()),
            (chosen_key("me/web", "R-3"), "b".to_string()),
        ]))
    });
    use_context_provider(|| Signal::new("me/api".to_string()));
    use_context_provider(|| Signal::new(Ticks::new()));
    let mut repo_selection = use_signal(|| TICKS.with(|t| t.borrow().clone()));
    DRAWN.with(|d| *d.borrow_mut() = repo_selection.read().clone());
    rsx! {
        button {
            id: "{TICK_R_2_ALONE}",
            onclick: move |_| repo_selection.set(ticks(&[(SINGLE_REPO_SELECTION_KEY, &["R-2"])])),
        }
        StartPanel {
            rules: rules(),
            all_rules: rules(),
            view_repo: view_repo.to_string(),
            repo_selection,
            findings: Vec::<FindingView>::new(),
            auditing: false,
            scan_block,
            on_audit: move |rules| SENT.with(|s| s.borrow_mut().push(rules)),
        }
    }
}

fn one_repo() -> Element {
    page("", None)
}

fn several_repos() -> Element {
    page("me/api", None)
}

fn source_deleted() -> Element {
    page(
        "",
        Some(ScanBlock {
            repos: vec![("me/api".to_string(), "2026-10-24T10:00:00Z".to_string())],
            ..Default::default()
        }),
    )
}

async fn stub() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "p-1", "name": "Hearth", "repos": ["me/api"], "client_engagement": false,
        })))
        .mount(&server)
        .await;
    // A repository with a file of its own that Apply would replace: Apply stops at the confirm,
    // so the request here holds everything Add rules resolved.
    Mock::given(method("POST"))
        .and(path(APPLY_PREFLIGHT))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": true, "repos": [{ "repo": "me/api", "existing_files": ["AGENTS.md"] }],
        })))
        .mount(&server)
        .await;
    server
}

async fn mounted(app: fn() -> Element, start: Ticks) -> Screen {
    TICKS.with(|t| *t.borrow_mut() = start);
    SENT.with(|s| s.borrow_mut().clear());
    let mut screen = Screen::mount(app);
    screen.pump(200).await;
    assert!(
        !screen.html().contains("<table"),
        "no rules table is on this page"
    );
    screen
}

/// What one press of Start sent, as `(rule, directive, repositories)`, sorted.
fn sent_once() -> Vec<(String, String, Vec<String>)> {
    SENT.with(|s| {
        let sent = s.borrow();
        assert_eq!(sent.len(), 1, "one press, one start");
        let mut rows: Vec<_> = sent[0]
            .iter()
            .map(|r| (r.id.clone(), r.directive.clone(), r.repos.clone()))
            .collect();
        rows.sort();
        rows
    })
}

/// The opening tag of the button that carries `attribute`.
fn tag_with(html: &str, attribute: &str) -> String {
    let at = html
        .find(attribute)
        .unwrap_or_else(|| panic!("no {attribute} on the page: {html}"));
    let start = html[..at].rfind("<button").expect("a button");
    let end = html[at..].find('>').expect("a tag end") + at;
    html[start..=end].to_string()
}

fn row(id: &str, directive: &str, repos: &[&str]) -> (String, String, Vec<String>) {
    (
        id.to_string(),
        directive.to_string(),
        repos.iter().map(|r| (*r).to_string()).collect(),
    )
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn start_sends_exactly_the_ticked_rules_of_a_one_repo_project_with_no_rules_table() {
    let server = stub().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    // R-1 is recommended and not ticked: it must not come back.
    let screen = mounted(
        one_repo,
        ticks(&[(SINGLE_REPO_SELECTION_KEY, &["R-2", "R-3"])]),
    )
    .await;
    screen.click_tour("run-inspection");
    assert_eq!(
        sent_once(),
        vec![
            row("R-2", "Title of R-2", &["me/api"]),
            row("R-3", "Do it the A way", &["me/api", "me/web"]),
        ]
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn start_sends_each_repo_its_own_ticked_rules_with_no_rules_table() {
    let server = stub().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let screen = mounted(
        several_repos,
        ticks(&[("me/api", &["R-2", "R-3"]), ("me/web", &["R-3"])]),
    )
    .await;
    screen.click_tour("run-inspection");
    assert_eq!(
        sent_once(),
        vec![
            row("R-2", "Title of R-2", &["me/api"]),
            row("R-3", "Do it the A way", &["me/api"]),
            row("R-3", "Do it the B way", &["me/web"]),
        ],
        "each repository's ticks, with that repository's alternative"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_tick_made_after_the_panel_is_drawn_is_in_the_next_start() {
    let server = stub().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = mounted(one_repo, ticks(&[(SINGLE_REPO_SELECTION_KEY, &["R-1"])])).await;
    screen.click(TICK_R_2_ALONE);
    screen.pump(100).await;
    screen.click_tour("run-inspection");
    assert_eq!(sent_once(), vec![row("R-2", "Title of R-2", &["me/api"])]);
}

/// Before the saved draft is read (or when there is none) the map holds nothing for the repository
/// in view. Start then sends the recommended rules, the set the rules table opens with, and the
/// panel writes nothing to the map: only what it was given can be saved over the draft.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn with_no_ticks_saved_yet_start_sends_the_recommended_rules_and_writes_no_ticks() {
    let server = stub().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = mounted(one_repo, Ticks::new()).await;
    screen.click_tour("run-inspection");
    screen.pump(100).await;
    assert_eq!(sent_once(), vec![row("R-1", "Title of R-1", &["me/api"])]);
    assert_eq!(DRAWN.with(|d| d.borrow().clone()), Ticks::new());
}

/// Every rule unticked is not the same as nothing saved: Start asks for a rule and sends nothing.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn with_every_rule_unticked_start_sends_nothing() {
    let server = stub().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let screen = mounted(one_repo, ticks(&[(SINGLE_REPO_SELECTION_KEY, &[])])).await;
    screen.click_tour("run-inspection");
    assert_eq!(SENT.with(|s| s.borrow().len()), 0);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn add_rules_sends_each_repo_its_own_ticked_rules_with_no_rules_table() {
    let server = stub().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    TICKS.with(|t| *t.borrow_mut() = ticks(&[("me/api", &["R-2"]), ("me/web", &["R-3"])]));
    let mut screen = Mounted::mount(several_repos);
    screen.pump(200).await;
    let button = tag_with(&screen.html(), "data-control=\"apply-rules\"");
    assert!(!button.contains("disabled"), "{button}");
    screen.click(CTRL_APPLY_RULES);
    screen
        .until("the overwrite confirm", |h| {
            h.contains("Overwrite existing files?")
        })
        .await;
    let sent = requests_to(&server, APPLY_PREFLIGHT).await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    let mut rules: Vec<_> = sent[0]["rules"]
        .as_array()
        .expect("the rules")
        .iter()
        .map(|r| {
            (
                r["id"].clone(),
                r["directive"].clone(),
                r["option"].clone(),
                r["repos"].clone(),
            )
        })
        .collect();
    rules.sort_by_key(|r| r.0.to_string());
    assert_eq!(
        rules,
        vec![
            (
                json!("R-2"),
                json!("Title of R-2"),
                json!(null),
                json!(["me/api"])
            ),
            (
                json!("R-3"),
                json!("Do it the B way"),
                json!("b"),
                json!(["me/web"])
            ),
        ]
    );
}

/// A missing source holds Start, Add rules and Open governance PR, with the notice above them.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_missing_source_holds_all_three_buttons_and_says_why() {
    let server = stub().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let screen = mounted(
        source_deleted,
        ticks(&[(SINGLE_REPO_SELECTION_KEY, &["R-2"])]),
    )
    .await;
    let html = screen.html();
    for button in [
        "data-tour=\"run-inspection\"",
        "data-control=\"apply-rules\"",
        "data-control=\"open-governance-pr\"",
    ] {
        let tag = tag_with(&html, button);
        assert!(tag.contains("disabled"), "{tag}");
    }
    let text = visible_text(&html);
    assert!(
        text.contains("Source for me/api was deleted on 24 Oct 2026."),
        "{text}"
    );
}
