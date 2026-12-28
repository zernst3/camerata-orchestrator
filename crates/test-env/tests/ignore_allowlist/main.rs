//! The test-ignore allowlist check (#361).
//!
//! The owner's rule: a test that exposes a bug is never `#[ignore]`d. It stays red until the
//! fix lands, and a red branch does not merge. An ignore is allowed only for a harness, for one
//! of the permitted reasons (perf, live network, keychain, real tokens, outside data, baseline
//! re-approval, external tool, wall time with a gate step), and every such test has one row on
//! the checked-in list [`LIST`]. This test reads every `.rs` file of the workspace and refuses:
//!
//! 1. an `#[ignore]`d test with no row (the refusal names the test and its file);
//! 2. a row whose test no longer exists or is no longer ignored;
//! 3. a row whose reason is not one of the permitted ones;
//! 4. a row whose gate step is missing when wall time requires one, or a step that is not
//!    defined on the list or whose command does not run that test with `--ignored` as a plain
//!    word list;
//! 5. a reason that names a vendor or a client;
//! 6. an ignore whose own reason reads as a known failure (bug, flaky, an issue number and the
//!    like), whatever its row says.
//!
//! `scan` finds the ignore attributes over the tokens of `tokenize` (comments and string
//! literals are skipped, so a mention of `#[ignore]` in prose or in a fixture string is not an
//! ignore). `list` reads the allowlist and `paths` works out each test's package, target and
//! full path; `check` compares the two. `criteria` proves each refusal on made-up source files
//! in a temporary folder (`fixture`), `scanner_cases` what the scanner does and does not count
//! and `rule_text` that the docs and these sources agree with the rule.
#![allow(clippy::unwrap_used)]

mod check;
mod criteria;
mod fixture;
mod list;
mod paths;
mod rule_text;
mod scan;
mod scanner_cases;
mod tokenize;

use std::path::{Path, PathBuf};

/// The allowlist, relative to the workspace root.
pub const LIST: &str = ".config/test-ignore-allowlist.txt";

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

#[test]
fn every_ignored_test_in_the_workspace_has_a_permitted_row_on_the_allowlist() {
    let root = workspace_root();
    let list_path = root.join(LIST);
    let list_text = std::fs::read_to_string(&list_path).unwrap_or_else(|e| {
        panic!(
            "the test-ignore allowlist {} could not be read ({e}); without it no ignored test \
             can be checked, so the check refuses",
            list_path.display()
        )
    });
    let outcome = check::check_tree(&root, &list_text, LIST);
    println!(
        "test-ignore allowlist: {} .rs files, {} ignored tests, {} rows on {LIST}",
        outcome.files, outcome.ignored, outcome.listed
    );
    assert!(
        outcome.refusals.is_empty(),
        "the test-ignore allowlist check refuses ({} problem(s)):\n\n{}\n",
        outcome.refusals.len(),
        outcome.refusals.join("\n\n")
    );
}
