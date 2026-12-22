//! Decision keys pressed one after another (review of PR 1683, must-fix 1): under every tab that a
//! decision takes a row out of, and in both orders, a key only ever decides the row that shows
//! the cursor. The saved decisions are read back from the server after each press.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use super::support::{self, Seed, Stack};
use super::{open_subgroup, token};

/// Every live decision the server holds, by the row's name in the page.
fn live(stack: &Stack) -> BTreeMap<String, String> {
    records(stack)
        .into_iter()
        .filter(|d| d["revoked_at"].is_null() && d["scope"] == "site")
        .map(|d| {
            (
                token(d["key"].as_str().expect("a key")),
                d["state"].to_string(),
            )
        })
        .collect()
}

fn records(stack: &Stack) -> Vec<serde_json::Value> {
    support::get_json(&format!("{}/decisions", stack.api))["decisions"]
        .as_array()
        .expect("the decision records")
        .clone()
}

/// How many records the row has, the replaced ones too: a second write shows here even when it
/// saves the same state again.
fn written(stack: &Stack, row: &str) -> usize {
    records(stack)
        .iter()
        .filter(|d| d["key"].as_str().is_some_and(|k| token(k) == row))
        .count()
}

/// The rows on screen, by name, top to bottom.
fn rows(stack: &Stack) -> Vec<String> {
    let list =
        stack.js_string("JSON.stringify(T.all('.site-row .site-loc').map(e => e.dataset.site))");
    serde_json::from_str(&list).expect("a list of rows")
}

/// The rows of a place with two rules: a decision key asks there which of them it is about, so
/// they are not the plain rows this test decides (`place_ruling` covers them).
fn place_rows(stack: &Stack) -> BTreeSet<String> {
    let tree = support::get_json(&format!("{}/review/tree", stack.api));
    let mut out = BTreeSet::new();
    for node in tree["nodes"].as_array().expect("nodes") {
        if node["level"] != "subgroup" {
            continue;
        }
        let id = node["id"].as_str().expect("an id");
        let page = support::get_json(&format!("{}/review/sites?node={id}&limit=500", stack.api));
        for row in page["rows"].as_array().expect("rows") {
            let carries = row["carries"].as_array().is_some_and(|c| !c.is_empty());
            if carries || row["carried_by"].is_string() || row["carried_by"].is_object() {
                out.insert(token(row["site_key"].as_str().expect("a key")));
            }
        }
    }
    out
}

fn state_of(key: &str) -> String {
    match key {
        "c" => "\"confirmed\"",
        "t" => "\"tech_debt_later\"",
        other => panic!("{other} asks for a reason first"),
    }
    .to_string()
}

fn wait_saved(stack: &Stack, row: &str, key: &str) {
    let want = state_of(key);
    for _ in 0..100 {
        if live(stack).get(row) == Some(&want) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("{row} was never saved as {want}: {:?}", live(stack));
}

/// Under `tab`: decide the first plain row, press a second decision key twice (once at once, once when
/// the row has left the table), then go Down and decide the next plain row.
fn work_down(stack: &Stack, places: &BTreeSet<String>, tab: &str, first: &str, second: &str) {
    stack.click(&format!("[data-tab=\"{tab}\"]"), "");
    stack.wait_for(
        &format!("the {tab} tab with a row"),
        &format!(
            "T.count('.review-tab.active[data-tab=\"{tab}\"]') === 1 && T.count('.site-row') > 0"
        ),
    );
    let plain: Vec<String> = rows(stack)
        .into_iter()
        .filter(|r| !places.contains(r))
        .collect();
    let row = plain
        .first()
        .unwrap_or_else(|| panic!("{tab}: no plain row"));
    let place = format!(".site-row .site-loc[data-site=\"{row}\"]");
    stack.click(&place, "");
    stack.wait_for(
        "the cursor on the row and the keys armed",
        &format!(
            "T.has('.pane-keys.armed', '') && T.count({}) === 1",
            support::js_str(&place.replace(".site-row", ".site-row.focused"))
        ),
    );
    let before = live(stack);
    let had = written(stack, row);

    stack.key(first);
    stack.key(second);
    stack.wait_for(
        &format!("the decided row to leave the {tab} tab"),
        &format!("T.count({}) === 0", support::js_str(&place)),
    );
    stack.key(second);
    wait_saved(stack, row, first);
    // A write that should not have been made has had time to land.
    std::thread::sleep(Duration::from_millis(700));
    let mut want = before;
    want.insert(row.clone(), state_of(first));
    assert_eq!(live(stack), want, "{tab}: only the row decided has changed");
    assert_eq!(written(stack, row), had + 1, "{tab}: one record, not two");
    stack.wait_text(".toast-msg", "left this tab");

    if let Some(next) = plain.get(1) {
        // Group rows (and a place's rows) may lie between the two.
        let there = format!("T.count('.site-row.focused .site-loc[data-site=\"{next}\"]') === 1");
        for _ in 0..12 {
            stack.key("ArrowDown");
            std::thread::sleep(Duration::from_millis(300));
            if stack.js_bool(&there) {
                break;
            }
        }
        stack.wait_for("the cursor on the next plain row", &there);
        stack.key(second);
        wait_saved(stack, next, second);
        want.insert(next.clone(), state_of(second));
        assert_eq!(live(stack), want, "{tab}: the next row, and it alone");
    }
}

fn decide_down_every_tab(order: &str) {
    let stack = Stack::open(Seed::Base);
    for rule in ["SEC-NO-RAW-SQL-CONCAT-1", "SEC-NO-HARDCODED-SECRETS-1"] {
        let tree = support::get_json(&format!("{}/review/tree", stack.api));
        let rule = format!("rule:{rule}");
        let node = tree["nodes"]
            .as_array()
            .expect("nodes")
            .iter()
            .find(|n| n["id"] == rule.as_str())
            .expect("the rule")
            .clone();
        open_subgroup(
            &stack,
            node["parent"].as_str().expect("a category"),
            &rule,
            &format!("{}/0", rule.replace("rule:", "sub:")),
            1,
        );
    }
    if order != "category-first" {
        stack.js(&format!(
            "(() => {{ const s = document.querySelector('[data-control=review-order]'); s.value = '{order}'; s.dispatchEvent(new Event('change', {{bubbles: true}})); return 1; }})()"
        ));
        stack.wait_for(
            "one flat list",
            "T.count('tr.chorale-group-header') === 0 && T.count('.site-row') > 0",
        );
    }
    let places = place_rows(&stack);
    for (tab, first, second) in [
        ("unresolved", "c", "t"),
        ("confirmed", "t", "c"),
        ("tech-debt", "c", "t"),
        ("false-positive", "c", "t"),
        ("ignored", "t", "c"),
        ("held", "c", "t"),
    ] {
        work_down(&stack, &places, tab, first, second);
    }
    stack.assert_no_model_calls();
}

#[test]
fn decision_keys_one_after_another_under_every_tab_category_first() {
    decide_down_every_tab("category-first");
}

#[test]
fn decision_keys_one_after_another_under_every_tab_in_the_flat_order() {
    decide_down_every_tab("flat");
}
