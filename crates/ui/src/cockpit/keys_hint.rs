//! The key hint under a review lane (the Review tree, Escalations and Engine Check): which keys act
//! now, or that they are off.
//!
//! It keeps one height whatever it says (#1550). A press on the pane beside the list takes the focus
//! off the list, the hint then changes to a shorter text and, when it gave up a line for it, all
//! that is drawn below moved up while the button was still down, so the release landed on another
//! button. Every text the hint can show is therefore laid out in the same place, unseen, and the
//! line is as tall as the tallest of them at the width it has.

use dioxus::prelude::*;

/// The hint line. `texts` is every text the lane's hint can show, each with whether it is drawn
/// armed (the armed text is bold, so it is wider).
#[component]
pub(crate) fn KeysHint(
    armed: bool,
    text: &'static str,
    texts: Vec<(bool, &'static str)>,
) -> Element {
    rsx! {
        div { class: "pane-actions tree-keys",
            div { class: "keys-hint",
                span {
                    class: if armed { "pane-keys armed" } else { "pane-keys off" },
                    "{text}"
                }
                // Drawn by the stylesheet from `data-text`, so no reader, search or copy of the
                // page's text ever meets a text the hint does not say now.
                for (n , (is_armed , room)) in texts.into_iter().enumerate() {
                    span {
                        key: "{n}",
                        class: if is_armed { "keys-hint-room armed" } else { "keys-hint-room" },
                        aria_hidden: "true",
                        "data-text": room,
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree_hint_off() -> Element {
        use camerata_ui_core::tree::keys::{keys_hint, keys_hint_texts};
        rsx! {
            KeysHint { armed: false, text: keys_hint(false, false), texts: keys_hint_texts() }
        }
    }

    #[test]
    fn the_line_says_one_text_and_keeps_room_for_all_of_them() {
        let mut vdom = VirtualDom::new(tree_hint_off);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("pane-keys off"), "{html}");
        assert_eq!(html.matches("class=\"pane-keys").count(), 1, "{html}");
        assert_eq!(html.matches("keys-hint-room").count(), 3, "{html}");
        assert_eq!(html.matches("aria-hidden").count(), 3, "{html}");
        // The room is an attribute, never text: only the text it says now is between tags.
        assert_eq!(html.matches(">Keys").count(), 1, "{html}");
    }
}
