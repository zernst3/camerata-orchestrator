//! What the map answers for a path it was not built from, and for code that moved (EM ruling,
//! round 2 of #427).
//!
//! - A path that is not written from the top of the repository (absolute, climbing out with `..`,
//!   `./`-prefixed, a doubled or trailing `/`) is refused. Read as a file the diff does not name,
//!   it would map every line to itself, and every problem in it would read "still open at the
//!   same place, unchanged".
//! - A path written from the top that the diff does not name is an unchanged file: it stays as it
//!   is.
//! - A block of code moved within a file or to another file reads as deleted at its old place and
//!   added at its new one. The map follows lines, not content: matching a moved block by its
//!   content is #428's job, which must not read those deletions as fixes.

use super::tests::{deleted, kept, map, numstat, INSERT_ABOVE};
use super::*;

fn insert_above() -> DiffMap {
    map(
        INSERT_ABOVE,
        &[&["M", "src/acme.rs"]],
        &numstat(&["11 1 src/acme.rs"]),
    )
}

#[test]
fn a_path_outside_the_repository_root_is_refused_not_mapped_to_itself() {
    let m = insert_above();
    for bad in [
        "",
        "/",
        "/etc/passwd",
        "/srv/acme-app/src/acme.rs",
        "../acme-app/src/acme.rs",
        "..",
        "src/../../outside.rs",
        "src/..",
        "./src/acme.rs",
        ".",
        "src/./acme.rs",
        "src//acme.rs",
        "src/acme.rs/",
        "C:/acme-app/src/acme.rs",
        "c:\\acme-app\\src\\acme.rs",
        "\\\\server\\share\\acme.rs",
        "\\src\\acme.rs",
        "src\\..\\..\\outside.rs",
    ] {
        let refused = LineError::NotARepositoryPath {
            path: bad.to_string(),
        };
        assert_eq!(m.map_line(bad, 1), Err(refused.clone()), "{bad:?}");
        assert_eq!(m.path_fate(bad), Err(refused.clone()), "{bad:?}");
        assert_eq!(m.place_changed(bad, 1, 0), Err(refused.clone()), "{bad:?}");
        assert_eq!(m.is_added(bad), Err(refused.clone()), "{bad:?}");
        assert!(
            refused
                .to_string()
                .contains("from the top of the repository"),
            "{refused}"
        );
    }
    // The empty map refuses them too: "nothing changed" is no reason to map them to themselves.
    let empty = DiffMap::default();
    assert!(matches!(
        empty.map_line("/etc/passwd", 1),
        Err(LineError::NotARepositoryPath { .. })
    ));
    assert!(matches!(
        empty.place_changed("../acme-app/src/acme.rs", 1, 3),
        Err(LineError::NotARepositoryPath { .. })
    ));
}

#[test]
fn a_repository_path_the_diff_does_not_name_stays_as_it_is() {
    let m = insert_above();
    for unchanged in [
        "src/other.rs",
        "README.md",
        ".github/workflows/ci.yml",
        "src/.hidden/acme.rs",
        "src/acme..rs",
        "...",
        "src/caf\u{e9} \"quoted\".rs",
        "src/back\\slash.rs",
    ] {
        assert_eq!(
            m.map_line(unchanged, 7),
            kept(unchanged, 7),
            "{unchanged:?}"
        );
        assert_eq!(m.path_fate(unchanged), Ok(PathFate::Same), "{unchanged:?}");
        assert_eq!(
            m.place_changed(unchanged, 7, 100),
            Ok(false),
            "{unchanged:?}"
        );
        assert_eq!(m.is_added(unchanged), Ok(false), "{unchanged:?}");
    }
    // The path the diff names is still answered from the diff.
    assert_eq!(m.map_line("src/acme.rs", 40), kept("src/acme.rs", 50));
}

/// Old lines 2 and 3 of `src/acme.rs` moved below old line 8, unchanged.
const MOVED_WITHIN: &str = "\
diff --git a/src/acme.rs b/src/acme.rs
index 1111111..2222222 100644
--- a/src/acme.rs
+++ b/src/acme.rs
@@ -2,2 +1,0 @@
-acme 2
-acme 3
@@ -8,0 +7,2 @@
+acme 2
+acme 3
";

#[test]
fn a_block_moved_within_a_file_reads_as_deleted_and_added() {
    let m = map(
        MOVED_WITHIN,
        &[&["M", "src/acme.rs"]],
        &numstat(&["2 2 src/acme.rs"]),
    );
    // The moved lines are deleted at their old place, with nothing in their place.
    assert_eq!(m.map_line("src/acme.rs", 2), deleted("src/acme.rs", 1, 0));
    assert_eq!(m.map_line("src/acme.rs", 3), deleted("src/acme.rs", 1, 0));
    assert_eq!(m.place_changed("src/acme.rs", 2, 0), Ok(true));
    // The lines around them shift as usual.
    assert_eq!(m.map_line("src/acme.rs", 1), kept("src/acme.rs", 1));
    assert_eq!(m.map_line("src/acme.rs", 4), kept("src/acme.rs", 2));
    assert_eq!(m.map_line("src/acme.rs", 8), kept("src/acme.rs", 6));
    assert_eq!(m.map_line("src/acme.rs", 9), kept("src/acme.rs", 9));
    // Their new copy (new lines 7 and 8) is not where any old line went: it is added.
    for old_line in 1..=12 {
        if let Ok(LineFate::Kept { line, .. }) = m.map_line("src/acme.rs", old_line) {
            assert!(
                !(7..=8).contains(&line),
                "old line {old_line} was followed to the moved copy at {line}"
            );
        }
    }
}

/// Old lines 2 and 3 of `src/a.rs` moved, unchanged, to just below line 1 of `src/b.rs`.
const MOVED_BETWEEN: &str = "\
diff --git a/src/a.rs b/src/a.rs
index 1111111..2222222 100644
--- a/src/a.rs
+++ b/src/a.rs
@@ -2,2 +1,0 @@
-moved one
-moved two
diff --git a/src/b.rs b/src/b.rs
index 1111111..2222222 100644
--- a/src/b.rs
+++ b/src/b.rs
@@ -1,0 +2,2 @@
+moved one
+moved two
";

#[test]
fn a_block_moved_to_another_file_reads_as_deleted_and_added() {
    let m = map(
        MOVED_BETWEEN,
        &[&["M", "src/a.rs"], &["M", "src/b.rs"]],
        &numstat(&["0 2 src/a.rs", "2 0 src/b.rs"]),
    );
    // Deleted in the file they left, never followed into the file they went to.
    assert_eq!(m.map_line("src/a.rs", 2), deleted("src/a.rs", 1, 0));
    assert_eq!(m.map_line("src/a.rs", 3), deleted("src/a.rs", 1, 0));
    assert_eq!(m.path_fate("src/a.rs"), Ok(PathFate::Same));
    assert_eq!(m.map_line("src/a.rs", 4), kept("src/a.rs", 2));
    // In the file they went to they are new lines: the old lines around them shift past them.
    assert_eq!(m.map_line("src/b.rs", 1), kept("src/b.rs", 1));
    assert_eq!(m.map_line("src/b.rs", 2), kept("src/b.rs", 4));
    assert_eq!(m.place_changed("src/b.rs", 1, 0), Ok(true));
    assert_eq!(m.is_added("src/b.rs"), Ok(false));
}
