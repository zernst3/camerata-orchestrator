//! #1588: what the old Queue table did, done in the one table, clicked through in a real browser.
//!
//! * The Order select: Flat draws every row read with no group row, and the order holds over a
//!   reload (it is saved in the draft, where the Queue saved its order).
//! * Export CSV saves the rows shown, in the order shown: a search narrows the file too.
//! * The side pane cites the rule's standard.
//! * The palette decides the row in hand, takes it back, moves on, opens the viewer and the Rule
//!   Hub, which the row's rule id opens too.
//! * The palette sets the order, and the Flat view lane points at the flat order, not the Queue.

use serde_json::json;

use super::support::{self, Seed, SeededProject, Stack};

/// The rule of the fixture's `sql-02` site, and the standard the draft gives it.
const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const STANDARD: &str = "Bind every value; never build a query by joining strings";

/// The base project plus a saved draft whose proposed rules name the fixture's SQL rule, so the
/// results screen (and the one table under it) knows its standard.
pub const PARITY: Seed = Seed::variant("base").then(save_a_draft_that_names_the_rule);

fn save_a_draft_that_names_the_rule(project: &SeededProject) {
    let report = json!({
        "files_scanned": 1, "gated": false, "repos": ["acme/portal"],
        "findings": [{
            "repo": "acme/portal", "path": "src/orders/repo.rs", "line": 77, "rule_id": RULE,
            "severity": "high", "snippet": "format!(\"SELECT\")", "detail": "A query.",
            "status": "active", "kind": "defect",
        }],
        "proposed_rules": [{ "id": RULE, "title": STANDARD, "kind": "semantic", "options": [] }],
        "recommendations": {},
    });
    project.post(
        &project.draft_path(),
        &json!({ "scan": report, "audit": report }),
    );
}

/// From the Projects home (the first load or a reload), open the saved inspection's Review tab:
/// the Tree lane and its table.
pub(super) fn reach_review(stack: &Stack) {
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.click("[data-test='open-project']", "");
    stack.click("button", "Continue where you left off");
    stack.open_screen_meanwhile(&crate::support::INSPECTION);
    // Flat order has no group rows, so the tree's nodes are not waited for: the table is.
    stack.open_review_even_empty();
    wait_for_table(stack);
}

fn wait_for_table(stack: &Stack) {
    stack.wait_for(
        "the review table",
        "T.count('.review-table thead th') >= 10",
    );
}

/// Group rows drawn by the table, and the order its select shows.
const GROUP_ROWS: &str = "T.count('.review-table tr.chorale-group-header')";
const ORDER: &str = "document.querySelector('[data-control=\"review-order\"]').value";

/// Pick `slug` in the Order select, as a person picking an option does (the select's change).
pub(super) fn pick_order(stack: &Stack, slug: &str) {
    stack.pick_order(slug);
}

pub(super) fn wait_flat(stack: &Stack) {
    stack.wait_for(
        "the flat table",
        &format!(
            "{ORDER} === 'flat' && {GROUP_ROWS} === 0 && T.count('.review-table .site-row') > 0"
        ),
    );
}

/// Wait until `done` says so, or fail after 30 seconds naming `what`.
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let start = std::time::Instant::now();
    while !done() {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(30),
            "timed out waiting for {what}"
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// The number before " of " in "N of M rows shown".
fn rows_shown(stack: &Stack) -> usize {
    let text = stack.text("[data-control=\"review-shown\"]");
    text.split(" of ")
        .next()
        .and_then(|n| n.replace(',', "").trim().parse().ok())
        .unwrap_or_else(|| panic!("no count in {text:?}"))
}

/// An order picked while the results still load is kept: the tree of groups or the rows arrive
/// after it.
#[test]
fn an_order_picked_while_the_results_load_is_kept() {
    for late in ["/review/tree", "/review/sites"] {
        let stack = Stack::open_holding(Seed::Base, late, std::time::Duration::from_millis(1_500));
        stack.reload();
        pick_order(&stack, "flat");
        wait_flat(&stack);
        let mark = stack.mark();
        stack.settle(mark, &[]);
        assert_eq!(stack.js_string(ORDER), "flat", "{late}");
        assert_eq!(stack.js(GROUP_ROWS).as_u64(), Some(0), "{late}");
    }
}

#[test]
fn the_flat_order_holds_over_a_reload_and_category_first_brings_the_groups_back() {
    let stack = Stack::open_app(PARITY);
    reach_review(&stack);
    stack.wait_for(
        "Area first with its group rows",
        &format!("{ORDER} === 'category-first' && {GROUP_ROWS} > 0"),
    );

    let mark = stack.mark();
    pick_order(&stack, "flat");
    wait_flat(&stack);
    // The draft is saved before the reload (the order is in it).
    wait_until("the draft saved", || {
        stack
            .requests_since(mark)
            .iter()
            .any(|r| r.method == "POST" && r.path() == "/api/onboard/draft")
    });

    stack.reload();
    reach_review(&stack);
    wait_flat(&stack);

    pick_order(&stack, "category-first");
    stack.wait_for(
        "the group rows back",
        &format!("{ORDER} === 'category-first' && {GROUP_ROWS} > 0"),
    );
    stack.assert_no_model_calls();
}

#[test]
fn export_csv_saves_the_rows_shown_and_a_search_narrows_the_file() {
    let stack = Stack::open_app(PARITY);
    reach_review(&stack);
    // Every group's first page read: the count stops moving.
    stack.wait_for(
        "every first page read",
        "T.count('[data-control=\"review-feed-progress\"]') === 0",
    );

    let export = |name: &str| -> String {
        let before = stack.platform_calls().len();
        let path = stack.data.path().join(name);
        stack.script_platform(&json!({ "saves": [path] }));
        stack.click("[data-control=\"review-export-csv\"]", "Export CSV");
        let save = stack.wait_for_platform_call("the CSV saved", before, "save_file");
        assert_eq!(save["default_name"], "camerata-review.csv", "{save}");
        assert_eq!(save["outcome"], "Saved", "{save}");
        std::fs::read_to_string(&path).expect("the saved CSV")
    };

    let all = export("all.csv");
    let mut lines = all.lines();
    assert!(
        lines
            .next()
            .unwrap_or_default()
            .starts_with("repo,area,rule,group,"),
        "{all}"
    );
    assert_eq!(lines.count(), rows_shown(&stack), "one line per row shown");

    let every = rows_shown(&stack);
    stack.type_into(".review-search", "", "repo.rs");
    // The search is typed key by key and each key narrows the table: wait for the last one.
    let shown = all
        .lines()
        .skip(1)
        .filter(|l| l.contains("repo.rs"))
        .count();
    assert!(shown > 0 && shown < every, "{shown} of {every} rows");
    wait_until("the search narrowed the table", || {
        rows_shown(&stack) == shown
    });
    let narrowed = export("narrowed.csv");
    let body: Vec<&str> = narrowed.lines().skip(1).collect();
    assert_eq!(body.len(), shown, "the file holds what the search shows");
    assert!(body.iter().all(|l| l.contains("repo.rs")), "{narrowed}");
    stack.assert_no_model_calls();
}

#[test]
fn the_pane_cites_the_rules_standard() {
    let stack = Stack::open_app(PARITY);
    reach_review(&stack);
    pick_order(&stack, "flat");
    wait_flat(&stack);
    stack.type_into(".review-search", "", "src/orders/repo.rs");
    stack.click(".review-table .site-row .col-loc", "src/orders/repo.rs:77");
    stack.wait_for(
        "the row's pane",
        "T.has('.site-detail .site-detail-where', 'src/orders/repo.rs:77')",
    );
    stack.wait_for(
        "the cited standard",
        &format!(
            "T.has('.site-detail [data-control=\"cited-standard\"]', {})",
            support::js_str(STANDARD)
        ),
    );
    stack.assert_no_model_calls();
}

#[test]
fn the_palette_sets_the_order_and_brings_the_groups_back() {
    let stack = Stack::open(Seed::Base);
    wait_for_table(&stack);

    stack.ctrl_key("k");
    stack.wait_for("the palette", "T.count('.pal-overlay') === 1");
    stack.type_into(".pal-input", "", "order the table: flat");
    stack.wait_for("one line", "T.count('.pal-row') === 1");
    assert!(stack.text(".pal-row").contains("Order the table: Flat"));
    stack.key("Enter");
    stack.wait_for("the palette to close", "T.count('.pal-overlay') === 0");
    wait_flat(&stack);

    // The palette now offers the other orders.
    stack.ctrl_key("k");
    stack.wait_for("the palette", "T.count('.pal-overlay') === 1");
    stack.type_into(".pal-input", "", "order the table: area");
    stack.wait_for(
        "the other order",
        "T.count('.pal-row') === 1 && T.has('.pal-row', 'Area first')",
    );
    stack.key("Enter");
    stack.wait_for(
        "the group rows back",
        &format!("{ORDER} === 'category-first' && {GROUP_ROWS} > 0"),
    );
    stack.assert_no_model_calls();
}

/// Open the palette, narrow it to the one line `query` finds and run it.
fn run_line(stack: &Stack, query: &str, line: &str) {
    stack.ctrl_key("k");
    stack.wait_for("the palette", "T.count('.pal-overlay') === 1");
    stack.type_into(".pal-input", "", query);
    stack.wait_for(
        line,
        &format!(
            "T.count('.pal-row') === 1 && T.has('.pal-row', {})",
            support::js_str(line)
        ),
    );
    stack.key("Enter");
    stack.wait_for("the palette to close", "T.count('.pal-overlay') === 0");
}

/// The old Queue's palette decided a row and opened the Rule Hub, and its pane had the hub's door;
/// the one table had neither. The keyboard ends in the table each time, so its keys go on working.
#[test]
fn the_palette_decides_the_row_in_hand_and_the_rule_hub_opens_from_it() {
    const AT_TABLE: &str = "document.activeElement?.id === 'camerata-tree-region'";
    const DECISION: &str =
        "document.querySelector('.site-row.focused .col-dec')?.textContent ?? ''";
    let stack = Stack::open_app(PARITY);
    reach_review(&stack);
    pick_order(&stack, "flat");
    wait_flat(&stack);
    stack.click(".review-table .site-row .col-loc", "src/orders/repo.rs:77");
    stack.wait_for(
        "the row's pane",
        "T.has('.site-detail .site-detail-where', 'src/orders/repo.rs:77')",
    );

    run_line(&stack, "confirm this finding", "Confirm this finding");
    stack.wait_for(
        "the row confirmed and the keyboard at the table",
        &format!("({DECISION}).includes('Confirmed') && {AT_TABLE}"),
    );
    run_line(&stack, "undo the last", "Undo the last decision");
    stack.wait_for(
        "the row open again",
        &format!("({DECISION}).includes('Unresolved') && {AT_TABLE}"),
    );

    // The hub, from the pane and from the palette; Escape gives the keyboard back to the table.
    for from_palette in [false, true] {
        if from_palette {
            run_line(
                &stack,
                "rule hub",
                "Open the Rule Hub for this finding's rule",
            );
        } else {
            stack.click("[data-control=\"pane-rule-hub\"]", RULE);
        }
        stack.wait_for(
            "the Rule Hub on the row's rule",
            &format!(
                "T.has('.rule-hub-modal', {}) \
                 && document.activeElement?.id === 'camerata-rule-hub'",
                support::js_str(RULE)
            ),
        );
        stack.key("Escape");
        stack.wait_for(
            "the hub closed and the keyboard at the table",
            &format!("T.count('.rule-hub-modal') === 0 && {AT_TABLE}"),
        );
    }

    // No palette over a reason that is half written: it says so.
    run_line(&stack, "ignore this finding", "Ignore this finding");
    stack.wait_for(
        "the reason prompt has the keyboard",
        "document.activeElement?.dataset.control === 'prompt-reason'",
    );
    stack.ctrl_key("k");
    stack.wait_for(
        "the refusal",
        "T.has('.toast-msg', 'Finish or cancel the reason first') \
         && T.count('.pal-overlay') === 0",
    );
    stack.key("Escape");
    stack.wait_for("the prompt closed", AT_TABLE);

    // The next row, the timer and the viewer.
    run_line(&stack, "next row", "Next row");
    stack.wait_for(
        "another row in the pane",
        &format!(
            "T.count('.site-detail .site-detail-where') === 1 \
             && !T.has('.site-detail .site-detail-where', 'src/orders/repo.rs:77') && {AT_TABLE}"
        ),
    );
    run_line(&stack, "review timer", "the review timer");
    run_line(&stack, "code viewer", "Open in the code viewer");
    stack.wait_for("the viewer", "T.count('#camerata-code-viewer') === 1");
    stack.assert_no_model_calls();
}
