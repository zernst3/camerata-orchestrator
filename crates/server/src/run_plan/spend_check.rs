//! #1202: the pre-flight's spend check and the spend limit it suggests, from one place.
//!
//! The check is the run's own: the checkpoint plan the pre-flight fills is handed to a meter under
//! the controls, and the meter's stage and piece checks decide, in the order a real run makes them
//! (the clone judge's stage boundary, then the finder's first piece). [`first_pause`] runs them
//! for the operator's limit and [`minimum_limit_usd`] runs the same checks under a probe limit
//! small enough to stop at every one, then reads the limit each stop advises. A limit at or above
//! that figure passes every check, so the suggestion is built on it and is never refused.

use std::sync::{Arc, Mutex};

use crate::ai_audit::UsageMeter;
use crate::cost_cap::RunControls;
use crate::cost_checkpoint::{CheckpointSink, CostCheckpoint};
use crate::preflight::full_scan::LIMIT_FACTOR;

/// The limit the probe runs under: one cent, the smallest figure a limit field takes and above
/// the zero a meter treats as already reached. A projection of a cent or less stops no check
/// under it, and then every limit passes.
const PROBE_LIMIT_USD: f64 = 0.01;

/// The plain sentence that says what the suggested limit is, shown under the projection so a
/// suggestion beside a different projected figure is not a puzzle.
pub const SUGGESTION_NOTE: &str = "half again as much as the larger of the projected cost and the \
     lowest limit this check accepts, rounded up to the cent and never under one cent";

/// One of the checks a real run makes before its first piece.
#[derive(Clone, Copy)]
enum Check {
    /// The clone judge's stage boundary (it comes before the finder when a clone rule is
    /// selected).
    Judge,
    /// The finder's first piece.
    FirstPiece,
}

/// A check that stopped. The checkpoint it published says why; a stop with none to name still
/// refuses, in fewer words (`None`).
pub(super) struct Pause(pub Option<CostCheckpoint>);

/// Whether `check` stops under `controls`, and the checkpoint it published when it does.
fn pause_of(controls: &RunControls, check: Check, first_repo: &str) -> Option<Pause> {
    let paused: Arc<Mutex<Option<CostCheckpoint>>> = Arc::new(Mutex::new(None));
    let slot = paused.clone();
    let mut controls = controls.clone();
    controls.checkpoint.run_folder = None;
    controls.checkpoint.sink = CheckpointSink::new(move |cp| {
        slot.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_or_insert_with(|| cp.clone());
    });
    let meter = UsageMeter::with_controls(controls);
    let stops = match check {
        Check::Judge => {
            meter.stage_blocked_unless_stored(first_repo, crate::ai_audit::STAGE_CLONE_JUDGE, false)
        }
        Check::FirstPiece => meter.projection_stops_piece(),
    };
    if !stops {
        return None;
    }
    let found = paused
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    Some(Pause(found))
}

/// The checks a run makes, in its order.
fn checks(judge_selected: bool) -> Vec<Check> {
    let mut all = Vec::new();
    if judge_selected {
        all.push(Check::Judge);
    }
    all.push(Check::FirstPiece);
    all
}

/// The first pause a real run would stop at under `controls` (the operator's own limit), or
/// `None` when it goes on.
pub(super) fn first_pause(
    controls: &RunControls,
    judge_selected: bool,
    first_repo: &str,
) -> Option<Pause> {
    checks(judge_selected)
        .into_iter()
        .find_map(|check| pause_of(controls, check, first_repo))
}

/// The lowest spend limit every check passes: the largest limit any check advises on its stop,
/// each rounded up to the cent (`CostCheckpoint::resume_limit_usd`, the figure the refusal
/// prints). `None` when no check stops even at the probe limit.
pub(super) fn minimum_limit_usd(
    controls: &RunControls,
    judge_selected: bool,
    first_repo: &str,
) -> Option<f64> {
    let mut probe = controls.clone();
    probe.max_cost_usd = Some(PROBE_LIMIT_USD);
    checks(judge_selected)
        .into_iter()
        .filter_map(|check| pause_of(&probe, check, first_repo))
        .filter_map(|pause| pause.0)
        .map(|cp| cp.resume_limit_usd())
        .reduce(f64::max)
}

/// The least a spend limit can be: a client start refuses a limit of zero.
const LEAST_LIMIT_USD: f64 = 0.01;

/// The spend limit the pre-flight suggests, in dollars, rounded up to the cent. `None` when the
/// run has no projected cost to suggest from.
///
/// It is the run's own figures only: [`LIMIT_FACTOR`] times the larger of the projected cost the
/// pre-flight shows and the lowest limit its own check accepts (`minimum`), so it is never under
/// either. It is never under one cent. The full-scan estimate's figure is on another basis (the
/// earlier engine's) and is not part of it.
#[must_use]
pub fn suggested_limit_usd(projected: Option<f64>, minimum: Option<f64>) -> Option<f64> {
    let projected = projected?;
    let own = projected.max(minimum.unwrap_or(0.0)) * LIMIT_FACTOR;
    Some(camerata_api_types::cost_checkpoint::ceil_cents(
        own.max(LEAST_LIMIT_USD),
    ))
}

/// What a limit the check accepts and that is under the suggested one means. The projection is an
/// estimate: the first part that costs more than expected takes the run over a limit that only just
/// covers it, and the run then pauses right after its start.
pub(super) fn little_room(limit: f64, suggested: f64) -> Option<String> {
    (limit < suggested).then(|| {
        format!(
            "WARNING: the spend limit of ${limit:.2} is accepted but leaves little room. The \
             projected cost is an estimate and the run can cost more. It then pauses before it \
             goes over the limit, which can be soon after the start. What is finished by then is \
             kept. The suggested limit is ${suggested:.2}."
        )
    })
}

/// Why no limit is suggested, when the models the run will use include one with no list price:
/// what its calls cost cannot be counted, so no limit can be enforced and a limit typed in is
/// refused. The text is the clause that follows "none, because" (the plan text and the panel
/// both say it that way). `None` when every model is priced. `models` is `(roles, model)` as the
/// run's own check reads them.
#[must_use]
pub fn unpriced_reason(models: &[(String, String)]) -> Option<String> {
    let unpriced: Vec<String> = models
        .iter()
        .filter(|(_, model)| !crate::llm::is_priced(model))
        .map(|(roles, model)| format!("{model} (used for {roles})"))
        .collect();
    if unpriced.is_empty() {
        return None;
    }
    Some(format!(
        "{} {} no list price, so what its calls cost cannot be counted against a limit.",
        unpriced.join(" and "),
        if unpriced.len() == 1 { "has" } else { "have" }
    ))
}

/// Said (after "none, because") when a run has no projected cost to suggest from.
pub const NO_PROJECTION_REASON: &str = "this run has no projected cost to suggest from.";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cost_checkpoint::over_limit;

    /// Projections that round at the half cent or sit just either side of one, whole ones, tiny ones
    /// and large ones.
    const PROJECTIONS: [f64; 14] = [
        0.0, 0.004, 0.005, 0.0051, 1.625, 1.6249999, 1.6250001, 2.345, 2.385, 4.12, 99.995,
        100.005, 318.2, 1234.5678,
    ];

    /// What the check advises for a run stopped at `projected` with `spent` already paid, as the
    /// pre-flight's refusal and a resume print it.
    fn advised(projected: f64, spent: f64, reserve: f64) -> f64 {
        CostCheckpoint {
            approved_usd: 0.01,
            spent_usd: spent,
            projected_usd: projected,
            stopped: true,
            new_estimate_usd: Some(projected),
            reserve_usd: reserve,
            ..CostCheckpoint::default()
        }
        .resume_limit_usd()
    }

    #[test]
    fn the_suggestion_is_never_under_the_limit_the_check_advises() {
        for projected in PROJECTIONS {
            for spent in [0.0, 0.37, 2.0] {
                // A resume's projection is the spend so far plus the work left.
                let total = projected + spent;
                for reserve in [0.0, 0.0049, 1.25] {
                    let minimum = advised(total, spent, reserve);
                    let suggested = suggested_limit_usd(Some(total), Some(minimum))
                        .expect("a projection to suggest from");
                    assert!(
                        suggested >= minimum,
                        "suggested {suggested} under advised {minimum} \
                         (projected {total}, reserve {reserve})"
                    );
                    assert!(
                        !over_limit(total, suggested),
                        "the check refuses {suggested} for a projection of {total}"
                    );
                }
            }
        }
    }

    fn suggested(projected: f64, minimum: Option<f64>) -> f64 {
        suggested_limit_usd(Some(projected), minimum).expect("a projection to suggest from")
    }

    #[test]
    fn the_suggestion_rounds_up_to_the_cent_and_never_down() {
        // 1.5 x 1.63 = 2.445 at the half cent: up to 2.45, not down to 2.44.
        assert!((suggested(0.0, Some(1.63)) - 2.45).abs() < 1e-9);
        assert!((suggested(1.63, None) - 2.45).abs() < 1e-9);
        for cents in 1..=500u32 {
            let usd = f64::from(cents) / 100.0;
            let got = suggested(0.0, Some(usd));
            assert!(got >= usd, "{got} under {usd}");
            assert!(got - usd * LIMIT_FACTOR < 0.01 + 1e-9, "{got} for {usd}");
        }
    }

    #[test]
    fn the_suggestion_is_not_under_the_projection_shown_beside_it() {
        // Synthetic figures: a projection above the check's minimum.
        let got = suggested(4.12, Some(2.39));
        assert!(got >= 4.12, "{got}");
        assert!(got >= 2.39, "{got}");
    }

    /// #1202 round 2: a plan that costs nothing suggests at least one cent, the least a client
    /// start takes.
    #[test]
    fn a_zero_cost_plan_still_suggests_one_cent() {
        for (projected, minimum) in [(0.0, None), (0.0, Some(0.0)), (0.004, None)] {
            let got = suggested(projected, minimum);
            assert!(got >= 0.01, "{got} for {projected}");
        }
    }

    /// #1202 round 2: no projection, no suggestion.
    #[test]
    fn no_projected_cost_means_no_suggestion() {
        assert_eq!(suggested_limit_usd(None, Some(2.0)), None);
        assert_eq!(suggested_limit_usd(None, None), None);
    }

    #[test]
    fn an_unpriced_model_is_named_in_one_plain_sentence() {
        let models = vec![
            ("the audit".to_string(), "acme-unpriced-model-1".to_string()),
            (
                "the fix stage".to_string(),
                crate::llm::DEFAULT_MODEL.to_string(),
            ),
        ];
        let why = unpriced_reason(&models).expect("an unpriced model");
        assert!(why.contains("acme-unpriced-model-1"), "{why}");
        assert!(!why.contains(crate::llm::DEFAULT_MODEL), "{why}");
        assert!(!why.contains('\u{2014}') && !why.contains(", and"), "{why}");
        assert!(!why.contains('`'), "no raw backticks: {why}");
        assert_eq!(unpriced_reason(&models[1..]), None);
    }

    /// #1202: the sentence agrees in number: one unpriced model "has no list price", two "have".
    #[test]
    fn an_unpriced_model_sentence_agrees_in_number() {
        let one = vec![("the audit".to_string(), "acme-unpriced-model-1".to_string())];
        let why = unpriced_reason(&one).expect("an unpriced model");
        assert!(why.contains("has no list price"), "{why}");
        let two = vec![
            ("the audit".to_string(), "acme-unpriced-model-1".to_string()),
            (
                "the fix stage".to_string(),
                "acme-unpriced-model-2".to_string(),
            ),
        ];
        let why = unpriced_reason(&two).expect("unpriced models");
        assert!(why.contains("have no list price"), "{why}");
    }

    #[test]
    fn the_suggestion_has_no_dashes_and_no_serial_comma() {
        assert!(!SUGGESTION_NOTE.contains('\u{2014}') && !SUGGESTION_NOTE.contains('\u{2013}'));
        assert!(!SUGGESTION_NOTE.contains(", and") && !SUGGESTION_NOTE.contains(" - "));
    }
}
