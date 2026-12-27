//! What one repetition shows. The compare with the key is [`crate::arch_proof::judge::judge_run`]:
//! this module only gives it the rows of the two inspections as one run over `fault` and `right`.

use std::rc::Rc;

use camerata_server::ai_audit::agent_finder::reply::{
    FINDER_PIECE_CAPTURE, FINDER_PROBLEM_CAPTURE, FINDER_UNSURE_WHY_CAPTURE,
};
use camerata_server::ai_audit::{stage1_of, title_and_explanation};
use camerata_server::engine_discard::reason_of;
use camerata_server::junk_finding::JUNK_CONTENT_CAPTURE;
use camerata_server::onboard::evidence_check::{
    EVIDENCE_UNVERIFIED_CAPTURE, EVIDENCE_UNVERIFIED_SITES_CAPTURE,
};
use camerata_server::onboard::{Finding, ScanReport};
use camerata_server::report_export::row_has_a_hold_of_its_own;
use camerata_server::rule_fit::{
    fitted_rule, grouping_rule_id, not_judged_ids, unmarked_rule_id, FitBy,
};
use camerata_server::severity_bounds::SEVERITY_ADJUSTMENTS_CAPTURE;
use serde::{Deserialize, Serialize};

use crate::arch_proof::judge::{judge_run, row_on, Wrong, WrongAt};
use crate::arch_proof::key::{Accepted, Expect, Lines, Severity};
use crate::arch_proof::rows::{saved_row, AlsoAt, Row, RunInput};
use crate::arch_proof::DEFAULT_SLACK;
use crate::run_compare::load::{changes_problems, failed_parts};

use super::case::{Case, FAULT, RIGHT};

/// What a repetition came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The fault was found, at a severity the key accepts, and nothing else was reported under the
    /// rule.
    Passed,
    /// The fault was missed or something was wrongly reported.
    Failed,
    /// The fault was found and nothing was wrongly reported, but it is rated below the lowest
    /// accepted severity. For a serious case that is as bad as a miss: the operator reads high and
    /// critical closely and only skims the rest.
    RatedTooLow,
    /// The same, rated above the highest accepted severity.
    RatedTooSevere,
    /// The fault was found and nothing was wrongly reported, but its row is shared with another
    /// rule, whose severity it may be. That proves nothing about this rule's.
    SeverityUnclear,
    /// The fault was found and nothing was wrongly reported, but an inspection would hold every
    /// row that reports it for a reviewer's decision. No pass: the report would not state it.
    FoundButHeld,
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

/// How the severity of the found fault compares with the accepted ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rated {
    AsExpected,
    TooLow,
    TooSevere,
    /// The severity may be another rule's ([`Judgement::shared_with`]).
    Unclear,
}

/// The judgement of the severity, with what the key accepts, so a kept result says it by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rating {
    pub accepted: Accepted,
    pub result: Rated,
}

/// Compare a reported severity with the accepted ones. `info` and any word that is no severity
/// are below `low`.
fn rate(accepted: Accepted, severity: &str) -> Rated {
    let severity = Severity::parse(severity);
    if accepted.lowest.is_some() && severity < accepted.lowest {
        Rated::TooLow
    } else if accepted.highest.is_some() && severity > accepted.highest {
        Rated::TooSevere
    } else {
        Rated::AsExpected
    }
}

/// What the AI wrote in a finding, whole, so that a person can see later why it reported the place.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Words {
    /// The rule the words were written for, when it is another than the tested one: the engine made
    /// one row of the two and kept that rule's text, and of the tested rule's row only the place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written_for: Option<String>,
    pub title: String,
    pub explanation: String,
    /// The AI's own rating, before any limit. This and the fields below are only kept for a
    /// finding of the tested rule. `None` when the row is filed under another rule or no rating
    /// was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_severity: Option<String>,
    /// The code it quoted, as it wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Why an inspection would hold the finding for a reviewer, when it would.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<String>,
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
    /// What the AI wrote. `None` in a result kept before the words were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<Words>,
}

/// How the row that reports the fault came to stand under the rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FiledBy {
    /// The finder filed it there itself.
    TheFinder,
    /// The finder gave it a name of its own, and the rule fit judge assigned that to the rule.
    TheRuleFitJudge,
    /// The finder gave it a name of its own that the engine matched to the rule, with no call.
    ItsName,
    /// It is filed under another rule and took in a row of this one.
    AMergedRow,
}

/// A row of the rule that the engine threw out, so that no report shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Discarded {
    #[serde(flatten)]
    pub place: Place,
    pub reason: String,
}

/// The judgement of one repetition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judgement {
    pub verdict: Verdict,
    /// The severity the planted fault was reported at under the rule; `None` when it was not found.
    /// It is the one triage shows, after every limit of the engine and the rule. Of several rows on
    /// the fault the most severe one counts, one that is not held before any that is, and then one
    /// whose severity is the rule's own before any other.
    pub found_severity: Option<String>,
    /// The rules or tools whose severity that may be: the engine made one row of theirs and this
    /// rule's and kept the highest severity of them, without what each had.
    #[serde(default)]
    pub shared_with: Option<String>,
    /// The model's own rating of that row, before any limit. `None` when the row is filed under
    /// another rule, since it is that rule's rating.
    #[serde(default)]
    pub ai_severity: Option<String>,
    /// Whether that severity is right. `None` when the key accepts any, the fault was not found, or
    /// in a control run.
    #[serde(default)]
    pub rating: Option<Rating>,
    /// How that row came to stand under the rule.
    #[serde(default)]
    pub filed_by: Option<FiledBy>,
    /// Why the fault would be held for review, when every row that reports it would be.
    #[serde(default)]
    pub held: Option<String>,
    /// The rows of the rule on the planted fault, held ones included.
    #[serde(default)]
    pub found: Vec<Place>,
    /// Further places in `fault` of a problem that was found on the planted fault. The key does not
    /// name them, and they are part of what was found.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_at: Vec<Place>,
    /// Rows of the rule where it must report nothing.
    pub wrong: Vec<Place>,
    /// Rows under other rules or under none. They decide nothing for the rule.
    pub others: Vec<Place>,
    /// Rows of the rule that the engine threw out. They decide nothing, and can explain a miss.
    #[serde(default)]
    pub discarded: Vec<Discarded>,
    /// Rows that say the rule could not be assessed at a place.
    #[serde(default)]
    pub not_assessed: Vec<Place>,
    /// Why `right` was not inspected, when it was not needed any more.
    #[serde(default)]
    pub skipped: Option<String>,
    /// Why the repetition shows nothing.
    pub not_judged: Vec<String>,
}

/// Why an inspection cannot be judged, one line each; empty when it can.
pub fn unfinished(side: &str, report: &ScanReport) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(e) = &report.ai_error {
        out.push(format!("{side}: the AI review failed: {e}"));
    }
    if let Some(e) = &report.ai_blocked_reason {
        out.push(format!("{side}: the AI review did not run: {e}"));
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

/// Why an inspection would hold this row for review, when it would: a hold the row carries itself.
/// The report also holds a row that cites no rule or has no fix. The first cannot count under a
/// rule, and the second says nothing about the finding.
fn hold_of(f: &Finding) -> Option<String> {
    if !row_has_a_hold_of_its_own(f) {
        return None;
    }
    let mut why: Vec<String> = [EVIDENCE_UNVERIFIED_CAPTURE, JUNK_CONTENT_CAPTURE]
        .iter()
        .filter_map(|name| f.captures.get(*name))
        .cloned()
        .collect();
    if let (Some(first), Some(sites)) = (
        why.first_mut(),
        f.captures.get(EVIDENCE_UNVERIFIED_SITES_CAPTURE),
    ) {
        let sites: Vec<&str> = sites.lines().collect();
        first.push_str(&format!(" ({})", sites.join(", ")));
    }
    if f.needs_review || f.confidence.as_deref() == Some("needs-review") {
        let unsure = f.captures.get(FINDER_UNSURE_WHY_CAPTURE);
        why.push(format!(
            "the review marked it needs-review{}",
            unsure.map_or(String::new(), |own| format!(": {own}"))
        ));
    }
    if why.is_empty() {
        why.push("the row carries a hold of its own".to_string());
    }
    Some(why.join("; "))
}

/// How `f`, a row that counts under `rule`, came to stand there.
fn filed_by(f: &Finding, rule: &str, report: &ScanReport) -> FiledBy {
    if fitted_rule(f) == Some(rule) {
        match report.ledger.rule_fit().of(&f.rule_id).map(|d| d.by) {
            Some(FitBy::Engine) => FiledBy::ItsName,
            Some(FitBy::Model) | None => FiledBy::TheRuleFitJudge,
        }
    } else if unmarked_rule_id(&f.rule_id) == rule {
        FiledBy::TheFinder
    } else {
        FiledBy::AMergedRow
    }
}

/// The AI's own rating of a row of the rule. A row filed under another rule has that rule's.
fn own_rating(f: &Finding, filed_by: FiledBy) -> Option<String> {
    stage1_of(f)
        .filter(|_| filed_by != FiledBy::AMergedRow)
        .and_then(|s| s.severity)
}

/// What the AI wrote in `f`, a row that counts under the tested rule.
fn all_words(f: &Finding, filed_by: FiledBy) -> Words {
    Words {
        written_for: (filed_by == FiledBy::AMergedRow).then(|| kept_rule(f)),
        ai_severity: own_rating(f, filed_by),
        code: Some(f.snippet.clone()).filter(|code| !code.trim().is_empty()),
        held: hold_of(f),
        ..told(f)
    }
}

/// The rule of the row the engine kept, when it joined several.
fn kept_rule(f: &Finding) -> String {
    unmarked_rule_id(grouping_rule_id(f)).to_string()
}

/// The title and the explanation alone.
fn told(f: &Finding) -> Words {
    let (title, explanation) = title_and_explanation(f);
    Words {
        title: title.to_string(),
        explanation: explanation.to_string(),
        ..Words::default()
    }
}

/// How the engine notes that a row took over the severity of one it took in
/// (`review_tree::collapse_identical`).
const RAISED_BY_A_ROW_IT_TOOK_IN: &str = "a row collapsed into this one";

/// Whose severity `f`, a row that counts under `rule`, may show instead of the rule's own. The
/// engine keeps one row of several at a place, at the highest severity, and only the rule and the
/// place of the others. So the rule's own is known only when the row that was kept is the rule's
/// and nothing it took in raised it, or when everything it took in is the rule's too.
fn shared_with(f: &Finding, rule: &str, filed_by: FiledBy) -> Option<String> {
    if filed_by == FiledBy::AMergedRow {
        return Some(kept_rule(f));
    }
    let raised = f
        .captures
        .get(SEVERITY_ADJUSTMENTS_CAPTURE)
        .is_some_and(|notes| notes.contains(RAISED_BY_A_ROW_IT_TOOK_IN));
    let mut others: Vec<&str> = f
        .flagged_by
        .iter()
        .filter_map(|b| match &b.tool {
            Some(tool) => Some(tool.as_str()),
            None => Some(unmarked_rule_id(&b.rule_id)).filter(|id| *id != rule),
        })
        .collect();
    others.sort_unstable();
    others.dedup();
    (raised && !others.is_empty()).then(|| others.join(", "))
}

/// The kind of a row that says its rule could not be assessed.
const NOT_ASSESSED: &str = "not_assessed";

/// The places of one finding as rows of `side`: the side stands where a repository's name stands
/// and the repository's name goes in front of the path, as the key writes its places. A finding
/// that names several places becomes one row for each, so that none of them escapes the judgement.
fn rows_of(side: &str, finding: &Finding) -> Vec<Row> {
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
    places
        .into_iter()
        .map(|p| Row {
            repo: side.to_string(),
            path: format!("{}/{}", p.repo, p.path.trim_start_matches("./")),
            line: p.line,
            also: Vec::new(),
            ..row.clone()
        })
        .collect()
}

/// Which problem of an inspection a finding tells of.
struct Problem {
    /// The finding's position in its report: the places of one finding are one problem.
    finding: usize,
    /// The number the finder gave the problem, with the part of the inspection it counts within.
    /// Every place of one problem carries both, and grouping reads them for the same purpose.
    id: Option<(String, String)>,
    headline: String,
}

impl Problem {
    fn of(finding: usize, f: &Finding) -> Self {
        let kept = |name| f.captures.get(name).cloned();
        Self {
            finding,
            id: kept(FINDER_PIECE_CAPTURE).zip(kept(FINDER_PROBLEM_CAPTURE)),
            headline: title_and_explanation(f).0.trim().to_lowercase(),
        }
    }

    /// Whether both tell of one problem of one report. The headline decides only when a number is
    /// missing: two problems of the finder can have the same one.
    fn is(&self, other: &Self) -> bool {
        self.finding == other.finding
            || match (&self.id, &other.id) {
                (Some(own), Some(others)) => own == others,
                _ => !self.headline.is_empty() && self.headline == other.headline,
            }
    }
}

/// A row that reports the planted fault under the rule.
struct Hit {
    severity: String,
    shared_with: Option<String>,
    ai_severity: Option<String>,
    filed_by: FiledBy,
    held: Option<String>,
}

/// Whether the inspection of `right` can still change the result of a repetition whose `fault` was
/// inspected. A fault that was missed, rated wrongly, held or not judged, or a wrong report, is no
/// pass whatever `right` shows, so it is not paid for.
pub fn right_is_needed(case: &Case, fault: &ScanReport) -> bool {
    judge(case, fault, None, false).skipped.is_none()
}

/// Judge one repetition. `right` is `None` in a control run, which asks only about the fault, and
/// when it was not inspected: a repetition that `fault` alone decides keeps that result, and one
/// that would have passed is not judged.
pub fn judge(
    case: &Case,
    fault: &ScanReport,
    right: Option<&ScanReport>,
    control: bool,
) -> Judgement {
    let (key, rule) = (&case.resolved, case.rule.as_str());
    let sides: Vec<(&str, &ScanReport)> = std::iter::once((FAULT, fault))
        .chain(right.map(|r| (RIGHT, r)))
        .collect();
    let mut not_judged: Vec<String> = sides
        .iter()
        .flat_map(|(side, report)| unfinished(side, report))
        .collect();
    let places = |expect: Expect| -> Vec<Lines> {
        key.cases
            .iter()
            .filter(|c| c.expect == expect)
            .flat_map(|c| c.places.clone())
            .collect()
    };
    let (planted, alike) = (places(Expect::Finding), places(Expect::NoFinding));
    let on = |row: &Row| {
        if row_on(row, &planted, DEFAULT_SLACK) {
            "planted"
        } else if row_on(row, &alike, DEFAULT_SLACK) {
            "look-alike"
        } else {
            "elsewhere"
        }
    };
    let place = |r: &Row, rule: &str, words: Words| Place {
        side: r.repo.clone(),
        at: format!("{}:{}", r.path, r.line),
        severity: r.severity.clone(),
        rule: rule.to_string(),
        on: on(r).to_string(),
        words: Some(words),
    };
    let of_the_rule = |r: &Row| r.rules.iter().any(|id| id == rule);
    let mut rows = Vec::new();
    // The words and the problem of each row, in the order of `rows`.
    let mut words = Vec::new();
    let mut problems: Vec<Rc<Problem>> = Vec::new();
    let mut found_problems: Vec<Rc<Problem>> = Vec::new();
    let mut hits = Vec::new();
    let mut found_at = Vec::new();
    let mut not_assessed_at = Vec::new();
    let mut discarded = Vec::new();
    for (side, report) in &sides {
        for (n, finding) in report.findings.iter().enumerate() {
            let of_finding = rows_of(side, finding);
            let problem = Rc::new(Problem::of(n, finding));
            let filed_by = filed_by(finding, rule, report);
            let said = if of_finding.iter().any(of_the_rule) {
                all_words(finding, filed_by)
            } else {
                told(finding)
            };
            if let Some(r) = of_finding.first().filter(|r| of_the_rule(r)) {
                if r.kind == NOT_ASSESSED {
                    not_assessed_at.push(place(r, rule, said.clone()));
                }
            }
            if let Some(r) = of_finding
                .iter()
                .find(|r| r.is_report() && of_the_rule(r) && on(r) == "planted")
            {
                found_at.push(place(r, rule, said.clone()));
                found_problems.push(problem.clone());
                hits.push(Hit {
                    severity: finding.severity.to_ascii_lowercase(),
                    shared_with: shared_with(finding, rule, filed_by),
                    ai_severity: said.ai_severity.clone(),
                    filed_by,
                    held: said.held.clone(),
                });
            }
            words.extend(std::iter::repeat_n(said, of_finding.len()));
            problems.extend(std::iter::repeat_n(problem, of_finding.len()));
            rows.extend(of_finding);
        }
        for finding in &report.discarded {
            let reason = reason_of(finding).unwrap_or("no reason was recorded");
            let filed_by = filed_by(finding, rule, report);
            discarded.extend(
                rows_of(side, finding)
                    .iter()
                    .filter(|r| of_the_rule(r))
                    .map(|r| Discarded {
                        place: place(r, rule, all_words(finding, filed_by)),
                        reason: reason.to_string(),
                    }),
            );
        }
    }
    // A row that is not held states the fault, whatever stands beside it. Then one whose severity
    // is the rule's own. Of several the most severe one is what the reader sees first.
    hits.sort_by_key(|h| {
        let severity = std::cmp::Reverse(Severity::parse(&h.severity));
        (h.held.is_some(), h.shared_with.is_some(), severity)
    });
    let hit = hits.into_iter().next();
    let others: Vec<Place> = rows
        .iter()
        .zip(&words)
        .filter(|(r, _)| r.is_report() && !of_the_rule(r))
        .map(|(r, said)| {
            let rule = r.rules.first().map_or("", String::as_str);
            place(r, rule, said.clone())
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
    // The compare names a wrong row by its place. Of several rows at one place each is taken once,
    // in their order, so every one keeps its own words.
    let mut taken = vec![false; input.rows.len()];
    let mut row_of = |w: &Wrong| -> Option<usize> {
        let n = input.rows.iter().enumerate().position(|(n, r)| {
            !taken[n]
                && r.is_report()
                && of_the_rule(r)
                && (r.app(), &r.path, r.line) == (w.app.as_str(), &w.path, w.line)
                && r.severity == w.severity
        })?;
        taken[n] = true;
        Some(n)
    };
    // The key names the places the fault is most likely reported at. The finder may name more
    // places of the same problem, and they are no reports of their own. A look-alike stays wrong
    // whatever it is reported with, since the key says that this place is right, and so does every
    // row on `right`.
    let (mut also_at, mut wrong_at) = (Vec::new(), Vec::new());
    for w in wrong {
        let n = row_of(&w);
        let part_of_the_fault = w.app == FAULT
            && w.at == WrongAt::Unplanted
            && n.is_some_and(|n| found_problems.iter().any(|p| p.is(&problems[n])));
        let place = Place {
            words: n.map(|n| words[n].clone()),
            side: w.app,
            at: format!("{}:{}", w.path, w.line),
            severity: w.severity,
            rule: rule.to_string(),
            on: match w.at {
                WrongAt::Trap(_) => "look-alike",
                WrongAt::Twin | WrongAt::Unplanted => "elsewhere",
            }
            .to_string(),
        };
        if part_of_the_fault {
            also_at.push(place);
        } else {
            wrong_at.push(place);
        }
    }
    let wrong = wrong_at;
    let held = hit.as_ref().and_then(|h| h.held.clone());
    let one_side = right.is_none() && !control;
    let passed = !found.is_empty() && missed.is_empty() && wrong.is_empty();
    let accepted = case.accepted();
    let rating = hit
        .as_ref()
        .filter(|_| accepted.is_stated() && !control)
        .map(|h| Rating {
            accepted,
            // The engine joins rows at the highest severity of them. So a shared row below the
            // lowest accepted one is too low, whichever of the rules gave it that severity. A limit
            // of the other rule may have lowered it after the join: the result names that rule.
            result: match rate(accepted, &h.severity) {
                Rated::TooLow => Rated::TooLow,
                _ if h.shared_with.is_some() => Rated::Unclear,
                own => own,
            },
        });
    let rated = rating.map_or(Rated::AsExpected, |r| r.result);
    // `fault` alone decides everything but a pass.
    let right_missing =
        one_side && passed && held.is_none() && rated == Rated::AsExpected && not_judged.is_empty();
    if right_missing {
        not_judged.push(format!("{RIGHT}: it was not inspected"));
    }
    let verdict = if !not_judged.is_empty() {
        Verdict::NotJudged
    } else if control && (!found.is_empty() || !wrong.is_empty()) {
        Verdict::PulledToTheRule
    } else if control && on_the_fault {
        Verdict::SeenWithoutTheRule
    } else if control {
        Verdict::NotFound
    } else if passed && held.is_some() {
        Verdict::FoundButHeld
    } else if passed {
        match rated {
            Rated::AsExpected => Verdict::Passed,
            Rated::TooLow => Verdict::RatedTooLow,
            Rated::TooSevere => Verdict::RatedTooSevere,
            Rated::Unclear => Verdict::SeverityUnclear,
        }
    } else {
        Verdict::Failed
    };
    let skipped = (one_side && !right_missing)
        .then(|| format!("`{RIGHT}` was not inspected: `{FAULT}` alone decides this repetition"));
    Judgement {
        verdict,
        found_severity: hit.as_ref().map(|h| h.severity.clone()),
        shared_with: hit.as_ref().and_then(|h| h.shared_with.clone()),
        ai_severity: hit.as_ref().and_then(|h| h.ai_severity.clone()),
        rating,
        filed_by: hit.as_ref().map(|h| h.filed_by),
        held,
        found: found_at,
        also_at,
        wrong,
        others,
        discarded,
        not_assessed: not_assessed_at,
        skipped,
        not_judged,
    }
}
