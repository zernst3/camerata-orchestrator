//! The strip, the run chip and the notice line: every state, the order and the wording.

use camerata_api_types::inspection_estimate::EstimateKind;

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
    }
}

fn finished(completeness: Completeness, held: Option<usize>) -> Run {
    Run::Finished {
        at: "2026-12-24T10:00:00Z".to_string(),
        cost_usd: Some(31.2),
        completeness,
        held,
    }
}

fn figure(usd: f64, kind: EstimateKind) -> Option<RunFigure> {
    Some(RunFigure { usd, kind })
}

/// A project that is ready to start: all checks, a limit of $50 and an estimate.
fn facts(run: &Run) -> StripFacts<'_> {
    StripFacts {
        run,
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
            },
            [
                ("Stopped", ""),
                ("Not recorded", ""),
                ("Inspect again", this_run),
                ("Nothing to export yet", ""),
            ],
        ),
        (
            Run::Failed {
                cost_usd: Some(2.0),
            },
            [
                ("Failed", ""),
                ("$2.00", ""),
                ("Inspect again", this_run),
                ("Nothing to export yet", ""),
            ],
        ),
        (
            finished(Completeness::Complete, Some(11)),
            [
                ("Finished", "24 Dec 2026"),
                ("$31.20", ""),
                ("Inspect again", this_run),
                ("11 held", ""),
            ],
        ),
        (
            finished(Completeness::Complete, Some(0)),
            [
                ("Finished", "24 Dec 2026"),
                ("$31.20", ""),
                ("Inspect again", this_run),
                ("Clear", ""),
            ],
        ),
        (
            finished(MISSING_3, Some(1204)),
            [
                ("Incomplete", "3 of 40 parts missing"),
                ("$31.20", ""),
                ("Inspect again", this_run),
                ("1,204 held", "The inspection is incomplete"),
            ],
        ),
    ] {
        assert_eq!(all_said(&strip(&facts(&run))), expected, "{run:?}");
    }
}

#[test]
fn export_is_clear_only_when_nothing_can_hold_it() {
    let export = |completeness, held| strip(&facts(&finished(completeness, held))).export;
    assert_eq!(
        said(&export(MISSING_3, Some(0))),
        ("Held", "The inspection is incomplete")
    );
    // A number that could not be read is never shown as none.
    for completeness in [Completeness::Complete, MISSING_3] {
        assert_eq!(
            said(&export(completeness, None)),
            ("Not known", "The held work could not be read")
        );
    }
}

#[test]
fn an_incomplete_inspection_without_a_count_of_parts_says_no_number() {
    let run = finished(
        Completeness::Incomplete {
            missing_parts: 0,
            total_parts: 40,
        },
        Some(0),
    );
    assert_eq!(said(&strip(&facts(&run)).status), ("Incomplete", ""));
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
        Run::Failed { cost_usd: None },
        finished(Completeness::Complete, Some(0)),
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
fn a_cost_that_was_not_recorded_is_never_nothing() {
    let run = Run::Failed { cost_usd: None };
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
    readiness: ProjectReadiness::Ready,
    source_deleted: false,
    exclusions_hold: false,
    rules: 12,
};

#[test]
fn a_project_that_is_ready_has_no_hold() {
    assert_eq!(holds(&READY), []);
}

#[test]
fn every_hold_is_found_and_they_come_in_the_order_to_fix_them() {
    // Without a repository nothing can be wrong with one.
    assert_eq!(
        holds(&StartFacts {
            repos: 0,
            readiness: ProjectReadiness::Unlinked,
            source_deleted: true,
            exclusions_hold: true,
            rules: 0,
        }),
        [Hold::NoRepository, Hold::NoRules]
    );
    assert_eq!(
        holds(&StartFacts {
            readiness: ProjectReadiness::Partial,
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
    for run in [Run::NotRun, finished(Completeness::Complete, Some(0))] {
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

#[test]
fn an_earlier_inspection_cannot_be_started_from() {
    let run = finished(Completeness::Complete, Some(0));
    let slots = strip(&StripFacts {
        read_only: true,
        holds: &[Hold::NoRules],
        ..facts(&run)
    });
    assert_eq!(said(&slots.start), ("Read only", "An earlier inspection"));
    assert_eq!(said(&slots.status), ("Finished", "24 Dec 2026"));
    assert_eq!(said(&slots.export), ("Clear", ""));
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
        (
            Run::Failed { cost_usd: None },
            "Inspection failed",
            "Failed",
        ),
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
        finished(Completeness::Complete, Some(0)),
        finished(MISSING_3, Some(0)),
    ] {
        assert_eq!(run_chip(&run), None);
    }
}

/// One of every kind, the most serious first, with what it says.
fn every_notice() -> Vec<(Notice, &'static str)> {
    let reason = || "the key was refused.".to_string();
    let sentence = || "Something went\nwrong here.".to_string();
    vec![
        (
            Notice::PausedAtLimit {
                limit_usd: Some(50.0),
            },
            "The inspection is paused at the spend limit of $50.00.",
        ),
        (
            Notice::Failed { reason: reason() },
            "The inspection failed: the key was refused.",
        ),
        (
            Notice::Incomplete { missing_parts: 3 },
            "The inspection is incomplete: 3 parts did not finish.",
        ),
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
            Notice::UnfinishedInspection,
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
    for (notice, text) in every_notice() {
        assert_eq!(notice.text(), text);
    }
    for (notice, text) in [
        (
            Notice::PausedAtLimit { limit_usd: None },
            "The inspection is paused at the spend limit.",
        ),
        (
            Notice::Incomplete { missing_parts: 0 },
            "The inspection is incomplete.",
        ),
        (
            Notice::Failed {
                reason: " ".to_string(),
            },
            "The inspection failed.",
        ),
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
fn a_notice_a_person_can_act_on_carries_its_button() {
    let with_button: Vec<&str> = every_notice()
        .iter()
        .filter_map(|(notice, _)| notice.button())
        .collect();
    assert_eq!(
        with_button,
        [
            "Decide",
            "Show what is missing",
            "Show what is missing",
            "Retry",
            "Open latest",
            "Link repo",
            "Retry",
        ]
    );
    let line = notice_line(&[Notice::ReadOnly, Notice::PausedAtLimit { limit_usd: None }]);
    assert_eq!(line.expect("a line").button, Some("Decide"));
}

#[test]
fn a_paused_run_beats_every_other_notice() {
    let paused = Notice::PausedAtLimit { limit_usd: None };
    for (other, _) in every_notice().into_iter().skip(1) {
        for pair in [
            [paused.clone(), other.clone()],
            [other.clone(), paused.clone()],
        ] {
            let line = notice_line(&pair).expect("a line");
            assert_eq!(line.text, paused.text(), "{other:?}");
        }
    }
}

#[test]
fn the_notices_come_in_the_order_of_how_serious_they_are() {
    let expected: Vec<Notice> = every_notice().into_iter().map(|(n, _)| n).collect();
    let mut mixed = expected.clone();
    mixed.reverse();
    mixed.rotate_left(5);
    assert_eq!(in_order(&mixed), expected.iter().collect::<Vec<_>>());
}

#[test]
fn two_of_a_kind_keep_the_order_they_came_in() {
    let said = |text: &str| Notice::ChangeNotSaved {
        sentence: text.to_string(),
    };
    let notices = [Notice::ReadOnly, said("First."), said("Second.")];
    assert_eq!(in_order(&notices), [&notices[1], &notices[2], &notices[0]]);
    assert_eq!(notice_line(&notices).expect("a line").text, "First.");
}

#[test]
fn two_notices_become_one_and_a_count() {
    let line = |notices: &[Notice]| notice_line(notices).map(|l| (l.text, l.more));
    let read_only = Notice::ReadOnly;
    let failed = Notice::Failed {
        reason: "no network".to_string(),
    };
    assert_eq!(line(&[]), None);
    assert_eq!(
        line(std::slice::from_ref(&read_only)),
        Some((read_only.text(), None))
    );
    assert_eq!(
        line(&[read_only.clone(), failed.clone()]),
        Some((failed.text(), Some("and 1 more".to_string())))
    );
    assert_eq!(
        line(&[read_only, failed.clone(), Notice::UnfinishedInspection]),
        Some((failed.text(), Some("and 2 more".to_string())))
    );
}

/// Every text of this module, in every state.
fn every_text() -> Vec<String> {
    let mut texts: Vec<String> = every_notice().iter().map(|(n, _)| n.text()).collect();
    let all_holds = [
        Hold::NoRepository,
        Hold::NotLinked,
        Hold::SourceDeleted,
        Hold::Exclusions,
        Hold::NoRules,
    ];
    texts.extend(
        every_notice()
            .iter()
            .filter_map(|(n, _)| Some(n.button()?.to_string())),
    );
    texts.extend(all_holds.map(|hold| hold.text().to_string()));
    for run in [
        Run::NotRun,
        running(Parts { done: 0, total: 0 }),
        running(PARTS),
        paused(),
        stopped(),
        Run::Failed { cost_usd: None },
        finished(Completeness::Complete, Some(0)),
        finished(Completeness::Complete, None),
        finished(MISSING_3, Some(0)),
        finished(MISSING_3, Some(11)),
    ] {
        texts.extend(run_chip(&run));
        for checks in ChecksToRun::OPTIONS {
            for (holds, read_only) in [(&[][..], false), (&all_holds[..], false), (&[][..], true)] {
                let slots = strip(&StripFacts {
                    checks,
                    holds,
                    read_only,
                    ..facts(&run)
                });
                for slot in [slots.status, slots.cost, slots.start, slots.export] {
                    texts.push(slot.value);
                    texts.extend(slot.detail);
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
