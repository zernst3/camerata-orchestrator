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
//! Fail closed: the check reads a repository only when it is the code the inspection read. A
//! repository with no folder on this machine, one that cannot be read, one whose commit is not the
//! one the inspection saved, or one with uncommitted changes (then or now) refuses the whole
//! check, naming the repository and the problem. Nothing is written unless every repository was
//! read: the record is all of them or none, and the export stays refused.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{KeyValueRecord, RunKeyValues};
use crate::onboard::scope::ScanScope;
use crate::onboard::AuditedRef;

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
/// out by the project's exclusion list, and the folder it resolves to on this machine (`None`
/// when none is set).
#[derive(Debug, Clone)]
pub struct BackfillSource {
    pub saved: AuditedRef,
    pub excluded_then: SavedExclusions,
    pub dir: Option<PathBuf>,
}

/// The files of one repository the saved inspection left out by the project's exclusion list,
/// as its ledger names them (`SkipReason::ExcludedByAgreement`). The check reads with the list as
/// it is now; a file the list leaves out now that the inspection did not leave out was read by
/// the inspection, and the check would record nothing for it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SavedExclusions {
    /// Repo-relative, forward-slashed paths.
    pub paths: BTreeSet<String>,
    /// False when the inspection's list of excluded files was cut at its limit
    /// ([`crate::scan_ledger::SKIPPED_FILES_LISTED_PER_REASON`] names, over every repository), so
    /// a file it left out may be missing from `paths`.
    pub complete: bool,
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
            complete: named >= input.skipped_totals.excluded_by_agreement,
        }
    }

    /// The refusal for the walk of today leaving out `now`: `None` when every file it leaves out
    /// was left out by the inspection too (a file left out then and read now only records more).
    fn refusal(&self, now: &[String]) -> Option<String> {
        let first = now.iter().find(|path| !self.paths.contains(*path))?;
        Some(if self.complete {
            format!(
                "the project's exclusion list now leaves out files the inspection read (first: \
                 {first}); put the list back as it was for the inspection and try again"
            )
        } else {
            format!(
                "the project's exclusion list now leaves out {first}, and the inspection named \
                 only part of the files it left out, so the check cannot tell whether the \
                 inspection read it; put the list back as it was for the inspection and try again"
            )
        })
    }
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
}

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
        }
    }

    fn whole(problem: impl Into<String>) -> Self {
        Self {
            repo: None,
            problem: problem.into(),
            final_sentence: false,
        }
    }

    /// [`no_free_way_out`] for `repo`.
    fn never_checkable(repo: &str, how: String) -> Self {
        Self {
            repo: Some(repo.to_string()),
            problem: no_free_way_out(&how, repo),
            final_sentence: true,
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
/// check refuses when it leaves out a file the inspection read (each source's `excluded_then`).
/// `at` is the time the record says it was made.
///
/// No model is called and no model client is built: this reads files and git data only.
pub async fn check_saved_inspection(
    sources: Vec<BackfillSource>,
    scope: &ScanScope,
    at: String,
) -> Result<KeyValueRecord, BackfillRefusal> {
    if sources.is_empty() {
        return Err(BackfillRefusal::whole(
            "the inspection saved no repository to read",
        ));
    }
    // Every repository is the code the inspection read, or nothing is read at all.
    let mut checked: Vec<(String, PathBuf, String, SavedExclusions)> = Vec::new();
    for source in &sources {
        let (dir, sha) = verify(source).await?;
        checked.push((
            source.saved.repo.trim().to_string(),
            dir,
            sha,
            source.excluded_then.clone(),
        ));
    }
    let mut run = RunKeyValues::start();
    // The two byte budgets of the run's secret search, spent across repositories in order.
    let mut used = (0u64, 0u64);
    for (repo, dir, sha, excluded_then) in &checked {
        read_repo(&mut run, repo, dir.clone(), scope, excluded_then, &mut used).await?;
        // A checkout that moved while it was read: what was read may be neither commit.
        let (now, _) = crate::onboard::capture_audited_ref(repo, dir).await;
        if now.sha.as_deref() != Some(sha.as_str()) || now.dirty {
            return Err(BackfillRefusal::of(
                repo,
                "its checkout changed while the check read it; try again once it is back at the \
                 commit the inspection read",
            ));
        }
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

/// The commit a repository's folder must be at: the one the inspection saved, read with no
/// uncommitted change then or now. Returns the folder and that commit.
async fn verify(source: &BackfillSource) -> Result<(PathBuf, String), BackfillRefusal> {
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
    if now_sha != saved_sha {
        return Err(BackfillRefusal::of(
            repo,
            format!(
                "it is now at commit {} and the inspection read {}; check out {} and try again",
                short(&now_sha),
                short(&saved_sha),
                short(&saved_sha)
            ),
        ));
    }
    if now.dirty {
        return Err(BackfillRefusal::of(
            repo,
            "it has uncommitted changes now; commit them or set them aside and try again",
        ));
    }
    Ok((dir, saved_sha))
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

/// Record every key value of one repository the way a run does: the walk the inspection reads
/// with ([`crate::onboard::files::read_local_repo_files`]), every file it reads, its reference
/// and long-line files, then the over-limit, generated, build output, vendored and lockfiles by
/// the same reader, ceilings and budgets as the run's secret search
/// ([`super::record_unread_files`]). Refuses, reading nothing into the record, when the
/// exclusion list now leaves out a file the inspection read (`excluded_then`).
async fn read_repo(
    run: &mut RunKeyValues,
    repo: &str,
    dir: PathBuf,
    scope: &ScanScope,
    excluded_then: &SavedExclusions,
    used: &mut (u64, u64),
) -> Result<(), BackfillRefusal> {
    let repo_scope = scope.for_repo(repo);
    let excluded_then = excluded_then.clone();
    let part = run.part();
    let (repo_name, mut spent) = (repo.to_string(), *used);
    let joined = tokio::task::spawn_blocking(move || {
        let extracted = crate::onboard::files::read_local_repo_files(&dir, &repo_scope)
            .map_err(|e| format!("it could not be read ({e:#})"))?;
        if let Some(why) = &extracted.git_read_failure {
            return Err(format!(
                "the list of its committed files could not be read ({why})"
            ));
        }
        // Paths only, never contents: the file the list now leaves out is named, not opened.
        if let Some(why) = excluded_then.refusal(&extracted.excluded_by_agreement) {
            return Err(why);
        }
        let mut part = part;
        if let Some(p) = part.as_mut() {
            let candidates: Vec<String> = extracted
                .secret_searchable
                .iter()
                .chain(&extracted.generated)
                .cloned()
                .collect();
            super::record_unread_files(
                p,
                &dir,
                &repo_name,
                &candidates,
                &extracted.skipped_sizes,
                &extracted.secret_only,
                &mut spent,
            );
        }
        Ok((extracted, part, spent))
    })
    .await;
    let (extracted, part, spent) = match joined {
        Ok(Ok(read)) => read,
        Ok(Err(why)) => return Err(BackfillRefusal::of(repo, why)),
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
    run.merge(part);
    *used = spent;
    Ok(())
}

#[cfg(test)]
#[path = "backfill_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "backfill_guard_tests.rs"]
mod guard_tests;
