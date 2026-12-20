//! #1114: a project file beside a framework lockfile that is there but cannot be read or parsed
//! never shows that the framework is not a direct dependency. Nobody read it, so the answer is
//! unknown: the framework's version stays checked (fail closed) and Coverage says why it is
//! unsure. An absent project file still shows the framework is not direct, as before.

use super::*;

/// A `Pipfile.lock` that pins Django 4.2.7 in `default`.
const PIPFILE_LOCK: &str =
    "{\n  \"default\": {\n    \"django\": {\n      \"version\": \"==4.2.7\"\n    }\n  }\n}\n";
/// A `poetry.lock` that holds Django 4.2.7.
const POETRY_LOCK: &str = "[[package]]\nname = \"django\"\nversion = \"4.2.7\"\n";
/// A `poetry.lock` that holds Django 3.2.25: release line 3.2 is past its end of life in the
/// recorded endoflife.date fixture, so a checked declaration makes a finding.
const POETRY_LOCK_EOL: &str = "[[package]]\nname = \"django\"\nversion = \"3.2.25\"\n";
/// An unclosed table header: not valid TOML.
const BROKEN_TOML: &str = "[packages\ndjango = \"*\"\n";
/// Bytes that are not UTF-8 text, so the file cannot be read as text at all.
const NOT_UTF8: &[u8] = b"[packages]\ndjango = \"\xff\xfe\"\n";

const NOT_DIRECT_REASON: &str = "it is not a direct, non-dev dependency of the project";

/// The reason each framework declaration read from `dir` was left out, or `None` when it is
/// checked.
fn reasons(dir: &tempfile::TempDir) -> Vec<(Product, Option<String>)> {
    detect::detect_declarations(dir.path(), &crate::onboard::scope::RepoScope::none())
        .declarations
        .into_iter()
        .filter(|d| {
            matches!(
                d.product,
                Product::Next
                    | Product::React
                    | Product::Express
                    | Product::Django
                    | Product::Rails
                    | Product::Laravel
                    | Product::SpringBoot
            )
        })
        .map(|d| (d.product, excluded_reason(&d)))
        .collect()
}

fn write_bytes(dir: &tempfile::TempDir, path: &str, bytes: &[u8]) {
    let full = dir.path().join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, bytes).unwrap();
}

// ─── Django: the three cases the issue names ─────────────────────────────────

#[test]
fn a_pipfile_that_is_not_valid_toml_keeps_django_checked() {
    let dir = repo(&[("Pipfile", BROKEN_TOML), ("Pipfile.lock", PIPFILE_LOCK)]);
    assert_eq!(reasons(&dir), vec![(Product::Django, None)]);
}

#[test]
fn a_pipfile_that_cannot_be_read_as_text_keeps_django_checked() {
    let dir = repo(&[("Pipfile.lock", PIPFILE_LOCK)]);
    write_bytes(&dir, "Pipfile", NOT_UTF8);
    assert_eq!(reasons(&dir), vec![(Product::Django, None)]);
}

#[test]
fn a_pyproject_that_is_not_valid_toml_keeps_django_checked() {
    let dir = repo(&[
        ("pyproject.toml", BROKEN_TOML),
        ("poetry.lock", POETRY_LOCK),
    ]);
    assert_eq!(reasons(&dir), vec![(Product::Django, None)]);
}

/// Control: a readable `Pipfile` that names Django under `[packages]` shows it is direct, and one
/// that does not name it still shows it is not, with the same reason as before.
#[test]
fn a_readable_pipfile_still_decides_either_way() {
    let names = repo(&[
        ("Pipfile", "[packages]\ndjango = \"*\"\n"),
        ("Pipfile.lock", PIPFILE_LOCK),
    ]);
    assert_eq!(reasons(&names), vec![(Product::Django, None)]);
    let without = repo(&[
        ("Pipfile", "[packages]\nrequests = \"*\"\n"),
        ("Pipfile.lock", PIPFILE_LOCK),
    ]);
    assert_eq!(
        reasons(&without),
        vec![(Product::Django, Some(NOT_DIRECT_REASON.to_string()))]
    );
    // No project file at all: nothing shows Django is direct, as before.
    let absent = repo(&[("Pipfile.lock", PIPFILE_LOCK)]);
    assert_eq!(
        reasons(&absent),
        vec![(Product::Django, Some(NOT_DIRECT_REASON.to_string()))]
    );
}

/// A readable file that names Django settles it whatever the other file is: Django is direct.
/// A readable file that does not name it cannot settle it while the other file is unreadable.
#[test]
fn a_readable_listing_settles_it_and_an_unreadable_sibling_keeps_it_open() {
    let direct = repo(&[
        ("pyproject.toml", BROKEN_TOML),
        ("Pipfile", "[packages]\ndjango = \"*\"\n"),
        ("Pipfile.lock", PIPFILE_LOCK),
    ]);
    assert_eq!(reasons(&direct), vec![(Product::Django, None)]);
    let open = repo(&[
        (
            "pyproject.toml",
            "[project]\ndependencies = [\"requests\"]\n",
        ),
        ("Pipfile", BROKEN_TOML),
        ("Pipfile.lock", PIPFILE_LOCK),
    ]);
    assert_eq!(reasons(&open), vec![(Product::Django, None)]);
}

// ─── Coverage says why it is unsure, and the rule runs ───────────────────────

#[tokio::test]
async fn an_unparsable_pyproject_is_named_in_coverage_and_the_end_of_life_rule_runs() {
    let dir = repo(&[
        ("pyproject.toml", BROKEN_TOML),
        ("poetry.lock", POETRY_LOCK_EOL),
    ]);
    let audit = run(&dir, &Fixture::online(), None).await;
    let text = notes_text(&audit);
    assert!(
        !text.contains("not a direct, non-dev dependency"),
        "an unreadable project file must not show Django is not direct: {text}"
    );
    assert!(
        text.contains(
            "Checked, because a project file beside the lockfile could not be read, so it is not \
             known whether the framework is a direct dependency: Django declared as `3.2.25` in \
             poetry.lock line 2 (pyproject.toml is not valid TOML)."
        ),
        "{text}"
    );
    // The end-of-life rule ran on the version: Django 3.2 is past its end of life.
    assert!(
        audit
            .findings
            .iter()
            .any(|f| f.rule_id == EOL_RULE_ID && f.path == "poetry.lock"),
        "{:?}",
        audit.findings
    );
}

#[tokio::test]
async fn a_pipfile_that_cannot_be_read_as_text_is_named_in_coverage() {
    let dir = repo(&[("Pipfile.lock", PIPFILE_LOCK)]);
    write_bytes(&dir, "Pipfile", NOT_UTF8);
    let text = notes_text(&run(&dir, &Fixture::online(), None).await);
    assert!(
        text.contains(
            "Django declared as `4.2.7` in Pipfile.lock line 3 (Pipfile is not UTF-8 text)"
        ),
        "{text}"
    );
}

/// Control: a readable project file adds no unsure line.
#[tokio::test]
async fn a_readable_project_file_adds_no_unsure_line() {
    for pyproject in [
        "[project]\ndependencies = [\"Django>=4.2\"]\n",
        "[project]\ndependencies = [\"requests\"]\n",
    ] {
        let dir = repo(&[("pyproject.toml", pyproject), ("poetry.lock", POETRY_LOCK)]);
        let text = notes_text(&run(&dir, &Fixture::online(), None).await);
        assert!(!text.contains("could not be read"), "{pyproject}: {text}");
    }
}

// ─── the other frameworks on the same path ───────────────────────────────────

#[test]
fn a_composer_json_that_is_not_valid_json_keeps_laravel_checked() {
    let lock = "{\n  \"packages\": [\n    {\n      \"name\": \"laravel/framework\",\n      \"version\": \"v10.38.0\"\n    }\n  ]\n}\n";
    let dir = repo(&[
        ("composer.json", "{\"require\": {\"laravel/framework\": "),
        ("composer.lock", lock),
    ]);
    assert_eq!(reasons(&dir), vec![(Product::Laravel, None)]);
}

#[test]
fn a_gemfile_that_cannot_be_read_as_text_keeps_rails_checked() {
    let dir = repo(&[("Gemfile.lock", "GEM\n  specs:\n    rails (7.1.2)\n")]);
    write_bytes(&dir, "Gemfile", b"gem 'rails' # \xff\n");
    assert_eq!(reasons(&dir), vec![(Product::Rails, None)]);
}

#[test]
fn a_gradle_build_file_that_cannot_be_read_as_text_keeps_spring_boot_checked() {
    let lock = "org.springframework.boot:spring-boot:3.2.0=compileClasspath\n";
    for build_file in ["build.gradle", "build.gradle.kts"] {
        let dir = repo(&[("gradle.lockfile", lock)]);
        write_bytes(&dir, build_file, b"plugins { id 'x' } // \xff\n");
        assert_eq!(
            reasons(&dir),
            vec![(Product::SpringBoot, None)],
            "{build_file}"
        );
    }
    // A readable build file that does not apply Boot cannot settle it beside an unreadable one.
    let dir = repo(&[
        ("build.gradle", "dependencies { }\n"),
        ("gradle.lockfile", lock),
    ]);
    write_bytes(&dir, "build.gradle.kts", b"// \xff\n");
    assert_eq!(reasons(&dir), vec![(Product::SpringBoot, None)]);
}

#[test]
fn a_package_json_that_is_not_valid_json_keeps_the_js_framework_checked() {
    let dir = repo(&[
        ("package.json", "{\"dependencies\": {\"react\": "),
        ("package-lock.json", LOCK_REACT),
    ]);
    assert_eq!(reasons(&dir), vec![(Product::React, None)]);
}

/// A workspace package's `package.json` could list the framework directly, so one that cannot be
/// parsed keeps it checked even when the root lists it only as a peer dependency.
#[test]
fn an_unparsable_workspace_package_json_keeps_the_js_framework_checked() {
    let dir = repo(&[
        (
            "package.json",
            "{\"workspaces\": [\"packages/*\"], \"peerDependencies\": {\"react\": \">=17\"}}",
        ),
        ("packages/web/package.json", "{\"dependencies\": "),
        ("package-lock.json", LOCK_REACT),
    ]);
    assert_eq!(reasons(&dir), vec![(Product::React, None)]);
}

/// A `pnpm-workspace.yaml` that cannot be read could name a package that lists the framework.
#[test]
fn a_pnpm_workspace_file_that_cannot_be_read_as_text_keeps_the_js_framework_checked() {
    let dir = repo(&[
        (
            "package.json",
            "{\"devDependencies\": {\"react\": \"^18\"}}",
        ),
        ("package-lock.json", LOCK_REACT),
    ]);
    write_bytes(&dir, "pnpm-workspace.yaml", b"packages:\n  - 'apps/\xff'\n");
    assert_eq!(reasons(&dir), vec![(Product::React, None)]);
}

/// A workspace folder with no `package.json` is absent, not unreadable: it does not keep a
/// framework the root lists only as a dev dependency.
#[test]
fn a_workspace_folder_without_a_package_json_shows_nothing() {
    let dir = repo(&[
        (
            "package.json",
            "{\"workspaces\": [\"packages/*\"], \"devDependencies\": {\"react\": \"^18\"}}",
        ),
        ("packages/web/README.md", "web\n"),
        ("package-lock.json", LOCK_REACT),
    ]);
    assert_eq!(
        reasons(&dir),
        vec![(Product::React, Some(NOT_DIRECT_REASON.to_string()))]
    );
}

// ─── one project file refused for depth, the other unreadable ────────────────

/// A `pyproject.toml` or `Pipfile` nested past the TOML depth limit (#990).
fn too_deep_project_file(tail: &str) -> String {
    let limit = camerata_ai_detect::toml_guard::MAX_TOML_NESTING;
    format!(
        "deep = {}1{}\n{tail}",
        "[".repeat(limit + 1),
        "]".repeat(limit + 1)
    )
}

/// The combination only the merge of #990 and #1114 creates: one Python project file is refused
/// for its depth and its sibling cannot be parsed. The file nobody read for depth counts as
/// listing Django (fail closed), so Django stays checked as a direct dependency and the refused
/// file is named as not read; no "could not be read" Coverage line is added, because the
/// framework is not left unsure by the unreadable sibling. Either file may be the deep one.
#[test]
fn one_project_file_too_deep_and_the_other_unreadable_keeps_django_checked_and_names_the_deep_one()
{
    let deep = too_deep_project_file("[project]\ndependencies = [\"requests\"]\n");
    let pyproject_deep = repo(&[
        ("pyproject.toml", &deep),
        ("Pipfile", BROKEN_TOML),
        ("Pipfile.lock", PIPFILE_LOCK),
    ]);
    let found = detect::detect_declarations(
        pyproject_deep.path(),
        &crate::onboard::scope::RepoScope::none(),
    );
    assert_eq!(found.too_deep, ["pyproject.toml"]);
    assert!(
        found.unsure_direct.is_empty(),
        "the framework is not left unsure: {:?}",
        found
            .unsure_direct
            .iter()
            .map(|u| &u.unread)
            .collect::<Vec<_>>()
    );
    assert_eq!(reasons(&pyproject_deep), vec![(Product::Django, None)]);

    let pipfile_deep = repo(&[
        ("pyproject.toml", BROKEN_TOML),
        (
            "Pipfile",
            &too_deep_project_file("[packages]\nrequests = \"*\"\n"),
        ),
        ("Pipfile.lock", PIPFILE_LOCK),
    ]);
    let found = detect::detect_declarations(
        pipfile_deep.path(),
        &crate::onboard::scope::RepoScope::none(),
    );
    assert_eq!(found.too_deep, ["Pipfile"]);
    assert!(found.unsure_direct.is_empty());
    assert_eq!(reasons(&pipfile_deep), vec![(Product::Django, None)]);
}
