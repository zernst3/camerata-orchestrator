#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Limits section's draft (#673): what the owner typed becomes the save request only when
//! every field holds a whole number inside its bounds.

use camerata_api_types::limits::{LimitKey, SaveLimitsReq, WHOLE_NUMBER_MESSAGE};

use super::limits::LimitsDraft;

fn draft() -> LimitsDraft {
    LimitsDraft::from_view(
        &camerata_api_types::limits::SavedLimits::default()
            .resolve()
            .unwrap()
            .view(),
    )
}

#[test]
fn a_loaded_view_starts_the_draft_at_its_saved_values() {
    let d = draft();
    assert_eq!(d.typed[&LimitKey::AgentsAtOnce], "3");
    // A budget that is not set starts blank.
    assert_eq!(d.typed[&LimitKey::PerUnitBudgetDollars], "");
    assert!(d.automatic_effort);
    assert_eq!(d.request(), Some(SaveLimitsReq::defaults()));
}

#[test]
fn a_typed_change_is_in_the_request() {
    let mut d = draft();
    d.typed.insert(LimitKey::AgentsAtOnce, "2".into());
    let req = d.request().unwrap();
    assert_eq!(req.run[&LimitKey::AgentsAtOnce], Some(2));
    assert_eq!(d.row_error(LimitKey::AgentsAtOnce), None);
}

#[test]
fn zero_or_a_word_has_its_message_and_no_request() {
    for typed in ["0", "two", "", "1.5"] {
        let mut d = draft();
        d.typed.insert(LimitKey::ReviewRounds, typed.into());
        assert_eq!(
            d.row_error(LimitKey::ReviewRounds).as_deref(),
            Some(WHOLE_NUMBER_MESSAGE),
            "{typed:?}"
        );
        assert_eq!(d.request(), None, "Save stays off for {typed:?}");
    }
}

#[test]
fn a_number_past_the_bounds_names_them() {
    let mut d = draft();
    d.typed.insert(LimitKey::OpenQuestions, "21".into());
    assert_eq!(
        d.row_error(LimitKey::OpenQuestions).as_deref(),
        Some("Type a whole number from 1 to 20.")
    );
    assert_eq!(d.request(), None);
}

#[test]
fn a_blank_budget_is_no_budget() {
    let mut d = draft();
    d.typed
        .insert(LimitKey::EngagementBudgetDollars, "  ".into());
    assert_eq!(d.row_error(LimitKey::EngagementBudgetDollars), None);
    assert_eq!(
        d.request().unwrap().run[&LimitKey::EngagementBudgetDollars],
        None
    );
}
