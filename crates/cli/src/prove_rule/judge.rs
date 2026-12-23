//! What one repetition shows. The compare with the key is [`crate::arch_proof::judge::judge_run`]:
//! this module only gives it the rows of the two inspections as one run over `fault` and `right`.

use camerata_server::onboard::ScanReport;
use camerata_server::rule_fit::not_judged_ids;
use serde::{Deserialize, Serialize};

use crate::arch_proof::judge::{judge_run, row_on, WrongAt};
use crate::arch_proof::key::{Expect, Lines, ResolvedKey};
use crate::arch_proof::rows::{saved_row, AlsoAt, Row, RunInput};
use crate::arch_proof::DEFAULT_SLACK;
use crate::run_compare::load::{changes_problems, failed_parts};

use super::case::{FAULT, RIGHT};

/// What a repetition came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The fault was found and nothing else was reported under the rule.
    Passed,
    /// The fault was missed or something was wrongly reported.
    Failed,
    /// Control run: nothing was reported on the planted place.
    NotFound,
    /// Control run: the planted place was reported under another rule or none. The finder writes
    /// down what it sees before it reads the rules, so this tells about the case and is no failure.
    SeenWithoutTheRule,
    /// Control run: a row is filed under the rule although its text was gone, so the id or the
    /// code alone pulls a finding to it. The control failed.
    PulledToTheRule,
    /// An inspection did not finish or did not assess the rule, so it shows nothing.
    NotJudged,
}

/// One reported row, as the result lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    /// `fault` or `right`.
    pub side: String,
    /// The repository and the file, then the line.
    pub at: String,
    pub severity: String,
    /// The rule it is filed under; for a rule the model named itself, that name.
    pub rule: String,
    /// What the place is: `planted`, `look-alike` or `elsewhere`.
    pub on: String,
}

/// The judgement of one repetition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judgement {
    pub verdict: Verdict,
    /// The severity the planted fault was reported at under the rule; `None` when it was not found.
    pub found_severity: Option<String>,
    /// Rows of the rule where it must report nothing.
    pub wrong: Vec<Place>,
    /// Rows under other rules or under none. They decide nothing for the rule.
    pub others: Vec<Place>,
    /// Why the repetition shows nothing.
    pub not_judged: Vec<String>,
}

/// Why an inspection cannot be judged, one line each; empty when it can.
pub fn unfinished(side: &str, report: &ScanReport) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(e) = &report.ai_error {
        out.push(format!("{side}: the AI review failed: {e}"));
    }
    for (repo, why) in &report.repos_not_inspected {
        out.push(format!("{side}: {repo} was not inspected: {why}"));
    }
    if report.ledger.is_cost_capped() {
        out.push(format!("{side}: the spend limit stopped a part of it"));
    }
    if report.ledger.is_outage_stopped() {
        out.push(format!("{side}: an outage of the provider stopped it"));
    }
    for part in failed_parts(report).filter(|p| changes_problems(p)) {
        out.push(format!(
            "{side}: {}: {} failed: {}",
            part.repo, part.pass, part.reason
        ));
    }
    let names = not_judged_ids(report);
    if !names.is_empty() {
        out.push(format!(
            "{side}: whether these names of the model mean a rule of the library was not decided: {}",
            names.join(", ")
        ));
    }
    out
}

/// The rows of one inspection as rows of `side`: the side stands where a repository's name stands
/// and the repository's name goes in front of the path, as the key writes its places. A row that
/// names several places becomes one row for each, so that none of them escapes the judgement.
fn rows_of(side: &str, report: &ScanReport) -> Vec<Row> {
    let mut out = Vec::new();
    for finding in &report.findings {
        let row = saved_row(finding);
        let own = AlsoAt {
            repo: row.repo.clone(),
            path: row.path.clone(),
            line: row.line,
        };
        let mut places = vec![own];
        for other in &row.also {
            if !places.contains(other) {
                places.push(other.clone());
            }
        }
        out.extend(places.into_iter().map(|p| Row {
            repo: side.to_string(),
            path: format!("{}/{}", p.repo, p.path.trim_start_matches("./")),
            line: p.line,
            also: Vec::new(),
            ..row.clone()
        }));
    }
    out
}

/// Judge one repetition. `right` is `None` in a control run, which asks only about the fault.
pub fn judge(
    key: &ResolvedKey,
    rule: &str,
    fault: &ScanReport,
    right: Option<&ScanReport>,
    control: bool,
) -> Judgement {
    let mut rows = rows_of(FAULT, fault);
    let mut not_judged = unfinished(FAULT, fault);
    if let Some(right) = right {
        rows.extend(rows_of(RIGHT, right));
        not_judged.extend(unfinished(RIGHT, right));
    } else if !control {
        not_judged.push(format!("{RIGHT}: it was not inspected"));
    }
    let places = |expect: Expect| -> Vec<Lines> {
        key.cases
            .iter()
            .filter(|c| c.expect == expect)
            .flat_map(|c| c.places.clone())
            .collect()
    };
    let (planted, alike) = (places(Expect::Finding), places(Expect::NoFinding));
    let on = |row: &Row| {
        if row_on(row, FAULT, &planted, DEFAULT_SLACK) {
            "planted"
        } else if row_on(row, FAULT, &alike, DEFAULT_SLACK) {
            "look-alike"
        } else {
            "elsewhere"
        }
    };
    let others: Vec<Place> = rows
        .iter()
        .filter(|r| r.is_report() && !r.rules.iter().any(|id| id == rule))
        .map(|r| Place {
            side: r.repo.clone(),
            at: format!("{}:{}", r.path, r.line),
            severity: r.severity.clone(),
            rule: r.rules.first().cloned().unwrap_or_default(),
            on: on(r).to_string(),
        })
        .collect();
    let on_the_fault = rows.iter().any(|r| r.is_report() && on(r) == "planted");

    let input = RunInput {
        rows,
        repos: vec![FAULT.to_string(), RIGHT.to_string()],
        ..RunInput::default()
    };
    let result = judge_run(
        "this repetition",
        &input,
        std::slice::from_ref(key),
        DEFAULT_SLACK,
    );
    let of_rule = result.rules.into_iter().find(|r| r.rule == rule);
    let (found, missed, wrong, not_assessed) = match of_rule {
        Some(r) => (r.found, r.missed, r.wrong, r.not_assessed),
        None => Default::default(),
    };
    not_judged.extend(
        not_assessed
            .iter()
            .map(|n| format!("{}: the rule was not assessed ({})", n.app, n.at)),
    );
    let verdict = if !not_judged.is_empty() {
        Verdict::NotJudged
    } else if control && (!found.is_empty() || !wrong.is_empty()) {
        Verdict::PulledToTheRule
    } else if control && on_the_fault {
        Verdict::SeenWithoutTheRule
    } else if control {
        Verdict::NotFound
    } else if !found.is_empty() && missed.is_empty() && wrong.is_empty() {
        Verdict::Passed
    } else {
        Verdict::Failed
    };
    Judgement {
        verdict,
        found_severity: found.first().map(|f| f.severity.clone()),
        wrong: wrong
            .into_iter()
            .map(|w| Place {
                side: w.app,
                at: format!("{}:{}", w.path, w.line),
                severity: w.severity,
                rule: rule.to_string(),
                on: match w.at {
                    WrongAt::Trap(_) => "look-alike",
                    WrongAt::Twin | WrongAt::Unplanted => "elsewhere",
                }
                .to_string(),
            })
            .collect(),
        others,
        not_judged,
    }
}
