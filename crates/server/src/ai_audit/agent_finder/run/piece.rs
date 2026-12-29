//! One piece end to end: build the room and the checklist, admit it with the meter, run the
//! agent, read the output, compute coverage from the trace, send unread files again once, check
//! the checklist and ask once more for the rules that have no usable answer, and turn the problems
//! into findings.
//!
//! The reading of a finished conversation ([`interpret`]) is a pure function of the recorded
//! runs, so a resume replays a stored piece through exactly the code a fresh piece goes through.

use crate::app_server::entries::{self, Code, PartLists};
use std::collections::{BTreeMap, HashSet};

use super::super::checklist::{
    CheckOutcome, Checklist, ChecklistFile, Citation, Effective, EffectiveAnswer,
};
use super::super::coverage::{coverage_of, PieceCoverage};
use super::super::reply::{self, Lead, PieceOutput, Problem, Unusable};
use super::super::room::{NotServed, Room};
use super::super::{
    AgentRun, AgentStop, FollowUp, Piece, PieceAgent, PieceLimits, SEND_AGAIN_MESSAGE,
};
use super::{FinderOptions, PartialRule};
use crate::ai_audit::{AttemptRecord, FailedPass, FailureClass, UsageMeter};
use crate::onboard::{Finding, ProposedRule};
use crate::scan_routing::AuditRule;
use crate::stage_telemetry::Stage;
use camerata_api_types::failed_part::{AGENT_FINDER, OUTPUT_NOT_USABLE};

/// Everything the pieces of one repository share.
pub(super) struct Shared<'a> {
    pub agent: &'a dyn PieceAgent,
    pub repo: &'a str,
    /// The repository's model-facing files: redacted, in path order.
    pub files: &'a [(String, String)],
    /// The files that belong together by a name. `None` unless the run traces open questions.
    pub links: Option<&'a crate::name_links::NameLinks>,
    pub selected: &'a [AuditRule],
    pub corpus: &'a camerata_rules::RuleSet,
    pub options: &'a FinderOptions,
    pub meter: Option<&'a UsageMeter>,
    /// How many pieces (and halves of refused pieces) the repository is reviewed in.
    pub n_pieces: usize,
    /// The keys of the pieces that are halves of a piece cut in two on a resume.
    pub halves: HashSet<String>,
    /// Where each model call shows in Agent activity; `None` shows nothing.
    pub activity: Option<super::FinderActivity>,
    /// The chosen files, when the run does not owe the whole repository (#264).
    pub scope: Option<&'a super::scope::Scope>,
}

impl Shared<'_> {
    /// The first run of a call, shown in Agent activity from the moment it starts.
    pub(super) async fn run_shown(
        &self,
        stage: &str,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let session = self.session_for(stage);
        if let Some(a) = &self.activity {
            a.begin(&session, &self.role_for(stage), brief);
        }
        self.note_activity();
        let result = self.agent.run(room, brief, limits).await;
        self.note_activity();
        if let Some(a) = &self.activity {
            a.end(&session, &result);
        }
        result
    }

    /// One more turn on a conversation, shown in Agent activity the same way.
    pub(super) async fn follow_up_shown(
        &self,
        stage: &str,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let session = self.session_for(stage);
        if let Some(a) = &self.activity {
            let mut prompt = turn.message.clone();
            if !turn.send_files.is_empty() {
                prompt.push_str("\n\nFiles sent in full:\n");
                prompt.push_str(&turn.send_files.join("\n"));
            }
            a.begin(&session, &self.role_for(stage), &prompt);
        }
        self.note_activity();
        let result = self.agent.follow_up(room, prior, turn, limits).await;
        self.note_activity();
        if let Some(a) = &self.activity {
            a.end(&session, &result);
        }
        result
    }

    /// A finder call starting or ending is progress on the scan job (#195): the stall warning
    /// reads it through the run's meter. The turns in between count as each one is metered.
    fn note_activity(&self) {
        if let Some(m) = self.meter {
            m.note_activity();
        }
    }

    fn session_for(&self, stage: &str) -> String {
        format!("finder:{}:{stage}", self.repo)
    }

    fn role_for(&self, stage: &str) -> String {
        format!("{stage} ({})", self.repo)
    }
}

/// The recorded conversation of a finished piece: what a resume replays.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct StoredPiece {
    pub runs: Vec<AgentRun>,
    /// How many problems the finished piece found. `None` on a line written before the count was
    /// recorded, so a resume knows the count is not known rather than zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<usize>,
    /// What the run's record says of a first attempt that was discarded before this one, so a
    /// resume says it too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discarded: Option<String>,
    /// What that first attempt used, in a run over chosen files alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unused: Option<super::scope::OtherAttempt>,
}

/// What one piece produced.
#[derive(Debug, Default)]
pub(super) struct PieceReport {
    pub index: usize,
    /// The conversations about this part that are not in it. Kept in a run over chosen files alone.
    pub other_attempts: Vec<super::scope::OtherAttempt>,
    pub problems: Vec<Problem>,
    /// One finding for each problem, in the same order (the agent's own rating already applied).
    pub findings: Vec<Finding>,
    pub proposed: Vec<ProposedRule>,
    pub leads: Vec<Lead>,
    pub card: Option<String>,
    pub coverage: Option<PieceCoverage>,
    /// The checklist answers after the checks, for the conventions.
    pub effective: Vec<EffectiveAnswer>,
    pub partial_rules: Vec<PartialRule>,
    /// Rules this piece answered "not applicable".
    pub not_applicable: Vec<String>,
    /// With the rule index on (#787): the rules among [`Self::not_applicable`] answered from the
    /// index line alone (their file never read whole). Empty with the index off.
    pub not_applicable_from_index: Vec<String>,
    /// With the rule index on: the rules whose text was not given to the agent (their file never
    /// read whole), whatever their answer. Empty with the index off.
    pub rules_text_not_given: Vec<String>,
    /// Rules whose answer in this piece stood as "not a problem here".
    pub not_a_problem_here: Vec<String>,
    /// One line for each "not a problem here" answer (rule, place, reason), for the operator's
    /// own list. Never a client row.
    pub not_a_problem_lines: Vec<String>,
    pub failures: Vec<FailedPass>,
    /// Operator-only remarks (stray files).
    pub notes: Vec<String>,
    pub runs: Vec<AgentRun>,
    /// True when the model refused the piece.
    pub refused: bool,
    /// True when the piece ended on a stop that would repeat on a whole rerun (its turn limit,
    /// its own spend ceiling, an output limit hit twice, a prompt too long, repeated time-outs, a
    /// request that would pass the context window): a resume runs it in two halves.
    pub split_on_resume: bool,
    pub replayed: bool,
    /// The rule ids on the piece's checklist.
    pub checklist_rules: Vec<String>,
    /// The cost of the piece's turns, for the checkpoint line.
    pub usage: Vec<super::super::TurnUsage>,
    /// Every rule an accepted `problems` answer or a citation names: each of them has a problem.
    pub rules_with_problems: Vec<String>,
    /// The calls and addresses of the piece (#1776). `None` when they were not asked for or the
    /// piece was not reviewed.
    pub app_server: Option<PartLists>,
    /// The places the agent looked at and did not list ([`super::super::place_texts`]).
    pub left_out: Vec<super::super::place_texts::LeftOutPlace>,
}

/// The code the lists of `piece` are checked against, when the run asks for them (#1776).
fn code_for<'a>(shared: &'a Shared<'_>, piece: &'a Piece) -> Option<Code<'a>> {
    shared
        .options
        .app_server_lists
        .then(|| Code::new(shared.files, piece.files.iter().map(String::as_str)))
}

pub(super) fn lines_of(files: &[(String, String)], paths: &[String]) -> usize {
    let wanted: HashSet<&str> = paths.iter().map(String::as_str).collect();
    files
        .iter()
        .filter(|(p, _)| wanted.contains(p.as_str()))
        .map(|(_, t)| crate::onboard::count::counted_lines(t))
        .sum()
}

/// The Read calls needed to read every file of `paths` whole, in the room's pages
/// ([`super::room::read_pages`]).
pub(super) fn read_pages_of(files: &[(String, String)], paths: &[String]) -> usize {
    let wanted: HashSet<&str> = paths.iter().map(String::as_str).collect();
    files
        .iter()
        .filter(|(p, _)| wanted.contains(p.as_str()))
        .map(|(_, t)| super::super::room::read_pages(t))
        .sum()
}

/// The estimate a piece's spend ceiling is four times (design section 7): the pre-flight's own
/// figure for one piece, so the two cannot drift apart. It reads the token fit of
/// `camerata_ui_core::scan` priced for the finder `model`
/// (`crate::preflight::agent_finder_pricing`), and `lines` is the piece's counted lines
/// ([`lines_of`]).
pub(super) fn estimate_usd(model: &str, lines: usize) -> f64 {
    crate::preflight::agent_finder_pricing(Some(model)).piece_usd(lines)
}

/// What the name of a call says when it belongs to the attempt after a discarded one.
pub(super) const SECOND_ATTEMPT: &str = ", second attempt";

fn is_known_output(file: &str) -> bool {
    let name = file
        .strip_prefix(super::super::room::OUT_DIR)
        .unwrap_or(file);
    name == "checklist.json"
        || name == "leads.json"
        || name == "unread.json"
        // Any `problems*.json` is one the agent meant as a problems file, so a stray name
        // (`problems_2.json`, `problems-2a.json`) is repaired and then a failed part. A
        // `problems.md` or `problems-notes.txt` is not a problems output.
        || (name.starts_with("problems") && name.ends_with(".json"))
}

/// A file named like a problems file (a stray name too: the reader takes one that parses as a
/// problems list, and the others are refused, so both are joined across steps the same way).
pub(super) fn is_problems_file(key: &str) -> bool {
    let name = key.strip_prefix(super::super::room::OUT_DIR).unwrap_or(key);
    name.starts_with("problems") && name.ends_with(".json")
}

/// Whether `text` is a problems file the reader accepts. `joined` is true for the engine's own
/// joined text, which is not held to the per-file cap.
fn problems_text_is_usable(key: &str, text: &str, joined: bool) -> bool {
    let one: BTreeMap<String, String> = [(key.to_string(), text.to_string())].into();
    let exempt: HashSet<String> = if joined {
        [key.to_string()].into()
    } else {
        HashSet::new()
    };
    reply::parse_outputs_joined(&one, &[], &exempt)
        .unusable
        .is_empty()
}

/// The items of a problems file's text (a list, or an object holding `problems`).
fn problem_items(text: &str) -> Option<Vec<serde_json::Value>> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    v.as_array()
        .or_else(|| v.get("problems").and_then(serde_json::Value::as_array))
        .cloned()
}

fn item_number(item: &serde_json::Value) -> Option<u64> {
    item.get("n").and_then(serde_json::Value::as_u64)
}

/// The place an item names: its path and line.
fn item_place(item: &serde_json::Value) -> (Option<String>, Option<u64>) {
    (
        item.get("path")
            .and_then(serde_json::Value::as_str)
            .map(|p| p.trim().trim_start_matches("./").to_string()),
        item.get("line").and_then(serde_json::Value::as_u64),
    )
}

/// A problem number an earlier step used at one place that a later step used again at another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Clash {
    /// The problems file both versions are of.
    pub file: String,
    pub n: u64,
    /// Where the earlier step put the problem.
    pub path: String,
    pub line: Option<u64>,
}

/// Join a later version of a problems file onto an earlier one. A number only the earlier version
/// holds stays. A number both hold at the same path and line is a correction: the later wins. A
/// number both hold at a different place is a clash: both stay in the text, which the reader then
/// refuses ("problem number used twice") so the agent is asked to write the file again; the
/// clashes are returned with the earlier place. `None` when either version cannot be used (the
/// later one then simply replaces the earlier). `earlier_joined` is true when the earlier version
/// is itself the engine's joined text.
fn join_problem_versions(
    key: &str,
    earlier: &str,
    earlier_joined: bool,
    later: &str,
) -> Option<(String, Vec<Clash>)> {
    if !problems_text_is_usable(key, earlier, earlier_joined)
        || !problems_text_is_usable(key, later, false)
    {
        return None;
    }
    let later_items = problem_items(later)?;
    let mut clashes = Vec::new();
    let mut joined: Vec<serde_json::Value> = Vec::new();
    for old in problem_items(earlier)? {
        let Some(n) = item_number(&old) else {
            continue;
        };
        let reused = later_items
            .iter()
            .filter(|new| item_number(new) == Some(n))
            .collect::<Vec<_>>();
        // Dropped only when the later version corrects it, at the same place.
        if reused.iter().any(|new| item_place(new) == item_place(&old)) {
            continue;
        }
        if !reused.is_empty() {
            let (path, line) = item_place(&old);
            clashes.push(Clash {
                file: key.to_string(),
                n,
                path: path.unwrap_or_default(),
                line,
            });
        }
        joined.push(old);
    }
    joined.extend(later_items);
    Some((serde_json::Value::Array(joined).to_string(), clashes))
}

/// What joining the outputs of every run gave.
struct Joined {
    outputs: BTreeMap<String, String>,
    /// The problems files where a later version joined onto a base that held a problem the later
    /// version did not (those problems were kept), in path order.
    kept: Vec<String>,
    /// The problems files whose text is the engine's own join (exempt from the per-file cap).
    joined: HashSet<String>,
    clashes: Vec<Clash>,
}

/// The outputs of every run joined, and the problems files whose earlier problems were kept.
///
/// A file that is not a problems file: a later run replaces an earlier one. A problems file keeps
/// a join base, the LAST USABLE version joined so far; a later usable version is joined onto it
/// (see [`join_problem_versions`]), so a step that wrote broken text in between does not lose the
/// problems the base held. A later version that is not usable is the file's text as it stands
/// (the reader refuses it, and the agent is asked to write it again), but it never becomes the
/// base.
fn join_outputs(runs: &[AgentRun]) -> Joined {
    let mut result = Joined {
        outputs: BTreeMap::new(),
        kept: Vec::new(),
        joined: HashSet::new(),
        clashes: Vec::new(),
    };
    let mut base: BTreeMap<String, String> = BTreeMap::new();
    for run in runs {
        for (k, v) in &run.outputs {
            if !is_problems_file(k) || !problems_text_is_usable(k, v, false) {
                result.joined.remove(k);
                result.outputs.insert(k.clone(), v.clone());
                continue;
            }
            let Some(earlier) = base.get(k) else {
                base.insert(k.clone(), v.clone());
                result.joined.remove(k);
                result.outputs.insert(k.clone(), v.clone());
                continue;
            };
            let earlier_joined =
                result.joined.contains(k) && result.outputs.get(k) == Some(earlier);
            let Some((text, clashes)) = join_problem_versions(k, earlier, earlier_joined, v) else {
                base.insert(k.clone(), v.clone());
                result.joined.remove(k);
                result.outputs.insert(k.clone(), v.clone());
                continue;
            };
            let later_numbers: HashSet<u64> = problem_items(v)
                .unwrap_or_default()
                .iter()
                .filter_map(item_number)
                .collect();
            let held_only_earlier = problem_items(earlier)
                .unwrap_or_default()
                .iter()
                .filter_map(item_number)
                .any(|n| !later_numbers.contains(&n));
            if held_only_earlier && !result.kept.contains(k) {
                result.kept.push(k.clone());
            }
            result.clashes.retain(|c| &c.file != k);
            result.clashes.extend(clashes);
            result.joined.insert(k.clone());
            if problems_text_is_usable(k, &text, true) {
                base.insert(k.clone(), text.clone());
            }
            result.outputs.insert(k.clone(), text);
        }
    }
    result.kept.sort();
    result
}

/// The problems files a later step wrote again where the problems only an earlier version held
/// were kept, in path order.
pub(super) fn rewritten_problem_files(runs: &[AgentRun]) -> Vec<String> {
    join_outputs(runs).kept
}

/// The outputs of every run, later runs replacing earlier ones that wrote the same file (a
/// problems file is joined, not replaced), and the files whose text is the engine's own join.
pub(super) fn merged_outputs(runs: &[AgentRun]) -> (BTreeMap<String, String>, HashSet<String>) {
    let joined = join_outputs(runs);
    (joined.outputs, joined.joined)
}

/// The number clashes between steps, see [`Clash`].
fn number_clashes(runs: &[AgentRun]) -> Vec<Clash> {
    join_outputs(runs).clashes
}

/// The checklist answers of every run joined: an answer a later run gives for a rule replaces the
/// earlier one, the others stay, and the citations of all runs are kept (a later severity for the
/// same citation counts). A follow-up that
/// rewrites `checklist.json` with only the rules it was asked about loses nothing.
pub(super) fn merged_checklist(runs: &[AgentRun]) -> Option<ChecklistFile> {
    let mut joined: Option<ChecklistFile> = None;
    for run in runs {
        for (key, text) in &run.outputs {
            if !key.ends_with("checklist.json") {
                continue;
            }
            let one: BTreeMap<String, String> = [(key.clone(), text.clone())].into();
            let Some(file) = reply::parse_outputs(&one, &[]).checklist else {
                continue;
            };
            match joined.as_mut() {
                None => joined = Some(file),
                Some(prev) => {
                    for answer in file.answers {
                        prev.answers
                            .retain(|a| !a.rule.eq_ignore_ascii_case(&answer.rule));
                        prev.answers.push(answer);
                    }
                    for c in file.citations {
                        let same = prev.citations.iter_mut().find(|p| {
                            p.problem == c.problem && p.rule.eq_ignore_ascii_case(&c.rule)
                        });
                        match same {
                            // A later step that says nothing of the severity or of a named fault
                            // takes neither back.
                            Some(p) => {
                                p.severity = c.severity.or(p.severity.take());
                                p.named_fault |= c.named_fault;
                            }
                            None => prev.citations.push(c),
                        }
                    }
                }
            }
        }
    }
    joined
}

/// The reading of a conversation so far.
pub(super) struct View {
    pub output: PieceOutput,
    /// The problems whose severity the citation changed ([`reply::rate_by_citation`]).
    pub rated_again: Vec<String>,
    pub known_unusable: Vec<Unusable>,
    pub stray: Vec<Unusable>,
    pub outcome: CheckOutcome,
    pub coverage: PieceCoverage,
    /// Unread piece files the room can serve again.
    pub unread_sendable: Vec<String>,
    pub citations: Vec<Citation>,
    /// Problem numbers an earlier step used that a later step used again at another place.
    pub clashes: Vec<Clash>,
    /// With the rule index on: each rule id to its file in the room (#787). Empty off.
    pub rule_files: BTreeMap<String, String>,
    /// The calls and addresses of the piece, when the run asks for them (#1776).
    pub lists: Option<PartLists>,
    /// [`Checklist::place_texts`].
    pub place_texts: bool,
}

impl View {
    fn needs_repair(&self) -> bool {
        self.problems_need_repair() || self.lists.as_ref().is_some_and(PartLists::needs_repair)
    }

    fn problems_need_repair(&self) -> bool {
        !self.known_unusable.is_empty() || self.output.problems_files == 0
    }

    /// Why the output of a conversation that ended well cannot be used, after its repair turn.
    fn unusable_reason(&self) -> Option<String> {
        if !self.known_unusable.is_empty() {
            let names: Vec<String> = self
                .known_unusable
                .iter()
                .map(|u| format!("{} {}", u.file, u.reason))
                .collect();
            return Some(format!(
                "the review wrote output that could not be used, even after one request to \
                 write it again: {}",
                names.join("; ")
            ));
        }
        (self.output.problems_files == 0).then(|| {
            "the review wrote no problems file, even after one request to write one".to_string()
        })
    }

    fn needs_rules_follow_up(&self) -> bool {
        !self.outcome.missing.is_empty() || !self.outcome.not_completed.is_empty()
    }
}

/// Read what the conversation has produced so far.
pub(super) fn interpret(
    room: &Room,
    not_served: &[NotServed],
    checklist: &Checklist,
    piece: &Piece,
    runs: &[AgentRun],
    code: Option<&Code<'_>>,
) -> View {
    let (mut outputs, _) = merged_outputs(runs);
    let lists = code.map(|code| {
        outputs.retain(|file, _| !entries::is_list_file(file));
        entries::read_steps(runs.iter().map(|r| &r.outputs), code)
    });
    let mut output =
        reply::parse_outputs_asked(&outputs, room.piece_files(), checklist.place_texts);
    let (known_unusable, stray): (Vec<Unusable>, Vec<Unusable>) =
        std::mem::take(&mut output.unusable)
            .into_iter()
            .partition(|u| is_known_output(&u.file));
    // A checklist file that is unusable now may have had a good version in an earlier step.
    let joined = merged_checklist(runs);
    let file = joined.clone().or_else(|| output.checklist.clone());
    output.checklist = file.clone();
    // A step that did not end `Finished` reviewed nothing: its reads are not evidence.
    let trace: Vec<super::super::ToolEvent> = runs
        .iter()
        .filter(|r| r.stop.is_finished())
        .flat_map(|r| r.trace.iter().cloned())
        .collect();
    let shown: Vec<String> = runs
        .iter()
        .filter(|r| r.stop.is_finished())
        .flat_map(|r| r.shown_in_full.iter().cloned())
        .collect();
    let outcome = checklist.check_with_shown(
        &file.clone().unwrap_or_default(),
        &output.problems,
        &trace,
        &room.piece_line_counts(),
        &shown,
    );
    let coverage = coverage_of(
        &piece.key,
        runs,
        &room.piece_line_counts(),
        not_served,
        room.context_files(),
        output.unread.as_deref(),
    );
    let unserved: HashSet<&str> = not_served.iter().map(|n| n.path.as_str()).collect();
    let unread_sendable: Vec<String> = coverage
        .still_unread
        .iter()
        .filter(|p| !unserved.contains(p.as_str()))
        .cloned()
        .collect();
    // A problem the agent cited, or named under a rule's `problems` answer, breaks that rule.
    let mut citations = outcome.valid_citations.clone();
    for answer in &outcome.effective {
        if let Effective::Problems(numbers) = &answer.state {
            for &n in numbers {
                let known = citations
                    .iter()
                    .any(|c| c.problem == n && c.rule.eq_ignore_ascii_case(&answer.rule));
                if !known {
                    citations.push(Citation {
                        problem: n,
                        rule: answer.rule.to_ascii_uppercase(),
                        severity: None,
                        named_fault: false,
                    });
                }
            }
        }
    }
    let rated_again = reply::rate_by_citation(&mut output.problems, &citations, checklist);
    reply::name_by_citation(&mut output.problems, &citations);
    View {
        output,
        rated_again,
        known_unusable,
        stray,
        outcome,
        coverage,
        unread_sendable,
        citations,
        clashes: number_clashes(runs),
        rule_files: if checklist.rule_index {
            checklist
                .rule_ids()
                .into_iter()
                .map(str::to_string)
                .zip(checklist.rule_file_paths())
                .collect()
        } else {
            BTreeMap::new()
        },
        lists,
        place_texts: checklist.place_texts,
    }
}

fn repair_message(view: &View) -> String {
    let mut text = String::from(
        "Some of your output files could not be used. Write each one again in full.\n",
    );
    if view.problems_need_repair() {
        text.push_str(&super::super::brief_text::repair_reminder());
        text.push_str(&super::super::place_texts::repair_line(view.place_texts));
    }
    for u in &view.known_unusable {
        let clashes: Vec<&Clash> = view.clashes.iter().filter(|c| c.file == u.file).collect();
        if clashes.is_empty() {
            text.push_str(&format!("- {} {}\n", u.file, u.reason));
            continue;
        }
        for c in clashes {
            let at = c
                .line
                .map_or_else(|| c.path.clone(), |l| format!("{}:{l}", c.path));
            text.push_str(&format!(
                "- {}: an earlier step used problem number {} at {at}; keep that problem as it \
                 was and renumber the new one, then write the file again in full.\n",
                u.file, c.n
            ));
        }
    }
    if view.output.problems_files == 0 {
        text.push_str(
            "- You wrote no problems file. Write _camerata/out/problems-1.json; if you found no \
             problem, it holds an empty list.\n",
        );
    }
    if let Some(lists) = view.lists.as_ref().filter(|l| l.needs_repair()) {
        for (file, why) in &lists.to_repair {
            text.push_str(&format!("- {file} {why}\n"));
        }
        if lists.files == 0 {
            text.push_str(
                "- You wrote no list of calls and addresses. Write \
                 _camerata/out/app-server-1.json; if this part has none, it holds an empty array.\n",
            );
        }
        text.push_str(super::super::brief_text::LISTS_REMINDER);
    }
    text
}

fn rules_message(view: &View) -> String {
    let mut text = String::from(
        "Your checklist answers are not complete. Write _camerata/out/checklist.json again with \
         your answers for the rules below (answers you gave before stay).\n",
    );
    if !view.outcome.missing.is_empty() {
        text.push_str(&format!(
            "These rules have no answer: {}.\n",
            view.outcome.missing.join(", ")
        ));
    }
    // With the rule index on (#787): the rules answered without opening their file, each named
    // with the file to read. Always empty with the index off, so that message is unchanged.
    let unread = &view.outcome.unread_rule_files;
    if !unread.is_empty() {
        text.push_str(&format!(
            "These rules were answered without reading their whole file, so the answer could \
             not be used: {}. Read each rule's file in full, then answer the rule again.\n",
            unread
                .iter()
                .map(|id| {
                    let path = view.rule_files.get(id).map_or("", String::as_str);
                    format!("{id} ({path})")
                })
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let other: Vec<&String> = view
        .outcome
        .not_completed
        .iter()
        .filter(|id| !unread.contains(id))
        .collect();
    if !other.is_empty() {
        text.push_str(&format!(
            "These rules have an answer that could not be accepted: {}. A `clean` answer needs up \
             to three places you read, each a file of this part and a line; a `not_a_problem_here` \
             answer needs its one place the same way; a `problems` answer needs the numbers of \
             problems you wrote, each also under `citations` with the rule and its `severity`.\n",
            other
                .iter()
                .map(|id| id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    text.push_str("Answer each rule `problems`, `clean`, `not_a_problem_here` (with its one place and one sentence of reason) or `not_applicable`, as before.");
    text
}

/// Record the turns of a run with the meter (and the health of the provider), unless the agent
/// already records its own turns and failures there (then each is counted once, by the agent).
pub(super) fn meter_turns(shared: &Shared<'_>, run: &AgentRun) {
    let Some(m) = shared.meter else { return };
    if shared.agent.meters_its_own_turns() {
        return;
    }
    for usage in &run.usage {
        m.record_stage(Stage::Finder, &response_of(shared.options, usage));
        // A turn the agent ran now (a stored piece is recorded as resumed, never here): the
        // provider's own answer, outside the run's journal.
        m.health().note_provider_answer();
    }
    if let AgentStop::Failed(why) = &run.stop {
        m.record_failed(Stage::Finder, &anyhow::anyhow!("{why}"));
    }
}

/// The usage of one turn in the shape the meter counts.
pub(super) fn response_of(
    options: &FinderOptions,
    usage: &super::super::TurnUsage,
) -> crate::llm::LlmResponse {
    // `TurnUsage::input_tokens` already holds the cache reads and writes (every transport
    // stores it so, as `LlmResponse` does); adding them again counted the cache twice.
    let input = usage.input_tokens;
    let cost = usage.cost_usd.or_else(|| {
        crate::llm::usage_cost_usd(
            &options.model,
            &crate::llm::CallUsage {
                input: Some(input),
                output: Some(usage.output_tokens),
                cache_read: usage.cache_read_input_tokens,
                cache_creation: usage.cache_creation_input_tokens,
                cache_creation_1h: None,
            },
            crate::llm::PriceBasis::realtime(),
        )
    });
    crate::llm::LlmResponse {
        text: String::new(),
        model: options.model.clone(),
        backend: options.backend.clone(),
        cost_usd: cost,
        input_tokens: Some(input),
        output_tokens: Some(usage.output_tokens),
        cache_read_input_tokens: usage.cache_read_input_tokens,
        cache_creation_input_tokens: usage.cache_creation_input_tokens,
        or_cache_discount: None,
        truncated: false,
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
    }
}

fn attempt(shared: &Shared<'_>, kind: &str, message: &str) -> AttemptRecord {
    let mut record = AttemptRecord::new(&shared.options.backend, &shared.options.model);
    record.error_type = Some(kind.to_string());
    record.message = camerata_llm::failure::scrub_message(
        message,
        camerata_llm::failure::MAX_RECORD_MESSAGE_CHARS,
    );
    record
}

fn pass_name(shared: &Shared<'_>, index: usize, what: &str) -> String {
    let base = format!("{AGENT_FINDER}, part {} of {}", index + 1, shared.n_pieces);
    if what.is_empty() {
        base
    } else {
        format!("{base} ({what})")
    }
}

/// The rules of the checklist that cover at least one of `files`.
fn rules_covering(shared: &Shared<'_>, checklist: &Checklist, files: &[String]) -> Vec<String> {
    let wanted: HashSet<&str> = files.iter().map(String::as_str).collect();
    let in_files: Vec<(String, String)> = shared
        .files
        .iter()
        .filter(|(p, _)| wanted.contains(p.as_str()))
        .cloned()
        .collect();
    checklist
        .rules
        .iter()
        .filter(|r| {
            shared
                .selected
                .iter()
                .find(|s| s.id.eq_ignore_ascii_case(&r.id))
                .is_some_and(|s| {
                    !crate::scan_routing::files_for_rule(
                        s,
                        shared.options.applies_to_routing,
                        &in_files,
                    )
                    .is_empty()
                })
        })
        .map(|r| r.id.clone())
        .collect()
}

pub(super) fn stop_class(stop: &AgentStop) -> FailureClass {
    match stop {
        AgentStop::Finished | AgentStop::TurnLimit(_) | AgentStop::Refused(_) => {
            FailureClass::Content
        }
        AgentStop::SpendLimit(_) => FailureClass::SpendLimit,
        // The run's own stop, met between two turns of a conversation, keeps its class: it is
        // not a content failure of the piece.
        AgentStop::Failed(why) if why.starts_with(super::super::api_agent::RUN_STOPPED_PREFIX) => {
            FailureClass::OutageStop
        }
        AgentStop::Failed(why)
            if why.starts_with(super::super::api_agent::CONTEXT_FULL_PREFIX)
                || why.starts_with(super::super::api_agent::WINDOW_FULL_PREFIX) =>
        {
            FailureClass::Content
        }
        AgentStop::Failed(why) => crate::ai_audit::classify_pass_error(&anyhow::anyhow!("{why}")),
    }
}

/// Whether a piece that ended on `stop` would end the same way if run again whole, so a resume
/// cuts it in two. A transient cause (a rate limit, an overload, a network failure, a credit,
/// spend-limit or outage stop) never splits: those run whole again.
pub(super) fn splits_on_resume(stop: &AgentStop) -> bool {
    use super::super::api_agent::{
        CONTEXT_FULL_PREFIX, CUT_OFF_TWICE_PREFIX, PIECE_CEILING_PREFIX, REPLY_TIMEOUT_PREFIX,
        REQUEST_TOO_LARGE_PREFIX, WINDOW_FULL_PREFIX,
    };
    match stop {
        AgentStop::TurnLimit(_) => true,
        AgentStop::SpendLimit(why) => why.starts_with(PIECE_CEILING_PREFIX),
        AgentStop::Failed(why) => [
            CUT_OFF_TWICE_PREFIX,
            CONTEXT_FULL_PREFIX,
            WINDOW_FULL_PREFIX,
            REQUEST_TOO_LARGE_PREFIX,
            REPLY_TIMEOUT_PREFIX,
        ]
        .iter()
        .any(|p| why.starts_with(p)),
        AgentStop::Finished | AgentStop::Refused(_) => false,
    }
}

pub(super) fn stop_reason(stop: &AgentStop) -> String {
    match stop {
        AgentStop::Finished => String::new(),
        AgentStop::TurnLimit(why) => format!("the review stopped at its turn limit: {why}"),
        AgentStop::SpendLimit(why) => format!("the review stopped at its spend limit: {why}"),
        AgentStop::Refused(why) => format!("the model refused to review this part: {why}"),
        AgentStop::Failed(why) => format!("the review failed: {why}"),
    }
}

/// Say in the refusal of a one-file part, its first failure, that the model had refused the file
/// before. `alone` when it was cut out of a larger part and so refused on its own.
pub(super) fn refused_again(failures: &mut [FailedPass], alone: bool) {
    let when = if alone {
        ", when it was already reviewed on its own"
    } else {
        ""
    };
    if let Some(failure) = failures.first_mut() {
        let reason = failure.reason.trim_end_matches('.');
        failure.reason =
            format!("{reason}. It had refused this file on an earlier attempt too{when}");
    }
}

/// The failure of a part with files its room could not serve. Every attempt at the part has it.
const FILES_NOT_SERVED: &str = "files not served";

/// Why a second attempt does not count as a reviewed part, and how many problems can be read of it.
/// `None` when it does count.
pub(super) fn not_reviewed(
    shared: &Shared<'_>,
    index: usize,
    piece: &Piece,
    room: &Room,
    not_served: &[NotServed],
    checklist: &Checklist,
    runs: &[AgentRun],
) -> Option<super::second_attempt::Unusable> {
    let every_attempt = pass_name(shared, index, FILES_NOT_SERVED);
    let report = report_of(
        shared,
        index,
        piece,
        room,
        not_served,
        checklist,
        runs.to_vec(),
    );
    let why: Vec<String> = report
        .failures
        .into_iter()
        .filter(|f| f.pass != every_attempt)
        .map(|f| f.reason)
        .collect();
    (!why.is_empty()).then(|| super::second_attempt::Unusable {
        why: why.join("; "),
        problems: report.problems.len(),
    })
}

/// Why the output of a finished conversation cannot be used: the reason for a second attempt.
pub(super) fn unusable_output(
    shared: &Shared<'_>,
    piece: &Piece,
    room: &Room,
    not_served: &[NotServed],
    checklist: &Checklist,
    runs: &[AgentRun],
) -> Option<super::second_attempt::Unusable> {
    let code = code_for(shared, piece);
    let view = interpret(room, not_served, checklist, piece, runs, code.as_ref());
    Some(super::second_attempt::Unusable {
        why: view.unusable_reason()?,
        problems: view.output.problems.len(),
    })
}

/// Read the finished conversation into the piece's report: the findings, the checks and every
/// failed part.
pub(super) fn report_of(
    shared: &Shared<'_>,
    index: usize,
    piece: &Piece,
    room: &Room,
    not_served: &[NotServed],
    checklist: &Checklist,
    runs: Vec<AgentRun>,
) -> PieceReport {
    let code = code_for(shared, piece);
    let view = interpret(room, not_served, checklist, piece, &runs, code.as_ref());
    let mut report = PieceReport {
        index,
        checklist_rules: checklist.rules.iter().map(|r| r.id.clone()).collect(),
        usage: runs.iter().flat_map(|r| r.usage.iter().cloned()).collect(),
        ..PieceReport::default()
    };
    for u in &view.stray {
        report
            .notes
            .push(format!("{}: the file {} {}", piece.key, u.file, u.reason));
    }
    for n in &view.output.notes {
        report.notes.push(format!("{}: {n}", piece.key));
    }
    // What the agent judged not a problem here: shown to the reviewer, never a client row.
    for n in &view.outcome.not_a_problem_notes {
        let at = n
            .place
            .line
            .map_or_else(|| n.place.path.clone(), |l| format!("{}:{l}", n.place.path));
        report
            .not_a_problem_lines
            .push(format!("{}: {} at {at}: {}", piece.key, n.rule, n.reason));
    }
    for n in &view.outcome.not_applicable_notes {
        report.not_a_problem_lines.push(format!(
            "{}: {} not applicable: {}",
            piece.key, n.rule, n.reason
        ));
    }
    // With the rule index on (#787): rule text the agent asked for and did not get is reported,
    // never passed over in silence.
    if !view.outcome.rule_files_not_given.is_empty() {
        report.notes.push(format!(
            "{}: the agent asked for rule text it did not get: {}. A rule file this part does not \
             have is a rule that is not on its checklist; no answer that needs a rule's text was \
             accepted without a whole read of its file.",
            piece.key,
            view.outcome.rule_files_not_given.join(", ")
        ));
    }
    if !view.rated_again.is_empty() {
        report.notes.push(format!(
            "{}: the severity changed once the agent had read the rule: {}",
            piece.key,
            view.rated_again.join(", ")
        ));
    }
    for file in rewritten_problem_files(&runs) {
        report.notes.push(format!(
            "{}: a later step wrote {file} again; the problems only the earlier version held were kept",
            piece.key
        ));
    }

    // The findings: whatever problems were usable, even when the piece failed.
    let adopted: HashSet<String> = checklist
        .rule_ids()
        .iter()
        .map(|r| r.to_ascii_uppercase())
        .collect();
    let cites = reply::citation_map(checklist, &view.citations, &view.output.problems);
    let (findings, proposed) = reply::to_findings(
        shared.repo,
        &piece.key,
        &view.output.problems,
        &cites,
        &adopted,
    );
    report.findings = super::rating::apply_agent_rating(findings, &view.output.problems);
    report.proposed = proposed;
    let mut with_problems: Vec<String> = view
        .citations
        .iter()
        .map(|c| c.rule.trim().to_ascii_uppercase())
        .collect();
    with_problems.sort();
    with_problems.dedup();
    report.rules_with_problems = with_problems;
    report.problems = view.output.problems.clone();
    report.leads = view.output.leads.clone();
    report.left_out.clone_from(&view.output.left_out);
    report.card = view.output.card.clone();
    report.effective = view.outcome.effective.clone();
    report.not_applicable = view
        .outcome
        .effective
        .iter()
        .filter(|e| matches!(e.state, Effective::NotApplicable))
        .map(|e| e.rule.clone())
        .collect();
    report.not_applicable_from_index = view.outcome.not_applicable_from_index.clone();
    report.rules_text_not_given = view.outcome.rules_text_not_given.clone();
    report.not_a_problem_here = view
        .outcome
        .effective
        .iter()
        .filter(|e| matches!(e.state, Effective::NotAProblemHere))
        .map(|e| e.rule.clone())
        .collect();

    // Failed parts.
    let stopped = runs.iter().find(|r| !r.stop.is_finished());
    let unserved_files: Vec<String> = view.coverage.not_served.keys().cloned().collect();
    let unread_files: Vec<String> = view.unread_sendable.clone();
    let unusable = view.unusable_reason();
    // The lists of a part that was not read whole hold what was read, and say so.
    report.app_server = view.lists.map(|mut lists| {
        if stopped.is_some() {
            lists.gaps.push("its review did not finish".to_string());
        } else if !view.coverage.still_unread.is_empty() {
            lists.gaps.push(format!(
                "{} of its files were not read in full",
                view.coverage.still_unread.len()
            ));
        }
        lists
    });
    let mut failures: Vec<FailedPass> = Vec::new();
    let mut partial: Vec<(String, String)> = Vec::new();
    if let Some(run) = stopped {
        report.refused = matches!(run.stop, AgentStop::Refused(_));
        report.split_on_resume = splits_on_resume(&run.stop);
        let kind = match run.stop {
            AgentStop::Refused(_) => "refused",
            AgentStop::TurnLimit(_) => "turn_limit",
            AgentStop::SpendLimit(_) => "spend_limit",
            _ => "failed",
        };
        // The main review died: the whole part is the failed part. A later step died (send
        // again, the repair or rules turn): only what that step was to cover is.
        let main_review_failed = runs.first().is_some_and(|r| !r.stop.is_finished());
        let files = if main_review_failed {
            piece.files.clone()
        } else {
            view.coverage.still_unread.clone()
        };
        failures.push(FailedPass {
            repo: shared.repo.to_string(),
            pass: pass_name(shared, index, ""),
            reason: stop_reason(&run.stop),
            files_not_reviewed: files.len(),
            class: stop_class(&run.stop),
            files,
            attempts: vec![attempt(shared, kind, &stop_reason(&run.stop))],
            scope_note: false,
        });
        let covered_by = if main_review_failed {
            piece.files.clone()
        } else {
            view.unread_sendable.clone()
        };
        for rule in rules_covering(shared, checklist, &covered_by) {
            partial.push((
                rule,
                "the review of this part did not finish and files of it were not reviewed"
                    .to_string(),
            ));
        }
        for rule in view
            .outcome
            .missing
            .iter()
            .chain(&view.outcome.not_completed)
        {
            partial.push((
                rule.clone(),
                "the review of this part did not finish before this rule was answered".to_string(),
            ));
        }
    } else {
        if let Some(why) = unusable {
            failures.push(content_failure(
                shared,
                index,
                OUTPUT_NOT_USABLE,
                why,
                piece.files.clone(),
            ));
        }
        if !unread_files.is_empty() {
            let mut failure = content_failure(
                shared,
                index,
                "files not reviewed",
                format!(
                    "{} file(s) of this part were not read in full and were not shown to the \
                     model in full either, so they were not reviewed: {}",
                    unread_files.len(),
                    unread_files.join(", ")
                ),
                unread_files.clone(),
            );
            failure.files_not_reviewed = unread_files.len();
            failures.push(failure);
            for rule in rules_covering(shared, checklist, &unread_files) {
                partial.push((
                    rule,
                    format!(
                        "{} file(s) of this part were not reviewed",
                        unread_files.len()
                    ),
                ));
            }
        }
        if !view.outcome.missing.is_empty() {
            failures.push(content_failure(
                shared,
                index,
                "rules not answered",
                format!(
                    "no answer was given for {} even after one request for it",
                    view.outcome.missing.join(", ")
                ),
                rules_files(shared, checklist, &view.outcome.missing, &piece.files),
            ));
            for rule in &view.outcome.missing {
                partial.push((rule.clone(), "no answer was given".to_string()));
            }
        }
        if !view.outcome.not_completed.is_empty() {
            failures.push(content_failure(
                shared,
                index,
                "rules not completed",
                format!(
                    "the answer for {} could not be accepted (a `clean` answer named no place \
                     that was read; a `problems` answer named no problem that exists)",
                    view.outcome.not_completed.join(", ")
                ),
                rules_files(shared, checklist, &view.outcome.not_completed, &piece.files),
            ));
            for rule in &view.outcome.not_completed {
                partial.push((rule.clone(), "the answer could not be accepted".to_string()));
            }
        }
    }
    if !unserved_files.is_empty() {
        let reasons: Vec<String> = view
            .coverage
            .not_served
            .iter()
            .map(|(p, why)| format!("{p} ({why})"))
            .collect();
        let mut failure = content_failure(
            shared,
            index,
            FILES_NOT_SERVED,
            format!(
                "the review room could not serve {} file(s) of this part: {}",
                unserved_files.len(),
                reasons.join("; ")
            ),
            unserved_files.clone(),
        );
        failure.files_not_reviewed = unserved_files.len();
        failures.push(failure);
        for rule in rules_covering(shared, checklist, &unserved_files) {
            partial.push((
                rule,
                "a file of this part could not be put in front of the review".to_string(),
            ));
        }
    }
    partial.sort();
    partial.dedup();
    report.partial_rules = partial
        .into_iter()
        .map(|(rule_id, reason)| PartialRule {
            unit: piece.unit.clone(),
            rule_id,
            reason,
        })
        .collect();
    report.failures = failures;
    report.coverage = Some(view.coverage);
    report.runs = runs;
    report
}

fn rules_files(
    shared: &Shared<'_>,
    checklist: &Checklist,
    rules: &[String],
    piece_files: &[String],
) -> Vec<String> {
    let wanted: HashSet<String> = rules.iter().map(|r| r.to_ascii_uppercase()).collect();
    let mut out: Vec<String> = Vec::new();
    for rule in checklist
        .rules
        .iter()
        .filter(|r| wanted.contains(&r.id.to_ascii_uppercase()))
    {
        let scope: Vec<(String, String)> = shared
            .files
            .iter()
            .filter(|(p, _)| piece_files.contains(p))
            .cloned()
            .collect();
        if let Some(s) = shared
            .selected
            .iter()
            .find(|s| s.id.eq_ignore_ascii_case(&rule.id))
        {
            for (p, _) in
                crate::scan_routing::files_for_rule(s, shared.options.applies_to_routing, &scope)
            {
                if !out.contains(p) {
                    out.push(p.clone());
                }
            }
        }
    }
    out.sort();
    out
}

/// A failed part on what the review wrote. `files` are the ones it leaves unfinished; their number
/// stays zero, because it counts the files that were not read (the caller sets it for those).
fn content_failure(
    shared: &Shared<'_>,
    index: usize,
    what: &str,
    reason: String,
    files: Vec<String>,
) -> FailedPass {
    FailedPass {
        repo: shared.repo.to_string(),
        pass: pass_name(shared, index, what),
        attempts: vec![attempt(shared, "content", &reason)],
        reason,
        files_not_reviewed: 0,
        class: FailureClass::Content,
        files,
        scope_note: false,
    }
}

/// A piece that could not even start (nothing was sent, nothing was paid).
pub(super) fn unstarted_report(
    shared: &Shared<'_>,
    index: usize,
    piece: &Piece,
    checklist: &Checklist,
    class: FailureClass,
    reason: String,
    attempts: Vec<AttemptRecord>,
) -> PieceReport {
    let mut report = PieceReport {
        index,
        checklist_rules: checklist.rules.iter().map(|r| r.id.clone()).collect(),
        ..PieceReport::default()
    };
    report.failures.push(FailedPass {
        repo: shared.repo.to_string(),
        pass: pass_name(shared, index, ""),
        reason,
        files_not_reviewed: piece.files.len(),
        class,
        files: piece.files.clone(),
        attempts,
        scope_note: false,
    });
    for rule in rules_covering(shared, checklist, &piece.files) {
        report.partial_rules.push(PartialRule {
            unit: piece.unit.clone(),
            rule_id: rule,
            reason: "this part was not reviewed".to_string(),
        });
    }
    // Nothing was reviewed: every file of the piece is on the record as not reviewed.
    let mut sorted = piece.files.clone();
    sorted.sort();
    report.coverage = Some(PieceCoverage {
        piece_key: piece.key.clone(),
        files: sorted
            .iter()
            .map(|p| (p.clone(), super::super::coverage::FileState::NotReviewed))
            .collect(),
        still_unread: sorted,
        ..PieceCoverage::default()
    });
    report
}

/// The failed part for a piece the spend limit (or an outage stop) did not admit.
pub(super) fn not_run_report(
    shared: &Shared<'_>,
    index: usize,
    piece: &Piece,
    checklist: &Checklist,
    outage: bool,
) -> PieceReport {
    let cause = shared
        .meter
        .map_or(crate::cost_cap::CAUSE_LIMIT_REACHED, |m| m.stop_cause());
    let reason = if outage {
        format!(
            "NOT RUN: the run stopped because {} before this part was reviewed. This inspection is incomplete.",
            shared.meter.map_or(crate::run_health::STOP_PHRASE_UNREACHABLE, |m| m.stop_phrase())
        )
    } else {
        format!("NOT RUN: {cause} before this part was reviewed. This inspection is incomplete.")
    };
    let class = if outage {
        FailureClass::OutageStop
    } else {
        FailureClass::SpendLimit
    };
    unstarted_report(shared, index, piece, checklist, class, reason, Vec::new())
}

/// Run the whole conversation of one piece with the agent: the first run, then the repair turn,
/// the send again turn and the missing rules turn, each at most once. `second` is true for the
/// attempt after a discarded one.
#[allow(clippy::too_many_arguments)]
pub(super) async fn converse(
    shared: &Shared<'_>,
    index: usize,
    piece: &Piece,
    room: &Room,
    not_served: &[NotServed],
    checklist: &Checklist,
    limits: &PieceLimits,
    second: bool,
) -> Result<Vec<AgentRun>, anyhow::Error> {
    let mut runs: Vec<AgentRun> = Vec::new();
    let mut label = format!("Finder, piece {} of {}", index + 1, shared.n_pieces);
    if second {
        label.push_str(SECOND_ATTEMPT);
    }
    let brief = super::scope::piece_brief(shared);
    let brief = super::super::place_texts::asked(brief, shared.options.text_per_place);
    let brief = super::super::brief_text::with_start_day(&brief, shared.options.start_day);
    let first = shared.run_shown(&label, room, &brief, limits).await?;
    meter_turns(shared, &first);
    runs.push(first);
    let (mut repaired, mut sent, mut asked) = (false, false, false);
    let code = code_for(shared, piece);
    // The newest conversation the agent holds: a successful follow-up releases the one it
    // continued from, so only this one is let go of when the piece ends.
    let mut live = runs[0].conversation.clone();
    loop {
        let last = runs.last().expect("one run");
        if !last.stop.is_finished() {
            break;
        }
        let view = interpret(room, not_served, checklist, piece, &runs, code.as_ref());
        let (turn, step) = if !repaired && view.needs_repair() {
            repaired = true;
            (FollowUp::text(repair_message(&view)), "repair turn")
        } else if !sent && !view.unread_sendable.is_empty() {
            sent = true;
            (
                FollowUp::with_files(SEND_AGAIN_MESSAGE, &view.unread_sendable),
                "unread files sent again",
            )
        } else if !asked && view.needs_rules_follow_up() {
            asked = true;
            (FollowUp::text(rules_message(&view)), "missing rules turn")
        } else {
            break;
        };
        let prior = runs.last().expect("one run").clone();
        let stage = format!("{label}, {step}");
        match shared
            .follow_up_shown(&stage, room, &prior, &turn, limits)
            .await
        {
            Ok(run) => {
                meter_turns(shared, &run);
                live = run.conversation.clone();
                runs.push(run);
            }
            // Nothing was sent: the step simply did not happen; its gaps stay disclosed.
            Err(e) => {
                if let Some(m) = shared.meter {
                    m.record_failed(Stage::Finder, &e);
                }
                runs.push(AgentRun::empty(AgentStop::Failed(e.to_string())));
                break;
            }
        }
    }
    shared.agent.release(&live);
    Ok(runs)
}
