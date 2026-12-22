//! Which `.sql` files describe the database, and in which order they ran.
//!
//! A rollback, a test, a seed and a script for the local database are SQL too, but production never
//! runs them, so nothing in them counts for or against a table or a function.

use std::cmp::Ordering;

/// Folders whose files never run as a migration.
const SIDE_FOLDERS: &[&str] = &[
    "rollback",
    "rollbacks",
    "down",
    "undo",
    "revert",
    "test",
    "tests",
    "__tests__",
    "spec",
    "fixtures",
    "seed",
    "seeds",
    "local",
    "dev",
];

/// Words in a file name that say the same, outside a folder of migrations.
const SIDE_WORDS: &[&str] = &[
    "rollback", "down", "undo", "revert", "test", "tests", "seed", "seeds", "local", "dev",
];

/// Whether what `path` holds describes the database. A file directly in a folder of migrations runs
/// whatever its name says, so only the ending that marks an undo file takes it out.
pub(super) fn describes_the_database(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let mut folders: Vec<&str> = lower.split('/').collect();
    let file = folders.pop().unwrap_or_default();
    if is_undo_file(file) {
        return false;
    }
    if folders
        .last()
        .is_some_and(|f| matches!(*f, "migrations" | "migration"))
    {
        return true;
    }
    let stem = file.strip_suffix(".sql").unwrap_or(file);
    !folders.iter().any(|f| SIDE_FOLDERS.contains(f))
        && !stem
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| SIDE_WORDS.contains(&word))
}

fn is_undo_file(file: &str) -> bool {
    file == "down.sql"
        || [".down.sql", ".rollback.sql", ".undo.sql"]
            .iter()
            .any(|end| file.ends_with(end))
}

/// The line from which a file only undoes a migration: line 1 of an undo file, the marker line of a
/// file that holds both directions, `None` when it undoes nothing. The marker counts only under the
/// marker of the first half: alone it is a plain comment, and everything below it runs.
pub(super) fn undo_starts_at(path: &str, content: &str) -> Option<usize> {
    let file = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    if is_undo_file(&file) {
        return Some(1);
    }
    let mut opened = false;
    for (index, line) in content.lines().enumerate() {
        let line = line.trim().to_ascii_lowercase();
        let marks = |words: [&str; 3]| words.iter().any(|w| line.starts_with(w));
        if marks(["-- migrate:up", "-- +goose up", "-- +migrate up"]) {
            opened = true;
        } else if opened && marks(["-- migrate:down", "-- +goose down", "-- +migrate down"]) {
            return Some(index + 1);
        }
    }
    None
}

/// The order in which two files ran: by path, where a number counts by its value, so that
/// `10_x.sql` comes after `2_x.sql`. The Supabase command line compares the names as text.
pub(super) fn run_order(a: &str, b: &str) -> Ordering {
    if a.contains("supabase/migrations/") && b.contains("supabase/migrations/") {
        return a.cmp(b);
    }
    let (mut left, mut right) = (a.as_bytes(), b.as_bytes());
    while let (Some(&x), Some(&y)) = (left.first(), right.first()) {
        let digits = |t: &[u8]| t.iter().take_while(|c| c.is_ascii_digit()).count();
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let (m, n) = (digits(left), digits(right));
            let value = |t: &[u8]| {
                let zeros = t.iter().take_while(|c| **c == b'0').count();
                (t.len() - zeros, t[zeros..].to_vec())
            };
            let order = value(&left[..m]).cmp(&value(&right[..n]));
            if order != Ordering::Equal {
                return order;
            }
            (left, right) = (&left[m..], &right[n..]);
        } else if x != y {
            return x.cmp(&y);
        } else {
            (left, right) = (&left[1..], &right[1..]);
        }
    }
    left.len().cmp(&right.len()).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_compared_by_value_and_text_by_letter() {
        let sorted = |mut names: Vec<&'static str>| {
            names.sort_by(|a, b| run_order(a, b));
            names
        };
        assert_eq!(
            sorted(vec!["db/10_c.sql", "db/2_b.sql", "db/001_a.sql"]),
            ["db/001_a.sql", "db/2_b.sql", "db/10_c.sql"]
        );
        assert_eq!(
            sorted(vec![
                "supabase/migrations/2_b.sql",
                "supabase/migrations/10_c.sql"
            ]),
            [
                "supabase/migrations/10_c.sql",
                "supabase/migrations/2_b.sql"
            ]
        );
        assert_eq!(run_order("a/1.sql", "a/1.sql"), Ordering::Equal);
        assert_ne!(run_order("a/01.sql", "a/1.sql"), Ordering::Equal);
    }

    #[test]
    fn a_folder_of_migrations_runs_whatever_the_name_of_the_file_says() {
        for path in [
            "supabase/migrations/1_seed_tests.sql",
            "db/migration/V2__rollback_local.sql",
            "db/schema.sql",
            "db/latest.sql",
            "supabase/schemas/devices.sql",
        ] {
            assert!(describes_the_database(path), "{path}");
        }
        for path in [
            "supabase/migrations/1_x.down.sql",
            "supabase/migrations/down/1_x.sql",
            "supabase/tests/a.sql",
            "db/seed.sql",
        ] {
            assert!(!describes_the_database(path), "{path}");
        }
    }
}
