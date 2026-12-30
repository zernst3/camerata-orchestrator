use camerata_api_types::app_database::Related;

use super::*;

mod asks;
mod by_type;
mod chosen_names;
mod clients;
mod contexts;
mod frameworks;
mod listed;
mod made_rows;
mod many_ways;
mod other_files;
mod plugins;
mod put_together;
mod schemas;
mod through_helpers;
mod workspaces;

const CLIENT: &str = "import { createClient } from \"@supabase/supabase-js\";
const supabase = createClient(url, key);
";

fn read(files: &[(&str, &str)]) -> RepoDatabase {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(p, t)| (p.to_string(), t.to_string()))
        .collect();
    SupabaseJs.read(&files)
}

/// What the queries of one file ask, below a client.
fn asked(code: &str) -> Vec<String> {
    let text = format!("{CLIENT}{code}");
    read(&[("src/a.ts", &text)])
        .queries
        .iter()
        .map(said)
        .collect()
}

/// `orders reads[id, *] writes[note] customers(name)`. A `*` says that names are missing.
fn said(query: &Query) -> String {
    match &query.asks {
        Asks::Table {
            table,
            reads,
            writes,
            related,
            ..
        } => {
            let mut parts = vec![shown(table)];
            for (what, fields) in [("reads", reads), ("writes", writes)] {
                if !fields.names.is_empty() || !fields.all {
                    parts.push(format!("{what}[{}]", names(fields)));
                }
            }
            parts.extend(related.iter().map(reached));
            parts.join(" ")
        }
        Asks::Function {
            function,
            arguments,
            rows,
        } => {
            let rows = rows.as_ref();
            let rows = rows.map(|rows| format!(" rows[{}]", names(&rows.reads)));
            let rows = rows.unwrap_or_default();
            format!("{}({}){rows}", shown(function), names(arguments))
        }
    }
}

fn shown(name: &Shown<Name>) -> String {
    match name {
        Shown::Shown(name) => name.to_string(),
        Shown::NotShown { .. } => "?".to_string(),
    }
}

fn names(fields: &Fields) -> String {
    let mut names: Vec<&str> = fields.names.iter().map(String::as_str).collect();
    if !fields.all {
        names.push("*");
    }
    names.join(", ")
}

fn reached(table: &Related) -> String {
    let more: String = table
        .related
        .iter()
        .map(|r| format!(" {}", reached(r)))
        .collect();
    format!("{}({}{more})", table.name, names(&table.reads))
}
