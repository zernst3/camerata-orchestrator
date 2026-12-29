Cloud review (Missing tests comparisons)
Head: 18fd175e531df29a1507842a6eee14e700eb0040
VERDICT: APPROVE

**The false finding from round 1 is gone in both languages, also in the forms that I tried anew. The honest line about the list
of tools is back. The repair is a little too quiet about one kind of tool that hardly any app has, see "Later" 1.**

Read: the two commits since `0fa91d96b10cc632576eca1b5b44f93e73021688` and the marker, with all cases that they add or move.

Paths are in `crates/checks/src`. The examples are short and made-up code. No model was run.

## The points of round 1

- **Must-fix 1, `tool_choice` as a description:** closed. In the call, in settings of their own, set later, in a constant, in another file, in a
  table, behind a condition and given back by a function: each now says "Not read: a list of tools that the code does not
  show" and nothing else. The names under `allowed_tools` are right too when they are written in place.
- **The list of test names:** deleted. It is still in the history of the branch, so squash the commits when it lands.
- **Rows that hold a wrong result:** all marked, in `app_database`, `setting_ends` and `tool_ends`. The table on the page is right.
- **Three conditions without a test:** each has one now. I switched all three off again and each was noticed.
- **The helper with two ports and the two older false findings:** written on the page, as agreed.

## Must fix

None.

## Later

1. **A tool that is only a name can vanish without a word** (`added` in `tool_ends/ecma/named.rs` and `tool_ends/python/named.rs`). When
   `PING` is `{ type: "function", function: { name: "ping" } }`, it counts only when it is seen to go into a list. These ways
   aren't seen, and the report has no line for the tool any more:
   - TypeScript: `tools.push(on ? PING : OTHER)`, `tools[0] = PING`, `tools.splice(0, 0, PING)` and `register(PING)` with a function
     of the app that pushes it.
   - Python: `tools.append(PING if on else OTHER)` and `tools.extend((PING,))`.

   In TypeScript there was a finding or a "Can't tell" before. In Python the two were found only since `b17d0c9e9`. I don't ask for it now: a
   tool with a description is still read in all these ways, and one without any gives the model nothing but a name. A way out that
   hides nothing: leave the object out only when it is seen to go to `tool_choice`. Else keep the line "Can't tell ... it
   stands in no list the code writes out", which exists already.
2. **The page says "Quieter than before in one place".** There are more, the ones above. Please name them there.
3. **Three forms still give the false finding in TypeScript,** as before this piece. Python says "Can't tell" there:
   - the names stand in a constant: `const names = [{ type: "function", function: { name } }]` and then `allowed_tools: { mode: "auto", tools: names }`,
     also as `tools` in short form and as `[...names]`
   - a list of choices, one for each round: `tool_choice: rounds[i]`
   - a choice that is also pushed into a log
4. **One condition that no test holds:** an object with a third key, such as `strict: true`, is a tool and no choice (`only_names_a_tool`,
   `count() != 2` in `tool_ends/ecma/named.rs`).

## For the owner

Nothing new. The two questions of round 1 stay.

## How this was checked

- 69 new small apps: 24 with a choice, 45 with a tool that is only a name, in both languages, on `436a2a49b`, on the state of round 1 and on this
  one. My 115 apps of round 1 again: every line that changed is one that should.
- 18 conditions switched off, 15 of them new. 17 were noticed, the other one is "Later" 4.
- All 4,926 library tests of the crate pass at this head, 5 are ignored.
- On GitHub the checks of this commit were still waiting for a machine. Those of `0fa91d96b` were stopped by the newer push, with the short ones
  green.
- Not run: the join with the four other branches, a whole inspection and the browser tests.
