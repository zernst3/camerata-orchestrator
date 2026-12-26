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

use camerata_api_types::decisions::NewDecisionReq;
use camerata_ui::review_io::WaitingDecisions;
use camerata_ui_core::decision_queue::DecisionQueue;
use camerata_ui_core::decision_sync::SyncOutcome;
use camerata_ui_core::decisions::{Availability, DraftQueue};
use camerata_ui_core::tree::after_decision::Waits;

use super::*;

/// The desks of the projects opened since the app started.
#[derive(Clone, Default)]
pub(in crate::cockpit) struct DecisionDesks(Rc<RefCell<HashMap<String, DecisionDesk>>>);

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
    /// Bumped when what waits may have changed, so the one table says it on the rows.
    pub(super) waiting: Signal<u32>,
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
    /// The page wants to read again, and the queue was being sent.
    read_soon: Rc<Cell<bool>>,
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
            read_soon: Rc::default(),
            unread: Rc::default(),
        }
    }

    /// The desk of the project `project_id` (blank when it is not known), with `screen` on it. A
    /// screen keeps the desk it opened with: another window may open another project on the same
    /// server meanwhile.
    pub(super) async fn open(
        desks: Option<DecisionDesks>,
        folder: &AppFolder,
        project_id: &str,
        mut screen: DeskScreen,
    ) -> Self {
        let desk = match desks {
            Some(desks) if !project_id.is_empty() => desks.of(folder, project_id),
            _ => Self::new(folder, project_id),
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
            screen.waiting += 1;
        }
        self.tell_gave_way(&read.gave_way);
    }

    /// The project the decisions and the draft belong to. Blank when none is open.
    pub(super) async fn project_id(&self) -> String {
        if self.project_id.borrow().is_empty() {
            let open = open_project_id(&self.folder).await;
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
            let mut was_away = false;
            loop {
                if !desk.store_once().await {
                    was_away = true;
                    desk.tell_unsent(true);
                    tokio::time::sleep(DECISION_RETRY).await;
                } else if desk.queue.is_empty() {
                    break;
                }
            }
            desk.tell_unsent(false);
            desk.sending.set(false);
            // The table left its reading to this: the pages it asked for meanwhile found no server.
            // Not after every run: a refresh reads the store and starts the next one, so a refused
            // decision would go round for ever.
            let read = desk.read_soon.take() || was_away;
            if let Some(mut screen) = desk.screen.get() {
                if read {
                    screen.refresh += 1;
                }
                screen.waiting += 1;
            }
        });
    }

    /// The queue changed the row `key` for the one table: the screen's copy follows, and the
    /// change is sent.
    fn follow(&self, key: &str) {
        if let Some(mut screen) = self.screen.get() {
            if self.shows.get() {
                let now = self.queue.shows(key);
                let mut shown = screen.dispositions.write();
                match now {
                    Some(d) => shown.insert(key.to_string(), d),
                    None => shown.remove(key),
                };
            }
            screen.waiting += 1;
        }
        self.store_what_waits();
    }

    /// Send what waits now. `false` when the store did not answer.
    pub(super) async fn store_once(&self) -> bool {
        if self.queue.availability() != Availability::Live {
            self.read(&DraftQueue::default()).await;
            if self.queue.availability() != Availability::Live {
                return false;
            }
            // The server answers, and one decision may still fail again and again: what was
            // decided beside it must not wait for that one.
            if self.read_soon.take() {
                if let Some(mut screen) = self.screen.get() {
                    screen.refresh += 1;
                }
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
            screen.waiting += 1;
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

/// The desk of the screen that is up, for the one table's decisions without an answer. It outlives
/// the screen like the desk does: a request that is still out when the reviewer leaves the results
/// hands its decision to the desk all the same.
#[derive(Clone, Default)]
pub(super) struct TableDesk(Rc<RefCell<Option<DecisionDesk>>>);

impl TableDesk {
    pub(super) fn set(&self, desk: &DecisionDesk) {
        self.0.replace(Some(desk.clone()));
    }

    fn desk(&self) -> Option<DecisionDesk> {
        self.0.borrow().clone()
    }

    fn change(&self, key: &str, change: impl Fn(&DecisionQueue, &str)) {
        if let Some(desk) = self.desk() {
            let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
            change(&desk.queue, &now);
            desk.follow(key);
        }
    }
}

impl WaitingDecisions for TableDesk {
    fn is_of(&self, project_id: &str) -> bool {
        self.desk()
            .is_some_and(|desk| *desk.project_id.borrow() == project_id)
    }

    fn keep(&self, req: &NewDecisionReq, sent: bool) -> bool {
        let desk = self.desk().filter(|desk| desk.queue.keep(req, sent));
        if let Some(desk) = &desk {
            desk.follow(&req.key);
        }
        desk.is_some()
    }

    fn keep_undo(&self, decision_id: &str) -> bool {
        let Some(desk) = self.desk() else {
            return false;
        };
        let key = desk.queue.keep_undo(decision_id);
        if let Some(key) = &key {
            desk.follow(key);
        }
        key.is_some()
    }

    fn undo(&self, key: &str) {
        self.change(key, |queue, now| queue.undo_waiting(key, now));
    }

    fn unresolve(&self, key: &str) {
        self.change(key, |queue, now| queue.unresolve_waiting(key, now));
    }

    fn rows(&self) -> Waits {
        self.desk()
            .map(|desk| Waits {
                rows: desk.queue.waiting_rows(),
                refused: desk.queue.refused(),
            })
            .unwrap_or_default()
    }

    fn decided(&self, key: &str) -> bool {
        self.desk()
            .is_some_and(|desk| desk.queue.shows(key).is_some())
    }

    fn stored_on(&self, key: &str) -> Option<String> {
        self.desk()?.queue.stored_on(key)
    }

    fn busy(&self) -> bool {
        self.desk().is_some_and(|desk| desk.sending.get())
    }

    fn read_soon(&self) {
        if let Some(desk) = self.desk() {
            desk.read_soon.set(true);
        }
    }
}
