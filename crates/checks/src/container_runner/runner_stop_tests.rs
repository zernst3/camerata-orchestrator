//! Review round 2 (#671): a phase ended early (cancelled, timed out, over the copy size cap)
//! always has its container removed, and the run record names what the copy left out and keeps
//! the stopped phase's tail for the operator only. No container is started.

use super::*;
use std::sync::mpsc;
use std::sync::Mutex;

/// What the fake does for one phase.
#[derive(Clone)]
enum Step {
    /// Exit with this code and output.
    Exit(i32, String),
    /// Write `output` to the live tail, then never finish.
    HangAfter(String),
    /// Write `bytes` bytes into the mounted copy, then never finish.
    FillCopy(usize),
}

struct StepCli {
    steps: Mutex<Vec<Step>>,
    /// The container name of each phase, sent as it starts.
    started: Mutex<mpsc::Sender<String>>,
    /// Each container removal asked for, sent as it is asked.
    removed: Mutex<mpsc::Sender<String>>,
}

struct Channels {
    started: mpsc::Receiver<String>,
    removed: mpsc::Receiver<String>,
}

fn step_cli(steps: Vec<Step>) -> (Arc<StepCli>, Channels) {
    let (started_tx, started) = mpsc::channel();
    let (removed_tx, removed) = mpsc::channel();
    let cli = Arc::new(StepCli {
        steps: Mutex::new(steps),
        started: Mutex::new(started_tx),
        removed: Mutex::new(removed_tx),
    });
    (cli, Channels { started, removed })
}

fn arg_after(args: &[String], flag: &str) -> String {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
        .unwrap()
}

#[async_trait]
impl ContainerCli for StepCli {
    async fn run(&self, inv: &CliInvocation) -> std::io::Result<CliOutput> {
        let step = self.steps.lock().unwrap().remove(0);
        let name = arg_after(&inv.args, "--name");
        self.started.lock().unwrap().send(name).unwrap();
        match step {
            Step::Exit(code, output) => Ok(CliOutput {
                exit_code: Some(code),
                output,
                truncated: false,
            }),
            Step::HangAfter(output) => {
                inv.live.push(output.as_bytes());
                std::future::pending().await
            }
            Step::FillCopy(bytes) => {
                let mount = arg_after(&inv.args, "--mount");
                let source = mount
                    .split(',')
                    .find_map(|p| p.strip_prefix("source="))
                    .unwrap()
                    .to_string();
                std::fs::write(Path::new(&source).join("fill"), vec![0u8; bytes]).unwrap();
                std::future::pending().await
            }
        }
    }

    async fn remove(&self, _inv: &CliInvocation, container_name: &str) -> Result<(), String> {
        let _ = self
            .removed
            .lock()
            .unwrap()
            .send(container_name.to_string());
        Ok(())
    }
}

fn job() -> ContainerJob {
    ContainerJob {
        image: "node:22-bookworm".to_string(),
        install: Some("npm ci".to_string()),
        build: None,
        test: "npm test".to_string(),
        copy_npmrc: false,
    }
}

fn role() -> Role {
    Role {
        name: "dev".to_string(),
        rule_subset: vec![],
        allowed_paths: vec![],
    }
}

/// No test here may wait on a real deadline: anything past this is a hung runner.
const WATCHDOG: Duration = Duration::from_secs(10);

fn worktree() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("package.json"), "{}").unwrap();
    dir
}

/// Wait (off the runtime) for the next name on `rx`.
async fn next(rx: mpsc::Receiver<String>) -> (String, mpsc::Receiver<String>) {
    tokio::task::spawn_blocking(move || {
        let name = rx
            .recv_timeout(WATCHDOG)
            .expect("the name must arrive well before the watchdog");
        (name, rx)
    })
    .await
    .unwrap()
}

async fn check(runner: &ContainerCheckRunner, dir: &Path) -> anyhow::Result<CheckOutcome> {
    tokio::time::timeout(WATCHDOG, runner.check(&role(), dir))
        .await
        .expect("the runner must finish well before the watchdog")
}

// ---- must-fix 1: a cancelled check removes its container ----

#[tokio::test]
async fn a_check_dropped_mid_phase_removes_its_container() {
    let (cli, channels) = step_cli(vec![Step::HangAfter("installing".to_string())]);
    let runner = Arc::new(ContainerCheckRunner::with_cli(
        ContainerRunnerSettings::default(),
        job(),
        cli,
    ));
    let dir = worktree();
    let path = dir.path().to_path_buf();
    let task = {
        let runner = runner.clone();
        tokio::spawn(async move { runner.check(&role(), &path).await })
    };
    let (started, _rx) = next(channels.started).await;
    // An operator stop, a forced stop, the app quitting: the check's future is dropped.
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    let (removed, removed_rx) = next(channels.removed).await;
    assert_eq!(removed, started);
    assert!(
        removed_rx.try_recv().is_err(),
        "the container is removed once"
    );
}

#[tokio::test]
async fn a_phase_that_finishes_asks_for_no_removal() {
    let (cli, channels) = step_cli(vec![
        Step::Exit(0, "added 1".to_string()),
        Step::Exit(1, "1 failing".to_string()),
    ]);
    let runner = ContainerCheckRunner::with_cli(ContainerRunnerSettings::default(), job(), cli);
    let dir = worktree();
    let out = check(&runner, dir.path()).await.unwrap();
    assert_eq!(out.violated, vec![Phase::Test.rule()]);
    drop(runner);
    // `--rm` removes a container that ran to its end; nothing else is asked.
    assert!(channels
        .removed
        .recv_timeout(Duration::from_millis(200))
        .is_err());
}

// ---- must-fix 2: the copy size cap stops the phase as could not run ----

#[tokio::test]
async fn a_phase_that_writes_past_the_copy_size_cap_is_stopped_and_could_not_run() {
    let (cli, channels) = step_cli(vec![Step::FillCopy(2 * 1024 * 1024)]);
    let settings = ContainerRunnerSettings {
        copy_size_cap_mib: 1,
        ..ContainerRunnerSettings::default()
    };
    let runner = ContainerCheckRunner::with_cli(settings, job(), cli)
        .with_copy_size_poll(Duration::from_millis(10));
    let dir = worktree();
    let err = check(&runner, dir.path()).await.unwrap_err().to_string();
    assert!(err.starts_with("Could not run:"), "{err}");
    assert!(err.contains("copy size cap of 1 MiB"), "{err}");
    assert!(err.contains("install"), "{err}");
    let (started, _) = next(channels.started).await;
    let (removed, _) = next(channels.removed).await;
    assert_eq!(removed, started);
}

#[tokio::test]
async fn a_phase_under_the_copy_size_cap_runs_to_its_end() {
    let (cli, _channels) = step_cli(vec![
        Step::Exit(0, String::new()),
        Step::Exit(0, "1 passing".to_string()),
    ]);
    let settings = ContainerRunnerSettings {
        copy_size_cap_mib: 1,
        ..ContainerRunnerSettings::default()
    };
    let runner = ContainerCheckRunner::with_cli(settings, job(), cli)
        .with_copy_size_poll(Duration::from_millis(1));
    let dir = worktree();
    assert_eq!(
        check(&runner, dir.path()).await.unwrap(),
        CheckOutcome::clean()
    );
}

// ---- PO ruling 4: a timeout is could not run; its tail is the operator's only ----

#[tokio::test]
async fn a_timed_out_phase_keeps_its_tail_for_the_operator_and_never_quotes_it() {
    let jwt = camerata_secrets::fixtures::jwt(Some("service_role"));
    let tail = format!("test_checkout ... hanging\nAUTH={jwt}\n");
    let (cli, _channels) = step_cli(vec![Step::Exit(0, String::new()), Step::HangAfter(tail)]);
    let settings = ContainerRunnerSettings {
        test_timeout: Duration::from_millis(50),
        ..ContainerRunnerSettings::default()
    };
    let runner = ContainerCheckRunner::with_cli(settings, job(), cli);
    let dir = worktree();
    let err = check(&runner, dir.path()).await.unwrap_err().to_string();
    assert!(
        err.starts_with("Could not run: timed out after 50 ms."),
        "{err}"
    );
    assert!(
        !err.contains("test_checkout"),
        "client text quotes no output: {err}"
    );
    let record = runner.last_record().expect("a record after the check");
    let kept = record
        .stopped_phase_tail
        .expect("the operator keeps the tail");
    assert!(kept.contains("test_checkout ... hanging"), "{kept}");
    assert!(!kept.contains(&jwt), "the tail passes redaction: {kept}");
}

// ---- PO ruling 1: the run record names every file left out, with its rule ----

fn worktree_with_left_out_files() -> tempfile::TempDir {
    let dir = worktree();
    for (rel, body) in [
        (".env", "TOKEN=1"),
        ("config/secrets.yml", "key: 1"),
        ("src/secrets_manager.ts", "export {}"),
        (".npmrc", "//registry.example.com/:_authToken=1"),
    ] {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
    dir
}

#[tokio::test]
async fn the_run_record_names_every_file_left_out_with_its_rule() {
    let (cli, _channels) = step_cli(vec![
        Step::Exit(0, String::new()),
        Step::Exit(0, "1 passing".to_string()),
    ]);
    let runner = ContainerCheckRunner::with_cli(ContainerRunnerSettings::default(), job(), cli);
    let dir = worktree_with_left_out_files();
    assert_eq!(
        check(&runner, dir.path()).await.unwrap(),
        CheckOutcome::clean()
    );
    let record = runner.last_record().expect("a record after the check");
    let mut named: Vec<(String, ExclusionRule)> = record
        .left_out
        .iter()
        .map(|f| (f.path.clone(), f.rule))
        .collect();
    named.sort();
    assert_eq!(
        named,
        vec![
            (".env".to_string(), ExclusionRule::EnvFile),
            (".npmrc".to_string(), ExclusionRule::Npmrc),
            (
                "config/secrets.yml".to_string(),
                ExclusionRule::SecretConfigFile
            ),
        ]
    );
    assert!(!record.npmrc_opt_in);
    assert!(record.stopped_phase_tail.is_none());
}

#[tokio::test]
async fn the_run_record_says_when_a_job_opted_npmrc_in() {
    let (cli, _channels) = step_cli(vec![
        Step::Exit(0, String::new()),
        Step::Exit(0, String::new()),
    ]);
    let opted_in = ContainerJob {
        copy_npmrc: true,
        ..job()
    };
    let runner = ContainerCheckRunner::with_cli(ContainerRunnerSettings::default(), opted_in, cli);
    let dir = worktree_with_left_out_files();
    check(&runner, dir.path()).await.unwrap();
    let record = runner.last_record().unwrap();
    assert!(record.npmrc_opt_in);
    assert_eq!(record.copied_by_opt_in, vec![".npmrc".to_string()]);
    assert!(record.left_out.iter().all(|f| f.path != ".npmrc"));
}

#[tokio::test]
async fn a_failing_phase_tells_the_agent_which_files_were_left_out() {
    let (cli, _channels) = step_cli(vec![
        Step::Exit(0, String::new()),
        Step::Exit(1, "Error: cannot read config/secrets.yml".to_string()),
    ]);
    let runner = ContainerCheckRunner::with_cli(ContainerRunnerSettings::default(), job(), cli);
    let dir = worktree_with_left_out_files();
    let out = check(&runner, dir.path()).await.unwrap();
    assert_eq!(out.violated, vec![Phase::Test.rule()]);
    assert!(
        out.diagnostics
            .contains("Left out of the container's copy: config/secrets.yml"),
        "{}",
        out.diagnostics
    );
}

// ---- must-fix 4: one container per phase, only the copy carries over ----

#[tokio::test]
async fn each_phase_is_a_fresh_container_that_shares_only_the_copy() {
    let (cli, channels) = step_cli(vec![
        Step::Exit(0, String::new()),
        Step::Exit(0, String::new()),
        Step::Exit(0, String::new()),
    ]);
    let all_phases = ContainerJob {
        build: Some("npm run build".to_string()),
        ..job()
    };
    let runner =
        ContainerCheckRunner::with_cli(ContainerRunnerSettings::default(), all_phases, cli);
    let dir = worktree();
    check(&runner, dir.path()).await.unwrap();
    let names: Vec<String> = channels.started.try_iter().collect();
    assert_eq!(names.len(), 3);
    let mut unique = names.clone();
    unique.dedup();
    assert_eq!(unique.len(), 3, "a new container per phase: {names:?}");
    // Each is started with `--rm` and the one mount at /workspace (pinned in command_tests),
    // so what install writes outside /workspace is gone before build and tests.
    for phase in Phase::ALL {
        let args = run_args(
            &RunSpec {
                phase,
                image: "node:22-bookworm",
                command: "true",
                copy_dir: Path::new("/tmp/camerata-container-check-1"),
                container_name: "c",
                pull_image: false,
            },
            &ContainerRunnerSettings::default(),
        )
        .unwrap();
        assert!(args.contains(&"--rm".to_string()), "{phase:?}");
        let mounts: Vec<&String> = args
            .windows(2)
            .filter(|w| w[0] == "--mount")
            .map(|w| &w[1])
            .collect();
        assert_eq!(mounts.len(), 1, "{phase:?}");
        assert!(mounts[0].ends_with("target=/workspace"), "{phase:?}");
    }
}
