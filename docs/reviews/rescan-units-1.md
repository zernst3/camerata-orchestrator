Cloud review (Rescan units)
Head: 17562e316e001505a4892e91421ea5a6451ae561
VERDICT: APPROVE

**The points of my review of "Rescan follow-up 1" are closed. The report of a rescan doesn't change, only what a unit says and
where a question stands. The large case, half a repair beside a call that is mended in full, now says "still open". One rare
combination went the other way, from "moved" to "gone". The report and the unit of the other call still name the fault there, so
it is under "Later".**

Read: `2c1b954ae` and the marker, which are the whole difference to `51b70cae7`, and point 15 of
`docs/design/rescan-one-story.md`.

Paths are in `crates/server/src`. The examples are short and made-up code. No model was run.

## The earlier points

- **"Later" 1, half a repair beside another one:** closed. In all 522 combinations of that kind the unit said "gone", now it says "still open" or
  "moved".
- **"Later" 2, "moved" because of a call that nobody touched:** left as it is, and point 15 says so with the reason. The reason
  is right: my small repair would have made a unit say "gone" about a call that moved.
- **"Later" 3 and 4, rows without names and without a method:** closed, with tests.
- **Four forms of taking a name out of an object:** right. `send([{ due }])`, `const all = [{ due }]` and a type in braces are still
  no reading.

## Must fix

None.

## Later

1. **A unit can say "gone" now where it said "moved"** (`remediation.rs:1081`, `is_of_another` with `can_be_left_of`). Two calls go
   to the same address, and the code shows the method of only one of them. `src/api.ts` has `GET /late` without `due` and `total`,
   `src/more.ts` has `/late` without `due`. One commit mends the second call in full, moves the first one to `src/more.ts`,
   writes it anew and mends `total`.
   - Before: the unit of the first call says "moved" to `src/more.ts`, which is right.
   - Now: "gone". The unmarked method makes the row of the second call count as an earlier place of the first.
   - The rescan's report has the row, and the unit of the second call says "still open" in that very file. With both methods shown it was so
     before, and point 15 names that case. So nothing is out of sight.

   A small repair that I didn't try: a method that isn't shown may join a row with its own earlier row, but not count as another call's
   place.
2. **A second condition that decides nothing:** `&& !is_of_another(f, asks_about)` in `is_left` (`remediation.rs:1093`). Without it no test
   fails, and none of my combinations ends in another way. Drop it, or add the case that needs it.
3. **The same for `!is_at(text, *open, "(")`** in `is_in_a_pattern` (`app_server/earlier/reads.rs:63`): no test fails without it.

## For the owner

The marker asks how a decision could stay with its place when two findings have the same line of code. That needs another way to save decisions. It
isn't part of this piece, and nothing waits for it.

## How this was checked

- All combinations of one and two calls that can be made from three names: each name mended or not, the line kept or written anew, the call kept in its
  file, moved to the other one or to a new one. Each ran four times, with the method shown for both calls, for one and
  for none, with the old and the new way side by side and against what is really left. "Later" 1 is the only kind that got worse.
- More repairs than before end with "still open": when another call with a part of the same fault is written anew in the same
  commit, or when only one of two calls shows its method. That is the careful side, and the page says it.
- I switched off eight conditions. Six were noticed, the other two are "Later" 2 and 3.
- Tests that pass at the head: 161 with "rescan" in the name and 144 with "earlier" or "retest".
- On GitHub format, clippy, the check for personal paths and the list of ignored tests are green. The tests of the changed crates were still
  running.
- Not run: a real model, the desktop app and the whole test suite.
