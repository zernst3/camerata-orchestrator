use camerata_api_types::app_database::{Function, Table};

use super::*;

mod doubt;
mod order;
mod rules;
mod statements;

const DIR: &str = "supabase/migrations/";

/// The one schema that these files make, each in the folder of the migrations.
fn migrated(files: &[&str]) -> Schema {
    let named = files.iter().enumerate();
    let named: Vec<File> = named
        .map(|(i, text)| (format!("{DIR}{:04}_step.sql", i + 1), text.to_string()))
        .collect();
    one(&named)
}

fn one(files: &[File]) -> Schema {
    let mut schemas = SqlFiles.read(files).schemas;
    assert_eq!(schemas.len(), 1);
    schemas.remove(0)
}

fn files(of: &[(&str, &str)]) -> Vec<File> {
    let pairs = of.iter();
    pairs.map(|(p, t)| (p.to_string(), t.to_string())).collect()
}

fn table<'a>(schema: &'a Schema, name: &str) -> &'a Table {
    let mut tables = schema.tables.iter();
    let found = tables.find(|t| t.name.to_string() == name);
    found.unwrap_or_else(|| panic!("no table {name} in {:?}", tables_of(schema)))
}

fn tables_of(schema: &Schema) -> Vec<String> {
    schema.tables.iter().map(|t| t.name.to_string()).collect()
}

fn columns(schema: &Schema, name: &str) -> Vec<String> {
    let columns = table(schema, name).columns.iter();
    columns.map(|c| c.name.clone()).collect()
}

/// `f(a, b?)`: every function with its arguments, `?` behind one that a call may leave out.
fn functions(schema: &Schema) -> Vec<String> {
    let said = |f: &Function| {
        let one = f.arguments.iter().map(|a| {
            let name = a.name.as_deref().unwrap_or("-");
            format!("{name}{}", if a.optional { "?" } else { "" })
        });
        let any = if f.takes_any { " any" } else { "" };
        format!("{}({}){any}", f.name, one.collect::<Vec<_>>().join(", "))
    };
    schema.functions.iter().map(said).collect()
}

/// What hides something, the extensions that are always there left out.
fn hidden(schema: &Schema) -> Vec<&Hides> {
    let all = schema.not_read.iter();
    all.filter(|n| !n.reason.contains("extension"))
        .map(|n| &n.hides)
        .collect()
}

fn hides_name(schema: &Schema, name: &str) -> bool {
    hidden(schema).iter().any(|h| match h {
        Hides::Names(names) => names.iter().any(|n| n == name),
        Hides::Everything => true,
        _ => false,
    })
}
