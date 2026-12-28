//! The old Queue's rule header waits for the release gate before it offers a group decision.
//!
//! Only the old screens have that header. The one table asks the gate nothing: every row the
//! server sends says itself whether it is held and whether it needs a decision of its own, and a
//! group decision is planned from those rows. What was here about the decision store answering
//! late, Retry and the project is in `decision_store_agreement_tests`, over the one table.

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
            kept: Vec::new(),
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
    use_context_provider(AuditJobs::default);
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
    let mark = html.find(&format!("data-control=\"{CONFIRM_ALL}\""))?;
    let open = html[..mark].rfind('<')?;
    let end = mark + html[mark..].find('>')?;
    Some(&html[open..=end])
}

fn can_confirm(html: &str) -> bool {
    confirm_tag(html).is_some_and(|tag| !tag.contains("disabled"))
}

/// Until the gate has answered, the header's group decisions are off and say what they wait for;
/// the answer turns them on.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_group_decisions_are_off_until_the_release_gate_has_answered() {
    let _old = crate::cockpit::old_screens::for_this_test();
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
    let _old = crate::cockpit::old_screens::for_this_test();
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
