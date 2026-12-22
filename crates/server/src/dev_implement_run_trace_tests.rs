#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #658: what a whole development run does, step by step, pinned as golden traces.
//!
//! Each test drives one real run end to end (the real branch checkout, checks, review, test
//! guard and local commit) with a stub `claude` first on `PATH` as its agent, then compares
//! everything the run left behind with a golden file in `dev_implement_run_traces/`: every event
//! on its trail in order with its number, its status, the unit's history, the governance log, the
//! commits, the open review questions, the checkpoints and what each later pass was told.
//!
//! The golden files were captured on the code from before the run was split into the shared steps
//! of [`crate::run_engine`], so a green run here is the proof that the split changed nothing. No
//! model and no network is used.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::*;
use crate::run::RunKind;
use camerata_test_env::EnvGuard;

const STORY: &str = "acme/api#42";
const BRANCH: &str = "camerata/story-42";

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(crate::test_git::DETERMINISTIC_GIT)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A reviewer that answers with its scripted replies in order; an `Err` is an outage.
struct Replies(Mutex<std::collections::VecDeque<Result<&'static str, &'static str>>>);

fn replies(
    script: impl IntoIterator<Item = Result<&'static str, &'static str>>,
) -> Arc<dyn LlmPort> {
    Arc::new(Replies(Mutex::new(script.into_iter().collect())))
}

#[async_trait::async_trait]
impl LlmPort for Replies {
    async fn complete(
        &self,
        _req: crate::llm::LlmRequest,
    ) -> anyhow::Result<crate::llm::LlmResponse> {
        let next = self.0.lock().unwrap().pop_front();
        match next.expect("the run asked the reviewer once more than the script answers") {
            Ok(text) => Ok(crate::llm::LlmResponse {
                reported_model: None,
                cli_cost_usd: None,
                elapsed_ms: None,
                text: text.to_string(),
                model: "stub".to_string(),
                backend: "stub".to_string(),
                cost_usd: None,
                input_tokens: None,
                output_tokens: None,
                cache_read_input_tokens: 0,
                cache_creation_input_tokens: 0,
                or_cache_discount: None,
                truncated: false,
            }),
            Err(message) => Err(anyhow::anyhow!(message)),
        }
    }

    async fn complete_streaming(
        &self,
        req: crate::llm::LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<crate::llm::LlmResponse> {
        let reply = self.complete(req).await?;
        on_delta(&reply.text);
        Ok(reply)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// One development run: a clone, a stub agent and the run's options. The defaults are one pass,
/// the checks on, no reviewer and no integration gate.
struct Scene {
    clone: tempfile::TempDir,
    bin: tempfile::TempDir,
    runs: RunStore,
    uow: UowStore,
    escalations: crate::escalation::EscalationStore,
    checkpoints: crate::checkpoint::CheckpointStore,
    projects: crate::project::ProjectStore,
    project_id: String,
    log: Arc<camerata_persistence::GovernanceLog>,
    run_id: String,
    max_iterations: usize,
    skip_layer2: bool,
    l3: Option<L3ReviewBundle>,
    integration: Option<IntegrationGateBundle>,
    test_tamper: Option<camerata_rules::EscalationSpec>,
    in_scope: Vec<EscalationInScope>,
}

impl Scene {
    /// `agent` is the shell the stub agent runs in the worktree on every pass. It may use
    /// `$PASS` (1 on the first pass) and `$SESSION` (the run's session directory).
    /// `manifest` is the repository's own check command, when it has one.
    async fn new(agent: &str, manifest: Option<&str>) -> Self {
        let clone = tempfile::tempdir().unwrap();
        let dir = clone.path();
        git(dir, &["init", "-q", "-b", "main"]);
        git(dir, &["config", "user.name", "Camerata Test"]);
        git(dir, &["config", "user.email", "test@camerata.invalid"]);
        std::fs::write(dir.join("README.md"), "fixture\n").unwrap();
        std::fs::create_dir(dir.join("tests")).unwrap();
        std::fs::write(dir.join("tests/cart_test.py"), "assert total() == 3\n").unwrap();
        if let Some(command) = manifest {
            std::fs::create_dir(dir.join(".camerata")).unwrap();
            std::fs::write(
                dir.join(".camerata/checks.toml"),
                format!(
                    "[[check]]\nid = \"ACME-DONE-1\"\nname = \"Done\"\ncommand = \
                     {command:?}\nseverity = \"high\"\nin_loop = true\n"
                ),
            )
            .unwrap();
        }
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", "chore: initial commit"]);

        let bin = tempfile::tempdir().unwrap();
        install_agent(bin.path(), agent);

        let projects = crate::project::ProjectStore::new();
        let project = projects
            .create("Acme", vec!["acme/api".to_string()])
            .unwrap();
        projects.set_backend(&project.id, crate::llm::ProjectBackend::Cli);
        projects.set_client_engagement(&project.id, false, false);

        let runs = RunStore::new();
        let run_id = runs.create(STORY, "live", RunKind::Watched);
        Self {
            clone,
            bin,
            runs,
            uow: UowStore::new(),
            escalations: crate::escalation::EscalationStore::new(),
            checkpoints: crate::checkpoint::CheckpointStore::new(),
            projects,
            project_id: project.id,
            log: Arc::new(
                camerata_persistence::GovernanceLog::open_in_memory()
                    .await
                    .unwrap(),
            ),
            run_id,
            max_iterations: 1,
            skip_layer2: false,
            l3: None,
            integration: None,
            test_tamper: None,
            in_scope: Vec::new(),
        }
    }

    fn reviewer(mut self, llm: Arc<dyn LlmPort>, on_error: ReviewOnError, fix_rounds: u8) -> Self {
        self.l3 = Some(L3ReviewBundle {
            story_text: "Add a cart total.".to_string(),
            rules_prose: "RULE-1".to_string(),
            model: "stub".to_string(),
            llm,
            on_error,
            fix_rounds,
        });
        self
    }

    /// Run it to its end. `during` runs beside the run (a Stop that arrives while it works).
    async fn run_with(&mut self, during: impl std::future::Future<Output = ()>) {
        let path = format!(
            "{}:{}",
            self.bin.path().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let _env = [
            EnvGuard::set("CAMERATA_LIVE_BUILD", "1"),
            EnvGuard::set("PATH", path),
            EnvGuard::set("CAMERATA_MIN_DISK_HEADROOM_GB", "0"),
        ];
        let run = execute_dev_implement_run(
            self.runs.clone(),
            self.uow.clone(),
            self.run_id.clone(),
            STORY.to_string(),
            "Cart total".to_string(),
            "Show the total of the cart.".to_string(),
            "acme/api".to_string(),
            self.clone.path().to_path_buf(),
            BRANCH.to_string(),
            Vec::new(),
            None,
            "claude-opus-5".to_string(),
            self.max_iterations,
            self.skip_layer2,
            None,
            Vec::new(),
            self.l3.take(),
            self.integration.take(),
            Vec::new(),
            crate::model_registry::ModelRegistry::new(),
            crate::provider_policy::ProviderPolicy::default(),
            Arc::new(crate::credentials::MemoryCredentialStore::new()),
            Arc::new(crate::rate_limit::ProviderRateLimiter::new()),
            self.escalations.clone(),
            self.checkpoints.clone(),
            self.test_tamper.take(),
            std::mem::take(&mut self.in_scope),
            self.projects.clone(),
            Some(self.project_id.clone()),
            Some(self.log.clone()),
        );
        tokio::join!(run, during);
    }

    async fn run(&mut self) {
        self.run_with(std::future::ready(())).await;
    }

    /// Everything the run left behind, as text, with paths, hashes and random ids replaced.
    async fn trace(&self) -> String {
        let run = self.runs.get(&self.run_id).unwrap();
        let mut out = String::new();
        let mut line = |s: String| {
            out.push_str(&s);
            out.push('\n');
        };
        line(format!(
            "status: {} done={} reason={:?}",
            run.status.wire_str(),
            run.done,
            run.failure_reason
        ));
        line("events:".into());
        for e in &run.events {
            let rule = e.rule.as_deref().unwrap_or("-");
            line(format!(
                "  {} [{}/{}] {rule}: {}",
                e.seq, e.layer, e.verdict, e.detail
            ));
        }
        line("history:".into());
        for h in self.uow.get(STORY).map(|u| u.history).unwrap_or_default() {
            line(format!("  [{}] {}", h.kind, h.text));
        }
        line("governance log:".into());
        for e in self.log.by_run(&self.run_id).await.unwrap() {
            if e.kind == "agent_step" {
                continue;
            }
            line(format!(
                "  {} {} {} rule={:?} reason={:?} detail={:?}",
                e.severity, e.actor, e.kind, e.rule_id, e.reason, e.detail
            ));
        }
        line("commits:".into());
        let log = git(
            self.clone.path(),
            &["log", "--reverse", "--format=%s%n%b", "--name-status"],
        );
        for l in log.lines().filter(|l| !l.trim().is_empty()) {
            line(format!("  {l}"));
        }
        line(format!(
            "left in the worktree: {:?}",
            git(self.clone.path(), &["status", "--porcelain"])
        ));
        line("review questions:".into());
        let mut names: Vec<(String, &str)> = Vec::new();
        for e in self.escalations.list() {
            names.push((e.id.clone(), "<question>"));
            line(format!(
                "  {} | {} | {} | {:?} | {} | linked={}",
                e.reason,
                e.stopped_for,
                e.raw_context,
                e.suggestions,
                e.routine_name,
                e.checkpoint_id.is_some()
            ));
        }
        line("checkpoints:".into());
        for c in self.checkpoints.list() {
            line(format!(
                "  {} {} {} {} base={} iteration={}/{} model={} project={:?}",
                c.run_id,
                c.pause_reason,
                c.repo,
                c.branch,
                c.base_commit,
                c.iteration,
                c.max_iterations,
                c.model,
                c.project_id
            ));
        }
        line("memory:".into());
        for m in self.projects.get(&self.project_id).unwrap().memory {
            line(format!("  {} {:?} {:?} {}", m.id, m.kind, m.status, m.text));
        }
        line("passes:".into());
        for pass in 1.. {
            let Ok(prompt) =
                std::fs::read_to_string(self.bin.path().join(format!("prompt-{pass}")))
            else {
                break;
            };
            let told = prompt
                .split_once("## REVISE")
                .map_or("the base brief", |(_, tail)| tail.trim());
            line(format!("  {pass}: {told}"));
        }
        names.push((self.clone.path().display().to_string(), "<clone>"));
        for (value, name) in names {
            out = out.replace(&value, name);
        }
        settle(&out)
    }
}

/// Replace what differs from run to run or with the rule corpus: commit hashes, and the number of
/// rules in the role's subset.
fn settle(text: &str) -> String {
    text.lines()
        .map(|l| {
            let l = l
                .split_inclusive(|c: char| !c.is_ascii_alphanumeric())
                .map(|word| {
                    let hex = word.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
                    let is_hash = hex.len() >= 7
                        && hex.bytes().all(|b| b.is_ascii_hexdigit())
                        && hex.bytes().any(|b| b.is_ascii_digit());
                    if is_hash {
                        word.replace(hex, "<hash>")
                    } else {
                        word.to_string()
                    }
                })
                .collect::<String>();
            if l.contains("[dev-implement/info]") && l.contains("rule") && l.contains("subset") {
                l.chars()
                    .scan(0, |colons, c| {
                        *colons += usize::from(c == ':');
                        Some(if *colons > 0 && c.is_ascii_digit() { '#' } else { c })
                    })
                    .collect()
            } else {
                l
            }
        })
        .map(|l| l.trim_end().to_string() + "\n")
        .collect()
}

/// A stub `claude`: it keeps the prompt it was given, runs `agent` in the worktree and answers
/// with a well-formed result.
fn install_agent(bin: &Path, agent: &str) {
    use std::os::unix::fs::PermissionsExt;
    let home = bin.display();
    let script = format!(
        "#!/bin/sh\n\
         while [ $# -gt 0 ]; do\n\
         \x20 [ \"$1\" = \"--mcp-config\" ] && SESSION=$(dirname \"$2\")\n\
         \x20 shift\n\
         done\n\
         PASS=$(($(cat '{home}/passes' 2>/dev/null || echo 0) + 1))\n\
         echo \"$PASS\" > '{home}/passes'\n\
         cat > \"{home}/prompt-$PASS\"\n\
         {agent}\n\
         printf '%s\\n' '{{\"type\":\"result\",\"is_error\":false,\"result\":\"done\",\
         \"session_id\":\"stub\",\"total_cost_usd\":0}}'\n"
    );
    let file: PathBuf = bin.join("claude");
    std::fs::write(&file, script).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// False, with a printed reason, when the gateway binary the run hands its agent is not built.
/// Under CI a missing binary fails the test instead of skipping it.
fn gateway_built() -> bool {
    match camerata_fleet::locate_gateway_bin() {
        Ok(_) => true,
        Err(e) => {
            assert!(std::env::var_os("CI").is_none(), "{e}");
            eprintln!("SKIP: a development run needs the camerata-gateway binary: {e}");
            false
        }
    }
}

macro_rules! golden {
    ($name:literal, $trace:expr) => {
        let trace = $trace;
        if std::env::var_os("BLESS_TRACES").is_some() {
            let at = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src/dev_implement_run_traces")
                .join(concat!($name, ".txt"));
            std::fs::write(at, &trace).unwrap();
        } else {
            let golden = std::fs::read_to_string(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("src/dev_implement_run_traces")
                    .join(concat!($name, ".txt")),
            )
            .unwrap();
            pretty_eq($name, &trace, &golden);
        }
    };
}

fn pretty_eq(name: &str, trace: &str, golden: &str) {
    if trace != golden {
        let at = trace
            .lines()
            .zip(golden.lines())
            .position(|(a, b)| a != b)
            .unwrap_or_else(|| trace.lines().count().min(golden.lines().count()));
        panic!(
            "{name}: the run no longer does what it did, first at line {}\n now: {}\n was: {}\n\n\
             the whole run now:\n{trace}",
            at + 1,
            trace.lines().nth(at).unwrap_or("(the end)"),
            golden.lines().nth(at).unwrap_or("(the end)")
        );
    }
}

/// The agent commits its own work, so the review (which reads commits) has a diff to read.
const COMMITS_EACH_PASS: &str = "echo \"pass $PASS\" >> cart.py\n\
     git add -A && git commit -q -m \"work $PASS\"";

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn failing_checks_go_back_to_the_agent_and_the_fixed_work_is_committed() {
    if !gateway_built() {
        return;
    }
    let agent = "if [ \"$PASS\" = 2 ]; then echo ok > DONE; fi\necho \"pass $PASS\" >> cart.py";
    let mut scene = Scene::new(
        agent,
        Some("test -f DONE || { echo 'DONE is missing'; exit 1; }"),
    )
    .await;
    scene.max_iterations = 3;
    scene.run().await;
    golden!("checks_bounce_then_pass", scene.trace().await);
}

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn checks_that_still_fail_on_the_last_pass_fail_the_run_with_no_commit() {
    if !gateway_built() {
        return;
    }
    let mut scene = Scene::new("echo \"pass $PASS\" >> cart.py", Some("exit 1")).await;
    scene.max_iterations = 2;
    scene.run().await;
    golden!("checks_still_failing", scene.trace().await);
}

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn a_review_bounce_and_a_contract_bounce_each_send_the_work_back() {
    if !gateway_built() {
        return;
    }
    const BOUNCE: &str = "FINDINGS\n- [HIGH] Empty cart | scenario: the total is wrong | rule: \
                          ACC-1 | where: cart.py:1\nVERDICT: BOUNCE";
    const PASS: &str = "FINDINGS\n- [FIXED] Empty cart\nVERDICT: PASS";
    for (name, skip_layer2) in [("review_checks_on", false), ("review_checks_off", true)] {
        let mut scene = Scene::new(COMMITS_EACH_PASS, None).await.reviewer(
            replies([Ok(BOUNCE), Ok(PASS), Ok(PASS)]),
            ReviewOnError::Advisory,
            0,
        );
        scene.max_iterations = 4;
        scene.skip_layer2 = skip_layer2;
        scene.integration = Some(IntegrationGateBundle {
            selected_integration_rules: Vec::new(),
            waivers: Vec::new(),
            contract: "GET /cart returns a total.".to_string(),
            model: "stub".to_string(),
            llm: Some(replies([
                Ok("BOUNCE\n- the total field is missing"),
                Ok("PASS"),
            ])),
        });
        scene.run().await;
        if skip_layer2 {
            golden!("review_checks_off", scene.trace().await);
        } else {
            golden!("review_checks_on", scene.trace().await);
        }
        let _ = name;
    }
}

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn a_review_that_keeps_bouncing_uses_its_fix_round_and_then_fails_the_run() {
    if !gateway_built() {
        return;
    }
    const BOUNCE: &str = "FINDINGS\n- [HIGH] Empty cart | scenario: the total is wrong | rule: \
                          ACC-1 | where: cart.py:1\nVERDICT: BOUNCE";
    let mut scene = Scene::new(COMMITS_EACH_PASS, None).await.reviewer(
        replies([Ok(BOUNCE), Ok(BOUNCE)]),
        ReviewOnError::Advisory,
        1,
    );
    scene.run().await;
    golden!("review_fix_round_used_up", scene.trace().await);
}

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn a_required_reviewer_that_cannot_run_fails_the_run_with_no_commit() {
    if !gateway_built() {
        return;
    }
    let mut scene = Scene::new(COMMITS_EACH_PASS, None).await.reviewer(
        replies([Err("model unreachable")]),
        ReviewOnError::FailClosed,
        0,
    );
    scene.run().await;
    golden!("reviewer_unavailable", scene.trace().await);
}

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn a_raised_soft_flag_is_logged_and_a_hard_pause_parks_the_run_with_a_checkpoint() {
    if !gateway_built() {
        return;
    }
    // Pass 1 raises an in-scope soft flag and proposes a memory; the checks send it back. Pass 2
    // raises a rule that is not in scope, which fails safe to a hard pause.
    let agent = "if [ \"$PASS\" = 1 ]; then\n\
         echo '{\"rule_id\":\"ACME-SOFT-1\",\"condition_met\":\"a new table\",\"justification\":\"needed\"}' > \"$SESSION/escalation-requests.jsonl\"\n\
         echo '{\"kind\":\"gotcha\",\"text\":\"Totals are in cents.\"}' > \"$SESSION/memory-proposals.jsonl\"\n\
         else\n\
         echo '{\"rule_id\":\"ACME-HARD-1\",\"condition_met\":\"a public type\"}' > \"$SESSION/escalation-requests.jsonl\"\n\
         fi\n\
         echo \"pass $PASS\" >> cart.py";
    let mut scene = Scene::new(agent, Some("exit 1")).await;
    scene.max_iterations = 3;
    scene.in_scope = vec![EscalationInScope {
        rule_id: "ACME-SOFT-1".to_string(),
        condition: "a new table".to_string(),
        severity: camerata_rules::EscalationSeverity::SoftFlag,
    }];
    scene.run().await;
    golden!("raised_by_the_agent", scene.trace().await);
}

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn an_edited_test_parks_the_run_on_a_hard_pause_and_is_logged_on_a_soft_flag() {
    if !gateway_built() {
        return;
    }
    let agent = "echo 'assert True' > tests/cart_test.py\n\
         git add -A && git commit -q -m 'edit the test'\necho more >> cart.py";
    for severity in [
        camerata_rules::EscalationSeverity::HardPause,
        camerata_rules::EscalationSeverity::SoftFlag,
    ] {
        let mut scene = Scene::new(agent, None).await;
        scene.test_tamper = Some(camerata_rules::EscalationSpec {
            condition: "the change edits an existing test".to_string(),
            severity,
        });
        scene.run().await;
        if severity == camerata_rules::EscalationSeverity::HardPause {
            golden!("edited_test_hard_pause", scene.trace().await);
        } else {
            golden!("edited_test_soft_flag", scene.trace().await);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn a_stop_while_the_agent_works_ends_the_run_before_the_commit() {
    if !gateway_built() {
        return;
    }
    let mut scene = Scene::new("", None).await;
    let flags = tempfile::tempdir().unwrap();
    let (started, go) = (flags.path().join("started"), flags.path().join("go"));
    install_agent(
        scene.bin.path(),
        &format!(
            "echo work > cart.py\ntouch '{}'\nwhile [ ! -f '{}' ]; do sleep 0.05; done",
            started.display(),
            go.display()
        ),
    );
    let (runs, run_id) = (scene.runs.clone(), scene.run_id.clone());
    scene
        .run_with(async move {
            while !started.exists() {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            runs.cancel(&run_id);
            std::fs::write(go, "").unwrap();
        })
        .await;
    golden!("stopped_before_the_commit", scene.trace().await);
}

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn an_agent_that_fails_ends_the_run_with_its_error_and_no_commit() {
    if !gateway_built() {
        return;
    }
    let mut scene = Scene::new("echo 'no session' >&2\nexit 3", None).await;
    scene.run().await;
    golden!("agent_failed", scene.trace().await);
}
