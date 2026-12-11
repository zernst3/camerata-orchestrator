//! #791: the importer search, one test per import form of each language it covers, and the
//! limit, the note and the widened read set built from it.

use std::collections::{BTreeMap, HashSet};

use super::*;

fn repo(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

fn changed(paths: &[&str]) -> HashSet<String> {
    paths.iter().map(|p| p.to_string()).collect()
}

/// The importer paths the search found, sorted.
fn found(current: &[(&str, &str)], changed_paths: &[&str]) -> Vec<String> {
    direct_importers(&repo(current), &changed(changed_paths))
        .importers
        .into_iter()
        .map(|i| i.path)
        .collect()
}

// ── Rust ────────────────────────────────────────────────────────────────────────────────────

#[test]
fn rust_use_crate_item_is_an_importer() {
    let current = [
        ("src/lib.rs", "pub mod billing;\npub mod report;\n"),
        ("src/billing.rs", "pub struct Invoice;\n"),
        (
            "src/report.rs",
            "use crate::billing::Invoice;\npub fn r(_: Invoice) {}\n",
        ),
    ];
    assert_eq!(found(&current, &["src/billing.rs"]), ["src/report.rs"]);
}

#[test]
fn rust_use_crate_module_by_name_is_an_importer() {
    let current = [
        ("src/billing.rs", "pub struct Invoice;\n"),
        (
            "src/report.rs",
            "use crate::billing;\npub fn r(_: billing::Invoice) {}\n",
        ),
    ];
    assert_eq!(found(&current, &["src/billing.rs"]), ["src/report.rs"]);
}

#[test]
fn rust_use_super_and_self_are_importers() {
    let current = [
        (
            "src/billing/mod.rs",
            "mod tax;\nmod invoice;\nuse self::tax::rate;\n",
        ),
        ("src/billing/tax.rs", "pub fn rate() -> u32 { 20 }\n"),
        ("src/billing/invoice.rs", "use super::{tax, Total};\n"),
        ("src/billing/credit.rs", "use super::tax::rate;\n"),
    ];
    assert_eq!(
        found(&current, &["src/billing/tax.rs"]),
        [
            "src/billing/credit.rs",
            "src/billing/invoice.rs",
            "src/billing/mod.rs"
        ]
    );
}

#[test]
fn rust_an_external_crate_or_an_unchanged_module_is_not_an_import_of_the_changed_file() {
    let current = [
        ("src/billing.rs", "pub struct Invoice;\n"),
        ("src/money.rs", "pub struct Money;\n"),
        (
            "src/report.rs",
            "use serde::Deserialize;\nuse crate::money::Money;\n",
        ),
    ];
    assert!(found(&current, &["src/billing.rs"]).is_empty());
}

// ── TypeScript and JavaScript ───────────────────────────────────────────────────────────────

#[test]
fn typescript_named_default_and_namespace_imports_are_importers() {
    let current = [
        (
            "src/money.ts",
            "export const total = 1;\nexport default total;\n",
        ),
        ("src/a.ts", "import { total } from './money';\n"),
        ("src/b.ts", "import total from './money';\n"),
        ("src/c/d.tsx", "import * as money from '../money';\n"),
    ];
    assert_eq!(
        found(&current, &["src/money.ts"]),
        ["src/a.ts", "src/b.ts", "src/c/d.tsx"]
    );
}

#[test]
fn typescript_re_export_side_effect_and_type_only_imports_are_importers() {
    let current = [
        ("src/money.ts", "export type Money = number;\n"),
        ("src/index.ts", "export * from './money';\n"),
        ("src/setup.ts", "import './money';\n"),
        ("src/types.ts", "import type { Money } from './money';\n"),
    ];
    assert_eq!(
        found(&current, &["src/money.ts"]),
        ["src/index.ts", "src/setup.ts", "src/types.ts"]
    );
}

#[test]
fn typescript_a_folder_index_and_a_tsconfig_alias_resolve() {
    let current = [
        (
            "tsconfig.json",
            r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@/*": ["src/*"]}}}"#,
        ),
        ("src/money/index.ts", "export const total = 1;\n"),
        ("src/pages/cart.ts", "import { total } from '@/money';\n"),
        (
            "src/pages/checkout.ts",
            "import { total } from '../money';\n",
        ),
    ];
    assert_eq!(
        found(&current, &["src/money/index.ts"]),
        ["src/pages/cart.ts", "src/pages/checkout.ts"]
    );
}

#[test]
fn javascript_dynamic_import_and_require_are_importers() {
    let current = [
        ("lib/money.js", "module.exports = { total: 1 };\n"),
        ("lib/cart.js", "const money = require('./money');\n"),
        ("lib/lazy.mjs", "const m = await import('./money.js');\n"),
    ];
    assert_eq!(
        found(&current, &["lib/money.js"]),
        ["lib/cart.js", "lib/lazy.mjs"]
    );
}

#[test]
fn ecma_an_npm_package_of_the_same_name_is_not_the_changed_file() {
    let current = [
        ("src/react.ts", "export const x = 1;\n"),
        ("src/app.ts", "import React from 'react';\n"),
    ];
    assert!(found(&current, &["src/react.ts"]).is_empty());
}

// ── Python ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn python_relative_imports_are_importers() {
    let current = [
        ("shop/__init__.py", ""),
        ("shop/money.py", "def total():\n    return 1\n"),
        ("shop/cart.py", "from .money import total\n"),
        ("shop/orders.py", "from . import money\n"),
        ("shop/api/__init__.py", ""),
        ("shop/api/views.py", "from ..money import total\n"),
    ];
    assert_eq!(
        found(&current, &["shop/money.py"]),
        ["shop/api/views.py", "shop/cart.py", "shop/orders.py"]
    );
}

#[test]
fn python_absolute_imports_are_importers() {
    let current = [
        ("shop/__init__.py", ""),
        ("shop/money.py", "def total():\n    return 1\n"),
        ("jobs/nightly.py", "import shop.money\n"),
        ("jobs/weekly.py", "from shop.money import total\n"),
        ("jobs/monthly.py", "from shop import money\n"),
    ];
    assert_eq!(
        found(&current, &["shop/money.py"]),
        ["jobs/monthly.py", "jobs/nightly.py", "jobs/weekly.py"]
    );
}

#[test]
fn python_an_import_two_files_could_match_is_not_guessed() {
    let current = [
        ("shop/money.py", "x = 1\n"),
        ("legacy/money.py", "x = 2\n"),
        ("jobs/nightly.py", "import money\n"),
    ];
    assert!(found(&current, &["shop/money.py"]).is_empty());
}

// ── what the search counts ──────────────────────────────────────────────────────────────────

#[test]
fn a_changed_file_is_never_its_own_importer_and_the_search_is_one_step() {
    let current = [
        ("src/a.ts", "export const a = 1;\n"),
        (
            "src/b.ts",
            "import { a } from './a';\nexport const b = a;\n",
        ),
        ("src/c.ts", "import { b } from './b';\n"),
        ("src/d.ts", "import { a } from './a';\n"),
    ];
    // b and d import a; c imports only b. d changed too, so it is read as changed, not as an
    // importer.
    assert_eq!(found(&current, &["src/a.ts", "src/d.ts"]), ["src/b.ts"]);
}

#[test]
fn a_file_that_still_imports_a_removed_file_is_an_importer() {
    let current = [("src/cart.ts", "import { total } from './money';\n")];
    assert_eq!(found(&current, &["src/money.ts"]), ["src/cart.ts"]);
}

#[test]
fn each_importer_names_the_changed_files_it_imports_and_its_counted_lines() {
    let current = [
        ("src/a.ts", "export const a = 1;\n"),
        ("src/b.ts", "export const b = 1;\n"),
        (
            "src/c.ts",
            "import { a } from './a';\n\nimport { b } from './b';\nexport const c = a + b;\n",
        ),
    ];
    let search = direct_importers(&repo(&current), &changed(&["src/b.ts", "src/a.ts"]));
    assert_eq!(
        search.importers,
        [Importer {
            path: "src/c.ts".to_string(),
            lines: 3,
            imports: vec!["src/a.ts".to_string(), "src/b.ts".to_string()],
        }]
    );
    assert_eq!(search.lines(), 3);
}

#[test]
fn a_changed_file_in_a_language_the_search_does_not_cover_is_counted() {
    let current = [
        ("cmd/main.go", "package main\n"),
        ("src/Money.java", "class Money {}\n"),
        ("README.md", "# shop\n"),
        ("src/a.ts", "export const a = 1;\n"),
    ];
    let search = direct_importers(
        &repo(&current),
        &changed(&["cmd/main.go", "src/Money.java", "README.md", "src/a.ts"]),
    );
    assert_eq!(search.uncovered_changed, 2, "Go and Java, not the README");
    assert!(search.importers.is_empty());
}

// ── the limit, the note and the read set ────────────────────────────────────────────────────

fn search_of(n: usize, lines_each: usize) -> ImporterSearch {
    ImporterSearch {
        importers: (0..n)
            .map(|i| Importer {
                path: format!("src/f{i}.ts"),
                lines: lines_each,
                imports: vec!["src/a.ts".to_string()],
            })
            .collect(),
        uncovered_changed: 0,
        unread_manifests: Vec::new(),
    }
}

#[test]
fn the_limit_counts_every_repository_and_refuses_past_it() {
    let mut all = BTreeMap::new();
    all.insert("acme/app".to_string(), search_of(30, 1));
    all.insert("acme/web".to_string(), search_of(20, 1));
    assert_eq!(within_limit(&all, 50), Ok(()));
    let refused = within_limit(&all, 49).expect_err("50 is over 49");
    assert_eq!(
        refused,
        "Not started: 50 files import a changed file, more than the Importer files limit of 49 \
         (Settings, This project, Limits). Raise the limit, or untick Also read files that \
         import a changed file."
    );
}

#[test]
fn the_note_names_what_was_also_read_or_that_the_search_found_nothing_more() {
    assert_eq!(
        repo_note("acme/app", &search_of(3, 40)),
        format!(
            "acme/app: also read 3 files that import a changed file (120 lines), because Also \
             read files that import a changed file was ticked. {NOT_FOLLOWED_SENTENCE}"
        )
    );
    assert_eq!(
        repo_note("acme/app", &search_of(1, 1)),
        format!(
            "acme/app: also read 1 file that imports a changed file (1 line), because Also read \
             files that import a changed file was ticked. {NOT_FOLLOWED_SENTENCE}"
        )
    );
    // The search can miss an importer (see NOT_FOLLOWED_SENTENCE), so the zero case says what
    // the search found, never that no such file exists.
    assert_eq!(
        repo_note("acme/app", &ImporterSearch::default()),
        format!(
            "acme/app: the search found no file that did not change and imports a changed file, \
             so nothing more was read. {NOT_FOLLOWED_SENTENCE}"
        )
    );
    let mut uncovered = search_of(2, 5);
    uncovered.uncovered_changed = 4;
    assert_eq!(
        repo_note("acme/app", &uncovered),
        format!(
            "acme/app: also read 2 files that import a changed file (10 lines), because Also \
             read files that import a changed file was ticked. The importers of 4 changed files \
             were not looked for: the search reads imports in Rust, TypeScript, JavaScript and \
             Python files only. {NOT_FOLLOWED_SENTENCE}"
        )
    );
}

#[test]
fn the_note_names_the_manifests_the_search_could_not_read_a_few_by_path() {
    let unread = |paths: &[&str]| -> Vec<resolver::UnreadManifest> {
        paths
            .iter()
            .map(|p| resolver::UnreadManifest {
                path: p.to_string(),
                reason: resolver::DOES_NOT_PARSE,
            })
            .collect()
    };
    let mut search = ImporterSearch {
        unread_manifests: unread(&["a/Cargo.toml"]),
        ..ImporterSearch::default()
    };
    assert_eq!(
        repo_note("acme/app", &search),
        format!(
            "acme/app: the search found no file that did not change and imports a changed file, \
             so nothing more was read. 1 file that defines names imports use could not be read, \
             so imports through its names were not followed: a/Cargo.toml (does not parse). \
             {NOT_FOLLOWED_SENTENCE}"
        )
    );
    search.unread_manifests = unread(&["a", "b", "c", "d", "e", "f", "g"]);
    let note = repo_note("acme/app", &search);
    assert!(
        note.contains(
            " 7 files that define names imports use could not be read, so imports through those \
             names were not followed: a (does not parse), b (does not parse), c (does not \
             parse), d (does not parse), e (does not parse) and 2 more. The search follows"
        ),
        "{note}"
    );
}

/// The words every ticked note ends with: what the search does not follow.
const NOT_FOLLOWED_SENTENCE: &str =
    "The search follows imports inside one crate or package: Rust crate::, self:: and \
     super:: paths; TypeScript and JavaScript relative paths and tsconfig.json aliases, \
     extends included; Python imports that exactly one file matches. It follows an import \
     through another crate's or package's name when the name leads to one file the \
     inspection reads: a Rust crate that the importing crate's Cargo.toml lists with a \
     path, or an npm, pnpm or yarn workspace package. An import through a name that leads \
     outside the repository, to a built file or to more than one file is not followed, and \
     neither is a Python import more than one file could match. An import through a name \
     defined in a manifest the inspection does not read or cannot parse is not followed \
     either.";

#[test]
fn rust_a_crate_name_the_importing_crate_does_not_declare_is_not_followed_and_the_note_says_so() {
    // A Cargo workspace: crate b uses crate a by its package name but does not list it in its
    // Cargo.toml, so the name is not one b can use for a (#1003: a registry crate of that name,
    // or a build error). The search finds no importer, and the note must say what it does not
    // follow rather than claim that no file imports the changed one.
    let current = [
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/a\", \"crates/b\"]\n",
        ),
        ("crates/a/Cargo.toml", "[package]\nname = \"a\"\n"),
        ("crates/a/src/lib.rs", "pub mod money;\n"),
        ("crates/a/src/money.rs", "pub fn total() -> u32 { 0 }\n"),
        ("crates/b/Cargo.toml", "[package]\nname = \"b\"\n"),
        (
            "crates/b/src/cart.rs",
            "use a::money::total;\npub fn cart() -> u32 { total() }\n",
        ),
    ];
    let search = direct_importers(&repo(&current), &changed(&["crates/a/src/money.rs"]));
    assert!(search.importers.is_empty(), "{:?}", search.importers);
    let note = repo_note("acme/app", &search);
    assert!(
        note.starts_with("acme/app: the search found no file"),
        "the zero case says what the search found: {note}"
    );
    assert!(
        note.contains(
            "An import through a name that leads outside the repository, to a built file or to \
             more than one file is not followed"
        ),
        "the note states the gap: {note}"
    );
}

#[test]
fn the_read_set_is_the_changed_files_plus_their_importers() {
    let read = widened(&changed(&["src/a.ts"]), &search_of(2, 1));
    let mut read: Vec<&str> = read.iter().map(String::as_str).collect();
    read.sort_unstable();
    assert_eq!(read, ["src/a.ts", "src/f0.ts", "src/f1.ts"]);
}
