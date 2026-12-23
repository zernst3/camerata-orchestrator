//! The app compared with its server, also when they are two repositories (#1776).
//!
//! The review agents list the calls and the addresses of the code they read, code checks each
//! entry against the file it names ([`entries`]), and the lists of every repository are compared
//! when all of them are read. The saved form is [`camerata_api_types::app_server`]; the design is
//! `docs/design/2026-12-23_compare-app-and-server.md`.
//!
//! Off unless `CAMERATA_FEATURE_COMPARE_APP_AND_SERVER=true`
//! ([`camerata_api_types::features::Feature::CompareAppAndServer`]). Off, no prompt and no saved
//! report changes.

pub mod address;
pub mod entries;
mod fields;
mod fit;
pub mod pair;
mod servers;
pub mod stage;
mod target;

use camerata_api_types::app_server::{Gap, RepoLists, Saved};

/// The block an inspection saves for one repository. `lists` is `None` when its review did not
/// run to an end; `not_read` files kept their findings from an earlier inspection and were not
/// listed again.
pub(crate) fn of_repo(
    lists: Option<RepoLists>,
    not_read: usize,
    commit: Option<&str>,
) -> Saved<RepoLists> {
    let whole = |reason: String| Gap {
        part: "the whole repository".to_string(),
        reason,
    };
    let mut lists = lists.unwrap_or_else(|| RepoLists {
        gaps: vec![whole("it was not reviewed".to_string())],
        ..RepoLists::default()
    });
    if not_read > 0 {
        lists.gaps.push(whole(format!(
            "{not_read} unchanged files were not listed in this inspection"
        )));
    }
    lists.commit = commit.map(str::to_string);
    Saved::Read(lists)
}
