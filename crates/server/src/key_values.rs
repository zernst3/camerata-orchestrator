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

use std::collections::HashSet;

use camerata_secrets::{KeyValueHit, KeyValueSet};
use serde::{Deserialize, Deserializer, Serialize};

pub mod backfill;
pub(crate) mod check_route;
mod history;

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

/// The `refused` (and `gate`) value of the answer to a send the check refused (#1006): how a
/// client tells this refusal from the client-delivery one (`client_delivery::REFUSED`).
pub const SEND_REFUSED: &str = "key_values";

impl KeyValueRefusal {
    /// The JSON body of a refused send (#1006): `{ ok: false, refused: "key_values", gate:
    /// "key_values", message, error, problems }`, the shape the client-delivery refusal has, so
    /// every control that shows that notice shows this sentence the same way. Never a value.
    pub fn send_body(&self) -> serde_json::Value {
        let problems: Vec<serde_json::Value> = self
            .problems
            .iter()
            .map(|(at, why)| serde_json::json!({ "file": self.file, "location": at, "message": why }))
            .collect();
        serde_json::json!({
            "ok": false,
            "refused": SEND_REFUSED,
            "gate": SEND_REFUSED,
            "message": self.to_string(),
            "error": self.to_string(),
            "problems": problems,
        })
    }

    /// `409 Conflict` with [`Self::send_body`]: the status the client-delivery refusal answers
    /// with, so a control that reads a 409 as a refusal reads this one too.
    pub fn send_response(&self) -> axum::response::Response {
        use axum::response::IntoResponse;
        (
            axum::http::StatusCode::CONFLICT,
            axum::Json(self.send_body()),
        )
            .into_response()
    }
}

/// The text of an issue or a pull request as the check reads it: the title, then the body on the
/// next line, so a value split between the two is still one value.
pub fn titled(title: &str, body: &str) -> String {
    format!("{title}\n{body}")
}

/// Why a send refuses while an inspection file cannot be read (#1006, fail closed).
/// Removing the file clears it at once; a repaired file put back is read at the next start.
pub const UNREAD_FILE_WHY: &str = "could not be read, so the text cannot be checked against the \
     key values its inspections found. Remove the file if those inspections are not needed, or \
     repair it, put it back under its .json name and restart Camerata, then send again";

/// Why a send refuses while a project file in the inspections folder has not been read: one put
/// back, repaired or copied in while the app runs (#1006 review round 2). Its inspections are
/// read only when Camerata starts.
pub const NOT_READ_FILE_WHY: &str = "has not been read since Camerata started, so the text \
     cannot be checked against the key values its inspections found. Camerata reads it when it \
     starts: restart Camerata, or remove the file if those inspections are not needed, then \
     send again";

/// The text of files about to be written to a code host as the check reads it: each file's path,
/// then its content, one after another.
pub fn files_text(files: &[(String, String)]) -> String {
    files
        .iter()
        .map(|(path, content)| format!("{path}\n{content}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every string of `value` (object keys included), one per line: the text of a structured send
/// (a tracker status report) as the check reads it, whatever the tracker renders from it.
pub fn strings_of(value: &serde_json::Value) -> String {
    fn walk(value: &serde_json::Value, out: &mut Vec<String>) {
        match value {
            serde_json::Value::String(text) => out.push(text.clone()),
            serde_json::Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            serde_json::Value::Object(map) => {
                for (key, v) in map {
                    out.push(key.clone());
                    walk(v, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(value, &mut out);
    out.join("\n")
}

/// The refusal inside `err`, when a send primitive raised one (so a route answers with the
/// sentence instead of a generic failure).
pub fn send_refusal_in(err: &anyhow::Error) -> Option<&KeyValueRefusal> {
    err.downcast_ref::<KeyValueRefusal>()
}

/// A saved inspection with no key list a send can be checked against, and the route of the
/// key-value check that makes one for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Unchecked {
    pub name: String,
    pub route: String,
}

/// Every saved inspection every send is refused on until it has been checked for key values:
/// each saved entry with no readable record, earlier ones included, and a project's last scan
/// that no saved entry holds. One run kept twice is listed twice, as each copy is checked.
pub fn unchecked_inspections(state: &crate::AppState) -> Vec<Unchecked> {
    let name = |project_id: &str| {
        state
            .projects
            .get(project_id)
            .map_or_else(|| project_id.to_string(), |p| p.name)
    };
    let mut out = Vec::new();
    let mut saved: HashSet<(String, String)> = HashSet::new();
    state.inspections.for_each_entry(|entry| {
        saved.insert((entry.project_id.clone(), entry.started_at.clone()));
        if entry.report.ledger.key_values().for_export().is_err() {
            out.push(Unchecked {
                name: format!(
                    "the inspection of {} started {}",
                    name(&entry.project_id),
                    entry.started_at
                ),
                route: check_route::route_for_inspection(&entry.project_id, &entry.id),
            });
        }
    });
    let last = state.last_scan.lock().unwrap_or_else(|e| e.into_inner());
    for (project_id, report) in last.iter() {
        let held = saved.contains(&(project_id.clone(), report.provenance.started_at.clone()));
        if !held && report.ledger.key_values().for_export().is_err() {
            out.push(Unchecked {
                name: format!("the last inspection of {}", name(project_id)),
                route: check_route::route_for(project_id),
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Every key value list this machine holds (#1006): the record of every saved inspection of every
/// project, of each project's last completed scan and of the most recent scan. The check every
/// text the app sends to a code host passes before the request is built
/// ([`Self::refuse_send`]).
///
/// The lists of ALL inspections are read, not only those of the project whose repository
/// receives the text: client text reaches an issue, a comment or a pull request of an internal
/// repository by being copied there (a client engagement's own repository is refused whole by
/// `client_delivery`), so a check limited to the receiving project would never see a client's
/// key. Each list is read under its store's lock; nothing is cloned.
#[derive(Clone)]
pub struct FoundKeyValues {
    source: FoundSource,
}

#[derive(Clone)]
enum FoundSource {
    /// The app's stores.
    App(Box<crate::AppState>),
    /// Fixed records `(where the record is, record)`, for tests of the primitives.
    #[cfg(test)]
    Records(Vec<(String, KeyValueRecord)>),
}

impl FoundKeyValues {
    /// The lists `state` holds.
    pub fn of(state: &crate::AppState) -> Self {
        Self {
            source: FoundSource::App(Box::new(state.clone())),
        }
    }

    /// No list at all: a machine with no inspection. Tests of the primitives only.
    #[cfg(test)]
    pub fn none() -> Self {
        Self {
            source: FoundSource::Records(Vec::new()),
        }
    }

    /// Fixed records `(where, record)`. Tests of the primitives only.
    #[cfg(test)]
    pub fn records(records: Vec<(String, KeyValueRecord)>) -> Self {
        Self {
            source: FoundSource::Records(records),
        }
    }

    /// THE check before text leaves for a code host (#1006): refuse `text`, the whole of what
    /// `what` (`"The comment"`) would send, when a found key value is in it or when any list
    /// cannot be read (fail closed). It is the seal sweep's own check ([`refuse_text`]), run once
    /// per list; a refusal names the line, the kind of value and where the search found it, or
    /// the inspection whose list cannot be read. Never the value.
    pub fn refuse_send(&self, what: &str, text: &str) -> Result<(), KeyValueRefusal> {
        let mut problems: Vec<(String, String)> = Vec::new();
        let mut check = |label: &dyn Fn() -> String, record: &KeyValueRecord| {
            #[cfg(test)]
            send_work::note_list_read();
            if let Err(refusal) = refuse_text(record, what, text) {
                for (at, why) in refusal.problems {
                    // A list that cannot be read is named by its inspection: "(whole file)" says
                    // nothing about which one needs the key-value check.
                    let at = if record.for_export().is_err() {
                        label()
                    } else {
                        at
                    };
                    if !problems.iter().any(|(a, w)| *a == at && *w == why) {
                        problems.push((at, why));
                    }
                }
            }
        };
        match &self.source {
            FoundSource::App(state) => {
                let name = |project_id: &str| {
                    state
                        .projects
                        .get(project_id)
                        .map_or_else(|| project_id.to_string(), |p| p.name)
                };
                // One run's list is read once, wherever it is kept. A copy of the run whose list
                // differs (a recheck kept beside an exported inspection, a resumed run imported
                // again) is read as well: only the same run with the same list is skipped.
                let mut seen: Vec<(String, KeyValueRecord)> = Vec::new();
                let mut first = |report: &crate::onboard::ScanReport| match &report.run_id {
                    Some(id) => {
                        let record = report.ledger.key_values();
                        if seen.iter().any(|(i, r)| i == id && r == record) {
                            false
                        } else {
                            seen.push((id.clone(), record.clone()));
                            true
                        }
                    }
                    None => true,
                };
                state.inspections.for_each_entry(|entry| {
                    if first(&entry.report) {
                        check(
                            &|| {
                                format!(
                                    "(the inspection of {} started {})",
                                    name(&entry.project_id),
                                    entry.started_at
                                )
                            },
                            entry.report.ledger.key_values(),
                        );
                    }
                });
                {
                    let last = state.last_scan.lock().unwrap_or_else(|e| e.into_inner());
                    for (project_id, report) in last.iter() {
                        if first(report) {
                            check(
                                &|| format!("(the last inspection of {})", name(project_id)),
                                report.ledger.key_values(),
                            );
                        }
                    }
                }
                let recent = state.recent_scan.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(report) = recent.as_ref() {
                    if first(report) {
                        check(
                            &|| "(the most recent inspection)".to_string(),
                            report.ledger.key_values(),
                        );
                    }
                }
                drop(recent);
                // A file the store could not read holds inspections whose key values are
                // unknown: refuse (fail closed), naming the file, never its content.
                for name in state.inspections.unread_files() {
                    let at = if name.ends_with(".json")
                        || name.ends_with(crate::inspections::SET_ASIDE_SUFFIX)
                    {
                        format!("(the inspection file {name})")
                    } else {
                        format!("({name})")
                    };
                    if !problems.iter().any(|(a, _)| *a == at) {
                        problems.push((at, UNREAD_FILE_WHY.to_string()));
                    }
                }
                // A project file put in the folder while the app runs: its inspections are not
                // in memory until Camerata restarts and reads it.
                for name in state.inspections.files_not_read() {
                    let at = format!("(the inspection file {name})");
                    if !problems.iter().any(|(a, _)| *a == at) {
                        problems.push((at, NOT_READ_FILE_WHY.to_string()));
                    }
                }
            }
            #[cfg(test)]
            FoundSource::Records(records) => {
                for (label, record) in records {
                    check(&|| label.clone(), record);
                }
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(KeyValueRefusal {
                file: what.to_string(),
                problems,
            })
        }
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

/// Test counts of the work of one send and of the list, on this thread: the saved lists read, and
/// the reports copied out of a store.
#[cfg(test)]
pub(crate) mod send_work {
    use std::cell::Cell;

    thread_local! {
        static LISTS_READ: Cell<usize> = const { Cell::new(0) };
        static REPORTS_COPIED: Cell<usize> = const { Cell::new(0) };
    }

    pub(crate) fn note_list_read() {
        LISTS_READ.with(|n| n.set(n.get() + 1));
    }

    pub(crate) fn note_reports_copied(count: usize) {
        REPORTS_COPIED.with(|n| n.set(n.get() + count));
    }

    /// `(lists read, reports copied)` since the last call.
    pub(crate) fn take() -> (usize, usize) {
        (
            LISTS_READ.with(|n| n.replace(0)),
            REPORTS_COPIED.with(|n| n.replace(0)),
        )
    }
}

#[cfg(test)]
#[path = "key_values_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "key_values_send_tests.rs"]
mod send_tests;
