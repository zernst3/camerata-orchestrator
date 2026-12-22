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
    let f = files(vec![("tests/testfoo.py", "def test_a(): pass\n")]);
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
    let f = files(vec![(
        "app/pkg/tests/sub/TestWidget.py",
        "def test_a(): pass\n",
    )]);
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
fn an_empty_file_holds_no_test_that_could_be_missed() {
    let f = files(vec![("tests/teststub.py", "")]);
    assert!(PythonTestFileNamingChecker.check(&view(&f)).is_empty());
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
    let f = files(vec![("tests/test.py", "def test_a(): pass\n")]);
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
        ("polls/tests/testmodels.py", "def test_a(): pass\n"),
    ]);
    let vs = PythonTestFileNamingChecker.check(&view(&f));
    assert!(vs.is_empty(), "{vs:#?}");
    // The same in a project that sits in a folder of a larger repository.
    let f = files(vec![
        ("backend/manage.py", "import django\n"),
        ("backend/polls/tests/testmodels.py", "def test_a(): pass\n"),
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
            ("polls/tests/testmodels.py", "def test_a(): pass\n"),
        ]);
        let vs = PythonTestFileNamingChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{path}: {vs:#?}");
    }
    // A pyproject.toml that says nothing about pytest is no sign of it.
    let f = files(vec![
        ("manage.py", "import django\n"),
        ("pyproject.toml", "[tool.ruff]\n"),
        ("polls/tests/testmodels.py", "def test_a(): pass\n"),
    ]);
    assert!(PythonTestFileNamingChecker.check(&view(&f)).is_empty());
}

/// Django's pattern is lowercase, and it covers only the project `manage.py` belongs to.
#[test]
fn a_name_djangos_runner_skips_too_is_still_reported() {
    let f = files(vec![
        ("backend/manage.py", "import django\n"),
        ("backend/polls/tests/TestWidget.py", "def test_a(): pass\n"),
        ("worker/tests/testjobs.py", "def test_a(): pass\n"),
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
    write("backend/polls/tests/testmodels.py", "def test_a(): pass\n");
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

// ── cases the rule text calls correct or not determined ────────────────────

const PYTEST: (&str, &str) = ("pytest.ini", "[pytest]\n");
const TESTS: &str = "def test_a():\n    assert total() == 1\n";

fn grades(pairs: Vec<(&str, &str)>) -> Vec<ViolationGrade> {
    PythonTestFileNamingChecker
        .check(&view(&files(pairs)))
        .iter()
        .map(|v| v.grade)
        .collect()
}

#[test]
fn a_helper_file_whose_name_begins_with_test_is_correct() {
    for source in [
        "def make_user():\n    return 1\n",
        "TEST_USER = 1\n",
        "class TestServer:\n    def start(self):\n        pass\n",
    ] {
        assert!(
            grades(vec![PYTEST, ("tests/testutils.py", source)]).is_empty(),
            "{source}"
        );
    }
}

#[test]
fn a_base_class_that_other_tests_import_is_correct() {
    let base = "class BaseCase(unittest.TestCase):\n    def test_a(self):\n        pass\n";
    for import in [
        "from .testcases import BaseCase\n",
        "from tests.testcases import BaseCase\n",
        "from tests import testcases\n",
        "import tests.testcases\n",
    ] {
        assert!(
            grades(vec![
                PYTEST,
                ("tests/testcases.py", base),
                ("tests/test_a.py", import)
            ])
            .is_empty(),
            "{import}"
        );
    }
    assert_eq!(
        grades(vec![PYTEST, ("tests/testcases.py", base)]),
        [ViolationGrade::Defect]
    );
}

#[test]
fn a_name_that_the_projects_settings_list_is_correct() {
    for (path, content) in [
        ("pytest.ini", "[pytest]\npython_files = test*.py\n"),
        (
            "pytest.ini",
            "[pytest]\npython_files =\n    check_*.py\n    test*.py\naddopts = -q\n",
        ),
        (
            "pyproject.toml",
            "[tool.pytest.ini_options]\npython_files = [\"tests.py\", \"test*.py\"]\n",
        ),
        ("setup.cfg", "[tool:pytest]\npython_files = testmodels.py\n"),
    ] {
        assert!(
            grades(vec![(path, content), ("tests/testmodels.py", TESTS)]).is_empty(),
            "{content}"
        );
    }
    let other = "[pytest]\npython_files = check_*.py\naddopts = test*.py\n";
    assert_eq!(
        grades(vec![("pytest.ini", other), ("tests/testmodels.py", TESTS)]),
        [ViolationGrade::Defect]
    );
}

#[test]
fn a_project_that_does_not_show_its_runner_is_held_for_review() {
    // `python -m unittest` collects `test*.py`.
    assert_eq!(
        grades(vec![("tests/testmodels.py", TESTS)]),
        [ViolationGrade::Review]
    );
    for command in [
        ("Makefile", "test:\n\tpython -m unittest discover tests\n"),
        (
            "tox.ini",
            "[testenv]\ncommands = pytest tests/testmodels.py\n",
        ),
    ] {
        assert_eq!(
            grades(vec![PYTEST, command, ("tests/testmodels.py", TESTS)]),
            [ViolationGrade::Review],
            "{}",
            command.0
        );
    }
}

#[test]
fn a_file_with_tests_that_pytest_skips_is_a_defect() {
    for source in [
        TESTS,
        "class TestA:\n    def test_a(self):\n        pass\n",
        "async def test_a():\n    pass\n",
    ] {
        assert_eq!(
            grades(vec![PYTEST, ("tests/testmodels.py", source)]),
            [ViolationGrade::Defect]
        );
    }
    // The file itself shows the runner.
    let imports = format!("import pytest\n\n{TESTS}");
    assert_eq!(
        grades(vec![("tests/testmodels.py", &imports)]),
        [ViolationGrade::Defect]
    );
}
