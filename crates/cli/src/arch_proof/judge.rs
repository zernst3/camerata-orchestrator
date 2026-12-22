//! The compare: one run against the keys, rule by rule, then several runs against the bar.
//!
//! In one run, for each rule a key proves, over every key whose app the run inspected:
//!
//! - a planted case is **found** when a reported row of the rule sits on one of its places, or
//!   points to one (a row's other places count), within the slack;
//! - a planted case no such row sits on is **missed**;
//! - a reported row of the rule anywhere else is **wrongly reported**: on the twin, on a trap
//!   or at a place nothing is planted;
//! - the severity of each found case is checked against the rule's range: the corpus's when the
//!   build has the rule, else the story's from the key.
//!
//! Over the runs, a rule **passes the bar** when it was judged in at least `bar` runs, every
//! planted case was found in every one of them and nothing of the rule was wrongly reported in
//! any of them. A rule judged in fewer runs has not enough runs, never a pass.

use std::collections::{BTreeMap, BTreeSet};

use super::key::{rules_of, Expect, Lines, ResolvedCase, ResolvedKey, SeverityRange};
use super::rows::{app_of, Row, RunInput};

/// Where a severity range comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeFrom {
    /// The corpus of this build has the rule.
    Corpus,
    /// The rule is not in this build: the range the story gives.
    Story,
}

/// The severity range of each rule the corpus has, from its floor and ceiling. A rule with
/// only one of them is open at the other end.
pub type CorpusRanges = BTreeMap<String, SeverityRange>;

/// Where a wrong report sits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WrongAt {
    /// Anywhere in the twin.
    Twin,
    /// On a trap of the app: the trap's case id.
    Trap(String),
    /// A place of the app where nothing is planted for the rule.
    Unplanted,
}

/// A row of a rule reported where it must not be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wrong {
    pub app: String,
    pub path: String,
    pub line: usize,
    pub severity: String,
    pub at: WrongAt,
}

/// A planted case a row reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub case: String,
    pub severity: String,
    pub in_range: bool,
    /// How many rows of the rule sit on the case (more than one is one cause told twice).
    pub rows: usize,
}

/// A planted case nothing reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missed {
    pub case: String,
    pub app: String,
    /// The case's first place, as `file:line`.
    pub at: String,
}

/// One rule in one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleRun {
    pub rule: String,
    /// Whether the run inspected an app of the rule at all.
    pub judged: bool,
    pub found: Vec<Found>,
    pub missed: Vec<Missed>,
    pub wrong: Vec<Wrong>,
    /// Rows of the rule that say it was not assessed, in an app of the rule or its twin.
    pub not_assessed: usize,
}

/// One run against the keys. A key is judged only when the run inspected both its app and its
/// twin: one of them alone proves nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunResult {
    pub run: String,
    pub rules: Vec<RuleRun>,
    /// Reported rows of rules no key proves, by app, in the apps of the keys.
    pub outside_the_key: BTreeMap<String, usize>,
    /// The keys the run did not judge, by app, because it did not inspect the app or its twin.
    pub apps_not_in_run: Vec<String>,
}

/// Judge one run.
pub fn judge_run(run: &str, input: &RunInput, keys: &[ResolvedKey], slack: usize) -> RunResult {
    let inspected: BTreeSet<&str> = input.repos.iter().map(|r| app_of(r)).collect();
    let (judged, skipped): (Vec<&ResolvedKey>, Vec<&ResolvedKey>) = keys
        .iter()
        .partition(|k| inspected.contains(k.app.as_str()) && inspected.contains(k.twin.as_str()));
    let key_rules = rules_of(keys);
    let reports: Vec<&Row> = input.rows.iter().filter(|r| r.is_report()).collect();

    let mut rules = Vec::new();
    for rule in key_rules.keys() {
        let mut out = RuleRun {
            rule: rule.clone(),
            judged: false,
            found: Vec::new(),
            missed: Vec::new(),
            wrong: Vec::new(),
            not_assessed: 0,
        };
        for key in judged
            .iter()
            .filter(|k| k.rules.iter().any(|r| &r.id == rule))
        {
            out.judged = true;
            judge_key(key, rule, &input.rows, &reports, slack, &mut out);
        }
        rules.push(out);
    }

    let mut outside_the_key = BTreeMap::new();
    for key in &judged {
        for app in [&key.app, &key.twin] {
            let count = reports
                .iter()
                .filter(|r| r.app() == app.as_str())
                .flat_map(|r| &r.rules)
                .filter(|id| !key_rules.contains_key(id.as_str()))
                .count();
            if count > 0 {
                outside_the_key.insert(app.clone(), count);
            }
        }
    }
    RunResult {
        run: run.to_string(),
        rules,
        outside_the_key,
        apps_not_in_run: skipped.iter().map(|k| k.app.clone()).collect(),
    }
}

/// Whether `line` of `path` is on `lines`, within the slack.
fn on(lines: &Lines, path: &str, line: usize, slack: usize) -> bool {
    lines.file == path.trim_start_matches("./")
        && line + slack >= lines.first
        && line <= lines.last + slack
}

/// Whether a row, at its own place or at one of its other places in `app`, sits on `places`.
fn row_on(row: &Row, app: &str, places: &[Lines], slack: usize) -> bool {
    let primary = row.app() == app && places.iter().any(|p| on(p, &row.path, row.line, slack));
    primary
        || row
            .also
            .iter()
            .any(|a| app_of(&a.repo) == app && places.iter().any(|p| on(p, &a.path, a.line, slack)))
}

/// Judge one rule over one key: its planted cases in the app, and every row of it in the app
/// and the twin.
fn judge_key(
    key: &ResolvedKey,
    rule: &str,
    rows: &[Row],
    reports: &[&Row],
    slack: usize,
    out: &mut RuleRun,
) {
    let range = key
        .rules
        .iter()
        .find(|r| r.id == rule)
        .map(|r| r.severity)
        .expect("the key lists the rule");
    let of_rule = |r: &&Row| r.rules.iter().any(|id| id == rule);
    let in_app: Vec<&Row> = reports
        .iter()
        .copied()
        .filter(of_rule)
        .filter(|r| r.app() == key.app || r.also.iter().any(|a| app_of(&a.repo) == key.app))
        .collect();
    let planted: Vec<&ResolvedCase> = key
        .cases
        .iter()
        .filter(|c| c.rule == rule && c.expect == Expect::Finding)
        .collect();

    for case in &planted {
        let hits: Vec<&&Row> = in_app
            .iter()
            .filter(|r| row_on(r, &key.app, &case.places, slack))
            .collect();
        match hits.first() {
            Some(first) => out.found.push(Found {
                case: case.id.clone(),
                severity: first.severity.clone(),
                in_range: range.holds(&first.severity),
                rows: hits.len(),
            }),
            None => {
                let at = &case.places[0];
                out.missed.push(Missed {
                    case: case.id.clone(),
                    app: key.app.clone(),
                    at: format!("{}:{}", at.file, at.first),
                });
            }
        }
    }

    for row in &in_app {
        if planted
            .iter()
            .any(|c| row_on(row, &key.app, &c.places, slack))
        {
            continue;
        }
        let trap = key
            .cases
            .iter()
            .filter(|c| c.expect == Expect::NoFinding)
            .find(|c| row_on(row, &key.app, &c.places, slack));
        out.wrong.push(Wrong {
            app: key.app.clone(),
            path: row.path.clone(),
            line: row.line,
            severity: row.severity.clone(),
            at: trap.map_or(WrongAt::Unplanted, |c| WrongAt::Trap(c.id.clone())),
        });
    }
    for row in in_twin(reports, rule, &key.twin) {
        out.wrong.push(Wrong {
            app: key.twin.clone(),
            path: row.path.clone(),
            line: row.line,
            severity: row.severity.clone(),
            at: WrongAt::Twin,
        });
    }
    out.not_assessed += rows
        .iter()
        .filter(|r| r.kind == "not_assessed")
        .filter(|r| r.rules.iter().any(|id| id == rule))
        .filter(|r| r.app() == key.app || r.app() == key.twin)
        .count();
}

/// What the bar says of a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Every planted case found in every run, nothing wrongly reported, enough runs.
    Passes,
    /// Below the bar, with each reason.
    Below(Vec<String>),
    /// Judged in fewer runs than the bar asks.
    NotEnoughRuns { judged: usize, bar: usize },
}

/// One rule over every run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleVerdict {
    pub rule: String,
    pub story: u32,
    pub range: SeverityRange,
    pub range_from: RangeFrom,
    /// The runs that inspected an app of the rule.
    pub runs_judged: usize,
    /// Each planted case and the number of judged runs that found it.
    pub cases: Vec<(String, usize)>,
    pub missed: Vec<(String, Missed)>,
    pub wrong: Vec<(String, Wrong)>,
    /// Found cases whose severity was outside the range, over every run.
    pub severity_outside: usize,
    /// Found cases over every run.
    pub severity_checked: usize,
    pub verdict: Verdict,
}

/// Judge every rule of the keys over the runs with the bar.
pub fn verdicts(
    runs: &[RunResult],
    keys: &[ResolvedKey],
    corpus: &CorpusRanges,
    bar: usize,
) -> Vec<RuleVerdict> {
    let bar = bar.max(1);
    let mut out = Vec::new();
    for (id, rule) in rules_of(keys) {
        let (range, range_from) = match corpus.get(&id) {
            Some(range) => (*range, RangeFrom::Corpus),
            None => (rule.severity, RangeFrom::Story),
        };
        let planted: Vec<String> = keys
            .iter()
            .flat_map(|k| &k.cases)
            .filter(|c| c.rule == id && c.expect == Expect::Finding)
            .map(|c| c.id.clone())
            .collect();
        let judged: Vec<(&RunResult, &RuleRun)> = runs
            .iter()
            .filter_map(|run| {
                let r = run.rules.iter().find(|r| r.rule == id && r.judged)?;
                Some((run, r))
            })
            .collect();
        let cases: Vec<(String, usize)> = planted
            .iter()
            .map(|case| {
                let n = judged
                    .iter()
                    .filter(|(_, r)| r.found.iter().any(|f| &f.case == case))
                    .count();
                (case.clone(), n)
            })
            .collect();
        let missed = judged
            .iter()
            .flat_map(|(run, r)| r.missed.iter().map(|m| (run.run.clone(), m.clone())))
            .collect::<Vec<_>>();
        let wrong = judged
            .iter()
            .flat_map(|(run, r)| r.wrong.iter().map(|w| (run.run.clone(), w.clone())))
            .collect::<Vec<_>>();
        let found: Vec<&Found> = judged.iter().flat_map(|(_, r)| &r.found).collect();
        let severity_checked = found.len();
        let severity_outside = found.iter().filter(|f| !range.holds(&f.severity)).count();

        let verdict = if judged.len() < bar {
            Verdict::NotEnoughRuns {
                judged: judged.len(),
                bar,
            }
        } else {
            let mut reasons: Vec<String> = cases
                .iter()
                .filter(|(_, n)| *n < judged.len())
                .map(|(case, n)| format!("{case} found in {n} of {}", super::runs(judged.len())))
                .collect();
            if !wrong.is_empty() {
                reasons.push(format!("{} rows wrongly reported", wrong.len()));
            }
            if reasons.is_empty() {
                Verdict::Passes
            } else {
                Verdict::Below(reasons)
            }
        };
        out.push(RuleVerdict {
            rule: id,
            story: rule.story,
            range,
            range_from,
            runs_judged: judged.len(),
            cases,
            missed,
            wrong,
            severity_outside,
            severity_checked,
            verdict,
        });
    }
    out
}

/// The reported rows of `rule` in the twin.
fn in_twin<'a>(
    reports: &'a [&'a Row],
    rule: &'a str,
    twin: &'a str,
) -> impl Iterator<Item = &'a Row> {
    reports
        .iter()
        .copied()
        .filter(move |r| r.app() == twin && r.rules.iter().any(|id| id == rule))
}
