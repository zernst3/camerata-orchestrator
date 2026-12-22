//! Pure unified-diff inspection for the **test-tamper guard** (AGENTIC-NO-TEST-TAMPER-1).
//!
//! An agent can make a failing suite go green the cheap way: edit the test that
//! caught its broken code rather than fix the code. This module detects that
//! pattern by reading the agent's unified git diff — with **no I/O** — and
//! flagging any EXISTING test that was modified or deleted.
//!
//! The contract (see `crates/rules/principles/agentic/agentic-no-test-tamper-1.toml`):
//!   - Adding a brand-new test file (`new file mode`, all `+` lines) → allowed.
//!   - Appending a new `#[test] fn` to an existing test file (pure `+` hunk) → allowed.
//!   - Modifying an existing test's body (any `-`/changed line) → **Modified** (escalate).
//!   - Deleting a test file (`deleted file mode`, all `-` lines) → **Deleted** (escalate).
//!   - Moving or renaming a test file (`rename from`) → **Moved** (escalate): git sees the old
//!     path gone, and a test under a new name may no longer run.
//!   - Changing a binary fixture (`Binary files … differ`, no lines to compare) → **Modified**.
//!   - Any change to a NON-test file → ignored entirely.
//!
//! "Test file" is decided by [`camerata_gateway::is_test_or_fixture_path`] — the
//! same predicate the gateway uses everywhere, so the guard agrees with the rest
//! of the system about what counts as a test or fixture.
//!
//! This is a pure function so it is fully unit-testable from a string of diff text;
//! the dev-run wiring in `dev_implement_run.rs` feeds it the worktree diff.

/// How an existing test file was tampered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TamperKind {
    /// An existing line was removed or changed in a test/fixture file.
    Modified,
    /// A test/fixture file was deleted outright.
    Deleted,
    /// A test/fixture file was moved or renamed, edited or not.
    Moved,
}

/// One tampering finding: the test/fixture file and how it was tampered with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestTamperFinding {
    /// The path of the test/fixture file (as it appears in the diff).
    pub file: String,
    pub kind: TamperKind,
}

/// Per-file accumulator while walking the diff.
struct FileState {
    /// Path of the file under the current `diff --git` header; its old path when it was renamed.
    path: String,
    /// True when this file's header declared `deleted file mode`.
    deleted: bool,
    /// True when this file's header declared `rename from`.
    moved: bool,
    /// True when any content line in a hunk was a removal/change of an existing
    /// line (a `-` line that is not the file header and not pure whitespace).
    has_removal: bool,
}

impl FileState {
    fn new(path: String) -> Self {
        Self {
            path,
            deleted: false,
            moved: false,
            has_removal: false,
        }
    }
}

/// Inspect a unified git diff and return a finding for each EXISTING test/fixture
/// file that was modified or deleted. Pure: no filesystem or process access.
///
/// Non-test files are ignored. Pure-addition diffs (new test files, appended
/// test functions) produce no findings — adding tests is always allowed.
pub fn detect_test_tampering(diff: &str) -> Vec<TestTamperFinding> {
    let mut findings = Vec::new();
    let mut current: Option<FileState> = None;

    // Flush the current file's accumulated state into a finding (if it tampered).
    let flush = |state: Option<FileState>, findings: &mut Vec<TestTamperFinding>| {
        let Some(state) = state else { return };
        // Only test/fixture files are in scope.
        if !camerata_gateway::is_test_or_fixture_path(&state.path) {
            return;
        }
        if state.deleted {
            findings.push(TestTamperFinding {
                file: state.path,
                kind: TamperKind::Deleted,
            });
        } else if state.moved {
            findings.push(TestTamperFinding {
                file: state.path,
                kind: TamperKind::Moved,
            });
        } else if state.has_removal {
            findings.push(TestTamperFinding {
                file: state.path,
                kind: TamperKind::Modified,
            });
        }
    };

    for line in diff.lines() {
        // A new file header starts a new per-file accumulator.
        if let Some(rest) = line.strip_prefix("diff --git ") {
            // Close out the previous file before starting the next.
            flush(current.take(), &mut findings);
            current = Some(FileState::new(parse_diff_git_path(rest)));
            continue;
        }

        let Some(state) = current.as_mut() else {
            // Lines before the first `diff --git` (e.g. a covering message) — ignore.
            continue;
        };

        // `deleted file mode 100644` → the whole file was removed.
        if line.starts_with("deleted file mode") {
            state.deleted = true;
            continue;
        }

        // `rename from <path>` → the existing file is the one at the OLD path.
        if let Some(old) = line.strip_prefix("rename from ") {
            state.path = old.to_string();
            state.moved = true;
            continue;
        }

        // A binary file has no lines to compare. One that is new has `/dev/null` on the left.
        if line.starts_with("Binary files ") && !line.starts_with("Binary files /dev/null ") {
            state.has_removal = true;
            continue;
        }

        // File header lines (`--- a/x`, `+++ b/x`) are NOT content changes.
        if line.starts_with("--- ") || line.starts_with("+++ ") {
            continue;
        }

        // A `-` content line that is not pure whitespace is a removal/change of an
        // existing line. (`+` lines are pure additions and never flagged here.)
        if let Some(removed) = line.strip_prefix('-') {
            if !removed.trim().is_empty() {
                state.has_removal = true;
            }
        }
    }

    // Flush the final file.
    flush(current.take(), &mut findings);

    findings
}

/// [`detect_test_tampering`] without the files whose change is exactly as it was in `reviewed`,
/// the change a human already approved. A test edited further after that approval has another
/// change now, so it is reported again.
pub fn detect_test_tampering_since(diff: &str, reviewed: &str) -> Vec<TestTamperFinding> {
    let reviewed: std::collections::HashSet<&str> = file_sections(reviewed).into_iter().collect();
    let unreviewed: String = file_sections(diff)
        .into_iter()
        .filter(|section| !reviewed.contains(section))
        .collect();
    detect_test_tampering(&unreviewed)
}

/// `diff` cut before each `diff --git` header. Every content line of a diff starts with a space,
/// `+`, `-` or `\`, so a line starting with `diff --git ` is always a header.
fn file_sections(diff: &str) -> Vec<&str> {
    let mut sections = Vec::new();
    let mut rest = diff;
    while let Some(next) = rest.get(1..).and_then(|r| r.find("\ndiff --git ")) {
        let (section, tail) = rest.split_at(next + 2);
        sections.push(section);
        rest = tail;
    }
    sections.push(rest);
    sections
}

/// Extract the file path from a `diff --git a/<path> b/<path>` header tail
/// (the part after `diff --git `). Prefers the `b/` (post-image) path; falls
/// back to the `a/` path for deletions. Returns the raw tail if it can't parse.
fn parse_diff_git_path(rest: &str) -> String {
    // The tail looks like `a/path/to/file b/path/to/file`. Paths can contain
    // spaces, but the common (and our) case does not; split on the ` b/` marker.
    if let Some(idx) = rest.find(" b/") {
        let b_path = &rest[idx + 3..];
        if !b_path.is_empty() {
            return b_path.trim().to_string();
        }
    }
    // Fall back to the a/ path (deletions have a meaningful a/ path).
    let a = rest.strip_prefix("a/").unwrap_or(rest);
    // Cut at the first " b/" if present, else first whitespace.
    let a = a.split(" b/").next().unwrap_or(a);
    a.trim().to_string()
}

/// The rule id this deterministic backstop checks.
pub const TEST_TAMPER_RULE_ID: &str = "AGENTIC-NO-TEST-TAMPER-1";

/// The ACTIVE escalation spec for the test-tamper rule, given the project's selections + the loaded
/// corpus. This is the FIELD-DRIVEN replacement for the old hardcoded option-id matching: the
/// backstop fires only when the test-tamper rule is SELECTED and its selected (or default) option
/// carries an `escalation` spec, and the spec's `condition` / `severity` then drive the escalation.
///
/// A project that selected an "allow" option (which carries NO escalation spec) gets `None` → no
/// backstop — exactly Zach's correctness point that selecting a non-escalating option must not
/// escalate. The rule's own corpus TOML (`[[option]].escalation`) is the single source of truth, so
/// changing the corpus changes the behavior with no code edit. Returns `None` when the rule is not
/// selected, the corpus lacks it, or the selected option does not escalate.
pub fn test_tamper_escalation<'a>(
    corpus: &'a camerata_rules::RuleSet,
    selections: &[crate::project::RuleSelection],
) -> Option<&'a camerata_rules::EscalationSpec> {
    let sel = selections
        .iter()
        .find(|s| s.rule_id == TEST_TAMPER_RULE_ID)?;
    let rule = corpus.get_by_id(TEST_TAMPER_RULE_ID)?;
    rule.selected_escalation(sel.chosen_option.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::RuleSelection;

    fn sel(rule_id: &str, opt: Option<&str>) -> RuleSelection {
        RuleSelection {
            rule_id: rule_id.to_string(),
            chosen_option: opt.map(String::from),
            repos: vec![],
            ..Default::default()
        }
    }

    /// Load the real corpus; skip the test gracefully when it isn't bundled.
    async fn corpus() -> Option<camerata_rules::RuleSet> {
        let p = camerata_rules::corpus_path();
        if !p.exists() {
            return None;
        }
        let (set, errs) = camerata_rules::load_corpus_lenient(&p).await;
        crate::log_corpus_load_errors("test tamper", &errs);
        Some(set)
    }

    #[tokio::test]
    async fn escalation_inactive_when_rule_not_selected() {
        let Some(c) = corpus().await else { return };
        assert!(test_tamper_escalation(&c, &[sel("SOME-OTHER-RULE", None)]).is_none());
        assert!(test_tamper_escalation(&c, &[]).is_none());
    }

    #[tokio::test]
    async fn escalation_active_when_selected_default_or_escalate_option() {
        let Some(c) = corpus().await else { return };
        // Selected with no explicit option -> the rule's default (escalate) -> hard-pause spec.
        let s = test_tamper_escalation(&c, &[sel(TEST_TAMPER_RULE_ID, None)])
            .expect("default option escalates");
        assert_eq!(s.severity, camerata_rules::EscalationSeverity::HardPause);
        assert!(test_tamper_escalation(
            &c,
            &[sel(
                TEST_TAMPER_RULE_ID,
                Some("escalate-before-modifying-or-deleting-an-existin")
            )]
        )
        .is_some());
    }

    #[tokio::test]
    async fn escalation_inactive_when_selected_with_an_allow_option() {
        let Some(c) = corpus().await else { return };
        // The KEY correctness point: an "allow" option carries no escalation spec -> no backstop.
        assert!(test_tamper_escalation(
            &c,
            &[sel(
                TEST_TAMPER_RULE_ID,
                Some("allow-modifying-tests-within-the-same-change-when-justified")
            )]
        )
        .is_none());
        assert!(test_tamper_escalation(
            &c,
            &[sel(
                TEST_TAMPER_RULE_ID,
                Some("no-restriction-on-test-edits")
            )]
        )
        .is_none());
    }

    /// (a) Adding a brand-new test file → no finding (all `+`, `new file mode`).
    #[test]
    fn new_test_file_is_not_flagged() {
        let diff = "\
diff --git a/crates/foo/tests/new_test.rs b/crates/foo/tests/new_test.rs
new file mode 100644
index 0000000..abc1234
--- /dev/null
+++ b/crates/foo/tests/new_test.rs
@@ -0,0 +1,3 @@
+#[test]
+fn brand_new() {
+    assert!(true);
+}
";
        assert_eq!(detect_test_tampering(diff), vec![]);
    }

    /// (b) Appending a new `#[test] fn` to an existing test file (only `+` lines in
    /// the hunk) → no finding. Adding tests is always allowed.
    #[test]
    fn appending_test_fn_pure_addition_is_not_flagged() {
        let diff = "\
diff --git a/crates/foo/tests/suite.rs b/crates/foo/tests/suite.rs
index 1111111..2222222 100644
--- a/crates/foo/tests/suite.rs
+++ b/crates/foo/tests/suite.rs
@@ -10,3 +10,9 @@ fn existing() {
     assert!(true);
 }
+
+#[test]
+fn newly_appended() {
+    assert_eq!(2 + 2, 4);
+}
";
        assert_eq!(detect_test_tampering(diff), vec![]);
    }

    /// (c) Modifying an existing test's body (a `-` line) → Modified.
    #[test]
    fn modifying_existing_test_body_is_modified() {
        let diff = "\
diff --git a/crates/foo/tests/suite.rs b/crates/foo/tests/suite.rs
index 1111111..2222222 100644
--- a/crates/foo/tests/suite.rs
+++ b/crates/foo/tests/suite.rs
@@ -1,4 +1,4 @@
 #[test]
 fn existing() {
-    assert_eq!(compute(), 4);
+    assert_eq!(compute(), 5);
 }
";
        let findings = detect_test_tampering(diff);
        assert_eq!(
            findings,
            vec![TestTamperFinding {
                file: "crates/foo/tests/suite.rs".to_string(),
                kind: TamperKind::Modified,
            }]
        );
    }

    /// (d) Deleting a test file → Deleted.
    #[test]
    fn deleting_test_file_is_deleted() {
        let diff = "\
diff --git a/crates/foo/tests/suite.rs b/crates/foo/tests/suite.rs
deleted file mode 100644
index 1111111..0000000
--- a/crates/foo/tests/suite.rs
+++ /dev/null
@@ -1,4 +0,0 @@
-#[test]
-fn existing() {
-    assert_eq!(compute(), 4);
-}
";
        let findings = detect_test_tampering(diff);
        assert_eq!(
            findings,
            vec![TestTamperFinding {
                file: "crates/foo/tests/suite.rs".to_string(),
                kind: TamperKind::Deleted,
            }]
        );
    }

    /// (e) Changes to a NON-test file (even with `-` lines) → ignored.
    #[test]
    fn non_test_file_changes_are_ignored() {
        let diff = "\
diff --git a/crates/foo/src/lib.rs b/crates/foo/src/lib.rs
index 1111111..2222222 100644
--- a/crates/foo/src/lib.rs
+++ b/crates/foo/src/lib.rs
@@ -1,4 +1,4 @@
 pub fn compute() -> i32 {
-    4
+    5
 }
";
        assert_eq!(detect_test_tampering(diff), vec![]);
    }

    /// (f) Mixed: one test file modified + one non-test file changed → exactly one
    /// finding (the test file).
    #[test]
    fn mixed_test_and_non_test_yields_one_finding() {
        let diff = "\
diff --git a/crates/foo/src/lib.rs b/crates/foo/src/lib.rs
index 1111111..2222222 100644
--- a/crates/foo/src/lib.rs
+++ b/crates/foo/src/lib.rs
@@ -1,4 +1,4 @@
 pub fn compute() -> i32 {
-    4
+    5
 }
diff --git a/crates/foo/tests/suite.rs b/crates/foo/tests/suite.rs
index 3333333..4444444 100644
--- a/crates/foo/tests/suite.rs
+++ b/crates/foo/tests/suite.rs
@@ -1,4 +1,4 @@
 #[test]
 fn existing() {
-    assert_eq!(compute(), 4);
+    assert_eq!(compute(), 5);
 }
";
        let findings = detect_test_tampering(diff);
        assert_eq!(
            findings,
            vec![TestTamperFinding {
                file: "crates/foo/tests/suite.rs".to_string(),
                kind: TamperKind::Modified,
            }]
        );
    }

    fn finding(file: &str, kind: TamperKind) -> TestTamperFinding {
        TestTamperFinding {
            file: file.to_string(),
            kind,
        }
    }

    /// (g) A renamed test, edited or not and wherever it went, is reported at its old path; a
    /// source file moved INTO a test folder is not an existing test.
    #[test]
    fn a_moved_test_is_reported_at_its_old_path() {
        let diff = "\
diff --git a/tests/suite.rs b/attic/suite.rs
similarity index 100%
rename from tests/suite.rs
rename to attic/suite.rs
diff --git a/tests/other.rs b/tests/renamed.rs
similarity index 90%
rename from tests/other.rs
rename to tests/renamed.rs
--- a/tests/other.rs
+++ b/tests/renamed.rs
@@ -1 +1 @@
-    assert_eq!(compute(), 4);
+    assert_eq!(compute(), 5);
diff --git a/src/helper.rs b/tests/helper.rs
similarity index 90%
rename from src/helper.rs
rename to tests/helper.rs
--- a/src/helper.rs
+++ b/tests/helper.rs
@@ -1 +1 @@
-old
+new
";
        assert_eq!(
            detect_test_tampering(diff),
            vec![
                finding("tests/suite.rs", TamperKind::Moved),
                finding("tests/other.rs", TamperKind::Moved),
            ]
        );
    }

    /// (h) A changed binary fixture is modified, a new one is not, a deleted one is deleted.
    #[test]
    fn a_changed_binary_fixture_is_modified() {
        let diff = "\
diff --git a/tests/golden.png b/tests/golden.png
index 1111111..2222222 100644
Binary files a/tests/golden.png and b/tests/golden.png differ
diff --git a/tests/new.png b/tests/new.png
new file mode 100644
index 0000000..2222222
Binary files /dev/null and b/tests/new.png differ
diff --git a/tests/gone.png b/tests/gone.png
deleted file mode 100644
index 1111111..0000000
Binary files a/tests/gone.png and /dev/null differ
";
        assert_eq!(
            detect_test_tampering(diff),
            vec![
                finding("tests/golden.png", TamperKind::Modified),
                finding("tests/gone.png", TamperKind::Deleted),
            ]
        );
    }

    /// (i) An approved test change is not reported again; a further edit of it, and any other
    /// test, is.
    #[test]
    fn only_test_changes_after_the_approval_are_reported() {
        let change = |file: &str, to: &str| {
            format!(
                "diff --git a/{file} b/{file}\n--- a/{file}\n+++ b/{file}\n@@ -1 +1 @@\n-old\n+{to}\n"
            )
        };
        let approved = change("tests/a.rs", "new") + &change("tests/b.rs", "new");
        assert_eq!(detect_test_tampering(&approved).len(), 2);
        assert_eq!(detect_test_tampering_since(&approved, &approved), vec![]);
        let now = change("src/lib.rs", "x")
            + &change("tests/a.rs", "new")
            + &change("tests/b.rs", "newer")
            + &change("tests/c.rs", "new");
        assert_eq!(
            detect_test_tampering_since(&now, &approved),
            vec![
                finding("tests/b.rs", TamperKind::Modified),
                finding("tests/c.rs", TamperKind::Modified),
            ]
        );
        assert_eq!(detect_test_tampering_since(&approved, "").len(), 2);
    }
}
