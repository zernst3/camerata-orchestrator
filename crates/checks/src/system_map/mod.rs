//! The system map (#1674): what an app is made of and how the parts connect, read from the code
//! alone. No model, no network and no clock. The saved form, with the reason for each field, is
//! [`camerata_api_types::system_map`].
//!
//! # What is read
//!
//! | Part | From |
//! |---|---|
//! | Services | the package files and what they say runs ([`services`]) |
//! | Screens | the folders of the Next.js app and pages routers ([`screens`]) |
//! | Tables | the migrations, through the Supabase timeline ([`sql`]), and Prisma schemas ([`prisma`]) |
//! | Buckets | `storage.buckets` in SQL and `supabase/config.toml` ([`sql`]) |
//! | Jobs | Vercel, Cloudflare and Postgres schedules ([`jobs`]), timers and queue workers in code |
//! | Outside services | the libraries a file imports and the hosts it calls, through one table ([`outside`]) |
//! | Addresses | the reader of the servers of #1640 ([`crate::client_server`]) |
//! | Messages | queues and events that the code sends or handles |
//! | Connections | the code of each screen, address and job, followed to what it uses ([`links`]) |
//!
//! Test code, vendored and built code are not the app's own and are left out.
//!
//! # The rule when in doubt
//!
//! Nothing is guessed. A part whose name the code does not show, a framework, a language or a file
//! that is not read is counted under "not determined" with its reason and first place.
//!
//! # Bounded work
//!
//! Every step is counted ([`limits::Work`]) and the number of steps grows with the size of the code
//! and not faster.

mod build;
mod code_text;
mod databases;
mod history;
mod jobs;
mod libraries;
pub mod limits;
mod links;
mod outside;
mod prisma;
mod requests;
mod screens;
mod services;
mod sql;
mod sql_text;
mod tools;
mod unread;

#[cfg(test)]
mod tests;

use std::borrow::Cow;

use camerata_api_types::system_map::{CodeSpot, MapFault, NotDeterminedReason, SystemMap};

use self::build::{Builder, Collected, Gap};
use self::databases::Databases;
use self::limits::{Work, MAX_WALK_STEPS};
use self::links::Sources;
use self::services::Services;
use crate::arch_checker::RepoView;

/// The map of an app: all its repositories together. An error is a defect in the readers and never
/// something the code of the app can cause.
pub fn system_map(repositories: &[RepoView<'_>]) -> Result<SystemMap, MapFault> {
    counted(repositories, MAX_WALK_STEPS).map(|(map, _)| map)
}

/// What one repository adds to the map. An inspection reads its repositories one after the other
/// and does not hold the files of all of them, so each is read on its own and [`join`] puts them
/// together.
pub struct RepositoryMap(Collected);

impl RepositoryMap {
    /// A repository of the app that could not be read: the map says so and never leaves it out.
    pub fn not_read(repository: &str) -> Self {
        let mut map = Builder::new(repository);
        map.gap(Gap::new(NotDeterminedReason::FileNotRead));
        RepositoryMap(map.finish())
    }
}

/// Read one repository. `left_out` names the files of it that are not in `repository.files`, such
/// as one that is too large: each that may hold a part or a connection is said to be not read.
pub fn read_repository(repository: &RepoView<'_>, left_out: &[String]) -> RepositoryMap {
    RepositoryMap(read(repository, left_out, MAX_WALK_STEPS))
}

/// The map of an app from what each of its repositories gave, in any order.
pub fn join(repositories: Vec<RepositoryMap>) -> Result<SystemMap, MapFault> {
    joined(repositories.into_iter().map(|r| r.0)).map(|(map, _)| map)
}

/// [`system_map`] with the steps it took.
fn counted(repositories: &[RepoView<'_>], walk_steps: u64) -> Result<(SystemMap, Work), MapFault> {
    joined(repositories.iter().map(|r| read(r, &[], walk_steps)))
}

fn joined(repositories: impl Iterator<Item = Collected>) -> Result<(SystemMap, Work), MapFault> {
    let mut services = Vec::new();
    let mut parts = Vec::new();
    let mut links = Vec::new();
    let mut not_determined = Vec::new();
    let mut work = Work::default();
    for found in repositories {
        services.extend(found.services);
        parts.extend(found.parts);
        links.extend(found.links);
        not_determined.extend(found.not_determined);
        work.0 = work.0.saturating_add(found.work.0);
    }
    let map = SystemMap::new(services, parts, links, not_determined)?;
    Ok((map, work))
}

fn read(repository: &RepoView<'_>, left_out: &[String], walk_steps: u64) -> Collected {
    let mut map = Builder::new(repository.spec);
    let files = &*inside(repository.files, &mut map);
    let of = Services::read(repository.spec, files);
    of.say_damaged(&mut map);
    unread::left_out(left_out, &of, &mut map);
    let readable = unread::read(files, &of, &mut map);
    let screens = screens::read(files, &of, &mut map);
    let databases = Databases::read(files, &of);
    let prisma::Models { tables, models } = prisma::read(files, &databases, &mut map);
    sql::read(files, &databases, &of, &mut map);
    tools::code(files, &of, &mut map);
    sql::declared_buckets(files, &of, &databases, &mut map);
    jobs::read(files, &of, &mut map);
    let named = libraries::read(files, &of, &mut map);
    outside::read(&readable, files, &of, &named, &mut map);
    let sources = Sources {
        files,
        left_out,
        services: &of,
        databases: &databases,
        screens,
        tables,
        models,
        walk_steps,
    };
    links::read(&sources, &mut map);
    outside::rest(&of, &mut map);
    libraries::rest(&of, &mut map);
    Collected {
        services: of.into_list(),
        ..map.finish()
    }
}

/// The files whose path can stand in a saved map. One with a sign that no path in the map may hold
/// (a file name with `\\` in it) is counted as not read, with no path.
fn inside<'f>(files: &'f [(String, String)], map: &mut Builder) -> Cow<'f, [(String, String)]> {
    let fits = |path: &str| CodeSpot::new(path, 1).is_inside();
    if files.iter().all(|(path, _)| fits(path)) {
        return Cow::Borrowed(files);
    }
    let (kept, left): (Vec<_>, Vec<_>) = files.iter().cloned().partition(|(path, _)| fits(path));
    for _ in left {
        map.gap(Gap::new(NotDeterminedReason::FileNotRead));
    }
    Cow::Owned(kept)
}
