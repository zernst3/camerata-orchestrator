Cloud review (rescan and run joined)
Head: 060dffa476033fbffc7f1fc84097cd1ec71c53b9
VERDICT: CHANGES

**The repair is the condition I asked for, and it does what I asked for in the rescan where the call goes. But my condition was too narrow: the finding now goes one rescan later, and its unit says "gone".** That takes one more ordinary commit that touches the server's file and the file where the question stands. I ran a fix for it: a mark on the question. It leaves your design as it is.

Read: `ba25eb70b..060dffa47`, one commit with 7 files. The marker commit `251c67194` came while I read. It changes no file, so this review holds for it too. Paths are in `crates/server/src/`. The examples are runs of mine with made-up code and a scripted reviewer. No model was run.

## Your questions

1. **Is the must-fix of the last review closed?** For one rescan, yes. All six stories that lost the finding keep their question, and their units say "not rechecked". For a second rescan, no: see the must-fix below.
2. **Does each new test fail on the code before?** Yes, all four that should: the three about moved calls and the one in `earlier/tests/shared.rs`. The fifth, about the mended difference, passes on both. It is the counter-check, so that is right.
3. **Does it drop a row that it shouldn't?** Only at a second rescan, as below.
4. **Does it keep a row open that it shouldn't?** In one story, and that is the one the last review named: the name is mended in the call while another changed file has a call whose address isn't shown. When the server is mended, the row goes in all my stories.

## Must fix

### 1. At the next rescan the other call settles the question after all (`app_server/earlier/place.rs:114`, `own_call`, with `at_line` at `504`)

**Scenario.** The first commit is the one of the last review. The server doesn't send `due`. `src/api.ts` reads it, and `src/ids.ts` calls the same address and reads only `id`. The call of `src/api.ts` moves to `src/late.ts` and gives the whole answer on. The rescan asks at `src/ids.ts`, line 1, as your test expects.

Then comes a second commit. It adds a comment line to `src/server.js` and one to `src/ids.ts`. Nothing is mended.

| | First rescan | Second rescan |
|---|---|---|
| Report | the question at `src/ids.ts` | **no row and no question** |
| The unit of the finding | "not rechecked" | **"gone"** |

It is the same in six more runs:

- Both calls stood in `src/api.ts`, and the second commit touches that file and the server.
- The address isn't shown any more, and the call stays in `src/api.ts` beside the other one. The hidden call is even in the lists of the second rescan.
- The address isn't shown any more, and the call is in a new file.
- The second commit writes the line of the other call anew.
- The first commit doesn't touch the server. Only the second one does.
- The call goes to a new file with a hidden address, and no other call has the address. The question stays at its old line. The second commit adds a call with the address to the old file and touches the server.

When the second commit touches neither the server nor the other call, the question stays.

**Cause.** Two things come together, and I missed both when I wrote the condition.

- **The question takes over the line of the wrong call.** `at_line` puts the row at the other call and writes that line into `snippet`. At the next rescan the call stands "on the line that the row quotes", so `own_call` says `Here`. But the quote is no longer the one of the finding.
- **The lists of a rescan hold only the changed files.** The call that was left open is in `src/late.ts`, and that file didn't change this time. `is_whole` doesn't count unchanged files (`app_server/mod.rs:41`). So `own_call` says `AnyOfThem`, although a call that can be the one isn't in the lists.

**Fix.** Mark a row when its place is only a guess, and let a marked row be settled by nothing but a full inspection. The place is known when one of these holds, and in any other case `places` sets the mark:

- `own_call` says `Here`.
- The row stands on a line that is the quoted one, also in another file.
- `own_call` says `AnyOfThem`, and the lists have exactly one call with the method and the address.
- The file was not read this time, so nobody looked.

`own_call` gives `NotShown` for a marked row. The mark has to be saved with the row and stays on it at every further rescan. I kept it in `captures`, and it came through.

With this all seven runs keep their question and the units say "not rechecked". When the server is mended in the second commit, the row still goes. I ran that for a call that moved word for word, with and without another call of the address, and for one that was written anew. My 45 earlier stories end the same with it.

It costs one question more in one case: the call was written anew, another call has the address and the server is mended in a later commit. Then the question stays until a full inspection. That is your rule in doubt.

**For the test:** the story above with its second commit, the one with both calls in `src/api.ts`, and the last one of the list, where the question stays at its old line. As a counter-check, the call moves word for word in the first commit, and the server is mended in the second one: no question.

## What is right now

- **The condition is the one of the last review**, in both parts. You ask for whole lists also when a call with the address is still in the file. That is more careful than what I wrote, and it is right.
- **The six stories** (the call goes to a new file, both calls in one file, four with a hidden address) end with a question.
- **The counter-checks** still settle: the server is mended and the call stays, or it moves.
- **The other stories** of the 45 end as they did before this change, but for the one question more named above.

## Later

The first one was there before this change. The second one comes from it and only asks once too often.

- **The same first line twice in one file.** This one does lose the problem without a word, and it is in your design file already. Two functions have `await api.post("/api/orders", {`, one of them moves to a new file and is written so that its names aren't shown, and the server is touched. The line that is left counts as the own one. I read this in the code and didn't run it. It takes two equal lines and all three changes in one commit, so I don't hold the change up for it.
- **One question more when the address is on a line of its own.** For `api.post(` with the address below it, the quoted line doesn't show the address, so the row needs the second part of the condition. When the server is mended and another changed file has a call with a hidden address, the question stays. I read this in the code too.

## How this was checked

- **45 stories** of the earlier reviews through a full inspection, a commit, a rescan and a full inspection again, on this head and with the trial fix.
- **12 new stories** with two commits and two rescans each: the seven above, one where the second commit touches another file only, one where the call stays in its file, and three where the server is mended. Each was run on this head and with the trial fix.
- **Your new tests** on this head and with the old behavior: I let `own_call` always say `Here`, which is what the code did before.
- **Server tests:** 571 passed and none failed on this head (rescan, app and server, units, stop and resume, cockpit, comparison and cache). With the trial fix, 350 passed and none failed (rescan, app and server).
- **Not run:** a real model, the desktop app and the whole test suite.
