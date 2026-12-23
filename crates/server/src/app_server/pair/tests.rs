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
    let wrong = |n: usize| {
        (0..n)
            .map(|i| call("GET", &format!("/api/x{i}/a")))
            .collect()
    };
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
        entries.extend((0..misses).map(|i| own(&format!("/api/health/x{i}"))));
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
    assert_eq!(out.compared, 6);
    assert_eq!(why(&out), [reasons::ANSWERED_BY_ITSELF]);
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
    assert_eq!(out.fields_not_compared.len(), 1);
}

// ── Nothing is lost and nothing is missing without proof ───────────────────────────────────

fn own(method: &str, address: &str) -> Value {
    with(call(method, address), "base", json!("same_origin"))
}

fn at_host(address: &str) -> Value {
    with(
        call("GET", address),
        "base",
        json!({ "host": "https://api.acme.example.com" }),
    )
}

fn rewrite(address: Value, base: Value, to: Value) -> Value {
    json!({
        "kind": "rewrite", "address": address, "base": base, "to": to,
        "path": "vite.config.ts", "line": 1, "end_line": 1,
    })
}

#[test]
fn a_method_only_a_longer_address_takes_never_ends_as_compared() {
    let entries = vec![
        route("GET", "/api/members/{}"),
        route("DELETE", "/api/members/{}/roles/{}"),
        own("DELETE", "/api/members/{}"),
    ];
    let out = compared(&[("acme/shop", entries)]);
    assert_eq!((out.compared, found(&out)), (0, vec![]));
    assert_eq!(why(&out), [reasons::PARTLY_AT_RUN_TIME]);

    let entries = vec![
        route("GET", "/api/members"),
        own("OPTIONS", "/api/members"),
        own("HEAD", "/api/members"),
    ];
    let out = compared(&[("acme/shop", entries)]);
    assert_eq!(why(&out), [reasons::ANSWERED_BY_ITSELF]);
    assert_eq!(out.compared, 1, "a GET address answers HEAD");
}

#[test]
fn an_address_in_a_part_the_server_does_not_own_is_not_missing() {
    for (address, reason) in [
        ("/data/countries.json", reasons::NAMES_A_FILE),
        ("/api/export-{}.csv", reasons::NAMES_A_FILE),
        ("/backend/invoices", reasons::NOT_ITS_PART),
        ("/{}/invoices", reasons::NOT_ITS_PART),
    ] {
        let out = compared(&[(
            "acme/shop",
            vec![route("GET", "/api/orders"), own("GET", address)],
        )]);
        assert_eq!(found(&out), [], "{address}");
        assert_eq!(why(&out), [reason], "{address}");
    }
    // A version is no file ending.
    let out = compared(&[(
        "acme/shop",
        vec![
            route("GET", "/api/orders"),
            own("GET", "/api/orders/{}/v1.2"),
        ],
    )]);
    assert_eq!(found(&out), [(What::MissingAddress, "/api/orders/{}/v1.2")]);
}

/// `/api` is where a proxy outside the code often sends to another server.
#[test]
fn a_word_every_server_has_does_not_make_the_apps_own_server_the_owner() {
    for (has, calls) in [
        ("/api/health", "/api/orders"),
        ("/api/v1/health", "/api/v1/orders"),
        ("/v2/health", "/v2/orders"),
    ] {
        let entries = vec![route("GET", has), own("GET", has), own("GET", calls)];
        let out = compared(&[("acme/web", entries)]);
        assert_eq!(found(&out), [], "{calls}");
        assert_eq!(why(&out), [reasons::NOT_ITS_PART], "{calls}");
    }
    // The other calls show that the app reaches its own server there: a doubt is left.
    let mut entries = shop().1;
    for address in [
        "/api/orders",
        "/api/customers",
        "/api/invoices",
        "/api/nothing",
    ] {
        entries.push(own("GET", address));
    }
    let out = compared(&[("acme/web", entries)]);
    assert_eq!(found(&out), [(What::MissingAddress, "/api/nothing")]);
    assert_eq!(out.differences[0].worked_out_from, Some(3));
    // A word of its own says it for certain.
    let entries = vec![
        route("GET", "/api/orders"),
        own("GET", "/api/orders"),
        own("GET", "/api/orders/{}/close"),
    ];
    let out = compared(&[("acme/web", entries)]);
    assert_eq!(
        found(&out),
        [(What::MissingAddress, "/api/orders/{}/close")]
    );
    assert_eq!(out.differences[0].worked_out_from, None);
}

#[test]
fn files_beside_the_app_do_not_stop_the_comparison() {
    let mut entries = vec![route("GET", "/api/orders"), own("GET", "/api/orders")];
    entries.extend((0..4).map(|n| own("GET", &format!("/data/{n}.json"))));
    let out = compared(&[("acme/shop", entries)]);
    assert_eq!(out.compared, 1);
    assert_eq!(why(&out), [reasons::NAMES_A_FILE; 4]);
}

#[test]
fn a_rewrite_says_where_a_call_goes() {
    // Handed on as it is: the calls show which server answers, as for a setting.
    let web = |to: &str, last: &str| {
        let mut entries = vec![rewrite(
            json!("/backend/{*}"),
            json!({ "host": "http://localhost:4000" }),
            json!(to),
        )];
        entries.extend(
            ["/orders", "/orders/{}", "/customers", "/invoices", last]
                .map(|a| own("GET", &format!("/backend{a}"))),
        );
        compared(&[("acme/web", entries), ("acme/api", shop().1)])
    };
    let out = web("/api/{*}", "/nothing");
    assert_eq!(found(&out), [(What::MissingAddress, "/backend/nothing")]);
    assert_eq!(out.compared, 5);
    assert_eq!(out.differences[0].worked_out_from, Some(4));
    // It leads outside, or nobody can say where.
    for (base, to, outside, reason) in [
        (
            json!({ "host": "https://api.example.com" }),
            json!("/{*}"),
            1,
            None,
        ),
        (
            json!({ "not_shown": "read from a file" }),
            json!("/{*}"),
            0,
            Some(reasons::BASE_AT_RUN_TIME),
        ),
        (
            json!({ "setting": "API_URL" }),
            json!({ "not_shown": "a function writes it" }),
            0,
            Some(reasons::REWRITTEN),
        ),
    ] {
        let web = vec![
            rewrite(json!("/backend/{*}"), base, to),
            own("GET", "/backend/orders"),
        ];
        let out = compared(&[("acme/web", web), ("acme/api", shop().1)]);
        assert_eq!(out.outside, outside);
        assert_eq!(why(&out), Vec::from_iter(reason));
    }
}

#[test]
fn a_rule_and_an_own_address_that_both_take_a_call_are_not_told_apart() {
    let rule = |host: &str| {
        rewrite(
            json!("/api/{*}"),
            json!({ "host": host }),
            json!("/api/{*}"),
        )
    };
    let calls = || {
        [
            "/api/orders",
            "/api/orders/{}",
            "/api/customers",
            "/api/invoices",
        ]
        .map(|a| own("GET", a))
    };
    // The rule leads to another server that knows the addresses as well.
    let mut web = vec![
        rule("http://localhost:4000"),
        route("PUT", "/api/orders/{}"),
        route("GET", "/api/auth/{*}"),
        own("GET", "/api/auth/session"),
    ];
    web.extend(calls());
    let out = compared(&[("acme/web", web.clone()), ("acme/api", shop().1)]);
    assert_eq!(found(&out), []);
    assert_eq!(why(&out), [reasons::RULE_OR_OWN, reasons::RULE_OR_OWN]);
    assert_eq!(out.compared, 3);
    // It leads outside.
    web[0] = rule("https://api.example.com");
    let out = compared(&[("acme/web", web)]);
    assert_eq!((out.compared, out.outside), (0, 3));
    assert_eq!(why(&out), [reasons::RULE_OR_OWN, reasons::RULE_OR_OWN]);
    // Both ways lead to the same address: a proxy to the server of the same repository.
    let mut shop = shop().1;
    shop.push(rule("http://localhost:4000"));
    shop.extend(calls());
    let out = compared(&[("acme/shop", shop)]);
    assert_eq!((out.compared, why(&out)), (4, vec![]));
}

#[test]
fn a_method_the_server_does_not_show_is_said() {
    let (calls, mut routes) = shop();
    routes[2] = with(
        routes[2].clone(),
        "method",
        json!({ "not_shown": "a view answers it" }),
    );
    let out = compared(&[("acme/web", calls), ("acme/api", routes)]);
    assert_eq!(found(&out), []);
    let open: Vec<&str> = out
        .fields_not_compared
        .iter()
        .map(|n| n.reason.as_str())
        .collect();
    assert_eq!(open, [reasons::METHOD_NOT_SHOWN]);
}

#[test]
fn a_rewrite_nobody_can_follow_leaves_no_address_missing() {
    let hidden = json!({ "not_shown": "a plugin adds them" });
    // Beside the app's own server: what is found is compared, what is not is left open.
    let shop_entries = vec![
        route("GET", "/api/orders"),
        own("GET", "/api/orders"),
        own("GET", "/api/nothing"),
        rewrite(hidden.clone(), json!("same_origin"), hidden),
    ];
    let out = compared(&[("acme/shop", shop_entries)]);
    assert_eq!((out.compared, found(&out)), (1, vec![]));
    assert_eq!(why(&out), [servers::RUN_TIME]);
    // On the server: an address it hands on is not missing there.
    let (calls, mut routes) = shop();
    let mut calls = calls;
    calls.push(call("GET", "/api/billing/plans"));
    routes.push(rewrite(
        json!("/api/billing/{*}"),
        json!({ "setting": "BILLING_URL" }),
        json!("/{*}"),
    ));
    let out = compared(&[("acme/web", calls), ("acme/api", routes)]);
    assert_eq!(found(&out), []);
    assert_eq!(why(&out), [reasons::REWRITTEN]);
}

#[test]
fn an_address_that_fits_under_another_beginning_is_not_missing() {
    // A helper adds /api to most calls, and one is written with it.
    let calls = ["/orders", "/customers", "/invoices", "/api/orders"]
        .map(|a| call("GET", a))
        .to_vec();
    let out = compared(&[("acme/web", calls), ("acme/api", shop().1)]);
    assert_eq!(found(&out), []);
    assert_eq!(why(&out), [reasons::OTHER_PREFIX]);
    // The app's own server, where the helper's /api was left out.
    let mut entries = shop().1;
    entries.push(own("GET", "/customers"));
    let out = compared(&[("acme/shop", entries)]);
    assert_eq!(found(&out), []);
}

#[test]
fn a_gap_anywhere_leaves_no_address_missing_and_no_method_wrong() {
    let (mut calls, routes) = shop();
    calls.push(call("GET", "/api/nothing"));
    calls.push(call("DELETE", "/api/orders"));
    let repos = [
        ("acme/web", calls),
        ("acme/api", routes),
        ("acme/jobs", vec![]),
    ];
    let out = compared_with_gaps(&repos, &["acme/jobs"]);
    assert_eq!(found(&out), []);
    assert_eq!(why(&out), [reasons::GAP_ELSEWHERE; 2]);
    assert_eq!(found(&compared(&repos)).len(), 2);
}

#[test]
fn a_method_another_server_takes_is_not_wrong() {
    let entries = vec![route("GET", "/api/orders"), own("DELETE", "/api/orders")];
    let other = |method| vec![route(method, "/api/orders")];
    let out = compared(&[
        ("acme/shop", entries.clone()),
        ("acme/api", other("DELETE")),
    ]);
    assert_eq!(found(&out), []);
    assert_eq!(why(&out), [reasons::AT_ANOTHER_SERVER]);
    let out = compared(&[("acme/shop", entries), ("acme/api", other("GET"))]);
    assert_eq!(found(&out), [(What::WrongMethod, "/api/orders")]);
}

#[test]
fn a_part_that_may_be_left_out_may_be_left_out_in_the_middle() {
    let entries = vec![
        route("GET", "/api/members/export"),
        own("GET", "/api/members/{?}/export"),
    ];
    let out = compared(&[("acme/shop", entries)]);
    assert_eq!((out.compared, found(&out)), (1, vec![]));
}

#[test]
fn a_hole_at_the_start_may_be_empty_behind_a_beginning_too() {
    let mut calls = ["/orders", "/orders/{}", "/customers", "/invoices"]
        .map(|a| call("GET", a))
        .to_vec();
    calls.push(call("GET", "/{}/orders"));
    let out = compared(&[("acme/web", calls), ("acme/api", shop().1)]);
    assert_eq!(found(&out), []);
    assert_eq!(why(&out), [reasons::PARTLY_AT_RUN_TIME]);
}

#[test]
fn the_word_api_alone_proves_no_server() {
    // Four different calls fit only because the server's address may begin with any word.
    let calls = ["/api/a", "/api/b", "/api/c", "/api/d", "/api/e/f"]
        .map(|a| call("GET", a))
        .to_vec();
    let routes = vec![route("GET", "/api/{}"), route("GET", "/api/v1/{}/x")];
    let out = compared(&[("acme/web", calls), ("acme/api", routes)]);
    assert_eq!(found(&out), []);
    assert_eq!(why(&out), [reasons::CALLS_DO_NOT_SHOW_IT; 5]);
}

#[test]
fn fields_are_not_compared_with_a_parameter_that_may_hide_an_unlisted_address() {
    let (mut calls, routes) = shop();
    calls.push(with(
        call("GET", "/api/orders/summary"),
        "reads",
        json!({ "names": ["total"], "all": true }),
    ));
    let repos = [("acme/web", calls), ("acme/api", routes)];
    let whole = compared(&repos);
    assert_eq!(found(&whole), [(What::NotGiven, "/api/orders/summary")]);
    let out = compared_with_gaps(&repos, &["acme/api"]);
    assert_eq!(found(&out), []);
    assert_eq!(out.fields_not_compared.len(), 1);
    assert_eq!(out.fields_not_compared[0].reason, servers::NO_WHOLE_LIST);
}

#[test]
fn a_full_address_of_an_inspected_server_is_inside() {
    let calls = |list: &[&str]| list.iter().map(|a| at_host(a)).collect::<Vec<_>>();
    let all = calls(&[
        "/api/orders",
        "/api/orders/{}",
        "/api/customers",
        "/api/invoices",
        "/api/nothing",
    ]);
    let out = compared(&[("acme/web", all), ("acme/api", shop().1)]);
    assert_eq!((out.outside, out.compared), (0, 5));
    assert_eq!(found(&out), [(What::MissingAddress, "/api/nothing")]);
    assert_eq!(out.differences[0].worked_out_from, Some(4));
    // Too few to say so: they are not silently outside.
    let two = calls(&["/api/orders", "/api/customers"]);
    let out = compared(&[("acme/web", two), ("acme/api", shop().1)]);
    assert_eq!(out.outside, 0);
    assert_eq!(why(&out), [reasons::HOST_UNCLEAR; 2]);
    // None fits: another company's.
    let away = calls(&["/v1/rates", "/v1/charges", "/v1/refunds", "/v1/payouts"]);
    let out = compared(&[("acme/web", away), ("acme/api", shop().1)]);
    assert_eq!(out.outside, 4);
}

#[test]
fn names_that_could_not_be_compared_are_listed_with_their_call() {
    let hidden = json!({ "not_shown": "a helper reads it" });
    let vague = with(
        with(call("GET", "/api/orders"), "sends", hidden.clone()),
        "reads",
        hidden,
    );
    let out = shop_with(vec![vague]);
    assert_eq!((out.compared, out.fields_compared), (5, 4));
    let [left] = &out.fields_not_compared[..] else {
        panic!("{:?}", out.fields_not_compared)
    };
    assert_eq!((left.repo.as_str(), left.place.line), ("acme/web", 5));
}
