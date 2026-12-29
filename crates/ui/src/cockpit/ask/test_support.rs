//! The harness the "Ask about this finding" regression tests share (#454): the REAL review view
//! mounted beside the REAL chat bubble, the way `main.rs` mounts them (one ask signal, provided at
//! the top, written by the row and read by the bubble), against a stub server. A test clicks the
//! row's Ask button and checks what the operator sees and what the server received.

use std::time::Duration;

use dioxus::dioxus_core::{AttributeValue, ElementId, Mutation, Mutations};
use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use camerata_ui::review_io::ReviewProject;

use super::chats_stub::ChatsStub;
use super::AskTarget;
use crate::chat::{ChatBubble, FindingContext, CHAT_INPUT_MARK, CHAT_SEND_MARK};

/// The project the stub's review is about.
pub(crate) const PROJECT_ID: &str = "proj-ask";

/// Leaves the open project for the projects home, and opens it again.
pub(crate) const PROJECT_MARK: &str = "harness-project";

/// The source of [`REPO`] is deleted.
pub(crate) const SOURCE_DELETED_MARK: &str = "harness-source-deleted";
pub(crate) const REPO: &str = "acme/app";

/// What the stub's focused-context route answers, ahead of the key it was asked for.
pub(crate) const FOCUSED_MARK: &str = "FOCUSED-CONTEXT-FROM-THE-SERVER";

#[derive(Props, Clone)]
pub(crate) struct AskHarnessProps {
    children: Element,
}

impl PartialEq for AskHarnessProps {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

/// The app's wiring for the ask: the contexts `main.rs` and the review shell provide, the view as
/// `children`, and the chat bubble reading the same signal.
#[component]
pub(crate) fn AskHarness(props: AskHarnessProps) -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let rules = use_resource(crate::chat::fetch_rules_catalog);
    use_context_provider(|| rules);
    crate::provider_safety::provide_provider_policy_context();
    let ask = use_context_provider(|| Signal::new(Option::<FindingContext>::None));
    use_context_provider(|| ReviewProject(PROJECT_ID.to_string()));
    crate::chat::provide_row_chats();
    let mut project_open = use_signal(|| true);
    rsx! {
        {props.children}
        button { "data-test": PROJECT_MARK, onclick: move |_| project_open.toggle() }
        SourceDeleted {}
        ChatBubble { finding: ask(), project_open: project_open() }
    }
}

/// Says what the deletion of a source says to the chat.
#[component]
fn SourceDeleted() -> Element {
    let marks = crate::chat::use_row_chat_marks();
    rsx! {
        button {
            "data-test": SOURCE_DELETED_MARK,
            onclick: move |_| {
                spawn(async move { marks.source_deleted(PROJECT_ID, REPO).await });
            },
        }
    }
}

/// The stub server: the settings, the rules catalog, the model registry, the open project's
/// context, the focused-context route and the chat.
pub(crate) struct AskStub {
    pub server: MockServer,
    /// The conversations about rows it keeps.
    pub chats: ChatsStub,
}

impl AskStub {
    pub(crate) async fn start() -> Self {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/settings"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "chat_model": null, "chat_backend": "cli",
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/corpus-rules"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                { "id": "R-1", "title": "t", "domain": "sec", "scope": "repo",
                  "enforcement": "structured", "options": [] }
            ])))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/models/registry"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "models": [ { "id": "claude-opus-5", "display": "Opus", "provider": "claude" } ]
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/projects/active/context"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": true, "project_id": PROJECT_ID, "project_name": "Acme review",
                "client_engagement": true, "backend": "api",
                "scan_results_section": "Total findings: 12\n"
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(format!("/api/projects/{PROJECT_ID}/chat/finding")))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "key": "", "text": format!("{FOCUSED_MARK}\nRule text and the wide code window.\n"),
                "code_read": true, "inspection": "insp-1"
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/chat"))
            .respond_with(crate::chat::tests_router::RoutedResponder::new("ok"))
            .mount(&server)
            .await;
        let chats = ChatsStub::mount(&server).await;
        Self { server, chats }
    }

    /// The keys the focused-context route was asked for, in order.
    pub(crate) async fn focused_keys(&self) -> Vec<String> {
        self.server
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| {
                r.method.as_str() == "GET"
                    && r.url.path() == format!("/api/projects/{PROJECT_ID}/chat/finding")
            })
            .filter_map(|r| {
                r.url
                    .query_pairs()
                    .find(|(k, _)| k == "key")
                    .map(|(_, v)| v.into_owned())
            })
            .collect()
    }

    /// The bodies posted to the chat.
    pub(crate) async fn chat_posts(&self) -> Vec<serde_json::Value> {
        self.server
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.method.as_str() == "POST" && r.url.path() == "/api/chat")
            .map(|r| serde_json::from_slice(&r.body).unwrap_or(serde_json::Value::Null))
            .filter(|b| {
                !crate::chat::tests_router::is_router_post(b)
                    && !crate::chat::tests_router::is_summary_post(b)
            })
            .collect()
    }
}

/// A mounted page and the elements its renders marked with `data-test`.
pub(crate) struct AskPage {
    pub vdom: VirtualDom,
    marks: Vec<(String, ElementId)>,
}

impl AskPage {
    /// Mount `root` (a component that draws the view inside [`AskHarness`]).
    pub(crate) async fn mount(root: fn() -> Element) -> Self {
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        let mut vdom = VirtualDom::new(root);
        let first = vdom.rebuild_to_vec();
        let mut page = Self {
            vdom,
            marks: Vec::new(),
        };
        page.take(&first);
        page.settle(400).await;
        page
    }

    fn take(&mut self, m: &Mutations) {
        for e in &m.edits {
            if let Mutation::SetAttribute {
                name: "data-test",
                value: AttributeValue::Text(text),
                id,
                ..
            } = e
            {
                self.marks.push((text.clone(), *id));
            }
        }
    }

    pub(crate) async fn settle(&mut self, ms: u64) {
        let mut turns = crate::click_harness::PageTurns::over(Duration::from_millis(ms));
        while turns.next(&mut self.vdom).await {
            let m = self.vdom.render_immediate_to_vec();
            self.take(&m);
        }
    }

    pub(crate) async fn settle_until(&mut self, needle: &str, max_ms: u64) {
        let until = tokio::time::Instant::now() + Duration::from_millis(max_ms);
        while tokio::time::Instant::now() < until && !self.html().contains(needle) {
            self.settle(100).await;
        }
    }

    pub(crate) fn html(&self) -> String {
        dioxus_ssr::render(&self.vdom)
    }

    fn mark(&self, mark: &str) -> ElementId {
        self.marks
            .iter()
            .rev()
            .find(|(t, _)| t == mark)
            .map(|(_, id)| *id)
            .unwrap_or_else(|| panic!("no element marked {mark} among {} marks", self.marks.len()))
    }

    fn fire(&self, name: &str, id: ElementId, data: Box<dyn std::any::Any>) {
        let platform: std::rc::Rc<dyn std::any::Any> =
            std::rc::Rc::new(dioxus::html::PlatformEventData::new(data));
        self.vdom
            .runtime()
            .handle_event(name, dioxus::dioxus_core::Event::new(platform, true), id);
    }

    /// A real click on the element marked `mark`.
    pub(crate) async fn click(&mut self, mark: &str) {
        let id = self.mark(mark);
        self.fire(
            "click",
            id,
            Box::new(dioxus::html::SerializedMouseData::default()),
        );
        self.settle(300).await;
    }

    /// Type `text` in the chat's compose box and click Send.
    pub(crate) async fn ask_the_chat(&mut self, text: &str) {
        self.send(text).await;
        self.settle(500).await;
    }

    /// The same, without waiting for what comes of it.
    pub(crate) async fn send(&mut self, text: &str) {
        self.type_text(text).await;
        self.click(CHAT_SEND_MARK).await;
    }

    pub(crate) async fn type_text(&mut self, text: &str) {
        let input = self.mark(CHAT_INPUT_MARK);
        self.fire(
            "input",
            input,
            Box::new(dioxus::html::SerializedFormData::new(
                text.to_string(),
                Vec::new(),
            )),
        );
        self.settle(200).await;
    }
}

/// The mark of the Ask button of the row `target`.
pub(crate) fn ask_mark(target: &AskTarget) -> String {
    format!(
        "ask-{}",
        camerata_ui_core::tree::dom_token(&target.site_key)
    )
}

/// The one check every view's test makes, on a page whose view shows the row `target`: no chat
/// is open; a real click on the row's "Ask about this finding" opens the chat focused on that
/// row (it says so and reads the row's focused context by its site key); and the first question
/// goes out with that row and the server's focused context in the focused-finding layer.
pub(crate) async fn the_ask_opens_the_chat_focused_on(
    page: &mut AskPage,
    stub: &AskStub,
    target: &AskTarget,
) {
    assert!(
        !page.html().contains("chat-panel"),
        "the chat starts closed"
    );
    page.click(&ask_mark(target)).await;
    page.settle_until("chat-panel", 3000).await;
    let html = page.html();
    assert!(
        html.contains("chat-panel"),
        "the Ask click opens the chat: {html}"
    );
    assert!(
        html.contains("Ask why this finding was flagged"),
        "the chat opens focused on a finding: {html}"
    );
    // The focused context is read by the row's key, and only then can the question go out.
    for _ in 0..30 {
        if !stub.focused_keys().await.is_empty() {
            break;
        }
        page.settle(100).await;
    }
    assert_eq!(
        stub.focused_keys().await,
        vec![target.site_key.clone()],
        "the chat reads the row's focused context by its site key"
    );
    page.settle_until("Project open: Acme review", 3000).await;
    page.settle(300).await;
    page.ask_the_chat("Is this really reachable?").await;
    let posts = stub.chat_posts().await;
    assert_eq!(posts.len(), 1, "one question: {posts:?}");
    assert_eq!(posts[0]["project_id"], PROJECT_ID);
    let system = posts[0]["system"].as_str().unwrap_or_default();
    let layer4 = system
        .find("=== finding:focused")
        .map(|at| &system[at..])
        .unwrap_or_else(|| panic!("the focused-finding layer is sent: {system}"));
    assert!(
        layer4.contains(&format!("Rule: {}", target.rule_id)),
        "{layer4}"
    );
    assert!(
        layer4.contains(&format!("File: {} (line {})", target.path, target.line)),
        "{layer4}"
    );
    assert!(
        layer4.contains(FOCUSED_MARK),
        "the server's focused context: {layer4}"
    );
}
