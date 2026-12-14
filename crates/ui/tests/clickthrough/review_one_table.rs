//! #1137: the review surface's owner requirements, clicked through in a real browser.
//!
//! * A row's "Possible duplicate of" link jumps to the named finding (its group opens, it is
//!   scrolled into view, selected, its pane open) and "Back to" returns to the row you left.
//! * A column dragged wider keeps its width over a reload; "Reset widths" restores the defaults.
//! * No header is cut and no word is broken mid-word in the default columns, at 1440 wide.

use headless_chrome::protocol::cdp::Emulation;
use serde_json::json;

use super::queue_headers::{open_saved_queue, reach_saved_queue};
use super::support::{self, Seed, SeededProject, Stack};
use super::{node_path_of, open_subgroup, token, Model};

/// The words of every table cell and header that a line wrap cut inside a word (a word whose
/// text sits on more than one line), as a JSON list. Empty is the passing answer.
fn mid_word_breaks_js(table: &str) -> String {
    MID_WORD_BREAKS_JS.replace("TABLE", table)
}

const MID_WORD_BREAKS_JS: &str = r#"(() => {
  const bad = [];
  for (const cell of document.querySelectorAll('TABLE td, TABLE th')) {
    const walker = document.createTreeWalker(cell, NodeFilter.SHOW_TEXT);
    let node;
    while ((node = walker.nextNode())) {
      const re = /\S+/g;
      let m;
      while ((m = re.exec(node.data))) {
        const range = document.createRange();
        range.setStart(node, m.index);
        range.setEnd(node, m.index + m[0].length);
        const tops = new Set([...range.getClientRects()].map(r => Math.round(r.top)));
        if (tops.size > 1) bad.push(m[0]);
      }
    }
  }
  return JSON.stringify(bad);
})()"#;

/// The text of every header cell of `table` that is wider than its cell (cut off), as JSON.
fn cut_headers_js(table: &str) -> String {
    format!(
        "JSON.stringify([...document.querySelectorAll('{table} th')]\
         .filter(th => th.scrollWidth > th.clientWidth + 1)\
         .map(th => th.textContent.trim()))"
    )
}

/// Open the sub-group that holds the site `id` in the tree lane, and its row's pane.
fn open_row(stack: &Stack, model: &Model, id: &str) -> (String, String) {
    let site = model.site(id);
    let (path, line) = (
        site["path"].as_str().unwrap().to_string(),
        site["line"].as_u64().unwrap(),
    );
    let (cat, rule_node, sub, rows) =
        node_path_of(stack, site["rule_id"].as_str().unwrap(), &path, line);
    open_subgroup(stack, &cat, &rule_node, &sub, rows);
    let place = format!("{path}:{line}");
    stack.click(".site-row .col-loc", &place);
    stack.wait_for(
        "the detail pane",
        &format!(
            "T.has('.site-detail .site-detail-where', {})",
            support::js_str(&place)
        ),
    );
    (sub, place)
}

#[test]
fn the_possible_duplicate_link_jumps_to_the_finding_and_back_to_returns() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    let (_, from_place) = open_row(&stack, &model, "sql-02");
    let to = model.site("sql-01");
    let to_place = format!(
        "{}:{}",
        to["path"].as_str().unwrap(),
        to["line"].as_u64().unwrap()
    );
    let rule = to["rule_id"].as_str().unwrap().to_string();

    // Nothing to go back to before a jump.
    assert_eq!(stack.js("T.count('#tree-jump-back')").as_u64(), Some(0));

    // The pane's "Possible duplicate of RULE at file:line" is a link.
    stack.wait_for(
        "the possible duplicate line",
        "T.count('.site-detail-dup .site-detail-same-place-link') >= 1",
    );
    stack.click(".site-detail-dup .site-detail-same-place-link", &to_place);

    // The finding is selected, its pane is open, and it is on screen.
    stack.wait_for(
        "the duplicate selected",
        &format!(
            "T.has('.site-row.focused .col-loc', {})",
            support::js_str(&to_place)
        ),
    );
    stack.wait_for(
        "its pane open",
        &format!(
            "T.has('.site-detail .site-detail-where', {})",
            support::js_str(&to_place)
        ),
    );
    stack.wait_for(
        "the row scrolled into view",
        "(() => { const r = document.querySelector('.site-row.focused').getBoundingClientRect(); \
         return r.top >= 0 && r.bottom <= window.innerHeight; })()",
    );

    // "Back to" names the row you came from, and returns to it.
    stack.wait_for(
        "the Back to control",
        &format!(
            "T.has('#tree-jump-back', {})",
            support::js_str(&format!("Back to {rule} at {from_place}"))
        ),
    );
    stack.click("#tree-jump-back", "Back to");
    stack.wait_for(
        "the first row selected again",
        &format!(
            "T.has('.site-row.focused .col-loc', {})",
            support::js_str(&from_place)
        ),
    );
    stack.wait_for(
        "its pane open again",
        &format!(
            "T.has('.site-detail .site-detail-where', {})",
            support::js_str(&from_place)
        ),
    );
    assert_eq!(
        stack.js("T.count('#tree-jump-back')").as_u64(),
        Some(0),
        "back is one step: the control goes once it is used"
    );
    stack.assert_no_model_calls();
}

/// A jump to a finding the state tab hides switches the tab to the finding's own; "Back to" does
/// the same the other way. Nothing is left on a tab that hides the row.
#[test]
fn a_jump_to_a_finding_the_tab_hides_switches_the_tab_and_back_switches_it_again() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    // sql-02 is unresolved; the sql-01 it may duplicate is confirmed.
    let (_, from_place) = open_row(&stack, &model, "sql-02");
    let to = model.site("sql-01");
    let to_place = format!(
        "{}:{}",
        to["path"].as_str().unwrap(),
        to["line"].as_u64().unwrap()
    );

    // The Unresolved tab: it holds the row the reviewer is on and hides the confirmed one.
    stack.click(".review-tab[data-tab=\"unresolved\"]", "Unresolved");
    stack.wait_for(
        "the Unresolved tab on",
        "T.count('.review-tab.active[data-tab=\"unresolved\"]') === 1",
    );
    assert_eq!(
        stack
            .js("T.count('.site-row .col-loc')")
            .as_u64()
            .map(|n| n > 0),
        Some(true)
    );

    stack.wait_for(
        "the possible duplicate line",
        "T.count('.site-detail-dup .site-detail-same-place-link') >= 1",
    );
    stack.click(".site-detail-dup .site-detail-same-place-link", &to_place);
    // The tab switched to the finding's own, and the finding is selected with its pane open.
    stack.wait_for(
        "the Confirmed tab on",
        "T.count('.review-tab.active[data-tab=\"confirmed\"]') === 1",
    );
    stack.wait_for(
        "the duplicate selected",
        &format!(
            "T.has('.site-row.focused .col-loc', {})",
            support::js_str(&to_place)
        ),
    );
    stack.wait_for(
        "its pane open",
        &format!(
            "T.has('.site-detail .site-detail-where', {})",
            support::js_str(&to_place)
        ),
    );

    // Back: the row the reviewer left was on the Unresolved tab, so the tab switches back.
    stack.click("#tree-jump-back", "Back to");
    stack.wait_for(
        "the Unresolved tab on again",
        "T.count('.review-tab.active[data-tab=\"unresolved\"]') === 1",
    );
    stack.wait_for(
        "the first row selected again",
        &format!(
            "T.has('.site-row.focused .col-loc', {})",
            support::js_str(&from_place)
        ),
    );
    stack.assert_no_model_calls();
}

/// A jump clears a search that hides its target.
#[test]
fn a_jump_to_a_finding_the_search_hides_clears_the_search() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    let (_, from_place) = open_row(&stack, &model, "sql-02");
    let to = model.site("sql-01");
    let to_place = format!(
        "{}:{}",
        to["path"].as_str().unwrap(),
        to["line"].as_u64().unwrap()
    );
    // A search that matches the row the reviewer is on (its place) and not the duplicate's.
    assert_ne!(from_place, to_place);
    stack.type_into(".review-search", "", &from_place);
    stack.wait_for(
        "the table narrowed",
        &format!(
            "T.count('.site-row .col-loc') >= 1 && T.all('.site-row .col-loc').every(e => e.textContent.includes({}))",
            support::js_str(&from_place)
        ),
    );
    stack.wait_for(
        "the possible duplicate line",
        "T.count('.site-detail-dup .site-detail-same-place-link') >= 1",
    );
    stack.click(".site-detail-dup .site-detail-same-place-link", &to_place);
    stack.wait_for(
        "the search cleared and the finding selected",
        &format!(
            "document.querySelector('.review-search').value === '' && T.has('.site-row.focused .col-loc', {})",
            support::js_str(&to_place)
        ),
    );
    stack.assert_no_model_calls();
}

/// A merged row names the row it was merged into, and the name is a jump (the pane's "Go to it"
/// and the table's own Decision cell). "Back to" returns to the merged row.
#[test]
fn a_merged_row_jumps_to_its_target_and_back_to_returns() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    // sql-09 is merged into sql-08 in the seed.
    let (_, from_place) = open_row(&stack, &model, "sql-09");
    let target = model.site("sql-08");
    let to_place = format!(
        "{}:{}",
        target["path"].as_str().unwrap(),
        target["line"].as_u64().unwrap()
    );
    stack.wait_for(
        "the Go to it link",
        "T.count('.site-detail .site-detail-merged-link') === 1",
    );
    // The table's Decision cell of the merged row is a link as well.
    assert_eq!(
        stack
            .js("T.count('.site-row.focused .merged-pointer')")
            .as_u64(),
        Some(1)
    );
    stack.click(".site-detail .site-detail-merged-link", "Go to it");
    stack.wait_for(
        "the target selected",
        &format!(
            "T.has('.site-row.focused .col-loc', {})",
            support::js_str(&to_place)
        ),
    );
    stack.wait_for(
        "its pane open",
        &format!(
            "T.has('.site-detail .site-detail-where', {})",
            support::js_str(&to_place)
        ),
    );
    stack.click("#tree-jump-back", "Back to");
    stack.wait_for(
        "the merged row selected again",
        &format!(
            "T.has('.site-row.focused .col-loc', {})",
            support::js_str(&from_place)
        ),
    );
    stack.assert_no_model_calls();
}

/// A group's detail lists its outliers as links; one opens the outlier.
#[test]
fn a_groups_outliers_are_links_that_open_the_outlier() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    // sql-05 is the outlier of the first SQL sub-group.
    let site = model.site("sql-05");
    let (path, line) = (
        site["path"].as_str().unwrap().to_string(),
        site["line"].as_u64().unwrap(),
    );
    let (cat, rule_node, sub, rows) =
        node_path_of(&stack, site["rule_id"].as_str().unwrap(), &path, line);
    open_subgroup(&stack, &cat, &rule_node, &sub, rows);
    let place = format!("{path}:{line}");
    // The group's own header puts the cursor on the group; its detail lists the outliers.
    stack.click(
        &format!(".tree-node[data-node=\"{}\"] .tree-label", token(&sub)),
        "",
    );
    stack.wait_for(
        "the outlier link",
        &format!("T.has('.node-outlier-link', {})", support::js_str(&place)),
    );
    stack.click(".node-outlier-link", &place);
    stack.wait_for(
        "the outlier selected",
        &format!(
            "T.has('.site-row.focused .col-loc', {})",
            support::js_str(&place)
        ),
    );
    stack.wait_for(
        "its pane open",
        &format!(
            "T.has('.site-detail .site-detail-where', {})",
            support::js_str(&place)
        ),
    );
    stack.assert_no_model_calls();
}

/// A door from the Escalations lane opens the row in the Tree; the shell kept the lane it left,
/// and its "Back to Escalations" returns there. Switching to that lane any other way drops it.
#[test]
fn back_to_the_escalations_lane_after_a_door_into_the_tree() {
    let stack = Stack::open(Seed::Base);
    stack.click(".triage-tab", "Escalations");
    stack.wait_for("a queue row", "T.count('.queue-row') > 0");
    assert_eq!(stack.js("T.count('#lane-back')").as_u64(), Some(0));
    stack.click(".queue-row .col-loc", "");
    stack.click("button", "Open in the tree");
    stack.wait_for("the Tree lane", "T.count('.review-table') === 1");
    stack.wait_for(
        "the lane Back control",
        "T.has('#lane-back', 'Back to Escalations')",
    );
    stack.click("#lane-back", "Back to Escalations");
    stack.wait_for("the Escalations lane", "T.count('.queue-row') > 0");
    assert_eq!(
        stack.js("T.count('#lane-back')").as_u64(),
        Some(0),
        "back is one step: the control goes once it is used"
    );
    stack.assert_no_model_calls();
}

#[test]
fn the_tree_lane_has_no_cut_header_and_no_word_broken_mid_word() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    open_row(&stack, &model, "sql-02");
    // One header for the whole table, ten columns a reviewer reads.
    stack.wait_for(
        "the review table",
        "T.count('.review-table thead th') >= 10",
    );
    assert_eq!(
        stack.js("T.count('.review-table thead')").as_u64(),
        Some(1),
        "one header for the whole table"
    );
    assert_eq!(
        stack.js_string(&cut_headers_js(".review-table")),
        "[]",
        "a header is cut off"
    );
    assert_eq!(
        stack.js_string(&mid_word_breaks_js(".review-table")),
        "[]",
        "a word is broken in the middle"
    );
    stack.assert_no_model_calls();
}

/// The width of the Queue's header cell that starts with `label`.
fn header_width(stack: &Stack, label: &str) -> f64 {
    header_width_in(stack, ".queue-split-table", label)
}

/// The width of the header cell that starts with `label` in `table`.
fn header_width_in(stack: &Stack, table: &str, label: &str) -> f64 {
    stack
        .js(&format!(
            "[...document.querySelectorAll('{table} thead th')]\
         .find(t => t.textContent.trim().startsWith({}))\
         .getBoundingClientRect().width",
            support::js_str(label)
        ))
        .as_f64()
        .expect("a width")
}

/// The point on the right edge of the header cell that starts with `label` (its drag handle).
fn handle_of(stack: &Stack, label: &str) -> (f64, f64) {
    handle_in(stack, ".queue-split-table", label)
}

/// The drag handle of the header cell that starts with `label` in `table`.
fn handle_in(stack: &Stack, table: &str, label: &str) -> (f64, f64) {
    // The header may sit below the first screen: bring it into view before aiming at it.
    stack.js(&format!(
        "[...document.querySelectorAll('{table} thead th')]\
         .find(t => t.textContent.trim().startsWith({})).scrollIntoView({{block: 'center'}})",
        support::js_str(label)
    ));
    let at = stack.js_string(&format!(
        "(() => {{ const t = [...document.querySelectorAll('{table} thead th')]\
         .find(t => t.textContent.trim().startsWith({})); const r = t.getBoundingClientRect(); \
         return (r.right - 2) + ',' + (r.top + r.height / 2); }})()",
        support::js_str(label)
    ));
    let (x, y) = at.split_once(',').expect("a point");
    (x.parse().expect("x"), y.parse().expect("y"))
}

#[test]
fn a_dragged_column_width_holds_over_a_reload_and_reset_widths_restores_the_defaults() {
    let stack = open_saved_queue();
    let key = "camerata.table-widths.queue";
    let stored = || stack.js_string(&format!("String(localStorage.getItem('{key}'))"));
    assert_eq!(stored(), "null", "nothing kept before a drag");
    assert!(
        stack.js_bool("document.querySelector('[data-control=\"reset-widths\"]').disabled"),
        "nothing dragged, nothing to reset"
    );

    let default = header_width(&stack, "Kind");
    let (x, y) = handle_of(&stack, "Kind");
    let under = stack.js_string(&format!(
        "(document.elementFromPoint({x}, {y}) || {{outerHTML: 'nothing'}}).outerHTML.slice(0, 160)"
    ));
    assert!(
        under.contains("col-resize"),
        "the drag handle is under the point: {under}"
    );
    stack.drag((x, y), (x + 90.0, y));
    stack.wait_for(
        "the column wider",
        &format!(
            "[...document.querySelectorAll('.queue-split-table thead th')]\
             .find(t => t.textContent.trim().startsWith('Kind')).getBoundingClientRect().width > {}",
            default + 60.0
        ),
    );
    let dragged = header_width(&stack, "Kind");
    stack.wait_for(
        "the width kept",
        &format!("localStorage.getItem('{key}') !== null"),
    );
    assert!(stored().contains("\"kind\""), "{}", stored());

    // A reload: the width holds.
    stack.reload();
    reach_saved_queue(&stack);
    stack.wait_for(
        "the dragged width restored",
        &format!(
            "Math.abs([...document.querySelectorAll('.queue-split-table thead th')]\
             .find(t => t.textContent.trim().startsWith('Kind')).getBoundingClientRect().width - {dragged}) < 4"
        ),
    );

    // Reset widths: the default is back, and a reload keeps the default.
    stack.click("[data-control=\"reset-widths\"]", "Reset widths");
    stack.wait_for(
        "the default width back",
        &format!(
            "Math.abs([...document.querySelectorAll('.queue-split-table thead th')]\
             .find(t => t.textContent.trim().startsWith('Kind')).getBoundingClientRect().width - {default}) < 4"
        ),
    );
    stack.wait_for(
        "the kept width forgotten",
        &format!("localStorage.getItem('{key}') === null"),
    );
    stack.reload();
    reach_saved_queue(&stack);
    assert!((header_width(&stack, "Kind") - default).abs() < 4.0);
    stack.assert_no_model_calls();
}

/// The review table (the Tree lane) keeps a dragged width over a reload and resets it, like the
/// Queue does: one view, one name, one set of widths.
#[test]
fn the_review_table_keeps_a_dragged_width_over_a_reload_and_resets_it() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    open_row(&stack, &model, "sql-02");
    let table = ".review-table";
    let key = "camerata.table-widths.review";
    let stored = || stack.js_string(&format!("String(localStorage.getItem('{key}'))"));
    assert_eq!(stored(), "null", "nothing kept before a drag");
    assert!(
        stack.js_bool("document.querySelector('[data-control=\"reset-widths\"]').disabled"),
        "nothing dragged, nothing to reset"
    );
    let default = header_width_in(&stack, table, "Kind");
    let (x, y) = handle_in(&stack, table, "Kind");
    stack.drag((x, y), (x + 90.0, y));
    stack.wait_for(
        "the column wider",
        &format!(
            "[...document.querySelectorAll('{table} thead th')]\
             .find(t => t.textContent.trim().startsWith('Kind')).getBoundingClientRect().width > {}",
            default + 60.0
        ),
    );
    let dragged = header_width_in(&stack, table, "Kind");
    stack.wait_for(
        "the width kept",
        &format!("localStorage.getItem('{key}') !== null"),
    );
    stack.reload();
    stack.wait_for(
        "the review table",
        "T.count('.review-table thead th') >= 10",
    );
    stack.wait_for(
        "the dragged width restored",
        &format!(
            "Math.abs([...document.querySelectorAll('{table} thead th')]\
             .find(t => t.textContent.trim().startsWith('Kind')).getBoundingClientRect().width - {dragged}) < 4"
        ),
    );
    stack.click("[data-control=\"reset-widths\"]", "Reset widths");
    stack.wait_for(
        "the default width back",
        &format!(
            "Math.abs([...document.querySelectorAll('{table} thead th')]\
             .find(t => t.textContent.trim().startsWith('Kind')).getBoundingClientRect().width - {default}) < 4"
        ),
    );
    stack.wait_for(
        "the kept width forgotten",
        &format!("localStorage.getItem('{key}') === null"),
    );
    stack.assert_no_model_calls();
}

#[test]
fn the_queue_has_no_cut_header_at_1440_wide() {
    let stack = open_saved_queue();
    assert_eq!(
        stack.js_string(&cut_headers_js(".queue-split-table")),
        "[]",
        "a Queue header is cut off"
    );
    assert_eq!(
        stack.js_string(&mid_word_breaks_js(".queue-split-table")),
        "[]"
    );
    stack.assert_no_model_calls();
}

// ── Scale: 10,000 findings (DEVELOPMENT_PROCESS section 16) ─────────────────────────────────

/// How many findings the scale seed holds.
const SCALE_FINDINGS: usize = 10_000;

/// The seed: the base project plus a saved inspection of [`SCALE_FINDINGS`] findings, in 250
/// rules (40 each), 20 files per rule.
pub const SCALE: Seed = Seed::variant("base").then(save_the_scale_inspection);

fn save_the_scale_inspection(project: &SeededProject) {
    let findings: Vec<_> = (0..SCALE_FINDINGS)
        .map(|i| {
            json!({
                "repo": "acme/portal",
                "path": format!("src/mod{}/file{}.rs", i % 20, i % 400),
                "line": 10 + (i / 400),
                "rule_id": format!("SCALE-{:03}", i % 250),
                "severity": if i % 7 == 0 { "high" } else { "medium" },
                "snippet": format!("call_{i}()"),
                "detail": format!("Finding number {i}."),
                "status": "active",
                "kind": "defect",
            })
        })
        .collect();
    let report = json!({
        "files_scanned": 400, "gated": false, "repos": ["acme/portal"],
        "findings": findings,
        "proposed_rules": [],
        "recommendations": {},
    });
    project.post(
        "/api/onboard/draft",
        &json!({ "scan": report, "audit": report }),
    );
}

#[test]
fn ten_thousand_findings_open_in_the_default_view_and_one_filter_narrows_them() {
    let stack = Stack::open_app(SCALE);
    reach_saved_queue_any(&stack);
    // The default view names its size and holds every one of the 10,000: a cap of 5,000 would
    // show 250 groups of which some are missing, or say so.
    let total = stack.js_string(
        "String([...document.querySelectorAll('.queue-hdr-count')]\
         .map(e => parseInt(e.textContent.replace(/[^0-9]/g, ''), 10) || 0)\
         .reduce((a, b) => a + b, 0))",
    );
    assert_eq!(
        total,
        SCALE_FINDINGS.to_string(),
        "every finding is in a group, none cut"
    );
    // Every rule's group is in the table, none cut at a page: 250 rules.
    stack.wait_for(
        "all 250 rule groups drawn",
        "T.count('.queue-split-table tr.chorale-group-header[aria-level=\"1\"]') === 250",
    );

    // One filter (the Finding type column's own filter box) narrows the table to one rule.
    let column = stack.js(
        "[...document.querySelectorAll('.queue-split-table thead tr:first-child th')]\
         .findIndex(t => t.textContent.trim().startsWith('Finding type')) + 1",
    );
    let column = column.as_u64().expect("the Finding type column");
    assert!(column > 0, "the Finding type column is in the header");
    stack.type_into(
        &format!(".queue-split-table thead tr:nth-child(2) th:nth-child({column}) input"),
        "",
        "SCALE-007",
    );
    stack.wait_for(
        "the table narrowed to one rule",
        "T.count('.queue-split-table tr.chorale-group-header[aria-level=\"1\"]') === 1",
    );
    stack.assert_no_model_calls();
}

/// Open the seeded saved inspection's Queue when it has no rule with alternatives.
fn reach_saved_queue_any(stack: &Stack) {
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.click("[data-test='open-project']", "");
    stack.click("button", "Continue where you left off");
    stack.wait_for(
        "the saved inspection's Queue tab",
        "T.all('.kind-tab').some(e => e.textContent.includes('Queue'))",
    );
    stack.click(".kind-tab", "Queue");
    stack.wait_for("a rule header", "T.count('.queue-hdr') > 0");
}

// ── The table fits its lane (round 9) ──────────────────────────────────────────────────────

/// Make the page `width` pixels wide (1,000 tall), as a window of that size would.
fn at_width(stack: &Stack, width: u32) {
    stack
        .tab
        .call_method(Emulation::SetDeviceMetricsOverride {
            width,
            height: 1000,
            device_scale_factor: 1.0,
            mobile: false,
            scale: None,
            screen_width: None,
            screen_height: None,
            position_x: None,
            position_y: None,
            dont_set_visible_size: None,
            screen_orientation: None,
            viewport: None,
            display_feature: None,
            device_posture: None,
        })
        .expect("Chrome resizes the page");
    stack.wait_for(
        "the page at the new width",
        &format!("document.documentElement.clientWidth === {width}"),
    );
}

/// Every problem of how `table` (the box the table scrolls in) holds its columns, as JSON: a
/// header whose right edge is outside the box, or under the pane `pane` when the pane is beside
/// the table; the first visible row's Ask button when it is outside the box, under the pane, or covered.
/// Empty is the passing answer.
fn fit_problems_js(table: &str, pane: &str) -> String {
    r#"(() => {
  const box = document.querySelector('TABLE').getBoundingClientRect();
  const paneEl = document.querySelector('PANE');
  const pane = paneEl ? paneEl.getBoundingClientRect() : null;
  const beside = pane && pane.width > 0 && pane.left > box.left + 100 && pane.top < box.bottom;
  const limit = beside ? Math.min(box.right, pane.left) : box.right;
  const bad = [];
  for (const th of document.querySelectorAll('TABLE thead th')) {
    const r = th.getBoundingClientRect();
    if (r.width === 0) continue;
    if (r.left < box.left - 1 || r.right > limit + 1) {
      bad.push('header ' + th.textContent.trim() + ' ends at ' + Math.round(r.right) + ', limit ' + Math.round(limit));
    }
  }
  // The first row a reviewer can see: below the header, inside the box and inside the window.
  const headBottom = Math.max(...[...document.querySelectorAll('TABLE thead th')].map(t => t.getBoundingClientRect().bottom), box.top);
  const row = [...document.querySelectorAll('TABLE tbody tr.site-row, TABLE tbody tr.queue-row')].find(tr => {
    const r = tr.getBoundingClientRect();
    return r.top >= headBottom - 1 && r.bottom <= Math.min(box.bottom, innerHeight) + 1;
  });
  const ask = row && [...row.querySelectorAll('button')].find(b => b.textContent.trim() === 'Ask');
  if (!ask) {
    bad.push("no visible row has an Ask button");
  } else {
    const r = ask.getBoundingClientRect();
    if (r.left < box.left - 1 || r.right > limit + 1) {
      bad.push('Ask ends at ' + Math.round(r.right) + ', limit ' + Math.round(limit));
    }
    const top = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
    if (!top || !(top === ask || ask.contains(top))) bad.push('Ask is covered by ' + (top ? top.tagName + '.' + top.className : 'nothing') + ' at ' + Math.round(r.left + r.width / 2) + ',' + Math.round(r.top + r.height / 2));
  }
  return JSON.stringify(bad);
})()"#
        .replace("TABLE", table)
        .replace("PANE", pane)
}

#[test]
fn the_tree_table_fits_beside_its_pane_at_1440_and_1000() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    open_row(&stack, &model, "sql-02");
    stack.wait_for(
        "the review table",
        "T.count('.review-table thead th') >= 10",
    );
    for width in [1440, 1000] {
        at_width(&stack, width);
        assert_eq!(
            stack.js_string(&fit_problems_js(".review-table", ".site-detail")),
            "[]",
            "the Tree table does not fit at {width} wide"
        );
        assert_eq!(
            stack.js_string(&cut_headers_js(".review-table")),
            "[]",
            "a header is cut off at {width} wide"
        );
    }
}

#[test]
fn the_escalations_table_fits_beside_its_pane_at_1440_and_1000() {
    let stack = Stack::open(Seed::Base);
    stack.click(".triage-tab", "Escalations");
    stack.wait_for("a queue row", "T.count('.queue-row') > 0");
    stack.click(".queue-row .col-loc", "");
    stack.wait_for("its pane", "T.count('.site-detail') > 0");
    for width in [1440, 1000] {
        at_width(&stack, width);
        assert_eq!(
            stack.js_string(&fit_problems_js(".queue-region", ".site-detail")),
            "[]",
            "the Escalations table does not fit at {width} wide"
        );
        assert_eq!(
            stack.js_string(&cut_headers_js(".queue-region")),
            "[]",
            "a header is cut off at {width} wide"
        );
    }
}
