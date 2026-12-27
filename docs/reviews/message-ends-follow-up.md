Cloud review (message ends follow-up)
Head: 168f363a42de3cdc86b7758cbb9850f1705f551f
VERDICT: APPROVE

Looked at the commits after `528bd1e34` only. The two points that should be solved before "messages" is measured are solved, and no fault that was reported before is silent now. One small new slip came in with `match` ("Later" 1): a "can't tell" goes silent in a form that is rarely written. It is a change of one line and best made before the measurement.

## 1. The large SQL file

The time now grows evenly with the size. Measured with my own texts in a release build, in one process:

| Text | 250 KB | 500 KB | 1 MB |
|---|---|---|---|
| one statement, a row on each line | 9 ms | 15 ms | 33 ms |
| one statement, all on one line | 87 ms | 338 ms | 1,381 ms |
| a statement for each row, each on its line | 10 ms | 19 ms | 35 ms |
| a statement for each row, all on one line | 53 ms | 200 ms | 741 ms |
| `copy ... from stdin` | 8 ms | 15 ms | 30 ms |
| 100 channels, a row on each line | 24 ms | 33 ms | 49 ms |
| half of it comments | 13 ms | 23 ms | 44 ms |

At `528bd1e34` the first took 13.9 s at 1 MB. Everything on one line still grows with the square, as the author says. At the largest size that is read it stays between one and two seconds, so it can wait.

## 2. "For a person to decide" in place of a firm line

**Nothing is silent.** Compared at both commits:

- 116 programs of my own: 4 pairs of ends beside 29 texts (stores, query keys, attributes, SQL, Python, JSON, HTML, CSS, documents). In each the same lines, the same count to look at and the same "can't tell". The only change is the start "For a person to decide" and the place at the end.
- 4,000 random programs: 3,837 the same to the letter, 163 with only that change.
- 50 public packages (34 from npm, 16 from PyPI) with all five comparisons: the same to the letter.

**Where it is right.** All samples of my last review now name the text that may send: `rooms.get(...).send(...)`, a row in `jobs` that a function sends, a Python helper, a JSON or YAML file. A person needs a glance for that. `create policy`, `alter policy` and an attribute of a page's own element stay firm, and neither can send. Of an access rule and a row for the same channel in one file the row counts, in either order, which is right.

**Where it hides too much.** Nowhere in the strict sense, because the line and the place are always there. It is softer than it needs to be in these cases, where the text can't send: `redis.get(...)`, `localStorage.getItem(...)`, `names.has(...)`, `<div id="room:1">` in an HTML file (in TSX the same stays firm), and a column's default value in SQL. A cache key with the same start as the channel is common, so on real apps many of the firm lines about channels made for each record may become soft. The measurement should count them apart. If they are many, reading calls (`get`, `getItem`, `has`) of a known store could stay firm, as long as nothing is called on the result.

## 3. "Only on some ways"

40 bodies in TypeScript and Python, at both commits. All right except for one form of `match`:

- `process.exit(1)`, `sys.exit(1)` and `os._exit(1)` count only as a statement of their own. `process.exit` without a call, inside `setTimeout`, behind a condition, or on another object (`self.sys.exit`) does not.
- `sys.exit` in a `try` whose `except SystemExit` goes on is still "only on some ways". That is right.
- `if (user) { args.user = user; process.exit(1); }` and then a read of `args.user` is now a fault, "`find` needs `user`". Before it was "can't tell". That is right too: whoever gets to the read has not set it.
- A `match` counts as complete with `case other:` and `case _:`. Not with a value, a class, a condition, `case A | B:`, `case *rest:` or a pair in brackets. A pair without brackets does count, and should not: "Later" 1.

## Later

1. **A pair without brackets counts as a pattern that takes everything.** `Ways::all_write` in `tool_ends/order.rs` asks only for the first pattern of the last case. Input, where every case sets the field: `match kind, user:` with `case "guest", _:` and then `case other, None:`. For another kind with a user nothing is set. At `528bd1e34` the result was "only on some ways", now it is silent. The same with `match user:`, `case None:`, `case a, b:`. With `case _, None:` it was silent before already. Counting a case only when it has exactly one pattern would solve all three.
2. `exit(1)` and `globalThis.process.exit(1)` are still "only on some ways". Harmless.
3. An `id` in an HTML file could stay firm as in TSX.

## What was run

- All tests of `camerata-checks`: 4,773 passed, 0 failed. `cargo fmt --check` is clean.
- `both_comparisons_off` and `more_comparisons` of `camerata`: passed.
- Not run: `more_ends` of the server (this change doesn't touch the server), the other tests, clippy. No model was called.
