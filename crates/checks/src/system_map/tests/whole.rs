//! The map as a whole: the sample shop, the order, secrets, languages that are not read and the
//! limits.

use camerata_api_types::system_map::{MapFault, NotDeterminedReason, PartKind, SystemMap};

use super::super::build::{Builder, Gap};
use super::super::limits::{MAX_GAPS, MAX_NAME_CHARS, MAX_PARTS};
use super::super::system_map;
use super::{counted, gaps, map_of, named, owned, REPO};
use crate::arch_checker::RepoView;

const SHOP: &[(&str, &str)] = &[
    ("package.json", "{ \"dependencies\": { \"next\": \"15\" } }"),
    (
        "app/page.tsx",
        "export default function Home() { return null; }",
    ),
    (
        "app/checkout/page.tsx",
        "export default function Checkout() { return null; }",
    ),
    ("lib/pay.ts", "import Stripe from 'stripe';"),
    ("lib/mail.ts", "import { Resend } from 'resend';"),
    (
        "supabase/migrations/001.sql",
        "create table orders (id uuid);\ncreate table customers (id uuid);\n\
         insert into storage.buckets (id) values ('invoices');",
    ),
    (
        "vercel.json",
        "{ \"crons\": [{ \"path\": \"/api/cron/remind\" }] }",
    ),
];

#[test]
fn the_map_of_the_sample_shop_names_its_parts() {
    let map = map_of(SHOP);
    let names = |kind| -> Vec<String> {
        let of_kind = map.parts.iter().filter(|p| p.kind == kind);
        of_kind.map(|p| p.name.clone()).collect()
    };
    assert_eq!(names(PartKind::Screen), ["/", "/checkout"]);
    assert_eq!(names(PartKind::Store), ["customers", "orders"]);
    assert_eq!(names(PartKind::Bucket), ["invoices"]);
    assert_eq!(names(PartKind::Job), ["/api/cron/remind"]);
    assert_eq!(names(PartKind::OutsideService), ["Resend", "Stripe"]);
}

#[test]
fn the_same_code_gives_the_same_bytes_whatever_the_order_of_the_files() {
    let mut files = owned(SHOP);
    let bytes = |files: &[(String, String)]| serde_json::to_string(&counted(files).0).unwrap();
    let first = bytes(&files);
    for turn in 1..files.len() {
        files.rotate_left(turn);
        assert_eq!(bytes(&files), first);
    }
    files.reverse();
    assert_eq!(bytes(&files), first);
}

#[test]
fn an_empty_repository_gives_an_empty_map_and_not_an_error() {
    let map = map_of(&[]);
    let empty = SystemMap::new(vec![], vec![], vec![], vec![]).unwrap();
    assert_eq!(map, empty.looking_only_for(map.looked_for.clone()));
    assert!(map.parts.is_empty() && gaps(&map).is_empty());
    let blank = map_of(&[
        ("README.md", ""),
        ("a.ts", ""),
        ("b.sql", ""),
        ("package.json", ""),
    ]);
    assert!(blank.parts.is_empty() && gaps(&blank).is_empty());
}

#[test]
fn two_repositories_are_one_map_and_keep_their_parts_apart() {
    let one = owned(&[("lib/pay.ts", "import Stripe from 'stripe';")]);
    let views = [("acme/shop", &one), ("acme/api", &one)].map(|(spec, files)| RepoView {
        spec,
        files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    });
    let map = system_map(&views).unwrap();
    assert_eq!(map.services.len(), 2);
    let of: Vec<&str> = map.parts.iter().map(|p| p.repository.as_str()).collect();
    assert_eq!(of, ["acme/api", "acme/shop"]);
    let twice = [("acme/shop", &one), ("acme/shop", &one)].map(|(spec, files)| RepoView {
        spec,
        files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    });
    assert!(matches!(system_map(&twice), Err(MapFault::ServiceTwice(_))));
}

#[test]
fn languages_and_files_that_are_not_read_are_counted_with_the_first_place() {
    let deep = format!("const a = {}{};", "[".repeat(3_000), "]".repeat(3_000));
    let map = map_of(&[
        ("api/main.go", "package main"),
        ("api/a.go", "package main"),
        ("web/App.vue", "<template/>"),
        ("core/lib.rs", "fn main() {}"),
        ("web/deep.ts", &deep),
        ("vendor/x/a.go", "package x"),
    ]);
    assert_eq!(
        gaps(&map),
        [
            "language_not_read - Go @ api/a.go:1 x2",
            "language_not_read - Rust @ core/lib.rs:1 x1",
            "language_not_read - Vue @ web/App.vue:1 x1",
            "file_not_read - - @ web/deep.ts:1 x1",
        ]
    );
}

#[test]
fn a_secret_never_enters_the_map() {
    // Built here, so no secret-shaped text stands in the repository.
    let key = format!("sk_live_{}", "4eC39HqLyjWDarjtT1zdp7dc");
    let cron = format!("{{ \"crons\": [{{ \"path\": \"/api/cron?key={key}\" }}] }}");
    let sql = format!("insert into storage.buckets (id) values ('{key}');");
    let files = owned(&[("vercel.json", &cron), ("supabase/migrations/1.sql", &sql)]);
    let map = counted(&files).0;
    let saved = serde_json::to_string(&map).unwrap();
    assert!(!saved.contains(&key) && !saved.contains("4eC3") && !saved.contains("p7dc"));
    // The parts are there and say that something was left out.
    assert_eq!(named(&map, PartKind::Job).len(), 1);
    assert_eq!(named(&map, PartKind::Bucket).len(), 1);
    assert_eq!(
        gaps(&map),
        [
            "secret_left_out job - @ vercel.json:1 x1",
            "secret_left_out bucket - @ supabase/migrations/1.sql:1 x1",
        ]
    );
}

#[test]
fn a_very_long_name_is_cut_and_two_that_start_alike_stay_two() {
    let long = "a".repeat(5_000);
    let sql = format!("create table {long}b (id int); create table {long}c (id int);");
    let files = owned(&[("db/1.sql", &sql)]);
    let map = counted(&files).0;
    assert_eq!(map.parts.len(), 2);
    assert!(map
        .parts
        .iter()
        .all(|p| p.name.chars().count() == MAX_NAME_CHARS));
}

#[test]
fn names_in_other_scripts_are_kept() {
    let map = map_of(&[(
        "db/1.sql",
        "create table \"注文\" (id int); create table \"заказы\" (id int);",
    )]);
    let names: Vec<&str> = map.parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["заказы", "注文"]);
}

#[test]
fn a_file_name_that_no_saved_path_may_hold_is_counted_and_stops_nothing() {
    let map = map_of(&[
        ("lib\\pay.ts", "import Stripe from 'stripe';"),
        ("a.ts", "import 'resend';"),
    ]);
    assert_eq!(named(&map, PartKind::OutsideService), ["Resend @ a.ts:1"]);
    assert_eq!(gaps(&map), ["file_not_read - - @ - x1"]);
}

#[test]
fn what_lies_past_a_limit_is_counted() {
    let tables: String = (0..MAX_PARTS + 7)
        .map(|i| format!("create table t{i} (id int);\n"))
        .collect();
    let map = counted(&owned(&[("db/1.sql", &tables)])).0;
    assert_eq!(map.parts.len(), MAX_PARTS);
    assert_eq!(gaps(&map), ["limit_reached - - @ - x7"]);
}

#[test]
fn more_things_that_are_not_shown_than_the_limit_are_counted_in_one_entry() {
    let mut map = Builder::new(REPO);
    for i in 0..MAX_GAPS + 3 {
        let subject = format!("s{i}");
        for _ in 0..2 {
            map.gap(Gap {
                subject: Some(&subject),
                ..Gap::new(NotDeterminedReason::FrameworkNotRead)
            });
        }
    }
    let found = map.finish().not_determined;
    assert_eq!(found.len(), MAX_GAPS + 1);
    // Every sighting is in the total: two for each kept entry and all six past the limit.
    let total: usize = found.iter().map(|n| n.count as usize).sum();
    assert_eq!(total, 2 * (MAX_GAPS + 3));
    assert_eq!(found[MAX_GAPS].reason, NotDeterminedReason::LimitReached);
}

/// `files` files of one kind of app: pages, tables, imports and other languages.
fn big(files: usize) -> Vec<(String, String)> {
    let mut out = owned(&[("package.json", "{ \"dependencies\": { \"next\": \"15\" } }")]);
    for i in 0..files / 4 {
        out.push((
            format!("app/p{i}/page.tsx"),
            "import Stripe from 'stripe';".into(),
        ));
        out.push((
            format!("lib/m{i}.ts"),
            "import { Resend } from 'resend';".into(),
        ));
        out.push((
            format!("db/{i:05}.sql"),
            format!("create table t{i} (id int);"),
        ));
        out.push((format!("go/f{i}.go"), "package a".into()));
    }
    out
}

#[test]
fn the_work_grows_with_the_code_and_not_faster_up_to_20_000_files() {
    let (small, few) = counted(&big(2_000));
    let (large, many) = counted(&big(20_000));
    assert_eq!(small.parts.len(), 1_002);
    assert_eq!(large.parts.len(), 10_002);
    // Ten times the files, ten times the steps.
    assert!(many.0 <= few.0 * 10 + 100, "{few:?} {many:?}");
    assert!(many.0 <= 20_001 * 12, "{many:?}");
}

#[test]
fn hostile_sql_and_settings_end_and_give_no_false_part() {
    let open = "(".repeat(50_000);
    let quotes = "'".repeat(50_001);
    let map = map_of(&[
        ("db/1.sql", &format!("insert into storage.buckets {open}")),
        ("db/2.sql", &format!("select cron.schedule({quotes}")),
        ("db/3.sql", "insert into storage.buckets (id) values ("),
        ("db/4.sql", "select cron.schedule"),
        (
            "supabase/config.toml",
            &format!("a = {}", "[".repeat(5_000)),
        ),
        ("x.prisma", "model\nmodel {\n@@map(\"\n}"),
    ]);
    assert_eq!(named(&map, PartKind::Bucket), Vec::<String>::new());
    assert_eq!(map.services.len(), 1);
}
