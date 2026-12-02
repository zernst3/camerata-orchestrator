//! Round 2 review of #587: an app run with only the AI review on still provisions Typst before
//! any model call, as the command line does. Otherwise a paid run could finish and then fail its
//! PDF (offline, or after a failed download).
//!
//! Each test serves an AI-only scan with Camerata offline and no Typst installed, and a stand-in
//! `claude` that answers the version probe and leaves a mark if it is asked anything else. The
//! run must be refused on the missing Typst, with no mark.

use super::*;
use camerata_test_env::EnvGuard;

struct Fixture {
    state: AppState,
    tooling: std::path::PathBuf,
    mark: std::path::PathBuf,
    _root: tempfile::TempDir,
    _env: Vec<EnvGuard>,
}

/// A project over `acme/one` (a committed git folder), served offline over an empty tooling
/// folder, with a stand-in `claude`.
fn ai_only_offline_with_no_typst() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let repo = root.path().join("repo");
    std::fs::create_dir_all(repo.join("src")).unwrap();
    std::fs::write(repo.join("src/app.py"), "import os\nq = os.environ['Q']\n").unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .current_dir(&repo)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.email", "ai-only@camerata.local"]);
    git(&["config", "user.name", "AI Only Test"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "fixture"]);

    let mark = root.path().join("claude-was-asked");
    let claude = root.path().join("bin/claude");
    std::fs::create_dir_all(claude.parent().unwrap()).unwrap();
    std::fs::write(
        &claude,
        format!(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo '99.0.0 (Claude Code)'; exit 0; \
             fi\ntouch '{}'\nexit 1\n",
            mark.display()
        ),
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let env = vec![
        EnvGuard::set("CAMERATA_STATE_DIR", root.path().join("state")),
        // The dependency audit stays on: an AI-only run must not provision osv-scanner (it
        // would be refused on it first, since it sorts before Typst).
        EnvGuard::remove("CAMERATA_DISABLE_DEP_AUDIT"),
        EnvGuard::remove(crate::scan_tools::DISABLE_SEMGREP_ENV_VAR),
        // The stand-in comes first on PATH, where the version check and the transports look.
        EnvGuard::set(
            "PATH",
            format!(
                "{}:{}",
                claude.parent().unwrap().display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        ),
        // Any network call a regression made would fail at once, offline.
        EnvGuard::set("HTTPS_PROXY", "http://127.0.0.1:9"),
        EnvGuard::set("HTTP_PROXY", "http://127.0.0.1:9"),
    ];

    let fakes = crate::pinned_tools::fixtures::FakeTools::quiet();
    let tooling = root.path().join("tooling");
    let offline = crate::pinned_tools::ToolEnv::new(
        tooling.clone(),
        Some(fakes.platform),
        Arc::new(crate::pinned_tools::OfflineSource),
    )
    .with_pins({
        let pins = fakes.env.clone();
        move |a| pins.pins(a)
    });
    let state = AppState::new(Arc::new(InMemoryStoryStore::new())).with_tool_env(offline);
    let project = state
        .projects
        .create("AI only", vec!["acme/one".to_string()])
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
        tooling,
        mark,
        _root: root,
        _env: env,
    }
}

/// Only the AI review: no deterministic pass, so no scan tool is needed, only Typst.
fn ai_only_request() -> AuditReq {
    serde_json::from_value(serde_json::json!({
        "repos": ["acme/one"],
        "mode": "parallel",
        "incremental": false,
        "run_ai_review": true,
        "run_deterministic": false,
    }))
    .unwrap()
}

/// The refusal names Typst, says the run did not start and that nothing went to a model, and
/// names no tool of the deterministic pass (an AI-only run provisions none of them).
fn assert_refused_on_typst(message: Option<&str>) {
    let message = message.unwrap_or_default();
    assert!(
        message.contains("did not start")
            && message.contains("Nothing was sent to a model")
            && message.to_lowercase().contains("typst"),
        "an AI-only run is refused on the missing Typst before any model call: {message:?}"
    );
    for tool in ["osv-scanner", "ruff", "semgrep", "eslint"] {
        assert!(
            !message.contains(tool),
            "an AI-only run does not provision {tool}: {message:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn an_ai_only_synchronous_scan_provisions_typst_before_any_model_call() {
    let fx = ai_only_offline_with_no_typst();
    let Json(report) = onboard_audit(State(fx.state.clone()), Json(ai_only_request())).await;
    assert_refused_on_typst(report.ai_error.as_deref());
    assert!(!fx.mark.exists(), "no model was asked");
    assert!(report.actual_usage.is_none(), "nothing was spent");
    assert!(!fx.tooling.join("pinned").exists(), "nothing was installed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn an_ai_only_audit_job_provisions_typst_before_any_model_call() {
    let fx = ai_only_offline_with_no_typst();
    let id = start_audit_job(&fx.state, ai_only_request(), AuditJobOptions::default()).await;
    let started = std::time::Instant::now();
    let job = loop {
        let job = fx.state.jobs.get(&id).expect("the job exists");
        if job.status != "running" {
            break job;
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(120));
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    };
    assert_eq!(job.status, "failed", "{:?}", job.message);
    assert_refused_on_typst(job.message.as_deref());
    assert!(!fx.mark.exists(), "no model was asked");
    assert!(job.report.is_none(), "no report was made");
}

/// The one computation both app paths call: the deterministic pass's tools only when it runs, and
/// the PDF report's Typst either way.
#[test]
#[serial_test::serial(process_env)]
fn an_app_runs_tool_set_follows_its_deterministic_switch_and_always_holds_the_pdf() {
    let _dep = EnvGuard::remove("CAMERATA_DISABLE_DEP_AUDIT");
    let sources = vec![(
        "acme/one".to_string(),
        std::path::PathBuf::from("/home/acme/one"),
    )];
    let scope = crate::onboard::scope::ScanScope::default();
    let ai_only =
        crate::pinned_tools::required_tool_set_for_run(&sources, &[], None, &scope, false);
    assert_eq!(
        ai_only,
        crate::pinned_tools::RequiredTools {
            report_pdf: true,
            ..Default::default()
        },
        "an AI-only run needs Typst and nothing else"
    );
    let deterministic =
        crate::pinned_tools::required_tool_set_for_run(&sources, &[], None, &scope, true);
    assert_eq!(
        deterministic,
        crate::pinned_tools::required_tool_set(&sources, &[], None, &scope, true),
        "a deterministic run needs what the command line computes"
    );
    assert!(deterministic.dep_audit && deterministic.report_pdf);
    assert_eq!(
        crate::pinned_tools::required_tool_set_for_run(&[], &[], None, &scope, false),
        crate::pinned_tools::RequiredTools::default(),
        "no repository, no report"
    );
}
