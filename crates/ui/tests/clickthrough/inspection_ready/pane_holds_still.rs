//! #1550 (found by #1193, step A8): the detail pane's decision buttons must hold still when a
//! press takes the focus off the tree.
//!
//! In the Review tree the key hint under the list was two lines tall while the tree held the
//! focus and one line once it did not. Pressing a button on the pane takes the focus off the
//! tree, the page drew the shorter hint after a round trip to the server, and the sticky pane
//! slid up under the press: the release landed on a different button. A press is too quick to
//! catch that on a fast machine, so this click-through takes the focus off the tree as a press
//! does (the button gets the focus), waits for the hint to change and requires the hint to be as
//! tall as it was.
//!
//! It failed (39 pixels against 24 on a development machine, 54 against 24 in the pinned test
//! container) until the hint kept room for the tallest of its texts. Every other click-through
//! opens its row with [`Stack::open_site_detail`], which takes the focus off the tree first.
//! `key_hint_height.rs` holds the same for Escalations and Engine Check.

use super::triage::{decidable_rows, open_tree};
use crate::full_app::INSPECTION;
use crate::support::{Seed, Stack};

/// The key hint's height, as the page draws it now.
const HINT_HEIGHT: &str = "document.querySelector('.tree-keys').getBoundingClientRect().height";

#[test]
fn the_decision_buttons_stay_where_they_were_when_the_focus_leaves_the_tree() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_preflight();
    stack.start_and_finish();

    stack.click("#review-open", "Review");
    stack.wait_text(".triage-tab", "Tree");
    stack.wait_for(
        "the review to load",
        "!T.has('.review-shell', 'Loading the')",
    );
    stack.wait_for("the strip", "T.has('.review-strip', 'Undecided')");

    let (subgroup, rows) = decidable_rows(&stack);
    let row = rows
        .iter()
        .rev()
        .find(|r| r.state.is_none())
        .expect("a row nobody has decided");
    open_tree(&stack, &subgroup, rows.len());

    stack.open_site_detail_holding_the_tree_focus(&row.place);
    assert!(
        stack.js_bool("T.has('.tree-keys', 'Keys:')"),
        "the tree holds the focus, so its key hint reads the keys"
    );
    let armed = stack.js(HINT_HEIGHT).as_f64().expect("a height");

    // What a press on a pane button does first: the button gets the focus (the page does not
    // scroll for a press), so the tree loses it.
    stack.js(
        "document.getElementById('site-detail-decide-confirmed').focus({ preventScroll: true })",
    );
    stack.wait_for(
        "the tree's key hint to say the keys are off",
        "T.has('.tree-keys', 'Keys are off')",
    );
    let off = stack.js(HINT_HEIGHT).as_f64().expect("a height");
    assert_eq!(
        armed, off,
        "the key hint under the list was {armed} pixels tall with the keys armed and {off} once the \
         focus left the tree, so everything below it, the sticky pane included, moves by the \
         difference while a button on the pane is being pressed (#1550)"
    );
}
