Cloud review (Group severity)
Head: 489236853af1aa586dfd351efb5dd5129f0ef51a
VERDICT: APPROVE

# One severity for a whole group: review 2

Branch `claude/eager-thompson-gbkcu7`, the difference since f94fe685aa3588c7b28c7ddda6b7b69edb2f093b and the
three must-fixes of `group-severity-1.md`. All three are repaired. No new must-fix.

## The must-fixes

### 1. A group decision covers critical rows that its sender saw as low: repaired

- **The four steps of review 1**, for the whole group and for one row: 409 `members_changed`, nothing is
  written, both rows keep the decision they had.
- **Random reviews with old screens:** 300 reviews in which 364 decisions named severities from an earlier
  moment. My model says which of them must be refused. 51 were, exactly those. No row got a decision
  while it was critical or high and had been shown less severe.
- **In the whole app:** the group is confirmed, set to low, the form for false positive is open, another window
  takes the severity back, then Commit. The message names five rows ("src/orders/repo.rs:42 is high now and
  was low"), counts the rest and says that nothing was changed. No record was written.
- Rows that are kept out anyway cause no false refusal: every other decision in the random runs went through.

### 2. After a rescan the severity counts for another group with the same number: repaired

- The example of review 1 (five rows, the groups numbered the other way round): the decision on the new group 1
  writes d and e and leaves a alone. The severities of a and b stay.
- A form that was opened before the rescan and is saved after it is refused, because its rows are in another group
  now. So the server's own stamp of the inspection can't tie a severity to a wrong group.
- The export doesn't read the tie. It works from the severity on the row, which is the same as before.

### 3. "Undo the decision on the group first, then the severity" can't be done: repaired

- The author's click-through does both steps from the group's pane without the Undo bar. It passes here.
- Two severities on one group, one after the other: the pane offers the later one, after that the earlier one,
  then nothing. A severity on the whole rule stands in the rule's pane, the one of the group in the group's.
- Another window took it back first: the press is refused, and the pane shows the group as it is.

## What else I checked

- **The random reviews of round 1 again**, 300 new ones on current screens: no difference between my model and the
  table, the holds and the decisions. In both runs together 511 packages were built, with the severity and the
  reason of the table on each row.
- **Two requests at once**, 60 times: one of them was always refused, nothing was half written.
- **An older record** without the new fields behaves as before.
- **Author's tests here:** 13 of the group severity routes, 4 click-throughs, 7 of the path guard, 1,507 of ui-core, 303 of the
  shared types and 186 of the table screen pass. Of the server's tests on edits, decisions, gate and view
  1,413 pass and one fails, `the_gate_refuses_the_operators_home_directory_on_every_surface`. It fails on
  this machine at older heads too, because of its home directory.
- **GitHub at this head:** format, clippy and the two small gates are green. The tests of the changed crates were
  still running when this was written. Please wait for them before this lands.

## Later

- **A double click on "Take the severity back"** does the step and then shows an error: "edit group-edit-000004 is
  already discarded". The same words come up when another window was first. They carry an internal number and
  read like a failure. "This severity was taken back already." would do.
- **The refusal after a rescan** still says "then Take the severity back", and that button is gone by then. I got the
  answer only through the route: the app has no button after a rescan that asks for it, except an Undo bar
  that is still open from before.

## For the owner

- After a rescan a severity that was set on a group is each row's own. A later decision on that group leaves all of
  these rows alone, and the severity is changed row by row. That hides nothing and the user guide says it. With a
  large group it's a lot of presses.
