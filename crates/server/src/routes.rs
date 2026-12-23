//! Axum handlers and their request types, grouped by area. `lib.rs` keeps the router and the
//! shared state; each module here re-exports its items so every `crate::name` path is unchanged.

mod chat_models;
mod decompose_routines;
mod design_routes;
mod diagnostic_bundle_route;
mod drift_updates;
mod investigation_pr;
mod onboarding;
mod project_context;
mod project_limits;
mod projects;
mod review_routes;
mod rewrite_advisory_route;
mod runs;
mod scan;
mod scan_jobs;
mod scan_plan;
mod settings_git;
mod tool_reinstall_route;
mod uow_routes;
mod uow_state;

pub use chat_models::*;
pub(crate) use decompose_routines::*;
pub(crate) use design_routes::*;
pub(crate) use diagnostic_bundle_route::diagnostic_bundle_routes;
pub(crate) use drift_updates::*;
pub(crate) use investigation_pr::*;
pub(crate) use onboarding::*;
pub use project_context::*;
pub(crate) use project_limits::*;
pub use projects::*;
pub(crate) use review_routes::{
    load_review_corpus_strict, load_review_corpus_strict_for_remediation,
    review_corpus_with_problem, review_routes, CorpusProblem,
};
pub(crate) use rewrite_advisory_route::rewrite_advisory_routes;
pub use runs::*;
pub use scan::*;
pub use scan_jobs::*;
pub use scan_plan::*;
pub(crate) use settings_git::*;
pub(crate) use tool_reinstall_route::tool_reinstall_routes;
pub(crate) use uow_routes::*;
pub use uow_state::*;
