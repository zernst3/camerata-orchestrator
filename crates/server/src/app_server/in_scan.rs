//! The comparison as a step of an inspection (#1776): the lists of every repository against each
//! other, the second look at what differs, and the confirmed differences as rows. It runs when
//! every repository was reviewed and before the report is put together.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use camerata_api_types::app_server::{
    AppServer, Comparison, MapCheck, RepoLists, Saved, SecondLook,
};

use super::review::{self, sheet::Sheet, Ended, Lists, RepoCode};
use super::{pair, rows, stage::RULE};
use crate::ai_audit::agent_finder::run::compare::{second_look, Look, Looked, OfRun};
use crate::ai_audit::FailedPass;
use crate::cost_cap::RunControls;
use crate::onboard::Finding;
use crate::review_tree::{group_semantic, SubgroupAllocator, ToolMap, TreeNode};
use crate::scan_ledger::ScanLedger;

/// A repository the run read.
pub(crate) struct Inspected {
    pub repo: String,
    pub files: Vec<(String, String)>,
    pub root: PathBuf,
}

/// The parts of the run the step reads and adds to.
pub(crate) struct InScan<'a> {
    pub run: OfRun<'a>,
    pub corpus: Option<&'a camerata_rules::RuleSet>,
    pub findings: &'a mut Vec<Finding>,
    pub ledger: &'a mut ScanLedger,
    pub failed: &'a mut Vec<FailedPass>,
    pub nodes: &'a mut Vec<TreeNode>,
    pub groups: &'a mut SubgroupAllocator,
}

/// Compare the lists, have the reviewer read each difference again, and add what it confirmed.
pub(crate) async fn compare(lists: &mut AppServer, repos: Vec<Inspected>, mut scan: InScan<'_>) {
    let mut done = pair::compare(&lists.repos);
    let repos = Arc::new(repos);
    done.map_check = map_check(&lists.repos, &repos, scan.run.controls).await;
    if !done.differences.is_empty() {
        let model_files = |r: &Inspected| crate::onboard::redact::files_for_model(&r.files);
        let code = RepoCode::of_run(repos.iter().map(|r| (r.repo.clone(), model_files(r))));
        let code_and_lists = Lists {
            repos: &lists.repos,
            code: &code,
        };
        let new = look_again(&mut done, &code_and_lists, &mut scan).await;
        for (repo, rows) in new {
            if let Some(repo) = repos.iter().find(|r| r.repo == repo) {
                scan.add(repo, rows);
            }
        }
    }
    lists.comparison = Some(Saved::Read(done));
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

/// The second look at every difference. The new rows, by repository.
async fn look_again(
    done: &mut Comparison,
    lists: &Lists<'_>,
    scan: &mut InScan<'_>,
) -> BTreeMap<String, Vec<Finding>> {
    let mut look = SecondLook::default();
    let mut ended: Vec<Ended> = Vec::new();
    let mut asked: Vec<usize> = Vec::new();
    for (at, difference) in done.differences.iter().enumerate() {
        let has_rule = scan.ledger.rule_in_repo(RULE, &difference.repo).is_some();
        let why = if has_rule {
            asked.push(at);
            review::reasons::DID_NOT_RUN
        } else {
            review::reasons::NO_RULE
        };
        ended.push(Ended::Open(why.to_string()));
    }
    let known = rows::reported(scan.findings);
    let mut offered: Vec<Vec<u32>> = vec![Vec::new(); ended.len()];
    let files = review::room_files(lists.code);
    let names: Vec<&str> = lists.code.iter().map(|c| c.repo.as_str()).collect();
    let names = names.join(", ");
    for these in asked.chunks(review::PER_SHEET) {
        let sheet = Sheet::of(these, done, lists, &known);
        let lacking = |room: &_, runs: &[_]| review::lacking(&sheet, lists, room, runs);
        let one = Look {
            repo: &names,
            files: &files,
            sheet: &sheet.text,
            questions: sheet.questions.len(),
            lacking: &lacking,
        };
        match second_look(&scan.run, &one).await {
            Looked::Done { room, runs, failed } => {
                scan.failed.extend(failed);
                let settled = review::settle(&sheet, lists, done, &room, &runs, &mut look);
                for (at, end) in settled {
                    ended[at] = end;
                }
                for question in &sheet.questions {
                    offered[question.difference].clone_from(&question.offered);
                }
            }
            Looked::Failed(failed) => scan.failed.push(failed),
        }
    }
    let confirmed = review::apply(done, ended, look)
        .into_iter()
        .map(|(at, one)| (one, std::mem::take(&mut offered[at])))
        .collect();
    let added = rows::add(confirmed, scan.findings, lists);
    if let Some(look) = &mut done.second_look {
        look.already_reported = added.already_reported;
    }
    added.rows
}

impl InScan<'_> {
    /// Add the rows of one repository the way its other rows were: grouped, held to the rule's
    /// severities, checked against the files and counted.
    fn add(&mut self, repo: &Inspected, rows: Vec<Finding>) {
        let tools = ToolMap::from_corpus(self.corpus);
        let (mut rows, nodes) = group_semantic(rows, &repo.files, &tools, self.groups);
        self.nodes.extend(nodes);
        crate::severity_bounds::apply_scan_severity_bounds(&mut rows, self.corpus);
        crate::onboard::evidence_check::verify_and_record(
            self.ledger,
            &mut rows,
            &repo.files,
            Some(&repo.root),
        );
        self.ledger.add_rule_rows(&repo.repo, RULE, rows.len());
        let before = self.findings.len();
        self.findings.append(&mut rows);
        crate::scan_ledger::record_addition_stage(
            self.ledger,
            "app-server-comparison",
            before,
            self.findings.len(),
            "app_server_differences",
        );
    }
}
