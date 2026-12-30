//! Files that make one table twice, scripts that ran once, and databases that are no copy of the
//! files.

use super::*;

fn reasons_of(found: &Comparison) -> Vec<&str> {
    found.not_compared.iter().map(|n| &*n.reason).collect()
}

const FIRST: &str = "create table papers (id int, title text not null, summary text not null);";
const SECOND: &str =
    "create table if not exists papers (id int, title text not null, prompt text not null);";

/// The second statement does nothing where the first ran, and which ran is not known for sure.
#[test]
fn a_column_that_only_a_second_statement_names() {
    let found = compared(
        &[FIRST, SECOND],
        "supabase.from('papers').select('prompt');",
    );
    assert_eq!(differences(&found), Vec::<String>::new());
    let why = reasons_of(&found);
    assert!(
        why.len() == 1 && why[0].starts_with("it may not be there"),
        "{why:?}"
    );
}

#[test]
fn what_only_one_of_two_statements_needs_is_open() {
    let code = "supabase.from('papers').insert({ id });";
    let found = compared(&[FIRST, SECOND], code);
    assert_eq!(differences(&found), ["left out papers.title (needed)"]);
    assert_eq!(found.not_compared.len(), 2, "{:?}", found.not_compared);
}

#[test]
fn a_column_that_both_have_is_there_and_one_that_none_has_is_missing() {
    let found = compared(
        &[FIRST, SECOND],
        "supabase.from('papers').select('id, title');",
    );
    assert_eq!((found.differences.len(), found.not_compared.len()), (0, 0));
    let found = compared(
        &[FIRST, SECOND],
        "supabase.from('papers').select('id, tilte');",
    );
    assert_eq!(differences(&found), ["column papers.tilte (never made)"]);
}

/// A folder that makes no table belongs to the one that does.
#[test]
fn a_folder_that_only_changes_tables_is_no_database_of_its_own() {
    let more = [(
        "lib/supabase/migrations/0001_later.sql",
        "alter table papers add column deleted_at timestamp;",
    )];
    let asks = |names: &str| {
        let code = format!("supabase.from('papers').select('{names}');");
        compared_with(&[FIRST], &code, &more)
    };
    let found = asks("id, deleted_at");
    assert_eq!((found.differences.len(), found.not_compared.len()), (0, 0));
    assert_eq!(
        differences(&asks("id, note")),
        ["column papers.note (never made)"]
    );
}

/// The file that makes it once more took it away first.
#[test]
fn a_table_that_is_dropped_and_made_anew() {
    let anew = "do $$ begin drop table if exists papers cascade;
        create table if not exists papers (id int, prompt text not null); end $$;";
    let found = compared(&[FIRST, anew], "supabase.from('papers').select('prompt');");
    assert_eq!((found.differences.len(), found.not_compared.len()), (0, 0));
}

const DROPS: &str = "alter table papers drop column summary;";

/// It moved the old column to its new place before the migration took it away.
#[test]
fn a_script_that_moves_rows_may_ask_for_what_is_gone() {
    let script = format!("{CLIENT}supabase.from('papers').select('summary');");
    let with = |path: &str| compared_with(&[FIRST, DROPS], "", &[(path, &script)]);
    let found = with("scripts/migrate-summaries.ts");
    assert_eq!(differences(&found), Vec::<String>::new());
    assert_eq!(found.not_covered["shop"].len(), 1);
    // The rest of the same query is compared.
    let both = script.replace("summary", "summary, nope");
    let files = [("scripts/migrate-summaries.ts", both.as_str())];
    let found = compared_with(&[FIRST, DROPS], "", &files);
    assert_eq!(differences(&found), ["column papers.nope (never made)"]);
    // Any other script, and a name that was never there.
    assert_eq!(
        differences(&with("scripts/report.ts")),
        ["column papers.summary (removed)"]
    );
    let script = script.replace("summary", "sumary");
    let found = compared_with(&[FIRST], "", &[("scripts/migrate-summaries.ts", &script)]);
    assert_eq!(differences(&found), ["column papers.sumary (never made)"]);
}

/// Without a column of this name the query gives the number of rows.
#[test]
fn a_count_that_was_a_column() {
    let made = "create table visits (id int, count int);";
    let code = "supabase.from('visits').select('id, count');";
    let found = compared(&[made], code);
    assert_eq!((found.differences.len(), found.not_compared.len()), (0, 0));
    let renamed = "alter table visits rename column count to visits_count;";
    assert_eq!(
        differences(&compared(&[made, renamed], code)),
        ["column visits.count (renamed to visits_count)"]
    );
    let plain = "create table visits (id int);";
    assert_eq!(compared(&[plain], code).differences, []);
}

const SQL: &str = "import { Pool } from 'pg'; const pool = new Pool();
pool.query('insert into places (id, rank) values (1, 2)');
pool.query('insert into places (id) values (1)');";

#[test]
fn a_column_called_rank_is_one_like_any_other() {
    let made = "create table places (id int, rank int not null);";
    let found = compared_with(&[made], "", &[("src/places.ts", SQL)]);
    assert_eq!(differences(&found), ["left out places.rank (needed)"]);
    assert_eq!(found.differences[0].place.line, 3);
}

/// A check fills a database of its own, at any state of the migrations.
#[test]
fn a_database_in_memory_is_another_one() {
    let made = "create table places (id int, rank int not null);";
    let code = SQL
        .replace(
            "{ Pool } from 'pg'",
            "{ PGlite } from '@electric-sql/pglite'",
        )
        .replace("new Pool()", "new PGlite()");
    let found = compared_with(&[made], "", &[("scripts/check.ts", &code)]);
    assert_eq!(differences(&found), Vec::<String>::new());
    assert_eq!(reasons_of(&found), [reasons::ANOTHER_ADDRESS]);
}

/// Nothing calls it, and its name says what it gets.
#[test]
fn a_parameter_called_supabase() {
    let code = "export async function limit(supabase: any) { await supabase.from('papers').select('note'); }
        export async function other(store: any) { await store.from('papers').select('note'); }";
    let found = compared(&[FIRST], code);
    assert_eq!(differences(&found), ["column papers.note (never made)"]);
}

/// The app uses two tables and several columns that no file makes, so the database was changed by
/// hand. What a new row of such a table needs may have changed too, and the point names it.
#[test]
fn a_row_of_a_table_whose_files_are_behind() {
    let by_hand = "supabase.from('bills').select('id'); supabase.from('carts').select('id');";
    let code = format!(
        "{by_hand} supabase.from('papers').insert({{ id, title, state, owner }});
         supabase.from('papers').select('state, owner');"
    );
    let found = compared(&[FIRST], &code);
    assert_eq!(differences(&found), Vec::<String>::new());
    let why = reasons_of(&found);
    assert!(
        why.iter().any(|why| why.contains("leave out summary")),
        "{why:?}"
    );
    // Nothing else says that this table is behind.
    let code = format!("{by_hand} supabase.from('papers').insert({{ id, title }});");
    assert_eq!(
        differences(&compared(&[FIRST], &code)),
        ["left out papers.summary (needed)"]
    );
}

const MODEL: &str = "import { integer, pgTable, text } from 'drizzle-orm/pg-core';
export const papers = pgTable('papers', { id: integer('id'), title: text('title').notNull(),
  summary: text('summary').notNull(), COLUMNS });
export const bills = pgTable('bills', { id: integer('id') });
export const carts = pgTable('carts', { id: integer('id') });
export const lines = pgTable('lines', { id: integer('id') });
export const shops = pgTable('shops', { id: integer('id') });";

/// The models fill this database, and the migrations lack two tables. Several columns of one table
/// that they lack too are one open point, one column stays a difference.
#[test]
fn columns_of_models_that_fill_the_database() {
    let made = format!("{FIRST} create table lines (id int); create table shops (id int);");
    let with = |columns: &str| {
        let model = MODEL.replace("COLUMNS", columns);
        let files = [
            ("drizzle/0000_first.sql", made.as_str()),
            ("src/schema.ts", model.as_str()),
        ];
        let files: Vec<_> = (files.iter())
            .map(|(p, t)| (p.to_string(), t.to_string()))
            .collect();
        let repo = read(&files, &readers());
        compare(&BTreeMap::from([("shop".to_string(), repo)]))
    };
    let found = with("state: text('state'), owner: text('owner')");
    assert_eq!(differences(&found), Vec::<String>::new());
    let names = found.not_compared.iter().filter_map(|n| n.name.as_deref());
    assert!(names
        .into_iter()
        .any(|name| name.contains("papers.owner, state") || name.contains("papers.state, owner")));
    let found = with("state: text('state')");
    assert_eq!(differences(&found), ["column papers.state (never made)"]);
}
