//! The "Possible false positive" flag: the engine's own reasons to doubt a row, for the operator
//! to look at first (an operator review aid).
//!
//! # What it is
//!
//! The operator reviews every row before a client sees anything, and a false alarm at medium or
//! higher costs the most review time. A row the engine itself has reasons to doubt carries this
//! flag, with each reason from a closed list ([`FpReason`]), so the operator can open those rows
//! first and rule them out quickly.
//!
//! # What it never does
//!
//! The flag never hides, drops, merges or lowers anything, and it changes no severity, kind,
//! escalation or decision. Anything that might leave a real violation unremediated is a defect
//! (the owner's rule): the reviewer, not the engine, removes a false alarm, and the product's
//! word for that is "Ruled out". A flagged row stays a problem until the operator rules it out.
//!
//! # Where it is worked out
//!
//! Once, here, from data the run already holds, with no model call: [`FpIndex::of`]. The review
//! view and the internal exports call it; none works a reason out itself. The flag reaches only
//! the operator: the review UI, the internal workbook's technical band and an internal
//! `json/inspection.json`. A client package carries neither the flag nor its reasons.

use std::collections::HashSet;

use camerata_api_types::edits::EditField;
pub use camerata_api_types::review::{FpReason, PossibleFalsePositive};

use crate::onboard::Finding;

/// The places of a report's deterministic rows, built once per report, and the flag of each row.
#[derive(Debug, Default)]
pub struct FpIndex {
    /// Where a deterministic row (the floor, a native checker, a tool preview) sits.
    deterministic_places: HashSet<Spot>,
}

impl FpIndex {
    /// Index the rows of one report: the rows a review or an export reads.
    pub fn new<'a>(rows: impl IntoIterator<Item = &'a Finding>) -> Self {
        let deterministic_places = rows
            .into_iter()
            .filter(|f| is_deterministic(f))
            .map(spot)
            .collect();
        Self {
            deterministic_places,
        }
    }

    /// The flag of `f`, or `None` when the engine has no reason to doubt it.
    pub fn of(&self, f: &Finding) -> Option<PossibleFalsePositive> {
        let deterministic_peer = self.deterministic_places.contains(&spot(f));
        let flag = PossibleFalsePositive::from_reasons(reasons_of(f, deterministic_peer))?;
        Some(flag.with_specifics(specifics_of(f)))
    }
}

/// Where a row sits for this hint, whatever its rule: the line, and with no line the code it shows.
type Spot = (String, String, usize, String);

fn spot(f: &Finding) -> Spot {
    let shown = match (f.line, f.snippet.trim()) {
        (0, "") => format!("{}|{}", f.rule_id, crate::ai_audit::finding_headline(f)),
        (0, code) => code.to_string(),
        _ => String::new(),
    };
    (f.repo.clone(), f.path.clone(), f.line, shown)
}

/// Whether a deterministic producer wrote `f` (not the model).
fn is_deterministic(f: &Finding) -> bool {
    is_outside_tool_row(f)
        || (crate::ai_audit::finding_origin(f) == crate::ai_audit::Origin::Deterministic
            && !is_reviewer_added(f)
            && !is_agent_row(f))
}

/// Whether an outside tool (a linter) wrote `f`. One that waits for a reviewer because of its
/// rule's text carries `needs-review` as that mark (`scan_tools::rule_text`): no model reported the
/// row and calibration never rated it, so neither can doubt it.
fn is_outside_tool_row(f: &Finding) -> bool {
    f.preview && camerata_api_types::snippet::is_outside_tool(f.preview_tool.as_deref())
}

/// Whether the agent finder wrote `f`: a problem (it carries the finder's captures) or one of its
/// open questions. These rows carry no confidence, so they would read as deterministic; they are
/// model rows. They are also all held for review by construction (`needs_review`), which says
/// nothing about doubt.
pub fn is_agent_row(f: &Finding) -> bool {
    use crate::ai_audit::agent_finder::reply::{FINDER_PIECE_CAPTURE, FINDER_PROBLEM_CAPTURE};
    f.captures.contains_key(FINDER_PROBLEM_CAPTURE)
        || f.captures.contains_key(FINDER_PIECE_CAPTURE)
        || f.rule_id == crate::ai_audit::OPEN_QUESTION_RULE
}

/// Whether the reviewer added `f` by hand: the engine has nothing to doubt about it.
pub(crate) fn is_reviewer_added(f: &Finding) -> bool {
    f.captures
        .get(crate::report_export::overlay::PROVENANCE_CAPTURE)
        .is_some_and(|v| v == crate::report_export::overlay::REVIEWER_PROVENANCE)
}

/// Every reason the engine has to doubt `f`. `deterministic_peer` says whether a deterministic row
/// sits at the same place.
pub fn reasons_of(f: &Finding, deterministic_peer: bool) -> Vec<FpReason> {
    if is_reviewer_added(f) {
        return Vec::new();
    }
    let agent = is_agent_row(f);
    let checks = [
        (FpReason::GroupReviewerDoubt, group_reviewer_doubts(f)),
        (
            FpReason::CalibrationDoubt,
            if agent {
                low_confidence(f)
            } else {
                !is_outside_tool_row(f) && calibration_doubts(f)
            },
        ),
        (FpReason::TestCodeOnly, in_test_code_only(f)),
        (
            FpReason::ConventionRuleAtMediumOrHigher,
            convention_rule_at_medium_or_higher(f),
        ),
        (
            FpReason::EvidenceNotFound,
            f.captures
                .contains_key(crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE),
        ),
        (
            FpReason::SeverityFromRuleMinimum,
            if agent {
                agent_severity_raised(f)
            } else {
                severity_from_rule_minimum(f)
            },
        ),
        (
            FpReason::ModelOnly,
            !agent && !deterministic_peer && !is_deterministic(f) && low_confidence(f),
        ),
        (FpReason::FinderUnsure, agent && finder_unsure(f)),
    ];
    checks
        .into_iter()
        .filter_map(|(reason, fires)| fires.then_some(reason))
        .collect()
}

/// The row's own sentence for the reasons that have one: the finder's `unsure_why` for
/// [`FpReason::FinderUnsure`], and the group reviewer's own `why` (the outlier's, else the first
/// downward disagreement's) for [`FpReason::GroupReviewerDoubt`]. Blank sentences are left out by
/// [`PossibleFalsePositive::with_specifics`].
fn specifics_of(f: &Finding) -> Vec<(FpReason, String)> {
    use camerata_api_types::review::OutlierReason;
    let plain = |text: &str| crate::client_text::plain(text.trim()).into_owned();
    let mut out = Vec::new();
    if let Some(own) = f
        .captures
        .get(crate::ai_audit::agent_finder::reply::FINDER_UNSURE_WHY_CAPTURE)
    {
        out.push((FpReason::FinderUnsure, plain(own)));
    }
    let outlier_why = matches!(
        f.review.outlier_reason,
        Some(OutlierReason::DifferentObject | OutlierReason::CouldBeIntentional)
    )
    .then(|| plain(&f.review.outlier_why))
    .filter(|t| !t.is_empty());
    let doubt = outlier_why.or_else(|| {
        f.review
            .stage2_disagreement
            .iter()
            .filter(|d| is_downward(f, d))
            .map(|d| plain(&d.why))
            .find(|t| !t.is_empty())
    });
    if let Some(text) = doubt {
        out.push((FpReason::GroupReviewerDoubt, text));
    }
    out
}

/// Higher is more severe (`critical` 4 down to anything else 0).
fn rank(severity: &str) -> u8 {
    crate::ai_audit::severity_rank(&severity.trim().to_ascii_lowercase())
}

/// (a) The group reviewer marked the row an outlier for being a different object or an intended
/// pattern, or disagreed with it downward: a lower severity than stage 1 or the row shows, or
/// "not real" (or "unclear" against stage 1's "yes").
fn group_reviewer_doubts(f: &Finding) -> bool {
    use camerata_api_types::review::OutlierReason;
    let outlier = matches!(
        f.review.outlier_reason,
        Some(OutlierReason::DifferentObject | OutlierReason::CouldBeIntentional)
    );
    let downward = f
        .review
        .stage2_disagreement
        .iter()
        .any(|d| is_downward(f, d));
    outlier || downward
}

/// Whether one group reviewer disagreement rates the row lower than stage 1 or the row show.
fn is_downward(f: &Finding, d: &camerata_api_types::review::Stage2Disagreement) -> bool {
    use camerata_api_types::review::DisagreementField;
    match d.field {
        DisagreementField::Severity => {
            let mine = rank(&d.mine);
            mine < rank(&d.stage1) || mine < rank(&f.severity)
        }
        DisagreementField::Real => {
            let mine = d.mine.trim().to_ascii_lowercase();
            mine == "no" || (mine == "unclear" && d.stage1.trim().eq_ignore_ascii_case("yes"))
        }
    }
}

/// Whether calibration's confidence in `f` is anything but high. A row calibration never saw (the
/// deterministic floor, a tool preview) has no confidence and so no doubt.
fn low_confidence(f: &Finding) -> bool {
    f.confidence
        .as_deref()
        .is_some_and(|c| !c.trim().eq_ignore_ascii_case("high"))
}

/// (b) Calibration left the row waiting for a reviewer, or its confidence is low. Calibration also
/// sets `needs_review` on every test-scoped row; that alone is test scope (reason (c)), not doubt,
/// so a secret committed in a test is not flagged by the back door.
fn calibration_doubts(f: &Finding) -> bool {
    low_confidence(f) || (f.needs_review && !f.in_test)
}

/// Whether `f` is about a committed secret: a secret rule, or a row classed as secret exposure.
fn is_secret(f: &Finding) -> bool {
    crate::ai_audit::is_secret_rule(&f.rule_id)
        || crate::onboard::credential_cross_ref::is_secret_exposure(f)
}

/// (c) The row is in test or fixture code, and it is not about a secret: a real secret committed
/// in a test still counts. Neither is it a row of a rule about tests, whose faults are in test code
/// by nature.
fn in_test_code_only(f: &Finding) -> bool {
    (f.in_test || crate::onboard::is_test_or_fixture_path(&f.path))
        && !is_secret(f)
        && !crate::ai_audit::is_test_rule_row(f)
}

/// (d) The model judged the row a departure from a convention the codebase follows, and a corpus
/// rule that is not a security rule rated it medium or higher (#184). A row from a deterministic
/// check never carries it (#983).
///
/// A corpus rule that is not a security rule is not always a convention: a correctness rule
/// (money held in a float, a missing foreign key index) finds objective faults, and its rows are
/// `Defect`s. Before #184 every row of such a rule at medium or higher carried this doubt, so real
/// faults read as style. Only a `Deviation` row is a convention's: the convention pass tags a
/// finder row that departs from the standard as one, and a row that does not depart as a
/// `Defect`. A row with no kind is a finder row that pass never tagged, so it is not a departure.
///
/// A row a deterministic checker wrote under a rule with options is counted toward the
/// departures and written as a `Deviation` too (`conventions::tag`), but the checker is sure of
/// it: it never carries this doubt. The convention engine's own departure rows
/// (`conventions::CONVENTION_PLACE_CAPTURE`) are the departures this reason is for, so they keep it.
fn convention_rule_at_medium_or_higher(f: &Finding) -> bool {
    use camerata_api_types::audit::FindingKind;
    matches!(f.kind, Some(FindingKind::Deviation(_)))
        && (!is_deterministic(f) || crate::conventions::is_engine_departure(f))
        && crate::ai_audit::is_convention_rule_row(f)
        && rank(&f.severity) >= rank("medium")
}

/// (f) The severity the row shows comes only from its rule's minimum: a rule minimum raised it
/// (the recorded note says so), stage 1 rated it lower, and the group reviewer, when it rated it
/// at all, rated it lower too. A severity the reviewer set is the reviewer's own.
fn severity_from_rule_minimum(f: &Finding) -> bool {
    use camerata_api_types::review::DisagreementField;
    if crate::report_export::overlay::reviewer_edited_field(f, EditField::Severity) {
        return false;
    }
    let raised_by_minimum = crate::severity_bounds::recorded_adjustments(f)
        .iter()
        .any(|n| camerata_rules::severity_bounds::is_min_severity_note(n));
    let shown = rank(&f.severity);
    let stage1_below = crate::ai_audit::stage1_of(f)
        .and_then(|s| s.severity)
        .is_some_and(|s1| rank(&s1) < shown);
    let stage2_below = f
        .review
        .stage2_disagreement
        .iter()
        .filter(|d| d.field == DisagreementField::Severity)
        .all(|d| rank(&d.mine) < shown);
    raised_by_minimum && stage1_below && stage2_below
}

/// (h) The agent finder marked the row `unsure`: the model's own doubt, kept apart from
/// calibration's (agent rows carry no confidence).
fn finder_unsure(f: &Finding) -> bool {
    f.captures
        .get(crate::ai_audit::agent_finder::reply::FINDER_SURE_CAPTURE)
        .is_some_and(|v| v == "unsure")
}

/// (f) for an agent row: a wording floor (R-8, unauthenticated access) lifted the severity above
/// the model's rating. A raise to the rule's own minimum is no doubt: the rule decides the severity
/// (owner decision 2026-12-25). A severity the reviewer set is the reviewer's own.
fn agent_severity_raised(f: &Finding) -> bool {
    !crate::report_export::overlay::reviewer_edited_field(f, EditField::Severity)
        && crate::severity_bounds::recorded_adjustments(f)
            .iter()
            .any(|n| {
                n.starts_with("severity raised from ")
                    && !camerata_rules::severity_bounds::is_min_severity_note(n)
            })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod agent_tests;
#[cfg(test)]
mod convention_tests;
