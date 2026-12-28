//! The bar on top of the project menu and of every console: Back, the breadcrumb and the usage
//! meter (#1253). [`NavHere`] is the one place that moves between the levels: the bar, the menu and
//! the Projects list go through it.

use camerata_ui_core::app_nav::{AppNav, Crumb, CrumbPress, Landing, Level, ProjectId, Stepped};
use camerata_ui_core::console_nav::{InspectionScreen, NavPlace};
use camerata_ui_core::project_menu::{lines, MenuEntry, MenuFacts, MenuLine, RepoStep};
use dioxus::prelude::*;

use super::{CockpitScreen, CockpitView, UsageMeter};
use crate::features::Feature;

pub(super) const NAV_BACK: &str = "nav-back";
pub(super) const CRUMB_PROJECTS: &str = "crumb-projects";
pub(super) const CRUMB_PROJECT: &str = "crumb-project";
pub(super) const CRUMB_CONSOLE: &str = "crumb-console";

/// What gets the focus on the place the person comes back to. The shell holds it, because the
/// place that knows it goes before the one that needs it is drawn.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ComingBack(pub Signal<Option<Landing>>);

/// What a console that was just opened gives the keyboard to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Opened {
    /// It was given already, or no console is on.
    #[default]
    Seen,
    /// From the menu: the table takes it when it comes back with a row in hand.
    Console,
    /// By the run chip: what the inspection does ([`super::scan::RunStatusPlace`]).
    AtStatus,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct JustOpened(pub Signal<Opened>);

/// The console the next project opens at, asked for on Projects by the run chip. The menu when
/// nothing is.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct OpenAt(pub Signal<Option<CockpitView>>);

/// The step below the Inspection that shows in its place, and the id of what opened it. Only while
/// the Inspection is the console that is on.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct StepBelow(pub Signal<Option<(InspectionScreen, &'static str)>>);

impl StepBelow {
    pub(crate) fn open(self, screen: InspectionScreen, opened_by: &'static str) {
        let mut step = self.0;
        if let Some(mut direction) = try_consume_context::<NavDirection>() {
            direction.0.set(FORWARD);
        }
        step.set(Some((screen, opened_by)));
    }
}

/// Which way the last move between screens went, for the movement (`data-nav-direction`).
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct NavDirection(pub Signal<&'static str>);

const FORWARD: &str = "forward";
const BACK: &str = "back";

/// The open project, once the server has said which one it is.
#[derive(Clone, PartialEq, Default)]
pub(super) struct OpenProject {
    pub id: String,
    pub name: String,
}

/// The console an entry of the menu opens. "Back to Projects" is a way up and has none.
pub(super) fn view_of(entry: MenuEntry) -> Option<CockpitView> {
    Some(match entry {
        MenuEntry::Inspection => CockpitView::Onboard,
        MenuEntry::GovernedDevelopment => CockpitView::Stories,
        MenuEntry::Rules => CockpitView::Rules,
        MenuEntry::RepositoryWorkspace => CockpitView::Workspace,
        MenuEntry::DesignCanvas => CockpitView::Design,
        MenuEntry::Docs => CockpitView::Docs,
        MenuEntry::Settings => CockpitView::Credentials,
        MenuEntry::BackToProjects => return None,
    })
}

/// The entry that opens `view`. The menu itself has none, and neither has Routines, which nothing
/// leads to any more (#288).
fn entry_of(view: CockpitView) -> Option<MenuEntry> {
    let entries = MenuEntry::ALL.iter().copied();
    entries.into_iter().find(|e| view_of(*e) == Some(view))
}

/// The name of what `view` shows in `data-screen`.
pub(super) fn screen_slug(view: CockpitView) -> &'static str {
    match view {
        CockpitView::Menu => "project-menu",
        CockpitView::Routines => "routines",
        console => entry_of(console).map_or("", NavPlace::slug),
    }
}

/// The menu of a project. Repositories are chosen in the Inspection until #1180, so no entry is
/// closed: each console holds what it cannot do without a repository's folder.
pub(super) fn menu_lines() -> Vec<MenuLine> {
    let parts_on: Vec<Feature> = [Feature::GovernedDevelopment, Feature::DesignCanvas]
        .into_iter()
        .filter(|part| crate::features::on(*part))
        .collect();
    lines(&MenuFacts {
        parts_on: &parts_on,
        repos: 0,
        readiness: None,
        has_inspection: None,
        repo_step: RepoStep::Inspection,
    })
}

/// Where the person is inside a project, and the moves from there.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct NavHere {
    view: Signal<CockpitView>,
    screen: Signal<CockpitScreen>,
    back: Option<ComingBack>,
    opened: Option<JustOpened>,
    below: Option<StepBelow>,
    direction: Option<NavDirection>,
    project: Signal<OpenProject>,
}

/// The nav of the page, for a component inside a project.
pub(super) fn use_nav_here(view: Signal<CockpitView>, project: Signal<OpenProject>) -> NavHere {
    let screen = use_context::<Signal<CockpitScreen>>();
    let back = try_use_context::<ComingBack>();
    NavHere {
        view,
        screen,
        back,
        opened: try_use_context::<JustOpened>(),
        below: try_use_context::<StepBelow>(),
        direction: try_use_context::<NavDirection>(),
        project,
    }
}

impl NavHere {
    /// Routines is a console without an entry: from there one goes up as from any other.
    pub(super) fn place(self) -> AppNav {
        let project = ProjectId::new(self.project.peek().id.clone());
        let nav = AppNav::new().open_project(project).nav;
        let shown = super::shown_view(*self.view.peek());
        if shown == CockpitView::Menu {
            return nav;
        }
        let entry = entry_of(shown).unwrap_or(MenuEntry::Inspection);
        nav.open_entry(entry, &menu_lines()).nav
    }

    /// The step below the console that shows in its place.
    pub(super) fn step(self) -> Option<InspectionScreen> {
        let on = super::shown_view((self.view)()) == CockpitView::Onboard;
        let step = self.below.filter(|_| on)?;
        let (screen, _) = (*step.0.read())?;
        Some(screen)
    }

    /// Back from the step below the console to the console, on what opened it. `false` when there
    /// is no such step.
    fn step_back(self) -> bool {
        let Some((_, opened_by)) = self.step().and(self.below).and_then(|b| *b.0.peek()) else {
            return false;
        };
        self.leave_the_step();
        self.moves(BACK);
        super::viewer::focus_when_there(opened_by);
        true
    }

    /// Which way the screen that shows came in.
    pub(super) fn direction(self) -> &'static str {
        self.direction.map_or(FORWARD, |d| (d.0)())
    }

    fn moves(self, to: &'static str) {
        if let Some(mut direction) = self.direction.filter(|d| *d.0.peek() != to) {
            direction.0.set(to);
        }
    }

    fn leave_the_step(self) {
        if let Some(mut below) = self.below.filter(|b| b.0.peek().is_some()) {
            below.0.set(None);
        }
    }

    fn go(self, to: Stepped) {
        use camerata_ui_core::app_nav::Place;
        self.leave_the_step();
        self.moves(if to.focus.is_some() { BACK } else { FORWARD });
        let (mut view, mut screen) = (self.view, self.screen);
        if let Some(mut back) = self.back.filter(|_| to.focus.is_some()) {
            back.0.set(to.focus);
        }
        if let Some(mut opened) = self.opened {
            let console = matches!(to.nav.place(), Place::Console(..));
            opened.0.set(if console {
                Opened::Console
            } else {
                Opened::Seen
            });
        }
        match to.nav.place() {
            Place::Projects | Place::Home(_) => screen.set(CockpitScreen::Projects),
            Place::Menu(_) => view.set(CockpitView::Menu),
            Place::Console(_, entry) => {
                if let Some(console) = view_of(*entry) {
                    view.set(console);
                }
            }
        }
    }

    /// The `data-screen` of what is on.
    pub(super) fn slug(self) -> &'static str {
        self.step().map_or_else(
            || screen_slug(super::shown_view(*self.view.peek())),
            NavPlace::slug,
        )
    }

    /// One level up: from the step below a console to the console, from there to the menu, from the
    /// menu to Projects.
    pub(super) fn up(self) {
        if !self.step_back() {
            self.go(self.place().up());
        }
    }

    pub(super) fn up_to(self, level: Level) {
        self.go(self.place().up_to(level));
    }

    pub(super) fn open(self, entry: MenuEntry) {
        self.go(self.place().open_entry(entry, &menu_lines()));
    }

    /// The Inspection, at what its run does.
    pub(super) fn open_status(self) {
        if self.slug() != MenuEntry::Inspection.slug() {
            self.open(MenuEntry::Inspection);
        }
        if let Some(mut opened) = self.opened {
            opened.0.set(Opened::AtStatus);
        }
    }

    fn breadcrumb(self) -> Vec<Crumb> {
        let mut crumbs = self
            .place()
            .breadcrumb(&self.project.read().name, self.step().map(NavPlace::title));
        if (self.view)() == CockpitView::Routines {
            if let Some(last) = crumbs.last_mut() {
                last.text = "Routines".to_string();
            }
        }
        crumbs
    }
}

#[component]
pub(super) fn TopBar(nav: NavHere) -> Element {
    let shown = super::shown_view((nav.view)());
    let up = if nav.step().is_some() {
        "Back to the Inspection"
    } else if shown == CockpitView::Menu {
        "Back to Projects"
    } else {
        "Back to the project menu"
    };
    rsx! {
        div { class: "top-bar",
            button {
                class: "btn-edit-sm top-bar-back",
                "data-control": NAV_BACK,
                "aria-label": up,
                title: up,
                onclick: move |_| nav.up(),
                "\u{2039} Back"
            }
            nav { class: "top-bar-crumbs", "aria-label": "Breadcrumb",
                for (at , crumb) in nav.breadcrumb().into_iter().enumerate() {
                    if at > 0 {
                        span { class: "top-bar-slash", "aria-hidden": "true", "/" }
                    }
                    CrumbPart { nav, crumb }
                }
            }
            div { class: "top-bar-end",
                // A key counts only in a list, and the project is known after the bar is drawn.
                for project in [nav.project.read().id.clone()] {
                    super::run_chip::RunChip {
                        key: "{project}",
                        project,
                        on_press: move |()| nav.open_status(),
                    }
                }
                UsageMeter {}
            }
        }
    }
}

#[component]
fn CrumbPart(nav: NavHere, crumb: Crumb) -> Element {
    let Some(press) = crumb.leads_to else {
        return rsx! {
            span { class: "top-bar-here", "aria-current": "page", "data-control": "crumb-here", title: "{crumb.text}", "{crumb.text}" }
        };
    };
    let mark = match press {
        CrumbPress::UpTo(Level::Projects) => CRUMB_PROJECTS,
        CrumbPress::UpTo(_) => CRUMB_PROJECT,
        CrumbPress::MainScreen => CRUMB_CONSOLE,
    };
    rsx! {
        button {
            class: "top-bar-crumb",
            "data-control": mark,
            title: "{crumb.text}",
            onclick: move |_| match press {
                CrumbPress::UpTo(level) => nav.up_to(level),
                CrumbPress::MainScreen => nav.up(),
            },
            "{crumb.text}"
        }
    }
}
