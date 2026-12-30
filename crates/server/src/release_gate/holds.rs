//! What the release gate refuses, as rows: the review screen's export panel (review UI spec
//! section 10).
//!
//! The gate's reviewer-decision checks each answer one question about a reviewed report: which
//! rows are held for a ruling nobody has made? Each check owns the filter that answers it
//! ([`super::evidence::undecided_unverified`], [`super::junk::undecided_junk`],
//! [`super::held::undecided_restored`], [`super::held::undecided_split_out`], [`super::engine_check::uncorrected_no`] and
//! [`super::engine_check::uncorrected_no_thrown_out`],
//! [`super::needs_decision::undecided`], [`super::held::Merges`] and
//! [`super::held::group_decision_gaps`]) and turns its rows into [`super::Problem`]s. This module
//! turns the same rows into an [`ExportGateView`], so the panel lists exactly what the gate
//! refuses for the same reviewed report and cannot drift from it. It adds no rule of its own.
//!
//! The Engine Check's pending No is here too, on a kept row and on a thrown-out one (the export
//! waits for the reviewer to put a thrown-out row back or to confirm the throw-out):
//! [`super::engine_check`] reads the evidence attached to the reviewed report
//! ([`ReviewedReport::engine_check`]). An Engine Check file that cannot be
//! read lists no row (the gate refuses with a problem naming the file instead).

use std::collections::HashMap;

use camerata_api_types::review_view::{ExportGateView, HeldRow, HoldReason, NodeDecisionGap};

use super::{engine_check, evidence, held, junk, needs_decision, split_rules};
use crate::onboard::Finding;
use crate::report_export::decisions_file::decision_rows;
use crate::report_export::overlay::merged_target;
use crate::report_export::{site_id, ReviewedReport};

#[cfg(test)]
thread_local! {
    /// How many times a gate read built the Fix index (#613 round 3: only when something is held).
    pub(crate) static FIX_INDEX_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A held row as the panel lists it.
pub fn held_row(f: &Finding, reason: HoldReason, detail: impl Into<String>) -> HeldRow {
    HeldRow {
        key: f.site_key.clone(),
        path: f.path.clone(),
        line: f.line,
        rule_id: f.rule_id.clone(),
        reason,
        detail: detail.into(),
        node_id: f.group_path.get(2).cloned().unwrap_or_default(),
        stopped: None,
    }
}

/// The hold sets of one sealed, overlaid report (WO16d F1). There is one function for "which
/// rows are held": every reader (the shell's Held count, `/reviewed-report`, the export panel)
/// and every writer (the node decision's left-out list) takes its answer from here, computed from
/// the report the release gate reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldSet {
    /// The rows waiting for a ruling nobody has made: exactly the rows the release gate refuses
    /// (junk, unverified evidence, restored without a decision, an uncorrected Engine Check No,
    /// merged without a decision), by site key. The shell's count is this set's size.
    pub awaiting_a_ruling: std::collections::BTreeSet<String>,
    /// The rows a batch decision must leave alone: [`Self::awaiting_a_ruling`] plus the rows a
    /// ruling already stands on, which a group's inherited record would overwrite (a merge the
    /// reviewer recorded, an evidence or junk row they ruled on): the reasons in
    /// [`crate::decisions::held_keys`], read from the sealed report.
    pub kept_out_of_a_batch: std::collections::HashSet<String>,
    /// Why each row in [`Self::awaiting_a_ruling`] is held, by site key, in the gate's order: the
    /// reason and the gate's detail for it (empty when it has none). A row two checks refuse has
    /// both. The chat assistant reads this to answer "why is this held".
    pub reasons: std::collections::BTreeMap<String, Vec<(HoldReason, String)>>,
}

/// The hold sets for `reviewed`. Nothing here is a rule of its own: the gate's rows come from
/// [`gate_holds`] and the reasons a batch leaves a row alone from [`crate::decisions::held_keys`].
pub fn hold_set(reviewed: &ReviewedReport) -> HoldSet {
    hold_set_with(reviewed, None)
}

/// [`hold_set`] read with the rule corpus, so the rows a rule raises to high or critical at export
/// are among the rows awaiting a ruling, as the export panel lists them.
pub fn hold_set_with(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
) -> HoldSet {
    let shown = crate::xlsx_export::shown_major_site_ids_of(reviewed, corpus);
    let gate = gate_holds_with_shown(reviewed, &shown.ids);
    let awaiting_a_ruling: std::collections::BTreeSet<String> = gate
        .held
        .iter()
        .chain(&gate.merged_without_decision)
        .map(|h| h.key.clone())
        .collect();
    let mut kept_out_of_a_batch = crate::decisions::held_keys(
        &reviewed.report().findings,
        reviewed.records(),
        reviewed.engine_check(),
    );
    // A decision may name a thrown-out node, whose rows are in `discarded` and not in `findings`.
    kept_out_of_a_batch.extend(crate::decisions::held_keys(
        &reviewed.report().discarded,
        reviewed.records(),
        reviewed.engine_check(),
    ));
    kept_out_of_a_batch.extend(awaiting_a_ruling.iter().cloned());
    // A major or unsure row is decided by name, decided already or not: a group record would
    // overwrite the decision made in person.
    kept_out_of_a_batch.extend(
        reviewed
            .report()
            .findings
            .iter()
            .filter(|f| needs_decision::why(f).is_some())
            .map(|f| f.site_key.clone()),
    );
    let mut reasons: std::collections::BTreeMap<String, Vec<(HoldReason, String)>> =
        std::collections::BTreeMap::new();
    for held in gate.held.iter().chain(&gate.merged_without_decision) {
        let for_row = reasons.entry(held.key.clone()).or_default();
        if !for_row.iter().any(|(r, _)| *r == held.reason) {
            for_row.push((held.reason, held.detail.clone()));
        }
    }
    HoldSet {
        awaiting_a_ruling,
        kept_out_of_a_batch,
        reasons,
    }
}

/// The rows a decision on a node leaves alone: [`Self::all`], and of those the ones the reviewer
/// had decided on the row itself ([`Self::kept_own`]), which the app offers to apply the decision
/// to with an explicit action.
#[derive(Debug, Default)]
pub struct NodeKeepOut {
    /// Every row the decision must not write: held rows, rows the reviewer decides by name, and
    /// every row decided alone.
    pub all: std::collections::HashSet<String>,
    /// The rows left alone only because the reviewer decided them on the row itself, whatever
    /// their severity (PO ruling on #611: a group decision never changes such a row). A subset of
    /// [`Self::all`].
    pub kept_own: std::collections::HashSet<String>,
    /// The rows the decision does write whose severity was set on this same node, with that severity
    /// ([`needs_decision::severity_set_on`]). The sender has to have seen it: a severity can have
    /// been set in another window since.
    pub severity_set_here: std::collections::BTreeMap<String, String>,
}

/// The rows a decision on `node_id` must leave out. Every major (critical or high) or unsure row,
/// as the gate reads it (stored, or major only at export under `corpus`), is one the reviewer
/// decides by name; the gate's own functions say which
/// ([`needs_decision::needs_own_decision_keys`]).
///
/// For a rule, an area or a place that is [`HoldSet::kept_out_of_a_batch`] plus the rows major only
/// at export. For a Fix or a rule group (#611) the major and unsure rows are no longer left out:
/// the reviewer is shown them with the node and the decision covers them, unless another check
/// holds the row (unverified evidence, junk, split out, merged, restored, an Engine Check No) or it
/// is an outlier of its group.
///
/// A row the reviewer decided on the row itself is never changed by a group decision, whatever its
/// severity: it is left out too, and named in [`NodeKeepOut::kept_own`] unless another rule above
/// already keeps it out for good. A row whose only decision of its own is a severity set on this same
/// node is not left out: the decision goes on top and the severity stays
/// ([`NodeKeepOut::severity_set_here`]).
pub fn kept_out_for_node(
    reviewed: &ReviewedReport,
    node_id: &str,
    corpus: Option<&camerata_rules::RuleSet>,
) -> NodeKeepOut {
    let set = hold_set(reviewed);
    let shown = crate::xlsx_export::shown_major_site_ids_of(reviewed, corpus);
    let findings = &reviewed.report().findings;
    let needs = needs_decision::needs_own_decision_keys(findings, &shown.keys);
    let mut others = if !needs_decision::is_fix_scope(node_id) {
        let mut kept = set.kept_out_of_a_batch;
        kept.extend(needs.iter().cloned());
        kept
    } else {
        let mut kept =
            crate::decisions::held_keys(findings, reviewed.records(), reviewed.engine_check());
        kept.extend(crate::decisions::held_keys(
            &reviewed.report().discarded,
            reviewed.records(),
            reviewed.engine_check(),
        ));
        // A row held for any reason other than needing its own decision.
        kept.extend(
            set.reasons
                .iter()
                .filter(|(_, why)| why.iter().any(|(r, _)| !r.needs_own_decision()))
                .map(|(key, _)| key.clone()),
        );
        // A major or unsure row the group reviewer or the engine marked an outlier of its
        // group: the reviewer decides it by name. The server enforces it, whatever the request
        // lists in `except`, so a request that names no exception never covers one.
        if let Some(tree) = reviewed.report().tree.as_ref() {
            kept.extend(
                tree.nodes
                    .iter()
                    .flat_map(|n| n.outliers.iter())
                    .filter(|o| needs.contains(o.key.as_str()))
                    .map(|o| o.key.clone()),
            );
        }
        kept
    };
    let set_here = |f: &Finding| needs_decision::severity_set_on(f, reviewed) == Some(node_id);
    let severity_set_here = findings
        .iter()
        .filter(|f| !others.contains(&f.site_key) && set_here(f))
        .map(|f| (f.site_key.clone(), f.severity.clone()))
        .collect();
    let own: std::collections::HashSet<String> = findings
        .iter()
        .filter(|f| needs_decision::decided_alone(f, reviewed) && !set_here(f))
        .map(|f| f.site_key.clone())
        .filter(|k| !others.contains(k))
        .collect();
    // Only a row with a decision record of its own can be applied to later; one decided alone by a
    // severity edit alone is left out too, but there is no record for the action to replace.
    let kept_own: std::collections::HashSet<String> = findings
        .iter()
        .filter(|f| own.contains(&f.site_key) && needs_decision::decided_by_own_record(f, reviewed))
        .map(|f| f.site_key.clone())
        .collect();
    others.extend(own);
    NodeKeepOut {
        all: others,
        kept_own,
        severity_set_here,
    }
}

/// Every row the release gate refuses for `reviewed`, by kind. Rows are in the order of the
/// report's rows within each kind, kinds in the order the gate runs its checks.
pub fn gate_holds(reviewed: &ReviewedReport) -> ExportGateView {
    gate_holds_with_shown(reviewed, &std::collections::HashMap::new())
}

/// [`gate_holds`], and also every row the exports SHOW at critical or high (`shown_major`, the Row
/// ids of [`crate::xlsx_export::shown_major_site_ids_of`] with their tier) whatever its stored
/// severity says: the release gate holds those rows to a decision, so the panel and the review
/// screens list them too (#615, #1133).
pub fn gate_holds_with_shown(
    reviewed: &ReviewedReport,
    shown_major: &std::collections::HashMap<String, needs_decision::Why>,
) -> ExportGateView {
    let findings = &reviewed.report().findings;
    let discarded = &reviewed.report().discarded;

    let mut rows: Vec<HeldRow> = Vec::new();
    rows.extend(
        junk::undecided_junk(findings, reviewed).map(|f| held_row(f, HoldReason::JunkContent, "")),
    );
    rows.extend(
        evidence::undecided_unverified(findings, reviewed)
            .map(|f| held_row(f, HoldReason::EvidenceUnverified, "")),
    );
    rows.extend(
        held::undecided_restored(findings, reviewed)
            .map(|f| held_row(f, HoldReason::RestoredWithoutDecision, "")),
    );
    rows.extend(
        held::undecided_split_out(findings, reviewed)
            .map(|f| held_row(f, HoldReason::SplitOutWithoutDecision, "")),
    );
    rows.extend(findings.iter().filter_map(|f| {
        let why = reviewed.check_on(&f.site_key)?.problem()?;
        Some(held_row(f, HoldReason::CheckUnfinished, why))
    }));
    rows.extend(
        engine_check::uncorrected_no(findings, reviewed)
            .into_iter()
            .map(|f| held_row(f, HoldReason::EngineCheckNoWithoutCorrection, "")),
    );
    rows.extend(
        engine_check::uncorrected_no_thrown_out(discarded, reviewed)
            .into_iter()
            .map(|f| {
                held_row(
                    f,
                    HoldReason::EngineCheckNoWithoutCorrection,
                    "Engine Check said No to throwing it out, no correction yet",
                )
            }),
    );

    // Merges and group decisions are checked against the decision records the package prints.
    let records = decision_rows(reviewed);
    let merges = held::Merges::of(&records);
    let by_key: HashMap<&str, &Finding> =
        findings.iter().map(|f| (f.site_key.as_str(), f)).collect();
    let mut merged_without_decision: Vec<HeldRow> = findings
        .iter()
        .filter_map(|f| merged_target(f).map(|target| (f, target)))
        .filter(|(f, target)| !merges.back(&site_id(&f.site_key), &site_id(target)))
        .map(|(f, target)| {
            let label = by_key
                .get(target)
                .map_or_else(String::new, |t| format!("{}:{}", t.path, t.line));
            held_row(f, HoldReason::MergedWithoutDecision, label)
        })
        .collect();

    // Outside review item 2 and #1133: a major row and an unsure row need a decision of their
    // own. A row another check already lists (a merge with no decision record included) is listed
    // once, under that check's reason: one decision clears both.
    let mut listed: std::collections::HashSet<String> = rows
        .iter()
        .chain(&merged_without_decision)
        .map(|r| r.key.clone())
        .collect();
    let shown_refs: std::collections::HashMap<&str, needs_decision::Why> = shown_major
        .iter()
        .map(|(id, why)| (id.as_str(), *why))
        .collect();
    for (f, why) in needs_decision::undecided_as_shown(findings, reviewed, &shown_refs) {
        if listed.insert(f.site_key.clone()) {
            let reason = match why {
                needs_decision::Why::Critical => HoldReason::CriticalWithoutDecision,
                needs_decision::Why::High => HoldReason::HighWithoutDecision,
                needs_decision::Why::Unsure => HoldReason::UnsureWithoutDecision,
            };
            rows.push(held_row(f, reason, ""));
        }
    }
    let stopped = needs_decision::stopped_group_decisions(findings, reviewed, &shown_refs);
    for row in rows.iter_mut().chain(&mut merged_without_decision) {
        row.stopped = stopped.get(&row.key).copied();
        // Without these words the list says "no decision" of a row the reviewer did decide.
        let what = match row.reason {
            HoldReason::CriticalWithoutDecision => "critical",
            HoldReason::HighWithoutDecision => "high",
            HoldReason::UnsureWithoutDecision => "the finder was unsure",
            HoldReason::EvidenceUnverified => "evidence unverified",
            _ => continue,
        };
        if let Some(why) = row.stopped {
            row.detail = format!("{what}, {}", why.decide_again());
        }
    }

    let by_site_id: HashMap<String, &str> = findings
        .iter()
        .map(|f| (site_id(&f.site_key), f.site_key.as_str()))
        .collect();
    let mut gaps: Vec<NodeDecisionGap> = Vec::new();
    for gap in held::group_decision_gaps(&records) {
        let key = by_site_id
            .get(&gap.site_id)
            .map_or_else(|| gap.site_id.clone(), |k| (*k).to_string());
        match gaps.iter_mut().find(|g| g.decision_id == gap.decision_id) {
            Some(existing) => existing.missing.push(key),
            None => gaps.push(NodeDecisionGap {
                decision_id: gap.decision_id,
                node_id: gap.node_id,
                missing: vec![key],
            }),
        }
    }

    // What the panel names each held row by (#613), from the sources the package reads: its own
    // Fix (`FixIndex::fix_id_of`, by row, so a rule group split by repository under #612 names the
    // row's repository's Fix), and the library rule it was fitted to (`rule_fit::fitted_rule`,
    // #616, #696). Read over the kept rows and the rows the engine threw out (an Engine Check No
    // on a thrown-out row is held too).
    let held_keys: std::collections::HashSet<&str> = rows
        .iter()
        .chain(&merged_without_decision)
        .map(|r| r.key.as_str())
        .collect();
    let held_findings: Vec<&Finding> = findings
        .iter()
        .chain(discarded.iter())
        .filter(|f| held_keys.contains(f.site_key.as_str()))
        .collect();
    // The Fix index (a merge over every row for an older stored tree) only when a row is held:
    // the shell reads the gate on every refresh, and a finished review holds nothing.
    let (fixes, fix_homes) = if held_findings.is_empty() {
        Default::default()
    } else {
        let fix_index =
            crate::review_tree::FixIndex::new(reviewed.report().tree.as_ref(), findings);
        #[cfg(test)]
        FIX_INDEX_BUILDS.with(|n| n.set(n.get() + 1));
        let fixes: std::collections::BTreeMap<String, String> = held_findings
            .iter()
            .filter_map(|f| {
                let id = fix_index.fix_id_of(f);
                (!id.is_empty()).then(|| {
                    (
                        f.site_key.clone(),
                        format!("{}{id}", crate::review_tree::FIX_PREFIX),
                    )
                })
            })
            .collect();
        // Each listed Fix's home Area: the Area of the row at its first place among ALL its
        // places (the Fix's places are sorted by repository, file and line), held or not.
        let area_at: HashMap<(&str, &str, usize, &str), &str> = findings
            .iter()
            .filter_map(|f| {
                Some((
                    (
                        f.repo.as_str(),
                        f.path.as_str(),
                        f.line,
                        f.group_path.get(2)?.as_str(),
                    ),
                    f.group_path.first()?.as_str(),
                ))
            })
            .collect();
        // Each Fix by its node id, worked out once: a scan per listed Fix is quadratic when a
        // live review holds many rows.
        let fix_by_id: HashMap<String, _> =
            fix_index.fixes().iter().map(|n| (n.node_id(), n)).collect();
        let fix_homes: std::collections::BTreeMap<String, String> = fixes
            .values()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .filter_map(|fix| {
                let node = *fix_by_id.get(fix.as_str())?;
                let first = node.places.first()?;
                let area = node.members.iter().find_map(|m| {
                    area_at
                        .get(&(
                            first.repo.as_str(),
                            first.path.as_str(),
                            first.line,
                            m.as_str(),
                        ))
                        .copied()
                })?;
                Some((fix.clone(), area.to_string()))
            })
            .collect();
        (fixes, fix_homes)
    };
    let fitted_rules: std::collections::BTreeMap<String, String> = held_findings
        .iter()
        .filter_map(|f| {
            crate::rule_fit::fitted_rule(f).map(|r| (f.site_key.clone(), r.to_string()))
        })
        .collect();
    // A run that did not complete is refused as a client package whatever its rows (#582): the
    // panel says so in one line.
    let incomplete_run = reviewed.report().incomplete_reasons();
    let report = reviewed.report();
    let open_checks = report
        .findings
        .iter()
        .filter(|f| reviewed.open_check(f).is_some())
        .count();
    ExportGateView {
        open_checks,
        fix_homes,
        incomplete_run,
        fitted_rules,
        fixes,
        held: rows,
        merged_without_decision,
        node_decisions_missing_members: gaps,
        needs_own_decision: Vec::new(),
        corpus_problem: None,
        split_rules: split_rules::split_rules(reviewed)
            .into_iter()
            .map(|(repo, rule_id)| camerata_api_types::review_view::SplitRuleHold { repo, rule_id })
            .collect(),
    }
}
