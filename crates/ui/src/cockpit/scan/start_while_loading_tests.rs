//! #1591: Start and Add rules act on exactly the rules ticked on screen, also while the saved draft
//! or the saved decisions are still being read, when that read is slow and when it fails.
//!
//! The real inspection screen, its rules table and its Start panel, over a stub server. The read in
//! question stops at a gate that only the test opens, so nothing here depends on how fast it is.
//! What Start would send is read from the request for the pre-flight, what Add rules would write
//! from its overwrite check.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::inspection_screen_tests::{providers, requests_to, Screen};
use super::*;
use crate::cockpit::rules::SINGLE_REPO_SELECTION_KEY;
use crate::delivery_notice::CTRL_APPLY_RULES;

const DRAFT: &str = "/api/onboard/draft";
const DECISIONS: &str = "/api/projects/p-1/decisions";
const ACTIVE: &str = "/api/projects/active";
const PLAN: &str = "/api/onboard/plan";
const APPLY_PREFLIGHT: &str = "/api/onboard/apply/preflight";

// ── A read the test holds back ──────────────────────────────────────────────────────────────

/// The stub server behind a gate: a request for `path` waits until [`Self::open`].
struct Gated {
    base: String,
    gate: tokio::sync::watch::Sender<bool>,
    waiting: Arc<AtomicUsize>,
}

impl Gated {
    async fn new(server: &MockServer, path: &'static str) -> Self {
        let upstream = *server.address();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (gate, opened) = tokio::sync::watch::channel(false);
        let waiting = Arc::new(AtomicUsize::new(0));
        let seen = waiting.clone();
        tokio::spawn(async move {
            while let Ok((mut client, _)) = listener.accept().await {
                let (mut opened, seen) = (opened.clone(), seen.clone());
                tokio::spawn(async move {
                    let mut head = vec![0u8; 16 * 1024];
                    let n = client.read(&mut head).await.unwrap_or(0);
                    if head.starts_with(format!("GET {path} ").as_bytes()) {
                        seen.fetch_add(1, Ordering::SeqCst);
                        if opened.wait_for(|open| *open).await.is_err() {
                            return;
                        }
                    }
                    let mut server = tokio::net::TcpStream::connect(upstream).await.unwrap();
                    server.write_all(&head[..n]).await.unwrap();
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
                });
            }
        });
        Self {
            base,
            gate,
            waiting,
        }
    }

    fn open(&self) {
        self.gate.send(true).expect("the gate's requests");
    }

    /// The read is on its way and has not come back.
    fn assert_held(&self) {
        assert_eq!(self.waiting.load(Ordering::SeqCst), 1, "one held read");
        assert!(!*self.gate.borrow(), "the gate is shut");
    }
}

// ── The page ────────────────────────────────────────────────────────────────────────────────

fn scan(repos: &[&str]) -> Value {
    let rule = |id: &str, repo: &str, recommended: bool| {
        json!({
            "id": id, "title": format!("Title of {id}"), "kind": "semantic",
            "enforcement": "structured", "scope": "repo-local", "domain": "style",
            "repos": [repo], "is_auto_recommended": recommended, "recommended": recommended,
            "verification": "grounded",
        })
    };
    let mut rules = vec![
        rule("R-1", "me/api", true),
        rule("R-2", "me/api", false),
        rule("R-3", "me/api", false),
    ];
    if repos.len() > 1 {
        rules.push(rule("R-4", "me/web", true));
    }
    json!({
        "repos": repos, "files_scanned": 1, "code_chars": 400, "findings": [], "gated": false,
        "proposed_rules": rules,
    })
}

fn page_of(repos: &[&str]) -> Element {
    providers(Some(serde_json::from_value(scan(repos)).unwrap()));
    rsx! { OnboardView { connection: None } }
}

fn one_repo() -> Element {
    page_of(&["me/api"])
}

fn two_repos() -> Element {
    page_of(&["me/api", "me/web"])
}

/// The stub server: the draft it answers, and what it answers for the decisions.
async fn server(draft: ResponseTemplate, decisions: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    for (verb, route, reply) in [
        ("GET", DRAFT, draft),
        ("GET", DECISIONS, decisions),
        (
            "GET",
            ACTIVE,
            ResponseTemplate::new(200).set_body_json(json!({
                "id": "p-1", "name": "Hearth", "repos": ["me/api"], "client_engagement": false,
                "client_name": "",
            })),
        ),
        (
            "POST",
            DRAFT,
            ResponseTemplate::new(200).set_body_json(json!({ "ok": true })),
        ),
        // A repository with a file of its own that Apply would replace: Apply stops at the confirm.
        (
            "POST",
            APPLY_PREFLIGHT,
            ResponseTemplate::new(200).set_body_json(json!({
                "ok": true, "repos": [{ "repo": "me/api", "existing_files": ["AGENTS.md"] }],
            })),
        ),
        (
            "POST",
            PLAN,
            ResponseTemplate::new(200).set_body_json(json!({ "ok": false, "error": "a stub" })),
        ),
    ] {
        Mock::given(method(verb))
            .and(path(route))
            .respond_with(reply)
            .mount(&server)
            .await;
    }
    server
}

fn no_decisions() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "decisions": [], "standings": [], "migrated_from_draft": true, "latest_run_id": null,
    }))
}

fn no_draft() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(Value::Null)
}

/// A saved draft of the one-repository scan with `ids` ticked.
fn draft_with(ids: &[&str]) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "scan": scan(&["me/api"]),
        "repo_selection": { SINGLE_REPO_SELECTION_KEY: ids },
    }))
}

/// The page with its rules listed, once the held read is on its way.
async fn opened(app: fn() -> Element, gated: &Gated) -> Screen {
    let mut screen = Screen::mount(app);
    until(&mut screen, "the closed rules group", |s| {
        s.html().contains("Expand all groups")
    })
    .await;
    let start = std::time::Instant::now();
    while gated.waiting.load(Ordering::SeqCst) == 0 {
        assert!(start.elapsed() < PATIENCE, "the held read never came");
        screen.pump(20).await;
    }
    list_the_rules(&mut screen).await;
    screen
}

const PATIENCE: std::time::Duration = std::time::Duration::from_secs(30);

/// Open the table's closed groups so every rule has a row. The table closes them itself once after
/// it is drawn, so the click is repeated until the rules are listed.
async fn list_the_rules(screen: &mut Screen) {
    let start = std::time::Instant::now();
    while !screen
        .html()
        .split("<tr")
        .any(|row| row.contains("data-chorale-index=") && row.contains("R-1"))
    {
        assert!(start.elapsed() < PATIENCE, "the rules are never listed");
        if screen.html().contains("title=\"Expand all groups\"") {
            screen.click_title("Expand all groups");
        }
        screen.pump(100).await;
    }
}

/// Let the page work until `ready`.
async fn until(screen: &mut Screen, what: &str, ready: impl Fn(&Screen) -> bool) {
    let start = std::time::Instant::now();
    while !ready(screen) {
        assert!(start.elapsed() < PATIENCE, "never: {what}");
        screen.pump(20).await;
    }
}

/// Let the held read end and wait until the page has taken it in: it saves its state then.
async fn end_the_read(screen: &mut Screen, gated: &Gated, server: &MockServer) {
    gated.assert_held();
    assert!(
        requests_to(server, DRAFT).await.is_empty(),
        "nothing is saved over the draft before the read has ended"
    );
    gated.open();
    let start = std::time::Instant::now();
    while requests_to(server, DRAFT).await.is_empty() {
        assert!(
            start.elapsed() < PATIENCE,
            "the page never took the read in"
        );
        screen.pump(20).await;
    }
    screen.pump(100).await;
}

/// The ids of the rules whose row is ticked on screen, sorted.
fn ticked(screen: &Screen) -> Vec<String> {
    let mut ids: Vec<String> = screen
        .html()
        .split("<tr")
        .filter(|row| row.contains("data-chorale-row-selected=\"true\""))
        .filter_map(|row| {
            let at = row.find("R-")?;
            Some(row[at..at + 3].to_string())
        })
        .collect();
    ids.sort();
    ids
}

fn ids_in(request: &Value) -> Vec<String> {
    let mut ids: Vec<String> = request["rules"]
        .as_array()
        .unwrap_or_else(|| panic!("no rules in {request}"))
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect();
    ids.sort();
    ids
}

/// The two buttons that act on the ticks.
#[derive(Clone, Copy)]
enum Button {
    /// Inspect code against selected rules.
    Start,
    /// Add rules to repo(s).
    AddRules,
}

/// Press `button` and return the rules it asked the server for.
async fn press(button: Button, screen: &mut Screen, server: &MockServer) -> Vec<String> {
    let route = match button {
        Button::Start => PLAN,
        Button::AddRules => APPLY_PREFLIGHT,
    };
    let before = requests_to(server, route).await.len();
    match button {
        Button::Start => screen.click_tour("run-inspection"),
        Button::AddRules => screen.click_control(CTRL_APPLY_RULES),
    }
    let start = std::time::Instant::now();
    loop {
        screen.pump(20).await;
        let sent = requests_to(server, route).await;
        if sent.len() > before {
            assert_eq!(sent.len(), before + 1, "one press, one request");
            return ids_in(sent.last().unwrap());
        }
        assert!(start.elapsed() < PATIENCE, "the press sent nothing");
    }
}

/// Untick R-1 (recommended) and tick R-2, as the operator does.
async fn swap_r_1_for_r_2(screen: &mut Screen) {
    assert_eq!(
        ticked(screen),
        ["R-1"],
        "the table opens on the recommended"
    );
    screen.click_row_box("R-1");
    screen.pump(100).await;
    screen.click_row_box("R-2");
    screen.pump(100).await;
    assert_eq!(ticked(screen), ["R-2"]);
}

// ── While the read is held ──────────────────────────────────────────────────────────────────

/// `held` is held back while the operator swaps R-1 for R-2 and presses `button`: R-2 is sent, not
/// the recommended R-1. Then the read ends with `reply`, which has no saved ticks: the ticks on
/// screen stay, and are still what is sent.
async fn the_ticks_on_screen_are_sent(held: &'static str, reply: ResponseTemplate, button: Button) {
    let server = match held {
        DRAFT => server(reply, no_decisions()).await,
        _ => server(no_draft(), reply).await,
    };
    let gated = Gated::new(&server, held).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", &gated.base);
    let mut screen = opened(one_repo, &gated).await;
    swap_r_1_for_r_2(&mut screen).await;
    assert_eq!(press(button, &mut screen, &server).await, ["R-2"], "held");
    end_the_read(&mut screen, &gated, &server).await;
    assert_eq!(ticked(&screen), ["R-2"]);
    assert_eq!(press(button, &mut screen, &server).await, ["R-2"], "ended");
}

/// The read of the draft is slow and then fails. Nothing is saved or started until a read has worked,
/// and it is read again by itself. The ticks made before that are still on screen and sent then.
async fn the_ticks_stay_when_the_draft_read_fails(button: Button) {
    let server = server(no_draft(), no_decisions()).await;
    let fails = Arc::new(AtomicBool::new(true));
    let failing = fails.clone();
    Mock::given(method("GET"))
        .and(path(DRAFT))
        .respond_with(
            move |_: &wiremock::Request| match failing.load(Ordering::SeqCst) {
                true => ResponseTemplate::new(500),
                false => no_draft(),
            },
        )
        .with_priority(1)
        .mount(&server)
        .await;
    let gated = Gated::new(&server, DRAFT).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", &gated.base);
    let mut screen = opened(one_repo, &gated).await;
    swap_r_1_for_r_2(&mut screen).await;
    assert_eq!(press(button, &mut screen, &server).await, ["R-2"], "held");

    gated.assert_held();
    gated.open();
    until(&mut screen, "what it waits for", |s| {
        s.html().contains("Nothing is saved until it is read")
    })
    .await;
    screen.pump(500).await;
    assert!(!screen.html().contains("Expand all groups"));
    assert!(requests_to(&server, DRAFT).await.is_empty());

    fails.store(false, Ordering::SeqCst);
    until(&mut screen, "the rules again", |s| {
        s.html().contains("Expand all groups")
    })
    .await;
    list_the_rules(&mut screen).await;
    assert_eq!(ticked(&screen), ["R-2"]);
    assert_eq!(press(button, &mut screen, &server).await, ["R-2"], "read");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn start_sends_the_ticks_on_screen_while_the_draft_read_is_slow() {
    the_ticks_on_screen_are_sent(DRAFT, no_draft(), Button::Start).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn add_rules_sends_the_ticks_on_screen_while_the_draft_read_is_slow() {
    the_ticks_on_screen_are_sent(DRAFT, no_draft(), Button::AddRules).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn start_sends_the_ticks_on_screen_while_the_decisions_read_is_slow() {
    the_ticks_on_screen_are_sent(DECISIONS, no_decisions(), Button::Start).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn add_rules_sends_the_ticks_on_screen_while_the_decisions_read_is_slow() {
    the_ticks_on_screen_are_sent(DECISIONS, no_decisions(), Button::AddRules).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn start_sends_the_ticks_on_screen_before_and_after_the_draft_read_fails() {
    the_ticks_stay_when_the_draft_read_fails(Button::Start).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn add_rules_sends_the_ticks_on_screen_before_and_after_the_draft_read_fails() {
    the_ticks_stay_when_the_draft_read_fails(Button::AddRules).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn start_sends_the_ticks_on_screen_before_and_after_the_decisions_read_fails() {
    the_ticks_on_screen_are_sent(DECISIONS, ResponseTemplate::new(500), Button::Start).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn add_rules_sends_the_ticks_on_screen_before_and_after_the_decisions_read_fails() {
    the_ticks_on_screen_are_sent(DECISIONS, ResponseTemplate::new(500), Button::AddRules).await;
}

/// The saved ticks still win over ticks made before the draft was read, on screen and in what the
/// two buttons send.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn when_the_draft_arrives_its_saved_ticks_win_on_screen_and_in_both_buttons() {
    let server = server(draft_with(&["R-1", "R-3"]), no_decisions()).await;
    let gated = Gated::new(&server, DRAFT).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", &gated.base);
    let mut screen = opened(one_repo, &gated).await;
    swap_r_1_for_r_2(&mut screen).await;
    assert_eq!(press(Button::Start, &mut screen, &server).await, ["R-2"]);
    end_the_read(&mut screen, &gated, &server).await;
    assert_eq!(ticked(&screen), ["R-1", "R-3"]);
    for button in [Button::Start, Button::AddRules] {
        assert_eq!(press(button, &mut screen, &server).await, ["R-1", "R-3"]);
    }
}

/// The draft is in and the decisions are not: the table already shows the saved ticks and both
/// buttons send them. A tick changed now is sent too, and is still there when the decisions arrive.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn with_the_draft_in_and_the_decisions_held_the_saved_ticks_show_and_a_change_stays() {
    let server = server(draft_with(&["R-1", "R-3"]), no_decisions()).await;
    let gated = Gated::new(&server, DECISIONS).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", &gated.base);
    let mut screen = opened(one_repo, &gated).await;
    assert_eq!(ticked(&screen), ["R-1", "R-3"]);
    for button in [Button::Start, Button::AddRules] {
        assert_eq!(press(button, &mut screen, &server).await, ["R-1", "R-3"]);
    }
    screen.click_row_box("R-1");
    screen.pump(100).await;
    assert_eq!(press(Button::Start, &mut screen, &server).await, ["R-3"]);

    end_the_read(&mut screen, &gated, &server).await;
    assert_eq!(ticked(&screen), ["R-3"]);
    assert_eq!(press(Button::Start, &mut screen, &server).await, ["R-3"]);
    let saved = requests_to(&server, DRAFT).await;
    assert_eq!(
        saved.last().expect("the draft is saved now")["repo_selection"][SINGLE_REPO_SELECTION_KEY],
        json!(["R-3"])
    );
}

/// A tick and a press in one go, with no redraw between them (a slow page queues both clicks).
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_button_pressed_right_after_a_tick_sends_that_tick() {
    let server = server(no_draft(), no_decisions()).await;
    let gated = Gated::new(&server, DECISIONS).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", &gated.base);
    let mut screen = opened(one_repo, &gated).await;
    screen.click_row_box("R-1");
    screen.click_row_box("R-2");
    assert_eq!(press(Button::Start, &mut screen, &server).await, ["R-2"]);
    screen.click_row_box("R-3");
    assert_eq!(
        press(Button::AddRules, &mut screen, &server).await,
        ["R-2", "R-3"]
    );
}

/// A tick and a change of repository in one go, with no redraw between them: the table with the tick
/// goes away before the step that keeps its ticks has run. The tick is sent all the same.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_tick_made_right_before_another_repository_is_shown_is_kept() {
    let server = server(no_draft(), no_decisions()).await;
    let gated = Gated::new(&server, DRAFT).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", &gated.base);
    let mut screen = opened(two_repos, &gated).await;
    screen.click_row_box("R-1");
    screen.click_row_box("R-2");
    screen.pick_from("me/api", "me/web");
    until(&mut screen, "the other repository's rules", |s| {
        s.html().contains("Expand all groups")
    })
    .await;
    assert_eq!(
        press(Button::Start, &mut screen, &server).await,
        ["R-2", "R-4"]
    );
}

/// Two repositories: the ticks changed in the first are kept when the second is shown, all before
/// the read ends, and Start sends each repository its own.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ticks_changed_in_one_repository_are_kept_when_another_is_shown_during_the_read() {
    let server = server(no_draft(), no_decisions()).await;
    let gated = Gated::new(&server, DRAFT).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", &gated.base);
    let mut screen = opened(two_repos, &gated).await;
    swap_r_1_for_r_2(&mut screen).await;
    screen.pick_from("me/api", "me/web");
    until(&mut screen, "the other repository's rules", |s| {
        s.html().contains("Expand all groups")
    })
    .await;
    gated.assert_held();
    assert_eq!(
        press(Button::Start, &mut screen, &server).await,
        ["R-2", "R-4"]
    );
    let sent = requests_to(&server, PLAN).await;
    for rule in sent.last().unwrap()["rules"].as_array().unwrap() {
        let repo = if rule["id"] == "R-4" {
            "me/web"
        } else {
            "me/api"
        };
        assert_eq!(rule["repos"], json!([repo]), "{rule}");
    }

    screen.pick_from("me/web", "me/api");
    until(&mut screen, "the first repository's rules", |s| {
        s.html().contains("Expand all groups")
    })
    .await;
    list_the_rules(&mut screen).await;
    assert_eq!(ticked(&screen), ["R-2"], "the first repository's own ticks");
}

/// The answer which project is open comes last. The results stay the ones on screen: they are not
/// drawn anew, so the draft is read once and the ticks made before the answer are kept.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_ticks_stay_and_the_draft_is_read_once_when_the_open_project_is_said_late() {
    let server = server(no_draft(), no_decisions()).await;
    let gated = Gated::new(&server, ACTIVE).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", &gated.base);
    let mut screen = opened(one_repo, &gated).await;
    swap_r_1_for_r_2(&mut screen).await;
    gated.open();
    let start = std::time::Instant::now();
    while requests_to(&server, DRAFT).await.is_empty() {
        assert!(start.elapsed() < PATIENCE, "the page never saved its state");
        screen.pump(20).await;
    }
    screen.pump(200).await;
    let asked = server.received_requests().await.unwrap_or_default();
    let reads = asked
        .iter()
        .filter(|r| r.method.as_str() == "GET" && r.url.path() == DRAFT)
        .count();
    assert_eq!(reads, 1, "one read of the draft");
    list_the_rules(&mut screen).await;
    assert_eq!(ticked(&screen), ["R-2"]);
}
