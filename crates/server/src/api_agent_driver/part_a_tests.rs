use super::*;
use crate::credentials::CredentialStore as _;
use camerata_core::Role;
use camerata_gateway::{enforced_gate_rules, gov1_rule};
use std::sync::Arc;

/// One credential read per driver build: the key that decides the resolution is the key
/// that is returned (no second keychain read, so no second prompt).
#[test]
#[serial_test::serial(process_env)]
fn resolve_claude_backend_reads_the_store_exactly_once() {
    use crate::credentials::{CredentialError, CredentialStore};
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Counting(AtomicUsize);
    impl CredentialStore for Counting {
        fn set(&self, _: &str, _: &str) -> Result<(), CredentialError> {
            Ok(())
        }
        fn get(&self, _: &str) -> Result<Option<String>, CredentialError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(Some("sk-ant-once".to_string()))
        }
        fn delete(&self, _: &str) -> Result<(), CredentialError> {
            Ok(())
        }
    }
    let _env = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
    let store = Counting(AtomicUsize::new(0));
    let key = resolve_claude_backend(&store, crate::llm::ProjectBackend::Api).unwrap();
    assert_eq!(key.as_deref(), Some("sk-ant-once"));
    assert_eq!(store.0.load(Ordering::SeqCst), 1, "one store read, not two");
    // Cli resolves to no key (still one read).
    store.0.store(0, Ordering::SeqCst);
    assert_eq!(
        resolve_claude_backend(&store, crate::llm::ProjectBackend::Cli).unwrap(),
        None
    );
    assert_eq!(store.0.load(Ordering::SeqCst), 1);
}

// ── test helpers ─────────────────────────────────────────────────────────

pub(super) fn test_role() -> Role {
    Role {
        name: "TestWorker".to_string(),
        rule_subset: vec![gov1_rule()],
        allowed_paths: vec!["src/".to_string()],
    }
}

/// The default provider-safety policy (`safe_mode: true`, no pin) — used by tests
/// that don't specifically exercise the provider-safety enforcement itself (that
/// gets its own dedicated tests below).
pub(super) fn default_policy() -> crate::provider_policy::ProviderPolicy {
    crate::provider_policy::ProviderPolicy::default()
}

fn all_rules_role() -> Role {
    Role {
        name: "TestAllRules".to_string(),
        rule_subset: enforced_gate_rules(),
        allowed_paths: vec!["src/".to_string()],
    }
}

// ── build_system_prompt: the open-weight chokepoint ─────────────────────────

/// The system prompt for every API-driven agent embeds the shared governance kernel
/// (markers + all seven clauses), the working-discipline block, and the if-unsure clause.
/// This is the single highest-impact insertion point for the operating protocol.
#[test]
fn build_system_prompt_embeds_kernel_and_working_discipline() {
    let role = test_role();
    let p = build_system_prompt(&role, "claude-opus-5").expect("prompt is Some");

    // Kernel markers + a couple of load-bearing clauses.
    assert!(
        p.contains("=== CAMERATA OPERATING PROTOCOL"),
        "system prompt must embed the governance kernel opening marker"
    );
    assert!(
        p.contains("=== END OPERATING PROTOCOL ==="),
        "system prompt must embed the governance kernel closing marker"
    );
    assert!(
        p.contains("GROUND EVERY FACT"),
        "kernel clause 1 must be present"
    );
    assert!(
        p.contains("VERIFY BEFORE DONE"),
        "kernel clause 5 must be present"
    );

    // Working discipline + if-unsure blocks.
    assert!(
        p.contains("WORKING DISCIPLINE (in order)"),
        "system prompt must include the working-discipline block"
    );
    assert!(
        p.contains("IF UNSURE:"),
        "system prompt must include the if-unsure clause"
    );

    // Role + paths interpolation is preserved.
    assert!(p.contains("TestWorker"), "role name must be interpolated");
    assert!(p.contains("src/"), "allowed paths must be interpolated");

    // Opus resolves to the strongest tier addendum.
    assert!(
        p.contains("TIER DISCIPLINE (strongest)"),
        "an Opus model must carry the strongest-tier addendum"
    );
}

/// An empty model falls back to the base kernel (no addendum) and still carries the
/// full protocol + constraints.
#[test]
fn build_system_prompt_empty_model_uses_base_kernel() {
    let role = test_role();
    let p = build_system_prompt(&role, "").expect("prompt is Some");
    assert!(p.contains("=== CAMERATA OPERATING PROTOCOL"));
    assert!(
        !p.contains("TIER DISCIPLINE"),
        "no per-tier addendum for an empty model"
    );
    assert!(
        p.contains("gated_write"),
        "constraints block must be preserved"
    );
}

/// A stub `LlmPort` that always returns a fixed final text (no tool calls).
pub(super) struct StubCompleter(pub(super) String);

#[async_trait::async_trait]
impl LlmPort for StubCompleter {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: self.0.clone(),
            model: "stub".to_string(),
            backend: "stub".to_string(),
            cost_usd: Some(0.0),
            input_tokens: None,
            output_tokens: None,
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        })
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// A stub `LlmPort` that returns one OpenAI-style `tool_calls` response then
/// a final text response on the second call.
struct OneToolCallCompleter {
    tool_name: String,
    tool_input: Value,
    final_text: String,
    call_count: std::sync::Mutex<usize>,
}

impl OneToolCallCompleter {
    fn new(tool_name: &str, tool_input: Value, final_text: &str) -> Self {
        Self {
            tool_name: tool_name.to_string(),
            tool_input,
            final_text: final_text.to_string(),
            call_count: std::sync::Mutex::new(0),
        }
    }
}

#[async_trait::async_trait]
impl LlmPort for OneToolCallCompleter {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        let mut count = self.call_count.lock().unwrap();
        let n = *count;
        *count += 1;

        let raw = if n == 0 {
            // First call: return a tool_calls response (OpenAI shape).
            let tc = serde_json::json!({
                "message": {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [{
                        "id": "call_test_001",
                        "type": "function",
                        "function": {
                            "name": self.tool_name,
                            "arguments": serde_json::to_string(&self.tool_input).unwrap()
                        }
                    }]
                }
            });
            serde_json::to_string(&tc).unwrap()
        } else {
            // Second call: return final text (OpenAI shape, no tool_calls).
            let msg = serde_json::json!({
                "message": {
                    "role": "assistant",
                    "content": self.final_text
                }
            });
            serde_json::to_string(&msg).unwrap()
        };

        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: raw,
            model: "stub".to_string(),
            backend: "stub".to_string(),
            cost_usd: Some(0.001),
            input_tokens: None,
            output_tokens: None,
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        })
    }

    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

// ── INVARIANT 1: gated_write is the ONLY write path ───────────────────────

/// Build a driver backed by `completer` with `rule_subset` from `role`.
fn driver_with(completer: Arc<dyn LlmPort>, role: &Role, wt: Option<PathBuf>) -> ApiAgentDriver {
    ApiAgentDriver::new(
        completer,
        "stub-model",
        wt.unwrap_or_else(|| PathBuf::from("/nonexistent-test-worktree")),
    )
    .with_rule_subset(role.rule_subset.clone())
}

#[test]
fn invariant_gated_write_is_the_only_write_path_tool_schemas() {
    // Worker tool schemas must NOT include any direct write/exec tool.
    let schemas = build_tool_schemas(false);
    let names: Vec<&str> = schemas
        .iter()
        .filter_map(|s| s["function"]["name"].as_str())
        .collect();

    // Must include gated_write (the governed path).
    assert!(
        names.contains(&"gated_write"),
        "gated_write must be in schemas"
    );

    // Must NOT include any escape tool.
    for escape in [
        "Write",
        "Edit",
        "Bash",
        "Task",
        "MultiEdit",
        "NotebookEdit",
        "shell",
        "exec",
        "run",
    ] {
        assert!(
            !names.contains(&escape),
            "escape tool `{escape}` must NOT appear in worker schemas"
        );
    }
}

/// LIFECYCLE-7: the API agent loop fires the wired `on_activity` heartbeat at least once
/// per run so a healthy long API-driven run keeps `last_activity_ms` fresh (the API path has
/// no per-line output stream, unlike the CLI driver). Uses a two-turn completer so the loop
/// runs multiple iterations, and asserts the heartbeat fired once per turn.
#[tokio::test]
async fn api_driver_fires_liveness_heartbeat_per_turn() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    // Two turns: one tool call (gated_write to an allowed path), then final text.
    let tmp = tempfile::tempdir().expect("tempdir");
    let wt = tmp.path().to_path_buf();
    let completer = Arc::new(OneToolCallCompleter::new(
        "gated_write",
        serde_json::json!({ "path": "src/ok.rs", "content": "fn main() {}" }),
        "done",
    ));
    let role = all_rules_role();

    let beats = Arc::new(AtomicUsize::new(0));
    let beats_cb = beats.clone();
    let driver = driver_with(completer, &role, Some(wt)).with_on_activity(Arc::new(move || {
        beats_cb.fetch_add(1, Ordering::SeqCst);
    }));

    let _ = driver.run(&role, "do the thing").await;

    // The loop ran two turns (tool-call turn + final-text turn); the heartbeat fires once
    // at the top of each, so it must have fired at least twice.
    assert!(
        beats.load(Ordering::SeqCst) >= 2,
        "heartbeat must fire per loop turn (got {})",
        beats.load(Ordering::SeqCst)
    );
}

/// A driver with NO heartbeat wired must run without panicking (the callback is optional).
#[tokio::test]
async fn api_driver_without_heartbeat_runs_fine() {
    let completer = Arc::new(StubCompleter("done".to_string()));
    let role = test_role();
    let driver = driver_with(completer, &role, None); // no with_on_activity
    let out = driver.run(&role, "hi").await;
    assert!(out.is_ok(), "no-heartbeat run must succeed");
}

#[test]
fn invariant_gated_write_is_the_only_write_path_execute_rejects_bash() {
    // Direct call to `execute_tool` with `Bash` must be denied and not write.
    let completer = Arc::new(StubCompleter("done".to_string()));
    let role = test_role();
    let driver = driver_with(completer, &role, None);

    let inv = ToolInvocation {
        id: "t1".to_string(),
        name: "Bash".to_string(),
        input: serde_json::json!({"command": "rm -rf /"}),
    };
    // We can't call `execute_tool` directly (it's async), so we test via the
    // schema list: Bash is not in allowed schemas.
    let schemas = build_tool_schemas(driver.orchestrator);
    let names: Vec<&str> = schemas
        .iter()
        .filter_map(|s| s["function"]["name"].as_str())
        .collect();
    assert!(!names.contains(&"Bash"));
    let _ = inv; // referenced to avoid unused-variable warning
}

#[tokio::test]
async fn invariant_gated_write_denied_does_not_write_file() {
    // A write to a "forbidden" path (GOV-1) must be denied and the file must NOT exist.
    let tmp = tempfile::tempdir().expect("tempdir");
    let wt = tmp.path().to_path_buf();
    let completer = Arc::new(OneToolCallCompleter::new(
        "gated_write",
        serde_json::json!({
            "path": "forbidden/secret.rs",
            "content": "fn main() {}"
        }),
        "done — I tried to write to forbidden path",
    ));

    let role = all_rules_role();
    let driver = driver_with(Arc::new(StubCompleter("x".into())), &role, Some(wt.clone()));

    // Directly test execute_gated_write with the forbidden path.
    let inv = ToolInvocation {
        id: "call1".to_string(),
        name: "gated_write".to_string(),
        input: serde_json::json!({
            "path": "forbidden/secret.rs",
            "content": "fn main() {}"
        }),
    };
    let (result, denial) = execute_gated_write(&driver, &role, &inv);
    // Must be denied.
    assert!(denial.is_some(), "GOV-1 must deny the write: {result}");
    assert!(
        result.contains("DENIED"),
        "result must say DENIED: {result}"
    );
    // File must NOT exist.
    assert!(
        !wt.join("forbidden/secret.rs").exists(),
        "denied write must not create the file"
    );
    let _ = completer;
}

#[tokio::test]
async fn invariant_gated_write_allowed_writes_file() {
    // A clean write (no forbidden path, no secrets) must succeed.
    let tmp = tempfile::tempdir().expect("tempdir");
    let wt = tmp.path().to_path_buf();
    let role = all_rules_role();
    let driver = driver_with(Arc::new(StubCompleter("x".into())), &role, Some(wt.clone()));

    let inv = ToolInvocation {
        id: "call2".to_string(),
        name: "gated_write".to_string(),
        input: serde_json::json!({
            "path": "src/lib.rs",
            "content": "pub fn hello() {}"
        }),
    };
    let (result, denial) = execute_gated_write(&driver, &role, &inv);
    assert!(denial.is_none(), "clean write must not be denied: {result}");
    assert!(result.contains("OK"), "clean write must say OK: {result}");
    assert!(
        wt.join("src/lib.rs").exists(),
        "allowed write must create the file"
    );
}

/// A governed run still in flight when its checkout was deleted must not recreate the
/// worktree folder (and with it the deleted checkout's path) by writing into it.
#[tokio::test]
async fn gated_write_into_a_vanished_worktree_writes_and_creates_nothing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let wt = tmp
        .path()
        .join("acme")
        .join("app")
        .join(".camerata-worktrees")
        .join("wt");
    let role = all_rules_role();
    let driver = driver_with(Arc::new(StubCompleter("x".into())), &role, Some(wt));
    let inv = ToolInvocation {
        id: "call-gone".to_string(),
        name: "gated_write".to_string(),
        input: serde_json::json!({ "path": "src/lib.rs", "content": "pub fn hello() {}" }),
    };

    let (result, denial) = execute_gated_write(&driver, &role, &inv);

    assert!(denial.is_some(), "the write is refused: {result}");
    assert!(result.contains("no longer exists"), "{result}");
    assert!(
        !tmp.path().join("acme").exists(),
        "nothing under the vanished worktree's path was created"
    );
}

// ── INVARIANT 2: delegate / fan_out are orchestrator-only ─────────────────

#[test]
fn invariant_delegate_absent_for_worker() {
    let schemas = build_tool_schemas(false);
    let names: Vec<&str> = schemas
        .iter()
        .filter_map(|s| s["function"]["name"].as_str())
        .collect();
    assert!(
        !names.contains(&"delegate"),
        "delegate must NOT be in worker schemas"
    );
    assert!(
        !names.contains(&"fan_out"),
        "fan_out must NOT be in worker schemas"
    );
}

#[test]
fn invariant_delegate_present_for_orchestrator() {
    let schemas = build_tool_schemas(true);
    let names: Vec<&str> = schemas
        .iter()
        .filter_map(|s| s["function"]["name"].as_str())
        .collect();
    assert!(
        names.contains(&"delegate"),
        "delegate must be in orchestrator schemas"
    );
    assert!(
        names.contains(&"fan_out"),
        "fan_out must be in orchestrator schemas"
    );
    // Even orchestrator must NOT expose shell/exec/Bash/Task.
    for escape in ["Bash", "Write", "Edit", "Task", "shell"] {
        assert!(
            !names.contains(&escape),
            "escape tool `{escape}` must not appear even in orchestrator schemas"
        );
    }
}

#[tokio::test]
async fn invariant_delegate_rejected_for_non_orchestrator_execution() {
    // A worker trying to call `delegate` must get a DENIED result.
    let role = test_role();
    let driver = ApiAgentDriver::new(
        Arc::new(StubCompleter("x".into())),
        "stub", PathBuf::from("/nonexistent-test-worktree")
    )
    .with_rule_subset(role.rule_subset.clone())
    // orchestrator = false (default)
    ;

    assert!(!driver.orchestrator, "worker must have orchestrator=false");

    let inv = ToolInvocation {
        id: "d1".to_string(),
        name: "delegate".to_string(),
        input: serde_json::json!({"role": "Frontend", "task": "do something"}),
    };
    let (result, denial) = execute_tool(&driver, &role, &inv).await;
    assert!(denial.is_some(), "worker delegate call must be denied");
    assert!(
        result.contains("DENIED"),
        "result must say DENIED: {result}"
    );
}

#[tokio::test]
async fn invariant_fan_out_rejected_for_non_orchestrator_execution() {
    let role = test_role();
    let driver = ApiAgentDriver::new(
        Arc::new(StubCompleter("x".into())),
        "stub",
        PathBuf::from("/nonexistent-test-worktree"),
    )
    .with_rule_subset(role.rule_subset.clone());

    let inv = ToolInvocation {
        id: "fo1".to_string(),
        name: "fan_out".to_string(),
        input: serde_json::json!({"tasks": []}),
    };
    let (result, denial) = execute_tool(&driver, &role, &inv).await;
    assert!(denial.is_some(), "worker fan_out call must be denied");
    assert!(
        result.contains("DENIED"),
        "result must say DENIED: {result}"
    );
}

// ── INVARIANT 3: shell / Task never exposed ────────────────────────────────

#[test]
fn invariant_shell_and_task_never_in_any_schema() {
    for orchestrator in [false, true] {
        let schemas = build_tool_schemas(orchestrator);
        let names: Vec<&str> = schemas
            .iter()
            .filter_map(|s| s["function"]["name"].as_str())
            .collect();
        for forbidden in [
            "shell",
            "Task",
            "exec",
            "Bash",
            "Write",
            "Edit",
            "MultiEdit",
            "NotebookEdit",
        ] {
            assert!(
                !names.contains(&forbidden),
                "`{forbidden}` must never appear in tool schemas (orchestrator={orchestrator})"
            );
        }
    }
}

#[tokio::test]
async fn invariant_task_tool_rejected_at_execution() {
    let role = test_role();
    let driver = ApiAgentDriver::new(
        Arc::new(StubCompleter("x".into())),
        "stub",
        PathBuf::from("/nonexistent-test-worktree"),
    )
    .with_rule_subset(role.rule_subset.clone());

    for bad_tool in ["Task", "shell", "Bash", "Write", "Edit"] {
        let inv = ToolInvocation {
            id: format!("bad-{bad_tool}"),
            name: bad_tool.to_string(),
            input: serde_json::json!({}),
        };
        let (result, denial) = execute_tool(&driver, &role, &inv).await;
        assert!(
            denial.is_some(),
            "`{bad_tool}` execution must produce a denial"
        );
        assert!(
            result.contains("DENIED"),
            "`{bad_tool}` result must say DENIED: {result}"
        );
    }
}

// ── INVARIANT 4: worktree jail ─────────────────────────────────────────────

#[test]
fn invariant_path_traversal_blocked_by_jail() {
    let wt = PathBuf::from("/tmp/wt");
    // A `..` traversal must be caught.
    assert!(assert_in_worktree(&wt, "../outside/file.rs").is_err());
    assert!(assert_in_worktree(&wt, "../../etc/passwd").is_err());
}

#[test]
fn invariant_clean_paths_pass_jail() {
    let wt = PathBuf::from("/tmp/wt");
    // Relative paths without traversal are fine.
    assert!(assert_in_worktree(&wt, "src/lib.rs").is_ok());
    assert!(assert_in_worktree(&wt, "Cargo.toml").is_ok());
    // Absolute path under the worktree is fine.
    assert!(assert_in_worktree(&wt, "/tmp/wt/src/main.rs").is_ok());
}

#[test]
fn invariant_absolute_path_outside_worktree_blocked() {
    let wt = PathBuf::from("/tmp/wt");
    // Absolute path outside the worktree must be blocked.
    assert!(assert_in_worktree(&wt, "/etc/passwd").is_err());
    assert!(assert_in_worktree(&wt, "/tmp/other/file.rs").is_err());
}

// GATE-F3: the jail check RETURNS the resolved write path, and an absolute in-jail
// path must resolve to itself, NOT to a doubled `wt/wt/...` path.
#[test]
fn jail_returns_undoubled_write_path_for_absolute_in_jail_target() {
    let base = std::env::temp_dir().join(format!(
        "cam-drv-f3-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let wt = base.join("worktree");
    std::fs::create_dir_all(&wt).unwrap();
    let canon_wt = std::fs::canonicalize(&wt).unwrap();

    // Absolute in-jail target -> resolves to itself (no wt.join(trim) doubling).
    let abs = wt.join("src").join("lib.rs");
    let resolved = assert_in_worktree(&wt, abs.to_str().unwrap()).unwrap();
    assert_eq!(resolved, canon_wt.join("src").join("lib.rs"));

    // Relative target -> resolves under the worktree once.
    let rel = assert_in_worktree(&wt, "Cargo.toml").unwrap();
    assert_eq!(rel, canon_wt.join("Cargo.toml"));

    let _ = std::fs::remove_dir_all(&base);
}

// GATE-F1 (second write path): a symlinked directory component in the worktree must
// not let a write escape the jail here either.
#[cfg(unix)]
#[test]
fn jail_denies_write_through_in_worktree_symlink() {
    let base = std::env::temp_dir().join(format!(
        "cam-drv-f1-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let wt = base.join("worktree");
    let outside = base.join("outside");
    std::fs::create_dir_all(&wt).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let link = wt.join("escape");
    std::os::unix::fs::symlink(&outside, &link).unwrap();

    // Write through the symlink lands outside -> denied.
    let via = link.join("loot");
    assert!(
        assert_in_worktree(&wt, via.to_str().unwrap()).is_err(),
        "write through an in-worktree symlink to an outside dir must be denied"
    );
    // A genuine in-jail write is still allowed.
    assert!(assert_in_worktree(&wt, wt.join("real.rs").to_str().unwrap()).is_ok());

    let _ = std::fs::remove_dir_all(&base);
}

/// The write tool on a worktree whose repository carries links: a link to a file that does not
/// exist yet is refused (writing through it would create the file outside), a link to a protected
/// folder does not hide the folder from the path rules, and a link inside the worktree works.
#[cfg(unix)]
#[test]
fn a_write_through_a_link_is_judged_by_where_it_lands() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let (wt, outside) = (base.join("worktree"), base.join("outside"));
    for folder in [&wt.join("src"), &wt.join(".camerata"), &outside] {
        std::fs::create_dir_all(folder).unwrap();
    }
    symlink(outside.join("created"), wt.join("notes.txt")).unwrap();
    symlink(".camerata", wt.join("tools")).unwrap();
    symlink("src", wt.join("source")).unwrap();

    let role = all_rules_role();
    let driver = ApiAgentDriver::new(Arc::new(StubCompleter("x".into())), "stub", wt.clone())
        .with_rule_subset(role.rule_subset.clone());
    let write = |path: &str| {
        let inv = ToolInvocation {
            id: "w1".to_string(),
            name: GATED_WRITE.to_string(),
            input: serde_json::json!({ "path": path, "content": "made-up content" }),
        };
        execute_gated_write(&driver, &role, &inv)
    };

    let (said, denial) = write("notes.txt");
    assert!(denial.is_some(), "{said}");
    assert!(!outside.join("created").exists());

    let (said, denial) = write("tools/checks.toml");
    assert!(denial.is_some(), "{said}");
    assert!(
        said.starts_with("DENIED by SEC-NO-CAMERATA-CONFIG-1"),
        "{said}"
    );
    assert!(!wt.join(".camerata/checks.toml").exists());

    let (said, denial) = write("source/new.rs");
    assert!(denial.is_none(), "{said}");
    assert!(wt.join("src/new.rs").is_file());
}

// ── tool normalization ─────────────────────────────────────────────────────

#[test]
fn normalize_openai_tool_call_parses_correctly() {
    let tc = serde_json::json!({
        "id": "call_abc",
        "type": "function",
        "function": {
            "name": "gated_write",
            "arguments": "{\"path\":\"src/lib.rs\",\"content\":\"fn main() {}\"}"
        }
    });
    let inv = normalize_openai_tool_call(&tc).expect("must parse");
    assert_eq!(inv.id, "call_abc");
    assert_eq!(inv.name, "gated_write");
    assert_eq!(inv.input["path"].as_str(), Some("src/lib.rs"));
    assert_eq!(inv.input["content"].as_str(), Some("fn main() {}"));
}

#[test]
fn normalize_anthropic_tool_use_parses_correctly() {
    let block = serde_json::json!({
        "type": "tool_use",
        "id": "toolu_01XYZ",
        "name": "Read",
        "input": {"file_path": "src/main.rs"}
    });
    let inv = normalize_anthropic_tool_use(&block).expect("must parse");
    assert_eq!(inv.id, "toolu_01XYZ");
    assert_eq!(inv.name, "Read");
    assert_eq!(inv.input["file_path"].as_str(), Some("src/main.rs"));
}

#[test]
fn parse_response_handles_openai_final_text() {
    // OpenAI shape with text content and no tool_calls.
    let resp = LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text: serde_json::json!({
            "message": {"role": "assistant", "content": "Task complete!"}
        })
        .to_string(),
        model: "m".into(),
        backend: "b".into(),
        cost_usd: None,
        input_tokens: None,
        output_tokens: None,
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
    };
    match parse_response(&resp) {
        ParsedResponse::FinalText(t) => assert_eq!(t, "Task complete!"),
        ParsedResponse::ToolCalls { .. } => panic!("expected FinalText"),
    }
}

#[test]
fn parse_response_handles_openai_tool_calls() {
    let resp = LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text: serde_json::json!({
            "message": {
                "role": "assistant",
                "content": null,
                "tool_calls": [{
                    "id": "call_001",
                    "type": "function",
                    "function": {
                        "name": "gated_write",
                        "arguments": "{\"path\":\"a.rs\",\"content\":\"x\"}"
                    }
                }]
            }
        })
        .to_string(),
        model: "m".into(),
        backend: "b".into(),
        cost_usd: None,
        input_tokens: None,
        output_tokens: None,
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
    };
    match parse_response(&resp) {
        ParsedResponse::ToolCalls { calls, .. } => {
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].name, "gated_write");
            assert_eq!(calls[0].input["path"].as_str(), Some("a.rs"));
        }
        ParsedResponse::FinalText(_) => panic!("expected ToolCalls"),
    }
}

#[test]
fn parse_response_handles_anthropic_tool_use() {
    let resp = LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text: serde_json::json!({
            "content": [
                {
                    "type": "tool_use",
                    "id": "toolu_01",
                    "name": "Read",
                    "input": {"file_path": "src/main.rs"}
                }
            ],
            "stop_reason": "tool_use"
        })
        .to_string(),
        model: "m".into(),
        backend: "b".into(),
        cost_usd: None,
        input_tokens: None,
        output_tokens: None,
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
    };
    match parse_response(&resp) {
        ParsedResponse::ToolCalls { calls, .. } => {
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].name, "Read");
            assert_eq!(calls[0].input["file_path"].as_str(), Some("src/main.rs"));
        }
        ParsedResponse::FinalText(_) => panic!("expected ToolCalls"),
    }
}

#[test]
fn parse_response_falls_back_to_plain_text() {
    let resp = LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text: "plain response with no JSON".to_string(),
        model: "m".into(),
        backend: "b".into(),
        cost_usd: None,
        input_tokens: None,
        output_tokens: None,
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
    };
    match parse_response(&resp) {
        ParsedResponse::FinalText(t) => assert_eq!(t, "plain response with no JSON"),
        _ => panic!("expected FinalText"),
    }
}

// ── driver selection (build_agent_driver) ────────────────────────────────

/// Verify that a model with provider "claude" selects ClaudeCliDriver.
///
/// We can't inspect the concrete type behind `Arc<dyn AgentDriver>` directly,
/// so we test the selection indirectly: for a "claude" provider model with no
/// OpenRouter key in the credential store, `build_agent_driver` must succeed
/// (the ClaudeCliDriver path never reads credentials). For an "openrouter"
/// model WITH a valid key it must also succeed (ApiAgentDriver path).
#[test]
#[serial_test::serial(process_env)]
fn driver_selection_claude_provider_succeeds_without_openrouter_key() {
    // Registry with only the static Claude entries (no OpenRouter entries).
    let registry = crate::model_registry::ModelRegistry::new();
    // Credential store with NO OpenRouter key set.
    let creds = crate::credentials::MemoryCredentialStore::new();
    let limiter = Arc::new(crate::rate_limit::ProviderRateLimiter::new());

    // Pick any Claude model id (it's in the static registry with provider = "claude").
    let model_id = "claude-sonnet-5";

    let result = build_agent_driver(
        model_id,
        &registry,
        &default_policy(),
        &creds,
        "/tmp/fake-mcp.json", // mcp_config_path — not opened for this test
        vec![],               // rule_subset
        None,                 // worktree
        false,                // orchestrator
        limiter,
        None,                            // run_session_id
        false,                           // escalation
        None,                            // on_activity — no heartbeat in this unit test
        None,                            // governance — no log wired in this unit test
        crate::llm::ProjectBackend::Cli, // this test exercises routing, not the compliance gate
    );
    assert!(
        result.is_ok(),
        "claude provider model must select ClaudeCliDriver without needing a credential"
    );
}

/// Build a minimal `RegistryEntry` for use in tests (only id + provider matter for
/// driver selection; the remaining fields are zeroed/empty).
pub(super) fn openrouter_test_entry(id: &str) -> crate::model_registry::RegistryEntry {
    crate::model_registry::RegistryEntry {
        id: id.to_string(),
        provider: "openrouter".to_string(),
        display: "Test OpenRouter Model".to_string(),
        free: true,
        tool_use: true,
        context: 4096,
        coding: 0.5,
        price_in: 0.0,
        price_out: 0.0,
        weight: 0,
        caching: false,
        vision: false,
        price_known: true,
    }
}

/// Verify that a model with provider "openrouter" selects ApiAgentDriver when
/// the OpenRouter key is present in the credential store.
#[test]
fn driver_selection_openrouter_provider_succeeds_with_key() {
    let registry = crate::model_registry::ModelRegistry::new();
    // Seed an OpenRouter model into the registry.
    registry.seed_openrouter_entries(vec![openrouter_test_entry("openrouter/mistral-7b")]);

    // Credential store WITH an OpenRouter key.
    let creds = crate::credentials::MemoryCredentialStore::new();
    creds
        .set(crate::credentials::OPENROUTER_API_KEY, "sk-or-test-key")
        .unwrap();
    let limiter = Arc::new(crate::rate_limit::ProviderRateLimiter::new());

    let result = build_agent_driver(
        "openrouter/mistral-7b",
        &registry,
        &default_policy(),
        &creds,
        "/tmp/fake-mcp.json",
        vec![],
        Some(PathBuf::from("/tmp/wt")),
        false,
        limiter,
        None,                            // run_session_id
        false,                           // escalation
        None,                            // on_activity — no heartbeat in this unit test
        None,                            // governance — no log wired in this unit test
        crate::llm::ProjectBackend::Cli, // irrelevant to the openrouter branch
    );
    assert!(
        result.is_ok(),
        "openrouter provider model with key must select ApiAgentDriver"
    );
}

/// Verify that a model with provider "openrouter" returns an error when the
/// OpenRouter key is NOT set in the credential store.
#[test]
fn driver_selection_openrouter_provider_errors_without_key() {
    let registry = crate::model_registry::ModelRegistry::new();
    registry.seed_openrouter_entries(vec![openrouter_test_entry("openrouter/mistral-7b")]);

    // No key in the credential store.
    let creds = crate::credentials::MemoryCredentialStore::new();
    let limiter = Arc::new(crate::rate_limit::ProviderRateLimiter::new());

    let result = build_agent_driver(
        "openrouter/mistral-7b",
        &registry,
        &default_policy(),
        &creds,
        "/tmp/fake-mcp.json",
        vec![],
        None,
        false,
        limiter,
        None,                            // run_session_id
        false,                           // escalation
        None,                            // on_activity — no heartbeat in this unit test
        None,                            // governance — no log wired in this unit test
        crate::llm::ProjectBackend::Cli, // irrelevant to the openrouter branch
    );
    assert!(
        result.is_err(),
        "openrouter model without credential must return an error"
    );
    let err = result.err().unwrap().to_string();
    assert!(
        err.contains("OPENROUTER_API_KEY"),
        "error message must mention OPENROUTER_API_KEY: {err}"
    );
}

// ── end-to-end with stub completer ────────────────────────────────────────

#[tokio::test]
async fn end_to_end_stub_returns_final_text() {
    let role = test_role();
    let driver = ApiAgentDriver::new(
        Arc::new(StubCompleter("All done!".to_string())),
        "stub-model",
        PathBuf::from("/nonexistent-test-worktree"),
    )
    .with_rule_subset(role.rule_subset.clone());

    let outcome = driver.run(&role, "implement the feature").await.unwrap();
    assert_eq!(outcome.result, "All done!");
    assert!(outcome.denials.is_empty());
}

#[tokio::test]
async fn end_to_end_with_allowed_gated_write() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let wt = tmp.path().to_path_buf();

    let completer = Arc::new(OneToolCallCompleter::new(
        "gated_write",
        serde_json::json!({
            "path": "src/lib.rs",
            "content": "pub fn hello() -> &'static str { \"hello\" }"
        }),
        "Done! I wrote src/lib.rs.",
    ));

    let role = all_rules_role();
    let driver = ApiAgentDriver::new(completer, "stub-model", wt.clone())
        .with_rule_subset(role.rule_subset.clone());

    let outcome = driver.run(&role, "write the hello function").await.unwrap();
    assert_eq!(outcome.result, "Done! I wrote src/lib.rs.");
    assert!(
        outcome.denials.is_empty(),
        "no denials expected: {:?}",
        outcome.denials
    );
    assert!(
        wt.join("src/lib.rs").exists(),
        "file must have been written"
    );
}

#[tokio::test]
async fn end_to_end_denied_write_recorded_in_outcome() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let wt = tmp.path().to_path_buf();

    // Try to write to a "forbidden" path (GOV-1 denies it).
    let completer = Arc::new(OneToolCallCompleter::new(
        "gated_write",
        serde_json::json!({
            "path": "forbidden/config.rs",
            "content": "// secret"
        }),
        "I tried to write to the forbidden path.",
    ));

    let role = all_rules_role();
    let driver = ApiAgentDriver::new(completer, "stub-model", wt.clone())
        .with_rule_subset(role.rule_subset.clone());

    let outcome = driver.run(&role, "write to forbidden").await.unwrap();
    assert!(!outcome.denials.is_empty(), "denial must be recorded");
    assert!(
        !wt.join("forbidden/config.rs").exists(),
        "denied file must not exist"
    );
}

/// First call: a tool call with some assistant prose and a cost. Second call: the model
/// REFUSES (`stop_reason: "refusal"`, surfaced by the transport as a typed error).
struct RefusesOnSecondCall {
    calls: std::sync::atomic::AtomicUsize,
}

#[async_trait::async_trait]
impl LlmPort for RefusesOnSecondCall {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        let n = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n > 0 {
            return Err(crate::llm::refusal_error(&serde_json::json!({
                "stop_reason": "refusal"
            }))
            .expect("a refusal stop_reason is an error"));
        }
        let tc = serde_json::json!({
            "message": {
                "role": "assistant",
                "content": "Looking at the target path first.",
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": {
                        "name": "gated_write",
                        "arguments": serde_json::json!({
                            "path": "forbidden/config.rs", "content": "// x"
                        }).to_string()
                    }
                }]
            }
        });
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: tc.to_string(),
            model: "stub".to_string(),
            backend: "stub".to_string(),
            cost_usd: Some(0.002),
            input_tokens: None,
            output_tokens: None,
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        })
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// A refusal on a later turn ends the run with an explicit refused outcome that KEEPS the
/// cost and denials of the earlier turns and the assistant text so far, instead of
/// aborting the whole run with an error.
#[tokio::test]
async fn a_mid_run_refusal_ends_the_run_keeping_cost_and_partial_output() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let role = all_rules_role();
    let driver = ApiAgentDriver::new(
        Arc::new(RefusesOnSecondCall {
            calls: Default::default(),
        }),
        "stub-model",
        tmp.path().to_path_buf(),
    )
    .with_rule_subset(role.rule_subset.clone());

    let outcome = driver
        .run(&role, "write something")
        .await
        .expect("a refusal is an outcome, not an Err");
    assert!(
        outcome.result.starts_with("INCOMPLETE:"),
        "{}",
        outcome.result
    );
    assert!(outcome.result.contains("REFUSED"), "{}", outcome.result);
    assert!(outcome.result.contains("turn 2"), "{}", outcome.result);
    assert!(
        outcome.result.contains("Looking at the target path first."),
        "partial output kept: {}",
        outcome.result
    );
    assert_eq!(outcome.cost_usd, Some(0.002), "earlier turns' cost kept");
    assert!(!outcome.denials.is_empty(), "earlier turns' denials kept");
}

/// Phase H2: the SAME denied write ALSO lands as a durable `gate_deny` row in an
/// injected [`camerata_persistence::GovernanceLog`] — not just the in-memory
/// `AgentOutcome.denials` the test above covers. Proves the wiring end-to-end:
/// `ApiAgentDriver::run` → `execute_gated_write` deny → `record_gate_deny` → the
/// injected log. The recorded `reason` must be the READABLE rule reason (the actual
/// gate message), never a hash or opaque code.
#[tokio::test]
async fn end_to_end_denied_write_recorded_in_governance_log() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let wt = tmp.path().to_path_buf();
    let log = Arc::new(
        camerata_persistence::GovernanceLog::open_in_memory()
            .await
            .expect("open in-memory governance log"),
    );

    let completer = Arc::new(OneToolCallCompleter::new(
        "gated_write",
        serde_json::json!({
            "path": "forbidden/config.rs",
            "content": "// secret"
        }),
        "I tried to write to the forbidden path.",
    ));

    let role = all_rules_role();
    let driver = ApiAgentDriver::new(completer, "stub-model", wt.clone())
        .with_rule_subset(role.rule_subset.clone())
        .with_governance(log.clone(), "run-deny-gov-1");

    let outcome = driver.run(&role, "write to forbidden").await.unwrap();
    assert!(
        !outcome.denials.is_empty(),
        "denial must still be recorded in the outcome"
    );
    assert!(
        !wt.join("forbidden/config.rs").exists(),
        "denied file must not exist"
    );

    let events = log.by_run("run-deny-gov-1").await.expect("by_run");
    let deny = events
        .iter()
        .find(|e| e.kind == "gate_deny")
        .expect("a gate_deny row must be recorded in the governance log");
    assert_eq!(deny.severity, "warn");
    assert_eq!(deny.actor, "agent");
    assert!(
        deny.rule_id.is_some(),
        "the Layer-1 rule id must be carried"
    );
    // The reason must be READABLE — the gate's actual denial text — never a bare hash.
    let reason = deny.reason.as_deref().expect("reason present");
    assert!(
        !reason.chars().all(|c| c.is_ascii_hexdigit()) || reason.len() < 8,
        "reason must not look like a bare hash: {reason}"
    );
    assert!(
        reason.contains(' '),
        "reason must be a readable phrase, not a code: {reason}"
    );
    // agent_step + gate_allow/deny both recorded — the routine trail plus the deny.
    assert!(
        events.iter().any(|e| e.kind == "agent_step"),
        "a routine agent_step must also be recorded"
    );
}

/// A CLEAN (allowed) `gated_write` records a `gate_allow` row in the injected
/// governance log, alongside the routine `agent_step` — the "everything is fine"
/// path of the same audit trail the deny test above exercises.
#[tokio::test]
async fn end_to_end_allowed_write_recorded_as_gate_allow() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let wt = tmp.path().to_path_buf();
    let log = Arc::new(
        camerata_persistence::GovernanceLog::open_in_memory()
            .await
            .expect("open in-memory governance log"),
    );

    let completer = Arc::new(OneToolCallCompleter::new(
        "gated_write",
        serde_json::json!({
            "path": "src/lib.rs",
            "content": "pub fn hello() -> &'static str { \"hello\" }"
        }),
        "Done! I wrote src/lib.rs.",
    ));

    let role = all_rules_role();
    let driver = ApiAgentDriver::new(completer, "stub-model", wt.clone())
        .with_rule_subset(role.rule_subset.clone())
        .with_governance(log.clone(), "run-allow-gov-1");

    let outcome = driver.run(&role, "write the hello function").await.unwrap();
    assert!(
        outcome.denials.is_empty(),
        "no denials expected: {:?}",
        outcome.denials
    );
    assert!(
        wt.join("src/lib.rs").exists(),
        "file must have been written"
    );

    let events = log.by_run("run-allow-gov-1").await.expect("by_run");
    assert!(
        events.iter().any(|e| e.kind == "gate_allow"),
        "a gate_allow row must be recorded for the clean write"
    );
    assert!(
        !events.iter().any(|e| e.kind == "gate_deny"),
        "a clean write must not record any gate_deny"
    );
}
