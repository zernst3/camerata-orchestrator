//! #1509 (story S1 of #1178): every place of the Inspection page is reached with
//! [`Stack::open_inspection`], from whatever tab or place shows. When a story moves a place to a
//! screen of its own, this test stays as it is and shows the helper learned the new way there.
//! The saved inspections panel shows only while no results are open, so the test that seeds a
//! saved run opens it (`clickthrough_resume_refusal.rs`). The list has every view and overlay of
//! the navigation plan that is on the page today (story B1). The line of notices and the pop-ups
//! over a row (code viewer, stacked view, rule detail) are no places of the page: a row opens them.

use super::full_app::{INSPECTION, SETTINGS};
use super::support::{js_str, InspectionPlace, Seed, Stack};

/// The page expression that is true while `place` shows.
fn shows(place: InspectionPlace) -> String {
    let (selector, text) = place.shows();
    format!("T.has({}, {})", js_str(selector), js_str(text))
}

#[test]
fn every_place_of_the_inspection_opens_through_the_one_helper() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);

    // Before an inspection: what the page always has.
    for place in [
        InspectionPlace::Main,
        InspectionPlace::InspectionSettings,
        InspectionPlace::Main,
        InspectionPlace::ProjectSettings,
    ] {
        stack.open_inspection(place);
        stack.wait_for(&format!("{place:?} to show"), &shows(place));
    }

    // Schedule opens once: asked for again it stays, and Main leaves it.
    let schedule = shows(InspectionPlace::Schedule);
    assert!(!stack.js_bool(&schedule), "not open yet");
    stack.open_inspection(InspectionPlace::Schedule);
    stack.open_inspection(InspectionPlace::Schedule);
    stack.wait_for("the Schedule health view to stay open", &schedule);
    stack.open_inspection(InspectionPlace::Main);
    stack.wait_for(
        "the Schedule health view to be left",
        &format!("!{schedule}"),
    );

    // From another tab the helper comes back to the Inspection first.
    stack.open_screen(&SETTINGS);
    stack.open_inspection(InspectionPlace::Schedule);
    stack.wait_screen_name("Inspection");
    stack.open_inspection(InspectionPlace::Main);

    // The places an inspection adds.
    stack.propose_rules();
    stack.open_inspection(InspectionPlace::ChooseRules);
    stack.open_inspection(InspectionPlace::RunCost);
    // Start opens the pre-flight, and asked for again it stays.
    stack.open_inspection(InspectionPlace::Start);
    stack.open_inspection(InspectionPlace::Start);
    stack.wait_for_start_on();
    // While a run goes: its progress.
    let held = stack.app_server().finder_gate.hold();
    stack.press_start();
    stack.open_inspection(InspectionPlace::RunStatus);
    drop(held);
    // The page has one table, and the results open on it.
    stack.wait_for(
        "the results to open on the one table",
        &shows(InspectionPlace::ReviewFindings),
    );
    stack.open_inspection(InspectionPlace::RunCost);
    // The other lists of the one table, each from the one before and from the Queue. One
    // repository has nothing to compare, so Patterns is not among them.
    for list in [
        InspectionPlace::Conventions,
        InspectionPlace::NoConvention,
        InspectionPlace::NotAssessed,
        InspectionPlace::RuleOptions,
    ] {
        stack.open_inspection(list);
        stack.wait_for(&format!("{list:?} to show"), &shows(list));
    }
    stack.open_inspection(InspectionPlace::ReviewFindings);
    stack.open_inspection(InspectionPlace::ReviewSettings);
    stack.open_inspection(InspectionPlace::ReviewSettings);
    stack.close_review_settings();
    stack.open_inspection(InspectionPlace::Conventions);
    stack.open_inspection(InspectionPlace::ReviewSettings);
    stack.close_review_settings();
    stack.open_inspection(InspectionPlace::ReviewFindings);
    stack.open_inspection(InspectionPlace::ClientPackage);
    stack.wait_for(
        "the client package to show",
        &shows(InspectionPlace::ClientPackage),
    );
    stack.assert_no_model_calls();
}
