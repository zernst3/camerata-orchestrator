//! Which table of a longer SQL text a plain name is of, and what a query gives a name to.

use super::*;

const SHOP: &str = "create table orders (
      id serial primary key, total int not null, note text, user_id int, at timestamptz);
    create table users (id serial primary key, nick text, plan text);";
const PG: &str = "import { Pool } from 'pg';\nconst pool = new Pool();\n";

fn code(code: &str) -> Comparison {
    compared_with(&[SHOP], "", &[("src/q.ts", &format!("{PG}{code}"))])
}

fn asked(sql: &str) -> Comparison {
    code(&format!("await pool.query(`{sql}`);"))
}

fn wrong(sql: &str, expected: &str) {
    let found = asked(sql);
    assert_eq!(differences(&found), [expected], "{sql}");
}

fn right(sql: &str) {
    let found = asked(sql);
    assert!(
        differences(&found).is_empty(),
        "{sql}: {:?}",
        differences(&found)
    );
    assert!(
        found.not_compared.is_empty(),
        "{sql}: {:?}",
        found.not_compared
    );
}

const TOTL: &str = "column orders.totl (never made)";

#[test]
fn a_hole_far_from_a_name_hides_nothing_of_it() {
    wrong("select id, totl from orders order by id ${direction}", TOTL);
    wrong(
        "select id, totl from orders where id = ${id} limit ${n}",
        TOTL,
    );
    wrong(
        "select id from orders where totl > ${n} and note = ${note}",
        TOTL,
    );
    right("select id, total from orders order by id ${direction}");
}

#[test]
fn a_name_that_no_table_of_the_query_has_is_wrong() {
    wrong(
        "select nick, totl from orders join users on users.id = orders.user_id",
        TOTL,
    );
    wrong(
        "select id from users where id in (select user_id from orders where totl > 1)",
        TOTL,
    );
    wrong(
        "select (select max(totl) from orders o where o.user_id = u.id) from users u",
        TOTL,
    );
    right("select nick, total from orders join users on users.id = orders.user_id");
    right("select id from users where id in (select user_id from orders where total > 1)");
    // The rows of the outer query are seen inside.
    right("select id from users where exists (select 1 from orders where user_id = users.id and nick is not null)");
}

#[test]
fn a_query_with_names_of_its_own_is_read_through() {
    wrong(
        "with big as (select id, totl from orders) select id from big",
        TOTL,
    );
    wrong("with big as (select id, total from orders) select id from big join users using (id) where nik = 'a'",
        "column users.nik (never made)");
    right("with big as (select id, total as sum from orders) select id, sum from big");
    right("with big (a, b) as (select id, total from orders) select a, b from big");
    right("with recursive t as (select 1 as n union all select n + 1 from t) select n from t");
    right("select s.day, count(*) from (select date_trunc('day', at) as day from orders) s group by day");
}

#[test]
fn a_new_name_needs_no_as() {
    for sql in [
        "select total t from orders order by t",
        "select total * 2 dbl from orders order by dbl",
        "select case when total > 1 then 'a' else 'b' end kind from orders order by kind",
        "select total \"theTotal\" from orders order by \"theTotal\"",
        "select count(*) n from orders group by note having count(*) > 1 order by n desc",
        "select o.total t, u.nick who from orders o join users u on u.id = o.user_id order by who, t",
        "select total::text shown from orders order by shown",
        "select sum(total) over (partition by user_id order by at) running from orders",
        "select id from orders o where o.at > now() - interval '1 day'",
        "select extract(epoch from at) secs from orders order by secs",
        "select total as t from orders union all select id from users order by t",
    ] {
        right(sql);
    }
    wrong("select total t from orders order by t, totl", TOTL);
    wrong("select totl t from orders order by t", TOTL);
}

#[test]
fn a_new_row_without_a_needed_column_is_wrong() {
    let left_out = "column orders.total left out";
    for sql in [
        "insert into orders (note) values ($1)",
        "insert into orders (note, user_id) values (${note}, ${user}) returning id",
        "insert into orders (note) select nick from users",
    ] {
        let found = differences(&asked(sql));
        assert!(
            found.len() == 1 && found[0].contains("orders.total"),
            "{left_out} {sql}: {found:?}"
        );
    }
    right("insert into orders (total) values ($1) returning id, at");
    right("insert into orders (total, note) values ($1, $2) on conflict (id) do update set note = excluded.note");
    right("insert into orders values ($1, $2, $3, $4, $5)");
}

#[test]
fn a_plain_text_that_is_put_in_belongs_to_the_query() {
    for given in [
        "const cols = 'id, totl'; await pool.query(`select ${cols} from orders`);",
        "const cols = ['id', 'totl']; await pool.query(`select ${cols.join(', ')} from orders`);",
        "const cols = 'id, totl'; await pool.query('select ' + cols + ' from orders');",
        "await pool.query(['select totl', 'from orders'].join(' '));",
        "function build() { return 'select totl from orders'; } await pool.query(build());",
        "let sql = 'select id from orders where 1 = 1'; if (a) sql += ' and totl > 1'; await pool.query(sql);",
        "const by = a ? 'totl' : 'id'; await pool.query(`select id from orders order by ${by}`);",
    ] {
        assert_eq!(differences(&code(given)), [TOTL], "{given}");
        let good = code(&given.replace("totl", "total"));
        assert!(differences(&good).is_empty(), "{given}");
        assert!(good.not_compared.is_empty(), "{given}: {:?}", good.not_compared);
    }
}

#[test]
fn what_no_text_shows_is_said() {
    for given in [
        "export const a = (cols) => pool.query(`select ${cols} from orders`);",
        "export const a = (sql) => pool.query(sql);",
        "export const a = (b) => pool.query(b.text());",
        "export const a = (more) => pool.query(`select id from orders ${more}`);",
    ] {
        let found = code(given);
        assert!(differences(&found).is_empty(), "{given}");
        let said = !found.not_covered.is_empty() || !found.not_compared.is_empty();
        assert!(said, "{given}");
    }
}

#[test]
fn a_small_function_of_the_app_runs_the_sql_that_it_is_given() {
    for function in [
        "export async function q(sql, params = []) { return (await pool.query(sql, params)).rows; }",
        "export const q = async (text, values) => { const c = await pool.connect(); try { const r = await c.query(text, values); return r.rows; } finally { c.release(); } };",
        "export async function q(sql) { return pool.query({ text: sql }); }",
        "export async function q(sql) { const text = sql?.replaceAll('{{a}}', '$1').trim(); return pool.query(text); }",
        "async function inner(s) { return pool.query(s); } export const q = (sql) => inner(sql);",
    ] {
        let db = format!("{PG}{function}");
        for (query, expected) in [
            ("select totl from orders", vec![TOTL]),
            ("select total from orders", Vec::new()),
        ] {
            let use_it = format!("import {{ q }} from './db';\nexport const a = () => q(`{query}`);");
            let found = compared_with(&[SHOP], "", &[("src/db.ts", &db), ("src/use.ts", &use_it)]);
            assert_eq!(differences(&found), expected, "{function}");
        }
    }
}

#[test]
fn a_file_that_takes_the_rules_away_adds_rows_without_them() {
    let given = "await pool.query('alter table orders alter column total drop not null');
      await pool.query('insert into orders (note) values ($1)');";
    let found = code(given);
    assert!(differences(&found).is_empty(), "{:?}", differences(&found));
    let mut said = found.not_covered.values().flatten();
    assert!(said.any(|one| one.what.starts_with("new rows that SQL adds")));
}
