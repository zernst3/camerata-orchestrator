//! `PythonTestFileNamingChecker`: the deterministic edge of `PYTHON-TESTING-FILE-NAMING-1` ("each
//! test has a name that the project's test runner collects"). The rule text is
//! `crates/rules/principles/python/testing/python-testing-file-naming-1.toml`.
//!
//! # What this checks
//!
//! pytest collects `test_*.py` and `*_test.py` unless the project's `python_files` setting says
//! otherwise. A file under a test directory whose name starts with `test`, that holds tests and
//! that matches neither, is skipped without a word (`testmodels.py`). Which pattern a project uses
//! is its own choice, so its setting is read. Not reported: a file without a test (a helper such as
//! `testutils.py`), and a module of base classes that other tests import.
//!
//! It is a [`ViolationGrade::Defect`] when the repository shows that pytest runs these tests.
//! Otherwise another runner may collect the file (`python -m unittest` takes `test*.py`), which the
//! rule calls not determined, and the finding is held as [`ViolationGrade::Review`].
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

/// Files that may hold the project's test command.
const COMMAND_FILES: &[&str] = &[
    "Makefile",
    "tox.ini",
    "noxfile.py",
    "setup.cfg",
    "pyproject.toml",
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
            .filter(|(path, filename)| !settings_collect(path, filename, &by_path))
            .filter(|(path, _)| {
                by_path.get(path).is_some_and(|c| holds_a_test(c)) && !is_imported(path, repo.files)
            })
            .filter_map(|(path, filename)| {
                let grade = if pytest_is_the_runner(path, &by_path) {
                    ViolationGrade::Defect
                } else {
                    ViolationGrade::Review
                };
                stray_test_file_violation(path, filename, grade)
            })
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
                    .chain(COMMAND_FILES.iter().copied())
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
        .filter(|(_, filename)| is_stray_name(filename))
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

/// The `python_files` setting nearest to `path`, when it lists a pattern this file matches.
fn settings_collect(path: &str, filename: &str, files: &HashMap<&str, &str>) -> bool {
    let folders: Vec<&str> = folders_above(path).collect();
    folders
        .iter()
        .rev()
        .find_map(|folder| {
            PYTEST_SIGNS.iter().find_map(|(name, section)| {
                files
                    .get(format!("{folder}{name}").as_str())
                    .filter(|content| content.contains(section))
                    .and_then(|content| python_files_patterns(content))
            })
        })
        .is_some_and(|patterns| {
            patterns
                .iter()
                .any(|p| crate::arch_checker::glob_match(p, filename))
        })
}

/// The patterns of a `python_files` setting, in an ini file (one line or an indented list) or in
/// TOML (a string or an array).
fn python_files_patterns(content: &str) -> Option<Vec<String>> {
    let mut lines = content
        .lines()
        .skip_while(|l| !l.trim_start().starts_with("python_files"));
    let mut value = lines.next()?.split_once('=')?.1.to_string();
    for line in lines {
        if line.contains('=') || line.starts_with('[') {
            break;
        }
        value.push(' ');
        value.push_str(line);
    }
    Some(
        value
            .split(|c: char| c.is_whitespace() || matches!(c, '[' | ']' | '"' | '\'' | ','))
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect(),
    )
}

fn holds_a_test(source: &str) -> bool {
    crate::extract::python::functions(source)
        .iter()
        .any(|f| f.name.starts_with("test"))
}

/// Whether another file imports the module: then it holds base classes or helpers, and their
/// tests run where they are used.
fn is_imported(path: &str, files: &[(String, String)]) -> bool {
    let stem = path
        .rsplit('/')
        .next()
        .and_then(|f| f.strip_suffix(".py"))
        .unwrap_or(path);
    files
        .iter()
        .filter(|(other, _)| other != path && other.ends_with(".py"))
        .flat_map(|(_, content)| content.lines())
        .map(str::trim_start)
        .filter(|l| l.starts_with("from ") || l.starts_with("import "))
        .any(|l| {
            l.split(|c: char| !c.is_alphanumeric() && c != '_')
                .any(|word| word == stem)
        })
}

/// Whether the repository shows that pytest runs this file's tests, and no command file names
/// another runner or the file itself.
fn pytest_is_the_runner(path: &str, files: &HashMap<&str, &str>) -> bool {
    let read = |folder: &str, name: &str| files.get(format!("{folder}{name}").as_str()).copied();
    let stem = path.rsplit('/').next().unwrap_or(path);
    let other_command = folders_above(path).any(|folder| {
        COMMAND_FILES.iter().any(|name| {
            read(folder, name).is_some_and(|c| c.contains("unittest") || c.contains(stem))
        })
    });
    let shown = folders_above(path).any(|folder| {
        PYTEST_SIGNS
            .iter()
            .any(|(name, section)| read(folder, name).is_some_and(|c| c.contains(section)))
    }) || files.get(path).is_some_and(|c| {
        c.lines()
            .any(|l| l.starts_with("import pytest") || l.starts_with("from pytest"))
    });
    shown && !other_command
}

/// Whether a file name under a test directory starts with `test` and still matches neither of
/// pytest's own patterns, `test_*.py` and `*_test.py`. A name such as `latest.py` or `fixtures.py`
/// shows no intent to hold tests.
fn is_stray_name(filename: &str) -> bool {
    !EXEMPT_FILENAMES.contains(&filename)
        && !filename.starts_with("test_")
        && !filename.ends_with("_test.py")
        && filename.to_ascii_lowercase().starts_with("test")
}

fn stray_test_file_violation(
    path: &str,
    filename: &str,
    grade: ViolationGrade,
) -> Option<ArchViolation> {
    if !is_stray_name(filename) {
        return None;
    }
    let rename = strip_leading_test(filename);
    let message = if grade == ViolationGrade::Defect {
        format!(
            "`{filename}` holds tests, but pytest does not collect it: the name matches neither \
             `test_*.py` nor `*_test.py`, nor a `python_files` setting of the project. The tests \
             never run, and nothing says so. Rename the file to `test_{rename}`, or add its name \
             to `python_files`."
        )
    } else {
        format!(
            "`{filename}` holds tests, and its name matches neither of pytest's patterns \
             (`test_*.py`, `*_test.py`). If pytest runs this project's tests, these never run: \
             rename the file to `test_{rename}`. The code here does not show which runner is \
             used, and `python -m unittest` does collect the file."
        )
    };
    Some(ArchViolation {
        grade,
        rule_id: RULE_PYTHON_TEST_FILE_NAMING.to_string(),
        file: path.to_string(),
        line: 0, // a finding about the file, no single line is meaningful
        object: Some(filename.to_string()),
        severity: SEVERITY_MEDIUM,
        message,
    })
}

/// Strip a leading `test`/`Test`/`TEST` (case-insensitive, whatever length matched) plus any
/// immediately-following separator, so the suggested rename reads naturally: `testfoo.py` ->
/// `foo.py`, `Test_Utils.py` -> `Utils.py`. Falls back to the original name if stripping
/// would leave nothing (defensive; the caller never passes this on a name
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
mod tests;
