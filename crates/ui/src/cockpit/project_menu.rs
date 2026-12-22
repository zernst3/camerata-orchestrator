//! The project menu and the breadcrumb bar (#1253): how a person moves inside an open project.
//!
//! Opening a project shows [`ProjectMenu`], one item per console. Every console, and the menu
//! itself, sits under [`BreadcrumbBar`], which leads back up a level and holds the usage meter.

use std::rc::Rc;

use super::*;
use camerata_ui_core::walkthrough::target;

/// What a menu item does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Open(CockpitView),
    BackToProjects,
}

/// One line of the menu.
struct Item {
    label: &'static str,
    /// Its `data-control`.
    control: &'static str,
    choice: Choice,
    /// The walkthrough's id, on the two items its steps point at.
    tour: Option<&'static str>,
}

const fn console(
    view: CockpitView,
    label: &'static str,
    control: &'static str,
    tour: Option<&'static str>,
) -> Item {
    Item {
        label,
        control,
        choice: Choice::Open(view),
        tour,
    }
}

/// The menu, in the order docs/NAVIGATION_MAP.md gives it. Routines is not on it (#288).
const ITEMS: [Item; 8] = [
    console(
        CockpitView::Onboard,
        "Inspection",
        "menu-inspection",
        Some(target::NAV_ONBOARD),
    ),
    console(
        CockpitView::Stories,
        "Governed Development",
        "menu-governed-development",
        None,
    ),
    console(CockpitView::Rules, "Rules", "menu-rules", None),
    console(
        CockpitView::Workspace,
        "Repository Workspace",
        "menu-repository-workspace",
        None,
    ),
    console(
        CockpitView::Design,
        "Design Canvas",
        "menu-design-canvas",
        None,
    ),
    console(CockpitView::Docs, "Docs", "menu-docs", None),
    console(
        CockpitView::Credentials,
        "Settings",
        "menu-settings",
        Some(target::SETTINGS),
    ),
    Item {
        label: "Back to Projects",
        control: "menu-back-to-projects",
        choice: Choice::BackToProjects,
        tour: None,
    },
];

/// The name of the console `view` shows, or `None` on the menu itself.
fn console_name(view: CockpitView) -> Option<&'static str> {
    match view {
        CockpitView::Menu => None,
        CockpitView::Routines => Some("Routines"),
        _ => ITEMS
            .iter()
            .find(|item| item.choice == Choice::Open(view))
            .map(|item| item.label),
    }
}

/// The project's name as the menu and the bar show it, with a stand-in while it is being read.
fn shown_name(project: Option<&str>) -> String {
    project.unwrap_or("This project").to_string()
}

/// The first screen of an open project: its consoles, one per line. Up and Down move the focus,
/// Enter opens the focused item.
#[component]
pub(super) fn ProjectMenu(project: Option<String>, view: Signal<CockpitView>) -> Element {
    let mut view = view;
    let mut screen = use_context::<Signal<CockpitScreen>>();
    let mut at = use_signal(|| 0_usize);
    let mut drawn = use_signal(|| [const { None::<Rc<MountedData>> }; ITEMS.len()]);
    let mut choose = move |choice: Choice| match choice {
        Choice::Open(console) => view.set(console),
        Choice::BackToProjects => screen.set(CockpitScreen::Projects),
    };
    let focus = move |index: usize| {
        let element = drawn.peek()[index].clone();
        spawn(async move {
            if let Some(element) = element {
                let _ = element.set_focus(true).await;
            }
        });
    };
    let on_key = move |e: KeyboardEvent| {
        let here = *at.peek();
        match e.key() {
            Key::ArrowDown | Key::ArrowUp => {
                e.prevent_default();
                let next = if e.key() == Key::ArrowDown {
                    (here + 1).min(ITEMS.len() - 1)
                } else {
                    here.saturating_sub(1)
                };
                at.set(next);
                focus(next);
            }
            Key::Enter => {
                e.prevent_default();
                // A held Enter still repeating from the Open button that led here opens nothing.
                if !e.is_auto_repeating() {
                    choose(ITEMS[here].choice);
                }
            }
            _ => {}
        }
    };
    rsx! {
        div { class: "project-menu",
            h1 { id: "project-menu-name", class: "h1", {shown_name(project.as_deref())} }
            div {
                class: "project-menu-items",
                role: "menu",
                "aria-labelledby": "project-menu-name",
                onkeydown: on_key,
                for (index , item) in ITEMS.iter().enumerate() {
                    button {
                        key: "{item.control}",
                        class: "project-menu-item",
                        role: "menuitem",
                        // One stop in the tab order: the item the arrow keys are on.
                        tabindex: if at() == index { "0" } else { "-1" },
                        "data-control": item.control,
                        "data-tour": item.tour,
                        onmounted: move |e| {
                            drawn.write()[index] = Some(e.data());
                            if index == 0 {
                                focus(0);
                            }
                        },
                        onfocus: move |_| at.set(index),
                        onclick: move |_| choose(item.choice),
                        "{item.label}"
                    }
                }
            }
        }
    }
}

/// The bar at the top of every screen inside a project: `Projects / <project> / <console>`, with
/// the usage meter at its right end. On the menu it ends at the project.
#[component]
pub(super) fn BreadcrumbBar(project: Option<String>, view: Signal<CockpitView>) -> Element {
    let mut view = view;
    let mut screen = use_context::<Signal<CockpitScreen>>();
    let name = shown_name(project.as_deref());
    let projects_mark = "crumb-projects";
    let project_mark = "crumb-project";
    rsx! {
        div { class: "crumb-bar",
            nav { class: "crumbs", "aria-label": "Breadcrumb",
                button {
                    class: "crumb",
                    "data-control": projects_mark,
                    onclick: move |_| screen.set(CockpitScreen::Projects),
                    "Projects"
                }
                span { class: "crumb-sep", "aria-hidden": "true", "/" }
                if let Some(console) = console_name(view()) {
                    button {
                        class: "crumb crumb-project",
                        "data-control": project_mark,
                        onclick: move |_| view.set(CockpitView::Menu),
                        "{name}"
                    }
                    span { class: "crumb-sep", "aria-hidden": "true", "/" }
                    span { class: "crumb-here", "aria-current": "page", "{console}" }
                } else {
                    span { class: "crumb-here", "aria-current": "page", "{name}" }
                }
            }
            UsageMeter {}
        }
    }
}
