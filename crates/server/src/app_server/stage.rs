//! What the comparison leaves open, on the record of its rule (#1776): the last step on the report,
//! after [`super::in_scan`] compared the lists. It spends nothing and adds no row, and it keeps the
//! rule from reading as clean while a call was lost or not compared.

use std::collections::BTreeSet;

use camerata_api_types::app_server::{
    AppServer, Checked, Comparison, Difference, MapCheck, NotCompared, RepoLists, Saved,
    SecondLook, What,
};

use super::entries::OTHER_PART;
use super::pair::reasons::NO_SERVER;
use crate::onboard::ScanReport;

/// The rule a difference between an app and its server falls under.
pub const RULE: &str = "ARCH-APP-SERVER-AGREE-1";

/// The rule of a run whose code shows no call and server to compare: it is not assessed, and it says
/// why. Nothing is wrong with the app, so it is no failed part.
pub fn note_nothing_to_compare(report: &mut ScanReport) {
    for (repo, why) in nothing_to_compare(&report.repos) {
        report.ledger.note_app_server_open(RULE, &repo, why);
    }
}

/// Code saw a call and a server before the lists were asked for, so a list without a call is short.
const NO_CALL_LISTED: &str =
    "the app was not compared with its server, because the lists hold no call of the app";

fn nothing_to_compare<'a>(repos: impl IntoIterator<Item = &'a String>) -> Vec<(String, String)> {
    let why = || super::NOTHING_TO_COMPARE.to_string();
    repos.into_iter().map(|r| (r.clone(), why())).collect()
}

/// Whether the ledger says that the inspection has no app and server to compare.
pub fn has_nothing_to_compare(ledger: &crate::scan_ledger::ScanLedger) -> bool {
    let mut entries = ledger.rules().filter(|e| e.rule_id == RULE);
    entries.any(|e| e.app_server_open.as_deref() == Some(super::NOTHING_TO_COMPARE))
}

/// Whether a run that compares the app with its server had something to compare. `true` while that
/// is not known, because the inspection is not complete.
pub fn had_something_to_compare(report: &ScanReport) -> bool {
    report.app_server.as_ref().is_some_and(|lists| {
        let done = lists.comparison.as_ref().and_then(Saved::read);
        done.is_none_or(|done| done.compared > 0)
    })
}

/// Note what stays open. The answer is for the operator alone, line by line: the counts, and each
/// difference that is no row of its own. Empty when the run made no lists.
pub fn note_in_scan(report: &mut ScanReport) -> Vec<String> {
    let Some(lists) = report.app_server.as_mut() else {
        return Vec::new();
    };
    // A repository that gave nothing at all may hold the server a call goes to.
    for repo in &report.repos {
        let nothing = || super::of_repo(None, &super::NotListed::default(), None);
        lists.repos.entry(repo.clone()).or_insert_with(nothing);
    }
    let done = lists.comparison.as_ref().and_then(Saved::read);
    // With every list whole, no server in them and none in the code ([`super::in_scan`] looked), none
    // is part of this inspection. A call to it leaves nothing to look at here.
    let whole = |saved: &Saved<RepoLists>| saved.read().is_some_and(|l| l.gaps.is_empty());
    let no_server = lists.repos.values().all(whole);
    let is_open = |n: &NotCompared| !(no_server && n.reason == NO_SERVER);
    let mut open = Vec::new();
    for (repo, saved) in &lists.repos {
        let why = left_open(repo, saved, done, is_open);
        open.extend(why.map(|why| (repo.clone(), why)));
    }
    match done {
        Some(done) if open.is_empty() && done.calls == 0 => {
            let repos = lists.repos.keys();
            open.extend(repos.map(|repo| (repo.clone(), NO_CALL_LISTED.to_string())));
        }
        Some(done) if open.is_empty() && done.compared == 0 => {
            open = nothing_to_compare(lists.repos.keys());
        }
        _ => {}
    }
    for (repo, why) in open {
        report.ledger.note_app_server_open(RULE, &repo, why);
    }
    let Some(done) = done else {
        let why = "App and server: not compared, because the inspection is not complete.";
        return vec![why.to_string()];
    };
    let mut lines = vec![summary(lists, done)];
    lines.extend(done.second_look.iter().flat_map(without_a_row));
    lines
}

/// The differences that got no row, each with where it went. The words of a reviewer may rest on
/// what the code says about itself, so a person has to be able to look.
fn without_a_row(look: &SecondLook) -> impl Iterator<Item = String> + '_ {
    let reported = look.already_reported.iter().map(|a| {
        let row = &a.row;
        format!(
            "App and server: {} is reported by the row at {} {} line {}, \"{}\".",
            named(&a.difference),
            row.repo,
            row.path,
            row.line,
            row.title,
        )
    });
    let agree = look.agree.iter().map(|a| {
        format!(
            "App and server: {} is no problem, the reviewer says that the code agrees: {}",
            named(&a.difference),
            a.why,
        )
    });
    let open = look.not_confirmed.iter().map(|open| {
        let d = &open.difference;
        let there = d.compared_with.as_ref().map_or(String::new(), |to| {
            format!(" ({} {} line {})", d.server, to.place.path, to.place.line)
        });
        format!(
            "App and server, differs, not confirmed: {}{there}: {}",
            named(d).trim_end_matches(','),
            open.why,
        )
    });
    reported.chain(agree).chain(open)
}

/// A difference in a line: where the call is, and what seemed to differ.
fn named(d: &Difference) -> String {
    let call = match &d.method {
        Some(method) => format!("`{method} {}`", d.address),
        None => format!("`{}`", d.address),
    };
    let place = |name: &String| {
        let there = d.other_level.iter().find(|l| l.name == *name);
        there.map_or(String::new(), |l| {
            format!(" (there: `{}`)", l.at.join("`, `"))
        })
    };
    let names = d.names.iter().map(|n| format!("`{n}`{}", place(n)));
    let names = names.collect::<Vec<_>>().join(", ");
    let what = match d.what {
        What::MissingAddress => format!("the address {call}"),
        What::WrongMethod => format!("the method of {call}"),
        What::NotSent => format!("{names}, which {call} leaves out,"),
        What::NotGiven => format!("{names}, which the app reads from {call},"),
    };
    format!("{} {} line {}: {what}", d.repo, d.place.path, d.place.line)
}

/// What the comparison leaves open on one repository, or `None` when it settled every call.
fn left_open(
    repo: &str,
    saved: &Saved<RepoLists>,
    comparison: Option<&Comparison>,
    is_open: impl Fn(&NotCompared) -> bool,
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
            let left = done.not_compared.iter().filter(|n| is_open(n));
            say(
                left.filter(|n| n.repo == repo).count(),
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
            let not_confirmed = done.second_look.iter().flat_map(|look| &look.not_confirmed);
            let not_confirmed: Vec<&str> = not_confirmed
                .filter(|n| n.difference.repo == repo)
                .map(|n| n.why.as_str())
                .collect();
            say(
                not_confirmed.len(),
                "difference between the app and its server is not confirmed",
                "differences between the app and its server are not confirmed",
            );
            let why = crate::two_ends::given_up(not_confirmed);
            if let Some(last) = open.last_mut().filter(|_| !why.is_empty()) {
                last.push_str(why);
            }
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
        Some(look) => {
            format!(
            "{}: {n} confirmed{}{}, {} where the code agrees, {} not confirmed; listed entries that \
             were wrong: {}",
            found(look.asked),
            match done.differences.iter().filter(|d| !d.other_spelling.is_empty()).count() {
                0 => String::new(),
                held => format!(" ({held} only in the spelling of a name, held for a decision)"),
            },
            match look.already_reported.len() {
                0 => String::new(),
                other => format!(
                    " ({} with a row of its own, {other} reported by another row)",
                    n.saturating_sub(other)
                ),
            },
            look.agree.len(),
            look.left_open,
            look.corrected.len(),
        )
        }
    }
}

#[cfg(test)]
mod tests;
