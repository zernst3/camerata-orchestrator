//! What the repository's attributes and settings do to the gitoxide comparison (#896, PR 952
//! round 1), each case mapped both ways against the reference the parity tests use (the removed
//! `git diff --no-textconv --no-ext-diff` shell-out).
//!
//! - A diff driver with a text conversion (`diff.<driver>.textconv`) does not make a binary file
//!   text: the reference never ran the conversion, so the file is binary when its driver says so
//!   or, when the driver says nothing, when its first 8,000 bytes hold a NUL.
//! - Every other way attributes and settings decide "binary": `-diff`, the `binary` macro, `diff`
//!   set, a driver with `binary = true`, a driver git does not know, an external diff command
//!   (ignored, as `--no-ext-diff` ignored it) and `core.bigFileThreshold`. Kinds of change no other
//!   parity test holds: a binary file renamed with edits, a link whose target changed and a file
//!   made executable and renamed with edits.
//! - The line diff is git's default whatever the repository asks for: `diff.algorithm`, a
//!   driver's own algorithm and `diff.indentHeuristic=false` leave the gitoxide map as it was.
//! - The one known difference: a file whose `diff` attribute is set (no driver named) and that
//!   holds a NUL is text for git and binary here, which refuses its lines (fail closed).

use std::path::Path;

use super::parity_tests::{
    commit_all, make_executable, random_repository, reference_map, same_both_ways,
    with_rename_limit, write,
};
use super::*;
use crate::test_support::reinspection_fixture::git;

fn config(dir: &Path, settings: &[(&str, &str)]) {
    for (key, value) in settings {
        git(dir, None, &["config", key, value]);
    }
}

fn binary_changed(path: &str) -> Result<LineFate, LineError> {
    Err(LineError::BinaryChanged {
        path: path.to_string(),
    })
}

fn kept(path: &str, line: usize) -> Result<LineFate, LineError> {
    Ok(LineFate::Kept {
        path: path.to_string(),
        line,
    })
}

/// The EM's case for must-fix 1: a `.dat` file that holds a NUL under a driver with a text
/// conversion, and a plain text `.lock` file under a driver with a text conversion and
/// `binary = true`. Both are binary for git without its text conversion.
fn textconv_repository(dir: &Path) -> (String, String) {
    std::fs::create_dir_all(dir).expect("a folder");
    git(dir, None, &["init", "-q", "-b", "main"]);
    write(
        dir,
        ".gitattributes",
        b"*.dat diff=acme\n*.lock diff=acmebin\n",
    );
    write(dir, "data.dat", b"\x00acme head\nline one\nline two\n");
    write(dir, "deps.lock", b"acme 1.0\nshop 2.0\n");
    let from = commit_all(dir, "one");
    write(dir, "data.dat", b"\x00acme head\nline one\nline TWO\n");
    write(dir, "deps.lock", b"acme 1.1\nshop 2.0\n");
    let to = commit_all(dir, "two");
    config(
        dir,
        &[
            ("diff.acme.textconv", "cat"),
            ("diff.acmebin.textconv", "cat"),
            ("diff.acmebin.binary", "true"),
        ],
    );
    (from, to)
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_text_conversion_does_not_make_a_binary_file_text() {
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().expect("a folder");
    let dir = tmp.path().join("acme-app");
    let (from, to) = textconv_repository(&dir);
    let limits = with_rename_limit(1_000);
    for (a, b, case) in [
        (&from, &to, "text conversion"),
        (&to, &from, "text conversion, reversed"),
    ] {
        let m = same_both_ways(&dir, a, b, &limits, case)
            .await
            .unwrap_or_else(|why| panic!("{case}: {why}"));
        assert_eq!(m.map_line("data.dat", 1), binary_changed("data.dat"));
        assert_eq!(m.map_line("deps.lock", 2), binary_changed("deps.lock"));
    }
}

/// A binary file of `n` bytes, a NUL first, the rest a fixed pattern.
fn binary(n: usize, salt: u8) -> Vec<u8> {
    let mut out: Vec<u8> = (0..n)
        .map(|i| ((i * 7) % 251) as u8 ^ (i % 3) as u8)
        .collect();
    out[0] = 0;
    // A few bytes differ by `salt`, so an edited copy stays well above 50% similar.
    for at in [100, 400, 900] {
        out[at] = out[at].wrapping_add(salt);
    }
    out
}

fn numbered(prefix: &str, lines: std::ops::RangeInclusive<usize>) -> String {
    lines.map(|i| format!("{prefix} {i}\n")).collect()
}

/// Two commits in a new repository at `dir` where attributes and settings decide which changed
/// files are binary, plus the kinds of change no other parity repository holds. Returns the two
/// commit ids, oldest first.
fn attributes_and_settings_repository(dir: &Path) -> (String, String) {
    std::fs::create_dir_all(dir).expect("a folder");
    git(dir, None, &["init", "-q", "-b", "main"]);
    write(
        dir,
        ".gitattributes",
        b"*.dat diff=acme\n\
          *.lock diff=acmebin\n\
          nodiff.txt -diff\n\
          *.blob binary\n\
          textset.txt diff\n\
          flagged.txt diff=flagged\n\
          ext.txt diff=ext\n\
          *.rs diff=rust\n\
          unknown.txt diff=nosuch\n",
    );
    let text = |word: &str| format!("acme {word}\nshop\ncart\n").into_bytes();
    let changed = |word: &str| format!("acme {word}\nshop\nCART\n").into_bytes();
    let files = [
        "notes.dat",
        "deps.lock",
        "nodiff.txt",
        "pic.blob",
        "textset.txt",
        "flagged.txt",
        "ext.txt",
        "main.rs",
        "small.txt",
    ];
    for name in files {
        write(dir, name, &text(name));
    }
    write(dir, "data.dat", b"\x00acme head\nline one\nline two\n");
    write(dir, "unknown.txt", b"\x00acme\nshop\n");
    // Over the threshold set below; every other file is under it.
    write(
        dir,
        "big.txt",
        numbered("acme big line", 1..=200).as_bytes(),
    );
    write(dir, "art.bin", &binary(1_500, 0));
    write(dir, "tool.sh", numbered("echo acme", 1..=12).as_bytes());
    #[cfg(unix)]
    std::os::unix::fs::symlink("target-a.txt", dir.join("link")).expect("a link");
    let from = commit_all(dir, "one");

    for name in files {
        write(dir, name, &changed(name));
    }
    write(dir, "data.dat", b"\x00acme head\nline one\nline TWO\n");
    write(dir, "unknown.txt", b"\x00acme\nSHOP\n");
    let mut big = numbered("acme big line", 1..=99);
    big.push_str("a changed big line\n");
    big.push_str(&numbered("acme big line", 101..=200));
    write(dir, "big.txt", big.as_bytes());
    // A binary file renamed with edits.
    std::fs::remove_file(dir.join("art.bin")).expect("remove");
    write(dir, "img/art.bin", &binary(1_500, 9));
    // A file made executable and renamed with edits.
    std::fs::remove_file(dir.join("tool.sh")).expect("remove");
    let mut tool = numbered("echo acme", 1..=6);
    tool.push_str("echo inserted\n");
    tool.push_str(&numbered("echo acme", 7..=12));
    write(dir, "bin/tool.sh", tool.as_bytes());
    make_executable(dir, "bin/tool.sh");
    // A link whose target changed.
    #[cfg(unix)]
    {
        std::fs::remove_file(dir.join("link")).expect("unlink");
        std::os::unix::fs::symlink("target-b.txt", dir.join("link")).expect("a link");
    }
    let to = commit_all(dir, "two");

    config(
        dir,
        &[
            ("diff.acme.textconv", "cat"),
            ("diff.acmebin.textconv", "cat"),
            ("diff.acmebin.binary", "true"),
            ("diff.flagged.binary", "true"),
            ("diff.ext.command", "false"),
            ("diff.external", "false"),
            ("core.bigFileThreshold", "3000"),
        ],
    );
    (from, to)
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn attributes_and_settings_decide_binary_as_for_git() {
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().expect("a folder");
    let dir = tmp.path().join("acme-app");
    let (from, to) = attributes_and_settings_repository(&dir);
    for limit in [1, 1_000] {
        let limits = with_rename_limit(limit);
        let forward = same_both_ways(&dir, &from, &to, &limits, "attributes and settings").await;
        let reversed = same_both_ways(
            &dir,
            &to,
            &from,
            &limits,
            "attributes and settings, reversed",
        )
        .await;
        // Both renames keep their file's name, so even a limit of 1 follows them.
        reversed.unwrap_or_else(|why| panic!("reversed at {limit}: {why}"));
        let m = forward.unwrap_or_else(|why| panic!("at {limit}: {why}"));
        for name in [
            "data.dat",
            "deps.lock",
            "nodiff.txt",
            "pic.blob",
            "flagged.txt",
            "unknown.txt",
            "big.txt",
        ] {
            assert_eq!(m.map_line(name, 1), binary_changed(name), "{name}");
        }
        for name in [
            "notes.dat",
            "textset.txt",
            "ext.txt",
            "main.rs",
            "small.txt",
        ] {
            assert_eq!(m.map_line(name, 1), kept(name, 1), "{name}");
        }
        assert_eq!(
            m.path_fate("art.bin"),
            Ok(PathFate::RenamedTo("img/art.bin".into()))
        );
        assert_eq!(m.map_line("art.bin", 1), binary_changed("img/art.bin"));
        assert_eq!(
            m.path_fate("tool.sh"),
            Ok(PathFate::RenamedTo("bin/tool.sh".into()))
        );
        assert_eq!(m.map_line("tool.sh", 7), kept("bin/tool.sh", 8));
        #[cfg(unix)]
        assert!(
            matches!(m.map_line("link", 1), Ok(LineFate::Deleted { .. })),
            "{:?}",
            m.map_line("link", 1)
        );
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_line_diff_is_gits_default_whatever_the_repository_asks_for() {
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let limits = with_rename_limit(1_000);
    // Histogram, patience and no indent heuristic each change git's own answer for at least one
    // seed, so the sweep can tell.
    let settings: &[&[(&str, &str)]] = &[
        &[("diff.algorithm", "histogram")],
        &[("diff.algorithm", "patience")],
        &[("diff.indentHeuristic", "false")],
        &[("diff.algorithm", "minimal")],
        &[("diff.acmealgo.algorithm", "histogram")],
    ];
    let mut git_moved = vec![0; settings.len()];
    for seed in 1..=8u64 {
        let tmp = tempfile::TempDir::new().expect("a folder");
        let dir = tmp.path().join("acme-app");
        let (from, to) = random_repository(&dir, seed);
        let plain = diff_map_between(&dir, &from, &to, &limits)
            .await
            .unwrap_or_else(|why| panic!("seed {seed}: {why}"));
        for (i, set) in settings.iter().enumerate() {
            config(&dir, set);
            let driver = set[0].0.starts_with("diff.acmealgo");
            if driver {
                write(&dir, ".git/info/attributes", b"* diff=acmealgo\n");
            }
            let got = diff_map_between(&dir, &from, &to, &limits)
                .await
                .unwrap_or_else(|why| panic!("seed {seed}, {set:?}: {why}"));
            assert_eq!(
                got, plain,
                "seed {seed}: {set:?} changed the gitoxide map, which follows git's default"
            );
            if reference_map(&dir, &from, &to, &limits).await.as_ref() != Ok(&plain) {
                git_moved[i] += 1;
            }
            for (key, _) in *set {
                git(&dir, None, &["config", "--unset", key]);
            }
            if driver {
                std::fs::remove_file(dir.join(".git/info/attributes")).expect("remove");
            }
        }
    }
    // The first three must be seen to move git's answer. `minimal` (Myers searched to the end)
    // and a driver's own algorithm are checked on the gitoxide side only.
    for (i, set) in settings.iter().enumerate().take(3) {
        assert!(git_moved[i] > 0, "{set:?} never changed git's answer");
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_file_set_to_diff_as_text_that_holds_a_nul_is_refused_as_binary() {
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().expect("a folder");
    let dir = tmp.path().join("acme-app");
    std::fs::create_dir_all(&dir).expect("a folder");
    git(&dir, None, &["init", "-q", "-b", "main"]);
    write(&dir, ".gitattributes", b"forced.txt diff\n");
    write(&dir, "forced.txt", b"acme\x00one\nshop\ncart\n");
    let from = commit_all(&dir, "one");
    write(&dir, "forced.txt", b"acme\x00one\nshop\nCART\n");
    let to = commit_all(&dir, "two");
    let limits = with_rename_limit(1_000);

    // The known difference: git diffs the file as text, as `diff` set asks.
    let reference = reference_map(&dir, &from, &to, &limits)
        .await
        .expect("git compares the commits");
    assert_eq!(reference.map_line("forced.txt", 1), kept("forced.txt", 1));
    // gitoxide finds the NUL and calls the file binary: its lines are refused, never guessed.
    let m = diff_map_between(&dir, &from, &to, &limits)
        .await
        .expect("the commits compare");
    assert_eq!(m.map_line("forced.txt", 1), binary_changed("forced.txt"));
}
