//! SQL files that the inspection leaves out for their size. A migration that sums up all earlier ones
//! is often longer than a file that a reader gets. No model gets it here: code reads it on this
//! machine, and without it nobody knows what the database holds.

use std::path::Path;

use crate::onboard::files::is_regular_file_inside;

/// The most that is read of one file, and of all of them.
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_ALL_BYTES: u64 = 32 * 1024 * 1024;

/// The SQL files among `paths`, for as many as the limits allow. The others stay left out.
pub(crate) fn read(root: &Path, paths: &[&Vec<String>]) -> Vec<(String, String)> {
    let mut left = MAX_ALL_BYTES;
    let mut found = Vec::new();
    for path in paths.iter().copied().flatten() {
        let full = root.join(path);
        if !path.ends_with(".sql") || !is_regular_file_inside(root, &full) {
            continue;
        }
        let size = std::fs::metadata(&full).map_or(u64::MAX, |m| m.len());
        if size > MAX_BYTES.min(left) {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&full) {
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
        assert_eq!(names, ["a.sql", "d.sql"]);
    }
}
