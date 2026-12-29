//! The words for what a model of the app says and the database does not keep: a value that is
//! required, unique or taken from another table.

use camerata_api_types::app_database::{Difference, Rule, Why};

/// The rule that only the model has, if the difference is about one.
pub(super) fn rule(d: &Difference) -> Option<&Rule> {
    match &d.why {
        Why::OnlyInModel(rule) => Some(rule),
        _ => None,
    }
}

/// What the report calls such a problem.
pub(super) fn title(rule: &Rule) -> &'static str {
    match rule {
        Rule::Required => "The app expects a value that the database does not require",
        Rule::Unique => "The app expects unique values and the database allows the same one twice",
        Rule::ForeignKey(_) => "The app links two tables and the database does not check the link",
    }
}

/// `says that ... `
pub(super) fn claim(rule: &Rule) -> String {
    match rule {
        Rule::Required => "it always has a value".to_string(),
        Rule::Unique => "no two rows have the same value in it".to_string(),
        Rule::ForeignKey(to) => format!("each value in it is the one of a row in `{to}`"),
    }
}

/// `The schema files ...`
pub(super) fn lacks(rule: &Rule) -> &'static str {
    match rule {
        Rule::Required => "let it stay empty",
        Rule::Unique => "make no unique rule for it",
        Rule::ForeignKey(_) => "make no foreign key for it",
    }
}

pub(super) fn why(rule: &Rule) -> &'static str {
    match rule {
        Rule::Required => {
            "The database takes a row without the value, for example from a script or another \
             program. The code expects the value and does not check for it, so a page can fail on \
             such a row."
        }
        Rule::Unique => {
            "Two requests at the same time can save the same value twice, and nothing stops them. \
             Code that looks for the one row with the value then finds either of the two, or fails."
        }
        Rule::ForeignKey(_) => {
            "The database keeps a row whose partner was removed or never existed. Code that follows \
             the link then finds nothing."
        }
    }
}

pub(super) fn fix(rule: &Rule, file: &str, line: usize) -> String {
    let (adds, first) = match rule {
        Rule::Required => (
            "makes the column required",
            "Rows without a value need one before that.",
        ),
        Rule::Unique => (
            "adds the unique rule",
            "Rows with the same value have to be cleaned up before that.",
        ),
        Rule::ForeignKey(_) => (
            "adds the foreign key",
            "Rows that lead nowhere have to be cleaned up before that.",
        ),
    };
    format!(
        "Look at the live database first. When it lacks the rule too, add a migration that {adds}. \
         {first} When the rule is not wanted, take it out of the model in `{file}`, line {line}."
    )
}

/// The question to the reviewer.
pub(super) fn question(rule: &Rule, of: &str, name: &str) -> String {
    format!(
        "The model below says of the column `{name}` of `{of}` that {}. Does the database keep that \
         rule? `agree` means that you read the lines of a schema file that make it, `differ` that \
         no schema file does after all of them ran.",
        claim(rule)
    )
}
