//! The references to a symbol beside a finding (#734), searched through gitoxide.
//!
//! - Beside the system git, on a fixture built inside the test, the hits are the ones `git grep
//!   -z -n -w -I -F --no-recurse-submodules` finds, at the inspected commit and in the working
//!   tree: several files, whole-word rules at the edges of a line and between punctuation, a
//!   binary file, files the repository's attributes mark binary or text, a link, a real
//!   submodule whose files hold the symbol (never counted), an untracked file, a deleted one,
//!   paths with spaces, colons and a leading dash, a line ending in `\r`, a last line with no
//!   line feed. The reference is git's own output run through the same parser, so the list,
//!   its order, every line number and every text must agree. That test needs a system git to
//!   compare against: where none is installed it says so and returns (it is never marked
//!   ignored).
//! - With an EMPTY `PATH` (a child process, as in `client_source::remote::no_git_tests`), the
//!   search answers at a commit and in the working tree of a clone made with gitoxide, and a
//!   folder that is not a repository is "could not run", never an empty list.

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use super::{git_grep, parse_hits, Hit, SearchLimits, Where};
use crate::client_source::remote::no_git_tests::{
    assert_no_git_on_path, delegated_to_empty_path_child, gix_remote_with_files, serve_smart_http,
};
use crate::onboard::finding_context::FindingContextOutcome;

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// System git in `dir` with the test identity and none of the machine's configuration: stdout
/// as bytes and the exit code.
fn system_raw(dir: &Path, args: &[&str]) -> (Vec<u8>, Option<i32>) {
    let out = Command::new("git")
        .args(crate::test_git::DETERMINISTIC_GIT)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env_remove("GIT_CONFIG_COUNT")
        .args([
            "-c",
            "user.name=Acme Test",
            "-c",
            "user.email=acme@example.com",
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "protocol.file.allow=always",
        ])
        .args(args)
        .output()
        .unwrap();
    (out.stdout, out.status.code())
}

fn run(dir: &Path, args: &[&str]) -> String {
    let (out, code) = system_raw(dir, args);
    assert_eq!(code, Some(0), "git {args:?} failed in {}", dir.display());
    String::from_utf8_lossy(&out).trim().to_string()
}

fn write(dir: &Path, rel: &str, bytes: &[u8]) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn skipped_without_git(test: &str) -> bool {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!(
            "SKIPPED {test}: it needs a system git to compare against, and none is installed"
        );
        return true;
    }
    false
}

/// Lines that test the whole-word rule where git's own loop decides: a first occurrence inside
/// a longer word and a later whole one, punctuation on either side, the start and end of a line,
/// a byte above ASCII beside the symbol.
const TRICKY_LINES: &str = "needle_fn\n\
    xneedle_fn needle_fn\n\
    needle_fnx\n\
    needle_fn_more and_needle_fn\n\
    (needle_fn)\n\
    éneedle_fn\n\
    needle_fné\n\
    a.b a.bc xa.b a.b.c\n\
    -x a-x -x- b -xx\n\
    $v $vv a$v\n\
    ns::f ns::fn ns::f::g\n\
    needle_fnneedle_fn needle_fn\n\
    \tneedle_fn\t\n";

/// The symbols searched for in every comparison.
const SYMBOLS: [&str; 6] = ["needle_fn", "a.b", "-x", "$v", "ns::f", "absent_symbol"];

/// A repository made with the system git, with a submodule (itself a repository holding the
/// symbol) and the files described in the module docs. Returns the commit.
fn git_fixture(base: &Path) -> (std::path::PathBuf, String) {
    let lib = base.join("acme-lib");
    std::fs::create_dir_all(&lib).unwrap();
    run(&lib, &["init", "-q"]);
    write(&lib, "inside.rs", b"needle_fn();\na.b -x $v ns::f\n");
    run(&lib, &["add", "-A"]);
    run(&lib, &["commit", "-q", "-m", "lib"]);

    let app = base.join("acme-app");
    std::fs::create_dir_all(&app).unwrap();
    run(&app, &["init", "-q"]);
    write(&app, "src/lib.rs", TRICKY_LINES.as_bytes());
    write(
        &app,
        "src/other.rs",
        b"fn other() { needle_fn(); }\nfn none() {}\n",
    );
    write(&app, "docs/with space.md", b"See needle_fn and a.b.\n");
    write(&app, "dir:colon/x.rs", b"needle_fn // colon\n");
    write(&app, "-dash.rs", b"needle_fn -x\n");
    write(&app, "crlf.rs", b"needle_fn();\r\nother();\r\n");
    write(&app, "no_newline.rs", b"first\nneedle_fn");
    write(&app, "empty.rs", b"");
    write(&app, "blob.bin", b"\x00\x01needle_fn\x00\n");
    // A NUL past the first 8000 bytes: git reads it as text.
    let mut late = b"needle_fn\n".to_vec();
    late.extend(std::iter::repeat_n(b'a', 8100));
    late.extend_from_slice(b"\x00\nneedle_fn\n");
    write(&app, "late_nul.txt", &late);
    // The repository's attributes: `-diff` and `binary` make a text file binary, `diff` makes
    // a file with a NUL text, and a named driver leaves it to the content.
    write(
        &app,
        ".gitattributes",
        b"*.dat -diff\n*.gen binary\nforced.bin diff\nnamed.txt diff=acme\n",
    );
    write(&app, "data.dat", b"needle_fn\n");
    write(&app, "code.gen", b"needle_fn\n");
    write(&app, "forced.bin", b"needle_fn\x00tail\nmore needle_fn\n");
    write(&app, "named.txt", b"needle_fn\n");
    write(&app, "Cargo.lock", b"needle_fn\n");
    write(&app, "scripts/run.sh", b"needle_fn\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            app.join("scripts/run.sh"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        std::os::unix::fs::symlink("src/other.rs", app.join("link.rs")).unwrap();
    }
    write(&app, "deleted.rs", b"needle_fn\n");
    run(&app, &["add", "-A"]);
    run(
        &app,
        &[
            "submodule",
            "add",
            "-q",
            &lib.to_string_lossy(),
            "vendor/acme-lib",
        ],
    );
    run(&app, &["commit", "-q", "-m", "acme fixture"]);
    let sha = run(&app, &["rev-parse", "HEAD"]);
    // The working tree moves on: an edit, a deletion and an untracked file.
    write(
        &app,
        "src/other.rs",
        b"fn edited() { needle_fn(); needle_fn }\n",
    );
    std::fs::remove_file(app.join("deleted.rs")).unwrap();
    write(&app, "untracked.rs", b"needle_fn\n");
    (app, sha)
}

/// What `git grep` finds, through the same parser the search uses.
fn reference(dir: &Path, sha: Option<&str>, symbol: &str) -> (Vec<Hit>, bool) {
    let mut args = vec![
        "-c",
        "grep.fallbackToNoIndex=false",
        "grep",
        "-z",
        "-n",
        "-w",
        "-I",
        "-F",
        "--no-color",
        "--no-column",
        "--no-recurse-submodules",
        "-e",
        symbol,
    ];
    if let Some(sha) = sha {
        args.push(sha);
    }
    args.push("--");
    let (out, code) = system_raw(dir, &args);
    assert!(matches!(code, Some(0 | 1)), "git grep failed: {code:?}");
    parse_hits(&out, sha, false, &[], &|_: &str| true)
}

fn admit_all() -> super::Admit {
    Arc::new(|_: &str| true)
}

fn search(
    rt: &tokio::runtime::Runtime,
    dir: &Path,
    sha: Option<&str>,
    symbol: &str,
) -> Result<(Vec<Hit>, bool), FindingContextOutcome> {
    let at = match sha {
        Some(sha) => Where::Git { dir, sha },
        None => Where::WorkingTree(dir),
    };
    rt.block_on(git_grep(at, symbol, SearchLimits::default(), admit_all()))
}

#[test]
#[serial_test::serial(process_env)]
fn the_references_are_the_ones_git_grep_finds() {
    if skipped_without_git("the_references_are_the_ones_git_grep_finds") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (app, sha) = git_fixture(tmp.path());
    let rt = runtime();

    let mut disagreements = Vec::new();
    for symbol in SYMBOLS {
        for at in [Some(sha.as_str()), None] {
            let want = reference(&app, at, symbol);
            match search(&rt, &app, at, symbol) {
                Ok(got) if got == want => {}
                other => disagreements.push(format!(
                    "{symbol} at {}: searched {other:?}\n  git grep {want:?}",
                    at.unwrap_or("the working tree")
                )),
            }
        }
    }
    assert!(
        disagreements.is_empty(),
        "the search disagrees with git grep:\n{}",
        disagreements.join("\n")
    );

    // Spelled out, so the reference cannot drift with the search.
    let (at_commit, _) = search(&rt, &app, Some(&sha), "needle_fn").unwrap();
    let paths: Vec<&str> = at_commit.iter().map(|h| h.path.as_str()).collect();
    for counted in [
        "-dash.rs",
        "crlf.rs",
        "dir:colon/x.rs",
        "docs/with space.md",
        "forced.bin",
        "late_nul.txt",
        "named.txt",
        "no_newline.rs",
        "scripts/run.sh",
        "src/lib.rs",
        "src/other.rs",
        "deleted.rs",
    ] {
        assert!(paths.contains(&counted), "{counted} missing from {paths:?}");
    }
    for never in [
        "blob.bin",
        "data.dat",
        "code.gen",
        "link.rs",
        "vendor/acme-lib/inside.rs",
        "untracked.rs",
        "Cargo.lock",
    ] {
        assert!(!paths.contains(&never), "{never} must not count: {paths:?}");
    }
    let (in_tree, _) = search(&rt, &app, None, "needle_fn").unwrap();
    let tree_paths: Vec<&str> = in_tree.iter().map(|h| h.path.as_str()).collect();
    assert!(!tree_paths.contains(&"deleted.rs"), "{tree_paths:?}");
    assert!(!tree_paths.contains(&"untracked.rs"), "{tree_paths:?}");
    assert!(
        !tree_paths.iter().any(|p| p.starts_with("vendor/")),
        "{tree_paths:?}"
    );
    assert!(in_tree
        .iter()
        .any(|h| h.path == "src/other.rs" && h.text == "fn edited() { needle_fn(); needle_fn }"));
}

/// A search run from a folder inside the repository covers that folder only, as git does.
#[test]
#[serial_test::serial(process_env)]
fn a_search_from_a_folder_inside_the_repository_is_the_one_git_grep_makes() {
    if skipped_without_git("a_search_from_a_folder_inside_the_repository_is_the_one_git_grep_makes")
    {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (app, sha) = git_fixture(tmp.path());
    let rt = runtime();
    let inner = app.join("src");
    for at in [Some(sha.as_str()), None] {
        let want = reference(&inner, at, "needle_fn");
        assert!(!want.0.is_empty());
        assert_eq!(search(&rt, &inner, at, "needle_fn"), Ok(want), "{at:?}");
    }
}

/// The search starts no process: the references come from gitoxide.
#[test]
#[serial_test::serial(process_env)]
fn the_search_starts_no_git_process() {
    if skipped_without_git("the_search_starts_no_git_process") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (app, sha) = git_fixture(tmp.path());
    let rt = runtime();
    let before = crate::workspace::test_seams::commands_built();
    assert!(search(&rt, &app, Some(&sha), "needle_fn").is_ok());
    assert!(search(&rt, &app, None, "needle_fn").is_ok());
    assert_eq!(crate::workspace::test_seams::commands_built(), before);
}

#[test]
fn the_references_are_searched_with_no_git_on_path() {
    if delegated_to_empty_path_child(
        "onboard::symbol_refs::search_tests::the_references_are_searched_with_no_git_on_path",
    ) {
        return;
    }
    assert_no_git_on_path();
    let tmp = tempfile::TempDir::new().unwrap();
    let remote = tmp.path().join("remote.git");
    let commit = gix_remote_with_files(
        &remote,
        &[
            (
                "src/lib.rs",
                "pub fn needle_fn() {}\nfn longer() { needle_fn_x(); }\n",
            ),
            ("docs/with space.md", "uses needle_fn\n"),
            ("blob.bin", "needle_fn\u{0}\n"),
        ],
    )
    .to_string();
    let url = serve_smart_http(remote, 200);
    let rt = runtime();
    let clone = tmp.path().join("acme-app");
    rt.block_on(crate::client_source::remote::clone_full_from(
        &url, "acme/app", &clone, "",
    ))
    .unwrap();
    write(&clone, "src/lib.rs", b"fn edited() { needle_fn(); }\n");

    let at_commit = search(&rt, &clone, Some(&commit), "needle_fn").unwrap();
    assert_eq!(
        at_commit,
        (
            vec![
                Hit {
                    path: "docs/with space.md".into(),
                    line: 1,
                    text: "uses needle_fn".into()
                },
                Hit {
                    path: "src/lib.rs".into(),
                    line: 1,
                    text: "pub fn needle_fn() {}".into()
                },
            ],
            false
        )
    );
    let in_tree = search(&rt, &clone, None, "needle_fn").unwrap();
    assert_eq!(in_tree.0.len(), 2);
    assert_eq!(in_tree.0[1].text, "fn edited() { needle_fn(); }");

    // Not a repository: the search could not run, which is never an empty list.
    let plain = tmp.path().join("plain");
    write(&plain, "a.rs", b"needle_fn\n");
    for at in [Some(commit.as_str()), None] {
        assert_eq!(
            search(&rt, &plain, at, "needle_fn"),
            Err(FindingContextOutcome::SearchFailed)
        );
    }
}
