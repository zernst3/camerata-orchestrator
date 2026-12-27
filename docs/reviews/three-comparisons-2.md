Cloud review (three comparisons)
Head: 827d02ef525d3bd8d24478d85ce489e7c4a43dd9
VERDICT: CHANGES

Second look, only at what changed since `8d3ed134f`. "Before" means that commit. Paths without a crate are in `crates/checks/src/`. **This part is still being written:** the tests are running.

## In short

All eight points are solved for the inputs of the first review and for most close variants. The time is fixed very clearly. Three things have to change before this lands: two real faults that were reported before are hidden now, and one new line says something untrue.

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
