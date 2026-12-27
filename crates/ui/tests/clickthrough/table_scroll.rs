//! Where the table is scrolled to when its rows change (#1624): another filter starts at the first
//! row and draws it at once, and a decision leaves the list where it was.
//!
//! The table was empty after a filter until somebody scrolled: it had drawn its first rows, and its
//! box was still far down.

use super::review_queue_parity::{pick_order, wait_flat};
use super::support::{js_str, Seed, Stack};

/// The table's own box, and the rows a person sees in it: `[place, how far under the head]`.
const BOX: &str =
    "document.querySelector('.review-table [id^=\"chorale-scroll-\"]:not([id$=\"-kb\"])')";
const SEEN: &str = "(() => { \
    const box = document.querySelector('.review-table [id^=\"chorale-scroll-\"]:not([id$=\"-kb\"])'); \
    const at = box.getBoundingClientRect(); \
    const top = at.top + box.querySelector('thead').getBoundingClientRect().height; \
    return T.all('.site-row').map(e => [e.closest('tr'), e]).filter(([tr]) => { \
      const r = tr.getBoundingClientRect(); \
      return r.top >= top - 2 && r.bottom <= at.top + box.clientHeight + 2; \
    }).map(([tr]) => tr.querySelector('.site-loc').dataset.site); })()";

fn open() -> Stack {
    let stack = Stack::open(Seed::Base);
    stack.set_window(1280, 900);
    pick_order(&stack, "flat");
    wait_flat(&stack);
    stack.wait_for(
        "a list longer than its box",
        &format!("{BOX}.scrollHeight > {BOX}.clientHeight + 200"),
    );
    stack
}

/// Scroll the box to its end, as the wheel does, and wait for the rows there.
fn to_the_end(stack: &Stack) {
    stack.js(&format!("{BOX}.scrollTop = {BOX}.scrollHeight"));
    stack.wait_for(
        "the last rows",
        &format!("{BOX}.scrollTop > 100 && {SEEN}.length > 0"),
    );
    stack.wait_frames(10);
}

#[test]
fn another_filter_starts_at_the_first_row_and_draws_it_at_once() {
    let stack = open();
    for (press, on) in [
        (
            "[data-tab='unresolved']",
            ".review-tab.active[data-tab='unresolved']",
        ),
        ("[data-tab='all']", ".review-tab.active[data-tab='all']"),
    ] {
        to_the_end(&stack);
        stack.click(press, "");
        stack.wait_for("the filter on", &format!("T.count({}) === 1", js_str(on)));
        // Nobody scrolls: the first row of the list stands at the top of the box.
        stack.wait_for_reporting(
            &format!("{press}: the first rows in the box"),
            &format!("{BOX}.scrollTop === 0 && {SEEN}.length > 3"),
            |s| s.js_string(&format!("{BOX}.scrollTop + ' ' + JSON.stringify({SEEN})")),
        );
        stack.wait_frames(20);
        assert_eq!(
            stack.js(&format!("{BOX}.scrollTop")),
            0,
            "{press}: and it stays there"
        );
        assert_eq!(
            stack.js_string(&format!("{SEEN}[0]")),
            stack.js_string("document.querySelector('.site-row .site-loc').dataset.site"),
            "{press}: the first row is the first one seen"
        );
    }
    stack.assert_no_model_calls();
}

#[test]
fn after_a_decision_far_down_the_list_the_next_row_is_in_sight() {
    let stack = open();
    stack.click("[data-tab='unresolved']", "");
    stack.wait_for(
        "the unresolved rows",
        "T.count('.review-tab.active[data-tab=\"unresolved\"]') === 1",
    );
    to_the_end(&stack);
    // A row near the end of what is in the box that has the buttons of a decision (a row the engine
    // threw out has none) and is decided by one press (a second rule at its place asks first), and
    // at least one row after it.
    let seen = stack.js_string(&format!("{SEEN}.join(' ')"));
    let mut seen: Vec<&str> = seen.split(' ').collect();
    seen.pop();
    let row = seen
        .into_iter()
        .rev()
        .find(|row| {
            stack.click(&format!(".site-loc[data-site='{row}']"), "");
            stack.wait_for(
                "the row marked, and the pane about it",
                &format!(
                    "T.count(\".site-row.focused .site-loc[data-site='{row}']\") === 1 \
                     && T.count('.tree-right .site-detail-actions') === 1"
                ),
            );
            stack.wait_frames(10);
            stack.js_bool(
                "T.count('#site-detail-decide-confirmed') === 1 \
                 && !T.has('.site-detail .site-detail-label', 'Also matches at this place')",
            )
        })
        .expect("a row that can be decided");
    let before = stack.js(&format!("{BOX}.scrollTop")).as_f64().expect("px");
    stack.click("#site-detail-decide-confirmed", "Confirmed");
    stack.wait_for(
        "the row gone and the next one marked, in sight",
        &format!(
            "T.count(\".site-loc[data-site='{row}']\") === 0 && {SEEN}.includes(\
             document.querySelector('.site-row.focused .site-loc')?.dataset.site)"
        ),
    );
    stack.wait_frames(20);
    let after = stack.js(&format!("{BOX}.scrollTop")).as_f64().expect("px");
    assert!(
        (before - after).abs() < 120.0,
        "the list stayed where it was: {before} to {after}"
    );
    assert!(
        stack.js_bool(&format!("{SEEN}.length > 3")),
        "and the box is full of rows"
    );
    stack.assert_no_model_calls();
}
