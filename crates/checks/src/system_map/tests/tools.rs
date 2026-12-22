//! The tools of migrations: one planted history for each row of the table, with the half that takes
//! back as the tool writes it and with files in the order of the tool.

use camerata_api_types::system_map::PartKind;

use super::super::tools::TOOLS;
use super::*;

/// The first file makes `orders` and `carts`, the second makes `tags` and calls `carts` `baskets` and
/// the tenth drops `orders` and `tags`. Run in that order, `baskets` is left. A tool that sorts by
/// text runs the tenth before the first two and all three stay. With the tenth between them `orders`
/// is gone and `tags` stays, which is wrong for every tool.
const MADE: &str = "create table orders (id int);\ncreate table carts (id int);\n";
const NAMED: &str = "alter table carts rename to baskets;\ncreate table tags (id int);\n";
const DROPPED: &str = "drop table if exists orders;\ndrop table if exists tags;\n";
/// What the half that takes back holds: nobody may run it.
const TAKEN: &str = "drop table if exists carts;\ndrop table if exists baskets;\ndrop table if exists orders;\ncreate table ghosts (id int);\n";

fn stores(files: &[(&str, String)]) -> (Vec<String>, Vec<String>) {
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
    let map = map_of(&files);
    let of_kind = map.parts.iter().filter(|p| p.kind == PartKind::Store);
    let names = of_kind.map(|p| p.name.clone()).collect();
    // The client of a database in a package file, and code of a language that is not read, are said
    // on their own.
    let other = |g: &String| g.contains("package.json") || g.starts_with("language_not_read");
    (
        names,
        gaps(&map).into_iter().filter(|g| !other(g)).collect(),
    )
}

/// A history with both halves in one file. `sign` is one more file that tells the tool.
fn halves(up: &str, down: &str, sign: Option<(&'static str, &str)>) -> (Vec<String>, Vec<String>) {
    let file = |text: &str| format!("{up}\n{text}\n{down}\n{TAKEN}");
    let mut files = vec![
        ("db/migrations/1_make.sql", file(MADE)),
        ("db/migrations/2_name.sql", file(NAMED)),
        ("db/migrations/10_drop.sql", file(DROPPED)),
    ];
    files.extend(sign.map(|(path, text)| (path, text.to_string())));
    stores(&files)
}

/// A history in files of their own: the three that go forward, and what else there is.
fn files(
    forward: [&'static str; 3],
    others: &[(&'static str, &str)],
) -> (Vec<String>, Vec<String>) {
    let mut files: Vec<(&str, String)> = forward
        .into_iter()
        .zip([MADE, NAMED, DROPPED])
        .map(|(path, text)| (path, text.to_string()))
        .collect();
    files.extend(others.iter().map(|(path, text)| (*path, text.to_string())));
    stores(&files)
}

/// One change written in code.
fn code(path: &str, text: &str) -> (Vec<String>, Vec<String>) {
    stores(&[(path, text.to_string())])
}

fn package(name: &str) -> String {
    format!("{{ \"dependencies\": {{ \"{name}\": \"1.0.0\" }} }}")
}

const NUMBERED: [&str; 3] = [
    "db/migrations/1_make.sql",
    "db/migrations/2_name.sql",
    "db/migrations/10_drop.sql",
];

macro_rules! rows {
    ($( $test:ident $name:literal: $found:expr => $stores:expr, $gaps:expr; )+) => {
        $( #[test] fn $test() {
            let (names, said) = $found;
            let wanted: &[&str] = &$stores;
            assert_eq!(names, wanted, "the tables of {}", $name);
            let wanted: &[&str] = &$gaps;
            assert_eq!(said, wanted, "what is said of {}", $name);
        } )+
        const TESTED: &[&str] = &[$($name),+];
    };
}

rows! {
    // JavaScript and TypeScript.
    node_pg_migrate "node-pg-migrate": halves("-- Up Migration", "-- Down Migration", None) => ["baskets"], [];
    sqlite "sqlite": halves("-- Up", "-- Down", None) => ["baskets"], [];
    db_migrate "db-migrate": files(
        ["migrations/sqls/1-make-up.sql", "migrations/sqls/2-name-up.sql", "migrations/sqls/3-drop-up.sql"],
        &[("migrations/sqls/3-drop-down.sql", TAKEN), ("migrations/3-drop.js", "read(\"sqls\", \"3-drop-up.sql\")")],
    ) => ["baskets"], ["file_not_read store - @ migrations/sqls/3-drop-down.sql:1 x1"];
    postgrator "postgrator": files(
        ["migrations/1.do.sql", "migrations/2.do.name.sql", "migrations/10.do.drop.sql"],
        &[("migrations/10.undo.drop.sql", TAKEN), ("package.json", &package("postgrator"))],
    ) => ["baskets"], ["file_not_read store - @ migrations/10.undo.drop.sql:1 x1"];
    postgres_migrations "postgres-migrations": files(NUMBERED, &[("package.json", &package("postgres-migrations"))]) => ["baskets"], [];
    graphile_migrate "Graphile Migrate": files(
        ["migrations/committed/000001.sql", "migrations/committed/000002-name.sql", "migrations/committed/000010.sql"],
        &[],
    ) => ["baskets"], [];
    drizzle "Drizzle": files(NUMBERED, &[("package.json", &package("drizzle-kit"))]) => ["baskets"], [];
    cloudflare_d1 "Cloudflare D1": files(NUMBERED, &[("package.json", &package("wrangler"))]) => ["baskets"], [];
    prisma "Prisma": files(
        ["prisma/migrations/1_make/migration.sql", "prisma/migrations/2_name/migration.sql", "prisma/migrations/10_drop/migration.sql"],
        &[],
    ) => ["baskets", "orders", "tags"], [];
    supabase "Supabase": files(
        ["supabase/migrations/1_make.sql", "supabase/migrations/2_name.sql", "supabase/migrations/10_drop.sql"],
        &[],
    ) => ["baskets", "orders", "tags"], [];
    knex "Knex": code("db/migrations/1_make.js", "exports.up = (knex) => knex.schema.createTable(\"orders\", f);")
        => [], ["framework_not_read store Knex @ db/migrations/1_make.js:1 x1"];
    sequelize "Sequelize": code("db/migrations/1-make.js", "module.exports = { up: (queryInterface) => queryInterface.createTable(\"orders\", {}) };")
        => [], ["framework_not_read store Sequelize @ db/migrations/1-make.js:1 x1"];
    typeorm "TypeORM": code("src/migration/1700-Make.ts", "export class Make1700 implements MigrationInterface {}")
        => [], ["framework_not_read store TypeORM @ src/migration/1700-Make.ts:1 x1"];
    mikro_orm "MikroORM": code("src/migrations/Migration2024.ts", "import { Migration } from \"@mikro-orm/migrations\";")
        => [], ["framework_not_read store MikroORM @ src/migrations/Migration2024.ts:1 x1"];
    kysely "Kysely": code("migrations/1_make.ts", "export async function up(db: Kysely<any>) {}")
        => [], ["framework_not_read store Kysely @ migrations/1_make.ts:1 x1"];
    // Python.
    yoyo "yoyo": files(NUMBERED, &[
        ("db/migrations/10_drop.rollback.sql", TAKEN), ("requirements.txt", "yoyo-migrations==9.0.0\n"),
    ]) => ["baskets", "orders", "tags"], ["file_not_read store - @ db/migrations/10_drop.rollback.sql:1 x1"];
    aerich "aerich": halves("-- upgrade --", "-- downgrade --", None) => ["baskets"], [];
    pyway "pyway": files(["db/migrations/V01_01__make.sql", "db/migrations/V01_2__name.sql", "db/migrations/V01_10__drop.sql"], &[])
        => ["baskets"], [];
    django "Django": code("shop/migrations/0001_initial.py", "class Migration(migrations.Migration):\n    pass\n")
        => [], ["framework_not_read store Django @ shop/migrations/0001_initial.py:1 x1"];
    alembic "Alembic": code("alembic/versions/ae10_make.py", "revision = \"ae10\"\ndown_revision = None\n")
        => [], ["framework_not_read store Alembic @ alembic/versions/ae10_make.py:1 x1"];
    // Ruby.
    active_record "ActiveRecord": code("db/migrate/2024_make.rb", "class Make < ActiveRecord::Migration[7.1]\nend\n")
        => [], ["framework_not_read store ActiveRecord @ db/migrate/2024_make.rb:1 x1"];
    sequel "Sequel": code("db/migrations/001_make.rb", "Sequel.migration do\nend\n")
        => [], ["framework_not_read store Sequel @ db/migrations/001_make.rb:1 x1"];
    // Go.
    goose "goose": halves("-- +goose Up", "-- +goose Down", None) => ["baskets"], [];
    sql_migrate "sql-migrate": halves("-- +migrate Up", "-- +migrate Down", None) => ["baskets"], [];
    dbmate "dbmate": halves("-- migrate:up transaction:false", "-- migrate:down", None) => ["baskets", "orders", "tags"], [];
    tern "tern": halves("", "---- create above / drop below ----", None) => ["baskets"], [];
    rambler "rambler": halves("-- rambler up", "-- rambler down", None) => ["baskets", "orders", "tags"], [];
    golang_migrate "golang-migrate": files(
        ["migrations/1_make.up.sql", "migrations/2_name.up.sql", "migrations/10_drop.up.sql"],
        &[("migrations/10_drop.down.sql", TAKEN), ("main.go", "import \"github.com/golang-migrate/migrate/v4\"")],
    ) => ["baskets"], ["file_not_read store - @ migrations/10_drop.down.sql:1 x1"];
    bun "bun": files(
        ["migrations/1_make.up.sql", "migrations/2_name.up.sql", "migrations/10_drop.up.sql"],
        &[("migrations/10_drop.down.sql", TAKEN), ("main.go", "import \"github.com/uptrace/bun/migrate\"")],
    ) => ["baskets", "orders", "tags"], ["file_not_read store - @ migrations/10_drop.down.sql:1 x1"];
    atlas "Atlas": files(NUMBERED, &[("main.go", "import \"ariga.io/atlas/sql/migrate\"")]) => ["baskets", "orders", "tags"], [];
    // Rust.
    sqlx "sqlx": files(
        ["migrations/1_make.up.sql", "migrations/2_name.up.sql", "migrations/10_drop.up.sql"],
        &[("migrations/10_drop.down.sql", TAKEN), ("Cargo.toml", "[dependencies]\nsqlx = \"0.8\"\n")],
    ) => ["baskets"], ["file_not_read store - @ migrations/10_drop.down.sql:1 x1"];
    diesel "Diesel": files(
        ["migrations/2024-01-01-1_make/up.sql", "migrations/20240102_name/up.sql", "migrations/2024-01-03-1_drop/up.sql"],
        &[("migrations/2024-01-03-1_drop/down.sql", TAKEN), ("Cargo.toml", "[dependencies]\ndiesel = \"2\"\n")],
    ) => ["baskets"], ["file_not_read store - @ migrations/2024-01-03-1_drop/down.sql:1 x1"];
    refinery "refinery": files(
        ["migrations/V1__make.sql", "migrations/U2__name.sql", "migrations/V10__drop.sql"],
        &[("Cargo.toml", "[dependencies.refinery]\nversion = \"0.8\"\n")],
    ) => ["baskets"], [];
    sea_orm "SeaORM": code("migration/src/m2024_make.rs", "impl MigrationTrait for Migration {}")
        => [], ["framework_not_read store SeaORM @ migration/src/m2024_make.rs:1 x1"];
    // Others.
    flyway "Flyway": files(
        ["db/migration/V1__make.sql", "db/migration/V1.1__rollback.sql", "db/migration/V10__drop.sql"],
        &[("db/migration/U10__drop.sql", TAKEN), ("db/migration/R__view.sql", "drop table if exists baskets;\ncreate table totals (id int);")],
    ) => ["totals"], ["file_not_read store - @ db/migration/U10__drop.sql:1 x1"];
    liquibase "Liquibase": files(NUMBERED, &[
        ("db/migrations/3_more.sql", "--liquibase formatted sql\n--changeset a:1\ncreate table old (id int);\n--rollback drop table old;\n--changeset a:2\ndrop table old;\ncreate table notes (id int);"),
    ]) => ["baskets", "notes", "orders", "tags"], [];
    mybatis "MyBatis": halves("-- // make the tables", "-- //@UNDO", None) => ["baskets"], [];
    play "Play": halves("-- !Ups", "-- !Downs", None) => ["baskets"], [];
}

#[test]
fn every_tool_of_the_table_has_a_test() {
    let names: Vec<&str> = TOOLS.iter().map(|tool| tool.name).collect();
    assert_eq!(names, TESTED);
}

#[test]
fn a_folder_whose_tool_is_not_known_is_said_with_its_path() {
    // Names without a number tell no order.
    let (names, said) = files(
        [
            "db/migrations/make.sql",
            "db/migrations/name.sql",
            "db/migrations/remove.sql",
        ],
        &[("api/migrations/1_a.sql", "create table a (id int);")],
    );
    assert_eq!(names, ["a", "baskets"]);
    assert_eq!(
        said,
        ["file_not_read store db/migrations @ db/migrations/make.sql:1 x1"]
    );
    // Numbers that two tools sort in two ways, and nothing that names the tool.
    let (names, said) = files(NUMBERED, &[]);
    assert_eq!(names, ["baskets"]);
    assert_eq!(
        said,
        ["file_not_read store db/migrations @ db/migrations/1_make.sql:1 x1"]
    );
    // Two tools that do not agree.
    let (_, said) = files(
        NUMBERED,
        &[
            ("requirements.txt", "yoyo-migrations==9.0.0\n"),
            ("package.json", &package("wrangler")),
        ],
    );
    assert_eq!(
        said,
        ["file_not_read store db/migrations @ db/migrations/1_make.sql:1 x1"]
    );
    // Changes in code of a tool that is not in the table.
    let (_, said) = code("db/migrate/2024_make.php", "return new class {};");
    assert_eq!(
        said,
        ["file_not_read store db/migrate @ db/migrate/2024_make.php:1 x1"]
    );
    let (_, said) = code("db/migrate/index.ts", "export * from \"./run\";");
    assert_eq!(said, [""; 0]);
}

#[test]
fn the_tool_of_another_app_says_nothing_of_the_order() {
    let (_, said) = files(NUMBERED, &[("apps/web/package.json", &package("wrangler"))]);
    assert_eq!(
        said,
        ["file_not_read store db/migrations @ db/migrations/1_make.sql:1 x1"]
    );
}

#[test]
fn a_folder_of_its_own_for_what_takes_back_is_not_run() {
    let (names, said) = stores(&[
        ("db/migrations/up/1.sql", MADE.to_string()),
        ("db/migrations/down/1.sql", TAKEN.to_string()),
    ]);
    assert_eq!(names, ["carts", "orders"]);
    assert_eq!(
        said,
        ["file_not_read store - @ db/migrations/down/1.sql:1 x1"]
    );
}

#[test]
fn a_tool_without_a_half_that_takes_back_runs_every_line() {
    for path in [
        "supabase/migrations/2_b.sql",
        "prisma/migrations/2_b/migration.sql",
    ] {
        let first = path.replace("2_b", "1_a");
        let (names, said) = stores(&[
            (first.as_str(), MADE.to_string()),
            (path, "-- Down\ndrop table orders;".to_string()),
        ]);
        assert_eq!((names, said), (vec!["carts".to_string()], vec![]), "{path}");
    }
}

#[test]
fn a_file_that_waits_for_a_later_one_makes_the_order_unknown() {
    let with = |first: &str| {
        stores(&[
            (
                "db/migrations/01_a.sql",
                format!("{first}\ncreate table a (id int);"),
            ),
            (
                "db/migrations/02_b.sql",
                "-- depends: 01_a\ncreate table b (id int);".into(),
            ),
        ])
        .1
    };
    assert_eq!(with(""), [""; 0]);
    assert_eq!(
        with("-- depends: 02_b"),
        ["file_not_read store db/migrations @ db/migrations/01_a.sql:1 x1"]
    );
}

#[test]
fn a_half_in_a_way_that_no_known_tool_writes_is_said_and_removes_nothing() {
    for down in [
        "-- +micrate Down",
        "/* rollback */",
        "-- Undo: the tables",
        "-- roll back",
    ] {
        let text =
            format!("{down}\n-- clean up\ndrop table orders;\nalter table carts rename to old;");
        let (names, said) = stores(&[
            ("db/migrations/1.sql", MADE.to_string()),
            ("db/migrations/2.sql", text),
        ]);
        assert_eq!(names, ["carts", "orders"], "{down}");
        assert_eq!(
            said,
            [
                "action_not_shown store carts @ db/migrations/2.sql:4 x1",
                "action_not_shown store orders @ db/migrations/2.sql:3 x1",
                "file_not_read store - @ db/migrations/2.sql:1 x1",
            ],
            "{down}"
        );
    }
    // The same tool goes forward again.
    let text =
        format!("-- +micrate Up\n{MADE}-- +micrate Down\n-- +micrate Up\ndrop table orders;");
    let (names, said) = stores(&[("db/migrations/1.sql", text)]);
    assert_eq!((names, said), (vec!["carts".to_string()], vec![]));
    // Only a sentence, and a comment inside the half that takes back.
    for text in [
        format!("{MADE}-- these rows make the pages slow down\ndrop table orders;"),
        format!("{MADE}drop table orders;\n-- Down\n-- clean up\ndrop table carts;"),
    ] {
        let (names, said) = stores(&[("db/migrations/1.sql", text)]);
        assert_eq!((names, said), (vec!["carts".to_string()], vec![]));
    }
}

#[test]
fn a_schedule_of_github_is_found_in_every_form_or_said() {
    let job = |on: &str| {
        let text = format!("name: \"Nightly #2\" # the big one\n{on}\njobs: {{}}\n");
        let map = map_of(&[(".github/workflows/nightly.yml", &text)]);
        (named(&map, PartKind::Job), gaps(&map))
    };
    for (on, line) in [
        (
            "on:\n  schedule: # each night\n    - cron: '0 3 * * *' # at three",
            4,
        ),
        (
            "on:\n  \"schedule\":\n    # - cron: '0 1 * * *'\n    - cron: '0 3 * * *'",
            5,
        ),
        ("on:\n  schedule: [{ cron: '0 3 * * *' }]", 3),
        ("on: { schedule: [{ cron: '0 3 * * *' }] }", 2),
    ] {
        let at = format!("Nightly #2 @ .github/workflows/nightly.yml:{line}");
        let steps = format!("action_not_shown - - @ .github/workflows/nightly.yml:{line} x1");
        assert_eq!(job(on), (vec![at], vec![steps]), "{on}");
    }
    let said = "file_not_read job - @ .github/workflows/nightly.yml:3 x1".to_string();
    assert_eq!(
        job("on: *times\nx: { cron: '0 3 * * *' }"),
        (vec![], vec![said])
    );
    assert_eq!(
        job("on: push\n# schedule:\n#   - cron: '0 3 * * *'"),
        (vec![], vec![])
    );
}

#[test]
fn a_page_that_is_opened_is_no_outside_service() {
    let map = map_of(&[
        ("web/share.ts", "window.open('https://chat.example/send?text=hi');\nopen('https://a.example');"),
        ("jobs/show.py", "import webbrowser\nwebbrowser.open('https://help.example')\n"),
        (
            "web/ask.ts",
            "xhr.open('GET', 'https://api.lane.example/v1');\nxhr.open('post', 'https://api.road.example/v1');\nxhr.open('GET', address);\nxhr.open('GET', '/orders');",
        ),
    ]);
    assert_eq!(
        named(&map, PartKind::OutsideService),
        [
            "api.lane.example @ web/ask.ts:1",
            "api.road.example @ web/ask.ts:2"
        ]
    );
    assert_eq!(
        gaps(&map),
        [
            "address_built_at_run_time outside_service - @ web/ask.ts:3 x1",
            "action_not_shown endpoint - @ web/ask.ts:4 x1",
            "action_not_shown outside_service - @ web/ask.ts:1 x1",
            "action_not_shown outside_service - @ web/ask.ts:2 x1",
            "language_not_read - Python @ jobs/show.py:1 x1",
        ]
    );
}

#[test]
fn a_setting_counts_with_and_without_quotes() {
    for (path, text, said) in [
        (
            "k8s/a.yaml",
            "a: 1\nkind: \"CronJob\"",
            "job Kubernetes @ k8s/a.yaml:2",
        ),
        (
            "render.yaml",
            "- type:  'cron'",
            "job Render @ render.yaml:1",
        ),
        (
            "db/changes.json",
            "{ \"createTable\": {} }",
            "store Liquibase @ db/changes.json:1",
        ),
        (
            "db/changes.xml",
            "<createTable tableName=\"a\"/>",
            "store Liquibase @ db/changes.xml:1",
        ),
    ] {
        let map = map_of(&[(path, text)]);
        assert_eq!(gaps(&map), [format!("framework_not_read {said} x1")]);
    }
}
