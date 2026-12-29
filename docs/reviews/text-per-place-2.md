Cloud review (text per place 2)
Head: d1817b385391c3560fefe40d2fb7959612796465
VERDICT: CHANGES

Reviewed: the two commits after 855017325, against the three must-fixes of the first review.

The first two are repaired. The third is too, but for one case: when a line is listed twice and both entries are rated alike, the second text is thrown out of the report. One small change is left.

## Must-fix

### 1. Of two texts about one line that are rated alike, only one reaches the report

An entry names a severity only when it differs from the problem. So two entries for one line are rated alike as a rule, and that is the case that loses a text.

**Input A.** The problem is medium: "`a` saves a room", line 2. Its places list line 12 twice, without a severity:
1. "`a` saves a room"
2. "`b` runs without authentication"

| Entries for line 12 | The row at line 12 |
|---|---|
| Only the second | **High**, "`b` runs without authentication" |
| Both, the second one first | **High**, "`b` runs without authentication" |
| Both, in the order above | **Medium**, "`a` saves a room" |

In the last case nothing in the report says that `b` runs without authentication. Only the operator's notes have it. The severity also depends on the order in which the agent wrote the two entries.

A text that is rated *lower* is kept: it follows the first one in the same row. So the weaker statement stays and the equal one goes.

**The same happens at the line of the problem itself.** An entry there that names another fault and no severity goes to the notes only.

**Input B.** The problem at line 2 is low by the agent and high by its words, "`b` runs without authentication". Line 12 is listed twice: once with `"severity": "medium"` and no text, once with the title "`d` might be fine" and no severity. Each entry alone gives a high row. Both together give a medium one, and nothing holds it for a person.

**Place.** `place_texts.rs`, `join`:
- The branch `is_as_severe` returns the text for the notes. It should go behind the first text, as a lower one does. Then a repeat in other words costs a sentence, but no fault is lost.
- Input B: once one entry names a severity, the row is no longer kept as high as the text of the problem makes it (`write_on`, `own.severity.is_none()`). It should be kept when one of the two entries named none.

**Test.** Both inputs, in both orders. Better still a counter-check: the row of two entries is never rated lower than the row of either entry alone, and has the text of both. The one exception is a doubt: an unsure row isn't raised for its words, and it is held for a person. My own run of it with about 1,300 pairs found these cases and no other loss. `a_second_text_that_is_as_severe_goes_to_the_operators_notes` holds today's behavior and has to change.

## What holds

**Must-fix 1 of the first review.** The three places with `save(row);` keep their own "sure" or "unsure", their own reason and their own note about the severity, through the merge and through "Rescan changes". Line 12 stays high. The same with Windows line ends.

**Must-fix 2.** The three close places stay three rows with their own texts and severities. Places that say the same still become one row. When a check reports the same line, the joined row keeps the finder's fix and effort.

**Must-fix 3.** Repaired are: the line that is not in the file, the missing line, the line written as text, the place outside the agent's part, two entries with different end lines, and the entry for the line of the problem itself when it is more or less severe. In my tests no doubt got lost.

**Switched off.** The changed code takes the old way in each place, no row gets the new mark, and the two saved records of earlier runs match.

**Guards switched off, one at a time:** 22. For 17 of them a test fails. The other five are under Later 1.

**Tests run:**
- All tests of the server's library. 4 fail, and the same 4 failed in this container before this piece:
  - `the_session_runs_in_isolation_with_the_room_as_its_folder`
  - `a_link_inside_a_mirror_is_removed_not_followed`
  - `after_a_delete_no_copy_of_the_clients_files_remains_under_the_state_folders`
  - `the_gate_refuses_the_operators_home_directory_on_every_surface`
- 16 more failed in the long run, because I built the test program anew while it ran and some tests start that file again. Run again afterwards, all 16 pass.
- The command line: the two tests of the saved records and the 14 of `inspect_agent_finder_e2e`, with the one for a resumed run. All pass.
- Not run: the other tests of the command line, the server's integration tests, the interface tests, `clippy` and any call of a model.

## For the owner

Four questions stand in section 7 of the design page. My view of the two new ones:
1. **"The reviewer wrote about it: ..."** at a place that can't be found: the wording is clear. I would keep it.
2. **The headline of a task for one problem at three places:** the headline of the problem is better. "And 2 similar problems" says three problems where there is one.

## Later

1. Five guards can go without a failing test:
   - a row's own notes come before those of a row that it took in
   - a row that took in another one gets the notes of that one
   - two different reasons for a doubt are both kept
   - the hint for a place outside the part names the doubt
   - the severity of a place that can't be found stays within the limits of the rule
2. The agent's line for a problem can be a little off, and the quote decides later. When it writes line 3, the quote is at line 2, and an entry of its places names the real line 3, then that entry is taken for the problem's own line. Its text and its severity end at line 2, and line 3 has no row. Nothing it wrote is lost, but it stands at the wrong line. Must-fix 2 of "Always wrong way 1" has the same cause, so one repair could serve both.
