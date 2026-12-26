//! A decision made in the table could not be stored yet when a client export is refused, because
//! the evidence of a row is gone (#559 with #1730). In the whole app, over the real store and the
//! real evidence check: the decision stays on the screen, is stored once when the server takes it
//! and keeps the moment it was made, and the hold shows.

use serde_json::{json, Value};

use super::one_table::reach;
use super::queue_replaced::latest_inspection;
use super::queue_store::{screen_says, NOT_STORED};
use super::recheck_hold::{drop_the_quoted_line, live_records};
use super::support::{Seed, SeededProject, Stack};
use super::{node_path_of, open_subgroup, start_export, Model};

/// The clean project, where every row is decided and the export is offered, with its inspection
/// saved as the draft the results open on.
const DECIDED: Seed = Seed::Clean.then(save_the_decided_inspection);

fn save_the_decided_inspection(project: &SeededProject) {
    let report = latest_inspection(project);
    project.post(
        &format!("/api/projects/{}/decisions", project.project),
        &json!({ "migrated_from_draft": true, "dispositions": {} }),
    );
    project.post(
        &project.draft_path(),
        &json!({ "scan": report, "audit": report }),
    );
}

const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
/// The row whose quoted line is not in the inspected commit.
const GONE: &str = "sql-04";
/// Another confirmed row of the same rule.
const OTHER: &str = "sql-12";

struct Place {
    path: String,
    line: u64,
}

fn place(model: &Model, id: &str) -> Place {
    let site = model.site(id);
    Place {
        path: site["path"].as_str().expect("a path").to_string(),
        line: site["line"].as_u64().expect("a line"),
    }
}

/// Put the table's cursor on the row at `at`.
fn go_to(stack: &Stack, at: &Place) {
    let (category, rule, sub, rows) = node_path_of(stack, RULE, &at.path, at.line);
    open_subgroup(stack, &category, &rule, &sub, rows);
    let place = format!("{}:{}", at.path, at.line);
    stack.click(".site-row .col-loc", &place);
    stack.wait_text(".site-detail .site-detail-where", &at.path);
}

/// The row under the cursor says Tech debt.
const TECH_DEBT: &str = "T.has('.site-row.focused .dec-decided', 'Tech debt')";

/// The decision that waits changes the row at `decided` from Confirmed to Tech debt.
fn refuse_an_export_while_a_decision_waits(decided: &str) {
    let model = Model::load();
    let (gone, decided) = (place(&model, GONE), place(&model, decided));
    let stack = Stack::open_app_with(DECIDED, |data| {
        drop_the_quoted_line(data, &gone.path, gone.line as usize)
    });
    reach(&stack);
    stack.wait_for(
        "the Export button",
        "T.count('.export-clear .btn-run') === 1",
    );
    go_to(&stack, &decided);
    let mut counts = stack.strip();
    let records = |held: &Value| held["decisions"].as_array().map_or(0, Vec::len);
    let stored = records(&stack.store("decisions"));

    // The server takes no decision. The row says Tech debt all the same, and the screen notes
    // every moment at which it does not.
    stack.cut_writes(Some("/decisions"));
    stack.click(".site-detail-actions .pane-dispose", "Tech debt");
    stack.wait_for("the line", &screen_says(NOT_STORED));
    stack.wait_for("the decision", TECH_DEBT);
    stack.js(&format!(
        "window.__lost = 0; new MutationObserver(() => {{ if (!({TECH_DEBT})) window.__lost += 1; }})\
         .observe(document.body, {{ childList: true, subtree: true, characterData: true }})"
    ));

    // The export is refused and finds the hold.
    start_export(&stack);
    stack.wait_for(
        "the refusal",
        "T.has('#export-refusal', 'the evidence re-check held 1 finding(s) for review')",
    );
    stack.wait_for("the held line", "T.count('.export-blocked') === 1");
    let held = stack.gate_held();
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0]["reason"], "evidence_unverified", "{held:?}");
    assert_eq!(held[0]["path"], json!(gone.path), "{held:?}");
    assert!(stack.js_bool(&screen_says(NOT_STORED)));
    assert_eq!(records(&stack.store("decisions")), stored, "still waiting");

    // The server takes decisions again: it is stored once.
    stack.cut_writes(None);
    stack.wait_for_store("the decision", "decisions", |held| {
        records(held) == stored + 1
    });
    stack.wait_for("the line leaves", &format!("!{}", screen_says(NOT_STORED)));
    stack.wait_for("the decision", TECH_DEBT);
    assert_eq!(
        stack.js("window.__lost"),
        json!(0),
        "it never left the screen"
    );
    counts.shift(Some("confirmed"), "tech_debt_later");
    stack.wait_on_state(
        "the count of tech debt",
        || stack.strip().tech_debt == counts.tech_debt,
        || stack.text(".review-strip"),
    );
    let all = stack.store("decisions");
    assert_eq!(records(&all), stored + 1, "stored once");
    let last = all["decisions"].as_array().and_then(|d| d.last()).cloned();
    let last = last.expect("the decision");
    assert_eq!(last["state"], "tech_debt_later", "{last}");
    let key = last["key"].as_str().expect("a key").to_string();
    assert!(key.contains(&decided.path), "{last}");
    assert_eq!(live_records(&stack, &key).last(), Some(&last));

    // It was made before the hold was found, whichever row it is on, so the hold stands.
    let held = stack.gate_held();
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0]["path"], json!(gone.path), "{held:?}");
    assert_eq!(stack.js("T.count('.export-blocked')"), json!(1));
    stack.assert_no_model_calls();
}

#[test]
fn a_waiting_decision_survives_an_export_refused_for_another_row() {
    refuse_an_export_while_a_decision_waits(OTHER);
}

/// The hold is on the row itself. A decision made before the hold does not release it, however
/// late it is stored.
#[test]
fn a_waiting_decision_on_the_held_row_is_stored_and_releases_nothing() {
    refuse_an_export_while_a_decision_waits(GONE);
}
