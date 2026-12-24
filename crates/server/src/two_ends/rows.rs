//! The confirmed differences as rows of the report. The text is written by code: it names both
//! places, and it does not say which side is wrong, because the comparison cannot know.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use camerata_api_types::app_server::{Place, ReportRow};

use super::sheet::Reported;
use super::{own_words, Confirmed, Ends};
use crate::ai_audit::agent_finder::run::compare::rows_of;
use crate::onboard::Finding;

/// Differences that are one problem.
struct OneProblem<D> {
    first: Confirmed<D>,
    /// Where else it shows.
    places: Vec<Place>,
    /// The numbers of the reported rows that may be about the same.
    close: BTreeSet<u32>,
}

/// What adding the rows gave.
pub struct Added<D> {
    /// The new ones by the repository of their call.
    pub rows: BTreeMap<String, Vec<Finding>>,
    /// The ones that stand on the same line as a row for the same problem, and need no second one.
    pub already_reported: Vec<(D, ReportRow)>,
}

/// The rows of a rule that may already report a difference, each with a number the reviewer can
/// name: its place in `findings`, counted from 1.
pub fn reported(rule: &str, findings: &[Finding]) -> Vec<Reported> {
    (1u32..)
        .zip(findings)
        .filter(|(_, f)| f.rule_id == rule || f.also_matches.iter().any(|r| r == rule))
        .map(|(n, f)| as_reported(n, f))
        .collect()
}

/// A row as the reviewer is told of it. The code it quotes is left out of its text: a line holds
/// more names than the problem on it is about.
fn as_reported(n: u32, row: &Finding) -> Reported {
    let fix = row.fix_specific.as_deref().unwrap_or_default();
    Reported {
        n,
        repo: row.repo.clone(),
        path: row.path.clone(),
        line: row.line,
        title: crate::ai_audit::finding_headline(row),
        text: [&row.detail, fix].join("\n"),
    }
}

/// Turn the confirmed differences into rows. Nothing takes one away: a row of `findings` that may be
/// about the same is linked, and both stay. With each stand the numbers the reviewer was shown.
pub fn add<E: Ends>(
    ends: &E,
    confirmed: Vec<(Confirmed<E::Difference>, Vec<u32>)>,
    findings: &mut [Finding],
) -> Added<E::Difference> {
    let mut added = Added {
        rows: BTreeMap::new(),
        already_reported: Vec::new(),
    };
    // One name that is missing for three calls is one problem with three places.
    let mut problems: Vec<OneProblem<E::Difference>> = Vec::new();
    for (one, offered) in confirmed {
        let at_its_place = |n: &&u32| {
            row_of(**n, findings)
                .is_some_and(|row| ends.is_at_its_place(&as_reported(**n, row), &one.difference))
        };
        let mut close: BTreeSet<u32> = offered.iter().filter(at_its_place).copied().collect();
        close.extend(one.covered_by.filter(|n| offered.contains(n)));
        let known = problems
            .iter_mut()
            .find(|p| E::is_one_problem(&p.first.difference, &one.difference));
        let Some(OneProblem {
            first,
            places,
            close: all,
        }) = known
        else {
            problems.push(OneProblem {
                first: one,
                places: Vec::new(),
                close,
            });
            continue;
        };
        all.append(&mut close);
        if rank(&one.severity) > rank(&first.severity) {
            first.severity.clone_from(&one.severity);
        }
        let place = stands::<E>(&one);
        if place != stands::<E>(first) && !places.contains(place) {
            places.push(place.clone());
            continue;
        }
        // Two calls on one line are one place of the problem.
        let row = ReportRow {
            repo: E::place(&one.difference).0.to_string(),
            path: place.path.clone(),
            line: place.line,
            title: E::title(&one).to_string(),
        };
        added.already_reported.push((one.difference, row));
    }
    let adopted: HashSet<String> = [E::STEP.rule.to_string()].into();
    for (n, problem) in (1u32..).zip(problems) {
        let OneProblem {
            first: one,
            places,
            close,
        } = problem;
        let repo = E::place(&one.difference).0.to_string();
        let code = ends.code().iter().find(|c| c.repo == repo);
        let snippet = |place: &Place| {
            let text = code.and_then(|c| c.text_of(&place.path));
            let lines: Vec<&str> = text.unwrap_or_default().lines().collect();
            first_line(&lines, place)
        };
        let (line, code) = snippet(stands::<E>(&one));
        let problem = E::problem(n, &one, line, code);
        let fix = problem.fix.clone();
        for mut row in rows_of(&repo, &[problem], &adopted) {
            row.compared_with = E::other_place(&one.difference);
            row.fix_specific = Some(fix.clone());
            for n in &close {
                name_each_other(&mut row, *n, findings);
            }
            let rows = added.rows.entry(repo.clone()).or_default();
            rows.push(row.clone());
            for place in &places {
                let (line, code) = snippet(place);
                let mut sibling =
                    crate::review_tree::sibling_row(&row, &repo, &place.path, line, &code);
                sibling.compared_with.clone_from(&row.compared_with);
                sibling.fix_specific.clone_from(&row.fix_specific);
                rows.push(sibling);
            }
        }
    }
    added
}

/// Where the row of a difference stands.
fn stands<E: Ends>(one: &Confirmed<E::Difference>) -> &Place {
    let own = E::place(&one.difference).1;
    one.read_at.as_ref().unwrap_or(own)
}

fn row_of(n: u32, findings: &[Finding]) -> Option<&Finding> {
    findings.get((n as usize).checked_sub(1)?)
}

/// Say in both rows that the other one may be about the same.
fn name_each_other(new: &mut Finding, n: u32, findings: &mut [Finding]) {
    let at = (n as usize).checked_sub(1);
    let Some(there) = at.and_then(|at| findings.get_mut(at)) else {
        return;
    };
    let see = |row: &Finding| {
        format!(
            " See also \"{}\" in {} (`{}`, line {}): the two may be about the same.",
            own_words(&crate::ai_audit::finding_headline(row)),
            row.repo,
            row.path,
            row.line
        )
    };
    let (to_new, to_there) = (see(new), see(there));
    new.detail.push_str(&to_there);
    there.detail.push_str(&to_new);
}

fn rank(severity: &str) -> usize {
    ["low", "medium", "high", "critical"]
        .iter()
        .position(|s| *s == severity)
        .unwrap_or(0)
}

/// The first line of a place that holds code, and its text.
fn first_line(lines: &[&str], place: &Place) -> (usize, String) {
    let own = place.line..=place.end_line;
    own.filter_map(|n| Some((n, lines.get(n.checked_sub(1)?)?.trim())))
        .find(|(_, text)| !text.is_empty())
        .map_or((place.line, String::new()), |(n, text)| {
            let mut text = text.to_string();
            crate::onboard::redact::redact_string(&mut text);
            (n, text)
        })
}
