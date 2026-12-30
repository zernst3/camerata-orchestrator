# Next batch 1230 (batch 3)

**Not to be landed at night.** It stands on `010eb490ab7bd6eeb9a63e41d23468acdb868596`, the head of pull request 1869,
because that one hasn't landed yet. **1869 can't land with that head:** a guard test fails there every time
(`next-batch-1229.md` on `claude/review-three-comparisons`). Its repair is the fourth commit below. It and the first one
apply to `010eb490a` as they are.

**It is on `claude/determined-hopper-hdiu6b` and not on `claude/next-batch-1230`.** The session that joins it may push
only to this branch and to its review branch. The commits can be taken over as they are.

## What is in it

| Commit | Piece | Approved at | Conflicts |
|---|---|---|---|
| Tool phase test: wait for the end of the job before the resume | The repair of a test that failed now and then with "already running" | not reviewed by another session yet | none |
| Rescan follow-up: a unit knows what is left of a difference | Rescan follow-up 1 | `51b70cae7` | One, in three places of `docs/design/2026-10-25_firebase-rules.md`. The piece has the newer version of the same paragraphs, with everything the older one says, so the newer one stays |
| Missing tests of the client and server comparison, with their repairs | Missing tests client_server 2 | `421391ff5` | None. Its branch held commits of the next piece too. They stayed out here and came with that piece |
| The rig of the chat token tests carries the name of a test file | The repair of the guard test, one commit of Chat per row (`3909bd968`) | `4e5d3b2dc` | none |
| Chat per row: a conversation for each row of the review, kept and found again | Chat per row 3 | `4e5d3b2dc` | none |
| Rescan units: half a repair beside a call that is mended says "still open" | Rescan units 1 | `17562e316` | none |
| One severity for a whole group | Group severity 3, in the review "Group severity 2" | `489236853` | Three, both sides stay. `report_export/overlay.rs`: the imports of both. `tree/keys.rs`: **E** opens the group's edit, **D** the check of a row, and the line with the keys names both. `USER_GUIDE.md`: the link to the words and the sentence about a severity that was set on the group |
| Group severity: the two test helpers of the train know the new fields | Written for this batch: the join before it didn't compile, because two helpers of the landing train build an edit by hand | not reviewed by another session yet | none |
| The open questions of an inspection are traced to the code that supplies the value | Trace open questions 4, switched off | `37bb72536` | Five, see below |
| The new test of the review room names its file itself | Written for this batch | not reviewed by another session yet | none |
| Missing tests of the other comparisons, with their repairs | Missing tests comparisons 2 | `18fd175e5` | The files of Missing tests client_server were there in an older version, so the newer one of this piece stands. The crate `camerata-checks` is now exactly the one of the piece, but for the Firebase check, which came with the batch before |
| A text of its own for every place, and a place that the finder calls correct | Always wrong way 2 and Text per place 3. They stand on one branch and change the same lines, so they are one commit. The text per place is switched off | `f4cf8254b` and `247405ee7` | Eight, see below |
| A tool that is only a name never goes without a word | Missing tests comparisons 3, the next round | `54e357496` | none |
| What a check or a signature proves is followed and not read from its name | Trace open questions 5, the next round, still switched off | `eb5b70eef` | none |
| The fixed text of a full inspection knows the passage on always wrong options | Written for this batch: a test of the train holds the exact text that the AI gets, and "Always wrong way" adds a passage to it. Without the passage the old values come back, so nothing else changed | not reviewed by another session yet | none |
| The words beside a run's cost say what the figure is | Cost words 2. Only its own commits. The ones on the same branch about the open points of the row conversations weren't part of the review, so they stay out | `ed57adf25` | none |
| Cost words: the removal ledger knows the new test on the engine finder | Written for this batch: a test of the cost words names the engine finder, and the list of its callers had no row for that file. The author's branch needs the row too | not reviewed by another session yet | none |
| A key asked for elsewhere, and a secret in a YAML file, no longer clear a finding | Trace open questions 6, the next round, still switched off | `dce6197d0` | none |
| Only a file that is brought in asks for a setting | Trace open questions 7, the next round, still switched off | `8b534a224` | none |
| Rescan: a method that isn't shown makes no other call's place | Rescan units 2, the next round | `ee09ac37c` | none |
| A count of nothing no longer loses the places listed under a wrong way | Count of nothing 1, built on Always wrong way | `76532dc72` | none |
| A finding can depend on a check: the question, its answers and what each one means | Depends on a check 2b | `a3a7668f7` | Fourteen, see below |
| The open points of the row conversations are closed | Chat per row, open points 2 | `530915247` | One: the list of the files that go with a project. It has seven stores now |
| An import has to run and a schema has to stop the app | Trace open questions 8, the next round, still switched off | `cfe705753` | none |
| A field of a schema ends where its neighbour begins | Trace open questions 9, the next round, still switched off | `d81ee7788` | none |
| The assistant can look something up in the inspected code | Look up in the code 1b | `b30db7399` | none |
| Missing tests of the recent parts, and a getter named by a text | Missing tests recent 2 | `329c6da6e` | One: two test modules at the end of `decide_guard.rs`. They are one now, with the tests of both |
| The test of a deleted project's questions always ends | Cost words 3 | `31113185c` | none. Its ledger row stands here already, with the same text |
| The look-up in the code: three smaller points of its review | Look up in the code, open points 1 | `9f8470cc6` | none. Only this one commit: the piece below it on its branch, "Depends on a check, open points", had a must-fix then and came later |
| Two tests of the recent parts know the joined group forms | Written for this batch, see below | not reviewed by another session yet | none |
| A group decision that stopped counting, and how severe a row was shown | Group decision stopped 2 and Row severity seen 2 | `679a30ebf`, `2f6bb5369` | Three, see below |
| The recorded form of the review names the mark and the hold of a check | Written for this batch: "Depends on a check" brought two new words into closed lists that the train records | not reviewed by another session yet | none |
| Half a question of a check stays on its row, and an undo that stopped is ended | Depends on a check, open points 1b | `16a4aefe4` | One: the line of a decision that waits. It says both that the answer was taken back and that the code moved |
| An undo after a lost answer takes back the right decision | Undo after a lost answer 2 | `6ee722888` | none |
| Batch 3: the chat leaves out the review logs | Written for this batch | not reviewed by another session yet | none |

**The proof for the test:** the report is stored a moment before the job is over. With 300 ms added between the two,
the old test fails with "An inspection of this project is already running" and the repaired one passes. The delay isn't
in the commit. Only the case that ran out of credit has this gap: a stopped inspection counts as over at once, so the
other tests of the file stay as they are.

**The conflicts of "Trace open questions":** four are lists and their comments. With them there were 22 switches and 59
bookkeeping marks of a row. The fifth is code: the room that a part of the repository is reviewed in. The landing train
lets it serve every file (an inspection of chosen files, switched off), and this piece adds the files that are linked by
a name (switched off too). The room takes both now. When both are on, the linked files are named in the list of where to
look first, and nothing of them is quoted, because the room has them whole. The author didn't have this case, so I wrote
a test for it. Please look at it in a review: `crates/server/src/ai_audit/agent_finder/room.rs`.

**The conflicts of "Text per place":** six are lists and their comments. There are 23 switches now, and 60 bookkeeping
marks of a row. The other two are in the finder (`run/joints.rs` and `run/piece.rs`): the train made the briefs know the
chosen files of a run, and this piece makes them ask for a text for each place. Both stay, one after the other.

**The conflicts of "Depends on a check":** most are lists where both sides stay. **Please look at three places in a
review:**

- **The decision on a group** (`crates/server/src/decisions/routes.rs`). The piece split the one long function into
  `plan_node` and `write_node`. The train had put two checks on a severity set on the group into the old function. They
  stand in `plan_node` now, in the same order.
- **The words of the table** (`crates/api-types/src/triage_words.rs`). The train says for each mark and each hold what it
  means and what to do. The piece brought a new mark and a new hold, so I wrote a sentence for each, also in the user
  guide: "How severe this row is depends on a check nobody has made yet, so make it and write the answer here." and "The
  check of this row was saved or taken back only in part, so open the row and finish it."
- **A group check that was cut short** (`crates/server/src/checks/write.rs`). When it is finished, the server asks for the
  group's decision itself and didn't say how severe each row is. The rows whose severity was set on that group would
  have dropped out without a word. It says so now, and a new test holds it.

**"Group decision stopped" and "Row severity seen":** the conflicts are three lists where both sides stay. **Please look at one more
place in a review**, `crates/server/src/checks/write.rs`: a check on one row first raises the severity and then stores the
decision. The new rule refuses a decision when the row is more severe than its screen showed, so it would have refused each check that
raises its own row to high or critical. The severity is compared before the check writes now (`refuse_raised`). A row that somebody else raised
meanwhile is still refused. Two new tests hold it.

**Two tests of "Missing tests recent"** failed in this batch, because their branch didn't know the joined pieces: a plan commits nothing in its
first moment, and **E** on a group first asks what is edited. The tests wait and press **E** twice now. What they
expect is unchanged. The commit with the missing tests was pushed before I saw it.

**The review logs:** the main line has no folder `docs/reviews` so far. This batch brings one, with the author's page of
the missing tests and this page. A test of the chat fails for every document that is neither given to the chat nor left
out with a reason, so the folder is left out now. If the pages are taken out before the landing, this one line in
`crates/ui/src/chat/registry_build.rs` has to go too, because the same test also reports an entry for a folder that is gone.

## What I ran

At `1ca6bebd1`, after the first three commits of the table:

| Checks | Result |
|---|---|
| Format, and clippy for the whole workspace with `--tests` and `-D warnings` | clean |
| All tests of `camerata-checks` | 4,935 pass |
| 516 server tests: tools first, rescan, units, the app and server comparison, Firebase | pass |

Format and clippy, as above, are clean with every commit of the table.

At `7d5302836`, before the two "next round" commits:

| Checks | Result |
|---|---|
| All tests of `camerata-checks` | 5,017 pass |
| `camerata-api-types`, `camerata-ui-core`, `camerata-llm` | 2,397 pass |
| `camerata-test-env`, `camerata-rules` | 728 pass |
| The guards that read the whole source tree, the client package, the agent finder on the command line | 82 pass |
| 5,454 server tests: chat, review, rescan, remediation, the agent finder, tracing, stored runs, the inspection | 5,450 pass, 4 fail |
| All UI tests without a browser | 2,505 pass |

**The four failures:** one was real, `a_full_inspection_is_given_what_it_was_given_before`. The commit "The fixed text of a full inspection"
repairs it. The other three come from this container:
`the_session_runs_in_isolation_with_the_room_as_its_folder` fails here on earlier commits too, and
`a_link_inside_a_mirror_is_removed_not_followed` and
`after_a_delete_no_copy_of_the_clients_files_remains_under_the_state_folders` fail because everything runs as root here.

The 20 click-throughs for chat, "depends on a check", groups and severities pass at `7d5302836` too.

At `cc3ef5c93`, with the first two "next round" commits: all 5,017 tests of `camerata-checks`, 30 guard tests, and 1,140 of
1,141 tests of the agent finder and the tracing. The one that fails is the one with the isolated session again.

At `a302bd25e`, with cost words, tracing 6 and rescan units 2: `camerata-api-types` and `camerata-ui-core` 1,877 pass, 1,424
server tests pass, and all 2,509 UI tests without a browser. One guard failed: the removal ledger lacked a file. The
commit "Cost words: the removal ledger" repairs it.

At `60e2a8c9b`, with tracing 7 and "Count of nothing": clippy is clean, 30 guard tests pass and 1,473 of 1,474 server tests. The one that
fails is the one with the isolated session.

At `406465090`, with "Depends on a check", the open points of the row conversations and tracing 8: 1,884 tests of
`camerata-api-types` and `camerata-ui-core`, 49 guard tests and all 2,516 UI tests without a browser pass, and 19 click-throughs. Of the server
tests around these pieces 1,386 pass and three fail: two of this container's, and my own new test, which I repaired afterwards. Before that, the join of "Depends on a
check" alone had 2,877 server tests that pass and the same two that fail.

With tracing 9 and the look-up in the code (`70699b972`): 1,891 tests of `camerata-api-types` and `camerata-ui-core`, 49 guard tests, 1,330 server
tests, all 2,528 UI tests without a browser and 11 click-throughs pass. None fails. The new test of the interrupted group check passes, and
fails when I take the repair out: the rows whose severity was set on the group then have no check.

With the missing tests of the recent parts (`f798bbd33`): 5,399 tests of the checks and the secrets search, 49 guard tests and 1,549 server tests pass. Of
2,559 UI tests without a browser two failed, the two described above.

At `3990e79cc`, with every commit of the table: clippy is clean. All 2,560 UI tests without a browser, 1,900 tests of `camerata-api-types` and
`camerata-ui-core`, and 24 click-throughs (group decision, lost decisions, checks, group severity) pass. All 117 test programs of the server pass too,
637 tests, and of the server's own tests the 2,421 around the last join. None fails. The 5,399 tests of the checks and the
secrets search ran at `f798bbd33`. Nothing in those two crates changed since.

**The complete server suite** at `72fdcea60`: 11,772 tests pass, 7 are switched off in the repository and 7 fail, all because of this
container. One asks that the repository doesn't lie under `/tmp`. Two of the deletion tests fail here because of the container's rights. Four stumble over a git variable
(`GIT_CONFIG_COUNT`) that the container sets, and pass without it.

With the last join, "Depends on a check, open points" (`34881fb6a`): clippy is clean, and 1,900 tests of `camerata-api-types` and
`camerata-ui-core`, 1,467 server tests around it, 79 tests of six server programs, all 2,564 UI tests without a browser and 7 click-throughs pass. None fails.

With "Undo after a lost answer" (`3d3ca4e90`): clippy is clean, and 1,905 tests of `camerata-api-types` and `camerata-ui-core`, 300 server
tests of the decisions and the checks, 79 tests of six server programs, all 2,564 UI tests without a browser and 33 click-throughs pass. None fails.

**The repair in the check of one row** (`refuse_raised`): without it the new test fails.

**Not run:** macOS, a release build, the reference pictures and the other click-throughs. The commits on this branch carry `[skip ci]` at their head,
so CI hasn't run for it. No model was run.

## What waits for an approval

Looked at for the last time on December 30, 12:00 UTC. The time for joining is over, and no approval is left open but the
ones named here.

| Piece | State |
|---|---|
| Next rules drafts | 5 is **approved** (`3ceaf39a5`), and it stays out all the same: it waits for the owner, see below |
| Missing tests Supabase | 3 was CHANGES (`90bac03f5`). Two small points are left |
| Usable settings | 2 was CHANGES |
| Messages | 3 was CHANGES |
| App against database | 2 was CHANGES (`2854cd320`) |
| AI tools and stored data | Not approved, see `usable-where-it-stands.md` (`4812da268`) |

Navigation stays out: the owner tries it first. Its join with the landing branch is approved (`394fea3a4`), and so is the next round (`2715b5e09`).

## For the owner

1. **Next rules drafts.** Its new rule texts are patches that change nothing yet. But the four changes to the engine on
   its branch take effect as soon as it is joined, and each moves severities. The one for point 6 narrows a decision you
   made earlier: "without authentication" would no longer lift a plain redirect to high. The author's page says to take
   that one out without your yes. So I joined nothing of it. Please answer the points of the table "For the owner" in
   `docs/design/next-rules/round-3-proposals.md` on `claude/next-rules-drafts`. Then it is one more commit here.
2. **Always wrong way has no switch of its own** as far as I can see. It changes the text that every inspection by the
   agent finder is given, and a place that the finder calls correct with a proof gets no row. The questions on which more
   rules should hold every place stand in `docs/reviews/always-wrong-way-2.md`. If you want to measure it first, this
   batch has to land without it.

## For whoever lands this

The review of the cost words saw `rescan_moved_calls_tests::two_places_of_one_problem_go_to_two_calls` run out of stack
with the usual 2 MB in a debug build, which ends the whole test program. It passed here at `7d5302836`. If it aborts on
CI, `RUST_MIN_STACK` or the large futures on the heap are the way out.
