//! What the comparison leaves open, on the record of its rule (#1776): the last step on the report,
//! after [`super::in_scan`] compared the lists. It spends nothing and adds no row, and it keeps the
//! rule from reading as clean while a call was lost or not compared.

use std::collections::BTreeSet;

use camerata_api_types::app_server::{AppServer, Checked, Comparison, MapCheck, RepoLists, Saved};

use super::entries::OTHER_PART;
use crate::onboard::ScanReport;

/// The rule a difference between an app and its server falls under.
pub const RULE: &str = "ARCH-APP-SERVER-AGREE-1";

/// Note what stays open. The answer is one line for the operator, `None` when the run made no
/// lists.
pub fn note_in_scan(report: &mut ScanReport) -> Option<String> {
    let lists = report.app_server.as_mut()?;
    // A repository that gave nothing at all may hold the server a call goes to.
    for repo in &report.repos {
        let nothing = || super::of_repo(None, &super::NotListed::default(), None);
        lists.repos.entry(repo.clone()).or_insert_with(nothing);
    }
    let done = lists.comparison.as_ref().and_then(Saved::read);
    for (repo, saved) in &lists.repos {
        if let Some(why) = left_open(repo, saved, done) {
            report.ledger.note_app_server_open(RULE, repo, why);
        }
    }
    Some(match done {
        Some(done) => summary(lists, done),
        None => "App and server: not compared, because the inspection is not complete.".to_string(),
    })
}

/// What the comparison leaves open on one repository, or `None` when it settled every call.
fn left_open(
    repo: &str,
    saved: &Saved<RepoLists>,
    comparison: Option<&Comparison>,
) -> Option<String> {
    let Some(lists) = saved.read() else {
        return saved.problem().map(str::to_string);
    };
    let mut open = Vec::new();
    let mut say = |n: usize, one: &str, many: &str| match n {
        0 => {}
        1 => open.push(format!("1 {one}")),
        n => open.push(format!("{n} {many}")),
    };
    say(
        lists.gaps.len(),
        "part gave no whole list of its calls and addresses",
        "parts gave no whole list of their calls and addresses",
    );
    let unfit = lists.thrown_out.iter().filter(|t| t.reason != OTHER_PART);
    say(
        unfit.map(|t| t.count).sum(),
        "listed call or address did not fit the code",
        "listed calls or addresses did not fit the code",
    );
    match comparison {
        Some(done) => {
            say(
                done.not_compared.iter().filter(|n| n.repo == repo).count(),
                "call could not be compared with the server",
                "calls could not be compared with the server",
            );
            // Two calls on one line are one place.
            let names: BTreeSet<_> = done
                .fields_not_compared
                .iter()
                .filter(|n| n.repo == repo)
                .collect();
            say(
                names.len(),
                "call has names that could not all be compared",
                "calls have names that could not all be compared",
            );
            let unchecked = done
                .differences
                .iter()
                .filter(|_| done.second_look.is_none());
            say(
                unchecked.filter(|d| d.repo == repo).count(),
                "difference between the app and its server was not checked",
                "differences between the app and its server were not checked",
            );
        }
        None => open.push("the app was not compared with its server".to_string()),
    }
    (!open.is_empty()).then(|| open.join("; "))
}

fn summary(lists: &AppServer, done: &Comparison) -> String {
    let gaps: usize = lists
        .repos
        .values()
        .map(|saved| saved.read().map_or(1, |l| l.gaps.len()))
        .sum();
    format!(
        "App and server: {} calls listed, {} compared, {} outside the app, {} not compared; the \
         names of {} were not all compared; {}; {gaps} parts without a whole list.{}",
        done.calls,
        done.compared,
        done.outside,
        done.not_compared.len(),
        done.fields_not_compared.len(),
        differences(done),
        done.map_check
            .as_ref()
            .map_or(String::new(), against_the_map),
    )
}

/// How the lists stand against the map that code reads by itself.
fn against_the_map(check: &MapCheck) -> String {
    let one = |what: &str, c: &Checked| {
        format!(
            "{what} {} the same, {} read in another way, {} missing in the lists, {} only there",
            c.same,
            c.different.len(),
            c.only_map.len(),
            c.only_lists.len(),
        )
    };
    format!(
        " The lists against the map read by code: {}; {}.",
        one("calls", &check.calls),
        one("addresses", &check.routes),
    )
}

fn differences(done: &Comparison) -> String {
    let n = done.differences.len();
    let found = |n: usize| match n {
        1 => "1 difference found".to_string(),
        n => format!("{n} differences found"),
    };
    match &done.second_look {
        None if n == 0 => "no differences found".to_string(),
        None => format!("{} and not checked", found(n)),
        Some(look) => format!(
            "{}: {n} confirmed, {} where the code agrees, {} left open; listed entries that were \
             wrong: {}",
            found(look.asked),
            look.agree.len(),
            look.left_open,
            look.corrected.len(),
        ),
    }
}

#[cfg(test)]
mod tests;
