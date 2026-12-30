//! Another client is one more reader, and the comparison doesn't change for it.

use super::*;

/// A made-up client. It reads lines such as `ask orders: id, note`.
struct Lines;

impl Reader for Lines {
    fn read(&self, files: &[(String, String)]) -> RepoDatabase {
        let mut found = RepoDatabase::default();
        for (path, text) in files.iter().filter(|(path, _)| path.ends_with(".ask")) {
            for (i, line) in text.lines().enumerate() {
                let (table, columns) = line[4..].split_once(": ").expect("a table and its columns");
                found.queries.push(Query {
                    sql: None,
                    conflict: Vec::new(),
                    sometimes: Vec::new(),
                    in_some: Vec::new(),
                    total: None,
                    perhaps: None,
                    instead_of: Vec::new(),
                    database: None,
                    place: Place {
                        path: path.clone(),
                        line: i + 1,
                        end_line: i + 1,
                    },
                    does: vec![Does::Read],
                    one_of: Vec::new(),
                    all_columns: false,
                    open: Vec::new(),
                    asks: Asks::Table {
                        table: Shown::Shown(Name::public(table)),
                        reads: Fields {
                            names: columns.split(", ").map(str::to_string).collect(),
                            all: true,
                        },
                        writes: Fields {
                            names: Vec::new(),
                            all: true,
                        },
                        adds_rows: false,
                        rows_may_hold_more: false,
                        related: Vec::new(),
                    },
                });
            }
        }
        found
    }
}

#[test]
fn a_second_reader_goes_through_the_same_comparison() {
    let files = [
        ("shop.sql", "create table orders (id int, note text);"),
        ("page.ask", "ask orders: id, note\nask orders: id, due_on"),
    ]
    .map(|(path, text)| (path.to_string(), text.to_string()));
    let mut all = readers();
    all.push(Box::new(Lines));
    let found = compare(&BTreeMap::from([("shop".to_string(), read(&files, &all))]));
    assert_eq!(differences(&found), ["column orders.due_on (never made)"]);
    assert_eq!((found.queries, found.compared), (2, 2));
    assert_eq!(found.differences[0].place.line, 2);
}

/// The comparison and the form name no client, no tool and no file format.
#[test]
fn the_comparison_knows_no_client() {
    let api = concat!(env!("CARGO_MANIFEST_DIR"), "/../api-types/src/app_database");
    let own = concat!(env!("CARGO_MANIFEST_DIR"), "/src/app_database");
    for path in [
        format!("{own}/compare.rs"),
        format!("{own}/compare/look.rs"),
        format!("{own}/compare/look/holders.rs"),
        format!("{api}.rs"),
        format!("{api}/comparison.rs"),
    ] {
        let text = std::fs::read_to_string(&path)
            .expect("the file is there")
            .to_lowercase();
        for word in ["supabase", "postgrest", "drizzle", "prisma", "rpc"] {
            assert!(!text.contains(word), "{path} says {word}");
        }
    }
}
