//! The run difference note: a problem in only one run is never silent.

use std::collections::BTreeSet;

use super::*;

fn f(rule: &str, path: &str, line: usize, severity: &str, snippet: &str) -> Finding {
    Finding {
        repo: "acme/api".into(),
        path: path.into(),
        line,
        rule_id: rule.into(),
        severity: severity.into(),
        snippet: snippet.into(),
        detail: format!("{rule} problem at {path}"),
        ..Finding::default()
    }
}

#[test]
fn a_problem_absent_from_the_second_run_is_listed() {
    let a = vec![
        f("SEC-1", "src/a.rs", 10, "high", "let q = format!(sql)"),
        f("SEC-2", "src/b.rs", 5, "medium", "unsafe { x }"),
    ];
    let b = vec![f("SEC-1", "src/a.rs", 10, "high", "let q = format!(sql)")];
    let diff = diff_runs(&a, &b);
    assert_eq!(diff.only_in_a.len(), 1);
    assert_eq!(diff.only_in_a[0].rule_id, "SEC-2");
    assert!(diff.only_in_b.is_empty());
    assert_eq!(diff.in_both, 1);
    let note = operator_note(&diff);
    assert!(note.contains("Only in the first run"), "{note}");
    assert!(
        note.contains("SEC-2") && note.contains("src/b.rs line 5"),
        "{note}"
    );
    assert!(!diff.is_empty());
}

#[test]
fn a_problem_only_in_the_second_run_is_listed() {
    let a: Vec<Finding> = Vec::new();
    let b = vec![f("SEC-9", "src/c.rs", 1, "low", "eval(input)")];
    let note = operator_note(&diff_runs(&a, &b));
    assert!(note.contains("Only in the second run"), "{note}");
    assert!(note.contains("SEC-9"), "{note}");
}

#[test]
fn a_problem_that_moved_two_lines_is_matched() {
    let a = vec![f("SEC-1", "src/a.rs", 10, "high", "x")];
    let b = vec![f("SEC-1", "src/a.rs", 12, "high", "y")];
    let diff = diff_runs(&a, &b);
    assert_eq!(diff.in_both, 1);
    assert!(diff.is_empty(), "{diff:?}");
}

#[test]
fn a_problem_that_moved_far_but_quotes_the_same_code_is_matched() {
    let a = vec![f("SEC-1", "src/a.rs", 10, "high", "let q = format!(sql);")];
    let b = vec![f("SEC-1", "src/a.rs", 90, "high", "let q = format!(sql);")];
    assert_eq!(diff_runs(&a, &b).in_both, 1);
}

/// #534 changed this case on purpose. The old local matcher needed 8 characters of quoted code
/// before it matched two far apart problems; the shared pairing matches on the fingerprint of
/// rule and quoted code (the identity baselines and `camerata repeatability` use) at any length,
/// so the note now agrees with every other comparison of two runs.
#[test]
fn a_short_quote_matches_far_apart_like_every_other_comparison() {
    let a = vec![f("SEC-1", "src/a.rs", 10, "high", "}")];
    let b = vec![f("SEC-1", "src/a.rs", 90, "high", "}")];
    let diff = diff_runs(&a, &b);
    assert_eq!(diff.in_both, 1);
    assert!(diff.is_empty(), "{diff:?}");
}

#[test]
fn a_short_quote_with_another_rule_far_apart_is_still_two_problems() {
    let a = vec![f("SEC-1", "src/a.rs", 10, "high", "}")];
    let b = vec![f("SEC-2", "src/a.rs", 90, "high", "}")];
    let diff = diff_runs(&a, &b);
    assert_eq!(diff.in_both, 0);
    assert_eq!(diff.only_in_a.len(), 1);
    assert_eq!(diff.only_in_b.len(), 1);
}

/// A problem whose quote changed, `apart` lines from where it was.
fn moved_with_a_new_quote(apart: usize) -> RunDiff {
    let a = vec![f("SEC-1", "src/a.rs", 10, "high", "run(user_input)")];
    let b = vec![f(
        "SEC-1",
        "src/a.rs",
        10 + apart,
        "high",
        "run(other_input)",
    )];
    diff_runs(&a, &b)
}

#[test]
fn a_problem_that_moved_up_to_five_lines_with_a_new_quote_is_matched() {
    for apart in [0, 1, 3, 4, 5] {
        let diff = moved_with_a_new_quote(apart);
        assert_eq!(diff.in_both, 1, "{apart} lines apart: {diff:?}");
        assert!(diff.is_empty(), "{apart} lines apart: {diff:?}");
    }
}

#[test]
fn a_problem_six_lines_away_with_a_new_quote_is_two_problems() {
    for apart in [6, 7, 40] {
        let diff = moved_with_a_new_quote(apart);
        assert_eq!(diff.in_both, 0, "{apart} lines apart: {diff:?}");
        assert_eq!(diff.only_in_a.len(), 1, "{apart} lines apart");
        assert_eq!(diff.only_in_b.len(), 1, "{apart} lines apart");
    }
}

/// (rule, path, line) of a row.
type Place = (String, String, usize);

fn place_of(f: &Finding) -> Place {
    (f.rule_id.clone(), f.path.clone(), f.line)
}

fn places_of_entries(entries: &[DiffEntry]) -> BTreeSet<Place> {
    entries
        .iter()
        .map(|e| (e.rule_id.clone(), e.path.clone(), e.line))
        .collect()
}

/// What the shared pairing (`review_tree::match_runs`) says of two runs.
struct Shared {
    /// How many problems it pairs.
    paired: usize,
    /// The rows of A it leaves.
    gone: BTreeSet<Place>,
    /// The rows of B it leaves.
    added: BTreeSet<Place>,
    /// Each pair, as the place in A and the place in B.
    pairs: BTreeSet<(Place, Place)>,
}

fn shared_pairing(a: &[Finding], b: &[Finding]) -> Shared {
    let m = crate::review_tree::match_runs(a, b);
    let (keys_a, keys_b) = (
        crate::inspections::site_keys_of(a),
        crate::inspections::site_keys_of(b),
    );
    let row = |rows: &[Finding], keys: &[String], key: &str| -> Place {
        let i = keys
            .iter()
            .position(|k| k == key)
            .expect("a key of the run");
        place_of(&rows[i])
    };
    Shared {
        paired: m.exact.len() + m.moved.len(),
        gone: m.gone.iter().map(|k| row(a, &keys_a, k)).collect(),
        added: m.added.iter().map(|k| row(b, &keys_b, k)).collect(),
        pairs: m
            .exact
            .iter()
            .chain(&m.moved)
            .map(|l| (row(a, &keys_a, &l.old_key), row(b, &keys_b, &l.new_key)))
            .collect(),
    }
}

/// Two made-up runs on which the old local matcher and the shared pairing disagreed: a problem
/// that moved 4 and one that moved 5 lines with a new quote (old window 3), a short quote far
/// apart (old minimum 8 characters), and a problem whose nearest neighbour is not its exact
/// match (the old matcher took the nearest; the shared pairing takes the exact match first).
fn runs_where_the_old_matcher_differed() -> (Vec<Finding>, Vec<Finding>) {
    let a = vec![
        f("SEC-1", "src/a.rs", 10, "high", "run(user_input)"),
        f("SEC-2", "src/b.rs", 20, "high", "load(path)"),
        f("SEC-3", "src/c.rs", 10, "low", "}"),
        f("SEC-4", "src/d.rs", 10, "high", "foo()"),
    ];
    let b = vec![
        f("SEC-1", "src/a.rs", 14, "high", "run(other_input)"),
        f("SEC-2", "src/b.rs", 25, "high", "load(other_path)"),
        f("SEC-3", "src/c.rs", 90, "low", "}"),
        f("SEC-4", "src/d.rs", 11, "high", "bar()"),
        f("SEC-4", "src/d.rs", 50, "medium", "foo()"),
    ];
    (a, b)
}

#[test]
fn the_note_pairs_two_runs_exactly_as_the_shared_pairing_does() {
    let (a, b) = runs_where_the_old_matcher_differed();
    let diff = diff_runs(&a, &b);
    let shared = shared_pairing(&a, &b);
    assert_eq!(diff.in_both, shared.paired, "{diff:?}");
    assert_eq!(places_of_entries(&diff.only_in_a), shared.gone, "{diff:?}");
    assert_eq!(places_of_entries(&diff.only_in_b), shared.added, "{diff:?}");
    // Every severity change is read from a pair the shared pairing made.
    for c in &diff.severity_changed {
        let at_a = (c.rule_id.clone(), c.path.clone(), c.line);
        assert!(
            shared.pairs.iter().any(|(pa, _)| *pa == at_a),
            "{c:?} is not a shared pair"
        );
    }
    // The case in words: four problems in both runs, the stray SEC-4 at line 11 is new, and the
    // SEC-4 at line 10 was rerated against its exact match at line 50.
    assert_eq!(diff.in_both, 4);
    assert!(diff.only_in_a.is_empty(), "{diff:?}");
    assert_eq!(
        places_of_entries(&diff.only_in_b),
        BTreeSet::from([("SEC-4".to_string(), "src/d.rs".to_string(), 11)])
    );
    assert_eq!(diff.severity_changed.len(), 1, "{diff:?}");
    assert_eq!(diff.severity_changed[0].line, 10);
    assert_eq!(diff.severity_changed[0].in_b, "medium");
}

#[test]
fn the_note_agrees_with_the_shared_pairing_whichever_run_comes_first() {
    let (a, b) = runs_where_the_old_matcher_differed();
    let diff = diff_runs(&b, &a);
    let shared = shared_pairing(&b, &a);
    assert_eq!(diff.in_both, shared.paired);
    assert_eq!(places_of_entries(&diff.only_in_a), shared.gone);
    assert_eq!(places_of_entries(&diff.only_in_b), shared.added);
}

#[test]
fn another_rule_or_file_or_repository_is_another_problem() {
    let base = f("SEC-1", "src/a.rs", 10, "high", "same code here");
    for other in [
        f("SEC-2", "src/a.rs", 10, "high", "same code here"),
        f("SEC-1", "src/z.rs", 10, "high", "same code here"),
        Finding {
            repo: "acme/web".into(),
            ..base.clone()
        },
    ] {
        let diff = diff_runs(std::slice::from_ref(&base), &[other]);
        assert_eq!(diff.in_both, 0);
        assert_eq!(diff.only_in_a.len() + diff.only_in_b.len(), 2);
    }
}

#[test]
fn a_severity_change_is_listed() {
    let a = vec![f("SEC-1", "src/a.rs", 10, "high", "x")];
    let b = vec![f("SEC-1", "src/a.rs", 11, "medium", "x")];
    let diff = diff_runs(&a, &b);
    assert_eq!(diff.in_both, 1);
    assert_eq!(diff.severity_changed.len(), 1);
    assert_eq!(diff.severity_changed[0].in_a, "high");
    assert_eq!(diff.severity_changed[0].in_b, "medium");
    let note = operator_note(&diff);
    assert!(note.contains("Rated differently"), "{note}");
    assert!(
        note.contains("high in the first run, medium in the second"),
        "{note}"
    );
}

#[test]
fn two_problems_are_not_both_matched_to_one() {
    let a = vec![
        f("SEC-1", "src/a.rs", 10, "high", "x"),
        f("SEC-1", "src/a.rs", 11, "high", "x"),
    ];
    let b = vec![f("SEC-1", "src/a.rs", 10, "high", "x")];
    let diff = diff_runs(&a, &b);
    assert_eq!(diff.in_both, 1);
    assert_eq!(diff.only_in_a.len(), 1, "the second twin is reported");
}

#[test]
fn two_identical_runs_give_an_empty_note_that_says_so() {
    let a = vec![f("SEC-1", "src/a.rs", 10, "high", "x")];
    let diff = diff_runs(&a, &a.clone());
    assert!(diff.is_empty());
    let note = operator_note(&diff);
    assert!(
        note.contains("found the same problems at the same severities"),
        "{note}"
    );
    assert!(!note.contains("Only in"), "{note}");
}

#[test]
fn the_note_has_no_dashes_and_marks_itself_operator_only() {
    let a = vec![f("SEC-1", "src/a.rs", 10, "high", "x")];
    let note = operator_note(&diff_runs(&a, &[]));
    assert!(
        !note.contains('\u{2014}') && !note.contains('\u{2013}'),
        "{note}"
    );
    assert!(note.contains("For the operator only"), "{note}");
}

/// The note is handed to the operator-only folder by its caller. No part of the package
/// assembly or the release gate refers to it, so no client file can carry it.
#[test]
fn nothing_in_the_package_or_the_gate_refers_to_the_note() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut checked = 0;
    let mut stack = vec![root.join("release_gate"), root.join("report_export")];
    for single in ["release_gate.rs", "report_export.rs"] {
        let p = root.join(single);
        if p.is_file() {
            stack.push(p);
        }
    }
    while let Some(path) = stack.pop() {
        if path.is_dir() {
            for e in std::fs::read_dir(&path).unwrap().flatten() {
                stack.push(e.path());
            }
        } else if path.extension().is_some_and(|x| x == "rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            for name in ["operator_note", "run_diff", "diff_runs"] {
                assert!(!text.contains(name), "{path:?} refers to {name}");
            }
            checked += 1;
        }
    }
    assert!(checked > 10, "the scan found only {checked} files");
}

#[test]
fn a_sample_note_for_the_report() {
    let a = vec![
        f("SEC-1", "src/a.rs", 10, "high", "let q = format!(sql);"),
        f("SEC-2", "src/b.rs", 5, "medium", "unsafe { x }"),
        f(
            "ARCH-4",
            "src/c.rs",
            40,
            "high",
            "handler calls the database directly",
        ),
    ];
    let b = vec![
        f("SEC-1", "src/a.rs", 12, "medium", "let q = format!(sql);"),
        f(
            "ARCH-4",
            "src/c.rs",
            40,
            "high",
            "handler calls the database directly",
        ),
        f("SEC-9", "src/d.rs", 3, "low", "eval(input)"),
    ];
    eprintln!("{}", operator_note(&diff_runs(&a, &b)));
}

#[test]
fn the_note_uses_the_one_run_match_window() {
    let window = crate::repeatability::RUN_MATCH_WINDOW;
    assert_eq!(moved_with_a_new_quote(window).in_both, 1);
    assert_eq!(moved_with_a_new_quote(window + 1).in_both, 0);
}
