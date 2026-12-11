//! #877 on the whole app: Run limits in a project export follow one rule for every row. Set a
//! value away from its default on every Run limits row, export the project, import the file with
//! the real **Import project (JSON)** button, read the summary toast, then open Settings, This
//! project, Limits on the imported project: every travelling row shows the exported value and
//! every staying row (the budgets and the scheduled inspection spend limit) is blank, its default.
//! The server is the one in this process; no model is called.
//!
//! The imported copy gets its own name, so it is a new project beside the seeded one rather than
//! an overwrite of it: a new project is what an import on a fresh data folder makes.

use serde_json::{json, Value};

use super::full_app::INSPECTION;
use super::support::{get_json, js_str, post_json, Screen, Seed, Stack};

/// Settings, as this story reads it: the Limits section has drawn its rows.
const LIMITS_ON_SETTINGS: Screen = Screen {
    tab: "Settings",
    shows: (".limits-section", "Agents at once"),
    boot_reads: &["/api/credentials", "/limits"],
};

/// The money rows: they stay on each machine.
const STAYING: [&str; 3] = [
    "engagement_budget_dollars",
    "per_unit_budget_dollars",
    "scheduled_inspection_spend_dollars",
];

/// A value away from the row's default and inside its bounds.
fn non_default(row: &Value) -> u64 {
    let max = row["max"].as_u64().expect("a max");
    match row["default"].as_u64() {
        Some(d) if d < max => d + 1,
        Some(d) => d - 1,
        None => 11,
    }
}

fn field(stack: &Stack, key: &str) -> String {
    stack.js_string(&format!(
        "document.querySelector({}).value",
        js_str(&format!("[data-control='limit-input-{key}']"))
    ))
}

#[test]
fn every_travelling_limit_comes_in_with_the_import_and_every_budget_stays_behind() {
    let stack = Stack::open_app(Seed::Base);
    stack.wait_text(".pg-card-name", "Acme Portal");

    // Every Run limits row away from its default, saved on the seeded project.
    let view = get_json(&format!("{}/limits", stack.api));
    let rows = view["rows"].as_array().expect("rows").clone();
    let mut run = serde_json::Map::new();
    for row in &rows {
        run.insert(
            row["key"].as_str().expect("a key").to_string(),
            json!(non_default(row)),
        );
    }
    let save = json!({ "run": run, "automatic_effort": true });
    let (status, body) = post_json(&format!("{}/limits", stack.api), &save);
    assert_eq!(status, 200, "{body}");

    // The export, as the Export button writes it, under a new name.
    let mut doc = get_json(&format!("{}/export", stack.api));
    for key in STAYING {
        assert!(
            doc["limits"]["run"].get(key).is_none(),
            "{key} is not exported: {doc}"
        );
    }
    doc["name"] = json!("Acme Portal moved");
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join("camerata-project-acme-portal.json");
    std::fs::write(&file, doc.to_string()).expect("the export file");

    // Import it with the real button; the file picker answers with the export.
    stack.script_platform(&json!({ "files": [file] }));
    stack.click("[data-test='import-project']", "Import project (JSON)");
    stack.wait_text(".toast-msg", "Limits brought in: Agents at once 4 runs");
    let page = stack.page_text();
    assert!(page.contains("Loop guard 2 passes"), "{page}");
    assert!(
        !page.contains("Per-unit budget 11"),
        "no budget is brought in: {page}"
    );
    assert!(
        !page.contains("Not imported"),
        "the export carried no budget to leave out: {page}"
    );

    // The imported project is open; its Limits show what travelled.
    stack.wait_for_screen(&INSPECTION);
    stack.open_screen(&LIMITS_ON_SETTINGS);
    stack.click(".limits-view-btn", "Run limits");
    for row in &rows {
        let key = row["key"].as_str().expect("a key");
        let shown = field(&stack, key);
        if STAYING.contains(&key) {
            assert_eq!(shown, "", "{key} stays behind: blank, its default");
        } else {
            assert_eq!(
                shown,
                non_default(row).to_string(),
                "{key} came in with the import"
            );
        }
    }
    stack.assert_no_model_calls();
}
