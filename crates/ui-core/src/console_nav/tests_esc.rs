//! The Esc ladder, from every screen and overlay and with the open layers in every order.

use super::*;
use InspectionOverlay as Ov;
use InspectionScreen as Sc;

const KINDS: [Layer; 7] = [
    Layer::Overlay,
    Layer::CodeViewer,
    Layer::StackedView,
    Layer::Palette,
    Layer::Prompt,
    Layer::Window,
    Layer::Walkthrough,
];

fn at(id: &str) -> Option<FocusTarget> {
    Some(FocusTarget::new(id))
}

/// Every navigation state worth pressing Esc in: each screen, with no overlay and with each.
fn every_place() -> Vec<InspectionNav> {
    let mut out = Vec::new();
    for screen in Sc::ALL.iter().copied() {
        let on = InspectionNav::new().open_screen(screen, at("item")).nav;
        out.push(on.clone());
        for overlay in Ov::ALL.iter().copied() {
            out.push(on.clone().open_overlay(overlay, at("tile")).nav);
        }
    }
    out
}

/// Every order of up to three open layers, the same kind twice included.
fn every_order() -> Vec<Vec<Layer>> {
    let mut all = vec![vec![]];
    let mut longest = all.clone();
    for _ in 0..3 {
        longest = longest
            .iter()
            .flat_map(|open| KINDS.map(|kind| [open.as_slice(), &[kind]].concat()))
            .collect();
        all.extend(longest.clone());
    }
    all
}

fn opened(open: &[Layer]) -> Layers {
    Layers {
        open: open.to_vec(),
        ..Layers::default()
    }
}

/// What Esc does with nothing open over the screen of `nav`.
fn leaves(nav: &InspectionNav) -> EscStep {
    if nav.on_main() {
        EscStep::UpToMenu
    } else {
        EscStep::Back
    }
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

#[test]
fn esc_with_nothing_open_leaves_the_screen_and_on_the_main_one_goes_up_to_the_menu() {
    for screen in Sc::ALL.iter().copied() {
        let nav = InspectionNav::new().open_screen(screen, None).nav;
        let step = if screen == Sc::MAIN {
            EscStep::UpToMenu
        } else {
            EscStep::Back
        };
        assert_eq!(nav.esc_step(&Layers::default()), step, "{screen:?}");
    }
}

#[test]
fn esc_closes_an_overlay_on_every_screen_before_leaving_it() {
    for nav in every_place().into_iter().filter(|n| n.overlay().is_some()) {
        // Also when the adapter does not name it among the open layers.
        for layers in [opened(&[Layer::Overlay]), Layers::default()] {
            assert_eq!(nav.esc_step(&layers), EscStep::CloseOverlay, "{nav:?}");
        }
    }
}

/// The rule, over every place and every order: the layer opened last closes, an overlay by its
/// own step. The only exception is the walkthrough over an overlay (ruling Q8).
#[test]
fn esc_closes_the_layer_opened_last_from_every_place() {
    for nav in every_place() {
        for open in every_order() {
            // An overlay in the list counts only while the navigation has one.
            let mut known = open.clone();
            known.retain(|l| *l != Layer::Overlay || nav.overlay().is_some());
            let expected = match known.last() {
                Some(Layer::Overlay) if known.contains(&Layer::Walkthrough) => {
                    EscStep::Close(Layer::Walkthrough)
                }
                Some(Layer::Overlay) => EscStep::CloseOverlay,
                Some(layer) => EscStep::Close(*layer),
                None if nav.overlay().is_some() => EscStep::CloseOverlay,
                None => leaves(&nav),
            };
            assert_eq!(nav.esc_step(&opened(&open)), expected, "{nav:?} {open:?}");
        }
    }
}

/// The cases a person meets, by name: what was typed is never closed from underneath.
#[test]
fn a_reason_closes_before_what_it_was_opened_in() {
    let nav = InspectionNav::new()
        .open_overlay(Ov::ClientPackage, at("slot-export"))
        .nav;
    for (open, step) in [
        (
            vec![Layer::CodeViewer, Layer::Prompt],
            EscStep::Close(Layer::Prompt),
        ),
        (
            vec![Layer::StackedView, Layer::Prompt],
            EscStep::Close(Layer::Prompt),
        ),
        (
            vec![Layer::StackedView, Layer::CodeViewer, Layer::Window],
            EscStep::Close(Layer::Window),
        ),
        // Opened over a half-typed reason, so it goes first and the reason stays.
        (vec![Layer::Prompt, Layer::Overlay], EscStep::CloseOverlay),
        (
            vec![Layer::Prompt, Layer::Palette],
            EscStep::Close(Layer::Palette),
        ),
    ] {
        assert_eq!(nav.esc_step(&opened(&open)), step, "{open:?}");
    }
}

/// Owner's decision of 2026-12-26, over every place and every order: a prompt that is not on the
/// screen changes nothing, wherever in the order it was opened.
#[test]
fn a_hidden_prompt_never_eats_an_esc_and_is_never_thrown_away() {
    for nav in every_place() {
        for open in every_order() {
            let expected = nav.esc_step(&opened(&open));
            for at in 0..=open.len() {
                let mut with_hidden = open[..at].to_vec();
                with_hidden.extend(Layer::prompt(false));
                with_hidden.extend(&open[at..]);
                let step = nav.esc_step(&opened(&with_hidden));
                assert_eq!(step, expected, "{nav:?} {with_hidden:?}");
            }
        }
    }
}

/// Half a reason is typed, then an overlay opens. With the table on the screen the prompt closes
/// after the overlay. With another view on, the next press leaves the page.
#[test]
fn a_prompt_under_an_overlay_closes_only_when_it_is_on_the_screen() {
    let steps = |on_screen| {
        let mut nav = InspectionNav::new()
            .open_overlay(Ov::ClientPackage, at("slot-export"))
            .nav;
        let mut layers = Layers::default();
        layers.open.extend(Layer::prompt(on_screen));
        layers.open.push(Layer::Overlay);
        let mut steps = Vec::new();
        while steps.last() != Some(&EscStep::UpToMenu) && steps.len() < 5 {
            let (next, step, _) = press(nav, &mut layers);
            nav = next;
            steps.push(step);
        }
        steps
    };
    assert_eq!(steps(false), [EscStep::CloseOverlay, EscStep::UpToMenu]);
    assert_eq!(
        steps(true),
        [
            EscStep::CloseOverlay,
            EscStep::Close(Layer::Prompt),
            EscStep::UpToMenu
        ]
    );
}

#[test]
fn esc_during_the_walkthrough_exits_it_on_every_place() {
    for nav in every_place() {
        for open in [
            vec![Layer::Walkthrough],
            vec![Layer::Overlay, Layer::Walkthrough],
            vec![Layer::Walkthrough, Layer::Overlay],
        ] {
            assert_eq!(
                nav.esc_step(&opened(&open)),
                EscStep::Close(Layer::Walkthrough),
                "{nav:?} {open:?}"
            );
        }
    }
}

#[test]
fn a_text_field_that_keeps_esc_keeps_it_everywhere() {
    for nav in every_place() {
        for open in every_order() {
            let mut layers = opened(&open);
            let elsewhere = nav.esc_step(&layers);
            layers.text = TextFocus::PassesEsc;
            assert_eq!(nav.esc_step(&layers), elsewhere, "{nav:?} {open:?}");
            layers.text = TextFocus::KeepsEsc;
            assert_eq!(nav.esc_step(&layers), EscStep::Ignore, "{nav:?} {open:?}");
        }
    }
}

#[test]
fn a_search_box_keeps_esc_only_while_there_is_text_to_clear() {
    let nav = InspectionNav::new();
    let press = |text: &str| {
        nav.esc_step(&Layers {
            text: TextFocus::search_box(text),
            ..Layers::default()
        })
    };
    assert_eq!(press("login"), EscStep::Ignore);
    assert_eq!(press(" "), EscStep::Ignore);
    assert_eq!(press(""), EscStep::UpToMenu);
}

/// Apply one step the way the adapter would: close the named layer, or move the navigation.
fn press(nav: InspectionNav, layers: &mut Layers) -> (InspectionNav, EscStep, Option<FocusTarget>) {
    let step = nav.esc_step(layers);
    let closes = match step {
        EscStep::Close(layer) => Some(layer),
        EscStep::CloseOverlay => Some(Layer::Overlay),
        // The console stays as it is: the level above takes over.
        EscStep::Back | EscStep::UpToMenu | EscStep::UpToProjects | EscStep::Ignore => None,
    };
    if let Some(at) = closes.and_then(|kind| layers.open.iter().rposition(|l| *l == kind)) {
        layers.open.remove(at);
    }
    if matches!(step, EscStep::CloseOverlay | EscStep::Back) {
        let moved = nav.back();
        return (moved.nav, step, moved.focus);
    }
    (nav, step, None)
}

#[test]
fn pressing_esc_repeatedly_closes_one_thing_per_press_the_last_one_first() {
    let mut nav = InspectionNav::new()
        .open_screen(Sc::EarlierInspection, at("row"))
        .nav
        .open_overlay(Ov::InspectionSettings, at("gear"))
        .nav;
    let mut layers = opened(&[
        Layer::StackedView,
        Layer::CodeViewer,
        Layer::Prompt,
        Layer::Overlay,
        Layer::Window,
        Layer::Window,
        Layer::Palette,
    ]);
    let mut steps = Vec::new();
    let mut focus = Vec::new();
    for _ in 0..9 {
        let (next, step, f) = press(nav, &mut layers);
        nav = next;
        steps.push(step);
        focus.extend(f);
    }
    assert_eq!(
        steps,
        [
            EscStep::Close(Layer::Palette),
            EscStep::Close(Layer::Window),
            EscStep::Close(Layer::Window),
            EscStep::CloseOverlay,
            EscStep::Close(Layer::Prompt),
            EscStep::Close(Layer::CodeViewer),
            EscStep::Close(Layer::StackedView),
            EscStep::Back,
            EscStep::UpToMenu,
        ]
    );
    assert_eq!(focus, [FocusTarget::new("gear"), FocusTarget::new("row")]);
    assert_eq!(nav, InspectionNav::new());
    assert_eq!(layers, Layers::default());
}
