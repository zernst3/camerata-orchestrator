# What an export of a client package costs

Issue 1715: exporting an inspection of 8,356 findings took 91 seconds, nearly all of it in the
release gate. The gate reads the whole package twice: once before Typst makes the PDF, so that
nothing refused ever reaches it, and once over the zip that ships.

## How it is measured

A made-up inspection of 8,356 findings in 13 repositories with a decision on every row
(`release_gate/export_size.rs`), exported in a release build on a machine with 4 cores and 16 GB:

```
cargo test --release -p camerata-server --lib -- --ignored --nocapture how_long_an_export_takes
```

`FINDINGS=2000` measures another size, `EXPORT_TO=<folder>` keeps the package that was made.

## Before (commit 09523b49)

This commit already kept the answers of the text searches between the two passes, which is why it
is faster than the 91 seconds of the issue.

| Step | Seconds |
|---|---|
| Counts, the report and the PDF's data | 2.9 |
| Writing the files (workbook 4.3, findings 1.7, CSV 1.9, JSON 0.6) | 10.0 |
| First zip | 1.1 |
| Gate, first pass | 41.9 |
| Typst | 0.8 |
| Second zip | 1.5 |
| Gate, second pass | 14.4 |
| **Whole export** | **72.7** |

The largest files: `inspection.json` 42 MB, `all-findings.json` 30 MB, `all-findings.csv` 22 MB,
the PDF's data 13 MB, the workbook 7 MB.

Inside the first pass, in seconds: the search for secrets 10.8, words that sound like a
certificate 9.6, text style 3.1, internal notes 2.9, the recounts 3.1, one row in every format 1.2,
operator paths 1.0. The rest is mostly the same files being parsed again by the next check: each of
some thirty checks read what it needed for itself, and a few compared every row with every other.

## After

The same inspection, machine and kind of build. Three runs took 16.2, 14.7 and 14.3 seconds; the
table is the second.

| Step | Seconds |
|---|---|
| Counts, the PDF's data and writing the files | 8.9 |
| First zip and the gate's first pass (24 steps) | 3.0 |
| Typst and the second zip | 2.0 |
| Gate, second pass | 0.8 |
| **Whole export** | **14.7** |

The package is the same byte for byte as the one from before, apart from the commit of the build it
names. The time of the package was held still for the comparison.

### With the client package of PR 1852 joined

That work changed the files of the package and added checks to the gate, so both sides were measured
again on it, three runs each:

| | Seconds |
|---|---|
| The package work with the gate as it was (commit 065efdc1) | 55.6, 65.2, 60.7 |
| The same with this change | 13.8, 13.5, 12.8 |

The second of the three: writing the files 8.0, first zip and first pass 2.8, Typst and the second zip
1.9, second pass 0.8. The two packages hold the same 23 files in the same order, and they differ only
in the commit of the build that `inspection.json` and `manifest.json` name.

With the more accurate findings of PR 1850 joined too, it takes 13.9, 13.0 and 12.8 seconds.

What changed:

- **One reading of each file.** Every check gets the same parsed JSON, the same CSV rows and the same
  workbook cells (`release_gate/reading.rs`). The second pass keeps the reading of a file whose bytes
  are the same (compared by SHA-256) and reads the changed ones, so everything that ships is still
  read after its last change.
- **A text that stands in many files is searched once.** Only a text in which a search found nothing is
  remembered. Anything else goes through the check as before, so a refusal keeps its words.
- **Checks side by side** (`release_gate/side_by_side.rs`), with their findings in the old order. The
  workbook, the findings and the tables are also written side by side.
- **No row against every other row.** Fixes, merged rows and rulings are looked up in an index.

Writing the files is now the largest step (9 of 15 seconds), most of it the workbook.

Left out on purpose: keeping the files of the first zip as they were compressed, for the second zip.
It would save about a second and adds a second way to write a package.

## What it costs in memory

Being faster costs memory: about half as much again at the peak. The review measured the whole
process in an unoptimised build on 4 cores, its own sample inspection included, so the numbers are
for comparing the two and not for what a user's export takes:

| Findings | Before | After |
|---|---|---|
| 600 | 236 MB | 303 MB |
| 3,000 | 628 MB | 933 MB |
| 8,356 | 1,424 MB | 2,189 MB |

There are two reasons. The readings of the files are kept until both passes are done, and the
workbook, the findings and the tables are written at the same time. It grows with the findings and
no faster. Two exports of that size at once need about 4 GB by this measure. Everything is given back
when the export ends.

## What keeps it so

- `release_gate/export_speed_tests.rs` counts work and not seconds: each file is read once over both
  passes, and twice the findings are about twice the work.
- `release_gate/export_faults_tests.rs` plants a fault for each check in a large package and compares
  every refusal with the text recorded before the change.
