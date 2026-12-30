//! Files that the inspection did not read. A migration among them may make any name, and the types
//! of the live database may have any.

use std::collections::BTreeSet;

use camerata_api_types::app_database::{Hides, NotRead, Place, RepoDatabase, Schema};

use super::supabase_js::asks_in_a_bundle;
use crate::model_calls::skipped;
use crate::supabase::replay_files::{describes_the_database, is_seed};

/// How many files with code are named one by one when they were not read for the same reason.
const MOST_NAMED: usize = 3;

/// Files that make up both sides and were not read, for the same reason. Many files with code are one
/// cause, and the coverage line says it with their number.
pub fn left_out(paths: &[String], why: &str) -> RepoDatabase {
    let mut found = RepoDatabase::default();
    let is_code = |path: &&String| !skipped(path) && !may_make_names(path) && is_script(path);
    let are_many = paths.iter().filter(is_code).count() > MOST_NAMED;
    for path in paths.iter().filter(|path| !skipped(path)) {
        let not_read = |hides| NotRead {
            more: 0,
            place: Place {
                path: path.clone(),
                line: 1,
                end_line: 1,
            },
            reason: format!("the file was not read: {why}"),
            hides,
        };
        if may_make_names(path) {
            let what = format!("models and names in schema files that were not read ({why})");
            found.leave_out(&what, &not_read(Hides::Nothing).place);
            found.schemas.push(hiding(not_read(Hides::Everything)));
        } else if is_script(path) && are_many {
            let what = format!("queries in files that were not read ({why})");
            found.leave_out(&what, &not_read(Hides::Nothing).place);
        } else if is_script(path) {
            found.queries_not_read.push(not_read(Hides::Nothing));
        }
    }
    found
}

/// Whether the file may say what the database holds. The limits of the inspection are for files that
/// a model gets. This check reads such a file itself, because without it nobody knows what the
/// database holds.
pub fn describes_a_database(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let is_config = file.starts_with("drizzle") && file.contains(".config.");
    let has_an_ending = file.contains('.');
    !skipped(path)
        && has_an_ending
        && (path.ends_with(".sql") || may_make_names(path) || (is_config && is_script(path)))
}

/// Whether code makes a table itself (`` sql`create table if not exists cache (...)` ``), or a part
/// of a schema: a kind of column that several tables have. A query on such a table is no mistake,
/// also when the inspection did not read the file.
pub fn makes_a_table(path: &str, text: &str) -> bool {
    let is_it = |line: &str| {
        line.to_ascii_lowercase().contains("create table")
            || (line.contains("drizzle-orm/") && line.contains("-core"))
    };
    is_script(path) && !skipped(path) && text.lines().any(is_it)
}

/// Whether a file with code that no reader gets, a bundle on one line or one with letters that no
/// editor writes, holds no sign of a query at all. Then nothing was missed in it.
pub fn asks_for_nothing(path: &str, bytes: &[u8]) -> bool {
    // Prose has the word `update` too, so a statement needs both of its words near each other.
    const PAIRS: &[(&str, &str)] = &[
        ("select ", " from "),
        ("update ", " set "),
        ("select\\n", "from"),
    ];
    const SIGNS: &[&str] = &[
        "insert into ",
        "delete from ",
        "supabase",
        "prisma",
        "drizzle",
        "knex",
        "kysely",
        "typeorm",
        "sequelize",
    ];
    let text = String::from_utf8_lossy(bytes);
    let lower = text.to_lowercase();
    let is_near = |(one, other): &(&str, &str)| {
        let mut starts = lower.match_indices(one);
        starts.any(|(at, _)| {
            let next: String = lower[at + one.len()..].chars().take(300).collect();
            format!(" {next}").contains(other)
        })
    };
    is_script(path)
        && !PAIRS.iter().any(is_near)
        && !asks_in_a_bundle(&text)
        && !SIGNS.iter().any(|sign| lower.contains(sign))
}

/// The text of a file, also in the two-byte letters that a shell on Windows writes when it puts the
/// answer of a tool into a file. `None` when it is no text.
pub fn text_of(bytes: Vec<u8>) -> Option<String> {
    let wide = |read: fn([u8; 2]) -> u16| {
        let pairs = bytes[2..].chunks_exact(2);
        let is_even = pairs.remainder().is_empty();
        let units: Vec<u16> = pairs.map(|pair| read([pair[0], pair[1]])).collect();
        String::from_utf16(&units).ok().filter(|_| is_even)
    };
    let text = match bytes.get(..2) {
        Some([0xff, 0xfe]) => wide(u16::from_le_bytes),
        Some([0xfe, 0xff]) => wide(u16::from_be_bytes),
        _ => String::from_utf8(bytes).ok(),
    };
    text.filter(|text| !text.contains('\0'))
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
            more: 0,
            place,
            reason: "a tool wrote this file, so its queries are not compared".to_string(),
            hides: Hides::Nothing,
        }));
    found
}

/// A repository of which nothing could be read.
pub fn not_read_at_all(why: &str) -> RepoDatabase {
    let not_read = NotRead {
        more: 0,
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
    use camerata_api_types::app_database::NotCovered;

    use super::*;

    #[test]
    fn a_text_in_two_byte_letters_is_read() {
        let wide = |order: fn(u16) -> [u8; 2], text: &str| -> Vec<u8> {
            let start = std::iter::once(0xfeff);
            start.chain(text.encode_utf16()).flat_map(order).collect()
        };
        let text = Some("table: \u{e4}".to_string());
        assert_eq!(text_of(wide(u16::to_le_bytes, "table: \u{e4}")), text);
        assert_eq!(text_of(wide(u16::to_be_bytes, "table: \u{e4}")), text);
        assert_eq!(text_of("table: \u{e4}".into()), text);
        assert_eq!(text_of(vec![0xff, 0xfe, b'a']), None);
        assert_eq!(text_of(vec![b'a', 0, b'b']), None);
        assert_eq!(text_of(vec![0xc3, 0x28]), None);
    }

    #[test]
    fn a_bundle_without_a_sign_of_a_query_asks_for_nothing() {
        let nothing = |text: &str| asks_for_nothing("site/a.js", text.as_bytes());
        assert!(nothing(
            "const icon = 'M0 0'; Array.from(list); text.replace(/[\0]/g, '')"
        ));
        assert!(nothing(
            "for(let e of List.from(this.a)){String.fromCharCode(e)}let t=x.from(this.b)"
        ));
        assert!(!nothing("db.from('orders').select('id')"));
        assert!(!nothing("e.from(t).select()"));
        assert!(!nothing("run('SELECT id FROM orders')"));
        assert!(!asks_for_nothing("a.sql", b"a"), "it is no code");
    }

    #[test]
    fn code_that_makes_a_table() {
        let text = "sql`\nCREATE TABLE IF NOT EXISTS cache (id int)`";
        assert!(makes_a_table("src/a.ts", text));
        let part = "import { customType } from 'drizzle-orm/pg-core'";
        assert!(makes_a_table("src/a.ts", part));
        assert!(!makes_a_table("src/a.md", text) && !makes_a_table("src/a.ts", "create()"));
    }

    #[test]
    fn a_file_that_says_what_the_database_holds() {
        for path in [
            "supabase/migrations/0001_a.sql",
            "types_db.ts",
            "packages/db/schema.ts",
            "packages/db/drizzle.config.ts",
            "prisma/schema.prisma",
        ] {
            assert!(describes_a_database(path), "{path}");
        }
        for path in ["src/page.tsx", "supabase", "node_modules/a/schema.prisma"] {
            assert!(!describes_a_database(path), "{path}");
        }
    }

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

    #[test]
    fn many_files_with_code_are_one_cause_in_the_coverage_line() {
        let mut paths: Vec<String> = (1..=40).map(|n| format!("src/a{n}.ts")).collect();
        paths.push("supabase/migrations/0001_a.sql".to_string());
        let found = left_out(&paths, "over the limit");
        assert!(found.queries_not_read.is_empty());
        assert_eq!(found.schemas.len(), 1);
        let is_code = |one: &&_| {
            let NotCovered { what, .. } = one;
            what.starts_with("queries")
        };
        let one: Vec<_> = found.not_covered.iter().filter(is_code).collect();
        assert_eq!(one.len(), 1);
        let schema = "models and names in schema files that were not read (over the limit)";
        assert!(found.not_covered.iter().any(|one| one.what == schema));
        assert_eq!(one[0].places, 40);
        assert_eq!(one[0].first.path, "src/a1.ts");
        assert_eq!(
            one[0].what,
            "queries in files that were not read (over the limit)"
        );
    }
}
