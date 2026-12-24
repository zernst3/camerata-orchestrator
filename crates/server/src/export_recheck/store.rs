//! The holds the export re-check found, kept beside the reviewer's decisions (#559).
//!
//! A hold lives in the store, not only in the export that found it, so the review screens, the
//! export panel and the batch exclusion see it, and so the time it was FIRST recorded survives:
//! a decision releases a hold only when it was made after that time. One file per project,
//! written atomically (a temporary file renamed over the old one). A store with no directory is
//! in memory only (tests).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::FoundHold;
use crate::stamped::{Stamp, Stamped};

/// One recorded hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldRecord {
    /// When the hold was first recorded (RFC 3339, UTC). Kept while the hold stands.
    pub since: String,
    /// The cited file, for messages.
    #[serde(default)]
    pub path: String,
    pub reason: String,
    /// `path:line` of each absorbed place that is on an absent file.
    #[serde(default)]
    pub sites: Vec<String>,
}

/// What a [`RecheckHoldStore::sync`] changed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncOutcome {
    /// Holds the store did not have before, by site key.
    pub newly_held: Vec<FoundHold>,
    /// Holds the store had that the re-check no longer finds (the row is gone or fixed).
    pub released: usize,
    /// Every hold found, as recorded, with the time each was first recorded. Read under the same
    /// lock, so an export that marks its rows from this cannot miss a hold another export drops.
    pub records: BTreeMap<String, HoldRecord>,
}

#[derive(Serialize, Deserialize)]
struct ProjectFile {
    project: String,
    holds: BTreeMap<String, HoldRecord>,
}

/// File-backed holds, one file per project. `Clone` is a shallow handle. The holds sit behind a
/// [`Stamped`] lock, so the kept review ([`crate::kept_review`]) sees every change to them.
#[derive(Clone, Default)]
pub struct RecheckHoldStore {
    dir: Option<Arc<PathBuf>>,
    mem: Arc<Stamped<BTreeMap<String, BTreeMap<String, HoldRecord>>>>,
}

impl RecheckHoldStore {
    /// An empty, non-persisted store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Open `dir`, loading every project file in it, and persist every change back. A file that
    /// does not parse is moved aside to `<name>.corrupt`: the project's holds are then found again
    /// at the next export, with a NEW first-recorded time, so only a decision made after that
    /// releases them (the safe direction).
    pub fn at(dir: PathBuf) -> Self {
        let mut mem = BTreeMap::new();
        if let Ok(read) = std::fs::read_dir(&dir) {
            let mut files: Vec<PathBuf> = read
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .collect();
            files.sort();
            for path in files {
                let parsed = std::fs::read(&path)
                    .ok()
                    .and_then(|b| serde_json::from_slice::<ProjectFile>(&b).ok());
                match parsed {
                    Some(file) => {
                        mem.insert(file.project, file.holds);
                    }
                    None => {
                        let aside = path.with_extension("json.corrupt");
                        tracing::warn!(
                            "re-check holds file {} did not parse; moved aside",
                            path.display()
                        );
                        let _ = std::fs::rename(&path, aside);
                    }
                }
            }
        }
        Self {
            dir: Some(Arc::new(dir)),
            mem: Arc::new(Stamped::new(mem)),
        }
    }

    /// The file of `project`'s holds, when the store is file-backed.
    pub fn file_for(&self, project: &str) -> Option<PathBuf> {
        self.dir
            .as_ref()
            .map(|d| d.join(format!("{}.json", crate::inspections::file_stem(project))))
    }

    /// Forget the in-memory holds of `project` (deletion of the project's data).
    pub fn forget_project(&self, project: &str) {
        self.mem.lock().remove(project);
    }

    /// The stamp of the last change to any project's holds. A re-check that finds what was already
    /// recorded changes nothing and keeps it.
    pub(crate) fn stamp(&self) -> Stamp {
        self.mem.stamp()
    }

    /// The recorded holds of `project`, by site key.
    pub fn get(&self, project: &str) -> BTreeMap<String, HoldRecord> {
        self.mem.lock().get(project).cloned().unwrap_or_default()
    }

    /// Make the recorded holds of `project` exactly `found`: a hold the store already had keeps
    /// the time it was first recorded unless its reason changed or it grew an absent place (it
    /// then counts as new); a new one is recorded at `now`; one no longer found is
    /// dropped. Persisted before the mirror changes; an error leaves the store as it was.
    pub fn sync(
        &self,
        project: &str,
        found: &[FoundHold],
        now: &str,
    ) -> Result<SyncOutcome, String> {
        let mut mem = self.mem.lock();
        let old = mem.get(project).cloned().unwrap_or_default();
        let mut next: BTreeMap<String, HoldRecord> = BTreeMap::new();
        let mut newly_held = Vec::new();
        for hold in found {
            let since = match old.get(&hold.key) {
                // A hold that grew a place or changed its reason is a new finding about the row:
                // the decisions made before it did not know of it.
                Some(existing)
                    if existing.reason == hold.reason
                        && hold.sites.iter().all(|s| existing.sites.contains(s)) =>
                {
                    existing.since.clone()
                }
                _ => {
                    newly_held.push(hold.clone());
                    now.to_string()
                }
            };
            next.insert(
                hold.key.clone(),
                HoldRecord {
                    since,
                    path: hold.path.clone(),
                    reason: hold.reason.clone(),
                    sites: hold.sites.clone(),
                },
            );
        }
        let released = old.keys().filter(|k| !next.contains_key(*k)).count();
        if next != old {
            self.persist(project, &next)?;
            if next.is_empty() {
                mem.remove(project);
            } else {
                mem.insert(project.to_string(), next.clone());
            }
        }
        Ok(SyncOutcome {
            newly_held,
            released,
            records: next,
        })
    }

    fn persist(&self, project: &str, holds: &BTreeMap<String, HoldRecord>) -> Result<(), String> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        std::fs::create_dir_all(dir.as_path()).map_err(|e| format!("{}: {e}", dir.display()))?;
        let stem = crate::inspections::file_stem(project);
        let path = dir.join(format!("{stem}.json"));
        let tmp = dir.join(format!("{stem}.json.tmp"));
        let body = serde_json::to_vec_pretty(&ProjectFile {
            project: project.to_string(),
            holds: holds.clone(),
        })
        .map_err(|e| e.to_string())?;
        std::fs::write(&tmp, body).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))
    }
}
