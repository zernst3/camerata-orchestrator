//! #1003: the importer search follows an import through a workspace crate's name (Rust) or a
//! workspace package's name (npm, pnpm and yarn), and a `tsconfig.json` alias inherited through
//! `extends`, one step only and only to a file of the repository. Every case that cannot be
//! resolved to exactly one file is not followed: the search never guesses.

use std::collections::HashSet;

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

// ── Rust: a workspace crate by its name ─────────────────────────────────────────────────────

const WORKSPACE: (&str, &str) = (
    "Cargo.toml",
    "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\nacme-ledger = { path = \
     \"crates/ledger\" }\n",
);
const MONEY_CRATE: (&str, &str) = ("crates/money/Cargo.toml", "[package]\nname = \"money\"\n");
const MONEY_LIB: (&str, &str) = (
    "crates/money/src/lib.rs",
    "pub mod rates;\npub struct Invoice;\n",
);
const MONEY_RATES: (&str, &str) = ("crates/money/src/rates.rs", "pub fn rate() -> u32 { 20 }\n");

#[test]
fn rust_a_crate_named_through_a_path_dependency_is_followed() {
    let current = [
        WORKSPACE,
        MONEY_CRATE,
        MONEY_LIB,
        MONEY_RATES,
        (
            "crates/cart/Cargo.toml",
            "[package]\nname = \"cart\"\n\n[dependencies]\nmoney = { path = \"../money\" }\n",
        ),
        (
            "crates/cart/src/lib.rs",
            "pub mod total;\npub mod report;\n",
        ),
        (
            "crates/cart/src/total.rs",
            "use money::rates::rate;\npub fn t() -> u32 { rate() }\n",
        ),
        // The module imported by its own name, as `use crate::billing;` is.
        (
            "crates/cart/src/report.rs",
            "use money::{rates, Invoice};\n",
        ),
        ("crates/cart/src/other.rs", "use money::Invoice;\n"),
    ];
    assert_eq!(
        found(&current, &["crates/money/src/rates.rs"]),
        ["crates/cart/src/report.rs", "crates/cart/src/total.rs"]
    );
}

#[test]
fn rust_an_item_of_the_crate_root_imports_its_lib_file_and_a_module_path_does_not() {
    let current = [
        MONEY_CRATE,
        MONEY_LIB,
        MONEY_RATES,
        (
            "crates/cart/Cargo.toml",
            "[package]\nname = \"cart\"\n\n[dev-dependencies]\nmoney = { path = \"../money\" }\n",
        ),
        ("crates/cart/src/a.rs", "use money::Invoice;\n"),
        ("crates/cart/src/b.rs", "use money::*;\n"),
        ("crates/cart/src/c.rs", "use money::rates::rate;\n"),
        ("crates/cart/src/d.rs", "extern crate money;\n"),
    ];
    assert_eq!(
        found(&current, &["crates/money/src/lib.rs"]),
        [
            "crates/cart/src/a.rs",
            "crates/cart/src/b.rs",
            "crates/cart/src/d.rs"
        ]
    );
}

#[test]
fn rust_a_workspace_dependency_a_renamed_dependency_and_a_lib_name_are_followed() {
    let current = [
        WORKSPACE,
        (
            "crates/ledger/Cargo.toml",
            "[package]\nname = \"acme-ledger\"\n\n[lib]\nname = \"books\"\n",
        ),
        ("crates/ledger/src/lib.rs", "pub mod entry;\n"),
        ("crates/ledger/src/entry.rs", "pub struct Entry;\n"),
        MONEY_CRATE,
        MONEY_LIB,
        MONEY_RATES,
        (
            "crates/cart/Cargo.toml",
            "[package]\nname = \"cart\"\n\n[dependencies]\nacme-ledger = { workspace = true \
             }\ncash = { package = \"money\", path = \"../money\" }\n",
        ),
        // Not renamed: the crate is named in code by its [lib] name.
        ("crates/cart/src/post.rs", "use books::entry::Entry;\n"),
        // Renamed: the crate is named in code by the dependency's key.
        ("crates/cart/src/pay.rs", "use cash::rates::rate;\n"),
        // The package names themselves are not names the code can use here.
        (
            "crates/cart/src/wrong.rs",
            "use acme_ledger::entry::Entry;\nuse money::rates::rate;\n",
        ),
    ];
    assert_eq!(
        found(
            &current,
            &["crates/ledger/src/entry.rs", "crates/money/src/rates.rs"]
        ),
        ["crates/cart/src/pay.rs", "crates/cart/src/post.rs"]
    );
}

#[test]
fn rust_an_integration_test_names_its_own_crate() {
    let current = [
        MONEY_CRATE,
        MONEY_LIB,
        MONEY_RATES,
        ("crates/money/tests/rates.rs", "use money::rates::rate;\n"),
        ("crates/money/src/main.rs", "use money::rates;\n"),
        // Inside the library its own name is not in scope: this is an external crate.
        ("crates/money/src/fees.rs", "use money::rates::rate;\n"),
    ];
    assert_eq!(
        found(&current, &["crates/money/src/rates.rs"]),
        ["crates/money/src/main.rs", "crates/money/tests/rates.rs"]
    );
}

#[test]
fn rust_a_crate_name_that_does_not_resolve_to_a_repository_crate_is_not_followed() {
    let current = [
        WORKSPACE,
        MONEY_CRATE,
        MONEY_LIB,
        MONEY_RATES,
        // A registry crate that shares the member's name is not the member.
        (
            "crates/cart/Cargo.toml",
            "[package]\nname = \"cart\"\n\n[dependencies]\nmoney = \"1\"\n",
        ),
        ("crates/cart/src/total.rs", "use money::rates::rate;\n"),
        // No dependency declared at all.
        ("crates/shop/Cargo.toml", "[package]\nname = \"shop\"\n"),
        ("crates/shop/src/total.rs", "use money::rates::rate;\n"),
        // A path whose Cargo.toml the inspection does not read.
        (
            "crates/web/Cargo.toml",
            "[package]\nname = \"web\"\n\n[dependencies]\nmoney = { path = \"../../vendor/money\" \
             }\n",
        ),
        ("crates/web/src/total.rs", "use money::rates::rate;\n"),
        // The name of a different package than the path holds.
        (
            "crates/api/Cargo.toml",
            "[package]\nname = \"api\"\n\n[dependencies]\nmoney = { package = \"cash\", path = \
             \"../money\" }\n",
        ),
        ("crates/api/src/total.rs", "use money::rates::rate;\n"),
    ];
    assert!(found(&current, &["crates/money/src/rates.rs"]).is_empty());
}

#[test]
fn rust_a_name_two_dependencies_claim_differently_is_not_followed() {
    // On one target the name is the repository's crate, on another a registry crate: which one a
    // build uses depends on the target, so the search does not pick.
    let current = [
        MONEY_CRATE,
        MONEY_LIB,
        MONEY_RATES,
        (
            "crates/cart/Cargo.toml",
            "[package]\nname = \"cart\"\n\n[dependencies]\nmoney = { path = \"../money\" \
             }\n\n[target.'cfg(windows)'.dependencies]\nmoney = \"1\"\n",
        ),
        ("crates/cart/src/total.rs", "use money::rates::rate;\n"),
    ];
    assert!(found(&current, &["crates/money/src/rates.rs"]).is_empty());
}

// ── npm, pnpm and yarn: a workspace package by its name ─────────────────────────────────────

const NPM_ROOT: (&str, &str) = (
    "package.json",
    r#"{"name": "acme", "private": true, "workspaces": ["packages/*", "!packages/legacy"]}"#,
);

#[test]
fn npm_a_workspace_package_imported_by_its_name_reads_its_main_file() {
    let current = [
        NPM_ROOT,
        (
            "packages/money/package.json",
            r#"{"name": "@acme/money", "main": "./src/index.ts"}"#,
        ),
        ("packages/money/src/index.ts", "export const total = 1;\n"),
        ("packages/web/package.json", r#"{"name": "@acme/web"}"#),
        (
            "packages/web/src/cart.ts",
            "import { total } from '@acme/money';\n",
        ),
        (
            "packages/web/src/lazy.js",
            "const m = require('@acme/money');\n",
        ),
        // A file at the workspace root reaches the package by its name too.
        ("scripts/seed.ts", "import { total } from '@acme/money';\n"),
        // Not the package: a registry package whose name merely starts the same way.
        (
            "packages/web/src/other.ts",
            "import x from '@acme/money-utils';\n",
        ),
    ];
    assert_eq!(
        found(&current, &["packages/money/src/index.ts"]),
        [
            "packages/web/src/cart.ts",
            "packages/web/src/lazy.js",
            "scripts/seed.ts"
        ]
    );
}

#[test]
fn npm_exports_conditions_subpaths_and_patterns_are_followed() {
    let current = [
        NPM_ROOT,
        (
            "packages/money/package.json",
            r#"{"name": "@acme/money", "main": "./dist/index.js", "exports": {
                ".": {"types": "./src/index.ts", "import": "./dist/index.mjs", "require": "./dist/index.cjs"},
                "./rates": "./src/rates.ts",
                "./utils/*": "./src/utils/*.ts"
            }}"#,
        ),
        ("packages/money/src/index.ts", "export const total = 1;\n"),
        ("packages/money/src/rates.ts", "export const rate = 1;\n"),
        (
            "packages/money/src/utils/round.ts",
            "export const round = 1;\n",
        ),
        (
            "packages/web/src/a.ts",
            "import { total } from '@acme/money';\n",
        ),
        (
            "packages/web/src/b.ts",
            "import { rate } from '@acme/money/rates';\n",
        ),
        (
            "packages/web/src/c.ts",
            "import { round } from '@acme/money/utils/round';\n",
        ),
        // Not exported: Node refuses it, so it is not followed.
        (
            "packages/web/src/d.ts",
            "import { rate } from '@acme/money/src/rates';\n",
        ),
    ];
    assert_eq!(
        found(
            &current,
            &[
                "packages/money/src/index.ts",
                "packages/money/src/rates.ts",
                "packages/money/src/utils/round.ts"
            ]
        ),
        [
            "packages/web/src/a.ts",
            "packages/web/src/b.ts",
            "packages/web/src/c.ts"
        ]
    );
}

#[test]
fn npm_a_package_without_exports_resolves_its_module_entry_and_its_files_by_path() {
    let current = [
        NPM_ROOT,
        (
            "packages/money/package.json",
            r#"{"name": "money", "module": "lib/index"}"#,
        ),
        ("packages/money/lib/index.js", "export const total = 1;\n"),
        ("packages/money/lib/rates.js", "export const rate = 1;\n"),
        ("packages/web/src/a.ts", "import { total } from 'money';\n"),
        (
            "packages/web/src/b.ts",
            "import { rate } from 'money/lib/rates';\n",
        ),
    ];
    assert_eq!(
        found(
            &current,
            &["packages/money/lib/index.js", "packages/money/lib/rates.js"]
        ),
        ["packages/web/src/a.ts", "packages/web/src/b.ts"]
    );
}

#[test]
fn pnpm_and_yarn_workspace_lists_are_read() {
    let pnpm = [
        (
            "pnpm-workspace.yaml",
            "# the apps and the libraries\npackages:\n  - 'apps/*'\n  - \"libs/**\"\n",
        ),
        (
            "libs/core/money/package.json",
            r#"{"name": "@acme/money", "main": "index.js"}"#,
        ),
        ("libs/core/money/index.js", "export const total = 1;\n"),
        (
            "apps/web/src/cart.ts",
            "import { total } from '@acme/money';\n",
        ),
    ];
    assert_eq!(
        found(&pnpm, &["libs/core/money/index.js"]),
        ["apps/web/src/cart.ts"]
    );
    let yarn = [
        (
            "package.json",
            r#"{"private": true, "workspaces": {"packages": ["libs/*"], "nohoist": []}}"#,
        ),
        ("libs/money/package.json", r#"{"name": "@acme/money"}"#),
        ("libs/money/index.ts", "export const total = 1;\n"),
        ("apps/web/cart.ts", "import { total } from '@acme/money';\n"),
    ];
    assert_eq!(found(&yarn, &["libs/money/index.ts"]), ["apps/web/cart.ts"]);
}

#[test]
fn npm_a_package_name_that_does_not_resolve_to_exactly_one_file_is_not_followed() {
    let current = [
        NPM_ROOT,
        // The entry is a built file the inspection does not read.
        (
            "packages/built/package.json",
            r#"{"name": "built", "main": "dist/index.js"}"#,
        ),
        ("packages/built/src/index.ts", "export const x = 1;\n"),
        // Two entries, two different files: which one the importer gets depends on its tool.
        (
            "packages/dual/package.json",
            r#"{"name": "dual", "main": "src/index.cjs", "module": "src/index.mjs"}"#,
        ),
        ("packages/dual/src/index.cjs", "module.exports = {};\n"),
        ("packages/dual/src/index.mjs", "export {};\n"),
        // Excluded from the workspace by a `!` pattern.
        (
            "packages/legacy/package.json",
            r#"{"name": "legacy", "main": "index.js"}"#,
        ),
        ("packages/legacy/index.js", "export {};\n"),
        // Outside every workspace pattern.
        (
            "tools/lint/package.json",
            r#"{"name": "lint", "main": "index.js"}"#,
        ),
        ("tools/lint/index.js", "export {};\n"),
        // Two members claim one name.
        (
            "packages/twin-a/package.json",
            r#"{"name": "twin", "main": "index.js"}"#,
        ),
        ("packages/twin-a/index.js", "export {};\n"),
        (
            "packages/twin-b/package.json",
            r#"{"name": "twin", "main": "index.js"}"#,
        ),
        ("packages/twin-b/index.js", "export {};\n"),
        (
            "packages/web/src/app.ts",
            "import 'built';\nimport 'dual';\nimport 'legacy';\nimport 'lint';\nimport 'twin';\n",
        ),
    ];
    assert!(found(
        &current,
        &[
            "packages/built/src/index.ts",
            "packages/dual/src/index.cjs",
            "packages/dual/src/index.mjs",
            "packages/legacy/index.js",
            "tools/lint/index.js",
            "packages/twin-a/index.js",
            "packages/twin-b/index.js",
        ]
    )
    .is_empty());
}

#[test]
fn a_file_outside_the_workspace_does_not_reach_its_packages_by_name() {
    let current = [
        (
            "web/package.json",
            r#"{"private": true, "workspaces": ["packages/*"]}"#,
        ),
        (
            "web/packages/money/package.json",
            r#"{"name": "money", "main": "index.js"}"#,
        ),
        ("web/packages/money/index.js", "export {};\n"),
        ("mobile/src/app.ts", "import 'money';\n"),
    ];
    assert!(found(&current, &["web/packages/money/index.js"]).is_empty());
}

// ── tsconfig.json: an alias inherited through extends ───────────────────────────────────────

#[test]
fn typescript_an_alias_inherited_through_extends_is_followed() {
    let current = [
        (
            "tsconfig.base.json",
            r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@money/*": ["packages/money/src/*"]}}}"#,
        ),
        (
            "packages/web/tsconfig.json",
            r#"{"extends": "../../tsconfig.base.json", "compilerOptions": {"strict": true}}"#,
        ),
        (
            "packages/api/tsconfig.json",
            r#"{"extends": ["./tsconfig.strict", "../../tsconfig.base.json"]}"#,
        ),
        (
            "packages/api/tsconfig.strict.json",
            r#"{"compilerOptions": {"strict": true}}"#,
        ),
        ("packages/money/src/rates.ts", "export const rate = 1;\n"),
        (
            "packages/web/src/cart.ts",
            "import { rate } from '@money/rates';\n",
        ),
        (
            "packages/api/src/quote.ts",
            "import { rate } from '@money/rates';\n",
        ),
        // A config extended from a registry package is not read: not followed.
        (
            "packages/cli/tsconfig.json",
            r#"{"extends": "@acme-registry/tsconfig/base.json"}"#,
        ),
        (
            "packages/cli/src/main.ts",
            "import { rate } from '@money/rates';\n",
        ),
    ];
    assert_eq!(
        found(&current, &["packages/money/src/rates.ts"]),
        ["packages/api/src/quote.ts", "packages/web/src/cart.ts"]
    );
}

#[test]
fn typescript_an_extends_chain_with_a_config_the_search_cannot_read_resolves_nothing() {
    // The registry config comes after the base and could replace its paths: the alias is not
    // guessed from the part of the chain that was read.
    let current = [
        (
            "tsconfig.base.json",
            r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@money/*": ["packages/money/src/*"]}}}"#,
        ),
        (
            "packages/web/tsconfig.json",
            r#"{"extends": ["../../tsconfig.base.json", "@acme-registry/tsconfig/base.json"]}"#,
        ),
        ("packages/money/src/rates.ts", "export const rate = 1;\n"),
        (
            "packages/web/src/cart.ts",
            "import { rate } from '@money/rates';\n",
        ),
    ];
    assert!(found(&current, &["packages/money/src/rates.ts"]).is_empty());
}

#[test]
fn typescript_a_nearer_alias_wins_over_a_workspace_package_of_the_same_name() {
    let current = [
        NPM_ROOT,
        (
            "packages/money/package.json",
            r#"{"name": "@acme/money", "main": "src/index.ts"}"#,
        ),
        ("packages/money/src/index.ts", "export const total = 1;\n"),
        (
            "packages/web/tsconfig.json",
            r#"{"compilerOptions": {"paths": {"@acme/money": ["./src/money-stub.ts"]}}}"#,
        ),
        (
            "packages/web/src/money-stub.ts",
            "export const total = 0;\n",
        ),
        (
            "packages/web/src/cart.ts",
            "import { total } from '@acme/money';\n",
        ),
    ];
    assert!(found(&current, &["packages/money/src/index.ts"]).is_empty());
    assert_eq!(
        found(&current, &["packages/web/src/money-stub.ts"]),
        ["packages/web/src/cart.ts"]
    );
}

// ── a manifest the search cannot read is named in the note (#1003 round 1) ──────────────────

/// The note the search adds for `current` with `changed_paths` changed.
fn note_of(current: &[(&str, &str)], changed_paths: &[&str]) -> String {
    repo_note(
        "acme/app",
        &direct_importers(&repo(current), &changed(changed_paths)),
    )
}

#[test]
fn rust_a_dependency_crate_whose_cargo_toml_does_not_parse_is_named_in_the_note() {
    let current = [
        ("crates/money/Cargo.toml", "[package\nname = \"money\"\n"),
        MONEY_LIB,
        MONEY_RATES,
        (
            "crates/cart/Cargo.toml",
            "[package]\nname = \"cart\"\n\n[dependencies]\nmoney = { path = \"../money\" }\n",
        ),
        ("crates/cart/src/lib.rs", "pub mod total;\n"),
        ("crates/cart/src/total.rs", "use money::rates::rate;\n"),
    ];
    assert!(found(&current, &["crates/money/src/rates.rs"]).is_empty());
    let note = note_of(&current, &["crates/money/src/rates.rs"]);
    assert!(
        note.contains(
            " 1 file that defines names imports use could not be read, so imports through its \
             names were not followed: crates/money/Cargo.toml (does not parse). The search \
             follows"
        ),
        "{note}"
    );
}

#[test]
fn npm_a_workspace_root_package_json_with_a_trailing_comma_is_named_in_the_note() {
    let current = [
        (
            "package.json",
            "{\"private\": true, \"workspaces\": [\"packages/*\"],}\n",
        ),
        (
            "packages/money/package.json",
            r#"{"name": "@acme/money", "main": "src/index.ts"}"#,
        ),
        ("packages/money/src/index.ts", "export const total = 1;\n"),
        (
            "packages/web/src/cart.ts",
            "import { total } from '@acme/money';\n",
        ),
    ];
    assert!(found(&current, &["packages/money/src/index.ts"]).is_empty());
    let note = note_of(&current, &["packages/money/src/index.ts"]);
    assert!(
        note.contains(
            "could not be read, so imports through its names were not followed: package.json \
             (comments or trailing commas are not read)."
        ),
        "{note}"
    );
}

#[test]
fn pnpm_a_workspace_list_in_a_form_the_search_does_not_read_is_named_in_the_note() {
    let current = [
        ("package.json", r#"{"name": "acme", "private": true}"#),
        ("pnpm-workspace.yaml", "packages: [\n  'packages/*',\n]\n"),
        (
            "packages/money/package.json",
            r#"{"name": "@acme/money", "main": "src/index.ts"}"#,
        ),
        ("packages/money/src/index.ts", "export const total = 1;\n"),
        (
            "packages/web/src/cart.ts",
            "import { total } from '@acme/money';\n",
        ),
    ];
    assert!(found(&current, &["packages/money/src/index.ts"]).is_empty());
    let note = note_of(&current, &["packages/money/src/index.ts"]);
    assert!(
        note.contains("not followed: pnpm-workspace.yaml (packages list not read)."),
        "{note}"
    );
}

/// A base config every package extends, with a comment `tsc --init` would write, and the
/// importer that reaches `packages/money` through the alias it sets.
const COMMENTED_BASE: (&str, &str) = (
    "tsconfig.base.json",
    "{\n  // shared by every package\n  \"compilerOptions\": {\"baseUrl\": \".\", \"paths\": \
     {\"@money/*\": [\"packages/money/src/*\",]}},\n}\n",
);

#[test]
fn typescript_an_alias_from_a_commented_base_config_is_followed() {
    // `tsc --init` writes comments, so a commented base config every package extends is the
    // common monorepo layout (#1066).
    let current = [
        COMMENTED_BASE,
        (
            "packages/web/tsconfig.json",
            r#"{"extends": "../../tsconfig.base.json"}"#,
        ),
        ("packages/money/src/rates.ts", "export const rate = 1;\n"),
        (
            "packages/web/src/cart.ts",
            "import { rate } from '@money/rates';\n",
        ),
    ];
    assert_eq!(
        found(&current, &["packages/money/src/rates.ts"]),
        ["packages/web/src/cart.ts"]
    );
}

#[test]
fn typescript_a_plain_base_config_is_followed_the_same_way() {
    // The twin: the same layout with a plain base config finds the same importer.
    let current = [
        (
            "tsconfig.base.json",
            r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@money/*": ["packages/money/src/*"]}}}"#,
        ),
        (
            "packages/web/tsconfig.json",
            r#"{"extends": "../../tsconfig.base.json"}"#,
        ),
        ("packages/money/src/rates.ts", "export const rate = 1;\n"),
        (
            "packages/web/src/cart.ts",
            "import { rate } from '@money/rates';\n",
        ),
    ];
    assert_eq!(
        found(&current, &["packages/money/src/rates.ts"]),
        ["packages/web/src/cart.ts"]
    );
}

#[test]
fn typescript_a_commented_tsconfig_is_no_longer_named_in_the_note() {
    let current = [
        COMMENTED_BASE,
        (
            "packages/web/tsconfig.json",
            "{\n  /* the base */\n  \"extends\": \"../../tsconfig.base.json\",\n}\n",
        ),
        ("packages/money/src/rates.ts", "export const rate = 1;\n"),
        (
            "packages/web/src/cart.ts",
            "import { rate } from '@money/rates';\n",
        ),
    ];
    assert_eq!(
        found(&current, &["packages/money/src/rates.ts"]),
        ["packages/web/src/cart.ts"]
    );
    let note = note_of(&current, &["packages/money/src/rates.ts"]);
    assert!(!note.contains("could not be read"), "{note}");
    assert!(!note.contains("comments or trailing commas"), "{note}");
}

#[test]
fn typescript_a_broken_tsconfig_is_still_named_and_a_commented_base_after_it_is_not_guessed() {
    // The broken config stays named ("does not parse"); the commented one beside it is read
    // and so is not named. A chain through the broken one resolves nothing.
    let current = [
        COMMENTED_BASE,
        (
            "packages/web/tsconfig.json",
            r#"{"extends": ["../../tsconfig.base.json", "./tsconfig.broken.json"]}"#,
        ),
        (
            "packages/web/tsconfig.broken.json",
            "{\n  // never closed\n  \"compilerOptions\": \n",
        ),
        ("packages/money/src/rates.ts", "export const rate = 1;\n"),
        (
            "packages/web/src/cart.ts",
            "import { rate } from '@money/rates';\n",
        ),
    ];
    assert!(found(&current, &["packages/money/src/rates.ts"]).is_empty());
    let note = note_of(&current, &["packages/money/src/rates.ts"]);
    assert!(
        note.contains("not followed: packages/web/tsconfig.broken.json (does not parse)."),
        "{note}"
    );
    assert!(!note.contains("tsconfig.base.json"), "{note}");
    assert!(!note.contains("comments or trailing commas"), "{note}");
}

#[test]
fn typescript_a_tsconfig_json_with_comments_is_read_and_a_broken_one_is_named_in_the_note() {
    let current = [
        (
            "packages/web/tsconfig.json",
            "{\n  /* aliases */\n  \"compilerOptions\": {\"paths\": {\"@money/*\": \
             [\"../money/src/*\"]}},\n}\n",
        ),
        ("packages/api/tsconfig.json", "{\"compilerOptions\": \n"),
        ("packages/money/src/rates.ts", "export const rate = 1;\n"),
        (
            "packages/web/src/cart.ts",
            "import { rate } from '@money/rates';\n",
        ),
    ];
    assert_eq!(
        found(&current, &["packages/money/src/rates.ts"]),
        ["packages/web/src/cart.ts"]
    );
    let note = note_of(&current, &["packages/money/src/rates.ts"]);
    assert!(
        note.contains("not followed: packages/api/tsconfig.json (does not parse)."),
        "{note}"
    );
    assert!(!note.contains("packages/web/tsconfig.json"), "{note}");
}

#[test]
fn typescript_a_tsconfig_of_the_wrong_shape_is_named_as_not_parsing_not_as_comments() {
    // Valid JSON once its trailing commas are gone, but `paths` is not a map: `tsc` and the
    // graph do not read it, so the note says it does not parse, never that comments are the
    // reason (they are read).
    let current = [
        (
            "packages/web/tsconfig.json",
            "{\"compilerOptions\": {\"paths\": 5,},}\n",
        ),
        ("packages/money/src/rates.ts", "export const rate = 1;\n"),
        (
            "packages/web/src/cart.ts",
            "import { rate } from '@money/rates';\n",
        ),
    ];
    assert!(found(&current, &["packages/money/src/rates.ts"]).is_empty());
    let note = note_of(&current, &["packages/money/src/rates.ts"]);
    assert!(
        note.contains("not followed: packages/web/tsconfig.json (does not parse)."),
        "{note}"
    );
    assert!(!note.contains("comments or trailing commas"), "{note}");
}

#[test]
fn manifests_that_parse_are_never_named_in_the_note() {
    // A pnpm file without a packages list, a registry `extends` and a workspace without a
    // package are all read: none is a file the search could not read.
    let current = [
        WORKSPACE,
        MONEY_CRATE,
        MONEY_LIB,
        MONEY_RATES,
        ("package.json", r#"{"name": "acme", "private": true}"#),
        ("pnpm-workspace.yaml", "catalog:\n  react: ^18.0.0\n"),
        (
            "tsconfig.json",
            r#"{"extends": "@acme-registry/tsconfig/base.json"}"#,
        ),
        ("web/src/cart.ts", "export const cart = 1;\n"),
    ];
    let note = note_of(&current, &["crates/money/src/rates.rs"]);
    assert!(!note.contains("could not be read"), "{note}");
}
