use super::*;

/// WHERE KEYBOARD FOCUS IS, as far as the detail pane is concerned. The whole of the owner's
/// Q5 scoping clause is carried by this enum.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PaneFocus {
    /// The pane's row cursor holds focus. Keys are COMMANDS.
    Cursor,
    /// A text input inside the pane — the on-demand reason prompt — holds focus. Keys are
    /// TEXT. This is the case the scoping clause was written for: the prompt sits inches from
    /// the row it describes, `I` and `F` are what OPEN it, and the very next thing the
    /// curator does is type a sentence into it.
    ReasonPrompt,
    /// Focus is outside the pane: the table, a column filter, the toolbar, the rescan bar,
    /// nothing at all. Keys are not ours.
    Elsewhere,
}

/// Modifier keys held with a press.
///
/// `shift` is tracked but is NOT a blocker — it is how a capital `C` gets typed. `ctrl`,
/// `alt` and `meta` are, because Cmd-C is copy and Ctrl-C is interrupt, and copying a snippet
/// out of the pane is a thing a curator does constantly.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct KeyMods {
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
    pub shift: bool,
}

impl KeyMods {
    /// No modifiers held.
    pub fn none() -> Self {
        Self::default()
    }

    /// Whether a modifier that changes what the press MEANS is held.
    fn claims_the_press(self) -> bool {
        self.ctrl || self.alt || self.meta
    }
}

/// What a press in the detail pane asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PaneCommand {
    /// Apply this disposition to the focused row NOW. Only ever a state that needs no reason.
    Dispose(TriageState),
    /// Open the on-demand reason prompt for this disposition. NOTHING is written yet — see
    /// the module note on why the reason-carrying keys prompt rather than apply.
    PromptFor(TriageState),
    /// Move the row cursor.
    MoveFocus(FocusMove),
    /// Open the in-app code viewer on the focused finding. Moves no row and writes nothing,
    /// so it needs no undo and no reason.
    OpenCode,
    /// Open the stacked group view (`B`, "bulk") on the focused finding's rule: every row
    /// of the group as a card with its surrounding code, so one fix can be confirmed in many
    /// places from one screen. Moves no row and writes nothing, so it needs no undo and no
    /// reason; the decisions made inside it go through the same paths as every other.
    OpenStack,
}

impl PaneCommand {
    /// The command that decides the focused row as `state`: apply it now, or ask for the reason
    /// first when the state requires one. THE one place that split is made: the hotkeys, the
    /// pane's buttons and the command palette all build their command here, so a state that
    /// starts requiring a reason cannot be applied reasonless by one door and prompted by another.
    pub fn decide(state: TriageState) -> Self {
        if state.requires_reason() {
            Self::PromptFor(state)
        } else {
            Self::Dispose(state)
        }
    }
}

/// The single-key hotkey for a disposition, or `None` for a state that has none.
///
/// `C` / `I` / `T` / `F`, exactly the owner's four. `Unresolved` has none deliberately: it is
/// the state rows START in rather than a decision, and a key that silently un-decides a row is
/// not something to hand someone reviewing 400 findings at 1am.
pub fn state_hotkey(state: TriageState) -> Option<&'static str> {
    match state {
        TriageState::Unresolved => None,
        TriageState::Confirmed => Some("c"),
        TriageState::Ignored => Some("i"),
        TriageState::TechDebt => Some("t"),
        TriageState::FalsePositive => Some("f"),
        // A merge needs a second site, picked on the merge screen: no key reaches it.
        TriageState::MergedInto => None,
    }
}

/// THE SCOPED KEY HANDLER, as a pure function (owner's Q5 ruling, design §13).
///
/// > `C` / `I` / `T` / `F` on the focused row, **scoped so the keys only fire while the detail
/// > pane holds focus**, plus a **five-second undo toast**.
///
/// The scoping is the first thing this does and it is unconditional: anything but
/// [`PaneFocus::Cursor`] returns `None` for every key there is. It is a whitelist rather than
/// a blacklist of known-bad inputs, because the failure mode being prevented is a keystroke
/// reaching a row from somewhere nobody thought of.
///
/// ## Why `I` and `F` prompt instead of applying
///
/// Those two dispositions require a reason, and the report export reads it. There were three
/// honest options: prompt, apply-then-collect the reason, or give keys only to the two
/// reasonless states. This is the prompt, which is also what design §3 already specified for
/// the buttons ("an on-demand inline prompt that appears when the action is invoked
/// (keystroke or button), pre-focused, Enter to commit, Esc to cancel. Same require-reason
/// invariant, enforced at the same point").
///
/// Apply-then-collect was rejected on a concrete failure rather than on taste: it puts the row
/// into `Ignored` with an empty reason for as long as it takes the curator to type one, and
/// the curator's next gesture in this UI is cursor-down. A reasonless `Ignored` row is a
/// baseline waiver with no audit trail — the exact hole the require-reason invariant and
/// [`TriageModel::dispose_with_undo`]'s refusal both exist to close. Keys-only-for-the-
/// reasonless was rejected because it drops two of the four keys the ruling names.
///
/// The prompt also composes with the scoping instead of fighting it: opening it moves focus to
/// [`PaneFocus::ReasonPrompt`], so the keys disarm for exactly as long as the curator is
/// typing, and re-arm when the prompt closes.
pub fn pane_command(focus: PaneFocus, key: &str, mods: KeyMods) -> Option<PaneCommand> {
    // THE SCOPE GATE. Everything below is unreachable from anywhere but the pane's cursor.
    if focus != PaneFocus::Cursor {
        return None;
    }
    if mods.claims_the_press() {
        return None;
    }
    match key {
        "ArrowDown" => return Some(PaneCommand::MoveFocus(FocusMove::Down)),
        "ArrowUp" => return Some(PaneCommand::MoveFocus(FocusMove::Up)),
        _ => {}
    }
    // One character only, matched case-insensitively against the disposition hotkeys. Looping
    // `TriageState::all()` rather than spelling out four arms keeps the key set and the
    // prompt/apply split derived from the enum: a sixth disposition with a hotkey gets both
    // for free, and one without a hotkey stays keyless.
    if key.chars().count() != 1 {
        return None;
    }
    let pressed = key.to_ascii_lowercase();
    // `O` opens the code viewer. It is not a disposition, so it is matched before the
    // hotkey loop and can never collide with one (`state_hotkey` has no `o`).
    if pressed == "o" {
        return Some(PaneCommand::OpenCode);
    }
    // `B` ("bulk") opens the stacked group view. Not a disposition either (`state_hotkey` has
    // no `b`), and a modifier chord was rejected for it: this map refuses modifier presses.
    if pressed == "b" {
        return Some(PaneCommand::OpenStack);
    }
    let state = TriageState::all()
        .into_iter()
        .find(|s| state_hotkey(*s) == Some(pressed.as_str()))?;
    Some(PaneCommand::decide(state))
}

/// What the pane's focus state becomes when the DOM reports `incoming`, given whether the pane's
/// own reason prompt is open. `None` means leave it as it is.
///
/// While the prompt is open the state is `ReasonPrompt` and nothing else: a blur out of the pane
/// must not disarm the prompt's own state, and a focus back INTO the pane (what closing the code
/// viewer does, by calling `focus_detail_pane`) must not re-arm the disposition keys over a
/// half-written reason. Disarming early is the safe direction.
pub fn next_pane_focus(incoming: PaneFocus, prompt_open: bool) -> Option<PaneFocus> {
    if prompt_open {
        return match incoming {
            PaneFocus::Elsewhere => None,
            PaneFocus::Cursor | PaneFocus::ReasonPrompt => Some(PaneFocus::ReasonPrompt),
        };
    }
    Some(incoming)
}

/// Whether the disposition keys will fire under this focus — what the pane's armed/off
/// indicator renders.
///
/// Defined as "would `C` produce a command" rather than as a second match on [`PaneFocus`],
/// so what the curator is TOLD about the keys and what the handler actually does cannot drift
/// apart. A pane claiming "keys armed" while [`pane_command`] silently refuses would be the
/// ships-inert shape in miniature.
pub fn pane_keys_armed(focus: PaneFocus) -> bool {
    pane_command(focus, "c", KeyMods::none()).is_some()
}

/// How long a keyboard disposition stays undoable — **five seconds**, per the owner's Q5
/// ruling ("plus a five-second undo toast … the toast removes the 1am risk").
///
/// The window is what makes a one-keystroke disposition safe to offer at all: the cost of a
/// mis-press is bounded by five seconds of attention rather than by noticing it later in an
/// exported report.
pub const UNDO_WINDOW_MS: u64 = 5_000;

/// An applied disposition that can still be taken back, and everything needed to take it
/// back exactly.
///
/// Holds the PRIOR [`Disposition`] of every row it touched — `None` for a row that had no
/// entry at all, so undo restores ABSENCE rather than writing an explicit `Unresolved`
/// record. That distinction is not pedantry: the map is persisted in the auto-saved draft and
/// read by the report export, so an undone action that leaves a row behind has not fully
/// undone itself.
///
/// Timestamps are plain `u64` milliseconds supplied by the caller rather than read from a
/// clock here, which is what keeps the window testable without sleeping and keeps this module
/// free of a time dependency.
#[derive(Clone, PartialEq, Debug)]
pub struct UndoEntry {
    /// What the toast says it will reverse.
    pub(super) message: String,
    /// The decision the action made, and how many rows it left out, for the message.
    state: TriageState,
    left_out: usize,
    /// `(finding_key, prior disposition)` for every touched row. `None` = absent from the map.
    prior: Vec<(String, Option<Disposition>)>,
    /// When the action was applied, in the caller's millisecond clock.
    armed_at_ms: u64,
    /// Whether this entry has already been used. An undo is single use.
    spent: bool,
}

/// What the findings table says when every row of a group action needs a decision of its own,
/// so nothing was decided.
pub const GROUP_ALL_NEED_OWN_DECISION: &str = "Each of these findings needs a decision of its own \
     (it is a major problem, rated critical or high, or it is marked unsure). Open one and decide \
     it, or decide its Fix. Nothing was decided.";

/// Whether a group action leaves `f` alone: the gate lists it as needing a decision of its own
/// (`needs_decision`, the server's set), or `f` itself shows it is a major problem (critical or
/// high) or unsure.
pub fn group_keeps_out(f: &FindingView, needs_decision: &HashSet<String>) -> bool {
    needs_decision_of_its_own(f) || needs_decision.contains(&finding_key(f))
}

/// Whether the release gate needs a decision on `f` made on the row itself or with its Fix: it
/// is a major problem (critical or high, #1133), or the finder or the group review marked it
/// unsure. A bulk action never decides
/// one (#615), because the gate reads a bare site record as decided in person and the reviewer
/// has not opened the row.
pub fn needs_decision_of_its_own(f: &FindingView) -> bool {
    f.severity.eq_ignore_ascii_case("critical")
        || f.severity.eq_ignore_ascii_case("high")
        || f.needs_review
        || f.confidence.as_deref() == Some("needs-review")
}

impl UndoEntry {
    /// The keys of the rows the action wrote, so a screen drops and logs exactly those.
    pub fn decided_keys(&self) -> impl Iterator<Item = &str> {
        self.prior.iter().map(|(k, _)| k.as_str())
    }

    /// What the toast says it will reverse — the disposition and the count, never an unnamed
    /// "Undo".
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Whether the undo still works at `now_ms`. The window closes at exactly
    /// `armed_at + `[`UNDO_WINDOW_MS`], and a spent entry is never live.
    pub fn is_live(&self, now_ms: u64) -> bool {
        !self.spent && now_ms.saturating_sub(self.armed_at_ms) < UNDO_WINDOW_MS
    }

    /// Milliseconds left in the window, for the toast's countdown. `0` once it has closed, so
    /// the toast can dismiss itself the moment the button stops working rather than a frame
    /// later — a visible "Undo" that silently refuses is the thing the window is for.
    pub fn remaining_ms(&self, now_ms: u64) -> u64 {
        if self.spent {
            return 0;
        }
        UNDO_WINDOW_MS.saturating_sub(now_ms.saturating_sub(self.armed_at_ms))
    }

    /// Take `keys` out of the undo: each kept a decision made elsewhere over this action
    /// (#1713), so putting the row back would take that decision away. The message counts what is
    /// left. `false` when no row is left to undo.
    #[must_use]
    pub fn forget(&mut self, keys: &HashSet<&str>) -> bool {
        self.prior.retain(|(k, _)| !keys.contains(k.as_str()));
        self.message = action_message(self.state, self.prior.len(), self.left_out);
        !self.prior.is_empty()
    }

    /// Whether `other` is the undo of the same action, whatever rows either has left.
    pub fn same_action(&self, other: &Self) -> bool {
        self.armed_at_ms == other.armed_at_ms && self.state == other.state
    }

    /// How many rows this entry would put back.
    pub fn row_count(&self) -> usize {
        self.prior.len()
    }

    /// The [`finding_key`] of every row this entry touched. The review timer reads it to forget
    /// the "reviewed" record of a row an undo has just put back to Unresolved.
    pub fn row_keys(&self) -> impl Iterator<Item = &str> {
        self.prior.iter().map(|(key, _)| key.as_str())
    }
}

/// What [`TriageModel::undo`] did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UndoOutcome {
    /// Reverted this many rows.
    Reverted(usize),
    /// The five seconds are up; nothing was written.
    WindowClosed,
    /// This entry was already used; nothing was written. Reverting twice could reach back
    /// over a newer decision.
    AlreadyUndone,
}

/// The toast sentence for an applied disposition.
///
/// Reads [`TriageState::label`] for the three it cannot phrase as a verb, so a renamed
/// disposition renames itself here too.
fn undo_message(state: TriageState, n: usize) -> String {
    let noun = if n == 1 { "finding" } else { "findings" };
    match state {
        TriageState::Confirmed => format!("Confirmed {n} {noun}."),
        TriageState::Unresolved => format!("Moved {n} {noun} back to Unresolved."),
        other => format!("Marked {n} {noun} as {}.", other.label()),
    }
}

/// [`undo_message`], and how many rows the action left for a decision of their own.
fn action_message(state: TriageState, n: usize, left_out: usize) -> String {
    let mut message = undo_message(state, n);
    if left_out > 0 {
        message.push_str(&format!(
            " {left_out} major or unsure {} left for a decision of their own.",
            if left_out == 1 {
                "finding was"
            } else {
                "findings were"
            }
        ));
    }
    message
}

impl TriageModel {
    /// Apply `state` to `rows`, capturing what it overwrote so the next five seconds can take
    /// it back (owner's Q5 ruling).
    ///
    /// Returns `None` — having written NOTHING — for the two refusals:
    ///
    /// * a reason-carrying state ([`TriageState::requires_reason`]) with a blank reason. The
    ///   same invariant the buttons enforce, at the same point. The keyboard is where dropping it would be cheapest and least visible,
    ///   which is exactly why it is checked here rather than at the call site.
    /// * an empty row set. Nothing moved, so no undo may be offered for it.
    ///
    /// Routes every write through the EXISTING per-row paths (`confirm` / `ignore` /
    /// `mark_false_positive` / `move_to`) rather than touching the map itself, so the
    /// keyboard provably leaves the state the buttons leave instead of becoming a second,
    /// divergent write path. It is also THE entry point of every bulk door (the rule-level bar's
    /// buttons, the toolbar's reason prompt and the stacked view), so one refusal and one undo
    /// serve them all.
    pub fn dispose_with_undo(
        &mut self,
        rows: &[FindingView],
        state: TriageState,
        reason: &str,
        now_ms: u64,
    ) -> Option<UndoEntry> {
        // Several rows at once is a group action, whatever door it came through.
        self.dispose_with_undo_excluding(
            rows,
            state,
            reason,
            now_ms,
            &HashSet::new(),
            rows.len() > 1,
        )
    }

    /// [`Self::dispose_with_undo`] for a group action over any number of rows, one included: a
    /// toolbar button, "Confirm all N" on a group, the stacked view's checked cards. The reviewer
    /// has not opened each row, so it leaves the rows that need a decision of their own.
    pub fn dispose_group_with_undo(
        &mut self,
        rows: &[FindingView],
        state: TriageState,
        reason: &str,
        now_ms: u64,
        needs_decision: &HashSet<String>,
    ) -> Option<UndoEntry> {
        self.dispose_with_undo_excluding(rows, state, reason, now_ms, needs_decision, true)
    }

    /// The write behind [`Self::dispose_with_undo`] and [`Self::dispose_group_with_undo`]. A
    /// `group` action leaves every row the release gate holds for a decision of their own
    /// (#615): the keys in `needs_decision`, which the server lists with export-time severity
    /// bounds this crate cannot work out, and the rows this crate can see are major or unsure
    /// (see [`group_keeps_out`]). A single focused row (`group` false) is the reviewer looking at
    /// the row, and is decided as asked. Returns `None`, having written nothing, for a blank
    /// reason where one is needed, no rows, or a group of rows that all need their own decision.
    pub fn dispose_with_undo_excluding(
        &mut self,
        rows: &[FindingView],
        state: TriageState,
        reason: &str,
        now_ms: u64,
        needs_decision: &HashSet<String>,
        group: bool,
    ) -> Option<UndoEntry> {
        if rows.is_empty() {
            return None;
        }
        if state.requires_reason() && reason.trim().is_empty() {
            return None;
        }
        let left_out = if group {
            rows.iter()
                .filter(|f| group_keeps_out(f, needs_decision))
                .count()
        } else {
            0
        };
        let kept: Vec<FindingView>;
        let rows: &[FindingView] = if left_out > 0 {
            kept = rows
                .iter()
                .filter(|f| !group_keeps_out(f, needs_decision))
                .cloned()
                .collect();
            if kept.is_empty() {
                return None;
            }
            &kept
        } else {
            rows
        };
        // Snapshot BEFORE the write, deduplicated by key so the same row listed twice does
        // not record its own post-write value as its "prior".
        let mut prior: Vec<(String, Option<Disposition>)> = Vec::with_capacity(rows.len());
        for f in rows {
            let key = finding_key(f);
            if prior.iter().any(|(k, _)| *k == key) {
                continue;
            }
            let before = self.dispositions.get(&key).cloned();
            prior.push((key, before));
        }
        match state {
            TriageState::Confirmed => self.confirm(rows),
            TriageState::Ignored => self.ignore(rows, reason),
            TriageState::FalsePositive => self.mark_false_positive(rows, reason),
            TriageState::MergedInto => self.merge(rows, reason),
            other => self.move_to(rows, other),
        }
        Some(UndoEntry {
            message: action_message(state, prior.len(), left_out),
            state,
            left_out,
            prior,
            armed_at_ms: now_ms,
            spent: false,
        })
    }

    /// Put back everything `entry` overwrote, if it still may be.
    ///
    /// Writes nothing outside the window and nothing for an entry already used, and SAYS
    /// which it was ([`UndoOutcome`]) rather than returning a bare bool — a toast whose button
    /// quietly does nothing is the failure this whole mechanism exists to avoid, and a
    /// silently-refusing undo would be a second instance of it.
    ///
    /// Restores absence as absence: a row that had no disposition before the action has its
    /// entry REMOVED, not set to a default-constructed `Unresolved`.
    pub fn undo(&mut self, entry: &mut UndoEntry, now_ms: u64) -> UndoOutcome {
        if entry.spent {
            return UndoOutcome::AlreadyUndone;
        }
        if !entry.is_live(now_ms) {
            return UndoOutcome::WindowClosed;
        }
        for (key, before) in &entry.prior {
            match before {
                Some(d) => {
                    self.dispositions.insert(key.clone(), d.clone());
                }
                None => {
                    self.dispositions.remove(key);
                }
            }
        }
        entry.spent = true;
        UndoOutcome::Reverted(entry.prior.len())
    }
}
