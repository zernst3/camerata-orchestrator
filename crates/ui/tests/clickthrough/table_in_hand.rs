//! What is marked is what the keys decide, and what a button says is what comes up (#1624).
//!
//! * A filter that takes the marked row away takes the mark away too: a decision key then writes
//!   nothing and opens no form, and the pane shows no hidden group with its buttons.
//! * Every area's number is the rows that come up under it, together with the filter that is on.

use super::review_queue_parity::{pick_order, wait_flat};
use super::support::{self, js_str, Seed, Stack};

/// Two findings in each of the nine areas.
fn open() -> Stack {
    let stack = Stack::open(Seed::variant("base").with_fixture("nine-areas"));
    stack.wait_for("the areas", "T.count('.review-area') === 10");
    stack
}

fn area(id: &str) -> String {
    format!(".review-area[data-area=\"{id}\"]")
}

/// How many decisions the server holds.
fn records(stack: &Stack) -> usize {
    support::get_json(&format!("{}/decisions", stack.api))["decisions"]
        .as_array()
        .map_or(0, Vec::len)
}

/// What the table marks and what the pane is about, by the ids and buttons a person can see.
const MARKED: &str = "T.count('.site-row.focused, .tree-node.focused')";
const FORMS: &str = "T.count('.tree-right textarea, .tree-right [id*=\"prompt\"]')";

fn keys_on(stack: &Stack) {
    stack.js("document.getElementById('camerata-tree-region').focus()");
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
}

/// In the order by area: mark a row of Security, look at Tests, press the decision keys.
#[test]
fn a_decision_key_after_an_area_press_never_acts_on_a_row_that_is_not_shown() {
    let stack = open();
    pick_order(&stack, "flat");
    wait_flat(&stack);
    for order in ["flat", "category-first"] {
        stack.click(&area("all"), "");
        pick_order(&stack, "flat");
        wait_flat(&stack);
        stack.click(&area("cat:security"), "");
        stack.wait_for("the two of Security", "T.count('.site-row') === 2");
        stack.click(".site-row .col-loc", "");
        stack.wait_for("the row marked", "T.count('.site-row.focused') === 1");
        pick_order(&stack, order);
        stack.wait_for(
            "the order",
            &format!(
                "document.querySelector('[data-control=\"review-order\"]').value === {}",
                js_str(order)
            ),
        );
        let had = records(&stack);
        stack.click(&area("cat:tests"), "");
        stack.wait_for(
            "Tests, with nothing marked",
            &format!(
                "T.count({}) === 1 && T.has('.review-shown', '2 of 18 rows shown') && {MARKED} === 0",
                js_str(&format!("{}.active", area("cat:tests")))
            ),
        );
        keys_on(&stack);
        for key in ["c", "t", "f"] {
            stack.key(key);
        }
        stack.wait_frames(30);
        assert_eq!(stack.js(FORMS), 0, "{order}: no form for a hidden row");
        assert_eq!(stack.js(MARKED), 0, "{order}: still nothing marked");
        assert_eq!(
            stack.js(
                "T.count('.tree-right .site-detail') + T.has('.tree-right button', 'Confirm all')"
            ),
            0,
            "{order}: the pane offers nothing for what is hidden"
        );
        assert_eq!(records(&stack), had, "{order}: nothing was written");
        assert_eq!(
            stack.js_string("document.querySelector('[data-control=\"review-order\"]').value"),
            order,
            "the keys leave the order alone"
        );
    }

    // Down marks a row that is there, and the key decides exactly that one.
    stack.click(&area("all"), "");
    pick_order(&stack, "flat");
    wait_flat(&stack);
    stack.click(&area("cat:tests"), "");
    stack.wait_for("the two of Tests", "T.count('.site-row') === 2");
    keys_on(&stack);
    stack.key("ArrowDown");
    stack.wait_for("a row marked", "T.count('.site-row.focused') === 1");
    let place =
        stack.js_string("document.querySelector('.site-row.focused .site-loc').dataset.site");
    let had = records(&stack);
    stack.key("c");
    stack.wait_for(
        "that row confirmed",
        &format!(
            "T.has({}, 'Confirmed')",
            js_str(&format!(".site-row:has(.site-loc[data-site=\"{place}\"])"))
        ),
    );
    assert_eq!(records(&stack), had + 1, "one decision");
    stack.assert_no_model_calls();
}

/// The number on every area button, under each status, against the rows that come up.
#[test]
fn every_area_says_the_rows_that_come_up_under_each_status() {
    let stack = open();
    pick_order(&stack, "flat");
    wait_flat(&stack);
    // One of the two of Database is decided, so the statuses differ.
    stack.click(&area("cat:database"), "");
    stack.wait_for("the two of Database", "T.count('.site-row') === 2");
    stack.click(".site-row .col-loc", "");
    stack.wait_for("the row marked", "T.count('.site-row.focused') === 1");
    stack.click("#site-detail-decide-confirmed", "Confirmed");
    stack.wait_for("one confirmed", "T.has('[data-tab=\"confirmed\"]', '1')");
    for (status, whole) in [("all", 18), ("unresolved", 17), ("confirmed", 1)] {
        stack.click(&area("all"), "");
        stack.click(&format!("[data-tab=\"{status}\"]"), "");
        stack.wait_for(
            &format!("{status}: {whole} rows"),
            &format!("T.has('.review-shown', '{whole} of 18 rows shown')"),
        );
        let said = stack.js_string(
            "JSON.stringify(T.all('.review-area').map(e => \
             [e.dataset.area, Number(e.querySelector('.review-area-open')?.textContent ?? -1)]))",
        );
        let said: Vec<(String, i64)> = serde_json::from_str(&said).expect("the areas");
        assert_eq!(said.len(), 10);
        assert_eq!(said[0].0, "all", "{status}: the first button has no number");
        let sum: i64 = said[1..].iter().map(|(_, n)| n).sum();
        assert_eq!(sum, whole, "{status}: the areas add up to all of them");
        for (id, rows) in &said[1..] {
            stack.click(&area(id), "");
            stack.wait_for_reporting(
                &format!("{status}, {id}: as many rows as the button says"),
                &format!(
                    "T.count({}) === 1 && T.has('.review-shown', '{rows} of 18 rows shown') \
                     && T.count('.site-row') === {rows}",
                    js_str(&format!("{}.active", area(id)))
                ),
                |s| s.text(".review-shown"),
            );
        }
    }
    stack.assert_no_model_calls();
}
