//! The exhaustive sweep over every combination of the evidence enums, and the Family order over
//! every pair of states (#404). Helpers come from `fix_state_tests.rs`.

use super::tests::{approved, claimed, cnv, findings, recheck, sha, CUR, OLD};
use super::*;
use std::collections::BTreeMap;

// ── Exhaustive sweep ────────────────────────────────────────────────────────────────────────

/// Every value of every evidence enum the state reads, for a Fix of two findings.
fn every_evidence() -> Vec<FixEvidence> {
    let scopes = [Scope::Included, Scope::Excluded];
    let runs = vec![
        RunEvidence::NotStarted,
        RunEvidence::Building,
        RunEvidence::Stopped { reason: "r".into() },
        RunEvidence::Committed { commit: sha(CUR) },
        RunEvidence::Committed { commit: sha("") },
    ];
    let mut rechecks = vec![None, Some(recheck(OLD, &[0, 1]))];
    // Each finding: resolved, still open, moved, not re-checked, both resolved and still open,
    // or not mentioned; with each AI and rules flag.
    for a in 0..6 {
        for b in 0..6 {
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
    let tests = vec![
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
    let reviews = vec![
        ReviewEvidence::NotRun,
        ReviewEvidence::Passed { commit: sha(CUR) },
        ReviewEvidence::Passed { commit: sha(OLD) },
        ReviewEvidence::SentBack { commit: sha(CUR) },
    ];
    let introduced = [vec![], vec!["fp9".to_string()]];
    let approvals = vec![
        ApprovalEvidence::None,
        ApprovalEvidence::Approved { commit: sha(CUR) },
        ApprovalEvidence::Approved { commit: sha(OLD) },
        ApprovalEvidence::ApprovedWithoutVerification { commit: sha(CUR) },
        ApprovalEvidence::ApprovedWithoutVerification { commit: sha(OLD) },
    ];
    let deliveries = vec![
        DeliveryEvidence::NotDelivered,
        DeliveryEvidence::Delivered { commit: sha(CUR) },
        DeliveryEvidence::Merged { commit: sha(CUR) },
        DeliveryEvidence::Delivered { commit: sha(OLD) },
    ];
    let mut all = Vec::new();
    for scope in scopes {
        for run in &runs {
            for recheck in &rechecks {
                for test in &tests {
                    for review in &reviews {
                        for intro in &introduced {
                            for approval in &approvals {
                                for delivery in &deliveries {
                                    all.push(FixEvidence {
                                        scope,
                                        run: run.clone(),
                                        recheck: recheck.clone(),
                                        tests: test.clone(),
                                        review: review.clone(),
                                        introduced: intro.clone(),
                                        approval: approval.clone(),
                                        delivery: delivery.clone(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    all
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
        && e.introduced.is_empty()
        && e.approval == approved()
}

#[test]
fn no_input_without_a_passing_recheck_is_verified_fixed() {
    let all = every_evidence();
    assert!(all.len() > 500_000, "the sweep shrank: {}", all.len());
    let fx = findings(2);
    let mut verified = 0usize;
    let mut each_state: BTreeMap<String, usize> = BTreeMap::new();
    for e in &all {
        let s = fix_state(&fx, e).state;
        let tag = serde_json::to_value(&s).unwrap()["state"]
            .as_str()
            .unwrap()
            .to_string();
        *each_state.entry(tag).or_default() += 1;
        if s.counts_as_fixed() {
            verified += 1;
            assert!(
                passing_recheck_of_every_finding(e) && everything_else_good(e),
                "counted as fixed without full evidence: {s:?} from {e:?}"
            );
        }
        if matches!(
            e.approval,
            ApprovalEvidence::ApprovedWithoutVerification { .. }
        ) {
            assert!(
                !s.counts_as_fixed() && s != FixState::VerifiedFixed,
                "approved without verification counted as fixed: {s:?} from {e:?}"
            );
        }
        if s == FixState::VerifiedFixed {
            assert!(
                !delivered_current(e),
                "a delivery of the current commit was ignored: {e:?}"
            );
        }
    }
    // The converse: full evidence is reached and does count, so the sweep is not vacuous.
    assert!(verified > 0, "nothing reached verified fixed");
    for word in [
        "not_requested",
        "to_do",
        "building",
        "stopped",
        "still_open",
        "could_not_verify",
        "claimed_fixed",
        "awaiting_approval",
        "approved_not_verified",
        "verified_fixed",
        "delivered",
        "merged",
    ] {
        assert!(
            each_state.contains_key(word),
            "the sweep never reached {word}"
        );
    }
}

fn delivered_current(e: &FixEvidence) -> bool {
    match &e.delivery {
        DeliveryEvidence::Delivered { commit } | DeliveryEvidence::Merged { commit } => {
            commit.as_str() == CUR
        }
        DeliveryEvidence::NotDelivered => false,
    }
}

#[test]
fn full_evidence_with_a_current_approval_is_always_verified() {
    let fx = findings(2);
    for e in every_evidence() {
        if passing_recheck_of_every_finding(&e)
            && everything_else_good(&e)
            && e.delivery == DeliveryEvidence::NotDelivered
        {
            assert_eq!(fix_state(&fx, &e).state, FixState::VerifiedFixed, "{e:?}");
        }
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
