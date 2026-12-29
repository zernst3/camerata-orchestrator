Cloud review (text per place 3)
Head: 247405ee711102743e09594369d75ccbfc343ecd
VERDICT: APPROVE

Reviewed: the commit 10d7173e0, against the must-fix and the two later points of the second review.

The must-fix is repaired, and so are the later points. I found no fault that gets lost or rated lower.

## The must-fix

**Both texts are in the report.** Input A: `a` saves a room, `b` runs without authentication, both at line 12, no severity. In both orders the row is high and has both texts. The same at the line of the problem itself.

**The severity no longer depends on the order.** Input B (one entry only rates the place, the other one only writes about it) gives high in both orders.

**My counter-check again,** with Unix and with Windows line ends:
- About 1,300 pairs of entries, in both orders: both texts are always there, and no doubt gets lost. The row is lower than one entry alone only where the other entry or the problem has a doubt, and then it waits for a person. That is the exception we agreed on.
- New: about 700 sets of three entries, each in three orders, with long texts, with umlauts, and with a problem whose written line is off by one or two. The same result, but for the small case under Later 1.

## The later points of the second review

- **The five guards** have tests.
- **The quote decides which place is the problem's own.** The problem written at line 3 with the code of line 2, and an entry for line 3: line 3 has its own row now, with its own text and severity. An entry for line 2 joins the row of the problem.

**Guards switched off, one at a time:** 13 in the changed code. For each of them a test fails.

**Switched off as a whole,** the changed code takes the old way: the quote is looked up only for a problem that has a text at one of its places, and the two saved records of earlier runs match.

**Tests run:**
- 1,656 tests of the server: the agent finder, the conventions, the merge, the severities, the rescan and the stored answers. One fails, `the_session_runs_in_isolation_with_the_room_as_its_folder`, which fails in this container on earlier commits too.
- The command line: the two tests of the saved records and the 14 of `inspect_agent_finder_e2e`. All pass. `cargo fmt --check` passes.
- Not run: the other tests of the server and the command line, the interface tests, `clippy` and any call of a model. How good the texts are, only a measurement can show.

## For the owner

Nothing new. The four questions in section 7 of the design page are still open, with my view of two of them.

## Later

1. **A place that isn't in the file** can end one step lower with three entries than with one: "`e` is an open redirect" alone is raised from low to medium by its words; together with "`b` runs without authentication" it stays low. `write_on_held` compares the row with the text without any entry, not with each entry alone. The row always waits for a person and has all the texts, so nothing is hidden.
