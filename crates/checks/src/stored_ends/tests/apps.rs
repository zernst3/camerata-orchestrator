//! The made-up apps of the first review: 8 correct ones and 8 with a fault. A cache on the server
//! is not compared; every other fault is reported, and no correct app has a report.

use super::{compared, differences};
use crate::ends_shared::made_up_apps;
use crate::stored_ends::compare::Compared;

const APPS: &str = include_str!("apps.txt");

fn app(title: &str) -> Compared {
    let title = format!("STORED {title}");
    let mut apps = made_up_apps(APPS).into_iter();
    let app = apps.find(|(name, _)| name.starts_with(&title));
    compared(&app.expect("an app with the title").1)
}

#[test]
fn each_fault_is_reported_with_both_names() {
    for (title, one, other) in [
        ("BAD 01", "`cartItems` is read", "`cart-items` is written"),
        ("BAD 03", "reads `quantity`", "`qty` is written"),
        ("BAD 04", "from local storage", "to session storage"),
        ("BAD 05", "reads `currency`", "`currency_code` is written"),
        ("BAD 06", "`session` is read", "`__Host-session` is written"),
        ("BAD 08", "`accessToken` is removed", "nothing removes it"),
    ] {
        let said = differences(&app(title));
        assert_eq!(said.len(), 1, "{title}: {said:?}");
        assert!(said[0].contains(one) && said[0].contains(other), "{said:?}");
    }
}

/// Only their file holds the two names together.
#[test]
fn a_name_that_shares_nothing_but_the_file_is_for_a_person() {
    let found = app("BAD 02");
    assert_eq!((found.differences.len(), found.held.len()), (0, 1));
}

#[test]
fn a_cache_is_not_compared() {
    for title in ["BAD 07", "GOOD 06"] {
        assert_eq!(app(title).lines(), [""; 0], "{title}");
    }
}

#[test]
fn a_correct_app_has_no_report() {
    for (title, both, loose) in [
        // An old key is read, and nothing that is written lacks a reader.
        ("GOOD 01", 1, 1),
        ("GOOD 02", 1, 0),
        ("GOOD 03", 1, 0),
        ("GOOD 04", 0, 1),
        // The package keeps the key that the page reads.
        ("GOOD 05", 1, 0),
        ("GOOD 07", 1, 0),
        // A cookie and a key of the browser are no pair.
        ("GOOD 08", 0, 2),
    ] {
        let found = app(title);
        let said = (found.both_ends, found.loose.len());
        assert_eq!(said, (both, loose), "{title}: {:#?}", found.lines());
        assert_eq!(differences(&found), [""; 0], "{title}");
        assert!(
            found.held.is_empty() && found.not_compared.is_empty(),
            "{title}"
        );
    }
}
