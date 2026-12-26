//! The Queue and Review write to one decision store, clicked through in the whole app: what is
//! decided in Review shows in the Queue, and a decision the server could not take waits, is said
//! on the screen and is stored once.

use serde_json::{json, Value};

use super::queue_replaced::latest_inspection;
use super::support::{js_str, Seed, SeededProject, Stack};
use super::{node_path_of, open_subgroup};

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

/// The same, with the row merged into another one: the Queue shows it as undecided.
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

/// Open the saved inspection's results on the Queue.
fn open_queue(seed: Seed) -> Stack {
    go_to_the_queue(Stack::open_app(seed))
}

/// From the Projects home to the saved results' Queue.
pub fn go_to_the_queue(stack: Stack) -> Stack {
    stack.show_old_screens();
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.click("[data-test='open-project']", "");
    stack.click("button", "Continue where you left off");
    stack.open_queue_tab();
    stack
}

const UNDECIDED_SHOWN: &str = "/Undecided \\d+ of \\d+/.test(document.body.innerText)";

fn undecided(stack: &Stack) -> i64 {
    stack.wait_for("the Queue's counts", UNDECIDED_SHOWN);
    stack
        .js("Number(document.body.innerText.match(/Undecided (\\d+) of/)[1])")
        .as_i64()
        .expect("a count")
}

fn wait_undecided(stack: &Stack, count: i64) {
    stack.wait_for(
        &format!("the Queue to count {count} undecided"),
        &format!("document.body.innerText.includes('Undecided {count} of')"),
    );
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

/// Put the Queue's cursor on the row.
fn go_to_the_row(stack: &Stack) {
    let header = "tr.chorale-group-header";
    let row = ".queue-split-table tbody tr:not(.chorale-group-header)";
    stack.wait_for(
        "the Queue's groups",
        &format!("T.all('{header}').some(e => e.textContent.includes('{RULE}'))"),
    );
    // A group that is open from an earlier visit stays open.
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

/// By mouse: a row is confirmed in Review, and the Queue counts it when the reviewer comes back.
#[test]
fn a_decision_made_in_review_shows_in_the_queue() {
    let stack = open_queue(SAVED);
    let before = undecided(&stack);
    stack.open_review();
    let (category, rule, sub, rows) = node_path_of(&stack, RULE, FILE, LINE);
    open_subgroup(&stack, &category, &rule, &sub, rows);
    stack.click(".site-row .col-loc", &format!("{FILE}:{LINE}"));
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    stack.wait_for_store("the decision", "decisions", |held| {
        on_the_row(held).len() == 1
    });

    stack.open_queue_tab();
    wait_undecided(&stack, before - 1);
    assert_eq!(on_the_row(&stack.store("decisions")).len(), 1);
    stack.assert_no_model_calls();
}

/// By keyboard: the tabs with Enter, the row with C.
#[test]
fn the_same_visit_to_review_by_keyboard() {
    let stack = open_queue(SAVED);
    let before = undecided(&stack);
    stack.open_review_by_keyboard();
    let (category, rule, sub, rows) = node_path_of(&stack, RULE, FILE, LINE);
    open_subgroup(&stack, &category, &rule, &sub, rows);
    stack.click(".site-row .col-loc", &format!("{FILE}:{LINE}"));
    stack.wait_for(
        "the row under the cursor",
        "T.count('.site-row.focused') === 1",
    );
    stack.key("c");
    stack.wait_for_store("the decision", "decisions", |held| {
        on_the_row(held).len() == 1
    });
    stack.open_queue_tab_by_keyboard();
    wait_undecided(&stack, before - 1);
    stack.assert_no_model_calls();
}

/// The finding of a check that calls no model and is not wired into CI yet: its detail window says
/// so and does not call it an AI finding.
#[test]
fn the_detail_window_of_a_preview_finding_does_not_say_ai() {
    let stack = open_queue(PREVIEW);
    go_to_the_row(&stack);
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
/// stored, also after a visit to Review, and it is stored once when the server is back.
#[test]
fn a_decision_waits_for_a_server_that_goes_away() {
    let stack = open_queue(SAVED);
    let (before, held) = (undecided(&stack), records(&stack));
    go_to_the_row(&stack);
    stack.server_away(true);
    stack.click(".pane-dispose", "Confirmed");
    stack.wait_for("the line", &screen_says(NOT_STORED));
    wait_undecided(&stack, before - 1);

    stack.open_review_without_the_server();
    stack.open_queue_tab();
    wait_undecided(&stack, before - 1);
    assert!(
        stack.js_bool(&screen_says(NOT_STORED)),
        "{}",
        stack.page_text()
    );
    assert_eq!(records(&stack), held, "nothing reached the server");

    stack.server_away(false);
    stack.wait_for("the line leaves", &format!("!{}", screen_says(NOT_STORED)));
    assert_eq!(on_the_row(&stack.store("decisions")).len(), 1);
    assert_eq!(records(&stack), held + 1);
    wait_undecided(&stack, before - 1);
    stack.assert_no_model_calls();
}

/// The server goes away with a decision waiting and **Propose rules** fails for it. The results and
/// the decision stay on the screen through the failure and through **Retry**, and the decision is
/// stored once.
#[test]
fn a_decision_waits_through_a_failed_propose_rules_and_its_retry() {
    let stack = open_queue(SAVED);
    let (before, held) = (undecided(&stack), records(&stack));
    go_to_the_row(&stack);
    stack.server_away(true);
    stack.click(".pane-dispose", "Confirmed");
    stack.wait_for("the line", &screen_says(NOT_STORED));
    wait_undecided(&stack, before - 1);

    stack.press_propose_rules();
    stack.wait_for("the failure", "T.count('.propose-failure') === 1");
    wait_undecided(&stack, before - 1);
    assert_eq!(records(&stack), held, "nothing reached the server");

    stack.server_away(false);
    stack.click(".propose-failure .propose-retry", "Retry");
    stack.wait_for("the failure leaves", "T.count('.propose-failure') === 0");
    stack.wait_for_propose_on();
    stack.wait_for_store("the decision", "decisions", |held| {
        on_the_row(held).len() == 1
    });
    stack.wait_for("the line leaves", &format!("!{}", screen_says(NOT_STORED)));
    wait_undecided(&stack, before - 1);
    assert_eq!(records(&stack), held + 1, "stored once");
    stack.assert_no_model_calls();
}

/// The app was closed with a decision waiting: opening the inspection again stores it.
#[test]
fn a_restart_stores_the_decision_that_waited() {
    let stack = open_queue(WAITING);
    stack.wait_for_store("the decision that waited", "decisions", |held| {
        on_the_row(held).len() == 1
    });
    let shown = undecided(&stack);
    stack.open_review();
    stack.open_queue_tab();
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

/// Take the last decision back in the Queue.
fn undo(stack: &Stack) {
    stack.click(".pane-undo-btn", "Undo");
}

const ELSEWHERE: &str = "was decided again elsewhere";

/// The row was merged in Review. The reviewer confirms it in the Queue, takes that back and makes
/// it tech debt: that is stored, and nobody is said to have decided it.
#[test]
fn a_merged_row_is_decided_again_after_an_undo() {
    let stack = open_queue(MERGED);
    let before = undecided(&stack);
    go_to_the_row(&stack);
    stack.click(".pane-dispose", "Confirmed");
    stack.wait_for_store("the first decision", "decisions", |held| {
        in_force(held).is_some_and(|d| d["state"] == "confirmed")
    });
    undo(&stack);
    stack.wait_for_store("the merge again", "decisions", |held| {
        in_force(held).is_some_and(|d| d["state"]["merged_into"].is_string())
    });
    wait_undecided(&stack, before);

    go_to_the_row(&stack);
    stack.click(".pane-dispose", "Tech debt");
    stack.wait_for_store("the second decision", "decisions", |held| {
        in_force(held).is_some_and(|d| d["state"] == "tech_debt_later")
    });
    wait_undecided(&stack, before - 1);
    assert!(
        !stack.js_bool(&screen_says(ELSEWHERE)),
        "{}",
        stack.page_text()
    );
    stack.assert_no_model_calls();
}

/// Confirm the row with the answer lost, and keep the server away so the app cannot find out yet.
fn confirm_with_the_answer_lost(stack: &Stack) {
    go_to_the_row(stack);
    stack.lose_answer("/decisions");
    stack.click(".pane-dispose", "Confirmed");
    stack.wait_for_store("the decision", "decisions", |held| {
        on_the_row(held).len() == 1
    });
    stack.server_away(true);
    stack.wait_for("the line", &screen_says(NOT_STORED));
}

/// The server stored the decision and the app never heard of it. The reviewer takes it back
/// meanwhile: it is taken back in the store too.
#[test]
fn a_decision_whose_answer_was_lost_is_taken_back_in_the_store_too() {
    let stack = open_queue(SAVED);
    let before = undecided(&stack);
    confirm_with_the_answer_lost(&stack);
    undo(&stack);
    wait_undecided(&stack, before);

    stack.server_away(false);
    stack.wait_for_store("the undo", "decisions", |held| in_force(held).is_none());
    stack.wait_for("the line leaves", &format!("!{}", screen_says(NOT_STORED)));
    wait_undecided(&stack, before);
    assert_eq!(on_the_row(&stack.store("decisions")).len(), 1);
    stack.assert_no_model_calls();
}

/// The same with another decision: it goes over the first one, which is the reviewer's own.
#[test]
fn a_change_of_mind_after_a_lost_answer_is_stored() {
    let stack = open_queue(SAVED);
    let before = undecided(&stack);
    confirm_with_the_answer_lost(&stack);
    undo(&stack);
    wait_undecided(&stack, before);
    go_to_the_row(&stack);
    stack.click(".pane-dispose", "Tech debt");
    wait_undecided(&stack, before - 1);

    stack.server_away(false);
    stack.wait_for_store("the second decision", "decisions", |held| {
        in_force(held).is_some_and(|d| d["state"] == "tech_debt_later")
    });
    stack.wait_for("the line leaves", &format!("!{}", screen_says(NOT_STORED)));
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
fn the_decision_buttons_stay_where_they_are_when_the_pane_takes_the_focus() {
    let stack = open_queue(SAVED);
    go_to_the_row(&stack);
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

/// The same in Review in a narrow window, where the detail is under the table and its keys' line.
/// The buttons of the other two lanes do not depend on a line above them.
#[test]
fn the_decision_buttons_of_review_stay_where_they_are_when_the_keys_go_off() {
    let stack = Stack::open(Seed::Base);
    stack.show_old_screens();
    stack.set_window(1000, 900);
    let top = |button: &str| {
        stack.js_string(&format!(
            "String(document.querySelector('{button}').getBoundingClientRect().top)"
        ))
    };
    let stays = |lane: &str, region: &str, button: &str| {
        stack.wait_for(lane, &format!("T.count('{button}') > 0"));
        stack.js(&format!(
            "document.getElementById('{region}').focus({{ preventScroll: true }})"
        ));
        stack.wait_for("the keys on", "T.count('.tree-keys .pane-keys.armed') > 0");
        let on = top(button);
        stack.js("document.activeElement.blur()");
        stack.wait_for("the keys off", "T.count('.tree-keys .pane-keys.off') > 0");
        assert_eq!(on, top(button), "{lane}");
    };
    let (category, rule, sub, rows) = node_path_of(&stack, RULE, FILE, LINE);
    open_subgroup(&stack, &category, &rule, &sub, rows);
    stack.click(".site-row .col-loc", &format!("{FILE}:{LINE}"));
    stays(
        "the detail in the tree",
        "camerata-tree-region",
        ".site-detail-actions .pane-dispose",
    );
    stack.click(".triage-tab", "Escalations");
    stack.wait_for("a queue row", "T.count('.queue-row') > 0");
    stack.click(".queue-row .col-loc", "");
    stays(
        "the detail of an escalation",
        "camerata-queue-region",
        ".review-queue-right .pane-dispose",
    );
    stack.click(".triage-tab", "Engine Check");
    stays("the engine card", "camerata-engine-region", ".engine-yes");
}
