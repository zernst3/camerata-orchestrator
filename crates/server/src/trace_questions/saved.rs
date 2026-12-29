//! The step by itself, on a finished and saved run: `camerata trace-questions --run <id>`. It shows
//! what the step does with the open questions of a real inspection without a new one, so that its
//! worth can be measured. The saved run is read and not changed.

use std::sync::Arc;

use camerata_rules::RuleSet;
use serde::Serialize;

use super::in_scan::{trace, Line, LineRow};
use super::record::Traced;
use super::{collect, PER_SHEET};
use crate::ai_audit::agent_finder::run::compare::OfRun;
use crate::ai_audit::agent_finder::run::{finder_setup_for_run, with_optional_finder_setup};
use crate::ai_audit::agent_finder::{finder_model_for, FinderChoice};
use crate::ai_audit::UsageMeter;
use crate::cost_cap::RunControls;
use crate::credentials::CredentialStore;
use crate::llm::{Backend, BackendResolution, LlmPort};
use crate::more_ends::Repo;
use crate::onboard::scope::ScanScope;
use crate::onboard::{Finding, ScanReport};
use crate::review_tree::SubgroupAllocator;
use crate::run_store::{self, Liveness, REPORT_FILE};
use crate::two_ends::in_scan::InScan;

/// A saved run, read and ready to be traced.
pub struct Saved {
    findings: Vec<Finding>,
    repos: Vec<(String, Repo)>,
    /// The rules the run was made with. Each row keeps the severity limits of its rule.
    corpus: RuleSet,
    run_dir: std::path::PathBuf,
    questions: usize,
}

/// One question with its answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SavedQuestion {
    pub question: String,
    /// The answer with the places that were found. `None` when nothing was settled.
    pub traced: Option<Traced>,
    /// Why the question is still open, when it is.
    pub still_open: Option<String>,
    pub rows: Vec<LineRow>,
}

/// What a run of the step gave.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SavedAnswers {
    pub model: String,
    pub questions: Vec<SavedQuestion>,
    /// The calls that failed or were not made, each with the reason.
    pub failed: Vec<String>,
    pub calls: u64,
    pub cost_usd: f64,
}

/// Read the run `run_id`. Refused when its code is not as the run left it: an answer about other
/// code says nothing about its findings.
pub async fn load(run_id: &str) -> Result<Saved, String> {
    let record = run_store::read_record(run_id).map_err(|e| e.to_string())?;
    let run_dir = run_store::runs_dir().join(run_id);
    if run_store::liveness_of(&run_dir) == Liveness::Live {
        return Err(format!(
            "run {run_id} is being worked on right now; wait for it to finish"
        ));
    }
    let path = run_dir.join(REPORT_FILE);
    let bytes = tokio::fs::read(&path).await.map_err(|e| {
        format!(
            "run {run_id} has no report that can be read ({}: {e})",
            path.display()
        )
    })?;
    let report: ScanReport = serde_json::from_slice(&bytes)
        .map_err(|e| format!("the report of run {run_id} could not be read: {e}"))?;
    let rules = run_store::rule_snapshot::read_run(run_id).map_err(|e| e.to_string())?;
    let scope = ScanScope::from_patterns(&record.models.scan_exclusions)?;
    let trees_of = record.clone();
    let repos = tokio::task::spawn_blocking(move || {
        let dirs = trees_of.repos.iter();
        let trees: Vec<_> = dirs
            .map(|repo| {
                let tree = run_store::tree_state::tree_state(std::path::Path::new(&repo.dir));
                (repo.name.clone(), tree)
            })
            .collect();
        run_store::check_repo_trees(&trees_of, &trees).map_err(|e| e.to_string())?;
        let repos = trees_of.repos.iter().map(|repo| {
            let dir = std::path::Path::new(&repo.dir);
            let found = crate::onboard::read_local_repo_files(dir, &scope.for_repo(&repo.name))
                .map_err(|e| format!("repository {} could not be read: {e}", repo.name))?;
            Ok((repo.name.clone(), Repo::read(dir, &found)))
        });
        repos.collect::<Result<Vec<_>, String>>()
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(Saved {
        questions: collect(&report.findings).len(),
        findings: report.findings,
        repos,
        corpus: rules.rules,
        run_dir,
    })
}

impl Saved {
    /// How many questions the run left open.
    pub fn questions(&self) -> usize {
        self.questions
    }

    /// What tracing them is expected to cost.
    pub fn estimate_usd(&self, controls: &RunControls) -> f64 {
        let model = finder_model_for(controls);
        let pricing = crate::preflight::agent_finder_pricing(Some(&model));
        let call = camerata_ui_core::scan::AGENT_FINDER_TRACE_CALL.usd(&pricing.prices);
        self.questions.div_ceil(PER_SHEET) as f64 * call
    }

    /// Ask, judge and rate as in an inspection. `llm` is a scripted model in tests.
    pub async fn trace(
        mut self,
        controls: &RunControls,
        backend: &BackendResolution,
        creds: &dyn CredentialStore,
        client_engagement: bool,
        llm: Option<&dyn LlmPort>,
    ) -> Result<SavedAnswers, String> {
        let real_backend = match backend {
            BackendResolution::Api => Backend::Api,
            BackendResolution::Cli => Backend::Cli,
            BackendResolution::Blocked { message } => return Err(message.clone()),
        };
        let controls = RunControls {
            finder: FinderChoice::Agent,
            ..controls.clone()
        };
        let real = llm.is_none().then(|| {
            let ledger = Arc::new(crate::usage_ledger::UsageLedger::new());
            crate::onboard::build_llm(creds, real_backend, Some(ledger))
                .with_session_sink(crate::session_lists::sink_for_run_dir(&self.run_dir))
        });
        let base: &dyn LlmPort = match (llm, &real) {
            (Some(scripted), _) => scripted,
            (None, Some(real)) => real,
            (None, None) => return Err("no model client could be built".to_string()),
        };
        // No store: an answer is not kept, so asking again asks again.
        let control = Arc::new(crate::operator_stop::RunControl::new());
        let model = crate::network_wait::run_model_seam(base, None, control);
        // The rooms and the sessions of the command line backend stand in the folder of the run, so
        // deleting the source of the run deletes them too.
        let setup = finder_setup_for_run(
            &controls,
            false,
            real_backend,
            creds,
            Some(&self.run_dir),
            client_engagement,
        )?;
        let meter = Arc::new(UsageMeter::with_controls(controls.clone()));
        let (mut failed, mut nodes, mut aside) = (Vec::new(), Vec::new(), Vec::new());
        let mut ledger = crate::scan_ledger::ScanLedger::new();
        let mut groups = SubgroupAllocator::new();
        let mut in_scan = InScan {
            run: OfRun {
                llm: model.as_ref(),
                controls: &controls,
                backend,
                meter: &meter,
            },
            corpus: Some(&self.corpus),
            findings: &mut self.findings,
            ledger: &mut ledger,
            failed: &mut failed,
            nodes: &mut nodes,
            groups: &mut groups,
        };
        let step = Box::pin(trace(self.repos, &mut aside, &mut in_scan));
        let lines = with_optional_finder_setup(setup, step).await;
        let used = meter.snapshot();
        Ok(SavedAnswers {
            model: finder_model_for(&controls).to_string(),
            questions: lines.into_iter().map(shown).collect(),
            failed: failed.into_iter().map(|f| f.reason).collect(),
            calls: used.calls,
            cost_usd: used.cost_usd,
        })
    }
}

fn shown(line: Line) -> SavedQuestion {
    let (traced, still_open) = match line.ended {
        Ok(traced) => (Some(traced), None),
        Err(why) => (None, Some(why)),
    };
    SavedQuestion {
        question: line.question,
        traced,
        still_open,
        rows: line.rows,
    }
}

impl SavedAnswers {
    /// The answers as an operator reads them.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for (n, question) in self.questions.iter().enumerate() {
            out.push_str(&format!("{}. {}\n", n + 1, one_line(&question.question)));
            out.push_str(&question.text());
        }
        for reason in &self.failed {
            out.push_str(&format!("Failed: {}\n", one_line(reason)));
        }
        let settled = self.questions.iter().filter(|q| q.traced.is_some()).count();
        out.push_str(&format!(
            "{settled} of {} questions settled by {}, in {} calls for ${:.2}.\n",
            self.questions.len(),
            self.model,
            self.calls,
            self.cost_usd
        ));
        out
    }
}

impl SavedQuestion {
    fn text(&self) -> String {
        use super::record::Outcome;
        let mut out = String::new();
        if let Some(traced) = &self.traced {
            for place in &traced.suppliers {
                out.push_str(&format!(
                    "   supplied {} at {} {}:{}: {}\n",
                    place.from, place.repo, place.path, place.line, place.quote
                ));
                for b in &place.between {
                    let (what, path) = (&b.what, &b.path);
                    out.push_str(&format!(
                        "      behind {what} at {path}:{}: {}\n",
                        b.line, b.quote
                    ));
                }
            }
            if traced.no_supplier_found {
                out.push_str("   no place in the repositories supplies it\n");
            }
            let answer = match traced.outcome {
                Outcome::Fault => "a fault",
                Outcome::NoFault => "no fault",
                Outcome::CannotTell => "the code doesn't tell",
            };
            out.push_str(&format!("   answer: {answer}: {}\n", traced.why));
            if let Some(check) = &traced.check {
                out.push_str(&format!("   to check: {}, at {}\n", check.what, check.how));
                for a in &check.answers {
                    let severity = a.severity.as_deref().unwrap_or("no problem");
                    out.push_str(&format!("      {severity} if {}\n", a.when));
                }
            }
        }
        if let Some(why) = &self.still_open {
            out.push_str(&format!("   still open: {}\n", one_line(why)));
        }
        for row in &self.rows {
            let now = row.now.as_deref().unwrap_or("no problem");
            out.push_str(&format!(
                "   {} {}:{} {}: {} -> {now}\n",
                row.repo, row.path, row.line, row.rule, row.before
            ));
            if let (Some(why), None) = (&row.left, &self.still_open) {
                out.push_str(&format!("      not taken over here: {}\n", one_line(why)));
            }
        }
        out
    }
}

fn one_line(text: &str) -> String {
    crate::two_ends::own_words(text)
}
