Cloud review (rescan and run joined)
Head: 8ae0b92243a5ed779fa7dfc7146052e51f77a688
VERDICT: CHANGES

**The note is right, and the must-fix of the last review is closed. One must-fix is left, and it is another one: a question goes at the first rescan when it lands on a line where the rescan finds a different difference.** The unit then says "gone". It takes the same ordinary commit as in the fifth review, only that the second call has a difference of its own. This was there before the note, and I missed it in the earlier rounds. I ran a fix for it: one more condition in one function.

Read: what changed from `251c67194` to this head, 8 files. This head has the files of `5ca8ca1d1` and the type `Edits` in one test file. Paths are in `crates/server/src/`. The examples are runs of mine with made-up code and a scripted reviewer. No model was run.

## Your questions

1. **Is the note set in the right cases?** Yes. In all my stories it says "guess" where the question may stand at another call, and "known" where it stands at its own. The one gap is under "Later".
2. **Is it saved and kept?** Yes. It came through four rescans in a row, also through one that touched other files only. A guess is neither settled nor dropped, also when the file where it stands is deleted.
3. **Is it in a client file?** No. The key is in the list of bookkeeping keys (`ai_audit/finding_merge.rs:1047`). Your test compares the PDF data, the inspection file and the workbook with and without it, and it passes. I also searched the code for places that write out all `captures`, and found none that goes to a client.
4. **Do the 12 stories with two rescans end as with my trial fix?** Yes, all 12. The 45 earlier ones end as on the last head.
5. **Do the new tests fail without the change?** Yes, the six that should. The seventh, with the mended server, passes on both. It is the counter-check.

**The three choices of the author**

- **An older question without a note counts as a guess:** right. Nobody can say where its call went. It costs one question too many until the next full inspection.
- **The note is a bookkeeping key:** right, see 3.
- **"Exactly one call" also asks that this call was compared:** the code doesn't ask that (`app_server/earlier/place.rs:122`, `is_known`). It asks for whole lists and exactly one call with the method and the address. No call with a hidden address may be the one. **The code is right as it is.** When there is only one such call, it is the own one, also when its names aren't shown. Such a question says "known" and still stays, because an open call settles nothing. I ran that in three stories. Only the words are wrong, in the commit message and in the design file ("Every call that it can be was compared").

## Must fix

### 1. A question goes because the rescan finds another difference on the same line (`app_server/earlier.rs:117`, `is_found_again`)

**Scenario.** The server sends neither `due` nor `total`. Both calls stand in `src/api.ts`, and each has a finding of its own:

```ts
export const late = () => api.get("/api/orders/late").then(({ id, due }) => [id, due]);
export const more = () => api.get("/api/orders/late").then(({ id, total }) => [id, total]);
```

A commit moves the first call to `src/late.ts` and lets it give the whole answer on: `.then(give)`. It also adds a comment line to `src/server.js`. Nothing is mended.

| After the first rescan | |
|---|---|
| Report | only the finding about `total`, at `src/api.ts`, line 1. **Nothing about `due`** |
| The unit of `due` | **"gone"** |

It is the same in two more runs:

- The first call stays in `src/api.ts`, and its address isn't shown any more.
- The two calls are in different files, and the second one starts to read `total` in the same commit.

When the second call had its finding before and stands in another file, the question about `due` goes to `src/late.ts` and stays.

**Cause.** The question about `due` is placed at the call that reads `total`. `is_found_again` compares the place and the title. The title is "The app reads what the server does not send" for both, so the finding about `total` counts as the one about `due`. The names are only in the explanation, and nobody compares that. The new code then puts the note of the guess on the finding about `total`, which is not about the same thing.

**Fix.** Count a finding as found again only when it also says the same as the question. I compared `said_first` of both, without the numbers behind `, line `, because the line of the server's address moves when its file changes. With this, all three runs keep the question about `due` beside the finding about `total`, and the unit says "not rechecked". No row was doubled in any of my 73 stories.

**For the test:** the story above, and the one where the address isn't shown and the call stays. As a counter-check, the question and the finding say the same and only the server's line moved: one row, no question.

## Later

- **The quoted line without the address counts as known** (`app_server/earlier/place.rs:132`). This one does lose the problem without a word, at the second rescan, and it is in your design file already. The address stands on a line of its own, and two calls in two files begin with the same `await api.post(`. The first one moves and can't be compared. The question goes to the second one, and its line is "the quoted one", so the place is "known". The next rescan that reads that file and the server settles it. I ran this with lists written by hand. It takes two equal first lines that don't show the address, so I don't count it as an ordinary change. The fix is small: for a row that stands at its call, the quoted line makes the place known only when it shows the address (`shows_the_address` in `own_call`).
- **A unit can say "gone" while the report still asks.** The rescan finds the same difference itself at the place of a guess, on another line of code. The unit says "gone", as in the open point about lines that were written anew. When that call is mended later, the report asks about it again and the unit still says "gone".

## How this was checked

- **The 45 stories** of the earlier reviews and **the 12 with two rescans**, on this code.
- **16 new stories:** eight with up to four rescans for the note, and eight with two findings of one address. The three of the must-fix are among them.
- **The trial fix:** all these stories again. Apart from the three, all end the same.
- **Your new tests** on this head and with the old behavior: I let `is_a_guess` always say no.
- **Server tests:** 642 passed and none failed on this head (rescan, app and server, units, stop and resume, cockpit, comparison, cache and merging of rows). With the trial fix, 357 passed and none failed (rescan, app and server).
- **Not run:** a real model, the desktop app and the whole test suite.
