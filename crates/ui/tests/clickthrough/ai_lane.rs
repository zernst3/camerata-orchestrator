//! #759: the AI lane, clicked through in the real app (C1, C3 and C5 of #467).
//!
//! - C1: on a run with AI use the **AI** tab is the sixth, key `6` opens it on **Call sites**, its
//!   rows are the server's AI section and the exported package's `ai-inventory` rows; a row opens
//!   the detail; **Copy entry** copies through the platform and says "Copied"; **Open** on a
//!   finding lands on that site in the Tree; **Open in viewer** opens the code viewer at the call.
//! - C3: a call whose model id the code does not settle reads "not determined", with the reason on
//!   hover and in the detail.
//! - C5: on a run with no AI use there is no AI tab, key `6` does nothing, the lane's read refuses
//!   and the package has no `ai-inventory` file.
//!
//! The seeds are `camerata seed-review --variant ai` and `--variant no-ai`: the clean project, its
//! stack detected and its AI map built by the inspection's own code over the clone's files. No
//! model is called; every test ends on the shell counts and on no model call.

use std::io::Read;

use serde_json::Value;

use super::support::{get_json, get_status, js_str, Seed, Stack, Strip};
use super::{export_zip, zip_names};

#[allow(non_upper_case_globals)]
impl Seed {
    /// The clean project whose clone also calls a model (`--variant ai`).
    pub const Ai: Seed = Seed::variant("ai");
    /// The clean project with its stack detected and no AI use (`--variant no-ai`).
    pub const NoAi: Seed = Seed::variant("no-ai");
}

/// The seeded browser module that holds the literal call and the AI finding.
const ASSISTANT: &str = "web/src/assistant.ts";
/// The seeded browser module whose call takes its model id from the caller.
const TRANSLATE: &str = "web/src/translate.ts";
/// The prompt words of the two seeded calls: the lane must never show them.
const PROMPT_WORDS: [&str; 2] = ["Suggest a reply to", "Translate to French"];

/// The server's AI lane read.
fn lane(stack: &Stack) -> Value {
    get_json(&format!("{}/review/ai", stack.api))
}

/// The call site of `file` in the server's lane read.
fn call_in(lane: &Value, file: &str) -> Value {
    lane["section"]["call_sites"]
        .as_array()
        .expect("call sites")
        .iter()
        .find(|c| c["file"] == file)
        .unwrap_or_else(|| panic!("no call site in {file}: {lane}"))
        .clone()
}

/// The shell's counts as the server has them before the test touches anything.
fn counts_now(stack: &Stack) -> Strip {
    Strip::of_server(&get_json(&format!("{}/review", stack.api)))
}

/// A file of the exported package, as bytes.
fn zip_file(zip_bytes: &[u8], name: &str) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).expect("a zip");
    let mut out = Vec::new();
    archive
        .by_name(name)
        .unwrap_or_else(|e| panic!("{name} is in the package: {e}"))
        .read_to_end(&mut out)
        .expect("readable");
    out
}

/// Put the focus on the tab row (a click on the Tree tab) and press `6`.
fn press_six_from_the_tabs(stack: &Stack) {
    stack.click("#review-lane-tree", "Tree");
    stack.wait_for(
        "the Tree tab active",
        "T.count('#review-lane-tree.active') === 1",
    );
    stack.key("6");
}

/// Open the detail of the call site `entry` with a click on its File:line cell.
fn open_call(stack: &Stack, entry: &str, file: &str) {
    stack.click(&format!("[data-control=\"ai-row-{entry}\"]"), file);
    stack.wait_for(
        "the call site detail",
        &format!("T.count('[data-entry={}]') === 1", js_str(entry)),
    );
}

#[test]
fn c1_the_ai_lane_lists_the_package_rows_and_each_control_works() {
    let stack = Stack::open(Seed::Ai);
    let counts = counts_now(&stack);
    let server = lane(&stack);
    let calls = server["section"]["call_sites"].as_array().expect("calls");
    assert_eq!(calls.len(), 2, "{server}");
    let literal = call_in(&server, ASSISTANT);
    let entry = literal["entry_id"]
        .as_str()
        .expect("an entry id")
        .to_string();

    // The package the reviewer would send carries the same rows, listed in its manifest, and its
    // CSV has one line a row.
    stack.wait_for("the export panel", "T.count('.export-clear') === 1");
    let zip_bytes = export_zip(&stack);
    let names = zip_names(&zip::ZipArchive::new(std::io::Cursor::new(&zip_bytes[..])).unwrap());
    for file in ["json/ai-inventory.json", "csv/ai-inventory.csv"] {
        assert!(names.iter().any(|n| n == file), "{file} in {names:?}");
    }
    let manifest: Value = serde_json::from_slice(&zip_file(&zip_bytes, "manifest.json")).unwrap();
    assert!(
        manifest.to_string().contains("json/ai-inventory.json"),
        "{manifest}"
    );
    let rows: Vec<Value> =
        serde_json::from_slice(&zip_file(&zip_bytes, "json/ai-inventory.json")).unwrap();
    let ids = |list: &[Value]| -> Vec<String> {
        list.iter()
            .map(|r| r["entry_id"].as_str().unwrap_or_default().to_string())
            .collect()
    };
    assert_eq!(ids(&rows), ids(calls), "the package's rows are the lane's");
    let csv = String::from_utf8(zip_file(&zip_bytes, "csv/ai-inventory.csv")).unwrap();
    assert_eq!(csv.lines().count(), rows.len() + 1, "{csv}");

    // The sixth tab, with its hover text; key 6 from the tab row opens it on Call sites.
    stack.wait_for("the AI tab", "T.count('#review-lane-ai') === 1");
    let tabs = stack.js_string(
        "Array.from(document.querySelectorAll('.triage-switch .triage-tab')).map(t => t.id).join(',')",
    );
    assert!(
        tabs.ends_with("review-lane-ai"),
        "the AI tab is last: {tabs}"
    );
    assert_eq!(tabs.split(',').count(), 6, "{tabs}");
    assert_eq!(
        stack.js_string("T.find('#review-lane-ai').getAttribute('title')"),
        "What the inspection found about the AI in this app."
    );
    press_six_from_the_tabs(&stack);
    stack.wait_text(
        ".ai-summary",
        "2 call sites, 1 with the model not determined.",
    );
    assert_eq!(
        stack.js("T.count('.ai-lane table')").as_u64(),
        Some(1),
        "one table, the shared one"
    );

    // A row opens the detail, with the AI finding inside the call.
    open_call(&stack, &entry, ASSISTANT);
    stack.wait_text(".ai-detail", "Findings at this call (1)");

    // Copy entry: the platform took the text, and the toast says so.
    let before = stack.platform_calls().len();
    stack.click("[data-control=\"ai-copy-entry\"]", "Copy entry");
    let copy = stack.wait_for_platform_call("the copy", before, "copy_text");
    assert_eq!(copy["taken"], true, "{copy}");
    let copied = copy["text"].as_str().expect("the text");
    assert!(copied.contains(&format!("Entry: {entry}")), "{copied}");
    assert!(copied.contains(ASSISTANT), "{copied}");
    stack.wait_for("the toast", "T.has('.toast-host', 'Copied')");

    // Open on the finding lands on its site in the Tree.
    stack.click("[data-control=\"ai-open-finding\"]", "Open");
    stack.wait_for(
        "the Tree with the AI finding open",
        &format!(
            "T.count('#review-lane-tree.active') === 1 && T.has('.site-detail', {})",
            js_str(ASSISTANT)
        ),
    );

    // Back to the lane, the detail open: no prompt text or key anywhere in the lane (the code
    // viewer below shows the client's own file, which holds both).
    press_six_from_the_tabs(&stack);
    stack.wait_text(".ai-summary", "2 call sites");
    open_call(&stack, &entry, ASSISTANT);
    let shown = stack.text(".ai-lane");
    for words in PROMPT_WORDS {
        assert!(
            !shown.contains(words),
            "the prompt text {words:?} is in the lane"
        );
    }
    assert!(!shown.contains("sk-proj-acme-"), "the key is in the lane");

    // Open in viewer shows the call's own line from the inspected commit.
    stack.click("[data-control=\"ai-open-in-viewer\"]", "Open in viewer");
    stack.wait_for("the viewer", "T.count('.cv-panel') === 1");
    stack.wait_text(".cv-panel", "client.chat.completions.create");

    // The lane is no part of the counts.
    stack.assert_shell_counts(&counts);
    stack.assert_no_model_calls();
}

#[test]
fn c3_a_model_the_code_does_not_settle_reads_not_determined_with_its_reason() {
    let stack = Stack::open(Seed::Ai);
    let counts = counts_now(&stack);
    let open = call_in(&lane(&stack), TRANSLATE);
    assert_eq!(open["model"], "not determined", "{open}");
    let reason = open["model_note"].as_str().expect("a reason").to_string();
    assert!(!reason.is_empty(), "{open}");
    let entry = open["entry_id"].as_str().expect("an entry id").to_string();

    stack.click("#review-lane-ai", "AI");
    stack.wait_text(".ai-summary", "1 with the model not determined");
    let hover = format!(
        "Array.from(document.querySelectorAll('.ai-model')).some(m => m.textContent === 'not determined' && m.getAttribute('title') === {})",
        js_str(&reason)
    );
    assert!(stack.js_bool(&hover), "the reason is on hover");

    open_call(&stack, &entry, TRANSLATE);
    stack.wait_text(".ai-detail", &format!("not determined: {reason}"));
    stack.wait_text(".ai-detail", "No finding at this call.");
    stack.assert_shell_counts(&counts);
    stack.assert_no_model_calls();
}

#[test]
fn c5_a_run_with_no_ai_use_has_no_ai_tab_key_6_does_nothing_and_the_package_no_ai_file() {
    let stack = Stack::open(Seed::NoAi);
    let counts = counts_now(&stack);
    let (status, body) = get_status(&format!("{}/review/ai", stack.api));
    assert_eq!(status, 409, "{body}");
    assert!(body.contains("This inspection found no AI use."), "{body}");

    stack.wait_for("the tabs", "T.count('#review-lane-settings') === 1");
    assert_eq!(stack.js("T.count('#review-lane-ai')").as_u64(), Some(0));
    let mark = stack.mark();
    press_six_from_the_tabs(&stack);
    // A short look: the key did nothing, the Tree is still showing and the lane was not read.
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert!(stack.js_bool("T.count('#review-lane-tree.active') === 1"));
    assert_eq!(stack.js("T.count('.ai-lane')").as_u64(), Some(0));
    let read_ai = stack
        .requests_since(mark)
        .iter()
        .any(|r| r.path().ends_with("/review/ai"));
    assert!(!read_ai, "the AI lane was read on a run with no AI use");

    stack.wait_for("the export panel", "T.count('.export-clear') === 1");
    let zip_bytes = export_zip(&stack);
    let names = zip_names(&zip::ZipArchive::new(std::io::Cursor::new(&zip_bytes[..])).unwrap());
    assert!(
        !names.iter().any(|n| n.contains("ai-inventory")),
        "no AI file: {names:?}"
    );
    stack.assert_shell_counts(&counts);
    stack.assert_no_model_calls();
}
