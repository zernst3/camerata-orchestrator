Cloud review (the client package joined with the rescan work, first look)

Head: 307c988a6a6fbb1b96f6069794b004fae58ebea8

VERDICT: CHANGES

The code is 47e6053e2, the last commit changes only the design page. The merge itself is right in all five files. Three cases go wrong where a reviewer's move meets the new way upgrades get their names. The gate lets all three through. Each repair is small.

All rows in my tests are made up (acme-* repositories). "Passes" means that the whole release let the package go, not only the recount.

## The two questions

**Can a decision, a move or a hold get lost or show up under the wrong upgrade?**

- **Decisions:** no. In 600 random packages with 1,111 moves no decision changed and no problem got lost. A decision on the group itself keeps that group.
- **Holds:** no case found. A hold sits on the problem and not on its group, so the join does not touch it. That is by reading, with no test of its own.
- **Moves:** yes. With two repositories a problem goes to the upgrade of the other repository (must-fix 2). After a rescan that raises the version it stands beside the upgrade (Later 1).
- **A reviewer's text** on a group can get lost (must-fix 3).

**Can the gate let a package through that it should refuse?** Yes: must-fix 1 and 2. The check it skips now is the only one that holds the version in an upgrade's name against its instruction.

## Must-fix

### 1. An upgrade is named by an advisory the reviewer ruled out

One repository, three advisories: lodash fixed in 4.17.21, lodash fixed in 15.0.0 and qs. The reviewer moves the qs problem to "Upgrade lodash from 4.17.0 to >= 15.0.0" and rules out the advisory of 15.0.0 afterwards. The package passes and says:

| Fix | What to do |
|---|---|
| Upgrade lodash from 4.17.0 to >= 15.0.0 | Upgrade lodash@4.17.0 to >= 4.17.21. This upgrade closes 2 advisories. |

The client reads two versions, and the one in the heading is a major version nobody needs. The other way round (ruled out first, moved later) the name is right.

**Why:** `name_by_what_is_left` leaves a group alone when its rows ask for different things, so the name from before the ruling stays. `is_named_by_a_person` then tells the gate not to compare it. In the approved package work the moved problem had a group of its own, so the upgrade was named anew.

**Repair:** name the upgrade by the rows that ask for what the group was made for and leave out those of another package that a person put in. The name then always fits, and the gate can compare it again. It should at least compare the version when name and instruction speak of the same package.

### 2. With two repositories a move goes to the wrong one

The names of upgrades do not say the repository, so two repositories with the same package have two groups of one name. `targets` takes the first and `join_by_printed_name` the last, whatever the repository of the problem.

Portal and shop both have lodash, and the shop has qs too. The advisory of 15.0.0 is ruled out in the portal only. The reviewer moves the shop's qs problem to the shop's "Upgrade lodash from 4.17.0 to >= 15.0.0". The package passes and says:

| Repository | Fix | What to do |
|---|---|---|
| portal | Upgrade lodash from 4.17.0 to >= 15.0.0 | Upgrade lodash@4.17.0 to >= 4.17.21. This upgrade closes 1 advisory. |
| shop | Upgrade lodash from 4.17.0 to >= 15.0.0 | Upgrade lodash@4.17.0 to >= 15.0.0. This upgrade closes 2 advisories. (and the note on a major version) |
| shop | Upgrade lodash from 4.17.0 to >= 15.0.0 | Upgrade qs@6.0.1 to >= 6.2.0. This upgrade closes 1 advisory. |

- The portal's upgrade gets a wrong version, though nobody touched the portal. It said 4.17.21 before the move.
- The shop has two upgrades of one name, and the second one is about qs.

In 200 random packages of two repositories 32 had two upgrades of one name in one repository. Without the moves none had.

**Repair:** look for the group of that name in the problem's own repository first, in both functions. A group of another repository is no match. Then the problem gets a group of its own when its repository has none of that name.

### 3. A reviewer's text on a group is dropped without a word

The reviewer moves a lodash problem to "Upgrade lodash from 4.17.0 to >= 4.17.21" and writes "Why it matters to the business" on that group. The text stands in the PDF data and in `csv/tickets.csv`. Then the advisory of 15.0.0 is ruled out. The engine's upgrade gets the same name, the two are joined, and the text is in no file any more. The release passes. The store keeps the text as an old edit, but I found no place in the app that shows an old edit of a group that is gone.

**Why:** the join asks only for decisions on the group (`is_decided`). An edit of its summary, its business reason or its technical reason does not count.

**Repair:** treat a live text on the group like a decision on it, so the group stays. Or carry the text to the group it joins when that one has none from a person.

## Tests to add

- Must-fix 1 in both orders and must-fix 2, each with the names and the instructions of the Fix plan.
- Random packages with two repositories in which problems move. A useful check: the version in each engine's name is the one in its instruction, and no repository has two undecided upgrades of one name.
- A text on a group before the ruling that makes it join.

## What is right

- **The merge:** `conventions.rs` holds both functions, the moves are in `overlay/splits.rs` with the question who split a group off, and the recorded numbers are the ones both sides give together.
- **The recorded outputs:** `before.json` changes by the fingerprint of the workbook and one entry more in the PDF data of each report. No count changes. In `900.txt` four places move by two.
- **The scorecard** adds up: a rule that is not counted as clean never has a gap, so no rule counts twice.
- **"Start with the ones marked First."** and the number behind it: the gate counts it again from the Tasks sheet, the Fix plan and the inspection file. All First, some and none hold, and so does a critical task that is First only for a small fix.
- **A fix that begins with "Flagged as"** passes now. By reading I found nothing else that gets through with it.
- **The newest rescan commit** (3e6eb7922) touches no file of the export.

## Client sentences that differ from the first approval

The design page says that the owner approved all seven on December 28. I can't check that, I only have the page. Three are new since my last review:

| Nr | Before | Now |
|---|---|---|
| 23 | 6 rules: 4 clean, 2 with something reported | 6 rules: 4 clean, 1 with something reported, 1 not counted as clean |
| 25, only some critical tasks are First | The code has critical problems: 3 critical tasks are open and should be done before anything else. | 3 critical tasks are open. Start with the ones marked First. |
| 38, title in the README | Who may see this package | Sharing this package |

The other ones (25 with none First, 30 and the forms of 31) are the same word for word as in package-eight-fixes-3.md. The texts the rescan work brings itself, as "Not counted as clean: ...", belong to its own approval.

## Later

1. **After a rescan that raises the version** the moved problem stands beside the upgrade. qs was moved to "Upgrade lodash from 4.17.0 to >= 15.0.0", the rescan finds an advisory fixed in 16.0.0. The package then has "Upgrade lodash from 4.17.0 to >= 16.0.0" and "Upgrade lodash from 4.17.0 to >= 15.0.0", and the second one is about qs. The same happens when a ruling is taken back. It was so in the package I approved, and the reviewer sees both groups in the app, so it doesn't hold this back. It is the most likely one of this list to reach a client. The cure is to keep which upgrade was meant and not only its name.
2. **A decision on the Fix of one repository** does not keep a group whose problems are in two. `is_decided` looks for the id without the repository. The decisions of the problems stay, only the record on the Fix has no Fix any more.
3. **An upgrade whose own advisories are all ruled out or moved away** takes the name of the package that was moved into it, so the name the reviewer chose is gone. What is left to do is said rightly.
4. **An upgrade with another package in it** says "Upgrade lodash@4.17.0 to >= 15.0.0. This upgrade closes 3 advisories." and does not name qs. Its version stands on the Dependencies sheet. The reviewer said that one upgrade solves both, so it is no wrong statement, but a line on the second package would help.

## What I ran, and what not

- The author's random test with 400 packages and mine with 300 packages, 300 sets of advisories and 400 sets with moves (200 of them in two repositories): none refused.
- The tests of the gate, the export, the workbook, the review tree, the moves, the dependency groups, the rescan, the comparison of app and server and the progress table: 2,811 pass (some count in two groups). One fails here because I run as root, and it does so on the base too. Ten end-to-end test files of the package: 113 pass.
- GitHub is green for the code commit 47e6053e2, the light set too. For 307c988a6, which changes only the design page, it still ran.
- Not run: the PDF as pictures, the app's click-throughs, the full-size rehearsals and anything with a model. Not read: the later repair of the rescan side (060dffa47).
