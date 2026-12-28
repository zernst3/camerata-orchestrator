//! The comparison as a step of an inspection (#1776): the lists of every repository against each
//! other, the second look at what differs, and the confirmed differences as rows. It runs when
//! every repository was reviewed and before the report is put together.

use std::collections::BTreeMap;
use std::sync::Arc;

use camerata_api_types::app_server::{
    AlreadyReported, AppServer, ComparedWith, Comparison, Difference, MapCheck, Place, RepoLists,
    Saved, SecondLook,
};

use super::review::sheet::{Question, Reported, Sheet};
use super::review::{self, Confirmed, Ended, Lists, RepoCode};
use super::signs::shows_a_server;
use super::{pair, pair::reasons, rows, stage::RULE};
use crate::ai_audit::agent_finder::brief_text::COMPARE_BRIEF;
use crate::ai_audit::agent_finder::reply::Problem;
use crate::ai_audit::agent_finder::room::Room;
use crate::ai_audit::agent_finder::AgentRun;
use crate::cost_cap::RunControls;
use crate::two_ends::in_scan::{InScan, Inspected, Looks};
use crate::two_ends::spelling::Spelled;
use crate::two_ends::{Ends, Step};

/// An app and its server, as the shared steps see them.
struct AppAndServer<'a> {
    lists: Lists<'a>,
    first: Comparison,
    look: SecondLook,
}

pub(super) const STEP: Step = Step {
    rule: RULE,
    checkpoint: "finder_app-server",
    with: "its server",
    brief: COMPARE_BRIEF,
    stage: "app-server-comparison",
    added: "app_server_differences",
    one_cause: "One such line usually changes all of them, so this is one row.",
};

impl Ends for AppAndServer<'_> {
    const STEP: Step = STEP;
    type Difference = Difference;
    type Question = Question;

    fn code(&self) -> &[RepoCode] {
        self.lists.code
    }

    fn differences(&self) -> &[Difference] {
        &self.first.differences
    }

    fn place(d: &Difference) -> (&str, &Place) {
        (&d.repo, &d.place)
    }

    fn sheet(&self, these: &[usize], known: &[Reported]) -> Sheet {
        Sheet::of(these, &self.first, &self.lists, known)
    }

    fn asked(question: &Question) -> (usize, &[u32]) {
        (question.difference, &question.offered)
    }

    fn lacking(&self, sheet: &Sheet, room: &Room, runs: &[AgentRun]) -> Vec<String> {
        review::lacking(sheet, &self.lists, room, runs)
    }

    fn settle(&mut self, sheet: &Sheet, room: &Room, runs: &[AgentRun]) -> Vec<(usize, Ended)> {
        let look = &mut self.look;
        review::settle(sheet, &self.lists, &self.first, room, runs, look)
    }

    fn is_at_its_place(&self, row: &Reported, d: &Difference) -> bool {
        rows::about::is_at_its_place(row, d, self.lists.repos)
    }

    fn is_one_problem(a: &Difference, b: &Difference) -> bool {
        rows::is_one_problem(a, b)
    }

    fn other_end(d: &Difference) -> String {
        d.server.clone()
    }

    fn kind(d: &Difference) -> &'static str {
        rows::kind(d)
    }

    fn spelled(d: &Difference) -> Spelled {
        rows::spelled(d)
    }

    fn check(all: &[&Difference]) -> String {
        rows::check(all)
    }

    fn title(one: &Confirmed) -> &'static str {
        rows::title(one)
    }

    fn other_place(d: &Difference) -> Option<ComparedWith> {
        rows::other_place(d)
    }

    fn problem(n: u32, one: &Confirmed, line: usize, code: String) -> Problem {
        rows::as_problem(n, one, line, code)
    }
}

/// Compare the lists, have the reviewer read each difference again, and add what it confirmed.
pub(crate) async fn compare(lists: &mut AppServer, repos: Vec<Inspected>, scan: &mut InScan<'_>) {
    let mut done = pair::compare(&lists.repos);
    let repos = Arc::new(repos);
    done.map_check = map_check(&lists.repos, &repos, scan.run.controls).await;
    if a_server_is_there(done.map_check.as_ref(), &repos) {
        // The lists are short, so they do not show that the server is somewhere else.
        for left in &mut done.not_compared {
            if left.reason == reasons::NO_SERVER {
                left.reason = reasons::NO_ADDRESS_LISTED.to_string();
            }
        }
    }
    if !done.differences.is_empty() {
        let model_files = |r: &Inspected| crate::onboard::redact::files_for_model(&r.files);
        let code = RepoCode::of_run(repos.iter().map(|r| (r.repo.clone(), model_files(r))));
        let mut ends = AppAndServer {
            lists: Lists {
                repos: &lists.repos,
                code: &code,
            },
            first: done.clone(),
            look: SecondLook::default(),
        };
        let Looks { ended, offered } = scan.look_again(&mut ends).await;
        let look = std::mem::take(&mut ends.look);
        let confirmed = review::apply(&mut done, ended, look);
        let same_line = scan.add_confirmed(&ends, &repos, confirmed, offered);
        if let Some(look) = &mut done.second_look {
            let same_line = same_line.into_iter();
            look.already_reported = same_line
                .map(|(difference, row)| AlreadyReported { difference, row })
                .collect();
        }
    }
    lists.comparison = Some(Saved::Read(done));
}

/// Whether code sees a server, whatever the lists say: an address in the map it reads by itself, or a
/// sign in a file. Without the map nobody can say that there is none.
fn a_server_is_there(map: Option<&MapCheck>, repos: &[Inspected]) -> bool {
    let Some(map) = map else { return true };
    let mapped = map.routes.same + map.routes.different.len() + map.routes.only_map.len();
    let mut files = repos.iter().flat_map(|r| &r.files);
    mapped > 0 || files.any(|(path, text)| shows_a_server(path, text))
}

/// The lists against the map code reads. Its work is done on a thread of its own, and a failure
/// there takes nothing from the inspection.
async fn map_check(
    lists: &BTreeMap<String, Saved<RepoLists>>,
    repos: &Arc<Vec<Inspected>>,
    controls: &RunControls,
) -> Option<MapCheck> {
    let (lists, repos, budget) = (lists.clone(), repos.clone(), controls.highlight_budget());
    let work = move || {
        let code = repos.iter().map(|r| (r.repo.as_str(), &r.files[..]));
        super::map_check::check(&lists, code, budget)
    };
    match tokio::task::spawn_blocking(work).await {
        Ok(checked) => Some(checked),
        Err(e) => {
            tracing::warn!(
                "the lists of the app and its server were not held against the map: {e}"
            );
            None
        }
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    /// The rows of confirmed differences in an app whose code is not there.
    pub(crate) fn rows_of(confirmed: Vec<Confirmed>) -> Vec<crate::onboard::Finding> {
        let ends = AppAndServer {
            lists: Lists {
                repos: &BTreeMap::new(),
                code: &[],
            },
            first: Comparison::default(),
            look: SecondLook::default(),
        };
        let confirmed = confirmed.into_iter().map(|one| (one, Vec::new())).collect();
        let added = crate::two_ends::rows::add(&ends, confirmed, &mut []);
        added.rows.into_values().flatten().collect()
    }
}
