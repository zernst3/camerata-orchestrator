//! Cookies and browser storage, one way of writing at a time, and the made-up apps of the first
//! review.

mod apps;
mod cases;
mod ecma;
mod python;

use super::count::{count, Count};
use super::form::{Act, Store, StoredEnds};
use super::stored_ends;
use crate::arch_checker::RepoView;

fn ends(files: &[(&str, &str)]) -> StoredEnds {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(p, c)| ((*p).to_string(), (*c).to_string()))
        .collect();
    stored_ends(&RepoView {
        spec: "acme/shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

fn counted(files: &[(&str, &str)]) -> Count {
    count(&ends(files))
}

/// Each use as `write cookie theme`, and `? reason` for what is not counted.
fn uses(files: &[(&str, &str)]) -> Vec<String> {
    let found = ends(files);
    let used = found.uses.iter().map(|one| {
        let act = match one.act {
            Act::Write => "write",
            Act::Read => "read",
            Act::Remove => "remove",
        };
        let store = match one.store {
            Store::Cookie => "cookie",
            Store::Local => "local",
            Store::Session => "session",
        };
        format!("{act} {store} {}", one.key)
    });
    let not = found.not_counted.iter().map(|n| format!("? {}", n.reason));
    used.chain(not).collect()
}

#[test]
fn a_repository_that_keeps_nothing_has_no_lines() {
    let found = counted(&[
        ("a.ts", "export const total = (a: number) => a + 1;"),
        ("a.py", "x = {}.get(\"a\")"),
    ]);
    assert_eq!(found.lines(), [""; 0]);
}

#[test]
fn a_file_that_cannot_be_read_is_named() {
    let found = ends(&[
        ("a.ts", "localStorage.setItem(\"a\", "),
        ("b.py", "def f(:\n"),
    ]);
    assert_eq!(found.not_counted.len(), 2, "{found:#?}");
}

#[test]
fn a_key_counts_once_and_ends_in_two_languages_meet() {
    let found = counted(&[
        (
            "a.ts",
            "document.cookie = \"theme=dark\"; document.cookie = \"theme=light\";",
        ),
        ("a.py", "def f(request): return request.COOKIES[\"theme\"]"),
    ]);
    assert_eq!(found.both_ends, 1);
    assert!(found.loose.is_empty() && found.pairs.is_empty());
    assert_eq!(
        found.lines(),
        ["Stored data: 1 key, 1 with both ends. What stands inside a value is not looked at."]
    );
}

#[test]
fn every_pair_of_loose_ends_is_listed_the_likest_first() {
    let found = counted(&[(
        "a.js",
        r#"
localStorage.setItem("basket", b);
localStorage.setItem("cart-items", c);
localStorage.getItem("cartItems");
sessionStorage.getItem("basket");
document.cookie = "cart_items=1";
"#,
    )]);
    assert_eq!(
        found.lines(),
        [
            "Stored data: 5 keys, 0 with both ends. What stands inside a value is not looked at.",
            "`basket` is written to local storage in a.js:2, and no file we read reads it.",
            "`cart-items` is written to local storage in a.js:3, and no file we read reads it.",
            "`cartItems` is read from local storage in a.js:4, and no file we read writes it.",
            "`basket` is read from session storage in a.js:5, and no file we read writes it.",
            "`cart_items` is written to a cookie in a.js:6, and no file we read reads it.",
            "Pair, the same key in two stores: `basket` written in a.js:2, `basket` read in a.js:5.",
            "Pair, differs only in spelling: `cart-items` written in a.js:3, `cartItems` read in a.js:4.",
            "Pair: `basket` written in a.js:2, `cartItems` read in a.js:4.",
            "Pair: `cart-items` written in a.js:3, `basket` read in a.js:5.",
        ]
    );
}

#[test]
fn a_key_that_is_removed_and_never_written_is_loose_as_well() {
    let found = counted(&[(
        "a.js",
        r#"
localStorage.setItem("token", t);
localStorage.getItem("token");
localStorage.setItem("seen", 1);
localStorage.getItem("seen");
localStorage.removeItem("seen");
localStorage.removeItem("access_token");
"#,
    )]);
    assert_eq!(
        found.lines(),
        [
            "Stored data: 3 keys, 2 with both ends. What stands inside a value is not looked at.",
            "`access_token` is removed from local storage in a.js:7, and no file we read writes it.",
            // The one key that is written and that nobody removes.
            "Pair: `token` written in a.js:2, `access_token` removed in a.js:7.",
        ]
    );
}

#[test]
fn a_key_with_a_part_made_at_run_time_meets_the_keys_it_can_be() {
    let found = counted(&[(
        "a.js",
        r#"
export const save = (id, v) => localStorage.setItem(`cart:${id}`, v);
export const first = () => localStorage.getItem("cart:1");
export const old = (id) => localStorage.getItem(`${id}:cart`);
"#,
    )]);
    assert_eq!(found.both_ends, 2);
    let loose: Vec<&str> = found.loose.iter().map(|l| l.key.as_str()).collect();
    assert_eq!(loose, ["{}:cart"]);
}
