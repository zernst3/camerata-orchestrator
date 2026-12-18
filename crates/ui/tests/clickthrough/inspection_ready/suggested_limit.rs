//! #1193, step A6: the spend limit the pre-flight itself suggests must be one the pre-flight
//! accepts. The operator reads "Suggested spend limit" on the pre-flight, types that figure into
//! the Spend limit field, and expects to be able to start.
//!
//! Kept in its own file (and its own commit) because the app refuses its own suggestion today:
//! the pre-flight suggests a limit under its projection, then refuses that limit as under the
//! projection. See the issue named in the PR.

use crate::full_app::INSPECTION;
use crate::support::{js_str, Seed, Stack};

#[test]
fn the_spend_limit_the_preflight_suggests_is_accepted_by_the_preflight() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_preflight();

    let suggested = stack.preflight_dollars("Suggested spend limit: $");
    stack.inspect_with_limit(&format!("{suggested:.2}"));
    stack.wait_for(
        "the Spend limit line",
        &format!(
            "T.has('#inspection-preflight .preflight-figures', {})",
            js_str(&format!("Spend limit: ${suggested:.2}"))
        ),
    );
    assert!(
        !stack.js_bool("T.count('#inspection-preflight .preflight-refusal') > 0"),
        "the pre-flight refuses the limit it suggested: {}",
        stack.text("#inspection-preflight")
    );
    assert!(
        !stack.js_bool("document.querySelector('#preflight-start').disabled"),
        "Start is on under the suggested limit"
    );
}
