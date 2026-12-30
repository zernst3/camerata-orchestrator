Cloud review (Usable settings 1)
Head: 6f4ca6cf99a6b50f7a8fbebde8a3273ce8b6cc14
VERDICT: CHANGES

# Settings and schedules, first marker

Much is right now, and the unchanged apps are quiet. Two of the five points don't hold yet: a new rule reports correct apps for certain (point 1), and about half of the planted faults are certain (point 2). The earlier looks with their numbered causes are in `usable-settings-0.md`. The numbers go on from there.

Eleven real apps, each run unchanged, with all faults, and with all look-alikes. The last three were never named or used before this review.

| | First 5 apps, at the start | First 5 apps, now | 3 further apps | 3 new apps | All 11 |
|---|---|---|---|---|---|
| Planted | 24 | 24 | 11 | 12 | 47 |
| Reported for certain | 0 | 8 | 8 | 8 | 24 (51 of 100) |
| Can't tell, or left to a person | 11 | 12 | 2 | 3 | 17 (2 of them left to a person) |
| Passed over without a word | 13 | 4 | 1 | 1 | 6 |
| False reports, 39 look-alikes and the unchanged apps | 0 | 0 | 0 | 0 | 0 |
| Can't tell on the unchanged apps, as the program counts | 34 | 10 | 6 | 0 | 16 (1.5 for each app) |

Outside this table: **4 more correct copies of real apps, 1 reported for certain, and 19 correct small apps, 9 reported for certain** (cause 27).

## The five points

| Point | Holds? | |
|---|---|---|
| 1. No false report | **No** | None on 99 unchanged packages of real code, and none on the 39 look-alikes. But cause 27 reports a correct and common way of writing |
| 2. 8 of 10 for certain, none passed over | **No** | 24 of 47, and 6 without a word |
| 3. Fewer than two "can't tell" for each app | Yes | 1.5 on the eleven apps, 27 in all on the 99 packages |
| 4. What can't be read is said | Mostly | A language that isn't read has its line. A name on a page may be passed over in silence, cause 28 |
| 5. Time | Yes | 0.05 to 3.1 seconds for settings and up to 0.6 for schedules, as at the looks before |

The tests of the crate pass (4,958 and the smaller sets, 5 ignored, none of them by this work), and clippy is clean. No test was switched off.

## First: correct code that is reported for certain

**27. Another word in a file that starts the app is taken as proof (`is_proof` in `compare.rs`).** Details and examples are in the seventh look of `usable-settings-0.md`. In short, the pair must stay open, or go to a person, when

- code or a start script goes through all settings and takes `_FILE` off the end of each name. **This is the usual way to hand over secrets with Docker.** One of the four real app copies has it in its start script, and is reported;
- the same block is given to another service with a foreign image;
- the service is built from a folder whose Dockerfile doesn't hold the code that reads the name;
- the Dockerfile stands on an image of the own company;
- a settings class splits names at a sign (`env_nested_delimiter`).

The design page says why this was thought to be safe: "such code may set the name that is read, and still nothing uses the one that stands in the example". For `_FILE` the last half isn't true. The loop uses the name, it just doesn't spell it.

**The 1,502 unchanged apps can't show this.** They are published packages, and those rarely contain the files the rule is about. Of the 99 packages here, 6 have a compose file, 10 a Dockerfile and 3 an example file. So "no false row" is good news for the code readers and says little about compose files and Dockerfiles. Until full checkouts can be used, correct look-alikes have to be written for each rule about these files.

## Then: why faults aren't certain

23 of 47, by what they have in common:

| Kind of fault | Not certain | Of these without a word |
|---|---|---|
| Renamed in the code, and the example keeps the old name (cause 16) | 6 | 4 |
| Another or a shorter name in a compose file or a Dockerfile | 7 | 1 |
| Another word in an example file | 4 | 0 |
| An address in a schedule, behind a rule that sends addresses elsewhere (cause 15) | 3 | 0 |
| Another word in a README | 2 | 1 |
| A needed setting that only one part of the program loads | 1 | 0 |

- **16 is the largest and hides the most.** The design page gives 27 changes without a word for this kind, and calls many of them no faults. Four of the six here get no line. The old name often still stands somewhere as a constant, a key or a text. The author's choice A ("can't tell" while the old name may still be used) is the right one for *certain*. But it says "these places still have a line", and that isn't so yet. **An example name that no code reads needs its line whenever it isn't surely used, also when the word stands elsewhere.** That alone would take 4 of the 6 silent ones away.
- **28. A name on a page is silent once the example has the right one (new).** With `SHOP_AUTH_SECRET` in the code and in the example, a README that says `export SHOP_AUTH_TOKEN=...` gets no line at all, in a block or in a list. A name that has nothing in common with any other gets none either. In an example file or a compose file the same name gets "names it, and no file we read uses it". The page should say so too, when it is a page of the app. Without an example file it is certain, and rightly.
- **29. A setting of another program counts as one that sets the app's (new, the reason isn't true).** The example has a wrong name for the password of the database. The right one stands in the compose file, but in the service of the database, with a foreign image. The line says that this place "may set it". It sets nothing for the app. A value for a service with a foreign image, or for a service that isn't the reader's, should not hold a pair open. This is the other side of cause 27: both need to know which service a line belongs to.
- **24, the open half.** A name with the word of a tool still disappears without a line when it isn't one wrong letter: `URI` for `URL`, a word more or less, another order. The code reads a setting with the same first word, so the name is one of the app's.
- **An address behind a rule** has a true reason and names the schedule now. A rule with a fixed target, or one whose pattern can't fit the address, need not hold it open.

## What is better than at the start

No fault was certain at the start, and now 24 are. The counts on the unchanged apps fell from 34 to 10 on the first five. The two kinds of false reports of the fifth look, two settings one letter apart, names of tools in a Dockerfile, parts that somebody chooses, and batch files are repaired, and every control with a real mistake is still found. Doubts name both places. The author's own numbers (77 to 81 of 100) come from random changes of names that are already compared. The faults here also hit names that aren't, and that is most of the difference.

## What to do first

1. Cause 27, with a correct twin for each of the five ways. Don't take the rule away: its controls are right.
2. The missing lines: 16, 28, and the rest of 24. After that nothing here is passed over.
3. Cause 29, and with it which service a line belongs to. It decides most of the 7 in compose files and Dockerfiles.
4. Then the certain side of 16: one letter is done, the rest needs a proof that nobody uses the old name.

## For the owner

The two choices on the design page are put fairly. For the second one, A seems right to me too: 29 new certain rows on unchanged apps, most of them false, would break point 1. But then renamed settings will not reach 8 of 10, and point 2 has to be reached with the other kinds.

## Not checked

No app was started. Whether a report is true was read in the code. The 1,502 apps of the author were not run again here, only the 99 packages. The compiled folder of one app was moved so that it is read. The small apps show what the check does with a way of writing, and not how often it occurs.
