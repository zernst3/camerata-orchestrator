//! The shop of the proof apps and its corrected twin: the queries of the app against its
//! migrations (#1776). Read by code alone, no model is called.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use camerata_api_types::app_database::{Asks, Comparison, Name, RepoDatabase, Shown, What, Why};
use camerata_checks::app_database::{compare::compare, read, readers};

type Files = Vec<(String, String)>;

fn files_of(root: &Path, dir: &Path, out: &mut Files) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files_of(root, &path, out);
        } else if let Ok(text) = std::fs::read_to_string(&path) {
            let name = path.strip_prefix(root).unwrap().to_string_lossy();
            out.push((name.replace('\\', "/"), text));
        }
    }
}

fn app(name: &str) -> Files {
    let apps = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../cli/tests/fixtures/arch-proof/apps"
    );
    let root = Path::new(apps).join(name);
    let mut files = Vec::new();
    files_of(&root, &root, &mut files);
    files.sort();
    files
}

fn compared(files: &Files) -> (RepoDatabase, Comparison) {
    let repo = read(files, &readers());
    let found = compare(&BTreeMap::from([("shop".to_string(), repo.clone())]));
    (repo, found)
}

#[test]
fn the_renamed_column_of_the_shop_is_the_one_difference() {
    let (_, found) = compared(&app("acme-arch-shop"));
    let [one] = found.differences.as_slice() else {
        panic!("{:?}", found.differences);
    };
    assert_eq!(
        (one.what, one.of.to_string()),
        (What::Column, "profiles".to_string())
    );
    assert_eq!(one.name.as_deref(), Some("full_name"));
    assert_eq!(one.why, Why::RenamedTo("display_name".to_string()));
    assert_eq!(one.place.path, "app/account/page.tsx");
    let at = one.schema.as_ref().unwrap();
    assert!(at.place.path.ends_with("_profile_display_name.sql"));
    assert_eq!(
        (found.queries, found.compared, found.not_compared.len()),
        (69, 65, 4)
    );
    assert!(found.described);
}

#[test]
fn the_twin_is_silent() {
    let (repo, found) = compared(&app("acme-arch-shop-right"));
    assert_eq!(found.differences, []);
    assert_eq!(
        (found.queries, found.compared, found.not_compared.len()),
        (68, 65, 3)
    );
    // The sales report sends SQL through a pool of its own, and that is said.
    let not_read = repo.queries_not_read.iter();
    let said = not_read.map(|n| (&*n.place.path, &*n.reason));
    assert_eq!(
        said.collect::<Vec<_>>(),
        [("lib/db.ts", "queries through `pg` are not read")]
    );
    assert_eq!(found.tables.made_by_none, []);
}

/// One more migration gives a used name another one: each is found, one after the other.
#[test]
fn every_name_the_twin_asks_for_is_missed_when_it_is_renamed() {
    let mut files = app("acme-arch-shop-right");
    let (repo, _) = compared(&files);
    let mut renames: BTreeSet<(Name, Option<String>)> = BTreeSet::new();
    for query in &repo.queries {
        match &query.asks {
            Asks::Table {
                table: Shown::Shown(table),
                reads,
                writes,
                ..
            } => {
                renames.insert((table.clone(), None));
                let columns = reads.names.iter().chain(&writes.names);
                renames.extend(columns.map(|c| (table.clone(), Some(c.clone()))));
            }
            Asks::Function {
                function: Shown::Shown(function),
                ..
            } => {
                renames.insert((function.clone(), None));
            }
            _ => {}
        }
    }
    assert!(renames.len() > 80, "{}", renames.len());
    let is_function = |name: &Name| repo.schemas[0].functions.iter().any(|f| f.name == *name);
    files.push((
        "supabase/migrations/99991231000000_rename.sql".to_string(),
        String::new(),
    ));
    for (of, column) in renames {
        let kind = if is_function(&of) {
            "function"
        } else {
            "table"
        };
        files.last_mut().unwrap().1 = match &column {
            Some(column) => format!("alter table {of} rename column {column} to other_name;"),
            None => format!("alter {kind} {of} rename to other_name;"),
        };
        let (_, found) = compared(&files);
        let mut all = found.differences.iter();
        let is_it = all.any(|d| {
            d.of == of && d.name == column && d.why == Why::RenamedTo("other_name".to_string())
        });
        assert!(is_it, "{of} {column:?}: {:?}", found.differences);
    }
}
