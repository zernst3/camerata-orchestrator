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
//!   Calls to send again are priced at the average of the stored ones. Work nothing prices is
//!   named in [`ResumeEstimate::not_priced`] and the figure says it leaves it out: a stage that
//!   has not run is never shown as costing $0.00.

use std::path::Path;

use serde::Serialize;

use super::journal::{entry_replays, stored_batch_payments, CallEntry, CallFile, StoredResponse};
use super::{read_json, PartKind, PartRecord, PartStatus, RunRecord};

/// A figure below this is nothing (half a cent: the figures are shown to the cent).
const NOTHING_USD: f64 = 0.005;

/// What the stored replies of a run cost.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct StoredSpend {
    /// Everything that could be priced, in US dollars.
    pub usd: f64,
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
    /// Finished pieces (and halves of a piece cut in two), each paid for once.
    pub pieces: usize,
    /// What the pieces cost.
    pub pieces_usd: f64,
    /// What the joints calls cost (one per repository whose pieces all finished).
    pub joints_usd: f64,
    /// The model of each line that cannot be priced.
    pub unpriced: Vec<String>,
}

/// The key the finder stores its joints call under (one per repository).
const JOINTS_KEY: &str = "joints";

/// What the agent finder's stored pieces in `dir` cost: the finder keeps each finished piece (and
/// its joints call) in its stage checkpoint (`checkpoints/finder_<repo>.jsonl`), never under
/// `calls/`, and a resume replays every one of them onto the meter as resumed usage. So the
/// stored figure holds them too, the last line of each key as the replay reads it, priced from
/// its tokens when no cost was recorded, as the replay prices it. Other stages' checkpoint lines
/// are not added: their replies are already under `calls/` or `batches/`.
pub(crate) fn stored_finder(dir: &Path) -> StoredFinder {
    let mut out = StoredFinder::default();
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
            let joints = line.key == JOINTS_KEY;
            if !joints {
                out.pieces += 1;
            }
            match cost {
                Some(c) if joints => out.joints_usd += c,
                Some(c) => out.pieces_usd += c,
                None => out.unpriced.push(line.model.clone()),
            }
        }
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
    out.usd += finder.pieces_usd + finder.joints_usd;
    out.unpriced.extend(finder.unpriced.iter().cloned());
    out.finder = finder;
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
    /// The agent finder's pieces its checkpoint holds: paid for, and not run again.
    pub finder_pieces_stored: usize,
    /// The agent finder's pieces still to run: the pieces its pre-flight plan counted less the
    /// stored ones. `None` when the run kept no plan to count them from.
    pub finder_pieces_to_run: Option<usize>,
    /// The estimate in US dollars of the work that remains. When `not_priced` is not empty this
    /// leaves that work out, and is the least the resume should cost.
    pub usd: f64,
    /// Work that remains and that nothing prices (the run recorded no pre-flight figure for it
    /// and stored no call to average from), in plain words. Empty when `usd` covers all of it.
    pub not_priced: Vec<String>,
    /// What the stored calls cost when they were made, in US dollars, the finder's stored pieces
    /// included.
    pub stored_usd: f64,
    /// Why part of what was already spent could not be priced (`stored_usd` leaves it out);
    /// `None` when everything stored was priced. A resume under a spend limit is refused then.
    pub stored_unpriced: Option<String>,
    /// How the figure was reached, in one sentence.
    pub basis: String,
}

impl ResumeEstimate {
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
                Some(n) => format!("{n} to run"),
                None => "the number still to run is not known (the run kept no plan of its \
                         pieces)"
                    .to_string(),
            };
            out.push_str(&format!(
                "  finder: {} piece(s) stored and not run again; {to_run}\n",
                self.finder_pieces_stored
            ));
        }
        let figure = if self.not_priced.is_empty() {
            format!("up to ${:.2} ({})", self.usd, self.basis)
        } else if self.usd < NOTHING_USD {
            format!(
                "not known ({}; not priced: {})",
                self.basis,
                self.not_priced.join("; ")
            )
        } else {
            format!(
                "at least ${:.2} ({}; not priced: {})",
                self.usd,
                self.basis,
                self.not_priced.join("; ")
            )
        };
        out.push_str(&format!(
            "  estimated cost of the remaining work: {figure}\n"
        ));
        let short = self
            .stored_unpriced
            .as_ref()
            .map(|why| format!(", leaving out what {why}"))
            .unwrap_or_default();
        out.push_str(&format!(
            "  the stored calls cost ${:.2} when they were made{short}; a spend limit counts it\n",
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

/// What a resume of `record` would cost, from the stored files of `dir`.
pub(crate) fn estimate_remaining(dir: &Path, record: &RunRecord) -> ResumeEstimate {
    let mut stored = 0usize;
    let mut again = 0usize;
    let mut stored_calls_usd = 0.0f64;
    // The (kind, repo) of every call owed again: its part's work is priced by those calls.
    let mut owed: Vec<(PartKind, String)> = Vec::new();
    for file in call_files(dir) {
        for entry in file.entries.values() {
            if entry_replays(entry, file.kind) {
                stored += 1;
                stored_calls_usd += entry_paid(entry).unwrap_or(0.0);
            } else if !part_finished(record, file.kind, &file.repo) {
                // A call that came back unusable or failed is owed again only while its part
                // is open. A finished part read its item on a later try (under another
                // request): the entry is a superseded first try and owes nothing.
                again += 1;
                owed.push((file.kind, file.repo.clone()));
            }
        }
    }
    let spend = stored_spend(dir);
    let finder = &spend.finder;
    let plan = crate::cost_checkpoint::CheckpointPlan::preflight_of(dir);
    let agent_finder = record.models.finder.trim() == "agent";

    // The model work that is not done: a part that failed is as much left to do as one that
    // never started.
    let open: Vec<_> = record
        .plan
        .iter()
        .filter(|p| p.kind.is_model_work() && p.status != PartStatus::Done)
        .collect();
    let scan_open = open.iter().any(|p| p.kind == PartKind::Scan);
    let finder_pieces_to_run = if !agent_finder {
        None
    } else if !scan_open {
        Some(0)
    } else {
        plan.as_ref()
            .map(|p| p.pieces.saturating_sub(finder.pieces))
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
        stored_unpriced: spend.unpriced_sentence(),
        basis,
    };

    if open.is_empty() && again == 0 {
        return estimate(
            0.0,
            Vec::new(),
            "no work that calls a model remains".to_string(),
        );
    }
    let average = (stored > 0).then(|| stored_calls_usd / stored as f64);
    let again_usd = again as f64 * average.unwrap_or(0.0);

    // The run's own pre-flight estimate, less everything already spent. The engine finder's
    // covers the whole run; the agent finder's covers its finder stage only (the pre-flight says
    // so), so it prices the finder's pieces below instead.
    if let Some(full) = record.estimate_usd.filter(|_| !agent_finder) {
        let left = full - spend.usd;
        if left >= NOTHING_USD {
            return estimate(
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
            );
        }
    }

    // Priced part by part: the calls to send again at the stored average, the finder's pieces at
    // the cost of one piece, and what neither prices named.
    let mut usd = 0.0f64;
    let mut basis: Vec<String> = Vec::new();
    let mut not_priced: Vec<String> = Vec::new();
    if again > 0 {
        match average {
            Some(average) => {
                usd += again_usd;
                basis.push(format!(
                    "{again} call(s) at the ${average:.4} average of the stored ones"
                ));
            }
            None => not_priced.push(format!(
                "{again} call(s) to send again (no call is stored to price them from)"
            )),
        }
    }
    let mut finder_priced = false;
    if agent_finder && scan_open {
        let per_piece = if finder.pieces > 0 {
            Some((
                finder.pieces_usd / finder.pieces as f64,
                "of the stored ones",
            ))
        } else {
            plan.as_ref()
                .map(|p| (p.per_piece_usd, "projected at API prices by the pre-flight"))
        };
        match (finder_pieces_to_run, per_piece) {
            (Some(pieces), Some((each, whence))) => {
                let joints = plan.as_ref().map_or(0.0, |p| p.joints_usd);
                usd += pieces as f64 * each + joints;
                basis.push(format!(
                    "{pieces} finder piece(s) at ${each:.4} each, {whence}, and the joints \
                     call(s) at ${joints:.2}"
                ));
                finder_priced = true;
            }
            _ => not_priced.push(
                "the finder's pieces still to run (the run kept no plan of its pieces)".to_string(),
            ),
        }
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
        .filter(|p| !(priced_by_calls(p) || p.kind == PartKind::Scan && finder_priced))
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
    estimate(usd, not_priced, basis.join("; "))
}
