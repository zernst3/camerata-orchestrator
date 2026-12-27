//! A press that lands just after the next row, or the next Engine Check card, has come up by itself
//! decides nothing (the second review of the tester's fixes, #1624): with the mouse in the side
//! pane, and with the mouse and the keys on the cards. The clock that says how long a row has been
//! up stands still in these tests until they move it.

use std::time::Duration;

use super::page_stays::{flat, mark_a_row_to_decide, CONFIRM, FOCUSED, SPLIT};
use super::support::{self, js_str, Seed, Stack};

fn records(stack: &Stack) -> usize {
    support::get_json(&format!("{}/decisions", stack.api))["decisions"]
        .as_array()
        .expect("the decision records")
        .len()
}

fn answers(stack: &Stack) -> usize {
    support::get_json(&format!("{}/review/engine-check", stack.api))["cards"]
        .as_array()
        .expect("the cards")
        .iter()
        .filter(|c| !c["verdict"].is_null())
        .count()
}

/// Longer than a held write takes to land.
fn let_a_write_land() {
    std::thread::sleep(Duration::from_millis(1_500));
}

#[test]
fn a_second_press_on_confirmed_after_a_slow_save_leaves_the_next_row_alone() {
    let stack = Stack::open_holding(Seed::Base, "/decisions", Duration::from_millis(600));
    flat(&stack);
    stack.click("[data-tab='unresolved']", "");
    stack.wait_for(
        "the unresolved rows",
        "T.count('.review-tab.active[data-tab=\"unresolved\"]') === 1",
    );
    let row = mark_a_row_to_decide(&stack, SPLIT);
    let had = records(&stack);
    stack.click(CONFIRM, "Confirmed");
    stack.wait_for(
        "the next row, by itself",
        &format!("!!{FOCUSED} && {FOCUSED} !== {}", js_str(&row)),
    );
    let next = stack.js_string(FOCUSED);
    stack.click(CONFIRM, "Confirmed");
    stack.wait_text(".toast-msg", "only just come up");
    let_a_write_land();
    assert_eq!(records(&stack), had + 1, "the row nobody has seen is open");
    assert_eq!(stack.js_string(FOCUSED), next);

    stack.look_at_the_next_row();
    stack.click(CONFIRM, "Confirmed");
    stack.wait_for(
        "that row decided too",
        &format!("{FOCUSED} !== {}", js_str(&next)),
    );
    assert_eq!(records(&stack), had + 2);
    stack.assert_no_model_calls();
}

const POSITION: &str = "T.text('.engine-card-pos')";

fn on_card(stack: &Stack, n: usize) {
    stack.wait_for(
        &format!("card {n}"),
        &format!("{POSITION}.startsWith('Card {n} of')"),
    );
}

#[test]
fn yes_answers_one_card_however_it_is_pressed() {
    let stack = Stack::open(Seed::Clean);
    stack.engine_check(true);
    on_card(&stack, 1);
    let had = answers(&stack);
    let second_click = "document.querySelector('.engine-yes').dispatchEvent(\
         new MouseEvent('click', { bubbles: true, cancelable: true, detail: 2 }))";

    // The second click of a double click is not for the card that came under the pointer.
    stack.js(second_click);
    let_a_write_land();
    assert_eq!(answers(&stack), had);
    on_card(&stack, 1);

    // A press of its own, just after the next card has come up.
    stack.click(".engine-yes", "Yes");
    on_card(&stack, 2);
    stack.click(".engine-yes", "Yes");
    stack.wait_text(".toast-msg", "only just come up");
    let_a_write_land();
    assert_eq!(answers(&stack), had + 1);
    on_card(&stack, 2);

    // The key, pressed twice and then held down.
    stack.look_at_the_next_row();
    stack.click(".engine-card-pos", "");
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    stack.key("y");
    stack.key("y");
    on_card(&stack, 3);
    stack.look_at_the_next_row();
    for _ in 0..5 {
        stack.js(
            "document.getElementById('camerata-engine-region').dispatchEvent(\
             new KeyboardEvent('keydown', { key: 'y', bubbles: true, cancelable: true, repeat: true }))",
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let_a_write_land();
    assert_eq!(answers(&stack), had + 2, "card 2 and no other");
    on_card(&stack, 3);
    stack.key("y");
    on_card(&stack, 4);
    assert_eq!(answers(&stack), had + 3);
    stack.assert_no_model_calls();
}
