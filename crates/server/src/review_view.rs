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
mod rows;
mod severity_bounds;
mod tree;

#[cfg(test)]
mod needs_own_tests;
#[cfg(test)]
mod promoted_tests;
#[cfg(test)]
mod severity_bounds_tests;
#[cfg(test)]
mod tasks_tests;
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
    /// where it was.
    pub moved: &'a HashMap<String, MovedFromView>,
    /// The same moves as key links, for the stale-decision standing.
    pub links: &'a [KeyLink],
    /// The rows the second look at rows ruled out while flagged has drawn on this run, kept in
    /// the Engine Check store. A drawn row stays drawn.
    pub second_look_drawn: &'a [String],
    /// The rule corpus, for the rule's severity bounds on a row. `None` shows no bounds.
    pub corpus: Option<&'a camerata_rules::RuleSet>,
}

/// The composer: indexes built once from [`ReviewInputs`], then one method per view.
pub struct ReviewComposer<'a> {
    inputs: &'a ReviewInputs<'a>,
    report: &'a ScanReport,
    tree: Option<&'a ReviewTree>,
    /// Every row by site key, kept rows and thrown-out rows.
    rows: HashMap<&'a str, &'a Finding>,
    /// Node id to its position in the tree's node list.
    node_at: HashMap<&'a str, usize>,
    /// Node id to its children's positions, in tree order.
    children: HashMap<&'a str, Vec<usize>>,
    /// What the decisions say about each site of the run.
    standings: AppliedDecisions,
    /// The live decision records by id.
    records: HashMap<&'a str, &'a Decision>,
    /// The stored candidates marked again with the project's current settings.
    candidates: Vec<EscalationCandidate>,
    budget: EscalationBudget,
    candidate_at: HashMap<String, usize>,
    /// Sites any node lists as an outlier.
    outliers: HashSet<&'a str>,
    /// Site key to its position in the tree's stored places (a place with two or more problem
    /// rows): the row that carries and the rows it carries.
    place_at: HashMap<&'a str, usize>,
    /// Edits by site key.
    edits_by_key: HashMap<&'a str, Vec<&'a Edit>>,
    /// Edits the overlay did not apply, by edit id.
    stale_edits: HashMap<&'a str, &'a StaleEditNote>,
    /// The rows the release gate refuses, and why (the first reason a row has).
    gate: ExportGateView,
    held: HashMap<String, HoldReason>,
    /// The site keys of the rows the gate needs a decision on, decided or not.
    needs_own: std::collections::HashSet<String>,
    verdicts: HashMap<&'a str, &'a EngineCheckVerdict>,
    /// The engine's reasons to doubt each kept row, worked out once for the report.
    fp: crate::possible_false_positive::FpIndex,
    /// The other causes with a row at the same place as each kept row, worked out once.
    dup: crate::possible_duplicate::DupIndex,
    /// The second look at rows ruled out while flagged, worked out once on first use.
    second_look: std::cell::OnceCell<lane::SecondLook>,
    /// Where the Fix counts are kept between two reads of one report (the process-wide cache,
    /// unless a test gives its own).
    fix_counts: &'a FixCountsCache,
}

impl<'a> ReviewComposer<'a> {
    /// The composer with its own Fix counts cache (a test reads hits and misses from it).
    #[cfg(test)]
    pub(crate) fn with_fix_counts_cache(mut self, cache: &'a FixCountsCache) -> Self {
        self.fix_counts = cache;
        self
    }

    /// Index the inputs. Linear in the rows, the nodes and the records.
    pub fn new(inputs: &'a ReviewInputs<'a>) -> Self {
        let report = inputs.reviewed.report().as_scan_report();
        let tree = report.tree.as_ref();
        let mut rows: HashMap<&str, &Finding> =
            HashMap::with_capacity(report.findings.len() + report.discarded.len());
        for f in report.discarded.iter().chain(&report.findings) {
            rows.insert(f.site_key.as_str(), f);
        }

        let mut node_at = HashMap::new();
        let mut children: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut outliers = HashSet::new();
        if let Some(t) = tree {
            for (i, n) in t.nodes.iter().enumerate() {
                node_at.insert(n.id.as_str(), i);
                if let Some(p) = n.parent.as_deref() {
                    children.entry(p).or_default().push(i);
                }
                outliers.extend(n.outliers.iter().map(|o| o.key.as_str()));
            }
        }

        let mut place_at: HashMap<&str, usize> = HashMap::new();
        if let Some(t) = tree {
            for (i, p) in t.places.iter().enumerate() {
                place_at.extend(p.members.iter().map(|m| (m.as_str(), i)));
            }
        }

        let records: HashMap<&str, &Decision> = inputs
            .reviewed
            .records()
            .iter()
            .map(|d| (d.id.as_str(), d))
            .collect();
        let standings = match tree {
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

        let stale_edits: HashMap<&str, &StaleEditNote> = inputs
            .reviewed
            .stale_edits()
            .iter()
            .map(|s| (s.edit.id.as_str(), s))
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
        let mut edits_by_key: HashMap<&str, Vec<&Edit>> = HashMap::new();
        for e in inputs.edits {
            let own = e.key.as_str();
            let key = if stale_edits.contains_key(e.id.as_str()) && !rows.contains_key(own) {
                moved_to
                    .get(own)
                    .copied()
                    .filter(|new| rows.contains_key(new))
                    .unwrap_or(own)
            } else {
                own
            };
            edits_by_key.entry(key).or_default().push(e);
        }

        // What the release gate refuses, from its own refusal functions (the Engine Check's
        // pending No among them: the reviewed report carries the store's evidence).
        let shown = crate::xlsx_export::shown_critical_site_ids_of(inputs.reviewed, inputs.corpus);
        let mut gate =
            crate::release_gate::holds::gate_holds_with_shown(inputs.reviewed, &shown.ids);
        let needs_own = crate::release_gate::needs_decision::needs_own_decision_keys(
            &report.findings,
            &shown.keys,
        );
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
            .map(|v| (v.key.as_str(), v))
            .collect();

        Self {
            inputs,
            report,
            tree,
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
            verdicts,
            fp: crate::possible_false_positive::FpIndex::new(&report.findings),
            dup: crate::possible_duplicate::DupIndex::new(
                tree,
                &report.findings,
                report.ledger.duplicate_checks(),
            ),
            second_look: std::cell::OnceCell::new(),
            fix_counts: &FIX_COUNTS_CACHE,
        }
    }

    /// The row with site key `key`, kept or thrown out.
    fn row(&self, key: &str) -> Option<&'a Finding> {
        self.rows.get(key).copied()
    }

    /// The place a site is a member of, when it shares its place with another problem row.
    fn place_of(&self, key: &str) -> Option<&'a PlaceNode> {
        let tree = self.tree?;
        self.place_at.get(key).map(|i| &tree.places[*i])
    }

    /// Whether the decision on a site now takes it off the client's action list (False positive
    /// or Ignored).
    fn is_closed(&self, key: &str) -> bool {
        self.decision_of(key).is_some_and(|d| d.state.is_closing())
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
        &self.budget
    }

    /// The stored candidates, marked again with the current settings, in global rank order.
    pub fn candidates(&self) -> &[EscalationCandidate] {
        &self.candidates
    }

    /// The candidate for a site, when the group reviewer wanted it escalated.
    fn candidate(&self, key: &str) -> Option<&EscalationCandidate> {
        self.candidate_at.get(key).map(|i| &self.candidates[*i])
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
            let standing = self.standings.get(&f.site_key);
            match standing.and_then(|s| s.decision.as_ref()).map(|d| &d.state) {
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
        counts.held = self.gate.rows_needing_a_decision();

        let sample = self.sample();
        let second_look = self.second_look();
        let headline = self.headline();
        ReviewShellView {
            run_id: self.inputs.run_id.to_string(),
            engine_version: self.inputs.engine_version.to_string(),
            counts,
            fixes: headline.fixes,
            tasks: headline.tasks,
            budget: self.budget,
            lanes: LaneCounts {
                tree_undecided: counts.unresolved,
                escalations: self.queue_groups().iter().filter(|g| g.escalated).count(),
                engine_check: sample.drawn() + second_look.cards.len(),
                engine_check_off: self.inputs.settings.sample_size_per_run == 0
                    && second_look.cards.is_empty(),
                flat_rows: counts.total,
            },
            export_gate: self.gate.clone(),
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

    // ── the Tasks of the review table (#936) ────────────────────────────────────────────────

    /// `GET /api/projects/:id/review/tasks`: the Tasks of the run and the Task each row is in, for
    /// the review table's By Task view and Task column. Read-only.
    pub fn tasks(&self) -> std::sync::Arc<camerata_api_types::review_view::ReviewTasksView> {
        self.tasks_in(&TASKS_CACHE)
    }

    /// [`Self::tasks`] kept in `cache`. Drawing the Tasks walks the whole report (a row
    /// partition, a Fix fold and the Task rules), the walk the headline makes, and the table asks
    /// on every mount and every By Task press, so the answer is kept under [`tasks_key`] and drawn
    /// again only when a decision, an edit, a new run, the corpus or the tree's text changes it.
    pub(crate) fn tasks_in(
        &self,
        cache: &TasksCache,
    ) -> std::sync::Arc<camerata_api_types::review_view::ReviewTasksView> {
        let key = tasks_key(
            self.inputs.reviewed,
            self.inputs.corpus,
            self.inputs.engine_version,
        );
        cache.get_or_walk(key, || {
            std::sync::Arc::new(crate::xlsx_export::review_tasks(
                self.inputs.reviewed,
                self.inputs.corpus,
            ))
        })
    }

    // ── section 10: the export gate ───────────────────────────────────────────────────────

    /// `GET /api/projects/:id/review/export-gate`.
    pub fn export_gate(&self) -> ExportGateView {
        self.gate.clone()
    }

    /// The rows the gate refuses, as the held lookup the row builder reads.
    fn hold_of(&self, key: &str) -> Option<HoldReason> {
        self.held.get(key).copied()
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
                counted_lines: self.budget.counted_lines,
                budget: self.budget,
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
        let mut after =
            EscalationBudget::compute(req.rate_per_kloc, req.floor, self.budget.counted_lines);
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
            before: self.budget,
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

/// How many reports' answers a [`ReportCache`] keeps at once (the newest stay).
const FIX_COUNTS_CACHE_ENTRIES: usize = 8;

/// The headline counts of one report: its Tasks, and the Fixes they cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ShellHeadline {
    pub(crate) fixes: camerata_api_types::review_view::FixHeadline,
    pub(crate) tasks: camerata_api_types::review_view::TaskHeadline,
}

/// The Task and Fix counts of recent reports, each under the SHA-256 digest of what the counts
/// depend on ([`fix_counts_key`]).
pub(crate) type FixCountsCache = ReportCache<ShellHeadline>;

/// The Tasks of recent reports for the review table (#936), under [`tasks_key`]: the Fix counts'
/// digest, since the Tasks are drawn by the same walk from the same inputs, plus the tree's text,
/// since a Task's title is. Shared, so a read clones a pointer and not 30,000 site keys.
pub(crate) type TasksCache =
    ReportCache<std::sync::Arc<camerata_api_types::review_view::ReviewTasksView>>;

/// An answer worked out by walking the whole report, kept for recent reports under the SHA-256
/// digest of what it depends on ([`fix_counts_key`]). A hit is an equal digest, so a stale
/// answer needs a hash collision of a strong hash.
pub(crate) struct ReportCache<V> {
    entries: std::sync::Mutex<Vec<([u8; 32], V)>>,
    /// How many times the report was walked to work the answer out (a test reads hits and misses).
    walks: std::sync::atomic::AtomicUsize,
}

static FIX_COUNTS_CACHE: FixCountsCache = FixCountsCache::new();
static TASKS_CACHE: TasksCache = TasksCache::new();

impl<V: Clone> ReportCache<V> {
    pub(crate) const fn new() -> Self {
        Self {
            entries: std::sync::Mutex::new(Vec::new()),
            walks: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn get_or_walk(&self, key: [u8; 32], walk: impl FnOnce() -> V) -> V {
        let lock = || {
            self.entries
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        };
        if let Some(hit) = lock()
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
        {
            return hit;
        }
        self.walks
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let answer = walk();
        let mut entries = lock();
        if entries.len() >= FIX_COUNTS_CACHE_ENTRIES {
            entries.remove(0);
        }
        entries.push((key, answer.clone()));
        answer
    }

    /// How many times the report was walked.
    #[cfg(test)]
    pub(crate) fn walks(&self) -> usize {
        self.walks.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// What the review table's Tasks depend on (#936), as a SHA-256 digest: everything the counts
/// depend on ([`fix_counts_key`]), plus every tree node's id, label and cause. A Task of one Fix
/// is titled by its Fix's ticket title, "rule: cause", read from the sub-group's cause or label
/// (`tickets::ticket_title`). A recheck can rewrite that text with the rows, the decisions and the
/// Fixes unchanged (a dependency group's label and cause are rewritten from its members' captures
/// and keep their ids), and the counts' key reads no such text. The nodes are few next to the
/// rows, so this costs little more than the counts' key.
fn tasks_key(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    engine_version: &str,
) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(fix_counts_key(reviewed, corpus, engine_version));
    let mut put = |text: &str| {
        h.update((text.len() as u64).to_le_bytes());
        h.update(text.as_bytes());
    };
    if let Some(tree) = reviewed.report().tree.as_ref() {
        put(&tree.nodes.len().to_string());
        for n in &tree.nodes {
            put(&n.id);
            put(&n.label);
            match n.cause.as_deref() {
                Some(cause) => {
                    put("cause");
                    put(cause);
                }
                None => put("none"),
            }
        }
    }
    h.finalize().into()
}

/// What the Task and Fix counts depend on, as a SHA-256 digest: the engine version, the run, the
/// corpus, every row's identity, place, severity, status, hold and the tool that found it (a Task
/// of tool-fixable lint is drawn from it), the tree's stored Fix membership, and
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
