//! TEST SUPPORT shared with other crates' tests. Compiled only for this crate's tests and the
//! `test-support` feature, which the CLI's and the app's dev-dependencies turn on; a product build
//! never has it. Nothing in the product calls it.
//!
//! - [`reinspection_fixture`]: the made-up `acme-shop` repository with a fix history, one example
//!   of every re-inspection status and every hard matching case (#426).
//! - [`deep_nesting`]: a Rust file nested deep enough to show whether a scan path leaves room on
//!   its stack for the parsers that read client files; both 2 MiB stack tests scan it (#738).
//! - [`resume_refusal`]: a saved cockpit run that its spend limit stopped and whose resume is
//!   refused, because a stored reply cannot be priced (#576); the cockpit's resume refusal
//!   click-through and its component test start from it (#892).

pub mod deep_nesting;
pub mod reinspection_fixture;
pub mod resume_refusal;
