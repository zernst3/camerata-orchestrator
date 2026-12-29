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
//! | Buckets | `storage.buckets` in SQL and the Supabase settings: `config.toml`, `config.jsonc` or `config.json` ([`sql`]) |
//! | Jobs | Vercel, Cloudflare and Postgres schedules ([`jobs`]) |
//! | Outside services | the libraries a file imports, through one table ([`outside`]) |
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
pub(crate) mod history;
mod jobs;
mod libraries;
pub mod limits;
mod outside;
mod prisma;
pub(crate) use prisma::without_comments as without_prisma_comments;
mod requests;
mod screens;
mod services;
mod sql;
pub(crate) mod tools;
mod unread;

#[cfg(test)]
mod tests;

use std::borrow::Cow;

use camerata_api_types::system_map::{
    CodeSpot, LookedFor, MapFault, NotDeterminedReason, PartKind, SystemMap,
};

use self::build::{Builder, Gap};
use self::databases::Databases;
use self::limits::Work;
use self::services::Services;
use crate::arch_checker::RepoView;

/// The map of an app: all its repositories together. An error is a defect in the readers and never
/// something the code of the app can cause.
pub fn system_map(repos: &[RepoView<'_>]) -> Result<SystemMap, MapFault> {
    counted(repos).map(|(map, _)| map)
}

/// [`system_map`] with the steps it took.
fn counted(repos: &[RepoView<'_>]) -> Result<(SystemMap, Work), MapFault> {
    let mut services = Vec::new();
    let mut parts = Vec::new();
    let mut links = Vec::new();
    let mut not_determined = Vec::new();
    let mut work = Work::default();
    for repo in repos {
        let mut map = Builder::new(repo.spec);
        let files = &*inside(repo.files, &mut map);
        let of = Services::read(repo.spec, files);
        of.say_damaged(&mut map);
        let readable = unread::read(files, &of, &mut map);
        screens::read(files, &of, &mut map);
        let databases = Databases::read(files, &of);
        prisma::read(files, &databases, &mut map);
        sql::read(files, &databases, &of, &mut map);
        tools::code(files, &of, &mut map);
        sql::declared_buckets(files, &of, &databases, &mut map);
        jobs::read(files, &of, &mut map);
        let named = libraries::read(files, &of, &mut map);
        outside::read(&readable, files, &of, &named, &mut map);
        let found = map.finish();
        services.extend(of.into_list());
        parts.extend(found.parts);
        links.extend(found.links);
        not_determined.extend(found.not_determined);
        work.0 = work.0.saturating_add(found.work.0);
    }
    let map = SystemMap::new(services, parts, links, not_determined)?;
    Ok((map.looking_only_for(looked_for()), work))
}

/// What this module looks for. Server addresses, messages and connections are not among it yet, and
/// the map says so.
fn looked_for() -> LookedFor {
    LookedFor {
        parts: vec![
            PartKind::Screen,
            PartKind::Job,
            PartKind::Store,
            PartKind::Bucket,
            PartKind::OutsideService,
        ],
        links: Vec::new(),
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
