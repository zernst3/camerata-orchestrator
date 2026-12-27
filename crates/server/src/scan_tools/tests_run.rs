use super::tests_routing::{lookup_over, rule_with, selected, HOOKS_LINT_RULE, HOOKS_OWNERS};
use super::*;
use camerata_rules::EnforcementKind;

/// D1 (docs/design/2026-10-24_delete-and-refetch-client-source.md, section 11): ruff keeps a
/// `.ruff_cache/` in the directory it runs in, which here is the CLIENT's checkout, so a
/// scan left an unexplained vendor-named folder in their tree (the same class of defect as
/// the old in-repo scan cache). `--no-cache` stops ruff writing it.
#[test]
fn ruff_args_pass_no_cache() {
    let args = ruff_args("E501,F401");
    assert!(args.iter().any(|a| a == "--no-cache"), "{args:?}");
    // `--isolated`: ruff reads no configuration file from the client's repository
    // (`pyproject.toml`, `ruff.toml`), so the repository cannot change what the preview
    // checks, where it writes or which files it skips.
    assert!(args.iter().any(|a| a == "--isolated"), "{args:?}");
    // The rest of the command is unchanged.
    assert_eq!(args[0], "check");
    assert!(args.windows(2).any(|w| w == ["--select", "E501,F401"]));
    assert!(args.windows(2).any(|w| w == ["--output-format", "json"]));
    assert_eq!(args.last().map(String::as_str), Some("."));
}

/// D2: semgrep's default sends anonymous usage metrics (rule ids, hashes, no code) to its
/// vendor from a client engagement. `--metrics=off` is passed on every run.
#[test]
fn semgrep_args_disable_metrics() {
    let args = semgrep_args("/rules");
    assert!(args.iter().any(|a| a == "--metrics=off"), "{args:?}");
    assert!(args.windows(2).any(|w| w == ["--config", "/rules"]));
    assert!(args.iter().any(|a| a == "--sarif"));
    assert_eq!(args.last().map(String::as_str), Some("."));
}

/// Semgrep's own limits leave checks out without a row: 5 seconds for a check on a file, and every
/// other check for a file on which three ran out of time.
#[test]
fn semgrep_args_give_every_check_its_time() {
    let args = semgrep_args("/rules");
    assert!(
        args.windows(2).any(|w| w == ["--timeout", "30"]),
        "{args:?}"
    );
    assert!(
        args.windows(2).any(|w| w == ["--timeout-threshold", "0"]),
        "{args:?}"
    );
}

/// The behavioural proof for D1, when ruff is installed: a real run leaves no cache folder
/// in the scanned directory. VACUOUS where `ruff` is not on PATH: it returns early and passes
/// without checking anything, so only `ruff_args_pass_no_cache` pins the flags there.
#[tokio::test]
async fn ruff_run_leaves_no_cache_directory_in_the_scanned_repo() {
    let Ok(probe) = tokio::process::Command::new("ruff")
        .arg("--version")
        .output()
        .await
    else {
        return; // ruff is not installed here; the argument test above still pins the flag.
    };
    if !probe.status.success() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.py"), "import os\n").unwrap();
    let args = ruff_args("F401");
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (_out, _ok, _err) = run_capture_stdout(dir.path(), "ruff", &refs, None)
        .await
        .unwrap();
    assert!(
        !dir.path().join(".ruff_cache").exists(),
        "ruff wrote a cache into the client's tree"
    );
}

/// `run_scan_tools`'s third return value reports a tool as "attempted" even when it then
/// FAILS — `CAMERATA_DISABLE_SEMGREP` forces a deterministic, network-free failure (see
/// `DISABLE_SEMGREP_ENV_VAR`'s doc comment) so this doesn't depend on whether semgrep
/// happens to be installed on the machine running the test.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn run_scan_tools_reports_semgrep_as_attempted_even_when_it_fails() {
    let _env = camerata_test_env::EnvGuard::set(DISABLE_SEMGREP_ENV_VAR, "1");
    let rules = vec![rule_with(
        "SEC-NO-RAW-SQL-CONCAT-1",
        EnforcementKind::Mechanical,
        false,
        &[],
    )];
    let lookup = lookup_over(&rules);
    let dir = tempfile::tempdir().expect("tempdir");
    let tools = crate::pinned_tools::fixtures::FakeTools::new();
    let (findings, notes, attempted) = run_scan_tools(
        "me/api",
        dir.path(),
        &[selected("SEC-NO-RAW-SQL-CONCAT-1")],
        &lookup,
        None,
        None,
        crate::client_lock::ClientTooling::INTERNAL,
        false,
        &tools.env,
    )
    .await
    .expect("no provisioning stop");

    assert!(
        findings.is_empty(),
        "a disabled tool must yield no finding rows"
    );
    assert!(
        attempted.contains("semgrep"),
        "semgrep was routed via group_by_tool, so it must count as attempted even though \
             it was then disabled: {attempted:?}"
    );
    assert!(
        notes
            .iter()
            .any(|n| n.tool == "semgrep" && n.message.contains(DISABLE_SEMGREP_ENV_VAR)),
        "a disabled tool must yield a real semgrep coverage note (never a silent clean): \
             {notes:?}"
    );
}

// ── H2: the client-tooling lock ──────────────────────────────────────────

/// A crate whose `build.rs` writes `marker` when it is compiled: the observable proof of
/// whether `cargo clippy` executed the repository's own code.
fn crate_that_marks_when_built(dir: &Path, marker: &Path) {
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"marker\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("build.rs"),
        format!(
            // No `unwrap`: this build script is linted too, and under `RUSTFLAGS=-D warnings`
            // an `unwrap_used` warning would stop it compiling and so stop it running.
            "fn main() {{ let _ = std::fs::write({:?}, \"built\"); }}\n",
            marker.display().to_string()
        ),
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub fn f() -> u8 { 1 }\n").unwrap();
}

/// A client engagement without an opt-in never builds the client's crate: no build script
/// runs, and the skip is disclosed as a clippy coverage note naming why.
#[tokio::test]
async fn a_client_engagement_skips_clippy_without_running_the_build_script() {
    let rules = vec![rule_with(
        "RUST-NO-UNWRAP-1",
        EnforcementKind::Mechanical,
        false,
        &["clippy: unwrap_used"],
    )];
    let lookup = lookup_over(&rules);
    let repo = tempfile::tempdir().unwrap();
    let marks = tempfile::tempdir().unwrap();
    let marker = marks.path().join("built");
    crate_that_marks_when_built(repo.path(), &marker);

    let tools = crate::pinned_tools::fixtures::FakeTools::new();
    let (findings, notes, attempted) = run_scan_tools(
        "me/api",
        repo.path(),
        &[selected("RUST-NO-UNWRAP-1")],
        &lookup,
        None,
        None,
        crate::client_lock::ClientTooling::new(true, false),
        false,
        &tools.env,
    )
    .await
    .expect("no provisioning stop");

    assert!(!marker.exists(), "the client's build script must not run");
    assert!(!repo.path().join("target").exists(), "nothing was compiled");
    assert!(findings.is_empty());
    assert!(attempted.contains("clippy"), "{attempted:?}");
    let note = notes
        .iter()
        .find(|n| n.tool == "clippy")
        .expect("the skip is disclosed");
    assert!(note.message.contains("was not run"), "{}", note.message);
    // Every note names the repo it is about.
    assert!(
        notes.iter().all(|n| n.repo.as_deref() == Some("me/api")),
        "{notes:?}"
    );
    assert!(note.message.contains("build scripts"), "{}", note.message);
    assert!(
        !note.message.contains('\u{2014}'),
        "no em dash: {}",
        note.message
    );
}

/// With the operator's opt-in, clippy runs (the build script executes) and the report is
/// told that the repository's own code was executed. VACUOUS where `cargo clippy` is not
/// installed: it prints SKIPPED and passes without checking anything.
#[tokio::test]
async fn an_opted_in_client_engagement_runs_clippy_and_says_so() {
    let cargo_clippy = std::process::Command::new("cargo")
        .args(["clippy", "--version"])
        .output()
        .is_ok_and(|o| o.status.success());
    if !cargo_clippy {
        eprintln!("SKIPPED: cargo clippy is not installed");
        return;
    }
    let rules = vec![rule_with(
        "RUST-NO-UNWRAP-1",
        EnforcementKind::Mechanical,
        false,
        &["clippy: unwrap_used"],
    )];
    let lookup = lookup_over(&rules);
    let repo = tempfile::tempdir().unwrap();
    let marks = tempfile::tempdir().unwrap();
    let marker = marks.path().join("built");
    crate_that_marks_when_built(repo.path(), &marker);

    let tools = crate::pinned_tools::fixtures::FakeTools::new();
    let (_findings, notes, _attempted) = run_scan_tools(
        "me/api",
        repo.path(),
        &[selected("RUST-NO-UNWRAP-1")],
        &lookup,
        None,
        None,
        crate::client_lock::ClientTooling::new(true, true),
        false,
        &tools.env,
    )
    .await
    .expect("no provisioning stop");

    assert!(marker.exists(), "opted in: clippy built the crate");
    assert!(
        notes
            .iter()
            .any(|n| n.tool == CLIENT_TOOLING_NOTE_TOOL && n.message.contains("opt-in")),
        "{notes:?}"
    );
    assert!(
        !notes.iter().any(|n| n.tool == "clippy"),
        "an opted-in run is not a clippy failure: {notes:?}"
    );
}

// ── graceful no-tool path emits a NOTE, never a clean ─────────────────────

#[tokio::test]
async fn missing_tool_emits_note_not_clean() {
    let rules = vec![rule_with(
        "PY-A",
        EnforcementKind::Mechanical,
        false,
        &["Ruff: S608"],
    )];
    let lookup = lookup_over(&rules);
    // A non-existent dir + (almost certainly) absent `ruff` on the test host:
    // the pass must emit a coverage NOTE, NOT an empty (clean) result and NOT a finding.
    let dir = std::path::Path::new("/nonexistent-camerata-scan-preview-dir");
    let tools = crate::pinned_tools::fixtures::FakeTools::new();
    let (findings, notes, attempted) = run_scan_tools(
        "me/api",
        dir,
        &[selected("PY-A")],
        &lookup,
        None,
        None,
        crate::client_lock::ClientTooling::INTERNAL,
        false,
        &tools.env,
    )
    .await
    .expect("no provisioning stop");
    assert!(
        findings.is_empty(),
        "missing tool must yield no finding rows"
    );
    assert!(!notes.is_empty(), "missing tool must yield a coverage note");
    assert!(notes
        .iter()
        .any(|n| n.message.contains("Could not preview") || !n.tool.is_empty()));
    assert!(
        attempted.contains("ruff"),
        "ruff was routed via group_by_tool, so it must count as attempted even though it \
             then failed: {attempted:?}"
    );
}

#[test]
fn a_tool_that_could_not_start_was_not_run_but_a_crash_was_a_failure() {
    // Not run: withheld, not provisionable, no rule, or not on the machine.
    assert!(!tool_invoked_and_failed(&tool_not_run("semgrep disabled")));
    assert!(!tool_invoked_and_failed(&anyhow::Error::new(
        std::io::Error::from(std::io::ErrorKind::NotFound)
    )));
    // Invoked and failed: unreadable output, no output, or any other process error.
    assert!(tool_invoked_and_failed(&tool_output_error(
        ScanTool::Semgrep,
        "",
        "boom",
        None
    )));
    assert!(tool_invoked_and_failed(&anyhow::Error::new(
        std::io::Error::from(std::io::ErrorKind::PermissionDenied)
    )));
}

#[tokio::test]
async fn a_tool_that_is_not_on_the_machine_leaves_a_note_that_is_not_a_failure() {
    let rules = vec![rule_with(
        "PY-A",
        EnforcementKind::Mechanical,
        false,
        &["Ruff: S608"],
    )];
    let lookup = lookup_over(&rules);
    let dir = std::path::Path::new("/nonexistent-camerata-scan-preview-dir");
    let tools = crate::pinned_tools::fixtures::FakeTools::new();
    let (_, notes, _) = run_scan_tools(
        "me/api",
        dir,
        &[selected("PY-A")],
        &lookup,
        None,
        None,
        crate::client_lock::ClientTooling::INTERNAL,
        false,
        &tools.env,
    )
    .await
    .expect("no provisioning stop");
    assert!(!notes.is_empty());
    assert!(notes.iter().all(|n| !n.tool_failed), "{notes:?}");
}

#[tokio::test]
async fn missing_tool_emits_coverage_note_not_finding() {
    let rules = vec![rule_with(
        "PY-A",
        EnforcementKind::Mechanical,
        false,
        &["Ruff: S608"],
    )];
    let lookup = lookup_over(&rules);
    let dir = std::path::Path::new("/nonexistent-camerata-scan-preview-dir");
    let tools = crate::pinned_tools::fixtures::FakeTools::new();
    let (findings, notes, attempted) = run_scan_tools(
        "me/api",
        dir,
        &[selected("PY-A")],
        &lookup,
        None,
        None,
        crate::client_lock::ClientTooling::INTERNAL,
        false,
        &tools.env,
    )
    .await
    .expect("no provisioning stop");
    assert!(
        findings.is_empty(),
        "a missing tool must yield NO finding row"
    );
    assert!(
        !notes.is_empty(),
        "a missing tool must yield a coverage note"
    );
    assert!(attempted.contains("ruff"), "{attempted:?}");
    assert!(notes
        .iter()
        .any(|n| n.message.contains("Could not preview") || !n.tool.is_empty()));
}

// ── streaming path liveness tests ────────────────────────────────────────

/// `run_capture_stdout` with `on_progress = Some` fires the heartbeat for each
/// line of output from the child process. This is the output-line signal half
/// of the rivet fix: even before clippy emits any JSON result it produces
/// compiler progress lines that keep the job alive.
#[tokio::test]
async fn run_capture_stdout_streaming_fires_heartbeat_per_line() {
    use camerata_agent::HeartbeatFn;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    let count = Arc::new(AtomicU64::new(0));
    let count_cb = count.clone();
    let cb: HeartbeatFn = Arc::new(move || {
        count_cb.fetch_add(1, Ordering::Relaxed);
    });

    // `echo` outputs exactly 3 lines; printf packs them separated by newlines.
    // We use `sh -c 'printf ...'` for portability across test environments.
    let dir = std::env::temp_dir();
    let (stdout, ok, _stderr) = run_capture_stdout(
        &dir,
        "sh",
        &["-c", "printf 'line1\\nline2\\nline3\\n'"],
        Some(&cb),
    )
    .await
    .expect("sh should be on PATH");

    assert!(ok, "sh exit should be 0");
    assert_eq!(stdout.lines().count(), 3, "stdout should contain 3 lines");
    assert_eq!(
        count.load(Ordering::Relaxed),
        3,
        "heartbeat should fire once per output line"
    );
}

/// `run_capture_stdout` with `on_progress = None` does NOT require a streaming
/// path and still returns correct output (the buffered fast path is unchanged).
#[tokio::test]
async fn run_capture_stdout_no_progress_still_works() {
    let dir = std::env::temp_dir();
    let (stdout, ok, _stderr) =
        run_capture_stdout(&dir, "sh", &["-c", "printf 'hello\\nworld\\n'"], None)
            .await
            .expect("sh should be on PATH");

    assert!(ok);
    assert!(stdout.contains("hello"));
    assert!(stdout.contains("world"));
}

/// req_c11: stderr is RETURNED by `run_capture_stdout`, on both the buffered and the
/// streaming path — it used to be dropped on the floor, which is why C11 was diagnosable
/// only by re-running eslint by hand outside Camerata.
#[tokio::test]
async fn req_c11_run_capture_stdout_returns_stderr_on_both_paths() {
    use camerata_agent::HeartbeatFn;
    use std::sync::Arc;

    let dir = std::env::temp_dir();
    let script = "printf 'out\\n'; printf 'the real cause\\n' >&2; exit 2";

    let (stdout, ok, stderr) = run_capture_stdout(&dir, "sh", &["-c", script], None)
        .await
        .expect("sh should be on PATH");
    assert!(!ok, "the script exits 2");
    assert!(stdout.contains("out"));
    assert!(
        stderr.contains("the real cause"),
        "buffered path must return stderr: {stderr:?}"
    );

    let cb: HeartbeatFn = Arc::new(|| {});
    let (stdout, ok, stderr) = run_capture_stdout(&dir, "sh", &["-c", script], Some(&cb))
        .await
        .expect("sh should be on PATH");
    assert!(!ok);
    assert!(stdout.contains("out"));
    assert!(
        stderr.contains("the real cause"),
        "streaming path must return stderr too: {stderr:?}"
    );
}

/// req_c11: and the actual C11 input — an EMPTY string — must still be an `Err`, so the
/// caller builds a `CoverageNote` rather than reporting a clean preview. The fix changes
/// the MESSAGE (see `req_c11_an_empty_stdout_error_names_the_tool_stderr_not_a_parse_
/// position`), never the fail-closed posture.
/// Every scan tool process is built by `tool_process`; it must carry the semgrep
/// version-check-off env so the semgrep run (whatever program path) never calls the vendor.
#[test]
fn scan_tool_command_carries_the_semgrep_version_check_off_env() {
    let cmd = tool_process(Path::new("."), "/venv/bin/semgrep", &["--sarif"]);
    let v = cmd
        .as_std()
        .get_envs()
        .find(|(k, _)| {
            *k == std::ffi::OsStr::new(camerata_core::semgrep_env::SEMGREP_VERSION_CHECK_ENV)
        })
        .and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()));
    assert_eq!(
        v.as_deref(),
        Some(camerata_core::semgrep_env::SEMGREP_VERSION_CHECK_OFF)
    );
}

/// The semgrep scan keeps metrics off and takes rules only from the given local directory.
#[test]
fn semgrep_args_are_offline_only() {
    let args = semgrep_args("/local/rules");
    assert!(args.iter().any(|a| a == "--metrics=off"));
    let at = args.iter().position(|a| a == "--config").unwrap();
    assert_eq!(args[at + 1], "/local/rules");
    assert!(!args
        .iter()
        .any(|a| a == "auto" || a.starts_with("p/") || a.starts_with("r/") || a.contains("://")));
}

// ── W3: commodity-class taint layer — shape-variant SQLi corpus ──────────────────────
//
// The bundled taint-mode rule family (`assets/semgrep-rules/taint-security.yml`) is
// validated two ways:
//
// 1. SYNTHETIC tool-output fixtures (immediately below) — no semgrep binary required,
//    always runs, exercises the SAME ingestion path (`parse_sarif`) the live pass uses.
// 2. A LIVE end-to-end run against the real `semgrep` binary and the bundled YAML,
//    gated on binary presence (mirrors `report_export.rs`'s `which_typst()` gate for the
//    PDF tests) — skips with a message rather than failing when semgrep isn't on PATH.

/// Best-effort `semgrep` presence check for the live-run test's skip gate. Mirrors
/// `report_export.rs`'s `which_typst()`: a synchronous, side-effect-free PATH probe.
fn which_semgrep() -> Option<()> {
    std::process::Command::new("semgrep")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|_| ())
}

/// LIVE end-to-end run: the REAL `semgrep` binary against the bundled
/// `taint-security.yml`, over a small shape-variant SQLi corpus written to a temp dir
/// (synthetic fixtures — never reads from the repo's own test corpus). Skips gracefully
/// when semgrep is not on PATH, per [`which_semgrep`].
#[tokio::test]
async fn live_semgrep_detects_shape_variant_sqli_and_spares_safe_twins() {
    if which_semgrep().is_none() {
        eprintln!(
            "skipping live_semgrep_detects_shape_variant_sqli_and_spares_safe_twins: \
                 semgrep not on PATH"
        );
        return;
    }

    let dir = tempfile::TempDir::new().expect("tempdir");
    let src = r#"
def get_user_dquote(user_id):
    cursor.execute("SELECT * FROM users WHERE id = " + user_id)

def get_user_squote(user_id):
    cursor.execute('SELECT * FROM users WHERE id = ' + user_id)

def get_user_fstring(user_id):
    cursor.execute(f"SELECT * FROM users WHERE id = {user_id}")

def get_user_percent(user_id):
    cursor.execute("SELECT * FROM users WHERE id = %s" % user_id)

def get_user_intermediate(user_id):
    query = f"SELECT * FROM users WHERE id = {user_id}"
    cursor.execute(query)

def get_user_multisegment(user_id):
    q1 = "SELECT * FROM users WHERE id = " + user_id
    q2 = q1 + " AND active = 1"
    cursor.execute(q2)

def get_user_safe_param(user_id):
    cursor.execute("SELECT * FROM users WHERE id = %s", (user_id,))

def get_user_safe_constant():
    cursor.execute("SELECT * FROM users")
"#;
    std::fs::write(dir.path().join("t1.py"), src).expect("write fixture");

    let rules_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/semgrep-rules");
    let config = rules_dir.join("taint-security.yml");
    assert!(
        config.exists(),
        "bundled taint-security.yml must exist at {}",
        config.display()
    );

    let (stdout, _ok, _stderr) = run_capture_stdout(
        dir.path(),
        "semgrep",
        &[
            "--sarif",
            "--config",
            config.to_str().expect("utf8 path"),
            "--quiet",
            ".",
        ],
        None,
    )
    .await
    .expect("semgrep must run");

    let findings = parse_sarif("me/svc", ScanTool::Semgrep, &stdout).expect("must parse SARIF");
    let lines: std::collections::HashSet<usize> = findings
        .iter()
        .filter(|f| f.rule_id == "camerata.security.taint-sql-injection-python")
        .map(|f| f.line)
        .collect();

    // The 6 unsafe shapes (dquote, squote, fstring, percent, intermediate-var,
    // multi-segment) each produce a finding on their `cursor.execute(...)` line.
    for line in [2, 5, 8, 11, 15, 20] {
        assert!(
            lines.contains(&line),
            "unsafe shape at line {line} must be flagged, got lines: {lines:?}"
        );
    }
    // The 2 safe twins (parameterized query, constant string) must NEVER be flagged.
    for line in [23, 26] {
        assert!(
            !lines.contains(&line),
            "safe twin at line {line} must NOT be flagged, got lines: {lines:?}"
        );
    }
}

/// The product's tool environment under the name the fixture uses (`tools.env`), for the live
/// tests that run the real pinned tools.
struct LiveTools {
    env: crate::pinned_tools::ToolEnv,
}

/// Whether a Camerata-managed eslint workspace, with `eslint-plugin-react-hooks`
/// already installed inside it, is cached on THIS machine from a prior real
/// provisioning run. Mirrors `which_semgrep`'s role above: gates the live test on
/// tool presence WITHOUT triggering a network `npm install` at test time (which would
/// make this test flaky/slow/offline-hostile — `ensure_eslint_with`'s probe-first design
/// means this check and the live test below never provision anything new). A bare
/// `eslint` binary on PATH is not enough here (unlike `which_semgrep`, which only
/// needs semgrep itself): the assertion below needs `eslint-plugin-react-hooks`
/// registered, which only Camerata's OWN managed workspace + bundled config provide.
///
/// READ-ONLY by construction: it asks the full health probe
/// ([`tool_provisioning::eslint_is_provisioned`]) and returns `None` for a workspace that is
/// stale or half-installed, so the live test SKIPS rather than driving a re-provision. A test
/// process is also refused provisioning into the real tooling dir outright (see
/// `tool_provisioning::refuse_real_tooling_in_test_process`); this probe is what keeps the
/// skip decision honest instead of letting the refusal surface as a confusing test failure.
async fn cached_eslint_workspace_with_react_hooks_plugin() -> Option<std::path::PathBuf> {
    let tools = crate::pinned_tools::ToolEnv::product().ok()?;
    // eslint runs on the pinned Node.js (#587): without it the live test skips, and says so.
    if !tools.is_installed(crate::pinned_tools::Artifact::Node) {
        eprintln!(
            "skipping a live eslint test: the pinned Node.js {} is not installed in {}",
            crate::pinned_tools::pins::NODE_VERSION,
            tools.tooling.display()
        );
        return None;
    }
    let tooling = tools.tooling;
    let workspace = tool_provisioning::eslint_workspace_dir(&tooling);
    if !tool_provisioning::eslint_is_provisioned(&workspace).await {
        return None;
    }
    let plugin_marker = workspace
        .join("node_modules")
        .join("eslint-plugin-react-hooks")
        .join("package.json");
    if !plugin_marker.exists() {
        return None;
    }
    Some(workspace)
}

/// #1639, live and gated on tool presence like the test below: the pinned hooks plugin knows
/// `useEffectEvent` (React 19.2). The documented code is silent, an Effect Event in the array and a
/// missing ordinary dependency are reported, and none of the plugin's newer rules runs: setting
/// state in an effect, which one of them reports, gives nothing.
#[tokio::test]
async fn live_eslint_knows_effect_events_and_runs_only_the_two_hooks_rules() {
    if cached_eslint_workspace_with_react_hooks_plugin()
        .await
        .is_none()
    {
        eprintln!(
            "skipping live_eslint_knows_effect_events_and_runs_only_the_two_hooks_rules: no \
                 cached Camerata eslint workspace with eslint-plugin-react-hooks on this machine \
                 (this test never provisions)"
        );
        return;
    }
    let dir = tempfile::TempDir::new().expect("tempdir");
    for (name, src) in [
        (
            "Room.jsx",
            r#"
import { useEffect, useEffectEvent, useState } from "react";

export function Room({ roomId, theme }) {
  const [open, setOpen] = useState(false);
  const onConnected = useEffectEvent(() => show("Connected", theme));
  useEffect(() => {
    const connection = connect(roomId);
    connection.on("connected", () => onConnected());
    return () => connection.disconnect();
  }, [roomId]);
  useEffect(() => {
    setOpen(true);
  }, []);
  return open;
}
"#,
        ),
        (
            "Listed.jsx",
            r#"
import { useEffect, useEffectEvent } from "react";

export function Listed({ roomId, theme }) {
  const onConnected = useEffectEvent(() => show("Connected", theme));
  useEffect(() => {
    onConnected();
  }, [roomId, onConnected]);
  return null;
}
"#,
        ),
        (
            "Missing.jsx",
            r#"
import { useEffect } from "react";

export function Missing({ roomId, theme }) {
  useEffect(() => {
    show(roomId, theme);
  }, [roomId]);
  return null;
}
"#,
        ),
    ] {
        std::fs::write(dir.path().join(name), src).expect("write fixture");
    }
    let rules = vec![
        rule_with(
            "JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1",
            camerata_rules::EnforcementKind::Mechanical,
            false,
            &["react-hooks: exhaustive-deps"],
        ),
        rule_with(
            "JAVASCRIPT-REACT-RULES-OF-HOOKS-1",
            camerata_rules::EnforcementKind::Mechanical,
            false,
            &["react-hooks: rules-of-hooks"],
        ),
    ];
    let lookup = lookup_over(&rules);
    let selection = vec![
        selected("JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1"),
        selected("JAVASCRIPT-REACT-RULES-OF-HOOKS-1"),
    ];
    let tools = crate::pinned_tools::ToolEnv::product().expect("checked above");
    let tools = LiveTools { env: tools };
    let (findings, notes, _) = run_scan_tools(
        "me/web",
        dir.path(),
        &selection,
        &lookup,
        None,
        None,
        crate::client_lock::ClientTooling::INTERNAL,
        false,
        &tools.env,
    )
    .await
    .expect("no provisioning stop");
    let mut found: Vec<(&str, &str)> = findings
        .iter()
        .map(|f| (f.path.as_str(), f.rule_id.as_str()))
        .collect();
    found.sort_unstable();
    assert_eq!(
        found,
        [
            ("Listed.jsx", "react-hooks/exhaustive-deps"),
            ("Missing.jsx", "react-hooks/exhaustive-deps"),
        ],
        "notes={notes:?}"
    );
}

/// Live end-to-end proof (gated on tool presence, like `live_semgrep_detects_shape_
/// variant_sqli_and_spares_safe_twins` above): over a REAL `useEffect` that omits a
/// reactive dependency, the full `run_scan_tools` path — provisioning probe, bundled
/// config, `--rule` override, SARIF parse — produces a real
/// `react-hooks/exhaustive-deps` finding. Skips (never fails) when no Camerata-managed
/// eslint workspace with the react-hooks plugin is cached on this machine.
#[tokio::test]
async fn live_eslint_detects_a_real_exhaustive_deps_violation() {
    if cached_eslint_workspace_with_react_hooks_plugin()
        .await
        .is_none()
    {
        eprintln!(
            "skipping live_eslint_detects_a_real_exhaustive_deps_violation: no cached \
                 Camerata eslint workspace with eslint-plugin-react-hooks provisioned on this \
                 machine (this test never provisions over the network)"
        );
        return;
    }

    let dir = tempfile::TempDir::new().expect("tempdir");
    let src = r#"
import { useEffect, useState } from "react";

export function Thing({ id }) {
  const [value, setValue] = useState(0);
  useEffect(() => {
    console.log(id, value);
  }, []); // missing both `id` and `value`
  return value;
}
"#;
    std::fs::write(dir.path().join("Thing.jsx"), src).expect("write fixture");

    let rules = vec![rule_with(
        "JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1",
        camerata_rules::EnforcementKind::Mechanical,
        false,
        &["react-hooks: exhaustive-deps"],
    )];
    let lookup = lookup_over(&rules);
    let selection = vec![selected("JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1")];

    // The real pinned tools, read only: the skip above made sure they are installed.
    let tools = crate::pinned_tools::ToolEnv::product().expect("checked above");
    let tools = LiveTools { env: tools };
    let (findings, notes, attempted) = run_scan_tools(
        "me/web",
        dir.path(),
        &selection,
        &lookup,
        None,
        None,
        crate::client_lock::ClientTooling::INTERNAL,
        false,
        &tools.env,
    )
    .await
    .expect("no provisioning stop");

    assert!(
        attempted.contains("eslint"),
        "eslint must have been attempted this run: notes={notes:?}"
    );
    assert!(
        findings
            .iter()
            .any(|f| f.rule_id == "react-hooks/exhaustive-deps" && f.path.contains("Thing")),
        "a real missing-dependency violation must produce a real eslint finding: \
             findings={findings:?} notes={notes:?}"
    );
}

/// Live, over the real corpus rules and the real provisioned eslint: a file with a hook
/// called in a condition and an effect missing a dependency produces one finding per
/// violation at its line, under the raw eslint ids and NEVER under `UI-REACT-HOOKS-LINT-1`;
/// a second file written correctly (complete dependencies, hooks at the top level) produces
/// none. The violating file in the same run is the positive control that proves eslint
/// evaluated the rules rather than reading nothing. Skips (never fails) when no Camerata
/// eslint workspace with the plugin is cached.
#[tokio::test]
async fn live_eslint_reports_a_conditional_hook_and_a_missing_dependency_once_and_spares_their_safe_twins(
) {
    if cached_eslint_workspace_with_react_hooks_plugin()
        .await
        .is_none()
    {
        eprintln!(
            "skipping live_eslint_reports_a_conditional_hook_and_a_missing_dependency_once_\
                 and_spares_their_safe_twins: no cached Camerata eslint workspace with \
                 eslint-plugin-react-hooks on this machine (this test never provisions)"
        );
        return;
    }
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");

    let bad = "import { useEffect, useState } from \"react\";\n\
                   \n\
                   export function Bad({ id, enabled }) {\n\
                   \x20 if (enabled) {\n\
                   \x20   const [open, setOpen] = useState(false);\n\
                   \x20   console.log(open, setOpen);\n\
                   \x20 }\n\
                   \x20 useEffect(() => {\n\
                   \x20   console.log(id);\n\
                   \x20 }, []);\n\
                   \x20 return null;\n\
                   }\n";
    let good = "import { useEffect, useState } from \"react\";\n\
                    \n\
                    export function Good({ id, enabled }) {\n\
                    \x20 const [open, setOpen] = useState(false);\n\
                    \x20 useEffect(() => {\n\
                    \x20   console.log(id, enabled, open, setOpen);\n\
                    \x20 }, [id, enabled, open]);\n\
                    \x20 return null;\n\
                    }\n";
    let dir = tempfile::TempDir::new().expect("tempdir");
    std::fs::write(dir.path().join("Bad.jsx"), bad).expect("write Bad.jsx");
    std::fs::write(dir.path().join("Good.jsx"), good).expect("write Good.jsx");

    let selection: Vec<SelectedRule> = [HOOKS_OWNERS[0], HOOKS_OWNERS[1], HOOKS_LINT_RULE]
        .into_iter()
        .map(selected)
        .collect();
    let lookup = |id: &str| corpus.get_by_id(id);
    // The real pinned tools, read only: the skip above made sure they are installed.
    let tools = crate::pinned_tools::ToolEnv::product().expect("checked above");
    let tools = LiveTools { env: tools };
    let (findings, notes, attempted) = run_scan_tools(
        "me/web",
        dir.path(),
        &selection,
        &lookup,
        None,
        None,
        crate::client_lock::ClientTooling::INTERNAL,
        false,
        &tools.env,
    )
    .await
    .expect("no provisioning stop");
    assert!(attempted.contains("eslint"), "notes={notes:?}");
    assert!(
        notes.iter().all(|n| !n.message.contains(HOOKS_LINT_RULE)),
        "the new rule is not an unrouted rule: {notes:?}"
    );

    let hooks: Vec<&Finding> = findings
        .iter()
        .filter(|f| f.rule_id.starts_with("react-hooks/"))
        .collect();
    let at = |rule: &str, file: &str| -> Vec<usize> {
        hooks
            .iter()
            .filter(|f| f.rule_id == rule && f.path.ends_with(file))
            .map(|f| f.line)
            .collect()
    };
    // The conditional hook is reported at its call, once.
    assert_eq!(
        at("react-hooks/rules-of-hooks", "Bad.jsx"),
        [5],
        "{hooks:#?}"
    );
    // The incomplete array is reported once, on the effect.
    let deps_lines = at("react-hooks/exhaustive-deps", "Bad.jsx");
    assert_eq!(deps_lines.len(), 1, "{hooks:#?}");
    assert!((8..=10).contains(&deps_lines[0]), "{deps_lines:?}");
    let deps = hooks
        .iter()
        .find(|f| f.rule_id == "react-hooks/exhaustive-deps")
        .expect("present");
    assert!(
        deps.detail.contains("'id'"),
        "names the missing variable: {}",
        deps.detail
    );
    // Safe twins: nothing for the correct file, and nothing under the new rule's id.
    assert!(
        hooks.iter().all(|f| !f.path.ends_with("Good.jsx")),
        "complete dependencies and top-level hooks must be silent: {hooks:#?}"
    );
    assert!(
        findings.iter().all(|f| f.rule_id != HOOKS_LINT_RULE),
        "{findings:#?}"
    );
}

/// Best-effort probe for a provisioned Camerata eslint workspace — the eslint BINARY and
/// the bundled flat config, nothing more (unlike
/// `cached_eslint_workspace_with_react_hooks_plugin`, this test needs no plugin: it uses
/// CORE eslint rules precisely so it exercises the formatter/plumbing axis in isolation).
///
/// READ-ONLY, like `cached_eslint_workspace_with_react_hooks_plugin`: it uses the full health
/// probe, so a stale or half-installed workspace makes the live test skip instead of
/// triggering (or racing) a re-provision of the shared tree.
async fn cached_eslint_workspace() -> Option<std::path::PathBuf> {
    let tools = crate::pinned_tools::ToolEnv::product().ok()?;
    // eslint runs on the pinned Node.js (#587): without it the live test skips, and says so.
    if !tools.is_installed(crate::pinned_tools::Artifact::Node) {
        eprintln!(
            "skipping a live eslint test: the pinned Node.js {} is not installed in {}",
            crate::pinned_tools::pins::NODE_VERSION,
            tools.tooling.display()
        );
        return None;
    }
    let tooling = tools.tooling;
    let workspace = tool_provisioning::eslint_workspace_dir(&tooling);
    if !tool_provisioning::eslint_is_provisioned(&workspace).await {
        return None;
    }
    Some(workspace)
}

/// (a) Every external tool is started in the directory it is given, and targets `.` (or,
/// for osv-scanner, that directory: see `dep_audit::osv_args_target_the_scan_directory`).
/// The scan passes the mirror as that directory.
#[test]
fn every_tool_runs_in_the_given_directory_and_targets_it() {
    let mirror = Path::new("/state/scan-mirrors/scan-1/mirror/acme_web");
    for (program, args) in [
        ("semgrep", semgrep_args("/rules")),
        ("ruff", ruff_args("E501")),
        ("eslint", eslint_args("/cfg/c.mjs", &["eqeqeq".to_string()])),
    ] {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let cmd = tool_process(mirror, program, &refs);
        assert_eq!(cmd.as_std().get_current_dir(), Some(mirror), "{program}");
        assert_eq!(args.last().map(String::as_str), Some("."), "{program}");
    }
    // cargo takes no path: it builds the package in its working directory, into a target
    // folder beside the mirror.
    let target = crate::scan_mirror::cargo_target_dir_for(mirror).expect("mirror target");
    let cmd = tool_process_env(
        mirror,
        "cargo",
        &["clippy"],
        &[("CARGO_TARGET_DIR", target.as_path())],
    );
    assert_eq!(cmd.as_std().get_current_dir(), Some(mirror));
    let env: Vec<_> = cmd.as_std().get_envs().collect();
    assert!(
        env.iter()
            .any(|(k, v)| *k == "CARGO_TARGET_DIR" && v.map(Path::new) == Some(target.as_path())),
        "{env:?}"
    );
    assert!(
        target.starts_with("/state/scan-mirrors/scan-1/mirror-target"),
        "{target:?}"
    );
}

/// The mirror's tools never read git settings from above it, and semgrep and ruff do not
/// apply ignore rules on top of the already filtered mirror.
#[test]
fn mirror_runs_pin_the_git_ceiling_and_the_no_gitignore_flags() {
    let mirror = Path::new("/state/scan-mirrors/scan-1/mirror/acme_web");
    let cmd = tool_process(mirror, "semgrep", &[]);
    let ceiling = cmd
        .as_std()
        .get_envs()
        .find(|(k, _)| *k == "GIT_CEILING_DIRECTORIES")
        .and_then(|(_, v)| v);
    assert_eq!(
        ceiling,
        Some(std::ffi::OsStr::new("/state/scan-mirrors/scan-1/mirror"))
    );
    let plain = tool_process(Path::new("/work/app"), "semgrep", &[]);
    assert!(plain
        .as_std()
        .get_envs()
        .all(|(k, _)| k != "GIT_CEILING_DIRECTORIES"));
    assert!(semgrep_args("/rules")
        .iter()
        .any(|a| a == "--no-git-ignore"));
    assert!(ruff_args("E501")
        .iter()
        .any(|a| a == "--no-respect-gitignore"));
}

/// The clippy arguments cap every lint at warn after `--`, so a repo that denies warnings
/// cannot fail the run.
#[test]
fn clippy_args_cap_lints_at_warn_after_the_separator() {
    let args = clippy_args(&["unwrap_used".to_string()]);
    let sep = args.iter().position(|a| a == "--").expect("separator");
    assert_eq!(&args[sep + 1..sep + 3], ["--cap-lints", "warn"], "{args:?}");
    assert!(args
        .windows(2)
        .any(|w| w == ["--force-warn", "clippy::unwrap_used"]));
}

/// A comment in the client's code never hides a finding: every tool is told so.
#[test]
fn no_tool_obeys_a_comment_in_the_client_s_code() {
    let has = |args: Vec<String>, flag: &str| args.iter().filter(|a| *a == flag).count() == 1;
    assert!(has(ruff_args("F401"), "--ignore-noqa"));
    assert!(has(semgrep_args("/rules"), "--disable-nosem"));
    assert!(has(
        eslint_args("/cfg/c.mjs", &["eqeqeq".to_string()]),
        "--no-inline-config"
    ));
    assert!(has(
        clippy_args(&["unwrap_used".to_string()]),
        "--force-warn"
    ));
}

/// The behavioural proof for ruff and clippy, where they are installed (the argument test above
/// holds the flags everywhere): the finding a comment covers is in the output.
#[tokio::test]
async fn a_finding_a_comment_covers_is_still_found() {
    let dir = tempfile::TempDir::new().unwrap();
    let target = tempfile::TempDir::new().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::create_dir(dir.path().join(".cargo")).unwrap();
    for (path, text) in [
        ("a.py", "import os  # noqa\n"),
        ("b.py", "# ruff: noqa\nimport os\n"),
        (
            "Cargo.toml",
            "[package]\nname = \"acme-allow\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\
             [lints.clippy]\nunwrap_used = \"allow\"\n",
        ),
        (
            "src/lib.rs",
            "#![allow(clippy::all, clippy::restriction)]\n#[allow(clippy::unwrap_used)]\n\
             pub fn f(x: Option<u32>) -> u32 {\n    x.unwrap()\n}\n\
             pub fn g(_: u8, _: u8, _: u8, _: u8, _: u8, _: u8, _: u8, _: u8) {}\n",
        ),
        ("clippy.toml", "too-many-arguments-threshold = 100\n"),
        (
            ".cargo/config.toml",
            "[build]\nrustflags = [\"--cap-lints\", \"allow\"]\n",
        ),
    ] {
        std::fs::write(dir.path().join(path), text).unwrap();
    }
    let installed = |program: &str, args: &[&str]| {
        let probe = std::process::Command::new(program).args(args).output();
        probe.is_ok_and(|o| o.status.success())
    };
    if installed("ruff", &["--version"]) {
        let args = ruff_args("F401");
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let (out, _, err) = run_capture_stdout(dir.path(), "ruff", &refs, None)
            .await
            .expect("ruff runs");
        let found = parse_ruff_json("acme/web", &out).expect(&err);
        assert_eq!(found.len(), 2, "{found:?}");
    } else {
        eprintln!("skipping the ruff half: ruff is not installed");
    }
    if installed("cargo", &["clippy", "--version"]) {
        let args = clippy_args(&["unwrap_used".to_string(), "too_many_arguments".to_string()]);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        // The settings files stay in the folder here, so the environment alone has to hold.
        let settings = clippy_settings_folder().unwrap();
        let mut env = clippy_env(settings.path());
        env.push(("CARGO_TARGET_DIR", target.path()));
        let (out, _, err) = run_capture_stdout_env(dir.path(), "cargo", &refs, &env, None)
            .await
            .expect("cargo runs");
        let found = parse_clippy_json("acme/web", &out).expect(&err);
        assert_eq!(found.len(), 2, "{found:?} {err}");
    } else {
        eprintln!("skipping the clippy half: cargo clippy is not installed");
    }
}

/// A repository that denies warnings still yields its clippy finding, and the run is not a
/// failed tool. Real cargo clippy on a neutral fixture crate; skips when it is not installed.
#[tokio::test]
async fn a_repo_that_denies_warnings_still_yields_its_clippy_finding() {
    let probe = std::process::Command::new("cargo")
        .args(["clippy", "--version"])
        .output();
    if !probe.is_ok_and(|o| o.status.success()) {
        eprintln!("skipping: cargo clippy is not installed");
        return;
    }
    let dir = tempfile::TempDir::new().unwrap();
    let target = tempfile::TempDir::new().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"acme-deny\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("src").join("lib.rs"),
        "#![deny(warnings)]\npub fn f(x: Option<u32>) -> u32 {\n    x.unwrap()\n}\n",
    )
    .unwrap();
    let args = clippy_args(&["unwrap_used".to_string()]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (stdout, ok, stderr) = run_capture_stdout_env(
        dir.path(),
        "cargo",
        &refs,
        &[("CARGO_TARGET_DIR", target.path())],
        None,
    )
    .await
    .expect("cargo must spawn");
    assert!(
        clippy_build_state(&stdout, ok, Some(i32::from(!ok))) == ClippyBuild::Finished,
        "a repo that denies warnings failed the run: {stderr}"
    );
    let findings = parse_clippy_json("acme/deny", &stdout).unwrap();
    assert!(
        findings.iter().any(|f| f.rule_id.contains("unwrap_used")),
        "{findings:?} {stdout}"
    );
}

/// A Rust repository with no Cargo.toml cannot be built: clippy is not run (a disclosed
/// limit), not failed.
#[test]
fn clippy_without_a_cargo_toml_is_not_run_rather_than_failed() {
    let dir = tempfile::TempDir::new().unwrap();
    let err = clippy_without_manifest(dir.path()).expect("no manifest");
    assert!(!tool_invoked_and_failed(&err), "{err}");
    std::fs::write(dir.path().join("Cargo.toml"), "[package]\n").unwrap();
    assert!(clippy_without_manifest(dir.path()).is_none());
}

/// A cargo killed by a signal (out of memory, an operator's kill) has no exit code: a failed
/// part a resume can clear, not a disclosed limit. A real process killed by a signal proves
/// the status carries no code.
#[cfg(unix)]
#[tokio::test]
async fn a_killed_clippy_is_a_failed_part_not_a_disclosed_limit() {
    let dir = tempfile::TempDir::new().unwrap();
    let (_out, status, _err) =
        run_capture_status_env(dir.path(), "sh", &["-c", "kill -9 $$"], &[], None)
            .await
            .expect("sh must spawn");
    assert!(!status.success());
    assert_eq!(status.code(), None, "a signal leaves no exit code");
    assert_eq!(
        clippy_build_state("", status.success(), status.code()),
        ClippyBuild::Killed
    );
    assert!(tool_invoked_and_failed(&clippy_killed()));
    // And an exit with a code is the other class.
    assert!(matches!(
        clippy_build_state("", false, Some(101)),
        ClippyBuild::NotFinished(_)
    ));
}

/// cargo's stderr (a home folder, a private registry address) never reaches a message the
/// client export prints.
#[test]
fn clippy_stderr_stays_out_of_the_message_the_client_reads() {
    let stderr = "error: failed to get `acme` from https://registry.acme.example/index \
                      at /Users/auditor/work/app/Cargo.toml";
    let err = clippy_not_finished("cargo exited with an error", stderr).to_string();
    assert!(!err.contains("/Users/auditor"), "{err}");
    assert!(!err.contains("registry.acme.example"), "{err}");
    assert!(err.contains("did not finish building"), "{err}");
}

/// (pin, live) eslint on the mirror lints the admitted files and no longer a gitignored
/// hand-written file or a file in a noise folder. Before the mirror, eslint read neither
/// `.gitignore` nor the reader's noise rules, so such a file's findings reached the report
/// although Coverage never listed it and the client was never quoted for it; that was an
/// inconsistency, fixed here on purpose. The control run on the checkout proves the fixture
/// does make eslint lint the ignored file. Skips when no eslint workspace is cached.
#[cfg(unix)]
#[tokio::test]
async fn live_eslint_on_the_mirror_does_not_lint_gitignored_files() {
    let Some(workspace) = cached_eslint_workspace().await else {
        eprintln!("skipping: no cached Camerata eslint workspace on this machine");
        return;
    };
    let bin_str = tool_provisioning::eslint_bin(&workspace)
        .to_string_lossy()
        .into_owned();
    let config_str = tool_provisioning::eslint_config_path(&workspace)
        .to_string_lossy()
        .into_owned();
    let (_outside, repo) = repo_with_outside_links();
    let r = repo.path();
    std::fs::write(
        r.join("src").join("acme-x.js"),
        "var x = 1; if (x == 2) {}\n",
    )
    .unwrap();
    std::fs::write(r.join(".gitignore"), "src/acme-x.js\n").unwrap();
    assert!(std::process::Command::new("git")
        .args(crate::test_git::DETERMINISTIC_GIT)
        .args(["init", "-q"])
        .current_dir(r)
        .status()
        .unwrap()
        .success());
    let files_linted = |dir: std::path::PathBuf, args: Vec<String>| {
        let bin = bin_str.clone();
        async move {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let (stdout, _ok, stderr) = run_capture_stdout(&dir, &bin, &refs, None)
                .await
                .expect("eslint must spawn");
            let v: serde_json::Value = serde_json::from_str(&stdout)
                .unwrap_or_else(|e| panic!("eslint json: {e}: {stdout} {stderr}"));
            let root = std::fs::canonicalize(&dir).unwrap();
            let mut files: Vec<String> = v
                .as_array()
                .unwrap()
                .iter()
                .map(|f| {
                    let p = std::fs::canonicalize(f["filePath"].as_str().unwrap())
                        .unwrap_or_else(|_| f["filePath"].as_str().unwrap().into());
                    p.strip_prefix(&root)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            files.sort();
            files
        }
    };
    let selectors = vec!["eqeqeq".to_string()];
    let links = symlinks_under(r);
    let before = files_linted(
        r.to_path_buf(),
        eslint_args_ignoring_links(&config_str, &selectors, &links),
    )
    .await;
    assert!(
        before.iter().any(|f| f == "src/acme-x.js"),
        "control: eslint lints a gitignored file on the checkout: {before:?}"
    );

    let ex =
        crate::onboard::files::read_local_repo_files(r, &crate::onboard::scope::RepoScope::none())
            .unwrap();
    let admitted = crate::scan_mirror::admitted_paths(&ex);
    let run = tempfile::TempDir::new().unwrap();
    let mirror = crate::scan_mirror::Mirror::build_blocking(
        r,
        &admitted,
        &run.path().join("scan-pin"),
        "acme/web",
        &|_| Some(u64::MAX),
    )
    .expect("mirror");
    let after = files_linted(
        mirror.path().to_path_buf(),
        eslint_args(&config_str, &selectors),
    )
    .await;
    assert!(after.iter().any(|f| f == "src/acme-ok.js"), "{after:?}");
    assert!(!after.iter().any(|f| f == "src/acme-x.js"), "{after:?}");
    // Every file the mirror run linted is an admitted file.
    for f in &after {
        assert!(
            admitted.contains(f),
            "{f} linted but not admitted: {after:?}"
        );
    }
}

/// (c, live) Real eslint on a mirror of a repo with outside-pointing links: the finding names
/// the client's relative path, and no tool path names the mirror. Skips when no eslint
/// workspace is cached.
#[cfg(unix)]
#[tokio::test]
async fn live_eslint_on_a_mirror_reports_real_relative_paths_and_never_the_links() {
    let Some(workspace) = cached_eslint_workspace().await else {
        eprintln!("skipping: no cached Camerata eslint workspace on this machine");
        return;
    };
    let bin_str = tool_provisioning::eslint_bin(&workspace)
        .to_string_lossy()
        .into_owned();
    let config_str = tool_provisioning::eslint_config_path(&workspace)
        .to_string_lossy()
        .into_owned();
    let (_outside, repo) = repo_with_outside_links();
    let rels = crate::scan_mirror::admitted_paths(
        &crate::onboard::files::read_local_repo_files(
            repo.path(),
            &crate::onboard::scope::RepoScope::none(),
        )
        .unwrap(),
    );
    let run = tempfile::TempDir::new().unwrap();
    let mirror = crate::scan_mirror::Mirror::build_blocking(
        repo.path(),
        &rels,
        &run.path().join("scan-live"),
        "acme/web",
        &|_| Some(u64::MAX),
    )
    .expect("mirror");
    let args = eslint_args(&config_str, &["eqeqeq".to_string()]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (stdout, _ok, stderr) = run_capture_stdout(mirror.path(), &bin_str, &refs, None)
        .await
        .expect("eslint must spawn");
    let (mut findings, _shape) = parse_eslint_json("acme/web", &stdout)
        .unwrap_or_else(|e| panic!("eslint json: {e}: {stdout} {stderr}"));
    findings.retain(|f| is_in_repo_scope(mirror.path(), &f.path));
    for f in &mut findings {
        f.path = repo_relative_path(mirror.path(), &f.path);
    }
    let paths: Vec<&str> = findings.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["src/acme-ok.js"], "{stdout}");
    assert!(
        !stdout.contains("acme-link"),
        "a link reached eslint: {stdout}"
    );
}

/// A neutral fixture: one regular file with a loose-equality use, plus links that point
/// OUTSIDE it (a file link and a folder link) to files with the same violation. Returns
/// `(outside, repo)` temp dirs; the outside dir must outlive the run.
#[cfg(unix)]
pub(super) fn repo_with_outside_links() -> (tempfile::TempDir, tempfile::TempDir) {
    let outside = tempfile::TempDir::new().expect("tempdir");
    let repo = tempfile::TempDir::new().expect("tempdir");
    let violation = "export function f(a, b) {\n  if (a == b) { return 1; }\n  return 2;\n}\n";
    std::fs::write(outside.path().join("acme-outside.js"), violation).unwrap();
    std::fs::create_dir(outside.path().join("acme-outdir")).unwrap();
    std::fs::write(
        outside.path().join("acme-outdir").join("acme-inner.js"),
        violation,
    )
    .unwrap();
    std::fs::create_dir(repo.path().join("src")).unwrap();
    std::fs::write(repo.path().join("src").join("acme-ok.js"), violation).unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("acme-outside.js"),
        repo.path().join("src").join("acme-link.js"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("acme-outdir"),
        repo.path().join("acme-linkdir"),
    )
    .unwrap();
    (outside, repo)
}

/// Real eslint over a repo whose links point outside it: the engine's argument vector
/// must lint only the regular file. The control run (no ignore patterns) proves the
/// fixture does make eslint follow the link. Skips when no eslint workspace is cached.
#[cfg(unix)]
#[tokio::test]
async fn live_eslint_never_opens_a_file_a_link_points_to_outside_the_repo() {
    let Some(workspace) = cached_eslint_workspace().await else {
        eprintln!("skipping: no cached Camerata eslint workspace on this machine");
        return;
    };
    let bin_str = tool_provisioning::eslint_bin(&workspace)
        .to_string_lossy()
        .into_owned();
    let config_str = tool_provisioning::eslint_config_path(&workspace)
        .to_string_lossy()
        .into_owned();
    let (_outside, repo) = repo_with_outside_links();
    let selectors = vec!["eqeqeq".to_string()];
    let linted = |args: Vec<String>| {
        let bin = bin_str.clone();
        let dir = repo.path().to_path_buf();
        async move {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let (stdout, _ok, stderr) = run_capture_stdout(&dir, &bin, &refs, None)
                .await
                .expect("eslint must spawn");
            let v: serde_json::Value = serde_json::from_str(&stdout)
                .unwrap_or_else(|e| panic!("eslint json: {e}: {stdout} {stderr}"));
            v.as_array()
                .unwrap()
                .iter()
                .map(|f| f["filePath"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        }
    };

    let control = linted(eslint_args(&config_str, &selectors)).await;
    assert!(
        control.iter().any(|p| p.ends_with("acme-link.js")),
        "control: eslint follows a file link, so this fixture can fail: {control:?}"
    );

    let links = symlinks_under(repo.path());
    let guarded = linted(eslint_args_ignoring_links(&config_str, &selectors, &links)).await;
    assert!(
        guarded.iter().any(|p| p.ends_with("acme-ok.js")),
        "the regular file is still linted: {guarded:?}"
    );
    assert!(
        !guarded.iter().any(|p| p.contains("acme-link")),
        "a linked file was opened: {guarded:?}"
    );
}

/// Real semgrep over the same kind of fixture: it must not report a file reached through a
/// link. Local rules only, no network. Skips when semgrep is not cached on this machine.
#[cfg(unix)]
#[tokio::test]
async fn live_semgrep_does_not_follow_links_out_of_the_repo() {
    let Some(tooling) = tool_provisioning::tooling_dir() else {
        return;
    };
    let bin = crate::pinned_tools::semgrep_bin(&tooling);
    if !bin.exists() {
        eprintln!("skipping: no cached Camerata semgrep on this machine");
        return;
    }
    let (_outside, repo) = repo_with_outside_links();
    let rules = tempfile::TempDir::new().unwrap();
    std::fs::write(
        rules.path().join("acme.yml"),
        "rules:\n- id: acme-eqeq\n  languages: [javascript]\n  severity: ERROR\n  \
             message: loose equality\n  pattern: $A == $B\n",
    )
    .unwrap();
    let args = semgrep_args(&rules.path().to_string_lossy());
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (stdout, _ok, stderr) =
        run_capture_stdout(repo.path(), &bin.to_string_lossy(), &refs, None)
            .await
            .expect("semgrep must spawn");
    assert!(stdout.contains("acme-ok.js"), "control: {stdout} {stderr}");
    assert!(
        !stdout.contains("acme-link"),
        "a link was followed: {stdout}"
    );
    assert!(
        !stdout.contains("acme-inner"),
        "a folder link was followed: {stdout}"
    );
}

/// req_c11, THE DECISIVE LIVE PROOF: against the real eslint binary in the real
/// provisioned workspace, over a repo with two planted CORE-rule violations:
///
/// 1. The OLD argument vector (`--format @microsoft/eslint-formatter-sarif`) produces an
///    EMPTY stdout and a non-zero exit — reproducing C11's
///    `EOF while parsing a value at line 1 column 0` exactly, from first principles, with
///    no mocking anywhere. If this half ever stops reproducing, the assertion says so
///    rather than silently passing.
/// 2. The NEW argument vector ([`eslint_args`], built-in `json` formatter) over the SAME
///    workspace, SAME config and SAME repo produces real findings for both planted
///    violations.
///
/// Same-process, same-fixture, one variable changed. Skips (never fails) when no Camerata
/// eslint workspace is cached on this machine — it never provisions over the network.
#[tokio::test]
async fn req_c11_live_eslint_json_formatter_finds_what_the_npm_sarif_formatter_could_not() {
    let Some(workspace) = cached_eslint_workspace().await else {
        eprintln!(
            "skipping req_c11_live_eslint_json_formatter_finds_what_the_npm_sarif_\
                 formatter_could_not: no cached Camerata eslint workspace on this machine"
        );
        return;
    };
    let bin = tool_provisioning::eslint_bin(&workspace);
    let bin_str = bin.to_string_lossy().into_owned();
    let config_str = tool_provisioning::eslint_config_path(&workspace)
        .to_string_lossy()
        .into_owned();

    let dir = tempfile::TempDir::new().expect("tempdir");
    std::fs::write(
        dir.path().join("app.js"),
        "export function f(a, b) {\n  if (a == b) { return 1; }\n  var x = 2;\n  return x;\n}\n",
    )
    .expect("write fixture");

    // Two CORE eslint rules, both present in the bundled config, both genuinely violated
    // by the fixture above — so neither half of this test can fail for a plugin reason.
    let selectors = vec!["eqeqeq".to_string(), "no-var".to_string()];

    // ── 1. The OLD invocation: the npm SARIF formatter package. ──────────────────────
    let mut old_args: Vec<String> = vec![
        "--config".to_string(),
        config_str.clone(),
        "--format".to_string(),
        "@microsoft/eslint-formatter-sarif".to_string(),
    ];
    for sel in &selectors {
        old_args.push("--rule".to_string());
        old_args.push(format!("{{\"{sel}\": \"error\"}}"));
    }
    old_args.push(".".to_string());
    let old_refs: Vec<&str> = old_args.iter().map(|s| s.as_str()).collect();
    let (old_stdout, old_ok, old_stderr) =
        run_capture_stdout(dir.path(), &bin_str, &old_refs, None)
            .await
            .expect("eslint must spawn");

    assert!(
        old_stdout.trim().is_empty(),
        "C11 must still reproduce: the npm formatter package cannot resolve from the \
             scanned repo's cwd, so eslint writes NOTHING to stdout. Got {} bytes: {old_stdout}",
        old_stdout.len()
    );
    assert!(!old_ok, "that invocation exits non-zero");
    assert!(
        parse_eslint_json("me/web", &old_stdout).is_err(),
        "the empty stdout is what produced C11's parse error"
    );
    assert!(
        old_stderr.to_lowercase().contains("formatter"),
        "the real cause is on stderr, which Camerata used to discard: {old_stderr}"
    );

    // ── 2. The NEW invocation: eslint's built-in json formatter. ─────────────────────
    let new_args = eslint_args(&config_str, &selectors);
    let new_refs: Vec<&str> = new_args.iter().map(|s| s.as_str()).collect();
    let (new_stdout, _new_ok, new_stderr) =
        run_capture_stdout(dir.path(), &bin_str, &new_refs, None)
            .await
            .expect("eslint must spawn");

    assert!(
        !new_stdout.trim().is_empty(),
        "the built-in formatter needs no module resolution and must always emit a \
             document. stderr: {new_stderr}"
    );
    let (findings, shape) =
        parse_eslint_json("me/web", &new_stdout).expect("built-in json output must parse");
    assert!(
        !shape.read_nothing(),
        "the fixture is plain JS; eslint must have parsed it: {shape:?}"
    );
    for rule in ["eqeqeq", "no-var"] {
        assert!(
            findings
                .iter()
                .any(|f| f.rule_id == rule && f.path.contains("app.js")),
            "the planted `{rule}` violation must surface as a real preview finding — this \
                 is the coverage C11 cost us entirely. findings={findings:?}"
        );
    }
}

/// Two repos running the same tool get a progress row each, keyed by repo and tool, so the
/// second repo's count never overwrites the first's.
#[test]
fn tool_progress_is_keyed_by_repo_when_there_is_more_than_one() {
    let jobs = crate::jobs::JobStore::new();
    let id = jobs.create("audit", None);
    for (repo, found) in [("acme/one", 3usize), ("acme/two", 0)] {
        let key = crate::jobs::progress_tool_key(repo, "eslint", true);
        jobs.det_tool_running(&id, &key);
        jobs.det_tool_done(&id, &key, found);
    }
    let progress = jobs.det_progress(&id).unwrap();
    let rows: Vec<(&str, usize)> = progress
        .tools
        .iter()
        .map(|t| (t.tool.as_str(), t.findings))
        .collect();
    assert_eq!(rows, vec![("acme/one:eslint", 3), ("acme/two:eslint", 0)]);
    assert_eq!(progress.total, 2);
    assert_eq!(progress.done, 2);
    // One repo keeps the tool's own name.
    assert_eq!(
        crate::jobs::progress_tool_key("acme/one", "eslint", false),
        "eslint"
    );
}

/// #198: a preview tool that failed checked nothing, so the live view's deterministic panel shows
/// it as not checked, with the run's own coverage note as the reason, never as a finished tool
/// with zero findings. `CAMERATA_DISABLE_SEMGREP` forces the failure without the network.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_failed_preview_tool_reads_as_not_checked_on_the_panel() {
    let _env = camerata_test_env::EnvGuard::set(DISABLE_SEMGREP_ENV_VAR, "1");
    let rules = vec![rule_with(
        "SEC-NO-RAW-SQL-CONCAT-1",
        EnforcementKind::Mechanical,
        false,
        &[],
    )];
    let lookup = lookup_over(&rules);
    let dir = tempfile::tempdir().expect("tempdir");
    let tools = crate::pinned_tools::fixtures::FakeTools::new();
    let jobs = crate::jobs::JobStore::new();
    let job = jobs.create("scan", None);
    let (_findings, notes, _attempted) = run_scan_tools(
        "me/api",
        dir.path(),
        &[selected("SEC-NO-RAW-SQL-CONCAT-1")],
        &lookup,
        None,
        Some((&jobs, &job)),
        crate::client_lock::ClientTooling::INTERNAL,
        false,
        &tools.env,
    )
    .await
    .expect("no provisioning stop");
    let note = notes
        .iter()
        .find(|n| n.tool == "semgrep")
        .expect("the failure is disclosed");
    let progress = jobs.det_progress(&job).expect("the job has a panel");
    let row = progress
        .tools
        .iter()
        .find(|t| t.tool == "semgrep")
        .expect("semgrep has a row");
    assert_eq!(
        row.status,
        crate::jobs::det_status::NOT_CHECKED,
        "a failed tool is not a finished tool with zero findings: {row:?}"
    );
    assert_eq!(row.reason.as_deref(), Some(note.message.as_str()));
    assert_eq!(progress.done, progress.total, "it is not still pending");
}

/// #198: selected rules no tool here checks are a count of rules, and the panel must never read
/// that count as findings.
#[tokio::test]
async fn rules_with_no_tool_read_as_not_checked_on_the_panel() {
    let rules = vec![rule_with(
        "ACME-NO-TOOL-1",
        EnforcementKind::Mechanical,
        false,
        &[],
    )];
    let lookup = lookup_over(&rules);
    let dir = tempfile::tempdir().expect("tempdir");
    let tools = crate::pinned_tools::fixtures::FakeTools::new();
    let jobs = crate::jobs::JobStore::new();
    let job = jobs.create("scan", None);
    let (_findings, _notes, _attempted) = run_scan_tools(
        "me/api",
        dir.path(),
        &[selected("ACME-NO-TOOL-1")],
        &lookup,
        None,
        Some((&jobs, &job)),
        crate::client_lock::ClientTooling::INTERNAL,
        false,
        &tools.env,
    )
    .await
    .expect("no provisioning stop");
    let progress = jobs.det_progress(&job).expect("the job has a panel");
    let row = progress
        .tools
        .iter()
        .find(|t| t.tool == "unrouted")
        .expect("the unrouted rules have a row");
    assert_eq!(row.status, crate::jobs::det_status::NOT_CHECKED, "{row:?}");
    assert_eq!(
        row.findings, 0,
        "a count of rules is not a count of findings"
    );
    assert_eq!(
        row.reason.as_deref(),
        Some("1 selected rule with no tool here to check it")
    );
}
