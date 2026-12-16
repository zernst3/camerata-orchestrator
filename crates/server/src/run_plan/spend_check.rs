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
pub const SUGGESTION_NOTE: &str = "the larger of the projected cost and the lowest limit this \
     check accepts, with half again as headroom, rounded up to the cent";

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

/// The spend limit the pre-flight suggests, in dollars, rounded up to the cent.
///
/// It is the largest of three figures: the full-scan estimate's suggestion (`full_scan_limit`),
/// [`LIMIT_FACTOR`] times the projected cost the pre-flight shows, and [`LIMIT_FACTOR`] times the
/// lowest limit its own check accepts (`minimum`). The last makes the suggestion at least the
/// check's minimum by construction, with the same headroom the full-scan suggestion has; the
/// second keeps it from sitting under the projection printed beside it.
#[must_use]
pub fn suggested_limit_usd(
    full_scan_limit: f64,
    projected: Option<f64>,
    minimum: Option<f64>,
) -> f64 {
    let from_projection = projected.map_or(0.0, |p| p * LIMIT_FACTOR);
    let from_minimum = minimum.map_or(0.0, |m| m * LIMIT_FACTOR);
    camerata_api_types::cost_checkpoint::ceil_cents(
        full_scan_limit.max(from_projection).max(from_minimum),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cost_checkpoint::over_limit;

    /// Projections that round at the half cent, sit just either side of one, are whole, or are
    /// tiny or large.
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
                    for full_scan in [0.0, projected * 1.5, projected * 0.4] {
                        let suggested = suggested_limit_usd(full_scan, Some(total), Some(minimum));
                        assert!(
                            suggested >= minimum,
                            "suggested {suggested} under advised {minimum} \
                             (projected {total}, reserve {reserve}, full scan {full_scan})"
                        );
                        assert!(
                            !over_limit(total, suggested),
                            "the check refuses {suggested} for a projection of {total}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_suggestion_rounds_up_to_the_cent_and_never_down() {
        // 1.5 x 1.63 = 2.445 at the half cent: up to 2.45, not down to 2.44.
        assert!((suggested_limit_usd(0.0, None, Some(1.63)) - 2.45).abs() < 1e-9);
        // The full-scan figure alone is rounded up too.
        assert!((suggested_limit_usd(2.341, None, None) - 2.35).abs() < 1e-9);
        assert!((suggested_limit_usd(2.35, None, None) - 2.35).abs() < 1e-9);
        for cents in 1..=500u32 {
            let usd = f64::from(cents) / 100.0;
            let suggested = suggested_limit_usd(0.0, None, Some(usd));
            assert!(suggested >= usd, "{suggested} under {usd}");
            assert!(
                suggested - usd * LIMIT_FACTOR < 0.01 + 1e-9,
                "{suggested} for {usd}"
            );
        }
    }

    #[test]
    fn the_suggestion_is_not_under_the_projection_shown_beside_it() {
        // The figures of the report: a projection of $4.12 and a minimum of $2.39.
        let suggested = suggested_limit_usd(2.35, Some(4.12), Some(2.39));
        assert!(suggested >= 4.12, "{suggested}");
        assert!(suggested >= 2.39, "{suggested}");
    }

    #[test]
    fn the_suggestion_has_no_dashes_and_no_serial_comma() {
        assert!(!SUGGESTION_NOTE.contains('\u{2014}') && !SUGGESTION_NOTE.contains('\u{2013}'));
        assert!(!SUGGESTION_NOTE.contains(", and") && !SUGGESTION_NOTE.contains(" - "));
    }
}
