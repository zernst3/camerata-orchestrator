use super::*;

// ── `Llm::complete()`'s CLI arm must use the heartbeat timeout, not a flat cap ──────
//
// END-TO-END regression guards for the half of the bug W6 left unfixed. W6 replaced the
// flat overall deadline in `complete_cli_streaming`, but `Llm::complete()`'s
// `Backend::Cli` arm ran a SEPARATE non-streaming implementation that still used one
// flat `cli_overall_timeout()` window from spawn to exit. The AI/semantic audit pass
// calls `complete`, not `complete_streaming`, so it kept getting killed mid-work and
// mislabeled "(no output)": a real scan recorded 120 rules, every one of them carrying
// that message, while the `claude` CLI was demonstrably healthy and authenticated.
//
// These drive the REAL dispatch (`Llm::complete`) against a FAKE `claude` on PATH, so
// they are fast, deterministic, and need no live CLI or network. Both halves are
// asserted: a long-but-LIVE call must now survive past the overall window, and a
// genuinely WEDGED (silent) process must still be killed within a bounded time.

/// A scratch dir holding an executable named `claude`, removed on drop. Prepending this
/// dir to `PATH` makes `tokio::process::Command::new("claude")` resolve to the fake.
struct FakeClaude {
    dir: std::path::PathBuf,
}

impl FakeClaude {
    /// Write `script` (a `/bin/sh` program, shebang included) as an executable `claude`.
    fn new(tag: &str, script: &str) -> Self {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "camerata-llm-fake-claude-{}-{tag}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create fake-claude dir");
        let bin = dir.join("claude");
        // Every fake exits at once when CAMERATA_FAKE_WARM is set, and is run that way once
        // here. macOS security-checks a newly written executable on its first run, which
        // took over 2s on a loaded machine; uncounted, that check landed inside the 1s
        // windows these tests measure and failed them with "(no output)". The timed run
        // is now the second run, so the windows measure Camerata and not the OS scan.
        let script = match script.split_once('\n') {
            Some((shebang, rest)) => {
                format!("{shebang}\n[ -n \"$CAMERATA_FAKE_WARM\" ] && exit 0\n{rest}")
            }
            None => script.to_string(),
        };
        let mut f = std::fs::File::create(&bin).expect("create fake claude");
        f.write_all(script.as_bytes()).expect("write fake claude");
        drop(f);
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755))
            .expect("chmod fake claude");
        let _ = std::process::Command::new(&bin)
            .env("CAMERATA_FAKE_WARM", "1")
            .status();
        Self { dir }
    }
}

impl Drop for FakeClaude {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Prepend `dir` to `PATH` and pin `CAMERATA_CLI_TIMEOUT_SECS`; both are restored when
/// the returned guards drop. The two end-to-end tests below that use it hold the guards
/// across the `complete()` await (the env must stay patched for the whole call), and carry
/// the shared `#[serial_test::serial(process_env)]` key, which serializes them against
/// every other env-mutating test in this binary.
fn fake_cli_env(
    dir: &std::path::Path,
    overall_secs: u64,
) -> (camerata_test_env::EnvGuard, camerata_test_env::EnvGuard) {
    let joined = match std::env::var("PATH") {
        Ok(p) => format!("{}:{p}", dir.display()),
        Err(_) => dir.display().to_string(),
    };
    (
        camerata_test_env::EnvGuard::set("PATH", joined),
        camerata_test_env::EnvGuard::set("CAMERATA_CLI_TIMEOUT_SECS", overall_secs.to_string()),
    )
}

/// An `Llm` pinned to Anthropic + the CLI backend, independent of any ambient env.
fn cli_llm() -> Llm {
    Llm {
        vendor: Vendor::Anthropic,
        backend: Backend::Cli,
        api_key: None,
        ledger: None,
        sessions: None,
        sleeper: None,
        messages_url: None,
        turn_progress: None,
    }
}

/// The spawn is tagged with the session id Camerata chose, so the Claude Code session file
/// it creates can be found and deleted later (docs/design/2026-10-24_delete-and-refetch-
/// client-source.md, 5.1).
#[test]
fn cli_command_is_tagged_with_the_given_session_id() {
    let req = LlmRequest::new("hello");
    let call = build_cli_command(
        &req,
        "claude-haiku-4-5",
        "11111111-2222-4333-8444-555555555555",
    )
    .unwrap();
    let (cmd, prompt) = (call.cmd, call.prompt);
    let args: Vec<String> = cmd
        .as_std()
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let at = args
        .iter()
        .position(|a| a == "--session-id")
        .expect("--session-id is on the command line");
    assert_eq!(args[at + 1], "11111111-2222-4333-8444-555555555555");
    // The prompt goes to the same child on stdin, so the id really does name its session.
    assert_eq!(prompt, "hello");
    assert!(!args.iter().any(|a| a == "hello"));
}

/// The Cli (subscription) backend must never inherit the Anthropic API key: a `.env` key in
/// the parent would otherwise silently make `claude -p` bill the API.
#[test]
fn cli_command_removes_the_inherited_anthropic_key_from_the_child_env() {
    let call = build_cli_command(&LlmRequest::new("hi"), "claude-haiku-4-5", "sid").unwrap();
    let (cmd, _prompt) = (call.cmd, call.prompt);
    let removed = cmd
        .as_std()
        .get_envs()
        .any(|(k, v)| k == "ANTHROPIC_API_KEY" && v.is_none());
    assert!(
        removed,
        "the child env must explicitly remove ANTHROPIC_API_KEY"
    );
}

/// The id the sink records is the id the child process actually received, the cwd is
/// recorded, and a request without a repo-read dir records the process cwd.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn sink_records_the_session_id_the_child_received() {
    let fake = FakeClaude::new(
        "sink-ok",
        r#"#!/bin/sh
printf '%s\n' "$@" > "$(dirname "$0")/args.txt"
cat > /dev/null
printf '%s\n' '{"type":"result","is_error":false,"result":"OK","total_cost_usd":0.01,"usage":{"input_tokens":1,"output_tokens":1}}'
"#,
    );
    let _env = fake_cli_env(&fake.dir, 5);
    let sink = SessionSink::new();
    let llm = cli_llm().with_session_sink(sink.clone());

    llm.complete(
        LlmRequest::new("a prompt carrying client source").with_model("claude-sonnet-5-5"),
    )
    .await
    .expect("fake claude answers");

    let recorded = sink.snapshot();
    assert_eq!(recorded.len(), 1, "one spawn, one recorded session");
    let args = std::fs::read_to_string(fake.dir.join("args.txt")).expect("fake saw args");
    let lines: Vec<&str> = args.lines().collect();
    let at = lines
        .iter()
        .position(|a| *a == "--session-id")
        .expect("child got --session-id");
    assert_eq!(lines[at + 1], recorded[0].session_id);
    assert_eq!(
        recorded[0].cwd,
        camerata_api_types::claude_cli::engine_empty_cwd().to_string_lossy()
    );
    assert!(!recorded[0].created_at.is_empty());
}

/// A sink built to capture keeps the records the call printed on stdout (not the partial
/// message events), under the call's session id; a plain sink keeps nothing.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_capturing_sink_keeps_the_stdout_records_of_each_call() {
    let fake = FakeClaude::new(
        "capture-ok",
        r#"#!/bin/sh
cat > /dev/null
printf '%s\n' '{"type":"system","subtype":"init"}'
printf '%s\n' '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"hi"}}}'
printf '%s\n' '{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"/x"}}]}}'
printf '%s\n' '{"type":"result","is_error":false,"result":"OK","total_cost_usd":0.01,"usage":{"input_tokens":1,"output_tokens":1}}'
"#,
    );
    let _env = fake_cli_env(&fake.dir, 5);
    let sink = SessionSink::with_stream_capture();
    let plain = SessionSink::new();
    for s in [&sink, &plain] {
        cli_llm()
            .with_session_sink(s.clone())
            .complete(LlmRequest::new("p").with_model("claude-sonnet-5-5"))
            .await
            .expect("fake claude answers");
    }
    let id = sink.snapshot()[0].session_id.clone();
    let lines = sink.stream_lines(&id).expect("the stream was kept");
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].contains("init") && lines[1].contains("tool_use"));
    assert!(lines[2].contains("\"type\":\"result\""));
    assert!(!lines.iter().any(|l| l.contains("stream_event")));
    assert_eq!(plain.stream_lines(&plain.snapshot()[0].session_id), None);
}

/// A call that fails still wrote (part of) a session file, so it is still recorded.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn sink_records_a_session_even_when_the_call_fails() {
    let fake = FakeClaude::new(
        "sink-fail",
        r#"#!/bin/sh
printf '%s\n' '{"type":"result","is_error":true,"result":"boom"}'
exit 1
"#,
    );
    let _env = fake_cli_env(&fake.dir, 5);
    let sink = SessionSink::new();
    let llm = cli_llm().with_session_sink(sink.clone());

    let result = llm
        .complete(LlmRequest::new("prompt").with_model("claude-sonnet-5-5"))
        .await;

    assert!(result.is_err(), "the fake reports an error");
    assert_eq!(
        sink.snapshot().len(),
        1,
        "the failed spawn is still recorded"
    );
}

/// Repo-read calls run with the repo as cwd, and the record says so (the Claude Code folder
/// that holds the session file is derived from the cwd).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn sink_records_the_repo_read_dir_as_cwd() {
    let fake = FakeClaude::new(
        "sink-repo",
        r#"#!/bin/sh
cat > /dev/null
printf '%s\n' '{"type":"result","is_error":false,"result":"OK","total_cost_usd":0.01,"usage":{"input_tokens":1,"output_tokens":1}}'
"#,
    );
    let _env = fake_cli_env(&fake.dir, 5);
    let repo = std::env::temp_dir().join(format!("camerata-llm-repo-{}", std::process::id()));
    std::fs::create_dir_all(&repo).expect("repo dir");
    let sink = SessionSink::new();
    let llm = cli_llm().with_session_sink(sink.clone());

    llm.complete(
        LlmRequest::new("p")
            .with_model("claude-sonnet-5-5")
            .with_repo_read(repo.clone()),
    )
    .await
    .expect("fake claude answers");

    assert_eq!(sink.snapshot()[0].cwd, repo.to_string_lossy());
    let _ = std::fs::remove_dir_all(&repo);
}

/// The Api backend never starts a Claude Code session, so nothing is recorded there.
#[tokio::test]
async fn api_backend_records_no_sessions() {
    let sink = SessionSink::new();
    let llm = Llm {
        vendor: Vendor::Anthropic,
        backend: Backend::Api,
        api_key: None,
        ledger: None,
        sessions: None,
        sleeper: None,
        messages_url: None,
        turn_progress: None,
    }
    .with_session_sink(sink.clone());
    // No key: the call fails before any network, and must not have recorded a session.
    let _ = llm
        .complete(LlmRequest::new("p").with_model("claude-sonnet-5-5"))
        .await;
    assert!(sink.snapshot().is_empty());
}

/// HALF 1 — a long-but-LIVE call must survive past the overall window.
///
/// The fake streams a real content delta every 150ms for ~2.1s while the overall window
/// is pinned to 1s (so each gap has ~6x headroom against a loaded box, but the TOTAL
/// comfortably clears the window). Before this fix `complete()` ran `complete_cli`, which waited on
/// `.output()` under ONE flat 1s deadline and therefore killed this demonstrably-alive
/// process and reported "timed out after 1s (no output)" — the exact false message the
/// 120-rule scan recorded. After the fix, every streamed line refreshes the silence
/// backstop, so the call completes and returns its text.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn complete_cli_backend_survives_a_live_call_that_outlasts_the_overall_window() {
    let fake = FakeClaude::new(
        "live",
        r#"#!/bin/sh
cat > /dev/null
i=0
while [ $i -lt 14 ]; do
  printf '%s\n' '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"tok "}}}'
  sleep 0.15
  i=$((i+1))
done
printf '%s\n' '{"type":"result","is_error":false,"result":"LIVE-DONE","total_cost_usd":0.25,"usage":{"input_tokens":11,"output_tokens":7}}'
"#,
    );
    let _env = fake_cli_env(&fake.dir, 1);

    let started = std::time::Instant::now();
    let resp = cli_llm()
        .complete(LlmRequest::new("a legitimately long audit pass").with_model("claude-sonnet-5-5"))
        .await;
    let elapsed = started.elapsed();

    let resp = resp.expect(
        "a call that keeps streaming content must NOT be killed for outlasting the \
         overall window",
    );
    assert_eq!(resp.text, "LIVE-DONE");
    assert_eq!(resp.backend, "cli");
    assert!(
        elapsed > std::time::Duration::from_secs(1),
        "the test must actually outlast the 1s overall window, took {elapsed:?}"
    );
    // Usage/cost accounting must survive the change too — the ledger chokepoint and the
    // cockpit meter read these off every completion.
    // The cost is the engine's own price for the tokens; the CLI's figure rides beside it.
    let modeled = usage_cost_usd(
        "claude-sonnet-5-5",
        &CallUsage {
            input: Some(11),
            output: Some(7),
            cache_read: 0,
            cache_creation: 0,
            cache_creation_1h: None,
        },
        PriceBasis::realtime(),
    );
    assert_eq!(resp.cost_usd, modeled);
    assert_eq!(resp.cli_cost_usd, Some(0.25));
    assert_eq!(resp.input_tokens, Some(11));
    assert_eq!(resp.output_tokens, Some(7));
}

/// HALF 2 — a genuinely WEDGED (totally silent) call must still die in bounded time.
///
/// This is the safety net the owner explicitly refused to trade away: the fix must not
/// amount to "remove/raise the timeout". The fake produces nothing at all and would run
/// for 30s; with the overall window at 1s the call must fail fast with the actionable
/// "(no output)" message, and the subprocess must actually be killed, not leaked.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn complete_cli_backend_still_kills_a_genuinely_wedged_process() {
    let fake = FakeClaude::new("wedged", "#!/bin/sh\nexec sleep 30\n");
    let _env = fake_cli_env(&fake.dir, 1);

    // A hung process is retried like any transport failure, so the backoff sleeper is a
    // recorder: the test measures the kills, not the waits.
    let sleeper = std::sync::Arc::new(RecordingSleeper::default());
    let started = std::time::Instant::now();
    let err = cli_llm()
        .with_sleeper(sleeper.clone())
        .complete(LlmRequest::new("this one wedges").with_model("claude-sonnet-5-5"))
        .await
        .expect_err("a silent process must still time out");
    let elapsed = started.elapsed();
    assert_eq!(sleeper.waits(), vec![2, 8, 30], "four tries, each killed");

    let msg = err.to_string();
    assert!(
        msg.contains("timed out after 1s (no output)"),
        "message: {msg}"
    );
    assert!(
        msg.contains("stuck waiting for authentication or input"),
        "message: {msg}"
    );
    assert!(
        elapsed < std::time::Duration::from_secs(15),
        "the wedged call must die in BOUNDED time, took {elapsed:?}"
    );
}

// ── Run to completion: the CLI backend retries like the API does ──────────────────────

/// Records the waits a retry asks for and returns at once.
#[derive(Default)]
struct RecordingSleeper {
    waits: std::sync::Mutex<Vec<u64>>,
}

impl RecordingSleeper {
    fn waits(&self) -> Vec<u64> {
        self.waits.lock().unwrap().clone()
    }
}

impl crate::retry::Sleeper for RecordingSleeper {
    fn sleep<'a>(
        &'a self,
        d: std::time::Duration,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        self.waits.lock().unwrap().push(d.as_secs());
        Box::pin(async {})
    }
}

const OK_RESULT: &str = r#"printf '%s\n' '{"type":"result","is_error":false,"result":"RECOVERED","total_cost_usd":0.01,"usage":{"input_tokens":1,"output_tokens":1}}'"#;

/// A fake `claude` whose first `failures` runs execute `failure_body` and whose later runs
/// answer. A counter file in the fake's folder counts the runs.
fn flaky_claude(tag: &str, failures: u32, failure_body: &str) -> FakeClaude {
    let script = format!(
        "#!/bin/sh\nc=\"`dirname \"$0\"`/count\"\nn=`cat \"$c\" 2>/dev/null || echo 0`\nn=`expr $n + 1`\necho $n > \"$c\"\nif [ $n -le {failures} ]; then\n{failure_body}\nfi\ncat > /dev/null\n{OK_RESULT}\n"
    );
    FakeClaude::new(tag, &script)
}

fn runs_of(fake: &FakeClaude) -> u32 {
    std::fs::read_to_string(fake.dir.join("count"))
        .unwrap_or_default()
        .trim()
        .parse()
        .unwrap_or(0)
}

fn llm_with(sleeper: &std::sync::Arc<RecordingSleeper>) -> Llm {
    cli_llm().with_sleeper(sleeper.clone())
}

/// A non-zero exit with nothing streamed is retried on the standard schedule.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn cli_non_zero_exit_with_nothing_streamed_is_retried_then_succeeds() {
    let fake = flaky_claude("cli-exit-retry", 1, "echo 'connection reset' >&2\nexit 1");
    let _env = fake_cli_env(&fake.dir, 5);
    let sleeper = std::sync::Arc::new(RecordingSleeper::default());

    let resp = llm_with(&sleeper)
        .complete(LlmRequest::new("p").with_model("claude-sonnet-5-5"))
        .await
        .expect("the second run answers");

    assert_eq!(resp.text, "RECOVERED");
    assert_eq!(runs_of(&fake), 2);
    assert_eq!(
        sleeper.waits(),
        vec![2],
        "the standard first wait, injected"
    );
}

/// Overloaded or rate-limit text reported by the CLI is retried; overloaded takes the
/// longer schedule.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn cli_overloaded_text_is_retried_on_the_longer_schedule() {
    let fake = flaky_claude(
        "cli-overloaded",
        2,
        r#"printf '%s\n' '{"type":"result","is_error":true,"result":"API Error: 529 overloaded_error"}'
exit 1"#,
    );
    let _env = fake_cli_env(&fake.dir, 5);
    let sleeper = std::sync::Arc::new(RecordingSleeper::default());

    let resp = llm_with(&sleeper)
        .complete(LlmRequest::new("p").with_model("claude-sonnet-5-5"))
        .await
        .expect("the third run answers");

    assert_eq!(resp.text, "RECOVERED");
    assert_eq!(runs_of(&fake), 3);
    assert_eq!(sleeper.waits(), vec![5, 20]);
}

/// The silent and the stalled timeouts are retried: a hung process is the CLI's form of an
/// overloaded provider.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn cli_timeout_is_retried() {
    let fake = flaky_claude("cli-timeout-retry", 1, "exec sleep 30");
    let _env = fake_cli_env(&fake.dir, 1);
    let sleeper = std::sync::Arc::new(RecordingSleeper::default());

    let resp = llm_with(&sleeper)
        .complete(LlmRequest::new("p").with_model("claude-sonnet-5-5"))
        .await
        .expect("the second run answers");

    assert_eq!(resp.text, "RECOVERED");
    assert_eq!(runs_of(&fake), 2);
    assert_eq!(sleeper.waits().len(), 1);
}

/// An attempt that streamed text and then failed is superseded: the retry's text follows a
/// marker, so a live transcript never shows the two answers run together.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_cli_retry_marks_the_earlier_streamed_text_as_superseded() {
    let fake = flaky_claude(
        "cli-superseded",
        1,
        r#"printf '%s\n' '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"PARTIAL"}}}'
printf '%s\n' '{"type":"result","is_error":true,"result":"API Error: 529 overloaded_error"}'
exit 1"#,
    );
    let _env = fake_cli_env(&fake.dir, 5);
    let sleeper = std::sync::Arc::new(RecordingSleeper::default());

    let mut seen = String::new();
    let resp = llm_with(&sleeper)
        .complete_streaming(
            LlmRequest::new("p").with_model("claude-sonnet-5-5"),
            &mut |d| seen.push_str(d),
        )
        .await
        .expect("the second run answers");

    assert_eq!(resp.text, "RECOVERED");
    assert_eq!(runs_of(&fake), 2);
    let partial = seen.find("PARTIAL").expect("the failed attempt streamed");
    let marker = seen
        .find(CLI_ATTEMPT_SUPERSEDED)
        .expect("the retry marks the earlier text superseded");
    assert!(partial < marker, "{seen:?}");
}

/// A retry after an attempt that streamed nothing adds no marker.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_cli_retry_after_a_silent_failure_adds_no_marker() {
    let fake = flaky_claude("cli-no-marker", 1, "echo 'connection reset' >&2\nexit 1");
    let _env = fake_cli_env(&fake.dir, 5);
    let sleeper = std::sync::Arc::new(RecordingSleeper::default());
    let mut seen = String::new();
    llm_with(&sleeper)
        .complete_streaming(
            LlmRequest::new("p").with_model("claude-sonnet-5-5"),
            &mut |d| seen.push_str(d),
        )
        .await
        .expect("the second run answers");
    assert!(!seen.contains(CLI_ATTEMPT_SUPERSEDED), "{seen:?}");
}

/// A login or billing failure is not retried: waiting does not log anyone in.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn cli_auth_failure_is_not_retried_and_is_classed_auth_or_billing() {
    let fake = flaky_claude(
        "cli-auth",
        9,
        r#"printf '%s\n' '{"type":"result","is_error":true,"result":"Invalid API key. Please run /login"}'
exit 1"#,
    );
    let _env = fake_cli_env(&fake.dir, 5);
    let sleeper = std::sync::Arc::new(RecordingSleeper::default());

    let err = llm_with(&sleeper)
        .complete(LlmRequest::new("p").with_model("claude-sonnet-5-5"))
        .await
        .expect_err("auth failure surfaces");

    assert_eq!(runs_of(&fake), 1, "one run, no retry");
    assert!(sleeper.waits().is_empty());
    assert_eq!(
        crate::failure::classify_error(&err),
        crate::failure::FailureClass::AuthOrBilling
    );
}

/// A missing binary is not retried either.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn cli_missing_binary_is_not_retried() {
    if camerata_test_env::own_process(cli_missing_binary_is_not_retried) {
        return;
    }
    let empty = std::env::temp_dir().join(format!("camerata-llm-nobin-{}", std::process::id()));
    std::fs::create_dir_all(&empty).expect("dir");
    let _path = camerata_test_env::EnvGuard::set("PATH", empty.display().to_string());
    let sleeper = std::sync::Arc::new(RecordingSleeper::default());

    let err = llm_with(&sleeper)
        .complete(LlmRequest::new("p").with_model("claude-sonnet-5-5"))
        .await
        .expect_err("no claude on PATH");

    assert!(err.to_string().contains("was not found on PATH"), "{err}");
    assert!(sleeper.waits().is_empty());
    assert_eq!(
        crate::failure::classify_error(&err),
        crate::failure::FailureClass::AuthOrBilling
    );
    let _ = std::fs::remove_dir_all(&empty);
}

/// When every attempt fails the error is a transport failure whose trail has one record per
/// attempt, each with the exit code, the stderr tail and the wait before the next one.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn cli_exhausted_retries_leave_a_trail_with_exit_code_and_stderr() {
    let fake = flaky_claude(
        "cli-exhausted",
        99,
        "echo 'upstream connect error' >&2\necho 'key sk-ant-api03-AAAAAAAAAAAAAAAA1234' >&2\nexit 7",
    );
    let _env = fake_cli_env(&fake.dir, 5);
    let sleeper = std::sync::Arc::new(RecordingSleeper::default());

    let err = llm_with(&sleeper)
        .complete(LlmRequest::new("p").with_model("claude-sonnet-5-5"))
        .await
        .expect_err("every run fails");

    assert_eq!(runs_of(&fake), 4, "first run plus three retries");
    assert_eq!(sleeper.waits(), vec![2, 8, 30]);
    let failure = crate::failure::call_failure_of(&err).expect("typed failure");
    assert_eq!(failure.class, crate::failure::FailureClass::Transport);
    assert_eq!(failure.attempts.len(), 4);
    let first = &failure.attempts[0];
    assert_eq!(first.backend, "cli");
    assert_eq!(first.exit_code, Some(7));
    let tail = first.stderr_tail.as_deref().unwrap_or_default();
    assert!(tail.contains("upstream connect error"), "{tail}");
    assert!(!tail.contains("AAAAAAAA"), "secrets are scrubbed: {tail}");
    assert_eq!(first.wait_secs, Some(2));
    assert_eq!(failure.attempts[3].wait_secs, None);
}

// ── Request shape for the strict models (HTTP 400 if wrong) ───────────────────────────

const STRICT_MODELS: [&str; 4] = [
    "claude-fable-5-1",
    "claude-opus-5-5",
    "claude-sonnet-5-5",
    "claude-haiku-5-5",
];

/// Every field the strict models answer with HTTP 400, asserted absent from a body. The one
/// `thinking` shape every 5.x model accepts, `{type: "adaptive"}` with a display, is allowed
/// (the streamed leg asks for it so a thinking phase is not silence); a budget or a
/// `disabled` thinking is not.
fn assert_no_rejected_fields(body: &serde_json::Value, what: &str) {
    for key in ["temperature", "top_p", "top_k"] {
        assert!(body.get(key).is_none(), "{what}: `{key}` must not be sent");
    }
    if let Some(thinking) = body.get("thinking") {
        assert_eq!(thinking["type"], "adaptive", "{what}: {thinking}");
        assert!(
            thinking.get("budget_tokens").is_none(),
            "{what}: a thinking budget is rejected"
        );
    }
    let tc = body.get("tool_choice");
    assert!(
        tc.is_none() || tc.unwrap()["type"] == "auto",
        "{what}: tool_choice must be absent or auto, got {tc:?}"
    );
    if let Some(msgs) = body["messages"].as_array() {
        assert_ne!(
            msgs.last().and_then(|m| m["role"].as_str()),
            Some("assistant"),
            "{what}: the last message must not be an assistant prefill"
        );
    }
}

pub(super) fn shape_request() -> LlmRequest {
    LlmRequest::new("review this code\nsecond segment\ntail")
        .with_system("You are an auditor.")
        .with_max_tokens(8192)
        .with_cache_breakpoints(vec![17, 32])
}

#[test]
fn complete_request_for_every_new_model_has_no_rejected_fields() {
    for model in STRICT_MODELS {
        let body = messages_request_body(&shape_request(), model, CacheTtl::FiveMinutes);
        assert_no_rejected_fields(&body, &format!("complete/{model}"));
        assert_eq!(body["model"], model);
        assert_eq!(body["max_tokens"], 8192);
    }
}

#[test]
fn batch_item_for_every_new_model_has_no_rejected_fields() {
    for model in STRICT_MODELS {
        let item = build_batch_item("c0-b0", &shape_request(), model, BATCH_CACHE_TTL);
        let v = serde_json::to_value(&item).unwrap();
        assert_no_rejected_fields(&v["params"], &format!("batch/{model}"));
    }
}

#[test]
fn count_tokens_request_for_every_new_model_has_no_rejected_fields() {
    for model in STRICT_MODELS {
        let body = count_tokens_body(&shape_request(), model);
        assert_no_rejected_fields(&body, &format!("count_tokens/{model}"));
    }
}

/// Opus 5.5 and Haiku 5.5 default to `medium` effort; every audit call was tuned on the old
/// `high` default, so both request kinds that run the model must ask for `high` explicitly.
/// The other two default to the effort we want and must not carry an `output_config`.
#[test]
fn effort_is_set_high_only_where_the_model_defaults_lower() {
    for model in STRICT_MODELS {
        let wants_high = matches!(model, "claude-opus-5-5" | "claude-haiku-5-5");
        let complete = messages_request_body(&shape_request(), model, CacheTtl::FiveMinutes);
        let batch = serde_json::to_value(build_batch_item(
            "c0-b0",
            &shape_request(),
            model,
            BATCH_CACHE_TTL,
        ))
        .unwrap();
        if wants_high {
            assert_eq!(complete["output_config"]["effort"], "high", "{model}");
            assert_eq!(
                batch["params"]["output_config"]["effort"], "high",
                "{model}"
            );
        } else {
            assert!(complete.get("output_config").is_none(), "{model}");
            assert!(batch["params"].get("output_config").is_none(), "{model}");
        }
    }
}

#[test]
fn legacy_models_get_the_request_they_always_got() {
    for model in [
        "claude-opus-5",
        "claude-sonnet-5",
        "claude-haiku-4-5-20251001",
    ] {
        let body = messages_request_body(&shape_request(), model, CacheTtl::FiveMinutes);
        assert!(body.get("output_config").is_none(), "{model}");
    }
}

// ── Refusal: stop_reason "refusal" with HTTP 200 is a FAILED pass, never "no findings" ──

#[test]
fn a_refusal_stop_reason_is_an_error() {
    let msg = serde_json::json!({
        "model": "claude-opus-5-5",
        "content": [],
        "stop_reason": "refusal",
        "usage": {"input_tokens": 10, "output_tokens": 0}
    });
    let err = refusal_error(&msg).expect("refusal must be an error");
    assert!(err.to_string().contains("refus"), "{err}");
    for ok in ["end_turn", "max_tokens", "tool_use", "stop_sequence"] {
        let m = serde_json::json!({"stop_reason": ok});
        assert!(refusal_error(&m).is_none(), "{ok} is not a refusal");
    }
    assert!(refusal_error(&serde_json::json!({})).is_none());
}

/// A 429 that outlasts the retries is a typed rate-limit failure whose last attempt keeps the
/// `retry-after` the provider sent, so a caller that waits knows how long.
#[test]
fn a_429_that_outlasts_the_retries_is_rate_limited_and_keeps_its_retry_after() {
    let mut last = crate::failure::AttemptRecord::new("api", "m");
    last.http_status = Some(429);
    last.retry_after_secs = Some(37);
    let out = crate::retry::ApiOutcome {
        status: 429,
        body: r#"{"error":{"type":"rate_limit_error","message":"Number of request tokens has exceeded your per-minute rate limit"}}"#.to_string(),
        attempts: vec![last],
    };
    let err = http_failure("Anthropic API", out);
    let failure = crate::failure::call_failure_of(&err).expect("a typed failure");
    assert_eq!(failure.class, crate::failure::FailureClass::RateLimited);
    assert!(failure.retryable);
    assert_eq!(
        crate::failure::retry_after_of(&err),
        Some(std::time::Duration::from_secs(37))
    );
}

/// A batch submit, poll or fetch that ends on an HTTP error is a typed failure that keeps
/// every attempt (status, provider message, request id, wait), exactly like a real-time call,
/// and the message keeps the wording callers have always seen.
#[test]
fn a_failed_batch_call_keeps_its_class_message_and_every_attempt() {
    let mut first = crate::failure::AttemptRecord::new("api", "m");
    first.http_status = Some(529);
    first.request_id = Some("req_1".to_string());
    first.wait_secs = Some(5);
    let mut last = crate::failure::AttemptRecord::new("api", "m");
    last.http_status = Some(529);
    let out = crate::retry::ApiOutcome {
        status: 529,
        body: r#"{"error":{"type":"overloaded_error","message":"Overloaded"}}"#.to_string(),
        attempts: vec![first, last],
    };
    let err = http_failure("Message Batches API", out);
    assert!(
        err.to_string().starts_with("Message Batches API HTTP 529"),
        "{err}"
    );
    let failure = crate::failure::call_failure_of(&err).expect("a typed failure");
    assert_eq!(failure.class, crate::failure::FailureClass::RateLimited);
    assert_eq!(failure.attempts.len(), 2);
    assert_eq!(failure.attempts[0].request_id.as_deref(), Some("req_1"));
}

#[test]
fn a_refused_batch_item_is_an_error_row_and_is_absent_from_the_results_map() {
    let refused = r#"{"custom_id":"c0-b0","result":{"type":"succeeded","message":{"model":"claude-opus-5-5","content":[],"stop_reason":"refusal","usage":{"input_tokens":1,"output_tokens":0}}}}"#;
    let fine = r#"{"custom_id":"c0-b1","result":{"type":"succeeded","message":{"model":"claude-opus-5-5","content":[{"type":"text","text":"{}"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":2}}}}"#;
    let rows = parse_batch_results_jsonl(&format!("{refused}\n{fine}\n"), BATCH_CACHE_TTL).unwrap();
    assert_eq!(rows.len(), 2);
    let r0 = rows.iter().find(|r| r.custom_id == "c0-b0").unwrap();
    assert!(r0.response.is_none(), "a refusal carries no response");
    assert!(r0.error.as_deref().unwrap().contains("refus"));
    let results = reassemble_batch_results(rows);
    assert!(
        !results.responses.contains_key("c0-b0"),
        "the refused item has no response"
    );
    assert!(
        results.errors["c0-b0"].contains("refus"),
        "its reason is kept and names the refusal"
    );
    assert!(results.responses.contains_key("c0-b1"));
}

/// #889: the session is on the run's list ON DISK before the call is made. The stand-in copies
/// the list as it starts, so what it saw is what a crash during the call would have left.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_journaled_sink_has_the_session_on_disk_before_the_call_runs() {
    let fake = FakeClaude::new(
        "journal-first",
        r#"#!/bin/sh
D="$(dirname "$0")"
cp "$D/list.jsonl" "$D/seen-at-start.txt"
printf '%s\n' "$@" > "$D/args.txt"
cat > /dev/null
printf '%s\n' '{"type":"result","is_error":false,"result":"OK","total_cost_usd":0.01,"usage":{"input_tokens":1,"output_tokens":1}}'
"#,
    );
    let _env = fake_cli_env(&fake.dir, 5);
    let list = fake.dir.join("list.jsonl");
    let sink = SessionSink::journaled(&list);
    let llm = cli_llm().with_session_sink(sink.clone());

    llm.complete(LlmRequest::new("a prompt").with_model("claude-sonnet-5-5"))
        .await
        .expect("fake claude answers");

    let args = std::fs::read_to_string(fake.dir.join("args.txt")).unwrap();
    let lines: Vec<&str> = args.lines().collect();
    let at = lines.iter().position(|a| *a == "--session-id").unwrap();
    let seen = std::fs::read_to_string(fake.dir.join("seen-at-start.txt")).unwrap();
    assert!(
        seen.contains(lines[at + 1]),
        "the list on disk named the session when the call started: {seen}"
    );
    let kept = crate::session_sink::read_session_list(&list).unwrap();
    assert_eq!(kept, sink.snapshot());
}

/// #889: a list that cannot be written means no call is made (fail closed), and the error says
/// so in plain words.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_list_that_cannot_be_written_means_no_call_is_made() {
    let fake = FakeClaude::new(
        "journal-unwritable",
        r#"#!/bin/sh
touch "$(dirname "$0")/ran.txt"
cat > /dev/null
printf '%s\n' '{"type":"result","is_error":false,"result":"OK","total_cost_usd":0.01,"usage":{"input_tokens":1,"output_tokens":1}}'
"#,
    );
    let _env = fake_cli_env(&fake.dir, 5);
    // A plain file where the list's folder should be: nothing can be created under it.
    let blocker = fake.dir.join("blocker");
    std::fs::write(&blocker, "not a folder").unwrap();
    let sink = SessionSink::journaled(blocker.join("lists").join("run.jsonl"));
    let llm = cli_llm().with_session_sink(sink.clone());

    let err = llm
        .complete(LlmRequest::new("prompt").with_model("claude-sonnet-5-5"))
        .await
        .expect_err("the call must not be made");

    let text = format!("{err:#}");
    assert!(
        text.contains("could not be written") && text.contains("Nothing was sent to the model"),
        "{text}"
    );
    assert!(
        !fake.dir.join("ran.txt").exists(),
        "the stand-in claude was never started"
    );
    assert!(
        sink.snapshot().is_empty(),
        "nothing was recorded as spawned"
    );
}

/// #889: a sink made for a run with nowhere to keep its list refuses every call.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refusing_sink_makes_no_call() {
    let fake = FakeClaude::new(
        "journal-refusing",
        r#"#!/bin/sh
touch "$(dirname "$0")/ran.txt"
cat > /dev/null
"#,
    );
    let _env = fake_cli_env(&fake.dir, 5);
    let llm = cli_llm().with_session_sink(SessionSink::refusing("there is no place for the list"));

    let err = llm
        .complete(LlmRequest::new("prompt").with_model("claude-sonnet-5-5"))
        .await
        .expect_err("refused");

    assert!(format!("{err:#}").contains("there is no place for the list"));
    assert!(!fake.dir.join("ran.txt").exists());
}

/// #1000: a model call stays in flight on its list until its `claude` process is gone, so a
/// delete of the list (which waits for the calls in flight) never removes the list while the
/// process can still write its session file. The stand-in marks that it ran; the call's end is
/// observed through the list's hook, and by then the stand-in must have run.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_call_stays_in_flight_on_its_list_until_its_process_is_gone() {
    let fake = FakeClaude::new(
        "in-flight",
        r#"#!/bin/sh
cat > /dev/null
touch "$(dirname "$0")/ran.txt"
printf '%s\n' '{"type":"result","is_error":false,"result":"OK","total_cost_usd":0.01,"usage":{"input_tokens":1,"output_tokens":1}}'
"#,
    );
    let _env = fake_cli_env(&fake.dir, 5);
    let list = fake.dir.join("list.jsonl");
    let ran = fake.dir.join("ran.txt");
    let seen_at_end: std::sync::Arc<std::sync::Mutex<Vec<bool>>> = Default::default();
    let _hook = {
        let seen_at_end = seen_at_end.clone();
        let ran = ran.clone();
        crate::session_sink::list_hooks::set(&list, move |point| {
            if point == crate::session_sink::ListPoint::CallEnded {
                seen_at_end.lock().unwrap().push(ran.exists());
            }
        })
    };
    let llm = cli_llm().with_session_sink(SessionSink::journaled(&list));

    llm.complete(LlmRequest::new("a prompt").with_model("claude-sonnet-5-5"))
        .await
        .expect("fake claude answers");

    assert_eq!(
        *seen_at_end.lock().unwrap(),
        [true],
        "the one call ended on its list only after its process had run"
    );
}

/// #1000 round 1: a call refused because its list is being deleted says so, and tells the user
/// to run it again once the delete has finished. Nothing is wrong with the state folder, so the
/// message does not send them to make it writable. The deletion's hold on the calls is taken by
/// hand, as it is between its wait and the list's lock.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_call_refused_while_its_list_is_deleted_says_to_run_it_again_after_the_delete() {
    let fake = FakeClaude::new(
        "journal-deleting",
        r#"#!/bin/sh
touch "$(dirname "$0")/ran.txt"
cat > /dev/null
"#,
    );
    let _env = fake_cli_env(&fake.dir, 5);
    let list = fake.dir.join("list.jsonl");
    std::fs::write(&list, "").unwrap();
    let calls = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(crate::session_sink::calls_lock_path(&list))
        .unwrap();
    calls.lock().unwrap();
    let llm = cli_llm().with_session_sink(SessionSink::journaled(&list));

    let err = llm
        .complete(LlmRequest::new("prompt").with_model("claude-sonnet-5-5"))
        .await
        .expect_err("the call must not be made");

    let text = format!("{err:#}");
    assert!(text.contains("is being deleted right now"), "{text}");
    assert!(
        text.contains("Run it again once the delete has finished."),
        "{text}"
    );
    assert!(!text.contains("writable"), "{text}");
    assert!(!fake.dir.join("ran.txt").exists(), "no call was made");
}
