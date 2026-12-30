Cloud review (Look up in the code 1b)
Head: b30db73996e106fc900a3dbaa0529f3f6a172dc9
VERDICT: APPROVE

Reviewed: the difference to `9fd989fcc`, the join `9fd989fcc` itself (nothing in it was changed by hand) and the three must-fixes of
`look-up-in-the-code-1.md`. All three are repaired with tests that can fail, and nothing new came with them. The stored check, which
this branch holds too, has a review of its own (`depends-on-a-check-5.md`, approved).

## The must-fixes

1. **A search that was cut off no longer says "nothing found".** Files that the inspection leaves out are not searched at all, so
   they take no room. I put 3 MB of noise each into six such files (`dist`, `node_modules`, `target`, `vendor`, `build` and a
   minified one) and the search still found the line in the code. A search that stops before it has a line to show is a failed
   one, for the model and in the list. When there is a line before the cut, it says "there are more".
2. **A look-up reads the commit that the list names.** The request names the inspection of the finding, and the code beside the row is
   read at the same commit. When that inspection is gone, when it did not record a commit, or when the commit is not in the clone,
   the look-up says so and does not take another one.
3. **The path of the finding stands only between the marks.** The heading and the list the router picks from say "The focused finding".

Also repaired from "Later": a secret in a file name, a crash while the hits are read, and the test that proved nothing.

## Later

1. **An inspection that did not record its commit.** The code beside the row then comes from the newest inspection that did, and
   nothing says so. With two inspections the text about the finding can hold older code than the finding itself. The look-up refuses in
   this case, so the window should stay empty too. It was so before this piece.
2. A file whose name is not in UTF-8 is not searched, and the answer is "does not stand in any file the inspection covers". Very rare.
3. The answer says "The first 1 lines; there are more."

The two points on the design page (addresses with a port, and the inspection results without marks) are described rightly there.

## How I checked

- Read the difference and the join.
- **Probes of my own** on the server: noise and long lines before, between and after a hit, and the named inspection newest, older, unknown,
  without a commit and with a commit that is gone.
- **Server:** 3,561 tests around the chat, the search, the finder, the inspections, the edits and the stored check pass. One fails here only
  because it asks that the repository does not lie under `/tmp`. Four are switched off in the repository. Two slow ones about the
  calibration of 30,000 places (`runner_adoption_tests`) had not ended when I wrote this. They passed on the commit before, and this change does
  not touch them.
- **App:** the 227 tests of the chat pass, and so do the five click-throughs of the chat panel. Clippy with the tests and the format
  check are clean.
- **Do the tests notice a fault?** I put in eight, and six tests failed. They cover searching the files that are left out, a cut-off search as
  "nothing found" in the list, a secret in a file name, the inspection not sent, the code beside the row at the newest commit and the path in the
  router's list. The cut-off search on the server is held by the same test as the first, which stopped before it came to that part. A crash while
  the hits are read has no test. It is hard to bring about, so I leave it at that.

Not run: a real model, macOS, a release build and the other tests of the server and the app for this commit.
