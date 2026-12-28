Cloud review (decisions later points)
Head: 663300d3bb08a93adfe82a3a70ff328f6087cc28
VERDICT: APPROVE

**Must fix: nothing.** The export from **Saved inspections** now reads the decisions first, and I found no way to decide a critical or high row unseen. Four points for later are below. Two things matter when landing it: join by cherry-pick, and take the recorded file from feat (questions 5 and 6).

## The questions

**1. Export from Saved inspections**

*Without a decision, or with one of another project?* Not for the latest inspection. The export goes out only after the saved draft, the open project and the store were read. Each of these steps is held by a test: I broke seven of them one at a time, and each time at least one of the branch's five new tests failed.

*With the wrong decisions for an earlier inspection?* In one rare case, see "Later" 1.

*Blocked for good?* No, but the way out is not on that screen:

| Case | What happens |
|---|---|
| The server refused a waiting decision (row or group) | Every export there is refused. The screen shows neither the reason nor "Take back". On the results screen the button is there. After pressing it, the export under Saved inspections is told of nothing and goes out |
| The refused row was decided again elsewhere | The export goes out |
| The refused group's rows were each decided again elsewhere | Still refused, until the group decision is taken back |
| The server has another project open | "Export again in a moment" on every press, until the project is opened again |
| The saved draft is unusable | It is said, and the export goes out |

The results screen comes back when the project is entered again, because the saved draft restores it (read in the code, not run). By reading, everything this step asks goes to the app's own server, so a flight without a network does not block it. I did not run it with the network off.

**2. A critical or high row decided without being shown?** I found no way.

- On the real routes, a critical or high member that was decided by name is never offered after a place decision ("kept" is empty), whether it was confirmed or ruled out.
- A medium member that was offered and then raised to high is not replaced by "Apply to them too", even when the request claims an old severity.
- Without the server's severity in the page, the branch's server test fails.
- `place_plan` can leave the severity from `place_members` out and all 35 `tree::place` tests still pass, see "Later" 4.

**3. Does the test for reading again fail without the reading?** Yes. With `is_members_changed` taken out of the condition in `cockpit/tree.rs`, `after_a_refused_apply_to_them_too_the_table_is_read_again` fails. With it, it passes.

**4. The author's two choices**

- *An unusable draft is said and the export goes on:* right. Refusing would block for good, because nothing on that screen repairs the draft. It is said on every export I pressed.
- *An earlier inspection waits for nothing:* right as the rule, since what waits nearly always belongs to the latest one. It has the gap in "Later" 1.

**5. The failing server test.** The author is right that it fails on this head, and nothing has to be written again.

| Code | Recorded file `export_faults/900.txt` | Result |
|---|---|---|
| This head | its own | fails |
| This head | the one of feat | passes |
| Joined with feat (f6614bb1b) | the one of feat | passes |

Recording again on this head gives exactly the file feat has, byte for byte. Only three lines differ (line numbers and a count). So take feat's file.

**6. Joining.** A plain `git merge` conflicts with both, because the earlier parts landed there as squashed commits and git takes an old common base:

| With | Plain merge | Only this branch's own change |
|---|---|---|
| feat, f6614bb1b | 7 files in conflict | no conflict |
| PR 1857, 7228a2d5f | 26 files in conflict | no conflict |

For feat, "own change" means everything since c8721ac9; for PR 1857, everything since 0b105f18a. PR 1857 already contains feat. The simple way is to cherry-pick 4213a2ba and 356de9df onto 7228a2d5f. That gives the same tree as the join I tested (47f8860b). Nothing of the join was pushed.

## Later

1. **An earlier inspection can miss a decision that belongs to it.** A decision was pressed before the next inspection ended, but its request arrived afterwards. The server keeps the time of the press. Tried on the server: before the request arrives, the earlier inspection's export has no decision in force; afterwards it has this one. The screen says nothing about it when exporting the earlier one. If the decision is undone after that, it stays in force for the earlier inspection. It takes a decision that waits across the end of an inspection, so it is rare. A way out: tell the server what waits with the time of its press, and let it refuse only what falls before the cutoff.
2. **Say on Saved inspections why an export is refused, and offer the way out there.** The refusal says "fix what is refusing it", but the reason and "Take back" are only on the results screen.
3. **"Export again in a moment" is not true when another project is open.** Say that the project has to be opened again.
4. *(Wrong, corrected in `saved-inspections-refusal.md`: the test does fail. My break was not in the program I ran. The same goes for the last point under question 2.)* **A test for the severity in `place_plan`.** No `tree::place` test, the new one included, fails when the severities of `place_members` are left out there.

By reading only: **Start over** in the project dialog clears the saved draft. After a restart, a decision that waits only in that draft goes with it, while the dialog says "your decisions stay". This is older than the branch and belongs with the new design page about waiting decisions.

## What I ran

On this head:

- The five tests in `off_screen.rs`, with seven deliberate breaks, one at a time.
- The three "Apply to them too" tests, with and without the reading.
- The 35 `tree::place` tests, with and without the severity of the members.
- The server test for the severity of a member, only with the severity taken out.
- The test of question 5, with both recorded files.
- `cargo fmt --check`: clean.
- My own cases for the tables above. They are not pushed.

On the join with PR 1857 (tree 47f8860b):

- The whole screen suite (bin): 2,396 of 2,396.
- `camerata-ui-core` lib: 1,491 of 1,491.
- `no_decision_lost_e2e` 17, `group_decision_keeps_own_e2e` 10, `package_same_as_table_e2e` 19: all passed.
- Server unit tests of decisions, review view, release gate and earlier export: 962 passed, 1 ignored.

On the join with feat: only the test of question 5.

Not run: clippy, the click-throughs, the other server tests, the pixel comparison, and the app itself on a machine without a network.
