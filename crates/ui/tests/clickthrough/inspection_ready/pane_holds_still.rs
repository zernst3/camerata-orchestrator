//! #1550 (found by #1193, step A8): the detail pane's decision buttons must hold still when a
//! press takes the focus off the tree.
//!
//! In the Review tree the key hint under the list is two lines tall while the tree holds the
//! focus and one line once it does not. Pressing a button on the pane takes the focus off the
//! tree, the page draws the shorter hint after a round trip to the server, and the sticky pane
//! slides up under the press: the release lands on a different button. A press is too quick to
//! catch that on a fast machine, so this click-through takes the focus off the tree as a press
//! does (the button gets the focus), waits for the hint to change and requires the hint to be as
//! tall as it was.
//!
//! It FAILS wherever the hint is taller armed than not (39 pixels against 24 on a development
//! machine, 54 against 24 in the pinned test container) until #1550 is fixed. Every other
//! click-through opens its row with [`Stack::open_site_detail`], which takes the focus off the
//! tree first, so this bug does not stop them.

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
