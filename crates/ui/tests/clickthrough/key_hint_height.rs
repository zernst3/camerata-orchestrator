//! #1550: the key hint under a review lane keeps one height whether the lane's keys are armed or
//! off, so nothing under a pointer moves because a press took the focus away. The Review tree's
//! own case is `inspection_ready::pane_holds_still`; these are the Engine Check's card and the old
//! Escalations lane, which draw the same hint, at the two widths the visual gate draws and at narrower
//! windows, where the shorter hint of the Engine Check wraps too.

use headless_chrome::protocol::cdp::Emulation;

use super::support::{js_str, Seed, Stack};

/// The widths checked: the two of the visual gate, then narrower windows, where these shorter
/// hints wrap as the tree's does at the wide two. Escalations wraps at 600, Engine Check at 380.
const WIDTHS: [u32; 6] = [1440, 1000, 600, 420, 380, 340];

/// Draw the page in a window of `width` by `height` from now on, as a person who resizes the
/// app's window would see it (#1550). Returns once the page has that width.
fn resize(stack: &Stack, width: u32, height: u32) {
    stack
        .tab
        .call_method(Emulation::SetDeviceMetricsOverride {
            width,
            height,
            device_scale_factor: 1.0,
            mobile: false,
            scale: None,
            screen_width: None,
            screen_height: None,
            position_x: None,
            position_y: None,
            dont_set_visible_size: None,
            screen_orientation: None,
            viewport: None,
            display_feature: None,
            device_posture: None,
        })
        .expect("Chrome resizes the page");
    stack.wait_for(
        &format!("the page to be {width} wide"),
        &format!("window.innerWidth === {width}"),
    );
}

/// The hint's height as the page draws it now.
fn hint_height(stack: &Stack) -> f64 {
    stack
        .js("document.querySelector('.tree-keys').getBoundingClientRect().height")
        .as_f64()
        .expect("a height")
}

/// Focus the lane's region (which arms its keys), read the hint's height, take the focus away and
/// read it again, at every width. Returns the widths where the two differ.
fn widths_where_the_hint_moves(stack: &Stack, region: &str) -> Vec<(u32, f64, f64)> {
    let region = js_str(region);
    let mut moved = Vec::new();
    for width in WIDTHS {
        resize(stack, width, 1000);
        stack.js(&format!(
            "document.getElementById({region}).focus({{ preventScroll: true }})"
        ));
        stack.wait_for("the keys to be armed", "T.has('.tree-keys', 'Keys:')");
        let armed = hint_height(stack);
        stack.js(&format!("document.getElementById({region}).blur()"));
        stack.wait_for(
            "the hint to say the keys are off",
            "T.has('.tree-keys', 'Keys are off')",
        );
        let off = hint_height(stack);
        if armed != off {
            moved.push((width, armed, off));
        }
    }
    moved
}

#[test]
fn the_escalations_key_hint_keeps_its_height_when_the_focus_leaves_the_queue() {
    let stack = Stack::open(Seed::Base);
    stack.show_old_screens();
    stack.click(".triage-tab", "Escalations");
    stack.wait_for("the queue's rows", "T.count('.queue-row') > 0");
    assert_eq!(
        widths_where_the_hint_moves(&stack, "camerata-queue-region"),
        vec![],
        "(width, height armed, height off): the lane below the hint moves by the difference"
    );
    stack.assert_no_model_calls();
}

#[test]
fn the_engine_check_key_hint_keeps_its_height_when_the_focus_leaves_the_card() {
    let stack = Stack::open(Seed::Base);
    stack.engine_check(true);
    stack.wait_for("the first card", "T.count('.engine-card') === 1");
    assert_eq!(
        widths_where_the_hint_moves(&stack, "camerata-engine-region"),
        vec![],
        "(width, height armed, height off): the lane below the hint moves by the difference"
    );
    stack.assert_no_model_calls();
}
