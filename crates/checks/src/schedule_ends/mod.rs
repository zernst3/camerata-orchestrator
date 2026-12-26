//! Schedules and the routes they call (#1808, slice 1): a schedule that calls an address no route
//! answers fails without anybody seeing it.
//!
//! The design is `docs/design/2026-12-23_compare-settings-and-schedules.md`. Readers turn files
//! into one form ([`form`]) that knows no framework and no host; the comparison ([`compare`]) sees
//! only that form.
//!
//! | Reader | What it reads |
//! |---|---|
//! | [`vercel`] | `vercel.json`: the schedules under both keys, and the rules that send an address elsewhere |
//! | [`routes`] | the servers of [`crate::client_server::server_routes`] |
//! | [`next_settings`], [`pages`] | what Next.js adds: redirects, the slash at the end, pages |
//! | [`frameworks`] | SvelteKit, Nuxt, Astro and the functions of Vercel, by the places of their files |
//! | [`in_front`] | `middleware.ts`, `proxy.ts` and the proxy of the host, which may answer before a route does |
//! | [`unread_servers`] | servers in the same app that are seen and not read |
//!
//! # The rule when in doubt
//!
//! What the files do not show is "not compared" with its reason ([`form::Why`]) and never a fault.
//! Every call is counted once: calls = agree + differences + not compared. What a person should know
//! beside an agreement stands in `beside`.
//!
//! # The switch
//!
//! Off unless [`SWITCH`] is exactly `true`. Nothing calls this module yet: the results are for the
//! operator, and the caller comes with the shared second look.

pub mod compare;
pub mod form;
mod frameworks;
mod in_front;
mod next_settings;
mod pages;
mod routes;
mod unread_servers;
mod vercel;

#[cfg(test)]
pub(crate) mod tests;

use self::form::{Comparison, Ends};
use crate::arch_checker::RepoView;

/// The environment variable that switches the comparison on.
pub const SWITCH: &str = "CAMERATA_FEATURE_COMPARE_SCHEDULES";

/// Whether the environment switches the comparison on.
pub fn is_on() -> bool {
    std::env::var(SWITCH).is_ok_and(|v| v == "true")
}

/// Compare the schedules of a repository with its routes, or do nothing while the switch is off.
/// `files_whole` is false when the list of files was cut off: then nothing is called missing.
pub fn in_repo(repo: &RepoView<'_>, files_whole: bool, on: bool) -> Option<Comparison> {
    on.then(|| compare::compare(&read(repo), files_whole))
}

/// Read both ends of a repository.
pub fn read(repo: &RepoView<'_>) -> Ends {
    let mut ends = vercel::read(repo.files);
    // Without a schedule there is nothing to hold the routes against.
    if !ends.calls.is_empty() {
        ends.apps = routes::read(repo, &ends);
    }
    ends
}
