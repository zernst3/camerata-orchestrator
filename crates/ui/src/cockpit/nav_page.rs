//! The frame of a project's screen for the gallery: the bar, and the menu or the first line of a
//! console under it, drawn by the real components from given facts.

use camerata_api_types::cost_checkpoint::CostCheckpoint;
use camerata_ui_core::app_nav::ProjectId;
use dioxus::prelude::*;

use super::project_menu::ProjectMenu;
use super::scan::RunSessions;
use super::top_bar::{screen_slug, use_nav_here, OpenProject, TopBar};
use super::{CockpitScreen, CockpitView};

/// What the inspection of the page does.
#[derive(Clone, Copy, PartialEq, Default)]
pub(crate) enum RunShown {
    #[default]
    None,
    /// So many parts done of so many.
    Running(usize, usize),
    /// It stopped at its spend limit.
    Paused,
    Failed,
}

/// `view` of the project `name`, whose inspection does `run`.
#[component]
pub(crate) fn NavPage(name: String, view: CockpitView, #[props(default)] run: RunShown) -> Element {
    use_context_provider(|| Signal::new(CockpitScreen::InProject));
    let runs = use_context_provider(RunSessions::default);
    use_hook(|| {
        let mut kept = runs.of(&ProjectId::new("p1"));
        match run {
            RunShown::None => {}
            RunShown::Running(done, total) => {
                kept.auditing.set(true);
                kept.progress.set(Some((done, total, 0, 0)));
            }
            RunShown::Paused => kept.checkpoint.set(Some(CostCheckpoint {
                approved_usd: 25.0,
                spent_usd: 24.1,
                projected_usd: 38.0,
                pieces_done: 14,
                pieces_left: 26,
                stopped: true,
                ..CostCheckpoint::default()
            })),
            RunShown::Failed => kept.failed.set(Some("The server went away.".to_string())),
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
