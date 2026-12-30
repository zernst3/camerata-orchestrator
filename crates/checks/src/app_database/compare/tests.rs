use camerata_api_types::app_database::{Hides, NotRead, Rule};

use super::*;
use crate::app_database::{read, readers, Reader};

mod addresses;
mod another_client;
mod behind;
mod casts;
mod changed_rows;
mod clients_by_hand;
mod conflict;
mod correct_apps;
mod extensions;
mod filters;
mod forms_of_a_row;
mod function_rows;
mod given;
mod joins;
mod keys_of_models;
mod letters;
mod listeners;
mod little_hidden;
mod loaded_later;
mod may_be_gone;
mod models;
mod models_in_part;
mod new_rows;
mod no_statement;
mod nothing_silent;
mod numbered_files;
mod old_migrations;
mod one_address;
mod optional_fields;
mod orders_of_psql;
mod other_kinds;
mod other_projects;
mod own_project;
mod rows;
mod rows_of_loops;
mod second_database;
mod second_tables;
mod signs;
mod sql_in_code;
mod sql_scopes;
mod sql_words;
mod sqlite;
mod triggers;
mod two_databases;
mod typed_rows;
mod unsure_files;
mod variable_tables;

const CLIENT: &str = "import { createClient } from '@supabase/supabase-js';
const supabase = createClient(url, key);
";

/// The comparison of one app: its migration, one after the other, and one file with queries.
fn compared(migrations: &[&str], code: &str) -> Comparison {
    compared_with(migrations, code, &[])
}

fn compared_with(migrations: &[&str], code: &str, more: &[(&str, &str)]) -> Comparison {
    let named = migrations.iter().enumerate();
    let mut files: Vec<(String, String)> = named
        .map(|(i, text)| {
            let path = format!("supabase/migrations/{:04}_step.sql", i + 1);
            (path, text.to_string())
        })
        .collect();
    files.push(("src/a.ts".to_string(), format!("{CLIENT}{code}")));
    files.extend(more.iter().map(|(p, t)| (p.to_string(), t.to_string())));
    let repo = read(&files, &readers());
    compare(&BTreeMap::from([("shop".to_string(), repo)]))
}

/// `column orders.due (renamed to due_on)`: every difference.
fn differences(comparison: &Comparison) -> Vec<String> {
    comparison.differences.iter().map(said).collect()
}

fn said(one: &Difference) -> String {
    let what = match one.what {
        What::Table => "table",
        What::Column => "column",
        What::Function => "function",
        What::Argument => "argument",
        What::ArgumentLeftOut | What::ColumnLeftOut => "left out",
    };
    let why = match &one.why {
        Why::NeverMade => "never made".to_string(),
        Why::Removed => "removed".to_string(),
        Why::RenamedTo(name) => format!("renamed to {name}"),
        Why::Needed => "needed".to_string(),
        Why::OnlyInModel(Rule::Required) => "only the model says required".to_string(),
        Why::OnlyInModel(Rule::Unique) => "only the model says unique".to_string(),
        Why::OnlyInModel(Rule::ForeignKey(to)) => format!("only the model leads to {to}"),
    };
    let name = one.name.iter().map(|n| format!(".{n}")).collect::<String>();
    format!("{what} {}{name} ({why})", one.of)
}

/// The reason why the name is not compared.
fn reason<'a>(comparison: &'a Comparison, name: &str) -> &'a str {
    let mut all = comparison.not_compared.iter();
    // One cause for several tables stands there once, with all of their names.
    let is_in = |names: &str| names == name || names.split([',', ';']).any(|n| n.trim() == name);
    let found = all.find(|n| n.name.as_deref().is_some_and(is_in));
    let found = found.unwrap_or_else(|| panic!("{name}: {:?}", comparison.not_compared));
    &found.reason
}
