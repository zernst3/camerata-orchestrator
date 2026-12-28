Cloud review (the eight client package fixes)

Head: b737896226b66350e4ba239b960cfcab8bfc402c

VERDICT: CHANGES

Four must-fixes. Two of them stop an honest export, one prints a false statement on page 2 and one takes a warning out of the advice. The rest of the work holds, see "What was asked".

Line numbers are those of the head. All rows in my tests are made up.

## Must-fixes

### 1. Page 2 says "nobody has to sign in" where the text says the opposite

`crates/server/src/report_export/urgency.rs:35` (`OPEN_TO_ANYONE`) and `:93` (`says`).

I gave twelve texts of a critical problem to the real export. Ten came out wrong. This is not one rare phrase:

| The row says | Page 2 says |
|---|---|
| The admin route checks the session but not the role. An unauthenticated caller gets a 401. | nobody has to sign in |
| The route rejects unauthenticated requests, but a member can change the plan of the team. | nobody has to sign in |
| Only an administrator can reach the report, never an anonymous user. | nobody has to sign in |
| The file it writes is not publicly accessible. | nobody has to sign in |
| Nobody can do this without logging in, but any role can approve its own invoice. | nobody has to sign in |
| It does not work without a login. | nobody has to sign in |

A review of an access problem names the caller who is refused quite naturally, so a denied phrase is a normal sentence there.

The list of rules is wrong by the rules' own texts as well:

- `SUPABASE-RLS-PERMISSIVE-TRUE-1` also covers `to authenticated using (true)`: "everyone who signs up gets that role". That needs an account.
- `SUPABASE-KEY-SERVICE-ROLE-CLIENT-1`: "When the code shows that only server files read the variable, nothing has leaked yet". It stays high, and page 2 then says that nobody has to sign in to use it.
- `SUPABASE-RLS-ENABLED-1` also covers a table that visitors can change only with "an account that anyone can create".

The sentence stands in the first paragraph and beside the three things, and it decides the order. It says something untrue about the client's app.

**Smallest repair:** say it only where it is certain, else `NotRecorded`, which prints nothing.

- Take the three rules above out of the list. A row of theirs then goes by its text like any other. The other two can stay.
- A phrase counts only when its own sentence holds no denial and no refusal: not, never, no, nobody, only, cannot, reject, refuse, block, deny, 401, 403. Phrases that hold a "no" or a "without" themselves ("no authentication", "without a login") are looked at without those words.
- When a text has phrases of both kinds, take the narrower one.
- The same for `SIGNED_IN_WORDS` and `says_across_accounts`.
- A test with the sentences of the table.

A row that loses the statement moves down among those of its severity. That is the safe side.

### 2. Ruling out one advisory makes the package impossible to export

`crates/server/src/release_gate/contradictions.rs:213` (`upgrades`).

Two advisories of lodash 4.17.0, fixed in 4.17.21 and in 4.18.0. The reviewer rules the second out as a false positive, which is a normal decision. The name of the fix comes from the saved group and still says 4.18.0. "What to do" is worked out from what is left and says 4.17.21. The gate refuses:

`the fix is named "Upgrade lodash from 4.17.0 to >= 4.18.0" and its text says 4.17.21`

The message says nothing the operator can do. The only way round is to split the fix off under another name, which nobody can guess. The same refusal comes from:

- a name the reviewer gave when splitting the fix ("Upgrade lodash to 4.18.1"),
- a saved inspection whose stored name has another version than the text has now.

In 350 random packages with random decisions this was the most frequent refusal of the new checks: 8 times.

**Smallest repair:** write the name of an upgrade from the same facts as "What to do" when the package is made, unless the reviewer named the group. A name a person wrote is never compared. Then the check can only find faults of the engine, as the design page says it should.

### 3. Two problems on one line make the package impossible to export

`crates/server/src/report_export.rs:1834` (the choice of the three things) against `crates/server/src/release_gate/plan_check.rs:173`.

Four rows, all High and all confirmed:

| Rule | Place | Effort | What the text says |
|---|---|---|---|
| A | src/f3.ts:5 | high | The search is callable by anyone |
| A | src/f7.ts:5 | high | The search is callable by anyone |
| B | src/f3.ts:5 | low | The total is wrong |
| B | src/f9.ts:5 | low | The total is wrong |

A line takes the earliest class of its rows, so the fix plan puts both fixes under First, with A in front. The three things look only at rows that are First by themselves, so they start with B. The gate refuses: "the first of the three is fix ... and the Fix plan starts with ...". Nobody decided anything unusual here. The message does not say what the operator could do.

The same happens when a critical row is set to Later and another row on its line is First.

**Smallest repair:** choose the three from the plan. Walk its fixes in order and take from each its most urgent open row at a place that is First, whatever the class of the row itself. The box then can't start with another fix than the plan. It also ends a smaller mismatch: where both rows are in one fix, the box shows the row that is Now and calls it medium, while the plan calls the same fix critical. Add the four rows above as a test.

### 4. The shortened advice loses a warning, and advice for a library the client does use

`crates/server/src/report_export/fix_fit.rs:280` (`fit_sentence`) and `:379` (`fit_list`). I ran all texts of the rule library for five stacks and exported a few of them.

- **A security warning goes because of an example in it.** For an app with TypeScript, React and Supabase and without Prisma, `ARCH-REPO-PER-AGGREGATE-1` and `ARCH-STRICT-LAYERING-1` lose this sentence: "A client with a secret key or the `service_role` key alone is not [held to the row level security policies], and neither is a direct connection, for example with Prisma or Drizzle, whose role bypasses the policies". What is left says only that a client with the user's session is held to the policies. A developer who moves the query behind the server key is no longer told that this switches off the protection.
- **A library that is used.** `ARCH-READ-NEEDED-COLUMNS-1` loses its line for Supabase in a Supabase app, because the sentence begins with Prisma.
- **A library the detection missed.** Django, SQLAlchemy and Express are known only from a dependency file. A row whose text says "The Django view asks once per order" gets the advice without its line on `select_related` for Django when no such file was read. A row about SQLAlchemy gets the example for Psycopg and not its own.

**Smallest repair:** two rules in one place.

- When a whole sentence would go, though a part of it names nothing unused or names something that is used, keep the sentence as it is. A foreign example too many does less harm than a warning too few.
- A name that stands in the row's own text, code or path counts as used.

Then two tests: the two rules above keep `service_role` or "secret key" for a Supabase app, and a Django row without a detected Django keeps the Django advice.

## What was asked

1. **False statements:** must-fix 1.
2. **Refused exports:** must-fixes 2 and 3. These did not refuse anything: a summary of the reviewer's own, every severity including an unknown and an empty one, an edited fix text, 200 conventions with departures in every decision, the healthy lines over the whole library (500 lines in 42 packages) and the sharing text. Gaps in a text only warn.
3. **Nothing lost or hidden:** apart from must-fix 4, yes. A question is in the package in each state: undecided (All problems and Needs a decision, no ticket), confirmed, Now, Later and ignored without the client (one fix and one ticket), accepted by the client (All problems), ruled out (Ruled out). Rows that wait for the client stay in fix, task and ticket. `placeholders.rs` touches only texts of a rule, never those of a reviewer or of the review. In the shipped library it damages nothing. See Later 3 for a project's own rules.
4. **Numbers:** in 550 random packages the estimates and totals of the plan, the tasks, the tickets, the PDF data, csv and json agreed every time.
5. **Order:** the same 550 packages with their rows turned round gave the same plan, tasks, three things and most serious problems. A First or Later by the reviewer wins, except on a shared line (must-fix 3).
6. **`framework_citations/before.json`:** I made the citations again from both commits and compared all 496 changed entries one by one. Each has the same sources in the same sheets, columns and files. Only the row numbers differ. No rule won or lost a source. The other three recordings change as the design page says.
7. **Tests:** I broke the code in 17 ways. All eight points have a test that fails. Two breaks passed, see Later 2.
8. **Speed and old data:** 2,000, 4,000 and 8,000 rows take twice as long each time they double, before and after, with no loss that I could measure. Old data without `awaiting_client` reads as 0 (by reading).
9. **Readable:** yes. The new files have 44 to 301 lines and say why. `fix_fit.rs` has 643, and its part that takes sentences apart is the hardest to follow. The first repair of must-fix 4 makes it matter less.

## Later

1. **Page 2 contradicts the reviewer.** With the only critical problem set to Later, the first sentence still reads "1 critical task is open and should be done before anything else", while the plan puts it last and the three things leave it out. Drop "and should be done before anything else" when no critical fix is First. It is small and worth doing in this round.
2. **No test holds First, Next and Later in the order.** Leaving the class out of `in_plan_order` (`xlsx_export/subgroups.rs`) passes all tests of the gate, the export and the review tree. The last tie-break by place and id can go unnoticed too. One test with a low problem set to Now and a critical one set to Later is enough.
3. **Generics and tags in a project's own rule text.** `Promise<string>` becomes `Promiseyour_string`, `<ul>` becomes "the affected ul". Before this work it was worse. Take only the known tokens, and leave a token alone when a letter stands right before the `<`.
4. **"This inspection left no work to do."** also comes when medium or low questions still wait. The gate stops such a package for an unsure row, so I saw it only in a draft. One more branch in `how_serious` closes it.
5. **Neighbours by shared words can be wrong.** "A file name or a path from outside never leaves the folder" is praised beside "A related rule did report a problem: Code outside a folder imports a symbol by one path". The two have nothing in common. It says nothing false, but it takes away trust in a clean security rule.
6. **Leftovers of cut advice:** "In the other libraries the field is missing" after the list of libraries is gone, and `joinedload` or `logging.getLogger` in the advice for a TypeScript app.
7. **An inline waiver on the same line as an open problem** is refused by an older check ("2 rows share this place"). The base does the same, so it is not of this work, but it leaves an operator stuck as well.
8. The list at the top of `urgency.rs` starts with the severity. The design page starts with First, Next or Later, which is right.

## Sentences I would word differently

| Nr | Now | Mine |
|---|---|---|
| 14 | as the code reads, nobody has to sign in to use it | the code shows no sign-in check in front of it |
| 31 | nobody has to sign in to use 2 of the critical and high severity problems and any signed-in user can use 3 more beyond their own account | 2 of the critical and high severity problems are open to people who are not signed in. 3 more let a signed-in user reach what belongs to others. |
| 32 | open to whoever has a copy of it | Whoever has a copy of the code can read it. |
| 15 | The Fix plan also puts 2 dependency upgrades this early. Dependencies lists them. | 2 upgrades of packages are just as urgent. They are on the Dependencies sheet. |
| 25 | 5 critical tasks are open and should be done before anything else | 5 critical tasks are open. Start with them. |
| 30 | This inspection left no work to do. | This inspection found nothing that needs a fix. (only when nothing waits and nothing was accepted) |
| 13 | What to do holds the general advice: no fix was written for this code. | See What to do. It holds the general advice, because no fix was written for this code. |

"Use a problem" is hard to understand for a founder. "Reach" or "is open to" says the same in plain words.

## What I ran, and what not

- The tests of the new modules: all pass. Of the tests of the gate, the export and the review tree 1,877 pass. One fails here because I run as root, on the base too.
- Format passes. GitHub's clippy and format checks are green for this commit. Its test job ended because the runner was lost, so it says nothing yet: start it again before the merge.
- Not run: the whole test suite, the PDF as pictures, the app's pictures, the full-size rehearsals and anything with a model.
