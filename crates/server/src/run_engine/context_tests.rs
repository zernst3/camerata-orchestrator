#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #658: every governed run kind builds one [`RunContext`] carrying the parent run id, role,
//! brief, write scope, budget and transport; and the prepare step runs on its own from a context.
//!
//! The tests set the parent with `with_parent` themselves: they prove the context carries it, not
//! that a run sets it. No run sets a parent until the coordinator's `start_agent` (#664).

use std::path::{Path, PathBuf};

use super::*;
use crate::run::{RunKind, RunStore};

const RUN: &str = "run-7";
const PARENT: &str = "run-coordinator-1";
const UNIT: &str = "acme/api#7";
const MODEL: &str = "claude-opus-5";

fn worktree() -> PathBuf {
    PathBuf::from("/work/acme-api")
}

/// The project's clones: the unit's own worktree and one sibling repository.
fn project_clones() -> Vec<PathBuf> {
    vec![worktree(), PathBuf::from("/work/acme-web")]
}

/// The scope of a run that writes: jailed to its worktree, the sibling readable, the worktree
/// not listed twice.
fn jailed_scope() -> WriteScope {
    WriteScope {
        worktree: Some(worktree()),
        read_dirs: vec![PathBuf::from("/work/acme-web")],
    }
}

/// A project whose per-unit budget is 7 dollars (kept as the development run spend limit, in
/// cents), its limits as a run reads them.
fn limits_with_budget() -> camerata_api_types::limits::Limits {
    let projects = crate::project::ProjectStore::new();
    let project = projects
        .create("Acme", vec!["acme/api".to_string()])
        .unwrap();
    projects.update(&project.id, |p| {
        p.dev_run_spend_limit_cents = Some(700);
    });
    projects.get(&project.id).unwrap().limits().unwrap()
}

#[test]
fn the_development_run_builds_its_context_with_every_field() {
    let ctx = crate::dev_implement_run::implement_context(
        RUN,
        UNIT,
        "Implement story acme/api#7.".to_string(),
        MODEL,
        WriteScope::jailed_to(&worktree(), &project_clones()),
        RoleRules::Project {
            project: None,
            repo: "acme/api".to_string(),
            focus_rules: vec!["SEC-1".to_string()],
        },
    )
    .with_budget(RunBudget::from_limits(3, &limits_with_budget()))
    .with_transport(Transport::for_model(
        &crate::model_registry::ModelRegistry::new(),
        MODEL,
        crate::llm::ProjectBackend::Api,
    ))
    .with_parent(Some(PARENT.to_string()));

    assert_eq!(ctx.kind, GovernedRunKind::Implement);
    assert_eq!(ctx.run_id, RUN);
    assert_eq!(ctx.parent_run_id.as_deref(), Some(PARENT));
    assert_eq!(ctx.unit, UNIT);
    assert_eq!(ctx.role.name, "BrownfieldImplementer");
    match &ctx.role.rules {
        RoleRules::Project {
            repo, focus_rules, ..
        } => {
            assert_eq!(repo, "acme/api");
            assert_eq!(focus_rules, &vec!["SEC-1".to_string()]);
        }
        RoleRules::Corpus => panic!("the development run uses the project's selected rules"),
    }
    assert_eq!(ctx.brief, "Implement story acme/api#7.");
    assert_eq!(ctx.model, MODEL);
    assert_eq!(ctx.scope, jailed_scope());
    assert_eq!(
        ctx.budget,
        RunBudget {
            passes: 3,
            dollars: Some(7)
        }
    );
    assert_eq!(ctx.transport, Transport::Api);
}

#[test]
fn the_pr_resolve_run_builds_its_context_with_every_field() {
    let ctx = crate::pr_resolve_run::resolve_context(
        RUN,
        UNIT,
        "Resolve PR #7.".to_string(),
        MODEL,
        &worktree(),
        &project_clones(),
    )
    .with_parent(Some(PARENT.to_string()));

    assert_eq!(ctx.kind, GovernedRunKind::PrResolve);
    assert_eq!(ctx.run_id, RUN);
    assert_eq!(ctx.parent_run_id.as_deref(), Some(PARENT));
    assert_eq!(ctx.unit, UNIT);
    assert_eq!(ctx.role.name, "PrFeedbackResolver");
    assert!(matches!(ctx.role.rules, RoleRules::Corpus));
    assert_eq!(ctx.brief, "Resolve PR #7.");
    assert_eq!(ctx.scope, jailed_scope());
    assert_eq!(ctx.budget, RunBudget::single_pass());
    assert_eq!(ctx.transport, Transport::Cli);
}

#[test]
fn the_update_branch_run_builds_its_context_with_every_field() {
    let ctx = crate::update_branch_run::conflict_context(
        RUN,
        UNIT,
        "Resolve the merge conflicts.".to_string(),
        MODEL,
        &worktree(),
        &project_clones(),
    )
    .with_parent(Some(PARENT.to_string()));

    assert_eq!(ctx.kind, GovernedRunKind::UpdateBranch);
    assert_eq!(ctx.run_id, RUN);
    assert_eq!(ctx.parent_run_id.as_deref(), Some(PARENT));
    assert_eq!(ctx.unit, UNIT);
    assert_eq!(ctx.role.name, "ConflictResolver");
    assert!(matches!(ctx.role.rules, RoleRules::Corpus));
    assert_eq!(ctx.brief, "Resolve the merge conflicts.");
    assert_eq!(ctx.scope, jailed_scope());
    assert_eq!(ctx.budget, RunBudget::single_pass());
    assert_eq!(ctx.transport, Transport::Cli);
}

#[test]
fn the_investigation_run_builds_its_context_with_every_field() {
    let ctx = crate::investigation_run::investigation_context(
        RUN,
        UNIT,
        "Investigate story acme/api#7.".to_string(),
        MODEL,
        Some(worktree()),
        project_clones(),
    )
    .with_parent(Some(PARENT.to_string()));

    assert_eq!(ctx.kind, GovernedRunKind::Investigation);
    assert_eq!(ctx.run_id, RUN);
    assert_eq!(ctx.parent_run_id.as_deref(), Some(PARENT));
    assert_eq!(ctx.unit, UNIT);
    assert_eq!(ctx.role.name, "Investigator");
    assert!(matches!(ctx.role.rules, RoleRules::Corpus));
    assert_eq!(ctx.brief, "Investigate story acme/api#7.");
    // Every clone stays listed, as before #658: the driver drops the duplicate of its cwd.
    assert_eq!(
        ctx.scope,
        WriteScope {
            worktree: Some(worktree()),
            read_dirs: project_clones(),
        }
    );
    assert_eq!(ctx.budget, RunBudget::single_pass());
    assert_eq!(ctx.transport, Transport::Cli);
}

#[test]
fn a_run_the_operator_starts_has_no_parent_run() {
    let ctx =
        crate::pr_resolve_run::resolve_context(RUN, UNIT, String::new(), MODEL, &worktree(), &[]);
    assert_eq!(ctx.parent_run_id, None);
}

#[test]
fn the_transport_follows_the_project_backend_for_a_claude_model() {
    let registry = crate::model_registry::ModelRegistry::new();
    assert_eq!(
        Transport::for_model(&registry, MODEL, crate::llm::ProjectBackend::Cli),
        Transport::Cli
    );
    assert_eq!(
        Transport::for_model(&registry, MODEL, crate::llm::ProjectBackend::Api),
        Transport::Api
    );
}

#[test]
fn a_project_with_no_budget_gives_the_development_run_no_dollar_cap() {
    let projects = crate::project::ProjectStore::new();
    let project = projects
        .create("Acme", vec!["acme/api".to_string()])
        .unwrap();
    let limits = project.limits().unwrap();
    assert_eq!(
        RunBudget::from_limits(2, &limits),
        RunBudget {
            passes: 2,
            dollars: None
        }
    );
}

// ── the prepare step, on its own ────────────────────────────────────────────────

fn store_with_run() -> (RunStore, String) {
    let runs = RunStore::new();
    let run_id = runs.create(UNIT, "pr-resolve", RunKind::Watched);
    (runs, run_id)
}

#[tokio::test]
async fn prepare_without_a_gateway_binary_stops_before_any_session_is_made() {
    let (runs, run_id) = store_with_run();
    let ctx = crate::pr_resolve_run::resolve_context(
        &run_id,
        UNIT,
        String::new(),
        MODEL,
        &worktree(),
        &[],
    );
    let result = prepare_with_gateway(
        &ctx,
        &runs,
        Err(anyhow::anyhow!("no camerata-gateway here")),
    )
    .await;
    match result {
        Err(PrepareError::Gateway(e)) => assert_eq!(e.to_string(), "no camerata-gateway here"),
        Err(other) => panic!("expected the gateway refusal, got {other:?}"),
        Ok(_) => panic!("prepare made a session with no gateway binary"),
    }
}

#[tokio::test]
async fn prepare_builds_the_governed_role_and_a_session_jailed_to_the_worktree() {
    let (runs, run_id) = store_with_run();
    let dir = tempfile::tempdir().unwrap();
    let sibling = tempfile::tempdir().unwrap();
    let clones = vec![dir.path().to_path_buf(), sibling.path().to_path_buf()];
    let ctx = crate::pr_resolve_run::resolve_context(
        &run_id,
        UNIT,
        String::new(),
        MODEL,
        dir.path(),
        &clones,
    );

    let prepared = prepare_with_gateway(&ctx, &runs, Ok(PathBuf::from("/bin/camerata-gateway")))
        .await
        .expect("prepare runs with a context");

    assert_eq!(prepared.role.name, "PrFeedbackResolver");
    assert!(
        !prepared.role.rule_subset.is_empty(),
        "the role carries the enforced gate rules"
    );
    assert_eq!(
        prepared.rule_source, None,
        "a corpus role has no source line"
    );
    // The gate's write jail is the worktree; the sibling is readable through `--add-dir`.
    let config = std::fs::read_to_string(&prepared.session.mcp_config).unwrap();
    assert!(
        config.contains(&dir.path().display().to_string()),
        "the gateway config names the worktree as the write jail: {config}"
    );
    let args = prepared.session.driver.build_args(&prepared.role);
    let add_dirs: Vec<&String> = args
        .iter()
        .enumerate()
        .filter(|(i, _)| *i > 0 && args[i - 1] == "--add-dir")
        .map(|(_, a)| a)
        .collect();
    assert!(
        add_dirs
            .iter()
            .any(|a| Path::new(a.as_str()) == sibling.path()),
        "the sibling clone is readable: {args:?}"
    );
    for tool in ["Bash", "Write", "Edit", "MultiEdit", "NotebookEdit", "Task"] {
        let i = args.iter().position(|a| a == "--disallowedTools").unwrap();
        assert!(
            args[i + 1].split(' ').any(|t| t == tool),
            "{tool} stays disallowed"
        );
    }
}

#[tokio::test]
async fn prepare_reports_where_a_project_role_takes_its_rules_from() {
    let (runs, run_id) = store_with_run();
    let dir = tempfile::tempdir().unwrap();
    let ctx = crate::dev_implement_run::implement_context(
        &run_id,
        UNIT,
        String::new(),
        MODEL,
        WriteScope::jailed_to(dir.path(), &[]),
        RoleRules::Project {
            project: None,
            repo: "acme/api".to_string(),
            focus_rules: Vec::new(),
        },
    );

    let prepared = prepare_with_gateway(&ctx, &runs, Ok(PathBuf::from("/bin/camerata-gateway")))
        .await
        .expect("prepare runs with a context");

    assert_eq!(prepared.role.name, "BrownfieldImplementer");
    let line = prepared
        .rule_source
        .expect("a project role names its rules");
    assert!(
        line.starts_with("Layer-1 rule subset: this project has no rule selection"),
        "{line}"
    );
}

#[tokio::test]
async fn the_prepared_heartbeat_marks_the_run_active() {
    let (runs, run_id) = store_with_run();
    let dir = tempfile::tempdir().unwrap();
    let ctx = crate::pr_resolve_run::resolve_context(
        &run_id,
        UNIT,
        String::new(),
        MODEL,
        dir.path(),
        &[],
    );
    let prepared = prepare_with_gateway(&ctx, &runs, Ok(PathBuf::from("/bin/camerata-gateway")))
        .await
        .expect("prepare runs with a context");

    let before = runs.get(&run_id).unwrap().tracker.last_activity_ms();
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    (prepared.on_activity)();
    let after = runs.get(&run_id).unwrap().tracker.last_activity_ms();
    assert!(
        after > before,
        "the heartbeat moves last_activity_ms: {before} then {after}"
    );
}
