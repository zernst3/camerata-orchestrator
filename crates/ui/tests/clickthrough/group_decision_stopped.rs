//! A group decision that does not count for one of its rows any more, clicked through in the whole
//! app: the row says that it needs a decision again and why, it is open for the table and for the
//! export alike, and the same decision on the group covers it.

use serde_json::{json, Value};

use super::no_decision_lost::{on, open, save_the_inspection, Row};
use super::queue_store::{screen_says, NOT_STORED};
use super::support::{get_json, js_str, Seed, SeededProject, Stack};
use super::{finish_export, node_path_of, open_subgroup, start_export, token, LIVE_DOCK_UNDO};

/// A rule whose problems are never less than high.
const NEVER_BELOW_HIGH: &str = "ARCH-FETCH-THEN-AUTHORIZE-1";

/// Every row that holds an export is decided. One medium row was confirmed with its group, and then
/// moved to a rule whose problems are at least high.
const STOPPED: Seed = Seed::Clean.then(save_with_a_decision_that_stopped);

fn save_with_a_decision_that_stopped(project: &SeededProject) {
    let of_project = format!("/api/projects/{}", project.project);
    project.post(
        &format!("{of_project}/decisions"),
        &json!({ "migrated_from_draft": true, "dispositions": {} }),
    );
    save_the_inspection(project);
    let tree = get_json(&format!("{}/review/tree", project.api));
    let groups = tree["nodes"].as_array().expect("nodes").iter();
    let groups = groups.filter_map(|n| n["id"].as_str().filter(|id| id.starts_with("sub:")));
    let blank = |v: &Value| v.is_null() || v.as_array().is_some_and(Vec::is_empty);
    let plain = |r: &&Value| {
        // A row that shares its place with another rule is decided with a form for the place.
        let nothing = [
            "decision",
            "stale_decision",
            "held",
            "markers",
            "edits",
            "carries",
            "carried_by",
        ];
        r["severity"] == "medium" && nothing.iter().all(|field| blank(&r[field]))
    };
    let (group, rows, row) = groups
        .filter_map(|group| {
            let page = format!("{}/review/sites?node={group}&limit=500", project.api);
            let rows = get_json(&page)["rows"].as_array().expect("rows").clone();
            let row = rows.iter().find(plain).cloned()?;
            Some((group, rows, row))
        })
        .next()
        .expect("a plain medium row on its own that nobody decided");
    let seen = |r: &Value| {
        json!({ "key": r["site_key"], "held": !r["held"].is_null(), "severity": r["severity"],
                "decision": r["decision"]["id"].as_str().unwrap_or_default(),
                "stale": r["stale_decision"]["id"].as_str().unwrap_or_default() })
    };
    let others = rows.iter().map(|r| &r["site_key"]);
    let others: Vec<&Value> = others.filter(|key| **key != row["site_key"]).collect();
    project.post(
        &format!("{of_project}/decisions"),
        &json!({ "scope": { "node": group }, "key": "", "state": "confirmed", "reason": "",
                 "except": others, "seen_members": rows.iter().map(seen).collect::<Vec<_>>() }),
    );
    // The times of decisions and edits are kept in seconds.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    project.post(
        &format!("{of_project}/edits"),
        &json!({ "key": row["site_key"], "field": "rule_id", "new": NEVER_BELOW_HIGH,
                 "reason": "It reads the row before it checks who asks.", "by": "reviewer" }),
    );
}

fn held_rows(stack: &Stack) -> Vec<Value> {
    let gate = get_json(&format!("{}/review/export-gate", stack.api));
    gate["held"].as_array().expect("held rows").clone()
}

fn unresolved(stack: &Stack) -> u64 {
    let shell = get_json(&format!("{}/review", stack.api));
    shell["counts"]["unresolved"].as_u64().expect("a count")
}

#[test]
fn a_row_whose_group_decision_stopped_counting_is_covered_by_the_same_decision_again() {
    let stack = open(STOPPED);
    let held = held_rows(&stack);
    let [held] = held.as_slice() else {
        panic!("one row holds the export: {held:?}")
    };
    let (path, line) = (
        held["path"].as_str().unwrap(),
        held["line"].as_u64().unwrap(),
    );
    let row = Row {
        key: held["key"].as_str().expect("a key").to_string(),
        place: format!("{path}:{line}"),
    };
    let earlier = on(&stack.store("decisions"), &row).pop();
    let earlier = earlier.expect("the decision of its group stays");
    assert_eq!(earlier["state"], "confirmed");
    let open_before = unresolved(&stack);

    let (category, rule, group, rows) = node_path_of(&stack, NEVER_BELOW_HIGH, path, line);
    open_subgroup(&stack, &category, &rule, &group, rows);
    let again = "T.has('.site-row .dec-carried-note', 'needs a decision again')";
    stack.wait_for("the row says so", again);
    stack.click(".site-row .col-loc", &row.place);
    let why = "needs a decision again: its severity went up after the group was decided. It was \
               Confirmed";
    stack.wait_text(".site-detail", why);

    let label = format!(".tree-node[data-node=\"{}\"] .tree-label", token(&group));
    stack.click(&label, "");
    stack.wait_for("its buttons", "T.count('.node-actions .pane-dispose') > 0");
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    stack.key("c");
    let sentence =
        "1 row is decided again: the earlier decision of its group does not count any more.";
    stack.wait_for(
        "the plan names it",
        &format!("T.has('.batch-sentence', {})", js_str(sentence)),
    );
    stack.wait_for(
        "the row itself, before the decision",
        &format!(
            "T.has('[data-control=\"batch-major\"] li', {})",
            js_str(&row.place)
        ),
    );
    stack.read_the_plan();
    stack.click(".queue-prompt-commit", "");
    stack.wait_for_store("the decision", "decisions", |held| {
        let last = on(held, &row).pop();
        last.is_some_and(|d| d["replaces"] == earlier["id"])
    });

    let now = on(&stack.store("decisions"), &row);
    assert!(
        now.iter().any(|d| d["id"] == earlier["id"]),
        "its record stays"
    );
    assert_eq!(now.last().expect("the new one")["state"], "confirmed");
    stack.wait_for("nothing asks again", &format!("!{again}"));
    assert!(held_rows(&stack).is_empty());
    assert_eq!(unresolved(&stack), open_before - 1);
    finish_export(&stack, start_export(&stack));
    stack.assert_no_model_calls();
}

/// Open the one row that holds the export. Answers it with the records on it.
fn open_the_stopped_row(stack: &Stack) -> (Row, Vec<Value>) {
    let held = held_rows(stack);
    let [held] = held.as_slice() else {
        panic!("one row holds the export: {held:?}")
    };
    let (path, line) = (
        held["path"].as_str().unwrap(),
        held["line"].as_u64().unwrap(),
    );
    let row = Row {
        key: held["key"].as_str().expect("a key").to_string(),
        place: format!("{path}:{line}"),
    };
    let before = on(&stack.store("decisions"), &row);
    let (category, rule, group, rows) = node_path_of(stack, NEVER_BELOW_HIGH, path, line);
    open_subgroup(stack, &category, &rule, &group, rows);
    stack.click(".site-row .col-loc", &row.place);
    stack.wait_text(".site-detail", "needs a decision again");
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    (row, before)
}

/// The same decision on the row itself, made while the server is away. The page says that it waits,
/// it arrives once, and the row counts as decided afterwards.
#[test]
fn the_same_decision_on_the_row_waits_for_the_server_and_arrives() {
    let stack = open(STOPPED);
    let (row, before) = open_the_stopped_row(&stack);

    stack.cut_writes(Some("/decisions"));
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    stack.wait_for("it waits", &screen_says(NOT_STORED));
    stack.cut_writes(None);
    stack.wait_for_store("the decision", "decisions", |held| {
        on(held, &row).len() > before.len()
    });
    let now = on(&stack.store("decisions"), &row);
    let last = now.last().expect("the new one");
    assert_eq!(now.len(), before.len() + 1, "once");
    assert_eq!(last["state"], "confirmed");
    assert_eq!(last["replaces"], before.last().expect("the group's")["id"]);
    stack.wait_for("nothing waits", &format!("!{}", screen_says(NOT_STORED)));
    stack.wait_for(
        "nothing asks again",
        "!T.has('.site-row .dec-carried-note', 'needs a decision again')",
    );
    assert!(held_rows(&stack).is_empty());
    stack.assert_no_model_calls();
}

/// The server stored such a decision and its answer was lost. Undo takes back that one only: the
/// group's record is on the row as it was, and the row still asks for a decision.
#[test]
fn an_undo_after_a_lost_answer_leaves_the_group_decision_that_stopped() {
    let stack = open(STOPPED);
    let (row, before) = open_the_stopped_row(&stack);

    stack.lose_answer("/decisions");
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    stack.wait_for("it waits", &screen_says(NOT_STORED));
    let stored = on(&stack.store("decisions"), &row);
    assert_eq!(stored.len(), before.len() + 1, "the server has it");
    stack.click(LIVE_DOCK_UNDO, "Undo");
    stack.wait_for(
        "the row without it",
        "!T.has('.site-row .dec-decided', 'Confirmed')",
    );
    stack.server_away(false);
    stack.wait_for_store("the undo", "decisions", |held| {
        on(held, &row).len() <= before.len()
    });
    stack.wait_for("nothing waits", &format!("!{}", screen_says(NOT_STORED)));
    assert_eq!(on(&stack.store("decisions"), &row), before, "as it was");
    stack.wait_text(".site-row .dec-carried-note", "needs a decision again");
    assert_eq!(held_rows(&stack).len(), 1);
    stack.assert_no_model_calls();
}
