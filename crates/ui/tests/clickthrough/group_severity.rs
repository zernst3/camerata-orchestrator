//! One severity for a whole group, clicked through in the whole app: the form names every row and
//! counts what changes, one save writes it, the rows and the package have it, one undo takes it
//! back.

use serde_json::{json, Value};

use super::framework_refs::zip_json;
use super::no_decision_lost::{
    go_to_the_group, on, open, row_in, save_with_one_row_undecided, Row, ALMOST_DECIDED, COVERED,
    FILE, LINE, RULE,
};
use super::queue_replaced::latest_inspection;
use super::support::{get_json, js_str, Seed, SeededProject, Stack};
use super::{finish_export, node_path_of, start_export, LIVE_DOCK_UNDO};

const WHY: &str = "Only staff can reach these pages.";

/// The live severity edits, oldest first.
fn severities(held: &Value) -> Vec<Value> {
    let all = held["edits"].as_array().into_iter().flatten();
    let live = |e: &&Value| e["field"] == "severity" && e["discarded_at"].is_null();
    all.filter(live).cloned().collect()
}

/// With the group in hand: `E`, `S`, wait for its rows.
fn open_the_form(stack: &Stack) {
    go_to_the_group(stack);
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    stack.key("e");
    stack.wait_for(
        "the wait for a letter",
        "T.has('.site-detail-chord', 'S the severity')",
    );
    stack.key("s");
    stack.wait_for(
        "the rows of the form",
        "T.count('.group-severity-rows li') > 0",
    );
}

fn choose(stack: &Stack, severity: &str) {
    let select = js_str("[data-control=\"group-severity-choice\"]");
    let chosen = stack.js_bool(&format!(
        "(() => {{ const s = document.querySelector({select}); s.value = {};\
         s.dispatchEvent(new Event('change', {{ bubbles: true }})); return s.value !== ''; }})()",
        js_str(severity)
    ));
    assert!(chosen, "{severity} is offered");
}

#[test]
fn a_group_gets_one_severity_that_one_undo_takes_back() {
    let stack = open(ALMOST_DECIDED);
    let row = row_in(&stack, COVERED);
    let before = severities(&stack.store("edits")).len();
    let decided = on(&stack.store("decisions"), &row).len();
    open_the_form(&stack);
    let place = js_str(&row.place);
    stack.wait_for(
        "the row by name",
        &format!("T.has('.group-severity-rows li', {place})"),
    );
    choose(&stack, "low");
    stack.wait_for("what changes", "T.has('.batch-sentence', ' to low')");
    stack.type_into(".queue-reason-input", "", WHY);
    stack.read_the_plan();
    stack.click(".queue-prompt-commit", "");
    stack.wait_for_store("the severities", "edits", |held| {
        severities(held).len() > before
    });
    stack.wait_for(
        "the form closes",
        "T.count('[data-control=\"group-severity-form\"]') === 0",
    );
    let written = severities(&stack.store("edits")).split_off(before);
    let group = written[0]["group"].as_str().expect("the tie").to_string();
    assert!(written
        .iter()
        .all(|e| e["group"] == group.as_str() && e["new"] == "low" && e["reason"] == WHY));
    assert!(written.iter().any(|e| e["key"] == row.key.as_str()));
    let now = on(&stack.store("decisions"), &row).len();
    assert_eq!(now, decided, "a severity is no decision record");

    stack.wait_for(
        "the Undo",
        &format!("T.count({}) === 1", js_str(LIVE_DOCK_UNDO)),
    );
    stack.click(LIVE_DOCK_UNDO, "Undo");
    stack.wait_for_store("the undo", "edits", |held| severities(held).len() == before);
    stack.assert_no_model_calls();
}

#[test]
fn the_package_has_the_severity_of_the_group_and_its_reason_on_each_row() {
    let stack = open(ALMOST_DECIDED);
    let before = severities(&stack.store("edits")).len();
    open_the_form(&stack);
    choose(&stack, "low");
    stack.type_into(".queue-reason-input", "", WHY);
    stack.read_the_plan();
    stack.click(".queue-prompt-commit", "");
    stack.wait_for_store("the severities", "edits", |held| {
        severities(held).len() > before
    });
    // A false positive is no problem in the package, whatever its severity.
    let decisions = stack.store("decisions");
    let shipped = |e: &&Value| {
        let key = e["key"].as_str().expect("a key").to_string();
        let row = Row {
            key,
            place: String::new(),
        };
        let last = on(&decisions, &row).pop();
        last.is_none_or(|d| d["state"] != "false_positive")
    };
    let written = severities(&stack.store("edits")).split_off(before);
    let written: Vec<&Value> = written.iter().filter(shipped).collect();
    // The one row that held the export has a severity its reviewer chose now, and the gate takes
    // that for a review of the row, as after an edit on the row itself.
    let zip = finish_export(&stack, start_export(&stack));
    let file = zip_json(&zip, "json/inspection.json");
    let rows = file["findings"].as_array().expect("findings");
    let with_it = |r: &&Value| r["severity_adjustments"] == WHY;
    let changed: Vec<&Value> = rows.iter().filter(with_it).collect();
    assert_eq!(changed.len(), written.len(), "{written:?}");
    assert!(changed.iter().all(|r| r["severity"] == "low"));
    stack.assert_no_model_calls();
}

/// Every row that holds an export is decided, and the rows of the group in `COVERED` are not, but
/// for those that something else than their severity holds and the group's outliers.
const GROUP_UNDECIDED: Seed = Seed::Clean.then(save_with_the_group_undecided);

fn save_with_the_group_undecided(project: &SeededProject) {
    save_with_one_row_undecided(project);
    let report = latest_inspection(project);
    let nodes = report["tree"]["nodes"].as_array().expect("nodes");
    let list = |of: &Value| of.as_array().cloned().unwrap_or_default();
    let of_the_row = |n: &&Value| {
        let on_it = |key: &Value| key.as_str().and_then(|k| k.split('\0').nth(1)) == Some(COVERED);
        n["level"] == "subgroup" && list(&n["members"]).iter().any(on_it)
    };
    let group = nodes.iter().find(of_the_row).expect("the group");
    let odd = list(&group["outliers"]);
    let mut members = list(&group["members"]);
    members.retain(|key| !odd.iter().any(|o| o["key"] == *key));

    let of_project = format!("/api/projects/{}/decisions", project.project);
    let held = get_json(&format!("{}/decisions", project.api));
    // A row merged into another one stays merged.
    let live = |d: &&Value| {
        d["revoked_at"].is_null() && d["state"].is_string() && members.contains(&d["key"])
    };
    let taken: Vec<&Value> = (held["decisions"].as_array().expect("decisions").iter())
        .filter(live)
        .collect();
    for d in &taken {
        let id = d["id"].as_str().expect("an id");
        project.post(
            &format!("{of_project}/{id}/revoke"),
            &json!({ "whole_row": true }),
        );
    }
    let gate = get_json(&format!("{}/review/export-gate", project.api));
    for row in gate["held"].as_array().expect("held rows") {
        let of_its_severity = row["reason"] == "high_without_decision";
        let was = taken.iter().find(|d| d["key"] == row["key"]);
        if let (Some(d), false) = (was, of_its_severity) {
            let again = json!({ "scope": "site", "key": d["key"], "state": d["state"],
                                "reason": d["reason"], "seen_decision": "" });
            project.post(&of_project, &again);
        }
    }
}

/// The owner's order, by key from start to end: `E`, `S`, medium, the reason, Enter, then `C` on the
/// same group. Every row of it reads confirmed and medium, with the reason, in the table and in the
/// package.
#[test]
fn a_group_set_to_medium_and_then_confirmed_ships_confirmed_and_medium() {
    let stack = open(GROUP_UNDECIDED);
    let (_, _, group, _) = node_path_of(&stack, RULE, FILE, LINE);
    let page = format!("{}/review/sites?node={group}&limit=500", stack.api);
    let rows = || get_json(&page)["rows"].as_array().expect("rows").clone();
    // Undecided, no outlier, and with no severity that a person set on the row itself.
    let own_severity = |r: &Value| {
        let edits = r["edits"].as_array().expect("edits");
        edits.iter().any(|e| e["field"] == "severity")
    };
    let is_odd = |r: &Value| {
        let markers = r["markers"].as_array().expect("markers");
        markers.iter().any(|m| m == "outlier")
    };
    let undecided = |r: &&Value| r["decision"].is_null() && !is_odd(r);
    let (by_hand, members): (Vec<Value>, Vec<Value>) =
        (rows().iter().filter(undecided).cloned()).partition(own_severity);
    let key_of = |r: &Value| r["site_key"].clone();
    let members: Vec<Value> = members.iter().map(key_of).collect();
    assert!(members.len() > 1 && by_hand.len() == 1, "{by_hand:?}");
    let before = severities(&stack.store("edits")).len();
    open_the_form(&stack);
    choose(&stack, "medium");
    stack.type_into(".queue-reason-input", "", WHY);
    stack.read_the_plan();
    stack.key("Enter");
    stack.wait_for_store("the severities", "edits", |held| {
        severities(held).len() > before
    });
    stack.wait_for(
        "the form closes",
        "T.count('[data-control=\"group-severity-form\"]') === 0",
    );
    let written = severities(&stack.store("edits")).split_off(before);
    let shown = || -> Vec<Value> {
        let all = rows().into_iter();
        all.filter(|r| members.contains(&r["site_key"])).collect()
    };
    for row in shown() {
        assert_eq!(row["severity"], "medium", "{row}");
    }

    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    stack.key("c");
    let n = members.len();
    let set_together = js_str(&format!(
        "{n} rows, their severity was set together: medium."
    ));
    stack.wait_for(
        "the plan names them",
        &format!("T.has('.batch-sentence', {set_together})"),
    );
    stack.read_the_plan();
    stack.click(".queue-prompt-commit", "");
    let confirmed = |held: &Value, key: &Value| {
        let row = Row {
            key: key.as_str().expect("a key").to_string(),
            place: String::new(),
        };
        on(held, &row)
            .pop()
            .is_some_and(|d| d["state"] == "confirmed")
    };
    stack.wait_for_store("the decisions", "decisions", |held| {
        members.iter().all(|key| confirmed(held, key))
    });

    for row in shown() {
        assert_eq!(row["decision"]["state"], "confirmed", "{row}");
        assert_eq!(row["severity"], "medium", "{row}");
    }
    let own = on(
        &stack.store("decisions"),
        &Row {
            key: key_of(&by_hand[0]).as_str().expect("a key").to_string(),
            place: String::new(),
        },
    );
    assert!(own.is_empty(), "a severity of its own stays the decision");

    let zip = finish_export(&stack, start_export(&stack));
    let file = zip_json(&zip, "json/inspection.json");
    let rows = file["findings"].as_array().expect("findings");
    let shipped: Vec<&Value> = (rows.iter())
        .filter(|r| r["severity_adjustments"] == WHY)
        .collect();
    // The rows that were decided before got the severity too and were confirmed already.
    assert_eq!(shipped.len(), written.len(), "{shipped:?}");
    assert!(shipped.len() >= n);
    for row in shipped {
        assert_eq!(row["severity"], "medium", "{row}");
        assert_eq!(row["disposition_kind"], "Confirmed", "{row}");
    }
    stack.assert_no_model_calls();
}

/// Both steps taken back in the app, with no Undo bar in time: the group's pane refuses the severity
/// while the decision stands and says what to press, takes the decision back, then the severity.
#[test]
fn a_severity_and_the_decision_on_top_are_taken_back_from_the_groups_pane() {
    let stack = open(GROUP_UNDECIDED);
    let before = severities(&stack.store("edits")).len();
    let gate = || {
        let gate = get_json(&format!("{}/review/export-gate", stack.api));
        gate["held"].as_array().expect("held rows").len()
    };
    let held = gate();
    assert!(held > 0);
    open_the_form(&stack);
    choose(&stack, "medium");
    stack.type_into(".queue-reason-input", "", WHY);
    stack.read_the_plan();
    stack.key("Enter");
    stack.wait_for_store("the severities", "edits", |e| severities(e).len() > before);
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    stack.wait_for(
        "the form closes",
        "T.count('[data-control=\"group-severity-form\"]') === 0",
    );
    stack.key("c");
    stack.wait_for(
        "the plan",
        "T.has('.batch-sentence', 'set together: medium')",
    );
    stack.read_the_plan();
    stack.click(".queue-prompt-commit", "");
    let taken_back = "[data-control=\"node-unresolved\"]";
    stack.wait_for(
        "the group is decided",
        &format!("T.count({}) === 1", js_str(taken_back)),
    );
    let severity_back = "[data-control=\"group-severity-back\"]";
    stack.click(severity_back, "Take the severity back");
    stack.wait_for(
        "why not, and what to press",
        &super::queue_store::screen_says("press Take the group decision back"),
    );
    assert!(severities(&stack.store("edits")).len() > before);

    stack.click(taken_back, "Take the group decision back");
    stack.wait_for(
        "the group is not decided",
        &format!("T.count({}) === 0", js_str(taken_back)),
    );
    stack.click(severity_back, "Take the severity back");
    stack.wait_for_store("the severities went", "edits", |e| {
        severities(e).len() == before
    });
    stack.wait_for(
        "nothing is left to take back",
        &format!("T.count({}) === 0", js_str(severity_back)),
    );
    assert_eq!(gate(), held, "the rows wait as before");
    stack.assert_no_model_calls();
}
