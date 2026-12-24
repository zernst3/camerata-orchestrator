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
