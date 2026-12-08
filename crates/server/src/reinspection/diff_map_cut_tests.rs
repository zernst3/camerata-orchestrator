//! The diff map on diff text cut at a line break that leaves it well formed, and on odd but valid
//! git output met in review: a cut inside the last file's header, a cut between hunks, a type
//! change with a block cut away, binary files moved or made executable, an unquoted rename whose
//! `diff --git` line splits evenly, two names that read the same, a submodule pointer and line
//! numbers near the top of `usize`.

use super::tests::{
    kept, listed, map, numstat, refused, texts, Listed, EMPTY_ID, INSERT_ABOVE, NO_ID, OLD_ID,
};
use super::*;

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
    let names = listed(&[&["R090", "src/old.rs", "src/new.rs"]]);
    let counts = numstat(&["1 1 src/old.rs => src/new.rs"]);
    // The whole text maps.
    DiffMap::from_git_text(&texts(RENAME_WITH_EDITS.as_bytes(), &names, &counts)).expect("maps");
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
            DiffMap::from_git_text(&texts(cut.as_bytes(), &names, &counts)).is_err(),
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
    let names = listed(&[&["M", "run.sh"]]);
    let counts = numstat(&["1 1 run.sh"]);
    DiffMap::from_git_text(&texts(whole.as_bytes(), &names, &counts)).expect("maps");
    let cut = &whole[..whole.find("index").unwrap()];
    let why = refused(cut.as_bytes(), &names, &counts);
    assert!(why.to_string().contains("run.sh"), "{why}");
    // A block with nothing after its `diff --git` line is cut too.
    let bare = "diff --git a/run.sh b/run.sh\n";
    refused(bare.as_bytes(), &names, &numstat(&["0 0 run.sh"]));
}

#[test]
fn line_counts_that_disagree_with_the_hunks_are_an_error() {
    let names = listed(&[&["M", "src/acme.rs"]]);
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
        &listed(&[&["M", "x.bin"]]),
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
    assert_eq!(
        m.path_fate("a b/c").expect("a repository path"),
        PathFate::RenamedTo("c".into())
    );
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
    let names = Listed {
        names: b"D\0a\xfe\0A\0a\xff\0".to_vec(),
        raw: format!(
            ":100644 000000 {EMPTY_ID} {NO_ID} D\0a\u{fffd}\0:000000 100644 {NO_ID} {EMPTY_ID} A\0a\u{fffd}\0"
        )
        .into_bytes(),
    };
    let counts = b"0\t0\ta\xfe\x000\t0\ta\xff\0";
    let why = refused(patch, &names, counts);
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
    assert!(m
        .place_changed("vendor/lib", 1, 0)
        .expect("a repository path"));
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

// ---- review round 2: the blob list says which blocks must show changes ----

#[test]
fn a_binary_file_moved_or_made_executable_maps_although_git_counts_it_as_binary() {
    let patch = "\
diff --git a/b in.dat b/b out.dat
similarity index 100%
rename from b in.dat
rename to b out.dat
diff --git a/tool.bin b/tool.bin
old mode 100644
new mode 100755
";
    let m = map(
        patch,
        &[&["R100", "b in.dat", "b out.dat"], &["M=", "tool.bin"]],
        &numstat(&["- - b in.dat => b out.dat", "- - tool.bin"]),
    );
    assert_eq!(m.map_line("b in.dat", 3), kept("b out.dat", 3));
    assert!(!m
        .place_changed("tool.bin", 1, 2)
        .expect("a repository path"));
}

#[test]
fn a_binary_rename_with_edits_cut_before_its_binary_line_is_an_error() {
    let whole = "\
diff --git a/a.bin b/b.bin
similarity index 70%
rename from a.bin
rename to b.bin
index 1111111..2222222 100644
Binary files a/a.bin and b/b.bin differ
";
    let names = listed(&[&["R070", "a.bin", "b.bin"]]);
    let counts = numstat(&["- - a.bin => b.bin"]);
    DiffMap::from_git_text(&texts(whole.as_bytes(), &names, &counts)).expect("maps");
    for cut_at in ["index 1111111", "Binary files"] {
        let cut = &whole[..whole.find(cut_at).unwrap()];
        let why = refused(cut.as_bytes(), &names, &counts);
        assert!(why.to_string().contains("cut short"), "{why}");
    }
}

#[test]
fn a_type_change_with_its_added_block_cut_away_is_an_error() {
    // A link became an empty file: the removal alone already adds up to git's counts.
    let removal = "\
diff --git a/s1 b/s1
deleted file mode 120000
index 1111111..0000000
--- a/s1
+++ /dev/null
@@ -1 +0,0 @@
-target
\\ No newline at end of file
";
    let whole =
        format!("{removal}diff --git a/s1 b/s1\nnew file mode 100644\nindex 0000000..e69de29\n");
    let names = Listed {
        names: b"T\0s1\0".to_vec(),
        raw: format!(":120000 100644 {OLD_ID} {EMPTY_ID} T\0s1\0").into_bytes(),
    };
    let counts = numstat(&["0 1 s1"]);
    let m = DiffMap::from_git_text(&texts(whole.as_bytes(), &names, &counts)).expect("maps");
    assert!(m.is_added("s1").expect("a repository path"));
    let why = refused(removal.as_bytes(), &names, &counts);
    assert!(why.to_string().contains("no block for s1"), "{why}");
}

#[test]
fn a_block_the_blob_list_does_not_vouch_for_is_an_error() {
    // Changes shown in a file whose content did not change.
    refused(
        INSERT_ABOVE.as_bytes(),
        &listed(&[&["M=", "src/acme.rs"]]),
        &numstat(&["11 1 src/acme.rs"]),
    );
    // A block the blob list does not name at all.
    let names = Listed {
        names: listed(&[&["M", "src/acme.rs"]]).names,
        raw: Vec::new(),
    };
    let why = refused(
        INSERT_ABOVE.as_bytes(),
        &names,
        &numstat(&["11 1 src/acme.rs"]),
    );
    assert!(why.to_string().contains("does not name"), "{why}");
}

// ---- mutation testing: what the first run left alive ----

#[test]
fn line_counts_that_disagree_name_only_the_files_that_disagree() {
    let names = listed(&[&["M", "src/acme.rs"]]);
    let counts = numstat(&["11 1 src/acme.rs", "1 1 src/more.rs"]);
    let why = refused(INSERT_ABOVE.as_bytes(), &names, &counts).to_string();
    assert!(why.contains("src/more.rs"), "{why}");
    assert!(!why.contains("src/acme.rs"), "{why}");
}

/// A hunk with the given old and new start and length.
fn hunk(old_start: usize, old_len: usize, new_start: usize, new_len: usize) -> Hunk {
    Hunk {
        old_start,
        old_len,
        new_start,
        new_len,
    }
}

#[test]
fn hunks_that_touch_without_overlapping_are_in_order() {
    // Line 5 deleted, then two lines inserted after it; then line 9 deleted, then line 10.
    let hunks = [
        hunk(5, 1, 4, 0),
        hunk(5, 0, 5, 2),
        hunk(9, 1, 9, 0),
        hunk(10, 1, 9, 0),
    ];
    assert!(check_hunks(&hunks, Some(b"src/acme.rs")).is_ok());
}

#[test]
fn hunks_that_overlap_are_an_error_even_when_their_shifts_agree() {
    // Two insertions after the same line.
    let twice = [hunk(5, 0, 6, 2), hunk(5, 0, 8, 1)];
    // An insertion inside a deleted run.
    let inside = [hunk(5, 6, 4, 0), hunk(7, 0, 2, 1)];
    // A deletion that starts inside the run deleted before it.
    let deleted_twice = [hunk(5, 6, 4, 0), hunk(8, 1, 1, 0)];
    for hunks in [&twice[..], &inside[..], &deleted_twice[..]] {
        let why = check_hunks(hunks, Some(b"src/acme.rs")).expect_err("overlap");
        assert!(why.to_string().contains("overlap"), "{why}");
    }
}
