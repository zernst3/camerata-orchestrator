# Cloud review (faster export)

Head: a7da30429e76bf4759f1f63bd906848f83140c57

VERDICT: CHANGES

Only the commits since 09523b49f. The gate is as strict as before, the package is the same and the export
is three to four times as fast in my runs too. One thing in the export panel has to change first, and it
is small.

## Must-fix

### 1. The refusal of an old inspection stands under a new one

**Where:** `crates/ui/src/cockpit/scan/running_export.rs`, `Exports::of`. The app now holds what the last
export said, by project and inspection. The latest inspection has no id there (`None`), so the next
inspection of the project gets the same entry, and nothing ever clears it.

**Input:**

1. Export the latest inspection. The gate refuses it: "3 rows of 2 files disagree."
2. Run a new inspection of the same project. The results go from the screen while it runs.
3. Open the results of the new inspection.

**Result:** under its export button stands "The last export was refused: 3 rows of 2 files disagree."
Nobody has exported this inspection, and the refusal is about rows of the one before. I ran the same clicks
on both commits: on 09523b49f the new inspection starts with an empty panel, on this head it shows the old
refusal. It stays until the next export starts.

The other three values lie in the same entry, so the same must happen to them (read in the code, not
clicked):

- the offer "Check this inspection for key values", which would stand under an inspection that needs no
  such check
- the note about words left in the last package
- an export of the old inspection that still runs: the new one shows its steps and its button is off

**Proposed fix:** key the entry by the real id of the inspection, or empty the `None` entry of a project
when a new inspection arrives. Test: the three steps above, beside
`an_export_says_how_far_it_is_and_goes_on_when_the_screen_is_left`.

## The questions

### 1. Is the gate as strict as before?

Yes, as far as I could find.

- **460 random packages, both commits, the same answers word for word.** Each had one to four faults at
  once (secrets, home folders, our own words, wrong counts, missing rows and keys, broken JSON, csv and
  workbook parts). The same text often stood in several files, so one could hide another. Between the
  passes files were changed or put right, and in a third of the cases one file of the finished zip was
  changed after it was made. The packages were empty, small and of 30 or 60 findings, internal and for a
  client. I compared up to 700 characters of each problem.
- **The second pass with kept readings gave what a gate with nothing kept gives**, in all 460 cases.
- **Another file:** a reading is found by the place of its bytes in memory while the pass holds them, and
  between the passes by the SHA-256 of all of them. Anything else is read on the spot.
- **Another run, or an export right after a decision:** the readings belong to one package and go with
  it. Nothing is kept from one export to the next.
- **A fault hidden by another file:** only a text in which a search found nothing is remembered, by the
  whole text and for that one search. A check that panics stops the export.

### 2. Is the package the same?

Yes. I made ten pairs with the real PDF compiler, unpacked them and compared all 26 files of each. The
only differences are the commit of the build, the time and the checksums of the files that name them.

| Findings | Repositories | For | Same |
|---|---|---|---|
| 0 | 13 | client | yes |
| 5 | 1 | internal | yes |
| 5 | 1, not on GitHub | internal | yes |
| 200 | 13 | internal | yes |
| 600 | 1 | client | yes |
| 600 | 1, not on GitHub | client | yes |
| 600 | 13 | client | yes |
| 3,000 | 13 | client | yes |
| 3,000 | 1 | internal | yes |
| 8,356 | 13 | client | yes |

### 3. The progress route and the panel

- Another project, an unknown one and one after a restart answer `null`. A cancelled, failed or panicked
  export is taken off the list, because the entry goes with the request. An older export neither ends a
  newer one nor speaks for it.
- It tells the step and two numbers, reads nothing of the project and names nothing.
- Two exports at once of different inspections or projects don't meet. Two of the same one do: see
  "Later" 2.
- The panel is right after leaving and coming back, but not after a new inspection: the must-fix above.

### 4. Memory

It holds about half as much again at a large export. The most the process held, in a build without
optimisation on 4 cores, sample data included:

| Findings | Before | After | Seconds before | Seconds after |
|---|---|---|---|---|
| 600 | 236 MB | 303 MB | 20.6 | 6.0 |
| 3,000 | 628 MB | 933 MB | 147 | 42 |
| 8,356 | 1,424 MB | 2,189 MB | 403 | 115 |

It grows with the findings and no faster. The reasons are the readings kept through both passes and the
workbook, the findings and the tables being written at the same time. I see no fault in it, but
`docs/EXPORT_SPEED.md` should say it. Two such exports at once need about 4 GB by this measure.

### 5. Does each change have a test that fails without it?

Nearly. I planted 13 faults, one at a time, and ran the tests of the gate and of the progress list:

| Fault | Noticed |
|---|---|
| A reading kept by the length of a file and not by its SHA-256 | yes |
| A file recognised in memory by its length alone | yes |
| A text with a hit remembered as clean | yes |
| One memory for all searches | yes |
| A csv file with uneven rows taken as whole | yes |
| The look-up of a fix stops one step early | yes |
| The look-up forgets what stands after a name | yes |
| A merge without a reason counts | yes |
| The answers of the checks come back in another order | yes |
| **A merge that was taken back counts** | **no** |
| **A row's own record of a group decision counts for any other decision** | **no** |
| **The helping threads don't share the readings** | **no** |
| **The gate's long work blocks the server's thread** | **no** |

The first two of the four are checks of the gate whose lines were written anew here (`Merges::of`,
`group_decision_gaps`). The code is right today, and I also ran about 800 tests of decisions, merges and
the review screen against both faults: none noticed.

## Later

1. **Tests for the four faults above**, the two of the gate first.
2. **Two exports of the same inspection**, from two windows: the second takes the first's place in the
   list, so the first window shows the steps of the second. When the second ends first, the first window
   gets no more news. Both packages are right.
3. **Leaving and coming back while an export runs** (read, not clicked): a refusal tells only the screen
   that started the export to read the held rows again. The new screen has read them already, perhaps
   before the export recorded a new hold, so the panel and the table can miss it until the next reading.
4. **`json/inspection.json` that is only `null`** makes the recount panic (`counts_check.rs`, "checked
   above"). Older than this change, and nothing is released.

## What I ran

- 748 tests of the gate and the progress list passed. One failed, about the operator's home folder. It
  needs another home folder than the one in this container.
- The seven tests of the export panel on this head: passed.
- Not run: the whole library, the other integration tests, the click-throughs and a release build. The 73
  and 15 seconds are the author's.
