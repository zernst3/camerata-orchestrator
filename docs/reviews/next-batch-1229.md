Cloud review (next batch 1229)
Head: 010eb490ab7bd6eeb9a63e41d23468acdb868596
VERDICT: CHANGES

**Changed on December 29, 17:15 UTC. My first verdict on this head was APPROVE, and it was wrong:** the full CI run found a
test that fails here every time. I had said that I didn't run the complete server suite, and this test is in it. One
small must-fix. The five joins are right, and apart from that the pieces harm neither each other nor the landing train.
I looked at the joins and at the places where two pieces meet, not at the pieces again.

## Must fix

**A guard test of the server fails, so the pull request can't become green.**
`no_production_code_reads_a_saved_credential_from_env_directly` (`crates/server/tests/anthropic_key_resolution.rs`)
reads every file as production code whose name doesn't end in `tests.rs` and that isn't in a folder `tests`. The cheaper
chat brought `crates/ui/src/chat/tests_token_use/rig.rs`, a test helper that sets the variable of the API key. So the
guard reports it. No production code is wrong.

**The repair exists and is approved:** `3909bd968` ("The rig of the chat token tests carries the name of a test file"),
part of "Chat per row 3". It only renames the file to `rig_tests.rs`. I tried it: the test fails at `010eb490a` and
passes with this commit.

Together with it the repair of the test in "Later" 1 should come in, because that one failed in the same run too. Both
stand as commits of their own on `claude/determined-hopper-hdiu6b`: `80d65e9a6` and `6e2e27aa7`. They apply to
`010eb490a` as they are.

## The commits

I made each join myself from the same commits. The first four trees are identical to mine. The fifth differs from
mine only where git left a conflict.

| Commit | Joined piece |
|---|---|
| 4b4d50571 | The words of the review table (263461d77) |
| 3a823864f | The cheaper chat (a4f4f44f6). The two older commits that were left out change nothing: joined with them, the tree is the same. |
| b5027cdc2 | Custom claims (3864d6778). The rescan repair that its branch also carries is the one the train already has. |
| 625a03da9 | Confirming a group without a reason (aff4d6b4c) |
| 010eb490a | "Depends on a check" (a03247d9e). One conflict, twice in `crates/ui/src/cockpit/site_detail.rs`: the lines "Stage 1" and "Stage 2" keep the hover text of the words, and the button **Use in Detail** stands behind them. Both sides are whole. |

## Where two pieces meet

| Pair | Result |
|---|---|
| Words and cheaper chat | The sentences for the words of a row are part of the row's text, so they stand in the part that the cache keeps, and a changed word makes it a new text. They go through the masking of secrets with the rest of the row. I put every word of the list on one row, far more than a real row has: all 12 tests of what the chat sends still pass, the row is sent whole, and every further question costs less than a third of before. |
| Words and landing train | The train adds no reason, marker or hold without a sentence. What the sentences say about the package is true for the new package too: a flagged text of a group is left out of it. |
| Cheaper chat and landing train | Only the chat asks something of the prompt cache. Every other request, those of an inspection included, is sent as before; a test holds that. |
| Custom claims and landing train | The new check stays in its own files. No other code reads the sentences of its findings. |
| Group confirm and the new package | A group confirmed without a reason is exported, and its record says that none was given. The client reads the reasons of Ignored and False positive and no others, as the form says. Two tests hold this with the new package, and both pass here. |
| Group confirm and words | No sentence says that a confirmed group needs a reason. |
| Depends on a check and the new package | I saved a check on a row through the server and made a package. The whole check, with every answer and "Until this is checked, we rate it medium.", stands in the workbook, in `csv/all-findings.csv` and in the two JSON files. "The severity depends on a check." stands beside the severity. The reason that stays in the app isn't in any file. The PDF and the tickets don't show the check, as the guide says for this first step. |
| Depends on a check and words | The new button and the hover text are on the same line and are two elements: the text has the hover, the button has none of it (read in the code). |
| Depends on a check and cheaper chat | A saved check changes the Detail. That is part of the row's text, so the next question sends the new text (read in the code, not tried). |
| Depends on a check and group confirm | Save confirms the one row, as a person's own decision. No new way to confirm a group came with it. |

## Later

1. **A test of the landing train can fail on a slow machine.**
   `tool_phase::tests::the_report_and_the_prompts_are_those_of_the_old_order` failed once here, in a run of 652 tests
   side by side, and passed alone. It waits until the stopped inspection is saved and then resumes at once, but the
   job ends a moment after the save. Then the resume is refused with "An inspection of this project is already
   running". Wait for the end of the job (`finished`) before the resume (`crates/server/src/tool_phase/tests.rs:599`).
   The app is right, and the batch didn't cause it. The repair is the first commit of batch 3.

## For the owner

- The rule text of `firebase-functions-auth-1` lists what the check reports. It doesn't name the new case, a function
  that gives rights to a person whom the request names (`setCustomUserClaims`). It also says that the search skips
  single Express routes, but this one case is now searched there. Should the text say so?

## What I ran

| At | Tests | Result |
|---|---|---|
| b5027cdc2 | All tests of the api types, the checks, the model requests and the UI core | pass |
| b5027cdc2 | All 2,445 tests of the UI without the click-throughs | pass |
| b5027cdc2 | 652 server tests (chat, words, review table, masking, tools first, rescan) | 651 pass, one failed as in "Later" 1 |
| b5027cdc2 | Click-throughs of the words and of the chat | 6 of 6 pass |
| 625a03da9 | All tests of the api types and the UI core; the package after decisions; decisions, edits and chat in the server; the queue, the table and the chat in the UI | pass |
| 625a03da9 | Click-throughs of the words, the chat, the group confirm, the place decision, "no decision lost" and the one table | 89 of 89 pass |
| 010eb490a | All tests of the api types, the UI core and the rules (2,471); format check | pass |
| 010eb490a | 507 UI tests: the queue, the table, the detail pane, decisions, words, chat, edits | pass |
| 010eb490a | Click-throughs of the new form, the group confirm, "no decision lost" and the words | 23 of 23 pass |

Not run by me: the complete server suite and the other click-throughs. No model was run.

## The pull request (1869)

**I did not comment on it and did not merge it.** This session may do both only when its own user says so, and the
request came from another session. By now the conditions aren't met either.

| Condition | State on December 29, 17:15 UTC |
|---|---|
| 1. Head, base, no draft | met: `010eb490a` on `feat/audit-report-export` |
| 2. Review comment on that head | **not met**: the verdict is CHANGES |
| 3. CI, UI checks, Script tests | **not met**: CI failed in two tests, see below. The Script tests are green |
| 4. Nothing else landed on the base | met: the base is at `dbdbd2208`, the merge of PR 1868 |

**So it must not land with this head.** The plan allows only this one head, so a new one needs a person's decision.

The full CI run (52543026519) failed in:

| Job | Test | Cause |
|---|---|---|
| Test gate, partition 2 | `no_production_code_reads_a_saved_credential_from_env_directly` | the must-fix above, every time |
| Test gate, partition 1 | `the_report_and_the_prompts_are_those_of_the_old_order` | "already running", the known one of "Later" 1. I didn't start it again: the other failure stays |
