//! What the layer renders. What happens in a page (frames, saved values, a web view without 3D) is
//! in `tests/clickthrough/bombe.rs`.

use super::*;

fn html(app: fn() -> Element) -> String {
    let mut dom = VirtualDom::new(app);
    dom.rebuild_in_place();
    dioxus_ssr::render(&dom)
}

fn layer(running: bool, shown: Shown) -> String {
    dioxus_ssr::render_element(rsx! {
        BombeLayer { running, shown, start: 3 }
    })
}

/// The class list of the layer and of the overlay.
fn runs(html: &str) -> (bool, bool) {
    (
        html.contains("bombe-bg-machine bombe-running"),
        html.contains("bombe-overlay bombe-overlay-running"),
    )
}

#[test]
fn the_layer_and_its_overlay_are_there_and_hidden_from_assistive_tools() {
    let html = html(|| rsx! { BombeBg {} });
    assert!(html.contains(r#"id="bg-bombe-machine""#), "{html}");
    assert!(html.contains("bombe-overlay"), "{html}");
    assert!(html.contains(r#"aria-hidden="true""#), "{html}");
}

#[test]
fn idle_carries_no_running_class() {
    assert_eq!(runs(&html(|| rsx! { BombeBg {} })), (false, false));
}

#[test]
fn a_preview_runs_the_machine_without_any_load() {
    fn app() -> Element {
        use_context_provider(|| Signal::new(0_usize) as LoadingCount);
        use_context_provider(|| BombeEnabled(Signal::new(true)));
        use_context_provider(|| BombePreview(Signal::new(true)));
        rsx! { BombeBg {} }
    }
    assert_eq!(runs(&html(app)), (true, true));
}

#[test]
fn a_load_runs_the_machine() {
    fn app() -> Element {
        use_context_provider(|| Signal::new(1_usize) as LoadingCount);
        rsx! { BombeBg {} }
    }
    assert_eq!(runs(&html(app)), (true, true));
}

/// Through the real guard, the one every AI call holds: a machine that kept running after the work
/// would say the app is still busy.
#[test]
fn the_machine_is_idle_again_once_the_loading_guard_dropped() {
    fn app() -> Element {
        crate::loading::provide_loading_context();
        drop(crate::loading::LoadingGuard::new());
        rsx! { BombeBg {} }
    }
    assert_eq!(runs(&html(app)), (false, false));
}

#[test]
fn off_stays_idle_through_loads_and_previews() {
    fn app() -> Element {
        use_context_provider(|| Signal::new(5_usize) as LoadingCount);
        use_context_provider(|| BombeEnabled(Signal::new(false)));
        use_context_provider(|| BombePreview(Signal::new(true)));
        rsx! { BombeBg {} }
    }
    let html = html(app);
    assert_eq!(runs(&html), (false, false));
    assert!(!html.contains("<canvas"), "{html}");
}

/// Otherwise a Bombe that was switched off would flash at every start.
#[test]
fn nothing_is_drawn_before_the_saved_switch_was_read() {
    let html = html(|| rsx! { BombeBg {} });
    assert!(html.contains(r#"data-shown="off""#), "{html}");
    assert!(!html.contains("<canvas"), "{html}");
}

#[test]
fn the_canvas_is_visible_only_with_a_whole_picture_on_it() {
    let waiting = layer(true, Shown::Waiting);
    assert!(waiting.contains(r#"id="bg-bombe-canvas-3""#), "{waiting}");
    assert!(!waiting.contains("bombe-canvas-drawn"), "{waiting}");
    let drawn = layer(true, Shown::Machine);
    assert!(drawn.contains("bombe-canvas-drawn"), "{drawn}");
    for none in [Shown::Off, Shown::Plain] {
        assert!(!layer(true, none).contains("<canvas"), "{none:?}");
    }
}

#[test]
fn a_report_of_the_scene_says_what_stays_on_screen() {
    assert_eq!(Shown::after("drawn"), Some(Shown::Machine));
    assert_eq!(Shown::after("hidden"), Some(Shown::Waiting));
    assert_eq!(Shown::after("plain"), Some(Shown::Plain));
    assert_eq!(Shown::after("anything else"), None);
}

#[test]
fn the_log_line_is_one_line_whatever_the_reason_holds() {
    let why = "the drawing broke down:\n  at scene.rs\n\n  index out of bounds";
    let line = log_line(Shown::Plain, why).unwrap();
    assert_eq!(line.lines().count(), 1);
    assert!(line.starts_with("[camerata-ui] no 3D drawing"), "{line}");
    assert!(line.ends_with("at scene.rs index out of bounds"), "{line}");
}

/// The canvas comes back, so that line must not say that the background stays plain.
#[test]
fn a_canvas_taken_away_for_now_has_a_log_line_of_its_own() {
    let line = log_line(Shown::Waiting, "").unwrap();
    assert_eq!(line.lines().count(), 1);
    assert!(line.contains("took the Bombe's canvas away"), "{line}");
    assert!(!line.contains("stays plain"), "{line}");
    assert_eq!(log_line(Shown::Machine, ""), None);
}

#[test]
fn settings_offers_the_drift_off_and_the_budget_at_its_defaults() {
    let html = html(|| rsx! { BombeSceneSettings {} });
    let drift = html
        .split("<button")
        .nth(1)
        .and_then(|b| b.split("</button>").next())
        .unwrap();
    assert!(
        drift.contains(r#"aria-pressed="false""#) && drift.ends_with("OFF"),
        "{drift}"
    );
    for control in ["bombe-max-fps", "bombe-effects-off"] {
        assert!(html.contains(control), "{control}: {html}");
    }
    for chosen in [r#"value="30" selected"#, r#"value="40" selected"#] {
        assert!(html.contains(chosen), "{chosen}: {html}");
    }
}

/// The layer never takes a click from the app, whatever it shows.
#[test]
fn the_layer_lies_behind_the_app_and_takes_no_clicks() {
    let css = crate::style::GLOBAL_CSS;
    for (rule, z) in [(".bombe-bg-machine {", 0), (".bombe-overlay {", 2)] {
        let body = css
            .split(&format!("\n{rule}"))
            .nth(1)
            .and_then(|rest| rest.split('}').next())
            .unwrap();
        for part in ["position: fixed;", "inset: 0;", "pointer-events: none;"] {
            assert!(body.contains(part), "{rule} lacks {part}");
        }
        assert!(body.contains(&format!("z-index: {z};")), "{rule}");
    }
    assert!(css.contains(".app-root {\n  position: relative;\n  z-index: 10;"));
}

/// One machine (#1176, ruling 1): no rule of the CSS drawing is left.
#[test]
fn nothing_of_the_old_drawing_is_left() {
    for old in [
        "bombe-cabinet",
        "rotor-",
        "bombe-gauge",
        "led-flicker",
        "bombe-cable",
    ] {
        assert!(!crate::style::GLOBAL_CSS.contains(old), "{old}");
    }
}
