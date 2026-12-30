//! Outside review item 2 and #1133: a major finding (rated critical or high) and an unsure finding
//! do not ship without a reviewer's decision.
//!
//! The site says every major problem and every call the engine is not sure of is reviewed in
//! person. The review budget alone does not make that true: a major problem whose reason is not one
//! the budget lets past can sit below the line with "Reviewed in person" blank. This check closes
//! it, in the same shape as [`super::evidence`]: it asks one question of a [`ReviewerDecisions`],
//! so moving to the decision store changes nothing here.
//!
//! # What "major" and "unsure" mean here
//!
//! - Major: critical or high, the row's severity as the exports show it. The scan applied every
//!   rule's severity bound and the overlay applied the reviewer's severity edits, so the row's own
//!   severity is what the PDF and the workbook print (the exporters re-apply the same bounds, which
//!   change nothing a second time). The bounds that need no rule (the deviation ceiling and the
//!   unlocated downgrade) are applied here too, as the exporters apply them.
//! - Unsure: the finder or the group review marked the row unsure (`needs_review`, or a
//!   needs-review confidence). A row the workbook also prints as Low only because it sits in the
//!   held or information-only bucket (no published standard backs it, or it reads as a convention)
//!   was not marked unsure by a review and is not forced: the wording says "marked unsure".
//!
//! A severity edit the reviewer made on the row itself counts as the row's decision, whichever way
//! the severity moved; an edit of any other field does not.
//!
//! A decision made only as part of a group does not count for a major or an unsure row, with one
//! exception (#611): a decision on a Fix or a rule group (`fix:` and `sub:` nodes) counts for the
//! rows it covers. The reviewer sees every major and unsure member of the node before deciding, the
//! node record lists the rows covered and the outliers left out, and each covered row keeps its own
//! record, so the trail stays per row. An outlier left out stays undecided and the gate refuses it.
//! A rule, an area and a place decision never count. The rule reads only stored rows and records,
//! so a saved run is gated the same way on a recheck.
//!
//! Nor does a group decision made before a saved row was raised to critical or high by its rule's
//! bounds ([`crate::severity_bounds::settle`]): the reviewer was shown a lower severity then.
//!
//! A row already decided in person is kept out of a later group decision ([`super::holds`]), so a
//! group decision cannot overwrite it. The one exception overwrites nothing: a severity set on a group
//! stays on its rows under a decision on that same group ([`severity_set_on`]).

use super::evidence::ReviewerDecisions;
use super::Problem;
use crate::onboard::Finding;
use crate::report_export::ReviewedReport;
use camerata_api_types::decisions::WhyStopped;
use camerata_api_types::package_paths::INSPECTION_JSON;

/// Why a row needs a decision of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The row's severity is critical.
    Critical,
    /// The row's severity is high (#1133: a major problem is one rated critical or high).
    High,
    /// The finder was unsure the row is a real problem.
    Unsure,
}

impl Why {
    /// The reason a row the exports show at `severity` needs a decision, when that severity alone
    /// makes it a major problem.
    pub fn of_severity(severity: &str) -> Option<Why> {
        match severity {
            "critical" => Some(Why::Critical),
            "high" => Some(Why::High),
            _ => None,
        }
    }
}

/// The reason a row needs a decision, when it does. A major row that is also unsure is reported
/// at its severity, the stronger of the two.
pub fn why(f: &Finding) -> Option<Why> {
    if let Some(major) = Why::of_severity(&crate::severity_bounds::bounded_severity(f, None)) {
        Some(major)
    } else if f.needs_review || f.confidence.as_deref() == Some("needs-review") {
        Some(Why::Unsure)
    } else {
        None
    }
}

/// Whether the reviewer decided `f` in person: the effective record for the row (the latest
/// live one) is its own, not one inherited from a group decision, or the reviewer changed the
/// row's severity themselves. A severity edit is the reviewer's decision whichever way the
/// severity moved (Zach, 2026-11-20: "If I manually update the severity at all, that is my
/// decision regardless."); an edit of the wording or the location is not. The edit is on THIS
/// row's own record, so it counts beside a group record. A group record that came after the
/// reviewer's own overwrites it, and then the row is undecided again. With no record at all (an
/// older client's request dispositions) the row's own disposition counts.
fn decided_in_person(f: &Finding, reviewed: &ReviewedReport) -> bool {
    if decided_alone(f, reviewed) {
        return true;
    }
    let Some(record) = reviewed.record_in_force(&f.site_key) else {
        return false;
    };
    // A group decision made while the row still showed a lower severity did not show it as major.
    if crate::severity_bounds::settle::raised_after(f, &record.decided_at) {
        return false;
    }
    record
        .inherited_from
        .as_deref()
        .is_some_and(|parent| decided_with_its_fix(parent, reviewed))
}

/// Whether the reviewer decided `f` on the row itself: its effective record is its own, or the
/// reviewer set its severity. A group decision never overwrites such a row
/// ([`super::holds::kept_out_for_node`]).
pub(crate) fn decided_alone(f: &Finding, reviewed: &ReviewedReport) -> bool {
    if crate::report_export::overlay::reviewer_edited_field(
        f,
        camerata_api_types::edits::EditField::Severity,
    ) {
        return true;
    }
    match reviewed.record_in_force(&f.site_key) {
        Some(record) => record.inherited_from.is_none(),
        None => reviewed.has_decision(f),
    }
}

/// The group whose decision covers `f` although it is [`decided_alone`]: the severity in force on the
/// row is its only decision of its own, and it was set on that group for several rows at once. The
/// owner sets a group to medium and then confirms that same group: both are about all of its rows.
/// `None` for a severity set on the row itself and for a row with a record of its own.
pub(crate) fn severity_set_on<'a>(f: &Finding, reviewed: &'a ReviewedReport) -> Option<&'a str> {
    let own_record = match reviewed.record_in_force(&f.site_key) {
        Some(record) => record.inherited_from.is_none(),
        None => reviewed.has_decision(f),
    };
    reviewed.severity_group(&f.site_key).filter(|_| !own_record)
}

/// Whether the row has a group decision that does not count because it was made before the row was
/// raised to critical or high ([`crate::severity_bounds::settle::raised_after`]).
pub(crate) fn group_decision_came_before_the_raise(f: &Finding, reviewed: &ReviewedReport) -> bool {
    reviewed.record_in_force(&f.site_key).is_some_and(|r| {
        r.inherited_from.is_some() && crate::severity_bounds::settle::raised_after(f, &r.decided_at)
    })
}

/// The rows whose group decision does not count any more, and why. This is the one place that says
/// so: the gate's own questions, asked of the rows that have such a record. A row can be held for
/// another reason as well (an Engine Check No, junk text); that alone does not stop its decision.
///
/// A decision on the row itself is none of these: it stands until the reviewer changes it. Nor is
/// one whose code changed so that a new inspection has another row: that decision waits beside
/// the new row ([`crate::decisions::apply_to`]).
pub(crate) fn stopped_group_decisions(
    findings: &[Finding],
    reviewed: &ReviewedReport,
    shown_major: &std::collections::HashMap<&str, Why>,
) -> std::collections::BTreeMap<String, WhyStopped> {
    let of_a_group = |f: &&Finding| {
        let record = reviewed.record_in_force(&f.site_key);
        record.is_some_and(|r| r.inherited_from.is_some())
    };
    let gone = super::evidence::undecided_unverified(findings, reviewed)
        .filter(of_a_group)
        .map(|f| (f.site_key.clone(), WhyStopped::CodeNotFound));
    let raised = undecided_as_shown(findings, reviewed, shown_major)
        .map(|(f, _)| f)
        .filter(of_a_group)
        .map(|f| {
            let why = if group_decision_came_before_the_raise(f, reviewed) {
                WhyStopped::SeverityWentUp
            } else {
                WhyStopped::NeedsItsOwn
            };
            (f.site_key.clone(), why)
        });
    // A row with both is said to have gone up: that is what the next decision is about.
    gone.chain(raised).collect()
}

/// Whether the row's effective record is one the reviewer made on the row itself (not a group's
/// record, and not a severity edit, which has no record to replace).
pub(crate) fn decided_by_own_record(f: &Finding, reviewed: &ReviewedReport) -> bool {
    reviewed
        .record_in_force(&f.site_key)
        .is_some_and(|r| r.inherited_from.is_none())
}

/// Whether the group decision `parent` is one the reviewer made on a Fix or a rule group (#611).
/// The review screen lists every major and unsure member of the node before the decision, and
/// the decision names the rows it covers (`applies_to`) and the ones it left out (`except`), so a
/// row it covers was decided by a person who was shown it. A rule, an area and a place are not:
/// they hold rows of different causes the reviewer is not shown together. The caller has already
/// found the row's record live, and a live record inherited from a node is only live while its
/// node record is live and lists the row, so the node record is found and checked here.
fn decided_with_its_fix(parent: &str, reviewed: &ReviewedReport) -> bool {
    reviewed.is_decision_on_a_fix(parent)
}

/// A node id the reviewer decides as a Fix or a rule group.
pub(crate) fn is_fix_scope(node_id: &str) -> bool {
    node_id.starts_with(crate::review_tree::FIX_PREFIX) || node_id.starts_with("sub:")
}

/// The rows shown at critical or high severity or marked unsure that `reviewed` has no decision of
/// their own for, with why each needs one: what [`critical_or_unsure_without_decision`] refuses, as
/// rows. The export panel lists these same rows ([`super::holds`]).
pub fn undecided<'a>(
    findings: &'a [Finding],
    reviewed: &'a ReviewedReport,
) -> impl Iterator<Item = (&'a Finding, Why)> {
    findings
        .iter()
        .filter_map(|f| why(f).map(|w| (f, w)))
        .filter(|(f, _)| !decided_in_person(f, reviewed))
}

/// [`undecided`], and also every row the exports SHOW at critical or high (`shown_major`, the Row
/// ids from [`crate::xlsx_export::FindingsExport::shown_major_site_ids`], each with its tier)
/// whatever its stored severity says: a bound applied only at export time cannot hide a major
/// problem from the gate. The tier the exports show wins over the stored one.
pub(crate) fn undecided_as_shown<'a>(
    findings: &'a [Finding],
    reviewed: &'a ReviewedReport,
    shown_major: &'a std::collections::HashMap<&'a str, Why>,
) -> impl Iterator<Item = (&'a Finding, Why)> {
    findings
        .iter()
        .filter_map(move |f| {
            let id = crate::report_export::site_id(&f.site_key);
            shown_major
                .get(id.as_str())
                .copied()
                .or_else(|| why(f))
                .map(|w| (f, w))
        })
        .filter(|(f, _)| !decided_in_person(f, reviewed))
}

/// The site keys of the rows the gate needs a decision on, decided or not: major (critical or
/// high) or unsure as stored, or shown major at export (`shown_major`, site keys). The one set the
/// review screens read, so a batch plan and the server agree on what a group decision leaves
/// alone.
pub fn needs_own_decision_keys(
    findings: &[Finding],
    shown_major: &std::collections::HashSet<String>,
) -> std::collections::HashSet<String> {
    findings
        .iter()
        .filter(|f| why(f).is_some() || shown_major.contains(f.site_key.as_str()))
        .map(|f| f.site_key.clone())
        .collect()
}

/// One problem per major row (shown at critical or high severity) or row marked unsure that has no
/// decision. The release gate's own list: it reads the severity the package shows (`shown_major`,
/// from the findings export) as well as the stored one. The name keeps the word it had before
/// #1133 brought the highs in, so the check id and its callers did not move.
pub fn critical_or_unsure_without_decision(
    findings: &[Finding],
    reviewed: &ReviewedReport,
    shown_major: &std::collections::HashMap<&str, Why>,
) -> Vec<Problem> {
    undecided_as_shown(findings, reviewed, shown_major)
        .map(|(f, why)| {
            let what = match why {
                Why::Critical => "this finding is shown at critical severity",
                Why::High => "this finding is shown at high severity",
                Why::Unsure => "the finder was unsure this finding is a real problem",
            };
            let undecided = if group_decision_came_before_the_raise(f, reviewed) {
                ". Its severity was raised after it was decided with its group, so that decision \
                 was made on a lower severity"
            } else {
                ", and no reviewer decision is recorded for it"
            };
            Problem::new(
                INSPECTION_JSON,
                format!("{} line {}", f.path, f.line),
                format!(
                    "{what}{undecided}. Open it, then confirm it, mark it a false positive or set \
                     its severity, or decide it together with the other rows of its Fix"
                ),
                Some(f.rule_id.clone()),
            )
        })
        .collect()
}
