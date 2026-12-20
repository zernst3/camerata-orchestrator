//! #1556: a project whose data folder holds one finished inspection and NO onboarding draft (a
//! command line run, a data folder from another build, a lost draft). Opening it from the Projects
//! home lands on that inspection's results: the **Findings** heading and the **Review** button,
//! with no "Onboarding in progress" prompt and nothing else to do first. Review opens the review
//! shell on its Tree lane. Before the fix it landed on the empty setup screen ("No repos yet").

use super::full_app::INSPECTION;
use super::support::{Seed, Stack};

/// Every onboarding draft file under the seeded data folder (the store keeps one per project).
fn draft_files(stack: &Stack) -> Vec<String> {
    fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if entry
                .file_name()
                .to_string_lossy()
                .starts_with("onboarding-draft")
            {
                out.push(path.display().to_string());
            }
        }
    }
    let mut out = Vec::new();
    walk(stack.data.path(), &mut out);
    out
}

#[test]
fn a_finished_inspection_with_no_draft_opens_on_its_results_and_review_reaches_the_tree() {
    // The base seed: one finished inspection of the project, saved in its inspection store, and
    // no onboarding draft.
    let stack = Stack::open_app(Seed::Base);
    assert!(
        draft_files(&stack).is_empty(),
        "the seed has no draft: {:?}",
        draft_files(&stack)
    );
    stack.wait_text(".pg-card-name", "Acme Portal");

    // Open lands on the Inspection screen, with no prompt in the way.
    stack.open_project("Acme Portal", &INSPECTION);
    stack.wait_text(".scan-section-h", "Findings");
    let page = stack.page_text();
    assert!(
        !page.contains("Onboarding in progress"),
        "no prompt before a finished inspection:\n{page}"
    );
    assert!(
        !page.contains("No repos yet"),
        "not the empty setup screen:\n{page}"
    );

    // Review opens the review shell on the Tree lane, showing this inspection.
    let before = stack.mark();
    stack.click("#review-open", "Review");
    stack.wait_text(".triage-tab.active", "Tree");
    stack.settle(before, &["/review/tree"]);
    stack.wait_for("the tree's nodes", "T.count('.tree-node') > 0");
    stack.assert_no_model_calls();
}
