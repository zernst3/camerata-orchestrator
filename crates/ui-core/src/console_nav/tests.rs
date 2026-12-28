//! Transitions, focus return, the breadcrumb, the key legend and the slugs. The Esc ladder is in
//! `tests_esc.rs` and the menu cursor in `tests_menu.rs`.

use super::*;
use InspectionOverlay as Ov;
use InspectionScreen as Sc;

fn at(id: &str) -> Option<FocusTarget> {
    Some(FocusTarget::new(id))
}

fn sub_screens() -> impl Iterator<Item = Sc> {
    Sc::ALL.iter().copied().filter(|s| *s != Sc::MAIN)
}

/// The console on `screen`, opened from the menu item `item-<slug>`.
fn on_screen(screen: Sc) -> InspectionNav {
    let item = format!("item-{}", screen.slug());
    InspectionNav::new()
        .open_screen(screen, Some(FocusTarget::new(item)))
        .nav
}

// ── Opening and Back ─────────────────────────────────────────────────────────────────────

#[test]
fn a_console_opens_on_its_main_screen_with_nothing_over_it() {
    let nav = InspectionNav::new();
    assert_eq!(nav.screen(), Sc::Inspection);
    assert_eq!(nav.overlay(), None);
    assert!(nav.on_main());
    assert_eq!(InspectionNav::default(), nav);
}

#[test]
fn opening_each_sub_screen_shows_it_and_leaves_focus_to_it() {
    for screen in sub_screens() {
        let moved = InspectionNav::new().open_screen(screen, at("item"));
        assert_eq!(moved.nav.screen(), screen);
        assert!(!moved.nav.on_main());
        assert_eq!(moved.nav.overlay(), None);
        assert_eq!(moved.focus, None, "{screen:?}: the new screen takes focus");
    }
}

#[test]
fn back_from_every_sub_screen_returns_to_the_main_screen_and_the_item_left_from() {
    for screen in sub_screens() {
        let moved = on_screen(screen).back();
        assert_eq!(moved.nav, InspectionNav::new(), "{screen:?}");
        assert_eq!(
            moved.focus,
            Some(FocusTarget::new(format!("item-{}", screen.slug()))),
            "{screen:?}: focus returns to the menu item"
        );
    }
}

#[test]
fn back_from_an_earlier_inspection_returns_to_its_row() {
    let moved = InspectionNav::new()
        .open_screen(Sc::EarlierInspection, at("row-2026-12-18"))
        .nav
        .back();
    assert_eq!(moved.nav, InspectionNav::new());
    assert_eq!(moved.focus, at("row-2026-12-18"));
}

#[test]
fn back_from_a_second_earlier_inspection_returns_to_the_row_of_the_second() {
    let row = |id: &str| FocusTarget::new(id);
    let first = InspectionNav::new()
        .open_screen(Sc::EarlierInspection, Some(row("row-first")))
        .nav;
    for from in [
        first.clone(),
        first.open_overlay(Ov::Status, at("slot-status")).nav,
    ] {
        let second = from.show_another(row("row-second"));
        assert_eq!(second.nav.screen(), Sc::EarlierInspection);
        assert_eq!(second.nav.overlay(), None);
        assert_eq!(second.focus, None, "the new item takes the focus");
        let back = second.nav.back();
        assert_eq!(back.nav, InspectionNav::new());
        assert_eq!(back.focus, Some(row("row-second")));
    }
    let main = InspectionNav::new().show_another(row("row-second"));
    assert_eq!((main.nav, main.focus), (InspectionNav::new(), None));
}

#[test]
fn back_on_the_main_screen_does_nothing() {
    let moved = InspectionNav::new().back();
    assert_eq!(moved.nav, InspectionNav::new());
    assert_eq!(moved.focus, None);
}

#[test]
fn a_sub_screen_opened_with_no_focus_returns_with_no_focus() {
    let moved = InspectionNav::new()
        .open_screen(Sc::Schedule, None)
        .nav
        .back();
    assert!(moved.nav.on_main());
    assert_eq!(moved.focus, None);
}

#[test]
fn opening_the_screen_showing_changes_nothing() {
    for screen in Sc::ALL.iter().copied() {
        let nav = on_screen(screen);
        let moved = nav.clone().open_screen(screen, at("elsewhere"));
        assert_eq!(moved.nav, nav, "{screen:?}");
        assert_eq!(moved.focus, None);
    }
}

#[test]
fn opening_the_main_screen_from_a_sub_screen_is_back() {
    for screen in sub_screens() {
        let by_open = on_screen(screen).open_screen(Sc::MAIN, at("palette"));
        assert_eq!(by_open, on_screen(screen).back(), "{screen:?}");
    }
}

#[test]
fn moving_between_sub_screens_keeps_the_place_left_on_the_main_screen() {
    let moved = on_screen(Sc::EarlierInspection)
        .open_screen(Sc::Schedule, at("palette-row"))
        .nav
        .back();
    assert!(moved.nav.on_main());
    assert_eq!(moved.focus, at("item-earlier-inspection"));
}

// ── Overlays ─────────────────────────────────────────────────────────────────────────────

#[test]
fn every_overlay_opens_over_every_screen_and_keeps_the_screen() {
    for screen in Sc::ALL.iter().copied() {
        for overlay in Ov::ALL.iter().copied() {
            let moved = on_screen(screen).open_overlay(overlay, at("tile"));
            assert_eq!(moved.nav.screen(), screen);
            assert_eq!(moved.nav.overlay(), Some(overlay));
            assert_eq!(moved.focus, None, "the overlay takes focus");
        }
    }
}

#[test]
fn back_from_every_overlay_on_every_screen_closes_only_the_overlay() {
    for screen in Sc::ALL.iter().copied() {
        for overlay in Ov::ALL.iter().copied() {
            let under = on_screen(screen);
            let open = under.clone().open_overlay(overlay, at("tile")).nav;
            let by_back = open.clone().back();
            assert_eq!(by_back.nav, under, "{screen:?} {overlay:?}");
            assert_eq!(by_back.focus, at("tile"), "focus returns to the tile");
            assert_eq!(open.close_overlay(), by_back, "close is the same as Back");
        }
    }
}

#[test]
fn closing_with_no_overlay_open_changes_nothing() {
    for screen in Sc::ALL.iter().copied() {
        let nav = on_screen(screen);
        let moved = nav.clone().close_overlay();
        assert_eq!(moved.nav, nav);
        assert_eq!(moved.focus, None);
    }
}

#[test]
fn an_overlay_from_an_overlay_returns_to_the_first() {
    let first = InspectionNav::new()
        .open_overlay(Ov::ClientPackage, at("slot-export"))
        .nav;
    let second = first
        .clone()
        .open_overlay(Ov::InspectionSettings, at("change-client-name"));
    assert_eq!(second.nav.overlay(), Some(Ov::InspectionSettings));
    let back = second.nav.back();
    assert_eq!(back.nav, first);
    assert_eq!(back.focus, at("change-client-name"));
    let closed = back.nav.back();
    assert_eq!(closed.nav, InspectionNav::new());
    assert_eq!(closed.focus, at("slot-export"));
}

#[test]
fn opening_an_overlay_that_is_open_below_goes_back_to_it() {
    let first = InspectionNav::new()
        .open_overlay(Ov::ClientPackage, at("slot-export"))
        .nav;
    for again in [
        first.clone(),
        first
            .clone()
            .open_overlay(Ov::InspectionSettings, at("change"))
            .nav,
    ] {
        let moved = again.open_overlay(Ov::ClientPackage, at("inside"));
        assert_eq!(moved.nav, first, "two overlays never lead to each other");
        assert_eq!(moved.nav.back().focus, at("slot-export"));
    }
}

#[test]
fn leaving_the_main_screen_from_the_second_overlay_returns_to_what_opened_the_first() {
    let back = InspectionNav::new()
        .open_overlay(Ov::ClientPackage, at("slot-export"))
        .nav
        .open_overlay(Ov::InspectionSettings, at("change"))
        .nav
        .open_screen(Sc::Schedule, at("palette"))
        .nav
        .back();
    assert_eq!(back.nav, InspectionNav::new());
    assert_eq!(back.focus, at("slot-export"));
}

#[test]
fn opening_a_screen_closes_the_overlay() {
    let moved = on_screen(Sc::EarlierInspection)
        .open_overlay(Ov::InspectionSettings, at("change"))
        .nav
        .open_screen(Sc::Schedule, at("in-overlay"));
    assert_eq!(moved.nav.screen(), Sc::Schedule);
    assert_eq!(moved.nav.overlay(), None);
    let back = moved.nav.back();
    assert!(back.nav.on_main());
    assert_eq!(back.focus, at("item-earlier-inspection"));
}

#[test]
fn leaving_the_main_screen_from_an_overlay_returns_to_the_tile_under_it() {
    let moved = InspectionNav::new()
        .open_overlay(Ov::ClientPackage, at("slot-export"))
        .nav
        .open_screen(Sc::Schedule, at("inside-overlay"));
    assert_eq!(moved.nav.overlay(), None);
    let back = moved.nav.back();
    assert_eq!(back.nav, InspectionNav::new());
    assert_eq!(back.focus, at("slot-export"), "the overlay's field is gone");
}

#[test]
fn opening_the_screen_showing_from_an_overlay_closes_it_and_returns_to_its_tile() {
    let moved = on_screen(Sc::Schedule)
        .open_overlay(Ov::ClientPackage, at("tile"))
        .nav
        .open_screen(Sc::Schedule, at("inside"));
    assert_eq!(moved.nav, on_screen(Sc::Schedule));
    assert_eq!(moved.focus, at("tile"));
}

// ── Breadcrumb and legend ────────────────────────────────────────────────────────────────

#[test]
fn the_breadcrumb_is_the_main_screen_then_the_sub_screen() {
    assert_eq!(InspectionNav::new().breadcrumb(), vec![Sc::Inspection]);
    for screen in sub_screens() {
        assert_eq!(on_screen(screen).breadcrumb(), vec![Sc::Inspection, screen]);
        let with_overlay = on_screen(screen).open_overlay(Ov::ClientPackage, None).nav;
        assert_eq!(
            with_overlay.breadcrumb(),
            vec![Sc::Inspection, screen],
            "an overlay is not a level"
        );
    }
}

fn line(keys: &'static str, action: &'static str) -> LegendLine {
    LegendLine { keys, action }
}

#[test]
fn the_main_screen_legend_lists_the_menu_keys_and_esc() {
    assert_eq!(
        InspectionNav::new().key_legend(),
        vec![
            line("Up, Down", "Move"),
            line("Home, End", "First or last"),
            line("Enter", "Open"),
            line("Esc", "Back"),
        ]
    );
}

#[test]
fn a_sub_screen_legend_lists_esc_as_back() {
    for screen in sub_screens() {
        assert_eq!(on_screen(screen).key_legend(), vec![line("Esc", "Back")]);
    }
}

#[test]
fn an_overlay_legend_lists_esc_as_close_on_every_screen() {
    for screen in Sc::ALL.iter().copied() {
        let nav = on_screen(screen)
            .open_overlay(Ov::InspectionSettings, None)
            .nav;
        assert_eq!(nav.key_legend(), vec![line("Esc", "Close")], "{screen:?}");
    }
}

#[test]
fn legend_text_has_no_em_dash() {
    let navs = [
        InspectionNav::new(),
        on_screen(Sc::Schedule),
        InspectionNav::new()
            .open_overlay(Ov::ClientPackage, None)
            .nav,
    ];
    for nav in navs {
        for l in nav.key_legend() {
            assert!(!l.keys.contains('\u{2014}') && !l.action.contains('\u{2014}'));
        }
    }
}

// ── Slugs ────────────────────────────────────────────────────────────────────────────────

#[test]
fn inspection_slugs_are_the_ruled_ones() {
    let screens: Vec<_> = Sc::ALL.iter().map(|s| s.slug()).collect();
    assert_eq!(
        screens,
        [
            "inspection",
            "earlier-inspection",
            "schedule",
            "saved-inspections",
        ]
    );
    let overlays: Vec<_> = Ov::ALL.iter().map(|o| o.slug()).collect();
    assert_eq!(
        overlays,
        [
            "run-status",
            "run-cost",
            "start",
            "client-package",
            "inspection-settings",
            "notices",
        ]
    );
    assert_eq!(Sc::MAIN, Sc::Inspection);
}

#[test]
fn every_slug_is_unique_and_kebab_case() {
    for screen in Sc::ALL.iter().copied() {
        assert_eq!(Sc::from_slug(screen.slug()), Some(screen));
    }
    for overlay in Ov::ALL.iter().copied() {
        assert_eq!(Ov::from_slug(overlay.slug()), Some(overlay));
    }
    assert_eq!(check_slugs::<Sc, Ov>(), Ok(()));
}

#[test]
fn an_unknown_slug_is_no_place() {
    for slug in [
        "",
        "Inspection",
        "review_findings",
        "rules-and-models",
        "project-settings",
        "client-package",
        "choose-rules",
    ] {
        assert_eq!(Sc::from_slug(slug), None, "{slug:?}");
    }
    assert_eq!(Ov::from_slug("inspection"), None);
}

/// The names of the Inspection places in `docs/NAVIGATION_MAP.md` whose kind is one of `kinds`.
fn on_the_map(kinds: &[&str]) -> Vec<&'static str> {
    let map = include_str!("../../../../docs/NAVIGATION_MAP.md");
    let (_, rest) = map.split_once("\n#### Inspection\n").expect("the section");
    let (section, _) = rest.split_once("\n#### ").expect("a next section");
    section
        .lines()
        .filter_map(|line| {
            let mut cells = line.strip_prefix('|')?.split('|').map(str::trim);
            let (name, kind) = (cells.next()?, cells.next()?);
            kinds.contains(&kind).then_some(name)
        })
        .collect()
}

#[test]
fn the_places_match_the_map() {
    let screens: Vec<_> = Sc::ALL.iter().map(|s| s.title()).collect();
    let overlays: Vec<_> = Ov::ALL.iter().map(|o| o.title()).collect();
    assert_eq!(on_the_map(&["main screen", "sub-screen"]), screens);
    assert_eq!(on_the_map(&["overlay"]), overlays);
}

#[test]
fn every_title_is_set() {
    for screen in Sc::ALL.iter().copied() {
        assert!(!screen.title().is_empty());
    }
    for overlay in Ov::ALL.iter().copied() {
        assert!(!overlay.title().is_empty());
    }
}

#[test]
fn a_focus_target_keeps_its_id() {
    assert_eq!(FocusTarget::new("tile-models").as_str(), "tile-models");
}

/// A deliberately broken console, to prove [`check_slugs`] fails closed.
mod broken {
    use super::super::{NavPlace, NavScreen};

    macro_rules! place {
        ($name:ident, [$($variant:ident => $slug:expr),*], $all:expr) => {
            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            pub enum $name { $($variant),* }
            impl NavPlace for $name {
                const ALL: &'static [Self] = $all;
                fn slug(self) -> &'static str { match self { $(Self::$variant => $slug),* } }
                fn title(self) -> &'static str { "T" }
            }
        };
    }

    place!(Good, [A => "main", B => "sub-two"], &[Good::A, Good::B]);
    impl NavScreen for Good {
        const MAIN: Self = Good::A;
    }

    place!(Upper, [A => "main", B => "Sub"], &[Upper::A, Upper::B]);
    impl NavScreen for Upper {
        const MAIN: Self = Upper::A;
    }

    place!(Hyphens, [A => "main", B => "sub--two"], &[Hyphens::A, Hyphens::B]);
    impl NavScreen for Hyphens {
        const MAIN: Self = Hyphens::A;
    }

    place!(Twice, [A => "main", B => "main"], &[Twice::A, Twice::B]);
    impl NavScreen for Twice {
        const MAIN: Self = Twice::A;
    }

    place!(Unlisted, [A => "main", B => "sub"], &[Unlisted::B]);
    impl NavScreen for Unlisted {
        const MAIN: Self = Unlisted::A;
    }

    place!(OneOverlay, [X => "x"], &[OneOverlay::X]);
    place!(Clash, [X => "sub-two"], &[Clash::X]);
    place!(Digit, [X => "2-up"], &[Digit::X]);
    place!(Trailing, [X => "over-"], &[Trailing::X]);

    /// A slug that `from_slug` does not resolve back.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Lost {
        X,
    }
    impl NavPlace for Lost {
        const ALL: &'static [Self] = &[Lost::X];
        fn slug(self) -> &'static str {
            "lost"
        }
        fn title(self) -> &'static str {
            "Lost"
        }
        fn from_slug(_: &str) -> Option<Self> {
            None
        }
    }
}

#[test]
fn check_slugs_refuses_every_kind_of_broken_slug() {
    use broken::*;
    assert_eq!(check_slugs::<Good, OneOverlay>(), Ok(()));
    assert_eq!(
        check_slugs::<Upper, OneOverlay>(),
        Err(SlugProblem::NotKebabCase("Sub"))
    );
    assert_eq!(
        check_slugs::<Hyphens, OneOverlay>(),
        Err(SlugProblem::NotKebabCase("sub--two"))
    );
    assert_eq!(
        check_slugs::<Good, Digit>(),
        Err(SlugProblem::NotKebabCase("2-up"))
    );
    assert_eq!(
        check_slugs::<Good, Trailing>(),
        Err(SlugProblem::NotKebabCase("over-"))
    );
    assert_eq!(
        check_slugs::<Twice, OneOverlay>(),
        Err(SlugProblem::Duplicate("main"))
    );
    assert_eq!(
        check_slugs::<Good, Clash>(),
        Err(SlugProblem::Duplicate("sub-two"))
    );
    assert_eq!(
        check_slugs::<Unlisted, OneOverlay>(),
        Err(SlugProblem::MainNotListed)
    );
    assert_eq!(
        check_slugs::<Good, Lost>(),
        Err(SlugProblem::NoRoundTrip("lost"))
    );
}
