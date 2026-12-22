//! The browser rule read through the file walk (#945): `camerata-check` and the write-time gate
//! collect files by the rule's globs, so the rule asks for the `package.json` and the HTML
//! entries above each JavaScript or TypeScript file through
//! [`ArchChecker::extra_interest_paths`]. Without them a call in a Vite app's `src/` reads as
//! Not assessed where the full scan, which hands the rule every file, reads it as a Defect.
//! Made-up repos only (`acme-*`); every key is a fake.

use std::path::Path;

use super::*;
use crate::arch_check_runner::{add_named_files, collect_interest_files, NativeArchCheckRunner};
use crate::arch_checker::ViolationGrade;
use crate::extract::highlight_budget::HighlightBudget;
use camerata_core::{CheckRunner, Role, RuleId};

/// A browser fetch to a model host with an auth header, in a file whose path alone says nothing
/// about where it runs (`src/lib/`, not `src/components/`).
const CALL: &str = "export const ask = (k: string) =>\n\
  fetch(\"https://api.openai.com/v1/chat/completions\", { headers: { Authorization: \"acme-demo-key\" } });\n";

const VITE_MANIFEST: &str =
    "{\"name\": \"acme-kiosk\", \"devDependencies\": {\"vite\": \"5.0.0\"}}";

const HTML_ENTRY: &str = "<!doctype html><div id=\"root\"></div>\
<script type=\"module\" src=\"/src/main.ts\"></script>\n";

fn write(root: &Path, files: &[(&str, &str)]) {
    for (rel, body) in files {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().expect("a file has a folder")).expect("mkdir");
        std::fs::write(path, body).expect("write");
    }
}

/// A Vite app in `apps/kiosk/` of a monorepo: its manifest and HTML entry are not JavaScript.
fn vite_monorepo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    write(
        dir.path(),
        &[
            (
                "package.json",
                "{\"name\": \"acme-monorepo\", \"private\": true}",
            ),
            ("apps/kiosk/package.json", VITE_MANIFEST),
            ("apps/kiosk/index.html", HTML_ENTRY),
            (
                "apps/kiosk/src/main.ts",
                "import { ask } from \"./lib/ask\";\nask(\"k\");\n",
            ),
            ("apps/kiosk/src/lib/ask.ts", CALL),
        ],
    );
    dir
}

/// Every file under `root`, the way the full scan hands the repository to the rule.
fn every_file(root: &Path) -> Vec<(String, String)> {
    collect_interest_files(root, &["**/*"])
}

/// What the rule reads through the walk: its globs, then the paths it asks for.
fn walked_files(root: &Path) -> Vec<(String, String)> {
    let mut files = collect_interest_files(root, BrowserProviderChecker.interest_globs());
    add_named_files(root, &[&BrowserProviderChecker], &mut files);
    files
}

fn rows(files: &[(String, String)]) -> Vec<(ViolationGrade, String, usize)> {
    let mut out: Vec<_> = BrowserProviderChecker
        .check(&RepoView {
            spec: "acme/acme-kiosk",
            files,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        })
        .into_iter()
        .map(|v| (v.grade, v.file, v.line))
        .collect();
    out.sort_by(|a, b| (&a.1, a.2).cmp(&(&b.1, b.2)));
    out
}

fn files(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

#[test]
fn the_rule_asks_for_the_manifest_and_html_entries_above_each_file_it_reads() {
    let wanted = BrowserProviderChecker.extra_interest_paths(&files(&[
        ("apps/kiosk/src/lib/ask.ts", CALL),
        ("tools/seed.mjs", "console.log(1);\n"),
    ]));
    assert_eq!(
        wanted,
        [
            "apps/index.html",
            "apps/kiosk/index.html",
            "apps/kiosk/package.json",
            "apps/kiosk/public/index.html",
            "apps/kiosk/src/index.html",
            "apps/kiosk/src/lib/index.html",
            "apps/kiosk/src/lib/package.json",
            "apps/kiosk/src/lib/public/index.html",
            "apps/kiosk/src/package.json",
            "apps/kiosk/src/public/index.html",
            "apps/package.json",
            "apps/public/index.html",
            "index.html",
            "package.json",
            "public/index.html",
            "tools/index.html",
            "tools/package.json",
            "tools/public/index.html",
        ]
    );
}

#[test]
fn a_path_the_walk_already_collected_is_not_asked_for_again() {
    let wanted = BrowserProviderChecker.extra_interest_paths(&files(&[
        ("src/ask.ts", CALL),
        ("package.json", VITE_MANIFEST),
        ("index.html", HTML_ENTRY),
    ]));
    assert_eq!(
        wanted,
        [
            "public/index.html",
            "src/index.html",
            "src/package.json",
            "src/public/index.html"
        ]
    );
}

/// A repository with no file the rule could report on needs no manifest: `check` reads
/// nothing then, so the walk reads nothing more.
#[test]
fn a_repository_with_nothing_worth_reading_asks_for_nothing() {
    let wanted = BrowserProviderChecker.extra_interest_paths(&files(&[(
        "src/main.ts",
        "export const add = (a: number, b: number) => a + b;\n",
    )]));
    assert!(wanted.is_empty(), "{wanted:?}");
}

/// Vendored and built files are never read by the rule, so they ask for nothing either.
#[test]
fn a_vendored_file_asks_for_nothing() {
    let wanted = BrowserProviderChecker
        .extra_interest_paths(&files(&[("node_modules/acme-sdk/index.js", CALL)]));
    assert!(wanted.is_empty(), "{wanted:?}");
}

#[test]
fn the_walk_reads_a_call_in_a_vite_app_as_the_full_scan_does() {
    let dir = vite_monorepo();
    let scan = rows(&every_file(dir.path()));
    assert_eq!(
        scan,
        [(
            ViolationGrade::Defect,
            "apps/kiosk/src/lib/ask.ts".to_string(),
            2
        )],
        "the full scan reads the Vite app's src/ as browser code"
    );
    assert_eq!(rows(&walked_files(dir.path())), scan);
}

/// The twin: without the HTML entry the package is not a single-page app (a Vite plugin or a
/// library), so both readings leave the call Not assessed, and still agree.
#[test]
fn without_the_html_entry_the_walk_and_the_scan_agree_it_is_not_assessed() {
    let dir = vite_monorepo();
    std::fs::remove_file(dir.path().join("apps/kiosk/index.html")).expect("remove");
    let scan = rows(&every_file(dir.path()));
    assert_eq!(
        scan,
        [(
            ViolationGrade::NotAssessed,
            "apps/kiosk/src/lib/ask.ts".to_string(),
            2
        )]
    );
    assert_eq!(rows(&walked_files(dir.path())), scan);
}

/// A Create React App entry sits in `public/`: the walk reaches it too.
#[test]
fn the_walk_reads_a_create_react_app_entry_in_public() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(
        dir.path(),
        &[
            (
                "package.json",
                "{\"dependencies\": {\"react-scripts\": \"5.0.1\"}}",
            ),
            ("public/index.html", "<div id=\"root\"></div>\n"),
            ("src/lib/ask.ts", CALL),
        ],
    );
    let scan = rows(&every_file(dir.path()));
    assert_eq!(
        scan,
        [(ViolationGrade::Defect, "src/lib/ask.ts".to_string(), 2)]
    );
    assert_eq!(rows(&walked_files(dir.path())), scan);
}

#[tokio::test]
async fn the_write_time_gate_bounces_a_call_in_a_vite_app() {
    let dir = vite_monorepo();
    let role = Role {
        name: "Test".to_string(),
        rule_subset: vec![RuleId(RULE_BROWSER_PROVIDER_CALLS.to_string())],
        allowed_paths: vec![],
    };
    // The gate's own 250 ms is not this test's subject (#1009): read within an unhurried budget.
    let outcome = NativeArchCheckRunner::with_budget(HighlightBudget::unhurried())
        .check(&role, dir.path())
        .await
        .expect("the gate runs");
    assert_eq!(
        outcome.violated,
        vec![RuleId(RULE_BROWSER_PROVIDER_CALLS.to_string())],
        "{outcome:?}"
    );
}

/// A `public` folder that is a symlink to a folder outside the repository is never read through:
/// the walk does not follow it, so the rule's request for `public/index.html` is skipped and the
/// walk and the scan agree that nothing shows where the code runs.
#[cfg(unix)]
#[test]
fn an_html_entry_behind_a_symlinked_folder_is_not_read() {
    let outer = tempfile::tempdir().expect("tempdir");
    let root = outer.path().join("acme-shop");
    let elsewhere = outer.path().join("elsewhere");
    write(
        &root,
        &[
            (
                "package.json",
                "{\"name\": \"acme-shop\", \"dependencies\": {\"react-scripts\": \"5.0.1\"}}",
            ),
            ("src/lib/ask.ts", CALL),
        ],
    );
    write(&elsewhere, &[("index.html", "<div id=\"root\"></div>\n")]);
    std::os::unix::fs::symlink(&elsewhere, root.join("public")).expect("symlink");

    let walked = walked_files(&root);
    assert!(
        walked.iter().all(|(path, _)| path != "public/index.html"),
        "{walked:?}"
    );
    let scan = rows(&every_file(&root));
    assert_eq!(
        scan,
        [(ViolationGrade::NotAssessed, "src/lib/ask.ts".to_string(), 2)]
    );
    assert_eq!(rows(&walked), scan);
}
