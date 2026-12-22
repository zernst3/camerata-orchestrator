//! What may change in an app without changing the id of a part, on whole planted apps. The rule
//! itself is tested beside the type.

use std::collections::BTreeMap;

use camerata_api_types::system_map::{NotDeterminedReason, PartKind, SystemMap};

use super::*;

const WEB: &[(&str, &str)] = &[
    (
        "web/package.json",
        r#"{ "name": "web", "dependencies": { "next": "15" } }"#,
    ),
    ("web/app/page.tsx", "export default () => null"),
    ("web/lib/pay.ts", "import Stripe from 'stripe';"),
    (
        "supabase/migrations/1_a.sql",
        "create table orders (id int);\n\
         insert into storage.buckets (id) values ('receipts');\n\
         select cron.schedule('nightly', '0 3 * * *', 'select 1');",
    ),
];

const API: &[(&str, &str)] = &[
    (
        "api/package.json",
        r#"{ "name": "api", "dependencies": { "express": "5" } }"#,
    ),
    ("api/src/pay.ts", "import Stripe from 'stripe';"),
];

fn with(more: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut files = owned(WEB);
    files.extend(owned(more));
    files
}

/// The id of each part by its kind and name.
fn ids(files: &[(String, String)]) -> BTreeMap<String, String> {
    let map = counted(files).0;
    let of = |p: &Part| (format!("{} {}", p.kind, p.name), p.id.to_string());
    map.parts.iter().map(of).collect()
}

fn places(map: &SystemMap, name: &str) -> Vec<Vec<String>> {
    let of_name = map.parts.iter().filter(|p| p.name == name);
    of_name
        .map(|p| {
            let all = std::iter::once(&p.at).chain(&p.also_at);
            all.map(|at| format!("{}:{}", at.path, at.line)).collect()
        })
        .collect()
}

#[test]
fn a_second_service_changes_no_id_and_only_who_owns_the_parts() {
    let before = ids(&with(&[]));
    assert_eq!(before.len(), 5, "{before:?}");
    assert_eq!(ids(&with(API)), before);
    let owner = |files: &[(String, String)], name| {
        let map = counted(files).0;
        let part = map.parts.iter().find(|p| p.name == name).cloned();
        part.expect("it is in the map").service.is_some()
    };
    for name in ["orders", "receipts", "nightly", "Stripe"] {
        assert!(owner(&with(&[]), name), "{name}");
        assert!(!owner(&with(API), name), "{name}");
    }
}

#[test]
fn another_file_line_or_order_changes_no_id() {
    let before = ids(&with(&[]));
    let mut files = with(&[]);
    files[2].0 = "web/server/billing/stripe.ts".into();
    files[3].0 = "supabase/migrations/20250101_start.sql".into();
    files[3].1.insert_str(0, "\n\n");
    assert_eq!(ids(&files), before);
    files.reverse();
    assert_eq!(ids(&files), before);
}

#[test]
fn tables_of_one_name_in_two_systems_are_two() {
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "next": "15" } }"#),
        ("supabase/migrations/1.sql", "create table events (id int);"),
        (
            "analytics/1.sql",
            "create table events (id UInt64) engine = MergeTree() order by id;",
        ),
        // Says it by its folder only.
        ("db/clickhouse/2.sql", "create table visits (id UInt64);"),
    ]);
    let events = map.parts.iter().filter(|p| p.name == "events");
    let mut systems: Vec<_> = events.filter_map(|p| p.system.as_deref()).collect();
    systems.sort_unstable();
    assert_eq!(systems, ["ClickHouse", "Supabase"]);
    let visits = map.parts.iter().find(|p| p.name == "visits");
    assert_eq!(visits.and_then(|p| p.system.as_deref()), Some("ClickHouse"));
}

#[test]
fn a_table_that_two_schemas_of_one_package_name_is_one_with_both_places() {
    let schema =
        "datasource db {\n  provider = \"postgresql\"\n}\nmodel orders {\n  id Int @id\n}\n";
    let mut files = vec![
        ("package.json", r#"{ "dependencies": { "next": "15" } }"#),
        ("prisma/schema.prisma", schema),
        ("supabase/migrations/1.sql", "create table orders (id int);"),
    ];
    for _ in 0..files.len() {
        files.rotate_left(1);
        let map = map_of(&files);
        assert_eq!(
            places(&map, "orders"),
            [["prisma/schema.prisma:4", "supabase/migrations/1.sql:1"]]
        );
        let orders = map.parts.iter().find(|p| p.name == "orders");
        assert_eq!(
            orders.and_then(|p| p.system.as_deref()),
            Some("Supabase"),
            "Supabase is the Postgres that the schema speaks of"
        );
    }
}

#[test]
fn a_place_that_only_uses_an_outside_service_is_not_named_as_a_second_one() {
    let files = with(API);
    let map = counted(&files).0;
    assert_eq!(places(&map, "Stripe"), [["api/src/pay.ts:1"]]);
}

#[test]
fn the_map_says_which_kinds_nobody_looked_for() {
    let map = counted(&with(&[])).0;
    let entries = map.not_determined.iter();
    let kinds: Vec<_> = entries
        .filter(|n| n.reason == NotDeterminedReason::NotLookedFor)
        .filter_map(|n| n.part_kind.clone())
        .collect();
    assert_eq!(kinds, [PartKind::Endpoint, PartKind::Message]);
    assert!(map.looked_for.links.is_empty());
}
