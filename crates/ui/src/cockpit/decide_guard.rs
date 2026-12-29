//! The signals around [`camerata_ui_core::decide_now`]: what came into hand by itself, the clock,
//! and the way every key and button of the review asks whether it may decide.

use camerata_ui_core::decide_now::{held_key_decides, HandedOver, MayDecide, NotNow};
use dioxus::prelude::*;

use super::undo_clock::now_ms;
use crate::toast::{push_toast, Toast, ToastKind};

/// One screen's answer to "may this be decided now". `T` names what is in hand there.
pub(in crate::cockpit) struct DecideGuard<T: 'static> {
    over: Signal<HandedOver<T>>,
    epoch: std::time::Instant,
    toasts: Option<Signal<Vec<Toast>>>,
    /// What a press says when the next one has only just come up.
    just_came: &'static str,
}

// Derived, they would ask `T: Copy`.
impl<T> Clone for DecideGuard<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for DecideGuard<T> {}

impl<T> PartialEq for DecideGuard<T> {
    fn eq(&self, other: &Self) -> bool {
        self.over == other.over
    }
}

pub(in crate::cockpit) fn use_decide_guard<T: PartialEq + 'static>(
    just_came: &'static str,
) -> DecideGuard<T> {
    let over = use_signal(HandedOver::default);
    let epoch = use_hook(std::time::Instant::now);
    let toasts = try_use_context::<Signal<Vec<Toast>>>();
    DecideGuard {
        over,
        epoch,
        toasts,
        just_came,
    }
}

impl<T: PartialEq + 'static> DecideGuard<T> {
    /// `next` came into hand by itself.
    pub fn came_up(self, next: Option<T>) {
        let mut over = self.over;
        over.set(HandedOver::to(next, now_ms(self.epoch)));
    }

    /// The reviewer pointed at something: the next press is for that.
    pub fn chosen(self) {
        let mut over = self.over;
        over.set(HandedOver::default());
    }

    /// The reviewer took a step. `true` when a Down asks for the one that was made already.
    pub fn stepped(self, in_hand: Option<&T>) -> bool {
        let mut over = self.over;
        let now = now_ms(self.epoch);
        let made = over.write().stepped(in_hand, now);
        made
    }

    /// May `in_hand` be decided by a press now? With the words to show when it may not and there
    /// is something to say.
    pub fn ask(self, in_hand: Option<&T>, saving: bool) -> Result<MayDecide, Option<&'static str>> {
        let mut over = self.over;
        let now = now_ms(self.epoch);
        let answer = over.write().may_decide(in_hand, saving, now);
        answer.map_err(|why| match why {
            NotNow::Saving => None,
            NotNow::JustCame => Some(self.just_came),
        })
    }

    /// [`Self::ask`], with the words in a toast.
    pub fn may_decide(self, in_hand: Option<&T>, saving: bool) -> Option<MayDecide> {
        match (self.ask(in_hand, saving), self.toasts) {
            (Ok(yes), _) => Some(yes),
            (Err(Some(why)), Some(toasts)) => {
                push_toast(toasts, ToastKind::Info, why);
                None
            }
            (Err(_), _) => None,
        }
    }
}

/// Whether `e` is a key held down that would decide again. The caller has nothing more to do then.
pub(in crate::cockpit) fn is_held_to_decide(e: &KeyboardEvent, decides: bool) -> bool {
    held_key_decides(e.is_auto_repeating(), decides)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What came up by itself is not decided by a press at once, with the words why. Once the
    /// reviewer has pointed at it, it is. Nothing is decided while an answer is being saved.
    #[test]
    fn what_the_reviewer_pointed_at_is_decided_at_once() {
        fn app() -> Element {
            let guard = use_decide_guard::<&'static str>("It only just came up.");
            let row = Some(&"row");
            use_hook(|| {
                assert!(guard.ask(row, false).is_ok(), "chosen by the reviewer");
                guard.came_up(Some("row"));
                assert_eq!(
                    guard.ask(row, false).err(),
                    Some(Some("It only just came up."))
                );
                assert!(guard.ask(Some(&"another"), false).is_ok());
                guard.came_up(Some("row"));
                guard.chosen();
                assert_eq!(guard.ask(row, true).err(), Some(None), "still saving");
                assert!(guard.ask(row, false).is_ok());
                // A Down right after is the step to it, made already; the next Down is another.
                guard.came_up(Some("row"));
                assert!(guard.stepped(row));
                assert!(!guard.stepped(row));
                assert!(guard.ask(row, false).is_ok());
            });
            rsx! { "asked" }
        }
        let mut vdom = VirtualDom::new(app);
        vdom.rebuild_in_place();
        assert_eq!(dioxus_ssr::render(&vdom), "asked");
    }
}
