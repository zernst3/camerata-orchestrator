//! The repositories picked before **Propose rules** stay picked while the operator is on another
//! screen. With a project of 13 repositories and no API key saved yet, a visit to Settings used to
//! empty the list and every folder had to be browsed to again.

use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::click_harness::{no_draft_saved, pick_next, Mounted};

/// `id` is the project the server has open.
async fn open_project(server: &MockServer, id: &str) -> wiremock::MockGuard {
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": id, "name": id, "client_name": ""
        })))
        .mount_as_scoped(server)
        .await
}

/// The folder `/work/acme-widgets` holds the repository `acme/widgets`.
async fn a_folder_can_be_picked(server: &MockServer) {
    for (at, body) in [
        (
            "/api/git/detect-repo",
            serde_json::json!({ "ok": true, "repo": "acme/widgets", "github": true, "onboarded": false }),
        ),
        ("/api/repo-path", serde_json::json!({ "ok": true })),
    ] {
        Mock::given(method("POST"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(server)
            .await;
    }
}

const CHIP: &str = "onboard-repo-chip-name\">acme/widgets<";

/// The Inspection screen with that repository picked.
async fn screen_with_a_picked_repository() -> Mounted {
    let mut screen = Mounted::mount_app(project);
    screen.pump(200).await;
    pick_next("/work/acme-widgets");
    screen.click("browse-repo-folder");
    screen
        .until("the picked repository", |html| html.contains(CHIP))
        .await;
    screen
}

const SWITCH: &str = "switch-screen";

/// The open project with its Inspection screen, and a way to another screen and back.
fn project() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Onboard));
    use_context_provider(AuditJobs::default);
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    let picked = use_signal(PickedList::default);
    use_context_provider(|| PickedRepos(picked));
    let mut elsewhere = use_signal(|| false);
    rsx! {
        button { "data-control": SWITCH, onclick: move |_| elsewhere.toggle(), "Switch" }
        if elsewhere() {
            p { "Another screen" }
        } else {
            OnboardView { connection: None }
        }
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_picked_repositories_stay_with_the_project_they_were_picked_for() {
    let server = MockServer::start().await;
    let first = open_project(&server, "p1").await;
    a_folder_can_be_picked(&server).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let chip = CHIP;
    let mut screen = screen_with_a_picked_repository().await;

    screen.click(SWITCH);
    screen
        .until("the other screen", |html| html.contains("Another screen"))
        .await;
    screen.click(SWITCH);
    screen
        .until("the repository still picked", |html| html.contains(chip))
        .await;

    // The Rules screen can open another project: the first one's list is not offered there.
    screen.click(SWITCH);
    screen
        .until("the other screen", |html| html.contains("Another screen"))
        .await;
    drop(first);
    let _second = open_project(&server, "p2").await;
    screen.click(SWITCH);
    let html = screen
        .until("the other project's Inspection screen", |html| {
            html.contains("No repos yet")
        })
        .await;
    screen.pump(300).await;
    assert!(!html.contains(chip) && !dioxus_ssr::render(&screen.vdom).contains(chip));
}

/// The screen is opened again while the server cannot say which project is open. The list is kept:
/// it is back as soon as the server answers, also when the screen was left before that.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_picked_repositories_are_kept_when_the_open_project_cannot_be_read() {
    let server = MockServer::start().await;
    let first = open_project(&server, "p1").await;
    a_folder_can_be_picked(&server).await;
    no_draft_saved(&server).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = screen_with_a_picked_repository().await;

    drop(first);
    for _ in 0..2 {
        screen.click(SWITCH);
        screen
            .until("the other screen", |html| html.contains("Another screen"))
            .await;
        screen.click(SWITCH);
        screen
            .until("the Inspection screen", |html| {
                html.contains("No repos yet")
            })
            .await;
        screen.pump(300).await;
    }
    let _first = open_project(&server, "p1").await;
    screen
        .until("the repository still picked", |html| html.contains(CHIP))
        .await;
}

/// The server cannot say what is saved. **Propose rules** clears the saved draft, so it waits, and
/// gives way to the draft once that is read.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_proposal_does_not_clear_a_draft_that_was_not_read() {
    let server = MockServer::start().await;
    let _first = open_project(&server, "p1").await;
    a_folder_can_be_picked(&server).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let away = Mock::given(method("GET"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(500))
        .mount_as_scoped(&server)
        .await;
    let mut screen = screen_with_a_picked_repository().await;
    let says = "The saved onboarding draft could not be loaded";
    screen.until("the reason", |html| html.contains(says)).await;
    screen.click(CTRL_PROPOSE);
    screen.pump(300).await;

    drop(away);
    let scan = serde_json::json!({
        "repos": ["acme/stored"], "files_scanned": 1, "findings": [], "proposed_rules": [],
        "gated": false,
    });
    Mock::given(method("GET"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "scan": scan })))
        .mount(&server)
        .await;
    let html = screen
        .until("the saved draft", |html| {
            html.contains("Set up a new inspection")
        })
        .await;
    assert!(!html.contains(says), "{html}");
    screen.pump(300).await;
    let asked = server.received_requests().await.unwrap();
    let asked: Vec<_> = asked.iter().map(|r| r.url.path()).collect();
    assert!(!asked.contains(&"/api/onboard/draft/clear"), "{asked:?}");
    assert!(!asked.contains(&"/api/onboard/scan"), "{asked:?}");
}
