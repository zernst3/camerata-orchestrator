//! Files that say what the database holds and that the inspection leaves out: for their size, over
//! its number of files, or in two-byte letters. A migration that sums up all earlier ones is often
//! longer than a file that a reader gets. No model gets such a file here: code reads it on this
//! machine, and without it nobody knows what the database holds.

use std::path::Path;

use camerata_checks::app_database::{
    asks_for_nothing, describes_a_database, makes_a_table, text_of,
};

use crate::onboard::files::is_regular_file_inside;

/// The most that is read of one file, and of all of them.
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_ALL_BYTES: u64 = 32 * 1024 * 1024;

/// Files with code that are looked at for a table that they make themselves.
const MOST_LOOKED_AT: usize = 20_000;

/// Such files among `paths`, for as many as the limits allow. The others stay left out.
pub(crate) fn read(root: &Path, paths: &[&Vec<String>]) -> Vec<(String, String)> {
    let mut left = MAX_ALL_BYTES;
    let mut looked_at = 0;
    let mut found = Vec::new();
    for path in paths.iter().copied().flatten() {
        let full = root.join(path);
        let is_wanted = describes_a_database(path);
        looked_at += usize::from(!is_wanted);
        if (!is_wanted && looked_at > MOST_LOOKED_AT) || !is_regular_file_inside(root, &full) {
            continue;
        }
        let size = std::fs::metadata(&full).map_or(u64::MAX, |m| m.len());
        if size > MAX_BYTES.min(left) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&full) else {
            continue;
        };
        let makes_one = || makes_a_table(path, &String::from_utf8_lossy(&bytes));
        if !is_wanted && asks_for_nothing(path, &bytes) && !makes_one() {
            // It counts as read: there is nothing in it for this check.
            found.push((path.clone(), String::new()));
            continue;
        }
        if let Some(text) = text_of(bytes) {
            if !is_wanted && !makes_a_table(path, &text) {
                continue;
            }
            left -= size;
            found.push((path.clone(), text));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_migration_is_read_and_a_file_over_the_limit_or_of_another_kind_is_not() {
        let root = tempfile::tempdir().unwrap();
        let write = |name: &str, size: u64| {
            let text = " ".repeat(usize::try_from(size).unwrap());
            std::fs::write(root.path().join(name), text).unwrap();
            name.to_string()
        };
        let large = vec![
            write("a.sql", 2 * 1024 * 1024),
            write("b.sql", MAX_BYTES + 1),
            write("c.ts", 10),
        ];
        let long_lines = vec![write("d.sql", 10), "gone.sql".to_string()];
        let found = read(root.path(), &[&large, &long_lines]);
        let names: Vec<&str> = found.iter().map(|(path, _)| path.as_str()).collect();
        // `c.ts` asks for nothing, so it counts as read.
        assert_eq!(names, ["a.sql", "c.ts", "d.sql"]);
    }

    #[test]
    fn a_schema_over_the_number_of_files_or_in_two_byte_letters_is_read() {
        let root = tempfile::tempdir().unwrap();
        let wide: Vec<u8> = "\u{feff}type A"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        std::fs::write(root.path().join("types_db.ts"), wide).unwrap();
        std::fs::write(root.path().join("schema.ts"), "a").unwrap();
        std::fs::write(root.path().join("page.ts"), "a").unwrap();
        std::fs::write(root.path().join("setup.ts"), "`create table a (id int)`").unwrap();
        let beyond = ["schema.ts", "page.ts", "setup.ts"]
            .map(str::to_string)
            .to_vec();
        let not_text = vec!["types_db.ts".to_string()];
        let found = read(root.path(), &[&beyond, &not_text]);
        let expected = [
            ("schema.ts", "a"),
            ("page.ts", ""),
            ("setup.ts", "`create table a (id int)`"),
            ("types_db.ts", "type A"),
        ];
        assert_eq!(found, expected.map(|(p, t)| (p.to_string(), t.to_string())));
    }
}
