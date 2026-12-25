//! Which `.sql` files describe the database, and in which order they ran.
//!
//! Three kinds of file are told apart, by the conventions of the tools and never by a word in a name:
//!
//! - A file of a series of migrations ([`series`]) runs against production.
//! - A side file ([`describes_the_database`] says no) undoes a migration or belongs to a test or to
//!   the local database. Production never runs it.
//! - Any other file may run or not. What it opens counts. What it takes away does not.

use std::cmp::Ordering;

use super::do_block::has_word;
use super::splitter::SqlStatement;
use super::sql_parse::match_kw_seq;

const SERIES: &[&str] = &["migrations", "migration", "drizzle"];

/// Whether what `path` holds may describe the database. Only the marks that a tool gives its undo,
/// test and seed files take one out.
pub(crate) fn describes_the_database(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let mut folders: Vec<&str> = lower.split('/').collect();
    let file = folders.pop().unwrap_or_default();
    let pair = |a: &str, b: &str| folders.windows(2).any(|two| two == [a, b]);
    let undoes = is_undo_file(file)
        || folders
            .iter()
            .any(|f| matches!(*f, "rollback" | "rollbacks"))
        || SERIES.iter().any(|series| pair(series, "down"));
    let tests =
        pair("supabase", "tests") || folders.contains(&"__tests__") || file.ends_with(".test.sql");
    !(undoes || tests || is_seed(path))
}

/// Whether `path` is a file with which the Supabase command line fills a new local database.
pub(crate) fn is_seed(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let mut folders: Vec<&str> = lower.split('/').collect();
    let file = folders.pop();
    folders.windows(2).any(|two| two == ["supabase", "seeds"])
        || (folders.last() == Some(&"supabase") && file == Some("seed.sql"))
}

/// The series of migrations that a file belongs to, as the folder that holds it. `None` for a file
/// that no tool is known to run.
pub(crate) fn series(path: &str) -> Option<String> {
    if !describes_the_database(path) {
        return None;
    }
    let folders: Vec<&str> = path.split('/').collect();
    let (file, folders) = folders.split_last()?;
    let lower = |i: usize| folders.get(i).map(|f| f.to_ascii_lowercase());
    let last = folders.len().checked_sub(1)?;
    let upto = |i: usize| Some(folders[..=i].iter().map(|f| format!("{f}/")).collect());
    let is_series = |i: usize| lower(i).is_some_and(|f| SERIES.contains(&f.as_str()));
    if last > 0
        && lower(last - 1).as_deref() == Some("supabase")
        && matches!(lower(last).as_deref(), Some("migrations" | "schemas"))
    {
        return upto(last - 1);
    }
    if is_series(last) {
        return upto(last);
    }
    // Prisma, Diesel and Hasura give each migration a folder of its own.
    let own_folder = matches!(*file, "migration.sql" | "up.sql");
    (last.saturating_sub(2)..last)
        .rev()
        .find(|&i| own_folder && is_series(i))
        .and_then(upto)
}

/// `files` parted into those that may have run against one database: each series with every file
/// that belongs to none.
pub(super) fn by_series<'a>(files: &[&'a (String, String)]) -> Vec<Vec<&'a (String, String)>> {
    let mut all: Vec<String> = files.iter().filter_map(|f| series(&f.0)).collect();
    all.sort();
    all.dedup();
    if all.len() < 2 {
        return vec![files.to_vec()];
    }
    all.iter()
        .map(|one| {
            let own = |f: &&&(String, String)| series(&f.0).is_none_or(|s| s == *one);
            files.iter().filter(own).copied().collect()
        })
        .collect()
}

/// For each statement of a file whether it stays: not one that a `ROLLBACK` may undo, and not one
/// that finds its unqualified names in another schema than `public`.
pub(crate) fn stays(statements: &[SqlStatement]) -> Vec<bool> {
    let upper = |s: &SqlStatement| -> Vec<char> { s.text.to_ascii_uppercase().chars().collect() };
    let begins = |s: &SqlStatement, word| match_kw_seq(&upper(s), 0, &[word]).is_some();
    let undoes = |s: &SqlStatement| begins(s, "ROLLBACK") || begins(s, "ABORT");
    // `ROLLBACK [WORK] TO [SAVEPOINT] a`. Which savepoint it means is not worked out: everything
    // from the first one on counts as undone.
    let goes_back = |s: &SqlStatement| undoes(s) && has_word(&s.text, "to");
    let after = |found: Option<usize>| found.map_or(0, |i| i + 1);
    let undone = after(statements.iter().rposition(|s| undoes(s) && !goes_back(s)));
    let back = after(statements.iter().rposition(goes_back));
    let point = statements.iter().position(|s| begins(s, "SAVEPOINT"));
    let open = point.unwrap_or(0)..back;
    let mut elsewhere = false;
    let mut found = Vec::with_capacity(statements.len());
    for (i, statement) in statements.iter().enumerate() {
        let lower = statement.text.to_ascii_lowercase();
        let sets = lower.starts_with("set ") || lower.starts_with("select ");
        if sets && lower.contains("search_path") {
            let value = lower.split("search_path").nth(1).unwrap_or_default();
            let mut names = value.split(|c: char| !(c.is_alphanumeric() || c == '_'));
            let first = names.find(|w| !matches!(*w, "" | "to" | "false" | "true"));
            elsewhere = !matches!(first, None | Some("public" | "default" | "pg_catalog"));
        }
        let named = lower.contains("public.") || lower.contains("\"public\"");
        found.push(i >= undone && !open.contains(&i) && (!elsewhere || named));
    }
    found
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
pub(crate) fn run_order(a: &str, b: &str) -> Ordering {
    if a.contains("supabase/migrations/") && b.contains("supabase/migrations/") {
        return a.cmp(b);
    }
    number_order(a, b)
}

/// The order by path in which a number counts by its value.
pub(crate) fn number_order(a: &str, b: &str) -> Ordering {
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
            "db/seed.sql",
            "db/tests/undo_payment.sql",
            "supabase/schemas/devices.sql",
        ] {
            assert!(describes_the_database(path), "{path}");
        }
        for path in [
            "supabase/migrations/1_x.down.sql",
            "supabase/migrations/down/1_x.sql",
            "supabase/rollbacks/1_x.sql",
            "supabase/tests/a.sql",
            "supabase/seed.sql",
        ] {
            assert!(!describes_the_database(path), "{path}");
        }
    }

    #[test]
    fn a_series_is_the_folder_that_a_tool_runs() {
        for (path, folder) in [
            ("supabase/migrations/1.sql", Some("supabase/")),
            (
                "apps/web/supabase/schemas/a.sql",
                Some("apps/web/supabase/"),
            ),
            ("db/migrations/1.sql", Some("db/migrations/")),
            (
                "prisma/migrations/1_a/migration.sql",
                Some("prisma/migrations/"),
            ),
            (
                "hasura/migrations/default/1_a/up.sql",
                Some("hasura/migrations/"),
            ),
            ("drizzle/0001_a.sql", Some("drizzle/")),
            ("supabase/migrations/archive/1.sql", None),
            ("supabase/migrations/1.down.sql", None),
            ("hasura/migrations/default/1_a/down.sql", None),
            ("supabase/teardown.sql", None),
            ("sql/001.sql", None),
            ("a.sql", None),
        ] {
            assert_eq!(series(path).as_deref(), folder, "{path}");
        }
    }

    #[test]
    fn what_is_rolled_back_or_written_for_another_schema_does_not_stay() {
        let of = |sql: &str| stays(&super::super::splitter::split_statements(sql));
        assert_eq!(of("begin; a; rollback; b;"), [false, false, false, true]);
        assert_eq!(of("a; rollback to x; b;"), [false, false, true]);
        assert_eq!(
            of("a; savepoint x; b; rollback to x; c;"),
            [true, false, false, false, true]
        );
        assert_eq!(
            of("set search_path to app, public; drop table t; drop table public.t; reset x; set search_path = public; a;"),
            [false, false, true, false, true, true]
        );
        assert_eq!(
            of("select set_config('search_path', '', false); a;"),
            [true, true]
        );
    }
}
