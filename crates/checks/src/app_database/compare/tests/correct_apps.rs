//! Apps that are correct against their live database: no name is a difference, and the files count
//! as the ones that describe it. Each case once gave a wrong one or was built to give one.

use super::*;

pub(super) const SHOP: &str = "create table profiles (id uuid primary key, name text);
create table customers (id uuid primary key, name text, tier int);
create table orders (id uuid primary key default gen_random_uuid(), note text, customer_id uuid references customers (id), author_id uuid references profiles (id));
";

fn correct(name: &str, sql: &[&str], code: &str, more: &[(&str, &str)], wrong: &mut Vec<String>) {
    let found = compared_with(sql, code, more);
    let all = differences(&found);
    let second: Vec<String> = found.second_measure.differences.iter().map(said).collect();
    let open: Vec<String> = found
        .not_compared
        .iter()
        .map(|n| format!("{}: {}", n.name.as_deref().unwrap_or("-"), n.reason))
        .collect();
    let line = format!(
        "{name}: differences {all:?}, second measure {second:?}, described {}, compared {}/{}, open {open:?}",
        found.described, found.compared, found.queries
    );
    if !(all.is_empty() && second.is_empty() && found.described) {
        wrong.push(line);
    }
}

#[test]
fn a_correct_app_gets_no_difference() {
    let mut w = Vec::new();
    let shop = &[SHOP][..];
    correct(
        "second client on another project",
        shop,
        "const legacy = createClient(process.env.LEGACY_URL, process.env.LEGACY_KEY);
         legacy.from('invoices_2019').select('id, total'); supabase.from('orders').select('id');",
        &[],
        &mut w,
    );
    correct(
        "a ternary for the table and one for its columns",
        shop,
        "supabase.from(all ? 'customers' : 'orders').select(all ? 'id, tier' : 'id, note');",
        &[],
        &mut w,
    );
    correct(
        "a ternary for the table and one for the row",
        shop,
        "supabase.from(all ? 'customers' : 'orders').insert(all ? { tier: 1 } : { note: 'a' });",
        &[],
        &mut w,
    );
    correct(
        "a table through the key of a view",
        &[
            SHOP,
            "create view open_orders as select id, author_id from orders;",
        ],
        "supabase.from('open_orders').select('id, author:author_id(name)');",
        &[],
        &mut w,
    );
    correct(
        "a renamed key",
        &[
            SHOP,
            "alter table orders rename constraint orders_author_id_fkey to orders_author;",
        ],
        "supabase.from('orders').select('id, author:orders_author(name)');",
        &[],
        &mut w,
    );
    correct("a key that was made by hand, its column is in the files",
        &["create table profiles (id uuid primary key, name text); create table orders (id uuid, author_id uuid);"],
        "supabase.from('orders').select('id, author:author_id(name)');", &[], &mut w);
    correct(
        "one overload gets another name",
        &[
            SHOP,
            "create function find_order(id uuid) returns void language sql as $$ select 1 $$;
         create function find_order(no text) returns void language sql as $$ select 1 $$;
         alter function find_order(text) rename to find_order_by_no;",
        ],
        "supabase.rpc('find_order', { id });",
        &[],
        &mut w,
    );
    correct(
        "one overload moves to another schema",
        &[
            SHOP,
            "create function find_order(id uuid) returns void language sql as $$ select 1 $$;
         create function find_order(no text) returns void language sql as $$ select 1 $$;
         alter function find_order(text) set schema private;",
        ],
        "supabase.rpc('find_order', { id });",
        &[],
        &mut w,
    );
    correct(
        "a column called exclude",
        &["create table filters (id int, exclude boolean, word text);"],
        "supabase.from('filters').select('id, exclude');",
        &[],
        &mut w,
    );
    correct(
        "a column called exclude, added later",
        &[
            "create table filters (id int);",
            "alter table filters add exclude boolean;",
        ],
        "supabase.from('filters').select('id, exclude');",
        &[],
        &mut w,
    );
    correct("the rest of an object without one of its keys", shop,
        "const form = { note: 'a', password: 'b' }; const { password, ...rest } = form; supabase.from('orders').insert(rest);", &[], &mut w);
    correct(
        "a key taken out with undefined",
        shop,
        "supabase.from('orders').insert({ note: 'a', draft: undefined });",
        &[],
        &mut w,
    );
    correct("map with a rest", shop,
        "const all = [{ note: 'a', key: 1 }]; supabase.from('orders').insert(all.map(({ key, ...row }) => row));", &[], &mut w);
    assert!(w.is_empty(), "WRONG {}:\n{}", w.len(), w.join("\n"));
}

/// A table that no file makes is one table, also when the app goes on from it by two keys: they are
/// no tables and don't count for the measure.
#[test]
fn a_key_is_no_table_that_the_files_should_make() {
    let found = compared(
        &[SHOP],
        "supabase.from('posts').select('id, author:author_id(name), editor:editor_id(name)');
         supabase.from('orders').select('id');",
    );
    assert_eq!(differences(&found), ["table posts (never made)"]);
    assert!(found.described && found.second_measure.described);
    assert_eq!(found.tables.made_by_none, [Name::public("posts")]);
    assert!(reason(&found, "posts.author_id").contains("no key"));
}

#[test]
fn a_correct_app_with_statements_of_every_kind() {
    let mut w = Vec::new();
    correct("a dump by the command line", &["SET statement_timeout = 0;
SELECT pg_catalog.set_config('search_path', '', false);
CREATE EXTENSION IF NOT EXISTS \"pg_net\" WITH SCHEMA \"extensions\";
CREATE OR REPLACE FUNCTION \"public\".\"close_order\"(\"order_id\" \"uuid\", \"why\" \"text\" DEFAULT NULL::\"text\") RETURNS \"void\"
    LANGUAGE \"plpgsql\" SECURITY DEFINER
    AS $_$ begin update orders set note = $2; end; $_$;
ALTER FUNCTION \"public\".\"close_order\"(\"order_id\" \"uuid\", \"why\" \"text\") OWNER TO \"postgres\";
CREATE TABLE IF NOT EXISTS \"public\".\"orders\" (
    \"id\" \"uuid\" DEFAULT \"gen_random_uuid\"() NOT NULL,
    \"dueDate\" timestamp with time zone DEFAULT \"now\"(),
    \"tags\" \"text\"[] DEFAULT ARRAY['a'::\"text\", 'b,c'::\"text\"],
    \"customer_id\" \"uuid\",
    CONSTRAINT \"orders_check\" CHECK ((\"id\" IS NOT NULL))
);
ALTER TABLE ONLY \"public\".\"orders\" REPLICA IDENTITY FULL;
ALTER TABLE \"public\".\"orders\" OWNER TO \"postgres\";
CREATE TABLE IF NOT EXISTS \"public\".\"customers\" (\"id\" \"uuid\" NOT NULL, \"First Name\" \"text\");
ALTER TABLE ONLY \"public\".\"orders\" ADD CONSTRAINT \"orders_customer_id_fkey\" FOREIGN KEY (\"customer_id\") REFERENCES \"public\".\"customers\"(\"id\") ON DELETE CASCADE;
RESET ALL;"],
        "supabase.from('orders').select('id, dueDate, tags, buyer:customers!orders_customer_id_fkey(\"First Name\")');
         supabase.from('orders').select('buyer:customer_id(id)'); supabase.rpc('close_order', { order_id: 1 });", &[], &mut w);
    correct("made twice, by a query, as a partition, like another one", &[SHOP,
        "create table if not exists orders (id uuid, note text);
         create table old_orders as select * from orders;
         create table events (id int, at date) partition by range (at);
         create table events_2026 partition of events for values from ('2026-01-01') to ('2027-01-01');
         create table drafts (like orders including all);
         create table notes (extra int) inherits (orders);"],
        "supabase.from('old_orders').select('note'); supabase.from('events').select('at');
         supabase.from('events_2026').select('at'); supabase.from('drafts').select('note'); supabase.from('notes').select('note, extra');", &[], &mut w);
    correct("a function in the way of the standard", &[SHOP,
        "create function tidy(days int) returns void language sql begin atomic delete from orders where note is null; delete from customers where tier = 0; end;
         create table after_it (id int, last_one text);"],
        "supabase.rpc('tidy', { days: 1 }); supabase.from('after_it').select('last_one');", &[], &mut w);
    correct("blocks", &[SHOP,
        "do $$ begin if not exists (select 1 from information_schema.columns where column_name = 'paid') then alter table orders add column paid boolean; end if; end $$;
         do $x$ begin create table inner_one (id int, word text); exception when duplicate_table then null; end $x$;
         DO $$ BEGIN EXECUTE 'alter table orders add column built text'; END $$;"],
        "supabase.from('orders').select('paid, built'); supabase.from('inner_one').select('word');", &[], &mut w);
    correct(
        "renames and swaps",
        &[
            SHOP,
            "alter table orders rename to old_orders;
         create table new_orders (id int, state text);
         alter table new_orders rename to orders;
         alter table if exists only customers rename name to full_name;
         alter table customers rename column tier to level;
         alter table customers add column tier text;",
        ],
        "supabase.from('orders').select('id, state'); supabase.from('old_orders').select('note');
         supabase.from('customers').select('full_name, level, tier');",
        &[],
        &mut w,
    );
    correct(
        "schemas and migrations",
        &[SHOP],
        "supabase.from('orders').select('note'); supabase.from('drafts').select('word');",
        &[(
            "supabase/schemas/drafts.sql",
            "create table drafts (id int, word text);",
        )],
        &mut w,
    );
    correct(
        "another schema",
        &[
            SHOP,
            "create schema shop; create table shop.stock (id int, n int);
         create or replace view public.stock as select * from shop.stock;",
        ],
        "supabase.from('stock').select('n'); supabase.schema('shop').from('stock').select('n');",
        &[],
        &mut w,
    );
    correct("a check and a type with commas, words of the language as names", &[
        "create type state as enum ('a', 'b');
         create table t (id int, \"order\" int, state state default 'a', price numeric(10,2) default 0, \"user id\" int, key text, value jsonb, type text, date date, comment text, position int, year int generated always as (extract(year from date)) stored, constraint p check (price > 0 and id in (1,2)), action text, partition text, temp int, no int, include boolean, match text, set text, of text, on_off boolean);"],
        "supabase.from('t').select('id, order, state, price, key, value, type, date, comment, position, year, action, partition, temp, no, include, match, set, of, on_off').eq('user id', 1);", &[], &mut w);
    assert!(w.is_empty(), "WRONG {}:\n{}", w.len(), w.join("\n"));
}

#[test]
fn a_correct_app_with_queries_of_every_kind() {
    let mut w = Vec::new();
    let shop = &[SHOP][..];
    correct("select texts", shop,
        "supabase.from('orders').select(`id, customers!inner(id, name), author:profiles!orders_author_id_fkey(n:name::text), n:count(), customers(count)`, { count: 'exact', head: true })
            .eq('customers.tier', 1).order('customers(name)').order('name', { referencedTable: 'author' }).limit(1, { foreignTable: 'customers' });
         supabase.from('orders').select('id, ...customers(tier)').returns<Row[]>().maybeSingle();", &[], &mut w);
    correct(
        "a filter on a joined table that has to be there",
        shop,
        "supabase.from('orders').select('id, customers(id)').not('customers', 'is', null);",
        &[],
        &mut w,
    );
    correct(
        "a filter on a joined table, by its other name",
        shop,
        "supabase.from('orders').select('id, buyer:customers(id)').not('buyer', 'is', null);",
        &[],
        &mut w,
    );
    correct("or over two joined tables", shop,
        "supabase.from('orders').select('id, customers(id), profiles(id)').or('customers.not.is.null,profiles.not.is.null');", &[], &mut w);
    correct(
        "a short key in update",
        shop,
        "supabase.from('orders').update({ note }).eq('id', id).select().single();",
        &[],
        &mut w,
    );
    correct(
        "a comma at the end",
        shop,
        "supabase.from('orders').select('id,note,');",
        &[],
        &mut w,
    );
    correct("files of a bucket and the sign-in", shop,
        "supabase.storage.from('avatars').upload('a', f); const { storage } = supabase; storage.from('avatars').remove(['a']); storage.from('avatars').update('a', f);
         const files = supabase.storage; files.from('avatars').update('a', f); const box = () => supabase.storage; box().from('avatars').update('a', f);
         supabase.auth.signOut(); supabase.functions.invoke('a'); supabase.channel('a').on('b', c).subscribe();", &[], &mut w);
    assert!(w.is_empty(), "WRONG {}:\n{}", w.len(), w.join("\n"));
}
#[test]
fn a_correct_app_with_helpers_and_keys() {
    let mut w = Vec::new();
    let shop = &[SHOP][..];
    correct("helper with a filter for one table", shop, "const f = (q, s) => { if (s.tier) q = q.eq('tier', s.tier); if (s.note) q = q.eq('note', s.note); return q; };
      f(supabase.from('customers').select('id'), { tier: 1 }); f(supabase.from('orders').select('id'), { note: 1 });", &[], &mut w);
    correct("helper, columns by argument", shop, "const all = (q, by) => q.order(by); all(supabase.from('customers').select('id'), 'tier'); all(supabase.from('orders').select('id'), 'note');", &[], &mut w);
    correct("a function for one of two tables", shop, "const base = (t) => supabase.from(t).select('id'); base('customers').eq('tier', 1); base('orders').eq('note', 1);", &[], &mut w);
    correct("a method of the same name", shop, "class A { base() { return supabase.from('customers').select('id'); } } class B { base() { return supabase.from('orders').select('id'); } }
      const a = new A(); const b = new B(); a.base().eq('tier', 1); b.base().eq('note', 1);", &[], &mut w);
    correct("a helper that gives another query", shop, "const next = (q) => { log(q); return supabase.from('customers').select('id'); }; next(supabase.from('orders').select('id')).eq('tier', 1);", &[], &mut w);
    correct("a helper with two queries", shop, "const both = (a, b) => [a.order('tier'), b.order('note')]; both(supabase.from('customers').select('id'), supabase.from('orders').select('id'));", &[], &mut w);
    correct("the answer in a helper", shop, "const get = async (q) => { const { data } = await q; return data; }; const rows = await get(supabase.from('orders').select('id')); rows.filter('tier'); rows.order('tier');", &[], &mut w);
    correct("the answer of a helper at once", shop, "const get = async (q) => (await q).data; (await get(supabase.from('orders').select('id'))).in('tier');", &[], &mut w);
    correct("a callback", shop, "const run = (ask) => { const c = ask(supabase); return c; }; run((db) => db.from('orders').select('id')); run((db) => db.from('customers').select('tier'));", &[], &mut w);
    correct("a callback followed", shop, "const run = (ask) => ask().order('id'); run(() => supabase.from('orders').select('id')); run(() => supabase.from('customers').select('tier'));", &[], &mut w);
    correct(
        "then",
        shop,
        "supabase.from('orders').select('id').then(({ data }) => data).then((r) => r.eq('tier'));",
        &[],
        &mut w,
    );
    correct("a swap in a transaction", &[SHOP, "alter table orders rename column note to old_note; alter table orders add column note text; alter table orders drop column old_note;"], "supabase.from('orders').select('note');", &[], &mut w);
    correct("key renamed twice", &[SHOP, "alter table orders rename constraint orders_author_id_fkey to a; alter table orders rename constraint a to b; alter table orders rename to sales;"], "supabase.from('sales').select('b(name), orders_customer_id_fkey(name)');", &[], &mut w);
    correct("a key drawn again to another table", &[SHOP, "alter table orders drop constraint orders_author_id_fkey; alter table orders add constraint orders_author_id_fkey foreign key (author_id) references customers (id);"], "supabase.from('orders').select('author_id(tier)');", &[], &mut w);
    correct(
        "test client on the own machine",
        shop,
        "const t = createClient('http://localhost:54321', k); t.from('orders').select('id');",
        &[],
        &mut w,
    );
    assert!(w.is_empty(), "WRONG {}:\n{}", w.len(), w.join("\n"));
}
