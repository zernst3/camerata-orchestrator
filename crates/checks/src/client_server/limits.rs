//! The limits that keep the map bounded on any input (#1640, section 5.5 of the design). They
//! count steps and never time, so the same code gives the same map on every machine. Work past a
//! limit is named as not read or not determined, never dropped.

use std::sync::atomic::{AtomicU64, Ordering};

/// Calls listed for one repository. The rest are counted as over the limit.
pub const MAX_CALLS: usize = 20_000;
/// Syntax nodes kept for one repository. A file past it is named as not read.
pub const MAX_NODES: u64 = 20_000_000;
/// Names, constants, imports and helper functions followed for one value.
pub(crate) const MAX_FOLLOW: usize = 8;
/// Wrappers followed from a request to the code that calls them.
pub(crate) const MAX_WRAPPERS: usize = 3;
/// Alternatives kept for one address (a ternary, a helper with two returns).
pub(crate) const MAX_VARIANTS: usize = 8;
/// Expressions read for one address, method or body.
pub(crate) const MAX_VALUE_STEPS: usize = 2_000;
/// Enclosing scopes searched for one name.
pub(crate) const MAX_SCOPES: usize = 400;
/// Uses of one name followed when the fields of an answer are read.
pub(crate) const MAX_USES: usize = 2_000;
/// Routers mounted in one another, counted from the served app.
pub(crate) const MAX_MOUNTS: usize = 8;
/// Routers visited for one served app: a router mounted twice is visited twice.
pub(crate) const MAX_VISITS: usize = 5_000;
/// Paths below which something changes the requests, before all of them may be changed.
pub(crate) const MAX_CHANGED_PATHS: usize = 200;
/// Routes kept for one server.
pub const MAX_ROUTES: usize = 5_000;
/// Steps taken to find every use of one request client. Past it the client may be changed in
/// everything.
pub(crate) const MAX_CLIENT_USES: usize = 50_000;
/// Steps taken to find every use of one router. Past it the server is open.
pub(crate) const MAX_ROUTER_USES: usize = 50_000;
/// Field names kept in one list. The list then says it may hold more.
pub const MAX_FIELDS: usize = 40;

/// Steps taken to find the addresses one call fits. Past it the call is not compared.
pub(crate) const MAX_FIT_STEPS: usize = 1_000;
/// Steps of the matching of one repository. Past it no more calls are compared and no base address
/// is proven.
pub(crate) const MAX_MATCH_STEPS: u64 = 5_000_000;
/// Rules read of one file of a host. A longer list is taken as one that is not read.
pub(crate) const MAX_HOST_RULES: usize = 1_000;
/// Prefixes tried for a base address that is not shown.
pub(crate) const MAX_PREFIXES: usize = 20;

/// A counter of the work one map did, so a test can hold the work and not the time.
#[derive(Debug, Default)]
pub(crate) struct Work(AtomicU64);

impl Work {
    /// Count `steps` and return the total so far, these included.
    pub(crate) fn add(&self, steps: u64) -> u64 {
        self.0.fetch_add(steps, Ordering::Relaxed) + steps
    }

    #[cfg(test)]
    pub(crate) fn total(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}
