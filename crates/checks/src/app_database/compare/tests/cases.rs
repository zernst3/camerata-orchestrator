//! Many small forms of queries, clients and SQL, each with all that the comparison says of it. The
//! cases stand in text files: a new form is one more line.

use super::*;
use crate::ends_shared::{assert_apps, assert_rows};

const SHOP: &str = "create table people (id uuid primary key default gen_random_uuid(), name text not null, age int);
create table orders (id serial primary key, note text not null, due date, person_id uuid references people (id));
create view late as select id, due from orders;
create function find(word text, most int default 10) returns setof orders language sql as $$ select * from orders $$;";

/// All that is said of an app.
fn told(files: &[(&str, &str)]) -> String {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| (path.to_string(), text.trim_end_matches('\n').to_string()))
        .collect();
    let repo = read(&files, &readers());
    let passed_over = passed_over(&repo);
    everything(&compare(&BTreeMap::from([("shop".to_string(), repo)]))) + &passed_over
}

/// The same for the steps of a database and one file.
fn told_of(steps: &[&str], code: &str) -> String {
    let named = ["0001", "0002"].map(|n| format!("supabase/migrations/{n}_step.sql"));
    let steps = named.iter().map(String::as_str).zip(steps.iter().copied());
    let mut files: Vec<(&str, &str)> = steps.collect();
    files.push(("src/a.ts", code));
    told(&files)
}

/// Everything a comparison says, in one line: each difference, each name left open with the start
/// of its reason, and how many queries were compared in full.
fn everything(found: &Comparison) -> String {
    let mut all: Vec<String> = found.differences.iter().map(in_full).collect();
    if found.second_measure.differences.len() > found.differences.len() {
        all.push("more by the second measure".to_string());
    }
    let open = found.not_compared.iter().map(|n| {
        let start: Vec<&str> = n.reason.split(' ').take(6).collect();
        let name = n.name.as_deref().unwrap_or("something");
        format!("{name} open: {}", start.join(" "))
    });
    all.extend(open);
    let of_types = found.in_types_only.iter();
    all.extend(of_types.map(|n| format!("{} {:?} in types only", n.of, n.name)));
    all.push(format!("{} of {}", found.compared, found.queries));
    all.join("; ")
}

/// The places that may ask the database for something and that were not read.
fn passed_over(found: &RepoDatabase) -> String {
    let all = found.queries_not_read.iter().map(|n| {
        let start: Vec<&str> = n.reason.split(' ').take(6).collect();
        let at = &n.place;
        format!("; {}:{} not read: {}", at.path, at.line, start.join(" "))
    });
    all.collect()
}

fn in_full(one: &Difference) -> String {
    let mut said = said(one);
    if let Some(used) = &one.used {
        said += &format!(", {}", format!("{used:?}").to_lowercase());
    }
    if one.place.path != "src/a.ts" {
        said += &format!(", at {}:{}", one.place.path, one.place.line);
    }
    if let Some(schema) = &one.schema {
        let path = schema.place.path.trim_start_matches("supabase/migrations/");
        said += &format!(", in {path}:{}", schema.place.line);
    }
    if let Some(name) = &one.other_spelling {
        said += &format!(", perhaps {name} of {}", one.databases.len());
    }
    if one.not_in_types {
        said += ", not in the types";
    }
    said
}

#[test]
fn queries() {
    assert_rows(include_str!("cases/queries.txt"), |code| {
        told_of(&[SHOP], &format!("{CLIENT}{code}"))
    });
}

#[test]
fn clients() {
    assert_rows(include_str!("cases/clients.txt"), |code| {
        told_of(
            &["create table orders (id int primary key, note text);"],
            code,
        )
    });
}

#[test]
fn statements() {
    let first = "create table a (id int primary key, b text);
        create function f(x int) returns int language sql as $$ select 1 $$;";
    // Each on a line of its own, as a reason is said once for a place.
    let queries = [
        "supabase.from('a').select('id, b, c');",
        "supabase.from('n').select('id');",
        "supabase.from('a').insert({ id: 1 });",
        "supabase.rpc('f', { x: 1 });",
    ]
    .join("\n");
    assert_rows(include_str!("cases/statements.txt"), |step| {
        told_of(
            &[&first.replace("\n        ", " "), step],
            &format!("{CLIENT}{queries}"),
        )
    });
}

/// What is said of a new row that leaves `b` out.
fn new_row(step: &str) -> String {
    told_of(
        &[
            "create table a (id int primary key, b text not null);",
            step,
        ],
        &format!("{CLIENT}supabase.from('a').insert({{ id: 1 }});"),
    )
}

#[test]
fn functions_that_fill_a_column() {
    assert_rows(include_str!("cases/functions_that_fill.txt"), |body| {
        new_row(&format!(
            "create function t() returns trigger language plpgsql as $$ {body} $$;
             create trigger t before insert on a for each row execute function t();"
        ))
    });
}

#[test]
fn triggers_on_new_rows() {
    let fills = "create function t() returns trigger language plpgsql as $$ begin
        new.b := 'x'; return new; end $$;";
    let text = include_str!("cases/triggers.txt");
    let (with, without) = text.split_once("\n# Without it.\n").expect("two sections");
    assert_rows(with, |step| new_row(&format!("{fills} {step}")));
    assert_rows(&format!("\n\n{without}"), new_row);
}

#[test]
fn columns_that_a_new_row_needs() {
    assert_rows(include_str!("cases/needed_columns.txt"), |columns| {
        new_row(&format!(
            "drop table a; create table a (id int primary key, {columns});"
        ))
    });
}

#[test]
fn apps_of_several_files() {
    assert_apps(include_str!("cases/apps.txt"), told);
    // A text file of cases cannot show Windows line ends.
    let read = told_of(
        &["create table orders (\r\n  id int,\r\n  note text\r\n);\r\n"],
        &format!("{CLIENT}supabase\n  .from('orders')\n  .select('nope');\n").replace('\n', "\r\n"),
    );
    let expected = "column orders.nope (never made), read, in 0001_step.sql:1; 1 of 1";
    assert_eq!(read, expected);
}

/// The tables of these rows stand in the `# ` line above them.
#[test]
fn queries_that_go_to_other_tables() {
    let (_, sections) = include_str!("cases/keys.txt")
        .split_once("\n# ")
        .expect("tables");
    for section in sections.split("\n# ") {
        let (tables, rows) = section.split_once('\n').expect("rows");
        assert_rows(&format!("\n\n{rows}"), |row| {
            let (table, columns) = row.split_once(": ").expect("`table: columns`");
            told_of(
                &[tables],
                &format!("{CLIENT}supabase.from('{table}').select('{columns}');"),
            )
        });
    }
}

#[test]
fn names_of_functions_and_schemas() {
    assert_rows(include_str!("cases/names.txt"), |row| {
        let (code, sql) = row.split_once(" | ").expect("`code | sql`");
        told_of(&[sql], &format!("{CLIENT}{code}"))
    });
}

#[test]
fn several_projects_and_the_types_of_the_live_database() {
    assert_apps(include_str!("cases/projects_and_types.txt"), told);
}
