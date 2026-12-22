//! Tests for the pure half of the pair check (#669). Made-up commits only.

use std::collections::BTreeSet;

use super::*;

fn sha(n: usize) -> CommitSha {
    CommitSha::new(format!("{n:040x}"))
}

fn id(n: usize) -> FamilyId {
    FamilyId::at(n)
}

fn files(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|p| p.to_string()).collect()
}

fn merged(tree: &str) -> TrialEnd {
    TrialEnd::Merged {
        tree: tree.to_string(),
    }
}

fn conflict(paths: &[&str]) -> TrialEnd {
    TrialEnd::Conflict {
        paths: paths.iter().map(|p| p.to_string()).collect(),
    }
}

const BASE: usize = 0xba5e;

/// The heads of Families 1 to `count`, each at the commit of its number.
fn heads(count: usize) -> Vec<FamilyHead> {
    (1..=count)
        .map(|n| FamilyHead {
            family: id(n),
            commit: sha(n),
        })
        .collect()
}

/// A report over `count` Families, clean except for `pairs`.
fn report(count: usize, pairs: &[(usize, usize, PairOutcome)]) -> PairCheckReport {
    let mut checked = Vec::new();
    for first in 1..=count {
        for second in first + 1..=count {
            let outcome = pairs
                .iter()
                .find(|(a, b, _)| (*a, *b) == (first, second))
                .map_or(PairOutcome::Clean, |(_, _, outcome)| outcome.clone());
            checked.push(CheckedPair {
                first: id(first),
                second: id(second),
                outcome,
            });
        }
    }
    PairCheckReport {
        repository: "acme/api".to_string(),
        base: sha(BASE),
        families: heads(count)
            .into_iter()
            .map(|head| CheckedFamily {
                family: head.family,
                commit: head.commit,
                against_base: AgainstBase::Clean,
            })
            .collect(),
        pairs: checked,
    }
}

fn in_cart() -> PairOutcome {
    PairOutcome::Conflict {
        paths: vec!["src/cart.ts".to_string()],
    }
}

/// The refusal of `family` with nothing moved since `report`.
fn refusal(report: &PairCheckReport, family: usize, delivered: &[usize]) -> Option<String> {
    report
        .delivery_refusal(
            &id(family),
            &sha(BASE),
            &heads(report.families.len()),
            &delivered.iter().map(|n| id(*n)).collect(),
        )
        .map(|refusal| refusal.to_string())
}

// ---- One pair ----

#[test]
fn a_pair_is_clean_when_both_orders_give_the_same_files_and_no_file_is_shared() {
    assert_eq!(
        judge_pair(
            &merged("t"),
            &merged("t"),
            &files(&["src/a.ts"]),
            &files(&["src/b.ts"])
        ),
        PairOutcome::Clean
    );
}

#[test]
fn a_conflict_in_either_order_is_a_conflict_with_every_file_named_once() {
    let none = files(&[]);
    assert_eq!(
        judge_pair(&conflict(&["b", "a"]), &conflict(&["c", "a"]), &none, &none),
        PairOutcome::Conflict {
            paths: vec!["a".to_string(), "b".to_string(), "c".to_string()]
        }
    );
    for (one, two) in [
        (conflict(&["a"]), merged("t")),
        (merged("t"), conflict(&["a"])),
    ] {
        assert_eq!(
            judge_pair(&one, &two, &none, &none),
            PairOutcome::Conflict {
                paths: vec!["a".to_string()]
            }
        );
    }
}

#[test]
fn two_edits_of_one_file_are_not_clean_even_when_they_merge() {
    assert_eq!(
        judge_pair(
            &merged("t"),
            &merged("t"),
            &files(&["src/a.ts", "src/z.ts", "src/both.ts"]),
            &files(&["src/both.ts", "src/b.ts", "src/z.ts"])
        ),
        PairOutcome::SameFiles {
            paths: vec!["src/both.ts".to_string(), "src/z.ts".to_string()]
        }
    );
}

#[test]
fn two_orders_that_give_different_files_are_not_clean() {
    assert_eq!(
        judge_pair(&merged("t"), &merged("u"), &files(&["a"]), &files(&["b"])),
        PairOutcome::OrderMatters
    );
}

// ---- The column ----

#[test]
fn the_column_reads_yes_only_for_a_family_clean_with_the_base_and_every_other() {
    let mut report = report(
        5,
        &[
            (1, 4, in_cart()),
            (
                2,
                4,
                PairOutcome::SameFiles {
                    paths: vec!["src/a.ts".to_string(), "src/b.ts".to_string()],
                },
            ),
        ],
    );
    assert_eq!(report.merges_cleanly(&id(1)), "Conflicts with F-4");
    assert_eq!(
        report.merges_cleanly(&id(2)),
        "Changes the same files as F-4"
    );
    assert_eq!(report.merges_cleanly(&id(3)), "Yes");
    assert_eq!(
        report.merges_cleanly(&id(4)),
        "Conflicts with F-1. Changes the same files as F-2"
    );

    report.families[4].against_base = AgainstBase::OutOfDate {
        paths: vec!["src/e.ts".to_string()],
    };
    report.pairs[3].outcome = PairOutcome::NotTried;
    assert_eq!(
        report.merges_cleanly(&id(5)),
        "Out of date: the client's base moved."
    );
    assert_eq!(
        report.merges_cleanly(&id(3)),
        "Yes",
        "a Family that is run again says nothing about the others"
    );
    assert_eq!(report.merges_cleanly(&id(9)), "Not checked");
}

#[test]
fn the_column_never_reads_yes_for_a_check_that_could_not_run() {
    let mut report = report(2, &[]);
    report.pairs[0].outcome = PairOutcome::CouldNotCheck {
        reason: "git did not answer".to_string(),
    };
    assert_eq!(
        report.merges_cleanly(&id(2)),
        "Could not check with F-1: git did not answer"
    );
    report.pairs[0].outcome = PairOutcome::OrderMatters;
    assert_eq!(report.merges_cleanly(&id(1)), "Merge order matters with F-2");
    report.families[0].against_base = AgainstBase::CouldNotCheck {
        reason: "no such commit".to_string(),
    };
    assert_eq!(
        report.merges_cleanly(&id(1)),
        "Could not check: no such commit"
    );
}

#[test]
fn a_pair_missing_from_the_report_is_not_clean() {
    let mut report = report(3, &[]);
    report.pairs.remove(1);
    assert_eq!(
        report.merges_cleanly(&id(1)),
        "Could not check with F-3: this pair was not checked"
    );
    assert_eq!(report.merges_cleanly(&id(2)), "Yes");
    assert!(!report.is_clean());
    assert_eq!(
        refusal(&report, 3, &[]).as_deref(),
        Some("Not delivered: could not check with F-1: this pair was not checked.")
    );
}

// ---- Delivery ----

#[test]
fn a_clean_report_refuses_nothing() {
    let report = report(3, &[]);
    assert!(report.is_clean());
    for family in 1..=3 {
        assert_eq!(refusal(&report, family, &[]), None);
        assert_eq!(refusal(&report, family, &[1, 2, 3]), None);
    }
}

#[test]
fn a_conflicting_pair_is_refused_naming_the_pair_and_the_rest_can_go() {
    let report = report(5, &[(2, 4, in_cart())]);
    assert!(!report.is_clean());
    for family in [1, 2, 3, 5] {
        assert_eq!(refusal(&report, family, &[]), None, "F-{family}");
    }
    assert_eq!(
        refusal(&report, 4, &[]).as_deref(),
        Some("Not delivered: conflicts with F-2 when merged after it (src/cart.ts).")
    );
    let row = report
        .delivery_refusal(&id(4), &sha(BASE), &heads(5), &BTreeSet::new())
        .unwrap()
        .row();
    assert_eq!(row, "Conflicts with F-2 when merged after it.");
}

#[test]
fn the_earlier_family_is_refused_once_the_later_one_is_delivered() {
    let report = report(4, &[(2, 4, in_cart())]);
    assert_eq!(
        refusal(&report, 2, &[4]).as_deref(),
        Some("Not delivered: conflicts with F-4 when merged after it (src/cart.ts).")
    );
    assert_eq!(refusal(&report, 2, &[1, 3]), None);
}

#[test]
fn every_way_a_pair_is_not_clean_refuses_the_later_family() {
    let cases = [
        (
            PairOutcome::SameFiles {
                paths: vec!["a.ts".to_string(), "b.ts".to_string()],
            },
            "Changes the same files as F-1.",
            "Not delivered: changes the same files as F-1 (a.ts, b.ts).",
        ),
        (
            PairOutcome::OrderMatters,
            "Merge order matters with F-1.",
            "Not delivered: merge order matters with F-1.",
        ),
        (
            PairOutcome::CouldNotCheck {
                reason: "git did not answer".to_string(),
            },
            "Could not check with F-1: git did not answer.",
            "Not delivered: could not check with F-1: git did not answer.",
        ),
        (
            // `NotTried` only ever stands beside a Family that is out of date. Here none is.
            PairOutcome::NotTried,
            "Could not check with F-1: this pair was not checked.",
            "Not delivered: could not check with F-1: this pair was not checked.",
        ),
    ];
    for (outcome, row, text) in cases {
        let report = report(2, &[(1, 2, outcome)]);
        let refused = report
            .delivery_refusal(&id(2), &sha(BASE), &heads(2), &BTreeSet::new())
            .expect(row);
        assert_eq!(refused.row(), row);
        assert_eq!(refused.to_string(), text);
        assert_eq!(refusal(&report, 1, &[]), None, "{row}");
        assert!(!report.is_clean(), "{row}");
    }
}

#[test]
fn a_family_out_of_date_is_refused_and_stops_no_other() {
    let mut report = report(3, &[(1, 2, PairOutcome::NotTried), (2, 3, PairOutcome::NotTried)]);
    report.families[1].against_base = AgainstBase::OutOfDate {
        paths: vec!["src/b.ts".to_string()],
    };

    assert_eq!(report.out_of_date(), vec![id(2)]);
    assert!(!report.is_clean());
    assert_eq!(refusal(&report, 1, &[2]), None);
    assert_eq!(refusal(&report, 3, &[2]), None);
    assert_eq!(
        refusal(&report, 2, &[]).as_deref(),
        Some("Not delivered: the client's base moved and it no longer merges (src/b.ts).")
    );
    let row = report
        .delivery_refusal(&id(2), &sha(BASE), &heads(3), &BTreeSet::new())
        .unwrap()
        .row();
    assert_eq!(row, "Out of date: the client's base moved.");
}

#[test]
fn a_check_that_could_not_run_refuses_every_family() {
    let report = PairCheckReport::could_not_run("acme/api", sha(BASE), &heads(3), "git is missing");

    assert_eq!(report.families.len(), 3);
    assert_eq!(report.pairs.len(), 3);
    assert!(!report.is_clean());
    assert!(report.out_of_date().is_empty(), "nothing to run again");
    for family in 1..=3 {
        assert_eq!(
            refusal(&report, family, &[]).as_deref(),
            Some("Not delivered: could not check: git is missing.")
        );
        assert_eq!(
            report.merges_cleanly(&id(family)),
            "Could not check: git is missing"
        );
    }
}

#[test]
fn a_report_of_another_base_or_another_commit_refuses_every_delivery() {
    let report = report(2, &[]);
    let old = Some("Not delivered: something changed since the last check. Check again.".to_string());
    let ask = |base: &CommitSha, heads: &[FamilyHead]| {
        report
            .delivery_refusal(&id(1), base, heads, &BTreeSet::new())
            .map(|refusal| refusal.to_string())
    };

    assert_eq!(ask(&sha(BASE), &heads(2)), None);
    assert_eq!(ask(&sha(1), &heads(2)), old, "the base moved");
    let mut moved = heads(2);
    moved[1].commit = sha(9);
    assert_eq!(ask(&sha(BASE), &moved), old, "another Family moved");
    assert_eq!(ask(&sha(BASE), &heads(3)), old, "a Family is new");
    assert_eq!(ask(&sha(BASE), &heads(1)), old, "a Family is gone");
    let mut swapped = heads(2);
    swapped.reverse();
    assert_eq!(ask(&sha(BASE), &swapped), None, "the order says nothing");
    // An unknown commit never counts as the one checked.
    let mut unknown = report.clone();
    unknown.base = CommitSha::new("");
    assert!(unknown
        .delivery_refusal(&id(1), &CommitSha::new(""), &heads(2), &BTreeSet::new())
        .is_some());
}

#[test]
fn a_family_the_report_does_not_hold_is_refused() {
    let report = report(2, &[]);
    assert_eq!(
        report
            .delivery_refusal(&id(7), &sha(BASE), &heads(2), &BTreeSet::new())
            .map(|r| r.to_string())
            .as_deref(),
        Some("Not delivered: it was not checked.")
    );
}

/// Whatever the pairs say, the Families that may go are clean with each other and with every
/// delivered one that is not out of date.
#[test]
fn the_families_that_may_go_are_clean_with_each_other_over_every_report_of_four() {
    let outcomes = [
        PairOutcome::Clean,
        in_cart(),
        PairOutcome::SameFiles {
            paths: vec!["a".to_string()],
        },
    ];
    for code in 0..3_usize.pow(6) {
        for delivered_code in 0..16_usize {
            let mut left = code;
            let mut checked = report(4, &[]);
            for pair in &mut checked.pairs {
                pair.outcome = outcomes[left % 3].clone();
                left /= 3;
            }
            let delivered: BTreeSet<FamilyId> = (1..=4)
                .filter(|n| delivered_code & (1 << (n - 1)) != 0)
                .map(id)
                .collect();
            let goes = |family: &FamilyId| {
                checked
                    .delivery_refusal(family, &sha(BASE), &heads(4), &delivered)
                    .is_none()
            };
            for pair in &checked.pairs {
                if pair.outcome == PairOutcome::Clean {
                    continue;
                }
                let (first_new, second_new) = (
                    !delivered.contains(&pair.first),
                    !delivered.contains(&pair.second),
                );
                // A new Family never joins an open or outgoing one it is not clean with.
                assert!(
                    !((first_new || second_new) && goes(&pair.first) && goes(&pair.second)),
                    "{checked:?} {delivered:?}"
                );
                if first_new && !second_new {
                    assert!(!goes(&pair.first), "{checked:?} {delivered:?}");
                }
                if second_new {
                    assert!(!goes(&pair.second), "{checked:?} {delivered:?}");
                }
            }
        }
    }
}
