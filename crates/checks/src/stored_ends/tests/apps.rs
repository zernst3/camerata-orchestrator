//! The made-up apps of the first review: 8 correct ones and 8 with a fault. The count claims
//! nothing about either. It must show both keys of a fault that lies in the keys.

use super::counted;
use crate::stored_ends::count::{Alike, Count};

const APPS: &str = include_str!("apps.txt");

fn app(title: &str) -> Count {
    let start = APPS.find(&format!("=== STORED {title}")).unwrap();
    let app = &APPS[start..];
    let app = app[4..].split("\n=== ").next().unwrap();
    let files: Vec<(&str, &str)> = app
        .split("\n--- ")
        .skip(1)
        .map(|file| file.split_once('\n').unwrap())
        .collect();
    counted(&files)
}

/// Each pair as `written/read` with how alike the two are.
fn pairs(title: &str) -> Vec<(String, Alike)> {
    let found = app(title);
    let pair = |p: &crate::stored_ends::count::Pair| {
        (format!("{}/{}", p.written.key, p.other.key), p.alike)
    };
    found.pairs.iter().map(pair).collect()
}

#[test]
fn a_fault_in_a_key_is_a_pair() {
    for (title, pair, alike) in [
        ("BAD 01", "cart-items/cartItems", Alike::Spelling),
        ("BAD 02", "basket/cart", Alike::No),
        ("BAD 04", "cart/cart", Alike::OtherStore),
        ("BAD 06", "__Host-session/session", Alike::No),
        ("BAD 08", "access_token/accessToken", Alike::Spelling),
    ] {
        assert_eq!(pairs(title), [(pair.to_string(), alike)], "{title}");
    }
}

#[test]
fn a_fault_inside_a_value_is_not_seen_and_the_lines_say_so() {
    for title in ["BAD 03", "BAD 05"] {
        let found = app(title);
        assert_eq!((found.both_ends, found.pairs.len()), (1, 0), "{title}");
        assert!(found.lines()[0].ends_with("What stands inside a value is not looked at."));
    }
}

#[test]
fn a_cache_is_not_counted() {
    for title in ["BAD 07", "GOOD 06"] {
        assert_eq!(app(title).lines(), [""; 0], "{title}");
    }
}

#[test]
fn a_correct_app_shows_only_what_it_leaves_open() {
    for (title, both, loose, pairs) in [
        // An old key is read, and nothing that is written lacks a reader.
        ("GOOD 01", 1, 1, 0),
        ("GOOD 02", 1, 0, 0),
        ("GOOD 03", 1, 0, 0),
        ("GOOD 04", 0, 1, 0),
        ("GOOD 05", 0, 1, 0),
        ("GOOD 07", 1, 0, 0),
        // A cookie and a key of the browser are no pair.
        ("GOOD 08", 0, 2, 0),
    ] {
        let found = app(title);
        let said = (found.both_ends, found.loose.len(), found.pairs.len());
        assert_eq!(said, (both, loose, pairs), "{title}: {:#?}", found.lines());
    }
}
