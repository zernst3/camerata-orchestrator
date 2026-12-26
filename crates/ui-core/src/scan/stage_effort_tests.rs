//! #866: the run estimate prices each stage's effort setting. A stage raised above its default
//! costs more, and only that stage does; a stage at its default is priced as before.

use camerata_api_types::limits::{InspectionStage, StageEfforts};

use super::stage_effort::{extra_thinking_tokens_per_call, PRICED_STAGES};
use super::*;

fn priced(id: &str, price_in: f64, price_out: f64) -> PricedModel<'_> {
    PricedModel {
        id,
        price_in,
        price_out,
    }
}

fn models() -> RunModels<'static> {
    RunModels {
        scan: priced("claude-sonnet-5-5", 3.0, 15.0),
        calibration: priced("claude-sonnet-5-5", 3.0, 15.0),
        group_review: Some(priced("claude-sonnet-5-5", 3.0, 15.0)),
        rule_fit: Some(priced("claude-sonnet-5-5", 3.0, 15.0)),
        duplicate_check: Some(priced("claude-sonnet-5-5", 3.0, 15.0)),
        fix: Some(priced("claude-haiku-5-5", 1.0, 5.0)),
        clone_judge: None,
    }
}

/// A repo every priced stage has work in: rules with alternatives, files with sites and the detail
/// step on.
fn repo() -> RunRepoInput {
    RunRepoInput {
        repo: "acme/api".to_string(),
        code_chars: 400_000,
        files: 120,
        selected: 40,
        multi_option_selected: 12,
        routing_groups: 3,
    }
}

fn flags(efforts: RunEfforts) -> RunFlags {
    RunFlags {
        deep: false,
        backend: ProjectBackend::Api,
        terse_output: true,
        efforts,
    }
}

/// The dollars of `stage` in a stage split.
fn dollars_of(d: &RunStageDollars, stage: InspectionStage) -> f64 {
    match stage {
        InspectionStage::ScanPass => d.scan,
        InspectionStage::Alternatives => d.alternatives,
        InspectionStage::DetailRegeneration => d.detail,
        InspectionStage::Calibration => d.calibration,
        InspectionStage::GroupReview => d.group_review,
        InspectionStage::FixGeneration => d.fix,
        InspectionStage::RuleFit => d.rule_fit,
    }
}

/// `RunEfforts::default()` with `stage` at `effort`.
fn with(stage: InspectionStage, effort: &'static str) -> RunEfforts {
    let mut e = RunEfforts::default();
    match stage {
        InspectionStage::ScanPass => e.scan = effort,
        InspectionStage::Alternatives => e.alternatives = effort,
        InspectionStage::DetailRegeneration => e.detail = effort,
        InspectionStage::Calibration => e.calibration = effort,
        InspectionStage::GroupReview => e.group_review = effort,
        InspectionStage::FixGeneration => e.fix = effort,
        InspectionStage::RuleFit => e.rule_fit = effort,
    }
    e
}

/// The effort one step above `stage`'s default.
fn raised(stage: InspectionStage) -> &'static str {
    match stage.default_effort() {
        "low" => "medium",
        "medium" => "high",
        _ => "xhigh",
    }
}

#[test]
fn the_default_efforts_are_the_stages_own_and_the_settings_defaults() {
    assert_eq!(
        RunEfforts::default(),
        RunEfforts::of(&StageEfforts::default())
    );
    for stage in PRICED_STAGES {
        assert_eq!(RunEfforts::default().get(stage), stage.default_effort());
        assert_eq!(RunEfforts::default().extra_tokens_per_call(stage), 0.0);
    }
    assert!(RunEfforts::default().raised().is_empty());
}

/// The acceptance test of #866: a higher effort raises the estimate for that stage, and only for
/// that stage.
#[test]
fn a_higher_effort_raises_the_estimate_for_that_stage_only() {
    let base =
        estimate_run_stage_dollars(&repo(), "parallel", &models(), flags(RunEfforts::default()));
    for stage in PRICED_STAGES {
        let effort = raised(stage);
        let up =
            estimate_run_stage_dollars(&repo(), "parallel", &models(), flags(with(stage, effort)));
        assert!(
            dollars_of(&up, stage) > dollars_of(&base, stage),
            "{} at {effort}: {} is not above {}",
            stage.label(),
            dollars_of(&up, stage),
            dollars_of(&base, stage)
        );
        for other in PRICED_STAGES.into_iter().filter(|s| *s != stage) {
            assert_eq!(
                dollars_of(&up, other),
                dollars_of(&base, other),
                "raising {} changed {}",
                stage.label(),
                other.label()
            );
        }
        assert_eq!(up.deep, base.deep);
        assert_eq!(up.clone_judge, base.clone_judge);
        assert_eq!(up.duplicate_check, base.duplicate_check);
        assert!(up.total() > base.total());
    }
}

/// The figure the pre-flight prints and the ceiling beside it both rise, and so do the tokens.
#[test]
fn a_higher_effort_raises_the_expected_figure_the_ceiling_and_the_tokens() {
    let base = estimate_run_cost_bounds(&repo(), "batch", &models(), flags(RunEfforts::default()));
    let up = estimate_run_cost_bounds(
        &repo(),
        "batch",
        &models(),
        flags(with(InspectionStage::GroupReview, "high")),
    );
    assert!(up.expected.0 > base.expected.0, "tokens");
    assert!(up.expected.1 > base.expected.1, "expected dollars");
    assert!(up.ceiling_usd > base.ceiling_usd, "ceiling");
    assert_eq!(
        up.expected.2, base.expected.2,
        "the calls are the same calls"
    );
}

/// A stage set below its default keeps its default's figure: the measured output cannot be split
/// into thinking and text, so the estimate errs high, never low.
#[test]
fn a_lower_effort_keeps_the_default_figure() {
    let base =
        estimate_run_stage_dollars(&repo(), "parallel", &models(), flags(RunEfforts::default()));
    let down = estimate_run_stage_dollars(
        &repo(),
        "parallel",
        &models(),
        flags(with(InspectionStage::ScanPass, "low")),
    );
    assert_eq!(down, base);
}

/// More effort never costs less, for every stage's default, and an effort nobody knows is priced
/// as high as the highest.
#[test]
fn the_extra_thinking_rises_with_the_effort() {
    let levels = camerata_api_types::limits::EFFORT_LEVELS;
    for default in ["low", "medium", "high"] {
        let extras: Vec<f64> = levels
            .iter()
            .map(|e| extra_thinking_tokens_per_call(e, default))
            .collect();
        assert!(
            extras.windows(2).all(|w| w[1] >= w[0]),
            "{default}: {extras:?}"
        );
        let above: Vec<&f64> = levels
            .iter()
            .zip(&extras)
            .filter(|(e, _)| {
                levels.iter().position(|l| l == *e) > levels.iter().position(|l| *l == default)
            })
            .map(|(_, x)| x)
            .collect();
        assert!(above.iter().all(|x| **x > 0.0), "{default}: {extras:?}");
        assert!(
            extra_thinking_tokens_per_call("acme-unknown", default) >= *extras.last().unwrap(),
            "{default}"
        );
    }
    // Medium to high adds the difference of the two allowances the request caps use.
    assert_eq!(
        extra_thinking_tokens_per_call("high", "medium"),
        f64::from(thinking_allowance_tokens("high") - thinking_allowance_tokens("medium"))
    );
}

#[test]
fn the_raised_stages_are_named_in_the_settings_words() {
    let mut e = with(InspectionStage::Calibration, "high");
    e.fix = "medium";
    assert_eq!(e.raised(), ["Calibration at high", "Fix writing at medium"]);
}

/// The fix model resolution the server reports for the estimate follows the same `fix_on_haiku`
/// setting and resolver the run uses: on, it is Haiku; off, the calibration model, else the scan
/// model; an explicit fix model wins either way, and a blank explicit setting counts as unset.
#[test]
fn fix_model_follows_the_fix_on_haiku_setting() {
    use camerata_api_types::efficiency::EfficiencyConfig;
    use camerata_api_types::project::FIX_STAGE_HAIKU_MODEL;

    use super::stage_effort::fix_model_for_estimate;

    let on = EfficiencyConfig::from_env_value(None).unwrap().fix_on_haiku;
    let off = EfficiencyConfig::from_env_value(Some("fix_on_haiku=off"))
        .unwrap()
        .fix_on_haiku;
    assert!(on, "the measure is on by default");
    assert!(!off, "the setting turns it off");

    let scan = Some("claude-sonnet-5-5");
    let calibration = Some("claude-opus-5-5");
    assert_eq!(
        fix_model_for_estimate(None, on, scan, calibration),
        Some(FIX_STAGE_HAIKU_MODEL)
    );
    assert_eq!(
        fix_model_for_estimate(None, off, scan, calibration),
        calibration
    );
    assert_eq!(fix_model_for_estimate(None, off, scan, None), scan);
    assert_eq!(
        fix_model_for_estimate(Some("claude-sonnet-5-5"), on, scan, calibration),
        scan
    );
    assert_eq!(
        fix_model_for_estimate(Some("  "), off, scan, calibration),
        calibration
    );
}

/// #891 with #866: the Agent finder's later stages are the run estimate's own group review and fix
/// figures, at API prices and at each stage's effort; a stage with no priced model is `None`.
#[test]
fn the_agent_finders_later_stages_are_the_run_estimates_own_at_their_effort() {
    let base = agent_later_stages(&repo(), "parallel", &models(), flags(RunEfforts::default()));
    let (gr, fix) = (base.group_review, base.fix);
    let mut no_detail = flags(RunEfforts::default());
    no_detail.terse_output = false;
    let d = estimate_run_stage_dollars(&repo(), "parallel", &models(), no_detail);
    assert_eq!(gr, Some(d.group_review));
    assert_eq!(fix, Some(d.fix));
    assert!(gr.unwrap() > 0.0 && fix.unwrap() > 0.0);

    let up = agent_later_stages(
        &repo(),
        "parallel",
        &models(),
        flags(with(InspectionStage::GroupReview, "high")),
    );
    let (gr_up, fix_same) = (up.group_review, up.fix);
    assert!(gr_up.unwrap() > gr.unwrap());
    assert_eq!(fix_same, fix);

    let mut unpriced = models();
    unpriced.group_review = None;
    let left = agent_later_stages(&repo(), "parallel", &unpriced, flags(RunEfforts::default()));
    let (none, fix_still) = (left.group_review, left.fix);
    assert_eq!(none, None, "never free");
    assert_eq!(fix_still, fix);
}

/// The rule fit judge and the duplicate check are priced from the assumed problems, at their
/// own models, and leave the figure when their model is unpriced.
#[test]
fn the_rule_fit_judge_and_the_duplicate_check_are_priced_from_the_assumed_problems() {
    let base =
        estimate_run_stage_dollars(&repo(), "parallel", &models(), flags(RunEfforts::default()));
    assert!(base.rule_fit > 0.0 && base.duplicate_check > 0.0);
    let bigger = RunRepoInput {
        files: 240,
        ..repo()
    };
    let more =
        estimate_run_stage_dollars(&bigger, "parallel", &models(), flags(RunEfforts::default()));
    assert!(
        more.rule_fit > base.rule_fit,
        "{} vs {}",
        more.rule_fit,
        base.rule_fit
    );
    assert!(
        more.duplicate_check > base.duplicate_check,
        "{} vs {}",
        more.duplicate_check,
        base.duplicate_check
    );
    let mut unpriced = models();
    unpriced.rule_fit = None;
    unpriced.duplicate_check = None;
    let none =
        estimate_run_stage_dollars(&repo(), "parallel", &unpriced, flags(RunEfforts::default()));
    assert_eq!((none.rule_fit, none.duplicate_check), (0.0, 0.0));
    assert!(none.total() < base.total());
}

/// The duplicate check is priced by what recorded runs needed: a call for about ten problems, of
/// about 4,000 input and 250 output tokens, and the ceiling by the highest figures of any run.
#[test]
fn the_duplicate_check_is_priced_by_what_recorded_runs_needed() {
    let m = models();
    let dup = m.duplicate_check.unwrap();
    let problems = estimated_sites(&repo(), "parallel", ProjectBackend::Api);
    let d = estimate_run_stage_dollars(&repo(), "parallel", &m, flags(RunEfforts::default()));
    let want = DUPLICATE_CHECK_FIT.calls(problems) as f64
        * (DUPLICATE_CHECK_FIT.input_tokens_per_call * dup.price_in
            + DUPLICATE_CHECK_FIT.output_tokens_per_call * dup.price_out)
        / 1_000_000.0;
    assert!(
        (d.duplicate_check - want).abs() < 1e-9,
        "{} vs {want} for {problems} assumed problems",
        d.duplicate_check
    );
}

/// The recorded runs the fit was made from, as calls, input and output tokens of the duplicate check
/// and the batches of the fix stage (up to 25 problems each): of the runs together, the figure is
/// not under what they cost and not over twice of it; no single run cost more than the high figure.
#[test]
fn the_duplicate_check_fit_holds_for_the_recorded_runs() {
    const RUNS: [(usize, f64, f64, usize); 21] = [
        (17, 56_894.0, 3_197.0, 7),
        (15, 48_293.0, 2_666.0, 6),
        (26, 134_696.0, 8_570.0, 10),
        (11, 36_207.0, 2_217.0, 6),
        (32, 109_592.0, 6_189.0, 14),
        (23, 73_397.0, 4_797.0, 10),
        (47, 203_520.0, 12_882.0, 21),
        (19, 60_252.0, 2_905.0, 7),
        (10, 31_260.0, 1_657.0, 6),
        (14, 45_440.0, 2_480.0, 7),
        (30, 163_892.0, 10_603.0, 16),
        (16, 41_883.0, 2_129.0, 6),
        (10, 32_084.0, 1_674.0, 5),
        (9, 25_478.0, 1_970.0, 5),
        (14, 80_586.0, 5_556.0, 9),
        (8, 20_469.0, 1_090.0, 4),
        (18, 64_689.0, 3_576.0, 7),
        (26, 99_545.0, 5_536.0, 8),
        (31, 202_013.0, 13_503.0, 12),
        (18, 64_126.0, 4_709.0, 7),
        (22, 71_228.0, 4_354.0, 14),
    ];
    let dup = models().duplicate_check.unwrap();
    let dollars = |tin: f64, tout: f64| (tin * dup.price_in + tout * dup.price_out) / 1_000_000.0;
    let priced = |fit: &DuplicateCheckFit, batches: usize| {
        let calls = fit.calls(batches * 25) as f64;
        dollars(
            calls * fit.input_tokens_per_call,
            calls * fit.output_tokens_per_call,
        )
    };
    let mut paid = 0.0;
    let mut quoted = 0.0;
    for (calls, tin, tout, batches) in RUNS {
        let cost = dollars(tin, tout);
        paid += cost;
        quoted += priced(&DUPLICATE_CHECK_FIT, batches);
        assert!(
            cost <= priced(&DUPLICATE_CHECK_FIT_HIGH, batches),
            "{calls} calls cost {cost}"
        );
    }
    assert!((paid..=2.0 * paid).contains(&quoted), "{quoted} for {paid}");
}
