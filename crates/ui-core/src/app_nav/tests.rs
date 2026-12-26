//! The levels above a console: up, the breadcrumb, the focus to come back to and the restart.

use super::*;
use crate::console_nav::{
    FocusTarget, InspectionNav, InspectionOverlay, InspectionScreen, TextFocus,
};
use crate::project_menu::{lines, MenuFacts, RepoStep};
use crate::readiness::ProjectReadiness;
use camerata_api_types::features::Feature;

const NAME: &str = "Harbor Portal";

fn harbor() -> ProjectId {
    ProjectId::new("p-harbor")
}

fn menu_of_harbor() -> AppNav {
    AppNav::new().open_project(harbor()).nav
}

fn console(entry: MenuEntry) -> AppNav {
    menu_of_harbor().open_entry(entry).nav
}

/// Every entry that opens a console.
fn consoles() -> impl Iterator<Item = MenuEntry> {
    MenuEntry::ALL
        .iter()
        .copied()
        .filter(|entry| *entry != MenuEntry::BackToProjects)
}

/// Every place there is.
fn every_place() -> Vec<AppNav> {
    let mut places = vec![AppNav::new(), menu_of_harbor()];
    places.extend(
        HomeScreen::ALL
            .iter()
            .map(|screen| AppNav::new().open_home(*screen).nav),
    );
    places.extend(consoles().map(console));
    places
}

/// The menu with everything switched on and `repos` linked repositories.
fn menu(parts_on: &[Feature], repos: usize) -> Vec<MenuLine> {
    lines(&MenuFacts {
        parts_on,
        repos,
        readiness: ProjectReadiness::Ready,
        repo_step: RepoStep::RepositoryWorkspace,
    })
}

// ── Opening ──────────────────────────────────────────────────────────────────────────────

#[test]
fn the_app_opens_on_projects_and_goes_down_one_level_at_a_time() {
    let start = AppNav::default();
    assert_eq!(start.place(), &Place::Projects);
    assert_eq!(start.level(), Level::Projects);
    let menu = start.open_project(harbor());
    assert_eq!(menu.nav.place(), &Place::Menu(harbor()));
    assert_eq!(menu.focus, None);
    for entry in consoles() {
        let opened = menu.nav.clone().open_entry(entry);
        assert_eq!(opened.nav.place(), &Place::Console(harbor(), entry));
        assert_eq!(opened.nav.level(), Level::Console);
        assert_eq!(opened.focus, None, "the console takes the focus");
    }
}

#[test]
fn an_entry_opens_from_another_console_and_never_outside_a_project() {
    let rules = console(MenuEntry::Inspection).open_entry(MenuEntry::Rules);
    assert_eq!(rules.nav, console(MenuEntry::Rules));
    for outside in [AppNav::new(), AppNav::new().open_home(HomeScreen::Docs).nav] {
        for entry in MenuEntry::ALL {
            assert_eq!(outside.clone().open_entry(*entry).nav, outside);
        }
    }
}

#[test]
fn back_to_projects_is_a_way_up_and_never_a_console() {
    for nav in [menu_of_harbor(), console(MenuEntry::Rules)] {
        let up = nav.open_entry(MenuEntry::BackToProjects);
        assert_eq!(up.nav, AppNav::new());
        assert_eq!(up.focus, Some(Landing::ProjectCard(harbor())));
    }
}

// ── Up, by Esc and by Back ───────────────────────────────────────────────────────────────

#[test]
fn coming_back_focuses_the_entry_that_opened_it() {
    for entry in consoles() {
        let up = console(entry).up();
        assert_eq!(up.nav, menu_of_harbor());
        assert_eq!(up.focus, Some(Landing::MenuEntry(entry)));
    }
    let projects = menu_of_harbor().up();
    assert_eq!(projects.nav, AppNav::new());
    assert_eq!(projects.focus, Some(Landing::ProjectCard(harbor())));
    for screen in HomeScreen::ALL {
        let up = AppNav::new().open_home(*screen).nav.up();
        assert_eq!(up.nav, AppNav::new());
        assert_eq!(up.focus, Some(Landing::Home(*screen)));
    }
}

#[test]
fn esc_on_projects_does_nothing() {
    let projects = AppNav::new();
    assert_eq!(projects.esc_step(&Layers::default()), EscStep::Ignore);
    let up = projects.clone().up();
    assert_eq!(up.nav, projects);
    assert_eq!(up.focus, None);
}

#[test]
fn esc_goes_up_from_every_place_below_projects() {
    for nav in every_place() {
        let step = match nav.place() {
            Place::Projects => EscStep::Ignore,
            Place::Home(_) | Place::Menu(_) => EscStep::UpToProjects,
            Place::Console(..) => EscStep::UpToMenu,
        };
        assert_eq!(nav.esc_step(&Layers::default()), step, "{nav:?}");
    }
}

#[test]
fn esc_closes_what_is_open_before_it_leaves_any_place() {
    let none = Layers::default;
    for nav in every_place() {
        for (layers, step) in [
            (
                Layers {
                    palette: true,
                    prompt: true,
                    ..none()
                },
                EscStep::ClosePalette,
            ),
            (
                Layers {
                    prompt: true,
                    walkthrough: true,
                    ..none()
                },
                EscStep::ClosePrompt,
            ),
            (
                Layers {
                    walkthrough: true,
                    ..none()
                },
                EscStep::ExitWalkthrough,
            ),
            (
                Layers {
                    text: TextFocus::KeepsEsc,
                    ..none()
                },
                EscStep::Ignore,
            ),
        ] {
            assert_eq!(nav.esc_step(&layers), step, "{nav:?} {layers:?}");
        }
    }
}

/// The whole way out, from a prompt over the settings of an earlier inspection.
#[test]
fn esc_goes_up_one_level_at_a_time() {
    let from = |id: &str| Some(FocusTarget::new(id));
    let mut inside = InspectionNav::new()
        .open_screen(InspectionScreen::EarlierInspection, from("row"))
        .nav
        .open_overlay(InspectionOverlay::ClientPackage, from("slot-export"))
        .nav
        .open_overlay(InspectionOverlay::InspectionSettings, from("change"))
        .nav;
    let mut layers = Layers {
        prompt: true,
        ..Layers::default()
    };
    let mut app = console(MenuEntry::Inspection);
    let mut steps = Vec::new();
    for _ in 0..8 {
        let step = if app.level() == Level::Console {
            inside.esc_step(&layers)
        } else {
            app.esc_step(&layers)
        };
        match step {
            EscStep::ClosePrompt => layers.prompt = false,
            EscStep::CloseOverlay | EscStep::Back => inside = inside.back().nav,
            EscStep::UpToMenu | EscStep::UpToProjects => app = app.up().nav,
            EscStep::Ignore => {}
            other => panic!("nothing else is open: {other:?}"),
        }
        steps.push(step);
    }
    assert_eq!(
        steps,
        [
            EscStep::ClosePrompt,
            EscStep::CloseOverlay,
            EscStep::CloseOverlay,
            EscStep::Back,
            EscStep::UpToMenu,
            EscStep::UpToProjects,
            EscStep::Ignore,
            EscStep::Ignore,
        ]
    );
    assert_eq!(app, AppNav::new());
    assert_eq!(inside, InspectionNav::new());
}

// ── The breadcrumb ───────────────────────────────────────────────────────────────────────

/// The breadcrumb as text, with the levels its parts lead to.
fn crumbs(nav: &AppNav, below: Option<&str>) -> (String, Vec<Option<Level>>) {
    let crumbs = nav.breadcrumb(NAME, below);
    let texts: Vec<&str> = crumbs.iter().map(|c| c.text.as_str()).collect();
    (
        texts.join(" / "),
        crumbs.iter().map(|c| c.leads_to).collect(),
    )
}

#[test]
fn the_breadcrumb_has_every_level() {
    let (projects, menu, inside) = (
        Some(Level::Projects),
        Some(Level::Menu),
        Some(Level::Console),
    );
    let inspection = console(MenuEntry::Inspection);
    for (nav, below, text, leads_to) in [
        (AppNav::new(), None, "Projects", vec![None]),
        (
            AppNav::new().open_home(HomeScreen::Settings).nav,
            None,
            "Projects / Settings",
            vec![projects, None],
        ),
        (
            menu_of_harbor(),
            None,
            "Projects / Harbor Portal",
            vec![projects, None],
        ),
        (
            inspection.clone(),
            None,
            "Projects / Harbor Portal / Inspection",
            vec![projects, menu, None],
        ),
        (
            inspection,
            Some("18 Dec 2026, read only"),
            "Projects / Harbor Portal / Inspection / 18 Dec 2026, read only",
            vec![projects, menu, inside, None],
        ),
    ] {
        assert_eq!(crumbs(&nav, below), (text.to_string(), leads_to));
    }
}

#[test]
fn a_press_on_the_breadcrumb_goes_there_and_focuses_the_way_back_down() {
    let rules = || console(MenuEntry::Rules);
    let menu = rules().up_to(Level::Menu);
    assert_eq!(menu, rules().up());
    let projects = rules().up_to(Level::Projects);
    assert_eq!(projects.nav, AppNav::new());
    assert_eq!(projects.focus, Some(Landing::ProjectCard(harbor())));
    // Never down, and never away from the place showing.
    for nav in every_place() {
        for level in [Level::Projects, Level::Menu, Level::Console] {
            if level >= nav.level() {
                let stayed = nav.clone().up_to(level);
                assert_eq!((stayed.nav, stayed.focus), (nav.clone(), None));
            }
        }
    }
}

// ── After a crash and after Exit ─────────────────────────────────────────────────────────

/// Written to disk and read again, then opened with this menu.
fn restart(saved: &SavedPlace, projects: &[ProjectId], menu: &[MenuLine]) -> AppNav {
    let json = serde_json::to_string(saved).expect("writes");
    let read: SavedPlace = serde_json::from_str(&json).expect("reads");
    assert_eq!(&read, saved);
    AppNav::reopen(&read, projects, menu)
}

#[test]
fn after_a_crash_the_place_opens() {
    let menu = menu(&Feature::ALL, 2);
    for nav in every_place() {
        let saved = nav.saved();
        assert_eq!(restart(&saved, &[harbor()], &menu), nav);
    }
    assert_eq!(menu_of_harbor().saved().project(), Some(&harbor()));
}

#[test]
fn after_exit_projects_opens() {
    let menu = menu(&Feature::ALL, 2);
    let nav = restart(&SavedPlace::after_exit(), &[harbor()], &menu);
    assert_eq!(nav, AppNav::new());
}

#[test]
fn after_a_crash_a_place_that_is_gone_opens_the_nearest_one_above() {
    let on = menu(&Feature::ALL, 2);
    let saved = console(MenuEntry::DesignCanvas).saved();
    // The project was removed.
    let other = ProjectId::new("p-other");
    assert_eq!(restart(&saved, &[other], &on), AppNav::new());
    // The part was switched off, or the console cannot be opened without a repository.
    for menu in [menu(&[], 2), menu(&Feature::ALL, 0)] {
        assert_eq!(restart(&saved, &[harbor()], &menu), menu_of_harbor());
    }
}

#[test]
fn a_saved_place_this_version_does_not_know_never_stops_the_start() {
    let open = |json: &str| {
        let saved: SavedPlace = serde_json::from_str(json).expect("reads");
        AppNav::reopen(&saved, &[harbor()], &menu(&Feature::ALL, 2))
    };
    assert_eq!(open("{}"), AppNav::new());
    assert_eq!(open(r#"{"screen":"no-such-place"}"#), AppNav::new());
    for screen in ["no-such-place", "back-to-projects"] {
        let json = format!(r#"{{"project":"p-harbor","screen":"{screen}","new":1}}"#);
        assert_eq!(open(&json), menu_of_harbor(), "{screen}");
    }
}

#[test]
fn every_screen_of_the_home_is_found_by_its_slug() {
    for screen in HomeScreen::ALL {
        assert_eq!(HomeScreen::from_slug(screen.slug()), Some(*screen));
    }
}
