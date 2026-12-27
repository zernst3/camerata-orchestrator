Cloud review (what Semgrep skips)
Head: f525ca2ca9559dcaf06b212d5566c2e3f2afbf31
VERDICT: APPROVE

Read: the join 527df6008 and `git diff 527df6008 f525ca2ca`. Nothing in the product loses or misrates a
problem. One number in a test should change before this lands (next part). That needs no new look from
me.

## Before it lands

**A live test fails by chance.** `live_semgrep_is_ended_when_one_file_takes_too_long` failed in 4 of my 9
runs, and in all three where the whole `release_gate` group ran. It gives Semgrep 45 seconds. But each check
stops by itself after 30, and sometimes that works even on the endless chain. Then Semgrep is done
after some 34 to 44 seconds, the notes are the honest "did not finish on src/chain.js", and the test, which
expects the other sentence, fails. With 20 instead of 45 (`release_gate/semgrep_skips_tests.rs`) it passed 8 of
8 times alone and once in the whole group.

## The join

`git merge-tree` with the old base 56ab01fec named shows two conflicts, in the two files that the text of
527df6008 names. Beyond them, the join holds the reading of file names in `files_in_notes.rs` and its tests, as the
text says. That was the condition from my last review, and it is met. Without a base named, git
takes an older one and shows fourteen conflicts. That is the reason for the join as it was made, and no fault.

## 1. The limit for the whole run

**Does the report say it for every file and rule?** For every rule, yes. For the files, only ten by name.

- Tried with the real Semgrep, 17 files over 64 KB and a limit that was too short: every rule whose
  checks are for that language stands on the client's Not checked sheet with the reason, and none
  reads clean. Names with brackets and "ü" are no trouble, and the package is released.
- A note names ten files and then says "and 7 more" (`NAMED`). Until now that was seldom reached. With
  this limit it is the usual case in a large project, and nobody can find out which the others are. No false
  claim, but Later 1.
- The border is right: 65,536 bytes are read, 65,537 are named.
- Scripts without a file ending are read by Semgrep and would not be named. But the inspection never copies
  them, so nothing is lost.

**Can a healthy project reach it?** Hardly one with ordinary code, but there is less room than the text says.
I measured 40 JavaScript libraries, all of them between 64 KB and 1 MB, 8.6 MB together, with the
product's settings:

| Cores | Time | For each megabyte | Allowed |
|---|---|---|---|
| 4 | 218 s | 25 s | 859 s |
| 2 | 285 s | 33 s | 859 s |
| 1 | 648 s | 75 s | 859 s |

The text says "about twice as much" as the slowest code. For this code it is 1.2 times on four cores. The ten
minutes on top save every small project. By my reckoning such code reaches the limit from about 13 MB on where
Semgrep gets one core, and from about 200 MB with two. Ordinary source is ten times faster by the author's
figures. When it happens, the
large files are named and the rest is checked, so it costs coverage and not the truth (Later 2).

**Is the stopped process gone?** Yes. With the real Semgrep, its Python process and both `semgrep-core`
processes were gone within two seconds of each of the two stops. This was without the progress
signal of the app; with it, the code that ends them is the same. What stays are Semgrep's own small files in the
system's temporary folder: the rules, and a list with the paths of the client's files, no code
(Later 4).

## 2. "Partial" whose part is the whole file

**Unread, but taken as read in part:** yes, in these cases. Then the note "could not read every part of"
is there, and the rules read clean, as before this change:

- **A file that starts with a byte order mark**, as some Windows editors write it. Semgrep's part starts at
  column 4, the three bytes of the mark are left over, and `has_code_beside` takes them for code. Shown for Ruby,
  Python and TypeScript: the same broken file without the mark is "could read nothing of", with it the rules are
  clean (Later 3).
- A file with a comment block in front whose lines have no comment sign: `=begin … =end` in Ruby, a text in
  triple quotes in Python.
- A file in UTF-16: Semgrep leaves single signs over. For this one and the next I compared Semgrep's
  record with a copy of the comparison, not with the whole pass.
- On a line with "ü" or the like at the end of the part, Semgrep counts signs and the program counts bytes, so
  some bytes are left over. Only the last line of a part can be affected.

**Read, but taken as unread:** only when all that Semgrep could read are lines that start with `#`, `//`, `/*` or `*`,
for example `*p = 3` in Go. I found no real file like that, and it would only say too much.

Files with Windows line ends, empty files and files with a function that a check gave up on are right.

## 3. A second run over the limit

**There is a way out, but nobody is told of it.** The project's settings have a list "Excluded by agreement". A file on
it isn't given to Semgrep; I tried it. By the text in the settings, the report names it as excluded. But the
person has to know which file it is, and they do not. And the file is lost for the whole inspection, the AI
review too.

It isn't certain either that a new inspection ends the same way. If the computer was only busy, it
works the next time.

**The smallest help:** one more sentence in the error of `run_within`, such as "Try again when the computer has less to
do. If it happens again, put folders with generated code on the list Excluded by agreement." The better one,
for later: treat the second stop like the first. Name all files as "ran out of time and did not look at", so all Semgrep
rules are on the Not checked sheet and the package isn't held. Whether a package may go out
without Semgrep is the owner's decision.

I don't think this holds up the landing. It takes many small files that are all very slow, and before this
change the inspection never ended at all.

## 4. The folder `.semgrepignore`

Yes, Semgrep's own list is off with it, and the report stays true. Tried with the real Semgrep and the whole pass:

- The faults in `tests/`, `src/` and in the folder itself are all found, also in `.semgrepignore/tests/`.
- An ignore file inside that folder that names everything changes nothing, since the copy does not hold it.
- A link with that name (to a folder, to a file, to nothing) and a folder with only a picture in it: all
  found as well. The link's target is not written to.

## Later

1. Name all left-out files somewhere, at least in the machine-readable file, or raise the ten for this one note.
2. 60 seconds for each megabyte instead of 30, or say in the comment that the room is small for large
   libraries. The documents say 83 MB took "22 of 52" minutes, which fits what I measured.
3. Take a byte order mark at the start of the file off before `has_code_beside` compares.
4. Give Semgrep a temporary folder of its own beside the private copy, so nothing with the client's paths stays
   behind after a stop.
5. A line over 100 signs in the comments of `semgrep_run.rs` and `semgrep_reach.rs`, left from an edit.

## Tests

With the real Semgrep 1.185.0: `scan_tools` 197, `scan_ledger` 93, `pinned_tools` 95, `scan_mirror` 28,
`unfinished` 11, `semgrep_skips` 10, `client_suppressions` 5, `files_in_notes`, `exec_receivers` and `scan_jobs` 4 each,
all passed. `release_gate`: 776 passed with the 20 seconds, without the one test on the home folder that fails in this container
on every head. Seven new conditions switched off one at a time: each makes a test fail.
`cargo fmt --check` is clean. Not run: the whole suite of the crate, and anything on a Mac.
