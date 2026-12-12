//! The pre-flight cost estimate `camerata inspect` prints BEFORE its first model call, and the
//! app shows before Start (through [`crate::run_plan`]). Moved here from the command line crate
//! so both paths word it from one place.
//!
//! The arithmetic is `camerata_ui_core::scan::estimate_audit_cost`, the estimator the cockpit
//! shows; this module only feeds it the facts the scan will actually use
//! ([`crate::preflight`]) and words the result. It is an ESTIMATE and says so, with
//! its basis, because a number shown before a spend decision that reads like a quote is worse
//! than none.

use crate::llm::ProjectBackend;
use crate::preflight::{ExactSample, RepoScanFacts};
use camerata_ui_core::scan::{
    estimate_run_cost_by_repo, human_tokens, PricedModel, RepoEstimate, RunFlags, RunModels,
    RunRepoInput,
};

/// Everything the wording needs.
pub struct PreflightInputs<'a> {
    pub backend: ProjectBackend,
    pub batch: bool,
    /// The resolved audit model and calibration model ids.
    pub model: String,
    /// Stage 1, the per-site first reviewer.
    pub calibration_model: String,
    /// Stage 2, the group reviewer. Priced in the figure.
    pub group_review_model: String,
    /// The model the fix stage will call (`None` when it does not run). Priced in the figure.
    pub fix_model: Option<String>,
    /// The clone judge's model, when a clone rule is selected (`None` otherwise). Priced too.
    pub clone_judge_model: Option<String>,
    pub repos: &'a [RepoScanFacts],
    /// A previous scan's cache will be tried (the estimate prices a full scan; a rerun costs less).
    pub incremental: bool,
    pub cap_usd: Option<f64>,
    /// The exact size of one scan pass, when the API backend could count it.
    pub exact: Option<ExactSample>,
    /// The `terse_output` measure is on: the full detail of each surviving finding is written by
    /// a separate step after the scan, which the estimate then includes.
    pub terse_output: bool,
    /// The three-pass consensus option is on: the whole AI audit runs
    /// `crate::consensus::CONSENSUS_PASSES` times.
    pub consensus: bool,
}

/// The wording, and the number the batch spend-cap gate is given.
pub struct Preflight {
    pub text: String,
    /// The estimated dollars for the whole run; `None` when a model is unpriced.
    pub estimate_usd: Option<f64>,
}

fn price_of(model: &str) -> Option<(f64, f64)> {
    crate::llm::models()
        .into_iter()
        .find(|m| m.id == model)
        .map(|m| (m.price_in, m.price_out))
}

pub fn build(inputs: &PreflightInputs<'_>) -> Preflight {
    use std::fmt::Write as _;
    let mode = if inputs.batch { "batch" } else { "parallel" };
    let backend = match inputs.backend {
        ProjectBackend::Api => "api",
        ProjectBackend::Cli => "cli",
    };
    let code_chars: usize = inputs.repos.iter().map(|r| r.code_chars).sum();
    let files: usize = inputs.repos.iter().map(|r| r.files.len()).sum();
    let rules: usize = inputs
        .repos
        .iter()
        .map(|r| r.semantic.len())
        .max()
        .unwrap_or(0);
    let multi: usize = inputs
        .repos
        .iter()
        .map(|r| r.multi_option_rules)
        .max()
        .unwrap_or(0);

    let prices = price_of(&inputs.model).zip(price_of(&inputs.calibration_model));
    // One estimate per repo, summed: the scan reads and chunks each repo on its own. A repo
    // that could not be read counts nothing and is named in the output instead. The rule router
    // splits each repo into groups (the rules of one scope share one file subset), and each
    // group has its own rule batches, so the pass count follows the group count.
    let est_inputs: Vec<RunRepoInput> = inputs
        .repos
        .iter()
        .filter(|r| r.read_error.is_none())
        .map(|r| RunRepoInput {
            repo: r.repo.clone(),
            code_chars: r.code_chars,
            files: r.files.len(),
            selected: r.semantic.len(),
            multi_option_selected: r.multi_option_rules,
            routing_groups: crate::scan_routing::plan_routes(
                &crate::scan_routing::rules_from_pairs(&r.semantic),
                &r.files,
                true,
            )
            .groups
            .len()
            .max(1),
        })
        .collect();
    // Consensus runs the whole AI audit several times over the same inputs.
    let runs = if inputs.consensus {
        crate::consensus::CONSENSUS_PASSES
    } else {
        1
    };
    // The fix stage's model and the clone judge's, when the run uses them. A model with no list
    // price leaves its stage out of the figure (the figure says when a price is missing).
    let fix_price = inputs
        .fix_model
        .as_deref()
        .and_then(|id| price_of(id).map(|(price_in, price_out)| (id, price_in, price_out)));
    let judge_price = inputs
        .clone_judge_model
        .as_deref()
        .and_then(|id| price_of(id).map(|(price_in, price_out)| (id, price_in, price_out)));
    // The group reviewer (stage 2) is a model call the run makes on its own model; a model with no
    // list price leaves it out of the figure, which the figure then says.
    let group_review_price = price_of(&inputs.group_review_model)
        .map(|(price_in, price_out)| (inputs.group_review_model.as_str(), price_in, price_out));
    let estimate = prices.map(|((a_in, a_out), (c_in, c_out))| {
        let piece = |id, price_in, price_out| PricedModel {
            id,
            price_in,
            price_out,
        };
        let models = RunModels {
            scan: piece(inputs.model.as_str(), a_in, a_out),
            calibration: piece(inputs.calibration_model.as_str(), c_in, c_out),
            group_review: group_review_price.map(|(id, i, o)| piece(id, i, o)),
            fix: fix_price.map(|(id, i, o)| piece(id, i, o)),
            clone_judge: judge_price.map(|(id, i, o)| piece(id, i, o)),
        };
        let e = estimate_run_cost_by_repo(
            &est_inputs,
            mode,
            &models,
            RunFlags {
                deep: false,
                backend: inputs.backend,
                terse_output: inputs.terse_output,
            },
        );
        let rows: Vec<RepoEstimate> = e
            .rows
            .into_iter()
            .map(|r| RepoEstimate {
                tokens: r.tokens * runs as u64,
                dollars: r.dollars * runs as f64,
                passes: r.passes * runs,
                ceiling_usd: r.ceiling_usd * runs as f64,
                ..r
            })
            .collect();
        (
            e.tokens * runs as u64,
            e.dollars * runs as f64,
            e.passes * runs,
            rows,
            e.ceiling_usd * runs as f64,
        )
    });

    let mut out = String::new();
    writeln!(
        out,
        "== PRE-FLIGHT ESTIMATE (printed before any model call; an estimate, not a quote) =="
    )
    .ok();
    match estimate {
        Some((tokens, dollars, passes, _, ceiling)) => {
            writeln!(
                out,
                "  estimated cost: about ${dollars:.2} ({} tokens over about {passes} model calls)",
                human_tokens(tokens)
            )
            .ok();
            if ceiling_is_above(dollars, ceiling) {
                writeln!(
                    out,
                    "  at most ${ceiling:.2} if the scan reports sites at the highest rate seen and the \
                     detail step needs every repeat round on every finding (the usual run pays \
                     for its first round only)"
                )
                .ok();
            }
        }
        None => {
            writeln!(
                out,
                "  estimated cost: unavailable (no list price is known for model {} / {})",
                inputs.model, inputs.calibration_model
            )
            .ok();
        }
    }
    writeln!(
        out,
        "  basis: {code_chars} characters of code in {files} file(s), {rules} rule(s) checked by the \
         model ({multi} with alternatives), audit model {}, calibration model {}, group review model {}, \
         {mode} mode, {backend} backend; characters-per-token heuristic with prompt-cache pricing modeled",
        inputs.model, inputs.calibration_model, inputs.group_review_model
    )
    .ok();
    if group_review_price.is_none() {
        writeln!(
            out,
            "  the group review model {} has no known list price, so the group review is NOT in \
             this figure",
            inputs.group_review_model
        )
        .ok();
    }
    if inputs.repos.len() > 1 {
        writeln!(out, "  per repo:").ok();
        for repo in inputs.repos {
            match (&repo.read_error, estimate.as_ref()) {
                (Some(why), _) => {
                    writeln!(
                        out,
                        "    {}: could not be read ({why}); it is NOT in this estimate",
                        repo.repo
                    )
                    .ok();
                }
                (None, Some((_, _, _, rows, _))) => {
                    if let Some(row) = rows.iter().find(|r| r.repo == repo.repo) {
                        writeln!(
                            out,
                            "    {}: {} characters of code in {} file(s), {} rule(s), about ${:.2} ({} model calls)",
                            repo.repo,
                            repo.code_chars,
                            repo.files.len(),
                            repo.semantic.len(),
                            row.dollars,
                            row.passes
                        )
                        .ok();
                    }
                }
                (None, None) => {
                    writeln!(
                        out,
                        "    {}: {} characters of code in {} file(s), {} rule(s)",
                        repo.repo,
                        repo.code_chars,
                        repo.files.len(),
                        repo.semantic.len()
                    )
                    .ok();
                }
            }
        }
    }
    if inputs.terse_output {
        writeln!(
            out,
            "  includes the detail regeneration step (an upper bound); rule routing by declared scope is not modeled, so a scan that skips rules costs less"
        )
        .ok();
    }
    match (&inputs.exact, inputs.backend) {
        (Some(exact), _) => {
            writeln!(
                out,
                "  exact: one scan pass is {} input tokens (counted by the API, not billed); the scan makes \
                 about {} such passes",
                exact.input_tokens, exact.passes
            )
            .ok();
        }
        (None, ProjectBackend::Api) => {
            writeln!(
                out,
                "  exact: the API token count of one scan pass was unavailable; the heuristic above stands alone"
            )
            .ok();
        }
        (None, ProjectBackend::Cli) => {
            writeln!(
                out,
                "  exact: not available on the cli backend (token counts come from the API)"
            )
            .ok();
        }
    }
    if inputs.consensus {
        writeln!(
            out,
            "  consensus: on. The AI audit runs {} times and keeps what {} runs agree on; the \
             figures above include every run.",
            crate::consensus::CONSENSUS_PASSES,
            crate::consensus::CONSENSUS_QUORUM
        )
        .ok();
    }
    if inputs.incremental {
        writeln!(
            out,
            "  note: a previous scan's cache exists; unchanged files reuse its findings, so this run can cost less"
        )
        .ok();
    }
    match inputs.cap_usd {
        Some(cap) => {
            writeln!(
                out,
                "  spend limit: ${cap:.2}. The run stops between passes once actual spend reaches it \
                 and says what was not run; passes already started finish, so it can end about one \
                 pass over the limit."
            )
            .ok();
            if let Some((_, dollars, _, _, ceiling)) = estimate {
                if dollars > cap {
                    writeln!(
                        out,
                        "  WARNING: the estimate is above the spend limit, so this run is expected to stop \
                         before it finishes and its export will be marked incomplete."
                    )
                    .ok();
                } else if ceiling > cap {
                    writeln!(
                        out,
                        "  note: the worst case (${ceiling:.2}) is above the spend limit. The run is \
                         expected to stay under it; if the detail step needs its repeat rounds, the \
                         run stops at the limit and says what was not run."
                    )
                    .ok();
                }
            }
            if inputs.batch {
                writeln!(
                    out,
                    "  batch mode: a submitted batch cannot be cancelled cheaply, so the limit is checked \
                     BEFORE submitting, against the estimate and the exact input size."
                )
                .ok();
            }
        }
        None => {
            writeln!(out, "  spend limit: none (set one with --max-cost-usd)").ok();
        }
    }
    Preflight {
        text: out,
        estimate_usd: estimate.map(|(_, d, _, _, _)| d),
    }
}

/// The pre-flight text when the finder is the agent finder (`--finder agent`). The finder stage is
/// priced by the formula of the agent finder's design (section 7), not by scan passes, so the
/// figure is the stage's alone: the group review and the fix stage are priced as in [`build`] and
/// are not in it. `build` is unchanged for the engine finder. `force_pieces` is the internal
/// `--finder-force-pieces` value. `inspect_cmd.rs` prints this text whenever the run's finder is
/// the agent finder (the default), and `build` otherwise.
///
/// `finder_model` is the model the run's finder uses (`agent_finder::finder_model_for`); the
/// figure is priced for it (`preflight::agent_finder_pricing`).
pub fn build_agent_finder(
    inputs: &PreflightInputs<'_>,
    force_pieces: Option<usize>,
    finder_model: &str,
) -> Preflight {
    use camerata_ui_core::scan::{
        agent_finder_table_lines, sum_agent_finder, AGENT_FINDER_HIGH_FACTOR,
        AGENT_FINDER_LOW_FACTOR,
    };
    use std::fmt::Write as _;
    let mut out = String::new();
    writeln!(
        out,
        "== PRE-FLIGHT ESTIMATE (printed before any model call; an estimate, not a quote) =="
    )
    .ok();
    let per_repo: Vec<(
        &RepoScanFacts,
        Option<camerata_ui_core::scan::AgentFinderEstimate>,
    )> = inputs
        .repos
        .iter()
        .map(|r| {
            let e = r.read_error.is_none().then(|| {
                crate::preflight::agent_finder_estimate(r, force_pieces, Some(finder_model))
            });
            (r, e)
        })
        .collect();
    let parts: Vec<_> = per_repo.iter().filter_map(|(_, e)| e.clone()).collect();
    let total = sum_agent_finder(&parts);
    writeln!(
        out,
        "  finder: agent. Estimated cost of the finder stage only: about ${:.2}, most likely between ${:.2} and ${:.2} (the group review and the fix stage are extra and are not in this figure)",
        total.expected_usd, total.low_usd, total.high_usd
    )
    .ok();
    let pricing = crate::preflight::agent_finder_pricing(Some(finder_model));
    // A model with no known prices has no fit of its own either: one sentence says both, in the
    // app's words (#614).
    let priced = if pricing.model.is_none() {
        camerata_ui_core::scan::inspection_run::agent_unpriced_line(finder_model)
            .trim_end_matches('.')
            .to_string()
    } else {
        format!("It is priced for {finder_model} at its API prices, from the tokens recorded inspections used")
    };
    writeln!(
        out,
        "  the range is {AGENT_FINDER_LOW_FACTOR} to {AGENT_FINDER_HIGH_FACTOR} times the figure. {priced}"
    )
    .ok();
    if pricing.less_certain() && pricing.model.is_some() {
        let line = camerata_ui_core::scan::inspection_run::AGENT_ESTIMATE_LESS_CERTAIN
            .trim_end_matches('.');
        writeln!(out, "  l{}", line.strip_prefix('L').unwrap_or(line)).ok();
    }
    writeln!(out, "  pieces:").ok();
    for line in agent_finder_table_lines(&total) {
        writeln!(out, "    {line}").ok();
    }
    writeln!(
        out,
        "  {} piece(s) and {} joints call(s) in all",
        total.pieces, total.joints_calls
    )
    .ok();
    writeln!(
        out,
        "  the finder stage is not batched: each piece is a live conversation, so --batch does not apply to it"
    )
    .ok();
    writeln!(
        out,
        "  this figure is the finder stage only; the group review and the fix stage are not in it"
    )
    .ok();
    if inputs.repos.len() > 1 {
        writeln!(out, "  per repo:").ok();
        for (repo, est) in &per_repo {
            match est {
                Some(e) => {
                    writeln!(
                        out,
                        "    {}: {} piece(s), about ${:.2}",
                        repo.repo, e.pieces, e.expected_usd
                    )
                    .ok();
                }
                None => {
                    writeln!(
                        out,
                        "    {}: could not be read ({}); it is NOT in this estimate",
                        repo.repo,
                        repo.read_error.as_deref().unwrap_or("unknown")
                    )
                    .ok();
                }
            }
        }
    }
    match inputs.cap_usd {
        Some(cap) => {
            writeln!(out, "  spend limit: ${cap:.2}").ok();
            if total.expected_usd > cap {
                writeln!(
                    out,
                    "  WARNING: the estimate is above the spend limit, so this run is expected to stop before it finishes and its export will be marked incomplete."
                )
                .ok();
            } else if total.high_usd > cap {
                writeln!(
                    out,
                    "  note: the high end (${:.2}) is above the spend limit",
                    total.high_usd
                )
                .ok();
            }
        }
        None => {
            writeln!(out, "  spend limit: none (set one with --max-cost-usd)").ok();
        }
    }
    Preflight {
        text: out,
        estimate_usd: (!parts.is_empty()).then_some(total.expected_usd),
    }
}

/// The cost checkpoint's plan for an agent finder run: the cost of one piece, from the finder's
/// own estimate, and the joints calls that follow the pieces. The estimate prices the finder stage
/// only, so the later stages (group review, fix) have no figure yet. `None` when no piece is
/// planned. Only the one producer, [`crate::preflight::checkpoint_plan_for_run`], calls it (#635):
/// `camerata inspect`, `--plan-only` and the app's fresh run all get their plan there, so the
/// plan's spend-limit check runs on the real run's own figures. Crate-private so nothing new builds
/// the plan inline.
pub(crate) fn agent_finder_checkpoint_plan(
    repos: &[RepoScanFacts],
    force_pieces: Option<usize>,
    finder_model: &str,
) -> Option<crate::cost_checkpoint::CheckpointPlan> {
    let parts: Vec<_> = repos
        .iter()
        .map(|r| crate::preflight::agent_finder_estimate(r, force_pieces, Some(finder_model)))
        .collect();
    let total = camerata_ui_core::scan::sum_agent_finder(&parts);
    if total.pieces == 0 {
        return None;
    }
    let joints =
        total.joints_calls as f64 * camerata_ui_core::scan::AGENT_FINDER_USD_PER_JOINTS_CALL;
    Some(crate::cost_checkpoint::CheckpointPlan {
        pieces: total.pieces,
        per_piece_usd: ((total.expected_usd - joints) / total.pieces as f64).max(0.0),
        joints_usd: joints,
        ..crate::cost_checkpoint::CheckpointPlan::default()
    })
}

/// Whether the ceiling is worth a line of its own: more than a cent above the expected figure.
fn ceiling_is_above(expected: f64, ceiling: f64) -> bool {
    ceiling - expected > 0.005
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(chars: usize, rules: usize) -> RepoScanFacts {
        RepoScanFacts {
            repo: "acme/api".into(),
            // About as many files as real code of this size has (the saved runs average 740
            // characters a file); the estimate's sites follow the file count.
            files: (0..(chars / 740).max(1))
                .map(|i| (format!("f{i}.rs"), "x".repeat(chars / (chars / 740).max(1))))
                .collect(),
            code_chars: chars,
            semantic: (0..rules)
                .map(|i| (format!("R-{i}"), "do it".to_string()))
                .collect(),
            multi_option_rules: 2,
            read_error: None,
            over_limit: Vec::new(),
            generated_files: 0,
            generated_lines: 0,
            generated_paths: Vec::new(),
            not_inspected_paths: Vec::new(),
            unrecognized_paths: Vec::new(),
            general_rules_only: Vec::new(),
            matched_patterns: Vec::new(),
        }
    }

    fn named(name: &str, chars: usize, rules: usize) -> RepoScanFacts {
        RepoScanFacts {
            repo: name.into(),
            ..repo(chars, rules)
        }
    }

    fn inputs<'a>(repos: &'a [RepoScanFacts], cap: Option<f64>) -> PreflightInputs<'a> {
        PreflightInputs {
            backend: ProjectBackend::Api,
            batch: false,
            model: "claude-sonnet-5".into(),
            calibration_model: "claude-sonnet-5".into(),
            group_review_model: "claude-sonnet-5".into(),
            fix_model: None,
            clone_judge_model: None,
            repos,
            incremental: false,
            cap_usd: cap,
            exact: None,
            terse_output: false,
            consensus: false,
        }
    }

    /// The operator reads the expected cost; the ceiling (every regeneration round on every
    /// finding) is shown beside it as "at most". The spend-limit WARNING is about the expected
    /// cost; a limit between the two gets a note about the worst case instead, and the number the
    /// batch gate is given is the expected one.
    #[test]
    fn the_preflight_shows_the_expected_cost_with_the_ceiling_beside_it() {
        let repos = [repo(400_000, 30)];
        let mut on = inputs(&repos, None);
        on.terse_output = true;
        let p = build(&on);
        assert!(p.text.contains("at most $"), "{}", p.text);
        let expected = p.estimate_usd.unwrap();

        let mut between = inputs(&repos, Some(expected + 1.0));
        between.terse_output = true;
        let p = build(&between);
        assert!(
            !p.text
                .contains("WARNING: the estimate is above the spend limit"),
            "{}",
            p.text
        );
        assert!(p.text.contains("worst case"), "{}", p.text);
        assert_eq!(
            p.estimate_usd.unwrap(),
            expected,
            "the gate's figure is the expected cost"
        );

        // With the stage off the ceiling is still above the figure: it is quoted on the highest
        // site rate seen as well as on the repeat rounds, so the "at most" line stays.
        let p = build(&inputs(&repos, None));
        assert!(p.text.contains("at most $"), "{}", p.text);
    }

    #[test]
    fn consensus_triples_the_estimate_and_says_so() {
        let repos = [repo(400_000, 30)];
        let single = build(&inputs(&repos, None));
        let mut on = inputs(&repos, None);
        on.consensus = true;
        let triple = build(&on);
        let (one, three) = (single.estimate_usd.unwrap(), triple.estimate_usd.unwrap());
        assert!((three - 3.0 * one).abs() < 1e-9, "{one} x3 != {three}");
        assert!(triple.text.contains("consensus: on"), "{}", triple.text);
        assert!(!single.text.contains("consensus"), "{}", single.text);
    }

    #[test]
    fn it_states_an_estimate_with_its_basis_and_no_em_dash() {
        let repos = [repo(400_000, 30)];
        let p = build(&inputs(&repos, None));
        assert!(p.estimate_usd.is_some_and(|d| d > 0.0), "{}", p.text);
        assert!(p.text.contains("PRE-FLIGHT ESTIMATE"));
        assert!(p.text.contains("an estimate, not a quote"));
        assert!(p.text.contains("400000 characters of code"), "{}", p.text);
        assert!(p.text.contains("30 rule(s)") && p.text.contains("2 with alternatives"));
        assert!(p.text.contains("spend limit: none"));
        assert!(
            !p.text.contains('\u{2014}'),
            "no em-dashes in user-facing text"
        );
    }

    #[test]
    fn the_exact_count_is_shown_when_the_api_gave_one_and_its_absence_is_stated() {
        let repos = [repo(1_000, 3)];
        let mut with = inputs(&repos, None);
        with.exact = Some(ExactSample {
            input_tokens: 41_203,
            passes: 7,
        });
        let text = build(&with).text;
        assert!(
            text.contains("41203 input tokens") && text.contains("about 7 such passes"),
            "{text}"
        );

        let without = build(&inputs(&repos, None)).text;
        assert!(without.contains("was unavailable"), "{without}");

        let mut cli = inputs(&repos, None);
        cli.backend = ProjectBackend::Cli;
        assert!(build(&cli)
            .text
            .contains("not available on the cli backend"));
    }

    #[test]
    fn a_cap_below_the_estimate_warns_and_the_bound_is_stated() {
        let repos = [repo(400_000, 30)];
        let p = build(&inputs(&repos, Some(0.01)));
        assert!(p.text.contains("spend limit: $0.01"), "{}", p.text);
        assert!(p.text.contains("about one pass over the limit"));
        assert!(p.text.contains("WARNING"), "{}", p.text);
        let roomy = build(&inputs(&repos, Some(10_000.0))).text;
        assert!(!roomy.contains("WARNING"), "{roomy}");
    }

    #[test]
    fn an_unpriced_model_says_so_instead_of_printing_zero() {
        let repos = [repo(1_000, 3)];
        let mut unpriced = inputs(&repos, None);
        unpriced.model = "some-unlisted-model".into();
        let p = build(&unpriced);
        assert!(p.estimate_usd.is_none());
        assert!(p.text.contains("unavailable (no list price"), "{}", p.text);
    }

    /// Rank 4: with `terse_output` on the estimate (and so the hint the batch spend-limit gate
    /// is given) includes the detail-regeneration step; with it off it does not.
    #[test]
    fn the_estimate_includes_detail_regeneration_only_with_terse_output_on() {
        let repos = [repo(400_000, 30)];
        let off = build(&inputs(&repos, None));
        let mut on_inputs = inputs(&repos, None);
        on_inputs.terse_output = true;
        let on = build(&on_inputs);
        let (off_usd, on_usd) = (off.estimate_usd.unwrap(), on.estimate_usd.unwrap());
        assert!(on_usd > off_usd, "on {on_usd} must exceed off {off_usd}");
        assert!(on.text.contains("detail regeneration"), "{}", on.text);
        assert!(!off.text.contains("detail regeneration"), "{}", off.text);
        assert!(
            !on.text.contains('\u{2014}'),
            "no em-dashes in user-facing text"
        );
    }

    #[test]
    fn batch_mode_explains_the_check_happens_before_submitting() {
        let repos = [repo(1_000, 3)];
        let mut batch = inputs(&repos, Some(5.0));
        batch.batch = true;
        assert!(build(&batch).text.contains("cannot be cancelled cheaply"));
    }

    /// M1: a project of several repos is priced per repo (each is read and chunked on its
    /// own), with one row per repo whose dollars add up to the headline figure.
    #[test]
    fn several_repos_get_one_row_each_and_the_rows_sum_to_the_estimate() {
        let repos = [
            named("acme/api", 360_000, 10),
            named("acme/web", 360_000, 10),
            named("acme/jobs", 20_000, 10),
        ];
        let p = build(&inputs(&repos, None));
        assert!(p.text.contains("per repo:"), "{}", p.text);
        for name in ["acme/api", "acme/web", "acme/jobs"] {
            assert!(p.text.contains(&format!("    {name}: ")), "{}", p.text);
        }
        let row_total: f64 = p
            .text
            .lines()
            .filter(|l| l.starts_with("    acme/"))
            .map(|l| {
                let after = l.split("about $").nth(1).expect("a dollar figure");
                after.split(' ').next().unwrap().parse::<f64>().unwrap()
            })
            .sum();
        let total = p.estimate_usd.unwrap();
        assert!(
            (row_total - total).abs() < 0.02,
            "rows {row_total} vs {total}"
        );
        // And it is more than pricing the same code as one stream.
        let merged = [named("acme/all", 740_000, 10)];
        assert!(total > build(&inputs(&merged, None)).estimate_usd.unwrap());
    }

    #[test]
    fn a_single_repo_prints_no_per_repo_block() {
        let repos = [repo(1_000, 3)];
        assert!(!build(&inputs(&repos, None)).text.contains("per repo:"));
    }

    /// M1: an unreadable repo is named in the estimate, counts nothing, and never reads as free.
    #[test]
    fn an_unreadable_repo_is_named_and_left_out_of_the_total() {
        let mut gone = named("acme/gone", 0, 0);
        gone.read_error = Some("no such folder".into());
        let repos = [named("acme/api", 360_000, 10), gone];
        let p = build(&inputs(&repos, None));
        assert!(
            p.text.contains(
                "acme/gone: could not be read (no such folder); it is NOT in this estimate"
            ),
            "{}",
            p.text
        );
        let alone = [named("acme/api", 360_000, 10)];
        let (with, without) = (
            p.estimate_usd.unwrap(),
            build(&inputs(&alone, None)).estimate_usd.unwrap(),
        );
        assert!((with - without).abs() < 1e-9, "{with} vs {without}");
    }

    /// The group reviewer's default model prices at the registry's Fable 5.2 rates, $8 in and $40
    /// out per million tokens, and the group review part of the figure is 0.8 of what the same run
    /// costs on Fable 5.1 ($10 / $50).
    #[test]
    fn the_group_review_is_priced_at_fable_5_2_rates() {
        assert_eq!(price_of("claude-fable-5-2"), Some((8.0, 40.0)));
        assert_eq!(price_of("claude-fable-5-1"), Some((10.0, 50.0)));
        let repos = [repo(26_544, 152)];
        let estimate_with = |group_review: &str| {
            let mut i = inputs(&repos, None);
            i.model = "claude-sonnet-5-5".into();
            i.calibration_model = "claude-sonnet-5-5".into();
            i.group_review_model = group_review.into();
            build(&i).estimate_usd.unwrap()
        };
        let left_out = estimate_with("some-model-without-a-price");
        let on_5_1 = estimate_with("claude-fable-5-1") - left_out;
        let on_5_2 = estimate_with("claude-fable-5-2") - left_out;
        assert!(on_5_2 > 0.0, "the group review is in the figure");
        assert!(
            (on_5_2 - 0.8 * on_5_1).abs() < 1e-9,
            "{on_5_2} vs 0.8 x {on_5_1}"
        );
    }

    /// A13: the figure counts both reviewers, each on its own model. The group reviewer is priced
    /// at its model (Fable 5.2 is dearer than Sonnet), shows in the basis, and is left out, with
    /// a line saying so, when its model has no list price.
    #[test]
    fn the_group_review_stage_is_priced_at_its_own_model_and_named_in_the_basis() {
        let repos = [repo(26_544, 152)];
        let mut cheap = inputs(&repos, None);
        cheap.model = "claude-sonnet-5-5".into();
        cheap.calibration_model = "claude-sonnet-5-5".into();
        cheap.group_review_model = "claude-sonnet-5-5".into();
        let cheap_p = build(&cheap);
        let mut dear = inputs(&repos, None);
        dear.model = "claude-sonnet-5-5".into();
        dear.calibration_model = "claude-sonnet-5-5".into();
        dear.group_review_model = "claude-fable-5-2".into();
        let dear_p = build(&dear);
        assert!(
            dear_p.estimate_usd.unwrap() > cheap_p.estimate_usd.unwrap() + 0.01,
            "stage 2 is priced at its own model: {:?} vs {:?}",
            cheap_p.estimate_usd,
            dear_p.estimate_usd
        );
        assert!(
            dear_p.text.contains("group review model claude-fable-5-2"),
            "{}",
            dear_p.text
        );
        // Both stage models are named.
        assert!(dear_p.text.contains("calibration model claude-sonnet-5-5"));

        // No list price: left out of the figure, and the figure says so.
        let mut unpriced = dear;
        unpriced.group_review_model = "some-model-without-a-price".into();
        let un = build(&unpriced);
        assert!(
            un.text.contains("group review is NOT in this figure"),
            "{}",
            un.text
        );
        assert!(
            (un.estimate_usd.unwrap() - cheap_p.estimate_usd.unwrap()).abs() < 0.01
                || un.estimate_usd.unwrap() < dear_p.estimate_usd.unwrap(),
            "the unpriced stage adds nothing"
        );
    }

    /// The figure counts what the run does: the fix stage (on its own model) and the clone judge
    /// are priced when the run uses them, and left out when it does not.
    #[test]
    fn the_fix_stage_and_the_clone_judge_are_in_the_figure_when_the_run_uses_them() {
        let repos = [repo(26_544, 152)];
        let mut bare = inputs(&repos, None);
        bare.model = "claude-sonnet-5-5".into();
        bare.calibration_model = "claude-sonnet-5-5".into();
        bare.terse_output = true;
        let without = build(&bare).estimate_usd.unwrap();

        let mut full = inputs(&repos, None);
        full.model = "claude-sonnet-5-5".into();
        full.calibration_model = "claude-sonnet-5-5".into();
        full.terse_output = true;
        full.fix_model = Some("claude-haiku-5-5".into());
        full.clone_judge_model = Some("claude-haiku-4-5-20251001".into());
        let with = build(&full).estimate_usd.unwrap();
        assert!(
            with > without + 0.03,
            "fix and judge are priced: {without} -> {with}"
        );
        // A fix model with no list price is left out of the figure, not guessed at.
        full.fix_model = Some("some-model-without-a-price".into());
        full.clone_judge_model = None;
        let unpriced = build(&full).estimate_usd.unwrap();
        assert!((unpriced - without).abs() < 1e-9, "{unpriced} vs {without}");
    }

    /// A repository of `files` files and `chars` characters, as the pre-flight reads it.
    fn with_files(files: usize, chars: usize, rules: usize) -> RepoScanFacts {
        RepoScanFacts {
            files: (0..files)
                .map(|i| (format!("f{i}.rs"), "x".repeat(chars / files)))
                .collect(),
            ..repo(chars, rules)
        }
    }

    /// The cli figure follows the files the scan reads (the sites stage 1 calibrates follow them),
    /// where two repositories of one code size used to be quoted the same; so does the API figure
    /// (the site count is the scan's, not the transport's).
    #[test]
    fn both_backends_estimates_follow_the_files() {
        let few = [with_files(20, 26_544, 152)];
        let many = [with_files(60, 26_544, 152)];
        let cli = |repos| {
            let mut i = inputs(repos, None);
            i.backend = ProjectBackend::Cli;
            build(&i).estimate_usd.unwrap()
        };
        assert!(cli(&few) < cli(&many), "{} vs {}", cli(&few), cli(&many));
        let api = |repos| build(&inputs(repos, None)).estimate_usd.unwrap();
        assert!(api(&few) < api(&many), "{} vs {}", api(&few), api(&many));
    }

    /// A repo of `n` files of `lines` lines each, so the planner cuts it by size.
    fn code_repo(name: &str, n: usize, lines: usize) -> RepoScanFacts {
        let files: Vec<(String, String)> = (0..n)
            .map(|i| {
                (
                    format!("src/m{i:03}/f.rs"),
                    (0..lines).map(|l| format!("let v{l} = {l};\n")).collect(),
                )
            })
            .collect();
        RepoScanFacts {
            repo: name.into(),
            code_chars: files.iter().map(|(_, t)| t.len()).sum(),
            files,
            semantic: Vec::new(),
            multi_option_rules: 0,
            read_error: None,
            over_limit: Vec::new(),
            generated_files: 0,
            generated_lines: 0,
            generated_paths: Vec::new(),
            not_inspected_paths: Vec::new(),
            unrecognized_paths: Vec::new(),
            general_rules_only: Vec::new(),
            matched_patterns: Vec::new(),
        }
    }

    #[test]
    fn the_agent_text_prices_two_pieces_by_the_formula_and_shows_the_table() {
        // About 400,000 bytes: two pieces at the 240,000 byte target.
        let repos = [code_repo("acme/api", 8, 3_000)];
        let p = build_agent_finder(&inputs(&repos, None), None, FINDER);
        let pieces = crate::preflight::agent_finder_pieces(&repos[0], None);
        eprintln!("{}", p.text);
        assert_eq!(pieces.len(), 2, "{}", p.text);
        let lines: usize = pieces.iter().map(|(_, n)| n).sum();
        let pricing = crate::preflight::agent_finder_pricing(Some(FINDER));
        let want = lines as f64 / 1000.0 * pricing.usd_per_1000_lines()
            + 2.0 * pricing.usd_per_piece()
            + camerata_ui_core::scan::AGENT_FINDER_USD_PER_JOINTS_CALL;
        assert!(
            (p.estimate_usd.unwrap() - want).abs() < 1e-9,
            "{} vs {want}",
            p.text
        );
        assert!(p.text.contains("finder: agent"), "{}", p.text);
        // The headline figure says in plain words what it covers.
        let headline = p
            .text
            .lines()
            .find(|l| l.contains("finder: agent"))
            .expect("a headline");
        assert!(
            headline.contains("finder stage only") && headline.contains("group review"),
            "{headline}"
        );
        assert!(p.text.contains("0.6 to 1.8 times"), "{}", p.text);
        assert!(
            p.text.contains("unit")
                && p.text.contains("pieces")
                && p.text.contains("files")
                && p.text.contains("lines"),
            "{}",
            p.text
        );
        assert!(p.text.contains("acme/api"), "{}", p.text);
        assert!(p.text.contains("not batched"), "{}", p.text);
        assert!(
            !p.text.contains('\u{2014}') && !p.text.contains('\u{2013}'),
            "{}",
            p.text
        );
    }

    /// A repo whose files carry blank lines and whitespace-only lines, as real code does.
    fn spaced_repo(name: &str) -> RepoScanFacts {
        // Per file: 3 counted lines, 2 blank and 1 whitespace-only line, so 6 lines in all.
        let text = "let a = 1;\n\n  \nlet b = 2;\n\nlet c = 3;\n";
        let files: Vec<(String, String)> = (0..4)
            .map(|i| (format!("src/m{i:03}/f.rs"), text.to_string()))
            .collect();
        RepoScanFacts {
            code_chars: files.iter().map(|(_, t)| t.len()).sum(),
            files,
            ..code_repo(name, 0, 0)
        }
    }

    /// The estimate and the per-piece spend ceiling size a piece on the same counted lines (a
    /// non-blank line, `onboard::count::counted_lines`), blank lines left out of both.
    #[test]
    fn the_estimate_and_the_ceiling_size_every_piece_on_counted_lines() {
        let repo = spaced_repo("acme/api");
        let table = crate::preflight::agent_finder_pieces(&repo, None);
        let estimate_lines: usize = table.iter().map(|(_, n)| n).sum();
        assert_eq!(
            estimate_lines,
            4 * 3,
            "the estimate's lines are counted lines"
        );
        let selected = [crate::scan_routing::AuditRule::new("ARCH-ONE-1", "do it")];
        let mut corpus = camerata_rules::RuleSet::default();
        corpus.push(camerata_rules::bare_rule("ARCH-ONE-1", "universal"));
        let figures = crate::ai_audit::agent_finder::run::piece_figures(
            &repo.repo,
            &repo.files,
            &selected,
            &corpus,
            None,
            false,
            false,
            "claude-opus-5-5",
        );
        assert_eq!(figures.len(), table.len());
        for (fig, (piece, n)) in figures.iter().zip(&table) {
            assert_eq!(fig.unit, piece.unit);
            assert_eq!(
                fig.lines, *n,
                "the ceiling's lines for a piece are never more than the estimate's"
            );
        }
    }

    #[test]
    fn a_one_piece_repository_prices_no_joints_call() {
        let repos = [code_repo("acme/api", 2, 100)];
        let p = build_agent_finder(&inputs(&repos, None), None, FINDER);
        let lines: usize = crate::preflight::agent_finder_pieces(&repos[0], None)
            .iter()
            .map(|(_, n)| n)
            .sum();
        let want = crate::preflight::agent_finder_pricing(Some(FINDER)).piece_usd(lines);
        assert!((p.estimate_usd.unwrap() - want).abs() < 1e-9, "{}", p.text);
        assert!(p.text.contains("0 joints call"), "{}", p.text);
    }

    #[test]
    fn the_table_pieces_are_the_pieces_the_planner_returns_for_the_same_files() {
        use crate::ai_audit::agent_finder::pieces::{plan_pieces, units_for, TARGET_BYTES};
        let repos = [code_repo("acme/api", 8, 3_000)];
        // Plain synthetic code: redaction changes nothing in it.
        let files = repos[0].files.clone();
        let planned = plan_pieces(&units_for("acme/api", &files), &files, TARGET_BYTES, None);
        let table = crate::preflight::agent_finder_pieces(&repos[0], None);
        assert_eq!(
            planned.iter().map(|p| p.files.clone()).collect::<Vec<_>>(),
            table
                .iter()
                .map(|(p, _)| p.files.clone())
                .collect::<Vec<_>>()
        );
        let forced = crate::preflight::agent_finder_pieces(&repos[0], Some(4));
        assert!(forced.len() >= 4);
    }

    #[test]
    fn the_engine_text_is_unchanged_and_has_no_agent_lines() {
        let repos = [repo(400_000, 30)];
        let p = build(&inputs(&repos, None));
        for word in ["finder: agent", "joints", "pieces:", "not batched"] {
            assert!(!p.text.contains(word), "{word} in {}", p.text);
        }
    }

    #[test]
    fn an_unreadable_repo_is_named_and_left_out_of_the_agent_figure() {
        let mut gone = code_repo("acme/gone", 1, 10);
        gone.read_error = Some("no such folder".into());
        let repos = [code_repo("acme/api", 2, 100), gone];
        let p = build_agent_finder(&inputs(&repos, None), None, FINDER);
        assert!(
            p.text
                .contains("acme/gone: could not be read (no such folder)"),
            "{}",
            p.text
        );
    }

    #[test]
    fn the_cockpit_wire_carries_the_same_figures_as_the_command_line() {
        let repos = [code_repo("acme/api", 8, 3_000)];
        let wire =
            crate::preflight::repo_sizes(&["acme/api".to_string()], &repos, &[], Some(FINDER));
        let figures = wire[0]
            .agent_finder
            .clone()
            .expect("figures for a readable repo");
        let p = build_agent_finder(&inputs(&repos, None), None, FINDER);
        assert!((figures.expected_usd - p.estimate_usd.unwrap()).abs() < 1e-9);
        assert_eq!(figures.pieces, 2);
        assert!((figures.low_usd - figures.expected_usd * 0.6).abs() < 1e-9);
        assert!(
            figures.less_certain,
            "the default finder model has no fit of its own"
        );
    }

    /// The default finder model, which the command line prices the agent finder for when no
    /// `--finder-model` is given.
    const FINDER: &str = crate::ai_audit::agent_finder::DEFAULT_FINDER_MODEL;

    /// GitHub #693, #715: the command line names the model the figure is priced for and, for a
    /// model with no token fit of its own, says the figure is less certain. A model with its own
    /// fit prints no such line, and the two models' figures differ.
    #[test]
    fn the_agent_text_names_the_finder_model_and_says_when_it_is_less_certain() {
        let repos = [code_repo("acme/api", 8, 3_000)];
        let pooled = build_agent_finder(&inputs(&repos, None), None, FINDER);
        assert!(
            pooled
                .text
                .contains(&format!("priced for {FINDER} at its API prices")),
            "{}",
            pooled.text
        );
        assert!(
            pooled.text.contains(
                "less certain for this model: few recorded inspections used it, so the figure is fitted on the recorded inspections of every model"
            ),
            "{}",
            pooled.text
        );
        let (own_model, _) = camerata_ui_core::scan::AGENT_FINDER_MODEL_FITS[0];
        let own = build_agent_finder(&inputs(&repos, None), None, own_model);
        assert!(!own.text.contains("less certain"), "{}", own.text);
        assert!(
            (own.estimate_usd.unwrap() - pooled.estimate_usd.unwrap()).abs() > 0.01,
            "each model is priced at its own prices"
        );
    }

    /// #614: for a model with no known prices the command line says, in one sentence and in the
    /// app's words (the Finder model, the recorded inspections), whose prices and which fit the
    /// figure uses. It said the default finder model's prices, then "priced at its rates".
    #[test]
    fn the_agent_text_for_a_model_with_no_known_prices_is_one_sentence_that_names_the_prices_used()
    {
        let repos = [code_repo("acme/api", 8, 3_000)];
        let unpriced = build_agent_finder(&inputs(&repos, None), None, "acme-unpriced-model");
        let line = unpriced
            .text
            .lines()
            .find(|l| l.contains("times the figure"))
            .expect("the pricing line");
        assert!(
            line.ends_with(
                "times the figure. No prices are known for acme-unpriced-model and few recorded \
                 inspections used it, so this figure is less certain: it is fitted on the recorded \
                 inspections of every model and priced at the default Finder model's API prices"
            ),
            "{line}"
        );
        assert!(
            !unpriced.text.contains("its rates") && !unpriced.text.contains("shared figures"),
            "{}",
            unpriced.text
        );
        assert!(
            !unpriced.text.contains("less certain for this model"),
            "the one sentence already says it: {}",
            unpriced.text
        );
        assert!(
            !unpriced.text.contains("recorded runs"),
            "{}",
            unpriced.text
        );
        // Priced at the default Finder model's prices, so the figure is the default's pooled one.
        let default = build_agent_finder(&inputs(&repos, None), None, FINDER);
        assert!(
            (unpriced.estimate_usd.unwrap() - default.estimate_usd.unwrap()).abs() < 1e-9,
            "the default Finder model's prices"
        );
    }
}
