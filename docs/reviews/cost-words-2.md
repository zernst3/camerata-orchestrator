Cloud review (cost words 2)
Head: ed57adf254fd2ad021f33cfcf9f80524691f811a
VERDICT: APPROVE

Reviewed: the difference to 5a7af4602 as far as it is about the cost words (d9b5b6650 and the page change in ed57adf25), and my must-fix of the first round. The commits about the row conversations on the same branch were not part of it.

## The must-fix is repaired

- **A run through Claude Code** now says: "It ran through Claude Code. A subscription covers this within its limits. With an API login or usage credits it can be billed." That is true for every way the program can be signed in.
- **A mixed run** (for example one resumed on the API) says the same about the part that ran through Claude Code.
- **The user guide, the technical page and the design page** say the same. I searched the texts of the app, the command line and the guides for another promise that a run on the subscription costs nothing and found none.
- **Only the words changed.** The way the backend is read from the calls, the amount and the words for the API, a batch and a run without that record are as they were.

The name `PaidBy` became `RanOn`, which is what the figures really tell.

## Guards

Eight switched off, one at a time, and a test fails for each: the two old sentences put back, the warning "it can be billed" left out of each sentence, a mixed run taken for a whole one, a run through Claude Code taken for the API, a run without a record taken for the API, and the batch in the price of a cache write.

## Tests run on this head

- All 1,509 tests of `camerata-ui-core`, and `cargo fmt --check`: pass.
- The 663 tests of the inspection screens: 645 pass. The other 18 (folder pickers and one export) fail in this container as root and pass without root's rights.
- Not run: the server except for the one test below, the command line, the click-throughs, `clippy`, a real run.

## Must fix

None.

## Later

1. **"1.25x" with `CAMERATA_ANTHROPIC_CACHE_TTL_1H` switched on** is still wrong. The design page now says so openly, and the switch is in no guide.
2. **Not from this piece: the test that runs out of stack.** I can confirm it on this head. `rescan_moved_calls_tests::two_places_of_one_problem_go_to_two_calls` aborts the whole test program with the usual 2 MB in a debug build, and passes with 3 MB. Nothing in the repository sets a larger stack for it, so a server test run can end there without a result for the tests after it. Whoever has the landing batch should give it more room or put the large futures on the heap. A debug build of the app has threads of the same size by default; I did not check whether a real rescan gets that deep there.
