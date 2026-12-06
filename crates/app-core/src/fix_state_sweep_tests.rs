//! The exhaustive sweep over every combination of the evidence enums, and the Family order over
//! every pair of states (#404). Helpers come from `fix_state_tests.rs`.

use super::tests::{approved, claimed, cnv, findings, no_new_problems, recheck, sha, CUR, OLD};
use super::*;
use std::collections::BTreeMap;

// ── Exhaustive sweep ────────────────────────────────────────────────────────────────────────

/// Calls `f` with every value of every evidence enum the state reads, for a Fix of two findings
/// (several million inputs, so they are walked, never collected).
fn for_each_evidence(mut f: impl FnMut(&FixEvidence)) {
    let runs = [
        RunEvidence::NotStarted,
        RunEvidence::Building,
        RunEvidence::Stopped { reason: "r".into() },
        RunEvidence::Committed { commit: sha(CUR) },
        RunEvidence::Committed { commit: sha("") },
    ];
    let mut rechecks = vec![None, Some(recheck(OLD, &[0, 1]))];
    // Each finding: resolved, still open, moved, not re-checked, both resolved and still open,
    // both resolved and not re-checked, or not mentioned; with each AI and rules flag.
    for a in 0..7 {
        for b in 0..7 {
            for ai in [false, true] {
                for rules in [false, true] {
                    let mut r = recheck(CUR, &[]);
                    for (i, how) in [(0usize, a), (1usize, b)] {
                        let fp = format!("fp{i}");
                        match how {
                            0 => r.resolved.push(fp),
                            1 => r.still_open.push(fp),
                            2 => {
                                r.still_open.push(fp.clone());
                                r.moved.insert(fp, "src/m.rs".into());
                            }
                            3 => r.not_rechecked.push(fp),
                            4 => {
                                r.resolved.push(fp.clone());
                                r.still_open.push(fp);
                            }
                            5 => {
                                r.resolved.push(fp.clone());
                                r.not_rechecked.push(fp);
                            }
                            _ => {}
                        }
                    }
                    r.ai_incomplete = ai;
                    r.rules_changed = rules;
                    rechecks.push(Some(r));
                }
            }
        }
    }
    let tests = [
        TestEvidence::NotRun,
        TestEvidence::CouldNotRun {
            commit: sha(CUR),
            reason: "r".into(),
        },
        TestEvidence::CouldNotRun {
            commit: sha(OLD),
            reason: "r".into(),
        },
        TestEvidence::Ran {
            commit: sha(CUR),
            newly_failing: vec![],
        },
        TestEvidence::Ran {
            commit: sha(CUR),
            newly_failing: vec!["t".into()],
        },
        TestEvidence::Ran {
            commit: sha(OLD),
            newly_failing: vec![],
        },
        TestEvidence::NoSuite { acknowledged: true },
        TestEvidence::NoSuite {
            acknowledged: false,
        },
    ];
    let reviews = [
        ReviewEvidence::NotRun,
        ReviewEvidence::Passed { commit: sha(CUR) },
        ReviewEvidence::Passed { commit: sha(OLD) },
        ReviewEvidence::SentBack { commit: sha(CUR) },
    ];
    let new_problems = [
        NewProblemsEvidence::NotChecked,
        no_new_problems(),
        NewProblemsEvidence::Checked {
            commit: sha(CUR),
            introduced: vec!["fp9".into()],
        },
        NewProblemsEvidence::Checked {
            commit: sha(OLD),
            introduced: vec![],
        },
    ];
    let approvals = [
        ApprovalEvidence::None,
        ApprovalEvidence::Approved { commit: sha(CUR) },
        ApprovalEvidence::Approved { commit: sha(OLD) },
        ApprovalEvidence::ApprovedWithoutVerification { commit: sha(CUR) },
        ApprovalEvidence::ApprovedWithoutVerification { commit: sha(OLD) },
        ApprovalEvidence::MarkedCouldNotVerify {
            commit: sha(CUR),
            reason: "r".into(),
        },
        ApprovalEvidence::MarkedCouldNotVerify {
            commit: sha(OLD),
            reason: "r".into(),
        },
    ];
    let deliveries = [
        DeliveryEvidence::NotDelivered,
        DeliveryEvidence::Delivered { commit: sha(CUR) },
        DeliveryEvidence::Merged { commit: sha(CUR) },
        DeliveryEvidence::Delivered { commit: sha(OLD) },
    ];
    let mut e = super::tests::good();
    for scope in [Scope::Included, Scope::Excluded] {
        e.scope = scope;
        for run in &runs {
            e.run = run.clone();
            for recheck in &rechecks {
                e.recheck = recheck.clone();
                for test in &tests {
                    e.tests = test.clone();
                    for review in &reviews {
                        e.review = review.clone();
                        for problems in &new_problems {
                            e.new_problems = problems.clone();
                            for approval in &approvals {
                                e.approval = approval.clone();
                                for delivery in &deliveries {
                                    e.delivery = delivery.clone();
                                    f(&e);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Every finding resolved by a re-check of the current commit, with the AI review finished and
/// the rules unchanged; listed nowhere else. Written apart from the implementation.
fn passing_recheck_of_every_finding(e: &FixEvidence) -> bool {
    let Some(r) = &e.recheck else { return false };
    r.to_sha == CUR
        && !r.ai_incomplete
        && !r.rules_changed
        && ["fp0", "fp1"].iter().all(|fp| {
            let fp = fp.to_string();
            r.resolved.contains(&fp)
                && !r.still_open.contains(&fp)
                && !r.not_rechecked.contains(&fp)
                && !r.moved.contains_key(&fp)
        })
}

fn everything_else_good(e: &FixEvidence) -> bool {
    let tests_ok = match &e.tests {
        TestEvidence::Ran {
            commit,
            newly_failing,
        } => commit.as_str() == CUR && newly_failing.is_empty(),
        TestEvidence::NoSuite { acknowledged } => *acknowledged,
        _ => false,
    };
    e.scope == Scope::Included
        && e.run == RunEvidence::Committed { commit: sha(CUR) }
        && tests_ok
        && e.review == ReviewEvidence::Passed { commit: sha(CUR) }
        && e.new_problems == no_new_problems()
        && e.approval == approved()
}

fn delivered_current(e: &FixEvidence) -> bool {
    match &e.delivery {
        DeliveryEvidence::Delivered { commit } | DeliveryEvidence::Merged { commit } => {
            commit.as_str() == CUR
        }
        DeliveryEvidence::NotDelivered => false,
    }
}

/// The state's name, without paying for a serializer on every one of millions of inputs.
fn word(s: &FixState) -> &'static str {
    match s {
        FixState::NotRequested => "not requested",
        FixState::ToDo => "to do",
        FixState::Building => "building",
        FixState::Stopped { .. } => "stopped",
        FixState::StillOpen => "still open",
        FixState::CouldNotVerify { .. } => "could not verify",
        FixState::ClaimedFixed { .. } => "claimed fixed",
        FixState::AwaitingApproval => "awaiting approval",
        FixState::ApprovedNotVerified => "approved not verified",
        FixState::VerifiedFixed => "verified fixed",
        FixState::Delivered { .. } => "delivered",
        FixState::Merged { .. } => "merged",
    }
}

#[test]
fn no_input_without_a_passing_recheck_is_verified_fixed() {
    let fx = findings(2);
    let mut inputs = 0usize;
    let mut verified = 0usize;
    let mut each_state: BTreeMap<&'static str, usize> = BTreeMap::new();
    for_each_evidence(|e| {
        inputs += 1;
        let s = fix_state(&fx, e).state;
        *each_state.entry(word(&s)).or_default() += 1;
        let full = passing_recheck_of_every_finding(e) && everything_else_good(e);
        if s.counts_as_fixed() {
            verified += 1;
            assert!(
                full,
                "counted as fixed without full evidence: {s:?} from {e:?}"
            );
        }
        // The converse: full evidence with a current approval is always verified fixed.
        if full && e.delivery == DeliveryEvidence::NotDelivered {
            assert_eq!(s, FixState::VerifiedFixed, "{e:?}");
        }
        if matches!(
            e.approval,
            ApprovalEvidence::ApprovedWithoutVerification { .. }
                | ApprovalEvidence::MarkedCouldNotVerify { .. }
        ) {
            assert!(
                !s.counts_as_fixed(),
                "an owner decision without verification counted as fixed: {s:?} from {e:?}"
            );
        }
        if s == FixState::VerifiedFixed {
            assert!(
                !delivered_current(e),
                "a delivery of the current commit was ignored: {e:?}"
            );
        }
    });
    assert!(inputs > 5_000_000, "the sweep shrank: {inputs}");
    assert!(verified > 0, "nothing reached verified fixed");
    for w in [
        "not requested",
        "to do",
        "building",
        "stopped",
        "still open",
        "could not verify",
        "claimed fixed",
        "awaiting approval",
        "approved not verified",
        "verified fixed",
        "delivered",
        "merged",
    ] {
        assert!(each_state.contains_key(w), "the sweep never reached {w}");
    }
}

// ── Family order ────────────────────────────────────────────────────────────────────────────

/// Every state, least advanced first: the order the module docs state, written out again here.
fn the_order() -> Vec<FixState> {
    vec![
        FixState::Stopped { reason: "r".into() },
        FixState::ToDo,
        FixState::Building,
        FixState::StillOpen,
        claimed(vec![Hold::NoReCheck, Hold::ReviewSentBack]),
        cnv(vec![CouldNotVerify::RulesChanged]),
        claimed(vec![Hold::NoReCheck]),
        FixState::AwaitingApproval,
        FixState::ApprovedNotVerified,
        FixState::Delivered { verified: false },
        FixState::Merged { verified: false },
        FixState::VerifiedFixed,
        FixState::Delivered { verified: true },
        FixState::Merged { verified: true },
        FixState::NotRequested,
    ]
}

#[test]
fn the_least_advanced_fix_decides_over_every_pair() {
    let order = the_order();
    for (i, a) in order.iter().enumerate() {
        for (j, b) in order.iter().enumerate() {
            let want = if i <= j { a } else { b };
            assert_eq!(
                family_state(&[a.clone(), b.clone()]).as_ref(),
                Some(want),
                "{a:?} with {b:?}"
            );
        }
    }
}

#[test]
fn a_family_counts_as_fixed_only_when_every_requested_fix_does() {
    let order = the_order();
    for a in &order {
        for b in &order {
            let fam = family_state(&[a.clone(), b.clone()]).unwrap();
            let requested: Vec<&FixState> = [a, b]
                .into_iter()
                .filter(|s| **s != FixState::NotRequested)
                .collect();
            let want = !requested.is_empty() && requested.iter().all(|s| s.counts_as_fixed());
            assert_eq!(fam.counts_as_fixed(), want, "{a:?} with {b:?}");
        }
    }
}

#[test]
fn family_edges() {
    assert_eq!(family_state(&[]), None);
    assert_eq!(
        family_state(&[FixState::Building]),
        Some(FixState::Building)
    );
    assert_eq!(
        family_state(&[FixState::NotRequested, FixState::NotRequested]),
        Some(FixState::NotRequested)
    );
    // Same rank: the first decides, payload included.
    let a = FixState::Stopped { reason: "a".into() };
    let b = FixState::Stopped { reason: "b".into() };
    assert_eq!(family_state(&[a.clone(), b.clone()]), Some(a.clone()));
    assert_eq!(family_state(&[b.clone(), a]), Some(b));
    // A known failure is never hidden behind a Fix that is only missing evidence.
    let failing = claimed(vec![Hold::NewlyFailingTests {
        tests: vec!["t".into()],
    }]);
    assert_eq!(
        family_state(&[claimed(vec![Hold::NoReCheck]), failing.clone()]),
        Some(failing.clone())
    );
    assert_eq!(
        family_state(&[cnv(vec![CouldNotVerify::RulesChanged]), failing.clone()]),
        Some(failing)
    );
    // Three Fixes: the least advanced is found wherever it sits.
    assert_eq!(
        family_state(&[
            FixState::VerifiedFixed,
            FixState::AwaitingApproval,
            FixState::StillOpen
        ]),
        Some(FixState::StillOpen)
    );
}
