//! The app compared with its server, also when they are two repositories (#1776).
//!
//! The review agents list the calls and the addresses of the code they read, code checks each
//! entry against the file it names ([`entries`]), and the lists of every repository are compared
//! when all of them are read. The saved form is [`camerata_api_types::app_server`]; the design is
//! `docs/design/2026-12-23_compare-app-and-server.md`.
//!
//! On unless `CAMERATA_FEATURE_COMPARE_APP_AND_SERVER=false`
//! ([`camerata_api_types::features::Feature::CompareAppAndServer`]). Off, no prompt and no saved
//! report changes. The same holds for code that does not show both ends ([`Signs`]).

pub mod address;
pub(crate) mod earlier;
pub mod entries;
mod fields;
mod fit;
pub(crate) mod in_scan;
pub mod map_check;
mod methods;
mod not_listed;
pub mod pair;
pub mod review;
mod rewrites;
mod rows;
mod servers;
mod signs;
pub mod stage;
mod target;

pub(crate) use not_listed::{may_hold_a_server, NotListed};
pub(crate) use signs::{Signs, NOTHING_TO_COMPARE};

use camerata_api_types::app_server::{Gap, RepoLists, Saved, ThrownOut};

/// What a gap is named after that no part of the review has.
const WHOLE_REPOSITORY: &str = "the whole repository";
const NOT_LISTED: &str = " not listed: ";

/// Whether every file that a review agent had is in `lists` with all its calls. The files that no agent
/// had, as the unchanged ones of a rescan, don't count.
fn every_part_is_listed(lists: &RepoLists) -> bool {
    let is_of_no_agent = |g: &Gap| g.part == WHOLE_REPOSITORY && g.reason.contains(NOT_LISTED);
    let is_no_call = |t: &ThrownOut| {
        t.reason == entries::OTHER_PART || !matches!(t.kind.as_str(), "call" | "entry")
    };
    lists.gaps.iter().all(is_of_no_agent) && lists.thrown_out.iter().all(is_no_call)
}

/// The block an inspection saves for one repository. `lists` is `None` when its review did not
/// run to an end. `not_listed` are the files no agent listed: each may hold an address the server
/// answers.
pub(crate) fn of_repo(
    lists: Option<RepoLists>,
    not_listed: &NotListed,
    commit: Option<&str>,
) -> Saved<RepoLists> {
    let whole = |reason: String| Gap {
        part: WHOLE_REPOSITORY.to_string(),
        reason,
        only_calls: false,
    };
    let mut lists = lists.unwrap_or_else(|| RepoLists {
        gaps: vec![whole("it was not reviewed".to_string())],
        ..RepoLists::default()
    });
    for (files, why) in not_listed.reasons() {
        let files = match files {
            1 => "1 file was".to_string(),
            n => format!("{n} files were"),
        };
        lists.gaps.push(Gap {
            only_calls: why == not_listed::A_CLIENT,
            ..whole(format!("{files}{NOT_LISTED}{why}"))
        });
    }
    lists.commit = commit.map(str::to_string);
    Saved::Read(lists)
}
