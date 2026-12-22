//! #1587: every finding loads by itself, the search covers all of them and scrolling stays smooth,
//! clicked through in a real browser on an inspection of 30,000 more findings.
//!
//! One test and not five: the seed and the loading are the slow part, and what is checked
//! happens during the loading (a decision, the place of the row under the pointer) or after it
//! (the count, the search, the keys, the mouse wheel).

use std::time::{Duration, Instant};

use headless_chrome::protocol::cdp::Input;

use super::support::{self, Seed, Stack};
use super::{node_path_of, open_subgroup, place_of, Model};

/// The base project and 30,000 generated sites in 40 rules, 750 in each: two pages a rule.
const SCALE_30K: Seed = Seed::variant("scale-30k");

/// How long the 30,000 findings may take to load by themselves. Most of it is the server's: it
/// builds the inspection's rows again for each page (#1172).
const LOAD_BUDGET: Duration = Duration::from_secs(900);

/// How long until the first groups are in the table. A debug build of the server takes about 15
/// seconds for each answer at this size and the lane reads three at once (#1172).
const FIRST_BUDGET: Duration = Duration::from_secs(300);

/// What 200 presses of Down may take, until the cursor is on the 200th row.
const KEYS_BUDGET: Duration = Duration::from_secs(60);

/// What a run of the mouse wheel through 20,000 pixels may take, until rows fill the table.
const WHEEL_BUDGET: Duration = Duration::from_secs(30);

/// The count line ("Loaded 12,500 of 30,112", "30,112 findings"), and whether it is still loading.
const COUNT_LINE: &str =
    "(document.querySelector('.review-feed-progress, .review-feed-count') || {textContent: ''}).textContent";

/// The findings loaded so far, from the count line.
fn loaded(stack: &Stack) -> usize {
    let line = stack.js_string(COUNT_LINE);
    let line = line.strip_prefix("Loaded ").unwrap_or(&line);
    line.split(' ')
        .next()
        .unwrap_or_default()
        .replace(',', "")
        .parse()
        .unwrap_or(0)
}

fn still_loading(stack: &Stack) -> bool {
    stack.js_bool("T.count('.review-feed-progress') === 1")
}

fn pick_order(stack: &Stack, slug: &str) {
    stack.js(&format!(
        "(() => {{ const s = document.querySelector('[data-control=\"review-order\"]'); \
         s.value = '{slug}'; s.dispatchEvent(new Event('change', {{ bubbles: true }})); return 1; }})()"
    ));
}

/// Send a mouse event to the page at (`x`, `y`): a move of the pointer, or a turn of the wheel.
fn mouse(stack: &Stack, x: f64, y: f64, wheel: Option<f64>) {
    stack
        .tab
        .call_method(Input::DispatchMouseEvent {
            Type: if wheel.is_some() {
                Input::DispatchMouseEventTypeOption::MouseWheel
            } else {
                Input::DispatchMouseEventTypeOption::MouseMoved
            },
            x,
            y,
            modifiers: None,
            timestamp: None,
            button: None,
            buttons: None,
            click_count: None,
            force: None,
            tangential_pressure: None,
            tilt_x: None,
            tilt_y: None,
            twist: None,
            delta_x: wheel.map(|_| 0.0),
            delta_y: wheel,
            pointer_Type: None,
        })
        .expect("Chrome takes the mouse event");
}

/// The middle of the table's own scroller, on the page.
fn table_middle(stack: &Stack) -> (f64, f64) {
    let at = stack.js_string(
        "(() => { const r = document.querySelector('.review-table [id^=\"chorale-scroll-\"]').getBoundingClientRect(); \
         return JSON.stringify([r.left + r.width / 2, r.top + r.height / 2]); })()",
    );
    let at: Vec<f64> = serde_json::from_str(&at).expect("a point");
    (at[0], at[1])
}

/// The row under the page point: its site and its top edge. Empty when there is no row there.
fn row_at(stack: &Stack, (x, y): (f64, f64)) -> (String, f64) {
    let seen = stack.js_string(&format!(
        "(() => {{ const e = document.elementFromPoint({x}, {y}); const r = e && e.closest('tr.site-row'); \
         return JSON.stringify(r ? [r.querySelector('.col-loc').textContent, r.getBoundingClientRect().top] : ['', 0]); }})()"
    ));
    serde_json::from_str(&seen).expect("a row and its top")
}

#[test]
fn thirty_thousand_findings_load_by_themselves_and_the_reviewer_works_meanwhile() {
    let model = Model::load();
    let started = Instant::now();
    let stack = Stack::open_streaming(SCALE_30K);
    let first = |what: &str, expr: &str| {
        while !stack.js_bool(expr) {
            assert!(started.elapsed() < FIRST_BUDGET, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(200));
        }
    };
    first(
        "the table loading with its first group in",
        "T.count('.review-feed-progress') === 1 && T.count('.tree-node') > 0",
    );

    // A decision made while findings load.
    let site = model.site("sql-02");
    let place = place_of(&model, "sql-02");
    let (rule, path, line) = (
        site["rule_id"].as_str().unwrap(),
        site["path"].as_str().unwrap(),
        site["line"].as_u64().unwrap(),
    );
    let (cat, rule_node, sub, rows) = node_path_of(&stack, rule, path, line);
    let node_row = format!(
        "T.count('tr:has(.tree-node[data-node=\"{}\"])') === 1",
        super::token(&cat)
    );
    first("the group read", &node_row);
    open_subgroup(&stack, &cat, &rule_node, &sub, rows);
    stack.click(".site-row .col-loc", &place);
    stack.wait_for("the key scope armed", "T.has('.pane-keys.armed', '')");
    stack.key("c");
    let decided = format!(
        "[...document.querySelectorAll('.site-row')].some(r => \
         r.querySelector('.col-loc').textContent.includes({}) && /Confirmed/.test(r.textContent))",
        support::js_str(&place)
    );
    stack.wait_for("the row confirmed", &decided);
    assert!(
        still_loading(&stack),
        "the decision was made while it loads"
    );

    // Export CSV pressed now waits for the rest: it says so and saves nothing yet.
    let csv = stack.data.path().join("all.csv");
    let saves = stack.platform_calls().len();
    stack.script_platform(&serde_json::json!({ "saves": [csv] }));
    stack.click("[data-control=\"review-export-csv\"]", "Export CSV");
    stack.wait_text(
        "[data-control=\"review-export-csv\"]",
        "Loading the rest first",
    );
    assert!(still_loading(&stack), "Export was pressed while it loads");
    assert_eq!(stack.platform_calls().len(), saves, "nothing saved yet");

    // The flat order draws every row, so a page that lands above adds its rows above. The row under
    // the pointer stays where it is while thousands come in.
    pick_order(&stack, "flat");
    stack.wait_for(
        "the flat table",
        "T.count('.review-table tr.chorale-group-header') === 0 && T.count('.site-row') > 5",
    );
    let middle = table_middle(&stack);
    mouse(&stack, middle.0, middle.1, None);
    for _ in 0..8 {
        mouse(&stack, middle.0, middle.1, Some(600.0));
        std::thread::sleep(Duration::from_millis(120));
    }
    std::thread::sleep(Duration::from_millis(1_500));
    let held = row_at(&stack, middle);
    let from = loaded(&stack);
    assert!(!held.0.is_empty(), "a row is under the pointer");
    let wait = Instant::now();
    while loaded(&stack) < from + 2_500 && still_loading(&stack) && wait.elapsed() < LOAD_BUDGET {
        std::thread::sleep(Duration::from_millis(200));
        let now = row_at(&stack, middle);
        assert_eq!(now.0, held.0, "another row came under the pointer");
        assert!(
            (now.1 - held.1).abs() < 1.5,
            "the row under the pointer moved from {} to {}",
            held.1,
            now.1
        );
    }
    let grew = loaded(&stack) - from;
    assert!(grew >= 2_000, "only {grew} findings landed meanwhile");

    // It loads to the end with nothing pressed, and says how many there are.
    while still_loading(&stack) && started.elapsed() < LOAD_BUDGET {
        std::thread::sleep(Duration::from_millis(500));
    }
    let load = started.elapsed();
    let line = stack.js_string(COUNT_LINE);
    assert!(
        line.ends_with(" findings") && !line.contains("Loaded"),
        "{line}"
    );
    let total = loaded(&stack);
    assert!(total >= 30_000, "{line}");
    assert_eq!(stack.js("T.count('.review-feed-failed')").as_u64(), Some(0));
    stack.wait_for(
        "every row shown",
        &format!(
            "document.querySelector('.review-shown').textContent.replace(/,/g, '').startsWith('{total} of {total} rows shown')"
        ),
    );

    // The export pressed at the start: one file, with every finding in it.
    stack.wait_for_platform_call("the CSV saved", saves, "save_file");
    let csv = std::fs::read_to_string(&csv).expect("the saved CSV");
    assert_eq!(csv.lines().count(), total + 1, "a header and every row");
    stack.wait_text("[data-control=\"review-export-csv\"]", "Export CSV");

    // 200 presses of Down, from the first row.
    stack.js("document.querySelector('.review-table [id^=\"chorale-scroll-\"]').scrollTop = 0");
    stack.wait_for(
        "the first row drawn",
        "T.count('tr.site-row[data-chorale-index=\"0\"]') === 1",
    );
    stack.click("tr.site-row[data-chorale-index=\"0\"] .col-loc", "");
    stack.wait_for(
        "the cursor on the first row",
        "T.count('tr.site-row.focused[data-chorale-index=\"0\"]') === 1",
    );
    let keys = Instant::now();
    for _ in 0..200 {
        stack.key("ArrowDown");
    }
    stack.wait_for(
        "the cursor 200 rows down and on screen",
        "(() => { const r = document.querySelector('tr.site-row.focused[data-chorale-index=\"200\"]'); if (!r) return false; \
         const b = document.querySelector('.review-table [id^=\"chorale-scroll-\"]').getBoundingClientRect(); \
         const at = r.getBoundingClientRect(); return at.top >= b.top - 1 && at.bottom <= b.bottom + 1; })()",
    );
    let keys = keys.elapsed();

    // The mouse wheel, 40 turns of 500 pixels: rows fill the table when it stops.
    let from = stack
        .js("document.querySelector('.review-table [id^=\"chorale-scroll-\"]').scrollTop")
        .as_f64()
        .unwrap();
    let middle = table_middle(&stack);
    let wheel = Instant::now();
    for _ in 0..40 {
        mouse(&stack, middle.0, middle.1, Some(500.0));
    }
    stack.wait_for(
        "the table 15,000 pixels further, filled with rows",
        &format!(
            "(() => {{ const s = document.querySelector('.review-table [id^=\"chorale-scroll-\"]'); const b = s.getBoundingClientRect(); \
             const at = y => {{ const e = document.elementFromPoint(b.left + b.width / 2, y); return !!(e && e.closest('tr.site-row')); }}; \
             return s.scrollTop > {from} + 15000 && at(b.top + 60) && at(b.top + b.height / 2) && at(b.bottom - 30); }})()"
        ),
    );
    let wheel = wheel.elapsed();

    // The search reaches a finding of the last page of its rule: file299 holds the last hundred.
    stack.type_into(".review-search", "", "file299");
    stack.wait_for(
        "the hundred findings of the last file",
        "/^100 of /.test(document.querySelector('.review-shown').textContent)",
    );
    stack.type_into(".review-search", "", "");

    // The decision made at the start still stands, on the page and on the server.
    stack.type_into(".review-search", "", path);
    stack.wait_for("the decision still there", &decided);
    let page = support::get_json(&format!("{}/review/sites?node={sub}&limit=500", stack.api));
    let row = page["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["path"] == path && r["line"] == line)
        .expect("the decided row");
    assert!(!row["decision"].is_null(), "{row}");

    eprintln!("30k: loaded in {load:?}, 200 keys in {keys:?}, the wheel in {wheel:?}");
    assert!(load < LOAD_BUDGET, "the loading took {load:?}");
    assert!(keys < KEYS_BUDGET, "200 cursor moves took {keys:?}");
    assert!(wheel < WHEEL_BUDGET, "the wheel took {wheel:?}");
}
