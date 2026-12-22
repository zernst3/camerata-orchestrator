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
}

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
            let Some(system) = system else { continue };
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
        Database {
            folder: folder.to_string(),
            service: self.services.of(path),
            system,
        }
    }
}

fn is_of_supabase(path: &str) -> bool {
    let in_folder = path.starts_with("supabase/") || path.contains("/supabase/");
    in_folder && path.ends_with(".sql")
}
