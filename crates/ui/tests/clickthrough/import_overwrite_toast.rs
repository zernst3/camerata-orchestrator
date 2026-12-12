//! #1010 on the whole app: the toast after an import that overwrites a project and changes Run
//! limits stays on screen until the person dismisses it. Export the seeded project with one limit
//! away from what it holds, import the file back over it with the real **Import project (JSON)**
//! button and confirm **Overwrite**: the toast lists the changed limit. Then go back to the
//! Projects home and import a copy under a new name: its ordinary toast comes later and closes on
//! the shared timer. Once that one has gone, the changed-limits toast must still be there, since it
//! was up longer. No fixed wait: the later toast's close is the clock, so a slow machine cannot
//! make the test pass or fail. Then its dismiss control, focused and pressed with Enter from the
//! keyboard, closes it. The server is the one in this process; no model is called.

use serde_json::json;

use super::full_app::INSPECTION;
use super::support::{get_json, js_str, Seed, Stack, PROJECTS_HOME};

const CHANGED: &str = "Limits changed (1): Agents at once";
const BROUGHT_IN: &str = "Limits brought in: Agents at once";

#[test]
fn the_changed_limits_toast_outlives_an_ordinary_toast_and_closes_from_the_keyboard() {
    let stack = Stack::open_app(Seed::Base);
    stack.wait_text(".pg-card-name", "Acme Portal");

    // The export, as the Export button writes it, with Agents at once away from what the seeded
    // project holds.
    let view = get_json(&format!("{}/limits", stack.api));
    let row = view["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|r| r["key"] == "agents_at_once")
        .cloned()
        .expect("the Agents at once row");
    let held = row["value"]
        .as_u64()
        .or(row["default"].as_u64())
        .expect("a value");
    let other = if held < row["max"].as_u64().expect("a max") {
        held + 1
    } else {
        held - 1
    };
    let mut doc = get_json(&format!("{}/export", stack.api));
    doc["limits"]["run"]["agents_at_once"] = json!(other);
    let dir = tempfile::tempdir().expect("a folder");
    let same = dir.path().join("camerata-project-acme-portal.json");
    std::fs::write(&same, doc.to_string()).expect("the export file");

    // Import it over the seeded project: the modal asks, Overwrite confirms.
    stack.script_platform(&json!({ "files": [same] }));
    stack.click("[data-test='import-project']", "Import project (JSON)");
    stack.click("[data-test='import-overwrite']", "Overwrite");
    stack.wait_text(".toast-msg", CHANGED);
    stack.wait_for_screen(&INSPECTION);

    // A later, ordinary toast: a copy under a new name brings its limits in.
    // Back to the Projects home with the nav's back control ("← Projects").
    let before = stack.mark();
    stack.click(".cockpit-nav-tab.back", "Projects");
    stack.wait_for_screen(&PROJECTS_HOME);
    stack.settle(before, PROJECTS_HOME.boot_reads);
    doc["name"] = json!("Acme Portal copy");
    let copy = dir.path().join("camerata-project-acme-portal-copy.json");
    std::fs::write(&copy, doc.to_string()).expect("the copy file");
    stack.script_platform(&json!({ "files": [copy] }));
    stack.click("[data-test='import-project']", "Import project (JSON)");
    stack.wait_text(".toast-msg", BROUGHT_IN);
    stack.wait_for(
        "the ordinary toast to close on the shared timer",
        &format!("!T.has('.toast-msg', {})", js_str(BROUGHT_IN)),
    );
    assert!(
        stack.js_bool(&format!("T.has('.toast-msg', {})", js_str(CHANGED))),
        "the changed-limits toast, up longer, is still there: {}",
        stack.page_text()
    );

    // A screen reader announces it: the host is a polite live region and the toast is inside it.
    let announced = stack.js_bool(&format!(
        "(() => {{ const h = document.querySelector('.toast-host'); \
         if (!h || h.getAttribute('aria-live') !== 'polite') return false; \
         const t = [...document.querySelectorAll('.toast')].find(e => \
         e.textContent.includes({})); return !!t && h.contains(t); }})()",
        js_str(CHANGED)
    ));
    assert!(
        announced,
        "the changed-limits toast sits in a polite live region"
    );

    // Its dismiss control is a named button in the tab order; Enter on it closes the toast.
    let focused = stack.js_bool(&format!(
        "(() => {{ const t = [...document.querySelectorAll('.toast')].find(e => \
         e.textContent.includes({})); const b = t && t.querySelector('.toast-close'); \
         if (!b || b.getAttribute('aria-label') !== 'Dismiss' || b.tabIndex < 0) return false; \
         b.focus(); return document.activeElement === b; }})()",
        js_str(CHANGED)
    ));
    assert!(focused, "the dismiss control takes keyboard focus");
    stack.key("Enter");
    stack.wait_for(
        "the changed-limits toast to close on dismiss",
        &format!("!T.has('.toast-msg', {})", js_str(CHANGED)),
    );
    stack.assert_no_model_calls();
}
