//! The project menu's entries: the parts that are on, the order, the reasons and the way back.

use super::*;
use crate::console_nav::{MenuKey, MenuPress};

/// A project with two linked repositories and no inspection yet, after repositories moved to
/// Repository Workspace.
fn facts(parts_on: &[Feature]) -> MenuFacts<'_> {
    MenuFacts {
        parts_on,
        repos: 2,
        readiness: Some(ProjectReadiness::Ready),
        has_inspection: Some(false),
        repo_step: RepoStep::RepositoryWorkspace,
    }
}

fn titles(lines: &[MenuLine]) -> Vec<&'static str> {
    lines.iter().map(|line| line.entry.title()).collect()
}

/// The entries that do not open, each with its reason.
fn closed(facts: &MenuFacts) -> Vec<(&'static str, &'static str)> {
    lines(facts)
        .iter()
        .filter_map(|line| Some((line.entry.title(), line.closed_because?)))
        .collect()
}

const FOUR: [&str; 4] = [
    "Inspection",
    "Governed Development",
    "Rules",
    "Design Canvas",
];

#[test]
fn the_default_menu_has_five_consoles_and_back() {
    let menu = lines(&facts(&[]));
    assert_eq!(
        titles(&menu),
        [
            "Inspection",
            "Rules",
            "Repository Workspace",
            "Docs",
            "Settings",
            "Back to Projects",
        ]
    );
    assert_eq!(enabled(&menu), [true; 6]);
}

#[test]
fn a_switched_off_part_is_not_listed() {
    for (part, title) in [
        (Feature::GovernedDevelopment, "Governed Development"),
        (Feature::DesignCanvas, "Design Canvas"),
    ] {
        let others: Vec<Feature> = Feature::ALL.into_iter().filter(|f| *f != part).collect();
        assert!(!titles(&lines(&facts(&others))).contains(&title), "{title}");
        assert!(titles(&lines(&facts(&[part]))).contains(&title), "{title}");
    }
}

#[test]
fn with_every_part_on_the_order_is_the_one_of_the_menu_story() {
    assert_eq!(
        titles(&lines(&facts(&Feature::ALL))),
        [
            "Inspection",
            "Governed Development",
            "Rules",
            "Repository Workspace",
            "Design Canvas",
            "Docs",
            "Settings",
            "Back to Projects",
        ]
    );
}

#[test]
fn routines_is_never_listed() {
    for parts in [&[Feature::Routines][..], &Feature::ALL[..]] {
        let menu = lines(&facts(parts));
        assert!(!menu.is_empty());
        assert!(!titles(&menu).contains(&"Routines"));
    }
}

#[test]
fn a_project_without_a_repository_says_why() {
    let none = MenuFacts {
        repos: 0,
        ..facts(&Feature::ALL)
    };
    assert_eq!(
        closed(&none),
        FOUR.map(|title| (title, "Add a repository in Repository Workspace first."))
    );
    // Whatever the gate reads for a project with nothing in it, the reason is the same.
    let unlinked = MenuFacts {
        readiness: Some(ProjectReadiness::Unlinked),
        ..none
    };
    assert_eq!(closed(&unlinked), closed(&none));
}

#[test]
fn without_an_inspection_a_repository_that_is_not_linked_closes_only_the_inspection() {
    for (repos, readiness, why) in [
        (
            1,
            ProjectReadiness::Unlinked,
            "Link the repository in Repository Workspace first.",
        ),
        (
            3,
            ProjectReadiness::Unlinked,
            "Link the repositories in Repository Workspace first.",
        ),
        (
            1,
            ProjectReadiness::Partial,
            "Link the repository in Repository Workspace first.",
        ),
        (
            3,
            ProjectReadiness::Partial,
            "Link every repository in Repository Workspace first.",
        ),
    ] {
        let menu = MenuFacts {
            repos,
            readiness: Some(readiness),
            ..facts(&Feature::ALL)
        };
        // Rules, the units of work and the designs are read without the folder.
        assert_eq!(closed(&menu), [("Inspection", why)]);
    }
}

/// Owner's decision of 2026-12-26: results can be read and exported, and a run can be reached,
/// whatever is wrong with the folders.
#[test]
fn a_project_with_an_inspection_or_a_run_keeps_the_inspection_open() {
    for repos in [0, 1, 3] {
        for readiness in [
            None,
            Some(ProjectReadiness::Ready),
            Some(ProjectReadiness::Partial),
            Some(ProjectReadiness::Unlinked),
        ] {
            // Also while it is not known yet whether there is one.
            for has_inspection in [Some(true), None] {
                let menu = MenuFacts {
                    repos,
                    readiness,
                    has_inspection,
                    ..facts(&Feature::ALL)
                };
                let closed: Vec<_> = closed(&menu).into_iter().map(|(title, _)| title).collect();
                // Without any repository there is nothing to read in the other three.
                let expected = if repos == 0 { &FOUR[1..] } else { &[] };
                assert_eq!(closed, expected, "{menu:?}");
            }
        }
    }
}

#[test]
fn nothing_is_closed_while_the_folders_are_still_being_checked() {
    let unknown = MenuFacts {
        readiness: None,
        ..facts(&Feature::ALL)
    };
    assert_eq!(closed(&unknown), []);
    // That there is no repository is known without looking at any folder.
    let none = MenuFacts {
        repos: 0,
        ..unknown
    };
    assert_eq!(closed(&none).len(), FOUR.len());
}

/// #1253 leaves the entries open until #1180: today the Inspection is where the first repository
/// is added, so closing it would lock a new project.
#[test]
fn nothing_is_closed_while_the_inspection_adds_the_repositories() {
    for (repos, readiness) in [
        (0, ProjectReadiness::Ready),
        (0, ProjectReadiness::Unlinked),
        (2, ProjectReadiness::Partial),
    ] {
        let menu = MenuFacts {
            repos,
            readiness: Some(readiness),
            repo_step: RepoStep::Inspection,
            ..facts(&Feature::ALL)
        };
        assert_eq!(lines(&menu).len(), 8);
        assert_eq!(closed(&menu), []);
    }
}

#[test]
fn the_cursor_skips_a_closed_entry_and_never_opens_it() {
    let menu = lines(&MenuFacts {
        repos: 0,
        ..facts(&[])
    });
    let flags = enabled(&menu);
    let first = MenuCursor::first(&flags);
    let MenuPress::Open(at) = first.press(MenuKey::Enter, &flags) else {
        panic!("the first open entry opens");
    };
    assert_eq!(menu[at].entry, MenuEntry::RepositoryWorkspace);
    assert_eq!(first.press(MenuKey::Up, &flags), MenuPress::Move(first));
}

#[test]
fn coming_back_puts_the_cursor_on_the_entry_that_was_left() {
    let menu = lines(&facts(&[]));
    assert_eq!(menu.len(), 6);
    for (at, line) in menu.iter().enumerate() {
        assert_eq!(cursor_on(line.entry, &menu).index(), Some(at));
    }
}

#[test]
fn coming_back_from_an_entry_that_is_gone_lands_on_the_nearest_one() {
    let on = |entry, menu: &[MenuLine]| {
        let at = cursor_on(entry, menu).index().expect("an entry");
        menu[at].entry
    };
    // Switched off meanwhile: the entry that stands in its place.
    let menu = lines(&facts(&[]));
    assert_eq!(on(MenuEntry::GovernedDevelopment, &menu), MenuEntry::Rules);
    assert_eq!(on(MenuEntry::DesignCanvas, &menu), MenuEntry::Docs);
    // Closed meanwhile: the next one that opens.
    let none = lines(&MenuFacts {
        repos: 0,
        ..facts(&[])
    });
    assert_eq!(on(MenuEntry::Rules, &none), MenuEntry::RepositoryWorkspace);
}

#[test]
fn every_entry_has_a_slug_and_a_title_of_its_own() {
    for (at, entry) in MenuEntry::ALL.iter().enumerate() {
        assert_eq!(MenuEntry::from_slug(entry.slug()), Some(*entry));
        assert!(entry
            .slug()
            .chars()
            .all(|c| c.is_ascii_lowercase() || c == '-'));
        assert!(MenuEntry::ALL[at + 1..]
            .iter()
            .all(|other| other.title() != entry.title()));
    }
}
