Cloud review (Semgrep skips)
Head: 619a87f11a54ec26edda29ffadd183302b3c84fe
VERDICT: APPROVE

**What was read.** The commit named as the base, 0e57b12c4, is no ancestor of this head: the two part
at 8a91e998c, and the direct comparison is 1,511 files of other work. This branch stands on 56ab01fec
(the approved false alarms), so I read `git diff 56ab01fec 619a87f11`: 18 files, two commits. What
0e57b12c4 has and this branch lacks was not looked at.

The real Semgrep 1.185.0 was used throughout, installed with the branch's own script.

## Must-fixes

None in this head.

**One thing has to be done when it is joined with PR 1850** (point 6): without it a package is
refused because of the name of a client's folder.

## The six points

**1. Clean although not read, or marked although read?** One way is left, and the report names the file.

- *A file that Semgrep can't read at all.* `src/open.js`: a call to `exec` with a value from outside, then a
  function whose brace never closes. Semgrep lists the file as scanned and reports none of it. The
  package says "Semgrep could not read every part of src/open.js", but both rules read as clean and
  nothing is found. A `.rb` file with a broken line does the same. The branch says that this stays as it was. It is
  not worse than before, so it doesn't hold the change, but it can be told now (Later 1).
- *Read as they should be:* names with blanks, commas, quote marks, brackets, umlauts, a line break or a
  dash in front; Windows and old Mac line ends, a byte order mark, Latin-1, Python 2 and code with a
  mistake in one place. The planted fault was found in each. `RUN.JS` in capitals is not opened, and it is named.
- *A file over our own size limit* gets no mark from this change. Coverage names it, as before.
- *Marked although it was read:* I found no such case. A `.vue` file with no script is marked too. That
  is right, since Semgrep did not open it.

**2. The ignore file.** It can't reach the client's folder.

- It is written only where the folder is the program's own copy. With that condition switched off, a
  test fails. The copy never holds a link or an ignore file of the client's, in any folder or spelling
  of capitals. A nested one would count for Semgrep, so it matters that none is copied.
- Outside code (`node_modules`, `vendor`, `*.min.js`) stays out: the real run in the tests shows it.
- *A folder of the client's named `.semgrepignore`* with a code file in it: the file can't be written,
  the whole Semgrep pass fails, and the package is refused as "did not run to completion". Nothing is
  called clean, so it errs on the safe side (Later 3).

**3. Time.** Yes, one file can hold the run for very long. That was so before; the change only adds
folders in which such a file can stand.

| One file with | Size | Time |
|---|---|---|
| a minified bundle in one line | 842 KB | 71 s, 6 GB of memory |
| 10,000 calls in one chain (`x.then(…).then(…)…`) | 110 KB | 66 s |
| 20,000 calls in one chain | 220 KB | 306 s |
| 60,000 calls in one chain | 660 KB | not done after 25 minutes, stopped by me |

- The limit of 30 seconds holds for one check on one file, and Semgrep doesn't keep to it here.
  The options from before this branch take as long for the 110 KB file (85 s, with a build running beside it).
- When the run ends, the report is right: each check that ran out of time is named with the file. While
  it runs, nothing ends it (Later 2).
- 200,000 nested brackets, 20,000 nested `if`, a sum of 250,000 parts: 3 to 101 s, no crash, and each
  check that did not finish is named.

**4. The workflows.** Only what is needed: one step in the two test jobs of `ci.yml` and one in
`red-first.yml`, no new right, no secret. The version comes from the product's own list with its
checksums, and a file with another checksum is refused. The jobs without the step run tests by name or
only doctests, none of which needs Semgrep. In `red-first.yml` the script comes from the base, so it
isn't there yet for this branch's own pull request: a story that names one of the new `live_semgrep`
tests would fail there once.

**5. `.vue` and the like: said once, readably?** It doesn't flood the sheet. With 40 `.vue` files and every rule that has a
Semgrep check, "Not checked" gets seven rows: one for each of the six JavaScript rules and one for the
note. Each names ten files and "and 30 more". It is long, though: a rule with two checks has the same ten paths twice
in one cell (about 1,100 characters), and the note lists ten names of checks (Later 5).

**6. With PR 1850 (1e162fe2d).** The two agree on the kind of row ("Check did not finish on every
file") and on the mark of the rule. Two files conflict, `scan_tools.rs` and
`scan_tools/semgrep_gaps.rs`, both easy to settle. (A plain merge shows more, because 1850 holds the
earlier commits in another form.)

- **To do at the join:** 1850 reads the names of files back out of these notes, so that a client's name
  that looks like a word of ours is left alone. Its list (`FILE_LISTS` in `semgrep_gaps.rs`) doesn't know the
  three new sentences. In the joined tree a file `homework (problem 3) solution/a.vue` or
  `non_github/a.vue` gets the package refused ("a client file must not carry the number a problem has
  inside Camerata"). In this head alone both are released.
- With the new sentences in that list ("did not look at", "did not finish on every function in", "may
  not have finished on every function in") all seven names I tried are released, and the 66 Semgrep tests
  pass. Each needs both endings, "of its kind" and "of their kind". And a list has to stop at the
  first ending that follows it, because several notes stand in one text.
- A test for it belongs beside `files_in_notes_tests.rs`, which has no Semgrep sentence of the new kind.

## Later

1. Mark the rules when Semgrep could not read a file at all. Its record already says so: the entry in
   `errors` has the type `"Syntax error"` then, and `["PartialParsing", …]` when only a part is
   missing. (`semgrep_reach.rs`, `Record`)
2. A limit for the whole Semgrep run, after which it counts as a tool that did not finish. Or leave a file
   out by name when it takes too long, so that the rest is still checked.
3. A folder named `.semgrepignore` in the client's repository: leave it out of the copy like the file of
   that name (`is_steering_file` looks at the last part of a path only).
4. `files_with_code` turns `\` into `/` on every system, and only Windows needs it. On Linux a file
   `back\slash.js` in the copy would be named as not looked at, although it was. This is from reading
   only: in the folder without git that I tried, such a file did not get into the copy.
5. In the reason of a rule with several checks, name the files once.
6. `--time` changes nothing in 1.185.0: the record has the same parts without it, and no test fails.
   Keep it if you like, but the comment says that it is needed.

## Tests

- The repository's tests of the touched places pass, with the real Semgrep: `scan_tools` 184,
  `scan_ledger` 93, `pinned_tools` 95, `scan_mirror` 28, `release_gate::unfinished` 5,
  `release_gate::semgrep_skips` 4, `client_suppressions` 5, `exec_receivers` 4, `routes::scan_jobs` 3.
  `scripts/test-ci-install-semgrep.sh` passes and `cargo fmt --check` is clean. The whole suite of the crate was not run.
- Twelve new conditions switched off one at a time: eleven make a test fail. The twelfth is `--time`.
- The join was tried in a throwaway tree, with the two conflicts settled by me. Nothing of it is pushed.
