# Eight fixes in the client package

Status 2026-12-29: built, tested, reviewed and joined with the rescan work (part 11). The owner approved the sentences of part 3 and on 2026-12-28 the seven sentences under "Changed after the review". No client sentence waits for a yes.

**In short:** two independent reviewers read the package of a made-up test app as a founder would. The findings convinced them, the package read like a draft. This page says what changed, how it works, which sentences are new and what stays open. No rule, severity or prompt changed and no model call was added.

The tests are in `crates/server/src/release_gate/package_fixes_tests/`, one file for each point. "The gate" below is the release gate, the check that counts everything again from the finished files before a package may leave.

## 1. How each point works

### Point 1: an open question is no task until somebody decides it

Rows of `AI-OPEN-QUESTION` share a rule id and nothing else, and the merge read a shared rule id as a shared cause.

- Each question is now a change of its own with a stable id. It joins no other and takes no other problem in.
- Until a reviewer decides it, it stands under "Needs a decision", is counted there and is on no fix plan, task or ticket.
- Once confirmed it is one fix and one ticket, with its own headline and its own text. When no fix text exists, the ticket says so and points to the explanation.
- Every question stays on All problems and in the files for tools, with the same severity and decision.

### Point 2: one estimate for each fix

**A fix with several places has one estimate, not one for each place.** A fix is one shared change: its places have one cause and are closed together. Doing it at the second place costs little once the change is known, so the hours times the places would be far too much. "Per place" left the reader to do that sum.

- The estimate is the size most problems of the fix have. A fix that closes several rules takes the largest of theirs. The code is `report_export/estimate.rs`.
- The same words stand on the three things, the most serious problems, the fix plan, the tasks, the ticket, the csv and the json.
- A task of several fixes adds up their estimates, each once.
- Two totals stand after the three things and on Start here: all critical work and everything marked First. Fixes without an estimate are in no total and are named beside it (the first five, then a count).

### Point 3: no unfinished texts

- **Order.** "What to do" holds the fix written for this code when there is one. "General advice" holds the rule's own text. When nothing was written for this code, the general text is "What to do" and the other column says so. No cell is empty.
- **Only what the repository uses.** `report_export/fix_fit.rs` leaves out the advice for languages and frameworks that are not in use: the item of a list, the part in brackets, and a whole sentence only when each part of it is about such a name. A sentence that says something else too stays as it is, because a foreign example too many does less harm than a warning too few. In use is what the engine detected and what the row itself names, in its text, its code or its path. A repository nothing was detected for keeps the whole text. A name the table does not know is never a reason to leave something out.
- **No filler.** `report_export/placeholders.rs` turns a gap into a plain phrase ("the affected table", "the privileged action"). Inside a command or a URL a gap becomes a name to replace ("your_table"), because a phrase would break the command, and a sentence at the end says so. Only the tokens the library uses are gaps, and never right after a letter: `<ul>` and `Promise<string>` stay as they are.
- **Text files.** A text such as a note gets the advice to remove the value, not to "read it from there".
- **The check.** The gate names a gap that is left, with its file and place. It is a warning and never stops an export: the app lists the text and the user edits or accepts it there, as for words that sound like a certificate.

The rule texts are frozen, so gaps in them are solved when a text is printed. Part 5 lists those rules.

### Point 4: one order

`report_export/urgency.rs` works out one order from facts on the rows, by fixed code. The three things, the most serious problems, tasks, fix plan and tickets all use it. The first fact that differs decides:

1. First, Next or Later, which a reviewer can set.
2. The severity.
3. Who can use the problem: somebody who does not sign in, then any signed-in user, then not recorded, then only who has a copy of the code. This is said only where it is certain (`report_export/who_can_use.rs`): by a rule whose every problem is open to anyone, or by a phrase in a sentence that denies, refuses and conditions nothing. The name of a caller ("an unauthenticated caller", "any signed-in user") counts only when "can", "could", "lets" or "allows" follows in the same clause, and "without a login" only when one of them stands before it. A user who changes "their own" things says nothing. The first version asked only for a denial, and the second review found refusals in words no list holds ("anonymous users are sent to the sign-in page"). A text that speaks of both is about the narrower one. Everything else is not recorded, and the package then says nothing about it. The rules for the severity read the same words with their own function, which did not change.
4. Whether something else has to be true first.
5. Whether the review was unsure.
6. The number of places, then the first place, so the order never depends on how the rows arrived.

The three things are the start of the fix plan with different causes: its fixes are walked in their order, and each gives its most urgent open problem at a place that is First, whatever part of the plan that problem would be in by itself. Dependency upgrades keep a line of their own under them. Each of the three shows its reason. A secret in the code stands after an open table or an open call, because its reader needs the code first.

### Point 5: accepted only once the client confirmed it

- A row marked Ignored without the client's confirmation stays open: it is counted as open and stays in its fix, its task and its ticket. The ticket says that it waits.
- Start here says how many wait. The review screen adds the same number to its line of counts.
- This holds beside a waiver comment in the code too. The reviewer's word is newer than the waiver, and the review screen counts such a row as waiting.
- A confirmed one is accepted as before.

### Point 6: nothing that contradicts itself

- **Conventions.** The status says "Followed, with the exceptions listed on the Departures sheet" as soon as one place departs. The sentence about it names the number.
- **What is healthy.** A healthy rule stays in the list. When a rule on the same matter reported a problem, the line names it. Which rules are on the same matter is written in the table `MATTERS` in `report_export/neighbours.rs`, and a test holds it to the rule library. Shared words in two titles are no sign of it: they made neighbours of rules that have nothing to do with each other.
- **Scorecard.** A sentence under it gives both sums and the reason. The words for the rules of an area now add up.
- **Versions.** The name of an upgrade is written from the same facts as its instruction each time a package is made: from the advisories that are left after the review. A name a person gave stays as it is and is never compared.
- **The checks.** `release_gate/contradictions.rs` refuses a package in which one of the four comes back. These are errors of the engine, so the message names the sheet and the row. No check may refuse what a reviewer decided or wrote. The test `random_packages.rs` makes packages of random problems with random decisions, merges, edits, rulings and names, puts each through the whole gate and expects it to let every one go. Every build makes 40. After a change of a check run it with `CAMERATA_RANDOM_PACKAGES=500`. On the last state of this change 1,000 packages ran and none was refused.
- **Older checks that left the operator stuck.** The random packages showed four, and all four are repaired: a waiver comment on the line of an open problem, a waived row the reviewer merged into another, a fix the reviewer wrote on the second of two problems of one rule on a line, and a fix that begins with the words the export joins two texts with.

### Point 7: page 2

- Page 2 opens with at most three sentences on how serious it is and what is exposed, then one that says that only code was read. The numbers follow. `report_export/opening.rs` writes them from the counts of the package and the gate writes them again from its own count.
- When a reviewer wrote a summary of their own, it stands instead. Only the sentence on the code stays.
- The raw lines of the tools are at the back under "How this was done and its limits", without backticks. Page 2 says how many there are.
- The review budget is on Start here only. Pictures and fonts are counted in the PDF and listed one by one on the Not checked sheet. Other skipped files stay named in the PDF.

### Point 8: one answer on sharing

The client may share the package with anybody. What is limited is who may rely on it. The first page of the PDF, the README and the app's help take their text from one place, `Sharing` in `crates/api-types/src/package_paths.rs`. The gate refuses a package in which the first page and the README differ. It holds the one to the other word for word and reads no name in them, so no name of a client or a brand can make it refuse.

## 2. Another language or framework

- **The advice.** One line in `NAMES` in `fix_fit.rs`: the name as the rules write it and the label the engine detects.
- **Detection.** The engine has to know the framework already. If it does not, the line names the language instead.
- **Who can use a problem.** A rule whose every problem is open without signing in gets one line in `OPEN_TO_ANYONE` in `who_can_use.rs`. Without it the text of the row decides. A rule that also reports problems of signed-in users does not belong there.
- **Gaps in the texts of a new rule.** One line in `PHRASES` in `placeholders.rs` when the token is new. A test over the whole library fails until it is there.
- **Healthy lines.** One entry in `MATTERS` in `neighbours.rs` when a new rule is on one matter with another.

The estimate, the counts, the order and the page 2 text know no language.

## 3. The sentences a client reads

The owner approved these on December 28, 2026, with one change: 37 and 38 below are the owner's own text. "New" means that nothing stood there. Names, numbers and places are examples. What the repairs of the review changed after that is in the next part and waits for the owner.

| Nr | Where | Before | After | Why |
|---|---|---|---|---|
| 1 | Ticket and fix plan, no fix written | (empty) | No fix was written for this place in this inspection. Start from the explanation of the problem on the All problems sheet. | An empty cell looks like a fault |
| 2 | Every estimate | 1 to 2 days (about 8 to 16 hours) per place | 1 to 2 days (about 8 to 16 hours) | One estimate for each fix |
| 3 | An estimate that is missing | not estimated this run | not yet estimated | The reader knows no "run" |
| 4 | After the three things, Start here | New | All critical work: roughly 20 to 40 hours for 4 fixes. Not in this total, because it has no estimate yet: Rotate the key. | The total, with what it leaves out |
| 5 | The same place | New | Everything marked First: roughly 40 to 80 hours for 9 fixes. | The same |
| 6 | Ticket of several fixes | 18 to 36 hours in total for 3 places in 2 Fixes | 12 to 24 hours in total for 2 Fixes | Places no longer multiply |
| 7 | Column of the workbook | Estimated hours | Estimated hours of the fix | It is the fix, not the place |
| 8 | Glossary, that column | The range of hours the effort stands for, for one place. | The range of hours for the whole fix, however many places it has. It is the same at every place of the fix, so count it once. | The same |
| 9 | Glossary, Effort | A rough size of the change for one place: low, medium or high. | A rough size of the change: low, medium or high. On All problems it is the size at this place, on the Fix plan the size of the whole fix. | The same |
| 10 | Column of the workbook, line of the ticket | Example from your code | General advice | The fix for this code comes first |
| 11 | Glossary, that column | A fix written for the code at one place in your repo. | What the rule advises for any code, cut to the languages and frameworks we found in your repo. It stands behind the fix written for your code. | The same |
| 12 | General advice, nothing beside it | (empty) | None beside What to do. | No empty cell |
| 13 | General advice, no fix for this code | (empty) | What to do holds the general advice: no fix was written for this code. | No empty cell |
| 14 | Each of the three things | New | Why it stands here: its severity is critical and, as the code reads, nobody has to sign in to use it. | The order explains itself |
| 15 | Under the three things | New | The Fix plan also puts 2 dependency upgrades this early. Dependencies lists them. | The order leaves nothing out silently |
| 16 | Ticket | New | Needs client confirmation: the reviewer proposes to accept this risk in 1 of 3 problems. Until you confirm that, the work stays open. | An unconfirmed risk is open |
| 16a | PDF, before the most serious problems, and Start here | New | Needs client confirmation: 1 problem. The reviewer proposes to accept the risk. Until the client confirms that, it stays open: it counts as open and stays in its fix and its ticket. | The same |
| 17 | Glossary, Needs client confirmation | New | The reviewer proposes to accept the risk, and you have not confirmed that yet. Until you do, the problem is open: it counts as open and stays in its fix and its ticket. How many there are is on Start here. | The same |
| 18 | Conventions, status | Followed consistently, no exceptions found | Followed, with the exceptions listed on the Departures sheet | Only where a place departs |
| 19 | Conventions, sentence | (nothing on the exception) | 1 place departs from it and is listed on the Departures sheet. | The same |
| 20 | What is healthy | New | A related rule did report a problem: Webhook events that arrive twice are handled once (its rule id). | Praise and fault stand together |
| 21 | Under the scorecard | A problem can be in more than one area. | The areas add up to 76 and the total is 75, because a problem in several areas counts once in the total. | Both sums and the reason |
| 22 | Scorecard, column | Rules clean | Rules of the area | The cell holds more than the clean ones |
| 23 | Scorecard, rules of an area | 8 checked, 4 clean, 6 with nothing to check | 14 rules: 4 clean, 4 with something reported, 6 with nothing to check | It adds up |
| 24 | Upgrade, What to do | Upgrade lodash to 4.17.21. | Upgrade lodash@4.17.0 to >= 4.18.0. This upgrade closes 2 advisories. | One version from one field |
| 25 | Page 2, first words | The engine analyzed 145 files and found 328 problems. | The code has critical problems: 5 critical tasks are open and should be done before anything else. | How serious it is comes first |
| 26 | The same, only a question is critical | New | The code may have a critical problem: 1 critical problem still waits for a decision, so please settle that first. | Never harmless |
| 27 | The same, nothing critical | New | No critical problem is open, but the code has serious ones: 3 high severity tasks are open and should be done soon. | The same |
| 28 | The same, only a high question | New | No critical problem is open, but the code may have a serious one: 1 high severity problem still waits for a decision. | The same |
| 29 | The same, medium and low only | New | No critical or high severity problem is open. The work that is left is of medium and low severity. | The same |
| 30 | The same, nothing to do | New | This inspection left no work to do. | The same |
| 31 | Page 2, what is exposed | New | As the code reads, 2 of the critical and high severity problems can be used without signing in, and 3 more by any signed-in user, beyond their own account. | What is exposed and to whom |
| 32 | Page 2, secrets | New | There is 1 place with a password, a key or another secret in the code, open to whoever has a copy of it. | The same |
| 33 | Page 2, last of the first words | New | This inspection read the code and did not test the live app, so it is unknown whether anybody has used any of this. | The honest limit |
| 34 | Page 2, instead of the tool lines | The raw lines of the tools | Some of the checks were not done in full, so there may be problems this report does not show. The 4 notes on this are under "How this was done and its limits" at the back. | A founder cannot read rule names of a tool |
| 35 | PDF, review budget | The sentence on the review budget | (left out; it stays on Start here) | It says nothing to the reader |
| 36 | PDF, skipped files | Every picture and font by name | (a count; the names are on Not checked) | The same |
| 37 | First page | Please do not forward it outside Example Client without the written consent of A. Reviewer. | Example Client may share it as it sees fit. It names the exact places of weaknesses, so we suggest sharing it only with people you trust until they are fixed. It was written for Example Client alone: Cantus Works accepts no responsibility to anybody else who relies on it. | One answer on sharing |
| 38 | README | New | You may share this package as you see fit. It names the exact places of weaknesses, so we suggest sharing it only with people you trust until they are fixed. It was written for Example Client alone: Cantus Works accepts no responsibility to anybody else who relies on it. | The same |
| 39 | README and the app's help | The PDF is written for a board, a buyer or a decision maker. | The PDF is written for the people who decide about the fixes. | The old line read as leave to send it anywhere |
| 40 | README, tickets | For one fix the estimate for one place, for several the estimate times the places | It is for the whole ticket: a fix is one change with one estimate, however many places it has. A ticket of several fixes adds their estimates up. | Point 2 |

"Cantus Works" stands for the brand, or for the preparer when there is no brand. Without a name for the client the text says "The company it was made for".

Texts in the app changed too. The operator reads them, the client does not:

| Where | Before | After |
|---|---|---|
| Window with the texts to look at | Texts that sound like a certificate | Texts to look at before you export |
| Warning under the export button | 2 texts hold a word that could make the client's files sound like a certificate. | 2 texts need a look: a word that sounds like a certificate or a gap that was never filled in. |
| Review screen, line of counts | (nothing) | 2 of the ignored open until the client confirms |
| Help of the export | The package is confidential. The company it was made for may show it to its own board, advisers and contractors and, under a confidentiality agreement, to a buyer or an investor. It names the exact places of weaknesses, so it isn't for publishing. | The client may share the package as it sees fit. The package names the exact places of weaknesses, so it suggests sharing it only with people the client trusts until they are fixed. It was written for the client alone: the brand, or else the preparer, accepts no responsibility to anybody else who relies on it. |

### Changed after the review

These sentences changed after the owner had approved the table. **The owner approved all seven on 2026-12-28.**

| Nr | Where | Before | After | Why |
|---|---|---|---|---|
| 23 | Scorecard, rules of an area, a rule with nothing to report that is not counted as clean | 6 rules: 4 clean, 2 with something reported | 6 rules: 4 clean, 1 with something reported, 1 not counted as clean | Rules checked says "Nothing to report, not counted as clean" of the same rule. Found when the rescan work was joined, see part 11 |
| 25 | Page 2, first words, no critical fix is First in the plan | The code has critical problems: 1 critical task is open and should be done before anything else. | The code has critical problems: 1 critical task is open. | The reviewer set it to Next or Later, so the plan says otherwise |
| 25 | Page 2, first words, only some critical tasks are First | The code has critical problems: 3 critical tasks are open and should be done before anything else. | 3 critical tasks are open. Start with the ones marked First. | It said of all of them what holds for some |
| 30 | Page 2, first words, only medium or low questions wait | This inspection left no work to do. | No critical or high severity problem is open. 2 smaller problems still wait for a decision. | Something is still open |
| 31 | Page 2, what is exposed, nothing for signed-in users | As the code reads, nobody has to sign in to use 2 of the critical and high severity problems. | As the code reads, 2 of the critical and high severity problems can be used without signing in. | The form of the approved sentence with one number |
| 31 | The same, only for signed-in users | As the code reads, any signed-in user can use 3 of the critical and high severity problems beyond their own account. | As the code reads, 3 of the critical and high severity problems can be used by any signed-in user, beyond their own account. | The same |
| 38 | README, title of the text on sharing | Who may see this package | Sharing this package | The text says how to share it, not who may see it |

These sentences keep their words and stand in fewer or other places:

- **14 and 31.** Who can use a problem is said only where it is certain. A text such as "An unauthenticated caller gets a 401" or "Anonymous users are sent to the sign-in page" no longer leads to "nobody has to sign in to use it".
- **20.** A healthy line names a related rule only from the table of matters.
- **24.** An upgrade is named by the advisories that are left after the review.
- **The general advice.** A sentence that only mentions another library on the way stays whole.

## 4. Open choices

| Choice | What it does now | Recommendation |
|---|---|---|
| A fix with very many places | One estimate, like any other. A shared change in 80 files costs more than its band says | Keep. A reviewer can set the effort of a fix higher. Bands by number of places need measured work first |
| Who can use a problem | Read from the rule and from fixed phrases in the row's text. A sentence that denies, refuses or sets a condition says nothing here, and neither does a caller who is not said to be able to do something, so some true statements are left out ("has no check, so anyone can call it"). One kind of text still leads to a wrong statement: "The status page can be opened without a login. The job runs with the rights of the server." Words cannot tell which of the two the problem is about | Keep: too little is better than wrong. The better way is a field the review fills in, which needs a change of a prompt |
| A question the reviewer confirmed | It keeps the rule id of the open questions | Keep, so a later inspection finds the decision again |
| Unconfirmed acceptance in an old package | A package made again counts such rows as open, so its numbers go up | Keep: the old numbers were too low |
| Healthy lines beside a fault | The line stays and names the fault | Keep. Leaving the line out would hide that the rule was clean |
| Four sentences on page 2 | The approved words for "only some are First" are two short sentences. With problems to use and a secret in the code, four sentences stand before the one on what was read, and the task said three | Keep. The owner approved the words, and all four are short |
| Only one of several critical tasks is First | Page 2 says "Start with the ones marked First." as approved, also for one | "Start with the one marked First." would read better. It is a new sentence, so it needs the owner |
| A preparer with a comma in the name | "alone: A. Reviewer, Example Ltd accepts no responsibility" reads badly | "The author of this package, (name), accepts" would help. The text is the owner's own, so it stays |
| Two leftovers of cut advice | "change only those: marshmallow." in Python without Django, and a half list for Ruby in a Rails app | Repair them in the next change of `fix_fit.rs`. Nothing wrong is said, the text only reads badly |
| A task that depends on the order of the rows | A group of mixed rules without a leading row takes its name from the first row, for an inspection that never went through the grouping | Older than this change. Give it a change of its own |
| A client's name with a backtick | The check of the text style refuses the package, as it did before this work | Leave it. No real name has one |
| A moved problem after the upgrade got another name | A problem is moved to an upgrade by its name. When a rescan raises the version, or a ruling is taken back, the problem stands beside the upgrade under the old name | Save which upgrade was meant, not only its name. It changes what a move stores, so give it a change of its own |
| A decision on a fix with problems in two repositories | The fix of one repository has an id of its own. A decision on it does not keep a group a reviewer made with problems of both | Look for the ids of each repository too |
| An upgrade with nothing of its own left | All its advisories are ruled out or moved away and only the problem of another package is in it. That problem goes back to the upgrade of its own package. When there is none, the upgrade takes the name of that package. The name the reviewer chose is gone either way | Keep. The chosen name would name an advisory that was ruled out. A reviewer can still give the group a name of their own |
| An upgrade with another package in it | The name and the instruction speak of the package the upgrade was made for. The other package counts in "closes 3 advisories" and is listed with its places, no line names it | A line on the second package would help. It is a new sentence, so it needs the owner |
| One name in two repositories, for other rules | Only the upgrades of dependencies are kept apart by repository. A group of any other rule can hold problems of several repositories, so one name is one group there | Keep. Those groups are made across repositories on purpose |
| Two upgrades of one name in one repository | Still possible when two upgrades have nothing of their own left and the package moved into both has no upgrade of its own any more. The review found it in 5 of 600 random reviews. Each has the right version and the right number of advisories, and nothing is counted twice | Join the two as well, in a change of its own |
| The name of an upgrade only the other repository has | A problem moved to it gets a group of that name in its own repository. The name can say a lower version than the instruction. The gate does not compare it, because the reviewer chose the name | Offer only the names of the problem's own repository on the review screen |
| A request of an older app | With the rulings in the request and none in the store, a moved problem can end in another group than with the same rulings from the store. The review found it in 71 of 497 cases, none refused. Nobody checked whether it was so before this work | Check that first, then decide |

## 5. Rules whose own text holds a gap

They are printed with a phrase in place of the gap. The next change of the rule texts can write them out.

- Database and Supabase: `SQL-PRIVILEGED-WRITE-AUDIT-1`, `SQL-DB-INDEX-1`, `SQL-ENUM-TEXT-CONSTRAINT-1`, `SQL-INVARIANTS-CONSTRAINTS-1`, `SQL-SOFT-DELETE-PARTIAL-INDEX-1`, `SQL-TIMESTAMPTZ-1`, `SUPABASE-AUTH-MFA-PRIVILEGED-1`, `SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1`, `SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1`, `SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1`, `SUPABASE-FUNC-SEARCH-PATH-1`, `SUPABASE-STORAGE-SIGNED-URL-1`, `SUPABASE-EXPOSURE-MATVIEW-1`, `SUPABASE-REALTIME-AUTHORIZATION-1`, `SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1`
- Other: `ARCH-APP-DATABASE-AGREE-1`, `ARCH-SERVER-AUTHZ-1`, `CICD-PIN-THIRD-PARTY-ACTIONS-1`, `PROC-STORY-DOCS-1`, `SEC-NO-END-OF-LIFE-RUNTIME-1`, `SEC-NO-KNOWN-VULNERABLE-RUNTIME-1`, `TESTING-DOC-EXAMPLES-RUN-1`

In `UI-ERROR-BOUNDARY-1` the words `<html>` and `<body>` are the names of tags and no gaps. They stay as they are.

## 6. Speed

An export of 2,000 made-up findings, a debug build, before and after side by side on the same machine:

| Run | Before | After |
|---|---|---|
| 1 | 37.0 s | 37.3 s |
| 2 | 50.6 s | 52.0 s |

The machine was busy with other work, so only the two numbers of one row can be compared. The new code costs one to three in a hundred. The test `large.rs` holds all points over 3,000 rows, and the bound of `export_speed_tests.rs` (twice the findings, at most about twice the work) still holds.

The repairs of the review cost nothing that can be measured: 38.9 s and 32.5 s before them, 33.4 s and 33.2 s with them, for the same 2,000 findings.

## 7. The PDF as pictures

The package of the small test app was made into a PDF and every changed page was looked at as a picture, pages 1, 2 and 4 again after the repairs of the review. Nothing overlapped or was cut off.

- **Page 1:** the box "Confidential" holds the owner's text on sharing.
- **Page 2:** it opens with the critical problems, who can use them and the secret in the code, then the sentence on the live app, then the numbers and one line that points to the notes at the back.
- **Page 4:** the SQL injection, the table without row level security and the committed password, in that order, each with its estimate and its reason. Since the review the table gives its severity as the only reason, because who can use it is not certain there. The two totals follow. The rules of an area in the scorecard add up.
- **Page 5:** the matrix and the most serious problems, without the review budget and with the line on what waits for the client.
- **Page 8:** the lines of the tools, without backticks.

## 8. Recorded outputs that changed

| Output | What changed |
|---|---|
| `count_surfaces/before.json` | An unconfirmed risk counts as open, and there is a new number of what waits for the client |
| `framework_citations/before.json` | Only the row a source stands on, because the order changed. No rule lost or won a source: this was compared for all 496 entries |
| `export_faults/900.txt` | The same numbers, the new places of the rows and the new words of the warning |
| `count_surfaces/before.json` after the review | In the sample inspection 3 problems instead of 4 are said to be usable without signing in, so two pairs of tasks changed places. Fuller sentences of the general advice, and four healthy lines name the related rules of the table. No other number moved |
| `export_faults/900.txt` after the review | The place of one line of the README, which moved with the new text on sharing, and the text of one message on the first paragraph |
| `framework_citations/before.json` after the review | Only the row a source stands on. Compared for all 496 entries |
| `review_wire_shape.json` | One new number for the review screen, `awaiting_client`. An older app or server that does not know it still works |
| The glossary in `docs/CLIENT_PACKAGE.md` | The sentences 8, 9, 11 and 17 |

Older tests that meant an accepted risk now confirm it by the client. The comparison of the exports before and after the list of model stages takes the changes of this page back first, so its own recording stays as it was.

## 9. Pictures of the app that change

The line of counts at the top of the review screen now ends with "4 of the ignored open until the client confirms" where the made-up data has such rows. It was looked at in both widths: at 1000 wide it runs on to a second line, nothing is cut off. No picture was approved. These 65 states change, each in both widths:

- **Tree:** `30k`, `error`, `loading`, `markers`, `narrow`, `node-decided`, `node-prompt`, `not-group-reviewed`, `place`
- **Detail:** all states
- **Engine:** `all-verdicts`, `card-pending`, `floor-binds`, `lane-off`, `loading`, `no-corrected`, `no-list-open`, `no-pending-correction`, `second-look-held`, `small-category`, `thrown-out-confirmed`, `thrown-out-held`
- **Export:** `blocked`, `blocked-many`, `clear`, `one-line-two-reasons`
- **Queue:** `30k`, `at-budget`, `detail-form-open`, `error`, `line-lowered`, `loading`, `merge-picker-empty-pool`, `over-budget`, `place`, `possible-duplicate`, `possible-false-positive`, `possible-false-positive-specific`, `rate-changed-toast`
- **Shell:** `held-count`

The window with the texts to look at and the help of the export have no picture.

## 10. What could not be run here

- **The comparison of the app's pictures.** The approved pictures come from macOS. Part 9 names what changes.
- **The full-size rehearsals** (about 200,000 lines) and the test of 30,000 places. They are off by default. The small rehearsal ran and passes.
- **A run with real model calls.** This change makes none.
- **The click-through tests of the app after the review.** They ran before it. The repairs change one text of the app, the help of the export, and no picture shows it.
- **One script test**, `test-cargo-disk-guard.sh`, fails on this Linux machine. It is about removing build folders, and this change touches no script.

## 11. Joined with the rescan work

The branch `claude/package-on-rescan` holds this work and the rescan work (`fix/rescan-and-runs`), which lands first. The approved branch `claude/package-eight-fixes` stays as it was reviewed.

**The two met in five files.** Both sides added a function to `conventions.rs`, and both stay. The rescan work gave the moves of problems a file of their own (`overlay/splits.rs`), and the question whether a person split a group off went there too. The other three hold recorded numbers.

**Three things only the two together showed:**

- **Two upgrades with one name.** The rescan work puts a problem that a reviewer moves to a printed name into the group of that name. This work names an upgrade by the advisories that are left after the rulings, which happens later. A problem moved to such a name made a second upgrade beside the first. The two are one fix now, unless a decision was made on the group itself or a text was written on it.
- **A group with the problem of another package.** The upgrade keeps the name of the package it was made for, and its instruction speaks of the same one. The gate compares the two.
- **A rule with nothing to report.** After a rescan more rules stand as "Nothing to report, not counted as clean" on the Rules checked sheet. The scorecard counted them as "with something reported". It names them on their own now, sentence 23 under "Changed after the review".

The random packages also hold rescans now: conventions counted in the earlier inspection, questions the earlier inspection asked and advisories moved to a name the review shows. They found one more package the gate refused wrongly, with a fix a reviewer began with "Flagged as".

**What the review of the joined branch changed.** All three sit where the move of a reviewer meets the new way upgrades get their names:

- **The name of an upgrade.** It comes from the advisories that are left of what the upgrade was made for. A problem of another package moved into it no longer decides the name, and an advisory that was ruled out never does. "What to do" is worked out from the same rows, so the gate compares the name with it again. Only a group an older version stored with several upgrades in it is still left out, once a person moved something there.
- **Two repositories.** The name of an upgrade does not say its repository. A move now looks in the repository of the problem only. When no upgrade there has the name, the problem gets a group of its own.
- **A text on a group.** A summary or a reason a reviewer wrote on a group keeps the group, as a decision on it does. Before, the text was in no file after the group was joined. A text that was taken back keeps nothing.

The random packages now have two repositories in half of the cases, with moves between their upgrades and texts on the groups that makes. They also check that no repository has two upgrades of one name, unless a person wrote on one. That found one more case: a problem moved into an upgrade whose own advisories were all ruled out made a second upgrade of its package. It goes back to the first now, unless a decision or a text holds the group.

The newest state of the rescan work is in too: another call of the same address settles no earlier difference, and a question of a rescan carries a note whether its place is known or a guess. The note is bookkeeping, and a test looks for it in every file of the package. No sentence a client reads is new.

**Recorded outputs.** The repairs after the review change none. Before that, in `count_surfaces` the fingerprint of the workbook changes, and the PDF data holds one number more: how many critical tasks are marked First. No count changes. In `export_faults/900.txt` four places in the workbook move by two. The number of fix texts in the tests is 40.

**What ran on the joined state.** Formatting, clippy for the whole workspace, all library tests of `camerata-server` without the one of 30,000 places, its integration tests, the tests of the other crates, of the command line and of the app, and 1,000 random packages. None of those packages was refused. One test failed, the guard that no code spells out the path of a package file: a new test did. It uses the shared name now, and the guard passes. 31 tests fail only for the root user of this machine and pass for an ordinary user.

**What did not run on it.** The click-through tests of the app, and what part 10 lists. The sentence "Start with the ones marked First." was read in the data of the PDF, not looked at in a picture.
