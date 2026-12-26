//! #613: the export-blocked panel's held work tree, clicked through in the real app: opened with
//! its button, each level opened by its own, a Fix opened in the real tree lane, folded again; an
//! Engine Check row's button opens its card, and the tree falls with the ruling and goes away when
//! nothing is held.

use std::panic::{catch_unwind, AssertUnwindSafe};

use super::support::{Seed, Stack};

/// Open every level of the held work tree, one button at a time, as a reviewer would.
fn open_every_level(stack: &Stack) {
    for _ in 0..200 {
        let closed = stack.js("T.count('.held-tree-toggle[aria-expanded=\"false\"]')");
        if closed.as_u64() == Some(0) {
            return;
        }
        let before = stack.js("T.count('.held-tree-node')").as_u64().unwrap_or(0);
        stack.js("document.querySelector('.held-tree-toggle[aria-expanded=\"false\"]').click()");
        // Every level below a row's has at least one node: the count grows once it is drawn.
        stack.wait_for(
            "the level to open",
            &format!("T.count('.held-tree-node') > {before}"),
        );
    }
    panic!("the held work tree did not finish opening");
}

#[test]
fn the_held_work_tree_opens_a_fix_in_the_real_tree_lane_and_folds_again() {
    let stack = Stack::open(Seed::Base);
    stack.wait_for("the export panel", "T.count('.export-blocked') === 1");
    // Folded: one button under the line, no level drawn.
    stack.wait_for("the fold", "T.count('.held-work-fold') === 1");
    assert_eq!(stack.js("T.count('.held-tree-node')").as_u64(), Some(0));
    let fold = stack.text(".held-work-fold");
    assert!(fold.contains("Held work by Fix ("), "{fold}");

    // Its button opens the Areas, and only them.
    stack.click(".held-work-fold", "Held work by Fix");
    stack.wait_for("the Areas", "T.count('.held-tree-area') >= 1");
    assert_eq!(
        stack.js("T.count('.held-tree-fix')").as_u64(),
        Some(0),
        "a level below opens with its own button"
    );
    // The first Area, then its Fixes.
    stack.js("document.querySelector('.held-tree-area > .held-tree-toggle').click()");
    stack.wait_for("the Fixes", "T.count('.held-tree-fix') >= 1");
    stack.wait_for(
        "a Fix with an Open Fix button",
        "T.count('.held-tree-fix > .held-tree-open-fix') >= 1",
    );
    // Each Fix says what it fixes, with its code beside it: never the code alone.
    let unnamed = stack.js("Array.from(document.querySelectorAll('.held-tree-fix')) \
         .filter(f => f.querySelector(':scope > .held-tree-open-fix')) \
         .map(f => f.textContent) \
         .filter(t => /Fix: Fix [0-9a-f]{12}/.test(t) || !/\\([0-9a-f]{12}\\)/.test(t)).length");
    assert_eq!(
        unnamed.as_u64(),
        Some(0),
        "a Fix is listed by its code alone"
    );
    let title = stack.js_string(
        "document.querySelector('.held-tree-fix > .held-tree-open-fix').getAttribute('title')",
    );
    // "Opens its rule group <cause> (<rule>) in Review": the rule group's own label is the cause.
    let group = title
        .strip_prefix("Opens its rule group ")
        .and_then(|t| t.rsplit_once(" (").map(|(cause, _)| cause.to_string()))
        .unwrap_or_else(|| panic!("the Open Fix title names its rule group: {title}"));

    // Open Fix: the real tree lane opens that rule group and puts the cursor on it.
    stack.js("document.querySelector('.held-tree-fix > .held-tree-open-fix').click()");
    stack.wait_for(
        "the Fix's rule group focused in the tree lane",
        &format!(
            "T.has('#camerata-tree-region .tree-node.focused', {})",
            serde_json::to_string(&group).unwrap()
        ),
    );

    // Folding it again removes every level.
    stack.click(".held-work-fold", "Held work by Fix");
    stack.wait_for("the tree folded", "T.count('.held-tree-node') === 0");
    stack.assert_no_model_calls();
}

#[test]
fn an_engine_check_row_in_the_tree_opens_its_card_and_the_tree_goes_away_once_it_is_corrected() {
    let stack = Stack::open(Seed::Clean);
    stack.wait_reads("the Export button", "T.count('.export-clear .btn-run')", 1);
    assert_eq!(
        stack.js("T.count('.held-work-tree')").as_u64(),
        Some(0),
        "nothing is held"
    );
    // Engine Check, card 1: press N, start a correction, then go Next without finishing it. The
    // No is stored uncorrected: one row is held.
    stack.click(".triage-tab", "Engine Check");
    stack.wait_for("the first card", "T.count('.engine-card') === 1");
    stack.click(".engine-card-pos", "");
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    let held_place = stack.text(".engine-card .site-pane-code");
    stack.key("n");
    stack.wait_for(
        "the list of what was wrong",
        "T.count('.engine-wrong') === 1",
    );
    stack.key("2");
    stack.wait_for("the correction form", "T.count('.engine-correction') === 1");
    stack.click(".engine-card-keys button", "Next");
    stack.wait_for(
        "card 2",
        "T.text('.engine-card-pos').startsWith('Card 2 of')",
    );
    stack.wait_for("the export panel", "T.count('.export-blocked') === 1");
    stack.wait_text(".held-work-fold", "Held work by Fix (1)");

    // The tree, opened level by level, lists the one row; its button opens its card.
    stack.click(".held-work-fold", "Held work by Fix");
    stack.wait_for("the Areas", "T.count('.held-tree-area') >= 1");
    open_every_level(&stack);
    stack.wait_for("the row", "T.count('.held-tree-row') === 1");
    stack.js("document.querySelector('.held-tree-row .held-tree-go').click()");
    stack.wait_for(
        "card 1 again",
        "T.text('.engine-card-pos').startsWith('Card 1 of')",
    );
    assert_eq!(stack.text(".engine-card .site-pane-code"), held_place);

    // Correct it: the tree falls with the ruling and goes away with the last held row.
    stack.click(".engine-card button", "Correct it");
    stack.wait_for("the correction form", "T.count('.engine-correction') === 1");
    let current = stack.js_string("T.find('.engine-correction select').value");
    stack.type_into(
        ".engine-correction .queue-reason-input",
        "",
        "this one is a real finding, just a medium one",
    );
    let chosen = if current == "medium" { "low" } else { "medium" };
    stack.js(&format!("(() => {{ const s = T.find('.engine-correction select'); s.value = '{chosen}'; s.dispatchEvent(new Event('change', {{ bubbles: true }})); return s.value; }})()"));
    stack.click(".engine-correction .queue-prompt-commit", "");
    stack.wait_for(
        "the Export button",
        "T.count('.export-clear .btn-run') === 1",
    );
    stack.wait_for("the tree gone", "T.count('.held-work-tree') === 0");
    stack.assert_no_model_calls();
}

/// #917: install `tRowOverFold()`, which lays a copy of a tree lane row over the fold's box as it
/// is when it is called: a node the app listens on (the copy keeps the liveview's
/// `data-dioxus-id`), where a row of the tree lane would sit once the page moved. Every part of a
/// press that reaches it is counted in `window.tRowPresses`.
fn install_row_over_fold(stack: &Stack) {
    assert!(stack.js_bool(
        "(() => { window.tRowPresses = 0; window.tRowOverFold = () => { \
           const fold = document.querySelector('.held-work-fold'); \
           const r = fold.getBoundingClientRect(); \
           const row = document.querySelector('#camerata-tree-region .tree-node[data-dioxus-id]') \
             .cloneNode(true); \
           row.classList.add('t-slid-row'); \
           row.style.cssText = 'position:fixed;overflow:hidden;z-index:2147483647;left:' + \
             r.left + 'px;top:' + r.top + 'px;width:' + r.width + 'px;height:' + r.height + 'px;'; \
           for (const t of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click']) { \
             row.addEventListener(t, () => { window.tRowPresses += 1; }); \
           } \
           document.body.appendChild(row); \
           return fold; \
         }; return true; })()"
    ));
}

/// Open the export panel down to its folded held work tree, ready for the fold's press.
fn open_to_the_fold(stack: &Stack) {
    stack.wait_for("the export panel", "T.count('.export-blocked') === 1");
    stack.wait_for("the fold", "T.count('.held-work-fold') === 1");
    assert_eq!(stack.js("T.count('.held-tree-node')").as_u64(), Some(0));
    install_row_over_fold(stack);
}

/// The message a panic carried.
fn panic_text(e: &(dyn std::any::Any + Send)) -> String {
    e.downcast_ref::<String>()
        .cloned()
        .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_string()))
        .unwrap_or_default()
}

/// The press on the fold went nowhere: no part of it reached the row, and the tree is still
/// folded.
fn assert_nothing_acted(stack: &Stack) {
    // A press that did act would show within a few frames, not at once.
    stack.wait_frames(18);
    assert_eq!(
        stack.js("window.tRowPresses").as_u64(),
        Some(0),
        "a part of the press reached the row over the fold"
    );
    assert_eq!(
        stack.js_string("T.find('.held-work-fold').getAttribute('aria-expanded')"),
        "false",
        "the fold opened"
    );
    assert_eq!(stack.js("T.count('.held-tree-node')").as_u64(), Some(0));
}

#[test]
fn a_fold_the_page_moves_as_the_pointer_arrives_is_pressed_where_it_is_now() {
    let stack = Stack::open(Seed::Base);
    open_to_the_fold(&stack);
    // The flake of #917: between the find and the press the page re-draws, the fold moves down and
    // a tree row slides in where it was. Here the pointer's arrival on the fold does it.
    stack.click_with(".held-work-fold", "Held work by Fix", |s| {
        assert!(s.js_bool(
            "(() => { document.addEventListener('mousemove', () => { \
               const fold = window.tRowOverFold(); \
               fold.closest('.held-work-tree').style.marginTop = \
                 (3 * fold.getBoundingClientRect().height) + 'px'; \
             }, { capture: true, once: true }); return true; })()"
        ));
    });
    // The press followed the fold: it opened, and the row never had any part of the press.
    stack.wait_for("the Areas", "T.count('.held-tree-area') >= 1");
    assert_eq!(stack.js("T.count('.t-slid-row')").as_u64(), Some(1));
    assert_eq!(stack.js("window.tRowPresses").as_u64(), Some(0));
    stack.assert_no_model_calls();
}

#[test]
fn a_fold_under_a_tree_row_is_never_pressed_and_the_failure_names_the_row() {
    let stack = Stack::open(Seed::Base);
    open_to_the_fold(&stack);
    // A tree row lies over the fold and stays: a press at the fold would land on the row.
    let refused = catch_unwind(AssertUnwindSafe(|| {
        stack.click_with(".held-work-fold", "Held work by Fix", |s| {
            assert!(s.js_bool("!!window.tRowOverFold()"));
        });
    }))
    .expect_err("a covered fold was pressed");
    let text = panic_text(refused.as_ref());
    assert!(
        text.contains("the press on .held-work-fold \"Held work by Fix\" was not made")
            && text.contains("tree-node")
            && text.contains("a node the app listens on")
            && text.contains("is on top of it"),
        "{text}"
    );
    assert_nothing_acted(&stack);
}

#[test]
fn a_tree_row_that_slides_under_the_press_while_it_is_down_never_gets_it() {
    let stack = Stack::open(Seed::Base);
    open_to_the_fold(&stack);
    // The page holds still until the press goes down on the fold; then a tree row slides over it,
    // so the release and the click would land on the row. The page stops both before the app's
    // listeners (the row's own included) see them, and the test fails, naming the row.
    let refused = catch_unwind(AssertUnwindSafe(|| {
        stack.click_with(".held-work-fold", "Held work by Fix", |s| {
            assert!(s.js_bool(
                "(() => { document.addEventListener('pointerdown', () => window.tRowOverFold(), \
                   { capture: true, once: true }); return true; })()"
            ));
        });
    }))
    .expect_err("a press that slid onto a row went on");
    let text = panic_text(refused.as_ref());
    assert!(
        text.contains("the press on .held-work-fold \"Held work by Fix\" would have landed on")
            && text.contains("tree-node")
            && text.contains("a node the app listens on")
            && text.contains("stopped before the app saw it"),
        "{text}"
    );
    assert_nothing_acted(&stack);
}
