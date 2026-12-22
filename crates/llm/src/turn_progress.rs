//! A model turn's progress, told while the turn runs (#984).
//!
//! A scan job's live view warns of a stall after two minutes with no activity. A call is
//! recorded when it ends, so a single turn that streams its output for longer than that read as
//! a stall while the model was writing. Both legs of [`crate::Llm`] read the turn as a stream
//! (the command line leg prints `stream_event` records, the API leg server-sent events), and
//! each tells a [`TurnProgress`], when one is attached ([`crate::Llm::with_turn_progress`]),
//! every time a content event arrives ([`is_content_event`]): the model started its message, a
//! content block started, grew or ended, or the message's final figures arrived.
//!
//! Keepalives never count: an API `ping`, a command line `system` record or a rate limit status
//! arrives while nothing moves (a call queued behind a rate limit prints them for minutes), so a
//! turn that prints only those still reads as silent. That is the same rule the command line
//! leg's own idle check applies.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// The shortest gap between two notes. A stream carries many events a second and the watcher
/// (a job's activity clock, read in seconds) needs one a second at most; the events in between
/// are dropped, never delayed.
pub const TURN_PROGRESS_GAP: Duration = Duration::from_secs(1);

/// No note yet.
const NEVER: u64 = u64::MAX;

/// What is told when a turn's stream shows the model at work. Cheap to clone: every clone shares
/// one gap ([`TURN_PROGRESS_GAP`]).
#[derive(Clone)]
pub struct TurnProgress {
    inner: Arc<Inner>,
}

struct Inner {
    note: Box<dyn Fn() + Send + Sync>,
    /// The time the gap is measured from (tokio's clock, so a test's paused clock drives it).
    base: tokio::time::Instant,
    /// Milliseconds after `base` of the last note told, [`NEVER`] before the first.
    last_ms: AtomicU64,
}

impl std::fmt::Debug for TurnProgress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TurnProgress")
    }
}

impl TurnProgress {
    /// Call `note` when a turn moves, at most once per [`TURN_PROGRESS_GAP`].
    pub fn new(note: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            inner: Arc::new(Inner {
                note: Box::new(note),
                base: tokio::time::Instant::now(),
                last_ms: AtomicU64::new(NEVER),
            }),
        }
    }

    /// A content event arrived: tell the watcher, unless it was told less than
    /// [`TURN_PROGRESS_GAP`] ago.
    pub fn note(&self) {
        let now = u64::try_from(self.inner.base.elapsed().as_millis()).unwrap_or(NEVER - 1);
        let last = self.inner.last_ms.load(Ordering::Acquire);
        let gap = u64::try_from(TURN_PROGRESS_GAP.as_millis()).unwrap_or(1_000);
        if last != NEVER && now.saturating_sub(last) < gap {
            return;
        }
        // One of two racing notes wins; the other one is inside the gap anyway.
        if self
            .inner
            .last_ms
            .compare_exchange(last, now, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            (self.inner.note)();
        }
    }
}

/// True for the stream event types that show the model at work: the message started, a content
/// block (text, thinking, a tool call) started, grew or ended, or the message's final figures
/// arrived. The API sends these as server-sent events and the command line prints them as
/// `stream_event` records. Everything else (`ping`, `message_stop`, `error`, a type this list
/// does not know) is not progress.
pub fn is_content_event(event_type: &str) -> bool {
    matches!(
        event_type,
        "message_start"
            | "content_block_start"
            | "content_block_delta"
            | "content_block_stop"
            | "message_delta"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn counting() -> (TurnProgress, Arc<AtomicUsize>) {
        let n = Arc::new(AtomicUsize::new(0));
        let seen = n.clone();
        (
            TurnProgress::new(move || {
                seen.fetch_add(1, Ordering::SeqCst);
            }),
            n,
        )
    }

    #[tokio::test(start_paused = true)]
    async fn notes_inside_the_gap_are_dropped_and_the_next_one_after_it_is_told() {
        let (progress, told) = counting();
        progress.note();
        progress.note();
        tokio::time::sleep(Duration::from_millis(500)).await;
        progress.note();
        assert_eq!(told.load(Ordering::SeqCst), 1, "one note per gap");
        tokio::time::sleep(TURN_PROGRESS_GAP).await;
        progress.note();
        assert_eq!(
            told.load(Ordering::SeqCst),
            2,
            "a note after the gap is told"
        );
    }

    #[test]
    fn only_content_events_are_progress() {
        for kind in [
            "message_start",
            "content_block_start",
            "content_block_delta",
            "content_block_stop",
            "message_delta",
        ] {
            assert!(is_content_event(kind), "{kind}");
        }
        for kind in ["ping", "message_stop", "error", "system", ""] {
            assert!(!is_content_event(kind), "{kind}");
        }
    }
}
