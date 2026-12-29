# Client package on the rescan work: review 2

Head: 39f1b1f58503d9ef8caa14bd536025ae33158145 (`claude/package-on-rescan`). Compared with
307c988a6a6fbb1b96f6069794b004fae58ebea8, the head of review 1.

VERDICT: APPROVE

Nothing in the package is wrong for a client any more, and no decision and no text of a reviewer is
lost. **One test is red on GitHub, and it has to be green before the merge.** It concerns the code of a
test and no file of the package, so it is no must-fix of this review and needs no third one:

- `package_paths_guard::no_package_path_is_spelled_outside_the_paths_module` fails for line 307 of
  `crates/server/src/release_gate/package_fixes_tests/moved_upgrades.rs`. The new test writes
  `"csv/tickets.csv"` out. `camerata_api_types::package_paths::TICKETS_CSV` is the constant for it. It
  is the only failure of 24,485 tests in GitHub's light set, and it fails here in the same way.

## 1. The must-fixes of review 1 and the fourth repair

| Point | The example, on this head | |
|---|---|---|
| 1. An upgrade kept the name of an advisory that was ruled out | lodash with one advisory fixed in 4.17.21 and one in 15.0.0, the qs problem moved in, the 15.0.0 one ruled out: "Upgrade lodash from 4.17.0 to >= 4.17.21", "Upgrade lodash@4.17.0 to >= 4.17.21. This upgrade closes 2 advisories." Same result whether the move or the ruling came first | repaired |
| 1. The gate no longer compared such a name | It compares it again. Only a group that an older build stored with several upgrades in it is left out, once a person moved something there | repaired |
| 2. A move went to the other repository's upgrade of the same name | Moved in the shop, in the portal and in both: each problem is in the upgrade of its own repository | repaired |
| 3. A text on a group was dropped when the group was joined | The group stays, and its text is in the PDF data and in the tickets file, before and after the ruling | repaired |
| 4. With nothing of its own left, an upgrade took the name of the package moved into it | lodash ruled out, one of two qs problems of one upgrade moved in: it is back in its own upgrade, "closes 2 advisories". With a decision on the group it stays there and keeps the decision. With the ruling taken back it stands under lodash again | repaired |

**Random reviews, my own**, all with moves to names of upgrades, rulings and decisions. The first line
has two repositories and also texts and decisions on the groups themselves:

| Run | Refused by the gate | Other results |
|---|---|---|
| 600 (1,423 moves) | 0 | no group with two repositories, no text lost, each of the 1,257 names of an upgrade is the highest version its open advisories need |
| 300, two repositories | 0 | no problem lost, no decision changed. Before the repair 32 of 200 had two upgrades of one name in one repository, now 4 of 300 (see Later) |
| 300, one repository | 0 | no problem lost, no decision changed, 1 with two upgrades of one name that nobody decided on |
| 300, other kinds of advisories (no fixed version, through a parent package) | 0 | |

The author's own 400 random packages: none refused. In the second 300 of the first line I followed up
each text that is in no PDF data. All 42 stood on a group whose every problem was ruled out, so the
client has no such task.

## 2. The merge

I made both merges again from the same parents. e72e2040d (c3bfa9cd5 with 8ae0b9224) gives the same
files to the byte, and there was no conflict. So does 7bd921a1f. The list of bookkeeping keys has 57
entries, all different, and the list in its test has the same number. The new one is `earlier-place`.
The new test looks for it in every file of the package and in every part of the workbook, with both
values, and passes.

## 3. The sentences a client reads

No sentence is new and none has other words. I compared every text in the changed code outside the
tests. One known sentence can name another version than before: where a person put several packages in
one upgrade, "Add an override for <package> to >= <version>." now names the highest version the whole
upgrade needs. That is the version in the name of the fix.

So nothing here waits for the owner's yes.

## 4. The later points of review 1

None got worse.

| Point | Now |
|---|---|
| A rescan raises the version and the moved problem stays under the old name | The same: "Upgrade lodash from 4.17.0 to >= 15.0.0" beside the new ">= 16.0.0", with the instruction for qs under it. On the design page with a repair |
| A decision on the fix of one repository does not keep a group with problems of both | The same. Each problem keeps its decision and goes to the upgrade of its own repository |
| An upgrade whose own advisories are all gone takes the name of the moved package | Better: the problem goes back to its own upgrade when there is one |
| No line names the second package in an upgrade | The same. It would be a new sentence |

## Later

- **Two upgrades of one name are still possible** in one repository when two upgrades have nothing of
  their own left and the package moved into both has no upgrade of its own any more: 5 of 600 random
  reviews. Each has the right version and the right number of advisories, and nothing is counted twice.
- **A name from the other repository.** Moving a problem that needs 15.0.0 to "Upgrade lodash from
  4.17.0 to >= 4.17.21", a name only the other repository has, now makes a group of that name. Its
  instruction says ">= 15.0.0". The name is the reviewer's own choice, so the gate does not compare it.
  Offering only the names of the problem's own repository would prevent it.
- **Requests of an older app.** With no decision in the store and the rulings in the request, a moved
  problem can end in another group than with the same rulings from the store: 71 of 497. None was
  refused. I did not check whether that was so before this work.

## What was run

- `camerata-server` library, the parts for the package, the review, the decisions, the rescan and the
  sources: 4,109 pass. 28 fail on this machine: one refuses a home folder and this machine runs as
  root, and 27 delete files of a source. The same 27 fail here on the older head, and GitHub passes all.
- Ten end to end files on the package and the decisions: 98 pass.
- GitHub for this commit: format, clippy and the small checks are green, the light set has the one
  failure above.

Not run: the test with 30,000 places, the click-throughs of the app and the full suite of the merge. I
did not review the rescan work itself.
