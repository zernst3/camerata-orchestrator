//! The frame of a project's screen for the gallery: the bar, and the menu or the first line of a
//! console under it, drawn by the real components from given facts.

use camerata_ui_core::app_nav::ProjectId;
use dioxus::prelude::*;

use super::project_menu::ProjectMenu;
use super::scan::RunSessions;
use super::top_bar::{screen_slug, use_nav_here, OpenProject, TopBar};
use super::{CockpitScreen, CockpitView};

/// `view` of the project `name`, whose inspection has done the first of the second number of
/// `parts`.
#[component]
pub(crate) fn NavPage(
    name: String,
    view: CockpitView,
    #[props(default)] parts: Option<(usize, usize)>,
) -> Element {
    use_context_provider(|| Signal::new(CockpitScreen::InProject));
    let runs = use_context_provider(RunSessions::default);
    use_hook(|| {
        if let Some((done, total)) = parts {
            let mut run = runs.of(&ProjectId::new("p1"));
            run.auditing.set(true);
            run.progress.set(Some((done, total, 0, 0)));
        }
    });
    let shown = use_signal(|| view);
    let project = use_signal(|| OpenProject {
        id: "p1".to_string(),
        name: name.clone(),
    });
    let nav = use_nav_here(shown, project);
    rsx! {
        div { class: "cockpit", "data-screen": screen_slug(view),
            TopBar { nav }
            div { class: "cockpit-scroll",
                if view == CockpitView::Menu {
                    ProjectMenu { nav, project }
                }
            }
        }
    }
}
