//! What Propose rules makes of each real failure (#1187): the request goes to a stand-in server
//! and to a closed port, and each answer must name its cause. No model is called.

use super::propose::propose_rules_with;
use camerata_ui::app_folder::AppFolder;
use camerata_ui_core::propose_failure::ProposeFailure;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn repos() -> Vec<String> {
    vec!["acme/portal".to_string()]
}

fn client() -> reqwest::Client {
    reqwest::Client::new()
}

async fn answering(template: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/scan"))
        .respond_with(template)
        .mount(&server)
        .await;
    server
}

async fn failure_for(template: ResponseTemplate) -> ProposeFailure {
    let server = answering(template).await;
    propose_rules_with(&client(), &server.uri(), &AppFolder::default(), &repos())
        .await
        .err()
        .expect("the attempt failed")
}

#[tokio::test]
async fn a_report_is_returned_and_the_request_names_the_repositories() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/scan"))
        .and(body_json(serde_json::json!({ "repos": ["acme/portal"] })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "repos": ["acme/portal"],
            "files_scanned": 4,
            "findings": [],
            "proposed_rules": [],
            "gated": false
        })))
        .expect(1)
        .mount(&server)
        .await;
    let report = propose_rules_with(&client(), &server.uri(), &AppFolder::default(), &repos())
        .await
        .expect("a report");
    assert_eq!(report.repos, repos());
}

#[tokio::test]
async fn each_status_class_names_its_cause() {
    for (status, cause) in [
        (401, ProposeFailure::NoKey),
        (403, ProposeFailure::NoKey),
        (422, ProposeFailure::ModelRefused),
        (408, ProposeFailure::Timeout),
        (504, ProposeFailure::Timeout),
        (502, ProposeFailure::Network),
        (503, ProposeFailure::Network),
    ] {
        assert_eq!(
            failure_for(ResponseTemplate::new(status)).await,
            cause,
            "HTTP {status}"
        );
    }
}

#[tokio::test]
async fn an_unplaced_status_is_unknown_with_the_servers_words() {
    let failure = failure_for(ResponseTemplate::new(500).set_body_string("disk on fire")).await;
    let ProposeFailure::Unknown(detail) = failure else {
        panic!("expected Unknown, got {failure:?}");
    };
    assert!(detail.contains("HTTP 500"), "{detail}");
    assert!(detail.contains("disk on fire"), "{detail}");
}

#[tokio::test]
async fn an_answer_that_is_not_a_report_is_unknown_never_silence() {
    let failure =
        failure_for(ResponseTemplate::new(200).set_body_string("<html>oops</html>")).await;
    assert!(matches!(failure, ProposeFailure::Unknown(_)), "{failure:?}");
}

#[tokio::test]
async fn a_closed_port_is_a_network_failure() {
    // A real refused connection: bind to find a free port, then let go of it.
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        listener.local_addr().expect("an address").port()
    };
    let failure = propose_rules_with(
        &client(),
        &format!("http://127.0.0.1:{port}"),
        &AppFolder::default(),
        &repos(),
    )
    .await
    .err()
    .expect("the attempt failed");
    assert_eq!(failure, ProposeFailure::Network);
}

#[tokio::test]
async fn a_client_timeout_is_a_timeout() {
    // The stand-in answers after 3 s; the client gives up after 150 ms. The delay is the
    // server's, the short limit is the test's: nothing waits for the full 3 s.
    let server =
        answering(ResponseTemplate::new(200).set_delay(std::time::Duration::from_secs(3))).await;
    let impatient = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(150))
        .build()
        .expect("a client");
    let failure = propose_rules_with(&impatient, &server.uri(), &AppFolder::default(), &repos())
        .await
        .err()
        .expect("the attempt failed");
    assert_eq!(failure, ProposeFailure::Timeout);
}

#[tokio::test]
async fn a_report_that_names_no_repository_is_an_unreadable_repository() {
    let failure = failure_for(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "repos": [],
        "files_scanned": 0,
        "findings": [],
        "proposed_rules": [],
        "gated": false,
        "message": "acme/portal: scan failed (the repository folder could not be read: it is not a folder on this machine)"
    })))
    .await;
    let ProposeFailure::RepoUnreadable(detail) = failure else {
        panic!("expected RepoUnreadable, got {failure:?}");
    };
    assert!(detail.contains("acme/portal"), "{detail}");
}

#[tokio::test]
async fn a_blocked_report_is_a_refusal_with_the_servers_sentence() {
    // The server refuses a folder that is gone with a blocked report: nothing was proposed, and
    // its sentence names the repository. That is a failure with a Retry, not a report.
    let why = "Cannot inspect 1 of 1 repositories: acme/portal (/work/acme-portal is not a local git clone). Set the folder for each one.";
    let failure = failure_for(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "repos": ["acme/portal"],
        "files_scanned": 0,
        "findings": [],
        "proposed_rules": [],
        "gated": false,
        "blocked": true,
        "message": why
    })))
    .await;
    assert_eq!(failure, ProposeFailure::Refused(why.to_string()));
}

// ── The notice, rendered ─────────────────────────────────────────────────────────────────

mod notice {
    use super::super::onboard::ProposeFailureNotice;
    use camerata_ui_core::propose_failure::ProposeFailure;
    use dioxus::prelude::*;

    #[derive(Clone, PartialEq, Props)]
    struct Case {
        failure: ProposeFailure,
        busy: bool,
    }

    fn harness(case: Case) -> Element {
        rsx! {
            ProposeFailureNotice { failure: case.failure, busy: case.busy, on_retry: move |_| {} }
        }
    }

    fn render(failure: ProposeFailure, busy: bool) -> String {
        let mut vdom = VirtualDom::new_with_props(harness, Case { failure, busy });
        vdom.rebuild_in_place();
        dioxus_ssr::render(&vdom)
    }

    /// The opening tag of the Retry button.
    fn retry_tag(html: &str) -> String {
        let at = html
            .find(">Retry<")
            .unwrap_or_else(|| panic!("no Retry: {html}"));
        let start = html[..at].rfind("<button").expect("inside a button");
        html[start..=at].to_string()
    }

    #[test]
    fn every_cause_shows_its_sentence_and_a_retry_that_can_be_pressed() {
        for failure in [
            ProposeFailure::NoKey,
            ProposeFailure::ModelRefused,
            ProposeFailure::Network,
            ProposeFailure::Timeout,
            ProposeFailure::RepoUnreadable("acme/portal: not a folder".to_string()),
            ProposeFailure::Refused("acme/portal is not a local git clone.".to_string()),
            ProposeFailure::Unknown("HTTP 500".to_string()),
        ] {
            let html = render(failure.clone(), false);
            assert!(html.contains("role=\"alert\""), "{html}");
            assert!(
                html.contains(&format!("data-cause=\"{}\"", failure.cause())),
                "{html}"
            );
            // The sentence is on the page (the renderer escapes the text it writes).
            let first_words: String = failure.message().chars().take(24).collect();
            assert!(html.contains(&first_words), "{failure:?}: {html}");
            assert!(
                !retry_tag(&html).contains("disabled"),
                "Retry is pressable: {html}"
            );
        }
    }

    #[test]
    fn retry_is_off_while_an_attempt_is_running() {
        let html = render(ProposeFailure::Network, true);
        assert!(retry_tag(&html).contains("disabled"), "{html}");
    }
}

// ── The resume path (Run what remains) shows a failed proposal too ────────────────────────

mod resume {
    use super::super::onboard::{ProposeFailureNotice, ProposePartialNotice};
    use super::super::propose::{show_resumed_report_with, ProposeState};
    use camerata_ui::app_folder::AppFolder;
    use camerata_ui_core::propose_failure::ProposeFailure;
    use dioxus::prelude::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[derive(Clone, PartialEq, Props)]
    struct Case {
        base: String,
        repos: Vec<String>,
    }

    /// The Inspection screen's three signals and the notice, with the resume fetch running once.
    fn harness(case: Case) -> Element {
        let state = ProposeState {
            scan: use_signal(|| None),
            failure: use_signal(|| Option::<ProposeFailure>::None),
            partial: use_signal(|| Option::<String>::None),
        };
        use_hook(|| {
            spawn(async move {
                show_resumed_report_with(
                    &reqwest::Client::new(),
                    &case.base,
                    &AppFolder::default(),
                    &case.repos,
                    state,
                )
                .await;
            })
        });
        rsx! {
            if state.scan.read().is_some() {
                p { class: "proposed", "proposed" }
            }
            if let Some(failure) = state.failure.read().clone() {
                ProposeFailureNotice { failure, busy: false, on_retry: move |_| {} }
            }
            if let Some(said) = state.partial.read().clone() {
                ProposePartialNotice { said }
            }
        }
    }

    /// The screen after the resume fetch has answered.
    async fn screen_after_resume(answer: serde_json::Value, repos: &[&str]) -> String {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/onboard/scan"))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
            .mount(&server)
            .await;
        let case = Case {
            base: server.uri(),
            repos: repos.iter().map(|r| r.to_string()).collect(),
        };
        let mut vdom = VirtualDom::new_with_props(harness, case);
        vdom.rebuild_in_place();
        for _ in 0..100 {
            let _ =
                tokio::time::timeout(std::time::Duration::from_millis(20), vdom.wait_for_work())
                    .await;
            let _ = vdom.render_immediate_to_vec();
            let html = dioxus_ssr::render(&vdom);
            if html.contains("propose-failure") || html.contains("class=\"proposed\"") {
                return html;
            }
        }
        dioxus_ssr::render(&vdom)
    }

    #[tokio::test]
    async fn a_blocked_report_on_resume_shows_the_servers_reason_and_a_retry() {
        let why = "Cannot inspect 1 of 1 repositories: acme/portal (/work/acme-portal is not a local git clone).";
        let html = screen_after_resume(
            serde_json::json!({
                "repos": ["acme/portal"], "files_scanned": 0, "findings": [],
                "proposed_rules": [], "gated": false, "blocked": true, "message": why
            }),
            &["acme/portal"],
        )
        .await;
        assert!(html.contains("role=\"alert\""), "{html}");
        assert!(html.contains("data-cause=\"refused\""), "{html}");
        assert!(html.contains("is not a local git clone"), "{html}");
        assert!(html.contains(">Retry<"), "{html}");
        assert!(
            !html.contains("class=\"proposed\""),
            "no report was shown: {html}"
        );
    }

    #[tokio::test]
    async fn a_report_naming_no_repository_on_resume_shows_why_and_a_retry() {
        let html = screen_after_resume(
            serde_json::json!({
                "repos": [], "files_scanned": 0, "findings": [], "proposed_rules": [],
                "gated": false, "message": "acme/portal: scan failed (not a folder on this machine)"
            }),
            &["acme/portal"],
        )
        .await;
        assert!(html.contains("data-cause=\"repo_unreadable\""), "{html}");
        assert!(html.contains("not a folder on this machine"), "{html}");
        assert!(html.contains(">Retry<"), "{html}");
    }

    #[tokio::test]
    async fn a_report_on_resume_is_shown_with_no_notice() {
        let html = screen_after_resume(
            serde_json::json!({
                "repos": ["acme/portal"], "files_scanned": 3, "findings": [],
                "proposed_rules": [], "gated": false
            }),
            &["acme/portal"],
        )
        .await;
        assert!(html.contains("class=\"proposed\""), "{html}");
        assert!(!html.contains("propose-failure"), "{html}");
        assert!(!html.contains("propose-partial"), "{html}");
    }

    #[tokio::test]
    async fn a_partial_report_on_resume_names_the_repositories_it_left_out() {
        let html = screen_after_resume(
            serde_json::json!({
                "repos": ["acme/portal"], "files_scanned": 3, "findings": [],
                "proposed_rules": [], "gated": false,
                "message": "acme/billing: scan failed (not a folder on this machine)"
            }),
            &["acme/portal", "acme/billing"],
        )
        .await;
        assert!(
            html.contains("class=\"proposed\""),
            "the rules are still shown: {html}"
        );
        assert!(html.contains("propose-partial"), "{html}");
        assert!(html.contains("Not read: acme/billing."), "{html}");
        assert!(
            html.contains("not a folder on this machine"),
            "the servers reason: {html}"
        );
        assert!(
            !html.contains("propose-failure"),
            "a partial proposal is not a failure: {html}"
        );
    }
}
