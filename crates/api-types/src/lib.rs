//! `camerata-api-types` — the pure-serde wire-contract leaf crate (Phase A of the DTO
//! extraction, see the backend headless-core notes).
//!
//! This crate holds the DTO/domain-serde shapes shared across the backend layers, with
//! NO dependency on any other camerata-* crate (only `serde`, `serde_json`, `chrono`,
//! and `thiserror`) — it is the bottom of the dependency graph, so any crate can depend
//! on it without pulling in transport/framework code.
//!
//! Modules mirror their source of origin:
//! - [`audit`] — NEW here (not relocated): the five-kind finding taxonomy
//!   (`FindingKind`, Pass-1 W3 / requirement A5.6) shared by the scan pipeline
//!   (`camerata_server::onboard::Finding`) and every export artifact, defined at the
//!   wire-contract leaf so the kind is on the wire by construction.
//! - [`uow`] — relocated from `camerata_app_core::uow`.
//! - [`project`] — relocated from `camerata_app_core::project` (the fully self-contained
//!   sub-shapes only; `Project` itself stays in `camerata_app_core`).
//! - [`lifecycle`] — relocated from `camerata_app_core::lifecycle` (the `UowStage` enum +
//!   its pure inherent impl only; the `camerata_worktracker`-dependent transitions stay
//!   in `camerata_app_core::lifecycle`).
//! - [`llm`] — relocated from `camerata_server::llm` (`LlmResponse` only).
//! - [`credentials`] — relocated from `camerata_server::credentials` (the wire shapes +
//!   known-name constants + error enum only).
//! - [`model_registry`] — relocated from `camerata_server::model_registry` (the wire
//!   shapes only).
//! - [`not_checked`]: the text of a Not checked row whose rule did not run but has findings
//!   from other checks (#911), shared by the server, the app, the PDF and the workbook.
//! - [`workitems`] — relocated from `camerata_ui::cockpit::uow` (the UI-side `WorkItem`
//!   wire mirror only; Phase C of the UI-core extraction so `camerata-ui-core` can hold
//!   pulled items without a UI dep). Also carries the `POST /api/workitems/assign`
//!   request/response mirror (Phase D).
//! - [`stories`] — Phase D: a pure-serde mirror of `camerata_worktracker::CanonicalStory`
//!   (and its `RepoTarget`/`ExternalRef`/`FeatureStatus`/`Provider` sub-shapes) for
//!   `GET /api/stories`, added for `camerata-client`.
//! - [`run`] — Phase D: a pure-serde mirror of `camerata_app_core::run`'s `Run`/
//!   `RunStatus`/`GateEvent`/`RunKind`/`StallPolicy` plus the server's `RunStatusResponse`
//!   (`GET /api/runs/:id`) and `StartRunReq`/response (`POST /api/stories/:id/run`).
//! - [`governance`] — Phase H3: a pure-serde mirror of
//!   `camerata_persistence::GovernanceEvent`'s wire shape, for `GET /api/runs/:id/events`
//!   and `GET /api/governance/events` (added for `camerata-client`).
//! - [`row_chat`]: the conversations the chat keeps per review row, and what the server answers
//!   about them (`/api/projects/:id/chats`).
//! - [`feedback`] — the Product-Owner feedback loop's ingest contract: `DefectReport`
//!   (and its `DefectSource`/`DefectKind`/`DefectSeverity`/`DefectStatus`/`DefectContext`
//!   sub-shapes), for `POST /api/feedback`, `GET /api/projects/:id/feedback`, and
//!   `GET /api/feedback/recent`. Unlike `governance`, this is NOT a hand-mirrored DTO —
//!   `camerata-persistence` depends on this crate and stores `DefectReport` directly.
//!
//! - [`fingerprint`]: the finding fingerprint (`fnv1a`, `fingerprint`), moved out of
//!   `camerata_server::suppression` so the review UI's decision memory and the suppression
//!   baseline call one implementation.
//!
//! - [`review_timing`]: the INTERNAL-ONLY review-time field names (the timer, the per-row
//!   reviewed record, the stats) as a deny-list the export tests check every client artifact
//!   against. Names only, no shapes: the shapes live in `camerata-ui-core`.
//!
//! - [`efficiency`]: the token-efficiency switches (`EfficiencyConfig`), relocated from
//!   `camerata_server::efficiency` so the run controls and the cockpit estimate read one parser
//!   for `fix_on_haiku` and every other measure.
//!
//! - [`decisions`]: the reviewer's decisions on sites (state, scope, reason, the per-site records a
//!   node decision writes) and the request and response shapes of the decision routes, shared by
//!   the server's decision store and the review UI.
//!
//! - [`site_key`]: the stable name of one finding row across reruns (repo, path, fingerprint and an
//!   ordinal, never the line), shared by the server, the export code and the review UI.
//!
//! - [`system_map`]: the system map of an inspection (its services, parts and connections and what
//!   the code does not show) and the review of the app's main paths over it (#1674). A saved
//!   format shared by the checks, the finder, the report and the review screen.
//!
//! - [`chat_look_up`]: what the chat may look up in the code of a finding, its limits for one
//!   question and the request and response of the route.
//!
//! Every relocated module's origin re-exports everything below so existing call sites
//! (`camerata_app_core::uow::X`, `crate::llm::LlmResponse`, etc.) resolve unchanged.

/// The workbook sheet that lists the source rows a reviewer ruled out. Defined here, at the leaf,
/// so the cockpit's operator text and the exported package name the sheet with one word
/// (`camerata_server::xlsx_export::vocabulary::RULED_OUT` is this constant).
pub const RULED_OUT_SHEET: &str = "Ruled out";

/// The code of the server's refusal of an onboarding draft whose project it does not have open.
pub const DRAFT_OF_ANOTHER_PROJECT: &str = "draft_of_another_project";

/// The header with the id of a data folder: the server's own on every answer, and on a request the
/// one it is for.
pub const DATA_FOLDER_HEADER: &str = "x-camerata-data-folder";

/// What stands in [`DATA_FOLDER_HEADER`] for a server that has no data folder, and for a window whose
/// own server gave no id. It is no folder's id, so it never opens the way to another folder.
pub const NO_DATA_FOLDER: &str = "none";

/// The code of the server's refusal of a request that is for another data folder.
pub const OTHER_DATA_FOLDER: &str = "other_data_folder";

pub mod app_database;
pub mod app_server;
pub mod areas;
pub mod audit;
pub mod certificate_words;
pub mod chat_look_up;
pub mod checks;
pub mod claude_cli;
pub mod cost_checkpoint;
pub mod credentials;
pub mod data_dir;
pub mod decisions;
pub mod edits;
pub mod efficiency;
pub mod env_file;
pub mod export_progress;
pub mod failed_part;
pub mod features;
pub mod feedback;
pub mod fingerprint;
pub mod flag_words;
pub mod governance;
/// #1124: how sure a saved inspection's remaining-cost figure is (known, at least, not known).
pub mod inspection_estimate;
pub mod lifecycle;
pub mod limits;
pub mod llm;
pub mod model_registry;
pub mod not_checked;
pub mod package_paths;
pub mod parked_languages;
pub mod process_alive;
pub mod project;
pub mod project_inspections;
pub mod rescan;
pub mod review;
pub mod review_timing;
pub mod review_view;
pub mod rewrite_advisory;
pub mod row_chat;
pub mod run;
pub mod run_figures;
pub mod scheduler_entry;
pub mod server_lock;
pub mod site_key;
pub mod snippet;
pub mod state_dir;
pub mod stories;
pub mod symbol;
pub mod system_map;
pub mod tool_reinstall;
pub mod triage_words;
pub mod uow;
pub mod workitems;
