//! The field on a small page: what it is given to show, as the page's edits.

use std::rc::Rc;

use dioxus::dioxus_core::{AttributeValue, ElementId, Mutation};

use super::*;

thread_local! {
    /// The text the app holds, for a test to change from outside the page.
    static HELD: RefCell<Option<Signal<String>>> = const { RefCell::new(None) };
}

fn page() -> Element {
    let mut held = use_signal(|| "70".to_string());
    HELD.with(|h| *h.borrow_mut() = Some(held));
    rsx! {
        OwnTextField {
            id: "limit",
            disabled: false,
            text: held(),
            on_text: move |t| held.set(t),
        }
    }
}

struct Page {
    vdom: VirtualDom,
    field: ElementId,
    /// Every text the page was told to put in the field.
    written: Vec<String>,
}

impl Page {
    fn open() -> Self {
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        let mut page = Self {
            vdom: VirtualDom::new(page),
            field: ElementId(0),
            written: Vec::new(),
        };
        let edits = page.vdom.rebuild_to_vec().edits;
        page.take(edits);
        page
    }

    fn take(&mut self, edits: Vec<Mutation>) {
        for edit in edits {
            match edit {
                Mutation::NewEventListener { id, .. } => self.field = id,
                Mutation::SetAttribute {
                    name: "value" | "initial_value",
                    value: AttributeValue::Text(text),
                    ..
                } => self.written.push(text),
                _ => {}
            }
        }
    }

    fn redraw(&mut self) {
        let edits = self.vdom.render_immediate_to_vec().edits;
        self.take(edits);
    }

    fn type_text(&mut self, text: &str) {
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            dioxus::html::SerializedFormData::new(text.to_string(), Vec::new()),
        )));
        let event = dioxus::dioxus_core::Event::new(data, true);
        self.vdom.runtime().handle_event("input", event, self.field);
    }

    fn held(&self) -> Signal<String> {
        HELD.with(|h| h.borrow().expect("the page is drawn"))
    }
}

/// A limit was deleted and an older redraw put it back. The app hears every text and writes none.
#[test]
fn a_typed_text_is_heard_and_never_written_back() {
    let mut page = Page::open();
    assert_eq!(page.written, ["70"]);
    for text in ["7", "", "2", "25"] {
        page.type_text(text);
        page.redraw();
        let held = page
            .vdom
            .in_scope(ScopeId::ROOT, || page.held().peek().clone());
        assert_eq!(held, text);
    }
    assert_eq!(page.written, ["70"], "nothing typed was written back");
}

/// The limit kept for another project is the app's own text, also the one the field began with.
#[test]
fn a_text_the_app_chose_shows() {
    let mut page = Page::open();
    page.type_text("7");
    page.redraw();
    for text in ["20", "70"] {
        page.vdom
            .in_scope(ScopeId::ROOT, || page.held().set(text.to_string()));
        page.redraw();
        assert_eq!(page.written.last().map(String::as_str), Some(text));
    }
    page.type_text("705");
    page.redraw();
    assert_eq!(page.written, ["70", "20", "70"]);
}
