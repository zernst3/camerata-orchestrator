//! Cookies and browser storage, one way of writing at a time, and the made-up apps of the first
//! review.

mod apps;
mod ecma;
mod insides;
mod names;
mod packages;
mod pages;
mod python;

use super::compare::{compare, Compared, Difference};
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

fn compared(files: &[(&str, &str)]) -> Compared {
    compare(&ends(files))
}

/// Every difference that is certain, as its line.
fn differences(found: &Compared) -> Vec<String> {
    found.differences.iter().map(Difference::line).collect()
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
    let found = compared(&[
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
    let found = compared(&[
        (
            "a.ts",
            "document.cookie = \"theme=dark\"; document.cookie = \"theme=light\";",
        ),
        ("a.py", "def f(request): return request.COOKIES[\"theme\"]"),
    ]);
    assert_eq!(found.lines(), ["Stored data: 1 key, 1 with both ends."]);
}

#[test]
fn keys_that_only_have_one_end_are_named_and_no_fault() {
    let found = compared(&[(
        "a.js",
        r#"
localStorage.setItem("basket", b);
localStorage.setItem("size", c);
localStorage.getItem("debug");
localStorage.getItem("trace");
document.cookie = "cart_items=1";
localStorage.removeItem("first_visit");
"#,
    )]);
    assert_eq!(
        found.lines(),
        [
            "Stored data: 6 keys, 0 with both ends.",
            "`basket` is written to local storage in a.js:2, and no file we read reads it.",
            "`size` is written to local storage in a.js:3, and no file we read reads it.",
            "`debug` is read from local storage in a.js:4, and no file we read writes it.",
            "`trace` is read from local storage in a.js:5, and no file we read writes it.",
            "`cart_items` is written to a cookie in a.js:6, and no file we read reads it.",
            "`first_visit` is removed from local storage in a.js:7, and no file we read writes it.",
        ]
    );
}

#[test]
fn a_key_with_a_part_made_at_run_time_meets_the_keys_it_can_be() {
    let found = compared(&[(
        "a.js",
        r#"
export const save = (id, v) => localStorage.setItem(`cart:${id}`, v);
export const first = () => localStorage.getItem("cart:1");
export const old = (id) => localStorage.getItem(`${id}:basket`);
"#,
    )]);
    // `cart:1` is one that `cart:{}` may become. It is no loose end, and no proven pair.
    assert_eq!(found.both_ends, 1);
    assert_eq!(
        found.by_a_gap,
        [("cart:1".to_string(), "cart:{}".to_string())]
    );
    assert!(found.lines()[0].ends_with("`cart:1` (`cart:{}`)."));
    let loose: Vec<&str> = found.loose.iter().map(|l| l.key.as_str()).collect();
    assert_eq!(loose, ["{}:basket"]);
}

#[test]
fn many_keys_are_compared_without_a_loop_over_all_pairs_of_uses() {
    crate::ends_shared::steps::at_most_squared(300, |size| {
        let lines = (0..size)
            .map(|n| format!("localStorage.setItem('w{n}.a', x); localStorage.getItem('r{n}.b');"));
        compared(&[("a.js", &lines.collect::<Vec<_>>().join("\n"))]);
    });
}
