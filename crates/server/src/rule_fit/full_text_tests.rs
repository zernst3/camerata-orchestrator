//! The check of a proposed rule against its full text, end to end over a saved run with a scripted
//! judge (no network, no spend), on the CLI, the API and in a batch.

use std::sync::Arc;

use super::item_by_item_tests::{
    damaged, every, failed_part, list, names_rule, no_fit, not_judged_names, spent, verdict_of,
    Judge, Run, Way, CALL_USD, WAYS,
};
use super::*;
use crate::ai_audit::FailureClass;
use crate::cost_cap::RunControls;
use crate::onboard::ScanReport;
use crate::scan_ledger::FinderPieceCoverage;

const RULE: &str = "ARCH-UNBOUNDED-QUERY-1";

/// The last words of the rule's text, far behind what a short summary shows.
const FAR_WORDS: &str = "a lookup table with a fixed, small number of rows is correct";

/// A library whose list query rule says in its text what it does not call a fault.
fn library() -> RuleSet {
    let mut set = RuleSet::default();
    for id in [RULE, "ARCH-QUERY-NAMES-1"] {
        let mut rule = camerata_rules::bare_rule(id, "api-layer");
        rule.title = format!("Every list query follows {id}");
        rule.summary = "Applies to queries that return a list.".to_string();
        let mut option = camerata_rules::ruleset_with_unauthored_rule(id)
            .get_by_id(id)
            .and_then(|r| r.options.first().cloned())
            .expect("the fixture rule has an option");
        option.directive = format!(
            "{id}: a query that returns a list has a limit. {}Not a fault: {FAR_WORDS}.",
            "It is a fault when the table can grow and nothing in the code bounds the result. "
                .repeat(6)
        );
        rule.default_option = Some(option.id.clone());
        rule.options = vec![option];
        set.push(rule);
    }
    set
}

fn run(way: Way, ids: usize) -> Run {
    let mut run = Run::new(way, ids);
    run.library = library();
    run
}

/// A judge that proposes [`RULE`] for every item.
fn proposing() -> Judge {
    Judge::new(|_, items| {
        list(
            &items
                .iter()
                .map(|(n, _)| names_rule(*n, RULE))
                .collect::<Vec<_>>(),
        )
    })
}

fn outcomes(report: &ScanReport) -> Vec<FitOutcome> {
    let decisions = &report.ledger.rule_fit().decisions;
    decisions.iter().map(|d| d.outcome).collect()
}

/// What a finding says, whatever it is filed under.
fn substance(f: &Finding) -> serde_json::Value {
    let mut f = f.clone();
    f.captures.remove(RULE_FIT_CAPTURE);
    f.captures.remove(RULE_FIT_REASON_CAPTURE);
    // Where it sits in the review tree is where it is filed.
    f.group_path.clear();
    f.group_role = Default::default();
    serde_json::to_value(&f).unwrap()
}

/// The rule is named for five ids and its text covers one of them. The other four stay under their
/// own names, and no finding is dropped, changed or lowered: before and after are the same.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn only_findings_the_rules_text_covers_are_filed_under_it() {
    for way in WAYS {
        let run = run(way, 6);
        let judge = Arc::new(
            Judge::new(|_, items| {
                list(
                    &items
                        .iter()
                        .map(|(n, _)| {
                            if *n == 6 {
                                no_fit(*n)
                            } else {
                                names_rule(*n, RULE)
                            }
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .checking(|_, items| {
                let verdicts = ["covered", "correct", "not_covered", "unsure", "unsure"];
                list(
                    &items
                        .iter()
                        .map(|(n, _)| verdict_of(*n, verdicts[n - 1], ""))
                        .collect::<Vec<_>>(),
                )
            }),
        );
        let before = run.report().findings;
        let (report, summary) = run.attempt(&judge).await;
        use FitOutcome::{Fit, NoFit};
        assert_eq!(
            outcomes(&report),
            [Fit, NoFit, NoFit, NoFit, NoFit, NoFit],
            "{way:?}"
        );
        assert_eq!(judge.checked(), [run.names[..5].to_vec()], "{way:?}");
        assert_eq!(summary.calls, 2, "{way:?}: one call and one check");
        assert!((spent(&report) - 2.0 * CALL_USD).abs() < 1e-9, "{way:?}");
        assert!(report.incomplete_reasons().is_empty(), "{way:?}");

        assert_eq!(report.findings.len(), before.len(), "{way:?}");
        for (was, is) in before.iter().zip(&report.findings) {
            assert_eq!(substance(was), substance(is), "{way:?}");
            let filed = (is.rule_id == run.name(1)).then_some(RULE);
            assert_eq!(fitted_rule(is), filed, "{way:?} {}", is.rule_id);
        }
        // Why it stayed is on the record, and it is a rule candidate.
        let reason = |n: usize| {
            let block = report.ledger.rule_fit();
            block.of(&run.name(n)).unwrap().reason.clone()
        };
        assert!(reason(2).contains("names this as correct") && reason(2).contains(RULE));
        assert!(reason(3).contains("does not cover this"));
        assert!(reason(4).contains("not certain"));
        assert_eq!(RuleCandidateList::of(&report).candidates.len(), 5);
    }
}

/// The check reads the whole text of the proposed rule, to its last words, beside the finding's
/// headline, explanation and code; the other listed rules' texts are not sent.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_check_holds_the_whole_text_of_the_proposed_rule_alone_and_the_code() {
    for way in WAYS {
        let run = run(way, 1);
        let judge = Arc::new(proposing());
        run.attempt(&judge).await;
        let prompt = judge.check_prompts().remove(0);
        for part in [
            FAR_WORDS,
            "Applies to queries that return a list.",
            "A query problem",
            "The explanation of A query problem.",
            &format!("Code: code at src/{}.rs:1", run.name(1)),
        ] {
            assert!(prompt.contains(part), "{way:?} {part}:\n{prompt}");
        }
        assert!(!prompt.contains("ARCH-QUERY-NAMES-1"), "{prompt}");
        assert!(!prompt.contains("A reviewer read"), "{prompt}");
    }
}

/// An id with more findings than are shown whole: the check names every one of them, so its answer
/// is about them all.
#[test]
fn a_check_names_every_finding_of_the_id() {
    let rows: Vec<Finding> = (1..=judge::FULL_PLACES + 2)
        .map(|n| {
            super::tests::row(
                "AI-QUERY-SHAPE",
                &format!("src/q{n}.rs"),
                n,
                &format!("Query {n} has no limit"),
            )
        })
        .collect();
    let id = invented_ids(&rows).remove(0);
    assert_eq!(id.samples.len(), SAMPLE_ROWS, "the first call is as it was");
    assert_eq!(id.places.len(), judge::FULL_PLACES + 2);
    let set = library();
    let asked = judge::Asked::Checks(vec![judge::Proposal {
        rule: ListedRule::of(set.get_by_id(RULE).unwrap(), &id, &[], None),
        item: JudgeItem {
            id,
            rules: Vec::new(),
            proposed: None,
        },
    }]);
    let nonce = crate::prompt_frame::FrameNonce::generate_avoiding(&[]);
    let prompt = asked.request("m", &nonce, 100, 0, None).prompt;
    for n in 1..=judge::FULL_PLACES + 2 {
        let named = prompt.contains(&format!("Finding {n}: Query {n} has no limit"));
        assert!(named, "{prompt}");
        assert_eq!(
            prompt.contains(&format!("Code: code at src/q{n}.rs:{n}")),
            n <= judge::FULL_PLACES
        );
    }
}

/// The directive the project chose is the one the check reads.
#[test]
fn a_check_reads_the_text_the_inspection_used() {
    let set = library();
    let rows = [super::tests::row(
        "AI-X-Y",
        "src/a.rs",
        1,
        "A query problem",
    )];
    let id = invented_ids(&rows).remove(0);
    let own = [SelectedRule {
        id: RULE.to_string(),
        directive: "This project caps every list at fifty rows.".to_string(),
        repos: Vec::new(),
    }];
    let text = |selected: &[SelectedRule]| {
        ListedRule::of(set.get_by_id(RULE).unwrap(), &id, selected, None).text
    };
    assert!(text(&own).starts_with("This project caps every list at fifty rows."));
    assert!(text(&[]).contains(FAR_WORDS));
}

// ── The finder answered clean ──────────────────────────────────────────────────────────────

/// The finder reviewed the first id's file with the rule and answered clean. The check is told so
/// for that one, and "covered" files it only with words of the rule's text; the second id, in a
/// part with no such answer, needs none.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_place_the_finder_answered_clean_needs_a_reason_from_the_rules_text() {
    for way in WAYS {
        for (words, filed) in [
            ("", false),
            ("it is a very bad idea", false),
            ("nothing in the code bounds the result", true),
        ] {
            let mut run = run(way, 2);
            let files: Vec<String> = run.names.iter().map(|n| format!("src/{n}.rs")).collect();
            run.prepare = Box::new(move |report| {
                let repo = report.findings[0].repo.clone();
                let piece = |file: &String, clean: &str| FinderPieceCoverage {
                    files: vec![file.clone()],
                    clean_rules: vec![clean.to_string()],
                    ..FinderPieceCoverage::default()
                };
                report.ledger.record_finder_coverage(
                    &repo,
                    [
                        piece(&files[0], RULE),
                        piece(&files[1], "ARCH-QUERY-NAMES-1"),
                    ],
                );
            });
            let judge = Arc::new(proposing().checking(move |_, items| {
                list(
                    &items
                        .iter()
                        .map(|(n, _)| verdict_of(*n, "covered", words))
                        .collect::<Vec<_>>(),
                )
            }));
            let (report, _) = run.attempt(&judge).await;
            let prompt = judge.check_prompts().remove(0);
            assert_eq!(
                prompt
                    .matches("A reviewer read the code that holds finding 1")
                    .count(),
                1,
                "{prompt}"
            );
            let of = |n: usize| report.ledger.rule_fit().of(&run.name(n)).unwrap().clone();
            assert_eq!(of(1).outcome == FitOutcome::Fit, filed, "{way:?} {words:?}");
            assert_eq!(of(2).outcome, FitOutcome::Fit, "{way:?} {words:?}");
            if !filed {
                assert_eq!(of(1).outcome, FitOutcome::NoFit);
                assert!(of(1).reason.contains("the finder answered"), "{:?}", of(1));
            }
        }
    }
}

// ── A damaged check, Stop, the spend limit and a resume ────────────────────────────────────

/// A damaged item of a check is asked again once, alone. Left without an answer it is not judged:
/// a proposal files nothing. The resume asks about that check alone and never for the rule again.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_damaged_check_is_asked_again_once_and_a_resume_pays_for_nothing_else() {
    for way in WAYS {
        let run = run(way, 4);
        let bad = run.name(3);
        let judge = Arc::new(proposing().checking(move |_, items| {
            list(
                &items
                    .iter()
                    .map(|(n, name)| {
                        if *name == bad {
                            damaged(*n)
                        } else {
                            verdict_of(*n, "covered", "")
                        }
                    })
                    .collect::<Vec<_>>(),
            )
        }));
        let (report, summary) = run.attempt(&judge).await;
        assert_eq!(judge.asked().len(), 1, "{way:?}");
        assert_eq!(judge.checked(), [run.names.clone(), vec![run.name(3)]]);
        assert_eq!(summary.calls, 3, "{way:?}");
        assert_eq!(not_judged_names(&report), [run.name(3)], "{way:?}");
        assert_eq!(
            failed_part(&report).map(|p| p.class),
            Some(FailureClass::Content)
        );
        let held = report.findings.iter().find(|f| f.rule_id == run.name(3));
        assert_eq!(fitted_rule(held.unwrap()), None, "{way:?}");

        let judge = Arc::new(proposing());
        let (report, summary) = run.attempt(&judge).await;
        assert!(judge.asked().is_empty(), "{way:?}: {:?}", judge.asked());
        assert_eq!(judge.checked(), [vec![run.name(3)]], "{way:?}");
        assert_eq!(summary.calls, 1, "{way:?}");
        assert_eq!(report.ledger.rule_fit().tally(), (4, 0, 0), "{way:?}");
        assert!(report.incomplete_reasons().is_empty(), "{way:?}");

        let silent = Arc::new(
            Judge::new(|_, _| panic!("nothing is left to ask"))
                .checking(|_, _| panic!("nothing is left to check")),
        );
        let (report, _) = run.attempt(&silent).await;
        assert_eq!(report.ledger.rule_fit().tally(), (4, 0, 0), "{way:?}");
    }
}

/// A check answered twice with verdicts that do not agree is asked a third time, alone.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_check_with_two_verdicts_is_asked_a_third_time_alone() {
    for way in WAYS {
        let run = run(way, 3);
        let bad = run.name(2);
        let judge = Arc::new(proposing().checking(move |before, items| {
            let mut all = Vec::new();
            for (n, name) in items {
                all.push(verdict_of(*n, "covered", ""));
                if *name == bad && before < 2 {
                    all.push(verdict_of(*n, "not_covered", ""));
                }
            }
            list(&all)
        }));
        let (report, summary) = run.attempt(&judge).await;
        let alone = vec![run.name(2)];
        assert_eq!(
            judge.checked(),
            [run.names.clone(), alone.clone(), alone],
            "{way:?}"
        );
        assert_eq!((judge.asked().len(), summary.calls), (1, 4), "{way:?}");
        assert_eq!(report.ledger.rule_fit().tally(), (3, 0, 0), "{way:?}");
        assert!(report.incomplete_reasons().is_empty(), "{way:?}");
    }
}

/// The first reply leaves one item open: the check of what it proposed and the second call about
/// the open item go out together, and the rule the second call names is checked too.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_rule_named_by_the_second_call_is_checked_too() {
    for way in WAYS {
        let run = run(way, 3);
        let bad = run.name(2);
        let judge = Arc::new(Judge::new(move |before, items| {
            list(
                &items
                    .iter()
                    .map(|(n, name)| {
                        if before == 0 && *name == bad {
                            damaged(*n)
                        } else {
                            names_rule(*n, RULE)
                        }
                    })
                    .collect::<Vec<_>>(),
            )
        }));
        let (report, _) = run.attempt(&judge).await;
        assert_eq!(judge.asked(), [run.names.clone(), vec![run.name(2)]]);
        assert_eq!(
            judge.checked(),
            [vec![run.name(1), run.name(3)], vec![run.name(2)]],
            "{way:?}"
        );
        assert_eq!(report.ledger.rule_fit().tally(), (3, 0, 0), "{way:?}");
    }
}

/// The spend limit reached, or Stop pressed, by the first call: the check is not sent, no id is
/// filed under a rule nobody checked, and the resume sends the check alone.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn the_spend_limit_and_stop_hold_before_the_check() {
    for way in WAYS {
        for stop in [false, true] {
            let run = run(way, 3);
            let jobs = crate::jobs::JobStore::new();
            let job = jobs.create("inspection", None);
            let judge = Arc::new(Judge::new({
                let (jobs, job) = (jobs.clone(), job.clone());
                move |_, items| {
                    if stop {
                        jobs.request_cancel(&job);
                    }
                    list(
                        &items
                            .iter()
                            .map(|(n, _)| names_rule(*n, RULE))
                            .collect::<Vec<_>>(),
                    )
                }
            }));
            let controls = RunControls {
                max_cost_usd: (!stop).then_some(CALL_USD),
                ..RunControls::default()
            };
            let (report, _) = run
                .attempt_with(&judge, controls, Some((&jobs, &job)))
                .await;
            assert!(judge.checked().is_empty(), "{way:?} {stop}");
            assert_eq!(not_judged_names(&report), run.names, "{way:?} {stop}");
            assert!(report.findings.iter().all(|f| fitted_rule(f).is_none()));
            assert!(failed_part(&report).is_some(), "{way:?} {stop}");
            for d in &report.ledger.rule_fit().decisions {
                assert_eq!((d.rule_id.as_str(), d.proposed.as_str()), ("", RULE));
            }

            let judge = Arc::new(proposing());
            let (report, _) = run.attempt(&judge).await;
            assert!(judge.asked().is_empty(), "{way:?} {stop}");
            assert_eq!(
                judge.checked(),
                std::slice::from_ref(&run.names),
                "{way:?} {stop}"
            );
            assert_eq!(report.ledger.rule_fit().tally(), (3, 0, 0));
        }
    }
}

/// The process is killed while the batch of the check runs: the resume reads it, sends nothing.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_check_in_flight_when_the_run_was_killed_is_read_not_sent_again() {
    let run = run(Way::Batch, 3);
    let first = Arc::new(proposing().hanging_from(1));
    run.killed_in_batch(&first).await;
    assert_eq!(first.submitted(), 2);
    let second = Arc::new(proposing());
    second.takes_over(&first);
    let (report, _) = run.attempt(&second).await;
    assert_eq!(second.submitted(), 0, "nothing is sent again");
    assert!(second.asked().is_empty());
    assert_eq!(report.ledger.rule_fit().tally(), (3, 0, 0));
}

/// A recheck goes on with the report the run left: the ids whose rule was named but not checked
/// go straight to the check, and an id that has no proposal is asked about as ever.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_recheck_checks_the_rule_that_was_named_and_does_not_ask_for_it_again() {
    for way in WAYS {
        let mut run = run(way, 3);
        run.checkpoints = false;
        let judge = Arc::new(proposing());
        let controls = RunControls {
            max_cost_usd: Some(CALL_USD),
            ..RunControls::default()
        };
        let (mut left, _) = run.attempt_with(&judge, controls, None).await;
        assert_eq!(not_judged_names(&left), run.names);
        // One of them was never asked about.
        let mut block = left.ledger.rule_fit().clone();
        block.set(not_judged(&run.name(1), "not asked"));
        left.ledger.record_rule_fit(block);

        // A recheck the spend limit stops at once keeps what was named.
        let judge = Arc::new(proposing());
        let spent = RunControls {
            max_cost_usd: Some(CALL_USD / 2.0),
            ..RunControls::default()
        };
        let (left, _) = run.attempt_on(left, &judge, spent, None).await;
        assert!(judge.asked().is_empty() && judge.checked().is_empty());
        let named = |n: usize| {
            let block = left.ledger.rule_fit();
            block.of(&run.name(n)).unwrap().proposed.clone()
        };
        assert_eq!([named(1), named(2), named(3)], ["", RULE, RULE], "{way:?}");

        let controls = RunControls::default();
        let (report, _) = run.attempt_on(left, &judge, controls, None).await;
        assert_eq!(judge.asked(), [vec![run.name(1)]], "{way:?}");
        let mut checked = judge.checked();
        checked.sort();
        assert_eq!(
            checked,
            [vec![run.name(1)], vec![run.name(2), run.name(3)]],
            "{way:?}"
        );
        assert_eq!(report.ledger.rule_fit().tally(), (3, 0, 0), "{way:?}");
        assert!(report.incomplete_reasons().is_empty(), "{way:?}");
    }
}

/// A rerun reads the reply and the check back and asks nothing. Without a stored check nothing is
/// filed, and that is not a failure: nothing was asked.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_rerun_reads_the_check_back_and_files_nothing_without_one() {
    for way in [Way::Cli, Way::Api] {
        for limit in [None, Some(CALL_USD)] {
            let mut run = run(way, 3);
            let controls = RunControls {
                max_cost_usd: limit,
                ..RunControls::default()
            };
            let judge = Arc::new(proposing());
            let (saved, _) = run.attempt_with(&judge, controls, None).await;
            run.rerun = true;
            let silent = Arc::new(
                Judge::new(|_, _| panic!("a rerun never asks a model"))
                    .checking(|_, _| panic!("a rerun never asks a model")),
            );
            let (again, summary) = run.attempt(&silent).await;
            assert_eq!(summary.calls, 0);
            if limit.is_none() {
                let decided = |r: &ScanReport| r.ledger.rule_fit().decisions.clone();
                assert_eq!(decided(&again), decided(&saved), "{way:?}");
                assert_eq!(again.ledger.rule_fit().tally(), (3, 0, 0));
            } else {
                assert_eq!(not_judged_names(&again), run.names, "{way:?}");
                assert!(failed_part(&again).is_none(), "{way:?}");
                assert!(again.findings.iter().all(|f| fitted_rule(f).is_none()));
            }
        }
    }
}

// ── The library rule's severity limits ─────────────────────────────────────────────────────

/// Once an id is filed under a library rule, that rule's severity limits hold for its findings, and
/// a finding raised or lowered says why. One that keeps its own name is not touched. The export's
/// own pass agrees and moves nothing further.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_filed_finding_is_held_to_its_rules_severity_limits_and_says_why() {
    for way in WAYS {
        for (min, max, want, verb) in [
            (Some("high"), None, "high", "raised from medium to high"),
            (None, Some("low"), "low", "lowered from medium to low"),
        ] {
            let mut run = run(way, 2);
            let mut set = RuleSet::default();
            for rule in run.library.iter() {
                let mut rule = rule.clone();
                rule.min_severity = min.map(str::to_string);
                rule.max_severity = max.map(str::to_string);
                set.push(rule);
            }
            run.library = set;
            let judge = Arc::new(proposing().checking(|_, items| {
                list(&[
                    verdict_of(items[0].0, "covered", ""),
                    verdict_of(items[1].0, "unsure", ""),
                ])
            }));
            let (report, _) = run.attempt(&judge).await;
            let of = |n: usize| {
                let mut rows = report.findings.iter();
                rows.find(|f| f.rule_id == run.name(n)).unwrap()
            };
            let notes = crate::severity_bounds::recorded_adjustments(of(1));
            assert_eq!(of(1).severity, want, "{way:?}");
            assert_eq!(notes.len(), 1, "{notes:?}");
            assert!(notes[0].contains(verb), "{notes:?}");
            assert_eq!(of(2).severity, "medium", "{way:?}");
            assert!(crate::severity_bounds::recorded_adjustments(of(2)).is_empty());
            // The next recheck applies the same decisions: nothing moves and no note is doubled.
            let mut again = report.clone();
            fit_without_judge(&mut again, Some(&run.library), &[], "not asked");
            assert_eq!(again.findings, report.findings, "{way:?}");
            for n in [1, 2] {
                assert_eq!(
                    crate::severity_bounds::bounded_severity(of(n), Some(&run.library)),
                    of(n).severity,
                    "{way:?}: the export shows the same"
                );
            }
        }
    }
}

/// The whole reply of a check of no use, twice: nothing is filed and every id is named.
#[tokio::test(start_paused = true)]
#[serial_test::serial(process_env)]
async fn a_check_that_answers_nothing_files_nothing() {
    for way in WAYS {
        let run = run(way, 2);
        let judge = Arc::new(proposing().checking(|_, _| "I cannot tell.".to_string()));
        let (report, _) = run.attempt(&judge).await;
        assert_eq!(judge.checked().len(), 2, "{way:?}: once more and no more");
        assert_eq!(not_judged_names(&report), run.names, "{way:?}");
        assert!(report.findings.iter().all(|f| fitted_rule(f).is_none()));
        let judge = Arc::new(proposing().checking(|_, items| every(items, "covered")));
        let (report, _) = run.attempt(&judge).await;
        assert!(judge.asked().is_empty(), "{way:?}");
        assert_eq!(judge.checked(), std::slice::from_ref(&run.names), "{way:?}");
        assert_eq!(report.ledger.rule_fit().tally(), (2, 0, 0), "{way:?}");
    }
}
