//! App against database: the queries of one folder against the schema files of the same folder.
//!
//! The inspection keeps generated files apart and drops their queries. This counts them, but for a
//! file that says itself that a tool wrote it.

use std::collections::BTreeMap;

use camerata_api_types::app_database::{Asks, Difference, Name, Place, Rule, Shown, What, Why};
use camerata_checks::app_database::{self, compare};

use super::counts::Counts;
use super::Folder;

pub(super) fn count(folder: &Folder) -> Counts {
    let files = [folder.files.as_slice(), &folder.read_here].concat();
    let mut read = app_database::read(&files, &app_database::readers());
    let is_read = |path: &String| folder.read_here.iter().any(|(large, _)| large == path);
    let mut left_out: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (path, why) in folder.not_given.iter().filter(|(path, _)| !is_read(path)) {
        let same = left_out.entry(why.as_str()).or_default();
        same.push(path.clone());
    }
    for (why, paths) in left_out {
        read.add(app_database::left_out(&paths, why));
    }
    let tables = read.schemas.iter().map(|s| s.tables.len() + s.views.len());
    let functions = read.schemas.iter().map(|s| s.functions.len());
    let mut counts = Counts {
        sides: BTreeMap::from([
            ("queries", read.queries.len()),
            ("tables and views", tables.sum()),
            ("functions", functions.sum()),
        ]),
        basis: "Agreements count queries. Every place that is not read or not compared is one \
                \"can't tell\".",
        ..Counts::default()
    };
    let not_read = read.queries_not_read.clone();
    let shown = read.queries.iter().filter(|q| {
        matches!(
            &q.asks,
            Asks::Table {
                table: Shown::Shown(_),
                ..
            } | Asks::Function {
                function: Shown::Shown(_),
                ..
            }
        )
    });
    counts.extra.insert("queries with a name", shown.count());
    let done = compare::compare(&BTreeMap::from([(folder.name.clone(), read)]));
    let differ: std::collections::BTreeSet<&Place> =
        done.differences.iter().map(|d| &d.place).collect();
    counts.agree = done.compared.saturating_sub(differ.len());
    counts.extra.extend([
        ("tables the app uses", done.tables.used),
        (
            "used tables that no file makes",
            done.tables.made_by_none.len(),
        ),
        ("queries for all columns", done.all_columns),
        ("tables of models compared", done.models),
        ("names only in the live types", done.in_types_only.len()),
    ]);
    for one in &done.differences {
        // The inspection holds such a row for a person.
        counts.difference(one.other_spelling.is_some());
        counts.differences.push(line(one));
    }
    for one in &done.not_compared {
        counts.open(&one.reason);
        let name = one.name.as_deref().unwrap_or("the query");
        let (path, line) = (&one.place.path, one.place.line);
        let more = and_more(one.more);
        let note = format!("can't tell, {name} in {path}:{line}{more}: {}", one.reason);
        counts.notes.push(note);
    }
    for one in &not_read {
        counts.open(&one.reason);
        let (path, line) = (&one.place.path, one.place.line);
        let note = format!(
            "can't tell, a place not read in {path}:{line}{}: {}",
            and_more(one.more),
            one.reason
        );
        counts.notes.push(note);
    }
    for one in done.not_covered.values().flatten() {
        let (path, line) = (&one.first.path, one.first.line);
        let note = format!(
            "not covered, {} ({}, first {path}:{line})",
            one.what, one.places
        );
        counts.notes.push(note);
    }
    for one in &done.in_types_only {
        let (path, line) = (&one.place.path, one.place.line);
        let name = full(&one.of, one.name.as_deref());
        let note = format!("{name} in {path}:{line} stands only in the types of the live database");
        counts.notes.push(note);
    }
    counts
}

fn and_more(more: usize) -> String {
    match more {
        0 => String::new(),
        n => format!(" (and {n} more)"),
    }
}

fn full(of: &Name, name: Option<&str>) -> String {
    match name {
        Some(name) => format!("`{of}.{name}`"),
        None => format!("`{of}`"),
    }
}

fn line(one: &Difference) -> String {
    let what = match one.what {
        What::Table => "table",
        What::Column => "column",
        What::Function => "function",
        What::Argument => "argument",
        What::ArgumentLeftOut => "argument left out",
        What::ColumnLeftOut => "column left out",
    };
    let why = match &one.why {
        Why::NeverMade => "no file makes it".to_string(),
        Why::Removed => "a file removes it".to_string(),
        Why::RenamedTo(to) => format!("a file renames it to `{to}`"),
        Why::Needed => "it is needed".to_string(),
        Why::OnlyInModel(Rule::Required) => "only the model says it is required".to_string(),
        Why::OnlyInModel(Rule::Unique) => "only the model says it is unique".to_string(),
        Why::OnlyInModel(Rule::ForeignKey(to)) => format!("only the model says it leads to `{to}`"),
    };
    let spelled = one.other_spelling.as_ref();
    let spelled = spelled.map_or(String::new(), |name| format!(", the files have `{name}`"));
    let schema = one.schema.as_ref();
    let schema = schema.map_or(String::new(), |s| {
        format!(" ({}:{})", s.place.path, s.place.line)
    });
    let name = full(&one.of, one.name.as_deref());
    let (path, line) = (&one.place.path, one.place.line);
    format!("{path}:{line}: {what} {name}: {why}{spelled}{schema}")
}
