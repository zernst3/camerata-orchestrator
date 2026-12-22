use super::*;

/// The DOM id of the stack's focusable root. The keydown handler lives here, and the viewer's
/// close hands the keyboard back to it.
pub(in crate::cockpit) const STACK_ID: &str = "camerata-stack";

/// The DOM id of the stacked view's reason field (the Queue's has its own).
pub(super) const STACK_REASON_ID: &str = "camerata-stack-reason";

/// DOM ids of the controls a mounted test needs to find (and a screen reader to name).
pub(in crate::cockpit) const STACK_UNDO_ID: &str = "camerata-stack-undo";
pub(in crate::cockpit) const STACK_CONFIRM_ID: &str = "camerata-stack-act-confirm";
pub(in crate::cockpit) const STACK_DEBT_ID: &str = "camerata-stack-act-debt";
pub(in crate::cockpit) const STACK_IGNORE_ID: &str = "camerata-stack-act-ignore";
pub(in crate::cockpit) const STACK_FP_ID: &str = "camerata-stack-act-fp";
pub(in crate::cockpit) const STACK_PREV_ID: &str = "camerata-stack-page-prev";
pub(in crate::cockpit) const STACK_NEXT_ID: &str = "camerata-stack-page-next";

/// The selector of the focused card, for the follow-scroll.
pub(super) const SELECTED_CARD: &str = ".sk-card-sel";

/// The DOM id of a "Review all N stacked" button in the deviation bulk bar, so closing the stack
/// can give the keyboard back to the button that opened it.
pub(in crate::cockpit) fn bar_door_id(index: usize) -> String {
    format!("camerata-stack-door-{index}")
}

/// The DOM id focus returns to when the stack closes.
pub(in crate::cockpit) fn origin_focus_id(origin: StackOrigin) -> String {
    match origin {
        StackOrigin::Pane => super::super::scan::DETAIL_PANE_ID.to_string(),
        StackOrigin::BulkBar(index) => bar_door_id(index),
    }
}

/// A request to show a stack. Written by the Queue (the pane's `B`, the bulk bar's button) into
/// the link's `open`, read by [`StackRoot`].
#[derive(Clone, PartialEq)]
pub(in crate::cockpit) struct StackOpen {
    /// A new number per opening, so a second opening is a fresh host (clean prompt, checkboxes
    /// and request) and not the previous one with its state.
    pub id: u64,
    /// The group's header line (`rule_group_label`).
    pub label: String,
    /// The group's rows in the table's order.
    pub rows: Vec<FindingView>,
    pub origin: StackOrigin,
    /// The finding the pane was on, so the cursor starts on its card.
    pub anchor: Option<String>,
}

/// Everything the stack needs from the Queue's table, registered by `FindingsTable`.
#[derive(Clone)]
pub(in crate::cockpit) struct StackLink {
    /// The open stack, or `None`. The Queue writes it to open; it also reads it (the viewer's
    /// close checks whether to hand the keyboard to the stack).
    pub open: Signal<Option<StackOpen>>,
    pub dispositions: Signal<HashMap<String, Disposition>>,
    /// Every Queue row, for decision memory (B.5): the stack's reason prompt looks for what the
    /// draft already decided about the checked cards' shapes among these.
    pub all_findings: Arc<Vec<FindingView>>,
    /// The inspected commit per repo, from the report's `audited_refs`.
    pub shas: Arc<HashMap<String, String>>,
    pub project_id: String,
    /// The release gate's read, when the cards are decided as a group (the Queue's stack): the
    /// decision buttons wait for its first answer. `None` when each card is a decision of its own
    /// (the tree's and the Escalations lane's stack).
    pub gate: Option<Signal<crate::cockpit::export_gate::GateRead>>,
    pub undo_entry: Signal<Option<UndoEntry>>,
    pub now_ms: Signal<u64>,
    pub on_undo: Callback<()>,
    /// The Queue's one write path with an undo: these rows to this state with this reason.
    /// Answers `true` only when a disposition was written.
    pub on_dispose: Callback<(Vec<FindingView>, TriageState, String), bool>,
    /// Aim the Queue's cursor at this finding and open the viewer on it. Answers `true` when it
    /// opened (a finding that has left the table cannot be opened, and the Queue says so).
    pub on_open_viewer: Callback<String, bool>,
    /// Close the stack. Carries the key of the card the curator was on, so the Queue can put its
    /// cursor there, and gives the keyboard back to where the stack was opened from.
    pub on_close: Callback<Option<String>>,
}

impl PartialEq for StackLink {
    fn eq(&self, other: &Self) -> bool {
        self.open == other.open
            && self.dispositions == other.dispositions
            && Arc::ptr_eq(&self.all_findings, &other.all_findings)
            && Arc::ptr_eq(&self.shas, &other.shas)
            && self.project_id == other.project_id
            && self.gate == other.gate
            && self.undo_entry == other.undo_entry
            && self.now_ms == other.now_ms
            && self.on_undo == other.on_undo
            && self.on_dispose == other.on_dispose
            && self.on_open_viewer == other.on_open_viewer
            && self.on_close == other.on_close
    }
}

/// Where the Queue registers its [`StackLink`]. Provided by the results view.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::cockpit) struct StackSlot(pub Signal<Option<StackLink>>);

// ── What a card shows ────────────────────────────────────────────────────────────────────

/// One card, as data. Built by [`card_views`] from the page's rows, the disposition map and the
/// windows the batch endpoint returned.
#[derive(Clone, PartialEq)]
pub(in crate::cockpit) struct StackCardView {
    /// The finding key made safe for an attribute (`dom_key`).
    pub key: String,
    /// `path:line`.
    pub location: String,
    /// `critical` / `high` / `medium` / `low`, for the dot.
    pub severity_class: String,
    pub severity: String,
    /// The row's disposition: Unresolved, Confirmed, Ignored, Tech debt or False positive.
    pub status: String,
    /// The reason recorded with a decision, for the tooltip.
    pub status_title: String,
    pub checked: bool,
    pub focused: bool,
    /// The stored line, shown when there is no window.
    pub snippet: String,
    /// The code around the line, when the batch endpoint answered for this card and the pane's
    /// gate accepted it.
    pub window: Option<PaneContext>,
    /// What the card's "Ask about this finding" sends (#454).
    pub ask: crate::cockpit::ask::AskTarget,
}

/// The cards of the current page. A card has a window only when `windows` holds one for its key
/// (it was accepted by `accept`, which is the pane's gate), so everything else is the stored
/// snippet: the degradation floor.
pub(in crate::cockpit) fn card_views(
    state: &StackState,
    dispositions: &HashMap<String, Disposition>,
    windows: &HashMap<String, PaneContext>,
) -> Vec<StackCardView> {
    state
        .page_rows()
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let key = finding_key(f);
            let disposition = finding_state(dispositions, f);
            StackCardView {
                key: dom_key(&key),
                location: format!("{}:{}", f.path, f.line),
                severity_class: severity_class(&f.severity).to_string(),
                severity: f.severity.clone(),
                status: disposition.label().to_string(),
                status_title: dispositions
                    .get(&key)
                    .map(|d| d.reason.clone())
                    .filter(|_| disposition.requires_reason())
                    .unwrap_or_default(),
                checked: state.is_checked(f, dispositions),
                focused: i == state.cursor(),
                snippet: f.snippet.clone(),
                window: windows.get(&key).cloned(),
                ask: crate::cockpit::ask::AskTarget::of_finding(f),
            }
        })
        .collect()
}

/// Where the code for the page on screen stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::cockpit) enum CodeLoad {
    /// The request has not finished (the cards show their stored lines meanwhile).
    Pending,
    /// The server did not answer: the code was never read, so nothing is known about it.
    Failed,
    /// The server answered. `shown` of `total` cards have the code around them.
    Done { shown: usize, total: usize },
}

/// The sentence under the header about the code on the cards, or `None` while there is nothing to
/// say. Cards without the code show the stored line only, and the curator is told why, rather
/// than left to wonder whether the code was missing, refused or merely slow. A server that did
/// not answer is a different sentence from a server that answered "not at that commit": the
/// first says nothing about the code.
pub(in crate::cockpit) fn context_note(load: CodeLoad) -> Option<String> {
    match load {
        CodeLoad::Pending => None,
        CodeLoad::Failed => Some(
            "The server did not answer the request for the code around these findings, so cards \
             without it show the stored line only. Reopen the stack to ask again."
                .to_string(),
        ),
        CodeLoad::Done { shown, total } if shown >= total => None,
        CodeLoad::Done { shown: 0, total } => Some(format!(
            "The code around these {total} findings could not be read at the inspected commit. \
             Each card shows its stored line only."
        )),
        CodeLoad::Done { shown, total } => Some(format!(
            "{} of {total} cards show the stored line only: the code around them could \
             not be read at the inspected commit.",
            total - shown
        )),
    }
}

/// The key strip, from the key list the tests hold to the map.
pub(in crate::cockpit) fn key_strip() -> String {
    STACK_KEY_ROWS
        .iter()
        .map(|r| format!("{}  {}", r.label, r.action))
        .collect::<Vec<_>>()
        .join("   \u{b7}   ")
}
