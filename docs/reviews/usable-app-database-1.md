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
