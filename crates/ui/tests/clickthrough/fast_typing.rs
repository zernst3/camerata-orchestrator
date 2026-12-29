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

pub fn make_redraws_late(stack: &Stack) {
    make_redraws_late_by(stack, REDRAW_LATE_MS);
}

/// Let each redraw of the app reach the page `ms` after it was sent, all in their order.
pub fn make_redraws_late_by(stack: &Stack, ms: u32) {
    stack.js(&format!(
        "(() => {{ const i = window.interpreter; const run = i.run_from_bytes; \
         i.run_from_bytes = function (b) {{ \
         setTimeout(() => run.call(i, b), {ms}); }}; }})()"
    ));
}

/// Type into the focused field key by key. `\u{8}` is Backspace, a tab is a press in the field.
fn type_fast(stack: &Stack, selector: &str, keys: &str) {
    stack.js(&format!(
        "(async () => {{ const f = document.querySelector({sel}); f.focus(); \
         for (const k of {keys}) {{ \
         if (k === '\\b') document.execCommand('delete'); \
         else if (k === '\\t') \
         f.dispatchEvent(new PointerEvent('pointerdown', {{ bubbles: true }})); \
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
        // read at once: the pause above is the wait, and a wrong text that came late must be seen.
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

    // With a press in the field on the way, as somebody does who sets the cursor.
    type_fast(&stack, FIELD, "Northwind\t round 1");
    holds(&stack, FIELD, "Northwind round 1");
    // Correcting the end, back over texts the field has shown before.
    // More letters follow, so a redraw that repaired the field at the end can't hide a lost one.
    type_fast(&stack, FIELD, "\u{8}\u{8}\u{8}d 2 and");
    holds(&stack, FIELD, "Northwind round 2 and");

    // The app holds the same text: it is the name the project gets.
    stack.click(".pg-create .btn-run", "Create & open");
    stack.open_screen_meanwhile(&INSPECTION);
    let all = get_json(&format!("{}/api/projects", stack.server));
    assert!(
        all.as_array()
            .is_some_and(|l| l.iter().any(|p| p["name"] == "Northwind round 2 and")),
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
    // The key alone, with no new line in the field. The chat prevents the new line, but this build
    // answers over a socket, too late for the browser: a real press would put it in, and the field
    // would keep the question with a new line behind it. The real app prevents it in time.
    stack.js(&format!(
        "document.querySelector({}).dispatchEvent(new KeyboardEvent('keydown', \
         {{ key: 'Enter', code: 'Enter', keyCode: 13, bubbles: true, cancelable: true }}))",
        js_str(FIELD)
    ));
    stack.wait_for(
        "the sent question to leave the field",
        &format!("document.querySelector({}).value === ''", js_str(FIELD)),
    );
    assert_ne!(stack.js("1"), Value::Null, "the page still answers");
}

/// A field of its own: `keys` typed into it (`\u{8}` is Backspace), the script `between`, and then a
/// redraw that writes `text` through an interpreter of its own, all before one frame. What the
/// field shows after it.
fn after_a_redraw(stack: &Stack, keys: &str, between: &str, text: &str) -> String {
    stack.js_string(&format!(
        "(() => {{ const page = window.interpreter; \
         const f = document.body.appendChild(document.createElement('input')); f.focus(); \
         const type = (keys) => {{ for (const k of keys) {{ \
         if (k === '\\b') document.execCommand('delete'); \
         else document.execCommand('insertText', false, k); }} }}; \
         type({keys}); {between} \
         window.interpreter = {{ run_from_bytes() {{ if (f.value !== {text}) f.value = {text}; }} }}; \
         window.interpreter.run_from_bytes(); \
         const shown = f.value; f.remove(); window.interpreter = page; return shown; }})()",
        keys = js_str(keys),
        text = js_str(text),
    ))
}

const PRESS: &str = "f.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));";
const ENTER: &str =
    "f.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));";

/// A field can be reused for another row, and the text the app writes then can be one the person typed
/// a moment ago. While they are still in the field it is an old redraw, also after a press.
#[test]
fn a_text_the_app_writes_in_a_field_that_was_left_always_shows() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.wait_text(".pg-card-name", "Acme Portal");
    for (between, shown) in [("", "123"), ("f.blur();", "12"), (PRESS, "123")] {
        let value = after_a_redraw(&stack, "123", between, "12");
        assert_eq!(value, shown, "after {between:?}");
    }
}

/// The app empties a field when its text was sent, with Enter or a press on a button. The empty text
/// can be one the person has typed past (they had deleted all of it once): before the text is sent
/// it is an old redraw, and after it the field is empty. A letter typed after that is a new text.
#[test]
fn a_field_the_app_empties_after_enter_or_a_press_is_empty() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.wait_text(".pg-card-name", "Acme Portal");
    let one_more = format!("{ENTER} type('c');");
    for (between, shown) in [("", "b"), (ENTER, ""), (PRESS, ""), (&one_more, "bc")] {
        let value = after_a_redraw(&stack, "a\u{8}b", between, "");
        assert_eq!(value, shown, "after {between:?}");
    }
}

/// Several redraws of one text can be on their way, and one can bring the text the field held before
/// the first key. None of them undoes a key, also not between two keys that a press outside the field
/// has overtaken and that are given to the field one by one.
#[test]
fn no_late_redraw_brings_back_an_older_text() {
    const TWICE: &str =
        "back(); redraw('70'); redraw('70'); back(); redraw('70'); redraw('7'); redraw('7');";
    const OVERTAKEN: &str = "const keys = [0, 1].map(() => new KeyboardEvent('keydown', \
         { key: 'Backspace', bubbles: true, cancelable: true })); \
         const until = performance.now() + 5; while (performance.now() < until) {} \
         const b = document.body.appendChild(document.createElement('button')); \
         b.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })); b.focus(); \
         for (const k of keys) { b.dispatchEvent(k); redraw('70'); redraw('70'); } \
         redraw('7'); redraw('7'); b.remove();";
    let stack = Stack::open_app(Seed::Inspect);
    stack.wait_text(".pg-card-name", "Acme Portal");
    for (what, keys) in [("typed", TWICE), ("overtaken", OVERTAKEN)] {
        let shown = stack.js_string(&format!(
            "(() => {{ const page = window.interpreter; \
             const f = document.body.appendChild(document.createElement('input')); \
             let app = ''; \
             window.interpreter = {{ run_from_bytes() {{ if (f.value !== app) f.value = app; }} }}; \
             const redraw = (text) => {{ app = text; window.interpreter.run_from_bytes(); }}; \
             const back = () => document.execCommand('delete'); \
             redraw('70'); f.focus(); f.setSelectionRange(2, 2); \
             {keys} \
             const shown = f.value; f.remove(); window.interpreter = page; return shown; }})()",
        ));
        assert_eq!(shown, "", "two Backspaces on 70, {what}");
    }
}
