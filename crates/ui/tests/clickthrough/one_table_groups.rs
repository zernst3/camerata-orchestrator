//! What the headers of the old Queue did, clicked through on the one table of the Inspection page
//! (#1624): a finished inspection opens on it with a line for each rule, a rule's findings are
//! decided together and read as a stack, the options of the rules are one button away, and ten
//! thousand findings are all there and answer the keys.

use std::time::{Duration, Instant};

use serde_json::json;

use super::one_table::{every_row_read, reach};
use super::queue_headers::QUEUE_CONTROLS;
use super::queue_replaced::latest_inspection;
use super::support::{js_str, Seed, SeededProject, Stack};
use super::{node_path_of, open_node, open_subgroup, token, LIVE_DOCK_UNDO};

const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const FILE: &str = "src/orders/export.rs";
const LINE: u64 = 31;

/// The base project with its latest inspection saved as the draft the results screen opens.
const SAVED: Seed = Seed::Base.then(save_the_inspection);

/// The same with about 10,000 findings.
const SAVED_AT_SCALE: Seed = Seed::Scale.then(save_the_inspection);

fn save_the_inspection(project: &SeededProject) {
    let report = latest_inspection(project);
    project.post(
        &project.draft_path(),
        &json!({ "scan": report, "audit": report }),
    );
}

#[test]
fn a_finished_inspection_opens_on_the_table_with_one_line_for_each_rule() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.open_project("Acme Portal", &super::full_app::INSPECTION);
    stack.propose_rules();
    stack.press_inspect();
    stack.wait_for_start_on();
    stack.press_start();
    stack.wait_for(
        "the page on Queue",
        "T.count('.kind-switch [data-kind=\"Queue\"][aria-pressed=\"true\"]') === 1",
    );
    every_row_read(&stack);
    // Every area opened: a rule is one line, whatever its number of findings.
    let closed =
        "tr.chorale-group-header[aria-level=\"1\"] .chorale-group-toggle[aria-expanded=\"false\"]";
    stack.wait_for("the areas", "T.count('.tree-node') > 0");
    while stack.js_bool(&format!("T.count({}) > 0", js_str(closed))) {
        let before = stack.js("T.count('.tree-node')").to_string();
        stack.click(closed, "");
        stack.wait_for("its rules", &format!("T.count('.tree-node') > {before}"));
    }
    // How many lines the parts of each rule's head take: parts beside each other overlap in height.
    let lines = stack.js_string(
        "JSON.stringify([...document.querySelectorAll('tr.chorale-group-header[aria-level=\"2\"]')]\
         .map(e => { const n = e.querySelector('.tree-node'); \
           const r = document.createRange(); r.selectNodeContents(n); \
           const parts = [...r.getClientRects()].filter(b => b.width > 0).sort((a, b) => a.top - b.top); \
           let count = 0, end = -Infinity; \
           for (const b of parts) { \
             if ((b.top + b.bottom) / 2 > end) { count++; end = b.bottom; } \
             else end = Math.max(end, b.bottom); } \
           return [n.dataset.node, count]; }))",
    );
    let lines: Vec<(String, i64)> = serde_json::from_str(&lines).expect("the rules' lines");
    assert!(!lines.is_empty(), "{}", stack.page_text());
    let rules: std::collections::BTreeSet<_> = lines.iter().map(|(id, _)| id).collect();
    assert_eq!(
        rules.len(),
        lines.len(),
        "one line for each rule: {lines:?}"
    );
    assert!(lines.iter().all(|(_, count)| *count == 1), "{lines:?}");
    stack.assert_no_model_calls();
}

/// Open the row's group and put the cursor on the group, with its rows on the screen.
fn to_the_group(stack: &Stack) {
    let (category, rule, sub, rows) = node_path_of(stack, RULE, FILE, LINE);
    open_subgroup(stack, &category, &rule, &sub, rows);
    let label = format!(".tree-node[data-node=\"{}\"] .tree-label", token(&sub));
    stack.click(&label, "");
    stack.wait_for(
        "the group in the pane",
        "T.count('.node-actions .pane-dispose') > 0",
    );
}

#[test]
fn left_goes_from_a_row_to_its_group_and_then_shuts_it() {
    let stack = Stack::open_app(SAVED);
    reach(&stack);
    let (category, rule, sub, rows) = node_path_of(&stack, RULE, FILE, LINE);
    open_subgroup(&stack, &category, &rule, &sub, rows);
    stack.click(".site-row .col-loc", &format!("{FILE}:{LINE}"));
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    let on = format!(
        "T.count('.tree-node.focused[data-node=\"{}\"]') === 1",
        token(&sub)
    );
    stack.key("ArrowLeft");
    stack.wait_for("the cursor on the group", &on);
    assert!(
        stack.js_bool("T.count('.site-row') > 0"),
        "it is still open"
    );
    stack.key("ArrowLeft");
    stack.wait_for("the group shut", "T.count('.site-row') === 0");
    assert!(stack.js_bool(&on), "the cursor stays on it");
    stack.assert_no_model_calls();
}

fn records(stack: &Stack) -> usize {
    stack.store("decisions")["decisions"]
        .as_array()
        .map_or(0, Vec::len)
}

/// Confirm the row's group with a reason, and wait for the page to count its rows as confirmed.
fn confirm_the_group(stack: &Stack) {
    reach(stack);
    let before = stack.strip();
    let stored = records(stack);
    to_the_group(stack);
    stack.click(".node-actions .pane-dispose", "Confirm all");
    stack.wait_for("the plan", "T.has('.batch-sentence', 'This writes')");
    let said = stack.js_string("document.querySelector('.batch-sentence').innerText");
    let named: usize = said
        .trim_start_matches("This writes ")
        .split(' ')
        .next()
        .and_then(|n| n.replace(',', "").parse().ok())
        .unwrap_or_else(|| panic!("the prompt names a number: {said}"));
    stack.type_into(".queue-reason-input", "", "one fix for every one of them");
    stack.read_the_plan();
    stack.click(".queue-prompt-commit", "");
    stack.wait_for(
        "the undo bar",
        &format!("T.count({}) === 1", js_str(LIVE_DOCK_UNDO)),
    );
    stack.wait_on_state(
        "the page to count the group's rows as confirmed",
        || {
            let now = stack.strip();
            now.confirmed == before.confirmed + named && now.unresolved + named == before.unresolved
        },
        || format!("{:?}, before {before:?}: {said}", stack.strip()),
    );
    let held = stack.store("decisions");
    let fresh = &held["decisions"].as_array().expect("decisions")[stored..];
    let groups: Vec<_> = fresh
        .iter()
        .filter(|d| d["scope"]["node"].is_string())
        .collect();
    assert_eq!(groups.len(), 1, "the group is decided once: {fresh:?}");
    assert_eq!(
        groups[0]["applies_to"].as_array().map(Vec::len),
        Some(named),
        "as many rows as the prompt named: {said}"
    );
    stack.assert_no_model_calls();
}

#[test]
fn confirm_all_on_a_group_moves_its_rows_out_of_undecided() {
    confirm_the_group(&Stack::open_app(SAVED));
}

/// The decision store answers late: the group decision is stored and stays on the screen.
#[test]
fn confirm_all_is_kept_and_stored_when_the_decision_store_answers_late() {
    let late = Duration::from_secs(2);
    confirm_the_group(&Stack::open_app_holding(SAVED, "/decisions", late));
}

/// #1394: the active project's read lands late, so the results draw before the app knows the
/// project. The table and its decisions come on once it does.
#[test]
fn confirm_all_works_when_the_active_project_read_lands_late() {
    let late = Duration::from_secs(8);
    confirm_the_group(&Stack::open_app_holding_first(
        SAVED,
        "projects/active",
        late,
    ));
}

#[test]
fn false_positive_all_asks_for_a_reason_before_anything_moves() {
    let stack = Stack::open_app(SAVED);
    reach(&stack);
    let (before, stored) = (stack.strip(), records(&stack));
    to_the_group(&stack);
    stack.click(".node-actions .pane-dispose", "False positive all");
    stack.wait_for("the plan", "T.has('.batch-sentence', 'This writes')");
    stack.read_the_plan();
    stack.click(".queue-prompt-commit", "");
    stack.wait_frames(30);
    assert_eq!(
        stack.js("T.count('.queue-reason-input')"),
        1,
        "it still asks"
    );
    assert_eq!(records(&stack), stored);
    stack.assert_shell_counts(&before);
    stack.assert_no_model_calls();
}

#[test]
fn the_stack_of_a_rules_findings_opens_from_a_row_and_esc_closes_it() {
    let stack = Stack::open_app(SAVED);
    reach(&stack);
    let (category, rule, sub, rows) = node_path_of(&stack, RULE, FILE, LINE);
    open_subgroup(&stack, &category, &rule, &sub, rows);
    stack.click(".site-row .col-loc", &format!("{FILE}:{LINE}"));
    stack.click(".site-detail-stack", "Stack");
    stack.wait_for("the stacked view", "T.count('.sk-panel') > 0");
    stack.key("Escape");
    stack.wait_for("the stacked view closed", "T.count('.sk-panel') === 0");
}

/// The options of every rule, the one nothing violates included, are under their own button. A
/// change waits for the next run of its rules, and a rule with evidence takes one line as well.
#[test]
fn the_rule_options_button_changes_options_for_the_next_run() {
    let stack = Stack::open_app(QUEUE_CONTROLS);
    reach(&stack);
    stack.show_view("Rule options");
    let view = stack.text(".rule-options-view");
    assert!(view.contains("API-1") && view.contains("CLEAN-1"), "{view}");
    let height = |rule: &str| {
        stack
            .js(&format!(
                "(() => {{ const r = T.all('.rule-options-view tr').find(t => t.querySelector('td') && t.textContent.includes('{rule}')); return r ? r.getBoundingClientRect().height : -1; }})()"
            ))
            .as_f64()
            .expect("a height")
    };
    let (plain, evidenced) = (height("API-1"), height("CLEAN-1"));
    assert!(plain > 0.0, "the API-1 row is drawn");
    assert!(
        (plain - evidenced).abs() < 1.0,
        "with evidence {evidenced}, without {plain}"
    );
    assert!(view.contains("src/api/v1.rs:3"), "the evidence: {view}");
    for (rule, said) in [
        ("API-1", "Re-run inspection for 1 changed rule"),
        ("CLEAN-1", "Re-run inspection for 2 changed rules"),
    ] {
        stack.js(&format!(
            "(() => {{ const s = document.querySelector('[data-control=\"rule-options-change\"][data-rule=\"{rule}\"]'); s.value = 'header'; s.dispatchEvent(new Event('change', {{ bubbles: true }})); }})()"
        ));
        stack.wait_for(
            said,
            &format!("document.body.innerText.includes({})", js_str(said)),
        );
    }
    // The change is still waiting beside the table.
    stack.show_view("Queue");
    every_row_read(&stack);
    assert!(stack.js_bool("document.body.innerText.includes('for 2 changed rules')"));
    stack.assert_no_model_calls();
}

/// The rows the engine threw out itself, one of them restored and still to be decided, are the
/// table's and not in the report's list. The button counts them from the tree on, and not only
/// when the table has read its last row, which takes a while on a big inspection.
#[test]
fn the_queue_button_counts_the_rows_the_report_leaves_out_before_they_are_read() {
    let late = Duration::from_secs(4);
    let stack = Stack::open_app_holding(SAVED, "/review/sites", late);
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.click("[data-test='open-project']", "");
    stack.click("button", "Continue where you left off");
    stack.wait_for("the tree", "T.count('.review-table') === 1");
    stack.wait_frames(30);
    assert_eq!(stack.js("T.count('.review-shown')"), 1);
    let early = stack.view_count("Queue");
    assert!(
        stack.js_bool("T.count('[data-control=\"review-feed-progress\"]') > 0"),
        "no row is read yet"
    );
    every_row_read(&stack);
    let over = stack
        .js_string("document.querySelector('.review-shown').textContent.match(/of ([0-9,]+)/)[1]");
    assert_eq!(early.to_string(), over, "said before and after the read");
    assert_eq!(stack.view_count("Queue"), early);
    stack.assert_no_model_calls();
}

/// How long ten thousand findings have to be read by the page.
const READ_BUDGET: Duration = Duration::from_secs(420);
/// What twenty presses of an arrow key may take, with everything read. Generous for a loaded
/// machine: a table that walks every row at every key takes far longer.
const KEYS_BUDGET: Duration = Duration::from_secs(20);

/// Twenty presses of Down, each seen on the screen before the next.
fn twenty_down(stack: &Stack, what: &str) {
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    const AT: &str = "(document.querySelector('.site-row.focused .site-loc') || { dataset: { site: '' } }).dataset.site";
    let started = Instant::now();
    // The press on the row goes to the app first, and ten thousand rows take a moment.
    stack.wait_for("a row to have the cursor", &format!("{AT} !== ''"));
    for _ in 0..20 {
        let at = stack.js_string(AT);
        stack.key("ArrowDown");
        stack.wait_for(
            "the next row",
            &format!("{AT} !== '' && {AT} !== {}", js_str(&at)),
        );
    }
    let took = started.elapsed();
    eprintln!("scale: twenty keys {what} took {took:?}");
    assert!(took < KEYS_BUDGET, "{what}: {took:?}");
}

/// Ten thousand findings: the button counts every one, a search narrows them, and the arrow keys
/// answer with the page's buttons over the table and a search on.
#[test]
fn ten_thousand_findings_are_all_there_and_answer_the_keys_with_a_search_on() {
    let stack = Stack::open_app(SAVED_AT_SCALE);
    let started = Instant::now();
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.click("[data-test='open-project']", "");
    stack.click("button", "Continue where you left off");
    let read = "T.count('.review-table') === 1 && T.count('.review-shown') === 1 \
                && T.count('[data-control=\"review-feed-progress\"]') === 0";
    while started.elapsed() < READ_BUDGET && !stack.js_bool(read) {
        std::thread::sleep(Duration::from_millis(500));
    }
    every_row_read(&stack);
    eprintln!(
        "scale: the page read everything after {:?}",
        started.elapsed()
    );

    const SHOWN: &str =
        "parseInt(document.querySelector('.review-shown').textContent.replace(/,/g, ''), 10)";
    let all = stack.js(SHOWN).as_u64().expect("a number");
    assert!(all >= 10_000, "{all} rows");
    // The button is drawn by the page above the table, a moment after the table's own line.
    stack.wait_for(
        "the button to count every row of the table: none is cut",
        &format!(
            "parseInt((document.querySelector('.kind-switch [data-kind=\"Queue\"] .triage-tab-count') \
             || {{ textContent: '' }}).textContent.replace(/,/g, ''), 10) === {all}"
        ),
    );

    // Flat, so that twenty rows are there to walk over whatever the groups hold.
    super::review_queue_parity::pick_order(&stack, "flat");
    super::review_queue_parity::wait_flat(&stack);
    stack.click(".site-row .col-loc", "");
    twenty_down(&stack, "with no search");
    stack.type_into(".review-search", "", "file0");
    stack.wait_for(
        "the search to narrow the table",
        &format!("{SHOWN} > 40 && {SHOWN} < {all}"),
    );
    stack.click(".site-row .col-loc", "");
    twenty_down(&stack, "with a search on");
    assert_eq!(stack.view_count("Queue"), all, "the button counts them all");
    stack.assert_no_model_calls();
}

/// The areas shut and open again one after the other: no group is left half open.
#[test]
fn an_area_shuts_with_everything_in_it() {
    let stack = Stack::open_app(SAVED);
    reach(&stack);
    let (category, rule, sub, rows) = node_path_of(&stack, RULE, FILE, LINE);
    let areas = stack.js("T.count('.tree-node')").as_u64();
    open_subgroup(&stack, &category, &rule, &sub, rows);
    let chevron = format!(
        "tr:has(.tree-node[data-node=\"{}\"]) .chorale-group-toggle",
        token(&category)
    );
    stack.click(&chevron, "");
    stack.wait_for(
        "no row and no rule",
        "T.count('.site-row') === 0 && T.count('tr.chorale-group-header[aria-level=\"2\"]') === 0",
    );
    assert_eq!(stack.js("T.count('.tree-node')").as_u64(), areas);
    open_node(&stack, &category);
    stack.wait_for(
        "its rules again",
        "T.count('tr.chorale-group-header[aria-level=\"2\"]') > 0",
    );
    stack.assert_no_model_calls();
}
