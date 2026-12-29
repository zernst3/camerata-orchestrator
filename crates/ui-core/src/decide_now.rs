//! May what is in hand be decided now? A decision takes its row off the table and the next one
//! comes up by itself, a Yes goes on to the next Engine Check card, and the code viewer goes on to
//! the next finding of the file. So a press can land on something nobody has looked at. The answer
//! is given here and nowhere else, for every key and button of the table, its side pane, the cards
//! and the viewer:
//!
//! - a key held down decides nothing more ([`held_key_decides`]);
//! - nothing is decided while an answer is being saved, nor in the moment after the next one has
//!   come up by itself ([`HandedOver::may_decide`]);
//! - a plan commits nothing in the moment after it came up ([`only_just_came_up`]): the second of
//!   two quick presses of Enter was meant for what opened it.
//!
//! What writes a decision takes the [`MayDecide`] that this gives out, so a new button cannot
//! forget to ask.

/// How long after the next one came up by itself a press is still taken for one meant for the one
/// before: a second press, or the Down that used to be needed. Shorter than it takes to look.
pub const HANDED_OVER_MS: u64 = 350;

/// What a press that would decide says in that time, for a row of the table.
pub const NEXT_ROW_JUST_CAME: &str =
    "The next row has only just come up. Look at it, then press again.";

/// The same for a card of the Engine Check.
pub const NEXT_CARD_JUST_CAME: &str =
    "The next card has only just come up. Look at it, then press again.";

/// The same for a finding in the code viewer.
pub const NEXT_FINDING_JUST_CAME: &str =
    "The next finding has only just come up. Look at it, then press again.";

/// The same for the plan of a group, a Fix or a place.
pub const PLAN_JUST_CAME: &str =
    "The plan has only just come up. Read what it writes, then press again.";

/// Whether what came up at `at_ms` has been there for less than it takes to look at it.
pub fn only_just_came_up(at_ms: u64, now_ms: u64) -> bool {
    now_ms.saturating_sub(at_ms) < HANDED_OVER_MS
}

/// The yes to a press. Only [`HandedOver::may_decide`] and [`MayDecide::by_its_form`] give one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use = "it is the leave to write a decision"]
pub struct MayDecide(());

impl MayDecide {
    /// For the Enter or the button of a form, the code viewer and the stacked view: each asked
    /// before it opened or acts on what it names itself, so no row can come up under it.
    pub fn by_its_form() -> Self {
        Self(())
    }
}

/// Why a press decides nothing now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotNow {
    /// The last answer is still being saved. Nothing is said: its own words come with it.
    Saving,
    /// The next one has only just come up, and the reviewer is told so.
    JustCame,
}

/// What came into hand by itself after a decision, and when. `T` names it: a row of the table, a
/// card, a finding.
#[derive(Clone, Debug, PartialEq)]
pub struct HandedOver<T> {
    to: Option<T>,
    at_ms: u64,
}

impl<T> Default for HandedOver<T> {
    fn default() -> Self {
        Self { to: None, at_ms: 0 }
    }
}

impl<T: PartialEq> HandedOver<T> {
    pub fn to(next: Option<T>, now_ms: u64) -> Self {
        Self {
            to: next,
            at_ms: now_ms,
        }
    }

    fn just_came(&self, in_hand: Option<&T>, now_ms: u64) -> bool {
        self.to.is_some() && self.to.as_ref() == in_hand && only_just_came_up(self.at_ms, now_ms)
    }

    /// A press at `now_ms` that decides `in_hand`, opens the form for it or ticks it for a
    /// decision. `saving`: the last answer on it is still on its way.
    pub fn may_decide(
        &mut self,
        in_hand: Option<&T>,
        saving: bool,
        now_ms: u64,
    ) -> Result<MayDecide, NotNow> {
        if saving {
            return Err(NotNow::Saving);
        }
        if self.just_came(in_hand, now_ms) {
            return Err(NotNow::JustCame);
        }
        self.to = None;
        Ok(MayDecide(()))
    }

    /// A step of the reviewer's own: what is in hand after it was chosen. `true` when the next one
    /// had only just come up, so the step to it that a Down asks for is made already.
    pub fn stepped(&mut self, in_hand: Option<&T>, now_ms: u64) -> bool {
        let made = self.just_came(in_hand, now_ms);
        self.to = None;
        made
    }
}

/// Whether the keyboard sent this press by itself while the key is held down (`repeats`) and it
/// would decide: a key held down decides once, not everything that comes up.
pub fn held_key_decides(repeats: bool, decides: bool) -> bool {
    repeats && decides
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plan is there from the moment it was drawn: what is pressed in its first moment was meant
    /// for what opened it.
    #[test]
    fn a_plan_only_just_came_up_until_there_was_time_to_look() {
        assert!(only_just_came_up(1_000, 1_000));
        assert!(only_just_came_up(1_000, 1_349));
        assert!(!only_just_came_up(1_000, 1_350));
    }

    /// A second press, and the Down that used to be needed after a decision, belong to the row
    /// that just left. A press a moment later, or after a step of one's own, is for the one marked.
    #[test]
    fn a_press_right_after_the_mark_went_on_by_itself_is_not_for_the_next_one() {
        let over = HandedOver::to(Some("next"), 1_000);
        let next = Some(&"next");

        let mut o = over.clone();
        assert_eq!(o.may_decide(next, false, 1_010), Err(NotNow::JustCame));
        assert_eq!(
            o.may_decide(next, false, 1_349),
            Err(NotNow::JustCame),
            "and again"
        );
        assert!(o.may_decide(next, false, 1_350).is_ok(), "time to look");
        assert!(o.may_decide(next, false, 1_010).is_ok(), "once looked at");

        let mut o = over.clone();
        assert!(o.stepped(next, 1_010), "the step is made already");
        assert!(!o.stepped(next, 1_020), "one step only");

        let mut o = over.clone();
        let _ = o.stepped(next, 1_010);
        assert!(o.may_decide(next, false, 1_020).is_ok(), "chosen");

        let mut o = over;
        assert!(o.may_decide(Some(&"other"), false, 1_010).is_ok());
        let mut none = HandedOver::<&str>::to(None, 1_000);
        assert!(none.may_decide(None, false, 1_010).is_ok());
    }

    #[test]
    fn nothing_is_decided_while_an_answer_is_being_saved() {
        let mut o = HandedOver::default();
        assert_eq!(
            o.may_decide(Some(&"this"), true, 9_000),
            Err(NotNow::Saving)
        );
        assert!(o.may_decide(Some(&"this"), false, 9_000).is_ok());
        // The next one came up while something was saved: it still wants its look.
        let mut o = HandedOver::to(Some("next"), 1_000);
        let next = Some(&"next");
        assert_eq!(o.may_decide(next, true, 1_010), Err(NotNow::Saving));
        assert_eq!(o.may_decide(next, false, 1_020), Err(NotNow::JustCame));
    }

    #[test]
    fn a_key_held_down_moves_but_does_not_decide() {
        assert!(held_key_decides(true, true));
        assert!(!held_key_decides(true, false), "an arrow held down");
        assert!(!held_key_decides(false, true), "a press");
    }

    /// Every key that decides says so, in the key map of each screen, and an arrow does not.
    #[test]
    fn every_key_map_names_its_deciding_keys() {
        use crate::engine_check::{engine_command, KeyPhase};
        use crate::stack::{stack_command, StackFocus};
        use crate::tree::keys::{tree_command, CursorKind};
        use crate::triage::{KeyMods, PaneFocus};
        use crate::viewer::{viewer_command, ViewerFocus};
        let none = KeyMods::none();
        for (key, decides) in [
            ("c", true),
            ("t", true),
            ("i", true),
            ("f", true),
            ("ArrowDown", false),
        ] {
            let on_row = tree_command(PaneFocus::Cursor, key, none, CursorKind::Site);
            let on_group = tree_command(PaneFocus::Cursor, key, none, CursorKind::Node);
            assert_eq!(on_row.expect(key).decides(), decides, "a row, {key}");
            assert_eq!(on_group.expect(key).decides(), decides, "a group, {key}");
            let viewer = viewer_command(ViewerFocus::Code, key, none).expect(key);
            assert_eq!(viewer.decides(), decides, "the viewer, {key}");
            let stack = stack_command(StackFocus::Cards, key, none).expect(key);
            assert_eq!(stack.decides(), decides, "the stacked view, {key}");
        }
        for (phase, key, decides) in [
            (KeyPhase::Viewing, "y", true),
            (KeyPhase::Viewing, "n", true),
            (KeyPhase::Viewing, "m", true),
            (KeyPhase::Viewing, "ArrowDown", false),
            (KeyPhase::Picking, "2", true),
            (KeyPhase::Picking, "Enter", true),
            (KeyPhase::Picking, "ArrowDown", false),
            (KeyPhase::Correcting, "Enter", true),
            (KeyPhase::Correcting, "Escape", false),
        ] {
            let card = engine_command(PaneFocus::Cursor, key, none, phase).expect(key);
            assert_eq!(card.decides(), decides, "a card, {phase:?}, {key}");
        }
    }
}
