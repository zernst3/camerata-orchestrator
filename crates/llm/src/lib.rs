//! `camerata-llm` — the LLM/provider stack (Phase B of the headless-core extraction).
//!
//! Everything a caller needs to run a model completion lives here, extracted from
//! `camerata-server` so the provider stack has no dependency on the Axum adapter:
//!
//! - [`llm`] — the [`llm::LlmPort`] completion seam (formerly named `Completer`), the
//!   [`llm::Llm`] Anthropic transport (CLI + API + the Message Batches path), the
//!   [`llm::OpenRouterCompleter`], the provider-selecting [`llm::build_completer`]
//!   factory, and the [`llm::call_with_fallback`] chain walker.
//! - [`credentials`] — the [`credentials::CredentialStore`] trait + the keychain and
//!   in-memory implementations + the store-then-env [`credentials::resolve_credential`] helper.
//! - [`model_registry`] — the app-wide [`model_registry::ModelRegistry`] (static Claude
//!   catalog + OpenRouter discovery/cache).
//! - [`rate_limit`] — the per-provider [`rate_limit::ProviderRateLimiter`] token bucket.
//! - [`usage_ledger`] — the cumulative [`usage_ledger::UsageLedger`] usage meter.
//!
//! The pure wire DTOs (`LlmResponse`, credential wire shapes + name consts, registry
//! wire shapes, `DEFAULT_MODEL`) live one layer down in `camerata-api-types` (Phase A);
//! the modules here re-export them so both this crate's callers and the server's
//! re-export shims resolve them through one path.
//!
//! Depends ONLY on `camerata-api-types` and the leaf `camerata-secrets` (the model-input
//! chokepoint) among workspace crates — deliberately below
//! `camerata-app-core` and `camerata-server` in the dependency graph so any adapter
//! (Axum today, others later) can pull in the provider stack without a cycle.

// #944: no bare print in this crate; prints go through `print::{outln, out, errln}`, which never
// panic. Test code may print (it never runs inside an inspection). A deliberate exception carries
// a named `allow` with its reason.
#![cfg_attr(not(test), deny(clippy::print_stdout, clippy::print_stderr))]

pub mod claude_version;
pub mod credentials;
pub mod failure;
// Where every Anthropic API call is sent and the test rig's dead address for it (#887).
pub mod api_base;
pub mod key_reader;
pub mod llm;
pub mod model_input;
pub mod model_registry;
// The long wait for the network above the transport's own retries (#582).
pub mod network_wait;
pub mod provider_policy;
pub mod rate_limit;
// The one retry policy and the one retry loop for model calls (#284): the transport's quick
// retries, the long network wait, and the server's agent finder all retry through it.
pub mod retry;
// The wait seam a test injects (`Llm::with_sleeper`, `set_process_sleeper`).
#[cfg(any(test, feature = "test-support"))]
pub use retry::set_process_sleeper;
pub use retry::Sleeper;
// The Messages API's server-sent events: the stream parser and the idle-timeout reader behind
// the API leg of `llm::Llm`.
pub(crate) mod sse;
// Claude Code session bookkeeping for the CLI backend: the id each `claude -p` spawn is tagged
// with and the sink that remembers them, so source deletion can remove exactly those files.
pub mod session_sink;
pub mod usage_ledger;

// Flat crate-root re-exports for the most-referenced types, so cross-crate callers can
// write `camerata_llm::Llm` / `camerata_llm::LlmPort` without the module hop.
pub use credentials::{
    CachedCredentialStore, CredentialStore, KeyringCredentialStore, MemoryCredentialStore,
};
pub use llm::{
    build_completer, call_with_fallback, Llm, LlmPort, LlmRequest, LlmResponse,
    OpenRouterCompleter, ProjectBackend,
};
pub use model_registry::ModelRegistry;
pub use provider_policy::{provider_constraint_for_request, ProviderPolicy, SafeProviders};
pub use rate_limit::ProviderRateLimiter;
pub use usage_ledger::UsageLedger;

/// Prints that never panic (#944): a private copy of the command line's writers.
pub(crate) mod print;
