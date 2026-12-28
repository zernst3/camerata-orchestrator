Cloud review (the eight client package fixes, third look)

Head: 7db40d19b0491ced1d051bfb7ef6c1a482d9ab24

VERDICT: APPROVE

The last must-fix is closed. Compared with db83d85f98 only `who_can_use.rs`, one test sentence and the design page changed. No client sentence changed in this round.

All rows in my tests are made up, except the texts of the sample inspection in the repository.

## The last must-fix: "nobody has to sign in" (closed)

The repair is the one proposed: the name of a caller counts only when "can", "could", "lets" or "allows" follows in the same clause, "without a login" only when one of them stands before it, and a public address or key says nothing.

- **The 28 texts of the second look**, through the real export: 13 of the 14 wrong ones say nothing now, and so do the two on signed-in users. The one left is the status page, which the second look had accepted. The two texts of the sample inspection keep the statement.
- **36 new texts:** plain statements such as "Anyone on the internet can read each invoice", "Each invoice can be read without authentication" and "The webhook has no authentication" still count. The wrong ones among them are of the accepted kind or far-fetched, see Later 1 and 2.
- **The author's test** holds every sentence of my table and four more forms.

## Nothing else moved

- 400 packages of the author's random test, 200 of mine and 200 random sets of advisories with new seeds: none refused. A reviewer's decision never stops a package.
- The three must-fixes closed in the second look are untouched.
- No text asks for consent.

## Client sentences that differ from the approved ones

The same as in the second look. 37 and 38 are the owner's own change. **25, 30 and 31 still need the owner's yes.**

| Nr | Approved | Now |
|---|---|---|
| 25, no critical fix is First | The code has critical problems: 1 critical task is open and should be done before anything else. | The code has critical problems: 1 critical task is open. |
| 30, only medium or low questions wait | This inspection left no work to do. | No critical or high severity problem is open. 2 smaller problems still wait for a decision. |
| 31, both | As the code reads, nobody has to sign in to use 2 of the critical and high severity problems and any signed-in user can use 3 more beyond their own account. | As the code reads, 2 of the critical and high severity problems can be used without signing in, and 3 more by any signed-in user, beyond their own account. |
| 31, nobody signs in | As the code reads, nobody has to sign in to use 2 of the critical and high severity problems. | As the code reads, 2 of the critical and high severity problems can be used without signing in. |
| 31, signed-in users | As the code reads, any signed-in user can use 3 of the critical and high severity problems beyond their own account. | As the code reads, 3 of the critical and high severity problems can be used by any signed-in user, beyond their own account. |
| 37, first page | (client) may show it to its own board, advisers and contractors and, under a confidentiality agreement, to a buyer or an investor. It names the exact places of weaknesses, so it isn't for publishing. Showing it to anybody else needs the written consent of (preparer). | (client) may share it as it sees fit. It names the exact places of weaknesses, so we suggest sharing it only with people you trust until they are fixed. It was written for (client) alone: (brand or preparer) accepts no responsibility to anybody else who relies on it. |
| 38, README | This package is confidential. The company it was made for may show it to its own board, advisers and contractors and, under a confidentiality agreement, to a buyer or an investor. It names the exact places of weaknesses, so it isn't for publishing. | You may share this package as you see fit. It names the exact places of weaknesses, so we suggest sharing it only with people you trust until they are fixed. It was written for (client) alone: (brand or preparer) accepts no responsibility to anybody else who relies on it. |

The design page shows the new form of 31 with both numbers in the table headed as approved. I only know the older form, so that one needs a look too.

Not new sentences, but sentences that now stand in fewer places: 14, 20, 24 and 31. The design page names them.

## Later

None of these holds the package back.

1. **The accepted kind has more members than the design page names.** "Anonymous users can sign up. A viewer can edit the invoice." and "Anyone on the internet can open the sign-in page. A viewer can edit the invoice." still give "nobody has to sign in", as the status page does. A harmless ability stands beside the real problem, and words can't tell them apart. The same goes for "There is no authentication in the test helper. A viewer can edit the invoice." The field the review fills in is the real cure.
2. **An ability of somebody else in the same clause:** "An unauthenticated caller gets an error that a member can read" counts as open to anyone. Ending a clause at "that", "which", "who" and "where" would close it. I found no such text in the sample inspection.
3. **"Another user's" counts without an ability:** "The total is wrong for another user's order" gives "any signed-in user, beyond their own account". I left this out of the second look. In a row about security such a text nearly always is about access to the data of others, so it can stay.
4. **True statements are lost:** "The endpoint allows an anonymous caller to delete an order", "The endpoint lets any signed-in user delete an order" and "An unauthenticated attacker is able to read each invoice" say nothing, because the word for the ability stands before the name or isn't in the list. Too little is the safe side. "lets" and "allows" right before the name could count one day.
5. **Still open from the second look**, all in the design page under "Open choices": critical tasks of which only some are First, the title "Who may see this package", a preparer with a comma in the name, the two leftovers of cut advice and the task that depends on the order of the rows. The first one deserves the owner's look together with 25, because it is the first sentence of page 2.

## What I ran, and what not

- The tests of the gate and the export: 1,726 pass. One fails here because I run as root, and it does so on the base too. The tests of the workbook, the review tree, the dependency groups and the client package: 525 pass.
- GitHub: clippy, format and the two small gates are green for this head. The light set still ran when I wrote this (it takes about 85 minutes). It was green for the head before, and the tests above cover the one file of code that changed. It has to be green before the join goes on to a merge.
- Not run: the whole test suite, the PDF as pictures, the app's click-throughs, the full-size rehearsals and anything with a model. The whole suite should run once before the merge.
