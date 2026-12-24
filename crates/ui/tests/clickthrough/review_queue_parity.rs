//! #1588: what the old Queue table did, done in the one table, clicked through in a real browser.
//!
//! * The Order select: Flat draws every row read with no group row, and the order holds over a
//!   reload (it is saved in the draft, where the Queue saved its order).
//! * Export CSV saves the rows shown, in the order shown: a search narrows the file too.
//! * The side pane cites the rule's standard.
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
        "/api/onboard/draft",
        &json!({ "scan": report, "audit": report }),
    );
}

/// From the Projects home (the first load or a reload), open the saved inspection's Review tab:
/// the Tree lane and its table.
pub(super) fn reach_review(stack: &Stack) {
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.click("[data-test='open-project']", "");
    stack.click("button", "Continue where you left off");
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
    stack.js(&format!(
        "(() => {{ const s = document.querySelector('[data-control=\"review-order\"]'); \
         s.value = '{slug}'; s.dispatchEvent(new Event('change', {{ bubbles: true }})); }})()"
    ));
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
            .starts_with("repo,category,rule,group,"),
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
fn the_palette_sets_the_order_and_the_flat_view_lane_shows_the_flat_order() {
    let stack = Stack::open(Seed::Base);
    stack.click(".triage-tab", "Tree");
    wait_for_table(&stack);

    stack.ctrl_key("k");
    stack.wait_for("the palette", "T.count('.pal-overlay') === 1");
    stack.type_into(".pal-input", "", "order the table");
    stack.wait_for("one line", "T.count('.pal-row') === 1");
    assert!(stack.text(".pal-row").contains("Order the table: Flat"));
    stack.key("Enter");
    stack.wait_for("the palette to close", "T.count('.pal-overlay') === 0");
    wait_flat(&stack);

    // The palette now offers the other order.
    stack.ctrl_key("k");
    stack.wait_for("the palette", "T.count('.pal-overlay') === 1");
    stack.type_into(".pal-input", "", "order the table");
    stack.wait_for(
        "the other order",
        "T.count('.pal-row') === 1 && T.has('.pal-row', 'Area first')",
    );
    stack.key("Enter");
    stack.wait_for(
        "the group rows back",
        &format!("{ORDER} === 'category-first' && {GROUP_ROWS} > 0"),
    );

    // The Flat view lane no longer sends anyone to the Queue: its button shows the flat order.
    stack.click(".triage-tab", "Flat view");
    stack.wait_for(
        "the pointer",
        "T.count('[data-control=\"flat-lane-pointer\"]') === 1",
    );
    assert!(!stack
        .text("[data-control=\"flat-lane-pointer\"]")
        .contains("Queue"));
    stack.click("[data-control=\"show-flat\"]", "Show the flat list");
    wait_for_table(&stack);
    wait_flat(&stack);
    stack.assert_no_model_calls();
}
