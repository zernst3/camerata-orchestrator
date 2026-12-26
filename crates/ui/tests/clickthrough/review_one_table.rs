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

/// The text of every header cell of `table` whose label does not show whole, as JSON. A label is
/// cut when the cell or anything inside it hides some of it (`scrollWidth > clientWidth`, no
/// tolerance) or when its text is wider than the room inside the cell's padding, even by a pixel
/// (a one to four pixel overrun draws "STAG..." with an ellipsis or a clipped letter).
fn cut_headers_js(table: &str) -> String {
    r#"JSON.stringify([...document.querySelectorAll('TABLE th')].filter(th => {
  if (th.getBoundingClientRect().width === 0) return false;
  for (const e of [th, ...th.querySelectorAll('*')]) {
    if (e.scrollWidth > e.clientWidth) return true;
    const cs = getComputedStyle(e);
    const room = e.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight);
    for (const n of e.childNodes) {
      if (n.nodeType !== 3 || !n.textContent.trim()) continue;
      const range = document.createRange();
      range.selectNodeContents(n);
      if (range.getBoundingClientRect().width > room + 0.25) return true;
    }
  }
  return false;
}).map(th => th.textContent.trim()))"#
        .replace("TABLE", table)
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

    // The pane's "Possible duplicate of RULE at file:line" is a link.
    stack.wait_for(
        "the possible duplicate line",
        "T.count('.site-detail-dup .site-detail-same-place-link') >= 1",
    );
    // Nothing to go back to before a jump.
    assert_eq!(stack.js("T.count('#tree-jump-back')").as_u64(), Some(0));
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
    stack.show_old_screens();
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
pub(super) fn header_width_in(stack: &Stack, table: &str, label: &str) -> f64 {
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
pub(super) fn handle_in(stack: &Stack, table: &str, label: &str) -> (f64, f64) {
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

/// Wait until the header cell that starts with `label` in `table` is `want` pixels wide. A drag
/// moves the edge in steps and the app draws each one, so a width read before the last step is
/// too small.
pub(super) fn wait_width(stack: &Stack, table: &str, label: &str, want: f64) {
    stack.wait_for(
        &format!("{label} {want}px wide"),
        &format!(
            "Math.abs([...document.querySelectorAll('{table} thead th')]\
             .find(t => t.textContent.trim().startsWith({})).getBoundingClientRect().width - {want}) < 6",
            support::js_str(label)
        ),
    );
}

/// Wait until the app's storage keeps a column of `view` at `want` pixels: every step of a drag is
/// kept, so the first width kept is not the last.
fn wait_kept(stack: &Stack, view: &str, want: f64) {
    stack.wait_for(
        &format!("a width of {want}px kept"),
        &format!(
            "Object.values(JSON.parse(localStorage.getItem('camerata.table-widths.{view}') || '{{}}'))\
             .some(w => Math.abs(w - {want}) < 6)"
        ),
    );
}

/// Wait until nothing is dragged: the Reset widths control is there and has nothing to reset.
fn wait_nothing_dragged(stack: &Stack) {
    stack.wait_reads(
        "nothing dragged, nothing to reset",
        "(document.querySelector('[data-control=\"reset-widths\"]') || {}).disabled === true",
        true,
    );
}

#[test]
fn a_dragged_column_width_holds_over_a_reload_and_reset_widths_restores_the_defaults() {
    let stack = open_saved_queue();
    let key = "camerata.table-widths.queue";
    let stored = || stack.js_string(&format!("String(localStorage.getItem('{key}'))"));
    assert_eq!(stored(), "null", "nothing kept before a drag");
    wait_nothing_dragged(&stack);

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
    wait_width(&stack, ".queue-split-table", "Kind", default + 90.0);
    let dragged = header_width(&stack, "Kind");
    wait_kept(&stack, "queue", dragged);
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
    wait_nothing_dragged(&stack);
    let default = header_width_in(&stack, table, "Kind");
    let (x, y) = handle_in(&stack, table, "Kind");
    stack.drag((x, y), (x + 90.0, y));
    wait_width(&stack, table, "Kind", default + 90.0);
    let dragged = header_width_in(&stack, table, "Kind");
    wait_kept(&stack, "review", dragged);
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
    // With no header drawn there would be none to be cut.
    stack.wait_for(
        "the Queue's headers",
        "T.has('.queue-split-table thead th', 'Kind')",
    );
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
        &project.draft_path(),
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
    stack.show_old_screens();
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.click("[data-test='open-project']", "");
    stack.click("button", "Continue where you left off");
    stack.open_queue_tab();
    stack.wait_for("a rule header", "T.count('.queue-hdr') > 0");
}

// ── The table fits its lane (round 9) ──────────────────────────────────────────────────────

/// Make the page `width` pixels wide (1,000 tall), as a window of that size would.
pub(super) fn at_width(stack: &Stack, width: u32) {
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
  // A table narrower than its columns may scroll sideways inside its own box: then it is checked at
  // the end of that scroll (the last header and the Ask button must be reachable), never past the box.
  const scroller = [...document.querySelector('TABLE').querySelectorAll('*')].find(e =>
    e.scrollWidth > e.clientWidth + 1 && ['auto', 'scroll'].includes(getComputedStyle(e).overflowX));
  if (scroller) scroller.scrollLeft = scroller.scrollWidth;
  for (const th of document.querySelectorAll('TABLE thead th')) {
    const r = th.getBoundingClientRect();
    if (r.width === 0) continue;
    if ((!scroller && r.left < box.left - 1) || r.right > limit + 1) {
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
fn the_tree_table_fits_beside_its_pane_from_1440_down_to_1000() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    open_row(&stack, &model, "sql-02");
    stack.wait_for(
        "the review table",
        "T.count('.review-table thead th') >= 10",
    );
    for width in [1440, 1280, 1101, 1000] {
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
fn the_escalations_table_fits_beside_its_pane_from_1440_down_to_1000() {
    let stack = Stack::open(Seed::Base);
    stack.show_old_screens();
    stack.click(".triage-tab", "Escalations");
    stack.wait_for("a queue row", "T.count('.queue-row') > 0");
    stack.click(".queue-row .col-loc", "");
    stack.wait_for("its pane", "T.count('.site-detail') > 0");
    for width in [1440, 1280, 1101, 1000] {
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

// ── Every chip and button shows whole; the group header keeps one line (round 10) ─────────

/// The cells of the first visible rows that spill past their column, as JSON. A chip or a button is
/// whole when its cell has nothing hidden (`scrollWidth <= clientWidth`) and nothing of it lies right
/// of the box that clips it (the nearest ancestor with an overflow, else the cell inside its padding:
/// a chip can be cut by its own span a few pixels before the cell's edge). Headline and Stage 2 may
/// shorten with an ellipsis, so they are left out. In the Tree, File:line must show its tail (the
/// file name and the line) when the path is cut, Stage 1 must read on one line, and every kind the UI
/// can show must fit the Kind column; in the Queue a "Possible false positive" chip must fit. A badge
/// of the Tree is one line inside its cell: a long one ends in an ellipsis and says all of its text
/// on hover ([`badge_problems_js`] measures it at the narrowest column).
fn whole_cells_js(table: &str, tree: bool) -> String {
    r#"(() => {
  const bad = [];
  const tree = TREE;
  const box = document.querySelector('TABLE').getBoundingClientRect();
  const rows = [...document.querySelectorAll('TABLE tbody tr.site-row')].filter(tr => {
    const r = tr.getBoundingClientRect();
    return r.top >= box.top && r.bottom <= Math.min(box.bottom, innerHeight);
  }).slice(0, 12);
  if (rows.length === 0) return JSON.stringify(['no visible row']);
  // A row with two markers is measured too, seen or not: its chips are the widest cell there is.
  let twoMarkers = 0;
  for (const tr of document.querySelectorAll('TABLE tbody tr.site-row')) {
    if (tr.querySelectorAll('.mark-cell > *').length >= 2) {
      twoMarkers++;
      if (!rows.includes(tr) && twoMarkers <= 3) rows.push(tr);
    }
  }
  if (tree && twoMarkers === 0) return JSON.stringify(['no row has two markers']);
  // The room a thing has to the right: its clipping box, inside the cell's padding when that is it.
  const room = (el, td) => {
    let c = el.parentElement;
    while (c !== td && getComputedStyle(c).overflowX === 'visible') c = c.parentElement;
    const cs = getComputedStyle(c);
    return c.getBoundingClientRect().right - (c === td ? parseFloat(cs.paddingRight) : 0);
  };
  // A badge is one line, inside its cell, and one that is cut says so and has its text on hover.
  const badge = (el, td, what) => {
    const r = el.getBoundingClientRect(), cs = getComputedStyle(el);
    const range = document.createRange();
    range.selectNodeContents(el);
    if (new Set([...range.getClientRects()].map(l => Math.round(l.top))).size > 1) bad.push(what + ' "' + el.textContent.trim() + '" takes two lines');
    if (r.right > room(el, td) + 0.5) bad.push(what + ' "' + el.textContent.trim() + '" runs over its cell');
    if (el.scrollWidth > el.clientWidth + 1 && cs.textOverflow !== 'ellipsis') bad.push(what + ' "' + el.textContent.trim() + '" is cut without an ellipsis');
    if (el.scrollWidth > el.clientWidth + 1 && !(el.title || '').toLowerCase().includes(el.textContent.trim().toLowerCase())) bad.push(what + ' "' + el.textContent.trim() + '" is cut and its hover does not say it');
  };
  const isBadge = el => tree && el.matches('.col-kind > *, .col-sev > *, .mark-cell > *');
  const whole = (el, td, what) => {
    if (isBadge(el)) return badge(el, td, what);
    const r = el.getBoundingClientRect();
    if (el.scrollWidth > el.clientWidth + 1 || r.right > room(el, td) + 0.5) bad.push(what + ' "' + el.textContent.trim() + '" is cut');
  };
  let widest = 0;
  for (const tr of rows) {
    const name = (tr.querySelector('.col-loc') || tr).textContent.trim().slice(-24);
    for (const td of tr.querySelectorAll('td')) {
      const ellipsis = !tree && ['col-node', 'col-loc', 'col-why'].some(c => td.classList.contains(c));
      if (!ellipsis && td.scrollWidth > td.clientWidth + 1) bad.push(name + ': a cell has hidden content (' + td.className + ' ' + (td.querySelector('span') || {}).className + ')');
      for (const el of td.querySelectorAll('.col-kind > *, .col-sev > *, .mark-cell > *, .col-ask button, .col-dec, .col-s1, .col-reason > span[class^="mark-"]')) {
        whole(el, td, name + ': ' + el.className);
      }
    }
    const loc = tr.querySelector('.site-loc');
    if (tree && loc) {
      const cell = tr.querySelector('.col-loc').getBoundingClientRect();
      const range = document.createRange();
      range.selectNodeContents(loc);
      const rects = range.getClientRects();
      const last = rects[rects.length - 1];
      if (last && last.right > cell.right + 1) bad.push(name + ': File:line is cut from the right, so the line is hidden');
    }
    // Room between a badge and the chip of the next cell: at least 4px, on the same line.
    const gap = (from, to, what) => {
      const a = tr.querySelector(from), b = tr.querySelector(to);
      if (!a || !b) return;
      const ra = a.getBoundingClientRect(), rb = b.getBoundingClientRect();
      if (ra.width === 0 || rb.width === 0 || Math.abs(ra.top - rb.top) > ra.height) return;
      if (rb.left - ra.right < 4) bad.push(name + ': ' + what + ' are ' + Math.round((rb.left - ra.right) * 10) / 10 + 'px apart');
    };
    if (tree) {
      gap('.col-sev > *', '.col-kind > *', 'the Severity badge and the Kind chip');
      const marks = tr.querySelectorAll('.mark-cell > *');
      if (marks.length) {
        const last = marks[marks.length - 1].getBoundingClientRect();
        const sev = tr.querySelector('.col-sev > *').getBoundingClientRect();
        if (Math.abs(last.top - sev.top) < last.height && sev.left - last.right < 4) bad.push(name + ': the last marker and the Severity badge are ' + Math.round((sev.left - last.right) * 10) / 10 + 'px apart');
      }
    }
    const s1 = tr.querySelector('.col-s1');
    if (tree && s1) {
      const line = parseFloat(getComputedStyle(s1).lineHeight) || 15;
      if (s1.getBoundingClientRect().height > 1.5 * line) bad.push(name + ': Stage 1 "' + s1.textContent.trim() + '" takes two lines');
    }
  }
  // The check is not empty: a row with two markers is one of the rows measured above.
  for (const tr of rows) widest = Math.max(widest, tr.querySelectorAll('.mark-cell > *').length);
  if (tree && widest < 2) bad.push('no measured row has two markers (the most is ' + widest + ')');
  // What the seed's rows do not show, put into the first row for one script call and taken out.
  const first = rows[0];
  if (tree) {
    const kinds = [['kind-defect', 'Defect'], ['kind-deviation', 'Deviation'], ['kind-unspecified', 'Unspecified'],
      ['kind-informational', 'Convention observed'], ['kind-informational', 'No convention'], ['kind-informational', 'Not assessed']];
    const cell = first.querySelector('.col-kind');
    const td = cell.closest('td');
    const saved = cell.innerHTML;
    for (const [cls, label] of kinds) {
      cell.innerHTML = '<span class="kind-chip ' + cls + '" title="' + label + '">' + label + '</span>';
      whole(cell.firstChild, td, 'Kind chip');
    }
    cell.innerHTML = saved;
    const s1cell = first.querySelector('.col-s1');
    const s1saved = s1cell.innerHTML;
    s1cell.innerHTML = '<span>N medium</span>';
    const line = parseFloat(getComputedStyle(s1cell).lineHeight) || 15;
    if (s1cell.getBoundingClientRect().height > 1.5 * line) bad.push('Stage 1 "N medium" takes two lines');
    s1cell.innerHTML = s1saved;
  } else {
    const cell = first.querySelector('.col-reason');
    const chip = document.createElement('span');
    chip.className = 'mark-fp';
    chip.textContent = 'Possible false positive';
    cell.appendChild(chip);
    whole(chip, cell, 'Reason chip');
    chip.remove();
  }
  return JSON.stringify(bad);
})()"#
    .replace("TABLE", table)
    .replace("TREE", if tree { "true" } else { "false" })
}

/// Whether paths are drawn in the order written, in the first row of `table`: for a path that starts
/// with a dot and one that starts with a number folder, every character's box must lie right of the
/// one before it. The text is put into the cell for one script call and taken out again.
fn path_order_js(table: &str) -> String {
    r#"(() => {
  const bad = [];
  const cell = document.querySelector('TABLE tbody tr.site-row .col-loc');
  if (!cell) return JSON.stringify(['no File:line cell']);
  const box = cell.querySelector('.site-loc') || cell;
  const node = box.firstChild;
  const saved = node.data;
  for (const path of ['.github/workflows/ci.yml:12', '2024/report.ts:3']) {
    node.data = path;
    let before = -Infinity;
    for (let i = 0; i < path.length; i++) {
      const range = document.createRange();
      range.setStart(node, i);
      range.setEnd(node, i + 1);
      const left = range.getBoundingClientRect().left;
      if (left < before - 0.5) { bad.push(path + ': character ' + i + ' is drawn left of the one before it'); break; }
      before = left;
    }
  }
  node.data = saved;
  return JSON.stringify(bad);
})()"#
        .replace("TABLE", table)
}

/// A group header whose content is not on its chevron's line, or whose "Show next" button is cut.
fn group_header_problems_js(table: &str) -> String {
    r#"(() => {
  const bad = [];
  // The headers are at the top of the table: scroll its own box there first.
  for (const e of document.querySelector('TABLE').querySelectorAll('*')) {
    if (e.scrollHeight > e.clientHeight + 1 && ['auto', 'scroll'].includes(getComputedStyle(e).overflowY)) e.scrollTop = 0;
  }
  const box = document.querySelector('TABLE').getBoundingClientRect();
  let seen = 0;
  const injected = [];
  const kept = [];
  for (const tr of document.querySelectorAll('TABLE tr.chorale-group-header')) {
    const row = tr.getBoundingClientRect();
    if (row.bottom < box.top || row.top > box.bottom) continue;
    seen++;
    const chevron = tr.querySelector('button[id*="-tg-"]');
    const content = tr.querySelector('.chorale-group-header-content');
    // The widest header there is: a group with unread sites says "Show next" and how much is loaded
    // (the seed has no group that big). It is added here, measured, and taken away again below.
    const node = tr.querySelector('.tree-node');
    if (node && !node.querySelector('.sites-more')) {
      const more = document.createElement('span');
      more.className = 'sites-more';
      more.innerHTML = '<button class="btn-edit-sm">Show next 500 of 854 remaining</button><span>500 of 1,354 loaded</span>';
      node.appendChild(more);
      injected.push(more);
    }
    // A name of about forty characters beside "Show next": it wraps onto a second line whole, never
    // an ellipsis ("Handlers that s...").
    const label = tr.querySelector('.tree-label');
    if (label && !label.dataset.camerataKept) {
      label.dataset.camerataKept = label.textContent;
      label.textContent = 'Handlers that should validate every input';
      kept.push(label);
    }
    const name = (label || tr).textContent.trim().slice(0, 24);
    if (label) {
      const ls = getComputedStyle(label);
      if (label.scrollWidth > label.clientWidth + 1 || label.scrollHeight > label.clientHeight + 1) bad.push(name + ': the group name is cut');
      if (ls.textOverflow === 'ellipsis' && ls.whiteSpace === 'nowrap') bad.push(name + ': the group name can end in an ellipsis');
      const lr = label.getBoundingClientRect();
      if (lr.right > row.right + 1) bad.push(name + ': the group name runs past the row');
    }
    if (!chevron || !content) { bad.push(name + ': no chevron or no content'); continue; }
    const c = chevron.getBoundingClientRect();
    const t = content.getBoundingClientRect();
    if (t.top > c.bottom - 1) bad.push(name + ': the content is on a line below its chevron');
    if (t.right > row.right + 1) bad.push(name + ': the content ends at ' + Math.round(t.right) + ', past the row at ' + Math.round(row.right));
    for (const b of tr.querySelectorAll('.sites-more button, .sites-error button')) {
      const r = b.getBoundingClientRect();
      if (b.scrollWidth > b.clientWidth + 1 || r.right > row.right + 1) bad.push(name + ': "' + b.textContent.trim() + '" is cut');
    }
  }
  if (seen === 0) bad.push('no group header in view');
  for (const more of injected) more.remove();
  for (const l of kept) { l.textContent = l.dataset.camerataKept; delete l.dataset.camerataKept; }
  return JSON.stringify(bad);
})()"#
    .replace("TABLE", table)
}

/// The headlines of the first visible rows that run to more than `max` lines.
fn long_headlines_js(table: &str, max: u32) -> String {
    r#"JSON.stringify([...document.querySelectorAll('TABLE tbody tr.site-row .col-headline')]
  .slice(0, 6)
  .filter(h => h.getBoundingClientRect().height > MAX * parseFloat(getComputedStyle(h).lineHeight) + 2)
  .map(h => h.textContent.trim() + ' is ' + Math.round(h.getBoundingClientRect().height) + 'px high'))"#
        .replace("TABLE", table)
        .replace("MAX", &max.to_string())
}

/// Fix the scrollbar state of the page, so a test does not depend on the machine's setting:
/// classic scrollbars (15px, always shown) or overlay scrollbars (no room taken).
fn set_scrollbars(stack: &Stack, classic: bool) {
    let size = if classic { "15px" } else { "0px" };
    stack.js(&format!(
        "(() => {{ let s = document.getElementById('scrollbar-state'); if (!s) {{ s = document.createElement('style'); \
         s.id = 'scrollbar-state'; document.head.appendChild(s); }} \
         s.textContent = '*::-webkit-scrollbar {{ width: {size}; height: {size}; -webkit-appearance: none }} \
         *::-webkit-scrollbar-thumb {{ background: #888 }}'; }})()"
    ));
}

/// The width the table's vertical scroller gives to its scrollbar (`offsetWidth - clientWidth`), or
/// -1 when no element of the table scrolls vertically (the seed must overflow for the check to mean
/// anything).
fn vertical_scrollbar_width(stack: &Stack) -> f64 {
    stack
        .js(
            r#"(() => {
  const e = [...document.querySelectorAll('.review-table *')].find(e =>
    e.scrollHeight > e.clientHeight + 1 && ['auto', 'scroll'].includes(getComputedStyle(e).overflowY));
  return e ? e.offsetWidth - e.clientWidth : -1;
})()"#,
        )
        .as_f64()
        .expect("a width")
}

/// Whether `table` scrolls sideways inside its box.
pub(super) fn scrolls_sideways_js(table: &str) -> String {
    r#"String([...document.querySelector('TABLE').querySelectorAll('*')].some(e =>
  e.scrollWidth > e.clientWidth + 1 && ['auto', 'scroll'].includes(getComputedStyle(e).overflowX)))"#
        .replace("TABLE", table)
}

fn open_the_tree_table() -> Stack {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    open_row(&stack, &model, "sql-02");
    stack.wait_for(
        "the review table",
        "T.count('.review-table thead th') >= 10",
    );
    stack
}

/// Every badge of the table with the longest text it can have, as JSON of what is wrong: one that
/// is more than one line high, reaches over its cell, or is cut without "\u{2026}". Each text is put
/// into the first row for one script call and taken out again.
fn badge_problems_js() -> String {
    r#"(() => {
  const bad = [];
  const row = document.querySelector('.review-table tbody tr.site-row');
  const long = 'carried by camerata.security.taint-log-secret-js at a-file-with-a-long-name.controller.ts:1341';
  const marks = ['esc', 'cand', 'over', 'outlier', 'new', 'stale', 'moved', 'held', 'dup', 'edited', 'also', 'carried', 'fp'];
  const cases = [
    ...marks.map(m => ['.col-markers', '<span class="mark-cell"><span class="mark-' + m + '">' + long + '</span><span class="mark-fold">+3</span></span>', '.mark-' + m]),
    ['.col-kind', '<span class="kind-chip kind-informational">Convention observed</span>', '.kind-chip'],
    ['.col-sev', '<span class="tree-badge tree-badge-yellow">Medium</span>', '.tree-badge'],
  ];
  for (const [column, html, badge] of cases) {
    const cell = row.querySelector(column);
    const td = cell.closest('td');
    // The app's own nodes are put back as they were, not drawn again from text.
    const own = [...cell.childNodes];
    cell.innerHTML = html;
    const el = cell.querySelector(badge);
    const cs = getComputedStyle(el), b = el.getBoundingClientRect(), c = td.getBoundingClientRect();
    const line = parseFloat(cs.lineHeight) || parseFloat(cs.fontSize) * 1.5;
    const extra = ['paddingTop', 'paddingBottom', 'borderTopWidth', 'borderBottomWidth'].reduce((n, k) => n + parseFloat(cs[k]), 0);
    if (b.height > line + extra + 2) bad.push(badge + ' is ' + Math.round(b.height) + 'px high');
    if (b.left < c.left - 0.5 || b.right > c.right + 0.5) bad.push(badge + ' reaches over its cell');
    if (el.scrollWidth > el.clientWidth + 1 && cs.textOverflow !== 'ellipsis') bad.push(badge + ' is cut without an ellipsis');
    if (badge.startsWith('.mark-') && el.scrollWidth <= el.clientWidth + 1) bad.push(badge + ' should have been cut: the case measures nothing');
    cell.replaceChildren(...own);
  }
  return JSON.stringify(bad);
})()"#
        .to_string()
}

/// The owner's picture of 25 December: "carried by <rule> at <file>" broke over seven lines into a
/// tall oval with its text over the edge.
#[test]
fn a_badge_is_one_line_inside_its_cell_at_the_narrowest_column() {
    let stack = open_the_tree_table();
    let table = ".review-table";
    for width in [1440, 1000] {
        at_width(&stack, width);
        assert_eq!(stack.js_string(&badge_problems_js()), "[]", "{width} wide");
    }
    at_width(&stack, 1440);
    for label in ["Markers", "Kind", "Severity"] {
        let start = header_width_in(&stack, table, label);
        let (x, y) = handle_in(&stack, table, label);
        // Further left than the column can go: it stops at its narrowest.
        stack.drag((x, y), (x - 200.0, y));
        stack.wait_frames(10);
        let now = header_width_in(&stack, table, label);
        assert!(now <= start, "{label} was {start} and is {now}");
        assert_eq!(
            stack.js_string(&badge_problems_js()),
            "[]",
            "{label} at {now}px"
        );
    }
}

#[test]
fn the_tree_shows_every_chip_button_and_path_end_whole() {
    let stack = open_the_tree_table();
    for width in [1440, 1280, 1101, 1000] {
        at_width(&stack, width);
        assert_eq!(
            stack.js_string(&whole_cells_js(".review-table", true)),
            "[]",
            "a badge, a button or a path is wrong at {width} wide"
        );
    }
}

#[test]
fn the_tree_group_header_keeps_its_content_on_the_chevrons_line() {
    let stack = open_the_tree_table();
    for width in [1440, 1280, 1101, 1000] {
        at_width(&stack, width);
        assert_eq!(
            stack.js_string(&group_header_problems_js(".review-table")),
            "[]",
            "a group header breaks at {width} wide"
        );
    }
}

#[test]
fn with_overlay_scrollbars_an_ordinary_headline_takes_three_lines_at_most_at_1440() {
    let stack = open_the_tree_table();
    set_scrollbars(&stack, false);
    at_width(&stack, 1440);
    assert_eq!(
        vertical_scrollbar_width(&stack),
        0.0,
        "overlay scrollbars take no room"
    );
    assert_eq!(
        stack.js_string(&long_headlines_js(".review-table", 3)),
        "[]",
        "an ordinary headline runs past three lines at 1440 with overlay scrollbars"
    );
}

#[test]
fn with_classic_scrollbars_an_ordinary_headline_takes_four_lines_at_most_at_1440() {
    let stack = open_the_tree_table();
    set_scrollbars(&stack, true);
    at_width(&stack, 1440);
    assert_eq!(
        vertical_scrollbar_width(&stack),
        15.0,
        "classic scrollbars take 15px"
    );
    assert_eq!(
        stack.js_string(&long_headlines_js(".review-table", 4)),
        "[]",
        "an ordinary headline runs past four lines at 1440 with classic scrollbars"
    );
}

#[test]
fn a_clicked_headline_cell_keeps_its_text_clear_of_the_outline_and_under_its_header() {
    let stack = open_the_tree_table();
    at_width(&stack, 1440);
    stack.click(".review-table tbody tr.site-row .col-headline", "");
    stack.wait_reads(
        "the clicked headline clear of the outline and under its header",
        r#"(() => {
  const span = [...document.querySelectorAll('.review-table tbody tr.site-row .col-headline')][0];
  const td = span.closest('td');
  const s = span.getBoundingClientRect(), t = td.getBoundingClientRect();
  const th = [...document.querySelectorAll('.review-table thead th')].find(h => h.textContent.trim().startsWith('Headline'));
  const range = document.createRange();
  const first = [...th.childNodes].find(n => n.nodeType === 3 && n.textContent.trim());
  range.selectNodeContents(first);
  const h = range.getBoundingClientRect();
  const bad = [];
  // The active cell's outline, read from the page (it also proves the click made the cell active).
  const outline = Math.max(0, ...[...document.querySelectorAll('.review-table td, .review-table td *')]
    .map(e => getComputedStyle(e)).filter(c => c.outlineStyle !== 'none').map(c => parseFloat(c.outlineWidth)));
  if (!(outline >= 1)) bad.push('no active cell outline (' + outline + 'px)');
  if (s.left < t.left + outline) bad.push('the text starts ' + (s.left - t.left) + 'px inside the cell (the outline is ' + outline + 'px)');
  if (s.right > t.right - outline) bad.push('the text ends ' + (t.right - s.right) + 'px inside the cell');
  if (Math.abs(s.left - h.left) > 1.5) bad.push('the text is ' + Math.round((s.left - h.left) * 10) / 10 + 'px off its header');
  return JSON.stringify(bad);
})()"#,
        "[]",
    );
}

#[test]
fn the_tree_columns_share_the_box_and_scroll_only_when_it_is_narrower_than_their_minimums() {
    let stack = open_the_tree_table();
    for width in [1440, 1280] {
        at_width(&stack, width);
        assert_eq!(
            stack.js_string(&scrolls_sideways_js(".review-table")),
            "false",
            "the table scrolls sideways at {width} wide though its minimums fit the box"
        );
    }
    // A wider box hands its spare room to File:line and Headline, so the path shows more of itself.
    at_width(&stack, 1000);
    let wide = stack.js_string(
        "String(document.querySelector('.review-table .col-headline').getBoundingClientRect().width)",
    );
    at_width(&stack, 1440);
    let narrow = stack.js_string(
        "String(document.querySelector('.review-table .col-headline').getBoundingClientRect().width)",
    );
    let (wide, narrow): (f64, f64) = (wide.parse().unwrap(), narrow.parse().unwrap());
    assert!(
        wide > narrow + 25.0,
        "the stacked table (965 wide) gives Headline more than the beside one: {wide} against {narrow}"
    );
}

#[test]
fn the_tree_draws_a_path_in_the_order_it_is_written() {
    let stack = open_the_tree_table();
    for width in [1440, 1000] {
        at_width(&stack, width);
        assert_eq!(
            stack.js_string(&path_order_js(".review-table")),
            "[]",
            "a path is drawn out of order in the Tree at {width} wide"
        );
    }
}

/// Open the Escalations queue with a row's pane beside it.
fn open_the_queue() -> Stack {
    let stack = Stack::open(Seed::Base);
    stack.show_old_screens();
    stack.click(".triage-tab", "Escalations");
    stack.wait_for("a queue row", "T.count('.queue-row') > 0");
    stack.click(".queue-row .col-loc", "");
    stack.wait_for("its pane", "T.count('.site-detail') > 0");
    stack
}

#[test]
fn the_queue_draws_a_path_in_the_order_it_is_written_and_cuts_it_from_the_left() {
    let stack = open_the_queue();
    for width in [1440, 1000] {
        at_width(&stack, width);
        assert_eq!(
            stack.js_string(&path_order_js(".queue-region")),
            "[]",
            "a path is drawn out of order in the queue at {width} wide (a dot or a number folder moved to the end)"
        );
    }
}

#[test]
fn the_queue_shows_every_chip_and_button_whole() {
    let stack = open_the_queue();
    for width in [1440, 1280, 1101, 1000] {
        at_width(&stack, width);
        assert_eq!(
            stack.js_string(&whole_cells_js(".queue-region", false)),
            "[]",
            "a chip or a button is cut in the queue at {width} wide"
        );
    }
}

#[test]
fn the_queue_decision_sits_in_the_middle_of_its_row_like_the_other_cells() {
    let stack = open_the_queue();
    at_width(&stack, 1440);
    assert_eq!(
        stack.js_string(
            r#"(() => {
  const tr = [...document.querySelectorAll('.queue-region tr.queue-row')][0];
  const mid = el => { const r = el.getBoundingClientRect(); return (r.top + r.bottom) / 2; };
  const dec = tr.querySelector('.col-dec');
  const sev = tr.querySelector('.col-sev');
  const row = tr.getBoundingClientRect();
  const d = Math.abs(mid(dec.firstElementChild || dec) - mid(tr));
  const bad = [];
  if (getComputedStyle(dec).verticalAlign !== getComputedStyle(sev).verticalAlign) bad.push('Decision aligns ' + getComputedStyle(dec).verticalAlign + ', Severity ' + getComputedStyle(sev).verticalAlign);
  if (d > 3) bad.push('the Decision text is ' + Math.round(d) + 'px off the middle of its row');
  if (getComputedStyle(dec).display !== getComputedStyle(sev).display) bad.push('Decision is display ' + getComputedStyle(dec).display + ', Severity ' + getComputedStyle(sev).display);
  return JSON.stringify(bad);
})()"#
        ),
        "[]"
    );
}

#[test]
fn dragging_the_headline_handle_right_only_grows_the_column() {
    let stack = open_the_tree_table();
    at_width(&stack, 1440);
    let table = ".review-table";
    let start = header_width_in(&stack, table, "Headline");
    let (x, y) = handle_in(&stack, table, "Headline");
    // Press, then move right in steps: the column is never narrower than where it started.
    stack.drag((x, y), (x + 40.0, y));
    wait_width(&stack, table, "Headline", start + 40.0);
    let after = header_width_in(&stack, table, "Headline");
    assert!(
        after >= start - 1.0,
        "a drag to the right made Headline narrower: {start} before, {after} after"
    );
    assert!(
        (after - (start + 40.0)).abs() < 6.0,
        "a drag of 40px should move the edge 40px: {start} before, {after} after"
    );
}

#[test]
fn the_tree_does_not_scroll_sideways_at_1280_with_always_shown_scrollbars() {
    let stack = open_the_tree_table();
    // Classic scrollbars take 15px of the box (a Mac with a mouse, or "always show scroll bars").
    set_scrollbars(&stack, true);
    at_width(&stack, 1280);
    assert_eq!(
        stack.js_string(&scrolls_sideways_js(".review-table")),
        "false",
        "the table scrolls sideways at 1280 with classic scrollbars"
    );
    assert_eq!(
        stack.js_string(&fit_problems_js(".review-table", ".site-detail")),
        "[]"
    );
}

/// The file name (what follows the last slash) of a Tree path shows whole, not cut from the left:
/// a long-ish path is put into the first visible File:line cell for one script call.
fn file_name_whole_js(paths: &str) -> String {
    r#"(() => {
  const box = document.querySelector('.review-table').getBoundingClientRect();
  const tr = [...document.querySelectorAll('.review-table tbody tr.site-row')].find(r => {
    const b = r.getBoundingClientRect();
    return b.top >= box.top && b.bottom <= Math.min(box.bottom, innerHeight);
  });
  if (!tr) return JSON.stringify(['no visible row']);
  const cell = tr.querySelector('.col-loc');
  const node = tr.querySelector('.site-loc').firstChild;
  const saved = node.data;
  const bad = [];
  for (const path of PATHS) {
    node.data = path;
    const at = path.lastIndexOf('/') + 1;
    const range = document.createRange();
    range.setStart(node, at);
    range.setEnd(node, at + 1);
    const first = range.getBoundingClientRect().left;
    const room = cell.getBoundingClientRect().left;
    if (first < room - 0.5) bad.push(path + ': the file name starts ' + Math.round(room - first) + 'px left of the cell');
  }
  node.data = saved;
  return JSON.stringify(bad);
})()"#
        .replace("PATHS", paths)
}

#[test]
fn the_tree_shows_a_file_name_whole_at_1440_and_1000() {
    let stack = open_the_tree_table();
    for width in [1440, 1000] {
        at_width(&stack, width);
        // 1440 holds a name like `users13.ts:341` (14 characters); the stacked 1000 holds a longer one.
        let names = if width == 1440 {
            file_name_whole_js("['api/src/users13.ts:341']")
        } else {
            file_name_whole_js("['api/src/users13.ts:341', 'src/billing-handlers.ts:1207']")
        };
        assert_eq!(
            stack.js_string(&names),
            "[]",
            "a file name is cut from the left in the Tree at {width} wide"
        );
    }
}

#[test]
fn dragging_the_file_line_handle_right_only_grows_the_column() {
    let stack = open_the_tree_table();
    for width in [1440, 1000] {
        at_width(&stack, width);
        let table = ".review-table";
        let start = header_width_in(&stack, table, "File:line");
        let (x, y) = handle_in(&stack, table, "File:line");
        stack.drag((x, y), (x + 30.0, y));
        wait_width(&stack, table, "File:line", start + 30.0);
        let after = header_width_in(&stack, table, "File:line");
        assert!(
            after >= start - 1.0 && (after - (start + 30.0)).abs() < 6.0,
            "a drag of 30px to the right at {width} wide: File:line was {start}, now {after}"
        );
        stack.click("[data-control=\"reset-widths\"]", "Reset widths");
        wait_nothing_dragged(&stack);
    }
}

#[test]
fn a_badge_or_chip_cell_in_the_tree_never_draws_an_ellipsis() {
    // A cell that holds a badge or a chip must clip, not ellipsize: on a Mac a badge a pixel too
    // wide drew a "..." that read as a stray dot between Medium and DEFECT.
    let stack = open_the_tree_table();
    at_width(&stack, 1440);
    assert_eq!(
        stack.js_string(
            r#"JSON.stringify([...document.querySelectorAll('.review-table tbody tr.site-row td')]
  .filter(td => td.querySelector('.col-sev, .col-kind, .col-markers, .col-dec, .col-s1, .col-ask') && getComputedStyle(td).textOverflow === 'ellipsis')
  .map(td => td.querySelector('span').className).slice(0, 6))"#
        ),
        "[]"
    );
}

#[test]
fn a_long_drag_of_one_flexible_column_leaves_the_other_its_minimum() {
    let table = ".review-table";
    for (label, other, min) in [
        ("File:line", "Headline", 67.0),
        ("Headline", "File:line", 67.0),
    ] {
        // A new page for each column: Reset widths does not give a flexible column its own width
        // back, so the second drag would not start from the default table.
        let stack = open_the_tree_table();
        at_width(&stack, 1440);
        let start = header_width_in(&stack, table, label);
        let (x, y) = handle_in(&stack, table, label);
        stack.drag((x, y), (x + 400.0, y));
        wait_width(&stack, table, label, start + 400.0);
        let left = header_width_in(&stack, table, other);
        assert!(
            left >= min - 1.0,
            "dragging {label} 400px right left {other} only {left}px (minimum {min})"
        );
    }
}

#[test]
fn a_long_stage_2_phrase_ends_in_an_ellipsis_and_not_a_silent_cut() {
    let stack = open_the_tree_table();
    at_width(&stack, 1440);
    assert_eq!(
        stack.js_string(
            r#"(() => {
  const span = document.querySelector('.review-table tbody tr.site-row .col-s2');
  if (!span) return 'no Stage 2 cell';
  const node = span.firstElementChild ? span.firstElementChild.firstChild : span.firstChild;
  const saved = node.data;
  node.data = 'Unauthenticated reach of a privileged route';
  const cs = getComputedStyle(span);
  const td = span.closest('td');
  const cut = span.scrollWidth > span.clientWidth + 1 || td.scrollWidth > td.clientWidth + 1 || span.getBoundingClientRect().right > td.getBoundingClientRect().right;
  const ok = !cut || (cs.textOverflow === 'ellipsis' && cs.display !== 'inline');
  node.data = saved;
  return ok ? 'ok' : 'a long Stage 2 phrase is cut with no ellipsis (' + cs.display + ', ' + cs.textOverflow + ')';
})()"#
        ),
        "ok"
    );
}

/// The widths of the two flexible columns, and whether the table scrolls sideways.
fn flexible_widths(stack: &Stack) -> (f64, f64, bool) {
    let table = ".review-table";
    (
        header_width_in(stack, table, "File:line"),
        header_width_in(stack, table, "Headline"),
        stack.js_string(&scrolls_sideways_js(table)) == "true",
    )
}

fn assert_floors(stack: &Stack, what: &str) {
    let (loc, head, _) = flexible_widths(stack);
    assert!(loc >= 66.0, "{what}: File:line is {loc}px (floor 67)");
    assert!(head >= 66.0, "{what}: Headline is {head}px (floor 67)");
}

#[test]
fn a_wide_file_line_drag_keeps_both_floors_when_the_window_gets_narrower() {
    let stack = open_the_tree_table();
    at_width(&stack, 1440);
    let start = header_width_in(&stack, ".review-table", "File:line");
    let (x, y) = handle_in(&stack, ".review-table", "File:line");
    stack.drag((x, y), (x + 400.0, y));
    wait_width(&stack, ".review-table", "File:line", start + 400.0);
    assert_floors(&stack, "after the drag at 1440");
    at_width(&stack, 1280);
    assert_floors(&stack, "after the window got narrower (1280)");
    assert!(
        flexible_widths(&stack).2,
        "the table scrolls sideways when the dragged widths do not fit"
    );
    stack.click("[data-control=\"reset-widths\"]", "Reset widths");
    stack.wait_for(
        "the default minimum back",
        "getComputedStyle(document.querySelector('.review-table table')).minWidth === '666px'",
    );
}

#[test]
fn a_saved_file_line_width_keeps_both_floors_after_a_reload_at_1280() {
    let stack = open_the_tree_table();
    at_width(&stack, 1440);
    let start = header_width_in(&stack, ".review-table", "File:line");
    let (x, y) = handle_in(&stack, ".review-table", "File:line");
    stack.drag((x, y), (x + 400.0, y));
    wait_width(&stack, ".review-table", "File:line", start + 400.0);
    wait_kept(&stack, "review", start + 400.0);
    stack.reload();
    stack.wait_for(
        "the review table",
        "T.count('.review-table thead th') >= 10",
    );
    at_width(&stack, 1280);
    stack.wait_for(
        "the saved width restored",
        "getComputedStyle(document.querySelector('.review-table table')).minWidth !== '666px'",
    );
    assert_floors(&stack, "after a reload at 1280");
    assert!(flexible_widths(&stack).2, "the table scrolls sideways");
}

#[test]
fn a_wide_kind_drag_keeps_both_flexible_floors() {
    let stack = open_the_tree_table();
    at_width(&stack, 1440);
    let start = header_width_in(&stack, ".review-table", "Kind");
    let (x, y) = handle_in(&stack, ".review-table", "Kind");
    stack.drag((x, y), (x + 250.0, y));
    stack.wait_for(
        "the Kind column wider",
        "getComputedStyle(document.querySelector('.review-table table')).minWidth !== '666px'",
    );
    wait_width(&stack, ".review-table", "Kind", start + 250.0);
    assert_floors(&stack, "after a Kind drag of 250px at 1440");
}

#[test]
fn a_stage_2_dragged_wide_shows_its_text_past_150px() {
    let stack = open_the_tree_table();
    at_width(&stack, 1440);
    assert_eq!(
        stack.js_string(
            "getComputedStyle(document.querySelector('.review-table .col-s2')).maxWidth"
        ),
        "none",
        "the old 150px limit must not apply to the Stage 2 block"
    );
}

#[test]
fn at_1280_a_file_line_drag_of_100px_grows_it_and_the_table_scrolls_sideways() {
    let stack = open_the_tree_table();
    at_width(&stack, 1280);
    let start = header_width_in(&stack, ".review-table", "File:line");
    let (x, y) = handle_in(&stack, ".review-table", "File:line");
    stack.drag((x, y), (x + 100.0, y));
    wait_width(&stack, ".review-table", "File:line", start + 100.0);
    let (loc, head, scrolls) = flexible_widths(&stack);
    assert!(
        (loc - (start + 100.0)).abs() < 8.0,
        "File:line was {start}px and a drag of 100px made it {loc}px"
    );
    assert!(head >= 66.0, "Headline is {head}px (floor 67)");
    assert!(
        scrolls,
        "the table scrolls sideways once the dragged width does not fit"
    );
}

/// Open the sub-group of the SQL rule in the `Moved` seed and return the first site row's place.
fn open_sql_rows(stack: &Stack) -> String {
    let rule = "SEC-NO-RAW-SQL-CONCAT-1";
    open_subgroup(
        stack,
        "cat:security",
        &format!("rule:{rule}"),
        &format!("sub:{rule}/0"),
        1,
    );
    stack.wait_for("the first row's place", "T.count('.site-row .col-loc') > 0");
    stack.js_string("document.querySelector('.site-row .col-loc').textContent.trim()")
}

/// The press helper reaches a row a reviewer can see by scrolling the table: a row inside the
/// window that the table's own scroller has clipped (its box ends above the row) is scrolled back
/// into the scroller and pressed, and the detail opens on it.
#[test]
fn a_row_clipped_by_the_tables_own_scroller_is_scrolled_back_and_pressed() {
    let stack = Stack::open(Seed::Moved);
    let place = open_sql_rows(&stack);
    // After the press helper has marked the row (and scrolled it to the middle), the table moves
    // its scroller on its own (it measures the rows it has just scrolled to): the row is left
    // inside the window and above the scroller's box. The hook does that just before the press.
    stack.click_with(".site-row .col-loc", &place, |s| {
        // read at once: the press helper has just marked the row, and the script moves it itself.
        let clipped = s.js_string(
            r#"(() => {
              const sc = document.querySelector('.chorale-root > div');
              const row = document.querySelector('[data-t-click]');
              const want = sc.getBoundingClientRect().top - 60;
              sc.scrollTop += row.getBoundingClientRect().top - want;
              const r = row.getBoundingClientRect(), b = sc.getBoundingClientRect();
              return String(r.top >= 0 && r.bottom <= window.innerHeight && r.bottom < b.top);
            })()"#,
        );
        assert_eq!(clipped, "true", "the row is not clipped above the scroller");
    });
    stack.wait_for(
        "the detail pane",
        &format!(
            "T.has('.site-detail .site-detail-where', {})",
            support::js_str(&place)
        ),
    );
}

/// A row nothing scrolls into the clear is never pressed: the press is refused at the deadline,
/// naming what is on top, and the detail never opens.
#[test]
fn a_row_under_something_that_never_moves_is_refused_naming_what_is_on_top() {
    let stack = Stack::open(Seed::Moved);
    let place = open_sql_rows(&stack);
    assert!(stack.js_bool(
        "(() => { const o = document.createElement('div'); o.className = 't-cover'; \
           o.style.cssText = 'position:fixed;inset:0;z-index:99999'; \
           document.body.appendChild(o); return true; })()"
    ));
    let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        stack.click(".site-row .col-loc", &place);
    }))
    .expect_err("a covered row was pressed");
    let text = refused
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| refused.downcast_ref::<&str>().map(|s| (*s).to_string()))
        .unwrap_or_default();
    assert!(
        text.contains("was not made")
            && text.contains("t-cover")
            && text.contains("is on top of it"),
        "{text}"
    );
    // A detail that an earlier try had opened would be on the screen by now.
    // read at once: the press gave up only after its whole deadline.
    assert_eq!(stack.js("T.count('.site-detail')").as_u64(), Some(0));
}
