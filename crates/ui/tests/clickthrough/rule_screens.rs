//! What a person reads once rules are proposed, before anything was inspected.

use super::full_app::INSPECTION;
use super::support::{Seed, Stack};

const NAME: &str = "Example Client Ltd rules";

#[test]
fn before_an_inspection_the_numbers_line_counts_files_found_and_names_no_findings() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.create_project(NAME, &INSPECTION);

    stack.propose_rules();
    stack.wait_text(".scan-summary", "files found");
    let line = stack.text(".scan-summary");
    assert!(!line.contains("finding"), "nothing was inspected: {line}");
    assert!(!line.contains("scanned"), "nothing was inspected: {line}");
    stack.press_inspect();
    stack.assert_no_model_calls();
}
