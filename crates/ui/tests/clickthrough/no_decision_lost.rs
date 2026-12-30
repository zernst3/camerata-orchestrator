//! No decision is lost (#1713, #1805), clicked through in the whole app. Another window decides rows
//! this one still shows as it read them: its decision stays, the screen names the row and what it is
//! now, and the reviewer can decide again. A decision the server does not take stays on the screen
//! and is stored later, a merge or a group's too.
//!
//! The other window is a request to the same server, as its own screen sends one.

use serde_json::{json, Value};

use super::inspection_history::{open_project_start_over, open_row, SAVED_INSPECTIONS};
use super::one_table::reach;
use super::queue_replaced::latest_inspection;
use super::queue_store::{screen_says, NOT_STORED};
use super::support::{get_json, js_str, post_json, Req, Seed, SeededProject, Stack};
use super::{finish_export, node_path_of, open_subgroup, start_export, token, LIVE_DOCK_UNDO};

pub(super) const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
pub(super) const FILE: &str = "src/orders/export.rs";
pub(super) const LINE: u64 = 31;
const GROUP_REASON: &str = "one fix for every one of them";
/// A row of the same group that a decision on the group covers (`FILE` is an outlier in it).
pub(super) const COVERED: &str = "src/reports/weekly.rs";

const SAVED: Seed = Seed::Base.then(save_the_inspection);
/// Every row that holds an export is decided, and the row in `COVERED` is not.
pub(super) const ALMOST_DECIDED: Seed = Seed::Clean.then(save_with_one_row_undecided);
const MERGED: Seed = Seed::Base.then(save_with_the_row_merged);
const RULED_OUT: Seed = Seed::Base.then(save_with_the_row_ruled_out);

pub(super) fn save_the_inspection(project: &SeededProject) {
    let report = latest_inspection(project);
    let draft = json!({ "scan": report, "audit": report });
    project.post(&project.draft_path(), &draft);
}

pub(super) fn save_with_one_row_undecided(project: &SeededProject) {
    let of_project = format!("/api/projects/{}/decisions", project.project);
    project.post(
        &of_project,
        &json!({ "migrated_from_draft": true, "dispositions": {} }),
    );
    save_the_inspection(project);
    let held = get_json(&format!("{}/decisions", project.api));
    let of_the_row = |d: &&Value| {
        let key = d["key"].as_str().unwrap_or_default();
        key.split('\0').nth(1) == Some(COVERED) && d["revoked_at"].is_null()
    };
    let decided = held["decisions"].as_array().expect("decisions");
    let row = decided.iter().find(of_the_row).expect("its decision");
    let id = row["id"].as_str().expect("an id");
    project.post(
        &format!("{of_project}/{id}/revoke"),
        &json!({ "whole_row": true }),
    );
}

fn save_with_the_row_merged(project: &SeededProject) {
    save_the_inspection(project);
    let report = latest_inspection(project);
    let findings = report["findings"].as_array().expect("findings");
    let on_the_row = |f: &&Value| f["path"] == FILE && f["line"] == LINE;
    let row = findings.iter().find(on_the_row).expect("the row");
    let other = |f: &&Value| f["rule_id"] == RULE && !on_the_row(f);
    let target = findings.iter().find(other).expect("another row");
    let merge = json!({
        "scope": "site", "key": row["site_key"], "reason": "same cause",
        "state": { "merged_into": target["site_key"] },
    });
    project.post(
        &format!("/api/projects/{}/decisions", project.project),
        &merge,
    );
}

fn save_with_the_row_ruled_out(project: &SeededProject) {
    save_the_inspection(project);
    let report = latest_inspection(project);
    let findings = report["findings"].as_array().expect("findings");
    let on_the_row = |f: &&Value| f["path"] == FILE && f["line"] == LINE;
    let row = findings.iter().find(on_the_row).expect("the row");
    project.post(
        &format!("/api/projects/{}/decisions", project.project),
        &json!({ "scope": "site", "key": row["site_key"], "state": "false_positive",
                 "reason": "called by reflection" }),
    );
}

pub(super) fn open(seed: Seed) -> Stack {
    let stack = Stack::open_app(seed);
    reach(&stack);
    stack
}

/// A row of the group: its key, and its place as the screen writes it.
pub(super) struct Row {
    pub(super) key: String,
    pub(super) place: String,
}

pub(super) fn row_in(stack: &Stack, file: &str) -> Row {
    let (_, _, sub, _) = node_path_of(stack, RULE, FILE, LINE);
    let page = get_json(&format!("{}/review/sites?node={sub}&limit=500", stack.api));
    let rows = page["rows"].as_array().expect("rows");
    let row = rows.iter().find(|r| r["path"] == file).expect("the row");
    Row {
        key: row["site_key"].as_str().expect("a key").to_string(),
        place: format!("{file}:{}", row["line"]),
    }
}

/// The live records on the row, oldest first.
pub(super) fn on(held: &Value, row: &Row) -> Vec<Value> {
    let all = held["decisions"].as_array().into_iter().flatten();
    let live = |d: &&Value| {
        d["scope"] == "site" && d["revoked_at"].is_null() && d["key"] == row.key.as_str()
    };
    all.filter(live).cloned().collect()
}

fn state_on(stack: &Stack, row: &Row) -> Value {
    let last = on(&stack.store("decisions"), row).pop();
    last.map_or(Value::Null, |d| d["state"].clone())
}

/// The other window rules the row a false positive, over what is on it now.
fn false_positive_elsewhere(stack: &Stack, row: &Row) {
    let seen = on(&stack.try_store("decisions").unwrap_or_default(), row);
    let seen = seen.last().map_or(json!(""), |d| d["id"].clone());
    let (status, body) = post_json(
        &format!("{}/decisions", stack.api),
        &json!({
            "scope": "site", "key": row.key, "state": "false_positive",
            "reason": "called by reflection", "seen_decision": seen,
        }),
    );
    assert_eq!(status, 200, "{body}");
}

fn go_to_the_row(stack: &Stack) {
    let (category, rule, sub, rows) = node_path_of(stack, RULE, FILE, LINE);
    open_subgroup(stack, &category, &rule, &sub, rows);
    stack.click(".site-row .col-loc", &format!("{FILE}:{LINE}"));
    stack.wait_text(".site-detail .site-detail-where", FILE);
}

pub(super) fn go_to_the_group(stack: &Stack) {
    let (category, rule, sub, rows) = node_path_of(stack, RULE, FILE, LINE);
    open_subgroup(stack, &category, &rule, &sub, rows);
    let label = format!(".tree-node[data-node=\"{}\"] .tree-label", token(&sub));
    stack.click(&label, "");
    stack.wait_for("its buttons", "T.count('.node-actions .pane-dispose') > 0");
}

fn confirm_the_group(stack: &Stack) {
    plan_the_group(stack);
    commit(stack);
}

/// Opens the prompt, which reads the rows and their decisions and says what it will write.
pub(super) fn plan_the_group(stack: &Stack) {
    stack.click(".node-actions .pane-dispose", "Confirm all");
    stack.wait_for("the plan", "T.has('.batch-sentence', 'This writes')");
}

fn commit(stack: &Stack) {
    stack.type_into(".queue-reason-input", "", GROUP_REASON);
    stack.read_the_plan();
    stack.click(".queue-prompt-commit", "");
}

fn decide(stack: &Stack, label: &str) {
    stack.click(".site-detail-actions .pane-dispose", label);
}

/// The screen names the row and what it is now, and the table shows it.
fn said_and_shown(stack: &Stack, row: &Row) {
    let said = screen_says(&format!("{} is False positive now", row.place));
    stack.wait_for("which row, and what it is now", &said);
    let fresh = "T.has('.site-row .dec-decided', 'False positive')";
    stack.wait_for("the row as it is now", fresh);
    assert_eq!(state_on(stack, row), "false_positive");
}

/// Issue 1713, steps 1 to 3: a group decided from a window that shows a row undecided which another
/// window ruled a false positive. Nothing is written; decided again, the row keeps its own.
#[test]
fn a_group_decision_does_not_write_over_a_row_decided_elsewhere() {
    let stack = open(SAVED);
    let row = row_in(&stack, COVERED);
    go_to_the_group(&stack);
    plan_the_group(&stack);
    false_positive_elsewhere(&stack, &row);
    let before = stack.store("decisions");
    commit(&stack);
    said_and_shown(&stack, &row);
    assert_eq!(stack.store("decisions"), before, "nothing was written");

    go_to_the_group(&stack);
    confirm_the_group(&stack);
    stack.wait_for_store("the group", "decisions", |held| {
        let all = held["decisions"].as_array().into_iter().flatten();
        let mut by_group = all.filter(|d| d["scope"]["node"].is_string());
        by_group.any(|d| d["reason"] == GROUP_REASON)
    });
    assert_eq!(state_on(&stack, &row), "false_positive");
    let reason = on(&stack.store("decisions"), &row).pop();
    assert_eq!(reason.expect("it")["reason"], "called by reflection");
    stack.assert_no_model_calls();
}

#[test]
fn a_decision_on_a_row_decided_elsewhere_names_what_it_is_now() {
    let stack = open(SAVED);
    let row = row_in(&stack, FILE);
    go_to_the_row(&stack);
    false_positive_elsewhere(&stack, &row);
    decide(&stack, "Confirmed");
    said_and_shown(&stack, &row);

    // Seen now, it can be decided again.
    go_to_the_row(&stack);
    decide(&stack, "Confirmed");
    stack.wait_for_store("the decision", "decisions", |held| {
        on(held, &row)
            .last()
            .is_some_and(|d| d["state"] == "confirmed")
    });
    stack.assert_no_model_calls();
}

/// The Undo bar is still there when another window decides the row again: only the reviewer's own
/// record is taken back, and the screen says what stands.
#[test]
fn an_undo_leaves_the_decision_made_elsewhere_since() {
    let stack = open(SAVED);
    let row = row_in(&stack, FILE);
    go_to_the_row(&stack);
    decide(&stack, "Confirmed");
    stack.wait_for_store("the decision", "decisions", |held| {
        on(held, &row).len() == 1
    });
    stack.wait_for(
        "the Undo",
        &format!("T.count({}) === 1", js_str(LIVE_DOCK_UNDO)),
    );
    false_positive_elsewhere(&stack, &row);
    stack.click(LIVE_DOCK_UNDO, "Undo");
    said_and_shown(&stack, &row);
    stack.assert_no_model_calls();
}

/// **Move to Unresolved** takes everything on a row back. With another window's decision on it, it
/// takes nothing back and says so.
#[test]
fn moving_a_row_back_to_unresolved_leaves_a_decision_made_elsewhere_since() {
    let stack = open(SAVED);
    let row = row_in(&stack, FILE);
    go_to_the_row(&stack);
    decide(&stack, "Confirmed");
    stack.wait_for_store("the decision", "decisions", |held| {
        on(held, &row).len() == 1
    });
    stack.wait_for(
        "the button",
        "T.has('.site-detail button', 'Move to Unresolved')",
    );
    false_positive_elsewhere(&stack, &row);
    stack.click(".site-detail button", "Move to Unresolved");
    said_and_shown(&stack, &row);
    assert_eq!(on(&stack.store("decisions"), &row).len(), 2, "nothing went");
    stack.assert_no_model_calls();
}

/// 1805, item 1: a merge that the server does not save used to go back without a word. It stays on
/// the row, says that it waits, and is stored once the server saves again.
#[test]
fn a_merge_waits_for_the_server() {
    let stack = open(SAVED);
    let row = row_in(&stack, FILE);
    let target = row_in(&stack, COVERED);
    let waits = screen_says(NOT_STORED);
    go_to_the_row(&stack);
    stack.click(".site-detail-merge", "");
    stack.wait_for("the form", "T.count('.site-detail-merge-form') === 1");
    stack.enter(".site-detail-merge-form .site-detail-input", &target.place);
    stack.click(".site-detail-candidate", &target.place);
    stack.wait_for("the pick", "T.count('.site-detail-candidate.picked') === 1");
    stack.enter(".site-detail-merge-form .queue-reason-input", "one query");
    stack.cut_writes(Some("/decisions"));
    stack.click(".site-detail-merge-form .queue-prompt-commit", "");
    stack.wait_for("it is said", &waits);
    let on_the_row = |words: &str| {
        format!(
            "T.find('.site-row', {}).querySelector('.col-dec').textContent.includes({})",
            js_str(&row.place),
            js_str(words)
        )
    };
    stack.wait_for("the merge on the row", &on_the_row("Merged"));
    stack.wait_for("not stored", &on_the_row("not stored yet"));
    assert!(on(&stack.store("decisions"), &row).is_empty());

    stack.cut_writes(None);
    stack.wait_for_store("the merge", "decisions", |held| {
        on(held, &row)
            .last()
            .is_some_and(|d| d["state"]["merged_into"] == target.key.as_str())
    });
    stack.wait_for("nothing waits", &format!("!{waits}"));
    stack.wait_for("where it went", &on_the_row("Merged into"));
    assert_eq!(on(&stack.store("decisions"), &row).len(), 1, "stored once");
    stack.assert_no_model_calls();
}

/// A decision over a merge, and its undo, with a server that takes neither. Each stays on the row
/// and is stored once the server takes it again.
#[test]
fn a_decision_over_a_merge_and_its_undo_wait_for_the_server() {
    let stack = open(MERGED);
    let row = row_in(&stack, FILE);
    let waits = screen_says(NOT_STORED);
    go_to_the_row(&stack);
    stack.cut_writes(Some("/decisions"));
    decide(&stack, "Confirmed");
    stack.wait_for("it is said", &waits);
    stack.wait_for("on the row", "T.has('.site-row .dec-decided', 'Confirmed')");
    assert!(state_on(&stack, &row)["merged_into"].is_string());
    stack.cut_writes(None);
    stack.wait_for_store("the decision", "decisions", |held| {
        on(held, &row).len() == 2
    });
    stack.wait_for("nothing waits", &format!("!{waits}"));

    stack.cut_writes(Some("/revoke"));
    stack.click(LIVE_DOCK_UNDO, "Undo");
    stack.wait_for("the undo is said", &waits);
    stack.wait_for("the merge", "T.has('.site-row .dec-decided', 'Merged')");
    assert_eq!(state_on(&stack, &row), "confirmed", "not taken back yet");
    stack.cut_writes(None);
    stack.wait_for_store("the undo", "decisions", |held| on(held, &row).len() == 1);
    stack.wait_for("nothing waits", &format!("!{waits}"));
    assert!(state_on(&stack, &row)["merged_into"].is_string());
    stack.assert_no_model_calls();
}

/// What the saved draft holds of the first request that waits as it was sent.
fn in_the_draft(stack: &Stack) -> Value {
    let path = format!("/api/onboard/draft?project_id={}", stack.project);
    get_json(&format!("{}{path}", stack.server))["waiting_asks"][0].clone()
}

/// Wait until the draft holds a request that waits, and answer it.
fn wait_for_the_draft(stack: &Stack) -> Value {
    stack.wait_on_state(
        "the draft",
        || in_the_draft(stack).is_object(),
        || in_the_draft(stack).to_string(),
    );
    in_the_draft(stack)
}

/// A group decision the server does not take stays on its rows, through a restart of the window too.
#[test]
fn a_group_decision_waits_for_the_server_through_a_reload() {
    let stack = open(SAVED);
    let row = row_in(&stack, COVERED);
    let waits = screen_says(NOT_STORED);
    go_to_the_group(&stack);
    stack.cut_writes(Some("/decisions"));
    confirm_the_group(&stack);
    stack.wait_for("it is said", &waits);
    stack.wait_for("on the row", "T.has('.site-row .dec-decided', 'Confirmed')");
    wait_for_the_draft(&stack);
    stack.reload();
    reach(&stack);
    stack.wait_for("still said", &waits);
    stack.cut_writes(None);
    stack.wait_for_store("the group", "decisions", |held| {
        on(held, &row)
            .last()
            .is_some_and(|d| d["inherited_from"].is_string())
    });
    stack.wait_for("nothing waits", &format!("!{waits}"));
    assert_eq!(on(&stack.store("decisions"), &row).len(), 1, "stored once");
    stack.assert_no_model_calls();
}

/// The button on the line that reports a decision the server did not take.
const TAKE_BACK: &str = ".decisions-error [data-control=\"decision-take-back\"]";

/// The other window posts `body` to `path`, and the server takes it.
fn elsewhere(stack: &Stack, path: &str, body: &Value) {
    let (status, said) = post_json(&format!("{}/{path}", stack.api), body);
    assert_eq!(status, 200, "{said}");
}

/// Nothing is on its way, is offered to be taken back or keeps the row from its next decision.
fn free_for_the_next_decision(stack: &Stack, row: &Row) {
    stack.wait_for("no line", &format!("T.count({}) === 0", js_str(TAKE_BACK)));
    stack.wait_for(
        "nothing waits",
        &format!("!{}", screen_says("not stored yet")),
    );
    let place = js_str(&row.place);
    stack.click(".site-row .col-loc", &row.place);
    stack.wait_for(
        "the row's pane",
        &format!("T.has('.site-detail .site-detail-where', {place})"),
    );
    let before = on(&stack.store("decisions"), row).len();
    let before_state = state_on(stack, row);
    decide(stack, "Tech debt");
    stack.wait_for_store("the next decision", "decisions", |held| {
        on(held, row).len() == before + 1
    });
    assert_ne!(state_on(stack, row), before_state);
}

/// Review of 976d3c0b, must-fix 1: **Apply to them too** waits, and its group decision is taken back
/// in another window. The apply can never be done. It is over by itself and the screen says so.
#[test]
fn an_apply_whose_group_decision_was_taken_back_ends_and_says_so() {
    let stack = Stack::open_app(SAVED);
    let row = row_in(&stack, COVERED);
    false_positive_elsewhere(&stack, &row);
    reach(&stack);
    go_to_the_group(&stack);
    confirm_the_group(&stack);
    stack.wait_for("the offer", "T.count('.tree-kept-offer') === 1");
    stack.cut_writes(Some("/apply-to-kept"));
    stack.click("#tree-apply-kept", "Apply to them too");
    let waits = screen_says(NOT_STORED);
    let asked = format!("{waits} || T.count('#tree-apply-kept-named') === 1");
    stack.wait_for("it waits, or asks for the names", &asked);
    if stack.js_bool("T.count('#tree-apply-kept-named') === 1") {
        stack.click("#tree-apply-kept-named", "Replace");
    }
    stack.wait_for("it waits", &waits);

    let held = stack.store("decisions");
    let group = held["decisions"].as_array().expect("decisions").iter();
    let group = group
        .rev()
        .find(|d| d["scope"] != "site")
        .expect("the group");
    let undo = format!("decisions/{}/revoke", group["id"].as_str().expect("an id"));
    elsewhere(&stack, &undo, &json!({}));
    stack.cut_writes(None);
    stack.wait_for(
        "that it is over",
        &screen_says("because that group decision was taken back meanwhile"),
    );
    assert_eq!(state_on(&stack, &row), "false_positive", "it keeps its own");
    free_for_the_next_decision(&stack, &row);
    stack.assert_no_model_calls();
}

/// The other window splits the group up: it is not in the inspection any more.
fn split_the_group_elsewhere(stack: &Stack) {
    let (_, _, sub, _) = node_path_of(stack, RULE, FILE, LINE);
    let page = get_json(&format!("{}/review/sites?node={sub}&limit=500", stack.api));
    let rows = page["rows"].as_array().expect("rows");
    let keys: Vec<&Value> = rows.iter().map(|r| &r["site_key"]).collect();
    let split = json!({ "keys": keys, "subgroup": "other cause", "reason": "another fix" });
    elsewhere(stack, "edits/split", &split);
}

/// Must-fix 2: a group decision waits, and the group is gone meanwhile. The server refuses it for
/// good. The line says why, also after the window was opened again, and its button takes it back.
#[test]
fn a_decision_on_a_group_that_is_gone_is_taken_back_from_its_line() {
    let stack = open(SAVED);
    let row = row_in(&stack, COVERED);
    go_to_the_group(&stack);
    stack.cut_writes(Some("/decisions"));
    confirm_the_group(&stack);
    stack.wait_for("it is said", &screen_says(NOT_STORED));
    let waits = wait_for_the_draft(&stack);
    let covered = waits["rows"].as_object().expect("rows").len();
    split_the_group_elsewhere(&stack);
    stack.cut_writes(None);
    let gone = screen_says("This group is not in the latest inspection.");
    stack.wait_for("why", &gone);
    stack.reload();
    reach(&stack);
    stack.wait_for("still said", &gone);
    let label = format!("Take back Confirmed on {covered} rows");
    stack.click(TAKE_BACK, &label);
    stack.wait_for(
        "what was done",
        &screen_says("was taken back. The rows show"),
    );
    assert!(on(&stack.store("decisions"), &row).is_empty());
    let (category, rule, sub, rows) = node_path_of(&stack, RULE, FILE, LINE);
    open_subgroup(&stack, &category, &rule, &sub, rows);
    free_for_the_next_decision(&stack, &row);
    stack.assert_no_model_calls();
}

/// The same with the results left: the export under **Saved inspections** is refused, says which
/// decision the server did not take and why, and the button there takes it back. The next export
/// goes out.
#[test]
fn a_refused_decision_is_taken_back_where_a_saved_inspection_is_exported() {
    let stack = open(ALMOST_DECIDED);
    let held = stack.gate_held().pop().expect("the undecided row");
    let row = Row {
        key: held["key"].as_str().expect("a key").to_string(),
        place: format!("{COVERED}:{}", held["line"]),
    };
    go_to_the_group(&stack);
    stack.cut_writes(Some("/decisions"));
    confirm_the_group(&stack);
    stack.wait_for("it is said", &screen_says(NOT_STORED));
    split_the_group_elsewhere(&stack);
    // Its row is decided there too: nothing but the refused group decision holds the export.
    false_positive_elsewhere(&stack, &row);
    stack.cut_writes(None);
    let gone = screen_says("This group is not in the latest inspection.");
    stack.wait_for("why", &gone);

    stack.click(".cockpit-nav-tab.back", "Projects");
    open_project_start_over(&stack, &SAVED_INSPECTIONS);
    let held = get_json(&format!("{}/inspection-history", stack.api));
    open_row(&stack, held["rows"][0]["id"].as_str().expect("an id"));
    stack.wait_for("the results are left", &format!("!{gone}"));
    start_export(&stack);
    stack.wait_for("why there too", &gone);
    stack.wait_for(
        "what holds it",
        &screen_says("has not reached the decision store"),
    );
    stack.click(TAKE_BACK, "Take back Confirmed on");
    stack.wait_for(
        "what was done",
        &screen_says("was taken back. The row shows"),
    );
    stack.wait_for("the line has gone", &format!("!{gone}"));
    let export = start_export(&stack);
    assert!(finish_export(&stack, export).starts_with(b"PK"));
    assert_eq!(state_on(&stack, &row), "false_positive");
    stack.assert_no_model_calls();
}

/// Must-fix 3: a group decision is taken back while the server is away, and then its request
/// arrives after all. It is taken back in the store too, and once more it is not taken at all.
#[test]
fn a_group_decision_taken_back_while_it_waited_does_not_come_back() {
    let stack = open(SAVED);
    let row = row_in(&stack, COVERED);
    let waits = screen_says(NOT_STORED);
    go_to_the_group(&stack);
    stack.cut_writes(Some("/decisions"));
    confirm_the_group(&stack);
    stack.wait_for("it is said", &waits);
    let body = wait_for_the_draft(&stack)["ask"]["Decide"].clone();
    assert!(body["seen_members"].is_array(), "as it was sent: {body}");
    stack.click(LIVE_DOCK_UNDO, "Undo");
    stack.wait_for("nothing waits", &format!("!{waits}"));
    stack.cut_writes(None);
    stack.wait_on_state(
        "the draft knows it",
        || in_the_draft(&stack)["looked_for"] == true,
        || in_the_draft(&stack).to_string(),
    );

    elsewhere(&stack, "decisions", &body);
    assert_eq!(state_on(&stack, &row), "confirmed", "it arrived late");
    stack.reload();
    reach(&stack);
    stack.wait_for_store("it is taken back", "decisions", |held| {
        on(held, &row).is_empty()
    });
    let (status, said) = post_json(&format!("{}/decisions", stack.api), &body);
    assert_eq!(status, 409, "{said}");
    assert!(said.contains("already_taken_back"), "{said}");
    go_to_the_group(&stack);
    free_for_the_next_decision(&stack, &row);
    stack.assert_no_model_calls();
}

/// The row on the screen becomes critical in another window. A decision made on what the screen shows
/// is refused with the place and both severities; the row is read again and can be decided.
#[test]
fn a_decision_on_a_row_that_became_critical_elsewhere_says_so() {
    let stack = open(SAVED);
    let row = row_in(&stack, COVERED);
    let (path, line) = row.place.rsplit_once(':').expect("a place");
    let line = line.parse().expect("a line");
    let (category, rule, sub, rows) = node_path_of(&stack, RULE, path, line);
    open_subgroup(&stack, &category, &rule, &sub, rows);
    let look = || {
        stack.click(".site-row .col-loc", &row.place);
        stack.wait_text(".site-detail .site-detail-where", path);
    };
    look();
    let worse = json!({ "key": row.key, "field": "severity", "new": "critical",
                        "reason": "Anyone can call it.", "by": "reviewer" });
    elsewhere(&stack, "edits", &worse);
    decide(&stack, "Confirmed");
    let said = format!("{} is critical now and was ", row.place);
    stack.wait_for("what changed", &super::queue_store::screen_says(&said));
    assert!(on(&stack.try_store("decisions").unwrap_or_default(), &row).is_empty());

    // The row shows it now, and the same decision is taken.
    stack.wait_for(
        "the row as it is",
        "T.has('.site-detail .tree-badge', 'Critical')",
    );
    decide(&stack, "Confirmed");
    stack.wait_for_store("the decision", "decisions", |held| {
        !on(held, &row).is_empty()
    });
    stack.assert_no_model_calls();
}

/// The same with the server away and the decision changed while it waits. The second one was made on
/// the same screen as the first, so it isn't taken either.
#[test]
fn a_waiting_decision_that_was_changed_is_not_taken_on_a_row_that_became_critical() {
    let stack = open(SAVED);
    let row = row_in(&stack, COVERED);
    let (path, line) = row.place.rsplit_once(':').expect("a place");
    let line = line.parse().expect("a line");
    let (category, rule, sub, rows) = node_path_of(&stack, RULE, path, line);
    open_subgroup(&stack, &category, &rule, &sub, rows);
    stack.click(".site-row .col-loc", &row.place);
    stack.wait_text(".site-detail .site-detail-where", path);

    stack.cut_writes(Some("/decisions"));
    decide(&stack, "Confirmed");
    stack.wait_for("it waits", &screen_says(NOT_STORED));
    stack.click(".site-row .col-loc", &row.place);
    stack.wait_text(".site-detail .site-detail-where", path);
    decide(&stack, "Tech debt");
    stack.wait_for(
        "the second one on the row",
        "T.has('.site-row .dec-decided', 'Tech debt')",
    );
    let worse = json!({ "key": row.key, "field": "severity", "new": "critical",
                        "reason": "Anyone can call it.", "by": "reviewer" });
    elsewhere(&stack, "edits", &worse);
    stack.cut_writes(None);
    let said = format!("{} is critical now and was ", row.place);
    stack.wait_for("what changed", &screen_says(&said));
    assert!(on(&stack.try_store("decisions").unwrap_or_default(), &row).is_empty());
    stack.assert_no_model_calls();
}

/// A row stored as False positive gets another decision whose answer is lost, goes to Unresolved, is
/// decided again and that is undone. The row shows Unresolved, and the decision that was taken back
/// does not come back with the server.
#[test]
fn an_undo_after_move_to_unresolved_brings_back_no_decision_that_was_taken_back() {
    let stack = open(RULED_OUT);
    let row = row_in(&stack, FILE);
    let shows = |state: &str| {
        format!(
            "T.find('.site-row', {}).querySelector('.col-dec').textContent.includes({})",
            js_str(&row.place),
            js_str(state)
        )
    };
    let look = || {
        stack.click(".site-row .col-loc", &row.place);
        stack.wait_text(".site-detail .site-detail-where", FILE);
    };
    go_to_the_row(&stack);
    stack.wait_for("ruled out", &shows("False positive"));

    stack.lose_answer("/decisions");
    decide(&stack, "Tech debt");
    stack.wait_for("it waits", &screen_says(NOT_STORED));
    stack.wait_for("the second one", &shows("Tech debt"));
    let stored = on(&stack.store("decisions"), &row);
    assert_eq!(stored.len(), 2, "the server has it");
    look();
    stack.click(".site-detail button", "Move to Unresolved");
    stack.wait_for("Unresolved", &shows("Unresolved"));
    look();
    decide(&stack, "Confirmed");
    stack.wait_for("the third one", &shows("Confirmed"));
    stack.click(LIVE_DOCK_UNDO, "Undo");
    stack.wait_for("Unresolved again", &shows("Unresolved"));

    stack.server_away(false);
    stack.wait_for("nothing waits", &format!("!{}", screen_says(NOT_STORED)));
    let left = on(&stack.store("decisions"), &row);
    assert!(left.is_empty(), "every one was taken back: {left:?}");
    stack.wait_for("the row is open", &shows("Unresolved"));
    // Both of the reviewer's own decisions went, and no other window is named.
    let elsewhere = screen_says("taken back elsewhere");
    stack.wait_for("no other window is named", &format!("!{elsewhere}"));
    stack.assert_no_model_calls();
}

/// The server is read and takes no decision. The other window decides the row, and this one still
/// shows its own decision, which waits: a change of that was not made over the other window's.
fn a_change_of_a_waiting_decision_leaves_the_one_made_elsewhere(change: impl Fn(&Stack)) {
    let stack = open(SAVED);
    let row = row_in(&stack, FILE);
    go_to_the_row(&stack);
    stack.cut_writes(Some("/decisions"));
    decide(&stack, "Confirmed");
    stack.wait_for("it waits", &screen_says(NOT_STORED));
    false_positive_elsewhere(&stack, &row);

    // The app looks into the store before each try. At the second look it has the first one's answer.
    let mark = stack.mark();
    let looks = || {
        let since = stack.requests_since(mark);
        let look = |r: &&Req| r.method == "GET" && r.path().ends_with("/decisions");
        since.iter().filter(look).count()
    };
    stack.wait_on_state(
        "the app to look into the store twice",
        || looks() >= 2,
        || looks().to_string(),
    );
    stack.wait_for(
        "its own one",
        "T.has('.site-row .dec-decided', 'Confirmed')",
    );
    stack.click(".site-row .col-loc", &row.place);
    stack.wait_text(".site-detail .site-detail-where", FILE);
    change(&stack);
    stack.cut_writes(None);
    let said = format!(
        "{} was decided again elsewhere and is False positive now",
        row.place
    );
    stack.wait_for("which row, and what it is now", &screen_says(&said));
    stack.wait_for(
        "the row as it is now",
        "T.has('.site-row .dec-decided', 'False positive')",
    );
    assert_eq!(state_on(&stack, &row), "false_positive");
    assert_eq!(on(&stack.store("decisions"), &row).len(), 1, "nothing else");
    stack.assert_no_model_calls();
}

#[test]
fn another_decision_on_a_waiting_row_leaves_the_one_made_elsewhere_meanwhile() {
    a_change_of_a_waiting_decision_leaves_the_one_made_elsewhere(|stack| {
        decide(stack, "Tech debt");
        stack.wait_for(
            "the second one",
            "T.has('.site-row .dec-decided', 'Tech debt')",
        );
    });
}

#[test]
fn moving_a_waiting_row_to_unresolved_leaves_the_decision_made_elsewhere_meanwhile() {
    a_change_of_a_waiting_decision_leaves_the_one_made_elsewhere(|stack| {
        stack.click(".site-detail button", "Move to Unresolved");
    });
}
