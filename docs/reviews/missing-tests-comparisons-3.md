Cloud review (Missing tests comparisons)
Head: 54e35749620fbe9ebcdef6d856c199eaa45b1d3f
VERDICT: APPROVE

**The open points of round 2 are closed. A tool that is only a name has a line again in every form that I named, and nothing that I
tried got a new false finding. What is left is small.**

Read: `dca68d761` and the marker, which are the whole difference to `18fd175e531df29a1507842a6eee14e700eb0040`.

Paths are in `crates/checks/src`. The examples are short and made-up code. No model was run.

## The points of round 2

- **1, a tool without a word:** closed. All six forms have a line again: a finding where the code shows that the tool goes into a list, else
  "Can't tell".
- **2, the page:** rewritten. The three ways to read such an object are described as the code does it, with two exceptions, see "Later" 1 and 2.
- **3, false findings in TypeScript:** gone for the names in a constant, in short form and spread, and for `rounds[i]`. The choice that is
  also logged says "Can't tell".
- **4, a third key:** a test in each language.

## Must fix

None.

## Later

1. **A choice that a loop takes out of a list still gives the false finding in TypeScript,** as before this piece. Python says "Can't tell" there.
   ```ts
   const rounds = [{ type: "function", function: { name: "get_order" } }, "auto"];
   for (const choice of rounds) await create({ messages, tools: await loadTools(), tool_choice: choice });
   ```
   The same with `rounds.at(i)`, `rounds.find(...)`, `new Map([["a", CHOICE]])` and `q.push(CHOICE)` with `tool_choice: q[i]`. The page says that a name
   which isn't seen as a tool or as a choice gives no certain finding. Here the list alone makes it a tool. A way out: a
   list counts as tools only when it is seen to go to `tools`, or when it also holds a whole tool. Else "Can't tell".
2. **"Can't tell" without need for a common form:** `let choice = "auto"; if (forced) choice = { ... };` and the same in Python. It
   also comes for the default of a parameter. Only when the code doesn't show the tools, so it is one line too many
   and hides nothing. The page names only the choice that a function gets as an argument.
3. **A tool that is only a name goes without a line of its own when `mode` stands beside `tools`:** `create({ mode: "fast", tools: [PING] })`. It is taken
   for `allowed_tools`. Asking for the key `allowed_tools` around it, or for `tool_choice`, would tell them apart.
4. **Two conditions that no test holds:**
   - `is_new` in `only_named` (`tool_ends/ecma/described.rs` and `tool_ends/python/described.rs`). Without it a choice that a function gets as an argument
     counts as a second description beside the whole tool. This is the one worth a case, because it keeps correct apps quiet.
   - `toolChoice` in `CHOICES` (`tool_ends/ecma/named.rs`).

## For the owner

Nothing new.

## How this was checked

- 37 new small apps, my 69 of round 2 and my 115 of round 1, on the state of round 2 and on this one. The new ones ran on `436a2a49b` too.
- 18 conditions switched off, 14 were noticed. Three of the others are "Later" 4, in one of them once for each language. The last one, `is_allowed` in `chosen`,
  changes nothing that I could find.
- A made-up file with 3,000 functions that call each other in lists: 2.1 seconds, 1.9 before.
- All 4,926 library tests of the crate pass at this head, 5 are ignored.
- On GitHub format, the check for personal paths and the list of ignored tests are green. Clippy and the tests of the changed crates were
  still running.
- Not run: the join with the four other branches, a whole inspection and the browser tests.
