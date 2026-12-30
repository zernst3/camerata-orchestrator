//! A cast that only quiets the compiler, in front of a row: `insert(row as never)`.

use super::*;

const TABLE: &str = "create table modules (id uuid primary key, title text, rank int);";

fn said(code: &str) -> (Vec<String>, usize) {
    let found = compared_with(&[TABLE], code, &[]);
    (differences(&found), found.not_compared.len())
}

const QUIET: [&str; 4] = ["never", "any", "unknown", "unknown as never"];

#[test]
fn the_type_of_the_row_below_the_cast_counts() {
    for cast in QUIET {
        for write in [
            format!("insert(row as {cast})"),
            format!("update((row as {cast})).eq('id', 1)"),
            format!("update({{ ...row, rank: 1 }} as {cast}).eq('id', 1)"),
        ] {
            let of = |field: &str| {
                format!(
                    "interface Module {{ id: string; {field}: string }}
                     const save = (row: Module) => supabase.from('modules').{write};"
                )
            };
            assert_eq!(said(&of("title")), (vec![], 0), "{write}");
            let gone = vec!["column modules.name (never made)".to_string()];
            assert_eq!(said(&of("name")), (gone, 0), "{write}");
        }
    }
}

#[test]
fn a_row_that_shows_nothing_below_the_cast_stays_open() {
    for row in ["any", "Record<string, unknown>", "Unknown"] {
        for cast in QUIET {
            let code = format!(
                "const save = (row: {row}) => supabase.from('modules').insert(row as {cast});"
            );
            assert_eq!(said(&code), (vec![], 1), "{code}");
        }
    }
}

/// A cast to a type of the app says what the row holds, as before.
#[test]
fn a_cast_to_a_type_with_names_counts_itself() {
    let code = "const save = (row: unknown) =>
        supabase.from('modules').insert(row as { id: string; name: string });";
    assert_eq!(said(code).0, ["column modules.name (never made)"]);
}
