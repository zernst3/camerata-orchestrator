Cloud review (three comparisons)
Head: 8d3ed134f63ebfdba06a2469d3d5acf30c81ed67
VERDICT: CHANGES

Compared with `feat/audit-report-export` at `2f70cff57`. Paths without a crate are in `crates/checks/src/`. This is the first part; the test runs are still going, and their results follow.

## Must-fixes

All of them show only with a switch on.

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

**Place:** the handling of a write to a field in `tool_ends/ecma/reads.rs` and `tool_ends/python/reads.rs`.
**Wanted:** the read on the right of the write counts, because it runs first.

### 4. AI tools: fields the code adds itself are reported when the name is reused

```ts
let args = JSON.parse(call.function.arguments);
args = { user, ...args };
load(args.order_id, args.user.id);
```

gives "`find` needs `user`". With a new `const` for the result it is silent, as the design asks.

**Place:** `tool_ends/ecma/`, where fields the code adds are collected: an assignment to the same name isn't taken.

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
