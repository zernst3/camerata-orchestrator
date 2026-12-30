//! Words of SQL that are no columns, and names that a query does not give itself.

use super::*;

const SHOP: &str = "create table orders (
    id serial primary key, total int, shop_id int, state text, extra jsonb);";

fn asked(sql: &str) -> Comparison {
    let code = format!(
        "import {{ Pool }} from 'pg';\nconst pool = new Pool();\nawait pool.query(`{sql}`);"
    );
    compared_with(&[SHOP], "", &[("src/q.ts", &code)])
}

#[test]
fn words_of_one_database_are_no_columns() {
    for sql in [
        "select grouping(shop_id), state from orders group by grouping sets ((shop_id), (state))",
        "select shop_id, sum(total) from orders group by rollup (shop_id)",
        "select js.a from orders, json_table(extra, '$[*]' columns (a int path '$.a')) js",
        "select state from orders group by state with rollup",
        "select id from orders where id = 1 lock in share mode",
        "select id from orders where state = \"\"",
        "select id from orders for update skip locked",
        "select id from orders for no key update nowait",
        "select string_agg(state, ',' order by id) from orders",
    ] {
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
}

#[test]
fn a_word_that_nobody_knows_is_open_and_no_mistake() {
    for sql in [
        "select id from orders where total > 1 qualify",
        "select id from orders where id = 1 keep plan",
        "select id from orders order by total using fancy sort",
    ] {
        let found = asked(sql);
        assert!(
            differences(&found).is_empty(),
            "{sql}: {:?}",
            differences(&found)
        );
    }
    // Between two signs it is a column.
    let wrong = "select id from orders where totl > 1 and id = 2";
    assert_eq!(
        differences(&asked(wrong)),
        ["column orders.totl (never made)"]
    );
}

#[test]
fn a_name_that_the_query_does_not_give_is_said() {
    for (sql, name) in [
        (
            "with t as (select id from orders) select t.total from t, orders",
            "t.total",
        ),
        ("select x.id from orders o", "x.id"),
        ("select s.total from (select id from orders) s", "s.total"),
        ("select total from (select id from orders) s", "total"),
    ] {
        let found = asked(sql);
        assert!(
            differences(&found).is_empty(),
            "{sql}: {:?}",
            differences(&found)
        );
        let all = &found.not_compared;
        let is_said = all
            .iter()
            .any(|one| one.reason.contains(&format!("`{name}`")));
        assert!(is_said && found.compared == 0, "{sql}: {all:?}");
    }
    for sql in [
        "with t as (select id, total from orders) select t.total from t",
        "with t as (select * from orders) select t.total from t",
        "select orders.total from public.orders",
        "select s.n from (select count(*) n from orders) s",
        "select x.id from orders o ${joins}",
        "select g from generate_series(1, 3) g join orders on orders.id = g",
        "update orders o set total = v.total from (values (1, 2)) v (id, total) where v.id = o.id",
        "select e.value from orders, jsonb_each(extra) e",
    ] {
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
}

#[test]
fn what_is_not_read_of_a_statement_is_said() {
    let merge = "merge into orders o using new_orders n on n.id = o.id
        when matched then update set totl = n.total";
    let found = asked(&merge.replace("new_orders", "orders"));
    assert!(found
        .not_compared
        .iter()
        .any(|one| one.reason.contains("merge")));
    assert_eq!(found.compared, 0);
    let found = asked(merge);
    assert_eq!(differences(&found), ["table new_orders (never made)"]);
    for (sql, is_open) in [
        ("insert into orders (id, total) values ($1)", true),
        (
            "insert into orders (id, total) values ($1, $2), ($3, $4)",
            false,
        ),
        (
            "insert into orders (id, total) values ($1, coalesce($2, 1))",
            false,
        ),
        ("insert into orders (id, total) values (${values})", false),
    ] {
        let found = asked(sql);
        let said = found.not_compared.iter();
        let is_said = said
            .filter(|one| one.reason.contains("number of values"))
            .count()
            == 1;
        assert_eq!(is_said, is_open, "{sql}: {:?}", found.not_compared);
    }
}

#[test]
fn a_piece_names_rows_of_the_statement_around_it() {
    let code = "import { sql } from 'drizzle-orm';
      export const count = sql`(select count(*) from orders where orders.shop_id = shops.id)`;";
    let found = compared_with(&[SHOP], "", &[("src/q.ts", code)]);
    assert!(found.not_compared.is_empty(), "{:?}", found.not_compared);
}

#[test]
fn the_end_of_an_insert_belongs_to_no_part_of_its_query() {
    let sql = "insert into orders (id, total) select id, total from orders
        union all select id, 1 from (select id from orders) o on conflict (id) do nothing";
    let found = asked(sql);
    assert!(differences(&found).is_empty(), "{:?}", differences(&found));
    assert!(found.not_compared.is_empty(), "{:?}", found.not_compared);
}
