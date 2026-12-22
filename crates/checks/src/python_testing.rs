//! `PythonTestFileNamingChecker`: pure path/naming logic (Pass 4a "Group A" — no AST, no new
//! dependencies). See `docs/design/2026-07-27_ast-extractor-layer.md` §4 Group A and the
//! corpus rule `crates/rules/principles/python/testing/python-testing-file-naming-1.toml`.
//!
//! # What this checks
//!
//! pytest's default discovery glob is `test_*.py` (the `*_test.py` suffix form is an
//! accepted alternate convention). A file that LOOKS like it was meant to be collected — its
//! name starts with `test` — but does not match either accepted form is SILENTLY SKIPPED by
//! pytest rather than failing the build (the rule's own `qualifies` text). This checker finds
//! exactly that stray-file class: it does not require every file under a test directory to be
//! a test file (helper/fixture modules are legitimate), only that a file whose name signals
//! test intent actually uses a name pytest will collect.
//!
//! Django's own test runner is wider: `manage.py test` collects every `test*.py` file
//! (<https://docs.djangoproject.com/en/6.1/topics/testing/overview/>). A file it collects is not
//! reported when it belongs to a Django project that shows no sign of pytest.

use std::collections::HashMap;

use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_MEDIUM};

pub const RULE_PYTHON_TEST_FILE_NAMING: &str = "PYTHON-TESTING-FILE-NAMING-1";

const RULE_IDS: &[&str] = &[RULE_PYTHON_TEST_FILE_NAMING];

/// `**` (Pass 4a seam amendment, `arch_checker::glob_match`) so both a top-level `tests/`
/// dir and an arbitrarily nested one match the same two globs.
const INTEREST_GLOBS: &[&str] = &["**/tests/**/*.py", "**/test/**/*.py"];

/// Files that legitimately live under a test directory but are pytest special files, not
/// test files themselves — never flagged even though their name might otherwise trip the
/// stray-prefix heuristic below (`conftest.py` ends in "...ftest.py").
const EXEMPT_FILENAMES: &[&str] = &["__init__.py", "conftest.py"];

/// The file that marks the folder of a Django project.
const DJANGO_MANAGE: &str = "manage.py";

/// Files that say "pytest runs these tests", each with the section it must hold to count. An
/// empty section means that the file alone says it.
const PYTEST_SIGNS: &[(&str, &str)] = &[
    ("pytest.ini", ""),
    (".pytest.ini", ""),
    ("pytest.toml", ""),
    (".pytest.toml", ""),
    ("conftest.py", ""),
    ("pyproject.toml", "[tool.pytest"),
    ("tox.ini", "[pytest]"),
    ("setup.cfg", "[tool:pytest]"),
];

pub struct PythonTestFileNamingChecker;

impl ArchChecker for PythonTestFileNamingChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        let by_path: HashMap<&str, &str> = repo
            .files
            .iter()
            .map(|(path, content)| (path.as_str(), content.as_str()))
            .collect();
        stray_files(repo.files)
            .filter(|(path, filename)| !djangos_runner_collects(path, filename, &by_path))
            .filter_map(|(path, filename)| stray_test_file_violation(path, filename))
            .collect()
    }

    /// `manage.py` and the pytest configuration in every folder above a stray file: they decide
    /// which runner collects it. Nothing when no file is stray.
    fn extra_interest_paths(&self, files: &[(String, String)]) -> Vec<String> {
        let mut wanted: Vec<String> = stray_files(files)
            .flat_map(|(path, _)| folders_above(path))
            .flat_map(|folder| {
                std::iter::once(DJANGO_MANAGE)
                    .chain(PYTEST_SIGNS.iter().map(|(name, _)| *name))
                    .map(move |name| format!("{folder}{name}"))
            })
            .collect();
        wanted.sort_unstable();
        wanted.dedup();
        wanted
    }
}

/// `(path, file name)` of every file under a test directory whose name pytest would skip.
fn stray_files(files: &[(String, String)]) -> impl Iterator<Item = (&str, &str)> {
    files
        .iter()
        .filter(|(path, _)| crate::arch_checker::matches_any_glob(INTEREST_GLOBS, path))
        .map(|(path, _)| (path.as_str(), path.rsplit('/').next().unwrap_or(path)))
        .filter(|(path, filename)| stray_test_file_violation(path, filename).is_some())
}

/// Every folder above `path` with its trailing slash, the repository root (`""`) first.
fn folders_above(path: &str) -> impl Iterator<Item = &str> {
    std::iter::once("").chain(path.match_indices('/').map(|(at, _)| &path[..=at]))
}

/// Whether `manage.py test` collects this file: its name matches Django's `test*.py` (lowercase
/// only), it sits in a Django project, and nothing on its path configures pytest.
fn djangos_runner_collects(path: &str, filename: &str, files: &HashMap<&str, &str>) -> bool {
    let has = |folder: &str, name: &str, section: &str| {
        files
            .get(format!("{folder}{name}").as_str())
            .is_some_and(|content| content.contains(section))
    };
    filename.starts_with("test")
        && folders_above(path).any(|folder| has(folder, DJANGO_MANAGE, ""))
        && !folders_above(path).any(|folder| {
            PYTEST_SIGNS
                .iter()
                .any(|(name, section)| has(folder, name, section))
        })
}

/// Whether `filename` (the last path segment of `path`, already known to sit under a test
/// directory and end in `.py`) is a stray misnamed test file pytest would silently skip —
/// and if so, the [`ArchViolation`] for it. `None` for a compliant name, an exempt special
/// file, or a filename that doesn't signal test intent at all (an ordinary helper module).
fn stray_test_file_violation(path: &str, filename: &str) -> Option<ArchViolation> {
    if EXEMPT_FILENAMES.contains(&filename) {
        return None;
    }
    // Compliant forms: `test_*.py` (pytest default) and `*_test.py` (accepted alternate).
    if filename.starts_with("test_") || filename.ends_with("_test.py") {
        return None;
    }
    // Stray form: the name signals test intent (starts with "test", case-insensitively) but
    // matches neither compliant pattern above — e.g. `testfoo.py`, `TestUtils.py`. This is
    // deliberately a PREFIX check, not a substring/suffix check: a suffix check (`ends_with
    // "test.py"`) would false-positive on ordinary words like `latest.py`, which is exactly
    // the ambiguity the design memo calls out as out of scope for this lexical-grade pass.
    if filename.to_ascii_lowercase().starts_with("test") {
        return Some(ArchViolation {
            grade: ViolationGrade::Defect,
            rule_id: RULE_PYTHON_TEST_FILE_NAMING.to_string(),
            file: path.to_string(),
            line: 0, // file-level finding — no single line is meaningful
            object: Some(filename.to_string()),
            severity: SEVERITY_MEDIUM,
            message: format!(
                "`{filename}` sits under a test directory and its name signals test intent, but it matches \
                 neither of pytest's discovery patterns (`test_*.py`, `*_test.py`) — pytest's default \
                 `python_files = test_*.py` SILENTLY SKIPS this file rather than failing the build, so any \
                 tests inside it never run. Rename to `test_{}` (or add the `_test.py` suffix) so pytest \
                 collects it (PYTHON-TESTING-FILE-NAMING-1).",
                strip_leading_test(filename)
            ),
        });
    }
    None
}

/// Strip a leading `test`/`Test`/`TEST` (case-insensitive, whatever length matched) plus any
/// immediately-following separator, so the suggested rename reads naturally: `testfoo.py` ->
/// `foo.py`, `Test_Utils.py` -> `Utils.py`. Falls back to the original name if stripping
/// would leave nothing (defensive; `stray_test_file_violation` never calls this on a name
/// that is JUST "test.py" without more, but guard it anyway rather than panic on a slice).
fn strip_leading_test(filename: &str) -> &str {
    let lower = filename.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("test") {
        let stripped_len = filename.len() - rest.len();
        let after = &filename[stripped_len..];
        let after = after.trim_start_matches(['_', '-']);
        if !after.is_empty() {
            return after;
        }
    }
    filename
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view<'a>(files: &'a [(String, String)]) -> RepoView<'a> {
        RepoView {
            spec: "test/repo",
            files,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        }
    }

    fn files(pairs: Vec<(&str, &str)>) -> Vec<(String, String)> {
        pairs
            .into_iter()
            .map(|(p, c)| (p.to_string(), c.to_string()))
            .collect()
    }

    #[test]
    fn flags_stray_test_prefixed_file_pytest_would_skip() {
        let f = files(vec![("tests/testfoo.py", "def check(): pass\n")]);
        let vs = PythonTestFileNamingChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].rule_id, RULE_PYTHON_TEST_FILE_NAMING);
        assert_eq!(vs[0].file, "tests/testfoo.py");
        assert_eq!(vs[0].severity, SEVERITY_MEDIUM);
        assert!(vs[0].message.contains("test_foo.py"), "{}", vs[0].message);
    }

    #[test]
    fn compliant_test_prefix_file_is_clean() {
        let f = files(vec![("tests/test_foo.py", "def test_it(): pass\n")]);
        assert!(PythonTestFileNamingChecker.check(&view(&f)).is_empty());
    }

    #[test]
    fn compliant_test_suffix_file_is_clean() {
        let f = files(vec![("tests/foo_test.py", "def test_it(): pass\n")]);
        assert!(PythonTestFileNamingChecker.check(&view(&f)).is_empty());
    }

    #[test]
    fn ordinary_helper_module_in_tests_dir_is_not_flagged() {
        // Not every file under tests/ is a test file — a fixtures/helpers module is legit
        // and does not signal test intent by name, so it must not be flagged.
        let f = files(vec![("tests/fixtures.py", "DATA = {}\n")]);
        assert!(PythonTestFileNamingChecker.check(&view(&f)).is_empty());
    }

    #[test]
    fn conftest_and_init_are_exempt_even_though_conftest_ends_in_test_py() {
        let f = files(vec![
            ("tests/conftest.py", "import pytest\n"),
            ("tests/__init__.py", ""),
        ]);
        assert!(PythonTestFileNamingChecker.check(&view(&f)).is_empty());
    }

    #[test]
    fn suffix_like_ordinary_word_is_not_flagged() {
        // "latest.py" ends with "test.py" but does NOT start with "test" — must not fire
        // (proves this is a prefix check, not a suffix substring check).
        let f = files(vec![("tests/latest.py", "VERSION = 1\n")]);
        assert!(PythonTestFileNamingChecker.check(&view(&f)).is_empty());
    }

    #[test]
    fn nested_test_directory_via_double_star_glob_is_scoped_in() {
        let f = files(vec![("app/pkg/tests/sub/TestWidget.py", "pass\n")]);
        let vs = PythonTestFileNamingChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].file, "app/pkg/tests/sub/TestWidget.py");
    }

    #[test]
    fn file_outside_any_test_directory_is_never_scoped_in() {
        let f = files(vec![("app/testmodule.py", "pass\n")]);
        assert!(PythonTestFileNamingChecker.check(&view(&f)).is_empty());
    }

    #[test]
    fn non_python_file_under_tests_dir_is_ignored() {
        let f = files(vec![("tests/fixtures.json", "{}")]);
        assert!(PythonTestFileNamingChecker.check(&view(&f)).is_empty());
    }

    #[test]
    fn empty_file_does_not_panic_and_is_judged_purely_by_name() {
        let f = files(vec![("tests/teststub.py", "")]);
        let vs = PythonTestFileNamingChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn no_test_directory_files_never_applies() {
        let f = files(vec![("README.md", "hello"), ("app/main.py", "pass\n")]);
        assert!(!crate::arch_checker::checker_applies(
            &PythonTestFileNamingChecker,
            &f
        ));
    }

    #[test]
    fn strip_leading_test_handles_bare_test_dot_py_without_panic() {
        // Defensive: a filename of exactly "test.py" — starts_with("test") is true, neither
        // compliant form matches ("test_" prefix requires the underscore; "_test.py" suffix
        // needs more before it), so it IS flagged; the rename suggestion must not panic.
        let f = files(vec![("tests/test.py", "pass\n")]);
        let vs = PythonTestFileNamingChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert!(!vs[0].message.is_empty());
    }

    /// Django's own runner collects every `test*.py` file, so in a Django project that does not
    /// configure pytest a name such as `testmodels.py` is correct and its tests do run.
    #[test]
    fn a_file_that_djangos_own_runner_collects_is_not_reported() {
        let f = files(vec![
            ("manage.py", "import django\n"),
            ("polls/tests/testmodels.py", "pass\n"),
        ]);
        let vs = PythonTestFileNamingChecker.check(&view(&f));
        assert!(vs.is_empty(), "{vs:#?}");
        // The same in a project that sits in a folder of a larger repository.
        let f = files(vec![
            ("backend/manage.py", "import django\n"),
            ("backend/polls/tests/testmodels.py", "pass\n"),
        ]);
        let vs = PythonTestFileNamingChecker.check(&view(&f));
        assert!(vs.is_empty(), "{vs:#?}");
    }

    /// pytest does not collect that name, so every sign of pytest keeps the finding.
    #[test]
    fn a_django_project_that_configures_pytest_is_still_reported() {
        for (path, content) in [
            (
                "pytest.ini",
                "[pytest]\nDJANGO_SETTINGS_MODULE = site.settings\n",
            ),
            (".pytest.ini", ""),
            ("pytest.toml", ""),
            (".pytest.toml", ""),
            ("conftest.py", ""),
            ("polls/conftest.py", ""),
            ("polls/tests/conftest.py", ""),
            ("pyproject.toml", "[tool.pytest.ini_options]\n"),
            ("pyproject.toml", "[tool.pytest]\n"),
            ("tox.ini", "[pytest]\n"),
            ("setup.cfg", "[tool:pytest]\n"),
        ] {
            let f = files(vec![
                ("manage.py", "import django\n"),
                (path, content),
                ("polls/tests/testmodels.py", "pass\n"),
            ]);
            let vs = PythonTestFileNamingChecker.check(&view(&f));
            assert_eq!(vs.len(), 1, "{path}: {vs:#?}");
        }
        // A pyproject.toml that says nothing about pytest is no sign of it.
        let f = files(vec![
            ("manage.py", "import django\n"),
            ("pyproject.toml", "[tool.ruff]\n"),
            ("polls/tests/testmodels.py", "pass\n"),
        ]);
        assert!(PythonTestFileNamingChecker.check(&view(&f)).is_empty());
    }

    /// Django's pattern is lowercase, and it covers only the project `manage.py` belongs to.
    #[test]
    fn a_name_djangos_runner_skips_too_is_still_reported() {
        let f = files(vec![
            ("backend/manage.py", "import django\n"),
            ("backend/polls/tests/TestWidget.py", "pass\n"),
            ("worker/tests/testjobs.py", "pass\n"),
        ]);
        let vs = PythonTestFileNamingChecker.check(&view(&f));
        let reported: Vec<&str> = vs.iter().map(|v| v.file.as_str()).collect();
        assert_eq!(
            reported,
            [
                "backend/polls/tests/TestWidget.py",
                "worker/tests/testjobs.py"
            ]
        );
    }

    /// The CI binary and the write-time gate hand over only the files a checker asks for, so it
    /// must ask for the files that decide which runner is used.
    #[test]
    fn a_loader_that_reads_only_the_requested_files_reaches_the_same_answer() {
        let dir = tempfile::tempdir().unwrap();
        let write = |path: &str, content: &str| {
            let full = dir.path().join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, content).unwrap();
        };
        write("backend/manage.py", "import django\n");
        write("backend/polls/tests/testmodels.py", "pass\n");
        let load = || {
            let checker = PythonTestFileNamingChecker;
            let mut files =
                crate::arch_check_runner::collect_interest_files(dir.path(), INTEREST_GLOBS);
            crate::arch_check_runner::add_named_files(dir.path(), &[&checker], &mut files);
            checker.check(&view(&files))
        };
        assert!(load().is_empty(), "{:#?}", load());
        write("backend/pytest.ini", "[pytest]\n");
        assert_eq!(load().len(), 1);
    }

    /// The scan gates each checker on its interest globs: if they stopped matching, the checker
    /// would silently never run on any repo.
    #[test]
    fn the_checker_applies_to_python_files_under_a_test_directory_only() {
        for path in ["tests/a.py", "pkg/test/a.py", "src/tests/unit/a.py"] {
            let f = files(vec![(path, "x\n")]);
            assert!(
                crate::arch_checker::checker_applies(&PythonTestFileNamingChecker, &f),
                "{path}"
            );
        }
        let f = files(vec![("src/a.py", "x\n"), ("tests/a.txt", "x\n")]);
        assert!(!crate::arch_checker::checker_applies(
            &PythonTestFileNamingChecker,
            &f
        ));
    }
}
