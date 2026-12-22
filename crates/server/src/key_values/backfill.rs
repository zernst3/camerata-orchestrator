//! The key-value check of a saved inspection (#1005): the record of the key values the secret
//! search finds ([`super::KeyValueRecord`]), made for an inspection saved before runs kept one
//! (#924), with no model call of any kind.
//!
//! Every export of such an inspection refuses ([`super::KeyValueRecord::for_export`]) until the
//! values its run could have shown a model are known. A rerun would make the record, but a rerun
//! costs model money. This check reads the saved inspection's repositories again, by the same
//! walk, the same secret search, the same ceilings and byte budgets and the same record writer as
//! a run ([`super::RunKeyValues`], [`super::record_unread_files`]), and saves the record in the
//! same place a run does: the ledger of the saved report.
//!
//! Fail closed: the check reads a repository only as the inspection read it. A folder that
//! stands at the saved commit with no uncommitted change is read where it is. Any other folder's
//! repository is read at the saved commit from git objects ([`super::history`]). A repository with
//! no folder on this machine, one that cannot be read, one whose history no longer holds the
//! commit, or one the inspection read with uncommitted changes refuses the whole check, naming the
//! repository and the problem. Nothing is written unless every repository was read: the record is
//! all of them or none, and the export stays refused.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::history::{self, Unread};
use super::{KeyValueRecord, RunKeyValues};
use crate::onboard::scope::ScanScope;
use crate::onboard::secret_only::SecretOnlyClass;
use crate::onboard::AuditedRef;
use crate::scan_ledger::{ScanInputFacts, SecretOnlyTotals};

/// The words of the action every refusal for a missing record offers (the UI button and the
/// sentence of the refusal).
pub const ACTION_LABEL: &str = "Check this inspection for key values";

/// How a record made by this check is told apart from a run's own: when, and the commits read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyValueBackfill {
    /// RFC3339 UTC time the check ran.
    pub at: String,
    /// Per repository, in the inspection's order, the commit the check read: always the one the
    /// inspection saved.
    pub commits: Vec<BackfillCommit>,
}

/// One repository's commit, as the check read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackfillCommit {
    pub repo: String,
    pub sha: String,
}

/// One repository of the saved inspection: what the inspection saved about it, the files it left
/// out by the project's exclusion list, the files in which it found a key, and the folder it
/// resolves to on this machine (`None` when none is set).
#[derive(Debug, Clone)]
pub struct BackfillSource {
    pub saved: AuditedRef,
    pub excluded_then: SavedExclusions,
    /// [`key_files_of`] the saved report, for this repository.
    pub key_files_then: BTreeSet<String>,
    pub dir: Option<PathBuf>,
}

/// The rule the secret search reports key material under: the only rows a key value comes from.
const KEY_RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";

// The rule that flags a file by its name alone; see `key_files_of`.
use crate::onboard::audit::SECRET_FILE_RULE;

/// The files of `repo` in which the saved inspection found a key: every saved place (a row, kept
/// or discarded, and each site merged into one) of the rule the search reports key material
/// under, or of a row that names a kind of key material (`secret-kind`). Values come only from
/// these files, so the check must reach each of them: a list that leaves out one of them (a
/// pattern swapped for another of the same class, which the counts cannot see) would write a
/// record without its value. Repo-relative paths.
///
/// Each place is judged by its own rule. A place of the rule that flags a file by its name alone
/// ([`SECRET_FILE_RULE`]: a committed `.p12` key store, say) is never counted, though its rows
/// carry a `secret-kind`: the run applies that rule to files it does not read, so the check never
/// reaches such a file and would refuse an unchanged project every time, and no value can come
/// from it. Key material read from inside a file has its own row under [`KEY_RULE`].
pub fn key_files_of(report: &crate::onboard::ScanReport, repo: &str) -> BTreeSet<String> {
    let repo = repo.trim();
    let mut paths = BTreeSet::new();
    for row in report.findings.iter().chain(&report.discarded) {
        let row_counts = row.rule_id != SECRET_FILE_RULE
            && (row.rule_id == KEY_RULE || row.captures.contains_key("secret-kind"));
        if row_counts && row.repo.trim() == repo && !row.path.is_empty() {
            paths.insert(row.path.clone());
        }
        for site in &row.also_locations {
            let site_counts = site.rule_id != SECRET_FILE_RULE
                && (site.rule_id == KEY_RULE || (row_counts && site.rule_id == row.rule_id));
            if site_counts && site.repo.trim() == repo && !site.path.is_empty() {
                paths.insert(site.path.clone());
            }
        }
    }
    paths
}

/// The files of one repository the saved inspection left out by the project's exclusion list,
/// as its ledger names them (`SkipReason::ExcludedByAgreement`). The check reads with the list as
/// it is now; a file the list leaves out now that the inspection did not leave out was read by
/// the inspection, and the check would record nothing for it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SavedExclusions {
    /// Repo-relative, forward-slashed paths.
    pub paths: BTreeSet<String>,
    /// The files the inspection named as left out by agreement, over every repository: fewer
    /// than `total` when its list was cut at its limit
    /// ([`crate::scan_ledger::SKIPPED_FILES_LISTED_PER_REASON`] names), so a file it left out may
    /// be missing from `paths`.
    pub named: usize,
    /// The files the inspection left out by agreement, over every repository
    /// (`skipped_totals.excluded_by_agreement`).
    pub total: usize,
}

impl SavedExclusions {
    /// The files `repo` had left out by agreement, as the saved inspection's ledger names them.
    pub fn of(input: &crate::scan_ledger::ScanInputFacts, repo: &str) -> Self {
        use crate::scan_ledger::SkipReason;
        let excluded = input
            .skipped_files
            .iter()
            .filter(|f| f.reason == SkipReason::ExcludedByAgreement);
        let named = excluded.clone().count();
        Self {
            paths: excluded
                .filter(|f| f.repo.trim() == repo.trim())
                .map(|f| f.path.clone())
                .collect(),
            named,
            total: input.skipped_totals.excluded_by_agreement,
        }
    }

    /// Whether every file the inspection left out is named in `paths`.
    fn complete(&self) -> bool {
        self.named >= self.total
    }

    /// The refusal for the walk of today leaving out `now`: `None` when every file it leaves out
    /// was left out by the inspection too (a file left out then and read now only records more).
    ///
    /// When the inspection's list was cut, the sentence is the product owner's (PR 1017 ruling,
    /// round 2): the ledger keeps file names, not the list, so the check cannot tell a changed
    /// list from an unchanged one, and the sentence gives the way out of each, the paid one with
    /// its cost.
    fn refusal(&self, repo: &str, now: &[String]) -> Option<BackfillRefusal> {
        let first = now.iter().find(|path| !self.paths.contains(*path))?;
        Some(if self.complete() {
            BackfillRefusal::of(
                repo,
                format!(
                    "the project's exclusion list now leaves out files the inspection read \
                     (first: {first}); put the list back as it was for the inspection and try \
                     again"
                ),
            )
        } else {
            BackfillRefusal {
                repo: Some(repo.to_string()),
                problem: format!(
                    "The project's exclusion list now leaves out {first}, and the inspection \
                     named only {} of the {} files it left out, so the check cannot tell whether \
                     the inspection read it. If the exclusion list changed since the inspection, \
                     put it back as it was and try again. If it did not change, this inspection \
                     cannot be checked; a new inspection can be, and it costs model calls.",
                    self.named, self.total
                ),
                final_sentence: true,
                keeps: Keeps::Perhaps,
            }
        })
    }
}

/// How far a walk reached over every repository of an inspection: the files it read for the
/// inspection, and the files of each class the secret search opens without the inspection reading
/// them (build output, vendored code, lockfiles). The walk drops a file the exclusion list or
/// `CAMERATA_SCAN_EXCLUDE_DIRS` leaves out without naming it unless the inspection would have
/// read it, so a file of these classes left out now shows as a count that fell, as a count of
/// files left out (`left_out`, compared when the saved search did not run), or, when the
/// inspection found a key in it, as a file the check did not reach (`key_files_missed`). A count
/// alone cannot see one file swapped for another of the same class; the key files can, for every
/// file in which the inspection found a key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WalkReach {
    pub files_read: usize,
    /// Only each class's `files` and `ran` are compared.
    pub secret_only: SecretOnlyTotals,
    /// Files of those classes the walk leaves out now, unnamed, by the exclusion list or
    /// `CAMERATA_SCAN_EXCLUDE_DIRS` (`ExtractedRepo::secret_only_left_out`). The check's walk
    /// only: compared when the saved inspection kept no class counts.
    pub left_out: usize,
    /// Files in which the saved inspection found a key ([`key_files_of`]) that the check did
    /// not open and record, for any reason: the exclusion list, `CAMERATA_SCAN_EXCLUDE_DIRS`,
    /// a size ceiling or byte budget, a file no longer there. The check's walk only.
    pub key_files_missed: usize,
}

/// What to do when the check reaches fewer files than the inspection did.
const PUT_BACK: &str = "take the patterns added since the inspection off the project's exclusion \
                        list, or put CAMERATA_SCAN_EXCLUDE_DIRS back as it was if it changed, and \
                        try again";

impl WalkReach {
    /// How far the saved inspection's walk reached, from its ledger: `files_scanned` and the
    /// secret search's counts by class.
    pub fn saved(input: &ScanInputFacts) -> Self {
        Self {
            files_read: input.files_scanned,
            secret_only: input.skipped_totals.secret_only,
            left_out: 0,
            key_files_missed: 0,
        }
    }

    /// How far one repository's walk reached: the files it read, and each class's named files
    /// plus those past the list limit (`secret_only_unnamed`), counted as a run's search counts
    /// them.
    fn of_walk(extracted: &crate::onboard::files::ExtractedRepo) -> Self {
        let mut secret_only = extracted.secret_only_unnamed;
        for file in &extracted.secret_only {
            match file.class {
                SecretOnlyClass::Generated => secret_only.generated.files += 1,
                SecretOnlyClass::Vendored => secret_only.vendored.files += 1,
                SecretOnlyClass::Lockfile => secret_only.lockfile.files += 1,
            }
        }
        Self {
            files_read: extracted.files.len(),
            secret_only,
            left_out: extracted.secret_only_left_out,
            key_files_missed: 0,
        }
    }

    fn add(&mut self, other: WalkReach) {
        self.files_read += other.files_read;
        self.secret_only.add(other.secret_only);
        self.left_out += other.left_out;
        self.key_files_missed += other.key_files_missed;
    }

    /// The refusal when the check's walk (`self`, every repository) reaches fewer files than the
    /// inspection's (`then`): fewer read, or fewer of a class its secret search met (when that
    /// search ran). More is never refused: a file read now that was not read then only records
    /// more.
    ///
    /// When the saved search did not run (an inspection with the deterministic pass off, whose
    /// model could still open these files, or one saved before the search kept counts), nothing
    /// saved says how many of these files the inspection could reach. Then any file of these
    /// classes the walk leaves out now refuses, in the shape of the product owner's cut-list
    /// sentence: the check cannot tell a changed list from an unchanged one.
    fn refusal(&self, then: &WalkReach) -> Option<BackfillRefusal> {
        if self.key_files_missed > 0 {
            let files = if self.key_files_missed == 1 {
                "1 file".to_string()
            } else {
                format!("{} files", self.key_files_missed)
            };
            return Some(BackfillRefusal::whole(format!(
                "it cannot reach {files} in which the inspection found a key. If the project's \
                 exclusion list or CAMERATA_SCAN_EXCLUDE_DIRS changed since the inspection, put \
                 it back as it was and try again. If neither changed, this inspection cannot be \
                 checked; a new inspection can be, and it costs model calls"
            )));
        }
        if self.files_read < then.files_read {
            return Some(BackfillRefusal::whole(format!(
                "it now reads fewer files than the inspection read ({} then, {} now); {PUT_BACK}",
                then.files_read, self.files_read
            )));
        }
        if !then.secret_only.ran {
            return (self.left_out > 0).then(|| BackfillRefusal {
                repo: None,
                problem: cannot_tell_left_out(self.left_out),
                final_sentence: true,
                keeps: Keeps::Perhaps,
            });
        }
        SecretOnlyClass::ALL.into_iter().find_map(|class| {
            let (was, now) = (
                class.of(&then.secret_only).files,
                class.of(&self.secret_only).files,
            );
            (now < was).then(|| {
                BackfillRefusal::whole(format!(
                    "it now reaches fewer {} than the inspection searched ({was} then, {now} \
                     now); {PUT_BACK}",
                    class.label()
                ))
            })
        })
    }
}

/// The refusal for `n` files of build output, vendored code or lockfiles the walk leaves out now
/// when the saved inspection kept no count of them. Counts only, never a path or contents.
fn cannot_tell_left_out(n: usize) -> String {
    let (files, them) = if n == 1 {
        ("1 file".to_string(), "it")
    } else {
        (format!("{n} files"), "them")
    };
    format!(
        "The project's exclusion list or CAMERATA_SCAN_EXCLUDE_DIRS now leaves out {files} of \
         build output, vendored code or lockfiles, and the inspection saved no count of such \
         files, so the check cannot tell whether the inspection read {them}. If the exclusion \
         list or CAMERATA_SCAN_EXCLUDE_DIRS changed since the inspection, put it back as it was \
         and try again. If it did not change, this inspection cannot be checked; a new \
         inspection can be, and it costs model calls."
    )
}

/// Why the check wrote nothing: the repository (when one is to blame) and the problem, in plain
/// words. Never a value, never file contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackfillRefusal {
    pub repo: Option<String>,
    pub problem: String,
    /// True when `problem` is the whole sentence: an inspection no check can ever make the
    /// record for, whose only way out is a new inspection ([`no_free_way_out`]).
    pub final_sentence: bool,
    pub keeps: Keeps,
}

/// What keeps an inspection without a record after a refusal, which decides what else the
/// operator is told ([`DELETE_WAY_OUT`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keeps {
    /// Something the operator can put right: then the check works.
    UntilPutRight,
    /// What the inspection saved: no check of it can ever make the record.
    Always,
    /// The commit is not in the folder's history: fetching it puts that right, and only a commit
    /// that can no longer be fetched leaves deleting the inspection ([`FETCH_OR_DELETE`]).
    CommitGone,
    /// A list or setting that may or may not have changed: if it did not, nothing can be put
    /// right.
    Perhaps,
}

/// What a named inspection's refusal adds when it may never be checked ([`Keeps::Perhaps`]).
pub const DELETE_IF_NOT_PUT_RIGHT: &str = "If it cannot be put right, delete the inspection: \
                                           Delete project and all its data, on the Projects \
                                           list, removes it with everything else the project \
                                           holds.";

/// The way out left for an inspection no check can record. Camerata has no delete for one
/// inspection alone, so the sentence names the delete that removes it.
pub const DELETE_WAY_OUT: &str = "The one way out is to delete the inspection: Delete project and \
                                  all its data, on the Projects list, removes it with everything \
                                  else the project holds.";

/// What a refusal for a commit the folder does not hold adds ([`Keeps::CommitGone`]): a shallow
/// clone and a clone that has not fetched the commit yet are put right by a fetch, so that comes
/// first and the delete only for a commit no fetch brings back.
pub const FETCH_OR_DELETE: &str = "Fetch the commit into the folder (git fetch --unshallow for a \
                                   shallow clone, git fetch otherwise) and check again. Only when \
                                   the commit can no longer be fetched, delete the inspection: \
                                   Delete project and all its data, on the Projects list, removes \
                                   it with everything else the project holds.";

/// The product owner's sentence (PR 1017 ruling) for an inspection that cannot be checked at all,
/// because what it read cannot be proved to be the code here: it saved no commit for `repo`, or it
/// read `repo` with uncommitted changes (`how`). The one refusal that names a new inspection,
/// and says it costs model calls; every other refusal has a free way out.
pub fn no_free_way_out(how: &str, repo: &str) -> String {
    format!(
        "This inspection cannot be checked for key values: {how}, so Camerata cannot prove the \
         code here is the code it read. A new inspection of {repo} is the only way to make the \
         record, and it costs model calls."
    )
}

impl BackfillRefusal {
    fn of(repo: &str, problem: impl Into<String>) -> Self {
        Self {
            repo: Some(repo.to_string()),
            problem: problem.into(),
            final_sentence: false,
            keeps: Keeps::UntilPutRight,
        }
    }

    fn whole(problem: impl Into<String>) -> Self {
        Self {
            repo: None,
            problem: problem.into(),
            final_sentence: false,
            keeps: Keeps::UntilPutRight,
        }
    }

    /// [`no_free_way_out`] for `repo`.
    fn never_checkable(repo: &str, how: String) -> Self {
        Self {
            repo: Some(repo.to_string()),
            problem: no_free_way_out(&how, repo),
            final_sentence: true,
            keeps: Keeps::Always,
        }
    }
}

impl std::fmt::Display for BackfillRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.final_sentence {
            return f.write_str(&self.problem);
        }
        match &self.repo {
            Some(repo) => write!(f, "The key-value check could not read {repo}: ")?,
            None => f.write_str("The key-value check could not run: ")?,
        }
        write!(
            f,
            "{}. Nothing was written, and every export of this inspection stays refused.",
            self.problem.trim_end_matches('.')
        )
    }
}

impl std::error::Error for BackfillRefusal {}

/// Make the key-value record of a saved inspection from `sources`, its repositories in the order
/// the inspection read them (the byte budgets are spent across repositories in that order, as a
/// run spends them). `scope` is the project's exclusion list: a file on it is never read, so the
/// check refuses when it leaves out a file the inspection read (each source's `excluded_then`),
/// or does not reach a file in which the inspection found a key (each source's
/// `key_files_then`). `reached_then` is how far the inspection's walk reached
/// ([`WalkReach::saved`]): the check refuses when its own walk, over every repository, reaches
/// fewer files, since the walk leaves out build output, vendored code and lockfiles without
/// naming them. `at` is the time the record says it was made.
///
/// No model is called and no model client is built: this reads files and git data only.
pub async fn check_saved_inspection(
    sources: Vec<BackfillSource>,
    scope: &ScanScope,
    reached_then: WalkReach,
    at: String,
) -> Result<KeyValueRecord, BackfillRefusal> {
    if sources.is_empty() {
        return Err(BackfillRefusal::whole(
            "the inspection saved no repository to read",
        ));
    }
    // Every repository is the code the inspection read, or nothing is read at all.
    let mut checked: Vec<(String, ReadFrom, String, &BackfillSource)> = Vec::new();
    for source in &sources {
        let (from, sha) = verify(source).await?;
        checked.push((source.saved.repo.trim().to_string(), from, sha, source));
    }
    let mut run = RunKeyValues::start();
    // The two byte budgets of the run's secret search, spent across repositories in order.
    let mut used = (0u64, 0u64);
    let mut reached = WalkReach::default();
    for (repo, from, sha, source) in &checked {
        reached.add(read_repo(&mut run, repo, from, sha, scope, source, &mut used).await?);
        // A folder that moved while it was read: what was read may be neither commit. A commit
        // read from history cannot move.
        if let ReadFrom::Folder(dir) = from {
            let (now, _) = crate::onboard::capture_audited_ref(repo, dir).await;
            if now.sha.as_deref() != Some(sha.as_str()) || now.dirty {
                return Err(BackfillRefusal::of(
                    repo,
                    "its checkout changed while the check read it; try again once it is back at \
                     the commit the inspection read",
                ));
            }
        }
    }
    // Counts only, never paths or contents: what the walk dropped is not named.
    if let Some(refusal) = reached.refusal(&reached_then) {
        return Err(refusal);
    }
    match run.into_record() {
        KeyValueRecord::Recorded { set, .. } => Ok(KeyValueRecord::Recorded {
            set,
            backfill: Some(KeyValueBackfill {
                at,
                commits: checked
                    .into_iter()
                    .map(|(repo, _, sha, _)| BackfillCommit { repo, sha })
                    .collect(),
            }),
        }),
        KeyValueRecord::Unreadable { reason } => Err(BackfillRefusal::whole(format!(
            "the record could not be made ({reason})"
        ))),
        // `RunKeyValues::into_record` makes only the two above.
        other => Err(BackfillRefusal::whole(format!(
            "the record came out in an unexpected state ({})",
            state_name(&other)
        ))),
    }
}

/// Where one repository is read from.
#[derive(Debug)]
enum ReadFrom {
    /// Its folder, which stands at the saved commit with no uncommitted change.
    Folder(PathBuf),
    /// The saved commit in the history of its folder's repository.
    History(PathBuf),
}

/// Where a repository is read from, and the commit the inspection saved. The inspection must have
/// saved a commit and read no uncommitted change: nothing else can show what it read.
async fn verify(source: &BackfillSource) -> Result<(ReadFrom, String), BackfillRefusal> {
    let repo = source.saved.repo.trim();
    let Some(saved_sha) = source.saved.sha.clone() else {
        return Err(BackfillRefusal::never_checkable(
            repo,
            format!("it saved no commit for {repo}"),
        ));
    };
    if source.saved.dirty {
        return Err(BackfillRefusal::never_checkable(
            repo,
            format!("it read {repo} with uncommitted changes"),
        ));
    }
    let Some(dir) = source.dir.clone() else {
        return Err(BackfillRefusal::of(
            repo,
            "no folder for it is set on this machine, so it is not on this machine to read",
        ));
    };
    if !dir.is_dir() {
        return Err(BackfillRefusal::of(
            repo,
            format!(
                "its folder {} is not on this machine (moved, or its source was deleted)",
                dir.display()
            ),
        ));
    }
    let (now, problems) = crate::onboard::capture_audited_ref(repo, &dir).await;
    let Some(now_sha) = now.sha else {
        let why = if problems.is_empty() {
            "its folder is not a git repository with a commit".to_string()
        } else {
            problems.join(" ")
        };
        return Err(BackfillRefusal::of(
            repo,
            format!("its commit cannot be read ({})", why.trim_end_matches('.')),
        ));
    };
    let from = if now_sha == saved_sha && !now.dirty {
        ReadFrom::Folder(dir)
    } else {
        ReadFrom::History(dir)
    };
    Ok((from, saved_sha))
}

/// A commit as people read it: its first 7 characters.
fn short(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

/// The record's state by name, never its contents.
fn state_name(record: &KeyValueRecord) -> &'static str {
    match record {
        KeyValueRecord::NotSearched => "not searched",
        KeyValueRecord::Recorded { .. } => "recorded",
        KeyValueRecord::SavedBeforeRecording => "saved before recording",
        KeyValueRecord::Unreadable { .. } => "unreadable",
    }
}

/// The refusal for a commit that was not copied from git history.
fn history_refusal(repo: &str, sha: &str, why: Unread) -> BackfillRefusal {
    let commit = short(sha);
    match why {
        Unread::Gone => BackfillRefusal {
            keeps: Keeps::CommitGone,
            ..BackfillRefusal::of(
                repo,
                format!(
                    "the commit {commit} it read is no longer in the git history of its folder (a \
                     rewritten history or a shallow clone), so the code cannot be read from it"
                ),
            )
        },
        Unread::NotHeld(what) => BackfillRefusal::of(
            repo,
            format!(
                "{what}; bring its folder to commit {commit} with no uncommitted change and try \
                 again"
            ),
        ),
        Unread::Failed(why) => BackfillRefusal::of(
            repo,
            format!("its commit {commit} cannot be read from its history ({why})"),
        ),
    }
}

/// Record every key value of one repository the way a run does: the walk the inspection reads
/// with ([`crate::onboard::files::read_local_repo_files`]), every file it reads, its reference
/// and long-line files and its TOML files too deep to parse, then the over-limit, generated, build output, vendored and lockfiles by
/// the same reader, ceilings and budgets as the run's secret search
/// ([`super::record_unread_files`]). Refuses, reading nothing into the record, when the
/// exclusion list now leaves out a file the inspection read (`excluded_then`). Returns how far
/// the walk reached, for the comparison with the inspection's, with the files in which the
/// inspection found a key (`key_files_then`) that were not recorded counted.
async fn read_repo(
    run: &mut RunKeyValues,
    repo: &str,
    from: &ReadFrom,
    sha: &str,
    scope: &ScanScope,
    source: &BackfillSource,
    used: &mut (u64, u64),
) -> Result<WalkReach, BackfillRefusal> {
    let repo_scope = scope.for_repo(repo);
    let excluded_then = source.excluded_then.clone();
    let part = run.part();
    let (repo_name, mut spent) = (repo.to_string(), *used);
    let (dir, from_history, sha) = match from {
        ReadFrom::Folder(dir) => (dir.clone(), false, sha.to_string()),
        ReadFrom::History(dir) => (dir.clone(), true, sha.to_string()),
    };
    let joined = tokio::task::spawn_blocking(move || {
        // The copy of a commit lives until the whole repository has been read.
        let mut copy = if from_history {
            Some(
                history::copy_commit(&dir, &sha, &repo_name)
                    .map_err(|why| history_refusal(&repo_name, &sha, why))?,
            )
        } else {
            None
        };
        let dir = copy
            .as_ref()
            .map_or(dir.as_path(), history::CommitCopy::root)
            .to_path_buf();
        let extracted = match copy.as_mut() {
            Some(copy) => {
                crate::onboard::files::read_committed_files(&dir, copy.take_tracked(), &repo_scope)
            }
            None => crate::onboard::files::read_local_repo_files(&dir, &repo_scope),
        }
        .map_err(|e| BackfillRefusal::of(&repo_name, format!("it could not be read ({e:#})")))?;
        if let Some(why) = &extracted.git_read_failure {
            return Err(BackfillRefusal::of(
                &repo_name,
                format!("the list of its committed files could not be read ({why})"),
            ));
        }
        // Paths only, never contents: the file the list now leaves out is named, not opened.
        // A submodule that was not fetched is no file the inspection read, and one saved before
        // submodules were named doesn't list it. One fetched then and not now shows as fewer
        // files read ([`WalkReach`]).
        let excluded_now: Vec<String> = extracted
            .excluded_by_agreement
            .iter()
            .filter(|path| !extracted.excluded_submodules.contains(*path))
            .cloned()
            .collect();
        if let Some(refusal) = excluded_then.refusal(&repo_name, &excluded_now) {
            return Err(refusal);
        }
        let mut part = part;
        let mut searched = Vec::new();
        if let Some(p) = part.as_mut() {
            let candidates: Vec<String> = extracted
                .secret_searchable
                .iter()
                .chain(&extracted.generated)
                .cloned()
                .collect();
            searched = super::record_unread_files(
                p,
                &dir,
                &repo_name,
                &candidates,
                &extracted.skipped_sizes,
                &extracted.secret_only,
                &mut spent,
            );
        }
        drop(copy);
        Ok((extracted, part, spent, searched))
    })
    .await;
    let (extracted, part, spent, searched) = match joined {
        Ok(Ok(read)) => read,
        Ok(Err(refusal)) => return Err(refusal),
        Err(_) => {
            return Err(BackfillRefusal::of(
                repo,
                "the read of it stopped before it finished",
            ))
        }
    };
    run.record_files(repo, &extracted.files);
    run.record_files(repo, &extracted.reference_files);
    run.record_files(repo, &extracted.long_line_contents);
    // A TOML file nested too deep to parse (#990): not read for the inspection, but a run
    // records its text, as its secret checks search it.
    run.record_files(repo, &extracted.too_deep_contents);
    run.merge(part);
    *used = spent;
    // Every file whose text was recorded: read, reference, long-line, too deep to parse, and
    // searched unread.
    let reached: BTreeSet<&str> = extracted
        .files
        .iter()
        .chain(&extracted.reference_files)
        .chain(&extracted.long_line_contents)
        .chain(&extracted.too_deep_contents)
        .map(|(path, _)| path.as_str())
        .chain(searched.iter().map(String::as_str))
        .collect();
    let mut reach = WalkReach::of_walk(&extracted);
    reach.key_files_missed = source
        .key_files_then
        .iter()
        .filter(|path| !reached.contains(path.as_str()))
        .count();
    Ok(reach)
}

#[cfg(test)]
#[path = "backfill_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "backfill_guard_tests.rs"]
mod guard_tests;

#[cfg(test)]
#[path = "backfill_reach_tests.rs"]
mod reach_tests;

#[cfg(test)]
#[path = "backfill_history_tests.rs"]
mod history_tests;
