//! Real-component click tests, shared (#788): mount a component in a `VirtualDom`, answer its
//! folder dialog through the scripted platform, and click its controls by their `data-control`
//! marks the way an operator clicks them. The scripted dialog can be installed once per test
//! binary, so every test that picks a folder goes through [`dialog`] here.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use camerata_ui::platform::{RecordingPlatform, Script};
use dioxus::dioxus_core::{AttributeValue, ElementId, Mutation, Mutations};
use dioxus::prelude::*;

/// The folder dialog every test in this binary answers through, installed once.
pub(crate) fn dialog() -> &'static Arc<RecordingPlatform> {
    static PLATFORM: OnceLock<Arc<RecordingPlatform>> = OnceLock::new();
    PLATFORM.get_or_init(|| {
        let platform = Arc::new(RecordingPlatform::new());
        assert!(
            camerata_ui::platform::install(platform.clone()).is_ok(),
            "another platform was installed before the scripted dialog"
        );
        platform
    })
}

/// The next folder dialog answers `folder`.
pub(crate) fn pick_next(folder: &str) {
    dialog().script(Script {
        folders: [Some(std::path::PathBuf::from(folder))].into(),
        ..Script::default()
    });
}

/// A mounted component and what it drew: its click listeners and its `data-control` marks.
pub(crate) struct Mounted {
    pub(crate) vdom: VirtualDom,
    listeners: Rc<RefCell<Vec<(String, ElementId)>>>,
    marks: Rc<RefCell<HashMap<ElementId, String>>>,
}

impl Mounted {
    pub(crate) fn mount_app(app: fn() -> Element) -> Self {
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        let mut vdom = VirtualDom::new(app);
        let edits = vdom.rebuild_to_vec();
        let this = Self {
            vdom,
            listeners: Rc::default(),
            marks: Rc::default(),
        };
        this.take(&edits);
        this
    }

    fn take(&self, m: &Mutations) {
        for edit in &m.edits {
            match edit {
                Mutation::SetAttribute {
                    name: "data-control",
                    value: AttributeValue::Text(text),
                    id,
                    ..
                } => {
                    self.marks.borrow_mut().insert(*id, text.clone());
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
            html = dioxus_ssr::render(&self.vdom);
            if ready(&html) {
                return html;
            }
        }
        panic!("never reached: {what}\n{html}");
    }

    /// Click the most recently drawn element marked `data-control=<mark>`.
    pub(crate) fn click(&self, mark: &str) {
        let marks = self.marks.borrow();
        let id = self
            .listeners
            .borrow()
            .iter()
            .rev()
            .find(|(name, id)| name == "click" && marks.get(id).is_some_and(|m| m == mark))
            .map(|(_, id)| *id)
            .unwrap_or_else(|| panic!("no clickable {mark}: {marks:?}"));
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            dioxus::html::SerializedMouseData::default(),
        )));
        self.vdom
            .runtime()
            .handle_event("click", dioxus::dioxus_core::Event::new(data, true), id);
    }
}
