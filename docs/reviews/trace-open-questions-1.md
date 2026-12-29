# Trace open questions 1

Head: 2e1a6545d068848d1520aa722baeac7788d2566d

VERDICT: CHANGES

**A wrong "no fault" gets through too easily.** I wrote 45 answers that hide a real fault or prove nothing, and the code
accepted all 45. The agent isn't asked again in any of them, because the code sees nothing missing.

**A severity can also fall because of a doubt.** That happened in three of three attempts.

The rest holds: the switch, the place where "no fault" goes, the resume, the spend limit and the command. With the switch off
nothing of this reaches a report. Please make changes 1 to 11 before the switch goes on for anybody.

In every case the agent has to be wrong first. How often a real model is, I can't say: I made no paid call. While the saved runs
are measured, a person should read every "no fault" with the table below at hand.

"Proven" means that I ran it with made up code and scripted answers, or read it in the code where I say so. "My judgment" is
marked as such. I looked only at the four commits after a8e7c1bb7.

## Results by point

| Point | Result |
| --- | --- |
| 1. A wrong "no fault" | **Changes needed**, 1 to 9 below |
| 2. Switch off | Fine. The test that compares prompts, stored keys, estimate and report with a stored file passes, and the four commits don't touch that file. 38 resume tests pass |
| 3. Severity | **Change needed**, 10 below. A row that also has a source without a doubt is never set aside |
| 4. Where "no fault" goes | Fine. Kept with evidence, counted, restorable and not in the client package. A resume gives the same rows. A run with the agent finder always reads everything again, so a new sender is seen |
| 5. Failure | Fine. I set the limit so that it is reached after the first of three calls: 6 findings settled, 8 untouched and the run says that it is incomplete. The resume finished it and the first 6 were the same. One small point is below |
| 6. Links by name | **Change needed**, 11 below. Wrong neighbours cost only a little context |
| 7. `camerata trace-questions` | Fine. All 22 files of the run folder and the whole state folder are the same byte for byte after two complete runs of the command with a scripted agent on the API path. The command line backend was not run. It leaves its session files in the run folder, as the design says |

## What to change

All of this is in `crates/server/src/trace_questions/` unless a path is named.

### 1. An address that only the page checks

**This breaks a promise of the design table** ("unless the address checks it"). A page checks the path and calls
`/api/files/remove`. The route removes any path. "No fault" is accepted, and anybody can call the route directly.

*Why:* `judge.rs` line 162 looks only at suppliers without a check. One with a check anywhere never reaches the question about the
address in line 175.

*Repair:* when a name in `reached_by` is an address, always ask for `checks_at_the_address`, whatever the supplier has.

### 2. A second sender close to the first

An `if` sends the stored path and its `else`, two lines below, sends `req.body.path`. Naming the first one is enough.

*Why:* `NEAR` lets a place be three lines off, and one named place covers every place within that distance (line 272).

*Repair:* find the quote first and use the lines where it really stands. Then each place of the search needs an entry of its own.

### 3. A value from a request, read one line above

`const body = await req.json();` stands on line 2 and `path: body.path` on line 3. The answer says "from the app" and is accepted.
The same goes for `input.path`, `formData.get(...)`, `req.cookies`, `request.POST` and a function's own parameter. The design
names only the parameter as a gap.

*Why:* `reads_a_request` looks at the quoted lines only and knows few forms.

*Repair:* look from the start of the enclosing function to the place, and add these forms. A name in the quote that is a parameter
of that function asks for the next name in `reached_by`. In doubt ask once more, then leave the question open.

### 4. Anything counts as a check

Each of these was accepted as the check or the signature:

| Quoted as proof | Where |
| --- | --- |
| `await requireUser(req)`, a login | above the send |
| `if (!isOwnPath(req.body.path))` | **below** the send |
| `if (!isOwnPath(name))` | in another function |
| `'all callers are checked'`, a text | in the same function |
| `inngest.send(`, the send itself | the same line |
| `const user = await`, as a signature | above the send |
| `expect(isOwnPath(path))` | in a test |
| "Every sender is checked by isOwnPath" | in `README.md` |
| `"name": "acme-shop"` | in `package.json` |
| `ensure_own_path(path) is called by every sender` | in a Python docstring |

The design says that code can't tell whether a check is a good one. That is right, but these are no checks at all.

*Repair:*

- Refuse a proof from a test, a document or a data file. `suppliers.rs` already has `runs(path)` for the first two.
- Treat docstrings like comments and refuse a quote that is only a text.
- Take a quote that only looks up the user (`requireUser`, `getUser`, `getSession`, `auth()`) as a login.
- In the file of the supplier the proof has to stand in the same function and before the send, or in the same call.
- In another file that file has to be on the way: it has a name of `reached_by` or is imported by a file that does.

This will also refuse some good checks, such as one in a middleware. The question then stays open, which is the safe side.

### 5. A sender whose name the code can't read is dropped in silence

All of these can send the event, take the path from a request and stand beside one good sender. "No fault" was accepted with only
the good one named:

- `name: 'file/' + kind`
- `{ name, data }`
- `name: eventNameFor(req.body.kind)`
- `name: req.body.name`
- `name: ['file', 'uploaded'].join('/')`

A template such as `` `file/${kind}` `` is found, so only these forms are missing.

*Why:* `name_links/mod.rs` line 363 drops a name without a known text. A text followed by `+` counts as the whole name.

*Repair:* keep such a sender as one with an open name. For the neighbours it still links nothing. For `suppliers.rs` it is a place
that the answer has to name or to pass over with a reason. A text followed by `+` is an open name too.

### 6. A function under another name

`import { removeFile as wipe }` and `export { removeFile as wipe }` hide the caller `wipe(req.query.path)`.

*Why:* `import_lines` skips these lines and nobody reads the new name in them.

*Repair:* in `calls`, collect the names after `as` in the skipped lines and search for them too.

### 7. The way back starts where the agent likes

The job runs on `file/uploaded`, which a request can fill. The answer names a small function of the same file in `reached_by`, with
the job itself as its only caller. The event is never looked at.

*Repair:* the code already knows what a file receives (`received_in`). When it receives something under a name and `reached_by` has
none of these names, ask once more. The agent may answer that the value doesn't come through it, with a reason.

### 8. Columns

These columns take any text and were accepted as a limit:

| Column | Why it passes |
| --- | --- |
| `order_number text check (order_number <> '')` | any `check (` counts |
| `order_number text check (char_length(order_number) < 200)` | the same |
| `uuid text not null` | the **name** is read as a type |
| `text('order_number', { enum: ['a', 'b'] })` in Drizzle | this `enum` is for the types in the code, the database gets no limit |
| `id bigint primary key`, when the value is `order_number` | nobody compares the column with the value |
| `order_number String @db.Uuid` of **another** model in a Prisma file | outside SQL only the table's name has to stand in the file |

These later changes make the column free text and weren't noticed:

- two changes on one line, `alter column id type int, alter column order_number type text`
- a line break or two spaces between `alter`, `table` and the name
- the table dropped and made again with a text column
- a new table renamed to the old name, which is the usual way in SQLite
- a migration in Python or JavaScript

*Repair:*

- Take the column's name off before `limits` looks at it.
- Count a `check` only when it has `in (...)`, a pattern (`~`, `similar to`) or a comparison with numbers alone.
- Leave Drizzle's `text(..., { enum })` out.
- The column's name has to stand in the reported file or in the quote of the supplier.
- Outside SQL use the model or table block around the line, as `statement_of` does for SQL.
- In `changes` read whole statements up to `;` and not lines, and look at every hit in them.
- Add `drop table`, `rename to` and a later `create table` of the same name.
- A file in a migrations folder that isn't SQL and has the table's name has to be named by the answer.

My judgment, not run: SQLite takes text in an `integer` column unless the table is strict. There a type alone proves nothing.

### 9. Writers of a table that the search misses

One good writer was named. The other one writes `req.body.n` and was left out:

- `const T_O = 'orders'` and `db.from(T_O).insert(...)`
- `db.from(T.ORDERS).insert(...)`
- `prisma.order.create(...)` for the table `orders`
- `INSERT INTO ORDERS`
- a chain with more than five lines between `.from('orders')` and `.insert(`

*Repair:* give `writes` the constants, as `messages` has them. Search without regard to case and `_`, and for the singular. Read on to
the end of the statement instead of a fixed number of lines.

### 10. A rating falls because of a doubt

A finding rated high became low in all three cases:

| The answer says | Now |
| --- | --- |
| `others_can_send: "yes"` | high to low |
| `others_can_send: "unknown"` | high to low |
| A uuid column that a later migration turns into text, and another writer left out | high to low |

*Why:* `fault` calls only `left_out` for a lower rating. It doesn't look at `others_can_send` or at `columns::lacking`.

*Repair:* a lower rating needs `others_can_send: "no"` and an empty `columns::lacking`, both as `incomplete`. A `fault` that says `from: app`
where the code reads a request shouldn't lower it either.

### 11. The list of neighbours has no upper limit

The quoted code stops at 12 places, but the list of files and lines doesn't:

| Made up repository | `neighbours.md` |
| --- | --- |
| One event sent in 600 files | 45 KB |
| One address called 400 times in each of 50 files | **1 MB**, 20,263 lines |

The brief sends every agent of a part to this file. Reading all of it costs money and can fill the context.

*Repair:* at most 3 places for a file and 40 files, senders first, then "and N more". Or a limit by size, as for the context files.

## Small points

- **Tracing that didn't run isn't named.** When another part of the run failed, `onboard.rs` skips the step (`may_ask`) and adds no line. The
  run is incomplete then anyway and a resume makes up for it. One line in the notes would do. From reading, not run.
- **A folder called `spec` or `stories`** counts as a test, so a sender in `web/spec/` is not searched. That rule is older than this work.
  My judgment: in this step list such a place too and let the answer pass over it.
- **Wrong neighbours.** `/users` of another company's service, a `path` in a JSON file and `emit(name)` with an unrelated `const name` are
  linked. They only show one file more, so I would leave that.
- **Section 3 of the design page** should name what stays open after the repairs. Today it reads as if only the parameter of a function
  gets through.

## What already holds

The code refused these, and it should stay that way:

- a sender left out in a file of its own, also in another repository
- a template name
- `req.body` or `event.data` on the quoted line
- a comment as proof
- a text column
- a simple later `alter table`
- a login that is called a login
- an unsafe sender that is passed over
- instructions inside a file or a name

Two rows with different doubts at the same place stay two questions, so one answer can't remove the other doubt.

## What ran and what didn't

- Ran: the unit tests of this work and around it (tracing 47, links 10, two ends 3, app and server 235, app and database 30, resume cost 42 and
  others). All pass.
- Ran: the agent finder tests, 890 pass. One fails here for a reason of this machine, as it did before:
  `the_session_runs_in_isolation_with_the_room_as_its_folder`.
- Ran: the whole inspection with scripted agents, the command on a saved run, the switch off test and the resume tests. All pass.
- Ran: 57 scripted answers of my own, a spend limit with a resume and the links on repositories with up to 3,000 files.
- Not run: any real model, the whole test suite, the repairs above. I tried none of them in code.
