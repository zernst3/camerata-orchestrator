//! #1713, clicked through: two windows on one project. A finding decided by name in window A keeps
//! that decision when window B, which was opened before and still shows it undecided, decides the
//! whole group; B says how many rows kept theirs and shows them. The Queue is driven in two real
//! windows; in the lanes of Review, where a group is read when its prompt opens, the other client
//! decides while the prompt is open.

use serde_json::{json, Value};

use super::queue_headers::{go_to_the_saved_queue, QUEUE_CONTROLS};
use super::support::{js_str, Seed, Stack};
use super::{open_subgroup, token, Model};

const REASON: &str = "called by reflection";

/// What B's toast says when one row kept its decision.
const ONE_KEPT: &str = "1 row kept its own decision: it was decided elsewhere after this screen \
     read it. The screen shows that decision now.";

/// The key of the row that was decided by name.
fn key_decided_by_name(stack: &Stack) -> String {
    stack.store("decisions")["decisions"]
        .as_array()
        .expect("decisions")
        .iter()
        .find(|d| d["reason"] == REASON)
        .and_then(|d| d["key"].as_str())
        .expect("the row decided by name")
        .to_string()
}

/// Open the deviation rule's rows in the window the test is in.
fn show_the_rows(stack: &Stack) {
    stack.click_in("tr.chorale-group-header", "API-1", ".chorale-group-toggle");
    stack.wait_for(
        "the file's group",
        "T.all('tr.chorale-group-header').some(e => e.textContent.includes('src/api.rs'))",
    );
    stack.click_in(
        "tr.chorale-group-header",
        "src/api.rs",
        ".chorale-group-toggle",
    );
    stack.wait_for(
        "the three rows",
        "T.count('.queue-split-table tbody tr:not(.chorale-group-header)') >= 3",
    );
}

/// Two windows on the saved Queue. Window A then marks the row at line 20 a false positive, by
/// name; the test is left in window B, which has shown the row undecided all along.
fn decided_in_the_other_window() -> Stack {
    let mut stack = Stack::open_app(QUEUE_CONTROLS);
    go_to_the_saved_queue(&stack);
    let b = stack.open_second_window();
    go_to_the_saved_queue(&stack);
    show_the_rows(&stack);
    stack.click_in(
        ".queue-split-table tbody tr:not(.chorale-group-header)",
        "20",
        "td:nth-child(3)",
    );
    stack.click(".pane-dispose", "False positive");
    stack.type_into("#camerata-pane-reason", "", REASON);
    stack.key("Enter");
    stack.wait_for_store("window A's decision", "decisions", |d| {
        d["decisions"]
            .as_array()
            .is_some_and(|all| all.iter().any(|d| d["reason"] == REASON))
    });
    stack.use_window(b);
    stack
}

/// What the store and window B hold after B's group action, which decided the other two rows as
/// `state`.
fn assert_the_row_kept_its_decision(stack: &Stack, state: &str) {
    stack.wait_text(".toast-msg", ONE_KEPT);
    stack.wait_for_store("the other two rows", "decisions", |d| {
        d["decisions"].as_array().is_some_and(|all| {
            all.iter()
                .filter(|d| d["state"] == state && d["revoked_at"].is_null())
                .filter(|d| d["key"].as_str().is_some_and(|k| k.contains("src/api.rs")))
                .count()
                == 2
        })
    });
    let kept = live(stack, &key_decided_by_name(stack));
    assert_eq!(kept["state"], "false_positive", "{kept}");
    assert_eq!(kept["reason"], REASON, "{kept}");
    // B shows it where it is now.
    stack.click(".triage-switch .triage-tab", "False positive");
    stack.wait_for(
        "the row among window B's false positives",
        "T.all('tr.chorale-group-header, .queue-split-table tbody tr').some(e => e.textContent.includes('API-1'))",
    );
    stack.assert_no_model_calls();
}

#[test]
fn confirm_all_keeps_a_row_the_other_window_decided() {
    let stack = decided_in_the_other_window();
    stack.click(
        ".queue-hdr[data-rule=\"API-1\"] .deviation-bulk-confirm",
        "Confirm all 3",
    );
    assert_the_row_kept_its_decision(&stack, "confirmed");
}

#[test]
fn save_as_tech_debt_on_a_ticked_group_keeps_a_row_the_other_window_decided() {
    let stack = decided_in_the_other_window();
    stack.click_in("tr.chorale-group-header", "API-1", "input[type='checkbox']");
    stack.click(".findings-toolbar button", "Save as tech debt");
    assert_the_row_kept_its_decision(&stack, "tech_debt_later");
}

// ── Review ────────────────────────────────────────────────────────────────────────────────

const RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";

/// The rows of `node` a group decision writes to: undecided, and not major.
fn undecided_rows(stack: &Stack, node: &str) -> Vec<Value> {
    let page =
        super::support::get_json(&format!("{}/review/sites?node={node}&limit=50", stack.api));
    let rows: Vec<Value> = page["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .filter(|r| {
            r["decision"].is_null() && matches!(r["severity"].as_str(), Some("low" | "medium"))
        })
        .cloned()
        .collect();
    assert!(rows.len() >= 2, "two undecided rows in {node}: {page}");
    rows
}

/// The other client decides `row` by name; answers its key.
fn decide_elsewhere(stack: &Stack, row: &Value) -> String {
    let key = row["site_key"].as_str().expect("a site key").to_string();
    let (status, body) = super::support::post_json(
        &format!("{}/decisions", stack.api),
        &json!({
            "scope": "site", "key": key, "state": "false_positive", "reason": REASON,
            "seen_decision": "undecided",
        }),
    );
    assert_eq!(status, 200, "{body}");
    key
}

/// The live decision of `key`: the last one on it.
fn live(stack: &Stack, key: &str) -> Value {
    stack.store("decisions")["decisions"]
        .as_array()
        .expect("decisions")
        .iter()
        .rfind(|d| d["key"] == key && d["revoked_at"].is_null())
        .cloned()
        .unwrap_or_else(|| panic!("no live decision on {key}"))
}

/// The rule's sub-group, opened in the Tree with its label under the cursor.
fn open_the_secrets(stack: &Stack) -> String {
    let members = Model::load().subgroup_of_rule(RULE);
    let subgroup = format!("sub:{RULE}/0");
    let tree = super::support::get_json(&format!("{}/review/tree", stack.api));
    let category = tree["nodes"]
        .as_array()
        .expect("the tree's nodes")
        .iter()
        .find(|n| n["id"] == format!("rule:{RULE}"))
        .and_then(|n| n["parent"].as_str())
        .expect("the rule's category")
        .to_string();
    open_subgroup(
        stack,
        &category,
        &format!("rule:{RULE}"),
        &subgroup,
        members.len(),
    );
    stack.click(
        &format!(".tree-node[data-node=\"{}\"] .tree-label", token(&subgroup)),
        "",
    );
    subgroup
}

#[test]
fn a_group_decision_in_the_tree_keeps_a_row_decided_while_its_prompt_was_open() {
    let stack = Stack::open(Seed::Base);
    let subgroup = open_the_secrets(&stack);
    stack.click(".tree-right .pane-dispose", "Confirm all");
    stack.wait_for("the plan", "T.has('.batch-sentence', 'This writes')");
    let planned: usize = stack
        .text(".batch-sentence")
        .split_whitespace()
        .nth(2)
        .and_then(|n| n.parse().ok())
        .expect("the plan's count");
    let key = decide_elsewhere(&stack, &undecided_rows(&stack, &subgroup)[0]);

    stack.type_into(".queue-reason-input", "", "keys in the source");
    stack.click(".queue-prompt-commit", "");
    stack.wait_for_reporting(
        "the toast",
        &format!("T.has('.toast-msg', {})", js_str(ONE_KEPT)),
        |s| {
            format!(
                "{}\n{}",
                s.js_string("T.all('.toast-msg').map(e => e.textContent).join('|')"),
                live(s, &key)
            )
        },
    );
    let kept = live(&stack, &key);
    assert_eq!(kept["state"], "false_positive", "{kept}");
    assert_eq!(kept["reason"], REASON, "{kept}");
    // The undo bar counts the rows the decision wrote.
    let bar = stack.text(".tree-undo-dock");
    assert!(
        bar.contains(&format!("{} rows confirmed.", planned - 1)),
        "{bar}"
    );
    stack.assert_no_model_calls();
}

#[test]
fn a_stacked_group_in_review_keeps_a_row_decided_while_it_was_open() {
    let stack = Stack::open(Seed::Base);
    let subgroup = open_the_secrets(&stack);
    stack.key("b");
    stack.wait_for("the stacked cards", "T.count('.sk-card') > 1");
    let rows = undecided_rows(&stack, &subgroup);
    let key = decide_elsewhere(&stack, &rows[0]);
    for row in &rows[..2] {
        let card = &format!("{}:{}", row["path"].as_str().expect("a path"), row["line"]);
        let checked = format!(
            "T.all('.sk-card').some(c => c.textContent.includes({}) && c.querySelector('.sk-check-on'))",
            js_str(card)
        );
        if !stack.js_bool(&checked) {
            stack.click_in(".sk-card", card, ".sk-check");
            stack.wait_for("the card checked", &checked);
        }
    }
    stack.click(".sk-act-debt", "");
    stack.wait_for_reporting(
        "the toast",
        &format!("T.has('.toast-msg', {})", js_str(ONE_KEPT)),
        |s| {
            format!(
                "{}\n{}",
                s.js_string("T.all('.toast-msg').map(e => e.textContent).join('|')"),
                live(s, &key)
            )
        },
    );
    let kept = live(&stack, &key);
    assert_eq!(kept["state"], "false_positive", "{kept}");
    assert_eq!(kept["reason"], REASON, "{kept}");
    stack.assert_no_model_calls();
}
