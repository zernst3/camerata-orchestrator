//! What the history of a database gives: its tables, jobs and buckets at the end of all files, and
//! what of it is not clear.

use camerata_api_types::system_map::PartKind;

use super::silent::ids_of;
use super::*;

#[test]
fn a_script_beside_the_migrations_removes_no_table_and_is_said() {
    let map = map_of(&[
        ("db/migrations/1.sql", "create table orders (id int);"),
        (
            "scripts/reset.sql",
            "\ndrop table if exists orders;\ndrop table if exists tmp;\ncreate table tmp (id int);",
        ),
    ]);
    assert_eq!(
        named(&map, PartKind::Store),
        [
            "orders @ db/migrations/1.sql:1",
            "tmp @ scripts/reset.sql:4"
        ]
    );
    assert_eq!(
        gaps(&map),
        ["action_not_shown store orders @ scripts/reset.sql:2 x1"]
    );
}

#[test]
fn a_script_beside_the_migrations_renames_no_table_and_is_said() {
    let map = map_of(&[
        ("db/migrations/1.sql", "create table orders (id int);"),
        (
            "scripts/try.sql",
            "alter table orders rename to old_orders;",
        ),
    ]);
    assert_eq!(
        named(&map, PartKind::Store),
        ["orders @ db/migrations/1.sql:1"]
    );
    assert_eq!(
        gaps(&map),
        ["action_not_shown store orders @ scripts/try.sql:1 x1"]
    );
}

#[test]
fn the_half_of_a_file_that_takes_back_is_not_run() {
    let made = "create table a (id int);\ncreate table b (id int);\n";
    for (up, down) in [
        ("-- migrate:up", "-- migrate:down"),
        ("-- +goose Up", "-- +goose Down"),
        ("-- +migrate Up", "  -- +MIGRATE DOWN"),
        ("# --- !Ups", "# --- !Downs"),
    ] {
        let text = format!(
            "{up}\n{made}{down}\ndrop table a;\ndrop table b;\n{up}\ncreate table c (id int);"
        );
        let map = map_of(&[("db/migrations/1.sql", &text)]);
        assert_eq!(
            named(&map, PartKind::Store),
            [
                "a @ db/migrations/1.sql:2",
                "b @ db/migrations/1.sql:3",
                "c @ db/migrations/1.sql:8",
            ],
            "{down}"
        );
        assert_eq!(gaps(&map), [""; 0]);
    }
}

#[test]
fn tables_are_read_in_the_quotes_of_each_database() {
    let map = map_of(&[
        (
            "db/migrations/1.sql",
            "CREATE TABLE `orders` (`id` int, note varchar(9) default '`x`') ENGINE=InnoDB;\ncreate table `shop`.`carts` (id int);",
        ),
        (
            "mssql/migrations/1.sql",
            "CREATE TABLE [dbo].[Bills] ([id] int)\nGO\nCREATE TABLE [People] (id int)\nGO\n",
        ),
        (
            "pg/migrations/1.sql",
            "create table tags (names text[], first int default (array[1])[1]);",
        ),
    ]);
    assert_eq!(
        named(&map, PartKind::Store),
        [
            "Bills @ mssql/migrations/1.sql:1",
            "People @ mssql/migrations/1.sql:3",
            "orders @ db/migrations/1.sql:1",
            "shop.carts @ db/migrations/1.sql:2",
            "tags @ pg/migrations/1.sql:1",
        ]
    );
    assert_eq!(gaps(&map), [""; 0]);
}

#[test]
fn a_table_that_gets_another_name_or_comes_from_a_select_is_not_lost() {
    let map = map_of(&[(
        "db/migrations/1.sql",
        "create table a (id int);\ncreate table shop.b (id int);\ncreate table c (id int);\n\
         create table d (id int);\nRENAME TABLE `a` TO `a2`, shop.b TO shop.b2;\nalter table c rename c2;\n\
         alter table d rename as d2;\nselect id into copies from a2;\nselect ' into ' from a2;\n\
         EXEC sp_rename 'a2', 'a3';",
    )]);
    let names: Vec<_> = named(&map, PartKind::Store);
    assert_eq!(
        names,
        [
            "a2 @ db/migrations/1.sql:1",
            "c2 @ db/migrations/1.sql:3",
            "d2 @ db/migrations/1.sql:4",
            "shop.b2 @ db/migrations/1.sql:2",
        ]
    );
    assert_eq!(
        gaps(&map),
        ["file_not_read store - @ db/migrations/1.sql:8 x2"]
    );
}

#[test]
fn a_supabase_migration_is_forward_whatever_its_name() {
    let map = map_of(&[
        (
            "supabase/migrations/1_a.sql",
            "create table orders (id int);",
        ),
        (
            "supabase/migrations/2_revert.sql",
            "drop table orders;\ncreate table bills (id int);",
        ),
    ]);
    assert_eq!(
        named(&map, PartKind::Store),
        ["bills @ supabase/migrations/2_revert.sql:2"]
    );
    assert_eq!(gaps(&map), [""; 0]);
}

#[test]
fn a_file_that_takes_a_migration_back_is_counted() {
    let map = map_of(&[
        ("db/migrations/1_a.up.sql", "create table orders (id int);"),
        ("db/migrations/1_a.down.sql", "drop table orders;"),
        ("db/migrations/2_b.up.sql", "create table bills (id int);"),
        ("db/migrations/2_b.down.sql", "drop table bills;"),
    ]);
    assert_eq!(named(&map, PartKind::Store).len(), 2);
    assert_eq!(
        gaps(&map),
        ["file_not_read store - @ db/migrations/1_a.down.sql:1 x2"]
    );
}

#[test]
fn every_table_of_a_drop_goes_and_a_form_that_is_not_read_is_said() {
    let map = map_of(&[(
        "db/migrations/1.sql",
        "create table a (id int);\ncreate table \"b\" (id int);\ncreate table c (id int);\n\
         drop table if exists a, public.\"b\" cascade;\ncreate unlogged table d (id int);\n\
         create temp table e (id int);\ndrop schema old cascade;\nalter table c set schema old;",
    )]);
    assert_eq!(
        named(&map, PartKind::Store),
        ["c @ db/migrations/1.sql:3", "d @ db/migrations/1.sql:5"]
    );
    assert_eq!(
        gaps(&map),
        ["action_not_shown store old @ db/migrations/1.sql:7 x2"]
    );
}

#[test]
fn every_job_and_bucket_of_one_statement_is_in_the_map() {
    let map = map_of(&[(
        "supabase/migrations/1.sql",
        "do $$ begin\n  perform cron.schedule('a', '0 3 * * *', 'select 1');\n  \
         perform cron.schedule_in_database('b', '0 4 * * *', 'select 1', 'shop');\n  \
         insert into storage.buckets (id) values ('one');\n  insert into storage.buckets (id) values ('two');\n  \
         execute 'select cron.schedule(''c'', ''0 5 * * *'', ''select 1'')';\nend $$;",
    )]);
    let names = |kind| {
        let parts = map.parts.iter().filter(|p| p.kind == kind);
        parts.map(|p| p.name.as_str()).collect::<Vec<_>>()
    };
    assert_eq!(names(PartKind::Job), ["a", "b"]);
    assert_eq!(names(PartKind::Bucket), ["one", "two"]);
    assert_eq!(
        gaps(&map),
        [
            "name_built_at_run_time job Postgres cron @ supabase/migrations/1.sql:1 x1",
            // `select 1` of both jobs uses no table.
            "action_not_shown - - @ supabase/migrations/1.sql:1 x1",
            "action_not_shown - - @ supabase/migrations/1.sql:1 x1",
        ]
    );
}

#[test]
fn a_job_that_a_later_migration_stops_is_gone_and_a_stop_that_is_not_clear_is_said() {
    let map = map_of(&[
        (
            "supabase/migrations/1.sql",
            "select cron.schedule('old', '0 3 * * *', 'select 1');\nselect cron.schedule('kept', '0 3 * * *', 'select 1');",
        ),
        (
            "supabase/migrations/2.sql",
            "select cron.unschedule('old');\nselect cron.unschedule('kept');\n\
             select cron.schedule('kept', '0 4 * * *', 'select 1');\n\
             select cron.unschedule(jobid) from cron.job;\ndelete from storage.buckets where id = 'a';",
        ),
    ]);
    assert_eq!(
        named(&map, PartKind::Job),
        ["kept @ supabase/migrations/2.sql:3"]
    );
    assert_eq!(
        gaps(&map),
        [
            // `select 1` uses no table.
            "action_not_shown - - @ supabase/migrations/2.sql:3 x1",
            "action_not_shown job Postgres cron @ supabase/migrations/2.sql:4 x1",
            "action_not_shown bucket - @ supabase/migrations/2.sql:5 x1",
        ]
    );
}

#[test]
fn one_more_file_changes_the_id_of_no_table() {
    let postgres =
        "datasource db {\n  provider = \"postgresql\"\n}\nmodel users {\n  id Int @id\n}\n";
    let mongo = "datasource db {\n  provider = \"mongodb\"\n}\nmodel users {\n  id Int @id\n}\n";
    let plain = ("db/migrations/1.sql", "create table orders (id int);");
    let functions = ("supabase/functions.sql", "select 1;");
    let id = |files: &[(&str, &str)], name: &str| {
        let ids = ids_of(files, &PartKind::Store).into_iter();
        ids.filter(|(n, _)| n == name).collect::<Vec<_>>()
    };
    let before = id(&[plain], "orders");
    assert_eq!(before.len(), 1);
    assert_eq!(id(&[plain, functions], "orders"), before);
    assert_eq!(
        id(&[plain, ("prisma/schema.prisma", postgres)], "orders"),
        before
    );
    assert_eq!(
        id(&[plain, ("prisma/schema.prisma", mongo)], "orders"),
        before
    );
    for schema in [postgres, mongo] {
        let schema = ("prisma/schema.prisma", schema);
        let before = id(&[schema], "users");
        assert_eq!(id(&[schema, functions], "users"), before);
        assert_eq!(id(&[schema, plain], "users"), before);
    }
    // What the map shows is still the database.
    let shown = map_of(&[plain, functions]);
    assert_eq!(shown.parts[0].system.as_deref(), Some("Supabase"));
}
