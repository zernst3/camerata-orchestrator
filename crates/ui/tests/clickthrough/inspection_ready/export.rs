//! #1193, step A9 (in part): the cost the operator reads, and the export package.
//!
//! * The operator runs an inspection under a spend limit and reads the cost in three places (the
//!   nav meter, the results' Actual cost and the cost panel's Spent): they are the same dollars.
//! * The operator presses **Export product** and checks where the package was saved and what is
//!   in it.
//!
//! The rows are found from what the inspection produced (the gate lists them), never from fixture
//! ids typed here. Clearing the gate by hand, in the tree, is the next file's click-through.

use std::io::Read;

use crate::full_app::INSPECTION;
use crate::support::{get_json, js_str, Seed, Stack};
use crate::{finish_export, start_export, workbook_text, zip_names};

/// The clean seed, ready for an inspection started by a click.
const CLEAN_INSPECT: Seed = Seed::Clean.then(crate::support::ready_to_inspect);

/// The spend limit the run is approved to, in dollars.
const LIMIT: &str = "50";

/// The first dollar figure in `text` (`$0.17` gives `0.17`), as the screen wrote it.
fn first_dollars(text: &str) -> String {
    let start = text
        .find('$')
        .unwrap_or_else(|| panic!("no dollar figure in: {text}"));
    text[start + 1..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect()
}

/// The calls the nav meter shows (its last number).
fn meter_calls(stack: &Stack) -> String {
    stack.js_string(
        "[...document.querySelectorAll('.usage-meter .usage-num')].map(e => e.textContent.trim()).pop() || ''",
    )
}

#[test]
fn the_cost_reads_the_same_in_the_nav_meter_actual_cost_and_spent() {
    let stack = Stack::open_app(CLEAN_INSPECT);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.watch_toasts();
    stack.propose_rules();
    stack.press_inspect();
    stack.inspect_with_limit(LIMIT);
    stack.start_and_finish();

    // The cost, three ways. The nav meter polls, so it is waited until it has heard of every call
    // the server counted; then the three figures are the same dollars.
    let calls = get_json(&format!("{}/api/usage", stack.server))["calls"]
        .as_u64()
        .expect("the usage meter counts calls")
        .to_string();
    stack.wait_for(
        "the nav meter to have heard of every call",
        &format!(
            "[...document.querySelectorAll('.usage-meter .usage-num')].map(e => e.textContent.trim()).pop() === {}",
            js_str(&calls)
        ),
    );
    assert_eq!(meter_calls(&stack), calls);
    stack.wait_for(
        "the cost panel's Spent",
        "T.has('.cost-panel', 'Spent $') && T.has('.cost-panel', 'approved')",
    );
    let nav = first_dollars(&stack.text(".usage-meter"));
    let actual = first_dollars(&stack.text(".audit-cost"));
    let spent = first_dollars(&stack.text(".cost-panel"));
    assert!(actual != "0.00", "the run cost something: {actual}");
    assert_eq!(nav, actual, "the nav meter and Actual cost agree");
    assert_eq!(spent, actual, "Spent and Actual cost agree");
    assert!(
        stack
            .text(".cost-panel")
            .contains(&format!("of ${LIMIT}.00 approved")),
        "the cost panel names the approved limit: {}",
        stack.text(".cost-panel")
    );

    // The gate holds the rows the run could not clear alone; the screen says how many.
    let held = stack.gate_held();
    assert!(
        !held.is_empty(),
        "the run leaves rows for the operator to decide"
    );
    assert!(
        stack
            .text(".export-blocked")
            .contains(&format!("{} held rows need a decision", held.len())),
        "the screen says {} rows are held: {}",
        held.len(),
        stack.text(".export-blocked")
    );

    stack.assert_no_model_calls();
}

/// Run the inspection on the clean seed under the spend limit, then settle every row the gate
/// holds with a decision posted to the server, as the setup of an export check: how the operator
/// rules on those rows in the tree is the next file's click-through.
fn run_and_clear_the_gate(stack: &Stack) {
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.press_inspect();
    stack.inspect_with_limit(LIMIT);
    stack.start_and_finish();
    for row in stack.gate_held() {
        let (status, body) = crate::support::post_json(
            &format!("{}/api/projects/{}/decisions", stack.server, stack.project),
            &serde_json::json!({
                "scope": "site",
                "key": row["key"],
                "state": "confirmed",
                "reason": "the credential literal is a real one and is rotated",
            }),
        );
        assert_eq!(status, 200, "the decision was refused: {body}");
    }
    assert!(stack.gate_held().is_empty(), "the gate is clear");
}

#[test]
fn the_export_package_is_saved_where_the_operator_chose_and_holds_the_findings() {
    let stack = Stack::open_app(CLEAN_INSPECT);
    run_and_clear_the_gate(&stack);
    // The results screen read the gate when it opened: the operator comes back to it, as they
    // would after deciding the rows elsewhere, and the clear gate shows the button.
    stack.reload();
    let before = stack.mark();
    stack.click("[data-test='open-project']", "");
    stack.click("button", "Continue where you left off");
    // The button is drawn before the gate has been read, so the page is let to settle on that
    // read (and the decisions it needs) before Export is pressed.
    stack.settle(before, &["/review/export-gate"]);
    stack.watch_toasts();
    stack.wait_for(
        "the Export button",
        "T.count('.export-clear .btn-run') === 1 && T.count('.export-blocked') === 0",
    );

    // Export: the save dialog is asked for a zip, the app saves to the path the operator chose,
    // and the toast says so.
    let export = start_export(&stack);
    let zip_bytes = finish_export(&stack, export);
    stack.wait_for_toast("Product export saved.");
    let calls = stack.platform_calls();
    let save = calls
        .iter()
        .rev()
        .find(|c| c["call"] == "save_file")
        .expect("a save");
    assert!(
        save["default_name"]
            .as_str()
            .unwrap_or("")
            .ends_with(".zip"),
        "the dialog offers a zip name: {save}"
    );
    assert_eq!(save["bytes"], zip_bytes.len(), "{save}");

    // The package holds the workbook and the data, and the workbook has the findings.
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&zip_bytes)).expect("a zip");
    let names = zip_names(&archive);
    assert!(
        names.iter().any(|n| n.ends_with(".xlsx")),
        "the package holds a workbook: {names:?}"
    );
    let json_name = names
        .iter()
        .find(|n| n.ends_with(".json") && !n.contains("manifest"))
        .unwrap_or_else(|| panic!("no data file in the package: {names:?}"))
        .clone();
    let mut data = String::new();
    archive
        .by_name(&json_name)
        .unwrap()
        .read_to_string(&mut data)
        .unwrap();
    let sheets = workbook_text(&zip_bytes);
    for path in ["src/config/storage.rs", "src/orders/repo.rs"] {
        assert!(sheets.contains(path), "the workbook lists {path}");
        assert!(data.contains(path), "the data file lists {path}");
    }

    stack.assert_no_model_calls();
}
