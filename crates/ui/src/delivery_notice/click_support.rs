//! The Tier 3 harness the delivery-control click tests share (docs/UI_TESTING.md): the real
//! component is mounted in a `VirtualDom` over a wiremock stub of the server, the control is
//! found by its `data-control` mark and clicked with the real event, and the assertions read what
//! went to the stub and what the screen then shows.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use dioxus::dioxus_core::{AttributeValue, ElementId, Mutation, Mutations, ScopeId};
use dioxus::prelude::*;
use wiremock::MockServer;

use super::{DOCS_LINK_LABEL, DOCS_SECTION, DOCS_SECTION_HEADING, NOTICE};

/// The refusal a server on a client engagement answers a delivery route with.
pub(crate) fn refusal_body() -> serde_json::Value {
    serde_json::json!({
        "ok": false,
        "refused": "client_delivery",
        "message": NOTICE,
        "error": NOTICE,
    })
}

/// The sentence a server answers a send whose text holds a found key value with (#1006): the seal
/// sweep's own words, naming where the value was found (a planted fixture path) and never the
/// value.
pub(crate) const KEY_VALUE_SENTENCE: &str = "The comment was not written: (line 1) holds the private key the secret search found at acme/chain-donations: src/signer.ts:1; no file may ship a key value the search found (value-aware seal sweep)";

/// The refusal a server answers a send route with when the text holds a found key value.
pub(crate) fn key_value_refusal_body() -> serde_json::Value {
    serde_json::json!({
        "ok": false,
        "refused": "key_values",
        "gate": "key_values",
        "message": KEY_VALUE_SENTENCE,
        "error": KEY_VALUE_SENTENCE,
        "problems": [{ "file": "The comment", "location": "(line 1)", "message": "holds the private key" }],
    })
}

/// `text` as the page's HTML carries it (the server-side renderer escapes an apostrophe).
pub(crate) fn escaped(text: &str) -> String {
    text.replace('&', "&#38;")
        .replace('\'', "&#39;")
        .replace('<', "&#60;")
        .replace('>', "&#62;")
}

pub(crate) struct Mounted {
    vdom: VirtualDom,
    listeners: Rc<RefCell<Vec<(String, ElementId)>>>,
    marks: Rc<RefCell<HashMap<ElementId, String>>>,
}

impl Mounted {
    pub(crate) fn mount(app: fn() -> Element) -> Self {
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        let mut vdom = VirtualDom::new(app);
        let this = Self {
            vdom: VirtualDom::new(|| rsx! {}),
            listeners: Rc::default(),
            marks: Rc::default(),
        };
        this.take(&vdom.rebuild_to_vec());
        Self { vdom, ..this }
    }

    fn take(&self, m: &Mutations) {
        for edit in &m.edits {
            match edit {
                Mutation::SetAttribute {
                    name,
                    value: AttributeValue::Text(text),
                    id,
                    ..
                } if *name == "data-control" => {
                    self.marks
                        .borrow_mut()
                        .insert(*id, format!("{name}={text}"));
                }
                Mutation::NewEventListener { name, id } => {
                    self.listeners.borrow_mut().push((name.clone(), *id));
                }
                _ => {}
            }
        }
    }

    pub(crate) async fn pump(&mut self, ms: u64) {
        let until = tokio::time::Instant::now() + Duration::from_millis(ms);
        while tokio::time::Instant::now() < until {
            let _ =
                tokio::time::timeout(Duration::from_millis(10), self.vdom.wait_for_work()).await;
            let edits = self.vdom.render_immediate_to_vec();
            self.take(&edits);
        }
    }

    /// Pump until the page satisfies `ready`, or fail with the page.
    pub(crate) async fn until(&mut self, what: &str, ready: impl Fn(&str) -> bool) -> String {
        let mut html = String::new();
        for _ in 0..80 {
            self.pump(50).await;
            html = self.html();
            if ready(&html) {
                return html;
            }
        }
        panic!("never reached: {what}\n{html}");
    }

    pub(crate) fn html(&self) -> String {
        dioxus_ssr::render(&self.vdom)
    }

    /// Click the control marked `data-control=<control>` with the real click event.
    pub(crate) fn click(&self, control: &str) {
        let mark = format!("data-control={control}");
        let id = {
            let marks = self.marks.borrow();
            self.listeners
                .borrow()
                .iter()
                .rev()
                .find(|(name, id)| name == "click" && marks.get(id).is_some_and(|m| *m == mark))
                .map(|(_, id)| *id)
                .unwrap_or_else(|| panic!("no clickable {mark}: {:?}", marks))
        };
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            dioxus::html::SerializedMouseData::default(),
        )));
        self.vdom
            .runtime()
            .handle_event("click", dioxus::dioxus_core::Event::new(data, true), id);
    }

    /// Type `value` into the text box marked `data-control=<control>` with the real input event.
    pub(crate) fn input(&self, control: &str, value: &str) {
        let mark = format!("data-control={control}");
        let id = {
            let marks = self.marks.borrow();
            self.listeners
                .borrow()
                .iter()
                .rev()
                .find(|(name, id)| name == "input" && marks.get(id).is_some_and(|m| *m == mark))
                .map(|(_, id)| *id)
                .unwrap_or_else(|| panic!("no text box {mark}: {:?}", marks))
        };
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            dioxus::html::SerializedFormData::new(value.to_string(), Vec::new()),
        )));
        self.vdom
            .runtime()
            .handle_event("input", dioxus::dioxus_core::Event::new(data, true), id);
    }

    /// Tick (`"true"`) or untick (`"false"`) the checkbox marked `data-control=<control>` with
    /// the real change event (a checkbox reads its state from the event's value).
    pub(crate) fn change(&self, control: &str, value: &str) {
        let mark = format!("data-control={control}");
        let id = {
            let marks = self.marks.borrow();
            self.listeners
                .borrow()
                .iter()
                .rev()
                .find(|(name, id)| name == "change" && marks.get(id).is_some_and(|m| *m == mark))
                .map(|(_, id)| *id)
                .unwrap_or_else(|| panic!("no checkbox {mark}: {:?}", marks))
        };
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            dioxus::html::SerializedFormData::new(value.to_string(), Vec::new()),
        )));
        self.vdom
            .runtime()
            .handle_event("change", dioxus::dioxus_core::Event::new(data, true), id);
    }

    /// The Docs section the link button asked for.
    pub(crate) fn docs_section(&self) -> Option<&'static str> {
        self.vdom.in_scope(ScopeId::APP, || *DOCS_SECTION.peek())
    }
}

/// The toasts the page raised, one line each, so a test reads what the operator is told. The page
/// provides the toast list as context and draws this beside the screen under test.
#[component]
pub(crate) fn ToastList() -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    rsx! {
        div { class: "test-toasts",
            for t in toasts() {
                p { key: "{t.id}", class: "test-toast", "{t.message}" }
            }
        }
    }
}

/// The POST requests the stub server saw, as `(path, body)`.
pub(crate) async fn posts(server: &MockServer) -> Vec<(String, serde_json::Value)> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.method.as_str() == "POST")
        .map(|r| {
            (
                r.url.path().to_string(),
                serde_json::from_slice(&r.body).unwrap_or_default(),
            )
        })
        .collect()
}

/// Whether a request path is one of the server's delivery routes (the ones a client engagement
/// refuses). A page's own reads that happen to be POSTs (the branch list is one) are not.
pub(crate) fn is_delivery_path(path: &str) -> bool {
    ["/ship", "/git/push", "/pr/open", "/emit", "/emit-local"]
        .iter()
        .any(|end| path.ends_with(end))
        || path.contains("/onboard/")
}

/// The delivery requests the stub server saw, as paths.
pub(crate) async fn delivery_posts(server: &MockServer) -> Vec<String> {
    posts(server)
        .await
        .into_iter()
        .map(|(p, _)| p)
        .filter(|p| is_delivery_path(p))
        .collect()
}

/// What every refused control must show and do, asserted once: the owner's sentence and the link
/// button under the control, a click on the link asking for the Docs delivery section, and no
/// delivery request other than the one the click made.
pub(crate) async fn assert_refused_and_nothing_else_sent(
    page: &mut Mounted,
    server: &MockServer,
    control: &str,
    route: &str,
) {
    let html = page
        .until("the notice", |h| h.contains(&escaped(NOTICE)))
        .await;
    assert!(html.contains(&escaped(NOTICE)), "{html}");
    assert!(html.contains(DOCS_LINK_LABEL), "{html}");
    assert!(
        html.contains(&format!("delivery-notice:{control}")),
        "the notice sits under {control}: {html}"
    );
    assert_eq!(
        delivery_posts(server).await,
        vec![route.to_string()],
        "the click sent the one delivery request and no other"
    );
    let all_before = posts(server).await.len();

    page.click(&format!("delivery-docs-link:{control}"));
    page.pump(100).await;
    assert_eq!(
        page.docs_section(),
        Some(DOCS_SECTION_HEADING),
        "the link button asks for the Docs delivery section"
    );
    assert_eq!(
        posts(server).await.len(),
        all_before,
        "the link sent nothing"
    );
}

/// What a refused control must show, for a screen whose other requests are not all reads (#814):
/// the owner's sentence once, inside the notice under `control` (so not also in a toast), the
/// link button under the same control, and a click on the link asking for the Docs delivery
/// section and sending nothing. The caller asserts which requests the click itself sent.
pub(crate) async fn assert_notice_under(page: &mut Mounted, server: &MockServer, control: &str) {
    assert_sentence_under(
        page,
        server,
        control,
        NOTICE,
        (DOCS_LINK_LABEL, DOCS_SECTION_HEADING),
    )
    .await;
}

/// [`assert_notice_under`] for a key-value send refusal (#1006): the check's own `sentence` once
/// under `control`, and the link button asking for the Docs section on key values.
pub(crate) async fn assert_key_value_notice_under(
    page: &mut Mounted,
    server: &MockServer,
    control: &str,
    sentence: &str,
) {
    assert_sentence_under(
        page,
        server,
        control,
        sentence,
        (
            super::KEY_VALUES_LINK_LABEL,
            super::KEY_VALUES_SECTION_HEADING,
        ),
    )
    .await;
}

/// The notice under `control` shows `sentence` once, with the link button `(label, section)`.
async fn assert_sentence_under(
    page: &mut Mounted,
    server: &MockServer,
    control: &str,
    sentence: &str,
    (label, section): (&str, &str),
) {
    let html = page
        .until("the notice", |h| {
            h.contains(&format!("delivery-notice:{control}"))
        })
        .await;
    assert!(
        notice_follows_control(&html, control),
        "the notice sits directly under {control}: {html}"
    );
    let notice = notice_block(&html, control);
    assert!(notice.contains(&escaped(sentence)), "{notice}");
    assert!(
        notice.contains(&format!("delivery-docs-link:{control}")),
        "the link sits under {control}: {notice}"
    );
    assert!(notice.contains(label), "{notice}");
    assert_eq!(
        html.matches(&escaped(sentence)).count(),
        1,
        "the sentence shows once, under the control, never also in a toast: {html}"
    );
    let all_before = posts(server).await.len();
    page.click(&format!("delivery-docs-link:{control}"));
    page.pump(100).await;
    assert_eq!(
        page.docs_section(),
        Some(section),
        "the link button asks for the Docs section {section}"
    );
    assert_eq!(
        posts(server).await.len(),
        all_before,
        "the link sent nothing"
    );
}

/// The sentence a key-value refusal of one repository's governance update carries (#1006).
pub(crate) const GOVERNANCE_KEY_VALUE_SENTENCE: &str = "The governance update was not written: line 16 holds the wallet private key the secret search found at acme/chain-donations: src/signer.ts, line 1; no file may ship a key value the search found (value-aware seal sweep)";

/// A per-repository answer (Apply, Open governance PR, Emit rules locally) whose one repository
/// the key-value check refused.
pub(crate) fn key_value_repo_refusal() -> serde_json::Value {
    serde_json::json!({
        "ok": true,
        "results": [{
            "repo": "me/api",
            "ok": false,
            "refused": "key_values",
            "message": GOVERNANCE_KEY_VALUE_SENTENCE,
        }],
    })
}

/// The notice element under `control`, from its opening tag to the end of its link button.
fn notice_block(html: &str, control: &str) -> String {
    let mark = format!("data-control=\"delivery-notice:{control}\"");
    let at = html
        .find(&mark)
        .unwrap_or_else(|| panic!("no notice under {control}: {html}"));
    let start = html[..at].rfind("<div").expect("the notice element");
    let end = html[at..]
        .find("</button>")
        .map(|e| at + e + "</button>".len())
        .unwrap_or_else(|| panic!("no link button under {control}: {html}"));
    html[start..end].to_string()
}

/// The control marked `control` and the notice under it share one parent (the
/// `delivery-control` wrapper), so the notice sits directly under that control: the text
/// between the control's mark and the notice's mark closes no element but the control itself.
fn notice_follows_control(html: &str, control: &str) -> bool {
    let Some(ctrl) = html.find(&format!("data-control=\"{control}\"")) else {
        return false;
    };
    let Some(notice) = html.find(&format!("data-control=\"delivery-notice:{control}\"")) else {
        return false;
    };
    if notice < ctrl {
        return false;
    }
    let between = &html[ctrl..notice];
    // The control's own closing tag, then the notice's opening tag, and nothing else closed.
    between.matches("</").count() == 1
}
