//! The light set on cloud builder branches (#1047), held to its promises by reading
//! `.github/workflows/ci.yml`:
//!
//! 1. A push to `claude/**` or `cloud/**` runs the light set: the personal path, test-ignore
//!    allowlist, format and clippy gates (no condition, as before), the `scope` job and the
//!    changed crates' tests when `scope` answered light.
//! 2. Every other job runs unless `scope` answered light. `scope` runs only for a push to a
//!    cloud builder branch, a `scope=light` dispatch on an agent branch (#1448) and a pull
//!    request push (#1529: opened, synchronize or reopened; the workflow takes no label event), so
//!    `feat/gate-*`, the integration branch, `main` and every hand run keep every job they ran
//!    before, and a `scope` that fails or cannot work out the changed set gives the full suite
//!    (fail closed).
//! 3. `govern` still needs every gate it needed before, and trusts a light answer only for a
//!    push to a cloud builder branch, an agent branch dispatch or a pull request's merge ref.
//! 4. Neither the commit message nor a `scope` output is pasted into a command.
//!
//! The decision itself (which crates, when full) is `scripts/ci-scope.sh`, tested by
//! `scripts/test-ci-scope.sh`. A new job in ci.yml must be placed in one of the lists below,
//! which is the point: whether it runs in the light set is a decision, not a default.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;

/// Run on every push, with no condition.
const LIGHT: [&str; 4] = ["paths", "ignores", "fmt", "clippy"];
/// The full suite's jobs that need `scope` and run unless it answered light.
const FULL_ONLY: [&str; 7] = [
    "self-measurement",
    "build",
    "clean-container",
    "doctests",
    "deny",
    "strict-frontier",
    "export-scale",
];
/// The jobs that run from the test archive, exactly when `build` passed.
const AFTER_BUILD: [&str; 3] = ["test", "test-long", "rehearsal"];
/// What `govern` needed before #1047. Every one of them still blocks the full suite.
const BLOCKING_BEFORE: [&str; 13] = [
    "paths",
    "ignores",
    "fmt",
    "clippy",
    "self-measurement",
    "build",
    "test",
    "test-long",
    "rehearsal",
    "verify-tests",
    "doctests",
    "deny",
    "clean-container",
];

const NOT_LIGHT: &str = "${{ !cancelled() && needs.scope.outputs.mode != 'light' }}";
const BUILD_PASSED: &str = "${{ !cancelled() && needs.build.result == 'success' }}";
/// `scope` runs for a push to a cloud builder branch, (#1448) for a workflow_dispatch on an
/// `agent/**` branch that asked for `scope=light`, or (#1529) for a pull request push (the
/// `pull_request` trigger takes only opened, synchronize and reopened, pinned below). Nothing else.
const SCOPE_IF: &str = "(github.event_name == 'push' && (startsWith(github.ref, \
     'refs/heads/claude/') || startsWith(github.ref, 'refs/heads/cloud/'))) || \
     (github.event_name == 'workflow_dispatch' && inputs.scope == 'light' && \
     startsWith(github.ref, 'refs/heads/agent/')) || (github.event_name == 'pull_request')";
/// The heavy informational jobs (#1448): they run only at the gate (feat/gate-*, main, a pull
/// request into main or a run asked for by hand), and never in the light set.
const HEAVY_JOBS: [&str; 3] = ["rehearsal", "export-scale", "strict-frontier"];
const HEAVY_TERMS: &str = "(startsWith(github.ref, 'refs/heads/feat/gate-') || \
     github.ref == 'refs/heads/main' || github.event_name == 'pull_request' || \
     github.event_name == 'workflow_dispatch')";

/// The `if:` a job must carry: its own condition, and for a heavy job the gate-only terms too.
fn expected_if(id: &str, base: &str) -> String {
    let inner = base
        .strip_prefix("${{ ")
        .and_then(|b| b.strip_suffix(" }}"))
        .expect("a condition in ${{ }}");
    if HEAVY_JOBS.contains(&id) {
        format!("${{{{ {inner} && {HEAVY_TERMS} }}}}")
    } else {
        base.to_string()
    }
}

fn workflow() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows/ci.yml");
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{} unreadable: {e}", path.display()))
}

/// Each job under `jobs:`: its id and its lines (the `  <id>:` line excluded).
fn jobs(text: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    let mut in_jobs = false;
    for line in text.lines() {
        if line == "jobs:" {
            in_jobs = true;
            continue;
        }
        if !in_jobs {
            continue;
        }
        let top = !line.is_empty() && !line.starts_with(' ') && !line.starts_with('#');
        if top {
            break;
        }
        let id = line
            .strip_prefix("  ")
            .filter(|rest| !rest.starts_with(' ') && !rest.starts_with('#'))
            .and_then(|rest| rest.strip_suffix(':'));
        match id {
            Some(id) => out.push((id.to_string(), Vec::new())),
            None => {
                if let Some((_, lines)) = out.last_mut() {
                    lines.push(line.to_string());
                }
            }
        }
    }
    out
}

/// The value of a job-level key (`    <key>: <value>`), if the job sets it.
fn job_key(lines: &[String], key: &str) -> Option<String> {
    let prefix = format!("    {key}:");
    lines
        .iter()
        .find_map(|l| l.strip_prefix(&prefix))
        .map(|v| v.trim().to_string())
}

fn job<'a>(all: &'a [(String, Vec<String>)], id: &str) -> &'a [String] {
    &all.iter()
        .find(|(j, _)| j == id)
        .unwrap_or_else(|| panic!("ci.yml has no `{id}` job"))
        .1
}

#[test]
fn every_job_is_in_the_light_set_or_runs_unless_scope_answered_light() {
    let text = workflow();
    let all = jobs(&text);
    let known: Vec<&str> = LIGHT
        .iter()
        .chain(&FULL_ONLY)
        .chain(&AFTER_BUILD)
        .chain(&["scope", "changed-crates", "verify-tests", "govern"])
        .copied()
        .collect();
    for (id, _) in &all {
        assert!(
            known.contains(&id.as_str()),
            "ci.yml job `{id}` is in no list of crates/test-env/tests/ci_light_set.rs: decide \
             whether it runs in the light set on cloud builder branches (#1047) and add it to \
             LIGHT or FULL_ONLY"
        );
    }
    for id in LIGHT {
        let lines = job(&all, id);
        assert_eq!(job_key(lines, "needs"), None, "`{id}` must start at once");
        assert_eq!(job_key(lines, "if"), None, "`{id}` must run on every push");
    }
    for id in FULL_ONLY {
        let lines = job(&all, id);
        assert_eq!(job_key(lines, "needs").as_deref(), Some("scope"), "`{id}`");
        assert_eq!(
            job_key(lines, "if").as_deref(),
            Some(expected_if(id, NOT_LIGHT).as_str()),
            "`{id}` must run unless scope answered light, so a skipped or failed scope gives \
             the full suite (a heavy job only at the gate)"
        );
    }
    for id in AFTER_BUILD {
        let lines = job(&all, id);
        assert_eq!(job_key(lines, "needs").as_deref(), Some("build"), "`{id}`");
        assert_eq!(
            job_key(lines, "if").as_deref(),
            Some(expected_if(id, BUILD_PASSED).as_str()),
            "`{id}`"
        );
    }
    assert_eq!(
        job_key(job(&all, "verify-tests"), "if").as_deref(),
        Some("always() && needs.build.result == 'success'")
    );
    let scope = job(&all, "scope");
    assert_eq!(job_key(scope, "needs"), None);
    assert_eq!(
        job_key(scope, "if").as_deref(),
        Some(SCOPE_IF),
        "scope may run only for a push to a cloud builder branch, a scope=light dispatch on \
         an agent branch or a pull request push"
    );
    assert!(
        scope.iter().any(|l| l.trim() == "fetch-depth: 0"),
        "scope needs the history to find the merge base"
    );
    let changed = job(&all, "changed-crates");
    assert_eq!(job_key(changed, "needs").as_deref(), Some("scope"));
    assert_eq!(
        job_key(changed, "if").as_deref(),
        Some("needs.scope.outputs.mode == 'light'")
    );
}

#[test]
fn govern_still_needs_every_gate_and_trusts_light_only_on_a_cloud_branch_push() {
    let text = workflow();
    let all = jobs(&text);
    let govern = job(&all, "govern");
    assert_eq!(job_key(govern, "if").as_deref(), Some("always()"));
    let needs = job_key(govern, "needs").unwrap();
    let needs: Vec<&str> = needs
        .trim_matches(|c| c == '[' || c == ']')
        .split(',')
        .map(str::trim)
        .collect();
    for id in BLOCKING_BEFORE.iter().chain(&["scope", "changed-crates"]) {
        assert!(needs.contains(id), "govern no longer needs `{id}`");
    }
    // The decision moved into scripts/ci-govern.sh (#1448): the job runs it and hands it the
    // results, the scope answer, the event and the ref, each through env.
    let body = govern.join("\n");
    for wanted in [
        "run: ./scripts/ci-govern.sh",
        "RESULTS: ${{ toJSON(needs) }}",
        "MODE: ${{ needs.scope.outputs.mode }}",
        "EVENT: ${{ github.event_name }}",
        "REF: ${{ github.ref }}",
    ] {
        assert!(body.contains(wanted), "govern's step lost: {wanted}");
    }
    let script_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ci-govern.sh");
    let script = fs::read_to_string(&script_path)
        .unwrap_or_else(|e| panic!("{} unreadable: {e}", script_path.display()));
    for wanted in [
        // light is trusted only on a cloud branch push, an agent branch dispatch or a pull
        // request's merge ref with a number (#1529)
        r#"if [ "$mode" = light ] && [ "$event" = push ]; then"#,
        "case \"$ref\" in refs/heads/claude/?* | refs/heads/cloud/?*) light=true ;; esac",
        r#"if [ "$mode" = light ] && [ "$event" = workflow_dispatch ]; then"#,
        "case \"$ref\" in refs/heads/agent/?*) light=true ;; esac",
        r#"if [ "$mode" = light ] && [ "$event" = pull_request ]; then"#,
        "    refs/pull/*/merge)",
        "case \"$number\" in '' | *[!0-9]*) ;; *) light=true ;; esac ;;",
        r#"blocking='["paths","ignores","fmt","clippy","scope","changed-crates"]'"#,
        r#"select(. != "scope" and . != "changed-crates")"#,
    ] {
        assert!(
            script.contains(wanted),
            "ci-govern.sh's check lost: {wanted}"
        );
    }
}

#[test]
fn gate_branches_main_and_pull_requests_into_main_keep_their_runs() {
    let text = workflow();
    let push = r#"    branches: [main, "feat/**", "fix/**", "test/**", "chore/**", "docs/**", "integrate/**", "refactor/**", "perf/**", "release/**", "cloud/**", "claude/**"]"#;
    assert!(text.lines().any(|l| l == push), "the push branches changed");
    let on: Vec<&str> = text
        .lines()
        .skip_while(|l| *l != "on:")
        .take_while(|l| !l.starts_with("concurrency:"))
        .collect();
    let pr = on.iter().position(|l| *l == "  pull_request:").unwrap();
    assert_eq!(on[pr + 1], "    branches: [main]");
    // #1529: a pull request push runs the light set, so the trigger takes no other activity. A
    // label in particular must start no run: every job would be skipped and govern would read it.
    assert_eq!(on[pr + 2], "    types: [opened, synchronize, reopened]");
    assert!(
        on.contains(&"  workflow_dispatch:"),
        "the full suite on demand needs workflow_dispatch"
    );
    assert!(text.lines().any(|l| l
        == "  cancel-in-progress: ${{ !startsWith(github.ref, 'refs/heads/feat/gate-') && \
            github.ref != 'refs/heads/feat/audit-report-export' && github.ref != 'refs/heads/main' }}"));
}

#[test]
fn no_commit_message_or_scope_output_is_pasted_into_a_command() {
    let text = workflow();
    let mut run_indent: Option<usize> = None;
    for (n, line) in text.lines().enumerate() {
        let indent = line.len() - line.trim_start().len();
        if let Some(at) = run_indent {
            if !line.trim().is_empty() && indent <= at {
                run_indent = None;
            }
        }
        let key = line.trim_start().trim_start_matches("- ");
        let starts_run = key.starts_with("run:");
        if run_indent.is_some() || starts_run {
            for unsafe_text in ["head_commit", "needs.scope.outputs", "github.event."] {
                assert!(
                    !(line.contains("${{") && line.contains(unsafe_text)),
                    "ci.yml:{}: `{unsafe_text}` is pasted into a command; pass it through env",
                    n + 1
                );
            }
        }
        if starts_run {
            run_indent = Some(indent + (line.trim_start().len() - key.len()));
        }
        // A step NAME is not a command, but the review gate reads the crate count from it
        // (#1448): the one expression a name may hold is that count, which `ci-scope.sh` writes
        // as digits only (pinned below). Any other expression in a name is refused.
        if key.starts_with("name:") && line.contains("${{") {
            let rest = line.replace("${{ needs.scope.outputs.count }}", "");
            for unsafe_text in ["head_commit", "needs.scope.outputs", "github.event."] {
                assert!(
                    !(rest.contains("${{") && rest.contains(unsafe_text)),
                    "ci.yml:{}: a step name holds `{unsafe_text}` (only the crate count may be there)",
                    n + 1
                );
            }
        }
    }
    let scope_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ci-scope.sh");
    let scope = fs::read_to_string(&scope_path)
        .unwrap_or_else(|e| panic!("{} unreadable: {e}", scope_path.display()));
    assert!(
        scope.contains(r#"count="$(printf '%s\n' $2 | wc -l | tr -d ' ')""#),
        "the crate count in a step name must stay digits only (wc -l with the spaces removed)"
    );
    assert!(
        text.contains("COUNT: ${{ needs.scope.outputs.count }}"),
        "the count step passes the crate count to its command through env"
    );
    assert!(
        text.contains("CI_SCOPE_MESSAGE: ${{ github.event.head_commit.message }}"),
        "the scope step reads the commit message from its environment"
    );
}
