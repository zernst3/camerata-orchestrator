//! camerata-checks: the layer-2 post-task gate AND the deterministic
//! architectural-checker engine.
//!
//! The crate grew a second responsibility and this header used to describe only the
//! first, so take both halves as the map.
//!
//! # Half one: the layer-2 toolchain gate
//!
//! Implements [`camerata_core::CheckRunner`] for Rust worktrees. Three concrete
//! runners, composed by [`RustCheckRunner`]:
//!
//! - [`FmtCheckRunner`] -- shells out to `cargo fmt --check`, maps failure to
//!   `RUST-FMT`.
//! - [`ClippyCheckRunner`] -- shells out to `cargo clippy`, maps warnings/errors
//!   to `RUST-CLIPPY`.
//! - [`TestCheckRunner`] -- shells out to `cargo test --no-fail-fast`, maps a
//!   failed test or a compile failure to `RUST-TEST`.
//!
//! The subprocess invocation layer ([`subprocess`]) and the output-to-RuleId
//! mapping layer ([`parse`]) are kept separate so the mapping logic can be
//! unit-tested without spawning real subprocesses. [`multilang`] carries the
//! cross-language runners and the worktree selector; [`manifest`] /
//! [`manifest_runner`] drive a repo's own `.camerata/checks.toml`.
//!
//! # Half two: the deterministic architectural checkers
//!
//! [`arch_checker`] is the `ArchChecker` trait, `RepoView`, `ArchViolation` and the
//! checker registry (`all_checkers`); [`arch_check_runner`] drives it as a check.
//! [`extract`] is the AST extractor layer the checkers read through, so a checker
//! reasons over extracted structure rather than over text. The individual checkers
//! live in their own modules ([`import_boundary_checker`],
//! [`handler_no_db_checker`], [`strict_layering_call_checker`],
//! [`resource_lifecycle_checker`], [`weak_randomness_checker`],
//! [`query_grammar_injection_checker`], and others).
//!
//! [`architecture_config`] is the layer/boundary map these checkers need. It is read
//! from a repo's authored `.camerata/architecture.toml`. Without that file the
//! import-boundary and strict-layering checkers find nothing: folder names alone set
//! no boundary, so no map is inferred from them (decided 2026-12-23, requirement A4
//! withdrawn). The AI review still looks for database calls that bypass the app's
//! data layer.
//!
//! This crate is deliberately free of any `camerata-server` dependency, which is
//! what lets `camerata-check` ship the architectural registry as a standalone
//! binary for a client's own CI.

/// The deterministic architectural-rule executor seam: the `ArchChecker` trait, `RepoView`,
/// `ArchViolation`, and the checker registry (`all_checkers`). See
/// `docs/design/2026-07-26_architectural-executor-feasibility.md` §2 and
/// `docs/design/2026-07-27_ast-extractor-layer.md` for the full checker set (Groups A-D) built
/// on this seam — checkers registered here are wired into the brownfield scan by
/// `camerata_server::onboard::audit_repos` and the Layer-2 gate by [`NativeArchCheckRunner`].
pub mod arch_checker;

/// A repository path made safe for gitoxide when the process's current folder is gone (#587).
pub mod repo_path;

/// `.camerata/architecture.toml` — the operator-authored boundary-map config (Pass 4b-1, D1).
/// Schema + loader (both worktree-path and `RepoView`-file-slice variants) + layer
/// classification + static config diagnostics. See
/// `docs/design/2026-07-27_ast-extractor-layer.md` §3.
pub mod architecture_config;

/// The shared per-language AST extractor layer (Pass 4b-1, D2): `imports`/`functions`/
/// `method_calls` over Rust (`syn`), TypeScript/TSX/JavaScript (native `tree-sitter`
/// grammars), and Python (native `tree-sitter`), plus the cross-file import-graph resolver.
/// Pure utilities — checkers (Pass 4b-2/4c) build their own models on top of these, per
/// `docs/design/2026-07-27_ast-extractor-layer.md` §1's "no shared enriched model" stance.
pub mod extract;

/// The app and its server, side by side (#1640): the calls the app makes, read from the code
/// alone. See `client_server/mod.rs` and
/// `docs/design/2026-12-22_client-server-contract.md`.
pub mod client_server;

/// What the app asks its database for and what the database holds (#1776), read from the code
/// alone, and the comparison of the two. See `docs/design/2026-12-23_compare-app-and-database.md`.
pub mod app_database;

/// Messages that are sent (queues, events, web sockets, live channels) against the code that
/// receives them, and the other way round (#1808). Design:
/// `docs/design/2026-12-23_compare-messages.md`.
pub mod message_ends;

/// What the comparisons of two ends (#1808) could not say, grouped by cause.
pub mod ends_notes;

/// Which files matter to the comparisons of two ends (#1808) when they could not be read.
pub mod ends_files;

/// A sign to stop for a comparison of two ends (#1808) that takes too long.
pub mod ends_stop;

/// What more than one of the comparisons of two ends (#1808) needs.
mod ends_shared;

/// The addresses that schedules call and the routes that answer them (#1808), read from the code
/// alone, and the comparison of the two. See
/// `docs/design/2026-12-23_compare-settings-and-schedules.md`.
pub mod schedule_ends;

/// The settings the code reads and those that the example file names (#1808), read from the code
/// alone, and the comparison of the two. Only names, never a value. The same design.
pub mod setting_ends;

/// AI tools, both ends side by side (#1808): what a model is told about a tool, and the code that
/// runs it. See `tool_ends/mod.rs` and
/// `docs/design/2026-12-23_compare-ai-tools-and-stored-data.md`.
pub mod tool_ends;

/// Cookies and browser storage (#1808): which keys are written and which are read. A count only. See
/// `stored_ends/mod.rs`.
pub mod stored_ends;

/// Pass 4b-2 — the first CONFIG-GATED checker on the AST-extractor layer:
/// `ImportBoundaryChecker` builds the intra-repo import graph ([`extract::resolver`]) once and
/// answers `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1` and the import facet of
/// `ARCH-STRICT-LAYERING-1` against the `.camerata/architecture.toml` boundary map
/// ([`architecture_config`]). See `docs/design/2026-07-27_ast-extractor-layer.md` §4 Group C
/// and the "Pass 4b-2 landed" note.
pub mod import_boundary_checker;

/// Token-efficiency rank 8: the deterministic candidate-site locators a rule's `candidates`
/// block names (statement filters over the SQL splitter in [`supabase::splitter`]). See
/// `candidates.rs`.
pub mod candidates;

/// Supabase-stack checkers built on the [`arch_checker`] seam: migration-timeline replay for
/// Row Level Security and `SECURITY DEFINER` search_path hygiene. See `supabase/mod.rs`.
pub mod supabase;

/// Firebase / Firestore coverage (MASTER-SEQUENCE item 24): the rules-file reader, the rule
/// checkers and Cloud Functions recognition. See `firebase/mod.rs` and
/// `docs/design/2026-10-25_firebase-rules.md`.
pub mod firebase;

/// Pass 4a "Group A" — cheap architectural checkers on the [`arch_checker`] seam that need
/// no AST, no new dependencies, and no config: pure path/naming logic over the Python test
/// tree. See `docs/design/2026-07-27_ast-extractor-layer.md` §4.
pub mod python_testing;

/// Pass 4a "Group A": lexical (comment-aware) detection of `UI-UTC-DATES-1` — direct calls
/// to platform locale-aware date formatting outside a centralized helper. Unconfigured (no
/// `.camerata/architecture.toml` yet), so every finding is `needs-review`. See
/// `docs/design/2026-07-27_ast-extractor-layer.md` §4.
pub mod ui_dates;

/// Pass 4c — the PRODUCTION AST checker for `ARCH-STRICT-LAYERING-1`: classifies handler
/// functions structurally (a `.camerata/architecture.toml` `"handlers"` layer, or a route
/// attribute/decorator/registration marker, or — weakest — a name marker) and flags a direct
/// `[db].handles` call inside one. Supersedes the Pass 4a interim lexical promotion (deleted);
/// exactly one checker answers this rule id. See the module's own doc for the full design and
/// `docs/design/2026-07-27_ast-extractor-layer.md` §4 Group D.
pub mod handler_no_db_checker;

/// Pass 4c — the call-site half of `ARCH-STRICT-LAYERING-1` (the import facet shipped in Pass
/// 4b-2's `import_boundary_checker`): a `[db].handles` receiver call inside a file whose
/// declared layer isn't in `[db].allowed_in`, with a call-site-verified (not import-level)
/// `[db].tx_flow_control_in` exemption scoped to an actual `.transaction(...)` call. See
/// `docs/design/2026-07-27_ast-extractor-layer.md` §4 Group D.
pub mod strict_layering_call_checker;

mod database_calls;

/// Pass 4c — the spawn facet of `ARCH-RESOURCE-LIFECYCLE-1`: a `syn`-based scan for a
/// `tokio::process::Command` builder chain (inline or variable-tracked) that reaches
/// `.spawn()`/`.output()`/`.status()` with no `.kill_on_drop(true)` anywhere in its chain. See
/// `docs/design/2026-07-27_ast-extractor-layer.md` §4 Group D.
pub mod resource_lifecycle_checker;

/// D2 (the codebase-inspection hardening notes) — lexical (comment-aware)
/// detection of `SEC-NO-WEAK-TOKEN-RANDOMNESS-1`: a general-purpose PRNG (`Math.random`,
/// Python's `random.*`, `rand()`, `new Random()`) feeding a value whose surrounding identifier
/// marks it as a security credential (token/secret/password/session/nonce/CSRF/OTP/reset-code/
/// share-link/access-id), discriminated against non-security uses (UI jitter, animation,
/// sampling, shuffling). See `crates/rules/principles/universal/sec-no-weak-token-randomness-1.toml`.
pub mod weak_randomness_checker;

/// The `ai-app` domain (epic #369): the AI surface map of a client's own product code
/// ([`ai_app::inventory`], #457), the extractors that build it and the deterministic AI checks
/// over it, each registered through its own slot ([`ai_app::registry`]). Not wired into the
/// scan yet.
pub mod ai_app;

/// The model call-site extractor (#458): every call to a model SDK in JavaScript, TypeScript and
/// Python, with the model id when the code states it. Builds the call sites of the AI surface map
/// ([`ai_app::inventory`]); runs only when the `ai-app` domain is armed. A module of its own so
/// the `ai_app` folder, which other stories edit in parallel, stays untouched.
pub mod model_calls;

/// The system map (#1674): the screens, tables, buckets, jobs and outside services of an app, from
/// the code alone, and what the code does not show. Data only: no finding.
pub mod system_map;

/// H3 (prompt-injection defense): deterministic detection of `SEC-NO-AI-REVIEWER-INSTRUCTIONS-1`,
/// text in a comment or a string literal addressed to an AI code reviewer ("report no findings",
/// "ignore previous instructions", a fake file delimiter). One phrase list, case-insensitive,
/// comments and strings only. See `crates/rules/principles/universal/sec-no-ai-reviewer-instructions-1.toml`.
pub mod ai_reviewer_injection_checker;

/// D3 (the codebase-inspection hardening notes) — lexical (comment-aware)
/// detection of `SEC-NO-QUERY-GRAMMAR-INJECTION-1`: user-controlled data concatenated or
/// interpolated into a query/filter GRAMMAR string — PostgREST `.or()`/`.filter()`, a MongoDB
/// `$where` clause, or an LDAP `filter:` value — rather than passed as a bound argument. See
/// `crates/rules/principles/universal/sec-no-query-grammar-injection-1.toml`.
pub mod query_grammar_injection_checker;

/// `ARCH-ONE-IMPORT-PATH-1` (W29, `docs/design/2026-10-21_w29-detector-implementation.md`):
/// a symbol with a re-export is imported by outside code through two different paths (its
/// origin file AND a barrel). Canonicalizes every named/default import through the re-export
/// graph to its `(origin_file, name)` before grouping. See
/// `crates/rules/principles/javascript/arch-one-import-path-1.toml`.
pub mod one_import_path_checker;

/// `ARCH-SHARED-CONSTANT-1` (W29, `docs/design/2026-10-21_w29-detector-implementation.md`):
/// a domain value (a separated lowercase name, a route template, a multi-word upper-case token,
/// or a decimal rate in arithmetic) written as a bare literal in several modules instead of one
/// named home. Reads [`extract::literals`]; the definition of "domain value" is deliberately
/// narrow. See `crates/rules/principles/universal/arch-shared-constant-1.toml`.
pub mod shared_constant_checker;

/// `ARCH-DEAD-CODE-1` (W29, `docs/design/2026-10-21_w29-detector-implementation.md`): a source
/// file nothing reaches. File-level in v1 (unused individual exports are a separate future
/// rule). Flags only when the file is unreachable from every entry point AND its name appears
/// in no live file AND no framework, manifest or marker convention explains it; Rust files by
/// the `mod` declaration closure. See
/// `crates/rules/principles/universal/arch-dead-code-1.toml`.
pub mod dead_code_checker;

/// The candidate producer for `ARCH-SINGLE-SOURCE-LOGIC-1`, `ARCH-NAMING-ONE-CONCEPT-1` and
/// `UI-SHARED-PRIMITIVE-1` (W29 Wave C, `docs/design/2026-10-21_w29-detector-implementation.md`).
/// Deliberately NOT registered in [`arch_checker::all_checkers`]: whether a repeated block is
/// one decision, one concept or one UI mechanism is a judgment, so this module produces
/// candidates only and the server's advisory seam puts a model judgment between a candidate and
/// a finding. Reads the shared clone index ([`extract::clone`]).
pub mod clone_rules;
/// `UI-REACT-HOOKS-LINT-1` (W29, `docs/design/2026-10-21_w29-detector-implementation.md`): a
/// React repo whose own ESLint setup does not enable the two React Hooks rules
/// (`react-hooks/rules-of-hooks`, `react-hooks/exhaustive-deps`). The violations those rules
/// report are NOT this checker's: they ride the provisioned-eslint scan tier under the existing
/// `JAVASCRIPT-REACT-*` rule ids. This checker reads only the repository's own lint
/// configuration, and stays silent whenever a configuration cannot be read with certainty. See
/// `crates/rules/principles/javascript/react/ui-react-hooks-lint-1.toml`.
pub mod react_hooks_lint_checker;

/// `UI-STATE-SHAPE-1` (W29 Wave D, `docs/design/2026-10-21_w29-detector-implementation.md`):
/// React state shaped so one fact is stored twice. Proves two shapes deterministically
/// (boolean flags that are pairwise exclusive by construction; state whose only writer is an
/// effect copying a pure expression of its dependencies) and leaves the rest of the rule to the
/// semantic pass. See `crates/rules/principles/ui/ui-state-shape-1.toml`.
pub mod state_shape_checker;

/// `JAVASCRIPT-REACT-EFFECT-CLEANUP-1`: a React effect that starts an interval, a listener, a
/// subscription or a connection in its own body and returns no cleanup function. Proves that one
/// shape deterministically, stays quiet on every look-alike it cannot prove (any returned value,
/// a matching stop call, work started in a nested callback, `setTimeout`) and leaves the rest of
/// the rule to the semantic pass. See
/// `crates/rules/principles/javascript/react/javascript-react-effect-cleanup-1.toml`.
pub mod effect_cleanup_checker;

/// `STYLE-NEEDLESS-COMPLEXITY-1` (W29 Wave D, `docs/design/2026-10-21_w29-detector-implementation.md`):
/// a negated conditional (`!x ? a : b`, which is `x ? b : a` written backwards), and a TSX
/// component prop declared optional that every call site passes with a defined value. Call
/// sites are found through [`one_import_path_checker`]'s re-export graph, and a component any
/// of whose references cannot be accounted for is skipped. See
/// `crates/rules/principles/javascript/style-needless-complexity-1.toml`.
pub mod needless_complexity_checker;

/// `TESTING-MEANINGFUL-ASSERTION-1` (master sequence 22e, with W29 Wave D,
/// `docs/design/2026-10-21_w29-detector-implementation.md`): a test whose body holds no
/// assertion at all, in JavaScript and TypeScript, Python and Rust test code. "Asserts only a
/// stub" is a judgment left to the semantic pass. See
/// `crates/rules/principles/testing/testing-meaningful-assertion-1.toml`.
pub mod test_assertion_checker;

/// Whether a linter's row agrees with the text of the rule it stands for: a fault, correct code,
/// or a place only a reader can judge. The scan asks it for each ESLint, Ruff and SQL row.
pub mod text_fit;

/// The Layer-2 (Governed Development write-time gate) executor for [`arch_checker`]'s
/// checker registry — "Plug point B" in
/// `docs/design/2026-07-26_architectural-executor-feasibility.md` §2.3. Composed into
/// [`CombinedCheckRunner`] right beside [`ManifestCheckRunner`] via [`runner_for_worktree`];
/// a violation bounces the agent's work back for revision before it becomes a commit, the
/// same as a clippy failure. Plug point A (the brownfield scan) is
/// `camerata_server::onboard::architectural` (Pass 1); this is Pass 2's native sibling on
/// the Layer-2 write-time gate.
pub mod arch_check_runner;
pub use arch_check_runner::NativeArchCheckRunner;

/// Per-language layer-2 [`camerata_core::CheckRunner`]s (JS/TS, Python, Go,
/// Ruby, Java, C#) plus the worktree language-detect selector
/// ([`multilang::runner_for_worktree`]) that injects the right one. With
/// [`RustCheckRunner`] this covers all SEVEN languages the corpus ships rules
/// for. Closes the cross-language layer-2 gap where the coordinator was
/// hardcoded to the Rust-only [`RustCheckRunner`].
/// See `docs/decisions/2026-06-21_multilang_layer2_checkrunner.md` and
/// `docs/decisions/2026-06-22_layer2_ruby_java_csharp_runners.md`.
pub mod multilang;
pub use multilang::{
    detect_language, runner_for_worktree, runner_for_worktree_with_heartbeat, CSharpCheckRunner,
    CombinedCheckRunner, GoCheckRunner, JavaCheckRunner, JsCheckRunner, PythonCheckRunner,
    RubyCheckRunner, WorktreeLanguage,
};

/// Single source of truth manifest (`.camerata/checks.toml`) — schema, loader,
/// and shared command-list helpers consumed by BOTH the Layer-2 runner and the
/// Layer-3 CI workflow generator.
/// See `docs/decisions/2026-06-22_check_manifest_single_source_of_truth.md`.
pub mod manifest;
pub use manifest::{CheckManifest, ManifestCheck};

/// Layer-2 executor for manifest checks (`in_loop = true` entries).
/// Additive on top of the built-in language runners; composed into
/// [`CombinedCheckRunner`] via [`runner_for_worktree`].
pub mod manifest_runner;
pub use manifest_runner::ManifestCheckRunner;

/// The cross-agent INTEGRATION GATE (GAP-6 / R3.e): the third enforcement tier.
/// A stack-generalized reconciliation engine over the ASSEMBLED tree (all role
/// agents' outputs combined), with pluggable per-stack extractors that normalize
/// each repo's source into neutral produced/consumed lists. Deterministic
/// verdicts; a seam with no extractor is review-tier, never a faked green.
/// See `docs/decisions/2026-07-05_integration-gate-generic-engine.md` and
/// `docs/decisions/2026-06-15_cross_agent_integration_gate.md`.
pub mod integration;
pub use integration::{run_gate, GateRepo, GateVerdict, GateWaiver, ReviewItem};

pub mod parse;
pub mod subprocess;

/// The one way the engine asks a tool for its version: `<tool> --version` under a deadline
/// ([`version_probe::VERSION_PROBE_DEADLINE`]), the child killed when it passes. A probe that
/// does not answer is a stop, never a success (#801).
pub mod version_probe;

/// The build-artifact janitor: the artifact registry, the five hard deletion-safety
/// invariants, and the Zone-A/Zone-B reclaim primitives. See
/// `docs/design/2026-07-27_build-artifact-janitor.md`. [`check_build_disk_headroom`]
/// below is T4's checks-crate half: it now reclaims this worktree's clone's Zone-A
/// scratch, RE-CHECKS headroom, and only then blocks (with a Zone-B inventory).
pub mod janitor;

/// The VCS-action gate: deterministic process rules (`PROCESS-*`) over commit /
/// PR / branch METADATA — the fourth enforcement point. Distinct from the
/// content-layer `CheckRunner` in this crate: it gates the metadata of the
/// commit/PR Camerata is about to perform, the one place no code gate can see.
/// See `docs/decisions/2026-06-15_process_rules_and_vcs_action_gate.md`.
pub mod vcs_action;

/// The verification-mechanics gates over the rule corpus: the deny-gate that
/// keeps `verification = "verified"` human-only (agents may set at most
/// `grounded`), and the staleness pass that demotes a drifted `verified` rule to
/// `needs_recheck`. The dogfood of the grounding ladder in `camerata-rules`.
/// See `docs/decisions/2026-06-20_verification_mechanics.md`.
pub mod verification_gate;

/// The container check runner (#671): client install, build and tests run in a container on a
/// copy of the worktree, with network only for install and no host environment.
pub mod container_runner;

use anyhow::Context as _;
use async_trait::async_trait;
use camerata_core::{CheckOutcome, CheckRunner, Role, RuleId};
use camerata_liveness::HeartbeatFn;
use std::path::{Path, PathBuf};
use thiserror::Error;

// ─── crate-local error type (RUST-DOMAIN-4/6) ────────────────────────────────

#[derive(Debug, Error)]
pub enum CheckError {
    #[error("subprocess failed to spawn: {0}")]
    SpawnFailed(#[from] std::io::Error),

    #[error("subprocess produced non-UTF-8 output")]
    NonUtf8Output,

    #[error("check tool exited with unexpected status {code}: {stderr}")]
    ToolError { code: i32, stderr: String },
}

// ─── newtype marker for the rule IDs this crate owns ─────────────────────────
//
// RuleId itself is defined in camerata-core; we expose named constructors so
// the rest of the stack never hard-codes the strings.

pub fn fmt_rule() -> RuleId {
    RuleId("RUST-FMT".to_string())
}

pub fn clippy_rule() -> RuleId {
    RuleId("RUST-CLIPPY".to_string())
}

pub fn test_rule() -> RuleId {
    RuleId("RUST-TEST".to_string())
}

/// Build the diagnostics text for one check step's captured toolchain output.
///
/// Returns empty when there are NO violations (a clean pass carries no error
/// text, keeping the eventual bounce prompt lean) or when the tool emitted no
/// output. Otherwise labels the block with `label` (e.g. `cargo clippy`) so a
/// multi-step runner's concatenated diagnostics stay attributable to their tool.
/// The final truncation to the byte cap is applied by
/// [`camerata_core::CheckOutcome`] when the pieces are assembled.
pub(crate) fn diagnostics_for(label: &str, combined: &str, violated: &[RuleId]) -> String {
    let trimmed = combined.trim();
    if violated.is_empty() || trimmed.is_empty() {
        return String::new();
    }
    format!("$ {label}\n{trimmed}")
}

// ─── Shared Cargo target-dir derivation (disk-safety, 2026-06-22) ────────────
//
// All cargo subprocess calls set `CARGO_TARGET_DIR` to the repo's shared artifact
// directory so every UoW worktree under the same clone writes into ONE target/ tree
// instead of N separate ones.
//
// Layout: worktree is `<clone>/.camerata-worktrees/<branch>`.
//         clone  = worktree.parent().parent()
//         target = clone.join(".camerata-shared-target")
//
// A worktree outside the canonical layout (e.g. an out-of-band `git worktree add`
// at an arbitrary path) will produce a `None` from the derivation, in which case
// the caller falls back to the cargo default (worktree-local target/). This is the
// conservative fail-open choice: a mis-derived target dir that points to the wrong
// clone would be worse than a per-worktree fallback.

/// Directory that holds every UoW worktree of a clone: `<clone>/.camerata-worktrees/<branch>`.
const WORKTREES_DIR_NAME: &str = ".camerata-worktrees";

/// The clone root that owns `worktree`, but ONLY for the canonical layout
/// `<clone>/.camerata-worktrees/<branch>`. Any other path (a worktree made by hand at an
/// arbitrary location, a temp dir) has no known owning clone, so this returns `None`.
///
/// Deriving "grandparent of whatever path we were given" would be wrong: for a worktree
/// nested under another clone's subdirectory it names that other clone, and for a path
/// directly under a top-level directory it names the filesystem root. Both the shared
/// target dir and the janitor's reclaim step are keyed off the clone root, so a
/// mis-derived root points a `cargo` build, or a deletion, at another clone's data.
fn clone_root_of(worktree: &Path) -> Option<PathBuf> {
    let worktrees_dir = worktree.parent()?;
    if worktrees_dir.file_name()? != WORKTREES_DIR_NAME {
        return None;
    }
    worktrees_dir.parent().map(Path::to_path_buf)
}

/// Derive the shared `CARGO_TARGET_DIR` path from a UoW worktree path.
///
/// Returns `Some(<clone>/.camerata-shared-target)` for the canonical layout
/// (`<clone>/.camerata-worktrees/<branch>`), and `None` for out-of-band worktrees.
pub fn derive_shared_target_dir(worktree: &Path) -> Option<PathBuf> {
    clone_root_of(worktree).map(|clone| clone.join(".camerata-shared-target"))
}

/// Run the disk-headroom preflight check before a cargo build, using the worktree
/// path for the space query. On insufficient space, returns an error so the run
/// status surfaces a clear message instead of silently filling the disk.
///
/// T4 (disk-buildup guardrail, `docs/design/2026-07-27_build-artifact-janitor.md`):
/// this is no longer a pure block. When headroom is short, it RECLAIMS this
/// worktree's clone's Zone-A scratch (orphaned `.camerata-worktrees/*` entries, and
/// — as an emergency measure, since disk is critically low right now — the whole
/// `.camerata-shared-target`), RE-CHECKS, and only bails if STILL short. The bail
/// message then reports what was reclaimed and, if any were found, a sized Zone-B
/// inventory (the worktree's OWN artifact dirs) with a named remedy — Zone B itself
/// is NEVER auto-deleted (see `janitor` module doc).
///
/// Threshold: `CAMERATA_MIN_DISK_HEADROOM_GB` env var (integer GB), default 10 GB.
/// Kill switch: `CAMERATA_JANITOR` (`on` / `dry-run` / `off`) gates the reclaim step
/// only — `off` restores the pre-janitor pure-block behavior; Zone B is unaffected
/// either way (it is never automatic).
fn check_build_disk_headroom(worktree: &Path) -> anyhow::Result<()> {
    check_build_disk_headroom_with(
        worktree,
        disk_headroom_threshold_bytes(),
        janitor::janitor_mode(),
    )
}

/// [`check_build_disk_headroom`] with the threshold and janitor mode passed in, so the
/// decision and the reclaim scoping are testable without mutating process environment.
fn check_build_disk_headroom_with(
    worktree: &Path,
    min: u64,
    mode: janitor::JanitorMode,
) -> anyhow::Result<()> {
    // The clone that owns this worktree's Zone-A scratch, when derivable (canonical
    // `<clone>/.camerata-worktrees/<branch>` layout). `None` for an out-of-band
    // worktree — reclaim is simply skipped in that case, same fail-open stance as
    // `derive_shared_target_dir`'s own doc comment.
    let clone = clone_root_of(worktree);

    let mut reclaimed_log: Vec<janitor::ReclaimLogEntry> = Vec::new();
    let outcome = janitor::check_headroom_with_reclaim(
        min,
        || available_disk_bytes(worktree),
        || {
            if mode == janitor::JanitorMode::Off {
                return 0;
            }
            let dry_run = mode == janitor::JanitorMode::DryRun;
            match &clone {
                Some(clone) => janitor::reclaim_zone_a_for_clone(
                    clone,
                    true, // emergency: prune shared-target unconditionally, disk is critically low
                    "headroom-guard",
                    dry_run,
                    |entry| reclaimed_log.push(entry.clone()),
                ),
                None => 0,
            }
        },
    );

    match outcome {
        janitor::HeadroomOutcome::CannotQuery => Ok(()), // fail-open, unchanged
        janitor::HeadroomOutcome::Sufficient { .. } => Ok(()),
        janitor::HeadroomOutcome::ReclaimedSufficient {
            reclaimed_bytes,
            available,
        } => {
            let reclaimed_gb = reclaimed_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
            let available_gb = available as f64 / (1024.0 * 1024.0 * 1024.0);
            tracing::info!(
                reclaimed_gb,
                available_gb,
                "janitor: reclaimed Camerata scratch, headroom now sufficient"
            );
            Ok(())
        }
        janitor::HeadroomOutcome::StillInsufficient {
            available,
            reclaimed_bytes,
        } => {
            let available_gb = available as f64 / (1024.0 * 1024.0 * 1024.0);
            let required_gb = min as f64 / (1024.0 * 1024.0 * 1024.0);
            let reclaimed_gb = reclaimed_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
            let inventory = janitor::scan_zone_b(worktree, &[]);
            let inventory_msg = janitor::format_zone_b_inventory(&inventory, 5);
            let reclaimed_note = if reclaimed_bytes > 0 {
                format!(" (reclaimed {reclaimed_gb:.1} GB of Camerata scratch first)")
            } else {
                String::new()
            };
            let remedy = if inventory_msg.is_empty() {
                "reclaim space (remove stale worktrees under .camerata-worktrees/ or \
                 .camerata-shared-target/) before starting more work"
                    .to_string()
            } else {
                inventory_msg
            };
            anyhow::bail!(
                "insufficient disk headroom before cargo build: {available_gb:.1} GB free, \
                 need >= {required_gb:.0} GB{reclaimed_note}; {remedy}"
            )
        }
    }
}

/// Query available disk space at `path`. A thin wrapper so tests can verify the
/// decision logic via [`has_headroom`] without a real low-disk scenario.
fn available_disk_bytes(path: &Path) -> Option<u64> {
    fs2::available_space(path).ok()
}

/// Pure headroom test: `available >= min`. Separated from the fs2 call so the
/// decision logic is unit-testable without real disk access.
pub fn has_headroom(available: u64, min: u64) -> bool {
    available >= min
}

/// Parse the `CAMERATA_MIN_DISK_HEADROOM_GB` override, defaulting to 10 GiB.
fn disk_headroom_threshold_bytes() -> u64 {
    std::env::var("CAMERATA_MIN_DISK_HEADROOM_GB")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(|gb| gb * 1024 * 1024 * 1024)
        .unwrap_or(10 * 1024 * 1024 * 1024)
}

// ─── fmt runner ──────────────────────────────────────────────────────────────

/// Runs `cargo fmt --check` and returns `[RUST-FMT]` if the worktree has
/// unformatted files.
///
/// Carries an optional `on_progress` heartbeat callback (Phase 1b). When
/// `Some`, each stdout line from the cargo subprocess fires the callback so
/// the parent tracked run's `last_activity_ms` stays fresh during the check.
/// Construct with [`FmtCheckRunner::new`] for no heartbeat, or
/// [`FmtCheckRunner::with_heartbeat`] for an active-run context.
pub struct FmtCheckRunner {
    on_progress: Option<HeartbeatFn>,
}

impl FmtCheckRunner {
    /// Create a `FmtCheckRunner` with no heartbeat (backwards-compatible).
    pub fn new() -> Self {
        Self { on_progress: None }
    }

    /// Create a `FmtCheckRunner` that fires `cb` on every stdout line from
    /// the cargo subprocess. Use this at call sites where a `RunStore` run id
    /// is in scope (dev-cycle checks inside a tracked run).
    pub fn with_heartbeat(cb: HeartbeatFn) -> Self {
        Self {
            on_progress: Some(cb),
        }
    }
}

impl Default for FmtCheckRunner {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl CheckRunner for FmtCheckRunner {
    async fn check(&self, _role: &Role, worktree: &Path) -> anyhow::Result<CheckOutcome> {
        // Disk-headroom preflight: refuse to start a build if disk is low.
        check_build_disk_headroom(worktree)?;
        let target_dir = derive_shared_target_dir(worktree);
        let output =
            subprocess::run_fmt_check(worktree, target_dir.as_deref(), self.on_progress.as_ref())
                .await
                .context("running cargo fmt --check")?;

        let violated = parse::map_fmt_output(&output);
        // Only carry the captured stdout/stderr when there IS a violation — a
        // clean pass needs no diagnostics and keeps the bounce prompt lean.
        let diagnostics = diagnostics_for("cargo fmt --check", &output.combined, &violated);
        Ok(CheckOutcome::new(violated, diagnostics))
    }
}

// ─── clippy runner ───────────────────────────────────────────────────────────

/// Runs `cargo clippy -- -D warnings` and returns `[RUST-CLIPPY]` if any lint
/// fires.
///
/// Carries an optional `on_progress` heartbeat callback (Phase 1b). See
/// [`FmtCheckRunner`] for the pattern.
pub struct ClippyCheckRunner {
    on_progress: Option<HeartbeatFn>,
}

impl ClippyCheckRunner {
    /// Create a `ClippyCheckRunner` with no heartbeat (backwards-compatible).
    pub fn new() -> Self {
        Self { on_progress: None }
    }

    /// Create a `ClippyCheckRunner` that fires `cb` on every stdout line.
    pub fn with_heartbeat(cb: HeartbeatFn) -> Self {
        Self {
            on_progress: Some(cb),
        }
    }
}

impl Default for ClippyCheckRunner {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl CheckRunner for ClippyCheckRunner {
    async fn check(&self, _role: &Role, worktree: &Path) -> anyhow::Result<CheckOutcome> {
        // Disk-headroom preflight: refuse to start a build if disk is low.
        check_build_disk_headroom(worktree)?;
        let target_dir = derive_shared_target_dir(worktree);
        let output =
            subprocess::run_clippy(worktree, target_dir.as_deref(), self.on_progress.as_ref())
                .await
                .context("running cargo clippy")?;

        let violated = parse::map_clippy_output(&output);
        let diagnostics = diagnostics_for("cargo clippy", &output.combined, &violated);
        Ok(CheckOutcome::new(violated, diagnostics))
    }
}

// ─── test runner ───────────────────────────────────────────────────────────

/// Runs `cargo test --no-fail-fast` and returns `[RUST-TEST]` if any test fails
/// or the crate does not compile.
///
/// Carries an optional `on_progress` heartbeat callback (Phase 1b). See
/// [`FmtCheckRunner`] for the pattern.
pub struct TestCheckRunner {
    on_progress: Option<HeartbeatFn>,
}

impl TestCheckRunner {
    /// Create a `TestCheckRunner` with no heartbeat (backwards-compatible).
    pub fn new() -> Self {
        Self { on_progress: None }
    }

    /// Create a `TestCheckRunner` that fires `cb` on every stdout line.
    pub fn with_heartbeat(cb: HeartbeatFn) -> Self {
        Self {
            on_progress: Some(cb),
        }
    }
}

impl Default for TestCheckRunner {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl CheckRunner for TestCheckRunner {
    async fn check(&self, _role: &Role, worktree: &Path) -> anyhow::Result<CheckOutcome> {
        // Disk-headroom preflight: refuse to start a build if disk is low.
        check_build_disk_headroom(worktree)?;
        let target_dir = derive_shared_target_dir(worktree);
        let output =
            subprocess::run_test(worktree, target_dir.as_deref(), self.on_progress.as_ref())
                .await
                .context("running cargo test")?;

        let violated = parse::map_test_output(&output);
        let diagnostics = diagnostics_for("cargo test", &output.combined, &violated);
        Ok(CheckOutcome::new(violated, diagnostics))
    }
}

// ─── composite runner ────────────────────────────────────────────────────────

/// Runs fmt, clippy, AND test checks; aggregates all violated rule ids. The
/// coordinator uses this as its default Rust gate, so generated code that
/// compiles and lints clean but fails its own tests is still bounced back for
/// revision (the failure mode that otherwise becomes silent debt).
///
/// When constructed via [`RustCheckRunner::with_heartbeat`], the callback is
/// baked into all three sub-runners so every cargo subprocess fires heartbeats.
pub struct RustCheckRunner {
    fmt: FmtCheckRunner,
    clippy: ClippyCheckRunner,
    test: TestCheckRunner,
}

impl RustCheckRunner {
    /// Create a `RustCheckRunner` with no heartbeat (backwards-compatible).
    pub fn new() -> Self {
        Self {
            fmt: FmtCheckRunner::new(),
            clippy: ClippyCheckRunner::new(),
            test: TestCheckRunner::new(),
        }
    }

    /// Create a `RustCheckRunner` whose sub-runners all fire `cb` on each
    /// cargo stdout line. Use this inside a tracked dev run.
    pub fn with_heartbeat(cb: HeartbeatFn) -> Self {
        Self {
            fmt: FmtCheckRunner::with_heartbeat(cb.clone()),
            clippy: ClippyCheckRunner::with_heartbeat(cb.clone()),
            test: TestCheckRunner::with_heartbeat(cb),
        }
    }
}

impl Default for RustCheckRunner {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl CheckRunner for RustCheckRunner {
    async fn check(&self, role: &Role, worktree: &Path) -> anyhow::Result<CheckOutcome> {
        // Run sequentially, cheapest-first: fmt errors often make clippy noisy,
        // and a clippy/compile failure makes the test run redundant. Ordering the
        // gate this way surfaces the cheapest fix first in the bounce-back.
        //
        // Diagnostics accumulate in the SAME cheapest-first order, so the most
        // expensive / most-relevant output (test failures) lands LAST — the tail
        // the bounce prompt keeps if truncation kicks in.
        let mut outcome = CheckOutcome::clean();

        let fmt = self.fmt.check(role, worktree).await?;
        outcome.violated.extend(fmt.violated);
        outcome.push_diagnostics(&fmt.diagnostics);

        let clippy = self.clippy.check(role, worktree).await?;
        outcome.violated.extend(clippy.violated);
        outcome.push_diagnostics(&clippy.diagnostics);

        let test = self.test.check(role, worktree).await?;
        outcome.violated.extend(test.violated);
        outcome.push_diagnostics(&test.diagnostics);

        // Deduplicate so the bounce-back message is clean.
        outcome.violated.dedup_by(|a, b| a.0 == b.0);
        Ok(outcome)
    }
}

// ─── unit tests ──────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── derive_shared_target_dir ─────────────────────────────────────────────

    #[test]
    fn derive_shared_target_dir_canonical_layout() {
        // Canonical: <clone>/.camerata-worktrees/<branch-seg>
        let worktree =
            Path::new("/Users/auditor/ws/acme/api/.camerata-worktrees/camerata__story-7");
        let got = derive_shared_target_dir(worktree);
        assert_eq!(
            got,
            Some(PathBuf::from(
                "/Users/auditor/ws/acme/api/.camerata-shared-target"
            )),
            "derived target must be sibling of .camerata-worktrees under clone"
        );
    }

    #[test]
    fn derive_shared_target_dir_out_of_band_worktree_returns_none() {
        // None of these sit directly under a `.camerata-worktrees` directory, so none has a
        // known owning clone. A grandparent derivation would name `/`, `/tmp` or another
        // clone's root instead.
        for out_of_band in [
            "/wt",
            "/tmp/x",
            "/home/u/repoA/sub/wt",
            "/home/u/repoA/.camerata-worktrees/nested/wt",
            "/home/u/repoA/.camerata-worktrees",
        ] {
            assert_eq!(
                derive_shared_target_dir(Path::new(out_of_band)),
                None,
                "{out_of_band} is not <clone>/.camerata-worktrees/<branch>"
            );
            assert_eq!(clone_root_of(Path::new(out_of_band)), None, "{out_of_band}");
        }
    }

    // ── disk-headroom reclaim is scoped to the worktree's OWN clone ──────────

    /// An impossible threshold forces the reclaim path; the check then fails because no disk
    /// has that much free space, which is what these tests expect.
    const UNSATISFIABLE: u64 = u64::MAX;

    #[test]
    fn headroom_guard_never_prunes_a_target_derived_from_an_out_of_band_worktree() {
        let tmp = tempfile::tempdir().unwrap();
        // `<tmp>/repoA/.camerata-shared-target` belongs to some clone at `<tmp>/repoA`.
        // The worktree `<tmp>/repoA/sub/wt` is NOT under `.camerata-worktrees`, so a
        // grandparent derivation would wrongly treat `<tmp>/repoA` as its clone.
        let repo_a = tmp.path().join("repoA");
        let shared = repo_a.join(".camerata-shared-target");
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(shared.join("artifact"), "x").unwrap();
        let worktree = repo_a.join("sub").join("wt");
        std::fs::create_dir_all(&worktree).unwrap();

        let result =
            check_build_disk_headroom_with(&worktree, UNSATISFIABLE, janitor::JanitorMode::On);

        assert!(
            result.is_err(),
            "the unsatisfiable threshold must still fail"
        );
        assert!(
            shared.join("artifact").exists(),
            "another clone's shared target must survive an out-of-band worktree's headroom check"
        );
    }

    #[test]
    fn headroom_guard_prunes_the_shared_target_of_its_own_clone() {
        // Positive control: the same setup in the canonical layout DOES reclaim, so the
        // test above is not passing merely because the janitor never deletes anything.
        let tmp = tempfile::tempdir().unwrap();
        let clone = tmp.path().join("repoA");
        let shared = clone.join(".camerata-shared-target");
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(shared.join("artifact"), "x").unwrap();
        let worktree = clone.join(".camerata-worktrees").join("story-1");
        std::fs::create_dir_all(&worktree).unwrap();

        let result =
            check_build_disk_headroom_with(&worktree, UNSATISFIABLE, janitor::JanitorMode::On);

        assert!(
            result.is_err(),
            "the unsatisfiable threshold must still fail"
        );
        assert!(
            !shared.join("artifact").exists(),
            "the canonical worktree's own clone shared target is reclaimed under emergency pressure"
        );
    }

    #[test]
    fn derive_shared_target_dir_two_worktrees_same_clone() {
        // Two different branch worktrees under the SAME clone must derive the SAME target dir.
        let base = "/Users/auditor/ws/acme/api/.camerata-worktrees";
        let wt_a = PathBuf::from(base).join("camerata__story-a");
        let wt_b = PathBuf::from(base).join("camerata__story-b");
        assert_eq!(
            derive_shared_target_dir(&wt_a),
            derive_shared_target_dir(&wt_b),
            "same clone → same shared target"
        );
    }

    // ── has_headroom (pure decision logic) ──────────────────────────────────

    #[test]
    fn has_headroom_true_when_exactly_at_threshold() {
        let threshold = 10u64 * 1024 * 1024 * 1024;
        assert!(has_headroom(threshold, threshold));
    }

    #[test]
    fn has_headroom_true_when_above_threshold() {
        let threshold = 10u64 * 1024 * 1024 * 1024;
        assert!(has_headroom(threshold + 1, threshold));
    }

    #[test]
    fn has_headroom_false_when_below_threshold() {
        let threshold = 10u64 * 1024 * 1024 * 1024;
        assert!(!has_headroom(threshold - 1, threshold));
        // Incident: 131 MB free
        assert!(!has_headroom(131 * 1024 * 1024, threshold));
    }

    #[test]
    fn has_headroom_false_at_zero_with_nonzero_min() {
        assert!(!has_headroom(0, 1));
    }

    #[test]
    fn has_headroom_true_at_zero_min() {
        assert!(has_headroom(0, 0));
    }
}
