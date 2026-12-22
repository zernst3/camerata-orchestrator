//! The map as a whole: the sample shop, the order, secrets, languages that are not read and the
//! limits.

use camerata_api_types::system_map::{
    MapFault, NotDetermined, NotDeterminedReason, PartKind, SystemMap,
};

use super::super::build::{Builder, Gap};
use super::super::limits::{MAX_GAPS, MAX_NAME_CHARS, MAX_PARTS};
use super::super::{join, read_repository, system_map, RepositoryMap};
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
    let views =
        [("acme/shop", &one), ("acme/api", &one)].map(|(spec, files)| RepoView { spec, files });
    let map = system_map(&views).unwrap();
    assert_eq!(map.services.len(), 2);
    let of: Vec<&str> = map.parts.iter().map(|p| p.repository.as_str()).collect();
    assert_eq!(of, ["acme/api", "acme/shop"]);
    let twice =
        [("acme/shop", &one), ("acme/shop", &one)].map(|(spec, files)| RepoView { spec, files });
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
            "no_code_for_target endpoint GET /api/cron @ vercel.json:1 x1",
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
    assert_eq!(
        gaps(&map),
        [
            "file_not_read - - @ - x1",
            "action_not_shown outside_service - @ a.ts:1 x1",
        ]
    );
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
                subject: Some(subject.as_str().into()),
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
    // Eleven steps a file for the parts and three for the connections.
    assert!(many.0 <= 20_001 * 15, "{many:?}");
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

/// `pages` pages that each show a part of their own and one they share, call an address and use a
/// table and a company through a helper.
fn linked_app(pages: usize) -> Vec<(String, String)> {
    let mut out = owned(&[
        (
            "package.json",
            r#"{ "dependencies": { "next": "15", "@supabase/supabase-js": "2" } }"#,
        ),
        ("app/layout.tsx", "import { Menu } from '../ui/menu';\nexport default function L() { return <Menu />; }"),
        ("ui/menu.tsx", "export function Menu() { fetch('/api/p0'); return null; }"),
        (
            "lib/db.ts",
            "import { createClient } from '@supabase/supabase-js';\nexport const db = createClient('u', 'k');",
        ),
    ]);
    for i in 0..pages {
        out.push((
            format!("app/p{i}/page.tsx"),
            format!("import {{ Box }} from '../../ui/b{i}';\nexport default function P() {{ return <Box />; }}"),
        ));
        out.push((
            format!("ui/b{i}.tsx"),
            format!("export function Box() {{ fetch('/api/p{i}'); return null; }}"),
        ));
        out.push((
            format!("app/api/p{i}/route.ts"),
            format!("import {{ load }} from '../../../lib/m{i}';\nexport async function GET() {{ await load(); }}"),
        ));
        out.push((
            format!("lib/m{i}.ts"),
            format!("import {{ db }} from './db';\nexport async function load() {{ await db.from('t{i}').select('id'); await fetch('https://c{i}.example'); }}"),
        ));
    }
    out
}

#[test]
fn the_work_for_the_connections_grows_with_the_code_and_not_faster_up_to_20_000_files() {
    let (small, few) = counted(&linked_app(499));
    let (large, many) = counted(&linked_app(4_990));
    // Each page calls its own address and the one of the menu. Each address has two uses.
    assert_eq!(small.links.len(), 499 * 4 - 1);
    assert_eq!(large.links.len(), 4_990 * 4 - 1);
    assert_eq!(gaps(&large), [""; 0]);
    assert!(many.0 <= few.0 * 10 + 1_000, "{few:?} {many:?}");
    assert!(many.0 <= 20_004 * 40, "{many:?}");
}

#[test]
fn connections_are_the_same_bytes_whatever_the_order_of_the_files() {
    let mut files = linked_app(4);
    // A table that one file reads through a library that does not name its system.
    files.push((
        "app/api/raw/route.ts".into(),
        "import { Pool } from 'pg';\nconst pool = new Pool();\n\
         export async function GET() { await pool.query('select * from t1, t9'); }"
            .into(),
    ));
    let bytes = |files: &[(String, String)]| serde_json::to_string(&counted(files).0).unwrap();
    let first = bytes(&files);
    for _ in 0..files.len() {
        files.rotate_left(1);
        assert_eq!(bytes(&files), first);
    }
    files.reverse();
    assert_eq!(bytes(&files), first);
}

#[test]
fn a_part_whose_code_is_not_followed_to_its_end_is_said() {
    let files = linked_app(6);
    let repository = [RepoView {
        spec: REPO,
        files: &files,
    }];
    let (map, _) = crate::system_map::counted(&repository, 10).unwrap();
    let limit = |n: &&NotDetermined| n.reason == NotDeterminedReason::LimitReached;
    let cut: Vec<_> = map.not_determined.iter().filter(limit).collect();
    assert!(!cut.is_empty());
    assert!(cut.iter().all(|n| n.part.is_some()));
    // What it did not get to is not said to be used by nobody.
    let nobody = |n: &&NotDetermined| n.reason == NotDeterminedReason::CallerNotShown;
    assert_eq!(map.not_determined.iter().find(nobody), None);
}

#[test]
fn code_that_multiplies_ends() {
    // Each function gives back one of two others, 60 deep.
    let tower: String = (0..60)
        .map(|i| {
            format!(
                "function f{i}(a) {{ if (a) return f{}(a); return f{}(!a); }}\n",
                i + 1,
                i + 1
            )
        })
        .collect();
    let app = format!("{tower}export function GET() {{ f0(1).from('orders').select('id'); f0(2).query('select 1'); }}");
    // Every function calls every other one.
    let all: String = (0..150).map(|i| format!("g{i}(); ")).collect();
    let mesh: String = (0..150)
        .map(|i| format!("function g{i}() {{ {all} }}\n"))
        .collect();
    let mesh = format!("{mesh}export function GET() {{ g0(); fetch('https://a.example'); }}");
    let tags: String = (0..5_000).map(|i| format!("($a{i}$ ")).collect();
    let (map, work) = counted(&owned(&[
        (
            "package.json",
            r#"{ "dependencies": { "next": "15", "@supabase/ssr": "1" } }"#,
        ),
        ("app/api/a/route.ts", &app),
        ("app/api/b/route.ts", &mesh),
        ("db/1.sql", &format!("select cron.schedule {tags}")),
    ]));
    assert_eq!(named(&map, PartKind::Endpoint).len(), 2);
    assert!(work.0 < 200_000, "22,650 calls: {work:?}");
}

#[test]
fn repositories_read_one_by_one_give_the_map_of_all_together() {
    let (one, two) = (linked_app(3), linked_app(2));
    let view = |spec, files| RepoView { spec, files };
    let all = system_map(&[view("acme/shop", &one), view("acme/mail", &two)]).unwrap();
    let mail = read_repository(&view("acme/mail", &two), &[]);
    let shop = read_repository(&view("acme/shop", &one), &[]);
    let apart = join(vec![mail, shop]).unwrap();
    assert_eq!(
        serde_json::to_string(&apart).unwrap(),
        serde_json::to_string(&all).unwrap()
    );
}

#[test]
fn a_repository_that_is_not_read_is_said() {
    let map = join(vec![RepositoryMap::not_read("acme/mail")]).unwrap();
    assert_eq!(gaps(&map), ["file_not_read - - @ - x1"]);
    assert_eq!(map.not_determined[0].repository, "acme/mail");
}

#[test]
fn files_that_the_inspection_leaves_out_are_said_when_they_may_hold_a_part() {
    let left: Vec<String> = [
        "app/api/big/route.ts",
        "db/huge.sql",
        "lib\\odd.ts",
        "prisma/schema.prisma",
        "web/App.vue",
        // These hold no part of the app.
        "README.md",
        "logo.svg",
        "node_modules/x/index.js",
        "tests/a.test.ts",
    ]
    .map(String::from)
    .to_vec();
    let files = owned(&[
        ("package.json", r#"{ "dependencies": { "next": "15" } }"#),
        (
            "app/page.tsx",
            "export default function P() { fetch('/api/big'); return null; }",
        ),
    ]);
    let view = RepoView {
        spec: REPO,
        files: &files,
    };
    let map = join(vec![read_repository(&view, &left)]).unwrap();
    assert_eq!(
        gaps(&map),
        [
            "action_not_shown endpoint /api/big @ app/api/big/route.ts:1 x1",
            "language_not_read - Vue @ web/App.vue:1 x1",
            "file_not_read - - @ app/api/big/route.ts:1 x4",
        ]
    );
    // The address is there by the place of its file, and the page is linked to it.
    assert_eq!(
        named(&map, PartKind::Endpoint),
        ["/api/big @ app/api/big/route.ts:1"]
    );
    assert_eq!(map.links.len(), 1);
}
