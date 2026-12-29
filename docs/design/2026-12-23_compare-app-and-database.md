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

**Causes, most frequent first (round 0):**

1. **Prisma and Drizzle are not read at all.** 15 faults in five apps went by, and no line said that nothing was compared.
2. **Rows with a type of the live database** (`TablesInsert<"orders">`): "the code does not show all of its names", 59 times in app 1. The rule calls such queries correct.
3. **Time.** Apps 2 and 11 took more than two minutes. The search for a client walked the same functions again on every way that led to them. Now each is looked up once: about 2 and 8 seconds, with the same answers. A test counts the look-ups.
4. **Hand-made tables silenced the whole database.** Two used tables that no file makes now silence tables and functions that no file makes, and nothing on a table that the files do make. *For the owner:* the rule text still says that then "no single column is reported".
5. **One statement hid every name:** a block that builds one function whose name is written out, and the extensions `vector`, `http`, `citext` and `pgjwt`. Now they hide what they make.
