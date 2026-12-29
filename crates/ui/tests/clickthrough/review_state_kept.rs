//! Story B4 of the navigation plan, clicked through in the whole app: the reviewer leaves the
//! table for another screen and for the Projects home, and it is as it was. A search, the open
//! groups, the row in hand, how far the list was scrolled and half a reason.

use serde_json::{json, Value};

use super::no_decision_lost::{go_to_the_row, open, SAVED};
use super::one_table::{every_row_read, reach};
use super::support::{js_str, InspectionPlace, Stack, INSPECTION, PROJECTS_HOME, RULES};

const FILE: &str = "src/orders/export.rs";
const SEARCH: &str = "src/orders";
const FIELD: &str = ".queue-reason-input";
const HALF: &str = "called by refl";
const WHOLE: &str = "called by reflection";

/// What a person sees of the table: the search, the rows, the row in hand and the scroll.
const LOOK: &str = "JSON.stringify({ \
    search: document.querySelector('.review-search').value, \
    shown: T.text('.review-shown'), \
    open: T.all('.tree-node').map(e => e.dataset.node + ' ' + e.getAttribute('aria-expanded')), \
    in_hand: document.querySelector('.site-row.focused .site-loc')?.dataset.site ?? null, \
    reason: document.querySelector('.queue-reason-input')?.value ?? null })";

fn look(stack: &Stack) -> Value {
    serde_json::from_str(&stack.js_string(LOOK)).expect("the look of the table")
}

/// Take the row of `FILE` in hand, search and type half a reason to ignore it.
fn set_up(stack: &Stack) -> Value {
    go_to_the_row(stack);
    stack.type_into(".review-search", "", SEARCH);
    stack.wait_for(
        "the search on the rows",
        "T.count('.site-row') > 0 && !T.text('.review-table').includes('src/reports')",
    );
    stack.wait_text(".site-detail .site-detail-where", FILE);
    stack.click("#site-detail-decide-ignored", "Ignored");
    stack.wait_text(FIELD, "");
    stack.type_into(FIELD, "", HALF);
    stack.wait_reads(
        "half a reason",
        &format!("document.querySelector('{FIELD}')?.value"),
        HALF,
    );
    let seen = look(stack);
    assert_eq!(seen["search"], SEARCH);
    assert!(seen["in_hand"].is_string(), "{seen}");
    seen
}

/// The table is back and looks as `before`.
fn as_before(stack: &Stack, before: &Value, after: &str) {
    every_row_read(stack);
    stack.wait_for_reporting(
        &format!("the table as it was, after {after}"),
        &format!("{LOOK} === {}", js_str(&before.to_string_as_drawn())),
        |s| s.js_string(LOOK),
    );
}

/// The look as the page writes it: its keys in the order of [`LOOK`].
trait AsDrawn {
    fn to_string_as_drawn(&self) -> String;
}

impl AsDrawn for Value {
    fn to_string_as_drawn(&self) -> String {
        let keys = ["search", "shown", "open", "in_hand", "reason"];
        let parts = keys.map(|k| format!("{}:{}", json!(k), self[k]));
        format!("{{{}}}", parts.join(","))
    }
}

#[test]
fn the_table_and_half_a_reason_are_there_after_other_screens() {
    let stack = open(SAVED);
    let before = set_up(&stack);

    stack.open_screen(&RULES);
    stack.open_screen(&INSPECTION);
    stack.open_inspection(InspectionPlace::ReviewFindings);
    as_before(&stack, &before, "the Rules screen");

    stack.go_to_projects();
    stack.wait_for_screen(&PROJECTS_HOME);
    reach(&stack);
    as_before(&stack, &before, "the Projects home");

    // The rest of the reason, and the decision is stored with the whole of it, once.
    stack.type_into(FIELD, "", WHOLE);
    stack.click(".queue-prompt-commit", "");
    stack.wait_for_store("the decision", "decisions", |held| {
        let all = held["decisions"].as_array().into_iter().flatten();
        all.filter(|d| d["reason"] == WHOLE).count() == 1
    });
    stack.assert_no_model_calls();
}

/// The text belongs to its row and its decision: neither another list of the table nor another
/// row shows it, and Esc closes the prompt without throwing it away.
#[test]
fn esc_and_another_list_keep_half_a_reason() {
    let stack = open(SAVED);
    set_up(&stack);
    stack.key("Escape");
    stack.wait_for("the prompt closed", &format!("T.count('{FIELD}') === 0"));
    stack.open_inspection(InspectionPlace::RuleOptions);
    stack.open_inspection(InspectionPlace::ReviewFindings);
    stack.wait_text(".site-detail .site-detail-where", FILE);
    let opens_with = |button: &str, reason: &str| {
        stack.click(button, "");
        stack.wait_text(FIELD, "");
        stack.wait_reads(
            "what the field opens with",
            &format!("document.querySelector('{FIELD}')?.value"),
            reason,
        );
    };
    opens_with("#site-detail-decide-false-positive", "");
    stack.click(".queue-prompt-cancel", "Cancel");
    stack.wait_for("the prompt closed", &format!("T.count('{FIELD}') === 0"));
    opens_with("#site-detail-decide-ignored", HALF);
    stack.click(".queue-prompt-cancel", "Cancel");
    stack.wait_for("the prompt closed", &format!("T.count('{FIELD}') === 0"));
    opens_with("#site-detail-decide-ignored", "");
    stack.assert_no_model_calls();
}

/// Back and the breadcrumb leave the page without asking, and half a reason is there again
/// (owner's decision of December 26, 2026).
#[test]
fn back_and_the_breadcrumb_keep_half_a_reason() {
    let stack = open(SAVED);
    let before = set_up(&stack);

    stack.press_back();
    stack.open_screen(&INSPECTION);
    stack.open_inspection(InspectionPlace::ReviewFindings);
    as_before(&stack, &before, "Back to the menu");

    // Back twice: the menu, then Projects.
    stack.press_back();
    stack.go_to_menu();
    stack.press_back();
    stack.wait_for_screen(&PROJECTS_HOME);
    reach(&stack);
    as_before(&stack, &before, "Back to Projects");

    stack.go_to_projects();
    reach(&stack);
    as_before(&stack, &before, "the breadcrumb to Projects");
    stack.assert_no_model_calls();
}

/// Esc with the keyboard alone: it closes the prompt, then goes up to the menu and to Projects, and
/// Enter goes the same way down again, to the same row with the same half reason.
#[test]
fn esc_goes_up_and_enter_comes_back_to_the_row() {
    let stack = open(SAVED);
    set_up(&stack);
    let focused = "document.activeElement?.textContent.trim()";

    stack.key("Escape");
    stack.wait_for("the prompt closed", &format!("T.count('{FIELD}') === 0"));
    assert_eq!(stack.screen_name(), INSPECTION.tab, "one press, one step");
    let before = look(&stack);
    stack.key("Escape");
    stack.wait_for_menu();
    stack.wait_reads("the entry left by", focused, INSPECTION.tab);
    stack.key("Escape");
    stack.wait_for_screen(&PROJECTS_HOME);
    stack.wait_reads(
        "the button of the project",
        "document.activeElement?.closest('.pg-card')?.textContent.includes('Acme Portal') ?? false",
        true,
    );
    // On Projects there is nothing above.
    stack.key("Escape");

    // Its saved draft asks first; Enter goes on with it.
    stack.key("Enter");
    stack.wait_reads("the answer", focused, "Continue where you left off");
    stack.key("Enter");
    stack.wait_for_menu();
    stack.wait_reads("the first entry", focused, INSPECTION.tab);
    stack.key("Enter");
    stack.wait_for_screen(&INSPECTION);
    as_before(&stack, &before, "Esc and Enter");
    stack.key("i");
    stack.wait_reads(
        "half the reason",
        &format!("document.querySelector('{FIELD}')?.value"),
        HALF,
    );
    // In the field Esc is the prompt's, and what is above the page stays where it is.
    stack.key("Escape");
    stack.wait_for("the prompt closed", &format!("T.count('{FIELD}') === 0"));
    assert_eq!(stack.screen_name(), INSPECTION.tab);
    stack.assert_no_model_calls();
}

/// Over the code: `I` opens the reason, Esc keeps what was typed, and `store` stores the decision
/// once and closes the prompt. It ended the app and the reason was lost.
fn a_reason_over_the_code_is_stored(store: impl Fn(&Stack)) {
    const OVER_THE_CODE: &str = ".cv-prompt textarea";
    let stack = open(SAVED);
    go_to_the_row(&stack);
    stack.key("o");
    stack.wait_text(".cv-panel", FILE);
    let prompt_closed = |how: &str| {
        stack.wait_for(how, &format!("T.count('{OVER_THE_CODE}') === 0"));
    };
    stack.key("i");
    stack.wait_text(OVER_THE_CODE, "");
    stack.type_into(OVER_THE_CODE, "", HALF);
    stack.key("Escape");
    prompt_closed("Esc to close the prompt");
    stack.key("i");
    stack.wait_reads(
        "half the reason",
        &format!("document.querySelector('{OVER_THE_CODE}')?.value"),
        HALF,
    );
    stack.type_into(OVER_THE_CODE, "", WHOLE);
    store(&stack);
    prompt_closed("the prompt to close with the decision");
    stack.wait_for_store("the decision", "decisions", |held| {
        let all = held["decisions"].as_array().into_iter().flatten();
        let with_it: Vec<_> = all.filter(|d| d["reason"] == WHOLE).collect();
        with_it.len() == 1 && with_it[0]["state"] == "ignored"
    });
    stack.assert_no_model_calls();
}

#[test]
fn a_reason_typed_over_the_code_is_stored_with_enter() {
    a_reason_over_the_code_is_stored(|stack| stack.key("Enter"));
}

#[test]
fn a_reason_typed_over_the_code_is_stored_with_commit() {
    a_reason_over_the_code_is_stored(|stack| stack.click(".cv-prompt .btn-run", "Commit"));
}
