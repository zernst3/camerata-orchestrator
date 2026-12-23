//! The kept results: one line of JSON for each repetition in the operator's state folder, and what
//! they add up to. They hold costs, so they are never written into the repository.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;

use camerata_server::efficiency::EfficiencyConfig;
use serde::{Deserialize, Serialize};

use crate::arch_proof::DEFAULT_BAR;

use super::judge::{Judgement, Verdict};

/// One repetition as it is kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub at: String,
    pub rule: String,
    /// The hash of the rule as the library had it. Any change to the rule changes it.
    pub rule_hash: String,
    pub case_hash: String,
    /// A control run, whose rule text was replaced. It never counts for or against the proof.
    pub control: bool,
    /// The models that decide the result, one `stage: model` each.
    pub models: Vec<String>,
    /// `api` or `cli`.
    pub backend: String,
    /// The efficiency measures it ran with, which change what the model is asked. `None` for a
    /// result kept before they were recorded.
    #[serde(default)]
    pub efficiency: Option<EfficiencyConfig>,
    /// The Camerata build that made it.
    pub build: String,
    /// The inspections it is made of, each with its own tokens.
    pub sides: Vec<Side>,
    /// All of them together.
    pub usage: Usage,
    #[serde(flatten)]
    pub judgement: Judgement,
}

/// One inspection of a repetition: how the rule was read and what it used.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Side {
    /// `fault` or `right`.
    pub side: String,
    /// In how many parts the finder read each repository, by name.
    pub parts: BTreeMap<String, usize>,
    /// Whether it was the only rule given to the finder.
    pub only_rule: bool,
    pub usage: Usage,
}

impl Side {
    /// Whether the rule was read alone, with each repository in one part.
    pub fn alone_in_one_part(&self) -> bool {
        self.only_rule && !self.parts.is_empty() && self.parts.values().all(|n| *n == 1)
    }
}

/// Tokens and cost of the inspections of one repetition.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub inspections: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Tokens read from and written to the provider's prompt cache.
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub cost_usd: f64,
    /// False when a call reported no cost, so the sum is too low.
    pub cost_complete: bool,
}

impl Usage {
    /// Nothing spent yet.
    pub fn none() -> Self {
        Self {
            cost_complete: true,
            ..Self::default()
        }
    }

    pub fn add(&mut self, other: &Usage) {
        self.inspections += other.inspections;
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cache_read_tokens += other.cache_read_tokens;
        self.cache_write_tokens += other.cache_write_tokens;
        self.cost_usd += other.cost_usd;
        self.cost_complete &= other.cost_complete;
    }
}

/// The folder of the kept results.
pub fn folder() -> PathBuf {
    camerata_server::scan_cache::state_dir::dir().join("rule-proofs")
}

fn file_of(rule: &str) -> PathBuf {
    folder().join(format!("{rule}.jsonl"))
}

/// Read what is kept of `rule` and make sure that more can be kept: called before the first call is
/// paid, so a damaged file or a folder that cannot be written refuses the command.
pub fn ready(rule: &str) -> Result<Vec<Entry>, String> {
    let kept = read(rule)?;
    let file = file_of(rule);
    let fail = |e: std::io::Error| format!("{}: {e}", file.display());
    std::fs::create_dir_all(folder()).map_err(fail)?;
    let mut open = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)
        .map_err(fail)?;
    // A last line without its end would join with the next one.
    let text = std::fs::read(&file).map_err(fail)?;
    if text.last().is_some_and(|b| *b != b'\n') {
        open.write_all(b"\n").map_err(fail)?;
    }
    Ok(kept)
}

/// Keep one repetition.
pub fn append(entry: &Entry) -> Result<(), String> {
    let file = file_of(&entry.rule);
    let fail = |e: std::io::Error| format!("{}: {e}", file.display());
    std::fs::create_dir_all(folder()).map_err(fail)?;
    let mut line = serde_json::to_string(entry).map_err(|e| e.to_string())?;
    line.push('\n');
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)
        .and_then(|mut f| f.write_all(line.as_bytes()))
        .map_err(fail)
}

/// Every kept repetition of `rule`, oldest first. A line that does not read fails, naming it: a
/// result that is left out silently could turn a failure into a proof.
pub fn read(rule: &str) -> Result<Vec<Entry>, String> {
    let file = file_of(rule);
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", file.display())),
    };
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(n, l)| {
            serde_json::from_str(l)
                .map_err(|e| format!("{} line {} does not read: {e}", file.display(), n + 1))
        })
        .collect()
}

/// The rules with kept results, in name order.
pub fn rules() -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(folder())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".jsonl").map(str::to_string)
        })
        .collect();
    out.sort();
    out
}

/// What the kept results of a rule add up to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum Standing {
    /// No judged repetition.
    NoResult,
    /// The rule text or the case has changed since the last one.
    OutOfDate { changed: String },
    /// The last `passed` repetitions in a row passed, fewer than the proof needs.
    NotProven { passed: usize, needed: usize },
    /// The last three with the same rule text, case, models, backend and efficiency measures all
    /// passed.
    Proven,
}

/// What `entries` (oldest first) say about the rule as the library has it now (`rule_hash`) and
/// its case (`case_hash`). Control runs and repetitions that were not judged are left out. The
/// models, the backend and the efficiency measures are those of the newest one: another model
/// starts a new count.
pub fn standing(entries: &[Entry], rule_hash: &str, case_hash: &str) -> Standing {
    let judged: Vec<&Entry> = entries
        .iter()
        .filter(|e| !e.control && e.judgement.verdict != Verdict::NotJudged)
        .collect();
    let Some(newest) = judged.last() else {
        return Standing::NoResult;
    };
    let changed: Vec<&str> = [
        (newest.rule_hash != rule_hash).then_some("the rule text"),
        (newest.case_hash != case_hash).then_some("the case"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !changed.is_empty() {
        return Standing::OutOfDate {
            changed: changed.join(" and "),
        };
    }
    let passed = judged
        .iter()
        .rev()
        .filter(|e| {
            let like = |e: &Entry| {
                (
                    e.rule_hash.clone(),
                    e.case_hash.clone(),
                    e.models.clone(),
                    e.backend.clone(),
                    e.efficiency,
                )
            };
            like(e) == like(newest)
        })
        .take_while(|e| e.judgement.verdict == Verdict::Passed)
        .count();
    if passed >= DEFAULT_BAR {
        Standing::Proven
    } else {
        Standing::NotProven {
            passed,
            needed: DEFAULT_BAR,
        }
    }
}
