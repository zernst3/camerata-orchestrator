//! The repositories picked before **Propose rules** stay picked while the operator is on another
//! screen. With a project of 13 repositories and no API key saved yet, a visit to Settings used to
//! empty the list and every folder had to be browsed to again.

use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::click_harness::{pick_next, Mounted};

const SWITCH: &str = "switch-screen";

/// The open project with its Inspection screen, and a way to another screen and back.
fn project() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Onboard));
    use_context_provider(|| Signal::new(None::<String>));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    let picked = use_signal(String::new);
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
async fn the_picked_repositories_are_still_there_after_a_visit_to_another_screen() {
    let server = MockServer::start().await;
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
            .mount(&server)
            .await;
    }
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let chip = "onboard-repo-chip-name\">acme/widgets<";

    let mut screen = Mounted::mount_app(project);
    screen.pump(200).await;
    pick_next("/work/acme-widgets");
    screen.click("browse-repo-folder");
    screen
        .until("the picked repository", |html| html.contains(chip))
        .await;

    screen.click(SWITCH);
    screen
        .until("the other screen", |html| html.contains("Another screen"))
        .await;
    screen.click(SWITCH);
    screen
        .until("the repository still picked", |html| html.contains(chip))
        .await;
}
