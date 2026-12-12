//! A source file a name rule left out breaks the build, and the run says so (the product owner's
//! ruling on #1026): it names the file, says the build likely broke because of it and names the
//! per-job opt-in, and the run with that opt-in copies the file in. Child of the runner tests, so
//! it runs over their fake container command line. The names below are made up.

use super::*;

/// A Python app whose `main.py` imports `session_token.py`, which the qualifier rule leaves out.
fn worktree_with_a_session_token_module() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let write = |rel: &str, body: &str| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    };
    write("pyproject.toml", "[project]\nname = \"acme-app\"\n");
    write("app/__init__.py", "");
    write("app/main.py", "from app.session_token import issue\n");
    write(
        "app/session_token.py",
        "def issue():\n    return 'made-up'\n",
    );
    dir
}

fn python_job(opt_in_files: Vec<String>) -> ContainerJob {
    ContainerJob {
        image: "python:3.12-bookworm".to_string(),
        install: None,
        build: Some("python -m compileall -q app".to_string()),
        test: "python -m pytest".to_string(),
        opt_in_files,
    }
}

#[tokio::test]
async fn a_left_out_session_token_module_is_named_as_why_the_build_broke_with_the_opt_in() {
    let cli = FakeCli::new(vec![Reply::Exit(
        1,
        "ModuleNotFoundError: No module named 'app.session_token'".to_string(),
    )]);
    let runner = ContainerCheckRunner::with_cli(Default::default(), python_job(vec![]), cli);
    let dir = worktree_with_a_session_token_module();
    let out = check(&runner, dir.path()).await.unwrap();
    assert_eq!(out.violated, vec![Phase::Build.rule()]);
    let said = &out.diagnostics;
    // The run names the file, says the build likely broke because of it and names the opt-in.
    assert!(
        said.contains(
            "The build likely broke because the container's copy left out source code: \
             app/session_token.py."
        ),
        "{said}"
    );
    assert!(said.contains("opt_in_files"), "{said}");
    assert!(said.contains("and run again"), "{said}");
    // The phase's own output is kept.
    assert!(
        said.contains("No module named 'app.session_token'"),
        "{said}"
    );
    assert!(!said.contains(['\u{2014}', '\u{2013}']), "{said}");
    let record = runner.last_record().expect("a record after the check");
    assert!(record.left_out.contains(&LeftOutFile {
        path: "app/session_token.py".to_string(),
        rule: ExclusionRule::QualifiedKeyOrTokenName,
    }));
    let kept = record
        .source_break_note
        .expect("the record keeps what the run said");
    assert!(kept.contains("app/session_token.py"), "{kept}");
    assert!(!kept.contains("app/main.py"), "a copied file is not named");
}

#[tokio::test]
async fn the_run_with_the_opt_in_copies_the_session_token_module_and_lists_it() {
    let cli = FakeCli::new(vec![ok(""), ok("1 passed")]);
    let runner = ContainerCheckRunner::with_cli(
        Default::default(),
        python_job(vec!["app/session_token.py".to_string()]),
        cli.clone(),
    );
    let dir = worktree_with_a_session_token_module();
    let out = check(&runner, dir.path()).await.unwrap();
    assert_eq!(out, CheckOutcome::clean());
    // The container's copy held the file when the build started.
    let held = cli.recorded.lock().unwrap().copy_files[0].clone();
    assert!(
        held.contains(&"app/session_token.py".to_string()),
        "{held:?}"
    );
    let record = runner.last_record().expect("a record after the check");
    assert_eq!(
        record.opted_in,
        vec![LeftOutFile {
            path: "app/session_token.py".to_string(),
            rule: ExclusionRule::QualifiedKeyOrTokenName,
        }]
    );
    assert!(record
        .opted_in_lines()
        .iter()
        .any(|l| l.contains("app/session_token.py")));
    assert!(record.left_out.is_empty(), "{:?}", record.left_out);
    assert_eq!(record.source_break_note, None);
}

#[tokio::test]
async fn a_failure_with_no_source_file_left_out_does_not_blame_the_copy() {
    let cli = FakeCli::new(vec![ok(""), Reply::Exit(1, "1 failed".to_string())]);
    let runner = ContainerCheckRunner::with_cli(Default::default(), python_job(vec![]), cli);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("pyproject.toml"), "[project]\n").unwrap();
    std::fs::write(dir.path().join("api_key2.txt"), "made-up").unwrap();
    let out = check(&runner, dir.path()).await.unwrap();
    assert_eq!(out.violated, vec![Phase::Test.rule()]);
    assert!(
        !out.diagnostics.contains("likely broke"),
        "a left-out file that is not source code is named, not blamed: {}",
        out.diagnostics
    );
    assert!(
        out.diagnostics.contains("api_key2.txt"),
        "{}",
        out.diagnostics
    );
    assert_eq!(runner.last_record().unwrap().source_break_note, None);
}

#[test]
fn the_source_note_names_every_file_in_the_record_and_bounds_the_diagnostics() {
    let left_out: Vec<LeftOutFile> = (0..25)
        .map(|i| LeftOutFile {
            path: format!("app/s{i:02}/session_token.py"),
            rule: ExclusionRule::QualifiedKeyOrTokenName,
        })
        .chain(std::iter::once(LeftOutFile {
            path: "config/api_key2.txt".to_string(),
            rule: ExclusionRule::KeyOrTokenNamedFile,
        }))
        .collect();
    let record = ContainerRunRecord {
        left_out,
        ..ContainerRunRecord::default()
    };
    let full = record.source_break_note(Phase::Test).expect("source files");
    assert!(
        full.starts_with(
            "The tests likely broke because the container's copy left out source files: \
             app/s00/session_token.py, app/s01/session_token.py"
        ),
        "{full}"
    );
    assert!(full.contains("app/s24/session_token.py"), "{full}");
    assert!(!full.contains("api_key2.txt"), "not source code: {full}");
    assert!(full.contains("To copy them in, add their paths"), "{full}");
    let summary = record.source_break_summary(Phase::Test).unwrap();
    assert!(summary.contains("app/s19/session_token.py"), "{summary}");
    assert!(!summary.contains("app/s20/session_token.py"), "{summary}");
    assert!(
        summary.contains("and 5 more, all named in the run record"),
        "{summary}"
    );
    assert!(!full.contains(", or"), "no serial comma: {full}");
}
