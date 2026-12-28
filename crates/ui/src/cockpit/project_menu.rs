//! The project menu (#1253): what opening a project shows. One entry for each console that is
//! switched on, then the way back to the projects. Which entries there are and what the keys do is
//! pure (`camerata_ui_core::project_menu`, `camerata_ui_core::console_nav`).

use camerata_ui_core::app_nav::Landing;
use camerata_ui_core::console_nav::{MenuCursor, MenuKey, MenuPress, NavPlace};
use camerata_ui_core::project_menu::{cursor_on, enabled, MenuEntry, MenuLine};
use camerata_ui_core::walkthrough::target;
use dioxus::prelude::*;

use super::top_bar::{menu_lines, ComingBack, NavHere, OpenProject};
use super::viewer::focus_element_in_place;

/// The `data-control` mark of the menu itself, which takes the keys.
const MENU: &str = "project-menu";

/// The id and the `data-control` mark of an entry's button.
pub(super) fn entry_mark(entry: MenuEntry) -> String {
    format!("menu-{}", entry.slug())
}

/// The walkthrough points at two entries by these ids (`data-tour`).
fn tour_target(entry: MenuEntry) -> Option<&'static str> {
    match entry {
        MenuEntry::Inspection => Some(target::NAV_ONBOARD),
        MenuEntry::Settings => Some(target::SETTINGS),
        _ => None,
    }
}

fn menu_key(key: &Key) -> Option<MenuKey> {
    Some(match key {
        Key::ArrowUp => MenuKey::Up,
        Key::ArrowDown => MenuKey::Down,
        Key::Home => MenuKey::Home,
        Key::End => MenuKey::End,
        Key::Enter => MenuKey::Enter,
        _ => return None,
    })
}

#[component]
pub(super) fn ProjectMenu(nav: NavHere, project: Signal<OpenProject>) -> Element {
    let lines = menu_lines();
    let coming_back = try_use_context::<ComingBack>();
    // The first entry has the focus on arrival, and the one a person left by on the way back.
    let mut cursor = use_signal(|| {
        let lines = menu_lines();
        let left_by = coming_back.and_then(|back| match &*back.0.peek() {
            Some(Landing::MenuEntry(entry)) => Some(*entry),
            _ => None,
        });
        left_by.map_or_else(
            || MenuCursor::first(&enabled(&lines)),
            |entry| cursor_on(entry, &lines),
        )
    });
    use_effect(move || {
        if let Some(mut back) = coming_back {
            back.0.set(None);
        }
        focus_on(*cursor.peek());
    });
    let on_key = move |e: KeyboardEvent| {
        let lines = menu_lines();
        let Some(key) = menu_key(&e.key()).filter(|_| e.modifiers().is_empty()) else {
            return;
        };
        e.prevent_default();
        let here = *cursor.peek();
        match here.press(key, &enabled(&lines)) {
            MenuPress::Move(to) => {
                cursor.set(to);
                focus_on(to);
            }
            MenuPress::Open(at) => nav.open(lines[at].entry),
            MenuPress::Nothing => {}
        }
    };
    rsx! {
        div { class: "project-menu", "data-control": MENU, onkeydown: on_key,
            h1 { class: "h1", "{project.read().name}" }
            for (at , line) in lines.into_iter().enumerate() {
                MenuButton { key: "{line.entry.slug()}", nav, line, on_focus: move |_| {
                    let to = MenuCursor::on(at, &enabled(&menu_lines()));
                    if *cursor.peek() != to {
                        cursor.set(to);
                    }
                } }
            }
        }
    }
}

fn focus_on(cursor: MenuCursor) {
    let line = cursor.index().and_then(|at| menu_lines().get(at).copied());
    if let Some(line) = line {
        focus_element_in_place(&entry_mark(line.entry));
    }
}

#[component]
fn MenuButton(nav: NavHere, line: MenuLine, on_focus: EventHandler<()>) -> Element {
    let mark = entry_mark(line.entry);
    rsx! {
        button {
            id: "{mark}",
            class: "project-menu-entry",
            "data-control": "{mark}",
            "data-tour": tour_target(line.entry),
            disabled: line.closed_because.is_some(),
            onfocus: move |_| on_focus.call(()),
            onclick: move |_| nav.open(line.entry),
            span { {line.entry.title()} }
            if let Some(why) = line.closed_because {
                small { "{why}" }
            }
        }
    }
}

#[cfg(test)]
pub(in crate::cockpit) mod tests;
