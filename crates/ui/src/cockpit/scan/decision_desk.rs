//! The open project's decisions on their way to the store: its queue
//! ([`camerata_ui_core::decision_queue`]) and the one task that empties it.
//!
//! The desk belongs to the project and not to the results screen. A reviewer who leaves the
//! results, opens Review or another tab while decisions are being stored, or while the server is
//! away, leaves nothing behind: the task goes on and the next screen of the project finds the
//! same desk.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use camerata_ui_core::decision_queue::DecisionQueue;
use camerata_ui_core::decision_sync::SyncOutcome;
use camerata_ui_core::decisions::{Availability, DraftQueue};

use super::*;

/// The desks of the projects opened since the app started.
#[derive(Clone, Default)]
pub(in crate::cockpit) struct DecisionDesks(Rc<RefCell<HashMap<String, DecisionDesk>>>);

/// The data folder of the window; a new one for a screen mounted alone.
pub(in crate::cockpit) fn use_app_folder() -> AppFolder {
    use_hook(|| try_consume_context().unwrap_or_default())
}

impl DecisionDesks {
    fn of(&self, folder: &AppFolder, project_id: &str) -> DecisionDesk {
        self.0
            .borrow_mut()
            .entry(project_id.to_string())
            .or_insert_with(|| DecisionDesk::new(folder, project_id))
            .clone()
    }
}

/// The desk of the project on screen, once it is known.
#[derive(Clone, Copy)]
pub(super) struct DeskOnScreen(pub(super) Signal<Option<DecisionDesk>>);

/// What the results screen shows of the desk.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct DeskScreen {
    pub(super) dispositions: Signal<HashMap<String, Disposition>>,
    /// `None` until the store has answered once.
    pub(super) availability: Signal<Option<Availability>>,
    pub(super) banner: Signal<Option<&'static str>>,
    /// A decision waits and the server does not answer.
    pub(super) unsent: Signal<bool>,
    /// Decisions the store refused, in words, until they are stored.
    pub(super) refused: Signal<Vec<String>>,
    /// Decisions that gave way to a newer one, in words.
    pub(super) gave_way: Signal<Vec<String>>,
    /// The rows in words (`path:line`).
    pub(super) sites: Signal<HashMap<String, String>>,
    pub(super) replaced: ReplacedKeys,
    /// Bumped when the store took something, so the saved draft lets go of it.
    pub(super) stored: Signal<u32>,
    /// Bumped when the store changed, so the counts and the release gate are read again.
    pub(super) refresh: Signal<u32>,
    pub(super) toasts: Signal<Vec<crate::toast::Toast>>,
}

#[derive(Clone)]
pub(super) struct DecisionDesk {
    pub(super) folder: AppFolder,
    /// Blank until the server has said which project is open.
    project_id: Rc<RefCell<String>>,
    pub(super) queue: Rc<DecisionQueue>,
    screen: Rc<Cell<Option<DeskScreen>>>,
    /// The screen that is up shows the queue. Until its first read it shows nothing, and nothing
    /// must not be taken for "every decision was taken back".
    shows: Rc<Cell<bool>>,
    sending: Rc<Cell<bool>>,
    unsent: Rc<Cell<bool>>,
    /// What gave way while no screen was up.
    unread: Rc<RefCell<Vec<String>>>,
}

impl PartialEq for DecisionDesk {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.queue, &other.queue)
    }
}

impl DecisionDesk {
    fn new(folder: &AppFolder, project_id: &str) -> Self {
        Self {
            folder: folder.clone(),
            project_id: Rc::new(RefCell::new(project_id.to_string())),
            queue: Rc::default(),
            screen: Rc::default(),
            shows: Rc::default(),
            sending: Rc::default(),
            unsent: Rc::default(),
            unread: Rc::default(),
        }
    }

    /// The desk of the open project, with `screen` on it. A screen keeps the desk it opened with:
    /// another window may open another project on the same server meanwhile.
    pub(super) async fn open(
        desks: Option<DecisionDesks>,
        folder: &AppFolder,
        mut screen: DeskScreen,
    ) -> Self {
        let project_id = fetch_active_project()
            .await
            .map(|p| p.id)
            .unwrap_or_default();
        let desk = match desks {
            Some(desks) if !project_id.is_empty() => desks.of(folder, &project_id),
            _ => Self::new(folder, &project_id),
        };
        desk.shows.set(false);
        desk.screen.set(Some(screen));
        screen.unsent.set(desk.unsent.get());
        screen.gave_way.set(desk.unread.take());
        desk
    }

    /// `screen` is going away. Another may be up already.
    pub(super) fn close(&self, screen: DeskScreen) {
        if self.screen.get() == Some(screen) {
            self.screen.set(None);
        }
    }

    /// Read the store into the queue and the screen. `saved` is what the saved draft holds.
    pub(super) async fn read(&self, saved: &DraftQueue) {
        let shown = || {
            let screen = self.screen.get()?;
            (self.shows.get() || !self.queue.was_read()).then(|| screen.dispositions.peek().clone())
        };
        let nowhere = self.project_id().await.is_empty();
        let read = if nowhere {
            self.queue.read(&NoProject, saved, shown).await
        } else {
            self.queue.read(&self.store(), saved, shown).await
        };
        if let Some(mut screen) = self.screen.get() {
            screen.dispositions.set(read.shown);
            screen.availability.set(Some(read.availability));
            screen.banner.set(read.banner);
            self.shows.set(true);
            if read.settled {
                screen.stored += 1;
                screen.refresh += 1;
            }
        }
        self.tell_gave_way(&read.gave_way);
    }

    /// The project the decisions and the draft belong to. Blank when none is open.
    pub(super) async fn project_id(&self) -> String {
        if self.project_id.borrow().is_empty() {
            let open = fetch_active_project().await.map(|p| p.id);
            self.project_id.replace(open.unwrap_or_default());
        }
        self.project_id.borrow().clone()
    }

    fn store(&self) -> HttpDecisions {
        HttpDecisions {
            folder: self.folder.clone(),
            project_id: self.project_id.borrow().clone(),
        }
    }

    /// See that what waits is stored. One task does it, however often this is asked, and it goes
    /// on until nothing waits: also when the screen is left, and while the server is away.
    pub(super) fn store_what_waits(&self) {
        if self.queue.is_empty() || self.sending.replace(true) {
            return;
        }
        let desk = self.clone();
        dioxus::core::spawn_forever(async move {
            loop {
                if !desk.store_once().await {
                    desk.tell_unsent(true);
                    tokio::time::sleep(DECISION_RETRY).await;
                } else if desk.queue.is_empty() {
                    break;
                }
            }
            desk.tell_unsent(false);
            desk.sending.set(false);
        });
    }

    /// Send what waits now. `false` when the store did not answer.
    pub(super) async fn store_once(&self) -> bool {
        if self.queue.availability() != Availability::Live {
            self.read(&DraftQueue::default()).await;
            if self.queue.availability() != Availability::Live {
                return false;
            }
        }
        let out = self
            .queue
            .send(&self.store(), |key| self.in_words(key))
            .await;
        self.tell(&out);
        if !out.changed.is_empty() {
            self.read(&DraftQueue::default()).await;
            self.tell_gave_way(&out.changed);
        }
        if let Some(e) = &out.unreachable {
            eprintln!("[camerata-ui] could not reach the decision store: {e}");
        }
        out.unreachable.is_none()
    }

    /// The row `key` names, as the reviewer reads it.
    fn in_words(&self, key: &str) -> String {
        self.screen
            .get()
            .and_then(|screen| screen.sites.peek().get(key).cloned())
            .or_else(|| key.split('\0').nth(1).map(str::to_string))
            .unwrap_or_else(|| key.to_string())
    }

    fn tell_unsent(&self, unsent: bool) {
        let before = self.unsent.replace(unsent);
        if let Some(mut screen) = self.screen.get().filter(|_| before != unsent) {
            screen.unsent.set(unsent);
            if unsent {
                crate::toast::push_toast(
                    screen.toasts,
                    crate::toast::ToastKind::Error,
                    UNSENT_DECISIONS,
                );
            }
        }
    }

    fn tell(&self, out: &SyncOutcome) {
        let Some(mut screen) = self.screen.get() else {
            return;
        };
        screen.replaced.note(&out.posted);
        // A refused change is shown until it is stored. Each new refusal is also toasted once.
        let texts: Vec<String> = out.refused.iter().map(|r| r.text()).collect();
        for text in &texts {
            if !screen.refused.peek().contains(text) {
                crate::toast::push_toast(
                    screen.toasts,
                    crate::toast::ToastKind::Error,
                    text.clone(),
                );
            }
        }
        if *screen.refused.peek() != texts {
            screen.refused.set(texts);
        }
        if out.stored_any || !out.changed.is_empty() {
            screen.stored += 1;
            screen.refresh += 1;
        }
    }

    fn tell_gave_way(&self, keys: &[String]) {
        for key in keys {
            let now = self
                .queue
                .shows(key)
                .map_or(TriageState::Unresolved.label(), |d| d.state.label());
            let text = format!(
                "{} was decided again elsewhere and is {now} now. Your earlier decision on it \
                 was not stored.",
                self.in_words(key)
            );
            match self.screen.get() {
                Some(mut screen) => {
                    crate::toast::push_toast(
                        screen.toasts,
                        crate::toast::ToastKind::Warning,
                        text.clone(),
                    );
                    screen.gave_way.write().push(text);
                }
                None => self.unread.borrow_mut().push(text),
            }
        }
    }
}
