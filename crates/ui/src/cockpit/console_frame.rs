//! The frame every console screen is drawn in (#1178 S3): its breadcrumb, Back, the menu, the Esc
//! key and where the keyboard goes when a screen opens or closes.
//!
//! What each of them does is decided in `camerata_ui_core::console_nav`; this file owns what needs
//! a page. It names no console and no theme: Inspection is its first user (`scan/onboard.rs`) and
//! the other consoles reuse it (#1179). A screen that is not showing is not mounted (ruling Q5).

use camerata_ui_core::console_nav::{
    ConsoleNav, EscStep, Layers, MenuCursor, MenuKey, MenuPress, Moved, NavPlace, NavScreen,
    NavState, TextFocus,
};
use dioxus::prelude::*;

use crate::walkthrough::{MODAL_SELECTOR, REASON_SELECTOR};

/// The `data-control` mark of a sub-screen's **Back**.
pub(crate) const MARK_BACK: &str = "console-back";

// ── Moving ───────────────────────────────────────────────────────────────────────────────

/// The DOM id of the menu item that opens `screen`: where focus returns when it closes.
pub(crate) fn menu_item_id<S: NavScreen>(screen: S) -> String {
    format!("{}-menu-{}", S::MAIN.slug(), screen.slug())
}

/// The DOM id of a screen's root.
fn screen_id(slug: &str) -> String {
    format!("screen-{slug}")
}

/// Show what a transition answered, and put the keyboard where it says: back on the item the user
/// left from, or into a sub-screen that opened. A move that says neither leaves it alone.
pub(crate) fn go<S: NavScreen, O: NavPlace>(
    mut nav: Signal<ConsoleNav<S, O>>,
    moved: Moved<S, O>,
) {
    let opened = !moved.nav.on_main() && moved.nav.screen() != nav.peek().screen();
    let focus = match moved.focus {
        Some(target) => Some(target.as_str().to_string()),
        None => opened.then(|| screen_id(moved.nav.screen().slug())),
    };
    nav.set(moved.nav);
    if let Some(id) = focus {
        focus_once_drawn(&id);
    }
}

/// Focus the element with this id once the page has drawn it: the move that asks for it is what
/// draws it. Gives up after a second.
fn focus_once_drawn(id: &str) {
    #[cfg(test)]
    super::viewer::FOCUS_LOG.with(|l| l.borrow_mut().push(id.to_string()));
    dioxus::document::eval(&format!(
        "var n=0,t=setInterval(function(){{var e=document.getElementById('{id}');\
         if(e){{e.focus();clearInterval(t);}}else if(++n>40)clearInterval(t);}},25);"
    ));
}

// ── Esc ──────────────────────────────────────────────────────────────────────────────────

/// Hears Esc wherever the keyboard is, and says what was open at the moment of the press. It
/// listens first (capture), because a dialog closes itself on the same press: looked at any later,
/// one press would close the dialog and leave the screen too. The page is asked, not this code's
/// own state, so a dialog nobody listed still holds the screen. It never stops the key.
fn esc_js() -> String {
    format!(
        r#"if (window.__camerataConsoleEsc) document.removeEventListener("keydown", window.__camerataConsoleEsc, true);
window.__camerataConsoleEsc = function (e) {{
  if (e.key !== "Escape" || e.ctrlKey || e.metaKey || e.altKey || e.isComposing) return;
  var up = function (s) {{ return !!document.querySelector(s); }};
  var a = document.activeElement;
  var tag = a && a.tagName ? a.tagName.toLowerCase() : "";
  var prompt = up("{REASON_SELECTOR}, {MODAL_SELECTOR}, .help-backdrop");
  try {{
    dioxus.send({{
      field: tag === "input" || tag === "textarea" || tag === "select" || !!(a && a.isContentEditable),
      field_in_prompt: !!(a && a.closest && a.closest("{REASON_SELECTOR}, .cv-overlay")),
      viewer: up(".cv-overlay:not(.sk-overlay)"),
      stack: up(".sk-overlay"),
      palette: up(".pal-overlay"),
      prompt: prompt,
      walkthrough: !!window.__camerataTourActive
    }});
  }} catch (err) {{ /* the channel is being replaced */ }}
}};
document.addEventListener("keydown", window.__camerataConsoleEsc, true);
await new Promise(function () {{}});"#
    )
}

/// What the page said was open, as the ladder reads it. A field or layer the message does not
/// name counts as open: a press that cannot be read never leaves a screen.
fn parse_layers(msg: &serde_json::Value) -> Layers {
    let on = |k: &str| msg.get(k).and_then(serde_json::Value::as_bool) != Some(false);
    Layers {
        text: match (on("field"), on("field_in_prompt")) {
            (false, _) => TextFocus::Elsewhere,
            (true, true) => TextFocus::PassesEsc,
            (true, false) => TextFocus::KeepsEsc,
        },
        code_viewer: on("viewer"),
        stacked_view: on("stack"),
        palette: on("palette"),
        prompt: on("prompt"),
        walkthrough: on("walkthrough"),
    }
}

/// One Esc press on the console. The layers above the screens (the viewer, the stacked view, the
/// palette, a prompt, the walkthrough) each hear the key themselves and close themselves; the
/// console closes what is its own.
pub(crate) fn press_esc<S: NavScreen, O: NavPlace>(
    nav: Signal<ConsoleNav<S, O>>,
    layers: &Layers,
) {
    let step = nav.peek().esc_step(layers);
    if matches!(step, EscStep::CloseOverlay | EscStep::Back) {
        let moved = nav.peek().clone().back();
        go(nav, moved);
    }
}

/// Listen for Esc for as long as the console is mounted. Call once, from the console's root.
pub(crate) fn use_console_esc<S: NavScreen, O: NavPlace>(nav: Signal<ConsoleNav<S, O>>) {
    use_future(move || async move {
        let mut heard = dioxus::document::eval(&esc_js());
        while let Ok(msg) = heard.recv::<serde_json::Value>().await {
            press_esc(nav, &parse_layers(&msg));
        }
    });
}

// ── The frame ────────────────────────────────────────────────────────────────────────────

/// One screen of a console: its root (`data-screen`, `data-nav-state`), its breadcrumb and, on a
/// sub-screen, **Back**. `crumbs` is the breadcrumb, outermost first.
#[component]
pub(crate) fn ConsoleScreen(
    slug: &'static str,
    crumbs: Vec<String>,
    #[props(default)] on_back: Option<EventHandler<()>>,
    children: Element,
) -> Element {
    let mut state = use_signal(NavState::default);
    use_effect(move || state.set(NavState::Shown));
    rsx! {
        div {
            id: "{screen_id(slug)}",
            class: "onboard console-screen",
            "data-screen": slug,
            "data-nav-state": state().as_str(),
            // A sub-screen takes the keyboard when it opens. The main screen never does.
            tabindex: if on_back.is_some() { "-1" },
            div { class: "console-bar",
                if let Some(back) = on_back {
                    button {
                        class: "btn-edit-sm",
                        r#type: "button",
                        "data-control": MARK_BACK,
                        onclick: move |_| back.call(()),
                        "Back"
                    }
                }
                nav { class: "console-crumbs", "aria-label": "Breadcrumb", {crumbs.join(" > ")} }
            }
            {children}
        }
    }
}

/// One item of a console's menu.
#[derive(Clone, PartialEq)]
pub(crate) struct MenuItem {
    /// The DOM id ([`menu_item_id`]).
    pub id: String,
    pub label: &'static str,
    /// The `data-control` mark.
    pub control: &'static str,
    pub enabled: bool,
}

/// What a key means to the menu. Enter is not here: the item is a button, and the page presses a
/// button on Enter itself, so answering it as well would open the item twice.
fn menu_key(key: &Key) -> Option<MenuKey> {
    match key {
        Key::ArrowUp => Some(MenuKey::Up),
        Key::ArrowDown => Some(MenuKey::Down),
        Key::Home => Some(MenuKey::Home),
        Key::End => Some(MenuKey::End),
        _ => None,
    }
}

/// A main screen's menu: one Tab stop, the arrows, Home and End move through it and Enter opens.
/// `on_open` gets the index of the item.
#[component]
pub(crate) fn ConsoleMenu(
    label: &'static str,
    items: Vec<MenuItem>,
    on_open: EventHandler<usize>,
) -> Element {
    let enabled: Vec<bool> = items.iter().map(|i| i.enabled).collect();
    let mut cursor = use_signal(|| MenuCursor::first(&enabled));
    let ids: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
    rsx! {
        div {
            class: "console-menu",
            role: "menu",
            "aria-label": label,
            onkeydown: move |e: KeyboardEvent| {
                let Some(key) = menu_key(&e.key()) else { return };
                e.prevent_default();
                if let MenuPress::Move(to) = cursor.peek().press(key, &enabled) {
                    cursor.set(to);
                    if let Some(id) = to.index().and_then(|i| ids.get(i)) {
                        focus_once_drawn(id);
                    }
                }
            },
            for (i , item) in items.into_iter().enumerate() {
                button {
                    key: "{item.id}",
                    id: "{item.id}",
                    class: "limits-view-btn",
                    r#type: "button",
                    role: "menuitem",
                    "data-control": item.control,
                    disabled: !item.enabled,
                    tabindex: if cursor().index() == Some(i) { "0" } else { "-1" },
                    onclick: move |_| on_open.call(i),
                    "{item.label}"
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "console_frame_tests.rs"]
mod tests;
