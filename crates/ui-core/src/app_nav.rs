//! The levels above a console: Projects, the project menu and the console that is open (#1179,
//! #1253, navigation plan A2).
//!
//! [`AppNav`] says where the person is and goes one level up at a time. What is open inside a
//! console is not here: each console keeps a [`ConsoleNav`](crate::console_nav::ConsoleNav) of its
//! own. Esc asks that one first, and only when nothing is left to close there does it answer
//! [`EscStep::UpToMenu`].
//!
//! Every move returns a [`Stepped`]: the next place and, when the person comes back to a place
//! they left, what had the focus there. That is worked out from the place itself, so it is right
//! after a restart too.

use serde::{Deserialize, Serialize};

use crate::console_nav::{EscStep, Layers, NavPlace};
use crate::project_menu::{MenuEntry, MenuLine};

/// A project's id, as the server names it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProjectId(String);

impl ProjectId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A screen of the Projects home beside the list, for every project at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HomeScreen {
    Docs,
    Settings,
}

impl NavPlace for HomeScreen {
    const ALL: &'static [Self] = &[Self::Docs, Self::Settings];

    fn slug(self) -> &'static str {
        match self {
            Self::Docs => "docs",
            Self::Settings => "settings",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Docs => "Docs",
            Self::Settings => "Settings",
        }
    }
}

/// Where the person is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// The list of projects. Nothing is above it.
    Projects,
    Home(HomeScreen),
    /// The menu of a project.
    Menu(ProjectId),
    /// A console of a project. Never [`MenuEntry::BackToProjects`], which is a way up.
    Console(ProjectId, MenuEntry),
}

/// The levels, from the top down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Projects,
    /// The project menu, and the screens of the home: one step below Projects.
    Menu,
    Console,
}

/// What gets the focus on the place the person comes back to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Landing {
    /// This project's card on Projects.
    ProjectCard(ProjectId),
    /// This entry of the project menu. When it is gone or closed by now,
    /// [`cursor_on`](crate::project_menu::cursor_on) finds the nearest one.
    MenuEntry(MenuEntry),
    /// The way into this screen of the home.
    Home(HomeScreen),
}

/// The result of a move.
#[must_use]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stepped {
    pub nav: AppNav,
    /// Set when the person came back up. `None` leaves the focus to the new place.
    pub focus: Option<Landing>,
}

/// What a press on a part of the breadcrumb does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrumbPress {
    /// Go up to this level ([`AppNav::up_to`]).
    UpTo(Level),
    /// Stay in the console and show its main screen
    /// ([`ConsoleNav::open_screen`](crate::console_nav::ConsoleNav::open_screen)), which is Back
    /// from the step below it.
    MainScreen,
}

/// One part of the breadcrumb.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crumb {
    pub text: String,
    /// `None` for the place showing.
    pub leads_to: Option<CrumbPress>,
}

/// The first part of every breadcrumb.
const PROJECTS: &str = "Projects";

/// Where the person is, above the inside of a console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppNav {
    place: Place,
}

impl Default for AppNav {
    fn default() -> Self {
        Self::new()
    }
}

impl AppNav {
    /// The app opened fresh, on Projects.
    pub fn new() -> Self {
        Self {
            place: Place::Projects,
        }
    }

    pub fn place(&self) -> &Place {
        &self.place
    }

    pub fn level(&self) -> Level {
        match self.place {
            Place::Projects => Level::Projects,
            Place::Home(_) | Place::Menu(_) => Level::Menu,
            Place::Console(..) => Level::Console,
        }
    }

    /// Open a screen of the home.
    pub fn open_home(self, screen: HomeScreen) -> Stepped {
        Self::enter(Place::Home(screen))
    }

    /// Open a project on its menu, from any place.
    pub fn open_project(self, project: ProjectId) -> Stepped {
        Self::enter(Place::Menu(project))
    }

    /// Open an entry of the project menu, from the menu, another console of the project, the palette
    /// or the run chip. `menu` is the menu of the project ([`lines`](crate::project_menu::lines)):
    /// an entry that is not listed there or is closed does not open, whoever asks. "Back to
    /// Projects" goes up to them. Outside a project nothing happens.
    pub fn open_entry(self, entry: MenuEntry, menu: &[MenuLine]) -> Stepped {
        let project = match &self.place {
            Place::Menu(project) | Place::Console(project, _) => project.clone(),
            Place::Projects | Place::Home(_) => return self.stay(),
        };
        match entry {
            MenuEntry::BackToProjects => self.up_to(Level::Projects),
            console if opens(console, menu) => Self::enter(Place::Console(project, console)),
            _ => self.stay(),
        }
    }

    /// Go up one level. On Projects nothing happens.
    pub fn up(self) -> Stepped {
        let (place, focus) = match self.place {
            Place::Projects => return self.stay(),
            Place::Home(screen) => (Place::Projects, Landing::Home(screen)),
            Place::Menu(project) => (Place::Projects, Landing::ProjectCard(project)),
            Place::Console(project, entry) => (Place::Menu(project), Landing::MenuEntry(entry)),
        };
        Stepped {
            nav: Self { place },
            focus: Some(focus),
        }
    }

    /// Go up to `level`, from the breadcrumb. Focus lands on what leads back down. Nothing happens
    /// when the person is at that level or above it.
    pub fn up_to(self, level: Level) -> Stepped {
        let mut stepped = self.stay();
        while stepped.nav.level() > level {
            stepped = stepped.nav.up();
        }
        stepped
    }

    /// The breadcrumb, outermost first: `Projects / name / console`. `below` names the step below
    /// the console, for example the date of an earlier inspection.
    pub fn breadcrumb(&self, project_name: &str, below: Option<&str>) -> Vec<Crumb> {
        let menu = CrumbPress::UpTo(Level::Menu);
        let mut parts = vec![(PROJECTS, CrumbPress::UpTo(Level::Projects))];
        match &self.place {
            Place::Projects => {}
            Place::Home(screen) => parts.push((screen.title(), menu)),
            Place::Menu(_) => parts.push((project_name, menu)),
            Place::Console(_, entry) => {
                parts.push((project_name, menu));
                parts.push((entry.title(), CrumbPress::MainScreen));
                // The last part never leads anywhere, so what stands here for it is not read.
                parts.extend(below.map(|step| (step, CrumbPress::MainScreen)));
            }
        }
        let last = parts.len() - 1;
        parts
            .into_iter()
            .enumerate()
            .map(|(at, (text, press))| Crumb {
                text: text.to_string(),
                leads_to: (at < last).then_some(press),
            })
            .collect()
    }

    /// What one Esc press does here, given what is open above the place. For a console with a
    /// navigation of its own ask that one ([`ConsoleNav::esc_step`]): it ends in the same step.
    ///
    /// [`ConsoleNav::esc_step`]: crate::console_nav::ConsoleNav::esc_step
    pub fn esc_step(&self, layers: &Layers) -> EscStep {
        layers.esc_step_or(match self.place {
            Place::Projects => EscStep::Ignore,
            Place::Home(_) | Place::Menu(_) => EscStep::UpToProjects,
            Place::Console(..) => EscStep::UpToMenu,
        })
    }

    /// What to write down at every move, so that the place can be opened again after a crash.
    pub fn saved(&self) -> SavedPlace {
        let (project, screen) = match &self.place {
            Place::Projects => (None, None),
            Place::Home(screen) => (None, Some(screen.slug())),
            Place::Menu(project) => (Some(project), None),
            Place::Console(project, entry) => (Some(project), Some(entry.slug())),
        };
        SavedPlace {
            project: project.cloned(),
            screen: screen.map(str::to_string),
        }
    }

    /// Where the app opens: the place written down last. `projects` are the projects there are now
    /// and `menu` is the menu of [`SavedPlace::project`]. A project that is gone opens Projects,
    /// and a console that is not listed or cannot be opened any more opens the menu.
    pub fn reopen(saved: &SavedPlace, projects: &[ProjectId], menu: &[MenuLine]) -> Self {
        let screen = saved.screen.as_deref();
        let Some(project) = &saved.project else {
            let home = screen.and_then(HomeScreen::from_slug);
            return home.map_or_else(Self::new, |screen| Self::new().open_home(screen).nav);
        };
        if !projects.contains(project) {
            return Self::new();
        }
        let on_menu = Self::new().open_project(project.clone()).nav;
        match screen.and_then(MenuEntry::from_slug) {
            None | Some(MenuEntry::BackToProjects) => on_menu,
            Some(console) => on_menu.open_entry(console, menu).nav,
        }
    }

    fn enter(place: Place) -> Stepped {
        Stepped {
            nav: Self { place },
            focus: None,
        }
    }

    fn stay(self) -> Stepped {
        Stepped {
            nav: self,
            focus: None,
        }
    }
}

/// Whether `entry` is listed in `menu` and can be opened.
fn opens(entry: MenuEntry, menu: &[MenuLine]) -> bool {
    menu.iter()
        .any(|line| line.entry == entry && line.closed_because.is_none())
}

/// The place as it is written down. Places are named by their slugs, and one this version does not
/// know is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedPlace {
    project: Option<ProjectId>,
    /// The slug of the console, or of the screen of the home when there is no project.
    screen: Option<String>,
}

impl SavedPlace {
    /// What Exit writes down: nothing, so the next start is on Projects.
    pub fn after_exit() -> Self {
        Self::default()
    }

    /// The project the person was in.
    pub fn project(&self) -> Option<&ProjectId> {
        self.project.as_ref()
    }
}

#[cfg(test)]
mod tests;
