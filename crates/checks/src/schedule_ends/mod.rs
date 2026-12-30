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
//! | [`shell`] | the commands of a line of the shell |
//! | [`workflow`] | workflows of GitHub that run by the clock: what their steps run and ask |
//! | [`crontab`] | cron files, and the lines a Dockerfile or a script puts into the table |
//! | [`hosts`] | the commands that Render, Kubernetes, `app.json` and Railway start by the clock |
//! | [`beat`] | the schedules of Celery and `django-crontab`, with the tasks they name |
//! | [`sql`], [`worker`] | `cron.schedule(..)` in SQL files, and the workers of Cloudflare |
//! | [`times`] | the times themselves: hour 24, the 30th of February |
//! | [`in_front`] | `middleware.ts`, `proxy.ts` and the proxy of the host, which may answer before a route does |
//! | [`unread_servers`] | servers in the same app that are seen and not read |
//!
//! # The rule when in doubt
//!
//! What the files do not show is "not compared" with its reason ([`form::Why`]) and never a fault.
//! Every call is counted once: calls = agree + differences + not compared. So is every task, file,
//! script or command that a schedule starts by its name ([`starts`]). What a person should know
//! beside an agreement stands in `beside`.
//!
//! # The switch
//!
//! `CAMERATA_FEATURE_COMPARE_SCHEDULES`, off by default. An inspection hands the operator
//! [`form::Comparison::lines`], and nothing becomes a finding yet: that needs the shared second look.

mod beat;
pub mod compare;
mod crontab;
pub mod form;
mod frameworks;
mod hidden_starts;
mod hosts;
mod image;
mod in_front;
mod lines;
mod next_settings;
mod pages;
mod routes;
pub mod sent_on;
mod shell;
mod sql;
mod starts;
mod steps;
pub mod times;
mod unread_servers;
mod vercel;
mod worker;
mod workflow;

#[cfg(test)]
pub(crate) mod tests;

use self::form::{Comparison, Ends, Target};
use crate::arch_checker::RepoView;
use crate::ends_files::{is_env_file, is_large_data, may_name_something};
use crate::model_calls::skipped;

/// Whether a schedule or its other end may stand in a file that could not be read. None stands in a
/// file of settings, a translation or a picture, and none in data: nobody writes one in a line of a
/// hundred thousand letters. A copy of a database is no such data, for its jobs stand there.
pub fn may_hold_an_end(path: &str, why: &str) -> bool {
    const DATA: [&str; 9] = [
        ".json", ".jsonl", ".ndjson", ".geojson", ".html", ".htm", ".log", ".ipynb", ".dat",
    ];
    may_name_something(path) && !is_env_file(path) && !is_large_data(path, why, &DATA)
}

/// Compare the schedules of a repository with its routes, or do nothing while the switch is off.
/// `files_whole` is false when the list of files was cut off: then nothing is called missing.
pub fn in_repo(repo: &RepoView<'_>, files_whole: bool, on: bool) -> Option<Comparison> {
    on.then(|| compare::compare(&read(repo), files_whole))
}

/// Read both ends of a repository.
pub fn read(repo: &RepoView<'_>) -> Ends {
    let files = crate::ends_files::without_marks(repo.files);
    let repo = &RepoView {
        spec: repo.spec,
        files: &files,
        highlight_budget: repo.highlight_budget,
    };
    let mut ends = vercel::read(repo.files);
    workflow::read(repo.files, &mut ends);
    crontab::read(repo.files, &mut ends);
    hosts::read(repo.files, &mut ends);
    sql::read(repo.files, &mut ends);
    worker::read(repo.files, &mut ends);
    beat::read(repo.files, &mut ends);
    let code = repo.files.iter().filter(|(path, _)| !skipped(path));
    ends.times.extend(code.flat_map(times::read));
    // Without a schedule there is nothing to hold the routes against.
    if !ends.calls.is_empty() {
        ends.apps = routes::read(repo, &ends);
        // A written host that no route points to is somebody else's.
        let apps = &ends.apps;
        ends.calls.retain(|call| {
            call.target != Target::Perhaps { is_written: true }
                || apps.iter().any(|app| compare::is_like_a_route(call, app))
        });
    }
    ends
}
