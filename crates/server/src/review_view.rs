//! The review read model's composer (review UI spec sections 4 to 10; work order WO9c).
//!
//! [`ReviewComposer`] takes the reviewed report (the sealed report with the reviewer's overlay
//! applied, [`crate::report_export::apply_overlay`]) and the stores' state, and returns the typed
//! views of [`camerata_api_types::review_view`]: the shell, the tree, one node's sites, the queue,
//! the Engine Check lane, the export gate and the settings. It is pure: no model call, no write,
//! no clock. The routes ([`crate::routes`]'s `review_routes`) load the inputs and hand them over.
//!
//! # One source
//!
//! Every view is built from the [`ReviewedReport`] and nothing else, the rule the exports follow
//! (design WO9). A screen therefore cannot show a row, a decision or a count the exports do not.
//! The export gate view in particular is derived from the release gate's own refusal functions
//! ([`crate::release_gate::holds`]), not from a second copy of its rules.
//!
//! # The line
//!
//! The escalation line is marked from the stored candidates and the project's CURRENT settings
//! ([`camerata_api_types::review::re_mark`], design A4) once, where the report is loaded
//! ([`crate::report_export::re_mark_line`]), so a changed rate or floor shows on the next read AND
//! in the next export, with no model call. The composer reads the marks it is given. "Show below the line" is a view flag on the queue request
//! and changes nothing ([`ReviewComposer::queue`], spec U5).
//!
//! # Size
//!
//! [`ReviewComposer::tree`] never lists a site: its size follows the number of nodes. Sites are
//! read one node at a time, 500 at a time ([`ReviewComposer::sites_page`], spec U1). Building the
//! index and the tree is linear in the rows and nodes (a 30,000 site run builds in well under two
//! seconds in a debug build; `tests/review_contracts.rs` records the numbers).

use std::collections::{HashMap, HashSet};

use camerata_api_types::decisions::{Decision, DecisionState};
use camerata_api_types::edits::Edit;
use camerata_api_types::project::{ReviewSettings, STAGE2_DEFAULT_MODEL};
use camerata_api_types::review::{
    re_mark, EscalationBudget, EscalationCandidate, EscalationReason,
};
use camerata_api_types::review_view::{
    EngineCheckSettingsView, EngineCheckVerdict, EscalationBudgetOutcome, EscalationBudgetReq,
    EscalationSettingsView, ExportGateView, HoldReason, LaneCounts, MovedFromView, ReviewCounts,
    ReviewSettingsView, ReviewShellView, SettingsLimits, StageModelsView, StaleSummary,
    ESCALATION_FLOOR_MAX, ESCALATION_RATE_MAX, SAMPLE_SIZE_MAX, SAMPLE_SIZE_SUGGESTED,
};

use crate::decisions::{apply_to, AppliedDecisions};
use crate::onboard::{Finding, ScanReport};
use crate::report_export::overlay::StaleEditNote;
use crate::report_export::ReviewedReport;
use crate::review_tree::{KeyLink, LinkHow, PlaceNode, ReviewTree};

mod lane;
mod queue;
mod row_words;
mod rows;
mod severity_bounds;
mod tree;

#[cfg(test)]
mod before_areas_tests;
#[cfg(test)]
mod framework_refs_place_tests;
#[cfg(test)]
mod framework_refs_tests;
#[cfg(test)]
mod needs_own_tests;
#[cfg(test)]
mod promoted_tests;
#[cfg(test)]
pub(crate) mod saved_inspection_tests;
#[cfg(test)]
mod severity_bounds_tests;
#[cfg(test)]
mod shown_mark_tests;
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) mod work_meter;

pub use tree::{decode_cursor, encode_cursor, severity_rank};

/// Everything a view is composed from. Borrowed: the composer copies nothing it does not return.
pub struct ReviewInputs<'a> {
    /// The inspection (entry id) the views are about.
    pub run_id: &'a str,
    pub engine_version: &'a str,
    pub reviewed: &'a ReviewedReport,
    /// The live (not discarded) edits of the project, oldest first.
    pub edits: &'a [Edit],
    /// The project's review settings, as they stand now.
    pub settings: &'a ReviewSettings,
    /// The scan model, the calibration model and the fix model; the group review model is read
    /// from `settings`.
    pub scan_model: &'a str,
    pub calibration_model: &'a str,
    pub fix_model: &'a str,
    /// The Engine Check verdicts given on this run, the latest per site.
    pub verdicts: &'a [EngineCheckVerdict],
    /// The sites that moved since an earlier run a decision or an edit was made on: new key to
    /// where it was, the newest run first.
    pub moved: &'a HashMap<String, Vec<MovedFromView>>,
    /// The same moves as key links, for the stale-decision standing.
    pub links: &'a [KeyLink],
    /// The rows the second look at rows ruled out while flagged has drawn on this run, kept in
    /// the Engine Check store. A drawn row stays drawn.
    pub second_look_drawn: &'a [String],
    /// The rule corpus, for the rule's severity bounds on a row. `None` shows no bounds.
    pub corpus: Option<&'a camerata_rules::RuleSet>,
}

/// Where a row sits in the report: its kept findings or the ones the engine threw out.
#[derive(Debug, Clone, Copy)]
enum RowAt {
    Kept(usize),
    ThrownOut(usize),
}

/// Everything worked out from [`ReviewInputs`] before a view is composed. It owns what it holds
/// and names rows, nodes, records and edits by where they sit in the inputs, so it can be kept
/// beside them between requests ([`crate::kept_review`]). It only means something with the inputs
/// it was built from.
pub(crate) struct ReviewIndex {
    /// Every row by site key, kept rows and thrown-out rows.
    rows: HashMap<String, RowAt>,
    /// Node id to its position in the tree's node list.
    node_at: HashMap<String, usize>,
    /// Node id to its children's positions, in tree order.
    children: HashMap<String, Vec<usize>>,
    /// What the decisions say about each site of the run.
    standings: AppliedDecisions,
    /// The live decision records by id: where each sits in the reviewed report's records.
    records: HashMap<String, usize>,
    /// The stored candidates marked again with the project's current settings.
    candidates: Vec<EscalationCandidate>,
    budget: EscalationBudget,
    candidate_at: HashMap<String, usize>,
    /// Sites any node lists as an outlier.
    outliers: HashSet<String>,
    /// Site key to its position in the tree's stored places (a place with two or more problem
    /// rows): the row that carries and the rows it carries.
    place_at: HashMap<String, usize>,
    /// Edits by site key: where each sits in the inputs' edits.
    edits_by_key: HashMap<String, Vec<usize>>,
    /// Edits the overlay did not apply, by edit id: where each sits in the reviewed report's list.
    stale_edits: HashMap<String, usize>,
    /// The rows the release gate refuses, and why (the first reason a row has).
    gate: ExportGateView,
    held: HashMap<String, HoldReason>,
    /// The site keys of the rows the gate needs a decision on, decided or not.
    needs_own: HashSet<String>,
    /// Cache of [`ReviewComposer::kept_own_after_holds`], filled on first use.
    kept_own_after_holds: std::sync::OnceLock<(HashSet<String>, HashSet<String>)>,
    /// The Engine Check verdicts by site key: where each sits in the inputs' verdicts.
    verdicts: HashMap<String, usize>,
    /// The engine's reasons to doubt each kept row, worked out once for the report.
    fp: crate::possible_false_positive::FpIndex,
    /// The other causes with a row at the same place as each kept row, worked out once.
    dup: crate::possible_duplicate::DupIndex,
    /// What checked each rule in this run: who found a row is read from it.
    ways_checked: crate::report_export::how_checked::WaysChecked,
    /// The second look at rows ruled out while flagged, worked out once on first use.
    second_look: std::sync::OnceLock<lane::SecondLook>,
    /// The Task and Fix counts, read from the counts cache once.
    headline: std::sync::OnceLock<ShellHeadline>,
}

/// The composer: a [`ReviewIndex`] over its [`ReviewInputs`], then one method per view.
pub struct ReviewComposer<'a> {
    inputs: &'a ReviewInputs<'a>,
    report: &'a ScanReport,
    tree: Option<&'a ReviewTree>,
    index: std::sync::Arc<ReviewIndex>,
    /// Where the Fix counts are kept between two reads of one report (the process-wide cache,
    /// unless a test gives its own).
    fix_counts: &'a FixCountsCache,
}

impl ReviewIndex {
    /// Index the inputs. Linear in the rows, the nodes and the records.
    pub(crate) fn new(inputs: &ReviewInputs<'_>) -> Self {
        let report = inputs.reviewed.report().as_scan_report();
        let tree = report.tree.as_ref();
        let mut rows: HashMap<String, RowAt> =
            HashMap::with_capacity(report.findings.len() + report.discarded.len());
        for (i, f) in report.discarded.iter().enumerate() {
            rows.insert(f.site_key.clone(), RowAt::ThrownOut(i));
        }
        for (i, f) in report.findings.iter().enumerate() {
            rows.insert(f.site_key.clone(), RowAt::Kept(i));
        }

        let mut node_at = HashMap::new();
        let mut children: HashMap<String, Vec<usize>> = HashMap::new();
        let mut outliers = HashSet::new();
        if let Some(t) = tree {
            for (i, n) in t.nodes.iter().enumerate() {
                node_at.insert(n.id.clone(), i);
                if let Some(p) = n.parent.as_ref() {
                    children.entry(p.clone()).or_default().push(i);
                }
                outliers.extend(n.outliers.iter().map(|o| o.key.clone()));
            }
        }

        let mut place_at: HashMap<String, usize> = HashMap::new();
        if let Some(t) = tree {
            for (i, p) in t.places.iter().enumerate() {
                place_at.extend(p.members.iter().map(|m| (m.clone(), i)));
            }
        }

        let records: HashMap<String, usize> = inputs
            .reviewed
            .records()
            .iter()
            .enumerate()
            .map(|(i, d)| (d.id.clone(), i))
            .collect();
        let mut standings = match tree {
            Some(t) => apply_to(t, inputs.reviewed.records(), inputs.links),
            None => AppliedDecisions::default(),
        };

        // The line as the report carries it: the loader marked it from the project's settings
        // before the overlay ([`crate::report_export::re_mark_line`]), the same marks the exports
        // ship, so this reads them and moves nothing.
        let candidates = tree.map(|t| t.candidates.clone()).unwrap_or_default();
        let budget = tree.map_or_else(
            || {
                EscalationBudget::compute(
                    inputs.settings.escalation_rate_per_kloc,
                    inputs.settings.escalation_floor,
                    report.code_lines,
                )
            },
            |t| t.budget,
        );
        let candidate_at = candidates
            .iter()
            .enumerate()
            .map(|(i, c)| (c.key.clone(), i))
            .collect();

        let stale_edits: HashMap<String, usize> = inputs
            .reviewed
            .stale_edits()
            .iter()
            .enumerate()
            .map(|(i, s)| (s.edit.id.clone(), i))
            .collect();
        // An edit belongs to the row of its own key. A stale edit whose site is no longer a row
        // belongs to the row the engine found that site moved to (the same old-to-new links the
        // decisions' stale standing reads), so the moved row shows it.
        let moved_to: HashMap<&str, &str> = inputs
            .links
            .iter()
            .filter(|l| l.how == LinkHow::Moved)
            .map(|l| (l.old_key.as_str(), l.new_key.as_str()))
            .collect();
        let mut edits_by_key: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, e) in inputs.edits.iter().enumerate() {
            let own = e.key.as_str();
            let key = if stale_edits.contains_key(e.id.as_str()) && !rows.contains_key(own) {
                moved_to
                    .get(own)
                    .copied()
                    .filter(|new| rows.contains_key(*new))
                    .unwrap_or(own)
            } else {
                own
            };
            edits_by_key.entry(key.to_string()).or_default().push(i);
        }

        // What the release gate refuses, from its own refusal functions (the Engine Check's
        // pending No among them: the reviewed report carries the store's evidence).
        let shown = crate::xlsx_export::shown_major_site_ids_of(inputs.reviewed, inputs.corpus);
        let mut gate =
            crate::release_gate::holds::gate_holds_with_shown(inputs.reviewed, &shown.ids);
        let needs_own = crate::release_gate::needs_decision::needs_own_decision_keys(
            &report.findings,
            &shown.keys,
        );
        standings.stop_what_the_gate_does_not_count(&gate);
        // The Queue leaves each of these rows alone in a group action: one set, from the gate's
        // own rule, for every screen.
        gate.needs_own_decision = {
            let mut keys: Vec<String> = needs_own.iter().cloned().collect();
            keys.sort();
            keys
        };
        let mut held: HashMap<String, HoldReason> = HashMap::new();
        for h in gate.held.iter().chain(&gate.merged_without_decision) {
            held.entry(h.key.clone()).or_insert(h.reason);
        }
        let verdicts = inputs
            .verdicts
            .iter()
            .enumerate()
            .map(|(i, v)| (v.key.clone(), i))
            .collect();

        Self {
            rows,
            node_at,
            children,
            standings,
            records,
            candidates,
            budget,
            candidate_at,
            outliers,
            place_at,
            edits_by_key,
            stale_edits,
            gate,
            held,
            needs_own,
            kept_own_after_holds: std::sync::OnceLock::new(),
            verdicts,
            fp: crate::possible_false_positive::FpIndex::new(&report.findings),
            dup: crate::possible_duplicate::DupIndex::new(
                tree,
                &report.findings,
                report.ledger.duplicate_checks(),
            ),
            ways_checked: crate::report_export::how_checked::ways_checked(report),
            second_look: std::sync::OnceLock::new(),
            headline: std::sync::OnceLock::new(),
        }
    }
}

impl<'a> ReviewComposer<'a> {
    /// The composer with its own Fix counts cache (a test reads hits and misses from it).
    #[cfg(test)]
    pub(crate) fn with_fix_counts_cache(mut self, cache: &'a FixCountsCache) -> Self {
        self.fix_counts = cache;
        self
    }

    /// Index the inputs ([`ReviewIndex::new`]) and compose over them.
    pub fn new(inputs: &'a ReviewInputs<'a>) -> Self {
        Self::over(inputs, std::sync::Arc::new(ReviewIndex::new(inputs)))
    }

    /// Compose over `inputs` with the index already built from them.
    pub(crate) fn over(inputs: &'a ReviewInputs<'a>, index: std::sync::Arc<ReviewIndex>) -> Self {
        let report = inputs.reviewed.report().as_scan_report();
        Self {
            inputs,
            report,
            tree: report.tree.as_ref(),
            index,
            fix_counts: &FIX_COUNTS_CACHE,
        }
    }

    /// The row with site key `key`, kept or thrown out.
    fn row(&self, key: &str) -> Option<&'a Finding> {
        Some(match *self.index.rows.get(key)? {
            RowAt::Kept(i) => &self.report.findings[i],
            RowAt::ThrownOut(i) => &self.report.discarded[i],
        })
    }

    /// The live decision record with this id.
    fn record(&self, id: &str) -> Option<&'a Decision> {
        let at = *self.index.records.get(id)?;
        Some(&self.inputs.reviewed.records()[at])
    }

    /// The live edits of the row or node with this key, oldest first.
    fn edits_of(&self, key: &str) -> impl DoubleEndedIterator<Item = &'a Edit> + '_ {
        let at = self.index.edits_by_key.get(key);
        at.into_iter().flatten().map(|i| &self.inputs.edits[*i])
    }

    /// Why the overlay did not apply the edit with this id, when it did not.
    fn stale_edit(&self, edit_id: &str) -> Option<&'a StaleEditNote> {
        let at = *self.index.stale_edits.get(edit_id)?;
        Some(&self.inputs.reviewed.stale_edits()[at])
    }

    /// The Engine Check verdict in force on the row with this key.
    fn verdict(&self, key: &str) -> Option<&'a EngineCheckVerdict> {
        let at = *self.index.verdicts.get(key)?;
        Some(&self.inputs.verdicts[at])
    }

    /// What the decisions say about each site, as the views show it (#1012).
    pub(crate) fn standings(&self) -> &AppliedDecisions {
        &self.index.standings
    }

    /// The place a site is a member of, when it shares its place with another problem row.
    fn place_of(&self, key: &str) -> Option<&'a PlaceNode> {
        let tree = self.tree?;
        self.index.place_at.get(key).map(|i| &tree.places[*i])
    }

    /// Whether the decision on a site now takes it off the client's action list (False positive
    /// or Ignored). A group's decision that does not count any more is read too: the row heads or
    /// leaves its place by the record in force, as the routes and the gate read it.
    fn is_closed(&self, key: &str) -> bool {
        let standing = self.index.standings.get(key);
        let in_force = standing.and_then(|s| s.in_force());
        in_force.is_some_and(|d| d.state.is_closing())
    }

    /// The row that heads `place` now (#333): the stored carrier while it is open, else the first
    /// member, in the place's own order (best first), with no closing ruling: the ONE promoted
    /// row. When every member is closed the stored carrier heads it, as before.
    /// [`PlaceNode::head`], the one meaning the route, the export and the gate read too.
    fn head_of(&self, place: &PlaceNode) -> String {
        place.head(&|m: &str| self.is_closed(m)).to_string()
    }

    /// The rows the head of `place` carries: every other member while the stored carrier heads it;
    /// once a promoted row heads it, only the open ones (a rule ruled out by name is carried by
    /// nothing).
    fn carried_now(&self, place: &PlaceNode) -> Vec<String> {
        let head = self.head_of(place);
        let promoted = head != place.carrier;
        place
            .members
            .iter()
            .filter(|m| **m != head && !(promoted && self.is_closed(m)))
            .cloned()
            .collect()
    }

    /// The escalation line as it stands under the project's current settings.
    pub fn budget(&self) -> &EscalationBudget {
        &self.index.budget
    }

    /// The stored candidates, marked again with the current settings, in global rank order.
    pub fn candidates(&self) -> &[EscalationCandidate] {
        &self.index.candidates
    }

    /// The candidate for a site, when the group reviewer wanted it escalated.
    fn candidate(&self, key: &str) -> Option<&EscalationCandidate> {
        self.index
            .candidate_at
            .get(key)
            .map(|i| &self.index.candidates[*i])
    }

    fn group_reviewed(&self) -> bool {
        self.tree.is_some_and(|t| t.group_reviewed)
    }

    /// The commit each repo was inspected at, from the inspection's own record. A repo with no
    /// recorded commit is left out (the viewer then reads the checkout).
    fn audited_shas(&self) -> std::collections::BTreeMap<String, String> {
        self.report
            .provenance
            .audited_refs
            .iter()
            .filter_map(|a| {
                a.sha
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map(|s| (a.repo.clone(), s.to_string()))
            })
            .collect()
    }

    // ── section 4: the shell ──────────────────────────────────────────────────────────────

    /// `GET /api/projects/:id/review`.
    pub fn shell(&self) -> ReviewShellView {
        let mut counts = ReviewCounts {
            total: self.report.findings.len(),
            ..ReviewCounts::default()
        };
        let mut stale = StaleSummary {
            stale_edits: self.inputs.reviewed.stale_edits().len(),
            ..StaleSummary::default()
        };
        for f in &self.report.findings {
            let standing = self.index.standings.get(&f.site_key);
            let decision = standing.and_then(|s| s.decision.as_ref());
            let waits_for_the_client = decision.is_some_and(|d| {
                let record = self.record(&d.decision_id);
                d.state == DecisionState::Ignored
                    && record.is_none_or(|r| r.confirmed_by_client.is_none())
            });
            counts.awaiting_client += usize::from(waits_for_the_client);
            match decision.map(|d| &d.state) {
                None => counts.unresolved += 1,
                Some(DecisionState::Confirmed) => counts.confirmed += 1,
                Some(DecisionState::Ignored) => counts.ignored += 1,
                Some(DecisionState::FalsePositive) => counts.false_positive += 1,
                Some(DecisionState::TechDebtNow | DecisionState::TechDebtLater) => {
                    counts.tech_debt += 1;
                }
                Some(DecisionState::MergedInto(_)) => counts.merged += 1,
                // A restore is not a ruling; the standing never carries one.
                Some(DecisionState::EngineRestored) => counts.unresolved += 1,
            }
            if let Some(s) = standing {
                stale.stale_decisions += usize::from(s.stale.is_some());
                stale.new_since_decision += usize::from(s.new_since_decision.is_some());
            }
            stale.moved += usize::from(self.inputs.moved.contains_key(&f.site_key));
        }
        counts.held = self.index.gate.rows_needing_a_decision();

        let sample = self.sample();
        let second_look = self.second_look();
        let headline = self.headline();
        ReviewShellView {
            run_id: self.inputs.run_id.to_string(),
            engine_version: self.inputs.engine_version.to_string(),
            counts,
            fixes: headline.fixes,
            tasks: headline.tasks,
            budget: self.index.budget,
            lanes: LaneCounts {
                tree_undecided: counts.unresolved,
                escalations: self.queue_groups().iter().filter(|g| g.escalated).count(),
                engine_check: sample.drawn() + second_look.cards.len(),
                engine_check_off: self.inputs.settings.sample_size_per_run == 0
                    && second_look.cards.is_empty(),
                flat_rows: counts.total,
            },
            export_gate: self.index.gate.clone(),
            stale,
            group_reviewed: self.group_reviewed(),
            audited_shas: self.audited_shas(),
            // The route marks an earlier inspection; the composer cannot tell (#790).
            read_only: false,
        }
    }

    /// The Task and Fix counts of the report, as the client package states them (#703, #626).
    /// Working them out walks the whole report (a row partition, a Fix fold and the Task rules),
    /// so the answer is kept by what it depends on and worked out again only when a decision, an
    /// edit, a new run or the corpus changes it.
    fn headline(&self) -> ShellHeadline {
        *self.index.headline.get_or_init(|| self.counted_headline())
    }

    fn counted_headline(&self) -> ShellHeadline {
        let key = fix_counts_key(
            self.inputs.reviewed,
            self.inputs.corpus,
            self.inputs.engine_version,
        );
        self.fix_counts.get_or_walk(key, || {
            let c = crate::report_export::report_counts(
                self.inputs.reviewed,
                self.inputs.corpus,
                &crate::report_export::ReportOptions::default(),
            );
            ShellHeadline {
                fixes: camerata_api_types::review_view::FixHeadline {
                    to_do: c.fixes.to_do,
                    critical: c.fixes.by_severity.critical,
                    high: c.fixes.by_severity.high,
                    medium: c.fixes.by_severity.medium,
                    low: c.fixes.by_severity.low,
                    accepted: c.fixes.accepted,
                },
                tasks: camerata_api_types::review_view::TaskHeadline {
                    total: c.tasks.total,
                    critical: c.tasks.by_severity.critical,
                    high: c.tasks.by_severity.high,
                    medium: c.tasks.by_severity.medium,
                    low: c.tasks.by_severity.low,
                },
            }
        })
    }

    // ── section 10: the export gate ───────────────────────────────────────────────────────

    /// `GET /api/projects/:id/review/export-gate`.
    pub fn export_gate(&self) -> ExportGateView {
        self.index.gate.clone()
    }

    /// The rows the gate refuses, as the held lookup the row builder reads.
    fn hold_of(&self, key: &str) -> Option<HoldReason> {
        self.index.held.get(key).copied()
    }

    /// The rows the current holds leave open to apply-to-kept for a decision on `node_id`: the
    /// same check the apply route makes ([`crate::release_gate::holds::kept_out_for_node`]),
    /// worked out once for each scope kind (a Fix or rule group, every other node).
    fn kept_own_after_holds(&self, node_id: &str) -> &HashSet<String> {
        let (fix, other) = self.index.kept_own_after_holds.get_or_init(|| {
            let fix = crate::release_gate::holds::kept_out_for_node(
                self.inputs.reviewed,
                "fix:",
                self.inputs.corpus,
            )
            .kept_own;
            let other = crate::release_gate::holds::kept_out_for_node(
                self.inputs.reviewed,
                "rule:",
                self.inputs.corpus,
            )
            .kept_own;
            (fix, other)
        });
        if crate::release_gate::needs_decision::is_fix_scope(node_id) {
            fix
        } else {
            other
        }
    }

    // ── section 9: settings ───────────────────────────────────────────────────────────────

    /// `GET /api/projects/:id/review/settings`.
    pub fn settings(&self) -> ReviewSettingsView {
        let s = self.inputs.settings;
        let group_review = if s.group_review_model.trim().is_empty() {
            STAGE2_DEFAULT_MODEL.to_string()
        } else {
            s.group_review_model.clone()
        };
        ReviewSettingsView {
            stage_models: StageModelsView {
                scan: self.inputs.scan_model.to_string(),
                calibration: self.inputs.calibration_model.to_string(),
                group_review,
                fix: self.inputs.fix_model.to_string(),
                finder_model: s.finder_model.clone(),
                rule_fit: s.rule_fit_model.clone(),
                duplicate_check: s.dup_check_model.clone(),
                clone_judge: s.clone_judge_model.clone(),
                finder: s.finder.as_str().to_string(),
            },
            escalation: EscalationSettingsView {
                rate_per_kloc: s.escalation_rate_per_kloc,
                floor: s.escalation_floor,
                counted_lines: self.index.budget.counted_lines,
                budget: self.index.budget,
                over_budget_reasons: s.over_budget_reasons.clone(),
            },
            engine_check: EngineCheckSettingsView {
                sample_size_per_run: s.sample_size_per_run,
                suggested: SAMPLE_SIZE_SUGGESTED,
            },
            limits: SettingsLimits {
                rate_max: ESCALATION_RATE_MAX,
                floor_max: ESCALATION_FLOOR_MAX,
                sample_max: SAMPLE_SIZE_MAX,
            },
        }
    }

    /// The line before and after `req`, with no write: marks the stored candidates again under the
    /// proposed rate, floor and over-budget reasons ([`re_mark`]) and counts what crossed the line.
    /// `applied` is what the caller did with it; the composer never writes.
    pub fn budget_outcome(
        &self,
        req: &EscalationBudgetReq,
        applied: bool,
    ) -> EscalationBudgetOutcome {
        let mut candidates = self.tree.map(|t| t.candidates.clone()).unwrap_or_default();
        let mut after = EscalationBudget::compute(
            req.rate_per_kloc,
            req.floor,
            self.index.budget.counted_lines,
        );
        re_mark(&mut candidates, &mut after, &req.over_budget_reasons);
        let (mut moved_above, mut moved_below) = (0, 0);
        for new in &candidates {
            let was = self.candidate(&new.key).is_some_and(|c| c.escalated);
            match (was, new.escalated) {
                (false, true) => moved_above += 1,
                (true, false) => moved_below += 1,
                _ => {}
            }
        }
        EscalationBudgetOutcome {
            applied,
            before: self.index.budget,
            after,
            moved_above,
            moved_below,
        }
    }

    /// The reasons that may exceed the budget under the current settings.
    fn over_budget_reasons(&self) -> Vec<EscalationReason> {
        self.inputs.settings.over_budget_reasons.clone()
    }
}

/// How many reports' Fix counts a cache keeps at once (the newest stay).
const FIX_COUNTS_CACHE_ENTRIES: usize = 8;

/// The headline counts of one report: its Tasks, and the Fixes they cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ShellHeadline {
    pub(crate) fixes: camerata_api_types::review_view::FixHeadline,
    pub(crate) tasks: camerata_api_types::review_view::TaskHeadline,
}

/// The Task and Fix counts of recent reports, each under the SHA-256 digest of what the counts
/// depend on ([`fix_counts_key`]). A hit is an equal digest, so a stale answer needs a hash
/// collision of a strong hash.
pub(crate) struct FixCountsCache {
    entries: std::sync::Mutex<Vec<([u8; 32], ShellHeadline)>>,
    /// How many times the report was walked to work the counts out (a test reads hits and misses).
    walks: std::sync::atomic::AtomicUsize,
}

static FIX_COUNTS_CACHE: FixCountsCache = FixCountsCache::new();

impl FixCountsCache {
    pub(crate) const fn new() -> Self {
        Self {
            entries: std::sync::Mutex::new(Vec::new()),
            walks: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn get_or_walk(&self, key: [u8; 32], walk: impl FnOnce() -> ShellHeadline) -> ShellHeadline {
        let lock = || {
            self.entries
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        };
        if let Some(hit) = lock().iter().find(|(k, _)| *k == key).map(|(_, v)| *v) {
            return hit;
        }
        self.walks
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let headline = walk();
        let mut entries = lock();
        if entries.len() >= FIX_COUNTS_CACHE_ENTRIES {
            entries.remove(0);
        }
        entries.push((key, headline));
        headline
    }

    /// How many times the report was walked.
    #[cfg(test)]
    pub(crate) fn walks(&self) -> usize {
        self.walks.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// What the Task and Fix counts depend on, as a SHA-256 digest: the engine version, the run, the
/// corpus, every row's identity, place, severity, status, hold, the tool that found it and the
/// tool's own fix word (a Task of tool-fixable lint is drawn from them), the tree's stored Fix
/// membership, and
/// every decision's state. A decision, an edit, a restore, a regroup or a new run changes a row, a
/// disposition or the Fixes, so it changes the key; nothing else reaches the counts. Each field is
/// written with its length, so two different inputs cannot give the same bytes. It reads no client
/// text beyond the rows' own place and rule, so it costs a pass over the rows and no more.
fn fix_counts_key(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    engine_version: &str,
) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    let mut put = |text: &str| {
        h.update((text.len() as u64).to_le_bytes());
        h.update(text.as_bytes());
    };
    let report = reviewed.report();
    put(engine_version);
    put(report.run_id.as_deref().unwrap_or(""));
    put(&corpus
        .map(camerata_rules::corpus_version)
        .unwrap_or_default());
    put(&report.findings.len().to_string());
    for f in &report.findings {
        for part in [
            f.site_key.as_str(),
            &f.rule_id,
            &f.repo,
            &f.path,
            &f.line.to_string(),
            &f.severity,
            &f.status,
            if f.needs_review { "held" } else { "open" },
            &f.group_path.join("\u{1f}"),
            f.kind.as_ref().map_or("none", |k| k.tag()),
            &f.also_matches.join("\u{1f}"),
            f.preview_tool.as_deref().unwrap_or(""),
            match f.tool_fixable {
                Some(true) => "fixable",
                Some(false) => "not-fixable",
                None => "no-word",
            },
        ] {
            put(part);
        }
    }
    put(&report.discarded.len().to_string());
    // The Fixes the tree stores: which sub-groups each holds, and its repository.
    if let Some(tree) = report.tree.as_ref() {
        for fx in &tree.fixes {
            put(&fx.id);
            put(&fx.repo);
            put(&fx.members.join("\u{1f}"));
        }
    }
    let mut decided: Vec<(&String, String)> = reviewed
        .dispositions()
        .iter()
        .map(|(k, v)| (k, format!("{v:?}")))
        .collect();
    decided.sort();
    for (k, v) in decided {
        put(k);
        put(&v);
    }
    for edit in reviewed.applied_edits() {
        put(&edit.id);
    }
    h.finalize().into()
}
