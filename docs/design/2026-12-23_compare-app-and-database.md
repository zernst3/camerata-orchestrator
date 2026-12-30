# The app and its database are compared (#1776)

All five slices are built. It reports under `ARCH-APP-DATABASE-AGREE-1` ("the rule"), whose text doesn't change. `supabase/`, `system_map/` and `client_server/` stand in `crates/checks/src/`, `app_server/` and `ai_audit/` in `crates/server/src/`. **In short:** in version 1 code reads both sides, supabase-js and the migrations. No agent writes a list. The second look stays. Three questions are at the end; all three were answered as recommended.

## 1. What is shared with app and server

| Used as it is | Gets a parameter | Only about addresses, not touched |
|---|---|---|
| `Saved` (`crates/api-types/src/app_server.rs:47`), the reviewer's room, `first_not_read` (`app_server/review/evidence.rs:146`), `compared_with` in the outputs | Brief, checkpoint and name of the call (`ai_audit/agent_finder/run/compare.rs:11`, `:23`, `:29`), the loop over the sheets (`app_server/in_scan.rs:86`), adding rows (`rows.rs`), the operator's lines (`stage.rs`) | `address`, `fit`, `servers`, `target`, `rewrites`, `pair`, `not_listed`, `map_check`, `rows/about` |

The smallest change is one trait, `Ends`: the rule, the checkpoint, the brief, the text of a question, what an answer lacks, how it settles, when a row is about the same thing, and the text of a row. App and server is its first implementation and keeps its logic; messages, web sockets and settings can follow. A test first records its prompts, sheet, checkpoint names and saved block, and they must stay the same bytes.

## 2. One form that knows no client

- **Query:** database, table, columns read, columns written, or function with argument names; place. A table reached through another one (`customers(name)` inside `orders`) says so.
- **Schema:** tables with columns (required, default, unique) and foreign keys, views, functions with arguments and defaults, one entry for each overload; place.
- **Claim:** what a model says about a column (exists, required, unique, foreign key); place.
- **Not read:** place, reason, and what it may hide: one table, all functions or everything.

Every name is the one in the database. A **reader** has one job: read this repository into the form and say what you couldn't read. The comparison, the second look and the rows see only the form.

- **Prisma on paper:** the reader takes fields, `@map` and `@@map` from `schema.prisma` (today `system_map/prisma.rs:41` reads tables only). With `prisma/migrations` the SQL is the schema and the model gives claims. Without them the model is the schema (`db push`) and claims nothing. Its queries are typed from the model, so only raw SQL would be read.
- **Drizzle on paper:** the same from `dueDate: text("due_date").notNull()`. `drizzle/*.sql` already counts as migrations (`supabase/replay_files.rs:16`).
- **What this changed:** claims, foreign keys and the database of an entry are in the form from the start. Claims need one more function in the comparison, written once with the first model reader. The part for queries stays as it is.

## 3. The app's side

`client_server/syntax` already gives JavaScript and TypeScript as trees and follows names across imports. The reader takes `.from("t")` with `select`, `insert`, `update`, `upsert`, filters and `order`, and `.rpc("f", {...})`. Of the 69 such calls in the proof app `acme-arch-shop` (3,091 lines) one reads `*` and four write a variable or a spread. The others show every name.

**Not shown:** a table or `select` text put together at run time, a variable or spread handed to `insert` (names beside it still count), `select("*")`, names inside a text such as `.or("a.eq.1")`.

**If agents wrote the list:** about 110 output tokens an entry (my estimate; an address takes 90). For that app this is about 2,500 for each 1,000 lines, 10 percent on top of the 25,431 in `crates/ui-core/src/scan.rs`. It adds queries behind helpers and other languages: one more reader, later.

## 4. The database's side

Yes, code can read it. Splitting (`supabase/splitter.rs:98`), the order of files (`system_map/tools.rs:329`), undo files (`supabase/replay_files.rs:124`) and `ROLLBACK` (`:85`) are there. Missing:

- **Columns:** `ALTER TABLE` knows only RLS, triggers and a new table name (`supabase/sql_parse.rs:149`). Needed: create, add, drop, rename, default, `NOT NULL`, keys, and a line for each column.
- **Functions:** kept by name alone (`supabase/timeline.rs:158`), so overloads are lost. Argument names are read (`supabase/function_access.rs:1215`), defaults aren't.
- **Views:** the name is enough for now. **`schema.prisma` and Drizzle, later:** fields, name maps, defaults.

This is a new reader beside the timeline, which several checkers rest on and which stays as it is. What a loose file or a condition may remove is unsure, never gone. **A statement it can't read is never skipped.** A short list hides nothing (policy, grant, index, trigger, comment, `INSERT`). `CREATE TABLE AS`, `LIKE`, `INHERITS` or an unread `ALTER TABLE` leave that table not whole. A `DO` block or `EXECUTE` that may change tables hides everything.

## 5. "Not determined", and false alarms

| Case | Caught by |
|---|---|
| No schema files, or two or more used tables that no file creates | Comparison: the whole database |
| A table that isn't whole, a view's columns | Comparison: that table |
| Platform schemas (`auth`, `storage`), extensions | `supabase/timeline.rs:65`; an extension not on a short list hides missing tables and functions |
| Relation, hint, alias, JSON path, cast, `count`, computed column, `storage.from`, names built at run time | supabase-js reader; what it can't parse is not shown |
| An argument with a default left out, overloads | Comparison: one overload that fits is enough |
| A name in types generated from the live database | Comparison: only a note for the operator |
| `@map`, Drizzle names, a model as the schema, `relationMode`, a stricter database, partial indexes, input checks, `WITH` tables | Not read in version 1; later their readers |

**Correct code that could still end as a problem:**

1. **A second database or an old schema folder.** With several series of migrations (`supabase/replay_files.rs:68`) a name must be missing in all of them.
2. **Another `.from()`.** The client must be traced to a Supabase package, otherwise it is not shown.
3. **A statement read wrongly, or a quoted name.** The strict splitter refuses what it can't split. `"dueDate"` keeps its case and `dueDate` becomes `duedate`, as in Postgres.

Every difference gets the second look, with a search for the name in all schema files. The row says that the live database may differ.

**After the third review** (decided on the issue, built with slices 1 to 3):

- **Several tables** counts real tables only, never the name of a key. Differences that the files prove themselves (removed, renamed) stay whatever the count, and the notes name what was held back.
- **A client with another address** than the app's own project stays open, and so does one whose address isn't shown while there are two.
- **A join by a key** that no file has is "key not found" and open, never a missing table.
- **`select("*")` names no column:** the query counts as compared in full for its table and says "all columns".
- **Nothing goes without a word:** a query that is handed on, columns after `.rpc()`, listeners, `/rest/v1` and other languages are named with place and reason.

**After the fourth review** (decided on the issue):

- **The own project:** a host that `supabase/config.toml` names (or `SUPABASE_URL`, or the developer's machine). Anything else with more than one address "may be another project", also a fixed address beside edge functions. With several `config.toml` files each host belongs to its own folder, and a name that only another project has stays open (fifth look).
- **A join is compared in full only when the files show its way.** A hint without a key and two tables without a key are named as open.
- **A required column that an insert leaves out** is a difference when the row shows all its names and nothing in the files may fill it.
- **Still without a word before, now named:** a client handed to a package, `rest/v1` without a slash, `graphql/v1`, SQL through another package.
- **File names that sort differently by text and by number** leave "removed" and "renamed" open.

## 6. Slices, switch, cost

Switch: `CAMERATA_FEATURE_COMPARE_APP_AND_DATABASE`, off by default, independent of the other one.

| # | What | Tests |
|---|---|---|
| 1 | The form and the migration reader | Each statement above, unreadable ones, two series, order, undo |
| 2 | The supabase-js reader | Each form in the rule, each "not shown" |
| 3 | The comparison, for the operator only | Each row of section 5; `acme-arch-shop` (a renamed column is planted, its key stays closed) and its twin |
| 4 | `Ends`, the second look, rows | Same bytes for app and server; stored answers; failed step |
| 5 | A small pair, end to end | Six faults: renamed, dropped, missing column; missing table; wrong, missing argument. The twin with the correct forms is silent |

**Estimate:** reading costs no tokens, so the comparison can run before the start. The estimate then knows the differences and adds one second look for each 20 begun. *As built:* it counts each repository alone, so an app whose migrations stand in another repository shows none there. The inspection doesn't compare such an app either: each query needs the SQL files of its own repository, and without them it is "not compared". **Spending limit:** the call asks the meter like today's (`compare.rs:122`); stopped, its differences are "not compared" and the inspection is incomplete.

## 7. My view

- **The smallest part that finds real faults** is slices 1 to 3: queries that name a table, column, function or argument that no migration creates. If slices 4 and 5 aren't solid by December 28, slice 3 still gives you numbers from real apps, and clients see nothing.
- **Can wait:** names used after `select("*")`, columns of views, `.or()` texts, claims, other clients, SQL in the code.
- **What I don't know:** how often a real app ends as "not determined". Two tables made by hand silence the whole database. Slice 3 counts that.

**Questions:**

1. **Code instead of agents** for the app's side? I recommend it: exact, free, testable. Queries behind a helper stay with the agents, as today.
2. **"Several tables"** in the rule: is that two? A higher number risks more false alarms.
3. **Typed clients:** the rule calls queries correct when the compiler checks them against generated types. An app may never run that check, so I'd report a name that is in neither. Do you agree?

## As built, where it differs

- **"They agree" never settles a difference.** With an app and its server an agent's list may be wrong, so the reviewer can correct it. Here code has read both sides. A reviewer who says that they agree disagrees with the code, and one of the two is wrong: the difference stays with the reviewer's reason and place. A name that the files themselves remove or rename keeps its row, held for a person, with what the files say and what the reviewer said.
- **A difference that nobody confirmed** keeps its kind, its reason and its place in the schema, and reads "differs, not confirmed" with why. It is never counted as "could not be compared".
- **Queries in files that a tool wrote** are not compared and are listed as not read.
- **A difference of spelling alone** is held for a person's decision, as for app and server (fourth review), all of one database and one kind in one row (fifth look): wrong columns and wrong function arguments are two rows, and the row does not say that one place changes them all (last review). A decision about it is kept for exactly these queries, and a query that does something else with the name (an insert where there was a select) is another one. The database is the one that the query goes to or, when the code does not show it, each one that has the name in the other spelling.
- **A trigger counts as it stands after the last migration** (last review): dropped or switched off it fills nothing, and when that can't be told the column stays open with the line that leaves it open. That includes a function that a script does not name, and a drop in a file outside the folder of the migrations, which may have run first or last.
- **A confirmed difference keeps its own row**; `covered_by` links the two rows.

## Measured on real apps

The bar is in `docs/plans/2026-12-29_comparisons-until-usable.md`. Practice apps: eleven open source apps of eleven builders with migrations, cloned outside this repository. Apps 1 to 5 use Supabase, 6 to 9 Prisma, 10 and 11 Drizzle. In copies stand 33 planted faults of twelve kinds and 20 correct look-alikes of the same kinds, each with its expected answer written down before the first run. `cargo run --release -p camerata-checks --example ends_count -- --only app-database <folder>` counts.

| Round | Faults for certain | Can't tell | Without a word | No result | False reports | "Can't tell" on the unchanged apps |
|---|---|---|---|---|---|---|
| 0, before any repair | 7 of 33 | 5 | 15 | 6 | 0 | 74 on nine apps, two gave no result |
| 1, after causes 2 to 5 | 10 of 33 | 6 | 17 | 0 | 0 | 12 on nine apps, 324 and 944 on apps 2 and 11 |
| 2, the Supabase client and large SQL files | 10 of 33 | 8 | 15 | 0 | 0 | not counted again |
| 3, Prisma, Drizzle and SQL in the code are read | 23 of 33 | 10 | 0 | 0 | 1 | 1162 |
| 4 | 25 of 33 | 8 | 0 | 0 | 0 | 1157 |
| 5, rules that only a model claims | 30 of 33 | 3 | 0 | 0 | 3 | 1026 |
| 6, the coverage line says what no reader reads | 30 of 33 | 3 | 0 | 0 | 3 | 65 |
| 7 | 30 of 33 | 3 | 0 | 0 | 0 | 37 |
| 8 | 31 of 33 | 2 | 0 | 0 | 0 | 22 |
| 9 | 31 of 33 | 2 | 0 | 0 | 0 | 19 |
| 13, after the unseen apps below | 31 of 33 | 2 | 0 | 0 | 0 | 19, which is 1.7 for an app |

Rounds 10 to 12 gave the same results as round 9. From round 9 on 19 of the 20 look-alikes are fine. One is open, because it stands in the same query as a planted fault that is open.

**Causes, most frequent first (round 0):**

1. **Prisma and Drizzle are not read at all.** 15 faults in five apps went by, and no line said that nothing was compared.
2. **Rows with a type of the live database** (`TablesInsert<"orders">`): "the code does not show all of its names", 59 times in app 1. The rule calls such queries correct.
3. **Time.** Apps 2 and 11 took more than two minutes. The search for a client walked the same functions again on every way that led to them. Now each is looked up once: about 2 and 8 seconds, with the same answers. A test counts the look-ups.
4. **Hand-made tables silenced the whole database.** Two used tables that no file makes now silence tables and functions that no file makes, and nothing on a table that the files do make. *For the owner:* the rule text still says that then "no single column is reported".
5. **One statement hid every name:** a block that builds one function whose name is written out, and the extensions `vector`, `http`, `citext` and `pgjwt`. Now they hide what they make.
6. **Prisma, Drizzle and SQL in the code** (all of cause 1). A model beside migrations now claims its tables, columns, unique and required fields and keys, and the SQL has to have them. Without migrations the model is the schema. SQL in the code is read where a text goes to something that runs it.
7. **What a package builds is not read** (`prisma.order.findMany`, `db.select().from(orders)`): about 900 places that each stood as "can't tell". The coverage line says each kind once, with its number and its first place.
8. **Clients that were not traced:** a client in a component script, in a damaged file, behind a function that wraps it, or with options that are handed on.
9. **Names from more than one way:** conditions, lists, filters in `or(...)`, names that a caller gives. All ways count, and only a way that the code does not show stays open.
10. **SQL that hid too much:** views, extensions with a schema of their own, tables of the platform, rules on a table that the same file fills, scripts that take a migration back.

## Measured on apps that nobody had looked at

Fifteen more apps, taken in three sets of five. The first run of each set counts as the honest number, because no repair knew the app.

| Set | False reports, first run | "Can't tell", first run | False reports now | "Can't tell" now |
|---|---|---|---|---|
| 1 | 28 in one app, 5 wrong questions in another | 39 | 0 | 6 |
| 2 | 28 and 12 in two apps | 14 | 0 | 6 |
| 3 | 0 | 14, and 3150 in one app | 0 | 15 |

Now that is 27 open points on 15 apps, 1.8 for an app, and 12 of them stand in the largest one (29,500 files). Three reports are left, and the files show each to be right: two columns that only the model calls required, and one that is unique only together with a second column.

**Causes of the unseen apps:**

1. **SQL of an old migration** was held against the tables of today. It goes to the coverage line, as do queries on a table that the code itself makes, looks for first or gets from a tool.
2. **SQLite and MySQL** keep the letters of a name without quotes, and SQLite needs no comma between two rules of a table.
3. **A key that a migration drops while the model keeps it.** Often it is dropped on purpose, and the model needs it to join. It is "can't tell", once for all of them.
4. **A generated copy of a schema** that no file loads, and a schema that is a comment as a whole, counted as models.
5. **A function of the app that makes a column** got the name from the wrong argument.
6. **Listeners** on the changes of a table are read and compared now.
7. **The limits of the inspection:** 20,000 files, 1 MiB, long lines, two-byte letters. In the largest app the schema came after the limit, so no model was compared, and nothing said so. In another the types of the live database were written by a shell on Windows and hid every name. This check now reads such files itself, and the coverage line names those that it still can't read. Many unread files with code are one line there, and no longer one open point each.

**Faults planted there, once more by new eyes on the code:** 20 faults and 8 look-alikes in five of these apps. First run: 12 for certain, 4 open, 4 without a word (all from the limits above and a dump of a tool's own copy of the database). Now 16 for certain, 4 open or a note, none without a word, and all 8 look-alikes fine. Together 47 of 53 faults are reported for certain.

**Time:** 0.3 to 0.4 seconds for 100,000 lines. The largest app has 5.1 million lines and takes 18 seconds.

**After the marker for review 1:** a statement that may not have run (in a `DO` block with a condition, or in a script that nothing is known to run) and that drops a unique rule, a unique index or a foreign key went by without a word. Now what the model claims about that column, and a query that joins by that key, are "can't tell" with this reason. A rule that is made again later, or a second one on the same column, leaves nothing open. Results on all 26 apps and all planted faults are the same as before.

**Assumptions, so that a reviewer can attack them:**

- The columns of the platform's own tables come from its documentation. A column that is not in that list is open and no fault.
- A file beside the migrations (`schema.sql`, a dump) brings nothing back that a migration took away.
- A relation that is neither a table, a key nor a column is a missing table, unless something about keys was not read.
- A table that only a function makes, as a test does, is no claim of the app when no SQL file names it. The coverage line says it.

## Round 2, after review 1 and its short looks

**How it was measured.** Three more sets of open source apps that nobody had looked at (16, 18 and 20 apps). A program plants one fault at a time at a random place: a wrong table, column, filter, written column, function or argument in the code, and a dropped or renamed column in a new migration. It runs the check, looks what is new, and takes the fault out again. It also plants look-alikes: a name of its own for a column, and a new column with its migration. The first look at each set is the honest number.

| Set | Faults | For certain, first look | Without a word, first look | For certain now | Can't tell now | Without a word now | Look-alikes reported |
|---|---|---|---|---|---|---|---|
| 4 | 190 | 135 (71%) | 2 | 162 (85%) | 28 | 0 | 0 of 22 |
| 5 | 169 | 105 (62%) | 14 | 111 (66%) | 58 | 0 | 0 of 22 |
| 6 | 173 | 144 (83%) | 1 | 151 (87%) | 22 | 0 | 0 of 14 |

In set 5 one app has 25 of the 58 open faults: its files make only 11 of the 23 tables that it uses. Without it 109 of 142 are certain (77%). The first eleven practice apps are at 31 of 33, as before.

The sets have been worked on since their first look, so the numbers of now are too good for an unseen app. On set 5 the second point of the bar (8 of 10) doesn't hold.

The planting program was corrected once at the end: it knew a point only by a single name, so after the merging it counted six open faults of set 5 as passed over. All six tables and functions stand by name in the merged points. With the correction the run gives the numbers above.

**Reports on unchanged apps.** Set 4 has 85, 72 of them in one app. That app keeps the generated types of its live database, and these say the same as every one of the 72. Of the 36 in set 5 at its first look about half were false or doubtful. Four causes made them, all repaired: a script that moves rows before a later migration, a database in memory in a test, `rank` read as a column that is always there, and files that stay behind the database. The 8 in set 6 were read one by one, and the files show each to be right. The same holds for 8 new ones in set 5, which came with the last repair.

**"Can't tell" on unchanged apps, in both ways of counting** (in sets 4 to 6 only the apps with queries that can be compared):

| Set | Apps | Points per app | Median | Points per 100 queries |
|---|---|---|---|---|
| The first eleven | 11 | 1.5 | 1 | under 1 |
| 1 to 3 | 15 | 1.5 | 0 | under 1 |
| 4 | 13 | 10.9 | 2 | 3.2 |
| 5 | 13 | 7.3 | 3 | 2.3 |
| 6 | 16 | 11.7 | 3 | 9.1 |

**Part of this is another way of counting.** Since today one cause over many tables is one point (number 9 below). Before that change sets 4 to 6 had 11.5, 13.4 and 12.1 points per app. The fall in set 5 comes almost only from the merging, and not from reading more.

So the third point of the bar holds on the first 26 apps and not on the new ones. In each of the new sets three apps have about two thirds of the points or more: their files don't make many of the tables they use, or the code puts names together while it runs. See "For the owner".

**What was repaired, by cause:**

1. **SQL in the code:** names in every scope, short names without `as`, constants, new rows, joined texts, and SQL that runs through a small function of the app. SQL whose client goes to another database, a file in memory or a file with a name of its own is open and no fault.
2. **Tables whose files are behind the database.** With more than one sign for the same table (names that no file makes and that the code or other SQL uses) the table is open and named once. A sign is a name that stands in the place of a column, never any word of a statement.
3. **Files that don't surely describe the database:** orders of `psql` (`\if`, `\i`, `\gexec`), a table made twice, a dump for another kind of database, a store on the device with files of its own.
4. **Which project a client asks:** a second app of the repository with an address of its own, an address with the own one in reserve, and words like `INTERNAL`. The tables that such a client asks for say whose it is: with most of them in the files it is the own one, and with fewer nothing it asks for is compared.
5. **Clients that a framework carries:** plugins, `c.set("db", client)` with `c.get`, `c.var.db` or `const { db } = c.var`.
6. **Every form of a row.** What the code does between making a row and the query counts in its order: a new value, a name given later, in one branch, in a loop, under a second name or in a list. A needed column that one written form leaves out is a certain fault when nothing chose the query together with the form: a condition in the insert itself, two rows of one list, or an `if` with both sides and no other query with the same row. Everywhere else it is "can't tell", because `if (isNew) insert(row); else update(row)` is correct. A branch that ends in `return` or `throw` never reaches the query behind it.
7. **A table or a column that varies:** a list that the code changes is no fixed list, and a condition on the name of the table says which ones are asked.
8. **Built files** (long lines, made by a tool) are not read, and the coverage line counts them.
9. **One cause is one point.** Several tables that no file makes, names of models without a migration, and tables of one old dump each stand there once, with all their names and the number of places.
10. **A small function that reads a setting:** in `env("SUPABASE_URL")` the address is the text that the call gives, and not the parameter. This left whole apps open, and it took two projects for one.
11. **Names of models count for their own table,** letter by letter: a column that only another model has is a certain fault, and `UserNote` is not `usernote`.
12. **Time:** the class behind a name is looked up once. The largest app went from 120 to 18 seconds.

**Known and still open:** items that are copied out of a parameter (`lines.map((line) => ({ ...line, order_id }))`), a client of a hand-written type, a filter put together as text for `.or()`, MySQL's `delete i from items i`. Each of them is "can't tell" and says why.

## Round 3, after review 2

Review 2 counted 119 of 139 planted faults as certain (86 of 100) on its own apps, 26 of 33 (79 of 100) on four apps that nobody had looked at, none passed over and no look-alike reported. It asked for two repairs. Both are done, with a third one that the measuring brought up:

1. **A helper for the settings is looked at before its text counts.** `env("SUPABASE_URL")` is the setting only when the function uses its parameter, alone and unchanged, as the key of the environment and gives back nothing else. A line of the app's own `.env` file, found by the name, counts too. Every other helper leaves the project of its client open, and the reason names the call. The words that the function may hold are a closed list, so a form that nobody thought of is open and no false report.
2. **A folder of numbered files under any name** (`sql/001-init.sql`) is a series when no folder of migrations stands beside it, every file has a number of its own, one of them makes a table, and code outside the tests lists the folder and takes its files of SQL. Without one of these signs a later file is one that may not have run, as before.
3. **A join that the code puts in only sometimes.** `select country from events ${joined ? "join sessions ..." : ""}` was a certain fault for the text without the join. **This gave a false report on one of the first eleven apps.** It was there all along: until number 11 of round 2 an unrelated model with the same name hid it. A name that a second table may have is open now, with a reason of its own. A name that no table has is certain, with and without the join.

**A correction.** The commit "Usable app-database 2: ready" says that everything the eleven looks named as must be fixed was repaired. That was wrong: the numbered folder of the eleventh look was missing. It is number 2 above.

**Measured again after the three repairs:** sets 4, 5 and 6 are at 162 of 190, 111 of 169 and 151 of 173, none passed over and no look-alike reported. The first eleven apps are at 31 of 33. The reports and the open points on the unchanged apps are the same as in round 2. The numbered folder changes nothing in these sets, because none of their apps has one. Its effect can only be seen on the reviewer's apps.

**State after round 3:** Usable app-database 3: ready for review. What stands against the bar is point 2 on set 5 and point 3 on the new sets (see "For the owner", numbers 6 and 7). The switch is off.

**After the marker:** a table that only a model describes has its primary key and its unique rules over several columns now, for Drizzle and Prisma. Before, an upsert on the primary key was "can't tell" with the reason "the files show none", which was untrue. Two of the seven such places on the unchanged apps were of this kind.

## Round 4, before review 3 came

Review 3 had not come, so I went on with my own open points. All of it is about reports or open points that real apps showed.

**A false report that nobody had seen.** A type like `{ title: string; author?: Profile }` says what a query with a join gives back. When a function takes such a row, or `Partial<Post>`, the check called `author` a column that nobody made. **That was a certain report on correct code.** I found it while reading the types of a practice app, and an example confirmed it. A field that the type only allows is open now. It is certain when every row has it, or when the code writes it.

**Repaired, by cause:**

1. **One odd number among the migrations.** `00201_` among `001_` to `109_`, or one date without a time among 195, made the order of the whole folder unclear, and with it every dropped column. Now a file is unclear only when it has other files before it in one order than in another. Together with a correction of the planting (below) eight more planted faults are certain in sets 5 and 6.
2. **`row as never`** hid the type of the row. A cast to `never`, `any` or `unknown` says nothing, so the type below it counts. An interface that extends another one is read with it.
3. **A loop over a list that the code writes:** `for (const option of options) insert(option)`. This found two real faults in one app that were open before: a column that a migration dropped and one that was never made. A condition in the loop keeps a name that only some of the rows have open.
4. **Addresses:** a host that ends in `.local`, `.test`, `.example`, `.invalid` or `.localhost` is no other project, and `${SUPABASE_URL}/rest/v1` is the own one.
5. **`typeof db.from === "function"`** only looks whether the method is there.
6. **One cause is one point,** in two more places: the fields that one type leaves open for a table, and all queries of a client whose address is not known. The names stand in the point. One app had 243 points for one such client.

**A new set of apps.** Set 7 has 23 open source apps that nobody had looked at, 20 of them with queries. On the unchanged apps the check made seven reports. I read all of them, and the files show each to be right. In 13 of the apps 306 faults were planted:

| Set | Faults | For certain | Can't tell | Without a word | Look-alikes reported |
|---|---|---|---|---|---|
| 7, first planting | 306 | 279 (91%) | 27 | 0 | 0 of 32 |
| 4, again | 190 | 162 (85%) | 28 | 0 | 0 of 22 |
| 5, again | 169 | 114 (67%) | 55 | 0 | 0 of 22 |
| 6, again | 173 | 156 (90%) | 17 | 0 | 0 of 14 |

Two things to know about the first row. Causes 4 and 5 and the second half of 6 came from the unchanged apps of this set, and they were repaired before the planting. And the planting program was wrong in two places. It named a new migration `99999999`, which is no date and stood in front of the others in one order. It also added two look-alike columns to `public` for tables of another schema, and the check rightly reported these. With both corrected the run gives the numbers above.

**"Can't tell" on unchanged apps** (all apps with queries, before and after this round):

| Set | Points per app | Median | Points per 100 queries |
|---|---|---|---|
| 4 | 10.9, now 10.5 | 2 | 3.2, now 3.1 |
| 5 | 7.3, now 7.2 | 3 | 2.3 |
| 6 | 11.6, now 10.5 | 3 | 9.0, now 8.2 |
| 7 | 19.4, now 4.8 | 1 | 11.7, now 2.9 |

The fall in set 7 is mostly the merging of number 6: one app went from 250 points to 5.

**State:** Usable app-database 4: ready for review. On set 7 points 1, 2 and 4 of the bar hold, and by the median also point 3. By the average point 3 doesn't hold on sets 4 to 7, and point 2 doesn't hold on set 5. The switch is off.

**Stopped on December 30, 18:45 UTC.** Marker 4 waits for its review, and the reviewer's branch has had no push since 11:56 UTC. The largest causes that are left need the owner: numbers 2, 6, 7 and 8 below. What can go on without a decision are clients that go through a function of the app's own (`createResource(() => client)`) or into a table of functions with a declared type, and migrations that can't be parted into their statements.

## For the owner

1. **The rule text and hand-made tables.** It says that with several tables that no file makes "no single column is reported". The check now reports a column of a table that the files do make. Proposal: change the sentence.
2. **Names that only the types of the live database have.** The rule calls them correct. When a migration drops a column and nobody writes the types again, the app breaks and the check gives a note. All six planted faults that are not certain come from such old types. Option A, as now: 47 of 53 for certain, and no report on a column made by hand. Option B: report it when a migration drops or renames the name and no later one makes it. That would fit 5 of the 6 (counted by hand, not built). The price is a wrong report where somebody put the name back by hand. My choice is A, because the rule says so. I would prefer B. **Counted again in round 4:** at least 31 of the 127 open faults in sets 4 to 7 are of this kind. With B the four sets would be at 176 of 190, 119 of 169, 158 of 173 and 289 of 306 (counted, not built).
3. **Keys that a migration drops and the model keeps.** Option A, as now: one open point for all. Option B: a report for each, 28 in one unseen app, most of them wanted. My choice is A.
4. **Packages stand in the coverage line and not under "can't tell".** Counted as open points they would be more than 900 on the eleven practice apps.
5. **New sentences** for the rules that only a model claims, and for SQL that names what is not there, need the owner's look before the switch goes on.
6. **Fewer than two "can't tell" for an app** can't be reached on apps whose files don't describe their database, and hiding the points would hide faults. Option A: count points per app, as the bar says, and the check misses it on new apps. Option B: count points per 100 queries, or only apps whose files make the tables they use. My choice is B, with every point still shown.
7. **How many tables that no file makes silence the missing names.** Option A, as now: two. It is the largest reason for open faults on new apps (12 of 23 tables in one app, 8 of 40 in another). Option B: a share, for example one in five. That gives more certain reports, and some of them would be about tables that somebody made by hand. My choice is A until the owner has seen the numbers.
8. **An upsert on columns without a unique rule.** The database refuses it, and the review calls it the largest gain that is left (6 of its 20 open faults). The rule text names tables, columns, functions, arguments and what a model claims, and not this. On the unchanged apps there were seven such places. Read one by one, three are faults, two had the key in a model that the check didn't read (repaired), one stands on a table whose files are behind the database, and one has its rule in the model and in a script that makes the index. Option A, as now: "can't tell" with the reason. Option B: report it where the files make the table, nothing about it is unread and no model names the rule, and add a sentence to the rule. My choice is A until the owner has decided on the rule text. I would prefer B.
9. **Ideas, not built:** one parsed program for all comparisons, which would save most of the time, and reading what Prisma and Drizzle build.
