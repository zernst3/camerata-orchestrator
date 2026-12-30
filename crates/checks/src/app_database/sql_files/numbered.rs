//! A folder of numbered files that the app's own code runs in their order, under any name:
//! `sql/001_init.sql`, `sql/002_orders.sql`.

use std::collections::{BTreeMap, BTreeSet};

use super::File;
use crate::extract::paths::is_test_path;

/// The folder, as `db/sql/`. `None` when there is more than one: nothing says then which of them
/// describes the database.
pub(super) fn folder(files: &[File], counted: &[&File]) -> Option<String> {
    let mut folders: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (path, _) in files.iter().filter(|(path, _)| path.ends_with(".sql")) {
        let (folder, name) = path.rsplit_once('/')?;
        folders.entry(folder).or_default().push(name);
    }
    let makes_a_table = |folder: &str| {
        let mut own = counted.iter().filter(|f| is_in(&f.0, folder));
        own.any(|f| !super::tables_made(&f.1).is_empty())
    };
    let all_count = |folder: &str, names: &[&str]| {
        counted.iter().filter(|f| is_in(&f.0, folder)).count() == names.len()
    };
    let mut found = folders.iter().filter(|(folder, names)| {
        is_numbered(names)
            && all_count(folder, names)
            && makes_a_table(folder)
            && files.iter().any(|file| runs_all_of(file, folder))
    });
    match (found.next(), found.next()) {
        (Some((folder, _)), None) => Some(format!("{folder}/")),
        _ => None,
    }
}

/// Whether the file stands in the folder itself.
pub(super) fn is_in(path: &str, folder: &str) -> bool {
    path.rsplit_once('/')
        .is_some_and(|(own, _)| own == folder.trim_end_matches('/'))
}

/// Whether each name begins with a number (or a date) that no other one has.
fn is_numbered(names: &[&str]) -> bool {
    let number = |name: &&str| {
        let end = name.find(|c: char| !c.is_ascii_digit())?;
        name[..end].parse::<u128>().ok()
    };
    let numbers: Option<BTreeSet<u128>> = names.iter().map(number).collect();
    names.len() > 1 && numbers.is_some_and(|numbers| numbers.len() == names.len())
}

/// Whether code of the app lists the folder and takes its files of SQL. A test has a database of its
/// own.
fn runs_all_of((path, text): &File, folder: &str) -> bool {
    const LISTS: &[&str] = &["readdir", "glob(", "*.sql", "docker-entrypoint-initdb.d"];
    let name = folder.rsplit('/').next().unwrap_or(folder);
    let is_named = || {
        text.match_indices(name).any(|(at, _)| {
            let before = text[..at].chars().next_back();
            let after = text[at + name.len()..].chars().next();
            matches!(before, Some('"' | '\'' | '`' | '/'))
                && matches!(after, Some('"' | '\'' | '`' | '/' | ':'))
        })
    };
    !path.ends_with(".sql")
        && !path.ends_with(".md")
        && !is_test_path(path)
        && text.contains(".sql")
        && LISTS.iter().any(|one| text.contains(one))
        && is_named()
}
