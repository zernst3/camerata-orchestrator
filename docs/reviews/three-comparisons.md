Cloud review (three comparisons)
Head: 8d3ed134f63ebfdba06a2469d3d5acf30c81ed67
VERDICT: CHANGES

Compared with `feat/audit-report-export` at `2f70cff57`. Paths without a crate are in `crates/checks/src/`. The checks behind it are listed at the end.

## Must-fixes

All of them show only with a switch on. With all switches off, the inspection does the same as before (see "What was checked").

### 1. AI tools: the time grows with about the fourth power of the number of tools

One file with a `switch (call.function.name)` and one `case` per tool, each reading `args.a` (release build):

| Tools | `switch` | `else if` | Python `if`/`elif` |
|---|---|---|---|
| 25 | 0.1 s | 0.1 s | not measured |
| 50 | 1.1 s | 0.6 s | 0.8 s |
| 100 | 14 s | 7.8 s | 10.4 s |
| 200 | over 25 s, stopped | over 25 s, stopped | over 40 s, stopped |

A table of functions with 200 tools takes 27 ms. The inspection waits for the comparison without a limit (`crates/server/src/more_ends.rs`), so such a file holds up the whole run.

**Cause, by reading:** `Runner::run` walks every place once per tool, and `Flow::within` works out `cases()` again for every place. Nothing is kept.
**Place:** `tool_ends/ecma/flow.rs` (`within`, `cases`), `tool_ends/ecma/reads.rs` (`run`), and the same functions in `tool_ends/python/`.
**Wanted:** the names of each branch worked out once per file, and a test with 200 tools in one `switch` and in one `elif` chain.

### 2. AI tools: a field with a default is reported as needed

`limit` is not in the description. The design says a default is silent, and `args.limit ?? 10` is. These give "`find` needs `limit`":

```ts
load(args.order_id, parseInt(args.limit, 10) || 10);
load(args.order_id, Number(args.limit) || 10);
load(args.order_id, Math.min(Number(args.limit) || 10, 50));
load(args.order_id, Number.isFinite(args.limit) ? args.limit : 10);
load(args.order_id, args.limit > 0 ? args.limit : 10);
delete args.limit;
```

```python
if all(k in args for k in ("limit", "order_id")):
    load(args["limit"], args["order_id"])
```

**Place:** `tool_ends/ecma/reads.rs`: `as_argument` (an argument of an unknown function counts as needed, and the default around the call isn't looked at) and `by_use` (comparisons with `>` and `<`, `delete`). Python: `tool_ends/python/reads.rs`, `need` and `is_asked_for`.
**Wanted:** look past number and text conversions to the default. Where the code can't settle it, no "needs".

### 3. AI tools: a field that is tidied up counts as never read

```ts
args.order_id = args.order_id.trim();
load(args.order_id);
```

gives "the model must give `order_id`, and the code that runs the tool … never reads it". When the code reads another described field as well, the line starts with "Likely a fault". When it reads an undescribed one, the line pairs the two: "needs `limit` … but `order_id`, which the code does not read". The code does read it. Python does the same with `args["order_id"] = args["order_id"].strip()`.

The same cause hides a real fault. With `order_id` described and required, this gives only "can't tell", although the code needs `orderId`:

```ts
args.orderId = args.orderId.trim();
load(args.orderId);
```

**Place:** `written` in `tool_ends/ecma/roles.rs` and `tool_ends/python/roles.rs`. A field that is set anywhere counts as the code's own everywhere, also where it was read before.
**Wanted:** a read before the write, or on its right side, counts as a read of what the model gave.

### 4. AI tools: fields the code adds itself are reported when the name is reused

```ts
let args = JSON.parse(call.function.arguments);
args = { user, ...args };
load(args.order_id, args.user.id);
```

gives "`find` needs `user`". With a new `const` for the result it is silent, as the design asks.

**Place:** `name` in `tool_ends/ecma/roles.rs`. The values assigned later are looked at only when the declaration gives no role, so the fields they add are lost.
**Wanted:** take the added fields of every value the name gets.

### 5. Messages: Supabase messages sent by the database are called missing

```ts
sb.channel(`topic:${id}`).on("broadcast", { event: "INSERT" }, reload).subscribe();
```

```sql
perform realtime.broadcast_changes('topic:' || new.id, tg_op, tg_op, tg_table_name, tg_table_schema, new, old);
```

gives "`insert` on `topic:{}` (Supabase broadcast) is received …, and nothing sends it", without any doubt. With a fixed topic it correctly says "can't tell". One topic per record is the usual form, so this hits ordinary Supabase apps. A broadcast over REST from Python with the event name in a variable fails the same way.

**Place:** `message_ends/mentions.rs`, `wanted`: a channel is searched for in other files only when `end.channel.plain()` is set.
**Wanted:** search for the fixed start of the channel too, as `name.pieces()` already does for names.

### 6. Stored data: every pair is built before the list is cut

1,500 keys only written and 1,500 only read build 2,253,001 lines, of which 60 are shown (3 s in a release build). Ten times the keys means a hundred times the lines, with the memory to match.

**Place:** `stored_ends/count.rs`, the loop that fills `found.pairs`. Messages has a limit for this (`MAX_PAIRS` in `message_ends/compare.rs`).

### 7. Messages: a long expression takes quadratic or cubic time

A Python file of the repository with one long chain, `q = db.x(1).x(1)...`. It need not use the library itself; one other file with `socketio` is enough:

| Links | 100 | 200 | 400 | 2,000 |
|---|---|---|---|---|
| Time | 0.1 s | 0.9 s | 7.4 s | over 25 s, stopped |

A text put together from many parts in TypeScript, `"x0" + "x1" + ...`, in a file with `socket.io`:

| Parts | 2,500 | 5,000 | 10,000 | 20,000 |
|---|---|---|---|---|
| Time | 0.3 s | 0.8 s | 2.6 s | 8 to 12 s |

**Place, seen in a debugger:** Python: `around` in `message_ends/readers/python/scopes.rs` climbs with `parent()`, and in tree-sitter each such step starts at the root again. TypeScript: `is_only_logged` in `message_ends/constants.rs` climbs the whole expression for each part.
**Wanted:** work out the surrounding function while walking down, and remember the answer per expression.

### 8. One link inside the repository hides every fault at a missing end

A sender adds the job `hello` and the worker handles only `hi`. The run reports both, as it should. After adding a link to a file of the same repository that was read anyway:

```sh
ln -s package.json .cursorrules
```

both faults are gone: "Can't tell about 2 messages: links are not followed, in … .cursorrules:1". Such links are common, for example for the instructions of coding assistants. An `.env.example` with one Latin-1 letter does the same ("it could not be read as text"), although no code stands in it. By reading, the other four comparisons use the same list of missing files.

**Place:** `Repo::read` in `crates/server/src/more_ends.rs` (`found.symlinks`) and `NO_CODE` in `ends_files.rs`, which knows `.env` but not `.env.example`, `.env.sample` or `.env.local`.
**Wanted:** a link that ends inside the repository hides nothing, because its target is read or named itself. `.env.*` files hold no code.

## Later

**False alarms and missed faults**

- A wrong name inside a nested object is not noticed: `filter.status` described, `args.filter.state` read. Nothing says that inner fields are not compared.
- `with contextlib.suppress(KeyError):` and a guard such as `missing = [k for k in (...) if k not in args]` followed by `continue` still give "needs".

**"Can't tell" or "not read" where the code does show it**

- Tools: `args.lang ||= "en"` and `??=`; `const { order_id, ...rest } = args`; a list with a provider's tool (`web_search_preview`) beside a function counts as "a list of tools that the code does not show".
- Tools: the `ai` package with `tool({ execute })` holds both ends in one object and is still named as not read. `@ai-sdk/openai` gets a second line, though it holds no tools.
- Messages: `map.get(job.name)` with a `new Map([...])`; `Object.entries(handlers).forEach(([name, handle]) => socket.on(name, handle))`; a worker file given with `path.join(__dirname, "proc.js")`; a workspace package without `main`.
- Schedules: a Hono route mounted with `app.route("/jobs", jobs)`.

**A limit for the unexpected**

- `crates/server/src/more_ends.rs` waits for each comparison without a time limit. A limit with the line "took too long, not compared" would keep the next slow shape from holding up a run.

**Text for the assistant in the app**

- `docs/TECHNICAL.md` and `docs/USER_GUIDE.md` are part of the material the app's chat can use. The new section adds one heading (185 characters) to the directory sent with a question and shifts the numbers of the sections after it, also with every switch off. Any change to these files does that, and no inspection sees it. The design note says the assistant's text is unchanged; it should name this exception.

**Adding a tool, queue or language**

| Comparison | Place | Clear? |
|---|---|---|
| Messages | A module and a row in `LIBRARIES`, `message_ends/readers/mod.rs` | Yes for a library. A new language has to be added inside each library's reader |
| AI tools | A row in `LIBRARIES`, `tool_ends/words.rs`; a language is a folder and a line in `tool_ends/mod.rs` | Yes, but the package name goes into `is_sdk` as well, which the table doesn't say |
| Settings | A reader and a line in `read`, `setting_ends/mod.rs`; a form that is only named goes into `unread_forms.rs` | Yes |
| Schedules | A framework in `schedule_ends/frameworks.rs` | Yes for routes. Only `vercel.json` gives schedules, and `read` calls it directly, so a second source needs a small change there |
| Stored data | A folder per language, a line in `stored_ends/mod.rs`; unread packages in `packages.rs` | Yes |

## What was checked

**1. All switches off**

- The branch's own test `both_comparisons_off` and its two saved files were copied to `2f70cff57` and run there: it passes. So the saved files do hold what the code before the branch gives.
- In addition the raw output of both versions was compared for the two projects of that test, before anything is masked: the report, every request to the reviewers, the keys of all stored answers, the record and the estimate. What differs is the commit, the build folder, times, random tokens, and the names of the files of saved AI calls. Those names also differ between two runs of the old version.
- An export package of a third folder: the same 23 files, the same PDF text and the same workbook, except for times and the commit. With all five switches on, only times differ.
- Time for that folder: 6.2 s of processor time before and after the branch (four runs each, alternating).
- `GET /api/feature-flags` lists five more names, as the design note says. The chat text is described under "Later".

**2. Switches on**

- Over 200 small samples in TypeScript, JavaScript and Python: renamed fields, spreads, optional fields and defaults, names put together at run time, sender and receiver in two repositories, tests and generated files, zod, JSON Schema and pydantic. Apart from the points above the results were right.
- About 45 public npm and PyPI packages: no difference was reported and nothing crashed. They are mostly libraries, so this says little about faults missed in real apps.

**3. Large and damaged files**

- 49 damaged or odd inputs (cut files, 200,000 nested brackets, byte order marks, NUL, only carriage returns): no crash.
- A whole inspection without AI over a folder with Latin-1, UTF-16, NUL, a cut file, broken JSON and a line of 700,000 characters: it finishes and names the files it could not read.
- Fine: 1,500 jobs, 1,500 socket events, 7,500 functions in one file, a 30,000 line Vue file, and one-line bundles up to 850 KB, where the time grows evenly with the size.

**4. Tests**

All tests of `camerata-checks`, `camerata-api-types`, `camerata-server` and `camerata` ran at the reviewed commit: unit and integration tests, with the two long `a_resumed_30k_site_calibration_...` tests and Typst 0.15.0. No failure comes from the branch.

- One test did not pass here: `the_session_runs_in_isolation_with_the_room_as_its_folder` refuses a checkout under `/tmp`, where this one lies. The branch does not change it.
- Some others failed at first and passed when repeated: those that must not run as root or need another home folder, a few without Typst or with a full disk, two that were too slow for the time limit set here, and one "Text file busy".
- Skipped: the tests the repository marks as ignored (speed measurements and those that need real stored runs).
- Not run: clippy and the doctests. `cargo fmt --check` is clean.
