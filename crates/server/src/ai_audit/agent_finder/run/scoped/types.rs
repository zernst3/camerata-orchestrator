//! The request and the result of a run over chosen files.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use camerata_api_types::audit::RuleConvention;

use super::super::super::coverage::PieceCoverage;
use super::super::super::TurnUsage;
use super::super::{FinderSetup, PartialRule};
use crate::ai_audit::{FailedPass, UsageMeter};
use crate::feature_flags::FeatureFlags;
use crate::onboard::{Finding, ProposedRule};
use crate::reinspection::changed::tree::{Tree, TreeRefused};
use crate::reinspection::changed::{ChosenFile, Reason};
use crate::reinspection::earlier::CommitId;
use crate::scan_ledger::StageSample;
use crate::scan_routing::AuditRule;

/// The id of the caller's own record: the inspection or the fix the run is for.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CallerId(pub String);

impl std::fmt::Display for CallerId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a run is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CallerKind {
    /// The inspection of the changed code, for example each month.
    ChangedCode,
    /// The inspection after the fixes of an earlier one (#394).
    AfterFixes,
    /// The check of one fix on its branch (#406).
    FixCheck,
}

impl CallerKind {
    /// Its name in the key of a stored part.
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::ChangedCode => "changed",
            Self::AfterFixes => "after-fixes",
            Self::FixCheck => "fix-check",
        }
    }
}

/// Who called: two callers never replay each other's stored parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub kind: CallerKind,
    pub id: CallerId,
}

/// The rules of the run. The caller picks them: the current library for changed code, the one of
/// the first inspection after the fixes.
#[derive(Clone)]
pub struct Rules<'a> {
    pub rules: &'a [AuditRule],
    pub corpus: &'a camerata_rules::RuleSet,
    /// The library and its version, for the record. A resume compares the rules' own texts too.
    pub library: String,
    /// The project's option of each rule with options: upper-cased rule id to option id.
    pub chosen_options: HashMap<String, String>,
    /// The standard the code follows for each rule with options, from the earlier inspection:
    /// upper-cased rule id to option id. A few changed files cannot tell it.
    pub standards: BTreeMap<String, String>,
}

/// The id a caller gives its question.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct QuestionId(pub String);

impl std::fmt::Display for QuestionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether a problem found earlier is still in the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub id: QuestionId,
    pub rule_id: String,
    /// What was found, in a sentence.
    pub problem: String,
    /// Where the place is in the tree of this run. It need not be in a chosen file.
    pub path: String,
    pub line: usize,
    /// The code as it was quoted when the problem was found.
    pub code: String,
}

/// Everything a run needs.
pub struct ScopedRequest<'a> {
    pub flags: &'a FeatureFlags,
    pub repo: &'a str,
    pub tree: Tree,
    pub chosen: &'a [ChosenFile],
    pub rules: Rules<'a>,
    pub questions: &'a [Question],
    pub llm: &'a dyn crate::llm::LlmPort,
    pub backend: &'a crate::llm::BackendResolution,
    /// The caller's meter, which holds the spending limit and the finder's settings. What the run
    /// uses is counted on it.
    pub meter: &'a Arc<UsageMeter>,
    /// Where the rooms go and the key, when the caller's future does not carry them already.
    pub setup: Option<FinderSetup>,
    /// The folder finished parts are kept in. `None` keeps none, also inside another run, so
    /// nothing can be resumed.
    pub checkpoints: Option<PathBuf>,
    pub caller: Caller,
}

/// Why nothing was run. Nothing was spent.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("{}", camerata_api_types::features::SWITCHED_OFF_SENTENCE)]
    SwitchedOff,
    #[error("{0}")]
    ReviewBlocked(String),
    #[error("There is no file to read and no question to answer.")]
    NothingAsked,
    #[error("{0} is in the list of files twice.")]
    ChosenTwice(String),
    #[error("The question {0} is in the list twice.")]
    AskedTwice(QuestionId),
    #[error("{0}")]
    LimitNotEnforceable(String),
    #[error("The spending limit is reached, so nothing was run.")]
    LimitReached,
    #[error("{0}")]
    Tree(#[from] TreeRefused),
    #[error("The reviewer could not be started: {0}")]
    NoReviewer(String),
}

/// What was read of a chosen file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    InFull,
    /// The reviewer did not open it whole, so its text was sent to it.
    SentAgain,
    /// Only these lines, from and to, both counted from 1.
    InPart(Vec<(usize, usize)>),
    /// Nothing, with the reason.
    NotRead(String),
}

impl Read {
    /// Whether the reviewer saw the whole file.
    pub fn is_whole(&self) -> bool {
        matches!(self, Self::InFull | Self::SentAgain)
    }
}

/// A chosen file and what was read of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRead {
    pub path: String,
    pub reason: Reason,
    pub read: Read,
}

/// How a rule ended in one part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleOutcome {
    Problems,
    Clean,
    NotApplicable,
    NotAProblemHere,
    /// No answer that holds.
    Open,
}

/// One rule of a part's checklist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleRecord {
    pub rule_id: String,
    pub outcome: RuleOutcome,
}

/// One conversation with the reviewer: a part, the look between the parts or a sheet of questions.
#[derive(Debug, Clone, PartialEq)]
pub struct PartRecord {
    /// The key it is stored under.
    pub key: String,
    /// The files it owed. Empty for a conversation that owes none.
    pub files: Vec<String>,
    /// Every file of the repository the reviewer opened in it, whole or in part, by path.
    pub opened: Vec<String>,
    /// Whether it was paid for by an earlier attempt.
    pub resumed: bool,
    pub finished: bool,
    pub usage: Vec<TurnUsage>,
    pub rules: Vec<RuleRecord>,
}

/// How a question ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answered {
    /// The problem is still there, at this line now.
    StillPresent {
        path: String,
        line: usize,
        code: String,
        why: String,
    },
    /// The problem is gone; the quoted code shows it.
    NoLongerPresent {
        path: String,
        line: usize,
        code: String,
        why: String,
        /// Whether the code that was quoted when the problem was found is still at its place. The
        /// fix can be elsewhere, for example in a caller, so the answer can be right. `None` when
        /// it can't be known: there was no quote, or the place is not a line of the file. Unless
        /// it is `Some(false)`, a person looks at it before anyone calls the problem fixed.
        old_code_unchanged: Option<bool>,
    },
    /// The code does not settle it, or what the reviewer quoted is not in the code.
    CannotTell { why: String },
    /// There is no answer. It says nothing about the problem, and the run is not complete.
    Open { why: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub question: QuestionId,
    pub answered: Answered,
}

/// Rows that are not problems in a chosen file. For the operator, never for a client.
#[derive(Debug, Clone, Default)]
pub struct SetApart {
    /// Problems the reviewer noted in a file that was not chosen.
    pub outside: Vec<Finding>,
    /// Remarks on how the repository as a whole does a thing.
    pub about_the_repository: Vec<Finding>,
    /// Rows the engine threw out, each marked with why.
    pub thrown_out: Vec<Finding>,
}

/// What a run gave. The caller stores it; the run stored nothing.
#[derive(Debug, Clone)]
pub struct ScopedResult {
    pub repo: String,
    pub commit: CommitId,
    /// The rule library the run was made with.
    pub library: String,
    pub caller: Caller,
    /// The problems in the chosen files, as the reviewer wrote them. The later steps of an
    /// inspection (evidence, grouping, fixes) have not run on them.
    pub rows: Vec<Finding>,
    pub set_apart: SetApart,
    /// One entry for each chosen file.
    pub files: Vec<FileRead>,
    /// Files that were not chosen and that the reviewer opened, in any conversation of the run.
    /// Reading them covers nothing.
    pub context_read: Vec<String>,
    /// One entry for each question, in their order. An answer never makes a row.
    pub answers: Vec<Answer>,
    pub parts: Vec<PartRecord>,
    pub rules_left_open: Vec<PartialRule>,
    /// Every part that failed, by name.
    pub failed: Vec<FailedPass>,
    pub proposed: Vec<ProposedRule>,
    pub conventions: Vec<RuleConvention>,
    pub coverage: Vec<PieceCoverage>,
    pub samples: Vec<StageSample>,
    pub notes: Vec<String>,
}

impl ScopedResult {
    pub(super) fn of(request: &ScopedRequest<'_>) -> Self {
        Self {
            repo: request.repo.to_string(),
            commit: request.tree.commit.clone(),
            library: request.rules.library.clone(),
            caller: request.caller.clone(),
            rows: Vec::new(),
            set_apart: SetApart::default(),
            files: Vec::new(),
            context_read: Vec::new(),
            answers: Vec::new(),
            parts: Vec::new(),
            rules_left_open: Vec::new(),
            failed: Vec::new(),
            proposed: Vec::new(),
            conventions: Vec::new(),
            coverage: Vec::new(),
            samples: Vec::new(),
            notes: Vec::new(),
        }
    }

    /// Whether every chosen file was read whole, every question was answered and no part failed.
    /// An answer with [`Answered::NoLongerPresent`]'s mark still counts as one.
    pub fn is_complete(&self) -> bool {
        self.failed.iter().all(|f| f.scope_note)
            && self.files.iter().all(|f| f.read.is_whole())
            && self
                .answers
                .iter()
                .all(|a| !matches!(a.answered, Answered::Open { .. }))
    }

    /// The chosen files that were not read whole.
    pub fn not_read(&self) -> impl Iterator<Item = &FileRead> {
        self.files.iter().filter(|f| !f.read.is_whole())
    }
}
