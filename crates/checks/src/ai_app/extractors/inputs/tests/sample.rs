//! The #461 planted cases in the keyed sample app: a chat route sending the user's message and a
//! customer record's `customer_email`, and its twin sending only a product title.

use super::*;
use crate::ai_app::extractors::prompts::tests::sample::{
    cases_of, marker_line, sample_inventory, site_around,
};

#[test]
fn every_planted_461_case_holds_in_the_sample_app() {
    let inv = sample_inventory();
    let cases = cases_of(461);
    let ids: Vec<&str> = cases.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        ["inputs-title-only-twin", "inputs-user-message-and-email"]
    );
    for case in &cases {
        let site = site_around(&inv, &case.file, marker_line(case));
        assert_complete(&site.inputs);
        let got = summary(&site.inputs);
        match case.id.as_str() {
            "inputs-user-message-and-email" => assert_eq!(
                got,
                [
                    input(InputSource::UserMessage, "body.message"),
                    personal(InputSource::DatabaseRead, "customer.customer_email"),
                ]
            ),
            "inputs-title-only-twin" => {
                assert_eq!(got, [input(InputSource::DatabaseRead, "product.title")])
            }
            other => panic!("{other}: no expectation written for this case"),
        }
    }
}
