//! The spend limit in the settings of the inspection, typed into as a person does. An operator typed a limit,
//! deleted it later and pressed Inspect: the old limit was back in the field and the pre-flight
//! was refused because of it. A limit that was deleted stays deleted, however it was deleted and
//! whatever the screen was doing then.

use std::time::Duration;

use super::full_app::{DOCS, INSPECTION};
use super::support::{js_str, Seed, Stack, PREFLIGHT_START, SETTINGS_SHOW};

const FIELD: &str = "#inspection-spend-limit";
const PLAN: &str = "/api/onboard/plan";
const START: &str = "/api/onboard/audit/start";

/// How a person empties the field.
#[derive(Clone, Copy, Debug)]
enum Delete {
    /// Select all, then Delete.
    SelectAll,
    /// Select all, then Backspace.
    SelectAllBackspace,
    /// The cursor behind the text and Backspace for each letter, waiting for each.
    BackspaceSlow,
    /// The same with no wait between.
    BackspaceFast,
}

/// The limit the settings hold when they are opened again.
fn field_is(stack: &Stack, value: &str) {
    stack.in_settings(|| {
        stack.wait_reads(
            "the spend limit field",
            &format!("document.querySelector({})?.value", js_str(FIELD)),
            value,
        );
    });
}

/// Empty the field and close the settings at once.
fn empty_the_field(stack: &Stack, how: Delete) {
    stack.open_settings();
    empty_it(stack, how);
    stack.close_settings();
}

fn empty_it(stack: &Stack, how: Delete) {
    let at_the_end = matches!(how, Delete::BackspaceSlow | Delete::BackspaceFast);
    stack.js(&format!(
        "(() => {{ const f = document.querySelector({}); f.focus(); \
         if ({at_the_end}) f.setSelectionRange(f.value.length, f.value.length); else f.select(); }})()",
        js_str(FIELD)
    ));
    let (key, presses) = match how {
        Delete::SelectAll => ("Delete", 1),
        Delete::SelectAllBackspace => ("Backspace", 1),
        Delete::BackspaceSlow | Delete::BackspaceFast => ("Backspace", 2),
    };
    for _ in 0..presses {
        stack.key(key);
        if matches!(how, Delete::BackspaceSlow) {
            std::thread::sleep(Duration::from_millis(400));
        }
    }
}

/// Press Inspect, read the pre-flight that comes, and hold it to "no limit".
fn inspect_and_expect_no_limit(stack: &Stack, when: &str) {
    // Its figures are the last thing drawn, so an old text that came late is in the field by now.
    stack.press_inspect();
    field_is(stack, "");
    let sent = stack.app_server().screen.limits_sent_to(PLAN);
    assert_eq!(
        sent.last(),
        Some(&None),
        "the limit asked for, {when}: {sent:?}"
    );
    let lines = stack.preflight_figures();
    assert!(
        lines.iter().any(|l| l == "Spend limit: none"),
        "{when}: {lines:?}"
    );
}

#[test]
fn a_deleted_spend_limit_stays_deleted() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    let when = |how: Delete, then: &str| format!("deleted by {how:?} {then}");

    // Before a pre-flight was asked for.
    let how = Delete::SelectAll;
    stack.set_spend_limit("70");
    empty_the_field(&stack, how);
    // read at once: it presses Inspect and waits for the pre-flight that answers
    inspect_and_expect_no_limit(&stack, &when(how, "before a pre-flight"));

    // After a pre-flight with the limit.
    let how = Delete::BackspaceFast;
    stack.set_spend_limit("70");
    stack.press_inspect();
    field_is(&stack, "70");
    empty_the_field(&stack, how);
    // read at once: it presses Inspect and waits for the pre-flight that answers
    inspect_and_expect_no_limit(&stack, &when(how, "after a pre-flight"));

    // While the pre-flight with the limit is being worked out.
    let how = Delete::SelectAllBackspace;
    stack.set_spend_limit("70");
    let held = stack.app_server().screen.plan_gate.hold();
    stack.press_inspect_button();
    stack.wait_text("#inspection-preflight", "Working out the pre-flight");
    empty_the_field(&stack, how);
    drop(held);
    // read at once: it presses Inspect and waits for the pre-flight that answers
    inspect_and_expect_no_limit(&stack, &when(how, "while a pre-flight is worked out"));

    // After a look at another screen.
    let how = Delete::BackspaceSlow;
    stack.set_spend_limit("70");
    empty_the_field(&stack, how);
    stack.open_screen(&DOCS);
    stack.open_screen(&INSPECTION);
    // read at once: it presses Inspect and waits for the pre-flight that answers
    inspect_and_expect_no_limit(&stack, &when(how, "before a look at another screen"));
    assert!(stack.app_server().screen.limits_sent_to(START).is_empty());
    stack.assert_no_model_calls();
}

/// The same on a machine that draws every change late.
#[test]
fn a_deleted_spend_limit_stays_deleted_on_a_slow_screen() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    super::fast_typing::make_redraws_late(&stack);
    for (how, wait_ms) in [
        (Delete::BackspaceFast, 0),
        (Delete::BackspaceSlow, 0),
        (Delete::SelectAll, 700),
        (Delete::SelectAllBackspace, 2_500),
    ] {
        stack.open_settings();
        stack.enter(FIELD, "70");
        std::thread::sleep(Duration::from_millis(wait_ms));
        empty_it(&stack, how);
        stack.close_settings();
        // read at once: it presses Inspect and waits for the pre-flight that answers
        inspect_and_expect_no_limit(&stack, &format!("deleted by {how:?} {wait_ms} ms later"));
    }
    stack.assert_no_model_calls();
}

/// Dispatch `keys` on whatever has the focus after the mouse went down on **Back**, though each was pressed before
/// it: the desktop window delivers them that way when the page is busy, because keys wait for their
/// turn and a press does not. The page is done with one key `gap_ms` after it got it. The limit field
/// had the focus and `select` says what was selected.
fn keys_the_press_overtakes(stack: &Stack, select: &str, keys: &[&str], gap_ms: u32) -> String {
    stack.js_string(&format!(
        "(async () => {{ const f = document.querySelector({field}); f.focus(); {select}; \
         const pressed = {keys}.map(k => new KeyboardEvent('keydown', \
           {{ key: k.replace('Meta+', ''), metaKey: k.startsWith('Meta+'), \
              bubbles: true, cancelable: true }})); \
         await new Promise(r => setTimeout(r, 30)); \
         const other = document.querySelector({back}); \
         other.dispatchEvent(new PointerEvent('pointerdown', {{ bubbles: true }})); \
         other.focus(); \
         const focus = []; \
         for (const e of pressed) {{ document.activeElement.dispatchEvent(e); \
           focus.push(document.activeElement === other); \
           if ({gap_ms}) await new Promise(r => setTimeout(r, {gap_ms})); }} \
         return f.value + '|' + focus.every(x => x); }})()",
        field = js_str(FIELD),
        back = js_str(&back()),
        keys = serde_json::to_string(keys).expect("the keys encode"),
    ))
}

/// **Back** of the settings, the press that follows the typing.
fn back() -> String {
    format!("{SETTINGS_SHOW} [data-control='overlay-back']")
}

/// Found on the real desktop window: with 70 in the field, Backspace, Backspace and a quick press on a
/// button left the 7 there and the pre-flight was made with it. A key may get lost. The field and the
/// pre-flight never hold a number nobody typed: with a key that can't be given to the field (an arrow,
/// Tab, a paste) the ones after it are lost too, or they would land in the wrong place.
#[test]
fn a_key_pressed_before_the_press_on_back_still_reaches_the_field() {
    const END: &str = "f.setSelectionRange(f.value.length, f.value.length)";
    const BACK: &str = "Backspace";
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    for (typed, select, keys, gap_ms, left) in [
        ("70", END, &[BACK, BACK][..], 0, ""),
        ("70", "f.select()", &["Delete"][..], 0, ""),
        ("70", END, &[BACK, "5"][..], 0, "75"),
        ("70", END, &["ArrowLeft"][..], 0, "70"),
        // The page draws between two keys.
        ("700", END, &[BACK, BACK, BACK][..], 100, ""),
        ("7000", END, &[BACK, BACK, BACK, BACK][..], 50, ""),
        ("", END, &["2", "5", "0"][..], 70, "250"),
        // Keys that can't be given to the field, and the ones after them.
        ("70", END, &["ArrowLeft", "5"][..], 0, "70"),
        ("70", END, &["Shift", "Home", "5"][..], 0, "70"),
        ("7", END, &["Tab", "9"][..], 0, "7"),
        ("70", END, &["Meta+a", "Meta+v", "0"][..], 0, "70"),
    ] {
        let when = format!("{keys:?} on {typed:?}, {gap_ms} ms apart");
        stack.open_settings();
        if typed.is_empty() {
            empty_it(&stack, Delete::SelectAll);
        } else {
            stack.enter(FIELD, typed);
        }
        let after = keys_the_press_overtakes(&stack, select, keys, gap_ms);
        assert_eq!(after, format!("{left}|true"), "{when}");
        // The app holds the same text, and the button that was pressed keeps the focus.
        stack.close_settings();
        stack.press_inspect();
        let want: Option<f64> = left.parse().ok();
        let sent = stack.app_server().screen.limits_sent_to(PLAN);
        assert_eq!(sent.last(), Some(&want), "{when}: {sent:?}");
        field_is(&stack, left);
    }
    // A key pressed after it is the button's own.
    stack.open_settings();
    stack.enter(FIELD, "70");
    let shown = stack.js_string(&format!(
        "(() => {{ const f = document.querySelector({field}); f.focus(); \
         const other = document.querySelector({back}); \
         other.dispatchEvent(new PointerEvent('pointerdown', {{ bubbles: true }})); other.focus(); \
         const until = performance.now() + 20; while (performance.now() < until) {{}} \
         other.dispatchEvent(new KeyboardEvent('keydown', {{ key: 'Backspace', bubbles: true }})); \
         return f.value; }})()",
        field = js_str(FIELD),
        back = js_str(&back()),
    ));
    assert_eq!(shown, "70");
    stack.assert_no_model_calls();
}

/// The panel's own words after a changed limit, and its one way on.
const LIMIT_CHANGED: &str =
    "The spend limit changed. Work out the pre-flight again before you start.";

/// An operator changed the limit and the pre-flight was gone, Start with it. The panel stays, says
/// so and works the pre-flight out again from there. A pre-flight with the old limit can't be
/// started, neither the one on screen nor one that is still under way.
#[test]
fn a_changed_limit_is_worked_out_again_from_the_preflight() {
    const AGAIN: &str = "#preflight-again";
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.set_spend_limit("0.01");
    stack.press_inspect();
    stack.wait_text(
        "#inspection-preflight .preflight-refusal",
        "The limit is $0.01",
    );

    stack.set_spend_limit("900");
    stack.wait_text("#preflight-changed", LIMIT_CHANGED);
    assert!(!stack.start_is_on(), "the old plan can't be started");
    assert!(
        stack.js_bool("T.has('#inspection-preflight', 'What follows is from before the change.')"),
        "{}",
        stack.page_text()
    );

    // While it is worked out, Start says why it is off, and a change makes that plan an old one too.
    let held = stack.app_server().screen.plan_gate.hold();
    stack.click(AGAIN, "Work out the pre-flight again");
    stack.wait_text("#preflight-loading", "Start is off until it is ready.");
    assert_eq!(
        stack.js_string(&format!(
            "document.querySelector({}).getAttribute('aria-describedby')",
            js_str(PREFLIGHT_START)
        )),
        "preflight-loading"
    );
    stack.set_spend_limit("800");
    stack.wait_text("#preflight-changed", LIMIT_CHANGED);
    // From here on the page notes the plan on screen each time Start is on, until the plan of the new
    // limit is there. The late one is answered in between.
    stack.js(&format!(
        "(() => {{ window.__startOnWith = []; const look = () => {{ \
         const s = document.querySelector({}); if (!s || s.disabled) return; \
         window.__startOnWith.push(document.querySelector('#inspection-preflight').textContent); }}; \
         new MutationObserver(look).observe(document.body, \
         {{ subtree: true, childList: true, characterData: true, attributes: true }}); look(); }})()",
        js_str(PREFLIGHT_START)
    ));
    drop(held);
    stack.wait_on_state(
        "the late pre-flight to be answered",
        || stack.app_server().screen.plans_answered() == 2,
        || stack.page_text(),
    );
    assert!(stack.js_bool("T.has('#preflight-changed', '')"));

    stack.click(AGAIN, "Work out the pre-flight again");
    stack.wait_for_start_on();
    assert!(
        stack.js_bool(
            "window.__startOnWith.length > 0 && \
             window.__startOnWith.every(t => t.includes('Spend limit: $800.00'))"
        ),
        "a late plan can't be started: {}",
        stack.js_string("JSON.stringify(window.__startOnWith)")
    );
    let lines = stack.preflight_figures();
    assert!(
        lines.iter().any(|l| l == "Spend limit: $800.00"),
        "{lines:?}"
    );
    assert_eq!(
        stack.app_server().screen.limits_sent_to(PLAN),
        [Some(0.01), Some(900.0), Some(800.0)]
    );
    assert!(stack.app_server().screen.limits_sent_to(START).is_empty());
    stack.assert_no_model_calls();
}
