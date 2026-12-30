//! Copies of a schema that nothing uses: a tool writes one beside the code, to be copied by hand.
//! What such a file says is no claim of the app.

use std::collections::BTreeSet;

use camerata_api_types::app_database::{Hides, NotRead, RepoDatabase, Schema};

use super::config::Configs;
use super::{at, TABLES};
use crate::app_database::models::{Files, NAMED_BY_A_MODEL};
use crate::app_database::words;
use crate::client_server::syntax::is_ecma;

/// How the coverage line calls them.
const COPY: &str = "copies of a Drizzle schema that no file uses";

type File = (String, String);

/// The files of `own` without the copies that no file uses. What a copy names may be in the
/// database all the same, and a query that asks for it is not reported.
pub(super) fn only<'f>(
    own: Vec<&'f File>,
    files: &Files,
    found: &mut RepoDatabase,
) -> Vec<&'f File> {
    if own.len() < 2 {
        return own;
    }
    let configs = Configs::read(files);
    let tables: Vec<BTreeSet<&str>> = own.iter().map(|(_, text)| named(text)).collect();
    let is_copy = |i: usize| {
        let others = tables.iter().enumerate().filter(|(j, _)| *j != i);
        let others: BTreeSet<&str> = others
            .flat_map(|(_, names)| names.iter().copied())
            .collect();
        let twice = tables[i].iter().filter(|name| others.contains(*name));
        let twice = twice.count();
        let path = &own[i].0;
        twice * 2 > tables[i].len() && !configs.names(path) && !is_loaded(path, files)
    };
    let copies: BTreeSet<&str> = (0..own.len())
        .filter(|i| is_copy(*i))
        .map(|i| own[i].0.as_str())
        .collect();
    for (path, text) in own.iter().filter(|(p, _)| copies.contains(p.as_str())) {
        found.leave_out(COPY, &at(path, 1));
        found.schemas.push(Schema {
            database: path.clone(),
            not_read: vec![NotRead {
                more: 0,
                place: at(path, 1),
                reason: NAMED_BY_A_MODEL.to_string(),
                hides: Hides::Names(words(text)),
            }],
            ..Schema::default()
        });
    }
    own.into_iter()
        .filter(|(path, _)| !copies.contains(path.as_str()))
        .collect()
}

/// The names of the tables, as they stand in the text.
fn named(text: &str) -> BTreeSet<&str> {
    let calls = TABLES.iter().flat_map(|call| {
        text.match_indices(call)
            .map(|(at, _)| &text[at + call.len()..])
    });
    let names = calls.filter_map(|rest| {
        let rest = rest.strip_prefix('(')?.trim_start();
        let sign = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        rest[1..].split(sign).next()
    });
    names.collect()
}

/// Whether some other file names this one in a path: `from "./auth-schema"`,
/// `"./schema": "./src/schema.ts"`. A file that stands for its folder always counts as loaded.
fn is_loaded(path: &str, files: &Files) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.split('.').next().unwrap_or(file);
    if stem == "index" {
        return true;
    }
    let names_it = |text: &str| {
        text.match_indices(stem).any(|(at, _)| {
            let rest = &text[at + stem.len()..];
            let rest = [".ts", ".js", ".mjs", ".mts", ".tsx"]
                .iter()
                .find_map(|end| rest.strip_prefix(end))
                .unwrap_or(rest);
            text[..at].ends_with('/') && rest.starts_with(['"', '\'', '`'])
        })
    };
    files
        .iter()
        .filter(|(other, _)| other != path && (is_ecma(other) || other.ends_with(".json")))
        .any(|(_, text)| names_it(text))
}
