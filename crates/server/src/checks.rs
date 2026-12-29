//! The checks findings depend on, one file per project
//! (`<data_dir>/camerata/checks/<project_id>.json`), beside its decisions and edits.
//!
//! A finding can depend on something the code around it does not show. Its decision and severity
//! are ordinary records in the decision and the edit store, which every version of the app reads.
//! What this store adds is the question, how to check it and what each answer means
//! ([`camerata_api_types::checks::record`]). An older version never opens this folder, so nothing it
//! does can damage a check, and without the check the finding is still confirmed at the severity the
//! reviewer chose.
//!
//! The pattern is the edit store's ([`crate::edits::EditStore`]): an in-memory mirror behind a lock,
//! written through atomically, append-only (what is taken back is stamped), and a file that does not
//! parse is moved aside and never replaced.
//!
//! # A write that was cut short
//!
//! A check is written before the severity and the decision that belong to it, and named complete
//! after them ([`CheckRecord::parts`]). One without its parts says that something is missing: the row
//! offers to finish or to undo, and the export is held until then ([`standing`]). An undo is said on
//! the check before anything is taken back ([`CheckRecord::undo_begun_at`]), so one that was cut
//! short holds the export too and the row offers to undo the rest.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use camerata_api_types::checks::record::{AnswerGiven, CheckParts, CheckRecord};
use serde::{Deserialize, Serialize};

use crate::stamped::{Stamp, Stamped, StampedGuard};

pub mod orphans;
pub(crate) mod routes;
pub mod standing;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod write;

/// On-disk schema version of one project's check file.
const FILE_VERSION: u32 = 1;

/// Why a write to the store was refused.
#[derive(Debug, thiserror::Error)]
pub enum CheckStoreError {
    #[error("there is no check {0}")]
    NotFound(String),
    #[error("this check has been taken back already")]
    TakenBack,
    #[error("the check file for this project is damaged and was moved aside; nothing was changed")]
    Corrupt,
    #[error("the check could not be saved: {0}")]
    Persist(#[from] std::io::Error),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ProjectChecks {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    checks: Vec<CheckRecord>,
}

#[derive(Deserialize)]
struct StoredFile {
    project_id: String,
    #[serde(flatten)]
    data: ProjectChecks,
}

#[derive(Serialize)]
struct StoredFileRef<'a> {
    project_id: &'a str,
    #[serde(flatten)]
    data: &'a ProjectChecks,
}

/// File-backed store of checks, one file per project. `Clone` is a shallow handle.
#[derive(Clone, Default)]
pub struct CheckStore {
    /// `None` = in-memory only (tests, no resolvable data dir).
    dir: Option<Arc<PathBuf>>,
    mem: Arc<Stamped<BTreeMap<String, ProjectChecks>>>,
    /// File stems of project files that did not parse when the store opened.
    corrupt: Arc<BTreeSet<String>>,
}

impl CheckStore {
    /// An empty, non-persisted store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Open `dir`, loading every project file in it, and persist every change back.
    pub fn at(dir: PathBuf) -> Self {
        let mut mem: BTreeMap<String, ProjectChecks> = BTreeMap::new();
        let mut corrupt: BTreeSet<String> = BTreeSet::new();
        for path in json_files(&dir) {
            let parsed = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|s| serde_json::from_str::<StoredFile>(&s).map_err(|e| e.to_string()));
            match parsed {
                Ok(file) => {
                    mem.insert(file.project_id, file.data);
                }
                Err(e) => {
                    let aside = path.with_extension("json.corrupt");
                    tracing::warn!(
                        file = %path.display(),
                        error = %e,
                        moved_to = %aside.display(),
                        "check file did not parse; moving it aside"
                    );
                    let _ = std::fs::rename(&path, &aside);
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                        corrupt.insert(stem.to_string());
                    }
                }
            }
        }
        Self {
            dir: Some(Arc::new(dir)),
            mem: Arc::new(Stamped::new(mem)),
            corrupt: Arc::new(corrupt),
        }
    }

    /// The file one project's checks are persisted in, if the store is file-backed.
    pub fn file_for(&self, project_id: &str) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| {
            d.join(format!(
                "{}.json",
                crate::inspections::file_stem(project_id)
            ))
        })
    }

    fn lock(&self) -> StampedGuard<'_, BTreeMap<String, ProjectChecks>> {
        self.mem.lock()
    }

    /// The stamp of the store's last change, for the kept review ([`crate::kept_review`]).
    pub(crate) fn stamp(&self) -> Stamp {
        self.mem.stamp()
    }

    /// Whether this project's check file was damaged when the store opened.
    pub fn is_corrupt(&self, project_id: &str) -> bool {
        self.corrupt
            .contains(&crate::inspections::file_stem(project_id))
    }

    /// Drop everything held IN MEMORY for `project_id` (the file is removed by the caller).
    pub fn forget_project(&self, project_id: &str) {
        self.lock().remove(project_id);
    }

    /// Every check of a project, the ones taken back too, in the order they were written.
    pub fn list(&self, project_id: &str) -> Vec<CheckRecord> {
        self.lock()
            .get(project_id)
            .map(|p| p.checks.clone())
            .unwrap_or_default()
    }

    /// The checks that have not been taken back.
    pub fn active(&self, project_id: &str) -> Vec<CheckRecord> {
        let mut all = self.list(project_id);
        all.retain(CheckRecord::is_active);
        all
    }

    /// Write `drafts`, all of them or none. Each gets its id; those of one group share its number.
    pub(crate) fn begin(
        &self,
        project_id: &str,
        drafts: Vec<CheckRecord>,
    ) -> Result<Vec<CheckRecord>, CheckStoreError> {
        self.mutate(project_id, |checks| {
            let id = format!("chk-{:06}", highest(checks) + 1);
            let written: Vec<CheckRecord> = drafts
                .into_iter()
                .enumerate()
                .map(|(i, mut draft)| {
                    draft.id = match draft.group.as_mut() {
                        Some(group) => {
                            group.id.clone_from(&id);
                            format!("{id}.{i:05}")
                        }
                        None => id.clone(),
                    };
                    draft
                })
                .collect();
            checks.extend(written.iter().cloned());
            Ok(written)
        })
    }

    /// Name what was written with each check: from here on it is complete.
    pub(crate) fn complete(
        &self,
        project_id: &str,
        parts: &BTreeMap<String, CheckParts>,
    ) -> Result<(), CheckStoreError> {
        self.each(project_id, parts.keys(), |check| {
            check.parts = Some(parts[&check.id].clone());
            Ok(())
        })
    }

    /// Record `given` on every check of `ids`.
    pub(crate) fn begin_answer(
        &self,
        project_id: &str,
        ids: &[String],
        given: &AnswerGiven,
    ) -> Result<(), CheckStoreError> {
        self.each(project_id, ids, |check| {
            check.answers_given.push(given.clone());
            Ok(())
        })
    }

    /// [`Self::complete`] for the answer that stands on each check.
    pub(crate) fn complete_answer(
        &self,
        project_id: &str,
        parts: &BTreeMap<String, CheckParts>,
    ) -> Result<(), CheckStoreError> {
        self.each(project_id, parts.keys(), |check| {
            let written = parts[&check.id].clone();
            standing_answer(check)?.parts = Some(written);
            Ok(())
        })
    }

    /// Say that the undo of the checks `ids`, or of the answers that stand on them, has begun. It is
    /// written before anything is taken back.
    pub(crate) fn begin_undo(
        &self,
        project_id: &str,
        ids: &[String],
        of_answer: bool,
        now: &str,
    ) -> Result<(), CheckStoreError> {
        self.each(project_id, ids, |check| {
            let begun = match of_answer {
                true => &mut standing_answer(check)?.undo_begun_at,
                false => &mut check.undo_begun_at,
            };
            begun.get_or_insert_with(|| now.to_string());
            Ok(())
        })
    }

    /// Take back the checks `ids`.
    pub(crate) fn take_back(
        &self,
        project_id: &str,
        ids: &[String],
        now: &str,
    ) -> Result<(), CheckStoreError> {
        self.each(project_id, ids, |check| {
            check.taken_back_at = Some(now.to_string());
            Ok(())
        })
    }

    /// Take back the answer that stands on each of `ids`: the check is open again.
    pub(crate) fn take_back_answer(
        &self,
        project_id: &str,
        ids: &[String],
        now: &str,
    ) -> Result<(), CheckStoreError> {
        self.each(project_id, ids, |check| {
            standing_answer(check)?.taken_back_at = Some(now.to_string());
            Ok(())
        })
    }

    /// Run `change` on every check of `ids` that is not taken back, all of them or none.
    fn each<'a>(
        &self,
        project_id: &str,
        ids: impl IntoIterator<Item = &'a String>,
        change: impl Fn(&mut CheckRecord) -> Result<(), CheckStoreError>,
    ) -> Result<(), CheckStoreError> {
        self.mutate(project_id, |checks| {
            let places: HashMap<String, usize> = checks
                .iter()
                .enumerate()
                .map(|(at, c)| (c.id.clone(), at))
                .collect();
            for id in ids {
                let at = places.get(id);
                let at = *at.ok_or_else(|| CheckStoreError::NotFound(id.clone()))?;
                let check = &mut checks[at];
                if !check.is_active() {
                    return Err(CheckStoreError::TakenBack);
                }
                change(check)?;
            }
            Ok(())
        })
    }

    /// Run `change` on a copy of the project's data, persist the copy and only then make it the
    /// mirror. A failure to persist leaves the mirror untouched.
    fn mutate<T>(
        &self,
        project_id: &str,
        change: impl FnOnce(&mut Vec<CheckRecord>) -> Result<T, CheckStoreError>,
    ) -> Result<T, CheckStoreError> {
        if self.is_corrupt(project_id) {
            return Err(CheckStoreError::Corrupt);
        }
        let mut guard = self.lock();
        let mut working = guard.get(project_id).cloned().unwrap_or_default();
        let out = change(&mut working.checks)?;
        working.version = FILE_VERSION;
        self.persist_locked(project_id, &working)?;
        guard.insert(project_id.to_string(), working);
        Ok(out)
    }

    /// Write one project's data atomically while the caller holds the lock.
    fn persist_locked(&self, project_id: &str, data: &ProjectChecks) -> std::io::Result<()> {
        let (Some(dir), Some(path)) = (self.dir.as_ref(), self.file_for(project_id)) else {
            return Ok(());
        };
        std::fs::create_dir_all(dir.as_path())?;
        let json = serde_json::to_vec(&StoredFileRef { project_id, data })
            .map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, &path)
    }
}

fn standing_answer(check: &mut CheckRecord) -> Result<&mut AnswerGiven, CheckStoreError> {
    check
        .answers_given
        .iter_mut()
        .rev()
        .find(|a| a.taken_back_at.is_none())
        .ok_or(CheckStoreError::TakenBack)
}

/// The highest number a check or a group of checks has.
fn highest(checks: &[CheckRecord]) -> usize {
    checks
        .iter()
        .filter_map(|c| {
            let number = c.id.strip_prefix("chk-")?;
            number.split('.').next()?.parse().ok()
        })
        .max()
        .unwrap_or(0)
}

/// The project files of `dir`, by name.
fn json_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files
}
