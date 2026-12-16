//! Render tests: the group header's whole-rule decisions wait for the release gate (#1210).
//!
//! A group decision reads the release gate first and decides nothing without it (#615). Before
//! #1210 the header's buttons were live all the same: a press that came before the gate's read
//! landed only raised a refusal toast, and the page stayed as it was. The buttons are now off
//! until the read has landed, and say why.

use super::*;
use crate::cockpit::export_gate::HeldRows;

/// The opening tag of the button marked `control`, or the whole page when there is none.
fn button_tag(html: &str, control: &str) -> String {
    let mark = format!("data-control=\"{control}\"");
    let at = html.find(&mark).unwrap_or_else(|| {
        panic!("no button marked {control}; html=\n{html}");
    });
    let start = html[..at].rfind("<button").expect("a button tag");
    let end = at + html[at..].find('>').expect("the tag closes");
    html[start..end].to_string()
}

/// Render one deviation header. `gate` is `None` for a screen with no provider, else whether the
/// gate's last read succeeded.
fn header_html(gate: Option<bool>) -> String {
    #[component]
    fn Harness(gate: Option<bool>) -> Element {
        if let Some(read) = gate {
            let held = use_context_provider(HeldRows::new);
            let mut loaded = held.loaded;
            loaded.set(read);
        }
        rsx! {
            QueueRuleHeader {
                group_slug: "g".to_string(),
                info: RuleHeaderInfo {
                    rule_id: "API-1".into(),
                    sentence: "3 of 40 sites deviate from \"URI versioning\"".into(),
                    bulk: Some((0, 3)),
                },
                row_count: 3usize,
                on_open_hub: Callback::new(move |()| {}),
            }
        }
    }
    let mut vdom = VirtualDom::new_with_props(Harness, HarnessProps { gate });
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

#[test]
fn confirm_all_and_false_positive_all_are_off_until_the_gate_is_read() {
    for gate in [None, Some(false)] {
        let html = header_html(gate);
        for control in ["queue-hdr-confirm-all", "queue-hdr-false-positive-all"] {
            let tag = button_tag(&html, control);
            assert!(
                tag.contains("disabled"),
                "{control} is off while the gate is unread ({gate:?}): {tag}"
            );
            assert!(
                tag.contains("release gate"),
                "{control} says why it is off ({gate:?}): {tag}"
            );
        }
    }
}

#[test]
fn confirm_all_and_false_positive_all_are_live_once_the_gate_is_read() {
    let html = header_html(Some(true));
    for control in ["queue-hdr-confirm-all", "queue-hdr-false-positive-all"] {
        let tag = button_tag(&html, control);
        assert!(
            !tag.contains("disabled"),
            "{control} is live once the gate is read: {tag}"
        );
    }
}

#[test]
fn review_stacked_stays_live_whatever_the_gate_says() {
    // Opening the stacked view decides nothing; its own confirm goes through the same gate check.
    let html = header_html(Some(false));
    let tag = button_tag(&html, "queue-hdr-stack");
    assert!(!tag.contains("disabled"), "{tag}");
}
