//! The table's writes belong to the page (#1624, review of PR 1846).
//!
//! The table is on the page only while its button is on. A decision sent by a task of the table
//! ended with it: a digit pressed right after `C` could drop the request on its way, or its
//! answer, and nobody was told. So a write runs to its end whatever is on the page, and what it
//! answered goes into what the page keeps of the table ([`KeptTable`]): the Undo bar, the prompt,
//! the row. The page's count of writes goes up, and the table reads its rows and its open groups
//! again, now or when it is back.

use std::future::Future;

use camerata_ui::review_source::ReviewSource;
use camerata_ui_core::review_timer::RowRef;
use dioxus::prelude::*;

use super::super::one_table::{KeptTable, Waiting};
use super::super::review::ReviewHandle;
use super::super::scan::DECISION_RETRY;
use super::{ShellRefresh, TreePrompt};
use crate::toast::{push_toast, Toast, ToastKind};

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
    /// Run `write` to its end, also when the table or the page goes meanwhile.
    pub fn run(&self, write: impl Future<Output = ()> + 'static) {
        dioxus::core::spawn_forever(write);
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
    /// decisions that wait are being sent the page is told when they are in, and a read before
    /// that finds no server.
    pub fn changed(&self) {
        if self.waiting.as_ref().is_some_and(|w| w.store.busy()) {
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
            if let Some(
                TreePrompt::Batch { error, .. }
                | TreePrompt::Summary { error, .. }
                | TreePrompt::Why { error, .. }
                | TreePrompt::Site { error, .. },
            ) = prompt.write().as_mut()
            {
                *error = Some(message.to_string());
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

    /// A text of a group was sent from its prompt.
    pub fn text_saved(&self, node: &str, place: &str, saved: Result<(), String>, done: &str) {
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
            Err(message) => self.prompt_failed(node, place, &message),
        }
    }

    /// Ask until the server answers, then have the page read again: a decision without an answer
    /// may be stored.
    pub async fn read_when_answered(&self, reads: &dyn ReviewSource) {
        while self.here() {
            tokio::time::sleep(DECISION_RETRY).await;
            match reads.shell().await {
                Err(e) if e.unanswered => {}
                _ => break,
            }
        }
        self.changed();
    }
}
