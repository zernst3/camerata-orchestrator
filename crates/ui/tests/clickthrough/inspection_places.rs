//! #1509 (story S1 of #1178): every place of the Inspection page is reached with
//! [`Stack::open_inspection`], from whatever tab or place shows. When a story moves a place to a
//! screen of its own, this test stays as it is and shows the helper learned the new way there.
//! The saved inspections panel shows only while no results are open, so the test that seeds a
//! saved run opens it (`clickthrough_resume_refusal.rs`).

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
    stack.wait_reads(
        "the tab the helper came back to",
        "document.querySelector('.cockpit-nav-tab.on').innerText.trim()",
        "Inspection",
    );
    stack.open_inspection(InspectionPlace::Main);

    // The places an inspection adds.
    stack.propose_rules();
    stack.open_inspection(InspectionPlace::ChooseRules);
    stack.press_inspect();
    stack.wait_for_start_on();
    stack.start_and_finish();
    // The page has one table, and the results open on it.
    stack.wait_for(
        "the results to open on the one table",
        &shows(InspectionPlace::ReviewFindings),
    );
    stack.open_inspection(InspectionPlace::ReviewFindings);
    stack.open_inspection(InspectionPlace::ReviewFindings);
    stack.open_inspection(InspectionPlace::ClientPackage);
    stack.wait_for(
        "the client package to show",
        &shows(InspectionPlace::ClientPackage),
    );
    stack.assert_no_model_calls();
}
