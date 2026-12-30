Cloud review (App against database)
Head: 94d423f24d8245e7d75f3ee8dae4adfb9b26c8fa
VERDICT: CHANGES

A large step: Prisma, Drizzle and SQL text are read, and models beside migrations are compared well. Twenty-eight
made-up models that are right gave no wrong report. Three things stand in the way of APPROVE: SQL in the code counts as
compared when it is not, it is held against the wrong database, and one app gets 32 reports for a database whose files
are behind it.

## Measurement

Both sets of apps are mine and were not named to the author. The answers were written before the first run. The first
set is the one of `usable-app-database-0.md`, the second one is new: five apps, three of them with SQL text, Drizzle
and Prisma. Nothing was changed in either after a run, with one exception that is said below.

| | First set | Second set | Together | The start, together |
|---|---|---|---|---|
| Planted faults | 24 | 30 | 54 | 54 |
| Reported for certain | 15 | 23 | **38 (7.0 of 10)** | 15 |
| Can't tell, with a reason | 9 | 3 | 12 | 23 |
| Passed over without a word | 0 | 4 | **4** | 16 |
| Correct look-alikes | 22 | 18 | 40 | 40 |
| False reports on them | 0 | 0 | **0** | 0 |
| False reports on the unchanged apps | 32 in one app | 0 | **32** | 0 |
| Can't tell on the unchanged apps, with places not read | 116 in 5 apps | 83 in 5 apps | **19.9 per app** | |

The ten apps have 0, 0, 0, 1, 8, 16, 22, 31, 39 and 82. The 82 are mostly queries in one language that no reader reads.

One look-alike of the second set is taken out: I had put its migration on the wrong table, and the check was right to
report it.

## The five points

1. **No false report: does not hold.** 32 on an unchanged app (must-fix 4), and eight made-up correct cases
   (must-fixes 2 and 3).
2. **8 of 10 for certain, none passed over: does not hold.** 7.0 of 10, four without a word.
3. **Fewer than two "can't tell" per app: does not hold.** 19.9. The three apps with Prisma, Drizzle and SQL text have 0, 0
   and 1.
4. **What is not read is said: holds for packages and languages, not for SQL text** (must-fix 1).
5. **Time: holds.** Three apps of 127,000 to 143,000 lines, all in the same unoptimised build: 1.1, 2.3 and 1.7 seconds
   at the start, now 1.8, 2.7 and 2.4.

## Must-fix

**1. SQL in the code counts as "compared" when names in it were left out.** All of these give "1 query, 1 compared",
no report, no open point and no coverage line, although `totl` is no column:

```ts
const cols = "id, totl";
pool.query(`select ${cols} from orders where id = $1`, [1]);          // a plain text in a constant
pool.query(`select totl from orders order by id ${direction}`);        // one hole, far from the wrong name
pool.query("select id, totl from orders where id in (select order_id from lines)");  // two tables
pool.query("with x as (select id from lines) select totl from orders");  // a WITH query
pool.query("insert into orders (id, total) values ($1, $2)", [1, 2]);   // leaves out a required column
```

- `alone()` gives back an empty list when a hole, a second table or a WITH query is there, and
  `Fields { all: true }` then says that all names are known. `adds_rows: false` does the same for new rows.
- A constant with a plain text should go into the text: that is the most frequent hole in the apps I looked at. What
  stays unclear has to make the query open, or be counted in the coverage line.
- Two more forms are not even counted as a query: `pool.query(build())` and
  `pool.query(["select totl", "from orders"].join(" "))`.
- Three of the four faults that were passed over come from here.

**2. SQL is held against the migrations although it goes to another database.** For supabase-js another address makes
the query open. For SQL nothing does, once a table of the same name is there. All of these are correct code and are
reported for certain (`nick` is a column of the other store):

- a second `new Pool({ connectionString: process.env.CRM_DATABASE_URL })` beside the first one,
- a `mysql2` or `better-sqlite3` client beside migrations that only PostgreSQL can run (`serial`, `timestamptz`),
- `db.query("select nick from users")`, where `db` is a parameter without a type. The code knows that nothing shows
  where this goes (`SqlGoes::NotShown`), and asks for it only when the table is missing.

**3. A new name without `as` is taken for a column.** Correct SQL, reported for certain:
`select total t from orders order by t`, `select total * 2 dbl from orders order by dbl`,
`select case when total > 1 then 'a' else 'b' end kind from orders order by kind`, and the same with a name in quotes.

**4. 32 false reports of 9 names in one unchanged app.** Already in the early look. Two used tables are made by no file,
and an index and the body of a function in the SQL files name columns that no file makes. So the files are behind the
database, table by table. Before this piece such an app got no report on a column that the files never had. The rule
text still says so, see "For the owner". A certain report needs more than "no file makes it" once a table shows
that sign.

## Not yet at the bar, by cause

These are not mistakes, but points 2 and 3 can't hold without them. Most frequent first:

1. **The address of the client may be another project**: 50 of the 199 open points and four of the twelve faults that
   can't be told. The whole app has one address, from one setting, with a default and a `trim()` behind it, or read from the
   settings file by a script. With one database in the repository and one setting for the address nothing points to a
   second project.
2. **A short way to import that the framework sets by itself** and that no `tsconfig.json` in the repository names. The
   client is then "not traced to a package", 15 times in one app.
3. **A row made by a function**: `insert(toRow(body))` and `insert(result.row)`, where the function gives back one
   object with plain names, or one of two objects (`{ error }` or `{ row }`). Two faults, about 10 open points.
4. **The table in a parameter whose type is a list of texts** (`table: "a" | "b"`), or in a loop over a list of
   plain texts. One fault, about 13 open points.
5. **A function in another file that adds filters under conditions.** Each condition is an open point for each caller, 12
   for one function, and one fault. All its names are plain texts, so all of them can be compared, whichever a run uses.
6. **A client in a field of an object that a wrapper hands in** (`ctx.client.from(...)`). One fault, 11 open points.
7. **A name that a migration renames and the types of the live database still have.** Two faults, both a note. The author
   put the question to the owner. My count agrees: option B would make both certain.
8. **`onConflict` with columns that have no unique rule.** One fault, passed over. Unique indexes are read now, so the
   target can be compared. Until then the coverage line should say that it is not.

## Later

- 69 open points of one app are one cause: queries in one language. For many unread files the coverage line says it once
  with their number. The same would fit here, as long as the number stays.
- The coverage line counts "queries that `drizzle-orm` builds" also in a repository that has only the schema file.
- SQL without any schema file gives one open point and not how many queries stand behind it.

## For the owner

**Tables made by hand and the rule text.** The rule says that with several such tables no single column is reported.
The author changed that. In my one app of this kind:

- *Option A, as in this piece:* 5 of 5 planted faults for certain, 32 false reports.
- *Option B, as the rule says:* 0 of 5 for certain, each of them "can't tell", no false report.

A way between the two (report a column only on a table that shows no sign of being behind) is not built, so it has no
number yet. I would not switch the check on with A.

The author's other questions stand on the design page. I add nothing to them.

## How this was checked

Both sets with the author's version and, for the start, with the base. The difference to the base: the comparison, SQL
in the code and the product side read, the schema files read in their main parts, the readers of the models and of
supabase-js only by measurement and by 100 small made-up apps. My counter reads long files and files in two-byte letters
as the product does. The 305 tests of the check pass. The switch is off.

## Added after the review: a third set of six new apps

Prepared for the third round and run once with the same head, `94d423f24d8245e7d75f3ee8dae4adfb9b26c8fa`. The verdict stays the same.

| | Third set |
|---|---|
| Planted faults | 27 |
| Reported for certain | 15 |
| Can't tell | 8 |
| Passed over | 4 |
| Correct look-alikes reported | 0 of 13 |

Prisma (one file and several files) and Drizzle: 7 of 7 for certain. Plain JavaScript with supabase-js: 3 of 3.

**A fifth must-fix: SQL that goes through a small function of the app is not looked at, and the run hardly says so.**

```ts
export async function q(sql: string, params: unknown[] = []) { return (await pool.query(sql, params)).rows; }
await q('UPDATE notes SET finished_at = now() WHERE id = $1', [id]);   // no such column: nothing is said
```

The same function under a name of the fixed list (`query`, `sql`, `one`, `run`, `execute`) is read, and the fault is certain.
Under `q`, `getRows` or `db_query` it isn't. One app has about 190 such calls. The coverage line gives them as **one** place of
"SQL queries that are put together while the app runs", the place inside the small function. So the run reads as if one query
was left out, not 190.
The name should not decide. A function that hands its own parameter to a call that is already known can be found by what it does.
Until then the coverage line should count its calls. Two of the four faults passed over come from this.

The other two are causes the review names already:

- An insert in SQL text that leaves out a required column (must-fix 1).
- `ON CONFLICT (column)` in SQL text without a unique rule. Cause 8 above names it only for `onConflict` of supabase-js. The
  SQL text needs the same.

All eight faults that can't be told have one cause, the address of the client (cause 1 above). In that app the setting is read through an
object that another file makes from the environment, and 196 open points stand on it. It also has a real second
database behind the same function, so a report there should say which of the two it was compared with.

## A short look at `8bfdf800b77e66e28296211bf5b5e06a5cb537b7`, before the second marker

No verdict. The same three sets of apps, and made-up queries of my own.

| | At marker 1 | Now |
|---|---|---|
| Planted faults, all three sets | 81 | 81 |
| Reported for certain | 53 | 59 |
| Can't tell | 20 | 20 |
| Passed over | 8 | 2 |
| Correct look-alikes reported | 0 of 53 | 0 of 53 |

No unchanged app got a new report, and SQL of several apps is now read that was left out before. The time of an app grows
by 10 to 45 percent in most apps, in a debug build.

**Solved:** names that were left out though the query counted as compared (must-fix 1), a new name without `as`
(must-fix 3), and small functions of the app that hand on SQL (must-fix 5), also through classes, objects and other files.

**Still open from the review:** the 32 reports where the files are behind the database (must-fix 4), and SQL to another
database (must-fix 2). These correct made-up apps are still reported for certain. Each has PostgreSQL migrations in its folder:

```ts
import Database from 'better-sqlite3';                       // a small store beside the PostgreSQL database
const db = new Database('cache.db');
db.prepare('select k, v from cache_items where k = ?').all();                    // "no such table"

const c = mysql.createPool('x');                             // mysql2
c.query('select nr from orders');                                                // "no such column"

const old = new Pool({ connectionString: process.env.LEGACY_DATABASE_URL });     // beside DATABASE_URL
old.query('select nr from customers');                                           // "no such table"
```

The package tells the kind of database, and a different setting tells a second address. Neither is used for this yet.
BigQuery, ClickHouse and DuckDB are kept apart correctly. A query through `expo-sqlite` is not reported, but no line says
that it was not read.

**New: correct SQL that is reported for certain.** Words of the language are taken for columns, or a table that the query
itself makes isn't seen:

| Text | Taken for a column |
|---|---|
| `select grouping(shop_id), state from orders group by grouping sets (...)` | `grouping` |
| `from orders, json_table(extra, '$[*]' columns (a int path '$.a')) js` | `a`, `int` |
| MySQL: `group by y with rollup` | `rollup` |
| MySQL: `where id = 1 lock in share mode` | `lock`, `share`, `mode` |
| SQLite: `where name = ""` | the empty name |

About 80 other awkward but correct queries are quiet, or say that a name may come from the query itself. A list of words will
always miss some. A safer way: a name that stands where the grammar can't have a column, or an unknown word followed by a
bracket or by another bare word, is "can't tell".

**New: faults that pass without a word.** Nothing in the result or in the coverage line shows them:

- A name that a `with` or a query in brackets doesn't give: `with t as (select id from orders) select t.total from t`.
  The columns of `t` are known here, so this can be certain.
- A short name that the query never makes: `select x.id from orders o`.
- `merge into`: its names aren't compared, and the query still counts as compared.
- `on conflict (column) do nothing` without a unique rule, as before. Both faults passed over in the table are this one.
- An insert that names two columns and gives one value.

The first four matter for "none passed over without a word". When they aren't compared, the query should not count as compared.

**What stands between here and 8 of 10.** 12 of the 20 faults that can't be told have one cause, the address of the client.
If all of them became certain, it would be 71 of 81. On the unchanged apps 241 of the 292 open points have the same cause.

## A second short look, at `efed68edb3e9f7b681689a6755f966adb0443376`, before the second marker

No verdict. Three more steps, the same three sets of apps. This is the largest gain so far.

| | At marker 1 | `8bfdf800b` | Now | What the page asks |
|---|---|---|---|---|
| Planted faults, all three sets | 81 | 81 | 81 | |
| Reported for certain | 53 | 59 | 65 (80 percent) | 80 percent |
| Can't tell | 20 | 20 | 13 | |
| Passed over | 8 | 2 | 3 | none |
| Correct look-alikes reported | 0 of 53 | 0 of 53 | 0 of 53 | none |
| False reports on the unchanged apps | 32 | 32 | 1 | none |
| Can't tell for each unchanged app, on average | 19.9 (first ten apps) | 18.3 | 4.1 | fewer than 2 |

**Solved:** the 32 reports in the app whose files are behind its database are now three open points with their true reason
(must-fix 4). SQL for another kind of database, or for a second address, is no longer held against the files as if it were
the same one (must-fix 2). The address of the client no longer blocks the third set. Of the five false reports on awkward
SQL, `grouping` and `json_table` are gone.

### New, and to be mended before the marker

1. **An ordinary fault becomes "can't tell" because its name is a word of SQL.** A column counts as "named in the SQL files"
   when the word stands anywhere in a statement that also names the table. So these wrong names on `orders` are all held back:

   ```sql
   create table orders (id uuid primary key, made_on date not null, note text,
     constraint positive check (total > 0), shop_id uuid references shops (id));
   create policy see on orders for select to authenticated
     using (exists (select 1 from shops where shops.id = orders.shop_id and shops.owner = auth.uid()));
   ```

   `key`, `date`, `text`, `check`, `select`, `policy`, `authenticated`, `positive` and `see` are words of the language, types,
   and names of rules. `owner` is a column of the other table, and the text even says so (`shops.owner`). With `zz` or `title`
   the same query is certain. The reason given, "more than one sign says that the database has it", isn't true then.
   One fault that was certain is lost this way in my sets. A name should count only where the statement uses it as a column
   of this table: in the list of an index on it, after `orders.`, or in a query that has only this table.
   The reader of names for SQL in the code can already tell that.
2. **A small function that takes the client first and the text second is no longer read, and nothing says so.** This was
   certain in the version before:

   ```ts
   export const fetchAll = (c: PoolClient, text: string) => c.query(text);
   fetchAll(await pool.connect(), 'select zz from orders');       // 0 queries, no line in the coverage
   ```

   It is the usual form for work inside a transaction. The same call written directly (`c.query('select zz ...')`) is certain.
3. **A new false report on an unchanged app: a needed value "left out".** The app has files for two databases in two folders, one for
   PostgreSQL and one for SQLite. Only the SQLite folder makes the table. The client in the app is a wrapper of its own
   with the form of supabase-js, and it adds the key to a new row by itself.
   Two causes. A client of Supabase is held against a table that only files of another kind of database make. And
   where the client may be a wrapper of the app, values that the wrapper adds aren't looked for.
4. **Two settings with "plain" words are taken for one address.** `INTERNAL_SUPABASE_URL`, `MASTER_SUPABASE_URL` and
   `SUPABASE_URL` in one app are three clients that the code itself keeps apart. A missing table of one of them is now reported for certain;
   it was "can't tell" before. The word list is good for one client whose name has a word more. When an app makes several
   clients from several settings, a word like `INTERNAL`, `MASTER`, `ADMIN`, `OWNER`, `SERVICE` or `PRIVATE` is no proof that
   they are the same. Those that say how one reaches the same database (`POOLED`, `DIRECT`, `REPLICA`, `READONLY`,
   `NON_POOLING`) are.
5. **A second SQLite file with a fixed name** (`new Database('cache.db')` beside `new Database(process.env.DATABASE_URL)`) is
   still taken for the database of the files.

### Still open from the look before

- `with rollup`, `lock in share mode` and an empty text in double quotes (SQLite) are reported for certain.
- Passed over without a word: a conflict target without a unique rule (all three faults in the table), a name
  that a `with` or a query in brackets doesn't give, a short name that the query never makes, the names in `merge into`, and
  an insert with fewer values than names.
- SQL through `expo-sqlite` isn't read, and no line says so.

### What makes the 65 open points on the 16 unchanged apps

| Reason | Points |
|---|---|
| The code does not show all of its names | 30 |
| The name is put together while the app runs | 16 |
| A condition decides what belongs to the query | 13 |
| Files behind the database, or tables that no file makes | 6 |

Four of the 16 apps have 60 of them. The first group is mostly a row that is built step by step or by a function, as in
`const row = {}; if (a) row.b = a;` or `toRow(input)`. The names that are shown there could be compared, and only the rest be open. The same goes for the conditions:
each branch names its columns, so each can be compared by itself. Several points in one file with one cause could be
one point with its places, as is done for the tables that are behind.

## A third short look, at `fb777bb1c11ec543014b68b7d277ffdf8dd4b332`, before the second marker

No verdict. Three more steps, the same three sets of apps. For the first time the planted faults are above 80 percent and
none is passed over. But the new reading of rows and of several apps in one repository reports correct code, eleven times in
my made-up apps. None of the eleven was reported by the version before. That has to be mended before the marker.

| | At marker 1 | `efed68edb` | Now | What the page asks |
|---|---|---|---|---|
| Planted faults, all three sets | 81 | 81 | 81 | |
| Reported for certain | 53 | 65 | 67 (83 percent; 18 of 24, 25 of 30, 24 of 27) | 80 percent |
| Can't tell | 20 | 13 | 14 | |
| Passed over | 8 | 3 | 0 | none |
| Correct look-alikes reported | 0 of 52 | 0 of 52 | 0 of 52 | none |
| False reports on the unchanged apps | 32 | 1 | 1 | none |
| Can't tell for each unchanged app, on average | 18.2 | 4.1 | 3.3 | fewer than 2 |
| Places not read whose client isn't traced, all 16 apps | 72 | 72 | 72 | said in the coverage line |

**Two corrections of my own numbers.** The 19.9 "can't tell" per app at marker 1, in the table of the look before, had the
places that aren't read in it, and the later numbers did not. The same way, marker 1 has 18.2. With every place that isn't read the row is
27.5, 13.0 and 12.2. I count the 72 places by themselves from now on, because the page wants them in the coverage line. And one of my
look-alikes was no look-alike: I had changed a name in one of two places, and the check has now found the other. It is
out of the count, so 52 are left.

**Solved:** a row from a function, from `result.row` or from `push` is read; a client from a context of React or from a
handler; a conflict target without a unique rule, names that a `with` or a query in brackets doesn't give, `merge into`, and
an insert with another number of values are all said now; `with rollup`, `lock in share mode` and an empty text in
double quotes no longer give a false report. Of 26 correct queries that
name their own rows, 25 got no word. The time is about 10 percent shorter than in the version before.

### New false reports, to be mended before the marker

1. **A second app of the repository with a project of its own.** Whether two clients may ask different projects is now asked
   only within one program. So in a repository with two apps, each has one address, and both are held against the same files:

   ```ts
   // apps/web/src/a.ts                                  the files are its own: supabase/migrations
   createClient(process.env.SUPABASE_URL!, key)
   // apps/partner/src/a.ts
   createClient(process.env.PARTNER_SUPABASE_URL!, key).from('orders').select('nr')     // reported for certain
   ```

   The same with `LEGACY_URL`, with the files in `apps/web/supabase` or at the root, with and without workspaces. Before,
   it was "can't tell" with the true reason. Two apps may share a file of settings or not: what counts is whether their
   addresses have the same name. When they differ, the files belong to one of them, and the check has to know which
   (the folder they stand in, the address without a word of its own) or leave both open.
2. **A row that is changed after a function gave it.** The names are looked for on the variable, but not on a field of it and not in a loop:

   ```ts
   const r = make(b); delete r.row.tmp; db.from('orders').insert(r.row);                  // `tmp` reported
   const r = make(b); r.row.shop_id = s; db.from('orders').insert(r.row);                 // `shop_id` "left out"
   for (const x of b) rows.push({ total: x.t }); for (const r of rows) r.shop_id = s;     // `shop_id` "left out"
   rows.forEach(r => { r.shop_id = s; });                                                 // the same
   rows.filter(r => { const k = r.keep; delete r.keep; return k; })                       // `keep` reported
   ```

   The rule that works for `row.note = note` is right: when something else may have changed the row, it is not shown. A loop over the
   list, a callback that gets its rows, and a write to `result.row.x` are such things.
3. **A function that gives several forms.** Every form is held against the table, also the one that never gets there:

   ```ts
   function toRow(b) { if (!b.t) return { error: 'x' }; return { total: b.t, shop_id: b.s }; }
   const r = toRow(b); if (r.error) return r; db.from('orders').insert(r);                // column `error` reported
   function toRow(kind, b) { if (kind === 'shop') return { title: b.t }; return { total: b.t }; }   // each table gets the other's names
   ```

   A name is certain when every form has it. Or when exactly one form fits the table but for this name. Otherwise the
   form isn't known. The first of the two examples is the usual way to give back an error.

### Still open from the look before

- **Names that are words of SQL** (`key`, `date`, `text`, `check`, `owner` of the other table) are held back with an untrue reason. One of
  my faults is lost by it.
- **A small function `(client, text)`** isn't read, and nothing says so. It is still a fault passed over without a word.
- **The false report on an unchanged app**: a needed value left out, though the app's own client adds it.
- **`INTERNAL`, `MASTER` and the like** still make several clients of one app one address. The new words for regions (`EU`,
  `US`) are the same case: regions mostly have the same tables, so leaving them is fine.
- **A second SQLite file with a fixed name**, and `expo-sqlite`, which no line mentions.
- New and small: `delete i from items i left join ...` and `insert ... as fresh on duplicate key update n = fresh.n` (MySQL), and
  `from (table orders) t`, are correct and get "none of them is `i.id`", which isn't true.

### What makes the 53 open points on the 16 unchanged apps

18 times not all names are shown, 16 times the name is put together while the app runs, 13 times a condition decides what
belongs to a query, 6 times the files are behind or don't make a table. Twelve of the 13 conditions are one helper in one app: three
queries with four conditions each. Said once with its places, it would be one point. Counted that way, one for each cause and file,
the 53 points are 34, which is 2.1 per app, and no fault is hidden by it.

### Added: `718ad117fc2dc8dbc6203f2a2734f0ec0037f663`, one step later

Made before the section above could be read. The same three sets: 67 certain, 14 can't tell, none passed over, 0 of 52 look-alikes, 1 false
report on the unchanged apps. "Can't tell" goes from 53 to 50, which is 3.1 per app.

- **Cause 3 is mended** (a function that gives several forms). The reason "only some forms of the row have it" is true and good.
- **Rows that a schema checks hold up well.** Of 21 correct made-up rows (`passthrough`, `omit`, `pick`, `extend`, `merge`, `transform`,
  `partial`, a union, a record, an array) only one is reported: a field with `z.never()`, which no row ever has. All three faults are certain.
- **Causes 1 and 2 are still there**, and cause 2 has one form more, which was "can't tell" one step before:
  `rows.push({ total }); rows[0].shop_id = s;` reports `shop_id` as left out.

## A fourth short look, at `450974727772751498a6df1f6ae691f0cf7989bf`, before the second marker

No verdict, no marker yet. The same three sets and the same 16 unchanged apps.

| | `718ad117f` | `450974727` |
|---|---|---|
| Planted faults | 81 | 81 |
| Reported for certain | 67 | 67 (one gained, one lost) |
| Can't tell | 14 | 14 |
| Passed over without a word | 0 | 0 |
| Correct look-alikes reported | 0 of 52 | 0 of 52 |
| False reports on the unchanged apps | 1 | 2 |
| Can't tell on the unchanged apps | 50 (3.1 per app) | **34 (2.1 per app)** |
| Clients that aren't traced | 72 | 60 |

**Good:** the short folder names of SvelteKit and Nuxt open files that weren't followed before, and in an unchanged app this found two true
differences. A name out of a list or a map is read. "A file takes it away and the types of the live database still have it" is a true reason.
`expo-sqlite` is in the coverage line. "Can't tell" is nearly at the page's limit of fewer than two.

**New, must be mended:** both come from one cause. A function that gets its table as a parameter is now read for every table that a
caller names, but a condition around the query isn't looked at:

```ts
async function remove(table: string, id: string) {            // callers: "tickets", "shows", "coupons", "photos"
  const { error } = await db.from(table).delete().eq("id", id);
  if (error && (table === "tickets" || table === "shows")) {
    await db.from(table).update({ hidden_at: now }).eq("id", id);     // only these two have the column
  }
}
```

1. **A false report:** `coupons.hidden_at` is reported for certain, though the condition keeps `coupons` away.
2. **A lost fault:** for `photos` the same query counts as a sign that the files are behind the database. A wrong name in another
   query on `photos`, certain before, is now one more name in that note, under a line that isn't its own.

`table === "a" || table === "b"`, `switch (table)`, `["a", "b"].includes(table)` and an early `return` should limit the tables. Where a
condition on the name isn't understood, the query should be "can't tell" and give **no sign** for "the files are behind". More generally, one query
on a variable table is one sign at most, not one for every table it may ask.

**Still open:** cause 1 (a second app with its own project: four of my made-up apps) and cause 2 (a row changed after a function gave
it, or after `push`: six). No example of either has changed since the last look. The false report about a needed value that the app's own client
adds, and `(table orders) t`, are also still there.

Time for the 16 apps is up by about a tenth, which is fine.

## A fifth short look, at `d72a480ffd361b4a5aefb41df2d374b6347d164d`, before the second marker

No verdict, no marker yet. **One of the two new steps can end the whole run without a result. Please mend that before anything else.**

| | `450974727` | `d72a480ff` |
|---|---|---|
| Planted faults | 81 | 81 |
| Reported for certain | 67 | 67 |
| Can't tell | 14 | 14 |
| Passed over without a word | 0 | 0 |
| Correct look-alikes reported | 0 of 52 | 0 of 52 |
| False reports on the unchanged apps | 2 | 2 (the same) |
| Can't tell on the unchanged apps | 34 (2.1 per app) | 34 (2.1 per app) |
| Clients that aren't traced | 60 | 59 |
| All places that aren't read | 131 | 62 |

The last line fell because the files of one app in a language that isn't read are now one point with their number. That is right, nothing is
hidden by it. The run is a little faster.

The measured apps don't show what is new in these two steps, good or bad. So I wrote 75 small made-up apps for it, and the numbers above
say nothing about what follows.

**Good:** the rows of a function are compared, both `returns setof orders` and `returns table (...)`: six of eight wrong ones are
certain, nine of eleven correct ones are quiet, and the other four (`out` arguments, a composite type) are "can't tell" with a true reason. A helper that gets a column as a
parameter, a function given to a helper, two pieces of SQL under one condition and extensions that only make functions all work as they should.

**New, must be mended.** In the step before, all of these were "can't tell", except where point 6 says otherwise:

1. **The run ends with a stack overflow.** A name gets a new value that comes out of its own old one, by way of a rest:

   ```ts
   let row = { total: b.t, shop_id: b.s, note: "x" };
   const { error } = await db.from("orders").insert(row);
   if (error) {
     const { note, ...rest } = row;
     row = rest;                       // row -> rest -> row -> ...
     await db.from("orders").insert(row);
   }
   ```

   This is ordinary code: try again without the new column. The process is aborted, so no other result of the run is left either. The new
   lookup of every value of a name has to remember which names it has already been to. A test for the text of the name isn't enough, because the way back
   goes through another name. It would be good to have one limit for the whole reader of rows, so that the next new way can't do the same.
2. **A name that is used twice is reported falsely for certain.** `payload = { title }`, `insert(payload)` into `shops`, then `payload = { total, shop_id }`,
   `insert(payload)` into `orders`: both queries get all the names of both objects, and three true columns are reported as never made. The same with
   an `if` and an `else` that each fill the name and each ask their own table. A value counts for a query only when it is given before the query, isn't
   replaced in between, and doesn't stand in another branch. Where that isn't clear, "can't tell" was the better answer.
3. **A list with a new value that is filled afterwards** (`rows = b.map(...)`, then `rows.forEach((r) => { r.shop_id = s; })`) is reported for a missing
   needed column. This is the old cause 2, and the new step opens one more way into it.
4. **Another project with the app's own one in reserve.** `PARTNER_SUPABASE_URL ?? SUPABASE_URL` now counts as the app's own project, so
   every table and column of the partner is reported for certain. The code does show that the own project may be asked, but not that it has
   the partner's names. A way that keeps your gain: take it as the own project only when every table that is asked through this client is made by
   the files, else "can't tell" as before.
5. **A shape written by hand is taken for the client of Supabase.** `type Box = { from(table: string): any; rpc(name: string): any }` on a value
   that comes from another package gives a certain report. Where the value leads to another package, the package decides and not the type.
6. **Lists that change after they are made.** `const COLS = ["id"]; COLS.push("wrong"); select(COLS.join(", "))` is **passed over without a word**, and
   `COLS.pop()` gives a false report. A list of tables with a later `push` is passed over too, and already was in the step before. `let [by, value] = [...]`
   with a later `by = "total"` is reported falsely. A list or a pair counts only when nothing changes it, else "can't tell".

**Still open from the looks before:** cause 1 (a second app with its own project: four made-up apps), cause 2 (a row changed after a function gave it, or
after `push`: six), the condition on the name of a variable table (the false report and the lost fault from the fourth look), and `(table orders) t`.
None of these examples has changed.

### The same version on four apps that nobody has looked at

The 16 apps above have now been measured nine times, so I took four new ones: three of usual size and one of 440,000 lines with 2,100 SQL files.
Nothing was planted. More new apps are kept for the second marker and haven't been run.

| | 16 known apps | app 17 | app 18 | app 19 | app 20 (very large) |
|---|---|---|---|---|---|
| Queries | | 262 | 140 | 15 | 3,352 |
| False reports | 2 | 0 | 0 | 0 | 0 |
| Can't tell | 2.1 per app | **6** | **8** | **4** | 98 |
| Client not traced, or other places not read | 3.9 per app | 8 | 0 | 1, and 17 in a built bundle | 272 |

**Good:** no false report in 3,700 queries, and app 20 is read in 25 seconds in my debug build.

**Not good:** on the three apps of usual size, "can't tell" is 6 per app where the known ones have 2.1. So point 3 isn't as near as the
known apps make it look. Measure your next steps on apps that you haven't used yet as well.

**7. App 19 ends the run too, for another reason.** `opens` in `tag_types.rs` counts `depth -= 1` below zero. It needs a `<` before an arrow that
stands right before a text: `const small = n < 10; list.map((x) =>`${x}`)`. With overflow checks on, as in a debug build and in the tests, that is a panic.
A release build only wraps around, so this is smaller than point 1, but `checked_sub(1)?` is all it takes. The code has been there since the first
marker. It shows that one file can take away the answer for a whole repository: it would be good to catch a panic for each file and to name that file as not read.

**8. One built bundle takes 36 seconds.** With point 7 mended in my copy, app 19 takes 36 seconds, and 0.15 without one file of 840 KB, a built bundle in a
folder that isn't called `dist` (`public/assets/index-<letters>.js`). The version from before this work didn't end within three minutes. The
bundle also gives 17 of the 22 open points of this app and is taken for "a migration in code", though the source it was built from stands beside it. A
built file (a hash in its name, or lines of many thousand signs) should be one point in the coverage line and not be read.

**What the open points are made of.** Ordered by how many they are, all examples made up:

| Cause | Form |
|---|---|
| The client comes out of the context of a request (nearly all 272 in app 20) | a step before does `c.set("db", client)`, then `const { db } = c.var` or `c.var.db.from(...)`. `c.get("db")` is read already |
| A list goes in piece by piece | `rows.slice(i, i + 500)`, or `for (const part of chunks(rows))` with an own `chunks` |
| Each item is spread into a row, and the items come from a parameter, a checked input or another function | `lines.map((line, i) => ({ ...line, order_id: id, sort: i }))` |
| The client is a shape written by hand whose `from` isn't beside a `rpc` (all 8 in app 17) | `client: BillingClient`, and the callers give the real client. What the callers give should decide, see also point 5 |
| The row lies in a field of what a function gives back | `const found = pick(list); if (found) insert(found.values)` |
| A list of tables that is copied or turned round | `[...TABLES].reverse()`, and `created.push({ table: "orders", id })` with a loop over `created` |
| A table joined to a view | `from("orders_view").select("id, shops(name)")`: the view takes the key over from its table |
| Really unknown | names of the caller's choice, a column name out of a request. Here "can't tell" is right |

## A sixth short look, at `af63c0e7a941290df3e14e4fb13d92e0be054138`

No marker yet, so no verdict. The four earlier sets and the 16 unchanged apps give the same numbers
as at the fifth look. **The step itself brings new false reports, please mend it first.**

### New in this step

1. **A `psql` order takes the statement behind it along.** `\echo`, `\set`, `\connect`, `\if` or
   `\restrict` in front of a `create table`: the order should end with its line, but the whole
   statement is gone, and the table is then "never made", for certain. Newer versions of `pg_dump`
   write `\restrict` at the top of every dump, so the first table of such a dump is lost. Before this
   step the point was open. The new test has only a `select` behind the order; put a `create table`
   and an `alter table` there.
2. **"Nothing that the database could run" is too wide.** What doesn't hold `alter`, `create` or
   `drop` now counts as nothing. `rename table a to b` (MySQL) and `exec sp_rename` (SQL Server)
   do change names, and both are now reported for certain as "never made". A safe rule names what
   counts as nothing (a line of a result, an order of `psql`) and leaves all else unread.
3. An order that reads another file (`\i`) or runs the answer of a query (`\gexec`) makes tables
   that the check can't see. A table named only there is "never made" for certain. This was so before.

### Two causes that were there before

4. **"The schema files are behind the database" rests on any word of a statement.** The table counts
   as changed by hand when one statement names the table and the missing column. But a column type
   (`date`, `text`), another table (`references bill (id)`), a column of a joined table in a view and
   one of another table in a policy are such words too. In each of these five made-up cases a real
   fault goes from "for certain" to "can't tell", with a reason that isn't true. `date` is a likely
   mistake, so this costs real findings. Only a name that stands where a column of *this* table
   stands (index, constraint, `update`, `insert`, `alter column`) is a sign.
5. **A dump of another kind of database is laid over the schema.** An app has a Postgres schema and,
   in a folder for old things, a MySQL dump with a table of the same name. The columns of both are
   put together: a required column of the old table is "left out" for certain (one false report on an
   unchanged app), and a column that only the old table has passes without a word. Backticks,
   `ENGINE=` and `AUTO_INCREMENT` say which kind a file is; where two kinds make the same table, keep
   them apart or say "can't tell".

### Four more apps with planted faults

Four apps that nobody had looked at, all cases written before the first run.

| | planted | for certain | can't tell | passed over | false reports |
|---|---|---|---|---|---|
| faults | 25 | 21 | 4 | 0 | |
| correct look-alikes | 11 | | | | 0 |

- That is 84 of 100, over the 80 that the page asks for. **All sets so far: 88 of 106 for certain (83
  of 100), 18 can't tell, none passed over, 0 false reports on 63 look-alikes.**
- The four that stay open: a conflict target without a unique rule (one), a column and a function
  that a later file takes away while the types still have them (two, the reason is true), and cause 4
  (one).
- The five apps unchanged: 2, 0, 2, 3 and 10 "can't tell" (3.4 per app; the 10 are one old script),
  and 5 places not read in one app: a client that a callback gets, where the callback stands in an
  object that is given to a function.
- Differences on the unchanged apps: 1 false (cause 5) and 4 that are right.
- One of the apps builds its queries with `knex`. The coverage line says so, but with "2 places"
  where there are dozens of queries. A reader takes that for a small gap.

## A seventh short look, at `f2e00942f1116f0d59e666f4a788895a5dba0112`

No marker yet, so no verdict. This step was probably written before the sixth look could be read:
its causes are all still there, and so are the two crashes (`row = rest`, and `tag_types.rs` line 32).
**Please begin with the four at the top of the sixth look and the crashes: they give false reports or
no report at all.**

| | `af63c0e7a` | `f2e00942f` |
|---|---|---|
| Planted faults, four sets | 106 | 106 |
| Reported for certain | 88 | 88 (one won, one lost) |
| Can't tell | 18 | 18 |
| Passed over | 0 | 0 |
| Correct look-alikes reported | 0 of 63 | 0 of 63 |
| Can't tell on the 16 unchanged apps | 34 (2.1 per app) | the same |
| Clients not traced on the time and coverage apps too | 59 | **42** |
| Places not read, all apps | 62 | **45** |

**Good:** a parameter that is called `supabase` is read (17 places won, no false report on the unchanged
apps); a column `count` that a migration took away is found; a table made twice no longer gives a
needed column that isn't; `rank` is a column like any other.

### New in this step

1. **"The files are behind" now takes a needed column along.** What a new row leaves out goes into the
   same open point. Together with cause 4 of the sixth look (any word of a statement counts as a
   sign) this costs one more planted fault: the code writes a wrong column whose name is a common
   word, so the needed column that it leaves out is no longer reported. Mend cause 4 first, then this
   rule is right.
2. **A script that moves rows loses all its faults with the one that is excused.** The script asks for
   `note`, which a later migration takes away, and in the same query for `nope`, which no file ever
   made. `nope` was reported for certain before, now nothing says it. Take away only the differences
   that a later migration explains.
3. **A client is believed by its name alone.** `async function save(supabase)` that nobody calls counts
   as the app's own client also where nothing else says so. With two addresses in the app, "can't
   tell" is given, which is right. Without calls I have no wrong case from a real app, so this is only
   a note: a value of another library with this name would be reported falsely.

### There before, found now

4. **A table that is dropped and made anew hides its old columns.** `drop table items; create table
   items (id, body)`, and the code still asks for `note` of the first one. The answer is "no file makes
   `note`, and more than one sign says that the database has it". Both halves are wrong: a file made it,
   and a later one took it away. That is a certain fault (cause 4 again: the first
   `create table` is read as a sign).

## An eighth short look, at `9ffd4e18dfa6c27ce4966e1ebff3884f27d8e5ad`

No marker yet, so no verdict. **This is the biggest step so far, and every number got better.**

| | `f2e00942f` | `9ffd4e18d` |
|---|---|---|
| Planted faults, four sets | 106 | 106 |
| Reported for certain | 88 | **92** |
| Can't tell | 18 | 14 |
| Passed over | 0 | 0 |
| Correct look-alikes reported | 0 of 63 | 0 of 63 |
| Can't tell on the 16 unchanged apps | 34 (2.1 per app) | **25 (1.6 per app)** |
| Places not read on them and on the time and coverage apps | 45 | 45 |

**Mended, checked with my own forms:** both crashes; the signs that rested on any word of a statement
(all eleven forms); the orders of `psql`, `rename table`, `\i`, `\gexec`; a script that lost all its
faults with the excused one; a table dropped and made anew; one row used for two tables; what is set
after the query, in the other branch, in a loop, on `result.row`, in a list that is filled later.

**On the nine newer apps:** 119 can't tell. One of them has 3,352 queries and 89 of the open points
(under 3 for 100 queries), the other eight have 30, or 3.8 per app. So the third point holds on the first
16 apps and not yet on the newer ones.

### Must be fixed: passed over without a word

1. **A needed column that only some forms of a row leave out is not mentioned at all.** All of these give
   neither a report nor a "can't tell": `insert(x ? { kind } : { note })`, `if (x) row = { kind }; else row =
   { note }`, a row replaced inside an `if`, and two rows pushed into a list of which one lacks it. Where
   every form is written out, the insert fails for certain in the one that lacks the column. Where the
   column is set under an `if` (`if (x) row.kind = k`), "can't tell" is the true answer.
2. **A wrong column in one of two values of a name went from certain to "can't tell".** `if (x) row = {
   kind, nope } else row = { kind }`: both forms are shown and both reach the query, so `nope` is a certain
   fault, as it still is for `if (x) row.nope = 1`.

### Must be fixed: false reports

3. **A branch that leaves the function still counts.** `if (x) { row.nope = 1; return row; } await
   insert(row)` reports `nope`; the same with `throw`. What is set in a block that always ends in
   `return`, `throw`, `continue` or `break` never reaches the code behind it.
4. **A row that has a second name.** `const same = row; same.kind = k`, and new in this step: `rows.push(row);
   row.kind = k; insert(rows)` say that `kind` is left out. The row in the list is the same object.
5. **`row.kind ??= k` and `||=`** are not read as giving the column.
6. **Names taken out by a filter.** `Object.fromEntries(Object.entries(all).filter(([k]) => k !== "nope"))`,
   or with a list of the allowed names, keeps all names in the check. New in this step where the row
   replaces itself. If the callback looks at the key, the names are not known.
7. **`({ nope, ...row } = row)`**: taking a name out without a declaration was "can't tell", now `nope` is
   reported.

### What would win the most on the newer apps

- **A client that a web framework carries along:** `c.set("db", client)` in a middleware, `c.var.db` or
  `c.get("db")` in the routes. Most of the 272 places that are not read in the largest app come from
  this. It is a common way to do it, and the type of the variables is written in the code.
- **A row that comes out of a schema:** `const body = await readJson(c, z.object({ ... }))`, then
  `update(body)`. The schema is written there and gives the names.
- **A filter put together as text for `.or()`**, and a query that goes on in `if` steps.
- A client under a type of the app's own that is only an interface with `from`.

## A ninth short look, at `cd2fb048e3fe0f5aec1a0bde7164b0d370242fde`

The design page says "ready for review 2", but the marker is not there yet, so no verdict. **Please read the first
two points before you set it: one large app takes ten times as long, and correct code of a very common
kind is now reported.**

| | `9ffd4e18d` | `cd2fb048e` |
|---|---|---|
| Planted faults, four sets | 106 | 106 |
| Reported for certain | 92 | **93** |
| Can't tell | 14 | 13 |
| Passed over | 0 | 0 |
| Correct look-alikes reported | 0 of 63 | 0 of 63 |
| Can't tell on the 16 unchanged apps | 25 (1.6 per app) | 32 (2.0 per app) |
| Reports on them, one wrong and one doubtful | 2 | **0** |
| Places not read in the largest app | 272 | **6** |

### Must be fixed: the time

The largest app takes **201 seconds instead of 21**. The step that tells a dump for another kind of
database asks for each SQL file beside the migrations what kind *every* migration has. With many
loose files and thousands of migration lines that is files times files. Work the kinds of the
migrations out once, before the loop. All other apps take as long as before, or less.

### Must be fixed: "a needed column that one written form leaves out"

The rule from my last look is right only where that form surely gets to the insert. It counts every
form that is written out, also where the same condition that chose the form chooses the query. All of
these are correct and are now reported for certain (they were quiet before):

- `const row = isNew ? { kind, note } : { note }; if (isNew) insert(row); else update(row).eq(...)`, also with
  `let` and two `if`, with a ternary around the two queries, and with a `return` after the update.
  This is how very many forms save a new or an old entry.
- `let row = { note }; if (!row.kind) row = { ...row, kind }`: the first form only stays when it has it.
- `switch` with a `default` where each case gives the row a value: the value before it never gets there.
- `let row = { note }; try { row = { kind } } catch { return }`: neither does it here.
- `for (const x of list) { const next = { ...row, kind }; row = next; }`: the old value stays only for an empty list.

What is safe: for certain only when no other query in the function gets the same row and nothing but
`if` with both sides, a ternary in the insert itself, or two rows of one list makes the forms. In
every other case "can't tell".

### Also must be fixed

- **Two tables by the same condition:** `const row = isUser ? { name } : { kind, note }; if (isUser)
  users.insert(row); else items.insert(row)` reports four false columns (was so before).
- **`{ const { tmp, ...rest } = row; row = rest; }`** in a block of its own reports `tmp`. It was "can't tell"
  before this step.

### Good, checked with my own forms

All seven points of the last look; a branch that leaves; second names; the framework's context (266 more
places of the largest app are read); another project with the own one in reserve; a store on the
device; a dump for another kind of database (the false report on an unchanged app is gone); a list of columns that is
changed later; built files, which the coverage line names. None of the four sets lost a fault.

### Can't tell

Seven of the 32 points are one place: a condition on the name of the table (`table === "a" || table ===
"b"`) stands right around the query. It names the two tables, so the others need not be asked.
On the nine newer apps the number is higher again (the table below), because more is read now.

| Nine newer apps | `9ffd4e18d` | `cd2fb048e` |
|---|---|---|
| Queries compared, of all | 3,778 of 3,975 | 4,014 of 4,243 |
| Can't tell | 119 | 140 |
| Not read | 300 | **18** |

One of these apps has 100 of the 140, 2.8 for 100 queries. The other eight have 40, or 5 per app; half
of that is one app whose only other source is an old dump of MySQL.

## A tenth short look, at `dc0daf3d3f2d3bc5621fe302145036b7d9503fba`

No marker yet, so no verdict. **Both urgent points of the last look are mended, and nothing was lost by it. I
know of no false report any more, neither on an app nor in my own forms.** From my side nothing stands
against setting the marker. What decides then are two apps with planted faults that nobody has run yet.

| | `cd2fb048e` | `dc0daf3d3` |
|---|---|---|
| Planted faults, four sets | 106 | 106 |
| Reported for certain | 93 | 93 (88%) |
| Can't tell | 13 | 13 |
| Passed over | 0 | 0 |
| Correct look-alikes reported | 0 of 63 | 0 of 63 |
| Can't tell on the first 16 apps | 32 (2.0 per app) | **25 (1.6 per app)** |
| Can't tell on the nine newer apps | 140 | 140 |
| Time of the largest app | 201 s | **21 s** |

Checked with 50 forms of my own: one row for an insert and an update in ten ways, two tables by the same
condition, a `switch`, `try` and `catch`, a loop, and conditions on the name of the table in ten ways. All correct
ones are quiet or "can't tell". A fault that is in every form of the row is still certain.

### The third point: where the open points on the newer apps come from

Without the very large app (100 points on 3,620 queries) the eight others have 40, or 5 per app:

| Cause | Points |
|---|---|
| Not all names of a row are shown | 11 |
| The files don't make several of the tables (two apps) | 10 |
| An old dump for another kind of database makes the table (one app, one file) | 9 |
| All others | 10 |

19 of the 40 are **three things, each said again for every table**. "The files don't make these tables: a, b, c" is
one thing for a person to look at, and one point with all tables and places in it hides nothing. The same with one old dump.
That alone brings the eight apps to about 3 per app.

In the large app 72 of the 100 are "not all names are shown". The most common reasons there: a row that is copied
from a parameter or an item of a list (`{ ...line, quote_id }`), a `patch` or `body` that comes in through
a type or a schema, and a filter put together as text for `.or()`. The names that *are* shown are compared all the same, so only
the rest is open.

**For the owner:** whether the third point counts per app or per 100 queries is not mine to decide. In
numbers: the large app has 2.8 for 100 queries, the eight others 6.4, the first 16 apps 1.6.

## An eleventh look, at `df12a2c1d2ed8f45bf45af573e66477cabde5b53`, with two apps that nobody had run

There is no marker yet, but little time is left. So I ran the two new apps with their planted faults now. The
expected answers were written down before. **They show one cause that decides between "far from usable" and "usable" on a whole
app. Please take it before anything else.**

| Two new apps | Start | `df12a2c1d` | The same with cause 1 taken away by hand |
|---|---|---|---|
| Planted faults | 17 | 17 | 17 |
| Reported for certain | 0 | 4 | **14** |
| Can't tell | 11 | 13 | 3 |
| Passed over | 6 | 0 | 0 |
| Correct look-alikes reported | 0 of 8 | 0 of 8 | 0 of 8 |
| Can't tell on the unchanged apps, in queries | 33 | 33 of 40 | **0** |

### Must be fixed before a marker

1. **A small function that reads a setting.** `function env(name) { const value = process.env[name]; if (!value) throw ...;
   return value; }` and `createClient(env("SUPABASE_URL"), ...)`. The check takes the name of the *parameter* for the
   address: "its client has the address `name`, which may be another project". That is untrue, and it
   opens every query of the app as soon as another client (in the browser, with `VITE_SUPABASE_URL`) stands beside it. The
   same with an arrow function, with `Deno.env.get(name)`, and with the url in a `const` first. With `get(process.env, "SUPABASE_URL")`
   it works already. It has to be the text that the call gives. This is a very common way to write it.
2. **The same cause gives a false report.** `createClient(env("PARTNER_SUPABASE_URL"))` beside
   `createClient(env("SUPABASE_URL"))`: both have the address `name`, so they count as one project, and what the partner's client asks for
   is reported for certain against the own files. Written without the helper it is "can't tell", which is right. So my sentence of the
   tenth look, that I know of no false report, no longer holds.
3. **SQL in the code beside a Prisma schema.** A wrong column in `update "A" set "x"` and a table without its
   quotes (`from UserNote` for `"UserNote"`) are "can't tell" with "a model names it, and no migration was found that
   makes it". The first name stands only in a model of another table, and there a migration does make it. The second one differs in its
   spelling, which PostgreSQL doesn't forgive. Ask for the name in the model of *this* table, and compare it letter by letter.

4. **A folder of numbered files that is not called `migrations`.** The files of one app stand in a folder `sql`, as
   `001-init.sql`, `010-...`, `042-...`, and its own code runs them by their number. Every statement after the first file is then one that
   "may not have run", so a column that a later file drops, renames or makes needed is never a certain fault, and one unchanged app
   gets a point for nothing. With the folder called `migrations`, and nothing else changed, 3 more of the 10 faults of this app are certain and the
   point is gone. A folder where every file begins with a number (or a date), and no two have the same, is a series. For the
   safe side the check can ask that some code of the app reads this folder.

### Two more new apps, measured after that

One more small app with a hosted database, and one that writes its SQL as text. Together with the two above:

| Four new apps | Start | Now | With causes 1 and 4 taken away by hand |
|---|---|---|---|
| Planted faults | 33 | 33 | 33 |
| Reported for certain | 6 | 14 | **27** (82%) |
| Can't tell | 11 | 19 | 6 |
| Passed over | 16 | **0** | 0 |
| Correct look-alikes reported | 0 of 16 | 0 of 16 | 0 of 16 |
| Can't tell on the unchanged apps | 33 | 34 | **0** |

The app of the first kind was right in all 6. So the reading of queries and rows is good on apps that nobody has looked at. What
is missing are two things that stand *before* it: whose client it is, and which files have run.

### Later

- An upsert on columns without a unique rule stays "can't tell" though the files show every rule of the table. In the four older
  sets this is four of the 13 open faults, and 2 of the 6 that are left in the new ones. Where nothing in the files is unread for the table, it is certain.
- SQL as text by a method of the app's own client with another name (`db.rows(...)`) is "it may go to another database", while
  `db.query(...)` and `db.one(...)` of the same handed over `db` are reported for certain. The same object is the same database.
- `create table a as select id, name from b` leaves one point for each column that is asked. Its columns are the ones of the list, and as long as
  that is not read, it is one cause and one point.

**"One cause is one point"** does what it should: 23 points on the first 16 apps (1.4 per app), 24 on the eight newer ones (3.0 per app).
All tables are named in the one point. Nothing was lost in the four older sets (93 of 106, 0 passed over, 0 of 63 look-alikes).

## A twelfth look, at `fc617931582a9e58ba488778b374e497e11f6c85`

Causes 1, 2 and 3 of the eleventh look are repaired, and the numbers on the new apps follow. No verdict, there is no marker.

| | Older apps, four sets | Four newest apps | Together |
|---|---|---|---|
| Planted faults | 106 | 33 | 139 |
| Reported for certain | 93 (88%) | **26 (79%)**, was 14 | 119 (86%) |
| Can't tell | 13 | 7 | 20 |
| Passed over | 0 | 0 | 0 |
| Correct look-alikes reported | 0 of 63 | 0 of 16 | 0 of 79 |
| Can't tell on the unchanged apps | 23 on the first 16 (1.4 per app), 24 on eight newer ones (3.0), 100 on the large one | **1 (0.25 per app)**, was 34 | |

The largest app takes 20 seconds, as before. No made-up form of the older lists changed its answer.

### Must be fixed

1. **New: the text of the call is taken without a look at what the helper does with it.** The rule holds for
   `env(name) => process.env[name]`. These helpers reach another project, and what their client asks for is now reported for certain:
   - a list of the app's own: `const all = { SUPABASE_URL: process.env.PARTNER_SUPABASE_URL }`, `env = (name) => all[name]`
   - another setting first: `process.env.PARTNER_SUPABASE_URL ?? process.env[name]`
   - one name is switched: `if (name === "SUPABASE_URL") return process.env.PARTNER_SUPABASE_URL`
   - a fixed address in the helper.
   All four were "can't tell" one step before. And these two were wrong already: `process.env["PARTNER_" + name]` and
   `process.env[tenant + "_" + name]`. The text of the call is the setting only when the helper uses its parameter, alone and unchanged, as
   the key of the environment, and reads no other setting on the way to its answer. In every other case the old answer was the right one.
   The forms are rare, but it is the first point of the page, and it is new.
2. **Cause 4 of the eleventh look** (a folder of numbered files that is not called `migrations`) is the largest thing left: 3 of the 7 open faults and
   the only open point of the four new apps.

### Later

- `flag ? env("A_URL") : env("B_URL")` is rightly "can't tell", but its reason still names the parameter: "the address `name`".
- Of the 20 open faults, 6 are upserts on columns without a unique rule.
- In `look.rs` the sentence that describes `in_another_spelling` now stands above `may_be_the_same`.

**Where it stands against the page:** with 1 repaired, points 1, 2, 4 and 5 hold on what I measured. Point 3 holds on the first 16 and on the four newest
apps, and not on the eight in between (3.0) and the large one.
