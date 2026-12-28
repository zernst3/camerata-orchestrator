//! A draft save the server refuses is said on screen, in one line with the reason, and never
//! dropped silently (#1579). Mounts the real results view against a fake BFF.

use super::*;
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn scan_with(findings: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "repos": ["me/api"], "files_scanned": 1, "findings": findings,
        "proposed_rules": [], "gated": false
    })
}

fn findings() -> serde_json::Value {
    serde_json::json!([
        { "repo": "me/api", "path": "src/a.rs", "line": 9, "rule_id": "R-B",
          "severity": "high", "snippet": "a", "detail": "d", "status": "active",
          "kind": "defect" },
    ])
}

fn results() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(AuditJobs::default);
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    let report: ScanReportView = serde_json::from_value(scan_with(&serde_json::json!([])))
        .expect("the scan the draft belongs to");
    rsx! { ScanResults { report } }
}

async fn pump(vdom: &mut VirtualDom, ms: u64) {
    let mut turns = crate::click_harness::PageTurns::over(Duration::from_millis(ms));
    while turns.next(vdom).await {
        let _ = vdom.render_immediate_to_vec();
    }
}

/// The results screen over a fake server whose draft save answers `save`. Returns the screen.
async fn screen_with_save_answer(save: ResponseTemplate) -> String {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "scan": scan_with(&serde_json::json!([])),
            "audit": scan_with(&findings()),
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/draft"))
        .respond_with(save)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "p1", "name": "Acme", "client_name": ""
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/decisions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "decisions": [], "standings": [], "migrated_from_draft": true,
            "latest_run_id": "insp-1"
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut vdom = VirtualDom::new(results);
    vdom.rebuild_in_place();
    pump(&mut vdom, 800).await;
    dioxus_ssr::render(&vdom)
}

const REFUSAL: &str =
    "The review draft is 101 MB, over the limit of 96 MB for one save. It was not saved.";

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_draft_save_is_said_on_screen_with_the_servers_reason() {
    let html = screen_with_save_answer(ResponseTemplate::new(413).set_body_json(
        serde_json::json!({ "ok": false, "code": "body_too_large", "message": REFUSAL }),
    ))
    .await;
    assert!(
        html.contains(&format!("Draft not saved: {REFUSAL}")),
        "the refusal is on screen: {html}"
    );
    assert!(
        !html.contains("Auto-saved at"),
        "a failed save is not shown as saved: {html}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refusal_with_no_message_names_the_status() {
    let html = screen_with_save_answer(
        ResponseTemplate::new(413).set_body_string("length limit exceeded"),
    )
    .await;
    assert!(
        html.contains("Draft not saved: the server answered 413 Payload Too Large."),
        "{html}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_saved_draft_shows_the_check_and_no_error() {
    let html = screen_with_save_answer(
        ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })),
    )
    .await;
    assert!(html.contains("Auto-saved at"), "{html}");
    assert!(!html.contains("Draft not saved"), "{html}");
}

/// A server that takes every draft and every decision.
async fn taking_server(status: u16) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(status).set_body_json(serde_json::json!({
                "ok": status == 200, "message": REFUSAL,
            })),
        )
        .mount(&server)
        .await;
    server
}

/// Save `mark` as the draft and give back what the screen heard of it.
async fn heard_of_a_save(queue: &DraftSaves, mark: &str) -> Vec<Result<(), String>> {
    let draft: OnboardingDraft = serde_json::from_value(serde_json::json!({
        "scan": scan_with(&serde_json::json!([])), "viewed_repo": mark,
    }))
    .expect("draft");
    let mut heard = Vec::new();
    let p1 = async || "p1".to_string();
    save_onboarding_draft_ordered(queue, &AppFolder::default(), p1, draft, |_, outcome| {
        heard.push(outcome)
    })
    .await;
    heard
}

async fn posts(server: &MockServer) -> Vec<wiremock::Request> {
    let mut requests = server.received_requests().await.unwrap_or_default();
    requests.retain(|r| r.method.as_str() == "POST");
    requests
}

async fn saved_marks(server: &MockServer) -> Vec<String> {
    let requests = posts(server).await;
    let mark = |body: &[u8]| serde_json::from_slice::<serde_json::Value>(body).unwrap();
    requests
        .iter()
        .map(|r| mark(&r.body)["viewed_repo"].as_str().unwrap().to_string())
        .collect()
}

/// The server is gone and comes back: nobody changes anything meanwhile, and the draft is stored.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_draft_no_server_took_is_sent_again_until_one_does() {
    let server = taking_server(200).await;
    let gone = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", "http://127.0.0.1:9");
    let queue = DraftSaves::default();
    let (heard, _back) = tokio::join!(heard_of_a_save(&queue, "first"), async {
        tokio::time::sleep(DECISION_RETRY * 2).await;
        drop(gone);
        camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri())
    });
    assert!(heard.len() > 1, "{heard:?}");
    assert!(heard[0].is_err(), "the screen says so meanwhile");
    assert_eq!(heard.last(), Some(&Ok(())));
    assert_eq!(saved_marks(&server).await, ["first"]);
    assert!(queue.borrow().is_idle());
}

/// A change made meanwhile replaces the draft that waits.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_newer_draft_goes_in_place_of_the_one_that_waits() {
    let server = taking_server(200).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let queue = DraftSaves::default();
    crate::server_line::LINE.hold(true);
    tokio::join!(heard_of_a_save(&queue, "first"), async {
        heard_of_a_save(&queue, "second").await;
        tokio::time::sleep(DECISION_RETRY / 2).await;
        crate::server_line::LINE.hold(false);
    });
    assert_eq!(saved_marks(&server).await, ["second"]);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_draft_the_server_refused_is_not_sent_again() {
    let server = taking_server(413).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let heard = heard_of_a_save(&DraftSaves::default(), "first").await;
    assert_eq!(heard, [Err(REFUSAL.to_string())]);
    assert_eq!(saved_marks(&server).await.len(), 1);
}

/// A server that answers on the address and is not known to be this app's gets no decision, in no
/// form, and none is read from it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn no_decision_goes_to_a_server_that_is_not_known_to_be_the_apps() {
    use camerata_ui_core::decision_sync::{DecisionTransport, OpError};
    let server = taking_server(200).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let store = HttpDecisions {
        folder: AppFolder::default(),
        project_id: "p1".to_string(),
    };
    let migrate = serde_json::from_value(serde_json::json!({
        "migrated_from_draft": true, "dispositions": {},
    }))
    .unwrap();
    let decision = serde_json::from_value(serde_json::json!({
        "scope": "site", "key": "k", "state": "confirmed",
    }))
    .unwrap();
    crate::server_line::LINE.hold(true);
    let answers = [
        store.post(&decision).await.map(|_| ()),
        store.revoke("d1", false).await,
        store.migrate(&migrate).await,
    ];
    let read = store.fetch().await;
    crate::server_line::LINE.hold(false);
    for answer in answers {
        assert!(matches!(answer, Err(OpError::Unreachable(_))), "{answer:?}");
    }
    assert!(read.is_none());
    assert_eq!(server.received_requests().await.unwrap().len(), 0);

    let _ = store.post(&decision).await;
    assert_eq!(posts(&server).await.len(), 1);
}

/// A request that reaches nobody says at once that the server is gone, without waiting for the
/// next look at it: the one that answers next may be anybody's.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_lost_draft_or_decision_holds_everything_until_the_server_was_looked_at() {
    use crate::server_line::LINE;
    use camerata_ui_core::decision_sync::DecisionTransport;
    let gone = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", "http://127.0.0.1:9");
    let _watched = LINE.watched();
    let draft: OnboardingDraft = serde_json::from_value(serde_json::json!({
        "scan": scan_with(&serde_json::json!([])),
    }))
    .unwrap();
    let store = HttpDecisions {
        folder: AppFolder::default(),
        project_id: "p1".to_string(),
    };
    assert!(save_onboarding_draft(&AppFolder::default(), "p1", &draft)
        .await
        .is_err());
    let after_the_draft = LINE.holds();
    LINE.hold(false);
    assert!(store.revoke("d1", false).await.is_err());
    let after_the_decision = LINE.holds();
    drop(gone);

    let server = taking_server(200).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let held = save_onboarding_draft(&AppFolder::default(), "p1", &draft).await;
    let clear = clear_onboarding_draft(&AppFolder::default(), "p1").await;
    LINE.hold(false);
    assert!(after_the_draft && after_the_decision);
    assert!(matches!(held, Err(DraftNotSaved::Waits(_))), "{held:?}");
    assert!(clear.is_err(), "and it says so");
    assert_eq!(server.received_requests().await.unwrap().len(), 0);
}

/// Save a draft of `project` as the results screen does, over and over until a server takes it.
pub(crate) async fn save_until_taken(
    folder: &AppFolder,
    project: &str,
    mark: &str,
) -> Vec<Result<(), String>> {
    let draft: OnboardingDraft = serde_json::from_value(serde_json::json!({
        "scan": scan_with(&serde_json::json!([])), "viewed_repo": mark,
    }))
    .expect("draft");
    let mut heard = Vec::new();
    let project = async || project.to_string();
    let queue = DraftSaves::default();
    let hear = |_: &OnboardingDraft, outcome| heard.push(outcome);
    save_onboarding_draft_ordered(&queue, folder, project, draft, hear).await;
    heard
}

/// A server on the data folder `id`, which answers every write with `status` and `answer`. No draft is saved there.
async fn server_of_folder(id: &str, status: u16, answer: serde_json::Value) -> MockServer {
    let server = MockServer::start().await;
    crate::click_harness::no_draft_saved(&server).await;
    let health = ResponseTemplate::new(200)
        .insert_header(camerata_api_types::DATA_FOLDER_HEADER, id)
        .set_body_json(serde_json::json!({}));
    Mock::given(path("/api/health"))
        .respond_with(health)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(status).set_body_json(answer))
        .mount(&server)
        .await;
    server
}

/// Every draft and decision names the folder the window was opened on, also to a server on another
/// one. That server's refusal is no answer to what waits: it goes to the app's own server later.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_window_names_the_folder_it_was_opened_on_whoever_answers_later() {
    use camerata_ui_core::decision_sync::{DecisionTransport, OpError};
    let own = server_of_folder("ours", 200, serde_json::json!({})).await;
    let refusal = serde_json::json!({
        "ok": false, "code": OTHER_DATA_FOLDER, "message": "This server uses another data folder.",
    });
    let other = server_of_folder("theirs", 409, refusal).await;
    let folder = AppFolder::default();
    folder.learn(&own.uri()).await.unwrap();

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", other.uri());
    let draft: OnboardingDraft = serde_json::from_value(serde_json::json!({
        "scan": scan_with(&serde_json::json!([])),
    }))
    .unwrap();
    let store = HttpDecisions {
        folder: folder.clone(),
        project_id: "proj-1".to_string(),
    };
    let decision = serde_json::from_value(serde_json::json!({
        "scope": "site", "key": "k", "state": "confirmed",
    }))
    .unwrap();
    let saved = save_onboarding_draft(&folder, "proj-1", &draft).await;
    assert!(matches!(saved, Err(DraftNotSaved::Waits(_))), "{saved:?}");
    let cleared = clear_onboarding_draft(&folder, "proj-1").await;
    let said = "The saved draft was not cleared: This server uses another data folder.";
    assert_eq!(cleared, Err(said.to_string()));
    for refused in [
        store.post(&decision).await.map(|_| ()),
        store.revoke("d1", false).await,
    ] {
        assert!(
            matches!(refused, Err(OpError::Unreachable(_))),
            "{refused:?}"
        );
    }
    let withdraw = queue_table::RulingAction::Withdraw("s1".to_string());
    let ruled = post_ruling(&folder, "proj-1", "me/api", "R-B", &withdraw, None).await;
    assert!(ruled.is_err());

    let sent = posts(&other).await;
    assert_eq!(sent.len(), 5);
    for request in sent {
        let named = request.headers.get(camerata_api_types::DATA_FOLDER_HEADER);
        assert_eq!(named.unwrap(), "ours", "{}", request.url);
    }
}

/// The results of a scan until **Set up a new inspection**, with the message it may leave.
fn results_until_started_over() -> Element {
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let scan = use_context_provider(|| {
        let report = serde_json::from_value(scan_with(&serde_json::json!([]))).ok();
        Signal::new(report as Option<ScanReportView>)
    });
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(AuditJobs::default);
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    rsx! {
        for toast in toasts.read().iter() {
            p { "{toast.message}" }
        }
        match scan() {
            Some(report) => rsx! { ScanResults { report } },
            None => rsx! { p { "Started over" } },
        }
    }
}

async fn start_over(screen: &mut crate::click_harness::Mounted) {
    screen
        .until("the button and what it leaves", |html| {
            html.contains("Set up a new inspection")
                && html.contains("Your earlier inspections and decisions are kept.")
        })
        .await;
    screen.click(CTRL_START_OVER);
    screen
        .until("the question", |html| {
            html.contains("Confirm: set up a new inspection")
        })
        .await;
    screen.click(CTRL_START_OVER);
}

/// **Set up a new inspection** leaves the results only when the draft was cleared.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn start_over_clears_nothing_and_says_so_when_the_server_is_not_there() {
    let server = server_of_folder("ours", 200, serde_json::json!({ "ok": true })).await;
    let here = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = crate::click_harness::Mounted::mount_app(results_until_started_over);
    screen
        .until("the results", |html| html.contains("Auto-saved at"))
        .await;
    drop(here);
    let gone = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", "http://127.0.0.1:9");
    start_over(&mut screen).await;
    let html = screen
        .until("why", |html| {
            html.contains("The saved draft was not cleared")
        })
        .await;
    assert!(!html.contains("Started over"), "{html}");

    drop(gone);
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    start_over(&mut screen).await;
    screen
        .until("a new start", |html| html.contains("Started over"))
        .await;
}

/// What a screen asks when it opens: the reason it was given no draft, if it was given none.
pub(crate) async fn why_no_draft_was_read(folder: &AppFolder) -> Option<String> {
    let read = load_onboarding_draft(folder).await;
    read.err().map(|e| e.message)
}

/// What **Set up a new inspection** asks of the server.
pub(crate) async fn clear_the_draft(folder: &AppFolder, project: &str) -> Result<(), String> {
    clear_onboarding_draft(folder, project).await
}
