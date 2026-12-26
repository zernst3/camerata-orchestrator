//! An inspection whose AI review did not finish a part: the run figures count only the files that
//! were reviewed and name the part, never "Coverage 100%".

use super::full_app::INSPECTION;
use super::support::{js_str, Seed, Stack};

/// The value beside `figure` in the Run figures table.
fn figure(stack: &Stack, figure: &str) -> String {
    stack.js_string(&format!(
        "(() => {{ const row = [...document.querySelectorAll('.run-figures-table tbody tr')]\
         .find((r) => r.cells[0].textContent.trim() === {}); \
         return row ? row.cells[1].textContent.trim() : ''; }})()",
        js_str(figure)
    ))
}

#[test]
fn coverage_leaves_out_the_files_of_a_part_that_failed_and_names_it() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.press_inspect();
    stack.wait_for_start_on();
    stack.app_server().finder_gate.fail_next(1);
    stack.press_start();
    stack.wait_for(
        "the run figures of the finished inspection",
        "!!document.querySelector('.run-figures-table tbody tr')",
    );
    let coverage = figure(&stack, "Coverage");
    assert!(!coverage.starts_with("100"), "{coverage}");
    assert!(coverage.contains("files reviewed in full"), "{coverage}");
    assert!(
        coverage.contains("Not finished: agent finder, part 1 of"),
        "{coverage}"
    );
    let read = figure(&stack, "Files read");
    assert!(read.contains("not reviewed in full by the AI"), "{read}");
    stack.assert_no_model_calls();
}
