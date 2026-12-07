#![allow(clippy::unwrap_used)]
//! `camerata inspect --export` refuses an inspection whose rule corpus did not load in full
//! (#628), naming the file, and writes no zip.
//!
//! The command line reads the corpus from `CAMERATA_CORPUS_PATH`, so each case points it at a
//! temp folder: a copy of the bundled corpus with one rule file broken, a folder that does not
//! exist and a folder that exists but holds no rule file. The run is floor only (no API key, so no model call and no spend), the same entry
//! point the other `inspect` e2e tests drive.

use std::path::Path;

use camerata::inspect_cmd::{run_inspect_with_key_presence, InspectArgs};
use camerata_server::llm::ProjectBackend;

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A one-file repo, committed, so the run has a commit to name.
fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/app.js"), "const a = 1;\n").unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["add", "."],
        &[
            "-c",
            "user.email=e2e@example.test",
            "-c",
            "user.name=e2e",
            "commit",
            "-q",
            "-m",
            "fixture",
        ],
    ] {
        let out = camerata_test_env::offline_command("git")
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    dir
}

fn args(repo: &Path, export: &Path) -> InspectArgs {
    InspectArgs {
        repo: repo.to_path_buf(),
        also_repos: Vec::new(),
        repo_names: Vec::new(),
        export: export.to_path_buf(),
        backend: ProjectBackend::Api,
        batch: false,
        realtime: false,
        model: None,
        calibration_model: None,
        fix_model: None,
        clone_judge_model: None,
        group_review_model: None,
        dup_check_model: None,
        rule_fit_model: None,
        escalation_rate: None,
        escalation_floor: None,
        full: true,
        verbose: false,
        max_cost_usd: None,
        efficiency: Vec::new(),
        client: "Example Client Ltd".to_string(),
        client_engagement: false,
        run_client_tooling: false,
        consensus: false,
        finder: Default::default(),
        exclude: Vec::new(),
    }
}

/// Run `camerata inspect --export` over `corpus` and return its refusal, checking no zip was
/// written.
async fn refusal_over(corpus: &Path) -> String {
    let state = tempfile::tempdir().unwrap();
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let _audit = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let _corpus = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", corpus);
    let repo = repo();
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("inspect.zip");
    let err = run_inspect_with_key_presence(args(repo.path(), &export), false)
        .await
        .expect_err("the export is refused");
    assert!(!export.exists(), "no zip is written");
    err.to_string()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_command_line_export_refuses_a_corpus_with_a_file_that_does_not_parse() {
    let root = tempfile::tempdir().unwrap();
    let corpus = root.path().join("principles");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../rules/principles"),
        &corpus,
    );
    let broken = corpus.join("universal/arch-dead-code-1.toml");
    let mut text = std::fs::read_to_string(&broken).unwrap();
    text.push_str("title = \"unterminated\n");
    std::fs::write(&broken, text).unwrap();

    let message = refusal_over(&corpus).await;
    assert!(
        message.contains(&format!(
            "The rule corpus did not load in full when this inspection started: {} was missing \
             or could not be parsed.",
            broken.display()
        )),
        "{message}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_command_line_export_refuses_a_missing_corpus_naming_the_folder() {
    let root = tempfile::tempdir().unwrap();
    let corpus = root.path().join("no-such-corpus");
    let message = refusal_over(&corpus).await;
    assert!(
        message.contains(&format!("the rule corpus folder {}", corpus.display())),
        "{message}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_command_line_export_refuses_an_empty_corpus_folder_naming_it() {
    let root = tempfile::tempdir().unwrap();
    let corpus = root.path().join("principles");
    std::fs::create_dir_all(corpus.join("universal")).unwrap();
    std::fs::write(corpus.join("README.md"), "Not a rule.\n").unwrap();
    let message = refusal_over(&corpus).await;
    assert!(
        message.contains(&format!(
            "The rule corpus did not load in full when this inspection started: the rule corpus \
             folder {} was missing or could not be parsed.",
            corpus.display()
        )),
        "{message}"
    );
}
