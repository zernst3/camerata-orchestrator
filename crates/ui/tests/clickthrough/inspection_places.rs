//! #1509 (story S1 of #1178): every place of the Inspection page is reached with
//! [`Stack::open_inspection`], from whatever tab or place shows. When a story moves a place to a
//! screen of its own, this test stays as it is and shows the helper learned the new way there.
//! The saved inspections panel shows only while no results are open, so the test that seeds a
//! saved run opens it (`clickthrough_resume_refusal.rs`).

use super::full_app::{INSPECTION, SETTINGS};
use super::support::{InspectionPlace, Seed, Stack};

/// Whether `place` shows now, without waiting for it.
fn shows(stack: &Stack, place: InspectionPlace) -> bool {
    let (selector, text) = place.shows();
    stack.js_bool(&format!(
        "T.has({}, {})",
        super::support::js_str(selector),
        super::support::js_str(text)
    ))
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
        assert!(shows(&stack, place), "{place:?} shows");
    }

    // Schedule opens once: asked for again it stays, and Main leaves it.
    assert!(!shows(&stack, InspectionPlace::Schedule), "not open yet");
    stack.open_inspection(InspectionPlace::Schedule);
    stack.open_inspection(InspectionPlace::Schedule);
    assert!(shows(&stack, InspectionPlace::Schedule), "still open");
    stack.open_inspection(InspectionPlace::Main);
    assert!(!shows(&stack, InspectionPlace::Schedule), "left");

    // From another tab the helper comes back to the Inspection first.
    stack.open_screen(&SETTINGS);
    stack.open_inspection(InspectionPlace::Schedule);
    assert_eq!(stack.text(".cockpit-nav-tab.on").trim(), "Inspection");
    stack.open_inspection(InspectionPlace::Main);

    // The places an inspection adds.
    stack.propose_rules();
    stack.open_inspection(InspectionPlace::ChooseRules);
    stack.press_inspect();
    stack.wait_for_start_on();
    stack.start_and_finish();
    assert!(
        !shows(&stack, InspectionPlace::ReviewFindings),
        "the results open on their own list, not on Review"
    );
    stack.open_inspection(InspectionPlace::ReviewFindings);
    stack.open_inspection(InspectionPlace::ReviewFindings);
    stack.open_inspection(InspectionPlace::ClientPackage);
    assert!(shows(&stack, InspectionPlace::ClientPackage));
    stack.assert_no_model_calls();
}
