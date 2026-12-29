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
        ("ref: main", true),
        // A schedule has no inputs and no pull request.
        ("ref: ${{ inputs.ref || github.sha }}", true),
        (
            "ref: ${{ github.event.pull_request.head.sha || github.sha }}",
            true,
        ),
        ("ref: ${{ needs.a.outputs.tag || github.sha }}", false),
        ("ref: ${{ env.TAG }}", false),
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

#[test]
fn a_text_inside_a_script_hides_only_itself() {
    let run = |file: &str| {
        of(&format!(
            "      - uses: actions/checkout@v4\n      - run: |\n          cat > a.txt <<'EOF'\n          \
             python scripts/other.py\n          EOF\n          cat <<-END\n          text\n            END\n          \
             read all <<< \"$A\"\n          python scripts/{file}\n"
        ))
    };
    assert_eq!(run("clean.py"), (0, 0));
    assert_eq!(run("cleen.py"), (1, 0));
}

#[test]
fn a_step_that_keeps_the_error_starts_the_script() {
    let run = |file: &str| {
        of(&format!(
            "      - uses: actions/checkout@v4\n      - run: |\n          code=0\n          \
             python3 scripts/{file} --repo \"${{A}}\" > out.md || code=$?\n"
        ))
    };
    assert_eq!(run("clean.py"), (0, 0));
    assert_eq!(run("cleen.py"), (1, 0));
}

#[test]
fn the_file_that_an_image_is_built_from() {
    let of = |uses: &str, file: &str| {
        let text = format!(
            "on:\n  schedule:\n    - cron: '0 3 * * *'\njobs:\n  a:\n    steps:\n      \
             - uses: actions/checkout@v4\n      - uses: {uses}\n        with:\n          file: {file}\n"
        );
        let found = compared(&[(".github/workflows/a.yml", &text), ("Dockerfile.base", "")]);
        (found.starts.wrong.len(), found.starts.not_compared.len())
    };
    let build = "docker/build-push-action@v6";
    assert_eq!(of(build, "./Dockerfile.base"), (0, 0));
    assert_eq!(of(build, "./Dockerfile.bsae"), (1, 0));
    assert_eq!(of(build, "${{ matrix.file }}"), (0, 0));
    // Another action may write the file.
    assert_eq!(of("acme/report@v1", "./Dockerfile.bsae"), (0, 0));
}

#[test]
fn the_nearest_file_counts_and_not_the_first() {
    let text = "on:\n  schedule:\n    - cron: '0 3 * * *'\njobs:\n  a:\n    steps:\n      \
                - uses: actions/checkout@v4\n      - run: python scripts/trage_report.py || code=$?\n";
    let found = compared(&[
        (".github/workflows/a.yml", text),
        ("scripts/mac_report.py", ""),
        ("scripts/triage_report.py", ""),
    ]);
    let near: Vec<_> = found.starts.wrong.iter().map(|w| w.other.clone()).collect();
    assert_eq!(near.len(), 1, "{found:#?}");
    let near = near[0].as_ref().map(|place| place.file.as_str());
    assert_eq!(near, Some("scripts/triage_report.py"));
}

#[test]
fn an_output_with_marks_and_a_program_that_starts_another() {
    let run = |before: &str, file: &str| {
        of(&format!(
            "      - uses: actions/checkout@v4\n      - run: |\n          {before}python3 scripts/{file}\n"
        ))
    };
    for before in [
        "echo 'text<<END'\n          ",
        "echo \"text<<END\" >> \"$GITHUB_OUTPUT\"\n          ",
        "vx ",
        "vx uv run --no-project ",
        "doppler run -- ",
        "op run --env-file=a -- ",
        "mise exec -- ",
    ] {
        assert_eq!(run(before, "clean.py"), (0, 0), "{before}");
        assert_eq!(run(before, "cleen.py"), (1, 0), "{before}");
    }
    assert_eq!(run("echo ", "cleen.py"), (0, 0));
}

#[test]
fn a_script_that_runs_in_an_image_with_the_repository_in_it() {
    let run = |start: &str, file: &str| {
        of(&format!(
            "      - uses: actions/checkout@v4\n      - run: docker run --rm {start}{file}\n"
        ))
    };
    for start in [
        "-v \"$PWD:/src\" -w /src acme/a:3 python scripts/",
        "-v \"$PWD:/src:ro\" acme/a:3 python /src/scripts/",
        "-v \"$PWD\":/src -w /src/scripts acme/a:3 python ",
        "--volume=${{ github.workspace }}:/src --workdir=/src acme/a:3 python scripts/",
        "-v $(pwd):/src -w /src acme/a:3 python scripts/",
        "-v $PWD/scripts:/jobs acme/a:3 python /jobs/",
        "-v $PWD:/src -w /src/scripts acme/a:3 python /src/scripts/",
    ] {
        assert_eq!(run(start, "clean.py"), (0, 0), "{start}");
        assert_eq!(run(start, "cleen.py"), (1, 0), "{start}");
    }
    // The script is one of the image, or lies in a folder that nothing shows.
    for start in [
        "acme/a:3 python scripts/",
        "-v \"$PWD:/src\" acme/a:3 python scripts/",
        "-v \"$PWD:/src\" -w /src acme/a:3 python /app/scripts/",
        "-v \"$PWD:/src\" -w /srcs acme/a:3 python scripts/",
        "-v cache:/src -w /src acme/a:3 python scripts/",
    ] {
        assert_eq!(run(start, "cleen.py"), (0, 0), "{start}");
    }
}

#[test]
fn a_flag_behind_the_script_is_one_of_the_script() {
    let run = |command: &str| {
        of(&format!(
            "      - uses: actions/checkout@v4\n      - run: {command}\n"
        ))
    };
    assert_eq!(run("python scripts/clean.py -e a"), (0, 0));
    assert_eq!(run("python scripts/cleen.py -e a"), (1, 0));
    assert_eq!(run("scripts/cleen.py -c a"), (1, 0));
    // The program stands on the line itself.
    assert_eq!(run("python -c 'print(1)' scripts/cleen.py"), (0, 0));
}
