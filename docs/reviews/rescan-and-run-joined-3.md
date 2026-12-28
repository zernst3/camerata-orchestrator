Cloud review (rescan and run joined)
Head: a81b47362b046aec4835031bb8a50dc52505ff4c
VERDICT: CHANGES

**Both must-fixes of the last review are closed in their scenarios.** The list of the rescan now decides about a call that its file doesn't show. That is the right way. **Three cases are left in which a real difference goes or its unit says "gone".** The one to look at first is a call that moves to another file.

Read: `2d508dce7..a81b47362`, two commits. The second one changes no file, so the tree is the one of `3849f1039`. Paths are in `crates/server/src/`. The examples are runs of mine with made-up code and a scripted reviewer. No model was run.

## Must fix

All three break the same promise: a rescan drops no difference that is still there. In each run nothing was mended, and a full inspection of the same commit has the row again.

### 1. A difference goes when its code moves to another file and the old file stays (`app_server/earlier.rs:85` to `108`, `where_it_stands`)

**Scenario.** `src/api.ts` calls `POST /api/orders/remind`, which the server doesn't have. A commit takes this line out of `src/api.ts` and puts it, word by word, into the new file `src/remind.ts`.

| What moves | Rescan | Unit | Full inspection of the same commit |
|---|---|---|---|
| The line of the call | **No row** | **"gone"** | The row is back, in `src/remind.ts` |
| The line that reads a name: `show(order.due);` from `src/page.ts` to `src/due.ts` | **No row** | **"gone"** | The row is back, in `src/due.ts` |
| The call, and its line is written anew on the way | **No row** | **"gone"** | The row is back, in `src/remind.ts` |

This is older than the two commits, and I missed it before. Splitting a file is a common change. The first lines of `earlier.rs` say that a row goes "when no file holds the call any more", and here a file does hold it.

**Cause.** Other files are searched only when the old file is gone. While it is still there, only its own text and its own list count.

**Fix.** Before a row counts as gone:

- **Look for the quoted line in the other changed files too,** as for a renamed file. I ran this for a file that stays: the first two cases end with the question in the new file, and the unit reads "not rechecked".
- **Ask the lists of all files that were read again,** and not only the one of the old file: a call with the same method and address in another file is where the question stands. A call there that can be the one keeps the question open. This closes the third case. It also closes the open point about a file that is renamed while the line is written anew. I didn't build this part.

**For the test:** the three cases above and the renamed file with a new line.

### 2. A unit says "gone" when the question about it stands at the line of another finding (`remediation.rs:1032` and `1049`, `is_known`)

**Scenario.** `src/api.ts` has two calls that the server doesn't have, one below the other. Both have a row.

```
api.post("/api/orders/remind")
api.post("/api/orders/late/remind")
```

A commit takes the first address from a constant in another file: `api.post(paths.remind)`.

| | |
|---|---|
| Report of the rescan | Two questions at the line of the second call. One of them is about the first call. |
| The unit of the first call | **"gone"** |
| Full inspection of the same commit | Both rows are back |

The same happens with `api.get("/api/orders/drafts")` above `api.post("/api/orders/drafts")`, when the comment lines above them go and the first call gets a second argument. No constant is needed there.

**Cause.** The first call isn't found by its line, so its question goes to the nearest line with `/remind`. That is the line of its neighbour. `is_known` then sees that the inspection had a finding at that line and takes the question for the neighbour's. The check of the unit's other findings, right behind it, does the same when both are in one unit.

**Fix.** Two steps:

- **In the unit,** compare what the question is about and not only its line. Its text still names the method and the address (`called_by`). When the unit's own row in the inspection it was made from names the same call, the question is its own, and the finding stays open. I ran this: both units read "not rechecked" in both cases, and your test with the neighbour still passes.
- **In the report,** let the list go first. When the quoted line is gone and the list of the file has the call, its line is right, and the nearest line with the same end is a guess. This part I didn't build.

**For the test:** the two cases above, once with a unit for each row and once with both rows in one unit.

### 3. A row about a name still goes when its old line had a link with the end of the address (`app_server/earlier.rs:99`)

**Scenario.** `src/page.ts` reads `order.due`, and the call `GET /api/orders/late` is in `src/api.ts`. The line of the row is `link("/orders/late", order.due);`. A commit turns it into `show(order.due);`.

**Wrong.** The rescan has no row, and the unit says "gone".

**Cause.** The old line holds `/late`, so the row counts as one that stands at the call. The code looks for `/late` and finds nothing. Then it asks the list of `src/page.ts`, which has no call at all, and takes the row for gone.

**Fix.** The text of the row says where the call is: "The call is in `src/api.ts`". When that is another file than the row's own, look for the name, whatever the line shows. I ran this: the question stays at the new line, and the unit reads "not rechecked".

**For the test:** `a_row_where_a_name_is_read_is_looked_for_by_the_name` has a row at the line of its call whose text says that the call is in another file. The comparison can't write such a row. It is the only one of 227 tests that fails with my three trial fixes. Give that row the path of its own file or no such sentence.

## What is right now

- **A reading line that is written anew or wrapped** keeps its question, and it goes when the file has the name no more and nothing was moved.
- **A call whose address stands in another file** is found by the list, at its new line.
- **A call that is taken out** goes when the list is whole, also when its file has no other call.
- **A list that isn't whole** keeps the question: a part that failed, a file that wasn't read in full or a call that was thrown out. Files that nobody had to read don't count.
- **An inspection that is no longer saved** keeps the unit's finding open.

## Later

1. **A question about a call that was taken out stays when a neighbour has the same end.** With the two calls of must-fix 2, take the first one out: the question about it goes to the line of the second. It only shows more. When the list goes first, as in must-fix 2, this is solved too.
2. **A file that the inspection leaves out now** because it became too large or has a very long line counts as gone, and its rows go. This is by reading, I didn't run it. A question at the old line would be safer, because the file is still there.
3. The three open points in the message of the last commit: the renamed file belongs to must-fix 1. The other two are no reason to wait.

## How this was checked

- **My own cases:** eight stories, each with a full inspection, a unit for each row, a rescan and a full inspection again, with and without the trial fixes.
- **Server tests at this head:** the 551 about rescans, app and server, units, stopping and the baseline of a rescan. All pass.
- **With the three trial fixes:** 227 about the rescan of app and server, the comparison, the units and the baseline. 226 pass, and must-fix 3 names the other one.
- **Not run:** the full server suite, the CLI tests and the UI tests. The message of the commit gives the author's numbers for them.
