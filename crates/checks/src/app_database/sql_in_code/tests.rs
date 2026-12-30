use super::*;

fn read_all(files: &[(&str, &str)]) -> RepoDatabase {
    let files = files.iter().map(|(p, t)| (p.to_string(), t.to_string()));
    SqlInCode.read(&files.collect::<Vec<_>>())
}

/// `orders: id total | note`, with a `?` when nothing shows where the query goes.
fn asked(files: &[(&str, &str)]) -> Vec<String> {
    let found = read_all(files);
    let one = |q: &Query| {
        let Asks::Table {
            table: Shown::Shown(table),
            reads,
            writes,
            ..
        } = &q.asks
        else {
            panic!("{q:?}");
        };
        let open = match q.sql {
            Some(SqlGoes::ToTheDatabase) => "",
            _ => " ?",
        };
        format!(
            "{table}: {} | {}{open}",
            reads.names.join(" "),
            writes.names.join(" ")
        )
    };
    found.queries.iter().map(one).collect()
}

const PRISMA: &str =
    "import { PrismaClient, Prisma } from '@prisma/client';\nconst db = new PrismaClient();\n";

#[test]
fn a_text_behind_a_tag_or_in_a_call_is_a_query() {
    let code = format!(
        "{PRISMA}const a = await db.$queryRaw<{{ teamId: string }}[]>`\n  SELECT \"teamId\" FROM \"Order\" WHERE id = ${{id}}`;
         const q = 'delete from lines where ' + 'no > 1';
         await db.$executeRawUnsafe(q);"
    );
    assert_eq!(
        asked(&[("src/a.ts", &code)]),
        ["Order: id teamId | ", "lines: no | "]
    );
    let found = read_all(&[("src/a.ts", &code)]);
    assert_eq!(
        (found.queries[0].place.line, found.queries[0].place.end_line),
        (3, 4)
    );
}

#[test]
fn a_driver_gets_it_as_text_or_in_an_object() {
    let code = "import { Pool } from 'pg';\nconst pool = new Pool();
      export async function a() {
        const c = await pool.connect();
        await c.query('update orders set total = $1 where id = $2', [1, 2]);
        await pool.query({ text: 'select note from orders', values: [] });
      }";
    assert_eq!(
        asked(&[("src/a.js", code)]),
        ["orders: id | total", "orders: note | "]
    );
}

#[test]
fn a_text_that_nothing_runs_is_none() {
    let code = format!(
        "{PRISMA}log('select id from orders'); const help = 'select id from orders';
        ask(`Select a plan from the list`);"
    );
    assert!(asked(&[("src/a.ts", &code)]).is_empty());
}

#[test]
fn a_query_to_another_store_is_left_alone() {
    let own = "import { PrismaClient } from '@prisma/client';\nconst client = new PrismaClient();
      async function rawQuery(sql) { return client.$queryRawUnsafe(sql); }
      export default { client, rawQuery };";
    let other = "import { createClient } from '@clickhouse/client';\nconst c = createClient();
      async function rawQuery(sql) { return c.query({ query: sql }); }
      export default { rawQuery };";
    let code = "import prisma from './own';\nimport events from './other';
      export function a() { const { rawQuery } = prisma;
        return rawQuery(`select o.day from orders o where o.id = {{id::uuid}} ${more}`); }
      export function b() { const { rawQuery } = events;
        return rawQuery(`select e.day from events e`); }";
    let files = [
        ("src/a.ts", code),
        ("src/own.ts", own),
        ("src/other.ts", other),
    ];
    assert_eq!(asked(&files), ["orders: day id | "]);
}

#[test]
fn where_it_goes_is_said_when_the_code_does_not_show_it() {
    let code = "export const a = (db) => db.query('select id from orders');";
    assert_eq!(asked(&[("src/a.ts", code)]), ["orders: id |  ?"]);
}

#[test]
fn a_name_with_a_hole_is_no_name() {
    let code = format!(
        "{PRISMA}db.$queryRawUnsafe(`select o.id, o.${{key}} from \"${{schema}}\".orders o`);
        db.$queryRawUnsafe(`select o.id, o.${{key}} from orders o order by o.day`);"
    );
    assert_eq!(asked(&[("src/a.ts", &code)]), ["orders: day id | "]);
}

#[test]
fn a_part_of_another_statement_names_no_column_alone() {
    let code = format!("{PRISMA}db.$queryRaw`select o.id from orders o where ${{Prisma.sql`exists (select 1 from lines where total > 1)`}}`;
      db.$queryRaw`select o.id from orders o ${{Prisma.sql`select no from lines l where l.at > 1`}}`;");
    assert_eq!(
        asked(&[("src/a.ts", &code)]),
        [
            "lines:  | ",
            "orders: id | ",
            "lines: at | ",
            "orders: id | "
        ]
    );
}

#[test]
fn rows_that_another_text_of_the_file_names_are_no_table() {
    let code = format!("{PRISMA}const part = Prisma.sql`select v.id from views v join stats s on s.at = v.at`;
      const other = Prisma.sql`select c.id from coupons c`;
      db.$queryRaw`with stats as (select 1 as at) select o.id from orders o where o.id in (${{part}})`;");
    assert_eq!(
        asked(&[("src/a.ts", &code)]),
        ["coupons: id |  ?", "orders: id | ", "views: at id | "]
    );
}

#[test]
fn rows_that_a_piece_of_a_text_names_are_no_table() {
    let code = "const recent = `latest as (select id from orders)`;
      const { rows } = await pool.query(`with ${recent} select l.id from latest l`);";
    let code = format!("import {{ Pool }} from 'pg';\nconst pool = new Pool();\n{code}");
    let found = asked(&[("src/a.ts", &code)]);
    assert!(
        !found.iter().any(|one| one.starts_with("latest")),
        "{found:?}"
    );
}

#[test]
fn two_pieces_that_hang_on_one_condition_go_in_together() {
    let code = format!(
        "{PRISMA}const join = shop ? Prisma.sql`join lines l on l.order_id = o.id` : Prisma.empty;
         const by = shop ? Prisma.sql`and l.shop = ${{shop}}` : Prisma.empty;
         await db.$queryRaw`select o.id from orders o ${{join}} where o.total > 1 ${{by}}`;"
    );
    let found = read_all(&[("src/a.ts", &code)]);
    let open: Vec<&String> = found.queries.iter().flat_map(|q| &q.open).collect();
    assert!(open.is_empty(), "{open:?}");
    let all = asked(&[("src/a.ts", &code)]);
    assert!(
        all.iter()
            .any(|one| one.starts_with("lines: order_id shop")),
        "{all:?}"
    );
}

#[test]
fn a_value_in_two_brackets_is_no_name_in_a_piece_either() {
    let code = format!(
        "{PRISMA}const sql = `select no from lines ${{open ? 'where lines.state = {{{{state}}}}' : ''}}`;
         await db.$queryRawUnsafe(sql);"
    );
    for one in asked(&[("src/a.ts", &code)]) {
        assert!(
            one == "lines: no state | " || one == "lines: no | ",
            "{one}"
        );
    }
}
