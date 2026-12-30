//! The review of an inspection, kept between requests (#1172).
//!
//! Every review read used to seal the saved report again, mark its line, lay the reviewer's work
//! over it and index every row, so a screen that opened with five reads paid five times. Here the
//! result is kept and the next read composes from it.
//!
//! # Never an old decision
//!
//! These reads feed decisions and the release gate, so a wrong answer is worse than a slow one. A
//! kept review is served only while everything it was built from is as it was, and that is asked on
//! EVERY read ([`Key`]):
//!
//! - the inspections, decisions, edits, checks, Engine Check verdicts and the holds the export re-check
//!   recorded (#559), each by the [`Stamp`] its store gives itself whenever it is opened for change ([`crate::stamped`]). No write path has to
//!   remember to say so, one added later included;
//! - the project's review settings and models, by value;
//! - the rules the inspection ran with, whose kept file is read and compared again, so a file
//!   damaged since takes the rules away here as it does at export;
//! - the Engine Check's file as it is on disk, which the release gate's evidence reads
//!   ([`crate::engine_check::EngineCheckStore::evidence_for`]).
//!
//! The key is taken BEFORE anything is read. A write that lands while a review is being built
//! leaves it under the older key, so the next read builds again.
//!
//! # What a decision costs
//!
//! A decision changes the overlay, not the report under it. The sealed report with its line marked
//! ([`crate::edits::routes::sealed_with_line`]) is kept under its own key and outlives the
//! decision, and so do the links between two runs' moved sites. A restore of a finding the engine
//! threw out changes the sealed report, and is in its key.
//!
//! # What a decision asks
//!
//! A site decision asks one thing of the review: which stale decision waits on its row
//! ([`moved_onto`]). A row that did not move has none, and the links alone say so. For a
//! moved row it also takes which rows the reviewed tree holds, kept under what can move a row
//! ([`MembersKey`]), so Confirm all works the reviewed report out once and not once a row (#1103).
//!
//! # One build at a time
//!
//! Reads that arrive together for one inspection wait for one build and share it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use camerata_api_types::decisions::{
    effective_by_key, latest_on_row, Decision, DecisionState, RulingScope, StandardRuling,
};
use camerata_api_types::edits::Edit;
use camerata_api_types::project::{ReviewSettings, StepModels};
use camerata_api_types::review_view::{EngineCheckVerdict, MovedFromView};
use camerata_rules::RuleSet;

use crate::decisions::{AppliedDecisions, Moves};
use crate::engine_check::FileNow;
use crate::engine_discard::RestoredKeys;
use crate::onboard::SealedReport;
use crate::report_export::ReviewedReport;
use crate::review_tree::{KeyLink, LinkHow};
use crate::review_view::{ReviewComposer, ReviewIndex, ReviewInputs};
use crate::routes::CorpusProblem;
use crate::stamped::Stamp;
use crate::AppState;

/// How many inspections' reviews are kept at once, the ones read last: the one on screen, and an
/// earlier one or another project's in a second window.
const KEPT: usize = 3;

/// Where the sites of an inspection were in the earlier runs the reviewer worked on
/// ([`crate::decisions::stale::moved_between`]).
pub(crate) type MovedSites = (Vec<KeyLink>, HashMap<String, Vec<MovedFromView>>);

/// Everything a review is built from, as it stood when the build began.
#[derive(PartialEq)]
struct Key {
    inspections: Stamp,
    decisions: Stamp,
    edits: Stamp,
    checks: Stamp,
    engine_check: Stamp,
    /// The holds the export re-check recorded: an export that finds one changes the review.
    recheck_holds: Stamp,
    engine_check_file: FileNow,
    settings: ReviewSettings,
    models: StepModels,
    /// The digest of the rules the inspection ran with; `None` when they could not be used.
    rules: Option<String>,
    rules_problem: Option<CorpusProblem>,
}

/// What the sealed report with its line marked is built from.
#[derive(PartialEq)]
struct SealedKey {
    inspections: Stamp,
    restored: RestoredKeys,
    settings: ReviewSettings,
    rules: Option<String>,
}

/// What decides which rows the reviewed tree holds. A ruling that a problem is real (Confirmed or
/// Tech debt) moves no row, so it is not in here; every other state is. A hold the export re-check
/// recorded marks a row and moves none ([`crate::export_recheck::mark_rows`]), so it is not either.
#[derive(PartialEq)]
struct MembersKey {
    sealed: SealedKey,
    /// The edits (a split moves rows) and the findings the reviewer added.
    edits: Stamp,
    /// The rulings on a standard, which make departure rows.
    standards: Vec<StandardRuling>,
    /// Each site whose decision in force could move a row, in key order.
    movers: Vec<(String, DecisionState, Option<RulingScope>)>,
}

/// The review of one inspection: the reviewed report and everything the views are composed from.
pub(crate) struct KeptReview {
    key: Key,
    /// The inspection (entry id).
    inspection: String,
    sealed: Arc<SealedReport>,
    reviewed: ReviewedReport,
    edits: Vec<Edit>,
    verdicts: Vec<EngineCheckVerdict>,
    moved: Arc<MovedSites>,
    second_look: Vec<String>,
    corpus: Option<Arc<RuleSet>>,
    /// Built on the first view: a decision reads the report alone.
    index: OnceLock<Arc<ReviewIndex>>,
}

impl KeptReview {
    /// The report as the engine sealed it, with the reviewer's restores and the line marked.
    pub(crate) fn sealed(&self) -> &SealedReport {
        &self.sealed
    }

    /// The report the screens show.
    pub(crate) fn reviewed(&self) -> &ReviewedReport {
        &self.reviewed
    }

    /// The rules the inspection ran with, when they could be used.
    pub(crate) fn corpus(&self) -> Option<&RuleSet> {
        self.corpus.as_deref()
    }

    /// What is wrong with those rules, in plain words for the reviewer.
    pub(crate) fn corpus_problem(&self) -> Option<String> {
        self.key
            .rules_problem
            .clone()
            .map(CorpusProblem::into_message)
    }

    /// What the decisions say about each site, as the screens show it (#1012).
    pub(crate) fn standings(&self) -> AppliedDecisions {
        self.compose(|view| view.standings().clone())
    }

    /// Compose a view.
    pub(crate) fn compose<R>(&self, view: impl FnOnce(&ReviewComposer<'_>) -> R) -> R {
        let inputs = ReviewInputs {
            run_id: &self.inspection,
            engine_version: env!("CARGO_PKG_VERSION"),
            reviewed: &self.reviewed,
            edits: &self.edits,
            settings: &self.key.settings,
            scan_model: &self.key.models.audit,
            calibration_model: &self.key.models.calibration,
            fix_model: &self.key.models.fix,
            verdicts: &self.verdicts,
            moved: &self.moved.1,
            links: &self.moved.0,
            second_look_drawn: &self.second_look,
            corpus: self.corpus(),
        };
        let index = self
            .index
            .get_or_init(|| Arc::new(ReviewIndex::new(&inputs)))
            .clone();
        view(&ReviewComposer::over(&inputs, index))
    }
}

/// What is held for one inspection. The parts under the review have keys of their own, so a
/// decision leaves them standing.
#[derive(Default)]
struct Held {
    review: Option<Arc<KeptReview>>,
    sealed: Option<(SealedKey, Arc<SealedReport>)>,
    /// The moved sites by the inspections' stamp and the earlier runs they were linked from.
    moved: Option<(Stamp, Vec<String>, Arc<MovedSites>)>,
    /// The site keys the reviewed tree holds, for the decisions on moved rows. Without a key they
    /// answer the question they were read for and no other.
    members: Option<(Option<MembersKey>, HashSet<String>)>,
}

/// One inspection's place. Its lock is held through a build, so reads that arrive together share
/// one.
struct Slot {
    project: String,
    inspection: String,
    held: Mutex<Held>,
}

/// The reviews kept between requests. In memory only.
#[derive(Default)]
pub(crate) struct KeptReviews {
    /// The inspections read last, the newest at the end.
    slots: Mutex<Vec<Arc<Slot>>>,
    /// How many reviews were built, for the tests that count them.
    #[cfg(test)]
    builds: std::sync::atomic::AtomicUsize,
    /// How many reports were sealed under them, for the same tests.
    #[cfg(test)]
    seals: std::sync::atomic::AtomicUsize,
    /// What another request does while the next review is built, for the tests of that.
    #[cfg(test)]
    meanwhile: Mutex<Option<Meanwhile>>,
}

#[cfg(test)]
type Meanwhile = Box<dyn FnOnce(&AppState) + Send>;

fn locked<T>(lock: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl KeptReviews {
    /// The place of `inspection`, made when it has none; the one read longest ago gives way.
    fn slot(&self, project: &str, inspection: &str) -> Arc<Slot> {
        let mut slots = locked(&self.slots);
        let at = slots
            .iter()
            .position(|s| s.project == project && s.inspection == inspection);
        let slot = match at {
            Some(i) => slots.remove(i),
            None => {
                if slots.len() >= KEPT {
                    slots.remove(0);
                }
                Arc::new(Slot {
                    project: project.to_string(),
                    inspection: inspection.to_string(),
                    held: Mutex::default(),
                })
            }
        };
        slots.push(slot.clone());
        slot
    }

    /// Drop everything kept for `project`, when the project and its data are deleted.
    pub(crate) fn forget_project(&self, project: &str) {
        locked(&self.slots).retain(|s| s.project != project);
    }

    #[cfg(test)]
    pub(crate) fn builds(&self) -> usize {
        self.builds.load(std::sync::atomic::Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(crate) fn seals(&self) -> usize {
        self.seals.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Whether anything is kept for `project`.
    #[cfg(test)]
    pub(crate) fn holds(&self, project: &str) -> bool {
        locked(&self.slots).iter().any(|s| s.project == project)
    }
}

/// The review of `inspection` (entry id) of project `id` as the stores stand now, kept or built.
/// `None` when the project or the inspection is not there.
pub(crate) fn review(state: &AppState, id: &str, inspection: &str) -> Option<Arc<KeptReview>> {
    let slot = state.kept_reviews.slot(id, inspection);
    let mut held = locked(&slot.held);
    review_in(state, id, inspection, &mut held)
}

/// The moved rows of `inspection`, or only the row `key`, each with its keys in earlier inspections
/// that are no row of this one any more. A decision on one of those waits on the row; which one is
/// asked in the write ([`Moves::waiting`]).
///
/// The reviewed report is worked out only when a row moved.
pub(crate) fn moved_onto(state: &AppState, id: &str, inspection: &str, key: Option<&str>) -> Moves {
    let slot = state.kept_reviews.slot(id, inspection);
    let mut held = locked(&slot.held);
    let moved = moved_links(state, id, inspection, state.inspections.stamp(), &mut held);
    let links: Vec<&KeyLink> = moved
        .0
        .iter()
        .filter(|l| l.how == LinkHow::Moved && key.is_none_or(|key| l.new_key == key))
        .collect();
    let runs = held.moved.iter().flat_map(|(_, runs, _)| runs.clone());
    let mut moves = Moves {
        linked: Some(runs.chain([inspection.to_string()]).collect()),
        ..Moves::default()
    };
    moves.stopped = stopped_on(state, id, inspection, key, &mut held);
    if links.is_empty() {
        return moves;
    }
    let Some(members) = members(state, id, inspection, &mut held) else {
        return moves;
    };
    for link in links {
        if members.contains(&link.new_key) && !members.contains(&link.old_key) {
            let earlier = moves.from.entry(link.new_key.clone()).or_default();
            earlier.push(link.old_key.clone());
        }
    }
    moves
}

/// The rows of `inspection`, or only the row `key`, whose group decision does not count any more, with
/// its record's id. The review is asked only when a group decided a row that is asked about.
fn stopped_on(
    state: &AppState,
    id: &str,
    inspection: &str,
    key: Option<&str>,
    held: &mut Held,
) -> BTreeMap<String, String> {
    let active = state.decisions.active(id);
    let of_a_group = |d: &&Decision| d.inherited_from.is_some();
    let asked = match key {
        Some(key) => latest_on_row(&active, key).filter(of_a_group).is_some(),
        None => active.iter().any(|d| of_a_group(&d)),
    };
    if !asked {
        return BTreeMap::new();
    }
    let Some(review) = review_in(state, id, inspection, held) else {
        return BTreeMap::new();
    };
    let sites = review.standings().sites.into_iter();
    sites
        .filter(|s| key.is_none_or(|key| s.key == key))
        .filter_map(|s| Some((s.key, s.stopped?.decision.decision_id)))
        .collect()
}

/// The stale decision waiting on the row `key` of `inspection` (its record's id) as the store
/// stands now. `None` when nothing waits.
pub(crate) fn stale_waiting_on(
    state: &AppState,
    id: &str,
    inspection: &str,
    key: &str,
) -> Option<String> {
    let moves = moved_onto(state, id, inspection, Some(key));
    moves.waiting(&state.decisions.list(id)).remove(key)
}

/// The site keys the reviewed tree of `inspection` holds, kept or worked out.
fn members<'a>(
    state: &AppState,
    id: &str,
    inspection: &str,
    held: &'a mut Held,
) -> Option<&'a HashSet<String>> {
    // The key first, as for the review.
    let (now, _) = key_now(state, id, inspection)?;
    let active = state.decisions.active(id);
    let mut movers: Vec<_> = effective_by_key(&active)
        .into_iter()
        .filter(|(_, d)| {
            !matches!(
                d.state,
                DecisionState::Confirmed
                    | DecisionState::TechDebtNow
                    | DecisionState::TechDebtLater
            )
        })
        .map(|(k, d)| (k.to_string(), d.state.clone(), d.ruling_scope))
        .collect();
    movers.sort_by(|a, b| a.0.cmp(&b.0));
    let key = MembersKey {
        sealed: sealed_key(state, id, &now),
        edits: now.edits,
        standards: state.decisions.standards(id),
        movers,
    };
    if held
        .members
        .as_ref()
        .is_none_or(|(k, _)| k.as_ref() != Some(&key))
    {
        let review = review_in(state, id, inspection, held)?;
        let tree = review.reviewed().report().tree.as_ref();
        let keys = tree
            .iter()
            .flat_map(|t| t.nodes.iter())
            .flat_map(|n| n.members.iter().cloned())
            .collect();
        // Parts of this key are compared by value, and a ruling that is undone brings its value
        // back. So the rows are kept under it only when no decision was written from before the
        // key was read until after the review was built: the review then stands on this key.
        let stands = review.key == now && state.decisions.stamp() == now.decisions;
        held.members = Some((stands.then_some(key), keys));
    }
    held.members.as_ref().map(|(_, keys)| keys)
}

/// What a review of `inspection` stands on now, and the rules in hand.
fn key_now(state: &AppState, id: &str, inspection: &str) -> Option<(Key, Option<Arc<RuleSet>>)> {
    // The stamps first: whatever changes after this line is not in the key, so the next read
    // builds again.
    let (inspections, decisions, edits, checks, engine_check, recheck_holds) = (
        state.inspections.stamp(),
        state.decisions.stamp(),
        state.edits.stamp(),
        state.checks.stamp(),
        state.engine_check.stamp(),
        state.recheck_holds.stamp(),
    );
    let project = state.projects.get(id)?;
    let run = state.inspections.named(id, Some(inspection))?.run_id;
    let (corpus, rules_problem) =
        crate::routes::review_corpus_with_problem(state, id, run.as_deref());
    let key = Key {
        inspections,
        decisions,
        edits,
        checks,
        engine_check,
        recheck_holds,
        engine_check_file: state.engine_check.file_now(id),
        settings: project.review,
        models: project.step_models,
        rules: corpus.as_deref().map(camerata_rules::corpus_version),
        rules_problem,
    };
    Some((key, corpus))
}

fn sealed_key(state: &AppState, id: &str, now: &Key) -> SealedKey {
    SealedKey {
        inspections: now.inspections,
        restored: crate::decisions::restored_keys_of(&state.decisions.active(id)),
        settings: now.settings.clone(),
        rules: now.rules.clone(),
    }
}

/// The moved sites of `inspection`, kept or linked. `inspections` is the store's stamp, taken
/// before anything is read.
fn moved_links(
    state: &AppState,
    id: &str,
    inspection: &str,
    inspections: Stamp,
    held: &mut Held,
) -> Arc<MovedSites> {
    let runs = crate::decisions::stale::earlier_runs(state, id, inspection);
    let moved = match held
        .moved
        .take()
        .filter(|(stamp, from, _)| *stamp == inspections && *from == runs)
    {
        Some((_, _, moved)) => moved,
        None => Arc::new(crate::decisions::stale::moved_between(
            state, id, inspection, &runs,
        )),
    };
    held.moved = Some((inspections, runs, moved.clone()));
    moved
}

/// [`review`] with the inspection's place already held.
fn review_in(
    state: &AppState,
    id: &str,
    inspection: &str,
    held: &mut Held,
) -> Option<Arc<KeptReview>> {
    let (key, corpus) = key_now(state, id, inspection)?;
    if let Some(kept) = held.review.as_ref().filter(|r| r.key == key) {
        return Some(kept.clone());
    }
    let built = Arc::new(build(state, id, inspection, key, corpus, held)?);
    held.review = Some(built.clone());
    Some(built)
}

fn build(
    state: &AppState,
    id: &str,
    inspection: &str,
    key: Key,
    corpus: Option<Arc<RuleSet>>,
    held: &mut Held,
) -> Option<KeptReview> {
    #[cfg(test)]
    state
        .kept_reviews
        .builds
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    if let Some(other) = locked(&state.kept_reviews.meanwhile).take() {
        other(state);
    }
    let sealed_key = sealed_key(state, id, &key);
    let sealed = match held.sealed.take().filter(|(k, _)| *k == sealed_key) {
        Some((_, sealed)) => sealed,
        None => {
            #[cfg(test)]
            state
                .kept_reviews
                .seals
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Arc::new(crate::edits::routes::sealed_with_line(
                state.inspections.get(id, inspection)?.report,
                &sealed_key.restored,
                Some(&key.settings),
                corpus.as_deref(),
            ))
        }
    };
    held.sealed = Some((sealed_key, sealed.clone()));

    let moved = moved_links(state, id, inspection, key.inspections, held);

    Some(KeptReview {
        inspection: inspection.to_string(),
        reviewed: crate::edits::routes::overlay_of(
            state,
            id,
            inspection,
            &sealed,
            corpus.as_deref(),
        ),
        sealed,
        edits: state.edits.active(id),
        // The verdicts in force for this run: its own, and an earlier run's No that nothing here
        // has answered (marked `carried_from`), so the lane shows the card as the No it still is.
        verdicts: state.engine_check.verdicts_in_force(id, inspection),
        moved,
        second_look: state.engine_check.second_look(id, inspection),
        corpus,
        index: OnceLock::new(),
        key,
    })
}

#[cfg(test)]
mod tests;
