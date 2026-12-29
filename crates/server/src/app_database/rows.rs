//! The text of a row about an app and its database (#1776). It names both places, says that the
//! live database may differ, and does not say which side is wrong: the comparison cannot know.
//! [`crate::two_ends::rows`] makes the row.

use camerata_api_types::app_database::{DatabaseOf, Difference, Does, Used, What, Why};
use camerata_api_types::app_server::ComparedWith;

use super::model_rules;
use super::review::name_of;
use super::RULE;
use crate::ai_audit::agent_finder::reply::Problem;
use crate::app_server::entries::spells_name;
use crate::two_ends::sheet::Reported;
use crate::two_ends::spelling::Spelled;
use crate::two_ends::Confirmed;

/// Whether a text names what the difference is about.
pub fn names_it(row: &Reported, d: &Difference) -> bool {
    spells_name(&row.text, &d.of.name) && spells_name(&row.text, name_of(d))
}

/// Whether a reported row stands on the lines of the query, or names the difference on the lines of
/// the schema: those of a table hold all its columns.
pub fn is_at_its_place(row: &Reported, d: &Difference) -> bool {
    let on = |repo: &str, place: &camerata_api_types::app_database::Place| {
        row.repo == repo
            && row.path == place.path
            && (place.line..=place.end_line).contains(&row.line)
    };
    let at_schema = d.schema.as_ref().is_some_and(|s| on(&s.repo, &s.place));
    on(&d.repo, &d.place) || (at_schema && names_it(row, d))
}

/// Whether two queries show one problem: the same name is missing for the same reason.
pub fn is_one_problem(a: &Difference, b: &Difference) -> bool {
    (a.what, &a.repo, &a.of, &a.name, &a.why, &a.schema)
        == (b.what, &b.repo, &b.of, &b.name, &b.why, &b.schema)
}

pub fn other_place(d: &Difference) -> Option<ComparedWith> {
    d.schema.as_ref().map(|there| ComparedWith {
        repo: there.repo.clone(),
        path: there.place.path.clone(),
        line: there.place.line,
    })
}

/// Where a query writes a name in another way than the schema files, and both ways.
pub fn spelled(d: &Difference) -> Spelled {
    let there = d.schema.as_ref().map_or(String::new(), |s| {
        format!(" (`{}`, line {})", s.place.path, s.place.line)
    });
    let other = d.other_spelling.as_deref().unwrap_or_default();
    let of = match d.name {
        Some(_) => format!(" of `{}`", d.of),
        None => String::new(),
    };
    Spelled {
        call: format!("{} in `{}`", doing(d), d.place.path),
        line: d.place.line,
        names: format!("`{}`{of} and `{other}`", name_of(d)),
        there,
    }
}

/// What the query does, and with the name when that is not the same.
fn doing(d: &Difference) -> String {
    let word = |does: &Does| match does {
        Does::Read => "read",
        Does::Insert => "insert",
        Does::Update => "update",
        Does::Upsert => "upsert",
        Does::Delete => "delete",
        Does::Call => "call",
    };
    let does: Vec<&str> = d.does.iter().map(word).collect();
    let does = match does.is_empty() {
        true => "query".to_string(),
        false => does.join(" or "),
    };
    let is_read = |does: &Does| matches!(does, Does::Read | Does::Delete);
    match d.used {
        Some(Used::Read) if !d.does.iter().all(is_read) => format!("{does} that reads the name"),
        Some(Used::Both) => format!("{does} that writes and reads the name"),
        _ => does,
    }
}

pub fn kind(d: &Difference) -> &'static str {
    match d.what {
        What::Table => "tables",
        What::Column | What::ColumnLeftOut => "columns",
        What::Function => "functions",
        What::Argument | What::ArgumentLeftOut => "function arguments",
    }
}

/// The database by the folder that its files stand in, since a repository can have more than one.
/// When the code does not show which one a query goes to, each one that has the name.
pub fn database(d: &Difference) -> String {
    let named = |one: &DatabaseOf| match one.database.strip_suffix('/') {
        Some(folder) => format!("{} `{folder}`", one.repo),
        // Files outside of a folder of migrations. The first one names them, and it may change.
        None => one.repo.clone(),
    };
    let all: Vec<String> = d.databases.iter().map(named).collect();
    match all.is_empty() {
        true => d.repo.clone(),
        false => all.join(" or "),
    }
}

/// The checks for several names at once.
pub fn check() -> String {
    format!("The live database may differ from these files. {CHECK}")
}

/// What the report calls such a problem.
pub fn title(one: &Confirmed<Difference>) -> &'static str {
    if one.held.is_some() {
        return "The app and the database may write a name differently";
    }
    if let Some(rule) = model_rules::rule(&one.difference) {
        return model_rules::title(rule);
    }
    match one.difference.what {
        What::Table => "The app asks for a table the schema files do not have",
        What::Column => "The app asks for a column the schema files do not have",
        What::Function => "The app calls a database function the schema files do not have",
        What::Argument => "The app gives a database function an argument it does not have",
        What::ArgumentLeftOut => "The app calls a database function without an argument it needs",
        What::ColumnLeftOut => "The app adds a row without a column it needs",
    }
}

pub fn problem(n: u32, one: &Confirmed<Difference>, line: usize, code: String) -> Problem {
    let d = &one.difference;
    let (of, name) = (&d.of, name_of(d));
    let there = d.schema.as_ref().map(|s| {
        let repo = match s.repo == d.repo {
            true => String::new(),
            false => format!(" in {}", s.repo),
        };
        format!("`{}`, line {}{repo}", s.place.path, s.place.line)
    });
    let at = |words: &str| {
        let there = there.as_ref();
        there.map_or(String::new(), |there| format!(" {words} {there}."))
    };
    let thing = match d.what {
        What::Table => format!("the table `{of}`"),
        What::Function => format!("the function `{of}`"),
        What::Column | What::ColumnLeftOut => format!("the column `{name}` of `{of}`"),
        What::Argument | What::ArgumentLeftOut => format!("the argument `{name}` of `{of}`"),
    };
    let what = match (&d.why, d.what) {
        (_, What::ArgumentLeftOut) => format!(
            "The app calls the function `{of}` without the argument `{name}`, which has no default \
             value.{}",
            at("The function is made in")
        ),
        (_, What::ColumnLeftOut) => format!(
            "The app adds a row to `{of}` without the column `{name}`, which accepts no empty value \
             and does not fill itself.{}",
            at("The schema says so in")
        ),
        (Why::RenamedTo(to), _) => format!(
            "The app uses {thing}. The schema files give it the name `{to}`.{}",
            at("That stands in")
        ),
        (Why::Removed, _) => format!(
            "The app uses {thing}. The schema files take it away.{}",
            at("That stands in")
        ),
        (Why::OnlyInModel(rule), _) => format!(
            "A model of the app says of {thing} that {}. The schema files {}.{}",
            model_rules::claim(rule),
            model_rules::lacks(rule),
            at("The column is made in")
        ),
        (Why::NeverMade | Why::Needed, _) => format!(
            "The app uses {thing}. No schema file of the inspected code makes it.{}",
            at(match d.what {
                What::Argument => "The function is made in",
                _ => "The table is made in",
            })
        ),
    };
    let left_out = matches!(d.what, What::ArgumentLeftOut | What::ColumnLeftOut);
    let throws = d.by_model || d.in_sql;
    let types = match d.not_in_types {
        true => " The types that a tool wrote from the live database do not have it either.",
        false => "",
    };
    let spelled = d.other_spelling.as_ref().map_or(String::new(), |other| {
        format!(" The schema writes it `{other}`.")
    });
    let (held, unsure_why) = match &one.held {
        None => (String::new(), String::new()),
        Some(held) => (
            format!(
                " Only the spelling differs, and something on the way may change it. {} {CHECK}",
                held.in_words("The query and the schema files")
            ),
            format!(
                "Only the spelling of the names differs, and the code cannot show that nothing on \
                 the way changes it. {CHECK}"
            ),
        ),
    };
    let (held, unsure_why) = match &one.disagrees {
        None => (held, unsure_why),
        Some(said) => (
            format!(
                "{held} {}. The files say one thing and the reviewer another, so a person decides.",
                said.trim_end_matches('.')
            ),
            "The schema files show it and the reviewer reads it the other way. The live database \
             shows which of the two is right."
                .to_string(),
        ),
    };
    let why = match left_out {
        _ if model_rules::rule(d).is_some() => model_rules::rule(d).map_or("", model_rules::why),
        true if throws => {
            "The database refuses the query every time the app sends it, so what the person wanted \
             to save is not saved."
        }
        false if throws => {
            "The database refuses every query that uses it, so the page or the action behind the \
             query fails. If the live database has the name because somebody added it by hand, the \
             app works today, and a new copy of the database lacks it."
        }
        true => {
            "The database refuses the call every time the app sends it. The client gives an error \
             back and throws nothing, so a save may do nothing and nobody sees why."
        }
        false => {
            "The database refuses the query every time the app sends it. The client gives an error \
             back and throws nothing, so a page may stay empty or a save may do nothing. If the \
             live database has the name because somebody added it by hand, the app works today, \
             and a new copy of the database lacks it."
        }
    };
    let file = &d.place.path;
    let fix = match (&d.why, left_out) {
        (Why::OnlyInModel(rule), _) => model_rules::fix(rule, file, line),
        (_, true) => format!(
            "Make the two sides agree: either `{file}`, line {line}, gives `{name}`, or a new \
             migration gives it a default value."
        ),
        (Why::RenamedTo(to), _) => format!(
            "Make the two sides agree: either `{file}`, line {line}, uses the name `{to}`, or a new \
             migration gives back the name `{name}`."
        ),
        _ => format!(
            "Look at the live database first. When it has {thing}, add the migration that makes it. \
             When it does not, `{file}`, line {line}, has to use a name that the schema has."
        ),
    };
    Problem {
        n,
        path: file.clone(),
        line,
        end_line: Some(d.place.end_line.max(line)),
        severity: one.severity.clone(),
        title: title(one).to_string(),
        code,
        what: format!(
            "{what}{spelled}{types} The live database may differ from these files.{held}"
        ),
        why: why.to_string(),
        fix: match one.held {
            None => fix,
            Some(_) => format!("When the check shows that the names do differ: {fix}"),
        },
        sure: one.held.is_none() && one.disagrees.is_none(),
        effort: "low".to_string(),
        label: RULE.to_string(),
        business: String::new(),
        unsure_why,
        only_another_way: false,
        named_by: Vec::new(),
        places: Vec::new(),
    }
}

/// The one check that settles a difference of spelling.
const CHECK: &str =
    "Look at one real answer to this query in the browser's network view, or run it \
                     once: when it gives rows and no error, nothing is wrong.";
