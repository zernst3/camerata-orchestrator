//! The confirmed differences as rows of the report. The text is written by code: it names both
//! places, and it does not say which side is wrong, because the comparison cannot know.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use camerata_api_types::app_server::{Place, ReportRow};
use camerata_api_types::site_key::AllCalls;

use super::sheet::Reported;
use super::spelling::{in_one_row, Held, Spelled};
use super::{own_words, Confirmed, Ends};
use crate::ai_audit::agent_finder::reply::Problem;
use crate::ai_audit::agent_finder::run::compare::rows_of;
use crate::onboard::Finding;

/// Differences that are one problem.
struct OneProblem<D> {
    first: Confirmed<D>,
    /// The others whose names only their spelling sets apart. One row lists them all.
    held: Vec<Confirmed<D>>,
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
        let is_same = |p: &&mut OneProblem<E::Difference>| {
            let (a, b) = (&p.first.difference, &one.difference);
            match (&p.first.held, &one.held) {
                (Some(_), Some(_)) => {
                    let of = |d| (E::place(d).0, E::other_end(d), E::kind(d));
                    of(a) == of(b)
                }
                (None, None) => {
                    p.first.disagrees.is_some() == one.disagrees.is_some()
                        && E::is_one_problem(a, b)
                }
                _ => false,
            }
        };
        let known = problems.iter_mut().find(is_same);
        let Some(OneProblem {
            first,
            held,
            places,
            close: all,
        }) = known
        else {
            problems.push(OneProblem {
                first: one,
                held: Vec::new(),
                places: Vec::new(),
                close,
            });
            continue;
        };
        all.append(&mut close);
        if rank(&one.severity) > rank(&first.severity) {
            first.severity.clone_from(&one.severity);
        }
        if let (Some(all), Some(said)) = (&mut first.disagrees, &one.disagrees) {
            if !all.contains(said) {
                all.push(' ');
                all.push_str(said);
            }
        }
        if one.held.is_some() {
            held.push(one);
            continue;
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
            held,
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
        let mut problem = E::problem(n, &one, line, code);
        if !held.is_empty() {
            of_all::<E>(&mut problem, &one, &held);
        }
        let fix = problem.fix.clone();
        for mut row in rows_of(&repo, &[problem], &adopted) {
            row.compared_with = E::other_place(&one.difference);
            row.fix_specific = Some(fix.clone());
            row.all_calls = one.held.is_some().then(|| all_calls::<E>(&one, &held));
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

/// Let the row of the first difference tell of all the `others` whose names, like its own, only
/// their spelling sets apart.
fn of_all<E: Ends>(
    problem: &mut Problem,
    first: &Confirmed<E::Difference>,
    others: &[Confirmed<E::Difference>],
) {
    let all = || std::iter::once(first).chain(others);
    let differences: Vec<&E::Difference> = all().map(|one| &one.difference).collect();
    let spelled: Vec<Spelled> = differences.iter().map(|d| E::spelled(d)).collect();
    let held = Held::of_all(all().filter_map(|one| one.held.as_ref()));
    let held = held.in_words("Both sides of each");
    let check = E::check(&differences);
    let with = E::STEP.with;
    let kind = E::kind(&first.difference);
    problem.what = in_one_row(&spelled, &E::STEP, kind, &held, &check);
    problem.why = format!(
        "Where nothing changes the names on the way, {with} refuses the request, or the app shows \
         nothing or a wrong value."
    );
    problem.fix = "When the check shows that the names do differ: write them in one way on both \
                   sides, or change them in one place that every request goes through."
        .to_string();
    problem.unsure_why = format!(
        "Only the spelling of the names differs, and the code cannot show that nothing on the way \
         changes it. {check}"
    );
    problem.effort = "medium".to_string();
}

/// What a decision about the row is kept by: the app, the other end and the kind of difference say
/// which row it is, and the calls say what the decision covers.
fn all_calls<E: Ends>(
    first: &Confirmed<E::Difference>,
    others: &[Confirmed<E::Difference>],
) -> AllCalls {
    let calls = std::iter::once(first).chain(others);
    let calls = calls.map(|one| E::spelled(&one.difference).as_call());
    let between = format!(
        "{}: the names of {}",
        E::other_end(&first.difference),
        E::kind(&first.difference)
    );
    AllCalls::new(between, calls.collect())
}

/// Where the row of a difference stands.
fn stands<E: Ends>(one: &Confirmed<E::Difference>) -> &Place {
    let own = E::place(&one.difference).1;
    one.read_at.as_ref().unwrap_or(own)
}

fn row_of(n: u32, findings: &[Finding]) -> Option<&Finding> {
    findings.get((n as usize).checked_sub(1)?)
}

/// How the sentence begins and ends that points from one row to another.
pub(crate) const SEE_ALSO: &str = " See also \"";
pub(crate) const MAY_BE_THE_SAME: &str = ": the two may be about the same.";

/// Say in both rows that the other one may be about the same.
fn name_each_other(new: &mut Finding, n: u32, findings: &mut [Finding]) {
    let at = (n as usize).checked_sub(1);
    let Some(there) = at.and_then(|at| findings.get_mut(at)) else {
        return;
    };
    let see = |row: &Finding| {
        format!(
            "{SEE_ALSO}{}\" in {} (`{}`, line {}){MAY_BE_THE_SAME}",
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
