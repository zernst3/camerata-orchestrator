//! The app and its server, side by side (#1640): a map of the calls the app makes and of the
//! addresses the server answers, read from the code alone. No model, no network, no clock.
//!
//! The design is `docs/design/2026-12-22_client-server-contract.md`. This part reads the app side
//! ([`app`]): `fetch`, axios, ky, ofetch, got, Supabase function calls and the wrappers a
//! repository writes around them. [`server`] reads the server side: Next.js, Express, Fastify, Hono,
//! Nest, FastAPI and Supabase functions.
//!
//! # The rule when in doubt
//!
//! A wrong problem costs more than a missed one. So nothing here guesses: what the code does not
//! show is a value of its own ([`address::Base::NotShown`], a method that is `None`, a list that
//! is not complete, an [`server::Opening`], a file named in [`AppMap::unread`]) and never an
//! absence. Something is known only when every step on it is one the reader recognizes.
//!
//! # Bounded work
//!
//! Every lookup counts its steps ([`limits`]). The limits hold on any input and count work, not
//! time, so the same code gives the same map on every machine.
//!
//! # Public types
//!
//! Other parts of the app build on these, so a change to them is a change for their readers too:
//! [`AppMap`], [`Place`], [`app::AppSide`], [`app::AppCall`], [`app::Typed`],
//! [`app::WrittenAddress`], [`address::Address`], [`address::Base`], [`address::NotShown`],
//! [`address::Segment`] and [`fields::Fields`] for the calls. [`server::ServerSide`],
//! [`server::Service`], [`server::Route`], [`server::Opening`] and the types they hold for the
//! addresses. Everything else is internal.

pub mod address;
pub mod app;
pub mod fields;
pub mod limits;
pub mod matching;
pub mod server;
pub(crate) mod syntax;
pub(crate) mod text;

use std::collections::BTreeMap;

use self::app::AppSide;
use self::matching::Comparison;
use self::server::ServerSide;
use self::syntax::{At, Program, Unread};
use crate::arch_checker::RepoView;
use crate::dead_code_checker::exclusions::{has_generated_marker, is_generated_path};
use crate::model_calls::skipped;

/// A place in the code: the lines of one call or one route.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place {
    /// The path from the top of the repository.
    pub file: String,
    /// 1-based, both ends included.
    pub line: u32,
    pub end_line: u32,
}

impl Place {
    /// The first line of a file: for what its name or the whole of it says.
    pub(crate) fn top(path: &str) -> Self {
        Place {
            file: path.to_string(),
            line: 1,
            end_line: 1,
        }
    }

    pub(crate) fn of(program: &Program<'_>, at: At) -> Self {
        let (line, end_line) = program
            .module(at.file)
            .map_or((0, 0), |m| (m.tree.line(at.node), m.tree.end_line(at.node)));
        Place {
            file: program.path(at.file).to_string(),
            line,
            end_line,
        }
    }
}

/// The app side of one repository, with the files that could not be read for calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppMap {
    /// The calls and what is known about addresses that are no call the map reads.
    pub side: AppSide,
    /// Files whose calls are not in the map, or not all of them, with the reason.
    pub unread: BTreeMap<String, &'static str>,
}

/// Why a component file has no calls in the map (the PO's answer 7 on PR 1662: version 1 counts
/// these files and names their type).
pub const COMPONENT_NOT_READ: &str = "calls in this file type are not read";

/// Read the calls the app makes. Test code and vendored or built code are not the app's own and
/// are left out.
pub fn app_calls(repo: &RepoView<'_>) -> AppMap {
    let (program, unread) = Program::read(repo.files, |path| !skipped(path));
    app_map(&program, repo.files, unread)
}

fn app_map(program: &Program<'_>, files: &[(String, String)], mut unread: Unread) -> AppMap {
    let sources: BTreeMap<&str, &str> = files
        .iter()
        .map(|(path, source)| (path.as_str(), source.as_str()))
        .collect();
    let side = app::read(program, |file| {
        let path = program.path(file);
        !is_generated_path(path) && !sources.get(path).is_some_and(|s| has_generated_marker(s))
    });
    for (path, _) in files {
        let is_component = [".vue", ".svelte", ".astro"]
            .iter()
            .any(|ext| path.ends_with(ext));
        if is_component && !skipped(path) {
            unread.insert(path.clone(), COMPONENT_NOT_READ);
        }
    }
    AppMap { side, unread }
}

/// Read both sides and hold the calls against the addresses. The code is parsed once. `whole`
/// says that nothing of the repository was left out of `repo`, by a limit or by agreement: else
/// no address is reported as missing.
pub fn compare(repo: &RepoView<'_>, whole: bool) -> Comparison {
    let (program, unread) = Program::read(repo.files, |path| !skipped(path));
    let servers = server::read(&program, repo.files, &unread, skipped);
    let app = app_map(&program, repo.files, unread);
    matching::compare(&program, repo.files, app, servers, whole)
}

/// Read the servers of a repository and the addresses each of them answers.
pub fn server_routes(repo: &RepoView<'_>) -> ServerSide {
    let (program, unread) = Program::read(repo.files, |path| !skipped(path));
    server::read(&program, repo.files, &unread, skipped)
}
