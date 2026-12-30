//! Queries through a client of PostgreSQL for a table that only the files for another kind of database
//! make, as those of a small store on the device beside the database.

use std::collections::BTreeSet;

use camerata_api_types::app_database::{Asks, Name, RepoDatabase, Shown};

use super::sql_files::dialect::{shown, Dialect};
use crate::supabase::replay_files::series;

const ONLY_THERE: &str =
    "only files for another kind of database than the one of its client make this table";

pub(super) fn leave_open(files: &[(String, String)], found: &mut RepoDatabase) {
    if found.schemas.len() < 2 {
        return;
    }
    let kinds_of = |folder: &str| {
        let own = files
            .iter()
            .filter(|(path, _)| path.ends_with(".sql") && series(path).as_deref() == Some(folder));
        let all: BTreeSet<Dialect> = own.flat_map(|(_, text)| shown(text)).collect();
        all
    };
    let mut here: BTreeSet<Name> = BTreeSet::new();
    let mut there: BTreeSet<Name> = BTreeSet::new();
    for schema in &found.schemas {
        let kinds = kinds_of(&schema.database);
        let is_other = !kinds.is_empty() && !kinds.contains(&Dialect::Postgres);
        let names = schema.tables.iter().map(|table| table.name.clone());
        match is_other {
            true => there.extend(names),
            false => here.extend(names),
        }
    }
    // With no other files these are the ones of the app.
    if here.is_empty() {
        return;
    }
    for query in found.queries.iter_mut().filter(|query| query.sql.is_none()) {
        if let Asks::Table { table, .. } = &mut query.asks {
            let is_there =
                matches!(table, Shown::Shown(name) if there.contains(name) && !here.contains(name));
            if is_there {
                *table = Shown::NotShown {
                    not_shown: ONLY_THERE.to_string(),
                };
                query.one_of.clear();
            }
        }
    }
}
