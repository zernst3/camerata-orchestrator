//! The open project's decisions on their way to the store: its queue
//! ([`camerata_ui_core::decision_queue`]) and the one task that empties it.
//!
//! The desk belongs to the project and not to the results screen. A reviewer who leaves the
//! results, opens Review or another tab while decisions are being stored, or while the server is
//! away, leaves nothing behind: the task goes on and the next screen of the project finds the
//! same desk.

use crate::cockpit::long_text::RuleWords;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use camerata_api_types::decisions::{ApplyKeptReq, Decision, NewDecisionReq, RevokeResp};
use camerata_ui::review_io::WaitingDecisions;
use camerata_ui_core::decision_queue::{DecisionQueue, NotTaken, Request};
use camerata_ui_core::decision_sync::SyncOutcome;
use camerata_ui_core::decisions::{Availability, DraftQueue};
use camerata_ui_core::tree::after_decision::Waits;

use super::*;
use crate::cockpit::decide_guard::use_decide_guard;

/// The `data-control` mark of the button that takes back a decision the server did not take.
pub(in crate::cockpit) const TAKE_BACK_CONTROL: &str = "decision-take-back";

/// What a second press says when the next line has only just come up under the button.
const NEXT_LINE_JUST_CAME: &str =
    "The next message has only just come up. Read it, then press again.";

/// Every decision the server did not take, each with the button that takes it back. The next line
/// moves up when one goes, so a double press must not take that one back too.
#[component]
pub(super) fn NotTakenLines(
    lines: Signal<Vec<NotTaken>>,
    desk: Signal<Option<DecisionDesk>>,
) -> Element {
    let guard = use_decide_guard::<Request>(NEXT_LINE_JUST_CAME);
    rsx! {
        for (at, NotTaken { text, request, take_back }) in lines().into_iter().enumerate() {
            div { class: "decisions-error", role: "alert", key: "{request:?}",
                span { RuleWords { text: text } " " }
                if let Some(label) = take_back {
                    button {
                        class: "btn-edit-sm",
                        "data-control": TAKE_BACK_CONTROL,
                        onclick: move |_| {
                            let Some(desk) = desk.peek().clone() else {
                                return;
                            };
                            if guard.may_decide(Some(&request), false).is_none() {
                                return;
                            }
                            desk.take_back(&request);
                            guard.came_up(lines.peek().get(at).map(|line| line.request.clone()));
                        },
                        "{label}"
                    }
                }
            }
        }
    }
}

/// The same lines under an export that was refused where no results are on the screen: without them
/// nobody could see there which decision holds the export, nor take it back.
#[component]
pub(super) fn NotTakenBesideAnExport(project_id: String) -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let desk = use_signal(|| {
        // The results screen shows them itself.
        let is_shown = try_consume_context::<DeskOnScreen>().is_some();
        let desks = try_consume_context::<DecisionDesks>().filter(|_| !is_shown)?;
        desks.read_before(&project_id)
    });
    let lines = use_signal(|| {
        desk.peek()
            .as_ref()
            .map_or_else(Vec::new, |d| d.not_taken())
    });
    let beside = Beside { lines, toasts };
    use_hook(|| {
        if let Some(desk) = &*desk.peek() {
            desk.beside.set(Some(beside));
        }
    });
    use_drop(move || {
        // Another may be up already.
        if let Some(desk) = desk.peek().as_ref() {
            if desk.beside.get() == Some(beside) {
                desk.beside.set(None);
            }
        }
    });
    rsx! {
        NotTakenLines { lines, desk }
    }
}

/// Where the lines go while no results are on the screen.
#[derive(Clone, Copy, PartialEq)]
struct Beside {
    lines: Signal<Vec<NotTaken>>,
    toasts: Signal<Vec<crate::toast::Toast>>,
}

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

    /// The desk of `project_id` when its decisions were read since the app started.
    fn read_before(&self, project_id: &str) -> Option<DecisionDesk> {
        let desk = self.0.borrow().get(project_id).cloned();
        desk.filter(|desk| desk.queue.was_read())
    }

    /// The desk of `project_id` for an export with no results on the screen, and what its next read
    /// starts from: after a restart the desk has not seen yet what waits in the saved draft. When
    /// nobody can say what waits: why.
    pub(super) async fn off_screen(
        &self,
        folder: &AppFolder,
        project_id: &str,
        toasts: Signal<Vec<crate::toast::Toast>>,
    ) -> Result<(DecisionDesk, DraftQueue), &'static str> {
        use camerata_ui_core::export_panel::{DECISIONS_NOT_READ, PROJECT_NOT_OPEN};
        let desk = self.of(folder, project_id);
        if desk.queue.was_read() {
            return Ok((desk, DraftQueue::default()));
        }
        let waiting = match load_onboarding_draft(&desk.folder).await {
            Ok(draft) => draft.map(|d| d.waiting()).unwrap_or_default(),
            Err(e) if e.kind == DraftLoadKind::NotRead => return Err(DECISIONS_NOT_READ),
            // As on the results screen: it is said, the draft stays as it is, and the store counts.
            Err(e) => {
                crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, e.message);
                DraftQueue::default()
            }
        };
        // The server gives the draft of the project that is open, whichever that is by now.
        match open_project_id(&desk.folder).await {
            Some(open) if open == project_id => Ok((desk, waiting)),
            Some(_) => Err(PROJECT_NOT_OPEN),
            None => Err(DECISIONS_NOT_READ),
        }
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
    /// Decisions the store refused, in words, until they are stored or taken back.
    pub(super) refused: Signal<Vec<NotTaken>>,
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
    /// An export that was refused with no results on the screen.
    beside: Rc<Cell<Option<Beside>>>,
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
            beside: Rc::default(),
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

    /// Whether the saved draft is the only place besides this app that has a decision, of those in
    /// `shown` or of the requests that wait. A memo that asks follows `shown`.
    pub(super) fn holds_alone(&self, shown: Signal<HashMap<String, Disposition>>) -> bool {
        self.queue.draft_alone_has_some(&shown.read())
    }

    /// The screen that shows the decisions in `shown` goes. Another may be up already.
    pub(super) fn step_down(&self, shown: Signal<HashMap<String, Disposition>>) {
        if self.screen.get().is_some_and(|up| up.dispositions == shown) {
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
        self.tell_gave_way(&read.gave_way, true);
        for ask in &read.asks_taken_back {
            self.tell_over(format!(
                "{} was stored and then taken back elsewhere. Decide again if you do not agree.",
                ask.words(&|key: &str| self.in_words(key))
            ));
        }
        for ask in &read.asks_ended {
            self.tell_over(ask.ended_text(&|key: &str| self.in_words(key)));
        }
        // One of the lines may be over with this read.
        self.tell_refused();
    }

    /// The reviewer takes back a request the server did not take, from the line that says so.
    pub(super) fn take_back(&self, request: &Request) {
        let now = camerata_ui::review_io::now();
        let words = |key: &str| self.in_words(key);
        let Some(said) = self.queue.take_back(request, &now, words) else {
            return;
        };
        let toasts = self.screen.get().map(|screen| screen.toasts);
        if let Some(toasts) = toasts.or(self.beside.get().map(|beside| beside.toasts)) {
            crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, said);
        }
        match request {
            Request::Row(key) => self.follow(key),
            Request::Whole(_) => self.follow_ask(),
        }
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
                match desk.store_once().await {
                    Pass::Away => {
                        was_away = true;
                        desk.tell_unsent(true);
                        tokio::time::sleep(DECISION_RETRY).await;
                    }
                    Pass::Failed => {
                        desk.tell_unsent(false);
                        tokio::time::sleep(DECISION_RETRY).await;
                    }
                    Pass::Done if desk.queue.is_empty() => break,
                    Pass::Done => {}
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
        self.tell_refused();
        self.store_what_waits();
    }

    /// The same for a whole request ([`camerata_ui_core::decision_queue::Ask`]): it is on its rows
    /// and in the saved draft.
    fn follow_ask(&self) {
        if let Some(mut screen) = self.screen.get() {
            screen.stored += 1;
            screen.waiting += 1;
        }
        self.tell_refused();
        self.store_what_waits();
    }

    /// Send what waits now.
    pub(super) async fn store_once(&self) -> Pass {
        if self.queue.availability() != Availability::Live {
            self.read(&DraftQueue::default()).await;
            if self.queue.availability() != Availability::Live {
                return Pass::Away;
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
        // Read first: a request that was refused can turn out to be over.
        if !out.changed.is_empty() || out.asks_over {
            self.read(&DraftQueue::default()).await;
        }
        self.tell(&out);
        self.tell_gave_way(&out.changed, false);
        for text in &out.told {
            self.tell_over(text.clone());
        }
        if let Some(e) = &out.unreachable {
            eprintln!("[camerata-ui] could not reach the decision store: {e}");
        }
        match (&out.unreachable, out.failed) {
            (Some(_), _) => Pass::Away,
            (None, true) => Pass::Failed,
            (None, false) => Pass::Done,
        }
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
        self.tell_refused();
        let Some(mut screen) = self.screen.get() else {
            return;
        };
        screen.replaced.note(&out.posted);
        if out.stored_any || !out.changed.is_empty() || !out.told.is_empty() {
            screen.stored += 1;
            screen.refresh += 1;
        }
    }

    fn not_taken(&self) -> Vec<NotTaken> {
        self.queue.not_taken(|key| self.in_words(key))
    }

    /// A change the server did not take is shown until it is stored or taken back. Each new one is
    /// also toasted once.
    fn tell_refused(&self) {
        if let Some(mut beside) = self.beside.get() {
            let lines = self.not_taken();
            if *beside.lines.peek() != lines {
                beside.lines.set(lines);
            }
        }
        let Some(mut screen) = self.screen.get() else {
            return;
        };
        let lines = self.not_taken();
        for NotTaken { text, .. } in &lines {
            if !screen.refused.peek().iter().any(|line| line.text == *text) {
                crate::toast::push_toast(
                    screen.toasts,
                    crate::toast::ToastKind::Error,
                    text.clone(),
                );
            }
        }
        if *screen.refused.peek() != lines {
            screen.refused.set(lines);
            screen.waiting += 1;
        }
    }

    /// Say of each row that the reviewer's decision on it gave way. `taken_back`: it had been
    /// stored, and another window took it back.
    fn tell_gave_way(&self, keys: &[String], taken_back: bool) {
        for key in keys {
            let now = self.queue.state_on(key);
            self.tell_over(gave_way_words(&self.in_words(key), now, taken_back));
        }
    }

    fn tell_over(&self, text: String) {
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

/// How one round of sending ended.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Pass {
    Done,
    /// The server does not answer.
    Away,
    /// It answers, and failed at one of the changes: that one is sent again after a moment.
    Failed,
}

/// What a reviewer reads about a decision of theirs that gave way on the row `site`, which is `now`
/// (`None`: it has no decision).
pub(super) fn gave_way_words(site: &str, now: Option<&str>, taken_back: bool) -> String {
    match now {
        None => format!(
            "The decision on {site} was taken back elsewhere and it is Unresolved now. Decide it \
             again if you do not agree."
        ),
        Some(state) if taken_back => format!(
            "The decision on {site} was taken back elsewhere and it is {state} now. Decide it \
             again if you do not agree."
        ),
        Some(state) => format!(
            "{site} was decided again elsewhere and is {state} now. Your earlier decision on it was \
             not stored."
        ),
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
        let Some(desk) = self.desk() else {
            return false;
        };
        if desk.queue.keep(req, sent) {
            desk.follow(&req.key);
        } else if sent {
            desk.queue.keep_ask(req);
            desk.follow_ask();
        } else {
            return false;
        }
        true
    }

    fn keep_undo(&self, decision_id: &str, whole_row: bool) {
        let Some(desk) = self.desk() else {
            return;
        };
        match desk.queue.keep_undo(decision_id, whole_row) {
            Some(key) => desk.follow(&key),
            None => {
                desk.queue.keep_undo_ask(decision_id, whole_row);
                desk.follow_ask();
            }
        }
    }

    fn keep_apply(&self, decision_id: &str, req: &ApplyKeptReq) {
        if let Some(desk) = self.desk() {
            desk.queue.keep_apply(decision_id, req);
            desk.follow_ask();
        }
    }

    fn in_the_way(&self, req: &NewDecisionReq) -> Option<&'static str> {
        self.desk()?.queue.in_the_way(req)
    }

    fn prepare(&self, req: &mut NewDecisionReq) {
        if let Some(desk) = self.desk() {
            desk.queue.prepare(req);
        }
    }

    fn stored(&self, req: &NewDecisionReq, done: &Decision) {
        if let Some(desk) = self.desk() {
            desk.queue.note_stored(done);
            desk.queue.over_with(req);
            desk.tell_refused();
        }
    }

    fn applied(&self, done: &Decision) {
        if let Some(desk) = self.desk() {
            desk.queue.note_stored(done);
            desk.queue.over_with_apply(&done.id);
            desk.tell_refused();
        }
    }

    fn taken_back(&self, done: &RevokeResp) {
        if let Some(desk) = self.desk() {
            desk.queue.note_taken_back(&done.revoked, &done.revoked_at);
        }
    }

    fn undo(&self, name: &str, whole_row: bool) -> bool {
        let Some(desk) = self.desk() else {
            return false;
        };
        if desk.queue.undo_ask(name).is_some() {
            // Everything under it goes too: that is on the row again once the undo is through.
            if let Some(under) = desk.queue.record_on(name).filter(|_| whole_row) {
                desk.queue.keep_undo_ask(&under, true);
            }
            desk.follow_ask();
            return true;
        }
        if !desk.queue.waits_alone(name) {
            return false;
        }
        self.change(name, |queue, now| match whole_row {
            true => queue.unresolve_waiting(name, now),
            false => queue.undo_waiting(name, now),
        });
        true
    }

    fn part_of_an_ask(&self, key: &str) -> Option<&'static str> {
        self.desk()?.queue.part_of_an_ask(key)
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
