//! "Depends on a check", the first step: the form opens filled in, Save writes the check, the
//! severity and the Confirmed, one Undo takes back all of them, and the package carries the text
//! with the row counted once. "Use in Detail" puts a reviewer's note into the ordinary edit form.

use std::time::Duration;

use serde_json::Value;

use super::framework_refs::zip_json;
use super::support::{self, Seed, Stack};
use super::{export_zip, open_site, place_of, workbook_text, Model};

const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";

/// The records in force of one store on the row with `key`.
fn live(stack: &Stack, kind: &str, key: &str, gone: &str) -> Vec<Value> {
    support::get_json(&format!("{}/{kind}", stack.api))[kind]
        .as_array()
        .expect("the records")
        .iter()
        .filter(|r| r["key"] == key && r[gone].is_null())
        .cloned()
        .collect()
}

fn texts(stack: &Stack, key: &str) -> Vec<Value> {
    live(stack, "edits", key, "discarded_at")
}

fn decisions(stack: &Stack, key: &str) -> Vec<Value> {
    live(stack, "decisions", key, "revoked_at")
}

#[test]
fn a_check_is_written_undone_as_one_and_written_again_into_the_package() {
    let model = Model::load();
    let stack = Stack::open(Seed::Clean);
    let place = place_of(&model, "sql-05");
    open_site(&stack, "cat:security", RULE, &place);
    let key = key_at(&stack, model.site("sql-05"));
    let texts_before = texts(&stack, &key);
    assert_eq!(
        decisions(&stack, &key),
        Vec::<Value>::new(),
        "sql-05 starts undecided"
    );

    // D opens the form, filled in and marked as a proposal. Esc closes it and saves nothing.
    stack.key("d");
    stack.wait_text(".site-detail-check-form", "Proposed, please read");
    stack.click(".site-detail-check-form button", "Cancel");
    stack.wait_for("the form to go", "T.count('.site-detail-check-form') === 0");
    assert_eq!(texts(&stack, &key), texts_before);

    // The button opens it too. A ready question fills it, the answers stay.
    stack.click("[data-control='site-detail-depends-on-check']", "");
    stack.click(
        ".site-detail-check-ready button",
        "What can this value hold?",
    );
    stack.wait_for(
        "the ready question in the form",
        "document.querySelector('#check-how').value.startsWith('Look at every place')",
    );
    stack.type_into(
        "#check-what",
        "",
        "Can a caller choose the name of the table?",
    );
    stack.wait_for(
        "the question as typed",
        "document.querySelector('#check-what').value === 'Can a caller choose the name of the table?'",
    );
    stack.click(".site-detail-check-form .queue-prompt-commit", "Save");
    stack.wait_text(".site-detail-undo", "until it is checked.");
    let written = texts(&stack, &key);
    assert!(written.len() > texts_before.len(), "{written:?}");
    let now = decisions(&stack, &key);
    assert_eq!(now.len(), 1, "{now:?}");
    assert_eq!(now[0]["state"], "confirmed", "{now:?}");

    // One Undo takes back all of it.
    stack.click(".site-detail-undo button", "Undo");
    stack.wait_text(".site-detail-undo", "Undone.");
    assert_eq!(texts(&stack, &key), texts_before);
    assert_eq!(decisions(&stack, &key), Vec::<Value>::new());

    // Written again, it goes out: the text in the workbook, the row counted once.
    stack.click("[data-control='site-detail-depends-on-check']", "");
    stack.click(
        ".site-detail-check-ready button",
        "What can this value hold?",
    );
    stack.click(".site-detail-check-form .queue-prompt-commit", "Save");
    stack.wait_text(".site-detail-undo", "until it is checked.");
    let zip = export_zip(&stack);
    let sheets = workbook_text(&zip);
    let text = "Look at every place that sets this value and list what it can hold.";
    assert!(sheets.contains("Check this first: What can this value hold?"));
    assert!(sheets.contains("Until this is checked, we rate it "));
    assert!(sheets.contains(text));
    // One row holds it, and that row is counted once: the package has as many problems as before.
    let data = zip_json(&zip, "json/inspection.json").to_string();
    assert_eq!(data.matches("Check this first: ").count(), 1);
    assert_eq!(decisions(&stack, &key).len(), 1);
    stack.assert_no_model_calls();
}

/// The key of the row a fixture site became.
fn key_at(stack: &Stack, site: &Value) -> String {
    let page = support::get_json(&format!(
        "{}/review/sites?node=sub:{RULE}/0&limit=500",
        stack.api
    ));
    page["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|r| r["path"] == site["path"] && r["line"] == site["line"])
        .and_then(|r| r["site_key"].as_str())
        .unwrap_or_else(|| panic!("no row for {site}"))
        .to_string()
}

#[test]
fn a_note_is_put_into_the_detail_only_when_the_reviewer_commits_it() {
    let model = Model::load();
    let stack = Stack::open(Seed::Clean);
    open_site(&stack, "cat:security", RULE, &place_of(&model, "sql-01"));
    let before = stack.store("edits");
    let button = ".site-detail [data-control='site-detail-use-note']";
    stack.wait_for(
        "a note to use",
        &format!("T.count({}) > 0", support::js_str(button)),
    );
    stack.click(button, "");
    stack.wait_text(".site-detail-form .rule-modal-label", "Edit the detail");
    let shown = stack.js_string("document.querySelector('.site-detail-form textarea').value");
    assert!(
        shown.ends_with("\n\nthe id comes straight from the request path"),
        "the note stands below the text: {shown}"
    );
    assert_eq!(stack.store("edits"), before);
    stack.click(".site-detail-form .queue-prompt-commit", "");
    stack.wait_text(".site-detail-undo", "Detail edited.");
    let edits = stack.store("edits");
    let last = edits["edits"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["new"].as_str().unwrap(), shown, "{last}");
    assert_eq!(last["reason"], "Taken from a reviewer's note", "{last}");
}

const OPEN_CHECK: &str = "[data-control='site-detail-depends-on-check']";
const SAVE: &str = ".site-detail-check-form .queue-prompt-commit";

/// The server stores the Detail and its answer is lost, with the server gone after it: the form
/// says that a part may be saved. When the server is back, the form opens with the check that
/// stands.
#[test]
fn a_save_whose_answer_is_lost_says_what_may_be_saved() {
    let model = Model::load();
    let stack = Stack::open(Seed::Clean);
    open_site(&stack, "cat:security", RULE, &place_of(&model, "sql-05"));
    let key = key_at(&stack, model.site("sql-05"));
    let before = texts(&stack, &key).len();
    stack.click(OPEN_CHECK, "");
    stack.type_into("#check-what", "", "Can a caller choose the table?");
    stack.lose_answer("/edits");
    stack.click(SAVE, "Save");
    stack.wait_text(".site-detail-check-form", "Look at the edits of this row");
    stack.server_away(false);
    assert_eq!(
        texts(&stack, &key).len(),
        before + 1,
        "the Detail is stored"
    );
    assert_eq!(decisions(&stack, &key), Vec::<Value>::new());
    stack.reload();
    open_site(&stack, "cat:security", RULE, &place_of(&model, "sql-05"));
    stack.click(OPEN_CHECK, "");
    stack.wait_text(".site-detail-check-form", "The check this row has now.");
    let what = "document.querySelector('#check-what').value";
    assert_eq!(stack.js_string(what), "Can a caller choose the table?");
}

/// How long the decision is held: longer than the steps in between take on a busy machine.
const HELD: Duration = Duration::from_secs(25);

/// The Save of one row ends while the check of the next is typed: the form and the keyboard stay.
/// Add and Remove hand the keyboard to the next field.
#[test]
fn the_next_rows_form_stays_when_a_save_ends_late() {
    let model = Model::load();
    let stack = Stack::open_holding(Seed::Clean, "/decisions", HELD);
    open_site(&stack, "cat:security", RULE, &place_of(&model, "sql-05"));
    let key = key_at(&stack, model.site("sql-05"));
    let mark = stack.mark();
    stack.click(OPEN_CHECK, "");
    stack.click(SAVE, "Save");
    let next = place_of(&model, "sql-01");
    stack.click(".site-row .col-loc", &next);
    stack.wait_for(
        "the next row's detail",
        &format!(
            "T.has('.site-detail .site-detail-where', {})",
            support::js_str(&next)
        ),
    );
    stack.click(OPEN_CHECK, "");
    stack.click("[data-control='check-add-answer']", "");
    let on = |id: &str| format!("document.activeElement.id === '{id}'");
    stack.wait_for("the new answer has the keyboard", &on("check-answer-2"));
    stack.click("[data-control='check-remove-2']", "");
    stack.wait_for("the last answer has the keyboard", &on("check-answer-1"));
    stack.type_into("#check-what", "", "Half a question");
    let sent = stack.requests_since(mark);
    let arrived = |r: &support::Req| r.method == "POST" && r.path().ends_with("/decisions");
    assert!(
        !sent.iter().any(arrived),
        "the decision is still on its way"
    );
    stack.wait_for_within(
        "the undo of the first row's check",
        "T.has('.site-detail-undo', 'until it is checked.')",
        HELD * 3,
    );
    assert_eq!(decisions(&stack, &key).len(), 1);
    assert_eq!(
        stack.js_string("document.querySelector('#check-what').value"),
        "Half a question"
    );
    assert!(stack.js_bool(&on("check-what")), "the keyboard stays");
}
