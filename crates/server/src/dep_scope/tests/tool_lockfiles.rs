//! The scope read from lockfiles the package managers wrote themselves (#1346). Every fixture is
//! under `tests/fixtures/dep_scope`, whose README names each tool, its version and the commands.

use super::*;

macro_rules! fixture {
    ($rel:literal) => {
        include_str!(concat!("../../../tests/fixtures/dep_scope/", $rel))
    };
}

const PNPM: &str = fixture!("pnpm/pnpm-lock.yaml");
const PNPM_WORKSPACE: &str = fixture!("pnpm_workspace/pnpm-lock.yaml");
const BUN: &str = fixture!("bun/bun.lock");
const BUN_WORKSPACE: &str = fixture!("bun_workspace/bun.lock");
const BUN_V1: &str = fixture!("bun_lockfile_v1/bun.lock");
const POETRY: &str = fixture!("poetry/poetry.lock");
const PIPENV: &str = fixture!("pipenv/Pipfile.lock");

/// The row of a high advisory on `coord`, settled against a repo that holds `text` as `lock`.
fn row(lock: &str, text: &str, coord: &str) -> Finding {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), lock, text);
    settled(dir.path(), advisory(lock, coord, "high", "GHSA-tool"))
}

/// Every `(coordinate, scope)` of `want` is what the lockfile says.
#[track_caller]
fn assert_scopes(lock: &str, text: &str, want: &[(&str, &str)]) {
    for (coord, scope) in want {
        assert_eq!(scope_of(&row(lock, text, coord)), *scope, "{lock}: {coord}");
    }
}

/// `text` with `from`, which must be there, replaced by `to`.
#[track_caller]
fn changed(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "the fixture has {from:?}");
    text.replacen(from, to, 1)
}

// ── pnpm ─────────────────────────────────────────────────────────────────────────────────────

#[test]
fn pnpm_dev_dependency_is_development() {
    assert_scopes(
        "pnpm-lock.yaml",
        PNPM,
        &[
            ("chalk@4.1.2", "development"),
            // Two levels under chalk.
            ("color-name@1.1.4", "development"),
        ],
    );
}

#[test]
fn pnpm_production_dependency_is_production() {
    assert_scopes(
        "pnpm-lock.yaml",
        PNPM,
        &[("debug@4.3.4", "production"), ("ms@2.1.2", "production")],
    );
}

#[test]
fn a_pnpm_workspace_reads_every_project_aliases_peers_and_optional_dependencies() {
    assert_scopes(
        "pnpm-lock.yaml",
        PNPM_WORKSPACE,
        &[
            // The root's development copy, the one web ships and the one debug brings in.
            ("ms@2.0.0", "development"),
            ("ms@2.1.3", "production"),
            ("ms@2.1.2", "production"),
            ("isarray@2.0.5", "development"),
            // `strip` is another name for strip-ansi.
            ("strip-ansi@6.0.1", "production"),
            ("ansi-regex@5.0.1", "production"),
            // Installed with a peer: `use-sync-external-store@1.2.0(react@18.2.0)`.
            ("use-sync-external-store@1.2.0", "production"),
            ("fsevents@2.3.3", "production"),
            ("chalk@4.1.2", "development"),
            // A version the lockfile does not list.
            ("chalk@9.9.9", "unknown"),
        ],
    );
}

#[test]
fn a_pnpm_lockfile_with_a_shape_not_seen_is_unknown() {
    for (from, to) in [
        // Another lockfile version.
        ("lockfileVersion: '9.0'", "lockfileVersion: '6.0'"),
        // A dependency that is not in the file.
        ("color-convert: 2.0.1", "color-convert: 3.0.0"),
        // A line of no known shape, and a second document.
        ("      ms: 2.1.2", "      ? ms\n      : 2.1.2"),
        ("importers:", "---\nimporters:"),
        // A list of a package that is not known.
        (
            "  fsevents@2.3.3:\n    optional: true",
            "  fsevents@2.3.3:\n    newDependencies:\n      ms: 2.1.2",
        ),
    ] {
        let source = if PNPM.contains(from) {
            PNPM
        } else {
            PNPM_WORKSPACE
        };
        let text = changed(source, from, to);
        assert_scopes(
            "pnpm-lock.yaml",
            &text,
            &[("chalk@4.1.2", "unknown"), ("debug@4.3.4", "unknown")],
        );
    }
}

// ── Bun ──────────────────────────────────────────────────────────────────────────────────────

#[test]
fn bun_dev_dependency_is_development() {
    for text in [BUN, BUN_V1] {
        assert_scopes(
            "bun.lock",
            text,
            &[
                ("chalk@4.1.2", "development"),
                ("color-name@1.1.4", "development"),
            ],
        );
    }
}

#[test]
fn bun_production_dependency_is_production() {
    for text in [BUN, BUN_V1] {
        assert_scopes(
            "bun.lock",
            text,
            &[("debug@4.3.4", "production"), ("ms@2.1.2", "production")],
        );
    }
}

#[test]
fn a_bun_workspace_reads_every_project_and_the_copy_each_package_uses() {
    assert_scopes(
        "bun.lock",
        BUN_WORKSPACE,
        &[
            // At `ms`, `web/ms` and `debug/ms`.
            ("ms@2.0.0", "development"),
            ("ms@2.1.3", "production"),
            ("ms@2.1.2", "production"),
            ("isarray@2.0.5", "development"),
            ("strip-ansi@6.0.1", "production"),
            ("ansi-regex@5.0.1", "production"),
            ("use-sync-external-store@1.2.0", "production"),
            ("fsevents@2.3.3", "production"),
            ("chalk@4.1.2", "development"),
            ("chalk@9.9.9", "unknown"),
        ],
    );
}

#[test]
fn a_bun_lockfile_with_a_shape_not_seen_is_unknown() {
    for (from, to) in [
        ("\"lockfileVersion\": 2", "\"lockfileVersion\": 3"),
        // A dependency that is not in the file.
        ("\"color-name\": \"~1.1.4\"", "\"color-other\": \"~1.1.4\""),
        // A package from a repository.
        (
            "[\"ms@2.1.2\", \"\", {}, ",
            "[\"ms@github:acme/ms#abc\", {}, ",
        ),
        // Not JSON.
        ("\"packages\": {", "\"packages\": {{"),
    ] {
        let text = changed(BUN, from, to);
        assert_scopes(
            "bun.lock",
            &text,
            &[("chalk@4.1.2", "unknown"), ("debug@4.3.4", "unknown")],
        );
    }
}

#[test]
fn a_comma_inside_a_bun_string_is_kept() {
    let text = changed(BUN, "\"name\": \"acme-app\"", r#""name": "a \",} ,] b""#);
    assert_scopes("bun.lock", &text, &[("chalk@4.1.2", "development")]);
}

#[test]
fn a_bun_version_two_lockfile_confirms_install_scripts_and_a_version_one_does_not() {
    // Version 2 writes `hasInstallScript`: a development-only package without it is lowered.
    let f = row("bun.lock", BUN, "chalk@4.1.2");
    assert_eq!(f.severity, "medium");
    assert_eq!(f.captures[ORIGINAL_SEVERITY_CAPTURE], "high");
    // The same package with the flag keeps its severity.
    let scripted = changed(
        BUN,
        "[\"color-name@1.1.4\", \"\", {}",
        "[\"color-name@1.1.4\", \"\", { \"hasInstallScript\": true }",
    );
    let f = row("bun.lock", &scripted, "color-name@1.1.4");
    assert_eq!(scope_of(&f), "development");
    assert_eq!(f.severity, "high");
    // Bun wrote the flag itself on fsevents, which runs one.
    let f = row("bun.lock", BUN_WORKSPACE, "fsevents@2.3.3");
    assert_eq!(f.captures[INSTALL_SCRIPT_CAPTURE], "true");
    // Version 1 has no such field, so nothing is lowered and the row says why.
    let f = row("bun.lock", BUN_V1, "chalk@4.1.2");
    assert_eq!(f.severity, "high");
    assert!(f.detail.contains(NOT_LOWERED_SENTENCE), "{}", f.detail);
}

// ── Poetry ───────────────────────────────────────────────────────────────────────────────────

#[test]
fn poetry_dev_dependency_is_development() {
    assert_scopes(
        "poetry.lock",
        POETRY,
        &[
            ("beautifulsoup4@4.12.3", "development"),
            // Only beautifulsoup4 needs it.
            ("soupsieve@2.8.4", "development"),
        ],
    );
}

#[test]
fn poetry_production_dependency_is_production() {
    assert_scopes(
        "poetry.lock",
        POETRY,
        &[
            ("jinja2@3.1.4", "production"),
            // In both groups: jinja2 and mako need it.
            ("markupsafe@3.0.4", "production"),
        ],
    );
}

#[test]
fn a_poetry_group_the_project_named_proves_nothing_and_neither_does_an_older_lockfile() {
    assert_scopes("poetry.lock", POETRY, &[("toml@0.10.2", "unknown")]);
    // Development and a named group: unknown beats development.
    let both = changed(
        POETRY,
        "groups = [\"docs\"]",
        "groups = [\"dev\", \"docs\"]",
    );
    assert_scopes("poetry.lock", &both, &[("toml@0.10.2", "unknown")]);
    let none = changed(POETRY, "groups = [\"dev\"]\n", "");
    assert_scopes(
        "poetry.lock",
        &none,
        &[("beautifulsoup4@4.12.3", "unknown")],
    );
    let older = changed(POETRY, "lock-version = \"2.1\"", "lock-version = \"2.0\"");
    assert_scopes(
        "poetry.lock",
        &older,
        &[
            ("beautifulsoup4@4.12.3", "unknown"),
            ("jinja2@3.1.4", "unknown"),
        ],
    );
}

#[test]
fn a_poetry_lockfile_nested_too_deep_is_unknown_and_named_in_the_not_read_list() {
    let deep = format!("x = {}{}\n{POETRY}", "[".repeat(200), "]".repeat(200));
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "poetry.lock", &deep);
    let mut report = report_of(vec![advisory(
        "poetry.lock",
        "beautifulsoup4@4.12.3",
        "high",
        "GHSA-deep",
    )]);
    settle_dependency_scopes(&mut report, &sources(dir.path()));
    assert_eq!(scope_of(&report.findings[0]), "unknown");
    let named: Vec<String> = not_read(&report)
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    assert_eq!(named, vec!["poetry.lock".to_string()]);
}

// ── Pipenv ───────────────────────────────────────────────────────────────────────────────────

#[test]
fn pipenv_dev_dependency_is_development() {
    assert_scopes(
        "Pipfile.lock",
        PIPENV,
        &[
            ("beautifulsoup4@4.12.3", "development"),
            ("soupsieve@4.1.6", "development"),
        ],
    );
}

#[test]
fn pipenv_production_dependency_is_production() {
    assert_scopes(
        "Pipfile.lock",
        PIPENV,
        &[
            ("jinja2@3.1.4", "production"),
            // In `default` and in `develop`.
            ("markupsafe@3.0.4", "production"),
        ],
    );
}

#[test]
fn a_pipenv_category_the_project_named_proves_nothing_and_neither_does_another_specification() {
    assert_scopes("Pipfile.lock", PIPENV, &[("toml@0.10.2", "unknown")]);
    let other = changed(PIPENV, "\"pipfile-spec\": 6", "\"pipfile-spec\": 7");
    assert_scopes(
        "Pipfile.lock",
        &other,
        &[
            ("beautifulsoup4@4.12.3", "unknown"),
            ("jinja2@3.1.4", "unknown"),
        ],
    );
}

/// None of these three says which packages run code when they are installed, so a
/// development-only advisory keeps its severity and the row says why.
#[test]
fn a_lockfile_that_records_no_install_scripts_lowers_nothing() {
    for (lock, text, coord) in [
        ("pnpm-lock.yaml", PNPM, "chalk@4.1.2"),
        ("poetry.lock", POETRY, "beautifulsoup4@4.12.3"),
        ("Pipfile.lock", PIPENV, "beautifulsoup4@4.12.3"),
    ] {
        let f = row(lock, text, coord);
        assert_eq!(scope_of(&f), "development", "{lock}");
        assert_eq!(f.severity, "high", "{lock}");
        assert!(
            f.detail.contains(NOT_LOWERED_SENTENCE),
            "{lock}: {}",
            f.detail
        );
    }
}
