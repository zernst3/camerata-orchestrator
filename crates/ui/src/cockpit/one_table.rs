//! What the Inspection page and its one table share (#1624).
//!
//! ```text
//! [ Queue 460 ] [ Conventions 39 ] [ No convention 1 ] [ Not assessed 1 ] [ Rule options 65 ]
//! ```
//!
//! - [`ViewControl`]: which button is on. One signal: the buttons, the digits, the palette, the
//!   export panel's doors and the rule hub all write it, so no two lists can be on at once.
//! - [`KeptTable`]: the table's search, filters, open groups, ticks, cursor and scroll. The page
//!   holds them, so a look at another button and back finds the table as it was.
//! - [`ReviewPage`]: what is above and beside the table of an inspection (its settings, the
//!   Engine Check sample), between the review shell and the table.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use camerata_api_types::review_view::ReviewShellView;
use camerata_api_types::review_view::{QueueRow, QueueView, TreeView};
use camerata_ui::review_io::WaitingDecisions;
use camerata_ui_core::inspection_views::{InspectionView, ViewCounts};
use camerata_ui_core::queue::{
    budget_line, has_needed_me_box, needed_me_checked, needed_me_enabled, needed_places_line,
    places_line, reason_cell, A_PLACE_HAS_ROWS, NEEDED_ME_HINT,
};
use camerata_ui_core::tree::after_decision::Saving;
use camerata_ui_core::tree::batch::TreeUndo;
use camerata_ui_core::tree::facets::TableTotals;
use camerata_ui_core::tree::jump::JumpOrigin;
use camerata_ui_core::tree::left_open::{LastLook, LeftOpen};
use camerata_ui_core::tree::state::TreeState;
use camerata_ui_core::tree::views::ViewState;
use camerata_ui_core::triage::KindSurface;
use dioxus::prelude::*;

use super::scan::RuleHubRequest;
use super::tree::{KeptOffer, TreePrompt};

/// The one signal that says which button of the Inspection page is on, and the numbers.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ViewControl {
    pub view: Signal<InspectionView>,
    /// The numbers the buttons show, as the page last drew them.
    pub counts: Signal<ViewCounts>,
    /// The rows the Queue's table holds, once it has read them. The table reads the server's
    /// rows, which a reviewer may have added to since the inspection: its number is the button's.
    pub queue_rows: Signal<Option<usize>>,
    /// The rows of the whole inspection, once the table has its tree.
    pub tree_rows: Signal<Option<usize>>,
    /// What the lines above the table need from it, once it has read its rows.
    pub totals: Signal<Option<TableTotals>>,
}

/// Where the table's decisions wait while the server does not answer, and the count of changes
/// there (the table says on a row that its decision is not stored yet).
#[derive(Clone)]
pub(crate) struct Waiting {
    pub store: Rc<dyn WaitingDecisions>,
    pub changed: Signal<u32>,
}

/// The table's state, held by the page.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct KeptTable {
    pub tree: Signal<Option<TreeView>>,
    pub state: Signal<TreeState>,
    pub prompt: Signal<Option<TreePrompt>>,
    pub undo: Signal<Option<TreeUndo>>,
    pub kept_offer: Signal<Option<KeptOffer>>,
    /// Findings that a ruling gave a row of their own, and the rows as they were before it.
    pub left_open: Signal<Option<LeftOpen>>,
    pub last_look: Signal<Option<LastLook>>,
    pub jump_origin: Signal<Option<JumpOrigin>>,
    /// The decisions that are on their way. They are the page's: one that is out when the reviewer
    /// presses another button is still out when the table is back.
    pub saving: Signal<Saving>,
    /// A key asked for the table: it takes the keyboard as soon as it is drawn, so the next arrow
    /// moves its cursor.
    pub wants_keyboard: Signal<bool>,
    /// A table is on the page.
    pub mounted: Signal<bool>,
    /// The page's count of writes as the table last answered it.
    pub answered: Signal<Option<u32>>,
    /// How often the tree was read. A write without an answer waits for the next one.
    pub reads: Signal<u32>,
    /// The start of the undo clock: an undo window goes on running while another button is on.
    pub epoch: std::time::Instant,
    /// How far down the table's own box and the page around it were scrolled.
    pub scroll: Signal<(f64, f64)>,
    /// The numbers of the strip as they were last read, and whose they are. A table that comes back
    /// while the server is away still says them.
    shell: Signal<Option<(String, ReviewShellView)>>,
    /// The project and inspection the state is of.
    of: Signal<Option<String>>,
}

impl KeptTable {
    /// For a component that is about to provide it, or a table that keeps its own.
    pub fn new() -> Self {
        Self {
            tree: Signal::new(None),
            state: Signal::new(TreeState::default()),
            prompt: Signal::new(None),
            undo: Signal::new(None),
            kept_offer: Signal::new(None),
            left_open: Signal::new(None),
            last_look: Signal::new(None),
            jump_origin: Signal::new(None),
            saving: Signal::new(Saving::default()),
            wants_keyboard: Signal::new(false),
            mounted: Signal::new(false),
            answered: Signal::new(None),
            reads: Signal::new(0),
            epoch: std::time::Instant::now(),
            scroll: Signal::new((0.0, 0.0)),
            shell: Signal::new(None),
            of: Signal::new(None),
        }
    }

    /// The strip's numbers as `of` last read them.
    pub fn shell_of(&self, of: &str) -> Option<ReviewShellView> {
        let read = self.shell.peek();
        read.as_ref()
            .filter(|(whose, _)| whose == of)
            .map(|(_, view)| view.clone())
    }

    /// Keep the strip's numbers `of` has just read.
    pub fn keep_shell(mut self, of: &str, view: &ReviewShellView) {
        self.shell.set(Some((of.to_string(), view.clone())));
    }

    /// A table of `of` mounts: take up what was kept of the same inspection, and start afresh for
    /// another one. `surface` is what the table is over.
    pub fn take_up(mut self, of: &str, surface: Option<KindSurface>) {
        if self.of.peek().as_deref() == Some(of) {
            self.state.write().resume();
            // The reads a prompt waited for ended with the table. (A write goes on, and answers in
            // the prompt.)
            let waits = matches!(
                self.prompt.peek().as_ref(),
                Some(TreePrompt::Planning { .. })
            );
            if waits {
                self.prompt.set(None);
            }
        } else {
            // A rule asked for before the first mount (`show_rule`) is a filter to keep.
            let first = self.of.peek().is_none();
            let view = self.state.peek().view.clone();
            self.tree.set(None);
            self.state.set(TreeState::default());
            if first {
                self.state.write().view = view;
            }
            self.prompt.set(None);
            self.undo.set(None);
            self.kept_offer.set(None);
            self.left_open.set(None);
            self.last_look.set(None);
            self.jump_origin.set(None);
            self.saving.set(Saving::default());
            self.answered.set(None);
            self.scroll.set((0.0, 0.0));
            self.of.set(Some(of.to_string()));
        }
        self.state.write().view.surface = surface;
    }

    /// Whether the page is still there and holds the table of `of`.
    pub fn is_of(&self, of: &str) -> bool {
        self.of
            .try_peek()
            .is_ok_and(|now| now.as_deref() == Some(of))
    }

    /// Show the rows of one rule: the search is the rule's id and every other filter is off.
    pub fn show_rule(mut self, rule_id: &str) {
        let view = ViewState {
            query: rule_id.to_string(),
            ..self.state.peek().view.cleared()
        };
        self.state.write().set_view(view);
    }
}

/// What the review shell and its one table share on the Inspection page.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ReviewPage {
    /// The settings are open above the table.
    pub settings_open: Signal<bool>,
    /// How many rows the engine's sample has, as the shell read it. `None` when the check is off.
    pub sampled: ReadSignal<Option<usize>>,
    /// The site key of the sample card on screen, and the one the table's cursor asks for.
    pub card: Signal<Option<String>>,
    pub wanted_card: Signal<Option<String>>,
}

/// Opens the Rule Hub, which the results screen draws over the page. Only a screen that draws it
/// provides this.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::cockpit) struct RuleHubDoor(pub Callback<RuleHubRequest>);

/// The rule id at the head of a row's pane: the door to the Rule Hub where there is one, else the
/// id alone.
#[component]
pub(crate) fn PaneRuleId(repo: String, rule_id: String) -> Element {
    let Some(RuleHubDoor(open)) = try_use_context::<RuleHubDoor>() else {
        return rsx! {
            span { class: "pane-rule", "{rule_id}" }
        };
    };
    let title = format!(
        "Everything this inspection knows about {rule_id}: its kind, its counts, the convention behind it and where it lives."
    );
    rsx! {
        button {
            class: "rule-hub-link pane-rule",
            "data-control": PANE_RULE_HUB,
            title: "{title}",
            onclick: move |_| {
                open.call(RuleHubRequest {
                    repo: repo.clone(),
                    rule_id: rule_id.clone(),
                });
            },
            "{rule_id}"
        }
    }
}

/// The `data-control` mark of the side pane's way to the Rule Hub.
pub(crate) const PANE_RULE_HUB: &str = "pane-rule-hub";

/// Opens the internal review-time stats, which the results screen draws over the page.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ReviewTimeDoor(pub Callback<()>);

/// The DOM id of the button of `view` in the row over the table. The Queue's is the one the page
/// always had.
pub(crate) fn view_button_id(view: InspectionView) -> String {
    match view {
        InspectionView::Queue => "review-open".to_string(),
        other => format!("view-{}", other.slug()),
    }
}

/// Press the button of `next` from a key in the table: the table goes, so the keyboard moves to
/// the button, where `1` to `6` work on. The page stays where it is scrolled, so the table comes
/// back at its place.
pub(crate) fn press_view_button(mut control: ViewControl, next: InspectionView) {
    if *control.view.peek() != next {
        control.view.set(next);
        super::viewer::focus_element_in_place(&view_button_id(next));
    }
}

/// The `data-chip` mark of the Engine Check filter and the `data-control` mark of the Held switch.
pub(crate) const ENGINE_CHIP: &str = "engine-check";
pub(crate) const HELD_SWITCH: &str = "review-held";

/// The Engine Check filter's state on the table's toolbar.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EngineChip {
    pub on: bool,
    pub count: usize,
}

/// The keys of the sampled rows.
pub(crate) fn sampled_keys(
    lane: &camerata_api_types::review_view::EngineCheckLane,
) -> Arc<BTreeSet<String>> {
    Arc::new(lane.cards.iter().map(|c| c.site.site_key.clone()).collect())
}

/// Above the table while the Escalated or Below the line filter is on: the line, what is on
/// either side of it, how often the reviewer needed to see a row, and the way to move it.
#[component]
pub(crate) fn EscalationBar(view: QueueView, on_settings: Callback<()>) -> Element {
    rsx! {
        div { class: "review-queue-head", "data-control": "escalation-bar",
            div { class: "review-queue-title",
                span { class: "review-queue-budget", "{budget_line(&view)}" }
                button {
                    class: "btn-edit-sm",
                    title: "Open the settings to change the rate or the floor (S)",
                    onclick: move |_| on_settings.call(()),
                    "Change"
                }
            }
            p { class: "review-queue-counts", title: "{A_PLACE_HAS_ROWS}",
                "{places_line(&view)}. {A_PLACE_HAS_ROWS}"
            }
            p { class: "review-queue-needed", "{needed_places_line(&view.needed_me)}" }
        }
    }
}

/// In the side pane of a row the engine put before the reviewer: why, and the "Needed me" box.
#[component]
pub(crate) fn EscalationWhy(row: QueueRow, on_needed_me: Callback<String>) -> Element {
    let key = row.candidate.key.clone();
    let enabled = needed_me_enabled(&row);
    rsx! {
        div { class: "node-head queue-why", "data-control": "escalation-why",
            p { class: "site-pane-line",
                span { class: "site-pane-label", "Escalated for" }
                "{reason_cell(&row)}"
            }
            if !row.candidate.why.is_empty() {
                p { class: "site-pane-line", span { class: "site-pane-label", "Why" } "{row.candidate.why}" }
            }
            if has_needed_me_box(&row) {
                label { class: "site-pane-line", title: if enabled { "" } else { "{NEEDED_ME_HINT}" },
                    input {
                        r#type: "checkbox",
                        checked: needed_me_checked(&row),
                        disabled: !enabled,
                        onchange: move |_| on_needed_me.call(key.clone()),
                    }
                    " Needed me: I needed to see this row"
                }
            }
        }
    }
}
