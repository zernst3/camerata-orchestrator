//! A text edited beside the review table is shown at once, in the pane and in the table, and the
//! old one is back after Undo edit. The table keeps the rows it has read and reads a group again
//! only when its node changed. An edit moved none of the counts of the node, so the old text stayed
//! on the screen until the app was started again, as if the edit had been lost.

use super::one_table::{open, reach};
use super::review_queue_parity::{pick_order, wait_flat};
use super::support::js_str;

const FILE: &str = "src/orders/export.rs";
const PLACE: &str = "src/orders/export.rs:31";
const NEW: &str = "The export builds its query from the words of the request";

/// The headline as the pane and the table's row show it.
fn both_show(text: &str) -> String {
    let text = js_str(text);
    format!(
        "T.has('.site-detail', {text}) && T.all('.site-row').some(row => \
         row.textContent.includes({place}) && row.textContent.includes({text}))",
        place = js_str("export.rs:31"),
    )
}

#[test]
fn an_edited_headline_is_shown_at_once_and_so_is_its_undo() {
    let stack = open();
    reach(&stack);
    // Found by the search and not by opening its group: an open group was read again all along.
    pick_order(&stack, "flat");
    wait_flat(&stack);
    stack.type_into(".review-search", "", FILE);
    stack.click(".site-row .col-loc", PLACE);
    stack.wait_text(".site-detail .site-detail-where", PLACE);

    stack.click_in(".site-detail-line", "Headline", ".site-detail-edit");
    stack.type_into(".site-detail-form .site-detail-input", "", NEW);
    stack.type_into(".site-detail-form .queue-reason-input", "", "clearer words");
    stack.click(".site-detail-form .queue-prompt-commit", "");
    stack.wait_for(
        "the new headline in the pane and the table",
        &both_show(NEW),
    );
    stack.wait_text(".site-detail .mark-edited", "edited");

    stack.click(".site-detail-undo button", "Undo edit");
    let gone = format!(
        "!T.has('.site-detail', {0}) && !T.has('.site-row', {0})",
        js_str(NEW)
    );
    stack.wait_for("the headline from before the edit", &gone);
}
