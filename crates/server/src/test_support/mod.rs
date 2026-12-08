//! TEST SUPPORT shared with other crates' tests. Compiled only for this crate's tests and the
//! `test-support` feature, which the CLI's and the app's dev-dependencies turn on; a product build
//! never has it. Nothing in the product calls it.
//!
//! - [`reinspection_fixture`]: the made-up `acme-shop` repository with a fix history, one example
//!   of every re-inspection status and every hard matching case (#426).

pub mod reinspection_fixture;
