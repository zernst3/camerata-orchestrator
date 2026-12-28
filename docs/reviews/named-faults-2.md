# Named faults: last look

Head: 3b68085c767ccea1512aa07ee5d4c2adae699a5a

Read as `git diff f6614bb1b 3b68085c7` (22 files). Feat is f6614bb1b.

VERDICT: APPROVE

## Must-fixes

None.

One effect comes close and is the first later point: a row for the whole app can go when the statement moves a problem. I don't count it as a must-fix because feat gives the same result when the finder files that problem under the rule itself. The problem stays, with its place. If you want that row kept in every case that feat keeps it, take the point before the merge.

## What I ran

- **Made-up rules:** 7,500 random reviews on the head, each without the statement, with some statements and with all of them, also after a reviewer's ruling. 5,000 of them ran on feat too.
- **Rules of the library:** 12,000 random reviews on the head with the 43 rules whose text names a fault and that set no ceiling of their own, beside other rules. 4,000 of them ran on feat too.
- **Switched-off conditions:** eight conditions of the change, one at a time, against 472 tests.
- **A trial join** of the head with the three open branches, built and tested. It was not pushed.

All replies were scripted. No model ran.

## The six questions

1. **Can a mere difference rise by its claim alone? No.** In the 12,000 library reviews no problem rose unless the finder made the statement and the text of that rule names a fault. Dropping either condition fails a test. What the code can't see is whether the problem is the fault that the text names. If the finder says so wrongly under one of the 43 rules, the row does rise. The limit is then the maximum of the rule, or that of another cited rule (later point 2).
2. **Is a real fault rated lower than on feat? No, with the rules of the library.** None of 26,275 problem places ended lower and none was lost. The same holds for 51,150 places after a ruling. With made-up rules 2 of 7,500 reviews had one place go from critical to high or medium, because the problem moved to a rule with a lower maximum while another of its places rose. After a ruling there were 31 such places with some statements and 45 with all. I found no library rules that do this. Without the statement all 4,000 library reviews gave the same rows as feat.
3. **`tag_decides` and the row for the whole app.** The author's reason for leaving out `!is_named_beside_default` holds. With it, the engine wrote more rows of the kind "1 more place" (11 against 5 in 4,000 reviews) and the test for it fails. It has a small price, see later point 3. For the row for the whole app see later point 1.
4. **A stored reply of version 11.** It is not used. The version is part of what a resume compares, so the run is refused with "questions Camerata asks the model changed". It is also part of the cache key, so an old reply is not found there. The tests for both pass.
5. **The counted lists.** Recounted: BOOKKEEPING_KEY_NAMES 55, all different. ALL_FINDER_KEYS 13, and the 13 keys declared in `reply.rs` are all in the bookkeeping list. EXPECTED_FIXTURE_TEXTS 37, its test passes. `rule_fit_list` and MISSED_AT_MOST are not in this head or in feat. They come with the app and server branch, so I could not recount them here.
6. **Rules.** No file under `crates/rules` changed, so no severity and no text did.

## The open branches

- **1857, four sentences and semgrep skips:** no conflict in the text, alone or all three together. The joined server builds. 1,246 of the tests I chose pass and 6 fail. Those 6 fail in the same way without the join (see the end).
- **The app and server branch at fd825e88b does clash**, in 10 files. Two of them (`rule_fit/judge.rs` and `rule_fit/rounds.rs`) clash with feat already. The other eight are new: `run.rs`, `run/piece.rs`, `digest_parse.rs`, `ai_key_tests.rs`, two fixtures of the comparisons, `TECHNICAL.md` and `accurate-findings.md`.
- **Watch the version there.** That branch has version 11 with questions of its own, and feat has 11 with others. Whichever of the two lands second needs a number above 12 or a stored reply could answer another question.

## Later points

1. **The row for the whole app can go.** Example: most of the code takes a way that is always wrong under rule B. The finder files one problem under rule A, cites B too and says that B's text names the fault. On feat the reader gets the problem under A and the row "This codebase was judged to follow ..." under B. On the head the problem moves to B, `row_for_the_app` finds a problem filed under B and drops its row. The other wrong places then have no row. This happened in 40 of 12,000 reviews with some statements and in 140 with all. In 4 and 12 of these the row left under B was also less severe than the one that went. Those reviews are built to hit such cases, so the share in real inspections will be far smaller. A repair: let a problem that came from another rule count like one under another rule, so that the row goes only when every place is reported. A trial of that kept every such row and passed all 472 tests, but it also brought back 76 rows in 4,000 reviews that feat drops today. So limit it to problems that this statement moved.
2. **The reach is wider than the rules above medium.** Only 4 of the 43 rules allow more than medium. A fault named under any of them can also move to another cited rule that allows more. In the reviews with some statements 24 of 95 raised rows ended high or critical under a rule that the finder cited but that was not the one named. This is meant and tested ("unless another makes it more severe"), and that rule would give the same severity on feat if the problem were filed there. The design note should say it.
3. **One fault at two severities.** When the main place uses an always wrong way, no mark is set. A further place of the same problem that the finder didn't list under that way then stays a medium deviation, while the main one is high or critical. Seen in 12 of 12,000 reviews, under `UI-CONSENT-GATED-1` and `SUPABASE-AUTH-EMAIL-CONFIRMATION-1`. Feat does the same, so nothing got worse. The extra condition of question 3 cures it but brings the spurious rows. Setting the mark on the further places alone would avoid both.
4. **One condition has no test.** `!is_wrong` where the place departs from nothing can be removed and all 472 tests still pass. Removing any of the other seven fails at least one test.
5. **Counts in the design note.** After four sentences lands, two of the rules get a ceiling of their own. In `accurate-findings.md` 43 becomes 41, 28 becomes 26 and 7 becomes 9.

## Not checked

- Whether a real model makes the statement rightly. That needs a paid run.
- Tests that need the PDF program can't run here because its download is blocked: five in `fix_text_tests` and one on resuming in the cockpit. `the_session_runs_in_isolation_with_the_room_as_its_folder` fails here too. All seven fail on feat in the same way. The one on resuming was not among the tests of the join.
