//! The levels above a console: up, the breadcrumb, the focus to come back to and the restart.

use super::*;
use crate::console_nav::{
    FocusTarget, InspectionNav, InspectionOverlay, InspectionScreen, Layer, TextFocus,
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
    menu_of_harbor()
        .open_entry(entry, &menu(&Feature::ALL, 2))
        .nav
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
        readiness: Some(ProjectReadiness::Ready),
        has_inspection: Some(false),
        repo_step: RepoStep::RepositoryWorkspace,
    })
}

// ── Opening ──────────────────────────────────────────────────────────────────────────────

#[test]
fn the_app_opens_on_projects_and_goes_down_one_level_at_a_time() {
    let start = AppNav::default();
    assert_eq!(start.place(), &Place::Projects);
    assert_eq!(start.level(), Level::Projects);
    let on_menu = start.open_project(harbor());
    assert_eq!(on_menu.nav.place(), &Place::Menu(harbor()));
    assert_eq!(on_menu.focus, None);
    for entry in consoles() {
        let opened = on_menu
            .nav
            .clone()
            .open_entry(entry, &menu(&Feature::ALL, 2));
        assert_eq!(opened.nav.place(), &Place::Console(harbor(), entry));
        assert_eq!(opened.nav.level(), Level::Console);
        assert_eq!(opened.focus, None, "the console takes the focus");
    }
}

#[test]
fn an_entry_opens_from_another_console_and_never_outside_a_project() {
    let all = menu(&Feature::ALL, 2);
    let rules = console(MenuEntry::Inspection).open_entry(MenuEntry::Rules, &all);
    assert_eq!(rules.nav, console(MenuEntry::Rules));
    for outside in [AppNav::new(), AppNav::new().open_home(HomeScreen::Docs).nav] {
        for entry in MenuEntry::ALL {
            assert_eq!(outside.clone().open_entry(*entry, &all).nav, outside);
        }
    }
}

/// The palette and the run chip ask here too, so a closed entry is refused in this one place.
#[test]
fn a_closed_or_switched_off_entry_never_opens() {
    let without_parts = menu(&[], 2);
    let without_repositories = menu(&Feature::ALL, 0);
    for (entry, menu) in [
        (MenuEntry::GovernedDevelopment, &without_parts),
        (MenuEntry::DesignCanvas, &without_parts),
        (MenuEntry::Rules, &without_repositories),
        (MenuEntry::DesignCanvas, &without_repositories),
    ] {
        for from in [menu_of_harbor(), console(MenuEntry::Settings)] {
            let refused = from.clone().open_entry(entry, menu);
            assert_eq!((refused.nav, refused.focus), (from, None), "{entry:?}");
        }
    }
}

#[test]
fn back_to_projects_is_a_way_up_and_never_a_console() {
    for nav in [menu_of_harbor(), console(MenuEntry::Rules)] {
        let up = nav.open_entry(MenuEntry::BackToProjects, &menu(&[], 0));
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
    for nav in every_place() {
        for (open, step) in [
            (vec![Layer::Prompt, Layer::Palette], Layer::Palette),
            (vec![Layer::Walkthrough, Layer::Window], Layer::Window),
            (vec![Layer::Walkthrough], Layer::Walkthrough),
        ] {
            let mut layers = Layers {
                open,
                ..Layers::default()
            };
            assert_eq!(nav.esc_step(&layers), EscStep::Close(step), "{nav:?}");
            layers.text = TextFocus::KeepsEsc;
            assert_eq!(nav.esc_step(&layers), EscStep::Ignore, "{nav:?}");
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
        open: vec![Layer::Overlay, Layer::Overlay, Layer::Prompt],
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
            EscStep::Close(Layer::Prompt) => {
                layers.open.pop();
            }
            EscStep::CloseOverlay => {
                layers.open.pop();
                inside = inside.back().nav;
            }
            EscStep::Back => inside = inside.back().nav,
            EscStep::UpToMenu | EscStep::UpToProjects => app = app.up().nav,
            EscStep::Ignore => {}
            other => panic!("nothing else is open: {other:?}"),
        }
        steps.push(step);
    }
    assert_eq!(
        steps,
        [
            EscStep::Close(Layer::Prompt),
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

/// The breadcrumb as text, with where its parts lead to.
fn crumbs(nav: &AppNav, below: Option<&str>) -> (String, Vec<Option<CrumbPress>>) {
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
        Some(CrumbPress::UpTo(Level::Projects)),
        Some(CrumbPress::UpTo(Level::Menu)),
        Some(CrumbPress::MainScreen),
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

/// A press on every part of every breadcrumb, the way the adapter performs it: the place that
/// opens has the pressed part as the last one of its own breadcrumb.
#[test]
fn every_part_of_every_breadcrumb_goes_to_the_place_it_names() {
    let row = || Some(FocusTarget::new("row"));
    let below = |inside: &InspectionNav| (!inside.on_main()).then(|| inside.screen().title());
    let mut pressed = 0;
    for app in every_place() {
        let in_inspection = matches!(app.place(), Place::Console(_, MenuEntry::Inspection));
        let screens = if in_inspection {
            InspectionScreen::ALL
        } else {
            &[InspectionScreen::Inspection]
        };
        for screen in screens {
            let inside = InspectionNav::new().open_screen(*screen, row()).nav;
            let crumbs = app.breadcrumb(NAME, below(&inside));
            for (at, crumb) in crumbs.iter().enumerate() {
                let Some(press) = crumb.leads_to else {
                    assert_eq!(at, crumbs.len() - 1, "only the last part leads nowhere");
                    continue;
                };
                let (mut app, mut inside) = (app.clone(), inside.clone());
                match press {
                    CrumbPress::UpTo(level) => {
                        let up = app.up_to(level);
                        assert!(up.focus.is_some(), "{crumb:?}: focus on the way back down");
                        app = up.nav;
                    }
                    CrumbPress::MainScreen => {
                        let main = inside.open_screen(InspectionScreen::Inspection, None);
                        assert_eq!(main.focus, row(), "{crumb:?}: focus on what was left");
                        inside = main.nav;
                    }
                }
                let now = match app.level() {
                    Level::Console => app.breadcrumb(NAME, below(&inside)),
                    Level::Projects | Level::Menu => app.breadcrumb(NAME, None),
                };
                assert_eq!(now.len(), at + 1, "{crumb:?} from {crumbs:?}");
                assert_eq!(now[at].text, crumb.text);
                pressed += 1;
            }
        }
    }
    // Menu 1, the home 2, seven consoles 14 and three steps below the Inspection 9.
    assert_eq!(pressed, 26);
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

/// The app reads the folders after it opens, so a restart must not wait for them or give up.
#[test]
fn after_a_crash_the_place_opens_before_the_folders_are_checked() {
    let unknown = lines(&MenuFacts {
        parts_on: &[],
        repos: 2,
        readiness: None,
        has_inspection: Some(false),
        repo_step: RepoStep::RepositoryWorkspace,
    });
    let nav = console(MenuEntry::Inspection);
    assert_eq!(restart(&nav.saved(), &[harbor()], &unknown), nav);
}

/// A run that waits at its limit must be found again, also when a folder was moved meanwhile.
#[test]
fn after_a_crash_the_inspection_opens_although_a_folder_is_not_linked() {
    let menu = |has_inspection, readiness| {
        lines(&MenuFacts {
            parts_on: &[],
            repos: 3,
            readiness: Some(readiness),
            has_inspection,
            repo_step: RepoStep::RepositoryWorkspace,
        })
    };
    let nav = console(MenuEntry::Inspection);
    for readiness in [ProjectReadiness::Partial, ProjectReadiness::Unlinked] {
        for has_inspection in [Some(true), None] {
            let menu = menu(has_inspection, readiness);
            assert_eq!(restart(&nav.saved(), &[harbor()], &menu), nav);
            // The run chip and the palette ask here.
            let opened = menu_of_harbor().open_entry(MenuEntry::Inspection, &menu);
            assert_eq!(opened.nav, nav);
        }
        let menu = menu(Some(false), readiness);
        assert_eq!(restart(&nav.saved(), &[harbor()], &menu), menu_of_harbor());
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
