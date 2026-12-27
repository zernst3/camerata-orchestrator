Cloud review (three comparisons)
Head: 827d02ef525d3bd8d24478d85ce489e7c4a43dd9
VERDICT: CHANGES

Second look, only at what changed since `8d3ed134f`. "Before" means that commit. Paths without a crate are in `crates/checks/src/`.

## In short

| Question | Answer |
|---|---|
| Are the eight points solved? | Yes, for every input of the first review. Points 2, 4 and 5 have a side effect: must-fixes 1 to 3 |
| Does each fix have a test that fails without it? | Yes, all eight |
| Did a real fault become silent, or a new false report appear? | Both: two kinds of faults (1 and 2) and one untrue line (3) |
| Does a run go on after the time limit? | Yes, with the line "took too long, not compared." |
| Does nothing keep working afterwards? | **No.** The comparison goes on until it is done or the program ends |
| Is everything the same with all switches off? | Yes |

## Must-fixes

All of them show only with a switch on.

### 1. AI tools: a wrong name with a default is silent now

The description has the optional field `max_results`. The code reads `maxResults`, so the model's wish is always lost:

```ts
load(args.order_id, Number(args.maxResults) || 10);
```

Before: "For a person to decide: `find` needs `maxResults` … but `max_results`, which the code does not read. The two names differ only in spelling." Now: nothing. The same happens with:

```ts
parseInt(args.maxResults, 10) || 10
args.maxResults > 0 ? args.maxResults : 10
Number.isFinite(args.maxResults) ? args.maxResults : 10
args.maxResults ||= 10;
```

```python
with contextlib.suppress(KeyError):
    more(args["maxResults"])
```

`args.maxResults ?? 10` and `args.get("maxResults", 10)` were silent before as well, so the gap is older. The fixes for point 2 made it much wider. When the described field is required, the fault is still reported from the other end; an optional one is not.

**Place:** `tool_ends/compare.rs`, `fields`: a read with `Need::Copes` or `Need::Compared` becomes a note before `unread_instead` is asked.
**Wanted:** ask first. When the description has a field that no code reads and that differs only in spelling, it is "for a person to decide", with or without a default. That needs no new guess, because both loose ends are there. A default without such a partner stays silent.

### 2. Messages: any text with the start of the channel hides a real fault

Sender and receiver stand in the same file, on the same channel, with two names for one event:

```ts
sb.channel(`room:${id}`).on("broadcast", { event: "moved" }, show).subscribe();
sb.channel(`room:${id}`).send({ type: "broadcast", event: "move", payload: {} });
```

Before: "`moved` … is received …, and nothing sends it. `move` … is nearly the same name." One of these lines anywhere in the repository now turns that into "Can't tell about 2 messages":

| Added line | What it is |
|---|---|
| ``redis.get(`room:${id}`)`` | a key in a cache |
| ``<div id={`room:${id}`} />`` | an id on a page |
| ``useQuery({ queryKey: [`room:${id}`] })`` | a key in the browser |
| `create policy … using (realtime.topic() like 'room:%')` | the access rule that Supabase asks for on private channels |
| `insert into things values ('room:1')` | sample data |

BullMQ has the same: a queue `mail-${env}` with the job `send_mail` on one side and `sendmail` on the other goes to "can't tell" because of `name: mail-worker` in a deployment file. The two names need not be alike: `moved` and `position_changed` are hidden too.

A channel with a fixed name (`kitchen`) did this before already. But a start such as `room:` or `user:` stands in many more places than a full name.

**Place:** `message_ends/mentions.rs`, `wanted` (`is_start`, `is_rest`) and `stands`.
**Wanted:** the texts of point 5 (SQL that calls `realtime.send` or `realtime.broadcast_changes`, a REST call) must keep hiding it, the ones above must not. Two ways that fit the code:

- When both ends are seen on the same channel and their names are alike, keep "for a person to decide", whatever else stands somewhere.
- Let only the start of a channel count that stands in a file or a statement which can send. An access rule, a cache key and an id on a page can't.

### 3. AI tools: "sets it only on some ways" is said where every way sets it

```ts
if (user) { args.tenant = user.tenant; } else { args.tenant = guest; }
load(args.order_id, args.tenant.id);
```

gives "Can't tell …: the code sets `tenant` itself only on some ways". Before it was silent, as it should be. The same line comes for:

- `if … else { throw … }`, and with `return`; in Python `else: raise` and `else: continue`
- `if`/`elif`/`else` and a `switch` with a `default`, each of which sets the field
- `if (user) { args = { user, ...args }; } else { args = { user: guest, ...args }; }`

The test `a_field_the_code_adds_under_the_same_name_is_its_own` has the first form, but it only looks for "needs" and doesn't notice the new line.

**Place:** `tool_ends/order.rs`, `after`, and `tool_ends/added.rs`, `write`: each write is looked at alone.
**Wanted:** when each branch either sets the field or leaves, it is set on every way. The test should ask for no line at all.

## The eight points

| # | Point | Result |
|---|---|---|
| 1 | Time with many tools | Solved. 100 tools in a `switch`: 19 s before, 0.03 s now. 400 tools in nine forms (`switch`, `else if`, `if`, conditions with `?`, one function per tool, `elif`, `match`): 0.1 to 0.6 s |
| 2 | A field with a default | Solved in 34 correct variants. Must-fix 1 is the other side of it |
| 3 | A field that is tidied up | Solved, also inside a helper, in Python, and for a wrong name |
| 4 | Fields the code adds itself | Solved for `{ user, ...args }`, `Object.assign`, `dict(args, …)`, `args \| {…}` and two in a row. Must-fix 3 is new |
| 5 | Supabase messages sent by the database | Solved for a fixed start, a fixed end (`` `${id}:orders` ``), `format('room-%s', …)` and the REST call from Python. Must-fix 2 is the other side of it |
| 6 | Pairs of stored data | Solved. 2,000 keys on each side: 6.4 s before, 0.06 s now |
| 7 | Long expressions | Solved. A chain of 2,000 calls in Python: 0.02 s. 20,000 parts of a text in TypeScript: 10.6 s before, 0.08 s now |
| 8 | Links and `.env.example` | Solved, also for a link to a folder, to a link, to a test, a lock file, a picture and an ignored file. Two rare kinds are left under "Later" |

**Tests that fail without the fix.** For 1 to 5 and 7 the new tests were put on the old code: 21 of 23 fail there. The other two guard what was right before (`a_conversion_without_a_default_needs_the_field`, `tables_of_many_functions`). For 6 and 8 each fix was taken out of a copy of the new code, and its test fails.

## The time limit

Tried in a whole inspection without AI, with a limit of 0.3 s in a copy and a repository that takes over a minute to compare:

- The line "Compared AI tools in …: took too long, not compared." comes, the other comparisons and the report follow, and the run ends normally.
- The thread of the comparison went on using a whole processor core until the program ended. It also keeps the repository's files in memory. The design note says so itself (section 2).

On the command line this does no harm, because the program ends. In the app it runs on for as long as the comparison takes, and each further inspection of the same repository adds one more thread. So this need not hold up landing it switched off, but **it should be solved before a switch is turned on in the app**: pass a sign to stop that the long loops look at, or run the comparison in a process of its own that can be ended.

## Later

- **Time:** a value that goes through helpers which each use it many times still grows with about the fourth power. Twelve helpers in a row, each handing its parameter on 24 times, take over a minute (12 times: 1.2 s). It was slower before and is unlikely in real code. Keeping the answer per parameter in `tool_ends/ecma/needs.rs`, `by_parameter`, would end it.
- **AI tools:** `const a = args; args.tenant = user.tenant; load(a.order_id, a.tenant.id)` gives "needs `tenant`". Before it was silent. The other way round (`a.tenant = …`, then `args.tenant`) was wrong before as well. Two names for one object are rare here.
- **Links:** one that leads into `node_modules` or `vendor` still leaves every missing end open, although the folder itself doesn't.
- **Messages:** fixed channel names have the weakness of must-fix 2 as well, since before this change. The same solution would help there.

## What was checked

- **Old against new, on the same input:** all samples of the first review (about 270 small apps), about 230 new ones, and about 50 public npm and PyPI packages with all five comparisons. The packages give the same text to the letter.
- **Rewritten control flow and saved answers:** 3,000 random programs for AI tools and 3,000 for messages, half TypeScript or JavaScript and half Python. No line differs between old and new.
- **Time:** 72 measurements in growing sizes. The slowest takes 1.3 s; 22 of them were stopped after 20 s before.
- **All switches off:** compared with `feat/audit-report-export` at `8a91e998c`, which is merged in. The branch's test `both_comparisons_off` passes on feat's own code with both saved files, so those files do hold what feat gives. The raw output of both versions was compared as well (report, requests to the reviewers, keys of stored answers, record, estimate): only the commit, the build folder, times and random values differ. Outside tests, the fixes since the first review touch only the code of the comparisons.
- **Tests:** all 4,741 of `camerata-checks`, `more_ends` and the two whole runs `both_comparisons_off` and `more_comparisons` pass. Of the tests in `camerata-server` about 4,450 of 10,370 were run, among them all of `onboard` and `run_store`. All passed; some needed an ordinary user, Typst or a clean environment first. `cargo fmt --check` is clean.
- **Not run:** the rest of `camerata-server` and `camerata`, clippy and the doctests.
