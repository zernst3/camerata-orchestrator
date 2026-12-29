//! The one row of buttons over the one table of the Inspection page (#1624).

use super::*;
use camerata_ui_core::inspection_views::{view_buttons, view_for_key, InspectionView, ViewCounts};

/// One button for each list the inspection has, with the number of rows it shows. `shown` is the
/// one that is on; `1` to `6` press them while the row has the keyboard, as they do from the table.
#[component]
pub(in crate::cockpit) fn ViewButtons(
    /// The button that is on; `None` while the old screens' Review is.
    shown: Option<InspectionView>,
    counts: ViewCounts,
    /// The findings that came with no kind: a gap to fix upstream, said on the Queue button.
    n_unspecified: usize,
    /// The DOM id and test mark of the button that shows the one table.
    #[props(default)]
    table_id: Option<String>,
    on_pick: Callback<InspectionView>,
) -> Element {
    let table = try_use_context::<crate::cockpit::one_table::KeptTable>();
    rsx! {
        div {
            class: "kind-switch",
            role: "group",
            "aria-label": "What the table shows",
            onkeydown: move |e: KeyboardEvent| {
                let m = e.modifiers();
                let claimed = m.contains(Modifiers::CONTROL)
                    || m.contains(Modifiers::ALT)
                    || m.contains(Modifiers::META);
                if let Some(next) = view_for_key(&e.key().to_string(), claimed, false, &counts) {
                    on_pick.call(next);
                    // A press on `1` is a wish to work in the table: the arrows are its own now.
                    if let (InspectionView::Queue, Some(mut table)) = (next, table) {
                        table.wants_keyboard.set(true);
                    }
                }
            },
            for (view , count) in view_buttons(&counts) {
                button {
                    key: "{view.slug()}",
                    id: if view == InspectionView::Queue { table_id.clone() } else { Some(crate::cockpit::one_table::view_button_id(view)) },
                    class: if shown == Some(view) { "kind-tab active" } else { "kind-tab" },
                    "data-control": "kind-tab-{view.label()}",
                    "data-kind": "{view.label()}",
                    "aria-pressed": "{shown == Some(view)}",
                    title: "{view.tip()} (press {view.digit()})",
                    onclick: move |_| on_pick.call(view),
                    "{view.label()} "
                    span { class: "triage-tab-count", "{count}" }
                    if view == InspectionView::Queue && n_unspecified > 0 {
                        span {
                            class: "kind-unspecified-chip",
                            title: "These rows came with no kind. That is a gap in the engine and no kind of finding. The table's Kind filter shows them.",
                            "{n_unspecified} unspecified"
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[component]
    fn Page(counts: ViewCounts) -> Element {
        rsx! {
            ViewButtons {
                shown: Some(InspectionView::Queue),
                counts,
                n_unspecified: 17,
                table_id: Some("review-open".to_string()),
                on_pick: Callback::new(|_| {}),
            }
        }
    }

    fn html(counts: ViewCounts) -> String {
        let mut dom = VirtualDom::new_with_props(Page, PageProps { counts });
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    }

    #[test]
    fn one_button_is_on_and_patterns_shows_only_for_several_repositories() {
        let counts = ViewCounts {
            queue: 460,
            conventions: 39,
            no_convention: 1,
            not_assessed: 1,
            rule_options: 65,
            patterns: None,
        };
        let one = html(counts);
        assert_eq!(one.matches("kind-tab active").count(), 1, "{one}");
        assert_eq!(one.matches("aria-pressed").count(), 5, "{one}");
        assert!(one.contains("17 unspecified") && one.contains(">460<") && one.contains(">65<"));
        assert!(!one.contains("Patterns across services"), "{one}");
        let several = html(ViewCounts {
            patterns: Some(4),
            ..counts
        });
        assert!(several.contains("Patterns across services"), "{several}");
        assert_eq!(several.matches("id=\"review-open\"").count(), 1);
    }

    thread_local! {
        static PICKED: std::cell::RefCell<Vec<InspectionView>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    fn picked() -> Vec<InspectionView> {
        PICKED.with(|p| std::mem::take(&mut *p.borrow_mut()))
    }

    fn row() -> Element {
        rsx! {
            ViewButtons {
                shown: None,
                counts: ViewCounts { queue: 4, ..ViewCounts::default() },
                n_unspecified: 0,
                on_pick: Callback::new(|view| PICKED.with(|p| p.borrow_mut().push(view))),
            }
        }
    }

    /// A digit on the row picks the view whose button names it; one without a button does nothing.
    #[test]
    fn a_digit_on_the_row_picks_the_view_with_that_digit() {
        let page = crate::click_harness::Mounted::mount_app(row);
        for n in 0..page.listening("click") {
            page.send_nth("click", n, "");
        }
        let by_click = picked();
        assert_eq!(by_click.len(), 5, "no patterns with one repository");
        for key in ["1", "2", "3", "4", "5"] {
            page.send_nth("keydown", 0, key);
        }
        assert_eq!(picked(), by_click);
        for key in ["6", "7", "a", "Enter"] {
            page.send_nth("keydown", 0, key);
        }
        assert_eq!(picked(), Vec::new());
    }
}
