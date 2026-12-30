Cloud review (cost words 3)
Head: 31113185cae4842c2456b6007272d5137e69fda8
VERDICT: APPROVE

Reviewed: the difference to ed57adf25 as far as it is about the cost words. That is one row in `docs/design/engine-finder-removal-ledger.md`. No word on a screen and no figure changed since the second round.

## The row is right

- `every_caller_the_sweep_finds_has_exactly_one_ledger_row` fails without the row and names `one_figure_tests.rs`. With it all 10 tests of the ledger pass.
- What the row says is true: the test it names is there, the file has 498 lines, and `places_of` and `assert_one_new_figure` have the branches for the Engine finder.
- It is the same text as in batch 3 (df623dcad), so the two can be joined without a conflict.

**My second round missed this.** That head had the same red test, and I approved it. The review said that the server was not run except for one test, but a red test of the piece itself should not have passed me. So this time I also ran other tests that read the whole repository.

## The other commits on the branch

- 6b171fa3f gives the four threads of `no_question_brings_the_file_of_a_deleted_project_back` a short pause. What the test checks is unchanged. Run alone ten times, it passed each time in under a second.
- 530915247 belongs to the row conversations and has its own review. I only ran its tests.

## Tests run on this head

- The ledger, and nine more server tests that guard the repository's code and lists: pass.
- The server's tests of the row conversations and of deleting a project, and the interface's tests of the row conversations and of the one figure: pass.
- All tests of `camerata-test-env` and `camerata-llm`, the four small guards of the interface, the provider guard of the core, six guards of the client texts and of the documentation, and `cargo fmt --check`: pass.
- Not run: the rest of the server, of the interface and of the rules, the command line, the click-throughs, `clippy`, a real run.

## Must fix

None.

## Later

1. **"1.25x" with `CAMERATA_ANTHROPIC_CACHE_TTL_1H` switched on**, as in the second round.
2. **Not from this piece:** `rescan_moved_calls_tests::two_places_of_one_problem_go_to_two_calls` still runs out of stack in a debug build and ends the server's test program. Until that is repaired, tests after it can be red without anybody seeing it, unless the run has a larger stack (`RUST_MIN_STACK`).
