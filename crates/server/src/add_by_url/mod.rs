//! Add a repository by its GitHub address and clone it in the app (#1186, step A3 of the
//! inspection-ready bar).
//!
//! * [`address`]: reads the https address an operator types.
//! * [`clone`]: the clone itself, with the token handled so it is never written anywhere.
//! * [`update`]: brings an existing clone up to date the same way (#1197).
//! * [`push`]: pushes a branch the same way (#1263).
//! * [`progress`]: what the operator sees while it runs.
//! * [`token_guard`]: the token wrapper and the scrub applied to every message.
//!
//! The token's whole path: the saved token is read by the caller, wrapped in a
//! [`token_guard::Token`], and given to git in memory when GitHub asks for credentials. See
//! `DATA_HANDLING.md` for the plain-language statement of it.

pub mod address;
pub mod clone;
pub mod jobs;
pub mod progress;
pub(crate) mod push;
pub mod routes;
pub mod token_guard;
pub mod update;

#[cfg(any(test, feature = "test-support"))]
pub mod test_remote;

#[cfg(test)]
mod address_tests;
#[cfg(test)]
mod clone_tests;
#[cfg(test)]
mod jobs_tests;
#[cfg(test)]
mod routes_tests;
