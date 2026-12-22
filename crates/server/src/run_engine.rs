//! One governed run engine (#658).
//!
//! A governed run is one agent working on a unit of work under the gate. There are four kinds:
//! the development run ([`crate::dev_implement_run`]), the PR-resolve run
//! ([`crate::pr_resolve_run`]), the update-branch run's conflict resolver
//! ([`crate::update_branch_run`]) and the investigation run ([`crate::investigation_run`]).
//!
//! Each kind builds one [`RunContext`]: the unit, the parent run, the role, the brief, the write
//! scope, the budget and the transport. The engine's steps take that context instead of a long
//! argument list. The first step, [`prepare`], is the setup every kind used to copy: find the
//! gateway binary, build the governed role, prepare the gated session jailed to the write scope
//! and wire the run's heartbeat. All four kinds call it.
//!
//! The development run's later steps (agent loop, checks, review, local commit) still live in
//! [`crate::dev_implement_run::execute_dev_implement_run`]; they move here as steps on the same
//! context in the second branch of #658. The checks step is where #659 plugs in the container
//! check runner (#671): today that run calls `camerata_checks::runner_for_worktree` inside its
//! bounce loop.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use camerata_agent::{prepare_session, HeartbeatFn, SessionError, SessionSpawn};
use camerata_core::Role;
use camerata_fleet::{governed_role, locate_gateway_bin};

use crate::run::RunStore;

/// Which governed run a [`RunContext`] belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GovernedRunKind {
    /// The development run: implements a unit in its worktree, then the server commits.
    Implement,
    /// Resolves a pull request's review comments and failing checks, then the server commits.
    PrResolve,
    /// Resolves the conflicts a merge into the unit's branch left, then the server commits.
    UpdateBranch,
    /// Reads the repositories and records an investigation note. Writes nothing.
    Investigation,
}

/// How a run's agent reaches its model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Transport {
    /// The `claude` command line, on the operator's subscription.
    Cli,
    /// A model API (the Anthropic API or OpenRouter), in process.
    Api,
}

impl Transport {
    /// The transport the development run's driver uses for `model` on a project whose backend is
    /// `backend`. This is the choice `build_agent_driver_with` makes: an OpenRouter model always
    /// runs on its API; a Claude model follows the project's backend. The driver build stays the
    /// authority: a backend that cannot run (an API backend with no key) is refused there.
    pub(crate) fn for_model(
        registry: &crate::model_registry::ModelRegistry,
        model: &str,
        backend: crate::llm::ProjectBackend,
    ) -> Self {
        let provider = registry
            .all_entries()
            .into_iter()
            .find(|e| e.id == model)
            .map(|e| e.provider);
        if provider.as_deref() == Some("openrouter") {
            return Transport::Api;
        }
        match backend {
            crate::llm::ProjectBackend::Api => Transport::Api,
            crate::llm::ProjectBackend::Cli => Transport::Cli,
        }
    }
}

/// Where a run's governed role takes its Layer-1 rule subset from.
#[derive(Debug, Clone)]
pub(crate) enum RoleRules {
    /// The built-in corpus subset plus every enforced gate rule
    /// (`camerata_fleet::governed_role`).
    Corpus,
    /// The project's selected rules that apply to `repo`, the unit's own focus rules and every
    /// enforced gate rule (`crate::governed_rules::project_governed_role`). `project` is `None` for
    /// a run with no project, which falls back to the corpus subset. Boxed: a project is large.
    Project {
        project: Option<Box<crate::project::Project>>,
        repo: String,
        focus_rules: Vec<String>,
    },
}

/// The governed role a run's agent plays: its name and where its rules come from.
#[derive(Debug, Clone)]
pub(crate) struct RunRole {
    pub(crate) name: &'static str,
    pub(crate) rules: RoleRules,
}

/// What a run's agent may write and read. `worktree` is the write jail (and the agent's working
/// directory); `read_dirs` are the other repositories it may read but not write.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct WriteScope {
    pub(crate) worktree: Option<PathBuf>,
    pub(crate) read_dirs: Vec<PathBuf>,
}

impl WriteScope {
    /// Writes jailed to `worktree`; `read_dirs` without the worktree itself (so it is not added
    /// twice). The scope of the three runs that write: development, PR-resolve and update-branch.
    pub(crate) fn jailed_to(worktree: &Path, read_dirs: &[PathBuf]) -> Self {
        Self {
            worktree: Some(worktree.to_path_buf()),
            read_dirs: read_dirs
                .iter()
                .filter(|d| d.as_path() != worktree)
                .cloned()
                .collect(),
        }
    }

    /// `worktree` (when there is one) and `read_dirs` exactly as given. The investigation run's
    /// scope: the primary clone, when local, plus every clone of the project (the driver drops
    /// the duplicate).
    pub(crate) fn as_given(worktree: Option<PathBuf>, read_dirs: Vec<PathBuf>) -> Self {
        Self {
            worktree,
            read_dirs,
        }
    }
}

/// How much a run may spend: `passes` is how many times the agent may run (the bounce-and-revise
/// ceiling); `dollars` is the project's per-unit budget, when one is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RunBudget {
    pub(crate) passes: usize,
    pub(crate) dollars: Option<u64>,
}

impl RunBudget {
    /// One agent pass and no budget of its own: the PR-resolve, update-branch and investigation
    /// runs, which have no bounce loop and do not read the project's limits.
    pub(crate) fn single_pass() -> Self {
        Self {
            passes: 1,
            dollars: None,
        }
    }

    /// `passes` agent passes and the per-unit budget from the project's `limits`, read at the
    /// run's start (#673): the development run.
    pub(crate) fn from_limits(passes: usize, limits: &camerata_api_types::limits::Limits) -> Self {
        Self {
            passes,
            dollars: limits.per_unit_budget_dollars(),
        }
    }
}

/// Everything a governed run's steps need to know about the run, built once by each run kind.
#[derive(Debug, Clone)]
pub(crate) struct RunContext {
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "read by the run record (#660) and the console rows (#667)"
        )
    )]
    pub(crate) kind: GovernedRunKind,
    pub(crate) run_id: String,
    /// The run that started this one. `None` for a run the operator started; set by the
    /// coordinator's `start_agent` (#664) and saved with the run record (#660).
    pub(crate) parent_run_id: Option<String>,
    /// The unit of work (its story id).
    pub(crate) unit: String,
    pub(crate) role: RunRole,
    /// The task the agent is handed on its first pass.
    pub(crate) brief: String,
    /// The model id the agent runs on (empty lets the command line pick its default).
    pub(crate) model: String,
    pub(crate) scope: WriteScope,
    pub(crate) budget: RunBudget,
    pub(crate) transport: Transport,
}

impl RunContext {
    /// A context with no parent run, one pass and the command line transport. Each run kind
    /// changes what differs with the `with_*` methods.
    pub(crate) fn new(
        kind: GovernedRunKind,
        run_id: &str,
        unit: &str,
        role: RunRole,
        brief: String,
        model: &str,
        scope: WriteScope,
    ) -> Self {
        Self {
            kind,
            run_id: run_id.to_string(),
            parent_run_id: None,
            unit: unit.to_string(),
            role,
            brief,
            model: model.to_string(),
            scope,
            budget: RunBudget::single_pass(),
            transport: Transport::Cli,
        }
    }

    /// The run that started this one; the coordinator's `start_agent` (#664) calls it.
    #[cfg_attr(not(test), expect(dead_code, reason = "called by start_agent (#664)"))]
    pub(crate) fn with_parent(mut self, parent_run_id: Option<String>) -> Self {
        self.parent_run_id = parent_run_id;
        self
    }

    pub(crate) fn with_budget(mut self, budget: RunBudget) -> Self {
        self.budget = budget;
        self
    }

    pub(crate) fn with_transport(mut self, transport: Transport) -> Self {
        self.transport = transport;
        self
    }
}

/// What [`prepare`] hands back: the governed role, the gated session and the run's heartbeat.
pub(crate) struct Prepared {
    pub(crate) role: Role,
    /// One line naming where the role's rule subset came from, for the run's events. Only a
    /// [`RoleRules::Project`] role has one.
    pub(crate) rule_source: Option<String>,
    /// The gated session: its command line driver is jailed to the scope's worktree. Its temp
    /// directory is removed when this is dropped.
    pub(crate) session: SessionSpawn,
    /// Keeps the run's `last_activity_ms` fresh while the agent works (LIFECYCLE-7).
    pub(crate) on_activity: HeartbeatFn,
}

/// Why [`prepare`] stopped. Each run kind words the failure in its own sentence.
#[derive(Debug)]
pub(crate) enum PrepareError {
    /// The `camerata-gateway` binary was not found.
    Gateway(anyhow::Error),
    /// The governed role could not be built (the corpus did not load).
    Role(anyhow::Error),
    /// The gated session could not be written. `rule_source` is the role's source line, which
    /// the development run reports before the failure.
    Session {
        rule_source: Option<String>,
        error: SessionError,
    },
}

impl PrepareError {
    /// The sentence a run that writes fails with, naming its agent (`implementer` or
    /// `resolver`). The development, PR-resolve and update-branch runs use it; the investigation
    /// run words its own.
    pub(crate) fn sentence(&self, agent: &str) -> String {
        match self {
            PrepareError::Gateway(e) => format!("gateway binary missing: {e}"),
            PrepareError::Role(e) => format!("could not build the governed {agent} role: {e}"),
            PrepareError::Session { error, .. } => {
                format!("could not prepare the {agent} session: {error}")
            }
        }
    }
}

/// The prepare step every governed run kind shares: find the gateway binary, build the governed
/// role, prepare the gated session jailed to `ctx.scope` and wire the run's heartbeat.
pub(crate) async fn prepare(ctx: &RunContext, runs: &RunStore) -> Result<Prepared, PrepareError> {
    #[cfg(test)]
    if let Some(gateway) = test_gateway::get() {
        return prepare_with_gateway(ctx, runs, Ok(gateway)).await;
    }
    prepare_with_gateway(ctx, runs, locate_gateway_bin()).await
}

/// Test seam of [`prepare`]: a whole run driven by a scripted agent never starts the gateway, so
/// it needs a path and not the built binary. Thread-local, like `workspace::test_seams`.
#[cfg(test)]
pub(crate) mod test_gateway {
    use std::cell::RefCell;
    use std::path::PathBuf;

    thread_local! {
        static GATEWAY: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }

    pub(super) fn get() -> Option<PathBuf> {
        GATEWAY.with(|g| g.borrow().clone())
    }

    /// Hand this thread's runs `path` as the gateway binary until the guard drops.
    pub(crate) fn use_path(path: PathBuf) -> Guard {
        GATEWAY.with(|g| *g.borrow_mut() = Some(path));
        Guard
    }

    pub(crate) struct Guard;

    impl Drop for Guard {
        fn drop(&mut self) {
            GATEWAY.with(|g| *g.borrow_mut() = None);
        }
    }
}

/// [`prepare`] with the gateway binary already located, so a test can hand it a path.
pub(crate) async fn prepare_with_gateway(
    ctx: &RunContext,
    runs: &RunStore,
    gateway_bin: anyhow::Result<PathBuf>,
) -> Result<Prepared, PrepareError> {
    let gateway_bin = gateway_bin.map_err(PrepareError::Gateway)?;
    let (role, rule_source) = build_role(&ctx.role).await.map_err(PrepareError::Role)?;
    let session = prepare_session(
        &gateway_bin,
        &role,
        ctx.scope.worktree.as_deref(),
        &ctx.scope.read_dirs,
        None,
    )
    .map_err(|error| PrepareError::Session {
        rule_source: rule_source.clone(),
        error,
    })?;
    Ok(Prepared {
        role,
        rule_source,
        session,
        on_activity: heartbeat(runs, &ctx.run_id),
    })
}

/// Build the governed role: the same tool gate for every kind (gated tools only; `Task`, `Write`,
/// `Bash`, `Edit`, `MultiEdit` and `NotebookEdit` disallowed), with the rule subset `rules` names.
async fn build_role(role: &RunRole) -> anyhow::Result<(Role, Option<String>)> {
    match &role.rules {
        RoleRules::Corpus => Ok((governed_role(role.name).await?, None)),
        RoleRules::Project {
            project,
            repo,
            focus_rules,
        } => {
            let (built, source) = crate::governed_rules::project_governed_role(
                role.name,
                project.as_deref(),
                Some(repo.as_str()),
                focus_rules,
            )
            .await?;
            let line = source.describe(built.rule_subset.len());
            Ok((built, Some(line)))
        }
    }
}

/// The run's activity heartbeat: each call marks the run as active now.
fn heartbeat(runs: &RunStore, run_id: &str) -> HeartbeatFn {
    let runs = runs.clone();
    let run_id = run_id.to_string();
    Arc::new(move || runs.touch_activity(&run_id, None))
}

#[cfg(test)]
#[path = "run_engine/context_tests.rs"]
mod context_tests;

#[cfg(test)]
#[path = "run_engine/shared_prepare_tests.rs"]
mod shared_prepare_tests;
