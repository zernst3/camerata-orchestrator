//! camerata (cli): binary entrypoint wiring the orchestrator together.
//!
//! Exposes [`acceptance`] as a library module so both the `acceptance`
//! subcommand and the integration test (`tests/acceptance.rs`) drive the same
//! in-process, no-network planted-violation scenario.
//!
//! No bare `println!`, `print!`, `eprintln!` or `eprint!` (#944): they panic when the write fails
//! (EIO once the terminal is gone, EPIPE once a pipe's reader went away), and a run that panics
//! exits 101 with its live batches left running and no stop note. Prints go through
//! [`outln!`], [`out!`] and [`errln!`] ([`print`]), which drop a failed write. The deliberate
//! exceptions are the demo and developer commands below marked `allow(clippy::print_stdout,
//! clippy::print_stderr)`: none of them is an inspection, a resume, a recheck or a repeatability
//! run.
#![deny(clippy::print_stdout, clippy::print_stderr)]

pub mod acceptance;
#[allow(clippy::print_stdout, clippy::print_stderr)] // a demo or developer command (#944)
pub mod build_demo;
#[allow(clippy::print_stdout, clippy::print_stderr)] // a demo or developer command (#944)
pub mod corpus_cmd;
#[allow(clippy::print_stdout, clippy::print_stderr)] // a demo or developer command (#944)
pub mod corpus_sources_cmd;
/// `camerata cost-regression`: compare two inspections' cost per 1K counted lines (no model).
pub mod cost_regression_cmd;
/// `camerata count <repo>`: the inspection's own file filter as a size count (no model).
pub mod count_cmd;
#[allow(clippy::print_stdout, clippy::print_stderr)] // a demo or developer command (#944)
pub mod deploy_demo;
pub mod diagnose_cmd;
#[allow(clippy::print_stdout, clippy::print_stderr)] // a demo or developer command (#944)
pub mod eval_cmd;
pub mod fleet_support;
pub mod gate_probe;
pub mod http_cmd;
pub mod inspect_cmd;
/// W6 / I2: `camerata integrity-gate` — evaluate a persisted scan ledger and exit non-zero
/// when anything that should have run did not. See the module doc comment.
pub mod integrity_gate_cmd;
#[allow(clippy::print_stdout, clippy::print_stderr)] // a demo or developer command (#944)
pub mod live_demo;
#[allow(clippy::print_stdout, clippy::print_stderr)] // a demo or developer command (#944)
pub mod maintenance_demo;
#[allow(clippy::print_stdout, clippy::print_stderr)] // a demo or developer command (#944)
pub mod po_demo;
/// Prints that never panic (#944): `outln!`, `out!` and `errln!`.
pub mod print;
#[allow(clippy::print_stdout, clippy::print_stderr)] // a demo or developer command (#944)
pub mod projects_live;
/// `camerata release-gate <zip>`: the export release gate over an existing product zip.
pub mod release_gate_cmd;
/// `camerata repeatability`: the full AI pass twice, every answer cache bypassed, and the
/// difference between the two runs (H5).
pub mod repeatability_cmd;
pub mod run_snapshot_cmd;
/// `camerata schedule`: scheduled inspections; `history` prints a project's schedule history.
pub mod schedule_cmd;
/// `camerata seed-review`: write a demo review project into a data directory (no model).
pub mod seed_review_cmd;
#[allow(clippy::print_stdout, clippy::print_stderr)] // a demo or developer command (#944)
pub mod worktracker_demo;
#[allow(clippy::print_stdout, clippy::print_stderr)] // a demo or developer command (#944)
pub mod worktracker_live;
