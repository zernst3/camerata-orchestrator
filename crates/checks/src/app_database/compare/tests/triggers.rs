//! A trigger that fills a column, as it stands after the last migration (#1776).

use super::*;

const TABLE: &str = "create table projects (id uuid primary key default gen_random_uuid(),
  title text not null, owner_id uuid not null);";
const FILL: &str = "create function fill() returns trigger language plpgsql as $$ begin
  new.owner_id := auth.uid(); return new; end $$;";
const TRIGGER: &str =
    "create trigger fill before insert on projects for each row execute function fill();";
const LEFT_OUT: &str = "supabase.from('projects').insert({ title: 'a' });";
const NEEDED: &str = "left out projects.owner_id (needed)";

fn after(later: &[&str]) -> Comparison {
    let mut all = vec![TABLE, FILL, TRIGGER];
    all.extend(later);
    compared(&all, LEFT_OUT)
}

/// The column is needed again.
fn is_gone(later: &[&str]) {
    assert_eq!(differences(&after(later)), [NEEDED], "{later:?}");
}

/// The trigger still fills the column.
fn is_there(later: &[&str]) {
    let found = after(later);
    assert!(differences(&found).is_empty(), "{later:?} {found:?}");
    assert_eq!(found.compared, 1, "{later:?} {found:?}");
}

/// Nobody can tell, and the line that leaves it open is named.
fn is_open(later: &[&str]) {
    let found = after(later);
    assert!(differences(&found).is_empty(), "{later:?} {found:?}");
    assert_eq!(found.compared, 0, "{later:?}");
    let why = reason(&found, "projects.owner_id");
    let named = why.contains("trigger") && why.contains(" line ");
    assert!(named, "{later:?} {why}");
}

#[test]
fn a_dropped_trigger_fills_nothing() {
    is_there(&[]);
    for later in [
        "drop trigger fill on projects;",
        "drop trigger if exists fill on public.projects cascade;",
        "drop function fill() cascade;",
        "drop function if exists public.fill cascade;",
        "drop table projects; create table projects (id uuid primary key default gen_random_uuid(),
           title text not null, owner_id uuid not null);",
        "alter trigger fill on projects rename to owner; drop trigger owner on projects;",
        "alter table projects rename to works; alter table works rename to projects;
         drop trigger fill on projects;",
        "alter function fill() rename to owner; drop function owner() cascade;",
        // The same name again, and this one fills no new row.
        "create or replace trigger fill before update on projects for each row execute function fill();",
    ] {
        is_gone(&[later]);
    }
}

#[test]
fn a_trigger_that_is_switched_off_fills_nothing() {
    for later in [
        "alter table projects disable trigger fill;",
        "alter table projects disable trigger all;",
        "alter table only public.projects disable trigger user;",
        // It runs for a copy of the database only.
        "alter table projects enable replica trigger fill;",
    ] {
        is_gone(&[later]);
        for back in [
            "enable trigger fill",
            "enable trigger all",
            "enable always trigger fill",
        ] {
            is_there(&[later, &format!("alter table projects {back};")]);
        }
    }
}

#[test]
fn a_trigger_that_is_made_again_fills_the_column() {
    for gone in [
        "drop trigger fill on projects;",
        "alter table projects disable trigger fill;",
    ] {
        is_there(&[gone, "drop trigger if exists fill on projects;", TRIGGER]);
    }
    is_there(&["drop function fill() cascade;", FILL, TRIGGER]);
    is_gone(&["drop function fill() cascade;", FILL]);
    is_gone(&[
        "drop trigger fill on projects;",
        TRIGGER,
        "drop trigger fill on projects;",
    ]);
    let block = format!("do $$ begin drop trigger if exists fill on projects; {TRIGGER} end $$;");
    is_there(&[&block]);
}

#[test]
fn what_is_about_another_trigger_changes_nothing() {
    for later in [
        "drop trigger other on projects;",
        "drop trigger fill on orders;",
        "drop function other() cascade;",
        "drop function fill(int) cascade;",
        "alter table projects disable trigger other;",
        "alter table projects disable trigger \"all\";",
        "alter table projects disable row level security;",
        "alter trigger other on projects rename to fill2;",
        "do $$ begin execute format('drop trigger if exists other on %I', 'orders'); end $$;",
        "alter trigger fill on projects rename to owner; drop trigger fill on orders;",
    ] {
        is_there(&[later]);
    }
}

#[test]
fn a_trigger_that_may_be_gone_leaves_the_column_open() {
    for later in [
        "do $$ begin if old_app() then drop trigger fill on projects; end if; end $$;",
        "do $$ begin if old_app() then drop function fill() cascade; end if; end $$;",
        "do $$ begin if old_app() then alter table projects disable trigger all; end if; end $$;",
        "do $$ declare t text; begin foreach t in array array['projects'] loop
           execute format('drop trigger if exists fill on %I', t); end loop; end $$;",
        "do $$ declare t text; begin foreach t in array array['projects'] loop
           execute format('alter table %I disable trigger user', t); end loop; end $$;",
        "do $$ begin execute 'drop trigger if exists ' || n || ' on ' || t; end $$;",
        "do $$ begin execute format('drop function if exists %I() cascade', 'fill'); end $$;",
        "create function clean() returns void language plpgsql as $$ begin
           drop trigger fill on projects; end $$; select clean();",
        // PostgreSQL refuses this while the trigger is there.
        "drop function fill();",
    ] {
        is_open(&[later]);
    }
    let off = "alter table projects disable trigger fill;";
    is_open(&[
        off,
        "do $$ begin if new_app() then alter table projects enable trigger fill; end if; end $$;",
    ]);
}

/// A script that nothing is known to run may have run.
#[test]
fn a_drop_outside_the_migrations_leaves_the_column_open() {
    let with_seed = |sql: &str| {
        let more = [("supabase/seed.sql", sql)];
        compared_with(&[TABLE, FILL, TRIGGER], LEFT_OUT, &more)
    };
    let found = with_seed("drop trigger fill on projects;");
    assert!(differences(&found).is_empty(), "{found:?}");
    assert!(reason(&found, "projects.owner_id").contains("supabase/seed.sql line 1"));
    // A seed that switches the triggers off for its own rows leaves them as they were.
    let found = with_seed(
        "alter table projects disable trigger all; insert into projects (title) values ('a');
         alter table projects enable trigger all;",
    );
    assert!(differences(&found).is_empty(), "{found:?}");
    assert_eq!(found.compared, 1, "{found:?}");
}

/// A trigger that a script put on every table, and that a later migration takes from this one.
#[test]
fn a_trigger_on_many_tables_can_be_gone_from_one() {
    let many = "do $$ declare t text; begin foreach t in array array['projects', 'orders'] loop
        execute format('create trigger fill before insert on %I for each row execute function fill()', t);
        end loop; end $$;";
    let after = |later: &[&str]| {
        let mut all = vec![TABLE, FILL, many];
        all.extend(later);
        compared(&all, LEFT_OUT)
    };
    let is_open = |later: &[&str]| {
        let found = after(later);
        assert!(differences(&found).is_empty(), "{later:?}");
        assert!(reason(&found, "projects.owner_id").contains("trigger"));
    };
    is_open(&[]);
    is_open(&["drop trigger fill on orders;"]);
    let off = "alter table projects disable trigger all;";
    is_open(&[off, "alter table projects enable trigger all;"]);
    for later in [
        "drop trigger fill on projects;",
        "drop function fill() cascade;",
        off,
    ] {
        assert_eq!(differences(&after(&[later])), [NEEDED], "{later}");
    }
}
