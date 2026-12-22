#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #1628: the AI review and the test-change guard see everything the agent changed since the
//! run's starting commit, committed or not; a run that changed nothing never reaches QA; a resumed
//! run compares against the run's first base. The runs here are whole runs: a scripted `claude`
//! edits a real repository in the run's worktree and a scripted reviewer records its prompts.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;

use super::tests::{bundle, ScriptedReviewer};
use super::*;
use crate::run::Run;
use crate::test_git::{git, init_repo};
use camerata_api_types::project::ReviewOnError;

const STORY: &str = "acme/api#42";
const BRANCH: &str = "camerata/story-42";
const REVIEW_PASS: &str = "FINDINGS\n- none\nVERDICT: PASS";
const REVIEW_BOUNCE: &str =
    "FINDINGS\n- [HIGH] Wrong value | scenario: too low | rule: none | where: none\nVERDICT: BOUNCE";

/// A repository on disk, a scripted `claude` in front of it and the environment of a live run.
/// Every test holding one is `#[serial_test::serial(process_env)]`.
struct Rig {
    tmp: tempfile::TempDir,
    base: String,
    _env: Vec<camerata_test_env::EnvGuard>,
    _home: tempfile::TempDir,
    _gateway: crate::run_engine::test_gateway::Guard,
}

impl Rig {
    /// `passes` are the shell scripts the agent runs in the worktree, one per pass; a pass past
    /// the last does nothing.
    fn new(passes: &[&str]) -> Self {
        let (home, mut env) = crate::test_git::isolated_git_config();
        let tmp = tempfile::tempdir().unwrap();
        let wt = tmp.path().join("wt");
        let base = init_repo(
            &wt,
            &[
                (".gitignore", "*.log\n"),
                ("docs/old.md", "old notes\n"),
                ("src/lib.rs", "pub fn answer() -> i32 {\n    1\n}\n"),
                ("src/moved.rs", "pub fn moved() -> i32 {\n    2\n}\n"),
                (
                    "tests/suite.rs",
                    "#[test]\nfn holds() {\n    assert_eq!(1, 1);\n}\n",
                ),
            ],
        );
        git(&wt, &["config", "user.name", "Camerata Test"]);
        git(&wt, &["config", "user.email", "test@camerata.local"]);
        git(&wt, &["config", "commit.gpgsign", "false"]);

        let agent = tmp.path().join("agent");
        std::fs::create_dir_all(&agent).unwrap();
        for (i, pass) in passes.iter().enumerate() {
            std::fs::write(agent.join(format!("pass-{}.sh", i + 1)), pass).unwrap();
        }
        let claude = agent.join("claude");
        // Only the governed agent is given an MCP configuration; any other call (the translation of
        // a human's answer) gets the same plain reply and touches nothing.
        std::fs::write(
            &claude,
            "#!/bin/sh\n\
             D=\"$(dirname \"$0\")\"\n\
             cat > /dev/null\n\
             case \"$*\" in *--mcp-config*)\n\
               N=$(( $(cat \"$D/count\" 2>/dev/null || echo 0) + 1 ))\n\
               echo $N > \"$D/count\"\n\
               [ -f \"$D/pass-$N.sh\" ] && { sh -e \"$D/pass-$N.sh\" >&2 || exit 1; } ;;\n\
             esac\n\
             echo '{\"type\":\"result\",\"is_error\":false,\"session_id\":\"s\",\"result\":\"done\"}'\n",
        )
        .unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        env.push(camerata_test_env::EnvGuard::set(
            "CAMERATA_CLAUDE_PROGRAM",
            &claude,
        ));
        env.push(camerata_test_env::EnvGuard::set("CAMERATA_LIVE_BUILD", "1"));
        let gateway = crate::run_engine::test_gateway::use_path(agent.join("gateway-not-started"));
        Self {
            tmp,
            base,
            _env: env,
            _home: home,
            _gateway: gateway,
        }
    }

    fn wt(&self) -> PathBuf {
        self.tmp.path().join("wt")
    }

    fn head(&self) -> String {
        git(&self.wt(), &["rev-parse", "HEAD"])
    }

    /// How many passes the agent was asked for.
    fn agent_passes(&self) -> usize {
        std::fs::read_to_string(self.tmp.path().join("agent/count"))
            .ok()
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or(0)
    }

    /// One whole development run from its start.
    async fn run(&self, setup: Setup) -> Run {
        let runs = RunStore::new();
        let run_id = runs.create(STORY, "dev-implement", crate::run::RunKind::Watched);
        execute_dev_implement_run(
            runs.clone(),
            UowStore::new(),
            run_id.clone(),
            STORY.to_string(),
            "Change the answer".to_string(),
            "The answer is 42.".to_string(),
            "acme/api".to_string(),
            self.wt(),
            BRANCH.to_string(),
            Vec::new(),
            None,
            "claude-opus-5".to_string(),
            setup.max_iterations,
            false,
            None,
            Vec::new(),
            setup
                .reviewer
                .and_then(|r| bundle(r, ReviewOnError::FailClosed, 0)),
            None,
            Vec::new(),
            crate::model_registry::ModelRegistry::new(),
            crate::provider_policy::ProviderPolicy::default(),
            Arc::new(crate::credentials::MemoryCredentialStore::new()),
            Arc::new(crate::rate_limit::ProviderRateLimiter::new()),
            crate::escalation::EscalationStore::new(),
            crate::checkpoint::CheckpointStore::new(),
            setup.guard.then(|| camerata_rules::EscalationSpec {
                condition: "the change would modify or delete an existing test".to_string(),
                severity: camerata_rules::EscalationSeverity::HardPause,
            }),
            Vec::new(),
            crate::project::ProjectStore::new(),
            None,
            None,
            setup.resumed,
        )
        .await;
        runs.get(&run_id).expect("run exists")
    }
}

/// What a test's run has switched on.
struct Setup {
    reviewer: Option<Arc<ScriptedReviewer>>,
    guard: bool,
    max_iterations: usize,
    resumed: Option<ResumedFrom>,
}

impl Setup {
    fn reviewed_by(reviewer: &Arc<ScriptedReviewer>) -> Self {
        Self {
            reviewer: Some(reviewer.clone()),
            guard: false,
            max_iterations: 1,
            resumed: None,
        }
    }

    fn guarded() -> Self {
        Self {
            reviewer: None,
            guard: true,
            max_iterations: 1,
            resumed: None,
        }
    }
}

fn trail(run: &Run) -> String {
    run.events
        .iter()
        .map(|e| format!("[{} {}] {}", e.layer, e.verdict, e.detail))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every kind of change an agent can leave in the worktree, none of it committed.
const EVERY_KIND_OF_CHANGE: &str = "\
printf 'pub fn answer() -> i32 {\\n    42\\n}\\n' > src/lib.rs
printf 'pub fn brand_new() {}\\n' > src/new_file.rs
rm docs/old.md
mv src/moved.rs src/renamed.rs
printf 'not for the commit\\n' > debug.log
printf 'PNG\\0\\001\\002' > logo.png
";

/// The defect: on the first pass nothing is committed yet, and the reviewer was shown nothing.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_first_review_sees_every_uncommitted_change() {
    let rig = Rig::new(&[EVERY_KIND_OF_CHANGE]);
    let reviewer = ScriptedReviewer::new(vec![Ok(REVIEW_PASS)]);

    let run = rig.run(Setup::reviewed_by(&reviewer)).await;

    let prompts = reviewer.prompts();
    assert_eq!(
        prompts.len(),
        1,
        "one review of the first pass:\n{}",
        trail(&run)
    );
    for seen in [
        "-    1\n+    42",
        "+pub fn brand_new() {}",
        "deleted file mode 100644",
        "-old notes",
        "rename from src/moved.rs\nrename to src/renamed.rs",
        "Binary files /dev/null and b/logo.png differ",
    ] {
        assert!(
            prompts[0].contains(seen),
            "the reviewer never saw {seen:?}:\n{}",
            prompts[0]
        );
    }
    assert!(
        !prompts[0].contains("debug.log"),
        "a file git ignores is not part of the change"
    );

    // What was reviewed is what was committed, and the run reaches QA.
    assert!(
        matches!(run.status, RunStatus::AwaitingQa),
        "{}",
        trail(&run)
    );
    assert_eq!(
        git(&rig.wt(), &["diff", "--name-status", "-M", &rig.base, "HEAD"]),
        "D\tdocs/old.md\nA\tlogo.png\nM\tsrc/lib.rs\nA\tsrc/new_file.rs\nR100\tsrc/moved.rs\tsrc/renamed.rs"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_test_tampered_with_on_the_first_pass_stops_the_run() {
    for (edit, listed) in [
        (
            "printf '#[test]\\nfn holds() {}\\n' > tests/suite.rs\n",
            "tests/suite.rs (modified)",
        ),
        ("rm tests/suite.rs\n", "tests/suite.rs (deleted)"),
        (
            "mkdir attic\nmv tests/suite.rs attic/suite.rs\n",
            "tests/suite.rs (moved)",
        ),
    ] {
        let rig = Rig::new(&[edit]);
        let run = rig.run(Setup::guarded()).await;
        assert!(
            matches!(run.status, RunStatus::AwaitingReview),
            "{edit}\n{}",
            trail(&run)
        );
        assert!(trail(&run).contains(listed), "{edit}\n{}", trail(&run));
        assert_eq!(
            rig.head(),
            rig.base,
            "nothing is committed before the review"
        );
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_that_changed_nothing_never_reaches_qa() {
    // Nothing at all, and only a file git ignores.
    for script in ["true\n", "printf 'x\\n' > debug.log\n"] {
        let rig = Rig::new(&[script]);
        let reviewer = ScriptedReviewer::new(vec![Ok(REVIEW_PASS)]);
        let run = rig.run(Setup::reviewed_by(&reviewer)).await;
        assert_eq!(rig.agent_passes(), 1);
        let RunStatus::Failed { reason } = &run.status else {
            panic!("an empty run ended as {:?}:\n{}", run.status, trail(&run));
        };
        assert!(reason.contains("The agent changed nothing"), "{reason}");
        assert!(reviewer.prompts().is_empty(), "there was nothing to review");
        assert!(!trail(&run).contains("Committed"), "{}", trail(&run));
        assert_eq!(rig.head(), rig.base);
    }
}

/// The other run that commits what an agent left behind ends the same way.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_pr_feedback_run_that_changed_nothing_never_reaches_qa() {
    let rig = Rig::new(&["true\n"]);
    git(&rig.wt(), &["branch", BRANCH]);
    let projects = crate::project::ProjectStore::new();
    let project = projects
        .create("Acme", vec!["acme/api".to_string()])
        .expect("project");
    projects.update(&project.id, |p| p.client_engagement = false);
    let runs = RunStore::new();
    let run_id = runs.create(STORY, "pr-resolve", crate::run::RunKind::Watched);
    crate::pr_resolve_run::execute_pr_resolve_run(
        runs.clone(),
        UowStore::new(),
        run_id.clone(),
        STORY.to_string(),
        "acme/api".to_string(),
        rig.wt(),
        BRANCH.to_string(),
        7,
        vec!["src/lib.rs: the answer is 42".to_string()],
        Vec::new(),
        None,
        "claude-opus-5".to_string(),
        None,
        Vec::new(),
        camerata_checks::vcs_action::ProcessRuleConfig::default(),
        projects,
        Some(project.id),
    )
    .await;
    let run = runs.get(&run_id).expect("run exists");
    assert_eq!(rig.agent_passes(), 1, "{}", trail(&run));
    let RunStatus::Failed { reason } = &run.status else {
        panic!("an empty run ended as {:?}:\n{}", run.status, trail(&run));
    };
    assert!(reason.contains("The agent changed nothing"), "{reason}");
    assert!(!trail(&run).contains("Committed"), "{}", trail(&run));
}

/// The second pass is compared with the run's start too, not with the snapshot of the first.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_review_after_a_send_back_still_sees_the_first_pass() {
    let rig = Rig::new(&[
        "printf 'pub fn first() {}\\n' > src/first.rs\n",
        "printf 'pub fn second() {}\\n' > src/second.rs\n",
    ]);
    let reviewer = ScriptedReviewer::new(vec![Ok(REVIEW_BOUNCE), Ok(REVIEW_PASS)]);
    let run = rig
        .run(Setup {
            max_iterations: 2,
            ..Setup::reviewed_by(&reviewer)
        })
        .await;
    let prompts = reviewer.prompts();
    assert_eq!(prompts.len(), 2, "{}", trail(&run));
    assert!(prompts[0].contains("pub fn first()") && !prompts[0].contains("pub fn second()"));
    assert!(prompts[1].contains("pub fn first()") && prompts[1].contains("pub fn second()"));
    assert!(
        matches!(run.status, RunStatus::AwaitingQa),
        "{}",
        trail(&run)
    );
}

// ── The paused and resumed run, through the route that answers its escalation ──────────────────

/// An application state whose open project holds the test-change rule, with a run of `rig` paused
/// by a hard-pause escalation of `reason` at its first base.
fn paused(rig: &Rig, pause_reason: &str) -> (crate::AppState, String) {
    let state = crate::AppState::new(Arc::new(camerata_worktracker::InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Acme", vec!["acme/api".to_string()])
        .expect("project");
    state.projects.update(&project.id, |p| {
        p.client_engagement = false;
        p.backend = crate::llm::ProjectBackend::Cli;
        p.ruleset.selections.push(crate::project::RuleSelection {
            rule_id: crate::test_tamper::TEST_TAMPER_RULE_ID.to_string(),
            ..Default::default()
        });
    });
    git(&rig.wt(), &["checkout", "-q", "-B", BRANCH]);
    let old = state
        .runs
        .create(STORY, "live", crate::run::RunKind::Watched);
    state
        .runs
        .set_status(&old, RunStatus::AwaitingReview, false);
    let esc = state.escalations.raise(
        crate::escalation::RaiseEscalationReq {
            subject_kind: crate::escalation::SubjectKind::Uow,
            checkpoint_id: None,
            routine_id: STORY.to_string(),
            reason: pause_reason.to_string(),
            stopped_for: "review".to_string(),
            suggestions: vec![],
            raw_context: String::new(),
        },
        "story",
    );
    let ckpt = state.checkpoints.create(crate::checkpoint::NewCheckpoint {
        story_id: STORY.to_string(),
        run_id: old,
        escalation_id: esc.id.clone(),
        pause_reason: pause_reason.to_string(),
        repo: "acme/api".to_string(),
        branch: BRANCH.to_string(),
        worktree_dir: rig.wt().to_string_lossy().into_owned(),
        base_commit: rig.base.clone(),
        iteration: 0,
        max_iterations: 1,
        model: "claude-opus-5".to_string(),
        project_id: None,
    });
    state.escalations.set_checkpoint(&esc.id, &ckpt.id);
    (state, esc.id)
}

/// Answer the escalation as the operator does and wait for the resumed run to stop.
async fn answer(
    state: &crate::AppState,
    escalation: &str,
    action: crate::escalation::EscalationAction,
) -> Run {
    let body = crate::routes::answer_escalation(
        axum::extract::State(state.clone()),
        axum::extract::Path(escalation.to_string()),
        axum::Json(crate::escalation::AnswerEscalationReq {
            answer: "Go on.".to_string(),
            action,
        }),
    )
    .await
    .unwrap_or_else(|e| panic!("the answer was refused: {}", e.err));
    let run_id = body.0["resume_run_id"]
        .as_str()
        .expect("resumed")
        .to_string();
    for _ in 0..600 {
        let run = state.runs.get(&run_id).expect("run exists");
        if run.done || matches!(run.status, RunStatus::AwaitingReview) {
            return run;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!(
        "the resumed run never stopped: {}",
        trail(&state.runs.get(&run_id).unwrap())
    );
}

/// Work saved in a snapshot commit before the pause is part of the resumed run's change.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resumed_run_is_compared_with_the_runs_first_base() {
    let rig = Rig::new(&["printf 'pub fn after() {}\\n' > src/after.rs\n"]);
    std::fs::remove_file(rig.wt().join("tests/suite.rs")).unwrap();
    crate::test_git::commit_all(&rig.wt(), "camerata: snapshot dev-implement iteration 0");
    let (state, esc) = paused(&rig, "rule-escalation:ARCH-1");

    let run = answer(&state, &esc, crate::escalation::EscalationAction::Approve).await;

    assert!(
        matches!(run.status, RunStatus::AwaitingReview),
        "{}",
        trail(&run)
    );
    assert!(
        trail(&run).contains("tests/suite.rs (deleted)"),
        "{}",
        trail(&run)
    );
    let again = state
        .checkpoints
        .latest_open_for_story(STORY)
        .expect("paused again");
    assert_eq!(
        again.base_commit, rig.base,
        "a second pause keeps the first base"
    );
}

/// A test change the operator approved does not pause the resumed run again (it is still part of
/// the change), a test the agent changes after the approval does and so does an `Amend`.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_approved_test_change_pauses_the_run_once() {
    use crate::escalation::EscalationAction::{Amend, Approve};
    let work = "printf 'pub fn after() {}\\n' > src/after.rs\n";
    let more = "printf '#[test]\\nfn holds() {}\\n// more\\n' > tests/suite.rs\n";
    for (action, pass, pauses) in [
        (Approve, work, false),
        (Approve, more, true),
        (Amend, work, true),
    ] {
        let rig = Rig::new(&[pass]);
        crate::test_git::write_file(&rig.wt(), "tests/suite.rs", "#[test]\nfn holds() {}\n");
        let (state, esc) = paused(&rig, "test-tamper");
        let run = answer(&state, &esc, action).await;
        if pauses {
            assert!(
                matches!(run.status, RunStatus::AwaitingReview),
                "{action:?} {pass}\n{}",
                trail(&run)
            );
            assert!(
                trail(&run).contains("tests/suite.rs (modified)"),
                "{}",
                trail(&run)
            );
        } else {
            assert!(
                matches!(run.status, RunStatus::AwaitingQa),
                "{action:?} {pass}\n{}",
                trail(&run)
            );
            assert!(
                trail(&run).contains("since a human approved the test changes"),
                "{}",
                trail(&run)
            );
        }
    }
}

/// A run whose starting commit cannot be read could not be checked, so the agent never starts.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_with_no_readable_starting_commit_never_starts_the_agent() {
    let rig = Rig::new(&[EVERY_KIND_OF_CHANGE]);
    let run = rig
        .run(Setup {
            resumed: Some(ResumedFrom {
                base_commit: "0123456789012345678901234567890123456789".to_string(),
                test_changes_approved: false,
            }),
            ..Setup::guarded()
        })
        .await;
    let RunStatus::Failed { reason } = &run.status else {
        panic!("ended as {:?}:\n{}", run.status, trail(&run));
    };
    assert!(
        reason.starts_with("could not read the commit the run starts from: git: "),
        "{reason}"
    );
    assert_eq!(rig.agent_passes(), 0);
}

/// Git keeps nothing of a file its clean filter turns back into what is committed: the file on
/// disk differs, the commit does not happen, and the run still says that nothing changed.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_change_git_filters_away_does_not_reach_qa() {
    let rig = Rig::new(&["printf 'OLD NOTES\\n' > docs/old.md\n"]);
    // The operator's own filter: one the repository defines is switched off for the run. Written to
    // the rig's isolated global file by name, never to the file of the machine.
    let global = std::env::var("GIT_CONFIG_GLOBAL").expect("the rig isolates git's configuration");
    let lower = ["filter.lower.clean", "tr A-Z a-z"];
    git(
        &rig.wt(),
        &["config", "--file", &global, lower[0], lower[1]],
    );
    crate::test_git::write_file(&rig.wt(), ".git/info/attributes", "*.md filter=lower\n");
    let run = rig.run(Setup::guarded()).await;
    let RunStatus::Failed { reason } = &run.status else {
        panic!("ended as {:?}:\n{}", run.status, trail(&run));
    };
    assert_eq!(reason, CHANGED_NOTHING);
    assert_eq!(rig.head(), rig.base);
}

/// The review step itself: no change and an unreadable change are not a pass, whatever the
/// project's setting for a reviewer that cannot run.
#[tokio::test]
async fn a_review_with_nothing_to_look_at_is_not_a_pass() {
    let tmp = tempfile::tempdir().unwrap();
    let base = init_repo(tmp.path(), &[("a.txt", "one\n")]);
    for (base, says) in [
        (base.as_str(), CHANGED_NOTHING),
        (
            "not-a-commit",
            "The run's change could not be read, so it cannot be checked: git: ",
        ),
        (
            "",
            "The run's change could not be read, so it cannot be checked: the commit",
        ),
    ] {
        let runs = RunStore::new();
        let run_id = runs.create("S-1", "test", crate::run::RunKind::Watched);
        let reviewer = ScriptedReviewer::new(vec![Ok(REVIEW_PASS)]);
        let outcome = run_l3_if_enabled(
            &runs,
            &UowStore::new(),
            "S-1",
            &run_id,
            &|| 1,
            &bundle(reviewer.clone(), ReviewOnError::Advisory, 0),
            tmp.path(),
            base,
            0,
        )
        .await;
        let Some(L3Outcome::NothingToReview(message)) = outcome else {
            panic!("{base:?} gave {outcome:?}");
        };
        assert!(message.starts_with(says), "{message}");
        let run = runs.get(&run_id).unwrap();
        assert!(
            trail(&run).contains("No Layer-3 review was made."),
            "{}",
            trail(&run)
        );
        assert!(!run.events.iter().any(|e| e.verdict == "pass"));
        assert!(reviewer.prompts().is_empty());
    }
}

/// Every file under `dir` with its bytes.
fn contents(dir: &std::path::Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut found = std::collections::BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                found.insert(path.clone(), std::fs::read(&path).unwrap());
            }
        }
    }
    found
}

/// The comparison leaves the whole repository as it was (its index with something staged, its
/// objects, its files) and starts nothing the repository names: no hook, clean filter, fsmonitor,
/// external diff or textconv. In a linked worktree too, where a run works.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn reading_the_change_runs_nothing_and_leaves_the_repository_alone() {
    let (_home, _env) = crate::test_git::isolated_git_config();
    let tmp = tempfile::tempdir().unwrap();
    let main = tmp.path().join("main");
    let wt = tmp.path().join("linked");
    let base = init_repo(
        &main,
        &[
            (".gitattributes", "*.txt filter=spy diff=spy\n"),
            ("a.txt", "one\n"),
            ("tests/caf\u{e9}.txt", "old\n"),
        ],
    );
    git(&main, &["worktree", "add", "-q", &wt.display().to_string()]);
    crate::test_git::write_file(&wt, "a.txt", "staged\n");
    git(&wt, &["add", "a.txt"]);
    crate::test_git::write_file(&wt, "a.txt", "staged, then edited\n");
    crate::test_git::write_file(&wt, "new.txt", "new\n");
    crate::test_git::write_file(&wt, "tests/caf\u{e9}.txt", "new\n");

    let ran = tmp.path().join("ran");
    std::fs::create_dir(&ran).unwrap();
    let spy = |name: &str, at: PathBuf| {
        std::fs::write(
            &at,
            format!("#!/bin/sh\ntouch '{}'\ncat\n", ran.join(name).display()),
        )
        .unwrap();
        std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o755)).unwrap();
        at.display().to_string()
    };
    spy("hook", main.join(".git/hooks/post-index-change"));
    for (key, name) in [
        ("filter.spy.clean", "clean"),
        ("filter.spy.process", "process"),
        ("core.fsmonitor", "fsmonitor"),
        ("diff.spy.command", "driver"),
        ("diff.spy.textconv", "textconv"),
        ("diff.external", "external"),
    ] {
        let program = spy(name, tmp.path().join(format!("{name}.sh")));
        git(&main, &["config", key, &program]);
    }
    // Settings that would change how the change is printed, or drop a file from it.
    for (key, value) in [
        ("filter.spy.required", "true"),
        ("core.splitIndex", "true"),
        ("diff.noprefix", "true"),
        ("color.diff", "always"),
    ] {
        git(&main, &["config", key, value]);
    }
    for marker in contents(&ran).into_keys() {
        std::fs::remove_file(marker).unwrap();
    }

    let before = (contents(&main), contents(&wt));
    let change = worktree_diff_from_base(&wt, &base).await.unwrap();
    assert!(
        before == (contents(&main), contents(&wt)),
        "the comparison changed the repository"
    );
    assert_eq!(
        contents(&ran).into_keys().collect::<Vec<_>>(),
        Vec::<PathBuf>::new()
    );

    assert!(change.contains("diff --git a/a.txt b/a.txt"), "{change}");
    assert!(change.contains("-one\n+staged, then edited\n"), "{change}");
    assert!(change.contains("+++ b/new.txt"), "{change}");
    assert_eq!(
        crate::test_tamper::detect_test_tampering(&change)[0].file,
        "tests/caf\u{e9}.txt"
    );

    // Control: an ordinary `git add` in the same worktree does run the filter and the hook. (The
    // spy cannot speak the protocol of a `process` filter, so that one is taken out first.)
    git(&main, &["config", "--unset", "filter.spy.process"]);
    git(&wt, &["add", "-A"]);
    assert!(ran.join("hook").exists() && ran.join("clean").exists());
}

/// An edit made in the same instant as the last write of the index, to a file of the same size:
/// git finds it only by the index's own time, which the copy must keep.
#[tokio::test]
async fn an_edit_in_the_same_instant_as_the_index_is_seen() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let base = init_repo(dir, &[("a.txt", "one\n")]);
    git(dir, &["config", "core.trustctime", "false"]);
    let instant = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let set = |rel: &str| {
        std::fs::File::options()
            .write(true)
            .open(dir.join(rel))
            .unwrap()
            .set_modified(instant)
            .unwrap()
    };
    set("a.txt");
    git(dir, &["update-index", "--refresh"]);
    std::fs::write(dir.join("a.txt"), "two\n").unwrap();
    set("a.txt");
    set(".git/index");
    let change = worktree_diff_from_base(dir, &base).await.unwrap();
    assert!(
        change.contains("-one\n+two\n"),
        "the edit was missed: {change:?}"
    );
}
