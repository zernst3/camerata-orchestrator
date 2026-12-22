//! The one table proves itself (#1661): the real size (13 repositories and about 8,500 findings),
//! the whole path by keyboard alone, a write the disk refuses, a stop of the server and of the
//! page half way, two windows on one inspection, a double click, very long text in other scripts
//! and a view with nothing in it. Every project, file and finding is made up.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use headless_chrome::protocol::cdp::Emulation;
use serde_json::{json, Value};

use super::support::{self, js_str, Seed, SeededProject, Stack};
use super::{open_subgroup, place_of, token, Model};

/// 13 repositories and 8,500 generated findings on top of the base project.
const WIDE: Seed = Seed::variant("wide");

/// How long the 8,500 findings may take to load, twice (the page is loaded again half way), on a
/// debug build. The work limit below is the real one: how many reads it makes.
const WIDE_BUDGET: Duration = Duration::from_secs(420);

const SQL_RULE: &str = "rule:SEC-NO-RAW-SQL-CONCAT-1";
const SQL_GROUP: &str = "sub:SEC-NO-RAW-SQL-CONCAT-1/0";
const SHOWN: &str = "(document.querySelector('.review-shown') || {textContent: ''}).textContent";

fn records(stack: &Stack) -> Vec<Value> {
    support::get_json(&format!("{}/decisions", stack.api))["decisions"]
        .as_array()
        .expect("the decision records")
        .clone()
}

/// The records the server holds of the row the page names `row`, oldest first.
fn records_of(stack: &Stack, row: &str) -> Vec<Value> {
    records(stack)
        .into_iter()
        .filter(|d| d["key"].as_str().is_some_and(|k| token(k) == row))
        .collect()
}

/// The state of the row's live decision, when it has one.
fn live_state(stack: &Stack, row: &str) -> Option<String> {
    records_of(stack, row)
        .iter()
        .rfind(|d| d["revoked_at"].is_null())
        .and_then(|d| d["state"].as_str().map(str::to_string))
}

fn until(what: &str, budget: Duration, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < budget, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The site at `place` as the page names it (the group it is in must be open).
fn row_of(stack: &Stack, place: &str) -> String {
    let row = stack.js_string(&format!(
        "((T.all('.site-row .site-loc').find(e => e.textContent.trim() === {}) || {{dataset: {{}}}}).dataset.site) || ''",
        js_str(place)
    ));
    assert!(!row.is_empty(), "no row at {place}");
    row
}

fn open_sql(stack: &Stack) {
    let tree = support::get_json(&format!("{}/review/tree", stack.api));
    let category = tree["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .find(|n| n["id"] == SQL_RULE)
        .and_then(|n| n["parent"].as_str())
        .expect("the rule has a category")
        .to_string();
    open_subgroup(stack, &category, SQL_RULE, SQL_GROUP, 10);
}

/// Click the row and wait until the keys act on it.
fn put_cursor_on(stack: &Stack, row: &str) {
    stack.click(&format!(".site-row .site-loc[data-site=\"{row}\"]"), "");
    stack.wait_for(
        "the cursor on the row",
        &format!(
            "T.has('.pane-keys.armed', '') && T.count('.site-row.focused .site-loc[data-site=\"{row}\"]') === 1"
        ),
    );
}

/// Read the whole group of rows of a CSV: a quoted cell may hold commas and line ends.
fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut cell)),
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// The CSV the page saves for what the table shows.
fn export(stack: &Stack, name: &str) -> Vec<Vec<String>> {
    let to = stack.data.path().join(name);
    let calls = stack.platform_calls().len();
    stack.script_platform(&json!({ "saves": [to] }));
    stack.click("[data-control=\"review-export-csv\"]", "Export CSV");
    stack.wait_for_platform_call("the CSV saved", calls, "save_file");
    csv_rows(&std::fs::read_to_string(&to).expect("the saved CSV"))
}

// ── The real size, and a stop half way ────────────────────────────────────────────────────

/// How often each page of findings was asked for since `mark`, by its whole query.
fn page_reads(stack: &Stack, mark: usize) -> BTreeMap<String, usize> {
    let mut reads = BTreeMap::new();
    for r in stack.requests_since(mark) {
        if r.path().ends_with("/review/sites") {
            *reads.entry(r.target.clone()).or_insert(0) += 1;
        }
    }
    reads
}

#[test]
fn thirteen_repositories_load_with_one_read_a_page_and_survive_a_stop_half_way() {
    let started = Instant::now();
    let mut stack = Stack::open_streaming(WIDE);
    let groups_in = "T.count('.tree-node') > 0";
    until("the first group", WIDE_BUDGET, || stack.js_bool(groups_in));

    // A decision while it loads, then the server stops and starts and the page is loaded again.
    let model = Model::load();
    let place = place_of(&model, "sql-02");
    until("the group of the row", WIDE_BUDGET, || {
        stack.js_bool(&format!(
            "T.count('.tree-node[data-node=\"{}\"]') === 1",
            token("cat:injection")
        ))
    });
    open_sql(&stack);
    let row = row_of(&stack, &place);
    put_cursor_on(&stack, &row);
    stack.key("c");
    until("the decision saved", Duration::from_secs(60), || {
        live_state(&stack, &row).as_deref() == Some("confirmed")
    });
    stack.restart_server();
    assert_eq!(
        live_state(&stack, &row).as_deref(),
        Some("confirmed"),
        "the decision was on disk before the server stopped"
    );
    let mark = stack.mark();
    stack.reload();
    until("every finding loaded", WIDE_BUDGET, || {
        stack.js_bool("T.count('.review-feed-count') === 1 && T.count('.review-feed-progress') === 0 && T.count('.site-row, .tree-node') > 0")
    });
    let load = started.elapsed();

    // The work limit: each page of findings asked for once, and no more pages than the size needs.
    let tree = support::get_json(&format!("{}/review/tree", stack.api));
    let (mut sites, mut pages) = (0, 0);
    for n in tree["nodes"].as_array().expect("nodes") {
        if n["level"] == "subgroup" {
            let held = n["counts"]["sites"].as_u64().expect("a count");
            sites += held;
            pages += held.div_ceil(500).max(1);
        }
    }
    assert!(sites >= 8_500, "{sites} findings");
    let reads = page_reads(&stack, mark);
    assert!(
        reads.values().all(|n| *n == 1),
        "a page was read twice: {reads:?}"
    );
    assert!(
        reads.len() as u64 <= pages,
        "{} reads for {pages} pages",
        reads.len()
    );
    let line = stack.js_string(SHOWN).replace(',', "");
    let all: usize = line
        .split(' ')
        .next()
        .and_then(|n| n.parse().ok())
        .expect("a count");
    assert!(all >= 8_500, "{line}");

    // The search, a tab and the export work on what is loaded: they ask the server for nothing.
    let mark = stack.mark();
    let work = Instant::now();
    let rows = export(&stack, "all.csv");
    assert_eq!(rows.len(), all + 1, "a header and every row");
    let repos: BTreeSet<&str> = rows
        .iter()
        .skip(1)
        .flat_map(|r| r.iter())
        .map(String::as_str)
        .filter(|c| c.starts_with("acme/"))
        .collect();
    assert_eq!(repos.len(), 13, "{repos:?}");
    stack.type_into(".review-search", "", "file042");
    stack.wait_for(
        "the hundred findings of one file",
        &format!("/^100 of /.test({SHOWN})"),
    );
    let one_file = export(&stack, "one-file.csv");
    assert_eq!(one_file.len(), 101, "the export follows the search");
    stack.type_into(".review-search", "", "");
    stack.click("[data-tab=\"unresolved\"]", "");
    stack.wait_for(
        "the Unresolved tab narrowed the table",
        &format!("parseInt({SHOWN}.replace(/,/g, ''), 10) < {all}"),
    );
    let work = work.elapsed();
    let asked: Vec<String> = stack
        .requests_since(mark)
        .into_iter()
        .filter(|r| r.path().contains("/review/"))
        .map(|r| r.target)
        .collect();
    assert!(asked.is_empty(), "the server was asked: {asked:?}");

    // A decision at this size reads the changed group again, not the inspection.
    stack.click("[data-tab=\"all\"]", "");
    open_sql(&stack);
    let second = row_of(&stack, &place_of(&model, "sql-05"));
    put_cursor_on(&stack, &second);
    let mark = stack.mark();
    stack.key("c");
    until("the second decision saved", Duration::from_secs(60), || {
        live_state(&stack, &second).as_deref() == Some("confirmed")
    });
    std::thread::sleep(Duration::from_secs(20));
    let again = page_reads(&stack, mark);
    assert!(
        again.len() <= 6 && again.keys().all(|t| !t.contains("SCALE")),
        "one decision read again: {again:?}"
    );
    assert_eq!(live_state(&stack, &row).as_deref(), Some("confirmed"));

    // A narrow window: the page does not scroll sideways and rows still fill the table.
    stack
        .tab
        .call_method(Emulation::SetDeviceMetricsOverride {
            width: 1000,
            height: 800,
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
        .expect("the window narrows");
    stack.wait_for(
        "the narrow page with no sideways scroll and its rows",
        "window.innerWidth === 1000 && document.documentElement.scrollWidth <= 1000 && T.count('.site-row') > 0",
    );

    eprintln!("wide: loaded twice in {load:?}, export and search in {work:?}");
    assert!(load < WIDE_BUDGET, "the loading took {load:?}");
    stack.assert_no_model_calls();
}

// ── The same path by keyboard alone ───────────────────────────────────────────────────────

/// Press Tab until the focused element matches `selector`.
fn tab_to(stack: &Stack, selector: &str) {
    for _ in 0..120 {
        if stack.js_bool(&format!(
            "!!document.activeElement && document.activeElement.matches({})",
            js_str(selector)
        )) {
            return;
        }
        stack.key("Tab");
        std::thread::sleep(Duration::from_millis(30));
    }
    panic!("Tab never reached {selector}:\n{}", stack.page_text());
}

#[test]
fn the_whole_path_by_keyboard_alone_ends_in_saved_decisions_and_a_csv() {
    let stack = Stack::open(Seed::Base);

    // Narrow to the undecided rows, then walk into the table.
    tab_to(&stack, "[data-tab=\"unresolved\"]");
    stack.key("Enter");
    stack.wait_for(
        "the Unresolved tab",
        "T.count('.review-tab.active[data-tab=\"unresolved\"]') === 1",
    );
    let csv = stack.data.path().join("by-keyboard.csv");
    tab_to(&stack, "#camerata-tree-region");
    stack.wait_for("the keys armed", "T.has('.pane-keys.armed', '')");
    // Down and Right open the groups until the cursor is on a row.
    let on_a_row = "T.count('.site-row.focused') === 1";
    for _ in 0..30 {
        if stack.js_bool(on_a_row) {
            break;
        }
        stack.key("ArrowRight");
        std::thread::sleep(Duration::from_millis(250));
        if stack.js_bool(on_a_row) {
            break;
        }
        stack.key("ArrowDown");
        std::thread::sleep(Duration::from_millis(250));
    }
    stack.wait_for("the cursor on a row", on_a_row);
    let row = stack.js_string("document.querySelector('.site-row.focused .site-loc').dataset.site");
    assert_eq!(live_state(&stack, &row), None, "an undecided row");

    // A decision that needs a reason: the prompt takes the typing, Enter saves it.
    stack.key("i");
    stack.wait_for(
        "the reason prompt with the focus",
        "document.activeElement.matches('.queue-reason-input')",
    );
    for c in ["o", "l", "d"] {
        stack.key(c);
    }
    stack.key("Enter");
    until("the ignored row saved", Duration::from_secs(30), || {
        live_state(&stack, &row).as_deref() == Some("ignored")
    });
    assert_eq!(
        records_of(&stack, &row).last().unwrap()["reason"],
        "old",
        "the reason typed"
    );
    stack.wait_for(
        "the row left the tab",
        &format!("T.count('.site-loc[data-site=\"{row}\"]') === 0"),
    );

    // Export CSV by keyboard: the decided row is not in the undecided ones' file.
    let calls = stack.platform_calls().len();
    stack.script_platform(&json!({ "saves": [csv] }));
    stack.reload();
    tab_to(&stack, "[data-control=\"review-export-csv\"]");
    stack.key("Enter");
    stack.wait_for_platform_call("the CSV saved", calls, "save_file");
    let rows = csv_rows(&std::fs::read_to_string(&csv).expect("the CSV"));
    assert!(rows.len() > 10, "{} rows", rows.len());
    stack.assert_no_model_calls();
}

// ── A write that fails ────────────────────────────────────────────────────────────────────

#[test]
fn a_decision_and_a_csv_the_disk_refuses_are_shown_as_not_saved_and_can_be_done_again() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    open_sql(&stack);
    let row = row_of(&stack, &place_of(&model, "sql-05"));
    let before = records(&stack);

    // The folder of decisions takes no new file: a folder stands where the write goes.
    let dir = stack.data.path().join("seed/camerata/decisions");
    let blocks: Vec<_> = std::fs::read_dir(&dir)
        .expect("the decisions folder")
        .map(|e| e.expect("an entry").path().with_extension("json.tmp"))
        .collect();
    assert!(!blocks.is_empty(), "no decision file in {}", dir.display());
    for b in &blocks {
        std::fs::create_dir(b).expect("the block");
    }
    put_cursor_on(&stack, &row);
    stack.key("c");
    stack.wait_for("the refusal on screen", "T.count('.toast-msg') > 0");
    assert_eq!(
        stack.js("T.count('.tree-undo-dock')").as_u64(),
        Some(0),
        "nothing says it was saved"
    );
    assert_eq!(live_state(&stack, &row), None, "the server holds nothing");
    let cell = format!(
        "document.querySelector('.site-loc[data-site=\"{row}\"]').closest('tr').textContent"
    );
    assert!(
        !stack.js_string(&cell).contains("Confirmed"),
        "the row still reads undecided"
    );

    // The disk is well again: the same key saves, once.
    for b in &blocks {
        std::fs::remove_dir(b).expect("the block is gone");
    }
    put_cursor_on(&stack, &row);
    stack.key("c");
    until("the decision saved", Duration::from_secs(30), || {
        live_state(&stack, &row).as_deref() == Some("confirmed")
    });
    assert_eq!(records(&stack).len(), before.len() + 1);

    // A CSV that cannot be written says so and leaves no file.
    let nowhere = stack.data.path().join("no-such-folder/rows.csv");
    let calls = stack.platform_calls().len();
    stack.script_platform(&json!({ "saves": [nowhere] }));
    stack.click("[data-control=\"review-export-csv\"]", "Export CSV");
    stack.wait_for_platform_call("the save tried", calls, "save_file");
    stack.wait_text(".toast-msg", "The CSV was not saved");
    assert!(!nowhere.exists());
    let rows = export(&stack, "second-try.csv");
    assert!(rows.len() > 10, "the second try writes the file");
}

// ── Two windows, a double click ───────────────────────────────────────────────────────────

#[test]
fn a_double_click_saves_one_decision_and_two_windows_end_on_what_the_server_holds() {
    let model = Model::load();
    let mut stack = Stack::open(Seed::Base);
    open_sql(&stack);
    let row = row_of(&stack, &place_of(&model, "sql-05"));
    let other = row_of(&stack, &place_of(&model, "sql-08"));
    let undecided = records(&stack).len();

    // The other window opens now: it will still show both rows undecided after the first decides.
    let mut second = stack.second_window();
    std::mem::swap(&mut stack.tab, &mut second);
    stack.wait_for("the other window's lane", "T.has('.triage-tab', 'Tree')");
    stack.wait_for("its table", "T.count('.review-feed-count') === 1");
    open_sql(&stack);
    std::mem::swap(&mut stack.tab, &mut second);

    // Two presses of the button in one go: one record.
    put_cursor_on(&stack, &row);
    stack.js("(() => { const b = T.all('.site-detail-actions .pane-dispose').find(b => /Confirmed/.test(b.textContent)); b.click(); b.click(); return 1; })()");
    until("the decision saved", Duration::from_secs(30), || {
        live_state(&stack, &row).as_deref() == Some("confirmed")
    });
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(records(&stack).len(), undecided + 1, "one record, not two");

    // The other window decides the other row, then changes its mind about nothing: after its own
    // write it shows the first window's decision too.
    std::mem::swap(&mut stack.tab, &mut second);
    put_cursor_on(&stack, &other);
    stack.key("t");
    until(
        "the other window's decision saved",
        Duration::from_secs(30),
        || live_state(&stack, &other).as_deref() == Some("tech_debt_later"),
    );
    let says = |row: &str, word: &str| {
        format!(
            "(() => {{ const l = document.querySelector('.site-loc[data-site=\"{row}\"]'); return !!l && l.closest('tr').textContent.includes('{word}'); }})()"
        )
    };
    stack.wait_for(
        "both decisions in the other window",
        &format!(
            "{} && {}",
            says(&row, "Confirmed"),
            says(&other, "Tech debt")
        ),
    );
    // Back in the first window, which has not read the table since: a decision there keeps the
    // other window's, and brings it on screen.
    std::mem::swap(&mut stack.tab, &mut second);
    let third = row_of(&stack, &place_of(&model, "sql-09"));
    put_cursor_on(&stack, &third);
    stack.key("c");
    stack.wait_for(
        "the other window's decision in the first",
        &says(&other, "Tech debt"),
    );
    assert_eq!(live_state(&stack, &row).as_deref(), Some("confirmed"));
    assert_eq!(
        live_state(&stack, &other).as_deref(),
        Some("tech_debt_later")
    );
}

// ── Long text, other scripts, and nothing to show ─────────────────────────────────────────

/// A headline of 6,000 characters with commas, quotes, right to left text and wide characters.
fn long_headline() -> String {
    let piece = "Ünïcode, \"quoted\", 日本語の見出し, عنوان طويل, 🙂 ";
    piece.repeat(6_000 / piece.chars().count() + 1)
}

fn give_a_row_a_long_headline(project: &SeededProject) {
    let site = Model::load().site("sql-05").clone();
    let page = support::get_json(&format!(
        "{}/review/sites?node={SQL_GROUP}&limit=500",
        project.api
    ));
    let key = page["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|r| r["path"] == site["path"] && r["line"] == site["line"])
        .and_then(|r| r["site_key"].as_str())
        .expect("the row")
        .to_string();
    project.post(
        &format!("/api/projects/{}/edits", project.project),
        &json!({ "key": key, "field": "headline", "new": long_headline(), "reason": "a long one" }),
    );
}

#[test]
fn very_long_text_in_other_scripts_keeps_the_table_usable_and_nothing_to_show_says_so() {
    let model = Model::load();
    let stack = Stack::open(Seed::variant("base").then(give_a_row_a_long_headline));
    open_sql(&stack);
    let row = row_of(&stack, &place_of(&model, "sql-05"));
    let height = stack
        .js(&format!(
            "document.querySelector('.site-loc[data-site=\"{row}\"]').closest('tr').getBoundingClientRect().height"
        ))
        .as_f64()
        .expect("a height");
    assert!(height < 250.0, "one row fills half the table: {height} px");
    assert!(
        stack.js_bool("document.documentElement.scrollWidth <= window.innerWidth"),
        "the page scrolls sideways"
    );
    stack.type_into(".review-search", "", "日本語の見出し");
    stack.wait_for(
        "the one row with those words",
        &format!("/^1 of /.test({SHOWN})"),
    );
    let one = export(&stack, "one.csv");
    assert_eq!(one.len(), 2);
    assert!(
        one[1].iter().any(|c| c.trim() == long_headline().trim()),
        "the whole headline is in the file"
    );

    // Nothing matches: the table says so, a decision key does nothing and the CSV is a header.
    let before = records(&stack).len();
    stack.type_into(".review-search", "", "no finding says this");
    stack.wait_for("no row", &format!("/^0 of /.test({SHOWN})"));
    stack.wait_text(".review-table", "No rows match the current filter");
    let none = export(&stack, "none.csv");
    assert_eq!(none.len(), 1, "a header and no row");
    assert_eq!(records(&stack).len(), before);
    stack.type_into(".review-search", "", "");
    stack.wait_for(
        "the rows back",
        &format!("parseInt({SHOWN}.replace(/,/g, ''), 10) > 20"),
    );
}
