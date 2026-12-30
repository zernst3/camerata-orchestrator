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
