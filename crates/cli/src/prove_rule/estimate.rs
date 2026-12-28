//! What one inspection of a proof is estimated to cost.
//!
//! The estimate of `camerata inspect` is far above it. Its finder stage has a fixed part for each
//! piece of a repository (`camerata_ui_core::scan::AGENT_FINDER_POOLED_FIT`), fitted on whole
//! inspections with their full list of rules, and on code of a few hundred lines that part is
//! most of the figure. A proof gives the finder one rule, so its fixed part is measured on
//! kept proofs instead. The estimate of an inspection itself is not touched.

use camerata_rules::RuleSet;
use camerata_server::cost_cap::RunControls;
use camerata_server::llm::ProjectBackend;
use camerata_server::preflight::{agent_finder_estimate_of, agent_finder_pricing, RepoScanFacts};
use camerata_ui_core::scan::{
    AgentFinderEstimate, AgentFinderPricing, FinderTokenPrices, FinderTokens,
};

use crate::inspect_cmd::preflight;

use super::Side;

/// The most tokens of each kind that one inspection of a proof used, over every stage of it,
/// rounded up: 32 inspections of ten rules on the API backend, 2026-12-25. No single inspection
/// used the most of every kind, and part of the tokens went to cheaper models than the finder's,
/// so the estimate is above each of them (`tests_estimate` holds it to 1.3 times the dearest).
const MOST_TOKENS: FinderTokens = FinderTokens {
    input: 45_000.0,
    cache_read: 135_000.0,
    cache_write: 25_000.0,
    output: 18_000.0,
};

/// The counted lines of the largest repository among them. What a repository has beyond that is
/// added at the rate of `camerata inspect` for each line.
const MEASURED_LINES: usize = 255;

/// For each kind of token the highest price among `models`: the kept results do not say which
/// stage used which tokens.
fn dearest(models: &[&str]) -> FinderTokenPrices {
    let mut out = FinderTokenPrices {
        input: 0.0,
        cache_read: 0.0,
        cache_write: 0.0,
        output: 0.0,
    };
    for model in models {
        let of = agent_finder_pricing(Some(model)).prices;
        out.input = out.input.max(of.input);
        out.cache_read = out.cache_read.max(of.cache_read);
        out.cache_write = out.cache_write.max(of.cache_write);
        out.output = out.output.max(of.output);
    }
    out
}

/// One repository: `usual` is the finder's estimate of `camerata inspect` for it. Its part for
/// each piece and for the measured lines is replaced, and all else in it stays.
fn of_a_repository(
    usual: &AgentFinderEstimate,
    finder: &AgentFinderPricing<'_>,
    dearest: &FinderTokenPrices,
) -> f64 {
    let lines: usize = usual.rows.iter().map(|r| r.lines).sum();
    let for_lines = |lines: usize| lines as f64 / 1_000.0 * finder.usd_per_1000_lines();
    let pieces = usual.pieces as f64;
    let replaced = pieces * finder.usd_per_piece() + for_lines(lines);
    let beyond = lines.saturating_sub(usual.pieces * MEASURED_LINES);
    usual.expected_usd - replaced + pieces * MOST_TOKENS.usd(dearest) + for_lines(beyond)
}

/// What one inspection of `side` is estimated to cost.
///
/// The kept proofs ran on the API backend, and without the clone judge. An inspection on Claude
/// Code sends the text of its sessions as well, so there, and for a rule the clone judge answers,
/// the estimate stays the one of `camerata inspect`, which is above it.
pub(super) async fn of_side(
    side: &Side,
    library: &RuleSet,
    controls: &RunControls,
    backend: ProjectBackend,
) -> Result<f64, String> {
    let facts = camerata_server::preflight::gather_scan_facts(
        &side.sources,
        &side.selected,
        Some(library),
        &controls.scope,
    )
    .await;
    if let Some(bad) = facts.iter().find(|f| f.read_error.is_some()) {
        return Err(format!(
            "could not read {}: {}",
            bad.repo,
            bad.read_error.as_deref().unwrap_or("unknown error")
        ));
    }
    let ids: Vec<&str> = side.selected.iter().map(|r| r.id.as_str()).collect();
    let clone_judge =
        camerata_server::cost_cap::models_the_run_will_use(None, None, false, &ids, controls)
            .iter()
            .any(|(roles, _)| roles.contains("the clone judge"));
    if backend == ProjectBackend::Cli || clone_judge {
        return of_an_inspection(&facts, controls, backend, clone_judge);
    }
    let finder = camerata_server::ai_audit::agent_finder::finder_model_for(controls);
    let rule_fit = controls.rule_fit_model_for();
    let fix = fix_model(controls);
    let dearest = dearest(&[&finder, &rule_fit, &fix]);
    let pricing = agent_finder_pricing(Some(&finder));
    let compares = controls.compares().for_code(&facts);
    Ok(facts
        .iter()
        .map(|repo| agent_finder_estimate_of(repo, None, Some(&finder), compares))
        .map(|usual| of_a_repository(&usual, &pricing, &dearest))
        .sum())
}

fn fix_model(controls: &RunControls) -> String {
    camerata_server::ai_audit::resolve_audit_model(controls.fix_model_for(None, None))
}

/// The estimate of `camerata inspect` for the same code and rule.
fn of_an_inspection(
    facts: &[RepoScanFacts],
    controls: &RunControls,
    backend: ProjectBackend,
    clone_judge: bool,
) -> Result<f64, String> {
    let model = camerata_server::ai_audit::resolve_audit_model(None);
    let inputs = preflight::PreflightInputs {
        backend,
        batch: false,
        fix_model: Some(fix_model(controls)),
        clone_judge_model: clone_judge.then(|| controls.clone_judge_model_for()),
        calibration_model: camerata_server::ai_audit::resolve_calibration_model(None, &model),
        // The group review and the duplicate check are priced although a proof leaves them out:
        // the figure is then never below what an inspection costs.
        group_review_model: controls.group_review_model_for(),
        rule_fit_model: controls.rule_fit_model_for(),
        duplicate_check_model: controls.dup_check_model_for(),
        model,
        repos: facts,
        incremental: false,
        cap_usd: None,
        exact: None,
        terse_output: controls.efficiency.terse_output,
        consensus: false,
        efforts: camerata_api_types::limits::StageEfforts::default(),
        compares: controls.compares(),
    };
    let finder = camerata_server::ai_audit::agent_finder::finder_model_for(controls);
    preflight::build_agent_finder(&inputs, None, &finder)
        .estimate_usd
        .ok_or_else(|| {
            "refusing to run: the cost of an inspection cannot be estimated with these models"
                .to_string()
        })
}

#[cfg(test)]
#[path = "tests_estimate.rs"]
mod tests_estimate;
