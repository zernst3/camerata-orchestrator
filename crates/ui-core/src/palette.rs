//! The review command palette (`WORK_ORDER_REVIEW_SPEED.md` B.8, code viewer step 7d), as pure
//! logic.
//!
//! One list of the review actions that already exist, reachable from the keyboard and filtered as
//! the reviewer types. The palette adds no action of its own. Each entry names an action that
//! something else already performs, and the Dioxus layer runs it through the same function that
//! thing calls:
//!
//! - A pane entry (decide the focused row, move the cursor, open the code viewer, stack the
//!   group) carries the [`PaneCommand`] its hotkey produces. [`pane_entries`] asks
//!   [`pane_command`] for it with the hotkey, so the entry and the key are the same value by
//!   construction, and a test pins that no hotkey is left unresolved.
//! - The rest (undo, the pane's rule and detail buttons, the Order select, the timer's Pause /
//!   Resume button, the strip's stats button) are [`PaletteAction`] variants naming that control.
//!
//! What this module owns: which entries exist for the state of the review ([`entries`]), how a
//! typed query narrows them ([`filter`]), the cursor in the narrowed list ([`PaletteState`]),
//! what a key means inside the palette ([`palette_key`]), the key that opens it
//! ([`palette_open_key`]) and the gate that refuses it ([`palette_gate`]). It writes nothing and
//! decides nothing about a finding.
//!
//! # The gate
//!
//! Like the stacked view's `stack_focus`, the palette is refused while a reason prompt is open.
//! A reason prompt owns the keyboard and its row set is a promise the heading has made; a palette
//! that ran a decision, moved the cursor or switched the order from beside it would break that
//! promise. It is refused over the code viewer and the stacked view too: they are layers that own
//! the keyboard, and the palette's entries act on the Queue underneath.

use crate::inspection_views::{view_buttons, InspectionView, ViewCounts};
use crate::order_preset::OrderPreset;
use crate::tree::keys::{tree_command, CursorKind, TreeCommand};
use crate::tree::order::ReviewOrder;
use crate::tree::shell::Lane;
use crate::triage::{
    pane_command, state_hotkey, FocusMove, KeyMods, PaneCommand, PaneFocus, TriageState,
};

// ── The gate ─────────────────────────────────────────────────────────────────────────────

/// Whether the palette may open now, and if not, why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteGate {
    /// Nothing owns the keyboard: open it.
    Open,
    /// A reason prompt (the pane's or the toolbar's) is open and owns the keyboard.
    ReasonPrompt,
    /// The code viewer or the stacked view is open over the Queue.
    Overlay,
    /// A dialog is open over the Queue (the full-detail view, the Rule Hub, the review-time
    /// view, or any other `.rule-modal-overlay`). It is drawn above the palette, so the palette
    /// would open where nobody can see it.
    Modal,
}

/// THE PALETTE'S GATE, as a pure function of what is open. A reason prompt is named before an
/// overlay, so the reviewer is told about the one that has something half-written in it.
/// `modal_open` is the page's own answer to "is any dialog up", read from the DOM when the chord
/// was pressed, so a dialog this code has never heard of is still refused.
pub fn palette_gate(reason_prompt_open: bool, overlay_open: bool, modal_open: bool) -> PaletteGate {
    if reason_prompt_open {
        PaletteGate::ReasonPrompt
    } else if overlay_open {
        PaletteGate::Overlay
    } else if modal_open {
        PaletteGate::Modal
    } else {
        PaletteGate::Open
    }
}

impl PaletteGate {
    /// Whether the palette may open.
    pub fn is_open(self) -> bool {
        self == Self::Open
    }

    /// What to tell the reviewer when the palette was asked for and refused. `None` when open.
    pub fn refusal(self) -> Option<&'static str> {
        match self {
            Self::Open => None,
            Self::ReasonPrompt => {
                Some("Finish or cancel the reason first, then open the command palette.")
            }
            Self::Overlay => Some(
                "Close the code viewer or the stacked view first, then open the command palette.",
            ),
            Self::Modal => Some("Close the open dialog first, then open the command palette."),
        }
    }
}

// ── The keys ─────────────────────────────────────────────────────────────────────────────

/// Whether this press asks for the palette: Ctrl+K or Cmd+K (a letter either case, so Caps Lock
/// does not matter), with no Alt. Plain letters are the pane's and Ctrl / Cmd chords are not
/// (`pane_command` refuses them), so the chord can never be read as a disposition.
pub fn palette_open_key(key: &str, mods: KeyMods) -> bool {
    (mods.ctrl || mods.meta) && !mods.alt && key.eq_ignore_ascii_case("k")
}

/// What a press inside the palette's field asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteKey {
    /// Close it and give the keyboard back to where it was.
    Close,
    /// Move the highlight.
    Move(FocusMove),
    /// Run the highlighted entry.
    Run,
    /// Tab and Shift+Tab: the keyboard stays in the palette (a focus trap). The palette is a
    /// modal layer; letting Tab walk out would put the keyboard on the pane under it while the
    /// palette is still drawn.
    Trap,
}

/// THE PALETTE'S KEY MAP, a whitelist like the pane's, the viewer's and the stack's: any key not
/// named here is `None` and is typed into the field (or ignored). The open chord is not here: it
/// is heard at the document, by the review bridge, which toggles the palette (open or closed).
pub fn palette_key(key: &str, mods: KeyMods) -> Option<PaletteKey> {
    if mods.ctrl || mods.alt || mods.meta {
        return None;
    }
    match key {
        "Tab" => Some(PaletteKey::Trap),
        "Escape" => Some(PaletteKey::Close),
        "Enter" => Some(PaletteKey::Run),
        "ArrowDown" => Some(PaletteKey::Move(FocusMove::Down)),
        "ArrowUp" => Some(PaletteKey::Move(FocusMove::Up)),
        _ => None,
    }
}

// ── The entries ──────────────────────────────────────────────────────────────────────────

/// What running an entry does. Every variant names something that already exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteAction {
    /// A pane command: what the pane does for the hotkey that produces the same value.
    Pane(PaneCommand),
    /// The pane's Undo button.
    Undo,
    /// The pane's rule id button: the Rule Hub on the focused finding's rule.
    OpenHub,
    /// The pane's Full detail button.
    FullDetail,
    /// The Order select, set to this cut.
    SetOrder(OrderPreset),
    /// The strip's Pause / Resume button.
    ToggleTimer,
    /// The strip's Review time button.
    OpenStats,
    /// The Help menu's "Start walkthrough": the inspection walkthrough, from its first step.
    StartWalkthrough,
    /// The review shell: switch to this lane (the same switch as its tab and its digit key).
    GoLane(Lane),
    /// The review shell: the Escalations lane, with the cursor on the first row that still needs
    /// a decision.
    FirstNeedingDecision,
    /// The one table's Order select, set to this order (#1588).
    SetTableOrder(ReviewOrder),
    /// Press the button of the Inspection page that shows `view` (#1624).
    GoView(InspectionView),
    /// Open the review settings above the table.
    OpenReviewSettings,
    /// The one table's Export CSV button (#1588).
    ExportTableCsv,
    /// A command of the one table: what the table does for the key that produces the same value.
    Table(TreeCommand),
}

impl PaletteAction {
    /// Whether the keyboard should go back to where it was after this action ran.
    ///
    /// False for an action that opens something which takes the keyboard itself (the code
    /// viewer, the stacked view, a reason prompt, the hub, the detail modal, the stats view):
    /// handing focus back after those would take it from the thing just opened.
    pub fn returns_focus(self) -> bool {
        match self {
            Self::Pane(PaneCommand::Dispose(_) | PaneCommand::MoveFocus(_)) => true,
            Self::Pane(
                PaneCommand::PromptFor(_) | PaneCommand::OpenCode | PaneCommand::OpenStack,
            ) => false,
            Self::Undo | Self::SetOrder(_) | Self::ToggleTimer => true,
            // The walkthrough's popup takes the keyboard itself.
            Self::OpenHub | Self::FullDetail | Self::OpenStats | Self::StartWalkthrough => false,
            // A lane takes the keyboard itself, and so does the row the cursor is put on.
            Self::GoLane(_) | Self::FirstNeedingDecision => false,
            // So do another button's list and the settings.
            Self::GoView(_) | Self::OpenReviewSettings => false,
            // The table stays where it was; the keyboard goes back to its row.
            Self::SetTableOrder(_) | Self::ExportTableCsv => true,
            Self::Table(TreeCommand::Move(_)) => true,
            // A prompt, a form, the viewer or the stack takes it; after a decision that is saved
            // at once the table takes it itself, because only the table knows which it was.
            Self::Table(_) => false,
        }
    }
}

/// One line of the palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteEntry {
    pub action: PaletteAction,
    /// What the line says.
    pub label: String,
    /// The key that does the same thing elsewhere, shown at the right (`C`, `Down`), or empty.
    pub hint: String,
    /// Extra words the filter matches besides the label (`fp`, `next`, `debt`).
    pub keywords: &'static str,
}

/// What the entries depend on: only the state of the review, never a finding's content.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PaletteContext {
    /// A row is focused: the entries that act on it exist.
    pub has_focus: bool,
    /// The focused row belongs to a group the stacked view can show.
    pub stackable: bool,
    /// The five-second undo is live (the pane is showing its Undo button).
    pub can_undo: bool,
    /// The cut the Queue is in now, left out of the Order entries.
    pub order: OrderPreset,
    /// The timer's button word (`Pause` or `Resume`), or `None` when this surface has no timer.
    pub timer_button: Option<String>,
    /// The strip's stats button exists.
    pub has_stats: bool,
}

/// A pane hotkey, the line it gets, and the words it also answers to. The action is not written
/// here: it is whatever [`pane_command`] returns for the key.
struct PaneSpec {
    key: &'static str,
    label: &'static str,
    keywords: &'static str,
    /// Only when the focused row can be stacked.
    needs_stackable: bool,
}

/// The pane's keys that decide, move and open, in the order the palette lists them. The four
/// dispositions come first and are derived from [`TriageState`] (below), so this list holds the
/// rest.
const PANE_SPECS: [PaneSpec; 4] = [
    PaneSpec {
        key: "ArrowDown",
        label: "Next finding",
        keywords: "down move cursor",
        needs_stackable: false,
    },
    PaneSpec {
        key: "ArrowUp",
        label: "Previous finding",
        keywords: "up move cursor back",
        needs_stackable: false,
    },
    PaneSpec {
        key: "o",
        label: "Open in the code viewer",
        keywords: "source file view",
        needs_stackable: false,
    },
    PaneSpec {
        key: "b",
        label: "Review this group stacked",
        keywords: "bulk cards same fix",
        needs_stackable: true,
    },
];

/// The words each disposition's line also answers to.
fn decision_keywords(state: TriageState) -> &'static str {
    match state {
        TriageState::Confirmed => "accept real yes",
        TriageState::Ignored => "skip reason",
        TriageState::TechDebt => "debt later ticket",
        TriageState::FalsePositive => "fp wrong noise reason",
        TriageState::MergedInto => "merge duplicate same cause",
        TriageState::Unresolved => "",
    }
}

/// The line for a disposition.
fn decision_label(state: TriageState) -> String {
    match state {
        TriageState::Confirmed => "Confirm this finding".to_string(),
        TriageState::Ignored => "Ignore this finding (asks for a reason)".to_string(),
        TriageState::TechDebt => "Save this finding as tech debt".to_string(),
        TriageState::FalsePositive => {
            "Mark this finding a false positive (asks for a reason)".to_string()
        }
        TriageState::MergedInto => {
            "Merge this finding into another (asks for a reason)".to_string()
        }
        TriageState::Unresolved => "Move this finding to Unresolved".to_string(),
    }
}

/// How a key is shown in a hint: a letter in capitals, an arrow by its direction.
fn key_hint(key: &str) -> String {
    match key.strip_prefix("Arrow") {
        Some(direction) => direction.to_string(),
        None => key.to_uppercase(),
    }
}

/// The pane entries: each is the command the pane's own key map returns for the key, never a
/// second description of what the key does. A key the map no longer knows yields no entry (and a
/// test fails), so an entry can never run something the key would not.
pub fn pane_entries(stackable: bool) -> Vec<PaletteEntry> {
    let decisions = TriageState::all()
        .into_iter()
        .filter(|s| s.is_decided())
        .filter_map(|state| {
            let key = state_hotkey(state)?;
            Some(PaletteEntry {
                action: PaletteAction::Pane(pane_command(PaneFocus::Cursor, key, KeyMods::none())?),
                label: decision_label(state),
                hint: key_hint(key),
                keywords: decision_keywords(state),
            })
        });
    let rest = PANE_SPECS
        .iter()
        .filter(|spec| stackable || !spec.needs_stackable)
        .filter_map(|spec| {
            Some(PaletteEntry {
                action: PaletteAction::Pane(pane_command(
                    PaneFocus::Cursor,
                    spec.key,
                    KeyMods::none(),
                )?),
                label: spec.label.to_string(),
                hint: key_hint(spec.key),
                keywords: spec.keywords,
            })
        });
    decisions.chain(rest).collect()
}

fn entry(action: PaletteAction, label: &str, keywords: &'static str) -> PaletteEntry {
    PaletteEntry {
        action,
        label: label.to_string(),
        hint: String::new(),
        keywords,
    }
}

/// Every entry for this state of the review, in the order they are listed when nothing is typed.
/// An entry whose control is not on screen does not exist: no line the reviewer can pick that
/// would do nothing.
pub fn entries(ctx: &PaletteContext) -> Vec<PaletteEntry> {
    let mut out = Vec::new();
    if ctx.has_focus {
        out.extend(pane_entries(ctx.stackable));
        out.push(entry(
            PaletteAction::FullDetail,
            "Show the full detail of this finding",
            "modal enclosing block",
        ));
        out.push(entry(
            PaletteAction::OpenHub,
            "Open the Rule Hub for this finding's rule",
            "rule convention",
        ));
    }
    if ctx.can_undo {
        out.push(entry(
            PaletteAction::Undo,
            "Undo the last decision",
            "revert back",
        ));
    }
    for preset in OrderPreset::ALL {
        if preset == ctx.order {
            continue;
        }
        out.push(PaletteEntry {
            action: PaletteAction::SetOrder(preset),
            label: format!("Order the Queue: {}", preset.label()),
            hint: String::new(),
            keywords: "sort cut group",
        });
    }
    // The Help menu's item, reachable from the keyboard here. Always listed: it needs no row.
    out.extend(strip_entries(
        ctx.timer_button.as_deref(),
        ctx.has_stats,
        true,
    ));
    out
}

/// The lines of the strip's buttons and the Help menu, each only where its control is: the
/// timer's button (by the word on it), Review time and the walkthrough.
pub fn strip_entries(
    timer_button: Option<&str>,
    has_stats: bool,
    has_walkthrough: bool,
) -> Vec<PaletteEntry> {
    let mut out = Vec::new();
    if let Some(button) = timer_button {
        out.push(PaletteEntry {
            action: PaletteAction::ToggleTimer,
            label: format!("{button} the review timer"),
            hint: String::new(),
            keywords: "pause resume stop start clock",
        });
    }
    if has_stats {
        out.push(entry(
            PaletteAction::OpenStats,
            "Show the review time",
            "stats hours minutes",
        ));
    }
    if has_walkthrough {
        out.push(entry(
            PaletteAction::StartWalkthrough,
            WALKTHROUGH_LABEL,
            "help guide tour guided inspection tutorial",
        ));
    }
    out
}

/// What the one table's own lines depend on: where its cursor is and which of its controls act
/// there now, never a finding's content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableContext {
    pub order: ReviewOrder,
    /// What the cursor is on.
    pub at: CursorKind,
    /// The group under the cursor can be decided as one.
    pub group_allowed: bool,
    /// The site detail beside the table can open a form (the Engine Check cards are not there).
    pub forms: bool,
    /// The rows under the cursor can be stacked.
    pub stackable: bool,
    /// The Rule Hub can open on the row under the cursor.
    pub has_hub: bool,
    /// The undo bar's button is live.
    pub can_undo: bool,
}

/// The line for a decision on the group under the cursor. Each opens the form with the plan.
fn group_decision_label(state: TriageState) -> Option<&'static str> {
    Some(match state {
        TriageState::Confirmed => "Confirm this group (a note is optional)",
        TriageState::Ignored => "Ignore this group (asks for a reason)",
        TriageState::TechDebt => "Save this group as tech debt (asks for a reason)",
        TriageState::FalsePositive => "Mark this group a false positive (asks for a reason)",
        TriageState::MergedInto | TriageState::Unresolved => return None,
    })
}

/// The two letters of a group's severity, one after the other.
const GROUP_SEVERITY_KEYS: &str = "E S";

/// The one table's lines that act on what its cursor is on, then Undo. Each is the command the
/// table's own key map returns for the key: a line can never do something the key would not, and
/// a key that does nothing there has no line.
pub fn table_row_entries(ctx: &TableContext) -> Vec<PaletteEntry> {
    let command = |key: &str| tree_command(PaneFocus::Cursor, key, KeyMods::none(), ctx.at);
    let mut out = Vec::new();
    for key in ["c", "i", "t", "f"] {
        let Some(cmd) = command(key) else { continue };
        let (state, label) = match cmd {
            TreeCommand::Site(PaneCommand::Dispose(st) | PaneCommand::PromptFor(st)) => {
                (st, decision_label(st))
            }
            TreeCommand::BatchPrompt(st) if ctx.group_allowed => match group_decision_label(st) {
                Some(label) => (st, label.to_string()),
                None => continue,
            },
            _ => continue,
        };
        out.push(PaletteEntry {
            action: PaletteAction::Table(cmd),
            label,
            hint: key_hint(key),
            keywords: decision_keywords(state),
        });
    }
    let rest = [
        (
            "m",
            decision_label(TriageState::MergedInto),
            decision_keywords(TriageState::MergedInto),
            ctx.forms,
        ),
        (
            "ArrowDown",
            "Next row".to_string(),
            "down move cursor finding",
            true,
        ),
        (
            "ArrowUp",
            "Previous row".to_string(),
            "up move cursor back finding",
            true,
        ),
        (
            "o",
            "Open in the code viewer".to_string(),
            "source file view",
            true,
        ),
        (
            "b",
            "Review this group stacked".to_string(),
            "bulk cards same fix",
            ctx.stackable,
        ),
    ];
    for (key, label, keywords, on) in rest {
        let Some(cmd) = command(key).filter(|c| on && *c != TreeCommand::RowLeft) else {
            continue;
        };
        out.push(PaletteEntry {
            action: PaletteAction::Table(cmd),
            label,
            hint: key_hint(key),
            keywords,
        });
    }
    if ctx.at == CursorKind::Node && ctx.group_allowed {
        out.push(PaletteEntry {
            action: PaletteAction::Table(TreeCommand::GroupSeverity),
            label: "Change the severity of this group (asks for a reason)".to_string(),
            hint: GROUP_SEVERITY_KEYS.to_string(),
            keywords: "edit critical high medium low rows",
        });
    }
    if ctx.has_hub {
        out.push(entry(
            PaletteAction::OpenHub,
            "Open the Rule Hub for this finding's rule",
            "rule convention",
        ));
    }
    if ctx.can_undo {
        out.push(entry(
            PaletteAction::Undo,
            "Undo the last decision",
            "revert back",
        ));
    }
    out
}

/// Whether the line acts on what the table's cursor is on, so that it must not run once the cursor
/// is somewhere else than when the palette opened.
pub fn acts_on_cursor(action: PaletteAction) -> bool {
    match action {
        PaletteAction::Table(cmd) => !matches!(cmd, TreeCommand::Move(_)),
        PaletteAction::OpenHub => true,
        _ => false,
    }
}

/// What to say when it is.
pub const CURSOR_MOVED: &str =
    "The table's cursor moved while the palette was open. Open the palette again to run it.";

/// The entries of the review shell's palette (Ctrl or Cmd K from any lane): one line to go to each
/// lane, and the filters that land on a row. Nothing here acts on a finding: each line moves the
/// reviewer to a place the tabs and keys already reach.
pub fn shell_entries() -> Vec<PaletteEntry> {
    let mut out: Vec<PaletteEntry> = Lane::ALL
        .into_iter()
        .map(|lane| PaletteEntry {
            action: PaletteAction::GoLane(lane),
            label: format!("Go to {}", lane.label()),
            hint: lane.digit().to_string(),
            keywords: lane_keywords(lane),
        })
        .collect();
    out.push(entry(
        PaletteAction::FirstNeedingDecision,
        "Show the first escalated row that needs a decision",
        "needed need undecided open pending queue next",
    ));
    out
}

/// The palette of the Inspection page's one table (#1624): one line for each button above it, the
/// settings, and the first escalated row that needs a decision. The table's own lines
/// ([`table_entries`]) follow while it is on. Nothing here acts on a finding.
pub fn page_entries(counts: &ViewCounts) -> Vec<PaletteEntry> {
    let mut out: Vec<PaletteEntry> = view_buttons(counts)
        .into_iter()
        .map(|(view, _)| PaletteEntry {
            action: PaletteAction::GoView(view),
            label: format!("Show {}", view.label()),
            hint: view.digit().to_string(),
            keywords: view_keywords(view),
        })
        .collect();
    out.push(entry(
        PaletteAction::FirstNeedingDecision,
        "Show the first escalated row that needs a decision",
        "needed need undecided open pending queue",
    ));
    out.push(entry(
        PaletteAction::OpenReviewSettings,
        "Open the review settings",
        "rate floor formula models sample gear",
    ));
    out
}

/// [`page_entries`] for a table with no buttons above it.
pub fn table_page_entries() -> Vec<PaletteEntry> {
    page_entries(&ViewCounts::default())
        .into_iter()
        .filter(|e| !matches!(e.action, PaletteAction::GoView(_)))
        .collect()
}

/// The words each button's line also answers to.
fn view_keywords(view: InspectionView) -> &'static str {
    match view {
        InspectionView::Queue => "findings review tree table rows triage",
        InspectionView::Conventions => "standards adopt skip",
        InspectionView::NoConvention => "split rule ruling recommend",
        InspectionView::NotAssessed => "could not judge",
        InspectionView::RuleOptions => "alternatives options",
        InspectionView::Patterns => "observation repositories",
    }
}

/// The lines the Tree lane adds to the shell's palette (#1588): the order the table is not in, and
/// Export CSV of the rows shown. Nothing here acts on a finding.
pub fn table_entries(order: ReviewOrder) -> Vec<PaletteEntry> {
    let mut out: Vec<PaletteEntry> = ReviewOrder::ALL
        .into_iter()
        .filter(|o| *o != order)
        .map(|o| PaletteEntry {
            action: PaletteAction::SetTableOrder(o),
            label: format!("Order the table: {}", o.label()),
            hint: String::new(),
            keywords: "order sort layout group grouped list",
        })
        .collect();
    out.push(entry(
        PaletteAction::ExportTableCsv,
        "Export CSV of the rows shown",
        "csv save download spreadsheet file",
    ));
    out
}

/// The words each lane's line also answers to.
fn lane_keywords(lane: Lane) -> &'static str {
    match lane {
        Lane::Tree => "groups nodes sites batch",
        Lane::Escalations => "queue line budget candidates",
        Lane::EngineCheck => "qc quality verdict yes no cards",
        Lane::Flat => "queue table rows all",
        Lane::Settings => "rate floor formula models sample",
    }
}

/// The label of the walkthrough's line, the same words as the Help menu's item.
pub const WALKTHROUGH_LABEL: &str = "Start walkthrough";

// ── Staleness ────────────────────────────────────────────────────────────────────────────

/// Whether `chosen`, picked from a list built when the palette opened, still means what it said
/// now (`fresh` is the list for the state of the review at run time). `None` when it does, and
/// then it may run. Otherwise what to tell the reviewer, and nothing runs:
///
/// - its action is gone (the focused row left the table in a refresh, the undo window shut): it
///   is no longer available;
/// - its action is there under another label (the timer was paused or resumed by itself since
///   the palette opened): running it would do the opposite of what the line said.
pub fn stale_note(chosen: &PaletteEntry, fresh: &[PaletteEntry]) -> Option<String> {
    if fresh.contains(chosen) {
        return None;
    }
    Some(match fresh.iter().find(|e| e.action == chosen.action) {
        Some(now) => format!(
            "\u{201c}{}\u{201d} changed while the palette was open and is now \u{201c}{}\u{201d}. Open the palette again to run it.",
            chosen.label, now.label
        ),
        None => format!(
            "\u{201c}{}\u{201d} is no longer available: the review changed while the palette was open.",
            chosen.label
        ),
    })
}

// ── Filtering ────────────────────────────────────────────────────────────────────────────

/// The entries that match `query`, in the order given (stable, so the list does not reshuffle
/// while the reviewer types).
///
/// Every word of the query must appear, in either case, in the entry's label, its hint or its
/// keywords. An empty or blank query matches everything.
pub fn filter<'a>(entries: &'a [PaletteEntry], query: &str) -> Vec<&'a PaletteEntry> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    entries
        .iter()
        .filter(|e| {
            let haystack = format!("{} {} {}", e.label, e.hint, e.keywords).to_lowercase();
            words.iter().all(|w| haystack.contains(w.as_str()))
        })
        .collect()
}

// ── The cursor ───────────────────────────────────────────────────────────────────────────

/// What is typed and which line of the narrowed list is highlighted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PaletteState {
    query: String,
    cursor: usize,
}

impl PaletteState {
    pub fn new() -> Self {
        Self::default()
    }

    /// What is typed.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The field changed. The highlight goes back to the first line: the list under it is a
    /// different list.
    pub fn set_query(&mut self, query: String) {
        self.query = query;
        self.cursor = 0;
    }

    /// The highlighted line's position among `shown` lines (0 when there are none).
    pub fn cursor(&self, shown: usize) -> usize {
        self.cursor.min(shown.saturating_sub(1))
    }

    /// Move the highlight within `shown` lines. It stops at either end and does not wrap.
    pub fn move_cursor(&mut self, dir: FocusMove, shown: usize) {
        let at = self.cursor(shown);
        self.cursor = match dir {
            FocusMove::Down => (at + 1).min(shown.saturating_sub(1)),
            FocusMove::Up => at.saturating_sub(1),
        };
    }

    /// The highlighted entry among the narrowed list, or `None` when nothing matches.
    pub fn selected<'a>(&self, shown: &[&'a PaletteEntry]) -> Option<&'a PaletteEntry> {
        shown.get(self.cursor(shown.len())).copied()
    }
}

#[cfg(test)]
mod shell_tests {
    use super::*;

    const EVERY_PLACE: [CursorKind; 5] = [
        CursorKind::None,
        CursorKind::Node,
        CursorKind::Site,
        CursorKind::OutlierSite,
        CursorKind::LeftSite,
    ];

    fn table(at: CursorKind) -> TableContext {
        TableContext {
            order: ReviewOrder::Flat,
            at,
            group_allowed: true,
            forms: true,
            stackable: true,
            has_hub: true,
            can_undo: true,
        }
    }

    /// The old Queue's palette could decide a row; the one table's could not.
    #[test]
    fn each_line_of_the_table_is_the_command_its_key_gives_there() {
        for at in EVERY_PLACE {
            for e in table_row_entries(&table(at)) {
                let PaletteAction::Table(cmd) = e.action else {
                    continue;
                };
                let key = match e.hint.as_str() {
                    GROUP_SEVERITY_KEYS => {
                        let then = crate::tree::keys::group_edit_command("s", KeyMods::none());
                        assert_eq!((at, then), (CursorKind::Node, Some(cmd)));
                        continue;
                    }
                    "Down" => "ArrowDown".to_string(),
                    "Up" => "ArrowUp".to_string(),
                    letter => letter.to_lowercase(),
                };
                assert_eq!(
                    tree_command(PaneFocus::Cursor, &key, KeyMods::none(), at),
                    Some(cmd),
                    "{at:?}: {}",
                    e.label
                );
                assert_ne!(
                    cmd,
                    TreeCommand::RowLeft,
                    "{at:?}: a line that does nothing"
                );
            }
        }
    }

    /// Enter runs the first line found: "next row" must not leave the table.
    #[test]
    fn next_row_finds_the_table_s_own_line_alone() {
        let mut all = page_entries(&ViewCounts::default());
        all.extend(table_row_entries(&table(CursorKind::Site)));
        let labels = |query: &str| -> Vec<String> {
            let found = filter(&all, query);
            found.iter().map(|e| e.label.clone()).collect()
        };
        assert_eq!(labels("next row"), ["Next row"]);
        assert_eq!(labels("previous row"), ["Previous row"]);
    }

    #[test]
    fn the_lines_follow_what_the_cursor_is_on() {
        let hints = |ctx: TableContext| -> String {
            table_row_entries(&ctx)
                .iter()
                .map(|e| e.hint.clone())
                .filter(|h| !h.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(hints(table(CursorKind::Site)), "C I T F M Down Up O B");
        assert_eq!(
            hints(table(CursorKind::OutlierSite)),
            "C I T F M Down Up O B"
        );
        assert_eq!(hints(table(CursorKind::Node)), "C I T F Down Up B E S");
        // A row that left the view and no row at all: nothing to decide.
        for at in [CursorKind::LeftSite, CursorKind::None] {
            assert_eq!(hints(table(at)), "Down Up", "{at:?}");
        }
        assert_eq!(
            hints(TableContext {
                group_allowed: false,
                stackable: false,
                ..table(CursorKind::Node)
            }),
            "Down Up"
        );
        assert_eq!(
            hints(TableContext {
                forms: false,
                stackable: false,
                ..table(CursorKind::Site)
            }),
            "C I T F Down Up O"
        );
    }

    #[test]
    fn a_group_line_says_group_and_whether_it_needs_a_reason() {
        for e in table_row_entries(&table(CursorKind::Node)) {
            if let PaletteAction::Table(TreeCommand::BatchPrompt(st)) = e.action {
                assert!(e.label.contains("this group"), "{}", e.label);
                let end = if st.group_requires_reason() {
                    "(asks for a reason)"
                } else {
                    "(a note is optional)"
                };
                assert!(e.label.ends_with(end), "{}", e.label);
            }
        }
    }

    #[test]
    fn undo_the_hub_and_the_strips_lines_are_there_only_with_their_controls() {
        let none = TableContext {
            has_hub: false,
            can_undo: false,
            ..table(CursorKind::Site)
        };
        let has = |list: &[PaletteEntry], a: PaletteAction| list.iter().any(|e| e.action == a);
        for a in [PaletteAction::Undo, PaletteAction::OpenHub] {
            assert!(has(&table_row_entries(&table(CursorKind::Site)), a));
            assert!(!has(&table_row_entries(&none), a));
        }
        assert!(strip_entries(None, false, false).is_empty());
        let all = strip_entries(Some("Resume"), true, true);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].label, "Resume the review timer");
        for e in table_row_entries(&table(CursorKind::Site))
            .iter()
            .chain(&all)
        {
            for dash in ['\u{2014}', '\u{2013}'] {
                assert!(!e.label.contains(dash), "{}", e.label);
            }
        }
    }

    #[test]
    fn what_acts_on_the_cursor_is_known_and_a_move_gives_the_keyboard_back() {
        for e in table_row_entries(&table(CursorKind::Site)) {
            let moves = matches!(e.action, PaletteAction::Table(TreeCommand::Move(_)));
            assert_eq!(
                acts_on_cursor(e.action),
                !moves && e.action != PaletteAction::Undo,
                "{}",
                e.label
            );
            assert_eq!(
                e.action.returns_focus(),
                moves || e.action == PaletteAction::Undo,
                "{}",
                e.label
            );
        }
    }

    /// #1588: the old Queue's palette set its order; the one table's palette sets the order it is
    /// not in, and exports the rows shown.
    #[test]
    fn the_tree_lanes_palette_offers_the_other_order_and_export_csv() {
        for order in ReviewOrder::ALL {
            let all = table_entries(order);
            let orders: Vec<ReviewOrder> = all
                .iter()
                .filter_map(|e| match e.action {
                    PaletteAction::SetTableOrder(o) => Some(o),
                    _ => None,
                })
                .collect();
            let others: Vec<ReviewOrder> = ReviewOrder::ALL
                .into_iter()
                .filter(|o| *o != order)
                .collect();
            assert_eq!(orders, others, "only the orders not in use");
            for o in ReviewOrder::ALL {
                let named = filter(&all, &format!("order the table: {}", o.label()));
                assert_eq!(
                    named.len(),
                    usize::from(o != order),
                    "the line names the order it sets"
                );
            }
            let csv = filter(&all, "csv");
            assert_eq!(csv.len(), 1, "{csv:?}");
            assert_eq!(csv[0].action, PaletteAction::ExportTableCsv);
            assert_eq!(filter(&all, "export").len(), 1);
            for e in &all {
                assert!(
                    e.action.returns_focus(),
                    "{}: the row keeps the keyboard",
                    e.label
                );
            }
        }
    }

    #[test]
    fn the_page_palette_has_a_line_for_each_button_and_none_for_one_that_is_not_there() {
        let mut counts = ViewCounts::default();
        for patterns in [None, Some(3)] {
            counts.patterns = patterns;
            let all = page_entries(&counts);
            let views: Vec<InspectionView> = all
                .iter()
                .filter_map(|e| match e.action {
                    PaletteAction::GoView(v) => Some(v),
                    _ => None,
                })
                .collect();
            let buttons: Vec<InspectionView> =
                view_buttons(&counts).into_iter().map(|(v, _)| v).collect();
            assert_eq!(views, buttons);
            assert_eq!(filter(&all, "settings").len(), 1);
            assert_eq!(filter(&all, "needed").len(), 1);
        }
    }

    #[test]
    fn the_shell_palette_has_a_line_for_each_lane_and_needed_finds_the_decision_filter() {
        let all = shell_entries();
        for lane in Lane::ALL {
            let hits: Vec<_> = filter(&all, &format!("go to {}", lane.label()))
                .into_iter()
                .filter(|e| e.action == PaletteAction::GoLane(lane))
                .collect();
            assert_eq!(hits.len(), 1, "one line takes you to {}", lane.label());
        }
        let needed = filter(&all, "needed");
        assert_eq!(needed.len(), 1, "{needed:?}");
        assert_eq!(needed[0].action, PaletteAction::FirstNeedingDecision);
        assert!(
            needed[0].label.contains("needs a decision"),
            "{}",
            needed[0].label
        );
        for e in &all {
            assert!(
                !e.action.returns_focus(),
                "{}: a lane takes the keyboard itself",
                e.label
            );
            assert!(
                !e.label.contains('\u{2014}') && !e.label.contains('\u{2013}'),
                "{}",
                e.label
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> PaletteContext {
        PaletteContext {
            has_focus: true,
            stackable: true,
            can_undo: true,
            order: OrderPreset::Curated,
            timer_button: Some("Pause".to_string()),
            has_stats: true,
        }
    }

    fn mods(ctrl: bool, alt: bool, meta: bool) -> KeyMods {
        KeyMods {
            ctrl,
            alt,
            meta,
            shift: false,
        }
    }

    fn labels(list: &[&PaletteEntry]) -> Vec<String> {
        list.iter().map(|e| e.label.clone()).collect()
    }

    // ── The gate ──

    #[test]
    fn the_palette_is_refused_under_a_prompt_over_an_overlay_and_under_a_dialog() {
        assert_eq!(palette_gate(false, false, false), PaletteGate::Open);
        assert_eq!(palette_gate(true, false, false), PaletteGate::ReasonPrompt);
        assert_eq!(palette_gate(false, true, false), PaletteGate::Overlay);
        assert_eq!(palette_gate(false, false, true), PaletteGate::Modal);
        // A prompt is named before anything else, then an overlay before a dialog.
        assert_eq!(palette_gate(true, true, true), PaletteGate::ReasonPrompt);
        assert_eq!(palette_gate(false, true, true), PaletteGate::Overlay);
        assert!(palette_gate(false, false, false).is_open());
        assert!(!palette_gate(true, false, false).is_open());
        assert!(!palette_gate(false, true, false).is_open());
        assert!(!palette_gate(false, false, true).is_open());
    }

    #[test]
    fn a_refusal_says_why_and_an_open_gate_says_nothing() {
        assert_eq!(PaletteGate::Open.refusal(), None);
        assert!(PaletteGate::ReasonPrompt
            .refusal()
            .unwrap()
            .contains("reason"));
        assert!(PaletteGate::Overlay.refusal().unwrap().contains("viewer"));
        assert!(PaletteGate::Modal.refusal().unwrap().contains("dialog"));
        for gate in [
            PaletteGate::ReasonPrompt,
            PaletteGate::Overlay,
            PaletteGate::Modal,
        ] {
            assert!(!gate.refusal().unwrap().contains('\u{2014}'), "no em-dash");
            assert!(!gate.refusal().unwrap().contains('\u{2013}'), "no en-dash");
        }
    }

    // ── The keys ──

    #[test]
    fn ctrl_k_and_cmd_k_open_it_and_a_plain_k_does_not() {
        assert!(palette_open_key("k", mods(true, false, false)));
        assert!(palette_open_key("k", mods(false, false, true)));
        assert!(palette_open_key("K", mods(true, false, false)), "Caps Lock");
        assert!(!palette_open_key("k", mods(false, false, false)));
        assert!(
            !palette_open_key("k", mods(true, true, false)),
            "Alt claims it"
        );
        assert!(!palette_open_key("j", mods(true, false, false)));
    }

    #[test]
    fn the_open_chord_is_never_a_disposition() {
        // The pane refuses every Ctrl / Cmd press, so the chord cannot be a command there.
        for m in [mods(true, false, false), mods(false, false, true)] {
            assert_eq!(pane_command(PaneFocus::Cursor, "k", m), None);
        }
    }

    #[test]
    fn the_palette_key_map_is_a_whitelist() {
        let none = KeyMods::none();
        assert_eq!(palette_key("Escape", none), Some(PaletteKey::Close));
        assert_eq!(palette_key("Enter", none), Some(PaletteKey::Run));
        assert_eq!(
            palette_key("ArrowDown", none),
            Some(PaletteKey::Move(FocusMove::Down))
        );
        assert_eq!(
            palette_key("ArrowUp", none),
            Some(PaletteKey::Move(FocusMove::Up))
        );
        // Tab and Shift+Tab are trapped, so the keyboard cannot walk out to the pane.
        assert_eq!(palette_key("Tab", none), Some(PaletteKey::Trap));
        let shift = KeyMods {
            shift: true,
            ..KeyMods::none()
        };
        assert_eq!(palette_key("Tab", shift), Some(PaletteKey::Trap));
        // The open chord is the bridge's, not the field's.
        assert_eq!(palette_key("k", mods(true, false, false)), None);
        // Everything else is typing.
        for typed in ["c", "i", "t", "f", "o", "b", "a", " ", "Backspace"] {
            assert_eq!(palette_key(typed, none), None, "{typed}");
        }
        // A chord is not Enter.
        assert_eq!(palette_key("Enter", mods(true, false, false)), None);
    }

    // ── The entries ──

    #[test]
    fn every_pane_hotkey_resolves_to_an_entry_so_none_is_silently_dropped() {
        // `pane_entries` skips a key the map no longer knows; this makes that loud.
        let list = pane_entries(true);
        assert_eq!(list.len(), 4 + PANE_SPECS.len(), "{list:?}");
        assert_eq!(
            pane_entries(false).len(),
            list.len() - 1,
            "B needs a stackable row"
        );
    }

    #[test]
    fn each_pane_entry_is_the_command_its_key_produces() {
        // The entry and the key are one value: pressing the key and picking the line cannot
        // differ, because the line's action is read from the key map.
        for e in pane_entries(true) {
            let PaletteAction::Pane(cmd) = e.action else {
                panic!("a pane entry carries a pane command: {e:?}");
            };
            let key = match e.hint.as_str() {
                "Down" => "ArrowDown".to_string(),
                "Up" => "ArrowUp".to_string(),
                letter => letter.to_lowercase(),
            };
            assert_eq!(
                pane_command(PaneFocus::Cursor, &key, KeyMods::none()),
                Some(cmd),
                "{}",
                e.label
            );
        }
    }

    #[test]
    fn a_decision_that_needs_a_reason_prompts_and_one_that_does_not_applies() {
        let list = pane_entries(true);
        let action_for =
            |state: TriageState| {
                list.iter()
                    .find_map(|e| match e.action {
                        PaletteAction::Pane(
                            PaneCommand::Dispose(s) | PaneCommand::PromptFor(s),
                        ) if s == state => Some(e.action),
                        _ => None,
                    })
                    .unwrap()
            };
        assert_eq!(
            action_for(TriageState::Confirmed),
            PaletteAction::Pane(PaneCommand::Dispose(TriageState::Confirmed))
        );
        assert_eq!(
            action_for(TriageState::TechDebt),
            PaletteAction::Pane(PaneCommand::Dispose(TriageState::TechDebt))
        );
        assert_eq!(
            action_for(TriageState::Ignored),
            PaletteAction::Pane(PaneCommand::PromptFor(TriageState::Ignored))
        );
        assert_eq!(
            action_for(TriageState::FalsePositive),
            PaletteAction::Pane(PaneCommand::PromptFor(TriageState::FalsePositive))
        );
    }

    /// Ruling a row out always opens the reason prompt, whatever the row carries, so a row the
    /// engine flagged "possible false positive" is never ruled out with no reason typed. The
    /// command takes no row: the prompt cannot depend on the flag.
    #[test]
    fn ruling_a_row_out_always_prompts_for_a_reason() {
        assert!(TriageState::FalsePositive.requires_reason());
        assert_eq!(
            PaneCommand::decide(TriageState::FalsePositive),
            PaneCommand::PromptFor(TriageState::FalsePositive)
        );
    }

    #[test]
    fn decide_is_the_one_split_between_apply_and_prompt() {
        for state in TriageState::all() {
            let cmd = PaneCommand::decide(state);
            assert_eq!(
                matches!(cmd, PaneCommand::PromptFor(_)),
                state.requires_reason(),
                "{state:?}"
            );
            if let Some(key) = state_hotkey(state) {
                assert_eq!(
                    pane_command(PaneFocus::Cursor, key, KeyMods::none()),
                    Some(cmd)
                );
            }
        }
    }

    #[test]
    fn with_no_focused_row_only_the_global_entries_exist() {
        let ctx = PaletteContext {
            has_focus: false,
            ..full()
        };
        for e in entries(&ctx) {
            assert!(
                !matches!(
                    e.action,
                    PaletteAction::Pane(_) | PaletteAction::FullDetail | PaletteAction::OpenHub
                ),
                "{e:?} needs a focused row"
            );
        }
    }

    #[test]
    fn an_entry_exists_only_when_its_control_does() {
        let bare = PaletteContext {
            has_focus: false,
            stackable: false,
            can_undo: false,
            order: OrderPreset::Curated,
            timer_button: None,
            has_stats: false,
        };
        let list = entries(&bare);
        assert!(!list.iter().any(|e| e.action == PaletteAction::Undo));
        assert!(!list.iter().any(|e| e.action == PaletteAction::ToggleTimer));
        assert!(!list.iter().any(|e| e.action == PaletteAction::OpenStats));
        let all = entries(&full());
        assert!(all.iter().any(|e| e.action == PaletteAction::Undo));
        assert!(all.iter().any(|e| e.action == PaletteAction::ToggleTimer));
        assert!(all.iter().any(|e| e.action == PaletteAction::OpenStats));
    }

    #[test]
    fn the_walkthrough_line_is_always_there_and_found_by_its_words() {
        let bare = PaletteContext::default();
        for ctx in [bare, full()] {
            let list = entries(&ctx);
            let line = list
                .iter()
                .find(|e| e.action == PaletteAction::StartWalkthrough)
                .expect("the walkthrough line");
            assert_eq!(line.label, WALKTHROUGH_LABEL);
            assert_eq!(WALKTHROUGH_LABEL, "Start walkthrough");
        }
        let list = entries(&full());
        for query in ["walkthrough", "guided", "tour", "help"] {
            let found = filter(&list, query);
            assert!(
                found
                    .iter()
                    .any(|e| e.action == PaletteAction::StartWalkthrough),
                "{query}"
            );
        }
    }

    #[test]
    fn the_order_entries_leave_out_the_current_cut() {
        let list = entries(&full());
        let orders: Vec<OrderPreset> = list
            .iter()
            .filter_map(|e| match e.action {
                PaletteAction::SetOrder(p) => Some(p),
                _ => None,
            })
            .collect();
        assert_eq!(orders.len(), OrderPreset::ALL.len() - 1);
        assert!(!orders.contains(&OrderPreset::Curated));
    }

    #[test]
    fn the_timer_entry_says_the_button_word() {
        let paused = PaletteContext {
            timer_button: Some("Resume".to_string()),
            ..full()
        };
        let list = entries(&paused);
        let timer = list
            .iter()
            .find(|e| e.action == PaletteAction::ToggleTimer)
            .unwrap();
        assert_eq!(timer.label, "Resume the review timer");
    }

    #[test]
    fn the_listing_order_is_stable() {
        assert_eq!(entries(&full()), entries(&full()));
    }

    #[test]
    fn no_entry_text_has_a_dash_of_any_width() {
        for e in entries(&full()) {
            for text in [&e.label, &e.hint] {
                assert!(
                    !text.contains('\u{2014}') && !text.contains('\u{2013}'),
                    "{e:?}"
                );
            }
        }
    }

    #[test]
    fn only_actions_that_take_the_keyboard_themselves_skip_the_focus_return() {
        use PaneCommand::*;
        let t = TriageState::Confirmed;
        for (action, returns) in [
            (PaletteAction::Pane(Dispose(t)), true),
            (PaletteAction::Pane(MoveFocus(FocusMove::Down)), true),
            (PaletteAction::Pane(PromptFor(TriageState::Ignored)), false),
            (PaletteAction::Pane(OpenCode), false),
            (PaletteAction::Pane(OpenStack), false),
            (PaletteAction::Undo, true),
            (PaletteAction::SetOrder(OrderPreset::ByFile), true),
            (PaletteAction::ToggleTimer, true),
            (PaletteAction::OpenHub, false),
            (PaletteAction::FullDetail, false),
            (PaletteAction::OpenStats, false),
            (PaletteAction::StartWalkthrough, false),
        ] {
            assert_eq!(action.returns_focus(), returns, "{action:?}");
        }
    }

    // ── Filtering and the cursor ──

    #[test]
    fn a_blank_query_matches_everything_in_order() {
        let list = entries(&full());
        assert_eq!(filter(&list, "").len(), list.len());
        assert_eq!(filter(&list, "   ").len(), list.len());
        let shown = filter(&list, "");
        assert_eq!(
            labels(&shown),
            list.iter().map(|e| e.label.clone()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_filter_matches_every_word_in_either_case_and_keeps_the_order() {
        let list = entries(&full());
        let shown = filter(&list, "FALSE posit");
        assert_eq!(shown.len(), 1);
        assert!(shown[0].label.contains("false positive"));
        // Words of the keywords match too, in any order.
        let by_keyword = filter(&list, "fp");
        assert_eq!(by_keyword.len(), 1);
        // Order is the listing order, not a score.
        let order = filter(&list, "order");
        assert!(order
            .iter()
            .all(|e| matches!(e.action, PaletteAction::SetOrder(_))));
        assert_eq!(order.len(), 3);
        // A query nothing matches shows nothing.
        assert!(filter(&list, "zzzz").is_empty());
        assert!(filter(&list, "confirm zzzz").is_empty());
    }

    #[test]
    fn the_hint_is_matched_so_the_key_finds_its_entry() {
        let list = entries(&full());
        let shown = filter(&list, "c");
        assert!(shown.iter().any(|e| e.hint == "C"));
    }

    #[test]
    fn typing_resets_the_highlight_and_the_arrows_stop_at_the_ends() {
        let list = entries(&full());
        let mut state = PaletteState::new();
        let shown = filter(&list, "");
        assert_eq!(state.cursor(shown.len()), 0);
        state.move_cursor(FocusMove::Up, shown.len());
        assert_eq!(state.cursor(shown.len()), 0, "no wrap above");
        for _ in 0..100 {
            state.move_cursor(FocusMove::Down, shown.len());
        }
        assert_eq!(state.cursor(shown.len()), shown.len() - 1, "no wrap below");
        state.set_query("order".to_string());
        assert_eq!(state.cursor(3), 0);
        assert_eq!(state.query(), "order");
    }

    #[test]
    fn the_highlight_survives_a_list_that_shrank_under_it() {
        let list = entries(&full());
        let mut state = PaletteState::new();
        let all = filter(&list, "");
        for _ in 0..5 {
            state.move_cursor(FocusMove::Down, all.len());
        }
        let few = filter(&list, "order");
        assert!(state.cursor(few.len()) < few.len());
        assert!(state.selected(&few).is_some());
        assert_eq!(state.selected(&filter(&list, "zzzz")), None);
    }

    #[test]
    fn selected_is_the_entry_at_the_cursor() {
        let list = entries(&full());
        let shown = filter(&list, "");
        let mut state = PaletteState::new();
        assert_eq!(state.selected(&shown), Some(shown[0]));
        state.move_cursor(FocusMove::Down, shown.len());
        assert_eq!(state.selected(&shown), Some(shown[1]));
    }

    // ── Staleness ──

    #[test]
    fn a_line_that_still_means_what_it_said_runs() {
        let list = entries(&full());
        for e in &list {
            assert_eq!(stale_note(e, &list), None);
        }
    }

    #[test]
    fn a_line_whose_target_is_gone_says_so_instead_of_running() {
        let opened = entries(&full());
        let gone = PaletteContext {
            has_focus: false,
            ..full()
        };
        let fresh = entries(&gone);
        let confirm = opened
            .iter()
            .find(|e| e.label == "Confirm this finding")
            .unwrap();
        let note = stale_note(confirm, &fresh).unwrap();
        assert!(note.contains("no longer available"), "{note}");
        assert!(note.contains("Confirm this finding"));
    }

    #[test]
    fn a_flipped_timer_line_is_not_run_as_the_opposite_action() {
        let opened = entries(&full());
        let flipped = PaletteContext {
            timer_button: Some("Resume".to_string()),
            ..full()
        };
        let fresh = entries(&flipped);
        let pause = opened
            .iter()
            .find(|e| e.action == PaletteAction::ToggleTimer)
            .unwrap();
        let note = stale_note(pause, &fresh).unwrap();
        assert!(note.contains("Pause the review timer"), "{note}");
        assert!(note.contains("Resume the review timer"), "{note}");
    }

    #[test]
    fn staleness_notes_have_no_dash_of_any_width() {
        let opened = entries(&full());
        let fresh = entries(&PaletteContext {
            has_focus: false,
            timer_button: Some("Resume".to_string()),
            ..full()
        });
        for e in &opened {
            if let Some(note) = stale_note(e, &fresh) {
                assert!(
                    !note.contains('\u{2014}') && !note.contains('\u{2013}'),
                    "{note}"
                );
            }
        }
    }
}
