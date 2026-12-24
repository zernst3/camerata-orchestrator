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

/// A script that names the function while it runs, or one of another schema: a later drop of a
/// function may take its trigger or another one.
#[test]
fn a_dropped_function_takes_only_the_triggers_that_are_shown_to_run_it() {
    let script = |function: &str| {
        format!(
            "do $$ declare t text; begin foreach t in array array['projects'] loop
               execute format('create trigger fill before insert on %I for each row
                 execute function {function}()', t, 'fill'); end loop; end $$;"
        )
    };
    let after = |function: &str, later: &str| {
        let own = "create function private.fill() returns trigger language plpgsql as $$ begin
          return new; end $$;";
        let script = script(function);
        compared(
            &["create schema private;", TABLE, FILL, own, &script, later],
            LEFT_OUT,
        )
    };
    for (function, later) in [
        ("%I", "drop function old_helper() cascade;"),
        ("%I", "drop function fill() cascade;"),
        ("public.%I", "drop function old_helper() cascade;"),
        ("fill", "drop function private.fill() cascade;"),
        ("public.fill", "drop function private.fill() cascade;"),
        ("fill", "drop function old_helper() cascade;"),
    ] {
        let found = after(function, later);
        assert!(
            differences(&found).is_empty(),
            "{function} {later} {found:?}"
        );
        assert_eq!(found.compared, 0, "{function} {later}");
        let why = reason(&found, "projects.owner_id");
        assert!(why.contains("trigger") && why.contains(" line "), "{why}");
    }
    for function in ["fill", "public.fill", "\"fill\""] {
        let found = after(function, "drop function fill() cascade;");
        assert_eq!(differences(&found), [NEEDED], "{function}");
    }
}

/// Files that no folder of migrations puts in order: what drops the trigger may have run last.
#[test]
fn files_without_an_order_leave_a_dropped_trigger_open() {
    let made = format!("{TABLE}\n{FILL}\n{TRIGGER}");
    let with = |path: &str, text: &str| {
        compared_with(&[], LEFT_OUT, &[("db/schema.sql", &made), (path, text)])
    };
    let is_open = |path: &str, text: &str| {
        let found = with(path, text);
        assert!(differences(&found).is_empty(), "{path} {text} {found:?}");
        assert_eq!(found.compared, 0, "{path} {text}");
        let why = reason(&found, "projects.owner_id");
        assert!(
            why.contains("trigger") && why.contains(path),
            "{path} {text} {why}"
        );
    };
    // One is read before the file that makes the trigger, and one after it.
    for path in ["db/fix.sql", "db/zero.sql"] {
        for text in [
            "drop trigger fill on projects;",
            "drop function fill() cascade;",
            "alter table projects disable trigger fill;",
            "alter table projects disable trigger all;",
            "do $$ begin if old_app() then drop trigger fill on projects; end if; end $$;",
            "do $$ begin execute format('alter table %I disable trigger all', 'projects'); end $$;",
            "drop function fill() cascade; create trigger other before insert on orders for each
               row execute function fill();",
        ] {
            is_open(path, text);
        }
        for text in [
            "drop trigger other on projects;",
            "drop trigger fill on orders;",
            "alter table projects disable trigger fill; alter table projects enable trigger fill;",
            &format!("drop trigger if exists fill on projects; {TRIGGER}"),
            &format!("do $$ begin drop trigger if exists fill on projects; {TRIGGER} end $$;"),
        ] {
            let found = with(path, text);
            assert!(differences(&found).is_empty(), "{path} {text}");
            assert_eq!(found.compared, 1, "{path} {text} {found:?}");
        }
    }
}

/// A file beside the migrations may have run before the one that drops the trigger.
#[test]
fn a_trigger_of_a_file_beside_the_migrations_may_be_gone() {
    let more = [("db/triggers.sql", TRIGGER)];
    let with = |later: &[&str]| {
        let mut all = vec![TABLE, FILL];
        all.extend(later);
        compared_with(&all, LEFT_OUT, &more)
    };
    let found = with(&[]);
    assert_eq!(
        (differences(&found).len(), found.compared),
        (0, 1),
        "{found:?}"
    );
    let found = with(&["drop trigger if exists fill on projects;"]);
    assert!(differences(&found).is_empty(), "{found:?}");
    assert!(reason(&found, "projects.owner_id").contains("0003_step.sql line 1"));
}

/// A copy of the whole database beside the migrations changes nothing.
#[test]
fn a_copy_of_the_migrations_leaves_the_trigger_there() {
    let again = format!("drop trigger if exists fill on projects; {TRIGGER}");
    for copy in [TRIGGER, &again] {
        for later in [
            &[][..],
            &[&*again],
            &["alter table projects disable trigger fill;
             alter table projects enable trigger all;"],
        ] {
            let mut all = vec![TABLE, FILL, TRIGGER];
            all.extend(later);
            let found = compared_with(&all, LEFT_OUT, &[("db/dump.sql", copy)]);
            assert!(differences(&found).is_empty(), "{copy} {later:?} {found:?}");
            assert_eq!(found.compared, 1, "{copy} {later:?} {found:?}");
        }
    }
}

/// The copy may be older than the migration that switches the trigger off.
#[test]
fn a_copy_does_not_bring_back_what_a_condition_may_switch_on() {
    let off = "alter table projects disable trigger fill;";
    let on =
        "do $$ begin if old_app() then alter table projects enable trigger fill; end if; end $$;";
    let all = [TABLE, FILL, TRIGGER, off, on];
    let found = compared_with(&all, LEFT_OUT, &[("db/dump.sql", TRIGGER)]);
    assert!(differences(&found).is_empty(), "{found:?}");
    assert_eq!(found.compared, 0, "{found:?}");
}

/// A name that a script writes in quotes is not the same name in small letters.
#[test]
fn a_script_with_a_name_in_quotes_is_not_guessed() {
    let script = "do $$ begin execute format('create trigger a before insert on %I for each row
        execute function \"Fill\"()', 'projects'); end $$;";
    let own = "create function \"Fill\"() returns trigger language plpgsql as $$ begin
        return new; end $$;";
    let later = "drop function fill() cascade;";
    let found = compared(&[TABLE, FILL, own, script, later], LEFT_OUT);
    assert!(differences(&found).is_empty(), "{found:?}");
}
