//! #1193: the press on a decision button waits for the page to have followed the cursor.
//!
//! The tree scrolls the focused row into view with `scrollIntoView`, sent after the render that
//! draws the site detail and run two animation frames later. On a slow machine (the pinned test
//! container) that scroll lands after the pane is drawn and moves the sticky pane under a pointer
//! already aimed at its buttons: the press guard then stops the press ("the page moved under it
//! after the last check") and the click-through fails on a layout shift it did not wait for.
//!
//! This test makes the app's follow-scroll slow on purpose (it runs 1.5 seconds late, as on a
//! machine many times slower) and opens a row with [`Stack::open_site_detail`]. The helper must not
//! return until that scroll has run, so the page is still when Confirmed is pressed.

use serde_json::Value;

use super::export_after_run::open_to;
use crate::support::{get_json, Seed, Stack};

/// How late the app's follow-scroll runs, in milliseconds.
const FOLLOW_DELAY_MS: u64 = 1500;

#[test]
fn a_decision_is_pressed_only_after_the_page_has_followed_the_cursor_to_its_row() {
    let stack = Stack::open(Seed::Clean);
    let tree = get_json(&format!("{}/review/tree", stack.api));
    let nodes: Vec<Value> = tree["nodes"].as_array().expect("nodes").clone();
    let node = nodes
        .iter()
        .find(|n| n["id"].as_str().is_some_and(|id| id.starts_with("sub:")))
        .and_then(|n| n["id"].as_str())
        .expect("a sub-group in the tree")
        .to_string();
    let page = get_json(&format!(
        "{}/review/sites?node={}&limit=500",
        stack.api,
        node.bytes()
            .map(|b| format!("%{b:02X}"))
            .collect::<String>()
    ));
    let row = page["rows"][0].clone();
    let place = format!("{}:{}", row["path"].as_str().unwrap(), row["line"]);
    open_to(&stack, &nodes, &node);
    stack.wait_for("the sub-group's sites", "T.count('.site-row') > 0");

    // The app's follow-scroll runs late: the probe counts it when it runs, not when it is asked.
    stack.install_follow_probe();
    stack.js(&format!(
        "(() => {{ const run = Element.prototype.scrollIntoView; \
         Element.prototype.scrollIntoView = function (...args) {{ \
           if (this.classList && this.classList.contains('focused')) {{ \
             const row = this; setTimeout(() => run.apply(row, args), {FOLLOW_DELAY_MS}); return; }} \
           return run.apply(this, args); }}; }})()"
    ));
    let before = stack.js("window.__followed").as_u64().unwrap();

    stack.open_site_detail(&place);
    assert_eq!(
        stack.js("window.__followed").as_u64().unwrap(),
        before + 1,
        "the helper returned before the page had followed the cursor to the row"
    );
    // The page is still: Confirmed is pressed and nothing is in its way.
    stack.click("#site-detail-decide-confirmed", "Confirmed");
    stack.assert_no_model_calls();
}
