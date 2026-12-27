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
