//! The light set on cloud builder branches (#1047), held to its promises by reading
//! `.github/workflows/ci.yml`:
//!
//! 1. A push to `claude/**` or `cloud/**` runs the light set: the personal path, test-ignore
//!    allowlist, format and clippy gates (no condition, as before), the `scope` job and the
//!    changed crates' tests when `scope` answered light.
//! 2. Every other job runs unless `scope` answered light. `scope` runs only for a push to a
//!    cloud builder branch, so `feat/gate-*`, the integration branch, `main` and pull requests
//!    into `main` run every job they ran before, and a `scope` that fails or cannot work out
//!    the changed set gives the full suite (fail closed).
//! 3. `govern` still needs every gate it needed before, and trusts a light answer only for a
//!    push to a cloud builder branch.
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
const CLOUD_PUSH: &str = "github.event_name == 'push' && (startsWith(github.ref, \
     'refs/heads/claude/') || startsWith(github.ref, 'refs/heads/cloud/'))";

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
            Some(NOT_LIGHT),
            "`{id}` must run unless scope answered light, so a skipped or failed scope gives \
             the full suite"
        );
    }
    for id in AFTER_BUILD {
        let lines = job(&all, id);
        assert_eq!(job_key(lines, "needs").as_deref(), Some("build"), "`{id}`");
        assert_eq!(
            job_key(lines, "if").as_deref(),
            Some(BUILD_PASSED),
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
        Some(CLOUD_PUSH),
        "scope may run only for a push to a cloud builder branch"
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
    let body = govern.join("\n");
    for wanted in [
        r#"if [ "$MODE" = light ] && [ "$EVENT" = push ]; then"#,
        "case \"$REF\" in refs/heads/claude/?* | refs/heads/cloud/?*) light=true ;; esac",
        r#"blocking='["paths","ignores","fmt","clippy","scope","changed-crates"]'"#,
        r#"select(. != "scope" and . != "changed-crates")"#,
    ] {
        assert!(body.contains(wanted), "govern's check lost: {wanted}");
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
    }
    assert!(
        text.contains("CI_SCOPE_MESSAGE: ${{ github.event.head_commit.message }}"),
        "the scope step reads the commit message from its environment"
    );
}
