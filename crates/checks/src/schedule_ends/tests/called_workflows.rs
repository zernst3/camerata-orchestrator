//! A scheduled workflow whose job is another workflow of the repository.

use super::{compared, compared_in};

const CALLER: &str = "on:\n  schedule:\n    - cron: '0 3 * * *'\njobs:\n  a:\n    uses: ./.github/workflows/$NAME\n    with:\n      kind: all\n    secrets: inherit\n  b:\n    runs-on: x\n    steps:\n      - run: echo a\n";
const CALLED: &str = "on:\n  workflow_call:\n    inputs:\n      kind:\n        type: string\njobs:\n  a:\n    steps:\n      - uses: actions/checkout@v4\n      - run: python scripts/$NAME ${{ inputs.kind }}\n";

/// The wrong starts, each with its file, and the number of open ones.
fn of(name: &str, script: &str, whole: bool) -> (Vec<String>, usize) {
    let (caller, called) = (
        CALLER.replace("$NAME", name),
        CALLED.replace("$NAME", script),
    );
    let files = [
        (".github/workflows/nightly.yml", caller.as_str()),
        (".github/workflows/_scan.yml", &called),
        ("scripts/clean.py", ""),
    ];
    let found = compared_in(&files, whole);
    let wrong = found
        .starts
        .wrong
        .iter()
        .map(|w| format!("{} {}:{}", w.name, w.at.file, w.at.line));
    (wrong.collect(), found.starts.not_compared.len())
}

#[test]
fn a_called_workflow_has_to_be_there() {
    assert_eq!(of("_scan.yml", "clean.py", true), (vec![], 0));
    for name in ["_scna.yml", "_deploy.yml"] {
        let wrong = format!("./.github/workflows/{name} .github/workflows/nightly.yml:6");
        assert_eq!(of(name, "clean.py", true), (vec![wrong], 0));
    }
    assert_eq!(of("_deploy.yml", "clean.py", false), (vec![], 1));
}

#[test]
fn what_a_called_workflow_starts_runs_with_the_clock_too() {
    let wrong = "scripts/cleen.py .github/workflows/_scan.yml:10".to_string();
    assert_eq!(of("_scan.yml", "cleen.py", true), (vec![wrong], 0));
    // Nobody calls it.
    let alone = CALLED.replace("$NAME", "cleen.py");
    let found = compared(&[
        (".github/workflows/_scan.yml", &alone),
        ("scripts/clean.py", ""),
    ]);
    assert_eq!(found.starts.read, 0);
}

#[test]
fn workflows_that_call_each_other_and_one_of_another_repository() {
    let one = "on:\n  schedule:\n    - cron: '0 3 * * *'\njobs:\n  a:\n    uses: ./.github/workflows/b.yml\n  c:\n    uses: acme/tools/.github/workflows/c.yml@v1\n";
    let two = "on: workflow_call\njobs:\n  a:\n    uses: ./.github/workflows/a.yml\n";
    let found = compared(&[
        (".github/workflows/a.yml", one),
        (".github/workflows/b.yml", two),
    ]);
    assert_eq!(
        (found.starts.wrong.len(), found.starts.not_compared.len()),
        (0, 0)
    );
}

#[test]
fn a_mark_at_the_start_of_a_file() {
    let vercel = r#"{"crons":[{"path":"/api/a","schedule":"0 25 * * *"}]}"#;
    let flow = "on:\n  schedule:\n    - cron: '0 25 * * *'\njobs:\n  a:\n    steps:\n      - run: echo a\n";
    for (path, text) in [
        ("vercel.json", vercel),
        (".github/workflows/a.yml", flow),
        ("crontab", "0 25 * * * python a.py\n"),
    ] {
        let of = |text: &str| {
            compared(&[(path, text), ("a.py", "")])
                .starts
                .wrong_times
                .len()
        };
        assert_eq!(of(text), 1, "{path}");
        assert_eq!(of(&format!("\u{feff}{text}")), 1, "{path}");
    }
}
