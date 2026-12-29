//! What a person decided, ticked, picked and typed on the results of a project, kept above the
//! page like the inspection itself ([`super::RunSession`]).
//!
//! The results screen is taken down whenever another screen opens. What was only in it would go:
//! the decisions as the table and the export panel show them, the rows the release gate holds, the
//! ticks, the adopted conventions, the list that was open. So there is one [`ReviewSession`] for
//! each project, and the screen that comes back reads the same one.
//!
//! The saved draft stays what a restart goes on from. The server also puts rules into it that were
//! saved on another screen, so a screen that is back reads it once more and takes what changed
//! ([`camerata_ui_core::draft_follow`]).

use super::*;
use crate::cockpit::export_gate::HeldRows;
use crate::cockpit::one_table::ViewControl;
use crate::cockpit::review::ReviewHandle;
use camerata_ui_core::decision_queue::NotTaken;
use camerata_ui_core::decisions::Availability;
use camerata_ui_core::inspection_views::{InspectionView, ViewCounts};
use camerata_ui_core::tree::export::Door;
use camerata_ui_core::tree::facets::TableTotals;
use dioxus::core::{Runtime, ScopeId, Task};
use std::collections::{HashMap, HashSet};

/// The reviews of every project of this window.
pub(crate) type ReviewSessions = Sessions<ReviewSession>;

/// Signals of a longer-lived scope, each with what it starts from, and one way to start them all
/// again.
macro_rules! kept_signals {
    ($(#[$doc:meta])* struct $name:ident {
        $($(#[$field_doc:meta])* $field:ident: $of:ty = $start:expr,)*
    }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq)]
        pub(crate) struct $name {
            $($(#[$field_doc])* pub(super) $field: Signal<$of>,)*
        }

        impl $name {
            fn new_in(scope: ScopeId) -> Self {
                Self { $($field: Signal::new_in_scope($start, scope),)* }
            }

            fn start_again(self) {
                $(let mut field = self.$field; field.set($start);)*
            }
        }
    };
}

kept_signals! {
    /// What goes when another proposal of rules, or a new inspection, takes the place of the one
    /// it was made on.
    struct ReviewNow {
        /// The ticks and picks of the rules, the operator's own rules and where rules go.
        ticks: HashMap<String, Vec<String>> = HashMap::new(),
        picks: HashMap<String, String> = HashMap::new(),
        custom: Vec<CustomRuleView> = Vec::new(),
        /// The rule of one's own that is being written and not saved.
        writing: Option<OwnRuleDraft> = None,
        placement: HashMap<String, Vec<String>> = HashMap::new(),
        viewed_repo: String = String::new(),
        hidden_ticks: HashMap<String, Vec<String>> = HashMap::new(),
        /// The ticks and picks of the draft as it was last read or saved from here.
        in_draft: DraftRules = DraftRules::default(),
        /// The saved draft was read, and its ticks are in `ticks`.
        loaded: bool = false,
        ticks_in: bool = false,
        /// The saved draft cannot be read: nothing is written over it.
        unreadable: bool = false,
        last_saved: Option<String> = None,
        save_error: Option<String> = None,
        /// The saves that were started: the first goes on until the newest draft is saved.
        saving: Vec<(u32, Task)> = Vec::new(),

        /// The decisions on the screen, and how the store last answered.
        decided: HashMap<String, Disposition> = HashMap::new(),
        desk: Option<DecisionDesk> = None,
        availability: Option<Availability> = None,
        banner: Option<&'static str> = None,
        unsent: bool = false,
        refused: Vec<NotTaken> = Vec::new(),
        gave_way: Vec<String> = Vec::new(),
        sites: HashMap<String, String> = HashMap::new(),
        replaced: HashSet<String> = HashSet::new(),
        triage_view: TriageState = TriageState::Unresolved,
        order: OrderPreset = OrderPreset::default(),

        /// Which list is on, the numbers on the buttons, and the inspection they are of.
        view: InspectionView = InspectionView::default(),
        counts: ViewCounts = ViewCounts::default(),
        queue_rows: Option<usize> = None,
        tree_rows: Option<usize> = None,
        totals: Option<TableTotals> = None,
        report_shown: Option<String> = None,
        rule_filter: Option<String> = None,
        door: Option<Door> = None,

        /// The conventions adopted or skipped, and which of them were opened in this sitting of the
        /// app: a look at another screen does not end it, a new start does.
        adoption: AdoptionModel = AdoptionModel::new(),
        unopened_only: bool = false,
        /// The options staged for the next run and the ones accepted, and the inspection they are
        /// of.
        options_of: String = String::new(),
        options_staged: HashMap<String, String> = HashMap::new(),
        options_accepted: HashSet<String> = HashSet::new(),
    }
}

/// The rules part of the saved draft.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct DraftRules {
    pub(in crate::cockpit) ticks: HashMap<String, Vec<String>>,
    pub(in crate::cockpit) picks: HashMap<String, String>,
}

/// The review of one project's inspection.
#[derive(Clone)]
pub(crate) struct ReviewSession {
    scope: ScopeId,
    pub(in crate::cockpit) now: ReviewNow,
    /// Counts the writes of the table: whoever shows decisions reads them again.
    pub(in crate::cockpit) writes: Signal<u32>,
    /// Counts what the store took, so the saved draft lets go of it.
    pub(in crate::cockpit) stored: Signal<u32>,
    /// Counts the changes to what waits for the store.
    pub(in crate::cockpit) waiting: Signal<u32>,
    pub(in crate::cockpit) held: HeldRows,
    pub(in crate::cockpit) timer: ReviewHandle,
    /// One save at a time, whichever screen asked for it.
    pub(in crate::cockpit) saves: DraftSaves,
    pub(super) table_desk: TableDesk,
    /// The proposal these are over; `None` before the first and after a new start.
    over: Signal<Option<String>>,
}

impl KeptAbove for ReviewSession {
    fn new_in(scope: ScopeId) -> Self {
        Self {
            scope,
            now: ReviewNow::new_in(scope),
            writes: Signal::new_in_scope(0, scope),
            stored: Signal::new_in_scope(0, scope),
            waiting: Signal::new_in_scope(0, scope),
            held: HeldRows::new_in(scope),
            timer: ReviewHandle::new_in(scope),
            saves: DraftSaves::default(),
            table_desk: TableDesk::default(),
            over: Signal::new_in_scope(None, scope),
        }
    }
}

impl ReviewNow {
    /// The options staged and accepted on the inspection that started at `inspection`: another one
    /// has none.
    pub(super) fn options(
        self,
        inspection: &str,
    ) -> (Signal<HashMap<String, String>>, Signal<HashSet<String>>) {
        let Self {
            mut options_of,
            mut options_staged,
            mut options_accepted,
            ..
        } = self;
        if *options_of.peek() != inspection {
            options_of.set(inspection.to_string());
            options_staged.set(HashMap::new());
            options_accepted.set(HashSet::new());
        }
        (options_staged, options_accepted)
    }
}

impl ReviewSession {
    /// The results over `proposal` show from here on, with the rules `first` ticks and picks. What
    /// was kept over the same proposal is still there; the rest starts again.
    pub(super) fn take_up(&self, proposal: &str, report: &ScanReportView) {
        let mut over = self.over;
        if over.peek().as_deref() == Some(proposal) {
            return;
        }
        if over.peek().is_some() {
            self.start_again();
        }
        over.set(Some(proposal.to_string()));
        let ReviewNow {
            mut ticks,
            mut picks,
            mut viewed_repo,
            ..
        } = self.now;
        ticks.set(first_ticks(report));
        picks.set(first_picks(report));
        viewed_repo.set(report.repos.first().cloned().unwrap_or_default());
    }

    /// The project's inspection was set up anew. The decisions are on the server.
    pub(crate) fn start_anew(&self) {
        let mut over = self.over;
        if over.peek().is_some() {
            self.start_again();
            over.set(None);
        }
    }

    fn start_again(&self) {
        // A save that waits holds the draft that was just thrown away.
        for (_, save) in self.now.saving.peek().iter() {
            save.cancel();
        }
        self.saves.replace(Default::default());
        if let Some(desk) = self.now.desk.peek().as_ref() {
            desk.step_down(self.now.decided);
        }
        self.now.start_again();
        self.held.start_again();
        self.timer.start_again();
    }

    /// The results screen goes. What it shows stays up for the desk, unless it was the screen's own.
    pub(super) fn leave(&self) {
        self.timer.pause();
        if self.scope == dioxus::core::current_scope_id() {
            if let Some(desk) = self.now.desk.peek().as_ref() {
                desk.step_down(self.now.decided);
            }
        }
    }

    /// Run `save` to its end whichever screen shows by then, unless the project starts anew.
    pub(super) fn save_with(&self, save: impl std::future::Future<Output = ()> + 'static) {
        let mut saving = self.now.saving;
        let nth = saving.peek().last().map_or(0, |(last, _)| last + 1);
        let task = Runtime::current().in_scope(self.scope, || {
            dioxus::prelude::spawn(async move {
                save.await;
                saving.write().retain(|(other, _)| *other != nth);
            })
        });
        saving.write().push((nth, task));
    }

    pub(super) fn view_control(&self) -> ViewControl {
        ViewControl {
            view: self.now.view,
            counts: self.now.counts,
            queue_rows: self.now.queue_rows,
            tree_rows: self.now.tree_rows,
            totals: self.now.totals,
        }
    }

    /// What the desk writes to.
    pub(super) fn desk_screen(&self, toasts: Signal<Vec<crate::toast::Toast>>) -> DeskScreen {
        DeskScreen {
            dispositions: self.now.decided,
            availability: self.now.availability,
            banner: self.now.banner,
            unsent: self.now.unsent,
            refused: self.now.refused,
            gave_way: self.now.gave_way,
            sites: self.now.sites,
            replaced: ReplacedKeys(self.now.replaced),
            stored: self.stored,
            refresh: self.writes,
            waiting: self.waiting,
            toasts,
        }
    }

    /// The rules of the draft that is saved now, or was just read.
    pub(super) fn note_draft(
        &self,
        ticks: &HashMap<String, Vec<String>>,
        picks: &HashMap<String, String>,
    ) {
        let mut in_draft = self.now.in_draft;
        in_draft.set(DraftRules {
            ticks: ticks.clone(),
            picks: picks.clone(),
        });
    }

    /// Take over what became of the rules in the saved `draft` while another screen showed. `true`
    /// when something did: the rules table is then drawn anew.
    pub(super) fn follow_draft(
        &self,
        scan: &ScanReportView,
        shown: &ScanReportView,
        draft: &OnboardingDraft,
    ) -> bool {
        use camerata_ui_core::draft_follow::{picks_with_changes, ticks_with_changes};
        let ReviewNow {
            mut ticks,
            mut picks,
            mut hidden_ticks,
            ..
        } = self.now;
        let before = self.now.in_draft.peek().clone();
        let mine = with_hidden(ticks.peek().clone(), &hidden_ticks.peek());
        let mut now = ticks_with_changes(&mine, &before.ticks, &draft.repo_selection);
        let picked = picks_with_changes(&picks.peek(), &before.picks, &draft.chosen);
        self.note_draft(&draft.repo_selection, &draft.chosen);
        let changed = now != mine || *picks.peek() != picked;
        if changed {
            hidden_ticks.set(set_hidden_aside(scan, shown, &mut now));
            ticks.set(now);
            picks.set(picked);
        }
        changed
    }
}
