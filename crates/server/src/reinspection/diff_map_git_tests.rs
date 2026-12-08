//! The thin git caller, on a repository built inside the test: the real `git diff` text for
//! inserted, replaced and deleted lines, a rename with edits, a removed file, a mode-only change,
//! a binary change, a type change, CRLF content and odd names (spaces, quotes, non-ASCII), read
//! under repository settings chosen to change how git prints a diff. The sample repository of
//! #426 gets its own integration test once it lands.

use std::path::Path;

use super::*;

/// The system git in `dir` with the test identity, started offline; raw stdout.
fn git(dir: &Path, args: &[&str]) -> Vec<u8> {
    let out = camerata_test_env::offline_command("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=Acme Test",
            "-c",
            "user.email=acme@example.com",
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .expect("git starts");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn write(dir: &Path, rel: &str, bytes: &[u8]) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("folders");
    std::fs::write(path, bytes).expect("write");
}

fn commit(dir: &Path, message: &str) -> String {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
    String::from_utf8(git(dir, &["rev-parse", "HEAD"]))
        .expect("a sha")
        .trim()
        .to_string()
}

fn numbered(prefix: &str, lines: std::ops::RangeInclusive<usize>) -> String {
    lines.map(|i| format!("{prefix} {i}\n")).collect()
}

fn kept(path: &str, line: usize) -> Result<LineFate, LineError> {
    Ok(LineFate::Kept {
        path: path.to_string(),
        line,
    })
}

fn git_installed() -> bool {
    camerata_test_env::offline_command("git")
        .arg("--version")
        .output()
        .is_ok()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_real_git_diff_maps_every_kind_of_change() {
    if !git_installed() {
        eprintln!(
            "SKIPPED the_real_git_diff_maps_every_kind_of_change: it needs a system git, and \
             none is installed"
        );
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().expect("a folder");
    let dir = tmp.path().join("acme-app");
    std::fs::create_dir_all(&dir).expect("a folder");
    git(&dir, &["init", "-q"]);

    write(&dir, "src/acme.rs", numbered("acme", 1..=60).as_bytes());
    write(
        &dir,
        "src/old name.rs",
        numbered("long acme line", 1..=80).as_bytes(),
    );
    write(&dir, "gone.txt", b"one\ntwo\n");
    write(&dir, "run.sh", b"echo acme\n");
    write(&dir, "logo.bin", b"\x00\x01acme");
    write(&dir, "crlf.txt", b"l1\r\nl2\r\nl3\r\n");
    write(&dir, "caf\u{e9} \"quoted\".txt", b"one\ntwo\n");
    write(&dir, "target.txt", b"t\n");
    write(&dir, "pic in.bin", b"\x00\x01picture");
    write(&dir, "tool.bin", b"\x00\x01tool");
    write(&dir, "kept empty.txt", b"");
    #[cfg(unix)]
    std::os::unix::fs::symlink("target.txt", dir.join("link")).expect("a link");
    let from = commit(&dir, "one");

    // Ten lines above line 40, and line 50 replaced by three.
    let mut acme = numbered("acme", 1..=39);
    acme.push_str(&numbered("inserted", 1..=10));
    acme.push_str(&numbered("acme", 40..=49));
    acme.push_str("three\nnew\nlines\n");
    acme.push_str(&numbered("acme", 51..=60));
    write(&dir, "src/acme.rs", acme.as_bytes());
    git(&dir, &["mv", "src/old name.rs", "src/new name.rs"]);
    let mut renamed = numbered("long acme line", 1..=4);
    renamed.push_str("added one\nadded two\n");
    renamed.push_str(&numbered("long acme line", 5..=80));
    write(&dir, "src/new name.rs", renamed.as_bytes());
    git(&dir, &["rm", "-q", "gone.txt"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.join("run.sh"), std::fs::Permissions::from_mode(0o755))
            .expect("chmod");
        std::fs::set_permissions(dir.join("tool.bin"), std::fs::Permissions::from_mode(0o755))
            .expect("chmod");
        std::fs::remove_file(dir.join("link")).expect("unlink");
        write(&dir, "link", b"a file now\n");
    }
    write(&dir, "logo.bin", b"\x00\x02acme");
    git(&dir, &["mv", "pic in.bin", "pic out.bin"]);
    write(&dir, "empty.txt", b"");
    write(&dir, "crlf.txt", b"l0\r\nl1\r\nL2\r\nl3\r\n");
    write(&dir, "caf\u{e9} \"quoted\".txt", b"zero\none\ntwo\n");
    let to = commit(&dir, "two");

    // Repository settings that change how git prints a diff: the caller must not depend on them.
    for (key, value) in [
        ("diff.noprefix", "true"),
        ("diff.mnemonicPrefix", "true"),
        ("core.quotePath", "false"),
        ("diff.renames", "false"),
        ("diff.interHunkContext", "5"),
        ("diff.context", "7"),
        ("color.ui", "always"),
        ("diff.relative", "true"),
    ] {
        git(&dir, &["config", key, value]);
    }

    let m = diff_map_between(&dir, &from, &to)
        .await
        .expect("the commits compare");

    assert_eq!(m.map_line("src/acme.rs", 40), kept("src/acme.rs", 50));
    assert_eq!(m.map_line("src/acme.rs", 39), kept("src/acme.rs", 39));
    assert_eq!(
        m.map_line("src/acme.rs", 50),
        Ok(LineFate::Deleted {
            path: "src/acme.rs".into(),
            replaced_by: LineSpan { start: 60, len: 3 }
        })
    );
    assert_eq!(m.map_line("src/acme.rs", 51), kept("src/acme.rs", 63));
    assert!(m.place_changed("src/acme.rs", 50, 0));
    assert!(!m.place_changed("src/acme.rs", 45, 2));

    assert_eq!(
        m.path_fate("src/old name.rs"),
        PathFate::RenamedTo("src/new name.rs".into())
    );
    assert_eq!(m.map_line("src/old name.rs", 4), kept("src/new name.rs", 4));
    assert_eq!(m.map_line("src/old name.rs", 5), kept("src/new name.rs", 7));

    assert_eq!(m.map_line("gone.txt", 1), Ok(LineFate::FileRemoved));
    assert_eq!(
        m.map_line("logo.bin", 1),
        Err(LineError::BinaryChanged {
            path: "logo.bin".into()
        })
    );
    assert_eq!(m.map_line("crlf.txt", 1), kept("crlf.txt", 2));
    assert_eq!(
        m.map_line("crlf.txt", 2),
        Ok(LineFate::Deleted {
            path: "crlf.txt".into(),
            replaced_by: LineSpan { start: 3, len: 1 }
        })
    );
    assert_eq!(m.map_line("crlf.txt", 3), kept("crlf.txt", 4));
    let odd = "caf\u{e9} \"quoted\".txt";
    assert_eq!(m.map_line(odd, 1), kept(odd, 2));
    assert_eq!(m.map_line("target.txt", 1), kept("target.txt", 1));
    assert_eq!(
        m.path_fate("pic in.bin"),
        PathFate::RenamedTo("pic out.bin".into())
    );
    assert!(!m.place_changed("pic in.bin", 1, 0));
    assert!(m.is_added("empty.txt"));
    assert_eq!(m.path_fate("kept empty.txt"), PathFate::Same);
    #[cfg(unix)]
    {
        assert_eq!(m.map_line("run.sh", 1), kept("run.sh", 1));
        assert!(!m.place_changed("run.sh", 1, 3));
        assert!(!m.place_changed("tool.bin", 1, 3));
        assert_eq!(m.map_line("link", 1), Ok(LineFate::FileRemoved));
        assert!(m.is_added("link"));
    }

    // The same commit on both sides is an empty map, not an error.
    let same = diff_map_between(&dir, &to, &to).await.expect("compares");
    assert_eq!(same, DiffMap::default());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_commit_that_is_not_there_is_an_error_in_a_plain_sentence() {
    if !git_installed() {
        eprintln!("SKIPPED a_commit_that_is_not_there_is_an_error_in_a_plain_sentence: no git");
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().expect("a folder");
    let dir = tmp.path().join("acme-app");
    std::fs::create_dir_all(&dir).expect("a folder");
    git(&dir, &["init", "-q"]);
    write(&dir, "a.txt", b"a\n");
    let sha = commit(&dir, "one");
    let missing = "0123456789abcdef0123456789abcdef01234567";
    let why = diff_map_between(&dir, &sha, missing)
        .await
        .expect_err("a missing commit is refused");
    assert!(why.to_string().contains("git could not compare"), "{why}");
}

#[tokio::test]
async fn a_commit_name_that_is_not_a_full_sha_is_refused_before_git_starts() {
    let tmp = tempfile::TempDir::new().expect("a folder");
    let built = crate::workspace::test_seams::commands_built();
    for bad in ["HEAD", "--output=/tmp/x", "abc123", ""] {
        let why = diff_map_between(tmp.path(), bad, bad)
            .await
            .expect_err("refused");
        assert!(matches!(why, DiffMapError::NotACommit { .. }), "{why}");
    }
    assert_eq!(
        crate::workspace::test_seams::commands_built(),
        built,
        "git was started"
    );
}
