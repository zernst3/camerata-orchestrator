//! Which names in two spellings are one row, and what the row says of each call (#1776).

use super::*;
use crate::app_server::in_scan::test_support::rows_of;

/// A call on line `line` of `file` that reads `due_on` of what `server` calls `dueOn`.
fn read_on(file: &str, line: usize, server: &str) -> Confirmed {
    let difference = serde_json::from_value(json!({
        "what": "not_given", "repo": WEB, "path": file, "line": line, "end_line": line,
        "method": "GET", "address": "/things", "server": server,
        "compared_with": { "path": "things.js", "line": 1, "end_line": 1, "method": "GET",
            "address": "/things" },
        "names": ["due_on"], "other_spelling": ["dueOn"],
    }));
    Confirmed {
        difference: difference.unwrap(),
        severity: "low".to_string(),
        covered_by: None,
        read_at: None,
        held: Some(Default::default()),
        disagrees: None,
    }
}

fn sent_on(file: &str, line: usize, server: &str) -> Confirmed {
    let mut one = read_on(file, line, server);
    one.difference.what = What::NotSent;
    one
}

#[test]
fn rows_of_different_servers_are_never_merged() {
    let rows = rows_of(vec![
        read_on("src/a.ts", 1, API),
        read_on("src/a.ts", 2, "acme/billing"),
        read_on("src/b.ts", 3, API),
        read_on("src/b.ts", 4, "acme/billing"),
    ]);
    let ends: Vec<(&str, usize)> = rows
        .iter()
        .map(|row| {
            let to = &row.compared_with.as_ref().unwrap().repo;
            (to.as_str(), row.all_calls.as_ref().unwrap().calls.len())
        })
        .collect();
    assert_eq!(ends, [(API, 2), ("acme/billing", 2)]);
    assert!(rows[0].detail.contains("in 2 places"), "{}", rows[0].detail);
}

/// What the app sends goes another way than what it reads.
#[test]
fn what_the_app_sends_and_what_it_reads_are_two_rows() {
    let rows = rows_of(vec![
        read_on("src/a.ts", 1, API),
        sent_on("src/a.ts", 1, API),
        sent_on("src/b.ts", 3, API),
    ]);
    let calls = rows.iter().map(|r| r.all_calls.as_ref().unwrap());
    let calls: Vec<(&str, usize)> = calls.map(|a| (&*a.between, a.calls.len())).collect();
    let expected = [
        (
            "acme/api: the names of what the app reads from the answers",
            1,
        ),
        ("acme/api: the names of what the app sends", 2),
    ];
    assert_eq!(calls, expected);
}

#[test]
fn each_call_has_its_line_and_nothing_is_said_of_how_the_server_was_found() {
    let line = |n: usize| {
        format!(
            "\n- `GET /things` in `src/a.ts`, line {n}: `due_on` and `dueOn` (`things.js`, line 1)\n"
        )
    };
    let all = [1, 2, 3].map(|n| {
        let mut one = read_on("src/a.ts", n, API);
        one.difference.worked_out_from = (n != 2).then_some(3);
        one
    });
    let text = rows_of(all.to_vec()).remove(0).detail;
    for n in [1, 2, 3] {
        assert!(text.contains(&line(n)), "{text}");
    }
    assert!(!text.contains("worked out"), "{text}");
    assert!(text.contains("One such line usually changes all of them"));
}

/// The first call decides where the row stands and nothing about which row it is.
#[test]
fn a_row_is_known_again_by_its_calls_and_not_by_its_first_one() {
    let of = |all: Vec<Confirmed>| {
        let mut rows = rows_of(all);
        crate::inspections::backfill_site_keys(&mut rows);
        assert_eq!(rows.len(), 1);
        rows.remove(0)
    };
    let before = of(vec![
        read_on("src/a.ts", 1, API),
        read_on("src/b.ts", 2, API),
    ]);
    let same = of(vec![
        read_on("src/b.ts", 9, API),
        read_on("src/a.ts", 5, API),
    ]);
    assert_eq!(before.site_key, same.site_key);
    let more = of(vec![
        read_on("src/a.ts", 1, API),
        read_on("src/b.ts", 2, API),
        read_on("src/c.ts", 7, API),
    ]);
    assert_ne!(before.site_key, more.site_key);
    let other = of(vec![read_on("src/a.ts", 1, "acme/billing")]);
    let sent = of(vec![sent_on("src/a.ts", 1, API)]);
    let links = |new: &Finding| {
        let (old, new) = ([before.clone()], [new.clone()]);
        crate::review_tree::match_runs(&old, &new).moved.len()
    };
    assert_eq!(links(&more), 1, "the same row with another call");
    assert_eq!(links(&other), 0, "another server");
    assert_eq!(links(&sent), 0, "another kind");
}
