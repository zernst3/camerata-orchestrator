//! What the comparison found, line by line, for the operator, and what it leaves open on the record
//! of its rule. It adds no row, and it keeps the rule from reading as clean while a query was lost
//! or not compared.

use std::collections::BTreeMap;

use camerata_api_types::app_database::{
    AppDatabase, Comparison, Difference, NotCovered, NotRead, Place, RepoDatabase, Saved, What, Why,
};

use super::{model_rules, RULE};
use crate::onboard::ScanReport;

/// The most places that one line lists, and the most lines about what was left out. The rest is
/// counted.
const MOST_PLACES: usize = 40;
const MOST_LINES: usize = 60;

/// Note what stays open. The answer is for the operator alone, line by line. Empty when the
/// comparison was not switched on.
pub fn note_in_scan(report: &mut ScanReport) -> Vec<String> {
    let Some(both) = &report.app_database else {
        return Vec::new();
    };
    let done = both.comparison.as_ref().and_then(Saved::read);
    for repo in &report.repos {
        if let Some(why) = left_open(repo, both.repos.get(repo), done) {
            report.ledger.note_app_server_open(RULE, repo, why);
        }
    }
    let Some(done) = done else {
        let why = "App and database: not compared, because a repository was not read.";
        return vec![why.to_string()];
    };
    let not_read = not_read(both);
    let mut lines = vec![summary(done, not_read.len()), measures(done)];
    lines.extend(not_covered(done));
    lines.extend(differences(done));
    lines.extend(left_out(done, &not_read));
    lines
}

/// The coverage line: what the run did not compare because nothing reads it.
fn not_covered(done: &Comparison) -> Vec<String> {
    let of_repo = |(repo, all): (&String, &Vec<NotCovered>)| {
        let kinds = all.iter().map(|one| {
            let (what, first) = (not_covered_in_words(one), &one.first);
            format!("{what}, the first in {} line {}", first.path, first.line)
        });
        let kinds: Vec<String> = kinds.collect();
        format!(
            "App and database, not covered in {repo}: {}.",
            kinds.join("; ")
        )
    };
    done.not_covered.iter().map(of_repo).collect()
}

/// The differences that have no row of their own, each with where it went.
fn differences(done: &Comparison) -> Vec<String> {
    let at = |d: &Difference| format!("{} {} line {}", d.repo, d.place.path, d.place.line);
    let Some(look) = &done.second_look else {
        let unchecked = done.differences.iter().map(|d| {
            let (at, what) = (at(d), named(d));
            format!("App and database, not checked by a reviewer: {at}: {what}.")
        });
        return unchecked.collect();
    };
    let reported = look.already_reported.iter().map(|a| {
        let (d, row) = (&a.difference, &a.row);
        format!(
            "App and database: {}: {} is reported by the row at {} {} line {}, \"{}\".",
            at(d),
            named(d),
            row.repo,
            row.path,
            row.line,
            row.title,
        )
    });
    let disagreed = look.disagreed.iter().map(|n| {
        let (at, what) = (at(&n.difference), named(&n.difference));
        format!(
            "App and database, a row held for a person: {at}: {what}. {}",
            n.why
        )
    });
    let open = look.not_confirmed.iter().map(|n| {
        let (at, what) = (at(&n.difference), named(&n.difference));
        format!(
            "App and database, differs, not confirmed: {at}: {what}: {}",
            n.why
        )
    });
    reported.chain(disagreed).chain(open).collect()
}

/// What the comparison leaves open on one repository, or `None` when it settled every query.
fn left_open(
    repo: &str,
    saved: Option<&Saved<RepoDatabase>>,
    done: Option<&Comparison>,
) -> Option<String> {
    let nothing = || Some("its queries were not read".to_string());
    let Some(saved) = saved else {
        return nothing();
    };
    let Some(found) = saved.read() else {
        return saved.problem().map(str::to_string).or_else(nothing);
    };
    let mut open = Vec::new();
    let mut say = |n: usize, one: &str, many: &str| match n {
        0 => {}
        1 => open.push(format!("1 {one}")),
        n => open.push(format!("{n} {many}")),
    };
    say(
        found.queries_not_read.len(),
        "place that may ask the database for something was not read",
        "places that may ask the database for something were not read",
    );
    match done {
        Some(done) => {
            say(
                done.not_compared.iter().filter(|n| n.repo == repo).count(),
                "name or query could not be compared with the schema files",
                "names or queries could not be compared with the schema files",
            );
            let unchecked = done.differences.iter();
            let unchecked = unchecked.filter(|d| done.second_look.is_none() && d.repo == repo);
            say(
                unchecked.count(),
                "difference between the app and its database was not checked",
                "differences between the app and its database were not checked",
            );
            let not_confirmed = done.second_look.iter().flat_map(|look| &look.not_confirmed);
            let not_confirmed: Vec<&str> = not_confirmed
                .filter(|n| n.difference.repo == repo)
                .map(|n| n.why.as_str())
                .collect();
            say(
                not_confirmed.len(),
                "difference between the app and its database is not confirmed",
                "differences between the app and its database are not confirmed",
            );
            let why = crate::two_ends::given_up(not_confirmed);
            if let Some(last) = open.last_mut().filter(|_| !why.is_empty()) {
                last.push_str(why);
            }
        }
        None => open.push("the app was not compared with its database".to_string()),
    }
    let not_covered = match done {
        Some(done) => done.not_covered.get(repo),
        None => Some(&found.not_covered),
    };
    open.extend(not_covered.into_iter().flatten().map(not_covered_in_words));
    (!open.is_empty()).then(|| open.join("; "))
}

/// One way to ask a database that no reader reads: a package, a language, a kind of query.
fn not_covered_in_words(one: &NotCovered) -> String {
    let places = match one.places {
        1 => "1 place".to_string(),
        n => format!("{n} places"),
    };
    format!("{} are not compared ({places})", one.what)
}

/// The places that no reader reads, each with its repository.
fn not_read(both: &AppDatabase) -> Vec<(&str, &NotRead)> {
    let repos = both.repos.iter();
    let read = repos.filter_map(|(repo, saved)| Some((repo.as_str(), saved.read()?)));
    let all = read.flat_map(|(repo, found)| found.queries_not_read.iter().map(move |n| (repo, n)));
    all.collect()
}

/// What was not compared, by its reason and with every place and name.
fn left_out(done: &Comparison, not_read: &[(&str, &NotRead)]) -> Vec<String> {
    let at = |repo: &str, place: &Place, name: Option<String>| {
        let name = name.map_or(String::new(), |name| format!(" `{name}`"));
        format!("{repo} {} line {}{name}", place.path, place.line)
    };
    let mut by_reason: BTreeMap<(&str, &str), Vec<String>> = BTreeMap::new();
    let and_more = |more: usize| match more {
        0 => String::new(),
        1 => " and 1 more place".to_string(),
        n => format!(" and {n} more places"),
    };
    for one in &done.not_compared {
        let place = at(&one.repo, &one.place, one.name.clone()) + &and_more(one.more);
        let same = by_reason.entry(("not compared", &one.reason)).or_default();
        same.push(place);
    }
    for (repo, one) in not_read {
        let same = by_reason.entry(("not read", &one.reason)).or_default();
        same.push(at(repo, &one.place, None) + &and_more(one.more));
    }
    let only_in_types = "only the types of the live database have the name";
    for one in &done.in_types_only {
        let name = match &one.name {
            Some(name) => format!("{}.{name}", one.of),
            None => one.of.to_string(),
        };
        let same = by_reason.entry(("a note", only_in_types)).or_default();
        same.push(at(&one.repo, &one.place, Some(name)));
    }
    let more = by_reason.len().saturating_sub(MOST_LINES);
    let mut lines: Vec<String> = by_reason
        .into_iter()
        .take(MOST_LINES)
        .map(|((what, reason), places)| {
            let more = places.len().saturating_sub(MOST_PLACES);
            let mut listed = places.into_iter().take(MOST_PLACES).collect::<Vec<_>>();
            if more > 0 {
                listed.push(format!(
                    "and {more} more, {MOST_PLACES} is the most listed here"
                ));
            }
            format!("App and database, {what}: {reason}: {}.", listed.join("; "))
        })
        .collect();
    if more > 0 {
        lines.push(format!(
            "App and database, not compared: {more} more reasons, {MOST_LINES} is the most listed \
             here. The saved report has them all."
        ));
    }
    lines
}

fn summary(done: &Comparison, not_read: usize) -> String {
    format!(
        "App and database: {} queries read, {} compared in full, {} ask for all columns and name \
         none, {} names or queries not compared, {not_read} places not read; {}; {} names only in the types of the live database.",
        done.queries,
        done.compared,
        done.all_columns,
        done.not_compared.len(),
        counted(done),
        done.in_types_only.len(),
    )
}

fn counted(done: &Comparison) -> String {
    let n = done.differences.len();
    let Some(look) = &done.second_look else {
        return format!("{n} differences");
    };
    let held = done.differences.iter();
    let held = held.filter(|d| d.other_spelling.is_some()).count();
    let other = match look.disagreed.len() {
        0 => String::new(),
        k => format!(", {k} that the files prove and the reviewer reads the other way"),
    };
    format!(
        "{} differences, {} confirmed by a reviewer ({held} of them only in the spelling of a \
         name, held for a decision){other} and {} not confirmed",
        look.asked,
        n.saturating_sub(look.disagreed.len()),
        look.left_open
    )
}

/// Both ways to tell that the files don't describe the database (the second decides nothing yet).
/// Both count what the comparison found, before a reviewer looked.
fn measures(done: &Comparison) -> String {
    let said = |described: bool, rows: usize| match described {
        true => format!("described, {rows} differences"),
        false => "not described".to_string(),
    };
    let look = done.second_look.as_ref();
    let found = look.map_or(done.differences.len(), |look| look.asked);
    let none: Vec<String> = done
        .tables
        .made_by_none
        .iter()
        .map(|n| format!("`{n}`"))
        .collect();
    let names = if none.is_empty() {
        String::new()
    } else {
        format!(" ({})", none.join(", "))
    };
    format!(
        "App and database: {} tables used, {} made by no file{names}. With two such tables as the \
         limit the database is {}; with two and a quarter of those used it is {}.",
        done.tables.used,
        none.len(),
        said(done.described, found),
        said(
            done.second_measure.described,
            done.second_measure.differences.len()
        ),
    )
}

/// The difference in words, without its place in the app.
fn named(d: &Difference) -> String {
    let name = d.name.as_deref().unwrap_or_default();
    let what = match d.what {
        What::Table => format!("the table `{}`", d.of),
        What::Function => format!("the function `{}`", d.of),
        What::Column | What::ColumnLeftOut => format!("the column `{name}` of `{}`", d.of),
        What::Argument | What::ArgumentLeftOut => format!("the argument `{name}` of `{}`", d.of),
    };
    let why = match &d.why {
        Why::NeverMade => "is in no schema file".to_string(),
        Why::Removed => "was removed".to_string(),
        Why::RenamedTo(to) => format!("is now `{to}`"),
        Why::Needed => "is needed and not given".to_string(),
        Why::OnlyInModel(rule) => format!(
            "is in a model that says that {}, and the schema files {}",
            model_rules::claim(rule),
            model_rules::lacks(rule)
        ),
    };
    let at = d.schema.as_ref().map_or(String::new(), |s| {
        format!(" ({} {} line {})", s.repo, s.place.path, s.place.line)
    });
    let spelled = d
        .other_spelling
        .as_ref()
        .map_or(String::new(), |s| format!(", but `{s}` is there"));
    let types = if d.not_in_types {
        ", and not in the types of the live database"
    } else {
        ""
    };
    format!("{what} {why}{at}{spelled}{types}")
}
