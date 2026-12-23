//! Lists written the way an agent writes them, compared. Every test also checks that no call is
//! lost.

use super::*;
use crate::app_server::servers;
use serde_json::{json, Value};

const SETTING: &str = "API_URL";

fn call(method: &str, address: &str) -> Value {
    json!({
        "kind": "call", "method": method, "address": address, "base": { "setting": SETTING },
        "path": "src/api.ts", "line": 1, "end_line": 1,
        "sends": { "names": [], "all": true }, "reads": { "names": [], "all": true },
    })
}

fn route(method: &str, address: &str) -> Value {
    json!({
        "kind": "route", "method": method, "address": address, "on": "server",
        "path": "src/server.js", "line": 1, "end_line": 1,
        "needs": { "names": [], "all": true }, "gives": { "names": [], "all": true },
    })
}

fn with(mut entry: Value, key: &str, value: Value) -> Value {
    entry[key] = value;
    entry
}

/// Compare repositories, each a name and its entries. The lines are numbered through.
fn compared(repos: &[(&str, Vec<Value>)]) -> Comparison {
    compared_with_gaps(repos, &[])
}

fn compared_with_gaps(repos: &[(&str, Vec<Value>)], gaps: &[&str]) -> Comparison {
    let lists = repos
        .iter()
        .map(|(repo, entries)| {
            let entries: Vec<Value> = (1..)
                .zip(entries)
                .map(|(line, e)| {
                    with(
                        with(e.clone(), "line", json!(line)),
                        "end_line",
                        json!(line),
                    )
                })
                .collect();
            let gaps = if gaps.contains(repo) {
                json!([{ "part": "part 2", "reason": "it was not reviewed" }])
            } else {
                json!([])
            };
            let block = json!({ "format": 1, "entries": entries, "gaps": gaps });
            let saved: Saved<RepoLists> = serde_json::from_value(block).unwrap();
            assert_eq!(saved.problem(), None);
            (repo.to_string(), saved)
        })
        .collect();
    let out = compare(&lists);
    assert_eq!(
        out.calls,
        out.compared + out.outside + out.not_compared.len(),
        "a call is lost: {out:?}"
    );
    out
}

fn found(out: &Comparison) -> Vec<(What, &str)> {
    out.differences
        .iter()
        .map(|d| (d.what, d.address.as_str()))
        .collect()
}

fn why(out: &Comparison) -> Vec<&str> {
    out.not_compared.iter().map(|n| n.reason.as_str()).collect()
}

/// A server with four addresses, and calls that fit them.
fn shop() -> (Vec<Value>, Vec<Value>) {
    let routes = vec![
        route("GET", "/api/orders"),
        route("POST", "/api/orders"),
        route("GET", "/api/orders/{}"),
        route("GET", "/api/customers"),
        route("GET", "/api/invoices"),
    ];
    let calls = vec![
        call("GET", "/api/orders"),
        call("GET", "/api/orders/{}"),
        call("GET", "/api/customers"),
        call("GET", "/api/invoices"),
    ];
    (calls, routes)
}

fn shop_with(more: Vec<Value>) -> Comparison {
    let (mut calls, routes) = shop();
    calls.extend(more);
    compared(&[("acme/web", calls), ("acme/api", routes)])
}

#[test]
fn an_app_that_agrees_with_its_server_gives_nothing() {
    let out = shop_with(vec![]);
    assert_eq!(found(&out), []);
    assert_eq!((out.compared, out.fields_compared), (4, 4));
}

#[test]
fn a_missing_address_and_a_wrong_method_come_first_and_say_how_the_server_was_found() {
    let short = with(
        call("POST", "/api/orders"),
        "reads",
        json!({ "names": ["id"], "all": true }),
    );
    let out = shop_with(vec![
        short,
        call("PUT", "/api/orders/{}"),
        call("POST", "/api/orders/{}/close"),
    ]);
    assert_eq!(
        found(&out),
        [
            (What::MissingAddress, "/api/orders/{}/close"),
            (What::WrongMethod, "/api/orders/{}"),
            (What::NotGiven, "/api/orders"),
        ]
    );
    let missing = &out.differences[0];
    assert_eq!(missing.worked_out_from, Some(4));
    assert_eq!(
        (missing.repo.as_str(), missing.server.as_str()),
        ("acme/web", "acme/api")
    );
    let close = missing.compared_with.as_ref().unwrap();
    assert_eq!(close.address, "/api/orders/{}");
    let wrong = &out.differences[1];
    assert_eq!(wrong.names, ["GET"]);
    assert_eq!(wrong.compared_with.as_ref().unwrap().place.line, 3);
    assert_eq!(out.differences[2].names, ["id"]);
}

#[test]
fn an_app_with_only_two_calls_is_not_compared_and_says_why() {
    let (calls, routes) = shop();
    let two = calls[..2].to_vec();
    let out = compared(&[("acme/web", two), ("acme/api", routes)]);
    assert_eq!(found(&out), []);
    assert_eq!(why(&out), [reasons::TOO_FEW_CALLS; 2]);
}

#[test]
fn the_same_address_called_often_is_one_address() {
    let (_, routes) = shop();
    let calls = vec![
        call("GET", "/api/orders"),
        call("GET", "/api/orders"),
        call("POST", "/api/orders"),
        call("GET", "/api/orders"),
        call("GET", "/api/nothing"),
    ];
    let out = compared(&[("acme/web", calls), ("acme/api", routes)]);
    assert_eq!(why(&out), [reasons::TOO_FEW_CALLS; 5]);
}

#[test]
fn calls_that_fit_no_server_show_none() {
    let calls = ["/v1/a", "/v1/b", "/v1/c", "/v1/d"].map(|a| call("GET", a));
    let out = compared(&[("acme/web", calls.to_vec()), ("acme/api", shop().1)]);
    assert_eq!(found(&out), []);
    assert_eq!(why(&out), [reasons::CALLS_DO_NOT_SHOW_IT; 4]);
}

#[test]
fn the_calls_that_fit_must_outnumber_the_others() {
    let wrong = |n: usize| (0..n).map(|i| call("GET", &format!("/v1/{i}"))).collect();
    // For a call that fits, three others fit and three do not.
    let out = shop_with(wrong(3));
    assert_eq!(why(&out), [reasons::CALLS_DO_NOT_SHOW_IT; 4]);
    assert_eq!(found(&out).len(), 3, "for these, four fit and two do not");
    let out = shop_with(wrong(2));
    assert_eq!((why(&out).len(), found(&out).len()), (0, 2));
}

#[test]
fn two_servers_that_fit_equally_well_are_not_compared() {
    let (mut calls, routes) = shop();
    calls.push(call("GET", "/api/nothing"));
    let out = compared(&[
        ("acme/web", calls),
        ("acme/api", routes.clone()),
        ("acme/api-old", routes),
    ]);
    assert_eq!(found(&out), []);
    assert_eq!(why(&out), [reasons::TWO_SERVERS; 5]);
}

#[test]
fn the_server_that_more_calls_fit_is_the_one() {
    let (mut calls, routes) = shop();
    calls.push(call("GET", "/api/nothing"));
    let out = compared(&[
        ("acme/web", calls),
        ("acme/api", routes.clone()),
        ("acme/api-old", routes[..3].to_vec()),
    ]);
    assert_eq!(found(&out), [(What::MissingAddress, "/api/nothing")]);
    assert_eq!(out.differences[0].server, "acme/api");
    assert_eq!(
        out.differences[0].compared_with, None,
        "no address is close"
    );
}

#[test]
fn a_base_may_hold_the_first_part_of_the_address() {
    let calls = [
        "/orders",
        "/orders/{}",
        "/customers",
        "/invoices",
        "/nothing",
    ]
    .map(|a| call("GET", a))
    .to_vec();
    let out = compared(&[("acme/web", calls), ("acme/api", shop().1)]);
    assert_eq!(found(&out), [(What::MissingAddress, "/nothing")]);
    assert_eq!(out.compared, 5);
}

#[test]
fn a_parameter_that_takes_any_word_does_not_prove_the_server() {
    // Read behind /api/orders, each of these words would be an order.
    let calls = ["/a", "/b", "/c", "/d", "/e"]
        .map(|a| call("GET", a))
        .to_vec();
    let out = compared(&[("acme/web", calls), ("acme/api", shop().1)]);
    assert_eq!(found(&out), []);
    assert_eq!(why(&out), [reasons::CALLS_DO_NOT_SHOW_IT; 5]);
}

#[test]
fn the_apps_own_server_needs_no_other_calls() {
    let own = |method, address| with(call(method, address), "base", json!("same_origin"));
    let entries = vec![
        route("GET", "/api/orders"),
        own("GET", "/api/orders"),
        own("DELETE", "/api/orders"),
    ];
    let out = compared(&[("acme/shop", entries)]);
    assert_eq!(found(&out), [(What::WrongMethod, "/api/orders")]);
    assert_eq!(out.differences[0].worked_out_from, None);
}

#[test]
fn when_most_calls_find_no_address_none_is_believed_and_none_vanishes() {
    let own = |address: &str| with(call("GET", address), "base", json!("same_origin"));
    let of = |misses: usize| {
        let mut entries = vec![route("GET", "/api/health"), own("/api/health")];
        entries.extend((0..misses).map(|i| own(&format!("/api/x{i}"))));
        compared(&[("acme/shop", entries)])
    };
    let out = of(3);
    assert_eq!(found(&out), []);
    assert_eq!(why(&out), [reasons::MOST_FIND_NOTHING; 4]);
    // Three calls are too few to say so.
    assert_eq!(found(&of(2)).len(), 2);
}

#[test]
fn an_address_another_server_has_is_not_missing() {
    let own = |address: &str| with(call("GET", address), "base", json!("same_origin"));
    let web = vec![route("GET", "/api/health"), own("/api/orders")];
    let out = compared(&[("acme/web", web), ("acme/api", shop().1)]);
    assert_eq!(why(&out), [reasons::AT_ANOTHER_SERVER]);
}

#[test]
fn a_server_with_a_gap_has_no_missing_address_and_no_wrong_method() {
    let (mut calls, routes) = shop();
    calls.push(call("GET", "/api/nothing"));
    calls.push(call("DELETE", "/api/orders"));
    let out = compared_with_gaps(&[("acme/web", calls), ("acme/api", routes)], &["acme/api"]);
    assert_eq!(found(&out), []);
    assert_eq!(why(&out), [servers::NO_WHOLE_LIST; 2]);
    assert_eq!(out.compared, 4);
}

#[test]
fn a_call_that_leaves_the_app_is_counted_apart() {
    let away = with(
        call("GET", "/v1/rates"),
        "base",
        json!({ "host": "https://api.example.com" }),
    );
    let out = compared(&[("acme/web", vec![away])]);
    assert_eq!((out.outside, out.compared), (1, 0));
    assert_eq!(why(&out), Vec::<&str>::new());
}

#[test]
fn what_the_code_does_not_show_is_not_compared() {
    let hidden = json!({ "not_shown": "a helper chooses it" });
    let out = shop_with(vec![
        with(call("GET", "/api/orders"), "method", hidden.clone()),
        with(call("GET", "/api/orders"), "address", hidden.clone()),
        with(call("GET", "/api/orders"), "base", hidden),
        call("GET", "/{}"),
        call("DELETE", "/api/{}"),
    ]);
    assert_eq!(found(&out), []);
    assert_eq!(
        why(&out),
        [
            reasons::METHOD_AT_RUN_TIME,
            reasons::ADDRESS_AT_RUN_TIME,
            reasons::BASE_AT_RUN_TIME,
            reasons::ADDRESS_AT_RUN_TIME,
            reasons::PARTLY_AT_RUN_TIME,
        ]
    );
    let alone = compared(&[("acme/web", vec![call("GET", "/api/orders")])]);
    assert_eq!(why(&alone), [reasons::NO_SERVER]);
}

#[test]
fn an_address_that_answers_everything_below_it_hides_what_is_missing() {
    let (mut calls, mut routes) = shop();
    calls.push(call("GET", "/api/files/a/b"));
    calls.push(call("POST", "/api/files/a/b"));
    routes.push(route("GET", "/api/files/{*}"));
    let out = compared(&[("acme/web", calls), ("acme/api", routes)]);
    assert_eq!(found(&out), []);
    assert_eq!(why(&out), [reasons::CATCH_ALL]);
    assert_eq!(out.fields_compared, 4);
    assert_eq!(out.fields_not_compared[0].reason, reasons::CATCH_ALL);
}

#[test]
fn an_address_that_takes_every_method_and_the_browsers_own_methods_are_never_wrong() {
    let (mut calls, mut routes) = shop();
    routes.push(route("*", "/api/hook"));
    for (method, address) in [
        ("PATCH", "/api/hook"),
        ("HEAD", "/api/orders"),
        ("OPTIONS", "/api/orders"),
    ] {
        calls.push(call(method, address));
    }
    let out = compared(&[("acme/web", calls), ("acme/api", routes)]);
    assert_eq!(found(&out), []);
    assert_eq!(out.compared, 7);
}

#[test]
fn a_name_the_server_needs_and_the_app_leaves_out_is_named() {
    let (mut calls, mut routes) = shop();
    let names = |names: &[&str], all| json!({ "names": names, "all": all });
    routes.push(with(
        route("POST", "/api/invites"),
        "needs",
        names(&["email", "role"], false),
    ));
    calls.push(with(
        call("POST", "/api/invites"),
        "sends",
        names(&["email"], true),
    ));
    let out = compared(&[("acme/web", calls), ("acme/api", routes)]);
    assert_eq!(found(&out), [(What::NotSent, "/api/invites")]);
    assert_eq!(out.differences[0].names, ["role"]);
    assert_eq!(out.fields_compared, 4, "the server may need more");
    assert_eq!(out.fields_not_compared[0].count, 1);
}
