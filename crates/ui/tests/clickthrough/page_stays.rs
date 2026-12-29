//! What the tester of the one table ran into around the table (#1624): the page that moved under
//! the pointer, the keys that were gone after a press, a second click that decided the next row,
//! and doors that did not lead to where they said.

use std::path::Path;

use camerata_server::inspections::InspectionEntry;
use serde_json::Value;

use super::review_queue_parity::{pick_order, wait_flat};
use super::support::{js_str, Seed, Stack};

const REGION: &str = "document.getElementById('camerata-tree-region')";
pub(super) const FOCUSED: &str =
    "document.querySelector('.site-row.focused .site-loc')?.dataset.site";
pub(super) const CONFIRM: &str = "#site-detail-decide-confirmed";

/// Edit the latest stored inspection before the server reads it.
fn edit_inspection(data_dir: &Path, edit: impl Fn(&mut camerata_server::onboard::ScanReport)) {
    let dir = data_dir.join("camerata/inspections");
    let path = std::fs::read_dir(&dir)
        .expect("the inspections folder")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "json"))
        .expect("the inspection file");
    let mut file: Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("readable")).expect("json");
    let last = file["entries"]
        .as_array_mut()
        .and_then(|e| e.last_mut())
        .expect("the latest inspection");
    let mut inspection: InspectionEntry =
        serde_json::from_value(last.clone()).expect("an inspection entry");
    edit(&mut inspection.report);
    *last = serde_json::to_value(&inspection).expect("json");
    std::fs::write(&path, file.to_string()).expect("writable");
}

pub(super) fn flat(stack: &Stack) {
    pick_order(stack, "flat");
    wait_flat(stack);
}

fn px(stack: &Stack, what: &str) -> f64 {
    stack.js(what).as_f64().unwrap_or(f64::NAN)
}

/// Mark the first row under the filter that is on whose pane has the buttons of a decision, and
/// that is not of the rule `but_not`.
pub(super) fn mark_a_row_to_decide(stack: &Stack, but_not: &str) -> String {
    let rows = stack.js_string(&format!(
        "T.all('.site-row').filter(r => !r.textContent.includes({})) \
           .map(r => r.querySelector('.site-loc').dataset.site).join(' ')",
        js_str(but_not)
    ));
    rows.split(' ')
        .find(|row| {
            stack.click(&format!(".site-loc[data-site='{row}']"), "");
            stack.wait_for(
                "the row marked, and the pane about it",
                &format!(
                    "{FOCUSED} === {} && T.count('.tree-right .site-detail-actions') === 1",
                    js_str(row)
                ),
            );
            stack.wait_frames(10);
            stack.js_bool(&format!("T.count('{CONFIRM}') === 1"))
        })
        .expect("a row that can be decided")
        .to_string()
}

#[test]
fn a_form_that_closes_and_a_press_on_a_decision_leave_the_page_and_the_keys_where_they_are() {
    let stack = Stack::open(Seed::Base);
    stack.set_window(1280, 640);
    flat(&stack);
    stack.click("[data-tab='unresolved']", "");
    stack.wait_for(
        "the unresolved rows",
        "T.count('.review-tab.active[data-tab=\"unresolved\"]') === 1",
    );
    let row = mark_a_row_to_decide(&stack, SPLIT);
    stack.click("#site-detail-decide-ignored", "Ignored");
    stack.wait_for("the reason form", "T.count('.queue-prompt-cancel') === 1");

    // The table's buttons above the edge of the window, as when one reads the pane.
    stack.js(&format!(
        "(() => {{ let s = {REGION}.parentElement; \
         while (s && !(s.scrollHeight > s.clientHeight + 5 && /auto|scroll/.test(getComputedStyle(s).overflowY))) \
           s = s.parentElement; \
         s = s || document.scrollingElement; \
         s.scrollTop += {REGION}.getBoundingClientRect().top + 120; return 1; }})()"
    ));
    stack.wait_frames(10);
    let top = format!("{REGION}.getBoundingClientRect().top");
    let before = px(&stack, &top);
    assert!(before < -20.0, "the page is scrolled: {before}");
    stack.js("document.querySelector('.queue-prompt-cancel').click()");
    stack.wait_for("the form closed", "T.count('.queue-prompt-cancel') === 0");
    stack.wait_frames(30);
    let after = px(&stack, &top);
    assert!(
        (after - before).abs() <= 2.0,
        "Cancel moved the page from {before} to {after}"
    );
    stack.wait_for("the keys at the table", "T.has('.pane-keys.armed', '')");

    // The second click of a double click comes when the next row is under the pointer.
    stack.js(&format!(
        "document.querySelector('{CONFIRM}').dispatchEvent(\
         new MouseEvent('click', {{ bubbles: true, cancelable: true, detail: 2 }}))"
    ));
    stack.wait_frames(30);
    assert!(
        stack.js_bool(&format!("{FOCUSED} === {}", js_str(&row))),
        "a second click decides nothing"
    );

    // One click decides, the next row comes up by itself, and the keys are still the table's.
    stack.click(CONFIRM, "Confirmed");
    stack.wait_for(
        "the next row marked",
        &format!(
            "T.count({}) === 0 && !!{FOCUSED} && T.has('.pane-keys.armed', '')",
            js_str(&format!(".site-loc[data-site='{row}']"))
        ),
    );
    stack.look_at_the_next_row();
    let next = stack.js_string(FOCUSED);
    stack.key("ArrowDown");
    stack.wait_for(
        "Down moves the mark after a press with the mouse",
        &format!("!!{FOCUSED} && {FOCUSED} !== {}", js_str(&next)),
    );
    stack.assert_no_model_calls();
}

/// The rule the split-out row is of: one the seed's rows do not have at that place.
pub(super) const SPLIT: &str = "ARCH-NO-SECRETS-IN-URL-1";

#[test]
fn a_ruling_that_gives_another_finding_a_row_says_so_and_leads_there() {
    let stack = Stack::open_prepared(Seed::Base, |data| {
        edit_inspection(data, |report| {
            // Every plain row carries another rule's finding, so whichever comes first will do.
            for f in &mut report.findings {
                f.also_matches = vec![SPLIT.to_string()];
            }
        });
    });
    flat(&stack);
    stack.click("[data-tab='unresolved']", "");
    stack.wait_for(
        "the unresolved rows",
        "T.count('.review-tab.active[data-tab=\"unresolved\"]') === 1",
    );
    // The rows that were ruled out before have theirs already.
    mark_a_row_to_decide(&stack, SPLIT);
    assert_eq!(stack.js("T.count('[data-control=\"left-open\"]')"), 0);
    stack.click("#site-detail-decide-false-positive", "False positive");
    stack.wait_for("the reason form", "T.count('.queue-reason-input') > 0");
    stack.type_into(".queue-reason-input", "", "the input is a constant");
    stack.read_the_plan();
    stack.key("Enter");
    stack.wait_for(
        "that another finding is open now",
        &format!("T.has('[data-control=\"left-open\"]', '{SPLIT} at ')"),
    );
    stack.click("[data-control='left-open-go']", "Go to it");
    stack.wait_for(
        "that row marked, held from the export",
        &format!(
            "T.has('.site-detail', 'split out of a ruled-out problem, no decision') \
             && T.has('.tree-right', '{SPLIT}') && T.count('.site-row.focused.row-held') === 1"
        ),
    );
    stack.wait_for("said once", "T.count('[data-control=\"left-open\"]') === 0");
    stack.assert_no_model_calls();
}

/// The marked row is on the screen, and the table's buttons with it.
const IN_WINDOW: &str = "(() => { const r = document.querySelector('.site-row.focused'); \
    if (!r) return false; const at = r.getBoundingClientRect(); \
    const region = document.getElementById('camerata-tree-region').getBoundingClientRect(); \
    return at.top >= 0 && at.bottom <= innerHeight && region.top > -5 && region.top < 200; })()";

#[test]
fn open_review_goes_to_the_row_also_when_it_is_marked_already() {
    let stack = Stack::open(Seed::Base);
    stack.set_window(1280, 800);
    for time in ["the first time", "with the row marked already"] {
        stack.wait_for(
            "the export box",
            "T.count('.export-blocked .export-open-review') === 1",
        );
        stack.js("document.querySelector('.export-open-review').scrollIntoView({ block: 'end' })");
        stack.wait_frames(10);
        assert!(!stack.js_bool(IN_WINDOW), "{time}: the table is far above");
        stack.click(".export-blocked .export-open-review", "Open Review");
        stack.wait_for(
            &format!("{time}: the held row in sight and the keys at the table"),
            &format!(
                "{IN_WINDOW} && T.count('.site-row.focused.row-held') === 1 \
                 && T.has('.pane-keys.armed', '')"
            ),
        );
    }
    stack.assert_no_model_calls();
}

#[test]
fn a_press_on_the_headline_of_a_carried_row_opens_that_row_and_keeps_the_search() {
    let stack = Stack::open(Seed::Base);
    flat(&stack);
    stack.wait_for("a carried row", "T.count('.site-row.row-carried') > 0");
    let row =
        stack.js_string("document.querySelector('.site-row.row-carried .site-loc').dataset.site");
    let file = stack.js_string(
        "document.querySelector('.site-row.row-carried .site-loc').textContent.trim().split(':')[0].split('/').pop()",
    );
    stack.type_into(".review-search", "", &file);
    stack.wait_for(
        "the search on",
        &format!(
            "document.querySelector('.review-search').value === {} \
             && T.count('.site-row.row-carried .carried-pointer') > 0",
            js_str(&file)
        ),
    );
    stack.click(".site-row.row-carried .carried-pointer", "");
    stack.wait_for(
        "the row itself in hand",
        &format!(
            "{FOCUSED} === {} && T.has('.site-detail .site-detail-carried-by', 'Carried by')",
            js_str(&row)
        ),
    );
    assert_eq!(
        stack.js_string("document.querySelector('.review-search').value"),
        file,
        "the search is kept"
    );
    stack.assert_no_model_calls();
}

#[test]
fn a_package_is_not_written_into_the_repository_without_a_yes() {
    let stack = Stack::open(Seed::Clean);
    // The clone that the project is linked to.
    let code = stack.clone.clone();
    let ours = stack.data.path().join("packages");
    std::fs::create_dir_all(&ours).expect("a folder");
    let asked = "T.has('[data-control=\"package-in-repository\"]', 'inside the repository')";
    let export = |saves: &[&Path]| {
        stack.script_platform(&serde_json::json!({ "saves": saves }));
        stack.click(".export-clear .btn-run", "Export product");
    };

    // One Return in the folder the dialog opened in.
    let (in_code, in_ours) = (code.join("package.zip"), ours.join("package.zip"));
    // "Choose another folder", and then Cancel: the finished package still waits for its place.
    let calls = stack.platform_calls().len();
    export(&[&in_code]);
    stack.wait_for("the question", asked);
    let saves = |more: usize| {
        let all = stack.platform_calls();
        all[calls..]
            .iter()
            .filter(|c| c["call"] == "save_file")
            .count()
            == more
    };
    assert!(saves(1), "{:?}", stack.platform_calls());
    stack.click(
        "[data-control='package-other-folder']",
        "Choose another folder",
    );
    stack.wait_on_state(
        "the dialog cancelled",
        || saves(2),
        || format!("{:?}", stack.platform_calls()),
    );
    stack.wait_frames(30);
    assert!(stack.js_bool(asked), "the question is still there");
    export(&[&in_code, &in_ours]);
    stack.wait_for("the question", asked);
    assert!(!in_code.exists(), "nothing is written yet");
    stack.click(
        "[data-control='package-other-folder']",
        "Choose another folder",
    );
    stack.wait_for(
        "saved in the other folder, and the question gone",
        "T.has('.toast-msg', 'Product export saved.') \
         && T.count('[data-control=\"package-in-repository\"]') === 0",
    );
    assert!(in_ours.exists() && !in_code.exists());

    // The next dialog opens there, and a yes writes into the repository after all.
    let calls = stack.platform_calls().len();
    export(&[&in_code]);
    stack.wait_for("the question again", asked);
    let save = stack.wait_for_platform_call("the save dialog", calls, "save_file");
    assert_eq!(save["folder"].as_str(), ours.to_str(), "{save}");
    assert_eq!(save["held"], true, "{save}");
    stack.click("[data-control='package-save-here']", "Save it here");
    stack.wait_for(
        "the question answered",
        "T.count('[data-control=\"package-in-repository\"]') === 0",
    );
    assert!(std::fs::read(&in_code)
        .expect("the package")
        .starts_with(b"PK"));
    stack.assert_no_model_calls();
}
