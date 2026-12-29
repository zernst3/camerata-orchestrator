//! A workflow whose file is called after the tests is a workflow (#1808).

use super::compared;

#[test]
fn a_workflow_called_tests_is_read() {
    let of = |path: &str, time: &str, file: &str| {
        let text = format!(
            "on:\n  schedule:\n    - cron: '{time}'\njobs:\n  a:\n    steps:\n      \
             - uses: actions/checkout@v4\n      - run: python scripts/{file}\n"
        );
        let found = compared(&[(path, &text), ("scripts/clean.py", "")]);
        (found.starts.wrong_times.len(), found.starts.wrong.len())
    };
    for path in [
        ".github/workflows/a.yml",
        ".github/workflows/tests.yml",
        ".github/workflows/test.yaml",
        ".github/workflows/e2e.spec.yml",
    ] {
        assert_eq!(of(path, "0 24 * * *", "clean.py"), (1, 0), "{path}");
        assert_eq!(of(path, "0 3 * * *", "cleen.py"), (0, 1), "{path}");
        assert_eq!(of(path, "0 3 * * *", "clean.py"), (0, 0), "{path}");
    }
}
