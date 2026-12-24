//! The comparison as a step of an inspection (#1776): the queries against the schemas, the second
//! look at what differs, and the confirmed differences as rows.

use camerata_api_types::app_database::{AlreadyReported, AppDatabase, Difference, Place, Saved};
use camerata_api_types::app_server::ComparedWith;

use super::review::sheet::{Question, Sheet};
use super::review::{self, Ended};
use super::{rows, RULE};
use crate::ai_audit::agent_finder::brief_text::DATABASE_BRIEF;
use crate::ai_audit::agent_finder::reply::Problem;
use crate::ai_audit::agent_finder::room::Room;
use crate::ai_audit::agent_finder::AgentRun;
use crate::two_ends::in_scan::{InScan, Inspected, Looks};
use crate::two_ends::sheet::Reported;
use crate::two_ends::spelling::Spelled;
use crate::two_ends::{Confirmed, Ends, RepoCode, Step};

/// An app and its database, as the shared steps see them.
struct AppAndDatabase {
    code: Vec<RepoCode>,
    differences: Vec<Difference>,
    /// The files of the room that describe the databases.
    schema_files: Vec<String>,
}

impl Ends for AppAndDatabase {
    const STEP: Step = Step {
        rule: RULE,
        checkpoint: "finder_app-database",
        with: "its database",
        brief: DATABASE_BRIEF,
        stage: "app-database-comparison",
        added: "app_database_differences",
        one_cause: "Nothing shows that one place changes all of them, so each one needs the check.",
    };
    type Difference = Difference;
    type Question = Question;

    fn code(&self) -> &[RepoCode] {
        &self.code
    }

    fn differences(&self) -> &[Difference] {
        &self.differences
    }

    fn place(d: &Difference) -> (&str, &Place) {
        (&d.repo, &d.place)
    }

    fn sheet(&self, these: &[usize], known: &[Reported]) -> Sheet {
        Sheet::about(
            these,
            &self.differences,
            &self.code,
            &self.schema_files,
            known,
        )
    }

    fn asked(question: &Question) -> (usize, &[u32]) {
        (question.difference, &question.offered)
    }

    fn lacking(&self, sheet: &Sheet, room: &Room, runs: &[AgentRun]) -> Vec<String> {
        review::lacking(sheet, &self.code, &self.schema_files, room, runs)
    }

    fn settle(&mut self, sheet: &Sheet, room: &Room, runs: &[AgentRun]) -> Vec<(usize, Ended)> {
        let files = &self.schema_files;
        review::settle(sheet, &self.differences, &self.code, files, room, runs)
    }

    fn is_at_its_place(&self, row: &Reported, d: &Difference) -> bool {
        rows::is_at_its_place(row, d)
    }

    fn is_one_problem(a: &Difference, b: &Difference) -> bool {
        rows::is_one_problem(a, b)
    }

    fn other_end(d: &Difference) -> String {
        rows::database(d)
    }

    fn kind(d: &Difference) -> &'static str {
        rows::kind(d)
    }

    fn spelled(d: &Difference) -> Spelled {
        rows::spelled(d)
    }

    fn check(_: &[&Difference]) -> String {
        rows::check()
    }

    fn title(one: &Confirmed<Difference>) -> &'static str {
        rows::title(one)
    }

    fn other_place(d: &Difference) -> Option<ComparedWith> {
        rows::other_place(d)
    }

    fn problem(n: u32, one: &Confirmed<Difference>, line: usize, code: String) -> Problem {
        rows::problem(n, one, line, code)
    }
}

/// Have the reviewer read each difference of the comparison again, and add what it confirmed.
/// `repos` hold every file that code read, the ones that a tool wrote too.
pub(crate) async fn look_again(both: &mut AppDatabase, repos: &[Inspected], scan: &mut InScan<'_>) {
    let Some(Saved::Read(first)) = &both.comparison else {
        return;
    };
    if first.differences.is_empty() {
        return;
    }
    let mut done = first.clone();
    let model_files = |r: &Inspected| crate::onboard::redact::files_for_model(&r.files);
    let code = RepoCode::of_run(repos.iter().map(|r| (r.repo.clone(), model_files(r))));
    let mut ends = AppAndDatabase {
        differences: done.differences.clone(),
        schema_files: review::schema_files(&both.repos, &code),
        code,
    };
    let Looks { ended, offered } = scan.look_again(&mut ends).await;
    let confirmed = review::apply(&mut done, ended);
    let same_line = scan.add_confirmed(&ends, repos, confirmed, offered);
    if let Some(look) = &mut done.second_look {
        let same_line = same_line.into_iter();
        look.already_reported = same_line
            .map(|(difference, row)| AlreadyReported { difference, row })
            .collect();
    }
    both.comparison = Some(Saved::Read(done));
}

#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
