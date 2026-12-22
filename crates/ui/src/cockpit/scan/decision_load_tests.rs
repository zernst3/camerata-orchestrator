//! A decision made while the results screen is still reading is never lost.
//!
//! The results screen makes its reads side by side: the saved review, the open project, the
//! decision store and the release gate. Their answers land in any order, so each test here holds
//! one of them back and decides (or tries to) meanwhile. The real screen (`ScanResults`) runs over
//! a stub server that records every decision posted to it: what the store holds is the truth.

use super::*;
use crate::click_harness::Mounted;
use camerata_api_types::decisions::{Decision, DecisionRecorded, DecisionState, Scope};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const LINES: [usize; 3] = [3, 7, 12];
const CONFIRM_ALL: &str = super::queue_table::CONFIRM_ALL_CONTROL;
const DECISIONS: &str = "/api/projects/p1/decisions";
const GATE: &str = "/api/projects/p1/review/export-gate";
/// How long a held read takes: longer than the rest of the screen needs to draw.
const HELD: Duration = Duration::from_millis(1500);

fn key_of(line: usize) -> String {
    format!(
        "acme/api\0src/a.rs\0{:016x}\0{line}",
        0xD0C5_0000_u64 + line as u64
    )
}

/// One row of a deviation rule. Medium, so a group action may decide it.
fn row(line: usize) -> serde_json::Value {
    serde_json::json!({
        "repo": "acme/api", "path": "src/a.rs", "line": line, "rule_id": "API-1",
        "severity": "medium", "snippet": format!("code at {line}"), "detail": "d",
        "status": "active", "kind": "deviation", "deviating_sites": 3,
        "assessed_sites": 40, "convention_label": "URI versioning",
        "site_key": key_of(line),
    })
}

fn scan(findings: &[serde_json::Value]) -> serde_json::Value {
    serde_json::json!({
        "repos": ["acme/api"], "files_scanned": 1, "findings": findings,
        "proposed_rules": [], "gated": false
    })
}

fn decision(id: &str, key: String, state: DecisionState) -> Decision {
    Decision {
        ruling_scope: None,
        id: id.to_string(),
        key,
        state,
        reason: "earlier".to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "reviewer".to_string(),
        decided_at: "2026-12-11T00:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "test".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    }
}

/// The store's answer to a decision: it records the key and says so.
struct Recorder(Arc<Mutex<Vec<String>>>);

impl wiremock::Respond for Recorder {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap_or_default();
        let key = body["key"].as_str().unwrap_or_default().to_string();
        let mut posted = self.0.lock().expect("the post log");
        posted.push(key.clone());
        ResponseTemplate::new(200).set_body_json(DecisionRecorded {
            decision: decision(&format!("d{}", posted.len()), key, DecisionState::Confirmed),
            replaced: 0,
            inherited_count: 0,
        })
    }
}

fn store_of(decisions: &[Decision]) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "decisions": decisions, "standings": [], "migrated_from_draft": true,
        "latest_run_id": "insp-1"
    }))
}

fn gate() -> ResponseTemplate {
    ResponseTemplate::new(200)
        .set_body_json(camerata_api_types::review_view::ExportGateView::default())
}

async fn answer(server: &MockServer, verb: &str, at: &str, with: ResponseTemplate) {
    Mock::given(method(verb))
        .and(path(at))
        .respond_with(with)
        .mount(server)
        .await;
}

/// The screen's stub server and the keys posted to its decision store.
struct Stub {
    server: MockServer,
    posted: Arc<Mutex<Vec<String>>>,
    _env: camerata_test_env::EnvGuard,
}

impl Stub {
    /// The reads every test shares: the saved review and the open project, after `project_after`.
    async fn start(project_after: Duration) -> Self {
        let server = MockServer::start().await;
        let rows: Vec<serde_json::Value> = LINES.iter().map(|l| row(*l)).collect();
        answer(
            &server,
            "GET",
            "/api/onboard/draft",
            ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "scan": scan(&[]), "audit": scan(&rows),
                // The store was read before: with it out of reach the Queue still shows.
                "last_known": {},
            })),
        )
        .await;
        answer(
            &server,
            "POST",
            "/api/onboard/draft",
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })),
        )
        .await;
        answer(
            &server,
            "GET",
            "/api/projects/active",
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({
                    "id": "p1", "name": "Acme", "client_name": ""
                }))
                .set_delay(project_after),
        )
        .await;
        let posted = Arc::new(Mutex::new(Vec::new()));
        Mock::given(method("POST"))
            .and(path(DECISIONS))
            .respond_with(Recorder(posted.clone()))
            .mount(&server)
            .await;
        let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        Self {
            server,
            posted,
            _env: env,
        }
    }

    /// Answer the first read of `at` with a server error, and later ones as the test mounts them.
    async fn fail_first(&self, at: &str) {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(500))
            .up_to_n_times(1)
            .with_priority(1)
            .mount(&self.server)
            .await;
    }

    /// Hold the first read of the open project (the screen's own), and answer later ones at once.
    async fn hold_first_project(&self) {
        Mock::given(method("GET"))
            .and(path("/api/projects/active"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({
                        "id": "p1", "name": "Acme", "client_name": ""
                    }))
                    .set_delay(HELD),
            )
            .up_to_n_times(1)
            .with_priority(1)
            .mount(&self.server)
            .await;
    }

    /// The project each request for code named, in order.
    async fn code_projects(&self) -> Vec<Option<String>> {
        self.server
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.url.path() == "/api/onboard/finding-context/batch")
            .map(|r| {
                let body: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
                body["project"].as_str().map(str::to_string)
            })
            .collect()
    }

    fn stored(&self) -> Vec<String> {
        let mut keys = self.posted.lock().expect("the post log").clone();
        keys.sort();
        keys
    }

    async fn gate_reads(&self) -> Vec<String> {
        self.server
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .map(|r| r.url.path().to_string())
            .filter(|p| p.ends_with("/review/export-gate"))
            .collect()
    }
}

fn keys(lines: &[usize]) -> Vec<String> {
    let mut keys: Vec<String> = lines.iter().map(|l| key_of(*l)).collect();
    keys.sort();
    keys
}

fn screen() -> Element {
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(|| Signal::new(None::<String>));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    let report: ScanReportView =
        serde_json::from_value(scan(&[])).expect("the scan the draft belongs to");
    rsx! {
        for toast in toasts() {
            p { class: "test-toast", "{toast.message}" }
        }
        ScanResults { report }
    }
}

/// The opening tag of **Confirm all**, when the rule's header is drawn.
fn confirm_tag(html: &str) -> Option<&str> {
    tag_with(html, &format!("data-control=\"{CONFIRM_ALL}\""))
}

/// The opening tag of the first element that carries `attribute`.
fn tag_with<'a>(html: &'a str, attribute: &str) -> Option<&'a str> {
    let mark = html.find(attribute)?;
    let open = html[..mark].rfind('<')?;
    let end = mark + html[mark..].find('>')?;
    Some(&html[open..=end])
}

fn can_confirm(html: &str) -> bool {
    confirm_tag(html).is_some_and(|tag| !tag.contains("disabled"))
}

/// How many rows the triage tab `label` counts.
fn tab_count(html: &str, label: &str) -> Option<usize> {
    let at = html.find(&format!("{label} <span class=\"triage-tab-count\">"))?;
    let rest = &html[at..];
    let from = rest.find('>')? + 1;
    let to = from + rest[from..].find('<')?;
    rest[from..to].parse().ok()
}

/// The first press of **Confirm all** the screen allows, however early, reaches the store and
/// stays on the screen, though the decision store answers last.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_is_not_undone_by_a_decision_store_that_answers_late() {
    let stub = Stub::start(Duration::ZERO).await;
    answer(
        &stub.server,
        "GET",
        DECISIONS,
        store_of(&[]).set_delay(HELD),
    )
    .await;
    answer(&stub.server, "GET", GATE, gate()).await;
    let mut page = Mounted::mount_app(screen);
    page.until("Confirm all can be pressed", can_confirm).await;
    // The release gate has answered by now, so the press is not refused for want of it.
    page.pump(300).await;
    page.click(CONFIRM_ALL);
    // Well past the store's late answer.
    page.pump(2 * HELD.as_millis() as u64).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert_eq!(stub.stored(), keys(&LINES), "every decision is stored");
    assert_eq!(tab_count(&html, "Confirmed"), Some(3), "{html}");
    assert_eq!(tab_count(&html, "Unresolved"), Some(0), "{html}");
}

/// A row decided in an earlier sitting is never offered as undecided while the store is being
/// read, and is not left in the Unresolved table after.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn rows_decided_earlier_are_not_offered_again_when_the_store_answers_late() {
    let stub = Stub::start(Duration::ZERO).await;
    let earlier = [decision("e1", key_of(3), DecisionState::Ignored)];
    answer(
        &stub.server,
        "GET",
        DECISIONS,
        store_of(&earlier).set_delay(HELD),
    )
    .await;
    answer(&stub.server, "GET", GATE, gate()).await;
    let mut page = Mounted::mount_app(screen);
    let reading = page
        .until("the Queue or the wait for it", |html| {
            html.contains("Reading your decisions") || confirm_tag(html).is_some()
        })
        .await;
    page.pump(2 * HELD.as_millis() as u64).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert!(!html.contains("Reading your decisions"), "{html}");
    assert!(
        html.contains("Confirm all 2"),
        "the decided row is not in the Unresolved table: {:?}",
        confirm_tag(&html)
    );
    assert!(
        confirm_tag(&reading).is_none(),
        "nothing is offered for a decision before the decisions are read"
    );
    assert_eq!(tab_count(&html, "Ignored"), Some(1), "{html}");
}

/// The store was out of reach, **Retry** is pressed, and the reviewer decides while that read is
/// out: the answer does not undo the decision, and it is stored.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_made_while_retry_reads_the_store_is_kept_and_stored() {
    let stub = Stub::start(Duration::ZERO).await;
    stub.fail_first(DECISIONS).await;
    answer(
        &stub.server,
        "GET",
        DECISIONS,
        store_of(&[]).set_delay(HELD),
    )
    .await;
    answer(&stub.server, "GET", GATE, gate()).await;
    let mut page = Mounted::mount_app(screen);
    page.until("the banner and the Queue", |html| {
        html.contains("Decisions not loaded") && can_confirm(html)
    })
    .await;
    page.pump(300).await;
    page.click(super::scan_results::DECISIONS_RETRY_CONTROL);
    page.pump(200).await;
    page.click(CONFIRM_ALL);
    page.pump(2 * HELD.as_millis() as u64).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert!(!html.contains("Decisions not loaded"), "{html}");
    assert_eq!(tab_count(&html, "Confirmed"), Some(3), "{html}");
    assert_eq!(stub.stored(), keys(&LINES), "every decision is stored");
}

/// The saved review lands before the open project is known. The gate is read for that project
/// once it is, never for a blank one, and **Confirm all** works.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_gate_is_read_for_the_project_when_the_project_is_known_last() {
    let stub = Stub::start(Duration::from_millis(500)).await;
    answer(&stub.server, "GET", DECISIONS, store_of(&[])).await;
    answer(&stub.server, "GET", GATE, gate()).await;
    let mut page = Mounted::mount_app(screen);
    page.until("Confirm all can be pressed", can_confirm).await;
    page.click(CONFIRM_ALL);
    page.pump(1000).await;
    assert_eq!(stub.stored(), keys(&LINES), "every decision is stored");
    let reads = stub.gate_reads().await;
    assert!(
        !reads.is_empty() && reads.iter().all(|p| p == GATE),
        "{reads:?}"
    );
}

/// Until the gate has answered, the header's group decisions are off and say what they wait for;
/// the answer turns them on.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_group_decisions_are_off_until_the_release_gate_has_answered() {
    let stub = Stub::start(Duration::ZERO).await;
    answer(&stub.server, "GET", DECISIONS, store_of(&[])).await;
    answer(&stub.server, "GET", GATE, gate().set_delay(HELD)).await;
    let mut page = Mounted::mount_app(screen);
    let html = page
        .until("the rule's header", |html| confirm_tag(html).is_some())
        .await;
    let tag = confirm_tag(&html).expect("the header is drawn");
    assert!(tag.contains("disabled"), "{tag}");
    assert!(tag.contains("Waiting for the release gate"), "{tag}");
    page.until("Confirm all can be pressed", can_confirm).await;
}

/// A gate read that failed does not refuse group decisions for good: the refusal reads the gate
/// again, so trying again works.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn after_a_failed_gate_read_trying_again_works() {
    let stub = Stub::start(Duration::ZERO).await;
    answer(&stub.server, "GET", DECISIONS, store_of(&[])).await;
    stub.fail_first(GATE).await;
    answer(&stub.server, "GET", GATE, gate()).await;
    let mut page = Mounted::mount_app(screen);
    page.until("Confirm all can be pressed", can_confirm).await;
    page.click(CONFIRM_ALL);
    page.until("the refusal", |html| {
        html.contains("The release gate has not been read")
    })
    .await;
    assert!(stub.stored().is_empty(), "a refused action stores nothing");
    page.pump(500).await;
    page.click(CONFIRM_ALL);
    page.pump(1000).await;
    assert_eq!(stub.stored(), keys(&LINES), "every decision is stored");
}

const OPEN_ANOTHER: &str = "open-another";

/// A rule's header over the export panel's gate, with a control that opens another inspection.
fn header_over_the_gate() -> Element {
    use_context_provider(crate::cockpit::export_gate::HeldRows::new);
    let mut opened = use_signal(|| Option::<String>::None);
    rsx! {
        button {
            "data-control": OPEN_ANOTHER,
            onclick: move |_| opened.set(Some("insp-2".to_string())),
            "Open another inspection"
        }
        QueueRuleHeader {
            info: RuleHeaderInfo {
                rule_id: "API-1".to_string(),
                sentence: String::new(),
                bulk: Some((0, 3)),
            },
            group_slug: "api-1".to_string(),
            row_count: 3,
            on_open_hub: |()| {},
        }
        crate::cockpit::export_gate::ExportGateHost {
            project_id: "p1",
            inspection: opened(),
            p { "the export button" }
        }
    }
}

/// Another inspection is opened: until ITS gate has answered, the gate of the one before does not
/// vouch for a group decision.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn opening_another_inspection_waits_for_that_inspections_gate() {
    let stub = Stub::start(Duration::ZERO).await;
    Mock::given(method("GET"))
        .and(path(GATE))
        .respond_with(gate())
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&stub.server)
        .await;
    answer(&stub.server, "GET", GATE, gate().set_delay(HELD)).await;
    let mut page = Mounted::mount_app(header_over_the_gate);
    page.until("the first gate's answer", can_confirm).await;
    page.click(OPEN_ANOTHER);
    page.pump(300).await;
    let html = dioxus_ssr::render(&page.vdom);
    let tag = confirm_tag(&html).expect("the header is drawn");
    assert!(tag.contains("disabled"), "{tag}");
    assert!(tag.contains("Waiting for the release gate"), "{tag}");
    page.until("the second gate's answer", can_confirm).await;
    assert_eq!(stub.gate_reads().await.len(), 2);
}

/// With no open project no gate answer is on its way, so the header does not say it waits for one.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn with_no_open_project_the_group_decisions_say_so() {
    let stub = Stub::start(Duration::ZERO).await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::Value::Null))
        .with_priority(1)
        .mount(&stub.server)
        .await;
    let mut page = Mounted::mount_app(screen);
    page.until("the rule's header", |html| confirm_tag(html).is_some())
        .await;
    page.pump(HELD.as_millis() as u64).await;
    let html = dioxus_ssr::render(&page.vdom);
    let tag = confirm_tag(&html).expect("the header is drawn");
    assert!(tag.contains("disabled"), "{tag}");
    assert!(!tag.contains("Waiting for the release gate"), "{tag}");
    assert!(tag.contains("No open project"), "{tag}");
    assert!(stub.stored().is_empty() && stub.gate_reads().await.is_empty());
}

/// A read of the open project that fails does not say there is none: the screen asks again and
/// goes on to the release gate, instead of calling the project closed until it is opened anew.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_failed_read_of_the_open_project_is_not_no_project() {
    let stub = Stub::start(Duration::ZERO).await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(500))
        .up_to_n_times(4)
        .with_priority(1)
        .mount(&stub.server)
        .await;
    answer(&stub.server, "GET", DECISIONS, store_of(&[])).await;
    answer(&stub.server, "GET", GATE, gate()).await;
    let mut page = Mounted::mount_app(screen);
    let html = page
        .until("the rule's header", |html| confirm_tag(html).is_some())
        .await;
    let tag = confirm_tag(&html).expect("the header is drawn");
    assert!(!tag.contains("No open project"), "{tag}");
    let html = page.until("Confirm all can be pressed", can_confirm).await;
    assert!(!html.contains("No open project"));
    assert!(!stub.gate_reads().await.is_empty(), "the gate was read");
}

/// The toolbar's decisions over the ticked rows are group decisions too: they wait for the gate
/// like the header's, instead of being live and refusing.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_toolbars_decisions_are_off_until_the_release_gate_has_answered() {
    let stub = Stub::start(Duration::ZERO).await;
    answer(&stub.server, "GET", DECISIONS, store_of(&[])).await;
    answer(&stub.server, "GET", GATE, gate().set_delay(HELD)).await;
    let mut page = Mounted::mount_app(screen);
    let html = page
        .until("the rule's header", |html| confirm_tag(html).is_some())
        .await;
    let button = |html: &str, state| {
        let id = format!("id=\"{}\"", super::toolbar_button_id(state));
        tag_with(html, &id).expect("a toolbar button").to_string()
    };
    let decisions = [
        TriageState::Confirmed,
        TriageState::Ignored,
        TriageState::TechDebt,
        TriageState::FalsePositive,
    ];
    for state in decisions {
        let tag = button(&html, state);
        assert!(tag.contains("disabled"), "{tag}");
        assert!(tag.contains("Waiting for the release gate"), "{tag}");
    }
    let html = page.until("Confirm all can be pressed", can_confirm).await;
    for state in decisions {
        let tag = button(&html, state);
        assert!(!tag.contains("disabled"), "{tag}");
        assert!(!tag.contains("Waiting for the release gate"), "{tag}");
    }
}

/// So do the stacked view's, which is open before the gate has answered: the buttons come on
/// under the reviewer when it does.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_stacked_views_decisions_are_off_until_the_release_gate_has_answered() {
    let stub = Stub::start(Duration::ZERO).await;
    answer(&stub.server, "GET", DECISIONS, store_of(&[])).await;
    answer(&stub.server, "GET", GATE, gate().set_delay(HELD)).await;
    let mut page = Mounted::mount_app(screen);
    page.until("the rule's header", |html| confirm_tag(html).is_some())
        .await;
    page.click_id(&crate::cockpit::stack::bar_door_id(0));
    let confirm = format!("id=\"{}\"", crate::cockpit::stack::STACK_CONFIRM_ID);
    let html = page
        .until("the stacked view", |html| html.contains(&confirm))
        .await;
    let tag = tag_with(&html, &confirm).expect("the stack's Confirm");
    assert!(tag.contains("disabled"), "{tag}");
    assert!(tag.contains("Waiting for the release gate"), "{tag}");
    page.until("the stack's Confirm can be pressed", |html| {
        tag_with(html, &confirm).is_some_and(|tag| !tag.contains("disabled"))
    })
    .await;
}

/// The Queue can be drawn before the screen's own read of the open project lands (the decisions
/// are read with a read of their own). The code it asks for still names the project.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_stacked_view_asks_for_code_in_the_project_when_the_project_is_known_last() {
    let stub = Stub::start(Duration::ZERO).await;
    stub.hold_first_project().await;
    answer(&stub.server, "GET", DECISIONS, store_of(&[])).await;
    answer(&stub.server, "GET", GATE, gate()).await;
    let mut page = Mounted::mount_app(screen);
    page.until("the rule's header", |html| confirm_tag(html).is_some())
        .await;
    page.pump(2 * HELD.as_millis() as u64).await;
    page.click_id(&crate::cockpit::stack::bar_door_id(0));
    page.until("the stacked view", |html| html.contains("sk-panel"))
        .await;
    page.pump(500).await;
    let named = stub.code_projects().await;
    assert!(!named.is_empty(), "the stack asked for its code");
    assert!(
        named.iter().all(|p| p.as_deref() == Some("p1")),
        "{named:?}"
    );
}

/// **Retry** pressed twice: the first read fails after the second has answered. The banner stays
/// away and the decisions stay loaded.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_retry_that_fails_late_does_not_undo_the_retry_that_worked() {
    let stub = Stub::start(Duration::ZERO).await;
    stub.fail_first(DECISIONS).await;
    Mock::given(method("GET"))
        .and(path(DECISIONS))
        .respond_with(ResponseTemplate::new(500).set_delay(HELD))
        .up_to_n_times(1)
        .with_priority(2)
        .mount(&stub.server)
        .await;
    let earlier = [decision("e1", key_of(3), DecisionState::Ignored)];
    answer(&stub.server, "GET", DECISIONS, store_of(&earlier)).await;
    answer(&stub.server, "GET", GATE, gate()).await;
    let mut page = Mounted::mount_app(screen);
    page.until("the banner", |html| html.contains("Decisions not loaded"))
        .await;
    page.click(super::scan_results::DECISIONS_RETRY_CONTROL);
    page.pump(200).await;
    page.click(super::scan_results::DECISIONS_RETRY_CONTROL);
    page.until("the decisions", |html| {
        !html.contains("Decisions not loaded") && tab_count(html, "Ignored") == Some(1)
    })
    .await;
    page.pump(2 * HELD.as_millis() as u64).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert!(!html.contains("Decisions not loaded"), "{html}");
    assert_eq!(tab_count(&html, "Ignored"), Some(1), "{html}");
}
