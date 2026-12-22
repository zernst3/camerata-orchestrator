//! Which database the tables of a folder live in. Migrations, a Prisma schema and the Supabase
//! folder of one package describe one database, so a table that two of them name is one table. The
//! `orders` of two packages are two.

use std::collections::BTreeMap;

use camerata_api_types::system_map::ServiceId;

use super::prisma;
use super::services::Services;
use super::sql::SUPABASE;
use crate::model_calls::skipped;

/// One database, by the folder of the package that makes its tables.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Database {
    pub folder: String,
    /// The service whose code makes the tables.
    pub service: Option<ServiceId>,
    /// `None` when the code does not show it.
    pub system: Option<&'static str>,
    /// The system when it is not the main one of the folder, for the ids of its tables.
    pub apart: Option<&'static str>,
}

/// Systems that stand beside a main database and are never one with it. Their tables are always
/// told apart, so a first migration beside them changes nothing.
const OF_THEIR_OWN: &[&str] = &["ClickHouse", "MongoDB"];

pub(super) struct Databases<'a> {
    services: &'a Services,
    /// The system of the main database of each folder.
    main: BTreeMap<String, &'static str>,
}

impl<'a> Databases<'a> {
    pub(super) fn read(files: &[(String, String)], services: &'a Services) -> Self {
        let mut main: BTreeMap<String, &'static str> = BTreeMap::new();
        for (path, text) in files.iter().filter(|(path, _)| !skipped(path)) {
            let system = if is_of_supabase(path) {
                Some(SUPABASE)
            } else if path.ends_with(".prisma") {
                prisma::provider(text)
            } else {
                None
            };
            let Some(system) = system.filter(|s| !OF_THEIR_OWN.contains(s)) else {
                continue;
            };
            let kept = main.entry(services.folder_of(path).to_string());
            // Supabase is the Postgres that a Prisma schema beside it speaks of. Of two others the
            // first by name counts, whatever the order of the files.
            kept.and_modify(|kept| {
                if *kept != SUPABASE && (system == SUPABASE || system < *kept) {
                    *kept = system;
                }
            })
            .or_insert(system);
        }
        Databases { services, main }
    }

    /// The database of a file. `own` is the system the file itself names.
    pub(super) fn of(&self, path: &str, own: Option<&'static str>) -> Database {
        let folder = self.services.folder_of(path);
        let main = self.main.get(folder).copied();
        let system = match (own, main) {
            (Some("Postgres"), Some(SUPABASE)) | (None, _) => main,
            (own, _) => own,
        };
        // A folder with one main database keeps its ids when a file names that database for the
        // first time. Only a second one of the same family is told apart by what stands beside it.
        let is_apart = |s: &&str| OF_THEIR_OWN.contains(s) || main.is_some_and(|m| m != *s);
        Database {
            folder: folder.to_string(),
            service: self.services.of(path),
            system,
            apart: system.filter(is_apart),
        }
    }
}

fn is_of_supabase(path: &str) -> bool {
    let in_folder = path.starts_with("supabase/") || path.contains("/supabase/");
    in_folder && path.ends_with(".sql")
}
