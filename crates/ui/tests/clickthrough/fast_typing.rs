//! Fast typing on a busy screen keeps every letter. The app redraws a text field a moment after
//! each key; here each redraw reaches the page late, as it does on a slow machine, on a screen
//! with hundreds of findings and in a window that isn't on top. Found by the first full
//! click-through of the real app: "Sample app round 1" became "Sample app rou1".

use serde_json::Value;

use super::full_app::INSPECTION;
use super::support::{get_json, js_str, Seed, Stack};

/// How late a redraw is, and how long a fast typist takes for a key.
const REDRAW_LATE_MS: u32 = 120;
const KEY_MS: u32 = 25;

fn make_redraws_late(stack: &Stack) {
    stack.js(&format!(
        "(() => {{ const i = window.interpreter; const run = i.run_from_bytes; \
         i.run_from_bytes = function (b) {{ \
         setTimeout(() => run.call(i, b), {REDRAW_LATE_MS}); }}; }})()"
    ));
}

/// Type into the focused field key by key. `\u{8}` is Backspace, `\n` in a field that sends is Enter.
fn type_fast(stack: &Stack, selector: &str, keys: &str) {
    stack.js(&format!(
        "(async () => {{ const f = document.querySelector({sel}); f.focus(); \
         for (const k of {keys}) {{ \
         if (k === '\\b') document.execCommand('delete'); \
         else document.execCommand('insertText', false, k); \
         await new Promise(r => setTimeout(r, {KEY_MS})); }} }})()",
        sel = js_str(selector),
        keys = js_str(keys),
    ));
}

fn holds(stack: &Stack, selector: &str, value: &str) {
    // Longer than every late redraw, so a wrong text that comes last is seen.
    stack.js("new Promise(r => setTimeout(r, 600))");
    assert_eq!(
        stack.js_string(&format!(
            "document.querySelector({}).value",
            js_str(selector)
        )),
        value,
        "{selector} after fast typing"
    );
}

#[test]
fn a_project_name_typed_fast_keeps_every_letter() {
    const FIELD: &str = ".pg-create .addressee-input";
    let stack = Stack::open_app(Seed::Inspect);
    stack.wait_text(".pg-card-name", "Acme Portal");
    make_redraws_late(&stack);

    type_fast(&stack, FIELD, "Northwind round 1");
    holds(&stack, FIELD, "Northwind round 1");
    // Correcting the end, back over texts the field has shown before.
    type_fast(&stack, FIELD, "\u{8}\u{8}\u{8}d 2");
    holds(&stack, FIELD, "Northwind round 2");

    // The app holds the same text: it is the name the project gets.
    stack.click(".pg-create .btn-run", "Create & open");
    stack.wait_for_screen(&INSPECTION);
    let all = get_json(&format!("{}/api/projects", stack.server));
    assert!(
        all.as_array()
            .is_some_and(|l| l.iter().any(|p| p["name"] == "Northwind round 2")),
        "{all}"
    );
}

#[test]
fn the_app_can_still_change_and_empty_a_field_that_was_typed_into() {
    const FIELD: &str = "[data-test='chat-input']";
    let stack = Stack::open_app(Seed::Inspect);
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.click(".chat-fab", "");
    stack.wait_for(
        "the chat's input",
        &format!("!!document.querySelector({})", js_str(FIELD)),
    );
    make_redraws_late(&stack);

    // The field was empty in between, so the empty text is one it has shown before.
    type_fast(&stack, FIELD, "ab\u{8}\u{8}What is held?");
    holds(&stack, FIELD, "What is held?");
    stack.key("Enter");
    stack.wait_for(
        "the sent question to leave the field",
        &format!("document.querySelector({}).value === ''", js_str(FIELD)),
    );
    assert_ne!(stack.js("1"), Value::Null, "the page still answers");
}
