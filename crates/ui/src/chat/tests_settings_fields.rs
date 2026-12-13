//! #1136: the two chat router fields of the Settings page, mounted for real and driven by events:
//! the current value and the default render, Save posts the right body to the right route, a bad
//! budget shows an error toast naming the range and posts nothing, and a blank field restores
//! the default.

use super::*;
use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
use dioxus::html::SerializedFormData;
use std::any::Any;
use std::rc::Rc;
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

thread_local! {
    /// The toasts the mounted field pushed, so a test can read what the operator would see.
    static TOASTS: std::cell::Cell<Option<Signal<Vec<crate::toast::Toast>>>> =
        const { std::cell::Cell::new(None) };
}

#[component]
fn Harness() -> Element {
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    TOASTS.with(|c| c.set(Some(toasts)));
    rsx! { ChatRouterSettings {} }
}

struct Page {
    vdom: VirtualDom,
    inputs: Vec<ElementId>,
    clicks: Vec<ElementId>,
}

impl Page {
    fn take(&mut self, m: &Mutations) {
        for e in &m.edits {
            if let Mutation::NewEventListener { name, id } = e {
                match name.as_str() {
                    "input" => self.inputs.push(*id),
                    "click" => self.clicks.push(*id),
                    _ => {}
                }
            }
        }
    }

    async fn mount() -> Self {
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        let mut vdom = VirtualDom::new(Harness);
        let first = vdom.rebuild_to_vec();
        let mut page = Self {
            vdom,
            inputs: Vec::new(),
            clicks: Vec::new(),
        };
        page.take(&first);
        page.settle(400).await;
        page
    }

    async fn settle(&mut self, ms: u64) {
        let until = tokio::time::Instant::now() + Duration::from_millis(ms);
        while tokio::time::Instant::now() < until {
            let _ =
                tokio::time::timeout(Duration::from_millis(20), self.vdom.wait_for_work()).await;
            let m = self.vdom.render_immediate_to_vec();
            self.take(&m);
        }
    }

    fn html(&self) -> String {
        dioxus_ssr::render(&self.vdom)
    }

    fn send(&self, name: &str, id: ElementId, data: Box<dyn Any>) {
        let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
        self.vdom
            .runtime()
            .handle_event(name, dioxus::dioxus_core::Event::new(platform, true), id);
    }

    /// Type into the budget field (0) or the router model field (1).
    async fn type_into(&mut self, field: usize, text: &str) {
        let id = self.inputs[field];
        self.send(
            "input",
            id,
            Box::new(SerializedFormData::new(text.to_string(), Vec::new())),
        );
        self.settle(100).await;
    }

    /// Click Save of the budget (0) or the router model (1).
    async fn save(&mut self, field: usize) {
        let id = self.clicks[field];
        self.send(
            "click",
            id,
            Box::new(dioxus::html::SerializedMouseData::default()),
        );
        self.settle(500).await;
    }
}

fn toast_messages() -> Vec<(bool, String)> {
    TOASTS
        .with(|c| c.get())
        .map(|s| {
            s.read()
                .iter()
                .map(|t| (t.kind == crate::toast::ToastKind::Error, t.message.clone()))
                .collect()
        })
        .unwrap_or_default()
}

struct Stub {
    server: MockServer,
}

impl Stub {
    async fn start() -> Self {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/settings"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "chat_context_budget": 30000,
                "chat_context_budget_default": 60000,
                "chat_router_model": "claude-sonnet-5-5",
                "chat_router_model_default": "claude-haiku-5-5",
            })))
            .mount(&server)
            .await;
        for route in ["chat-context-budget", "chat-router-model"] {
            Mock::given(method("POST"))
                .and(path(format!("/api/settings/{route}")))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
                .mount(&server)
                .await;
        }
        Self { server }
    }

    async fn posts(&self, route: &str) -> Vec<serde_json::Value> {
        self.server
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| {
                r.method.as_str() == "POST" && r.url.path() == format!("/api/settings/{route}")
            })
            .map(|r| serde_json::from_slice(&r.body).unwrap_or_default())
            .collect()
    }
}

macro_rules! bff {
    ($stub:expr) => {
        camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", $stub.server.uri())
    };
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn both_fields_show_the_current_value_and_the_default() {
    let stub = Stub::start().await;
    let _env = bff!(stub);
    let page = Page::mount().await;
    let html = page.html();
    assert!(html.contains("Chat context budget"), "{html}");
    assert!(
        html.contains("Now: 30000 tokens. Built-in default: 60000."),
        "{html}"
    );
    assert!(html.contains("Chat router model"), "{html}");
    assert!(
        html.contains("Now: claude-sonnet-5-5. Built-in default: claude-haiku-5-5."),
        "{html}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_posts_the_budget_to_its_route() {
    let stub = Stub::start().await;
    let _env = bff!(stub);
    let mut page = Page::mount().await;
    page.type_into(0, "25,000").await;
    page.save(0).await;
    assert_eq!(
        stub.posts("chat-context-budget").await,
        vec![serde_json::json!({ "tokens": 25000 })]
    );
    assert!(stub.posts("chat-router-model").await.is_empty());
    assert!(
        toast_messages().contains(&(false, "Chat context budget saved.".to_string())),
        "{:?}",
        toast_messages()
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_budget_outside_the_range_shows_the_error_and_posts_nothing() {
    let stub = Stub::start().await;
    let _env = bff!(stub);
    let mut page = Page::mount().await;
    for bad in ["0", "100", "15999", "400001", "500000", "abc"] {
        page.type_into(0, bad).await;
        page.save(0).await;
    }
    assert!(
        stub.posts("chat-context-budget").await.is_empty(),
        "nothing was posted for an out-of-range budget"
    );
    let toasts = toast_messages();
    assert_eq!(toasts.len(), 6, "{toasts:?}");
    for (is_error, message) in toasts {
        assert!(is_error, "{message}");
        assert!(
            message.contains("16,000") && message.contains("400,000"),
            "the sentence names the range: {message}"
        );
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_blank_budget_restores_the_default() {
    let stub = Stub::start().await;
    let _env = bff!(stub);
    let mut page = Page::mount().await;
    page.type_into(0, "").await;
    page.save(0).await;
    assert_eq!(
        stub.posts("chat-context-budget").await,
        vec![serde_json::json!({ "tokens": null })]
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_posts_the_router_model_to_its_route_and_blank_restores_the_default() {
    let stub = Stub::start().await;
    let _env = bff!(stub);
    let mut page = Page::mount().await;
    page.type_into(1, "  claude-opus-5  ").await;
    page.save(1).await;
    page.type_into(1, "").await;
    page.save(1).await;
    assert_eq!(
        stub.posts("chat-router-model").await,
        vec![
            serde_json::json!({ "model": "claude-opus-5" }),
            serde_json::json!({ "model": null }),
        ]
    );
    assert!(stub.posts("chat-context-budget").await.is_empty());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refused_save_shows_the_error_toast() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/settings/chat-router-model"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Page::mount().await;
    page.type_into(1, "claude-opus-5").await;
    page.save(1).await;
    assert!(
        toast_messages().contains(&(true, "Could not save the chat router model.".to_string())),
        "{:?}",
        toast_messages()
    );
}
