//! The `text/*` gallery states: a long text of a rule and the files that are not read, each closed and open, at the
//! width of a side pane or of the page.

use dioxus::prelude::*;

use crate::cockpit::long_text::LongText;
use crate::source_ui::NotReadGroups;
use crate::test_harness;
use camerata_ui_core::readiness::NotReadRow;

/// The text of a rule as the library had it when the pictures were taken: a later change of the
/// rule must not change them.
const RULE_TEXT: &str =
    "Card details go from the customer's browser or phone to the payment provider, and the \
    app's server gets only a token or a payment method id. The fault is a full card number, a \
    security code (CVV, CVC) or raw track data that the app's server stores, logs or receives, \
    in a request body, a database column, a log statement or a variable: whoever reads it can \
    use the card. Storing or logging it is critical. Only passing it on to the provider is \
    high. These are correct and not a fault: the provider's hosted fields (Stripe Elements, \
    Braintree Drop-in); a form in the browser or the mobile app that hands the card to the \
    provider's script or library and never sends it to the app's server, its logs or its \
    analytics; the last four digits, the brand, the expiry date and a masked number that shows \
    at most the BIN (the first six to eight digits) and the last four, or more on a screen, \
    never stored or logged, where the files show a documented business need; the provider's \
    published test numbers (`4242 4242 4242 4242`) in tests, seeds and documentation; a number \
    of another kind of card, such as a gift or loyalty card; in a system whose own files show \
    that it is run as a card data environment under PCI DSS, a card that the server receives \
    and passes on and an encrypted card number, but never a security code or track data kept \
    after the payment is authorized and never any of them in a log. A field name alone \
    (`card_number`) doesn't show which kind of card it is. When the code doesn't settle that, \
    or doesn't show where a form sends the card, the answer is \"not determined\" and no fault \
    is asserted.";

fn cited_standard(open: bool) -> String {
    fn pane(open: bool) -> Element {
        rsx! {
            div { class: "site-detail",
                p { class: "site-detail-line site-detail-standard",
                    span { class: "site-detail-label", "Cited standard" }
                    span { class: "site-detail-value",
                        LongText { text: RULE_TEXT.to_string(), starts_open: open }
                    }
                }
                p { class: "site-detail-line",
                    span { class: "site-detail-label", "Decision" }
                    span { class: "site-detail-value", "Unresolved" }
                }
            }
        }
    }
    test_harness::render_props(pane, open)
}

fn cited_standard_closed() -> String {
    cited_standard(false)
}

fn cited_standard_open() -> String {
    cited_standard(true)
}

fn files_not_read(open: bool) -> String {
    fn block(open: bool) -> Element {
        let row = |what: &str, ending: &str, files: usize| NotReadRow {
            line: format!("{what} ({ending}, {files} files)"),
            paths: (1..=files)
                .map(|i| format!("services/portal/public/campaign-{i:02}/header{ending}"))
                .collect(),
        };
        let images = "Images, fonts and other binary files (not code)";
        let mut rows = vec![row(
            "Smart contract code, outside this inspection",
            ".sol",
            4,
        )];
        for ending in [
            ".avif", ".eot", ".gif", ".ico", ".jpg", ".mp4", ".otf", ".pdf", ".png", ".ttf",
            ".webp", ".woff", ".woff2",
        ] {
            rows.push(row(images, ending, 24));
        }
        rows.push(row("File type not recognized", ".zzz", 3));
        rsx! {
            div { class: "scan-block-hint over-limit-notice",
                NotReadGroups { rows, starts_open: open }
            }
        }
    }
    test_harness::render_props(block, open)
}

fn files_not_read_closed() -> String {
    files_not_read(false)
}

fn files_not_read_open() -> String {
    files_not_read(true)
}

/// Every state this file renders, with its renderer.
pub(super) fn states() -> Vec<super::BuiltRenderer> {
    vec![
        (
            "text/standard-closed",
            cited_standard_closed as fn() -> String,
        ),
        ("text/standard-open", cited_standard_open),
        ("text/files-closed", files_not_read_closed),
        ("text/files-open", files_not_read_open),
    ]
}
