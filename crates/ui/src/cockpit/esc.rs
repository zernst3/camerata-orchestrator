//! Esc closes one thing per press, and with nothing open it goes one level up (navigation plan
//! C3). What a press does is pure (`camerata_ui_core::console_nav::esc`); this is its adapter.
//!
//! - Everything that opens over a page names itself with one [`EscLayer`] inside it. It is there
//!   exactly as long as the thing is on the screen, so a prompt whose table is not drawn is no
//!   layer by itself, and it knows how to close it.
//! - The page listens for Esc itself and not an element, because the focus is often nowhere: the
//!   button that had it went with the window it closed. It notes what was open and where the focus
//!   was BEFORE any handler ran, and sends that after they ran.
//! - Most windows have an Esc of their own for as long as the focus is in them. That one runs
//!   first. The top layer of the press is gone then, and nothing else is closed for it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use camerata_ui_core::app_nav::AppNav;
use camerata_ui_core::console_nav::{EscStep, Layer, Layers, TextFocus};
use dioxus::prelude::*;

use super::top_bar::NavHere;

/// On an element whose keys are its own: Esc there is not the page's (a group header, where it
/// gives the keyboard back to the table).
pub(crate) const KEEPS_ESC: &str = "keeps";
/// On a search box: Esc is the box's while there is text in it.
pub(crate) const KEEPS_ESC_WITH_TEXT: &str = "with-text";
/// On a frame whose fields have no use for Esc: the press goes on. The field is let go of first,
/// because some save what was typed only when they are left.
pub(crate) const PASSES_ESC: &str = "passes";

/// The page's half. It never stops or changes an event.
const ESC_JS: &str = r#"
    window.__camerataEscSend = function (press) {
        try { dioxus.send(press); } catch (err) { /* channel mid-reinstall */ }
    };
    if (!window.__camerataEscInstalled) {
        window.__camerataEscInstalled = true;
        var typedIn = function (el) {
            if (!el || !el.tagName) return false;
            if (el.isContentEditable) return true;
            var tag = el.tagName.toLowerCase();
            if (tag === "textarea" || tag === "select") return true;
            return tag === "input"
                && !/^(button|checkbox|color|file|image|radio|range|reset|submit)$/.test(el.type);
        };
        window.addEventListener("keydown", function (e) {
            if (e.key !== "Escape" || e.repeat || e.isComposing) return;
            if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
            var at = document.activeElement;
            var text = "elsewhere", leave = null;
            if (at && at.closest && at.closest('[data-esc="keeps"]')) text = "keeps";
            else if (typedIn(at)) {
                var said = at.closest("[data-esc]");
                var how = said ? said.getAttribute("data-esc") : "";
                if (how === "passes") leave = at;
                text = leave || (how === "with-text" && at.value === "") ? "passes" : "keeps";
            }
            var windows = Array.prototype.slice.call(document.querySelectorAll(
                '.rule-modal-overlay, .deep-export-modal-overlay, [aria-modal="true"]'));
            var page = document.querySelector(".cockpit[data-screen]");
            var press = {
                text: text,
                layers: Array.prototype.map.call(document.querySelectorAll("[data-layer]"),
                    function (el) { return Number(el.getAttribute("data-layer")); }),
                unnamed: windows.some(function (el) {
                    return !el.querySelector("[data-layer]");
                }),
                screen: page ? page.getAttribute("data-screen") : ""
            };
            // After the handlers of the page: a window that closes itself is gone by then.
            setTimeout(function () {
                if (leave && document.activeElement === leave) leave.blur();
                window.__camerataEscSend(press);
            }, 0);
        }, true);
    }
    await new Promise(function () {});
"#;

/// The page as it was when Esc was pressed.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub(crate) struct EscPress {
    /// `elsewhere`, `keeps` or `passes`: [`TextFocus`].
    pub text: String,
    /// The `data-layer` numbers that were drawn. A higher one was opened later.
    pub layers: Vec<u32>,
    /// A window without an [`EscLayer`] was up. It keeps the page under it.
    pub unnamed: bool,
    /// The `data-screen` of the project page, or empty on Projects.
    pub screen: String,
}

impl EscPress {
    fn text_focus(&self) -> TextFocus {
        match self.text.as_str() {
            "elsewhere" => TextFocus::Elsewhere,
            "passes" => TextFocus::PassesEsc,
            _ => TextFocus::KeepsEsc,
        }
    }
}

#[derive(Clone)]
struct Open {
    id: u32,
    kind: Layer,
    close: Callback<()>,
}

/// What is open in the window, in the order it was opened, and the page of the open project.
#[derive(Clone, Default)]
pub(crate) struct EscLayers {
    open: Rc<RefCell<Vec<Open>>>,
    last_id: Rc<Cell<u32>>,
    page: Rc<RefCell<Option<NavHere>>>,
}

impl EscLayers {
    fn opened(&self, kind: Layer, close: Callback<()>) -> u32 {
        let id = self.last_id.get() + 1;
        self.last_id.set(id);
        self.open.borrow_mut().push(Open { id, kind, close });
        id
    }

    fn closed(&self, id: u32) {
        self.open.borrow_mut().retain(|layer| layer.id != id);
    }

    /// The page of a project is on the screen until its component goes.
    pub(super) fn show_page(&self, nav: NavHere) {
        *self.page.borrow_mut() = Some(nav);
    }

    pub(super) fn leave_page(&self) {
        *self.page.borrow_mut() = None;
    }

    pub(crate) fn pressed(&self, press: &EscPress) {
        let still_open: Vec<Open> = {
            let open = self.open.borrow();
            let there = open.iter().filter(|l| press.layers.contains(&l.id));
            there.cloned().collect()
        };
        let top = press.layers.iter().max();
        if top.is_some_and(|top| still_open.last().map(|l| l.id) != Some(*top)) {
            return; // It closed itself.
        }
        if press.unnamed {
            return;
        }
        let layers = Layers {
            text: press.text_focus(),
            open: still_open.iter().map(|l| l.kind).collect(),
        };
        let page = *self.page.borrow();
        let place = page.map_or_else(AppNav::new, NavHere::place);
        match place.esc_step(&layers) {
            EscStep::Close(kind) => {
                if let Some(layer) = still_open.iter().rev().find(|l| l.kind == kind) {
                    layer.close.call(());
                }
            }
            EscStep::UpToMenu | EscStep::UpToProjects => {
                // A second press can come before the first one's page is drawn.
                if let Some(nav) = page.filter(|nav| nav.slug() == press.screen) {
                    nav.up();
                }
            }
            EscStep::Ignore | EscStep::CloseOverlay | EscStep::Back => {}
        }
    }
}

/// Provide the layers of the window. Call once, in the shell; [`EscListener`] goes beside the page.
pub(super) fn provide_esc_layers() {
    let layers = use_context_provider(EscLayers::default);
    #[cfg(test)]
    tests::WINDOW.with(|w| *w.borrow_mut() = Some(layers));
    #[cfg(not(test))]
    let _ = layers;
}

#[component]
pub(super) fn EscListener() -> Element {
    let layers = use_context::<EscLayers>();
    use_future(move || {
        let layers = layers.clone();
        async move {
            loop {
                let mut listener = dioxus::document::eval(ESC_JS);
                while let Ok(press) = listener.recv::<EscPress>().await {
                    layers.pressed(&press);
                }
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            }
        }
    });
    rsx! {}
}

/// Says that the thing it stands in is open over the page, and how Esc closes it. Put it first in
/// the element that comes and goes. `on_close` must do nothing for a window that cannot be closed
/// at the moment (a deletion on its way): the page under it stays all the same.
#[component]
pub(crate) fn EscLayer(
    #[props(default = Layer::Window)] kind: Layer,
    on_close: Callback<()>,
) -> Element {
    let layers = try_use_context::<EscLayers>();
    let mut newest = use_hook(|| CopyValue::new(on_close));
    newest.set(on_close);
    let id = use_hook(|| {
        let close = Callback::new(move |()| newest.peek().call(()));
        layers.as_ref().map(|l| l.opened(kind, close))
    });
    use_drop(move || {
        if let Some((layers, id)) = layers.as_ref().zip(id) {
            layers.closed(id);
        }
    });
    rsx! {
        if let Some(id) = id {
            span { hidden: true, "data-layer": "{id}" }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
