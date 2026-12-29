//! Which files an inspection of changed code reads, each with its reason, and how much that is
//! (#421, #450, epic #264). No model is called and nothing is written: the caller saves the
//! choice once, so a run that goes on later reads the same files.
//!
//! The choice comes from the comparison of two commits ([`super::diff_map`]) and the file walk of
//! every inspection. A changed file no inspection reads (generated, binary, too large, excluded by
//! agreement) is named with its reason and not chosen.

pub mod estimate;
pub mod size;
pub mod tree;

#[cfg(test)]
mod estimate_tests;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use camerata_api_types::limits::Limits;
use serde::{Deserialize, Serialize};

use super::delivered::DeliveredRow;
use super::diff_map::{diff_map_between, DiffMap, DiffMapError, PathFate};
use super::earlier::{CommitId, CommitPair};
use crate::client_source::git;
use crate::onboard::scope::RepoScope;
use tree::{ReadTree, Tree, TreeRefused};

/// Why a file is read.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// Its code differs from the earlier commit.
    Changed,
    /// The earlier commit does not have it.
    New,
    /// It had another path at the earlier commit.
    Renamed { from: String },
    /// Only spaces, tabs or line ends differ. It is read all the same: in some languages they
    /// carry meaning.
    WhitespaceOnly,
    /// It did not change and holds a critical or high problem of the first inspection. Only the
    /// inspection after the fixes reads a file for this.
    HoldsProblem,
}

impl Reason {
    /// The reason without the path of the single file, for a table.
    pub fn group(&self) -> &'static str {
        match self {
            Self::Changed => "changed",
            Self::New => "new",
            Self::Renamed { .. } => "renamed",
            Self::WhitespaceOnly => "changed, whitespace only",
            Self::HoldsProblem => "holds an original critical or high problem",
        }
    }
}

impl std::fmt::Display for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Renamed { from } => write!(f, "renamed from {from}"),
            other => f.write_str(other.group()),
        }
    }
}

/// A file to review, with why it was chosen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChosenFile {
    pub path: String,
    pub reason: Reason,
}

/// A file that would be read, and that no inspection reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOut {
    pub path: String,
    pub reason: Reason,
    /// Why no inspection reads it, as Coverage words it.
    pub why: String,
}

/// What the inspection is for. It decides which files count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purpose {
    /// The changed code, for example each month. Earlier problems play no part, so there is no
    /// way to hand them over.
    ChangedCode,
    /// The inspection after the fixes: the file of each original critical or high problem is read
    /// too, whether it changed or not.
    AfterFixes(HoldingFiles),
}

/// The files that hold an original critical or high problem: repository and path, as they were at
/// the first inspection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HoldingFiles(BTreeSet<(String, String)>);

impl HoldingFiles {
    /// Every place of the critical and high problems among the delivered `rows`.
    pub fn of(rows: &[DeliveredRow]) -> Self {
        let serious = rows
            .iter()
            .filter(|r| r.is_problem() && r.severity.is_major());
        let places = serious.flat_map(|r| &r.places);
        Self(places.map(|p| (p.repo.clone(), p.path.clone())).collect())
    }

    fn in_repo<'s>(&'s self, repo: &'s str) -> impl Iterator<Item = &'s str> {
        let here = self
            .0
            .iter()
            .filter(move |(r, _)| r.eq_ignore_ascii_case(repo));
        here.map(|(_, path)| path.as_str())
    }
}

/// One repository to compare.
#[derive(Debug, Clone)]
pub struct Compared {
    /// The commit of the earlier inspection and the one to inspect.
    pub commits: CommitPair,
    /// A checkout that stands at the commit to inspect.
    pub folder: PathBuf,
    /// The files the project excluded by agreement.
    pub excluded: RepoScope,
}

/// The files of one repository to read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoChoice {
    /// The commits that were compared. The run reads the later one.
    pub commits: CommitPair,
    /// The files to read, by path.
    pub files: Vec<ChosenFile>,
    pub left_out: Vec<LeftOut>,
    /// Files of the earlier commit that are gone.
    pub removed: Vec<String>,
    /// How many files an inspection reads and this one does not.
    pub not_chosen: usize,
    pub size: size::Size,
}

impl RepoChoice {
    /// What the choice comes to, in a line.
    pub fn sentence(&self) -> String {
        let repo = &self.commits.repo;
        if !self.files.is_empty() {
            let (files, lines) = (self.files.len(), self.size.chosen().lines);
            let s = |n: usize| if n == 1 { "" } else { "s" };
            return format!(
                "{repo}: {files} file{}, {lines} line{}.",
                s(files),
                s(lines)
            );
        }
        if self.left_out.is_empty() && self.removed.is_empty() {
            return format!("{repo}: no changes. Not read.");
        }
        format!("{repo}: no changes in files an inspection reads. Not read.")
    }
}

/// A repository with its choice and the files it was made from, which the estimate needs.
pub struct Chosen {
    pub choice: RepoChoice,
    /// Every file of the repository an inspection reads.
    pub files: Vec<(String, String)>,
}

/// Why no files were chosen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotChosen {
    /// The same words "Rescan changes" uses.
    #[error(
        "The inspected commit {} of {repo} is not in this clone (history was \
         rewritten). Run a full re-inspection instead.",
        inspected.as_str()
    )]
    CommitGone { inspected: CommitId, repo: String },
    #[error("{repo}: {why} Run a full re-inspection instead.")]
    NotCompared { repo: String, why: DiffMapError },
    #[error("{repo}: {why}")]
    Folder { repo: String, why: TreeRefused },
}

/// Choose the files of each repository, in the order given. One repository that cannot be
/// compared refuses the whole choice: an inspection that left one out in silence would read as
/// clean there.
pub async fn choose(
    repos: &[Compared],
    purpose: &Purpose,
    limits: &Limits,
) -> Result<Vec<Chosen>, NotChosen> {
    let mut chosen = Vec::with_capacity(repos.len());
    for compared in repos {
        chosen.push(choose_in(compared, purpose, limits).await?);
    }
    Ok(chosen)
}

async fn choose_in(
    compared: &Compared,
    purpose: &Purpose,
    limits: &Limits,
) -> Result<Chosen, NotChosen> {
    let (repo, folder) = (&compared.commits.repo, &compared.folder);
    let CommitPair { from, to, .. } = &compared.commits;
    let refused = |why: TreeRefused| NotChosen::Folder {
        repo: repo.clone(),
        why,
    };
    let not_compared = |why: DiffMapError| NotChosen::NotCompared {
        repo: repo.clone(),
        why,
    };
    if git::head_sha(folder).await.is_none() {
        return Err(refused(TreeRefused::NoCommit));
    }
    if !git::commit_exists(folder, from.as_str()).await {
        return Err(NotChosen::CommitGone {
            inspected: from.clone(),
            repo: repo.clone(),
        });
    }
    let read = tree::read(&Tree {
        folder: folder.clone(),
        commit: to.clone(),
        excluded: compared.excluded.clone(),
    })
    .await
    .map_err(refused)?;
    let (from, to) = (from.as_str(), to.as_str());
    let map = diff_map_between(folder, from, to, limits)
        .await
        .map_err(not_compared)?;
    let edited: Vec<(String, String)> = map
        .changed_files()
        .filter_map(|c| Some((c.was?.to_string(), c.path.to_string())))
        .filter(|(was, path)| was == path)
        .collect();
    let whitespace_only = whitespace_only(folder, from, to, edited)
        .await
        .map_err(|why| not_compared(DiffMapError::Git { why }))?;
    let choice = pick(&compared.commits, purpose, &map, &whitespace_only, &read);
    Ok(Chosen {
        choice,
        files: read.files,
    })
}

/// The choice itself, from what was read.
fn pick(
    commits: &CommitPair,
    purpose: &Purpose,
    map: &DiffMap,
    whitespace_only: &HashSet<String>,
    read: &ReadTree,
) -> RepoChoice {
    let mut wanted: BTreeMap<String, Reason> = map
        .changed_files()
        .map(|file| {
            let reason = match file.was {
                None => Reason::New,
                Some(from) if from != file.path => Reason::Renamed {
                    from: from.to_string(),
                },
                Some(_) if whitespace_only.contains(file.path) => Reason::WhitespaceOnly,
                Some(_) => Reason::Changed,
            };
            (file.path.to_string(), reason)
        })
        .collect();
    if let Purpose::AfterFixes(holding) = purpose {
        for path in holding.in_repo(&commits.repo) {
            // A removed file is in the list of these. A path that is none of the repository's
            // holds no code: a row about the project as a whole.
            let now = match map.path_fate(path) {
                Ok(PathFate::Same) => path.to_string(),
                Ok(PathFate::RenamedTo(now)) => now,
                Ok(PathFate::Removed) | Err(_) => continue,
            };
            wanted.entry(now).or_insert(Reason::HoldsProblem);
        }
    }
    let readable: HashSet<&str> = read.files.iter().map(|(path, _)| path.as_str()).collect();
    let (mut files, mut left_out) = (Vec::new(), Vec::new());
    for (path, reason) in wanted {
        if readable.contains(path.as_str()) {
            files.push(ChosenFile { path, reason });
        } else {
            let why = read.why_not_read(&path);
            left_out.push(LeftOut { path, reason, why });
        }
    }
    RepoChoice {
        commits: commits.clone(),
        removed: map.removed_paths().map(str::to_string).collect(),
        not_chosen: read.files.len() - files.len(),
        size: size::Size::of(&files, &read.files),
        files,
        left_out,
    }
}

/// The paths out of `edited` (earlier and current path) whose two versions differ only in
/// whitespace, as `git diff -w` sees it.
async fn whitespace_only(
    folder: &Path,
    from: &str,
    to: &str,
    edited: Vec<(String, String)>,
) -> Result<HashSet<String>, String> {
    let (folder, from, to) = (folder.to_path_buf(), from.to_string(), to.to_string());
    git::blocking_until_dropped(move |stop| {
        let repo = git::open_trusted(&folder)?;
        let tree_of = |sha: &str| -> Result<gix::Tree<'_>, String> {
            let id = gix::ObjectId::from_hex(sha.as_bytes()).map_err(|e| e.to_string())?;
            let commit = repo.find_commit(id).map_err(|e| e.to_string())?;
            commit.tree().map_err(|e| e.to_string())
        };
        let (old, new) = (tree_of(&from)?, tree_of(&to)?);
        let bare = |tree: &gix::Tree<'_>, path: &str| -> Result<Option<Vec<u8>>, String> {
            let entry = tree.lookup_entry_by_path(path).map_err(|e| e.to_string())?;
            let Some(entry) = entry.filter(|e| e.mode().is_blob()) else {
                return Ok(None);
            };
            let mut bytes = entry.object().map_err(|e| e.to_string())?.detach().data;
            bytes.retain(|b| !b.is_ascii_whitespace());
            Ok(Some(bytes))
        };
        let mut same = HashSet::new();
        for (was, path) in edited {
            if stop.load(std::sync::atomic::Ordering::Relaxed) {
                return Err("the comparison stopped".to_string());
            }
            let (before, after) = (bare(&old, &was)?, bare(&new, &path)?);
            if before.is_some() && before == after {
                same.insert(path);
            }
        }
        Ok(same)
    })
    .await
    .unwrap_or_else(|why| Err(format!("the comparison stopped ({why})")))
}
