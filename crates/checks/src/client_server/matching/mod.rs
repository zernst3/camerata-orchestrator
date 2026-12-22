//! The calls of the app held against the addresses of the server they go to (#1640, step 4 of
//! `docs/design/2026-12-22_client-server-contract.md`).
//!
//! A call is a problem only when the server is proven, the server lists nothing that fits and no
//! part of the server that is not read could answer it. In every other case the call has a
//! [`Reason`], so nothing is left out and nothing reads as clean that was not compared.

mod counts;
mod fit;
mod groups;
mod judge;
mod proof;
mod proxies;
mod rewrites;
mod unused;

#[cfg(test)]
mod tests;

use std::fmt;

pub use self::counts::Counts;
use super::app::AppCall;
use super::server::{ServerSide, ServiceId};
use super::syntax::Program;
use super::AppMap;

/// What shows which server a call goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Proof {
    /// `/api/orders` in the code of an app that answers it itself.
    SameOrigin,
    /// The settings of the development server send it there.
    DevProxy,
    /// An address on the developer's machine, with a port of the server or with one server only.
    LocalBase,
    /// A Supabase function. `others` functions the app calls are in the folder.
    Functions { others: usize },
    /// The base address is not shown, but this many other addresses on it fit the server.
    MatchesProve { others: usize },
    /// Only the address itself: it fits exactly one server. Never the ground for a problem with a
    /// missing address.
    OnlyFit,
}

/// Why a call, or a part of it, was not compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reason {
    AddressAtRunTime,
    AddressChanged,
    Undecodable,
    BaseNotProven,
    WhichServer,
    NoServer,
    OtherServer(&'static str),
    ServerNotRead,
    Rewritten,
    OtherPart,
    MayBeAFile,
    NotWholeRepository,
    OnlyLetterCase,
    BasePath,
    NotUsed,
    MostDoNotFit,
    FewFunctions,
    SeveralAddresses,
    CatchAll,
    TrailingSlash,
    MethodAtRunTime,
    MethodsNotShown,
    TooManySteps,
    OverLimit,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Reason::AddressAtRunTime => "the address is put together while the app runs",
            Reason::AddressChanged => "other code may change the address on the way",
            Reason::Undecodable => "the address holds a % sign that is no encoded character",
            Reason::BaseNotProven => "the base address is not shown and could not be proven",
            Reason::WhichServer => "the code does not show which server is called",
            Reason::NoServer => "no server code for this app is in the inspected code",
            Reason::OtherServer(name) => {
                return write!(f, "the server is written with {name}, which is not read")
            }
            Reason::ServerNotRead => "part of the server's addresses could not be read",
            Reason::Rewritten => "the app rewrites addresses while it runs",
            Reason::OtherPart => "the server has no address that starts like this one",
            Reason::MayBeAFile => "the address may be a file",
            Reason::NotWholeRepository => "the code was not read as a whole",
            Reason::OnlyLetterCase => "the address differs only by letter case",
            Reason::BasePath => "the app runs below a base path",
            Reason::NotUsed => "the call is in code that is not used",
            Reason::MostDoNotFit => {
                "most addresses the app calls do not fit this server, so the code does not show \
                 where the app is pointed"
            }
            Reason::FewFunctions => "some functions the app calls are not in the inspected code",
            Reason::SeveralAddresses => "several addresses fit",
            Reason::TrailingSlash => {
                "the address ends with a slash, which this server may tell apart"
            }
            Reason::CatchAll => "a catch-all answers",
            Reason::MethodAtRunTime => "the method is chosen while the app runs",
            Reason::MethodsNotShown => "the server's methods are not shown",
            Reason::TooManySteps => "too many addresses to look at",
            Reason::OverLimit => "over the limit of calls",
        };
        f.write_str(text)
    }
}

/// What became of one call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The server has the address and takes the method.
    Fits {
        server: ServiceId,
        /// The routes that may answer, by their place in [`super::server::Service::routes`].
        routes: Vec<usize>,
        proof: Proof,
        /// Only the address was compared, not the method or the fields.
        only_address: Option<Reason>,
    },
    /// No address of the server fits.
    Missing {
        server: ServiceId,
        proof: Proof,
    },
    /// The address is there and does not answer the method.
    WrongMethod {
        server: ServiceId,
        routes: Vec<usize>,
        proof: Proof,
    },
    /// The call goes to another host.
    Outside,
    NotCompared(Reason),
}

/// One call with its outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallResult {
    /// The place of the call in [`super::app::AppSide::calls`].
    pub call: usize,
    pub outcome: Outcome,
}

/// Both sides of a repository and what came of holding them against each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    pub app: AppMap,
    pub servers: ServerSide,
    /// One entry for each call, in the order of the calls.
    pub results: Vec<CallResult>,
    pub counts: Counts,
    /// The work of the matching, in steps.
    pub steps: u64,
}

/// Hold the calls against the servers. `whole` says that the whole repository was given: when a
/// part was left out, no address is reported as missing.
pub(super) fn compare(
    program: &Program<'_>,
    files: &[(String, String)],
    app: AppMap,
    servers: ServerSide,
    whole: bool,
) -> Comparison {
    let mut steps = 0;
    let calls: &[AppCall] = &app.side.calls;
    let found = judge::all(program, files, calls, &servers, whole, &mut steps);
    let results: Vec<CallResult> = found
        .into_iter()
        .enumerate()
        .map(|(call, outcome)| CallResult { call, outcome })
        .collect();
    let counts = Counts::of(&app.side, &results);
    Comparison {
        app,
        servers,
        results,
        counts,
        steps,
    }
}
