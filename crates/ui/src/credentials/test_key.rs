//! **Test key** on the Anthropic API key's row (#575): asks the server whether the saved key works
//! and shows the answer beside the button. The check is one free call and never sends an unsaved
//! key: what is typed in the field has to be saved first.

use camerata_api_types::credentials::{KeyCheck, KeyCheckResp};
use dioxus::prelude::*;

/// The button's html id and `data-control` mark.
pub(crate) const TEST_KEY_ID: &str = "credential-test-anthropic_api_key";
/// The html id of the answer beside it.
pub(crate) const TEST_KEY_ANSWER_ID: &str = "credential-test-answer-anthropic_api_key";

const NO_ANSWER: &str = "The key was not tested: the app's server did not answer. Try again.";

/// One answer on screen.
#[derive(Clone, PartialEq, Debug)]
struct Answer {
    works: bool,
    text: String,
}

/// Where the row's key test stands. The row keeps it, so that saving or removing the key takes
/// the old key's answer away.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct KeyTest {
    /// Counts the tests and the changes of the key: an answer that arrives after a change is
    /// about a key that is no longer saved and is dropped.
    round: Signal<u32>,
    asking: Signal<bool>,
    answer: Signal<Option<Answer>>,
}

pub(super) fn use_key_test() -> KeyTest {
    KeyTest {
        round: use_signal(|| 0),
        asking: use_signal(|| false),
        answer: use_signal(|| None),
    }
}

impl KeyTest {
    /// The key was saved or removed: forget what was said, or is about to be said, of the old one.
    pub(super) fn forget(mut self) {
        self.round += 1;
        self.asking.set(false);
        self.answer.set(None);
    }

    fn ask(mut self) {
        // A second click before the button is off is the same press.
        if *self.asking.peek() {
            return;
        }
        self.forget();
        self.asking.set(true);
        let asked = *self.round.peek();
        spawn(async move {
            let answer = test_saved_key().await;
            if *self.round.peek() == asked {
                self.answer.set(Some(answer));
                self.asking.set(false);
            }
        });
    }
}

/// `POST /api/credentials/anthropic_api_key/test`: the server's words, whichever way it went.
async fn test_saved_key() -> Answer {
    let asked = reqwest::Client::new()
        .post(format!(
            "{}/api/credentials/{}/test",
            crate::bff_base(),
            super::ANTHROPIC_API_KEY
        ))
        .send()
        .await;
    let body: serde_json::Value = match asked {
        Ok(resp) => resp.json().await.unwrap_or_default(),
        Err(_) => serde_json::Value::Null,
    };
    match serde_json::from_value::<KeyCheckResp>(body.clone()) {
        Ok(said) => Answer {
            works: said.answer == KeyCheck::Works,
            text: said.message,
        },
        Err(_) => Answer {
            works: false,
            text: body["message"].as_str().unwrap_or(NO_ANSWER).to_string(),
        },
    }
}

/// The button and its answer. `unsaved` is true while the field holds a value that is not saved.
#[component]
pub(super) fn TestKey(test: KeyTest, unsaved: bool) -> Element {
    let asking = (test.asking)();
    let why = if unsaved {
        "Save the new key first. The test asks about the saved key."
    } else {
        "Ask Anthropic whether the saved key works. The call is free."
    };
    rsx! {
        div { class: "credentials-key-test",
            button {
                id: "{TEST_KEY_ID}",
                "data-control": TEST_KEY_ID,
                class: "btn-secondary",
                title: "{why}",
                disabled: asking || unsaved,
                onclick: move |_| test.ask(),
                if asking { "Testing…" } else { "Test key" }
            }
            span {
                id: "{TEST_KEY_ANSWER_ID}",
                class: "credentials-key-answer",
                role: "status",
                if let Some(answer) = (test.answer)() {
                    span {
                        class: if answer.works { "credentials-key-works" } else { "credentials-key-refused" },
                        "{answer.text}"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{CredentialRow, ANTHROPIC_API_KEY, GITHUB_TOKEN};
    use super::*;
    use crate::delivery_notice::click_support::{escaped, Mounted};
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn row(name: &'static str) -> Element {
        let toasts = use_signal(Vec::<crate::toast::Toast>::new);
        rsx! {
            CredentialRow {
                name: name.to_string(),
                label: "A key".to_string(),
                is_set: true,
                current_masked: Some("made••••".to_string()),
                toasts,
                on_saved: move |_| {},
            }
        }
    }

    fn anthropic_row() -> Element {
        row(ANTHROPIC_API_KEY)
    }

    fn github_row() -> Element {
        row(GITHUB_TOKEN)
    }

    async fn server_that_says(status: u16, body: serde_json::Value) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/credentials/anthropic_api_key/test"))
            .respond_with(ResponseTemplate::new(status).set_body_json(body))
            .mount(&server)
            .await;
        server
    }

    /// One press, one request with no key in it, and the server's sentence beside the button.
    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn test_key_shows_each_answer_beside_the_button() {
        for answer in KeyCheck::ALL {
            let said = serde_json::to_value(KeyCheckResp::from(answer)).unwrap();
            let server = server_that_says(200, said).await;
            let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
            let mut page = Mounted::mount(anthropic_row);
            page.pump(50).await;
            assert!(page.html().contains("Test key"), "{}", page.html());
            page.click(TEST_KEY_ID);
            let html = page
                .until("the answer", |h| h.contains(&escaped(answer.sentence())))
                .await;
            assert_eq!(
                html.contains("credentials-key-works"),
                answer == KeyCheck::Works,
                "{html}"
            );
            let asked = server.received_requests().await.unwrap();
            assert_eq!(asked.len(), 1);
            assert!(asked[0].body.is_empty(), "no key is sent from the screen");
        }
    }

    /// Two clicks before the row has redrawn ask once.
    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn a_double_click_asks_once() {
        let said = serde_json::to_value(KeyCheckResp::from(KeyCheck::Works)).unwrap();
        let server = server_that_says(200, said).await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut page = Mounted::mount(anthropic_row);
        page.pump(50).await;
        page.click(TEST_KEY_ID);
        page.click(TEST_KEY_ID);
        page.until("the answer", |h| h.contains("The key works."))
            .await;
        page.pump(200).await;
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
    }

    /// No key saved: the server's own words, not an answer about a key.
    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn with_no_key_it_says_that_none_is_saved() {
        let none = camerata_api_types::credentials::NO_KEY_TO_CHECK;
        let server = server_that_says(409, serde_json::json!({ "message": none })).await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut page = Mounted::mount(anthropic_row);
        page.pump(50).await;
        page.click(TEST_KEY_ID);
        let html = page.until("the reason", |h| h.contains(none)).await;
        assert!(!html.contains("credentials-key-works"), "{html}");
    }

    /// Removing the key takes the old key's answer away with it.
    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn the_answer_goes_when_the_key_is_removed() {
        let said = serde_json::to_value(KeyCheckResp::from(KeyCheck::Works)).unwrap();
        let server = server_that_says(200, said).await;
        Mock::given(method("DELETE"))
            .and(path("/api/credentials/anthropic_api_key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
            .mount(&server)
            .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut page = Mounted::mount(anthropic_row);
        page.pump(50).await;
        page.click(TEST_KEY_ID);
        page.until("the answer", |h| h.contains("The key works."))
            .await;
        page.click(super::super::REMOVE_KEY_ID);
        page.until("no answer", |h| !h.contains("The key works."))
            .await;
    }

    /// Only the Anthropic key has a test.
    #[tokio::test(flavor = "current_thread")]
    async fn the_other_keys_have_no_test() {
        let mut page = Mounted::mount(github_row);
        page.pump(50).await;
        assert!(!page.html().contains("Test key"), "{}", page.html());
    }
}
