//! The value-aware seal sweep (#924), on the run's side: the record of the key values the secret
//! search found, kept in the run's ledger as keyed digests ([`camerata_secrets::KeyValueSet`],
//! never a value), the recording during an inspection, and the refusal every export gives when
//! text it is about to write still holds one of them.
//!
//! Pattern-by-pattern masking needs every producer of model-written text to route through the
//! right redactor; each gap (a model row quoting a key with no naming context, a run resumed with
//! the redaction switch flipped, a recovery phrase on a line with other text) failed open. The
//! sweep does not depend on any producer: it reads the finished text of each file a client or
//! the operator receives (the report's PDF, its data, the workbook, `json/inspection.json`, the
//! CSV and JSON datasets, the README, the triage log, the deep report) and refuses the export
//! when a recorded value is in it, in any encoding the search can normalize.
//!
//! Fail closed: an export of an inspection whose record is missing (saved by a build before this
//! sweep) or cannot be read is refused, naming why; it never passes unchecked. The one report
//! with nothing to check is one whose run never read a client file
//! ([`KeyValueRecord::NotSearched`]: a gated or crashed run, or a report built in a test).

use camerata_secrets::{KeyValueHit, KeyValueSet};
use serde::{Deserialize, Deserializer, Serialize};

pub mod backfill;
pub(crate) mod check_route;

/// The way out every fail closed refusal names (PO ruling on PR 969): the key-value check of the
/// saved inspection, which reads its code again with no model call (#1005,
/// [`backfill::ACTION_LABEL`] is its button). Never a rerun, which costs model money.
pub const KEY_VALUE_CHECK_WAY_OUT: &str = "It needs the key-value check first: choose Check this \
     inspection for key values in the app. The check reads the saved inspection's code again at the commit \
     it read, with no model call, and costs nothing; then export again.";

/// What a run knows about the key values its secret search found.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum KeyValueRecord {
    /// The run read no client file, so there is no value to look for. The default of a new
    /// ledger: every inspection that reads files replaces it ([`RunKeyValues::into_record`]).
    #[default]
    NotSearched,
    /// The digests of every value the search found (none is a valid, clean record).
    Recorded {
        set: KeyValueSet,
        /// Set when the record was made by the key-value check of a saved inspection
        /// ([`backfill`], #1005) instead of by the run itself: when, and the commits it read.
        /// A run's own record has none, and is saved exactly as before.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        backfill: Option<backfill::KeyValueBackfill>,
    },
    /// The report was saved by a build that did not record the values. What a saved ledger
    /// without the field loads as.
    SavedBeforeRecording,
    /// The record could not be made (no random digest key) or does not load.
    Unreadable { reason: String },
}

impl KeyValueRecord {
    /// What a saved ledger with no record loads as (`serde(default = ...)`).
    pub fn saved_before_recording() -> Self {
        KeyValueRecord::SavedBeforeRecording
    }

    /// The set an export must be checked against: `Ok(None)` when there is nothing to look for,
    /// `Err` with the plain sentence of the refusal when the values cannot be known.
    pub fn for_export(&self) -> Result<Option<&KeyValueSet>, String> {
        match self {
            KeyValueRecord::NotSearched => Ok(None),
            KeyValueRecord::Recorded { set, .. } if set.is_empty() => Ok(None),
            KeyValueRecord::Recorded { set, .. } => Ok(Some(set)),
            KeyValueRecord::SavedBeforeRecording => Err(format!(
                "This inspection was saved by a build that did not record the key values its \
                 secret search found, so no export of it can be checked for them yet. \
                 {KEY_VALUE_CHECK_WAY_OUT}"
            )),
            KeyValueRecord::Unreadable { reason } => Err(format!(
                "The key values recorded with this inspection cannot be read ({reason}), so no \
                 export of it can be checked for them yet. {KEY_VALUE_CHECK_WAY_OUT}"
            )),
        }
    }
}

/// The ledger's `key_values` field: a record that does not load becomes
/// [`KeyValueRecord::Unreadable`] rather than failing the whole report, so the report still opens
/// and every export of it refuses.
pub(crate) fn lenient<'de, D: Deserializer<'de>>(d: D) -> Result<KeyValueRecord, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(
        serde_json::from_value(value).unwrap_or_else(|e| KeyValueRecord::Unreadable {
            reason: format!("the saved record does not load: {e}"),
        }),
    )
}

/// The message for one hit: the kind and where the search found it, never the value.
pub fn hit_message(hit: &KeyValueHit) -> String {
    format!(
        "holds the {} the secret search found at {}; no file may ship a key value the search \
         found (value-aware seal sweep)",
        hit.origin.kind, hit.origin.source
    )
}

/// An export the sweep refused: the file it would have written and each place it holds a found
/// key value. Its `Display` is the plain sentence the operator sees; it never carries a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyValueRefusal {
    /// The file that was not written.
    pub file: String,
    /// `(where in the file, why)`, one per value and line.
    pub problems: Vec<(String, String)>,
}

impl std::fmt::Display for KeyValueRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} was not written: ", self.file)?;
        let parts: Vec<String> = self
            .problems
            .iter()
            .map(|(at, why)| format!("{at} {why}"))
            .collect();
        f.write_str(&parts.join("; "))
    }
}

impl std::error::Error for KeyValueRefusal {}

/// Refuse `text`, the whole of the file `file` an export is about to write, when the run's
/// record cannot be read or a recorded value is in it. The files outside the release gate (the
/// triage log, the deep report) go through here.
pub fn refuse_text(record: &KeyValueRecord, file: &str, text: &str) -> Result<(), KeyValueRefusal> {
    let set = match record.for_export() {
        Ok(None) => return Ok(()),
        Ok(Some(set)) => set,
        Err(why) => {
            return Err(KeyValueRefusal {
                file: file.to_string(),
                problems: vec![("(whole file)".to_string(), why)],
            })
        }
    };
    let problems: Vec<(String, String)> = set
        .find_in(text)
        .iter()
        .map(|hit| (format!("line {}", hit.line), hit_message(hit)))
        .collect();
    if problems.is_empty() {
        Ok(())
    } else {
        Err(KeyValueRefusal {
            file: file.to_string(),
            problems,
        })
    }
}

/// The values one inspection records, as it reads each repository: the run's set, or why it could
/// not be made. Every part of the pipeline that reads client text records into it or into a part
/// made by [`Self::part`].
#[derive(Debug)]
pub struct RunKeyValues {
    set: Result<KeyValueSet, String>,
}

impl RunKeyValues {
    /// A run's empty record under a new digest key.
    pub fn start() -> Self {
        Self {
            set: KeyValueSet::new().map_err(|e| e.to_string()),
        }
    }

    /// An empty part under the run's key, for a blocking task to record into and hand back to
    /// [`Self::merge`]. `None` when the run has no set (its record is already unreadable).
    pub fn part(&self) -> Option<KeyValueSet> {
        self.set.as_ref().ok().map(KeyValueSet::empty_like)
    }

    /// Add a part back. A part under another key makes the record unreadable: a value it holds
    /// would never be found, so the export must refuse rather than pass.
    pub fn merge(&mut self, part: Option<KeyValueSet>) {
        let (Ok(set), Some(part)) = (self.set.as_mut(), part) else {
            return;
        };
        if let Err(e) = set.merge(part) {
            self.set = Err(e.to_string());
        }
    }

    /// The values of a part of the run are unknown (a search task stopped before it finished):
    /// the record becomes unreadable, naming `reason`, so every export refuses.
    pub fn fail(&mut self, reason: String) {
        if self.set.is_ok() {
            self.set = Err(reason);
        }
    }

    /// Record every key value in `files` (`(path, text)`) of `repo`.
    pub fn record_files(&mut self, repo: &str, files: &[(String, String)]) {
        if let Ok(set) = self.set.as_mut() {
            for (path, text) in files {
                set.record_file(path, text, &format!("{repo}: {path}"));
            }
        }
    }

    /// The record the run's ledger keeps.
    pub fn into_record(self) -> KeyValueRecord {
        match self.set {
            Ok(set) => KeyValueRecord::Recorded {
                set,
                backfill: None,
            },
            Err(reason) => KeyValueRecord::Unreadable { reason },
        }
    }
}

/// Record every key value in the files the inspection does not read, when the deterministic pass
/// is off (an AI-only run) and for the key-value check of a saved inspection (#1005): the
/// over-limit and generated files, then the build output, vendored
/// code and lockfiles, by the same reader, ceilings and budgets as the secret search the
/// deterministic pass runs over them. A model's file tools can open these files, so their values
/// must be known even when no secret row is made. Nothing else is recorded: no row, no count, no
/// Coverage line. Returns the paths whose text was searched (the key-value check asks which
/// files it reached; a run ignores them). Blocking IO: call from `spawn_blocking`.
pub(crate) fn record_unread_files(
    part: &mut KeyValueSet,
    root: &std::path::Path,
    repo: &str,
    over_limit: &[String],
    sizes: &std::collections::HashMap<String, u64>,
    secret_only: &[crate::onboard::secret_only::SecretOnlyFile],
    used: &mut (u64, u64),
) -> Vec<String> {
    let mut searched = Vec::new();
    let (to_search, _over_budget) = crate::onboard::files::plan_secret_search(
        over_limit,
        sizes,
        &mut used.0,
        crate::onboard::files::MAX_SECRET_SEARCH_TOTAL_BYTES,
    );
    for rel in &to_search {
        if let crate::onboard::files::SecretRead::Text(text) =
            crate::onboard::files::read_for_secret_search(root, rel)
        {
            part.record_file(rel, &text, &format!("{repo}: {rel}"));
            searched.push(rel.clone());
        }
    }
    let found = crate::onboard::secret_only::search_recording(
        root,
        repo,
        secret_only,
        &crate::scan_ledger::SecretOnlyTotals::default(),
        &mut used.1,
        crate::onboard::secret_only::MAX_SECRET_ONLY_TOTAL_BYTES,
        Some(part),
    );
    searched.extend(found.searched);
    searched
}

#[cfg(test)]
#[path = "key_values_tests.rs"]
mod tests;
