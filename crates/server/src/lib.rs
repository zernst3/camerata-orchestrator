//! camerata-server: the Axum BFF the Dioxus cockpit talks to.
//!
//! This is the seam that turns the in-process monolith into a cloud-hostable
//! system: every UI-facing contract is an HTTP endpoint here, so the same server
//! runs locally behind the desktop shell today and in the cloud later. The UI
//! stops calling the backend crates directly and calls this instead.
//!
//! HISTORICAL NOTE, corrected 2026-10-11: this header used to describe a "Phase 1"
//! read-only router (`GET /api/health` / `/api/rules` / `/api/stories`) and promise
//! execution endpoints "in later phases". Those phases landed long ago. The crate is
//! now the composition root for most of the backend, and the module list below is the
//! accurate map. The subsystems a reader most often comes here for:
//!
//! - **The inspection pipeline.** [`onboard`] (deterministic floor, stack detection,
//!   rule proposal, the `Finding` / `ScanReport` / `SealedReport` data model),
//!   [`ai_audit`] (the semantic/LLM tier, the alternatives pass, the finding-kind
//!   assignment passes), [`scan_tools`] (the external-tool preview tier),
//!   [`dep_audit`], `mechanical_gate` (private) and [`suppression`].
//! - **The client deliverable.** [`report_export`] builds the PDF's JSON and owns the
//!   severity choke-point; [`xlsx_export`] builds the kind-partitioned workbook and
//!   `json/inspection.json`. Both take `&onboard::SealedReport`, never `&ScanReport`, so the
//!   row set cannot be mutated after sealing. See `docs/TECHNICAL.md` section 6a.
//! - **Self-measurement.** [`scan_ledger`] records what actually ran;
//!   [`integrity_gate`] turns that into a verdict with an exit code. See
//!   `docs/TECHNICAL.md` section 6b.
//! - **The governed dev loop.** [`uow`], [`dev_implement_run`] (which owns the
//!   cross-agent integration gate bundle), [`jobs`], [`test_tamper`],
//!   [`enforcement_ledger`].
//!
//! Every UI-facing contract is still an HTTP endpoint registered in this module's
//! router, which is the property the first paragraph above describes and which has
//! not changed.

// Forging a `release_gate::ReleaseAssembly` without its private field takes `unsafe`
// (`mem::zeroed`, `transmute`). The workspace lint table forbids it too; saying it here keeps the
// rule in the crate's own source (#281).
#![forbid(unsafe_code)]

// The unit tests share the made-up project of the integration tests, which names this crate as any
// other crate does.
#[cfg(test)]
extern crate self as camerata_server;

mod accept_options;
pub mod add_by_url;
pub mod ai_audit;
pub mod api_agent_driver;
pub mod app_database;
pub mod app_dirs;
pub mod app_server;
pub mod arm;
pub mod auto_fire;
pub mod body_limit;
mod chat_cache;
mod chat_finding;
mod chat_lookup;
mod chat_review_context;
mod chat_words;
pub mod checkpoint;
pub mod checks;
pub mod choice_rules;
pub mod clarify;
pub mod clarify_resume;
pub mod client_delivery;
pub mod client_lock;
pub mod client_provenance;
pub mod client_run_hold;
pub mod client_source;
pub mod client_suppressions;
pub mod client_text;
pub mod connections;
/// H5: the three-pass consensus option (off by default).
pub mod consensus;
pub mod conventions;
mod corpus_freshness;
pub mod crash_text;
/// `POST /api/apps` (Part 2 of the Rust-fullstack scaffolder): drives
/// `camerata-scaffold`, creates + pushes the GitHub repo, and registers the
/// resulting Camerata project. See the module doc comment for the full flow.
pub mod create_app;
pub mod csv_cell;
mod data_folder_id;
pub mod decisions;
pub mod decompose;
pub mod dep_audit;
pub mod diagnostic_bundle;
pub mod draft;
mod draft_rules;
pub mod earlier_export;
pub mod edits;
pub mod enforcement_ledger;
pub mod engine_check;
pub mod escalation;
pub mod eval;
pub mod evidence;
pub(crate) mod export_rules;
pub mod feature_flags;
pub mod feature_gate;
pub(crate) mod files_in_notes;
pub mod finding_status;
pub mod fix;
pub mod fix_record_agreement;
#[cfg(test)]
pub(crate) mod fix_verification_fixture;
pub mod fix_verification_start;
pub mod fix_work_counts;
pub mod follow_reviewers;
pub mod framework_items;
pub mod framework_refs;
pub mod github_issues;
mod governed_push;
mod governed_rules;
pub mod grounding;
pub mod inspection_history;
pub mod inspections;
pub mod investigation_run;
pub mod jobs;
pub(crate) mod kept_review;
pub mod key_values;
// `lifecycle` (UowStage state machine + transitions) is now the framework-agnostic
// `camerata_app_core::lifecycle` (RUST-HEADLESS-CORE-1); re-exported so `crate::lifecycle::*` call
// sites (uow, lib) are unchanged.
pub use camerata_app_core::lifecycle;
pub mod cost_cap;
pub mod cost_checkpoint;
pub mod failure_report;
pub mod rewrite_advisory;
/// Where every Anthropic API call is sent and the test rig's dead address for it (#887).
pub use camerata_llm::api_base;
/// The cli backend's Claude Code version pre-flight, for callers of the server.
pub use camerata_llm::claude_version;
/// The failure classes and typed transport failure, re-exported for callers of the server.
pub use camerata_llm::failure;
pub mod dev_implement_run;
/// Re-export of the efficiency switches, relocated to `camerata-api-types::efficiency` so the
/// server's run controls and the cockpit estimate read the same setting through one parser.
pub mod efficiency {
    pub use camerata_api_types::efficiency::{EfficiencyConfig, EFFICIENCY_ENV};
}
pub(crate) mod client_wording;
pub(crate) mod heading_rule;
pub mod live_fleet;
pub mod llm;
pub mod machine_files;
pub mod more_ends;
/// Files that belong together through the name of an event, a queue, a job or an address.
pub mod name_links;
mod native_units;
pub mod network_wait;
pub mod note_only;
pub mod notify;
pub mod onboard;
mod one_speaker;
pub mod operator_stop;
/// `POST /api/orchestrator/message` — the architect-orchestrator's first
/// functional turn (real LLM + real governed execution seam). See the module doc.
pub mod orchestrator_message;
pub mod ownership;
pub mod parked_rules;
pub mod pinned_tools;
pub mod pr;
pub mod pr_resolve_run;
pub mod preflight;
pub mod project;
pub mod project_inspections;
/// Delimiting client content for a model with a per-run random token (prompt-injection defense).
pub mod prompt_frame;
pub mod provider;
pub(crate) mod rated_text;
pub mod reconcile;
pub mod reinspection;
/// Inspection findings become units of work (roadmap 2c): the plan and create routes, the
/// implementer's findings grounding and the delta retest evidence.
pub mod remediation;
/// PDF audit-report export (brownfield audit hardening Pass B): `AuditReportJson` +
/// `build_report_json` (pure serializer) + `compile_pdf` (Typst compile). See the
/// module doc comment and `docs/design/2026-07-23_brownfield-audit-report.md`.
pub mod remediation_plan;
/// H5: compare two runs of the same scan (`camerata repeatability`, the consensus option).
pub mod repeatability;
pub mod repo_path_rule;
pub mod report_export;
mod request_origin;
pub mod review_agent;
/// The review tree's cross-run site matching (`match_runs`); the stable site key it matches on is
/// `camerata_api_types::site_key`.
pub mod review_tree;
pub mod review_view;
pub mod routine;
pub mod run;
pub mod run_clock;
pub(crate) mod run_engine;
pub mod run_health;
pub mod run_import;
pub mod run_options;
pub mod run_plan;
pub mod run_store;
mod run_target;
pub mod runtime_audit;
pub(crate) mod saved_words;
pub mod scan_cache;
mod scan_cli_version;
pub mod scan_mirror;
pub mod scan_routing;
pub mod scan_tools;
pub mod schedule_facts;
pub mod schedule_history;
pub mod scheduler_entry;
pub mod schedules;
pub mod scope_registration;
pub mod seed;
pub mod served_inspection;
pub mod session_lists;
pub mod severity_bounds;
pub mod stage_models;
pub mod stage_telemetry;
pub mod stall_sweep;
pub(crate) mod stamped;
pub mod stop_hook;
#[cfg(any(test, feature = "test-support"))]
pub mod test_defects;
/// Fixtures other crates' tests share: the re-inspection sample repository (#426).
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
/// Excel workbook export (product-export, Pass C): `build_workbook`, the Excel sibling of
/// `report_export::build_report_json`. See the module doc comment and
/// `docs/design/2026-07-27_product-export.md`.
pub mod xlsx_export;
// `schedule` (routine string parsing + is_due/next_fire) is now the framework-agnostic
// `camerata_app_core::schedule` (RUST-HEADLESS-CORE-1); re-exported so `crate::schedule::*` call
// sites (auto_fire, lib) are unchanged.
pub use camerata_app_core::schedule;
/// Layer-3 CI workflow generator — produces `.github/workflows/camerata-gates.yml`
/// from the built-in language gate commands + manifest checks. See
/// `docs/decisions/2026-06-22_check_manifest_single_source_of_truth.md`.
pub mod credentials;
pub mod dep_scope;
pub mod dep_upgrade_groups;
/// A10: a finding the engine throws out is kept, marked and left out of the client export, never
/// deleted. See the module doc comment.
pub mod engine_discard;
pub mod export_progress;
pub mod export_recheck;
/// D3: the standard JavaScript, Web and Node API names and the ESLint rule names a fix may use
/// without them being in the finding's evidence.
pub(crate) mod fix_standard_names;
/// W6 / I2: the PRE-FLIGHT INTEGRITY GATE — turns the `scan_ledger` summary a human used to
/// eyeball into a verdict with an exit code, so a silently degraded scan is caught before a
/// graded run is paid for rather than after. See the module doc comment.
pub mod integrity_gate;
/// D1: the content test for a junk model finding (placeholder text, no evidence, a discard
/// verdict in its own explanation), shared by scan parsing, the post-calibration filter and the
/// release gate. See the module doc comment.
pub mod junk_finding;
/// W1 item 4: corpus-level build gate — every rule declaring `enforcement = "mechanical"`
/// must resolve to a real wired detector. See the module doc comment.
mod mechanical_gate;
pub mod model_profile_cascade;
pub mod model_registry;
pub mod model_tier;
/// M4: wording problems recorded as review flags on the row (one list in one capture), never as a
/// failure that locks a run or an export. See the module doc comment.
pub mod possible_duplicate;
pub mod possible_false_positive;
pub mod provider_policy;
pub mod rate_limit;
pub mod release_gate;
pub mod review_flags;
pub mod rule_fit;
/// W1: the pipeline-integrity ledger — per-rule "did it actually run" tracking and
/// per-stage row-accounting, so a rule that never ran can never be reported as
/// "verified clean" and a row that vanishes between pipeline stages can never go
/// unnoticed. See the module doc comment and the hardening-cycle notes for the defects this closes.
pub mod scan_ledger;
pub mod settings;
pub mod story_docs_gate;
pub mod suppression;
pub mod terminal;
/// Real-git fixtures shared by unit and integration tests; nothing in the product calls it.
#[doc(hidden)]
pub mod test_git;
pub mod test_tamper;
/// The external tools of an inspection, run before the AI review and joined after it.
pub mod tool_phase;
pub mod tool_provisioning;
mod tool_row_groups;
pub use tool_row_groups::settle_tool_causes;
/// The step that follows open questions to the code that supplies the value.
pub mod trace_questions;
pub mod transcript;
pub mod two_ends;
pub mod uow;
pub mod update_branch_run;
pub mod usage_ledger;
/// GAP-2: the shared commit / PR / branch chokepoint gate. Every server-side VCS action
/// funnels through `vcs_choke` so a project's configured process rules are actually enforced
/// (HARD-BLOCK on violation), not merely configurable via the bypass endpoint.
pub mod vcs_choke;
pub(crate) mod version_defaults;
pub mod vuln_intel;
pub mod warm_schedule;
pub mod workflow_gen;
pub mod workitems;
pub mod workspace;

mod routes;
pub mod row_chats;
pub use routes::*;

use camerata_api_types::package_paths::{
    self, ALL_FINDINGS_CSV, ALL_FINDINGS_JSON, CSV_DIR, DECISIONS_JSON, INSPECTION_JSON, JSON_DIR,
    MANIFEST_JSON, README_TXT, TICKETS_CSV,
};
use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Serialize;

use camerata_gateway::RULE_REGISTRY;
use camerata_worktracker::{CanonicalStory, ExternalRef, InMemoryStoryStore, StoryStore};

use crate::clarify::{AnswerReq, Clarification, ClarificationStore, PostClarifyReq};
use crate::decompose::{to_story, DecompositionStore, Practice, ProposedChild};
use crate::orchestrator_message::orchestrator_message;
use crate::provider::ProviderHandle;
use crate::routine::{CreateRoutineReq, Routine, RoutineStore, SetEnabledReq};
use crate::run::{live_mode_enabled, run_provenance, Run, RunProvenance, RunStore};

/// Shared server state. Holds the backend contracts behind trait objects so the
/// in-memory impls used now can be swapped for persistent / cloud impls later
/// without touching the handlers.
#[derive(Clone)]
pub struct AppState {
    stories: Arc<dyn StoryStore>,
    runs: RunStore,
    clarifications: ClarificationStore,
    /// Phase 3b: persisted resume contexts for runs paused on a clarification, keyed by
    /// the clarification id. When a gated agent asks a question the run parks at
    /// `AwaitingClarification` and the context to re-spawn it is stored here; the answer
    /// endpoint consumes it to resume. Persisted alongside the clarify store so a pause
    /// point survives a restart.
    clarify_resume: crate::clarify_resume::ClarifyResumeStore,
    provider: crate::provider::ProviderCell,
    decompositions: DecompositionStore,
    routines: RoutineStore,
    notifications: crate::notify::NotificationStore,
    projects: crate::project::ProjectStore,
    settings: crate::settings::SettingsStore,
    transcripts: crate::transcript::TranscriptStore,
    jobs: crate::jobs::JobStore,
    draft: crate::draft::DraftStore,
    uow: crate::uow::UowStore,
    escalations: crate::escalation::EscalationStore,
    /// Persisted, resumable checkpoints for governed dev runs paused on a review-needed denial.
    checkpoints: crate::checkpoint::CheckpointStore,
    /// Per-project incremental-scan cache (file fingerprints + last AI findings) so a
    /// re-scan only pays the AI bill for files that changed. Best-effort; losing it just
    /// means the next scan is a full scan.
    scan_cache: crate::scan_cache::ScanCacheStore,
    /// Persisted per-inspection entries (the sealed report plus its provenance), one file per
    /// project. The durable twin of `last_scan`: written whenever a scan completes, read back
    /// by [`AppState::get_last_scan`] when the in-memory map is empty (after a restart), and the
    /// ONLY source the exports and the review screen have once client source is deleted.
    inspections: crate::inspections::InspectionStore,
    /// The reviewer's decisions on sites, one file per project beside the inspections. Never
    /// part of the sealed report; see [`crate::decisions`].
    decisions: crate::decisions::DecisionStore,
    /// The reviewer's edits, added findings, merges and splits, one file per project beside the
    /// decisions. An overlay on the sealed report; see [`crate::edits`].
    edits: crate::edits::EditStore,
    /// The person's own chat conversations about rows, one file per project; see
    /// [`crate::row_chats`].
    row_chats: crate::row_chats::RowChatStore,
    /// The checks findings depend on ([`crate::checks`]), beside the decisions and edits.
    checks: crate::checks::CheckStore,
    /// The Engine Check's verdicts, one file per project beside the edits. Internal quality
    /// control: never part of a client output; see [`crate::engine_check`].
    engine_check: crate::engine_check::EngineCheckStore,
    /// The review of the inspections the screens read, kept between requests and worked out again
    /// after any change to the stores above; see [`crate::kept_review`].
    kept_reviews: Arc<crate::kept_review::KeptReviews>,
    /// Machine-local deletion records (the proof handed to a client) and re-fetch records.
    /// Not part of the project export. See [`crate::client_source`].
    source_records: crate::client_source::records::SourceRecordStore,
    /// Operations in flight on a repo's source (delete, re-fetch, rescan) and scans running in a
    /// request: what the deletion guard's "scan in progress" refusal reads.
    source_ops: crate::client_source::ops::SourceOps,
    /// Where network git steps (re-fetch clone, probe, commit fetch) go. GitHub in production;
    /// tests map a repo to a local bare repository so nothing touches the network.
    git_remotes: crate::client_source::remote::GitRemotes,
    /// Repositories being cloned by address (#1186), in memory only: dropped once their end is read.
    clone_jobs: crate::add_by_url::jobs::CloneJobs,
    /// The locations source deletion may touch besides the checkout. EMPTY by default so a
    /// state built by `new()` can touch nothing outside a checkout; only `from_env()` installs
    /// the real ones. See [`crate::client_source::storage`].
    storage_roots: Arc<crate::client_source::storage::StorageRoots>,
    /// Where and how the scheduler entry (#794) is installed. A state built by `new()` has the
    /// host that installs nothing and answers as off the Mac; only `from_env()` installs the real
    /// one, so no test can reach the owner's LaunchAgents folder or launchd.
    scheduler: Arc<crate::scheduler_entry::SchedulerHost>,
    /// Where the scan tools are provisioned and downloaded from (#587). `None` is the product's
    /// ([`crate::pinned_tools::ToolEnv::product`]); a test installs fake tools with
    /// [`AppState::with_tool_env`].
    tool_env: Option<crate::pinned_tools::ToolEnv>,
    /// Per-project last completed scan report. Written the instant any scan handler finishes
    /// (the async audit job and the floor-only scan). Read by
    /// `active_project_context` as the authoritative source for grounding, with the
    /// UI-round-tripped draft as a first-priority fallback. In-memory only (v1); does not
    /// survive a process restart (a v2 concern).
    last_scan: std::sync::Arc<
        std::sync::Mutex<std::collections::HashMap<String, crate::onboard::ScanReport>>,
    >,
    /// Project-agnostic fallback: the single most-recently completed scan, regardless of which
    /// project was active at scan time.  Mirrors `last_scan` but keyed only on recency.
    ///
    /// Motivation: if the active project changed between scan submission and scan completion
    /// (or no project was active at scan time), `last_scan` has nothing under the CURRENT
    /// active project's key and `active_project_context` would return "none yet."  This field
    /// is the last-resort fallback so a completed scan always surfaces in the chat context.
    ///
    /// Priority chain in `active_project_context`:
    ///   draft extract  →  get_last_scan(project.id)  →  get_recent_scan()
    recent_scan: std::sync::Arc<std::sync::Mutex<Option<crate::onboard::ScanReport>>>,
    /// The central, version-tracked SQLite artifact store (ROUTE-A). Backs the per-story
    /// decision-record + investigation-note history that used to live inline on the UoW.
    /// `None` until a data-dir-backed store is opened in [`AppState::from_env`]; tests
    /// run without it (the UoW falls back to inline decisions). Held here so future
    /// callers (queryable history endpoints) can reach the same store the UoW writes to.
    #[allow(dead_code)]
    artifacts: Option<Arc<dyn camerata_persistence::ArtifactStore>>,
    /// Runtime feature flags. Loaded once at server start from `.camerata/features.toml`
    /// (relative to the CWD), with `CAMERATA_FEATURE_<NAME>=false` env overrides applied
    /// on top. Every flag defaults to `true`; a flag is OFF only when explicitly set to
    /// `false`. Cloned into handlers via the shared `AppState`.
    pub feature_flags: crate::feature_flags::FeatureFlags,
    /// Process/session-global cumulative LLM usage ledger (tokens + $ + calls + by-model +
    /// rate-limited state). EVERY model call routed through `Llm::from_env_with_ledger`
    /// folds into this; the `/api/usage` endpoint snapshots it for the cockpit's persistent
    /// usage meter. Provider-agnostic: keys off the vendor-neutral `LlmResponse` usage fields.
    pub usage_ledger: Arc<crate::usage_ledger::UsageLedger>,
    /// What the chat sent lately, by digest, so its next request knows what the prompt cache
    /// still holds ([`crate::chat_cache`]). In memory only.
    pub(crate) chat_cache: crate::chat_cache::ChatCacheMemory,
    /// Optional append-only enforcement-catch ledger (SQLite). Captures every Layer-1
    /// gate deny, Layer-2 bounce, and floor audit catch for external SQL analytics
    /// (prevented-merges dataset). Write-only in app code; fail-soft: if it can't be
    /// opened the run/scan paths are unaffected. `None` in tests and on open failure.
    pub enforcement_ledger: crate::enforcement_ledger::EnforcementLedger,
    /// The readable governance-event audit trail (Phase H1 foundation; SQLite). Unlike
    /// `enforcement_ledger`, this store is meant to be READ BACK (e.g. a per-run activity
    /// timeline). Opened best-effort in [`AppState::from_env`], same fail-soft pattern as
    /// `enforcement_ledger`: `None` in tests and on open failure. NOT YET instrumented at
    /// any lifecycle site as of Phase H1 — that instrumentation is a later phase. Use
    /// [`AppState::record_governance`] as the single call-site helper when it lands.
    pub governance_log: Option<Arc<camerata_persistence::GovernanceLog>>,
    /// The Product-Owner feedback loop's defect-report store (SQLite). Backs
    /// `POST /api/feedback`, `GET /api/projects/:id/feedback`, and
    /// `GET /api/feedback/recent`. Opened best-effort in [`AppState::from_env`], same
    /// fail-soft pattern as `governance_log`: `None` in tests and on open failure — the
    /// endpoints return `{ ok: false, ... }` / an empty list rather than a 500. Use
    /// [`AppState::record_defect`] as the single call-site helper.
    pub feedback_store: Option<Arc<camerata_persistence::FeedbackStore>>,
    /// The confidence engine's decision + outcome + calibration store (SQLite). Backs
    /// the Architect orchestrator's `orchestrator_decision` recording (the "measured
    /// override rate at max dial" moat metric — see
    /// the product-owner vibe-mode design notes,
    /// "Architect-orchestrator design"). Opened best-effort in [`AppState::from_env`],
    /// same fail-soft pattern as `governance_log`/`feedback_store`: `None` in tests and
    /// on open failure. NOT YET instrumented at any lifecycle site as of this phase —
    /// that is the orchestrator LOOP, a later phase; this wires the recording
    /// substrate. Use [`AppState::record_orchestrator_decision`] as the single
    /// call-site helper when it lands.
    pub orchestrator_decisions: Option<Arc<camerata_persistence::OrchestratorDecisionLog>>,
    /// App-wide credential store backed by the OS keychain in production and an
    /// in-memory map in tests.  Never exposes full values over HTTP; handlers call
    /// `.masked()`.  Service code (e.g. [`github_token`]) reads the full value
    /// in-process, falling back to the environment variable for back-compat.
    pub credential_store: Arc<dyn crate::credentials::CredentialStore>,
    /// App-wide model registry (Claude static + OpenRouter discovered). Shared so
    /// the OpenRouter cache survives across requests and is refreshed exactly once
    /// (or on demand via `POST /api/models/registry/refresh`). Thread-safe: the
    /// registry holds its own `Arc<Mutex<...>>` internally.
    pub model_registry: crate::model_registry::ModelRegistry,
    /// Per-provider RPM rate limiter. Shared across all handlers so concurrent calls
    /// through any [`crate::llm::OpenRouterCompleter`] instance all draw from the same
    /// token bucket. Default: 20 RPM for "openrouter"; unlimited for all other providers.
    /// Passed into [`crate::llm::build_completer`] whenever an OpenRouter model is
    /// selected.
    pub rate_limiter: Arc<crate::rate_limit::ProviderRateLimiter>,
    /// Cached authenticated GitHub login for the configured token (the "who am I" behind
    /// the UI's "Assign to me"). `None` = not yet resolved (or resolvable). Fetched ONCE
    /// via `GET /user` on first `/api/me` and memoized here, so it is never re-fetched per
    /// request. Only a successful login is cached; a token-less / failed lookup leaves it
    /// `None` so a later request (after a token is set) can still resolve it.
    github_login_cache: Arc<std::sync::Mutex<Option<String>>>,
    /// Test-only switch: the client-export evidence re-check ([`crate::export_recheck`], #559) is
    /// off by default in the server crate's own unit tests, whose fixtures carry no clone. The
    /// field does not exist outside `cfg(test)`, so a build that ships always re-checks.
    #[cfg(test)]
    export_recheck: bool,
    /// The holds the client-export evidence re-check found, beside the decisions. See
    /// [`crate::export_recheck`].
    recheck_holds: crate::export_recheck::RecheckHoldStore,
    /// The exports that run now, for the screens that wait for one (#1715).
    exports_running: crate::export_progress::ExportsRunning,
}

impl AppState {
    /// Build state from an explicit story store, with the native (in-process)
    /// provider.
    pub fn new(stories: Arc<dyn StoryStore>) -> Self {
        let inspections = crate::inspections::InspectionStore::new();
        // One ledger: the usage meter reads it, and each scan job's meter feeds it (#197).
        let usage_ledger = Arc::new(crate::usage_ledger::UsageLedger::new());
        Self {
            stories,
            runs: RunStore::new(),
            clarifications: ClarificationStore::new(),
            clarify_resume: crate::clarify_resume::ClarifyResumeStore::new(),
            provider: crate::provider::ProviderCell::new(ProviderHandle::native()),
            decompositions: DecompositionStore::new(),
            routines: RoutineStore::new(),
            notifications: crate::notify::NotificationStore::new(),
            projects: crate::project::ProjectStore::new(),
            settings: crate::settings::SettingsStore::new(),
            transcripts: crate::transcript::TranscriptStore::new(),
            jobs: crate::jobs::JobStore::new().with_usage_ledger(usage_ledger.clone()),
            draft: crate::draft::DraftStore::new(),
            uow: crate::uow::UowStore::new(),
            escalations: crate::escalation::EscalationStore::new(),
            checkpoints: crate::checkpoint::CheckpointStore::new(),
            scan_cache: crate::scan_cache::ScanCacheStore::new(),
            inspections: inspections.clone(),
            decisions: crate::decisions::DecisionStore::new(),
            edits: crate::edits::EditStore::new(),
            row_chats: crate::row_chats::RowChatStore::new(),
            checks: crate::checks::CheckStore::new(),
            engine_check: crate::engine_check::EngineCheckStore::new()
                .with_inspections(inspections),
            kept_reviews: Arc::default(),
            source_records: crate::client_source::records::SourceRecordStore::new(),
            source_ops: crate::client_source::ops::SourceOps::new(),
            git_remotes: crate::client_source::remote::GitRemotes::default(),
            clone_jobs: crate::add_by_url::jobs::CloneJobs::default(),
            storage_roots: Arc::new(crate::client_source::storage::StorageRoots::default()),
            scheduler: Arc::new(crate::scheduler_entry::SchedulerHost::none()),
            tool_env: None,
            last_scan: std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
            recent_scan: std::sync::Arc::new(std::sync::Mutex::new(None)),
            artifacts: None,
            // Every part is off by default. This crate's own unit tests run with every part on,
            // so the tests of the parts that are off keep running; a test of the off state sets
            // `FeatureFlags::default()`. Tests outside the crate use `with_all_features`.
            feature_flags: if cfg!(test) {
                crate::feature_flags::FeatureFlags::all_on()
            } else {
                crate::feature_flags::FeatureFlags::default()
            },
            usage_ledger,
            chat_cache: crate::chat_cache::ChatCacheMemory::default(),
            // Tests and in-process runs start without a ledger (no-op; fail-soft).
            enforcement_ledger: crate::enforcement_ledger::EnforcementLedger::none(),
            // Tests and in-process runs start without a governance log (no-op; fail-soft).
            governance_log: None,
            // Tests and in-process runs start without a feedback store (no-op; fail-soft).
            feedback_store: None,
            // Tests and in-process runs start without an orchestrator-decision store (no-op; fail-soft).
            orchestrator_decisions: None,
            // Tests use an in-memory credential store; production uses the OS keychain.
            credential_store: Arc::new(crate::credentials::MemoryCredentialStore::new()),
            // The registry always has the static Claude entries; OpenRouter is empty until
            // refreshed (key not set in tests anyway).
            model_registry: crate::model_registry::ModelRegistry::new(),
            // Default limiter: 20 RPM for "openrouter", unlimited for all others.
            rate_limiter: Arc::new(crate::rate_limit::ProviderRateLimiter::new()),
            // The authenticated login is resolved lazily on the first `/api/me`.
            github_login_cache: Arc::new(std::sync::Mutex::new(None)),
            #[cfg(test)]
            export_recheck: false,
            recheck_holds: crate::export_recheck::RecheckHoldStore::new(),
            exports_running: crate::export_progress::ExportsRunning::default(),
        }
    }

    /// This state with the client-export evidence re-check on or off. Unit tests only.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_export_recheck(mut self, on: bool) -> Self {
        self.export_recheck = on;
        self
    }

    /// The keyless CLI-transport FLOOR `Llm` (kept for hermetic tests and label-only probes).
    /// NO production model step uses it: project steps go through [`AppState::step_llm`] and
    /// the chat through [`AppState::chat_llm`], so the backend a user selects is the backend
    /// that runs. A clone of the shared `Llm` seam WITH the process-global usage ledger attached, so any
    /// model call made through it is recorded into the cumulative cockpit meter. Reads
    /// vendor/model from the environment; the TRANSPORT is fixed to `Backend::Cli`
    /// (`Llm::from_env`'s default per `docs/design/2026-09-22_per-project-backend.md` — no
    /// `CAMERATA_LLM_BACKEND` env read exists anymore). The `claude` CLI transport uses no
    /// API key, so this carries none; anything that may run on the `api` backend builds its
    /// `Llm` with `Llm::for_backend*` and a key from `credentials::anthropic_api_key`.
    ///
    /// This is the FLOOR constructor for call sites that have not (yet) been threaded with an
    /// explicit per-project or chat backend — today: the non-fleet AI steps driven purely by
    /// `state.projects.active()`'s per-step model (decomposition, clarification, story
    /// authoring, escalation), the L3/integration-gate advisory calls inside the governed dev
    /// loop, and misc content generation (PR title/body, HTML report rendering). The five
    /// NAMED seams (brownfield scan, alternative recommendation, rescan, the gov-dev agent
    /// driver, and the chat assistant) do NOT use this — they resolve `project.backend` /
    /// `settings.chat_backend` explicitly and call `Llm::for_backend_and_ledger`
    /// themselves.
    pub fn llm(&self) -> crate::llm::Llm {
        crate::llm::Llm::from_env_with_ledger(self.usage_ledger.clone())
    }

    /// The `Llm` for a model step, on the transport the SETTING says, with the key resolved RIGHT
    /// NOW (`credentials::anthropic_api_key`: the key saved in the app first, env as fallback).
    ///
    /// - With a `project`, the project's own `backend` decides, exactly as the audit does.
    /// - With no project, the global `settings.chat_backend` decides (the chat assistant, and any
    ///   project-less step).
    ///
    /// `Api` calls the Anthropic Messages API with that key; `Cli` drives the logged-in Claude
    /// Code CLI. `Api` with no key is `Err(message)`, never a silent downgrade to the CLI (the
    /// same compliance-safety rule as every other seam).
    pub fn llm_for_project(
        &self,
        project: Option<&crate::project::Project>,
    ) -> Result<crate::llm::Llm, String> {
        // A client engagement never runs a model step on the subscription. The models are
        // chosen per call (and this transport only reaches Anthropic), so only the backend is
        // checked here.
        if let Some(p) = project {
            if let Some(why) = crate::client_lock::refusal(p.client_engagement, p.backend, &[]) {
                return Err(format!("{why} {APP_CLIENT_LOCK_FIX}"));
            }
        }
        let key = crate::credentials::anthropic_api_key(self.credential_store.as_ref());
        let setting = project
            .map(|p| p.backend)
            .unwrap_or_else(|| self.settings.chat_backend());
        let backend = match crate::llm::resolve_backend(setting, key.is_some()) {
            crate::llm::BackendResolution::Blocked { message } => return Err(message),
            crate::llm::BackendResolution::Api => crate::llm::Backend::Api,
            crate::llm::BackendResolution::Cli => crate::llm::Backend::Cli,
        };
        let llm = crate::llm::Llm::for_backend_and_ledger(backend, key, self.usage_ledger.clone());
        // A project's step on the Claude Code backend (decomposition, clarification, story
        // authoring, review, the project chat) leaves a session file that holds the project's
        // context. Its id goes on the project's own list before the call is made, so "Delete
        // project and all its data" removes it; a list that cannot be written refuses the call
        // (#902). A step with no project carries no project data and keeps no list.
        Ok(match (backend, project) {
            (crate::llm::Backend::Cli, Some(p)) => {
                llm.with_session_sink(crate::session_lists::sink_for_loose(Some(&p.id)))
            }
            _ => llm,
        })
    }

    /// The client-engagement lock for a step whose model id comes from the request (the routine
    /// prompt draft, the escalation review chat), checked against the ACTIVE project.
    /// [`AppState::llm_for_project`] is handed no model and so cannot check one: without this a
    /// non-Anthropic id would be routed to OpenRouter by `build_completer`. A blank id is the
    /// server default (a Claude model) and passes; with no active project there is no client
    /// code in the step's context and nothing is refused.
    pub fn client_lock_step_model_refusal(&self, model: &str) -> Option<String> {
        self.client_lock_model_refusal_for(self.projects.active().as_ref(), model)
    }

    /// [`AppState::client_lock_step_model_refusal`] for an explicit project (`None` = no project,
    /// nothing refused). The chat uses this with the project its request names.
    pub fn client_lock_model_refusal_for(
        &self,
        project: Option<&crate::project::Project>,
        model: &str,
    ) -> Option<String> {
        let model = model.trim();
        if model.is_empty() {
            return None;
        }
        let p = project?;
        crate::client_lock::refusal(
            p.client_engagement,
            p.backend,
            &[("this step".to_string(), model.to_string())],
        )
        .map(|why| format!("{why} {APP_CLIENT_LOCK_FIX}"))
    }

    /// The `Llm` for the CHAT assistant when it is NOT tied to a project (home screen): the Chat
    /// backend setting decides and no client lock applies, because the request carries no
    /// project data. Same as `chat_llm_for(None)`.
    pub fn chat_llm(&self) -> Result<crate::llm::Llm, String> {
        self.chat_llm_for(None)
    }

    /// The `Llm` for the chat assistant, locked by ONE project: the project the chat request
    /// names (its `project_id`), NOT the server's last active project.
    ///
    /// With `Some(project)` the chat follows the SAME backend rule the project's inspection
    /// follows ([`AppState::llm_for_project`], #454): the project's own Backend setting decides
    /// the transport, and a client engagement on `cli` is refused with the lock's message. The
    /// Chat backend setting is not read, because the chat then carries the project's code and
    /// findings. With `None` the chat runs on the Chat backend setting and nothing is locked
    /// (the chat then carries no project layer).
    pub fn chat_llm_for(
        &self,
        project: Option<&crate::project::Project>,
    ) -> Result<crate::llm::Llm, String> {
        self.llm_for_project(project)
    }

    /// The `Llm` for a NON-FLEET step of the ACTIVE project (decomposition, clarification,
    /// story authoring, escalation translation, diagrams, mockups): the active project's
    /// backend decides; with no active project, the chat backend setting does.
    pub fn step_llm(&self) -> Result<crate::llm::Llm, String> {
        self.llm_for_project(self.projects.active().as_ref())
    }

    /// [`AppState::step_llm`] as a port, for seams that cannot return an error to the caller
    /// (the L3 review and integration advisories). A refused backend becomes an `LlmPort` that
    /// fails every call with the refusal message, so the step reports it instead of running on
    /// the wrong transport.
    pub fn step_llm_port(&self) -> Arc<dyn crate::llm::LlmPort> {
        match self.step_llm() {
            Ok(llm) => Arc::new(llm),
            Err(message) => Arc::new(crate::llm::RefusedLlm::new(message)),
        }
    }

    /// Record one governance event to the audit trail (Phase H1 foundation).
    ///
    /// The single call-site helper future lifecycle-instrumentation phases (H2+) should
    /// use, e.g.:
    /// `state.record_governance(GovernanceEvent::info(run_id, "run_started", "system")).await;`
    ///
    /// Fail-soft by construction: a `None` log (tests, or an open failure at startup) is
    /// a silent no-op, and a write error is logged via `tracing::warn!` and swallowed —
    /// callers never need to match on a `Result`. Async (not spawned) so a caller that
    /// wants the write to have landed before proceeding (e.g. before returning an HTTP
    /// response) can simply `.await` it; callers that don't care about ordering can
    /// `tokio::spawn` the call themselves.
    pub async fn record_governance(&self, event: camerata_persistence::GovernanceEvent) {
        let Some(log) = self.governance_log.as_ref() else {
            return;
        };
        if let Err(e) = log.record(event).await {
            tracing::warn!(error = %e, "failed to record governance event");
        }
    }

    /// Record one defect report to the feedback store (Product-Owner feedback loop).
    /// Fail-soft: `None` when no feedback store is open this session (tests, or an
    /// open failure at startup) — mirrors [`Self::record_governance`]'s contract.
    /// Returns the assigned row id on success, logging (and swallowing) a write error.
    ///
    /// Does NOT also write a governance-audit row — [`submit_feedback`] does that
    /// itself (kind `"defect_reported"`) so the pairing stays visible at the one call
    /// site that owns both writes, rather than being hidden inside this helper.
    pub async fn record_defect(
        &self,
        report: camerata_api_types::feedback::DefectReport,
    ) -> Option<i64> {
        let store = self.feedback_store.as_ref()?;
        match store.record(report).await {
            Ok(id) => Some(id),
            Err(e) => {
                tracing::warn!(error = %e, "failed to record defect report");
                None
            }
        }
    }

    /// Record one autonomous decision to the confidence engine's decision store, AND
    /// write a matching `governance_events` row (kind `"orchestrator_decision"`) so
    /// the unified audit trail carries it alongside every other governed-run event.
    /// Unlike [`Self::record_defect`] (whose paired governance write lives at the
    /// `submit_feedback` call site), this helper owns BOTH writes itself — there is no
    /// separate HTTP ingest endpoint for decisions yet; the orchestrator loop that
    /// will call this directly is a later phase.
    ///
    /// Fail-soft: `None` when no decision store is open this session (tests, or an
    /// open failure at startup) — mirrors [`Self::record_defect`]'s contract. The
    /// governance-event write is best-effort on top (via [`Self::record_governance`]),
    /// so a governance-log outage never blocks the decision itself from being
    /// recorded.
    pub async fn record_orchestrator_decision(
        &self,
        decision: camerata_persistence::OrchestratorDecision,
    ) -> Option<i64> {
        let store = self.orchestrator_decisions.as_ref()?;
        match store.record_decision(decision.clone()).await {
            Ok(id) => {
                // Class C (irreversible) decisions are ALWAYS supposed to be
                // human-gated before they execute (the dial can never override this —
                // see the plan doc), so one showing up here at all is notable; every
                // other class is routine.
                let severity = if decision.class == "irreversible" {
                    "warn"
                } else {
                    "info"
                };
                let detail = serde_json::to_string(&decision).unwrap_or_default();
                self.record_governance(
                    camerata_persistence::GovernanceEvent::new(
                        decision.run_id.clone(),
                        "orchestrator_decision",
                        severity,
                        "system",
                    )
                    .with_reason(format!(
                        "{} (class {}, confidence {})",
                        decision.chosen, decision.class, decision.confidence
                    ))
                    .with_detail(detail),
                )
                .await;
                Some(id)
            }
            Err(e) => {
                tracing::warn!(error = %e, "failed to record orchestrator decision");
                None
            }
        }
    }

    /// Read-only accessor for the project store. Exposed so integration tests can seed a
    /// project via the REAL [`crate::project::ProjectStore`] write path (e.g.
    /// `set_step_model`) and then assert that step/tier resolution reads it back — the same
    /// store the handlers mutate. The field itself stays private (handlers use `state.projects`
    /// in-crate); this accessor is the out-of-crate test seam.
    pub fn projects(&self) -> &crate::project::ProjectStore {
        &self.projects
    }

    /// The persisted inspection store. Out-of-crate test seam (mirrors [`Self::projects`]): the
    /// end-to-end tests read the entry a scan wrote and the one a restart reloads.
    pub fn inspections(&self) -> &crate::inspections::InspectionStore {
        &self.inspections
    }

    /// The holds the export re-check recorded. Out-of-crate test seam.
    pub fn recheck_holds(&self) -> &crate::export_recheck::RecheckHoldStore {
        &self.recheck_holds
    }

    /// The reviewer's decision store. Out-of-crate test seam (mirrors [`Self::inspections`]).
    pub fn decisions(&self) -> &crate::decisions::DecisionStore {
        &self.decisions
    }

    /// The reviewer's edit store. Out-of-crate test seam (mirrors [`Self::decisions`]).
    pub fn edits(&self) -> &crate::edits::EditStore {
        &self.edits
    }

    /// The Engine Check's verdict store. Out-of-crate test seam (mirrors [`Self::edits`]).
    pub fn engine_check(&self) -> &crate::engine_check::EngineCheckStore {
        &self.engine_check
    }

    /// The deletion and re-fetch record store. Out-of-crate test seam (mirrors
    /// [`Self::projects`]).
    pub fn source_records(&self) -> &crate::client_source::records::SourceRecordStore {
        &self.source_records
    }

    /// The app-level (cross-project) settings store. Out-of-crate test seam (mirrors
    /// [`Self::projects`]): tests set the app-level `chat_model` via this store and then assert
    /// the chat model resolves back. The field itself stays private (handlers use
    /// `state.settings` in-crate).
    pub fn settings(&self) -> &crate::settings::SettingsStore {
        &self.settings
    }

    /// The Unit-of-Work store. Out-of-crate test seam (mirrors [`Self::projects`]): the
    /// governed-dev lifecycle E2E tests drive the UoW state machine through this store
    /// (the same store the handlers mutate) and assert stage transitions + gating. The
    /// field itself stays private (handlers use `state.uow` in-crate).
    pub fn uow(&self) -> &crate::uow::UowStore {
        &self.uow
    }

    /// Resolve the GitHub token: credential store first, then the
    /// `CAMERATA_GITHUB_TOKEN` environment variable as a back-compat fallback.
    /// Returns `None` when neither is set or non-empty.
    pub fn github_token(&self) -> Option<String> {
        // Keychain first, then CAMERATA_GITHUB_TOKEN, via the one credential resolver (which
        // warns, not swallows, on a keychain read error before falling back to env).
        crate::credentials::github_token(self.credential_store.as_ref())
    }

    /// Resolve the AUTHENTICATED GitHub login for the configured token, memoized so the
    /// `GET /user` call happens at most once per process (not per request). Returns `None`
    /// gracefully when there is no token or the lookup fails; only a successful login is
    /// cached, so a later call (after a token is configured) can still resolve it.
    pub async fn github_login(&self) -> Option<String> {
        // Fast path: already resolved.
        if let Some(login) = self
            .github_login_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
        {
            return Some(login);
        }
        // Not cached, so resolve via the token. No token, no identity.
        let token = self.github_token()?;
        match crate::github_issues::get_authenticated_login(&token).await {
            Ok(login) if !login.is_empty() => {
                *self
                    .github_login_cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(login.clone());
                Some(login)
            }
            _ => None,
        }
    }

    /// Build the shared PROJECT-GROUNDING block for the ACTIVE project: its rule context
    /// (committed ruleset + in-progress selections, via the same renderers the chat uses)
    /// plus a bounded digest of each of its local repo clones (detected stack, dependency
    /// highlights, high-signal docs, shallow tree). This is the single window every
    /// in-project agent receives so none behaves like a context-less product owner. See
    /// `docs/decisions/2026-06-25_all-agents-grounded-in-repo-and-rules.md` and
    /// [`crate::grounding`].
    ///
    /// ISOLATION: reads ONLY the active project's repos (resolved via the machine-local
    /// override path or `<workspace_root>/<owner>/<repo>`); never another project's clone.
    /// Returns `None` when there is no active project, or nothing at all to say.
    ///
    /// Async because it does (bounded) blocking file IO under `spawn_blocking`.
    pub(crate) async fn project_grounding(&self) -> Option<String> {
        let project = self.projects.active()?;

        // ── Rule context (reuse the chat's renderers so agents see the SAME picture) ──
        let committed = build_ruleset_summary(&project.ruleset);
        let committed = if committed.trim().is_empty() {
            None
        } else {
            Some(committed)
        };
        let selected = self
            .draft
            .load(&project.id)
            .as_ref()
            .and_then(render_selected_rules_for_chat);
        let rule_section =
            crate::grounding::render_rule_context(committed.as_deref(), selected.as_deref());

        // ── Repo context: resolve each repo's local clone, then digest it off-thread ──
        let workspace_root = self.settings.workspace_root();
        let mut resolved: Vec<(String, std::path::PathBuf)> = Vec::new();
        let mut unresolved: Vec<(String, String)> = Vec::new();
        for repo in &project.repos {
            let override_path = self.settings.repo_path(repo);
            match crate::workspace::resolve_repo_dir(
                override_path.as_deref(),
                workspace_root.as_deref(),
                repo,
            ) {
                Some(dir) if dir.is_dir() => resolved.push((repo.clone(), dir)),
                Some(dir) => unresolved.push((
                    repo.clone(),
                    format!("local folder not found ({})", dir.display()),
                )),
                None => unresolved.push((
                    repo.clone(),
                    "no local path set — set a workspace root or the repo's folder".to_string(),
                )),
            }
        }

        // The project's exclusion list also bounds what grounding reads; a list that cannot be
        // used grounds nothing from the checkout rather than reading excluded files.
        let digest_scope = crate::onboard::scope::ScanScope::of_project(Some(&project));
        let repo_digests = if resolved.is_empty() {
            Vec::new()
        } else if let Ok(digest_scope) = digest_scope {
            tokio::task::spawn_blocking(move || {
                resolved
                    .iter()
                    .filter_map(|(repo, dir)| {
                        crate::grounding::render_repo_digest(repo, dir, &digest_scope)
                    })
                    .collect::<Vec<String>>()
            })
            .await
            .unwrap_or_default()
        } else {
            Vec::new()
        };

        // ── Soft context (#112): the product brief + the enabled operating principles. The brief
        // is the "why/for-whom/quality-bar" that lets an agent make a judgment call the spec did
        // not anticipate; the principles are how-we-work conduct. Woven in ABOVE the rules so the
        // agent reads the why before the what. Both travel with the project export.
        let mut soft = String::new();
        if !project.product_brief.trim().is_empty() {
            soft.push_str("## Product context\n");
            soft.push_str(project.product_brief.trim());
            soft.push_str("\n\n");
        }
        let enabled: Vec<&crate::project::OperatingPrinciple> = project
            .operating_principles
            .iter()
            .filter(|p| p.enabled && !p.text.trim().is_empty())
            .collect();
        if !enabled.is_empty() {
            soft.push_str("## How to work here\n");
            for p in enabled {
                soft.push_str(&format!("- {}\n", p.text.trim()));
            }
            soft.push('\n');
        }
        // Project memory (Layer 3): the APPROVED, curated learnings, capped to the most recent so
        // they inform without crowding out the task. Proposed/archived entries are excluded.
        let approved: Vec<&crate::project::MemoryEntry> = project
            .memory
            .iter()
            .filter(|m| {
                m.status == crate::project::MemoryStatus::Approved && !m.text.trim().is_empty()
            })
            .collect();
        if !approved.is_empty() {
            const MEM_CAP: usize = 15;
            let start = approved.len().saturating_sub(MEM_CAP);
            soft.push_str("## What we have learned on this project\n");
            for m in &approved[start..] {
                let k = match m.kind {
                    crate::project::MemoryKind::Decision => "decision",
                    crate::project::MemoryKind::Pattern => "pattern",
                    crate::project::MemoryKind::Gotcha => "gotcha",
                    crate::project::MemoryKind::Constraint => "constraint",
                };
                soft.push_str(&format!("- [{k}] {}\n", m.text.trim()));
            }
            soft.push('\n');
        }
        let soft = if soft.trim().is_empty() {
            None
        } else {
            Some(soft)
        };

        let base = crate::grounding::assemble(rule_section, &repo_digests, &unresolved);
        match (soft, base) {
            (Some(s), Some(b)) => Some(format!("{s}\n{b}")),
            (Some(s), None) => Some(s),
            (None, b) => b,
        }
    }

    /// Resolve the active project's PRIMARY local repo clone — the first of the active
    /// project's repos whose local clone exists on disk. Used as the cwd for project-level
    /// agents that aren't bound to one specific repo. For the full read scope (which covers
    /// EVERY repo in the project) see [`Self::active_repo_dirs`].
    ///
    /// ISOLATION: resolves ONLY the active project's repos (machine-local override path or
    /// `<workspace_root>/<owner>/<repo>`); never another project's clone. Returns `None`
    /// when there is no active project or none of its repos resolve to an existing folder
    /// (the agent then falls back to grounding-digest-only, read-window-less, as before).
    ///
    /// This grants READ access only; it does NOT touch the write gate. Callers thread the
    /// result into `prepare_session(..., Some(dir))`, which binds cwd + `--add-dir` for
    /// reads AND the gateway write-jail — `gated_write` stays the only (gated) write path.
    pub(crate) fn active_repo_dir(&self) -> Option<std::path::PathBuf> {
        self.active_repo_dirs().into_iter().next()
    }

    /// The folders of this machine that hold the project's repos, for the release gate: the
    /// workspace root, and each repo's resolved folder (its own path override or
    /// `<workspace_root>/<owner>/<repo>`), whether or not the folder exists now. A client file
    /// that names one is refused.
    pub(crate) fn export_operator_roots(
        &self,
        project: &crate::project::Project,
    ) -> Vec<std::path::PathBuf> {
        let workspace_root = self.settings.workspace_root();
        let mut roots: Vec<std::path::PathBuf> = workspace_root
            .iter()
            .filter(|r| !r.trim().is_empty())
            .map(std::path::PathBuf::from)
            .collect();
        for repo in &project.repos {
            let override_path = self.settings.repo_path(repo);
            roots.extend(crate::workspace::resolve_repo_dir(
                override_path.as_deref(),
                workspace_root.as_deref(),
                repo,
            ));
        }
        roots
    }

    /// Resolve the local clones of ALL of the active project's repos — the UNION read scope
    /// for in-project agents. A project contains MULTIPLE distinct repos (e.g. a frontend
    /// and a backend); every in-project agent should be able to READ across all of them
    /// (e.g. a frontend UoW reading the backend's API surface), so this returns one
    /// `PathBuf` per repo whose local clone exists on disk, in `project.repos` order.
    ///
    /// Repos that don't resolve to an existing folder are skipped (the agent simply lacks a
    /// read window into those); the result is empty when there is no active project or none
    /// of its repos resolve.
    ///
    /// ISOLATION: resolves ONLY the ACTIVE project's repos (machine-local override path or
    /// `<workspace_root>/<owner>/<repo>`); never another project's clone. This is the read
    /// scope only — callers pass it to `prepare_session(.., cwd, &dirs)` /
    /// `with_repo_read_dirs(..)` to add each dir via `--add-dir`. It does NOT widen the
    /// write gate: `gated_write` jailed to the single UoW worktree (CAMERATA_WORKTREE_ROOT)
    /// remains the only write path, so the extra repos are READ-ONLY.
    pub(crate) fn active_repo_dirs(&self) -> Vec<std::path::PathBuf> {
        let Some(project) = self.projects.active() else {
            return Vec::new();
        };
        let workspace_root = self.settings.workspace_root();
        let mut dirs = Vec::new();
        for repo in &project.repos {
            let override_path = self.settings.repo_path(repo);
            if let Some(dir) = crate::workspace::resolve_repo_dir(
                override_path.as_deref(),
                workspace_root.as_deref(),
                repo,
            ) {
                if dir.is_dir() && !dirs.contains(&dir) {
                    dirs.push(dir);
                }
            }
        }
        dirs
    }

    /// The EFFECTIVE work-hierarchy schema to use for design-mode child proposal +
    /// materialization validation. Resolves the active project's stored schema, but falls
    /// back to the seeded default ladder ([`crate::project::default_hierarchy_schema`]) when
    /// there is NO active project OR the stored schema is empty (no types or no relations).
    ///
    /// An empty schema is a bug source, not a valid configuration: it makes the design-author
    /// prompt emit `ALLOWED_CHILD_TYPES: []` (so the model proposes nothing, and any proposals
    /// are stripped) and makes materialize validation reject every child. A project can end up
    /// empty via a bare import that omitted a schema. Resolving empty → default here keeps the
    /// design-author handler, the materialize handler, and validation in agreement. This does
    /// NOT persist the default onto the project; it only affects the in-flight resolution.
    pub(crate) fn effective_hierarchy_schema(&self) -> crate::project::HierarchySchema {
        self.projects
            .active()
            .map(|p| p.hierarchy_schema)
            .unwrap_or_default()
            .resolve_effective()
    }

    /// Store the last completed scan report for the given project. Called the instant a
    /// scan handler finishes (the audit job or the floor-only scan). Fail-soft on lock
    /// poisoning: recovers the inner value rather than panicking the handler.
    ///
    /// Also updates [`Self::recent_scan`] so the project-agnostic fallback always reflects
    /// the most recently completed scan, regardless of which project was active.
    ///
    /// A REAL inspection (the report carries at least one audited repo and is neither the
    /// connect-GitHub gate nor a compliance block) is also appended to the persisted
    /// [`crate::inspections::InspectionStore`], so it survives a restart and outlives the
    /// client's source on disk. A persistence failure is logged, never fatal: the in-memory
    /// copy still serves this session.
    pub(crate) fn set_last_scan(&self, project_id: String, report: crate::onboard::ScanReport) {
        // The patterns across services are derived from the ledger and the findings; rebuilt
        // here so the stored report (and the cockpit tab that reads it) never lags them.
        let report = self.prepare_full_inspection(&project_id, report);
        self.record_inspection(
            &project_id,
            &report,
            crate::inspections::InspectionKind::Full,
        );
        self.set_last_scan_in_memory(project_id, report);
    }

    /// What a full inspection's report goes through before it is recorded: the reviewer's
    /// restores come back and the patterns across services are rebuilt. The one copy of that
    /// step, shared by [`Self::set_last_scan`] (the app's own scans) and
    /// [`crate::run_import`] (a command line run brought into the app).
    pub(crate) fn prepare_full_inspection(
        &self,
        project_id: &str,
        report: crate::onboard::ScanReport,
    ) -> crate::onboard::ScanReport {
        let mut report = report;
        // A finding the reviewer put back after the engine threw it out stays put when the scan
        // runs again (A12 item 2): its restore is a decision in the store, and the new run's
        // report gets the row back before it is recorded.
        report.reinstate_restored(&crate::decisions::restored_keys_of(
            &self.decisions.active(project_id),
        ));
        report.refresh_patterns_across_services();
        report
    }

    /// Replace a project's in-memory last scan and the project-agnostic recent scan WITHOUT
    /// creating an inspection entry. The part of [`Self::set_last_scan`] shared with callers
    /// that persist the entry themselves (a delta retest stamps its own
    /// [`crate::inspections::InspectionKind`]) or amend the existing one.
    pub(crate) fn set_last_scan_in_memory(
        &self,
        project_id: String,
        report: crate::onboard::ScanReport,
    ) {
        let mut report = report;
        report.refresh_patterns_across_services();
        report.assign_site_keys();
        // The store settles the rules' severities on what it saves; this copy answers the same
        // reads, so it holds the same ones.
        if let Some(saved) = self
            .inspections
            .latest(&project_id)
            .filter(|e| e.report.run_id == report.run_id)
        {
            crate::severity_bounds::settle::copy_settled(&mut report, &saved.report);
        }
        let mut guard = self.last_scan.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(project_id, report.clone());
        drop(guard); // release per-project lock before acquiring recent_scan lock
        self.set_recent_scan(report);
    }

    /// Replace the project-agnostic most-recent scan (see [`Self::recent_scan`]).
    pub(crate) fn set_recent_scan(&self, report: crate::onboard::ScanReport) {
        let mut recent = self.recent_scan.lock().unwrap_or_else(|e| e.into_inner());
        *recent = Some(report);
    }

    /// Append `report` to the persisted inspection store when it is a real inspection.
    /// See [`Self::set_last_scan`].
    pub(crate) fn record_inspection(
        &self,
        project_id: &str,
        report: &crate::onboard::ScanReport,
        kind: crate::inspections::InspectionKind,
    ) -> Option<crate::inspections::InspectionEntry> {
        match self.try_record_inspection(project_id, report, kind) {
            Ok(stored) => stored,
            Err(e) => {
                tracing::warn!(
                    project = project_id,
                    error = %e,
                    "could not persist the completed inspection; exports will not survive a restart"
                );
                // The in-memory copy was updated before the write failed, so it is the newest.
                self.inspections.latest(project_id)
            }
        }
    }

    /// Copy the rules the run `run_id` kept (verified against its pin) beside the inspection
    /// store, so the inspection keeps them after the run's folder is gone, and return their
    /// digest. `None` (logged) when the run kept none or they do not verify: every export of the
    /// inspection then refuses with the reason ([`crate::export_rules`]).
    fn keep_run_rule_snapshot(&self, project_id: &str, run_id: Option<&str>) -> Option<String> {
        let run_id = run_id?;
        let snapshot = match crate::run_store::rule_snapshot::read_run(run_id) {
            Ok(snapshot) => snapshot,
            Err(refusal) => {
                tracing::warn!(project = project_id, run = run_id, "{refusal}");
                return None;
            }
        };
        match self
            .inspections
            .keep_rule_snapshot(&snapshot.digest, &snapshot.bytes)
        {
            Ok(()) => Some(snapshot.digest),
            Err(e) => {
                tracing::warn!(
                    project = project_id,
                    run = run_id,
                    error = %e,
                    "could not keep the rules this inspection ran with beside it"
                );
                None
            }
        }
    }

    /// [`Self::record_inspection`] that hands back a failed write instead of logging it:
    /// `Ok(None)` when `report` is not a real inspection (the connect-GitHub gate, a compliance
    /// block, no audited repo), `Ok(Some(entry))` once the entry is stored. The one place an
    /// entry is built and swept, shared by the app's scans and [`crate::run_import`].
    pub(crate) fn try_record_inspection(
        &self,
        project_id: &str,
        report: &crate::onboard::ScanReport,
        kind: crate::inspections::InspectionKind,
    ) -> Result<Option<crate::inspections::InspectionEntry>, std::io::Error> {
        match self.sealed_entry(project_id, report, kind) {
            Some(entry) => self.inspections.append(entry).map(Some),
            None => Ok(None),
        }
    }

    /// The entry `report` is stored as, or `None` when it is not a real inspection.
    pub(crate) fn sealed_entry(
        &self,
        project_id: &str,
        report: &crate::onboard::ScanReport,
        kind: crate::inspections::InspectionKind,
    ) -> Option<crate::inspections::InspectionEntry> {
        if report.gated || report.blocked || report.provenance.audited_refs.is_empty() {
            return None;
        }
        // The stored report is the sealed artifact every export is built from, so it carries
        // only redacted text: sweep a CLONE (the caller's copy is left as handed in) before
        // anything reaches the file.
        let mut sealed = report.clone();
        sealed.sweep_secrets_before_seal();
        let mut entry = crate::inspections::InspectionEntry::from_report(project_id, sealed, kind);
        // The rules the run kept, copied beside the inspection (#560): an imported run (#562)
        // keeps them the same way as an app scan.
        entry.rule_digest = self.keep_run_rule_snapshot(project_id, report.run_id.as_deref());
        // The delivered inspection the run continues from (#416), as the run recorded it.
        entry.earlier = report
            .run_id
            .as_deref()
            .and_then(|run| crate::run_store::read_record(run).ok())
            .and_then(|record| record.earlier);
        Some(entry)
    }

    /// The delivered inspection the exported one continues from, as its package names it (#418):
    /// of the entry `entry_id`, or of the latest without one.
    fn earlier_named(
        &self,
        project_id: &str,
        entry_id: Option<&str>,
    ) -> Option<crate::reinspection::earlier::naming::EarlierNamed> {
        self.inspections.read(project_id, |entries| {
            let entry = match entry_id {
                Some(id) => entries.iter().find(|e| e.id == id),
                None => entries.last(),
            };
            entry
                .and_then(|e| e.earlier.as_ref())
                .map(crate::reinspection::earlier::naming::EarlierNamed::of)
        })
    }

    /// Freeze the rows of a client package that was just released (#417), while the inspection
    /// after the fixes is switched on. A failure never blocks the export: the inspection then
    /// can't be continued from until its package is exported again, and the refusal says so.
    fn keep_delivered_rows(
        &self,
        project_id: &str,
        released: &crate::release_gate::ReleasedZip,
        package: &crate::inspections::PackageRecord,
        reviewed: &crate::report_export::ReviewedReport,
    ) {
        if !self
            .feature_flags
            .is_on(crate::feature_flags::Feature::InspectionAfterFixes)
        {
            return;
        }
        let kept = crate::reinspection::delivered::freeze(released, package, reviewed)
            .map_err(|e| e.to_string())
            .and_then(|rows| {
                self.inspections
                    .keep_delivered(project_id, rows)
                    .map_err(|e| e.to_string())
            });
        match kept {
            Ok(true) => {}
            Ok(false) => {
                tracing::warn!(
                    project = project_id,
                    "no inspection holds the package that was released, so its rows were not kept"
                );
            }
            Err(e) => {
                tracing::warn!(
                    project = project_id,
                    error = %e,
                    "could not keep the rows that were delivered"
                );
            }
        }
    }

    /// Remember Claude Code sessions that model calls made AFTER the inspection finished (the
    /// alternatives rescan) on the project's current inspection entry, so source deletion
    /// removes their session files too. A no-op without sessions or without an entry.
    pub(crate) fn record_model_sessions(
        &self,
        project_id: &str,
        sessions: Vec<crate::llm::ModelSession>,
    ) {
        for session in sessions {
            if let Err(e) = self.inspections.record_model_session(project_id, session) {
                tracing::warn!(
                    project = project_id,
                    error = %e,
                    "could not persist a recorded model session"
                );
            }
        }
    }

    /// Merge a changed report into the project's CURRENT inspection instead of starting a new
    /// one (the alternatives rescan re-evaluates a few rules of the same inspection). Updates
    /// the in-memory copy and the latest persisted entry in place.
    pub(crate) fn amend_last_scan(&self, project_id: String, report: crate::onboard::ScanReport) {
        let mut report = report;
        report.refresh_patterns_across_services();
        // Same sweep as `record_inspection`: the stored report carries only redacted text.
        let mut sealed = report.clone();
        sealed.sweep_secrets_before_seal();
        match self.inspections.update_latest_report(&project_id, sealed) {
            Ok(_) => {}
            Err(e) => tracing::warn!(
                project = project_id.as_str(),
                error = %e,
                "could not persist the amended inspection"
            ),
        }
        self.set_last_scan_in_memory(project_id, report);
    }

    /// Retrieve the last completed scan report for the given project, if any.
    ///
    /// The in-memory map answers first (it is the freshest within a session); when it has
    /// nothing for the project (a restart emptied it) the latest persisted inspection entry
    /// answers instead. That single fallback is what makes every export, the chat grounding and
    /// the alternatives rescan keep working after a restart and after source deletion.
    /// Returns a clone so callers do not hold the lock across await points.
    /// Fail-soft on lock poisoning: recovers the inner value rather than panicking.
    pub(crate) fn get_last_scan(&self, project_id: &str) -> Option<crate::onboard::ScanReport> {
        let guard = self.last_scan.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(report) = guard.get(project_id) {
            return Some(report.clone());
        }
        drop(guard);
        self.inspections.latest(project_id).map(|e| e.report)
    }

    /// Save the key-value record the check of a saved inspection made (#1005) everywhere an
    /// export reads that inspection from: the persisted entry, the in-memory last scan and the
    /// finished jobs that hold it. Only the copies of the inspection that started at
    /// `started_at` take it. `Ok(false)` when no copy is that inspection any more (a newer one
    /// was saved while the check ran): nothing was written.
    pub(crate) fn record_backfilled_key_values(
        &self,
        project_id: &str,
        started_at: &str,
        record: &crate::key_values::KeyValueRecord,
    ) -> Result<bool, std::io::Error> {
        let stored = self
            .inspections
            .record_key_values(project_id, started_at, record.clone())?;
        let mut guard = self.last_scan.lock().unwrap_or_else(|e| e.into_inner());
        let in_memory = match guard.get_mut(project_id) {
            Some(report) if report.provenance.started_at == started_at => {
                report.ledger.record_key_values(record.clone());
                true
            }
            _ => false,
        };
        drop(guard);
        self.jobs.record_key_values(project_id, started_at, record);
        Ok(stored || in_memory)
    }

    /// Retrieve the most recently completed scan, regardless of which project it belonged to.
    ///
    /// ISOLATION (A5): this was a last-resort fallback in `active_project_context`, but it
    /// leaked one project's scan into another's chat grounding, so all production call sites
    /// were removed. The `recent_scan` field is still written on scan completion and this
    /// accessor is retained for the isolation regression tests (which assert the data exists
    /// yet does NOT surface cross-project). Not called from production code by design.
    /// Returns a clone so callers do not hold the lock across await points.
    /// Fail-soft on lock poisoning: returns `None` rather than panicking.
    #[allow(dead_code)]
    pub(crate) fn get_recent_scan(&self) -> Option<crate::onboard::ScanReport> {
        let guard = self.recent_scan.lock().unwrap_or_else(|e| e.into_inner());
        guard.clone()
    }

    /// Drop the in-memory copies of a project's last completed scan: its entry in `last_scan`,
    /// and the project-agnostic `recent_scan` when that scan covered one of the project's repos
    /// (it may be this project's). Returns how many copies were dropped. Used when a project and
    /// all its data are deleted; the persisted inspections are removed by the caller.
    pub(crate) fn forget_project_scans(&self, project_id: &str, repos: &[String]) -> usize {
        let mut dropped = 0;
        let mut last = self.last_scan.lock().unwrap_or_else(|e| e.into_inner());
        if last.remove(project_id).is_some() {
            dropped += 1;
        }
        drop(last);
        let mut recent = self.recent_scan.lock().unwrap_or_else(|e| e.into_inner());
        let covers_project = recent.as_ref().is_some_and(|r| {
            r.repos
                .iter()
                .any(|scanned| repos.iter().any(|own| own.eq_ignore_ascii_case(scanned)))
        });
        if covers_project {
            *recent = None;
            dropped += 1;
        }
        dropped
    }

    /// Build state seeded with the representative spine + seeded open clarifications,
    /// native provider. Used by tests and the creds-free demo default.
    pub fn seeded() -> Self {
        let mut state = Self::new(Arc::new(InMemoryStoryStore::seeded()));
        state.clarifications = ClarificationStore::seeded();
        state.routines = RoutineStore::seeded();
        state
    }

    /// A clean-slate state whose file-backed stores all live under `dir` (the `camerata`
    /// directory itself, i.e. what `<data_dir>/camerata` is in production). Opens ONLY the JSON
    /// stores, with an in-memory credential store and no SQLite logs, so it needs no async
    /// runtime and never touches the keychain or the real per-user directory. This is the
    /// "restart" seam for end-to-end tests: build a state on a temp dir, drop it, build another
    /// on the same dir, and everything persisted is what the second one sees.
    pub fn from_data_dir(dir: &std::path::Path) -> Self {
        let mut state = Self::new(Arc::new(InMemoryStoryStore::new()));
        state.open_json_stores(dir);
        // Only the data dir is known: nothing outside it (no CLI cache dir, no Claude Code
        // folder) can be touched unless the caller installs roots with `with_storage_roots`.
        state.storage_roots = Arc::new(crate::client_source::storage::StorageRoots {
            data_dir: Some(dir.to_path_buf()),
            ..Default::default()
        });
        state
    }

    /// Replace where network git steps go. Test seam (see [`crate::client_source::remote`]).
    #[must_use]
    pub fn with_git_remotes(mut self, remotes: crate::client_source::remote::GitRemotes) -> Self {
        self.git_remotes = remotes;
        self
    }

    /// Replace the locations source deletion may touch besides the checkout. The test seam that
    /// confines every deletion to a temp directory; production installs the real roots in
    /// [`AppState::from_env`] and never calls this.
    #[must_use]
    pub fn with_storage_roots(
        mut self,
        roots: crate::client_source::storage::StorageRoots,
    ) -> Self {
        self.storage_roots = Arc::new(roots);
        self
    }

    /// This state with every switched-off part switched on: the one way for a test to use them.
    pub fn with_all_features(mut self) -> Self {
        self.feature_flags = crate::feature_flags::FeatureFlags::all_on();
        self
    }

    /// Replace the scheduler entry's host (#794): a temporary home folder and a recording launchd
    /// in tests. Production installs the real one in [`AppState::from_env`] and never calls this.
    #[must_use]
    pub fn with_scheduler_host(mut self, host: crate::scheduler_entry::SchedulerHost) -> Self {
        self.scheduler = Arc::new(host);
        self
    }

    /// The scheduler entry's host (#794).
    pub(crate) fn scheduler_host(&self) -> Arc<crate::scheduler_entry::SchedulerHost> {
        self.scheduler.clone()
    }

    /// Replace where the scan tools are provisioned and downloaded from. The test seam that
    /// serves fake tools from memory; production never calls this.
    #[must_use]
    pub fn with_tool_env(mut self, tools: crate::pinned_tools::ToolEnv) -> Self {
        self.tool_env = Some(tools);
        self
    }

    /// Why Camerata does not run on this machine (an Intel Mac: the owner's ruling on #587), from
    /// this state's tool environment or, when it has none, this machine. Every app route that
    /// asks a model checks it first.
    pub fn machine_refusal(&self) -> Option<&'static str> {
        crate::pinned_tools::platform::run_machine_refusal(self.tool_env.as_ref())
    }

    /// The scan tool environment this state's scans use.
    pub fn scan_tool_env(&self) -> Result<crate::pinned_tools::ToolEnv, String> {
        match &self.tool_env {
            Some(tools) => Ok(tools.clone()),
            None => crate::pinned_tools::ToolEnv::product(),
        }
    }

    /// Open every JSON-file-backed store under `dir`. The single list of those stores: both
    /// [`AppState::from_env`] and [`AppState::from_data_dir`] go through here, and the
    /// purge-completeness test reads this function's source to prove every store it opens is
    /// accounted for in `client_source::KNOWN_STORAGE_LOCATIONS`.
    fn open_json_stores(&mut self, dir: &std::path::Path) {
        self.projects = crate::project::ProjectStore::load_or_new(dir.join("projects.json"));
        self.settings = crate::settings::SettingsStore::load_or_new(dir.join("settings.json"));
        // Provider-safety session-scoped reset (Pass 2 §3): `safe_mode` must never
        // survive a restart as OFF, even though it's otherwise persisted alongside the
        // rest of `Settings`. See `SettingsStore::reset_provider_policy_to_safe_on_startup`
        // for the full mechanism note — this is the one call site.
        self.settings.reset_provider_policy_to_safe_on_startup();
        // No backend env hydration anymore (`docs/design/2026-09-22_per-project-backend.md`):
        // there is no `CAMERATA_LLM_BACKEND` env var to hydrate. Every project-scoped call
        // resolves its `Llm` from `project.backend` and the chat path from
        // `state.settings.chat_backend()`, both read directly at the call seam.
        self.draft = crate::draft::DraftStore::at(
            dir.join("onboarding-draft.json"),
            &self
                .projects
                .list()
                .into_iter()
                .map(|p| p.id)
                .collect::<Vec<_>>(),
        );
        self.uow = crate::uow::UowStore::at(dir.join("uow.json"));
        // Clarifications persist too: every open structured question is a resumable
        // pause point, so the user can leave and come back to any unanswered question
        // (and answered ones stay on the record). Survives restarts; safe to delete.
        self.clarifications =
            crate::clarify::ClarificationStore::at(dir.join("clarifications.json"));
        // Phase 3b: resume contexts for runs paused on a clarification persist next to
        // the clarify store, so a parked run can still resume after a restart.
        self.clarify_resume =
            crate::clarify_resume::ClarifyResumeStore::at(dir.join("clarify-resume.json"));
        // The story spine must persist too: a UoW references its story by id, and
        // /api/uows resolves the WorkItem from the spine. An in-memory spine meant
        // restored UoWs rendered blank (and couldn't be run). Persist it alongside.
        self.stories = Arc::new(InMemoryStoryStore::at(dir.join("stories.json")));
        // Routines persist too, so a scheduled governed run an architect set up
        // survives a restart instead of being lost on every launch.
        self.routines = RoutineStore::at(dir.join("routines.json"));
        // Open human-review escalations survive a restart so a blocked routine isn't
        // silently un-blocked by quitting the app.
        self.escalations = crate::escalation::EscalationStore::at(dir.join("escalations.json"));
        self.checkpoints = crate::checkpoint::CheckpointStore::at(dir.join("checkpoints.json"));
        // Incremental-scan cache: per-project file fingerprints + last AI findings, so a
        // re-scan only re-audits changed files. Survives restarts; safe to delete.
        self.scan_cache =
            crate::scan_cache::ScanCacheStore::load_or_new(dir.join("scan-cache.json"));
        // Completed inspections (sealed report + provenance), one file per project. Unlike the
        // scan cache this is NOT disposable: it is what exports and the review screen are
        // built from once the client's source has been deleted.
        self.inspections = crate::inspections::InspectionStore::at(dir.join("inspections"));
        // The reviewer's decisions, one file per project beside the inspections. Not disposable:
        // a decision is the reviewer's work, and the release gate reads it.
        self.decisions = crate::decisions::DecisionStore::at(dir.join("decisions"));
        // The holds the client-export evidence re-check found, beside the decisions. Not
        // disposable: a hold carries the time it was first recorded, which decides what releases it.
        self.recheck_holds = crate::export_recheck::RecheckHoldStore::at(dir.join("recheck-holds"));
        // The reviewer's edits, beside the decisions. Not disposable either.
        self.edits = crate::edits::EditStore::at(dir.join("edits"));
        self.row_chats = crate::row_chats::RowChatStore::at(dir.join("row-chats"));
        // The checks findings depend on, beside them. An older version that deletes a project
        // leaves its file here, so those go first.
        crate::checks::orphans::remove(dir);
        self.checks = crate::checks::CheckStore::at(dir.join("checks"));
        // The Engine Check's verdicts, beside the edits. Not disposable either.
        self.engine_check = crate::engine_check::EngineCheckStore::at(dir.join("engine-check"))
            .with_inspections(self.inspections.clone());
        // The proof of what source deletion removed, and when source was fetched back.
        self.source_records = crate::client_source::records::SourceRecordStore::load_or_new(
            dir.join("source-records.json"),
        );
    }

    /// Open every store of the data folder `dir` (`<data dir>/camerata`), as `serve` does.
    ///
    /// On a first launch the folder does not exist yet: it is made first (readable by this user
    /// only), so the governance event log, the feedback store and the orchestrator decision log
    /// open on a brand new data folder instead of warning that they could not (#858). When it
    /// cannot be made, that is said as an error and each store that then fails to open still
    /// warns that it could not, as before: governance events are never lost without a word.
    fn open_data_folder(&mut self, dir: &std::path::Path) {
        if !dir.exists() {
            if let Err(e) = crate::run_store::create_private_dir(dir) {
                tracing::error!(
                    path = %dir.display(),
                    error = %e,
                    "the data folder could not be made; the stores kept in it will not open"
                );
            }
        }
        self.open_json_stores(dir);
        // Central artifact store (ROUTE-A): per-story decision records + investigation
        // notes are versioned here. Opened on the same data dir as the other stores.
        // Best-effort: if the store can't be opened (no runtime handle, or sqlx error),
        // the UoW keeps its inline-decisions behaviour so the app still runs.
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let db_path = dir.join("artifacts.db");
            let opened = tokio::task::block_in_place(|| {
                handle.block_on(camerata_persistence::SqliteStore::open_path(&db_path))
            });
            if let Ok(store) = opened {
                let store: Arc<dyn camerata_persistence::ArtifactStore> = Arc::new(store);
                self.artifacts = Some(store.clone());
                self.uow = std::mem::take(&mut self.uow).with_artifacts(store);
            }

            // Enforcement-catch ledger: append-only SQLite log of every gate deny,
            // layer-2 bounce, and floor audit catch. Opened best-effort (fail-soft):
            // if it can't open, a no-op ledger is used and runs/scans are unaffected.
            let ledger_path = dir.join("enforcement_catches.db");
            self.enforcement_ledger = tokio::task::block_in_place(|| {
                handle.block_on(crate::enforcement_ledger::EnforcementLedger::open(
                    &ledger_path,
                ))
            });

            // Governance-event audit trail (Phase H1 foundation): a READABLE SQLite
            // log of a governed run's lifecycle (run started, agent steps, gate
            // verdicts, escalations, sign-off, commit/PR gates, how it finished).
            // Opened best-effort, same fail-soft pattern as the enforcement ledger
            // above: on open failure, log a warning and leave `governance_log` as
            // `None` so startup and every run/scan path is unaffected. No lifecycle
            // site calls `record_governance` yet in this phase; that instrumentation
            // is a later phase; this just wires the plumbing.
            let governance_path = dir.join("governance_events.db");
            self.governance_log = match tokio::task::block_in_place(|| {
                handle.block_on(camerata_persistence::GovernanceLog::open(&governance_path))
            }) {
                Ok(log) => {
                    tracing::info!(
                        path = %governance_path.display(),
                        "governance-event log opened"
                    );
                    Some(Arc::new(log))
                }
                Err(e) => {
                    tracing::warn!(
                        path = %governance_path.display(),
                        error = %e,
                        "governance-event log could not open; governance events will \
                         not be recorded this session"
                    );
                    None
                }
            };

            // Product-Owner feedback loop: the defect-report store (auto-capture +
            // click-to-report ingest). Opened best-effort, same fail-soft pattern as
            // the governance log above: on open failure, log a warning and leave
            // `feedback_store` as `None` so startup and every request path is
            // unaffected (the endpoints degrade to `{ ok: false, ... }` / empty
            // lists rather than a 500).
            let feedback_path = dir.join("feedback.db");
            self.feedback_store = match tokio::task::block_in_place(|| {
                handle.block_on(camerata_persistence::FeedbackStore::open(&feedback_path))
            }) {
                Ok(store) => {
                    tracing::info!(
                        path = %feedback_path.display(),
                        "feedback store opened"
                    );
                    Some(Arc::new(store))
                }
                Err(e) => {
                    tracing::warn!(
                        path = %feedback_path.display(),
                        error = %e,
                        "feedback store could not open; defect reports will not be \
                         recorded this session"
                    );
                    None
                }
            };

            // The confidence engine's decision + calibration store. Opened
            // best-effort, same fail-soft pattern as the stores above: on open
            // failure, log a warning and leave `orchestrator_decisions` as `None`
            // so startup is unaffected (no lifecycle site calls
            // `record_orchestrator_decision` yet; that instrumentation is the
            // orchestrator-loop phase; this just wires the plumbing).
            let orchestrator_decisions_path = dir.join("orchestrator_decisions.db");
            self.orchestrator_decisions = match tokio::task::block_in_place(|| {
                handle.block_on(camerata_persistence::OrchestratorDecisionLog::open(
                    &orchestrator_decisions_path,
                ))
            }) {
                Ok(log) => {
                    tracing::info!(
                        path = %orchestrator_decisions_path.display(),
                        "orchestrator-decision log opened"
                    );
                    Some(Arc::new(log))
                }
                Err(e) => {
                    tracing::warn!(
                        path = %orchestrator_decisions_path.display(),
                        error = %e,
                        "orchestrator-decision log could not open; decisions will not \
                         be recorded this session"
                    );
                    None
                }
            };
        }
    }

    /// The REAL runtime state: a CLEAN SLATE (no seeded stories, clarifications,
    /// or routines) plus the provider selected from the environment (GitHub when
    /// `CAMERATA_GITHUB_TOKEN` is set, native otherwise). This is what `serve`
    /// uses, so the running app starts empty and fills only from real activity
    /// (adopting a tracker story, onboarding a repo) — nothing fake to mislead a
    /// connection test. `seeded()` remains for tests and the canned demos.
    pub fn from_env() -> Self {
        let mut state = Self::new(Arc::new(InMemoryStoryStore::new()));
        // The real credential store is installed FIRST so the provider is selected from the
        // GitHub token saved in the app (env only as the fallback), not from env alone.
        state.credential_store = Arc::new(crate::credentials::KeyringCredentialStore);
        state.provider = crate::provider::ProviderCell::new(ProviderHandle::from_credentials(
            state.credential_store.as_ref(),
        ));
        // Projects (their configs + pointers, NOT repo contents) persist across
        // launches in the per-user data dir, so an architect's projects survive a
        // restart. Falls back to an in-memory store if the data dir can't be
        // resolved (the app still runs; it just won't persist that session).
        if let Some(dir) = crate::app_dirs::camerata_dir() {
            state.open_data_folder(&dir);
        }
        // Feature flags: load from .camerata/features.toml (CWD-relative) with env
        // overrides applied on top. Loaded last so the flags are available to every
        // handler via AppState from first request. Infallible: missing config = defaults.
        state.feature_flags = crate::feature_flags::FeatureFlags::load();
        // The ONE place the real home, cache and Claude Code locations are installed: source
        // deletion removes copies of client code from exactly these.
        state.storage_roots =
            Arc::new(crate::client_source::storage::StorageRoots::from_environment());
        // The ONE place the real scheduler entry host is installed (#794): the owner's home
        // folder, the `camerata` program beside this server and `launchctl` on the Mac.
        state.scheduler = Arc::new(crate::scheduler_entry::SchedulerHost::production());
        // (The production credential store, the OS keychain, was installed at the top of this
        // function so the provider could be chosen from the GitHub token saved in the app.)
        // NOTE: the Anthropic API key is deliberately NOT copied into process env here (or
        // anywhere). Every model client reads it through `credentials::anthropic_api_key`
        // (credential store first, `ANTHROPIC_API_KEY` env as the fallback) at the moment it
        // is built, so a key saved in the app takes effect on the next call with no restart
        // and no process-global env write.
        state
    }
}

/// One enforced gate rule, as the cockpit inspector renders it.
#[derive(Debug, Serialize)]
pub struct RuleDto {
    /// The rule id (e.g. `SEC-NO-HARDCODED-SECRETS-1`).
    pub id: String,
    /// The human-readable statement of what the rule denies.
    pub statement: String,
}

/// Build the router for a given state. Separated from [`serve`] so it can be
/// exercised in tests without binding a socket.
pub fn router(state: AppState) -> Router {
    router_listening_on(state, None, data_folder_id::no_folder())
}

/// [`router`] for a server that listens on `bound` (`host:port`), which names it in requests
/// besides the loopback names (see [`request_origin`]), on the data folder that answers to `folder`.
fn router_listening_on(
    state: AppState,
    bound: Option<&str>,
    folder: data_folder_id::Names,
) -> Router {
    let bound: Option<Arc<str>> = bound.map(Arc::from);
    // The dev loop's Python check runs Camerata's pinned ruff (#587).
    crate::pinned_tools::register_ruff_for_layer2_checks();
    // The operations that scan or write into a repo's source answer `409 source_deleted` when a
    // repo in their scope had its source deleted, before any handler tries to read the folder.
    let source_gate = axum::middleware::from_fn_with_state(
        state.clone(),
        crate::client_source::resolution::scope_gate,
    );
    // Every route that can send code to a repository refuses on a client engagement, before its
    // handler runs (#785). Layered INSIDE the source gate, so a deleted source is still reported
    // first. The list is `client_delivery::GUARDED_ROUTES`.
    let delivery_gate =
        axum::middleware::from_fn_with_state(state.clone(), crate::client_delivery::delivery_gate);
    Router::new()
        .route("/api/health", get(health))
        .route("/api/rules", get(rules))
        .route("/api/corpus-rules", get(corpus_rules))
        .route("/api/stories", get(stories))
        .route("/api/stories/:id/run", post(start_run))
        .route("/api/runs/:id", get(get_run))
        .route("/api/runs/:id/cancel", post(cancel_run))
        .route("/api/runs/:id/agents", get(get_run_agents))
        .route("/api/runs/:id/provenance", get(get_run_provenance))
        .route("/api/runs/:id/sign-off", post(sign_off_run))
        // Governance-event audit trail read path (Phase H3): per-run + cross-run recent.
        .route("/api/runs/:id/events", get(get_run_events))
        .route("/api/governance/events", get(recent_governance_events))
        // Product-Owner feedback loop: defect-report ingest + read + status update.
        .route("/api/feedback", post(submit_feedback))
        .route("/api/projects/:id/feedback", get(project_feedback))
        .route("/api/feedback/recent", get(recent_feedback))
        .route("/api/feedback/:id/status", post(update_feedback_status))
        .route(
            "/api/stories/:id/clarifications",
            get(list_clarifications).post(post_clarification),
        )
        .route(
            "/api/clarifications/:cid/answer",
            post(answer_clarification),
        )
        .route("/api/clarifications", get(list_open_clarifications))
        .route("/api/projects", get(list_projects).post(create_project))
        .route("/api/apps", post(create_app))
        .route("/api/projects/import", post(import_project))
        .route(
            "/api/projects/active",
            get(active_project).post(set_active_project),
        )
        .route("/api/projects/:id/export", get(export_project))
        .route("/api/projects/:id", axum::routing::delete(delete_project))
        .route(
            "/api/projects/:id/ruleset",
            get(export_project_ruleset).post(import_project_ruleset),
        )
        .route("/api/projects/:id/reconcile", post(reconcile_project))
        .route(
            "/api/projects/:id/emit",
            post(emit_project).layer(delivery_gate.clone()),
        )
        // Writes into every repo's local clone (and clones a missing one): turned away with
        // `409 source_deleted` when any repo of the project had its source deleted.
        .route(
            "/api/projects/:id/emit-local",
            post(emit_project_local).layer(source_gate.clone()),
        )
        .route("/api/projects/:id/custom", post(add_custom_rule))
        .route("/api/projects/:id/custom/delete", post(delete_custom_rule))
        // Model-tiering: read/write the project's fast/balanced/strongest/vision model bindings (#63).
        .route("/api/projects/:id/tier-map", post(set_tier_map))
        // Designer (vision) band toggle: enable/disable the vision band for this project.
        .route("/api/projects/:id/vision-enabled", post(set_vision_enabled))
        .route("/api/projects/:id/product-brief", post(set_product_brief))
        .route("/api/projects/:id/client-name", post(set_client_name))
        .route(
            "/api/projects/:id/operating-principles",
            post(set_operating_principles),
        )
        .route("/api/projects/:id/memory", post(add_memory))
        .route(
            "/api/projects/:id/memory/:eid",
            post(patch_memory).delete(delete_memory),
        )
        // Per-step model config: set the model for one NON-FLEET AI step on this project.
        .route("/api/projects/:id/step-models", post(set_step_model))
        // Per-project backend (docs/design/2026-09-22_per-project-backend.md): Cli | Api.
        .route("/api/projects/:id/backend", post(set_backend_handler))
        .route(
            "/api/projects/:id/client-engagement",
            post(set_client_engagement_handler),
        )
        .route(
            "/api/projects/:id/scan-exclusions",
            post(set_scan_exclusions_handler),
        )
        .route(
            "/api/projects/:id/scan-exclusions/add",
            post(add_scan_exclusion_handler),
        )
        .route(
            "/api/projects/:id/scan-exclusions/remove",
            post(remove_scan_exclusion_handler),
        )
        // The scheduler entry (#794): one per Mac, installed and removed only on the owner's
        // click in the Schedule health view.
        .route(
            camerata_api_types::scheduler_entry::ROUTE,
            get(crate::scheduler_entry::routes::get_entry),
        )
        .route(
            camerata_api_types::scheduler_entry::INSTALL_ROUTE,
            post(crate::scheduler_entry::routes::install_entry),
        )
        .route(
            camerata_api_types::scheduler_entry::REMOVE_ROUTE,
            post(crate::scheduler_entry::routes::remove_entry),
        )
        // Every limit the console uses (#673): read and saved per project.
        .route(
            "/api/projects/:id/limits",
            get(get_project_limits).post(save_project_limits),
        )
        // Stall-detection thresholds: per-project idle timeout config.
        .route(
            "/api/projects/:id/stall-thresholds",
            post(set_stall_thresholds_handler),
        )
        // Audit-integrated alternative recommendation (docs/design/2026-09-22_audit-
        // integrated-alternatives.md): batched targeted rescan of operator-overridden
        // multi-option rules, and persisting the current per-rule selection.
        .route(
            "/api/projects/:id/rescan-alternatives",
            post(rescan_alternatives_handler).layer(source_gate.clone()),
        )
        .route(
            "/api/projects/:id/accept-alternatives",
            post(accept_alternatives_handler),
        )
        // L3 agentic code-review gate: per-project opt-in (R7).
        .route("/api/projects/:id/l3-review", post(set_l3_review_handler))
        // Work hierarchy schema (design-page work-type graph): read (GET) + replace (POST).
        .route(
            "/api/projects/:id/hierarchy",
            get(get_hierarchy_handler).post(set_hierarchy_handler),
        )
        // Model Efficiency Profile: preview (GET) and apply (POST).
        .route(
            "/api/projects/:id/model-profile/preview",
            get(preview_model_profile),
        )
        .route("/api/projects/:id/model-profile", post(apply_model_profile))
        // VCS-gate process-rule configuration + auditable bypass (issue #65).
        .route(
            "/api/projects/:id/process-rule-config",
            get(get_process_rule_config).post(set_process_rule_config_handler),
        )
        .route("/api/projects/:id/vcs-gate/bypass", post(vcs_gate_bypass))
        .route("/api/provider", get(provider_info))
        .route("/api/connections", get(connections_status))
        .route("/api/notifications", get(notifications_feed))
        .route("/api/stories/adopt", post(adopt_story))
        // GitHub Issue intake (#20): list a repo's open issues, then adopt one onto the spine.
        .route("/api/github/issues", get(github_issues_list))
        .route("/api/stories/adopt-issue", post(adopt_issue))
        .route(
            "/api/onboard/scan",
            post(onboard_scan).layer(source_gate.clone()),
        )
        .route(
            "/api/onboard/audit/start",
            post(onboard_audit_start).layer(source_gate.clone()),
        )
        .route(
            "/api/onboard/preflight",
            post(preflight::onboard_preflight).layer(source_gate.clone()),
        )
        .route(
            "/api/onboard/plan",
            post(onboard_plan).layer(source_gate.clone()),
        )
        .route("/api/onboard/audit/job/:id", get(onboard_audit_job))
        .route("/api/onboard/audit/job/:id/cancel", post(cancel_audit_job))
        // Saved inspections: one namespace, distinct from the agent runs under /api/runs. The two
        // `/api/runs/:id/plan|resume` paths the first cockpit build called stay as aliases of the
        // same handlers for one release; the cockpit itself now calls /api/inspections.
        .route("/api/inspections", get(list_saved_inspections))
        .route(
            "/api/projects/:id/decisions",
            // A draft migration carries every old disposition at once (`body_limit`, #1579).
            get(crate::decisions::routes::get_decisions).merge(crate::body_limit::limited(
                post(crate::decisions::routes::post_decisions),
                crate::body_limit::DISPOSITIONS,
            )),
        )
        .route(
            "/api/projects/:id/decisions/:decision_id/revoke",
            post(crate::decisions::routes::revoke_decision),
        )
        .route(
            "/api/projects/:id/decisions/:decision_id/apply-to-kept",
            post(crate::decisions::routes::apply_to_kept),
        )
        .route(
            "/api/projects/:id/standards",
            post(crate::decisions::routes::post_standard)
                .get(crate::decisions::routes::get_standards),
        )
        .route(
            "/api/projects/:id/standards/:ruling_id/revoke",
            post(crate::decisions::routes::revoke_standard),
        )
        .route(
            "/api/projects/:id/decisions/:decision_id/needed-me",
            post(crate::decisions::routes::set_needed_me),
        )
        // The reviewer's edits, added findings, merges and splits, and the client's
        // acknowledgement of an accepted risk (design section 5).
        .route(
            "/api/projects/:id/decisions/:decision_id/client-ack",
            post(crate::edits::routes::client_ack),
        )
        .route(
            "/api/projects/:id/edits",
            get(crate::edits::routes::get_edits).post(crate::edits::routes::post_edit),
        )
        .route(
            "/api/projects/:id/client-texts",
            get(crate::edits::routes::get_client_texts)
                .post(crate::edits::routes::post_client_texts),
        )
        .route(
            "/api/projects/:id/edits/split",
            post(crate::edits::routes::post_split),
        )
        .route(
            "/api/projects/:id/edits/group-severity",
            post(crate::edits::routes::post_group_severity),
        )
        .route(
            "/api/projects/:id/edits/groups/:group_id/discard",
            post(crate::edits::routes::discard_group_severity),
        )
        .route(
            "/api/projects/:id/edits/:edit_id/reapply",
            post(crate::edits::routes::reapply_edit),
        )
        .route(
            "/api/projects/:id/edits/:edit_id/discard",
            post(crate::edits::routes::discard_edit),
        )
        .merge(crate::checks::routes::router())
        .route(
            "/api/projects/:id/added-findings",
            post(crate::edits::routes::post_added_finding),
        )
        .route(
            "/api/projects/:id/merge",
            post(crate::edits::routes::post_merge),
        )
        .route(
            "/api/projects/:id/reviewed-report",
            get(crate::edits::routes::get_reviewed_report),
        )
        .route(
            "/api/inspections/:id/delete-source",
            post(delete_run_source),
        )
        // Runs outside every project (#906, #997): listed, and imported from the app.
        .route(
            "/api/inspections/outside",
            get(crate::client_source::outside_runs::list_route),
        )
        .route(
            "/api/inspections/:id/import",
            post(crate::client_source::outside_runs::import_route),
        )
        .route("/api/inspections/:id/figures", get(inspection_figures))
        .route(
            "/api/projects/:id/inspections/:inspection/after-fixes",
            get(reinspection::after_fixes::routes::read),
        )
        .route(
            "/api/projects/:id/inspections/:inspection/after-fixes/review",
            post(reinspection::after_fixes::routes::review),
        )
        .route(
            "/api/projects/:id/inspections/:inspection/after-fixes/report",
            post(reinspection::after_fixes::routes::report),
        )
        .route("/api/inspections/:id/plan", get(run_resume_plan))
        .route("/api/inspections/:id/resume", post(run_resume_start))
        .route("/api/inspections/:id/restart", post(run_restart_start))
        .route("/api/runs/:id/plan", get(run_resume_plan))
        .route("/api/runs/:id/resume", post(run_resume_start))
        .route("/api/onboard/finding-context", get(onboard_finding_context))
        .route(
            "/api/onboard/finding-context/batch",
            post(onboard_finding_context_batch),
        )
        .route("/api/onboard/source-file", get(onboard_source_file))
        .route("/api/onboard/symbol-refs", get(onboard_symbol_refs))
        .route("/api/onboard/finding-fix", get(onboard_finding_fix))
        .route("/api/git/detect-repo", post(detect_repo))
        .route(
            "/api/git/clone",
            post(crate::add_by_url::routes::start_clone),
        )
        .route(
            "/api/git/clone/:id",
            get(crate::add_by_url::routes::read_clone),
        )
        .route("/api/gate-probe", post(gate_probe))
        .route(
            "/api/onboard/ticket",
            post(onboard_ticket).layer(delivery_gate.clone()),
        )
        .route(
            "/api/onboard/arm",
            post(onboard_arm)
                .layer(delivery_gate.clone())
                .layer(source_gate.clone()),
        )
        .route(
            "/api/onboard/apply",
            post(onboard_apply)
                .layer(delivery_gate.clone())
                .layer(source_gate.clone()),
        )
        .route(
            "/api/onboard/apply/preflight",
            post(onboard_apply_preflight).layer(source_gate.clone()),
        )
        .route(
            "/api/onboard/open-pr",
            post(onboard_open_pr)
                .layer(delivery_gate.clone())
                .layer(source_gate.clone()),
        )
        // The draft holds the whole review: its own explicit body limit (`body_limit`, #1579).
        .route(
            "/api/onboard/draft",
            get(onboard_draft_get).merge(crate::body_limit::limited(
                post(onboard_draft_save),
                crate::body_limit::DRAFT,
            )),
        )
        .route("/api/onboard/draft/clear", post(onboard_draft_clear))
        .route("/api/projects/:id/repo-health", get(project_repo_health))
        .route("/api/repo-path", post(set_repo_path))
        .route(
            "/api/onboard/ci-rules",
            post(onboard_ci_rules).layer(delivery_gate.clone()),
        )
        .route(
            "/api/projects/active/generate-ci-workflow",
            post(generate_ci_workflow),
        )
        .route("/api/onboard/greenfield", post(onboard_greenfield))
        .route("/api/onboard/complete", post(onboard_complete))
        .route("/api/projects/:id/suppressions", get(project_suppressions))
        .route(
            "/api/onboard/ignore",
            crate::body_limit::limited(post(onboard_ignore), crate::body_limit::IGNORED_FINDINGS)
                .layer(delivery_gate.clone()),
        )
        .route(
            "/api/stories/:id/clarify/suggest",
            post(suggest_clarifications),
        )
        .route("/api/stories/:id/decompose", post(decompose_propose))
        .route("/api/stories/:id/decompose/commit", post(decompose_commit))
        .route("/api/stories/:id/children", get(list_children))
        .route("/api/routines", get(list_routines).post(create_routine))
        .route("/api/routines/templates", get(list_routine_templates))
        .route(
            "/api/routines/templates/:id/instantiate",
            post(instantiate_routine_from_template),
        )
        .route("/api/routines/draft-prompt", post(draft_routine_prompt))
        .route(
            "/api/routines/:id",
            axum::routing::put(update_routine).delete(delete_routine),
        )
        .route("/api/routines/:id/enable", post(set_routine_enabled))
        .route("/api/routines/:id/provision", post(provision_routine))
        .route("/api/routines/:id/run", post(run_routine_now))
        .route("/api/routines/:id/runs", get(routine_runs))
        // Routine escalations: a blocked routine awaiting human review.
        .route(
            "/api/escalations",
            get(list_escalations).post(raise_escalation),
        )
        .route("/api/escalations/:id/chat", post(chat_escalation))
        .route("/api/escalations/:id/answer", post(answer_escalation))
        // Local workspace: the user picks a visible folder; project repos clone under
        // it, the fleet edits there, the dev runs/tests locally, then ship pushes + PRs.
        // AI: the model provider seam (CLI locally, Anthropic API in production). The
        // research chat and every AI step call models through this.
        .route("/api/chat", post(chat))
        // The architect-orchestrator's first functional turn: a change request
        // against an EXISTING scaffolded project, driven end-to-end (real LLM +
        // real governed execution seam). See `crate::orchestrator_message`.
        .route("/api/orchestrator/message", post(orchestrator_message))
        .route("/api/usage", get(usage))
        .route("/api/models", get(list_models))
        .route("/api/models/registry", get(get_model_registry))
        .route("/api/models/registry/refresh", post(refresh_model_registry))
        // Feature A (live Anthropic `/v1/models`) manual refresh — the Anthropic sibling
        // of the OpenRouter refresh route above. See `refresh_anthropic_registry`.
        .route(
            "/api/models/registry/refresh/anthropic",
            post(refresh_anthropic_registry),
        )
        // Pass 2 (provider-safety UI): the picker's data source — per-provider
        // pricing + data-policy for one model, lazily fetched on first request.
        .route("/api/models/providers", get(get_model_providers))
        .route("/api/settings", get(get_settings))
        .route("/api/settings/workspace", post(set_workspace_root))
        .route("/api/settings/chat-model", post(set_chat_model))
        .route("/api/settings/chat-backend", post(set_chat_backend_handler))
        .route("/api/settings/chat-input-cap", post(set_chat_input_cap))
        .route(
            "/api/settings/chat-context-budget",
            post(set_chat_context_budget),
        )
        .route(
            "/api/settings/chat-router-model",
            post(set_chat_router_model),
        )
        // Pass 2 (provider-safety UI): the settings-panel "Data safety" toggle + pin.
        .route(
            "/api/settings/provider-policy",
            post(set_provider_policy_handler),
        )
        .route(
            "/api/projects/:id/checkout",
            get(checkout_status).post(checkout_project),
        )
        // Derived readiness gate + "link existing local clone" (readiness-gate ADR).
        .route("/api/projects/:id/readiness", get(project_readiness))
        // Client source lifecycle (delete / re-fetch): docs/design/2026-10-24_delete-and-refetch-
        // client-source.md, section 3.
        .route(
            "/api/projects/:id/source",
            get(crate::client_source::handlers::get_source),
        )
        .route(
            "/api/projects/:id/source/records",
            get(crate::client_source::handlers::get_records),
        )
        .route(
            "/api/projects/:id/source/records/:record_id/text",
            get(crate::client_source::handlers::get_record_text),
        )
        .route(
            "/api/projects/:id/repos/:repo/source/remote",
            post(crate::client_source::refetch::remote_probe),
        )
        .route(
            "/api/projects/:id/repos/:repo/source/refetch",
            post(crate::client_source::refetch::refetch),
        )
        .route(
            "/api/projects/:id/repos/:repo/rescan-changes",
            post(crate::client_source::rescan::rescan_changes_handler),
        )
        .route(
            "/api/projects/:id/repos/:repo/source/delete-preview",
            post(crate::client_source::delete::delete_preview),
        )
        .route(
            "/api/projects/:id/repos/:repo/source/delete",
            post(crate::client_source::delete::delete),
        )
        .route(
            "/api/projects/:id/delete-all-preview",
            post(crate::client_source::delete_project::delete_all_preview),
        )
        .route(
            "/api/projects/:id/delete-all",
            post(crate::client_source::delete_project::delete_all_handler),
        )
        .route("/api/projects/:id/repos/:repo/link", post(link_repo))
        .route("/api/projects/:id/reset-onboarding", post(reset_onboarding))
        .route("/api/projects/:id/branch", post(checkout_branch))
        .route(
            "/api/projects/:id/ship",
            post(ship_repo).layer(delivery_gate.clone()),
        )
        // ── Local git controls (issue #37) ───────────────────────────────────
        .route("/api/projects/:id/git/branches", get(git_branches))
        .route("/api/projects/:id/git/log", get(git_log))
        .route("/api/projects/:id/git/status", get(git_status_endpoint))
        .route("/api/projects/:id/git/checkout", post(git_checkout))
        .route("/api/projects/:id/git/commit", post(git_commit))
        .route(
            "/api/projects/:id/git/push",
            post(git_push).layer(delivery_gate.clone()),
        )
        .route("/api/projects/:id/git/pull", post(git_pull))
        .route("/api/projects/:id/git/fetch", post(git_fetch))
        .route("/api/projects/:id/git/cherry-pick", post(git_cherry_pick))
        // ── Unit of Work (issue #39) ─────────────────────────────────────────
        // ── Provider-agnostic WorkItem + UoW layer (governed-dev surface) ─────
        // Replaces the inline owner/repo adopt-issue hack: pull all open issues
        // across the active project's repos, then create a UoW (deduped by external
        // ref) and drive it through the EXISTING governed-dev endpoints (the gate).
        .route("/api/workitems/pull", post(workitems_pull))
        .route("/api/workitems/refresh", post(workitems_refresh))
        .route(
            "/api/workitems/comment",
            post(workitems_comment).layer(delivery_gate.clone()),
        )
        .route("/api/workitems/comments", post(workitems_comments))
        .route("/api/workitems/assignees", post(workitems_assignees))
        .route(
            "/api/workitems/assign",
            post(workitems_assign).layer(delivery_gate.clone()),
        )
        .route(
            "/api/workitems/updated-check",
            post(workitems_updated_check),
        )
        .route(
            "/api/workitems/set-parent",
            post(workitems_set_parent).layer(delivery_gate.clone()),
        )
        .route("/api/me", get(me))
        .route("/api/uows", get(uows_list))
        .route("/api/uow/from-workitem", post(uow_from_workitem))
        // ── AI story authoring from a blank UoW (2026-06-22) ──────────────────
        .route("/api/uow/blank", post(uow_blank))
        .route("/api/uow/native", post(native_units::uow_native_create))
        .route("/api/uow/:story_id/author", post(uow_author))
        // ── UoW file attachments (2026-07-01) ─────────────────────────────────
        .route(
            "/api/uow/:story_id/attachments",
            get(uow_list_attachments).post(uow_add_attachment),
        )
        .route(
            "/api/uow/:story_id/attachments/:name",
            get(uow_get_attachment).delete(uow_remove_attachment),
        )
        // ── UoW Mermaid diagram (2026-07-01) ──────────────────────────────────
        .route(
            "/api/uow/:story_id/diagram",
            get(uow_get_diagram)
                .post(uow_generate_diagram)
                .delete(uow_clear_diagram),
        )
        // ── UoW mockup window (2026-07-01) ────────────────────────────────────
        .route("/api/uow/:story_id/mockup", post(uow_generate_mockup))
        // ── Design draft-tree (2026-07-01) ────────────────────────────────────
        .route("/api/designs/blank", post(design_blank))
        .route("/api/designs/:id/author", post(design_author))
        .route(
            "/api/designs/:id/nodes",
            get(design_list_nodes).post(design_materialize_nodes),
        )
        .route(
            "/api/designs/:id/nodes/:node_id",
            axum::routing::delete(design_delete_node),
        )
        .route(
            "/api/designs/:id/publish",
            post(design_publish).layer(delivery_gate.clone()),
        )
        .route("/api/designs/:id/status", post(design_set_status))
        .route("/api/designs/:id", axum::routing::delete(design_delete))
        .route("/api/projects/:id/designs", get(list_project_designs))
        .route(
            "/api/uow/:story_id/set-draft-parent",
            post(uow_set_draft_parent),
        )
        .route(
            "/api/uow/:story_id/publish",
            post(uow_publish).layer(delivery_gate.clone()),
        )
        .route("/api/uow", get(uow_list))
        .route("/api/uow/:story_id", get(uow_get).delete(uow_delete))
        .route("/api/uow/:story_id/status", post(uow_set_status))
        .route("/api/uow/:story_id/branch", post(uow_set_branch))
        .route(
            "/api/uow/:story_id/publish-repos",
            post(uow_set_publish_repos),
        )
        .route("/api/uow/:story_id/history", post(uow_append_history))
        // ── 3-phase cockpit state (#104 / #105) ───────────────────────────────
        .route(
            "/api/uow/:story_id/intake/context",
            post(uow_set_intake_context),
        )
        .route(
            "/api/uow/:story_id/intake/repos",
            post(uow_set_intake_repos),
        )
        // Per-repo Ship (R3.f / R6): push + open PR for each in-scope repo's story branch.
        // This is the multi-repo generalisation of `POST /api/uow/:story_id/pr/open`.
        .route(
            "/api/uow/:story_id/intake/ship",
            post(uow_intake_ship).layer(delivery_gate.clone()),
        )
        .route(
            "/api/uow/:story_id/investigation/chat",
            post(uow_append_investigation_chat),
        )
        .route("/api/uow/:story_id/contract", post(uow_set_contract))
        .route(
            "/api/uow/:story_id/development/chat",
            post(uow_append_development_chat),
        )
        .route("/api/uow/:story_id/meta", post(uow_set_meta))
        // ── Governed-development lifecycle (Pillar 2) ─────────────────────────
        .route("/api/uow/:story_id/decisions", post(uow_set_decisions))
        .route(
            "/api/uow/:story_id/review-findings/:index/accept",
            post(uow_accept_review_finding),
        )
        .route(
            "/api/uow/:story_id/investigation",
            get(uow_get_investigation),
        )
        .route(
            "/api/uow/:story_id/investigation/review",
            post(uow_mark_investigation_reviewed),
        )
        .route("/api/uow/:story_id/branches", post(uow_list_branches))
        .route("/api/uow/:story_id/update-branch", post(uow_update_branch))
        // ── Per-UoW PR lifecycle (Decision 2) ─────────────────────────────────
        .route(
            "/api/uow/:story_id/pr/open",
            post(uow_pr_open).layer(delivery_gate.clone()),
        )
        .route("/api/uow/:story_id/pr", get(uow_pr_get))
        .route(
            "/api/uow/:story_id/pr/comment",
            post(uow_pr_comment).layer(delivery_gate.clone()),
        )
        .route("/api/uow/:story_id/pr/resolve", post(uow_pr_resolve))
        .route(
            "/api/uow/:story_id/begin-investigation",
            post(uow_begin_investigation),
        )
        // BUG B: re-run investigation for a story ALREADY past Intake, without repeating
        // the Intake → Investigating transition (which would 409 a second call).
        .route(
            "/api/uow/:story_id/rerun-investigation",
            post(uow_rerun_investigation),
        )
        .route(
            "/api/uow/:story_id/approve-decisions",
            post(uow_approve_decisions),
        )
        // ── In-app terminal (issue #38) ───────────────────────────────────────
        // Each connection spawns a PTY-backed shell; multiple tabs = multiple ws
        // connections. No AppState needed — the handler is fully self-contained.
        .route("/api/terminal/ws", get(terminal::ws_handler))
        // ── Project-aware chat grounding (#54) ───────────────────────────────
        // Supplies the live project state (draft / scan report / ruleset summary)
        // that the Project mode chat panel injects as a system-prompt grounding
        // context. Read-only; no model call happens here.
        .route("/api/projects/active/context", get(active_project_context))
        // #454: the focused context of one finding, with a scoped, redacted read of the clone.
        .route(
            "/api/projects/:id/chat/finding",
            get(chat_finding::finding_route),
        )
        // Find a name or open a piece of a file for the chat, at the commit the finding was seen in.
        .route(
            "/api/projects/:id/chat/look-up",
            post(chat_lookup::look_up_route),
        )
        // The conversations about rows, kept on disk; no model call.
        .route(
            "/api/projects/:id/chats",
            get(row_chats::routes::list_route),
        )
        .route(
            "/api/projects/:id/chats/open",
            get(row_chats::routes::open_route),
        )
        .route(
            "/api/projects/:id/chats/ask",
            post(row_chats::routes::ask_route),
        )
        .route(
            "/api/projects/:id/chats/:chat_id/answer",
            post(row_chats::routes::answer_route),
        )
        .route(
            "/api/projects/:id/chats/:chat_id/delete",
            post(row_chats::routes::delete_route),
        )
        // ── Feature flags ─────────────────────────────────────────────────────
        .route("/api/feature-flags", get(get_feature_flags))
        // ── Development context ───────────────────────────────────────────────
        .route("/api/development/context", get(development_context))
        // ── Update detection ─────────────────────────────────────────────────
        .route("/api/updates/check", get(updates_check))
        // ── Applied-rule drift (project-scoped) ───────────────────────────────
        .route("/api/projects/:id/rule-drift", get(project_rule_drift))
        .route(
            "/api/projects/:id/rule-drift/:rule_id/accept",
            post(accept_rule_drift),
        )
        // ── Single-rule overrides ─────────────────────────────────────────────
        .route(
            "/api/projects/:id/rules/:rule_id",
            get(get_rule_override).post(set_rule_override),
        )
        .route(
            "/api/projects/:id/repos/:repo/rules/:rule_id",
            get(get_repo_rule_override).post(set_repo_rule_override),
        )
        // ── Deep-report export ────────────────────────────────────────────────
        .route("/api/projects/:id/deep-report", get(export_deep_report))
        // #1005: the key-value check of the saved inspection, offered by every export refusal
        // for a missing key-value record. Reads files and git data only: no model call.
        .route(
            "/api/projects/:id/key-value-check",
            post(crate::key_values::check_route::check_key_values),
        )
        // ── Triage log (the operator's file, never in the client package) ─────
        .route(
            concat!(
                "/api/projects/:id/",
                camerata_api_types::pkg_triage_log_file!()
            ),
            get(export_triage_log),
        )
        // ── Audit-report (PDF) export ─────────────────────────────────────────
        // The exports and the remediation plan carry the reviewer's dispositions, one per finding:
        // an explicit limit sized for the largest inspection (`body_limit`, #1579).
        .route(
            "/api/projects/:id/audit-report",
            crate::body_limit::limited(post(export_audit_report), crate::body_limit::DISPOSITIONS),
        )
        // ── Product export (PDF + Excel workbook, zipped) ─────────────────────
        .route(
            "/api/projects/:id/product-export",
            crate::body_limit::limited(post(export_product), crate::body_limit::DISPOSITIONS),
        )
        .route(
            "/api/projects/:id/product-export/progress",
            get(product_export_progress),
        )
        // ── Remediation work: inspection findings become units of work (roadmap 2c) ──
        .route(
            "/api/projects/:id/remediation/plan",
            crate::body_limit::limited(
                post(remediation::remediation_plan_preview),
                crate::body_limit::DISPOSITIONS,
            ),
        )
        .route(
            "/api/projects/:id/remediation/create",
            crate::body_limit::limited(
                post(remediation::remediation_create),
                crate::body_limit::DISPOSITIONS,
            ),
        )
        // ── App-wide credential manager ───────────────────────────────────────
        // POST /api/credentials/:name  — store a credential (body: { "value": "…" })
        // DELETE /api/credentials/:name — remove a saved credential
        // GET  /api/credentials        — list all known credentials with masked values
        .route("/api/credentials", get(list_credentials))
        .route(
            "/api/credentials/:name",
            post(set_credential).delete(delete_credential),
        )
        // A request about an unknown native-shaped (`uow-...`) unit is a 404, never a write
        // that creates a phantom unit.
        // The review read model (WO9c): the routes live in `routes/review_routes.rs`.
        .merge(crate::routes::review_routes())
        // The list of a project's saved inspections (#1189): `inspection_history.rs`.
        .merge(crate::inspection_history::routes())
        // How far every project's inspections have come, in one answer: `project_inspections.rs`.
        .merge(crate::project_inspections::routes())
        // The operator's rewrite advisory (internal only): `routes/rewrite_advisory_route.rs`.
        .merge(crate::routes::rewrite_advisory_routes())
        // The diagnostic bundle of a saved inspection: `routes/diagnostic_bundle_route.rs`.
        .merge(crate::routes::diagnostic_bundle_routes())
        // A pinned tool's reinstall (#1115): `routes/tool_reinstall_route.rs`.
        .merge(crate::routes::tool_reinstall_routes())
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::native_units::unknown_native_unit_gate,
        ))
        // A switched-off part's address answers here, before the layers and handlers above.
        .layer(axum::middleware::from_fn_with_state(
            state.feature_flags.clone(),
            crate::feature_gate::gate,
        ))
        .layer(axum::middleware::from_fn(move |req, next| {
            data_folder_id::guard(folder.clone(), req, next)
        }))
        // Outermost, so no route (a later one included) answers a web page.
        .layer(axum::middleware::from_fn(move |req, next| {
            request_origin::guard(bound.clone(), req, next)
        }))
        .with_state(state)
}

// ── OpenRouter model-registry refresh triggers ──────────────────────────────────
//
// `POST /api/models/registry/refresh` (`refresh_model_registry` below) used to have ZERO
// callers: not startup, not credential-save, no UI. A user could save a valid OpenRouter
// key and never see an OpenRouter model in any picker until they manually curled the
// refresh endpoint. Three triggers now cover it:
//   1. Startup — `spawn_startup_openrouter_refresh`, called from `serve()`.
//   2. Credential save — `trigger_openrouter_refresh_if_needed`, called from
//      `set_credential` below, gated on the saved credential being `openrouter_api_key`.
//   3. Manual — the existing `POST /api/models/registry/refresh` endpoint, now also
//      reachable from a "Refresh models" button in the UI (`crates/ui/src/credentials.rs`).

/// Startup trigger (1 of 3). Fire-and-forget a best-effort OpenRouter registry refresh at
/// boot so a previously-saved key populates the picker without a manual POST. Spawned so
/// it never blocks server start; graceful when no key is configured because
/// `ModelRegistry::try_refresh_from_store` itself no-ops (no HTTP call, no error) in that
/// case — see `try_refresh_from_store_is_a_graceful_noop_with_no_key_configured` in
/// `crates/llm/src/model_registry.rs`, which exercises that exact no-key path directly and
/// synchronously (this function only wraps it in `tokio::spawn`, which cannot itself
/// panic, so there is nothing further to unit-test here without racing the task).
fn spawn_startup_openrouter_refresh(state: &AppState) {
    let model_registry = state.model_registry.clone();
    let credential_store = state.credential_store.clone();
    tokio::spawn(async move {
        model_registry
            .try_refresh_from_store(credential_store.as_ref())
            .await;
    });
}

/// True when saving credential `name` should trigger an OpenRouter model-registry
/// refresh. Extracted as its own pure, synchronous predicate — separate from
/// [`trigger_openrouter_refresh_if_needed`] — so the name-matching decision is testable
/// with a plain `assert!`, with no tokio runtime and no risk of a live network call.
fn is_openrouter_credential(name: &str) -> bool {
    name == crate::credentials::OPENROUTER_API_KEY
}

/// Credential-save trigger (2 of 3). Call after a credential write succeeds in
/// `set_credential`. When `name` is `openrouter_api_key`, fire-and-forget a registry
/// refresh so models populate immediately without a restart; any other credential name is
/// a no-op. Returns whether a refresh was scheduled, purely so tests can assert the
/// dispatch decision synchronously without awaiting (and thereby racing, or risking a live
/// HTTP call from) the spawned task itself — the task is never awaited here or by callers.
fn trigger_openrouter_refresh_if_needed(
    name: &str,
    model_registry: &crate::model_registry::ModelRegistry,
    credential_store: Arc<dyn crate::credentials::CredentialStore>,
) -> bool {
    if !is_openrouter_credential(name) {
        return false;
    }
    let registry = model_registry.clone();
    tokio::spawn(async move {
        registry
            .try_refresh_from_store(credential_store.as_ref())
            .await;
    });
    true
}

// ── Live Anthropic model-registry refresh triggers (Feature A) ──────────────────
//
// Mirrors the OpenRouter trigger trio immediately above, one-for-one, for the live
// Anthropic `/v1/models` catalog. See `docs/design/2026-08-27_backend-safety-and-live-
// models.md`'s Feature A section.
//   1. Startup — `spawn_startup_anthropic_refresh`, called from `serve()`.
//   2. Credential save — `trigger_anthropic_refresh_if_needed`, called from
//      `set_credential` below, gated on the saved credential being `anthropic_api_key`.
//   3. Manual — `POST /api/models/registry/refresh/anthropic`
//      (`refresh_anthropic_registry`), reachable from the "Refresh models" button beside
//      the Anthropic key field in `crates/ui/src/credentials.rs`.

/// Startup trigger (1 of 3). Fire-and-forget a best-effort live-Anthropic registry
/// refresh at boot so a previously-saved key populates the picker without a manual POST.
/// Spawned so it never blocks server start; graceful when no key is configured because
/// `ModelRegistry::try_refresh_anthropic_from_store` itself no-ops (no HTTP call, no
/// error) in that case.
fn spawn_startup_anthropic_refresh(state: &AppState) {
    let model_registry = state.model_registry.clone();
    let credential_store = state.credential_store.clone();
    tokio::spawn(async move {
        model_registry
            .try_refresh_anthropic_from_store(credential_store.as_ref())
            .await;
    });
}

/// True when saving credential `name` should trigger a live-Anthropic model-registry
/// refresh. Mirrors [`is_openrouter_credential`].
fn is_anthropic_credential(name: &str) -> bool {
    name == crate::credentials::ANTHROPIC_API_KEY
}

/// Credential-save trigger (2 of 3). Call after a credential write succeeds in
/// `set_credential`. When `name` is `anthropic_api_key`, fire-and-forget a live-Anthropic
/// registry refresh so the picker's model list populates immediately without a restart;
/// any other credential name is a no-op. Returns whether a refresh was scheduled, mirroring
/// [`trigger_openrouter_refresh_if_needed`]'s synchronous-assert-friendly contract.
fn trigger_anthropic_refresh_if_needed(
    name: &str,
    model_registry: &crate::model_registry::ModelRegistry,
    credential_store: Arc<dyn crate::credentials::CredentialStore>,
) -> bool {
    if !is_anthropic_credential(name) {
        return false;
    }
    let registry = model_registry.clone();
    tokio::spawn(async move {
        registry
            .try_refresh_anthropic_from_store(credential_store.as_ref())
            .await;
    });
    true
}

/// Start the routine auto-fire scheduler, unless routines are switched off.
pub(crate) fn start_routine_scheduler(state: &AppState) -> Option<tokio::task::JoinHandle<()>> {
    state
        .feature_flags
        .is_on(camerata_api_types::features::Feature::Routines)
        .then(|| {
            crate::auto_fire::spawn_routine_scheduler(
                state.routines.clone(),
                state.escalations.clone(),
                state.source_ops.clone(),
            )
        })
}

/// The lock that makes this the one server of its data folder
/// ([`camerata_api_types::server_lock`]). Ends the process when another server has it.
fn only_server_or_exit() -> Option<std::fs::File> {
    use camerata_api_types::server_lock;
    let path = server_lock::path()?;
    // The app names itself. The name also reaches what the server runs, such as the terminal, and a
    // server a person starts there is not the app's.
    let app = std::env::var(server_lock::APP_PID_ENV)
        .ok()
        .and_then(|pid| pid.parse().ok());
    #[cfg(unix)]
    let app = app.filter(|pid| *pid == std::os::unix::process::parent_id());
    let holder = server_lock::Holder {
        app,
        server: std::process::id(),
        commit: ENGINE_COMMIT.map(str::to_string),
        state_dir: Some(scan_cache::state_dir::dir().display().to_string()),
    };
    match server_lock::take(&path, &holder) {
        Ok(Some(lock)) => Some(lock),
        Ok(None) => {
            eprintln!(
                "camerata-server: another server already runs on this data folder ({}). Quit it \
                 first, or set CAMERATA_DATA_DIR to another folder.",
                path.display()
            );
            std::process::exit(server_lock::ALREADY_RUNNING_EXIT);
        }
        // A disk that knows no locks: go on as before there was one.
        Err(e) => {
            tracing::warn!("no lock on the data folder ({}): {e}", path.display());
            None
        }
    }
}

/// Bind `addr` and serve. The same entry point runs locally and in the cloud. The
/// provider is selected from the environment, so setting the GitHub vars switches the
/// whole BFF onto a real repo with no code change.
pub async fn serve(addr: &str) -> anyhow::Result<()> {
    // Before anything is read, swept or started: two servers on one data folder would write over
    // each other. Held until the process ends.
    let _only_server = only_server_or_exit();
    // A `claude` call's system prompt file is removed when the call ends, or at shutdown
    // (`kill_inflight_claude`). A SIGKILL, a crash or a power cut skips both: remove what a dead
    // process left, so client data never outlives the process that wrote it. It is per call, so
    // this and the shutdown removal are the whole lifecycle: deleting a project's client source
    // or the project itself has no such file to find (none is kept between calls).
    let swept = camerata_api_types::claude_cli::sweep_leftover_system_prompts();
    if swept > 0 {
        println!("removed {swept} leftover system prompt folder(s) from an earlier run");
    }
    // Each process's empty working folder for `claude` calls outlives it (#82): remove the ones
    // a gone process left.
    let swept = camerata_api_types::claude_cli::sweep_leftover_empty_cwds();
    if swept > 0 {
        println!("removed {swept} leftover empty working folder(s) from an earlier run");
    }
    // A scan's private copy of a repository (its mirror) is removed when the scan ends. A process
    // killed while its tools run skips that, so the copy of the client's source would outlive it
    // until some later scan swept it: remove what a dead process left, keeping the mirror of any
    // run still alive. Before anything here starts a scan.
    let swept = scan_mirror::sweep_leftover_at_start().await;
    if swept > 0 {
        println!("removed {swept} leftover scan mirror folder(s) from an earlier run");
    }
    let state = AppState::from_env();

    // OpenRouter model-registry refresh, trigger 1 of 3 (startup). The other two are the
    // post-credential-save trigger in `set_credential` and the manual "Refresh models" UI
    // button (`POST /api/models/registry/refresh`, unchanged). Before this, NOTHING ever
    // called the refresh automatically: a previously-saved key sat unused until someone
    // manually hit the refresh endpoint. Spawned (never blocks server start) and graceful
    // when no key is configured — `try_refresh_from_store`'s own guard returns `false`
    // immediately with no HTTP call in that case, so a fresh install neither errors nor
    // spams logs. See `try_refresh_from_store_is_a_graceful_noop_with_no_key_configured`
    // in `crates/llm/src/model_registry.rs` for the direct, non-racy test of that contract.
    spawn_startup_openrouter_refresh(&state);

    // Live Anthropic model-registry refresh (Feature A), trigger 1 of 3 (startup) — the
    // one-for-one Anthropic sibling of the OpenRouter startup refresh directly above. See
    // the block above `serve()` and `docs/design/2026-08-27_backend-safety-and-live-
    // models.md`. Graceful when no Anthropic key is configured (no-op, no HTTP call).
    spawn_startup_anthropic_refresh(&state);

    // Corpus freshness: ONE non-fatal log line if any rule domain is overdue, due soon, or has
    // never been confirmed by a sweep (design: docs/design/2026-10-20_corpus-staleness-check.md).
    // Spawned so it never delays binding the port; operator-only, never on a scan/export path.
    tokio::spawn(crate::corpus_freshness::log_at_startup());

    // Background event-ingest pollers (tracker events -> notification feed -> UI
    // toasts). Cadences are env-configurable; see crate::notify. Spawned here, not
    // in `router`, so unit tests that build the router don't start background work.
    // Background work of a switched-off part does not start.
    use camerata_api_types::features::Feature;
    let governed = state.feature_flags.is_on(Feature::GovernedDevelopment);
    if governed {
        crate::notify::spawn_tracker_poller(state.provider.clone(), state.notifications.clone());
        crate::notify::spawn_deploy_poller(state.notifications.clone());
    }

    // Auto-fire scheduler: runs provisioned + enabled routines when their schedule
    // comes due. Cadence: CAMERATA_ROUTINE_TICK_SECS (default 60).
    let _scheduler = start_routine_scheduler(&state);

    // Stall sweep (LIFECYCLE-6): periodically auto-cancel AUTONOMOUS runs that have stalled
    // (no activity past the active project's routine threshold). Watched runs stay alert-only.
    // Spawned here (not in `router`) so tests that build the router don't auto-cancel runs.
    // Cadence: CAMERATA_STALL_SWEEP_SECS (default 30).
    if governed || state.feature_flags.is_on(Feature::Routines) {
        crate::stall_sweep::spawn_stall_sweep(
            state.runs.clone(),
            state.projects.clone(),
            state.governance_log.clone(),
        );
    }

    // Per-UoW worktree housekeeping (Decision 1): on startup, prune stale worktree admin
    // records from every known repo clone AND remove worktrees for UoWs that are already
    // in a terminal state (SignedOff). Two cleanup passes, both best-effort + non-blocking:
    //
    //   Pass 1 — Terminal-state sweep (disk-safety, 2026-06-22): for every SignedOff UoW
    //   that still has a branch, remove its worktree. This reclaims leaked worktrees from
    //   crashes/kills that happened BETWEEN sign-off and the on-sign-off teardown, and from
    //   sessions that pre-dated the per-stage teardown feature. Conservative: only removes
    //   worktrees for UoWs explicitly in SignedOff state; branches are left intact (they may
    //   still back a PR). Note: with the current lifecycle (SignedOff is the only terminal
    //   stage), this is sufficient. If future stages add Abandoned/Failed variants, extend
    //   the filter here.
    //
    //   Pass 2 — Admin-record prune (Decision 1 original): `git worktree prune` drops admin
    //   records for worktrees whose directories were removed out-of-band (e.g. by the sweep
    //   above, or by the user manually). Always runs even when pass 1 is skipped.
    if governed {
        let projects = state.projects.clone();
        let settings = state.settings.clone();
        let uow_store = state.uow.clone();
        tokio::spawn(async move {
            let workspace_root = settings.workspace_root();
            let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

            // Pass 1: remove worktrees for terminal-state (SignedOff) UoWs.
            //
            // ISOLATION: only sweep UoWs whose repo belongs to a known project. The
            // global `list()` would resolve and act on every project's UoWs even when
            // none is active/onboarded; scope to the union of all projects' in-scope
            // repos via `list_for_repos`, and skip the pass entirely when there are
            // no project repos to sweep. This is a REPO-ONLY sweep (not a single active
            // project's view): use `list_for_repos`, NOT `list_for_project`. Blank drafts
            // have no worktree and no resolvable repo, so they must be excluded here.
            let project_repos: Vec<String> =
                projects.list().into_iter().flat_map(|p| p.repos).collect();
            let scoped_uows = if project_repos.is_empty() {
                Vec::new()
            } else {
                uow_store.list_for_repos(&project_repos)
            };
            for uow in scoped_uows {
                if uow.stage != crate::lifecycle::UowStage::SignedOff {
                    continue;
                }
                let Some(branch) = uow.branch.as_deref().filter(|b| !b.trim().is_empty()) else {
                    continue;
                };
                let Some(repo) = uow.repo().map(str::to_string) else {
                    continue;
                };
                let override_path = settings.repo_path(&repo);
                let Some(clone) = crate::workspace::resolve_repo_dir(
                    override_path.as_deref(),
                    workspace_root.as_deref(),
                    &repo,
                ) else {
                    continue;
                };
                // Best-effort: errors (no clone, no worktree) are silently ignored — the
                // worktree simply wasn't there; the prune pass handles the admin records.
                crate::workspace::remove_uow_worktree(&clone, branch).await;
            }

            // Pass 2: prune stale admin records across all known repos.
            for project in projects.list() {
                for repo in &project.repos {
                    if !seen.insert(repo.clone()) {
                        continue;
                    }
                    let override_path = settings.repo_path(repo);
                    if let Some(clone) = crate::workspace::resolve_repo_dir(
                        override_path.as_deref(),
                        workspace_root.as_deref(),
                        repo,
                    ) {
                        crate::workspace::prune_worktrees(&clone).await;

                        // Pass 3 — T3 janitor startup sweep (disk-buildup guardrail,
                        // docs/design/2026-07-27_build-artifact-janitor.md): remove
                        // any `.camerata-worktrees/*` subdir that ISN'T a currently
                        // registered `git worktree` (a true orphan — e.g. leftover
                        // from a crash between admin-record pruning and disk cleanup,
                        // or predating per-stage teardown), then apply the same T2
                        // shared-target cap/age/orphan policy the teardown path uses.
                        // Best-effort + non-blocking-of-startup (this whole block
                        // already runs in a spawned background task); honors
                        // `CAMERATA_JANITOR` via the janitor functions themselves.
                        let mode = camerata_checks::janitor::janitor_mode();
                        if mode != camerata_checks::janitor::JanitorMode::Off {
                            let dry_run = mode == camerata_checks::janitor::JanitorMode::DryRun;
                            let worktrees_root = clone.join(".camerata-worktrees");
                            for orphan in
                                camerata_checks::janitor::list_orphan_worktree_dirs(&clone)
                            {
                                let outcome = camerata_checks::janitor::reclaim_dir(
                                    &orphan,
                                    &worktrees_root,
                                    &[],
                                    true,
                                    "startup-sweep",
                                    dry_run,
                                    |entry| {
                                        tracing::info!(
                                            path = %entry.path.display(),
                                            bytes = entry.bytes,
                                            "janitor: T3 startup sweep reclaimed orphan worktree"
                                        );
                                    },
                                );
                                if let camerata_checks::janitor::ReclaimOutcome::Skipped {
                                    reason,
                                    ..
                                } = outcome
                                {
                                    tracing::debug!(
                                        path = %orphan.display(),
                                        %reason,
                                        "janitor: T3 startup sweep skipped orphan candidate"
                                    );
                                }
                            }
                        }
                        crate::workspace::maybe_prune_shared_target(&clone, "startup-sweep").await;
                    }
                }
            }
        });
    }

    // Ctrl+C, SIGTERM or a closed terminal stop every child's process tree before the exit (#867).
    stop_hook::install();

    let folder = app_dirs::camerata_dir().map_or_else(data_folder_id::no_folder, |dir| {
        data_folder_id::names_of(&dir)
    });
    let app = router_listening_on(state, Some(addr), folder);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("camerata-server listening on http://{addr}");
    axum::serve(listener, app).await?;
    Ok(())
}

// ── handlers ────────────────────────────────────────────────────────────────

/// True when a finished audit job records its enforcement catches: a fresh full scan only (see
/// the call in [`start_audit_job`]).
pub(crate) fn captures_enforcement_catches(is_resume: bool, is_delta_retest: bool) -> bool {
    !is_resume && !is_delta_retest
}

/// The stage efforts an inspection of `project` runs at (#673): the project's saved ones, read at
/// the start; the built-in ones with no project. `Err` is the sentence naming a saved value that
/// cannot be read: the inspection is refused with it and nothing is read or sent.
pub(crate) fn inspection_stage_efforts(
    project: Option<&crate::project::Project>,
) -> Result<camerata_api_types::limits::StageEfforts, String> {
    match project.map(crate::project::Project::limits) {
        Some(Ok(limits)) => Ok(limits.stage_efforts()),
        Some(Err(why)) => Err(why.sentence),
        None => Ok(camerata_api_types::limits::StageEfforts::default()),
    }
}

/// The project an inspection is started for: `named`, else the open one.
fn project_of_start(state: &AppState, named: Option<&str>) -> Option<crate::project::Project> {
    named
        .and_then(|id| state.projects.get(id))
        .or_else(|| state.projects.active())
}

/// Take the project of an inspection that is being started (see [`jobs::StartClaim`]). A route takes
/// it itself, to answer with the inspection that is already there.
pub(crate) fn claim_inspection(
    state: &AppState,
    named: Option<&str>,
) -> Result<jobs::StartClaim, jobs::AlreadyRunning> {
    let project = project_of_start(state, named);
    state.jobs.claim_start(project.map(|p| p.id))
}

/// Start the audit job for `req` and return its id. The body of [`onboard_audit_start`] (the
/// app's only audit start since #829 removed the synchronous route), shared with the delta
/// rescan (`client_source::rescan`) so there is ONE implementation of "run an audit as a job".
/// See [`AuditJobOptions`].
pub(crate) async fn start_audit_job(
    state: &AppState,
    mut req: AuditReq,
    options: AuditJobOptions,
) -> String {
    let state = state.clone();
    // Before the request is saved or priced, so neither counts a pass that will not run.
    req.deep &= state
        .feature_flags
        .is_on(crate::feature_gate::Feature::DeepSecurityReview);
    // The job's own project (the named one, else the active one): every model the run calls is
    // read from it, so a job for a project that is not the active one runs (and is lock-checked)
    // on its own project's models.
    // The project is taken first of all: what follows can take a while.
    let claim = match options.claim {
        Some(claim) => claim,
        None => match claim_inspection(&state, options.project_id.as_deref()) {
            Ok(claim) => claim,
            Err(_) => {
                let project = project_of_start(&state, options.project_id.as_deref());
                let job_id = state.jobs.create("audit", project.map(|p| p.id));
                state.jobs.fail(&job_id, jobs::AlreadyRunning::SENTENCE);
                return job_id;
            }
        },
    };
    let active_project = claim.project_id().and_then(|id| state.projects.get(id));
    if claim.project_id().is_some() && active_project.is_none() {
        return claim.refuse("the project of this inspection was deleted");
    }
    let mut run_controls = req.run_controls_for_project(active_project.as_ref());
    let scan_scope = run_controls.scope.clone();
    // The request as given, for the spend checks after the client lock (#564).
    let spend_req = options.spend_checks.then(|| req.clone());
    // What the run was asked, saved with the run so it can be resumed with the same request.
    let request_json = serde_json::to_value(&req).unwrap_or(serde_json::Value::Null);
    let resume_run = options.resume_run.clone();
    let restarted_from = options.restarted_from.clone();
    let repos: Vec<String> = req
        .repos
        .into_iter()
        .filter(|r| !r.trim().is_empty())
        .collect();
    let selected: Vec<crate::onboard::SelectedRule> = req
        .rules
        .into_iter()
        .filter(|r| !r.id.trim().is_empty())
        .map(|r| crate::onboard::SelectedRule {
            id: r.id,
            directive: r.directive,
            repos: r.repos,
        })
        .collect();
    // #1787: the languages whose rules this inspection leaves out: the setting, or what the run
    // that is resumed started with.
    let parking = resume_run
        .as_deref()
        .and_then(crate::run_store::languages_parked_in)
        .unwrap_or_else(|| state.feature_flags.language_parking());
    // W4: `split_scannable_rules` no longer excludes anything on CI-tier grounds (see its doc
    // comment), so `excluded_mechanical` is always empty now;
    // `preview_rules` keeps its original, narrower meaning (the scan-runnable mechanical
    // subset for the SCAN-TIME PREVIEW below). `audit_repos` gets the FULL `selected` — it
    // needs every id both to arm the deterministic architectural engine and to build its own
    // semantic/AI prompt, which now includes every selected, code-auditable rule.
    let (_ai_scannable_only, excluded_mechanical, preview_rules, corpus, corpus_load_failures) =
        split_scannable_rules_parked(selected.clone(), parking).await;
    // The project's own saved rules of those languages: the screen does not list them, so the
    // request does not name them, and the report still says that they were not run.
    let saved_and_parked = active_project
        .as_ref()
        .map(|p| crate::parked_rules::saved_and_parked(p, &repos, &selected, corpus.as_ref()))
        .unwrap_or_default();
    // Audit + calibration are UI-PICKED non-fleet steps: an explicit request model wins;
    // otherwise the active project's per-step default applies (DEFAULT_MODEL floor only with
    // no active project). Each is resolved to a concrete id (never `None`) so there is no
    // downstream env/const fallback once a project exists.
    let model = Some(project_step_model_or(
        active_project.as_ref(),
        crate::project::StepKind::Audit,
        req.model.as_deref(),
    ));
    let calibration_model = Some(project_step_model_or(
        active_project.as_ref(),
        crate::project::StepKind::Calibration,
        req.calibration_model.as_deref(),
    ));
    let requested_mode = crate::ai_audit::ScanMode::parse(req.mode.as_deref());
    let thorough = req.thorough;
    let deep = req.deep;
    // Scan-type selector: resolve the two flags (both-false coerces to both-true).
    let (run_ai_review, run_deterministic, _coerced) =
        effective_scan_modes(req.run_ai_review, req.run_deterministic);

    // The job is stamped with its project (ROUTES-5, so a project's deep-report export finds ITS
    // OWN latest deep report) AND it seeds the incremental-scan manifest lookup below.
    let project_id = active_project.as_ref().map(|p| p.id.clone());
    // #816: a rule library that did not load in full starts nothing: the job fails at once with
    // the refusal (and the rule file it names, for the app's Show), before a run record exists and
    // before any model call. The resume, the restart and the delta rescan start here too.
    if let Err(refusal) = refuse_short_rule_library(&corpus_load_failures) {
        let job_id = claim.job_id().to_string();
        state.jobs.fail_on_rule_library(&job_id, refusal);
        return job_id;
    }
    // A project being deleted with all its data starts nothing: the job fails at once.
    if let Some(why) = project_id
        .as_deref()
        .and_then(|id| state.source_ops.deleting_refusal(id))
    {
        return claim.refuse(why);
    }
    // The project's limits (#673), read at the inspection start: a saved stage effort that
    // cannot be read fails the job with the sentence naming it, before anything is read or sent.
    // Every request of the job asks for the saved stage efforts.
    let stage_efforts = match inspection_stage_efforts(active_project.as_ref()) {
        Ok(efforts) => efforts,
        Err(why) => {
            return claim.refuse(why);
        }
    };
    // The same efforts, for the run's pre-flight estimate (#866): it prices each stage at them.
    let preflight_stage_efforts = stage_efforts.clone();
    // The client-engagement lock, before any repository is located or read: the job fails at
    // once with the reason, and nothing is spawned.
    if let Some(why) = client_lock_refusal_for_scan(
        active_project.as_ref(),
        model.as_deref(),
        calibration_model.as_deref(),
        deep,
        &run_controls,
    ) {
        return claim.refuse(why);
    }
    // A fresh start's spend checks (#564): a client inspection needs a spend limit, and a limit
    // under the projection refuses as the command line's does.
    if let Some(spend_req) = &spend_req {
        if let Some(why) = start_spend_refusal(&state, active_project.as_ref(), spend_req).await {
            return claim.refuse(why);
        }
    }
    // Local-first: resolve each repo's local working tree up front (the spawned job owns them).
    let LocalSources {
        sources,
        mut notes,
        unresolved,
    } = resolve_local_sources(&state, &repos);
    if let Some(why) = partial_run_refusal(&unresolved, repos.len(), req.allow_partial) {
        return claim.refuse(why);
    }
    // A file over the read limit that the project does not exclude by agreement is a warning,
    // never a refusal: it is not read for the inspection and, with the security floor on, the
    // secret checks still search it. A pattern that matches nothing still refuses the start.
    let (refusal, start_warnings) = crate::onboard::scope::start_check(
        active_project.as_ref(),
        &sources,
        effective_scan_modes(req.run_ai_review, req.run_deterministic).1,
    )
    .await;
    if let Some(why) = refusal {
        return claim.refuse(why);
    }
    // A pattern that matches only files never read is a warning the run goes ahead with.
    notes.extend(start_warnings);
    let delta = options.delta;
    notes.extend(delta.iter().flat_map(|d| d.notes.iter().cloned()));
    let client_tooling = project_client_tooling(active_project.as_ref());
    // Moved into the spawned task, which records the engagement in the scan's ledger.
    let engagement_project = active_project.clone();
    let job_id = claim.job_id().to_string();
    // The plan is made and the work starts: only now may a silent job be taken for a stalled one.
    state.jobs.touch_activity(&job_id);
    // Looked for once the job is registered, so a branch switch that starts now sees the job. The
    // delta rescan holds the claim itself, and a resume of one does not.
    let busy = project_id
        .as_deref()
        .filter(|_| delta.is_none() || options.resume_run.is_some())
        .and_then(|id| crate::client_source::guard::tree_busy_refusal(&state, id, &repos));
    if let Some(why) = busy {
        return claim.refuse(why);
    }
    // Another window may have found the job and stopped it while the plan was made.
    if state.jobs.is_cancel_requested(&job_id) {
        return job_id;
    }
    state.transcripts.clear(SCAN_AUDIT_KEY);
    // The compliance-safety gate: resolved up front from this project's `backend` setting and
    // key presence (see `resolve_backend_for_project`), then moved into the spawned task below.
    let backend_resolution = resolve_backend_for_project(&state, active_project.as_ref());
    // An unknown scan mode fails the job before anything runs (never a silent fallback); with
    // no mode forced, the API backend runs the scan as a Message Batch (rank 2).
    let mode = match requested_mode {
        Ok(requested) => scan_mode_for_run(
            requested,
            &backend_resolution,
            run_controls.efficiency,
            &mut notes,
        ),
        Err(e) => return claim.refuse(e),
    };
    // Audit-integrated alternative recommendation: this project's persisted chosen options,
    // computed up front (like `backend_resolution`) and moved into the spawned task below.
    let chosen_options = active_project
        .as_ref()
        .map(project_chosen_options)
        .unwrap_or_default();
    // A saved choice the rule library changed under is said on the run, never used in silence.
    if let Some(library) = corpus.as_ref() {
        notes.extend(crate::onboard::audit::saved_choice_notes(
            library,
            selected.iter().map(|r| r.id.as_str()),
            &chosen_options,
        ));
    }

    let jobs = state.jobs.clone();
    let transcripts = state.transcripts.clone();
    let jid = job_id.clone();
    // The Agent finder inspects every file (the command line refuses an incremental Agent run), so
    // an Agent run that asks for an incremental one runs in full instead: no prior manifest.
    let prior = options.prior_override.or_else(|| {
        if uses_prior_manifest(req.incremental, run_controls.review.finder) {
            project_id
                .as_deref()
                .and_then(|id| state.scan_cache.get(id))
        } else {
            None
        }
    });
    let scan_cache = state.scan_cache.clone();
    // Resolved now, before the job starts: where its scan tools live (#587).
    let tool_env = state.scan_tool_env();
    let soc2_enabled = state.feature_flags.soc2;
    // Captured for the spawned task so the async audit's model calls feed the cumulative meter.
    let usage_ledger = state.usage_ledger.clone();
    // Captured so the async path records the finished inspection (in-memory last_scan, the
    // project-agnostic recent_scan fallback, and the persisted inspection entry) through the
    // ONE shared writer, `AppState::set_last_scan`, the instant the report is final.
    let scan_state = state.clone();
    // TEST SUPPORT: a test's agent factory reaches the job's own task (task-locals do not cross
    // `tokio::spawn`). Production builds have no such seam.
    #[cfg(any(test, feature = "test-support"))]
    let test_agent_factory = crate::ai_audit::agent_finder::run::agent_factory_override_in_scope();
    // TEST SUPPORT: a test's scripted model client, carried into the job's own task the same way.
    #[cfg(any(test, feature = "test-support"))]
    let test_run_model = crate::network_wait::app_run_model_in_scope();
    // A test's stand-in finder agent, read here and carried into the job's own task (production
    // sets none).
    let agent_override = crate::ai_audit::agent_finder::run::current_agent_override();
    let job_body = async move {
        // First in, last out: the project is free once everything else here has let go.
        let _claim = claim;
        // PANIC GUARD (see `run_job_body_with_panic_guard`'s doc comment for the full
        // rationale): everything below runs the entire AI + deterministic pipeline in this
        // detached background task. `body_jobs` / `body_jid` are clones moved into the
        // body itself so it can report progress and its own terminal state; the outer
        // `jobs` / `jid` stay behind for the guard to fail the job on a panic the body
        // never got to handle.
        let body_jobs = jobs.clone();
        let body_jid = jid.clone();
        // #942: the job reads done or failed only once the body has ended and let go of what it
        // held (the run store, which holds the run's lock): its end is held until then.
        jobs.hold_end(&jid);
        let sweep = crate::transcript::SweepOnDrop::new(transcripts.clone(), SCAN_AUDIT_KEY);
        // Boxed (#738): the panic guard, the agent override and the stage efforts each hold the
        // body by value, and in a debug build every one of their poll frames keeps a slot the
        // size of the whole body. Unboxed, those frames took over half of a 2 MiB worker's stack
        // before the first stage ran.
        let body = Box::pin(async move {
            // Held to the end of the body (normal end, cancel, panic): closes any row left running.
            let _sweep = sweep;
            if sources.is_empty() {
                body_jobs.fail(
                    &body_jid,
                    "No local repos to audit. Browse to each repo's local folder first.",
                );
                return;
            }

            // ── Pre-declare the FULL deterministic tool pipeline before any tool runs ──
            //
            // The progress box shows "X / N tools"; N must reflect the complete pipeline
            // from the first poll, not grow one tool at a time.  We compute the complete
            // tool set now — before audit_repos starts — and seed the job with all of them
            // at `starting` status.
            //
            // Pipeline:
            //   1. floor      (always, when run_deterministic)
            //   2. preview linters (clippy / ruff / eslint / semgrep / unrouted — derived
            //      from the selected mechanical rules via the corpus, when run_deterministic;
            //      STACK-GATED: a tool whose language is absent from all repos is omitted)
            //   3. dep-audit  (always-on unless CAMERATA_DISABLE_DEP_AUDIT is set)
            //
            // The UI will see, e.g. "0/4 tools" and then watch them fill in, rather than
            // "1/2 tools" while the other two are still invisible.
            if run_deterministic {
                let lookup = |id: &str| corpus.as_ref().and_then(|s| s.get_by_id(id));
                let dep_audit_disabled = std::env::var(crate::dep_audit::DISABLE_ENV_VAR)
                    .map(|v| !v.is_empty())
                    .unwrap_or(false);
                if sources.len() > 1 {
                    // Several repos: every repo gets its own rows (`owner/repo:tool`), declared
                    // from that repo's own languages and the rules bound to it, so a tool that
                    // will not run on a repo is not left waiting in the denominator.
                    for (spec, dir) in &sources {
                        let dir_clone = dir.clone();
                        let repo_scope = scan_scope.for_repo(spec);
                        let languages = tokio::task::spawn_blocking(move || {
                            crate::onboard::files::read_local_repo_files(&dir_clone, &repo_scope)
                                .map(|ex| crate::scan_tools::languages_from_files(&ex.files))
                                .unwrap_or_default()
                        })
                        .await
                        .unwrap_or_default();
                        let for_repo: Vec<crate::onboard::SelectedRule> = preview_rules
                            .iter()
                            .filter(|r| r.applies_to(spec))
                            .cloned()
                            .collect();
                        let mut tool_ids: Vec<String> = vec!["floor".to_string()];
                        tool_ids.extend(crate::scan_tools::preview_tool_ids_for_rules(
                            &for_repo,
                            &lookup,
                            (!languages.is_empty()).then_some(&languages),
                        ));
                        if !dep_audit_disabled {
                            tool_ids.push("dep-audit".to_string());
                        }
                        let id_refs: Vec<&str> = tool_ids.iter().map(String::as_str).collect();
                        body_jobs.declare_repo_tools(&body_jid, spec, &id_refs);
                    }
                } else {
                    // Derive the UNION of all languages present across every source repo.
                    // Stack-gating uses this union so the pre-declared tool count matches the
                    // tools that the tool phase will actually run (which gates per-repo
                    // but adds to the same job). Using the union is conservative: a tool
                    // present in ANY repo stays in the denominator.
                    let mut union_languages = std::collections::HashSet::<String>::new();
                    for (spec, dir) in &sources {
                        let dir_clone = dir.clone();
                        let repo_scope = scan_scope.for_repo(spec);
                        if let Ok(Ok(extracted)) = tokio::task::spawn_blocking(move || {
                            crate::onboard::files::read_local_repo_files(&dir_clone, &repo_scope)
                        })
                        .await
                        {
                            union_languages
                                .extend(crate::scan_tools::languages_from_files(&extracted.files));
                        }
                    }
                    let lang_gate = if union_languages.is_empty() {
                        None
                    } else {
                        Some(&union_languages)
                    };
                    let mut tool_ids: Vec<String> = vec!["floor".to_string()];
                    let preview_ids = crate::scan_tools::preview_tool_ids_for_rules(
                        &preview_rules,
                        &lookup,
                        lang_gate,
                    );
                    tool_ids.extend(preview_ids);
                    if !dep_audit_disabled {
                        tool_ids.push("dep-audit".to_string());
                    }
                    let id_refs: Vec<&str> = tool_ids.iter().map(String::as_str).collect();
                    body_jobs.declare_tools(&body_jid, &id_refs);
                }
            }

            // The run is saved from the start, so a failed part or an interruption costs only
            // that part (see `crate::run_store`); a resume ("Run what remains") opens the saved run
            // through the same function the command line uses.
            use crate::run_store as rs;
            let source_dirs: Vec<std::path::PathBuf> =
                sources.iter().map(|(_, dir)| dir.clone()).collect();
            let project_key = if source_dirs.len() == 1 {
                crate::scan_cache::state_dir::repo_state_key(&source_dirs[0])
            } else {
                crate::scan_cache::state_dir::project_state_key(&source_dirs)
            };
            let audit_model = crate::ai_audit::resolve_audit_model(model.as_deref());
            let ai_scan_key = crate::scan_cache::AiScanKey::new(
                &audit_model,
                calibration_model.as_deref(),
                &selected,
            );
            // The resolved ids (what each stage calls), so a resume notices a changed default.
            let models_record = rs::ModelsRecord::from_picks(
                model.as_deref(),
                calibration_model.as_deref(),
                &run_controls,
                match &backend_resolution {
                    crate::llm::BackendResolution::Api => "api",
                    _ => "cli",
                },
                &format!("{mode:?}").to_ascii_lowercase(),
            );
            // The cli backend launches the local Claude Code, which refuses a model it predates:
            // check every model a new run will call before it is saved or called. A resumed run is
            // checked below, once the group review model it keeps is known.
            if resume_run.is_none() {
                if let Some(why) = crate::scan_cli_version::cli_version_refusal_for_scan(
                    matches!(backend_resolution, crate::llm::BackendResolution::Cli),
                    run_ai_review,
                    model.as_deref(),
                    calibration_model.as_deref(),
                    deep,
                    &selected,
                    &run_controls,
                    crate::claude_version::check_run_models,
                ) {
                    body_jobs.fail(&body_jid, why);
                    return;
                }
            }
            let mut prior = prior;
            // The build and the rule library this run starts on (or must still be on to resume),
            // read from the running binary and the rules it loaded.
            let engine_pin = rs::engine_pin::EnginePin::for_run(corpus.as_ref(), &run_controls);
            // The scanning build as the package will state it, from this pin (a resume keeps the
            // saved run's own, see below).
            let pin_scanned_with = rs::engine_pin::ScanBuild::from_pin(&engine_pin);
            let client_engagement = engagement_project
                .as_ref()
                .is_none_or(|p| p.client_engagement);
            if resume_run.is_none() {
                if let Some(why) =
                    rs::engine_pin::client_start_refusal(client_engagement, &engine_pin.build)
                {
                    body_jobs.fail(&body_jid, why);
                    return;
                }
            } else if let Some(why) = crate::run_clock::client_refusal(client_engagement) {
                // A resume keeps its build, but its finish (the date version 1 is sealed by)
                // would read the test clock (#780).
                body_jobs.fail(&body_jid, why);
                return;
            }
            // A new run projects from the cost checkpoint's pre-flight plan, built by the one
            // producer the command line uses (#635), before the run is saved. A plan that cannot be
            // built stops the start, so the run never goes without the spend checkpoints the
            // command line's has. A resume starts from the checkpoint its earlier attempt left
            // (`arm_checkpoint` below), as on the command line. No model call, no plan. The same
            // pre-flight gives the estimate the new run saves, as the command line's does (#852).
            let mut preflight_estimate_usd = None;
            if resume_run.is_none()
                && run_ai_review
                && !matches!(
                    &backend_resolution,
                    crate::llm::BackendResolution::Blocked { .. }
                )
            {
                let calls = crate::preflight::NewRunCalls {
                    backend: engagement_project
                        .as_ref()
                        .map(|p| p.backend)
                        .unwrap_or_default(),
                    batch: mode == crate::ai_audit::ScanMode::Batch,
                    model: model.as_deref(),
                    calibration_model: calibration_model.as_deref(),
                    incremental: prior.is_some(),
                    stage_efforts: preflight_stage_efforts.clone(),
                };
                match Box::pin(crate::preflight::new_run_preflight(
                    &run_controls,
                    &sources,
                    &selected,
                    corpus.as_ref(),
                    &calls,
                ))
                .await
                {
                    Ok(pf) => {
                        run_controls.checkpoint.plan = pf.plan;
                        preflight_estimate_usd = pf.estimate_usd;
                        // The batch gate counts the estimate the run saves, as on the command
                        // line (#926).
                        run_controls.estimate_hint_usd = pf.estimate_usd;
                    }
                    Err(why) => {
                        body_jobs.fail(&body_jid, why);
                        return;
                    }
                }
            }
            let run_store = match &resume_run {
                Some(id) => match rs::open_for_resume(
                    id,
                    &sources,
                    &ai_scan_key,
                    &models_record,
                    &engine_pin,
                ) {
                    Ok((store, _estimate)) => {
                        // The baseline the run started from, not one an attempt since replaced.
                        prior = store.load_prior_manifest();
                        // The spend limit counts the whole run: the stored replies' cost joins it,
                        // the finder's stored pieces included. A stored reply that cannot be
                        // priced refuses a resume under a limit (#576).
                        run_controls.stored_spend_usd =
                            match store.stored_usd_for_limit(run_controls.max_cost_usd) {
                                Ok(usd) => usd,
                                Err(why) => {
                                    store.discard_segment();
                                    body_jobs.fail(&body_jid, why);
                                    return;
                                }
                            };
                        // The batch gate counts the estimate the run saved, as the command line's
                        // resume does; a batch resume under a limit with none it can read is
                        // refused here, before any call (#926).
                        run_controls.estimate_hint_usd = match store.resume_batch_hint(
                            run_controls.max_cost_usd,
                            run_ai_review && mode == crate::ai_audit::ScanMode::Batch,
                        ) {
                            Ok(hint) => hint,
                            Err(why) => {
                                store.discard_segment();
                                body_jobs.fail(&body_jid, why);
                                return;
                            }
                        };
                        // The run keeps the finder it started with, whatever the project's
                        // setting is now (a mid-run switch would mix two finders' work).
                        if let Some(notice) = store.hold_finder(&mut run_controls) {
                            store.add_note(&notice);
                        }
                        // So does the agent finder's rule index (#787): the stored pieces are
                        // checked the way they were answered.
                        if let Some(notice) = store.hold_finder_rule_index(&mut run_controls) {
                            store.add_note(&notice);
                        }
                        // So does the comparison of the app with its server (#1776).
                        if let Some(notice) = store.hold_compare_app_and_server(&mut run_controls) {
                            store.add_note(&notice);
                        }
                        // And the one with its database.
                        if let Some(notice) = store.hold_compare_app_and_database(&mut run_controls)
                        {
                            store.add_note(&notice);
                        }
                        // And the tracing of the open questions.
                        if let Some(notice) = store.hold_trace_open_questions(&mut run_controls) {
                            store.add_note(&notice);
                        }
                        // And the other comparisons of two ends (#1808).
                        if let Some(notice) = store.hold_more_ends(&mut run_controls) {
                            store.add_note(&notice);
                        }
                        // And the text for each place of a finding.
                        if let Some(notice) = store.hold_text_per_place(&mut run_controls) {
                            store.add_note(&notice);
                        }
                        // The clone judge stays on the model the run started with, whatever the
                        // project's setting is now.
                        if let Some(notice) = store.hold_clone_judge_model(&mut run_controls) {
                            store.add_note(&notice);
                        }
                        // So does the rule fit judge (#616).
                        if let Some(notice) = store.hold_rule_fit_model(&mut run_controls) {
                            store.add_note(&notice);
                        }
                        // The group reviewer stays on the model the run started with.
                        // A project setting that is only the built-in default is no pick of
                        // its own (every new project is seeded with it).
                        let explicit =
                            Some(run_controls.review.group_review_model.clone()).filter(|m| {
                                m.trim() != camerata_api_types::project::STAGE2_DEFAULT_MODEL
                            });
                        match store.hold_group_review_model(&mut run_controls, explicit.as_deref())
                        {
                            Ok(notice) => {
                                store.add_note(&notice);
                            }
                            Err(why) => {
                                // A resume refused before any work leaves no segment of its own.
                                store.discard_segment();
                                body_jobs.fail(&body_jid, why);
                                return;
                            }
                        }
                        // The agent finder finishes on the finder model it started with.
                        match store.hold_finder_model(&mut run_controls) {
                            Ok(Some(line)) => {
                                store.add_note(&line);
                            }
                            Ok(None) => {}
                            Err(why) => {
                                store.discard_segment();
                                body_jobs.fail(&body_jid, why);
                                return;
                            }
                        }
                        // The kept model was not part of the pick the lock checked before the
                        // job started: check every model the resumed run will call, before any
                        // call.
                        let (client_engagement, lock_backend) = engagement_project
                            .as_ref()
                            .map_or((true, crate::project::ProjectBackend::Cli), |p| {
                                (p.client_engagement, p.backend)
                            });
                        let ids: Vec<&str> = selected.iter().map(|r| r.id.as_str()).collect();
                        if let Some(why) = crate::client_lock::refusal_for_run_models(
                            client_engagement,
                            lock_backend,
                            model.as_deref(),
                            calibration_model.as_deref(),
                            deep,
                            &ids,
                            &run_controls,
                        ) {
                            store.discard_segment();
                            // The app's model fix for a model refusal; the resume's own fix for
                            // the rule index the run keeps (#885).
                            body_jobs.fail(
                                &body_jid,
                                why.worded(
                                    APP_CLIENT_LOCK_FIX,
                                    crate::client_lock::APP_RESUME_RULE_INDEX_FIX,
                                ),
                            );
                            return;
                        }
                        // The version check, on the models the resumed run will call (the kept
                        // group review model included).
                        if let Some(why) = crate::scan_cli_version::cli_version_refusal_for_scan(
                            matches!(backend_resolution, crate::llm::BackendResolution::Cli),
                            run_ai_review,
                            model.as_deref(),
                            calibration_model.as_deref(),
                            deep,
                            &selected,
                            &run_controls,
                            crate::claude_version::check_run_models,
                        ) {
                            store.discard_segment();
                            body_jobs.fail(&body_jid, why);
                            return;
                        }
                        // Every refusal has passed: the limit this resume runs under is now the
                        // run's limit (#746). A refused resume saves nothing.
                        if let Err(e) = store.save_spend_limit(run_controls.max_cost_usd) {
                            store.discard_segment();
                            body_jobs.fail(&body_jid, e.to_string());
                            return;
                        }
                        Some(store)
                    }
                    Err(e) => {
                        body_jobs.fail(&body_jid, e.to_string());
                        return;
                    }
                },
                None => match rs::RunStore::create(rs::NewRun {
                    project_key: project_key.clone(),
                    repos: sources.clone(),
                    models: models_record,
                    ai_scan_key,
                    args: request_json,
                    estimate_usd: preflight_estimate_usd,
                    include_alternatives: corpus.is_some(),
                    origin: rs::RunOrigin::Cockpit,
                    restarted_from: restarted_from.clone(),
                    project_id: project_id.clone(),
                    pin: engine_pin,
                    rules: corpus.as_ref(),
                })
                .and_then(|store| {
                    store.start_rescan(delta.as_ref())?;
                    store.start_more_ends(run_controls.more_ends)?;
                    store
                        .start_text_per_place(run_controls.writes_text_per_place())
                        .map(|()| store)
                }) {
                    Ok(store) => {
                        if let Some(p) = &prior {
                            store.save_prior_manifest(p);
                        }
                        let pruned = rs::prune_runs(
                            &project_key,
                            rs::DEFAULT_KEEP_RUNS,
                            state.storage_roots.claude_projects_dir.as_deref(),
                        );
                        for (run_id, why) in &pruned.failed {
                            eprintln!(
                                "[camerata-server] the saved-run cleanup could not remove run \
                                 {run_id} ({why}); it is kept and the next cleanup or delete \
                                 finishes it"
                            );
                        }
                        Some(store)
                    }
                    Err(e) => {
                        eprintln!(
                            "[camerata-server] this scan cannot be saved ({e}); on the API backend it \
                             runs but cannot be resumed, on the Claude Code backend it does not \
                             start"
                        );
                        None
                    }
                },
            };
            // On the Claude Code backend a run with no folder has no place for the list of its
            // sessions (#889): it does not start, and says why in plain words.
            #[cfg(any(test, feature = "test-support"))]
            let scripted = test_run_model.is_some();
            #[cfg(not(any(test, feature = "test-support")))]
            let scripted = false;
            if let Some(why) = crate::session_lists::refusal_without_run_folder(
                matches!(backend_resolution, crate::llm::BackendResolution::Cli),
                scripted,
                run_store.is_some(),
                "make the state folder writable, then start again",
            ) {
                body_jobs.fail(&body_jid, why);
                return;
            }
            // The cost checkpoint records into the run's folder, and a resume starts its projection
            // from the checkpoint the earlier attempt left there, as on the command line.
            if let Some(store) = &run_store {
                store.arm_checkpoint(&mut run_controls);
            }
            // The run's own delimiter seed, carried with the audit future below (never global).
            let token_seed = run_store.as_ref().map(|s| s.nonce_seed());
            // Each session goes on the run's list in its folder before its call is made (#889):
            // a job that fails after stage 1, a run that is killed and the attempt a resume
            // continues all leave their ids where "Delete source" reads them. A run that could
            // not be saved has no list, so its CLI calls are refused.
            let sessions = crate::session_lists::sink_for_run(run_store.as_deref());
            let llm_backend = match &backend_resolution {
                crate::llm::BackendResolution::Api => crate::llm::Backend::Api,
                _ => crate::llm::Backend::Cli,
            };
            // Each streamed turn moves the job's activity clock as it writes (#984).
            let real = body_jobs.watch_turns(
                &body_jid,
                crate::onboard::build_llm(
                    state.credential_store.as_ref(),
                    llm_backend,
                    Some(usage_ledger.clone()),
                )
                .with_session_sink(sessions.clone()),
            );
            // The client the run asks: the real one, or a test's scripted one (TEST SUPPORT).
            #[cfg(any(test, feature = "test-support"))]
            let base: &dyn crate::llm::LlmPort = match &test_run_model {
                Some(model) => model.as_ref(),
                None => &real,
            };
            #[cfg(not(any(test, feature = "test-support")))]
            let base: &dyn crate::llm::LlmPort = &real;
            // The run's seam, built by the one function the command line uses: journaled into
            // the run folder, with the long network wait around every send (#582).
            let run_control = std::sync::Arc::new(crate::operator_stop::RunControl::new());
            // #942: the control lets go of the run's folder on every way out of the body. The
            // cancel watch below shares the control, and its task outlives the body for a moment.
            let _release_store = crate::operator_stop::ReleaseStoreOnDrop(run_control.clone());
            let run_seam =
                crate::network_wait::run_model_seam(base, run_store.clone(), run_control.clone());
            let model_seam: &dyn crate::llm::LlmPort = run_seam.as_ref();
            // The cockpit's Stop is a flag on the job: it reaches the run's control, so a cancel
            // refuses every later send and ends a network wait with no other send (#583).
            let _cancel_watch = {
                let jobs = body_jobs.clone();
                let id = body_jid.clone();
                crate::operator_stop::stop_on_cancel(run_control.clone(), move || {
                    jobs.is_cancel_requested(&id)
                })
            };
            // The review tree's stage 2 reads the final report with the run's own controls, and
            // never runs where the compliance gate blocked the AI review.
            let review_controls = run_controls.clone();
            let ai_review_blocked = matches!(
                &backend_resolution,
                crate::llm::BackendResolution::Blocked { .. }
            );
            // The agent finder's setup, built by the one function the command line uses: the
            // rooms folder inside the run's own folder, the saved key, the project's engagement
            // kind. A missing key stops the run before the first call.
            let finder_setup = match crate::ai_audit::agent_finder::run::finder_setup_for_run(
                &run_controls,
                ai_review_blocked,
                llm_backend,
                state.credential_store.as_ref(),
                run_store.as_ref().map(|s| s.dir()),
                engagement_project
                    .as_ref()
                    .is_none_or(|p| p.client_engagement),
            ) {
                Ok(setup) => setup,
                Err(why) => {
                    body_jobs.fail(&body_jid, why);
                    return;
                }
            };
            // Every scan tool and runtime this scan needs is provisioned now, before the first
            // model call (#587). A tool set that cannot be provisioned fails the job here.
            let tools = match tool_env {
                Ok(tools) => tools,
                Err(why) => {
                    body_jobs.fail(&body_jid, why);
                    return;
                }
            };
            // Intel Macs are not supported (the owner's ruling): fail the job in one plain line,
            // before any model call.
            if let Some(line) = tools.machine_refusal() {
                body_jobs.fail(&body_jid, line.to_string());
                return;
            }
            // A scan that needs the system git, on a machine without it (#587): fail the job
            // in one plain line, before any model call.
            if let Some(line) = tools.git_refusal(&sources) {
                body_jobs.fail(&body_jid, line);
                return;
            }
            // Typst for the PDF report is required even with only the AI review on.
            let required = crate::pinned_tools::required_tool_set_for_run(
                &sources,
                &preview_rules,
                corpus.as_ref(),
                &scan_scope,
                run_deterministic,
            );
            let client = engagement_project
                .as_ref()
                .is_none_or(|p| p.client_engagement);
            if let Err(refusal) =
                crate::pinned_tools::provision_tool_set(&tools, &required, client).await
            {
                body_jobs.fail(
                    &body_jid,
                    format!(
                        "this inspection did not start: {refusal}. Nothing was sent to a model."
                    ),
                );
                return;
            }
            // The external tools run before the first model call, so one that cannot be provisioned
            // ends the run before anything is paid for (#587, #582). What they found is held and
            // joins the report after the review, where it always did (`tool_phase`).
            #[allow(unused_mut)]
            let mut dep_audit_limit = std::time::Duration::from_secs(60);
            #[cfg(test)]
            if let Some(short) = crate::tool_phase::short_dep_audit_limit() {
                dep_audit_limit = short;
            }
            let tool_inputs = run_deterministic.then(|| crate::tool_phase::ToolInputs {
                sources: &sources,
                preview_rules: &preview_rules,
                corpus: corpus.as_ref(),
                scope: &scan_scope,
                tooling: client_tooling,
                tools: &tools,
                job: Some((&body_jobs, &body_jid)),
                // The app never waits longer than this for one repository's dependency scan; a scan
                // past it is a disclosed note.
                dep_audit_limit: Some(dep_audit_limit),
            });
            #[cfg(test)]
            let (tool_inputs, after_the_review) =
                match std::env::var_os(crate::tool_phase::AFTER_THE_REVIEW) {
                    Some(_) => (None, tool_inputs),
                    None => (tool_inputs, None),
                };
            let mut tool_phase = None;
            if let Some(inputs) = tool_inputs {
                let run = Box::pin(crate::tool_phase::run_tools_until_stopped(
                    inputs,
                    &run_control,
                ));
                match run.await {
                    Ok(phase) => tool_phase = Some(phase),
                    Err(stop) => {
                        body_jobs.fail(&body_jid, stop.to_string());
                        return;
                    }
                }
            }
            // The run's control is in scope, so the meters the audit makes link the run's outage
            // stop to it: a call that is waiting out the network never sends after the stop.
            // Boxed from the inside out: a future built by value inside another is copied through
            // each wrapper's poll frame, and the job runs on a runtime worker's 2 MiB stack.
            let audit = Box::pin(crate::operator_stop::with_run_control(
                run_control.clone(),
                Box::pin(crate::checkpoint::with_run_checkpoints(
                    run_store.as_ref().map(|s| s.checkpoint_dir()),
                    crate::prompt_frame::with_seed(
                        token_seed,
                        Box::pin(crate::onboard::audit_repos_with_llm_controlled(
                            model_seam,
                            &sources,
                            &selected,
                            notes,
                            model.as_deref(),
                            calibration_model.as_deref(),
                            mode,
                            thorough,
                            Some((&transcripts, SCAN_AUDIT_KEY)),
                            Some((&body_jobs, &body_jid)),
                            prior.as_ref(),
                            deep,
                            soc2_enabled,
                            run_ai_review,
                            run_deterministic,
                            backend_resolution,
                            corpus.as_ref(),
                            &chosen_options,
                            run_controls,
                        )),
                    ),
                )),
            ));
            #[cfg(any(test, feature = "test-support"))]
            let audit = crate::ai_audit::agent_finder::run::with_optional_agent_factory_override(
                test_agent_factory.clone(),
                audit,
            );
            let (mut report, mut manifest) =
                crate::ai_audit::agent_finder::run::with_optional_finder_setup(finder_setup, audit)
                    .await;
            // Stage 1's sessions; taken again after stage 2, before the run is saved (#831).
            report.provenance.model_sessions = sessions.snapshot();
            // TEST SUPPORT (#889): the job fails here, after stage 1's model calls and before any
            // inspection is saved. Production builds have no such seam.
            #[cfg(any(test, feature = "test-support"))]
            if std::env::var_os("CAMERATA_TEST_FAIL_JOB_AFTER_STAGE_ONE").is_some() {
                body_jobs.fail(
                    &body_jid,
                    "a tool could not be provisioned (test seam)".to_string(),
                );
                return;
            }
            // A repo that could not be read is on the report as not inspected, never just
            // absent, and the manifest is corrected for it before it is stored.
            record_unresolved_repos_before_storing(
                &mut report,
                &mut manifest,
                &unresolved,
                &selected,
                corpus.as_ref(),
            );
            // Persist the fresh manifest so the next scan can be incremental.
            if let Some(id) = &project_id {
                scan_cache.put(id, manifest);
            }
            report.excluded_mechanical_rules = excluded_mechanical;
            report
                .ledger
                .add_parked_rules(&saved_and_parked, corpus.as_ref());
            report.ledger.record_engagement(engagement_record_for_scan(
                engagement_project.as_ref(),
                &report,
            ));
            // What the tools found joins the reviewed report here, after the review and before the
            // evidence gate, the severity bounds and the group review, which all read every row.
            #[cfg(test)]
            if let Some(inputs) = after_the_review {
                let found = Box::pin(crate::tool_phase::run_tools(inputs)).await;
                let found = found.expect("the comparison's tools run");
                tool_phase = Some(crate::tool_phase::ToolPhase::Done(Box::new(found)));
            }
            if let Some(phase) = tool_phase {
                phase.join(&mut report, &sources, corpus.as_ref());
                // A check of a repository that could not be read never started.
                body_jobs.settle_unstarted_tools(&body_jid, crate::jobs::NEVER_STARTED, |_| true);
            }

            // ── Pass-1 W1 seal fix: evidence-of-violation gate — LAST row-adding pass ────
            // Runs after every other row-adding pass, so the row set is final here; see
            // `report_export::apply_evidence_gate`'s doc comment. Must run before `report` is
            // written into `last_scan`/`recent_scan` or handed to `body_jobs.finish` below.
            crate::report_export::apply_evidence_gate(&mut report);
            // Corpus-authored severity bounds (`min_severity` floor, `max_severity` ceiling,
            // `deviation_ceiling`) over the FINAL row set. `audit_repos` already bounded the
            // floor/architectural/AI rows, but the preview-linter merge, the dependency audit
            // and the evidence gate all append rows AFTER it; without this the cockpit would
            // show those at the producer's raw severity while the PDF/xlsx bound them. The
            // call is idempotent, so the rows `audit_repos` already bounded are unchanged.
            crate::severity_bounds::apply_scan_severity_bounds(
                &mut report.findings,
                corpus.as_ref(),
            );

            // What comparing the app with its server left open (#1776), only when the run made the
            // lists.
            for line in crate::app_server::stage::note_in_scan(&mut report) {
                if let Some(store) = &run_store {
                    store.add_note(&line);
                }
            }
            if let Some(store) = &run_store {
                store.note_app_and_server_compared(&report);
            }
            // The same for the app and its database.
            for line in crate::app_database::note_in_scan(&mut report) {
                if let Some(store) = &run_store {
                    store.add_note(&line);
                }
            }
            // And for the other comparisons of two ends (#1808), which only the operator sees.
            for line in review_controls.operator_lines.take() {
                if let Some(store) = &run_store {
                    store.add_note(&line);
                }
            }

            // ── Stage 2, the group reviewer: the architect's first reader of each rule ──
            // Runs on the final row set, so it sees every row the earlier passes added. Its
            // failed parts join the report's before the run is judged complete below.
            if run_ai_review && !ai_review_blocked {
                let rules: Vec<(String, String)> = crate::choice_rules::texts_for_model(
                    selected
                        .iter()
                        .map(|r| (r.id.as_str(), r.directive.as_str())),
                    corpus.as_ref(),
                );
                // With the run's own delimiter seed in scope, like the audit above, so a resumed
                // run asks the group reviewer the same questions and its stored replies match.
                // Boxed, like the audit: the job's own future stays small enough for the stack
                // of the thread that polls it. Under the run's control, so the rule fit judge,
                // the group reviewer and the duplicate check send nothing after a stop.
                crate::operator_stop::with_run_control(
                    run_control.clone(),
                    Box::pin(crate::checkpoint::with_run_checkpoints(
                        run_store.as_ref().map(|s| s.checkpoint_dir()),
                        crate::prompt_frame::with_seed(
                            token_seed,
                            Box::pin(async {
                                // Rule fit (#616), before the group reviewer so a fitted
                                // finding is read with its library rule's group. A failed judge
                                // call is a failed part, and an id left not judged holds the run.
                                Box::pin(crate::rule_fit::judge::fit_invented_rules_in_scan(
                                    &mut report,
                                    model_seam,
                                    &review_controls,
                                    corpus.as_ref(),
                                    &selected,
                                    llm_backend == crate::llm::Backend::Cli,
                                    mode == crate::ai_audit::ScanMode::Batch,
                                    Some((&body_jobs, &body_jid)),
                                    Some((&transcripts, SCAN_AUDIT_KEY)),
                                ))
                                .await;
                                // An app run's hold names the resume, not the command line's
                                // recheck (#712).
                                crate::rule_fit::mark_app_run(&mut report);
                                Box::pin(crate::ai_audit::group_review::review_scan_report(
                                    &mut report,
                                    model_seam,
                                    &review_controls,
                                    &rules,
                                    llm_backend == crate::llm::Backend::Cli,
                                    mode == crate::ai_audit::ScanMode::Batch,
                                    Some((&body_jobs, &body_jid)),
                                    Some((&transcripts, SCAN_AUDIT_KEY)),
                                    corpus.as_ref(),
                                ))
                                .await;
                                // The possible-duplicate check reads the Fix ids the group
                                // reviewer just made; a failure of it is a note, never a failed
                                // part.
                                Box::pin(
                                    crate::possible_duplicate::check::check_possible_duplicates(
                                        &mut report,
                                        model_seam,
                                        &review_controls,
                                        llm_backend == crate::llm::Backend::Cli,
                                        mode == crate::ai_audit::ScanMode::Batch,
                                        Some((&body_jobs, &body_jid)),
                                        Some((&transcripts, SCAN_AUDIT_KEY)),
                                    ),
                                )
                                .await;
                            }),
                        ),
                    )),
                )
                .await;
            }
            // Every step had its turn, and what is left is to save. A stop that came before this
            // point stopped the run; one that comes after it is too late and changes nothing.
            let stopped = !body_jobs.close_to_stops(&body_jid);
            // The tool causes, the dependency rows and the Not reviewed rows (#937): the job's last
            // steps, in one function (`settle_for_the_app`).
            report.settle_for_the_app(corpus.as_ref(), &sources);

            // #791: a re-inspection that also read the files importing a changed file says how
            // many on its cover, before the run and its report are saved.
            if let Some(d) = &delta {
                report.ledger.note_importers_read(d.importers_read);
            }
            // The run is complete when no part failed or was left out; a scan that is not can be
            // resumed with "Run what remains". The export is the operator's own later step.
            // The build this inspection was scanned with, saved with the report so an export by
            // any later build states it as it was (issue #341): the saved run's pin, which a
            // resume keeps, else the pin this job computed.
            report.provenance.scanned_with = Some(
                run_store
                    .as_ref()
                    .and_then(|store| store.record().pin)
                    .map_or(pin_scanned_with, |pin| {
                        rs::engine_pin::ScanBuild::from_pin(&pin)
                    }),
            );
            // The inspection date (#780): the saved run's start, which "Run what remains" keeps.
            crate::run_store::stamp_inspection_date(
                &mut report,
                run_store.as_ref().map(|store| store.record()).as_ref(),
            );
            // Every Claude Code session the run created, stage 2's included (#831): taken again
            // after the last model call and before the run and the inspection are saved, so
            // source deletion finds the rule fit judge's, the group reviewer's and the duplicate
            // check's session files too.
            report.provenance.model_sessions = sessions.snapshot();
            if let Some(store) = &run_store {
                report.run_id = Some(store.run_id());
                if let Err(e) = crate::run_store::finish_run(
                    store,
                    &report,
                    true,
                    crate::run_store::ExportRefusal::None,
                ) {
                    tracing::warn!(error = %e, "could not record the end of the run");
                }
                // What the run wants the operator to know (a model call made with no prompt
                // seed in scope, say) goes on the report the cockpit shows, not run.json alone.
                crate::run_store::note_report(store, &mut report);
            }

            // ── Enforcement-catch ledger capture (terminal point 2: scan completion) ─────
            // The cockpit runs every scan as this job (the only app scan start since #829), so
            // the capture runs here, in the background, best-effort: a failed write is logged
            // and swallowed.
            // Only a fresh full scan: a resume re-opens a run whose earlier attempt may already
            // have recorded its catches, and a delta retest re-reads files an earlier scan
            // recorded; the capture has no dedup, so either would record them twice.
            if captures_enforcement_catches(resume_run.is_some(), delta.is_some()) {
                let ledger = state.enforcement_ledger.clone();
                let all_findings = report.findings.clone();
                tokio::spawn(async move {
                    crate::enforcement_ledger::capture_scan_findings(&ledger, &all_findings).await;
                });
            }

            // ── Write last_scan + recent_scan (async job path) ──────────────────────────
            // Store the completed report before finishing the job so any concurrent chat
            // request landing immediately after sees the full results. Fail-soft.
            // Also update the project-agnostic `recent_scan` fallback so the active-project
            // context can surface this scan even if the active project changed since the
            // scan was submitted (or no project was active at submission time).
            report.assign_site_keys();
            // The report is asked too and not only the press: a stop that held nothing back left a
            // finished inspection, with the evidence a rescan has for its units.
            let stopped = stopped
                && !(scan_state.missed_nothing(project_id.as_deref(), &report)
                    && body_jobs.finishes_all_the_same(&body_jid));
            match (&project_id, &delta) {
                // The person stopped it, and something is missing: saved, and never in the place of
                // a finished inspection.
                (Some(id), delta) if stopped => {
                    let kind = delta.as_ref().map(DeltaRetest::kind).unwrap_or_default();
                    scan_state.set_stopped_scan(id, report.clone(), kind);
                }
                (None, _) if stopped => {}
                // A delta retest is recorded as its own kind of inspection, naming the
                // inspection it was computed from and the two commits between.
                (Some(id), Some(d)) => {
                    // The rule fingerprint of the inspection this retest was computed from, so a
                    // unit's evidence can say when the rule selection changed in between.
                    let base_rules_fingerprint = scan_state
                        .inspections
                        .list(id)
                        .into_iter()
                        .find(|e| e.id == d.base_inspection_id)
                        .map(|e| e.rules_fingerprint)
                        .unwrap_or_default();
                    if let Some(entry) = scan_state.record_inspection(id, &report, d.kind()) {
                        // Units created from findings learn which of their findings are gone.
                        crate::remediation::record_retest_evidence(
                            &scan_state.uow,
                            &scan_state.inspections,
                            id,
                            &entry,
                            &base_rules_fingerprint,
                        );
                    }
                    scan_state.set_last_scan_in_memory(id.clone(), report.clone());
                }
                (Some(id), None) => {
                    scan_state.set_last_scan(id.clone(), report.clone());
                    // The review this run produced goes into the project's onboarding draft
                    // (when it has one for these repos) even if no screen is mounted to
                    // receive it: a run finished while the screen was closed must still be
                    // reopenable with "Continue where you left off".
                    scan_state.adopt_last_scan_into_draft(id);
                }
                // No project: only the project-agnostic fallback can hold it, and there is no
                // project to key a persisted inspection to.
                (None, _) => scan_state.set_recent_scan(report.clone()),
            }

            body_jobs.finish(&body_jid, report);
        });
        run_job_body_with_panic_guard(&jobs, &jid, body).await;
        jobs.release_end(&jid);
    };
    tokio::spawn(crate::ai_audit::with_run_stage_efforts(
        stage_efforts,
        crate::ai_audit::agent_finder::run::with_carried_agent_override(agent_override, job_body),
    ));

    job_id
}

/// `DELETE /api/credentials/:name` — remove a saved credential from the OS keychain.
///
/// A credential saved in the app takes precedence over its env var, so this is the way to hand
/// a credential back to the env fallback (or to remove it entirely). Removing one that is not
/// set succeeds. Response: `{ "ok": true }`.
async fn delete_credential(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> impl IntoResponse {
    use crate::credentials::ALL_CREDENTIALS;
    if !ALL_CREDENTIALS.contains(&name.as_str()) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "ok": false,
                "message": format!("unknown credential name: {name}")
            })),
        );
    }
    if let Err(e) = state.credential_store.delete(&name) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({
                "ok": false,
                "message": format!("failed to remove credential: {e}")
            })),
        );
    }
    reselect_provider_if_github(&name, &state);
    (StatusCode::OK, Json(serde_json::json!({ "ok": true })))
}

/// Check the latest Camerata release on GitHub and return a JSON object with
/// the version comparison. Returns `None` on network / auth failure.
async fn check_github_release(
    creds: &dyn crate::credentials::CredentialStore,
) -> Option<serde_json::Value> {
    let current = env!("CARGO_PKG_VERSION");
    // The GitHub releases API for the camerata-orchestrator repo.
    let url = "https://api.github.com/repos/zernst3/camerata-orchestrator/releases/latest";
    let token = crate::credentials::github_token(creds);

    let client = reqwest::Client::builder()
        .user_agent("camerata-server/1.0")
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .ok()?;

    let mut req = client.get(url);
    if let Some(tok) = &token {
        req = req.bearer_auth(tok);
    }
    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: serde_json::Value = resp.json().await.ok()?;
    let tag = body["tag_name"].as_str().unwrap_or("");
    let latest = tag.trim_start_matches('v');
    let release_url = body["html_url"].as_str().unwrap_or("").to_string();

    let update_available = !latest.is_empty() && latest != current;
    Some(serde_json::json!({
        "current_version": current,
        "latest_version": latest,
        "update_available": update_available,
        "release_url": release_url,
    }))
}

/// The first line of the deep report, and what the cockpit panel and the saved filename
/// ([`DEEP_REPORT_FILENAME`]) say: the report is the operator's working notes. The lens prose is
/// model-written and goes through no reviewer overlay and no release gate, so it is never a client
/// deliverable. (A later work order makes it a gated package artifact.)
const DEEP_REPORT_OPERATOR_LABEL: &str = "Internal working notes, not reviewed, not for the client";

/// The saved name of the deep report; the word INTERNAL travels with the file.
const DEEP_REPORT_FILENAME: &str = "camerata-deep-report-INTERNAL.md";

/// Advisory disclaimer baked into the deep-report export.
const DEEP_REPORT_ADVISORY: &str =
    "ADVISORY: This report is AI-inferred from static code analysis. \
     It is NOT a SOC-2 attestation, NOT a penetration test, and NOT a \
     substitute for a qualified security assessment. All findings require \
     human review. Camerata makes no guarantee of completeness or accuracy.";

/// `GET /api/projects/:id/deep-report` — export the project's latest deep-audit
/// report as Markdown. Returns the Markdown text as `Content-Type: text/markdown`.
///
/// FLAG-AWARE: includes only the lenses that actually ran. When the `soc2`
/// feature flag is off, the SOC-2 section is omitted from the export (the lens
/// did not run, so there is no data to include). The advisory disclaimer is
/// always baked in.
///
/// This endpoint reads the last deep report from the job store (the most recent
/// async audit job that ran with `deep=true`). When no deep report is available
/// yet, returns a 404 JSON error.
async fn export_deep_report(
    State(state): State<AppState>,
    Path(id): Path<String>,
    axum::extract::Query(q): axum::extract::Query<crate::served_inspection::InspectionQuery>,
) -> Response {
    use axum::http::{header, StatusCode};
    use axum::response::IntoResponse;

    // Check project exists.
    if state.projects.get(&id).is_none() {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "ok": false, "message": "no such project" })),
        )
            .into_response();
    }
    // The deep report is the project's newest deep audit, kept for the latest inspection only
    // (#790): an earlier inspection has none to show, and an unknown id is refused.
    match crate::served_inspection::served(&state, &id, q.id()) {
        Err(r) => return r,
        Ok(Some(shown)) if shown.earlier => return crate::served_inspection::not_kept(),
        Ok(_) => {}
    }

    // ROUTES-5: find THIS project's most recent completed deep report (filtered by
    // project_id, newest by completion time). Previously this returned an arbitrary job's
    // deep report regardless of which project it belonged to.
    let deep_report = state.jobs.latest_deep_report_with_key_values(&id);
    let Some((deep, key_values)) = deep_report else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({
                "ok": false,
                "message": "No deep-tier report available for this project. Run an audit with `deep=true` first."
            })),
        )
            .into_response();
    };
    // #1005: a report with no readable key-value record offers the check that makes one.
    if let Some(refused) =
        crate::key_values::check_route::refuse_unrecorded(&id, &key_values, false)
    {
        return refused;
    }

    let markdown = deep_report_markdown(deep, state.feature_flags.soc2);
    // The value-aware seal sweep (#924): a deep report that holds a key value its run's secret
    // search found is not written.
    if let Err(refusal) =
        crate::key_values::refuse_text(&key_values, DEEP_REPORT_FILENAME, &markdown)
    {
        return key_value_refusal_response(&refusal);
    }
    (
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                "text/markdown; charset=utf-8".to_string(),
            ),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{DEEP_REPORT_FILENAME}\""),
            ),
        ],
        markdown,
    )
        .into_response()
}

/// `GET /api/projects/:id/triage-log.csv` — the operator's triage log: per rule, what the AI pass
/// proposed, what review kept, held or set aside and threw out, and why. The first line marks it
/// internal. It is written outside the client package and is not gated, because no client reads
/// it; the client package never carries it. 404 when the project or its scan results are missing.
async fn export_triage_log(
    State(state): State<AppState>,
    Path(id): Path<String>,
    axum::extract::Query(q): axum::extract::Query<crate::served_inspection::InspectionQuery>,
) -> Response {
    use axum::http::{header, StatusCode};
    use axum::response::IntoResponse;

    let Some(project) = state.projects.get(&id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "ok": false, "message": "no such project" })),
        )
            .into_response();
    };
    // The reviewer's work is read exactly as the exports read it; a damaged file means it is
    // unknown, so nothing is written from guesses.
    if state.decisions.is_corrupt(&id) {
        return crate::decisions::routes::corrupt_response();
    }
    if state.edits.is_corrupt(&id) {
        return crate::edits::routes::corrupt_response();
    }
    if state.checks.is_corrupt(&id) {
        return crate::checks::routes::corrupt_response();
    }
    let (report, earlier_id) = match exported_scan(&state, &id, q.id()) {
        Ok(found) => found,
        Err(r) => return r,
    };
    let Some(report) = report else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({
                "ok": false,
                "message": "No scan results available for this project. Run an inspection first."
            })),
        )
            .into_response();
    };
    // #1005: an inspection with no readable key-value record offers the check that makes one;
    // an earlier inspection (#790) is offered none, as the check reads the latest only.
    if let Some(refused) = crate::key_values::check_route::refuse_unrecorded(
        &id,
        report.ledger.key_values(),
        earlier_id.is_some(),
    ) {
        return refused;
    }
    let as_of = match as_of_for(&state, &id, earlier_id.as_deref()) {
        Ok(as_of) => as_of,
        Err(r) => return r,
    };
    let decisions = match decisions_of(&state, &id, as_of.as_ref()) {
        Ok((active, _all)) => active,
        Err(message) => return as_then_refusal(message),
    };
    let report = report.seal_with_restored(&crate::decisions::restored_keys_of(&decisions));
    // The rules the inspection ran with, never the live library (#560).
    let rules = match crate::export_rules::rules_for_export(&state, &id, &report) {
        Ok(rules) => rules,
        Err(refusal) => return crate::export_rules::refusal_response(&refusal),
    };
    let reviewed = match reviewed_for_export_of(
        &state,
        &id,
        &report,
        &std::collections::HashMap::new(),
        earlier_id.as_deref(),
        as_of.as_ref(),
    ) {
        Ok(reviewed) => reviewed,
        Err(message) => return as_then_refusal(message),
    };
    let csv = match xlsx_export::triage_log::operator_csv(
        &reviewed,
        Some(&rules),
        &crate::run_options::for_report(&report, &project_chosen_options(&project)),
    ) {
        Ok(csv) => csv,
        Err(e) => {
            if let Some(refusal) = e.downcast_ref::<crate::key_values::KeyValueRefusal>() {
                return key_value_refusal_response(refusal);
            }
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "ok": false, "message": format!("{e:#}") })),
            )
                .into_response();
        }
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!(
                    "attachment; filename=\"{}\"",
                    xlsx_export::triage_log::INTERNAL_FILE_NAME
                ),
            ),
        ],
        csv,
    )
        .into_response()
}

/// The deep report as Markdown for the operator: the lens prose is model-written text read back
/// from the job store, so it is redacted here, at the export, whatever path stored it. It is
/// labelled as the operator's working notes ([`DEEP_REPORT_OPERATOR_LABEL`]); it is not a client
/// deliverable.
/// The 422 for a file the value-aware seal sweep refused (#924): `{ ok: false, gate:
/// "key_values", message, problems }`, each problem the place in the file and why. Never a value.
fn key_value_refusal_response(refusal: &crate::key_values::KeyValueRefusal) -> Response {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    let problems: Vec<serde_json::Value> = refusal
        .problems
        .iter()
        .map(
            |(at, why)| serde_json::json!({ "file": refusal.file, "location": at, "message": why }),
        )
        .collect();
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(serde_json::json!({
            "ok": false,
            "gate": "key_values",
            "message": refusal.to_string(),
            "problems": problems,
        })),
    )
        .into_response()
}

fn deep_report_markdown(mut deep: crate::ai_audit::DeepReport, soc2_enabled: bool) -> String {
    crate::onboard::redact::redact_deep_report(&mut deep);
    render_deep_report_markdown(&deep, soc2_enabled)
}

/// Render a [`crate::ai_audit::DeepReport`] as Markdown, including only the
/// lenses that actually ran (flag-aware). The advisory disclaimer is always
/// baked in as the first section, under the operator-only label.
fn render_deep_report_markdown(deep: &crate::ai_audit::DeepReport, soc2_enabled: bool) -> String {
    let mut md = String::new();
    md.push_str(&format!("**{DEEP_REPORT_OPERATOR_LABEL}**\n\n"));
    md.push_str("# Camerata Deep Security Review Report\n\n");
    md.push_str(&format!("> **{}**\n\n", DEEP_REPORT_ADVISORY));

    for lens in &deep.lenses {
        // Skip the SOC-2 section when the flag is off AND the lens id is soc2-gap.
        // (The lens may still be in the report from a prior run; omit from the
        // export when the current flag is off, to avoid surfacing partial data.)
        if lens.lens == "soc2-gap" && !soc2_enabled {
            continue;
        }
        let header = match lens.lens.as_str() {
            "soc2-gap" => "## SOC-2 Gap Analysis",
            "deep-security" => "## Deep Security Audit",
            "threat-model" => "## Threat Model",
            other => &format!("## {other}"),
        };
        md.push_str(header);
        md.push('\n');
        if let Some(err) = &lens.error {
            md.push_str(&format!("\n_Lens error: {err}_\n\n"));
            continue;
        }
        if !lens.summary.is_empty() {
            md.push_str(&format!("\n{}\n\n", lens.summary));
        }
        if lens.lens == "soc2-gap" && !lens.soc2_gaps.is_empty() {
            md.push_str("| Control | Title | Status | Gap |\n");
            md.push_str("|---------|-------|--------|-----|\n");
            for gap in &lens.soc2_gaps {
                md.push_str(&format!(
                    "| {} | {} | {} | {} |\n",
                    gap.control, gap.title, gap.status, gap.gap
                ));
            }
            md.push('\n');
        }
    }
    md
}

// ── Audit-report (PDF) export ────────────────────────────────────────────────

/// Request body for `POST /api/projects/:id/audit-report`. The reviewer's decisions now live in
/// the server-side [`crate::decisions::DecisionStore`]. `dispositions` is accepted for one more
/// release so an older client still works: it is used only while the store has no records for
/// the project, and ignored (with any disagreement logged) once it does.
#[derive(serde::Deserialize)]
struct AuditReportReq {
    #[serde(default)]
    dispositions: std::collections::HashMap<String, crate::report_export::DispositionWire>,
    #[serde(default)]
    options: crate::report_export::ReportOptions,
}

/// `POST /api/projects/:id/audit-report` — export the project's last scan as a
/// client-facing/board-forwardable PDF. Body: `{ dispositions, options }` (see
/// [`AuditReportReq`]). Re-derives the report from `last_scan` + the POSTed dispositions on
/// every call; nothing is persisted server-side (re-export = re-run this handler).
///
/// 404s when the project doesn't exist or has no completed scan yet. 500s (with a plain-
/// text-ish JSON message) when `typst` isn't installed or the compile otherwise fails —
/// see `report_export::compile_pdf`'s fail-soft contract.
///
/// The PDF passes the SAME release gate as the package route ([`gated_release`], over the same
/// reviewed report): whatever refuses the zip with a 422 refuses the PDF with that 422.
async fn export_audit_report(
    State(state): State<AppState>,
    Path(id): Path<String>,
    axum::extract::Query(q): axum::extract::Query<crate::served_inspection::InspectionQuery>,
    Json(mut req): Json<AuditReportReq>,
) -> Response {
    use axum::http::{header, StatusCode};
    use axum::response::IntoResponse;

    let Some(project) = state.projects.get(&id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "ok": false, "message": "no such project" })),
        )
            .into_response();
    };

    // A damaged decision, edit or check file means the reviewer's work is unknown: nothing is exported
    // from guesses.
    if state.decisions.is_corrupt(&id) {
        return crate::decisions::routes::corrupt_response();
    }
    if state.edits.is_corrupt(&id) {
        return crate::edits::routes::corrupt_response();
    }
    if state.checks.is_corrupt(&id) {
        return crate::checks::routes::corrupt_response();
    }

    // The inspection named (#790): an id the project does not have is refused. An earlier
    // inspection is exported again from its own report, with its own frozen rules and the
    // decisions it had when the next inspection replaced it (#1189).
    let (report, earlier_id) = match exported_scan(&state, &id, q.id()) {
        Ok(found) => found,
        Err(r) => return r,
    };
    let as_of = match as_of_for(&state, &id, earlier_id.as_deref()) {
        Ok(as_of) => as_of,
        Err(r) => return r,
    };
    let Some(report) = report else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({
                "ok": false,
                "message": "No scan results available for this project. Run an audit first."
            })),
        )
            .into_response();
    };
    // #1005: an inspection with no readable key-value record offers the check that makes one.
    if let Some(refused) =
        crate::key_values::check_route::refuse_unrecorded(&id, report.ledger.key_values(), false)
    {
        return refused;
    }
    if let Some(as_of) = &as_of {
        as_of.keep_what_is_missing(&mut req.options.unsynced_changes);
    }
    // Pass-1 W1 seal fix: `last_scan` is written only AFTER the scan pipeline's own row-adding
    // passes (the external-tool preview merge, the dependency audit, the evidence-of-violation
    // gate) have all already run — see `onboard_audit_start`'s doc comments at its own
    // `apply_evidence_gate` call site. Sealing it here, immediately on retrieval and before any
    // further processing, is therefore the correct "row set is final" point for this handler:
    // every exporter below reads the identical sealed set.
    let decisions = match decisions_of(&state, &id, as_of.as_ref()) {
        Ok((active, _all)) => active,
        Err(message) => return as_then_refusal(message),
    };
    let report = report.seal_with_restored(&crate::decisions::restored_keys_of(&decisions));

    // The rules the inspection ran with (rule text, fix text, citations, severities, sources),
    // read from its run's snapshot and verified against the run's pin. Never the live library,
    // and no fallback: a missing or damaged snapshot refuses the export (#560).
    let rules = match crate::export_rules::rules_for_export(&state, &id, &report) {
        Ok(rules) => rules,
        Err(refusal) => return crate::export_rules::refusal_response(&refusal),
    };

    // The same options, set the same way, as the package route: the PDF is the one the package
    // carries, built by the same code (`prepare_export_options`).
    prepare_export_options(&mut req.options, &project, &report);
    req.options.operator_roots = state.export_operator_roots(&project);

    // The reviewer's overlay (decisions, edits, additions, merges, splits) over the sealed rows:
    // after the seal, before the gate, in every export. A client export then re-checks each
    // row's evidence against the clone at the inspected commit.
    let reviewed = match reviewed_before_recheck(
        &state,
        &id,
        &report,
        &req.dispositions,
        earlier_id.as_deref(),
        as_of.as_ref(),
    ) {
        Ok(reviewed) => reviewed,
        Err(message) => return as_then_refusal(message),
    };
    let reviewed =
        match recheck_reviewed(&state, &id, &report, reviewed, &req, earlier_id.is_some()).await {
            Ok(reviewed) => reviewed,
            Err(response) => return response,
        };

    // The release gate, the same one the package route passes: every check over the package this
    // PDF belongs to, so a held row, an incomplete run, a secret or an unsynced change refuses
    // the PDF exactly as it refuses the zip. Only the PDF is returned.
    let gated = match Box::pin(gated_release(
        &reviewed,
        &rules,
        &req.options,
        &crate::export_progress::Progress::none(),
    ))
    .await
    {
        Ok(gated) => gated,
        Err(response) => return response,
    };
    // A lone PDF records no release on the run, on purpose (#646): the released package is the
    // zip, and only the package route, which returns it, records the release.
    let stem = gated.released.stem;
    let pdf_bytes = gated.pdf;

    let filename = package_paths::pdf_name(&stem);

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/pdf".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        pdf_bytes,
    )
        .into_response()
}

/// Set the export options both file routes share, from the project and the sealed report. Server
/// populated, never client-supplied: the branding defaults, the chosen-option fallback, the
/// backend and engagement record, the client name, the repos the project holds and whether the
/// export is the operator's own. One function so the PDF route and the package route cannot
/// build different PDFs from the same scan.
fn prepare_export_options(
    options: &mut crate::report_export::ReportOptions,
    project: &crate::project::Project,
    report: &crate::onboard::SealedReport,
) {
    // Branding (2026-09-13 review): fold CAMERATA_REPORT_BRAND/CAMERATA_REPORT_PREPARED_BY into
    // any blank fields the export dialog didn't POST, BEFORE build_report_json — which stays
    // pure/no-I/O itself (see `ReportOptions::apply_env_defaults`'s doc comment).
    options.apply_env_defaults();
    // `resolve_fix`'s chosen-option fallback: the options the inspection was made with. Server-
    // populated, never client-supplied (see `ReportOptions::chosen_options`'s doc comment).
    options.chosen_options =
        crate::run_options::for_report(report, &project_chosen_options(project));
    // The backend the scan ran on and whether it was a client engagement, recorded in the
    // manifest and README. The scan's own ledger record wins (the project's settings may have
    // changed since); the project is the fallback for a scan recorded before the ledger carried
    // it.
    options.model = Some(match report.ledger.engagement() {
        Some(e) => ModelRecord {
            backend: e.backend.clone(),
            provider: e.provider.clone(),
            models: Vec::new(),
            client_engagement: e.client_engagement,
        },
        None => ModelRecord::anthropic(project.backend)
            .with_client_engagement(project.client_engagement),
    });
    // Confidentiality: the client name comes from the project's inspection setup. The assembly
    // refuses a blank one (a 422).
    options.client_name = project.client_name.clone();
    // The repos the project holds: the assembly refuses a report that covers fewer.
    options.expected_repos = project.repos.clone();
    // A project that is not a client engagement is the operator's own review: its exports may
    // come from a run that did not complete, marked as such.
    options.internal = !project.client_engagement;
    options.put_client_punctuation();
}

/// A package that cleared the release gate, with the compiled PDF it carries.
struct GatedExport {
    released: crate::release_gate::ReleasedZip,
    pdf: Vec<u8>,
}

/// THE path every route that writes a client-facing file takes to its bytes: the one assembly
/// ([`release_gate::build_product_package`]) over the one [`crate::report_export::ReviewedReport`],
/// then the one gate ([`release_gate::release`], or `release_internal` for the operator's own
/// review). `Ok` only when every check passed; every refusal is already the 422 the routes
/// return (`{ ok: false, gate, message, ... }`, problems naming each site), and any other failure
/// is a 500. A pinned test lists the routes that write client files and asserts each one calls
/// this. `rules` are the inspection's own, from its run's snapshot
/// ([`crate::export_rules::rules_for_export`]), never the live library.
async fn gated_release(
    reviewed: &crate::report_export::ReviewedReport,
    rules: &camerata_rules::RuleSet,
    options: &crate::report_export::ReportOptions,
    progress: &crate::export_progress::Progress,
) -> Result<GatedExport, Response> {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;

    let package = match crate::release_gate::build_product_package_telling(
        reviewed,
        Some(rules),
        options,
        progress,
    )
    .await
    {
        Ok(package) => package,
        Err(e) => {
            // The assembly checks the PDF's data before it compiles it; a refusal there is the
            // same blocked response as one from `release`.
            if let Some(failure) = crate::release_gate::gate_failure_of(&e) {
                return Err(release_blocked_response(failure));
            }
            if let Some(missing) = e.downcast_ref::<crate::report_export::ClientNameRequired>() {
                return Err(client_name_required_response(missing));
            }
            if let Some(missing) = e.downcast_ref::<crate::report_export::RepositoriesMissing>() {
                return Err(repositories_missing_response(missing));
            }
            if let Some(incomplete) = e.downcast_ref::<crate::report_export::RunIncomplete>() {
                return Err(run_incomplete_response(incomplete));
            }
            if let Some(undated) = e.downcast_ref::<crate::release_gate::InspectionDateUnreadable>()
            {
                return Err(inspection_date_unreadable_response(undated));
            }
            if let Some(refusal) =
                e.downcast_ref::<crate::run_store::rule_snapshot::SnapshotRefusal>()
            {
                return Err(crate::export_rules::refusal_response(refusal));
            }
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "ok": false, "message": e.to_string() })),
            )
                .into_response());
        }
    };
    let pdf = package.pdf.clone();
    let internal = options.internal;
    let released = match crate::export_progress::beside_the_runtime(|| {
        if internal {
            crate::release_gate::release_internal(package)
        } else {
            crate::release_gate::release(package)
        }
    }) {
        Ok(released) => released,
        Err(crate::release_gate::ReleaseError::Blocked(failure)) => {
            return Err(release_blocked_response(&failure));
        }
        Err(e) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "ok": false, "message": e.to_string() })),
            )
                .into_response());
        }
    };
    Ok(GatedExport { released, pdf })
}

/// The client-export evidence re-check ([`crate::export_recheck`]) over the rows as the reviewer's
/// overlay leaves them. `reviewed` is the report before any recorded hold is marked on it
/// ([`reviewed_before_recheck`]). The holds found are recorded with the time they were first found
/// ([`crate::export_recheck::RecheckHoldStore`]), so the review screens see them too, and marked on
/// `reviewed`: the report this returns holds exactly the rows this call checked. Answers:
/// - the 422 `{ ok: false, gate: "evidence_recheck", message, reasons }` when a repository could
///   not be read (no clone, another commit, a dirty inspected tree, no recorded commit);
/// - the 422 `{ ok: false, gate: "evidence_recheck_hold", message, holds }` when this attempt
///   recorded a NEW hold: the reviewer sees it, decides and exports again;
/// - a 500 when the hold could not be recorded;
/// - the reviewed report otherwise (the release gate then refuses an undecided hold).
///
/// An internal export is not re-checked: it gets the report back with the recorded holds marked.
///
/// The recorded holds are the latest inspection's. An `earlier` one (#1189) neither writes nor
/// reads them: its clone must hold the inspected commit but may stand at another, and the holds
/// found are marked on the report this returns only, where the release gate refuses them with the
/// word that an earlier inspection cannot be decided any more.
async fn recheck_reviewed(
    state: &AppState,
    project_id: &str,
    sealed: &crate::onboard::SealedReport,
    reviewed: crate::report_export::ReviewedReport,
    req: &AuditReportReq,
    earlier: bool,
) -> Result<crate::report_export::ReviewedReport, Response> {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;

    // The recorded holds are the latest inspection's.
    let unchecked = |reviewed: crate::report_export::ReviewedReport| {
        if earlier {
            reviewed
        } else {
            reviewed.with_recheck_holds(&state.recheck_holds.get(project_id))
        }
    };
    #[cfg(test)]
    {
        if !state.export_recheck {
            return Ok(unchecked(reviewed));
        }
    }
    if req.options.internal {
        return Ok(unchecked(reviewed));
    }
    let mut repos: Vec<String> = sealed.repos.clone();
    for f in &reviewed.report().findings {
        repos.push(f.repo.clone());
        repos.extend(f.also_locations.iter().map(|s| s.repo.clone()));
    }
    repos.retain(|r| !r.is_empty());
    repos.sort();
    repos.dedup();
    let found = resolve_local_sources(state, &repos);
    let mut clones = crate::export_recheck::RepoClones::from_sources(found.sources);
    for (repo, why) in &found.unresolved {
        clones = clones.with_missing(repo, why);
    }
    if earlier {
        clones = clones.holding_the_commit();
    }
    let holds =
        match crate::export_recheck::find_holds(sealed, &reviewed.report().findings, &clones).await
        {
            Ok(holds) => holds,
            Err(refusal) => {
                return Err((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(serde_json::json!({
                        "ok": false,
                        "gate": "evidence_recheck",
                        "message": refusal.to_string(),
                        "reasons": refusal.reasons,
                    })),
                )
                    .into_response());
            }
        };
    let now = crate::client_source::records::now_rfc3339();
    if earlier {
        let holds = crate::export_recheck::records_at(&holds, &now);
        return Ok(reviewed.with_recheck_holds_of_earlier(&holds));
    }
    let outcome = match state.recheck_holds.sync(project_id, &holds, &now) {
        Ok(outcome) => outcome,
        Err(e) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({
                    "ok": false,
                    "message": format!("could not record the evidence re-check holds: {e}"),
                })),
            )
                .into_response());
        }
    };
    if !outcome.newly_held.is_empty() {
        let listed: Vec<serde_json::Value> = outcome
            .newly_held
            .iter()
            .map(|h| serde_json::json!({ "path": h.path, "reason": h.reason }))
            .collect();
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "ok": false,
                "gate": "evidence_recheck_hold",
                "message": format!(
                    "the evidence re-check held {} finding(s) for review: {}. Decide each one, \
                     then export again",
                    listed.len(),
                    outcome
                        .newly_held
                        .iter()
                        .map(|h| h.path.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                "holds": listed,
            })),
        )
            .into_response());
    }
    // Every hold this call found, new or already recorded, on the rows it checked. Never a second
    // read of the stores: by now another export may have dropped a hold, and the reviewer may have
    // added a row nothing checked.
    Ok(reviewed.with_recheck_holds(&outcome.records))
}

/// [`reviewed_for_export_of`] the latest inspection. Unit tests only.
#[cfg(test)]
fn reviewed_for_export(
    state: &AppState,
    project_id: &str,
    sealed: &crate::onboard::SealedReport,
    request_dispositions: &std::collections::HashMap<String, crate::report_export::DispositionWire>,
) -> Result<crate::report_export::ReviewedReport, String> {
    reviewed_for_export_of(state, project_id, sealed, request_dispositions, None, None)
}

/// The scan an export reads (#790): with no id, or the latest's own, the last scan exactly as
/// before (`None` when there is none); with an earlier inspection's id, that inspection's report
/// and its id. An unknown id is refused.
#[allow(clippy::result_large_err)]
fn exported_scan(
    state: &AppState,
    project_id: &str,
    inspection: Option<&str>,
) -> Result<(Option<crate::onboard::ScanReport>, Option<String>), Response> {
    match crate::served_inspection::served(state, project_id, inspection)? {
        Some(shown) if shown.earlier => Ok((Some(shown.entry.report), Some(shown.entry.id))),
        _ => Ok((state.get_last_scan(project_id), None)),
    }
}

/// The 422 refusal for a stamp that is not a date: what stood at the earlier inspection is not
/// known, so nothing is exported from guesses.
#[allow(clippy::result_large_err)]
fn as_then_refusal(message: String) -> Response {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(serde_json::json!({ "ok": false, "gate": "as_then", "message": message })),
    )
        .into_response()
}

/// The records of an earlier inspection as they stood when the next one replaced it
/// ([`crate::earlier_export::AsOf`]); `None` for the latest. A stamp that is not a date refuses
/// with one sentence.
#[allow(clippy::result_large_err)]
fn as_of_for(
    state: &AppState,
    project_id: &str,
    earlier_id: Option<&str>,
) -> Result<Option<crate::earlier_export::AsOf>, Response> {
    let Some(earlier_id) = earlier_id else {
        return Ok(None);
    };
    crate::earlier_export::AsOf::of_entry(state, project_id, earlier_id).map_err(as_then_refusal)
}

/// The decisions an export reads, as they stand or as they stood at `as_of`: the ones in force
/// (`.0`) and every record (`.1`).
fn decisions_of(
    state: &AppState,
    project_id: &str,
    as_of: Option<&crate::earlier_export::AsOf>,
) -> Result<
    (
        Vec<camerata_api_types::decisions::Decision>,
        Vec<camerata_api_types::decisions::Decision>,
    ),
    String,
> {
    let all = match as_of {
        Some(as_of) => as_of.decisions(state.decisions.list(project_id))?,
        None => state.decisions.list(project_id),
    };
    let active = all.iter().filter(|d| d.is_active()).cloned().collect();
    Ok((active, all))
}

/// The reviewer's overlay over a sealed report ([`reviewed_before_recheck`]) with the holds the
/// export re-check recorded (#559) marked on the rows they name: what the review reads and an
/// export that is not re-checked show. The recorded holds are the latest inspection's, so an
/// earlier one (`run_id`) is read without them.
fn reviewed_for_export_of(
    state: &AppState,
    project_id: &str,
    sealed: &crate::onboard::SealedReport,
    request_dispositions: &std::collections::HashMap<String, crate::report_export::DispositionWire>,
    run_id: Option<&str>,
    as_of: Option<&crate::earlier_export::AsOf>,
) -> Result<crate::report_export::ReviewedReport, String> {
    let reviewed = reviewed_before_recheck(
        state,
        project_id,
        sealed,
        request_dispositions,
        run_id,
        as_of,
    )?;
    Ok(match run_id {
        Some(_) => reviewed,
        None => reviewed.with_recheck_holds(&state.recheck_holds.get(project_id)),
    })
}

/// The reviewer's overlay over a sealed report, for an export: the decisions and edits of the
/// project's stores applied with [`crate::report_export::apply_overlay`], with no recorded hold
/// marked. A file route hands it to [`recheck_reviewed`], which marks the holds itself. `run_id`
/// names an earlier inspection (#790) and `None` is the latest; the Engine Check's verdicts and
/// the standards rulings are that inspection's own. With `as_of` the decisions, edits and added
/// findings are the ones the inspection had then. The request's own dispositions (an older
/// client's) are used only while the decision store holds no live record for the project, and any
/// disagreement with the store is logged ([`crate::decisions::effective_dispositions`]).
fn reviewed_before_recheck(
    state: &AppState,
    project_id: &str,
    sealed: &crate::onboard::SealedReport,
    request_dispositions: &std::collections::HashMap<String, crate::report_export::DispositionWire>,
    run_id: Option<&str>,
    as_of: Option<&crate::earlier_export::AsOf>,
) -> Result<crate::report_export::ReviewedReport, String> {
    let effective = crate::decisions::effective_dispositions(
        &state.decisions,
        project_id,
        request_dispositions,
    );
    effective.log_disagreements(project_id);
    // The Engine Check's verdicts of the run being exported (the latest inspection's): a No
    // nobody corrected is refused by the release gate, and an unreadable file is too.
    let run_id = match run_id {
        Some(run_id) => run_id.to_string(),
        None => state
            .inspections
            .latest(project_id)
            .map(|e| e.id)
            .unwrap_or_default(),
    };
    // The escalation line the project's settings give now, the one the review screens show.
    // The rules the inspection ran with: the line reads an uncited AI finding or a missing fix
    // as a hold only against them, as the report's held bucket does.
    let rules = crate::export_rules::rules_for_review(state, project_id, sealed.run_id.as_deref());
    let marked = state.projects.get(project_id).map_or_else(
        || sealed.clone(),
        |p| crate::report_export::re_mark_line(sealed, &p.review, rules.as_ref()),
    );
    // A report saved before the convention model gets its records from what it has, so the
    // rows are tagged by the same rules as a new one (design section 9).
    let marked = marked.overlaid(crate::conventions::upgrade);
    let sealed = &marked;
    let (decisions, edits, added, checks) = match as_of {
        Some(as_of) => (
            decisions_of(state, project_id, Some(as_of))?.1,
            as_of.edits(state.edits.list(project_id))?,
            as_of.added(state.edits.added(project_id))?,
            as_of.checks(state.checks.list(project_id))?,
        ),
        None => (
            state.decisions.list(project_id),
            state.edits.list(project_id),
            state.edits.added(project_id),
            state.checks.list(project_id),
        ),
    };
    let active_edits = edits.iter().filter(|e| e.is_active()).cloned().collect();
    // Words for the client, not the state of an inspection: the ones that hold now, for an earlier
    // inspection too.
    let texts = state.edits.client_texts(project_id);
    let decisions = crate::client_wording::with_client_reasons(decisions, &texts);
    let reviewed = crate::report_export::apply_overlay_under_rules(
        sealed,
        &decisions,
        &edits,
        &added,
        &crate::conventions::rulings_ever_for_run(&state.decisions.standards(project_id), &run_id),
        rules.as_ref(),
    )
    .with_engine_check(
        state
            .engine_check
            .evidence_for(project_id, &run_id, active_edits),
    )
    .with_checks(&checks);
    // An earlier inspection is read from its own records only: the legacy dispositions a request
    // carries are today's.
    let reviewed = if as_of.is_some() || decisions.iter().any(|d| d.is_active()) {
        reviewed
    } else {
        reviewed.with_legacy_dispositions(effective.map)
    };
    Ok(reviewed.with_client_texts(&texts))
}

/// `camerata-inspection-{repo-slug}-{short-sha}` (no extension) — the shared filename stem for
/// EVERY inspection-export artifact (the standalone PDF, and the product-export ZIP; the
/// workbook inside the zip gets its own `-findings` infix, see [`export_product`]). Kept as
/// ONE function so the PDF route and the product-export route can never derive two
/// different names for what is, underneath, the exact same scan. P6 (2026-09-29): renamed from
/// `camerata-audit-*` — the product is "Codebase Inspection" and this stem is client-visible
/// (the actual downloaded filename), not an internal-only identifier.
///
/// `pub`: also called directly by `camerata inspect` (the headless CLI export path,
/// `camerata-cli/src/inspect_cmd.rs`) so its zip's filename stem can never drift from this
/// HTTP handler's — same function, not a re-derived copy.
pub fn report_filename_stem(report: &crate::onboard::ScanReport) -> String {
    report_filename_stem_for(report, "")
}

/// [`report_filename_stem`] for a project titled `project_title`. A project of several repos is
/// named for the project and the number of repos (`camerata-inspection-acme-shop-3-repos`), not
/// for its first repo and that repo's commit, which would label three services' report with one
/// of them. A blank title falls back to the owner the repos share, then to `multi`. A project of
/// one repo keeps the repo and commit name it always had.
pub fn report_filename_stem_for(
    report: &crate::onboard::ScanReport,
    project_title: &str,
) -> String {
    if report.repos.len() > 1 {
        let slug = slugify_for_filename(project_title);
        let slug = if slug.is_empty() {
            shared_owner_slug(&report.repos).unwrap_or_else(|| "multi".to_string())
        } else {
            slug
        };
        return format!("camerata-inspection-{slug}-{}-repos", report.repos.len());
    }
    let repo_slug = report
        .repos
        .first()
        .map_or("repo", |r| report_export::repo_names::client_repo_name(r))
        .replace('/', "-");
    let short_sha = report
        .provenance
        .audited_refs
        .first()
        .and_then(|r| r.sha.as_deref())
        .map(|s| s.chars().take(7).collect::<String>())
        .unwrap_or_else(|| "nosha".to_string());
    format!("camerata-inspection-{repo_slug}-{short_sha}")
}

/// Lower-case letters and digits of `text`, joined by single hyphens: a filename-safe slug.
fn slugify_for_filename(text: &str) -> String {
    let mut out = String::new();
    let mut pending_hyphen = false;
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            if pending_hyphen && !out.is_empty() {
                out.push('-');
            }
            pending_hyphen = false;
            out.push(c.to_ascii_lowercase());
        } else {
            pending_hyphen = true;
        }
    }
    out
}

/// The owner every `owner/repo` in `repos` shares, slugified, when there is one.
/// A local folder has no owner, whatever Camerata files it under.
fn shared_owner_slug(repos: &[String]) -> Option<String> {
    let mut owners = repos.iter().map(|r| {
        report_export::repo_names::client_repo_name(r)
            .split_once('/')
            .map(|(owner, _)| owner)
    });
    let first = owners.next()??;
    owners
        .all(|o| o == Some(first))
        .then(|| slugify_for_filename(first))
        .filter(|s| !s.is_empty())
}

/// `GET /api/projects/:id/product-export/progress`: which saved inspection the question is about,
/// and where its export is while one runs (#1715). It reads no report.
async fn product_export_progress(
    State(state): State<AppState>,
    Path(id): Path<String>,
    axum::extract::Query(q): axum::extract::Query<crate::served_inspection::InspectionQuery>,
) -> Json<camerata_api_types::export_progress::InspectionExports> {
    let inspection = state.inspections.named(&id, q.id()).map(|named| named.id);
    let running = inspection
        .as_deref()
        .and_then(|it| state.exports_running.of(&id, it, q.export_name()));
    Json(camerata_api_types::export_progress::InspectionExports {
        inspection,
        running,
    })
}

/// `POST /api/projects/:id/product-export` — the primary export button's target: a ZIP
/// containing the SAME curated PDF `/audit-report` produces, a fully-formatted Excel
/// workbook (the uncut dataset — every finding, false positives on their own sheet,
/// per-category sheets, a full coverage sheet), and a short `README.txt` manifest. Body,
/// 404/500 contract, and re-derivation-on-every-call semantics are identical to
/// [`export_audit_report`] (see [`AuditReportReq`]) — this handler just builds BOTH
/// artifacts from the same `build_report_json` pass instead of one.
///
/// If `compile_pdf` fails (typst missing/erroring), the whole export fails with the same
/// 500 message the PDF-only route uses today — a half-product (xlsx-only zip) is a support
/// headache, and the error message already tells the user how to fix it (install typst).
async fn export_product(
    State(state): State<AppState>,
    Path(id): Path<String>,
    axum::extract::Query(q): axum::extract::Query<crate::served_inspection::InspectionQuery>,
    Json(mut req): Json<AuditReportReq>,
) -> Response {
    use axum::http::{header, StatusCode};
    use axum::response::IntoResponse;
    use camerata_api_types::export_progress::ExportStep;

    let Some(project) = state.projects.get(&id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "ok": false, "message": "no such project" })),
        )
            .into_response();
    };
    // Named once, here: a new inspection is the latest from the moment it is saved, and nothing of
    // this export is its own.
    let exported_id = state.inspections.named(&id, q.id()).map(|named| named.id);
    // Listed until this handler ends, however it ends.
    let running = exported_id
        .as_deref()
        .map(|it| state.exports_running.begin(&id, it, q.export_name()));
    let progress = running
        .as_ref()
        .map_or_else(crate::export_progress::Progress::none, |r| r.progress());
    // A damaged decision, edit or check file means the reviewer's work is unknown: nothing is exported
    // from guesses.
    if state.decisions.is_corrupt(&id) {
        return crate::decisions::routes::corrupt_response();
    }
    if state.edits.is_corrupt(&id) {
        return crate::edits::routes::corrupt_response();
    }
    if state.checks.is_corrupt(&id) {
        return crate::checks::routes::corrupt_response();
    }

    // The inspection named (#790): an unknown id is refused with its one sentence. An earlier
    // inspection is exported again (#1189), and its package is recorded on it.
    let named = exported_id.as_deref().or(q.id());
    let (report, earlier_id) = match exported_scan(&state, &id, named) {
        Ok(found) => found,
        Err(r) => return r,
    };
    let as_of = match as_of_for(&state, &id, earlier_id.as_deref()) {
        Ok(as_of) => as_of,
        Err(r) => return r,
    };
    let Some(report) = report else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({
                "ok": false,
                "message": "No scan results available for this project. Run an audit first."
            })),
        )
            .into_response();
    };
    // #1005: an inspection with no readable key-value record offers the check that makes one.
    if let Some(refused) =
        crate::key_values::check_route::refuse_unrecorded(&id, report.ledger.key_values(), false)
    {
        return refused;
    }
    if let Some(as_of) = &as_of {
        as_of.keep_what_is_missing(&mut req.options.unsynced_changes);
    }
    // Pass-1 W1 seal fix: see the identical comment in `export_audit_report` — this is the
    // "row set is final" point for every artifact this handler builds (PDF, xlsx,
    // json/inspection.json), all three now reading the SAME sealed set.
    let decisions = match decisions_of(&state, &id, as_of.as_ref()) {
        Ok((active, _all)) => active,
        Err(message) => return as_then_refusal(message),
    };
    let report = report.seal_with_restored(&crate::decisions::restored_keys_of(&decisions));

    // The rules the inspection ran with, from its run's snapshot; a missing or damaged one
    // refuses the export (#560).
    let rules = match crate::export_rules::rules_for_export(&state, &id, &report) {
        Ok(rules) => rules,
        Err(refusal) => return crate::export_rules::refusal_response(&refusal),
    };

    // The same options, set the same way, as the PDF route (`prepare_export_options`).
    prepare_export_options(&mut req.options, &project, &report);
    req.options.operator_roots = state.export_operator_roots(&project);
    req.options.earlier = state.earlier_named(&id, exported_id.as_deref());

    // ONE assembly (`release_gate::build_product_package`) and ONE path to zip bytes
    // (`release_gate::release`), shared by this handler, the PDF route, `camerata inspect
    // --export` and the sample generator: see `gated_release`.
    // The reviewer's overlay (decisions, edits, additions, merges, splits) over the sealed rows:
    // after the seal, before the gate, in every export.
    let reviewed = match reviewed_before_recheck(
        &state,
        &id,
        &report,
        &req.dispositions,
        earlier_id.as_deref(),
        as_of.as_ref(),
    ) {
        Ok(reviewed) => reviewed,
        Err(message) => return as_then_refusal(message),
    };
    progress.at(ExportStep::CheckingEvidence, 0, 0);
    // A client export re-checks each row's evidence against the clone at the inspected commit.
    let reviewed =
        match recheck_reviewed(&state, &id, &report, reviewed, &req, earlier_id.is_some()).await {
            Ok(reviewed) => reviewed,
            Err(response) => return response,
        };
    let released = match Box::pin(gated_release(&reviewed, &rules, &req.options, &progress)).await {
        Ok(gated) => gated.released,
        Err(response) => return response,
    };
    // Proof the gate ran, visible to the cockpit without reading the zip.
    let release_checks = released.report.check_names().join(", ");
    // Remember what was delivered on the inspection it came from (hash and manifest), which need
    // not be the latest any more. A failure to save never blocks the export the operator asked for.
    if let Some(entry) = exported_id.as_deref() {
        let package = released.package_record();
        if let Err(e) = state
            .inspections
            .set_package_of(&id, entry, package.clone())
        {
            tracing::warn!(project = %id, "could not record the delivered package: {e}");
        }
        if !req.options.internal {
            state.keep_delivered_rows(&id, &released, &package, &reviewed);
        }
    }
    // A client package released from a saved run is recorded on that run (#646), as the command
    // line records its own export, so a later recheck seals the next version, not this one again.
    // The run is the one the exported report came from (`report.run_id`), never the newest
    // inspection entry: that entry's id is an inspection id and names no run folder.
    if !req.options.internal {
        if let Some(run_id) = report.run_id.as_deref() {
            if let Err(e) = crate::run_store::record_release_from_app(run_id) {
                tracing::warn!(project = %id, "could not record the release on the run: {e}");
            }
        }
    }
    let words_left = crate::client_wording::words_left(&released.report);
    let stem = released.stem;
    let zip_bytes = released.bytes;

    let filename = format!("{stem}.zip");

    let mut response = (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
            (
                header::HeaderName::from_static("x-camerata-release-checks"),
                release_checks,
            ),
        ],
        zip_bytes,
    )
        .into_response();
    // A word that sounds like a certificate never stops the package; what nobody changed or
    // accepted is said beside it.
    if let Some(value) = words_left
        .and_then(|left| serde_json::to_string(&left).ok())
        .and_then(|json| header::HeaderValue::from_str(&crate::client_wording::ascii(&json)).ok())
    {
        response.headers_mut().insert(
            header::HeaderName::from_static(camerata_api_types::review_view::WORDS_LEFT_HEADER),
            value,
        );
    }
    response
}

/// The 422 the export routes return when the inspection setup has no client name:
/// `{ ok: false, gate: "client_name", message }`, the message saying where to enter it.
fn client_name_required_response(missing: &crate::report_export::ClientNameRequired) -> Response {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(serde_json::json!({
            "ok": false,
            "gate": "client_name",
            "message": missing.to_string(),
        })),
    )
        .into_response()
}

/// The 422 the export routes return when the run did not complete and the export is for a client:
/// `{ ok: false, gate: "incomplete_run", message, reasons }`. The message carries the same
/// reasons the CLI prints, so the cockpit shows the operator why nothing was exported.
fn run_incomplete_response(incomplete: &crate::report_export::RunIncomplete) -> Response {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(serde_json::json!({
            "ok": false,
            "gate": "incomplete_run",
            "message": incomplete.to_string(),
            "reasons": incomplete.reasons,
        })),
    )
        .into_response()
}

/// The 422 the export routes return when the package cannot be dated (#780):
/// `{ ok: false, gate: "inspection_date", message }`.
fn inspection_date_unreadable_response(
    undated: &crate::release_gate::InspectionDateUnreadable,
) -> Response {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(serde_json::json!({
            "ok": false,
            "gate": "inspection_date",
            "message": undated.to_string(),
        })),
    )
        .into_response()
}

/// The 422 the export routes return when the report covers fewer repos than the project holds:
/// `{ ok: false, gate: "repositories", message, repos }`.
fn repositories_missing_response(missing: &crate::report_export::RepositoriesMissing) -> Response {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(serde_json::json!({
            "ok": false,
            "gate": "repositories",
            "message": missing.to_string(),
            "repos": missing.repos,
        })),
    )
        .into_response()
}

/// The 422 the export routes return when the release gate refuses: `{ ok: false, gate:
/// "release", stem, message, problems: [{check, file, location, message, evidence}] }`. The
/// message is the gate's own fail-loud block and every field is already redacted, so the body
/// can be shown verbatim (and copied by the operator) without ever carrying a secret value.
fn release_blocked_response(failure: &crate::release_gate::GateFailure) -> Response {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(serde_json::json!({
            "ok": false,
            "gate": "release",
            "stem": failure.stem_for_display(),
            "message": failure.to_string(),
            "problems": failure.report.problems_json(),
        })),
    )
        .into_response()
}

/// How the README's tickets paragraph ends: the sheet it tells the reader to filter. The release
/// gate looks for this text to add its sentence about a report with no review tree, so the two
/// cannot disagree.
pub(crate) fn tickets_paragraph_end() -> String {
    format!(" {} sheet on.\n", xlsx_export::vocabulary::ALL_PROBLEMS)
}

/// The README.txt bundled inside the product-export zip.
///
/// A CLIENT README says what each file is and how to import the tickets, and nothing else: no
/// model role or model name, no corpus hash, no engine commit, no release-check list, no
/// disclaimer (the PDF carries it). Those live in `manifest.json` and are the operator's.
///
/// An INTERNAL README (`internal`, the operator's own review package) is the same text followed
/// by the provenance lines and the advisory disclaimer. The provenance lines (repos,
/// generated-at, commit, engine version, corpus version, rules last reviewed, models, release
/// checks) come from [`ManifestProvenance::readme_lines`], the human rendering of the SAME struct
/// `manifest.json`'s `inspection` block is rendered from ([`ManifestProvenance::inspection_json`]),
/// so the two cannot drift. The disclaimer is `report_export::AUDIT_REPORT_DISCLAIMER`, never a
/// second, drifting copy of that paragraph.
///
/// `pub`: reused verbatim by `camerata inspect` (see [`report_filename_stem`]'s doc comment)
/// so the headless export's README text can never diverge from the HTTP product-export's.
pub fn product_export_readme(
    stem: &str,
    provenance: &ManifestProvenance,
    internal: bool,
) -> String {
    use xlsx_export::tickets::{INLINE_SITES, TICKET_HEADERS};
    use xlsx_export::vocabulary as v;

    // Every sheet the README names is spelled from the vocabulary, so a renamed sheet renames
    // the README with it.
    let [title, description, priority, labels, estimate, task_id, fix_ids, places, place_list] =
        TICKET_HEADERS;
    // A project of several repos gets one more paragraph: where the services differ on a rule.
    let patterns = if provenance.repos.len() > 1 {
        format!(
            "{services}\n\
             \x20 Where the services of this project differ on a rule: the {services} sheet of the\n\
             \x20 workbook, a section in the PDF and a patterns_across_services key in {inspection}.\n\
             \x20 An observation, not a problem: it has no severity and is in no count.\n\
             \n",
            services = v::PATTERNS_ACROSS_SERVICES,
            inspection = package_paths::INSPECTION_JSON,
        )
    } else {
        String::new()
    };
    let tickets_end = tickets_paragraph_end();
    // One line, and only for an inspection that continues from a delivered one (#418).
    let earlier = provenance
        .earlier
        .as_ref()
        .map(|named| format!("{}\n", named.readme_line()))
        .unwrap_or_default();
    let sharing = indented(
        &package_paths::Sharing::new(
            provenance.client_name.as_deref().unwrap_or_default(),
            &provenance.made_by,
        )
        .readme(),
    );
    let files = format!(
        "Codebase Inspection - Product Export\n\
         =====================================\n\
         \n\
         This ZIP holds the files below. All of them come from the same inspection.\n\
         {earlier}\n\
         Sharing this package\n\
{sharing}\
         \n\
         {pdf}\n\
         \x20 The report to read first. It has the cover, the executive summary, the scorecard by\n\
         \x20 area, the severity by effort matrix, the problems with their citations and fixes,\n\
         \x20 what is healthy, the dependency snapshot and how the inspection was done. It is\n\
         \x20 written for the people who decide about the fixes. Problems ruled out are left out\n\
         \x20 and counted once, in the methodology section.\n\
         \n\
         {workbook}\n\
         \x20 The complete working list for the engineers doing the fixes. Open the {start} sheet\n\
         \x20 first: it lists the sheets and says what each one holds, and the {glossary} sheet says\n\
         \x20 what every word and column means. The {fix_plan} sheet has one row for each fix, in the\n\
         \x20 order to do them. The {tasks} sheet has one row for each {task}: one thing to do, the\n\
         \x20 fixes it addresses and one ticket. The {all_problems} sheet has every problem once, as a row to\n\
         \x20 sort and filter, with the place it was seen and what to do there. The {needs} sheet\n\
         \x20 holds the problems a reviewer must rule on before anyone acts on them. {conventions},\n\
         \x20 {departures} and {dependencies} say what the code already does consistently,\n\
         \x20 where it departs from that and which packages it depends on are vulnerable. The\n\
         \x20 {rules_checked} sheet lists every rule we set out to check and what came of it,\n\
         \x20 the {ruled_out} sheet gives the reason each problem was ruled out and the\n\
         \x20 {not_checked} sheet lists what we could not or did not check, so nothing is dropped\n\
         \x20 silently. The last sheets are for reviewers: {source_rows}, {decisions} and\n\
         \x20 {grouped}.\n\
         \n\
         {inspection}\n\
         \x20 The whole inspection in one file. Every row that was not ruled out, of every kind: the\n\
         \x20 rows behind {all_problems}, {conventions} and {not_checked} together, before the\n\
         \x20 {all_problems} sheet shows each problem once. For scripts, CI and other tools:\n\
         \x20 severity, area, repo, path and line, the code seen, the explanation, the fix, the\n\
         \x20 decision so far, effort, confidence, citation and more, wrapped with the report's\n\
         \x20 summary counts.\n\
         \n\
         {decisions_json}\n\
         \x20 Every decision record the report was reviewed with: what was ruled on which place or\n\
         \x20 group of places, and whether a reason was recorded. The {decisions} sheet of the\n\
         \x20 workbook is the same list.\n\
         \n\
         {csv_dir} and {json_dir}\n\
         \x20 One file for each table of the workbook named here, as CSV and as JSON, for tools that\n\
         \x20 do not read Excel: the problems, departures, conventions, dependencies, ruled out\n\
         \x20 rows, rules checked and rules applied. The not-assessed files hold only the rules the\n\
         \x20 review could not complete; the full list of what was not checked is the {not_checked}\n\
         \x20 sheet. The all-findings files hold the same rows as {inspection}, as one\n\
         \x20 flat table. The {json_dir} folder also holds {inspection} and {decisions_json}.\n\
         \n\
         {manifest}\n\
         \x20 The list of the files in this ZIP with a checksum for each. It stays at the top\n\
         \x20 level because it describes the whole ZIP.\n\
         \n\
         {tickets_csv}\n\
         \x20 One ticket for each {task}: one thing to do that addresses one or more fixes that still\n\
         \x20 have places to change. Most tickets are one fix (one kind of problem with one cause).\n\
         \x20 One step that makes several fixes, such as one run of a linter's automatic fix, is\n\
         \x20 one ticket that lists each of them. Every fix of the {fix_plan} sheet is on exactly\n\
         \x20 one ticket. A place ruled out or accepted as a risk is on no ticket.\n\
         \x20 Columns: {title}, {description}, {priority}, {labels}, {estimate}, {task_id}, {fix_ids},\n\
         \x20 {places} and {place_list}. {places} counts the places of the ticket and {place_list}\n\
         \x20 names the first {INLINE_SITES}, then points to the {all_problems} sheet. {task_id}\n\
         \x20 names the ticket's row on the {tasks} sheet. {fix_ids} lists the {fix_id} of each fix\n\
         \x20 the ticket addresses, one to a line. To import the file:\n\
         \x20 - Jira: map {title} to Summary, {description} to Description, {priority} to Priority\n\
         \x20   (Highest, High, Medium or Low), {labels} to Labels (split on commas) and {place_list} to\n\
         \x20   any text field. {estimate} is text, not a duration. It is for the whole ticket:\n\
         \x20   a fix is one change with one estimate, however many places it has. A ticket of\n\
         \x20   several fixes adds their estimates up.\n\
         \x20 - Linear: {title}, {description} and {labels} map to the fields of the same name.\n\
         \x20   {priority} maps as Highest to Urgent, High to High, Medium to Medium and Low to\n\
         \x20   Low.\n\
         \x20 - GitHub Issues: map {title} to Title, {description} to Body and {labels} to Labels\n\
         \x20   (comma separated). {priority} and {estimate} have no field there, so put them in\n\
         \x20   the body or drop them.\n\
         \x20 Keep {fix_ids} in a custom field or in the body: each is a {fix_id} to filter the\n\
         \x20{tickets_end}\n",
        start = v::START_HERE,
        glossary = v::GLOSSARY,
        fix_plan = v::FIX_PLAN,
        all_problems = v::ALL_PROBLEMS,
        needs = v::NEEDS_A_DECISION,
        conventions = v::YOUR_CONVENTIONS,
        departures = v::DEPARTURES,
        dependencies = v::DEPENDENCIES,
        rules_checked = v::RULES_CHECKED,
        ruled_out = v::RULED_OUT,
        not_checked = v::NOT_CHECKED,
        source_rows = v::ALL_SOURCE_ROWS,
        decisions = v::REVIEWER_DECISIONS,
        grouped = v::HOW_PROBLEMS_WERE_GROUPED,
        fix_id = v::H_FIX_ID,
        task = v::TASK,
        tasks = v::TASKS,
        pdf = package_paths::pdf_name(stem),
        workbook = package_paths::workbook_name(stem),
        inspection = package_paths::INSPECTION_JSON,
        decisions_json = package_paths::DECISIONS_JSON,
        manifest = package_paths::MANIFEST_JSON,
        tickets_csv = package_paths::TICKETS_CSV,
        csv_dir = package_paths::CSV_DIR,
        json_dir = package_paths::JSON_DIR,
    );
    if !internal {
        return format!("{}\n", format!("{files}{patterns}").trim_end());
    }
    format!(
        "{files}\n{patterns}{}\n{}\n",
        provenance.readme_lines(),
        crate::report_export::audit_report_disclaimer(provenance.repos.len()),
    )
}

/// The current wall-clock time as a `zip::DateTime`, for stamping every entry's
/// last-modified field with the actual build time.
///
/// By design these are the time of the export, not the inspection date (#780): they say when each
/// file was written. Every date the package states about the inspection is read from the report
/// (`report_export::scan_instant`), never from these.
///
/// The `zip` crate's `SimpleFileOptions::default()` leaves `last_modified_time` at its own
/// `Default` — the DOS epoch, 1980-01-01 — unless a caller sets one explicitly. `zip`'s own
/// `DateTime::default_for_write()` helper would paper over this, but only when the crate's
/// `time` (or `chrono`) cargo feature is enabled; this workspace builds `zip` with
/// `default-features = false, features = ["deflate"]`, so that helper silently falls back to
/// the same 1980 default. Building the `DateTime` by hand from `chrono` (already a
/// `camerata-server` dependency, independent of `zip`'s own optional features) avoids adding
/// a cargo feature just for this. Falls back to the DOS epoch only if the current date is
/// somehow outside the format's representable range (year 1980..=2107) — never panics.
fn zip_now() -> zip::DateTime {
    use chrono::{Datelike, Timelike};
    let now = chrono::Utc::now();
    zip::DateTime::from_date_and_time(
        now.year() as u16,
        now.month() as u8,
        now.day() as u8,
        now.hour() as u8,
        now.minute() as u8,
        now.second() as u8,
    )
    .unwrap_or_default()
}

/// One inspected repository in the manifest's `inspection.repos`: its name and the exact commit
/// the scan read, so a recipient can tie the findings to a state of the code.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProvenanceRepo {
    /// `owner/repo`, as on the report cover.
    pub name: String,
    /// Full commit SHA (`git rev-parse HEAD`) the scan recorded for this repo. `None` when the
    /// source dir was not a git repo or the scan could not read it: an honest absence, never a
    /// guess.
    pub commit: Option<String>,
    /// True when the working tree had uncommitted changes at scan time, so `commit` is the base
    /// the scanned code was modified from, not an exact description of it. Always `false` while
    /// `commit` is `None` (there is nothing to be dirty relative to).
    pub dirty: bool,
}

/// Which model backend and provider produced an inspection, recorded in the export so a client
/// can see the chain their code went through (`api` / `anthropic` for a client inspection).
///
/// `provider` is an open string, not an enum: a future Bedrock-served run is recorded by
/// constructing `ModelRecord::new(backend, "bedrock")`, with no change to the manifest, the
/// README or the release gate's agreement check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelRecord {
    /// `ProjectBackend::provenance_name()`: `api` or `cli`.
    pub backend: String,
    /// The model provider, e.g. [`ModelRecord::ANTHROPIC`].
    pub provider: String,
    /// Every model the inspection actually ran, by role, in a stable order. Filled from the
    /// scan's own provenance by [`ModelRecord::with_models_from`] when the package is built, so
    /// it states what ran, never what was configured. Empty when no model ran.
    pub models: Vec<crate::client_lock::ModelRole>,
    /// The inspection was a client engagement ([`crate::client_lock`]).
    pub client_engagement: bool,
}

impl ModelRecord {
    /// The Anthropic provider (the Messages API, and Claude Code, which is Anthropic's too).
    pub const ANTHROPIC: &'static str = "anthropic";

    pub fn new(backend: crate::llm::ProjectBackend, provider: &str) -> Self {
        Self {
            backend: backend.provenance_name().to_string(),
            provider: provider.to_string(),
            models: Vec::new(),
            client_engagement: false,
        }
    }

    /// `backend` served by Anthropic: today's only provider.
    pub fn anthropic(backend: crate::llm::ProjectBackend) -> Self {
        Self::new(backend, Self::ANTHROPIC)
    }

    /// This record, marked as a client engagement or not.
    pub fn with_client_engagement(mut self, client_engagement: bool) -> Self {
        self.client_engagement = client_engagement;
        self
    }

    /// This record with `models` replaced by the models the scan recorded as having run: the
    /// scan pass, calibration and the clone judge, each only when present.
    pub fn with_models_from(mut self, provenance: &crate::onboard::ScanProvenance) -> Self {
        self.models = [
            ("the inspection", &provenance.audit_model),
            ("calibration", &provenance.calibration_model),
            ("the clone judge", &provenance.clone_judge_model),
        ]
        .into_iter()
        .filter_map(|(role, model)| {
            let model = model.as_deref()?.trim();
            (!model.is_empty()).then(|| crate::client_lock::ModelRole {
                role: role.to_string(),
                model: model.to_string(),
            })
        })
        .collect();
        self
    }
}

/// Provenance for the product ZIP's `manifest.json` `inspection` block (design:
/// `docs/design/2026-10-20_machine-readable-exports.md`). The hard fields are `Option` so the
/// manifest's SHAPE is always complete even when a value was not recorded. `engine_version` is
/// not here: the manifest fills it from the server crate's own `CARGO_PKG_VERSION`, so it can
/// never drift from the binary that produced the package.
///
/// Both export entry points (`export_product`, `camerata inspect --export`) build this through
/// [`crate::client_provenance::export_provenance`], the one place that fills every field.
#[derive(Debug, Clone, Default)]
pub struct ManifestProvenance {
    /// Repositories inspected, each with the commit the scan recorded for it.
    pub repos: Vec<ProvenanceRepo>,
    /// ISO/human generated-at, from the report cover.
    pub generated_at: String,
    /// A deterministic content digest of the rule corpus, when computed
    /// ([`camerata_rules::corpus_version`]).
    pub corpus_version: Option<String>,
    /// The client-visible staleness date ("rules last reviewed on …"): the oldest effective
    /// review date across the rules the scan used
    /// (assembled in [`crate::client_provenance`]). `None` while any used rule has never
    /// been reviewed: an honest absence, never a fabricated date.
    pub rules_last_reviewed: Option<String>,
    /// The model backend and provider that ran the inspection. `None` when the caller did not
    /// record one (an honest absence: `null` in the manifest, no README line).
    pub model: Option<ModelRecord>,
    /// True when the operator's spend limit stopped part of this inspection, so it is
    /// INCOMPLETE. States only that fact: no dollar figure is exported (cost numbers are
    /// operator-only). What was not run is listed in the report's failed-pass section.
    pub cost_cap_reached: bool,
    /// True when the spend limit stopped work because a call's cost could not be determined (the
    /// limit could not be enforced), not because it was reached. Meaningful only with
    /// [`Self::cost_cap_reached`]; it selects the README line ([`COST_CAP_UNENFORCED_README_LINE`]
    /// instead of [`COST_CAP_README_LINE`]).
    pub cost_cap_unenforced: bool,
    /// "Vulnerability data as of": per feed (CISA KEV, FIRST EPSS, OSV), the date the data
    /// behind the dependency findings was current as of, or plainly that the feed was not
    /// checked. `None` renders as every feed not checked (never an omitted line). Filled from
    /// `ScanProvenance::vulnerability_data`; rendered by [`crate::vuln_intel`].
    pub vulnerability_data: Option<crate::vuln_intel::VulnDataStamp>,
    /// 22c: who the inspection was prepared for (the inspection setup's client name, the same
    /// name the confidentiality marking prints). `None` only for a caller that set none.
    pub client_name: Option<String>,
    /// Who made the package: the brand, else the preparer. The README names them, as the first
    /// page of the PDF does.
    pub made_by: String,
    /// 22c: how many corpus rules the inspection applied (the distinct audited rule ids found
    /// in the loaded corpus). `None` when no corpus was loaded.
    pub corpus_rules_applied: Option<usize>,
    /// 22c: the non-blank lines the inspection read, the figure `camerata count` reports and a
    /// quote is priced on (same file filter, same line definition). `None` when the run read
    /// no local files.
    pub counted_lines: Option<usize>,
    /// 22c: the files the noise filter excluded (build output, lockfiles, vendored and
    /// generated code). `None` when the run read no local files.
    pub excluded_noise_files: Option<usize>,
    /// 22c: the non-blank lines in those excluded files. `None` for a run that did not record
    /// it (a report from before 22c).
    pub excluded_noise_lines: Option<usize>,
    /// Why the inspection did not run to completion (see
    /// [`crate::onboard::ScanReport::incomplete_reasons`]); empty for a complete run. Recorded
    /// only on an internal package: the release gate refuses a package that records any, and a
    /// complete run's manifest and README are unchanged.
    pub incomplete: Vec<String>,
    /// The report version and its two dates, from the cover ([`Self::from_cover`]), which read
    /// them from [`crate::report_export::version_dates`] (#720): the cover, this manifest and the
    /// README state the same three values, and the release gate holds them equal.
    pub version: ManifestVersion,
    /// For a new report version of a complete run (#646): the seal of the version it replaces.
    /// Recorded only on an internal package; a client package states only the date of the
    /// report it replaces (on the cover).
    pub replaces_report_seal: Option<String>,
    /// The build the inspection was scanned with, as the scan saved it (from the cover,
    /// [`crate::report_export::CoverJson::scanned_with`]); `None` for an inspection saved before
    /// it was recorded. The package build is the running binary ([`Self::package_built_with`]).
    pub scanned_with: Option<crate::onboard::ScanBuild>,
    /// The delivered inspection this one continues from (#418); `None` for a first inspection,
    /// whose README and manifest say nothing about it.
    pub earlier: Option<crate::reinspection::earlier::naming::EarlierNamed>,
}

/// The report version a package states and its two dates (#720), as the cover states them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManifestVersion {
    /// 1 for the report an inspection sealed; 2 and on for a recheck of the complete run.
    pub number: u32,
    /// The date the inspection (or the recheck) finished and this version's findings were sealed.
    pub dated: String,
    /// When the inspection ran.
    pub inspection_date: String,
    /// When the package was made: the day of the export, with that day's decisions.
    pub package_made_on: String,
}

/// The README's report version line (#646, #720): `Report version: N, inspection finished <date>`, and on an
/// internal package of a new version `, replacing the version sealed <seal>`. The release gate
/// renders the same line from the manifest to compare.
pub fn readme_version_line(version: &ManifestVersion, replaces_seal: Option<&str>) -> String {
    let replacing = replaces_seal
        .map(|seal| format!(", replacing the version sealed {seal}"))
        .unwrap_or_default();
    format!(
        "Report version: {}, inspection finished {}{replacing}\n",
        version.number, version.dated
    )
}

/// The README's words for an inspection saved before its scanning build was recorded.
pub const SCANNED_WITH_NOT_RECORDED: &str = "not recorded";

impl ManifestProvenance {
    /// The report cover's repos and generated-at, with each repo's commit taken from the cover's
    /// `audited_refs` (the git identity the scan recorded), and `corpus_version` and
    /// `rules_last_reviewed` absent. Callers that have the corpus fill those two through
    /// [`crate::client_provenance::export_provenance`].
    pub fn from_cover(cover: &crate::report_export::CoverJson) -> Self {
        let repos = cover
            .repos
            .iter()
            .map(|name| {
                // The first ref for this repo that actually recorded a commit.
                let recorded = cover
                    .audited_refs
                    .iter()
                    .find(|r| r.repo == *name && r.sha.is_some());
                ProvenanceRepo {
                    name: name.clone(),
                    commit: recorded.and_then(|r| r.sha.clone()),
                    dirty: recorded.is_some_and(|r| r.dirty),
                }
            })
            .collect();
        Self {
            repos,
            generated_at: cover.generated_at.clone(),
            version: ManifestVersion {
                number: cover.report_version,
                dated: cover.version_dated.clone(),
                inspection_date: cover.generated_at.clone(),
                package_made_on: cover.package_made_on.clone(),
            },
            scanned_with: cover.scanned_with.clone(),
            ..Self::default()
        }
    }

    /// The build making this package: the running binary, never supplied by a caller.
    pub fn package_built_with(&self) -> crate::onboard::ScanBuild {
        crate::onboard::ScanBuild::package_build()
    }

    /// The README's build lines (issue #341), see [`render_build_lines`].
    pub fn build_lines(&self) -> String {
        render_build_lines(self.scanned_with.as_ref(), &self.package_built_with())
    }

    /// Camerata's own version as the manifest and README both state it, so a finding can always
    /// be traced to the engine that produced it. Derived from this crate's `CARGO_PKG_VERSION`
    /// and the git commit the binary was built from ([`ENGINE_COMMIT`]), never supplied by a
    /// caller, so it cannot drift from the binary that built the package. A build outside a git
    /// checkout records no commit, and the version then names the package version alone.
    pub fn engine_version(&self) -> String {
        self.package_built_with().engine_version()
    }

    /// The `manifest.json` `inspection` block. An absent optional value is an explicit JSON
    /// `null` (the field always exists, so a consumer can tell "not recorded" from "not
    /// supported"). Rendered from the same fields as [`Self::readme_lines`].
    pub fn inspection_json(&self) -> serde_json::Value {
        let repos: Vec<serde_json::Value> = self
            .repos
            .iter()
            .map(|r| {
                serde_json::json!({
                    "name": r.name,
                    "commit": r.commit,
                    "dirty": r.dirty,
                })
            })
            .collect();
        let mut inspection = serde_json::json!({
            "repos": repos,
            // Kept for readers of packages made before the two builds below were recorded: the
            // build that made this package, with its full commit.
            "engine_version": self.engine_version(),
            "scanned_with": self.scanned_with.as_ref().map(|b| b.manifest_json(true)),
            "package_built_with": self.package_built_with().manifest_json(false),
            "corpus_version": self.corpus_version,
            "rules_last_reviewed": self.rules_last_reviewed,
            "model_backend": self.model.as_ref().map(|m| &m.backend),
            "model_provider": self.model.as_ref().map(|m| &m.provider),
            "models": self.model.as_ref().map(|m| {
                m.models
                    .iter()
                    .map(|r| serde_json::json!({ "role": r.role, "model": r.model }))
                    .collect::<Vec<_>>()
            }),
            "client_engagement": self.model.as_ref().map(|m| m.client_engagement),
            "cost_cap_reached": self.cost_cap_reached,
            "cost_cap_unenforced": self.cost_cap_reached && self.cost_cap_unenforced,
            "vulnerability_data": crate::vuln_intel::manifest_json(self.vulnerability_data.as_ref()),
            "client_name": self.client_name,
            "corpus_rules_applied": self.corpus_rules_applied,
            "counted_lines": self.counted_lines,
            "excluded_noise_files": self.excluded_noise_files,
            "excluded_noise_lines": self.excluded_noise_lines,
            "release_checks": Self::release_checks(),
        });
        // Present only for an incomplete run, so a complete run's manifest is unchanged.
        if !self.incomplete.is_empty() {
            inspection["run_incomplete"] = serde_json::json!(true);
            inspection["incomplete_reasons"] = serde_json::json!(self.incomplete);
        }
        // The report version and both dates, on every package (#720).
        inspection["report_version"] = serde_json::json!(self.version.number);
        inspection["report_version_dated"] = serde_json::json!(self.version.dated);
        inspection["inspection_date"] = serde_json::json!(self.version.inspection_date);
        inspection["package_made_on"] = serde_json::json!(self.version.package_made_on);
        // Present only on an internal package of a new report version (#646).
        if let Some(seal) = &self.replaces_report_seal {
            inspection["replaces_report_seal"] = serde_json::json!(seal);
        }
        // Present only for an inspection that continues from a delivered one (#418).
        if let Some(earlier) = &self.earlier {
            inspection[crate::reinspection::earlier::naming::KEY] = serde_json::json!(earlier);
        }
        inspection
    }

    /// The release gate's check names, in run order. The README line and the manifest's
    /// `inspection.release_checks` both render this one list (a package only exists if every
    /// one of these passed, because `release_gate::release` returns no bytes otherwise).
    pub fn release_checks() -> Vec<&'static str> {
        crate::release_gate::CheckId::ALL
            .iter()
            .map(|c| c.label())
            .collect()
    }

    /// The README's provenance block: the human rendering of [`Self::inspection_json`] plus
    /// `generated_at`. Every line ends with a newline. A value that is not recorded is OMITTED,
    /// never printed as a placeholder: a fabricated review date or an empty commit is worse
    /// than no line. Gate 7 (`tests/product_export_manifest_gates.rs`) holds this equal to the
    /// manifest.
    pub fn readme_lines(&self) -> String {
        let names: Vec<&str> = self.repos.iter().map(|r| r.name.as_str()).collect();
        let mut out = String::new();
        if let Some(client) = &self.client_name {
            out.push_str(&format!("Prepared for: {client}\n"));
        }
        out.push_str(&format!(
            "Repos inspected: {}\nInspected on: {}\n",
            names.join(", "),
            self.generated_at
        ));
        for repo in &self.repos {
            if let Some(commit) = &repo.commit {
                let note = if repo.dirty {
                    " (the working tree had uncommitted changes)"
                } else {
                    ""
                };
                out.push_str(&format!("Commit ({}): {commit}{note}\n", repo.name));
            }
        }
        out.push_str(&self.build_lines());
        out.push_str(&readme_version_line(
            &self.version,
            self.replaces_report_seal.as_deref(),
        ));
        out.push_str(&format!(
            "Inspection date: {}\nPackage made on: {}\n",
            self.version.inspection_date, self.version.package_made_on
        ));
        if let Some(corpus) = &self.corpus_version {
            out.push_str(&format!("Corpus version: {corpus}\n"));
        }
        if let Some(reviewed) = &self.rules_last_reviewed {
            out.push_str(&format!("Rules last reviewed on {reviewed}\n"));
        }
        if let Some(applied) = self.corpus_rules_applied {
            out.push_str(&format!("Corpus rules applied: {applied}\n"));
        }
        if let Some(lines) = self.counted_lines {
            out.push_str(&format!("Counted lines: {lines}\n"));
        }
        if let Some(files) = self.excluded_noise_files {
            match self.excluded_noise_lines {
                Some(lines) => out.push_str(&format!(
                    "Excluded as noise: {files} files, {lines} lines\n"
                )),
                None => out.push_str(&format!("Excluded as noise: {files} files\n")),
            }
        }
        if let Some(model) = &self.model {
            out.push_str(&format!("Model backend: {}\n", model.backend));
            out.push_str(&format!("Model provider: {}\n", model.provider));
            for r in &model.models {
                out.push_str(&format!("Model ({}): {}\n", r.role, r.model));
            }
            out.push_str(&format!(
                "Client engagement: {}\n",
                if model.client_engagement { "yes" } else { "no" }
            ));
        }
        if self.cost_cap_reached {
            let line = if self.cost_cap_unenforced {
                COST_CAP_UNENFORCED_README_LINE
            } else {
                COST_CAP_README_LINE
            };
            out.push_str(&format!("{line}\n"));
        }
        if !self.incomplete.is_empty() {
            out.push_str(&format!("{INTERNAL_INCOMPLETE_README_LINE}\n"));
            for reason in &self.incomplete {
                out.push_str(&format!("Not complete: {reason}\n"));
            }
        }
        out.push_str(&crate::vuln_intel::readme_lines(
            self.vulnerability_data.as_ref(),
        ));
        out.push_str(&format!(
            "Release checks: {} (all passed)\n",
            Self::release_checks().join(", ")
        ));
        out
    }
}

/// The git commit this binary was built from, recorded by `build.rs` (`CAMERATA_GIT_COMMIT`).
/// `None` for a build outside a git checkout: an honest absence, never a placeholder. Stated in
/// [`ManifestProvenance::engine_version`] (README and `manifest.json`) and in the report cover
/// (`report_export::CoverJson::engine_commit`, which the PDF and `json/inspection.json` render).
pub const ENGINE_COMMIT: Option<&str> = option_env!("CAMERATA_GIT_COMMIT");

/// Whether the tree had uncommitted changes when this binary was built (`build.rs`). Reported on
/// `/api/health` for information; the app compares commits only.
pub const ENGINE_DIRTY: bool = match option_env!("CAMERATA_GIT_DIRTY") {
    Some(flag) => flag.len() == 1 && flag.as_bytes()[0] == b'1',
    None => false,
};

/// The README's build lines (issue #341): one line when the scanning build and the package build
/// are the same build, two when they differ, and "Scanned with: not recorded" before the package
/// line for an inspection saved before the scanning build was recorded. Each line ends with a
/// newline. The README renders it from the provenance and the release gate from the manifest's
/// `scanned_with` and `package_built_with`, so the two must agree.
pub fn render_build_lines(
    scanned: Option<&crate::onboard::ScanBuild>,
    package: &crate::onboard::ScanBuild,
) -> String {
    match scanned {
        Some(scanned) if scanned.same_build(package) => {
            format!("{BUILD_LINE_SAME}{}\n", scanned.readme_label())
        }
        Some(scanned) => format!(
            "{BUILD_LINE_SCANNED}{}\n{BUILD_LINE_PACKAGE}{}\n",
            scanned.readme_label(),
            package.readme_label()
        ),
        None => format!(
            "{BUILD_LINE_SCANNED}{SCANNED_WITH_NOT_RECORDED}\n{BUILD_LINE_PACKAGE}{}\n",
            package.readme_label()
        ),
    }
}

/// The README build line when the inspection was scanned with the build that made the package.
pub const BUILD_LINE_SAME: &str = "Scanned with and package built with: ";
/// The README line of the scanning build when it is not the package build (or not recorded).
pub const BUILD_LINE_SCANNED: &str = "Scanned with: ";
/// The README line of the package build when it is not the scanning build.
pub const BUILD_LINE_PACKAGE: &str = "Package built with: ";

/// The README line of an internal package made from a run that did not complete.
pub const INTERNAL_INCOMPLETE_README_LINE: &str = "INTERNAL INCOMPLETE: this inspection did not \
     run to completion and is not for a client.";

/// `text` in lines of at most 88 characters, two blanks before each, as the README's paragraphs are.
fn indented(text: &str) -> String {
    let mut lines = vec![String::from(" ")];
    for word in text.split_whitespace() {
        if lines.last().map_or(0, String::len) + 1 + word.len() > 88 {
            lines.push(String::from(" "));
        }
        let line = lines.last_mut().expect("there is always a line");
        line.push(' ');
        line.push_str(word);
    }
    lines.join("\n") + "\n"
}

/// The README line that states the inspection was stopped by the operator's spend limit. Printed
/// only when [`ManifestProvenance::cost_cap_reached`] is true; the release gate parses it back.
pub const COST_CAP_README_LINE: &str = "Spend limit: reached. This inspection is INCOMPLETE; the \
     report lists the passes that were not run.";

/// The README line when the spend limit stopped work because a call's cost could not be
/// determined, so the limit could not be enforced (it was not reached). Printed instead of
/// [`COST_CAP_README_LINE`]; the release gate parses both.
pub const COST_CAP_UNENFORCED_README_LINE: &str = "Spend limit: could not be enforced. This \
     inspection is INCOMPLETE; the report lists the passes that were not run.";

/// The one-sentence purpose + per-contract `schema_version` for a file in the product ZIP, keyed
/// by its archive path. `None` schema for formats with no data contract (PDF, xlsx, README).
fn manifest_file_facts(path: &str) -> (String, Option<String>) {
    let base = path.rsplit('/').next().unwrap_or(path);
    let purpose = if path.ends_with(".pdf") {
        "The report for the people who decide about the fixes: the problems, their fixes and how the inspection was done."
    } else if path.ends_with(".xlsx") {
        "The complete working list, sheet by sheet, for the engineers doing the fixes."
    } else if path == INSPECTION_JSON {
        "Every row that was not ruled out, wrapped with the facts of the inspection and the summary counts, for tools."
    } else if path == README_TXT {
        "A plain-text guide to what each file is."
    } else if path == DECISIONS_JSON {
        "Every decision record the report was reviewed with, for tools."
    } else if path == TICKETS_CSV {
        xlsx_export::vocabulary::TICKETS_FILE_PURPOSE
    } else if path == ALL_FINDINGS_CSV {
        concat!(
            "Every row that was not ruled out, the same rows as ",
            camerata_api_types::pkg_inspection_json!(),
            ", as one CSV table for tools that do not read Excel."
        )
    } else if path == ALL_FINDINGS_JSON {
        concat!(
            "Every row that was not ruled out, the same rows as ",
            camerata_api_types::pkg_inspection_json!(),
            ", as one flat JSON list for tools."
        )
    } else if path.starts_with(CSV_DIR) {
        "One table of the workbook as a CSV file, for tools that do not read Excel."
    } else if path.starts_with(JSON_DIR) {
        "One table of the workbook as a flat JSON list, for tools."
    } else {
        "A file of the inspection package."
    };
    // A data-contract schema id for the machine files; versioned per dataset, bumped on a
    // breaking column/key change.
    let schema = if path.starts_with(CSV_DIR)
        || path.starts_with(JSON_DIR)
        || path == INSPECTION_JSON
        || path == DECISIONS_JSON
    {
        let dataset = base.trim_end_matches(".csv").trim_end_matches(".json");
        // #690: the inspection file gained the `tasks` list and `counts.tasks` (an addition,
        // 1.1), and the tickets file is one row for each Task with Task id and Fix ids columns
        // where it had Fix id (a breaking column change, 2.0). 1.2 added the `check` of a row and
        // `counts.problems.depend_on_a_check`, both only while something depends on a check.
        let version = if path == INSPECTION_JSON {
            "1.2"
        } else if path == TICKETS_CSV {
            "2.0"
        } else {
            "1.0"
        };
        Some(format!("{dataset}/{version}"))
    } else {
        None
    };
    (purpose.to_string(), schema)
}

/// Build `manifest.json`: the package index (every file's purpose + sha256 + schema version)
/// plus the `inspection` provenance block. Built LAST, over the FINAL bytes of every other file,
/// and never lists itself (a file cannot hash itself). Pure.
pub fn build_manifest(
    stem: &str,
    pdf_bytes: &[u8],
    xlsx_bytes: &[u8],
    findings_json_bytes: &[u8],
    readme: &str,
    extra_files: &[(String, Vec<u8>)],
    provenance: &ManifestProvenance,
) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let sha = |bytes: &[u8]| -> String {
        let digest = Sha256::digest(bytes);
        digest
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    let entry = |path: String, bytes: &[u8]| {
        let (purpose, schema_version) = manifest_file_facts(&path);
        serde_json::json!({
            "path": path,
            "purpose": purpose,
            "sha256": sha(bytes),
            "schema_version": schema_version,
        })
    };
    let mut files = vec![
        entry(package_paths::pdf_name(stem), pdf_bytes),
        entry(package_paths::workbook_name(stem), xlsx_bytes),
        entry(INSPECTION_JSON.to_string(), findings_json_bytes),
        entry(README_TXT.to_string(), readme.as_bytes()),
    ];
    for (path, bytes) in extra_files {
        files.push(entry(path.clone(), bytes));
    }

    let manifest = serde_json::json!({
        "manifest_schema_version": "1.0",
        "generated_at": provenance.generated_at,
        "inspection": provenance.inspection_json(),
        "files": files,
    });
    let mut bytes = serde_json::to_vec_pretty(&manifest).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

/// Zip the PDF + xlsx + `json/inspection.json` + README.txt into one in-memory archive (Deflate
/// compression) for the product-export response body. The ONLY I/O here is the in-memory
/// `Cursor<Vec<u8>>` — no temp files, matching `report_export`'s own "tiny, no persistence"
/// contract.
///
/// `pub(crate)`: this is the ONE zip-assembly function, and `release_gate::release` is its ONLY
/// production caller (a source-grep test pins that), so no exporter can obtain zip bytes that
/// did not pass the release gate. Integration tests that need an archive to tamper with go
/// through [`assemble_unreleased_zip`].
pub(crate) fn build_product_zip(
    stem: &str,
    pdf_bytes: &[u8],
    xlsx_bytes: &[u8],
    findings_json_bytes: &[u8],
    readme: &str,
    extra_files: &[(String, Vec<u8>)],
    provenance: &ManifestProvenance,
) -> zip::result::ZipResult<Vec<u8>> {
    use std::io::Write;

    let buf = std::io::Cursor::new(Vec::new());
    let mut writer = zip::ZipWriter::new(buf);
    // Real timestamps (the build time), not the zip crate's 1980-01-01 default — see
    // `zip_now`'s doc comment.
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip_now());

    writer.start_file(package_paths::pdf_name(stem), options)?;
    writer.write_all(pdf_bytes)?;

    writer.start_file(package_paths::workbook_name(stem), options)?;
    writer.write_all(xlsx_bytes)?;

    writer.start_file(INSPECTION_JSON, options)?;
    writer.write_all(findings_json_bytes)?;

    writer.start_file(README_TXT, options)?;
    writer.write_all(readme.as_bytes())?;

    // The per-dataset CSV/JSON tables (csv/*, json/*), written under their folders.
    for (path, bytes) in extra_files {
        writer.start_file(path.clone(), options)?;
        writer.write_all(bytes)?;
    }

    // manifest.json LAST: it hashes every other file above, so it is built over their final
    // bytes and never lists itself.
    let manifest = build_manifest(
        stem,
        pdf_bytes,
        xlsx_bytes,
        findings_json_bytes,
        readme,
        extra_files,
        provenance,
    );
    writer.start_file(MANIFEST_JSON, options)?;
    writer.write_all(&manifest)?;

    let cursor = writer.finish()?;
    Ok(cursor.into_inner())
}

/// [`build_product_zip`] for TESTS: an archive that did NOT pass the release gate, so the gate's
/// own corruption tests (manifest hashes, provenance) can build a tampered one. Production code
/// must never call this; a source-grep test fails the build if it does.
#[doc(hidden)]
pub fn assemble_unreleased_zip(
    stem: &str,
    pdf_bytes: &[u8],
    xlsx_bytes: &[u8],
    findings_json_bytes: &[u8],
    readme: &str,
    extra_files: &[(String, Vec<u8>)],
    provenance: &ManifestProvenance,
) -> zip::result::ZipResult<Vec<u8>> {
    build_product_zip(
        stem,
        pdf_bytes,
        xlsx_bytes,
        findings_json_bytes,
        readme,
        extra_files,
        provenance,
    )
}

// ── error type ──────────────────────────────────────────────────────────────

/// A handler error carrying an explicit HTTP status + a JSON body, so handlers can use `?`.
///
/// ROUTES-7: this type used to map EVERY failure to 500, including not-found and bad-request
/// conditions that handler docs promise as 4xx. The `status` field lets a handler classify:
/// use [`AppError::not_found`] for a missing resource (404), [`AppError::bad_request`] for
/// invalid input (400), and the bare `AppError(e)` / `?` conversion for a genuine internal
/// fault (500). The response BODY shape is unchanged (`{ "error": "…" }`) — only the status
/// code is corrected, so UI code that parses `{error}` keeps working.
struct AppError {
    status: StatusCode,
    err: anyhow::Error,
}

/// Construct a 500 `AppError` (the default, for a genuine internal fault). The `AppError(e)`
/// call form is preserved via a same-named free function (types and values live in separate
/// namespaces), so every existing call site keeps compiling; use [`AppError::not_found`] /
/// [`AppError::bad_request`] / [`AppError::with_status`] for a 4xx code.
#[allow(non_snake_case)]
fn AppError(err: anyhow::Error) -> AppError {
    AppError {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        err,
    }
}

impl AppError {
    /// An `AppError` that renders with a specific HTTP status (e.g. 409 Conflict).
    fn with_status(status: StatusCode, err: anyhow::Error) -> Self {
        AppError { status, err }
    }

    /// ROUTES-7: a 404 for a missing resource (the message becomes the `{error}` body).
    fn not_found(err: anyhow::Error) -> Self {
        AppError {
            status: StatusCode::NOT_FOUND,
            err,
        }
    }

    /// ROUTES-7: a 400 for invalid input / a request the server understood but can't act on
    /// as posed (the message becomes the `{error}` body).
    fn bad_request(err: anyhow::Error) -> Self {
        AppError {
            status: StatusCode::BAD_REQUEST,
            err,
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        // A delivery primitive refused a client repository (#785): answer the one refusal shape.
        if let Some(refusal) = crate::client_delivery::refusal_in(&self.err) {
            return refusal.into_response();
        }
        let body = Json(serde_json::json!({ "error": self.err.to_string() }));
        (self.status, body).into_response()
    }
}

impl From<anyhow::Error> for AppError {
    fn from(e: anyhow::Error) -> Self {
        AppError(e)
    }
}

/// Whether a run reuses the project's prior manifest (an incremental run). The Agent finder
/// inspects every file and the command line refuses an incremental Agent run, so an Agent run
/// that asks for one runs in full: the request is never the only thing that decides it.
pub(crate) fn uses_prior_manifest(
    incremental: bool,
    finder: camerata_api_types::project::ProjectFinder,
) -> bool {
    incremental && finder != camerata_api_types::project::ProjectFinder::Agent
}

// ── tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod uses_prior_manifest_tests {
    use super::uses_prior_manifest;
    use camerata_api_types::project::ProjectFinder::{Agent, Engine};

    #[test]
    fn an_agent_run_that_asks_for_an_incremental_one_runs_in_full() {
        assert!(!uses_prior_manifest(true, Agent));
        assert!(!uses_prior_manifest(false, Agent));
        assert!(uses_prior_manifest(true, Engine));
        assert!(!uses_prior_manifest(false, Engine));
    }
}

#[cfg(test)]
mod enforcement_capture_tests {
    use super::captures_enforcement_catches;

    #[test]
    fn only_a_fresh_full_scan_records_enforcement_catches() {
        assert!(captures_enforcement_catches(false, false));
        assert!(
            !captures_enforcement_catches(true, false),
            "a resume would record twice"
        );
        assert!(
            !captures_enforcement_catches(false, true),
            "a delta retest would record twice"
        );
    }
}

#[cfg(test)]
mod lib_multirepo_tests;

#[cfg(test)]
mod data_folder_first_launch_tests;

#[cfg(test)]
mod preview_evidence_tests;

#[cfg(test)]
mod cockpit_resume_tests;
#[cfg(test)]
mod draft_rules_tests;
#[cfg(test)]
mod new_rule_path_tests;
#[cfg(test)]
mod version_one_path_tests;

#[cfg(test)]
mod cockpit_stop_resume_tests;

#[cfg(test)]
mod live_scan_view_tests;

#[cfg(test)]
mod det_panel_truth_tests;

#[cfg(test)]
mod app_preflight_plan_tests;

#[cfg(test)]
mod app_job_stack_tests;

#[cfg(test)]
mod det_only_no_key_tests;

#[cfg(test)]
mod restart_spend_tests;

#[cfg(test)]
mod one_inspection_tests;

#[cfg(test)]
mod stopped_inspection_tests;

#[cfg(test)]
mod resume_batch_gate_tests;

#[cfg(test)]
mod restart_limit_tests;

#[cfg(test)]
mod greenfield_lock_tests;

#[cfg(test)]
mod model_input_chat_tests;

#[cfg(test)]
mod ai_only_tool_set_tests;
#[cfg(test)]
mod audit_endpoint_seam_tests;
#[cfg(test)]
mod git_read_notes_tests;
#[cfg(test)]
mod intel_refusal_tests;
#[cfg(test)]
mod site_key_paths_tests;
#[cfg(test)]
mod tool_reinstall_route_tests;

#[cfg(test)]
mod draft_tests;

#[cfg(test)]
mod request_origin_tests;

#[cfg(test)]
mod body_limit_tests;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod severity_reach_tests;
