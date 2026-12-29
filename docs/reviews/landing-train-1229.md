Cloud review (landing train 1229)
Head: c94dd6344f727e7bdadff9a546c160c05f6a53ed
VERDICT: CHANGES

One must fix: a test of the rescan overflows its stack since the inspection after the fixes joined, which aborts
the test run. The repair is one line in the test. The joins themselves are right: nothing that a user or a client
sees is wrong.

## Must fix

1. **`rescan_moved_calls_tests::two_places_of_one_problem_go_to_two_calls` aborts with a stack overflow.**
   It happens in every run here, at 465bfcb3a and at c94dd6344. At bc9d45648 the test passes. Neither piece shows it
   alone: the test comes with the rescan, the larger futures come with the inspection after the fixes.

   | State | Smallest stack that is enough |
   |---|---|
   | bc9d45648 | between 1900 and 1950 KiB |
   | 465bfcb3a | between 2048 and 2100 KiB |
   | c94dd6344 | between 2048 and 2100 KiB |
   | c94dd6344 with the repair below | 1400 KiB or less |

   A test thread has 2048 KiB. CI has not shown it at 465bfcb3a: partition 1 did not run this test there, and
   partition 2 was cancelled.

   **Repair:** in `crates/server/src/client_source/rescan_moved_calls_tests.rs:43`, box the future as the tests
   beside it already do: `let Played { rig, mut still, .. } = Box::pin(rescanned(story)).await;`. I tried it.

   **The app is not affected.** Read at the moment of the overflow, about 1.3 of the 2 MiB are the test's own
   futures, one inside the other (`play` three times in one test, `rescanned`, `change`). The job of the app is
   boxed. Boxing `find_repo_in` in `find_repo` instead is not enough.

## Later

1. **Before "Inspect changed code" is switched on: the review room lost its own masking for the files that only
   this feature serves.** `Room::build_serving` (`ai_audit/agent_finder/room.rs`) masks the files in `shown`: the
   part, what it imports and what imports it. That is right for a full inspection. With `Serves::EveryFile` the room
   also serves every other file, and those are not in `shown`. A probe built such a room from raw text: the made-up
   secret of an unrelated file is served as it is. On 54a002cfa alone it was masked. **Nothing leaks today**, because
   both callers mask the files first. But the sentence "a room built from raw text still serves no credential value"
   is not true for it any more. Let `shown` hold all files with `EveryFile`, and give
   `a_room_from_raw_text_is_the_room_from_masked_text` that case too.
2. **No test holds the package and the inspection after the fixes together.** What I probed is right (see below), but
   only my throwaway probe says so. The random packages of `random_packages.rs` are a good place: call
   `reinspection::delivered::freeze` on each, and release each once more with an earlier inspection named.
3. **"Needs client confirmation" is now "to fix" in the report after the fixes too.** The package calls such a row
   `AwaitsClient` instead of `Ignored`, so `agreed_not_to_fix` no longer takes it as agreed. That is right and fits
   the package, but it comes from the new name alone. A test should hold it.
4. **Before "Inspection after the fixes" is switched on:** the package now says that the client may share it and who
   may rely on it. The PDF after the fixes says neither. Decide whether it should.

## The commits

| Commit | Result |
|---|---|
| bc9d45648 | Its tree is my own merge of 8ae0b9224 and cc5cc085d. |
| 465bfcb3a | Its tree is my own merge of bc9d45648 and 54a002cfa. |
| 6bbbdfd96 | The entry is right. `one_figure_tests.rs` only names a script as the installed `claude`. The five banned texts are those of the files beside it, and `Command::new` covers every way to start a program. |
| 83c1a932a | Its tree is my own merge of 6bbbdfd96 and e9ce1c799. |
| c94dd6344 | My own merge of 83c1a932a and 39f1b1f58 differs in two places only: the README conflict and the constant `TICKETS_CSV` in a test. Both are solved right. |

## What I checked

- **Both features off, second commit.** 187 tests of inspections, rescans, stop and resume and tools first, each run
  on bc9d45648 and on 465bfcb3a, with every request, every brief with its room, and every saved inspection recorded:
  4,894 records. 186 tests recorded the same on both, apart from times, random ids and the order of maps. The last one
  is the test above.
- **Both features off, client package.** 40 random packages, each made on 39f1b1f58 and on c94dd6344: all 960 files are
  the same, apart from the commit id, times and the hashes that follow from them.
- **Package and inspection after the fixes.** The rows of 80 random packages can all be kept as delivered, and their
  counts agree. With an earlier inspection named, the gate lets 80 of 80 go, and only the README, `inspection.json` and
  `manifest.json` change. The README has the line about the earlier inspection, an empty line, then "Sharing this
  package".
- **Questions of a rescan in a package.** The same 80 packages held questions with the notes `earlier-place` and
  `earlier-line`. No file of a package holds either, and the rows can be kept.
- **Read, no fault found:** the order of tools and AI calls; stop and resume with the saved stages; "Start again" for a
  run with an earlier inspection; the rescan's questions against the statuses after the fixes (a difference between two
  parts of the app is never "gone" from one end); the cost of a changed code run, which has an estimate of its own and
  uses nothing that the one cost figure changed; the list of bookkeeping keys.
- **CI at 465bfcb3a** failed in three tests of `model_input_guard`. 6bbbdfd96 is for them.

## Not finished yet

- The complete server suite at c94dd6344, with the repair above, is still running here. I add its result.
