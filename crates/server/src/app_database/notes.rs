//! What the comparison found, line by line, for the operator.

use camerata_api_types::app_database::{Comparison, Difference, Saved, What, Why};

use crate::onboard::ScanReport;

/// The lines for the notes of the run. Empty when the comparison was not switched on.
pub fn notes(report: &ScanReport) -> Vec<String> {
    let Some(both) = &report.app_database else {
        return Vec::new();
    };
    let Some(done) = both.comparison.as_ref().and_then(Saved::read) else {
        let why = "App and database: not compared, because a repository was not read.";
        return vec![why.to_string()];
    };
    let not_read: usize = both
        .repos
        .values()
        .filter_map(Saved::read)
        .map(|r| r.queries_not_read.len())
        .sum();
    let mut lines = vec![summary(done, not_read), measures(done)];
    lines.extend(done.differences.iter().map(|d| {
        let (what, place) = (named(d), &d.place);
        format!(
            "App and database, not checked by a reviewer: {} {} line {}: {what}.",
            d.repo, place.path, place.line
        )
    }));
    lines
}

fn summary(done: &Comparison, not_read: usize) -> String {
    format!(
        "App and database: {} queries read, {} compared in full, {} names or queries not \
         compared, {not_read} places not read; {} differences; {} names only in the types of the \
         live database.",
        done.queries,
        done.compared,
        done.not_compared.len(),
        done.differences.len(),
        done.in_types_only.len(),
    )
}

/// Both ways to tell that the files don't describe the database (the second decides nothing yet).
fn measures(done: &Comparison) -> String {
    let said = |described: bool, rows: usize| match described {
        true => format!("described, {rows} differences"),
        false => "not described".to_string(),
    };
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
        said(done.described, done.differences.len()),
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
        What::Column => format!("the column `{name}` of `{}`", d.of),
        What::Argument | What::ArgumentLeftOut => format!("the argument `{name}` of `{}`", d.of),
    };
    let why = match &d.why {
        Why::NeverMade => "is in no schema file".to_string(),
        Why::Removed => "was removed".to_string(),
        Why::RenamedTo(to) => format!("is now `{to}`"),
        Why::Needed => "is needed and not given".to_string(),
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
