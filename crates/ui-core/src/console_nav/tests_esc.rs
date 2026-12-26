//! The Esc ladder, from every screen and overlay and with every combination of open layers.

use super::*;
use InspectionOverlay as Ov;
use InspectionScreen as Sc;

/// Every navigation state worth pressing Esc in: each screen, with no overlay and with each.
fn every_place() -> Vec<InspectionNav> {
    let mut out = Vec::new();
    for screen in Sc::ALL.iter().copied() {
        let on = InspectionNav::new()
            .open_screen(screen, Some(FocusTarget::new("item")))
            .nav;
        out.push(on.clone());
        for overlay in Ov::ALL.iter().copied() {
            out.push(
                on.clone()
                    .open_overlay(overlay, Some(FocusTarget::new("tile")))
                    .nav,
            );
        }
    }
    out
}

/// Every combination of the five layers above the navigation, with focus outside a text field.
fn every_layer_set() -> Vec<Layers> {
    (0u8..32)
        .map(|bits| Layers {
            text: TextFocus::Elsewhere,
            code_viewer: bits & 1 != 0,
            stacked_view: bits & 2 != 0,
            palette: bits & 4 != 0,
            prompt: bits & 8 != 0,
            walkthrough: bits & 16 != 0,
        })
        .collect()
}

/// The ladder written out a second way, as the list of what is open innermost first: the first
/// entry is what Esc closes.
fn expected(nav: &InspectionNav, layers: &Layers) -> EscStep {
    let open = [
        (layers.code_viewer, EscStep::CloseCodeViewer),
        (layers.stacked_view, EscStep::CloseStackedView),
        (layers.palette, EscStep::ClosePalette),
        (layers.prompt, EscStep::ClosePrompt),
        (layers.walkthrough, EscStep::ExitWalkthrough),
        (nav.overlay().is_some(), EscStep::CloseOverlay),
        (!nav.on_main(), EscStep::Back),
    ];
    open.iter()
        .find(|(is_open, _)| *is_open)
        .map_or(EscStep::UpToMenu, |(_, step)| *step)
}

#[test]
fn the_places_cover_every_screen_bare_and_under_each_overlay() {
    let places = every_place();
    assert_eq!(places.len(), Sc::ALL.len() * (1 + Ov::ALL.len()));
    for screen in Sc::ALL.iter().copied() {
        assert!(places
            .iter()
            .any(|n| n.screen() == screen && n.overlay().is_none()));
        for overlay in Ov::ALL.iter().copied() {
            assert!(places
                .iter()
                .any(|n| n.screen() == screen && n.overlay() == Some(overlay)));
        }
    }
}

fn nothing_open() -> Layers {
    Layers::default()
}

#[test]
fn esc_on_every_sub_screen_with_nothing_open_goes_back() {
    for screen in Sc::ALL.iter().copied().filter(|s| *s != Sc::MAIN) {
        let nav = InspectionNav::new().open_screen(screen, None).nav;
        assert_eq!(nav.esc_step(&nothing_open()), EscStep::Back, "{screen:?}");
    }
}

#[test]
fn esc_on_the_main_screen_with_nothing_open_goes_up_to_the_menu() {
    assert_eq!(
        InspectionNav::new().esc_step(&nothing_open()),
        EscStep::UpToMenu
    );
}

#[test]
fn esc_closes_an_overlay_on_every_screen_before_going_back() {
    for nav in every_place().into_iter().filter(|n| n.overlay().is_some()) {
        assert_eq!(
            nav.esc_step(&nothing_open()),
            EscStep::CloseOverlay,
            "{nav:?}"
        );
    }
}

#[test]
fn esc_closes_the_innermost_open_layer_from_every_place() {
    for nav in every_place() {
        for layers in every_layer_set() {
            assert_eq!(
                nav.esc_step(&layers),
                expected(&nav, &layers),
                "{nav:?} {layers:?}"
            );
        }
    }
}

#[test]
fn esc_never_leaves_a_place_or_closes_the_overlay_while_a_layer_is_open() {
    for nav in every_place() {
        for layers in every_layer_set() {
            let any_layer = layers.code_viewer
                || layers.stacked_view
                || layers.palette
                || layers.prompt
                || layers.walkthrough;
            if any_layer {
                let step = nav.esc_step(&layers);
                assert_ne!(step, EscStep::Back, "{nav:?} {layers:?}");
                assert_ne!(step, EscStep::UpToMenu, "{nav:?} {layers:?}");
                assert_ne!(step, EscStep::CloseOverlay, "{nav:?} {layers:?}");
                assert_ne!(step, EscStep::Ignore, "{nav:?} {layers:?}");
            }
        }
    }
}

#[test]
fn the_ladder_refuses_to_go_back_while_each_layer_alone_is_open() {
    let nav = InspectionNav::new()
        .open_screen(Sc::EarlierInspection, None)
        .nav;
    let cases = [
        (
            Layers {
                prompt: true,
                ..Layers::default()
            },
            EscStep::ClosePrompt,
        ),
        (
            Layers {
                palette: true,
                ..Layers::default()
            },
            EscStep::ClosePalette,
        ),
        (
            Layers {
                code_viewer: true,
                ..Layers::default()
            },
            EscStep::CloseCodeViewer,
        ),
        (
            Layers {
                stacked_view: true,
                ..Layers::default()
            },
            EscStep::CloseStackedView,
        ),
        (
            Layers {
                walkthrough: true,
                ..Layers::default()
            },
            EscStep::ExitWalkthrough,
        ),
    ];
    for (layers, step) in cases {
        assert_eq!(nav.esc_step(&layers), step, "{layers:?}");
    }
}

#[test]
fn esc_during_the_walkthrough_exits_it_even_on_the_main_screen() {
    let layers = Layers {
        walkthrough: true,
        ..Layers::default()
    };
    assert_eq!(
        InspectionNav::new().esc_step(&layers),
        EscStep::ExitWalkthrough
    );
}

#[test]
fn a_text_field_that_keeps_esc_keeps_it_everywhere() {
    for nav in every_place() {
        for mut layers in every_layer_set() {
            layers.text = TextFocus::KeepsEsc;
            assert_eq!(nav.esc_step(&layers), EscStep::Ignore, "{nav:?} {layers:?}");
        }
    }
}

#[test]
fn a_text_field_that_uses_esc_lets_the_ladder_close_what_holds_it() {
    for nav in every_place() {
        for mut layers in every_layer_set() {
            let elsewhere = nav.esc_step(&layers);
            layers.text = TextFocus::PassesEsc;
            assert_eq!(nav.esc_step(&layers), elsewhere, "{nav:?} {layers:?}");
        }
    }
}

/// Apply one step the way the adapter would: close the named layer, or move the navigation.
fn press(nav: InspectionNav, layers: &mut Layers) -> (InspectionNav, EscStep, Option<FocusTarget>) {
    let step = nav.esc_step(layers);
    match step {
        EscStep::CloseCodeViewer => layers.code_viewer = false,
        EscStep::CloseStackedView => layers.stacked_view = false,
        EscStep::ClosePalette => layers.palette = false,
        EscStep::ClosePrompt => layers.prompt = false,
        EscStep::ExitWalkthrough => layers.walkthrough = false,
        EscStep::CloseOverlay | EscStep::Back => {
            let moved = nav.back();
            return (moved.nav, step, moved.focus);
        }
        // The console stays as it is: the level above takes over.
        EscStep::UpToMenu | EscStep::UpToProjects | EscStep::Ignore => {}
    }
    (nav, step, None)
}

#[test]
fn pressing_esc_repeatedly_closes_one_thing_per_press_innermost_first() {
    let mut nav = InspectionNav::new()
        .open_screen(Sc::EarlierInspection, Some(FocusTarget::new("row")))
        .nav
        .open_overlay(Ov::InspectionSettings, Some(FocusTarget::new("gear")))
        .nav;
    let mut layers = Layers {
        text: TextFocus::Elsewhere,
        code_viewer: true,
        stacked_view: true,
        palette: true,
        prompt: true,
        walkthrough: true,
    };
    let mut steps = Vec::new();
    let mut focus = Vec::new();
    for _ in 0..8 {
        let (next, step, f) = press(nav, &mut layers);
        nav = next;
        steps.push(step);
        focus.extend(f);
    }
    assert_eq!(
        steps,
        [
            EscStep::CloseCodeViewer,
            EscStep::CloseStackedView,
            EscStep::ClosePalette,
            EscStep::ClosePrompt,
            EscStep::ExitWalkthrough,
            EscStep::CloseOverlay,
            EscStep::Back,
            EscStep::UpToMenu,
        ]
    );
    assert_eq!(focus, [FocusTarget::new("gear"), FocusTarget::new("row")]);
    assert_eq!(nav, InspectionNav::new());
    assert_eq!(layers, Layers::default());
}
