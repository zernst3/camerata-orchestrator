//! The compare: one run against the keys, rule by rule, then several runs against the bar.
//!
//! In one run, for each rule a key proves, over every key whose app the run inspected:
//!
//! - a planted case is **found** when a reported row of the rule sits on one of its places, or
//!   points to one (a row's other places count), within the slack;
//! - a planted case no such row sits on is **missed**; when a row filed under another rule cites
//!   the case's rule and sits on the case, the miss is named "found, filed under" that rule, and
//!   it still counts as missed;
//! - a reported row of the rule anywhere else is **wrongly reported**: on the twin, on a trap
//!   or at a place nothing is planted;
//! - the severity of each found case is checked against the rule's range: the corpus's when the
//!   build has the rule, else the story's from the key.
//!
//! Over the runs, a rule **passes the bar** when it was judged in at least `bar` runs, every
//! planted case was found in every one of them and nothing of the rule was wrongly reported in
//! any of them. A rule judged in fewer runs has not enough runs, never a pass.

use std::collections::{BTreeMap, BTreeSet};

use super::key::{rules_of, Expect, Lines, ResolvedCase, ResolvedKey, Severity, SeverityRange};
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

/// A planted case no row of its rule reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missed {
    pub case: String,
    pub app: String,
    /// The case's first place, as `file:line`.
    pub at: String,
    /// A row filed under another rule that cites this case's rule and sits on the case. It is
    /// named, so a person can see the case was found under a neighbour, and it is still a miss.
    pub filed_under: Option<FiledUnder>,
}

/// Where a case was found under a neighbour rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiledUnder {
    /// The rule the row is filed under.
    pub rule: String,
    /// The row's place, as `app file:line`.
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
    /// Rows of the rule that say it was not assessed, in an app of the rule or its twin, other
    /// than at a place the key expects not to be followed. Not assessed is never a pass: a run
    /// with one does not count for the rule.
    pub not_assessed: Vec<NotAssessedAt>,
    /// The places not followed where the run said so, with a reason.
    pub said: Vec<String>,
    /// The places not followed where the run said nothing: a silent miss.
    pub silent: Vec<Missed>,
}

/// Where a run said a rule was not assessed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotAssessedAt {
    pub app: String,
    /// `file:line`.
    pub at: String,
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
    /// How many times a row was looked at: the measure of the compare's work, which the real
    /// size test of #1661 holds to a limit.
    pub work: usize,
}

/// Judge one run. The rows are read once and sorted by rule, so the work grows with the rows
/// and the cases of a rule, not with the rows times the rules.
pub fn judge_run(run: &str, input: &RunInput, keys: &[ResolvedKey], slack: usize) -> RunResult {
    let inspected: BTreeSet<&str> = input.repos.iter().map(|r| app_of(r)).collect();
    let (judged, skipped): (Vec<&ResolvedKey>, Vec<&ResolvedKey>) = keys.iter().partition(|k| {
        k.apps()
            .into_iter()
            .chain(k.twins())
            .all(|r| inspected.contains(r))
    });
    let key_rules = rules_of(keys);
    let judged_apps: BTreeSet<&str> = judged
        .iter()
        .flat_map(|k| k.apps().into_iter().chain(k.twins()))
        .collect();

    let mut work = 0;
    // The rows of each rule of the keys, and the count of other rules reported in each judged app.
    let mut of_rule: BTreeMap<&str, Vec<&Row>> = BTreeMap::new();
    // The rows that cite a rule of the keys without being filed under it.
    let mut citing: BTreeMap<&str, Vec<&Row>> = BTreeMap::new();
    let mut outside_the_key: BTreeMap<String, usize> = BTreeMap::new();
    for row in &input.rows {
        work += 1;
        for id in &row.cited {
            if key_rules.contains_key(id.as_str()) && !row.rules.contains(id) {
                citing.entry(id.as_str()).or_default().push(row);
            }
        }
        for id in &row.rules {
            if key_rules.contains_key(id.as_str()) {
                of_rule.entry(id.as_str()).or_default().push(row);
            } else if row.is_report() && judged_apps.contains(row.app()) {
                *outside_the_key.entry(row.app().to_string()).or_default() += 1;
            }
        }
    }

    let mut rules = Vec::new();
    for rule in key_rules.keys() {
        let mut out = RuleRun {
            rule: rule.clone(),
            judged: false,
            found: Vec::new(),
            missed: Vec::new(),
            wrong: Vec::new(),
            not_assessed: Vec::new(),
            said: Vec::new(),
            silent: Vec::new(),
        };
        let rows = of_rule.get(rule.as_str()).map_or(&[][..], Vec::as_slice);
        let neighbours = citing.get(rule.as_str()).map_or(&[][..], Vec::as_slice);
        for key in judged
            .iter()
            .filter(|k| k.rules.iter().any(|r| &r.id == rule))
        {
            out.judged = true;
            work += judge_key(key, rule, rows, neighbours, slack, &mut out);
        }
        rules.push(out);
    }

    RunResult {
        run: run.to_string(),
        rules,
        outside_the_key,
        apps_not_in_run: skipped.iter().map(|k| k.app.clone()).collect(),
        work,
    }
}

/// Whether `line` of `path` is on `lines`, within the slack.
fn on(lines: &Lines, path: &str, line: usize, slack: usize) -> bool {
    lines.file == path.trim_start_matches("./")
        && line + slack >= lines.first
        && line <= lines.last + slack
}

/// Whether a row, at its own place or at one of its other places, sits on `places`, each in its
/// own repository.
fn row_on(row: &Row, places: &[Lines], slack: usize) -> bool {
    let at = |repo: &str, path: &str, line: usize| {
        places
            .iter()
            .any(|p| p.app == repo && on(p, path, line, slack))
    };
    at(row.app(), &row.path, row.line)
        || row
            .also
            .iter()
            .any(|a| at(app_of(&a.repo), &a.path, a.line))
}

/// Judge one rule over one key: its planted cases and its places not followed in the app and its
/// server, and every row of it there and in the twins. `rows` are the rows of the rule;
/// `neighbours` the rows filed under another rule that cite it. Returns the work: the rows looked
/// at.
fn judge_key(
    key: &ResolvedKey,
    rule: &str,
    rows: &[&Row],
    neighbours: &[&Row],
    slack: usize,
    out: &mut RuleRun,
) -> usize {
    let range = key
        .rules
        .iter()
        .find(|r| r.id == rule)
        .map(|r| r.severity)
        .expect("the key lists the rule");
    let apps = key.apps();
    let twins = key.twins();
    let mut work = rows.len();
    let reports: Vec<&Row> = rows.iter().copied().filter(|r| r.is_report()).collect();
    let in_app: Vec<&Row> = reports
        .iter()
        .copied()
        .filter(|r| {
            apps.contains(&r.app()) || r.also.iter().any(|a| apps.contains(&app_of(&a.repo)))
        })
        .collect();
    let planted: Vec<&ResolvedCase> = key
        .cases
        .iter()
        .filter(|c| c.rule == rule && c.expect == Expect::Finding)
        .collect();

    let not_followed: Vec<&ResolvedCase> = key
        .cases
        .iter()
        .filter(|c| c.rule == rule && c.expect == Expect::NotFollowed)
        .collect();
    // A row may sit on a trap or a place not followed of any rule.
    let traps = key
        .cases
        .iter()
        .filter(|c| c.expect != Expect::Finding)
        .count();
    // Each row of the app against each planted case, then against the planted cases and traps,
    // and each row of the rule against each place not followed.
    work += in_app.len() * (planted.len() * 2 + traps) + rows.len() * not_followed.len();
    for case in &planted {
        let hits: Vec<&&Row> = in_app
            .iter()
            .filter(|r| row_on(r, &case.places, slack))
            .collect();
        match hits.first() {
            Some(first) => out.found.push(Found {
                case: case.id.clone(),
                severity: first.severity.clone(),
                in_range: range.holds(&first.severity),
                rows: hits.len(),
            }),
            None => {
                work += neighbours.len();
                let filed_under = neighbours
                    .iter()
                    .find(|r| r.is_report() && row_on(r, &case.places, slack))
                    .map(|r| FiledUnder {
                        rule: r.rules[0].clone(),
                        at: format!("{} {}:{}", r.app(), r.path, r.line),
                    });
                out.missed.push(Missed {
                    filed_under,
                    ..missed(case)
                });
            }
        }
    }
    for case in &not_followed {
        let said = rows.iter().any(|r| {
            r.kind == "not_assessed"
                && !r.reason.trim().is_empty()
                && row_on(r, &case.places, slack)
        });
        if said {
            out.said.push(case.id.clone());
        } else {
            out.silent.push(missed(case));
        }
    }

    for row in &in_app {
        if planted.iter().any(|c| row_on(row, &c.places, slack)) {
            continue;
        }
        let trap = key
            .cases
            .iter()
            .filter(|c| c.expect != Expect::Finding)
            .find(|c| row_on(row, &c.places, slack));
        let app = if apps.contains(&row.app()) {
            row.app()
        } else {
            key.app.as_str()
        };
        out.wrong.push(Wrong {
            app: app.to_string(),
            path: row.path.clone(),
            line: row.line,
            severity: row.severity.clone(),
            at: trap.map_or(WrongAt::Unplanted, |c| WrongAt::Trap(c.id.clone())),
        });
    }
    for row in reports.iter().filter(|r| twins.contains(&r.app())) {
        out.wrong.push(Wrong {
            app: row.app().to_string(),
            path: row.path.clone(),
            line: row.line,
            severity: row.severity.clone(),
            at: WrongAt::Twin,
        });
    }
    out.not_assessed.extend(
        rows.iter()
            .filter(|r| r.kind == "not_assessed")
            .filter(|r| apps.contains(&r.app()) || twins.contains(&r.app()))
            // Saying, with a reason, that a place the key expects not to be followed was not
            // followed is the answer that case asks for, not a gap in the run.
            .filter(|r| {
                r.reason.trim().is_empty()
                    || !not_followed.iter().any(|c| row_on(r, &c.places, slack))
            })
            .map(|r| NotAssessedAt {
                app: r.app().to_string(),
                at: format!("{}:{}", r.path, r.line),
            }),
    );
    work
}

/// A case nothing reported, at its first place.
fn missed(case: &ResolvedCase) -> Missed {
    let at = &case.places[0];
    Missed {
        case: case.id.clone(),
        app: at.app.clone(),
        at: format!("{}:{}", at.file, at.first),
        filed_under: None,
    }
}

/// The bar a rule must clear to land (#1663): the number of runs, and the shares of tries that
/// must find a case where the table asks for less than every one. Every open high and critical
/// case is found in every run; sealed high and critical cases in at least `sealed_share` of 100
/// tries (case and run); medium and low cases in at least `minor_share` of 100; and a twin, a trap
/// or a place where nothing is planted is never reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bar {
    pub runs: usize,
    pub sealed_share: u8,
    pub minor_share: u8,
}

/// The share of tries the table asks of sealed high and critical cases.
pub const SEALED_SHARE: u8 = 90;
/// The share of tries the table asks of medium and low cases.
pub const MINOR_SHARE: u8 = 80;

impl From<usize> for Bar {
    /// A bar of `runs` runs with the table's shares.
    fn from(runs: usize) -> Self {
        Bar {
            runs,
            sealed_share: SEALED_SHARE,
            minor_share: MINOR_SHARE,
        }
    }
}

/// How the bar holds a planted case, by its severity and its key's set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseClass {
    /// High or critical, open set: found in every run.
    Major,
    /// High or critical, sealed set: found in the sealed share of tries.
    SealedMajor,
    /// Medium or low: found in the minor share of tries.
    Minor,
}

impl CaseClass {
    /// The class of a case of `severity` in an open or a sealed key.
    pub fn of(severity: Severity, sealed: bool) -> Self {
        match (severity >= Severity::High, sealed) {
            (true, false) => CaseClass::Major,
            (true, true) => CaseClass::SealedMajor,
            (false, _) => CaseClass::Minor,
        }
    }

    /// The words for the class in the report.
    pub fn words(self) -> &'static str {
        match self {
            CaseClass::Major => "high or critical",
            CaseClass::SealedMajor => "high or critical, sealed",
            CaseClass::Minor => "medium or low",
        }
    }
}

/// One planted case over the judged runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseTally {
    pub case: String,
    /// The judged runs that found it.
    pub found: usize,
    /// The runs that judged its key: those that inspected its app and its twin. A rule two keys
    /// share is judged in a run of either, and a case counts only in the runs of its own key.
    pub runs: usize,
    pub class: CaseClass,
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
    /// Each planted case, its class and the number of judged runs that found it.
    pub cases: Vec<CaseTally>,
    pub missed: Vec<(String, Missed)>,
    /// The places not followed where a run said nothing, by run.
    pub silent: Vec<(String, Missed)>,
    pub wrong: Vec<(String, Wrong)>,
    /// Each run in which the rule was not assessed in its app or twin, with the place: that run
    /// does not count for the rule.
    pub not_assessed: Vec<(String, NotAssessedAt)>,
    /// Found cases whose severity was outside the range, over every run.
    pub severity_outside: usize,
    /// Found cases over every run.
    pub severity_checked: usize,
    pub verdict: Verdict,
}

/// Judge every rule of the keys over the runs with the bar (a number of runs is a bar with the
/// table's shares).
pub fn verdicts(
    runs: &[RunResult],
    keys: &[ResolvedKey],
    corpus: &CorpusRanges,
    bar: impl Into<Bar>,
) -> Vec<RuleVerdict> {
    let bar = bar.into();
    let runs_needed = bar.runs.max(1);
    let mut out = Vec::new();
    for (id, rule) in rules_of(keys) {
        let (range, range_from) = match corpus.get(&id) {
            Some(range) => (*range, RangeFrom::Corpus),
            None => (rule.severity, RangeFrom::Story),
        };
        let planted: Vec<(&ResolvedKey, String, CaseClass)> = keys
            .iter()
            .flat_map(|k| k.cases.iter().map(move |c| (k, c)))
            .filter(|(_, c)| c.rule == id && c.expect == Expect::Finding)
            .map(|(k, c)| {
                let severity = c.severity.unwrap_or(range.max);
                (k, c.id.clone(), CaseClass::of(severity, k.sealed))
            })
            .collect();
        // Not assessed is never a pass: a run that says the rule was not assessed in its app or
        // twin does not count for the rule, and is named.
        let not_assessed: Vec<(String, NotAssessedAt)> = runs
            .iter()
            .flat_map(|run| {
                run.rules
                    .iter()
                    .filter(|r| r.rule == id && r.judged)
                    .flat_map(|r| {
                        r.not_assessed
                            .iter()
                            .map(|at| (run.run.clone(), at.clone()))
                    })
            })
            .collect();
        let judged: Vec<(&RunResult, &RuleRun)> = runs
            .iter()
            .filter_map(|run| {
                let r = run
                    .rules
                    .iter()
                    .find(|r| r.rule == id && r.judged && r.not_assessed.is_empty())?;
                Some((run, r))
            })
            .collect();
        let cases: Vec<CaseTally> = planted
            .iter()
            .map(|(key, case, class)| {
                let of_key: Vec<&RuleRun> = judged
                    .iter()
                    .filter(|(run, _)| !run.apps_not_in_run.contains(&key.app))
                    .map(|(_, r)| *r)
                    .collect();
                CaseTally {
                    case: case.clone(),
                    found: of_key
                        .iter()
                        .filter(|r| r.found.iter().any(|f| &f.case == case))
                        .count(),
                    runs: of_key.len(),
                    class: *class,
                }
            })
            .collect();
        // The fewest runs any case of the rule was judged in: the bar holds for every case. A
        // case of a key no run inspected (a rule two keys share) is not judged and is left out.
        let fewest = cases
            .iter()
            .map(|c| c.runs)
            .filter(|n| *n > 0)
            .min()
            .unwrap_or(judged.len());
        let missed = judged
            .iter()
            .flat_map(|(run, r)| r.missed.iter().map(|m| (run.run.clone(), m.clone())))
            .collect::<Vec<_>>();
        let wrong = judged
            .iter()
            .flat_map(|(run, r)| r.wrong.iter().map(|w| (run.run.clone(), w.clone())))
            .collect::<Vec<_>>();
        let silent = judged
            .iter()
            .flat_map(|(run, r)| r.silent.iter().map(|m| (run.run.clone(), m.clone())))
            .collect::<Vec<_>>();
        let found: Vec<&Found> = judged.iter().flat_map(|(_, r)| &r.found).collect();
        let severity_checked = found.len();
        let severity_outside = found.iter().filter(|f| !range.holds(&f.severity)).count();

        let verdict = if judged.len().min(fewest) < runs_needed {
            Verdict::NotEnoughRuns {
                judged: judged.len().min(fewest),
                bar: runs_needed,
            }
        } else {
            let mut reasons: Vec<String> = cases
                .iter()
                .filter(|c| c.class == CaseClass::Major && c.found < c.runs)
                .map(|c| format!("{} found in {} of {}", c.case, c.found, super::runs(c.runs)))
                .collect();
            for (class, share, words) in [
                (
                    CaseClass::SealedMajor,
                    bar.sealed_share,
                    "sealed high and critical cases",
                ),
                (CaseClass::Minor, bar.minor_share, "medium and low cases"),
            ] {
                let of_class: Vec<&CaseTally> = cases.iter().filter(|c| c.class == class).collect();
                let tries: usize = of_class.iter().map(|c| c.runs).sum();
                let found: usize = of_class.iter().map(|c| c.found).sum();
                // found / tries < share / 100, in whole numbers.
                if tries > 0 && found * 100 < usize::from(share) * tries {
                    reasons.push(format!(
                        "{words} found in {found} of {}, the bar is {share} of 100",
                        super::counted(tries, "try", "tries")
                    ));
                }
            }
            // A place not followed is held like an open high case: said in every run.
            let mut quiet: BTreeMap<&str, usize> = BTreeMap::new();
            for (_, m) in &silent {
                *quiet.entry(m.case.as_str()).or_default() += 1;
            }
            for (case, n) in quiet {
                reasons.push(format!(
                    "{case} said nothing in {n} of {}",
                    super::runs(judged.len())
                ));
            }
            if !wrong.is_empty() {
                reasons.push(format!(
                    "{} wrongly reported",
                    super::counted(wrong.len(), "row", "rows")
                ));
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
            silent,
            wrong,
            not_assessed,
            severity_outside,
            severity_checked,
            verdict,
        });
    }
    out
}
