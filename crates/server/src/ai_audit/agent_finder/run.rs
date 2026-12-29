//! The agent finder's runner: one repository into problems, returning exactly what
//! `ai_audit::audit_repo` returns, so everything after the call is unchanged. It plans the pieces,
//! runs each one (build the room and the checklist, admit it with the meter, run the agent, send
//! unread files again once, ask once for the rules with no usable answer), runs the joints call
//! for a repository with two or more pieces, derives the conventions from the checklist answers,
//! rates the problems, and records every finished piece for a resume.
//!
//! Coverage is read from the tool trace only ([`super::coverage`]); nothing the model says about
//! its own work changes a state.

mod activity;
pub(crate) mod compare;
mod conventions;
mod correct_here;
mod joints;
mod listed_places;
mod own_texts;
mod piece;
mod plan;
mod rating;
mod scope;
pub mod scoped;
mod second_attempt;
mod statements;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};

use camerata_rules::rule_names::MADE_UP_MARK;
use futures::StreamExt;

use super::checklist;
use super::coverage::PieceCoverage;
use super::pieces::{plan_pieces, units_for, TARGET_BYTES};
use super::reply::{
    Problem, FINDER_NAMED_FAULT_CAPTURE, FINDER_PIECE_CAPTURE, FINDER_PROBLEM_CAPTURE,
    FINDER_RULES_CAPTURE, FINDER_SURE_CAPTURE,
};
use super::room::Room;
use super::{AgentRun, Piece, PieceAgent};
use crate::ai_audit::{FailedPass, FailureClass, RuleRecommendation, UsageMeter};
use crate::checkpoint::AbsorbedLine;
use crate::cost_cap::RunControls;
use crate::onboard::left_out_names::LeftOutNames;
use crate::onboard::{Finding, ProposedRule};
use crate::scan_ledger::{ScanLedger, StageAccounting, StageSample};
use crate::scan_routing::AuditRule;
use crate::stage_telemetry::Stage;
pub use activity::FinderActivity;
use camerata_api_types::audit::{DeviationKind, FindingKind, RuleConvention};
use camerata_rules::severity_bounds::severity_rank;
use own_texts::OwnTexts;
pub(crate) use piece::StoredPiece;
use piece::{PieceReport, Shared};
pub use plan::{piece_figures, PieceFigures};
use scope::OtherAttempt;
use second_attempt::{After, Discarded, Next};
use statements::Statements;

/// Settings of one finder run that are not on [`RunControls`].
#[derive(Debug, Clone, PartialEq)]
pub struct FinderOptions {
    /// The finder's model (resolved: the explicit pick, else [`super::DEFAULT_FINDER_MODEL`]).
    pub model: String,
    /// Internal runs only: split every unit into at least this many pieces.
    pub force_pieces: Option<usize>,
    /// Whether rules' declared `applies_to` scopes route files to rules.
    pub applies_to_routing: bool,
    /// Pieces in flight at once (3 on the API, 1 on the command line backend).
    pub pieces_in_flight: usize,
    /// The project's chosen option for each multi-option rule (upper-cased rule id to option id),
    /// the way the alternatives stage is given it. Empty when the project chose none.
    pub chosen_options: HashMap<String, String>,
    /// `api` or `cli`: the label the turns are metered under.
    pub backend: String,
    /// The rule index (#787, experimental, off by default): `checklist.md` is an index and each
    /// rule's text is its own file in the room, opened on demand. From the project's review
    /// settings (or `--finder-rule-index`).
    pub rule_index: bool,
    /// Whether the agents also list the calls and the addresses of their part (#1776).
    pub app_server_lists: bool,
    /// Whether a part also shows the files that are linked to it by the name of an event, a queue,
    /// a job or an address ([`crate::name_links`]). On in a run that traces its open questions.
    pub name_links: bool,
    /// Whether the agents write a text for each place of a problem ([`super::place_texts`]).
    pub text_per_place: bool,
    /// The day the inspection started, in UTC, which the briefs name. A resumed run has the day of
    /// its first start ([`crate::run_store::inspection_date::start_day_in_scope`]). `None` names
    /// no day.
    pub start_day: Option<chrono::NaiveDate>,
    /// The files the repository holds that no room shows, by name.
    pub left_out: LeftOutNames,
}

impl FinderOptions {
    /// Options for `model` with every other setting at its default (one piece in flight).
    pub fn new(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            force_pieces: None,
            applies_to_routing: true,
            pieces_in_flight: 1,
            chosen_options: HashMap::new(),
            backend: "api".to_string(),
            rule_index: false,
            app_server_lists: false,
            name_links: false,
            text_per_place: false,
            start_day: None,
            left_out: LeftOutNames::default(),
        }
    }
}

/// A rule the finder could not complete for a unit, so the unit's answer for it is partial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartialRule {
    pub unit: String,
    pub rule_id: String,
    pub reason: String,
}

/// What the finder returns beyond the five values `audit_repo` returns.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FinderExtras {
    /// One coverage record for each piece.
    pub coverage: Vec<PieceCoverage>,
    /// Rules recorded as not completed for a unit.
    pub partial_rules: Vec<PartialRule>,
    /// Rules every piece that was asked answered "not applicable" (and none was left partial).
    pub not_applicable_rules: Vec<String>,
    /// Rules every piece that was asked answered "not a problem here" or "not applicable" (at
    /// least one the former, none left partial): the model looked and judged it harmless, so the
    /// rule is never recorded as verified clean.
    pub not_a_problem_rules: Vec<String>,
    /// One line for each "not a problem here" answer (piece, rule, place, reason). Operator only.
    pub not_a_problem_notes: Vec<String>,
    /// Operator-only remarks: stray files an agent wrote, listed places that could not be checked.
    pub notes: Vec<String>,
    /// How many problems the agents wrote, and how many of them cite no rule. The share with no
    /// rule drives the needs a decision count, so every run records it.
    pub problems_total: usize,
    pub problems_without_rule: usize,
    /// Every rule an accepted `problems` answer or a citation names, whichever rule the merged
    /// row of its problem ended up under. A rule here has a problem and never reads clean.
    pub rules_with_problems: Vec<String>,
    /// One convention record for each rule with options the finder judged for this repo.
    pub conventions: Vec<RuleConvention>,
    /// With the rule index on (#787): the figures the index is judged on. `None` with it off.
    pub rule_index_answers: Option<RuleIndexAnswers>,
    /// The repository's calls and addresses (#1776). `None` when they were not asked for.
    pub app_server: Option<camerata_api_types::app_server::RepoLists>,
    /// What each part and the joints call used and answered. Empty for a full inspection, which
    /// reads these from the meter and the ledger; filled for a run over chosen files (#264).
    pub parts: Vec<scoped::PartRecord>,
}

/// How a repository's pieces answered their rules with the rule index on (#787): the rate of
/// `not_applicable` answers given from the index line alone is what the graded runs judge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RuleIndexAnswers {
    /// Rules on the pieces' checklists, one for each piece that owed the rule an answer.
    pub rules_asked: usize,
    /// Of those, the answers that stood as `not_applicable`.
    pub not_applicable: usize,
    /// Of those, the ones given without a whole read of the rule's file.
    pub not_applicable_from_index: usize,
    /// Of those, the rules whose text was not given to the agent (no whole read of the rule's
    /// file), whatever their answer.
    pub rules_text_not_given: usize,
}

impl RuleIndexAnswers {
    /// The ledger's record of these figures for `repo` (#885): a field of its own beside the
    /// finder's coverage, operator only.
    pub fn ledger_record(&self, repo: &str) -> crate::scan_ledger::FinderRuleIndexRecord {
        crate::scan_ledger::FinderRuleIndexRecord {
            repo: repo.to_string(),
            rules_asked: self.rules_asked,
            not_applicable: self.not_applicable,
            not_applicable_from_index: self.not_applicable_from_index,
            rules_text_not_given: self.rules_text_not_given,
        }
    }
}

impl FinderExtras {
    /// Queue the "judged not applicable" fact for the rules every piece answered so. Call it
    /// BEFORE the rules of the repository are recorded in the ledger (it is consumed by
    /// `record_rule`).
    pub fn note_before_rules(&self, ledger: &mut ScanLedger, repo: &str) {
        for rule in &self.not_applicable_rules {
            ledger.note_not_applicable_rule(repo, rule.to_ascii_uppercase());
        }
        for rule in &self.not_a_problem_rules {
            ledger.note_not_a_problem_rule(repo, rule.to_ascii_uppercase());
        }
    }

    /// Count one for each rule in [`Self::rules_with_problems`] that the rows' own rule ids left at
    /// zero (a problem cited to two rules is one row under the first; the second has a problem
    /// too). Call it on the per-rule counts BEFORE the rules are recorded.
    pub fn add_rules_with_problems(&self, counts: &mut HashMap<String, usize>) {
        for rule in &self.rules_with_problems {
            let n = counts.entry(rule.clone()).or_insert(0);
            if *n == 0 {
                *n = 1;
            }
        }
    }

    /// Record the coverage block and mark the rules left partial. Call it AFTER the rules of the
    /// repository are recorded (a partial mark needs the rule's entry).
    pub fn note_after_rules(&self, ledger: &mut ScanLedger, repo: &str) {
        ledger.record_finder_coverage(repo, self.coverage.iter().map(finder_coverage_record));
        if let Some(answers) = &self.rule_index_answers {
            ledger.record_finder_rule_index(answers.ledger_record(repo));
        }
        for p in &self.partial_rules {
            ledger.note_partial_rule(&p.rule_id, repo, p.reason.clone());
        }
    }
}

/// One piece's coverage in the shape the ledger keeps.
fn finder_coverage_record(c: &PieceCoverage) -> crate::scan_ledger::FinderPieceCoverage {
    use super::coverage::FileState;
    let mut r = crate::scan_ledger::FinderPieceCoverage {
        piece: c.piece_key.clone(),
        files_owed: c.files.len(),
        context_files_read: c.context_read.len(),
        agent_list_matched: c.claim_matched,
        files: c.files.keys().cloned().collect(),
        clean_rules: c.clean_rules.clone(),
        ..Default::default()
    };
    for (path, state) in &c.files {
        match state {
            FileState::ReadInFull => r.read_in_full += 1,
            FileState::ReadInPart(_) => r.read_in_part += 1,
            FileState::SentAgain => r.sent_again += 1,
            FileState::NotReviewed => r.not_reviewed += 1,
        }
        if matches!(state, FileState::NotReviewed | FileState::ReadInPart(_)) {
            r.not_reviewed_files.push(path.clone());
        }
    }
    r
}

/// The same five values as `ai_audit::audit_repo` plus [`FinderExtras`].
pub type FinderResult = (
    Vec<Finding>,
    Vec<ProposedRule>,
    Vec<RuleRecommendation>,
    Vec<FailedPass>,
    Vec<StageSample>,
    FinderExtras,
);

/// Refuse a combination of finder settings before anything is read or spent. `incremental` is true
/// when the run would re-inspect only what changed since an earlier inspection; `internal` is
/// true for the maintainer's own (`--internal`) runs. The messages are for the operator at the
/// command line.
pub fn refuse_unsupported_finder_settings(
    controls: &RunControls,
    incremental: bool,
    internal: bool,
) -> Result<(), String> {
    use super::FinderChoice;
    if controls.finder_force_pieces.is_some() && !internal {
        return Err(
            "--finder-force-pieces is for internal runs only. Pass --internal if this is your own \
             development and not client work."
                .to_string(),
        );
    }
    if controls.finder_force_pieces.is_some() && controls.finder != FinderChoice::Agent {
        return Err("--finder-force-pieces needs --finder agent.".to_string());
    }
    if controls.finder != FinderChoice::Agent {
        return Ok(());
    }
    if controls.consensus {
        return Err(
            "--finder agent cannot be combined with --consensus. The agent finder reviews each part \
             once; the consensus option repeats the scan passes it replaces. Pass --finder engine \
             to use --consensus."
                .to_string(),
        );
    }
    if incremental {
        return Err(
            "--finder agent needs a full inspection; it cannot re-inspect only the files that \
             changed. Pass --full to inspect everything. Pass --finder engine to re-inspect \
             only the changed files."
                .to_string(),
        );
    }
    Ok(())
}

/// One unit of work: a piece to run or a piece to replay.
enum Work {
    /// With what the attempts before it cost, when the piece is one file. Such a piece can't be cut
    /// in two, so every resume asks once more for it, also when the model refused it: left out, it
    /// would keep the run incomplete for good.
    Fresh(Piece, Box<Earlier>),
    Stored(Piece, StoredPiece),
}

/// The marker lines of a one-file piece: each holds the cost of every attempt that ended that way.
#[derive(Default)]
struct Earlier {
    refused: Option<AbsorbedLine>,
    split: Option<AbsorbedLine>,
}

impl Earlier {
    fn of(key: &str, lines: &HashMap<String, AbsorbedLine>) -> Self {
        Self {
            refused: lines.get(&refused_key(key)).cloned(),
            split: lines.get(&split_key(key)).cloned(),
        }
    }

    fn lines(&self) -> impl Iterator<Item = &AbsorbedLine> {
        self.refused.iter().chain(&self.split)
    }
}

impl Work {
    fn piece(&self) -> &Piece {
        match self {
            Work::Fresh(p, _) | Work::Stored(p, _) => p,
        }
    }
}

fn refused_key(key: &str) -> String {
    format!("{key}#refused")
}

/// The marker of a piece that ended on a stop that repeats (see `piece::splits_on_resume`).
fn split_key(key: &str) -> String {
    format!("{key}#split")
}

/// Expand a planned piece against the stored lines of an earlier attempt: a finished piece is
/// replayed, a piece that was refused or ended on a stop that repeats is run in two halves (by path
/// order), and anything else runs, such a single file too. The marker lines of each piece that is not
/// run itself go to `split_parents`: their cost was paid, so the resume replays it as resumed.
fn expand(
    piece: Piece,
    lines: &HashMap<String, AbsorbedLine>,
    out: &mut Vec<Work>,
    split_parents: &mut Vec<AbsorbedLine>,
    halves: &mut HashSet<String>,
) {
    if let Some(line) = lines.get(&piece.key) {
        if let Ok(stored) = serde_json::from_str::<StoredPiece>(&line.text) {
            // What ended without a review before that was paid for too.
            split_parents.extend(Earlier::of(&piece.key, lines).lines().cloned());
            out.push(Work::Stored(piece, stored));
            return;
        }
    }
    let earlier = Earlier::of(&piece.key, lines);
    if piece.files.len() < 2 || earlier.lines().next().is_none() {
        // One file cannot be halved: it runs again whole and, if it ends the same way, stays a
        // named failed part.
        out.push(Work::Fresh(piece, Box::new(earlier)));
        return;
    }
    split_parents.extend(earlier.lines().cloned());
    let mid = piece.files.len() / 2;
    for (suffix, files) in [("a", &piece.files[..mid]), ("b", &piece.files[mid..])] {
        let key = format!("{}/{suffix}", piece.key);
        halves.insert(key.clone());
        let half = Piece {
            key,
            unit: piece.unit.clone(),
            files: files.to_vec(),
        };
        expand(half, lines, out, split_parents, halves);
    }
}

/// The checkpoint line of a finished piece (or of a refused one, under its `#refused` key).
fn checkpoint_line(
    options: &FinderOptions,
    key: String,
    usage: &[super::TurnUsage],
    text: String,
) -> AbsorbedLine {
    let cost: Option<f64> = usage
        .iter()
        .map(|u| u.cost_usd)
        .try_fold(0.0, |acc, c| c.map(|c| acc + c));
    AbsorbedLine {
        key,
        model: options.model.clone(),
        backend: options.backend.clone(),
        cost_usd: cost,
        input_tokens: Some(usage.iter().map(|u| u.input_tokens).sum()),
        output_tokens: Some(usage.iter().map(|u| u.output_tokens).sum()),
        cache_read_input_tokens: usage.iter().map(|u| u.cache_read_input_tokens).sum(),
        cache_creation_input_tokens: usage.iter().map(|u| u.cache_creation_input_tokens).sum(),
        text,
        members: Vec::new(),
        batch_id: None,
    }
}

/// The turn usage a stored checkpoint line recorded.
fn line_usage(line: &AbsorbedLine) -> super::TurnUsage {
    super::TurnUsage {
        input_tokens: line.input_tokens.unwrap_or(0),
        output_tokens: line.output_tokens.unwrap_or(0),
        cache_read_input_tokens: line.cache_read_input_tokens,
        cache_creation_input_tokens: line.cache_creation_input_tokens,
        cost_usd: line.cost_usd,
    }
}

fn store(shared: &Shared<'_>, line: &AbsorbedLine) {
    let Some(cp) = crate::checkpoint::stage_checkpoint(&format!("finder_{}", shared.repo)) else {
        return;
    };
    if let Err(e) = cp.record_absorbed(line) {
        if let Some(m) = shared.meter {
            m.record_note(format!(
                "The agent finder's checkpoint could not be written ({e}); a resume will review \
                 the part again."
            ));
        }
    }
}

/// Run one unit of work to its report.
async fn run_work(shared: &Shared<'_>, index: usize, work: Work) -> PieceReport {
    let earlier = match &work {
        Work::Fresh(_, earlier) => scope::earlier_attempts(shared.scope, earlier.lines()),
        Work::Stored(..) => Vec::new(),
    };
    let mut report = review(shared, index, work).await;
    report.other_attempts.splice(0..0, earlier);
    report
}

/// [`run_work`] without the attempts of earlier starts in the report.
async fn review(shared: &Shared<'_>, index: usize, work: Work) -> PieceReport {
    let piece = work.piece().clone();
    let pairs: Vec<(String, String)> = shared
        .files
        .iter()
        .filter(|(p, _)| piece.files.contains(p))
        .cloned()
        .collect();
    let list = checklist::build(
        shared.selected,
        shared.corpus,
        &pairs,
        shared.options.applies_to_routing,
    )
    .with_rule_index(shared.options.rule_index)
    .with_place_texts(shared.options.text_per_place);
    let left_out = &shared.options.left_out;
    let serves = scope::serves(shared);
    let links = shared.links;
    let built = Room::build_serving(&piece, shared.files, &list.render(), serves, links);
    let not_served = built.not_served;
    // With the rule index on, each rule's text is its own file. The paths come from the
    // checklist (one file per rule, under the rules folder, never the same file twice) and every
    // line of the index and of each rule file is wrapped within what one read shows whole, so
    // the room accepts them. If it ever refused them, this piece is reviewed the old way
    // instead: the whole checklist in the room (wrapped the same way, so no line of it is cut)
    // and the check without the read rule, both from the same list, so the piece is neither
    // left partial nor checked against files or lines it was never given.
    let (list, room) = match built
        .room
        .with_left_out(left_out)
        .with_rule_files(&list.rule_files())
    {
        Ok(room) => (list, room),
        Err(e) => {
            let note = format!(
                "The agent finder could not add the rule files to the review room of {} ({e}), \
                 so that part was reviewed with the whole checklist instead of the rule index.",
                piece.key
            );
            match shared.meter {
                Some(m) => m.record_note(note),
                None => tracing::warn!("{note}"),
            }
            let list = list.with_rule_index(false);
            let room =
                Room::build_serving(&piece, shared.files, &list.render(), serves, links).room;
            (list, room.with_left_out(left_out))
        }
    };
    match work {
        Work::Stored(_, stored) => {
            if let Some(m) = shared.meter {
                for run in &stored.runs {
                    for usage in &run.usage {
                        m.record_resumed(Stage::Finder, &piece::response_of(shared.options, usage));
                    }
                }
            }
            if let Some(last) = stored.runs.last() {
                shared.agent.release(&last.conversation);
            }
            let mut report = piece::report_of(
                shared,
                index,
                &piece,
                &room,
                &not_served,
                &list,
                stored.runs,
            );
            report.notes.extend(stored.discarded);
            let unused = stored.unused.map(OtherAttempt::paid_before);
            report.other_attempts.extend(unused);
            report.replayed = true;
            report
        }
        Work::Fresh(_, earlier) => {
            for line in earlier.lines() {
                if let Some(m) = shared.meter {
                    let usage = line_usage(line);
                    m.record_resumed(Stage::Finder, &piece::response_of(shared.options, &usage));
                }
            }
            let not_run = |m: &UsageMeter| {
                m.record_not_run(crate::cost_cap::NotRunPass {
                    repo: shared.repo.to_string(),
                    group: "agent finder".to_string(),
                    chunk: index + 1,
                    n_chunks: shared.n_pieces,
                    rule_batch: 1,
                    n_rule_batches: 1,
                    rule_ids: list.rule_ids().iter().map(|r| (*r).to_string()).collect(),
                    files: piece.files.clone(),
                    class: FailureClass::SpendLimit,
                });
            };
            let mut permit = match shared.meter {
                Some(m) => match if m.projection_stops_piece() {
                    // The projected total is over the approved amount: the spend limit's own
                    // stop, with its own reason (see `crate::cost_checkpoint`).
                    Err(crate::ai_audit::CapReached)
                } else {
                    m.admit().await
                } {
                    Ok(p) => Some(p),
                    Err(crate::ai_audit::CapReached) => {
                        not_run(m);
                        return piece::not_run_report(
                            shared,
                            index,
                            &piece,
                            &list,
                            m.outage_stopped(),
                        );
                    }
                },
                None => None,
            };
            let lines: usize = piece::lines_of(shared.files, &piece.files);
            let read_pages = piece::read_pages_of(shared.files, &piece.files);
            let limits = super::PieceLimits::for_piece_reading(
                piece.files.len(),
                read_pages,
                piece::estimate_usd(&shared.options.model, lines),
            );
            let mut runs = piece::converse(
                shared,
                index,
                &piece,
                &room,
                &not_served,
                &list,
                &limits,
                false,
            )
            .await;
            let mut room = room;
            let mut discarded: Option<Discarded> = None;
            // What the attempt that is not in the report used.
            let mut unused: Option<OtherAttempt> = None;
            let unusable = |room: &Room, runs: &[AgentRun]| {
                piece::unusable_output(shared, &piece, room, &not_served, &list, runs)
            };
            // The first attempt as the failed part it is, when no second one replaced it. Its
            // turns are recorded as wasted already.
            let first_stands = |room: &Room, runs: Vec<AgentRun>, after: &After| {
                let mut report =
                    piece::report_of(shared, index, &piece, room, &not_served, &list, runs);
                after.add_to(shared, &mut report.failures);
                report
            };
            let first = runs.as_deref().unwrap_or_default();
            let next = second_attempt::next(shared, first, &mut permit, true, |runs| {
                unusable(&room, runs)
            });
            match next.await {
                Next::Keep => {}
                Next::Again(first) => {
                    let first_room = room;
                    room = first_room.fresh();
                    let second = piece::converse(
                        shared,
                        index,
                        &piece,
                        &room,
                        &not_served,
                        &list,
                        &limits,
                        true,
                    )
                    .await;
                    let first_runs = std::mem::replace(&mut runs, second);
                    if first.may_stand {
                        let after = second_attempt::outcome(shared, &first, &runs, |runs| {
                            piece::not_reviewed(
                                shared,
                                index,
                                &piece,
                                &room,
                                &not_served,
                                &list,
                                runs,
                            )
                        });
                        if let Some(after) = after {
                            let first_runs = first_runs.unwrap_or_default();
                            let mut report = first_stands(&first_room, first_runs, &after);
                            let second = runs.as_deref().unwrap_or_default();
                            report
                                .other_attempts
                                .extend(OtherAttempt::of(shared.scope, second));
                            return report;
                        }
                    }
                    let first_runs = first_runs.unwrap_or_default();
                    unused = OtherAttempt::of(shared.scope, &first_runs);
                    discarded = Some(first);
                }
                Next::Stopped(first, refused) if first.may_stand => {
                    let after = After::NotStarted(refused.cause);
                    return first_stands(&room, runs.unwrap_or_default(), &after);
                }
                Next::Stopped(first, refused) => {
                    if let Some(m) = shared.meter.filter(|_| !refused.by_operator) {
                        not_run(m);
                    }
                    let mut report = piece::unstarted_report(
                        shared,
                        index,
                        &piece,
                        &list,
                        refused.class,
                        refused.reason(),
                        Vec::new(),
                    );
                    first.add_to(&mut report.failures);
                    let first_runs = runs.as_deref().unwrap_or_default();
                    report
                        .other_attempts
                        .extend(OtherAttempt::of(shared.scope, first_runs));
                    return report;
                }
            }
            let mut report = match runs {
                Ok(runs) => {
                    piece::report_of(shared, index, &piece, &room, &not_served, &list, runs)
                }
                Err(e) => {
                    if let Some(m) = shared.meter {
                        m.record_failed(Stage::Finder, &e);
                    }
                    let mut report = piece::unstarted_report(
                        shared,
                        index,
                        &piece,
                        &list,
                        crate::ai_audit::classify_pass_error(&e),
                        e.to_string(),
                        camerata_llm::failure::attempts_of(&e),
                    );
                    if let Some(d) = &discarded {
                        d.add_to(&mut report.failures);
                    }
                    report.other_attempts.extend(unused);
                    return report;
                }
            };
            report.other_attempts.extend(unused.clone());
            let note = discarded.as_ref().map(|d| d.note(&piece.key));
            report.notes.extend(note.clone());
            if let Some(d) = &discarded {
                d.add_to(&mut report.failures);
            }
            if report.failures.is_empty() {
                if let Some(m) = shared.meter {
                    let cost: f64 = report.usage.iter().filter_map(|u| u.cost_usd).sum();
                    if shared.halves.contains(&piece.key) {
                        m.half_finished();
                    }
                    m.piece_finished(Some(cost), report.problems.len());
                }
                if let Ok(text) = serde_json::to_string(&StoredPiece {
                    runs: report.runs.clone(),
                    problems: Some(report.problems.len()),
                    discarded: note,
                    unused,
                }) {
                    store(
                        shared,
                        &checkpoint_line(shared.options, piece.key.clone(), &report.usage, text),
                    );
                }
            } else {
                // Its turns bought nothing that is kept: a resume starts the piece again.
                if let Some(m) = shared.meter {
                    for usage in &report.usage {
                        m.record_wasted(Stage::Finder, &piece::response_of(shared.options, usage));
                    }
                }
                if report.split_on_resume {
                    // One line for the piece, so it holds what every such attempt cost.
                    let mut usage = report.usage.clone();
                    usage.extend(earlier.split.as_ref().map(line_usage));
                    store(
                        shared,
                        &checkpoint_line(
                            shared.options,
                            split_key(&piece.key),
                            &usage,
                            scope::cut_text(shared, &report, earlier.split.as_ref(), "split"),
                        ),
                    );
                }
                if report.refused {
                    let mut usage = report.usage.clone();
                    if let Some(line) = &earlier.refused {
                        usage.push(line_usage(line));
                        let alone = shared.halves.contains(&piece.key);
                        piece::refused_again(&mut report.failures, alone);
                    }
                    store(
                        shared,
                        &checkpoint_line(
                            shared.options,
                            refused_key(&piece.key),
                            &usage,
                            scope::cut_text(shared, &report, earlier.refused.as_ref(), "refused"),
                        ),
                    );
                }
            }
            report
        }
    }
}

/// Whether a finder row keyed to `rule` is not a departure from the rule's standard, so it does
/// not belong under the rule (convention model design, A1). A rule with no record keeps its
/// rows, and so does a rule whose standard is its own named defect. A fault that the rule's own
/// text names stays as well ([`mark_named_faults`]). A rule that only notes which way the app does
/// it (`note_only`) keeps none, record or not, and also not one that a text of it seems to name.
fn leaves_rule(
    f: &Finding,
    rule: &str,
    records: &[RuleConvention],
    open_choices: &HashSet<String>,
    note_only: &HashSet<String>,
) -> bool {
    if crate::note_only::holds(note_only, rule) {
        return true;
    }
    if crate::conventions::is_named_fault_of(f, rule) {
        return false;
    }
    let Some(c) = records
        .iter()
        .find(|c| c.rule_id.eq_ignore_ascii_case(rule))
    else {
        return false;
    };
    if let Some(id) = &c.standard.option_id {
        if c.options.iter().any(|o| &o.option_id == id && o.violates) {
            return false;
        }
    }
    (open_choices.contains(&c.rule_id.to_ascii_uppercase()) && follows_accepted_way(f, c))
        || crate::conventions::row_status(c, &c.standard, f)
            != camerata_api_types::audit::PlaceStatus::Departs
}

/// Whether the agent itself listed the row's place under a way that its choice rule accepts, and
/// no place in the row departs from what most of the code does (#1706).
fn follows_accepted_way(f: &Finding, c: &RuleConvention) -> bool {
    let (option, basis) = crate::conventions::option_for_standard(f, c, &c.standard);
    let Some(option) = option.filter(|_| basis == camerata_api_types::audit::OptionBasis::Listed)
    else {
        return false;
    };
    c.options.iter().any(|o| {
        o.option_id == option && crate::choice_rules::is_accepted(&c.rule_id, &option, o.violates)
    }) && crate::conventions::option_status(c, &c.standard, &option)
        != camerata_api_types::audit::PlaceStatus::Departs
}

/// The id of a problem that belongs under no rule, from its own label.
fn made_up_id(label: &str) -> String {
    let label = crate::ai_audit::digest_parse::normalize_model_rule_label(label);
    let name = if label.is_empty() {
        "ARCHITECTURE"
    } else {
        &label
    };
    format!("{MADE_UP_MARK}{name}")
}

/// The rules `f` was cited to, in the order in which it may be keyed to them: its own first.
fn cited_rules(f: &Finding) -> Vec<String> {
    let listed = f.captures.get(FINDER_RULES_CAPTURE);
    let mut rules = vec![f.rule_id.to_ascii_uppercase()];
    for rule in listed.into_iter().flat_map(|c| c.split(',')) {
        let rule = rule.trim().to_ascii_uppercase();
        if !rule.is_empty() && !rules.contains(&rule) {
            rules.push(rule);
        }
    }
    rules
}

/// Whether the place of `f` departs from the standard of `rule`. Filed there it is a deviation, unless
/// it reports a fault: see [`crate::conventions::tag`].
fn departs_from(
    f: &Finding,
    rule: &str,
    records: &[RuleConvention],
    open_choices: &HashSet<String>,
    note_only: &HashSet<String>,
) -> bool {
    use crate::conventions::{is_named_fault_of, row_status, usable_standard};
    !is_named_fault_of(f, rule)
        // `row_status` alone says that a row under a rule judged by its own standard departs, also
        // where the agent listed the place under that standard.
        && !leaves_rule(f, rule, records, open_choices, note_only)
        && record_of(rule, records).is_some_and(|c| {
            usable_standard(c).is_some()
                && row_status(c, &c.standard, f) == camerata_api_types::audit::PlaceStatus::Departs
        })
}

/// How severe `f` ends up under `rule`, 0 for critical: what the words in it and the rule's bounds
/// make of its own severity. The severity of a deviation stops at the rule's ceiling for one, which is
/// medium unless the rule says otherwise.
fn rank_under(f: &Finding, rule: &str, as_deviation: bool, corpus: &camerata_rules::RuleSet) -> u8 {
    let mut row = f.clone();
    row.rule_id = rule.to_string();
    let is_deviation = as_deviation && !crate::ai_audit::is_objective_fault_row(&row);
    if is_deviation {
        row.kind = Some(FindingKind::Deviation(DeviationKind {
            deviating_sites: 1,
            assessed_sites: None,
            convention_option_id: None,
            convention_label: String::new(),
            standard_source: None,
            differs_from_default: None,
            following_sites: None,
        }));
    }
    let rated = crate::ai_audit::apply_severity_ceiling_rules(
        crate::ai_audit::apply_severity_calibration_rules(vec![row]),
    );
    rated.first().map_or(u8::MAX, |row| {
        severity_rank(&crate::severity_bounds::bounded_severity(row, Some(corpus)))
    })
}

/// Mark each problem that reports a fault of a rule with several accepted ways, and not the use of
/// a way, so that it stays under the rule and is no deviation ([`FINDER_NAMED_FAULT_CAPTURE`]).
/// Both sides have to say so:
///
/// - the agent: it cited the rule, which it does only for a problem that breaks it, and it did not
///   say that the place only uses another accepted way;
/// - the rule: its own text names a fault ([`crate::choice_rules::names_a_fault`]), or the place
///   uses a way that the rule calls always wrong. When neither holds, the problem still has to carry
///   the rule's id as its label and stand at a place that the agent listed under no way: code that
///   needs one of the ways and uses none.
///
/// A rule with one right way and exceptions needs more, because a problem cited to it is as a rule
/// only a departure from that way: the agent has to say itself that the rule's text names the fault
/// ([`Problem::named_by`]), and the text has to name one
/// ([`crate::choice_rules::names_a_fault_beside_its_default`]). A rule that sets a ceiling for its
/// departures itself keeps it, so nothing is marked there. A problem that is only a departure under
/// its first rule goes to the one that names it, when it is more severe there.
///
/// Whether the place departs from the standard is another question and decides nothing here: a named
/// fault at a departing place is as severe as one anywhere else. Two things come first:
///
/// - a problem that also breaks another rule it was cited to belongs under that one and is not
///   marked. At a departing place, where it would otherwise stay under this rule as a deviation, it
///   is moved there, unless it would be less severe there than here;
/// - a problem that would end up less severe under the rule than without it is not marked.
///
/// A rule that only notes which way the app does it (`note_only`) is passed over: it names no fault
/// and no problem is moved to it, whatever its text says.
///
/// Runs before [`rekey_non_departing`]; `findings` and `problems` are in the same order. `statements`
/// takes down what the agent's own statement did.
fn mark_named_faults(
    findings: &mut [Finding],
    problems: &[Problem],
    records: &[RuleConvention],
    open_choices: &HashSet<String>,
    corpus: &camerata_rules::RuleSet,
    adopted: &HashSet<String>,
    statements: &mut Statements,
) {
    let note_only = &crate::note_only::ids(corpus);
    if findings.len() != problems.len() {
        return;
    }
    for (f, p) in findings.iter_mut().zip(problems) {
        if p.only_another_way
            || !f.captures.contains_key(FINDER_PROBLEM_CAPTURE)
            || crate::engine_discard::is_discarded(f)
        {
            continue;
        }
        let label = p.label.trim().to_ascii_uppercase();
        let cited = cited_rules(f);
        let named_beside_default = |rule: &String| {
            p.named_by.contains(rule)
                && !crate::note_only::holds(note_only, rule)
                && corpus.get_by_id(rule).is_some_and(|r| {
                    r.deviation_ceiling.is_none()
                        && crate::choice_rules::names_a_fault_beside_its_default(r)
                })
        };
        for rule in &cited {
            if crate::note_only::holds(note_only, rule) {
                continue;
            }
            let departs = departs_from(f, rule, records, open_choices, note_only);
            let is_named_beside_default = named_beside_default(rule);
            let is_wrong = record_of(rule, records)
                .is_some_and(|c| crate::conventions::is_at_a_wrong_way(f, c));
            if !departs && !leaves_rule(f, rule, records, open_choices, note_only) {
                // The place departs from nothing here. After a ruling for the right way it would. A
                // place of a wrong way is a fault without a mark, as below.
                if is_named_beside_default {
                    statements.names(f, rule);
                    if !is_wrong {
                        f.captures
                            .insert(FINDER_NAMED_FAULT_CAPTURE.to_string(), rule.clone());
                    }
                }
                break;
            }
            // The agent's own statement about this rule says more than the label.
            let of_another_rule =
                !is_named_beside_default && label != *rule && adopted.contains(&label);
            let is_named = corpus
                .get_by_id(rule)
                .is_some_and(crate::choice_rules::names_a_fault);
            let uses_no_way = label == *rule && uses_no_way(f, rule, departs, records);
            let is_fault = is_named_beside_default
                || (open_choices.contains(rule) && (is_named || is_wrong || uses_no_way));
            // Where the problem goes when it leaves this rule ([`rekey_non_departing`]).
            let next = cited
                .iter()
                .filter(|r| *r != rule && adopted.contains(*r))
                .find(|r| !leaves_rule(f, r, records, open_choices, note_only));
            // The agent named the fault here and not there: there it goes only to be more severe.
            let stays_here = |other: &String| {
                is_named_beside_default
                    && !p.named_by.contains(other)
                    && rank_under(f, rule, false, corpus) <= rank_under(f, other, false, corpus)
            };
            let fits_next = next.filter(|r| {
                !departs_from(f, r, records, open_choices, note_only) && !stays_here(r)
            });
            if let (true, Some(other)) = (is_fault, fits_next) {
                if !departs {
                    break;
                }
                let here = rank_under(f, rule, of_another_rule && !is_wrong, corpus);
                if rank_under(f, other, false, corpus) <= here {
                    if is_named_beside_default {
                        statements.without_it(f, rule);
                    }
                    f.also_matches.retain(|r| r != other);
                    f.also_matches.push(rule.clone());
                    f.rule_id = other.clone();
                    break;
                }
            }
            // At a departing place of a wrong way `conventions::tag` asks the same question and calls
            // the row a fault. A mark would only take the place out of the count of that way, and the
            // engine would report it a second time as a place that nobody recorded. That holds for a
            // fault named beside a default too.
            let tag_decides = departs && is_wrong && !is_named;
            if is_named_beside_default {
                statements.names(f, rule);
            }
            if is_fault && !of_another_rule && !tag_decides {
                let without = match next {
                    _ if departs => rank_under(f, rule, true, corpus),
                    Some(other) => rank_under(f, other, true, corpus),
                    None => rank_under(f, &made_up_id(&p.label), false, corpus),
                };
                if rank_under(f, rule, false, corpus) <= without {
                    if is_named_beside_default && !departs {
                        let other = next.cloned().unwrap_or_else(|| made_up_id(&p.label));
                        statements.without_it(f, &other);
                    }
                    f.captures
                        .insert(FINDER_NAMED_FAULT_CAPTURE.to_string(), rule.clone());
                    break;
                }
            }
            if departs {
                // Only a departure here, and the fault that another cited rule names.
                let as_a_fault = |r: &String| rank_under(f, r, false, corpus);
                let other = cited
                    .iter()
                    .filter(|r| *r != rule && named_beside_default(r))
                    .min_by_key(|r| as_a_fault(r))
                    .filter(|r| as_a_fault(r) < rank_under(f, rule, !is_wrong, corpus));
                if let Some(other) = other {
                    statements.without_it(f, rule);
                    statements.names(f, other);
                    f.also_matches.retain(|r| r != other);
                    f.also_matches.push(rule.clone());
                    f.rule_id = other.clone();
                    // No mark at a wrong way of that rule either: see `tag_decides`.
                    let is_wrong_there = record_of(other, records)
                        .is_some_and(|c| crate::conventions::is_at_a_wrong_way(f, c));
                    if !is_wrong_there {
                        f.captures
                            .insert(FINDER_NAMED_FAULT_CAPTURE.to_string(), other.clone());
                    }
                }
                break;
            }
        }
    }
}

/// Whether the agent listed the place of `f` under no way of `rule`. At a place that departs from
/// the standard the ways are read apart: [`follows_accepted_way`] says no there.
fn uses_no_way(f: &Finding, rule: &str, departs: bool, records: &[RuleConvention]) -> bool {
    if !departs {
        return !under_accepted_way(f, rule, records);
    }
    record_of(rule, records).is_some_and(|c| {
        crate::conventions::option_of_row(f, c).1 == camerata_api_types::audit::OptionBasis::Unknown
    })
}

fn record_of<'a>(rule: &str, records: &'a [RuleConvention]) -> Option<&'a RuleConvention> {
    records
        .iter()
        .find(|c| c.rule_id.eq_ignore_ascii_case(rule))
}

/// Move each agent problem that is not a departure from the standard of the rule it is keyed to
/// off that rule: to the next rule it was cited to that it belongs under, else to the `AI-` id of
/// its own label. A problem the agent found on its own judgment is never thrown out. The one
/// problem that is refused (#1706, returned as a count) is one that only calls an accepted way of
/// a choice rule wrong: see [`choice_verdict`]. It is marked and kept for the reviewer.
/// A problem filed under a rule that only notes which way the app does it leaves that rule in the
/// same way, whatever its place uses (`crate::note_only`). `findings` and `problems` are in the
/// same order.
fn rekey_non_departing(
    findings: &mut [Finding],
    problems: &[Problem],
    records: &[RuleConvention],
    open_choices: &HashSet<String>,
    note_only: &HashSet<String>,
    adopted: &HashSet<String>,
) -> usize {
    let mut refused = 0;
    if findings.len() != problems.len() {
        return refused;
    }
    for (f, p) in findings.iter_mut().zip(problems) {
        if !f.captures.contains_key(FINDER_PROBLEM_CAPTURE)
            || crate::engine_discard::is_discarded(f)
        {
            continue;
        }
        f.also_matches
            .retain(|r| !crate::note_only::holds(note_only, r));
        let rule = f.rule_id.to_ascii_uppercase();
        // The agent said that the place only uses another way and cited it to a rule beside the one on
        // the choice too. Both can't be right, so it is no asserted fault of the other rule either.
        let contradicts_itself = p.only_another_way
            && cited_rules(f)
                .iter()
                .any(|r| open_choices.contains(r) || crate::note_only::holds(note_only, r));
        if !leaves_rule(f, &rule, records, open_choices, note_only) {
            // The agent said that the place only uses another way, and the places it listed do not
            // say so. A problem under a name of its own was cited to no rule, so nothing can say so.
            let is_choice = open_choices.contains(&rule)
                || (crate::rule_fit::names_no_library_rule(&rule) && !open_choices.is_empty());
            if contradicts_itself || (p.only_another_way && is_choice) {
                hold_choice(f);
            }
            continue;
        }
        let next = f
            .captures
            .get(FINDER_RULES_CAPTURE)
            .into_iter()
            .flat_map(|c| c.split(','))
            .map(|r| r.trim().to_ascii_uppercase())
            .find(|r| adopted.contains(r) && !leaves_rule(f, r, records, open_choices, note_only));
        match next {
            Some(rule) => {
                f.also_matches.retain(|r| *r != rule);
                f.rule_id = rule;
                if contradicts_itself {
                    hold_choice(f);
                }
            }
            None => {
                match choice_verdict(f, p, records, open_choices, note_only) {
                    ChoiceVerdict::Refuse => {
                        crate::engine_discard::mark(f, crate::engine_discard::ACCEPTED_WAY);
                        refused += 1;
                        continue;
                    }
                    ChoiceVerdict::Hold if crate::note_only::holds(note_only, &rule) => {
                        crate::note_only::hold(f);
                    }
                    ChoiceVerdict::Hold => hold_choice(f),
                    ChoiceVerdict::Keep => {}
                }
                f.rule_id = made_up_id(&p.label);
            }
        }
        let keep: Vec<String> = f
            .also_matches
            .iter()
            .filter(|r| !leaves_rule(f, &r.to_ascii_uppercase(), records, open_choices, note_only))
            .cloned()
            .collect();
        f.also_matches = keep;
    }
    refused
}

/// What becomes of a problem that belongs under no rule it was cited to (#1706).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChoiceVerdict {
    /// It only says that an accepted way of a choice rule is wrong.
    Refuse,
    /// The code cannot tell that statement from a harm at the place: a person decides.
    Hold,
    /// A problem of its own.
    Keep,
}

/// Tell the bare statement "this accepted way is wrong" from a harm at the place.
///
/// A label and a severity do not tell them apart: the checklist asks for the rule's own id as the
/// label of every problem written from a rule, a missing check on an open route included. So a
/// problem is refused only when everything agrees: the agent said itself that the place just uses
/// another accepted way, it listed the place under such a way, it wrote the problem from the rule
/// and it rated it medium or low. When only a part of that holds, the problem is held. A problem at
/// a place that no way lists, or with a label of its own, stands as it is.
///
/// Under a rule that only notes which way the app does it every way is right, also one that is
/// listed nowhere or that the project did not pick. So the place needs no listing there: the
/// agent's own statement decides, and a problem written from the rule without it is held.
fn choice_verdict(
    f: &Finding,
    p: &Problem,
    records: &[RuleConvention],
    open_choices: &HashSet<String>,
    note_only: &HashSet<String>,
) -> ChoiceVerdict {
    let rule = f.rule_id.to_ascii_uppercase();
    let only_notes = crate::note_only::holds(note_only, &rule);
    if !only_notes && !open_choices.contains(&rule) {
        return ChoiceVerdict::Keep;
    }
    let from_the_rule = p.label.trim().eq_ignore_ascii_case(&rule);
    let serious = ["critical", "high"]
        .iter()
        .any(|s| f.severity.eq_ignore_ascii_case(s));
    let accepted_here = only_notes || under_accepted_way(f, &rule, records);
    match (p.only_another_way, from_the_rule && accepted_here) {
        (true, true) if !serious => ChoiceVerdict::Refuse,
        (true, _) | (_, true) => ChoiceVerdict::Hold,
        (false, false) => ChoiceVerdict::Keep,
    }
}

/// [`follows_accepted_way`] for the record of `rule`.
fn under_accepted_way(f: &Finding, rule: &str, records: &[RuleConvention]) -> bool {
    records
        .iter()
        .find(|c| c.rule_id.eq_ignore_ascii_case(rule))
        .is_some_and(|c| follows_accepted_way(f, c))
}

/// What the operator reads on a problem held by [`ChoiceVerdict::Hold`].
const HELD_CHOICE: &str =
    "A rule it was cited to accepts more than one way. Decide whether this names a harm at \
                           this place or only the use of another accepted way.";

/// Hold `f` for a person's decision.
fn hold_choice(f: &mut Finding) {
    f.needs_review = true;
    f.captures
        .entry(super::reply::FINDER_UNSURE_WHY_CAPTURE.to_string())
        .or_insert_with(|| HELD_CHOICE.to_string());
}

/// Judge each further place of a refused problem alone: one that the agent listed under no
/// accepted way was never said to use one, so it stays, held for a person. A place that departs
/// from what most of the code does keeps its rule.
fn restore_places_no_way_lists(
    siblings: &mut [Finding],
    records: &[RuleConvention],
    open_choices: &HashSet<String>,
    note_only: &HashSet<String>,
) {
    for f in siblings {
        if crate::engine_discard::reason_of(f) != Some(crate::engine_discard::ACCEPTED_WAY) {
            continue;
        }
        let rule = f.rule_id.to_ascii_uppercase();
        if crate::note_only::holds(note_only, &rule) || under_accepted_way(f, &rule, records) {
            continue;
        }
        crate::engine_discard::restore(f);
        if leaves_rule(f, &rule, records, open_choices, note_only) {
            f.rule_id = format!("{MADE_UP_MARK}{rule}");
            hold_choice(f);
        }
    }
}

/// The listed places of the problems as rows (`findings` and `problems` are in the same order).
/// A place that checks out against its file is a sibling row of its problem. A place that cannot
/// be checked (no such line, a blank one) is a problem needing a decision, and when the findings
/// and problems do not line up every listed place is one, so no place vanishes. That row names no
/// rule, so it takes the severity its problem has within the bounds of the problem's own rule.
/// `texts` is for the places the agent wrote about ([`own_texts`]).
fn places_as_rows(
    repo: &str,
    findings: &[Finding],
    problems: &[Problem],
    files: &[(String, String)],
    corpus: &camerata_rules::RuleSet,
    texts: &mut OwnTexts,
    out: &mut Vec<Finding>,
) {
    let by_path: HashMap<&str, Vec<&str>> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.lines().collect()))
        .collect();
    let aligned = findings.len() == problems.len();
    let quoted = texts.at_the_quote(findings, problems);
    for (i, p) in problems.iter().enumerate() {
        let severity = if aligned && !p.places.is_empty() {
            crate::severity_bounds::bounded_severity(&findings[i], Some(corpus))
        } else {
            p.severity.clone()
        };
        for place in &p.places {
            let at = checklist::Place {
                path: place.path.clone(),
                line: Some(place.line),
            };
            let checked = if aligned {
                conventions::checked_place(&by_path, &at)
            } else {
                None
            };
            match checked {
                Some((path, line, _)) if (&path, line) == (&quoted[i].path, quoted[i].line) => {
                    texts.note_main_place(&findings[i], p, place);
                }
                Some((path, line, text)) => {
                    let mut snippet = text.trim().to_string();
                    crate::onboard::redact::redact_string(&mut snippet);
                    let mut row =
                        crate::review_tree::sibling_row(&findings[i], repo, &path, line, &snippet);
                    if own_texts::has_texts(p) {
                        own_texts::mark_place(&mut row, line);
                    }
                    if let Some(own) = &place.own {
                        own_texts::write_on(&mut row, p, own, texts);
                    }
                    add_sibling(out, &quoted[i], row);
                }
                None => {
                    let own = place.own.clone().unwrap_or_default();
                    let severity = match own.severity.clone() {
                        None => severity.clone(),
                        Some(severity) if aligned => {
                            let severity = Finding {
                                severity,
                                ..findings[i].clone()
                            };
                            crate::severity_bounds::bounded_severity(&severity, Some(corpus))
                        }
                        Some(severity) => severity,
                    };
                    let mut held =
                        conventions::held_problem_place_row(repo, &p.title, &severity, place);
                    own_texts::write_on_held(&mut held, &own, texts);
                    let listed = out.iter_mut().find(|f| {
                        f.rule_id == held.rule_id
                            && (&f.path, f.line) == (&held.path, held.line)
                            && f.detail == held.detail
                    });
                    match listed {
                        // 0 is critical: the more severe problem of the same title counts.
                        Some(f) if severity_rank(&held.severity) < severity_rank(&f.severity) => {
                            f.severity = held.severity;
                        }
                        Some(_) => {}
                        None => out.push(held),
                    }
                }
            }
        }
    }
}

/// Add `row`, the sibling row of `primary` at another place, unless that place is the problem's own
/// or was already added for it.
fn add_sibling(siblings: &mut Vec<Finding>, primary: &Finding, row: Finding) {
    let is_at = |f: &Finding| (f.path.as_str(), f.line) == (row.path.as_str(), row.line);
    if is_at(primary) {
        return;
    }
    let same_problem = |f: &Finding| {
        [FINDER_PIECE_CAPTURE, FINDER_PROBLEM_CAPTURE]
            .iter()
            .all(|k| f.captures.get(*k) == primary.captures.get(*k))
    };
    if siblings.iter().any(|f| same_problem(f) && is_at(f)) {
        return;
    }
    siblings.push(row);
}

/// Find the problems of one repository with the agent finder.
#[allow(clippy::too_many_arguments)]
pub async fn find_repo(
    agent: &dyn PieceAgent,
    repo: &str,
    files: &[(String, String)],
    selected: &[AuditRule],
    corpus: &camerata_rules::RuleSet,
    controls: &RunControls,
    options: &FinderOptions,
    meter: Option<&UsageMeter>,
) -> anyhow::Result<FinderResult> {
    find_repo_in(
        agent, repo, files, selected, corpus, controls, options, meter, None,
    )
    .await
}

/// [`find_repo`] over the files `scope` chose, with the rest of the repository served as context
/// (#264). `None` is a full inspection: every file is owed.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
async fn find_repo_in(
    agent: &dyn PieceAgent,
    repo: &str,
    files: &[(String, String)],
    selected: &[AuditRule],
    corpus: &camerata_rules::RuleSet,
    controls: &RunControls,
    options: &FinderOptions,
    meter: Option<&UsageMeter>,
    scope: Option<&scope::Scope>,
) -> anyhow::Result<FinderResult> {
    let _ = controls;
    if files.is_empty() {
        return Ok((
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            FinderExtras {
                app_server: options.app_server_lists.then(Default::default),
                ..FinderExtras::default()
            },
        ));
    }
    // Redact BEFORE any code reaches a model, in one canonical order.
    let mut model_files = crate::onboard::redact::files_for_model(files);
    model_files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut selected: Vec<AuditRule> = selected.to_vec();
    selected.sort_by(|a, b| a.id.cmp(&b.id));
    let adopted_all: HashSet<String> = selected.iter().map(|r| r.id.to_ascii_uppercase()).collect();

    // Plan, then read what an earlier attempt kept.
    let owed_files = scope::owed(&model_files, scope);
    let units = units_for(repo, &owed_files);
    let mut planned = plan_pieces(&units, &owed_files, TARGET_BYTES, options.force_pieces);
    scope::mark_keys(&mut planned, scope);
    let stored_lines: HashMap<String, AbsorbedLine> =
        crate::checkpoint::stage_checkpoint(&format!("finder_{repo}"))
            .map(|cp| {
                cp.absorbed()
                    .into_iter()
                    .map(|l| (l.key.clone(), l))
                    .collect()
            })
            .unwrap_or_default();
    let mut works: Vec<Work> = Vec::new();
    let mut split_parents: Vec<AbsorbedLine> = Vec::new();
    let mut halves: HashSet<String> = HashSet::new();
    for p in planned {
        expand(
            p,
            &stored_lines,
            &mut works,
            &mut split_parents,
            &mut halves,
        );
    }
    if let Some(m) = meter {
        for line in &split_parents {
            m.record_resumed(
                Stage::Finder,
                &piece::response_of(options, &line_usage(line)),
            );
        }
    }
    if let Some(m) = meter {
        let held = works
            .iter()
            .filter(|w| !matches!(w, Work::Fresh(..)))
            .count();
        m.begin_pieces(works.len(), held);
        // The halves among the works, and the ones a stored attempt holds.
        let is_half = |w: &Work| halves.contains(&w.piece().key);
        m.begin_halves(
            works.iter().filter(|w| is_half(w)).count(),
            works
                .iter()
                .filter(|w| is_half(w) && !matches!(w, Work::Fresh(..)))
                .count(),
        );
    }
    let links = options
        .name_links
        .then(|| crate::name_links::NameLinks::read(&model_files));
    let shared = Shared {
        agent,
        repo,
        files: &model_files,
        links: links.as_ref(),
        selected: &selected,
        corpus,
        options,
        meter,
        n_pieces: works.len(),
        halves,
        activity: FINDER_ACTIVITY.try_with(Clone::clone).ok(),
        scope,
    };

    if let Some(activity) = &shared.activity {
        activity.planned(works.len());
    }

    // Run the pieces, a few at a time, keeping their order.
    let in_flight = options.pieces_in_flight.max(1);
    let shared_ref = &shared;
    let mut reports: Vec<PieceReport> = futures::stream::iter(works.into_iter().enumerate())
        .map(|(i, w)| {
            Box::pin(async move {
                let report = run_work(shared_ref, i, w).await;
                if let Some(activity) = &shared_ref.activity {
                    activity.piece_ended(&report);
                }
                report
            })
        })
        .buffered(in_flight)
        .collect()
        .await;
    reports.sort_by_key(|r| r.index);

    let mut failed: Vec<FailedPass> = Vec::new();
    let mut extras = FinderExtras {
        parts: scope::part_records(&reports, &split_parents, scope),
        ..FinderExtras::default()
    };
    for r in &mut reports {
        failed.append(&mut r.failures);
        extras.notes.append(&mut r.notes);
        extras
            .rules_with_problems
            .append(&mut r.rules_with_problems);
    }
    extras.rules_with_problems.sort();
    extras.rules_with_problems.dedup();

    // A lead about a file nobody chose is not the joints call's to answer.
    let leads_outside = scope::take_leads_outside(&mut reports, scope);

    // The joints between the parts, and every lead answered.
    let input = joints::gather(&reports);
    let mut joints_findings: Vec<Finding> = Vec::new();
    let mut joints_proposed: Vec<ProposedRule> = Vec::new();
    let mut joints_problems: Vec<Problem> = Vec::new();
    let mut joints_left_out = Vec::new();
    let unresolved: Vec<Finding>;
    let any_run = reports.iter().any(|r| !r.runs.is_empty());
    // The joints call waits while any part failed: the run is incomplete already, the leads
    // still become problems needing a decision, and the resume pays for the call once.
    let any_part_failed = !failed.is_empty();
    if reports.len() >= 2 && any_run && !any_part_failed {
        // The joints are one more part, known only now that every piece ended well.
        if let Some(activity) = &shared.activity {
            activity.planned(1);
        }
        let key = scope::joints_key(&input.digest(), scope);
        let stored = stored_lines
            .get(&key)
            .and_then(|l| serde_json::from_str::<StoredPiece>(&l.text).ok());
        let mut discarded: Option<Discarded> = None;
        // Why the first attempt stands although its output cannot all be read. Its turns are
        // recorded as wasted already.
        let mut after: Option<After> = None;
        // What the attempt that is not in the report used.
        let mut unused: Option<OtherAttempt> = None;
        let unusable =
            |runs: &[AgentRun]| joints::unusable_output(&shared, &input, runs, &adopted_all);
        // A stored call that an earlier version took as complete and that has no list of problems
        // is asked again: replayed, it would leave every resume incomplete.
        let stored = stored.filter(|s| {
            let sound = unusable(&s.runs).is_none();
            if let Some(m) = meter.filter(|_| !sound) {
                for usage in s.runs.iter().flat_map(|r| &r.usage) {
                    m.record_resumed(Stage::Finder, &piece::response_of(options, usage));
                }
            }
            sound
        });
        let (runs, replayed) = match stored {
            Some(s) => {
                extras.notes.extend(s.discarded);
                unused = s.unused.map(OtherAttempt::paid_before);
                if let Some(m) = meter {
                    for run in &s.runs {
                        for usage in &run.usage {
                            m.record_resumed(Stage::Finder, &piece::response_of(options, usage));
                        }
                    }
                }
                if let Some(last) = s.runs.last() {
                    agent.release(&last.conversation);
                }
                (Ok(s.runs), true)
            }
            None => {
                let admitted = match meter {
                    Some(m) => m.admit().await.map(Some),
                    None => Ok(None),
                };
                match admitted {
                    Err(crate::ai_audit::CapReached) => {
                        let outage = meter.is_some_and(UsageMeter::outage_stopped);
                        let cause =
                            meter.map_or(crate::cost_cap::CAUSE_LIMIT_REACHED, |m| m.stop_cause());
                        failed.push(FailedPass {
                            repo: repo.to_string(),
                            pass: "agent finder, joints between parts".to_string(),
                            reason: if outage {
                                format!(
                                    "NOT RUN: the run stopped because {} before the joints between the parts were reviewed. This inspection is incomplete.",
                                    meter.map_or(crate::run_health::STOP_PHRASE_UNREACHABLE, |m| m.stop_phrase())
                                )
                            } else {
                                format!("NOT RUN: {cause} before the joints between the parts were reviewed. This inspection is incomplete.")
                            },
                            files_not_reviewed: 0,
                            class: if outage {
                                FailureClass::OutageStop
                            } else {
                                FailureClass::SpendLimit
                            },
                            files: Vec::new(),
                            attempts: Vec::new(),
                            scope_note: false,
                        });
                        (Ok(Vec::new()), false)
                    }
                    Ok(mut permit) => {
                        let mut runs = joints::run_joints(&shared, &input, false).await;
                        let first = runs.as_deref().unwrap_or_default();
                        let next =
                            second_attempt::next(&shared, first, &mut permit, false, unusable);
                        match next.await {
                            Next::Keep => {}
                            Next::Again(first) => {
                                let second = joints::run_joints(&shared, &input, true).await;
                                if first.may_stand {
                                    after =
                                        second_attempt::outcome(&shared, &first, &second, unusable);
                                }
                                let not_used = if after.is_none() {
                                    discarded = Some(first);
                                    std::mem::replace(&mut runs, second)
                                } else {
                                    second
                                };
                                let not_used = not_used.unwrap_or_default();
                                unused = OtherAttempt::of(scope, &not_used);
                            }
                            Next::Stopped(first, refused) if first.may_stand => {
                                after = Some(After::NotStarted(refused.cause));
                            }
                            Next::Stopped(first, refused) => {
                                failed.push(FailedPass {
                                    repo: repo.to_string(),
                                    pass: "agent finder, joints between parts".to_string(),
                                    reason: refused.reason(),
                                    files_not_reviewed: 0,
                                    class: refused.class,
                                    files: Vec::new(),
                                    attempts: Vec::new(),
                                    scope_note: false,
                                });
                                if let Some(last) = failed.last_mut() {
                                    first.add_to(std::slice::from_mut(last));
                                }
                                let first_runs = runs.unwrap_or_default();
                                unused = OtherAttempt::of(scope, &first_runs);
                                runs = Ok(Vec::new());
                            }
                        }
                        (runs, false)
                    }
                }
            }
        };
        if let Some(activity) = &shared.activity {
            activity.ended(matches!(&runs, Ok(runs) if runs.is_empty()));
        }
        scope::record_unused_joints(&mut extras, &key, unused.clone());
        match runs {
            Ok(runs) if runs.is_empty() => {
                unresolved = joints::unresolved_findings(
                    repo,
                    &input.leads,
                    &input.leads.iter().map(|l| l.n).collect::<Vec<_>>(),
                    &model_files,
                );
            }
            Ok(runs) => {
                let mut jr = joints::report_of(&shared, &input, runs, &adopted_all);
                jr.replayed = replayed;
                let clean = jr.failures.is_empty();
                let note = discarded
                    .as_ref()
                    .map(|d| d.note("the joints between the parts"));
                extras.notes.extend(note.clone());
                if let Some(d) = &discarded {
                    d.add_to(&mut jr.failures);
                }
                if let Some(after) = &after {
                    after.add_to(&shared, &mut jr.failures);
                }
                scope::record_joints(&mut extras, &key, &jr, scope);
                failed.append(&mut jr.failures);
                extras.notes.append(&mut jr.notes);
                joints_findings = std::mem::take(&mut jr.findings);
                joints_proposed = std::mem::take(&mut jr.proposed);
                joints_problems = std::mem::take(&mut jr.problems);
                joints_left_out = std::mem::take(&mut jr.left_out);
                unresolved = std::mem::take(&mut jr.unresolved);
                if !replayed {
                    if clean {
                        if let Ok(text) = serde_json::to_string(&StoredPiece {
                            runs: jr.runs.clone(),
                            problems: Some(joints_problems.len()),
                            discarded: note,
                            unused,
                        }) {
                            store(&shared, &checkpoint_line(options, key, &jr.usage, text));
                        }
                    } else if let Some(m) = meter.filter(|_| after.is_none()) {
                        for usage in &jr.usage {
                            m.record_wasted(Stage::Finder, &piece::response_of(options, usage));
                        }
                    }
                }
            }
            Err(e) => {
                if let Some(m) = meter {
                    m.record_failed(Stage::Finder, &e);
                }
                let mut record =
                    crate::ai_audit::AttemptRecord::new(&options.backend, &options.model);
                record.message = camerata_llm::failure::scrub_message(
                    &e.to_string(),
                    camerata_llm::failure::MAX_RECORD_MESSAGE_CHARS,
                );
                failed.push(FailedPass {
                    repo: repo.to_string(),
                    pass: "agent finder, joints between parts".to_string(),
                    reason: e.to_string(),
                    files_not_reviewed: 0,
                    class: crate::ai_audit::classify_pass_error(&e),
                    files: Vec::new(),
                    attempts: camerata_llm::failure::attempts_of(&e),
                    scope_note: false,
                });
                if let (Some(d), Some(last)) = (&discarded, failed.last_mut()) {
                    d.add_to(std::slice::from_mut(last));
                }
                unresolved = joints::unresolved_findings(
                    repo,
                    &input.leads,
                    &input.leads.iter().map(|l| l.n).collect::<Vec<_>>(),
                    &model_files,
                );
            }
        }
    } else {
        if reports.len() >= 2 && any_run && any_part_failed {
            extras.notes.push(format!(
                "{repo}: the joints between the parts were not reviewed because a part failed; \
                 the leads became problems needing a decision, and a resume pays for the joints call once"
            ));
        }
        // A repository that is one piece makes no joints call. A lead it still holds (a place
        // outside every file it was given) is never dropped.
        unresolved = joints::unresolved_findings(
            repo,
            &input.leads,
            &input.leads.iter().map(|l| l.n).collect::<Vec<_>>(),
            &model_files,
        );
    }

    // Conventions from the answers.
    let alternatives = crate::onboard::build_rule_alternatives(
        corpus,
        selected.iter().map(|r| r.id.as_str()),
        &crate::choice_rules::chosen_with_picks(
            &options.chosen_options,
            selected
                .iter()
                .map(|r| (r.id.as_str(), r.directive.as_str())),
            corpus,
        ),
    );
    listed_places::count_when_all_say_nothing(&mut reports, corpus);
    correct_here::take_out_correct_places(
        &mut reports,
        (&joints_findings, &joints_problems),
        &model_files,
        corpus,
    );
    let answered: Vec<usize> = reports
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.effective.is_empty())
        .map(|(i, _)| i)
        .collect();
    let piece_answers: Vec<Vec<checklist::EffectiveAnswer>> = answered
        .iter()
        .map(|&i| reports[i].effective.clone())
        .collect();
    // The census and the further places quote a client's lines: cut them from a set redacted as
    // a whole even when the operator switched model redaction off (#856 story 3).
    let shown_files = crate::onboard::redact::model_files_for_display(&model_files);
    let conv = conventions::conventions_against(
        repo,
        &alternatives,
        &piece_answers,
        &shown_files,
        &selected,
        corpus,
        scope::given_standards(scope),
    );
    extras.notes.extend(conv.notes.iter().cloned());
    if let Some(note) = agent.trace_note() {
        extras.notes.push(format!("{repo}: {note}"));
    }

    // A problem that is not a departure from the standard of the rule it was cited to is never
    // thrown out: it moves to the next rule it was cited to that it belongs under, else to its
    // own label. It stays listed on the rule's conforming places. The exception is a problem that
    // only calls an accepted way of a choice rule wrong: it is refused, marked and counted.
    let note_only = crate::note_only::ids(corpus);
    let mut refused_problems = 0usize;
    let mut statements = Statements::default();
    for r in &mut reports {
        mark_named_faults(
            &mut r.findings,
            &r.problems,
            &conv.records,
            &conv.open_choices,
            corpus,
            &adopted_all,
            &mut statements,
        );
        refused_problems += rekey_non_departing(
            &mut r.findings,
            &r.problems,
            &conv.records,
            &conv.open_choices,
            &note_only,
            &adopted_all,
        );
    }
    mark_named_faults(
        &mut joints_findings,
        &joints_problems,
        &conv.records,
        &conv.open_choices,
        corpus,
        &adopted_all,
        &mut statements,
    );
    refused_problems += rekey_non_departing(
        &mut joints_findings,
        &joints_problems,
        &conv.records,
        &conv.open_choices,
        &note_only,
        &adopted_all,
    );
    if refused_problems > 0 {
        extras.notes.push(format!(
            "{repo}: {refused_problems} problem(s) called an accepted way of a rule that describes \
             a choice wrong; they were refused and kept with the thrown out rows"
        ));
    }

    // Every further place of a problem is a sibling row of it, from the model's own `places` (a
    // cited rule's option places are census only). No producer writes
    // `also_locations`; each place is a copy of the problem at its own path, line and snippet,
    // in the same sub-group, so the places share one fix.
    let mut siblings: Vec<Finding> = Vec::new();
    let mut texts = OwnTexts::new(
        conv.open_choices.union(&note_only).cloned().collect(),
        &model_files,
    );
    for r in &reports {
        places_as_rows(
            repo,
            &r.findings,
            &r.problems,
            &shown_files,
            corpus,
            &mut texts,
            &mut siblings,
        );
    }
    places_as_rows(
        repo,
        &joints_findings,
        &joints_problems,
        &shown_files,
        corpus,
        &mut texts,
        &mut siblings,
    );
    for r in &mut reports {
        texts.finish_main_rows(&mut r.findings, &r.problems);
    }
    texts.finish_main_rows(&mut joints_findings, &joints_problems);
    if options.text_per_place {
        let mut counts = super::place_texts::Counts::default();
        for problems in reports
            .iter()
            .map(|r| &r.problems)
            .chain([&joints_problems])
        {
            counts.add(problems);
        }
        let mut left_out: Vec<_> = reports.iter().flat_map(|r| r.left_out.clone()).collect();
        left_out.append(&mut joints_left_out);
        extras.notes.extend(counts.notes(repo, &left_out));
    }

    restore_places_no_way_lists(&mut siblings, &conv.records, &conv.open_choices, &note_only);
    statements.mark_further_places(&mut siblings, &conv.records);

    // Every problem so far, in piece order.
    let mut rows: Vec<Finding> = Vec::new();
    let mut proposed: Vec<ProposedRule> = Vec::new();
    for r in &mut reports {
        rows.append(&mut r.findings);
        proposed.append(&mut r.proposed);
    }
    extras.problems_total = rows.len() + joints_findings.len();
    rows.append(&mut joints_findings);
    proposed.append(&mut joints_proposed);
    extras.problems_without_rule = rows
        .iter()
        .filter(|f| !adopted_all.contains(&f.rule_id.to_ascii_uppercase()))
        .count();
    rows.extend(siblings);
    rows.extend(unresolved);
    rows.extend(joints::unresolved_findings(
        repo,
        &leads_outside,
        &leads_outside.iter().map(|l| l.n).collect::<Vec<_>>(),
        &model_files,
    ));
    // A refused problem covers no place: a place of the same problem that does depart keeps its
    // own departure row.
    let (refused_rows, kept) = rows.into_iter().partition::<Vec<_>, _>(|f| {
        crate::engine_discard::reason_of(f) == Some(crate::engine_discard::ACCEPTED_WAY)
    });
    let mut rows = kept;
    // The line a model names can be off by a few. The quote decides, before the engine asks who already
    // reports a place: else that place would have the model's row and the engine's own beside it.
    crate::ai_audit::resolve_finding_lines(&mut rows, &model_files);
    for c in &conv.records {
        crate::conventions::give_way(&mut rows, c);
    }
    let (departures, held_places, place_notes) =
        conventions::departure_and_held_rows(&conv.records, &rows, corpus);
    extras.notes.extend(place_notes);
    rows.extend(departures);
    rows.extend(held_places);
    // The deterministic backstop: a reviewer-addressed phrase in the code is a row of its own, so
    // the plant is seen even when the model obeyed it and reported nothing (the same checker the
    // floor runs when the rule is armed; the combined set collapses the same place later).
    let planted = crate::onboard::audit_architectural(
        repo,
        &owed_files,
        &HashSet::from([
            camerata_checks::ai_reviewer_injection_checker::RULE_AI_REVIEWER_INSTRUCTIONS,
        ]),
        controls.highlight_budget(),
    );
    for row in planted {
        let already = rows.iter().any(|f| {
            f.rule_id.eq_ignore_ascii_case(&row.rule_id)
                && (f.path.as_str(), f.line) == (row.path.as_str(), row.line)
        });
        if !already {
            rows.push(row);
        }
    }
    let mut seen = HashSet::new();
    proposed.retain(|p| seen.insert(p.id.clone()));

    rows.extend(refused_rows.iter().cloned());
    let mut stage_samples: Vec<StageSample> = Vec::new();
    stage_samples.push(StageSample {
        stage: "agent-finder".to_string(),
        rows_in: rows.len(),
        rows_out: rows.len(),
        accounting: StageAccounting::default(),
        model: Some(options.model.clone()),
    });
    if !refused_rows.is_empty() {
        let mut acc = StageAccounting::default();
        acc.other
            .push(("accepted_way_refused".to_string(), refused_rows.len()));
        stage_samples.push(StageSample {
            stage: "agent-finder-accepted-way-refusal".to_string(),
            rows_in: rows.len(),
            rows_out: rows.len() - refused_rows.len(),
            accounting: acc,
            model: None,
        });
    }

    // Anchor, set aside what the parser threw out, same-rule same-place dedup and merge.
    crate::ai_audit::resolve_finding_lines(&mut rows, &model_files);
    let (thrown_out, kept) = crate::engine_discard::split_discarded(rows);
    let mut parked = thrown_out;
    let mut rows = kept;
    {
        let rows_in = rows.len();
        crate::ai_audit::dedup_findings_keep_max_severity(&mut rows);
        let rows_after_dedup = rows.len();
        crate::review_tree::mark_located(&mut rows, &model_files);
        let collapse =
            crate::review_tree::collapse_identical(rows, &crate::review_tree::ToolMap::builtin());
        let mut acc = collapse.accounting();
        acc.deduped = rows_in.saturating_sub(rows_after_dedup);
        rows = collapse.rows;
        stage_samples.push(StageSample {
            stage: "ai-location-merge".to_string(),
            rows_in,
            rows_out: rows.len(),
            accounting: acc,
            model: None,
        });
    }

    // The wording floors and ceilings, which run after the agent's own rating.
    rows = own_texts::rated_by_words(rows, &texts);

    // A rule with no convention emits no per-site problems: any stray problem under it is set
    // aside, and exactly one information row stands for the rule. A place that is always wrong is no
    // stray problem: it keeps its row whatever the convention is.
    let recs = conv.recommendations;
    // Nothing that reports a fault is left under a rule that only notes, and nothing that was
    // filed there is set aside with the rows of an unsettled convention.
    crate::note_only::move_faults_off(&mut rows, &note_only);
    let no_convention: HashSet<String> = recs
        .iter()
        .filter(|r| r.no_convention)
        .map(|r| r.rule_id.to_ascii_uppercase())
        .filter(|r| !note_only.contains(r))
        .collect();
    let mut dropped_no_convention = 0usize;
    if !no_convention.is_empty() {
        for f in &mut rows {
            let bare = crate::rule_fit::unmarked_rule_id(&f.rule_id).to_ascii_uppercase();
            // An agent problem is never set aside (it was moved off the rule above).
            if no_convention.contains(&bare)
                && !f.captures.contains_key(FINDER_PROBLEM_CAPTURE)
                && !crate::conventions::is_wrong_way_row(f)
                && !crate::engine_discard::is_discarded(f)
            {
                crate::engine_discard::mark(f, crate::engine_discard::NO_CONVENTION);
                dropped_no_convention += 1;
            }
        }
    }
    let (thrown_out, kept) = crate::engine_discard::split_discarded(std::mem::take(&mut rows));
    parked.extend(thrown_out);
    let mut verified = kept;
    if dropped_no_convention > 0 {
        let mut acc = StageAccounting::default();
        acc.other.push((
            "no_convention_rule_filtered".to_string(),
            dropped_no_convention,
        ));
        stage_samples.push(StageSample {
            stage: "agent-finder-no-convention-filter".to_string(),
            rows_in: verified.len() + dropped_no_convention,
            rows_out: verified.len(),
            accounting: acc,
            model: None,
        });
    }
    statements.note(&mut verified);
    let for_the_app: Vec<Finding> = conv
        .violates
        .into_iter()
        .filter_map(|f| match record_of(&f.rule_id, &conv.records) {
            Some(c) => crate::conventions::row_for_the_app(f, c, &verified),
            None => Some(f),
        })
        .collect();
    if !for_the_app.is_empty() {
        let rows_in = verified.len();
        verified.extend(for_the_app);
        let mut acc = StageAccounting::default();
        acc.push_added("violates_option_emitted", verified.len() - rows_in);
        stage_samples.push(StageSample {
            stage: "violates-option-emission".to_string(),
            rows_in,
            rows_out: verified.len(),
            accounting: acc,
            model: None,
        });
    }
    // Tag every problem under a rule judged against one option with that option.
    if !recs.is_empty() {
        let by_rule: HashMap<&str, &str> = recs
            .iter()
            .filter(|r| !r.no_convention)
            .map(|r| (r.rule_id.as_str(), r.recommended_option_id.as_str()))
            .collect();
        for f in &mut verified {
            if let Some(id) = by_rule.get(f.rule_id.to_ascii_uppercase().as_str()) {
                f.evaluated_option_id = Some((*id).to_string());
            }
        }
    }
    // Kinds, then the three information rows, as the engine writes them.
    let mut records = conv.records;
    crate::conventions::tag(&mut verified, &mut records);
    extras.conventions = records;
    let mut observed =
        crate::ai_audit::conventions_observed_findings(repo, &verified, &recs, &alternatives);
    crate::conventions::complete_observed_rows(&mut observed, &extras.conventions);
    let mixes = conventions::mixes_of_accepted_ways(&extras.conventions, &verified, corpus);
    observed.retain(|f| {
        !mixes
            .iter()
            .any(|m| m.rule_id.eq_ignore_ascii_case(&f.rule_id))
            && !extras.conventions.iter().any(|c| {
                c.rule_id.eq_ignore_ascii_case(&f.rule_id)
                    && crate::conventions::has_departing_finder_row(c, &verified)
            })
    });
    let mut unsettled = crate::ai_audit::no_convention_findings(repo, &recs);
    unsettled.extend(crate::ai_audit::no_convention_findings(repo, &mixes));
    let mut skipped_rules: Vec<(String, String)> = Vec::new();
    {
        let plan =
            crate::scan_routing::plan_routes(&selected, &owed_files, options.applies_to_routing);
        let _ =
            crate::ai_audit::routing::runnable_units(&owed_files, &plan, None, &mut skipped_rules);
    }
    for (stage, new_rows) in [
        ("convention-observed-emission", observed),
        ("no-convention-emission", unsettled),
        (
            "not-assessed-emission",
            crate::ai_audit::not_assessed_findings(repo, &skipped_rules),
        ),
    ] {
        let mut new_rows = new_rows;
        if new_rows.is_empty() {
            continue;
        }
        crate::note_only::word_notes(&mut new_rows, &note_only);
        let rows_in = verified.len();
        verified.extend(new_rows);
        let mut acc = StageAccounting::default();
        acc.push_added(stage, verified.len() - rows_in);
        stage_samples.push(StageSample {
            stage: stage.to_string(),
            rows_in,
            rows_out: verified.len(),
            accounting: acc,
            model: None,
        });
    }
    verified.extend(parked);

    // The extras: coverage, partial rules, rules every piece found not applicable.
    let mut rule_pieces: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    for r in &reports {
        for rule in &r.checklist_rules {
            let entry = rule_pieces.entry(rule.to_ascii_uppercase()).or_default();
            entry.0 += 1;
            if r.not_applicable
                .iter()
                .any(|n| n.eq_ignore_ascii_case(rule))
            {
                entry.1 += 1;
            }
            if r.not_a_problem_here
                .iter()
                .any(|n| n.eq_ignore_ascii_case(rule))
            {
                entry.2 += 1;
            }
        }
    }
    if options.rule_index {
        let mut answers = RuleIndexAnswers::default();
        for r in &reports {
            answers.rules_asked += r.checklist_rules.len();
            answers.not_applicable += r.not_applicable.len();
            answers.not_applicable_from_index += r.not_applicable_from_index.len();
            answers.rules_text_not_given += r.rules_text_not_given.len();
        }
        extras.rule_index_answers = Some(answers);
    }
    if options.app_server_lists {
        let n = reports.len();
        extras.app_server = Some(crate::app_server::entries::join(reports.iter_mut().map(
            |r| {
                let part = format!("part {} of {n}", r.index + 1);
                (part, r.app_server.take())
            },
        )));
    }
    for r in &mut reports {
        if let Some(mut c) = r.coverage.take() {
            c.clean_rules = r
                .effective
                .iter()
                .filter(|a| matches!(a.state, checklist::Effective::Clean(_)))
                .map(|a| a.rule.clone())
                .collect();
            extras.coverage.push(c);
        }
        extras.partial_rules.append(&mut r.partial_rules);
        extras
            .not_a_problem_notes
            .append(&mut r.not_a_problem_lines);
    }
    let partial_ids: HashSet<String> = extras
        .partial_rules
        .iter()
        .map(|p| p.rule_id.to_ascii_uppercase())
        .collect();
    extras.not_applicable_rules = rule_pieces
        .iter()
        .filter(|(rule, (asked, na, _))| *asked > 0 && asked == na && !partial_ids.contains(*rule))
        .map(|(rule, _)| rule.clone())
        .collect();
    extras.not_a_problem_rules = rule_pieces
        .into_iter()
        .filter(|(rule, (asked, na, nph))| {
            *asked > 0 && *nph > 0 && asked == &(na + nph) && !partial_ids.contains(rule)
        })
        .map(|(rule, _)| rule)
        .collect();
    Ok((verified, proposed, recs, failed, stage_samples, extras))
}

tokio::task_local! {
    static FINDER_ACTIVITY: FinderActivity;
}

/// Run `fut` with the finder's model calls shown in Agent activity when `activity` is `Some`,
/// carried with the future like the finder setup: never global.
pub async fn with_finder_activity<F: std::future::Future>(
    activity: Option<FinderActivity>,
    fut: F,
) -> F::Output {
    match activity {
        Some(a) => FINDER_ACTIVITY.scope(a, fut).await,
        None => fut.await,
    }
}

tokio::task_local! {
    static AGENT_OVERRIDE: std::sync::Arc<dyn PieceAgent>;
}

tokio::task_local! {
    /// Set for a rerun of a saved run's deterministic stages (#588): the run's list of model
    /// replies it needed and did not hold. While it is set no agent is ever built or asked.
    static STORE_ONLY: crate::run_store::store_only::StoreOnlyMisses;
}

/// Run `fut` as a rerun's finder when `misses` is set: every piece is answered from the run's
/// stored lines or is a miss, whatever agent the run would have built or a test handed in.
/// Carried with the future like the finder's setup: never global.
pub async fn with_optional_store_only<F: std::future::Future>(
    misses: Option<crate::run_store::store_only::StoreOnlyMisses>,
    fut: F,
) -> F::Output {
    match misses {
        Some(m) => STORE_ONLY.scope(m, fut).await,
        None => fut.await,
    }
}

/// Run `fut` with `agent` standing in for the run's piece agent. The one test seam of the finder,
/// carried with the future the way the run's checkpoint folder is
/// ([`crate::checkpoint::with_run_checkpoints`]): never global, so two runs in one process cannot
/// see each other's agent. Production never sets it.
pub async fn with_agent_override<F: std::future::Future>(
    agent: std::sync::Arc<dyn PieceAgent>,
    fut: F,
) -> F::Output {
    AGENT_OVERRIDE.scope(agent, fut).await
}

/// The test agent standing in for the run's piece agent in the caller's task, if one does (see
/// [`with_agent_override`]). A job that runs its audit in a task of its own reads it before the
/// task starts and carries it there with [`with_carried_agent_override`]. Production never sets
/// one, so this is `None` there.
pub fn current_agent_override() -> Option<std::sync::Arc<dyn PieceAgent>> {
    AGENT_OVERRIDE.try_with(std::sync::Arc::clone).ok()
}

/// Run `fut` with `agent` standing in for the run's piece agent when it is `Some` (the value
/// [`current_agent_override`] read in the task that started the job), else as it is.
pub async fn with_carried_agent_override<F: std::future::Future>(
    agent: Option<std::sync::Arc<dyn PieceAgent>>,
    fut: F,
) -> F::Output {
    match agent {
        Some(agent) => with_agent_override(agent, fut).await,
        None => fut.await,
    }
}

/// Whether a test agent stands in for the run's piece agent (see [`with_agent_override`]).
pub fn agent_override_is_set() -> bool {
    #[cfg(any(test, feature = "test-support"))]
    {
        if AGENT_FACTORY_OVERRIDE.try_with(|_| ()).is_ok() {
            return true;
        }
    }
    AGENT_OVERRIDE.try_with(|_| ()).is_ok()
}

/// Builds a test agent from the run's shared meter (`test-support` only).
#[cfg(any(test, feature = "test-support"))]
pub type AgentFactoryOverride = std::sync::Arc<
    dyn Fn(std::sync::Arc<UsageMeter>) -> std::sync::Arc<dyn PieceAgent> + Send + Sync,
>;

#[cfg(any(test, feature = "test-support"))]
tokio::task_local! {
    static AGENT_FACTORY_OVERRIDE: AgentFactoryOverride;
}

/// Run `fut` with a test agent that is built, once for each repository, from the run's own
/// shared meter: the seam that lets a test put the real API transport over a scripted wire, with
/// every turn counted on the run's meter. Carried with the future like [`with_agent_override`].
#[cfg(any(test, feature = "test-support"))]
pub async fn with_agent_factory_override<F: std::future::Future>(
    factory: AgentFactoryOverride,
    fut: F,
) -> F::Output {
    AGENT_FACTORY_OVERRIDE.scope(factory, fut).await
}

/// The agent factory override in scope here, if any (`test-support` only): a job the app spawns
/// carries it into its own task, the way the app's other test seams are carried.
#[cfg(any(test, feature = "test-support"))]
pub fn agent_factory_override_in_scope() -> Option<AgentFactoryOverride> {
    AGENT_FACTORY_OVERRIDE.try_with(std::sync::Arc::clone).ok()
}

/// Run `fut` under `factory` when there is one (`test-support` only).
#[cfg(any(test, feature = "test-support"))]
pub async fn with_optional_agent_factory_override<F: std::future::Future>(
    factory: Option<AgentFactoryOverride>,
    fut: F,
) -> F::Output {
    match factory {
        Some(f) => AGENT_FACTORY_OVERRIDE.scope(f, fut).await,
        None => fut.await,
    }
}

pub use super::cli_agent::EngagementKind;

/// Everything the command line decides about the run's finder agent, as one value built once
/// before the audit starts and carried into it ([`with_finder_setup`]). The command line never
/// builds a finder agent itself: the run builds it, on the run's own shared meter, from this.
#[derive(Clone, PartialEq, Eq)]
pub struct FinderSetup {
    /// The run's folder for the command line transport's rooms (never inside the client's repo).
    pub rooms_dir: std::path::PathBuf,
    /// The Anthropic key from the credential store. `None` when there is none.
    pub api_key: Option<String>,
    /// The kind of engagement the run is for.
    pub engagement: EngagementKind,
}

impl std::fmt::Debug for FinderSetup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FinderSetup")
            .field("rooms_dir", &self.rooms_dir)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("engagement", &self.engagement)
            .finish()
    }
}

/// The finder setup for a run: the rooms folder (an engine-owned folder, never inside the
/// client's repository), the saved Anthropic key and the kind of engagement, built once here and
/// carried into the audit. The run builds the agent from it on its own shared meter. `Err` before
/// anything is spent when the API backend has no key. The ONE place a [`FinderSetup`] is built
/// outside tests: the command line and the server's scan path both come through
/// [`finder_setup_for_run`], which calls this.
pub fn finder_setup(
    backend: crate::llm::Backend,
    api_key: Option<String>,
    rooms_dir: std::path::PathBuf,
    client_engagement: bool,
) -> Result<FinderSetup, String> {
    let api_key = api_key
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty());
    if backend == crate::llm::Backend::Api && api_key.is_none() {
        return Err("the API backend needs an Anthropic key".to_string());
    }
    Ok(FinderSetup {
        rooms_dir,
        api_key,
        engagement: if client_engagement {
            EngagementKind::Client
        } else {
            EngagementKind::Internal
        },
    })
}

/// The setup a run carries, or `None` when it runs the engine finder. Only a run whose controls
/// choose the agent finder, whose AI review is not blocked, and that has no test agent standing
/// in gets one. The rooms folder is `finder-rooms` inside the run's own folder (`run_dir`), else
/// inside the per-user state folder. The key comes from the saved credentials, never the
/// environment of the caller's choosing.
pub fn finder_setup_for_run(
    controls: &RunControls,
    ai_review_blocked: bool,
    backend: crate::llm::Backend,
    creds: &dyn crate::credentials::CredentialStore,
    run_dir: Option<&std::path::Path>,
    client_engagement: bool,
) -> Result<Option<FinderSetup>, String> {
    if controls.finder != super::FinderChoice::Agent || ai_review_blocked || agent_override_is_set()
    {
        return Ok(None);
    }
    let rooms_dir = run_dir
        .map_or_else(
            crate::scan_cache::state_dir::dir,
            std::path::Path::to_path_buf,
        )
        .join("finder-rooms");
    finder_setup(
        backend,
        crate::credentials::anthropic_api_key(creds),
        rooms_dir,
        client_engagement,
    )
    .map(Some)
}

/// Run `fut` with `setup` as the run's finder setup when there is one, else as it is.
pub async fn with_optional_finder_setup<F: std::future::Future>(
    setup: Option<FinderSetup>,
    fut: F,
) -> F::Output {
    match setup {
        Some(setup) => with_finder_setup(setup, fut).await,
        None => fut.await,
    }
}

tokio::task_local! {
    static FINDER_SETUP: std::sync::Arc<FinderSetup>;
}

/// Run `fut` with `setup` as the run's finder setup, carried with the future like the test seam
/// [`with_agent_override`] and the run's checkpoint folder: never global.
pub async fn with_finder_setup<F: std::future::Future>(setup: FinderSetup, fut: F) -> F::Output {
    FINDER_SETUP.scope(std::sync::Arc::new(setup), fut).await
}

/// What the run needs to build its piece agent, resolved from the setup.
pub(crate) struct AgentBuild {
    pub backend: crate::llm::Backend,
    pub api_key: Option<String>,
    pub work_dir: std::path::PathBuf,
    pub engagement: EngagementKind,
}

/// Resolve the agent build from the run's setup. With no setup the command line backend is an
/// error (its rooms never go under the system temp folder), the key falls back to the one the
/// run's model client holds, and the engagement kind is the strict one (client).
pub(crate) fn resolve_agent_build(
    setup: Option<&FinderSetup>,
    llm_key: Option<&str>,
    backend: crate::llm::Backend,
) -> anyhow::Result<AgentBuild> {
    let work_dir = match (setup, backend) {
        (Some(s), _) => s.rooms_dir.clone(),
        (None, crate::llm::Backend::Cli) => anyhow::bail!(
            "the command line backend needs a finder setup naming a folder for its rooms; none \
             was given, so nothing was run"
        ),
        (None, crate::llm::Backend::Api) => std::path::PathBuf::new(),
    };
    Ok(AgentBuild {
        backend,
        api_key: setup
            .and_then(|s| s.api_key.clone())
            .or_else(|| llm_key.map(str::to_string)),
        work_dir,
        engagement: setup.map_or(EngagementKind::Client, |s| s.engagement),
    })
}

/// Find the problems of one repository for the scan loop: build the run's piece agent (the test
/// override, else the factory [`super::piece_agent_for`] from the run's finder setup, on the
/// run's shared meter) and call [`find_repo`]. The model, the force-pieces setting and the pieces
/// in flight come from the run's controls and backend, never from the environment.
#[allow(clippy::too_many_arguments)]
pub async fn find_repo_for_run(
    llm: &dyn crate::llm::LlmPort,
    repo: &str,
    files: &[(String, String)],
    left_out: &LeftOutNames,
    selected: &[AuditRule],
    corpus: Option<&camerata_rules::RuleSet>,
    controls: &RunControls,
    chosen_options: &HashMap<String, String>,
    backend_resolution: &crate::llm::BackendResolution,
    meter: Option<&std::sync::Arc<UsageMeter>>,
) -> anyhow::Result<FinderResult> {
    find_repo_for_run_with(
        llm,
        repo,
        files,
        left_out,
        selected,
        corpus,
        controls,
        chosen_options,
        backend_resolution,
        meter,
        &real_agent,
    )
    .await
}

/// The agent a run builds when no test hands one in.
fn real_agent(
    controls: &RunControls,
    build: &AgentBuild,
    meter: std::sync::Arc<UsageMeter>,
) -> anyhow::Result<Box<dyn PieceAgent>> {
    super::piece_agent_for(
        controls,
        build.backend,
        build.api_key.as_deref(),
        &build.work_dir,
        meter,
        build.engagement,
    )
}

/// The agent factory [`find_repo_for_run_with`] calls once: the run's controls, what the setup
/// resolved to and the run's shared meter.
pub(crate) type AgentFactory<'a> = dyn Fn(&RunControls, &AgentBuild, std::sync::Arc<UsageMeter>) -> anyhow::Result<Box<dyn PieceAgent>>
    + Sync
    + 'a;

/// [`find_repo_for_run`] with the factory a test can replace.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn find_repo_for_run_with(
    llm: &dyn crate::llm::LlmPort,
    repo: &str,
    files: &[(String, String)],
    left_out: &LeftOutNames,
    selected: &[AuditRule],
    corpus: Option<&camerata_rules::RuleSet>,
    controls: &RunControls,
    chosen_options: &HashMap<String, String>,
    backend_resolution: &crate::llm::BackendResolution,
    meter: Option<&std::sync::Arc<UsageMeter>>,
    factory: &AgentFactory<'_>,
) -> anyhow::Result<FinderResult> {
    let backend = backend_of(backend_resolution);
    let options = FinderOptions {
        left_out: left_out.clone(),
        ..options_for(controls, chosen_options, backend)
    };
    let empty = camerata_rules::RuleSet::default();
    let agent = agent_for_run(llm, controls, backend, meter, factory)?;
    find_repo(
        &*agent,
        repo,
        files,
        selected,
        corpus.unwrap_or(&empty),
        controls,
        &options,
        meter.map(|m| &**m),
    )
    .await
}

fn backend_of(resolution: &crate::llm::BackendResolution) -> crate::llm::Backend {
    match resolution {
        crate::llm::BackendResolution::Api => crate::llm::Backend::Api,
        crate::llm::BackendResolution::Cli | crate::llm::BackendResolution::Blocked { .. } => {
            crate::llm::Backend::Cli
        }
    }
}

/// The finder's settings in a run, but for the names of the files no room shows.
fn options_for(
    controls: &RunControls,
    chosen_options: &HashMap<String, String>,
    backend: crate::llm::Backend,
) -> FinderOptions {
    FinderOptions {
        model: super::finder_model_for(controls),
        force_pieces: controls.finder_force_pieces,
        applies_to_routing: controls.efficiency.applies_to_routing,
        pieces_in_flight: super::pieces_in_flight_for(backend),
        chosen_options: chosen_options.clone(),
        backend: match backend {
            crate::llm::Backend::Api => "api".to_string(),
            crate::llm::Backend::Cli => "cli".to_string(),
        },
        rule_index: controls.review.finder_rule_index,
        app_server_lists: controls.compares_app_and_server(),
        name_links: controls.traces_open_questions(),
        text_per_place: controls.writes_text_per_place(),
        start_day: crate::run_store::inspection_date::start_day_in_scope(),
        left_out: LeftOutNames::default(),
    }
}

/// The agent of a run: the store-only one of a rerun, the one a test handed in, else a real one
/// from the run's setup. One place, so no step of the finder can reach a model another way.
fn agent_for_run(
    llm: &dyn crate::llm::LlmPort,
    controls: &RunControls,
    backend: crate::llm::Backend,
    meter: Option<&std::sync::Arc<UsageMeter>>,
    factory: &AgentFactory<'_>,
) -> anyhow::Result<std::sync::Arc<dyn PieceAgent>> {
    // A rerun of the deterministic stages never asks a model (#588): whatever agent would have
    // been built or handed in, the pieces are answered from the run's stored lines or they are a
    // miss. Decided before anything else, so no seam below can reach a real or scripted agent.
    // A rerun that lost its store-only twin refuses; it never falls through to a real agent.
    if STORE_ONLY.try_with(|_| ()).is_err() && crate::checkpoint::in_rerun_scope() {
        anyhow::bail!(
            "this is a rerun of the deterministic stages and no store-only finder is in place, \
             so no agent is built and nothing was sent"
        );
    }
    if let Ok(misses) = STORE_ONLY.try_with(Clone::clone) {
        return Ok(std::sync::Arc::new(
            crate::run_store::store_only::StoreOnlyAgent::new(misses),
        ));
    }
    if let Ok(agent) = AGENT_OVERRIDE.try_with(std::sync::Arc::clone) {
        return Ok(agent);
    }
    // The agent is built with the run's shared meter (an agent with no meter refuses to send).
    let shared_meter = || {
        meter.map_or_else(
            || std::sync::Arc::new(UsageMeter::with_controls(controls.clone())),
            std::sync::Arc::clone,
        )
    };
    #[cfg(any(test, feature = "test-support"))]
    if let Ok(factory) = AGENT_FACTORY_OVERRIDE.try_with(std::sync::Arc::clone) {
        return Ok(factory(shared_meter()));
    }
    let setup = FINDER_SETUP.try_with(std::sync::Arc::clone).ok();
    let llm_key = llm
        .as_any()
        .downcast_ref::<crate::llm::Llm>()
        .and_then(crate::llm::Llm::api_key);
    let build = resolve_agent_build(setup.as_deref(), llm_key, backend)?;
    Ok(factory(controls, &build, shared_meter())?.into())
}

/// The captures every agent problem carries, for tests that look for one.
#[allow(dead_code)]
pub(crate) const PIECE_CAPTURE: &str = FINDER_PIECE_CAPTURE;
#[allow(dead_code)]
pub(crate) const SURE_CAPTURE: &str = FINDER_SURE_CAPTURE;
