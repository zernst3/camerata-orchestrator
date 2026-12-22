#![allow(clippy::unwrap_used)]
//! A relative `--repo` keeps its clone folder as an operator root on resume (#592, after #557).
//!
//! `camerata inspect` hands the release gate the folders of the repos it read, so no client file
//! may name one. A run started with `--repo acme-repo` from one folder once saved that path as
//! typed, and a resume from another folder read it against the new current folder: the clone
//! folder the run had read was no longer the folder the gate looked for (or the resume read a
//! different folder of the same name). A run now saves each repo folder as an absolute path when
//! it starts, and a resume uses that folder, wherever it is run from.
//!
//! The current folder is process-wide, so the test runs again in a child process of its own
//! (`offline_command`, as every spawned test binary), which changes folders freely.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use async_trait::async_trait;
use camerata::inspect_cmd::plan_only::run_plan_only_with;
use camerata::inspect_cmd::{
    recheck_saved_inspect, resume_inspect, run_inspect_pipeline_with, InspectArgs, InspectError,
    InspectOutcome, Seams,
};
use camerata_server::llm::{LlmPort, LlmRequest, LlmResponse, ProjectBackend};

const CHILD: &str = "CAMERATA_TEST_REPO_ROOT_ON_RESUME_CHILD";

/// In the parent: run `name` again in a child and require that it passed. `true` in the parent.
fn delegated_to_child(name: &str) -> bool {
    if std::env::var_os(CHILD).is_some() {
        return false;
    }
    let out = camerata_test_env::offline_command(std::env::current_exe().unwrap())
        .args([name, "--exact", "--test-threads=1", "--nocapture"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "the child failed\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    true
}

/// A model that is never reachable: every part of the run fails like an unreachable provider, so
/// the run stops incomplete and is saved, and a resume of it stops the same way. No network, no
/// spend.
struct Unreachable;

#[async_trait]
impl LlmPort for Unreachable {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        Err(anyhow::Error::new(
            camerata_server::failure::LlmCallFailure::new(
                camerata_server::failure::FailureClass::Transport,
                "Anthropic API HTTP 529: overloaded",
            ),
        ))
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let reply = self.complete(req).await?;
        on_delta(&reply.text);
        Ok(reply)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The fixture repo, committed at a fixed time, in `dest`.
fn stage_fixture(dest: &Path) {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../server/tests/fixtures/e2e_report_repo");
    fn copy(src: &Path, dest: &Path) {
        std::fs::create_dir_all(dest).unwrap();
        for entry in std::fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let to = dest.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy(&entry.path(), &to);
            } else {
                std::fs::copy(entry.path(), to).unwrap();
            }
        }
    }
    copy(&root, dest);
    let git = |args: &[&str]| {
        let out = camerata_test_env::offline_command("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dest)
            .args(args)
            .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.email", "repo-root@camerata.local"]);
    git(&["config", "user.name", "Repo Root"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "fixture"]);
}

/// The fixture repo with `folder` written on the SQL line that fires the deterministic floor, so
/// the folder reaches the saved report and a recheck export the way a copied error would.
fn stage_fixture_naming_a_folder(dest: &Path, folder: &str) {
    stage_fixture(dest);
    std::fs::write(
        dest.join("src/db.rs"),
        format!(
            "pub fn find_user_query(user_id: &str) -> String {{\n    format!(\"SELECT * FROM \
             users WHERE id = {{user_id}} -- built at {folder}\")\n}}\n"
        ),
    )
    .unwrap();
    let git = |args: &[&str]| {
        let out = camerata_test_env::offline_command("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dest)
            .args(args)
            .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "names its folder"]);
}

/// Moves every folder the gate knows by itself (the home directory, the data folder, the temp
/// folder) away from where the fixture repo lives, so the only thing that can tell the gate about
/// the repo's clone folder is the folders the recheck hands it. Hold it for the whole test.
struct ElsewhereFolders {
    _root: tempfile::TempDir,
    _guards: Vec<camerata_test_env::EnvGuard>,
}

fn elsewhere_folders() -> ElsewhereFolders {
    let root = tempfile::tempdir().unwrap();
    for sub in ["home", "tmp", "data"] {
        std::fs::create_dir_all(root.path().join(sub)).unwrap();
    }
    let guards = vec![
        camerata_test_env::EnvGuard::set("HOME", root.path().join("home")),
        camerata_test_env::EnvGuard::set("TMPDIR", root.path().join("tmp")),
        camerata_test_env::EnvGuard::set("CAMERATA_DATA_DIR", root.path().join("data")),
    ];
    ElsewhereFolders {
        _root: root,
        _guards: guards,
    }
}

fn args(repo: &Path, export: &Path) -> InspectArgs {
    InspectArgs {
        repo: repo.to_path_buf(),
        also_repos: Vec::new(),
        repo_names: Vec::new(),
        export: export.to_path_buf(),
        backend: ProjectBackend::Api,
        batch: false,
        realtime: true,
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
        efficiency: vec![
            "warm_schedule=off".to_string(),
            "terse_output=off".to_string(),
        ],
        client: "Example Client Ltd".to_string(),
        // An internal run: a client run needs typst at its start, and the folder rule is the same.
        client_engagement: false,
        run_client_tooling: false,
        consensus: false,
        finder: Default::default(),
        exclude: Vec::new(),
    }
}

fn seams<'a>(llm: &'a Unreachable, sink: &'a Mutex<Vec<String>>) -> Seams<'a> {
    Seams {
        resume: None,
        llm: Some(llm),
        preflight_sink: Box::leak(Box::new(move |text: &str| {
            sink.lock().unwrap().push(text.to_string());
        })),
        tools: None,
    }
}

/// The saved run of a run the unreachable model stopped. An internal run that stopped for an
/// outage ends with nothing exported and its run kept; a run that ended any other way is a failure
/// of the test, named.
fn the_run_id(result: Result<InspectOutcome, InspectError>) -> String {
    match result {
        Ok(outcome) if outcome.export_zip_bytes == 0 && outcome.outage.is_some() => {
            outcome.run_id.expect("the run was saved")
        }
        Ok(outcome) => panic!(
            "expected a run stopped by the outage, got an export of {} bytes",
            outcome.export_zip_bytes
        ),
        Err(InspectError::IncompleteRun(run)) => run.run_id.clone().expect("the run was saved"),
        Err(other) => panic!("expected a run stopped by the outage, got {other}"),
    }
}

/// The folders the saved run `run_id` reads, as a resume restores them.
fn saved_repo_dirs(run_id: &str) -> Vec<PathBuf> {
    let record = camerata_server::run_store::read_record(run_id).unwrap();
    let args: InspectArgs = serde_json::from_value(record.args).unwrap();
    args.repo_dirs()
}

/// Everything the run writes outside its own temp folders is turned off or kept in them. The
/// child is offline, so its tooling folder is seeded with the real pins' stand-ins: the run finds
/// every tool ready and downloads nothing.
struct Env {
    _state: tempfile::TempDir,
    _tooling: tempfile::TempDir,
    _guards: Vec<camerata_test_env::EnvGuard>,
    _span: camerata_server::run_health::OutageSpanGuard,
}

async fn env() -> Env {
    let state = tempfile::tempdir().unwrap();
    let tooling = tempfile::tempdir().unwrap();
    camerata_server::pinned_tools::fixtures::seed_fakes_under_the_real_pins(tooling.path()).await;
    std::mem::forget(camerata_server::network_wait::InstantWaits::install());
    Env {
        _guards: vec![
            camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path()),
            camerata_test_env::EnvGuard::set(
                camerata_server::tool_provisioning::TOOLING_DIR_ENV,
                tooling.path(),
            ),
            camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1"),
            camerata_test_env::EnvGuard::set(
                camerata_server::scan_tools::DISABLE_SEMGREP_ENV_VAR,
                "1",
            ),
        ],
        _state: state,
        _tooling: tooling,
        _span: camerata_server::run_health::OutageSpanGuard::set(std::time::Duration::ZERO),
    }
}

/// Red first for #592: a run started with a relative `--repo` from folder A and resumed from
/// folder B still reads, and still hands the release gate, the clone folder in A.
#[tokio::test]
async fn a_relative_repo_started_in_one_folder_and_resumed_from_another_keeps_its_clone_folder() {
    if delegated_to_child(
        "a_relative_repo_started_in_one_folder_and_resumed_from_another_keeps_its_clone_folder",
    ) {
        return;
    }
    let _env = env().await;
    let root = tempfile::tempdir().unwrap();
    let start = root.path().join("start");
    let elsewhere = root.path().join("elsewhere");
    let clone = start.join("acme-repo");
    std::fs::create_dir_all(&elsewhere).unwrap();
    stage_fixture(&clone);
    let clone = clone.canonicalize().unwrap();
    std::fs::create_dir_all(root.path().join("out")).unwrap();
    let export = root.path().join("out").join("inspect.zip");
    let original = std::env::current_dir().unwrap();
    let llm = Unreachable;
    let sink = Mutex::new(Vec::new());

    // Start in A with the repo given relative to A.
    std::env::set_current_dir(&start).unwrap();
    let started = run_inspect_pipeline_with(
        args(Path::new("acme-repo"), &export),
        true,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        seams(&llm, &sink),
    )
    .await;
    let run_id = the_run_id(started);
    let saved = saved_repo_dirs(&run_id);

    // Resume from B, where `acme-repo` names nothing.
    std::env::set_current_dir(&elsewhere).unwrap();
    let resumed = resume_inspect(
        &run_id,
        &[],
        None,
        None,
        true,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        seams(&llm, &sink),
    )
    .await;
    // The operator roots the release gate builds from the saved folders, from B: the production
    // root builder, not a copy of its canonicalization.
    let roots_from_b = camerata_server::release_gate::operator_paths::roots(&saved);
    std::env::set_current_dir(&original).unwrap();

    // Compared canonical on both sides: the saved folder is joined, not resolved, so on a machine
    // whose temp folder is reached through a link it may spell the same folder another way.
    assert!(
        saved.len() == 1 && saved[0].is_absolute(),
        "the run saves the clone folder it reads as an absolute path: {saved:?}"
    );
    assert_eq!(
        saved[0].canonicalize().ok(),
        Some(clone.clone()),
        "the saved folder is the clone folder in A: {saved:?}"
    );
    let clone_root = clone.to_string_lossy().trim_end_matches('/').to_string();
    assert!(
        roots_from_b.contains(&clone_root),
        "from another folder the release gate still checks the clone folder in A ({clone_root}): \
         {roots_from_b:?}"
    );
    assert_eq!(
        the_run_id(resumed),
        run_id,
        "the resume read the clone folder in A and ran what remains of the same run"
    );
}

/// Rewrite the saved run `run_id` the way a build before #592 saved it: its repo folder as typed.
fn save_repo_as_typed(run_id: &str, typed: &str) {
    let file = camerata_server::run_store::runs_dir()
        .join(run_id)
        .join("run.json");
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    record["args"]["repo"] = serde_json::Value::String(typed.to_string());
    std::fs::write(&file, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
}

/// Round 2 of #592: `--recheck-saved` restores a run's arguments like a resume and a rerun do. A
/// run an older build saved with `--repo acme-repo` from folder A, rechecked from folder B that
/// holds a second clone of the same name, is refused in a plain sentence naming the folder. Read
/// as typed, the recheck would scan B's clone and hand B's folder to the release gate, so a path
/// to A's clone in the report would not be caught.
#[tokio::test]
async fn a_recheck_of_a_run_saved_with_a_relative_repo_is_refused_from_another_folder() {
    if delegated_to_child(
        "a_recheck_of_a_run_saved_with_a_relative_repo_is_refused_from_another_folder",
    ) {
        return;
    }
    let _env = env().await;
    let root = tempfile::tempdir().unwrap();
    let start = root.path().join("start");
    let elsewhere = root.path().join("elsewhere");
    stage_fixture(&start.join("acme-repo"));
    stage_fixture(&elsewhere.join("acme-repo"));
    std::fs::create_dir_all(root.path().join("out")).unwrap();
    let export = root.path().join("out").join("inspect.zip");
    let original = std::env::current_dir().unwrap();
    let llm = Unreachable;
    let sink = Mutex::new(Vec::new());

    std::env::set_current_dir(&start).unwrap();
    let started = run_inspect_pipeline_with(
        args(Path::new("acme-repo"), &export),
        true,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        seams(&llm, &sink),
    )
    .await;
    let run_id = the_run_id(started);
    save_repo_as_typed(&run_id, "acme-repo");

    std::env::set_current_dir(&elsewhere).unwrap();
    let rechecked = recheck_saved_inspect(
        &run_id,
        &[],
        None,
        None,
        None,
        false,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        seams(&llm, &sink),
    )
    .await;
    std::env::set_current_dir(&original).unwrap();

    match rechecked {
        Err(InspectError::Failed(why)) => assert_eq!(
            why,
            format!(
                "run {run_id} saved its repository folder as the relative path acme-repo, so \
                 Camerata cannot tell which folder the run read or keep that folder out of the \
                 client files. Start a new run"
            ),
            "the recheck refuses the relative saved folder in a plain sentence"
        ),
        Err(other) => panic!("expected the relative folder refusal, got {other}"),
        Ok(outcome) => panic!(
            "expected the relative folder refusal, got a recheck that wrote {} bytes",
            outcome.export_zip_bytes
        ),
    }
}

/// #897: `--recheck-saved` hands the release gate the folders the run recorded its repo folder
/// leading to, beside the saved repo folders. A recheck export that would name the recorded
/// clone folder is refused, and the refusal names the folder.
#[tokio::test]
async fn a_recheck_export_naming_the_repos_clone_folder_is_refused() {
    let name = "a_recheck_export_naming_the_repos_clone_folder_is_refused";
    if !camerata_test_env::typst_on_path_for(name) {
        return;
    }
    if delegated_to_child(name) {
        return;
    }
    let _env = env().await;
    let root = tempfile::tempdir().unwrap();
    let recorded = root.path().join("first").join("acme-repo");
    std::fs::create_dir_all(&recorded).unwrap();
    let recorded = recorded
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let clone = root.path().join("second").join("acme-repo");
    stage_fixture_naming_a_folder(&clone, &recorded);
    std::fs::create_dir_all(root.path().join("out")).unwrap();
    let export = root.path().join("out").join("inspect.zip");
    let recheck_export = root.path().join("out").join("recheck.zip");
    let llm = Unreachable;
    let sink = Mutex::new(Vec::new());
    let _elsewhere = elsewhere_folders();

    let started = run_inspect_pipeline_with(
        args(&clone, &export),
        true,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        seams(&llm, &sink),
    )
    .await;
    let run_id = the_run_id(started);
    // The run's record holds the folder its repo folder led to at the start (#897).
    let record_path = camerata_server::run_store::runs_dir()
        .join(&run_id)
        .join("run.json");
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&record_path).unwrap()).unwrap();
    record["repos"][0]["resolved"] = serde_json::Value::String(recorded.clone());
    std::fs::write(&record_path, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
    let report_path = camerata_server::run_store::runs_dir()
        .join(&run_id)
        .join(camerata_server::run_store::REPORT_FILE);
    let report = String::from_utf8_lossy(&std::fs::read(&report_path).unwrap()).into_owned();
    assert!(
        report.contains(&recorded),
        "the first run's report names the recorded folder: {recorded}"
    );

    let rechecked = recheck_saved_inspect(
        &run_id,
        &[],
        Some(recheck_export.clone()),
        None,
        None,
        false,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        seams(&llm, &sink),
    )
    .await;
    match rechecked {
        Err(InspectError::ReleaseBlocked(failure)) => {
            let text = failure.to_string();
            assert!(text.contains("operator paths kept out"), "{text}");
            assert!(text.contains(&recorded), "{text}");
        }
        Err(other) => panic!("expected the release gate to refuse the clone folder, got {other}"),
        Ok(outcome) => panic!(
            "expected the release gate to refuse the clone folder, got an export of {} bytes",
            outcome.export_zip_bytes
        ),
    }
    assert!(!recheck_export.exists(), "no zip is written");
}

/// PO ruling on #592: `--repo .` is now named for its folder, not `repo`. An exclusion pattern
/// written against the old name matches nothing, so the start is refused, and the refusal names
/// the pattern and says how to rewrite it.
#[tokio::test]
async fn an_old_repo_pattern_for_a_dot_repo_is_refused_with_its_rewrite() {
    if delegated_to_child("an_old_repo_pattern_for_a_dot_repo_is_refused_with_its_rewrite") {
        return;
    }
    let _env = env().await;
    let root = tempfile::tempdir().unwrap();
    let clone = root.path().join("acme-repo");
    stage_fixture(&clone);
    std::fs::create_dir_all(root.path().join("out")).unwrap();
    let export = root.path().join("out").join("inspect.zip");
    let original = std::env::current_dir().unwrap();
    let llm = Unreachable;
    let sink = Mutex::new(Vec::new());

    std::env::set_current_dir(&clone).unwrap();
    let mut dot = args(Path::new("."), &export);
    dot.exclude = vec!["repo/src/**".to_string()];
    let started = run_inspect_pipeline_with(
        dot,
        true,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        seams(&llm, &sink),
    )
    .await;
    std::env::set_current_dir(&original).unwrap();

    match started {
        Err(InspectError::Failed(why)) => {
            assert!(
                why.contains("\"repo/src/**\""),
                "the refusal names the pattern: {why}"
            );
            assert!(
                why.ends_with(
                    "\"repo/src/**\" names the repo repo, but --repo . is now named for its \
                     folder, acme-repo. Write it as \"acme-repo/src/**\""
                ),
                "the refusal says how to rewrite the pattern: {why}"
            );
        }
        Err(other) => panic!("expected the start refusal, got {other}"),
        Ok(outcome) => panic!(
            "expected the start refusal, got a run that wrote {} bytes",
            outcome.export_zip_bytes
        ),
    }
}

/// `--plan-only` names a `--repo .` repo the way the run does, so a pattern written for its folder
/// name is accepted by both, and an old `repo/...` pattern is refused by both with its rewrite.
#[tokio::test]
async fn a_plan_names_a_dot_repo_for_its_folder_as_the_run_does() {
    if delegated_to_child("a_plan_names_a_dot_repo_for_its_folder_as_the_run_does") {
        return;
    }
    let _env = env().await;
    let root = tempfile::tempdir().unwrap();
    let clone = root.path().join("acme-repo");
    stage_fixture(&clone);
    let export = root.path().join("inspect.zip");
    let original = std::env::current_dir().unwrap();

    std::env::set_current_dir(&clone).unwrap();
    let mut new_name = args(Path::new("."), &export);
    new_name.exclude = vec!["acme-repo/src/**".to_string()];
    let accepted = run_plan_only_with(new_name, true, &|_| {}).await;
    let mut old_name = args(Path::new("."), &export);
    old_name.exclude = vec!["repo/src/**".to_string()];
    let refused = run_plan_only_with(old_name, true, &|_| {}).await;
    std::env::set_current_dir(&original).unwrap();

    if let Err(why) = accepted {
        panic!("a pattern for the folder name is accepted by the plan: {why}");
    }
    match refused {
        Err(InspectError::Failed(why)) => assert!(
            why.ends_with(
                "\"repo/src/**\" names the repo repo, but --repo . is now named for its folder, \
                 acme-repo. Write it as \"acme-repo/src/**\""
            ),
            "the plan refuses the old pattern with its rewrite: {why}"
        ),
        Err(other) => panic!("expected the start refusal, got {other}"),
        Ok(()) => panic!("expected the start refusal, the plan accepted \"repo/src/**\""),
    }
}

/// Red first for #897: `--repo` names a link to the clone folder, and the link is moved to a
/// second clone of the same commit between start and resume. The run records the folder the link
/// led to when it started (the release gate keeps it as an operator root whatever the link does
/// later), and the resume is refused in a plain sentence naming the link and both folders: the
/// tree check alone passed the second clone, which the run never read.
#[cfg(unix)]
#[tokio::test]
async fn a_repo_link_moved_between_start_and_resume_is_refused_and_its_first_folder_is_kept() {
    if delegated_to_child(
        "a_repo_link_moved_between_start_and_resume_is_refused_and_its_first_folder_is_kept",
    ) {
        return;
    }
    let _env = env().await;
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("first").join("acme-repo");
    let second = root.path().join("second").join("acme-repo");
    stage_fixture(&first);
    stage_fixture(&second);
    let (first, second) = (
        first.canonicalize().unwrap(),
        second.canonicalize().unwrap(),
    );
    let link = root.path().join("acme-repo");
    std::os::unix::fs::symlink(&first, &link).unwrap();
    std::fs::create_dir_all(root.path().join("out")).unwrap();
    let export = root.path().join("out").join("inspect.zip");
    let llm = Unreachable;
    let sink = Mutex::new(Vec::new());

    let started = run_inspect_pipeline_with(
        args(&link, &export),
        true,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        seams(&llm, &sink),
    )
    .await;
    let run_id = the_run_id(started);
    let first_text = first.to_string_lossy().into_owned();
    let mut problems = Vec::new();

    // The run's record holds the folder the link led to at the start.
    let file = camerata_server::run_store::runs_dir()
        .join(&run_id)
        .join("run.json");
    let record: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let repo = &record["repos"][0];
    let holds_first = repo
        .as_object()
        .is_some_and(|fields| fields.values().any(|v| v.as_str() == Some(&first_text)));
    if !holds_first {
        problems.push(format!(
            "the run does not record the folder its --repo led to at the start ({first_text}): \
             {repo}"
        ));
    }

    // The link moves to the second clone, at the same commit with the same tree.
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&second, &link).unwrap();
    let resumed = resume_inspect(
        &run_id,
        &[],
        None,
        None,
        true,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        seams(&llm, &sink),
    )
    .await;
    match resumed {
        Err(InspectError::Failed(why)) => {
            let names = |p: &Path| why.contains(&p.display().to_string());
            if !(names(&link) && names(&first) && names(&second)) {
                problems.push(format!(
                    "the refusal does not name the link and both folders: {why}"
                ));
            }
        }
        Err(other) => problems.push(format!(
            "the resume was refused for another reason: {other}"
        )),
        Ok(outcome) => problems.push(format!(
            "the resume went ahead on the folder the link leads to now (run {:?})",
            outcome.run_id
        )),
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
