//! What is sent and what is received, side by side (#1808): queues, events, jobs, web sockets
//! and live channels. Read from the code alone: no model, no network, no clock.
//!
//! The design is `docs/design/2026-12-23_compare-messages.md`. One small reader for each library
//! ([`readers`]) fills the one form that knows no library ([`form`]), and [`compare`] sees only
//! that form. Adding a library is one more reader and changes nothing else.
//!
//! # The rule when in doubt
//!
//! A wrong problem costs more than a missed one. A name that nothing receives is a difference only
//! when nothing that wasn't read may hold its receiver ([`form::Gap`]) and when the code has the
//! other side at all. Everything else is "not compared", with the reason.
//!
//! # For the operator only
//!
//! Behind `CAMERATA_FEATURE_COMPARE_MESSAGES`, off by default, an inspection hands the operator
//! [`Comparison::lines`]. The differences are no findings: they need the second look first.

mod branches;
mod code;
pub mod compare;
mod constants;
pub mod fields;
pub mod form;
mod lines;
mod mentions;
mod nameless;
mod near;
mod notes;
pub mod pattern;
mod reach;
pub mod readers;
mod sent_on;

#[cfg(test)]
mod tests;

pub use compare::{compare, Alike, Comparison, Difference, Kind, Like, Outcome, Reason, Silence};
pub use form::{End, Gap, Lists, OtherEnd, Road, Side};
pub use notes::{notes, Note};
pub use pattern::{Fit, Pattern, Piece};
pub use readers::{read, Source};
