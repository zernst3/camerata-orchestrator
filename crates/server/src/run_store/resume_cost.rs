//! What a resume would cost, and what the run already spent (#576).
//!
//! A resume shows two figures before any model call, both read from the run's folder:
//!
//! * What the stored replies already cost ([`stored_spend`]): every stored call (`calls/`), every
//!   fetched batch row (`batches/`) and every piece and joints call the agent finder kept in its
//!   checkpoint (`checkpoints/finder_<repo>.jsonl`). A spend limit on the resume counts this whole
//!   figure up front, so it holds all three. A stored reply that recorded no dollar figure is
//!   priced from its tokens, as the usage meter prices a live one. One that cannot be priced
//!   either way is counted in [`StoredSpend::unpriced`], never as nothing: a resume under a spend
//!   limit is then refused ([`super::RunStore::stored_usd_for_limit`]), because the limit could
//!   not count the whole run.
//! * What the work that remains should cost ([`estimate_remaining`]). The run's own pre-flight
//!   figures come first: the pre-flight estimate the run recorded, less everything already spent,
//!   and the agent finder's pre-flight plan (pieces, the cost of one piece, the joints calls),
//!   saved when the run started ([`crate::cost_checkpoint::CheckpointPlan::save_preflight`]).
//!   The agent finder's plan also gives the stages after the finder their own figures (#891,
//!   `CheckpointPlan::later_stages`): a group review or fix part still open is priced at its
//!   figure less what its stored calls cost, scaled by the problems the finder found against the
//!   problems the pre-flight assumed, as the live cost checkpoint scales them
//!   ([`crate::cost_checkpoint::scaled_later_stages_usd`]), so a run with nothing stored, or one
//!   partly finished, reads "up to" the whole remaining cost. Fractional pieces count as the
//!   fraction they are; while the finder is open with no problem found yet the pre-flight
//!   assumption stands; once its Scan part is done and it found no problem, a later stage with no
//!   stored calls is "not needed". The basis states the real problem count and the projection
//!   separately in whole numbers. Its calibration, alternatives and
//!   detail parts call no model (the finder rates and writes each finding itself) and are not
//!   model work. What no figure made before the run can count, the rule fit judge and the
//!   duplicate check while the finder is still to run, is named in
//!   [`ResumeEstimate::not_in_figure`].
//!   Calls to send again are priced at the average of the stored ones. Work nothing prices is
//!   named in [`ResumeEstimate::not_priced`] and the figure says it leaves it out: a stage that
//!   has not run is never shown as costing $0.00. An estimate that is not known does not refuse
//!   the resume. Under a spend limit ([`ResumeEstimate::under_limit`]) it says the limit is what
//!   holds the spend ([`NOT_KNOWN_UNDER_LIMIT`]): every resume that can send a model call runs
//!   under the run-time spend guard, which stops it at that limit.

use camerata_api_types::inspection_estimate::EstimateKind;
use std::path::Path;

use serde::Serialize;

use crate::ai_audit::agent_finder::run::{compare, StoredPiece};

use super::journal::{entry_replays, stored_batch_payments, CallEntry, CallFile, StoredResponse};
use super::{read_json, PartKind, PartRecord, PartStatus, RunRecord};
use crate::cost_checkpoint::{ReportCheck, ReportCheckFigure};

/// A figure below this is nothing (half a cent: the figures are shown to the cent).
const NOTHING_USD: f64 = 0.005;

/// What the stored replies of a run cost.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct StoredSpend {
    /// Everything that could be priced, in US dollars.
    pub usd: f64,
    /// What the run paid for calls whose replies were not kept (a finder piece that failed part way),
    /// in US dollars: what its folder says it spent ([`crate::cost_checkpoint::RunSpend`]) less
    /// `usd`. A spend limit counts it too.
    pub not_kept_usd: f64,
    /// The model of each stored reply that recorded no cost and has no list price to price its
    /// tokens from (one entry per reply). `usd` leaves these out.
    pub unpriced: Vec<String>,
    /// What the agent finder's checkpoints hold (their cost is in `usd`).
    pub finder: StoredFinder,
}

impl StoredSpend {
    /// The sentence that names what could not be priced, or `None` when everything was.
    pub(crate) fn unpriced_sentence(&self) -> Option<String> {
        if self.unpriced.is_empty() {
            return None;
        }
        let mut models: Vec<&str> = self.unpriced.iter().map(String::as_str).collect();
        models.sort_unstable();
        models.dedup();
        let models: Vec<String> = models
            .iter()
            .map(|m| {
                if m.trim().is_empty() {
                    "a model that was not recorded".to_string()
                } else {
                    (*m).to_string()
                }
            })
            .collect();
        Some(format!(
            "{} stored repl{} recorded no cost, and {} has no list price to price {} tokens from",
            self.unpriced.len(),
            if self.unpriced.len() == 1 { "y" } else { "ies" },
            join_and(&models),
            if self.unpriced.len() == 1 {
                "its"
            } else {
                "their"
            },
        ))
    }
}

/// `a`, `a and b`, `a, b and c` (no serial comma).
fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// What a stored reply cost: its recorded figure, else its tokens at the model's list prices
/// (batch prices for a batch row), as the usage meter prices a reply that reported tokens but no
/// dollars. `None` when neither is there.
fn paid_usd(r: &StoredResponse) -> Option<f64> {
    if let Some(cost) = r.cost_usd {
        return Some(cost);
    }
    let basis = if r.backend == "api/batch" {
        crate::llm::PriceBasis::batch(crate::llm::BATCH_CACHE_TTL)
    } else {
        crate::llm::PriceBasis::realtime()
    };
    crate::llm::usage_cost_usd(
        &r.model,
        &crate::llm::CallUsage {
            input: r.input_tokens,
            output: r.output_tokens,
            cache_read: r.cache_read_input_tokens,
            cache_creation: r.cache_creation_input_tokens,
            cache_creation_1h: None,
        },
        basis,
    )
}

/// What one stored call entry cost. An entry with a reply is priced from the reply (the entry's
/// own figure is that reply's cost, or nothing when it reported none); a failed call carries what
/// its refusal billed. `Err` holds the model of a reply that cannot be priced.
fn entry_paid(entry: &CallEntry) -> Result<f64, String> {
    match &entry.response {
        Some(r) if r.cost_usd.is_none() && entry.cost_usd == 0.0 => {
            paid_usd(r).ok_or_else(|| r.model.clone())
        }
        _ => Ok(entry.cost_usd),
    }
}

/// Every stored call file of the run in `dir`.
fn call_files(dir: &Path) -> Vec<CallFile> {
    std::fs::read_dir(dir.join("calls"))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter_map(|e| read_json::<CallFile>(&e.path()))
                .collect()
        })
        .unwrap_or_default()
}

/// What the agent finder's checkpoints in `dir` hold.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct StoredFinder {
    /// Finished pieces of the plan. A finished half of a piece cut in two counts as half a piece
    /// (a half of a half as a quarter), as the cost checkpoint counts it, so a planned piece is
    /// counted once however it was cut. Marker lines are not finished pieces.
    pub pieces: f64,
    /// What the finished pieces cost.
    pub pieces_usd: f64,
    /// What the marker lines cost: a piece the model refused (`<key>#refused`) or that ended on a
    /// stop that repeats (`<key>#split`). It was paid for, so it is in the stored figure, but a
    /// resume runs that piece again, so it is not the cost of a finished piece.
    pub markers_usd: f64,
    /// What the joints calls cost (one per repository whose pieces all finished).
    pub joints_usd: f64,
    /// The model of each line that cannot be priced.
    pub unpriced: Vec<String>,
    /// How many problems the finished pieces found, when every finished piece recorded its
    /// count. `None` when no piece finished or a line predates the count, so the pre-flight
    /// assumption stands instead of scaling to zero or to an unknown number.
    pub problems_found: Option<usize>,
}

/// What one line of the finder's checkpoint is, read from its key.
#[derive(Debug, Clone, Copy, PartialEq)]
enum FinderLine {
    /// The joints call of a repository: `joints:<digest>` (the agent finder's run) or a bare
    /// `joints`. The second look at an app and its server ([`compare`]) and the tracing of the open
    /// questions ([`crate::trace_questions`]) are calls beside the pieces too.
    Joints,
    /// A marker, not a finished piece: `<key>#refused` or `<key>#split`. A resume runs the piece
    /// again as two halves, `<key>/a` and `<key>/b` (a one-file piece cannot be halved and runs
    /// again whole).
    Marker,
    /// A finished piece, as the share of a planned piece it stands for: 1 for a whole piece, a
    /// half for each `/a` or `/b` cut.
    Piece(f64),
}

/// What the checkpoint line under `key` is (see `split_key` and `refused_key` in
/// `ai_audit/agent_finder/run.rs` for the markers, `expand` there for the halves).
fn finder_line(key: &str) -> FinderLine {
    // A second look that failed: it holds no answer and no cost.
    if key.ends_with(compare::FAILED_BEFORE) {
        return FinderLine::Marker;
    }
    let beside_the_pieces = [
        "joints:",
        compare::KEY_START,
        crate::trace_questions::in_scan::KEY_START,
        crate::trace_questions::second::KEY_START,
    ];
    if key == "joints" || beside_the_pieces.iter().any(|start| key.starts_with(start)) {
        return FinderLine::Joints;
    }
    if key.ends_with("#refused") || key.ends_with("#split") {
        return FinderLine::Marker;
    }
    // A planned piece's key ends in the digest of its files (`<unit>#<n>:<hex>`), never in
    // `/a` or `/b`, so every such ending is a cut.
    let mut share = 1.0f64;
    let mut rest = key;
    while let Some(parent) = rest.strip_suffix("/a").or_else(|| rest.strip_suffix("/b")) {
        share /= 2.0;
        rest = parent;
    }
    FinderLine::Piece(share)
}

/// A count of pieces in plain figures: `3`, `1.5`, `0.25`.
pub(crate) fn pieces_text(pieces: f64) -> String {
    let text = format!("{pieces:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The problems a stored finder piece line's text records, when it has the count. Reads the
/// same [`StoredPiece`] the finder writes, so the field name has one definition.
pub(super) fn line_problems(text: &str) -> Option<usize> {
    serde_json::from_str::<StoredPiece>(text)
        .ok()
        .and_then(|p| p.problems)
}

/// What the agent finder's stored pieces in `dir` cost: the finder keeps each finished piece (and
/// its joints call) in its stage checkpoint (`checkpoints/finder_<repo>.jsonl`), never under
/// `calls/`, and a resume replays every one of them onto the meter as resumed usage. So the
/// stored figure holds them too, the last line of each key as the replay reads it, priced from
/// its tokens when no cost was recorded, as the replay prices it. Other stages' checkpoint lines
/// are not added: their replies are already under `calls/` or `batches/`.
///
/// Only finished pieces are counted as pieces ([`finder_line`]): a refused or split marker was
/// paid for, so its cost is in the stored figure, but its piece runs again (in halves, or whole when
/// it is one file) and its cost stays out of the cost of one piece.
pub(crate) fn stored_finder(dir: &Path) -> StoredFinder {
    let mut out = StoredFinder::default();
    let mut problems_sum = 0usize;
    let mut problems_known = true;
    let checkpoints = crate::checkpoint::checkpoint_dir_of(dir);
    let Ok(entries) = std::fs::read_dir(&checkpoints) else {
        return out;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = name
            .strip_suffix(".jsonl")
            .filter(|s| s.starts_with("finder_"))
        else {
            continue;
        };
        for line in crate::checkpoint::StageCheckpoint::new(&checkpoints, stem).absorbed() {
            let cost = line.cost_usd.or_else(|| {
                crate::llm::usage_cost_usd(
                    &line.model,
                    &crate::llm::CallUsage {
                        input: line.input_tokens,
                        output: line.output_tokens,
                        cache_read: line.cache_read_input_tokens,
                        cache_creation: line.cache_creation_input_tokens,
                        cache_creation_1h: None,
                    },
                    crate::llm::PriceBasis::realtime(),
                )
            });
            let kind = finder_line(&line.key);
            if let FinderLine::Piece(share) = kind {
                out.pieces += share;
                match line_problems(&line.text) {
                    Some(n) => problems_sum += n,
                    None => problems_known = false,
                }
            }
            match (cost, kind) {
                (Some(c), FinderLine::Joints) => out.joints_usd += c,
                (Some(c), FinderLine::Marker) => out.markers_usd += c,
                (Some(c), FinderLine::Piece(_)) => out.pieces_usd += c,
                (None, _) => out.unpriced.push(line.model.clone()),
            }
        }
    }
    if out.pieces > 0.0 && problems_known {
        out.problems_found = Some(problems_sum);
    }
    out
}

/// What the stored calls, the stored batch rows and the finder's stored pieces of the run in
/// `dir` cost in all. Every stored call counts, a reply later set aside included: the money was
/// paid either way. A spend limit on a resume counts this whole figure up front
/// ([`crate::cost_cap::RunControls::stored_spend_usd`]).
pub(crate) fn stored_spend(dir: &Path) -> StoredSpend {
    let mut out = StoredSpend::default();
    for file in call_files(dir) {
        for entry in file.entries.values() {
            match entry_paid(entry) {
                Ok(c) => out.usd += c,
                Err(model) => out.unpriced.push(model),
            }
        }
    }
    // The fetched rows of the batches the run submitted live under `batches/`, not `calls/`. A
    // stage's checkpoint replays them onto the meter as resumed usage, so the stored figure has to
    // hold them too, or the limit would take off more than it ever added.
    for paid in stored_batch_payments(dir) {
        match paid_usd(&paid) {
            Some(c) => out.usd += c,
            None => out.unpriced.push(paid.model.clone()),
        }
    }
    let finder = stored_finder(dir);
    out.usd += finder.pieces_usd + finder.markers_usd + finder.joints_usd;
    out.unpriced.extend(finder.unpriced.iter().cloned());
    out.finder = finder;
    out.not_kept_usd =
        crate::cost_checkpoint::RunSpend::of(dir).map_or(0.0, |spent| (spent - out.usd).max(0.0));
    out
}

/// What a resume is expected to cost, and what it will do.
#[derive(Debug, Clone, Serialize)]
pub struct ResumeEstimate {
    /// Parts that will run again, in plain words.
    pub remaining: Vec<String>,
    /// Model calls that are stored and good, and will not be sent again. The agent finder's
    /// pieces are not calls of this kind: they are counted in `finder_pieces_stored`.
    pub calls_stored: usize,
    /// Model calls that failed or were set aside, and will be sent again.
    pub calls_to_send_again: usize,
    /// Whether the run's finder is the agent finder (its pieces are then shown on a line of their
    /// own).
    pub agent_finder: bool,
    /// The agent finder's finished pieces its checkpoint holds: paid for, and not run again. A
    /// finished half of a piece cut in two counts as half a piece.
    pub finder_pieces_stored: f64,
    /// The agent finder's pieces still to run: the pieces its pre-flight plan counted less the
    /// stored ones. `None` when the run kept no plan to count them from.
    pub finder_pieces_to_run: Option<f64>,
    /// The estimate in US dollars of the work that remains. When `not_priced` is not empty this
    /// leaves that work out, and is the least the resume should cost.
    pub usd: f64,
    /// Work that remains and that nothing prices (the run recorded no pre-flight figure for it
    /// and stored no call to average from), in plain words. Empty when `usd` covers all of it.
    pub not_priced: Vec<String>,
    /// What the stored calls cost when they were made, in US dollars, the finder's stored pieces
    /// included.
    pub stored_usd: f64,
    /// What the run paid for calls whose replies were not kept, in US dollars. A spend limit counts
    /// it beside `stored_usd`.
    pub not_kept_usd: f64,
    /// Why part of what was already spent could not be priced (`stored_usd` leaves it out);
    /// `None` when everything stored was priced. A resume under a spend limit is refused then.
    pub stored_unpriced: Option<String>,
    /// How the figure was reached, in one sentence.
    pub basis: String,
    /// Work that remains and that no figure prices, named apart from `not_priced` because nothing
    /// before the run can count its calls (an agent finder run's rule fit judge and duplicate
    /// check, which depend on the findings). The figure is still the whole of what can be priced,
    /// and the text names these under it.
    pub not_in_figure: Vec<String>,
    /// The spend limit the resume runs under, when it has one ([`Self::under_limit`]). With part
    /// of the estimate not known, the text then says the limit is what holds the spend.
    pub spend_limit_usd: Option<f64>,
}

/// What the pre-flight of a resume says under a spend limit when nothing prices the work that
/// remains (the product owner's ruling on #576). The run-time guard stops the run at the limit.
pub const NOT_KNOWN_UNDER_LIMIT: &str =
    "Estimate not known. The run stops if it reaches your spend limit.";

/// The same, when part of the work is priced and part is not.
pub const PART_NOT_KNOWN_UNDER_LIMIT: &str =
    "Part of the estimate is not known. The run stops if it reaches your spend limit.";

impl ResumeEstimate {
    /// How sure the figure is (#1124): known when nothing is left unpriced, at least when part is
    /// priced and part is not, not known when nothing left is priced. The resume plan prints this
    /// rule and the saved listing sends it, so both read it from here and not from their own copy.
    #[must_use]
    pub fn kind(&self) -> EstimateKind {
        if self.not_priced.is_empty() {
            EstimateKind::Known
        } else if self.usd < NOTHING_USD {
            EstimateKind::NotKnown
        } else {
            EstimateKind::AtLeast
        }
    }

    /// This estimate for a resume that runs under `limit` (the limit the run-time spend guard
    /// holds it to).
    #[must_use]
    pub fn under_limit(mut self, limit: Option<f64>) -> Self {
        self.spend_limit_usd = limit;
        self
    }

    /// The text the CLI prints and the cockpit shows before a resume.
    pub fn render(&self) -> String {
        let mut out = String::from("Resume: what remains\n");
        if self.remaining.is_empty() {
            out.push_str("  nothing; every part is done\n");
        }
        for part in &self.remaining {
            out.push_str(&format!("  - {part}\n"));
        }
        out.push_str(&format!(
            "  {} model call(s) stored and not sent again; {} to send again\n",
            self.calls_stored, self.calls_to_send_again
        ));
        if self.agent_finder {
            let to_run = match self.finder_pieces_to_run {
                Some(n) => format!("{} to run", pieces_text(n)),
                None => "the number still to run is not known (the run kept no plan of its \
                         pieces)"
                    .to_string(),
            };
            out.push_str(&format!(
                "  finder: {} piece(s) stored and not run again; {to_run}\n",
                pieces_text(self.finder_pieces_stored)
            ));
        }
        let figure = match self.kind() {
            // An estimate, and no upper bound: the work can cost more. Nothing left is no estimate.
            EstimateKind::Known if self.usd < NOTHING_USD => format!("$0.00 ({})", self.basis),
            EstimateKind::Known => format!("about ${:.2} ({})", self.usd, self.basis),
            EstimateKind::NotKnown => format!(
                "not known ({}; not priced: {})",
                self.basis,
                self.not_priced.join("; ")
            ),
            EstimateKind::AtLeast => format!(
                "at least ${:.2} ({}; not priced: {})",
                self.usd,
                self.basis,
                self.not_priced.join("; ")
            ),
        };
        out.push_str(&format!(
            "  estimated cost of the remaining work: {figure}\n"
        ));
        if !self.not_in_figure.is_empty() {
            out.push_str(&format!(
                "  not in this figure: {}\n",
                join_and(&self.not_in_figure)
            ));
        }
        if self.spend_limit_usd.is_some() && !self.not_priced.is_empty() {
            let sentence = if self.usd < NOTHING_USD {
                NOT_KNOWN_UNDER_LIMIT
            } else {
                PART_NOT_KNOWN_UNDER_LIMIT
            };
            out.push_str(&format!("  {sentence}\n"));
        }
        let short = self
            .stored_unpriced
            .as_ref()
            .map(|why| format!(", leaving out what {why}"))
            .unwrap_or_default();
        let counts = if self.not_kept_usd < NOTHING_USD {
            "a spend limit counts it".to_string()
        } else {
            format!(
                "up to ${:.2} more went to calls that failed or whose replies were not kept; a \
                 spend limit counts both",
                self.not_kept_usd
            )
        };
        out.push_str(&format!(
            "  the stored calls cost ${:.2} when they were made{short}; {counts}\n",
            self.stored_usd
        ));
        out
    }
}

/// A part in plain words: its repo and its kind.
fn part_label(p: &PartRecord) -> String {
    if p.repo.is_empty() {
        p.kind.label().to_string()
    } else {
        format!("{}: {}", p.repo, p.kind.label())
    }
}

/// Whether every part of `kind` for `repo` in the plan is done. A call whose repo the prompt did
/// not name is matched against the parts of that kind in any repo.
fn part_finished(record: &RunRecord, kind: PartKind, repo: &str) -> bool {
    let mut parts = record
        .plan
        .iter()
        .filter(|p| p.kind == kind && (repo.is_empty() || p.repo.is_empty() || p.repo == repo))
        .peekable();
    parts.peek().is_some() && parts.all(|p| p.status == PartStatus::Done)
}

/// A problem count with its noun: "1 problem found", "9 problems found".
fn problems_found_text(found: usize) -> String {
    if found == 1 {
        "1 problem found".to_string()
    } else {
        format!("{found} problems found")
    }
}

/// How the basis words the scaling of the later stages, with whole problem counts: the real
/// count and the projection separately while the finder is open, or the real count alone once it
/// has finished.
fn scaling_basis(
    assumed: usize,
    found: usize,
    pieces_done: f64,
    pieces_planned: f64,
    finder_finished: bool,
) -> String {
    let done = pieces_text(pieces_done);
    let planned = pieces_text(pieces_planned);
    if found == 0 && !finder_finished {
        return format!(
            "0 problems found in {done} of {planned} pieces so far, so the pre-flight assumption \
             of {assumed} stands"
        );
    }
    let found_text = problems_found_text(found);
    if pieces_done <= 0.0 {
        return format!("{found_text}, against {assumed} assumed");
    }
    if !finder_finished {
        // Rounded up so the whole number stated never falls below the projection used.
        let expected = (found as f64 * pieces_planned / pieces_done).ceil() as u64;
        return format!(
            "{found_text} in {done} of {planned} pieces, about {expected} expected, against \
             {assumed} assumed"
        );
    }
    format!("{found_text} in {done} of {planned} pieces, against {assumed} assumed")
}

/// What a resume of `record` would cost, from the stored files of `dir`.
pub(crate) fn estimate_remaining(dir: &Path, record: &RunRecord) -> ResumeEstimate {
    estimate_remaining_with_finder_pieces(dir, record).0
}

/// [`estimate_remaining`] beside the agent finder's pieces still to run at the cost of the
/// stored ones, in US dollars (`None` when the run is not an agent finder run or kept no plan).
/// The batch gate counts this part of the estimate for an agent finder resume (#926): the
/// stages after the finder are held by their own stage checks, and a later stage's pre-flight
/// figure must not refuse the finder's batches.
fn estimate_remaining_with_finder_pieces(
    dir: &Path,
    record: &RunRecord,
) -> (ResumeEstimate, Option<f64>) {
    let mut stored = 0usize;
    let mut again = 0usize;
    let mut stored_calls_usd = 0.0f64;
    // The stored calls whose cost is known: the average is taken over these only. A reply that
    // cannot be priced is not counted as $0 in it, which would pull the figure below what the
    // priced replies cost (the stored figure names it, and a limit refuses it).
    let mut priced_calls = 0usize;
    // The (kind, repo) of every call owed again: its part's work is priced by those calls.
    let mut owed: Vec<(PartKind, String)> = Vec::new();
    // What the stored calls of each (kind, repo) cost: a stage the pre-flight priced as a whole
    // has that much of its figure paid already.
    let mut paid_by_part: Vec<(PartKind, String, f64)> = Vec::new();
    // What each report-wide check has paid, the calls it owes again and whether a later stage
    // has sent a call (so the check's own pass is over).
    let mut paid_by_check: Vec<(ReportCheck, f64)> = Vec::new();
    let mut owed_by_check: Vec<ReportCheck> = Vec::new();
    let mut finder_called = false;
    let mut group_review_called = false;
    for file in call_files(dir) {
        finder_called |= file.kind == PartKind::Scan;
        group_review_called |=
            file.kind == PartKind::GroupReview || file.check == Some(ReportCheck::DuplicateCheck);
        for entry in file.entries.values() {
            let replays = entry_replays(&file, entry);
            if replays {
                stored += 1;
                if let Ok(paid) = entry_paid(entry) {
                    stored_calls_usd += paid;
                    priced_calls += 1;
                    paid_by_part.push((file.kind, file.repo.clone(), paid));
                    paid_by_check.extend(file.check.map(|check| (check, paid)));
                }
            }
            // A rule fit judge reply is kept for the items it answered, and says so when it left
            // others open: those are asked about again, in a call of their own.
            let left_some_open = file.check == Some(ReportCheck::RuleFit) && entry.reason.is_some();
            if (!replays || left_some_open) && !part_finished(record, file.kind, &file.repo) {
                // A call that came back unusable or failed is owed again only while its part
                // is open. A finished part read its item on a later try (under another
                // request): the entry is a superseded first try and owes nothing.
                again += 1;
                owed.push((file.kind, file.repo.clone()));
                owed_by_check.extend(file.check);
            }
        }
    }
    let spend = stored_spend(dir);
    let finder = &spend.finder;
    let plan = crate::cost_checkpoint::CheckpointPlan::preflight_of(dir);
    let agent_finder = record.models.finder.trim() == "agent";

    // The model work that is not done: a part that failed is as much left to do as one that
    // never started. An agent finder run calls no model for calibration, the rule alternatives
    // or the finding detail (the finder rates its findings, reads its conventions from its own
    // answers and writes each finding whole), so those parts cost it nothing.
    let model_work = |kind: PartKind| {
        kind.is_model_work()
            && !(agent_finder
                && matches!(
                    kind,
                    PartKind::Calibration | PartKind::Alternatives | PartKind::Detail
                ))
    };
    let open: Vec<_> = record
        .plan
        .iter()
        .filter(|p| model_work(p.kind) && p.status != PartStatus::Done)
        .collect();
    // The agent finder's pre-flight priced the stages after the finder, part by part (#891). A
    // plan kept before it did has none: those parts are then not priced.
    let later: Vec<crate::cost_checkpoint::LaterStageFigure> = plan
        .as_ref()
        .filter(|_| agent_finder)
        .map(|p| p.later_stages.clone())
        .unwrap_or_default();
    // The report-wide checks (the rule fit judge, the duplicate check and the clone judge) are no
    // part of the run plan. The first two are owed while the finder or the group review is open,
    // and scale with the problems found like the later stages; the clone judge runs before the
    // finder, so it is owed only while no finder piece is stored. Each is owed less what its
    // stored calls paid, and not at all once a later stage has sent a call.
    let report_checks: Vec<crate::cost_checkpoint::ReportCheckFigure> = plan
        .as_ref()
        .filter(|_| agent_finder)
        .map(|p| p.report_checks.clone())
        .unwrap_or_default();
    let later_of = |kind: PartKind, repo: &str| {
        later
            .iter()
            .find(|f| f.kind == kind && (f.repo.is_empty() || repo.is_empty() || f.repo == repo))
    };
    let scan_open = open.iter().any(|p| p.kind == PartKind::Scan);
    let finder_pieces_to_run = if !agent_finder {
        None
    } else if !scan_open {
        Some(0.0)
    } else {
        plan.as_ref()
            .map(|p| (p.pieces as f64 - finder.pieces).max(0.0))
    };
    // The stages after the finder scale by the problems the finder found against the problems
    // the pre-flight assumed, through the same function the live cost checkpoint uses. A stored
    // piece that recorded no count leaves the pre-flight figure unscaled, never free.
    let assumed_problems = plan
        .as_ref()
        .filter(|_| agent_finder)
        .and_then(|p| p.assumed_problems);
    let planned_pieces = plan.as_ref().map_or(0.0, |p| p.pieces as f64);
    let pieces_done = finder.pieces;
    // The finder is finished only when its Scan part is done as well as its stored pieces
    // reaching the plan: stored pieces at or above the plan while the Scan part is still open do
    // not mean the finder has finished.
    let finder_finished = !scan_open && planned_pieces > 0.0 && pieces_done >= planned_pieces;
    let finder_found_no_problems = finder_finished && finder.problems_found == Some(0);
    let later_scale = |full: f64| {
        crate::cost_checkpoint::scaled_later_stages_usd(
            full,
            assumed_problems,
            finder.problems_found,
            pieces_done,
            planned_pieces,
            finder_finished,
        )
    };

    let estimate = |usd: f64, not_priced: Vec<String>, basis: String| ResumeEstimate {
        remaining: record
            .remaining_parts()
            .iter()
            .map(|p| {
                let status = match p.status {
                    PartStatus::Failed => "failed",
                    PartStatus::Running => "was running",
                    _ => "not started",
                };
                format!("{} ({status})", part_label(p))
            })
            .collect(),
        calls_stored: stored,
        calls_to_send_again: again,
        agent_finder,
        finder_pieces_stored: finder.pieces,
        finder_pieces_to_run,
        usd,
        not_priced,
        stored_usd: spend.usd,
        not_kept_usd: spend.not_kept_usd,
        stored_unpriced: spend.unpriced_sentence(),
        basis,
        not_in_figure: if agent_finder && scan_open && report_checks.is_empty() {
            vec![
                "the rule fit judge and the duplicate check (their calls are known only once the \
                 finder has named its findings)"
                    .to_string(),
            ]
        } else {
            Vec::new()
        },
        spend_limit_usd: None,
    };

    if open.is_empty() && again == 0 {
        return (
            estimate(
                0.0,
                Vec::new(),
                "no work that calls a model remains".to_string(),
            ),
            None,
        );
    }
    let average = (priced_calls > 0).then(|| stored_calls_usd / priced_calls as f64);
    let again_usd = again as f64 * average.unwrap_or(0.0);
    // A call owed again in a part the pre-flight priced whole is in that part's figure.
    // A rule fit or duplicate check call owed again is in that check's figure when the plan
    // carries one and the check still has a figure left to count.
    let checks_open = open
        .iter()
        .any(|p| matches!(p.kind, PartKind::Scan | PartKind::GroupReview));
    // What is left of a report-wide check: `None` when it owes nothing by the plan,
    // `Some(None)` when its model has no list price.
    let check_left = |figure: &ReportCheckFigure| -> Option<Option<f64>> {
        let before_finder = figure.check == ReportCheck::CloneJudge;
        // While the finder is open, the later checks have new findings to read.
        let over = match figure.check {
            ReportCheck::CloneJudge => finder_called,
            ReportCheck::RuleFit => group_review_called && !scan_open,
            ReportCheck::DuplicateCheck => false,
        };
        let pending = if before_finder {
            scan_open && finder.pieces <= 0.0
        } else {
            checks_open && !finder_found_no_problems
        };
        if over || !pending {
            return None;
        }
        let paid: f64 = paid_by_check
            .iter()
            .filter(|(check, _)| *check == figure.check)
            .map(|(_, usd)| usd)
            .sum();
        let Some(full) = figure.usd else {
            return Some(None);
        };
        let full = if before_finder {
            full
        } else {
            later_scale(full)
        };
        // A figure under a cent counts while nothing is paid. Once something is, less than a
        // cent over it is nothing left.
        let left = full - paid;
        (left > 0.0 && (paid <= 0.0 || left >= NOTHING_USD)).then_some(Some(left))
    };
    let again_in_checks = owed_by_check
        .iter()
        .filter(|check| {
            report_checks
                .iter()
                .any(|f| f.check == **check && check_left(f).is_none())
        })
        .count();
    let again_outside_plan = owed
        .iter()
        .filter(|(kind, repo)| {
            (*kind != PartKind::Other || report_checks.is_empty())
                && later_of(*kind, repo).is_none()
        })
        .count()
        + again_in_checks;

    // The run's own pre-flight estimate, less everything already spent. The engine finder's
    // covers the whole run. The agent finder's is priced part by part below instead, from its plan:
    // the finder's pieces still to run and the later stages still open (#891).
    if let Some(full) = record.estimate_usd.filter(|_| !agent_finder) {
        let left = full - spend.usd;
        if left >= NOTHING_USD {
            return (
                estimate(
                    left.max(again_usd),
                    Vec::new(),
                    format!(
                        "projected at API prices from the run's own pre-flight estimate of \
                         ${full:.2}, {}; {} stage(s) had not finished",
                        if spend.usd < NOTHING_USD && spend.unpriced.is_empty() {
                            "nothing of it spent yet".to_string()
                        } else {
                            format!("less the ${:.2} already spent", spend.usd)
                        },
                        open.len()
                    ),
                ),
                None,
            );
        }
    }

    // Priced part by part: the calls to send again at the stored average, the finder's pieces at
    // the cost of one piece, and what neither prices named.
    let mut usd = 0.0f64;
    let mut basis: Vec<String> = Vec::new();
    let mut not_priced: Vec<String> = Vec::new();
    if again_outside_plan > 0 {
        match average {
            Some(average) => {
                usd += again_outside_plan as f64 * average;
                basis.push(format!(
                    "{again_outside_plan} call(s) at the ${average:.4} average of the stored ones"
                ));
            }
            None => not_priced.push(format!(
                "{again_outside_plan} call(s) to send again (no stored call has a known cost to \
                 price them from)"
            )),
        }
    }
    // The stages after the agent finder, each at its pre-flight figure less what its stored
    // calls already cost (#891). A part whose stored calls cost its scaled figure or more is
    // named as not priced: it is still open, so what is left cannot be estimated, not nothing.
    // Once the finder has finished with no problem, a later stage with no stored calls is not
    // needed at all and shows no dollar figure.
    let mut later_usd = 0.0f64;
    let mut later_priced: Vec<String> = Vec::new();
    for p in open.iter().filter(|p| p.kind != PartKind::Scan) {
        let Some(figure) = later_of(p.kind, &p.repo) else {
            continue;
        };
        match figure.usd {
            Some(full) => {
                let full = later_scale(full);
                let paid: f64 = paid_by_part
                    .iter()
                    .filter(|(kind, repo, _)| {
                        *kind == p.kind && (repo.is_empty() || p.repo.is_empty() || *repo == p.repo)
                    })
                    .map(|(_, _, usd)| usd)
                    .sum();
                let left = full - paid;
                if left < NOTHING_USD {
                    if paid <= 0.0 && finder_found_no_problems {
                        not_priced.push(format!(
                            "{} (not needed: the finder found no problems)",
                            part_label(p)
                        ));
                    } else if paid > 0.0 {
                        // The part is open, so work is left, but its stored calls already cost
                        // the scaled figure or more: what is left cannot be estimated. Never
                        // priced at $0.00.
                        not_priced.push(format!(
                            "{} (it has already cost more than the scaled figure, so what is left \
                             cannot be estimated)",
                            part_label(p)
                        ));
                    } else {
                        // The scaled figure itself is below a cent with nothing paid: still not
                        // free while the part may run.
                        not_priced.push(format!(
                            "{} (the scaled figure leaves less than a cent, so what is left cannot \
                             be estimated)",
                            part_label(p)
                        ));
                    }
                } else {
                    later_usd += left;
                    later_priced.push(part_label(p));
                }
            }
            None => not_priced.push(format!(
                "{} (its model {} has no list price)",
                part_label(p),
                figure.model
            )),
        }
    }
    for figure in &report_checks {
        match check_left(figure) {
            Some(Some(left)) => {
                later_usd += left;
                later_priced.push(figure.check.label().to_string());
            }
            Some(None) => not_priced.push(format!(
                "{} (its model {} has no list price)",
                figure.check.label(),
                figure.model
            )),
            _ => {}
        }
    }
    if !later_priced.is_empty() {
        usd += later_usd;
        let scaled = match (assumed_problems, finder.problems_found) {
            (Some(assumed), Some(found)) if assumed > 0 => format!(
                ", {}",
                scaling_basis(assumed, found, pieces_done, planned_pieces, finder_finished)
            ),
            _ => String::new(),
        };
        basis.push(format!(
            "{} at ${later_usd:.2}, projected at API prices by the pre-flight{scaled}",
            join_and(&later_priced)
        ));
    }
    let mut finder_priced = false;
    let mut finder_pieces_usd: Option<f64> = None;
    if agent_finder && scan_open {
        let per_piece = if finder.pieces > 0.0 {
            Some((finder.pieces_usd / finder.pieces, "of the stored ones"))
        } else {
            plan.as_ref()
                .map(|p| (p.per_piece_usd, "projected at API prices by the pre-flight"))
        };
        match (finder_pieces_to_run, per_piece) {
            (Some(pieces), Some((each, whence))) => {
                let joints = plan.as_ref().map_or(0.0, |p| p.joints_usd);
                let pieces_usd = pieces * each;
                finder_pieces_usd = Some(pieces_usd);
                usd += pieces_usd + joints;
                basis.push(format!(
                    "{} finder piece(s) at ${each:.4} each, {whence}, and the joints call(s) at \
                     ${joints:.2}",
                    pieces_text(pieces)
                ));
                finder_priced = true;
            }
            _ => not_priced.push(
                "the finder's pieces still to run (the run kept no plan of its pieces)".to_string(),
            ),
        }
    }
    if agent_finder && !scan_open {
        finder_pieces_usd = Some(0.0);
    }
    // A part with no call owed again (it never started, or it failed before it stored one) has
    // nothing to average; only a pre-flight figure prices it, and none is left.
    let priced_by_calls = |p: &PartRecord| {
        average.is_some()
            && owed
                .iter()
                .any(|(kind, repo)| *kind == p.kind && (repo.is_empty() || *repo == p.repo))
    };
    let unpriced_parts: Vec<String> = open
        .iter()
        .filter(|p| {
            !(priced_by_calls(p)
                || p.kind == PartKind::Scan && finder_priced
                || p.kind != PartKind::Scan && later_of(p.kind, &p.repo).is_some())
        })
        .map(|p| part_label(p))
        .collect();
    if !unpriced_parts.is_empty() {
        not_priced.push(format!(
            "{} (this run recorded no pre-flight figure left for {})",
            join_and(&unpriced_parts),
            if unpriced_parts.len() == 1 {
                "it"
            } else {
                "them"
            }
        ));
    }
    if let Some(full) = record.estimate_usd.filter(|_| !agent_finder) {
        basis.insert(
            0,
            format!(
                "the run's pre-flight estimate of ${full:.2} is used up by the ${:.2} already \
                 spent",
                spend.usd
            ),
        );
    }
    if basis.is_empty() {
        basis.push("nothing the run stored or recorded prices it".to_string());
    }
    (
        estimate(usd, not_priced, basis.join("; ")),
        finder_pieces_usd,
    )
}

/// The estimate a resume hands the batch gate (#926): what the run already spent (the stored
/// replies, as the spend limit counts them) plus the resume's estimate of the work that remains
/// ([`ResumeEstimate::usd`]). The gate subtracts everything spent
/// ([`crate::ai_audit::UsageMeter::batch_refusal_reason`]), so at the start of the resume it
/// counts exactly that remaining estimate, and less as the resume spends. The remaining estimate
/// comes from the run's saved pre-flight estimate ([`super::RunRecord::estimate_usd`], #852):
/// for the engine finder that figure less everything spent. For the agent finder,
/// [`super::RunStore::resume_batch_hint`] passes the finder's pieces still to run at the cost of
/// the stored ones, so the later stages' pre-flight figures do not refuse the finder's batches;
/// those stages have their own stage checks. A new run hands the gate its own pre-flight figure,
/// on the command line and in the app.
///
/// `batch` says the resume will submit Message Batches (its scan mode is Batch and it calls a
/// model). Under a spend limit such a resume FAILS CLOSED when the saved estimate is missing (a run
/// saved before #852, or one whose pre-flight could not price it) or cannot be read (not a finite
/// figure of zero or more): the work that remains could not be counted against the limit, and a
/// submitted batch cannot be taken back, so the resume is refused before any model call with the
/// sentence this returns. With no limit, or no batch, there is nothing to hold.
pub fn batch_hint(
    saved: Option<f64>,
    remaining: &ResumeEstimate,
    max_cost_usd: Option<f64>,
    batch: bool,
) -> Result<Option<f64>, String> {
    let readable = saved.filter(|usd| usd.is_finite() && *usd >= 0.0);
    if let (Some(cap), true, None) = (max_cost_usd, batch, readable) {
        let what = match saved {
            None => "is missing".to_string(),
            Some(usd) => format!("cannot be read (it holds {usd})"),
        };
        return Err(format!(
            "This inspection was not resumed: it sends its model calls as Message Batches \
             under a ${cap:.2} spend limit, and the estimate saved with it {what}, so the \
             limit could not be checked against the work that remains before a batch is \
             submitted. A submitted batch cannot be cancelled cheaply. Nothing was sent to a \
             model. Start it again as a new inspection, which saves an estimate of its own."
        ));
    }
    Ok(readable.map(|_| remaining.stored_usd + remaining.not_kept_usd + remaining.usd))
}

impl super::RunStore {
    /// [`batch_hint`] for this run: the estimate its resume hands the batch gate, or the refusal.
    /// The one function the command line's `--resume` and the app's **Run what remains** call.
    /// For the agent finder it counts the finder's pieces still to run at the cost of the stored
    /// ones (#926), not the later stages' pre-flight figures.
    pub fn resume_batch_hint(
        &self,
        max_cost_usd: Option<f64>,
        batch: bool,
    ) -> Result<Option<f64>, String> {
        let record = self.record();
        let (mut remaining, finder_pieces_usd) =
            estimate_remaining_with_finder_pieces(self.dir(), &record);
        // For the agent finder the gate counts the finder's pieces still to run at the cost of
        // the stored ones, not the later stages' pre-flight figures (#926). The stages after the
        // finder have their own stage checks.
        if let Some(usd) = finder_pieces_usd {
            remaining.usd = usd;
        }
        batch_hint(record.estimate_usd, &remaining, max_cost_usd, batch)
    }
}

#[cfg(test)]
mod batch_hint_tests {
    use super::*;

    /// A resume estimate of `usd` for the work that remains, after `stored_usd` already spent.
    fn remaining(stored_usd: f64, usd: f64) -> ResumeEstimate {
        ResumeEstimate {
            remaining: vec!["acme/one (not started)".to_string()],
            calls_stored: 3,
            calls_to_send_again: 0,
            agent_finder: true,
            finder_pieces_stored: 2.0,
            finder_pieces_to_run: Some(1.0),
            usd,
            not_priced: Vec::new(),
            stored_usd,
            not_kept_usd: 0.0,
            stored_unpriced: None,
            basis: String::new(),
            spend_limit_usd: None,
            not_in_figure: Vec::new(),
        }
    }

    /// The gate counts the resume's estimate of the work that remains, not the saved figure less
    /// the spend: an agent finder run's saved figure covers its finder stage only, priced at API
    /// prices, so $203 saved with $3.30 spent leaves the $0.50 the resume estimate says remains,
    /// not $199.70 (the full size rehearsal's case).
    #[test]
    fn the_gate_counts_the_estimate_of_what_remains() {
        let hint = batch_hint(Some(203.44), &remaining(3.30, 0.50), Some(5.25), true).unwrap();
        let hint = hint.expect("a saved estimate gives a hint");
        assert!((hint - 3.80).abs() < 1e-9, "{hint}");
    }

    /// Under a limit, a batch resume with no readable saved estimate is refused; without a limit
    /// or without batches nothing is refused.
    #[test]
    fn a_batch_resume_under_a_limit_fails_closed_without_a_readable_saved_estimate() {
        let left = remaining(0.0, 0.0);
        for (saved, says) in [
            (None, "is missing"),
            (Some(-3.0), "cannot be read (it holds -3)"),
            (Some(f64::NAN), "cannot be read (it holds NaN)"),
        ] {
            let why = batch_hint(saved, &left, Some(1.0), true).unwrap_err();
            assert!(why.contains(says), "{why}");
            assert!(why.contains("$1.00 spend limit"), "{why}");
            assert!(why.contains("Nothing was sent to a model"), "{why}");
            assert_eq!(batch_hint(saved, &left, None, true), Ok(None));
            assert_eq!(batch_hint(saved, &left, Some(1.0), false), Ok(None));
        }
    }
}
