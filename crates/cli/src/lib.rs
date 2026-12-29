//! camerata (cli): binary entrypoint wiring the orchestrator together.
//!
//! Exposes [`acceptance`] as a library module so both the `acceptance`
//! subcommand and the integration test (`tests/acceptance.rs`) drive the same
//! in-process, no-network planted-violation scenario.

pub mod acceptance;
pub mod arch_proof;
pub mod build_demo;
pub mod corpus_cmd;
pub mod corpus_sources_cmd;
/// `camerata cost-regression`: compare two inspections' cost per 1K counted lines (no model).
pub mod cost_regression_cmd;
/// `camerata count <repo>`: the inspection's own file filter as a size count (no model).
pub mod count_cmd;
pub mod deploy_demo;
pub mod diagnose_cmd;
pub mod eval_cmd;
pub mod fleet_support;
pub mod gate_probe;
pub mod http_cmd;
pub mod inspect_cmd;
/// W6 / I2: `camerata integrity-gate` — evaluate a persisted scan ledger and exit non-zero
/// when anything that should have run did not. See the module doc comment.
pub mod integrity_gate_cmd;
pub mod live_demo;
pub mod maintenance_demo;
pub mod po_demo;
pub mod projects_live;
/// `camerata prove-rule`: one rule on one small case with a planted fault (paid, by hand only).
pub mod prove_rule;
/// `camerata release-gate <zip>`: the export release gate over an existing product zip.
pub mod release_gate_cmd;
/// `camerata repeatability`: the full AI pass twice, every answer cache bypassed, and the
/// difference between the two runs (H5).
pub mod repeatability_cmd;
/// `camerata run compare`: compare inspections that are already finished (no model).
pub mod run_compare;
pub mod run_snapshot_cmd;
/// `camerata schedule`: scheduled inspections; `history` prints a project's schedule history.
pub mod schedule_cmd;
/// `camerata seed-review`: write a demo review project into a data directory (no model).
pub mod seed_review_cmd;
pub mod tools_cmd;
pub mod trace_questions_cmd;
pub mod tree_stop;
pub mod worktracker_demo;
pub mod worktracker_live;
