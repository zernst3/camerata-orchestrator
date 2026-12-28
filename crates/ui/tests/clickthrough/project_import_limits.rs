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

fn wait_field(stack: &Stack, what: &str, key: &str, value: &str) {
    stack.wait_reads(
        what,
        &format!(
            "document.querySelector({}).value",
            js_str(&format!("[data-control='limit-input-{key}']"))
        ),
        value,
    );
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
    stack.wait_toast("Limits brought in: Agents at once 4 runs");
    // What the toast said, from the page's record of it: the toast itself leaves after a few
    // seconds (#775). The page's own text is checked too for what must not be there.
    let said = stack.toasts().join("\n");
    let page = stack.page_text();
    assert!(said.contains("Loop guard 2 passes"), "{said}");
    for shown in [&said, &page] {
        assert!(
            !shown.contains("Per-unit budget 11"),
            "no budget is brought in: {shown}"
        );
        assert!(
            !shown.contains("Not imported"),
            "the export carried no budget to leave out: {shown}"
        );
    }

    // The imported project is open at its menu; its Limits show what travelled.
    stack.open_screen_meanwhile(&INSPECTION);
    stack.open_screen(&LIMITS_ON_SETTINGS);
    stack.click(".limits-view-btn", "Run limits");
    for row in &rows {
        let key = row["key"].as_str().expect("a key");
        if STAYING.contains(&key) {
            let what = format!("{key} stays behind: blank, its default");
            wait_field(&stack, &what, key, "");
        } else {
            let what = format!("{key} came in with the import");
            wait_field(&stack, &what, key, &non_default(row).to_string());
        }
    }
    stack.assert_no_model_calls();
}

/// #993 on the whole app: no import reads effort, so an export does not write it. With this
/// machine's effort away from its defaults (Automatic effort off, Opus at max), the export carries
/// no `automatic_effort`, `tier_effort` or `stage_effort`. An older-shaped file that still carries
/// `"tier_effort": {"opus": "low"}`, imported over the project with the real button, is taken: the
/// toast says effort settings were not brought in and this machine's apply, and Settings still
/// shows Automatic effort off and Opus at max.
#[test]
fn the_export_carries_no_effort_and_an_older_file_with_effort_leaves_this_machines_alone() {
    let stack = Stack::open_app(Seed::Base);
    stack.wait_text(".pg-card-name", "Acme Portal");

    // Every Run limits row saved as it is; only the effort moves away from its defaults.
    let view = get_json(&format!("{}/limits", stack.api));
    let mut run = serde_json::Map::new();
    for row in view["rows"].as_array().expect("rows") {
        run.insert(
            row["key"].as_str().expect("a key").to_string(),
            row["value"].clone(),
        );
    }
    let save = json!({
        "run": run,
        "automatic_effort": false,
        "tier_effort": { "opus": "max" }
    });
    let (status, body) = post_json(&format!("{}/limits", stack.api), &save);
    assert_eq!(status, 200, "{body}");

    let mut doc = get_json(&format!("{}/export", stack.api));
    for field in ["automatic_effort", "tier_effort", "stage_effort"] {
        assert!(
            doc["limits"].get(field).is_none(),
            "{field} is not exported: {}",
            doc["limits"]
        );
    }

    // An export made before #993: the same project, with this effort written into it.
    doc["limits"]["tier_effort"] = json!({ "opus": "low" });
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join("camerata-project-acme-portal.json");
    std::fs::write(&file, doc.to_string()).expect("the export file");

    stack.script_platform(&json!({ "files": [file] }));
    stack.click("[data-test='import-project']", "Import project (JSON)");
    stack.click("[data-test='import-overwrite']", "Overwrite");
    stack.wait_toast("Effort settings were not brought in: this machine's effort settings apply.");

    stack.open_screen_meanwhile(&INSPECTION);
    stack.open_screen(&LIMITS_ON_SETTINGS);
    stack.click(".limits-view-btn", "Effort");
    stack.wait_reads(
        "Automatic effort still off on this machine",
        "document.querySelector(\"[data-control='limits-automatic-effort']\").checked",
        false,
    );
    stack.wait_reads(
        "Opus to keep this machine's effort",
        "document.querySelector(\"[data-control='limits-tier-opus']\").value",
        "max",
    );
    stack.assert_no_model_calls();
}
