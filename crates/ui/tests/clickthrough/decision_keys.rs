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

/// What the pane says the cursor is on: a group or a finding. The pane is read and not the table,
/// because the cursor can be on a group the tab hides, which no row shows.
const CURSOR: &str =
    "[...document.querySelectorAll('.node-crumb, .site-detail-crumb, .site-detail-where')]\
     .map(e => e.textContent).join(' | ')";

/// Under `tab`: decide the first plain row, press a second decision key twice (once at once, once when
/// the row has left the table), then go Down and decide the next plain row.
fn work_down(stack: &Stack, places: &BTreeSet<String>, tab: &str, first: &str, second: &str) {
    // Held is a switch beside the statuses, so it is pressed under All.
    let (button, on) = if tab == "held" {
        stack.click("[data-tab=\"all\"]", "");
        (
            "[data-control=\"review-held\"]".to_string(),
            ".review-tab.active[data-control=\"review-held\"]".to_string(),
        )
    } else {
        (
            format!("[data-tab=\"{tab}\"]"),
            format!(".review-tab.active[data-tab=\"{tab}\"]"),
        )
    };
    stack.click(&button, "");
    stack.wait_for(
        &format!("the {tab} tab with a row"),
        &format!(
            "T.count({}) === 1 && T.count('.site-row') > 0",
            support::js_str(&on)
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
            if stack.js_bool(&there) {
                break;
            }
            // One press, one step: a press made before the last one is drawn would go too far.
            let at = stack.js_string(CURSOR);
            stack.key("ArrowDown");
            stack.wait_for(
                "the cursor one step down",
                &format!("{CURSOR} !== {}", support::js_str(&at)),
            );
        }
        stack.wait_for("the cursor on the next plain row", &there);
        stack.key(second);
        wait_saved(stack, next, second);
        want.insert(next.clone(), state_of(second));
        assert_eq!(live(stack), want, "{tab}: the next row, and it alone");
    }
}

fn pick_flat(stack: &Stack) {
    stack.js(
        "(() => { const s = document.querySelector('[data-control=review-order]'); s.value = 'flat'; s.dispatchEvent(new Event('change', {bubbles: true})); return 1; })()",
    );
    stack.wait_for(
        "one flat list",
        "T.count('tr.chorale-group-header') === 0 && T.count('.site-row') > 0",
    );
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
        pick_flat(&stack);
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

/// The last review of PR 1683: in the Flat order the groups are closed. The read that follows the
/// first decision is answered before the second one is saved and lands after it. The second row
/// must not come back as undecided, and the group must be read once more.
#[test]
fn a_page_that_lands_after_the_next_decision_does_not_bring_its_row_back() {
    let stack = Stack::open(Seed::Base);
    let places = place_rows(&stack);
    pick_flat(&stack);
    stack.click("[data-tab=\"unresolved\"]", "");
    stack.wait_for(
        "the unresolved rows",
        "T.count('.review-tab.active[data-tab=\"unresolved\"]') === 1 && T.count('.site-row') > 1",
    );
    // Two plain rows of one group.
    let list = stack.js_string(
        "JSON.stringify(T.all('.site-row .site-loc').map(e => [e.dataset.node, e.dataset.site]))",
    );
    let shown: Vec<(String, String)> = serde_json::from_str(&list).expect("the rows");
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (node, row) in shown.into_iter().filter(|(_, r)| !places.contains(r)) {
        groups.entry(node).or_default().push(row);
    }
    let (group, rows) = groups
        .into_iter()
        .find(|(_, rows)| rows.len() > 1)
        .expect("a group with two plain rows");
    let tree = support::get_json(&format!("{}/review/tree", stack.api));
    let rule = tree["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .filter_map(|n| n["id"].as_str())
        .find(|id| token(id) == group)
        .and_then(|id| id.strip_prefix("sub:"))
        .and_then(|id| id.split('/').next())
        .expect("the group's rule")
        .to_string();
    let reads = |from: usize| {
        stack
            .requests_since(from)
            .iter()
            .filter(|r| r.path().ends_with("/review/sites") && r.target.contains(&rule))
            .count()
    };
    let place = |row: &str| format!(".site-row .site-loc[data-site=\"{row}\"]");
    let gone = |row: &str| format!("T.count({}) === 0", support::js_str(&place(row)));
    let decide = |row: &str, key: &str| {
        stack.click(&place(row), "");
        stack.wait_for(
            "the cursor on the row and the keys armed",
            &format!(
                "T.has('.pane-keys.armed', '') && T.count({}) === 1",
                support::js_str(&place(row).replace(".site-row", ".site-row.focused"))
            ),
        );
        stack.key(key);
        wait_saved(&stack, row, key);
        stack.wait_for("the decided row to leave", &gone(row));
    };

    let late = Duration::from_secs(8);
    stack.answer_late(&rule, late);
    let from = stack.mark();
    decide(&rows[0], "c");
    let sent = std::time::Instant::now();
    while reads(from) == 0 {
        assert!(sent.elapsed() < Duration::from_secs(20), "no read followed");
        std::thread::sleep(Duration::from_millis(50));
    }
    let read_at = std::time::Instant::now();
    let second = stack.mark();
    decide(&rows[1], "t");
    // The tree read that follows the second save is answered too, still before the late page.
    let trees = || {
        stack
            .requests_since(second)
            .iter()
            .filter(|r| r.path().ends_with("/review/tree"))
            .count()
    };
    while trees() == 0 {
        assert!(read_at.elapsed() < late, "no tree read followed the save");
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(reads(from), 1, "one read of the group is out, and no other");
    assert!(
        read_at.elapsed() < late,
        "the late page landed before the second tree read, so this proved nothing"
    );
    while read_at.elapsed() < late + Duration::from_secs(4) {
        assert!(
            stack.js_bool(&gone(&rows[1])),
            "the decided row came back as undecided"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(reads(from) > 1, "the group was not read again");
    assert_eq!(written(&stack, &rows[1]), 1, "one record");
    stack.assert_no_model_calls();
}
