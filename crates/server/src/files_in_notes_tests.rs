//! Every note that names files gives them back as they were put in.

use super::files_named_in;
use crate::scan_mirror::not_copied_note;

const FEW: [&str; 3] = [
    "homework (problem 3) solution/a.ts",
    "non_github/a.ts",
    "week 3. a/package.json",
];

fn few() -> Vec<String> {
    FEW.map(str::to_string).to_vec()
}

fn many() -> Vec<String> {
    (0..30).map(|i| format!("app {i}/package.json")).collect()
}

fn not_copied(files: &[String]) -> String {
    not_copied_note("acme/app", "osv-scanner", files)
        .unwrap()
        .message
}

fn manifests(files: &[String]) -> String {
    crate::dep_audit::manifests_sentence_for_test(files).unwrap()
}

fn outside(files: &[String]) -> String {
    crate::dep_audit::outside_sentence_for_test(files).unwrap()
}

#[test]
fn a_note_gives_back_the_files_it_names() {
    for note in [not_copied, manifests, outside] {
        assert_eq!(files_named_in(&note(&few())), FEW, "{}", note(&few()));
        // The ones it only counts are not named.
        let some = many();
        let long = note(&some);
        let named = files_named_in(&long);
        assert!(named.len() == 10 || named.len() == 15, "{named:?}");
        assert_eq!(named, some[..named.len()], "{long}");
    }
    assert!(files_named_in("The audit did not run: no network.").is_empty());
}

/// A stored note can hold several sentences, in any order.
#[test]
fn a_list_ends_at_its_own_full_stop() {
    let one = |file: &str| vec![file.to_string()];
    let (a, b, c) = (
        one("x (problem 3)/a.lock"),
        one("b/b.lock"),
        one("c/c.lock"),
    );
    let notes = [manifests(&a), not_copied(&b), outside(&c)];
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let text = order.map(|i| notes[i].as_str()).join(" ");
        let mut named = files_named_in(&text);
        named.sort_unstable();
        assert_eq!(
            named,
            ["b/b.lock", "c/c.lock", "x (problem 3)/a.lock"],
            "{text}"
        );
    }
    // Two notes of one kind, as the line of one repository joins them.
    let two = format!("In acme/api: {} {}", not_copied(&a), not_copied(&b));
    assert_eq!(files_named_in(&two), ["x (problem 3)/a.lock", "b/b.lock"]);
}

/// The notes on what Semgrep did not check, for one check and for several.
#[test]
fn every_note_on_semgrep_gives_back_the_files_it_names() {
    const ODD: [&str; 4] = [
        "homework (problem 3) solution/a.vue",
        "non_github/a.vue",
        "src/a on b.js",
        "week 3. A/run.mts",
    ];
    for note in crate::scan_tools::semgrep_notes_for_test(&ODD) {
        assert_eq!(files_named_in(&note), ODD, "{note}");
    }
}

/// Two of them in one text, in each order: a list ends at the first ending after it, also when that
/// is the ending of the other kind.
#[test]
fn a_list_of_semgrep_ends_where_the_next_note_starts() {
    let first = crate::scan_tools::semgrep_notes_for_test(&["non_github/a.vue"]);
    let second =
        crate::scan_tools::semgrep_notes_for_test(&["homework (problem 3) solution/a.vue"]);
    for a in &first {
        for b in &second {
            let text = format!("{a} {b}");
            let mut named = files_named_in(&text);
            named.sort_unstable();
            let both = ["homework (problem 3) solution/a.vue", "non_github/a.vue"];
            assert_eq!(named, both, "{text}");
        }
    }
}
