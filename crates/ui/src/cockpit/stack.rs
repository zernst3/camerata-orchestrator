//! The stacked group view, "same fix, many places" (`WORK_ORDER_REVIEW_SPEED.md` B.2).
//!
//! A full-window overlay listing every row of one rule in the current Queue table as a
//! card: `path:line`, a severity dot, the stored line with three lines of code either side, the
//! row's status and a checkbox. The curator reads the pattern once and decides the checked cards
//! together.
//!
//! Split the way the viewer and the pane are:
//!
//! * [`StackView`] is props-only. It chooses words and pixels, so SSR tests render every state
//!   (loading, with code, snippet only, a prompt open, a paged group).
//! * [`StackHost`] owns the signals and the I/O: the one batch request, the prompt, the keys.
//!   Every judgment (which key means what, which cards are checked, which page) is a pure
//!   function in `camerata_ui_core::stack`.
//!
//! ## No new write path, no new endpoint
//!
//! A decision calls the link's `on_dispose`, which is the Queue's `apply_rows`: the one function
//! behind the pane's keys, the viewer's keys and this view. It owns the required-reason refusal,
//! the five-second undo (which names the count) and the removal of the rows from the table. The
//! reason prompt is the Queue's own [`QueueReasonPrompt`]. The code comes from
//! `POST /api/onboard/finding-context/batch`, once per page, through the pane's own gate
//! (`accept`) and cache lane, so a card shows code only when the pane would and otherwise shows
//! its stored snippet.
//!
//! ## Hosted at the results root
//!
//! Like the viewer, the overlay is mounted by [`StackRoot`] at the results root and not inside
//! the table's subtree (an overlay that is a sibling of a chorale table has left a ghost node
//! swallowing the next click in the desktop webview). The table registers a [`StackLink`] in the
//! [`StackSlot`] and opens the stack by writing `link.open`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use camerata_ui_core::decision_memory::shared_prefill;
use camerata_ui_core::kept_text::{HalfTyped, TextOf};
use camerata_ui_core::pane_context::{ContextTarget, PaneContext};
use camerata_ui_core::stack::{
    stack_command, stack_focus, stack_keys_armed, StackFocus, StackOrigin, StackState,
    NONE_CHECKED_NOTE, STACK_KEY_ROWS,
};
use camerata_ui_core::triage::{
    finding_key, finding_state, Disposition, FindingView, FocusMove, KeyMods, TriageState,
    UndoEntry,
};
use camerata_ui_core::viewer::{severity_class, ViewerCache};
use dioxus::prelude::*;

use super::decide_guard::is_held_to_decide;
use super::kept_texts::Closed;
use super::scan::{context_rows, QueueReasonPrompt, ToolbarReasonPrompt};
use super::viewer::{dom_key, focus_element, follow_selected, ViewerUndoBar};

mod cards;
mod host;
mod view;

pub(super) use cards::{
    bar_door_id, card_views, context_note, key_strip, origin_focus_id, CodeLoad, StackCardView,
    StackLink, StackOpen, StackSlot, STACK_CONFIRM_ID, STACK_DEBT_ID, STACK_FP_ID, STACK_ID,
    STACK_IGNORE_ID, STACK_NEXT_ID, STACK_PREV_ID, STACK_UNDO_ID,
};
use cards::{SELECTED_CARD, STACK_REASON_ID};
pub(super) use host::StackRoot;
pub(super) use view::StackView;

#[cfg(test)]
mod tests_a;
#[cfg(test)]
mod tests_b;
#[cfg(test)]
mod tests_c;
#[cfg(test)]
mod tests_header;
#[cfg(test)]
mod tests_texts;
