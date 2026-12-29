//! The buttons and keys of the review strip, the lane tabs and the bars about
//! escalated rows: each tells its host the one thing it stands for.

use std::cell::RefCell;

use camerata_ui_core::test_support::review_fixtures::dataset_base;
use camerata_ui_core::tree::shell::Lane;
use camerata_ui_core::tree::ViewStatus;
use dioxus::prelude::*;

use super::one_table::{EscalationBar, EscalationWhy};
use super::review_shell::ReviewShell;
use crate::click_harness::Mounted;

thread_local! {
    static TOLD: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn tell(what: impl Into<String>) {
    TOLD.with(|t| t.borrow_mut().push(what.into()));
}

/// What the host was told since the last call.
fn told() -> Vec<String> {
    TOLD.with(|t| std::mem::take(&mut *t.borrow_mut()))
}

/// Press everything on `page` that can be clicked, in the order it was drawn.
fn all_pressed(page: &Mounted) -> Vec<String> {
    told();
    for n in 0..page.listening("click") {
        page.send_nth("click", n, "");
    }
    told()
}

fn strip() -> Element {
    rsx! {
        ReviewShell {
            status: ViewStatus::Ready(dataset_base().shell),
            on_settings: Callback::new(|()| tell("settings")),
            on_commands: Callback::new(|()| tell("commands")),
            on_review_time: Callback::new(|()| tell("review time")),
        }
    }
}

#[test]
fn each_button_of_the_strip_opens_its_own_window() {
    let page = Mounted::mount_app(strip);
    let mut pressed = all_pressed(&page);
    pressed.sort();
    assert_eq!(pressed, ["commands", "review time", "settings"]);
}

fn lanes() -> Element {
    rsx! {
        ReviewShell {
            status: ViewStatus::Ready(dataset_base().shell),
            lanes: true,
            active: Lane::Tree,
            on_lane: Callback::new(|lane: Lane| tell(lane.slug())),
            on_tab_key: Callback::new(|(key, held): (String, bool)| tell(format!("{key} {held}"))),
        }
    }
}

#[test]
fn each_lane_tab_opens_its_own_lane_and_the_row_passes_its_keys_on() {
    let page = Mounted::mount_app(lanes);
    let slugs: Vec<String> = Lane::ALL.iter().map(|l| l.slug().to_string()).collect();
    assert_eq!(all_pressed(&page), slugs);
    page.send_nth("keydown", 0, "3");
    assert_eq!(told(), ["3 false"]);
}

fn escalated() -> Element {
    let queue = dataset_base().queue(true, 0, 50);
    let rows = queue.escalated.clone();
    rsx! {
        EscalationBar { view: queue, on_settings: Callback::new(|()| tell("settings")) }
        for row in rows {
            EscalationWhy {
                key: "{row.candidate.key}",
                row,
                on_needed_me: Callback::new(|key: String| tell(key)),
            }
        }
    }
}

#[test]
fn change_opens_the_settings_and_needed_me_names_its_own_row() {
    let page = Mounted::mount_app(escalated);
    assert_eq!(all_pressed(&page), ["settings"]);
    let boxes: Vec<String> = dataset_base()
        .queue(true, 0, 50)
        .escalated
        .into_iter()
        .filter(camerata_ui_core::queue::has_needed_me_box)
        .map(|r| r.candidate.key)
        .collect();
    assert!(boxes.len() > 1);
    for n in 0..page.listening("change") {
        page.send_nth("change", n, "true");
    }
    assert_eq!(told(), boxes);
}
