Cloud review (the eight client package fixes, second look)

Head: db83d85f98c09fe73c242010e3b3ef0c87f38232

VERDICT: CHANGES

One must-fix: the first one is closed only in part. The other three are closed, the new text on sharing is right and no check stopped an honest package any more.

Compared with b737896226. All rows in my tests are made up, except the texts of the sample inspection in the repository.

## Must-fix

### 1. Page 2 still says "without signing in" where the text says something else

`crates/server/src/report_export/who_can_use.rs:37` (`ANYONE_WORDS`) and `:67` (`SIGNED_IN_WORDS`).

All sentences of the first review now say nothing, which is right. But the new code asks only whether a sentence denies something. It does not ask whether the caller it names can do anything. I gave 26 new texts of a critical problem to the real export. 16 of them print that nobody has to sign in, and 14 of those are wrong. Some of them:

| The row says | The three things say |
|---|---|
| An unauthenticated caller receives an error, while a member can change the plan. | nobody has to sign in |
| Anonymous users are sent to the sign-in page, and any role can delete the team there. | nobody has to sign in |
| Unauthenticated callers get an empty list. A viewer can edit the invoice. | nobody has to sign in |
| The page uses the public anon key and builds the query from the input. | nobody has to sign in |
| The sign-in page is publicly accessible. The admin page trusts the role in the body. | nobody has to sign in |
| The storage bucket was publicly accessible before the last migration. | nobody has to sign in |
| In development the server starts without authentication. | nobody has to sign in |
| Any authenticated user gets a 404 here. | any signed-in user, beyond their own account |
| Any signed-in user can change their own name twice. | any signed-in user, beyond their own account |

The first three are ordinary sentences for a missing check of a role. The first one says the same as "gets a 401", in other words. A longer list of refusals would only wait for the next word, so the repair asks for the ability instead.

**Smallest repair, tried out here:**

- **Out of the list:** "public anon key", "publicly accessible" and "publicly reachable". They speak of an address or a key and not of the problem.
- **Names of a caller** ("anonymous user", "unauthenticated" and the like) count only when "can", "could", "lets" or "allows" follows in the same clause. A clause ends at a comma, a semicolon, a colon, "and", "but" or "while".
- **"Without a login" and the like** count only when one of those words stands before them in the same clause.
- **"Any signed-in user" and the like** count under the same condition as the names, and never in a sentence with "their own".
- The rest stays as it is: "callable by anyone", "anyone can call", "no authentication", the check for a denial and the narrower one of two.

With it 13 of those 14 texts say nothing, and so do the two about signed-in users. The two texts of the sample inspection that name such a caller still say it. All other tests of the package fixes, the order, page 2 and the sample inspection pass. One sentence of the author's own test has to change: "The total is changed without a login" to "can be changed".

One text stays wrong with it: "The status page can be opened without a login. The job runs with the rights of the server." Words alone can't tell which of two things a sentence is about. That needs the field the design page speaks of, so it is no part of this round.

Please add the sentences of the table to `a_text_that_denies_it_says_nothing_of_who_can_use_the_problem`.

## The other must-fixes

- **2, the name of an upgrade: closed.** Each case of the first review gives one version in the name and in "What to do": either advisory ruled out, ignored or confirmed, names given by a reviewer and an old saved name. 300 random sets of advisories with rulings, moved rows and old names: none refused.
- **3, two problems on one line: closed.** 400 packages of the author's random test and 300 of mine: none refused. In mine the three things and the fix plan did not depend on the order of the rows.
- **4, the shortened advice: closed.** I ran every text of the rule library again for five stacks and read each sentence that goes for TypeScript and for Python. The warning on the secret key stays, the Supabase line stays and what goes speaks only of something unused. Django and SQLAlchemy keep their advice when only the row names them.

**A reviewer's decision is never refused:** true in all 1,000 packages above, for conventions in every decision and for every severity. The older check on a waiver comment in the same line is repaired as well. What the gate still stops is an unsure, critical or high problem nobody decided, and an inspection that did not run to its end. Both are right.

## The points from "Later"

Closed: 1 (critical and set to Later), 2 (tests of the order, I took the class and the last tie-break out and the new test fails each time), 3 (generics and tags), 4 ("no work to do"), 5 (neighbours, 28 pairs over the whole library and each fits), 6 (leftovers, see below), 7 (waiver) and 8.

## Sharing

The first page, the README and the help say that the client may share the package as it sees fit, and only who may rely on it is limited. No text asks for consent any more. I searched all code, the user guide and the finished package. The gate holds the README to the first page and reads no name.

## Client sentences that differ from the approved ones

The author lists the same ones in the design page. 37 and 38 are the owner's change. The others still need a yes.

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

The healthy lines keep their words and name other rules, because the table of matters is new.

## Later

1. **Some critical tasks First and some Later:** the first sentence then still says of all of them that they "should be done before anything else" (`report_export.rs`, `critical_first` asks for one). "3 critical tasks are open. Start with the ones marked First." is always true.
2. **"Who may see this package"** is the title over the new text in the README. "Sharing this package" fits it better.
3. **A preparer with a comma in the name** ("A. Reviewer, Example Ltd") reads badly in "alone: A. Reviewer, Example Ltd accepts no responsibility". "The author of this package, (name), accepts" helps.
4. **True statements are lost:** "The handler has no check, so an anonymous caller can delete every order" says nothing, because of the "no". The author names this openly and it is the safe side. "No check" and "does not check" could be let through one day.
5. **Two leftovers of cut advice:** "change only those: marshmallow." in Python without Django, and "wait for all of them: in Ruby (in Rails wrapped in ...)" in a Rails app.
6. **A task can depend on the order of the rows** when one group mixes rules and none of its rows leads: 1 of 300 random packages. The first row of the report then names the group (`xlsx_export/subgroups.rs:544`). I saw it only for a report that never went through the grouping. This is older than the eight fixes.

## What I ran, and what not

- The tests of the gate, the export, the workbook, the review tree and the dependency groups: 2,217 pass. One fails here because I run as root, and it does so on the base too.
- The recorded sources of `framework_citations`: only the row of a source moved, in 321 entries. No source came or went.
- GitHub's light set, clippy and format are green for dd8ccd3e0. The head adds only the design page.
- Not run: the whole test suite, the PDF as pictures, the app's click-throughs, the full-size rehearsals and anything with a model.
