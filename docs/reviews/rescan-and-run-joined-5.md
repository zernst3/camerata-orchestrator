Cloud review (rescan and run joined)
Head: ba25eb70b1e460bbfd2604382643675c9ecc5b4c
VERDICT: CHANGES

**The four must-fixes of the last review are closed in their scenarios, and I found nothing that was right before and is wrong now. One must-fix is left.** A finding can go and its unit can say "gone", although the rescan could not compare the call that it is about. It takes an ordinary refactoring, a second call of the same address and a change in the server's file. I ran a fix for it. It is one more condition and leaves the design as it is.

Read: `ec4762697..ba25eb70b`, two commits. The second one changes no file, so the tree is the one of `42063f759`. Paths are in `crates/server/src/`. The examples are runs of mine with made-up code and a scripted reviewer. No model was run.

## The three questions

1. **Are the four must-fixes closed?** Yes, each in its scenario. The cause of number 4 is still there for a second call that has no row of its own. That is the must-fix below.
2. **Did the repairs break something?** No. Of the 20 stories of the last review only the four that were wrong end in another way, and now they are right. 566 server tests pass.
3. **Does a difference only go when the rescan can tell?** In all my stories but those of the must-fix.

## Must fix

### 1. Another call of the same address settles a finding whose own call was not compared (`app_server/earlier.rs:133` and `223`, `has_settled`, with `app_server/earlier/place.rs:189`, `call`)

**Scenario.** The server doesn't send `due`. `src/api.ts` reads it, and `src/ids.ts` calls the same address without reading it:

```ts
// src/api.ts, line 2: the finding
export const late = () => api.get("/api/orders/late").then(({ id, due }) => [id, due]);
// src/ids.ts, line 1: fits
export const ids = () => api.get("/api/orders/late").then(({ id }) => [id]);
```

A commit moves the first call to `src/late.ts` and lets it give the whole answer on: `export const late = () => api.get("/api/orders/late");`. It also adds a line to `src/ids.ts` and a comment to `src/server.js`. Nothing is mended.

| | |
|---|---|
| Report of the rescan | **No row and no question** |
| The unit of the finding | **"gone"** |
| What the lists say of the call in `src/late.ts` | Its names are not shown, so they were not compared |

The other call doesn't need a file of its own. When both stand in `src/api.ts` and only the first one moves, the result is the same.

**It goes the same way when the address isn't shown any more**, as `api.get(address(id))`. I ran this for a call that stays in its file, with the other call in the same file, in another one or in a new one. I also ran it for a call that moves to a new file.

**What should happen.** When no other call has the address, the same rewrite keeps the question and the unit says "not rechecked". When the server's file isn't in the commit, the question stays too. So only the second call makes the finding go. A full inspection of the new code has no row either, because it can't see the names. That means nobody knows, and not that it is mended.

**Cause.** `call` takes the first call that the lists show with this address: the one in the own file, else the first one by file name. Here that is the call that reads only `id`. `has_settled` then looks only at the calls in that file. They were compared and they fit, so the row goes. Nobody asks whether the row is about another call with this address that was left open.

**Fix.** Settle a row only when the rescan can tell that it was its call that was compared. One of these two has to hold:

- The call still stands in its file on the line that the row quotes, and that line shows the address.
- Every call in the lists that has the method and the address of the row is settled, also in the other files. No call can be the one without showing it (`can_be` and not `is`). And when the call has left its file, the lists of all changed files are whole.

In any other case the question stays where `places` put it, also when that is one too many. I ran this as a condition in `add`. All six stories in which the finding went keep their question. When the server is mended and the call stays or moves, the row still goes. One question more than needed is left: the name is mended in the call while another changed file has a call whose address isn't shown. That is the choice that the design file makes already.

**For the test:** the story above, the one with both calls in `src/api.ts` and one with `api.get(address(id))`. As a counter-check, the server is mended, the line of the call stays and a new file has a call that gives the whole answer on: no question. The scripted reviewer needs a way to list a call whose names are not all shown (`"all": false`).

## What is right now

- **Must-fix 1 of the last review:** a unit no longer says "gone" when its call moves into a file that had a row of the same problem. When the call is taken out, it still does.
- **Must-fix 2:** each place of a problem keeps a line of its own: two calls in one file, two files that become one and three files that become one.
- **Must-fix 3:** a page that takes the name out of an object keeps its question. I tried 17 further forms, and 13 of them are recognized. The other four are under "Later".
- **Must-fix 4:** when the second call has a row of its own, the question stays at the call whose address isn't shown.
- **Two calls that become one helper** keep their questions, also when the helper hides the address.

## Later

None of these loses a problem without a word.

- **A question can point to a call that doesn't have the problem.** In the story above, without a change in the server's file, the question stands at `src/ids.ts`, line 2, and not in `src/late.ts`. It is the same when the line in the new file still reads `due` (`place.rs:257`, the file name decides). A call that reads the names of the row should come first.
- **Four forms of taking a name out are not recognized** (`reads.rs:38` and `43`): `const { due }: Order = order`, `const [{ due }] = orders` and a comment in front of the name, on its line or at the end of the line before. When another changed file has `.due`, the question goes there. It stays in the report.
- **A unit can say "gone" when its call takes the place of another one** (`remediation.rs:1055`). The call of `src/api.ts` goes into `src/other.ts` and is written anew on the way. The same commit takes out the call that stood there. The count is the same as before, so the unit of `src/api.ts` says "gone". The report still asks about the call in `src/other.ts`, and the unit of that row says "not rechecked".
- **A unit says "gone" when the rescan finds the difference itself on a line that was written anew.** The call moves to a new file and the server's file changes too. Then the rescan has a new row there. The report is right. The unit compares the line, as it does for every rule.
- **A row about several calls** when all of them are gone in one commit: as in the last review, and in your design file.

## How this was checked

- **45 stories** through a full inspection, a commit, a rescan and a full inspection again: the 20 of the last review and 25 new ones. Each row had a unit of its own, and one unit had all rows.
- **Checks of `places`** with lists written by hand, for the forms of a name and for calls whose address isn't shown.
- **Server tests:** 566 passed and none failed on this head (rescan, app and server, units, stop and resume, cockpit, comparison and cache).
- **The same with the trial fix:** 515 passed and none failed (rescan, app and server, units and cache). The 20 stories of the last review end the same with it, apart from the order of two rows.
- **Not run:** a real model, the desktop app and the whole test suite.
