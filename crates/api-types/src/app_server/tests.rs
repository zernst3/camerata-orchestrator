use super::*;
use serde_json::{json, Value};

fn call() -> Value {
    json!({
        "kind": "call", "method": "PATCH", "address": "/api/tickets/{}",
        "base": {"setting": "API_URL"},
        "path": "src/api/tickets.ts", "line": 49, "end_line": 52,
        "sends": {"names": ["status"], "all": false},
        "reads": {"not_shown": "the answer is passed on"},
    })
}

fn route() -> Value {
    json!({
        "kind": "route", "method": {"not_shown": "chosen in a loop"}, "address": "/{}",
        "on": "router", "path": "src/routes/tickets.js", "line": 8, "end_line": 20,
        "needs": {"names": [], "all": true}, "gives": {"names": ["ticket.id"], "all": true},
    })
}

fn mount() -> Value {
    json!({
        "kind": "mount", "address": "/api/tickets", "file": "src/routes/tickets.js",
        "on": "server", "path": "src/server.js", "line": 30, "end_line": 30,
    })
}

fn rewrite() -> Value {
    json!({
        "kind": "rewrite", "address": "/backend/{*}", "base": {"setting": "API_URL"},
        "to": "/api/{*}", "path": "vite.config.ts", "line": 8, "end_line": 9,
    })
}

fn saved(block: Value) -> AppServer {
    serde_json::from_value(json!({ "repos": { "acme/web": block } })).unwrap()
}

#[test]
fn every_kind_of_entry_is_saved_and_read_back_as_written() {
    let block = json!({
        "format": 1, "commit": "abc", "entries": [call(), route(), mount(), rewrite()],
        "thrown_out": [{"kind": "route", "reason": "the line is not in the file", "count": 2}],
        "gaps": [{"part": "p1", "reason": "it gave no list"}],
    });
    let read = saved(block.clone());
    let lists = read.repos["acme/web"].read().expect("a known format");
    assert_eq!(
        lists.entries.iter().map(Entry::kind).collect::<Vec<_>>(),
        ["call", "route", "mount", "rewrite"]
    );
    assert_eq!(
        serde_json::to_value(&read).unwrap()["repos"]["acme/web"],
        block
    );
}

#[test]
fn every_base_has_its_own_word() {
    for (base, wire) in [
        (Base::SameOrigin, json!("same_origin")),
        (
            Base::Setting("API_URL".into()),
            json!({"setting": "API_URL"}),
        ),
        (
            Base::Host("https://a.example".into()),
            json!({"host": "https://a.example"}),
        ),
        (
            Base::NotShown("built at run time".into()),
            json!({"not_shown": "built at run time"}),
        ),
    ] {
        assert_eq!(serde_json::to_value(&base).unwrap(), wire);
        assert_eq!(serde_json::from_value::<Base>(wire).unwrap(), base);
    }
}

#[test]
fn a_missing_key_is_never_read_as_none() {
    for (entry, keys) in [
        (
            call(),
            vec![
                "method", "address", "base", "path", "line", "end_line", "sends", "reads",
            ],
        ),
        (
            route(),
            vec!["method", "address", "on", "path", "line", "needs", "gives"],
        ),
        (mount(), vec!["address", "file", "on", "path", "line"]),
        (rewrite(), vec!["address", "base", "to", "path", "line"]),
    ] {
        for key in keys {
            let mut without = entry.clone();
            without.as_object_mut().unwrap().remove(key);
            assert!(
                serde_json::from_value::<Entry>(without).is_err(),
                "{} without {key}",
                entry["kind"]
            );
        }
    }
}

#[test]
fn a_newer_format_is_kept_as_it_was_and_says_so() {
    let block = json!({ "format": 2, "lines": [{"kind": "stream"}] });
    let read = saved(block.clone());
    let kept = &read.repos["acme/web"];
    assert!(kept.read().is_none());
    assert_eq!(
        kept.problem(),
        Some("the list was saved by a newer version of Camerata")
    );
    assert_eq!(
        serde_json::to_value(&read).unwrap()["repos"]["acme/web"],
        block
    );
}

#[test]
fn a_block_that_cannot_be_read_never_reads_as_an_empty_list() {
    for block in [
        json!({ "format": 1, "entries": [{"kind": "stream"}] }),
        json!({ "entries": [] }),
        json!("broken"),
    ] {
        let read = saved(block.clone());
        let kept = &read.repos["acme/web"];
        assert!(kept.read().is_none(), "{block}");
        assert_eq!(
            kept.problem(),
            Some("the saved list cannot be read"),
            "{block}"
        );
    }
}

#[test]
fn the_comparison_loads_as_it_was_saved_and_an_unread_one_is_no_result() {
    let place = json!({ "path": "src/api.ts", "line": 3, "end_line": 4 });
    let with = |more: Value| {
        let mut all = place.as_object().unwrap().clone();
        all.extend(more.as_object().unwrap().clone());
        Value::Object(all)
    };
    let comparison = json!({
        "format": 1, "calls": 3, "compared": 1, "outside": 1,
        "not_compared": [with(json!({ "repo": "acme/web", "reason": "no server" }))],
        "fields_compared": 0,
        "fields_not_compared": [
            with(json!({ "repo": "acme/web", "reason": "a list is not shown" })),
        ],
        "differences": [with(json!({
            "what": "wrong_method", "repo": "acme/web", "method": "PATCH", "address": "/orders/{}",
            "server": "acme/api", "names": ["PUT"], "worked_out_from": 4,
            "compared_with": with(json!({ "method": "PUT", "address": "/orders/{}" })),
        }))],
    });
    let block = json!({ "repos": {}, "comparison": comparison });
    let read: AppServer = serde_json::from_value(block.clone()).unwrap();
    let done = read.comparison.as_ref().unwrap().read().unwrap();
    assert_eq!(done.differences[0].what, What::WrongMethod);
    assert_eq!(serde_json::to_value(&read).unwrap(), block);

    // Lists that were never compared say nothing about a comparison.
    let without: AppServer = serde_json::from_value(json!({ "repos": {} })).unwrap();
    assert_eq!(without.comparison, None);
    assert_eq!(
        serde_json::to_value(&without).unwrap(),
        json!({ "repos": {} })
    );

    let newer = json!({ "repos": {}, "comparison": { "format": 2, "calls": 9 } });
    let read: AppServer = serde_json::from_value(newer.clone()).unwrap();
    assert!(read.comparison.as_ref().unwrap().read().is_none());
    assert_eq!(serde_json::to_value(&read).unwrap(), newer);
}
