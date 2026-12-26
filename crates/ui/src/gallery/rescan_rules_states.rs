//! The `rescan-rules/*` gallery states (#1635): what a repository's card shows under **Rescan
//! changes**, drawn from props through the real [`RescanControls`]. All names are made up.

use camerata_api_types::rescan::{ChangedRule, RescanRules, MOST_LISTED};
use dioxus::prelude::*;

use crate::source_ui::{ApiError, RescanControls};
use crate::test_harness;

#[derive(Clone, PartialEq, Props)]
struct CardProps {
    busy: bool,
    refused: Option<ApiError>,
    rules: Option<RescanRules>,
}

/// The card around the button, with the Repository Workspace's own classes.
#[component]
fn Card(props: CardProps) -> Element {
    rsx! {
        div { class: "ws-repo", style: "width: 100%",
            div { class: "ws-repo-head",
                span { class: "ws-repo-name", "acme/portal" }
                span { class: "ws-repo-state cloned", "main" }
            }
            p { class: "ws-repo-source", "Source at 3f2a9c1 (the inspected commit)" }
            div { class: "ws-repo-actions ws-source-actions",
                RescanControls {
                    busy: props.busy,
                    read_importers: false,
                    refused: props.refused,
                    rules: props.rules,
                    on_read_importers: |()| {},
                    on_rescan: |()| {},
                }
                crate::source_ui::FullReinspectionButton { primary: false }
            }
        }
    }
}

fn page(busy: bool, refused: Option<ApiError>, rules: Option<RescanRules>) -> String {
    test_harness::render_props(
        Card,
        CardProps {
            busy,
            refused,
            rules,
        },
    )
}

fn rule(id: &str, title: &str, findings: usize) -> ChangedRule {
    ChangedRule {
        rule_id: id.to_string(),
        title: title.to_string(),
        findings,
    }
}

fn differ(changed: usize, with_findings: Vec<ChangedRule>, more: usize) -> RescanRules {
    RescanRules {
        compared: true,
        changed,
        with_findings,
        more_with_findings: more,
        message: format!(
            "The code hasn't changed since the last inspection, but {changed} rules have. Run a \
             full inspection to use them."
        ),
    }
}

fn named() -> String {
    let rules = vec![
        rule("MADE-UP-ORDERS-1", "Orders are written in one place", 12),
        rule("MADE-UP-TOTALS-1", "Totals carry their currency", 1),
    ];
    page(false, None, Some(differ(3, rules, 0)))
}

/// A large correction of the library: the list stops at [`MOST_LISTED`] and says how many more.
fn many() -> String {
    let rules = (0..MOST_LISTED)
        .map(|i| {
            rule(
                &format!("MADE-UP-RULE-{}", i + 1),
                "A made up rule whose text was corrected",
                8_500 / (i + 1),
            )
        })
        .collect();
    page(false, None, Some(differ(312, rules, 190)))
}

/// A very long title, with and without places to break it.
fn long_title() -> String {
    let words = "A made up title that goes on about orders, totals and currencies ".repeat(6);
    let rules = vec![
        rule("MADE-UP-LONG-1", words.trim(), 4),
        rule("MADE-UP-LONG-2", &"unbroken".repeat(40), 2),
    ];
    page(false, None, Some(differ(2, rules, 0)))
}

fn not_compared() -> String {
    let rules = RescanRules {
        compared: false,
        changed: 0,
        with_findings: Vec::new(),
        more_with_findings: 0,
        message: "The code hasn't changed since the last inspection, but the rules it ran with \
                  can't be compared with today's: the saved copy can't be read. Run a full \
                  inspection to use today's rules."
            .to_string(),
    };
    page(false, None, Some(rules))
}

fn refused() -> String {
    let why = ApiError {
        code: crate::source_ui::RULE_LIBRARY_REFUSAL_CODE.to_string(),
        message: "The rule library did not load in full, so no inspection can start.".to_string(),
        rule_file: None,
        running_job: None,
    };
    page(false, Some(why), None)
}

fn busy() -> String {
    page(true, None, None)
}

fn no_answer() -> String {
    page(false, None, None)
}

/// Every state this file renders, with its renderer.
pub(super) fn states() -> Vec<super::BuiltRenderer> {
    vec![
        ("rescan-rules/no-answer", no_answer as fn() -> String),
        ("rescan-rules/named", named),
        ("rescan-rules/many", many),
        ("rescan-rules/long-title", long_title),
        ("rescan-rules/not-compared", not_compared),
        ("rescan-rules/refused", refused),
        ("rescan-rules/busy", busy),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_show_each_state_and_a_long_list_stops() {
        let quiet = no_answer();
        assert!(!quiet.contains("Run a full inspection</button>"), "{quiet}");
        let named = named();
        assert!(named.contains("MADE-UP-TOTALS-1: Totals carry their currency (1 finding)"));
        assert!(!named.contains(" more changed rule"));
        let many = many();
        assert_eq!(many.matches("<li>").count(), MOST_LISTED);
        assert!(many.contains("190 more changed rules have findings."));
        assert!(!not_compared().contains("Changed rules with findings"));
        assert!(refused().contains("did not load in full"));
        let busy = busy();
        assert!(busy.contains("Starting\u{2026}") && busy.contains("disabled"));
    }
}
