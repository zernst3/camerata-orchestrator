Cloud review (three comparisons)
Head: 528bd1e34dda950b63367f75186d5ea6d54692cc
VERDICT: APPROVE

Third look, at the commits after `827d02ef5` only. The three side effects are gone, the work stops at the time limit and says so, and with the switches off nothing changes. What is left is small and stands under "Later". Its first two points should be solved before "messages" is switched on.

## The three questions

**1. Are the side effects gone, and are there new ones?**

| Side effect of round two | Now | Checked with |
|---|---|---|
| A wrong name with a default was silent (`Number(args.maxResults) \|\| 10` beside `max_results`) | For a person to decide, in all nine ways of the second look, and also for a default in `const { maxResults = 10 } = args`, `"maxResults" in args`, `setdefault` and `.get` | 23 new samples. Code that reads both spellings, renames one to the other or sets the field itself stays silent |
| Any text with the start of a channel hid a fault | Two names that are nearly the same always reach a person. Two different names are reported when the text can't send | 88 new samples, 42 of them with 21 real senders in SQL, Python, Go, Dart, Swift, Elixir, Kotlin and TypeScript. 18 of the 21 still mean "can't tell". The other three are "Later" 2 |
| "Only on some ways" was said where every way sets the field | Gone for `if`/`else`, `elif`, `switch`, `match`, `try` and helpers | 16,000 random programs whose right answer was worked out way by way, see below |

Random programs, half TypeScript and half Python, with branches up to three deep, loops, `try`, `return`, `throw`, `break`, `continue` and new values for the arguments:

| Right answer | Said before | Said now |
|---|---|---|
| Every way sets it | "Only on some ways" in 2,161 of 5,556 | In 135 of 5,556. The one I opened has code after a `throw` that can never run |
| No way sets it (a real fault) | 2,216 of 2,769 reported | The same 2,216 |
| Some ways set it | Silent in 316 of 5,723 | Silent in 319. Two of the three new ones, which I opened, have code after a `return` that can never run |

No fault that was reported before is silent now, in any sample. 50 public packages from npm and PyPI give the same lines as before, to the letter. So do 10,000 random programs of the earlier rounds' kind (new seeds).

**2. Does the work stop at the limit?** Yes.

- Whole runs with a short limit: twelve helpers in a row that each hand on a parameter 24 times (0.3 s and 5 s), a repository with one file of 1 MB (0.2 s, all five comparisons cut short), and a seed file of 1 MB (2 s). Each line says "took too long, not compared". None says "agree" or shows a part of a result. Right after the run no thread of a comparison is left.
- Inside one large file: 13 folders with a file of up to 1 MB each (TypeScript, Python, SQL, YAML, JSON, settings, schedules, one long line) and one with 6,000 files. The sign was given at 10 or 12 moments for each of the five comparisons. The work ended at most 0.5 s later, once 2.3 s (reading a `vercel.json` with 15,000 schedules is one step). Without the sign some of these take over 20 s.

**3. Switches off:** the same as on `feat/audit-report-export` (`8a91e998c`). The off test of this head passes, and what a run writes, stores and sends is equal in both. Only the commit, the build folder and values that are random in every run differ. Two runs of the same build differ in those random values too.

## Later

1. **A large SQL file takes quadratic time, new with this fix.** `message_ends/mentions/sending.rs`, `only_keeps` and `has_sign`: for each place with the channel's start, the whole statement around it is read again. Input: `room:${id}` in the code, `realtime.send` in some migration, and a seed file with one `insert into notes (id, topic) values ('1', 'room:1'), ('2', 'room:2'), ...`. 62 KB: 62 ms (2 ms before). 250 KB: 1.3 s (9 ms). 500 KB: 5.5 s (54 ms). 1 MB: 13.9 s (31 ms). A data dump has this form, and a few such files reach the limit, so nothing at all is compared for messages. Finding out once per statement what it does would solve it.
2. **A firm "nothing sends it" where the text may send after all.** These were "can't tell" before. In each, `created` is received on `room:${id}` and the event of the sender is only known at run time:
   - `rooms.get(`room:${id}`).send({ type: "broadcast", event, payload })` with `rooms` from a package, and `subs.set(`room:${id}`, handler)`. `is_key` takes every `.get` and `.set` for a store. A result on which something else is called (`.send`, `.on`) is no value from a store.
   - `insert into jobs (topic, ev) values ('room:1', 'x')` and, in the same file, a function that calls `realtime.send` with `j.topic` from that table.
   - A Python or Ruby file that calls a helper of a package (`publish(f"room:{id}", ev, {})`), or a JSON or settings file that lists the channels, when no file in another language shows a sign of sending. The design note says that a helper of another package hides what it hid before. That is so only for TypeScript and JavaScript.

   Saying "for a person to decide" whenever such a text was passed over would make all of them right without hiding a fault again.
3. **"Only on some ways" is still said** for `else { process.exit(1); }`, `sys.exit(1)`, a helper that always throws, `for ... else`, a `match` whose last case is a name (`case other:`), and a `break` with a label. Harmless: it says too little, nothing wrong.
4. **Texts that still hide two different names**, though they can't send: `redis.setex`, `mget`, `hgetall`, `revalidateTag`, `useSWR`, `invalidateQueries`, `key={...}` of an own element, and a key that is first put in a constant.
5. **Silent before and now:** the field is set, and then the arguments are read anew: `args.t = x; args = JSON.parse(call.function.arguments); use(args.t)`.
6. **Time, as before:** a file with 13,000 one-line functions takes 7 to 9 s for AI tools, growing with the square. The limit covers it.

## What was run

`cargo fmt --check` clean. `camerata-checks`: 4,749 passed, 5 ignored. `more_ends` of the server (9), `both_comparisons_off` and `more_comparisons` passed. Not run: clippy, doctests and the other server tests. No model was called.
