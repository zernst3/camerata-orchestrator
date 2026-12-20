#![allow(clippy::unwrap_used)]
//! END-TO-END (#996 item 3, owner ruling): well-known text files with no extension count as docs.
//! One fixed list, matched on the file name with case ignored: LICENSE, LICENCE, COPYING, NOTICE,
//! AUTHORS, CONTRIBUTORS, CHANGELOG and README. A repo with `LICENSE` and `NOTICE` shows them under
//! docs in `camerata count`, and not under File type not recognized; an extensionless file not on
//! the list (a script named `run`) stays under File type not recognized. Every repo is a made-up
//! fixture in a temp folder.

use std::path::Path;

use camerata_server::onboard::count::count_repo;
use camerata_server::onboard::scope::ScanScope;

const SPEC: &str = "acme/app";
const UNRECOGNIZED: &str = "File type not recognized";

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn git(dest: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(camerata_server::test_git::DETERMINISTIC_GIT)
        .current_dir(dest)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (rel, body) in [
        ("src/app.ts", "export const a = 1;\n"),
        (
            "LICENSE",
            "Acme Example License\n\nPermission is granted to read this made-up text.\n",
        ),
        (
            "NOTICE",
            "Acme App\nThis product includes made-up software.\n",
        ),
        ("run", "#!/bin/sh\necho start\n"),
    ] {
        write(root, rel, body);
    }
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["config", "user.email", "docs-e2e@example.test"]);
    git(root, &["config", "user.name", "Docs E2E"]);
    git(root, &["add", "-f", "."]);
    git(root, &["commit", "-q", "-m", "fixture"]);
    dir
}

fn unrecognized(count: &camerata_server::onboard::count::RepoCount) -> Vec<&str> {
    count
        .not_read
        .iter()
        .filter(|g| g.reason == UNRECOGNIZED)
        .flat_map(|g| g.files.iter().map(|f| f.path.as_str()))
        .collect()
}

#[test]
fn license_and_notice_are_counted_as_docs_and_not_as_a_file_type_not_recognized() {
    let dir = fixture();
    let count = count_repo(dir.path(), &ScanScope::none().for_repo(SPEC)).unwrap();
    let docs = count
        .other_by_kind
        .iter()
        .find(|k| k.kind == "docs")
        .map(|k| (k.files, k.lines));
    assert_eq!(docs, Some((2, 4)), "{:?}", count.other_by_kind);
    let listed = unrecognized(&count);
    assert!(!listed.contains(&"LICENSE"), "{listed:?}");
    assert!(!listed.contains(&"NOTICE"), "{listed:?}");
    assert_eq!(count.total_files, 3, "src/app.ts, LICENSE and NOTICE");
    let json = serde_json::to_value(&count).unwrap();
    let tallied: Vec<&str> = json["unclassified_types"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["extension"].as_str().unwrap())
        .collect();
    assert_eq!(tallied, ["run"], "{json}");
}

/// The twin: an extensionless file that is not on the list keeps today's treatment.
#[test]
fn an_extensionless_script_not_on_the_list_stays_a_file_type_not_recognized() {
    let dir = fixture();
    let count = count_repo(dir.path(), &ScanScope::none().for_repo(SPEC)).unwrap();
    assert_eq!(unrecognized(&count), ["run"]);
    let text = count.to_text();
    assert!(
        text.contains("not read, File type not recognized (1 file, by type: 1 run): run\n"),
        "{text}"
    );
}
