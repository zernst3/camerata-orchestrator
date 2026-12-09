//! The runner over a fake container command line: phases, timeout kill, redaction, fail closed.
//! No container is started; the real arm64 run is the Mac gate's.

use super::policy::ProbeAnswer;
use super::test_support::{engine_ok, DoneRemoval};
use super::*;
use std::sync::Mutex;
use std::time::Duration;

/// What the fake answers for one phase.
#[derive(Clone)]
enum Reply {
    Exit(i32, String),
    /// Never finishes: only the runner's timeout ends it.
    Hang,
    CannotStart,
    /// The CLI died by a signal (no exit code).
    Signal,
}

#[derive(Default)]
struct Recorded {
    runs: Vec<CliInvocation>,
    /// What the mount source held when each phase started.
    copy_had_marker: Vec<bool>,
    copy_dirs: Vec<std::path::PathBuf>,
    removed: Vec<String>,
    /// Every probe asked, as the command line it would be.
    probes: Vec<String>,
}

struct FakeCli {
    replies: Mutex<Vec<Reply>>,
    recorded: Mutex<Recorded>,
    remove_fails: bool,
    /// What the engine probes answer.
    engine: ProbeAnswer,
}

impl FakeCli {
    fn new(replies: Vec<Reply>) -> Arc<Self> {
        Arc::new(Self {
            replies: Mutex::new(replies),
            recorded: Mutex::new(Recorded::default()),
            remove_fails: false,
            engine: engine_ok(),
        })
    }

    fn runs(&self) -> Vec<CliInvocation> {
        self.recorded.lock().unwrap().runs.clone()
    }

    fn removed(&self) -> Vec<String> {
        self.recorded.lock().unwrap().removed.clone()
    }
}

/// The value after `flag` in `args`.
fn value_of(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn mount_source(args: &[String]) -> std::path::PathBuf {
    let mount = value_of(args, "--mount").unwrap();
    let source = mount
        .split(',')
        .find_map(|part| part.strip_prefix("source="))
        .unwrap();
    std::path::PathBuf::from(source)
}

#[async_trait]
impl ContainerCli for FakeCli {
    async fn run(&self, inv: &CliInvocation) -> std::io::Result<CliOutput> {
        let reply = {
            let mut recorded = self.recorded.lock().unwrap();
            let copy = mount_source(&inv.args);
            recorded
                .copy_had_marker
                .push(copy.join(COPY_MARKER).is_file());
            recorded.copy_dirs.push(copy);
            recorded.runs.push(inv.clone());
            self.replies.lock().unwrap().remove(0)
        };
        match reply {
            Reply::Exit(code, output) => Ok(CliOutput {
                exit_code: Some(code),
                output,
                truncated: false,
            }),
            Reply::Hang => std::future::pending().await,
            Reply::CannotStart => Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "No such file or directory",
            )),
            Reply::Signal => Ok(CliOutput {
                exit_code: None,
                output: String::new(),
                truncated: false,
            }),
        }
    }

    async fn remove(&self, _inv: &CliInvocation, container_name: &str) -> Result<(), String> {
        self.recorded
            .lock()
            .unwrap()
            .removed
            .push(container_name.to_string());
        if self.remove_fails {
            Err("engine not answering".to_string())
        } else {
            Ok(())
        }
    }

    fn start_remove(&self, inv: &CliInvocation, container_name: &str) -> Box<dyn PendingRemoval> {
        let _ = inv;
        self.recorded
            .lock()
            .unwrap()
            .removed
            .push(container_name.to_string());
        Box::new(DoneRemoval(Ok(())))
    }

    async fn probe(
        &self,
        program: &str,
        args: &[&str],
        _env: &[(std::ffi::OsString, std::ffi::OsString)],
    ) -> ProbeAnswer {
        self.recorded
            .lock()
            .unwrap()
            .probes
            .push(format!("{program} {}", args.join(" ")));
        self.engine.clone()
    }
}

fn job() -> ContainerJob {
    ContainerJob {
        image: "node:22-bookworm".to_string(),
        install: Some("npm ci".to_string()),
        build: Some("npm run build".to_string()),
        test: "npm test".to_string(),
        opt_in_files: vec![],
    }
}

fn worktree() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("package.json"), "{}").unwrap();
    std::fs::create_dir(dir.path().join(".git")).unwrap();
    dir
}

fn runner(cli: Arc<FakeCli>, settings: ContainerRunnerSettings) -> ContainerCheckRunner {
    ContainerCheckRunner::with_cli(settings, job(), cli)
}

fn ok(output: &str) -> Reply {
    Reply::Exit(0, output.to_string())
}

/// No test here may wait on a real deadline: anything past this is a hung runner.
const WATCHDOG: Duration = Duration::from_secs(10);

fn role() -> Role {
    Role {
        name: "dev".to_string(),
        rule_subset: vec![],
        allowed_paths: vec![],
    }
}

async fn check(runner: &ContainerCheckRunner, dir: &Path) -> anyhow::Result<CheckOutcome> {
    tokio::time::timeout(WATCHDOG, runner.check(&role(), dir))
        .await
        .expect("the runner must finish well before the watchdog")
}

// ---- the happy path and the network phases ----

#[tokio::test]
async fn three_passing_phases_are_clean_and_only_install_has_network() {
    let cli = FakeCli::new(vec![ok("added 3"), ok("built"), ok("3 passing")]);
    let dir = worktree();
    let out = check(&runner(cli.clone(), Default::default()), dir.path())
        .await
        .unwrap();
    assert_eq!(out, CheckOutcome::clean());
    let runs = cli.runs();
    assert_eq!(runs.len(), 3);
    let networks: Vec<String> = runs
        .iter()
        .map(|r| value_of(&r.args, "--network").unwrap())
        .collect();
    assert_eq!(networks, vec!["bridge", "none", "none"]);
    for run in &runs {
        assert_eq!(run.program, "docker");
        assert_eq!(forbidden_arg(&run.args), None);
        assert_eq!(run.output_cap, DEFAULT_OUTPUT_CAP_BYTES);
        for (name, _) in &run.env {
            let name = name.to_string_lossy();
            assert!(CLI_ENV_ALLOWLIST.contains(&name.as_ref()), "{name}");
        }
    }
}

#[tokio::test]
async fn the_container_runs_on_a_copy_that_is_removed_afterwards() {
    let cli = FakeCli::new(vec![ok(""), ok(""), ok("")]);
    let dir = worktree();
    check(&runner(cli.clone(), Default::default()), dir.path())
        .await
        .unwrap();
    let recorded = cli.recorded.lock().unwrap();
    assert!(recorded.copy_had_marker.iter().all(|m| *m));
    let copy = &recorded.copy_dirs[0];
    assert_ne!(copy, dir.path());
    assert!(
        recorded.copy_dirs.iter().all(|d| d == copy),
        "one copy for every phase"
    );
    assert!(!copy.exists(), "the copy is removed when the check ends");
    // The worktree itself was not written to.
    assert!(!dir.path().join(COPY_MARKER).exists());
}

#[tokio::test]
async fn a_job_with_only_tests_runs_one_offline_phase() {
    let cli = FakeCli::new(vec![ok("1 passing")]);
    let dir = worktree();
    let only_tests = ContainerJob {
        install: None,
        build: None,
        ..job()
    };
    let runner = ContainerCheckRunner::with_cli(Default::default(), only_tests, cli.clone());
    assert_eq!(
        check(&runner, dir.path()).await.unwrap(),
        CheckOutcome::clean()
    );
    let runs = cli.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(value_of(&runs[0].args, "--network").unwrap(), "none");
}

// ---- failures are violations with the tool's output ----

#[tokio::test]
async fn a_failing_test_phase_is_a_violation_with_its_output() {
    let cli = FakeCli::new(vec![
        ok(""),
        ok(""),
        Reply::Exit(1, "1 failing: adds".to_string()),
    ]);
    let dir = worktree();
    let out = check(&runner(cli, Default::default()), dir.path())
        .await
        .unwrap();
    assert_eq!(out.violated, vec![Phase::Test.rule()]);
    assert!(
        out.diagnostics.contains("1 failing: adds"),
        "{}",
        out.diagnostics
    );
    assert!(out.diagnostics.contains("tests"), "{}", out.diagnostics);
    assert!(out.diagnostics.contains("exit 1"), "{}", out.diagnostics);
}

#[tokio::test]
async fn a_failing_install_stops_before_build_and_tests() {
    let cli = FakeCli::new(vec![Reply::Exit(1, "ERESOLVE".to_string())]);
    let dir = worktree();
    let out = check(&runner(cli.clone(), Default::default()), dir.path())
        .await
        .unwrap();
    assert_eq!(out.violated, vec![Phase::Install.rule()]);
    assert_eq!(cli.runs().len(), 1);
}

#[tokio::test]
async fn a_container_killed_at_the_memory_cap_says_so() {
    let cli = FakeCli::new(vec![ok(""), ok(""), Reply::Exit(137, String::new())]);
    let dir = worktree();
    let out = check(&runner(cli, Default::default()), dir.path())
        .await
        .unwrap();
    assert_eq!(out.violated, vec![Phase::Test.rule()]);
    assert!(out.diagnostics.contains("4096 MiB"), "{}", out.diagnostics);
}

// ---- timeout: the phase is stopped, its container removed, the run fails closed ----

#[tokio::test]
async fn a_test_phase_past_its_timeout_is_stopped_and_its_container_removed() {
    let cli = FakeCli::new(vec![ok(""), ok(""), Reply::Hang]);
    let dir = worktree();
    let settings = ContainerRunnerSettings {
        test_timeout: Duration::from_millis(50),
        ..Default::default()
    };
    let err = check(&runner(cli.clone(), settings), dir.path())
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err.starts_with("Could not run: timed out after 50 ms."),
        "{err}"
    );
    assert!(err.contains("tests"), "{err}");
    let test_name = value_of(&cli.runs()[2].args, "--name").unwrap();
    assert_eq!(cli.removed(), vec![test_name]);
}

#[tokio::test]
async fn an_install_past_its_own_timeout_is_stopped() {
    let cli = FakeCli::new(vec![Reply::Hang]);
    let dir = worktree();
    let settings = ContainerRunnerSettings {
        install_timeout: Duration::from_millis(50),
        ..Default::default()
    };
    let err = check(&runner(cli.clone(), settings), dir.path())
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("timed out"), "{err}");
    assert_eq!(cli.runs().len(), 1);
    assert_eq!(cli.removed().len(), 1);
}

#[tokio::test]
async fn a_container_that_cannot_be_removed_is_named_with_the_command_to_remove_it() {
    let cli = Arc::new(FakeCli {
        replies: Mutex::new(vec![Reply::Hang]),
        recorded: Mutex::new(Recorded::default()),
        remove_fails: true,
        engine: engine_ok(),
    });
    let dir = worktree();
    let settings = ContainerRunnerSettings {
        install_timeout: Duration::from_millis(50),
        ..Default::default()
    };
    let err = check(&runner(cli.clone(), settings), dir.path())
        .await
        .unwrap_err()
        .to_string();
    let name = &cli.removed()[0];
    assert!(err.contains(&format!("docker rm -f {name}")), "{err}");
}

#[test]
fn a_timeout_reads_in_minutes() {
    assert_eq!(show_timeout(Duration::from_secs(15 * 60)), "15 minutes");
    assert_eq!(show_timeout(Duration::from_secs(60)), "1 minute");
    assert_eq!(show_timeout(Duration::from_secs(90)), "90 s");
    assert_eq!(show_timeout(Duration::from_millis(50)), "50 ms");
    assert_eq!(show_timeout(Duration::ZERO), "0 s");
}

// ---- redaction: output reaches the outcome only through the checkpoint ----

#[tokio::test]
async fn a_secret_in_the_test_output_is_redacted() {
    let jwt = camerata_secrets::fixtures::jwt(Some("service_role"));
    let cli = FakeCli::new(vec![
        ok(""),
        ok(""),
        Reply::Exit(1, format!("expected token {jwt} to be rejected")),
    ]);
    let dir = worktree();
    let out = check(&runner(cli, Default::default()), dir.path())
        .await
        .unwrap();
    assert_eq!(out.violated, vec![Phase::Test.rule()]);
    assert!(!out.diagnostics.contains(&jwt), "{}", out.diagnostics);
    assert!(
        out.diagnostics.contains("to be rejected"),
        "{}",
        out.diagnostics
    );
}

#[tokio::test]
async fn a_secret_in_a_could_not_run_message_is_redacted() {
    let jwt = camerata_secrets::fixtures::jwt(Some("service_role"));
    let cli = FakeCli::new(vec![Reply::Exit(125, format!("pull access denied {jwt}"))]);
    let dir = worktree();
    let err = check(&runner(cli, Default::default()), dir.path())
        .await
        .unwrap_err()
        .to_string();
    assert!(err.starts_with("Could not run:"), "{err}");
    assert!(!err.contains(&jwt), "{err}");
}

#[tokio::test]
async fn truncated_output_says_so() {
    let dir = worktree();
    let only_tests = ContainerJob {
        install: None,
        build: None,
        ..job()
    };
    let runner =
        ContainerCheckRunner::with_cli(Default::default(), only_tests, Arc::new(TruncatingCli));
    let out = check(&runner, dir.path()).await.unwrap();
    assert!(
        out.diagnostics.contains("earlier output cut"),
        "{}",
        out.diagnostics
    );
    assert!(
        out.diagnostics.contains("last lines"),
        "{}",
        out.diagnostics
    );
}

struct TruncatingCli;

#[async_trait]
impl ContainerCli for TruncatingCli {
    async fn run(&self, _inv: &CliInvocation) -> std::io::Result<CliOutput> {
        Ok(CliOutput {
            exit_code: Some(1),
            output: "last lines".to_string(),
            truncated: true,
        })
    }

    async fn remove(&self, _inv: &CliInvocation, _name: &str) -> Result<(), String> {
        Ok(())
    }

    fn start_remove(&self, _inv: &CliInvocation, _name: &str) -> Box<dyn PendingRemoval> {
        Box::new(DoneRemoval(Ok(())))
    }

    async fn probe(
        &self,
        _program: &str,
        _args: &[&str],
        _env: &[(std::ffi::OsString, std::ffi::OsString)],
    ) -> ProbeAnswer {
        engine_ok()
    }
}

// ---- fail closed: every way the check cannot run is an error, never a pass ----

#[tokio::test]
async fn a_missing_container_command_is_could_not_run_with_the_install_sentence() {
    let cli = FakeCli::new(vec![Reply::CannotStart]);
    let dir = worktree();
    let err = check(&runner(cli, Default::default()), dir.path())
        .await
        .unwrap_err()
        .to_string();
    assert!(err.starts_with("Could not run:"), "{err}");
    assert!(err.contains(INSTALL_SENTENCE), "{err}");
}

#[tokio::test]
async fn an_engine_error_is_could_not_run_not_a_test_failure() {
    let cli = FakeCli::new(vec![Reply::Exit(
        125,
        "Cannot connect to the Docker daemon".to_string(),
    )]);
    let dir = worktree();
    let err = check(&runner(cli, Default::default()), dir.path())
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("could not start the install container"),
        "{err}"
    );
    assert!(err.contains("Cannot connect to the Docker daemon"), "{err}");
}

#[tokio::test]
async fn a_copy_the_container_cannot_see_is_could_not_run() {
    let cli = FakeCli::new(vec![Reply::Exit(
        COPY_NOT_VISIBLE_EXIT,
        format!("{COPY_NOT_VISIBLE_LINE}\n"),
    )]);
    let dir = worktree();
    let err = check(&runner(cli, Default::default()), dir.path())
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("could not see the copy of the worktree"),
        "{err}"
    );
}

#[tokio::test]
async fn a_client_test_that_exits_97_is_still_a_test_failure() {
    let cli = FakeCli::new(vec![
        ok(""),
        ok(""),
        Reply::Exit(97, "custom exit".to_string()),
    ]);
    let dir = worktree();
    let out = check(&runner(cli, Default::default()), dir.path())
        .await
        .unwrap();
    assert_eq!(out.violated, vec![Phase::Test.rule()]);
}

#[tokio::test]
async fn a_cli_killed_by_a_signal_is_could_not_run() {
    let cli = FakeCli::new(vec![Reply::Signal]);
    let dir = worktree();
    let err = check(&runner(cli, Default::default()), dir.path())
        .await
        .unwrap_err()
        .to_string();
    assert!(err.starts_with("Could not run:"), "{err}");
}

#[tokio::test]
async fn unusable_settings_refuse_before_any_container_starts() {
    let cli = FakeCli::new(vec![]);
    let dir = worktree();
    let settings = ContainerRunnerSettings {
        container_command: String::new(),
        ..Default::default()
    };
    let err = check(&runner(cli.clone(), settings), dir.path())
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("container command in Settings is empty"),
        "{err}"
    );
    assert!(cli.runs().is_empty());
}

#[tokio::test]
async fn a_missing_worktree_is_could_not_run() {
    let cli = FakeCli::new(vec![]);
    let dir = worktree();
    let err = check(
        &runner(cli.clone(), Default::default()),
        &dir.path().join("gone"),
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(
        err.starts_with("Could not run: the worktree could not be copied"),
        "{err}"
    );
    assert!(cli.runs().is_empty());
}

#[tokio::test]
async fn each_phase_gets_its_own_container_name() {
    let cli = FakeCli::new(vec![ok(""), ok(""), ok("")]);
    let dir = worktree();
    check(&runner(cli.clone(), Default::default()), dir.path())
        .await
        .unwrap();
    let names: Vec<String> = cli
        .runs()
        .iter()
        .map(|r| value_of(&r.args, "--name").unwrap())
        .collect();
    assert_eq!(names.len(), 3);
    assert!(
        names[0].ends_with("-install") && names[2].ends_with("-tests"),
        "{names:?}"
    );
    assert_ne!(names[0], names[1]);
}

// ---- review round 1 ----

#[tokio::test]
async fn the_first_phase_pulls_the_image_and_the_others_do_not() {
    let cli = FakeCli::new(vec![ok(""), ok(""), ok("")]);
    let dir = worktree();
    check(&runner(cli.clone(), Default::default()), dir.path())
        .await
        .unwrap();
    let pulls: Vec<String> = cli
        .runs()
        .iter()
        .map(|r| value_of(&r.args, "--pull").unwrap())
        .collect();
    assert_eq!(pulls, vec!["missing", "never", "never"]);

    // A job with no install step still pulls, on its first (offline) phase.
    let cli = FakeCli::new(vec![ok("")]);
    let only_tests = ContainerJob {
        install: None,
        build: None,
        ..job()
    };
    let runner = ContainerCheckRunner::with_cli(Default::default(), only_tests, cli.clone());
    check(&runner, dir.path()).await.unwrap();
    assert_eq!(value_of(&cli.runs()[0].args, "--pull").unwrap(), "missing");
    assert_eq!(value_of(&cli.runs()[0].args, "--network").unwrap(), "none");
}

#[tokio::test]
async fn engine_errors_are_could_not_run_whatever_the_exit_code() {
    for (code, output) in [
        (1, "time=\"2026-12-08\" level=fatal msg=\"image not found\""),
        (1, "docker: Error response from daemon: pull access denied."),
        (
            127,
            "OCI runtime exec failed: exec: \"sh\": executable file not found in $PATH",
        ),
        (
            126,
            "Error: crun: executable file `sh` not found in $PATH: No such file or directory",
        ),
    ] {
        let cli = FakeCli::new(vec![Reply::Exit(code, output.to_string())]);
        let dir = worktree();
        let err = check(&runner(cli, Default::default()), dir.path())
            .await
            .expect_err(output)
            .to_string();
        assert!(err.starts_with("Could not run:"), "{err}");
    }
}

#[tokio::test]
async fn a_client_command_that_is_not_found_is_still_a_failure_of_that_phase() {
    // `sh` ran (the image is fine); the job's own command is missing: the agent can see it.
    let cli = FakeCli::new(vec![Reply::Exit(127, "sh: 1: jest: not found".to_string())]);
    let dir = worktree();
    let out = check(&runner(cli, Default::default()), dir.path())
        .await
        .unwrap();
    assert_eq!(out.violated, vec![Phase::Install.rule()]);
}

#[tokio::test]
async fn the_phase_line_survives_a_flood_of_output() {
    let flood = format!("{}\nFAILED adds_two", "warning: unused\n".repeat(4000));
    let cli = FakeCli::new(vec![ok(""), ok(""), Reply::Exit(101, flood)]);
    let dir = worktree();
    let out = check(&runner(cli, Default::default()), dir.path())
        .await
        .unwrap();
    assert!(out.diagnostics.contains("FAILED adds_two"));
    assert!(
        out.diagnostics
            .contains("$ tests in node:22-bookworm (exit 101)"),
        "the phase line must be kept: {}",
        &out.diagnostics[out.diagnostics.len().saturating_sub(300)..]
    );
}
