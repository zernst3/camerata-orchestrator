//! The scope read from `Pipfile.lock`, `composer.lock` and `poetry.lock` (#692 follow-up).
//! Small hand-written fixtures under synthetic names (acme-*), read offline.
//!
//! Only what a tool-written lockfile showed is read: `Pipfile.lock` `default` entries and
//! Poetry's `groups = ["main"]`. Pipfile `develop` entries, any other Pipfile top-level section,
//! any other Poetry group value and every `composer.lock` stay unknown until a tool-written file
//! shows them. `pnpm-lock.yaml` and `bun.lock` stay unknown too.

use super::*;

const PIPFILE_LOCK: &str = r#"{
    "_meta": { "pipfile-spec": 6 },
    "default": {
        "acme-web": { "hashes": ["sha256:aa"], "version": "==2.6.1" },
        "Acme_Shared.Lib": { "hashes": ["sha256:bb"], "version": "==1.0.0" }
    },
    "develop": {
        "acme-lint": { "hashes": ["sha256:cc"], "version": "==3.1.0" },
        "acme-shared-lib": { "hashes": ["sha256:bb"], "version": "==1.0.0" }
    }
}"#;

#[test]
fn a_pipfile_develop_package_is_unknown() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "Pipfile.lock", PIPFILE_LOCK);
    let f = settled(
        dir.path(),
        advisory("Pipfile.lock", "acme-lint@3.1.0", "high", "GHSA-pf-1"),
    );
    // No `develop` entry was seen in a Pipfile-written lockfile, so it stays unknown.
    assert_eq!(scope_of(&f), "unknown");
    assert_eq!(f.severity, "high");
    assert!(!f.detail.contains("Dependency scope"), "{}", f.detail);
    assert!(!f.detail.contains(NOT_LOWERED_SENTENCE), "{}", f.detail);
}

#[test]
fn a_pipfile_default_package_is_production() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "Pipfile.lock", PIPFILE_LOCK);
    let f = settled(
        dir.path(),
        advisory("Pipfile.lock", "acme-web@2.6.1", "high", "GHSA-pf-2"),
    );
    assert_eq!(scope_of(&f), "production");
    assert_eq!(f.severity, "high");
}

#[test]
fn a_pipfile_package_in_both_sections_is_production_under_any_spelling_of_its_name() {
    // The `default` entry proves it ships; the unknown `develop` entry does not undo that.
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "Pipfile.lock", PIPFILE_LOCK);
    for coord in [
        "acme-shared-lib@1.0.0",
        "Acme_Shared.Lib@1.0.0",
        "ACME-SHARED-LIB@1.0.0",
    ] {
        let f = settled(
            dir.path(),
            advisory("Pipfile.lock", coord, "high", "GHSA-pf-3"),
        );
        assert_eq!(scope_of(&f), "production", "{coord}");
    }
}

#[test]
fn a_pipfile_name_in_another_top_level_section_is_unknown() {
    // A section other than `_meta`, `default` and `develop` was not seen, so a name in one is
    // unknown even when `default` also lists it under another spelling (`Acme_Web` here).
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "Pipfile.lock",
        r#"{
            "_meta": { "pipfile-spec": 6 },
            "default": {
                "acme-web": { "version": "==2.6.1" }
            },
            "develop": {},
            "custom": {
                "Acme_Web": { "version": "==2.6.1" },
                "acme-other": { "version": "==1.0.0" }
            }
        }"#,
    );
    for coord in ["acme-web@2.6.1", "acme-other@1.0.0"] {
        let f = settled(
            dir.path(),
            advisory("Pipfile.lock", coord, "high", "GHSA-pf-7"),
        );
        assert_eq!(scope_of(&f), "unknown", "{coord}");
        assert_eq!(f.severity, "high", "{coord}");
    }
}

#[test]
fn a_pipfile_without_both_sections_or_a_package_it_does_not_list_is_unknown() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "Pipfile.lock",
        r#"{ "develop": { "acme-lint": { "version": "==3.1.0" } } }"#,
    );
    let f = settled(
        dir.path(),
        advisory("Pipfile.lock", "acme-lint@3.1.0", "high", "GHSA-pf-4"),
    );
    // A file missing `default` is a shape no tool-written file showed, so nothing is claimed.
    assert_eq!(scope_of(&f), "unknown");
    write(dir.path(), "Pipfile.lock", PIPFILE_LOCK);
    for coord in ["acme-unlisted@1.0.0", "acme-lint@9.9.9"] {
        let f = settled(
            dir.path(),
            advisory("Pipfile.lock", coord, "high", "GHSA-pf-5"),
        );
        assert_eq!(scope_of(&f), "unknown", "{coord}");
        assert_eq!(f.severity, "high");
    }
}

#[test]
fn a_pipfile_with_a_pinned_default_entry_and_no_develop_is_unknown() {
    // Every tool-written file seen had both `default` and `develop` as objects; a file without
    // `develop` is a shape not seen, so it claims nothing.
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "Pipfile.lock",
        r#"{ "default": { "acme-web": { "version": "==2.6.1" } } }"#,
    );
    let f = settled(
        dir.path(),
        advisory("Pipfile.lock", "acme-web@2.6.1", "high", "GHSA-pf-8"),
    );
    assert_eq!(scope_of(&f), "unknown");
    assert_eq!(f.severity, "high");
}

#[test]
fn a_pipfile_whose_develop_is_not_an_object_is_unknown() {
    // A `develop` that is not an object (a list here) is a shape not seen, so it claims nothing.
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "Pipfile.lock",
        r#"{ "default": { "acme-web": { "version": "==2.6.1" } }, "develop": [] }"#,
    );
    let f = settled(
        dir.path(),
        advisory("Pipfile.lock", "acme-web@2.6.1", "high", "GHSA-pf-9"),
    );
    assert_eq!(scope_of(&f), "unknown");
    assert_eq!(f.severity, "high");
}

#[test]
fn a_pipfile_develop_entry_with_no_pinned_version_is_unknown() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "Pipfile.lock",
        r#"{ "default": {}, "develop": { "acme-git": { "git": "https://example.invalid/x.git", "ref": "abc" } } }"#,
    );
    let f = settled(
        dir.path(),
        advisory("Pipfile.lock", "acme-git@1.0.0", "high", "GHSA-pf-6"),
    );
    assert_eq!(scope_of(&f), "unknown");
}

const COMPOSER_LOCK: &str = r#"{
    "content-hash": "00000000000000000000000000000000",
    "packages": [
        { "name": "acme/web", "version": "v2.6.1" },
        { "name": "acme/shared", "version": "1.0.0" }
    ],
    "packages-dev": [
        { "name": "acme/lint", "version": "3.1.0" },
        { "name": "Acme/Shared", "version": "1.0.0" }
    ]
}"#;

#[test]
fn a_composer_packages_dev_entry_is_unknown() {
    // No Composer-written lockfile was seen, so `packages-dev` gives no scope.
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "composer.lock", COMPOSER_LOCK);
    let f = settled(
        dir.path(),
        advisory("composer.lock", "acme/lint@3.1.0", "high", "GHSA-cp-1"),
    );
    assert_eq!(scope_of(&f), "unknown");
    assert_eq!(f.severity, "high");
    assert!(!f.detail.contains("Dependency scope"), "{}", f.detail);
    assert!(!f.detail.contains(NOT_LOWERED_SENTENCE), "{}", f.detail);
}

#[test]
fn a_composer_packages_entry_is_unknown_with_or_without_the_v_prefix() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "composer.lock", COMPOSER_LOCK);
    for coord in ["acme/web@v2.6.1", "acme/web@2.6.1"] {
        let f = settled(
            dir.path(),
            advisory("composer.lock", coord, "high", "GHSA-cp-2"),
        );
        assert_eq!(scope_of(&f), "unknown", "{coord}");
    }
}

#[test]
fn a_composer_package_in_both_lists_is_unknown() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "composer.lock", COMPOSER_LOCK);
    let f = settled(
        dir.path(),
        advisory("composer.lock", "acme/shared@1.0.0", "high", "GHSA-cp-3"),
    );
    assert_eq!(scope_of(&f), "unknown");
}

#[test]
fn a_composer_lockfile_missing_either_list_or_a_listed_package_is_unknown() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "composer.lock",
        r#"{ "packages-dev": [ { "name": "acme/lint", "version": "3.1.0" } ] }"#,
    );
    let f = settled(
        dir.path(),
        advisory("composer.lock", "acme/lint@3.1.0", "high", "GHSA-cp-4"),
    );
    assert_eq!(scope_of(&f), "unknown");
    write(dir.path(), "composer.lock", COMPOSER_LOCK);
    let f = settled(
        dir.path(),
        advisory("composer.lock", "acme/other@1.0.0", "high", "GHSA-cp-5"),
    );
    assert_eq!(scope_of(&f), "unknown");
}

const POETRY_LOCK: &str = r#"# This file is automatically @generated by Poetry 2.2.1 and should not be changed by hand.

[[package]]
name = "acme-web"
version = "2.6.1"
groups = ["main"]

[[package]]
name = "acme-lint"
version = "3.1.0"
groups = ["dev"]

[[package]]
name = "acme-shared"
version = "1.0.0"
groups = ["main", "dev"]

[[package]]
name = "acme-docs"
version = "0.4.0"
groups = ["docs"]

[metadata]
lock-version = "2.1"
"#;

#[test]
fn a_poetry_dev_group_package_is_unknown() {
    // No Poetry-written lockfile with a development group was seen, so it stays unknown.
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "poetry.lock", POETRY_LOCK);
    let f = settled(
        dir.path(),
        advisory("poetry.lock", "acme-lint@3.1.0", "high", "GHSA-po-1"),
    );
    assert_eq!(scope_of(&f), "unknown");
    assert_eq!(f.severity, "high");
    assert!(!f.detail.contains("Dependency scope"), "{}", f.detail);
    assert!(!f.detail.contains(NOT_LOWERED_SENTENCE), "{}", f.detail);
}

#[test]
fn a_poetry_main_group_package_is_production() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "poetry.lock", POETRY_LOCK);
    let f = settled(
        dir.path(),
        advisory("poetry.lock", "acme-web@2.6.1", "high", "GHSA-po-2"),
    );
    assert_eq!(scope_of(&f), "production");
}

#[test]
fn a_poetry_package_in_main_and_another_group_is_unknown() {
    // Only `groups = ["main"]` was seen, never `main` beside another group.
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "poetry.lock", POETRY_LOCK);
    let f = settled(
        dir.path(),
        advisory("poetry.lock", "acme-shared@1.0.0", "high", "GHSA-po-2b"),
    );
    assert_eq!(scope_of(&f), "unknown");
    assert_eq!(f.severity, "high");
}

#[test]
fn a_poetry_group_that_is_not_main_or_dev_stays_unknown() {
    // Only `groups = ["main"]` was seen in a Poetry-written lockfile.
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "poetry.lock", POETRY_LOCK);
    let f = settled(
        dir.path(),
        advisory("poetry.lock", "acme-docs@0.4.0", "high", "GHSA-po-3"),
    );
    assert_eq!(scope_of(&f), "unknown");
    assert_eq!(f.severity, "high");
}

#[test]
fn a_poetry_lock_without_groups_keeps_unknown_scope() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "poetry.lock",
        r#"[[package]]
name = "acme-lint"
version = "3.1.0"
optional = false

[[package]]
name = "acme-web"
version = "2.6.1"
groups = []

[[package]]
name = "acme-odd"
version = "1.0.0"
groups = "dev"

[metadata]
lock-version = "2.0"
"#,
    );
    for coord in ["acme-lint@3.1.0", "acme-web@2.6.1", "acme-odd@1.0.0"] {
        let f = settled(
            dir.path(),
            advisory("poetry.lock", coord, "high", "GHSA-po-4"),
        );
        assert_eq!(scope_of(&f), "unknown", "{coord}");
        assert_eq!(f.severity, "high", "unknown scope keeps the full severity");
        assert!(!f.detail.contains("Dependency scope"), "{}", f.detail);
    }
}

#[test]
fn a_poetry_package_name_is_matched_the_way_python_does() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "poetry.lock", POETRY_LOCK);
    let f = settled(
        dir.path(),
        advisory("poetry.lock", "Acme_Web@2.6.1", "high", "GHSA-po-5"),
    );
    assert_eq!(scope_of(&f), "production");
}

#[test]
fn a_poetry_lock_nested_too_deep_is_unknown_and_named_not_read() {
    // In a vendored folder, as for Cargo: the file walk never names it, this pass does.
    let limit = camerata_ai_detect::toml_guard::MAX_TOML_NESTING;
    let dir = tempfile::tempdir().unwrap();
    let deep = format!(
        "deep = {}1{}\n\n[[package]]\nname = \"acme-lint\"\nversion = \"3.1.0\"\ngroups = [\"main\"]\n",
        "[".repeat(limit + 1),
        "]".repeat(limit + 1)
    );
    write(dir.path(), "vendor/acme-lock/poetry.lock", &deep);
    let mut report = report_of(vec![advisory(
        "vendor/acme-lock/poetry.lock",
        "acme-lint@3.1.0",
        "high",
        "GHSA-po-6",
    )]);
    for _ in 0..2 {
        settle_dependency_scopes(&mut report, &sources(dir.path()));
        assert_eq!(scope_of(&report.findings[0]), "unknown");
        assert_eq!(
            not_read(&report),
            [(
                "vendor/acme-lock/poetry.lock".to_string(),
                "nested more than 32 levels deep, too deep to read safely".to_string()
            )]
        );
    }
}

#[test]
fn a_lockfile_read_that_proves_nothing_replaces_a_stored_development_scope() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "poetry.lock", "not toml [[[");
    let mut row = advisory("poetry.lock", "acme-lint@3.1.0", "high", "GHSA-po-7");
    row.captures
        .insert(SCOPE_CAPTURE.to_string(), "development".to_string());
    let f = settled(dir.path(), row);
    assert_eq!(scope_of(&f), "unknown");
}

#[test]
fn pnpm_and_bun_lockfiles_still_give_no_scope() {
    // Their format is not read here yet (see the module docs): never development by a guess.
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "pnpm-lock.yaml",
        "lockfileVersion: '9.0'\nimporters:\n  .:\n    devDependencies:\n      acme-lint:\n        specifier: ^3.0.0\n        version: 3.1.0\n",
    );
    write(
        dir.path(),
        "bun.lock",
        r#"{ "lockfileVersion": 1, "workspaces": { "": { "devDependencies": { "acme-lint": "^3.0.0" } } }, "packages": { "acme-lint": ["acme-lint@3.1.0", "", {}, "sha512-x"] } }"#,
    );
    for lock in ["pnpm-lock.yaml", "bun.lock"] {
        let f = settled(
            dir.path(),
            advisory(lock, "acme-lint@3.1.0", "high", "GHSA-x-1"),
        );
        assert_eq!(scope_of(&f), "unknown", "{lock}");
        assert_eq!(f.severity, "high");
    }
}

#[test]
fn a_develop_entry_sharing_a_name_with_an_unpinned_production_entry_is_unknown() {
    // The production copy is a git source with no pinned version: it may be the same package.
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "Pipfile.lock",
        r#"{ "default": { "acme-git": { "git": "https://example.invalid/x.git", "ref": "abc" } },
             "develop": { "acme-git": { "version": "==1.0.0" } } }"#,
    );
    write(
        dir.path(),
        "composer.lock",
        r#"{ "packages": [ { "name": "acme/git" } ],
             "packages-dev": [ { "name": "acme/git", "version": "1.0.0" } ] }"#,
    );
    for (lock, coord) in [
        ("Pipfile.lock", "acme-git@1.0.0"),
        ("composer.lock", "acme/git@1.0.0"),
    ] {
        let f = settled(dir.path(), advisory(lock, coord, "high", "GHSA-sh-1"));
        assert_eq!(scope_of(&f), "unknown", "{lock}");
    }
}
