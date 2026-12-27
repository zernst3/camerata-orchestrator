# Cloud review (client package)

Head: 1494cda05056dcdb592ed618f15b7ce82a1054d1

VERDICT: APPROVE

Third look: only what changed since d50379285. Both must-fixes of the second look are closed. I found no
new must-fix. Three small points stand under "Later" and don't hold the package up.

## 1. A step from high to critical (`last_raise`)

**The example of the second look** is asked about now, through the real routes: two high rows decided as a
group, one moved to a rule with a minimum of critical. The row is held and the package is refused with
"Its severity was raised after it was decided with its group". A next inspection that finds the row
critical gives the same answer.

**Random inspections:** 40,000 made-up histories with up to 11 steps each (edits of the rule and of the
kind, edits taken back, rulings made, changed and withdrawn). In a third of them two steps share one
second. For every row that ends critical or high I asked, at each moment, whether a group decision made
then counts, and compared that with the severity the table showed at that moment.

| | |
|---|---|
| Rows looked at | 260,809 |
| Rows with a mark | 22,027 |
| Rows with a step from high to critical | 5,419, of which 103 twice or more |
| Of these, rows back at high at the end | 1,709 |
| Rows not shown at some moment | 109 |
| A decision made at a lower severity, or while the row was not shown, that still counts | 0 |
| A decision asked for again although the row was never less severe since | 0 |

**The exception (`was > shown`) holds.** It can't let a wrong decision through: if the row was less severe
than it is now at any moment, then the step that brought it to today's severity is a later one, and that
step has `was > shown` and is marked. Tried through the routes: high, decided, critical, high: released
with the decision. Critical once more after that: held.

**A severity set by hand** while the rule becomes critical, the group decided, then the hand's severity
taken back: held, "no reviewer decision is recorded for it".

## 2. The names of the dependency files

- Both examples of the second look are released now, with and without an advisory in the file.
- Six more names (a comma, a space, a path longer than a line of the PDF, a folder inside such a folder,
  `problem 3` and `(problem 3)` alone) as a checked file, in the two notes, as a skipped file and as a
  row: all released.
- **A note excuses no word of ours that I could find.** With `non_github/a/package-lock.json` checked or
  in a note, a text with `non_github/orders` is still refused. With `(problem 3)/package-lock.json`, a
  text "in the schema (problem 3)" still loses the number. A path with a comma comes back in pieces, but
  a piece that is only the word counts where a place is printed and nowhere else.

## 3. `is_whole`

A name still counts with a line number, a bracket, a dot, a comma or a line break after it, and at the end
of the text. It stops counting only when a letter, a digit or an underscore follows. Rows at lines 4 and
44 of every name above were released with the real PDF.

A name also still counts when a dot, a hyphen or a slash and more follow, so `non_github/a` excuses
`non_github/a-b`. That needs a client's file with that very name and is harmless.

## Later

1. **A third note names files too.** The note about a requirements file that names a file outside the
   repository (`outside_includes::sentence`) ends with a list, and `files_named_in` doesn't read it. With
   only that note naming `non_github/yarn.lock` or `homework (problem 3) solution/yarn.lock`, the package is
   refused. A file of the usual name is listed as checked as well, so this can only be met by a file that
   another one includes. I set the note by hand and ran no real dependency check.
2. **The files that could not be copied for the code tools**, which the author lists as open: tried now,
   and the same two names are refused there. The names could be read from that note in the same way.
3. **"Which always ends the note"** in the comment of `files_named_in` isn't so: the requirements sentence
   is added after it. My three examples with both sentences were released, so only the comment is wrong
   today. A list that ends at its own full stop would be safer.

## What I ran

- `package_same_as_table_e2e`: 14 passed. `package_says_what_was_decided_e2e`: 9 passed.
- 195 library tests about raises, bounds, names, notes, text style and needed decisions: 191 passed. The
  4 that failed are about session files that can't be deleted or read and have nothing to do with this
  change. They fail in this container on 09523b49f too.
- Not run: the whole library, the other integration tests and the click-throughs. The author's numbers
  for these are taken from the commit and not checked.
