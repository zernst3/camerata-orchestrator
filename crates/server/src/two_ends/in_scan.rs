//! The second look and the new rows as a step of an inspection. It runs when every repository was
//! reviewed and before the report is put together.

use std::path::PathBuf;

use super::rows::{self, Added};
use super::{reasons, room_files, Confirmed, Ended, Ends, Step, PER_SHEET};
use crate::ai_audit::agent_finder::run::compare::{second_look, Call, Look, Looked, OfRun};
use crate::ai_audit::{FailedPass, FailureClass};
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

/// How each difference ended, in the order of the comparison.
pub(crate) struct Looks<D> {
    pub ended: Vec<Ended<D>>,
    /// The numbers of the reported problems the reviewer was shown for it.
    pub offered: Vec<Vec<u32>>,
}

impl InScan<'_> {
    /// Have the reviewer read each difference again. One that nobody reads stays open.
    pub(crate) async fn look_again<E: Ends>(&mut self, ends: &mut E) -> Looks<E::Difference> {
        let mut ended = Vec::new();
        let mut asked: Vec<usize> = Vec::new();
        for (at, difference) in ends.differences().iter().enumerate() {
            let repo = E::place(difference).0;
            let has_rule = self.ledger.rule_in_repo(E::STEP.rule, repo).is_some();
            let why = if has_rule {
                asked.push(at);
                reasons::DID_NOT_RUN
            } else {
                reasons::NO_RULE
            };
            ended.push(Ended::Open(why.to_string()));
        }
        let known = rows::reported(E::STEP.rule, self.findings);
        let mut offered: Vec<Vec<u32>> = vec![Vec::new(); ended.len()];
        let files = room_files(ends.code());
        let names: Vec<&str> = ends.code().iter().map(|c| c.repo.as_str()).collect();
        let names = names.join(", ");
        let call = Call::of_comparison(&E::STEP);
        for these in asked.chunks(PER_SHEET) {
            let sheet = ends.sheet(these, &known);
            let looked = {
                let lacking = |room: &_, runs: &[_]| ends.lacking(&sheet, room, runs);
                let one = Look {
                    call: &call,
                    repo: &names,
                    files: &files,
                    room: None,
                    sheet: &sheet.text,
                    questions: sheet.questions.len(),
                    lacking: &lacking,
                };
                second_look(&self.run, &one).await
            };
            match looked {
                Looked::Done { room, runs, failed } => {
                    if let Some(failed) = failed {
                        self.note(failed);
                    }
                    for (at, end) in ends.settle(&sheet, &room, &runs) {
                        ended[at] = end;
                    }
                    for question in &sheet.questions {
                        let (at, numbers) = E::asked(question);
                        offered[at] = numbers.to_vec();
                    }
                }
                Looked::GivenUp { refused } => {
                    let why = match refused {
                        true => reasons::REFUSED_AGAIN,
                        false => reasons::FAILED_AGAIN,
                    };
                    for at in these {
                        ended[*at] = Ended::Open(why.to_string());
                    }
                }
                Looked::Failed(failed) => {
                    if !is_a_stop(&failed) {
                        for at in these {
                            ended[*at] = Ended::Open(reasons::FAILED.to_string());
                        }
                    }
                    self.note(failed);
                }
            }
        }
        Looks { ended, offered }
    }

    /// Note a part that failed. A stop of the whole run stops every sheet after it too, and is one
    /// failed part.
    pub(crate) fn note(&mut self, failed: FailedPass) {
        let is_same = |known: &FailedPass| {
            (&known.repo, &known.pass, &known.reason)
                == (&failed.repo, &failed.pass, &failed.reason)
        };
        if !(is_a_stop(&failed) && self.failed.iter().any(is_same)) {
            self.failed.push(failed);
        }
    }

    /// Make the confirmed differences rows of the report. Each comes with its place in the
    /// comparison.
    pub(crate) fn add_confirmed<E: Ends>(
        &mut self,
        ends: &E,
        repos: &[Inspected],
        confirmed: Vec<(usize, Confirmed<E::Difference>)>,
        mut offered: Vec<Vec<u32>>,
    ) -> Vec<(E::Difference, camerata_api_types::app_server::ReportRow)> {
        let confirmed = confirmed
            .into_iter()
            .map(|(at, one)| (one, std::mem::take(&mut offered[at])))
            .collect();
        let Added {
            rows,
            already_reported,
        } = rows::add(ends, confirmed, self.findings);
        for (repo, rows) in rows {
            if let Some(repo) = repos.iter().find(|r| r.repo == repo) {
                self.add_rows(&E::STEP, repo, rows);
            }
        }
        already_reported
    }

    /// Add the rows of one repository the way its other rows were: grouped, held to the rule's
    /// severities, checked against the files and counted.
    pub(crate) fn add_rows(&mut self, step: &Step, repo: &Inspected, rows: Vec<Finding>) {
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
        self.ledger.add_rule_rows(&repo.repo, step.rule, rows.len());
        let before = self.findings.len();
        self.findings.append(&mut rows);
        crate::scan_ledger::record_addition_stage(
            self.ledger,
            step.stage,
            before,
            self.findings.len(),
            step.added,
        );
    }
}

/// Whether the run was stopped, by its limit or by an outage, before the call was made.
pub(crate) fn is_a_stop(failed: &FailedPass) -> bool {
    matches!(
        failed.class,
        FailureClass::SpendLimit | FailureClass::OutageStop
    )
}

#[cfg(test)]
pub(crate) mod test_support {
    use crate::ai_audit::UsageMeter;

    /// Note that the run has spent `usd` US dollars.
    pub(crate) fn spend(meter: &UsageMeter, usd: f64) {
        let before = crate::llm::LlmResponse {
            model: "claude-opus-5-5".to_string(),
            backend: "api".to_string(),
            cost_usd: Some(usd),
            input_tokens: Some(1),
            output_tokens: Some(1),
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: String::new(),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        };
        meter.record_stage(crate::stage_telemetry::Stage::Finder, &before);
    }
}
