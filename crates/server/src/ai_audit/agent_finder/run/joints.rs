//! The joints call (design section 1): one more agent call for a repository that was split into
//! two or more pieces. It gets every piece's card, every lead and the list of problems already
//! reported, and reviews only what shows across the parts. Code checks that every lead is answered
//! in one of two ways; a lead with no answer becomes a problem needing a decision, so a lead is
//! never dropped in silence.

use std::collections::{BTreeMap, HashSet};

use sha2::{Digest, Sha256};

use super::super::brief_text::{with_start_day, JOINTS_BRIEF, NOT_SHOWN};
use super::super::place_texts;
use super::super::reply::{self, Lead, Problem};
use super::super::room::Room;
use super::super::{AgentRun, AgentStop, FollowUp, Piece, PieceLimits};
use super::piece::{
    is_problems_file, merged_outputs, meter_turns, PieceReport, Shared, SECOND_ATTEMPT,
};
use super::second_attempt::Unusable;
use crate::ai_audit::{AttemptRecord, FailedPass, FailureClass};
use crate::onboard::{Finding, ProposedRule};
use crate::stage_telemetry::Stage;

const CARDS_PATH: &str = "_camerata/joints/cards.md";
const LEADS_PATH: &str = "_camerata/joints/leads.md";
const PROBLEMS_PATH: &str = "_camerata/joints/problems.md";

/// What the joints agent is given, numbered across the pieces.
#[derive(Debug, Clone)]
pub(super) struct JointsInput {
    pub cards_md: String,
    pub leads_md: String,
    pub problems_md: String,
    /// Every lead with its number across the pieces.
    pub leads: Vec<Lead>,
    /// Every reported problem with its number across the pieces, and its file.
    pub problems: Vec<(u32, String)>,
    /// The highest problem number already used.
    pub max_problem: u32,
    /// The first and last line of every reported problem, by its number across the pieces.
    pub ranges: BTreeMap<u32, (usize, usize)>,
}

impl JointsInput {
    /// A digest of everything the agent is given, so a stored joints conversation is replayed
    /// only for the same input.
    pub fn digest(&self) -> String {
        let mut h = Sha256::new();
        for text in [&self.cards_md, &self.leads_md, &self.problems_md] {
            h.update((text.len() as u64).to_le_bytes());
            h.update(text.as_bytes());
        }
        h.finalize()
            .iter()
            .take(6)
            .map(|b| format!("{b:02x}"))
            .collect()
    }
}

/// Number the problems and the leads of all pieces from 1, in piece order, and write the three
/// files the joints agent reads.
pub(super) fn gather(reports: &[PieceReport]) -> JointsInput {
    let mut problems: Vec<(u32, String)> = Vec::new();
    let mut problems_md = String::from("# Problems already reported\n\n");
    let mut leads: Vec<Lead> = Vec::new();
    let mut leads_md = String::from("# Leads\n\n");
    let mut cards_md = String::from("# Cards\n");
    let mut ranges: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
    let mut next_problem = 1u32;
    let mut next_lead = 1u32;
    for report in reports {
        for (i, p) in report.problems.iter().enumerate() {
            let rule = report
                .findings
                .get(i)
                .map_or_else(|| p.label.clone(), |f| f.rule_id.clone());
            problems_md.push_str(&format!(
                "{next_problem}. {rule} at {}:{} - {}\n",
                p.path, p.line, p.title
            ));
            problems.push((next_problem, p.path.clone()));
            ranges.insert(
                next_problem,
                (p.line, p.end_line.unwrap_or(p.line).max(p.line)),
            );
            next_problem += 1;
        }
        for lead in &report.leads {
            leads_md.push_str(&format!(
                "{next_lead}. {}:{} - {} (from part {})\n",
                lead.path,
                lead.line,
                lead.what,
                report.index + 1
            ));
            leads.push(Lead {
                n: next_lead,
                ..lead.clone()
            });
            next_lead += 1;
        }
        cards_md.push_str(&format!("\n## Part {}\n", report.index + 1));
        cards_md.push_str(report.card.as_deref().unwrap_or("This part wrote no card."));
        cards_md.push('\n');
    }
    JointsInput {
        cards_md,
        leads_md,
        problems_md,
        leads,
        problems,
        max_problem: next_problem - 1,
        ranges,
    }
}

/// What the joints call produced.
#[derive(Debug, Default)]
pub(super) struct JointsReport {
    pub findings: Vec<Finding>,
    pub proposed: Vec<ProposedRule>,
    /// The problems needing a decision made from leads nothing settled.
    pub unresolved: Vec<Finding>,
    /// The joints agent's own problems, in the order of `findings`.
    pub problems: Vec<Problem>,
    pub failures: Vec<FailedPass>,
    pub notes: Vec<String>,
    pub runs: Vec<AgentRun>,
    pub replayed: bool,
    pub usage: Vec<super::super::TurnUsage>,
    /// The places the agent looked at and did not list ([`super::super::place_texts`]).
    pub left_out: Vec<super::super::place_texts::LeftOutPlace>,
}

/// The problem a lead nothing settled becomes: a problem needing a decision, at the lead's place.
fn lead_finding(repo: &str, lead: &Lead, files: &BTreeMap<&str, Vec<&str>>) -> Finding {
    let text = files
        .get(lead.path.as_str())
        .and_then(|lines| lead.line.checked_sub(1).and_then(|i| lines.get(i)))
        .map(|l| l.trim().to_string())
        .unwrap_or_default();
    let mut finding = Finding {
        repo: repo.to_string(),
        path: lead.path.clone(),
        line: lead.line,
        rule_id: crate::ai_audit::OPEN_QUESTION_RULE.to_string(),
        severity: lead
            .severity
            .as_deref()
            .filter(|s| ["critical", "high", "medium", "low"].contains(s))
            .unwrap_or("medium")
            .to_string(),
        // The stand-in for a line that could not be read stays the same words: the snippet is part
        // of what a decision is stored by.
        snippet: if text.is_empty() {
            super::super::unsettled::NO_LINE_SNIPPET.to_string()
        } else {
            text
        },
        detail: super::super::unsettled::detail_of(&lead.what),
        needs_review: true,
        located: !text_is_empty(files, lead),
        ..Finding::default()
    };
    crate::onboard::redact::redact_finding(&mut finding);
    finding
}

fn text_is_empty(files: &BTreeMap<&str, Vec<&str>>, lead: &Lead) -> bool {
    files
        .get(lead.path.as_str())
        .and_then(|lines| lead.line.checked_sub(1).and_then(|i| lines.get(i)))
        .is_none()
}

/// Turn the leads into problems needing a decision (`numbers`) and return them.
pub(super) fn unresolved_findings(
    repo: &str,
    leads: &[Lead],
    numbers: &[u32],
    files: &[(String, String)],
) -> Vec<Finding> {
    // A lead's line is cut from a file redacted as a whole, even when the operator switched model
    // redaction off and `files` is raw (#856 story 3).
    let shown = crate::onboard::redact::model_files_for_display(files);
    let by_path: BTreeMap<&str, Vec<&str>> = shown
        .iter()
        .map(|(p, t)| (p.as_str(), t.lines().collect()))
        .collect();
    leads
        .iter()
        .filter(|l| numbers.contains(&l.n))
        .map(|l| lead_finding(repo, l, &by_path))
        .collect()
}

/// Why the output of a joints call cannot be used, and how many problems can be read of it: the
/// reason for a second attempt, or why a second one does not count either.
pub(super) fn unusable_output(
    shared: &Shared<'_>,
    input: &JointsInput,
    runs: &[AgentRun],
    adopted: &HashSet<String>,
) -> Option<Unusable> {
    let report = report_of(shared, input, runs.to_vec(), adopted);
    let why: Vec<String> = report.failures.into_iter().map(|f| f.reason).collect();
    (!why.is_empty()).then(|| Unusable {
        why: why.join("; "),
        problems: report.problems.len(),
    })
}

/// Read the joints agent's output into problems, lead outcomes and failures.
#[allow(clippy::too_many_lines)]
pub(super) fn report_of(
    shared: &Shared<'_>,
    input: &JointsInput,
    runs: Vec<AgentRun>,
    adopted: &HashSet<String>,
) -> JointsReport {
    let repo = shared.repo;
    let all_files = super::scope::owed_paths(shared);
    let (outputs, _) = merged_outputs(&runs);
    let mut out = reply::parse_outputs_asked(&outputs, &all_files, shared.options.text_per_place);
    let mut report = JointsReport {
        usage: runs.iter().flat_map(|r| r.usage.iter().cloned()).collect(),
        ..JointsReport::default()
    };
    let mut failures: Vec<FailedPass> = Vec::new();
    let mut fail = |what: String, class: FailureClass| {
        let mut record = AttemptRecord::new(&shared.options.backend, &shared.options.model);
        record.error_type = Some("joints".to_string());
        record.message = camerata_llm::failure::scrub_message(
            &what,
            camerata_llm::failure::MAX_RECORD_MESSAGE_CHARS,
        );
        failures.push(FailedPass {
            repo: repo.to_string(),
            pass: "agent finder, joints between parts".to_string(),
            reason: what,
            files_not_reviewed: 0,
            class,
            files: Vec::new(),
            attempts: vec![record],
            scope_note: false,
        });
    };
    if let Some(run) = runs.iter().find(|r| !r.stop.is_finished()) {
        let why = match &run.stop {
            AgentStop::TurnLimit(t) => format!("the joints review stopped at its turn limit: {t}"),
            AgentStop::SpendLimit(t) => {
                format!("the joints review stopped at its spend limit: {t}")
            }
            AgentStop::Refused(t) => format!("the model refused the joints review: {t}"),
            AgentStop::Failed(t) => format!("the joints review failed: {t}"),
            AgentStop::Finished => String::new(),
        };
        let class = match &run.stop {
            AgentStop::SpendLimit(_) => FailureClass::SpendLimit,
            AgentStop::Failed(t) => crate::ai_audit::classify_pass_error(&anyhow::anyhow!("{t}")),
            _ => FailureClass::Content,
        };
        fail(why, class);
    }
    for n in &out.notes {
        report.notes.push(format!("joints: {n}"));
    }
    let (known, stray): (Vec<_>, Vec<_>) = std::mem::take(&mut out.unusable)
        .into_iter()
        .partition(is_known_file);
    for u in &stray {
        report
            .notes
            .push(format!("joints: the file {} {}", u.file, u.reason));
    }
    if !known.is_empty() {
        let names: Vec<String> = known
            .iter()
            .map(|u| format!("{} {}", u.file, u.reason))
            .collect();
        fail(
            format!(
                "the joints review wrote output that could not be used: {}",
                names.join("; ")
            ),
            FailureClass::Content,
        );
    }

    // The joints agent's own problems. Numbers it gave that collide with a reported problem are
    // moved above the highest number in use.
    let mut taken: HashSet<u32> = input.problems.iter().map(|(n, _)| *n).collect();
    let mut highest = input.max_problem;
    let mut renumbered: BTreeMap<u32, u32> = BTreeMap::new();
    let mut problems: Vec<Problem> = Vec::new();
    for mut p in std::mem::take(&mut out.problems) {
        let original = p.n;
        if taken.contains(&p.n) {
            loop {
                highest += 1;
                if !taken.contains(&highest) {
                    break;
                }
            }
            p.n = highest;
        }
        taken.insert(p.n);
        renumbered.insert(original, p.n);
        problems.push(p);
    }
    let mut numbers: Vec<(u32, String)> = input.problems.clone();
    numbers.extend(problems.iter().map(|p| (p.n, p.path.clone())));
    let mut ranges = input.ranges.clone();
    for p in &problems {
        ranges.insert(p.n, (p.line, p.end_line.unwrap_or(p.line).max(p.line)));
    }

    // Problems the joints agent put in files outside the repository are leads again.
    let mut leads = input.leads.clone();
    let first_new = leads.iter().map(|l| l.n).max().unwrap_or(0) + 1;
    let extra_leads: Vec<Lead> = std::mem::take(&mut out.leads)
        .into_iter()
        .zip(first_new..)
        .map(|(l, n)| Lead { n, ..l })
        .collect();
    leads.extend(extra_leads.iter().cloned());

    let answers_text = out.leads_answers.take().map(|t| {
        // An answer that names a problem by the joints agent's own number is read by the number
        // the problem now has.
        match serde_json::from_str::<serde_json::Value>(&t) {
            Ok(mut v) => {
                let items = if v.is_array() {
                    v.as_array_mut()
                } else {
                    v.get_mut("answers")
                        .and_then(serde_json::Value::as_array_mut)
                };
                if let Some(items) = items {
                    for item in items {
                        if let Some(n) = item
                            .get("new_problem")
                            .and_then(serde_json::Value::as_u64)
                            .and_then(|n| u32::try_from(n).ok())
                        {
                            if let Some(now) = renumbered.get(&n) {
                                item["new_problem"] = serde_json::json!(now);
                            }
                        }
                    }
                }
                v.to_string()
            }
            Err(_) => t,
        }
    });
    let answers = reply::parse_leads_answers(answers_text.as_deref(), &leads, &numbers);
    let mut unresolved: Vec<u32> = answers.unresolved();
    unresolved.retain(|n| *n != 0);
    // A lead answered "covered by problem n" is noted for the operator, and the line must lie
    // within the covering problem's range, not only in its file. A line outside it is not
    // settled: it becomes a problem needing a decision.
    for answer in &answers.answered {
        let reply::LeadOutcome::CoveredBy(p) = answer.outcome else {
            continue;
        };
        let Some(lead) = leads.iter().find(|l| l.n == answer.lead) else {
            continue;
        };
        let inside = lead.line == 0
            || ranges
                .get(&p)
                .is_none_or(|(from, to)| (*from..=*to).contains(&lead.line));
        if inside {
            report.notes.push(format!(
                "joints: the lead at {}:{} was covered by problem {p}",
                lead.path, lead.line
            ));
        } else {
            report.notes.push(format!(
                "joints: the lead at {}:{} was said to be covered by problem {p}, but its line is outside the lines of that problem, so it needs a decision",
                lead.path, lead.line
            ));
            unresolved.push(lead.n);
        }
    }
    unresolved.sort_unstable();
    unresolved.dedup();
    if let Some(why) = &answers.unusable {
        fail(
            format!("the joints review's answers to the leads could not be used: leads-answers.json {why}"),
            FailureClass::Content,
        );
    }
    // A call that wrote no list of problems is no answer, whatever else it wrote.
    let ended_well = runs.iter().all(|r| r.stop.is_finished());
    if ended_well && out.problems_files == 0 && known.is_empty() && answers.unusable.is_none() {
        fail(
            "the joints review wrote no problems file, even after one request to write one"
                .to_string(),
            FailureClass::Content,
        );
    }
    // A call that failed or wrote nothing answers no lead, and no lead is dropped.
    report.unresolved = unresolved_findings(repo, &leads, &unresolved, shared.files);

    let cites = BTreeMap::new();
    let (findings, proposed) = reply::to_findings(repo, "joints", &problems, &cites, adopted);
    report.findings = super::rating::apply_agent_rating(findings, &problems);
    report.proposed = proposed;
    report.problems = problems;
    report.left_out = out.left_out;
    report.failures = failures;
    report.runs = runs;
    report
}

/// Run the joints call for a repository with two or more pieces. `second` is true for the attempt
/// after a discarded one.
pub(super) async fn run_joints(
    shared: &Shared<'_>,
    input: &JointsInput,
    second: bool,
) -> Result<Vec<AgentRun>, anyhow::Error> {
    let all_files = super::scope::owed_paths(shared);
    let piece = Piece {
        key: "joints".to_string(),
        unit: shared.repo.to_string(),
        files: all_files.clone(),
    };
    let built = Room::build_serving(
        &piece,
        shared.files,
        "No checklist applies to this call.\n",
        super::scope::serves(shared),
        None,
    );
    let room = built
        .room
        .with_left_out(&shared.options.left_out)
        .with_extra_files(&super::scope::with_chosen_list(
            shared,
            vec![
                (CARDS_PATH.to_string(), input.cards_md.clone()),
                (LEADS_PATH.to_string(), input.leads_md.clone()),
                (PROBLEMS_PATH.to_string(), input.problems_md.clone()),
            ],
        ))
        .map_err(|e| anyhow::anyhow!("the joints room could not be built: {e}"))?;
    let limits = PieceLimits::for_piece(all_files.len(), 1.5);
    let numbering = if input.max_problem == 0 {
        "No problem was reported by the parts. Number your own problems from 1.".to_string()
    } else {
        format!(
            "The problems already reported are numbered 1 to {}. Number your own problems from {} upward.",
            input.max_problem,
            input.max_problem + 1
        )
    };
    let mut brief = format!(
        "{JOINTS_BRIEF}\n\nThe cards are in {CARDS_PATH}, the leads in {LEADS_PATH} and the problems already reported in {PROBLEMS_PATH}. {numbering}"
    );
    if !shared.options.left_out.is_empty() {
        brief.push_str("\n\n");
        brief.push_str(NOT_SHOWN);
    }
    let brief = super::scope::joints_brief(shared, brief);
    let brief = place_texts::asked(brief.into(), shared.options.text_per_place);
    let brief = with_start_day(&brief, shared.options.start_day);
    let stage = format!(
        "Finder, joints between the pieces{}",
        if second { SECOND_ATTEMPT } else { "" }
    );
    let first = shared.run_shown(&stage, &room, &brief, &limits).await?;
    meter_turns(shared, &first);
    let mut runs = vec![first];
    // One repair turn for an output that could not be used, as the parts get. What is
    // still unusable after it is the caller's reason for a second attempt.
    let unusable = known_unusable(&runs, &all_files);
    if runs[0].stop.is_finished() && !unusable.is_empty() {
        let turn = FollowUp::text(repair_message(&unusable, shared.options.text_per_place));
        let prior = runs[0].clone();
        match shared
            .follow_up_shown(
                &format!("{stage}, repair turn"),
                &room,
                &prior,
                &turn,
                &limits,
            )
            .await
        {
            Ok(run) => {
                meter_turns(shared, &run);
                runs.push(run);
            }
            Err(e) => {
                if let Some(m) = shared.meter {
                    m.record_failed(Stage::Finder, &e);
                }
                runs.push(AgentRun::empty(AgentStop::Failed(e.to_string())));
            }
        }
    }
    if let Some(last) = runs.last() {
        shared.agent.release(&last.conversation);
    }
    Ok(runs)
}

/// The output files the joints call is to write that are not there or that the reader refuses.
fn known_unusable(runs: &[AgentRun], all_files: &[String]) -> Vec<reply::Unusable> {
    let (outputs, joined_files) = merged_outputs(runs);
    let out = reply::parse_outputs_joined(&outputs, all_files, &joined_files);
    let leads = reply::parse_leads_answers(out.leads_answers.as_deref(), &[], &[]).unusable;
    let mut unusable: Vec<reply::Unusable> =
        out.unusable.into_iter().filter(is_known_file).collect();
    unusable.extend(leads.map(|reason| reply::Unusable {
        file: format!("{}leads-answers.json", super::super::room::OUT_DIR),
        reason,
    }));
    if out.problems_files == 0 {
        unusable.push(reply::Unusable {
            file: format!("{}problems-1.json", super::super::room::OUT_DIR),
            reason: "was not written. If you found no problem, it holds an empty list".to_string(),
        });
    }
    unusable
}

fn is_known_file(u: &reply::Unusable) -> bool {
    let name = u
        .file
        .strip_prefix(super::super::room::OUT_DIR)
        .unwrap_or(&u.file);
    is_problems_file(name) || name == "leads-answers.json"
}

fn repair_message(unusable: &[reply::Unusable], place_texts: bool) -> String {
    let mut text = String::from(
        "Some of your output files could not be used. Write each one again in full.\n",
    );
    text.push_str(&super::super::brief_text::repair_reminder());
    text.push_str(&super::super::place_texts::repair_line(place_texts));
    for u in unusable {
        text.push_str(&format!("- {} {}\n", u.file, u.reason));
    }
    text
}
