//! Which database a file of SQL is written for.

use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::app_database) enum Dialect {
    Postgres,
    MySql,
    Sqlite,
}

/// What only one of the three reads, in lower case. Each stands between signs that are no letters.
const SIGNS: &[(Dialect, &[&str])] = &[
    (
        Dialect::Postgres,
        &[
            "bigserial",
            "bytea",
            "create extension",
            "create policy",
            "create type",
            "enable row level security",
            "gen_random_uuid",
            "jsonb",
            "language plpgsql",
            "serial",
            "timestamptz",
            "tsvector",
            "uuid_generate_v4",
            "with time zone",
            "without time zone",
        ],
    ),
    (
        Dialect::MySql,
        &[
            "auto_increment",
            "engine=innodb",
            "engine = innodb",
            "longtext",
            "mediumtext",
            "tinyint(1)",
            "unsigned",
            "utf8mb4",
        ],
    ),
    (
        Dialect::Sqlite,
        &[
            "autoincrement",
            "datetime('now')",
            "pragma",
            "strftime",
            "unixepoch",
            "without rowid",
        ],
    ),
];

/// The databases whose signs the text shows.
pub(in crate::app_database) fn shown(text: &str) -> BTreeSet<Dialect> {
    let lower = without_comments(text).to_ascii_lowercase();
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let has = |sign: &&str| {
        lower.match_indices(*sign).any(|(at, _)| {
            let starts = !lower[..at].ends_with(is_part);
            let ends = !lower[at + sign.len()..].starts_with(is_part);
            starts && (ends || !sign.ends_with(is_part))
        })
    };
    let found = SIGNS.iter().filter(|(_, signs)| signs.iter().any(&has));
    found.map(|(dialect, _)| *dialect).collect()
}

pub(in crate::app_database) fn without_comments(text: &str) -> String {
    let lines = text.lines().map(|line| line.split("--").next());
    lines.flatten().collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_shows_its_database_by_what_no_other_one_reads() {
        for (text, expected) in [
            (
                "create table a (id bigserial, at timestamptz)",
                Some(Dialect::Postgres),
            ),
            (
                "create table a (id INTEGER PRIMARY KEY AUTOINCREMENT)",
                Some(Dialect::Sqlite),
            ),
            (
                "CREATE TABLE a (id int AUTO_INCREMENT) ENGINE=InnoDB",
                Some(Dialect::MySql),
            ),
            ("create table a (id int, serial_no text) -- jsonb", None),
        ] {
            let found: Vec<Dialect> = shown(text).into_iter().collect();
            assert_eq!(found, Vec::from_iter(expected), "{text}");
        }
    }
}
