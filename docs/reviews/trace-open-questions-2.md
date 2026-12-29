Cloud review (trace open questions, round 2)
Head: aa3ede11631a1989e5ff52a43d8b399094b606d5
VERDICT: CHANGES

# Trace open questions 2

**The second reader is a real gain.** It never sees the first answer. When it fails, is cut off or the spend limit is reached, the finding
stays as it was. Every "no fault" and every directly lowered rating of my tests went through it.

**Four things have to change around it** (1 to 4). A noted place can still be thrown out without it, a finding can lose its text without it, an
answer that contradicts itself counts as agreement and for a lower rating it is asked the wrong question.

**The checks of the code stop my 45 old answers, but not their relatives.** I wrote 93 new ones that hide something. The code let 70 pass to the second
reader. Many are everyday code, such as `String @default(uuid())` in Prisma (5 to 10).

I looked at the four commits after 2e1a6545d and their marker commit. All results are from made up code and scripted answers, unless it says "read" (from the code)
or "my judgment". No paid call was made. So I can't say how often a real second reader would catch the 70.

## Your three points from the real run

| Point | Result |
| --- | --- |
| "Its file does not have the name", ten answers | **Cured by the cause.** A Python client, its task, its `pyproject.toml` and its `compose.yml`, all with new names, take one answer. No name of the sample decides anything in the code (read). But the tie now also clears places it must not, see 6 |
| "X also stands at", six answers | **Cured for TypeScript, Python, Go, Ruby, Rust, PHP and SQL.** Not for Java, C#, Kotlin and abstract methods, see 11 |
| One row from medium to low (invites) | **Half cured.** A doubt lowers nothing any more. But disproving a lesser effect of a finding still lowers it, see 4. I know the row only from your message, so I can't say which of the two it was |

## The 11 points of round 1

| Point | Now | What is left |
| --- | --- | --- |
| 1. Address that only the page checks | Repaired | A server action has no address, see 7 |
| 2. Second sender close by | Repaired for lines of their own | Two on **one** line count as one, see 9 |
| 3. Value from a request | The named forms are repaired | 13 of 14 new forms pass, see 8 |
| 4. Anything as a check | The ten are repaired | 10 of 11 new forms pass, see 7 |
| 5. Sender with an open name | The five are repaired | 5 of 6 new forms pass, see 9 |
| 6. Function under another name | Repaired | An object such as `{ wipe: removeFile }` can be passed over with a reason, see the smaller points |
| 7. Where the way back starts | Repaired. My four new tries failed | A function beside the job in the same file, see 6 |
| 8. Columns | The named ones are repaired | Default values and names in quotes, see 10 |
| 9. Writers of a table | The five are repaired | 9 of 11 new forms pass, see 9 |
| 10. Rating falls by a doubt | Repaired | See 4 |
| 11. List of neighbours | Repaired. 45 KB is now 11 KB and 1 MB is 15 KB | Nothing |

## What to change around the second reader

### 1. A noted place is thrown out without it

A noted place asks how a text becomes the path that a job deletes. The answer says `fault`, `high` and `same_as: 1`. Finding 1 is "The job has no retry
limit" in the same file. Then the noted place is thrown out as "already reported", no second reader is asked and the retry finding rises
from low to high with a text about deleted files. **The real problem is gone from the list.**

*Why:* `needs_another` in `second.rs` looks only at `no_fault` and at a lower rating. `already_reported` takes a row away as well.

*Repair:* ask the second reader whether both findings are about the same problem, with both texts. When it doesn't agree, give the noted place
its own title and rating, as without `same_as`.

### 2. A finding loses its text without it

An answer that keeps the rating may list sentences in `outdated`. I listed the two sentences that say what goes wrong. The finding stays high, but
of the problem only its headline is left: "The job empties a folder named after stored text". Nobody asked a second reader. The old text is in the record only.

*Repair:* every sentence in `outdated` goes to the second reader as "Show that this can happen". Or keep the sentence and add the new one. My judgment is to keep it: it needs no
call and hides nothing.

### 3. A contradiction and an empty agreement count

| The second reader writes | Now |
| --- | --- |
| `can_happen` and then `cannot_happen` for the same finding, in one file or in two | Thrown out |
| `cannot_happen` and then `can_happen` with `"line": "2-3"`, which can't be read | Thrown out |
| `can_happen` with a wrong quote and, asked once more, `cannot_happen` | Thrown out |
| `cannot_happen` without a reason, quoting the reported line itself | Thrown out |
| `cannot_happen` without a reason, quoting the word `export` | Thrown out |

*Why:* `Answers` keeps the last answer that can be read. `verdict` never asks for `how` or for what the quote shows.

*Repair:* one `can_happen` in any turn keeps the question open, also when the rest of the entry can't be read. An entry that can't be read
leaves its finding open. `cannot_happen` needs `how` and at least one quote that isn't the reported line, or says why that line
is enough.

So silence counts in two forms today: **a missing reason and an objection that can't be read**. No answer at all, an empty list, broken JSON, another number, a turn limit, a refusal
and the spend limit all leave the finding as it was.

### 4. A lower rating asks about the wrong thing

A finding names two effects: "anybody can empty the folder of any customer" and "with two dots the job leaves its own folder". A `uuid` column rules out only
the second. The answer names that one as the effect. The second reader is told to show only this one and "not a smaller fault", so it agrees
**rightly**. The finding falls from high to low and its text still says that anybody can empty the folder of any customer.

*Repair:* don't let the first answer choose the question. Give the second reader the whole finding and ask: "What is the worst that can still happen?" with a
rating by the rule's text. The rating falls only as far as this second rating. The first one still isn't shown.

Two smaller holes in the same place:

- When the rule names no severity at all, any sentence of it is enough. I got from critical to low with "Look at every place that takes a path from a caller."
- `severities` also takes "Keep the number of open places low" as a rating.

## What the code still believes

My judgment on the order: 5, 6, 7 and 10 before the switch goes on for anybody. 8 and 9 can follow, when a person reads every "no fault" until then.

### 5. `asks: code` skips all other checks (new in this round)

"Whether removeFile can get a path with two dots is not settled." The answer says `asks: code`, quotes a line of `removeFile` and is accepted as `no_fault`. A route that
calls it with `req.body.path` is never looked at. Three of three such sentences passed.

*Why:* `asks_for_senders` is a list of words, and "get", "was checked" and "only removes" aren't in it.

*Repair:* turn it round. `code` counts only when no value of the reported line comes in from outside its function. Here `path` is a parameter, so the callers
matter whatever the sentence says.

### 6. One answer clears a place it says nothing about (partly new)

| Second place of the question | Why it is cleared |
| --- | --- |
| `emptyFolder(orderNumber)` in another file, called with `req.body.n` | A tie by the name `orderNumber`, which also stands in the quoted code |
| `wipe(place)`, which uses the same table and is called from a request | A tie by the name `files` |
| `sweep(place)` in the same file as the job, called from a request | The file has the name of the event |

*Repair:* for `no_fault` and a lower rating, look at the reported place itself. When its value is a parameter of a function, that function has to be in
`reached_by`. When the place stands outside the code that answers the followed name, it needs an entry of its own. A tie never clears.

### 7. Checks

| Accepted as proof | Why it is none |
| --- | --- |
| `isAllowed(event.data.kind)` in the job, `isUuid(req.body.id)` in the route, `assertOwnPath(req.body.folder)` in a helper | It looks at **another** value |
| `jwt.verify(...)` and `verifyIdToken(...)` as a signature | They are logins |
| `createSignedUrl(path)` and `generateToken()` as a signature | They make something and compare nothing |
| `isOwnPath(req.body.path);` with the result thrown away, or only logged | It refuses nothing |
| `typeof path !== 'string'` and `path.length > 500` | The same kind as a column that is "not too long" |

A function in a file with `'use server'` was cleared because its only page hands in a constant. Anybody can call it, like an address.

*Repair:* `is_about` runs only when the check stands in the file of the supplier. Run it in the job, the route and the helper too, there with the value at the call.
Put token checks with the logins and take names that begin with `create`, `generate` or `get` out of the signatures. The result
has to be used by an `if` that leaves, or the function has to throw. Treat a server action as an address.

### 8. Values that are said to be from the app

These passed as "the app builds it":

- `request.json` in Flask, `params.fetch(:path)` in Rails and `request('path')` in Laravel
- `localStorage.getItem('path')` and the text of a form in `useState`
- `this.path` and a variable of the file, both filled from a request in another function
- `await currentPath()`, which reads a header in another file, and `state.path` from an import
- `await res.json()` of another company's service and the answer of a language model
- `_.find(req.body.files, ...)` and `queryParam(req, 'path')`, which are taken for lookups in a table

*Repair:* a list of bad sources never ends. Turn it round: a value is from the app only when the code follows it to a text, a
number, a made up id or a lookup in a store. For an unknown call, an import, `this` and a name that nothing fills, ask once more and then leave the question open.

### 9. Senders and writers that aren't seen

- `row ? send(row.path) : send(wanted)` on one line, and two events in one `send([...])`. Count the hits and not the lines.
- `client.send(message)` when the file has `import { inngest as client }`, `const { send } = inngest` and `inngest['send'](...)`.
- `new Order({...}).save()`, `getRepository(Order).save(...)`, `session.add(Order(...))` and `Order.find(...)` with `o.save!` later.
- `const t = db.from('orders')` with `t.insert(...)` in another line or behind a function.
- `db.rpc('put_order', ...)` and `db.from(req.params.table).insert(...)`.

*Repair:* follow the name that a table or a client is given in its file. A class with the singular name of the table counts as the table. A
write to a table whose name the code doesn't show is a possible writer, as it is for events now.

### 10. Columns

**A default is taken for a type.** All of these are plain text columns and passed:

- `orderNumber String @default(uuid())` in Prisma
- `CharField(default=uuid.uuid4)` in Django and `Column(String, default=...uuid...)` in SQLAlchemy
- `varchar(36) default (uuid())` in MySQL
- `text default (now()::date)` and `text references numbers (value)`

**A later change isn't seen** when schema and table stand in quotes: `alter table "public"."orders" alter column "order_number" type text`. Dump tools write it
like that. The same goes for `[dbo].[orders]`, for `alter column order_number nvarchar(max)` without `type`, for change files in XML or YAML and for one in `db/patches/`.

*Repair:* look only at the type itself, the first word behind the name of the column, or the function or field type in other schemas. Take off everything from `default`, `references`
and `generated` on. Join `"public" . "orders"` to one name before the search. Any `alter column` of this column counts, whatever stands behind it.

### 11. Java, C# and Kotlin never settle

`public void removeFile(String path) {` and `fun removeFile(path: String) {` count as callers of themselves. The answer can't pass them
over either, because the line looks like a call. So every question about a function in these languages stays open. That is the safe side, but it is your second point again.

*Repair:* in `is_a_method` allow a type before the name, and add `fun` to the words that define. A head that ends with `;` in an interface or behind `abstract` is
one too.

## Smaller points

- **Two problems under one number.** Two rows with different texts and one answer are one finding for the second reader. It may look at the first
  only, and one quote clears both. Give each text a number of its own. From the fourth place on it sees no code (read).
- **A passed over function.** `{ wipe: removeFile }`, `does[kind](...)` and `register(removeFile)` hand the function on, and "only a table" is accepted as
  the reason. For "no fault" the place that hands it on should be followed.
- **A pattern that lets everything through**, `check (order_number ~ '.')`, passes. The design page says so for checks. It should say it for columns too.
- **The design page** says that a check "looks at this value, may refuse it" and that a login is none. That is only true after 7.

## What holds

- The sheet of the second reader has the finding, the place and the code. It has no word of the first answer, no supplier and no rating.
- A spend limit between the two readers: the finding stays, the run says why and a resume makes only the missing call.
- 31 of 41 good answers are accepted, such as a parsed body, a list of allowed values, an id made by the app and a row found by an id of the request.
  Nine of the ten others are those of 11, so the checks aren't too strict. The tenth is a `TypedDict`. A `TypedDict` and a GraphQL schema are asked about once more, and a reason is enough by the rules of the code (read).
- Types beside code that writes don't hide the writer. Four tries failed.

## What ran and what didn't

- Ran and passed: all 85 tests of the step, with my 45 old answers in the author's table, 12 of the links, 42 of the resume cost, 42 of the preflight and 3 of the two ends.
- Ran: 872 tests of the agent finder pass. One fails here for a reason of this machine, as in round 1:
  `the_session_runs_in_isolation_with_the_room_as_its_folder`.
- Ran: 172 scripted answers of my own, 27 of them about the second reader, and the lists of neighbours from round 1 once more.
- Not run: any real model, the command on a saved run, the whole test suite and the repairs above. I tried none of them in code.
