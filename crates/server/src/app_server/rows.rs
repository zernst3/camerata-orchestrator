//! The confirmed differences as rows of the report (#1776). The text is written by code: it names
//! both places, and it does not say which side is wrong, because the comparison cannot know.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use camerata_api_types::app_server::{
    AlreadyReported, ComparedWith, Difference, Place, ReportRow, What,
};

use super::review::answers::CoveredBy;
use super::review::sheet::Reported;
use super::review::{Confirmed, Lists};
use super::stage::RULE;
use crate::ai_audit::agent_finder::reply::Problem;
use crate::ai_audit::agent_finder::run::compare::rows_of;
use crate::onboard::Finding;

pub mod about;

/// Differences that are one problem.
struct OneProblem {
    first: Confirmed,
    /// Where else it shows.
    places: Vec<Place>,
    /// The numbers of the reported rows that may be about the same.
    close: BTreeSet<u32>,
}

/// What adding the rows gave.
#[derive(Debug, Default)]
pub struct Added {
    /// The new ones by the repository of their call.
    pub rows: BTreeMap<String, Vec<Finding>>,
    /// The differences that got none, because another row stands for them.
    pub already_reported: Vec<AlreadyReported>,
}

/// The rows of the rule that may already report a difference, each with a number the reviewer can
/// name: its place in `findings`, counted from 1.
pub fn reported(findings: &[Finding]) -> Vec<Reported> {
    (1u32..)
        .zip(findings)
        .filter(|(_, f)| f.rule_id == RULE || f.also_matches.iter().any(|r| r == RULE))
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

/// Turn the confirmed differences into rows. One that a row of `findings` already reports, by the
/// fields the reviewer gives, is written on that row instead; `offered` are the numbers the reviewer was shown for it.
pub fn add(
    confirmed: Vec<(Confirmed, Vec<u32>)>,
    findings: &mut [Finding],
    lists: &Lists<'_>,
) -> Added {
    let mut added = Added::default();
    // The rows that already stand for a difference. Another one on top would be shown nowhere.
    let mut taken: BTreeSet<u32> = BTreeSet::new();
    // One address that is missing for three calls is one problem with three places.
    let mut problems: Vec<OneProblem> = Vec::new();
    for (one, offered) in confirmed {
        let said = one.covered_by.as_ref();
        let said = said.filter(|said| offered.contains(&said.problem));
        if let Some(said) = said.filter(|said| !taken.contains(&said.problem)) {
            if let Some(row) = already_reported(said, &one, findings, lists) {
                taken.insert(said.problem);
                added.already_reported.push(AlreadyReported {
                    difference: one.difference,
                    row,
                });
                continue;
            }
        }
        // What nobody says for certain is said to the reader: the two rows name each other.
        let at_its_place = |n: &&u32| {
            row_of(**n, findings).is_some_and(|row| {
                about::is_at_its_place(&as_reported(**n, row), &one.difference, lists.repos)
            })
        };
        let mut close: BTreeSet<u32> = offered.iter().filter(at_its_place).copied().collect();
        close.extend(said.map(|said| said.problem));
        let known = problems.iter_mut().find(|p| is_one_problem(&p.first, &one));
        match known {
            Some(OneProblem {
                first,
                places,
                close: all,
            }) => {
                all.append(&mut close);
                if rank(&one.severity) > rank(&first.severity) {
                    first.severity = one.severity;
                }
                let place = one.read_at.as_ref().unwrap_or(&one.difference.place);
                let known = first.read_at.as_ref().unwrap_or(&first.difference.place);
                if place != known && !places.contains(place) {
                    places.push(place.clone());
                    continue;
                }
                // Two calls on one line are one place of the problem.
                let row = ReportRow {
                    repo: one.difference.repo.clone(),
                    path: place.path.clone(),
                    line: place.line,
                    title: title(one.difference.what).to_string(),
                };
                added.already_reported.push(AlreadyReported {
                    difference: one.difference,
                    row,
                });
            }
            None => problems.push(OneProblem {
                first: one,
                places: Vec::new(),
                close,
            }),
        }
    }
    let adopted: HashSet<String> = [RULE.to_string()].into();
    for (n, problem) in (1u32..).zip(problems) {
        let OneProblem {
            first: one,
            places,
            close,
        } = problem;
        let repo = one.difference.repo.clone();
        let files = lists.code_of(&repo);
        let snippet = |place: &Place| {
            let file = files.and_then(|c| c.files.iter().find(|(p, _)| *p == place.path));
            let lines = file.map_or_else(Vec::new, |(_, text)| text.lines().collect());
            first_line(&lines, place)
        };
        let at = one.read_at.as_ref().unwrap_or(&one.difference.place);
        let (line, code) = snippet(at);
        let problem = as_problem(n, &one, at, line, code);
        let fix = problem.fix.clone();
        for mut row in rows_of(&repo, &[problem], &adopted) {
            row.compared_with = other_place(&one.difference);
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
            super::review::own_words(&crate::ai_audit::finding_headline(row)),
            row.repo,
            row.path,
            row.line
        )
    };
    let (to_new, to_there) = (see(new), see(there));
    new.detail.push_str(&to_there);
    there.detail.push_str(&to_new);
}

/// Write the difference on the row that the reviewer says is the same problem. That holds only
/// when every field it gives fits, so a wrong answer never takes a problem away. The more serious
/// of the two severities counts.
fn already_reported(
    said: &CoveredBy,
    one: &Confirmed,
    findings: &mut [Finding],
    lists: &Lists<'_>,
) -> Option<ReportRow> {
    let n = said.problem;
    let row = findings.get_mut((n as usize).checked_sub(1)?)?;
    let d = &one.difference;
    let as_it_was = as_reported(n, row);
    if !about::is_the_same(said, &as_it_was, one, lists) {
        return None;
    }
    if rank(&one.severity) > rank(&row.severity) {
        row.severity.clone_from(&one.severity);
    }
    if row.compared_with.is_none() {
        let at_server = row.repo == d.server
            && (d.compared_with.as_ref()).is_some_and(|to| row.path == to.place.path);
        row.compared_with = if !at_server && row.repo == d.repo {
            other_place(d)
        } else {
            Some(ComparedWith {
                repo: d.repo.clone(),
                path: d.place.path.clone(),
                line: d.place.line,
            })
        };
    }
    Some(ReportRow {
        repo: as_it_was.repo,
        path: as_it_was.path,
        line: as_it_was.line,
        title: super::review::own_words(&as_it_was.title),
    })
}

fn other_place(d: &Difference) -> Option<ComparedWith> {
    d.compared_with.as_ref().map(|to| ComparedWith {
        repo: d.server.clone(),
        path: to.place.path.clone(),
        line: to.place.line,
    })
}

/// Whether two calls show one problem: the same thing differs at the same address of the server.
fn is_one_problem(a: &Confirmed, b: &Confirmed) -> bool {
    let (a, b) = (&a.difference, &b.difference);
    (a.what, &a.repo, &a.server, &a.method, &a.address, &a.names)
        == (b.what, &b.repo, &b.server, &b.method, &b.address, &b.names)
        && a.compared_with == b.compared_with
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

/// What the report calls such a problem.
fn title(what: What) -> &'static str {
    match what {
        What::MissingAddress => "The app calls an address the server does not have",
        What::WrongMethod => "The app calls the server with a method it does not answer",
        What::NotSent => "The app leaves out what the server asks for",
        What::NotGiven => "The app reads what the server does not send",
    }
}

fn as_problem(n: u32, one: &Confirmed, stands: &Place, line: usize, code: String) -> Problem {
    let d = &one.difference;
    let call = match &d.method {
        Some(method) => format!("`{method} {}`", d.address),
        None => format!("`{}`", d.address),
    };
    let names: Vec<String> = d.names.iter().map(|name| format!("`{name}`")).collect();
    let names = names.join(", ");
    let there = d.compared_with.as_ref();
    let at = there.map_or_else(
        || format!("the server in {}", d.server),
        |to| {
            format!(
                "the server in {} (`{}`, line {})",
                d.server, to.place.path, to.place.line
            )
        },
    );
    let called = match one.read_at {
        Some(_) => format!(" The call is in `{}`, line {}.", d.place.path, d.place.line),
        None => String::new(),
    };
    let (what, why) = match d.what {
        What::MissingAddress => {
            let closest = there.map_or_else(String::new, |to| {
                let method = to
                    .method
                    .as_deref()
                    .map_or(String::new(), |m| format!("{m} "));
                format!(
                    " The closest one is `{method}{}` in `{}`, line {}.",
                    to.address, to.place.path, to.place.line
                )
            });
            (
                format!(
                    "The app calls {call}. The server in {} has no such address.{closest}",
                    d.server
                ),
                "The request fails every time the app sends it.",
            )
        }
        What::WrongMethod => (
            format!("The app calls {call}. At this address {at} answers only {names}."),
            "The server refuses the request every time the app sends it.",
        ),
        What::NotSent => (
            format!("The app calls {call} without {names}. For this request {at} asks for it."),
            "The server refuses the request when it is missing.",
        ),
        What::NotGiven => (
            format!(
                "The app calls {call} and reads {names} from the answer. The answer of {at} does \
                 not hold it.{called}"
            ),
            "Where the app uses it, it shows nothing or a wrong value.",
        ),
    };
    let doubt = d.worked_out_from.map_or_else(String::new, |calls| {
        let calls = match calls {
            1 => "1 other call fits".to_string(),
            n => format!("{n} calls fit"),
        };
        format!(
            " The code does not show which server answers the call. That it is this one was worked \
             out from the calls of the app: {calls} it."
        )
    });
    let spelled: Vec<String> = d.other_spelling.iter().map(|n| format!("`{n}`")).collect();
    let spelled = match spelled.is_empty() {
        true => String::new(),
        false => format!(
            " The server writes it {}. No conversion was found on the way. One that stands \
             somewhere else, in a setting or a gateway, would settle this.",
            spelled.join(", ")
        ),
    };
    let file = &stands.path;
    let fix = match d.what {
        What::MissingAddress => format!(
            "Make the two sides agree: either the call in `{file}`, line {line}, uses an address \
             the server has, or {at} gets the address {call}."
        ),
        What::WrongMethod => format!(
            "Make the two sides agree: either the call in `{file}`, line {line}, uses {names}, or \
             {at} answers {call}."
        ),
        What::NotSent => format!(
            "Make the two sides agree: either the call in `{file}`, line {line}, sends {names}, or \
             {at} no longer asks for it."
        ),
        What::NotGiven => format!(
            "Make the two sides agree: either {at} sends {names}, or the code in `{file}`, line \
             {line}, no longer reads it."
        ),
    };
    Problem {
        n,
        path: file.clone(),
        line,
        end_line: Some(stands.end_line.max(line)),
        severity: one.severity.clone(),
        title: title(d.what).to_string(),
        code,
        what: format!("{what}{spelled}{doubt}"),
        why: why.to_string(),
        fix,
        sure: true,
        effort: "low".to_string(),
        label: RULE.to_string(),
        business: String::new(),
        unsure_why: String::new(),
        only_another_way: false,
        places: Vec::new(),
    }
}

#[cfg(test)]
mod tests;
