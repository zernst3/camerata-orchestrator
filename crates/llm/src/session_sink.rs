//! Claude Code session bookkeeping for the CLI backend.
//!
//! Every `claude -p` call persists its whole conversation, prompt included, under
//! `~/.claude/projects/<cwd with "/" and "." replaced by "-">/<session id>.jsonl`. On a client
//! engagement that prompt contains client source, so "delete the client's source from this
//! machine" has to reach those files too (Zach, 2026-10-24: Camerata tags each call it makes
//! with a session id it chose, remembers the ids, and later deletes exactly those files).
//!
//! This module is the recording half: [`new_session_id`] mints the id handed to
//! `claude --session-id`, and a [`SessionSink`] attached to an [`crate::llm::Llm`] collects one
//! [`ModelSession`] per spawn. The sink records at SPAWN time, not on success, because a call
//! that times out or is killed has still written (part of) a session file.
//!
//! A sink can also keep the list ON DISK (#889): [`SessionSink::journaled`] appends one
//! [`ModelSession`] per line to a file and flushes it to the disk BEFORE the call is made, so a
//! run that is killed, crashes or fails before it saves an inspection still leaves the ids a
//! deletion needs. [`SessionSink::try_record`] reports a failed write, and the CLI backend then
//! makes no model call (fail closed). [`SessionSink::refusing`] is the sink of a run that has no
//! place to keep the list: every CLI call through it is refused.
//!
//! The deletion half lives in the server (`client_source`), which reads the recorded ids back
//! from the inspection entry and from these lists ([`read_session_list`]).
//!
//! Every write to a list and every deletion of it takes the list's lock ([`ListLock`], #940), so a
//! deletion's re-read and its removal are never split by a write.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

mod list_lock;
pub use list_lock::{
    calls_in_flight, calls_lock_path, hooks as list_hooks, list_lock_path, CallInFlight,
    DeleteLocks, ListLock, ListPoint, ListRole, CALLS_RUNNING_REFUSAL,
};

/// One Claude Code session Camerata created through a CLI-backend model call.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ModelSession {
    /// The UUID passed to `claude --session-id`; also the stem of the persisted `.jsonl` file.
    pub session_id: String,
    /// The working directory the call ran in (decides which `~/.claude/projects/<dir>` folder
    /// holds the file). The process cwd for single-shot calls, the repo for repo-read calls.
    pub cwd: String,
    /// RFC3339 UTC time the call was spawned.
    #[serde(default)]
    pub created_at: String,
}

/// The name of the session list inside a run's folder (one JSON [`ModelSession`] per line).
pub const SESSION_LIST_FILE: &str = "model-sessions.jsonl";

/// Where a sink keeps its list on disk.
#[derive(Debug, Clone)]
enum Journal {
    /// Appended to this file and flushed to the disk before the call is made. `create_folder`:
    /// whether a missing folder is created for it (a project's list under `model-sessions/`), or
    /// the write is refused (a run's list: only the run makes its folder, #940 round 1).
    File { path: PathBuf, create_folder: bool },
    /// There is nowhere to keep the list: every record is refused, with this reason.
    Refused(String),
}

/// A session could not be put on the run's list, so the call it belongs to must not be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionListError {
    /// Why, in plain words.
    reason: String,
    /// The list is being deleted right now (#1000): nothing is wrong with the folder, and the
    /// call can be made again once the delete has finished.
    deleting: bool,
}

impl SessionListError {
    /// The list could not be written or there is nowhere to keep it.
    pub fn unwritable(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            deleting: false,
        }
    }

    /// The list is being deleted right now (#1000 round 1).
    pub fn deleting(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            deleting: true,
        }
    }

    /// What the user does next, as one sentence: run it again after the delete, or make the
    /// state folder writable first.
    pub fn next_step(&self) -> &'static str {
        if self.deleting {
            "Run it again once the delete has finished."
        } else {
            "Make the state folder writable and run it again."
        }
    }
}

impl std::fmt::Display for SessionListError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for SessionListError {}

/// A shared, cloneable collector of [`ModelSession`]s. Attach one to an `Llm` with
/// `Llm::with_session_sink`; every clone of that `Llm` records into the same list.
#[derive(Debug, Clone, Default)]
pub struct SessionSink {
    inner: Arc<Mutex<Vec<ModelSession>>>,
    /// The list on disk, when the run keeps one (#889).
    journal: Option<Journal>,
    /// Whether the CLI reader keeps the records of each call's stdout stream here.
    capture_streams: bool,
    /// The records kept, by session id, in the order they were printed.
    streams: Arc<Mutex<std::collections::HashMap<String, Vec<String>>>>,
}

impl SessionSink {
    /// An empty sink.
    pub fn new() -> Self {
        Self::default()
    }

    /// A sink that also appends every session to the file at `path`, one JSON line each, and
    /// flushes it to the disk before the call is made (#889). The file is created on the first
    /// session; sessions already in it (an earlier attempt of the same run) stay.
    #[must_use]
    pub fn journaled(path: impl Into<PathBuf>) -> Self {
        Self {
            journal: Some(Journal::File {
                path: path.into(),
                create_folder: true,
            }),
            ..Self::default()
        }
    }

    /// A sink like [`Self::journaled`] whose list's folder must already exist: a run's list
    /// (`runs/<id>/model-sessions.jsonl`). The folder is never created: when a delete has removed
    /// the run, a write is refused and no call is made, so no session lands in a recreated folder
    /// that has no run record and that no delete would ever read (#940 round 1).
    #[must_use]
    pub fn journaled_in_existing_folder(path: impl Into<PathBuf>) -> Self {
        Self {
            journal: Some(Journal::File {
                path: path.into(),
                create_folder: false,
            }),
            ..Self::default()
        }
    }

    /// A sink for a run with nowhere to keep its list: every CLI call through it is refused with
    /// `why` before anything is sent (#889, fail closed).
    #[must_use]
    pub fn refusing(why: impl Into<String>) -> Self {
        Self {
            journal: Some(Journal::Refused(why.into())),
            ..Self::default()
        }
    }

    /// A sink that also keeps the stream-json records each call prints on stdout (every record
    /// but the partial-message events). For a caller that needs the tool trace of a call run with
    /// `--no-session-persistence`: the stream is the only place the trace exists.
    #[must_use]
    pub fn with_stream_capture() -> Self {
        Self {
            capture_streams: true,
            ..Self::default()
        }
    }

    /// Whether this sink keeps the stdout stream of each call.
    pub fn captures_streams(&self) -> bool {
        self.capture_streams
    }

    /// Keep one stream record (a raw line) of the call `session_id`.
    pub fn record_stream_line(&self, session_id: &str, line: &str) {
        self.streams
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(session_id.to_string())
            .or_default()
            .push(line.to_string());
    }

    /// The records kept for the call `session_id`, oldest first. `None` when none were kept
    /// (the sink does not capture, or the call printed no record).
    pub fn stream_lines(&self, session_id: &str) -> Option<Vec<String>> {
        self.streams
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(session_id)
            .cloned()
    }

    /// The records kept for the call `session_id` from position `from` on (0 = the first),
    /// oldest first. Empty when there are none past `from`. For a caller that watches a call
    /// while it runs and reads each record once.
    pub fn stream_lines_since(&self, session_id: &str, from: usize) -> Vec<String> {
        self.streams
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(session_id)
            .map(|lines| lines.iter().skip(from).cloned().collect())
            .unwrap_or_default()
    }

    /// Record one spawned session. A poisoned lock is recovered, never dropped: losing an id
    /// would leave a client's prompt on disk after "delete".
    pub fn record(&self, session: ModelSession) {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(session);
    }

    /// Record one spawned session, first on disk when the sink keeps a list there (#889): the
    /// line is written, flushed and synced to the disk, and only then does this return `Ok`, so
    /// a crash after the call is made cannot lose the id. An `Err` means the call must not be
    /// made. Without a list on disk this is [`Self::record`].
    ///
    /// The returned [`CallInFlight`] marks the call running on its list (#1000): hold it until the
    /// call's process is gone, so a deletion of the list waits for the session file it writes.
    pub fn try_record(&self, session: ModelSession) -> Result<CallInFlight, SessionListError> {
        let mut in_flight = CallInFlight::none();
        match &self.journal {
            None => {}
            Some(Journal::Refused(why)) => {
                return Err(SessionListError::unwritable(why.clone()));
            }
            Some(Journal::File {
                path,
                create_folder,
            }) => {
                // The list's lock (#940): one writer at a time, in this process or another, so two
                // lines never interleave, and never while a deletion re-reads and removes the list.
                let held = if *create_folder {
                    ListLock::for_writer(path)
                } else {
                    ListLock::for_writer_in_existing_folder(path)
                };
                let held = held.map_err(|e| {
                    SessionListError::unwritable(format!(
                        "the list of Claude Code sessions for this run could not be written to \
                         {} (its lock could not be taken: {e})",
                        path.display()
                    ))
                })?;
                // In flight before the id is listed (#1000): a call refused here leaves no id on
                // the list, and a deletion that waits for the calls waits for this one.
                let call = held.start_call().map_err(|e| {
                    if e.kind() == std::io::ErrorKind::WouldBlock {
                        SessionListError::deleting(format!(
                            "the list of Claude Code sessions at {} is being deleted right now",
                            path.display()
                        ))
                    } else {
                        SessionListError::unwritable(format!(
                            "the list of Claude Code sessions for this run could not be written \
                             to {} (its calls could not be marked: {e})",
                            path.display()
                        ))
                    }
                })?;
                append_synced(path, &session, *create_folder).map_err(|e| {
                    SessionListError::unwritable(format!(
                        "the list of Claude Code sessions for this run could not be written to \
                         {} ({e})",
                        path.display()
                    ))
                })?;
                in_flight = call;
            }
        }
        self.record(session);
        Ok(in_flight)
    }

    /// Every session recorded so far, oldest first. The sink keeps its contents.
    pub fn snapshot(&self) -> Vec<ModelSession> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

/// Append one session as a JSON line to `path` and sync it to the disk. A new file's folder is
/// created and synced too, so the file itself survives a crash.
fn append_synced(path: &Path, session: &ModelSession, create_folder: bool) -> std::io::Result<()> {
    let mut line = serde_json::to_string(session).map_err(std::io::Error::other)?;
    line.push('\n');
    let created = !path.exists();
    if create_folder {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
    }
    repair_tail(path)?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    list_lock::hooks::fire(path, ListPoint::Appending);
    file.write_all(line.as_bytes())?;
    file.flush()?;
    file.sync_all()?;
    if created {
        if let Some(dir) = path.parent() {
            std::fs::File::open(dir)?.sync_all()?;
        }
    }
    Ok(())
}

/// Make the file end in a newline before a line is appended. A write cut short by a crash leaves
/// a fragment with no newline; appended to as it is, the next session would join the fragment
/// and neither would read. A fragment that is a whole session (only the newline is missing) is
/// kept and ended; any other fragment is cut off (it was a call that was never made).
fn repair_tail(path: &Path) -> std::io::Result<()> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if bytes.is_empty() || bytes.ends_with(b"\n") {
        return Ok(());
    }
    let cut = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    let whole = serde_json::from_slice::<ModelSession>(&bytes[cut..]).is_ok();
    let file = std::fs::OpenOptions::new().write(true).open(path)?;
    if whole {
        let mut file = std::fs::OpenOptions::new().append(true).open(path)?;
        file.write_all(b"\n")?;
        file.sync_all()
    } else {
        file.set_len(cut as u64)?;
        file.sync_all()
    }
}

/// The sessions on the list at `path`, oldest first. A missing file is an empty list. Only the
/// LAST line may be unreadable (a write cut short by a crash, which is also a call that was
/// never made) and is then skipped. An unreadable line anywhere else, or any other read failure,
/// is an error, so a deletion never mistakes a damaged list for a complete one.
pub fn read_session_list(path: &Path) -> std::io::Result<Vec<ModelSession>> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let mut out = Vec::with_capacity(lines.len());
    for (i, l) in lines.iter().enumerate() {
        match serde_json::from_str::<ModelSession>(l) {
            Ok(s) => out.push(s),
            Err(_) if i + 1 == lines.len() && !text.ends_with('\n') => {}
            Err(e) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("line {} is not a session record ({e})", i + 1),
                ))
            }
        }
    }
    Ok(out)
}

/// A fresh random (version 4) UUID in the canonical 8-4-4-4-12 lowercase form, which is what
/// `claude --session-id` requires.
///
/// Built from `std`'s per-instance OS-seeded SipHash keys plus a process-wide counter and the
/// clock, so no dependency is added for one call site. Uniqueness is what matters here (a
/// collision would make two calls share one session file); the ids are not secrets.
pub fn new_session_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let half = |salt: u64| -> u64 {
        // A fresh `RandomState` draws new random keys for every hasher family, so the two
        // halves are independent even for identical inputs.
        let mut h = RandomState::new().build_hasher();
        h.write_u64(salt);
        h.write_u64(n);
        h.write_u128(nanos);
        h.write_u32(std::process::id());
        h.finish()
    };
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&half(0x9e37_79b9_7f4a_7c15).to_be_bytes());
    bytes[8..].copy_from_slice(&half(0xc2b2_ae3d_27d4_eb4f).to_be_bytes());
    // RFC 4122: version 4 in the high nibble of byte 6, variant 10xx in byte 8.
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// The current time as RFC3339 UTC (`2026-10-24T17:40:12Z`). Hand-rolled (civil-from-days) so
/// this crate needs no date dependency.
pub fn now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    rfc3339_from_unix(secs)
}

/// RFC3339 UTC for a Unix timestamp in seconds. Split out so the conversion is testable.
pub fn rfc3339_from_unix(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Howard Hinnant's `civil_from_days`.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        (rem % 3_600) / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_id_is_a_canonical_v4_uuid() {
        let id = new_session_id();
        assert_eq!(id.len(), 36, "{id}");
        let parts: Vec<&str> = id.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            [8, 4, 4, 4, 12]
        );
        assert!(id
            .chars()
            .all(|c| c == '-' || c.is_ascii_digit() || ('a'..='f').contains(&c)));
        assert!(parts[2].starts_with('4'), "version nibble: {id}");
        assert!(
            matches!(parts[3].chars().next(), Some('8' | '9' | 'a' | 'b')),
            "variant nibble: {id}"
        );
    }

    #[test]
    fn session_ids_do_not_repeat() {
        let ids: std::collections::HashSet<String> = (0..2_000).map(|_| new_session_id()).collect();
        assert_eq!(ids.len(), 2_000);
    }

    #[test]
    fn rfc3339_matches_known_instants() {
        assert_eq!(rfc3339_from_unix(0), "1970-01-01T00:00:00Z");
        // 2026-10-24T17:40:12Z
        assert_eq!(rfc3339_from_unix(1_792_863_612), "2026-10-24T17:40:12Z");
        // A leap day.
        assert_eq!(rfc3339_from_unix(951_782_400), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn sink_records_in_order_and_clones_share_the_list() {
        let sink = SessionSink::new();
        let other = sink.clone();
        sink.record(ModelSession {
            session_id: "a".into(),
            cwd: "/x".into(),
            created_at: String::new(),
        });
        other.record(ModelSession {
            session_id: "b".into(),
            cwd: "/y".into(),
            created_at: String::new(),
        });
        let ids: Vec<String> = sink.snapshot().into_iter().map(|s| s.session_id).collect();
        assert_eq!(ids, ["a", "b"]);
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("camerata-sink-{name}-{}", new_session_id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("model-sessions.jsonl")
    }

    fn session(id: &str) -> ModelSession {
        ModelSession {
            session_id: id.into(),
            cwd: "/x".into(),
            created_at: String::new(),
        }
    }

    #[test]
    fn a_cut_short_line_never_swallows_the_next_session() {
        let list = scratch("cut");
        let sink = SessionSink::journaled(&list);
        sink.try_record(session("a")).unwrap();
        // A crash mid-write leaves half a line with no newline.
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&list)
            .unwrap();
        f.write_all(b"{\"session_id\":\"half").unwrap();
        drop(f);
        SessionSink::journaled(&list)
            .try_record(session("b"))
            .unwrap();
        let ids: Vec<String> = read_session_list(&list)
            .unwrap()
            .into_iter()
            .map(|s| s.session_id)
            .collect();
        assert_eq!(ids, ["a", "b"]);
    }

    #[test]
    fn a_whole_last_line_without_a_newline_is_kept() {
        let list = scratch("tail");
        std::fs::write(&list, serde_json::to_string(&session("a")).unwrap()).unwrap();
        SessionSink::journaled(&list)
            .try_record(session("b"))
            .unwrap();
        let ids: Vec<String> = read_session_list(&list)
            .unwrap()
            .into_iter()
            .map(|s| s.session_id)
            .collect();
        assert_eq!(ids, ["a", "b"]);
    }

    #[test]
    fn an_unreadable_line_in_the_middle_is_an_error() {
        let list = scratch("mid");
        let good = serde_json::to_string(&session("a")).unwrap();
        std::fs::write(&list, format!("{good}\nnot json\n{good}\n")).unwrap();
        assert!(read_session_list(&list).is_err());
    }

    #[test]
    fn a_cut_short_last_line_is_tolerated_on_read() {
        let list = scratch("last");
        let good = serde_json::to_string(&session("a")).unwrap();
        std::fs::write(&list, format!("{good}\n{{\"session_id\":\"ha")).unwrap();
        assert_eq!(read_session_list(&list).unwrap().len(), 1);
    }
}
