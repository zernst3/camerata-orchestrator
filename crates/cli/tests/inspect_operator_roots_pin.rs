//! `camerata inspect` tells the release gate the folders of the repos it read, so the gate's
//! clone-root check runs on the CLI export too (#557). A resumed run restores the arguments it
//! started with (the repo folders among them) and goes through the same pipeline and the same
//! export, so one call site covers a new run and a resume. Source pins: the export is the one
//! place that builds the package, and a later edit that drops the folders fails here.

const SOURCE: &str = include_str!("../src/inspect_cmd.rs");
const RECHECK: &str = include_str!("../src/inspect_cmd/recheck.rs");

fn body_of<'a>(start: &str) -> &'a str {
    let at = SOURCE.find(start).unwrap_or_else(|| panic!("{start}"));
    let rest = &SOURCE[at..];
    &rest[..rest.find("\n}\n").expect("the end of the function")]
}

#[test]
fn the_export_hands_the_gate_the_repo_folders_of_the_run() {
    let export = body_of("async fn release_product_export(");
    assert!(
        export.contains("options.operator_roots = repo_dirs"),
        "the CLI export must set operator_roots from the run's repo folders"
    );
    // #897: the folders the repo folders led to at the start are read before anything else.
    assert!(
        body_of("async fn run_inspect_pipeline_as(").contains(
            "let args = repo_folders::pinned(args, seams.resume.as_deref())?;\n    // #897: the \
             folders the repo folders lead to as this attempt starts, kept as operator roots\n    \
             // whatever a link in their path does later.\n    let resolved_at_start = \
             repo_folders::resolved_folders(&args);"
        ),
        "the pipeline must read the folders its repo folders lead to as it starts"
    );
    assert!(
        SOURCE.contains(
            "&repo_folders::operator_roots(\n            &args,\n            &repo_folders::resolved_folders_of_run(&resolved_at_start, store.as_ref()),\n        ),\n    )\n    .await\n    {\n        Ok(released) => released,"
        ),
        "the pipeline's export must pass the run's repo folders to release_product_export"
    );
}

#[test]
fn a_resume_runs_the_pipeline_on_the_arguments_the_run_saved() {
    // `resume_inspect` is `resume_inspect_controlled` on a fresh run control (#583).
    assert!(
        body_of("pub async fn resume_inspect(").contains("resume_inspect_controlled("),
        "resume_inspect must go through resume_inspect_controlled"
    );
    let resume = body_of("pub async fn resume_inspect_controlled(");
    assert!(
        resume.contains("repo_folders::saved_args(&run_id, &record.args)"),
        "a resume must restore the saved arguments, repo folders included, through the one \
         function that checks the saved folders (#592)"
    );
    assert!(
        resume.contains("run_inspect_pipeline_controlled("),
        "a resume must go through the pipeline whose export passes the repo folders"
    );
    // The pipeline a resume runs is the one whose export passes the repo folders.
    assert!(
        body_of("pub async fn run_inspect_pipeline_controlled(")
            .contains("run_inspect_pipeline_as("),
        "the controlled pipeline must be the one pipeline"
    );
    assert!(
        body_of("async fn run_inspect_pipeline_as(").contains(
            "&repo_folders::operator_roots(\n            &args,\n            &repo_folders::resolved_folders_of_run(&resolved_at_start, store.as_ref()),\n        ),\n    )\n    .await\n    {\n        Ok(released) => released,"
        ),
        "the pipeline must pass the run's repo folders to release_product_export"
    );
    // The folders it passes are absolute: the pipeline pins them before anything reads them, and a
    // rerun restores them through the same checked function (#592).
    assert!(
        body_of("async fn run_inspect_pipeline_as(")
            .contains("let args = repo_folders::pinned(args, seams.resume.as_deref())?;"),
        "the pipeline must make every repo folder absolute before it reads or saves one"
    );
    assert!(
        body_of("pub async fn rerun_deterministic_inspect(")
            .contains("repo_folders::saved_args(&run_id, &record.args)"),
        "a rerun must restore the saved arguments through the checked function"
    );
}

#[test]
fn a_recheck_restores_the_saved_arguments_through_the_checked_function() {
    // `--recheck-saved` is the third restore path, beside the resume and the rerun pinned above: a
    // run saved with a relative repo folder is refused there too, never read against the current
    // folder (#592).
    let at = RECHECK
        .find("async fn derive(")
        .expect("the recheck's derive");
    let rest = &RECHECK[at..];
    let derive = &rest[..rest.find("\n}\n").expect("the end of derive")];
    assert!(
        derive.contains("super::repo_folders::saved_args(&run_id, &record.args)"),
        "a recheck must restore the saved arguments through the checked function"
    );
    assert!(
        !derive.contains("serde_json::from_value(record.args"),
        "a recheck must not restore the saved arguments its own way"
    );
    // #897: the recheck's export keeps the folders the run recorded as roots.
    assert!(
        RECHECK.contains(
            "&super::repo_folders::operator_roots(\n            &args,\n            \
             &super::repo_folders::recorded_folders(&store.record().repos),\n        ),"
        ),
        "the recheck's export must hand the gate the folders the run recorded"
    );
}
