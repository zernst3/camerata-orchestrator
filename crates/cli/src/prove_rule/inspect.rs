//! One inspection of one side of a case: the stages of `camerata inspect` that decide which
//! problems are reported and under which rule, with the selection narrowed to one rule.
//!
//! Left out on purpose: the automatic checks (the AI has to find the fault itself), the dependency
//! check, the group review and the duplicate check (they order rows and report none), every stored
//! answer, the export and everything that would list the run as an inspection.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use camerata_server::ai_audit::agent_finder::run::{
    finder_setup_for_run, with_optional_finder_setup,
};
use camerata_server::ai_audit::ScanMode;
use camerata_server::cost_cap::RunControls;
use camerata_server::credentials::CredentialStore;
use camerata_server::llm::{Backend, BackendResolution, LlmPort};
use camerata_server::onboard::{ScanReport, SelectedRule};
use camerata_server::run_store::RunStore;

use super::record::{Side, Usage};

/// What every inspection of a command shares.
pub struct Setup<'a> {
    pub backend: BackendResolution,
    pub creds: &'a dyn CredentialStore,
    /// A scripted model instead of the real one (tests).
    pub llm: Option<&'a dyn LlmPort>,
    pub client_engagement: bool,
}

/// What one inspection reads.
pub struct Subject<'a> {
    /// Each repository's name and its folder.
    pub sources: &'a [(String, PathBuf)],
    pub selected: &'a [SelectedRule],
    pub library: &'a camerata_rules::RuleSet,
    /// The spend limit of this inspection.
    pub controls: RunControls,
    /// The saved run that keeps the list of its Claude Code sessions, on that backend.
    pub store: Option<&'a Arc<RunStore>>,
}

/// Run one inspection to its final rows.
pub async fn inspect(setup: &Setup<'_>, subject: Subject<'_>) -> Result<ScanReport, String> {
    let backend = match &setup.backend {
        BackendResolution::Api => Backend::Api,
        BackendResolution::Cli => Backend::Cli,
        BackendResolution::Blocked { message } => return Err(message.clone()),
    };
    let sessions = camerata_server::session_lists::sink_for_run(subject.store.map(|s| s.as_ref()));
    let real = setup.llm.is_none().then(|| {
        camerata_server::onboard::build_llm(
            setup.creds,
            backend,
            Some(Arc::new(camerata_server::usage_ledger::UsageLedger::new())),
        )
        .with_session_sink(sessions.clone())
    });
    let base: &dyn LlmPort = match (setup.llm, real.as_ref()) {
        (Some(scripted), _) => scripted,
        (None, Some(real)) => real,
        (None, None) => return Err("no model client could be built".to_string()),
    };
    // No store: a proof journals no reply, so no later run can answer from it.
    let model = camerata_server::network_wait::run_model_seam(
        base,
        None,
        Arc::new(camerata_server::operator_stop::RunControl::new()),
    );
    let finder = finder_setup_for_run(
        &subject.controls,
        false,
        backend,
        setup.creds,
        subject.store.map(|s| s.dir()),
        setup.client_engagement,
    )?;
    let no_options: HashMap<String, String> = HashMap::new();
    let audit = Box::pin(camerata_server::onboard::audit_repos_with_llm_controlled(
        model.as_ref(),
        subject.sources,
        subject.selected,
        Vec::new(),
        None,
        None,
        ScanMode::Parallel,
        false,
        None,
        None,
        None, // no earlier inspection's answers
        false,
        true,
        true,
        false, // the automatic checks
        setup.backend.clone(),
        Some(subject.library),
        &no_options,
        subject.controls.clone(),
    ));
    let (mut report, _manifest) = with_optional_finder_setup(finder, audit).await;
    camerata_server::report_export::apply_evidence_gate(&mut report);
    camerata_server::severity_bounds::apply_scan_severity_bounds(
        &mut report.findings,
        Some(subject.library),
    );
    Box::pin(
        camerata_server::rule_fit::judge::fit_invented_rules_in_scan(
            &mut report,
            model.as_ref(),
            &subject.controls,
            Some(subject.library),
            subject.selected,
            backend == Backend::Cli,
            false,
            None,
            None,
        ),
    )
    .await;
    Ok(report)
}

/// What an inspection used. One that reports no usage has an unknown cost.
fn usage_of(report: &ScanReport) -> Usage {
    match &report.actual_usage {
        Some(u) => Usage {
            inspections: 1,
            input_tokens: u.input_tokens,
            output_tokens: u.output_tokens,
            cache_read_tokens: u.cache_read_input_tokens,
            cache_write_tokens: u.cache_creation_input_tokens,
            cost_usd: u.cost_usd,
            cost_complete: u.cost_complete,
        },
        None => Usage {
            inspections: 1,
            ..Usage::default()
        },
    }
}

/// How the finder read the rule in this inspection, from the coverage it recorded, with its usage.
pub fn side_of(name: &str, selected: &[SelectedRule], report: &ScanReport) -> Side {
    Side {
        side: name.to_string(),
        parts: report
            .ledger
            .finder_coverage()
            .iter()
            .map(|r| (r.repo.clone(), r.pieces.len()))
            .collect(),
        only_rule: selected.len() == 1,
        usage: usage_of(report),
    }
}
