//! The command line transport for the agent finder (internal fixture runs only).
//!
//! One call is one `claude -p` run through the existing [`crate::llm::Llm`] command line path
//! (the model-input chokepoint, the key scrub and the retry policy all apply). The room is
//! written to an engine-owned folder under the run's state folder, never inside a repository:
//! the repository's files under `code/`, the room's own files (`_camerata/`) beside it. The
//! session runs with the room's root as its working directory and loads the project's settings
//! only, so a client's own `.claude/` or `.mcp.json` (under `code/`) is just a file to review.
//! The model reads and writes only inside the room. Output files are read back from the folder's
//! `_camerata/out/`. The trace is read from the stream-json records the call prints on stdout
//! (the call keeps no session file). A stream that cannot be found fails the piece: coverage is
//! never assumed.
//!
//! The cli backend is internal only: a client engagement is refused here, before a room is
//! written, because the session data would hold the client's code. For that reason its tool
//! results and send-again text are not fenced under a frame token (the API transport's `serve`
//! does, in `api_agent.rs`): the files it serves are the operator's own fixtures. It shares no
//! `serve` with the API transport, and a client engagement never reaches it
//! (`a_client_engagement_is_refused_before_a_room_is_written_or_the_program_started` pins that).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use super::own_files::{ClaudeFolders, ScratchNotes};
use super::room::{CHECKLIST_PATH, CODE_DIR, MAX_GREP_HITS, NOTES_PATH, OUT_DIR, RESERVED_DIR};
use super::{
    AgentRun, AgentStop, ConversationHandle, FollowUp, PieceAgent, PieceLimits, Room, ToolEvent,
    TurnUsage,
};
use crate::llm::{Llm, LlmRequest, SessionSink, ROOM_TOOLS};

/// The lines a Read returns when the call names no `limit` (the tool's own default).
const DEFAULT_READ_LINES: usize = 2_000;

/// The largest message a follow-up carries inline. A bigger one lists the files and leaves the
/// agent to read them from the folder (a process argument has a size limit).
const MAX_INLINE_BYTES: usize = 400_000;

/// How often a running call is checked for new stream records. A record that shows the model at
/// work moves the run's activity clock, so the live view's stall warning (two minutes of
/// silence) never fires over a piece that is working (#195).
const PROGRESS_TICK: Duration = Duration::from_secs(15);

/// What the agent is told about the layout, after the brief or the follow-up message.
const LAYOUT_NOTE: &str = "The files of this part are in the folder `code/`. Every path in these instructions (in `_camerata/context/tree.txt`, `neighbours.md` and `context-files.txt`, and the `path` of a problem, a lead and `unread.json`) is relative to `code/`, so the file `src/a.rs` is `code/src/a.rs` on disk. The `_camerata/` folder is beside `code/`, not inside it.";

/// What a call on the room at `dir` is asked: the rule on paths and notes, `prompt`, then
/// [`LAYOUT_NOTE`]. Agents have named a checklist one folder too high, and with a large part they
/// keep notes nearly every time, in the scratch folder Claude Code advises them to use. Each time the
/// whole part was lost, so the rule comes first and says that the advice does not hold here. The
/// paths are new for every call: this text is no part of the brief or of a stored answer's key.
fn asked(prompt: &str, dir: &Path, has_checklist: bool) -> String {
    let dir = dir.display();
    let checklist = if has_checklist {
        format!(" The checklist is `{dir}/{CHECKLIST_PATH}`.")
    } else {
        String::new()
    };
    format!(
        "Before you start, one rule on files. Your folder is `{dir}`.{checklist} Read, search and \
         write only inside your folder. One path outside it, even a mistyped one, makes this whole \
         part worthless and all its work is thrown away. If you want to keep notes or track your \
         progress, the only place for it is `{dir}/{NOTES_PATH}`. You may also have been told of a \
         scratchpad directory or another folder for temporary files: that advice does not hold for \
         this task, so never use that folder. Nobody reads your notes, so what you are asked to \
         write still belongs in its own file.\n\n{prompt}\n\n{LAYOUT_NOTE} Notes of your own go to \
         `{NOTES_PATH}` and nowhere else."
    )
}

/// What the stop of a call begins with when the agent named a path outside its review room. The run
/// starts such a part again once (`run/second_attempt.rs`).
pub(super) const OUTSIDE_ROOM_PREFIX: &str = "the agent used a path outside the review room ";

/// Whose work the call is. The command line backend is for internal runs only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngagementKind {
    Internal,
    Client,
}

/// The command line transport.
#[derive(Debug, Clone)]
pub struct CliPieceAgent {
    pub(crate) model: String,
    /// An engine-owned folder under the run's state folder; never inside a client's repository.
    pub(crate) work_dir: PathBuf,
    /// The `claude` program to run. `None` = the engine's one resolver
    /// (applied where the process is spawned, in `camerata-llm`).
    program: Option<PathBuf>,
    engagement: EngagementKind,
    /// The wall-clock bound of one call. `None` = the piece limits' own bound.
    wall_clock: Option<Duration>,
    /// Where the stream records of each call are kept as JSON lines: outside every room, so the
    /// agent can neither read nor edit them. `None` = not kept.
    trace_dir: Option<PathBuf>,
    /// The calls made so far, to number the trace files.
    calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// The run's meter: a call's progress moves the activity clock of the job it follows.
    /// `None` = nobody watches (a run outside the app).
    clock: Option<ActivityClock>,
    /// How often a running call is checked for progress ([`PROGRESS_TICK`] in a run).
    progress_tick: Duration,
    /// What passes the bound in a test, in place of the timer (see [`CallDeadline`]).
    #[cfg(test)]
    deadline: Option<CallDeadline>,
}

/// The run's meter, as the transport uses it: only to say the run is moving.
#[derive(Clone)]
struct ActivityClock(std::sync::Arc<crate::ai_audit::UsageMeter>);

impl std::fmt::Debug for ActivityClock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ActivityClock")
    }
}

/// A test's stand-in for the timer that ends a call at its wall-clock bound: given the bound and
/// the call's stream sink, a future that completes when the bound is to count as passed. A test
/// uses it to pass the bound at a fixed point of the call (after the stand-in program's records
/// were read), so the outcome follows from the order of events and not from how busy the machine
/// is. Production never has one: its bound is `tokio::time::timeout`.
#[cfg(test)]
#[derive(Clone)]
pub(crate) struct CallDeadline(
    pub(crate)  std::sync::Arc<
        dyn Fn(Duration, SessionSink) -> futures::future::BoxFuture<'static, ()> + Send + Sync,
    >,
);

#[cfg(test)]
impl std::fmt::Debug for CallDeadline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CallDeadline(..)")
    }
}

/// The call ran past its wall-clock bound and was dropped (its child process killed).
#[derive(Debug)]
struct BoundPassed;

impl CliPieceAgent {
    pub fn new(model: impl Into<String>, work_dir: PathBuf, engagement: EngagementKind) -> Self {
        Self {
            model: model.into(),
            work_dir,
            program: None,
            engagement,
            wall_clock: None,
            trace_dir: None,
            calls: std::sync::Arc::default(),
            clock: None,
            progress_tick: PROGRESS_TICK,
            #[cfg(test)]
            deadline: None,
        }
    }

    /// Note the progress of every call on the run's meter (the activity clock of the job it
    /// follows), as the API transport records each turn there.
    #[must_use]
    pub fn with_meter(mut self, meter: std::sync::Arc<crate::ai_audit::UsageMeter>) -> Self {
        self.clock = Some(ActivityClock(meter));
        self
    }

    /// Check a running call for progress every `tick` instead of [`PROGRESS_TICK`].
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_progress_tick(mut self, tick: Duration) -> Self {
        self.progress_tick = tick;
        self
    }

    /// Run this `claude` program (the desktop app ships a newer one than a terminal install).
    #[must_use]
    pub fn with_program(mut self, program: PathBuf) -> Self {
        self.program = Some(program);
        self
    }

    /// Keep the stdout stream records of every call as JSON lines in `dir` (outside every room).
    #[must_use]
    pub fn with_trace_dir(mut self, dir: PathBuf) -> Self {
        self.trace_dir = Some(dir);
        self
    }

    /// Write the stream records of this call, every attempt in order, to
    /// `<trace dir>/<piece>-<call n>.jsonl`. Best effort: a trace that cannot be written never
    /// fails the call.
    fn keep_trace(&self, room: &Room, sink: &SessionSink, session_ids: &[String]) {
        let Some(dir) = &self.trace_dir else {
            return;
        };
        let n = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let piece = if room.extra_files().is_empty() {
            room.piece_files().first().cloned().unwrap_or_default()
        } else {
            "joints".to_string()
        };
        let piece: String = piece
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let piece = if piece.is_empty() {
            "room".to_string()
        } else {
            piece
        };
        let mut text = String::new();
        for id in session_ids {
            for line in sink.stream_lines(id).unwrap_or_default() {
                text.push_str(&line);
                text.push('\n');
            }
        }
        if std::fs::create_dir_all(dir).is_ok() {
            let _ = std::fs::write(dir.join(format!("{piece}-{n}.jsonl")), text);
        }
    }

    /// Bound one call to `bound` of wall-clock time instead of the piece limits' own bound.
    #[must_use]
    pub fn with_wall_clock(mut self, bound: Duration) -> Self {
        self.wall_clock = Some(bound);
        self
    }

    /// Pass the wall-clock bound when `deadline` completes instead of on the timer (tests only).
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_deadline(mut self, deadline: CallDeadline) -> Self {
        self.deadline = Some(deadline);
        self
    }

    /// A test's own deadline for the bound of one call, when one is set. Never in production:
    /// there the bound is `tokio::time::timeout`.
    fn test_deadline(
        &self,
        bound: Duration,
        sink: &SessionSink,
    ) -> Option<futures::future::BoxFuture<'static, ()>> {
        #[cfg(test)]
        if let Some(CallDeadline(at)) = &self.deadline {
            return Some(at(bound, sink.clone()));
        }
        let _ = (bound, sink);
        None
    }

    /// A client engagement may not use this backend: its session data would hold client code.
    /// Checked before anything is written or started.
    fn refuse_client(&self) -> anyhow::Result<()> {
        if self.engagement == EngagementKind::Client {
            anyhow::bail!(
                "the command line backend is for internal runs only: a client engagement is \
                 refused here, before any room is written, because its session data would hold \
                 the client's code"
            );
        }
        Ok(())
    }

    /// One call on `room`: write it out, run the program, read everything back. `prior` holds
    /// the output files already written by earlier steps (they are put in the folder so the
    /// agent can see them and only new or changed files come back).
    async fn call(
        &self,
        room: &Room,
        prompt: String,
        prior: &BTreeMap<String, String>,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        // Everything before the program starts is an `Err`: nothing was sent.
        self.refuse_client()?;
        std::fs::create_dir_all(&self.work_dir)?;
        let dir = self.work_dir.join(format!(
            "room-{}",
            camerata_llm::session_sink::new_session_id()
        ));
        std::fs::create_dir_all(&dir)?;
        room.materialize_under_code(&dir)?;
        for (path, text) in prior {
            let target = dir.join(path);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(target, text)?;
        }
        let resolved = std::fs::canonicalize(&dir)?;
        let long_lines = room.long_lines();

        // The sink keeps the stdout stream of each attempt: the call keeps no session file.
        let sink = SessionSink::with_stream_capture();
        // The command line transport never uses an API key: the keyless command line constructor.
        let mut llm = Llm::from_env().with_session_sink(sink.clone());
        // Each content event of the call's stream moves the run's activity clock as it arrives
        // (#984): one turn that writes for minutes is the model at work, not a stall. The
        // records read below (`noting_progress`) cover the tool results between turns.
        if let Some(ActivityClock(meter)) = &self.clock {
            llm = llm.with_turn_progress(meter.turn_progress());
        }
        let has_checklist = room.paths().iter().any(|p| p == CHECKLIST_PATH);
        let request = LlmRequest::new(asked(&prompt, &resolved, has_checklist))
            .with_model(self.model.clone())
            .with_repo_read(&resolved)
            .with_room_output(&resolved, self.program.clone())
            .with_room_max_turns(limits.max_turns);
        let bound = self.wall_clock.unwrap_or_else(|| limits.wall_clock());
        // The child is killed when the future is dropped (`kill_on_drop`), so a call that passes
        // the bound is stopped, not left running. Production uses `tokio::time::timeout`, whose
        // timer is checked even when the call never yields (a child that floods its output
        // without pause cannot starve it). Only a test's own deadline is raced with a `select!`,
        // the call polled first as `timeout` does. Inside the bound, the call's stream moves the
        // run's activity clock while it runs (`noting_progress`).
        let call = noting_progress(
            self.clock.as_ref(),
            &sink,
            self.progress_tick,
            llm.complete(request),
        );
        let reply = match self.test_deadline(bound, &sink) {
            None => tokio::time::timeout(bound, call)
                .await
                .map_err(|_| BoundPassed),
            Some(deadline) => tokio::select! {
                biased;
                reply = call => Ok(reply),
                () = deadline => Err(BoundPassed),
            },
        };

        let sessions = sink.snapshot();
        self.keep_trace(
            room,
            &sink,
            &sessions
                .iter()
                .map(|s| s.session_id.clone())
                .collect::<Vec<_>>(),
        );
        let mut roots = vec![resolved.clone(), dir.clone()];
        roots.dedup();
        // One parse for each attempt; `None` = the attempt printed no record we can read.
        let parsed: Vec<Option<ParsedSession>> = sessions
            .iter()
            .map(|s| {
                sink.stream_lines(&s.session_id)
                    .filter(|lines| !lines.is_empty())
                    .map(|lines| parse_session(&lines.join("\n"), &roots, &long_lines))
            })
            .collect();
        let finished_ok = matches!(reply, Ok(Ok(_)));

        // The reads of the reply that was accepted: the last attempt's only. An earlier attempt
        // failed and its reads were not part of the reply that came back.
        let mut trace = Vec::new();
        let mut outside: Vec<String> = parsed
            .iter()
            .flatten()
            .flat_map(|p| p.outside.iter().cloned())
            .collect();
        outside.sort();
        outside.dedup();
        if finished_ok {
            if let Some(Some(last)) = parsed.last() {
                trace.clone_from(&last.trace);
            }
        } else {
            trace = parsed
                .iter()
                .flatten()
                .flat_map(|p| p.trace.clone())
                .collect();
        }

        let mut outputs = collect_outputs(&resolved);
        outputs.retain(|path, text| prior.get(path) != Some(text));
        let handle = sessions
            .last()
            .map(|s| ConversationHandle::new(s.session_id.clone()))
            .unwrap_or_default();

        let turn_limit_hit = parsed.iter().flatten().any(|p| {
            p.result
                .as_ref()
                .is_some_and(|r| r.subtype == "error_max_turns")
        });
        let (usage, mut stop) = match reply {
            Ok(Ok(resp)) => (
                vec![TurnUsage {
                    input_tokens: resp.input_tokens.unwrap_or(0),
                    output_tokens: resp.output_tokens.unwrap_or(0),
                    cache_read_input_tokens: resp.cache_read_input_tokens,
                    cache_creation_input_tokens: resp.cache_creation_input_tokens,
                    cost_usd: resp.cost_usd,
                }],
                AgentStop::Finished,
            ),
            other => {
                let stop = match other {
                    Err(BoundPassed) => AgentStop::Failed(format!(
                        "the call passed its wall-clock bound of {} seconds and was stopped",
                        bound.as_secs()
                    )),
                    Ok(Err(e)) if camerata_llm::llm::is_refusal(&e) => {
                        AgentStop::Refused(format!("{e:#}"))
                    }
                    Ok(Err(_)) if turn_limit_hit => AgentStop::TurnLimit(format!(
                        "the call reached its limit of {} turns",
                        limits.max_turns
                    )),
                    Ok(Err(e)) => AgentStop::Failed(format!("{e:#}")),
                    Ok(Ok(_)) => unreachable!("handled above"),
                };
                // The reply is lost, so the paid turns come from the stream: the final result
                // record of each attempt when it printed one, else its model requests.
                let usage = parsed
                    .iter()
                    .flatten()
                    .flat_map(|p| match &p.result {
                        Some(r) => vec![r.usage.clone()],
                        None => p.usage.clone(),
                    })
                    .collect();
                (usage, stop)
            }
        };
        if stop.is_finished() {
            if !outside.is_empty() {
                stop = AgentStop::Failed(format!(
                    "{OUTSIDE_ROOM_PREFIX}({}), so the piece cannot be counted as reviewed",
                    outside.join(", ")
                ));
            } else if parsed
                .last()
                .and_then(Option::as_ref)
                .is_none_or(|p| p.assistant_records == 0)
            {
                let id = sessions
                    .last()
                    .map(|s| s.session_id.clone())
                    .unwrap_or_default();
                stop = AgentStop::Failed(format!(
                    "the stream of the call could not be found ({id}), so what the agent read \
                     is unknown and the piece cannot be counted as reviewed"
                ));
            }
        }
        Ok(AgentRun {
            trace,
            outputs,
            usage,
            stop,
            shown_in_full: Vec::new(),
            conversation: handle,
        })
    }
}

/// Whether a stream record shows the model at work: a message from the model, or a tool result
/// handed back to it. Keepalive records (`system`, a rate limit status) do not: a call queued
/// behind a rate limit prints them while nothing moves, and the reader's own idle check ignores
/// them for the same reason.
fn shows_progress(record: &str) -> bool {
    serde_json::from_str::<Value>(record)
        .ok()
        .and_then(|v| {
            v["type"]
                .as_str()
                .map(|t| matches!(t, "assistant" | "user"))
        })
        .unwrap_or(false)
}

/// Run `call` while checking, every `tick`, whether it printed a record that shows progress
/// since the last check; when it did, the run's activity clock moves. A call that prints nothing
/// moves nothing, so a silent child still reads as a stall (fail closed). With no clock the call
/// just runs.
async fn noting_progress<F: std::future::Future>(
    clock: Option<&ActivityClock>,
    sink: &SessionSink,
    tick: Duration,
    call: F,
) -> F::Output {
    let Some(ActivityClock(meter)) = clock else {
        return call.await;
    };
    tokio::pin!(call);
    // Records already read, by session id: each record is read once.
    let mut read: HashMap<String, usize> = HashMap::new();
    let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + tick, tick);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            out = &mut call => return out,
            _ = ticker.tick() => {
                let mut moved = false;
                for session in sink.snapshot() {
                    let from = read.get(&session.session_id).copied().unwrap_or(0);
                    let new = sink.stream_lines_since(&session.session_id, from);
                    moved |= new.iter().any(|r| shows_progress(r));
                    read.insert(session.session_id, from + new.len());
                }
                if moved {
                    meter.note_activity();
                }
            }
        }
    }
}

#[async_trait::async_trait]
impl PieceAgent for CliPieceAgent {
    fn trace_note(&self) -> Option<String> {
        self.trace_dir.as_ref().map(|d| {
            format!(
                "the stream records of each model call are kept in {} (one .jsonl file per call, outside the review rooms)",
                d.display()
            )
        })
    }

    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.call(room, brief.to_string(), &BTreeMap::new(), limits)
            .await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.refuse_client()?;
        // A new call on a room that holds only the files to send again (or the whole room for a
        // turn that sends none). The earlier output files are put back in the folder.
        let sub;
        let room = if turn.send_files.is_empty() {
            room
        } else {
            sub = room.only(&turn.send_files);
            &sub
        };
        let (mut text, mut shown) = turn.render(room);
        if text.len() > MAX_INLINE_BYTES {
            text = format!(
                "{}\n\nThe files are in this folder. Read each one in full:\n{}",
                turn.message,
                room.piece_files()
                    .iter()
                    .map(|p| format!("- {}\n", Room::disk_path(p)))
                    .collect::<String>()
            );
            shown.clear();
        }
        let mut run = self.call(room, text, &prior.outputs, limits).await?;
        if run.stop.is_finished() {
            run.shown_in_full = shown;
        }
        Ok(run)
    }
}

/// Every regular file under `<room>/_camerata/out/`: path as the room names it to text.
fn collect_outputs(room: &Path) -> BTreeMap<String, String> {
    fn walk(dir: &Path, base: &Path, out: &mut BTreeMap<String, String>) {
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in read.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                walk(&path, base, out);
            } else if meta.is_file() {
                if let (Ok(rel), Ok(bytes)) = (path.strip_prefix(base), std::fs::read(&path)) {
                    let rel = rel
                        .components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/");
                    out.insert(rel, String::from_utf8_lossy(&bytes).into_owned());
                }
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(&room.join(OUT_DIR), room, &mut out);
    out
}

/// The final `result` record of a call: what the whole call used and how it ended.
#[derive(Debug, Clone)]
pub(crate) struct ResultRecord {
    pub usage: TurnUsage,
    pub subtype: String,
}

/// What a call's stream holds that the transport needs.
#[derive(Debug, Default)]
pub(crate) struct ParsedSession {
    pub trace: Vec<ToolEvent>,
    /// One entry for each model request, the last usage seen for it.
    pub usage: Vec<TurnUsage>,
    /// What the final result record says the call used, when the stream has one.
    pub result: Option<ResultRecord>,
    /// Every path a tool call named that is outside the room, as the agent wrote it. Such a
    /// call is not in the trace; the transport fails the piece when there is one.
    pub outside: Vec<String>,
    /// How many assistant records the stream held. A call that really ran prints at least one;
    /// none means the trace is missing, not that the agent read nothing.
    pub assistant_records: usize,
}

/// The path as the room names it, or `None` when it is outside the room. An absolute path is
/// taken relative to a room root; a relative one is relative to the room root (the working
/// directory). `..` is resolved by name, and a path that climbs above the room is outside. The
/// repository's files live under `code/` on disk and are named without it in the room, so that
/// part is stripped; the room's own `_camerata/` files keep their name.
fn room_path(path: &str, roots: &[PathBuf]) -> Option<String> {
    let mut parts = room_parts(path, roots)?;
    if parts.first().map(String::as_str) == Some(CODE_DIR) {
        parts.remove(0);
    }
    Some(if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    })
}

/// A limit of a search that the trace cannot say in the words of the room. It names no file.
const LIMIT_NOT_KNOWN: &str = "(a limit that is not known)";

/// The files a search of the command line tool was limited to, as one pattern of the room
/// ([`super::ToolEvent::Grep`]). `folder` is already a path of the room. A limit that cannot be
/// said names no file, so a search never counts for more than it read.
///
/// `head_limit` is how many hits the search was asked for at most. Fewer than the room itself
/// shows ([`MAX_GREP_HITS`]) may have cut the result off, so its limit is not known either.
fn searched_files(
    folder: Option<&str>,
    glob: &str,
    file_type: &str,
    head_limit: u64,
) -> Option<String> {
    let may_be_cut = (1..MAX_GREP_HITS as u64).contains(&head_limit);
    if !file_type.is_empty() || may_be_cut {
        return Some(LIMIT_NOT_KNOWN.to_string());
    }
    let glob = glob.trim();
    match folder.filter(|f| *f != ".") {
        None if glob.is_empty() => None,
        // The files stand under `code/` on disk, so another folder in front names none of them.
        None => Some(match glob.strip_prefix("code/") {
            Some(rest) => rest.to_string(),
            None if !glob.contains('/') || glob.starts_with("**/") => glob.to_string(),
            None => LIMIT_NOT_KNOWN.to_string(),
        }),
        Some(folder) => {
            let folder = glob::Pattern::escape(folder);
            Some(match glob {
                "" => format!("{folder}/**"),
                g if g.contains('/') => format!("{folder}/{g}"),
                g => format!("{folder}/**/{g}"),
            })
        }
    }
}

/// Whether a path is under `_camerata/out/` of the room, the only place the agent may write.
fn in_out_folder(path: &str, roots: &[PathBuf]) -> bool {
    room_parts(path, roots).is_some_and(|p| {
        p.len() > 2 && p[0] == RESERVED_DIR && format!("{}/", p[..2].join("/")) == OUT_DIR
    })
}

/// The parts of a path below the room root, as it is on disk (`code/` kept), or `None` when it
/// is outside the room.
fn room_parts(path: &str, roots: &[PathBuf]) -> Option<Vec<String>> {
    let given = Path::new(path);
    let rest: PathBuf = if given.is_absolute() {
        roots
            .iter()
            .find_map(|root| given.strip_prefix(root).ok())?
            .to_path_buf()
    } else {
        given.to_path_buf()
    };
    let mut parts: Vec<String> = Vec::new();
    for component in rest.components() {
        match component {
            Component::Normal(name) => {
                let name = name.to_string_lossy().into_owned();
                // A home-relative (`~`) or variable (`$HOME`) first part is expanded by the tool
                // to a place outside the room; it is never a folder of the room.
                if parts.is_empty() && (name.starts_with('~') || name.starts_with('$')) {
                    return None;
                }
                parts.push(name);
            }
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(parts)
}

/// Whether a path or glob argument reaches outside the room by its spelling. Segments are split
/// on `/` and also on `{`, `}` and `,`, so brace alternatives are seen. A `..` segment anywhere
/// is outside. A segment starting with `~` or `$` is outside only where the tool would expand it
/// (the first segment of the whole argument, or the first of a brace alternative); inside a path
/// it is a real folder or file name (`routes/$id.tsx`). An absolute path in a brace alternative
/// (`{/etc,code}/*`) is outside.
fn escapes(value: &str) -> bool {
    let bad = |seg: &str, first: bool| {
        seg == ".." || (first && (seg.starts_with('~') || seg.starts_with('$')))
    };
    let mut first = true;
    let mut segment = String::new();
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if matches!(c, '/' | '{' | '}' | ',') {
            if bad(&segment, first) {
                return true;
            }
            segment.clear();
            // The next segment is first only where a brace alternative starts.
            first = matches!(c, '{' | ',');
            if first && chars.peek() == Some(&'/') {
                return true;
            }
        } else {
            segment.push(c);
        }
    }
    bad(&segment, first)
}

/// The text of a tool result.
fn result_text(result: &Value) -> String {
    match &result["content"] {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// Whether a tool result is in Claude Code's own saved-output framing. A Read numbers its lines, so
/// file content cannot pose as one there. A Grep of one file without line numbers returns the
/// lines bare, so [`saved_result_path`] asks for more than the framing.
fn is_persisted_output(text: &str) -> bool {
    text.starts_with("<persisted-output>")
}

/// The path Claude Code says it saved the large result of the call `id` to ("Full output saved to:
/// <path>"), taken only from its own framing and only when the file is named `<id>.txt`, as Claude
/// Code names it. Nobody knows the id before the call is made, so text that stood in a file
/// cannot name it.
fn saved_result_path(text: &str, id: &str) -> Option<String> {
    if !is_persisted_output(text) {
        return None;
    }
    let rest = text.split("Full output saved to: ").nth(1)?;
    let path = rest.lines().next()?.trim();
    let name = Path::new(path).file_name()?.to_str()?;
    (name.strip_suffix(".txt") == Some(id)).then(|| path.to_string())
}

/// Whether the record of a tool result says that the call made a file that was not there before
/// (Claude Code's own account beside the text, not a text the agent can shape).
fn made_a_new_file(record: &Value) -> bool {
    ["toolUseResult", "tool_use_result"]
        .iter()
        .any(|key| record[*key]["type"] == "create")
}

/// How many lines a tool result returned: the tool's own count when the record carries it, else
/// the numbered lines of the text.
fn lines_returned(record: &Value, result: &Value) -> usize {
    for key in ["toolUseResult", "tool_use_result"] {
        if let Some(n) = record[key]["file"]["numLines"].as_u64() {
            return n as usize;
        }
    }
    let text = match &result["content"] {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    };
    text.lines()
        .filter(|l| {
            let digits = l
                .trim_start()
                .chars()
                .take_while(char::is_ascii_digit)
                .count();
            digits > 0
                && l.trim_start()[digits..]
                    .chars()
                    .next()
                    .is_some_and(|c| c == '\t' || c == '\u{2192}')
        })
        .count()
}

/// Read the records a call printed (stream-json, one per line; a session file has the same
/// shape). `long_lines` holds, for each room file, the lines the Read tool cuts for being too
/// long: a Read that returned one did not show it whole.
pub(crate) fn parse_session(
    text: &str,
    roots: &[PathBuf],
    long_lines: &BTreeMap<String, Vec<usize>>,
) -> ParsedSession {
    parse_session_in(text, long_lines, &ClaudeFolders::of_this_machine(roots))
}

/// [`parse_session`] with the folders of the call given.
pub(crate) fn parse_session_in(
    text: &str,
    long_lines: &BTreeMap<String, Vec<usize>>,
    folders: &ClaudeFolders,
) -> ParsedSession {
    let roots = &folders.roots[..];
    struct Use {
        name: String,
        input: Value,
    }
    let mut uses: Vec<(String, Use)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    // tool_use id to (is_error, lines returned)
    let mut results: HashMap<String, (bool, usize)> = HashMap::new();
    let mut usage_by_request: Vec<(String, TurnUsage)> = Vec::new();
    let mut result: Option<ResultRecord> = None;
    // How many tool calls came before the last context compaction: what a Read before it showed
    // is no longer in the agent's context.
    let mut compacted_at = 0usize;
    let mut assistant_records = 0usize;
    // Files Claude Code saved for a large result of this call's own tools.
    let mut saved: Vec<String> = Vec::new();
    // The first record of the call, and the Write calls Claude Code says made a new file.
    let mut init = Value::Null;
    let mut created: HashSet<String> = HashSet::new();
    for line in text.lines() {
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let blocks = record["message"]["content"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        match record["type"].as_str() {
            Some("system") if record["subtype"].as_str() == Some("init") => {
                init = record.clone();
            }
            Some("system") if record["subtype"].as_str() == Some("compact_boundary") => {
                compacted_at = uses.len();
            }
            Some("result") => {
                let u = &record["usage"];
                let base = u["input_tokens"].as_u64().unwrap_or(0);
                let cache_read = u["cache_read_input_tokens"].as_u64().unwrap_or(0);
                let cache_creation = u["cache_creation_input_tokens"].as_u64().unwrap_or(0);
                result = Some(ResultRecord {
                    usage: TurnUsage {
                        // The same figure the accepted reply reports: input with its cache part.
                        input_tokens: base + cache_read + cache_creation,
                        output_tokens: u["output_tokens"].as_u64().unwrap_or(0),
                        cache_read_input_tokens: cache_read,
                        cache_creation_input_tokens: cache_creation,
                        cost_usd: record["total_cost_usd"].as_f64(),
                    },
                    subtype: record["subtype"].as_str().unwrap_or("").to_string(),
                });
            }
            Some("assistant") => {
                assistant_records += 1;
                for b in &blocks {
                    if b["type"] == "tool_use" {
                        if let (Some(id), Some(name)) = (b["id"].as_str(), b["name"].as_str()) {
                            if seen.insert(id.to_string()) {
                                uses.push((
                                    id.to_string(),
                                    Use {
                                        name: name.to_string(),
                                        input: b["input"].clone(),
                                    },
                                ));
                            }
                        }
                    }
                }
                let u = &record["message"]["usage"];
                if u.is_object() {
                    // The session file spells the request id `requestId`; a stream record has
                    // only the message id.
                    let key = record["request_id"]
                        .as_str()
                        .or_else(|| record["requestId"].as_str())
                        .or_else(|| record["message"]["id"].as_str())
                        .unwrap_or("")
                        .to_string();
                    let cache_read = u["cache_read_input_tokens"].as_u64().unwrap_or(0);
                    let cache_creation = u["cache_creation_input_tokens"].as_u64().unwrap_or(0);
                    let turn = TurnUsage {
                        // Input with its cache part, like the result record above.
                        input_tokens: u["input_tokens"].as_u64().unwrap_or(0)
                            + cache_read
                            + cache_creation,
                        output_tokens: u["output_tokens"].as_u64().unwrap_or(0),
                        cache_read_input_tokens: cache_read,
                        cache_creation_input_tokens: cache_creation,
                        cost_usd: None,
                    };
                    match usage_by_request
                        .iter_mut()
                        .find(|(k, _)| !key.is_empty() && *k == key)
                    {
                        Some(slot) => slot.1 = turn,
                        None => usage_by_request.push((key, turn)),
                    }
                }
            }
            Some("user") => {
                // Claude Code's own account of the result belongs to the one result of its record.
                let one = blocks.iter().filter(|b| b["type"] == "tool_result").count() == 1;
                for b in &blocks {
                    if b["type"] == "tool_result" {
                        let body = result_text(b);
                        if let Some(id) = b["tool_use_id"].as_str() {
                            saved.extend(saved_result_path(&body, id));
                            let failed = b["is_error"].as_bool() == Some(true);
                            if !failed && one && made_a_new_file(&record) {
                                created.insert(id.to_string());
                            }
                            // A result that came back as a saved preview showed the model only
                            // the start of the output: it covers no lines.
                            let lines = if failed || is_persisted_output(&body) {
                                0
                            } else {
                                lines_returned(&record, b)
                            };
                            results.insert(id.to_string(), (failed, lines));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut trace = Vec::new();
    let mut outside: Vec<String> = Vec::new();
    let mut notes = ScratchNotes::new(folders, &init, &saved);
    for (index, (id, u)) in uses.iter().enumerate() {
        let (failed, returned) = results.get(id).copied().unwrap_or((false, 0));
        let text_of = |key: &str| u.input[key].as_str().unwrap_or("").to_string();
        // A path argument the call named, checked against the room. `None` = outside.
        let mut place = |raw: String, strict: bool| -> Option<String> {
            let placed = if strict && escapes(&raw) {
                None
            } else {
                room_path(&raw, roots)
            };
            if placed.is_none() {
                outside.push(raw);
            }
            placed
        };
        // The room offers a closed set of tools. A call to any other tool that went through
        // means the program did not hold to it, and nothing about what it touched is known.
        if !failed && !ROOM_TOOLS.contains(&u.name.as_str()) && u.name != "TodoWrite" {
            outside.push(format!("the tool {}", u.name));
            continue;
        }
        match u.name.as_str() {
            "Read" => {
                // Claude Code's own saved copy of an earlier result of this call: not outside,
                // and it covers no room file. Nor does a note the agent keeps for itself.
                let named = text_of("file_path");
                if folders.is_own_saved_result(&named, &saved) || notes.is_own_note(&named) {
                    continue;
                }
                let Some(path) = place(named, false) else {
                    continue;
                };
                // Reads before the last compaction were dropped from the agent's context (the
                // files are sent again), so they cover nothing.
                if index < compacted_at {
                    continue;
                }
                let first_line = u.input["offset"]
                    .as_u64()
                    .map_or(1, |n| (n as usize).max(1));
                let line_count = u.input["limit"]
                    .as_u64()
                    .map_or(DEFAULT_READ_LINES, |n| n as usize);
                let returned = if failed { 0 } else { returned };
                trace.extend(split_read(
                    path, first_line, line_count, returned, long_lines,
                ));
            }
            "Glob" => {
                let path_arg = text_of("path");
                if !path_arg.is_empty() {
                    place(path_arg.clone(), true);
                }
                let pattern = text_of("pattern");
                // The literal part of the pattern before its first wildcard is a path: checked
                // alone and under the `path` argument, so `..`, `~` and absolute prefixes
                // count as outside whichever way the tool resolves them.
                let prefix: String = pattern
                    .chars()
                    .take_while(|c| !matches!(c, '*' | '?' | '[' | '{'))
                    .collect();
                place(pattern.clone(), true);
                if !prefix.is_empty() {
                    place(prefix.clone(), true);
                    if !path_arg.is_empty() {
                        place(format!("{}/{prefix}", path_arg.trim_end_matches('/')), true);
                    }
                }
                if !failed {
                    trace.push(ToolEvent::Glob { pattern });
                }
            }
            "Grep" => {
                let path_arg = text_of("path");
                let glob_arg = text_of("glob");
                if !glob_arg.is_empty() {
                    place(glob_arg.clone(), true);
                }
                // A search in the saved copy of an earlier result of this call: not outside, and
                // not a search of the room. The search that found the lines is in the trace. A
                // search in the agent's own note is neither.
                if folders.is_own_saved_result(&path_arg, &saved) || notes.is_own_note(&path_arg) {
                    continue;
                }
                let folder = if path_arg.is_empty() {
                    None
                } else {
                    place(path_arg, true)
                };
                if !failed {
                    let most = u.input["head_limit"].as_u64().unwrap_or(0);
                    trace.push(ToolEvent::Grep {
                        pattern: text_of("pattern"),
                        within: searched_files(
                            folder.as_deref(),
                            &glob_arg,
                            &text_of("type"),
                            most,
                        ),
                    });
                }
            }
            "LS" => {
                if let Some(path) = place(text_of("path"), false) {
                    trace.push(ToolEvent::Ls { path });
                }
            }
            // A refused write left nothing behind and is not recorded, but a write aimed
            // outside the room is still a path outside the room.
            "Write" => {
                let raw = text_of("file_path");
                let went_through = !failed;
                let own_note = if failed {
                    notes.is_refused_note(&raw)
                } else {
                    notes.write(&raw, created.contains(id))
                };
                if own_note {
                    continue;
                }
                if let Some(path) = place(raw.clone(), false) {
                    if went_through {
                        if !in_out_folder(&raw, roots) {
                            outside.push(format!("a write to {raw}"));
                        }
                        trace.push(ToolEvent::Write { path });
                    }
                }
            }
            // A write that went through anywhere in the room but its out folder altered text
            // the review depends on.
            "Edit" | "MultiEdit" | "NotebookEdit" => {
                let key = if u.name == "NotebookEdit" {
                    "notebook_path"
                } else {
                    "file_path"
                };
                let raw = text_of(key);
                let own_note = notes.is_own_note(&raw) || (failed && notes.is_refused_note(&raw));
                if u.name == "Edit" && own_note {
                    continue;
                }
                if place(raw.clone(), false).is_some() && !failed && !in_out_folder(&raw, roots) {
                    outside.push(format!("a write to {raw}"));
                }
            }
            _ => {}
        }
    }
    ParsedSession {
        trace,
        usage: usage_by_request.into_iter().map(|(_, u)| u).collect(),
        result,
        outside,
        assistant_records,
    }
}

/// One Read as trace events. The Read tool cuts a line over the character limit, so a line of
/// `long_lines` that the read returned was not shown whole: the read is split around it, and the
/// line is covered by no event.
pub(crate) fn split_read(
    path: String,
    first_line: usize,
    line_count: usize,
    returned: usize,
    long_lines: &BTreeMap<String, Vec<usize>>,
) -> Vec<ToolEvent> {
    let whole = ToolEvent::Read {
        path: path.clone(),
        first_line,
        line_count,
        lines_returned: returned,
    };
    let Some(long) = long_lines.get(&path) else {
        return vec![whole];
    };
    if returned == 0 {
        return vec![whole];
    }
    let last = first_line + returned - 1;
    let mut out = Vec::new();
    let mut from = first_line;
    for &cut in long.iter().filter(|&&l| (first_line..=last).contains(&l)) {
        if cut > from {
            out.push(ToolEvent::Read {
                path: path.clone(),
                first_line: from,
                line_count: cut - from,
                lines_returned: cut - from,
            });
        }
        from = cut + 1;
    }
    if from <= last {
        out.push(ToolEvent::Read {
            path: path.clone(),
            first_line: from,
            line_count: last - from + 1,
            lines_returned: last - from + 1,
        });
    }
    if out.is_empty() {
        // Every line returned was cut: the file was touched and nothing of it was shown whole.
        out.push(ToolEvent::Read {
            path,
            first_line,
            line_count,
            lines_returned: 0,
        });
    }
    out
}

#[cfg(test)]
#[path = "cli_agent_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "cli_agent_progress_tests.rs"]
mod progress_tests;
