Cloud review (Depends on a check 2b)
Head: a3a7668f71c4d1c2b7b808630349d816357e5269
VERDICT: APPROVE

Reviewed: the whole difference to `44c29087d` and the three must-fixes of `depends-on-a-check-4.md`. All three are repaired, each
with a test that can fail, and I found no new fault. The gate holds a row with an open or half-saved check in every case I tried.

## The must-fixes

1. **Two different questions with the same words no longer block the package.** The gate counts whole checks instead of
   their sentences. I tried other answers, another way to check, another severity, blanks, one text that starts like the other and marks
   for code in the question. Only the row without a decision still blocks.
2. **An undo that stops halfway is seen.** The undo writes down that it has begun before it changes anything. Whichever of its writes
   fails, for a check and for an answer, the row stays held, says so and offers "Undo the rest". That gives the
   right severity and the right state. It also holds after a new inspection of the same code.
3. **Undo of many rows is fast.** 1,000 rows take 0.9 seconds and no longer 21, 4,000 take 13, in a debug build.

## Later

1. When an answer is half undone and the code of the row then changes, the new inspection still offers that answer to "use again".
   Nothing is decided by it, a person has to press it. An answer that somebody was taking back should not be offered.
2. The time to answer or to undo still grows faster than the number of rows (1,000 rows: 0.8 and 0.9 seconds, 4,000: 10 and 13). A question for
   that many rows at once is unlikely.

The question about `disposition_label` in the files for tools stands on the design page under "For the owner". I leave it there.

## How I checked

- Read the whole difference.
- **Server:** all 10,879 tests, my own aside. 42 failed at first, because this machine runs as root, sets options for git
  and had little room on its disk. Repeated as an ordinary user without those options, all pass but one. That one
  (`the_session_runs_in_isolation_with_the_room_as_its_folder`) asks that the repository does not lie under `/tmp`, which it does here.
- **App:** all tests of `camerata-ui` (2,438), `camerata-ui-core` (1,521) and `camerata-api-types` pass. Clippy is clean.
- **Click-throughs:** the author's five and ten of my own pass: a refused save, a lost answer, a double click, half an answer while going
  to another row, an answer given in another window, a refused undo, two groups after each other and the export.
- **Probes of my own** on the server for the three must-fixes, as said above.

Not run: macOS, a release build and the reference pictures.
