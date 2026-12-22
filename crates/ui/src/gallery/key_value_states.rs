//! The `key-value-check/*` gallery states (#1006): the check offered under a refused send, drawn
//! by the real [`DeliveryNotice`]. All names are made up.

use dioxus::prelude::*;

use crate::delivery_notice::key_value_offer::OfferPicture;
use crate::delivery_notice::DeliveryNotice;
use crate::test_harness;

const REFUSAL: &str = "The comment was not written: (the inspection of Acme started \
     2026-11-02T10:05:00Z) This inspection was saved by a build that did not record the key \
     values its secret search found, so no export of it can be checked for them yet. It needs \
     the key-value check first: choose Check this inspection for key values in the app.";

#[derive(Clone, PartialEq, Props)]
struct PageProps {
    picture: OfferPicture,
}

#[component]
fn Page(props: PageProps) -> Element {
    use_context_provider(|| props.picture.clone());
    rsx! {
        div { style: "padding: 24px",
            DeliveryNotice { notice: REFUSAL.to_string(), control: "post-pr-comment".to_string() }
        }
    }
}

fn page(picture: OfferPicture) -> String {
    test_harness::render_props(Page, PageProps { picture })
}

/// The names of `count` inspections, one to a repository.
fn inspections(count: usize) -> Vec<String> {
    (1..=count)
        .map(|n| {
            format!(
                "the inspection of Acme customer portal service {n} started 2026-11-02T10:05:00Z"
            )
        })
        .collect()
}

fn one() -> String {
    page(OfferPicture {
        inspections: inspections(1),
        ..OfferPicture::default()
    })
}

fn long_list() -> String {
    page(OfferPicture {
        inspections: inspections(13),
        ..OfferPicture::default()
    })
}

fn checking() -> String {
    page(OfferPicture {
        inspections: inspections(3),
        checking: true,
        ..OfferPicture::default()
    })
}

fn refused_check() -> String {
    let inspections = inspections(1);
    let refused = vec![format!(
        "{}: The key-value check could not read acme/portal: it has uncommitted changes. Nothing \
         was written.",
        inspections[0]
    )];
    page(OfferPicture {
        inspections,
        refused,
        ..OfferPicture::default()
    })
}

fn send_again() -> String {
    page(OfferPicture {
        all_checked: true,
        ..OfferPicture::default()
    })
}

/// Every state this file renders, with its renderer.
pub(super) fn states() -> Vec<super::BuiltRenderer> {
    vec![
        ("key-value-check/one", one as fn() -> String),
        ("key-value-check/long-list", long_list),
        ("key-value-check/checking", checking),
        ("key-value-check/refused-check", refused_check),
        ("key-value-check/send-again", send_again),
    ]
}
