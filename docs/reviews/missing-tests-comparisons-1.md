Cloud review (Missing tests comparisons)
Head: 0fa91d96b10cc632576eca1b5b44f93e73021688
VERDICT: CHANGES

**The new cases are a real gain, and nearly every repair makes the comparisons say less that is wrong. But one of them gives
correct Python apps a finding that is false and stated as certain. A client reads that line. It is one condition in one
file.**

Read: the 21 commits since `34231ce77` that don't belong to "Missing tests client_server 2", the whole page
`docs/reviews/missing-tests-comparisons.md` and the case files of `app_database` and `tool_ends`. Of the four other folders I
read the parts under "Wrong today", their first lines and samples.

Paths are in `crates/checks/src`. The examples are short and made-up code. No model was run.

## Must fix

**1. `tool_choice` counts as the description of a tool again, in Python.** `tool_ends/python/described.rs:156-169`
(`only_named`), from `b17d0c9e9`.

An object that only names a tool says which one the model must use. Before, Python never took it for a description. Now it does when
no other description of that name is found. That is so whenever the app loads its tools from somewhere else.

```python
def answer(messages, user):
    response = httpx.post(URL, json={"model": "m", "messages": messages, "tools": load_tools(),
        "tool_choice": {"type": "function", "function": {"name": "get_order"}}}).json()
    for call in response["choices"][0]["message"]["tool_calls"]:
        args = json.loads(call["function"]["arguments"])
        if call["function"]["name"] == "get_order":
            get(args["order_id"].strip())
```

- Before: "Not read: a list of tools that the code does not show".
- Now: "`get_order` needs `order_id` in loop.py:10. Its description in loop.py:6 has no such field." That is false and
  certain. The honest line about the list is gone.

The same comes out with `request["tool_choice"] = {...}` and with the settings kept in a `body` first. When the object goes to
`client.chat.completions.create(...)`, in twelve forms, a "Can't tell" about `get_order` is added that has no reason either.

TypeScript says the same false line for the usual call, `tool_choice: { type: "function", function: { name: "get_order" } }`
beside `import tools from "./tools.json"`. That is older than this piece, and the same function decides it
(`tool_ends/ecma/described.rs:189`).

Fix: an object that only names a tool never says which fields the tool has. When nothing else describes that name, leave it out in
both languages, or keep it as a description whose fields aren't shown. The line "Not read" about the list has to stay. Two cases
each: tools from a file or a function, once with the client and once with the settings as an object.

## Later

1. **A list of test names was committed by mistake:** `tool_ends/tests/cases/all.txt`, 10,703 lines, from `18b732351`. No test
   reads it. Please delete it in the same step, before this lands.
2. **Two more false findings that are certain, both older than this piece.** They belong to the session that works on this comparison.
   - `const user = session.user ?? args.user; return get(args.orderId, user.id);` says that the tool "needs `user`". An app
     that leaves `user` out of the description on purpose is right. `read_in_typescript.txt:106` holds this form as if it were
     a decision.
   - `const key = name === "get_order" ? args.orderId : args.email;` above the choice of the tool says that the other tool
     "needs `orderId`".
3. **Rows that hold a wrong result and don't say so.** `tool_ends` and `app_database` have no part "Wrong today", the five other
   folders do. Whoever repairs such a row takes the fault for a decision. The page names some of them, for example a list of rows of which one lacks a
   needed column. These four it doesn't name. I ran them on PostgreSQL 16:

   | Row | It says | PostgreSQL |
   |---|---|---|
   | `needed_columns.txt:28`, `b text not null default null` | a new row can do without `b` | refuses the row |
   | `triggers.txt:12` and `:13`, `for each statement` or neither of the two | the trigger fills `b` | refuses the row, such a trigger fills nothing |
   | `statements.txt:66`, `create table if not exists a (id int, c int)` after `a` was made | `a` has `c` | `a` keeps its old columns |

   Each of them hides a fault, none invents one. In `setting_ends/tests/cases/schemas.txt:18` and `:19` the two rows with
   `.default("")` and `.default(make())` are wrong by the page itself and belong under "Wrong today" there.
4. **Three conditions that no test holds.**
   - `message_ends/compare.rs:310`: a second name for the same handler counts only inside one repository.
   - `tool_ends/ecma/reads.rs:213`: a field that a pattern takes apart counts as a use of the arguments.
   - `tool_ends/python/reads.rs:396`: `args["a"] = 1` after `args.update(user)` is no read.
5. **A helper that gets the handler still gives a wrong port** (`client_server/server/routers/listens.rs:49`):
   `const make = (h) => http.createServer(h); make(app).listen(4000); make(live).listen(9000);`. The service of `app` now has both,
   before it had none. The answer would have to look at the arguments of that one call. It is rare and nothing reads the port yet.

## What I looked at

**The repairs, each against the state before the whole piece** (`436a2a49b`):

- **`args.id ?? args.orderId`:** right. Over 20 forms of "one of two values" are read as the code runs, or are as careful as before. No new false
  finding.
- **A function inside that isn't given the arguments:** right in both languages, also with several such functions above the choice, in a table and
  with another argument.
- **A pattern that takes a field apart:** right. A default, a check before it, a spread with a value of its own and a type behind it
  are all understood.
- **Keys that Python code adds:** right, the reason is the true one now.
- **`cmin` and `cmax`:** right, PostgreSQL 16 gives both.
- **`{ localStorage }`, `set_cookie(*both)`:** right.
- **`pages/api/reindex.ts` and `pages/api.ts`:** right, also for `[...all]`, `a/index.tsx`, `index/index.ts` and `src/pages`.
- **The search for the port:** the example that took 12 seconds takes under 0.1 now. An app that a class or a helper holds is found. A
  class with two servers gives only the right port.

**The first section of the page** is useful and careful. Whoever joins the four branches should read it first, above all the table about
schemas that are happy without the setting.

**Breaking the code:** I switched off 20 conditions, 17 were noticed. The three others are "Later" 4.

## For the owner

- The page asks what to say of a schedule behind a list of redirects that isn't shown. I think "can't tell" is the honest answer. It
  changes what a client reads, so it is yours to decide. Leaving it as it is loses nothing against today.
- The three choices that make the check of calls quieter are the careful side. I have nothing against them.

## How this was checked

- 115 small apps with AI tools of my own and the 655 rows and apps of `tool_ends`, on the old and the new state side by side.
- 53 published npm packages, most of them for AI tools: no difference is added or lost and none got slower. In 11 of them other
  lines changed, nearly all about names that are made while the app runs. The ones I looked at were calls in earlier messages, which are rightly gone.
- 18 small apps for addresses and ports, together with the examples from my two earlier reviews.
- All 4,924 library tests of the crate pass at this head, 5 are ignored.
- On GitHub format, clippy, the check for personal paths and the list of ignored tests are green. The tests of the changed crates
  were still running.
- Not run: a join with the four other branches, a whole inspection and the browser tests.
