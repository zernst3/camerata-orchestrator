//! #587: an inspection reads its repository through gitoxide. A repository that is there but
//! cannot be read (here: a damaged index) must never give a silent empty answer: the report says
//! which read failed and why, as a coverage note on that repository.

use super::*;
use camerata_test_env::EnvGuard;

struct Fixture {
    state: AppState,
    _root: tempfile::TempDir,
    _env: Vec<EnvGuard>,
    _tools: crate::pinned_tools::fixtures::FakeTools,
}

/// A project over `acme/one`: a committed git folder whose index is then damaged.
fn with_a_damaged_index() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let repo = root.path().join("repo");
    std::fs::create_dir_all(repo.join("src")).unwrap();
    std::fs::write(repo.join("src/app.py"), "import os\nq = os.environ['Q']\n").unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .current_dir(&repo)
            .args(["-c", "user.name=Acme", "-c", "user.email=acme@example.com"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "fixture"]);
    std::fs::write(repo.join(".git").join("index"), b"DIRC acme damaged").unwrap();

    let env = vec![
        EnvGuard::set("CAMERATA_STATE_DIR", root.path().join("state")),
        EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1"),
        EnvGuard::set(crate::scan_tools::DISABLE_SEMGREP_ENV_VAR, "1"),
    ];
    let tools = crate::pinned_tools::fixtures::FakeTools::new();
    let state = AppState::new(Arc::new(InMemoryStoryStore::new())).with_tool_env(tools.env.clone());
    let project = state
        .projects
        .create("Acme", vec!["acme/one".to_string()])
        .unwrap();
    state
        .projects
        .set_backend(&project.id, crate::project::ProjectBackend::Cli)
        .unwrap();
    state
        .projects
        .set_client_engagement(&project.id, false, false)
        .unwrap();
    state
        .settings
        .set_repo_path("acme/one", Some(repo.to_string_lossy().into_owned()));
    Fixture {
        state,
        _root: root,
        _env: env,
        _tools: tools,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_repository_git_cannot_read_is_named_in_the_report_never_silent() {
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!(
            "SKIPPED a_repository_git_cannot_read_is_named_in_the_report_never_silent: it needs \
             a system git to build its fixture, and none is installed"
        );
        return;
    }
    let fx = with_a_damaged_index();
    let req: AuditReq = serde_json::from_value(serde_json::json!({
        "repos": ["acme/one"],
        "mode": "parallel",
        "incremental": false,
        "run_ai_review": false,
        "run_deterministic": true,
    }))
    .unwrap();
    // The app's scan job, its only scan start since #829 removed the synchronous route.
    let id = start_audit_job(&fx.state, req, AuditJobOptions::default()).await;
    let job = crate::cockpit_resume_tests::finished(&fx.state, &id).await;
    let report = job
        .report
        .unwrap_or_else(|| panic!("the job made a report: {} {:?}", job.status, job.message));
    let notes: Vec<&crate::onboard::CoverageNote> = report
        .coverage_notes
        .iter()
        .filter(|n| n.tool == crate::onboard::GIT_READ_PASS)
        .collect();
    let text = notes
        .iter()
        .map(|n| n.message.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        notes.iter().all(|n| n.repo.as_deref() == Some("acme/one")),
        "{text}"
    );
    assert!(
        text.contains("uncommitted changes could not be read"),
        "the dirty flag's failure is named: {text}\nall notes: {:?}",
        report.coverage_notes
    );
    assert!(
        text.contains("list of committed files could not be read"),
        "the tracked file list's failure is named: {text}"
    );
    for message in text.lines() {
        assert!(
            !message.contains('\u{2014}') && !message.contains('\u{2013}'),
            "no dashes in client text: {message}"
        );
    }
    // Unknown is never reported as clean.
    let stamp = &report.provenance.audited_refs[0];
    assert!(stamp.dirty, "an unreadable tree is not reported clean");
}
