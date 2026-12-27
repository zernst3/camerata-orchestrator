//! Made-up repositories: which files are named for the reviewer, and which stay unnamed.

use super::*;
use crate::onboard::files::read_local_repo_files;
use crate::onboard::scope::{RepoScope, ScanScope};
use std::path::Path;

/// Every lockfile name the walk leaves out, one way or the other.
const LOCKFILES_LEFT_OUT: [&str; 35] = [
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "packages.lock.json",
    "Cargo.lock",
    "composer.lock",
    "Gemfile.lock",
    "poetry.lock",
    "Pipfile.lock",
    "go.sum",
    "bun.lock",
    "deno.lock",
    "flake.lock",
    "uv.lock",
    "pdm.lock",
    "pixi.lock",
    "bun.lockb",
    "Podfile.lock",
    "Package.resolved",
    "Cartfile.resolved",
    "pubspec.lock",
    "mix.lock",
    "rebar.lock",
    "gradle.lockfile",
    "buildscript-gradle.lockfile",
    "paket.lock",
    "Chart.lock",
    "shard.lock",
    "stack.yaml.lock",
    "cabal.project.freeze",
    "conan.lock",
    "renv.lock",
    "devbox.lock",
    "gems.locked",
];

fn write(root: &Path, path: &str, text: &str) {
    let to = root.join(path);
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::write(to, text).unwrap();
}

fn repo(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "src/a.ts", "export const a = 1;\n");
    for (path, text) in files {
        write(dir.path(), path, text);
    }
    dir
}

fn names(root: &Path, scope: &RepoScope, operator_dirs: &[String]) -> LeftOutNames {
    let extracted = read_local_repo_files(root, scope).unwrap();
    LeftOutNames::with_dirs(&extracted, operator_dirs)
}

fn text_of(files: &[(&str, &str)]) -> String {
    names(repo(files).path(), &RepoScope::none(), &[]).text()
}

/// The names under the kind `name`.
fn under(text: &str, name: &str) -> Vec<String> {
    text.lines()
        .skip_while(|l| !l.starts_with(name))
        .skip(1)
        .take_while(|l| l.starts_with("  "))
        .map(|l| l.trim().to_string())
        .collect()
}

#[test]
fn every_lockfile_is_named_by_its_path_and_nothing_of_its_content_is() {
    for name in LOCKFILES_LEFT_OUT {
        let path = format!("web/{name}");
        let text = text_of(&[(&path, "{\"marker-of-the-content\": 1}\n")]);
        assert!(text.starts_with(LEAD), "{text}");
        assert_eq!(under(&text, "Lockfiles (1):"), [path], "{text}");
        assert_eq!(text.matches(name).count(), 1, "named once: {text}");
        assert!(!text.contains("marker-of-the-content"), "{text}");
    }
}

/// So a lockfile the walk learns to leave out is named too.
#[test]
fn the_list_of_these_tests_holds_every_lockfile_the_walk_knows() {
    let known = files::all_lockfile_names();
    assert_eq!(known, LOCKFILES_LEFT_OUT);
}

#[test]
fn a_repository_that_shows_all_it_holds_gets_no_text() {
    let dir = repo(&[("package.json", "{}\n")]);
    assert!(names(dir.path(), &RepoScope::none(), &[]).is_empty());
}

#[test]
fn a_repository_with_no_lockfile_says_nothing_about_lockfiles() {
    let text = text_of(&[("logo.png", "x")]);
    assert_eq!(
        under(&text, "Images, fonts and other binary files (1):"),
        ["logo.png"]
    );
    assert!(!text.to_lowercase().contains("lockfile"), "{text}");
}

#[test]
fn the_other_files_left_out_are_named_by_kind() {
    let large = "x = 1\n".repeat(300_000);
    let text = text_of(&[
        ("src/api.ts", "// @generated\nexport const b = 1;\n"),
        ("src/app.min.js", "let a=1;\n"),
        ("data/big.py", &large),
        ("notes.zzz", "a\n"),
        ("dist/main.js", "let a = 1;\n"),
        ("dist/deep/other.js", "let a = 1;\n"),
        ("dist/package-lock.json", "{}\n"),
    ]);
    assert_eq!(
        under(&text, "Files that a tool wrote (2):"),
        ["src/api.ts", "src/app.min.js"],
        "{text}"
    );
    assert_eq!(
        under(&text, "Files that are too large to read (1):"),
        ["data/big.py"],
        "{text}"
    );
    assert_eq!(
        under(&text, "Files of a type this review does not read (1):"),
        ["notes.zzz"],
        "{text}"
    );
    assert!(!text.contains("Lockfiles"), "{text}");
}

/// A folder of build output or packages is one line, however much is in it.
#[test]
fn a_folder_that_is_never_read_is_named_once() {
    let extracted = ExtractedRepo {
        excluded_noise_paths: vec![
            "web/dist/a.js".into(),
            "web/dist/b/c.js".into(),
            "vendor/x.go".into(),
        ],
        ..read_local_repo_files(repo(&[]).path(), &RepoScope::none()).unwrap()
    };
    let text = LeftOutNames::with_dirs(&extracted, &[]).text();
    assert_eq!(
        under(
            &text,
            "Folders with installed packages, build output or files of a tool (2):"
        ),
        ["vendor/", "web/dist/"],
        "{text}"
    );
}

#[test]
fn what_is_excluded_by_agreement_is_never_named() {
    let dir = repo(&[
        ("legacy/package-lock.json", "{}\n"),
        ("legacy/notes.zzz", "a\n"),
        ("legacy/old.ts", "let a = 1;\n"),
        ("web/package-lock.json", "{}\n"),
    ]);
    let scope = ScanScope::from_patterns(&["app/legacy/**".to_string()]).unwrap();
    let text = names(dir.path(), &scope.for_repo("app"), &[]).text();
    assert!(!text.contains("legacy"), "{text}");
    assert_eq!(under(&text, "Lockfiles (1):"), ["web/package-lock.json"]);
}

#[test]
fn a_folder_the_operator_left_out_is_never_named() {
    let extracted = ExtractedRepo {
        excluded_noise_paths: vec!["private/a.ts".into(), "dist/a.js".into()],
        ..read_local_repo_files(repo(&[]).path(), &RepoScope::none()).unwrap()
    };
    let text = LeftOutNames::with_dirs(&extracted, &["private".to_string()]).text();
    assert!(!text.contains("private"), "{text}");
    assert!(text.contains("  dist/\n"), "{text}");
}

#[test]
fn camerata_s_own_files_and_the_names_the_room_keeps_are_never_named() {
    let dir = repo(&[
        (".camerata-cache.zzz", "a\n"),
        ("_Camerata/notes.zzz", "a\n"),
    ]);
    assert!(names(dir.path(), &RepoScope::none(), &[]).is_empty());
}

#[test]
fn past_the_cap_the_rest_is_a_count() {
    let paths: Vec<String> = (0..250).map(|i| format!("p{i:03}/yarn.lock")).collect();
    let kind = Kind::of(LOCKFILES, paths.iter().map(String::as_str), MAX_LOCKFILES);
    let text = LeftOutNames { kinds: vec![kind] }.text();
    assert_eq!(text.matches("yarn.lock").count(), 200);
    assert!(text.contains("Lockfiles (250):"), "{text}");
    assert!(text.ends_with("  and 50 more, not named here\n"), "{text}");
}

/// The same cleaning as the text of a file, on one line, and a name too long is only counted.
#[test]
fn a_name_carries_no_secret_and_starts_no_line_of_its_own() {
    let token = format!("ghp_{}", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8");
    let long = "y".repeat(600);
    let paths = [
        format!("old/{token}/yarn.lock"),
        "two\nlines/yarn.lock".to_string(),
        long.clone(),
    ];
    let kind = Kind::of(LOCKFILES, paths.iter().map(String::as_str), MAX_LOCKFILES);
    let text = LeftOutNames { kinds: vec![kind] }.text();
    assert!(!text.contains(&token), "{text}");
    assert!(text.contains("  two lines/yarn.lock\n"), "{text}");
    assert!(!text.contains(&long), "{text}");
    assert!(text.contains("and 1 more, not named here"), "{text}");
}

#[test]
fn a_rescan_names_the_files_that_did_not_change() {
    let file = |p: &str| (p.to_string(), String::new());
    let all = [file("a.ts"), file("b.ts"), file("c.ts")];
    let names = LeftOutNames::default().and_unchanged(&all, &all[1..2]);
    assert_eq!(
        under(&names.text(), UNCHANGED),
        ["a.ts", "c.ts"],
        "{}",
        names.text()
    );
    assert!(LeftOutNames::default().and_unchanged(&all, &all).is_empty());
}
