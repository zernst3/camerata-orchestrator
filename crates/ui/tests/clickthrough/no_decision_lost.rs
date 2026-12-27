//! No decision is lost (#1713, #1805), clicked through in the whole app. Another window decides rows
//! this one still shows as it read them: its decision stays, the screen names the row and what it is
//! now, and the reviewer can decide again. A decision the server does not take stays on the screen
//! and is stored later, a merge or a group's too.
//!
//! The other window is a request to the same server, as its own screen sends one.

use serde_json::{json, Value};

use super::one_table::reach;
use super::queue_replaced::latest_inspection;
use super::queue_store::{screen_says, NOT_STORED};
use super::support::{get_json, js_str, post_json, Seed, SeededProject, Stack};
use super::{node_path_of, open_subgroup, token, LIVE_DOCK_UNDO};

const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const FILE: &str = "src/orders/export.rs";
const LINE: u64 = 31;
const GROUP_REASON: &str = "one fix for every one of them";
/// A row of the same group that a decision on the group covers (`FILE` is an outlier in it).
const COVERED: &str = "src/reports/weekly.rs";

const SAVED: Seed = Seed::Base.then(save_the_inspection);
const MERGED: Seed = Seed::Base.then(save_with_the_row_merged);

fn save_the_inspection(project: &SeededProject) {
    let report = latest_inspection(project);
    let draft = json!({ "scan": report, "audit": report });
    project.post(&project.draft_path(), &draft);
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

fn open(seed: Seed) -> Stack {
    let stack = Stack::open_app(seed);
    reach(&stack);
    stack
}

/// A row of the group: its key, and its place as the screen writes it.
struct Row {
    key: String,
    place: String,
}

fn row_in(stack: &Stack, file: &str) -> Row {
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
fn on(held: &Value, row: &Row) -> Vec<Value> {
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

fn go_to_the_group(stack: &Stack) {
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
fn plan_the_group(stack: &Stack) {
    stack.click(".node-actions .pane-dispose", "Confirm all");
    stack.wait_for("the plan", "T.has('.batch-sentence', 'This writes')");
}

fn commit(stack: &Stack) {
    stack.type_into(".queue-reason-input", "", GROUP_REASON);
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
    let draft = format!(
        "{}/api/onboard/draft?project_id={}",
        stack.server, stack.project
    );
    let saved = || {
        get_json(&draft)["waiting_asks"]
            .as_array()
            .map_or(0, Vec::len)
    };
    stack.wait_on_state(
        "the draft",
        || saved() == 1,
        || get_json(&draft).to_string(),
    );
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
