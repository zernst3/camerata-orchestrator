//! The verdict of `--baseline`: does a run behave like two or more runs with equal settings?
//!
//! Two runs with equal settings never report exactly the same, so a run that behaves like them
//! differs from them too. What it is measured by are the **steady problems**: those more than half
//! of the baseline's runs report (with two runs, those both report). Of these, how many does the
//! judged run lack, how many does it rate on the other side of critical and high, and how many does
//! it hold for review? Beside that, the other way round: how many of its problems does no run of
//! the baseline report? The four shares are taken for critical and high and for all severities.
//!
//! Each share is compared with the same share among the baseline's own runs, every run against
//! every other, their mean, plus a [`Margin`] that is fixed before the comparison. With few
//! problems chance alone moves a share by more than the margin. So from fewer than
//! [`Margin::needed`] steady problems there is no answer but [`Answer::TooFew`]. The margin and
//! that number come from the simulation in `tests_simulation.rs`.

use std::collections::{BTreeMap, BTreeSet};

use camerata_server::report_export::row_has_a_hold_of_its_own;
use serde::Serialize;

use super::differ::{major, place, Place, Share};
use super::load::{LoadedRun, NotAssessedRow};
use super::settings::differences;

/// How far a share may lie above the baseline's own, in percentage points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Margin(u32);

impl Margin {
    pub const DEFAULT: Self = Self(15);
    /// A run that finds 20 points less than the baseline must come out as another behavior, so the
    /// margin stays below 20.
    pub const LARGEST: u32 = 19;

    pub fn new(points: u32) -> Result<Self, String> {
        if (1..=Self::LARGEST).contains(&points) {
            Ok(Self(points))
        } else {
            Err(format!(
                "the margin is a whole number of percentage points from 1 to {}: with a larger one \
                 a run that finds a fifth less would still be within the baseline",
                Self::LARGEST
            ))
        }
    }

    pub fn points(self) -> u32 {
        self.0
    }

    /// The fewest steady problems an answer needs. Chance moves a share by about one over the root
    /// of the number, so half the margin needs four times the problems. 1.15 is the factor with
    /// which the simulation reaches its aims.
    pub fn needed(self) -> usize {
        11_500_usize.div_ceil((self.0 * self.0) as usize)
    }
}

/// The two groups the shares are taken for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severities {
    CriticalAndHigh,
    All,
}

impl Severities {
    pub const BOTH: [Self; 2] = [Self::CriticalAndHigh, Self::All];

    pub fn words(self) -> &'static str {
        match self {
            Self::CriticalAndHigh => "critical and high",
            Self::All => "all severities",
        }
    }
}

/// The four shares, in the order [`shares`] gives them.
pub const LOST: &str = "steady problems it lacks";
pub const CROSSED: &str = "steady problems it rates on the other side of critical and high";
pub const HELD: &str = "steady problems it alone holds for review";
pub const NEW: &str = "its problems that no baseline run has";
const MEASURES: [&str; 4] = [LOST, CROSSED, HELD, NEW];

/// How one run reports a problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    /// Critical or high.
    pub major: bool,
    pub held: bool,
}

/// One problem, run by run: `None` in a run that does not report it.
pub type Problem = Vec<Option<Report>>;

/// What a group of problems says about the judged run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Within,
    Outside,
    /// Too few steady problems to tell the one from the other. This is no pass.
    TooFew,
}

/// One pair of the baseline's runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Widest {
    /// The numbers of the two runs.
    pub runs: [usize; 2],
    pub percent: f64,
}

/// One share of the judged run beside the baseline's own.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Measure {
    pub what: &'static str,
    pub judged: Share,
    /// The mean of the same share between the baseline's runs, each against each other.
    pub baseline_percent: f64,
    /// The pair of the baseline that differs most in it.
    pub widest_pair: Widest,
    /// The mean plus the margin.
    pub limit_percent: f64,
    pub within: bool,
}

/// The four shares for one group of severities.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Group {
    pub severities: &'static str,
    pub steady_problems: usize,
    pub answer: Answer,
    pub measures: Vec<Measure>,
}

/// A problem of the baseline that the judged run lacks or rates lower.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Lost {
    #[serde(flatten)]
    pub place: Place,
    /// The runs of the baseline that report it.
    pub found_in: Vec<usize>,
}

/// The verdict on one run.
#[derive(Debug, Clone, Serialize)]
pub struct Baseline {
    /// The number of the judged run.
    pub run: usize,
    /// The numbers of the baseline's runs.
    pub baseline_runs: Vec<usize>,
    pub margin_points: u32,
    /// The fewest steady problems each group needs for an answer.
    pub needed: usize,
    /// `None` when no verdict can be given, with the reason in `not_judged`.
    pub answer: Option<Answer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_judged: Option<String>,
    /// A group is left out when none of the runs reports a problem of it.
    pub groups: Vec<Group>,
    /// Every problem that is critical or high in a run of the baseline and that the judged run
    /// does not report, whatever the verdict.
    pub lost_critical_and_high: Vec<Lost>,
    /// The same for those the judged run reports below high.
    pub lowered_critical_and_high: Vec<Lost>,
}

/// The four shares of `run` against `others`, as [`MEASURES`] names them.
pub fn shares(
    problems: &[Problem],
    others: &[usize],
    run: usize,
    severities: Severities,
) -> [Share; 4] {
    let mut out = [Share::default(); 4];
    let mut add = |measure: usize, counts: bool| {
        out[measure].of += 1;
        out[measure].differ += usize::from(counts);
    };
    let all = severities == Severities::All;
    for problem in problems {
        let here = problem[run];
        let there = || others.iter().filter_map(|&o| problem[o]);
        let found = there().count();
        if here.is_some_and(|r| all || r.major) {
            add(3, found == 0);
        }
        let steady = 2 * found > others.len();
        if !steady || !(all || there().any(|r| r.major)) {
            continue;
        }
        add(0, here.is_none());
        let Some(here) = here else { continue };
        // Where the others do not agree on the side there is no other side.
        for side in [true, false] {
            if there().all(|r| r.major == side) {
                add(1, here.major != side);
            }
        }
        if !there().any(|r| r.held) {
            add(2, here.held);
        }
    }
    out
}

/// The verdict of each group on `run`, against the runs `0..baseline` of `problems`. `number` gives
/// the number a run is shown with.
pub fn judge(
    problems: &[Problem],
    baseline: usize,
    run: usize,
    margin: Margin,
    number: &dyn Fn(usize) -> usize,
) -> Vec<Group> {
    let of: Vec<usize> = (0..baseline).collect();
    let pairs: Vec<[usize; 2]> = (0..baseline)
        .flat_map(|x| (x + 1..baseline).map(move |y| [x, y]))
        .collect();
    let mut groups = Vec::new();
    for severities in Severities::BOTH {
        let judged = shares(problems, &of, run, severities);
        let [lost, _, _, new] = &judged;
        if lost.of == 0 && new.of == 0 && nothing_of(problems, &of, severities) {
            continue;
        }
        // Each pair both ways: what the second lacks of the first, and the first of the second.
        let between: Vec<[f64; 4]> = pairs
            .iter()
            .map(|&[x, y]| {
                let there = shares(problems, &[x], y, severities);
                let back = shares(problems, &[y], x, severities);
                std::array::from_fn(|m| (there[m].percent() + back[m].percent()) / 2.0)
            })
            .collect();
        let measures: Vec<Measure> = MEASURES
            .into_iter()
            .enumerate()
            .map(|(m, what)| {
                let mean = between.iter().map(|b| b[m]).sum::<f64>() / between.len().max(1) as f64;
                let widest = (0..pairs.len())
                    .max_by(|&p, &q| between[p][m].total_cmp(&between[q][m]))
                    .map_or(([0, 0], 0.0), |p| (pairs[p], between[p][m]));
                let limit = mean + f64::from(margin.points());
                Measure {
                    what,
                    judged: judged[m],
                    baseline_percent: mean,
                    widest_pair: Widest {
                        runs: widest.0.map(number),
                        percent: widest.1,
                    },
                    limit_percent: limit,
                    // The shares are fractions: equal ones may differ in the last digit.
                    within: judged[m].percent() <= limit + 1e-9,
                }
            })
            .collect();
        groups.push(Group {
            severities: severities.words(),
            steady_problems: lost.of,
            answer: if lost.of < margin.needed() {
                Answer::TooFew
            } else if measures.iter().all(|m| m.within) {
                Answer::Within
            } else {
                Answer::Outside
            },
            measures,
        });
    }
    groups
}

/// Whether no run of `runs` reports a problem of the group.
fn nothing_of(problems: &[Problem], runs: &[usize], severities: Severities) -> bool {
    !problems.iter().any(|p| {
        runs.iter()
            .filter_map(|&r| p[r])
            .any(|r| r.major || severities == Severities::All)
    })
}

/// The answer over all groups: one outside is outside, and one without an answer is no pass.
pub fn overall(groups: &[Group]) -> Answer {
    let any = |answer| groups.iter().any(|g| g.answer == answer);
    if any(Answer::Outside) {
        Answer::Outside
    } else if groups.is_empty() || any(Answer::TooFew) {
        Answer::TooFew
    } else {
        Answer::Within
    }
}

/// Why the runs of the baseline are none: what they differ in must come from the answers alone.
fn no_baseline(baseline: &[LoadedRun]) -> Vec<String> {
    let Some((first, others)) = baseline.split_first() else {
        return Vec::new();
    };
    others
        .iter()
        .map(|other| (other, differences(first, other)))
        .filter(|(_, differ)| !differ.is_empty())
        .map(|(other, differ)| {
            format!(
                "runs {} and {} are no baseline, because it needs runs with equal settings: {}",
                first.number,
                other.number,
                differ.join(", ")
            )
        })
        .collect()
}

/// Why a run cannot be judged, or be judged against: a failed part, a rule that was not assessed
/// or a reused answer makes the runs differ, or agree, for another reason than the model's answers.
/// A row in `facts` says why the code could not be assessed there, and every run holds the same
/// one, so none of them missed anything.
fn not_judged(run: &LoadedRun, facts: &BTreeSet<NotAssessedRow>) -> Vec<String> {
    let mut out = Vec::new();
    let n = run.number;
    if run.failed_part_changes_problems() {
        out.push(format!(
            "a part of run {n} failed, and what it did not read is no difference between answers"
        ));
    }
    let rules: BTreeSet<String> = run
        .not_assessed()
        .iter()
        .filter(|row| !facts.contains(row))
        .map(NotAssessedRow::name)
        .collect();
    if !rules.is_empty() {
        let rules: Vec<String> = rules.into_iter().collect();
        out.push(format!("run {n} did not assess {}", rules.join(", ")));
    }
    if run.files_reused() > 0 {
        out.push(format!(
            "run {n} took the problems of {} from an earlier inspection, so they are no answer of \
             its own (start a run with `--full` for this)",
            crate::arch_proof::counted(run.files_reused(), "file", "files")
        ));
    }
    out
}

/// The verdict on every run after the first `baseline` ones, which are the baseline. `found` is
/// every problem as the row of each run that reports it, from [`super::differ::group`].
pub fn baselines(
    runs: &[LoadedRun],
    found: &[BTreeMap<usize, usize>],
    baseline: usize,
    margin: Margin,
) -> Vec<Baseline> {
    let problems: Vec<Problem> = found
        .iter()
        .map(|rows| {
            (0..runs.len())
                .map(|run| {
                    let row = &runs[run].problems[*rows.get(&run)?];
                    Some(Report {
                        major: major(row),
                        held: row_has_a_hold_of_its_own(row),
                    })
                })
                .collect()
        })
        .collect();
    let of = &runs[..baseline];
    // A critical or high problem of the baseline that the judged run reports as `gone` says.
    let named = |run: usize, gone: &dyn Fn(Option<Report>) -> bool| -> Vec<Lost> {
        let mut out: Vec<Lost> = found
            .iter()
            .zip(&problems)
            .filter(|(_, p)| gone(p[run]))
            .filter_map(|(rows, p)| {
                let first = (0..baseline).find(|&b| p[b].is_some_and(|r| r.major))?;
                Some(Lost {
                    place: place(&runs[first].problems[rows[&first]]),
                    found_in: (0..baseline)
                        .filter(|&b| p[b].is_some())
                        .map(|b| runs[b].number)
                        .collect(),
                })
            })
            .collect();
        out.sort_by(|a, b| a.place.position().cmp(&b.place.position()));
        out
    };
    (baseline..runs.len())
        .map(|run| {
            let judged = &runs[run];
            let all = || of.iter().chain([judged]);
            let facts = all()
                .map(|r| {
                    let rows = r.not_assessed().into_iter();
                    rows.filter(NotAssessedRow::is_a_fact_about_the_code)
                        .collect::<BTreeSet<_>>()
                })
                .reduce(|x, y| &x & &y)
                .unwrap_or_default();
            let mut why = no_baseline(of);
            why.extend(all().flat_map(|r| not_judged(r, &facts)));
            let groups = judge(&problems, baseline, run, margin, &|r| runs[r].number);
            Baseline {
                run: judged.number,
                baseline_runs: of.iter().map(|r| r.number).collect(),
                margin_points: margin.points(),
                needed: margin.needed(),
                answer: why.is_empty().then(|| overall(&groups)),
                not_judged: (!why.is_empty()).then(|| why.join("; ")),
                groups,
                lost_critical_and_high: named(run, &|r| r.is_none()),
                lowered_critical_and_high: named(run, &|r| r.is_some_and(|r| !r.major)),
            }
        })
        .collect()
}
