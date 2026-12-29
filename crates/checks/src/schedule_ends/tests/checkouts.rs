//! Where the files of the repository lie in a job, and the files that an action is given.

use super::compared;

/// The certain and the open starts of a job with `steps`.
fn of(steps: &str) -> (usize, usize) {
    let text =
        format!("on:\n  schedule:\n    - cron: '0 3 * * *'\njobs:\n  a:\n    steps:\n{steps}");
    let found = compared(&[
        (".github/workflows/a.yml", &text),
        ("scripts/clean.py", ""),
        (".github/scan/scan.yml", ""),
        ("package.json", r#"{"scripts":{"build":"x"}}"#),
    ]);
    (found.starts.wrong.len(), found.starts.not_compared.len())
}

fn checkout(with: &[&str]) -> String {
    let with: String = with.iter().map(|w| format!("          {w}\n")).collect();
    format!("      - uses: actions/checkout@v4\n        with:\n          fetch-depth: 1\n{with}")
}

#[test]
fn a_checkout_in_a_folder_of_its_own() {
    let own = checkout(&["path: own"]);
    let run = |command: &str| of(&format!("{own}      - run: {command}\n"));
    assert_eq!(run("python own/scripts/clean.py"), (0, 0));
    assert_eq!(run("python own/scripts/cleen.py"), (1, 0));
    assert_eq!(run("python own/scripts/report.py"), (1, 0));
    assert_eq!(run("cd own && npm run build"), (0, 0));
    assert_eq!(run("cd own && npm run biuld"), (1, 0));
    // Beside the folder lies nothing of the repository, as far as the job shows.
    assert_eq!(run("python scripts/report.py"), (0, 1));
}

#[test]
fn a_state_that_is_the_one_of_the_schedule() {
    for (state, certain) in [
        ("ref: ${{ github.sha }}", true),
        ("ref: ${{ github.ref }}", true),
        ("ref: ${{ github.event.repository.default_branch }}", true),
        ("ref: ${{ inputs.ref || github.sha }}", false),
        ("ref: gh-pages", false),
        ("repository: acme/tools", false),
    ] {
        let steps = format!(
            "{}      - run: python scripts/report.py\n",
            checkout(&[state])
        );
        let found = if certain { (1, 0) } else { (0, 1) };
        assert_eq!(of(&steps), found, "{state}");
    }
}

#[test]
fn another_repository_beside_the_own_one() {
    let both = format!(
        "      - uses: actions/checkout@v4\n{}",
        checkout(&["repository: acme/tools", "path: tools"])
    );
    let run = |command: &str| of(&format!("{both}      - run: {command}\n"));
    assert_eq!(run("python scripts/clean.py"), (0, 0));
    assert_eq!(run("python scripts/report.py"), (1, 0));
    assert_eq!(run("python tools/run.py"), (0, 1));
    // The name of the folder is not known.
    let hidden = format!(
        "      - uses: actions/checkout@v4\n{}      - run: python scripts/report.py\n",
        checkout(&["repository: acme/tools", "path: ${{ env.WHERE }}"])
    );
    assert_eq!(of(&hidden), (0, 1));
}

#[test]
fn a_file_that_an_action_is_given() {
    let given = |file: &str| {
        of(&format!(
            "      - uses: actions/checkout@v4\n      - uses: acme/scan@v3\n        with:\n          config-file: {file}\n"
        ))
    };
    assert_eq!(given("./.github/scan/scan.yml"), (0, 0));
    assert_eq!(given(".github/scan/scan.yml"), (0, 0));
    assert_eq!(given("./.github/scan/scna.yml"), (1, 0));
    assert_eq!(given("./.github/scan/rules.yml"), (1, 0));
    // A file of another repository, and one whose name only the run knows.
    assert_eq!(given("acme/tools/scan.yml@main"), (0, 0));
    assert_eq!(given("${{ inputs.file }}"), (0, 0));
}

#[test]
fn what_a_job_loads_makes_no_script_with_a_wrong_letter() {
    let run = |uses: &str, command: &str| {
        of(&format!(
            "      - uses: actions/checkout@v4\n      - uses: {uses}\n      - run: {command}\n"
        ))
    };
    let load = "actions/download-artifact@v4";
    assert_eq!(run(load, "python scripts/clean.py"), (0, 0));
    assert_eq!(run(load, "python scripts/cleen.py"), (1, 0));
    // Another name may come with what is loaded.
    assert_eq!(run(load, "python scripts/report.py"), (0, 1));
    // The job writes the file itself.
    let made = "cp scripts/clean.py scripts/cleen.py && python scripts/cleen.py";
    assert_eq!(run("actions/setup-python@v5", made), (0, 1));
}
