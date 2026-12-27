//! The one table over the decision store, clicked through in the whole app: a decision the server
//! could not take waits, is said on its row and above the table, and is stored once.

use serde_json::{json, Value};

use super::one_table::{every_row_read, reach};
use super::queue_replaced::latest_inspection;
use super::support::{js_str, Seed, SeededProject, Stack};
use super::{node_path_of, open_subgroup, LIVE_DOCK_UNDO};

/// An undecided medium row of the base seed, alone at its place.
const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const FILE: &str = "src/orders/export.rs";
const LINE: u64 = 31;

pub const NOT_STORED: &str = "Your last decisions are not stored yet";

/// The base project with its latest inspection saved as the draft the results screen opens.
const SAVED: Seed = Seed::Base.then(save_the_inspection);

/// The same, closed while the decision on the row waited for the server.
const WAITING: Seed = Seed::Base.then(save_a_waiting_decision);

/// The same, with the row found by a rule that is in preview.
const PREVIEW: Seed = Seed::Base.then(save_a_preview_finding);

fn save_a_preview_finding(project: &SeededProject) {
    let mut report = latest_inspection(project);
    for finding in report["findings"].as_array_mut().expect("findings") {
        if finding["path"] == FILE && finding["line"] == LINE {
            finding["preview"] = json!(true);
        }
    }
    project.post(
        &project.draft_path(),
        &json!({ "scan": report, "audit": report }),
    );
}

fn save_the_inspection(project: &SeededProject) {
    let report = latest_inspection(project);
    project.post(
        &project.draft_path(),
        &json!({ "scan": report, "audit": report }),
    );
}

fn save_a_waiting_decision(project: &SeededProject) {
    let report = latest_inspection(project);
    let key = report["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .find(|f| f["path"] == FILE && f["line"] == LINE)
        .and_then(|f| f["site_key"].as_str())
        .expect("the row has a key")
        .to_string();
    // An old draft's decisions were moved to the store long ago: what it holds now is a queue.
    project.post(
        &format!("/api/projects/{}/decisions", project.project),
        &json!({ "migrated_from_draft": true, "dispositions": {} }),
    );
    project.post(
&project.draft_path(),
        &json!({
            "scan": report, "audit": report,
            "dispositions": { key.clone(): { "state": "Confirmed", "reason": "", "bucket": "Later" } },
            "pending_stamps": { key: { "run_id": "", "at": "2026-12-22T09:00:00Z", "seen": "" } },
        }),
    );
}

/// The same, with the row merged into another one.
const MERGED: Seed = Seed::Base.then(save_with_the_row_merged);

fn save_with_the_row_merged(project: &SeededProject) {
    save_the_inspection(project);
    let report = latest_inspection(project);
    let findings = report["findings"].as_array().expect("findings");
    let on_the_row = |f: &&Value| f["path"] == FILE && f["line"] == LINE;
    let row = findings.iter().find(on_the_row).expect("the row");
    let target = findings
        .iter()
        .find(|f| f["rule_id"] == RULE && !on_the_row(f))
        .expect("another row of the rule");
    project.post(
        &format!("/api/projects/{}/decisions", project.project),
        &json!({
            "scope": "site", "key": row["site_key"], "reason": "same cause",
            "state": { "merged_into": target["site_key"] },
        }),
    );
}

/// Open the saved inspection's results on the table.
fn open_table(seed: Seed) -> Stack {
    let stack = Stack::open_app(seed);
    reach(&stack);
    stack
}

/// From the Projects home to the saved results' old Queue.
fn go_to_the_old_queue(stack: Stack) -> Stack {
    stack.show_old_screens();
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.click("[data-test='open-project']", "");
    stack.click("button", "Continue where you left off");
    stack.open_queue_tab();
    stack
}

/// How many rows say that their decision is not stored yet.
const ROWS_THAT_WAIT: &str = "T.count('.site-row [data-control=\"decision-not-stored\"]')";

/// Wait until the strip above the table shows its numbers.
fn the_strip_counts(stack: &Stack) {
    stack.wait_text(".review-strip", "Undecided");
}

fn undecided(stack: &Stack) -> usize {
    stack.strip().unresolved
}

fn wait_undecided(stack: &Stack, count: usize) {
    stack.wait_on_state(
        &format!("the page to count {count} undecided"),
        || undecided(stack) == count,
        || stack.text(".review-strip"),
    );
}

/// The page says above the table and on the one row that a decision waits. The numbers are what is
/// stored, so they do not move.
fn one_row_waits(stack: &Stack) {
    stack.wait_for("the line", &screen_says(NOT_STORED));
    stack.wait_for("the row to say so", &format!("{ROWS_THAT_WAIT} === 1"));
}

/// Neither says it any more.
fn no_row_waits(stack: &Stack) {
    stack.wait_for("the line leaves", &format!("!{}", screen_says(NOT_STORED)));
    stack.wait_for("no row waits", &format!("{ROWS_THAT_WAIT} === 0"));
}

/// Press one of the decision buttons of the row in the pane.
fn decide(stack: &Stack, label: &str) {
    stack.click(".site-detail-actions .pane-dispose", label);
}

fn records(stack: &Stack) -> usize {
    stack.store("decisions")["decisions"]
        .as_array()
        .map_or(0, Vec::len)
}

/// The records on the row, as the store's file has them.
fn on_the_row(held: &Value) -> Vec<Value> {
    held["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["scope"] == "site" && d["key"].as_str().is_some_and(|k| k.contains(FILE)))
        .cloned()
        .collect()
}

/// Put the table's cursor on the row. A group that is open stays open.
fn go_to_the_row(stack: &Stack) {
    let (category, rule, sub, rows) = node_path_of(stack, RULE, FILE, LINE);
    open_subgroup(stack, &category, &rule, &sub, rows);
    to_the_open_row(stack);
}

/// The same when its group is on the screen already: it asks the server nothing.
fn to_the_open_row(stack: &Stack) {
    stack.click(".site-row .col-loc", &format!("{FILE}:{LINE}"));
    stack.wait_text(".site-detail .site-detail-where", FILE);
}

/// Put the old Queue's cursor on the row.
fn go_to_the_old_row(stack: &Stack) {
    let header = "tr.chorale-group-header";
    let row = ".queue-split-table tbody tr:not(.chorale-group-header)";
    stack.wait_for(
        "the Queue's groups",
        &format!("T.all('{header}').some(e => e.textContent.includes('{RULE}'))"),
    );
    for (group, inside, text) in [(RULE, header, FILE), (FILE, row, "export.rs")] {
        let shows = format!("T.all('{inside}').some(e => e.textContent.includes('{text}'))");
        if !stack.js_bool(&shows) {
            stack.click_in(header, group, ".chorale-group-toggle");
        }
        stack.wait_for(text, &shows);
    }
    stack.click_in(row, "export.rs", "td:nth-child(3)");
}

pub fn screen_says(text: &str) -> String {
    format!("document.body.innerText.includes({})", js_str(text))
}

/// By mouse: a row is confirmed, another list is looked at, and the table still has the decision
/// and counts it once.
#[test]
fn a_decision_is_there_after_a_look_at_another_list() {
    let stack = open_table(SAVED);
    the_strip_counts(&stack);
    let before = undecided(&stack);
    go_to_the_row(&stack);
    decide(&stack, "Confirmed");
    stack.wait_for_store("the decision", "decisions", |held| {
        on_the_row(held).len() == 1
    });
    stack.show_view("Rule options");
    stack.show_view("Queue");
    every_row_read(&stack);
    wait_undecided(&stack, before - 1);
    to_the_open_row(&stack);
    stack.wait_for(
        "the decision on the row",
        "T.has('.site-row.focused .dec-decided', 'Confirmed')",
    );
    assert_eq!(on_the_row(&stack.store("decisions")).len(), 1);
    stack.assert_no_model_calls();
}

/// By keyboard: the row with C, the lists with 5 and 1.
#[test]
fn the_same_look_at_another_list_by_keyboard() {
    let stack = open_table(SAVED);
    the_strip_counts(&stack);
    let before = undecided(&stack);
    go_to_the_row(&stack);
    stack.wait_for(
        "the row under the cursor",
        "T.count('.site-row.focused') === 1",
    );
    // The list is asked for at once, while the decision may still be on its way.
    stack.key("c");
    for (key, label) in [("5", "Rule options"), ("1", "Queue")] {
        stack.key(key);
        stack.wait_text(
            &format!(".kind-switch [data-kind='{label}'][aria-pressed='true']"),
            "",
        );
    }
    stack.wait_for_store("the decision", "decisions", |held| {
        on_the_row(held).len() == 1
    });
    wait_undecided(&stack, before - 1);
    // The table has the keyboard again, with no click in between.
    stack.wait_for(
        "the keyboard in the table",
        "document.activeElement.id === 'camerata-tree-region'",
    );
    let row = "document.querySelector('.site-row.focused .site-loc').dataset.site";
    let at = stack.js_string(row);
    stack.key("ArrowUp");
    stack.wait_for(
        "the cursor to move",
        &format!(
            "T.count('.site-row.focused') === 0 || {row} !== {}",
            js_str(&at)
        ),
    );
    stack.assert_no_model_calls();
}

/// The finding of a check that calls no model and is not wired into CI yet: its detail window says
/// so and does not call it an AI finding. The window is the old Queue's.
#[test]
fn the_detail_window_of_a_preview_finding_does_not_say_ai() {
    let stack = go_to_the_old_queue(Stack::open_app(PREVIEW));
    go_to_the_old_row(&stack);
    stack.click(".pane-full-detail", "Full detail");
    stack.wait_for("the window", "T.count('.rule-modal-tag') > 0");
    let tags = stack.js_string(
        "[...document.querySelectorAll('.rule-modal-tag')].map(e => e.textContent).join('|')",
    );
    assert!(tags.contains("preview"), "{tags}");
    assert!(!tags.contains("AI"), "{tags}");
    stack.assert_no_model_calls();
}

/// The server goes away while the reviewer decides. The screen says that the decision is not
/// stored, also after a look at another list, and it is stored once when the server is back.
#[test]
fn a_decision_waits_for_a_server_that_goes_away() {
    let stack = open_table(SAVED);
    the_strip_counts(&stack);
    let (before, held) = (undecided(&stack), records(&stack));
    go_to_the_row(&stack);
    stack.server_away(true);
    decide(&stack, "Confirmed");
    one_row_waits(&stack);

    stack.show_view("Rule options");
    assert!(
        stack.js_bool(&screen_says(NOT_STORED)),
        "{}",
        stack.page_text()
    );
    stack.show_view("Queue");
    one_row_waits(&stack);
    assert_eq!(undecided(&stack), before, "the numbers are what is stored");
    assert_eq!(records(&stack), held, "nothing reached the server");

    stack.server_away(false);
    no_row_waits(&stack);
    wait_undecided(&stack, before - 1);
    assert_eq!(on_the_row(&stack.store("decisions")).len(), 1);
    assert_eq!(records(&stack), held + 1);
    stack.assert_no_model_calls();
}

/// The server goes away with a decision waiting and **Propose rules** fails for it. The results and
/// the decision stay on the screen through the failure and through **Retry**, and the decision is
/// stored once.
#[test]
fn a_decision_waits_through_a_failed_propose_rules_and_its_retry() {
    let stack = open_table(SAVED);
    the_strip_counts(&stack);
    let (before, held) = (undecided(&stack), records(&stack));
    go_to_the_row(&stack);
    stack.server_away(true);
    decide(&stack, "Confirmed");
    one_row_waits(&stack);

    stack.press_propose_rules();
    stack.wait_for("the failure", "T.count('.propose-failure') === 1");
    one_row_waits(&stack);
    assert_eq!(records(&stack), held, "nothing reached the server");

    stack.server_away(false);
    stack.click(".propose-failure .propose-retry", "Retry");
    stack.wait_for("the failure leaves", "T.count('.propose-failure') === 0");
    stack.wait_for_propose_on();
    stack.wait_for_store("the decision", "decisions", |held| {
        on_the_row(held).len() == 1
    });
    no_row_waits(&stack);
    wait_undecided(&stack, before - 1);
    assert_eq!(records(&stack), held + 1, "stored once");
    stack.assert_no_model_calls();
}

/// The app was closed with a decision waiting: opening the inspection again stores it.
#[test]
fn a_restart_stores_the_decision_that_waited() {
    let stack = open_table(WAITING);
    stack.wait_for_store("the decision that waited", "decisions", |held| {
        on_the_row(held).len() == 1
    });
    no_row_waits(&stack);
    go_to_the_row(&stack);
    stack.wait_for(
        "the decision on the row",
        "T.has('.site-row.focused .dec-decided', 'Confirmed')",
    );
    let shown = undecided(&stack);
    stack.show_view("Rule options");
    stack.show_view("Queue");
    wait_undecided(&stack, shown);
    assert_eq!(on_the_row(&stack.store("decisions")).len(), 1);
    stack.assert_no_model_calls();
}

/// The last record of the row that is not taken back.
fn in_force(held: &Value) -> Option<Value> {
    on_the_row(held)
        .into_iter()
        .rev()
        .find(|d| d["revoked_at"].is_null())
}

/// Take the last decision back.
fn undo(stack: &Stack) {
    stack.click(LIVE_DOCK_UNDO, "Undo");
}

const ELSEWHERE: &str = "decided again elsewhere";

/// The row was merged. The reviewer confirms it, takes that back and makes it tech debt: that is
/// stored, and nobody is said to have decided it.
#[test]
fn a_merged_row_is_decided_again_after_an_undo() {
    let stack = open_table(MERGED);
    the_strip_counts(&stack);
    let before = stack.strip();
    // The seed has a merged row of its own.
    assert_eq!(before.merged, 2, "{before:?}");
    let merged = in_force(&stack.store("decisions")).expect("the row's record");
    assert!(merged["state"]["merged_into"].is_string(), "{merged}");
    go_to_the_row(&stack);
    decide(&stack, "Confirmed");
    stack.wait_for_store("the first decision", "decisions", |held| {
        in_force(held).is_some_and(|d| d["state"] == "confirmed")
    });
    undo(&stack);
    stack.wait_for_store("the merge again", "decisions", |held| {
        in_force(held).is_some_and(|d| d["state"]["merged_into"].is_string())
    });
    stack.assert_shell_counts(&before);

    go_to_the_row(&stack);
    decide(&stack, "Tech debt");
    stack.wait_for_store("the second decision", "decisions", |held| {
        in_force(held).is_some_and(|d| d["state"] == "tech_debt_later")
    });
    let mut after = before;
    after.shift(Some("merged"), "tech_debt_later");
    stack.assert_shell_counts(&after);
    assert!(
        !stack.js_bool(&screen_says(ELSEWHERE)),
        "{}",
        stack.page_text()
    );
    stack.assert_no_model_calls();
}

/// Confirm the row with the answer lost. The server is away from that moment, so the app cannot find
/// out yet: it asks again at once.
fn confirm_with_the_answer_lost(stack: &Stack) {
    go_to_the_row(stack);
    stack.lose_answer("/decisions");
    decide(stack, "Confirmed");
    stack.wait_for_store("the decision", "decisions", |held| {
        on_the_row(held).len() == 1
    });
    one_row_waits(stack);
}

const UNRESOLVED_ROW: &str = "T.count('.site-row.focused .dec-unresolved') === 1";

/// The server stored the decision and the app never heard of it. The reviewer takes it back
/// meanwhile: it is taken back in the store too.
#[test]
fn a_decision_whose_answer_was_lost_is_taken_back_in_the_store_too() {
    let stack = open_table(SAVED);
    the_strip_counts(&stack);
    let before = undecided(&stack);
    confirm_with_the_answer_lost(&stack);
    undo(&stack);
    stack.wait_for("the row undecided", UNRESOLVED_ROW);

    stack.server_away(false);
    stack.wait_for_store("the undo", "decisions", |held| in_force(held).is_none());
    no_row_waits(&stack);
    wait_undecided(&stack, before);
    assert_eq!(on_the_row(&stack.store("decisions")).len(), 1);
    stack.assert_no_model_calls();
}

/// The same with another decision: it goes over the first one, which is the reviewer's own.
#[test]
fn a_change_of_mind_after_a_lost_answer_is_stored() {
    let stack = open_table(SAVED);
    the_strip_counts(&stack);
    let before = undecided(&stack);
    confirm_with_the_answer_lost(&stack);
    undo(&stack);
    stack.wait_for("the row undecided", UNRESOLVED_ROW);
    to_the_open_row(&stack);
    decide(&stack, "Tech debt");
    stack.wait_for(
        "the second decision on the row",
        "T.has('.site-row.focused .dec-decided', 'Tech debt')",
    );

    stack.server_away(false);
    stack.wait_for_store("the second decision", "decisions", |held| {
        in_force(held).is_some_and(|d| d["state"] == "tech_debt_later")
    });
    no_row_waits(&stack);
    assert!(
        !stack.js_bool(&screen_says(ELSEWHERE)),
        "{}",
        stack.page_text()
    );
    wait_undecided(&stack, before - 1);
    stack.assert_no_model_calls();
}

/// The keys' line above the decision buttons says other things with and without the focus. The
/// buttons stay where they are, or a press on one of them is let go beside it and is lost.
#[test]
fn the_old_queues_decision_buttons_stay_where_they_are_when_the_pane_takes_the_focus() {
    let stack = go_to_the_old_queue(Stack::open_app(SAVED));
    go_to_the_old_row(&stack);
    let top = "String(document.querySelector('.pane-dispose').getBoundingClientRect().top \
               - document.querySelector('.pane-actions').getBoundingClientRect().top)";
    let focus = |to: &str, line: &str| {
        stack.js(to);
        stack.wait_for("the keys' line", &format!("T.count('{line}') > 0"));
        stack.js_string(top)
    };
    let away = focus(
        "document.activeElement.blur()",
        ".finding-pane .pane-keys.off",
    );
    let there = focus(
        "document.getElementById('camerata-finding-pane').focus()",
        ".finding-pane .pane-keys.armed",
    );
    assert_eq!(away, there);
}

/// Whether `button` stays where it is when `region` loses the focus, and with it the keys.
fn stays(stack: &Stack, lane: &str, region: &str, button: &str) {
    let top = || {
        stack.js_string(&format!(
            "String(document.querySelector('{button}').getBoundingClientRect().top)"
        ))
    };
    stack.wait_for(lane, &format!("T.count('{button}') > 0"));
    stack.js(&format!(
        "document.getElementById('{region}').focus({{ preventScroll: true }})"
    ));
    stack.wait_for("the keys on", "T.count('.tree-keys .pane-keys.armed') > 0");
    let on = top();
    stack.js("document.activeElement.blur()");
    stack.wait_for("the keys off", "T.count('.tree-keys .pane-keys.off') > 0");
    assert_eq!(on, top(), "{lane}");
}

/// The same in the one table in a narrow window, where the detail is under the table and its keys'
/// line. The Engine Check card does not depend on a line above it.
#[test]
fn the_decision_buttons_stay_where_they_are_when_the_keys_go_off() {
    let stack = Stack::open(Seed::Base);
    stack.set_window(1000, 900);
    go_to_the_row(&stack);
    stays(
        &stack,
        "the detail beside the table",
        "camerata-tree-region",
        ".site-detail-actions .pane-dispose",
    );
    stack.engine_check(true);
    stays(
        &stack,
        "the engine card",
        "camerata-engine-region",
        ".engine-yes",
    );
}

/// The old Escalations lane has the same detail under its own table.
#[test]
fn the_decision_buttons_of_the_old_lane_stay_where_they_are_when_the_keys_go_off() {
    let stack = Stack::open(Seed::Base);
    stack.show_old_screens();
    stack.set_window(1000, 900);
    stack.click(".triage-tab", "Escalations");
    stack.wait_for("a queue row", "T.count('.queue-row') > 0");
    stack.click(".queue-row .col-loc", "");
    stays(
        &stack,
        "the detail of an escalation",
        "camerata-queue-region",
        ".review-queue-right .pane-dispose",
    );
}
