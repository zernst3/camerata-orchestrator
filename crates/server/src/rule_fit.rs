//! Rule fit (#616): a finding the finder filed under a name it made up (an `AI-` rule id) moves
//! under a library rule when, and only when, that rule genuinely describes it.
//!
//! # The ruling this implements
//!
//! * A genuine fit maps: the rows of the invented id group under the library rule, and the reason
//!   for the fit is recorded on each row.
//! * No fit stays separate: an unmatched invented id keeps its own grouping exactly as before.
//!   There are no catch-all categories and two invented ids are never merged because they look
//!   alike. A row moves only onto a library rule.
//! * Every unmatched invented id is a **rule candidate**: a possible new rule for the library,
//!   listed for the operator ([`RuleCandidateList`], [`CANDIDATES_FILE`] in the run's folder and
//!   `camerata run rule-candidates`). The list is never part of a client package.
//!
//! # The two steps, in order
//!
//! 1. The engine's own match ([`engine_fit`]), with no model call. It is deliberately narrow: see
//!    that function for the exact rule.
//! 2. The rule fit judge ([`judge`]): for each invented id still undecided, a model is shown the
//!    id, a few of its findings and a short list of library rules ([`shortlist`]) and says which
//!    one fits, or none. The list holds titles and short summaries, so a rule named here is a
//!    proposal only: the judge then reads that rule's full text beside every finding of the id
//!    and their code, and the id is filed under the rule only when the text covers them. Not
//!    covered, named as correct by the text or not certain, it keeps its own name (a no fit).
//!
//! Every decision is recorded on the run, one for each invented id ([`RuleFitBlock`], on the scan
//! ledger): a fit, no fit, or not judged. A later recheck reads them and asks nothing for an id
//! that already has a fit or a no fit. Only an id with no decision, or one that was not judged,
//! costs a call.
//!
//! # What a fit changes, and what it never changes
//!
//! A fit is two captures on the row ([`RULE_FIT_CAPTURE`], [`RULE_FIT_REASON_CAPTURE`]). The
//! review tree reads them: the row's rule node and rule family are the library rule's
//! ([`crate::review_tree::place_row`], [`crate::review_tree::family_of`]), and a Fix lists the
//! library rule for it. The library rule's severity limits hold for the row from then on
//! ([`finish`] applies them, and the row says why its severity changed). No row is dropped, and a
//! row that is not fitted is not touched. The row's own `rule_id` is never changed, so its site key and every
//! decision made on it are as they were, and the invented id stays on the row as the audit
//! trail. The run's rule snapshot and rule digest are not touched.
//!
//! # Which library rules may be fitted
//!
//! Any rule the scan could assess ([`camerata_rules::Rule::is_inspectable`]), except a rule a
//! row of the id was cited to and then moved off. Rules on the checklist of the repository are
//! offered to the judge too (PO ruling on #695): a finding that really belongs to a rule the
//! inspection reports on must not sit under a made-up name while that rule reads clean. When a
//! fit lands on such a rule, the rule's found count on the rule ledger takes the finding
//! ([`finish`]) and the Rules checked list counts it, so it never says the rule is clean. The
//! engine's own match never lands on a checklist rule: the finder had that rule in front of it,
//! and a name alone does not overrule that.
//!
//! # A not judged id holds the run
//!
//! While any finder-named id of a report is not judged, the run is incomplete (PO ruling on
//! #695): [`not_judged_ids`] feeds [`crate::onboard::ScanReport::incomplete_reasons`], so the
//! run's status, the report and every export say so and a client export is refused. The reason
//! names the way on ([`hold_reason`]: a recheck with `--judge-rule-fits`). It makes no difference
//! why the id was not judged: a failed call, a recheck without the flag, a rerun with no stored
//! reply, a run saved before rule fit existed ([`mark_undecided`] records those when the run is
//! imported), an inspection stored in the app before rule fit or a run with no rule library to
//! compare with (#742: an id with no decision at all is not judged). An id that survives only as
//! a place merged into another row is an id of the run too ([`invented_ids`]). A failed call is
//! also a failed part of its own ([`judge::FAILED_PASS_NAME`]), so the failure report carries its
//! attempts.

pub mod judge;
pub(crate) mod reply;
mod rounds;

use std::collections::{BTreeMap, BTreeSet};

pub use camerata_rules::rule_names::{is_invented_id, names_no_library_rule, unmarked_rule_id};
use camerata_rules::RuleSet;
use serde::{Deserialize, Serialize};

use crate::onboard::{Finding, SelectedRule};

/// The capture on a row that holds the library rule its invented id fits.
pub const RULE_FIT_CAPTURE: &str = "rule_fit";
/// The capture on a row that holds why (the engine's match, or the judge's one sentence).
pub const RULE_FIT_REASON_CAPTURE: &str = "rule_fit_reason";

/// The file in a run's folder that holds the rule candidate list. Operator-only: it is written
/// next to `report.json` whenever the report is saved and is never part of an export.
pub const CANDIDATES_FILE: &str = "rule-candidates.json";

/// The `kind` the candidate file names.
pub const CANDIDATES_KIND: &str = "camerata-rule-candidates";

/// The fewest words an id match must share. One word ("auth", "sql") names a topic, not a rule.
pub const MIN_MATCH_WORDS: usize = 2;

/// The most library rules shown to the judge for one invented id.
pub const SHORTLIST_SIZE: usize = 8;

/// Words that say which way a rule points, not what it is about. A library id states the rule
/// (`NO-RAW-SQL`); an invented id names the problem (`RAW-SQL`). They are left out of the subject
/// on both sides; whether the two sides' polarity can mean the same is `polarity_agrees`.
const POLARITY_WORDS: &[&str] = &[
    "NO", "NOT", "NEVER", "AVOID", "DONT", "MISSING", "REQUIRE", "REQUIRED", "MUST", "ALWAYS",
    "USE",
];

/// Words too common to count as shared between an invented id and a library rule.
const STOP_WORDS: &[&str] = &[
    "A", "AN", "THE", "OF", "IN", "ON", "TO", "FOR", "AND", "OR", "IS", "ARE", "BE", "WITH", "BY",
    "AT", "FROM", "THAT", "THIS", "IT", "ITS", "AS", "AI",
];

/// The library rule this row's invented id fits, when a fit is recorded on it.
pub fn fitted_rule(f: &Finding) -> Option<&str> {
    if !is_invented_id(&f.rule_id) {
        return None;
    }
    f.captures
        .get(RULE_FIT_CAPTURE)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
}

/// The rule id a row groups under: the library rule it fits, else its own.
pub fn grouping_rule_id(f: &Finding) -> &str {
    fitted_rule(f).unwrap_or(f.rule_id.as_str())
}

/// What was decided for one invented id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitOutcome {
    /// One library rule genuinely describes the id's findings.
    Fit,
    /// No library rule does. The id is a rule candidate.
    NoFit,
    /// Nothing was decided (the judge was not asked, or its call failed or could not be read).
    /// Never a guess: the id stays as found, is listed as a rule candidate marked not judged, and
    /// a later recheck may ask.
    NotJudged,
}

/// Who decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitBy {
    /// The engine's own match, no model call.
    Engine,
    /// The rule fit judge.
    Model,
}

/// The recorded decision for one invented id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleFitDecision {
    pub invented_id: String,
    pub outcome: FitOutcome,
    /// The library rule, for a fit; empty otherwise.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rule_id: String,
    /// The library rule the judge named for an id left not judged, whose full text was not
    /// checked yet; empty otherwise. A later run goes on with the check and does not pay for the
    /// proposal again.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub proposed: String,
    /// One sentence: the engine's match, the judge's reason, or why nothing was decided.
    pub reason: String,
    pub by: FitBy,
    /// The model that answered, for a judge decision; empty otherwise.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    /// The effort the judge was asked for; empty for an engine decision.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub effort: String,
}

impl RuleFitDecision {
    /// Whether this decision stands on a later run (a fit or a no fit). A not judged one is asked
    /// again.
    pub fn is_settled(&self) -> bool {
        self.outcome != FitOutcome::NotJudged
    }
}

/// Every rule fit decision of a run, on the scan ledger. Operator-only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleFitBlock {
    /// One decision for each invented id, sorted by id.
    #[serde(default)]
    pub decisions: Vec<RuleFitDecision>,
    /// How many judge calls this run made in all, every recheck included.
    #[serde(default)]
    pub calls: u64,
    /// The judge's model and effort the last time it ran; empty when it never ran.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub effort: String,
    /// Set when the app (cockpit) ran the inspection, so the hold for ids not judged names the
    /// resume from the app instead of the command line's recheck, which refuses an app run
    /// (#712). False for a run started from the command line.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub app_run: bool,
}

impl RuleFitBlock {
    /// Whether there is nothing to store (so a ledger with none serializes as it always did).
    pub fn is_empty(&self) -> bool {
        self.decisions.is_empty() && self.calls == 0 && self.model.is_empty() && !self.app_run
    }

    /// The decision for `invented_id`.
    pub fn of(&self, invented_id: &str) -> Option<&RuleFitDecision> {
        self.decisions.iter().find(|d| d.invented_id == invented_id)
    }

    /// Record `decision`, replacing the one for the same id.
    pub fn set(&mut self, decision: RuleFitDecision) {
        self.decisions
            .retain(|d| d.invented_id != decision.invented_id);
        self.decisions.push(decision);
        self.decisions
            .sort_by(|a, b| a.invented_id.cmp(&b.invented_id));
    }

    /// How many ids have each outcome: `(fit, no fit, not judged)`.
    pub fn tally(&self) -> (usize, usize, usize) {
        let count = |o: FitOutcome| self.decisions.iter().filter(|d| d.outcome == o).count();
        (
            count(FitOutcome::Fit),
            count(FitOutcome::NoFit),
            count(FitOutcome::NotJudged),
        )
    }
}

// ── Words ──────────────────────────────────────────────────────────────────────────────────

/// The words of a rule id: upper case, split at anything that is not a letter or digit, numbers
/// (the version suffix) dropped.
fn id_words(id: &str) -> Vec<String> {
    id.to_ascii_uppercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty() && !w.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_string)
        .collect()
}

/// The words of an id that say what it is about: [`id_words`] without the polarity words.
fn subject_words(words: &[String]) -> Vec<String> {
    words
        .iter()
        .filter(|w| !POLARITY_WORDS.contains(&w.as_str()))
        .cloned()
        .collect()
}

/// Polarity words that forbid something (`NO-RAW-SQL`).
const FORBID_WORDS: &[&str] = &["NO", "NOT", "NEVER", "AVOID", "DONT"];
/// Polarity words that require something (`REQUIRE-RLS`, `USE-TRANSACTIONS`).
const REQUIRE_WORDS: &[&str] = &["REQUIRE", "REQUIRED", "MUST", "ALWAYS", "USE"];

/// The polarity words of an id, sorted.
fn polarity_of(words: &[String]) -> BTreeSet<String> {
    words
        .iter()
        .filter(|w| POLARITY_WORDS.contains(&w.as_str()))
        .cloned()
        .collect()
}

/// Whether an invented id's polarity words can mean the same as a library id's. A made-up id
/// names the problem and a library id states the rule, so a made-up id that carries a forbid or
/// require word is never matched by name (`NO-X` can mean "there is no X", the opposite of a rule
/// `NO-X`): the judge reads the findings. Four shapes agree: no polarity word on either side;
/// no polarity word on the invented id against a rule that only forbids (`RAW-SQL` under
/// `NO-RAW-SQL`); and `MISSING` alone against a rule that only requires (`MISSING-RLS` under
/// `REQUIRE-RLS`) or against `MISSING` alone.
fn polarity_agrees(invented: &BTreeSet<String>, library: &BTreeSet<String>) -> bool {
    let all_in = |set: &BTreeSet<String>, words: &[&str]| {
        !set.is_empty() && set.iter().all(|w| words.contains(&w.as_str()))
    };
    let carries = |words: &[&str]| invented.iter().any(|w| words.contains(&w.as_str()));
    if carries(FORBID_WORDS) || carries(REQUIRE_WORDS) {
        return false;
    }
    let missing_only = invented.len() == 1 && invented.contains("MISSING");
    (invented.is_empty() && (library.is_empty() || all_in(library, FORBID_WORDS)))
        || (missing_only && (invented == library || all_in(library, REQUIRE_WORDS)))
}

/// The subject words of an invented id, its `AI` mark left off.
fn invented_subject(invented_id: &str) -> Vec<String> {
    let mut words = id_words(invented_id);
    if words.first().is_some_and(|w| w == "AI") {
        words.remove(0);
    }
    subject_words(&words)
}

/// The words of free text that can be shared with a rule: upper case, three letters or more, no
/// stop words, no polarity words, no numbers.
fn text_words(text: &str) -> BTreeSet<String> {
    text.to_ascii_uppercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| {
            w.len() >= 3
                && !w.chars().all(|c| c.is_ascii_digit())
                && !STOP_WORDS.contains(w)
                && !POLARITY_WORDS.contains(w)
        })
        .map(str::to_string)
        .collect()
}

/// The first folder of a rule's domain (`supabase/database-functions` gives `supabase`).
fn top_domain(domain: &str) -> &str {
    domain.split('/').next().unwrap_or(domain)
}

/// The domains whose rules are named for the domain itself (`rust` holds `RUST-...` ids): a
/// stack's own rules. The first word of such an id says which stack the rule is for, so it may
/// not be left out of a match.
fn stack_domains(corpus: &RuleSet) -> BTreeSet<String> {
    corpus
        .iter()
        .filter_map(|r| {
            let top = top_domain(&r.domain);
            let first = id_words(r.id_str()).into_iter().next()?;
            (first == top.to_ascii_uppercase().replace('-', "")).then(|| top.to_string())
        })
        .collect()
}

// ── One invented id and its rows ───────────────────────────────────────────────────────────

/// One invented id with the facts of its rows the fit reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventedId {
    pub id: String,
    /// How many rows carry it; for an id that survives only as places absorbed into other rows
    /// (#742), how many such places.
    pub rows: usize,
    /// The repositories of its rows, sorted.
    pub repos: Vec<String>,
    /// Every known calibration category of its rows (the id's own, when the rows have none).
    pub categories: BTreeSet<String>,
    /// The checklist rules a row of it was cited to and moved off, upper case.
    pub left_rules: BTreeSet<String>,
    /// Up to three of its rows, in (repo, path, line) order: `(repo, path, headline, detail)`.
    pub samples: Vec<(String, String, String, String)>,
    /// Every one of its rows (or places), in the same order, for the check against a rule's text.
    pub places: Vec<Place>,
}

/// One finding of an invented id, as the check of a proposed rule reads it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    pub repo: String,
    pub path: String,
    pub line: usize,
    pub headline: String,
    pub detail: String,
    /// The code the finding quotes; empty for a merged place that kept none.
    pub code: String,
}

impl Place {
    fn of(f: &Finding) -> Self {
        Self {
            repo: f.repo.clone(),
            path: f.path.clone(),
            line: f.line,
            headline: crate::ai_audit::finding_headline(f),
            detail: f.detail.clone(),
            code: f.snippet.clone(),
        }
    }

    fn sample(&self) -> (String, String, String, String) {
        (
            self.repo.clone(),
            self.path.clone(),
            self.headline.clone(),
            self.detail.clone(),
        )
    }
}

/// How many rows of an id the judge is shown.
pub const SAMPLE_ROWS: usize = 3;

/// The invented ids a row carries for places merged into it: absorbed sites, collapsed sources
/// and demoted matches, each once, never the row's own id.
fn absorbed_invented_ids(f: &Finding) -> BTreeSet<&str> {
    merged_invented_ids(f)
        .into_iter()
        .filter(|id| *id != f.rule_id)
        .collect()
}

/// The invented ids of the places merged into `f`, each once, the row's own id among them when a
/// merged place carries it. A recheck reads these from the stored run, so a reviewer's edit of the
/// row's own id never takes one of them out of the hold (#742 round 3).
fn merged_invented_ids(f: &Finding) -> BTreeSet<&str> {
    f.also_locations
        .iter()
        .map(|l| l.rule_id.as_str())
        .chain(f.flagged_by.iter().map(|b| b.rule_id.as_str()))
        .chain(f.also_matches.iter().map(String::as_str))
        .filter(|id| is_invented_id(id))
        .collect()
}

/// Every invented id of `findings`, sorted by id: the ids of the rows, and the ids that survive
/// only as places merged into another row (#742), so rule fit decides every made-up name a
/// package could show. An id with rows of its own is described by those rows alone.
pub fn invented_ids(findings: &[Finding]) -> Vec<InventedId> {
    let mut by_id: BTreeMap<&str, Vec<&Finding>> = BTreeMap::new();
    for f in findings.iter().filter(|f| is_invented_id(&f.rule_id)) {
        by_id.entry(f.rule_id.as_str()).or_default().push(f);
    }
    let mut absorbed_only: BTreeMap<&str, Vec<&Finding>> = BTreeMap::new();
    for f in findings {
        for id in absorbed_invented_ids(f) {
            if !by_id.contains_key(id) {
                absorbed_only.entry(id).or_default().push(f);
            }
        }
    }
    let absorbed = absorbed_only.into_iter().map(|(id, carriers)| {
        let places = absorbed_places(id, &carriers);
        let categories: BTreeSet<String> = crate::ai_audit::categorize_rule_id(id)
            .into_iter()
            .collect();
        InventedId {
            id: id.to_string(),
            rows: places.len(),
            repos: places
                .iter()
                .map(|p| p.repo.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            categories,
            left_rules: BTreeSet::new(),
            samples: places.iter().take(SAMPLE_ROWS).map(Place::sample).collect(),
            places,
        }
    });
    let mut out: Vec<InventedId> = by_id
        .into_iter()
        .map(|(id, mut rows)| {
            rows.sort_by(|a, b| (&a.repo, &a.path, a.line).cmp(&(&b.repo, &b.path, b.line)));
            let mut categories: BTreeSet<String> = rows
                .iter()
                .filter_map(|f| f.category.as_deref())
                .filter(|c| crate::ai_audit::is_known_category(c))
                .map(str::to_string)
                .collect();
            if categories.is_empty() {
                categories.extend(crate::ai_audit::categorize_rule_id(id));
            }
            InventedId {
                id: id.to_string(),
                rows: rows.len(),
                repos: rows
                    .iter()
                    .map(|f| f.repo.clone())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
                categories,
                left_rules: rows
                    .iter()
                    .filter_map(|f| {
                        f.captures
                            .get(crate::ai_audit::agent_finder::reply::FINDER_RULES_CAPTURE)
                    })
                    .flat_map(|c| c.split(','))
                    .map(|r| r.trim().to_ascii_uppercase())
                    .filter(|r| !r.is_empty())
                    .collect(),
                samples: rows
                    .iter()
                    .take(SAMPLE_ROWS)
                    .map(|f| Place::of(f).sample())
                    .collect(),
                places: rows.iter().map(|f| Place::of(f)).collect(),
            }
        })
        .collect();
    out.extend(absorbed);
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// The places merged into `carriers` under `id`, in (repo, path, line) order. An absorbed site gives
/// its own place, headline and code (the code is also its text: it has no other); a collapsed
/// source or a demoted match is at its carrier's place, described by it.
fn absorbed_places(id: &str, carriers: &[&Finding]) -> Vec<Place> {
    let mut places: Vec<Place> = Vec::new();
    for f in carriers {
        let own = Place::of(f);
        for l in f.also_locations.iter().filter(|l| l.rule_id == id) {
            places.push(Place {
                repo: if l.repo.is_empty() { &f.repo } else { &l.repo }.clone(),
                path: l.path.clone(),
                line: l.line,
                headline: if l.headline.is_empty() {
                    own.headline.clone()
                } else {
                    l.headline.clone()
                },
                detail: l.snippet.clone(),
                code: l.snippet.clone(),
            });
        }
        for b in f.flagged_by.iter().filter(|b| b.rule_id == id) {
            places.push(Place {
                path: b.path.clone(),
                line: b.line,
                ..own.clone()
            });
        }
        if f.also_matches.iter().any(|m| m == id) {
            places.push(own);
        }
    }
    places.sort_by(|a, b| (&a.repo, &a.path, a.line).cmp(&(&b.repo, &b.path, b.line)));
    places.dedup_by(|a, b| (&a.repo, &a.path, a.line) == (&b.repo, &b.path, b.line));
    places
}

/// Whether `rule`'s category agrees with the rows of `id`: true when either side has none.
fn category_agrees(id: &InventedId, rule: &camerata_rules::Rule) -> bool {
    match crate::ai_audit::categorize_rule_id(rule.id_str()) {
        Some(category) => id.categories.is_empty() || id.categories.contains(&category),
        None => true,
    }
}

/// The rules on the checklist of a repository holding the rows of `id`, upper case.
fn checklist_of(id: &InventedId, selected: &[SelectedRule]) -> BTreeSet<String> {
    selected
        .iter()
        .filter(|s| id.repos.iter().any(|repo| s.applies_to(repo)))
        .map(|s| s.id.to_ascii_uppercase())
        .collect()
}

/// The library rules `id` may be fitted to (see the module docs): assessable, of a language whose
/// rules are on, one that reports faults at all, and not a rule a row of it was cited to and left.
fn allowed_rules<'a>(id: &InventedId, corpus: &'a RuleSet) -> Vec<&'a camerata_rules::Rule> {
    corpus
        .iter()
        .filter(|r| r.is_inspectable())
        // A rule that only notes how the app does it reports nothing, so nothing is filed under it.
        .filter(|r| !r.note_only)
        // A finding is never filed under a rule this inspection leaves out (#1787).
        .filter(|r| corpus.parked_language(r).is_none())
        .filter(|r| !id.left_rules.contains(&r.id_str().to_ascii_uppercase()))
        .collect()
}

/// The engine's own match for `id`, with no model call: `(library rule id, reason)`.
///
/// The rule, exactly:
///
/// 1. Take the words of both ids (split at `-`, numbers dropped, the `AI` mark dropped) and leave
///    out the polarity words ([`POLARITY_WORDS`]). The polarity words left out must be able to
///    mean the same on both sides ([`polarity_agrees`]): `MISSING-X-Y` never matches `NO-X-Y`.
/// 2. The invented id's words must equal, in order, either all the words of the library id or all
///    but its first word. The first word may be left out only for a rule that is not a stack's own
///    (`SEC-` and `ARCH-` may be left out; `RUST-` and `SUPABASE-` may not: [`stack_domains`]).
/// 3. At least [`MIN_MATCH_WORDS`] words must match.
/// 4. The rule must be one the id may be fitted to ([`allowed_rules`]), must NOT be a rule a
///    repository holding the rows was checked for (on its checklist, or run there whatever was
///    selected, as the floor rules are: `checked`, read from the rule ledger). The inspection
///    had that rule in front of it and the finding was filed under its own name, and a name
///    alone does not overrule that: only the judge, who reads the findings, may fit such a rule.
///    Its category must not disagree with the rows' calibration category ([`category_agrees`]; a
///    side with no category is not held to this).
/// 5. Exactly one library rule may match. Two is no match.
///
/// Anything looser (a shared topic, a subset of words, a similar title) is left to the judge.
pub fn engine_fit(
    id: &InventedId,
    corpus: &RuleSet,
    selected: &[SelectedRule],
    checked: Option<&crate::scan_ledger::ScanLedger>,
) -> Option<(String, String)> {
    let want = invented_subject(&id.id);
    if want.len() < MIN_MATCH_WORDS {
        return None;
    }
    let mut invented_words = id_words(&id.id);
    if invented_words.first().is_some_and(|w| w == "AI") {
        invented_words.remove(0);
    }
    let invented_polarity = polarity_of(&invented_words);
    let stacks = stack_domains(corpus);
    let on_checklist = checklist_of(id, selected);
    // A rule the repository was checked for whatever was selected (the rule ledger has it).
    let ran_there = |rule_id: &str| {
        checked.is_some_and(|ledger| {
            id.repos
                .iter()
                .any(|repo| ledger.rule_in_repo(rule_id, repo).is_some())
        })
    };
    let matches: Vec<&camerata_rules::Rule> = allowed_rules(id, corpus)
        .into_iter()
        .filter(|r| !on_checklist.contains(&r.id_str().to_ascii_uppercase()))
        .filter(|r| !ran_there(r.id_str()))
        .filter(|r| category_agrees(id, r))
        .filter(|r| polarity_agrees(&invented_polarity, &polarity_of(&id_words(r.id_str()))))
        .filter(|r| {
            let words = id_words(r.id_str());
            if subject_words(&words) == want {
                return true;
            }
            !stacks.contains(top_domain(&r.domain))
                && words.len() > 1
                && subject_words(&words[1..]) == want
        })
        .collect();
    let [only] = matches.as_slice() else {
        return None;
    };
    let words = want
        .iter()
        .map(|w| w.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(", ");
    let category = match crate::ai_audit::categorize_rule_id(only.id_str()) {
        Some(c) => format!("same category ({c})"),
        None => "the rule has no category to compare".to_string(),
    };
    Some((
        only.id_str().to_string(),
        format!(
            "invented id {} matches library rule {}: id words {{{words}}}, {category}",
            id.id,
            only.id_str()
        ),
    ))
}

/// The library rules the judge is shown for `id`: the allowed rules that share at least one word
/// with the id or the headlines of its sample rows, the most shared words first, then the rules
/// of the rows' own category, then by rule id; at most [`SHORTLIST_SIZE`]. Empty when no allowed
/// rule shares a word. The category only orders the list here: it is worked out from a rule's id
/// alone, which is too coarse to keep a rule from a judge who reads the rule itself.
///
/// Checklist rules are on the list too (PO ruling on #695): a finding that really belongs to a
/// rule the inspection reports on must not sit under a made-up name while that rule reads clean.
pub fn shortlist<'a>(id: &InventedId, corpus: &'a RuleSet) -> Vec<&'a camerata_rules::Rule> {
    let mut words = text_words(&id.id);
    for (_, _, headline, _) in &id.samples {
        words.extend(text_words(headline));
    }
    let mut scored: Vec<(usize, bool, &camerata_rules::Rule)> = allowed_rules(id, corpus)
        .into_iter()
        .filter_map(|r| {
            let mut rule_words = text_words(r.id_str());
            rule_words.extend(text_words(&r.title));
            let shared = rule_words.intersection(&words).count();
            let same_category = crate::ai_audit::categorize_rule_id(r.id_str())
                .is_some_and(|c| id.categories.contains(&c));
            (shared > 0).then_some((shared, same_category, r))
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.id_str().cmp(b.2.id_str()))
    });
    scored
        .into_iter()
        .take(SHORTLIST_SIZE)
        .map(|(_, _, r)| r)
        .collect()
}

/// One invented id the judge is to be asked about, with the rules it is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JudgeItem {
    pub id: InventedId,
    /// The shortlisted rules.
    pub rules: Vec<ListedRule>,
    /// The rule an earlier run's judge named for the id and did not check, when it is still on
    /// the list.
    pub proposed: Option<String>,
}

/// A library rule on an id's short list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListedRule {
    pub id: String,
    pub title: String,
    /// What the judge reads when it picks from the list.
    pub summary: String,
    /// The rule's whole text ([`full_text`]), read when the rule is checked.
    pub text: String,
    /// The numbers (from 1) of the id's findings that lie in a part of the code the finder
    /// reviewed with this rule and answered clean for it.
    pub answered_clean: Vec<usize>,
}

impl ListedRule {
    fn of(
        rule: &camerata_rules::Rule,
        id: &InventedId,
        selected: &[SelectedRule],
        ledger: Option<&crate::scan_ledger::ScanLedger>,
    ) -> Self {
        Self {
            id: rule.id_str().to_string(),
            title: rule.title.clone(),
            summary: crate::choice_rules::Choice::of(rule)
                .map_or_else(|| rule.summary.clone(), |c| c.short_text(&rule.summary)),
            text: full_text(rule, &id.repos, selected),
            answered_clean: id
                .places
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    ledger.is_some_and(|l| l.finder_answered_clean(&p.repo, &p.path, rule.id_str()))
                })
                .map(|(i, _)| i + 1)
                .collect(),
        }
    }
}

/// `rule`'s whole text as a model reads it: the directive the inspection used in one of `repos`,
/// else the library's own, every way of a choice rule, and when the rule applies.
fn full_text(rule: &camerata_rules::Rule, repos: &[String], selected: &[SelectedRule]) -> String {
    let directive = selected
        .iter()
        .find(|s| {
            s.id.eq_ignore_ascii_case(rule.id_str())
                && !s.directive.trim().is_empty()
                && repos.iter().any(|repo| s.applies_to(repo))
        })
        .map(|s| s.directive.as_str())
        .or_else(|| rule.resolved_option(None).map(|o| o.directive.as_str()))
        .unwrap_or_default();
    let directive = crate::choice_rules::text_for_model(Some(rule), directive);
    [
        directive.trim(),
        rule.qualifies().unwrap_or_default().trim(),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join("\n")
}

/// Step 1. For every invented id of `findings` with no settled decision in `block`: record the
/// engine's fit when there is one, record a no fit when no library rule shares a word with it
/// (there is nothing to show a judge), and return the rest for the judge. A settled decision is
/// never looked at again. With no rule library nothing is decided and nothing is returned.
pub fn settle_by_engine(
    findings: &[Finding],
    block: &mut RuleFitBlock,
    corpus: Option<&RuleSet>,
    selected: &[SelectedRule],
    checked: Option<&crate::scan_ledger::ScanLedger>,
) -> Vec<JudgeItem> {
    let Some(corpus) = corpus else {
        return Vec::new();
    };
    let mut for_judge = Vec::new();
    for id in invented_ids(findings) {
        if block.of(&id.id).is_some_and(RuleFitDecision::is_settled) {
            continue;
        }
        if let Some((rule_id, reason)) = engine_fit(&id, corpus, selected, checked) {
            block.set(RuleFitDecision {
                invented_id: id.id.clone(),
                outcome: FitOutcome::Fit,
                rule_id,
                proposed: String::new(),
                reason,
                by: FitBy::Engine,
                model: String::new(),
                effort: String::new(),
            });
            continue;
        }
        let rules: Vec<ListedRule> = shortlist(&id, corpus)
            .into_iter()
            .map(|r| ListedRule::of(r, &id, selected, checked))
            .collect();
        if rules.is_empty() {
            block.set(RuleFitDecision {
                invented_id: id.id.clone(),
                outcome: FitOutcome::NoFit,
                rule_id: String::new(),
                proposed: String::new(),
                reason: "no library rule it may be fitted to shares a word with this id or its \
                         findings"
                    .to_string(),
                by: FitBy::Engine,
                model: String::new(),
                effort: String::new(),
            });
            continue;
        }
        let proposed = block
            .of(&id.id)
            .map(|d| d.proposed.as_str())
            .filter(|p| rules.iter().any(|r| r.id == *p))
            .map(str::to_string);
        for_judge.push(JudgeItem {
            id,
            rules,
            proposed,
        });
    }
    for_judge
}

/// Mark every id of `items` not judged, with `why`, unless it already has a decision (an id a
/// failed call left not judged keeps that reason).
pub fn mark_not_judged(block: &mut RuleFitBlock, items: &[JudgeItem], why: &str) {
    for item in items {
        if block.of(&item.id.id).is_none() {
            block.set(not_judged(&item.id.id, why));
        }
    }
}

pub(crate) fn not_judged(invented_id: &str, why: &str) -> RuleFitDecision {
    RuleFitDecision {
        invented_id: invented_id.to_string(),
        outcome: FitOutcome::NotJudged,
        rule_id: String::new(),
        proposed: String::new(),
        reason: why.to_string(),
        by: FitBy::Model,
        model: String::new(),
        effort: String::new(),
    }
}

/// Write the fits of `block` on the rows: the two captures on every row whose invented id has a
/// fit, and neither capture on any other row (so a row never keeps a fit the run does not
/// record). Returns how many rows carry a fit. Idempotent.
pub fn apply(findings: &mut [Finding], block: &RuleFitBlock) -> usize {
    let mut fitted = 0;
    for f in findings.iter_mut() {
        let fit = block
            .of(&f.rule_id)
            .filter(|d| d.outcome == FitOutcome::Fit && !d.rule_id.is_empty())
            .filter(|_| is_invented_id(&f.rule_id));
        match fit {
            Some(d) => {
                f.captures
                    .insert(RULE_FIT_CAPTURE.to_string(), d.rule_id.clone());
                f.captures
                    .insert(RULE_FIT_REASON_CAPTURE.to_string(), d.reason.clone());
                fitted += 1;
            }
            None => {
                f.captures.remove(RULE_FIT_CAPTURE);
                f.captures.remove(RULE_FIT_REASON_CAPTURE);
            }
        }
    }
    fitted
}

/// The engine step and the recorded decisions alone, with no model: settle what the engine can,
/// mark the rest not judged with `why_not_asked`, and write the fits on the rows. What a recheck
/// does when it was not told to ask the judge. Returns the ids the judge would be asked about.
pub fn fit_without_judge(
    report: &mut crate::onboard::ScanReport,
    corpus: Option<&RuleSet>,
    selected: &[SelectedRule],
    why_not_asked: &str,
) -> Vec<JudgeItem> {
    let mut block = report.ledger.rule_fit().clone();
    let items = settle_by_engine(
        &report.findings,
        &mut block,
        corpus,
        selected,
        Some(&report.ledger),
    );
    mark_not_judged(&mut block, &items, why_not_asked);
    // Nothing left to ask: a failed part an earlier judge call left is settled.
    if items.is_empty() && corpus.is_some() {
        report.failed_passes.retain(|f| !judge::is_failed_pass(f));
    }
    finish(report, block, corpus);
    items
}

/// Store `block` on the ledger, write its fits on the rows, hold each fitted row to its library
/// rule's severity limits and, when a row moved, rebuild the review tree so the row sits under
/// its library rule.
///
/// The limits ran before, when the row still had its made-up name and so no rule. They run again
/// here because this is where the ids are final, and only on the fitted rows: no other row has a
/// new rule. The row keeps a sentence saying why its severity changed. Every caller (the app's
/// job, the command line's inspection, a rule's proof and a recheck) goes through here, so none
/// can leave them out. Without `corpus` there is no limit to apply.
pub(crate) fn finish(
    report: &mut crate::onboard::ScanReport,
    block: RuleFitBlock,
    corpus: Option<&RuleSet>,
) {
    let before: Vec<Option<String>> = report
        .findings
        .iter()
        .map(|f| fitted_rule(f).map(str::to_string))
        .collect();
    apply(&mut report.findings, &block);
    if corpus.is_some() {
        for f in report.findings.iter_mut() {
            if fitted_rule(f).is_some() {
                crate::severity_bounds::apply_scan_severity_bounds(std::slice::from_mut(f), corpus);
            }
        }
    }
    let moved = report
        .findings
        .iter()
        .zip(&before)
        .any(|(f, was)| fitted_rule(f) != was.as_deref());
    // A finding newly fitted to a rule the inspection reports on in its repository joins that
    // rule's found count on the rule ledger, so the rule can never read as checked and clean
    // beside a finding grouped under it. A rule the repository was not checked for gets no entry.
    let mut newly: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (f, was) in report.findings.iter().zip(&before) {
        if let (Some(rule), None) = (fitted_rule(f), was) {
            *newly.entry((f.repo.clone(), rule.to_string())).or_default() += 1;
        }
    }
    for ((repo, rule), rows) in newly {
        if report.ledger.rule_in_repo(&rule, &repo).is_some() {
            report.ledger.add_rule_rows(&repo, &rule, rows);
        }
    }
    if !block.is_empty() || !report.ledger.rule_fit().is_empty() {
        report.ledger.record_rule_fit(block);
    }
    if moved && report.tree.is_some() {
        report.attach_tree();
    }
}

/// The finder-named ids of `report` that are not judged, sorted: the ids still in the report
/// (as rows, or as places merged into another row) whose decision on the ledger is not a fit or
/// a no fit, and the ids with no decision at all (#742: an inspection stored before rule fit
/// existed, a run with no rule library, an id rule fit never saw). Fails closed: an id is judged
/// only when a decision says so.
///
/// One exception, so the hold always has a way on: rule fit and a recheck read the kept rows of
/// the stored run, so an id with no decision that only the reviewer's overlay brought in does not
/// hold the run, as no recheck could clear it. Those are a row a reviewer restored from the
/// thrown-out rows ([`crate::engine_discard::ENGINE_RESTORED_CAPTURE`], already held until a
/// reviewer decides it) and a finding the reviewer added, every id of the row; a row whose rule id
/// the reviewer edited, only that row's own id (#742 rounds 1 and 2). The places merged into an
/// edited row are in the stored run, so their made-up ids still hold it. The id stays as the
/// reviewer wrote it.
pub fn not_judged_ids(report: &crate::onboard::ScanReport) -> Vec<String> {
    let block = report.ledger.rule_fit();
    let settled: BTreeMap<&str, bool> = block
        .decisions
        .iter()
        .map(|d| (d.invented_id.as_str(), d.is_settled()))
        .collect();
    // A row whose rule id the reviewer edited is still a row of the stored run: only its own id
    // is the reviewer's, and the places merged into it keep the ids a recheck reads (round 2),
    // even an id the edit gave the row itself (round 3).
    let mut seen = present_invented_ids(
        report
            .findings
            .iter()
            .filter(|f| reviewer_exemption(f).is_none()),
    );
    seen.extend(
        report
            .findings
            .iter()
            .filter(|f| reviewer_exemption(f) == Some(ReviewerExemption::OwnIdOnly))
            .flat_map(merged_invented_ids),
    );
    present_invented_ids(report.findings.iter())
        .into_iter()
        .filter(|id| match settled.get(id) {
            Some(settled) => !settled,
            None => seen.contains(id),
        })
        .map(str::to_string)
        .collect()
}

/// How much of a row the reviewer's overlay brought in, when any of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReviewerExemption {
    /// A row restored from the thrown-out rows or added by the reviewer: rule fit and a recheck
    /// never see any id of it.
    WholeRow,
    /// A row of the stored run whose rule id the reviewer edited: only the row's own id is the
    /// reviewer's; the ids of the places merged into it are the stored run's.
    OwnIdOnly,
}

/// Which ids of `f` only the reviewer's overlay brought in, if any (see [`ReviewerExemption`]).
fn reviewer_exemption(f: &Finding) -> Option<ReviewerExemption> {
    use crate::report_export::overlay::{
        reviewer_edited_field, PROVENANCE_CAPTURE, REVIEWER_PROVENANCE,
    };
    if f.captures
        .contains_key(crate::engine_discard::ENGINE_RESTORED_CAPTURE)
        || f.captures.get(PROVENANCE_CAPTURE).map(String::as_str) == Some(REVIEWER_PROVENANCE)
    {
        Some(ReviewerExemption::WholeRow)
    } else if reviewer_edited_field(f, camerata_api_types::edits::EditField::RuleId) {
        Some(ReviewerExemption::OwnIdOnly)
    } else {
        None
    }
}

/// Every invented id of `findings`, as rows or as places merged into another row, sorted.
fn present_invented_ids<'a>(
    findings: impl Iterator<Item = &'a Finding> + Clone,
) -> BTreeSet<&'a str> {
    findings
        .clone()
        .filter(|f| is_invented_id(&f.rule_id))
        .map(|f| f.rule_id.as_str())
        .chain(findings.flat_map(absorbed_invented_ids))
        .collect()
}

/// The library rule each invented id of `block` was fitted to, by id: the fits alone.
pub fn fits_of(block: &RuleFitBlock) -> BTreeMap<&str, &str> {
    block
        .decisions
        .iter()
        .filter(|d| d.outcome == FitOutcome::Fit && !d.rule_id.is_empty())
        .map(|d| (d.invented_id.as_str(), d.rule_id.as_str()))
        .collect()
}

/// The fits (from [`fits_of`]) of the invented ids merged into `f` other than its own (#742): a
/// place absorbed under a made-up name counts under the library rule that name was fitted to,
/// as the made-up name's own rows do. Empty for most rows.
pub fn absorbed_fits(f: &Finding, fits: &BTreeMap<&str, &str>) -> BTreeMap<String, String> {
    absorbed_invented_ids(f)
        .into_iter()
        .filter_map(|id| fits.get(id).map(|lib| (id.to_string(), (*lib).to_string())))
        .collect()
}

/// The words every "not judged" hold carries, so a reader of the reasons can tell it apart. The
/// hold is on every package of the run (an internal one names it on its cover), so it is worded
/// without the operator's own terms for rule fit: the rule candidate list is never in a package.
pub const HOLD_REASON_WORDS: &str = "not compared with the rule library";

/// Why a run started from the command line with `ids` finder-named ids not judged is not
/// complete, naming the way on. `None` when every id has a decision. See [`hold_reason_for`].
pub fn hold_reason(ids: usize) -> Option<String> {
    hold_reason_for(ids, false)
}

/// Which kind of run a hold names the way on for (#712, #742 round 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldWay {
    /// The app ran it: its resume ("Run what remains").
    App,
    /// The command line ran it: `camerata inspect --recheck-saved`, which refuses an app run.
    CommandLine,
    /// Nothing on the run says who ran it (a run stored before rule fit existed): both ways,
    /// each for its kind of run, so an app run is never sent only to a recheck that refuses it.
    Either,
}

/// Why a run with `ids` finder-named ids not judged is not complete, naming the way on that fits
/// the kind of run (#712): a run started from the command line is rechecked with
/// `camerata inspect --recheck-saved`, which refuses an app run, so an app run is resumed from the
/// app, where "Run what remains" shows the estimate before anything runs. `None` when every id
/// has a decision.
pub fn hold_reason_for(ids: usize, app_run: bool) -> Option<String> {
    hold_reason_by(
        ids,
        if app_run {
            HoldWay::App
        } else {
            HoldWay::CommandLine
        },
    )
}

/// [`hold_reason_for`], naming the way on of `way`.
pub fn hold_reason_by(ids: usize, way: HoldWay) -> Option<String> {
    (ids > 0).then(|| {
        let (s, was, them) = if ids == 1 {
            ("", "was", "it")
        } else {
            ("s", "were", "them")
        };
        let app = format!(
            "resume this inspection from the app (Run what remains), which asks the judge \
             again for {them} and shows its estimate before it runs"
        );
        let command_line = "run `camerata inspect --recheck-saved <RUN> --judge-rule-fits`";
        let way = match way {
            HoldWay::App => app,
            HoldWay::CommandLine => format!("{command_line} to compare {them}"),
            HoldWay::Either => format!(
                "for an inspection the app ran, {app}; for one the command line ran, \
                 {command_line}"
            ),
        };
        format!(
            "{ids} problem name{s} the finder made up {was} {HOLD_REASON_WORDS}, so the findings \
             under {them} may belong to a library rule; {way}"
        )
    })
}

/// Mark the report's rule fit block as the app's, so its hold names the resume (#712). Called by
/// the app's scan job and resume after the rule fit stage, also when the stage refused or found
/// nothing to judge (#742 round 1): an id with no decision must name the app's way on too. The
/// mark alone keeps the block on the saved ledger ([`RuleFitBlock::is_empty`] counts it).
pub fn mark_app_run(report: &mut crate::onboard::ScanReport) {
    if report.ledger.rule_fit().app_run {
        return;
    }
    let mut block = report.ledger.rule_fit().clone();
    block.app_run = true;
    report.ledger.record_rule_fit(block);
}

/// Record every finder-named id of `report` that has no decision at all as not judged, with
/// `why`. A report saved before rule fit existed has none; this makes what is undecided a fact on
/// the report, so nothing reads it as judged. Returns how many ids were marked.
pub fn mark_undecided(report: &mut crate::onboard::ScanReport, why: &str) -> usize {
    let mut block = report.ledger.rule_fit().clone();
    let mut marked = 0;
    let ids: BTreeSet<String> = present_invented_ids(report.findings.iter())
        .into_iter()
        .map(str::to_string)
        .collect();
    for id in ids {
        if block.of(&id).is_none() {
            block.set(not_judged(&id, why));
            marked += 1;
        }
    }
    if marked > 0 {
        report.ledger.record_rule_fit(block);
    }
    marked
}

/// Record a no fit for every finder-named id of `report` that has no settled decision, as a
/// complete rule fit stage that found no library rule for them would (tests only: a fixture that
/// stands for a finished run).
#[cfg(test)]
pub(crate) fn judge_every_id_no_fit(report: &mut crate::onboard::ScanReport) {
    let mut block = report.ledger.rule_fit().clone();
    for id in present_invented_ids(report.findings.iter()) {
        if !block.of(id).is_some_and(RuleFitDecision::is_settled) {
            block.set(RuleFitDecision {
                invented_id: id.to_string(),
                outcome: FitOutcome::NoFit,
                rule_id: String::new(),
                proposed: String::new(),
                reason: "no listed rule fits (test fixture)".to_string(),
                by: FitBy::Engine,
                model: String::new(),
                effort: String::new(),
            });
        }
    }
    report.ledger.record_rule_fit(block);
}

/// How many judge calls proposing rules for `ids` invented ids takes: one for every
/// [`judge::IDS_PER_CALL`]. Checking the rules it names takes at most as many again.
pub fn expected_calls(ids: usize) -> usize {
    ids.div_ceil(judge::IDS_PER_CALL)
}

// ── The rule candidate list ────────────────────────────────────────────────────────────────

/// One rule candidate: an invented id no library rule fits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleCandidate {
    pub invented_id: String,
    /// How many findings carry it.
    pub rows: usize,
    /// The repositories they are in, sorted.
    pub repos: Vec<String>,
    /// One line from the findings' own text: the headline of the first one.
    pub description: String,
    /// `no fit` (decided), or `not judged` (nothing was decided: see `why`).
    pub status: String,
    /// The reason recorded with the decision.
    pub why: String,
}

/// One invented id that was fitted, for the operator's audit of the mapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FittedId {
    pub invented_id: String,
    pub library_rule: String,
    pub rows: usize,
    pub repos: Vec<String>,
    /// `engine` or the judge's model.
    pub decided_by: String,
    pub reason: String,
}

/// The operator's list: every rule candidate, and every fit beside it. Never in a client package.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleCandidateList {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// Most findings first, then by id.
    pub candidates: Vec<RuleCandidate>,
    pub fitted: Vec<FittedId>,
}

/// The status word of a candidate nothing was decided for.
pub const STATUS_NOT_JUDGED: &str = "not judged";
/// The status word of a candidate the engine or the judge found no rule for.
pub const STATUS_NO_FIT: &str = "no fit";

impl RuleCandidateList {
    /// The list of `report`: every invented id of its rows, by what its ledger records for it. An
    /// id with no decision at all (a report saved before rule fit existed) is a candidate marked
    /// not judged.
    pub fn of(report: &crate::onboard::ScanReport) -> Self {
        let block = report.ledger.rule_fit();
        let mut candidates = Vec::new();
        let mut fitted = Vec::new();
        for id in invented_ids(&report.findings) {
            let decision = block.of(&id.id);
            match decision.filter(|d| d.outcome == FitOutcome::Fit) {
                Some(d) => fitted.push(FittedId {
                    invented_id: id.id.clone(),
                    library_rule: d.rule_id.clone(),
                    rows: id.rows,
                    repos: id.repos.clone(),
                    decided_by: match d.by {
                        FitBy::Engine => "engine".to_string(),
                        FitBy::Model => d.model.clone(),
                    },
                    reason: d.reason.clone(),
                }),
                None => candidates.push(RuleCandidate {
                    description: id
                        .samples
                        .first()
                        .map(|(_, _, headline, _)| headline.clone())
                        .unwrap_or_default(),
                    invented_id: id.id.clone(),
                    rows: id.rows,
                    repos: id.repos.clone(),
                    status: match decision.map(|d| d.outcome) {
                        Some(FitOutcome::NoFit) => STATUS_NO_FIT,
                        _ => STATUS_NOT_JUDGED,
                    }
                    .to_string(),
                    why: decision.map_or_else(
                        || "this run has no rule fit decision for it".to_string(),
                        |d| d.reason.clone(),
                    ),
                }),
            }
        }
        candidates.sort_by(|a, b| {
            b.rows
                .cmp(&a.rows)
                .then_with(|| a.invented_id.cmp(&b.invented_id))
        });
        Self {
            kind: CANDIDATES_KIND.to_string(),
            run_id: report.run_id.clone(),
            candidates,
            fitted,
        }
    }

    /// The list as the command line prints it.
    pub fn render(&self) -> String {
        let not_judged = self
            .candidates
            .iter()
            .filter(|c| c.status == STATUS_NOT_JUDGED)
            .count();
        let mut out = format!(
            "Rule candidates: {} (findings the finder named itself that no library rule fits; \
             {} of them not judged)\n",
            self.candidates.len(),
            not_judged
        );
        for c in &self.candidates {
            out.push_str(&format!(
                "  {}  [{}]  {} finding(s) in {}\n      {}\n      why: {}\n",
                c.invented_id,
                c.status,
                c.rows,
                c.repos.join(", "),
                c.description,
                c.why
            ));
        }
        out.push_str(&format!(
            "Fitted to a library rule: {}\n",
            self.fitted.len()
        ));
        for f in &self.fitted {
            out.push_str(&format!(
                "  {} -> {}  {} finding(s) in {}  (by {})\n      {}\n",
                f.invented_id,
                f.library_rule,
                f.rows,
                f.repos.join(", "),
                f.decided_by,
                f.reason
            ));
        }
        out
    }
}

/// The rule candidate list of the saved run `run_id`, read from its saved report
/// (`camerata run rule-candidates`). Reads only. `Err` is the refusal, in plain words.
pub fn candidates_of_saved_run(run_id: &str) -> Result<RuleCandidateList, String> {
    let dir = crate::run_store::runs_dir().join(run_id);
    let path = dir.join(crate::run_store::REPORT_FILE);
    let bytes = std::fs::read(&path).map_err(|e| {
        format!(
            "the saved report of run {run_id} is missing or cannot be read ({}: {e}). A run saves \
             its report when it ends.",
            path.display()
        )
    })?;
    let mut report: crate::onboard::ScanReport = serde_json::from_slice(&bytes)
        .map_err(|e| format!("the saved report of run {run_id} could not be read: {e}"))?;
    if report.run_id.is_none() {
        report.run_id = Some(run_id.to_string());
    }
    Ok(RuleCandidateList::of(&report))
}

#[cfg(test)]
mod full_text_tests;
#[cfg(test)]
mod item_by_item_tests;
#[cfg(test)]
mod tests;
