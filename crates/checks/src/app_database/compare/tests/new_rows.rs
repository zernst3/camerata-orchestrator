//! A new row without a column that the table needs.

use super::*;

const TABLE: &str = "create table projects (
  id uuid primary key default gen_random_uuid(),
  no bigint generated always as identity,
  title text not null,
  owner_id uuid not null,
  note text,
  state text not null default 'open',
  due_on date not null
);";
const FULL: &str = "title: 'a', owner_id: u, due_on: d";

fn asked(migrations: &[&str], code: &str) -> Comparison {
    let mut all = vec![TABLE];
    all.extend(migrations);
    compared(&all, code)
}

#[test]
fn a_needed_column_that_every_new_row_leaves_out_is_a_difference() {
    for method in ["insert", "upsert"] {
        let code = format!("supabase.from('projects').{method}([{{ title: 'a', due_on: d }}]);");
        let found = asked(&[], &code);
        let expected = ["left out projects.owner_id (needed)"];
        assert_eq!(differences(&found), expected, "{method}");
        let place = &found.differences[0]
            .schema
            .as_ref()
            .expect("a file has it")
            .place;
        assert_eq!(place.line, 5);
    }
}

#[test]
fn a_row_with_all_it_needs_and_a_change_are_silent() {
    for code in [
        format!("supabase.from('projects').insert({{ {FULL} }});"),
        "supabase.from('projects').update({ note: 'a' }).eq('id', 1);".to_string(),
        // The code does not show all names of the row.
        "supabase.from('projects').insert(row);".to_string(),
        "supabase.from('projects').insert({ title: 'a', ...rest });".to_string(),
        "supabase.from('projects').insert({ title: 'a', due_on: d, ...(u && { owner_id: u }) });"
            .to_string(),
    ] {
        assert!(differences(&asked(&[], &code)).is_empty(), "{code}");
    }
}

#[test]
fn what_the_database_fills_itself_is_not_needed() {
    let code = "supabase.from('projects').insert({ title: 'a', due_on: d });";
    let function = |body: &str| {
        format!(
            "create function fill() returns trigger language plpgsql as $$ begin {body} return new; end $$;
             create trigger fill before insert or update on projects for each row execute function fill();"
        )
    };
    let more = [
        "alter table projects alter column owner_id set default auth.uid();".to_string(),
        "alter table projects alter column owner_id drop not null;".to_string(),
        function("new.owner_id := auth.uid();"),
        "create trigger fill before insert on projects for each row execute function elsewhere();"
            .to_string(),
    ];
    for sql in &more {
        assert!(differences(&asked(&[sql], code)).is_empty(), "{sql}");
    }
    let other = function("new.note := 'a';");
    assert_eq!(
        differences(&asked(&[&other], code)),
        ["left out projects.owner_id (needed)"]
    );
    let typed = "create domain slug as text default 'a'; create table p (id int, s slug not null);";
    let found = compared(&[typed], "supabase.from('p').insert({ id: 1 });");
    assert!(differences(&found).is_empty(), "{found:?}");
}

#[test]
fn a_column_given_under_its_old_name_is_told_once() {
    let code = "supabase.from('projects').insert({ title: 'a', owner_id: u, due: d });";
    let renamed =
        "alter table projects add column due date; alter table projects drop column due_on;
        alter table projects rename column due to due_on;
        alter table projects alter column due_on set not null;";
    assert_eq!(
        differences(&asked(&[renamed], code)),
        ["column projects.due (renamed to due_on)"]
    );
    let code = "supabase.from('projects').insert({ title: 'a', owner_id: u, dueOn: d });";
    assert_eq!(
        differences(&asked(&[], code)),
        ["column projects.dueOn (never made)"]
    );
}

#[test]
fn doubt_about_the_column_is_said() {
    let code = "supabase.from('projects').insert({ title: 'a', due_on: d });";
    let types = "export type Database = { public: { Tables: { projects: { Row: { id: string; owner_id: string };
        Insert: { id?: string; owner_id?: string } } }; Functions: { [_ in never]: never } } };";
    let found = compared_with(&[TABLE], code, &[("src/database.types.ts", types)]);
    assert!(differences(&found).is_empty(), "{found:?}");
    assert!(reason(&found, "projects.owner_id").contains("types of the live database"));
    let needed = types.replace("owner_id?:", "owner_id:");
    let found = compared_with(&[TABLE], code, &[("src/database.types.ts", &needed)]);
    assert_eq!(differences(&found), ["left out projects.owner_id (needed)"]);
}

const LEFT_OUT: &str = "supabase.from('projects').insert({ title: 'a', due_on: d });";

fn is_open(sql: &str, why: &str) {
    let found = asked(&[sql], LEFT_OUT);
    assert!(differences(&found).is_empty(), "{sql} {found:?}");
    let said = reason(&found, "projects.owner_id");
    assert!(said.contains(why), "{sql} {said}");
    assert_eq!(found.compared, 0, "{sql}");
}

const SETS_OWNER: &str = "create function fill() returns trigger language plpgsql as $$ begin
  if new.owner_id is null then new.owner_id := auth.uid(); end if; return new; end $$;";

#[test]
fn a_trigger_that_a_script_puts_on_tables_may_fill_the_column() {
    let block = |create: &str| {
        format!("do $$ declare t text; begin foreach t in array array['projects'] loop {create} end loop; end $$;")
    };
    for create in [
        "execute format('create trigger fill before insert on public.%I for each row execute function public.fill()', t);",
        "execute format('create or replace trigger fill before insert or update on %I for each row execute procedure fill()', t);",
        "execute 'create trigger fill before insert on ' || t || ' for each row execute function fill()';",
        "execute format('create trigger fill before insert on %I for each row execute function %I()', t, 'fill');",
        "execute format('create trigger fill %s on %I for each row execute function fill()', 'before insert', t);",
        "q := format('create trigger fill before insert on %I for each row execute function fill()', t); execute q;",
    ] {
        is_open(&format!("{SETS_OWNER} {}", block(create)), "a trigger");
    }
    let in_function = "create function add_fill(t text) returns void language plpgsql as $$ begin
        execute format('create trigger fill before insert on %I for each row execute function fill()', t); end $$;
        select add_fill('projects');";
    is_open(&format!("{SETS_OWNER} {in_function}"), "a trigger");
    // These fill nothing in a new row, or not this column.
    let touches = "create function touch() returns trigger language plpgsql as $$ begin new.note := 'a'; return new; end $$;";
    for create in [
        "execute format('create trigger t before insert on %I for each row execute function touch()', t);",
        "execute format('create trigger t before update on %I for each row execute function fill()', t);",
        "execute format('create trigger t after insert on %I for each row execute function fill()', t);",
    ] {
        let sql = format!("{SETS_OWNER} {touches} {}", block(create));
        let found = asked(&[&sql], LEFT_OUT);
        assert_eq!(
            differences(&found),
            ["left out projects.owner_id (needed)"],
            "{create}"
        );
    }
}

fn trigger(body: &str) -> String {
    format!(
        "create function f() returns trigger language plpgsql as $$ {body} $$;
         create trigger f before insert on projects for each row execute function f();"
    )
}

#[test]
fn a_trigger_whose_row_is_not_read_may_fill_the_column() {
    for body in [
        "declare r projects; begin r := new; return complete(r); end",
        "declare r projects; begin r := new; r.owner_id := auth.uid(); return r; end",
        "begin return complete(new); end",
        "begin new := complete(new); return new; end",
        "begin new = jsonb_populate_record(new, '{}'); return new; end",
        "begin select * into new from complete(new); return new; end",
        "begin execute 'select 1' using 'owner_id'; return new; end",
    ] {
        is_open(&trigger(body), "a trigger");
    }
    let missing =
        "create trigger f before insert on projects for each row execute function elsewhere();";
    is_open(missing, "a trigger");
    let other = "create function f() returns trigger language plv8 as $$ NEW.x = 1; return NEW; $$;
        create trigger f before insert on projects for each row execute function f();";
    is_open(other, "a trigger");
}

/// Looking at a value puts none there.
#[test]
fn a_trigger_that_only_checks_the_column_fills_nothing() {
    for body in [
        "begin if new.owner_id is null then raise exception 'no owner'; end if; return new; end",
        "begin if new.owner_id = auth.uid() then new.note := 'own'; end if; return new; end",
        "begin new.note := new.owner_id::text; return new; end",
        "begin if new.owner_id is distinct from old.owner_id then return null; end if; return new; end",
        "begin perform log(to_jsonb(new)); /* new.owner_id := auth.uid(); */ return new; end",
    ] {
        assert_eq!(
            differences(&asked(&[&trigger(body)], LEFT_OUT)),
            ["left out projects.owner_id (needed)"],
            "{body}"
        );
    }
    for body in [
        "begin if new.owner_id is null then new.owner_id = auth.uid(); end if; return new; end",
        "begin select id, now() into strict new.owner_id, new.note from people; return new; end",
        "begin new.\"owner_id\" := auth.uid(); return new; end",
    ] {
        let found = asked(&[&trigger(body)], LEFT_OUT);
        assert!(differences(&found).is_empty(), "{body}");
        assert_eq!(found.compared, 1, "{body} {found:?}");
    }
}
