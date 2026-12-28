//! The strip, the run chip and the notice line: every state, the order and the wording.

use camerata_api_types::inspection_estimate::EstimateKind;

use crate::inspection_history::{HistoryRow, HistoryState};

use super::*;

const PARTS: Parts = Parts {
    done: 14,
    total: 40,
};
const MISSING_3: Completeness = Completeness::Incomplete {
    missing_parts: 3,
    total_parts: 40,
};

fn running(parts: Parts) -> Run {
    Run::Running {
        parts,
        spent_usd: 12.4,
        limit_usd: Some(50.0),
    }
}

fn paused() -> Run {
    Run::Paused {
        parts: PARTS,
        spent_usd: 49.8,
        limit_usd: Some(50.0),
    }
}

fn stopped() -> Run {
    Run::Stopped {
        parts: PARTS,
        cost_usd: Some(12.4),
        can_resume: true,
    }
}

fn failed(cost_usd: Option<f64>) -> Run {
    Run::Failed {
        reason: "the key was refused.".to_string(),
        cost_usd,
    }
}

fn finished(completeness: Completeness) -> Run {
    Run::Finished {
        at: "2026-12-24T10:00:00Z".to_string(),
        cost_usd: Some(31.2),
        completeness,
        files_not_read: Some(0),
    }
}

/// Finished, with this many files not read.
fn finished_without(files_not_read: Option<u64>) -> Run {
    Run::Finished {
        at: "2026-12-24T10:00:00Z".to_string(),
        cost_usd: Some(31.2),
        completeness: Completeness::Complete,
        files_not_read,
    }
}

/// Results with this many decisions waiting.
fn results(complete: bool, held: Option<usize>) -> Results {
    Results {
        at: "2026-12-21T10:00:00Z".to_string(),
        complete,
        held,
    }
}

fn figure(usd: f64, kind: EstimateKind) -> Option<RunFigure> {
    Some(RunFigure { usd, kind })
}

/// A project that is ready to start: all checks, a limit of $50 and an estimate. A finished run has
/// results with nothing held, any other run has none.
fn facts(run: &Run) -> StripFacts<'_> {
    StripFacts {
        run,
        results: match run {
            Run::Finished { completeness, .. } => {
                Some(results(*completeness == Completeness::Complete, Some(0)))
            }
            _ => None,
        },
        read_only: false,
        estimate: figure(34.0, EstimateKind::Known),
        checks: ChecksToRun::All,
        limit_usd: Some(50.0),
        holds: &[],
    }
}

/// A slot as a person reads it: the value, then the smaller line.
fn said(slot: &Slot) -> (&str, &str) {
    (&slot.value, slot.detail.as_deref().unwrap_or(""))
}

fn all_said(strip: &Strip) -> [(&str, &str); 4] {
    [&strip.status, &strip.cost, &strip.start, &strip.export].map(said)
}

#[test]
fn each_slot_in_each_state() {
    let this_run = "All checks, limit $50.00";
    for (run, expected) in [
        (
            Run::NotRun,
            [
                ("Not run yet", ""),
                ("About $34.00", "Limit $50.00"),
                ("Inspect", this_run),
                ("Nothing to export yet", ""),
            ],
        ),
        (
            running(Parts { done: 0, total: 0 }),
            [
                ("Starting", ""),
                ("$12.40 spent", "Limit $50.00"),
                ("Running", ""),
                ("After the run", ""),
            ],
        ),
        (
            running(PARTS),
            [
                ("Running, 14 of 40 parts", ""),
                ("$12.40 spent", "Limit $50.00"),
                ("Running", ""),
                ("After the run", ""),
            ],
        ),
        (
            paused(),
            [
                ("Paused at the spend limit", "14 of 40 parts"),
                ("$49.80 spent", "Limit $50.00"),
                ("Paused", ""),
                ("After the run", ""),
            ],
        ),
        (
            stopped(),
            [
                ("Stopped, 14 of 40 parts", ""),
                ("$12.40", ""),
                ("Inspect again", this_run),
                ("Nothing to export yet", ""),
            ],
        ),
        (
            // Stopped before it said how many parts it has.
            Run::Stopped {
                parts: Parts { done: 0, total: 0 },
                cost_usd: None,
                can_resume: false,
            },
            [
                ("Stopped", ""),
                ("Not recorded", ""),
                ("Inspect again", this_run),
                ("Nothing to export yet", ""),
            ],
        ),
        (
            failed(Some(2.0)),
            [
                ("Failed", ""),
                ("$2.00", ""),
                ("Inspect again", this_run),
                ("Nothing to export yet", ""),
            ],
        ),
        (
            finished(Completeness::Complete),
            [
                ("Finished", "24 Dec 2026"),
                ("$31.20", ""),
                ("Inspect again", this_run),
                ("Clear", ""),
            ],
        ),
        (
            finished(MISSING_3),
            [
                ("Incomplete", "3 of 40 parts missing"),
                ("$31.20", ""),
                ("Inspect again", this_run),
                ("Held", "The inspection is incomplete"),
            ],
        ),
    ] {
        assert_eq!(all_said(&strip(&facts(&run))), expected, "{run:?}");
    }
}

#[test]
fn export_is_clear_only_when_nothing_can_hold_it() {
    let export = |complete, held| {
        let completeness = if complete {
            Completeness::Complete
        } else {
            MISSING_3
        };
        strip(&StripFacts {
            results: Some(results(complete, held)),
            ..facts(&finished(completeness))
        })
        .export
    };
    let incomplete = "The inspection is incomplete";
    let unread = "The held work could not be read";
    for (complete, held, expected) in [
        (true, Some(0), ("Clear", "")),
        (true, Some(11), ("11 held", "")),
        (false, Some(0), ("Held", incomplete)),
        (false, Some(1204), ("1,204 held", incomplete)),
        // A number that could not be read is never shown as none.
        (true, None, ("Not known", unread)),
        (false, None, ("Not known", unread)),
    ] {
        assert_eq!(said(&export(complete, held)), expected);
    }
    // Nor are results that are not there yet although the run has finished.
    let run = finished(Completeness::Complete);
    let not_there_yet = StripFacts {
        results: None,
        ..facts(&run)
    };
    assert_eq!(said(&strip(&not_there_yet).export), ("Not known", unread));
}

/// Finished on Monday, then a second run that has no results of its own: Monday's stay the latest,
/// so they can still be decided and exported, whatever became of the second run.
#[test]
fn a_second_run_never_hides_the_results_there_are() {
    let from = "From the inspection of 21 Dec 2026";
    for run in [running(PARTS), paused(), stopped(), failed(None)] {
        let with = |results| {
            strip(&StripFacts {
                results,
                ..facts(&run)
            })
        };
        for (latest, expected) in [
            (results(true, Some(0)), ("Clear", from)),
            (results(true, Some(11)), ("11 held", from)),
            (
                results(false, Some(11)),
                ("11 held", "The inspection of 21 Dec 2026 is incomplete"),
            ),
            (
                results(true, None),
                ("Not known", "The held work could not be read"),
            ),
        ] {
            let slots = with(Some(latest));
            assert_eq!(said(&slots.export), expected, "{run:?}");
            // The other three speak of the run alone.
            let alone = with(None);
            assert_eq!(
                (slots.status, slots.cost, slots.start),
                (alone.status, alone.cost, alone.start)
            );
        }
        let none = said(&with(None).export).0.to_string();
        assert_ne!(none, "Clear", "{run:?}");
    }
    let no_date = strip(&StripFacts {
        results: Some(Results {
            at: String::new(),
            ..results(true, Some(0))
        }),
        ..facts(&stopped())
    });
    assert_eq!(
        said(&no_date.export),
        ("Clear", "From an earlier inspection")
    );
}

#[test]
fn an_incomplete_inspection_without_a_count_of_parts_says_no_number() {
    let run = finished(Completeness::Incomplete {
        missing_parts: 0,
        total_parts: 40,
    });
    assert_eq!(said(&strip(&facts(&run)).status), ("Incomplete", ""));
}

/// Owner's decision of 2026-12-26: files that were left out are named, and the run still counts as
/// finished.
#[test]
fn a_finished_run_names_the_files_it_did_not_read() {
    let run = |at: &str, files_not_read| Run::Finished {
        at: at.to_string(),
        cost_usd: Some(31.2),
        completeness: Completeness::Complete,
        files_not_read,
    };
    let christmas = "2026-12-24T10:00:00Z";
    for (at, files, detail) in [
        (christmas, Some(12), "24 Dec 2026, 12 files not read"),
        (christmas, Some(1), "24 Dec 2026, 1 file not read"),
        (christmas, Some(1_204), "24 Dec 2026, 1,204 files not read"),
        (christmas, Some(0), "24 Dec 2026"),
        // Never taken for none.
        (christmas, None, "24 Dec 2026, files not read: not recorded"),
        ("", Some(12), "12 files not read"),
        ("", Some(0), ""),
    ] {
        let run = run(at, files);
        let slots = strip(&facts(&run));
        assert_eq!(said(&slots.status), ("Finished", detail), "{files:?}");
        // Nothing else is said differently because of them.
        assert_eq!(said(&slots.export), ("Clear", ""));
        assert_eq!((notice_line(&run, &[]), run_chip(&run)), (None, None));
    }
}

/// Files left out are no missing parts, and missing parts are not hidden behind them.
#[test]
fn an_incomplete_run_still_says_what_did_not_finish() {
    let run = Run::Finished {
        at: "2026-12-24T10:00:00Z".to_string(),
        cost_usd: Some(31.2),
        completeness: MISSING_3,
        files_not_read: Some(12),
    };
    let with_none_left_out = finished(MISSING_3);
    assert_eq!(strip(&facts(&run)), strip(&facts(&with_none_left_out)));
}

#[test]
fn there_are_never_more_parts_missing_than_there_are() {
    let run = finished(Completeness::Incomplete {
        missing_parts: 5,
        total_parts: 3,
    });
    assert_eq!(
        said(&strip(&facts(&run)).status),
        ("Incomplete", "5 of 5 parts missing")
    );
}

#[test]
fn the_bar_shows_only_during_a_run_and_never_fills_early() {
    let bar = |run: &Run| strip(&facts(run)).progress;
    let at = |done, total| bar(&running(Parts { done, total }));
    assert_eq!(at(14, 40), Some(35));
    assert_eq!(at(999, 1000), Some(99));
    assert_eq!(at(40, 40), Some(100));
    assert_eq!(at(41, 40), Some(100));
    assert_eq!(at(0, 0), None);
    assert_eq!(bar(&paused()), Some(35));
    for run in [
        Run::NotRun,
        stopped(),
        failed(None),
        finished(Completeness::Complete),
    ] {
        assert_eq!(bar(&run), None);
    }
}

#[test]
fn the_cost_before_a_run_says_how_sure_it_is() {
    let cost = |estimate, checks, limit_usd| {
        strip(&StripFacts {
            estimate,
            checks,
            limit_usd,
            ..facts(&Run::NotRun)
        })
        .cost
    };
    let all = ChecksToRun::All;
    for (slot, expected) in [
        (cost(None, all, None), ("No estimate yet", "No limit")),
        (
            cost(figure(0.0, EstimateKind::NotKnown), all, Some(5.0)),
            ("Not known", "Limit $5.00"),
        ),
        (
            cost(figure(4.2, EstimateKind::AtLeast), all, None),
            ("At least $4.20", "No limit"),
        ),
        // No model call, so neither an estimate nor a limit has anything to say.
        (
            cost(None, ChecksToRun::DeterministicOnly, Some(5.0)),
            ("$0, no model calls", ""),
        ),
    ] {
        assert_eq!(said(&slot), expected);
    }
}

#[test]
fn during_a_run_the_cost_slot_shows_the_limit_of_that_run() {
    let next_run = |run: &Run, limit_usd| {
        strip(&StripFacts {
            limit_usd,
            ..facts(run)
        })
        .cost
    };
    for run in [running(PARTS), paused()] {
        for limit_usd in [None, Some(7.0)] {
            let detail = next_run(&run, limit_usd).detail;
            assert_eq!(detail.as_deref(), Some("Limit $50.00"), "{run:?}");
        }
    }
}

#[test]
fn an_amount_under_one_cent_is_never_shown_as_nothing() {
    let spent = |spent_usd| Run::Running {
        parts: PARTS,
        spent_usd,
        limit_usd: None,
    };
    let value = |run: &Run| strip(&facts(run)).cost.value;
    assert_eq!(value(&spent(0.004)), "<$0.01 spent");
    assert_eq!(value(&spent(0.0)), "$0.00 spent");
    assert_eq!(value(&spent(0.01)), "$0.01 spent");
    assert_eq!(value(&failed(Some(0.004))), "<$0.01");
}

#[test]
fn a_cost_that_was_not_recorded_is_never_nothing() {
    let run = failed(None);
    assert_eq!(said(&strip(&facts(&run)).cost), ("Not recorded", ""));
}

#[test]
fn the_start_slot_names_this_run() {
    let start = |checks, limit_usd| {
        strip(&StripFacts {
            checks,
            limit_usd,
            ..facts(&Run::NotRun)
        })
        .start
    };
    assert_eq!(
        said(&start(ChecksToRun::AiOnly, None)),
        ("Inspect", "AI review only, no limit")
    );
    assert_eq!(
        said(&start(ChecksToRun::DeterministicOnly, Some(5.0))),
        ("Inspect", "Deterministic checks only")
    );
}

const READY: StartFacts = StartFacts {
    repos: 2,
    readiness: Some(ProjectReadiness::Ready),
    source_deleted: false,
    exclusions_hold: false,
    rules: 12,
};

#[test]
fn a_project_that_is_ready_has_no_hold() {
    assert_eq!(holds(&READY), []);
}

/// A project with no folder linked at all is held like one with some folders missing.
#[test]
fn a_repository_that_is_not_linked_holds_the_start() {
    let with = |repos, readiness| {
        holds(&StartFacts {
            repos,
            readiness,
            ..READY
        })
    };
    for repos in [1, 3] {
        for readiness in [ProjectReadiness::Unlinked, ProjectReadiness::Partial] {
            assert_eq!(with(repos, Some(readiness)), [Hold::NotLinked]);
        }
        assert_eq!(with(repos, Some(ProjectReadiness::Ready)), []);
        assert_eq!(with(repos, None), [], "still being checked");
    }
}

#[test]
fn every_hold_is_found_and_they_come_in_the_order_to_fix_them() {
    // Without a repository nothing can be wrong with one.
    assert_eq!(
        holds(&StartFacts {
            repos: 0,
            readiness: Some(ProjectReadiness::Unlinked),
            source_deleted: true,
            exclusions_hold: true,
            rules: 0,
        }),
        [Hold::NoRepository, Hold::NoRules]
    );
    assert_eq!(
        holds(&StartFacts {
            readiness: Some(ProjectReadiness::Partial),
            source_deleted: true,
            exclusions_hold: true,
            rules: 0,
            ..READY
        }),
        [
            Hold::NotLinked,
            Hold::SourceDeleted,
            Hold::Exclusions,
            Hold::NoRules
        ]
    );
}

#[test]
fn the_start_slot_counts_the_holds_before_a_run_and_with_results() {
    let two = [Hold::NoRepository, Hold::NoRules];
    for run in [
        Run::NotRun,
        stopped(),
        failed(None),
        finished(Completeness::Complete),
    ] {
        let start = |holds| {
            strip(&StripFacts {
                holds,
                ..facts(&run)
            })
            .start
        };
        assert_eq!(said(&start(&two)), ("2 holds", "A repository, rules"));
        assert_eq!(said(&start(&two[1..])), ("1 hold", "Rules"));
    }
    // A run that is going is not held by what the next one lacks.
    let run = running(PARTS);
    let going = strip(&StripFacts {
        holds: &two,
        ..facts(&run)
    });
    assert_eq!(said(&going.start), ("Running", ""));
}

/// Owner's decision of 2026-12-26: a folder that is not linked holds only the next start. What the
/// project has already stays readable and can be exported.
#[test]
fn a_folder_that_is_not_linked_holds_only_the_start() {
    let holds = holds(&StartFacts {
        readiness: Some(ProjectReadiness::Partial),
        ..READY
    });
    let others = [Notice::NotLinked { repos: 1 }];
    let not_linked = others[0].text();
    for (run, first_notice) in [
        (Run::NotRun, not_linked.clone()),
        (stopped(), not_linked.clone()),
        (failed(None), of_run(&failed(None)).text()),
        (finished(Completeness::Complete), not_linked),
        (finished(MISSING_3), of_run(&finished(MISSING_3)).text()),
    ] {
        let free = strip(&facts(&run));
        let held = strip(&StripFacts {
            holds: &holds,
            ..facts(&run)
        });
        assert_eq!(said(&held.start), ("1 hold", "Every repository linked"));
        assert_eq!(
            (&held.status, &held.cost, &held.export),
            (&free.status, &free.cost, &free.export),
            "{run:?}"
        );
        let line = notice_line(&run, &others).expect("a line");
        assert_eq!(line.text, first_notice, "{run:?}");
    }
    // One that is going, or waits at its limit, is shown as if every folder were there.
    for run in [running(PARTS), paused()] {
        let held = strip(&StripFacts {
            holds: &holds,
            ..facts(&run)
        });
        assert_eq!(held, strip(&facts(&run)));
        assert!(run_chip(&run).is_some());
    }
}

#[test]
fn an_earlier_inspection_cannot_be_started_from() {
    let run = finished(Completeness::Complete);
    let slots = strip(&StripFacts {
        read_only: true,
        holds: &[Hold::NoRules],
        ..facts(&run)
    });
    assert_eq!(said(&slots.start), ("Read only", "An earlier inspection"));
    assert_eq!(said(&slots.status), ("Finished", "24 Dec 2026"));
    assert_eq!(said(&slots.export), ("Clear", ""));
    // Whatever state it is in.
    for run in [
        Run::NotRun,
        running(PARTS),
        paused(),
        stopped(),
        failed(None),
        finished(MISSING_3),
    ] {
        let slots = strip(&StripFacts {
            read_only: true,
            ..facts(&run)
        });
        assert_eq!(said(&slots.start), ("Read only", "An earlier inspection"));
    }
}

#[test]
fn the_chip_says_the_same_as_the_status_slot() {
    for (run, chip, status) in [
        (
            running(PARTS),
            "Inspection running: 14 of 40 parts",
            "Running, 14 of 40 parts",
        ),
        (
            running(Parts { done: 0, total: 0 }),
            "Inspection starting",
            "Starting",
        ),
        (
            paused(),
            "Paused at the spend limit",
            "Paused at the spend limit",
        ),
        (failed(None), "Inspection failed", "Failed"),
    ] {
        assert_eq!(run_chip(&run).as_deref(), Some(chip));
        assert_eq!(strip(&facts(&run)).status.value, status);
    }
}

#[test]
fn no_chip_when_no_run_is_going() {
    for run in [
        Run::NotRun,
        stopped(),
        finished(Completeness::Complete),
        finished(MISSING_3),
    ] {
        assert_eq!(run_chip(&run), None);
    }
}

/// What the run itself has to say.
fn of_run(run: &Run) -> Notice {
    let [notice] = in_order(run, &[]).try_into().expect("one notice");
    notice
}

/// One of every kind that is handed in, the most serious first, with what it says.
fn every_other_notice() -> Vec<(Notice, &'static str)> {
    let reason = || "the key was refused.".to_string();
    let sentence = || "Something went\nwrong here.".to_string();
    vec![
        (
            Notice::ReviewDidNotRun { reason: reason() },
            "The AI review did not run: the key was refused.",
        ),
        (
            Notice::SavedReviewUnreadable,
            "Your saved review could not be read, so this review is not being saved.",
        ),
        (
            Notice::DraftNotRead { reason: reason() },
            "Nothing is saved until your saved draft has been read: the key was refused.",
        ),
        (
            Notice::DecisionsNotRead,
            "Your saved decisions could not be read, so some may be missing here.",
        ),
        (
            Notice::DecisionsNotSent,
            "Your last decisions are not stored yet. Keep the app open.",
        ),
        (
            Notice::ChangeNotSaved {
                sentence: sentence(),
            },
            "Something went wrong here.",
        ),
        (
            Notice::DraftNotSaved { reason: reason() },
            "The draft was not saved: the key was refused.",
        ),
        (
            Notice::NoAnswer { minutes: 5 },
            "The inspection has given no answer for 5 minutes.",
        ),
        (
            Notice::ProviderAsksToWait,
            "The model provider asks to wait. The inspection goes on by itself.",
        ),
        (
            Notice::ReadOnly,
            "This is an earlier inspection. It is read only.",
        ),
        (
            Notice::NotLinked { repos: 2 },
            "2 repositories are not linked to a folder on this machine.",
        ),
        (
            Notice::SourceBlocked {
                sentence: sentence(),
            },
            "Something went wrong here.",
        ),
        (
            Notice::ProposeFailed { reason: reason() },
            "No rules could be proposed: the key was refused.",
        ),
        (
            Notice::CountsNotCertain { rules: 1 },
            "1 rule is in more than one view, so the counts are not certain.",
        ),
        (
            Notice::RulesContradict { rules: 2 },
            "2 rules are set differently in different repositories.",
        ),
        (
            Notice::FromInspection {
                sentence: sentence(),
            },
            "Something went wrong here.",
        ),
        (
            Notice::UnfinishedInspection { can_resume: true },
            "An earlier inspection of this project did not finish.",
        ),
        (
            Notice::ScreenSwitchedOff,
            "This part of Camerata is switched off in this version.",
        ),
    ]
}

#[test]
fn every_notice_says_one_plain_line() {
    for (notice, text) in every_other_notice() {
        assert_eq!(notice.text(), text);
    }
    for (notice, text) in [
        (
            Notice::NotLinked { repos: 1 },
            "1 repository is not linked to a folder on this machine.",
        ),
        (
            Notice::NoAnswer { minutes: 1 },
            "The inspection has given no answer for 1 minute.",
        ),
    ] {
        assert_eq!(notice.text(), text);
    }
}

#[test]
fn a_reason_brings_its_own_end_mark_or_gets_one() {
    for (reason, text) in [
        ("no network", "The draft was not saved: no network."),
        ("No network.", "The draft was not saved: No network."),
        (
            "Is the disk full?",
            "The draft was not saved: Is the disk full?",
        ),
        (
            "Is the disk full?.",
            "The draft was not saved: Is the disk full?",
        ),
        (
            "The disk is full!",
            "The draft was not saved: The disk is full!",
        ),
        (
            "still writing\u{2026}",
            "The draft was not saved: still writing\u{2026}",
        ),
        ("...", "The draft was not saved."),
        (" ", "The draft was not saved."),
    ] {
        let notice = Notice::DraftNotSaved {
            reason: reason.to_string(),
        };
        assert_eq!(notice.text(), text, "{reason:?}");
    }
}

/// The notice, the slot and the chip read the same run, so none of them can be missing.
#[test]
fn a_run_that_needs_the_person_always_has_its_notice() {
    let no_limit = Run::Paused {
        parts: PARTS,
        spent_usd: 49.8,
        limit_usd: None,
    };
    let not_counted = Completeness::Incomplete {
        missing_parts: 0,
        total_parts: 40,
    };
    for (run, text, button) in [
        (
            paused(),
            "The inspection is paused at the spend limit of $50.00.",
            Some("Decide"),
        ),
        (
            no_limit,
            "The inspection is paused at the spend limit.",
            Some("Decide"),
        ),
        (
            failed(None),
            "The inspection failed: the key was refused.",
            None,
        ),
        (
            finished(MISSING_3),
            "The inspection is incomplete: 3 parts did not finish.",
            Some("Show what is missing"),
        ),
        (
            finished(not_counted),
            "The inspection is incomplete.",
            Some("Show what is missing"),
        ),
    ] {
        // It comes first, whatever else there is to say, and is counted once.
        for (other, _) in every_other_notice() {
            let line = notice_line(&run, &[other.clone(), of_run(&run)]).expect("a line");
            assert_eq!(line.text, text, "{other:?}");
            assert_eq!(line.button, button);
            assert_eq!(line.more.as_deref(), Some("and 1 more"));
        }
    }
    for run in [
        Run::NotRun,
        running(PARTS),
        finished(Completeness::Complete),
    ] {
        assert_eq!(in_order(&run, &[]), []);
        // One left over from before the run went on is not shown again.
        assert_eq!(notice_line(&run, &[of_run(&paused())]), None);
    }
}

/// A run the person stopped and one cut off by a crash look the same to the server. Both offer to go
/// on with what is paid for already, except where this app cannot.
#[test]
fn a_stopped_run_offers_to_run_what_remains() {
    let line = |can_resume, others: &[Notice]| {
        let run = Run::Stopped {
            parts: PARTS,
            cost_usd: Some(12.4),
            can_resume,
        };
        notice_line(&run, others).expect("a line")
    };
    let text = "The inspection stopped before it finished. What was finished is kept.";
    for (can_resume, button) in [(true, Some("Run what remains")), (false, None)] {
        let line = line(can_resume, &[]);
        assert_eq!((line.text.as_str(), line.button), (text, button));
    }
    let unfinished = |can_resume| Notice::UnfinishedInspection { can_resume }.button();
    assert_eq!(unfinished(true), Some("Run what remains"));
    assert_eq!(unfinished(false), None);
    // It needs the folder, so what is in its way comes first. Nothing less serious does.
    let blocked = Notice::SourceBlocked {
        sentence: "Gone.".to_string(),
    };
    for first in [Notice::NotLinked { repos: 1 }, blocked] {
        let line = line(true, std::slice::from_ref(&first));
        assert_eq!((line.text, line.button), (first.text(), first.button()));
    }
    let after = [
        Notice::CountsNotCertain { rules: 1 },
        Notice::ScreenSwitchedOff,
    ];
    assert_eq!(line(true, &after).text, text);
}

/// Going on with a saved run needs its source on this machine. It brings its own rules and files.
#[test]
fn what_remains_is_held_only_by_what_it_needs() {
    let every = StartFacts {
        readiness: Some(ProjectReadiness::Partial),
        source_deleted: true,
        exclusions_hold: true,
        rules: 0,
        ..READY
    };
    assert_eq!(resume_holds(&every), [Hold::NotLinked, Hold::SourceDeleted]);
    assert_eq!(resume_holds(&READY), []);
    let no_rules = StartFacts { rules: 0, ..READY };
    assert_eq!(resume_holds(&no_rules), []);
    let no_repository = StartFacts { repos: 0, ..READY };
    assert_eq!(resume_holds(&no_repository), [Hold::NoRepository]);
}

/// What the server says of an inspection in `state`, with everything it can say.
fn of_server(state: HistoryState, has_report: bool) -> ServerRun {
    ServerRun {
        parts: PARTS,
        ended: "2026-12-24T10:00:00Z".to_string(),
        cost_usd: Some(12.4),
        limit_usd: Some(50.0),
        files_not_read: Some(12),
        reason: "the key was refused.".to_string(),
        can_resume: true,
        ..ServerRun::new(state, has_report)
    }
}

#[test]
fn every_state_of_the_server_becomes_one_run() {
    use HistoryState as S;
    let missing_26 = Completeness::Incomplete {
        missing_parts: 26,
        total_parts: 40,
    };
    let ended = |completeness| Run::Finished {
        at: "2026-12-24T10:00:00Z".to_string(),
        cost_usd: Some(12.4),
        completeness,
        files_not_read: Some(12),
    };
    for (state, has_report, run) in [
        (S::Running, false, running(PARTS)),
        // A run that goes on with what remained has a report already.
        (S::Running, true, running(PARTS)),
        // A crash is this one too, with a report or without.
        (S::Stopped, false, stopped()),
        (S::Stopped, true, stopped()),
        (S::Failed, false, failed(Some(12.4))),
        (S::Failed, true, ended(missing_26)),
        (S::Complete, true, ended(Completeness::Complete)),
        (S::Complete, false, ended(Completeness::Complete)),
    ] {
        let told = of_server(state, has_report);
        assert_eq!(Run::from_server(told), run, "{state:?} {has_report}");
    }
    let waits = ServerRun {
        waits_at_limit: true,
        cost_usd: Some(49.8),
        ..of_server(S::Running, false)
    };
    assert_eq!(Run::from_server(waits), paused());
    // Only a run that is going can wait.
    let over = ServerRun {
        waits_at_limit: true,
        ..of_server(S::Stopped, false)
    };
    assert_eq!(Run::from_server(over), stopped());
}

/// The list knows less of an inspection than the strip does, and still says the same word.
#[test]
fn the_list_and_the_strip_say_the_same_word() {
    for state in HistoryState::ALL {
        for can_open in [true, false] {
            let row = HistoryRow {
                id: "a".to_string(),
                started: String::new(),
                state,
                repos: Vec::new(),
                major_problems: None,
                can_open,
                why_not_open: None,
                latest: false,
                packaged: false,
            };
            let in_the_list = Run::from_server(ServerRun::of_row(&row)).word();
            let run = Run::from_server(of_server(state, can_open));
            assert_eq!(in_the_list, run.word());
            let status = strip(&facts(&run)).status.value;
            assert!(status.starts_with(in_the_list), "{status}: {in_the_list}");
        }
    }
}

#[test]
fn a_paused_run_beats_every_other_notice() {
    for (other, _) in every_other_notice() {
        let line = notice_line(&paused(), &[other]).expect("a line");
        assert_eq!(line.text, of_run(&paused()).text());
    }
}

#[test]
fn a_notice_a_person_can_act_on_carries_its_button() {
    let with_button: Vec<&str> = every_other_notice()
        .iter()
        .filter_map(|(notice, _)| notice.button())
        .collect();
    assert_eq!(
        with_button,
        [
            "Show what is missing",
            "Retry",
            "Open latest",
            "Link repo",
            "Retry",
            "Run what remains",
        ]
    );
}

#[test]
fn the_notices_come_in_the_order_of_how_serious_they_are() {
    let others: Vec<Notice> = every_other_notice().into_iter().map(|(n, _)| n).collect();
    let mut mixed = others.clone();
    mixed.reverse();
    mixed.rotate_left(5);
    assert_eq!(in_order(&Run::NotRun, &mixed), others);
    let with_run = [vec![of_run(&paused())], others].concat();
    assert_eq!(in_order(&paused(), &mixed), with_run);
}

#[test]
fn two_of_a_kind_keep_the_order_they_came_in() {
    let said = |text: &str| Notice::ChangeNotSaved {
        sentence: text.to_string(),
    };
    let notices = [Notice::ReadOnly, said("First."), said("Second.")];
    assert_eq!(
        in_order(&Run::NotRun, &notices),
        [said("First."), said("Second."), Notice::ReadOnly]
    );
}

#[test]
fn two_notices_become_one_and_a_count() {
    let line =
        |notices: &[Notice]| notice_line(&Run::NotRun, notices).map(|line| (line.text, line.more));
    assert_eq!(line(&[]), None);
    let all: Vec<Notice> = every_other_notice().into_iter().map(|(n, _)| n).collect();
    for n in 1..=all.len() {
        let more = (n > 1).then(|| format!("and {} more", n - 1));
        assert_eq!(line(&all[..n]), Some((all[0].text(), more)));
    }
}

/// Every text of this module, in every state.
fn every_text() -> Vec<String> {
    let notices: Vec<Notice> = every_other_notice()
        .into_iter()
        .map(|(n, _)| n)
        .chain([paused(), stopped(), failed(None), finished(MISSING_3)].map(|run| of_run(&run)))
        .collect();
    let mut texts: Vec<String> = notices.iter().map(Notice::text).collect();
    let all_holds = [
        Hold::NoRepository,
        Hold::NotLinked,
        Hold::SourceDeleted,
        Hold::Exclusions,
        Hold::NoRules,
    ];
    texts.extend(notices.iter().filter_map(|n| Some(n.button()?.to_string())));
    texts.extend(all_holds.map(|hold| hold.text().to_string()));
    for run in [
        Run::NotRun,
        running(Parts { done: 0, total: 0 }),
        running(PARTS),
        paused(),
        stopped(),
        failed(None),
        finished(Completeness::Complete),
        finished(Completeness::Complete),
        finished_without(Some(12)),
        finished_without(None),
        finished(MISSING_3),
        finished(MISSING_3),
    ] {
        texts.extend(run_chip(&run));
        for checks in ChecksToRun::OPTIONS {
            for (holds, read_only) in [(&[][..], false), (&all_holds[..], false), (&[][..], true)] {
                for complete in [true, false] {
                    for held in [None, Some(0), Some(11)] {
                        let all = strip(&StripFacts {
                            checks,
                            holds,
                            read_only,
                            results: Some(results(complete, held)),
                            ..facts(&run)
                        });
                        let none = strip(&StripFacts {
                            results: None,
                            ..facts(&run)
                        });
                        for slot in [all.status, all.cost, all.start, all.export, none.export] {
                            texts.push(slot.value);
                            texts.extend(slot.detail);
                        }
                    }
                }
            }
        }
    }
    texts
}

#[test]
fn the_text_never_says_scan() {
    for text in every_text() {
        assert!(!text.trim().is_empty());
        let lower = text.to_lowercase();
        assert!(!lower.contains("scan"), "{text}");
        // House style: no dash as punctuation, no serial comma, one line.
        for not in [" - ", "\u{2013}", "\u{2014}", ", and ", "\n"] {
            assert!(!text.contains(not), "{text}");
        }
    }
}
