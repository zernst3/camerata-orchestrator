//! A count of the work the review tree makes, for the scale test (#1174).
//!
//! The scale test used to hold the time of 30,000 rows to 3.5 times the time of 15,000. A clock
//! measures how long the test waited for a core as much as what the code costs, so the bound had
//! to be loose enough to pass on a loaded runner (a light quadratic fits inside 3.5). A count of
//! the comparisons the code makes does not depend on the machine: a pass over the rows that
//! compares each row with every other row shows at once, at any load.
//!
//! The count is per thread and exists in test builds only (the same shape as the parse count in
//! `camerata_checks::extract::highlight`, #994): every call site is behind `#[cfg(test)]` or the
//! test-only `scale-counters` feature of `camerata-api-types`, so a release build has no counter,
//! no call and no cost.
//!
//! Scope: every review tree stage that loops over rows or pairs has a [`Site`]: the collapse's
//! follower comparison, the grouping's pair test, the rest of `group_semantic` (its row loops and
//! the non-pair loops of `cluster_rows`), `write_links`, the tree assembly (`build_tree`,
//! `resolve_rule_categories`, the Fix merge and the place merge, plus the lookup and export
//! helpers named on [`Site::TreeAssembly`]) and the keying (`assign_site_keys`,
//! `backfill_site_keys`, `site_keys_of` and the shared `camerata_api_types::site_key` helpers
//! `site_keys` and `assign_ordinals` under the `scale-counters` feature). `backfill_site_keys` is
//! called inside `group_semantic` and `build_tree`, so Keying ticks also come from those stages.
//! Every tick also counts in the whole-pipeline total at [`TOTAL`].
//!
//! Ticks are manual: a new loop is guarded only if its author adds a tick. The review tree stages
//! run on the calling thread, so a test reads exactly the work its own call made, whatever else
//! the test binary runs in parallel.

//! A loop with no tick is guarded only by the 600 s watchdog on each pass in the scale test,
//! which stops a hang and is never a speed check.
use std::cell::Cell;

/// The place in the code that makes a comparison. One count per place, so a quadratic loop in one
/// of them shows under its own name and the other places cannot hide it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Site {
    /// `collapse_identical`: a row looked at as the follower of another row in its bucket.
    CollapseFollower,
    /// `cluster_rows`: a pair offered to the same-cause test (a repeat pair counts too).
    ClusterPair,
}

impl Site {
    fn index(self) -> usize {
        self as usize
    }
}

thread_local! {
    static COUNTS: [Cell<u64>; 2] = const { [Cell::new(0), Cell::new(0)] };
}

/// Count one comparison made at `site`.
pub(super) fn tick(site: Site) {
    COUNTS.with(|c| {
        let cell = &c[site.index()];
        cell.set(cell.get() + 1);
    });
}

/// Set every count on this thread to zero.
pub(super) fn reset() {
    COUNTS.with(|c| c.iter().for_each(|cell| cell.set(0)));
}

/// The counts on this thread, in the order of the [`Site`] variants.
pub(super) fn counts() -> [u64; 2] {
    COUNTS.with(|c| [c[0].get(), c[1].get()])
}
