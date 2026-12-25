//! Files that the inspection did not read. A migration among them may make any name, and the types
//! of the live database may have any.

use std::collections::BTreeSet;

use camerata_api_types::app_database::{Hides, NotRead, Place, RepoDatabase, Schema};

use crate::model_calls::skipped;
use crate::supabase::replay_files::{describes_the_database, is_seed};

/// Files that make up both sides and were not read, for the same reason.
pub fn left_out(paths: &[String], why: &str) -> RepoDatabase {
    let mut found = RepoDatabase::default();
    for path in paths.iter().filter(|path| !skipped(path)) {
        let not_read = |hides| NotRead {
            place: Place {
                path: path.clone(),
                line: 1,
                end_line: 1,
            },
            reason: format!("the file was not read: {why}"),
            hides,
        };
        if may_make_names(path) {
            found.schemas.push(hiding(not_read(Hides::Everything)));
        } else if is_script(path) {
            found.queries_not_read.push(not_read(Hides::Nothing));
        }
    }
    found
}

/// The same without the queries in files that a tool wrote. Nobody corrects such a file by hand, so a
/// wrong name there is no problem of the app. Each place is said, as with a file that says itself
/// that it is generated.
pub fn without_queries_of<'p>(
    mut found: RepoDatabase,
    generated: impl IntoIterator<Item = &'p str>,
) -> RepoDatabase {
    let generated: BTreeSet<&str> = generated.into_iter().collect();
    let is_theirs = |place: &Place| generated.contains(place.path.as_str());
    let queries = std::mem::take(&mut found.queries);
    let (theirs, own): (Vec<_>, Vec<_>) = queries.into_iter().partition(|q| is_theirs(&q.place));
    found.queries = own;
    let places: BTreeSet<Place> = theirs.into_iter().map(|q| q.place).collect();
    found
        .queries_not_read
        .extend(places.into_iter().map(|place| NotRead {
            place,
            reason: "a tool wrote this file, so its queries are not compared".to_string(),
            hides: Hides::Nothing,
        }));
    found
}

/// A repository of which nothing could be read.
pub fn not_read_at_all(why: &str) -> RepoDatabase {
    let not_read = NotRead {
        place: Place {
            path: ".".to_string(),
            line: 1,
            end_line: 1,
        },
        reason: why.to_string(),
        hides: Hides::Everything,
    };
    RepoDatabase {
        schemas: vec![hiding(not_read.clone())],
        queries_not_read: vec![not_read],
        ..RepoDatabase::default()
    }
}

fn hiding(not_read: NotRead) -> Schema {
    Schema {
        database: not_read.place.path.clone(),
        not_read: vec![not_read],
        ..Schema::default()
    }
}

fn may_make_names(path: &str) -> bool {
    let lower = path.to_lowercase();
    let file = lower.rsplit('/').next().unwrap_or(&lower);
    // `src/types/supabase.ts`, `database.types.ts`: what a tool writes from the live database.
    let is_types = is_script(&lower)
        && (lower.contains("types") || file.contains("schema"))
        && ["database", "supabase", "schema", "db"]
            .iter()
            .any(|w| lower.contains(w));
    // A link to a folder has no ending.
    let is_folder = matches!(
        file,
        "supabase" | "migrations" | "schemas" | "drizzle" | "prisma"
    );
    let is_sql = file.ends_with(".sql") && (describes_the_database(&lower) || is_seed(&lower));
    is_sql || is_types || is_folder || file.ends_with(".prisma")
}

fn is_script(path: &str) -> bool {
    [".ts", ".tsx", ".js", ".jsx", ".mts", ".mjs", ".cts", ".cjs"]
        .iter()
        .any(|end| path.ends_with(end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_migration_or_the_types_may_have_any_name_and_a_script_only_queries() {
        let paths = [
            "supabase/migrations/0001_a.sql",
            "src/lib/database.types.ts",
            "prisma/schema.prisma",
            "supabase/migrations",
            "src/big-page.tsx",
            "supabase/migrations/0001_a.down.sql",
            "logo.png",
        ]
        .map(str::to_string);
        let found = left_out(&paths, "too large");
        let hiding: Vec<&str> = found.schemas.iter().map(|s| s.database.as_str()).collect();
        assert_eq!(hiding, paths[..4]);
        assert!(found
            .schemas
            .iter()
            .all(|s| s.not_read[0].hides == Hides::Everything));
        assert_eq!(found.queries_not_read.len(), 1);
        assert_eq!(found.queries_not_read[0].place.path, "src/big-page.tsx");
        assert_eq!(
            found.queries_not_read[0].reason,
            "the file was not read: too large"
        );
    }
}
