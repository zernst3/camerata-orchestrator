//! The kept results: one line of JSON for each repetition in the operator's state folder, and what
//! they add up to. They hold costs, so they are never written into the repository.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;

use camerata_server::efficiency::EfficiencyConfig;
use serde::{Deserialize, Serialize};

use crate::arch_proof::key::Accepted;
use crate::arch_proof::DEFAULT_BAR;

use super::judge::{Judgement, Rated, Verdict};

/// One repetition as it is kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub at: String,
    pub rule: String,
    /// The name of the case; empty when it is the rule's one case.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub case: String,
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

/// What a repetition was made with. Results made with something else are never added up: neither
/// the repetitions of a case nor the cases of a rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Settings {
    pub models: Vec<String>,
    pub backend: String,
    pub efficiency: Option<EfficiencyConfig>,
}

impl Entry {
    fn settings(&self) -> Settings {
        Settings {
            models: self.models.clone(),
            backend: self.backend.clone(),
            efficiency: self.efficiency,
        }
    }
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

/// What the kept results of a case, or of all cases of a rule, add up to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum Standing {
    /// No judged repetition.
    NoResult,
    /// The rule text or the case has changed since the last one.
    OutOfDate { changed: String },
    /// The newest repetitions of the cases of a rule were made with different models, backends or
    /// efficiency measures, so none of them passed every case.
    OtherSettings,
    /// The last `passed` repetitions in a row passed, fewer than the proof needs.
    NotProven { passed: usize, needed: usize },
    /// The last three with the same rule text, case, models, backend and efficiency measures all
    /// passed; for a rule, those of every case with the same ones.
    Proven,
}

/// Whether three repetitions in a row rated the fault rightly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SeverityProof {
    Proven,
    NotProven,
    /// No case can show it: for a case, its key accepts any severity; for a rule, no case names the
    /// lowest one, so nothing shows that a serious case is rated so.
    NoCase,
}

/// What the kept results say about one case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CaseResult {
    /// The case's name; empty when it is the rule's one case.
    pub case: String,
    /// The severities its key accepts.
    pub accepted: Accepted,
    pub standing: Standing,
    pub severity: SeverityProof,
    /// What the newest judged repetition was made with, and so every one that counts.
    pub settings: Option<Settings>,
}

/// The judged repetitions that no control run is, oldest first.
fn judged(entries: &[Entry]) -> Vec<&Entry> {
    entries
        .iter()
        .filter(|e| !e.control && e.judgement.verdict != Verdict::NotJudged)
        .collect()
}

/// How many of the newest repetitions in a row are `good`, among those with the rule text, case,
/// models, backend and efficiency measures of the newest one: another model starts a new count.
fn in_a_row(judged: &[&Entry], good: impl Fn(&Judgement) -> bool) -> usize {
    let like = |e: &Entry| (e.rule_hash.clone(), e.case_hash.clone(), e.settings());
    let Some(newest) = judged.last() else {
        return 0;
    };
    judged
        .iter()
        .rev()
        .filter(|e| like(e) == like(newest))
        .take_while(|e| good(&e.judgement))
        .count()
}

/// What `entries` (oldest first) of one case say about the rule as the library has it now
/// (`rule_hash`) and the case (`case_hash`). Control runs and repetitions that were not judged are
/// left out.
pub fn standing(entries: &[Entry], rule_hash: &str, case_hash: &str) -> Standing {
    let judged = judged(entries);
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
    let passed = in_a_row(&judged, |j| j.verdict == Verdict::Passed);
    if passed >= DEFAULT_BAR {
        Standing::Proven
    } else {
        Standing::NotProven {
            passed,
            needed: DEFAULT_BAR,
        }
    }
}

/// What the kept results of a rule say about its case `name`. The severity has a count of its own:
/// a wrong report elsewhere fails the repetition and says nothing about the rating.
pub fn of_case(
    entries: &[Entry],
    rule_hash: &str,
    case_hash: &str,
    name: &str,
    accepted: Accepted,
) -> CaseResult {
    let of_it: Vec<Entry> = entries.iter().filter(|e| e.case == name).cloned().collect();
    let standing = standing(&of_it, rule_hash, case_hash);
    let right =
        |j: &Judgement| j.held.is_none() && j.rating.is_some_and(|r| r.result == Rated::AsExpected);
    let current = !matches!(standing, Standing::OutOfDate { .. });
    let severity = if !accepted.is_stated() {
        SeverityProof::NoCase
    } else if current && in_a_row(&judged(&of_it), right) >= DEFAULT_BAR {
        SeverityProof::Proven
    } else {
        SeverityProof::NotProven
    };
    CaseResult {
        case: name.to_string(),
        accepted,
        standing,
        severity,
        settings: judged(&of_it).last().map(|e| e.settings()),
    }
}

/// What the results of all cases of a rule add up to: the rule is proven when each case is, and its
/// severity when each case that states one shows it and one of them names the lowest. Both only when
/// the cases were tried with the same settings: a model that passed one case and another that passed
/// the other show nothing about either.
pub fn of_rule(cases: &[CaseResult]) -> (Standing, SeverityProof) {
    let changed = cases
        .iter()
        .find(|c| matches!(c.standing, Standing::OutOfDate { .. }));
    let mut settings = cases.iter().filter_map(|c| c.settings.as_ref());
    let first = settings.next();
    let alike = settings.all(|s| Some(s) == first);
    let passed = |c: &CaseResult| match &c.standing {
        Standing::Proven => DEFAULT_BAR,
        Standing::NotProven { passed, .. } => *passed,
        Standing::NoResult | Standing::OutOfDate { .. } | Standing::OtherSettings => 0,
    };
    let standing = if let Some(case) = changed {
        case.standing.clone()
    } else if cases.iter().all(|c| c.standing == Standing::NoResult) {
        Standing::NoResult
    } else if !alike {
        Standing::OtherSettings
    } else if cases.iter().all(|c| c.standing == Standing::Proven) {
        Standing::Proven
    } else {
        Standing::NotProven {
            passed: cases.iter().map(passed).min().unwrap_or(0),
            needed: DEFAULT_BAR,
        }
    };
    let severity = if cases.iter().all(|c| c.accepted.lowest.is_none()) {
        SeverityProof::NoCase
    } else if !alike || cases.iter().any(|c| c.severity == SeverityProof::NotProven) {
        SeverityProof::NotProven
    } else {
        SeverityProof::Proven
    };
    (standing, severity)
}
