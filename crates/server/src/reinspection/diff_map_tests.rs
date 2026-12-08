//! The diff map on literal `git diff` text: every case of #427's acceptance criteria, the odd
//! names, binary and mode-only changes, CRLF content and malformed or truncated text (always an
//! error, never an empty map).

use super::*;

/// `git diff --name-status -z -M` text for `entries` (status, then one or two paths).
fn name_status(entries: &[&[&str]]) -> Vec<u8> {
    let mut out = Vec::new();
    for entry in entries {
        for part in *entry {
            out.extend_from_slice(part.as_bytes());
            out.push(0);
        }
    }
    out
}

/// `git diff --numstat -z -M` text for `lines`, each `ADDED REMOVED PATH` or `ADDED REMOVED OLD
/// => NEW` for a rename (`-` counts for a binary file).
fn numstat(lines: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for line in lines {
        let mut f = line.splitn(3, ' ');
        let (added, removed, path) = (f.next().unwrap(), f.next().unwrap(), f.next().unwrap());
        out.extend_from_slice(format!("{added}\t{removed}\t").as_bytes());
        match path.split_once(" => ") {
            Some((old, new)) => out.extend_from_slice(format!("\0{old}\0{new}\0").as_bytes()),
            None => out.extend_from_slice(format!("{path}\0").as_bytes()),
        }
    }
    out
}

fn map(patch: &str, names: &[&[&str]], counts: &[u8]) -> DiffMap {
    DiffMap::from_git_text(patch.as_bytes(), &name_status(names), counts).expect("the diff maps")
}

fn kept(path: &str, line: usize) -> Result<LineFate, LineError> {
    Ok(LineFate::Kept {
        path: path.to_string(),
        line,
    })
}

fn deleted(path: &str, start: usize, len: usize) -> Result<LineFate, LineError> {
    Ok(LineFate::Deleted {
        path: path.to_string(),
        replaced_by: LineSpan { start, len },
    })
}

/// Ten lines inserted above line 40 (after line 39), and one more edit far below.
const INSERT_ABOVE: &str = "\
diff --git a/src/acme.rs b/src/acme.rs
index 1111111..2222222 100644
--- a/src/acme.rs
+++ b/src/acme.rs
@@ -39,0 +40,10 @@ fn acme()
+a
+b
+c
+d
+e
+f
+g
+h
+i
+j
@@ -90 +100 @@
-old ninety
+new ninety
";

#[test]
fn ten_lines_inserted_above_line_40_move_it_to_line_50() {
    let m = map(
        INSERT_ABOVE,
        &[&["M", "src/acme.rs"]],
        &numstat(&["11 1 src/acme.rs"]),
    );
    assert_eq!(m.map_line("src/acme.rs", 40), kept("src/acme.rs", 50));
    assert_eq!(m.map_line("src/acme.rs", 39), kept("src/acme.rs", 39));
    assert_eq!(m.map_line("src/acme.rs", 1), kept("src/acme.rs", 1));
    assert_eq!(m.map_line("src/acme.rs", 89), kept("src/acme.rs", 99));
    assert_eq!(
        m.map_line("src/acme.rs", 90),
        deleted("src/acme.rs", 100, 1)
    );
    assert_eq!(m.map_line("src/acme.rs", 91), kept("src/acme.rs", 101));
    assert_eq!(m.path_fate("src/acme.rs"), PathFate::Same);
}

#[test]
fn a_line_replaced_by_three_is_deleted_and_names_the_three() {
    let patch = "\
diff --git a/src/acme.rs b/src/acme.rs
index 1111111..2222222 100644
--- a/src/acme.rs
+++ b/src/acme.rs
@@ -40 +40,3 @@
-let x = 1;
+let x = 1;
+let y = 2;
+let z = 3;
";
    let m = map(
        patch,
        &[&["M", "src/acme.rs"]],
        &numstat(&["3 1 src/acme.rs"]),
    );
    assert_eq!(m.map_line("src/acme.rs", 40), deleted("src/acme.rs", 40, 3));
    assert_eq!(m.map_line("src/acme.rs", 39), kept("src/acme.rs", 39));
    assert_eq!(m.map_line("src/acme.rs", 41), kept("src/acme.rs", 43));
}

#[test]
fn a_pure_deletion_names_an_empty_span_after_the_line_before_it() {
    let patch = "\
diff --git a/a.txt b/a.txt
index 1111111..2222222 100644
--- a/a.txt
+++ b/a.txt
@@ -40,2 +39,0 @@
-forty
-forty-one
@@ -1 +0,0 @@
-one
";
    // The second hunk is out of order: malformed.
    assert!(DiffMap::from_git_text(
        patch.as_bytes(),
        &name_status(&[&["M", "a.txt"]]),
        &numstat(&["0 3 a.txt"])
    )
    .is_err());
    let patch = "\
diff --git a/a.txt b/a.txt
index 1111111..2222222 100644
--- a/a.txt
+++ b/a.txt
@@ -40,2 +39,0 @@
-forty
-forty-one
";
    let m = map(patch, &[&["M", "a.txt"]], &numstat(&["0 2 a.txt"]));
    assert_eq!(m.map_line("a.txt", 40), deleted("a.txt", 39, 0));
    assert_eq!(m.map_line("a.txt", 41), deleted("a.txt", 39, 0));
    assert_eq!(m.map_line("a.txt", 42), kept("a.txt", 40));
}

#[test]
fn a_pure_rename_maps_every_line_to_the_same_number_in_the_new_path() {
    let patch = "\
diff --git a/src/old.rs b/src/new.rs
similarity index 100%
rename from src/old.rs
rename to src/new.rs
";
    let m = map(
        patch,
        &[&["R100", "src/old.rs", "src/new.rs"]],
        &numstat(&["0 0 src/old.rs => src/new.rs"]),
    );
    for line in [1, 2, 40, 10_000] {
        assert_eq!(m.map_line("src/old.rs", line), kept("src/new.rs", line));
    }
    assert_eq!(
        m.path_fate("src/old.rs"),
        PathFate::RenamedTo("src/new.rs".into())
    );
    assert!(!m.place_changed("src/old.rs", 40, 3));
}

#[test]
fn a_rename_with_edits_maps_lines_through_the_hunks_into_the_new_path() {
    let patch = "\
diff --git a/src/old name.rs b/src/new name.rs
similarity index 95%
rename from src/old name.rs
rename to src/new name.rs
index 1111111..2222222 100644
--- a/src/old name.rs\t
+++ b/src/new name.rs\t
@@ -5,0 +6,2 @@ fn acme()
+one
+two
@@ -20 +22 @@
-twenty
+TWENTY
";
    let m = map(
        patch,
        &[&["R095", "src/old name.rs", "src/new name.rs"]],
        &numstat(&["3 1 src/old name.rs => src/new name.rs"]),
    );
    assert_eq!(m.map_line("src/old name.rs", 5), kept("src/new name.rs", 5));
    assert_eq!(m.map_line("src/old name.rs", 6), kept("src/new name.rs", 8));
    assert_eq!(
        m.map_line("src/old name.rs", 20),
        deleted("src/new name.rs", 22, 1)
    );
    assert_eq!(
        m.map_line("src/old name.rs", 21),
        kept("src/new name.rs", 23)
    );
    assert_eq!(
        m.path_fate("src/old name.rs"),
        PathFate::RenamedTo("src/new name.rs".into())
    );
}

#[test]
fn a_removed_file_maps_every_line_to_file_removed() {
    let patch = "\
diff --git a/gone.txt b/gone.txt
deleted file mode 100644
index 1111111..0000000
--- a/gone.txt
+++ /dev/null
@@ -1,3 +0,0 @@
-1
-2
-3
";
    let m = map(patch, &[&["D", "gone.txt"]], &numstat(&["0 3 gone.txt"]));
    for line in [1, 3, 500] {
        assert_eq!(m.map_line("gone.txt", line), Ok(LineFate::FileRemoved));
    }
    assert_eq!(m.path_fate("gone.txt"), PathFate::Removed);
    assert!(m.place_changed("gone.txt", 2, 0));
}

#[test]
fn an_unchanged_file_maps_every_line_to_itself_without_being_listed() {
    let m = map(
        INSERT_ABOVE,
        &[&["M", "src/acme.rs"]],
        &numstat(&["11 1 src/acme.rs"]),
    );
    assert_eq!(m.map_line("src/other.rs", 40), kept("src/other.rs", 40));
    assert_eq!(m.path_fate("src/other.rs"), PathFate::Same);
    assert!(!m.place_changed("src/other.rs", 40, 100));
    let empty = DiffMap::from_git_text(b"", b"", b"").expect("no change is a valid diff");
    assert_eq!(empty.map_line("a.rs", 7), kept("a.rs", 7));
}

#[test]
fn an_added_file_is_listed_as_added() {
    let patch = "\
diff --git a/new file.txt b/new file.txt
new file mode 100644
index 0000000..3e75765
--- /dev/null
+++ b/new file.txt\t
@@ -0,0 +1 @@
+new
";
    let m = map(
        patch,
        &[&["A", "new file.txt"]],
        &numstat(&["1 0 new file.txt"]),
    );
    assert!(m.is_added("new file.txt"));
    assert!(!m.is_added("other.txt"));
}

#[test]
fn an_empty_file_added_or_removed_has_no_hunks() {
    let patch = "\
diff --git a/empty b/empty
new file mode 100644
index 0000000..e69de29
diff --git a/was empty b/was empty
deleted file mode 100644
index e69de29..0000000
";
    let m = map(
        patch,
        &[&["A", "empty"], &["D", "was empty"]],
        &numstat(&["0 0 empty", "0 0 was empty"]),
    );
    assert!(m.is_added("empty"));
    assert_eq!(m.path_fate("was empty"), PathFate::Removed);
}

#[test]
fn a_mode_only_change_keeps_every_line_and_touches_no_place() {
    let patch = "\
diff --git a/run.sh b/run.sh
old mode 100644
new mode 100755
";
    let m = map(patch, &[&["M", "run.sh"]], &numstat(&["0 0 run.sh"]));
    assert_eq!(m.map_line("run.sh", 3), kept("run.sh", 3));
    assert!(!m.place_changed("run.sh", 3, 5));
}

#[test]
fn a_binary_file_that_changed_cannot_be_followed_and_counts_as_changed() {
    let patch = "\
diff --git a/logo.png b/logo.png
index 88768ef..3e3315e 100644
Binary files a/logo.png and b/logo.png differ
diff --git a/a b.bin b/c d.bin
similarity index 60%
rename from a b.bin
rename to c d.bin
index 88768ef..3e3315e 100644
Binary files a/a b.bin and b/c d.bin differ
";
    let m = map(
        patch,
        &[&["M", "logo.png"], &["R060", "a b.bin", "c d.bin"]],
        &numstat(&["- - logo.png", "- - a b.bin => c d.bin"]),
    );
    assert_eq!(
        m.map_line("logo.png", 1),
        Err(LineError::BinaryChanged {
            path: "logo.png".into()
        })
    );
    assert!(m.place_changed("logo.png", 1, 0));
    assert_eq!(
        m.path_fate("a b.bin"),
        PathFate::RenamedTo("c d.bin".into())
    );
    assert!(m.place_changed("a b.bin", 1, 0));
}

#[test]
fn quoted_names_with_quotes_and_non_ascii_are_read() {
    let patch = "\
diff --git \"a/caf\\303\\251.txt\" \"b/caf\\303\\251.txt\"
index c600332..bd74d4f 100644
--- \"a/caf\\303\\251.txt\"
+++ \"b/caf\\303\\251.txt\"
@@ -1 +1 @@
-\u{e9}
+\u{e8}
diff --git \"a/quo\\\"te.txt\" \"b/quo\\\"te.txt\"
index 14bbc1c..c5542b1 100644
--- \"a/quo\\\"te.txt\"
+++ \"b/quo\\\"te.txt\"
@@ -1 +1,2 @@
-x\"q
+y\"q
+z
diff --git a/plain.txt \"b/tab\\there.txt\"
similarity index 100%
rename from plain.txt
rename to \"tab\\there.txt\"
";
    let m = map(
        patch,
        &[
            &["M", "caf\u{e9}.txt"],
            &["M", "quo\"te.txt"],
            &["R100", "plain.txt", "tab\there.txt"],
        ],
        &numstat(&[
            "1 1 caf\u{e9}.txt",
            "2 1 quo\"te.txt",
            "0 0 plain.txt => tab\there.txt",
        ]),
    );
    assert_eq!(
        m.map_line("caf\u{e9}.txt", 1),
        deleted("caf\u{e9}.txt", 1, 1)
    );
    assert_eq!(m.map_line("quo\"te.txt", 2), kept("quo\"te.txt", 3));
    assert_eq!(
        m.path_fate("plain.txt"),
        PathFate::RenamedTo("tab\there.txt".into())
    );
}

#[test]
fn a_name_that_is_not_utf8_is_read_as_the_rest_of_the_engine_reads_it() {
    // `\377` is not UTF-8; the engine's paths (and `parse_name_status_z`) read it lossily.
    let patch = b"diff --git \"a/x\\377.txt\" \"b/x\\377.txt\"\n\
index 1111111..2222222 100644\n\
--- \"a/x\\377.txt\"\n\
+++ \"b/x\\377.txt\"\n\
@@ -2,0 +3 @@\n\
+new\n";
    let names = b"M\0x\xff.txt\0";
    let m = DiffMap::from_git_text(patch, names, b"1\t0\tx\xff.txt\0").expect("the diff maps");
    let path = "x\u{fffd}.txt";
    assert_eq!(m.map_line(path, 3), kept(path, 4));
}

#[test]
fn crlf_content_and_no_newline_markers_are_content_not_structure() {
    let patch = "\
diff --git a/crlf.txt b/crlf.txt
index 365cc6b..269f32e 100644
--- a/crlf.txt
+++ b/crlf.txt
@@ -2 +2,2 @@ l1\r
-l2\r
+L2\r
+L2b\r
diff --git a/ne.txt b/ne.txt
index da58862..2cf65f9 100644
--- a/ne.txt
+++ b/ne.txt
@@ -1 +1 @@
-no eol
\\ No newline at end of file
+no eol2
\\ No newline at end of file
";
    let m = map(
        patch,
        &[&["M", "crlf.txt"], &["M", "ne.txt"]],
        &numstat(&["2 1 crlf.txt", "1 1 ne.txt"]),
    );
    assert_eq!(m.map_line("crlf.txt", 3), kept("crlf.txt", 4));
    assert_eq!(m.map_line("ne.txt", 1), deleted("ne.txt", 1, 1));
}

#[test]
fn a_whole_diff_with_crlf_line_ends_is_read() {
    let patch = INSERT_ABOVE.replace('\n', "\r\n");
    let m = DiffMap::from_git_text(
        patch.as_bytes(),
        &name_status(&[&["M", "src/acme.rs"]]),
        &numstat(&["11 1 src/acme.rs"]),
    )
    .expect("the diff maps");
    assert_eq!(m.map_line("src/acme.rs", 40), kept("src/acme.rs", 50));
}

#[test]
fn a_type_change_removes_the_old_file_and_adds_the_new_one() {
    let patch = "\
diff --git a/link b/link
deleted file mode 120000
index 8d14cbf..0000000
--- a/link
+++ /dev/null
@@ -1 +0,0 @@
-a.txt
\\ No newline at end of file
diff --git a/link b/link
new file mode 100644
index 0000000..f73f309
--- /dev/null
+++ b/link
@@ -0,0 +1 @@
+file
";
    let m = map(patch, &[&["T", "link"]], &numstat(&["1 1 link"]));
    assert_eq!(m.map_line("link", 1), Ok(LineFate::FileRemoved));
    assert!(m.is_added("link"));
}

#[test]
fn hunks_with_context_lines_are_split_into_runs() {
    // `diff.interHunkContext` can fuse two hunks with the context between them.
    let patch = "\
diff --git a/a.txt b/a.txt
index 1111111..2222222 100644
--- a/a.txt
+++ b/a.txt
@@ -10,4 +10,4 @@
-ten
+TEN
 eleven
 twelve
-thirteen
+THIRTEEN
";
    let m = map(patch, &[&["M", "a.txt"]], &numstat(&["2 2 a.txt"]));
    assert_eq!(m.map_line("a.txt", 10), deleted("a.txt", 10, 1));
    assert_eq!(m.map_line("a.txt", 11), kept("a.txt", 11));
    assert_eq!(m.map_line("a.txt", 13), deleted("a.txt", 13, 1));
    assert!(!m.place_changed("a.txt", 11, 0));
}

#[test]
fn line_zero_is_not_a_line() {
    let m = map(
        INSERT_ABOVE,
        &[&["M", "src/acme.rs"]],
        &numstat(&["11 1 src/acme.rs"]),
    );
    assert_eq!(m.map_line("src/acme.rs", 0), Err(LineError::NotALine));
}

// ---- place_changed: the "code did not change" guard of #429 ----

#[test]
fn a_place_is_changed_when_a_line_within_the_radius_was_deleted() {
    let m = map(
        INSERT_ABOVE,
        &[&["M", "src/acme.rs"]],
        &numstat(&["11 1 src/acme.rs"]),
    );
    // Line 90 was replaced.
    assert!(m.place_changed("src/acme.rs", 90, 0));
    assert!(m.place_changed("src/acme.rs", 87, 3));
    assert!(m.place_changed("src/acme.rs", 93, 3));
    assert!(!m.place_changed("src/acme.rs", 86, 3));
    assert!(!m.place_changed("src/acme.rs", 94, 3));
}

#[test]
fn an_insertion_inside_or_at_the_edge_of_the_window_changes_the_place() {
    // Ten lines were inserted between old lines 39 and 40.
    let m = map(
        INSERT_ABOVE,
        &[&["M", "src/acme.rs"]],
        &numstat(&["11 1 src/acme.rs"]),
    );
    assert!(m.place_changed("src/acme.rs", 40, 0));
    assert!(m.place_changed("src/acme.rs", 39, 0));
    assert!(m.place_changed("src/acme.rs", 42, 2));
    assert!(m.place_changed("src/acme.rs", 37, 2));
    assert!(!m.place_changed("src/acme.rs", 43, 2));
    assert!(!m.place_changed("src/acme.rs", 36, 2));
    assert!(!m.place_changed("src/acme.rs", 20, 5));
}

#[test]
fn a_huge_radius_does_not_overflow() {
    let m = map(
        INSERT_ABOVE,
        &[&["M", "src/acme.rs"]],
        &numstat(&["11 1 src/acme.rs"]),
    );
    assert!(m.place_changed("src/acme.rs", 1, usize::MAX));
    assert!(m.place_changed("src/acme.rs", usize::MAX, usize::MAX));
}

// ---- fail closed: malformed or truncated text is an error, never an empty map ----

fn refused(patch: &[u8], names: &[u8], counts: &[u8]) -> DiffMapError {
    match DiffMap::from_git_text(patch, names, counts) {
        Ok(m) => panic!("expected an error, got {m:?}"),
        Err(e) => e,
    }
}

#[test]
fn text_that_is_not_a_diff_is_an_error() {
    let one = numstat(&["1 1 a.txt"]);
    refused(b"hello\n", b"", b"");
    refused(b"fatal: bad revision\n", b"M\0a.txt\0", &one);
    refused(
        b"--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-a\n+b\n",
        b"M\0a.txt\0",
        &one,
    );
}

#[test]
fn a_hunk_cut_short_is_an_error() {
    let cut = &INSERT_ABOVE[..INSERT_ABOVE.find("+e\n").unwrap()];
    refused(
        cut.as_bytes(),
        &name_status(&[&["M", "src/acme.rs"]]),
        &numstat(&["11 1 src/acme.rs"]),
    );
}

#[test]
fn text_cut_in_the_middle_of_a_line_is_an_error() {
    let cut = INSERT_ABOVE.trim_end_matches('\n');
    refused(
        cut.as_bytes(),
        &name_status(&[&["M", "src/acme.rs"]]),
        &numstat(&["11 1 src/acme.rs"]),
    );
}

#[test]
fn a_diff_cut_between_files_disagrees_with_the_name_list() {
    let patch = INSERT_ABOVE;
    let names = name_status(&[&["M", "src/acme.rs"], &["M", "src/later.rs"]]);
    let counts = numstat(&["11 1 src/acme.rs", "1 1 src/later.rs"]);
    let why = refused(patch.as_bytes(), &names, &counts);
    assert!(why.to_string().contains("src/later.rs"), "{why}");
}

#[test]
fn a_name_list_cut_in_the_middle_is_an_error() {
    let mut names = name_status(&[&["M", "src/acme.rs"]]);
    names.pop();
    refused(
        INSERT_ABOVE.as_bytes(),
        &names,
        &numstat(&["11 1 src/acme.rs"]),
    );
}

#[test]
fn a_diff_with_no_name_list_is_an_error() {
    refused(
        INSERT_ABOVE.as_bytes(),
        b"",
        &numstat(&["11 1 src/acme.rs"]),
    );
}

#[test]
fn a_hunk_with_more_lines_than_its_header_is_an_error() {
    let patch = "\
diff --git a/a.txt b/a.txt
index 1111111..2222222 100644
--- a/a.txt
+++ b/a.txt
@@ -1 +1 @@
-a
+b
+c
";
    refused(
        patch.as_bytes(),
        &name_status(&[&["M", "a.txt"]]),
        &numstat(&["2 1 a.txt"]),
    );
}

#[test]
fn hunk_headers_that_disagree_with_each_other_are_an_error() {
    // The second hunk's new start ignores the line the first one added.
    let patch = "\
diff --git a/a.txt b/a.txt
index 1111111..2222222 100644
--- a/a.txt
+++ b/a.txt
@@ -1,0 +2,1 @@
+x
@@ -5 +5 @@
-a
+b
";
    refused(
        patch.as_bytes(),
        &name_status(&[&["M", "a.txt"]]),
        &numstat(&["1 1 a.txt"]),
    );
}

#[test]
fn bad_hunk_headers_are_an_error() {
    for header in [
        "@@ -1 +1\n",
        "@@ -x +1 @@\n",
        "@@ -0,0 +0,0 @@\n",
        "@@ -0,2 +1,2 @@\n",
        "@@ -99999999999999999999999 +1 @@\n",
    ] {
        let patch = format!(
            "diff --git a/a.txt b/a.txt\nindex 1..2 100644\n--- a/a.txt\n+++ b/a.txt\n{header}-a\n+b\n"
        );
        refused(
            patch.as_bytes(),
            &name_status(&[&["M", "a.txt"]]),
            &numstat(&["1 1 a.txt"]),
        );
    }
}

#[test]
fn an_unknown_header_line_is_an_error() {
    let patch = "diff --git a/a.txt b/a.txt\nsomething else\n";
    refused(
        patch.as_bytes(),
        &name_status(&[&["M", "a.txt"]]),
        &numstat(&["0 0 a.txt"]),
    );
}

#[test]
fn a_copy_is_refused_because_it_was_not_asked_for() {
    let patch = "\
diff --git a/a.txt b/b.txt
similarity index 100%
copy from a.txt
copy to b.txt
";
    refused(
        patch.as_bytes(),
        &name_status(&[&["C100", "a.txt", "b.txt"]]),
        &numstat(&["0 0 a.txt => b.txt"]),
    );
}

#[test]
fn the_same_old_path_twice_is_an_error() {
    let block = "diff --git a/a.txt b/a.txt\nold mode 100644\nnew mode 100755\n";
    let patch = format!("{block}{block}");
    refused(
        patch.as_bytes(),
        &name_status(&[&["M", "a.txt"]]),
        &numstat(&["0 0 a.txt"]),
    );
}

#[test]
fn two_files_that_end_at_one_path_are_an_error() {
    let patch = "\
diff --git a/a.txt b/c.txt
similarity index 100%
rename from a.txt
rename to c.txt
diff --git a/b.txt b/c.txt
similarity index 100%
rename from b.txt
rename to c.txt
";
    refused(
        patch.as_bytes(),
        &name_status(&[&["R100", "a.txt", "c.txt"], &["R100", "b.txt", "c.txt"]]),
        &numstat(&["0 0 a.txt => c.txt", "0 0 b.txt => c.txt"]),
    );
}

#[test]
fn a_header_path_that_disagrees_with_the_minus_plus_lines_is_an_error() {
    let patch = "\
diff --git a/a.txt b/a.txt
index 1111111..2222222 100644
--- a/b.txt
+++ b/b.txt
@@ -1 +1 @@
-a
+b
";
    refused(
        patch.as_bytes(),
        &name_status(&[&["M", "a.txt"], &["M", "b.txt"]]),
        &numstat(&["1 1 a.txt"]),
    );
}

#[test]
fn a_quoted_name_with_a_space_keeps_the_tab_git_adds_out_of_the_name() {
    let patch = "\
diff --git \"a/caf \\303\\251 \\\"q\\\".txt\" \"b/caf \\303\\251 \\\"q\\\".txt\"
index 7898192..6178079 100644
--- \"a/caf \\303\\251 \\\"q\\\".txt\"\t
+++ \"b/caf \\303\\251 \\\"q\\\".txt\"\t
@@ -1 +1 @@
-a
+b
";
    let path = "caf \u{e9} \"q\".txt";
    let m = map(
        patch,
        &[&["M", path]],
        &numstat(&["1 1 caf \u{e9} \"q\".txt"]),
    );
    assert_eq!(m.map_line(path, 1), deleted(path, 1, 1));
}

#[test]
fn an_added_or_removed_file_whose_other_side_names_a_path_is_an_error() {
    let added = "\
diff --git a/n.txt b/n.txt
new file mode 100644
index 0000000..3e75765
--- a/n.txt
+++ b/n.txt
@@ -0,0 +1 @@
+new
";
    refused(
        added.as_bytes(),
        &name_status(&[&["A", "n.txt"]]),
        &numstat(&["1 0 n.txt"]),
    );
    let removed = "\
diff --git a/g.txt b/g.txt
deleted file mode 100644
index 3e75765..0000000
--- a/g.txt
+++ b/g.txt
@@ -1 +0,0 @@
-gone
";
    refused(
        removed.as_bytes(),
        &name_status(&[&["D", "g.txt"]]),
        &numstat(&["0 1 g.txt"]),
    );
    let both = "diff --git a/b.txt b/b.txt\nnew file mode 100644\ndeleted file mode 100644\n";
    refused(
        both.as_bytes(),
        &name_status(&[&["A", "b.txt"]]),
        &numstat(&["0 0 b.txt"]),
    );
}

#[test]
fn a_rename_with_one_side_or_that_is_also_an_addition_is_an_error() {
    let one_side = "diff --git a/a.txt b/b.txt\nsimilarity index 100%\nrename from a.txt\n";
    refused(
        one_side.as_bytes(),
        &name_status(&[&["R100", "a.txt", "b.txt"]]),
        &numstat(&["0 0 a.txt => b.txt"]),
    );
    let added = "\
diff --git a/a.txt b/b.txt
new file mode 100644
rename from a.txt
rename to b.txt
";
    refused(
        added.as_bytes(),
        &name_status(&[&["R100", "a.txt", "b.txt"]]),
        &numstat(&["0 0 a.txt => b.txt"]),
    );
}

// ---- review round 1: a cut inside the last file's header, odd but valid input ----

/// A rename with edits, as git prints it.
const RENAME_WITH_EDITS: &str = "\
diff --git a/src/old.rs b/src/new.rs
similarity index 90%
rename from src/old.rs
rename to src/new.rs
index 1111111..2222222 100644
--- a/src/old.rs
+++ b/src/new.rs
@@ -3 +3 @@
-three
+THREE
";

#[test]
fn a_diff_cut_inside_the_last_files_header_is_an_error() {
    let names = name_status(&[&["R090", "src/old.rs", "src/new.rs"]]);
    let counts = numstat(&["1 1 src/old.rs => src/new.rs"]);
    // The whole text maps.
    DiffMap::from_git_text(RENAME_WITH_EDITS.as_bytes(), &names, &counts).expect("maps");
    // Cut at every line break before the first hunk: each cut is refused, never read as a pure
    // rename with every line kept.
    let mut at = 0;
    while let Some(next) = RENAME_WITH_EDITS[at..].find('\n') {
        at += next + 1;
        if at >= RENAME_WITH_EDITS.find("+THREE").unwrap() {
            break;
        }
        let cut = &RENAME_WITH_EDITS[..at];
        assert!(
            DiffMap::from_git_text(cut.as_bytes(), &names, &counts).is_err(),
            "a cut after {:?} was read as complete",
            cut.lines().last()
        );
    }
}

#[test]
fn a_mode_change_with_edits_cut_before_its_index_line_is_an_error() {
    let whole = "\
diff --git a/run.sh b/run.sh
old mode 100644
new mode 100755
index 1111111..2222222
--- a/run.sh
+++ b/run.sh
@@ -1 +1 @@
-echo a
+echo b
";
    let names = name_status(&[&["M", "run.sh"]]);
    let counts = numstat(&["1 1 run.sh"]);
    DiffMap::from_git_text(whole.as_bytes(), &names, &counts).expect("maps");
    let cut = &whole[..whole.find("index").unwrap()];
    let why = refused(cut.as_bytes(), &names, &counts);
    assert!(why.to_string().contains("run.sh"), "{why}");
    // A block with nothing after its `diff --git` line is cut too.
    let bare = "diff --git a/run.sh b/run.sh\n";
    refused(bare.as_bytes(), &names, &numstat(&["0 0 run.sh"]));
}

#[test]
fn line_counts_that_disagree_with_the_hunks_are_an_error() {
    let names = name_status(&[&["M", "src/acme.rs"]]);
    for counts in [
        numstat(&["10 1 src/acme.rs"]),
        numstat(&["11 0 src/acme.rs"]),
        numstat(&["- - src/acme.rs"]),
        numstat(&["11 1 src/acme.rs", "1 1 src/more.rs"]),
        Vec::new(),
    ] {
        refused(INSERT_ABOVE.as_bytes(), &names, &counts);
    }
    // A binary file counted as text.
    let patch =
        "diff --git a/x.bin b/x.bin\nindex 1..2 100644\nBinary files a/x.bin and b/x.bin differ\n";
    refused(
        patch.as_bytes(),
        &name_status(&[&["M", "x.bin"]]),
        &numstat(&["1 1 x.bin"]),
    );
}

#[test]
fn an_unquoted_rename_whose_header_splits_evenly_follows_its_rename_lines() {
    // git prints `a/a b/c b/a b/c` for `a b/c` renamed to `c`: the halves are equal, but wrong.
    let patch = "\
diff --git a/a b/c b/a b/c
similarity index 100%
rename from a b/c
rename to c
";
    let m = map(
        patch,
        &[&["R100", "a b/c", "c"]],
        &numstat(&["0 0 a b/c => c"]),
    );
    assert_eq!(m.path_fate("a b/c"), PathFate::RenamedTo("c".into()));
}

#[test]
fn two_names_that_read_the_same_are_an_error() {
    // `a\xff` added and `a\xfe` removed both read as `a\u{fffd}`.
    let patch = b"diff --git \"a/a\\376\" \"b/a\\376\"\n\
deleted file mode 100644\n\
index e69de29..0000000\n\
diff --git \"a/a\\377\" \"b/a\\377\"\n\
new file mode 100644\n\
index 0000000..e69de29\n";
    let names = b"D\0a\xfe\0A\0a\xff\0";
    let counts = b"0\t0\ta\xfe\x000\t0\ta\xff\0";
    let why = refused(patch, names, counts);
    assert!(
        why.to_string().contains("two different file names"),
        "{why}"
    );
}

#[test]
fn a_submodule_pointer_is_one_changed_line() {
    let patch = "\
diff --git a/vendor/lib b/vendor/lib
index 84028a9..4a1e9ab 160000
--- a/vendor/lib
+++ b/vendor/lib
@@ -1 +1 @@
-Subproject commit 84028a9c0d2b1f6f8e1c1e3f0b2f0c2d5e6f7a8b
+Subproject commit 4a1e9ab0c1d2e3f405162738495a6b7c8d9e0f1a
";
    let m = map(
        patch,
        &[&["M", "vendor/lib"]],
        &numstat(&["1 1 vendor/lib"]),
    );
    assert!(m.place_changed("vendor/lib", 1, 0));
}

#[test]
fn a_line_number_near_the_top_of_usize_does_not_overflow() {
    let m = map(
        INSERT_ABOVE,
        &[&["M", "src/acme.rs"]],
        &numstat(&["11 1 src/acme.rs"]),
    );
    assert_eq!(
        m.map_line("src/acme.rs", usize::MAX),
        kept("src/acme.rs", usize::MAX - 1)
    );
}
