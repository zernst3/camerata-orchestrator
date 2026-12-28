//! Where the planner of a full inspection asks what a run owes (#264). With no [`Scope`] every
//! file is owed, and each function here gives back exactly what a full inspection used before a
//! run could be scoped: the same files, keys, rooms and prompts.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::super::brief_text;
use super::super::reply::Lead;
use super::super::room::Serves;
use super::super::{AgentRun, Piece, ToolEvent, TurnUsage};
use super::joints::JointsReport;
use super::piece::{PieceReport, Shared};
use super::scoped::{PartRecord, RuleOutcome, RuleRecord};
use super::{line_usage, FinderExtras};
use crate::ai_audit::agent_finder::checklist::Effective;
use crate::checkpoint::AbsorbedLine;

/// The list of the chosen files the joints call is given.
const CHOSEN_PATH: &str = "_camerata/joints/chosen.md";

/// What the reviewer of a part is told when files were left out. It comes after the brief every
/// part gets, which stays as it is.
const PART_NOTE: &str = "This time only part of the repository is reviewed. The files of your part were chosen, most of them because they changed; other files were not chosen, and nobody reads them unless you do. You can open and search every file that `_camerata/context/tree.txt` lists. `_camerata/context/context-files.txt` names the ones linked to your part by an import in either direction, so look there first.

Follow what your part does into the files around it: a caller that expects something else than what your part gives now, a check another file relies on and your part does not do, a call from your part that does not fit what it calls. When your part and another file do not fit together, report the problem at the line in your part and name the other file and its line in `what`. A problem that lies in a file outside your part alone goes into `_camerata/out/leads.json`, as said above. Do not review the other files for their own sake.";

/// What the joints call is told when files were left out.
const JOINTS_NOTE: &str = "This time only part of the repository is reviewed: the parts hold only the files listed in `_camerata/joints/chosen.md`. You can open and search every other file, and nobody has read those. Look for what does not fit between the chosen files, and between a chosen file and one that was not chosen. Report a problem only at a line in a chosen file, and name the other file and its line in `what`.";

/// The files a run owes when it does not owe the whole repository.
#[derive(Debug, Clone)]
pub(super) struct Scope {
    chosen: BTreeSet<String>,
    /// Whether the repository has a file that was not chosen.
    leaves_files_out: bool,
    /// What sets the run's stored parts apart from those of any other run or commit.
    mark: String,
    /// The standard of each rule with options, set before this run: upper-cased rule id to option.
    standards: BTreeMap<String, String>,
}

impl Scope {
    /// `chosen` are paths of `tree`; `mark` identifies the run ([`super::scoped`] makes it).
    pub fn new(
        chosen: BTreeSet<String>,
        tree: &[(String, String)],
        mark: String,
        standards: BTreeMap<String, String>,
    ) -> Self {
        Self {
            leaves_files_out: tree.iter().any(|(path, _)| !chosen.contains(path)),
            chosen,
            mark,
            standards,
        }
    }
}

/// The files the run owes, out of the repository's.
pub(super) fn owed<'f>(
    files: &'f [(String, String)],
    scope: Option<&Scope>,
) -> Cow<'f, [(String, String)]> {
    match scope {
        Some(s) if s.leaves_files_out => files
            .iter()
            .filter(|(path, _)| s.chosen.contains(path))
            .cloned()
            .collect(),
        _ => Cow::Borrowed(files),
    }
}

/// The paths of [`owed`].
pub(super) fn owed_paths(shared: &Shared<'_>) -> Vec<String> {
    let paths = shared.files.iter().map(|(path, _)| path);
    match partial(shared) {
        Some(s) => paths.filter(|p| s.chosen.contains(*p)).cloned().collect(),
        None => paths.cloned().collect(),
    }
}

fn partial<'a>(shared: &Shared<'a>) -> Option<&'a Scope> {
    shared.scope.filter(|s| s.leaves_files_out)
}

/// Put the run's mark in front of every key, so no stored part of another run is replayed.
pub(super) fn mark_keys(pieces: &mut [Piece], scope: Option<&Scope>) {
    if let Some(s) = scope {
        for piece in pieces {
            piece.key = format!("{}|{}", s.mark, piece.key);
        }
    }
}

/// The key of the joints call. The cost of a resume reads its beginning, so the mark comes after.
pub(super) fn joints_key(digest: &str, scope: Option<&Scope>) -> String {
    match scope {
        Some(s) => format!("joints:{}|{digest}", s.mark),
        None => format!("joints:{digest}"),
    }
}

/// Which files outside a part its room serves.
pub(super) fn serves(shared: &Shared<'_>) -> Serves {
    match partial(shared) {
        Some(_) => Serves::EveryFile,
        None => Serves::Linked,
    }
}

/// The brief of a part.
pub(super) fn piece_brief(shared: &Shared<'_>) -> Cow<'static, str> {
    let options = shared.options;
    let brief = brief_text::piece_brief(options.app_server_lists, !options.left_out.is_empty());
    match partial(shared) {
        Some(_) => format!("{brief}\n\n{PART_NOTE}").into(),
        None => brief,
    }
}

/// The brief of the joints call.
pub(super) fn joints_brief(shared: &Shared<'_>, brief: String) -> String {
    match partial(shared) {
        Some(_) => format!("{brief}\n\n{JOINTS_NOTE}"),
        None => brief,
    }
}

/// The files the joints call is given beside the code, with the list of the chosen ones.
pub(super) fn with_chosen_list(
    shared: &Shared<'_>,
    mut files: Vec<(String, String)>,
) -> Vec<(String, String)> {
    if partial(shared).is_some() {
        let mut list = String::from("# Chosen files\n\n");
        for path in owed_paths(shared) {
            list.push_str(&format!("- {path}\n"));
        }
        files.push((CHOSEN_PATH.to_string(), list));
    }
    files
}

/// Take the leads about files nobody chose off the reports, numbered from 1.
pub(super) fn take_leads_outside(reports: &mut [PieceReport], scope: Option<&Scope>) -> Vec<Lead> {
    let Some(s) = scope.filter(|s| s.leaves_files_out) else {
        return Vec::new();
    };
    let mut outside = Vec::new();
    for report in reports {
        let (mine, other) = std::mem::take(&mut report.leads)
            .into_iter()
            .partition(|lead| s.chosen.contains(lead.path.trim_start_matches("./")));
        report.leads = mine;
        outside.extend::<Vec<Lead>>(other);
    }
    for (n, lead) in (1u32..).zip(&mut outside) {
        lead.n = n;
    }
    outside
}

/// The standards the rules with options are held against, or `None` to take them from the way
/// most places follow, which only a run that owes every file can tell.
pub(super) fn given_standards(scope: Option<&Scope>) -> Option<&BTreeMap<String, String>> {
    scope
        .filter(|s| s.leaves_files_out || !s.standards.is_empty())
        .map(|s| &s.standards)
}

/// A conversation about a part whose output isn't used: it was discarded, or a second attempt that
/// came to nothing. Its cost was paid all the same.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct OtherAttempt {
    opened: Vec<String>,
    usage: Vec<TurnUsage>,
    /// Whether an earlier start of the run paid for it.
    #[serde(skip)]
    resumed: bool,
}

impl OtherAttempt {
    /// `None` in a full inspection, which keeps no record of its parts, and for a conversation
    /// that never began.
    pub(super) fn of(scope: Option<&Scope>, runs: &[AgentRun]) -> Option<Self> {
        scope.filter(|_| !runs.is_empty()).map(|_| Self {
            opened: opened_in(runs),
            usage: runs.iter().flat_map(|r| r.usage.iter().cloned()).collect(),
            resumed: false,
        })
    }

    /// The attempt of a stored line, paid for before.
    fn of_line(line: &AbsorbedLine) -> Self {
        Self {
            opened: serde_json::from_str(&line.text).unwrap_or_default(),
            usage: vec![line_usage(line)],
            resumed: true,
        }
    }

    /// One that was stored with the part that replaced it.
    pub(super) fn paid_before(self) -> Self {
        Self {
            resumed: true,
            ..self
        }
    }

    fn record(self, key: &str) -> PartRecord {
        PartRecord {
            key: key.to_string(),
            files: Vec::new(),
            opened: self.opened,
            resumed: self.resumed,
            finished: false,
            usage: self.usage,
            rules: Vec::new(),
        }
    }
}

/// What the attempts before this start of the run, in their marker lines, add to the record.
pub(super) fn earlier_attempts<'l>(
    scope: Option<&Scope>,
    lines: impl Iterator<Item = &'l AbsorbedLine>,
) -> Vec<OtherAttempt> {
    match scope {
        Some(_) => lines.map(OtherAttempt::of_line).collect(),
        None => Vec::new(),
    }
}

/// Every file of the repository the reviewer opened in one conversation, by path.
pub(super) fn opened_in(runs: &[AgentRun]) -> Vec<String> {
    let opened = runs.iter().flat_map(|run| &run.trace).filter_map(|event| {
        let ToolEvent::Read {
            path,
            lines_returned: 1..,
            ..
        } = event
        else {
            return None;
        };
        let path = path.trim_start_matches("./");
        (!path.starts_with("_camerata/")).then(|| path.to_string())
    });
    opened.collect::<BTreeSet<_>>().into_iter().collect()
}

/// Keep the joints conversations whose output isn't used.
pub(super) fn record_unused_joints(
    extras: &mut FinderExtras,
    key: &str,
    unused: Option<OtherAttempt>,
) {
    extras.parts.extend(unused.map(|other| other.record(key)));
}

/// Keep what the joints call used.
pub(super) fn record_joints(
    extras: &mut FinderExtras,
    key: &str,
    report: &JointsReport,
    scope: Option<&Scope>,
) {
    if scope.is_some() {
        extras.parts.push(PartRecord {
            key: key.to_string(),
            files: Vec::new(),
            opened: opened_in(&report.runs),
            resumed: report.replayed,
            finished: report.failures.is_empty(),
            usage: report.usage.clone(),
            rules: Vec::new(),
        });
    }
}

/// What each part used and how it answered its rules. A part that was cut in halves was paid for
/// before: `cut` are its stored lines. Call it before the reports' failures are taken.
pub(super) fn part_records(
    reports: &[PieceReport],
    cut: &[AbsorbedLine],
    scope: Option<&Scope>,
) -> Vec<PartRecord> {
    if scope.is_none() {
        return Vec::new();
    }
    let cut = cut
        .iter()
        .map(|line| OtherAttempt::of_line(line).record(&line.key));
    let parts = reports.iter().flat_map(|r| {
        let covered = r.coverage.as_ref();
        let key = covered.map(|c| c.piece_key.clone()).unwrap_or_default();
        let unused = r.other_attempts.iter().map(|o| o.clone().record(&key));
        let mut records: Vec<PartRecord> = unused.collect();
        records.push(PartRecord {
            key,
            files: covered
                .map(|c| c.files.keys().cloned().collect())
                .unwrap_or_default(),
            opened: opened_in(&r.runs),
            resumed: r.replayed,
            finished: r.failures.is_empty(),
            usage: r.usage.clone(),
            rules: rules_of(r),
        });
        records
    });
    cut.chain(parts).collect()
}

/// The text of the line that is stored for a part that is run in halves next time. A full
/// inspection keeps one word. A run over chosen files keeps what the part opened, because its
/// conversation is not stored. The line replaces `before`, the one of the attempts that ended the
/// same way, so it keeps what those opened too.
pub(super) fn cut_text(
    shared: &Shared<'_>,
    report: &PieceReport,
    before: Option<&AbsorbedLine>,
    word: &str,
) -> String {
    let opened = shared.scope.map(|_| {
        let before = before.map(OtherAttempt::of_line).unwrap_or_default();
        let mut opened: BTreeSet<String> = before.opened.into_iter().collect();
        opened.extend(opened_in(&report.runs));
        opened
    });
    let text = opened.and_then(|paths| serde_json::to_string(&paths).ok());
    text.unwrap_or_else(|| word.to_string())
}

/// Every rule of the part's checklist with how it ended.
fn rules_of(report: &PieceReport) -> Vec<RuleRecord> {
    let outcome = |rule: &str| {
        let answer = report
            .effective
            .iter()
            .find(|a| a.rule.eq_ignore_ascii_case(rule));
        match answer.map(|a| &a.state) {
            Some(Effective::Problems(_)) => RuleOutcome::Problems,
            Some(Effective::Clean(_)) => RuleOutcome::Clean,
            Some(Effective::NotApplicable) => RuleOutcome::NotApplicable,
            Some(Effective::NotAProblemHere) => RuleOutcome::NotAProblemHere,
            Some(Effective::NotCompleted(_)) | None => RuleOutcome::Open,
        }
    };
    report
        .checklist_rules
        .iter()
        .map(|rule| RuleRecord {
            rule_id: rule.clone(),
            outcome: outcome(rule),
        })
        .collect()
}
