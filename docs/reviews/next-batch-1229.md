Cloud review (next batch 1229)
Head: 625a03da9c11bda8439c5bb39b0d413c80d50607
VERDICT: APPROVE

No must fix. The four joins are right, and the pieces harm neither each other nor the landing train. I looked at the
joins and at the places where two pieces meet, not at the pieces again.

## The commits

I made each join myself from the same commits. All four trees are identical to mine.

| Commit | Joined piece |
|---|---|
| 4b4d50571 | The words of the review table (263461d77) |
| 3a823864f | The cheaper chat (a4f4f44f6). The two older commits that were left out change nothing: joined with them, the tree is the same. |
| b5027cdc2 | Custom claims (3864d6778). The rescan repair that its branch also carries is the one the train already has. |
| 625a03da9 | Confirming a group without a reason (aff4d6b4c) |

## Where two pieces meet

| Pair | Result |
|---|---|
| Words and cheaper chat | The sentences for the words of a row are part of the row's text, so they stand in the part that the cache keeps, and a changed word makes it a new text. They go through the masking of secrets with the rest of the row. I put every word of the list on one row, far more than a real row has: all 12 tests of what the chat sends still pass, the row is sent whole, and every further question costs less than a third of before. |
| Words and landing train | The train adds no reason, marker or hold without a sentence. What the sentences say about the package is true for the new package too: a flagged text of a group is left out of it. |
| Cheaper chat and landing train | Only the chat asks something of the prompt cache. Every other request, those of an inspection included, is sent as before; a test holds that. |
| Custom claims and landing train | The new check stays in its own files. No other code reads the sentences of its findings. |
| Group confirm and the new package | A group confirmed without a reason is exported, and its record says that none was given. The client reads the reasons of Ignored and False positive and no others, as the form says. Two tests hold this with the new package, and both pass here. |
| Group confirm and words | No sentence says that a confirmed group needs a reason. |

## Later

1. **A test of the landing train can fail on a slow machine.**
   `tool_phase::tests::the_report_and_the_prompts_are_those_of_the_old_order` failed once here, in a run of 652 tests
   side by side, and passed alone. It waits until the stopped inspection is saved and then resumes at once, but the
   job ends a moment after the save. Then the resume is refused with "An inspection of this project is already
   running". Wait for the end of the job (`finished`) before the resume (`crates/server/src/tool_phase/tests.rs:599`).
   The app is right, and the batch didn't cause it.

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

Not run: the complete server suite and the other click-throughs. CI ran only its light set for this branch, and that
had not finished when I wrote this. So run the full suite before it lands. No model was run.
