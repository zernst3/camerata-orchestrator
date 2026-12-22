//! Tests for the Fix state function (#404): one row per rule, the per-finding breakdown and the
//! output shape. The exhaustive sweep and the Unit of Work order are in `fix_state_sweep_tests.rs`,
//! which shares the helpers marked `pub(super)` here.

use super::*;
use std::collections::BTreeMap;

pub(super) const CUR: &str = "cccccccccccccccccccccccccccccccccccccccc";
pub(super) const OLD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

pub(super) fn sha(s: &str) -> CommitSha {
    CommitSha::new(s)
}

pub(super) fn findings(n: usize) -> Vec<SourceFinding> {
    (0..n)
        .map(|i| SourceFinding {
            key: format!("k{i}"),
            fingerprint: format!("fp{i}"),
            repo: "acme/api".into(),
            path: format!("src/f{i}.rs"),
            rule_id: "A-1".into(),
            ..SourceFinding::default()
        })
        .collect()
}

fn fps(ids: &[usize]) -> Vec<String> {
    ids.iter().map(|i| format!("fp{i}")).collect()
}

/// A re-check of `to` that resolved every finding in `resolved`.
pub(super) fn recheck(to: &str, resolved: &[usize]) -> RetestEvidence {
    RetestEvidence {
        inspection_id: "d1".into(),
        from_sha: OLD.into(),
        to_sha: to.into(),
        resolved: fps(resolved),
        ..RetestEvidence::default()
    }
}

/// All three findings resolved, tests clean, review passed, no new problem, no approval.
pub(super) fn good() -> FixEvidence {
    FixEvidence {
        scope: Scope::Included,
        run: RunEvidence::Committed { commit: sha(CUR) },
        recheck: Some(recheck(CUR, &[0, 1, 2])),
        tests: TestEvidence::Ran {
            commit: sha(CUR),
            newly_failing: vec![],
        },
        review: ReviewEvidence::Passed { commit: sha(CUR) },
        new_problems: no_new_problems(),
        approval: ApprovalEvidence::None,
        delivery: DeliveryEvidence::NotDelivered,
    }
}

fn with(f: impl FnOnce(&mut FixEvidence)) -> FixEvidence {
    let mut e = good();
    f(&mut e);
    e
}

pub(super) fn no_new_problems() -> NewProblemsEvidence {
    NewProblemsEvidence::Checked {
        commit: sha(CUR),
        introduced: vec![],
    }
}

fn problems(introduced: &[&str]) -> NewProblemsEvidence {
    NewProblemsEvidence::Checked {
        commit: sha(CUR),
        introduced: introduced.iter().map(|s| s.to_string()).collect(),
    }
}

pub(super) fn approved() -> ApprovalEvidence {
    ApprovalEvidence::Approved { commit: sha(CUR) }
}

pub(super) fn claimed(holds: Vec<Hold>) -> FixState {
    FixState::ClaimedFixed { holds }
}

pub(super) fn cnv(reasons: Vec<CouldNotVerify>) -> FixState {
    FixState::CouldNotVerify { reasons }
}

fn state(e: &FixEvidence) -> FixState {
    fix_state(&findings(3), e).state
}

#[test]
fn every_rule_gives_its_state() {
    use CouldNotVerify as R;
    let rows: Vec<(&str, FixEvidence, FixState)> =
        vec![
        // Acceptance criteria of #404.
        (
            "a commit and no re-check is claimed fixed",
            with(|e| e.recheck = None),
            claimed(vec![Hold::NoReCheck]),
        ),
        (
            "an unfinished AI review is could not verify, naming it",
            with(|e| {
                let mut r = recheck(CUR, &[0, 1]);
                r.not_rechecked = fps(&[2]);
                r.ai_incomplete = true;
                e.recheck = Some(r);
            }),
            cnv(vec![R::AiReviewIncomplete]),
        ),
        (
            "an unfinished AI review is could not verify even when every finding reads resolved",
            with(|e| {
                let mut r = recheck(CUR, &[0, 1, 2]);
                r.ai_incomplete = true;
                e.recheck = Some(r);
                e.approval = approved();
            }),
            cnv(vec![R::AiReviewIncomplete]),
        ),
        (
            "a finding that only moved is still open",
            with(|e| {
                let mut r = recheck(CUR, &[0, 1]);
                r.still_open = fps(&[2]);
                r.moved = BTreeMap::from([("fp2".into(), "src/renamed.rs".into())]);
                e.recheck = Some(r);
            }),
            FixState::StillOpen,
        ),
        (
            "tests that could not run are could not verify",
            with(|e| {
                e.tests = TestEvidence::CouldNotRun {
                    commit: sha(CUR),
                    reason: "container tool missing".into(),
                }
            }),
            cnv(vec![R::TestsCouldNotRun {
                detail: "container tool missing".into(),
            }]),
        ),
        (
            "no suite and no acknowledgement is could not verify",
            with(|e| e.tests = TestEvidence::NoSuite { acknowledged: false }),
            cnv(vec![R::NoSuiteNotAcknowledged]),
        ),
        (
            "a newly failing test holds it at claimed fixed",
            with(|e| {
                e.tests = TestEvidence::Ran {
                    commit: sha(CUR),
                    newly_failing: vec!["cart::total".into()],
                };
                e.approval = approved();
            }),
            claimed(vec![Hold::NewlyFailingTests {
                tests: vec!["cart::total".into()],
            }]),
        ),
        (
            "complete good evidence awaits approval",
            good(),
            FixState::AwaitingApproval,
        ),
        (
            "an approval of the current commit on good evidence is verified fixed",
            with(|e| e.approval = approved()),
            FixState::VerifiedFixed,
        ),
        // #407 and A3.
        (
            "an approval for an earlier commit is void",
            with(|e| e.approval = ApprovalEvidence::Approved { commit: sha(OLD) }),
            claimed(vec![Hold::ApprovalVoid {
                approved_commit: sha(OLD),
            }]),
        ),
        (
            "an approval without verification for an earlier commit is void too",
            with(|e| {
                e.approval = ApprovalEvidence::ApprovedWithoutVerification { commit: sha(OLD) }
            }),
            claimed(vec![Hold::ApprovalVoid {
                approved_commit: sha(OLD),
            }]),
        ),
        (
            "approved without verification on missing evidence",
            with(|e| {
                e.recheck = None;
                e.tests = TestEvidence::NotRun;
                e.approval = ApprovalEvidence::ApprovedWithoutVerification { commit: sha(CUR) };
            }),
            FixState::ApprovedNotVerified,
        ),
        (
            "approved without verification stays so on complete evidence",
            with(|e| {
                e.approval = ApprovalEvidence::ApprovedWithoutVerification { commit: sha(CUR) }
            }),
            FixState::ApprovedNotVerified,
        ),
        (
            "approved without verification over could-not-verify evidence",
            with(|e| {
                e.tests = TestEvidence::NoSuite { acknowledged: false };
                e.approval = ApprovalEvidence::ApprovedWithoutVerification { commit: sha(CUR) };
            }),
            FixState::ApprovedNotVerified,
        ),
        (
            "a still open finding beats an approval without verification",
            with(|e| {
                let mut r = recheck(CUR, &[0, 1]);
                r.still_open = fps(&[2]);
                e.recheck = Some(r);
                e.approval = ApprovalEvidence::ApprovedWithoutVerification { commit: sha(CUR) };
            }),
            FixState::StillOpen,
        ),
        (
            "a known failure beats an approval without verification",
            with(|e| {
                e.review = ReviewEvidence::SentBack { commit: sha(CUR) };
                e.approval = ApprovalEvidence::ApprovedWithoutVerification { commit: sha(CUR) };
            }),
            claimed(vec![Hold::ReviewSentBack]),
        ),
        (
            "an approval does not hide evidence that cannot verify",
            with(|e| {
                let mut r = recheck(CUR, &[0, 1, 2]);
                r.rules_changed = true;
                e.recheck = Some(r);
                e.approval = approved();
            }),
            cnv(vec![R::RulesChanged]),
        ),
        // Scope and the run.
        (
            "excluded scope is not requested",
            with(|e| {
                e.scope = Scope::Excluded;
                e.approval = approved();
            }),
            FixState::NotRequested,
        ),
        (
            "excluded scope is not requested even before a run",
            with(|e| {
                e.scope = Scope::Excluded;
                e.run = RunEvidence::NotStarted;
            }),
            FixState::NotRequested,
        ),
        (
            "not started is to do",
            with(|e| e.run = RunEvidence::NotStarted),
            FixState::ToDo,
        ),
        (
            "a running builder is building",
            with(|e| e.run = RunEvidence::Building),
            FixState::Building,
        ),
        (
            "a stopped run is stopped with its reason",
            with(|e| {
                e.run = RunEvidence::Stopped {
                    reason: "engagement budget reached".into(),
                }
            }),
            FixState::Stopped {
                reason: "engagement budget reached".into(),
            },
        ),
        // The re-check.
        (
            "an unchanged rule selection is required",
            with(|e| {
                let mut r = recheck(CUR, &[0, 1, 2]);
                r.rules_changed = true;
                e.recheck = Some(r);
            }),
            cnv(vec![R::RulesChanged]),
        ),
        (
            "a repository the re-check did not cover is could not verify",
            with(|e| {
                let mut r = recheck(CUR, &[0, 1]);
                r.not_rechecked = fps(&[2]);
                e.recheck = Some(r);
            }),
            cnv(vec![R::RepositoryNotReChecked]),
        ),
        (
            "a finding the re-check does not mention is not re-checked",
            with(|e| e.recheck = Some(recheck(CUR, &[0, 1]))),
            cnv(vec![R::RepositoryNotReChecked]),
        ),
        (
            "a re-check of an earlier commit is missing",
            with(|e| e.recheck = Some(recheck(OLD, &[0, 1, 2]))),
            claimed(vec![Hold::NoReCheck]),
        ),
        (
            "a finding both resolved and still open is still open",
            with(|e| {
                let mut r = recheck(CUR, &[0, 1, 2]);
                r.still_open = fps(&[1]);
                e.recheck = Some(r);
            }),
            FixState::StillOpen,
        ),
        (
            "a finding both resolved and not re-checked is not resolved",
            with(|e| {
                let mut r = recheck(CUR, &[0, 1, 2]);
                r.not_rechecked = fps(&[1]);
                e.recheck = Some(r);
            }),
            cnv(vec![R::RepositoryNotReChecked]),
        ),
        // Tests and review.
        (
            "tests not run are missing",
            with(|e| e.tests = TestEvidence::NotRun),
            claimed(vec![Hold::NoTestRun]),
        ),
        (
            "a test run of an earlier commit is missing",
            with(|e| {
                e.tests = TestEvidence::Ran {
                    commit: sha(OLD),
                    newly_failing: vec![],
                }
            }),
            claimed(vec![Hold::NoTestRun]),
        ),
        (
            "tests that could not run on an earlier commit are missing",
            with(|e| {
                e.tests = TestEvidence::CouldNotRun {
                    commit: sha(OLD),
                    reason: "x".into(),
                }
            }),
            claimed(vec![Hold::NoTestRun]),
        ),
        (
            "an old failing run does not hold the current commit back as failing",
            with(|e| {
                e.tests = TestEvidence::Ran {
                    commit: sha(OLD),
                    newly_failing: vec!["t".into()],
                }
            }),
            claimed(vec![Hold::NoTestRun]),
        ),
        (
            "no review is missing",
            with(|e| e.review = ReviewEvidence::NotRun),
            claimed(vec![Hold::NoReview]),
        ),
        (
            "a review of an earlier commit is missing",
            with(|e| e.review = ReviewEvidence::Passed { commit: sha(OLD) }),
            claimed(vec![Hold::NoReview]),
        ),
        (
            "a review that sent an earlier commit back is missing, not failing",
            with(|e| e.review = ReviewEvidence::SentBack { commit: sha(OLD) }),
            claimed(vec![Hold::NoReview]),
        ),
        (
            "a review that sent the change back holds it",
            with(|e| e.review = ReviewEvidence::SentBack { commit: sha(CUR) }),
            claimed(vec![Hold::ReviewSentBack]),
        ),
        (
            "a new problem holds it",
            with(|e| {
                e.new_problems = problems(&["fp9"]);
                e.approval = approved();
            }),
            claimed(vec![Hold::NewProblems {
                fingerprints: vec!["fp9".into()],
            }]),
        ),
        // New problems: the check names its commit like every other piece of evidence.
        (
            "no check for new problems is missing",
            with(|e| {
                e.new_problems = NewProblemsEvidence::NotChecked;
                e.approval = approved();
            }),
            claimed(vec![Hold::NoNewProblemCheck]),
        ),
        (
            "a clean new-problem check of an earlier commit is missing",
            with(|e| {
                e.new_problems = NewProblemsEvidence::Checked {
                    commit: sha(OLD),
                    introduced: vec![],
                };
                e.approval = approved();
            }),
            claimed(vec![Hold::NoNewProblemCheck]),
        ),
        (
            "new problems found on an earlier commit are missing, not failing",
            with(|e| {
                e.new_problems = NewProblemsEvidence::Checked {
                    commit: sha(OLD),
                    introduced: vec!["fp9".into()],
                };
            }),
            claimed(vec![Hold::NoNewProblemCheck]),
        ),
        // The owner's Mark could not verify (#407).
        (
            "the owner's mark on the current commit is could not verify with the reason",
            with(|e| {
                e.approval = ApprovalEvidence::MarkedCouldNotVerify {
                    commit: sha(CUR),
                    reason: "the client's staging is down".into(),
                }
            }),
            cnv(vec![R::MarkedByOwner {
                detail: "the client's staging is down".into(),
            }]),
        ),
        (
            "the owner's mark comes after the evidence reasons",
            with(|e| {
                e.recheck = None;
                e.tests = TestEvidence::NoSuite { acknowledged: false };
                e.approval = ApprovalEvidence::MarkedCouldNotVerify {
                    commit: sha(CUR),
                    reason: "r".into(),
                };
            }),
            cnv(vec![
                R::NoSuiteNotAcknowledged,
                R::MarkedByOwner { detail: "r".into() },
            ]),
        ),
        (
            "a still open finding beats the owner's mark",
            with(|e| {
                let mut r = recheck(CUR, &[0, 1]);
                r.still_open = fps(&[2]);
                e.recheck = Some(r);
                e.approval = ApprovalEvidence::MarkedCouldNotVerify {
                    commit: sha(CUR),
                    reason: "r".into(),
                };
            }),
            FixState::StillOpen,
        ),
        (
            "a known failure beats the owner's mark",
            with(|e| {
                e.review = ReviewEvidence::SentBack { commit: sha(CUR) };
                e.approval = ApprovalEvidence::MarkedCouldNotVerify {
                    commit: sha(CUR),
                    reason: "r".into(),
                };
            }),
            claimed(vec![Hold::ReviewSentBack]),
        ),
        (
            "the owner's mark on an earlier commit no longer applies",
            with(|e| {
                e.approval = ApprovalEvidence::MarkedCouldNotVerify {
                    commit: sha(OLD),
                    reason: "r".into(),
                }
            }),
            FixState::AwaitingApproval,
        ),
        // Combinations: every reason, every hold, in a fixed order.
        (
            "every could-not-verify reason is named, in order",
            with(|e| {
                let mut r = recheck(CUR, &[0, 1]);
                r.not_rechecked = fps(&[2]);
                r.ai_incomplete = true;
                r.rules_changed = true;
                e.recheck = Some(r);
                e.tests = TestEvidence::CouldNotRun {
                    commit: sha(CUR),
                    reason: "r".into(),
                };
            }),
            cnv(vec![
                R::AiReviewIncomplete,
                R::RulesChanged,
                R::TestsCouldNotRun { detail: "r".into() },
            ]),
        ),
        (
            "an uncovered repository and changed rules are both named",
            with(|e| {
                let mut r = recheck(CUR, &[0, 1]);
                r.not_rechecked = fps(&[2]);
                r.rules_changed = true;
                e.recheck = Some(r);
                e.tests = TestEvidence::NoSuite { acknowledged: false };
            }),
            cnv(vec![
                R::RulesChanged,
                R::RepositoryNotReChecked,
                R::NoSuiteNotAcknowledged,
            ]),
        ),
        (
            "every missing piece is named, in order",
            with(|e| {
                e.recheck = None;
                e.tests = TestEvidence::NotRun;
                e.review = ReviewEvidence::NotRun;
                e.approval = ApprovalEvidence::Approved { commit: sha(OLD) };
            }),
            claimed(vec![
                Hold::NoReCheck,
                Hold::NoTestRun,
                Hold::NoReview,
                Hold::ApprovalVoid {
                    approved_commit: sha(OLD),
                },
            ]),
        ),
        (
            "a failure is named with what is still missing",
            with(|e| {
                e.recheck = None;
                e.tests = TestEvidence::Ran {
                    commit: sha(CUR),
                    newly_failing: vec!["t".into()],
                };
                e.review = ReviewEvidence::SentBack { commit: sha(CUR) };
                e.new_problems = problems(&["fp9"]);
            }),
            claimed(vec![
                Hold::NoReCheck,
                Hold::NewlyFailingTests {
                    tests: vec!["t".into()],
                },
                Hold::ReviewSentBack,
                Hold::NewProblems {
                    fingerprints: vec!["fp9".into()],
                },
            ]),
        ),
        (
            "a failure beats evidence that cannot verify",
            with(|e| {
                let mut r = recheck(CUR, &[0, 1]);
                r.not_rechecked = fps(&[2]);
                r.ai_incomplete = true;
                e.recheck = Some(r);
                e.new_problems = problems(&["fp9"]);
            }),
            claimed(vec![Hold::NewProblems {
                fingerprints: vec!["fp9".into()],
            }]),
        ),
        (
            "missing evidence does not hide evidence that cannot verify",
            with(|e| {
                e.review = ReviewEvidence::NotRun;
                e.tests = TestEvidence::NoSuite { acknowledged: false };
            }),
            cnv(vec![R::NoSuiteNotAcknowledged]),
        ),
        (
            "an unknown commit matches no evidence",
            with(|e| {
                e.run = RunEvidence::Committed { commit: sha("") };
                e.recheck = Some(recheck("", &[0, 1, 2]));
                e.tests = TestEvidence::Ran {
                    commit: sha(""),
                    newly_failing: vec![],
                };
                e.review = ReviewEvidence::Passed { commit: sha("") };
                e.new_problems = NewProblemsEvidence::Checked {
                    commit: sha(""),
                    introduced: vec![],
                };
                e.approval = ApprovalEvidence::Approved { commit: sha("") };
                e.delivery = DeliveryEvidence::Delivered { commit: sha("") };
            }),
            claimed(vec![
                Hold::NoReCheck,
                Hold::NoTestRun,
                Hold::NoReview,
                Hold::NoNewProblemCheck,
                Hold::ApprovalVoid {
                    approved_commit: sha(""),
                },
            ]),
        ),
        // Delivery.
        (
            "a verified fix delivered is delivered, verified",
            with(|e| {
                e.approval = approved();
                e.delivery = DeliveryEvidence::Delivered { commit: sha(CUR) };
            }),
            FixState::Delivered { verified: true },
        ),
        (
            "a verified fix merged is merged, verified",
            with(|e| {
                e.approval = approved();
                e.delivery = DeliveryEvidence::Merged { commit: sha(CUR) };
            }),
            FixState::Merged { verified: true },
        ),
        (
            "an unverified fix delivered is delivered, not verified",
            with(|e| {
                e.recheck = None;
                e.approval = ApprovalEvidence::ApprovedWithoutVerification { commit: sha(CUR) };
                e.delivery = DeliveryEvidence::Delivered { commit: sha(CUR) };
            }),
            FixState::Delivered { verified: false },
        ),
        (
            "an unverified fix merged is merged, not verified",
            with(|e| {
                e.approval = ApprovalEvidence::ApprovedWithoutVerification { commit: sha(CUR) };
                e.delivery = DeliveryEvidence::Merged { commit: sha(CUR) };
            }),
            FixState::Merged { verified: false },
        ),
        (
            "a delivery of an earlier commit is ignored",
            with(|e| {
                e.approval = approved();
                e.delivery = DeliveryEvidence::Merged { commit: sha(OLD) };
            }),
            FixState::VerifiedFixed,
        ),
        (
            "a delivery while building again is ignored",
            with(|e| {
                e.run = RunEvidence::Building;
                e.delivery = DeliveryEvidence::Delivered { commit: sha(CUR) };
            }),
            FixState::Building,
        ),
    ];
    let mut wrong = Vec::new();
    for (name, evidence, want) in &rows {
        let got = state(evidence);
        if &got != want {
            wrong.push(format!("{name}: got {got:?}, want {want:?}"));
        }
    }
    assert!(wrong.is_empty(), "rules broken:\n{}", wrong.join("\n"));
}

#[test]
fn an_acknowledged_missing_suite_verifies_and_says_so() {
    let e = with(|e| {
        e.tests = TestEvidence::NoSuite { acknowledged: true };
        e.approval = approved();
    });
    let r = fix_state(&findings(3), &e);
    assert_eq!(r.state, FixState::VerifiedFixed);
    assert!(r.no_test_suite);
    assert!(!fix_state(&findings(3), &good()).no_test_suite);
    let unacked = with(|e| {
        e.tests = TestEvidence::NoSuite {
            acknowledged: false,
        }
    });
    assert!(!fix_state(&findings(3), &unacked).no_test_suite);
}

#[test]
fn two_of_three_resolved_shows_each_finding() {
    let e = with(|e| {
        let mut r = recheck(CUR, &[0, 1]);
        r.still_open = fps(&[2]);
        e.recheck = Some(r);
    });
    let r = fix_state(&findings(3), &e);
    assert_eq!(r.state, FixState::StillOpen);
    let got: Vec<(&str, &str, &FindingState)> = r
        .findings
        .iter()
        .map(|f| (f.key.as_str(), f.fingerprint.as_str(), &f.state))
        .collect();
    assert_eq!(
        got,
        vec![
            ("k0", "fp0", &FindingState::Resolved),
            ("k1", "fp1", &FindingState::Resolved),
            ("k2", "fp2", &FindingState::StillOpen),
        ]
    );
}

#[test]
fn each_finding_state_comes_from_the_recheck() {
    let mut r = recheck(CUR, &[0, 5]);
    r.still_open = fps(&[1, 2]);
    r.moved = BTreeMap::from([("fp2".into(), "src/new.rs".into())]);
    r.not_rechecked = fps(&[3]);
    let e = with(|e| e.recheck = Some(r.clone()));
    let got: Vec<FindingState> = fix_state(&findings(5), &e)
        .findings
        .into_iter()
        .map(|f| f.state)
        .collect();
    assert_eq!(
        got,
        vec![
            FindingState::Resolved,
            FindingState::StillOpen,
            FindingState::Moved {
                to: "src/new.rs".into()
            },
            FindingState::NotReChecked,
            FindingState::NotReChecked,
        ]
    );

    // Only the AI review unfinished: a finding listed resolved is still Resolved (it really is
    // gone), and only the not-re-checked one reads AI review incomplete.
    r.ai_incomplete = true;
    let e = with(|e| e.recheck = Some(r.clone()));
    let got: Vec<FindingState> = fix_state(&findings(5), &e)
        .findings
        .into_iter()
        .map(|f| f.state)
        .collect();
    assert_eq!(
        got,
        vec![
            FindingState::Resolved,
            FindingState::StillOpen,
            FindingState::Moved {
                to: "src/new.rs".into()
            },
            FindingState::AiReviewIncomplete,
            FindingState::NotReChecked,
        ],
        "an unfinished AI review alone leaves a resolved finding Resolved"
    );

    r.rules_changed = true;
    let e = with(|e| e.recheck = Some(r.clone()));
    let got: Vec<FindingState> = fix_state(&findings(5), &e)
        .findings
        .into_iter()
        .map(|f| f.state)
        .collect();
    assert_eq!(
        got,
        vec![
            FindingState::RulesChanged,
            FindingState::StillOpen,
            FindingState::Moved {
                to: "src/new.rs".into()
            },
            FindingState::AiReviewIncomplete,
            FindingState::NotReChecked,
        ],
        "a finding the re-check never mentions is not re-checked, not AI incomplete"
    );

    let stale = with(|e| e.recheck = Some(recheck(OLD, &[0, 1, 2])));
    assert!(fix_state(&findings(3), &stale)
        .findings
        .iter()
        .all(|f| f.state == FindingState::NoReCheckYet));
    let none = with(|e| e.recheck = None);
    assert!(fix_state(&findings(3), &none)
        .findings
        .iter()
        .all(|f| f.state == FindingState::NoReCheckYet));
}

/// Every finding listed resolved but the AI review unfinished: each finding reads Resolved,
/// and the Fix itself is Could not verify naming the unfinished review, never fixed.
#[test]
fn resolved_findings_under_an_unfinished_ai_review_leave_the_fix_could_not_verify() {
    let mut r = recheck(CUR, &[0, 1, 2]);
    r.ai_incomplete = true;
    let e = with(|e| e.recheck = Some(r));
    let report = fix_state(&findings(3), &e);
    assert!(report
        .findings
        .iter()
        .all(|f| f.state == FindingState::Resolved));
    assert!(
        matches!(&report.state, FixState::CouldNotVerify { reasons }
            if reasons.contains(&CouldNotVerify::AiReviewIncomplete)),
        "{:?}",
        report.state
    );
    assert!(!report.state.counts_as_fixed());
}

#[test]
fn a_moved_entry_alone_is_still_open() {
    // `moved` is meant to be a subset of `still_open`; a record that lists it only in `moved`
    // is still open, never resolved.
    let mut r = recheck(CUR, &[0, 1, 2]);
    r.moved = BTreeMap::from([("fp1".into(), "src/x.rs".into())]);
    let e = with(|e| e.recheck = Some(r));
    let rep = fix_state(&findings(3), &e);
    assert_eq!(rep.state, FixState::StillOpen);
    assert_eq!(
        rep.findings[1].state,
        FindingState::Moved {
            to: "src/x.rs".into()
        }
    );
}

#[test]
fn a_voided_approval_is_reported_whatever_the_state() {
    let voided = |e: &FixEvidence| fix_state(&findings(3), e).voided_approval;
    // Under Could not verify the hold list is not shown, so the report carries the commit.
    let e = with(|e| {
        e.tests = TestEvidence::NoSuite {
            acknowledged: false,
        };
        e.approval = ApprovalEvidence::Approved { commit: sha(OLD) };
    });
    assert_eq!(state(&e), cnv(vec![CouldNotVerify::NoSuiteNotAcknowledged]));
    assert_eq!(voided(&e), Some(sha(OLD)));
    let e =
        with(|e| e.approval = ApprovalEvidence::ApprovedWithoutVerification { commit: sha(OLD) });
    assert_eq!(voided(&e), Some(sha(OLD)));
    // A current approval, no approval, an owner's mark or no commit yet: nothing voided.
    assert_eq!(voided(&with(|e| e.approval = approved())), None);
    assert_eq!(voided(&good()), None);
    let e = with(|e| {
        e.approval = ApprovalEvidence::MarkedCouldNotVerify {
            commit: sha(OLD),
            reason: "r".into(),
        }
    });
    assert_eq!(voided(&e), None);
    let e = with(|e| {
        e.run = RunEvidence::Building;
        e.approval = ApprovalEvidence::Approved { commit: sha(OLD) };
    });
    assert_eq!(voided(&e), None);
}

#[test]
fn a_fix_with_no_findings_is_never_verified() {
    let e = with(|e| e.approval = approved());
    let r = fix_state(&[], &e);
    assert_eq!(r.state, claimed(vec![Hold::NoFindings]));
    assert!(r.findings.is_empty());
    let e = with(|e| e.recheck = None);
    assert_eq!(
        fix_state(&[], &e).state,
        claimed(vec![Hold::NoReCheck]),
        "with no re-check at all, the missing re-check is what is named"
    );
}

#[test]
fn only_verified_states_count_as_fixed() {
    let table = [
        (FixState::NotRequested, false),
        (FixState::ToDo, false),
        (FixState::Building, false),
        (FixState::Stopped { reason: "r".into() }, false),
        (FixState::StillOpen, false),
        (cnv(vec![]), false),
        (claimed(vec![]), false),
        (FixState::AwaitingApproval, false),
        (FixState::ApprovedNotVerified, false),
        (FixState::VerifiedFixed, true),
        (FixState::Delivered { verified: false }, false),
        (FixState::Delivered { verified: true }, true),
        (FixState::Merged { verified: false }, false),
        (FixState::Merged { verified: true }, true),
    ];
    for (s, want) in table {
        assert_eq!(s.counts_as_fixed(), want, "{s:?}");
    }
}

#[test]
fn commit_ids_match_only_when_known_and_equal() {
    assert!(sha(CUR).same_as(CUR));
    assert!(!sha(CUR).same_as(OLD));
    assert!(!sha("").same_as(""));
    assert!(!sha("").same_as(CUR));
    assert!(!sha(CUR).same_as(""));
    assert_eq!(sha(CUR).as_str(), CUR);
}

#[test]
fn states_serialize_as_tagged_words() {
    let json = |s: &FixState| serde_json::to_value(s).unwrap();
    assert_eq!(
        json(&claimed(vec![Hold::ApprovalVoid {
            approved_commit: sha(OLD)
        }])),
        serde_json::json!({"state": "claimed_fixed", "holds": [{"hold": "approval_void", "approved_commit": OLD}]})
    );
    assert_eq!(
        json(&cnv(vec![CouldNotVerify::TestsCouldNotRun {
            detail: "d".into()
        }])),
        serde_json::json!({"state": "could_not_verify", "reasons": [{"reason": "tests_could_not_run", "detail": "d"}]})
    );
    assert_eq!(
        json(&FixState::Merged { verified: false }),
        serde_json::json!({"state": "merged", "verified": false})
    );
    let report = serde_json::to_value(fix_state(&findings(1), &good())).unwrap();
    assert_eq!(report["no_test_suite"], false);
    assert_eq!(report["findings"][0]["state"]["state"], "resolved");
}
