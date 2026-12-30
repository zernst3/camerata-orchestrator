//! "Depends on a check": the form opens filled in, Save writes the check, the severity and the
//! Confirmed, one Undo takes back all of them, the row carries its mark until the answer is in, and
//! the package says what to check with the row counted once. One question covers a rule group too.
//! "Use in Detail" puts a reviewer's note into the ordinary edit form.

use std::time::Duration;

use serde_json::Value;

use super::framework_refs::{zip_file, zip_json};
use super::support::{self, Seed, Stack};
use super::{export_zip, open_site, open_subgroup, place_of, workbook_text, Model};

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

/// Every check in force. No screen lists them alone, so the test reads the file.
fn all_checks(stack: &Stack) -> Vec<Value> {
    let file = stack.try_store("checks").unwrap_or_default();
    let rows = file["checks"].as_array().cloned().unwrap_or_default();
    rows.into_iter()
        .filter(|c| c["taken_back_at"].is_null())
        .collect()
}

/// The ones on the row with `key`.
fn checks(stack: &Stack, key: &str) -> Vec<Value> {
    let mut all = all_checks(stack);
    all.retain(|c| c["key"] == key);
    all
}

const SAVE: &str = ".site-detail-check-form .queue-prompt-commit";
const FILTER: &str = ".review-chips .review-chip";

/// Open the form on the row in hand with the ready question about a value.
fn open_form(stack: &Stack) {
    stack.click("[data-control='site-detail-depends-on-check']", "");
    stack.click(
        ".site-detail-check-ready button",
        "What can this value hold?",
    );
    stack.wait_for(
        "the ready question in the form",
        "document.querySelector('#check-how').value.startsWith('Look at every place')",
    );
}

#[test]
fn a_check_is_written_undone_as_one_answered_and_said_in_the_package() {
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
    assert_eq!(checks(&stack, &key), Vec::<Value>::new());

    // The button opens it too. A ready question fills it, the answers stay.
    open_form(&stack);
    stack.type_into(
        "#check-what",
        "",
        "Can a caller choose the name of the table?",
    );
    stack.wait_for(
        "the question as typed",
        "document.querySelector('#check-what').value === 'Can a caller choose the name of the table?'",
    );
    stack.click(SAVE, "Save");
    stack.wait_text(".site-detail-undo", "until it is checked.");
    assert_eq!(checks(&stack, &key).len(), 1);
    let now = decisions(&stack, &key);
    assert_eq!(now.len(), 1, "{now:?}");
    assert_eq!(now[0]["state"], "confirmed", "{now:?}");
    // The row says so, in the pane and with its mark.
    stack.wait_text(
        "[data-control='site-detail-row-check']",
        "Can a caller choose the name of the table?",
    );
    stack.wait_for("the mark", "T.has('.site-row .mark-check', 'Check open')");

    // One Undo takes back all of it.
    stack.click(".site-detail-undo button", "Undo");
    stack.wait_text(".site-detail-undo", "Undone.");
    assert_eq!(checks(&stack, &key), Vec::<Value>::new());
    assert_eq!(texts(&stack, &key), texts_before);
    assert_eq!(decisions(&stack, &key), Vec::<Value>::new());
    stack.wait_for("the mark to go", "T.count('.site-row .mark-check') === 0");

    // Written again, it goes out: its own columns in the workbook, the row counted once.
    open_form(&stack);
    stack.click(SAVE, "Save");
    stack.wait_text(".site-detail-undo", "until it is checked.");
    stack.wait_text(".export-open-checks", "1 finding depends on a check.");
    let zip = export_zip(&stack);
    let sheets = workbook_text(&zip);
    for text in [
        "Check first",
        "What the answer changes",
        "Problems that depend on a check",
        "What can this value hold?",
        "Look at every place that sets this value and list what it can hold.",
        "Confirmed, depends on a check",
    ] {
        assert!(sheets.contains(text), "{text}");
    }
    let tickets = zip_file(&zip, "csv/tickets.csv");
    for text in [
        "Check this first: What can this value hold?",
        "Until this is checked, we rate it ",
    ] {
        assert!(tickets.contains(text), "{text}: {tickets}");
    }
    let data = zip_json(&zip, "json/inspection.json");
    let holding = data["findings"].as_array().unwrap().iter();
    assert_eq!(holding.filter(|f| f.get("check").is_some()).count(), 1);
    assert_eq!(data["counts"]["problems"]["depend_on_a_check"], 1);

    // The link of the export panel leaves the rows with an open check in the table.
    stack.click("[data-control='export-open-checks']", "");
    stack.wait_for(
        "the filter",
        "T.has('.review-chip.active', 'Check open') && T.count('.site-row') === 1",
    );
    let answer = || {
        stack.click(".site-row .col-loc", &place);
        stack.click("[data-control='check-record-answer']", "");
        stack.click("[data-control='check-answer-0']", "");
        stack.type_into("#check-answer-who", "", "The team of the service");
        stack.click(SAVE, "Save");
        stack.wait_text(".site-detail-undo", "Checked.");
    };

    // The answer: a pick and a name. The row leaves the filter; its Undo stays and brings it back.
    answer();
    stack.wait_for("the row to go", "T.count('.site-row') === 0");
    stack.click(".site-detail-undo button", "Undo");
    // "Undone." goes when the pane is on the row again, so the row and the store say it here.
    stack.wait_for("the row to be back", "T.count('.site-row') === 1");
    let back = checks(&stack, &key);
    let given = back[0]["answers_given"].as_array().expect("answers");
    assert!(
        given.iter().all(|g| g.get("taken_back_at").is_some()),
        "{back:?}"
    );

    // Answered for good, the check is closed and the row keeps its Confirmed.
    answer();
    let answered = checks(&stack, &key);
    let given = answered[0]["answers_given"].as_array().expect("answers");
    let in_force = |g: &&Value| g.get("taken_back_at").is_none();
    let given: Vec<&Value> = given.iter().filter(in_force).collect();
    assert_eq!(given.len(), 1, "{answered:?}");
    assert_eq!(given[0]["said_by"], "The team of the service");
    stack.wait_for(
        "nothing to check any more",
        "T.count('.export-open-checks') === 0",
    );
    stack.click(FILTER, "Check open");
    assert_eq!(decisions(&stack, &key).len(), 1);
    stack.assert_no_model_calls();
}

#[test]
fn one_question_covers_a_rule_group_and_one_undo_takes_it_back() {
    let stack = Stack::open(Seed::Base);
    let subgroup = format!("sub:{RULE}/0");
    open_subgroup(
        &stack,
        "cat:security",
        &format!("rule:{RULE}"),
        &subgroup,
        1,
    );
    stack.click(
        &format!(
            ".tree-node[data-node=\"{}\"] .tree-label",
            super::token(&subgroup)
        ),
        "",
    );
    stack.key("d");
    stack.wait_text(".tree-right .site-detail-check-form", "Depends on a check");
    stack.wait_text(".tree-right .site-detail-check-form", "This writes");
    stack.click(SAVE, "Save");
    stack.wait_for("the undo bar", "T.has('.tree-undo-dock', 'Undo')");
    let covered = all_checks(&stack).len();
    assert!(covered > 1, "{covered}");
    stack.wait_for("the mark", "T.has('.site-row .mark-check', 'Check open')");
    stack.click(".tree-undo-dock button", "Undo");
    stack.wait_text(".tree-undo-dock", "Undone.");
    assert!(all_checks(&stack).is_empty());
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

/// The server stores the check and its answer is lost, with the server gone after it: the form says
/// that it may be saved. When the server is back, the row shows it and the form opens with it.
#[test]
fn a_save_whose_answer_is_lost_says_what_may_be_saved() {
    let model = Model::load();
    let stack = Stack::open(Seed::Clean);
    open_site(&stack, "cat:security", RULE, &place_of(&model, "sql-05"));
    let key = key_at(&stack, model.site("sql-05"));
    stack.click(OPEN_CHECK, "");
    stack.type_into("#check-what", "", "Can a caller choose the table?");
    stack.lose_answer("/checks");
    stack.click(SAVE, "Save");
    stack.wait_text(".site-detail-check-form", "It may be saved all the same.");
    stack.server_away(false);
    assert_eq!(checks(&stack, &key).len(), 1, "the check is stored");
    stack.reload();
    open_site(&stack, "cat:security", RULE, &place_of(&model, "sql-05"));
    stack.wait_text(
        "[data-control='site-detail-row-check']",
        "choose the table?",
    );
    stack.click(OPEN_CHECK, "");
    stack.wait_text(".site-detail-check-form", "The check this row has now.");
    let what = "document.querySelector('#check-what').value";
    assert_eq!(stack.js_string(what), "Can a caller choose the table?");
}

/// How long the Save is held: longer than the steps in between take on a busy machine.
const HELD: Duration = Duration::from_secs(25);

/// The Save of one row ends while the check of the next is typed: the form and the keyboard stay.
/// Add and Remove hand the keyboard to the next field.
#[test]
fn the_next_rows_form_stays_when_a_save_ends_late() {
    let model = Model::load();
    let stack = Stack::open_holding(Seed::Clean, "/checks", HELD);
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
    let arrived = |r: &support::Req| r.method == "POST" && r.path().ends_with("/checks");
    assert!(!sent.iter().any(arrived), "the Save is still on its way");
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

    // Half a question waits on its row while another one is read. Cancel ends it.
    let question = "(document.querySelector('#check-what')?.value ?? '')";
    let go_to = |place: &str| {
        stack.click(".site-row .col-loc", place);
        let where_ = support::js_str(place);
        stack.wait_for(
            "the detail of the row",
            &format!("T.has('.site-detail .site-detail-where', {where_}) && !document.querySelector('#check-what')"),
        );
    };
    go_to(&place_of(&model, "sql-05"));
    go_to(&next);
    stack.click(OPEN_CHECK, "");
    stack.wait_for(
        "half a question is back",
        &format!("{question} === 'Half a question'"),
    );
    // `E` takes the pane from the table: the question waits then too.
    stack.click(".site-row .col-loc", &next);
    stack.key("e");
    stack.wait_for(
        "the pane asks for a letter",
        "!document.querySelector('#check-what')",
    );
    stack.click(OPEN_CHECK, "");
    stack.wait_for(
        "half a question is back after E",
        &format!("{question} === 'Half a question'"),
    );
    stack.click("[data-control='site-detail-cancel']", "Cancel");
    stack.wait_for(
        "the form is closed",
        "!document.querySelector('#check-what')",
    );
    stack.click(OPEN_CHECK, "");
    stack.wait_for(
        "the form is open",
        "!!document.querySelector('#check-what')",
    );
    assert_ne!(stack.js_string(question), "Half a question");
}
