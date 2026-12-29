//! The table's writes belong to the page (#1624, review of PR 1846).
//!
//! The table is on the page only while its button is on. A decision sent by a task of the table
//! ended with it: a digit pressed right after `C` could drop the request on its way, or its
//! answer, and nobody was told. So a write runs to its end whatever is on the page, and what it
//! answered goes into what the page keeps of the table ([`KeptTable`]): the Undo bar, the prompt,
//! the row. The page's count of writes goes up, and the table reads its rows and its open groups
//! again, now or when it is back.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::rc::Rc;
use std::time::Duration;

use camerata_ui::review_io::ReviewProject;
use camerata_ui::review_source::{ReviewSource, ReviewSourceError};
use camerata_ui_core::review_timer::RowRef;
use camerata_ui_core::tree::after_decision::GroupSent;
use camerata_ui_core::tree::group_severity::SeverityForm;
use dioxus::prelude::*;

use super::super::one_table::{KeptTable, Waiting};
use super::super::review::ReviewHandle;
use super::super::scan::DECISION_RETRY;
use super::{ShellRefresh, TreePrompt};
use crate::toast::{push_toast, push_toast_with, Toast, ToastKind, ToastLife};

/// The writes of a page's table that are not over, by project. The app holds one, so a write goes on
/// counting when its page has gone. An export waits for them: it reads what the server holds.
#[derive(Clone, Default)]
pub(in crate::cockpit) struct WritesOut(Rc<RefCell<HashMap<String, usize>>>);

impl WritesOut {
    pub fn any(&self, project_id: &str) -> bool {
        self.0.borrow().get(project_id).is_some_and(|n| *n > 0)
    }

    /// Wait until none is out, `limit` at most. `false` when one still is.
    pub async fn over(&self, project_id: &str, limit: Duration) -> bool {
        let step = Duration::from_millis(50);
        let mut waited = Duration::ZERO;
        while self.any(project_id) {
            if waited >= limit {
                return false;
            }
            tokio::time::sleep(step).await;
            waited += step;
        }
        true
    }

    fn begin(&self, project_id: &str) -> WriteOut {
        let mut out = self.0.borrow_mut();
        *out.entry(project_id.to_string()).or_default() += 1;
        WriteOut(self.clone(), project_id.to_string())
    }
}

/// One write; it is over when this goes, also when its task was dropped.
pub(in crate::cockpit) struct WriteOut(WritesOut, String);

impl Drop for WriteOut {
    fn drop(&mut self) {
        if let Some(n) = self.0 .0.borrow_mut().get_mut(&self.1) {
            *n = n.saturating_sub(1);
        }
    }
}

/// Count a write of the table or its side pane that begins now. For an event of either.
pub(in crate::cockpit) fn write_begins() -> Option<WriteOut> {
    let out = try_consume_context::<WritesOut>()?;
    let project = try_consume_context::<ReviewProject>()?;
    Some(out.begin(&project.0))
}

/// The same for a write of `project_id` from outside its review: the row of buttons, the panels.
fn write_begins_of(project_id: &str) -> Option<WriteOut> {
    Some(try_consume_context::<WritesOut>()?.begin(project_id))
}

/// Hears of a write whose answer came when what asked for it was not on the page any more: another
/// button was pressed, or another inspection opened. Without it the write would end with that.
#[derive(Clone, Copy)]
pub(in crate::cockpit) struct LeftBehind {
    refresh: Option<ShellRefresh>,
    toasts: Option<Signal<Vec<Toast>>>,
}

impl LeftBehind {
    /// For a component or an event of the page.
    pub fn here() -> Self {
        Self {
            refresh: try_consume_context(),
            toasts: try_consume_context(),
        }
    }

    /// The answer to a write about `place`: the page reads again, or says what was not written.
    /// That stays until the person closes it: they are at something else by then.
    pub fn hear(self, place: &str, answer: Result<(), String>) {
        match (answer, self.refresh, self.toasts) {
            (Ok(()), Some(mut refresh), _) if refresh.0.try_peek().is_ok() => refresh.0 += 1,
            (Err(why), _, Some(toasts)) => {
                let message = format!("{place}: {why}");
                push_toast_with(toasts, ToastKind::Error, message, ToastLife::UntilDismissed);
            }
            _ => {}
        }
    }
}

/// Run `write` to its end whatever is on the page, and count it for an export until then. `here`
/// takes the answer while the component that asked is there, `gone` when it is not.
///
/// Every write of the review goes through this or [`PageWrites::run`], never through `spawn`: a
/// task ends with its component, and an export would not know of the write.
pub(in crate::cockpit) fn run_to_the_end<T: 'static>(
    write: impl Future<Output = T> + 'static,
    here: impl FnOnce(T) + 'static,
    gone: impl FnOnce(T) + 'static,
) {
    run(write_begins(), write, here, gone);
}

/// [`run_to_the_end`] for a write of `project_id` from outside its review.
pub(in crate::cockpit) fn run_to_the_end_of<T: 'static>(
    project_id: &str,
    write: impl Future<Output = T> + 'static,
    here: impl FnOnce(T) + 'static,
    gone: impl FnOnce(T) + 'static,
) {
    run(write_begins_of(project_id), write, here, gone);
}

fn run<T: 'static>(
    out: Option<WriteOut>,
    write: impl Future<Output = T> + 'static,
    here: impl FnOnce(T) + 'static,
    gone: impl FnOnce(T) + 'static,
) {
    let (answered, answer) = tokio::sync::oneshot::channel();
    dioxus::core::spawn_forever(async move {
        let done = write.await;
        drop(out);
        if let Err(unheard) = answered.send(done) {
            gone(unheard);
        }
    });
    spawn(async move {
        if let Ok(answer) = answer.await {
            here(answer);
        }
    });
}

/// How long the page waits for the read that shows what became of a write without an answer. A
/// server that takes the question and never answers would hold every export back.
const READ_LIMIT: Duration = Duration::from_secs(60);

/// What the reviewer reads after a write of a group that nobody can say the outcome of.
pub(super) const OUTCOME_UNKNOWN: &str = "It is not known whether that was stored. The table is \
     read again as soon as the server answers.";

#[derive(Clone)]
pub(super) struct PageWrites {
    pub kept: KeptTable,
    /// The project and inspection of the rows that are written.
    pub of: String,
    pub refresh: ShellRefresh,
    pub toasts: Option<Signal<Vec<Toast>>>,
    pub review: Option<ReviewHandle>,
    pub waiting: Option<Waiting>,
}

impl PageWrites {
    /// Run `write` to its end, also when the table or the page goes meanwhile. Until then it is on
    /// its way for an export.
    pub fn run(&self, write: impl Future<Output = ()> + 'static) {
        let out = write_begins();
        dioxus::core::spawn_forever(async move {
            write.await;
            drop(out);
        });
    }

    /// Begin a write of the group `node`. `false` while its last one is on its way, which is said
    /// unless it is the same one again.
    pub fn begins(&self, node: &str, what: GroupSent) -> bool {
        let mut saving = self.kept.saving;
        let started = saving.write().begin_group(node, what);
        if let Err(Some(why)) = &started {
            self.toast(ToastKind::Info, why.clone());
        }
        started.is_ok()
    }

    /// Whether the page still holds the table of these rows. Without it there is nothing to show
    /// an answer in; what was stored is stored.
    pub fn here(&self) -> bool {
        self.kept.is_of(&self.of)
    }

    pub fn toast(&self, kind: ToastKind, message: impl Into<String>) {
        if let Some(toasts) = self.toasts {
            push_toast(toasts, kind, message);
        }
    }

    /// Something was written: the table, its counts and the export line are read again. While the
    /// decisions that wait are being sent there may be no server to read from: the queue has the
    /// page read again when one answers.
    pub fn changed(&self) {
        if let Some(waiting) = self.waiting.as_ref().filter(|w| w.store.busy()) {
            waiting.store.read_soon();
            return;
        }
        let mut count = self.refresh.0;
        if count.try_peek().is_ok() {
            count += 1;
        }
    }

    /// A write that failed. `place` says what it was about, for a reviewer who has left it.
    pub fn failed(&self, place: &str, message: &str) {
        if self.here() && *self.kept.mounted.peek() {
            self.toast(ToastKind::Error, message);
        } else {
            self.toast(ToastKind::Error, format!("{place}: {message}"));
        }
    }

    /// A write that raised no prompt failed. Without an answer the table is read again as soon as
    /// there is one.
    pub async fn failed_or_unknown(
        &self,
        place: &str,
        error: &ReviewSourceError,
        reads: &dyn ReviewSource,
    ) {
        if error.outcome_unknown() {
            self.failed(place, &format!("{} {OUTCOME_UNKNOWN}", error.message));
            self.read_when_answered(reads).await;
        } else {
            self.failed(place, &error.message);
        }
    }

    pub fn timed(&self, rows: &[RowRef]) {
        if let Some(review) = self.review.as_ref().filter(|_| self.here()) {
            review.decided_rows(rows);
        }
    }

    pub fn untimed(&self, keys: &[String]) {
        if let Some(review) = self.review.as_ref().filter(|_| self.here()) {
            review.undone(keys);
        }
    }

    /// Close the prompt about `what` (a group, or the key of a row), unless the reviewer has opened another one meanwhile.
    pub fn close_prompt(&self, what: &str) {
        let mut prompt = self.kept.prompt;
        let same = prompt.peek().as_ref().is_some_and(|p| p.about() == what);
        if same {
            prompt.set(None);
        }
    }

    /// Say in the prompt about `what` why nothing was written; `false` when it is not open any more.
    fn say_in_prompt(&self, what: &str, message: &str) -> bool {
        let mut prompt = self.kept.prompt;
        let same = prompt.peek().as_ref().is_some_and(|p| p.about() == what);
        if same {
            match prompt.write().as_mut() {
                Some(
                    TreePrompt::Batch { error, .. }
                    | TreePrompt::Summary { error, .. }
                    | TreePrompt::Why { error, .. }
                    | TreePrompt::Severity {
                        form: Some(SeverityForm { error, .. }),
                        ..
                    }
                    | TreePrompt::Site { error, .. },
                ) => *error = Some(message.to_string()),
                Some(TreePrompt::Check { draft, .. }) => draft.error = Some(message.to_string()),
                Some(
                    TreePrompt::PickEdit { .. }
                    | TreePrompt::Severity { form: None, .. }
                    | TreePrompt::Planning { .. }
                    | TreePrompt::PlanFailed { .. },
                )
                | None => {}
            }
        }
        same
    }

    /// A write from the prompt about `what` failed: it says so, with everything typed still in it.
    pub fn prompt_failed(&self, what: &str, place: &str, message: &str) {
        let said = self.here() && self.say_in_prompt(what, message);
        if !said || !*self.kept.mounted.peek() {
            self.failed(place, message);
        }
    }

    /// A text of a group was sent from its prompt. One without an answer may be stored: that is
    /// said, and the table is read again as soon as there is one.
    pub async fn text_saved(
        &self,
        node: &str,
        place: &str,
        saved: Result<(), ReviewSourceError>,
        done: &str,
        reads: &dyn ReviewSource,
    ) {
        if self.here() {
            let mut saving = self.kept.saving;
            saving.write().done(node);
        }
        match saved {
            Ok(()) => {
                if self.here() {
                    self.close_prompt(node);
                }
                self.toast(ToastKind::Info, done);
                self.changed();
            }
            Err(e) if e.outcome_unknown() => {
                self.prompt_failed(node, place, &format!("{} {OUTCOME_UNKNOWN}", e.message));
                self.read_when_answered(reads).await;
            }
            Err(e) => self.prompt_failed(node, place, &e.message),
        }
    }

    /// A write ended without an answer: have the table read again once there is one. It may be
    /// stored, so for an export it is on its way until the table shows what became of it.
    pub async fn read_when_answered(&self, reads: &dyn ReviewSource) {
        while self.here() {
            tokio::time::sleep(DECISION_RETRY).await;
            match tokio::time::timeout(READ_LIMIT, reads.shell()).await {
                Ok(Err(e)) if e.unanswered => {}
                // An answer, or a server that takes the question and says nothing.
                Err(_) | Ok(_) => break,
            }
        }
        let read_before = self.here().then(|| *self.kept.reads.peek());
        self.changed();
        let asked = std::time::Instant::now();
        while self.here()
            && asked.elapsed() < READ_LIMIT
            && (Some(*self.kept.reads.peek()) == read_before || self.kept.state.peek().rereading())
        {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}
