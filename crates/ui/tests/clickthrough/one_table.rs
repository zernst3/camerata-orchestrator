//! The Inspection page's one table with its row of buttons (#1624, #1592), clicked through in the
//! whole app on a saved inspection.
//!
//! * There is never a second list or table on the page, whatever is pressed: one check, run after
//!   every press.
//! * The number on a button is the rows its list shows.
//! * Another button and back finds the search, the filters and the place in the table.
//! * A group button never decides a critical, high or unsure row that was not on the screen.
//! * A decided row goes back to Unresolved, and tech debt is for now or for later.
//! * A split rule is decided from its button, and the gate stops holding it.

use std::path::Path;

use camerata_api_types::audit::{
    OptionCensus, Proposal, ProposalBasis, RuleConvention, StandardState,
};
use serde_json::{json, Value};

use super::queue_replaced::latest_inspection;
use super::review_queue_parity::{pick_order, wait_flat};
use super::support::{self, js_str, Seed, SeededProject, Stack, ESCALATED_CHIP};
use super::{node_path_of, open_subgroup, token};

/// A rule of the base seed with several rows, and one undecided medium row of it.
const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const FILE: &str = "src/orders/export.rs";
const LINE: u64 = 31;

/// A search that leaves many rows.
const SEARCH: &str = "src/";

/// The rule the code is split on.
const SPLIT: &str = "ARCH-PAR-1";

/// The base project's inspection saved as an earlier version of the app left it, with something
/// under every button.
const EVERY_BUTTON: Seed = Seed::Base.then(save_the_draft_of_the_inspection);

/// The app on that project, on the Projects home.
pub(super) fn open() -> Stack {
    Stack::open_app_with(EVERY_BUTTON, with_something_under_every_button)
}

fn split_convention() -> RuleConvention {
    let census = |id: &str, label: &str| -> OptionCensus {
        serde_json::from_value(json!({ "option_id": id, "label": label, "count": 2 }))
            .expect("an option of a split")
    };
    RuleConvention {
        repo: "acme/portal".into(),
        rule_id: SPLIT.into(),
        default_option_id: Some("par".into()),
        judged_option_id: Some("par".into()),
        observed_option_id: None,
        assessed_places: Some(4),
        places_recorded: false,
        options: vec![
            census("par", "Run in parallel"),
            census("seq", "Sequential"),
        ],
        standard: StandardState {
            proposal: Some(Proposal {
                option_id: "par".into(),
                basis: ProposalBasis::RuleDefault,
            }),
            ..StandardState::default()
        },
        finder_rows: Vec::new(),
        note_only: false,
        wrong_way_severity: None,
    }
}

/// `report` with a convention, a split rule, a rule not assessed and a rule with two options.
fn add_the_other_lists(report: &mut Value) {
    let row = |rule: &str, kind: &str, more: Value| {
        let mut row = json!({
            "repo": "acme/portal", "path": "", "line": 0, "rule_id": rule, "severity": "info",
            "snippet": "", "detail": "About the whole repository.", "status": "active",
            "kind": kind,
        });
        for (k, v) in more.as_object().expect("an object") {
            row[k] = v.clone();
        }
        row
    };
    let findings = report["findings"].as_array_mut().expect("findings");
    findings.push(row(
        "API-VERSION-1",
        "convention_observed",
        json!({ "convention_option_id": "uri", "convention_label": "URI versioning" }),
    ));
    findings.push(row(
        SPLIT,
        "no_convention",
        json!({ "observed_options": [
            { "option_id": "par", "label": "Run in parallel", "sites": 2 },
            { "option_id": "seq", "label": "Sequential", "sites": 2 },
        ]}),
    ));
    findings.push(row(
        "PERF-1",
        "not_assessed",
        json!({ "reason": "no_files_matched", "reason_detail": "No file matched." }),
    ));
    report["conventions"] = json!([split_convention()]);
    report["proposed_rules"] = json!([{
        "id": SPLIT, "title": "Parallel work", "kind": "review", "verification": "grounded",
        "scope": "repo-local", "enforcement_point": "content", "repos": ["acme/portal"],
        "placement": "", "finding_count": 0, "recommended": true,
        "options": [
            { "id": "par", "label": "Run in parallel", "directive": "d", "why": "" },
            { "id": "seq", "label": "Sequential", "directive": "d", "why": "" },
        ],
    }]);
    report["recommendations"] = json!({ SPLIT: {
        "rule_id": SPLIT, "repo": "", "recommended_option_id": "par", "recommendation_reasoning": "Half do.",
        "hallucinated": false, "operator_chosen": false, "evidence": null, "applicable": true,
    }});
}

/// Into the stored inspection (what the table, the gate and the export read), before the server
/// reads it.
fn with_something_under_every_button(data_dir: &Path) {
    let dir = data_dir.join("camerata/inspections");
    let file = std::fs::read_dir(&dir)
        .expect("the inspections folder")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "json"))
        .expect("the inspection file");
    let mut stored: Value =
        serde_json::from_str(&std::fs::read_to_string(&file).expect("readable")).expect("JSON");
    let latest = stored["entries"]
        .as_array_mut()
        .and_then(|e| e.last_mut())
        .expect("the latest inspection");
    add_the_other_lists(&mut latest["report"]);
    // The server moves a file it cannot read aside, and the test would run on no inspection.
    serde_json::from_value::<camerata_server::onboard::ScanReport>(latest["report"].clone())
        .expect("the server can read the report");
    std::fs::write(&file, stored.to_string()).expect("the inspection file is writable");
}

/// The same inspection in the project's draft, which is what the results screen opens.
fn save_the_draft_of_the_inspection(project: &SeededProject) {
    let report = latest_inspection(project);
    project.post(
        &project.draft_path(),
        &json!({ "scan": report, "audit": report }),
    );
}

/// From the Projects home (the first load or a reload) to the saved inspection's results.
pub(super) fn reach(stack: &Stack) {
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.click("[data-test='open-project']", "");
    stack.click("button", "Continue where you left off");
    stack.wait_text(support::REVIEW_SHOWS, "");
    every_row_read(stack);
}

/// Every row of the results is read. Before the first read begins there is a table and no progress
/// line either; the line says "0 of 0 rows shown" then.
pub(super) fn every_row_read(stack: &Stack) {
    stack.wait_for(
        "every row read",
        "T.count('.review-table') === 1 && T.count('.review-shown') === 1 \
         && !T.text('.review-shown').startsWith('0 of 0 ') \
         && T.count('[data-control=\"review-feed-progress\"]') === 0",
    );
}

/// The lists and tables a reviewer sees under the row of buttons, by what each is. The export
/// panel's own list of held work is the one other list of the page, and it is folded.
const LISTS: &str = "(() => { \
    const buttons = document.querySelector('.kind-switch'); \
    const roots = '.review-table, .kind-panel, .kind-panel-empty, .rule-options-view, \
.queue-split-table, .queue-region, .queue-hdr, .queue-row'; \
    const seen = e => e.getClientRects().length > 0 \
      && (buttons.compareDocumentPosition(e) & Node.DOCUMENT_POSITION_FOLLOWING) \
      && !e.closest('.audit-export-panel'); \
    const lists = [...document.querySelectorAll(roots)].filter(seen) \
      .filter(e => !e.parentElement.closest(roots)); \
    const loose = [...document.querySelectorAll('table')].filter(seen) \
      .filter(e => !e.closest(roots)); \
    return [...lists, ...loose].map(e => e.className || e.nodeName).join(' | '); })()";

/// There is one list on the page, and one button is on. A second one, under or beside it, fails.
fn one_list_only(stack: &Stack, after: &str) {
    let lists = stack.js_string(LISTS);
    assert!(
        !lists.is_empty() && !lists.contains(" | "),
        "after {after} the page has these lists: {lists:?}"
    );
    assert_eq!(
        stack.js("T.count('.kind-switch [aria-pressed=\"true\"]')"),
        1,
        "after {after}: one button is on"
    );
    for old in [
        ".review-lane-tabs",
        "[role='tablist'][aria-label='Review lanes']",
        ".queue-order-bar",
    ] {
        assert_eq!(
            stack.js(&format!("T.count({})", js_str(old))),
            0,
            "after {after}: {old} is back"
        );
    }
}

/// `(shown, over)` of "N of M rows shown".
fn rows_shown(stack: &Stack) -> (u64, u64) {
    let line = stack
        .text("[data-control=\"review-shown\"]")
        .replace(',', "");
    let mut numbers = line
        .split_whitespace()
        .filter_map(|word| word.parse::<u64>().ok());
    let (Some(shown), Some(over)) = (numbers.next(), numbers.next()) else {
        panic!("no two numbers in {line:?}");
    };
    (shown, over)
}

/// The rows of the list that is on.
fn rows_of_the_list(stack: &Stack, label: &str) -> u64 {
    match label {
        "Queue" => rows_shown(stack).1,
        "Rule options" => stack
            .js("T.count('.rule-options-view tbody tr')")
            .as_u64()
            .expect("a count"),
        _ => stack
            .js("T.count('.kind-panel .kind-panel-row')")
            .as_u64()
            .expect("a count"),
    }
}

#[test]
fn every_button_shows_its_own_list_alone_with_as_many_rows_as_it_says() {
    let stack = open();
    reach(&stack);
    assert_eq!(
        stack.view_labels(),
        [
            "Queue",
            "Conventions",
            "No convention",
            "Not assessed",
            "Rule options"
        ],
        "one repository has nothing to compare, so no Patterns across services"
    );
    stack.wait_for(
        "the page on Queue",
        "T.count('.kind-switch [data-kind=\"Queue\"][aria-pressed=\"true\"]') === 1",
    );
    one_list_only(&stack, "the page opened");
    for label in stack.view_labels() {
        stack.show_view(&label);
        if label == "Queue" {
            every_row_read(&stack);
        }
        one_list_only(&stack, &format!("a press on {label}"));
        let said = stack.view_count(&label);
        assert!(said > 0, "the seed has something under {label}");
        assert_eq!(said, rows_of_the_list(&stack, &label), "the {label} button");
    }

    // The filters that were lanes, and the settings, add no list either.
    stack.show_view("Queue");
    every_row_read(&stack);
    stack.click(support::ESCALATED_CHIP, "");
    stack.wait_for(
        "the escalation line",
        "T.count('[data-control=\"escalation-bar\"]') === 1",
    );
    one_list_only(&stack, "the Escalated filter");
    stack.click(support::ESCALATED_CHIP, "");
    stack.engine_check(true);
    stack.wait_for("the first card", "T.count('.engine-card') === 1");
    one_list_only(&stack, "the Engine Check filter");
    stack.engine_check(false);
    stack.open_review_settings();
    stack.wait_for("the settings", "T.count('#rs-rate') === 1");
    one_list_only(&stack, "the settings opened");
    stack.click("[data-control='review-settings-close']", "Close");
    stack.wait_for("the settings closed", "T.count('#rs-rate') === 0");
    stack.assert_no_model_calls();
}

#[test]
fn the_digits_press_the_buttons_and_s_opens_the_settings() {
    let stack = open();
    reach(&stack);
    let arm = |stack: &Stack| {
        stack.js("document.getElementById('camerata-tree-region').focus()");
        stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    };
    arm(&stack);
    stack.key("s");
    stack.wait_for("the settings", "T.count('#rs-rate') === 1");
    stack.key("Escape");
    stack.wait_for("the settings closed", "T.count('#rs-rate') === 0");
    arm(&stack);
    stack.key("3");
    stack.wait_for(
        "No convention",
        "T.count('.kind-switch [data-kind=\"No convention\"][aria-pressed=\"true\"]') === 1",
    );
    one_list_only(&stack, "the key 3");
    // The keyboard went along to the button, so the next key works with no click in between.
    stack.key("1");
    stack.wait_for(
        "the Queue",
        "T.count('.kind-switch [data-kind=\"Queue\"][aria-pressed=\"true\"]') === 1",
    );
    // And the table has it as soon as it is there: the arrows work with no click either.
    stack.wait_for(
        "the keyboard in the table",
        "document.activeElement && document.activeElement.id === 'camerata-tree-region'",
    );
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    let cursor = "document.querySelector('#camerata-tree-region .focused')?.id || ''";
    let before = stack.js_string(cursor);
    stack.key("ArrowDown");
    stack.wait_for(
        "the cursor on another line",
        &format!("({cursor}) !== '' && ({cursor}) !== {}", js_str(&before)),
    );
    stack.assert_no_model_calls();
}

/// After a click on a row the table's own element has the keyboard, and it kept every key that is
/// not a command of the table: the digits, `S` and the letter after `E` did nothing.
#[test]
fn the_keys_of_the_page_work_after_a_click_on_a_row() {
    let stack = open();
    reach(&stack);
    pick_order(&stack, "flat");
    wait_flat(&stack);
    stack.click(".site-row .col-loc", "");
    stack.wait_for("the row", "T.count('.site-row.focused') === 1");
    stack.key("e");
    stack.key("h");
    stack.wait_for("the headline's form", "T.count('#site-detail-form') === 1");
    stack.key("Escape");
    stack.wait_for("no form", "T.count('#site-detail-form') === 0");
    stack.click(".site-row.focused .col-loc", "");
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    stack.key("s");
    stack.wait_for("the settings", "T.count('#rs-rate') === 1");
    stack.key("Escape");
    stack.wait_for("the settings closed", "T.count('#rs-rate') === 0");
    stack.click(".site-row.focused .col-loc", "");
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    stack.key("5");
    stack.wait_for(
        "Rule options",
        "T.count('.kind-switch [data-kind=\"Rule options\"][aria-pressed=\"true\"]') === 1",
    );
    stack.assert_no_model_calls();
}

#[test]
fn another_button_and_back_keeps_the_search_the_filters_and_the_place() {
    let stack = open();
    // A short window: the page and the table are longer than it.
    stack.set_window(1280, 600);
    reach(&stack);
    stack.click("[data-tab='unresolved']", "");
    pick_order(&stack, "flat");
    wait_flat(&stack);
    stack.type_into(".review-search", "", SEARCH);
    stack.wait_for_reporting(
        "the search to narrow the flat list",
        &format!(
            "document.querySelector('.review-search').value === {} && T.count('.site-row') > 3",
            js_str(SEARCH)
        ),
        |s| s.text("[data-control=\"review-shown\"]"),
    );
    const TOPS: &str = "(() => { const out = []; \
        for (let e = document.getElementById('camerata-tree-region'); e; e = e.parentElement) \
          if (e.scrollHeight > e.clientHeight + 1 && /(auto|scroll)/.test(getComputedStyle(e).overflowY)) out.push(e); \
        out.push(document.scrollingElement); return out; })()";
    // The table has the keyboard, and its first rows are above the window: the buttons are out of
    // sight, so nothing but the page itself can bring the place back.
    stack.js("document.getElementById('camerata-tree-region').focus()");
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    stack.js(&format!(
        "(() => {{ const e = {TOPS}[0]; \
           const top = document.getElementById('camerata-tree-region').getBoundingClientRect().top; \
           e.scrollTop = Math.min(e.scrollTop + top + 150, e.scrollHeight - e.clientHeight); \
           return e.scrollTop; }})()"
    ));
    let top = format!("Math.round({TOPS}[0].scrollTop)");
    // What a person sees: the first row in the window, and how far down it is.
    const FIRST_ROW: &str = "(() => { \
        const row = [...document.querySelectorAll('.site-row')].map(e => e.closest('tr')) \
          .find(e => e.getBoundingClientRect().bottom > 0); \
        return row ? row.textContent + ' at ' + Math.round(row.getBoundingClientRect().top) : ''; })()";
    let before = (
        stack.js_string("document.querySelector('.review-search').value"),
        rows_shown(&stack),
        stack.js(&top).as_i64().expect("a number"),
        stack.js_string(FIRST_ROW),
    );
    assert!(!before.3.is_empty(), "a row is in the window");
    assert_eq!(before.0, SEARCH);
    assert!(before.1 .0 < before.1 .1, "it is narrowed: {:?}", before.1);
    assert!(before.2 > 0, "it is scrolled");
    // The page keeps the place it was told of last: give it time to be told.
    stack.wait_frames(30);

    // By the keys: `2` and `5` from where the keyboard is, and `1` back.
    for (key, label) in [("2", "Conventions"), ("5", "Rule options"), ("1", "Queue")] {
        stack.key(key);
        stack.wait_text(
            &format!(".kind-switch [data-kind='{label}'][aria-pressed='true']"),
            "",
        );
    }
    every_row_read(&stack);
    stack.wait_for_reporting(
        "the place in the table",
        &format!("Math.abs({top} - {}) <= 2", before.2),
        |s| format!("it is at {}, not {}", s.js(&top), before.2),
    );
    stack.wait_reads("the row in the window", FIRST_ROW, before.3.as_str());
    // And it stays there: nothing takes the place away a moment later.
    stack.wait_frames(60);
    assert_eq!(stack.js_string(FIRST_ROW), before.3);
    assert_eq!(
        stack.js_string("document.querySelector('.review-search').value"),
        before.0
    );
    assert_eq!(rows_shown(&stack), before.1);
    assert_eq!(
        stack.js("T.count('.review-tab.active[data-tab=\"unresolved\"]')"),
        1
    );
    stack.assert_no_model_calls();
}

/// found.md 46: with every group closed, one press on a group's Confirm and one reason used to
/// decide critical rows nobody had seen.
#[test]
fn a_group_button_shows_its_critical_and_high_rows_before_it_decides_anything() {
    let stack = open();
    reach(&stack);
    let records = || {
        stack.store("decisions")["decisions"]
            .as_array()
            .map_or(0, Vec::len)
    };
    let before = records();
    // The cursor on the group, with the group closed.
    let (category, rule, sub, _) = node_path_of(&stack, RULE, FILE, LINE);
    super::open_node(&stack, &category);
    super::open_node(&stack, &rule);
    stack.click(&format!(".tree-node[data-node=\"{}\"]", token(&sub)), "");
    stack.wait_for(
        "the group in the pane",
        "T.count('.node-actions .pane-dispose') > 0",
    );
    assert_eq!(stack.js("T.count('.site-row')"), 0, "no row is on screen");
    stack.click(".node-actions .pane-dispose", "Confirm");
    stack.wait_toast("Nothing is decided yet.");
    assert_eq!(stack.js("T.count('.batch-sentence')"), 0, "no prompt");
    stack.wait_for("the rows are on screen", "T.count('.site-row') > 0");
    assert_eq!(records(), before, "nothing was written");

    // They are read now: the second press asks for the reason and names each of them.
    stack.click(".node-actions .pane-dispose", "Confirm");
    stack.wait_for(
        "the prompt with the critical and high rows",
        "T.count('[data-control=\"batch-major\"] li') > 0",
    );
    stack.type_into(".queue-reason-input", "", "one fix for every one of them");
    stack.read_the_plan();
    stack.click(".queue-prompt-commit", "");
    stack.wait_on_state(
        "the group decision to be stored",
        || records() > before,
        || stack.store("decisions").to_string(),
    );
    stack.assert_no_model_calls();
}

/// The live decision on the row, as the server holds it.
fn decision_of(stack: &Stack) -> Option<String> {
    let (_, _, sub, _) = node_path_of(stack, RULE, FILE, LINE);
    let page = support::get_json(&format!("{}/review/sites?node={sub}&limit=500", stack.api));
    page["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|r| r["path"] == FILE && r["line"] == LINE)
        .and_then(|r| r["decision"]["state"].as_str())
        .map(ToString::to_string)
}

fn wait_decision(stack: &Stack, want: Option<&str>) {
    stack.wait_on_state(
        &format!("the row's decision to be {want:?}"),
        || decision_of(stack).as_deref() == want,
        || format!("{:?}", decision_of(stack)),
    );
}

fn to_the_row(stack: &Stack) {
    let (category, rule, sub, rows) = node_path_of(stack, RULE, FILE, LINE);
    open_subgroup(stack, &category, &rule, &sub, rows);
    stack.click(".site-row .col-loc", &format!("{FILE}:{LINE}"));
    stack.wait_text(".site-detail .site-detail-where", FILE);
}

/// The whole way of a decision, over a reload: tech debt for later, for now, and back to
/// Unresolved long after the undo bar has gone.
#[test]
fn a_decision_survives_a_reload_and_goes_back_to_unresolved_at_any_time() {
    let stack = open();
    reach(&stack);
    to_the_row(&stack);
    assert_eq!(decision_of(&stack), None);
    stack.click(".site-detail-actions .pane-dispose", "Tech debt");
    wait_decision(&stack, Some("tech_debt_later"));
    stack.click("[data-control='site-detail-debt-bucket']", "Resolve now");
    wait_decision(&stack, Some("tech_debt_now"));

    stack.close_undo_windows();
    stack.reload();
    reach(&stack);
    to_the_row(&stack);
    // Decided twice, so two records decide it: both are taken back, and both stay on file.
    stack.click(
        "[data-control='site-detail-unresolved']",
        "Move to Unresolved",
    );
    wait_decision(&stack, None);
    stack.wait_for(
        "the row's pane without the way back",
        "T.count('[data-control=\"site-detail-unresolved\"]') === 0",
    );
    one_list_only(&stack, "the row went back");
    stack.assert_no_model_calls();
}

/// A split rule blocks the export. Its button is where it is decided, and the export panel has a
/// door to it.
#[test]
fn a_split_rule_is_decided_from_its_button_and_the_gate_lets_it_go() {
    let stack = open();
    reach(&stack);
    let split = || {
        let gate = support::get_json(&format!("{}/review/export-gate", stack.api));
        gate["split_rules"].as_array().map_or(0, Vec::len)
    };
    assert_eq!(split(), 1, "the gate holds the split rule");
    stack.click(
        "[data-control='export-open-split-rules']",
        "Open No convention",
    );
    stack.wait_text(
        &format!(".kind-panel-row[data-rule='{SPLIT}']"),
        "No choice yet",
    );
    one_list_only(&stack, "the door to the split rules");
    stack.click(
        "[data-control='leave']",
        "No recommendation, leave it to the client",
    );
    stack.wait_on_state(
        "the gate to let the split rule go",
        || split() == 0,
        || "it is still held".to_string(),
    );
    stack.wait_text(
        &format!(".kind-panel-row[data-rule='{SPLIT}']"),
        "Left to the client",
    );
    stack.wait_for(
        "the door to go",
        "T.count('[data-control=\"export-open-split-rules\"]') === 0",
    );
    // And withdrawn: it is held again.
    stack.click("[data-control='withdraw']", "Withdraw");
    stack.wait_on_state(
        "the gate to hold it again",
        || split() == 1,
        || "it is not held".to_string(),
    );
    stack.assert_no_model_calls();
}

/// One number for one thing (tester, points 4 and 5).
#[test]
fn a_button_stays_under_the_pointer_and_the_lines_that_come_in_say_what_they_count() {
    // With a convention and two more rows that are under other buttons: nobody has to decide those.
    let stack = open();
    stack.set_window(1280, 900);
    reach(&stack);
    // One number for one thing: the strip counts the rows of the table.
    let number = |sel: &str| {
        let text = stack.js_string(&format!(
            "document.querySelector({}).textContent.replace(/[^0-9]/g, '')",
            js_str(sel)
        ));
        text.parse::<usize>()
            .unwrap_or_else(|_| panic!("{sel}: {text:?}"))
    };
    stack.wait_for(
        "the strip in the numbers of the table",
        "(() => { const n = (s) => Number((document.querySelector(s)?.textContent || '').replace(/[^0-9]/g, '')); \
           const strip = document.querySelector('.review-strip .progress-counts').textContent; \
           const [, open, all] = strip.match(/Undecided ([0-9,]+) of ([0-9,]+)/) || []; \
           const out = n('.strip-thrown-out'); \
           return Number(all) + out === n('[data-tab=\"all\"]') \
             && n('.scan-stat:nth-of-type(2) .scan-stat-n') === n('[data-tab=\"all\"]') \
             && Number(open) + out === n('[data-tab=\"unresolved\"]'); })()",
    );
    let everywhere = support::get_json(&format!("{}/review", stack.api));
    let everywhere = everywhere["counts"]["total"].as_u64().expect("a total") as usize;
    assert!(
        number("[data-tab='all']") < everywhere,
        "the conventions are not among them"
    );

    let top = format!(
        "document.querySelector({}).getBoundingClientRect().top",
        js_str(ESCALATED_CHIP)
    );
    // The line across the top of the window comes with an answer of its own, and what is under it
    // moves down once. There is one as long as the server knows a pack to name.
    let packs =
        &support::get_json(&format!("{}/api/updates/check", stack.server))["corpus_freshness"];
    let named = |key: &str| packs[key].as_array().is_some_and(|p| !p.is_empty());
    if named("overdue") || named("due_soon") || packs["never_confirmed_count"] != 0 {
        stack.wait_for(
            "the line across the top",
            "T.count('.corpus-freshness-note, .corpus-freshness-alert') === 1",
        );
    }
    // In the middle of the window first, so that the press itself moves nothing.
    stack.js(&format!(
        "T.bring(document.querySelector({}))",
        js_str(ESCALATED_CHIP)
    ));
    stack.wait_frames(20);
    let px = || stack.js(&top).as_f64().expect("px");
    let before = px();
    stack.click(ESCALATED_CHIP, "");
    stack.wait_for(
        "the lines about the escalated rows",
        "T.has('[data-control=\"escalation-bar\"]', 'places escalated')",
    );
    stack.wait_frames(20);
    let after = px();
    assert!(
        (after - before).abs() <= 2.0,
        "the button went from {before} to {after}"
    );
    assert!(
        stack
            .text("[data-control='escalation-bar']")
            .contains("The buttons count rows"),
        "and why the numbers are not the same"
    );
    stack.assert_no_model_calls();
}

/// The tester's point 39: the page opened at the model settings, seven pages above the table.
#[test]
fn continue_opens_a_finished_inspection_at_the_table() {
    let stack = open();
    stack.set_window(1280, 800);
    reach(&stack);
    stack.wait_for(
        "the table's buttons at the top of the window, and the keys at the table",
        "(() => { const at = document.getElementById('camerata-tree-region') \
           .getBoundingClientRect(); return at.top >= -5 && at.top < 200; })() \
         && T.has('.pane-keys.armed', '')",
    );
    // It stays there: what is above the table has been read by now.
    stack.wait_frames(240);
    let top = stack
        .js("document.getElementById('camerata-tree-region').getBoundingClientRect().top")
        .as_f64()
        .expect("px");
    assert!((-5.0..200.0).contains(&top), "the table is at {top}");
    stack.assert_no_model_calls();
}
